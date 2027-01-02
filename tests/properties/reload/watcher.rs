// attach: crates/adapters/src/file_watch.rs::tests
//! Generated reload, watcher, and config edit sequences against the real
//! `ReloadWatcher`, `ReloadService`, `ConfigEditService`, config loader, and
//! files on disk. Only the OS notification backend, the TLS acceptor (content
//! tag), and the event sink are fixtures. Expected values come from the written
//! files and the reload contract, never from the service's own classification.

use super::*;

use std::collections::VecDeque;
use std::sync::LazyLock;
use std::sync::atomic::AtomicUsize;

use tokio::time::Instant;
use vnc_relay_application::events::Phase;
use vnc_relay_application::management::config::{
    ConfigActor, ConfigChange, ConfigEditError, ConfigEditOutcome, ConfigEditService, ConfigPatch,
    ConfigService, ConfigValue,
};
use vnc_relay_application::reload::Trigger;
use vnc_relay_application::reload::ports::{ReloadTicketKeyStore, RuntimeSettingsSource};
use vnc_relay_application::settings::{ConfigError, ConfigWarning};
use vnc_relay_domain::account::Name;
use vnc_relay_domain::entry_point::{EntryPoint, Role};
use vnc_relay_domain::ticket::KeyList;

use crate::config_edit::{FsConfigFileStore, TomlConfigDocumentGateway};
use crate::ticket::TicketJwksStore;

const SEED: u64 = 0x5eed_0221_0378_0001;
const CONFIG_FILE: &str = "vnc-relay.toml";

const BASE_CONFIG: &str = r#"
[admin]
accounts_file = "admin-accounts.toml"

[management]
listen = "127.0.0.1:18080"
config_edit = true
cert_file = "m.crt"
key_file = "m.key"

[status]
listen = "127.0.0.1:18081"

[relay.tcp_viewer]
enabled = true
listen = "127.0.0.1:5901"
allow = ["127.0.0.1"]

[relay.tcp_server]
enabled = false
listen = "127.0.0.1:5500"
allow = ["127.0.0.1"]

[relay.ticket.viewer]
enabled = true
issuer = "issuer.example"
relay_host = "relay.example"
public_keys_file = "v.jwks"
"#;

/// A WSS listener whose pair is `w.crt` and `w.key`.
const WSS_TABLES: &str = "\n[relay.wss]\nlisten = \"127.0.0.1:5802\"\ncert_file = \"w.crt\"\nkey_file = \"w.key\"\n\n[relay.wss.viewer]\nenabled = true\nallow = [\"127.0.0.1\"]\n";

fn scaled(normal: usize, extended: usize) -> usize {
    if crate::fv::extended() {
        extended
    } else {
        normal
    }
}

/// SplitMix64, so a failing case is replayed by its seed and index.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    fn below(&mut self, limit: usize) -> usize {
        (self.next() % limit as u64) as usize
    }

    fn flag(&mut self) -> bool {
        self.next() & 1 == 1
    }
}

/// `text` with the dotted `key` set.
fn set(text: &str, key: &str, value: impl Into<toml_edit::Value>) -> String {
    let mut doc: toml_edit::DocumentMut = text.parse().expect("generated config is TOML");
    let mut item = doc.as_item_mut();
    for part in key.split('.') {
        item = &mut item[part];
    }
    *item = toml_edit::value(value.into());
    doc.to_string()
}

fn list<I: IntoIterator<Item = S>, S: Into<toml_edit::Value>>(items: I) -> toml_edit::Value {
    toml_edit::Value::Array(toml_edit::Array::from_iter(items))
}

fn allow_text(last: u8) -> String {
    set(
        BASE_CONFIG,
        "relay.tcp_viewer.allow",
        list([format!("127.0.0.{last}")]),
    )
}

/// Distinct valid P-256 public key files.
fn jwks_pool() -> &'static [String] {
    static POOL: LazyLock<Vec<String>> = LazyLock::new(|| {
        (0..4)
            .map(|_| vnc_relay_testkit::ticket::Signer::generate().jwks())
            .collect()
    });
    &POOL
}

fn key_list(text: &str) -> KeyList {
    TicketJwksStore.parse(text.as_bytes()).expect("key file")
}

fn allows(settings: &Settings, last: u8) -> bool {
    settings
        .relay
        .tcp_viewer
        .allow
        .as_ref()
        .is_some_and(|allow| allow.permits(PeerIp::new(IpAddr::from([127, 0, 0, last]))))
}

struct Dir(PathBuf);

impl Dir {
    fn empty() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!(
            "vnc-relay-fv-reload-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("scratch directory");
        Self(dir)
    }

    /// The config, the management pair `c1|k1`, and the first key file.
    fn standard(config: &str) -> Self {
        let dir = Self::empty();
        dir.write(CONFIG_FILE, config);
        dir.write("m.crt", "c1");
        dir.write("m.key", "k1");
        dir.write("v.jwks", &jwks_pool()[0]);
        dir
    }

    fn path(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }

    fn write(&self, name: &str, bytes: impl AsRef<[u8]>) {
        write_file(&self.path(name), bytes.as_ref());
    }

    fn remove(&self, name: &str) {
        match std::fs::remove_file(self.path(name)) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => panic!("remove: {error}"),
            _ => {}
        }
    }

    fn read(&self, name: &str) -> Vec<u8> {
        std::fs::read(self.path(name)).expect("read scratch file")
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn write_file(path: &Path, bytes: &[u8]) {
    std::fs::write(path, bytes).expect("write scratch file");
}

type Hook = Box<dyn FnOnce() + Send>;

/// An acceptor that names the pair it was built from. Content starting with
/// `bad` is refused like a mismatched pair.
#[derive(Default)]
struct ContentTls {
    on_build: Mutex<Option<Hook>>,
}

impl ReloadTlsStore<String> for ContentTls {
    fn build(&self, cert: &[u8], key: &[u8]) -> Result<String, TlsBuildError> {
        let hook = self.on_build.lock().expect("build hook").take();
        if let Some(hook) = hook {
            hook();
        }
        if cert.starts_with(b"bad") || key.starts_with(b"bad") {
            return Err(TlsBuildError {
                detail: "pair mismatch",
            });
        }
        Ok(format!(
            "{}|{}",
            String::from_utf8_lossy(cert),
            String::from_utf8_lossy(key)
        ))
    }
}

/// Returns `true` to keep the sleep pending, so the wake or stop it raised wins.
type SleepHook = Box<dyn FnOnce() -> bool + Send>;

/// The tokio clock with actions that run when a given wait starts.
#[derive(Clone, Default)]
struct Clk(Arc<Mutex<Vec<(Duration, SleepHook)>>>);

impl Clk {
    fn at(&self, duration: Duration, hook: impl FnOnce() -> bool + Send + 'static) {
        self.0
            .lock()
            .expect("clock hooks")
            .push((duration, Box::new(hook)));
    }
}

impl ReloadClock for Clk {
    fn sleep(&self, duration: Duration) -> impl Future<Output = ()> + Send {
        let hook = {
            let mut hooks = self.0.lock().expect("clock hooks");
            hooks
                .iter()
                .position(|(at, _)| *at == duration)
                .map(|index| hooks.remove(index).1)
        };
        let pending = hook.is_some_and(|hook| hook());
        async move {
            if pending {
                std::future::pending::<()>().await;
            } else {
                tokio::time::sleep(duration).await;
            }
        }
    }
}

/// Records each registration and refuses the next `refusals` of them.
#[derive(Clone, Default)]
struct Gate {
    refusals: Arc<Mutex<usize>>,
    calls: Arc<Mutex<Vec<(BTreeSet<PathBuf>, bool)>>>,
    on_watch: Arc<Mutex<Option<Hook>>>,
}

impl Gate {
    fn count(&self) -> usize {
        self.calls.lock().expect("calls").len()
    }
}

impl WatchGateway for Gate {
    fn watch_dirs(
        &mut self,
        required: &BTreeSet<PathBuf>,
        _optional: &BTreeSet<PathBuf>,
    ) -> Result<bool, ReloadWatchError> {
        let hook = self.on_watch.lock().expect("watch hook").take();
        if let Some(hook) = hook {
            hook();
        }
        let accepted = {
            let mut refusals = self.refusals.lock().expect("refusals");
            let accepted = *refusals == 0;
            *refusals = refusals.saturating_sub(1);
            accepted
        };
        self.calls
            .lock()
            .expect("calls")
            .push((required.clone(), accepted));
        if accepted {
            Ok(true)
        } else {
            Err(ReloadWatchError::new("registration refused".to_owned()))
        }
    }
}

struct Entry<A> {
    event: Event,
    at: Instant,
    running: Arc<ReloadSnapshot<A>>,
}

/// Each event with the time and the snapshot published when it was recorded.
struct Journal<A> {
    cell: Arc<snapshot::Cell<A>>,
    entries: Mutex<Vec<Entry<A>>>,
    on_applied: Mutex<Option<Hook>>,
}

impl<A: Send + Sync> EventSink for Journal<A> {
    fn record(&self, event: &Event) {
        self.entries.lock().expect("journal").push(Entry {
            event: event.clone(),
            at: Instant::now(),
            running: self.cell.current(),
        });
        if matches!(event, Event::ReloadApplied { .. }) {
            let hook = self.on_applied.lock().expect("applied hook").take();
            if let Some(hook) = hook {
                hook();
            }
        }
    }
}

impl<A> Journal<A> {
    fn len(&self) -> usize {
        self.entries.lock().expect("journal").len()
    }

    fn events(&self, from: usize) -> Vec<Event> {
        self.entries.lock().expect("journal")[from..]
            .iter()
            .map(|entry| entry.event.clone())
            .collect()
    }

    fn names(&self, from: usize) -> Vec<&'static str> {
        self.events(from).iter().map(Event::name).collect()
    }

    fn count(&self, from: usize, name: &str) -> usize {
        self.names(from).iter().filter(|n| **n == name).count()
    }

    /// The first event at or after `from` that `wanted` accepts, with its time.
    fn first(&self, from: usize, wanted: impl Fn(&Event) -> bool) -> Option<(Instant, Event)> {
        self.entries.lock().expect("journal")[from..]
            .iter()
            .find(|entry| wanted(&entry.event))
            .map(|entry| (entry.at, entry.event.clone()))
    }

    fn published(&self, from: usize) -> Vec<Arc<ReloadSnapshot<A>>> {
        self.entries.lock().expect("journal")[from..]
            .iter()
            .filter(|entry| matches!(entry.event, Event::ReloadApplied { .. }))
            .map(|entry| Arc::clone(&entry.running))
            .collect()
    }
}

struct World<A> {
    watcher: ReloadWatcher<A, Clk>,
    cell: Arc<snapshot::Cell<A>>,
    log: Arc<Journal<A>>,
    service: SharedReload<A>,
    clock: Clk,
    gate: Gate,
    stop_tx: watch::Sender<bool>,
    stop: watch::Receiver<bool>,
    config: PathBuf,
    dir: Dir,
}

