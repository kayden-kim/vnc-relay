// attach: crates/domain/src/matching.rs
//! Generated checks of the real `WaitingTable` (FV-016, 017, 018, 022, 023).
//!
//! Expected outcomes come from relay.md RLY-010..016: IDs are compared as written,
//! only opposite roles pair, one ID has one owner, one connection occupies one ID,
//! and a late cleanup of a former owner changes nothing. Every input derives from
//! `SEED`, so a failure replays with the same command.

use super::*;
use crate::fv::{extended, hit};

const SEED: u64 = 0x0016_0017_0018_0022;
const WAIT: Duration = Duration::from_secs(10);

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    fn below(&mut self, bound: usize) -> usize {
        (self.next() % bound as u64) as usize
    }
}

fn policy(limit: usize) -> RegistrationPolicy {
    RegistrationPolicy {
        waiting_limit: limit,
        wait_timeout: WAIT,
    }
}

fn id(text: &str) -> RelayId {
    match RelayId::parse(text) {
        Ok(id) => id,
        Err(error) => panic!("relay id {text}: {error:?}"),
    }
}

fn session(counter: u128) -> Id {
    Id::from_block(counter.to_be_bytes())
}

fn waiter(outcome: ArrivalOutcome) -> WaitingEntry {
    match outcome {
        ArrivalOutcome::Waiting(entry) => entry,
        other => panic!("expected a waiter, got {other:?}"),
    }
}

fn claim(outcome: ArrivalOutcome) -> MatchClaim {
    match outcome {
        ArrivalOutcome::Claimed(claim) => claim,
        other => panic!("expected a claim, got {other:?}"),
    }
}

const ROLES: [Role; 2] = [Role::Viewer, Role::Server];

/// IDs that differ only by leading zeros, plus both ends of the length range.
fn id_pool(rng: &mut Rng) -> Vec<String> {
    let mut pool: Vec<String> = ["0", "00", "000", "1", "01", "001", "123", "0123", "00123"]
        .map(str::to_owned)
        .to_vec();
    pool.push("9".repeat(247));
    pool.push(format!("0{}", "9".repeat(246)));
    pool.push("9".repeat(246));
    for _ in 0..if extended() { 24 } else { 3 } {
        let len = 1 + rng.below(12);
        let digits: String = (0..len)
            .map(|_| char::from(b'0' + rng.below(10) as u8))
            .collect();
        pool.push(format!("0{digits}"));
        pool.push(digits);
    }
    pool
}

#[test]
fn fv_matching_domain_exact_id_and_opposite_role() {
    let pool = id_pool(&mut Rng(SEED));
    for first in &pool {
        for second in &pool {
            for first_role in ROLES {
                for second_role in ROLES {
                    let mut table = WaitingTable::new();
                    let (a, b) = (ConnId::next(), ConnId::next());
                    let one =
                        waiter(table.arrive(&id(first), first_role, a, Duration::ZERO, policy(8)));
                    let outcome =
                        table.arrive(&id(second), second_role, b, Duration::ZERO, policy(8));
                    if first != second {
                        let two = waiter(outcome);
                        assert_eq!((two.conn_id, two.role), (b, second_role));
                        assert_eq!(table.get(&id(first)), Some(&IdOccupancy::Waiting(one)));
                        assert_eq!(table.get(&id(second)), Some(&IdOccupancy::Waiting(two)));
                        assert_eq!(table.waiting_count(), 2);
                    } else if first_role == second_role {
                        assert_eq!(
                            outcome,
                            ArrivalOutcome::Rejected(MatchingError::DuplicateId),
                            "{first} {first_role:?}"
                        );
                        assert_eq!(table.get(&id(first)), Some(&IdOccupancy::Waiting(one)));
                        assert_eq!(table.waiting_count(), 1);
                    } else {
                        let pair = claim(outcome);
                        let (viewer, server) = if first_role == Role::Viewer {
                            (a, b)
                        } else {
                            (b, a)
                        };
                        assert_eq!((pair.viewer_conn_id, pair.server_conn_id), (viewer, server));
                        assert_eq!(pair.waiter.conn_id, a);
                        assert_eq!(table.waiting_count(), 0);
                    }
                    let zeros_only = first != second
                        && first.trim_start_matches('0') == second.trim_start_matches('0');
                    if zeros_only || (first == second && first_role == second_role) {
                        hit("016 016/B1");
                    } else {
                        hit("016");
                    }
                }
            }
        }
    }
}

