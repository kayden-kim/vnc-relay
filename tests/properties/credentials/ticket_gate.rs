// attach: crates/adapters/src/websocket.rs::tests
//! FV-055..059 on the real upgrade decision (`check_upgrade`): signature,
//! claims, IP recheck, and the use record under its lock. The test holds that
//! lock to fix the order of the two clock reads and of competing requests.
//! Expected values follow websocket-relay-v2 §1.9.3 and §1.9.4.

use std::collections::HashSet;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde_json::{Value, json};
use vnc_relay_application::ports::Clock;
use vnc_relay_application::reload::snapshot::{Cell, ReloadSnapshot};
use vnc_relay_application::settings::TicketRoleSettings;
use vnc_relay_domain::budget::ConnectionBudget;
use vnc_relay_testkit::ticket::Signer;

use super::*;
use crate::net::AllowSource;

struct Rng(u64);

impl Rng {
    fn below(&mut self, bound: u64) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        (z ^ (z >> 31)) % bound
    }
}

#[derive(Default)]
struct GateClock {
    wall: AtomicU64,
    reads: AtomicU64,
}

impl Clock for GateClock {
    fn monotonic(&self) -> Duration {
        Duration::ZERO
    }
    fn wall(&self) -> SystemTime {
        let now = UNIX_EPOCH + Duration::from_secs(self.wall.load(Ordering::SeqCst));
        self.reads.fetch_add(1, Ordering::SeqCst);
        now
    }
}

struct Gate {
    viewer: Signer,
    server: Signer,
    policy: WsPolicy,
    clock: GateClock,
}

impl Gate {
    fn new() -> Self {
        let viewer = Signer::generate();
        let server = Signer::generate();
        let mut settings = crate::config_file::parse(
            "[admin]\naccounts_file='accounts.toml'\n[management]\nlisten='127.0.0.1:8443'\n[status]\nlisten='127.0.0.1:9090'\n",
            std::path::Path::new("."),
        )
        .unwrap();
        let allow = vnc_relay_domain::allow_list::AllowList::new(vec![
            vnc_relay_domain::allow_list::IpItem::parse("127.0.0.1").unwrap(),
        ]);
        settings.relay.ws.viewer.enabled = true;
        settings.relay.ws.server.enabled = true;
        settings.relay.ws.viewer.allow = Some(allow.clone());
        settings.relay.ws.server.allow = Some(allow);
        for (role, signer) in [(Role::Viewer, &viewer), (Role::Server, &server)] {
            *settings.relay.ticket.role_mut(role) = TicketRoleSettings {
                enabled: true,
                issuer: Some("issuer.example".into()),
                relay_host: Some("relay.example".into()),
                public_keys_file: Some("keys.json".into()),
                max_lifetime: Duration::from_secs(60),
                keys: signer.keys.clone(),
            };
        }
        let cell = Arc::new(Cell::<tokio_rustls::TlsAcceptor>::new(ReloadSnapshot::new(
            vnc_relay_application::reload::ConfigCandidate {
                settings,
                presence: Default::default(),
            },
            None,
            None,
        )));
        let policy = WsPolicy {
            accept: AcceptPolicy {
                allow: AllowSource::ws(cell),
                relay_budget: ConnectionBudget::new(),
            },
            ticket_uses: Arc::default(),
            started_at: UNIX_EPOCH,
        };
        Self {
            viewer,
            server,
            policy,
            clock: GateClock::default(),
        }
    }

    /// A process start: an empty use record and a new start time.
    fn restart(&mut self, started_at_secs: u64) {
        self.policy.ticket_uses = Arc::default();
        self.policy.started_at = UNIX_EPOCH + Duration::from_secs(started_at_secs);
    }

    fn sign(&self, role: Role, jti: &str, iat: u64, exp: u64, sx: Option<u64>) -> String {
        let mut claims: Value = json!({"iss":"issuer.example","aud":format!("vnc-relay/{}", role.as_str()),
            "rh":"relay.example","rid":"0123","jti":jti,"iat":iat,"exp":exp});
        if let Some(sx) = sx {
            claims["sx"] = json!(sx);
        }
        match role {
            Role::Viewer => self.viewer.sign(&claims),
            Role::Server => self.server.sign(&claims),
        }
    }