impl World<String> {
    fn text(dir: Dir) -> (Self, Arc<ContentTls>) {
        let tls = Arc::new(ContentTls::default());
        (Self::start(dir, tls.clone()), tls)
    }
}

impl<A: Clone + Send + Sync + 'static> World<A> {
    /// The start order of `serve`: config, watch registration, TLS and key
    /// files, service, watcher.
    fn start(dir: Dir, tls: Arc<dyn ReloadTlsStore<A>>) -> Self {
        let config = dir.path(CONFIG_FILE);
        let files = Arc::new(FsReloadFileStore);
        let mut running = config_file::parse_candidate(&dir.read(CONFIG_FILE), &dir.0)
            .expect("valid running config");
        let gate = Gate::default();
        let feed_gate = gate.clone();
        let registered = register_with(&config, &running.settings, |_queue| {
            let feed: Box<dyn WatchGateway> = Box::new(feed_gate);
            Ok(feed)
        })
        .expect("watches register");
        vnc_relay_application::reload::ticket_keys::load(
            &mut running.settings,
            files.as_ref(),
            &TicketJwksStore,
        )
        .expect("running key files");
        let build = |pair: &vnc_relay_application::settings::TlsFiles| {
            tls.build(
                &std::fs::read(&pair.cert_file).expect("certificate"),
                &std::fs::read(&pair.key_file).expect("key"),
            )
            .expect("running TLS pair")
        };
        let wss = running
            .settings
            .relay
            .wss
            .tls
            .as_ref()
            .filter(|_| running.settings.relay.wss.enabled())
            .map(build);
        let management = running.settings.management.tls.as_ref().map(build);
        let cell = Arc::new(snapshot::Cell::new(ReloadSnapshot::new(
            running.clone(),
            wss,
            management,
        )));
        let log = Arc::new(Journal {
            cell: cell.clone(),
            entries: Mutex::default(),
            on_applied: Mutex::default(),
        });
        let poll = running.settings.reload.poll;
        let service = Arc::new(Mutex::new(ReloadService::new(
            running,
            cell.clone(),
            files.clone(),
            tls,
            Arc::new(TicketJwksStore),
            log.clone(),
        )));
        let clock = Clk::default();
        let watcher = registered
            .into_watcher(service.clone(), poll, clock.clone(), files, log.clone())
            .expect("watcher connects");
        gate.calls.lock().expect("calls").clear();
        let (stop_tx, stop) = watch::channel(false);
        Self {
            watcher,
            cell,
            log,
            service,
            clock,
            gate,
            stop_tx,
            stop,
            config,
            dir,
        }
    }

    async fn drain_wakes(&mut self) {
        while self.watcher.wake.try_recv().is_ok() {
            self.watcher.on_wake(&mut self.stop).await;
        }
    }

    async fn tick(&mut self) {
        self.watcher.on_tick(&mut self.stop).await;
    }

    /// An OS notification for `name`, handled like the run loop does.
    async fn notify(&mut self, name: &str) {
        self.watcher.queue.offer_path(&self.dir.path(name));
        self.drain_wakes().await;
    }

    /// Polls until a tick starts no episode.
    async fn settle(&mut self) {
        for _ in 0..6 {
            let from = self.log.len();
            self.drain_wakes().await;
            self.tick().await;
            if self.log.count(from, "reload_change_detected") == 0 {
                return;
            }
        }
        panic!("the watcher does not settle: {:?}", self.log.names(0));
    }

    fn editor(&self) -> ConfigEditService<A> {
        ConfigEditService::new(
            self.service.clone(),
            Arc::new(FsConfigFileStore),
            Arc::new(TomlConfigDocumentGateway),
            self.config.clone(),
            self.dir.0.clone(),
            Arc::new(crate::clock::SystemClock::new()),
            self.log.clone(),
        )
    }
}

fn patch<A: Clone + Send + Sync + 'static>(
    editor: &ConfigEditService<A>,
    changes: Vec<(&str, ConfigValue)>,
) -> Result<ConfigEditOutcome, ConfigEditError> {
    let revision = editor.get().expect("view").revision.expect("readable file");
    editor.patch(
        ConfigActor {
            admin_account: Name::parse("alice").expect("account"),
            peer_ip: PeerIp::new(IpAddr::from([127, 0, 0, 1])),
        },
        ConfigPatch {
            revision,
            changes: changes
                .into_iter()
                .map(|(key, value)| ConfigChange {
                    key: key.to_owned(),
                    value,
                })
                .collect(),
        },
    )
}

fn strings(items: &[&str]) -> ConfigValue {
    ConfigValue::Strings(items.iter().map(|item| (*item).to_owned()).collect())
}

// ---------------------------------------------------------------- FV-221

/// Files of the start, the key each change applies under, and its new content.
fn start_change(index: usize) -> (&'static str, &'static str, String) {
    match index {
        0 => (CONFIG_FILE, "relay.tcp_viewer.allow", allow_text(2)),
        1 => ("m.crt", "management.cert_file", "c2".to_owned()),
        2 => ("m.key", "management.key_file", "k2".to_owned()),
        _ => (
            "v.jwks",
            "relay.ticket.viewer.public_keys_file",
            jwks_pool()[1].clone(),
        ),
    }
}

/// One start in the order of `serve::start`, with `replace(point)` called at
/// each boundary.
fn staged_start(
    dir: &Dir,
    replace: &dyn Fn(usize),
    real_feed: bool,
    gate: &Gate,
) -> (World<String>, Arc<ContentTls>) {
    let config = dir.path(CONFIG_FILE);
    let store = Arc::new(StartupFileStore::default());
    let mut running =
        config_file::parse_candidate(&store.read(&config).expect("startup read"), &dir.0)
            .expect("running config");
    replace(0);
    let registered = if real_feed {
        register(&config, &running.settings)
    } else {
        let gate = gate.clone();
        register_with(&config, &running.settings, |_| {
            let feed: Box<dyn WatchGateway> = Box::new(gate);
            Ok(feed)
        })
    }
    .expect("watches register");
    replace(1);
    let tls = Arc::new(ContentTls::default());
    let management = tls
        .build(
            &store.read(&dir.path("m.crt")).expect("certificate"),
            &store.read(&dir.path("m.key")).expect("key"),
        )
        .expect("pair");
    vnc_relay_application::reload::ticket_keys::load(
        &mut running.settings,
        store.as_ref(),
        &TicketJwksStore,
    )
    .expect("key file");
    replace(2);
    let cell = Arc::new(snapshot::Cell::new(ReloadSnapshot::new(
        running.clone(),
        None,
        Some(management),
    )));
    let log = Arc::new(Journal {
        cell: cell.clone(),
        entries: Mutex::default(),
        on_applied: Mutex::default(),
    });
    let poll = running.settings.reload.poll;
    let service = Arc::new(Mutex::new(ReloadService::new(
        running,
        cell.clone(),
        store.clone(),
        tls.clone(),
        Arc::new(TicketJwksStore),
        log.clone(),
    )));
    replace(3);
    let clock = Clk::default();
    let watcher = registered
        .into_watcher(
            service.clone(),
            poll,
            clock.clone(),
            store.clone(),
            log.clone(),
        )
        .expect("watcher connects");
    replace(4);
    store.finish();
    replace(5);
    let (stop_tx, stop) = watch::channel(false);
    let world = World {
        watcher,
        cell,
        log,
        service,
        clock,
        gate: gate.clone(),
        stop_tx,
        stop,
        config,
        dir: Dir(dir.0.clone()),
    };
    (world, tls)
}

fn assert_running_equals_disk(world: &World<String>, context: &str) {
    let current = world.cell.current();
    let text = |name: &str| String::from_utf8(world.dir.read(name)).expect("text");
    assert_eq!(
        current.management_tls.as_deref(),
        Some(format!("{}|{}", text("m.crt"), text("m.key")).as_str()),
        "{context}"
    );
    assert_eq!(
        current.settings.relay.ticket.viewer.keys,
        key_list(&text("v.jwks")),
        "{context}"
    );
    let disk = config_file::parse_candidate(&world.dir.read(CONFIG_FILE), &world.dir.0)
        .expect("disk config");
    assert_eq!(
        current.settings.relay.tcp_viewer.allow, disk.settings.relay.tcp_viewer.allow,
        "{context}"
    );
}

#[tokio::test(start_paused = true)]
async fn fv_reload_startup_baseline_is_the_bytes_read() {
    // Every subset of replaced files at every boundary of the start, plus
    // rewrites that keep the content.
    let mut cases = Vec::new();
    for mask in 1..16_usize {
        for point in 0..6 {
            cases.push((mask, point, false));
        }
        cases.push((mask, 2, true));
    }
    for (mask, point, same) in cases {
        let context = format!("mask {mask:04b} point {point} same {same}");
        let dir = Dir::standard(BASE_CONFIG);
        let replace = |at: usize| {
            if at == point {
                for index in (0..4).filter(|index| mask & (1 << index) != 0) {
                    let (name, _, content) = start_change(index);
                    if same {
                        dir.write(name, dir.read(name));
                    } else {
                        dir.write(name, content);
                    }
                }
            }
        };
        let gate = Gate::default();
        let (mut world, _) = staged_start(&dir, &replace, false, &gate);
        // The config is read before the first boundary, the other files between
        // boundaries 1 and 2. A later replacement differs from what was read.
        let expected: BTreeSet<&str> = (0..4)
            .filter(|index| !same && mask & (1 << index) != 0 && (*index == 0 || point >= 2))
            .map(|index| start_change(index).1)
            .collect();
        world.tick().await;
        let applied: Vec<BTreeSet<String>> = world
            .log
            .events(0)
            .into_iter()
            .filter_map(|event| match event {
                Event::ReloadApplied { applied, .. } => Some(applied.into_iter().collect()),
                _ => None,
            })
            .collect();
        if expected.is_empty() {
            assert!(applied.is_empty(), "{context}: {applied:?}");
            assert_eq!(world.log.count(0, "reload_change_detected"), 0, "{context}");
        } else {
            let expected: BTreeSet<String> = expected.iter().map(|k| (*k).to_owned()).collect();
            assert_eq!(applied, [expected], "{context}");
        }
        assert_running_equals_disk(&world, &context);
        if point == 2 && mask & 0b1110 != 0 {
            crate::fv::hit("221 221/B1");
        } else {
            crate::fv::hit("221");
        }
    }
}

#[tokio::test]
async fn fv_reload_startup_replacements_reach_the_os_watch() {
    for index in [0, 1, 3] {
        let dir = Dir::standard(BASE_CONFIG);
        let (name, key, content) = start_change(index);
        // Replaced right after the start read every file and before the watcher exists.
        let replace = |at: usize| {
            if at == 2 {
                dir.write(name, &content);
            }
        };
        let (mut world, _) = staged_start(&dir, &replace, true, &Gate::default());
        let waited = tokio::time::timeout(Duration::from_secs(20), async {
            while world.log.count(0, "reload_applied") == 0 {
                world.watcher.wake.recv().await.expect("watch feed alive");
                world.watcher.on_wake(&mut world.stop).await;
            }
        })
        .await;
        assert!(waited.is_ok(), "{name}: {:?}", world.log.names(0));
        let applied = world
            .log
            .first(0, |event| matches!(event, Event::ReloadApplied { .. }));
        match applied.expect("applied").1 {
            Event::ReloadApplied { applied, .. } => assert_eq!(applied, [key], "{name}"),
            other => panic!("{other:?}"),
        }
        assert!(matches!(
            world.log.events(0)[0],
            Event::ReloadChangeDetected {
                source: ChangeSource::OsNotify
            }
        ));
        crate::fv::hit("221");
    }
}

