// attach: crates/app/src/relay/session.rs::tests
//! Generated schedules driving the real relay engine over controlled streams.
//! Expected values come from the relay contract: every endpoint receives its
//! peer's bytes in order, B bounds what the engine holds, counters equal what
//! a peer accepted, and a selected cause stops new payload.

use super::*;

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

    fn flip(&mut self) -> bool {
        self.next() & 1 == 0
    }

    fn bytes(&mut self, len: usize) -> Vec<u8> {
        (0..len).map(|_| self.next() as u8).collect()
    }

    fn transport(&mut self) -> Transport {
        [Transport::Tcp, Transport::Ws, Transport::Wss][self.below(3)]
    }
}

/// Polls the engine a bounded number of times; more than any schedule needs.
async fn drive<F: Future>(relay: &mut Pin<&mut F>, polls: usize) -> Option<F::Output> {
    for _ in 0..polls {
        if let Poll::Ready(output) =
            future::poll_fn(|cx| Poll::Ready(relay.as_mut().poll(cx))).await
        {
            return Some(output);
        }
    }
    None
}

fn read_total(control: &Control) -> usize {
    control.0.lock().expect("stream").read_total
}

fn output_len(control: &Control) -> usize {
    control.0.lock().expect("stream").output.len()
}

fn cases(default: usize, extended: usize) -> usize {
    if crate::fv::extended() {
        extended
    } else {
        default
    }
}

/// Both directions at once, partial reads and writes, blocked receivers,
/// random B per direction, and pipelined bytes from the initial exchange.
#[tokio::test(start_paused = true)]
async fn fv_duplex_engine_preserves_both_streams_within_b() {
    let mut rng = Rng(0x0340);
    for case in 0..cases(150, 1_500) {
        let clock = FakeClock::new();
        let mode = if rng.flip() { Mode::Mode1 } else { Mode::Mode2 };
        let mut session = model(mode);
        let limits = [1 + rng.below(24), 1 + rng.below(24)];
        let data = {
            let v = rng.below(260);
            let o = rng.below(260);
            [rng.bytes(v), rng.bytes(o)]
        };
        let trailing = [0, 1].map(|i| rng.below(limits[i] + 1).min(data[i].len()));
        let mut fed = trailing;
        let (mut viewer, viewer_control) = stream(&[], false);
        let (mut other, other_control) = stream(&[], false);
        // Index: 0 is the viewer endpoint, 1 the other endpoint.
        let controls = [viewer_control, other_control];
        let transports = [rng.transport(), rng.transport()];
        for (index, control) in controls.iter().enumerate() {
            let read = 1 + rng.below(20);
            let write = 1 + rng.below(12);
            control.change(|state| {
                state.transport = transports[index];
                state.read_chunk = read;
                state.write_chunk = write;
                state.write_blocked = case % 4 == 0;
            });
        }
        let (_lifecycle, lifecycle) = watch::channel(RelayLifecycle::Running);
        let (_command, command) = watch::channel(None);
        let settings = FakeRuntimeSettingsSource::new();
        settings.change(|settings| settings.timeouts.close = E);
        let mut engine = Box::pin(run_session_controlled(
            &mut viewer,
            &mut other,
            data[0][..trailing[0]].to_vec(),
            data[1][..trailing[1]].to_vec(),
            &mut session,
            clock.as_ref(),
            lifecycle,
            limits,
            settings.as_ref(),
            command,
            None,
            |_, _| {},
        ));
        let mut relay = engine.as_mut();
        let mut reached_b = [false; 2];
        let check = |controls: &[Control; 2], reached_b: &mut [bool; 2]| {
            for source in 0..2 {
                let sink = &controls[1 - source];
                let delivered = sink.output();
                assert!(
                    data[source].starts_with(&delivered),
                    "case {case}: direction {source} lost or reordered bytes"
                );
                let held = trailing[source] + read_total(&controls[source]) - delivered.len();
                assert!(
                    held <= limits[source],
                    "case {case}: direction {source} holds {held} over B {}",
                    limits[source]
                );
                reached_b[source] |= held == limits[source];
                let max_read = controls[source].0.lock().expect("stream").max_read;
                assert!(max_read <= limits[source], "case {case}: read over B");
            }
        };
        for _ in 0..150 {
            let side = rng.below(2);
            match rng.below(5) {
                0 => {
                    let end = (fed[side] + 1 + rng.below(60)).min(data[side].len());
                    controls[side].feed(&data[side][fed[side]..end], false);
                    fed[side] = end;
                }
                1 => controls[side].change(|state| state.write_blocked = !state.write_blocked),
                2 => {
                    let chunk = 1 + rng.below(12);
                    controls[side].change(|state| state.write_chunk = chunk);
                }
                _ => {
                    assert!(drive(&mut relay, 1 + rng.below(3)).await.is_none());
                    check(&controls, &mut reached_b);
                }
            }
        }
        for side in 0..2 {
            controls[side].feed(&data[side][fed[side]..], false);
            controls[side].change(|state| state.write_blocked = false);
        }
        assert!(drive(&mut relay, 200).await.is_none());
        check(&controls, &mut reached_b);
        assert_eq!(
            controls[1].output(),
            data[0],
            "case {case}: viewer to target"
        );
        assert_eq!(
            controls[0].output(),
            data[1],
            "case {case}: target to viewer"
        );
        let first = rng.below(2);
        controls[first].feed(&[], true);
        let mut done = drive(&mut relay, 30).await;
        if done.is_none() {
            controls[1 - first].feed(&[], true);
            done = drive(&mut relay, 60).await;
        }
        done.unwrap_or_else(|| panic!("case {case}: both EOFs did not finish"))
            .expect("relay");
        drop(engine);
        assert_eq!(
            finish(&mut session, &clock),
            CloseCause::PeerEof,
            "case {case}"
        );
        assert_eq!(
            session.bytes(Direction::ViewerToTarget),
            data[0].len() as u64
        );
        assert_eq!(
            session.bytes(Direction::TargetToViewer),
            data[1].len() as u64
        );
        crate::fv::hit("036 099");
        if !data[0].is_empty() || !data[1].is_empty() {
            crate::fv::hit("034 035");
        }
        if data[0].len() > 12 && data[1].len() > 12 {
            crate::fv::hit("034/B1");
        }
        if (0..2).any(|i| reached_b[i] && data[i].len() > 3 * limits[i]) {
            crate::fv::hit("035/B1");
        }
    }
}

