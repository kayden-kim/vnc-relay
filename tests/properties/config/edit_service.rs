// attach: crates/adapters/src/config_edit.rs
//! Generated checks of the configuration edit transaction (FV-241, 245-255, 259, 370).
//! Real `ConfigEditService`, `ReloadService`, TOML gateway and filesystem replacement.

use super::*;

use std::collections::BTreeSet;
use std::net::SocketAddr;
use std::sync::atomic::AtomicUsize;
use std::sync::mpsc;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use vnc_relay_application::events::Event;
use vnc_relay_application::management::config::{
    ConfigActor, ConfigEditError, ConfigEditOutcome, ConfigEditService, ConfigPatch, ConfigService,
    ConfigView,
};
use vnc_relay_application::ports::{Clock, EventSink};
use vnc_relay_application::reload::ports::{ReloadFileStore, ReloadTlsStore, TlsBuildError};
use vnc_relay_application::reload::service::{ReloadOutcome, ReloadService};
use vnc_relay_application::reload::snapshot::{self, ReloadSnapshot};
use vnc_relay_application::reload::{
    ConfigFileState, LastReload, LastReloadOutcome, SharedReload, Trigger,
};
use vnc_relay_application::settings::Settings;
use vnc_relay_domain::account::Name;
use vnc_relay_domain::peer_ip::PeerIp;

struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Self {
        Self(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }
    fn word(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: usize) -> usize {
        (self.word() % n as u64) as usize
    }
    fn range(&mut self, low: u32, high: u32) -> u32 {
        low + self.below((high - low + 1) as usize) as u32
    }
    fn flag(&mut self) -> bool {
        self.word() & 1 == 1
    }
    fn pick<'a, T>(&mut self, items: &'a [T]) -> &'a T {
        &items[self.below(items.len())]
    }
}

fn rounds(default: usize, extended: usize) -> usize {
    if crate::fv::extended() {
        extended
    } else {
        default
    }
}