// ---------------------------------------------------------------- FV-222

#[tokio::test(start_paused = true)]
async fn fv_reload_registration_is_retried_at_each_poll_until_it_succeeds() {
    let (mut world, _) = World::text(Dir::standard(BASE_CONFIG));
    let mut rng = Rng(SEED ^ 222);
    let mut allow = 1_u8;
    for case in 0..scaled(24, 400) {
        let refusals = case % 5;
        let through_wake = rng.flag();
        let context = format!("case {case}: refusals {refusals} wake {through_wake}");
        world.gate.calls.lock().expect("calls").clear();
        *world.gate.refusals.lock().expect("refusals") = refusals;
        let from = world.log.len();
        world.watcher.queue.offer_failure("feed lost".to_owned());
        if through_wake {
            world.drain_wakes().await;
            assert_eq!(world.gate.count(), 0, "{context}");
        }
        // Each tick retries while the last attempt failed; none after a success.
        for tick in 0..refusals + 3 {
            let before = world.gate.count();
            world.tick().await;
            let expected = usize::from(tick <= refusals);
            assert_eq!(
                world.gate.count() - before,
                expected,
                "{context} tick {tick}"
            );
            if tick == 0 {
                crate::fv::hit("222 222/B1");
            }
        }
        let accepted: Vec<bool> = world
            .gate
            .calls
            .lock()
            .expect("calls")
            .iter()
            .map(|(_, accepted)| *accepted)
            .collect();
        let mut expected = vec![false; refusals];
        expected.push(true);
        assert_eq!(accepted, expected, "{context}");
        // The feed failure plus one report per refused attempt, and no episode.
        assert_eq!(
            world.log.names(from),
            vec!["reload_watch_failed"; refusals + 1],
            "{context}"
        );
        crate::fv::hit("222");

        // While registration stays refused, the poll still applies a change and
        // the next poll after recovery registers again.
        if case % 4 == 0 {
            allow = if allow == 200 { 1 } else { allow + 1 };
            *world.gate.refusals.lock().expect("refusals") = usize::MAX;
            world.watcher.queue.offer_failure("feed lost".to_owned());
            world.dir.write(CONFIG_FILE, allow_text(allow));
            world.tick().await;
            assert!(allows(&world.cell.current().settings, allow), "{context}");
            *world.gate.refusals.lock().expect("refusals") = 0;
            let before = world.gate.count();
            world.tick().await;
            assert_eq!(world.gate.count() - before, 1, "{context}");
            assert!(
                world
                    .gate
                    .calls
                    .lock()
                    .expect("calls")
                    .last()
                    .expect("call")
                    .1
            );
            crate::fv::hit("222");
        }
    }
}

// ---------------------------------------------------------------- FV-223

const AUX: [&str; 5] = ["m.crt", "m.key", "n.crt", "n.key", "v.jwks"];

#[derive(Clone, Copy, Debug, PartialEq)]
enum Disk {
    Valid { allow: u8, other_pair: bool },
    Syntax,
    Restart { allow: u8 },
}

fn disk_text(config: Disk) -> String {
    match config {
        Disk::Valid { allow, other_pair } => {
            let text = allow_text(allow);
            if other_pair {
                let text = set(&text, "management.cert_file", "n.crt");
                set(&text, "management.key_file", "n.key")
            } else {
                text
            }
        }
        Disk::Syntax => "not = [valid toml\n".to_owned(),
        Disk::Restart { allow } => set(&allow_text(allow), "metrics.enabled", true),
    }
}

/// `None` is a deleted file.
fn aux_content(name: &str, choice: usize) -> Option<String> {
    let jwks = name == "v.jwks";
    let prefix = if name.ends_with(".crt") { "c" } else { "k" };
    match choice % 4 {
        0 | 1 if jwks => Some(jwks_pool()[choice % 4].clone()),
        0 | 1 => Some(format!("{prefix}{}", choice % 4 + 1)),
        2 if jwks => Some("invalid".to_owned()),
        2 => Some("bad".to_owned()),
        _ => None,
    }
}

struct DiskModel {
    config: Disk,
    files: BTreeMap<&'static str, Option<String>>,
}

impl DiskModel {
    fn write(&mut self, dir: &Dir, name: &'static str, content: Option<String>) {
        match &content {
            Some(content) => dir.write(name, content),
            None => dir.remove(name),
        }
        self.files.insert(name, content);
    }

    fn good(&self, name: &str) -> Option<&str> {
        self.files[name]
            .as_deref()
            .filter(|content| *content != "bad" && *content != "invalid")
    }

    /// Whether the files on disk form a candidate that must be in force.
    fn valid(&self) -> Option<(u8, bool)> {
        let Disk::Valid { allow, other_pair } = self.config else {
            return None;
        };
        let pair = if other_pair { "n" } else { "m" };
        self.good(&format!("{pair}.crt"))?;
        self.good(&format!("{pair}.key"))?;
        self.good("v.jwks")?;
        Some((allow, other_pair))
    }
}

#[tokio::test(start_paused = true)]
async fn fv_reload_lost_notifications_still_converge_on_the_disk() {
    let mut judged = 0;
    let sequences = scaled(120, 1500);
    for sequence in 0..sequences {
        let mut rng = Rng(SEED ^ (223 << 32) ^ sequence as u64);
        let dir = Dir::standard(BASE_CONFIG);
        dir.write("n.crt", "c1");
        dir.write("n.key", "k1");
        let (mut world, _) = World::text(dir);
        let mut model = DiskModel {
            config: Disk::Valid {
                allow: 1,
                other_pair: false,
            },
            files: AUX
                .into_iter()
                .map(|name| (name, aux_content(name, 0)))
                .collect(),
        };
        let mut fresh = 10_u8;
        let mut restored_during_validation = false;
        let mut trace = Vec::new();
        // No notification is ever offered: the poll is the only detector.
        for _ in 0..1 + rng.below(8) {
            let op = rng.below(7);
            let name = AUX[rng.below(AUX.len())];
            let choice = rng.below(4);
            let config = match rng.below(6) {
                0 => Disk::Syntax,
                1 => Disk::Restart {
                    allow: 2 + rng.below(4) as u8,
                },
                _ => Disk::Valid {
                    allow: 2 + rng.below(4) as u8,
                    other_pair: rng.below(3) == 0,
                },
            };
            trace.push(format!("{op}:{name}:{choice}:{config:?}"));
            match op {
                0 => {
                    model.config = config;
                    world.dir.write(CONFIG_FILE, disk_text(config));
                }
                1 | 2 => model.write(&world.dir, name, aux_content(name, choice)),
                3 => world.tick().await,
                // A referenced file differs only while the candidate is validated.
                _ => {
                    fresh += 1;
                    model.config = Disk::Valid {
                        allow: fresh,
                        other_pair: matches!(
                            model.config,
                            Disk::Valid {
                                other_pair: true,
                                ..
                            }
                        ),
                    };
                    world.dir.write(CONFIG_FILE, disk_text(model.config));
                    let path = world.dir.path(name);
                    let transient = aux_content(name, choice);
                    world
                        .service
                        .lock()
                        .expect("reload")
                        .arm_before_validation(Box::new(move || match transient {
                            Some(content) => write_file(&path, content.as_bytes()),
                            None => {
                                let _ = std::fs::remove_file(&path);
                            }
                        }));
                    let from = world.log.len();
                    world.tick().await;
                    assert!(
                        world.log.count(from, "reload_change_detected") > 0,
                        "{sequence}: {trace:?}"
                    );
                    restored_during_validation = true;
                    let original = model.files[name].clone();
                    model.write(&world.dir, name, original);
                }
            }
        }
        if rng.flag() {
            for name in AUX {
                if model.good(name).is_none() {
                    model.write(&world.dir, name, aux_content(name, 0));
                }
            }
            if !matches!(model.config, Disk::Valid { .. }) {
                model.config = Disk::Valid {
                    allow: 6,
                    other_pair: rng.flag(),
                };
                world.dir.write(CONFIG_FILE, disk_text(model.config));
            }
        }
        world.settle().await;
        // Nothing invalid was ever in force.
        for published in world.log.published(0) {
            let pair = published.management_tls.as_deref().expect("pair");
            assert!(!pair.contains("bad"), "{sequence}: {trace:?}");
        }
        let Some((allow, other_pair)) = model.valid() else {
            continue;
        };
        judged += 1;
        let current = world.cell.current();
        let pair = if other_pair { "n" } else { "m" };
        let tag = format!(
            "{}|{}",
            model.good(&format!("{pair}.crt")).expect("cert"),
            model.good(&format!("{pair}.key")).expect("key")
        );
        assert!(allows(&current.settings, allow), "{sequence}: {trace:?}");
        assert_eq!(
            current.management_tls.as_deref(),
            Some(tag.as_str()),
            "{sequence}: {trace:?}"
        );
        assert_eq!(
            current.settings.relay.ticket.viewer.keys,
            key_list(model.good("v.jwks").expect("keys")),
            "{sequence}: {trace:?}"
        );
        if restored_during_validation {
            crate::fv::hit("223 223/B1");
        } else {
            crate::fv::hit("223");
        }
    }
    assert!(judged > sequences / 3, "only {judged} stable valid ends");
}

// ---------------------------------------------------------------- FV-224

fn is_result(event: &Event) -> bool {
    matches!(
        event,
        Event::ReloadApplied { .. } | Event::ReloadRejected { .. }
    )
}