    fn request(&self, role: Role, ticket: &str) -> Result<(), TicketError> {
        let head = format!(
            "GET /relay/{} HTTP/1.1\r\nHost: localhost\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Version: 13\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\nSec-WebSocket-Protocol: binary, ticket.{ticket}\r\n\r\n",
            role.as_str()
        );
        let peer = vnc_relay_domain::peer_ip::PeerIp::new("127.0.0.1".parse().unwrap());
        match check_upgrade(
            head.as_bytes(),
            peer,
            &self.policy,
            &mut None,
            &mut None,
            &self.clock,
        ) {
            Ok((upgrade, _, claims)) => {
                assert_eq!(upgrade.role, role);
                assert!(claims.is_some());
                Ok(())
            }
            Err(Refusal::Ticket { reason, .. }) => Err(reason),
            Err(_) => panic!("refused outside the ticket check"),
        }
    }

    fn records(&self) -> usize {
        self.policy.ticket_uses.lock().unwrap().len()
    }

    /// Starts one request per ticket while the use record is locked. Every
    /// request passes its first time check at the current wall time, then the
    /// wall moves to `record_now`, then the lock opens.
    fn race(&self, role: Role, tickets: &[&str], record_now: u64) -> Vec<Result<(), TicketError>> {
        self.clock.reads.store(0, Ordering::SeqCst);
        thread::scope(|scope| {
            let held = self.policy.ticket_uses.lock().unwrap();
            let requests: Vec<_> = tickets
                .iter()
                .map(|ticket| scope.spawn(move || self.request(role, ticket)))
                .collect();
            let limit = Instant::now() + Duration::from_secs(10);
            while self.clock.reads.load(Ordering::SeqCst) < tickets.len() as u64 {
                assert!(Instant::now() < limit, "requests did not reach the record");
                thread::yield_now();
            }
            thread::sleep(Duration::from_millis(5));
            self.clock.wall.store(record_now, Ordering::SeqCst);
            drop(held);
            requests
                .into_iter()
                .map(|request| request.join().unwrap())
                .collect()
        })
    }
}

#[test]
fn fv_ticket_issued_before_restart_is_refused() {
    let mut gate = Gate::new();
    let mut rng = Rng(0x0055_0001);
    let rounds = if crate::fv::extended() { 2_000 } else { 210 };
    for round in 0..rounds {
        let role = [Role::Viewer, Role::Server][rng.below(2) as usize];
        let started = 10_000 + rng.below(100_000);
        let offset = (round % 7) as i64 - 3;
        let iat = (started + 5).checked_add_signed(offset).unwrap();
        let life = 10 + rng.below(51);
        let ticket = gate.sign(role, "restart", iat, iat + life, None);
        let now = iat - 5 + rng.below(life + 10);
        gate.restart(started);
        gate.clock.wall.store(now, Ordering::SeqCst);
        let expected = if offset <= 0 {
            Err(TicketError::IssuedBeforeStart)
        } else {
            Ok(())
        };
        assert_eq!(
            gate.request(role, &ticket),
            expected,
            "round {round}: started {started}, iat {iat}, now {now}"
        );
        assert_eq!(gate.records(), usize::from(offset > 0));
        if offset == 0 || offset == 1 {
            crate::fv::hit("055 055/B1");
        } else {
            crate::fv::hit("055");
        }
        // Accepted once, then the process restarts while the ticket is still
        // in time: the lost use record must not allow it again.
        if offset > 0 && now < iat + life + 4 {
            let restarted = now + 1;
            gate.restart(restarted);
            gate.clock.wall.store(restarted, Ordering::SeqCst);
            assert_eq!(
                gate.request(role, &ticket),
                Err(TicketError::IssuedBeforeStart),
                "round {round}: replay after restart at {restarted}"
            );
            assert_eq!(gate.records(), 0);
            crate::fv::hit("055");
        }
    }
}

#[test]
fn fv_ticket_exp_has_skew_and_sx_has_none() {
    let mut gate = Gate::new();
    let iat = 10_000;
    for life in [10, 11, 37, 60] {
        let exp = iat + life;
        for now in [
            iat,
            exp - 1,
            exp,
            exp + 3,
            exp + 4,
            exp + 5,
            exp + 6,
            exp + 100,
        ] {
            for sx in [
                None,
                Some(now - 1),
                Some(now),
                Some(now + 1),
                Some(exp + 1_000),
            ] {
                gate.restart(100);
                gate.clock.wall.store(now, Ordering::SeqCst);
                let ticket = gate.sign(Role::Viewer, "time", iat, exp, sx);
                let ended = now >= exp + 5 || sx.is_some_and(|sx| sx <= now);
                let expected = if ended {
                    Err(TicketError::Expired)
                } else {
                    Ok(())
                };
                assert_eq!(
                    gate.request(Role::Viewer, &ticket),
                    expected,
                    "exp {exp}, now {now}, sx {sx:?}"
                );
                assert_eq!(gate.records(), usize::from(!ended));
                if now == exp + 4 && sx == Some(now) {
                    crate::fv::hit("056 056/B1");
                } else {
                    crate::fv::hit("056");
                }
            }
        }
    }
}

