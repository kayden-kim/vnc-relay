// attach: crates/app/src/lifecycle.rs::tests
// Every order of ready, requested stop, and listener failure. Oracle:
// ops-info-v2 §1.12: the first stop cause stays and ready never follows it.
use super::*;

/// FV-166: all sequences of the three transitions up to the given length.
#[test]
fn fv_startup_first_stop_cause_stays() {
    let longest = if crate::fv::extended() { 9 } else { 5 };
    for length in 1..=longest {
        for code in 0..3_u32.pow(length) {
            let lifecycle = LifecycleService::new();
            let mut ready = false;
            let mut stopped = None;
            let mut digits = code;
            for _ in 0..length {
                match digits % 3 {
                    0 => {
                        let expected = !ready && stopped.is_none();
                        assert_eq!(lifecycle.mark_ready(), expected, "{code}");
                        ready |= expected;
                    }
                    1 => {
                        lifecycle.begin_shutdown();
                        stopped.get_or_insert(Readiness::ShuttingDown);
                    }
                    _ => {
                        lifecycle.listener_failed();
                        stopped.get_or_insert(Readiness::ListenerFailed);
                    }
                }
                digits /= 3;
                let expected = stopped.unwrap_or(if ready {
                    Readiness::Ready
                } else {
                    Readiness::Starting
                });
                assert_eq!(lifecycle.readiness(), expected, "{length} {code}");
            }
            crate::fv::hit("166");
        }
    }
}
