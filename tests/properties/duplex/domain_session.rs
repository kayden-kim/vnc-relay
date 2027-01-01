// attach: crates/domain/src/session.rs
//! Generated event orders against the close-cause and counter contract
//! (management spec MGT-R04, MGT-R39, MGT-067).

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

    fn below(&mut self, bound: u64) -> u64 {
        self.next() % bound
    }
}

const E: Duration = Duration::from_secs(10);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Ending {
    Admin,
    Expiry,
    IpDenied,
    Dead,
    IoError,
    Shutdown,
}

const ENDINGS: [Ending; 6] = [
    Ending::Admin,
    Ending::Expiry,
    Ending::IpDenied,
    Ending::Dead,
    Ending::IoError,
    Ending::Shutdown,
];

fn other_side(mode: Mode) -> Side {
    match mode {
        Mode::Mode1 => Side::Target,
        Mode::Mode2 => Side::Server,
    }
}

fn apply(session: &mut Session, ending: Ending, side: Side, now: Duration) {
    let direction = if side == Side::Viewer {
        Direction::ViewerToTarget
    } else {
        Direction::TargetToViewer
    };
    match ending {
        Ending::Admin => session.begin_admin_close(now).map(drop),
        Ending::Expiry => session.begin_session_expiry(now).map(drop),
        Ending::IpDenied => session.begin_ip_denied_close(now).map(drop),
        Ending::Dead => session.dead_connection(side).map(drop),
        Ending::IoError => session.io_error(direction, side).map(drop),
        Ending::Shutdown => session.force_server_shutdown().map(drop),
    }
    .unwrap_or_else(|error| panic!("{ending:?} on {side:?}: {error}"));
}

/// The contract cause and side of an event that reaches an active session.
fn expected(ending: Ending, side: Side) -> (CloseCause, Option<Side>) {
    match ending {
        Ending::Admin => (CloseCause::AdminTerminated, None),
        Ending::Expiry => (CloseCause::SessionExpired, None),
        Ending::IpDenied => (CloseCause::IpDenied, None),
        Ending::Dead => (CloseCause::DeadConnection, Some(side)),
        Ending::IoError => (CloseCause::ConnectionError, Some(side)),
        Ending::Shutdown => (CloseCause::ServerShutdown, None),
    }
}

fn fresh(mode: Mode, start: Duration) -> Session {
    Session::new(
        Id::from_block([3; 16]),
        mode,
        Transport::Tcp,
        Transport::Ws,
        SystemTime::UNIX_EPOCH,
        start,
    )
}

/// Every ordered pair of the six ending events, then E (MGT-067).
#[test]
fn fv_duplex_domain_first_of_every_cause_pair_stands_through_e() {
    let mut rng = Rng(0x51);
    let rounds = if crate::fv::extended() { 400 } else { 40 };
    for _ in 0..rounds {
        for first in ENDINGS {
            for second in ENDINGS {
                for mode in [Mode::Mode1, Mode::Mode2] {
                    let mut pick = || {
                        if rng.below(2) == 0 {
                            Side::Viewer
                        } else {
                            other_side(mode)
                        }
                    };
                    let (first_side, second_side) = (pick(), pick());
                    let start = Duration::from_millis(rng.below(1_000_000));
                    let mut session = fresh(mode, start);
                    let at = start + Duration::from_millis(rng.below(5_000));
                    apply(&mut session, first, first_side, at);
                    let want = expected(first, first_side);
                    let got = |session: &Session| {
                        (
                            session.close_cause().expect("a cause"),
                            session.close_side(),
                        )
                    };
                    assert_eq!(got(&session), want, "{first:?}");
                    let later = at + Duration::from_millis(rng.below(E.as_millis() as u64));
                    apply(&mut session, second, second_side, later);
                    assert_eq!(got(&session), want, "{first:?} then {second:?}");

                    let early = at + E - Duration::from_nanos(1);
                    assert!(!session.expire_close(early, E).expect("before E"));
                    assert_eq!(got(&session), want, "before E");
                    let changed = session.expire_close(at + E, E).expect("at E");
                    if first == Ending::Admin {
                        assert!(changed, "an administrator close reaching E must change");
                        assert_eq!(got(&session), (CloseCause::CloseTimeout, None));
                    } else {
                        assert!(!changed, "{first:?} is not relabelled by E");
                        assert_eq!(got(&session), want);
                    }
                    let kept = got(&session);
                    apply(&mut session, second, second_side, at + E);
                    assert_eq!(got(&session), kept, "events after E");
                    let closed = session
                        .finish(SystemTime::UNIX_EPOCH, at + E)
                        .expect("finish");
                    assert_eq!((closed.close_cause(), closed.close_side()), kept);

                    crate::fv::hit("032 108 109");
                    if matches!(first, Ending::Admin | Ending::IpDenied)
                        && matches!(second, Ending::Expiry | Ending::Shutdown)
                    {
                        crate::fv::hit("032/B1");
                    }
                    if first == Ending::Admin {
                        crate::fv::hit("109/B1");
                        if matches!(second, Ending::Expiry | Ending::Shutdown) {
                            crate::fv::hit("108/B1");
                        }
                    }
                }
            }
        }
    }
}

