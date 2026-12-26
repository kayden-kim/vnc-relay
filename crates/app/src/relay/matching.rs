//! One-lock Mode II registration, bounded waiting reads, and exact-ID handoff.

use std::future::{self, Future};
use std::pin::{Pin, pin};
use std::task::{Poll, Waker};

use tokio::io::ReadBuf;
use vnc_relay_domain::budget::Permit;
use vnc_relay_domain::entry_point::Role;
use vnc_relay_domain::handshake::Mode;
use vnc_relay_domain::matching::{ArrivalOutcome, MatchClaim, MatchingError, WaitingEntry};
use vnc_relay_domain::relay_id::RelayId;

use super::{
    ActivePeer, OwnedConnection, RelayDispatchError, RelayRuntime, RelayService, SessionPair,
};
use crate::events::{AbortReason, Event, RejectReason, RelayIdRef, Stage, WaitingRemovalReason};
use crate::ports::{RelayCloseAction, RelayLifecycle, RelayStreamError, TargetGateway};

pub(super) struct WaitingConnection {
    pub(super) connection: OwnedConnection,
    pub(super) metadata: WaitingEntry,
    pub(super) reference: RelayIdRef,
    filled: usize,
    waiting_permit: Option<Permit>,
    waker: Option<Waker>,
    /// Set when a changed deny list denies the client address. The owner
    /// removes the entry with `waiting_removed(reason=ip_denied)`.
    denied: bool,
}

impl WaitingConnection {
    fn into_connection(mut self) -> OwnedConnection {
        if let Some(waker) = self.waker.take() {
            waker.wake();
        }
        self.connection.trailing.truncate(self.filled);
        drop(self.waiting_permit);
        self.connection
    }

    /// Marks the entry denied and wakes its owner (OPS-R55). Matching never
    /// claims a denied entry: the arrival removes it first.
    pub(super) fn deny(&mut self) {
        self.denied = true;
        if let Some(waker) = self.waker.take() {
            waker.wake();
        }
    }
}

fn session_deadline(entry: &WaitingConnection) -> Option<std::time::Duration> {
    entry
        .connection
        .ticket
        .as_ref()
        .and_then(|binding| binding.session_deadline)
}

/// The first deadline determines the reason even if both have passed. W wins ties.
fn waiting_expiry(entry: &WaitingConnection) -> (std::time::Duration, RemovedReason) {
    if let Some(end) = session_deadline(entry).filter(|end| *end < entry.metadata.deadline) {
        (
            end,
            RemovedReason::Removed(WaitingRemovalReason::SessionExpired),
        )
    } else {
        (entry.metadata.deadline, RemovedReason::Expired)
    }
}

fn removal_reason(entry: &WaitingConnection, now: std::time::Duration) -> Option<RemovedReason> {
    if entry.denied {
        return Some(RemovedReason::Removed(WaitingRemovalReason::IpDenied));
    }
    let (deadline, reason) = waiting_expiry(entry);
    (now >= deadline).then_some(reason)
}

#[expect(
    clippy::large_enum_variant,
    reason = "one stack-owned registration transition avoids allocating another box for a matched connection"
)]
enum Registration {
    Waiting(WaitingEntry),
    Matched(OwnedConnection, OwnedConnection, MatchClaim),
    Rejected(OwnedConnection, MatchingError),
    Shutdown(OwnedConnection),
    /// The current deny list denies the client address (OPS-R55).
    Denied(OwnedConnection),
    /// The ticket `sx` passed after the initial exchange (RLY-R22).
    SessionExpired(OwnedConnection),
}

enum RemovedReason {
    Expired,
    Removed(WaitingRemovalReason),
}

struct Removed {
    entry: WaitingConnection,
    reason: RemovedReason,
}

struct WaitingGuard<'a, C> {
    runtime: &'a RelayRuntime<C>,
    id: &'a RelayId,
    conn_id: vnc_relay_domain::conn_id::ConnId,
}

