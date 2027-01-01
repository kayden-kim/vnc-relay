// attach: crates/adapters/src/admission.rs
//! FV-195, 196, 199: status and management listeners sharing Lm while the
//! limit moves, against the number of connections still held.
use super::*;

use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio::sync::mpsc;
use vnc_relay_application::reload::ConfigCandidate;
use vnc_relay_application::reload::snapshot::{Cell, ReloadSnapshot};
use vnc_relay_application::settings::Settings;

struct Rng(u64);

impl Rng {
    fn below(&mut self, n: u64) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        (z ^ (z >> 31)) % n
    }
}

struct Events(mpsc::UnboundedSender<Event>);

impl EventSink for Events {
    fn record(&self, event: &Event) {
        let _ = self.0.send(event.clone());
    }
}

async fn within<T>(future: impl Future<Output = T>) -> T {
    tokio::time::timeout(Duration::from_secs(5), future)
        .await
        .unwrap_or_else(|error| panic!("admission step did not finish: {error}"))
}

fn snapshot(settings: &Settings) -> ReloadSnapshot<()> {
    ReloadSnapshot::new(
        ConfigCandidate {
            settings: settings.clone(),
            presence: Default::default(),
        },
        None,
        None,
    )
}

const NAMES: [&str; 2] = ["management", "status"];

struct Admin {
    settings: Settings,
    source: Arc<Cell<()>>,
    budget: Arc<ConnectionBudget>,
    addresses: Vec<SocketAddr>,
    accepted: mpsc::UnboundedReceiver<(&'static str, Admitted)>,
    events: mpsc::UnboundedReceiver<Event>,
    tasks: Vec<tokio::task::JoinHandle<()>>,
    held: Vec<(TcpStream, Admitted)>,
}

impl Admin {
    async fn start(limit: u32) -> Self {
        let mut settings = crate::config_file::parse(
            "[admin]\naccounts_file='accounts.toml'\n[management]\nlisten='127.0.0.1:8443'\n[status]\nlisten='127.0.0.1:9090'\n",
            std::path::Path::new("."),
        )
        .unwrap_or_else(|error| panic!("settings: {error:?}"));
        settings.limits.admin_connections = limit;
        let source = Arc::new(Cell::new(snapshot(&settings)));
        let budget = ConnectionBudget::new();
        let (event_tx, events) = mpsc::unbounded_channel();
        let log: Arc<dyn EventSink> = Arc::new(Events(event_tx));
        let (accepted_tx, accepted) = mpsc::unbounded_channel();
        let mut addresses = Vec::new();
        let mut tasks = Vec::new();
        for name in NAMES {
            let socket = TcpListener::bind("127.0.0.1:0").await.unwrap();
            addresses.push(socket.local_addr().unwrap());
            let mut listener = AdmittingListener::new(
                socket,
                Arc::clone(&budget),
                source.clone(),
                Arc::clone(&log),
                name,
            );
            let tx = accepted_tx.clone();
            tasks.push(tokio::spawn(async move {
                loop {
                    let (io, _) = axum::serve::Listener::accept(&mut listener).await;
                    if tx.send((name, io)).is_err() {
                        break;
                    }
                }
            }));
        }
        Self {
            settings,
            source,
            budget,
            addresses,
            accepted,
            events,
            tasks,
            held: Vec::new(),
        }
    }

    fn set_limit(&mut self, limit: u32) {
        self.settings.limits.admin_connections = limit;
        self.source.replace(snapshot(&self.settings));
    }

    fn limit(&self) -> u32 {
        self.settings.limits.admin_connections
    }