fn must<T, E: std::fmt::Debug>(result: Result<T, E>) -> T {
    result.unwrap_or_else(|error| panic!("fixture: {error:?}"))
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Contract revision (management-api-v1 §1.13), computed apart from the store.
fn sha(bytes: &[u8]) -> String {
    let hex: String = digest::digest(&SHA256, bytes)
        .as_ref()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    format!("sha256:{hex}")
}

#[derive(Clone, Debug)]
struct Doc {
    tcp_viewer: bool,
    tcp_server: bool,
    ws: [bool; 2],
    wss: [bool; 2],
    mode1: bool,
    mode2: bool,
    config_edit: bool,
    viewer_port: u16,
    server_port: u16,
    ws_port: u16,
    management_port: u16,
    status_port: u16,
    accounts: &'static str,
    iterations: u32,
    idle_secs: u32,
    poll_secs: u32,
    reload_poll: u32,
    recent_closed: u32,
    recent_logs: u32,
    metrics: bool,
    relay_connections: u32,
    waiting: u32,
    connect_secs: u32,
    probes: u32,
    deny: Vec<String>,
}

impl Default for Doc {
    fn default() -> Self {
        Self {
            tcp_viewer: true,
            tcp_server: true,
            ws: [true, false],
            wss: [true, false],
            mode1: true,
            mode2: true,
            config_edit: true,
            viewer_port: 5901,
            server_port: 5500,
            ws_port: 6080,
            management_port: 18080,
            status_port: 18081,
            accounts: "accounts.toml",
            iterations: 2,
            idle_secs: 900,
            poll_secs: 2,
            reload_poll: 5,
            recent_closed: 100,
            recent_logs: 1000,
            metrics: false,
            relay_connections: 100,
            waiting: 50,
            connect_secs: 10,
            probes: 3,
            deny: Vec::new(),
        }
    }
}

fn quoted(items: &[String]) -> String {
    let items: Vec<_> = items.iter().map(|item| format!("\"{item}\"")).collect();
    format!("[{}]", items.join(", "))
}

impl Doc {
    fn text(&self) -> String {
        let mut text = format!(
            "[admin]\naccounts_file = \"{}\"\n[admin.argon2]\niterations = {}\n\
             [management]\nlisten = \"127.0.0.1:{}\"\nconfig_edit = {}\n\
             [management.session]\nidle_secs = {}\n[status]\nlisten = \"127.0.0.1:{}\"\n\
             [dashboard]\npoll_secs = {}\n[recent_closed]\nmax_entries = {}\n\
             [recent_logs]\nmax_entries = {}\n[metrics]\nenabled = {}\n\
             [reload]\npoll_secs = {}\n[limits]\nrelay_connections = {}\nwaiting = {}\n\
             [timeouts]\nconnect_secs = {}\n[keepalive]\ntcp_probes = {}\n",
            self.accounts,
            self.iterations,
            self.management_port,
            self.config_edit,
            self.idle_secs,
            self.status_port,
            self.poll_secs,
            self.recent_closed,
            self.recent_logs,
            self.metrics,
            self.reload_poll,
            self.relay_connections,
            self.waiting,
            self.connect_secs,
            self.probes,
        );
        for (name, on, port) in [
            ("tcp_viewer", self.tcp_viewer, self.viewer_port),
            ("tcp_server", self.tcp_server, self.server_port),
        ] {
            text.push_str(&format!(
                "[relay.{name}]\nenabled = {on}\nlisten = \"127.0.0.1:{port}\"\nallow = [\"127.0.0.1\"]\n"
            ));
        }
        for (name, roles, port) in [("ws", self.ws, self.ws_port), ("wss", self.wss, 6081)] {
            text.push_str(&format!("[relay.{name}]\nlisten = \"127.0.0.1:{port}\"\n"));
            if name == "wss" {
                text.push_str("cert_file = \"cert.pem\"\nkey_file = \"key.pem\"\n");
            }
            for (role, on) in [("viewer", roles[0]), ("server", roles[1])] {
                text.push_str(&format!(
                    "[relay.{name}.{role}]\nenabled = {on}\nallow = [\"127.0.0.1\"]\n\
                     allowed_origins = [\"https://example.test\"]\n"
                ));
            }
        }
        text.push_str(&format!(
            "[relay.deny]\nsources = {}\n[mode1]\nenabled = {}\nallow_targets = [\"127.0.0.1:5900\"]\n[mode2]\nenabled = {}\n",
            quoted(&self.deny),
            self.mode1,
            self.mode2
        ));
        text
    }
}

#[derive(Default)]
struct Events(Mutex<Vec<Event>>);

impl EventSink for Events {
    fn record(&self, event: &Event) {
        lock(&self.0).push(event.clone());
    }
}

#[derive(Default)]
struct Ticks(AtomicU64);

impl Clock for Ticks {
    fn monotonic(&self) -> Duration {
        Duration::from_secs(self.0.load(Ordering::SeqCst))
    }
    fn wall(&self) -> SystemTime {
        UNIX_EPOCH + self.monotonic()
    }
}

/// TLS material is read from the real files; only certificate parsing is faked.
struct Tls;

impl ReloadFileStore for Tls {
    fn read(&self, path: &Path) -> io::Result<Vec<u8>> {
        fs::read(path)
    }
}

impl ReloadTlsStore<()> for Tls {
    fn build(&self, cert: &[u8], _key: &[u8]) -> Result<(), TlsBuildError> {
        if cert == b"bad" {
            Err(TlsBuildError {
                detail: "certificate format",
            })
        } else {
            Ok(())
        }
    }
}

type Hook = Box<dyn FnMut(WriteStage, &Path) -> io::Result<()> + Send>;

/// The real replacement, with the private stage hook and a post-read action.
#[derive(Default)]
struct Store {
    hook: Mutex<Option<Hook>>,
    after_read: Mutex<Option<Box<dyn FnOnce() + Send>>>,
    attempts: AtomicUsize,
    replaced: AtomicUsize,
}

impl Store {
    fn set_hook(&self, hook: impl FnMut(WriteStage, &Path) -> io::Result<()> + Send + 'static) {
        *lock(&self.hook) = Some(Box::new(hook));
    }
    fn clear_hook(&self) {
        *lock(&self.hook) = None;
    }
}

impl ConfigFileStore for Store {
    fn read(&self, path: &Path) -> io::Result<Vec<u8>> {
        let bytes = FsConfigFileStore.read(path);
        let action = lock(&self.after_read).take();
        if let Some(action) = action {
            action();
        }
        bytes
    }
    fn revision(&self, bytes: &[u8]) -> String {
        FsConfigFileStore.revision(bytes)
    }
    fn replace(&self, path: &Path, expected: &str, next: &[u8]) -> Result<(), ConfigReplaceError> {
        self.attempts.fetch_add(1, Ordering::SeqCst);
        let result = replace_file(path, expected, next, |stage, temp| {
            let mut hook = lock(&self.hook);
            match hook.as_mut() {
                Some(hook) => hook(stage, temp),
                None => Ok(()),
            }
        });
        if result.is_ok() {
            self.replaced.fetch_add(1, Ordering::SeqCst);
        }
        result
    }
}

fn actor() -> ConfigActor {
    ConfigActor {
        admin_account: must(Name::parse("alice")),
        peer_ip: PeerIp::from(SocketAddr::from(([127, 0, 0, 1], 4000))),
    }
}

fn request(revision: &str, changes: &[(&str, ConfigValue)]) -> ConfigPatch {
    ConfigPatch {
        revision: revision.to_owned(),
        changes: changes
            .iter()
            .map(|(key, value)| ConfigChange {
                key: (*key).to_owned(),
                value: value.clone(),
            })
            .collect(),
    }
}

fn int(value: u32) -> ConfigValue {
    ConfigValue::Integer(i64::from(value))
}

fn strings(values: &[&str]) -> ConfigValue {
    ConfigValue::Strings(values.iter().map(|value| (*value).to_owned()).collect())
}

fn text_value(value: &str) -> ConfigValue {
    ConfigValue::String(value.to_owned())
}

#[derive(Debug, PartialEq)]
struct State {
    bytes: Option<Vec<u8>>,
    modified: Option<SystemTime>,
    running: Settings,
    last: Option<LastReload>,
    replaced: usize,
}

struct Fx {
    dir: PathBuf,
    path: PathBuf,
    reload: SharedReload<()>,
    service: Arc<ConfigEditService<()>>,
    store: Arc<Store>,
    events: Arc<Events>,
    clock: Arc<Ticks>,
}

impl Fx {
    fn new(text: &str) -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let dir = std::env::temp_dir().join(format!(
            "vnc-relay-fv-config-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        must(fs::create_dir(&dir));
        must(fs::write(dir.join("cert.pem"), b"cert"));
        must(fs::write(dir.join("key.pem"), b"key"));
        let path = dir.join("relay.toml");
        must(fs::write(&path, text));
        let candidate = TomlConfigDocumentGateway
            .parse(text.as_bytes(), &dir)
            .unwrap_or_else(|diagnostics| panic!("fixture: {diagnostics:?}\n{text}"));
        let events = Arc::new(Events::default());
        let clock = Arc::new(Ticks::default());
        let cell = Arc::new(snapshot::Cell::new(ReloadSnapshot::new(
            candidate.clone(),
            None,
            None,
        )));
        let tls = Arc::new(Tls);
        let reload = Arc::new(Mutex::new(ReloadService::new(
            candidate,
            cell,
            tls.clone(),
            tls,
            Arc::new(crate::ticket::TicketJwksStore),
            events.clone(),
        )));
        let store = Arc::new(Store::default());
        let service = Arc::new(ConfigEditService::new(
            Arc::clone(&reload),
            store.clone(),
            Arc::new(TomlConfigDocumentGateway),
            path.clone(),
            dir.clone(),
            clock.clone(),
            events.clone(),
        ));
        Self {
            dir,
            path,
            reload,
            service,
            store,
            events,
            clock,
        }
    }

    fn bytes(&self) -> Vec<u8> {
        must(fs::read(&self.path))
    }
    fn revision(&self) -> String {
        sha(&self.bytes())
    }
    fn write(&self, bytes: impl AsRef<[u8]>) {
        must(fs::write(&self.path, bytes));
    }
    fn view(&self) -> ConfigView {
        must(self.service.get())
    }
    fn patch(
        &self,
        revision: &str,
        changes: &[(&str, ConfigValue)],
    ) -> Result<ConfigEditOutcome, ConfigEditError> {
        self.service.patch(actor(), request(revision, changes))
    }
    fn state(&self) -> State {
        let reload = lock(&self.reload);
        State {
            bytes: fs::read(&self.path).ok(),
            modified: fs::metadata(&self.path).and_then(|m| m.modified()).ok(),
            running: reload.running().clone(),
            last: reload.last_reload().cloned(),
            replaced: self.store.replaced.load(Ordering::SeqCst),
        }
    }
    /// Edit events since `mark`.
    fn audits(&self, mark: usize) -> Vec<Event> {
        lock(&self.events.0)
            .iter()
            .skip(mark)
            .filter(|event| {
                matches!(
                    event,
                    Event::ConfigEdited { .. }
                        | Event::ConfigEditRejected { .. }
                        | Event::ReloadApplied { .. }
                )
            })
            .cloned()
            .collect()
    }
    fn mark(&self) -> usize {
        lock(&self.events.0).len()
    }
    fn temps(&self) -> usize {
        must(fs::read_dir(&self.dir))
            .flatten()
            .filter(|entry| entry.file_name().to_string_lossy().ends_with(".tmp"))
            .count()
    }
    fn watch(&self) -> ReloadOutcome {
        let at = self.clock.wall();
        let bytes = fs::read(&self.path);
        let mut reload = lock(&self.reload);
        match bytes {
            Ok(bytes) => reload.handle_config(
                TomlConfigDocumentGateway.parse(&bytes, &self.dir),
                &|| true,
                at,
            ),
            Err(_) => reload.handle_unreadable(&|| true, at),
        }
    }
}

impl Drop for Fx {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

fn value_of(view: &ConfigView, key: &str) -> ConfigValue {
    view.items
        .iter()
        .find(|item| item.key == key)
        .unwrap_or_else(|| panic!("missing item {key}"))
        .value
        .clone()
}

/// Exactly one rejection with the contract reason and the requested keys, no success.
fn assert_rejected(fx: &Fx, mark: usize, expected: &str, keys: &[&str], context: &str) {
    let audits = fx.audits(mark);
    match audits.as_slice() {
        [
            Event::ConfigEditRejected {
                reason,
                config_keys,
                ..
            },
        ] => {
            assert_eq!(reason, expected, "{context}");
            let keys: Vec<String> = keys.iter().map(|key| (*key).to_owned()).collect();
            assert_eq!(config_keys.as_ref(), Some(&keys), "{context}");
        }
        other => panic!("{context}: expected one rejection, got {other:?}"),
    }
}

/// management-api-v1 §1.14: the 38 editable keys.
const EDITABLE: [&str; 38] = [
    "relay.tcp_viewer.allow",
    "relay.tcp_server.allow",
    "relay.ws.viewer.allow",
    "relay.ws.server.allow",
    "relay.wss.viewer.allow",
    "relay.wss.server.allow",
    "relay.ws.viewer.allowed_origins",
    "relay.ws.server.allowed_origins",
    "relay.wss.viewer.allowed_origins",
    "relay.wss.server.allowed_origins",
    "relay.ws.trusted_proxies",
    "relay.wss.trusted_proxies",
    "mode1.allow_targets",
    "limits.relay_connections",
    "limits.admin_connections",
    "limits.waiting",
    "limits.buffer_bytes",
    "limits.ws_message_bytes",
    "timeouts.handshake_secs",
    "timeouts.tls_upgrade_secs",
    "timeouts.wait_secs",
    "timeouts.connect_secs",
    "timeouts.close_secs",
    "timeouts.shutdown_grace_secs",
    "keepalive.tcp_idle_secs",
    "keepalive.tcp_interval_secs",
    "keepalive.tcp_probes",
    "keepalive.ws_ping_secs",
    "keepalive.ws_pong_timeout_secs",
    "relay.ticket.viewer.enabled",
    "relay.ticket.viewer.issuer",
    "relay.ticket.viewer.relay_host",
    "relay.ticket.viewer.max_lifetime_secs",
    "relay.ticket.server.enabled",
    "relay.ticket.server.issuer",
    "relay.ticket.server.relay_host",
    "relay.ticket.server.max_lifetime_secs",
    "relay.deny.sources",
];

fn editable_in(doc: &Doc, key: &str) -> bool {
    match key {
        "relay.tcp_viewer.allow" => doc.tcp_viewer,
        "relay.tcp_server.allow" => doc.tcp_server,
        "relay.ws.viewer.allow" | "relay.ws.viewer.allowed_origins" => doc.ws[0],
        "relay.ws.server.allow" | "relay.ws.server.allowed_origins" => doc.ws[1],
        "relay.wss.viewer.allow" | "relay.wss.viewer.allowed_origins" => doc.wss[0],
        "relay.wss.server.allow" | "relay.wss.server.allowed_origins" => doc.wss[1],
        "relay.ws.trusted_proxies" => doc.ws[0] || doc.ws[1],
        "relay.wss.trusted_proxies" => doc.wss[0] || doc.wss[1],
        "mode1.allow_targets" => doc.mode1,
        key if key.starts_with("relay.ticket.viewer.") => doc.ws[0] || doc.wss[0],
        key if key.starts_with("relay.ticket.server.") => doc.ws[1] || doc.wss[1],
        _ => true,
    }
}

/// A value inside the contract range for each editable key.
fn sample(key: &str) -> ConfigValue {
    match key.rsplit('.').next().unwrap_or_default() {
        "allow" => strings(&["127.0.0.2"]),
        "allowed_origins" => strings(&["https://other.test"]),
        "trusted_proxies" => strings(&["10.0.0.1"]),
        "allow_targets" => strings(&["127.0.0.1:5901"]),
        "sources" => strings(&["192.0.2.1"]),
        "enabled" => ConfigValue::Bool(false),
        "issuer" | "relay_host" => text_value("relay.example"),
        "max_lifetime_secs" => int(90),
        "relay_connections" => int(100),
        "admin_connections" => int(32),
        "waiting" => int(40),
        "buffer_bytes" => int(65_536),
        "ws_message_bytes" => int(131_072),
        "wait_secs" => int(100),
        "shutdown_grace_secs" => int(3),
        "tcp_idle_secs" => int(90),
        "tcp_probes" => int(4),
        _ => int(20),
    }
}

fn topology(rng: &mut Rng) -> Doc {
    Doc {
        tcp_viewer: rng.flag(),
        tcp_server: rng.flag(),
        ws: [rng.flag(), rng.flag()],
        wss: [rng.flag(), rng.flag()],
        mode1: rng.flag(),
        ..Doc::default()
    }
}

/// FV-241: GET separates running values, file revision/state and last reload.
#[test]
fn fv_cfg_view_sequences() {
    #[derive(Clone, Copy, PartialEq, Debug)]
    struct Values {
        connect: u32,
        probes: u32,
        waiting: u32,
    }
    #[derive(Clone, Copy, PartialEq, Debug)]
    enum Kind {
        Valid,
        Restart,
        Invalid,
        Syntax,
        NonUtf8,
        Missing,
        Directory,
    }
    fn doc_of(values: Values) -> Doc {
        Doc {
            connect_secs: values.connect,
            probes: values.probes,
            waiting: values.waiting,
            ..Doc::default()
        }
    }
    fn diff(a: Values, b: Values) -> BTreeSet<String> {
        [
            (a.connect != b.connect, "timeouts.connect_secs"),
            (a.probes != b.probes, "keepalive.tcp_probes"),
            (a.waiting != b.waiting, "limits.waiting"),
        ]
        .into_iter()
        .filter(|(differs, _)| *differs)
        .map(|(_, key)| key.to_owned())
        .collect()
    }
    type Last = Option<(SystemTime, LastReloadOutcome, Trigger, BTreeSet<String>)>;

    for seed in 0..rounds(20, 200) as u64 {
        let mut rng = Rng::new(seed + 241);
        let start = Values {
            connect: 10,
            probes: 3,
            waiting: 50,
        };
        let fx = Fx::new(&doc_of(start).text());
        let mut running = start;
        let mut file = start;
        let mut kind = Kind::Valid;
        let mut unwatched = false;
        let mut last: Last = None;
        let mut reached = BTreeSet::new();
        for step in 0..24 {
            fx.clock.0.fetch_add(1, Ordering::SeqCst);
            let now = fx.clock.wall();
            let context = format!("seed {seed} step {step} kind {kind:?}");
            match rng.below(3) {
                0 => {
                    if kind == Kind::Directory {
                        must(fs::remove_dir(&fx.path));
                    }
                    kind = *rng.pick(&[
                        Kind::Valid,
                        Kind::Valid,
                        Kind::Restart,
                        Kind::Invalid,
                        Kind::Syntax,
                        Kind::NonUtf8,
                        Kind::Missing,
                        Kind::Directory,
                    ]);
                    file = if rng.below(3) == 0 {
                        running
                    } else {
                        Values {
                            connect: rng.range(1, 120),
                            probes: rng.range(1, 20),
                            waiting: rng.range(1, 100),
                        }
                    };
                    let mut doc = doc_of(file);
                    match kind {
                        Kind::Valid => fx.write(doc.text()),
                        Kind::Restart => {
                            // Not +1: that is the status port, which would be invalid.
                            doc.management_port += 10;
                            fx.write(doc.text());
                        }
                        Kind::Invalid => {
                            doc.connect_secs = 0;
                            fx.write(doc.text());
                        }
                        Kind::Syntax => fx.write(format!("{}[timeouts\n", doc.text())),
                        Kind::NonUtf8 => {
                            let mut bytes = doc.text().into_bytes();
                            bytes.push(0xff);
                            fx.write(bytes);
                        }
                        Kind::Missing => {
                            let _ = fs::remove_file(&fx.path);
                        }
                        Kind::Directory => {
                            let _ = fs::remove_file(&fx.path);
                            must(fs::create_dir(&fx.path));
                        }
                    }
                    unwatched = true;
                }
                1 if unwatched => {
                    unwatched = false;
                    let outcome = fx.watch();
                    match kind {
                        Kind::Valid if file == running => {
                            assert_eq!(outcome, ReloadOutcome::Unchanged, "{context}");
                        }
                        Kind::Valid => {
                            assert_eq!(outcome, ReloadOutcome::Applied, "{context}");
                            last = Some((
                                now,
                                LastReloadOutcome::Applied,
                                Trigger::FileWatch,
                                diff(running, file),
                            ));
                            running = file;
                        }
                        Kind::Restart => {
                            assert_eq!(outcome, ReloadOutcome::RestartRequired, "{context}");
                            last = Some((
                                now,
                                LastReloadOutcome::RestartRequired,
                                Trigger::FileWatch,
                                BTreeSet::from(["management.listen".to_owned()]),
                            ));
                        }
                        _ => {
                            assert_eq!(outcome, ReloadOutcome::Rejected, "{context}");
                            last = Some((
                                now,
                                LastReloadOutcome::Rejected,
                                Trigger::FileWatch,
                                BTreeSet::new(),
                            ));
                        }
                    }
                }
                _ => {
                    let connect = if rng.below(3) == 0 {
                        running.connect
                    } else {
                        rng.range(1, 120)
                    };
                    let revision = fs::read(&fx.path).map_or_else(|_| sha(b""), |b| sha(&b));
                    let result = fx.patch(&revision, &[("timeouts.connect_secs", int(connect))]);
                    match kind {
                        Kind::Valid => {
                            let next = Values { connect, ..file };
                            let applied: BTreeSet<String> =
                                must(result).applied.into_iter().collect();
                            if next == file {
                                assert!(applied.is_empty(), "{context}: {applied:?}");
                            } else {
                                let expected = diff(running, next);
                                assert_eq!(applied, expected, "{context}");
                                if !expected.is_empty() {
                                    last = Some((
                                        now,
                                        LastReloadOutcome::Applied,
                                        Trigger::ConfigEdit,
                                        expected,
                                    ));
                                }
                                running = next;
                                file = next;
                            }
                        }
                        Kind::Restart => assert!(
                            matches!(result, Err(ConfigEditError::RestartPending { .. })),
                            "{context}: {result:?}"
                        ),
                        _ => assert!(
                            matches!(result, Err(ConfigEditError::FileInvalid { .. })),
                            "{context}: {result:?}"
                        ),
                    }
                }
            }
            let view = fx.view();
            let (state, keys) = match kind {
                Kind::Valid if file == running => (ConfigFileState::InEffect, BTreeSet::new()),
                Kind::Valid => (ConfigFileState::Pending, diff(running, file)),
                Kind::Restart => (
                    ConfigFileState::RestartRequired,
                    BTreeSet::from(["management.listen".to_owned()]),
                ),
                Kind::Invalid | Kind::Syntax => (ConfigFileState::Invalid, BTreeSet::new()),
                Kind::NonUtf8 | Kind::Missing | Kind::Directory => {
                    (ConfigFileState::Unreadable, BTreeSet::new())
                }
            };
            let context = format!("seed {seed} step {step} kind {kind:?} {view:?}");
            assert_eq!(view.file.state, state, "{context}");
            assert_eq!(
                view.file
                    .config_keys
                    .iter()
                    .cloned()
                    .collect::<BTreeSet<_>>(),
                keys,
                "{context}"
            );
            assert_eq!(
                view.file.diagnostics.is_empty(),
                state != ConfigFileState::Invalid,
                "{context}"
            );
            assert_eq!(
                view.revision,
                fs::read(&fx.path).ok().map(|b| sha(&b)),
                "{context}"
            );
            assert_eq!(view.as_of, fx.clock.wall(), "{context}");
            assert!(view.edit_enabled, "{context}");
            let observed = view.last_reload.as_ref().map(|l| {
                (
                    l.at,
                    l.result,
                    l.trigger,
                    l.config_keys.iter().cloned().collect::<BTreeSet<_>>(),
                )
            });
            assert_eq!(observed, last, "{context}");
            assert_eq!(
                value_of(&view, "timeouts.connect_secs"),
                int(running.connect),
                "{context}"
            );
            assert_eq!(
                value_of(&view, "keepalive.tcp_probes"),
                int(running.probes),
                "{context}"
            );
            assert_eq!(
                value_of(&view, "limits.waiting"),
                int(running.waiting),
                "{context}"
            );
            assert_eq!(
                value_of(&view, "management.listen"),
                text_value("127.0.0.1:18080"),
                "{context}"
            );
            assert_eq!(fx.view(), view, "{context}: GET must not change anything");
            reached.insert(format!("{state:?}"));
            if matches!(
                state,
                ConfigFileState::Invalid | ConfigFileState::Unreadable
            ) {
                crate::fv::hit("241 241/B1");
            } else {
                crate::fv::hit("241");
            }
        }
        assert!(
            reached.len() >= 2,
            "seed {seed}: generator stuck {reached:?}"
        );
    }
}

/// FV-245: the running edit switch decides, not the file.
#[test]
fn fv_cfg_edit_switch() {
    for seed in 0..rounds(30, 300) as u64 {
        let mut rng = Rng::new(seed + 245);
        let running_on = rng.below(4) == 0;
        let base = Doc {
            config_edit: running_on,
            ..Doc::default()
        };
        let fx = Fx::new(&base.text());
        let initial = fx.revision();
        let mut file = base.clone();
        file.config_edit = if running_on { false } else { rng.below(4) != 0 };
        if rng.flag() {
            file.connect_secs = rng.range(11, 120);
        }
        let flipped = file.config_edit != running_on;
        fx.write(file.text());
        if rng.flag() {
            fx.watch();
        }
        let change = [("keepalive.tcp_probes", int(rng.range(4, 20)))];
        let revision = if rng.flag() {
            fx.revision()
        } else {
            initial.clone()
        };
        let unreadable = !running_on && rng.below(5) == 0;
        if unreadable {
            must(fs::remove_file(&fx.path));
        }
        let before = fx.state();
        let mark = fx.mark();
        let result = fx.patch(&revision, &change);
        let context = format!("seed {seed} running {running_on} file {}", file.config_edit);
        assert_eq!(fx.view().edit_enabled, running_on, "{context}");
        assert_eq!(fx.state(), before, "{context}");
        if running_on {
            // The file switched edits off, but the running switch is still on.
            let expected = if revision == fx.revision() {
                "config_restart_pending"
            } else {
                "config_conflict"
            };
            assert_eq!(
                result.map_err(|e| e.code()).err(),
                Some(expected),
                "{context}"
            );
            crate::fv::hit("245");
            continue;
        }
        assert_eq!(result, Err(ConfigEditError::EditDisabled), "{context}");
        assert_rejected(
            &fx,
            mark,
            "config_edit_disabled",
            &["keepalive.tcp_probes"],
            &context,
        );
        assert_eq!(fx.store.attempts.load(Ordering::SeqCst), 0, "{context}");
        if flipped && !unreadable {
            // Restarting from the same file is what enables edits.
            let restarted = Fx::new(&file.text());
            must(restarted.patch(&restarted.revision(), &change));
            crate::fv::hit("245 245/B1");
        } else {
            crate::fv::hit("245");
        }
    }
}

/// FV-246: one key outside the running role/mode set rejects the whole request.
#[test]
fn fv_cfg_forbidden_key_rejects_whole_request() {
    let extras: [(&str, ConfigValue); 14] = [
        ("relay.tcp_viewer.listen", text_value("127.0.0.1:6000")),
        ("relay.ws.listen", text_value("127.0.0.1:6001")),
        ("relay.tcp_viewer.enabled", ConfigValue::Bool(true)),
        ("relay.ws.viewer.enabled", ConfigValue::Bool(true)),
        ("mode1.enabled", ConfigValue::Bool(true)),
        ("management.config_edit", ConfigValue::Bool(true)),
        ("management.listen", text_value("127.0.0.1:6002")),
        ("recent_logs.max_entries", int(10)),
        ("relay.ticket.viewer.public_keys_file", text_value("x.jwks")),
        ("relay.wss.cert_file", text_value("x.pem")),
        ("management.cert_file", text_value("x.pem")),
        ("ip_info.asn_db", text_value("x.mmdb")),
        ("limits.unknown", int(1)),
        ("log.output", text_value("stdout")),
    ];
    for seed in 0..rounds(16, 160) as u64 {
        let mut rng = Rng::new(seed + 246);
        let doc = topology(&mut rng);
        let fx = Fx::new(&doc.text());
        let disabled: Vec<&str> = EDITABLE
            .into_iter()
            .filter(|key| !editable_in(&doc, key))
            .collect();
        for attempt in 0..8 {
            let valid = match rng.below(3) {
                0 => ("limits.waiting", int(rng.range(1, 40))),
                1 => ("timeouts.connect_secs", int(rng.range(11, 120))),
                _ => ("keepalive.tcp_probes", int(rng.range(4, 20))),
            };
            let forbidden = if !disabled.is_empty() && (attempt % 2 == 0) {
                let key = *rng.pick(&disabled);
                (key, sample(key))
            } else {
                rng.pick(&extras).clone()
            };
            let mut changes = [valid.clone(), forbidden.clone()];
            if rng.flag() {
                changes.reverse();
            }
            let before = fx.state();
            let mark = fx.mark();
            let result = fx.patch(&fx.revision(), &changes);
            let context = format!("seed {seed} {doc:?} {changes:?}");
            assert_eq!(result, Err(ConfigEditError::InvalidRequest), "{context}");
            assert_eq!(fx.state(), before, "{context}");
            assert!(fx.audits(mark).is_empty(), "{context}");
            // The same valid change alone is accepted.
            must(fx.patch(&fx.revision(), &[valid.clone()]));
            if valid.0.starts_with("limits.") && forbidden.0.ends_with(".allow") {
                crate::fv::hit("246 246/B1");
            } else {
                crate::fv::hit("246");
            }
        }
        if let Some(key) = disabled.iter().find(|key| key.ends_with(".allow")) {
            let changes = [("limits.waiting", int(7)), (*key, sample(key))];
            let before = fx.state();
            assert_eq!(
                fx.patch(&fx.revision(), &changes),
                Err(ConfigEditError::InvalidRequest),
                "seed {seed} {key}"
            );
            assert_eq!(fx.state(), before, "seed {seed} {key}");
            crate::fv::hit("246 246/B1");
        }
        // Every editable key alone: accepted exactly when its role or mode runs.
        for key in EDITABLE {
            let before = fx.state();
            let result = fx.patch(&fx.revision(), &[(key, sample(key))]);
            if editable_in(&doc, key) {
                assert!(result.is_ok(), "seed {seed} {doc:?} {key}: {result:?}");
            } else {
                assert_eq!(
                    result,
                    Err(ConfigEditError::InvalidRequest),
                    "seed {seed} {doc:?} {key}"
                );
                assert_eq!(fx.state(), before, "seed {seed} {key}");
            }
            crate::fv::hit("246");
        }
    }
}

/// FV-247: the deny list stays editable with every relay entry point off.
#[test]
fn fv_cfg_deny_edit_with_all_entries_off() {
    const POOL: [&str; 5] = [
        "203.0.113.9",
        "198.51.100.0/24",
        "2001:db8::1-2001:db8::ff",
        "::1",
        "192.0.2.1-192.0.2.9",
    ];
    fn subset(rng: &mut Rng) -> Vec<String> {
        POOL.iter()
            .filter(|_| rng.below(3) == 0)
            .map(|item| (*item).to_owned())
            .collect()
    }
    for seed in 0..rounds(24, 200) as u64 {
        let mut rng = Rng::new(seed + 247);
        let mut initial = subset(&mut rng);
        if initial.is_empty() {
            initial.push((*rng.pick(&POOL)).to_owned());
        }
        let doc = Doc {
            tcp_viewer: false,
            tcp_server: false,
            ws: [false; 2],
            wss: [false; 2],
            mode1: rng.flag(),
            mode2: rng.flag(),
            deny: initial.clone(),
            ..Doc::default()
        };
        let fx = Fx::new(&doc.text());
        let next = if seed % 2 == 0 {
            Vec::new()
        } else {
            subset(&mut rng)
        };
        for key in EDITABLE
            .into_iter()
            .filter(|key| key.starts_with("relay.") && *key != "relay.deny.sources")
        {
            assert_eq!(
                fx.patch(&fx.revision(), &[(key, sample(key))]),
                Err(ConfigEditError::InvalidRequest),
                "seed {seed} {key}"
            );
        }
        let values = ConfigValue::Strings(next.clone());
        let outcome = must(fx.patch(&fx.revision(), &[("relay.deny.sources", values.clone())]));
        let context = format!("seed {seed} {initial:?} -> {next:?}");
        let expected: Vec<String> = if next == initial {
            Vec::new()
        } else {
            vec!["relay.deny.sources".to_owned()]
        };
        assert_eq!(outcome.applied, expected, "{context}");
        assert_eq!(outcome.revision, fx.revision(), "{context}");
        let view = fx.view();
        assert_eq!(value_of(&view, "relay.deny.sources"), values, "{context}");
        assert!(
            view.items
                .iter()
                .any(|item| item.key == "relay.deny.sources" && item.editable),
            "{context}"
        );
        let saved: toml::Table = must(String::from_utf8_lossy(&fx.bytes()).parse());
        let saved: Vec<String> = saved["relay"]["deny"]["sources"]
            .as_array()
            .map(|a| {
                a.iter()
                    .filter_map(|v| v.as_str().map(str::to_owned))
                    .collect()
            })
            .unwrap_or_else(|| panic!("{context}: sources"));
        assert_eq!(saved, next, "{context}");
        if next.is_empty() {
            crate::fv::hit("247 247/B1");
        } else {
            crate::fv::hit("247");
        }
    }
}

/// FV-248: a revision from before any other write never overwrites it.
#[test]
fn fv_cfg_stale_revision_never_overwrites() {
    for seed in 0..rounds(40, 400) as u64 {
        let mut rng = Rng::new(seed + 248);
        let fx = Fx::new(&Doc::default().text());
        let seen = must(fx.view().revision.ok_or("revision"));
        let text = Doc::default().text();
        let kind = rng.below(7);
        match kind {
            0 => fx.write(format!("{text}# operator {}\n", rng.word())),
            1 => fx.write(format!("\u{feff}{text}")),
            2 => fx.write(text.replace('\n', "\r\n")),
            3 => fx.write(format!("{text}\n")),
            4 => fx.write(text.replacen(" = ", "  = ", 1)),
            5 => fx.write(
                Doc {
                    connect_secs: rng.range(11, 120),
                    probes: rng.range(1, 20),
                    ..Doc::default()
                }
                .text(),
            ),
            _ => {
                must(fx.patch(&seen, &[("limits.waiting", int(rng.range(1, 49)))]));
            }
        }
        let before = fx.state();
        let mark = fx.mark();
        let attempts = fx.store.attempts.load(Ordering::SeqCst);
        let changes = [("timeouts.connect_secs", int(rng.range(11, 120)))];
        let result = fx.patch(&seen, &changes);
        let context = format!("seed {seed} kind {kind}");
        assert_eq!(result, Err(ConfigEditError::Conflict), "{context}");
        assert_eq!(fx.state(), before, "{context}");
        assert_eq!(
            fx.store.attempts.load(Ordering::SeqCst),
            attempts,
            "{context}"
        );
        assert_rejected(
            &fx,
            mark,
            "config_conflict",
            &["timeouts.connect_secs"],
            &context,
        );
        if kind >= 5 {
            crate::fv::hit("248 248/B1");
        } else {
            crate::fv::hit("248");
        }
    }
}

/// FV-249: an unreadable or invalid current file is left exactly as found.
#[test]
fn fv_cfg_unusable_current_file_is_not_changed() {
    #[derive(Clone, Copy, Debug, PartialEq)]
    enum Kind {
        Missing,
        Directory,
        Locked,
        NonUtf8,
        Syntax,
        Range,
        Unknown,
        BadCert,
        MissingKey,
    }
    let kinds = [
        Kind::Missing,
        Kind::Directory,
        Kind::Locked,
        Kind::NonUtf8,
        Kind::Syntax,
        Kind::Range,
        Kind::Unknown,
        Kind::BadCert,
        Kind::MissingKey,
    ];
    for round in 0..rounds(36, 270) {
        let kind = kinds[round % kinds.len()];
        if kind == Kind::Locked && !cfg!(windows) {
            continue;
        }
        let mut rng = Rng::new(round as u64 + 249);
        let original = Doc::default().text();
        let fx = Fx::new(&original);
        let edited = Doc {
            connect_secs: rng.range(11, 120),
            ..Doc::default()
        }
        .text();
        match kind {
            Kind::Missing => must(fs::remove_file(&fx.path)),
            Kind::Directory => {
                must(fs::remove_file(&fx.path));
                must(fs::create_dir(&fx.path));
            }
            Kind::Locked => fx.write(&edited),
            Kind::NonUtf8 => {
                let mut bytes = edited.into_bytes();
                bytes.insert(rng.below(bytes.len()), 0xff);
                fx.write(bytes);
            }
            Kind::Syntax => fx.write(format!("{edited}[broken\n")),
            Kind::Range => fx.write(
                Doc {
                    connect_secs: 121 + rng.range(0, 100),
                    ..Doc::default()
                }
                .text(),
            ),
            Kind::Unknown => fx.write(format!("{edited}unknown_key = {}\n", rng.word() % 100)),
            Kind::BadCert => must(fs::write(fx.dir.join("cert.pem"), b"bad")),
            Kind::MissingKey => must(fs::remove_file(fx.dir.join("key.pem"))),
        }
        let unreadable = matches!(
            kind,
            Kind::Missing | Kind::Directory | Kind::Locked | Kind::NonUtf8
        );
        let current = fs::read(&fx.path).map(|b| sha(&b)).ok();
        let revision = match (&current, rng.flag()) {
            (Some(current), _) if !unreadable => current.clone(),
            (Some(current), true) => current.clone(),
            (_, true) => sha(b""),
            _ => sha(original.as_bytes()),
        };
        let before = fx.state();
        let mark = fx.mark();
        #[cfg(windows)]
        let held = (kind == Kind::Locked).then(|| {
            use std::os::windows::fs::OpenOptionsExt;
            must(OpenOptions::new().read(true).share_mode(0).open(&fx.path))
        });
        let result = fx.patch(
            &revision,
            &[("keepalive.tcp_probes", int(rng.range(4, 20)))],
        );
        let view = fx.view();
        #[cfg(windows)]
        drop(held);
        let context = format!("round {round} {kind:?} {result:?}");
        match result {
            Err(ConfigEditError::FileInvalid { diagnostics }) => {
                assert_eq!(diagnostics.is_empty(), unreadable, "{context}");
            }
            _ => panic!("{context}"),
        }
        let after = fx.state();
        assert_eq!(after, before, "{context}");
        assert_eq!(fx.path.is_dir(), kind == Kind::Directory, "{context}");
        assert_eq!(fx.path.exists(), kind != Kind::Missing, "{context}");
        assert_eq!(fx.store.attempts.load(Ordering::SeqCst), 0, "{context}");
        assert_rejected(
            &fx,
            mark,
            "config_file_invalid",
            &["keepalive.tcp_probes"],
            &context,
        );
        if matches!(kind, Kind::Missing | Kind::Directory | Kind::Locked) {
            assert_eq!(view.revision, None, "{context}");
            crate::fv::hit("249 249/B1");
        } else {
            crate::fv::hit("249");
        }
    }
}

/// One restart-required difference: a fixture field, or a line added to a table.
enum Restart {
    Field(fn(&mut Doc)),
    Line(&'static str, &'static str),
}

fn add_line(text: String, table: &str, line: &str) -> String {
    let header = format!("[{table}]\n");
    if text.contains(&header) {
        text.replacen(&header, &format!("{header}{line}\n"), 1)
    } else {
        format!("{text}{header}{line}\n")
    }
}

/// FV-250: restart-required differences in the file are never overwritten.
#[test]
fn fv_cfg_restart_pending_file_is_not_overwritten() {
    use Restart::{Field, Line};
    // Every restart key of config-v4 §1.8.
    let mutations = [
        (Field(|d| d.viewer_port += 10), "relay.tcp_viewer.listen"),
        (Field(|d| d.server_port += 10), "relay.tcp_server.listen"),
        (Field(|d| d.ws_port += 10), "relay.ws.listen"),
        (Field(|d| d.management_port += 10), "management.listen"),
        (Field(|d| d.status_port += 10), "status.listen"),
        (Field(|d| d.tcp_viewer = false), "relay.tcp_viewer.enabled"),
        (Field(|d| d.tcp_server = false), "relay.tcp_server.enabled"),
        (Field(|d| d.ws[0] = false), "relay.ws.viewer.enabled"),
        (Field(|d| d.ws[1] = true), "relay.ws.server.enabled"),
        (Field(|d| d.wss[0] = false), "relay.wss.viewer.enabled"),
        (Field(|d| d.wss[1] = true), "relay.wss.server.enabled"),
        (Field(|d| d.mode1 = false), "mode1.enabled"),
        (Field(|d| d.mode2 = false), "mode2.enabled"),
        (Field(|d| d.metrics = true), "metrics.enabled"),
        (Field(|d| d.config_edit = false), "management.config_edit"),
        (Field(|d| d.accounts = "other.toml"), "admin.accounts_file"),
        (Field(|d| d.iterations = 3), "admin.argon2.iterations"),
        (
            Line("admin.argon2", "memory_kib = 20000"),
            "admin.argon2.memory_kib",
        ),
        (
            Line("admin.argon2", "parallelism = 2"),
            "admin.argon2.parallelism",
        ),
        (
            Line(
                "management",
                "cert_file = \"cert.pem\"\nkey_file = \"key.pem\"",
            ),
            "management.cert_file",
        ),
        (
            Line("management.login_limit", "per_account = 6"),
            "management.login_limit.per_account",
        ),
        (
            Line("management.login_limit", "per_source = 21"),
            "management.login_limit.per_source",
        ),
        (
            Line("management.login_limit", "window_secs = 61"),
            "management.login_limit.window_secs",
        ),
        (
            Line("management.login_limit", "lockout_secs = 301"),
            "management.login_limit.lockout_secs",
        ),
        (Field(|d| d.idle_secs = 901), "management.session.idle_secs"),
        (
            Line("management.session", "max_lifetime_secs = 7200"),
            "management.session.max_lifetime_secs",
        ),
        (Field(|d| d.poll_secs = 3), "dashboard.poll_secs"),
        (
            Line("dashboard", "query_timeout_secs = 7"),
            "dashboard.query_timeout_secs",
        ),
        (
            Field(|d| d.recent_closed = 101),
            "recent_closed.max_entries",
        ),
        (Field(|d| d.recent_logs = 1001), "recent_logs.max_entries"),
        (
            Line("ip_info", "country_db = \"country.mmdb\""),
            "ip_info.country_db",
        ),
        (Line("ip_info", "asn_db = \"asn.mmdb\""), "ip_info.asn_db"),
        (Line("log", "output = \"operations.log\""), "log.output"),
        (Field(|d| d.reload_poll = 6), "reload.poll_secs"),
        (Line("reload", "settle_secs = 3"), "reload.settle_secs"),
    ];
    for seed in 0..rounds(70, 420) as u64 {
        let mut rng = Rng::new(seed + 250);
        let fx = Fx::new(&Doc::default().text());
        let mut doc = Doc::default();
        let mut lines = Vec::new();
        let mut expected = BTreeSet::new();
        // The first mutation cycles through every key; extra ones are random.
        for (index, (mutation, key)) in mutations.iter().enumerate() {
            if index == seed as usize % mutations.len() || rng.below(16) == 0 {
                match mutation {
                    Field(apply) => apply(&mut doc),
                    Line(table, line) => lines.push((*table, *line)),
                }
                expected.insert((*key).to_owned());
            }
        }
        if rng.flag() {
            doc.connect_secs = rng.range(11, 120);
        }
        let text = lines.into_iter().fold(doc.text(), |text, (table, line)| {
            add_line(text, table, line)
        });
        fx.write(text);
        let change = match rng.below(3) {
            0 => ("timeouts.connect_secs", int(rng.range(11, 120))),
            1 => ("keepalive.tcp_probes", int(rng.range(4, 20))),
            _ => ("relay.deny.sources", strings(&["192.0.2.7"])),
        };
        let before = fx.state();
        let mark = fx.mark();
        let result = fx.patch(&fx.revision(), &[change.clone()]);
        let context = format!("seed {seed} {expected:?} {result:?}");
        match result {
            Err(ConfigEditError::RestartPending { config_keys }) => assert_eq!(
                config_keys.into_iter().collect::<BTreeSet<_>>(),
                expected,
                "{context}"
            ),
            _ => panic!("{context}"),
        }
        assert_eq!(fx.state(), before, "{context}");
        assert_eq!(fx.store.attempts.load(Ordering::SeqCst), 0, "{context}");
        assert_rejected(&fx, mark, "config_restart_pending", &[change.0], &context);
        if expected.iter().any(|key| key.ends_with(".listen")) {
            crate::fv::hit("250 250/B1");
        } else {
            crate::fv::hit("250");
        }
    }
}

/// FV-251: a candidate that fails as a whole saves and applies nothing.
#[test]
fn fv_cfg_invalid_candidate_is_not_saved() {
    for seed in 0..rounds(60, 600) as u64 {
        let mut rng = Rng::new(seed + 251);
        let fx = Fx::new(&Doc::default().text());
        let relation = seed % 2 == 0;
        let (changes, bad_key, valid): (Vec<(&str, ConfigValue)>, &str, bool) = if relation {
            // Lw <= L, each value inside its own range.
            let l = if rng.flag() {
                *rng.pick(&[2, 3, 4, 100, 65_535])
            } else {
                rng.range(2, 65_535)
            };
            let delta = *rng.pick(&[-1_i64, 0, 1, 7]);
            let lw = (i64::from(l) + delta).clamp(1, 65_535) as u32;
            let mut changes = vec![
                ("limits.relay_connections", int(l)),
                ("limits.waiting", int(lw)),
            ];
            if rng.flag() {
                changes.reverse();
            }
            (changes, "limits.waiting", lw <= l)
        } else {
            let bad = rng
                .pick(&[
                    ("timeouts.handshake_secs", int(0)),
                    ("timeouts.handshake_secs", int(121)),
                    ("keepalive.tcp_probes", int(21)),
                    ("limits.buffer_bytes", int(16_383)),
                    (
                        "relay.tcp_viewer.allow",
                        strings(&["127.0.0.1", "999.1.1.1"]),
                    ),
                    ("mode1.allow_targets", strings(&["127.0.0.1:0"])),
                    ("relay.ws.viewer.allowed_origins", strings(&["no-scheme"])),
                    ("relay.deny.sources", strings(&["10.0.0.9-10.0.0.1"])),
                ])
                .clone();
            let key = bad.0;
            let mut changes = vec![("timeouts.connect_secs", int(rng.range(11, 120))), bad];
            if rng.flag() {
                changes.reverse();
            }
            (changes, key, false)
        };
        let before = fx.state();
        let mark = fx.mark();
        let result = fx.patch(&fx.revision(), &changes);
        let context = format!("seed {seed} {changes:?} {result:?}");
        if valid {
            must(result);
            let view = fx.view();
            for (key, value) in &changes {
                assert_eq!(&value_of(&view, key), value, "{context}");
            }
            crate::fv::hit("251");
            continue;
        }
        match result {
            Err(ConfigEditError::ConfigInvalid { diagnostics }) => assert!(
                diagnostics.iter().any(|d| d.key.starts_with(bad_key)),
                "{context}"
            ),
            _ => panic!("{context}"),
        }
        assert_eq!(fx.state(), before, "{context}");
        assert_eq!(fx.store.attempts.load(Ordering::SeqCst), 0, "{context}");
        let keys: Vec<&str> = changes.iter().map(|(key, _)| *key).collect();
        assert_rejected(&fx, mark, "config_invalid", &keys, &context);
        if relation {
            crate::fv::hit("251 251/B1");
        } else {
            crate::fv::hit("251");
        }
    }
}

/// FV-251: every integer key accepts exactly its contract range (config-v4).
#[test]
fn fv_cfg_integer_ranges_gate_the_whole_candidate() {
    // `limits.waiting` comes first: its upper bound is the initial L.
    const RANGES: [(&str, u32, u32); 18] = [
        ("limits.waiting", 1, 0),
        ("limits.relay_connections", 2, 65_535),
        ("limits.admin_connections", 1, 1024),
        ("limits.buffer_bytes", 16_384, 4_194_304),
        ("limits.ws_message_bytes", 65_536, 16_777_216),
        ("timeouts.handshake_secs", 1, 120),
        ("timeouts.tls_upgrade_secs", 1, 120),
        ("timeouts.wait_secs", 10, 86_400),
        ("timeouts.connect_secs", 1, 120),
        ("timeouts.close_secs", 1, 120),
        ("timeouts.shutdown_grace_secs", 0, 600),
        ("keepalive.tcp_idle_secs", 10, 3600),
        ("keepalive.tcp_interval_secs", 1, 300),
        ("keepalive.tcp_probes", 1, 20),
        ("keepalive.ws_ping_secs", 5, 300),
        ("keepalive.ws_pong_timeout_secs", 5, 300),
        ("relay.ticket.viewer.max_lifetime_secs", 10, 600),
        ("relay.ticket.server.max_lifetime_secs", 10, 600),
    ];
    for seed in 0..rounds(3, 30) as u64 {
        let mut rng = Rng::new(seed + 2510);
        let doc = Doc {
            ws: [true, true],
            ..Doc::default()
        };
        let fx = Fx::new(&doc.text());
        for (key, low, high) in RANGES {
            let high = if high == 0 {
                match value_of(&fx.view(), "limits.relay_connections") {
                    ConfigValue::Integer(l) => must(u32::try_from(l)),
                    other => panic!("relay_connections: {other:?}"),
                }
            } else {
                high
            };
            // Lowering L needs Lw inside it in the same candidate.
            let changes = |value: i64| {
                let mut changes = vec![(key, ConfigValue::Integer(value))];
                if key == "limits.relay_connections" {
                    changes.push(("limits.waiting", int(1)));
                }
                changes
            };
            for value in [i64::from(low) - 1, i64::from(high) + 1] {
                let before = fx.state();
                let attempts = fx.store.attempts.load(Ordering::SeqCst);
                let result = fx.patch(&fx.revision(), &changes(value));
                let context = format!("seed {seed} {key} = {value}: {result:?}");
                match result {
                    Err(ConfigEditError::ConfigInvalid { diagnostics }) => assert!(
                        diagnostics.iter().any(|d| d.key.starts_with(key)),
                        "{context}"
                    ),
                    _ => panic!("{context}"),
                }
                assert_eq!(fx.state(), before, "{context}");
                assert_eq!(
                    fx.store.attempts.load(Ordering::SeqCst),
                    attempts,
                    "{context}"
                );
                crate::fv::hit("251");
            }
            for value in [low, high, rng.range(low, high)] {
                let value = i64::from(value);
                must(fx.patch(&fx.revision(), &changes(value)));
                assert_eq!(
                    value_of(&fx.view(), key),
                    ConfigValue::Integer(value),
                    "seed {seed} {key}"
                );
                crate::fv::hit("251");
            }
        }
    }
}

/// FV-252: unchanged file bytes mean no write, no apply, empty `applied`.
#[test]
fn fv_cfg_same_bytes_is_a_noop() {
    for seed in 0..rounds(48, 400) as u64 {
        let mut rng = Rng::new(seed + 252);
        let fx = Fx::new(&Doc::default().text());
        let pending = seed % 2 == 0;
        let mut doc = Doc::default();
        if pending {
            doc.connect_secs = rng.range(11, 120);
            doc.probes = rng.range(4, 20);
        }
        let mut text = doc.text();
        // Equal value, different spelling: the bytes must still stay.
        if rng.flag() {
            text = text.replace(
                &format!("connect_secs = {}\n", doc.connect_secs),
                &format!("connect_secs = 0x{:x} # hex\n", doc.connect_secs),
            );
        }
        fx.write(&text);
        let pool = [
            ("timeouts.connect_secs", int(doc.connect_secs)),
            ("keepalive.tcp_probes", int(doc.probes)),
            ("limits.waiting", int(doc.waiting)),
            ("relay.tcp_viewer.allow", strings(&["127.0.0.1"])),
            ("relay.deny.sources", strings(&[])),
        ];
        let mut changes: Vec<_> = pool.iter().filter(|_| rng.flag()).cloned().collect();
        if changes.is_empty() {
            changes.push(rng.pick(&pool).clone());
        }
        let before = fx.state();
        let mark = fx.mark();
        let revision = fx.revision();
        let outcome = must(fx.patch(&revision, &changes));
        let context = format!("seed {seed} pending {pending} {changes:?}");
        assert!(outcome.applied.is_empty(), "{context}: {outcome:?}");
        assert_eq!(outcome.revision, revision, "{context}");
        assert_eq!(fx.state(), before, "{context}");
        assert_eq!(fx.store.attempts.load(Ordering::SeqCst), 0, "{context}");
        assert!(fx.audits(mark).is_empty(), "{context}");
        if pending {
            assert_eq!(fx.view().file.state, ConfigFileState::Pending, "{context}");
            crate::fv::hit("252 252/B1");
        } else {
            crate::fv::hit("252");
        }
    }
}

/// FV-253: inline tables, dotted keys and multi-line arrays with comments keep
/// their bytes around the edited value.
#[test]
fn fv_cfg_edit_preserves_inline_dotted_and_multiline() {
    /// The bytes of `result` are `source` with one `inserted` segment added.
    fn one_insertion(source: &[u8], result: &[u8], inserted: &[u8]) -> bool {
        result.len() == source.len() + inserted.len()
            && (0..=source.len()).any(|at| {
                result[..at] == source[..at]
                    && result[at..at + inserted.len()] == *inserted
                    && result[at + inserted.len()..] == source[at..]
            })
    }
    fn edit_one(source: &str, key: &str, value: ConfigValue) -> String {
        let changes = [ConfigChange {
            key: key.to_owned(),
            value,
        }];
        let result = TomlConfigDocumentGateway
            .edit(source.as_bytes(), &changes)
            .unwrap_or_else(|d| panic!("{source:?} {key}: {d:?}"));
        must(String::from_utf8(result))
    }
    for seed in 0..rounds(90, 900) as u64 {
        let mut rng = Rng::new(seed + 2530);
        let nl = if rng.flag() { "\r\n" } else { "\n" };
        let old = rng.range(1, 9);
        let new = rng.range(10, 120);
        let replace = rng.flag();
        let pad = *rng.pick(&["", " ", "  "]);
        match seed % 3 {
            // Dotted keys at the root.
            0 => {
                let source = format!(
                    "# top{nl}timeouts.connect_secs ={pad}{old} # keep{nl}mode2.enabled = true{nl}"
                );
                let key = if replace {
                    "connect_secs"
                } else {
                    "close_secs"
                };
                let result = edit_one(&source, &format!("timeouts.{key}"), int(new));
                if replace {
                    let expected =
                        source.replacen(&format!("={pad}{old} "), &format!("={pad}{new} "), 1);
                    assert_eq!(result, expected, "seed {seed}");
                } else {
                    let line = format!("timeouts.close_secs = {new}{nl}");
                    assert!(
                        one_insertion(source.as_bytes(), result.as_bytes(), line.as_bytes()),
                        "seed {seed}: {result:?}"
                    );
                }
                assert_eq!(
                    parsed(result.as_bytes())["timeouts"][key].as_integer(),
                    Some(i64::from(new)),
                    "seed {seed}"
                );
                crate::fv::hit("253");
            }
            // Inline tables.
            1 => {
                let source = format!(
                    "a = 1{nl}timeouts = {{{pad}connect_secs = {old}{pad}}} # keep{nl}[mode2]{nl}enabled = true{nl}"
                );
                let key = if replace {
                    "connect_secs"
                } else {
                    "close_secs"
                };
                let result = edit_one(&source, &format!("timeouts.{key}"), int(new));
                if replace {
                    let expected = source.replacen(
                        &format!("connect_secs = {old}"),
                        &format!("connect_secs = {new}"),
                        1,
                    );
                    assert_eq!(result, expected, "seed {seed}");
                } else {
                    let part = format!("close_secs = {new}");
                    assert!(
                        [format!(", {part}"), format!(" {part}")]
                            .iter()
                            .any(|segment| one_insertion(
                                source.as_bytes(),
                                result.as_bytes(),
                                segment.as_bytes()
                            )),
                        "seed {seed}: {source:?} => {result:?}"
                    );
                }
                assert_eq!(
                    parsed(result.as_bytes())["timeouts"][key].as_integer(),
                    Some(i64::from(new)),
                    "seed {seed}"
                );
                crate::fv::hit("253");
            }
            // Multi-line arrays: comments, indentation and newlines survive a
            // change of elements and of length.
            _ => {
                let old_len = 1 + rng.below(3);
                let new_len = 1 + rng.below(4);
                let trailing = rng.flag();
                let mut body = String::new();
                for i in 0..old_len {
                    let comma = if i + 1 < old_len || trailing { "," } else { "" };
                    body.push_str(&format!("{nl}{pad}'old{i}'{comma} # note{i}"));
                }
                let head = format!("# top{nl}[mode1]{nl}allow_targets = [");
                let tail = format!(" # after{nl}enabled = true{nl}");
                let source = format!("{head}{body}{nl}]{tail}");
                let values: Vec<String> = (0..new_len).map(|i| format!("new{i}")).collect();
                let result = edit_one(
                    &source,
                    "mode1.allow_targets",
                    ConfigValue::Strings(values.clone()),
                );
                let context = format!("seed {seed}: {source:?} => {result:?}");
                assert!(result.starts_with(&head), "{context}");
                assert!(result.ends_with(&format!("]{tail}")), "{context}");
                let mut cursor = 0;
                for i in 0..old_len {
                    let note = format!("# note{i}{nl}");
                    let at = result[cursor..]
                        .find(&note)
                        .unwrap_or_else(|| panic!("{context}: {note:?}"));
                    cursor += at + note.len();
                }
                if old_len == new_len {
                    let mut expected = source.clone();
                    for i in 0..old_len {
                        expected =
                            expected.replacen(&format!("'old{i}'"), &format!("\"new{i}\""), 1);
                    }
                    assert_eq!(result, expected, "{context}");
                }
                if nl == "\r\n" {
                    assert_eq!(
                        result.matches('\n').count(),
                        result.matches("\r\n").count(),
                        "{context}"
                    );
                }
                let targets = parsed(result.as_bytes())["mode1"]["allow_targets"]
                    .as_array()
                    .map(|a| {
                        a.iter()
                            .filter_map(|v| v.as_str().map(str::to_owned))
                            .collect::<Vec<_>>()
                    });
                assert_eq!(targets, Some(values), "{context}");
                crate::fv::hit("253");
            }
        }
    }
}

/// One `key = value` line of a generated document.
struct Line {
    table: &'static str,
    key: &'static str,
    items: Vec<String>,
    prefix: String,
    suffix: String,
}

fn parsed(bytes: &[u8]) -> toml::Table {
    let text = must(std::str::from_utf8(bytes));
    must(text.strip_prefix('\u{feff}').unwrap_or(text).parse())
}

/// Removes `table.key` and any table it leaves empty.
fn without(mut root: toml::Table, path: &[&str]) -> toml::Table {
    if let [first, rest @ ..] = path {
        if rest.is_empty() {
            root.remove(*first);
        } else if let Some(toml::Value::Table(child)) = root.remove(*first) {
            let child = without(child, rest);
            if !child.is_empty() {
                root.insert((*first).to_owned(), toml::Value::Table(child));
            }
        }
    }
    root
}

/// FV-253: only the changed value's bytes differ; new keys and tables follow the
/// document's newline and leave every other byte in place.
#[test]
fn fv_cfg_edit_preserves_document_bytes() {
    const SCHEMA: [(&str, &[&str]); 5] = [
        ("timeouts", &["connect_secs", "close_secs"]),
        ("keepalive", &["tcp_probes", "ws_ping_secs"]),
        ("limits", &["waiting"]),
        ("relay.ws.viewer", &["enabled", "allowed_origins"]),
        ("mode1", &["allow_targets"]),
    ];
    for seed in 0..rounds(200, 3000) as u64 {
        let mut rng = Rng::new(seed + 253);
        let newline = if rng.flag() { "\r\n" } else { "\n" };
        let bom = if rng.below(4) == 0 { "\u{feff}" } else { "" };
        let final_newline = rng.below(3) != 0;
        let mut order: Vec<usize> = (0..SCHEMA.len()).collect();
        for index in (1..order.len()).rev() {
            order.swap(index, rng.below(index + 1));
        }
        order.truncate(1 + rng.below(SCHEMA.len()));
        let mut lines: Vec<String> = Vec::new();
        let mut keys: Vec<(usize, Line)> = Vec::new();
        for table_index in order.iter().copied() {
            let (table, names) = SCHEMA[table_index];
            if rng.flag() {
                lines.push(format!("# before {table} = {}", rng.word() % 1000));
            }
            lines.push(format!("[{table}]{}", *rng.pick(&["", "  # header"])));
            for key in names.iter().copied() {
                if rng.below(3) == 0 {
                    continue;
                }
                let prefix = format!(
                    "{key}{}={}",
                    *rng.pick(&[" ", "", "   ", "\t"]),
                    *rng.pick(&[" ", "", "  "])
                );
                let suffix = (*rng.pick(&["", " # keep", "\t# 값 유지", "   "])).to_owned();
                let items = match key {
                    "allowed_origins" | "allow_targets" => {
                        (0..1 + rng.below(3)).map(|i| format!("'old{i}'")).collect()
                    }
                    "enabled" => vec!["true".to_owned()],
                    _ => vec![format!("{}", rng.range(1, 9))],
                };
                let line = Line {
                    table,
                    key,
                    items,
                    prefix,
                    suffix,
                };
                keys.push((lines.len(), line));
                lines.push(String::new());
                if rng.below(4) == 0 {
                    lines.push(format!("# after {key}"));
                }
                if rng.below(5) == 0 {
                    lines.push(String::new());
                }
            }
        }
        let is_array = |key: &str| matches!(key, "allowed_origins" | "allow_targets");
        let render = |line: &Line| {
            let value = if is_array(line.key) {
                format!("[ {} ]", line.items.join(" ,  "))
            } else {
                line.items[0].clone()
            };
            format!("{}{value}{}", line.prefix, line.suffix)
        };
        for (index, line) in &keys {
            lines[*index] = render(line);
        }
        let mut body = lines.join(newline);
        if final_newline {
            body.push_str(newline);
        }
        // A one-line file has no newline style of its own.
        let newline = if body.contains('\n') { newline } else { "\n" };
        // A trailing blank line also terminates the document.
        let terminated = body.ends_with('\n');
        let source = format!("{bom}{body}").into_bytes();
        let context = format!("seed {seed} {:?}", String::from_utf8_lossy(&source));

        // One edit per case, over every key of the schema.
        let (table, names) = *rng.pick(&SCHEMA);
        let key = *rng.pick(names);
        let full = format!("{table}.{key}");
        let present = keys
            .iter()
            .position(|(_, l)| l.table == table && l.key == key);
        let (next, written, resized) = if is_array(key) {
            let old = present.map_or(0, |p| keys[p].1.items.len());
            let len = if old > 0 && rng.below(3) != 0 {
                old
            } else {
                1 + rng.below(4)
            };
            let changed = rng.below(len);
            let values: Vec<String> = (0..len)
                .map(|i| {
                    if i < old && i != changed && rng.flag() {
                        format!("old{i}")
                    } else {
                        format!("new{i}")
                    }
                })
                .collect();
            let written: Vec<String> = values
                .iter()
                .map(|v| {
                    if v.starts_with("old") {
                        format!("'{v}'")
                    } else {
                        format!("\"{v}\"")
                    }
                })
                .collect();
            (ConfigValue::Strings(values), written, old != len)
        } else if key == "enabled" {
            (ConfigValue::Bool(false), vec!["false".to_owned()], false)
        } else {
            let value = rng.range(10, 120);
            (int(value), vec![value.to_string()], false)
        };
        let changes = [ConfigChange {
            key: full.clone(),
            value: next.clone(),
        }];
        let result = TomlConfigDocumentGateway
            .edit(&source, &changes)
            .unwrap_or_else(|d| panic!("{context} {full}: {d:?}"));
        let context = format!(
            "{context} {full} -> {next:?} => {:?}",
            String::from_utf8_lossy(&result)
        );
        let path: Vec<&str> = table.split('.').chain([key]).collect();
        let mut node = toml::Value::Table(parsed(&result));
        for part in &path {
            node = node
                .get(*part)
                .cloned()
                .unwrap_or_else(|| panic!("{context}: {part}"));
        }
        match &next {
            ConfigValue::Strings(values) => assert_eq!(
                node.as_array()
                    .map(|a| a.iter().filter_map(|v| v.as_str()).collect::<Vec<_>>()),
                Some(values.iter().map(String::as_str).collect()),
                "{context}"
            ),
            ConfigValue::Bool(value) => assert_eq!(node.as_bool(), Some(*value), "{context}"),
            ConfigValue::Integer(value) => assert_eq!(node.as_integer(), Some(*value), "{context}"),
            _ => unreachable!(),
        }
        assert_eq!(
            without(parsed(&result), &path),
            without(parsed(&source), &path),
            "{context}"
        );
        if newline == "\r\n" {
            let text = String::from_utf8_lossy(&result);
            assert_eq!(
                text.matches('\n').count(),
                text.matches("\r\n").count(),
                "{context}"
            );
        }
        let table_present = order.iter().any(|i| SCHEMA[*i].0 == table);
        if let Some(position) = present {
            let (index, line) = &keys[position];
            if resized {
                // Array length changed: everything around the value is still intact.
                let mut head = lines[..*index].join(newline);
                if *index > 0 {
                    head.push_str(newline);
                }
                let head = format!("{bom}{head}{}[", line.prefix);
                let mut tail = String::new();
                for other in &lines[index + 1..] {
                    tail.push_str(newline);
                    tail.push_str(other);
                }
                if final_newline {
                    tail.push_str(newline);
                }
                let tail = format!("]{}{tail}", line.suffix);
                assert!(
                    result.starts_with(head.as_bytes()) && result.ends_with(tail.as_bytes()),
                    "{context}"
                );
            } else {
                let value = if is_array(key) {
                    format!("[ {} ]", written.join(" ,  "))
                } else {
                    written[0].clone()
                };
                let mut expected_lines = lines.clone();
                expected_lines[*index] = format!("{}{value}{}", line.prefix, line.suffix);
                let mut expected = format!("{bom}{}", expected_lines.join(newline));
                if final_newline {
                    expected.push_str(newline);
                }
                assert_eq!(result, expected.into_bytes(), "{context}");
            }
            crate::fv::hit("253");
            continue;
        }
        let value = match &next {
            ConfigValue::Strings(_) => format!("[{}]", written.join(", ")),
            _ => written[0].clone(),
        };
        let line = format!("{key} = {value}{newline}");
        if table_present {
            let inserted = |insert: &str| {
                result.len() == source.len() + insert.len()
                    && (bom.len()..=source.len()).any(|at| {
                        result[..at] == source[..at]
                            && result[at..at + insert.len()] == *insert.as_bytes()
                            && result[at + insert.len()..] == source[at..]
                    })
            };
            let at_end = format!("{newline}{line}");
            assert!(
                inserted(&line)
                    || (!terminated && result == [source.as_slice(), at_end.as_bytes()].concat()),
                "{context}"
            );
        } else {
            let separator = if terminated { "" } else { newline };
            let expected = [
                source.as_slice(),
                format!("{separator}[{table}]{newline}{line}").as_bytes(),
            ]
            .concat();
            assert_eq!(result, expected, "{context}");
        }
        if table_present {
            crate::fv::hit("253");
        } else {
            crate::fv::hit("253 253/B1");
        }
    }
}

fn external_bytes(rng: &mut Rng, kind: usize) -> Option<Vec<u8>> {
    let text = Doc::default().text();
    Some(match kind {
        0 => Doc {
            connect_secs: rng.range(11, 99),
            ..Doc::default()
        }
        .text()
        .into_bytes(),
        1 => format!("{text}# {}\n", rng.word()).into_bytes(),
        2 => Vec::new(),
        // Same length, one byte differs.
        3 => text
            .replacen("connect_secs = 10", "connect_secs = 11", 1)
            .into_bytes(),
        _ => return None,
    })
}

fn external_save(path: &Path, bytes: Option<&[u8]>) {
    match bytes {
        Some(bytes) => must(fs::write(path, bytes)),
        None => must(fs::remove_file(path)),
    }
}

/// FV-254: a save between the first check and the final check survives.
#[test]
fn fv_cfg_external_save_before_final_check_wins() {
    for seed in 0..rounds(40, 400) as u64 {
        let mut rng = Rng::new(seed + 254);
        let fx = Fx::new(&Doc::default().text());
        let kind = seed as usize % 5;
        let external = external_bytes(&mut rng, kind);
        let path = fx.path.clone();
        let saved = external.clone();
        // 0: right after the service's revision read, 1: temp created, 2: temp synced.
        let when = rng.below(3);
        if when == 0 {
            *lock(&fx.store.after_read) =
                Some(Box::new(move || external_save(&path, saved.as_deref())));
        } else {
            let stage = if when == 1 {
                WriteStage::Created
            } else {
                WriteStage::Synced
            };
            fx.store.set_hook(move |at, _| {
                if at == stage {
                    external_save(&path, saved.as_deref());
                }
                Ok(())
            });
        }
        let revision = fx.revision();
        let before = fx.state();
        let mark = fx.mark();
        let result = fx.patch(
            &revision,
            &[("keepalive.tcp_probes", int(rng.range(4, 20)))],
        );
        let context = format!("seed {seed} kind {kind} when {when}");
        assert_eq!(result, Err(ConfigEditError::Conflict), "{context}");
        assert_eq!(fs::read(&fx.path).ok(), external, "{context}");
        let after = fx.state();
        assert_eq!(after.running, before.running, "{context}");
        assert_eq!(after.last, before.last, "{context}");
        assert_eq!(after.replaced, 0, "{context}");
        assert_eq!(fx.temps(), 0, "{context}");
        assert_rejected(
            &fx,
            mark,
            "config_conflict",
            &["keepalive.tcp_probes"],
            &context,
        );
        crate::fv::hit("254 254/B1");
    }
}

/// FV-255: write, sync and rename failures keep the disk and the running values.
#[test]
fn fv_cfg_failed_replace_keeps_disk_and_runtime() {
    for seed in 0..rounds(32, 320) as u64 {
        let mut rng = Rng::new(seed + 255);
        let fx = Fx::new(&Doc::default().text());
        let kind = seed as usize % 4;
        if kind == 3 && !cfg!(windows) {
            continue;
        }
        let error = *rng.pick(&[
            io::ErrorKind::PermissionDenied,
            io::ErrorKind::StorageFull,
            io::ErrorKind::Interrupted,
        ]);
        match kind {
            0 => fx.store.set_hook(move |at, _| match at {
                WriteStage::Created => Err(error.into()),
                WriteStage::Synced => Ok(()),
            }),
            1 => fx.store.set_hook(move |at, _| match at {
                WriteStage::Synced => Err(error.into()),
                WriteStage::Created => Ok(()),
            }),
            // Real rename failure: the synced temporary file is gone.
            2 => fx.store.set_hook(|at, temp| {
                if at == WriteStage::Synced {
                    fs::remove_file(temp)?;
                }
                Ok(())
            }),
            _ => {}
        }
        // Real rename failure: the target is held without delete sharing.
        #[cfg(windows)]
        let held = (kind == 3).then(|| {
            use std::os::windows::fs::OpenOptionsExt;
            must(
                OpenOptions::new()
                    .read(true)
                    .share_mode(1 | 2)
                    .open(&fx.path),
            )
        });
        let change = match rng.below(3) {
            0 => ("timeouts.connect_secs", int(rng.range(11, 120))),
            1 => ("limits.waiting", int(rng.range(1, 49))),
            _ => ("relay.deny.sources", strings(&["192.0.2.3"])),
        };
        let before = fx.state();
        let mark = fx.mark();
        let result = fx.patch(&fx.revision(), &[change.clone()]);
        #[cfg(windows)]
        drop(held);
        let context = format!("seed {seed} kind {kind} {result:?}");
        assert_eq!(result, Err(ConfigEditError::WriteFailed), "{context}");
        assert_eq!(fx.store.attempts.load(Ordering::SeqCst), 1, "{context}");
        assert_eq!(fx.state(), before, "{context}");
        assert_eq!(fx.temps(), 0, "{context}");
        assert_rejected(&fx, mark, "config_write_failed", &[change.0], &context);
        if kind >= 2 {
            crate::fv::hit("255 255/B1");
        } else {
            crate::fv::hit("255");
        }
    }
}

/// FV-259: requests that obtain the lock after `close` write nothing, while a
/// transaction already holding it finishes first.
#[test]
fn fv_cfg_closed_reload_service_refuses_waiting_edits() {
    for seed in 0..rounds(12, 120) as u64 {
        let mut rng = Rng::new(seed + 259);
        let fx = Fx::new(&Doc::default().text());
        for _ in 0..rng.below(3) {
            must(fx.patch(&fx.revision(), &[("limits.waiting", int(rng.range(1, 49)))]));
        }
        let in_flight = seed % 2 == 0;
        let (entered, at_gate) = mpsc::channel();
        let (release, gate) = mpsc::channel::<()>();
        let first = in_flight.then(|| {
            fx.store.set_hook(move |at, _| {
                if at == WriteStage::Synced {
                    must(entered.send(()));
                    let _ = gate.recv_timeout(Duration::from_secs(20));
                }
                Ok(())
            });
            let service = Arc::clone(&fx.service);
            let revision = fx.revision();
            let first = std::thread::spawn(move || {
                service.patch(
                    actor(),
                    request(&revision, &[("keepalive.tcp_probes", int(9))]),
                )
            });
            must(at_gate.recv_timeout(Duration::from_secs(20)));
            first
        });
        let guard = (!in_flight).then(|| lock(&fx.reload));
        let (done, results) = mpsc::channel();
        let closer = first.is_some().then(|| {
            let reload = Arc::clone(&fx.reload);
            let closer = std::thread::spawn(move || lock(&reload).close());
            std::thread::sleep(Duration::from_millis(20));
            assert!(
                !closer.is_finished(),
                "seed {seed}: close overtook a transaction"
            );
            closer
        });
        if let Some(first) = first {
            must(release.send(()));
            let outcome = must(must(first.join()));
            assert_eq!(outcome.applied, ["keepalive.tcp_probes"], "seed {seed}");
            assert_eq!(
                value_of(&fx.view(), "keepalive.tcp_probes"),
                int(9),
                "seed {seed}"
            );
        }
        if let Some(closer) = closer {
            must(closer.join());
        }
        fx.store.clear_hook();
        let before_bytes = fx.bytes();
        let revision = sha(&before_bytes);
        let before_replaced = fx.store.replaced.load(Ordering::SeqCst);
        let mark = fx.mark();
        let count = 1 + rng.below(4);
        let waiters: Vec<_> = (0..count)
            .map(|index| {
                let service = Arc::clone(&fx.service);
                let done = done.clone();
                let revision = revision.clone();
                std::thread::spawn(move || {
                    let change = [("timeouts.connect_secs", int(20 + index as u32))];
                    must(done.send(service.patch(actor(), request(&revision, &change))));
                })
            })
            .collect();
        if let Some(mut guard) = guard {
            assert!(
                results.recv_timeout(Duration::from_millis(30)).is_err(),
                "seed {seed}: edit ran without the shared lock"
            );
            guard.close();
            drop(guard);
        }
        for _ in 0..count {
            assert_eq!(
                must(results.recv_timeout(Duration::from_secs(20))),
                Err(ConfigEditError::Internal),
                "seed {seed}"
            );
        }
        for waiter in waiters {
            must(waiter.join());
        }
        assert_eq!(fx.bytes(), before_bytes, "seed {seed}");
        assert_eq!(
            fx.store.replaced.load(Ordering::SeqCst),
            before_replaced,
            "seed {seed}"
        );
        assert!(fx.audits(mark).is_empty(), "seed {seed}");
        if in_flight {
            crate::fv::hit("259");
        } else {
            crate::fv::hit("259 259/B1");
        }
    }
}

/// FV-370: after the cause is removed only an explicit request with the latest
/// revision is applied, once.
#[test]
fn fv_cfg_recovery_applies_one_explicit_latest_request() {
    #[derive(Clone, Copy, Debug)]
    enum Cause {
        Conflict,
        Restart,
        Invalid,
        Unreadable,
        Write,
        Disabled,
    }
    let causes = [
        Cause::Conflict,
        Cause::Restart,
        Cause::Invalid,
        Cause::Unreadable,
        Cause::Write,
        Cause::Disabled,
    ];
    for seed in 0..rounds(36, 360) as u64 {
        let mut rng = Rng::new(seed + 370);
        let cause = causes[seed as usize % causes.len()];
        let base = Doc {
            config_edit: !matches!(cause, Cause::Disabled),
            ..Doc::default()
        };
        let mut fx = Fx::new(&base.text());
        let stale = fx.revision();
        let mut fixed = base.clone();
        fixed.probes = rng.range(4, 20);
        let waiting = rng.range(1, 49);
        let change = [("limits.waiting", int(waiting))];
        let context = format!("seed {seed} {cause:?}");

        // Block.
        let (blocked_revision, expected) = match cause {
            Cause::Conflict => {
                fx.write(fixed.text());
                (stale.clone(), "config_conflict")
            }
            Cause::Restart => {
                let mut pending = fixed.clone();
                pending.viewer_port += 1;
                fx.write(pending.text());
                (fx.revision(), "config_restart_pending")
            }
            Cause::Invalid => {
                let mut broken = fixed.clone();
                broken.connect_secs = 0;
                fx.write(broken.text());
                (fx.revision(), "config_file_invalid")
            }
            Cause::Unreadable => {
                must(fs::remove_file(&fx.path));
                (stale.clone(), "config_file_invalid")
            }
            Cause::Write => {
                fx.write(fixed.text());
                fx.store.set_hook(|at, _| match at {
                    WriteStage::Synced => Err(io::ErrorKind::StorageFull.into()),
                    WriteStage::Created => Ok(()),
                });
                (fx.revision(), "config_write_failed")
            }
            Cause::Disabled => {
                fixed.config_edit = true;
                fx.write(fixed.text());
                (fx.revision(), "config_edit_disabled")
            }
        };
        for _ in 0..1 + rng.below(3) {
            let before = fx.state();
            let result = fx.patch(&blocked_revision, &change);
            assert_eq!(
                result.map_err(|e| e.code()).err(),
                Some(expected),
                "{context}"
            );
            assert_eq!(fx.state(), before, "{context}");
        }

        // Remove the cause. Nothing is applied by the removal itself.
        match cause {
            Cause::Restart | Cause::Invalid | Cause::Unreadable => fx.write(fixed.text()),
            Cause::Write => fx.store.clear_hook(),
            Cause::Conflict => {}
            Cause::Disabled => fx = Fx::new(&fixed.text()),
        }
        let before = fx.state();
        let mark = fx.mark();
        assert_eq!(before.bytes, Some(fixed.text().into_bytes()), "{context}");
        assert_eq!(before.replaced, 0, "{context}");
        let view = fx.view();
        assert_ne!(value_of(&view, "limits.waiting"), int(waiting), "{context}");
        assert!(fx.audits(mark).is_empty(), "{context}");
        let latest = must(view.revision.ok_or("revision"));
        assert_eq!(latest, sha(fixed.text().as_bytes()), "{context}");
        assert_eq!(
            fx.patch(&stale, &change),
            Err(ConfigEditError::Conflict),
            "{context}"
        );
        assert_eq!(fx.state(), before, "{context}");

        // One explicit request with the latest revision.
        let mark = fx.mark();
        let outcome = must(fx.patch(&latest, &change));
        assert!(
            outcome.applied.iter().any(|k| k == "limits.waiting"),
            "{context}"
        );
        match fx.audits(mark).as_slice() {
            [
                Event::ReloadApplied {
                    trigger: Trigger::ConfigEdit,
                    ..
                },
                Event::ConfigEdited {
                    config_keys,
                    revision,
                    ..
                },
            ] => {
                assert_eq!(config_keys, &["limits.waiting"], "{context}");
                assert_eq!(revision, &fx.revision(), "{context}");
            }
            other => panic!("{context}: {other:?}"),
        }
        assert_eq!(
            value_of(&fx.view(), "limits.waiting"),
            int(waiting),
            "{context}"
        );
        let applied = fx.state();
        assert_eq!(applied.replaced, 1, "{context}");

        // Replaying it and letting the watcher read the result apply nothing more.
        let mark = fx.mark();
        assert_eq!(
            fx.patch(&latest, &change),
            Err(ConfigEditError::Conflict),
            "{context}"
        );
        assert_eq!(fx.watch(), ReloadOutcome::Unchanged, "{context}");
        assert_eq!(fx.state(), applied, "{context}");
        assert_rejected(&fx, mark, "config_conflict", &["limits.waiting"], &context);
        crate::fv::hit("370");
    }
}