impl<C> Drop for WaitingGuard<'_, C> {
    fn drop(&mut self) {
        let removed = {
            let mut state = self.runtime.lock();
            if state
                .matching
                .remove_waiting(self.id, self.conn_id)
                .is_some()
            {
                state.waiting.remove(self.id).map(|mut entry| {
                    drop(entry.waiting_permit.take());
                    entry
                })
            } else {
                None
            }
        };
        drop(removed);
    }
}

struct ClaimGuard<'a, C> {
    runtime: &'a RelayRuntime<C>,
    id: &'a RelayId,
    claim: Option<MatchClaim>,
}

impl<C> Drop for ClaimGuard<'_, C> {
    fn drop(&mut self) {
        if let Some(claim) = self.claim {
            self.runtime.lock().matching.cancel_claim(self.id, &claim);
        }
    }
}

pub(super) async fn dispatch<C: TargetGateway>(
    service: &RelayService,
    runtime: &RelayRuntime<C>,
    incoming: OwnedConnection,
    id: RelayId,
) -> Result<(), RelayDispatchError> {
    let reference = runtime.relay_ids.reference(&id);
    let context = incoming.context;
    let mut expired = None;
    let mut incoming = Some(incoming);
    let mut registration = None;
    let mut waiting_limit = 0;
    runtime.settings.with_current(&mut |settings| {
        let Some(mut incoming) = incoming.take() else {
            return;
        };
        waiting_limit = settings.limits.waiting;
        let policy = vnc_relay_domain::matching::RegistrationPolicy {
            waiting_limit: waiting_limit as usize,
            wait_timeout: settings.timeouts.wait,
        };
        let mut state = runtime.lock();
        registration = Some({
            if state.lifecycle != RelayLifecycle::Running {
                Registration::Shutdown(incoming)
            } else if settings.relay.deny.denies(context.client_ip()) {
                Registration::Denied(incoming)
            } else if incoming
                .ticket
                .as_ref()
                .and_then(|binding| binding.session_deadline)
                .is_some_and(|end| service.clock.monotonic() >= end)
            {
                Registration::SessionExpired(incoming)
            } else {
                // A deny list just published may not have reached the entry
                // through `close_denied` yet, so its address is checked too.
                if let Some(entry) = state.waiting.get_mut(&id)
                    && settings
                        .relay
                        .deny
                        .denies(entry.connection.context.client_ip())
                {
                    entry.denied = true;
                }
                if let Some(reason) = state
                    .waiting
                    .get(&id)
                    .and_then(|entry| removal_reason(entry, service.clock.monotonic()))
                    && let Some(mut entry) = state.waiting.remove(&id)
                {
                    state.matching.remove_waiting(&id, entry.metadata.conn_id);
                    drop(entry.waiting_permit.take());
                    if let Some(waker) = entry.waker.take() {
                        waker.wake();
                    }
                    expired = Some(Removed { entry, reason });
                }
                loop {
                    match state.matching.arrive(
                        &id,
                        context.entry_point.role(),
                        context.conn_id,
                        service.clock.monotonic(),
                        policy,
                    ) {
                        ArrivalOutcome::Expired(old) => {
                            if let Some(mut entry) = state.waiting.remove(&id) {
                                debug_assert_eq!(old.conn_id, entry.metadata.conn_id);
                                drop(entry.waiting_permit.take());
                                // arrive observes W at a later instant but does not know sx.
                                let (_, reason) = waiting_expiry(&entry);
                                expired = Some(Removed { entry, reason });
                            }
                        }
                        ArrivalOutcome::Waiting(metadata) => {
                            if let Some(waiting_permit) =
                                runtime.waiting_budget.try_acquire(waiting_limit)
                            {
                                let filled = incoming.trailing.len();
                                incoming
                                    .trailing
                                    .reserve_exact(context.buffer_bytes.saturating_sub(filled));
                                incoming.trailing.resize(context.buffer_bytes, 0);
                                state.waiting.insert(
                                    id.clone(),
                                    WaitingConnection {
                                        connection: incoming,
                                        metadata,
                                        reference: reference.clone(),
                                        filled,
                                        waiting_permit: Some(waiting_permit),
                                        waker: None,
                                        denied: false,
                                    },
                                );
                                service.events.record(&Event::WaitingRegistered {
                                    conn_id: context.conn_id,
                                    entry_point: context.entry_point,
                                    peer_ip: context.peer_ip,
                                    forwarded_ip: context.forwarded_ip,
                                    relay_id_ref: reference.clone(),
                                });
                                break Registration::Waiting(metadata);
                            }
                            state.matching.remove_waiting(&id, context.conn_id);
                            break Registration::Rejected(incoming, MatchingError::WaitingFull);
                        }
                        ArrivalOutcome::Claimed(claim) => {
                            if let Some(entry) = state.waiting.remove(&id) {
                                // Lw is returned at this transition, before unlocking.
                                // The stream and L remain owned by the matched pair.
                                break Registration::Matched(
                                    incoming,
                                    entry.into_connection(),
                                    claim,
                                );
                            }
                            state.matching.cancel_claim(&id, &claim);
                            break Registration::Rejected(incoming, MatchingError::InvalidClaim);
                        }
                        ArrivalOutcome::Rejected(error) => {
                            break Registration::Rejected(incoming, error);
                        }
                    }
                }
            }
        });
    });
    // The runtime source calls its reader once. If it never does, close only this connection.
    let registration = match (registration, incoming.take()) {
        (Some(registration), _) => registration,
        (None, Some(incoming)) => Registration::Shutdown(incoming),
        (None, None) => return Err(RelayDispatchError::Aborted(AbortReason::ServerShutdown)),
    };
    let _waiting_guard = WaitingGuard {
        runtime,
        id: &id,
        conn_id: context.conn_id,
    };
    let _claim_guard = ClaimGuard {
        runtime,
        id: &id,
        claim: match &registration {
            Registration::Matched(_, _, claim) => Some(*claim),
            _ => None,
        },
    };
    // The replaced connection may need E to close. The new one is served
    // meanwhile: its EOF, ping, W, and shutdown do not wait for that close.
    let replaced = async {
        if let Some(expired) = expired {
            cleanup(service, runtime, expired).await;
        }
    };
    let registered = register(
        service,
        runtime,
        &id,
        reference,
        context,
        waiting_limit,
        registration,
    );
    let (mut replaced, mut registered) = (pin!(replaced), pin!(registered));
    let (mut closed, mut result) = (false, None);
    future::poll_fn(|cx| {
        closed = closed || replaced.as_mut().poll(cx).is_ready();
        if result.is_none()
            && let Poll::Ready(outcome) = registered.as_mut().poll(cx)
        {
            result = Some(outcome);
        }
        match result.take() {
            Some(outcome) if closed => Poll::Ready(outcome),
            pending => {
                result = pending;
                Poll::Pending
            }
        }
    })
    .await
}

