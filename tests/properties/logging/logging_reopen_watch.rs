// attach: crates/adapters/src/file_watch.rs
//! Generated log rotations against the real reopen loop, its notification
//! filter and the OS watcher (FV-121).

use super::*;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use tokio::sync::oneshot;
use vnc_relay_application::reload::ports::{ReloadTlsStore, TlsBuildError};
use vnc_relay_application::reload::service::ReloadService;
use vnc_relay_application::reload::snapshot::{self, ReloadSnapshot};
use vnc_relay_application::settings::LogOutput;

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
}

struct Scratch(PathBuf);

impl Scratch {
    fn new(tag: &str) -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let path = std::env::temp_dir().join(format!(
            "vnc-relay-fv-logging-{}-{}-{tag}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).unwrap();
        // The OS watcher reports resolved paths.
        Self(dunce(path.canonicalize().unwrap()))
    }
}

/// Drops the Windows verbatim prefix that `canonicalize` adds.
fn dunce(path: PathBuf) -> PathBuf {
    match path.to_str().and_then(|text| text.strip_prefix(r"\\?\")) {
        Some(plain) => PathBuf::from(plain),
        None => path,
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

type Request = (Duration, oneshot::Sender<()>);

/// Sleeps end only when the test releases them.
struct ManualClock(mpsc::UnboundedSender<Request>);

impl ReloadClock for ManualClock {
    fn sleep(&self, duration: Duration) -> impl Future<Output = ()> + Send {
        let (release, released) = oneshot::channel();
        let _ = self.0.send((duration, release));
        async move {
            let _ = released.await;
        }
    }
}

async fn wait_for(mut ready: impl FnMut() -> bool, context: &str) {
    let deadline = std::time::Instant::now() + Duration::from_secs(20);
    while !ready() {
        assert!(std::time::Instant::now() < deadline, "timed out: {context}");
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
}

fn open_log(path: &Path) -> Arc<JsonLinesEventSink> {
    Arc::new(
        JsonLinesEventSink::open(
            &LogOutput::File(path.to_path_buf()),
            |e| panic!("write: {e}"),
            |e| panic!("reopen: {e}"),
        )
        .unwrap(),
    )
}

fn record(log: &JsonLinesEventSink, value: &str) {
    log.record(&Event::ReloadRestartRequired {
        config_keys: vec![value.to_owned()],
    });
}

fn holds(path: &Path, value: &str) -> bool {
    std::fs::read_to_string(path).is_ok_and(|text| text.contains(&format!("\"{value}\"")))
}

/// Events that must trigger a reopen at once, and events that must not.
fn event(rng: &mut Rng, path: &Path, triggers: bool) -> notify::Event {
    use notify::event::{
        AccessKind, AccessMode, CreateKind, DataChange, EventKind, Flag, MetadataKind, ModifyKind,
        RemoveKind, RenameMode,
    };
    let name = path.file_name().unwrap().to_str().unwrap();
    // Windows names ignore case.
    let target = if cfg!(windows) && rng.below(2) == 0 {
        path.with_file_name(name.to_uppercase())
    } else {
        path.to_path_buf()
    };
    let relevant = |rng: &mut Rng| match rng.below(6) {
        0 => EventKind::Create(CreateKind::File),
        1 => EventKind::Remove(RemoveKind::File),
        2 => EventKind::Modify(ModifyKind::Name(RenameMode::From)),
        3 => EventKind::Modify(ModifyKind::Name(RenameMode::To)),
        4 => EventKind::Modify(ModifyKind::Name(RenameMode::Both)),
        _ => EventKind::Modify(ModifyKind::Name(RenameMode::Any)),
    };
    if triggers {
        if rng.below(8) == 0 {
            return notify::Event::new(EventKind::Other).set_flag(Flag::Rescan);
        }
        return notify::Event::new(relevant(rng)).add_path(target);
    }
    match rng.below(4) {
        0 => notify::Event::new(EventKind::Modify(ModifyKind::Data(DataChange::Any)))
            .add_path(target),
        1 => notify::Event::new(EventKind::Access(AccessKind::Close(AccessMode::Write)))
            .add_path(target),
        2 => notify::Event::new(EventKind::Modify(ModifyKind::Metadata(MetadataKind::Any)))
            .add_path(target),
        _ => notify::Event::new(relevant(rng)).add_path(path.with_file_name("other.log")),
    }
}

/// FV-121: a notified rotation is reopened without waiting; a missed one at the
/// next tick, which is never more than Dp after the previous one.
#[tokio::test]
async fn fv_logging_reopen_loop_follows_notices_and_dp() {
    let cases = if crate::fv::extended() { 120 } else { 10 };
    for seed in 0..cases {
        let mut rng = Rng(seed + 121);
        let dir = Scratch::new("loop");
        let path = dir.0.join("relay.log");
        let poll = Duration::from_secs(5 + rng.below(596) as u64);
        let log = open_log(&path);
        let (queue, _wake) = ChangeQueue::new();
        queue.set_log_targets(vec![WatchTarget::for_path(&path).unwrap()]);
        let (requests, mut sleeps) = mpsc::unbounded_channel::<Request>();
        let (stop, stopped) = watch::channel(false);
        let steps = 4 + rng.below(12);
        let driver = async {
            let (duration, mut release) = sleeps.recv().await.unwrap();
            assert_eq!(duration, poll, "seed {seed}");
            for step in 0..steps {
                let context = format!("seed {seed} step {step}");
                let moved = dir.0.join(format!("moved{step}"));
                let deleted = rng.below(4) == 0;
                record(&log, &format!("before{step}"));
                if deleted {
                    std::fs::remove_file(&path).unwrap();
                } else {
                    std::fs::rename(&path, &moved).unwrap();
                }
                let notified = rng.below(2) == 0;
                if notified {
                    queue.offer_event(&event(&mut rng, &path, true));
                    wait_for(|| path.is_file(), &context).await;
                    // A notice does not push the periodic reopen further away.
                    assert!(sleeps.try_recv().is_err(), "{context}: tick restarted");
                    record(&log, &format!("after{step}"));
                } else {
                    for _ in 0..rng.below(3) {
                        queue.offer_event(&event(&mut rng, &path, false));
                    }
                    tokio::time::sleep(Duration::from_millis(15)).await;
                    assert!(!path.exists(), "{context}: reopened without cause");
                    record(&log, &format!("missed{step}"));
                    release.send(()).unwrap();
                    let (duration, next) = sleeps.recv().await.unwrap();
                    assert_eq!(duration, poll, "{context}");
                    release = next;
                    assert!(path.is_file(), "{context}: not reopened within Dp");
                    record(&log, &format!("after{step}"));
                }
                assert!(holds(&path, &format!("after{step}")), "{context}");
                if !deleted {
                    assert!(holds(&moved, &format!("before{step}")), "{context}");
                    assert!(!holds(&moved, &format!("after{step}")), "{context}");
                    assert_eq!(
                        holds(&moved, &format!("missed{step}")),
                        !notified,
                        "{context}"
                    );
                }
                crate::fv::hit("121");
                if !notified && !deleted {
                    crate::fv::hit("121/B1");
                }
            }
            stop.send(true).unwrap();
            release
        };
        let (_, _held) = tokio::join!(
            reopen_log(
                log.clone(),
                queue.clone(),
                Arc::new(ManualClock(requests)),
                poll,
                stopped,
            ),
            driver
        );
    }
}

struct NoTls;

impl ReloadTlsStore<()> for NoTls {
    fn build(&self, _: &[u8], _: &[u8]) -> Result<(), TlsBuildError> {
        Ok(())
    }
}

/// FV-121: the real watcher registers the log directory with the OS; no tick is
/// ever released, so only the notification can reopen the file.
#[tokio::test]
async fn fv_logging_os_notice_reopens_without_a_tick() {
    let cases = if crate::fv::extended() { 60 } else { 8 };
    let dir = Scratch::new("notify");
    let log_dir = dir.0.join("logs");
    std::fs::create_dir(&log_dir).unwrap();
    let config = dir.0.join("relay.toml");
    let source = "[admin]\naccounts_file = 'accounts.toml'\n[management]\nlisten = '127.0.0.1:18080'\n[status]\nlisten = '127.0.0.1:18081'\n";
    std::fs::write(&config, source).unwrap();
    let settings = config_file::parse_candidate(source.as_bytes(), &dir.0).unwrap();
    let path = log_dir.join("relay.log");
    let log = open_log(&path);
    let files = Arc::new(FsReloadFileStore);
    let registered = register(&config, &settings.settings).unwrap();
    let service = ReloadService::new(
        settings.clone(),
        Arc::new(snapshot::Cell::new(ReloadSnapshot::new(
            settings, None, None,
        ))),
        files.clone(),
        Arc::new(NoTls),
        Arc::new(crate::ticket::TicketJwksStore),
        log.clone(),
    );
    let (requests, _never_released) = mpsc::unbounded_channel();
    let mut watcher = registered
        .into_watcher(
            Arc::new(Mutex::new(service)),
            Duration::from_secs(600),
            ManualClock(requests),
            files,
            log.clone(),
        )
        .unwrap();
    watcher.attach_log(log.clone());
    assert!(!watcher.notify_failed);
    let (stop, stopped) = watch::channel(false);
    let driver = async {
        let mut rng = Rng(0x121);
        for case in 0..cases {
            let moved = log_dir.join(format!("moved{case}"));
            record(&log, &format!("before{case}"));
            if rng.below(3) == 0 {
                std::fs::remove_file(&path).unwrap();
            } else {
                std::fs::rename(&path, &moved).unwrap();
            }
            wait_for(|| path.is_file(), &format!("case {case}: no notice")).await;
            record(&log, &format!("after{case}"));
            // A second notice may reopen the same file again; the line stays.
            assert!(holds(&path, &format!("after{case}")), "case {case}");
            assert!(!holds(&moved, &format!("after{case}")), "case {case}");
            crate::fv::hit("121");
        }
        stop.send(true).unwrap();
    };
    tokio::join!(watcher.run(stopped), driver);
}