/// Faults between a read and its write: counters equal exactly what the
/// receiving endpoint accepted.
#[tokio::test(start_paused = true)]
async fn fv_duplex_engine_counts_only_accepted_bytes_under_faults() {
    let mut rng = Rng(0x0360);
    for case in 0..cases(280, 2_800) {
        let clock = FakeClock::new();
        let mut session = model(Mode::Mode2);
        let fault = case % 7;
        let limit = 2 + rng.below(30);
        let data = {
            let v = 8 + rng.below(120);
            let o = 8 + rng.below(120);
            [rng.bytes(v), rng.bytes(o)]
        };
        let (mut viewer, viewer_control) = stream(&data[0], false);
        let (mut other, other_control) = stream(&data[1], false);
        let chunk = 1 + rng.below(7);
        viewer_control.change(|state| state.write_chunk = chunk);
        other_control.change(|state| state.write_chunk = chunk);
        let cut = 1 + rng.below(data[0].len() - 1);
        match fault {
            0 => other_control.change(|state| state.error_after = Some(cut)),
            1 => other_control.change(|state| state.write_zero = true),
            2 => other_control.change(|state| state.error_after = Some(0)),
            // Freeze output; the fault is injected mid-transfer below.
            _ => other_control.change(|state| state.write_blocked = true),
        }
        if fault == 4 {
            viewer_control.change(|state| {
                state.transport = Transport::Ws;
                state.write_blocked = true;
            });
        }
        let (lifecycle_sender, lifecycle) = watch::channel(RelayLifecycle::Running);
        let (command_sender, command) = watch::channel(None);
        let settings = FakeRuntimeSettingsSource::new();
        settings.change(|settings| settings.timeouts.close = E);
        let done;
        {
            let mut relay = pin!(run_session_controlled(
                &mut viewer,
                &mut other,
                Vec::new(),
                Vec::new(),
                &mut session,
                clock.as_ref(),
                lifecycle,
                [limit; 2],
                settings.as_ref(),
                command,
                None,
                |_, _| {},
            ));
            let mut result = drive(&mut relay, 1 + rng.below(6)).await;
            match fault {
                3 => {
                    other_control.change(|state| state.write_blocked = false);
                    result = drive(&mut relay, 1).await;
                    if result.is_none() {
                        viewer_control.change(|state| state.read_error = true);
                    }
                }
                4 => {
                    // The WS viewer closes while reverse bytes are buffered.
                    viewer_control.feed(&[], true);
                    other_control.change(|state| state.write_blocked = false);
                    result = drive(&mut relay, 100).await;
                    viewer_control.change(|state| state.write_blocked = false);
                }
                5 => {
                    command_sender.send_replace(Some(SessionCommand {
                        kind: CommandedClose::Admin,
                        accepted_at: clock.monotonic(),
                        timeout: E,
                    }));
                    other_control.change(|state| state.write_blocked = false);
                }
                6 => {
                    lifecycle_sender.send_replace(RelayLifecycle::Force);
                    other_control.change(|state| state.write_blocked = false);
                }
                _ => {}
            }
            if result.is_none() {
                result = drive(&mut relay, 300).await;
            }
            if result.is_none() {
                time::advance(E + Duration::from_millis(1)).await;
                result = drive(&mut relay, 100).await;
            }
            done = result;
        }
        done.unwrap_or_else(|| panic!("case {case}: session did not end"))
            .expect("relay");
        let to_target = other_control.output();
        let to_viewer = viewer_control.output();
        assert!(data[0].starts_with(&to_target), "case {case}");
        assert!(data[1].starts_with(&to_viewer), "case {case}");
        assert_eq!(
            session.bytes(Direction::ViewerToTarget),
            to_target.len() as u64,
            "case {case} fault {fault}"
        );
        assert_eq!(
            session.bytes(Direction::TargetToViewer),
            to_viewer.len() as u64,
            "case {case} fault {fault}"
        );
        crate::fv::hit("036 099");
        if fault == 0 {
            assert_eq!(
                to_target.len(),
                cut,
                "case {case}: partial write then error"
            );
            assert!(read_total(&viewer_control) >= cut);
            crate::fv::hit("099/B1");
        }
        if matches!(fault, 1 | 2) {
            assert!(read_total(&viewer_control) > 0, "data was read first");
            assert!(to_target.is_empty());
            crate::fv::hit("036/B1");
        }
    }
}