/// Serves one connection after its registration was decided.
async fn register<C: TargetGateway>(
    service: &RelayService,
    runtime: &RelayRuntime<C>,
    id: &RelayId,
    reference: RelayIdRef,
    context: super::ConnectionContext,
    waiting_limit: u32,
    registration: Registration,
) -> Result<(), RelayDispatchError> {
    match registration {
        Registration::Waiting(metadata) => wait(service, runtime, id, metadata).await,
        Registration::Matched(incoming, other, claim) => {
            let (viewer, server) = if context.entry_point.role() == Role::Viewer {
                (incoming, other)
            } else {
                (other, incoming)
            };
            let (server, server_context) = server.into_endpoint();
            service
                .run_pair(
                    runtime,
                    SessionPair {
                        viewer,
                        other: server,
                        peer: ActivePeer::Server(server_context),
                        target_host: None,
                        relay: Some((id.clone(), reference, claim)),
                    },
                )
                .await
        }
        Registration::Rejected(connection, error) => {
            let (reason, action) = match error {
                MatchingError::DuplicateId => {
                    (RejectReason::DuplicateId, RelayCloseAction::RejectDuplicate)
                }
                MatchingError::WaitingFull => (
                    RejectReason::WaitingFull {
                        limit: waiting_limit,
                    },
                    RelayCloseAction::WaitingFull,
                ),
                _ => {
                    drop(connection);
                    return Err(RelayDispatchError::Matching(error));
                }
            };
            service.reject_connection(connection, action, runtime).await;
            service.events.record(&Event::RegistrationRejected {
                conn_id: context.conn_id,
                entry_point: context.entry_point,
                peer_ip: context.peer_ip,
                forwarded_ip: context.forwarded_ip,
                reason,
                relay_id_ref: Some(reference),
            });
            Err(RelayDispatchError::Rejected(reason))
        }
        Registration::Shutdown(connection) => {
            service
                .reject_connection(connection, RelayCloseAction::ServerShutdown, runtime)
                .await;
            service.aborted(
                context,
                Stage::Register,
                Mode::Mode2,
                AbortReason::ServerShutdown,
            );
            Err(RelayDispatchError::Aborted(AbortReason::ServerShutdown))
        }
        Registration::Denied(connection) => {
            service
                .reject_connection(connection, RelayCloseAction::IpDenied, runtime)
                .await;
            service.events.record(&Event::RegistrationRejected {
                conn_id: context.conn_id,
                entry_point: context.entry_point,
                peer_ip: context.peer_ip,
                forwarded_ip: context.forwarded_ip,
                reason: RejectReason::IpDenied,
                relay_id_ref: Some(reference),
            });
            Err(RelayDispatchError::Rejected(RejectReason::IpDenied))
        }
        Registration::SessionExpired(connection) => {
            service
                .reject_connection(connection, RelayCloseAction::SessionExpired, runtime)
                .await;
            // It never waited, so it still ends as an initial exchange
            // (websocket-relay-v2 §1.9.5).
            service.aborted(
                context,
                Stage::InitialExchange,
                Mode::Mode2,
                AbortReason::SessionExpired,
            );
            Err(RelayDispatchError::Aborted(AbortReason::SessionExpired))
        }
    }
}

