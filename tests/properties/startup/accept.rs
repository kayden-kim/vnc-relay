// attach: crates/adapters/src/listener.rs::tests
// Accept-error classification and first-report retention of the real
// SupervisedListener. Oracle: the OS code table of ops-info-v2 §1.12.
use super::*;

use std::collections::VecDeque;
use std::net::SocketAddr;

struct Rng(u64);

impl Rng {
    fn below(&mut self, bound: u64) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0 % bound
    }

    fn pick(&mut self, items: &[i32]) -> i32 {
        items[self.below(items.len() as u64) as usize]
    }
}

#[cfg(windows)]
const FATAL: &[i32] = &[10009, 10022, 10038, 10045, 10093];
#[cfg(windows)]
const RETRY: &[i32] = &[
    10004, 10035, 10024, 10055, 10050, 995, 10014, 10036, 10053, 10054,
];
#[cfg(target_os = "linux")]
const FATAL: &[i32] = &[9, 22, 88];
#[cfg(target_os = "linux")]
const RETRY: &[i32] = &[4, 11, 23, 24, 12, 105, 95, 100, 101, 103, 110, 113];

struct Script(VecDeque<Option<i32>>);

impl Listener for Script {
    async fn accept(&mut self) -> io::Result<(TcpStream, SocketAddr)> {
        match self.0.pop_front().expect("scripted accept") {
            Some(code) => Err(io::Error::from_raw_os_error(code)),
            // An error without a raw OS code is retried too.
            None => Err(io::Error::other("no OS code")),
        }
    }

    fn local_addr(&self) -> io::Result<SocketAddr> {
        Ok(SocketAddr::from(([127, 0, 0, 1], 1)))
    }
}

#[tokio::test]
async fn fv_startup_only_unrecoverable_codes_are_reported() {
    let mut rng = Rng(0x5eed_0168);
    let rounds = if crate::fv::extended() { 2000 } else { 200 };
    for _ in 0..rounds {
        let script: Vec<Option<i32>> = (0..2 + rng.below(10))
            .map(|_| match rng.below(6) {
                0 => Some(rng.pick(FATAL)),
                1 => None,
                _ => Some(rng.pick(RETRY)),
            })
            .collect();
        let lifecycle = Arc::new(LifecycleService::new());
        assert!(lifecycle.mark_ready());
        let (sender, failed) = watch::channel(None);
        let mut listener = SupervisedListener::new(
            Script(script.iter().copied().collect()),
            "tcp_server",
            sender,
        )
        .revoking(Arc::clone(&lifecycle));
        let mut first = None;
        let mut recoverable = 0;
        for &step in &script {
            let error = listener.accept().await.err().expect("scripted failure");
            assert_eq!(error.raw_os_error(), step);
            let fatal = step.filter(|code| FATAL.contains(code));
            first = first.or(fatal);
            recoverable = if fatal.is_none() { recoverable + 1 } else { 0 };
            assert_eq!(
                failed.borrow().map(|report| report.os_error),
                first,
                "{script:?}"
            );
            assert_eq!(
                lifecycle.readiness(),
                if first.is_some() {
                    Readiness::ListenerFailed
                } else {
                    Readiness::Ready
                }
            );
            crate::fv::hit(if first.is_none() && recoverable >= 2 {
                "168 168/B1"
            } else {
                "168"
            });
        }
    }
}

#[tokio::test]
async fn fv_startup_first_failed_listener_is_kept() {
    let mut rng = Rng(0x5eed_0169);
    const NAMES: [&str; 6] = [
        "status",
        "management",
        "tcp_viewer",
        "tcp_server",
        "ws",
        "wss",
    ];
    let rounds = if crate::fv::extended() { 2000 } else { 200 };
    for round in 0..rounds {
        let (sender, failed) = watch::channel(None);
        let lifecycle = Arc::new(LifecycleService::new());
        // Every seventh round replays the status-then-TCP order.
        let order: Vec<(&str, i32)> = if round % 7 == 0 {
            vec![("status", rng.pick(FATAL)), ("tcp_viewer", rng.pick(FATAL))]
        } else {
            (0..2 + rng.below(5))
                .map(|_| (NAMES[rng.below(6) as usize], rng.pick(FATAL)))
                .collect()
        };
        for (index, &(name, code)) in order.iter().enumerate() {
            let mut listener =
                SupervisedListener::new(Script(VecDeque::from([Some(code)])), name, sender.clone())
                    .revoking(Arc::clone(&lifecycle));
            assert!(listener.accept().await.is_err());
            let report = (*failed.borrow()).expect("reported");
            assert_eq!((report.listener, report.os_error), order[0], "{order:?}");
            assert_eq!(lifecycle.readiness(), Readiness::ListenerFailed);
            if index > 0 {
                crate::fv::hit(if round % 7 == 0 { "169 169/B1" } else { "169" });
            }
        }
    }
}
