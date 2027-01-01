// attach: crates/app/src/relay.rs::tests
// Grace and force of the real RelayService with a live session, on tokio's
// paused clock. Oracle: cli-v1 §1.8 (G, second request) and ops-info-v2 §1.12
// (a failure during a shutdown is not a second request).
use super::*;

struct Rng(u64);

impl Rng {
    fn below(&mut self, bound: u64) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0 % bound
    }
}

#[derive(Clone, Copy, Debug)]
enum Op {
    Request(u64),
    Fatal(u64),
    /// Milliseconds.
    Wait(u64),
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Model {
    Running,
    Grace(u64),
    Force,
}

#[tokio::test(start_paused = true)]
async fn fv_startup_force_only_from_allowed_causes() {
    let mut rng = Rng(0x5eed_0175);
    let rounds = if crate::fv::extended() { 600 } else { 90 };
    for round in 0..rounds {
        let harness = Harness::new(4, 2, 16, &[]);
        let id = format!("ID:{}", 100 + round);
        let (viewer, _viewer_peer, _) = harness.prepare(Role::Viewer, &id, b"").await;
        let first = harness.start(viewer);
        settle().await;
        let (server, _server_peer, _) = harness.prepare(Role::Server, &id, b"").await;
        let second = harness.start(server);
        settle().await;
        assert_eq!(harness.snapshot().active.len(), 1);
        let driver = {
            let harness = harness.clone();
            tokio::spawn(async move { harness.service.drive_shutdown(&harness.runtime).await })
        };
        // Fixed schedules pin the boundaries; the rest are generated.
        let g = 1 + rng.below(5);
        let ops: Vec<Op> = match round % 6 {
            0 => vec![Op::Request(0)],
            1 => vec![Op::Request(g), Op::Wait(g * 1000 - 1), Op::Request(g)],
            2 => vec![Op::Request(g), Op::Wait(g * 1000 - 1), Op::Wait(2)],
            3 => vec![Op::Fatal(g), Op::Fatal(0), Op::Wait(g * 1000 + 1)],
            _ => (0..6)
                .map(|_| match rng.below(4) {
                    0 => Op::Request(rng.below(5)),
                    1 => Op::Fatal(rng.below(5)),
                    _ => Op::Wait(100 * rng.below(30) + 7),
                })
                .collect(),
        };
        let mut model = Model::Running;
        let mut now = 0;
        for (index, &op) in ops.iter().enumerate() {
            let before = model;
            match op {
                Op::Request(secs) => {
                    harness
                        .service
                        .request_shutdown(&harness.runtime, Duration::from_secs(secs));
                    model = match model {
                        Model::Running if secs == 0 => Model::Force,
                        Model::Running => Model::Grace(now + secs * 1000),
                        Model::Grace(_) | Model::Force => Model::Force,
                    };
                }
                Op::Fatal(secs) => {
                    harness.service.request_fatal_shutdown(
                        &harness.runtime,
                        Duration::from_secs(secs),
                        "generated".to_owned(),
                    );
                    if model == Model::Running {
                        model = if secs == 0 {
                            Model::Force
                        } else {
                            Model::Grace(now + secs * 1000)
                        };
                    }
                }
                Op::Wait(millis) => {
                    tokio::time::advance(Duration::from_millis(millis)).await;
                    now += millis;
                    // The timer wheel fires on whole milliseconds.
                    if model == Model::Grace(now) {
                        tokio::time::advance(Duration::from_millis(2)).await;
                        now += 2;
                    }
                    if matches!(model, Model::Grace(deadline) if now > deadline) {
                        model = Model::Force;
                    }
                }
            }
            settle().await;
            let phase = *harness.runtime.lifecycle().borrow();
            let actual_matches = match (model, phase) {
                (Model::Running, RelayLifecycle::Running)
                | (Model::Force, RelayLifecycle::Force)
                | (Model::Grace(_), RelayLifecycle::Grace { .. }) => true,
                _ => false,
            };
            assert!(
                actual_matches,
                "round {round} {ops:?} step {index}: {model:?} {phase:?}"
            );
            let ended = first.is_finished() && second.is_finished();
            assert_eq!(ended, model == Model::Force, "{ops:?} step {index}");
            let forced = harness
                .events()
                .iter()
                .filter(|event| {
                    matches!(
                        event,
                        Event::ShutdownForced {
                            remaining_sessions: 1
                        }
                    )
                })
                .count();
            assert_eq!(forced, usize::from(model == Model::Force), "{ops:?}");
            let became_forced = before != Model::Force && model == Model::Force;
            let mut keys = String::from("175");
            if round % 6 == 1 && index == 2 {
                keys += " 176 176/B1";
            } else if became_forced {
                keys += " 176";
            }
            if matches!(op, Op::Request(secs) if secs > 0) && before == Model::Running {
                keys += " 175/B1";
            }
            crate::fv::hit(&keys);
            if model == Model::Force {
                break;
            }
        }
        harness.stop();
        settle().await;
        first.await.expect("viewer task").ok();
        second.await.expect("server task").ok();
        driver.await.expect("driver");
    }
}