/// TCP half-close: a late response after the first EOF is delivered, and the
/// session cannot complete while either write shutdown is still pending.
#[tokio::test(start_paused = true)]
async fn fv_duplex_engine_half_close_waits_for_both_drains_and_shutdowns() {
    let mut rng = Rng(0x0370);
    for case in 0..cases(150, 1_500) {
        let clock = FakeClock::new();
        let mut session = model(Mode::Mode2);
        let limit = 1 + rng.below(16);
        let request = {
            let len = rng.below(100);
            rng.bytes(len)
        };
        let response = {
            let len = 1 + rng.below(100);
            rng.bytes(len)
        };
        let first = rng.below(2);
        let second = 1 - first;
        let hold = [rng.flip(), rng.flip()];
        let (mut viewer, viewer_control) = stream(&[], false);
        let (mut other, other_control) = stream(&[], false);
        let controls = [viewer_control, other_control];
        for (index, control) in controls.iter().enumerate() {
            let chunk = 1 + rng.below(9);
            control.change(|state| {
                state.write_chunk = chunk;
                if hold[index] {
                    state.half = CloseBehavior::Pending;
                }
            });
        }
        let (_lifecycle, lifecycle) = watch::channel(RelayLifecycle::Running);
        let (_command, command) = watch::channel(None);
        let settings = FakeRuntimeSettingsSource::new();
        settings.change(|settings| settings.timeouts.close = E);
        {
            let mut relay = pin!(run_session_controlled(
                &mut viewer,
                &mut other,
                Vec::new(),
                Vec::new(),
                &mut session,
                clock.as_ref(),
                lifecycle,
                [limit; 2],
                settings.as_ref(),
                command,
                None,
                |_, _| {},
            ));
            controls[first].feed(&request, true);
            assert!(drive(&mut relay, 120).await.is_none(), "case {case}");
            assert_eq!(controls[second].output(), request, "case {case}");
            let closed = |index: usize| controls[index].0.lock().expect("stream").half_closed;
            assert_eq!(closed(second), !hold[second], "case {case}");
            if hold[second] {
                controls[second].change(|state| state.half = CloseBehavior::Ready);
                assert!(drive(&mut relay, 10).await.is_none(), "case {case}");
                assert!(closed(second), "case {case}: write half never closed");
            }
            // The response starts only after the peer saw the request's EOF.
            controls[second].feed(&response, true);
            let mut result = drive(&mut relay, 120).await;
            assert_eq!(controls[first].output(), response, "case {case}");
            if hold[first] {
                assert!(result.is_none(), "case {case}: completed before shutdown");
                controls[first].change(|state| state.half = CloseBehavior::Ready);
                result = drive(&mut relay, 30).await;
            }
            result
                .unwrap_or_else(|| panic!("case {case}: did not complete"))
                .expect("relay");
            assert!(closed(0) && closed(1), "case {case}");
        }
        assert_eq!(finish(&mut session, &clock), CloseCause::PeerEof);
        let totals = [
            session.bytes(Direction::ViewerToTarget),
            session.bytes(Direction::TargetToViewer),
        ];
        assert_eq!(totals[first], request.len() as u64, "case {case}");
        assert_eq!(totals[second], response.len() as u64, "case {case}");
        crate::fv::hit("037 037/B1");
    }
}