/// Long random sequences: a selected cause only ever changes from
/// administrator termination to close_timeout, and only once E has passed.
#[test]
fn fv_duplex_domain_random_sequences_never_replace_a_selected_cause() {
    let mut rng = Rng(0x7a11);
    let cases = if crate::fv::extended() { 50_000 } else { 3_000 };
    for case in 0..cases {
        let mode = if rng.below(2) == 0 {
            Mode::Mode1
        } else {
            Mode::Mode2
        };
        let mut now = Duration::from_secs(1);
        let mut session = fresh(mode, now);
        let mut admin_at = None;
        for step in 0..24 {
            now += Duration::from_millis(rng.below(4_000));
            let side = if rng.below(2) == 0 {
                Side::Viewer
            } else {
                other_side(mode)
            };
            let before = (session.close_cause(), session.close_side());
            let op = rng.below(10);
            match op {
                0 => session.observe_eof(side, now).expect("eof"),
                1 => {
                    let direction = if side == Side::Viewer {
                        Direction::ViewerToTarget
                    } else {
                        Direction::TargetToViewer
                    };
                    // Completion is only legal after that input reached EOF.
                    let _ = session.complete_direction(direction);
                }
                2..=7 => apply(&mut session, ENDINGS[(op - 2) as usize], side, now),
                _ => {
                    session.expire_close(now, E).expect("expire");
                }
            }
            let after = (session.close_cause(), session.close_side());
            if admin_at.is_none() && after.0 == Some(CloseCause::AdminTerminated) {
                admin_at = Some(now);
            }
            if let (Some(cause), _) = before
                && after != before
            {
                assert_eq!(
                    (cause, after, op >= 8),
                    (
                        CloseCause::AdminTerminated,
                        (Some(CloseCause::CloseTimeout), None),
                        true
                    ),
                    "case {case} step {step} replaced a cause"
                );
                assert!(now >= admin_at.expect("admin time") + E, "case {case}");
            }
            if before.0 == Some(CloseCause::AdminTerminated)
                && op >= 8
                && now >= admin_at.expect("admin time") + E
            {
                assert_eq!(after.0, Some(CloseCause::CloseTimeout), "case {case}");
            }
            if before.0.is_some() {
                crate::fv::hit("032 108 109");
            }
        }
    }
}

/// Counters take exactly the reported amounts, saturate, stop at completion,
/// and a later session starts from zero (MGT-007).
#[test]
fn fv_duplex_domain_counters_accumulate_saturate_and_start_fresh() {
    let mut rng = Rng(0xc0de);
    let cases = if crate::fv::extended() { 20_000 } else { 2_000 };
    for case in 0..cases {
        let huge = case % 3 == 0;
        let mut session = fresh(Mode::Mode2, Duration::ZERO);
        let mut totals = [0_u128; 2];
        for _ in 0..rng.below(12) + 1 {
            let index = rng.below(2) as usize;
            let direction = [Direction::ViewerToTarget, Direction::TargetToViewer][index];
            let amount = if huge {
                u64::MAX - rng.below(1_000)
            } else {
                rng.below(70_000)
            };
            session.record_write(direction, amount).expect("write");
            totals[index] += u128::from(amount);
            let clamp = |total: u128| u64::try_from(total).unwrap_or(u64::MAX);
            assert_eq!(
                session.bytes(Direction::ViewerToTarget),
                clamp(totals[0]),
                "case {case}"
            );
            assert_eq!(
                session.bytes(Direction::TargetToViewer),
                clamp(totals[1]),
                "case {case}"
            );
            crate::fv::hit("099 101");
        }
        let old = [
            session.bytes(Direction::ViewerToTarget),
            session.bytes(Direction::TargetToViewer),
        ];
        session
            .observe_eof(Side::Viewer, Duration::ZERO)
            .expect("eof");
        session
            .complete_direction(Direction::ViewerToTarget)
            .expect("complete");
        assert!(session.record_write(Direction::ViewerToTarget, 1).is_err());
        assert_eq!(session.bytes(Direction::ViewerToTarget), old[0]);

        // The reconnect: a second session created while the first still exists.
        let mut next = fresh(Mode::Mode2, Duration::from_secs(1));
        assert_eq!(next.bytes(Direction::ViewerToTarget), 0, "case {case}");
        assert_eq!(next.bytes(Direction::TargetToViewer), 0, "case {case}");
        let added = rng.below(100) + 1;
        next.record_write(Direction::TargetToViewer, added)
            .expect("write");
        assert_eq!(next.bytes(Direction::TargetToViewer), added);
        assert_eq!(session.bytes(Direction::TargetToViewer), old[1]);
        crate::fv::hit("101");
        if huge {
            crate::fv::hit("101/B1");
        }
    }
}