/// OPS-041: a lost first wake, followed by a save immediately before or
/// during the stamp gap. Only the final bytes may be published.
#[tokio::test(start_paused = true)]
async fn fv_reload_last_save_restarts_stabilization_after_a_missed_wake() {
    for delay_ms in [299, 301, 399] {
        for invalid in [false, true] {
            let config = |n| {
                let text = set(&allow_text(n), "reload.poll_secs", 5);
                set(&text, "reload.settle_secs", 1)
            };
            let (world, _) = World::text(Dir::standard(&config(1)));
            let queue = Arc::clone(&world.watcher.queue);
            let start = Instant::now();
            let task = tokio::spawn(world.watcher.run(world.stop));
            tokio::time::sleep(Duration::from_millis(1)).await;
            let from = world.log.len();
            let first = Instant::now();
            world.dir.write(CONFIG_FILE, config(2));
            tokio::time::sleep(Duration::from_millis(5000 + delay_ms) - start.elapsed()).await;
            let (detected, _) = world
                .log
                .first(from, |event| {
                    matches!(event, Event::ReloadChangeDetected { .. })
                })
                .expect("the poll detected the missed wake");
            assert!(detected - first <= Duration::from_secs(5));
            assert!(world.log.first(from, is_result).is_none());

            let last = Instant::now();
            let mut text = config(3);
            if invalid {
                text.push_str("\nbad = [\n");
            }
            world.dir.write(CONFIG_FILE, text);
            queue.offer_path(&world.config);
            tokio::time::sleep(Duration::from_secs(1)).await;
            let results: Vec<_> = world
                .log
                .events(from)
                .into_iter()
                .filter(is_result)
                .collect();
            assert_eq!(results.len(), 1, "delay {delay_ms}ms: {results:?}");
            assert_eq!(matches!(results[0], Event::ReloadRejected { .. }), invalid);
            let (resolved, _) = world.log.first(from, is_result).expect("one result");
            assert!((QUIET + GAP..=Duration::from_secs(1)).contains(&(resolved - last)));
            let expected = if invalid { 1 } else { 3 };
            assert!(allows(&world.cell.current().settings, expected));
            world.stop_tx.send_replace(true);
            task.await.expect("watcher task");
            crate::fv::hit("224 224/B1");
        }
    }
}

#[tokio::test(start_paused = true)]
async fn fv_reload_detection_and_result_stay_inside_the_poll_and_settle_limits() {
    const MS: Duration = Duration::from_millis(1);
    let mut rng = Rng(SEED ^ 224);
    for trial in 0..scaled(12, 120) {
        let poll = 5 + rng.below(596) as u64;
        let settle = 1 + rng.below(5) as u64;
        let config = |allow: u8| {
            let text = set(&allow_text(allow), "reload.poll_secs", poll as i64);
            set(&text, "reload.settle_secs", settle as i64)
        };
        let (world, _) = World::text(Dir::standard(&config(1)));
        let World {
            watcher,
            cell,
            log,
            stop_tx,
            stop,
            config: config_path,
            dir,
            ..
        } = world;
        let queue = Arc::clone(&watcher.queue);
        let task = tokio::spawn(watcher.run(stop));
        let (poll, settle) = (Duration::from_secs(poll), Duration::from_secs(settle));
        let mut allow = 1_u8;
        for round in 0..6 {
            let context = format!("trial {trial} round {round} Dp {poll:?} D {settle:?}");
            tokio::time::sleep(MS * rng.below(poll.as_millis() as usize) as u32).await;
            let from = log.len();
            let invalid = rng.below(4) == 0;
            let previous = allow;
            allow += 1;
            let text = |allow: u8| {
                if invalid {
                    format!("{}bad = [\n", config(allow))
                } else {
                    config(allow)
                }
            };
            if round % 2 == 0 {
                // The notification is lost: only the poll can see the save.
                let saved = Instant::now();
                dir.write(CONFIG_FILE, text(allow));
                tokio::time::sleep(poll + settle + Duration::from_secs(1)).await;
                let (detected, _) = log
                    .first(from, |e| matches!(e, Event::ReloadChangeDetected { .. }))
                    .unwrap_or_else(|| panic!("{context}: not detected"));
                assert!(
                    detected - saved <= poll,
                    "{context}: {:?}",
                    detected - saved
                );
                let (resolved, _) = log
                    .first(from, is_result)
                    .unwrap_or_else(|| panic!("{context}: no result"));
                assert!(resolved - detected <= settle, "{context}");
                crate::fv::hit("224");
            } else {
                // Saves keep restarting the quiet window; the bound counts from the last one.
                let saves = 2 + rng.below(20);
                let mut last = Instant::now();
                for save in 0..saves {
                    if save > 0 {
                        tokio::time::sleep(MS * (1 + rng.below(398)) as u32).await;
                    }
                    if save + 1 < saves {
                        dir.write(CONFIG_FILE, config(100 + save as u8));
                    } else {
                        dir.write(CONFIG_FILE, text(allow));
                    }
                    last = Instant::now();
                    queue.offer_path(&config_path);
                }
                tokio::time::sleep(settle + Duration::from_secs(1)).await;
                assert_eq!(
                    log.events(from).iter().filter(|e| is_result(e)).count(),
                    1,
                    "{context}: {:?}",
                    log.names(from)
                );
                let (resolved, _) = log.first(from, is_result).expect("result");
                assert!(
                    resolved - last <= settle,
                    "{context}: {:?}",
                    resolved - last
                );
                crate::fv::hit("224 224/B1");
            }
            let expected = if invalid { previous } else { allow };
            assert!(allows(&cell.current().settings, expected), "{context}");
            if invalid {
                allow = previous;
                // Put the accepted file back so the next round starts from it.
                dir.write(CONFIG_FILE, config(previous));
                tokio::time::sleep(poll + settle + Duration::from_secs(1)).await;
            }
        }
        stop_tx.send_replace(true);
        task.await.expect("watcher task");
    }
}

// ------------------------------------------------------- FV-225, FV-227

#[derive(Clone, Copy, Debug, PartialEq)]
enum At {
    Never,
    BeforeEpisode,
    Quiet,
    Gap,
    Validation,
    TlsBuild,
    Publication,
}

/// Runs `action` at one point of the next episode. `Publication` holds the
/// snapshot read lock so the action lands while publication waits for it.
fn arm(
    world: &World<String>,
    tls: &ContentTls,
    at: At,
    interrupts_quiet: bool,
    action: impl FnOnce() + Send + 'static,
) -> Option<std::thread::JoinHandle<()>> {
    match at {
        At::Never => {}
        At::BeforeEpisode => action(),
        At::Quiet => world.clock.at(QUIET, move || {
            action();
            interrupts_quiet
        }),
        At::Gap => world.clock.at(GAP, move || {
            action();
            false
        }),
        At::Validation => world
            .service
            .lock()
            .expect("reload")
            .arm_before_validation(Box::new(action)),
        At::TlsBuild => *tls.on_build.lock().expect("hook") = Some(Box::new(action)),
        At::Publication => {
            let (held, holding) = std::sync::mpsc::channel();
            let (validating, validation) = std::sync::mpsc::channel();
            let cell = world.cell.clone();
            let reader = std::thread::spawn(move || {
                let mut action = Some(action);
                cell.with_current(&mut |_| {
                    held.send(()).expect("test waits");
                    validation
                        .recv_timeout(Duration::from_secs(20))
                        .expect("validation starts");
                    std::thread::sleep(Duration::from_millis(60));
                    if let Some(action) = action.take() {
                        action();
                    }
                });
            });
            holding.recv().expect("read lock held");
            world
                .service
                .lock()
                .expect("reload")
                .arm_before_validation(Box::new(move || {
                    validating.send(()).expect("reader waits");
                }));
            return Some(reader);
        }
    }
    None
}

#[tokio::test(start_paused = true)]
async fn fv_reload_newer_notified_change_discards_the_older_candidate() {
    let repeats = scaled(1, 8);
    for _ in 0..repeats {
        for at in [
            At::Quiet,
            At::Gap,
            At::Validation,
            At::TlsBuild,
            At::Publication,
        ] {
            for newest in ["valid", "syntax", "tls"] {
                let context = format!("{at:?} newest {newest}");
                let (mut world, tls) = World::text(Dir::standard(BASE_CONFIG));
                let original = world.cell.current();
                world.dir.write(CONFIG_FILE, allow_text(2));
                world.dir.write("m.crt", "c-old");
                let queue = Arc::clone(&world.watcher.queue);
                let dir = world.dir.0.clone();
                let reader = arm(&world, &tls, at, true, move || {
                    match newest {
                        "valid" => {
                            write_file(&dir.join(CONFIG_FILE), allow_text(3).as_bytes());
                            write_file(&dir.join("m.crt"), b"c-new");
                        }
                        "syntax" => write_file(&dir.join(CONFIG_FILE), b"not = [toml\n"),
                        _ => write_file(&dir.join("m.crt"), b"bad"),
                    }
                    queue.offer_path(&dir.join(CONFIG_FILE));
                    queue.offer_path(&dir.join("m.crt"));
                });
                world.tick().await;
                if let Some(reader) = reader {
                    reader.join().expect("reader");
                }
                world.settle().await;
                let published = world.log.published(0);
                let current = world.cell.current();
                if newest == "valid" {
                    assert_eq!(published.len(), 1, "{context}: {:?}", world.log.names(0));
                    assert!(allows(&published[0].settings, 3), "{context}");
                    assert_eq!(current.management_tls.as_deref(), Some("c-new|k1"));
                    assert!(allows(&current.settings, 3), "{context}");
                } else {
                    assert!(published.is_empty(), "{context}: {:?}", world.log.names(0));
                    assert!(Arc::ptr_eq(&original, &current), "{context}");
                    assert!(world.log.count(0, "reload_rejected") > 0, "{context}");
                }
                if at == At::Publication && newest != "valid" {
                    crate::fv::hit("225 225/B1");
                } else {
                    crate::fv::hit("225");
                }
            }
        }
    }
}

#[tokio::test(start_paused = true)]
async fn fv_reload_stop_keeps_the_running_snapshot() {
    let repeats = scaled(1, 8);
    for _ in 0..repeats {
        for at in [
            At::Never,
            At::BeforeEpisode,
            At::Quiet,
            At::Gap,
            At::Validation,
            At::TlsBuild,
            At::Publication,
        ] {
            for kind in ["values", "view_only", "syntax", "restart"] {
                let publishes = matches!(kind, "values" | "view_only");
                if at == At::TlsBuild && kind != "values" || at == At::Publication && !publishes {
                    continue;
                }
                let context = format!("{at:?} {kind}");
                let (mut world, tls) = World::text(Dir::standard(BASE_CONFIG));
                let original = world.cell.current();
                match kind {
                    "values" => {
                        world.dir.write(CONFIG_FILE, allow_text(2));
                        world.dir.write("m.crt", "c2");
                    }
                    // A disabled entry: no runtime value differs, the view does.
                    "view_only" => world.dir.write(
                        CONFIG_FILE,
                        set(BASE_CONFIG, "relay.tcp_server.allow", list(["127.0.0.9"])),
                    ),
                    "syntax" => world.dir.write(CONFIG_FILE, "not = [toml\n"),
                    _ => world
                        .dir
                        .write(CONFIG_FILE, set(&allow_text(2), "metrics.enabled", true)),
                }
                let sender = world.stop_tx.clone();
                let reader = arm(&world, &tls, at, true, move || {
                    sender.send_replace(true);
                });
                world.tick().await;
                if let Some(reader) = reader {
                    reader.join().expect("reader");
                }
                let current = world.cell.current();
                if at == At::Never {
                    // Control: without a stop the same candidate reaches its result.
                    assert_eq!(!Arc::ptr_eq(&original, &current), publishes, "{context}");
                    continue;
                }
                assert!(
                    *world.stop.borrow(),
                    "{context}: the stop point was not reached"
                );
                world.tick().await;
                world.drain_wakes().await;
                assert!(Arc::ptr_eq(&original, &world.cell.current()), "{context}");
                assert_eq!(
                    world.service.lock().expect("reload").running(),
                    original.settings.as_ref(),
                    "{context}"
                );
                assert_eq!(world.log.count(0, "reload_applied"), 0, "{context}");
                if at != At::Publication {
                    assert_eq!(world.log.count(0, "reload_rejected"), 0, "{context}");
                    assert_eq!(
                        world.log.count(0, "reload_restart_required"),
                        0,
                        "{context}"
                    );
                }
                if at == At::Publication {
                    crate::fv::hit("227 227/B1");
                } else {
                    crate::fv::hit("227");
                }
            }
        }
    }
}