/// After the first TCP EOF the reverse direction runs until exactly E.
#[tokio::test(start_paused = true)]
async fn fv_duplex_engine_reverse_direction_ends_at_e_after_first_eof() {
    let mut rng = Rng(0x0380);
    for case in 0..cases(150, 1_500) {
        let clock = FakeClock::new();
        let mut session = model(Mode::Mode2);
        let e_ms = 4 + rng.below(3_000) as u64;
        let first = rng.below(2);
        let second = 1 - first;
        let blocked = rng.below(3) == 0;
        let (mut viewer, viewer_control) = stream(&[], false);
        let (mut other, other_control) = stream(&[], false);
        let controls = [viewer_control, other_control];
        // The first closer is TCP; a WS peer must not change the bound.
        let peer_transport = rng.transport();
        controls[second].change(|state| state.transport = peer_transport);
        controls[first].change(|state| state.write_blocked = blocked);
        let (_lifecycle, lifecycle) = watch::channel(RelayLifecycle::Running);
        let (_command, command) = watch::channel(None);
        let settings = FakeRuntimeSettingsSource::new();
        settings.change(|settings| settings.timeouts.close = Duration::from_millis(e_ms));
        {
            let mut relay = pin!(run_session_controlled(
                &mut viewer,
                &mut other,
                Vec::new(),
                Vec::new(),
                &mut session,
                clock.as_ref(),
                lifecycle,
                [32; 2],
                settings.as_ref(),
                command,
                None,
                |_, _| {},
            ));
            assert!(drive(&mut relay, 3).await.is_none());
            time::advance(Duration::from_millis(rng.below(5_000) as u64)).await;
            controls[first].feed(&[], true);
            assert!(drive(&mut relay, 10).await.is_none(), "case {case}");
            let eof_at = clock.monotonic();
            let mut sent = Vec::new();
            let mut elapsed = 0;
            for _ in 0..rng.below(4) {
                let step = rng.below((e_ms / 4) as usize + 1) as u64;
                if elapsed + step > e_ms - 3 {
                    break;
                }
                elapsed += step;
                time::advance(Duration::from_millis(step)).await;
                let chunk = {
                    let len = 1 + rng.below(8);
                    rng.bytes(len)
                };
                if !blocked || sent.is_empty() {
                    sent.extend_from_slice(&chunk);
                }
                controls[second].feed(&chunk, false);
                assert!(drive(&mut relay, 30).await.is_none(), "case {case}");
                if !blocked {
                    assert_eq!(controls[first].output(), sent, "case {case}");
                }
            }
            time::advance(Duration::from_millis(e_ms - 2 - elapsed)).await;
            assert!(
                drive(&mut relay, 5).await.is_none(),
                "case {case}: ended before E"
            );
            time::advance(eof_at + Duration::from_millis(e_ms) - clock.monotonic()).await;
            if blocked {
                // A receiver that becomes writable after E gets nothing more.
                time::advance(Duration::from_millis(1)).await;
                controls[first].change(|state| state.write_blocked = false);
            } else {
                // Payload that arrives exactly at E must not be forwarded.
                controls[second].feed(b"late", false);
            }
            let mut result = drive(&mut relay, 20).await;
            if result.is_none() {
                time::advance(Duration::from_millis(1)).await;
                result = drive(&mut relay, 20).await;
            }
            result
                .unwrap_or_else(|| panic!("case {case}: E={e_ms}ms did not end the session"))
                .expect("relay");
            let delivered = controls[first].output();
            if blocked {
                assert!(
                    delivered.is_empty(),
                    "case {case}: {delivered:?} sent after E"
                );
            } else {
                assert_eq!(delivered, sent, "case {case}: bytes sent after E");
            }
        }
        assert_eq!(finish(&mut session, &clock), CloseCause::CloseTimeout);
        let side = if first == 0 {
            Side::Viewer
        } else {
            Side::Server
        };
        assert_eq!(session.close_side(), Some(side), "case {case}");
        crate::fv::hit("038 038/B1");
    }
}