/// What holds one ID, as the operations that succeeded so far leave it.
#[derive(Clone, Copy, Debug)]
enum Slot {
    Waiting {
        conn: ConnId,
        role: Role,
        deadline: Duration,
    },
    Claimed {
        viewer: ConnId,
        server: ConnId,
    },
    Session {
        sid: u128,
        viewer: ConnId,
        server: ConnId,
        closing: bool,
    },
}

impl Slot {
    fn connections(self) -> Vec<ConnId> {
        match self {
            Self::Waiting { conn, .. } => vec![conn],
            Self::Claimed { viewer, server } | Self::Session { viewer, server, .. } => {
                vec![viewer, server]
            }
        }
    }

    fn agrees(self, occupancy: &IdOccupancy) -> bool {
        match (self, occupancy) {
            (Self::Waiting { conn, role, .. }, IdOccupancy::Waiting(entry)) => {
                entry.conn_id == conn && entry.role == role
            }
            (Self::Claimed { viewer, server }, IdOccupancy::Claimed(claim)) => {
                claim.viewer_conn_id == viewer && claim.server_conn_id == server
            }
            (
                Self::Session {
                    sid,
                    viewer,
                    server,
                    closing,
                },
                IdOccupancy::Session {
                    session_id,
                    viewer_conn_id,
                    server_conn_id,
                    phase,
                },
            ) => {
                *session_id == session(sid)
                    && *viewer_conn_id == viewer
                    && *server_conn_id == server
                    && (*phase == SessionPhase::Closing) == closing
            }
            _ => false,
        }
    }
}

struct Ledger {
    table: WaitingTable,
    slots: [Option<Slot>; 3],
    ids: [RelayId; 3],
    claims: Vec<(usize, MatchClaim)>,
    sessions: Vec<(usize, u128)>,
    next_session: u128,
}

impl Ledger {
    fn holder(&self, conn: ConnId) -> Option<usize> {
        (0..self.slots.len())
            .find(|index| self.slots[*index].is_some_and(|slot| slot.connections().contains(&conn)))
    }

    fn check(&self) {
        let mut seen = HashSet::new();
        let mut waiting = 0;
        for (slot, id) in self.slots.iter().zip(&self.ids) {
            match (slot, self.table.get(id)) {
                (None, None) => {}
                (Some(slot), Some(occupancy)) => {
                    assert!(slot.agrees(occupancy), "{slot:?} != {occupancy:?}");
                    waiting += usize::from(matches!(slot, Slot::Waiting { .. }));
                    for conn in slot.connections() {
                        assert!(seen.insert(conn), "one connection holds two places");
                    }
                }
                other => panic!("occupancy differs: {other:?}"),
            }
        }
        assert_eq!(self.table.waiting_count(), waiting);
    }
}