async fn wait<C: TargetGateway>(
    service: &RelayService,
    runtime: &RelayRuntime<C>,
    id: &RelayId,
    metadata: WaitingEntry,
) -> Result<(), RelayDispatchError> {
    let mut lifecycle = runtime.lifecycle();
    let mut stopped = pin!(lifecycle.wait_for(|phase| *phase != RelayLifecycle::Running));
    let deadline = runtime
        .lock()
        .waiting
        .get(id)
        .map_or(metadata.deadline, |entry| waiting_expiry(entry).0);
    let mut timer = pin!(tokio::time::sleep(
        deadline.saturating_sub(service.clock.monotonic())
    ));
    let removed = future::poll_fn(|cx| {
        let shutdown = stopped.as_mut().poll(cx).is_ready();
        let now = service.clock.monotonic();
        let timer_expired = timer.as_mut().poll(cx).is_ready();
        let mut state = runtime.lock();
        let Some(entry) = state.waiting.get(id) else {
            return Poll::Ready(None);
        };
        if entry.metadata.conn_id != metadata.conn_id {
            return Poll::Ready(None);
        }
        let mut reason = if state.lifecycle != RelayLifecycle::Running || shutdown {
            Some(RemovedReason::Removed(WaitingRemovalReason::ServerShutdown))
        } else {
            removal_reason(entry, now.max(if timer_expired { deadline } else { now }))
        };
        if reason.is_none() {
            let entry = match state.waiting.get_mut(id) {
                Some(entry) => entry,
                None => return Poll::Ready(None),
            };
            entry.waker = Some(cx.waker().clone());
            if let Poll::Ready(Err(error)) =
                Pin::new(entry.connection.stream.as_mut()).poll_maintenance(cx)
            {
                reason = Some(RemovedReason::Removed(
                    if RelayStreamError::is_dead_connection(&error) {
                        WaitingRemovalReason::DeadConnection
                    } else {
                        WaitingRemovalReason::ConnectionError(RelayStreamError::classify(&error))
                    },
                ));
            }
            if reason.is_none() && entry.filled < entry.connection.trailing.len() {
                let mut buffer = ReadBuf::new(&mut entry.connection.trailing[entry.filled..]);
                match Pin::new(entry.connection.stream.as_mut()).poll_read(cx, &mut buffer) {
                    Poll::Ready(Ok(())) if buffer.filled().is_empty() => {
                        reason = Some(RemovedReason::Removed(WaitingRemovalReason::PeerEof));
                    }
                    Poll::Ready(Ok(())) => {
                        entry.filled += buffer.filled().len();
                        cx.waker().wake_by_ref();
                    }
                    Poll::Ready(Err(error)) => {
                        reason = Some(RemovedReason::Removed(
                            if RelayStreamError::is_dead_connection(&error) {
                                WaitingRemovalReason::DeadConnection
                            } else {
                                WaitingRemovalReason::ConnectionError(RelayStreamError::classify(
                                    &error,
                                ))
                            },
                        ));
                    }
                    Poll::Pending => {}
                }
            }
        }
        if state.lifecycle == RelayLifecycle::Running
            && !shutdown
            && let Some(entry) = state.waiting.get(id)
            && let Some(expired) = removal_reason(entry, service.clock.monotonic())
        {
            reason = Some(expired);
        }
        if let Some(reason) = reason {
            state.matching.remove_waiting(id, metadata.conn_id);
            Poll::Ready(state.waiting.remove(id).map(|mut entry| {
                drop(entry.waiting_permit.take());
                Removed { entry, reason }
            }))
        } else {
            Poll::Pending
        }
    })
    .await;
    if let Some(removed) = removed {
        cleanup(service, runtime, removed).await;
    }
    Ok(())
}