// ---------------------------------------------------------------- FV-226

#[tokio::test(start_paused = true)]
async fn fv_reload_rejected_candidate_keeps_its_new_paths_watched() {
    let repeats = scaled(1, 10);
    for repeat in 0..repeats {
        for moved in [
            ["s/m.crt", "s/m.key"].as_slice(),
            &["s/v.jwks"],
            &["s/m.crt", "s/m.key", "s/v.jwks"],
        ] {
            for &broken in moved {
                for missing in [false, true] {
                    for by_notify in [false, true] {
                        let context =
                            format!("{repeat} {moved:?} broken {broken} missing {missing}");
                        let dir = Dir::standard(BASE_CONFIG);
                        std::fs::create_dir_all(dir.path("s")).expect("subdirectory");
                        let (mut world, _) = World::text(dir);
                        let original = world.cell.current();
                        let mut text = allow_text(2);
                        let good = |name: &str| match name {
                            "s/m.crt" => "c2".to_owned(),
                            "s/m.key" => "k2".to_owned(),
                            _ => jwks_pool()[1].clone(),
                        };
                        for &name in moved {
                            let key = match name {
                                "s/m.crt" => "management.cert_file",
                                "s/m.key" => "management.key_file",
                                _ => "relay.ticket.viewer.public_keys_file",
                            };
                            text = set(&text, key, name);
                            if name != broken {
                                world.dir.write(name, good(name));
                            } else if !missing {
                                world.dir.write(name, "bad");
                            }
                        }
                        world.dir.write(CONFIG_FILE, &text);
                        world.tick().await;
                        assert_eq!(world.log.count(0, "reload_rejected"), 1, "{context}");
                        assert!(Arc::ptr_eq(&original, &world.cell.current()), "{context}");
                        let watched = world.service.lock().expect("reload").watched_paths();
                        for &name in moved {
                            assert!(watched.contains(&world.dir.path(name)), "{context}: {name}");
                        }
                        assert!(
                            world
                                .gate
                                .calls
                                .lock()
                                .expect("calls")
                                .last()
                                .expect("watch set refreshed")
                                .0
                                .contains(&world.dir.path("s")),
                            "{context}"
                        );
                        // Only the referenced file is fixed; the config stays as rejected.
                        world.dir.write(broken, good(broken));
                        if by_notify {
                            let generation = world.watcher.queue.generation();
                            world.watcher.queue.offer_path(&world.dir.path(broken));
                            assert!(world.watcher.queue.generation() > generation, "{context}");
                            world.drain_wakes().await;
                        } else {
                            world.tick().await;
                        }
                        assert_eq!(world.log.count(0, "reload_applied"), 1, "{context}");
                        assert!(allows(&world.cell.current().settings, 2), "{context}");
                        if broken == "s/m.crt" {
                            crate::fv::hit("226");
                        } else {
                            crate::fv::hit("226 226/B1");
                        }
                    }
                }
            }
        }
    }
}

// ---------------------------------------------------------------- FV-228

fn pem(name: &str) -> Vec<u8> {
    std::fs::read(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/tls")
            .join(name),
    )
    .expect("TLS fixture")
}

