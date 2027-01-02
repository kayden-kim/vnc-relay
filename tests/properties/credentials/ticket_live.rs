// attach: crates/adapters/tests/websocket_ticket.rs
//! FV-055, FV-056, FV-059, FV-231, FV-232 on real loopback WS and WSS
//! upgrades. Key files are replaced through the real `ReloadService`, file
//! store, JWKS parser, and TLS builder.

use std::path::PathBuf;

use vnc_relay_adapters::file_watch::FsReloadFileStore;
use vnc_relay_adapters::ticket::TicketJwksStore;
use vnc_relay_adapters::tls::RustlsTlsStore;
use vnc_relay_application::reload::ports::ReloadTicketKeyStore;
use vnc_relay_application::reload::service::{ReloadOutcome, ReloadService};
use vnc_relay_application::settings::TlsFiles;

use super::*;

struct Rng(u64);

impl Rng {
    fn below(&mut self, bound: usize) -> usize {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        ((z ^ (z >> 31)) % bound as u64) as usize
    }
}

struct Scratch(PathBuf);

impl Scratch {
    fn new(name: &str) -> Self {
        let dir =
            std::env::temp_dir().join(format!("vnc-relay-fv-keys-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// The public JWK of `signer` under `kid`.
fn jwk(signer: &Signer, kid: &str) -> Value {
    let mut document: Value = serde_json::from_str(&signer.jwks()).unwrap();
    let mut key = document["keys"][0].take();
    key["kid"] = json!(kid);
    key
}

fn jwks(keys: &[Value]) -> String {
    json!({ "keys": keys }).to_string()
}

fn signed(signer: &Signer, kid: &str, payload: &Value) -> String {
    signer.sign_text(
        &format!(r#"{{"alg":"ES256","kid":"{kid}"}}"#),
        &payload.to_string(),
    )
}

/// A reload service over the settings `running` serves now.
fn reloader(running: &Running) -> ReloadService<TlsAcceptor> {
    let current = running.cell.current();
    ReloadService::new(
        ConfigCandidate {
            settings: (*current.settings).clone(),
            presence: Default::default(),
        },
        running.cell.clone(),
        Arc::new(FsReloadFileStore),
        Arc::new(RustlsTlsStore),
        Arc::new(TicketJwksStore),
        running.events.clone(),
    )
}

fn reload(running: &Running, service: &mut ReloadService<TlsAcceptor>) -> ReloadOutcome {
    let candidate = ConfigCandidate {
        settings: (*running.cell.current().settings).clone(),
        presence: Default::default(),
    };
    service.handle_config(Ok(candidate), &|| true, UNIX_EPOCH)
}

/// Points both enabled roles at files and gives WSS its files, so that a reload
/// reads everything from disk.
fn use_files(running: &Running, viewer: &Path, server: Option<&Path>) {
    running.replace(|settings| {
        settings.relay.wss.tls = Some(TlsFiles {
            cert_file: fixture("server-chain.pem"),
            key_file: fixture("server-key-p256.pem"),
        });
        settings.relay.ticket.viewer.public_keys_file = Some(viewer.to_path_buf());
        if let Some(server) = server {
            settings.relay.ticket.server.public_keys_file = Some(server.to_path_buf());
        }
    });
}

async fn status(running: &Running, tls: bool, role: Role, ticket: &str) -> u16 {
    let (head, _stream) = running.ticket(tls, role, ticket).await;
    head.split(' ').nth(1).unwrap().parse().unwrap()
}

/// The reason of the last refused upgrade.
fn last_reason(running: &Running) -> RejectReason {
    running
        .events
        .events()
        .into_iter()
        .rev()
        .find_map(|event| match event {
            Event::UpgradeRejected { reason, .. } => Some(reason),
            _ => None,
        })
        .unwrap()
}

#[tokio::test]
async fn fv_live_restart_refuses_tickets_of_the_previous_process() {
    let signer = Signer::generate();
    let first = Running::start(Some(&signer), None, 900).await;
    // (start of the second process, accepted by it)
    let restarts = [
        (NOW - 7, true),
        (NOW - 6, true),
        (NOW - 5, false),
        (NOW - 4, false),
        (NOW, false),
    ];
    for tls in [false, true] {
        for (index, (started, accepted)) in restarts.into_iter().enumerate() {
            let ticket = signer.sign(&claims(Role::Viewer, &format!("restart-{tls}-{index}")));
            assert_eq!(status(&first, tls, Role::Viewer, &ticket).await, 101);
            let second = Running::start(Some(&signer), None, started).await;
            let got = status(&second, tls, Role::Viewer, &ticket).await;
            assert_eq!(got, if accepted { 101 } else { 401 }, "started {started}");
            if !accepted {
                assert_eq!(
                    last_reason(&second),
                    RejectReason::Ticket(TicketError::IssuedBeforeStart)
                );
                assert!(second.uses.lock().unwrap().is_empty());
            }
            if started == NOW - 5 || started == NOW - 6 {
                crate::fv::hit("055 055/B1");
            } else {
                crate::fv::hit("055");
            }
        }
    }
}

/// WS-041: only exp has a five-second tolerance. Compare the reply, reason
/// and consumption of the same jti at the last legal second and at expiry.
#[tokio::test]
async fn fv_live_expiry_at_check_controls_switch_and_consumption() {
    let viewer = Signer::generate();
    let server = Signer::generate();
    let running = Running::start(Some(&viewer), Some(&server), 900).await;
    for (role, signer) in [(Role::Viewer, &viewer), (Role::Server, &server)] {
        for tls in [false, true] {
            for exp in [NOW - 5, NOW - 4, NOW + 60] {
                for sx in [None, Some(NOW - 1), Some(NOW), Some(NOW + 1)] {
                    let jti = format!("edge-{tls}-{exp}-{sx:?}");
                    let mut payload = claims(role, &jti);
                    payload["iat"] = json!(exp - 60);
                    payload["exp"] = json!(exp);
                    if let Some(end) = sx {
                        payload["sx"] = json!(end);
                    }
                    let before = running.uses.lock().unwrap().len();
                    let ticket = signer.sign(&payload);
                    if exp == NOW - 5 || sx.is_some_and(|end| end <= NOW) {
                        running
                            .rejected(
                                tls,
                                role,
                                Some(&format!("binary, ticket.{ticket}")),
                                "",
                                401,
                                RejectReason::Ticket(TicketError::Expired),
                                Some(&jti),
                            )
                            .await;
                        assert_eq!(running.uses.lock().unwrap().len(), before);
                        let retry = signer.sign(&claims(role, &jti));
                        assert_eq!(status(&running, tls, role, &retry).await, 101);
                    } else {
                        assert_eq!(status(&running, tls, role, &ticket).await, 101);
                    }
                    assert_eq!(running.uses.lock().unwrap().len(), before + 1);
                    if exp == NOW - 4 && sx == Some(NOW) {
                        crate::fv::hit("056 056/B1");
                    } else {
                        crate::fv::hit("056");
                    }
                }
            }
        }
    }
}

/// The policy clock reads NOW, then the use record sees NOW + 1. A 101
/// racing sx must be followed by a close, never even a viewer greeting.
#[tokio::test]
async fn fv_live_session_end_during_record_never_relays() {
    use vnc_relay_application::events::{AbortReason, Stage};

    let viewer = Signer::generate();
    let server = Signer::generate();
    for (role, signer) in [(Role::Viewer, &viewer), (Role::Server, &server)] {
        for tls in [false, true] {
            let running = Running::start(Some(&viewer), Some(&server), 900).await;
            running.clock.step.store(1, Ordering::SeqCst);
            // exp + 5 is rechecked while recording. Equality there must
            // reject the upgrade before writing any use record.
            let mut expiring = claims(role, "record-window");
            expiring["iat"] = json!(NOW - 64);
            expiring["exp"] = json!(NOW - 4);
            running
                .rejected(
                    tls,
                    role,
                    Some(&format!("binary, ticket.{}", signer.sign(&expiring))),
                    "",
                    401,
                    RejectReason::Ticket(TicketError::Expired),
                    Some("record-window"),
                )
                .await;
            assert!(running.uses.lock().unwrap().is_empty());
            assert_no_registration(&running);
            crate::fv::hit("056");

            running.clock.wall.store(NOW, Ordering::SeqCst);
            let mut payload = claims(role, "sx-window");
            payload["sx"] = json!(NOW + 1);
            let (head, mut stream) = running.ticket(tls, role, &signer.sign(&payload)).await;
            if head.starts_with("HTTP/1.1 101 ") {
                let (opcode, close) = frame(&mut stream).await;
                assert_eq!(opcode, 8, "application data after sx");
                assert_eq!(&close[..2], &4013_u16.to_be_bytes());
                drop(stream);
                wait_for(&running, |event| {
                    matches!(event, Event::ConnectionAborted {
                        stage: Stage::InitialExchange,
                        reason: AbortReason::SessionExpired,
                        role: Some(actual),
                        ..
                    } if *actual == role)
                })
                .await;
                assert_eq!(running.uses.lock().unwrap().len(), 1);
            } else {
                assert_status(&head, 401);
                assert!(head.contains("WWW-Authenticate: VncRelayTicket\r\n"));
                assert_eq!(
                    last_reason(&running),
                    RejectReason::Ticket(TicketError::Expired)
                );
                assert!(running.uses.lock().unwrap().is_empty());
                assert_no_registration(&running);
            }
            let snapshot = running.runtime.snapshot(running.clock.as_ref());
            assert!(snapshot.waiting.is_empty() && snapshot.active.is_empty());
            assert_eq!(snapshot.target_connecting, 0);
            assert!(!running.events.events().iter().any(|event| matches!(
                event,
                Event::WaitingRegistered { .. } | Event::SessionStarted { .. }
            )));
            crate::fv::hit("056");
        }
    }
}

/// WS-041/042: policy at NOW, record at NOW+1, deadline sampled after
/// flush at NOW+2. Only the last sample can distinguish the two outcomes.
#[tokio::test]
async fn fv_live_session_expiry_after_record_preserves_consumption() {
    use vnc_relay_application::events::{AbortReason, Stage};

    let viewer = Signer::generate();
    let server = Signer::generate();
    for (role, signer) in [(Role::Viewer, &viewer), (Role::Server, &server)] {
        for tls in [false, true] {
            for end in [NOW + 2, NOW + 30] {
                let running = Running::start(Some(&viewer), Some(&server), 900).await;
                running.clock.step.store(1, Ordering::SeqCst);
                let mut payload = claims(role, "after-record");
                payload["sx"] = json!(end);
                let (head, mut stream) = running.ticket(tls, role, &signer.sign(&payload)).await;
                assert_status(&head, 101);
                if end == NOW + 2 {
                    let (opcode, close) = frame(&mut stream).await;
                    assert_eq!(opcode, 8, "application data at sx");
                    assert_eq!(&close[..2], &4013_u16.to_be_bytes());
                    assert_eq!(&close[2..], b"session_expired");
                    wait_for(&running, |event| {
                        matches!(event, Event::ConnectionAborted {
                            stage: Stage::InitialExchange,
                            reason: AbortReason::SessionExpired,
                            role: Some(actual),
                            ..
                        } if *actual == role)
                    })
                    .await;
                    assert!(!running.events.events().iter().any(|event| matches!(
                        event,
                        Event::WaitingRegistered { .. } | Event::SessionStarted { .. }
                    )));
                } else {
                    if role == Role::Viewer {
                        assert_data(&mut stream, b"RFB 000.000\n").await;
                    }
                    initial_request(&mut stream, "ID:0123").await;
                    wait_for(&running, |event| {
                        matches!(event, Event::WaitingRegistered { .. })
                    })
                    .await;
                }
                // Remove sx so expiry cannot mask a missing replay record.
                let retry = signer.sign(&claims(role, "after-record"));
                running
                    .rejected(
                        !tls,
                        role,
                        Some(&format!("binary, ticket.{retry}")),
                        "",
                        401,
                        RejectReason::Ticket(TicketError::Reused),
                        Some("after-record"),
                    )
                    .await;
                assert_eq!(running.uses.lock().unwrap().len(), 1);
                crate::fv::hit("056");
            }
        }
    }
}

#[tokio::test]
async fn fv_live_roles_use_one_jti_independently() {
    let viewer = Signer::generate();
    let server = Signer::generate();
    let running = Running::start(Some(&viewer), Some(&server), 900).await;
    let mut rng = Rng(0x0059_11fe);
    let rounds = if crate::fv::extended() { 40 } else { 8 };
    for round in 0..rounds {
        let jti = format!("both-{round}");
        let tickets = [
            (Role::Viewer, viewer.sign(&claims(Role::Viewer, &jti))),
            (Role::Server, server.sign(&claims(Role::Server, &jti))),
        ];
        let first = rng.below(2);
        for (order, index) in [first, 1 - first].into_iter().enumerate() {
            let (role, ticket) = &tickets[index];
            let tls = rng.below(2) == 1;
            assert_eq!(status(&running, tls, *role, ticket).await, 101);
            crate::fv::hit(if order == 0 { "059" } else { "059 059/B1" });
        }
        for (role, ticket) in &tickets {
            let tls = rng.below(2) == 1;
            assert_eq!(status(&running, tls, *role, ticket).await, 401);
            assert_eq!(
                last_reason(&running),
                RejectReason::Ticket(TicketError::Reused)
            );
            crate::fv::hit("057");
        }
    }
}

/// One paired relay session that was accepted before any key change.
struct Held {
    viewer: Box<dyn Io>,
    server: Box<dyn Io>,
}

impl Held {
    async fn exchange(&mut self) {
        send(&mut self.server, b"down").await;
        assert_data(&mut self.viewer, b"down").await;
        send(&mut self.viewer, b"up").await;
        assert_data(&mut self.server, b"up").await;
    }
}

#[tokio::test]
async fn fv_live_key_rotation_applies_to_the_next_check_only() {
    let signers: Vec<Signer> = (0..3).map(|_| Signer::generate()).collect();
    let kids = ["k0", "k1", "k2"];
    let published: Vec<Value> = signers.iter().zip(kids).map(|(s, k)| jwk(s, k)).collect();
    let dir = Scratch::new("rotation");
    let key_file = dir.0.join("viewer.jwks");
    std::fs::write(&key_file, jwks(&published[..1])).unwrap();

    let running = Running::start(Some(&signers[0]), None, 900).await;
    use_files(&running, &key_file, None);
    running.replace(|settings| {
        settings.relay.ticket.viewer.keys = TicketJwksStore
            .parse(jwks(&published[..1]).as_bytes())
            .unwrap();
    });
    let mut service = reloader(&running);

    // One session opened with a ticket of the first key, one of the next key.
    let first_ticket = signed(&signers[0], "k0", &claims(Role::Viewer, "held"));
    let (head, mut viewer) = running.ticket(false, Role::Viewer, &first_ticket).await;
    assert_status(&head, 101);
    // B1: the file is replaced right after the 101, before the initial exchange.
    std::fs::write(&key_file, jwks(&published[1..2])).unwrap();
    assert_eq!(reload(&running, &mut service), ReloadOutcome::Applied);
    assert_eq!(frame(&mut viewer).await, (2, b"RFB 000.000\n".to_vec()));
    let (head, mut server) = running
        .request(false, Role::Server, Some("binary"), "")
        .await;
    assert_status(&head, 101);
    initial_request(&mut viewer, "ID:0123").await;
    initial_request(&mut server, "ID:0123").await;
    let mut held = Held { viewer, server };
    held.exchange().await;
    assert_eq!(
        status(&running, false, Role::Viewer, &first_ticket).await,
        401
    );
    assert_eq!(
        last_reason(&running),
        RejectReason::Ticket(TicketError::Invalid)
    );
    crate::fv::hit("232 232/B1");

    let mut active: Vec<usize> = vec![1];
    let mut used: Vec<(usize, String)> = vec![(0, first_ticket)];
    let mut rng = Rng(0x0232_0001);
    let rounds = if crate::fv::extended() { 60 } else { 16 };
    for round in 0..rounds {
        // A new file: a valid subset of the three keys, or an invalid one.
        let broken = rng.below(4) == 0;
        let next: Vec<usize> = if broken {
            Vec::new()
        } else {
            let mask = 1 + rng.below(7);
            (0..3).filter(|key| mask & (1 << key) != 0).collect()
        };
        let text = if broken {
            match rng.below(3) {
                0 => "{".to_owned(),
                1 => jwks(&[]),
                _ => {
                    let mut private = published[0].clone();
                    private["d"] = json!("x");
                    jwks(&[private])
                }
            }
        } else {
            let keys: Vec<Value> = next.iter().map(|&key| published[key].clone()).collect();
            jwks(&keys)
        };
        std::fs::write(&key_file, text).unwrap();
        let before = running.cell.current();
        let expected = if broken {
            ReloadOutcome::Rejected
        } else if next == active {
            ReloadOutcome::Unchanged
        } else {
            ReloadOutcome::Applied
        };
        assert_eq!(reload(&running, &mut service), expected, "round {round}");
        if broken {
            assert!(Arc::ptr_eq(&before, &running.cell.current()));
            crate::fv::hit("231");
        } else {
            active = next;
        }
        held.exchange().await;

        // The next check uses exactly the active keys.
        for key in 0..3 {
            let jti = format!("round-{round}-{key}");
            let ticket = signed(&signers[key], kids[key], &claims(Role::Viewer, &jti));
            let tls = rng.below(2) == 1;
            let got = status(&running, tls, Role::Viewer, &ticket).await;
            if active.contains(&key) {
                assert_eq!(got, 101, "round {round} key {key}");
                used.push((key, ticket));
            } else {
                assert_eq!(got, 401, "round {round} key {key}");
                assert_eq!(
                    last_reason(&running),
                    RejectReason::Ticket(TicketError::Invalid)
                );
            }
        }
        // Use records outlive the rotation.
        let (key, ticket) = &used[rng.below(used.len())];
        assert_eq!(status(&running, false, Role::Viewer, ticket).await, 401);
        assert_eq!(
            last_reason(&running),
            RejectReason::Ticket(if active.contains(key) {
                TicketError::Reused
            } else {
                TicketError::Invalid
            }),
            "round {round}"
        );
        crate::fv::hit("232");
    }
}

#[tokio::test]
async fn fv_live_reload_refuses_keys_shared_across_roles() {
    let signers: Vec<Signer> = (0..5).map(|_| Signer::generate()).collect();
    let dir = Scratch::new("separation");
    let viewer_file = dir.0.join("viewer.jwks");
    let server_file = dir.0.join("server.jwks");
    let running = Running::start(Some(&signers[0]), Some(&signers[1]), 900).await;
    std::fs::write(&viewer_file, jwks(&[jwk(&signers[0], "v0")])).unwrap();
    std::fs::write(&server_file, jwks(&[jwk(&signers[1], "s1")])).unwrap();
    use_files(&running, &viewer_file, Some(&server_file));
    let mut service = reloader(&running);
    assert_eq!(reload(&running, &mut service), ReloadOutcome::Applied);

    let mut rng = Rng(0x0231_00b1);
    let mut active = (vec![0_usize], vec![1_usize]);
    let rounds = if crate::fv::extended() { 200 } else { 48 };
    let subset = |rng: &mut Rng| -> Vec<usize> {
        let first = rng.below(5);
        let mut keys = vec![first];
        if rng.below(2) == 0 {
            keys.push((first + 1 + rng.below(4)) % 5);
        }
        keys
    };
    let (mut shared_cases, mut separate_cases) = (0, 0);
    for round in 0..rounds {
        let viewer = subset(&mut rng);
        let server = subset(&mut rng);
        let shared = viewer.iter().any(|key| server.contains(key));
        // The key id differs between the files: only the point may match.
        for (file, keys, prefix) in [(&viewer_file, &viewer, "v"), (&server_file, &server, "s")] {
            let list: Vec<Value> = keys
                .iter()
                .map(|&key| jwk(&signers[key], &format!("{prefix}{key}")))
                .collect();
            std::fs::write(file, jwks(&list)).unwrap();
        }
        let before = running.cell.current();
        let outcome = reload(&running, &mut service);
        if shared {
            assert_eq!(outcome, ReloadOutcome::Rejected, "{viewer:?} {server:?}");
            assert!(Arc::ptr_eq(&before, &running.cell.current()));
            let rejection =
                running
                    .events
                    .events()
                    .into_iter()
                    .rev()
                    .find_map(|event| match event {
                        Event::ReloadRejected {
                            reason, config_key, ..
                        } => Some((reason, config_key)),
                        _ => None,
                    });
            assert_eq!(
                rejection,
                Some((
                    "ticket_keys_invalid".to_owned(),
                    Some("relay.ticket.server.public_keys_file".to_owned())
                ))
            );
            shared_cases += 1;
            crate::fv::hit("231 231/B1");
        } else {
            let sorted = |keys: &[usize]| {
                let mut keys = keys.to_vec();
                keys.sort_unstable();
                keys
            };
            let same = sorted(&viewer) == sorted(&active.0) && sorted(&server) == sorted(&active.1);
            let expected = if same {
                ReloadOutcome::Unchanged
            } else {
                ReloadOutcome::Applied
            };
            assert_eq!(outcome, expected, "{viewer:?} {server:?}");
            active = (viewer, server);
            separate_cases += 1;
            crate::fv::hit("231");
        }
        // Whatever happened, only the active sets open a connection.
        for (role, keys, prefix) in [
            (Role::Viewer, &active.0, "v"),
            (Role::Server, &active.1, "s"),
        ] {
            let key = rng.below(5);
            let kid = format!("{prefix}{key}");
            let ticket = signed(
                &signers[key],
                &kid,
                &claims(role, &format!("sep-{round}-{kid}")),
            );
            let expected = if keys.contains(&key) { 101 } else { 401 };
            assert_eq!(
                status(&running, false, role, &ticket).await,
                expected,
                "round {round}: {role:?} {kid}"
            );
        }
    }
    assert!(shared_cases > 0 && separate_cases > 0);
}