async fn cleanup<C: TargetGateway>(
    service: &RelayService,
    runtime: &RelayRuntime<C>,
    removed: Removed,
) {
    let metadata = removed.entry.metadata;
    let reference = removed.entry.reference.clone();
    let waited_ms = super::milliseconds(
        service
            .clock
            .monotonic()
            .saturating_sub(metadata.registered_at),
    );
    let connection = removed.entry.into_connection();
    let action = match removed.reason {
        RemovedReason::Expired => RelayCloseAction::WaitingExpired,
        RemovedReason::Removed(WaitingRemovalReason::ServerShutdown) => {
            RelayCloseAction::ServerShutdown
        }
        RemovedReason::Removed(WaitingRemovalReason::PeerEof) => RelayCloseAction::PeerEof,
        RemovedReason::Removed(WaitingRemovalReason::ConnectionError(kind)) => {
            RelayCloseAction::StreamError(kind)
        }
        RemovedReason::Removed(WaitingRemovalReason::DeadConnection) => {
            RelayCloseAction::DeadConnection
        }
        RemovedReason::Removed(WaitingRemovalReason::SessionExpired) => {
            RelayCloseAction::SessionExpired
        }
        RemovedReason::Removed(WaitingRemovalReason::IpDenied) => RelayCloseAction::IpDenied,
    };
    service.reject_connection(connection, action, runtime).await;
    match removed.reason {
        RemovedReason::Expired => service.events.record(&Event::WaitingExpired {
            conn_id: metadata.conn_id,
            role: metadata.role,
            relay_id_ref: reference,
            waited_ms,
        }),
        RemovedReason::Removed(reason) => service.events.record(&Event::WaitingRemoved {
            conn_id: metadata.conn_id,
            role: metadata.role,
            relay_id_ref: reference,
            waited_ms,
            reason,
        }),
    }
}