#[test]
fn fv_matching_domain_random_ownership() {
    let mut rng = Rng(SEED ^ 1);
    let runs = if extended() { 4_000 } else { 300 };
    for run in 0..runs {
        let connections: Vec<(ConnId, Role)> = (0..8)
            .map(|index| (ConnId::next(), ROLES[index % 2]))
            .collect();
        let mut ledger = Ledger {
            table: WaitingTable::new(),
            slots: [None; 3],
            ids: [id("7"), id("07"), id("8")],
            claims: Vec::new(),
            sessions: Vec::new(),
            next_session: 0,
        };
        let mut now = Duration::ZERO;
        let limit = 1 + run % 3;
        for _ in 0..80 {
            let at = rng.below(3);
            match rng.below(8) {
                0..=2 => {
                    let (conn, role) = connections[rng.below(connections.len())];
                    let held = ledger.holder(conn);
                    let waiting = ledger
                        .slots
                        .iter()
                        .filter(|slot| matches!(slot, Some(Slot::Waiting { .. })))
                        .count();
                    let before = ledger.slots[at];
                    let outcome =
                        ledger
                            .table
                            .arrive(&ledger.ids[at], role, conn, now, policy(limit));
                    if let Some(other) = held {
                        assert_eq!(
                            outcome,
                            ArrivalOutcome::Rejected(MatchingError::ConnectionOccupied)
                        );
                        ledger.check();
                        hit(if other == at { "018" } else { "018 018/B1" });
                        continue;
                    }
                    match before {
                        None if waiting >= limit => assert_eq!(
                            outcome,
                            ArrivalOutcome::Rejected(MatchingError::WaitingFull)
                        ),
                        None => {
                            let entry = waiter(outcome);
                            assert_eq!(entry.deadline, now + WAIT);
                            ledger.slots[at] = Some(Slot::Waiting {
                                conn,
                                role,
                                deadline: entry.deadline,
                            });
                        }
                        Some(Slot::Waiting { deadline, .. }) if now >= deadline => {
                            assert!(matches!(outcome, ArrivalOutcome::Expired(_)), "{outcome:?}");
                            ledger.slots[at] = None;
                        }
                        Some(Slot::Waiting {
                            conn: other,
                            role: held_role,
                            ..
                        }) if held_role != role => {
                            let pair = claim(outcome);
                            let (viewer, server) = if role == Role::Viewer {
                                (conn, other)
                            } else {
                                (other, conn)
                            };
                            assert_eq!(
                                (pair.viewer_conn_id, pair.server_conn_id),
                                (viewer, server)
                            );
                            ledger.claims.push((at, pair));
                            ledger.slots[at] = Some(Slot::Claimed { viewer, server });
                        }
                        Some(_) => assert_eq!(
                            outcome,
                            ArrivalOutcome::Rejected(MatchingError::DuplicateId)
                        ),
                    }
                }
                3 | 4 if !ledger.claims.is_empty() => {
                    // Claims stay in the list after use, so most are stale.
                    let (at, pair) = ledger.claims[rng.below(ledger.claims.len())];
                    let current = matches!(ledger.slots[at], Some(Slot::Claimed { viewer, server })
                        if viewer == pair.viewer_conn_id && server == pair.server_conn_id);
                    let replaced = !current && ledger.slots[at].is_some();
                    if rng.below(2) == 0 {
                        let sid = ledger.next_session;
                        let result = ledger.table.activate(&ledger.ids[at], &pair, session(sid));
                        if current {
                            assert_eq!(result, Ok(()));
                            ledger.next_session += 1;
                            ledger.sessions.push((at, sid));
                            ledger.slots[at] = Some(Slot::Session {
                                sid,
                                viewer: pair.viewer_conn_id,
                                server: pair.server_conn_id,
                                closing: false,
                            });
                        } else {
                            assert_eq!(result, Err(MatchingError::InvalidClaim));
                        }
                    } else {
                        assert_eq!(ledger.table.cancel_claim(&ledger.ids[at], &pair), current);
                        if current {
                            ledger.slots[at] = None;
                        }
                    }
                    ledger.check();
                    if replaced {
                        hit("022 022/B1");
                    }
                    continue;
                }
                5 => {
                    let (conn, _) = connections[rng.below(connections.len())];
                    let owns = matches!(ledger.slots[at], Some(Slot::Waiting { conn: held, .. }) if held == conn);
                    let stale = !owns && ledger.slots[at].is_some();
                    let removed = ledger.table.remove_waiting(&ledger.ids[at], conn);
                    assert_eq!(removed.map(|entry| entry.conn_id), owns.then_some(conn));
                    if owns {
                        ledger.slots[at] = None;
                    }
                    ledger.check();
                    if stale {
                        hit("022");
                    }
                    continue;
                }
                6 if !ledger.sessions.is_empty() => {
                    let (at, sid) = ledger.sessions[rng.below(ledger.sessions.len())];
                    let stale = ledger.slots[at].is_some()
                        && !matches!(ledger.slots[at], Some(Slot::Session { sid: held, .. }) if held == sid);
                    let release = rng.below(2) == 0;
                    let result = if release {
                        ledger.table.release(&ledger.ids[at], &session(sid))
                    } else {
                        ledger.table.begin_closing(&ledger.ids[at], &session(sid))
                    };
                    let expected = matches!(ledger.slots[at], Some(Slot::Session { sid: held, closing, .. })
                        if held == sid && closing == release);
                    assert_eq!(result, expected, "release={release}");
                    if expected {
                        if release {
                            ledger.slots[at] = None;
                        } else if let Some(Slot::Session { closing, .. }) = &mut ledger.slots[at] {
                            *closing = true;
                        }
                    }
                    ledger.check();
                    if stale {
                        hit("023 023/B1 022");
                    }
                    continue;
                }
                _ => now += Duration::from_secs(rng.below(8) as u64),
            }
            ledger.check();
            hit("017");
        }
    }
}