#[tokio::test(start_paused = true)]
async fn fv_reload_invalid_candidate_never_becomes_running() {
    #[derive(Clone)]
    enum Break {
        Config(Vec<u8>),
        NoConfig,
        File(&'static str, Option<Vec<u8>>),
    }
    let base = format!("{BASE_CONFIG}{WSS_TABLES}");
    let text = |from: &str, to: &str| {
        assert!(base.contains(from), "{from}");
        Break::Config(base.replace(from, to).into_bytes())
    };
    let config_key =
        |key: &str, value: toml_edit::Value| Break::Config(set(&base, key, value).into_bytes());
    let private = jwks_pool()[0].replace("\"crv\"", "\"d\":\"AAAA\",\"crv\"");
    let mut oversized = jwks_pool()[0].clone().into_bytes();
    oversized.resize(MAX_KEY_FILE_BYTES as usize + 1, b' ');
    let cert = "management.cert_file";
    let key = "management.key_file";
    let keys = "relay.ticket.viewer.public_keys_file";
    let tls = "tls_file_invalid";
    let ticket = "ticket_keys_invalid";
    let mut cases: Vec<(&str, Break, &str, Option<&str>)> = vec![
        (
            "syntax",
            Break::Config(b"not = [toml\n".to_vec()),
            "config_syntax_error",
            None,
        ),
        (
            "duplicate",
            Break::Config(format!("{base}[status]\n").into_bytes()),
            "config_syntax_error",
            None,
        ),
        (
            "unknown",
            config_key("management.nope", 1_i64.into()),
            "config_unknown_key",
            Some("management.nope"),
        ),
        (
            "type",
            config_key("limits.waiting", "many".into()),
            "config_type_mismatch",
            Some("limits.waiting"),
        ),
        (
            "missing",
            text("accounts_file = \"admin-accounts.toml\"", ""),
            "config_missing_key",
            Some("admin.accounts_file"),
        ),
        (
            "item",
            config_key("relay.tcp_viewer.allow", list(["300.0.0.1"])),
            "config_ip_item_invalid",
            Some("relay.tcp_viewer.allow[0]"),
        ),
        (
            "range",
            config_key("limits.waiting", 0_i64.into()),
            "config_value_out_of_range",
            Some("limits.waiting"),
        ),
        (
            "utf8",
            Break::Config(vec![0xff, 0xfe, b'\n']),
            "config_file_unreadable",
            None,
        ),
        ("gone", Break::NoConfig, "config_file_unreadable", None),
        ("cert gone", Break::File("m.crt", None), tls, Some(cert)),
        (
            "cert text",
            Break::File("m.crt", Some(b"not pem".to_vec())),
            tls,
            Some(cert),
        ),
        (
            "cert other",
            Break::File("m.crt", Some(pem("untrusted-chain.pem"))),
            tls,
            Some(key),
        ),
        ("key gone", Break::File("m.key", None), tls, Some(key)),
        (
            "key text",
            Break::File("m.key", Some(b"not pem".to_vec())),
            tls,
            Some(key),
        ),
        (
            "key other",
            Break::File("m.key", Some(pem("other-key-p256.pem"))),
            tls,
            Some(key),
        ),
        (
            "key type",
            Break::File("m.key", Some(pem("x25519-key.pem"))),
            tls,
            Some(key),
        ),
        ("keys gone", Break::File("v.jwks", None), ticket, Some(keys)),
        (
            "keys empty",
            Break::File("v.jwks", Some(b"{\"keys\":[]}".to_vec())),
            ticket,
            Some(keys),
        ),
        (
            "keys text",
            Break::File("v.jwks", Some(b"nope".to_vec())),
            ticket,
            Some(keys),
        ),
        (
            "keys private",
            Break::File("v.jwks", Some(private.into_bytes())),
            ticket,
            Some(keys),
        ),
        (
            "keys size",
            Break::File("v.jwks", Some(oversized)),
            ticket,
            Some(keys),
        ),
    ];
    for (name, bytes, config_key) in [
        ("w.crt", None, "relay.wss.cert_file"),
        ("w.crt", Some(b"not pem".to_vec()), "relay.wss.cert_file"),
        (
            "w.crt",
            Some(pem("untrusted-chain.pem")),
            "relay.wss.key_file",
        ),
        ("w.key", None, "relay.wss.key_file"),
        (
            "w.key",
            Some(pem("other-key-p256.pem")),
            "relay.wss.key_file",
        ),
        ("w.key", Some(pem("x25519-key.pem")), "relay.wss.key_file"),
    ] {
        cases.push(("wss pair", Break::File(name, bytes), tls, Some(config_key)));
    }
    if crate::fv::extended() {
        let more: Vec<_> = cases.iter().cloned().collect();
        for _ in 0..3 {
            cases.extend(more.iter().cloned());
        }
    }
    let good_files = [
        ("m.crt", pem("server-chain.pem")),
        ("m.key", pem("server-key-p256.pem")),
        ("v.jwks", jwks_pool()[0].clone().into_bytes()),
        ("w.crt", pem("server-chain.pem")),
        ("w.key", pem("server-key-p256.pem")),
    ];
    for (label, broken, reason, expected_key) in cases {
        for dynamic in [false, true] {
            // A broken config has no separate dynamic change to carry.
            if dynamic && !matches!(broken, Break::File(..)) {
                continue;
            }
            let context = format!("{label} dynamic {dynamic}");
            let dir = Dir::standard(&base);
            for (name, bytes) in &good_files {
                dir.write(name, bytes);
            }
            let mut world: World<TlsAcceptor> =
                World::start(dir, Arc::new(crate::tls::RustlsTlsStore));
            let original = world.cell.current();
            if dynamic {
                world.dir.write(
                    CONFIG_FILE,
                    set(&base, "relay.tcp_viewer.allow", list(["127.0.0.2"])),
                );
            }
            match &broken {
                Break::Config(bytes) => world.dir.write(CONFIG_FILE, bytes),
                Break::NoConfig => world.dir.remove(CONFIG_FILE),
                Break::File(name, Some(bytes)) => world.dir.write(name, bytes),
                Break::File(name, None) => world.dir.remove(name),
            }
            world.tick().await;
            let rejections: Vec<_> = world
                .log
                .events(0)
                .into_iter()
                .filter_map(|event| match event {
                    Event::ReloadRejected {
                        reason, config_key, ..
                    } => Some((reason, config_key)),
                    _ => None,
                })
                .collect();
            assert_eq!(
                rejections,
                [(reason.to_owned(), expected_key.map(str::to_owned))],
                "{context}: {:?}",
                world.log.names(0)
            );
            assert_eq!(world.log.count(0, "reload_applied"), 0, "{context}");
            assert!(Arc::ptr_eq(&original, &world.cell.current()), "{context}");
            // With the fault removed the same change is accepted.
            if dynamic {
                for (name, bytes) in &good_files {
                    world.dir.write(name, bytes);
                }
                world.tick().await;
                assert!(allows(&world.cell.current().settings, 2), "{context}");
            }
            if matches!(broken, Break::File(..)) {
                crate::fv::hit("228 228/B1");
            } else {
                crate::fv::hit("228");
            }
        }
    }
}

// ------------------------------------------------------- FV-229, FV-371

/// Restart-only differences from `BASE_CONFIG` with the WS and Mode I tables below.
fn restart_changes() -> Vec<(&'static str, toml_edit::Value)> {
    fn text(value: &str) -> toml_edit::Value {
        value.into()
    }
    fn number(value: i64) -> toml_edit::Value {
        value.into()
    }
    vec![
        ("relay.tcp_viewer.listen", text("127.0.0.1:5902")),
        ("relay.tcp_server.enabled", true.into()),
        ("relay.ws.listen", text("127.0.0.1:5802")),
        ("relay.ws.viewer.enabled", true.into()),
        ("mode1.enabled", true.into()),
        ("mode2.enabled", true.into()),
        ("admin.accounts_file", text("other.toml")),
        ("admin.argon2.memory_kib", number(20_000)),
        ("admin.argon2.iterations", number(3)),
        ("admin.argon2.parallelism", number(2)),
        ("management.listen", text("127.0.0.1:18082")),
        ("management.config_edit", false.into()),
        ("management.login_limit.per_account", number(6)),
        ("management.login_limit.per_source", number(21)),
        ("management.login_limit.window_secs", number(901)),
        ("management.login_limit.lockout_secs", number(901)),
        ("management.session.idle_secs", number(1801)),
        ("management.session.max_lifetime_secs", number(43_201)),
        ("dashboard.poll_secs", number(3)),
        ("dashboard.query_timeout_secs", number(6)),
        ("recent_closed.max_entries", number(101)),
        ("recent_logs.max_entries", number(1001)),
        ("status.listen", text("127.0.0.1:18083")),
        ("metrics.enabled", true.into()),
        ("ip_info.country_db", text("c.mmdb")),
        ("ip_info.asn_db", text("a.mmdb")),
        ("log.output", text("x.log")),
        ("reload.settle_secs", number(6)),
        ("reload.poll_secs", number(31)),
    ]
}

fn restart_base() -> String {
    format!(
        "{BASE_CONFIG}\n[relay.ws]\nlisten = \"127.0.0.1:5801\"\n\n[relay.ws.viewer]\nenabled = false\nallow = [\"127.0.0.1\"]\n\n[mode1]\nenabled = false\nallow_targets = [\"10.0.0.1:5900\"]\n"
    )
}

/// `base` with the dynamic changes of `mask` (never empty) and their keys.
fn with_dynamic(base: &str, mask: usize) -> (String, BTreeSet<String>) {
    let mut text = base.to_owned();
    let mut keys = BTreeSet::new();
    for (bit, (key, value)) in [
        ("relay.tcp_viewer.allow", list(["127.0.0.2"])),
        ("limits.waiting", 7_i64.into()),
        ("timeouts.close_secs", 7_i64.into()),
    ]
    .into_iter()
    .enumerate()
    {
        if mask & (1 << bit) != 0 {
            text = set(&text, key, value);
            keys.insert(key.to_owned());
        }
    }
    (text, keys)
}

fn restart_reports(events: &[Event]) -> Vec<BTreeSet<String>> {
    events
        .iter()
        .filter_map(|event| match event {
            Event::ReloadRestartRequired { config_keys } => {
                Some(config_keys.iter().cloned().collect())
            }
            _ => None,
        })
        .collect()
}

#[tokio::test(start_paused = true)]
async fn fv_reload_restart_difference_holds_back_every_other_change() {
    let base = restart_base();
    for (index, (key, value)) in restart_changes().into_iter().enumerate() {
        let (mut world, _) = World::text(Dir::standard(&base));
        let original = world.cell.current();
        let mask = 1 + index % 7;
        let (text, _) = with_dynamic(&set(&base, key, value), mask);
        let expected = vec![BTreeSet::from([key.to_owned()])];
        world.dir.write(CONFIG_FILE, &text);
        world.tick().await;
        assert_eq!(restart_reports(&world.log.events(0)), expected, "{key}");
        assert!(Arc::ptr_eq(&original, &world.cell.current()), "{key}");
        crate::fv::hit("229");
        // Only a referenced file is replaced while the difference stays.
        for (name, content) in [
            ("m.crt", "c2".to_owned()),
            ("m.key", "k2".to_owned()),
            ("v.jwks", jwks_pool()[1].clone()),
        ] {
            let from = world.log.len();
            world.dir.write(name, content);
            world.tick().await;
            assert_eq!(
                restart_reports(&world.log.events(from)),
                expected,
                "{key} {name}"
            );
            assert_eq!(world.log.count(from, "reload_applied"), 0, "{key} {name}");
            assert!(
                Arc::ptr_eq(&original, &world.cell.current()),
                "{key} {name}"
            );
            crate::fv::hit("229 229/B1");
        }
        // A config edit is refused too and writes nothing.
        let before = world.dir.read(CONFIG_FILE);
        let result = patch(
            &world.editor(),
            vec![("timeouts.close_secs", ConfigValue::Integer(9))],
        );
        match result {
            Err(ConfigEditError::RestartPending { config_keys }) => {
                assert_eq!(config_keys, [key], "{key}");
            }
            other => panic!("{key}: {other:?}"),
        }
        assert_eq!(world.dir.read(CONFIG_FILE), before, "{key}");
        assert!(Arc::ptr_eq(&original, &world.cell.current()), "{key}");
        crate::fv::hit("229");
    }
}

#[tokio::test(start_paused = true)]
async fn fv_reload_reverting_the_restart_keys_applies_the_rest_without_restart() {
    let base = restart_base();
    let changes = restart_changes();
    for case in 0..scaled(24, 300) {
        let mut rng = Rng(SEED ^ (371 << 32) ^ case as u64);
        let mut picked: Vec<usize> = Vec::new();
        while picked.len() < 1 + case % 3 {
            let index = rng.below(changes.len());
            if !picked.contains(&index) {
                picked.push(index);
            }
        }
        let mask = 1 + rng.below(7);
        let candidate = |remaining: &[usize]| {
            let mut text = base.clone();
            for &index in remaining {
                text = set(&text, changes[index].0, changes[index].1.clone());
            }
            with_dynamic(&text, mask)
        };
        let (mut world, _) = World::text(Dir::standard(&base));
        let original = world.cell.current();
        while !picked.is_empty() {
            let context = format!("case {case} remaining {picked:?} mask {mask}");
            let keys: BTreeSet<String> = picked.iter().map(|&i| changes[i].0.to_owned()).collect();
            let from = world.log.len();
            world.dir.write(CONFIG_FILE, candidate(&picked).0);
            world.tick().await;
            assert_eq!(
                restart_reports(&world.log.events(from)),
                [keys],
                "{context}"
            );
            assert!(Arc::ptr_eq(&original, &world.cell.current()), "{context}");
            picked.swap_remove(rng.below(picked.len()));
        }
        let context = format!("case {case} mask {mask}");
        let (text, keys) = candidate(&[]);
        let from = world.log.len();
        world.dir.write(CONFIG_FILE, text);
        world.tick().await;
        let applied: Vec<BTreeSet<String>> = world
            .log
            .events(from)
            .into_iter()
            .filter_map(|event| match event {
                Event::ReloadApplied { applied, .. } => Some(applied.into_iter().collect()),
                _ => None,
            })
            .collect();
        assert_eq!(applied, [keys], "{context}");
        let current = world.cell.current();
        assert_eq!(allows(&current.settings, 2), mask & 1 != 0, "{context}");
        assert_eq!(
            current.settings.limits.waiting == 7,
            mask & 2 != 0,
            "{context}"
        );
        assert_eq!(
            current.settings.timeouts.close == Duration::from_secs(7),
            mask & 4 != 0,
            "{context}"
        );
        crate::fv::hit("371");
    }
}

// ---------------------------------------------------------------- FV-230

#[tokio::test(start_paused = true)]
async fn fv_reload_readers_never_see_a_mixed_generation() {
    // Generation g writes allow 127.0.0.g, the pairs cg|kg and wcg|wkg, and key file g % 4.
    let config = |generation: u8| format!("{}{WSS_TABLES}", allow_text(generation));
    let expected: Arc<Vec<KeyList>> = Arc::new(jwks_pool().iter().map(|t| key_list(t)).collect());
    let dir = Dir::empty();
    dir.write(CONFIG_FILE, config(1));
    dir.write("m.crt", "c1");
    dir.write("m.key", "k1");
    dir.write("v.jwks", &jwks_pool()[1]);
    dir.write("w.crt", "wc1");
    dir.write("w.key", "wk1");
    let (mut world, tls) = World::text(dir);
    let done = Arc::new(AtomicBool::new(false));
    let generation_of = {
        let expected = expected.clone();
        move |snapshot: &ReloadSnapshot<String>| -> Result<u8, String> {
            let generation = (1..=250)
                .find(|g| allows(&snapshot.settings, *g))
                .ok_or("no generation")?;
            let pair = snapshot.management_tls.as_deref().ok_or("no pair")?;
            if pair != format!("c{generation}|k{generation}") {
                return Err(format!("config {generation} with TLS {pair}"));
            }
            if snapshot.wss_tls.as_deref()
                != Some(format!("wc{generation}|wk{generation}").as_str())
            {
                return Err(format!(
                    "config {generation} with WSS {:?}",
                    snapshot.wss_tls
                ));
            }
            if snapshot.settings.relay.ticket.viewer.keys != expected[usize::from(generation) % 4] {
                return Err(format!("config {generation} with other ticket keys"));
            }
            Ok(generation)
        }
    };
    let reader = {
        let (cell, done, generation_of) = (world.cell.clone(), done.clone(), generation_of.clone());
        std::thread::spawn(move || {
            while !done.load(Ordering::SeqCst) {
                generation_of(&cell.current())?;
                std::thread::yield_now();
            }
            Ok::<(), String>(())
        })
    };
    let last = scaled(60, 248) as u8;
    let mut running = 1_u8;
    let mut rng = Rng(SEED ^ 230);
    for generation in 2..=last {
        let broken = rng.below(5) == 0;
        let broken_file = rng.below(5);
        world.dir.write(CONFIG_FILE, config(generation));
        world.dir.write("m.crt", format!("c{generation}"));
        world.dir.write("m.key", format!("k{generation}"));
        world
            .dir
            .write("v.jwks", &jwks_pool()[usize::from(generation) % 4]);
        world.dir.write("w.crt", format!("wc{generation}"));
        world.dir.write("w.key", format!("wk{generation}"));
        if broken {
            match broken_file {
                0 => world.dir.write("m.crt", "bad"),
                1 => world.dir.write("m.key", "bad"),
                2 => world.dir.write("w.crt", "bad"),
                3 => world.dir.write("w.key", "bad"),
                _ => world.dir.write("v.jwks", "bad"),
            }
        } else if generation % 2 == 0 {
            // The first built pair changes again while its read bytes are still being checked.
            let dir = world.dir.0.clone();
            *tls.on_build.lock().expect("hook") = Some(Box::new(move || {
                write_file(&dir.join("w.key"), b"k-later");
            }));
        }
        let from = world.log.len();
        world.tick().await;
        if !broken {
            running = generation;
        }
        assert_eq!(
            generation_of(&world.cell.current()),
            Ok(running),
            "g{generation}"
        );
        let published = world.log.published(from);
        assert_eq!(published.len(), usize::from(!broken), "g{generation}");
        for snapshot in published {
            assert_eq!(generation_of(&snapshot), Ok(generation));
        }
        crate::fv::hit("230 230/B1");
    }
    done.store(true, Ordering::SeqCst);
    assert_eq!(reader.join().expect("reader"), Ok(()));
}

// ---------------------------------------------------------------- FV-233

/// One written IP item with its address interval.
#[derive(Clone, Debug)]
struct Item {
    text: String,
    v6: bool,
    first: u16,
    last: u16,
}

impl Item {
    fn random(rng: &mut Rng) -> Self {
        let v6 = rng.below(3) == 0;
        let host = rng.below(24) as u16;
        let address = |host: u16| {
            if v6 {
                format!("2001:db8::{host:x}")
            } else {
                format!("10.0.0.{host}")
            }
        };
        let (text, first, last) = match rng.below(4) {
            0 => (address(host), host, host),
            1 | 2 => {
                let size = [4, 8, 16][rng.below(3)];
                let first = host / size * size;
                let width: u16 = if v6 { 128 } else { 32 };
                let prefix = width - size.trailing_zeros() as u16;
                (
                    format!("{}/{prefix}", address(first)),
                    first,
                    first + size - 1,
                )
            }
            _ => {
                let end = host + rng.below(5) as u16;
                (format!("{}-{}", address(host), address(end)), host, end)
            }
        };
        Self {
            text,
            v6,
            first,
            last,
        }
    }

    fn overlaps(&self, other: &Self) -> bool {
        self.v6 == other.v6 && self.first <= other.last && other.first <= self.last
    }
}

#[tokio::test(start_paused = true)]
async fn fv_reload_deny_overlapping_an_active_trusted_proxy_is_not_applied() {
    let (mut refused, mut accepted) = (0, 0);
    for case in 0..scaled(80, 1500) {
        let mut rng = Rng(SEED ^ (233 << 32) ^ case as u64);
        // Listener, its trusted proxies, and whether a role is enabled.
        let listeners: Vec<(&str, Vec<Item>, bool)> = ["ws", "wss"]
            .into_iter()
            .enumerate()
            .map(|(index, name)| {
                let items = (0..1 + rng.below(2))
                    .map(|_| Item::random(&mut rng))
                    .collect();
                let mut enabled = rng.flag();
                if case % 4 == 0 && index == 0 {
                    enabled = false;
                }
                (name, items, enabled)
            })
            .collect();
        let deny: Vec<Item> = (0..1 + rng.below(3))
            .map(|_| Item::random(&mut rng))
            .collect();
        let overlap = |enabled_only: bool| {
            deny.iter().position(|entry| {
                listeners.iter().any(|(_, proxies, enabled)| {
                    (!enabled_only || *enabled) && proxies.iter().any(|p| entry.overlaps(p))
                })
            })
        };
        let expected = overlap(true);
        let disabled_overlap = listeners.iter().any(|(_, proxies, enabled)| {
            !enabled
                && proxies
                    .iter()
                    .any(|p| deny.iter().any(|entry| entry.overlaps(p)))
        });
        let mut base = BASE_CONFIG.to_owned();
        for (index, (name, proxies, enabled)) in listeners.iter().enumerate() {
            let role = if rng.flag() { "viewer" } else { "server" };
            base.push_str(&format!(
                "\n[relay.{name}]\nlisten = \"127.0.0.1:{}\"\n",
                5801 + index
            ));
            if *name == "wss" {
                base.push_str("cert_file = \"w.crt\"\nkey_file = \"w.key\"\n");
            }
            base.push_str(&format!(
                "\n[relay.{name}.{role}]\nenabled = {enabled}\nallow = [\"127.0.0.1\"]\n"
            ));
            base = set(
                &base,
                &format!("relay.{name}.trusted_proxies"),
                list(proxies.iter().map(|item| item.text.as_str())),
            );
        }
        let texts: Vec<&str> = deny.iter().map(|item| item.text.as_str()).collect();
        let candidate = set(&base, "relay.deny.sources", list(texts.iter().copied()));
        let context = format!("case {case}: {candidate}");
        let dir = Dir::standard(&candidate);
        dir.write("w.crt", "c1");
        dir.write("w.key", "k1");
        // Start.
        let start = config_file::load_candidate(&dir.path(CONFIG_FILE));
        match expected {
            Some(index) => {
                let diagnostics = start.expect_err(&context);
                assert!(
                    diagnostics.iter().any(|d| {
                        d.error == ConfigError::DenyOverlapsProxy
                            && d.key == format!("relay.deny.sources[{index}]")
                    }),
                    "{context}: {diagnostics:?}"
                );
            }
            None => assert!(start.is_ok(), "{context}: {start:?}"),
        }
        // Reload and edit, from the same listeners without a deny list.
        dir.write(CONFIG_FILE, &base);
        let (mut world, _) = World::text(dir);
        for by_edit in [false, true] {
            let original = world.cell.current();
            let from = world.log.len();
            if by_edit {
                let result = patch(
                    &world.editor(),
                    vec![("relay.deny.sources", strings(&texts))],
                );
                match (expected, result) {
                    (Some(_), Err(ConfigEditError::ConfigInvalid { diagnostics })) => {
                        assert!(
                            diagnostics
                                .iter()
                                .any(|d| d.error == ConfigError::DenyOverlapsProxy),
                            "{context}"
                        );
                        assert_eq!(world.dir.read(CONFIG_FILE), base.as_bytes(), "{context}");
                    }
                    (None, Ok(outcome)) => {
                        assert_eq!(outcome.applied, ["relay.deny.sources"], "{context}");
                    }
                    (_, result) => panic!("{context}: {result:?}"),
                }
            } else {
                world.dir.write(CONFIG_FILE, &candidate);
                world.tick().await;
            }
            let current = world.cell.current();
            if expected.is_some() {
                assert!(Arc::ptr_eq(&original, &current), "{context}");
                assert_eq!(world.log.count(from, "reload_applied"), 0, "{context}");
                if !by_edit {
                    let rejected = world
                        .log
                        .first(from, |e| matches!(e, Event::ReloadRejected { .. }));
                    match rejected.expect("rejected").1 {
                        Event::ReloadRejected { reason, .. } => {
                            assert_eq!(reason, "config_deny_overlaps_proxy", "{context}");
                        }
                        other => panic!("{other:?}"),
                    }
                }
            } else {
                assert_eq!(current.settings.relay.deny.entries().len(), deny.len());
            }
            // Back to the empty list for the second path.
            if !by_edit {
                world.dir.write(CONFIG_FILE, &base);
                world.tick().await;
                assert!(
                    world
                        .cell
                        .current()
                        .settings
                        .relay
                        .deny
                        .entries()
                        .is_empty()
                );
            }
        }
        if expected.is_some() {
            refused += 1;
        } else {
            accepted += 1;
        }
        if disabled_overlap {
            crate::fv::hit("233 233/B1");
        } else {
            crate::fv::hit("233");
        }
    }
    assert!(refused > 10 && accepted > 10, "{refused} {accepted}");
}

// ------------------------------------------------------- FV-256, FV-257

/// The three edited values that the model tracks for the file on disk.
#[derive(Clone, Copy, Debug)]
struct Values {
    allow: u8,
    close: i64,
    waiting: i64,
}

impl Values {
    fn text(self) -> String {
        let text = set(&allow_text(self.allow), "timeouts.close_secs", self.close);
        set(&text, "limits.waiting", self.waiting)
    }

    fn random(rng: &mut Rng) -> Self {
        Self {
            allow: 1 + rng.below(6) as u8,
            close: 2 + rng.below(6) as i64,
            waiting: 2 + rng.below(6) as i64,
        }
    }

    fn assert_running(self, settings: &Settings, context: &str) {
        assert!(allows(settings, self.allow), "{context}: {self:?}");
        assert_eq!(
            settings.timeouts.close,
            Duration::from_secs(self.close as u64),
            "{context}: {self:?}"
        );
        assert_eq!(
            i64::from(settings.limits.waiting),
            self.waiting,
            "{context}"
        );
    }
}

/// One random edit through the management service; returns the new file values.
fn edit_once(editor: &ConfigEditService<String>, mut values: Values, pick: (usize, u8)) -> Values {
    let change = match pick.0 {
        0 => {
            values.allow = pick.1;
            (
                "relay.tcp_viewer.allow",
                strings(&[&format!("127.0.0.{}", pick.1)]),
            )
        }
        1 => {
            values.close = i64::from(pick.1) + 1;
            ("timeouts.close_secs", ConfigValue::Integer(values.close))
        }
        _ => {
            values.waiting = i64::from(pick.1) + 1;
            ("limits.waiting", ConfigValue::Integer(values.waiting))
        }
    };
    patch(editor, vec![change]).expect("valid edit of a valid file");
    values
}

#[tokio::test(start_paused = true)]
async fn fv_reload_edits_and_watch_applies_end_equal_to_the_file() {
    let (mut inside_refresh, mut contended) = (0, 0);
    for case in 0..scaled(80, 1000) {
        let mut rng = Rng(SEED ^ (256 << 32) ^ case as u64);
        let mut disk = Values {
            allow: 1,
            close: 3,
            waiting: 3,
        };
        let mut previous = disk;
        let (mut world, _) = World::text(Dir::standard(&disk.text()));
        let editor = Arc::new(world.editor());
        let mut trace = Vec::new();
        let mut raced = false;
        for _ in 0..2 + rng.below(8) {
            let op = rng.below(7);
            let pick = (rng.below(3), 1 + rng.below(6) as u8);
            trace.push((op, pick));
            match op {
                0 => {
                    previous = disk;
                    disk = edit_once(&editor, disk, pick);
                }
                1 => {
                    previous = disk;
                    disk = Values::random(&mut rng);
                    world.dir.write(CONFIG_FILE, disk.text());
                }
                2 => {
                    std::mem::swap(&mut previous, &mut disk);
                    world.dir.write(CONFIG_FILE, disk.text());
                }
                3 => world.tick().await,
                4 => world.notify(CONFIG_FILE).await,
                // An external save is applied, and an edit lands right after it.
                _ => {
                    previous = disk;
                    disk = Values::random(&mut rng);
                    world.dir.write(CONFIG_FILE, disk.text());
                    let (sender, result) = std::sync::mpsc::channel();
                    let worker = editor.clone();
                    let values = disk;
                    if op == 5 {
                        // Between the apply and the registration of its watch set.
                        *world.gate.on_watch.lock().expect("hook") = Some(Box::new(move || {
                            sender
                                .send(edit_once(&worker, values, pick))
                                .expect("receiver");
                        }));
                    } else {
                        // Waiting on the shared lock while the watcher publishes.
                        *world.log.on_applied.lock().expect("hook") = Some(Box::new(move || {
                            std::thread::spawn(move || {
                                sender
                                    .send(edit_once(&worker, values, pick))
                                    .expect("receiver");
                            });
                        }));
                    }
                    world.tick().await;
                    let fired = if op == 5 {
                        world.gate.on_watch.lock().expect("hook").take().is_none()
                    } else {
                        world.log.on_applied.lock().expect("hook").take().is_none()
                    };
                    if fired {
                        disk = result
                            .recv_timeout(Duration::from_secs(20))
                            .expect("the edit finishes");
                        raced = true;
                        if op == 5 {
                            inside_refresh += 1;
                        } else {
                            contended += 1;
                        }
                    }
                }
            }
        }
        world.settle().await;
        let context = format!("case {case}: {trace:?}");
        disk.assert_running(&world.cell.current().settings, &context);
        if raced {
            crate::fv::hit("256 256/B1");
        } else {
            crate::fv::hit("256");
        }
    }
    assert!(
        inside_refresh > 0 && contended > 0,
        "{inside_refresh} {contended}"
    );
}

#[tokio::test(start_paused = true)]
async fn fv_reload_watcher_does_not_reapply_an_edit() {
    let disk = Values {
        allow: 1,
        close: 3,
        waiting: 3,
    };
    let (mut world, _) = World::text(Dir::standard(&disk.text()));
    let editor = world.editor();
    let mut values = disk;
    let mut rng = Rng(SEED ^ 257);
    for case in 0..scaled(80, 1000) {
        let pick = (rng.below(3), 1 + rng.below(6) as u8);
        let from = world.log.len();
        let before = world.cell.current();
        values = edit_once(&editor, values, pick);
        let edited = world.cell.current();
        let changed = !Arc::ptr_eq(&before, &edited);
        let order: VecDeque<bool> = match case % 4 {
            0 => VecDeque::from([true, false]),
            1 => VecDeque::from([false, true]),
            _ => (0..1 + rng.below(4)).map(|_| rng.flag()).collect(),
        };
        let context = format!("case {case} {pick:?} notify order {order:?}");
        for &by_notify in &order {
            if by_notify {
                world.notify(CONFIG_FILE).await;
            } else {
                world.tick().await;
            }
        }
        let applied: Vec<Trigger> = world
            .log
            .events(from)
            .into_iter()
            .filter_map(|event| match event {
                Event::ReloadApplied { trigger, .. } => Some(trigger),
                _ => None,
            })
            .collect();
        if changed {
            assert_eq!(applied, [Trigger::ConfigEdit], "{context}");
            assert!(Arc::ptr_eq(&edited, &world.cell.current()), "{context}");
        } else {
            assert!(applied.is_empty(), "{context}: {applied:?}");
        }
        values.assert_running(&world.cell.current().settings, &context);
        if !changed {
            continue;
        }
        if order.contains(&true) && order.contains(&false) {
            crate::fv::hit("257 257/B1");
        } else {
            crate::fv::hit("257");
        }
    }
}

// ------------------------------------------------------- FV-374, FV-376

const SOURCES: [(&str, bool); 10] = [
    ("0.0.0.0/0", true),
    ("::/0", true),
    ("0.0.0.0-255.255.255.255", true),
    ("::-ffff:ffff:ffff:ffff:ffff:ffff:ffff:ffff", true),
    ("0.0.0.0/1", false),
    ("::/1", false),
    ("0.0.0.1-255.255.255.255", false),
    ("0.0.0.0-255.255.255.254", false),
    ("10.0.0.0/8", false),
    ("192.0.2.7", false),
];

const TARGETS: [(&str, bool); 7] = [
    ("0.0.0.0/0:5900", true),
    ("[::/0]:5900", true),
    ("0.0.0.0-255.255.255.255:5900", true),
    ("0.0.0.0/1:5900", false),
    ("[::/1]:5900", false),
    ("10.0.0.0/8:5900", false),
    ("vnc.example:5900", false),
];

const ALLOW_KEYS: [&str; 9] = [
    "relay.tcp_viewer.allow",
    "relay.tcp_server.allow",
    "relay.ws.viewer.allow",
    "relay.ws.server.allow",
    "relay.wss.viewer.allow",
    "relay.wss.server.allow",
    "relay.ws.trusted_proxies",
    "relay.wss.trusted_proxies",
    "mode1.allow_targets",
];

fn open_base() -> String {
    let mut text = set(BASE_CONFIG, "relay.tcp_server.enabled", true);
    text.push_str(
        "\n[relay.ws]\nlisten = \"127.0.0.1:5801\"\ntrusted_proxies = [\"10.9.9.9\"]\n\
         \n[relay.wss]\nlisten = \"127.0.0.1:5802\"\ncert_file = \"w.crt\"\nkey_file = \"w.key\"\ntrusted_proxies = [\"10.9.9.9\"]\n\
         \n[mode1]\nenabled = true\nallow_targets = [\"10.9.9.9:5900\"]\n",
    );
    for listener in ["ws", "wss"] {
        for role in ["viewer", "server"] {
            text.push_str(&format!(
                "\n[relay.{listener}.{role}]\nenabled = true\nallow = [\"127.0.0.1\"]\n"
            ));
        }
    }
    text
}

fn warned_key(warning: &ConfigWarning) -> (String, String) {
    match warning {
        ConfigWarning::AllowAllSource { entry_point, item } => (
            match entry_point {
                EntryPoint::TcpViewer => "relay.tcp_viewer.allow",
                EntryPoint::TcpServer => "relay.tcp_server.allow",
                EntryPoint::WsViewer => "relay.ws.viewer.allow",
                EntryPoint::WsServer => "relay.ws.server.allow",
                EntryPoint::WssViewer => "relay.wss.viewer.allow",
                EntryPoint::WssServer => "relay.wss.server.allow",
            }
            .to_owned(),
            item.to_string(),
        ),
        ConfigWarning::TrustAllProxies { listener, item } => (
            format!("relay.{}.trusted_proxies", listener.name()),
            item.to_string(),
        ),
        ConfigWarning::AllowAllTarget { item } => {
            ("mode1.allow_targets".to_owned(), item.to_string())
        }
        other => panic!("unexpected warning {other:?}"),
    }
}

fn warnings_of(events: &[Event]) -> Vec<ConfigWarning> {
    events
        .iter()
        .filter_map(|event| match event {
            Event::ConfigWarning {
                warning,
                phase: Phase::Reload,
            } => Some(warning.clone()),
            _ => None,
        })
        .collect()
}

#[tokio::test(start_paused = true)]
async fn fv_reload_applying_an_allow_all_item_warns() {
    for case in 0..scaled(72, 900) {
        let mut rng = Rng(SEED ^ (374 << 32) ^ case as u64);
        let by_edit = case % 2 == 1;
        let dir = Dir::standard(&open_base());
        dir.write("w.crt", "c1");
        dir.write("w.key", "k1");
        let (mut world, _) = World::text(dir);
        let mut expected = BTreeSet::new();
        // Every key is picked in turn, with a random set of others.
        let mut changes: Vec<(&str, Vec<&str>)> = Vec::new();
        for (index, key) in ALLOW_KEYS.into_iter().enumerate() {
            if index != case / 2 % ALLOW_KEYS.len() && rng.below(4) != 0 {
                continue;
            }
            let pool: &[(&str, bool)] = if key == "mode1.allow_targets" {
                &TARGETS
            } else {
                &SOURCES
            };
            let mut items = Vec::new();
            for _ in 0..1 + rng.below(3) {
                let (item, whole) = pool[rng.below(pool.len())];
                if !items.contains(&item) {
                    items.push(item);
                    if whole {
                        expected.insert((key.to_owned(), item.to_owned()));
                    }
                }
            }
            changes.push((key, items));
        }
        let context = format!("case {case} edit {by_edit}: {changes:?}");
        if by_edit {
            let changes = changes
                .iter()
                .map(|(key, items)| (*key, strings(items)))
                .collect();
            patch(&world.editor(), changes).expect(&context);
        } else {
            let mut text = open_base();
            for (key, items) in &changes {
                text = set(&text, key, list(items.iter().copied()));
            }
            world.dir.write(CONFIG_FILE, text);
            world.tick().await;
        }
        assert_eq!(world.log.count(0, "reload_applied"), 1, "{context}");
        let warnings = warnings_of(&world.log.events(0));
        let warned: BTreeSet<(String, String)> = warnings.iter().map(warned_key).collect();
        assert_eq!(warnings.len(), expected.len(), "{context}: {warnings:?}");
        assert_eq!(warned, expected, "{context}");
        crate::fv::hit("374");
    }
}

#[tokio::test(start_paused = true)]
async fn fv_reload_enabling_a_ticket_with_bypass_paths_warns_and_applies() {
    for bits in 0..16_usize {
        let role = if bits & 1 == 0 {
            Role::Viewer
        } else {
            Role::Server
        };
        let (name, tcp_port) = match role {
            Role::Viewer => ("viewer", 5901),
            Role::Server => ("server", 5500),
        };
        let (tcp, ws, by_edit) = (bits & 2 != 0, bits & 4 != 0, bits & 8 != 0);
        let context = format!("{name} tcp {tcp} ws {ws} edit {by_edit}");
        let base = format!(
            "[admin]\naccounts_file = \"admin-accounts.toml\"\n\n[management]\nlisten = \"127.0.0.1:18080\"\nconfig_edit = true\ncert_file = \"m.crt\"\nkey_file = \"m.key\"\n\n[status]\nlisten = \"127.0.0.1:18081\"\n\n[relay.tcp_{name}]\nenabled = {tcp}\nlisten = \"127.0.0.1:{tcp_port}\"\nallow = [\"127.0.0.1\"]\n\n[relay.ws]\nlisten = \"127.0.0.1:5801\"\n\n[relay.ws.{name}]\nenabled = {ws}\nallow = [\"127.0.0.1\"]\n\n[relay.wss]\nlisten = \"127.0.0.1:5802\"\ncert_file = \"w.crt\"\nkey_file = \"w.key\"\n\n[relay.wss.{name}]\nenabled = true\nallow = [\"127.0.0.1\"]\n\n[relay.ticket.{name}]\nenabled = false\nissuer = \"issuer.example\"\nrelay_host = \"relay.example\"\npublic_keys_file = \"v.jwks\"\n"
        );
        let dir = Dir::standard(&base);
        dir.write("w.crt", "c1");
        dir.write("w.key", "k1");
        let (mut world, _) = World::text(dir);
        let key = format!("relay.ticket.{name}.enabled");
        if by_edit {
            patch(
                &world.editor(),
                vec![(key.as_str(), ConfigValue::Bool(true))],
            )
            .expect(&context);
        } else {
            world.dir.write(CONFIG_FILE, set(&base, &key, true));
            world.tick().await;
        }
        let mut expected = Vec::new();
        if tcp {
            expected.push(ConfigWarning::TicketTcpBypass { role });
        }
        if ws {
            expected.push(ConfigWarning::TicketPlaintextWs { role });
        }
        assert_eq!(warnings_of(&world.log.events(0)), expected, "{context}");
        assert_eq!(world.log.count(0, "reload_applied"), 1, "{context}");
        let current = world.cell.current();
        assert!(
            current.settings.relay.ticket.role(role).enabled,
            "{context}"
        );
        crate::fv::hit("376");
    }
}