#[test]
fn fv_ticket_concurrent_requests_record_one_use() {
    let mut gate = Gate::new();
    let mut rng = Rng(0x0057_0001);
    let rounds = if crate::fv::extended() { 300 } else { 40 };
    for round in 0..rounds {
        let role = [Role::Viewer, Role::Server][rng.below(2) as usize];
        let requests = 2 + rng.below(7) as usize;
        let now = 10_000 + rng.below(1_000);
        gate.restart(100);
        gate.clock.wall.store(now, Ordering::SeqCst);
        let ticket = gate.sign(role, "once", now, now + 60, None);
        // Reissued tickets with the same jti are the same use.
        let reissued = gate.sign(role, "once", now - 1, now + 30, None);
        let tickets: Vec<&str> = (0..requests)
            .map(|_| {
                if rng.below(3) == 0 {
                    reissued.as_str()
                } else {
                    ticket.as_str()
                }
            })
            .collect();
        let results = gate.race(role, &tickets, now);
        let accepted = results.iter().filter(|result| result.is_ok()).count();
        assert_eq!(accepted, 1, "round {round}: {results:?}");
        assert!(
            results
                .iter()
                .all(|result| matches!(result, Ok(()) | Err(TicketError::Reused)))
        );
        assert_eq!(gate.records(), 1);
        crate::fv::hit("057 057/B1");
    }
}

#[test]
fn fv_ticket_time_is_read_again_inside_the_record_lock() {
    let mut gate = Gate::new();
    let mut rng = Rng(0x0058_0001);
    let iat = 10_000;
    for life in [10, 33, 60] {
        let exp = iat + life;
        for checked_before_end in [1, 2, 5] {
            for record_offset in [3, 4, 5, 6, 50] {
                let check_now = exp + 5 - checked_before_end;
                let record_now = exp + record_offset;
                if record_now < check_now {
                    continue;
                }
                let role = [Role::Viewer, Role::Server][rng.below(2) as usize];
                gate.restart(100);
                gate.clock.wall.store(check_now, Ordering::SeqCst);
                let ticket = gate.sign(role, "late", iat, exp, None);
                let expired = record_offset >= 5;
                let expected = if expired {
                    Err(TicketError::Expired)
                } else {
                    Ok(())
                };
                assert_eq!(
                    gate.race(role, &[&ticket], record_now),
                    vec![expected],
                    "exp {exp}, checked {check_now}, recorded {record_now}"
                );
                assert_eq!(gate.records(), usize::from(!expired));
                if checked_before_end == 1 && record_offset == 5 {
                    crate::fv::hit("058 058/B1");
                } else {
                    crate::fv::hit("058");
                }
            }
        }
    }
}

#[test]
fn fv_ticket_jti_is_recorded_per_role() {
    let mut gate = Gate::new();
    let mut rng = Rng(0x0059_0001);
    let sequences = if crate::fv::extended() { 100 } else { 12 };
    for sequence in 0..sequences {
        gate.restart(100);
        let now = 10_000 + sequence;
        gate.clock.wall.store(now, Ordering::SeqCst);
        let mut used: HashSet<(Role, u64)> = HashSet::new();
        for step in 0..24 {
            let role = [Role::Viewer, Role::Server][rng.below(2) as usize];
            let jti = rng.below(4);
            let ticket = gate.sign(role, &format!("shared-{jti}"), now, now + 60, None);
            let other = match role {
                Role::Viewer => Role::Server,
                Role::Server => Role::Viewer,
            };
            let first = used.insert((role, jti));
            let expected = if first {
                Ok(())
            } else {
                Err(TicketError::Reused)
            };
            assert_eq!(
                gate.request(role, &ticket),
                expected,
                "sequence {sequence} step {step}: {role:?} {jti}"
            );
            assert_eq!(gate.records(), used.len());
            if first && used.contains(&(other, jti)) {
                crate::fv::hit("059 059/B1");
            } else if !first {
                crate::fv::hit("057");
            } else {
                crate::fv::hit("059");
            }
        }
    }
}