/// Two Viewers and two Servers in every order; the first claim is activated or
/// cancelled at every later position, so the other two arrive on both sides of it.
#[test]
fn fv_matching_domain_two_viewers_two_servers_with_activation() {
    let roles = [Role::Viewer, Role::Viewer, Role::Server, Role::Server];
    let mut orders = Vec::new();
    for a in 0..4 {
        for b in 0..4 {
            for c in 0..4 {
                let d = 6usize.wrapping_sub(a + b + c);
                if a != b && a != c && b != c && d < 4 {
                    orders.push([a, b, c, d]);
                }
            }
        }
    }
    assert_eq!(orders.len(), 24);
    for order in orders {
        for finish_at in 0..=4 {
            for activate in [true, false] {
                let relay = id("42");
                let mut table = WaitingTable::new();
                let conns: [ConnId; 4] = std::array::from_fn(|_| ConnId::next());
                let mut first: Option<usize> = None;
                let mut pair: Option<MatchClaim> = None;
                let mut finished = false;
                let mut reopened = false;
                for step in 0..=4 {
                    if step == finish_at
                        && let Some(current) = pair
                    {
                        if activate {
                            assert_eq!(table.activate(&relay, &current, session(1)), Ok(()));
                        } else {
                            assert!(table.cancel_claim(&relay, &current));
                            // A cancelled claim leaves the ID free for the rest.
                            pair = None;
                            first = None;
                            reopened = true;
                        }
                        finished = true;
                    }
                    let Some(&who) = order.get(step) else {
                        break;
                    };
                    let outcome =
                        table.arrive(&relay, roles[who], conns[who], Duration::ZERO, policy(1));
                    match (first, pair) {
                        (_, Some(_)) => assert_eq!(
                            outcome,
                            ArrivalOutcome::Rejected(MatchingError::DuplicateId)
                        ),
                        (None, None) => {
                            assert_eq!(waiter(outcome).conn_id, conns[who]);
                            first = Some(who);
                        }
                        (Some(held), None) if roles[held] == roles[who] => assert_eq!(
                            outcome,
                            ArrivalOutcome::Rejected(MatchingError::DuplicateId)
                        ),
                        (Some(held), None) => {
                            let current = claim(outcome);
                            let (viewer, server) = if roles[who] == Role::Viewer {
                                (conns[who], conns[held])
                            } else {
                                (conns[held], conns[who])
                            };
                            assert_eq!(
                                (current.viewer_conn_id, current.server_conn_id),
                                (viewer, server)
                            );
                            pair = Some(current);
                        }
                    }
                }
                if finished && !reopened {
                    assert!(matches!(
                        table.get(&relay),
                        Some(IdOccupancy::Session { .. })
                    ));
                }
                hit("017 017/B1");
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Phase {
    Waiting,
    Claimed,
    Active,
    Closing,
}

fn occupy(
    table: &mut WaitingTable,
    relay: &RelayId,
    phase: Phase,
    sid: u128,
) -> Vec<(ConnId, Role)> {
    let (first, second) = (ConnId::next(), ConnId::next());
    waiter(table.arrive(relay, Role::Viewer, first, Duration::ZERO, policy(8)));
    if phase == Phase::Waiting {
        return vec![(first, Role::Viewer)];
    }
    let pair = claim(table.arrive(relay, Role::Server, second, Duration::ZERO, policy(8)));
    if phase != Phase::Claimed {
        assert_eq!(table.activate(relay, &pair, session(sid)), Ok(()));
    }
    if phase == Phase::Closing {
        assert!(table.begin_closing(relay, &session(sid)));
    }
    vec![(first, Role::Viewer), (second, Role::Server)]
}

#[test]
fn fv_matching_domain_held_connection_on_another_id() {
    let phases = [
        Phase::Waiting,
        Phase::Claimed,
        Phase::Active,
        Phase::Closing,
    ];
    let others = [
        None,
        Some(Phase::Waiting),
        Some(Phase::Claimed),
        Some(Phase::Active),
        Some(Phase::Closing),
    ];
    for phase in phases {
        for other in others {
            for offered in ROLES {
                for late in [Duration::ZERO, WAIT] {
                    let mut table = WaitingTable::new();
                    let (mine, theirs) = (id("5"), id("05"));
                    let held = occupy(&mut table, &mine, phase, 1);
                    if let Some(other) = other {
                        occupy(&mut table, &theirs, other, 2);
                    }
                    for (conn, _) in held {
                        let before = (
                            format!("{:?}", table.get(&mine)),
                            format!("{:?}", table.get(&theirs)),
                            table.waiting_count(),
                        );
                        // `late` passes W: double dispatch is refused before expiry.
                        assert_eq!(
                            table.arrive(&theirs, offered, conn, late, policy(8)),
                            ArrivalOutcome::Rejected(MatchingError::ConnectionOccupied),
                            "{phase:?} {other:?}"
                        );
                        let after = (
                            format!("{:?}", table.get(&mine)),
                            format!("{:?}", table.get(&theirs)),
                            table.waiting_count(),
                        );
                        assert_eq!(before, after);
                        hit("018 018/B1");
                    }
                }
            }
        }
    }
}