/// What the peer does after a WebSocket endpoint sent Close first.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum AfterClose {
    Silent,
    /// It keeps sending but never ends its direction.
    Sending,
    /// Its write side never finishes closing, so the Close stays unanswered.
    HalfClosePending,
    EndsBeforeE,
}

/// A WebSocket endpoint has no half-close: after its Close nothing more reaches
/// it, and the session waits for the peer's end until exactly E.
#[tokio::test(start_paused = true)]
async fn fv_duplex_engine_websocket_first_close_waits_until_e() {
    let mut rng = Rng(0x0381);
    let peers = [
        AfterClose::Silent,
        AfterClose::Sending,
        AfterClose::HalfClosePending,
        AfterClose::EndsBeforeE,
    ];
    for case in 0..cases(192, 1_920) {
        let after = peers[case % 4];
        let closer = case / 4 % 2;
        let peer = 1 - closer;
        let mut transports = [[Transport::Ws, Transport::Wss][case / 8 % 2]; 2];
        transports[peer] = [Transport::Tcp, Transport::Ws, Transport::Wss][case / 16 % 3];
        let clock = FakeClock::new();
        let mut session = model(Mode::Mode2);
        let e_ms = 4 + rng.below(3_000) as u64;
        let case = format!("case {case} {transports:?} closer={closer} {after:?} E={e_ms}ms");
        let before = {
            let len = rng.below(90);
            rng.bytes(len)
        };
        let (mut viewer, viewer_control) = stream(&[], false);
        let (mut other, other_control) = stream(&[], false);
        let controls = [viewer_control, other_control];
        for i in 0..2 {
            controls[i].change(|state| state.transport = transports[i]);
        }
        if after == AfterClose::HalfClosePending {
            controls[peer].change(|state| state.half = CloseBehavior::Pending);
        }
        let (_lifecycle, lifecycle) = watch::channel(RelayLifecycle::Running);
        let (_command, command) = watch::channel(None);
        let settings = FakeRuntimeSettingsSource::new();
        settings.change(|settings| settings.timeouts.close = Duration::from_millis(e_ms));
        {
            let mut relay = pin!(run_session_controlled(
                &mut viewer,
                &mut other,
                Vec::new(),
                Vec::new(),
                &mut session,
                clock.as_ref(),
                lifecycle,
                [32; 2],
                settings.as_ref(),
                command,
                None,
                |_, _| {},
            ));
            assert!(drive(&mut relay, 3).await.is_none());
            time::advance(Duration::from_millis(rng.below(5_000) as u64)).await;
            controls[closer].feed(&before, true);
            assert!(drive(&mut relay, 120).await.is_none(), "{case}");
            let closed_at = clock.monotonic();
            assert_eq!(controls[peer].output(), before, "{case}: data before Close");
            let mut elapsed = 0;
            for _ in 0..rng.below(4) {
                let step = rng.below((e_ms / 4) as usize + 1) as u64;
                if elapsed + step > e_ms - 3 {
                    break;
                }
                elapsed += step;
                time::advance(Duration::from_millis(step)).await;
                if after == AfterClose::Sending {
                    let len = 1 + rng.below(90);
                    controls[peer].feed(&rng.bytes(len), false);
                }
                assert!(drive(&mut relay, 30).await.is_none(), "{case}");
            }
            assert_eq!(
                controls[closer]
                    .actions()
                    .contains(&RelayCloseAction::PeerEof),
                after != AfterClose::HalfClosePending,
                "{case}: the Close is answered once the peer's write side closed"
            );
            let mut result = if after == AfterClose::EndsBeforeE {
                controls[peer].feed(&[], true);
                drive(&mut relay, 60).await
            } else {
                time::advance(Duration::from_millis(e_ms - 2 - elapsed)).await;
                assert!(
                    drive(&mut relay, 5).await.is_none(),
                    "{case}: ended before E"
                );
                time::advance(closed_at + Duration::from_millis(e_ms) - clock.monotonic()).await;
                drive(&mut relay, 20).await
            };
            if result.is_none() && after != AfterClose::EndsBeforeE {
                time::advance(Duration::from_millis(1)).await;
                result = drive(&mut relay, 20).await;
            }
            assert!(result.is_some(), "{case}: the session is still open");
            result.expect("finished").expect("relay");
            assert!(
                controls[closer].output().is_empty(),
                "{case}: data sent after the Close"
            );
        }
        let totals = [
            session.bytes(Direction::ViewerToTarget),
            session.bytes(Direction::TargetToViewer),
        ];
        assert_eq!(totals[closer], before.len() as u64, "{case}");
        assert_eq!(totals[peer], 0, "{case}: discarded bytes are not counted");
        let cause = finish(&mut session, &clock);
        if after == AfterClose::EndsBeforeE {
            assert_eq!(cause, CloseCause::PeerEof, "{case}");
            crate::fv::hit("038");
            continue;
        }
        assert_eq!(cause, CloseCause::CloseTimeout, "{case}");
        let side = [Side::Viewer, Side::Server][closer];
        assert_eq!(session.close_side(), Some(side), "{case}");
        crate::fv::hit("038 038/B1");
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum First {
    Admin,
    IpDenied,
    Expiry,
    Force,
    ConnectionError,
    Dead,
    Eof,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Second {
    Nothing,
    Expiry,
    Force,
    GraceElapsed,
    /// Force is published after E already passed, before the engine saw either.
    ForceAfterE,
}

/// The output lengths and in-flight frame remainders at the moment of the
/// first selected cause.
#[derive(Clone, Copy)]
struct AtCause {
    output: [usize; 2],
    frame: [usize; 2],
    unsent: bool,
}

/// One ending event, optionally a second one before E or in the same poll,
/// then E: the first cause stands and no new payload leaves the relay.
#[tokio::test(start_paused = true)]
async fn fv_duplex_engine_first_cause_stops_payload_and_survives_later_events() {
    let mut rng = Rng(0x0390);
    let firsts = [
        First::Admin,
        First::IpDenied,
        First::Expiry,
        First::Force,
        First::ConnectionError,
        First::Dead,
        First::Eof,
    ];
    let seconds = [
        Second::Nothing,
        Second::Expiry,
        Second::Force,
        Second::GraceElapsed,
        Second::ForceAfterE,
    ];
    for case in 0..cases(280, 2_800) {
        let first = firsts[case % firsts.len()];
        let mut second = seconds[(case / firsts.len()) % seconds.len()];
        if first == First::Force || (first == First::Expiry && second == Second::Expiry) {
            second = Second::Nothing;
        }
        // Same-instant overlap is only ordered for accepted commands.
        let overlap = matches!(first, First::Admin | First::IpDenied)
            && second != Second::ForceAfterE
            && rng.flip();
        let delay = if overlap {
            Duration::ZERO
        } else if second == Second::ForceAfterE {
            E + Duration::from_millis(2)
        } else {
            Duration::from_millis(1 + rng.below(8_000) as u64)
        };
        let clock = FakeClock::new();
        let mut session = model(Mode::Mode2);
        let limit = 6 + rng.below(20);
        let data = {
            let v = limit + 1 + rng.below(40);
            let o = limit + 1 + rng.below(40);
            [rng.bytes(v), rng.bytes(o)]
        };
        let (mut viewer, viewer_control) = stream(&data[0], false);
        let (mut other, other_control) = stream(&data[1], false);
        let controls = [viewer_control, other_control];
        let mut transports = [rng.transport(), rng.transport()];
        if first == First::Dead && !transports[0].is_websocket() {
            transports[0] = Transport::Ws;
        }
        for (index, control) in controls.iter().enumerate() {
            let frame = if transports[index].is_websocket() && rng.flip() {
                1 + rng.below(limit)
            } else {
                0
            };
            let chunk = 1 + rng.below(5);
            control.change(|state| {
                state.transport = transports[index];
                state.pending_write = frame;
                state.write_chunk = chunk;
                state.write_blocked = true;
                state.terminal = CloseBehavior::Pending;
                state.half = CloseBehavior::Pending;
            });
        }
        let t1 = clock.monotonic() + Duration::from_secs(1);
        let session_deadline = if first == First::Expiry {
            Some(t1)
        } else if second == Second::Expiry {
            Some(t1 + delay)
        } else {
            None
        };
        let (lifecycle_sender, lifecycle) = watch::channel(RelayLifecycle::Running);
        let (command_sender, command) = watch::channel(None);
        let settings = FakeRuntimeSettingsSource::new();
        settings.change(|settings| settings.timeouts.close = E);
        let at_cause: Mutex<Option<AtCause>> = Mutex::new(None);
        {
            let observer = |session: &Session, _: Option<ConnectionErrorKind>| {
                if session.close_cause().is_none() {
                    return;
                }
                let mut at = at_cause.lock().expect("observation");
                if at.is_none() {
                    let frame = [0, 1].map(|i| controls[i].0.lock().expect("stream").pending_write);
                    let output = [0, 1].map(|i| output_len(&controls[i]));
                    *at = Some(AtCause {
                        output,
                        frame,
                        unsent: read_total(&controls[0]) > output[1]
                            || read_total(&controls[1]) > output[0],
                    });
                }
            };
            let mut relay = pin!(run_session_controlled(
                &mut viewer,
                &mut other,
                Vec::new(),
                Vec::new(),
                &mut session,
                clock.as_ref(),
                lifecycle,
                [limit; 2],
                settings.as_ref(),
                command,
                session_deadline,
                observer,
            ));
            assert!(drive(&mut relay, 4).await.is_none(), "case {case}");
            time::advance(t1 - clock.monotonic()).await;
            let admin = |kind| {
                command_sender.send_replace(Some(SessionCommand {
                    kind,
                    accepted_at: clock.monotonic(),
                    timeout: E,
                }));
            };
            let follow = |kind: Second| match kind {
                Second::Force | Second::ForceAfterE => {
                    lifecycle_sender.send_replace(RelayLifecycle::Force);
                }
                Second::GraceElapsed => {
                    lifecycle_sender.send_replace(RelayLifecycle::Grace {
                        deadline: clock.monotonic(),
                    });
                }
                Second::Expiry | Second::Nothing => {}
            };
            match first {
                First::Admin => admin(CommandedClose::Admin),
                First::IpDenied => admin(CommandedClose::IpDenied),
                First::Expiry => {}
                First::Force => {
                    lifecycle_sender.send_replace(RelayLifecycle::Force);
                }
                First::ConnectionError => controls[1].change(|state| {
                    state.error_after = Some(state.output.len());
                    state.write_blocked = false;
                }),
                First::Dead => controls[0].change(|state| {
                    state.maintenance_error = Some(RelayStreamError::DeadConnection);
                }),
                First::Eof => {
                    controls[0].change(|state| {
                        state.input.clear();
                        state.eof = true;
                        state.write_blocked = false;
                    });
                    controls[1].change(|state| state.write_blocked = false);
                }
            }
            if overlap {
                follow(second);
            }
            let mut result = drive(&mut relay, 40).await;
            for control in &controls {
                control.change(|state| {
                    state.write_blocked = false;
                });
                let eof = control.0.lock().expect("stream").eof;
                control.feed(&[0xa5; 16], eof);
            }
            if result.is_none() {
                result = drive(&mut relay, 40).await;
            }
            if result.is_none() && second != Second::Nothing && !overlap {
                time::advance(t1 + delay - clock.monotonic()).await;
                follow(second);
                result = drive(&mut relay, 40).await;
                if result.is_none() && second == Second::Expiry {
                    time::advance(Duration::from_millis(1)).await;
                    result = drive(&mut relay, 40).await;
                }
            }
            if result.is_none() {
                time::advance(
                    (t1 + E + Duration::from_millis(2)).saturating_sub(clock.monotonic()),
                )
                .await;
                result = drive(&mut relay, 40).await;
            }
            result
                .unwrap_or_else(|| panic!("case {case} {first:?}/{second:?}: still open"))
                .expect("relay");
        }
        let forced = matches!(second, Second::Force | Second::GraceElapsed);
        let expected = match first {
            First::Admin if forced => CloseCause::AdminTerminated,
            First::Admin => CloseCause::CloseTimeout,
            First::IpDenied => CloseCause::IpDenied,
            First::Expiry => CloseCause::SessionExpired,
            First::Force => CloseCause::ServerShutdown,
            First::ConnectionError => CloseCause::ConnectionError,
            First::Dead => CloseCause::DeadConnection,
            First::Eof if forced => CloseCause::PeerEof,
            First::Eof => CloseCause::CloseTimeout,
        };
        let cause = finish(&mut session, &clock);
        assert_eq!(
            cause, expected,
            "case {case} {first:?}/{second:?} overlap={overlap}"
        );
        let side = match first {
            First::ConnectionError => Some(Side::Server),
            First::Dead => Some(Side::Viewer),
            First::Eof => Some(Side::Viewer),
            _ => None,
        };
        assert_eq!(
            session.close_side(),
            side,
            "case {case} {first:?}/{second:?}"
        );
        let at = *at_cause.lock().expect("observation");
        if let Some(at) = at {
            for i in 0..2 {
                let sent = output_len(&controls[i]) - at.output[i];
                assert!(
                    sent <= at.frame[i],
                    "case {case} {first:?}/{second:?}: {sent} new bytes after the cause, \
                     frame remainder {}",
                    at.frame[i]
                );
            }
            crate::fv::hit("039");
            if first == First::Admin && at.unsent {
                crate::fv::hit("039/B1");
            }
        }
        crate::fv::hit("032 178 108");
        if matches!(first, First::Admin | First::IpDenied) && second != Second::Nothing {
            crate::fv::hit("032/B1");
        }
        if first == First::Admin {
            crate::fv::hit("109");
            if forced {
                crate::fv::hit("178/B1 108/B1");
            } else {
                crate::fv::hit("109/B1");
            }
        }
    }
}

/// A WS endpoint that closes first: its earlier data reaches the peer, no new
/// reverse message starts, and it gets the Close answer only after the peer's
/// write side closed.
#[tokio::test(start_paused = true)]
async fn fv_duplex_engine_ws_first_close_stops_reverse_and_answers_after_peer_close() {
    let mut rng = Rng(0x0730);
    for case in 0..cases(180, 1_800) {
        let clock = FakeClock::new();
        let mut session = model(Mode::Mode2);
        let closer = case % 2;
        let peer = 1 - closer;
        let mut transports = [rng.transport(), rng.transport()];
        transports[closer] = if rng.flip() {
            Transport::Ws
        } else {
            Transport::Wss
        };
        let limit = 4 + rng.below(28);
        let before = {
            let len = rng.below(90);
            rng.bytes(len)
        };
        let reverse = {
            let len = 1 + rng.below(90);
            rng.bytes(len)
        };
        let frame = if rng.flip() {
            1 + rng.below(limit.min(reverse.len()))
        } else {
            0
        };
        let (mut viewer, viewer_control) = stream(&[], false);
        let (mut other, other_control) = stream(&[], false);
        let controls = [viewer_control, other_control];
        for i in 0..2 {
            controls[i].change(|state| state.transport = transports[i]);
        }
        controls[closer].change(|state| {
            state.write_blocked = true;
            state.pending_write = frame;
        });
        controls[peer].change(|state| state.half = CloseBehavior::Pending);
        let (_lifecycle, lifecycle) = watch::channel(RelayLifecycle::Running);
        let (_command, command) = watch::channel(None);
        let settings = FakeRuntimeSettingsSource::new();
        settings.change(|settings| settings.timeouts.close = E);
        {
            let mut relay = pin!(run_session_controlled(
                &mut viewer,
                &mut other,
                Vec::new(),
                Vec::new(),
                &mut session,
                clock.as_ref(),
                lifecycle,
                [limit; 2],
                settings.as_ref(),
                command,
                None,
                |_, _| {},
            ));
            controls[peer].feed(&reverse, false);
            assert!(drive(&mut relay, 4).await.is_none());
            controls[closer].feed(&before, true);
            assert!(drive(&mut relay, 120).await.is_none(), "case {case}");
            assert_eq!(
                controls[peer].output(),
                before,
                "case {case}: data before Close"
            );
            assert!(
                controls[peer]
                    .actions()
                    .contains(&RelayCloseAction::WriteHalf),
                "case {case}: peer write close not requested"
            );
            controls[closer].change(|state| state.write_blocked = false);
            controls[peer].feed(b"after-the-close", false);
            assert!(drive(&mut relay, 120).await.is_none(), "case {case}");
            assert_eq!(
                controls[closer].output(),
                &reverse[..frame],
                "case {case}: only the started frame may finish"
            );
            assert!(
                controls[closer].actions().is_empty(),
                "case {case}: Close answered before the peer write closed"
            );
            controls[peer].change(|state| state.half = CloseBehavior::Ready);
            let early = drive(&mut relay, 120).await;
            assert!(controls[peer].0.lock().expect("stream").half_closed);
            assert!(
                controls[closer]
                    .actions()
                    .contains(&RelayCloseAction::PeerEof),
                "case {case}: Close never answered"
            );
            assert_eq!(controls[closer].output(), &reverse[..frame], "case {case}");
            let result = match early {
                Some(result) => Some(result),
                None => {
                    controls[peer].feed(&[], true);
                    drive(&mut relay, 120).await
                }
            };
            result
                .unwrap_or_else(|| panic!("case {case}: did not finish"))
                .expect("relay");
        }
        assert_eq!(finish(&mut session, &clock), CloseCause::PeerEof);
        let totals = [
            session.bytes(Direction::ViewerToTarget),
            session.bytes(Direction::TargetToViewer),
        ];
        assert_eq!(totals[closer], before.len() as u64, "case {case}");
        assert_eq!(totals[peer], frame as u64, "case {case}");
        crate::fv::hit("073 036");
        if closer == 1 && transports[peer].is_websocket() {
            crate::fv::hit("073/B1");
        }
    }
}