    /// Connects to one listener and checks the decision against the count.
    async fn attempt(&mut self, at: usize) -> bool {
        let limit = self.limit();
        let free = self.held.len() < limit as usize;
        let mut client = within(TcpStream::connect(self.addresses[at]))
            .await
            .unwrap();
        within(async {
            tokio::select! {
                accepted = self.accepted.recv() => {
                    let (name, io) = accepted.unwrap();
                    assert!(free, "admitted with {} held, Lm {limit}", self.held.len());
                    assert_eq!(name, NAMES[at]);
                    self.held.push((client, io));
                }
                event = self.events.recv() => {
                    assert!(!free, "refused with {} held, Lm {limit}", self.held.len());
                    match event.unwrap() {
                        Event::ConnectionRejected { listener, reason, stage, .. } => {
                            assert_eq!(listener, NAMES[at]);
                            assert_eq!(stage, Stage::Accept);
                            assert_eq!(reason, RejectReason::AdminConnectionLimit { limit });
                        }
                        other => panic!("{other:?}"),
                    }
                    let mut byte = [0];
                    match client.read(&mut byte).await {
                        Ok(0) => {}
                        Err(error) if error.kind() == io::ErrorKind::ConnectionReset => {}
                        other => panic!("refused connection stays open: {other:?}"),
                    }
                }
            }
        })
        .await;
        assert_eq!(self.budget.current() as usize, self.held.len());
        free
    }

    fn release(&mut self, at: usize) {
        drop(self.held.swap_remove(at));
        assert_eq!(self.budget.current() as usize, self.held.len());
    }

    /// Every connection admitted earlier still carries bytes both ways.
    async fn kept(&mut self) {
        for (client, server) in &mut self.held {
            within(client.write_all(b"a")).await.unwrap();
            let mut byte = [0];
            within(server.read_exact(&mut byte)).await.unwrap();
            assert_eq!(&byte, b"a");
            within(server.write_all(b"b")).await.unwrap();
            within(client.read_exact(&mut byte)).await.unwrap();
            assert_eq!(&byte, b"b");
        }
    }

    fn stop(self) {
        for task in self.tasks {
            task.abort();
        }
    }
}

#[tokio::test]
async fn fv_network_admin_limit_two_to_one_and_back() {
    for round in 0..4 {
        let first = round % 2;
        let second = round / 2;
        let mut admin = Admin::start(2).await;
        assert!(admin.attempt(first).await);
        assert!(admin.attempt(second).await);
        admin.set_limit(1);
        admin.kept().await;
        assert!(!admin.attempt(1 - first).await);
        crate::fv::hit("192 195 199 199/B1");
        admin.release(0);
        assert!(!admin.attempt(second).await);
        admin.kept().await;
        crate::fv::hit("193 195 195/B1 199");
        admin.set_limit(2);
        assert!(admin.attempt(first).await);
        crate::fv::hit("196 196/B1");
        admin.release(0);
        admin.release(0);
        assert!(admin.attempt(second).await);
        crate::fv::hit("192 193");
        admin.stop();
    }
}

#[tokio::test]
async fn fv_network_admin_and_status_share_lm_across_limit_changes() {
    let mut rng = Rng(0x199);
    for _ in 0..if crate::fv::extended() { 40 } else { 6 } {
        let mut admin = Admin::start(1 + rng.below(4) as u32).await;
        let mut previous = None;
        for _ in 0..40 {
            match rng.below(6) {
                0 | 1 if !admin.held.is_empty() => {
                    admin.release(rng.below(admin.held.len() as u64) as usize);
                    crate::fv::hit("193");
                }
                2 => {
                    previous = Some(admin.limit());
                    admin.set_limit(1 + rng.below(4) as u32);
                    assert_eq!(admin.budget.current() as usize, admin.held.len());
                    admin.kept().await;
                }
                _ => {
                    let used = admin.held.len() as u32;
                    let limit = admin.limit();
                    admin.attempt(rng.below(2) as usize).await;
                    crate::fv::hit("192");
                    match previous.take() {
                        Some(old) if old > limit && used >= limit => {
                            crate::fv::hit(if used == 2 && limit == 1 {
                                "195 195/B1 199 199/B1"
                            } else {
                                "195 199"
                            });
                        }
                        Some(old) if old < limit && old <= used && used < limit => {
                            crate::fv::hit(if used == old && limit == old + 1 {
                                "196 196/B1"
                            } else {
                                "196"
                            });
                        }
                        _ if used >= limit => crate::fv::hit("199"),
                        _ => {}
                    }
                }
            }
        }
        admin.stop();
    }
}
