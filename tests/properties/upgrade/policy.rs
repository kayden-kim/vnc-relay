// attach: crates/adapters/src/websocket.rs::tests
//! Generated checks of the real upgrade judgment `check_upgrade` (FV-047..053,
//! FV-060, FV-236). Expected values follow websocket-relay-v2 §1.1, §1.8 and
//! §1.9 and are computed from the generated parts, never by asking the product.
//! Every sequence derives from a fixed seed, so a failure replays.

use super::*;

use std::collections::{BTreeSet, HashSet};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::UNIX_EPOCH;

use serde_json::{Value, json};
use vnc_relay_application::reload::ports::ReloadTicketKeyStore;
use vnc_relay_application::settings::{Settings, TicketRoleSettings};
use vnc_relay_domain::allow_list::{AllowList, IpItem};
use vnc_relay_domain::deny_list::{DenyEntry, DenyList};
use vnc_relay_domain::origin::Origin;
use vnc_relay_testkit::ticket::Signer;

use crate::upgrade::{Refusal, switching_protocols};

pub(super) const NOW: u64 = 1_000_000;
const ROLES: [Role; 2] = [Role::Viewer, Role::Server];
const LISTENERS: [ListenerKind; 2] = [ListenerKind::Ws, ListenerKind::Wss];

pub(super) struct Rng(pub(super) u64);

impl Rng {
    pub(super) fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    pub(super) fn below(&mut self, bound: usize) -> usize {
        (self.next() % bound as u64) as usize
    }

    pub(super) fn flip(&mut self) -> bool {
        self.next() & 1 == 0
    }

    pub(super) fn pick<'a, T>(&mut self, values: &'a [T]) -> &'a T {
        &values[self.below(values.len())]
    }
}

pub(super) fn rounds(normal: usize, extended: usize) -> usize {
    if crate::fv::extended() {
        extended
    } else {
        normal
    }
}

type Hook = Box<dyn FnOnce() + Send>;

/// A fixed wall clock. The hook runs on the next wall read, which happens in
/// the middle of a ticket judgment.
struct HookClock {
    hook: Mutex<Option<Hook>>,
}

impl HookClock {
    fn new() -> Self {
        Self {
            hook: Mutex::new(None),
        }
    }
}

impl Clock for HookClock {
    fn monotonic(&self) -> Duration {
        Duration::from_secs(1)
    }

    fn wall(&self) -> SystemTime {
        let hook = self.hook.lock().unwrap().take();
        if let Some(hook) = hook {
            hook();
        }
        UNIX_EPOCH + Duration::from_secs(NOW)
    }
}

pub(super) fn allow(items: &[&str]) -> AllowList {
    AllowList::new(
        items
            .iter()
            .map(|item| IpItem::parse(item).unwrap())
            .collect(),
    )
}

fn deny(items: &[&str]) -> DenyList {
    DenyList::new(
        items
            .iter()
            .map(|item| DenyEntry::new((*item).to_owned(), IpItem::parse(item).unwrap()))
            .collect(),
    )
}

/// Both roles enabled on both listeners, loopback allowed, no tickets.
pub(super) fn base() -> Settings {
    let mut settings = crate::config_file::parse(
        "[admin]\naccounts_file='accounts.toml'\n[management]\nlisten='127.0.0.1:8443'\n[status]\nlisten='127.0.0.1:9090'\n",
        std::path::Path::new("."),
    )
    .unwrap();
    for listener in [&mut settings.relay.ws, &mut settings.relay.wss] {
        listener.viewer.enabled = true;
        listener.server.enabled = true;
        listener.viewer.allow = Some(allow(&["127.0.0.1"]));
        listener.server.allow = Some(allow(&["127.0.0.1"]));
    }
    settings
}

/// Applies the same change to the WS and the WSS listener.
pub(super) fn both(
    settings: &mut Settings,
    change: impl Fn(&mut vnc_relay_application::settings::WsListenerSettings),
) {
    change(&mut settings.relay.ws);
    change(&mut settings.relay.wss);
}

pub(super) fn set_allow(settings: &mut Settings, items: &[&str]) {
    both(settings, |listener| {
        listener.viewer.allow = Some(allow(items));
        listener.server.allow = Some(allow(items));
    });
}

pub(super) fn issuer(role: Role) -> String {
    format!("issuer.example/{}", role.as_str())
}

pub(super) fn role_ticket(role: Role, signer: &Signer) -> TicketRoleSettings {
    TicketRoleSettings {
        enabled: true,
        issuer: Some(issuer(role)),
        relay_host: Some("relay.example".into()),
        public_keys_file: Some("keys.json".into()),
        max_lifetime: Duration::from_secs(60),
        keys: signer.keys.clone(),
    }
}

pub(super) fn claims(role: Role, jti: &str) -> Value {
    json!({
        "iss": issuer(role),
        "aud": format!("vnc-relay/{}", role.as_str()),
        "rh": "relay.example",
        "rid": "0123",
        "jti": jti,
        "iat": NOW - 10,
        "exp": NOW + 50,
    })
}

struct Judge {
    cell: Arc<Cell<tokio_rustls::TlsAcceptor>>,
    uses: Arc<Mutex<UseTable>>,
    clock: HookClock,
}

impl Judge {
    fn new(settings: Settings) -> Self {
        Self {
            cell: Arc::new(Cell::new(ReloadSnapshot::new(
                candidate(settings),
                None,
                None,
            ))),
            uses: Arc::default(),
            clock: HookClock::new(),
        }
    }

    fn replace(&self, settings: Settings) {
        self.cell
            .replace(ReloadSnapshot::new(candidate(settings), None, None));
    }

    fn policy(&self, listener: ListenerKind) -> WsPolicy {
        let cell = Arc::clone(&self.cell);
        WsPolicy {
            accept: AcceptPolicy {
                allow: if listener == ListenerKind::Ws {
                    AllowSource::ws(cell)
                } else {
                    AllowSource::wss(cell)
                },
                relay_budget: ConnectionBudget::new(),
            },
            ticket_uses: Arc::clone(&self.uses),
            started_at: UNIX_EPOCH + Duration::from_secs(NOW - 100),
        }
    }

    /// The accepted ticket's `jti` or the refusal, and the forwarded address.
    fn judge(
        &self,
        listener: ListenerKind,
        head: &[u8],
        peer: &str,
    ) -> (Result<Option<String>, Refusal>, Option<PeerIp>) {
        let mut forwarded = None;
        let decision = check_upgrade(
            head,
            ip(peer),
            &self.policy(listener),
            &mut None,
            &mut forwarded,
            &self.clock,
        )
        .map(|(_, _, claims)| claims.map(|claims| claims.jti));
        (decision, forwarded)
    }

    fn records(&self) -> usize {
        self.uses.lock().unwrap().len()
    }
}

pub(super) fn ip(text: &str) -> PeerIp {
    PeerIp::new(text.parse().unwrap())
}

pub(super) fn request(role: Role, extra: &[String]) -> Vec<u8> {
    let mut head = format!(
        "GET /relay/{} HTTP/1.1\r\nHost: h\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Version: 13\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\n",
        role.as_str()
    );
    for line in extra {
        head.push_str(line);
        head.push_str("\r\n");
    }
    head.push_str("\r\n");
    head.into_bytes()
}

pub(super) fn offer(ticket: &str) -> String {
    format!("Sec-WebSocket-Protocol: binary, ticket.{ticket}")
}

fn ticket_refusal(reason: TicketError, jti: Option<&str>) -> Refusal {
    Refusal::Ticket {
        reason,
        jti: jti.map(str::to_owned),
    }
}

/// One `X-Forwarded-For` element in one of the accepted spellings.
fn spell(address: IpAddr, rng: &mut Rng) -> String {
    let text = match address {
        IpAddr::V4(v4) => match rng.below(3) {
            0 => format!("::ffff:{v4}"),
            1 => format!("[::FFFF:{v4}]"),
            _ => v4.to_string(),
        },
        IpAddr::V6(v6) => match rng.below(3) {
            0 => format!("[{v6}]"),
            1 => v6.to_string().to_uppercase(),
            _ => v6.to_string(),
        },
    };
    let pad = [" ", "\t", "", " \t "];
    format!("{}{text}{}", rng.pick(&pad), rng.pick(&pad))
}

/// Splits the elements into header lines, keeping their order.
fn forwarded_lines(elements: &[String], rng: &mut Rng) -> Vec<String> {
    let names = ["X-Forwarded-For", "x-forwarded-for", "X-FORWARDED-FOR"];
    let mut lines = Vec::new();
    let mut start = 0;
    while start < elements.len() {
        let end = start + 1 + rng.below(elements.len() - start);
        lines.push(format!(
            "{}: {}",
            rng.pick(&names),
            elements[start..end].join(",")
        ));
        start = end;
    }
    lines
}

const PROXIES: [&str; 2] = ["192.0.2.0/24", "2001:db8:ffff::/48"];

fn proxy_address(rng: &mut Rng) -> IpAddr {
    if rng.flip() {
        IpAddr::V4(Ipv4Addr::new(192, 0, 2, 1 + rng.below(250) as u8))
    } else {
        IpAddr::V6(Ipv6Addr::new(
            0x2001,
            0xdb8,
            0xffff,
            0,
            0,
            0,
            0,
            1 + rng.below(250) as u16,
        ))
    }
}

/// An untrusted client; never one of the fixed forged addresses.
fn client_address(rng: &mut Rng) -> IpAddr {
    if rng.flip() {
        IpAddr::V4(Ipv4Addr::new(198, 51, 100, 1 + rng.below(250) as u8))
    } else {
        IpAddr::V6(Ipv6Addr::new(
            0x2001,
            0xdb8,
            1,
            0,
            0,
            0,
            0,
            1 + rng.below(250) as u16,
        ))
    }
}

#[test]
fn fv_upgrade_takes_the_rightmost_untrusted_forwarded_address() {
    const FORGED: [&str; 2] = ["203.0.113.250", "2001:db8:2::250"];
    const LEFT: [&str; 8] = [
        "unknown",
        "",
        "_hidden",
        "example.test",
        "198.51.100.1:80",
        "[bad",
        FORGED[0],
        FORGED[1],
    ];
    let mut rng = Rng(0x0047_0000_0000_0001);
    for round in 0..rounds(600, 6_000) {
        let client = client_address(&mut rng);
        let client_text = client.to_string();
        let left: Vec<String> = (0..rng.below(4))
            .map(|_| (*rng.pick(&LEFT)).to_owned())
            .collect();
        let right: Vec<String> = (0..rng.below(4))
            .map(|_| {
                let proxy = proxy_address(&mut rng);
                spell(proxy, &mut rng)
            })
            .collect();
        let mut elements = left.clone();
        elements.push(spell(client, &mut rng));
        elements.extend(right.iter().cloned());
        let lines = forwarded_lines(&elements, &mut rng);
        let peer_trusted = round % 3 != 0;
        let peer = if peer_trusted {
            proxy_address(&mut rng).to_string()
        } else {
            format!("203.0.113.{}", 1 + rng.below(100))
        };
        let permit_judged = rng.flip();
        // Without the expected address, every plausible wrong pick is allowed.
        let judged = if peer_trusted { &client_text } else { &peer };
        let wrong = if peer_trusted { &peer } else { &client_text };
        let mut settings = base();
        both(&mut settings, |listener| {
            listener.trusted_proxies = allow(&PROXIES)
        });
        if permit_judged {
            set_allow(&mut settings, &[judged]);
        } else {
            set_allow(&mut settings, &[wrong, FORGED[0], FORGED[1]]);
        }
        let role = *rng.pick(&ROLES);
        let listener = *rng.pick(&LISTENERS);
        let (decision, forwarded) =
            Judge::new(settings).judge(listener, &request(role, &lines), &peer);
        assert_eq!(
            forwarded,
            peer_trusted.then(|| PeerIp::new(client)),
            "round {round}: {lines:?}"
        );
        let expected = if permit_judged {
            Ok(None)
        } else {
            Err(Refusal::IpNotAllowed(None))
        };
        assert_eq!(decision, expected, "round {round}: {peer} {lines:?}");
        let boundary = peer_trusted && lines.len() > 1 && !left.is_empty() && !right.is_empty();
        crate::fv::hit(if boundary { "047 047/B1" } else { "047" });
    }
}

#[test]
fn fv_upgrade_never_falls_back_to_the_proxy_address() {
    const BROKEN: [&str; 8] = [
        "unknown",
        "",
        "_hidden",
        "198.51.100.8:5900",
        "fe80::1%eth0",
        "[198.51.100.8]",
        "198.51.100",
        "[2001:db8::8]:5900",
    ];
    let mut rng = Rng(0x0048_0000_0000_0001);
    let signer = Signer::generate();
    for round in 0..rounds(160, 1_600) {
        let peer = proxy_address(&mut rng);
        let peer_text = peer.to_string();
        let client = client_address(&mut rng);
        let shape = round % 4;
        let elements: Vec<String> = match shape {
            0 => Vec::new(),
            1 => vec![String::new()],
            2 => {
                // Only trusted proxies, the peer itself among them.
                let mut chain: Vec<String> = (0..rng.below(3))
                    .map(|_| {
                        let proxy = proxy_address(&mut rng);
                        spell(proxy, &mut rng)
                    })
                    .collect();
                let at = rng.below(chain.len() + 1);
                chain.insert(at, spell(peer, &mut rng));
                chain
            }
            _ => {
                let mut chain = vec![spell(client, &mut rng), (*rng.pick(&BROKEN)).to_owned()];
                chain.extend((0..rng.below(3)).map(|_| {
                    let proxy = proxy_address(&mut rng);
                    spell(proxy, &mut rng)
                }));
                chain
            }
        };
        let lines = forwarded_lines(&elements, &mut rng);
        let role = *rng.pick(&ROLES);
        let listener = *rng.pick(&LISTENERS);
        let mut settings = base();
        both(&mut settings, |ws| ws.trusted_proxies = allow(&PROXIES));
        // The proxy and the client are both allowed: a fallback would pass.
        set_allow(&mut settings, &[&peer_text, &client.to_string()]);
        match role {
            Role::Viewer => settings.relay.ticket.viewer = role_ticket(role, &signer),
            Role::Server => settings.relay.ticket.server = role_ticket(role, &signer),
        }
        let judge = Judge::new(settings);
        let jti = format!("proxy-{round}");
        let ticket = offer(&signer.sign(&claims(role, &jti)));
        let mut extra = lines.clone();
        extra.push(ticket.clone());
        let (decision, forwarded) = judge.judge(listener, &request(role, &extra), &peer_text);
        assert_eq!(decision, Err(Refusal::ForwardedForInvalid), "{lines:?}");
        assert_eq!(forwarded, None, "no address is recorded: {lines:?}");
        assert_eq!(judge.records(), 0, "a refused request records no ticket");
        // The same ticket is still unused once the proxy supplies an address.
        let extra = [format!("X-Forwarded-For: {client}"), ticket];
        let (decision, forwarded) = judge.judge(listener, &request(role, &extra), &peer_text);
        assert_eq!(decision, Ok(Some(jti)));
        assert_eq!(forwarded, Some(PeerIp::new(client)));
        crate::fv::hit(if shape == 2 { "048 048/B1" } else { "048" });
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Site {
    https: bool,
    host: &'static str,
    port: u16,
}

impl Site {
    /// One of the spellings that names the same origin.
    fn spell(self, rng: &mut Rng) -> String {
        let scheme = match (self.https, rng.flip()) {
            (true, true) => "https",
            (true, false) => "HTTPS",
            (false, true) => "http",
            (false, false) => "Http",
        };
        let host = if rng.flip() {
            self.host.to_uppercase()
        } else {
            self.host.to_owned()
        };
        let default = if self.https { 443 } else { 80 };
        if self.port == default && rng.flip() {
            format!("{scheme}://{host}")
        } else {
            format!("{scheme}://{host}:{}", self.port)
        }
    }

    fn pool() -> Vec<Self> {
        let mut pool = Vec::new();
        for https in [true, false] {
            for host in ["a.example", "x.a.example", "[2001:db8::1]", "192.0.2.7"] {
                for port in [80, 443, 8443] {
                    pool.push(Self { https, host, port });
                }
            }
        }
        pool
    }
}

#[test]
fn fv_upgrade_checks_origin_against_the_selected_role_only() {
    const UNPARSABLE: [&str; 4] = [
        "null",
        "https://a.example/",
        "ftp://a.example",
        "https://a.example:443:1",
    ];
    let mut rng = Rng(0x0049_0000_0000_0001);
    let pool = Site::pool();
    for round in 0..rounds(700, 7_000) {
        let list = |rng: &mut Rng| -> Vec<Site> {
            (0..rng.below(3) + 1).map(|_| *rng.pick(&pool)).collect()
        };
        let viewer = list(&mut rng);
        let server = list(&mut rng);
        let mut settings = base();
        let parse = |sites: &[Site]| -> Vec<Origin> {
            sites
                .iter()
                .map(|site| {
                    let scheme = if site.https { "https" } else { "http" };
                    Origin::parse(&format!("{scheme}://{}:{}", site.host, site.port)).unwrap()
                })
                .collect()
        };
        both(&mut settings, |ws| {
            ws.viewer.allowed_origins = parse(&viewer);
            ws.server.allowed_origins = parse(&server);
        });
        let judge = Judge::new(settings);
        let role = *rng.pick(&ROLES);
        let listener = *rng.pick(&LISTENERS);
        let (own, other) = match role {
            Role::Viewer => (&viewer, &server),
            Role::Server => (&server, &viewer),
        };
        let chosen = match round % 5 {
            0 => *rng.pick(own),
            1 => *rng.pick(other),
            // Only the port differs from an allowed origin.
            2 => {
                let mut site = *rng.pick(own);
                site.port = if site.port == 8443 { 9443 } else { 8443 };
                site
            }
            _ => *rng.pick(&pool),
        };
        let kind = rng.below(10);
        let value = if kind == 0 {
            (*rng.pick(&UNPARSABLE)).to_owned()
        } else {
            chosen.spell(&mut rng)
        };
        let mut lines = vec![format!("Origin: {value}")];
        if kind == 1 {
            lines.push(format!("origin: {}", chosen.spell(&mut rng)));
        }
        let expected = match kind {
            0 => Err(Refusal::OriginNotAllowed(value.clone())),
            1 => Err(Refusal::Invalid),
            _ if own.contains(&chosen) => Ok(None),
            _ => Err(Refusal::OriginNotAllowed(value.clone())),
        };
        let (decision, _) = judge.judge(listener, &request(role, &lines), "127.0.0.1");
        assert_eq!(decision, expected, "round {round}: {own:?} {lines:?}");
        let (without, _) = judge.judge(listener, &request(role, &[]), "127.0.0.1");
        assert_eq!(without, Ok(None), "no Origin header skips the check");
        let other_only = other.contains(&chosen) && !own.contains(&chosen);
        let port_only = !own.contains(&chosen)
            && own
                .iter()
                .any(|site| site.https == chosen.https && site.host == chosen.host);
        let boundary = kind > 1 && (other_only || port_only);
        crate::fv::hit(if boundary { "049 049/B1" } else { "049" });
    }
}

#[test]
fn fv_upgrade_applies_the_role_allow_list_current_at_upgrade() {
    const PEER: &str = "127.0.0.1";
    let mut rng = Rng(0x0050_0000_0000_0001);
    let judge = Judge::new(base());
    // allowed[listener][role]
    let mut allowed = [[true; 2]; 2];
    for _ in 0..rounds(800, 8_000) {
        if rng.below(3) == 0 {
            let mut settings = base();
            for (listener, slot) in [&mut settings.relay.ws, &mut settings.relay.wss]
                .into_iter()
                .zip(&mut allowed)
            {
                *slot = [rng.flip(), rng.flip()];
                for (role, permitted) in [&mut listener.viewer, &mut listener.server]
                    .into_iter()
                    .zip(*slot)
                {
                    let item = if permitted { PEER } else { "192.0.2.1" };
                    role.allow = Some(allow(&[item]));
                }
            }
            judge.replace(settings);
        }
        let (l, r) = (rng.below(2), rng.below(2));
        let (decision, _) = judge.judge(LISTENERS[l], &request(ROLES[r], &[]), PEER);
        let expected = if allowed[l][r] {
            Ok(None)
        } else {
            Err(Refusal::IpNotAllowed(None))
        };
        assert_eq!(decision, expected, "{allowed:?} {l} {r}");
        crate::fv::hit("050");
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Offered {
    Fresh,
    Used,
    Missing,
    Twice,
    BadSignature,
    Expired,
}

#[test]
fn fv_upgrade_answers_only_the_first_failure_and_records_only_admitted() {
    const OFFERS: [Offered; 6] = [
        Offered::Fresh,
        Offered::Used,
        Offered::Missing,
        Offered::Twice,
        Offered::BadSignature,
        Offered::Expired,
    ];
    let signer = Signer::generate();
    let wrong = Signer::generate();
    let mut rng = Rng(0x0051_0000_0000_0001);
    // Every combination of the five checks, direct and behind a proxy.
    let mut cases = Vec::new();
    for bits in 0..32_u32 {
        for offered in OFFERS {
            cases.push((bits, offered));
        }
    }
    for (case, (bits, offered)) in cases.into_iter().enumerate() {
        let bit = |n: u32| bits & (1 << n) != 0;
        let (bad_origin, no_binary, denied, refused, proxied) =
            (bit(0), bit(1), bit(2), bit(3), bit(4));
        let role = *rng.pick(&ROLES);
        let listener = *rng.pick(&LISTENERS);
        let peer = "127.0.0.1";
        let client = if proxied { "198.51.100.7" } else { peer };
        let settings = |denied: bool, refused: bool| {
            let mut settings = base();
            both(&mut settings, |ws| {
                if proxied {
                    ws.trusted_proxies = allow(&[peer]);
                }
                let origins = vec![Origin::parse("https://ok.example").unwrap()];
                ws.viewer.allowed_origins = origins.clone();
                ws.server.allowed_origins = origins;
            });
            set_allow(
                &mut settings,
                &[if refused { "192.0.2.200" } else { client }],
            );
            if denied {
                settings.relay.deny = deny(&[client]);
            }
            settings.relay.ticket.viewer = role_ticket(Role::Viewer, &signer);
            settings.relay.ticket.server = role_ticket(Role::Server, &signer);
            settings
        };
        let jti = format!("order-{case}");
        let mut payload = claims(role, &jti);
        if offered == Offered::Expired {
            payload["iat"] = json!(NOW - 40);
            payload["exp"] = json!(NOW - 5);
        }
        let ticket = if offered == Offered::BadSignature {
            wrong.sign(&payload)
        } else {
            signer.sign(&payload)
        };
        let forwarded = proxied.then(|| format!("X-Forwarded-For: {client}"));
        let mut good: Vec<String> = forwarded.iter().cloned().collect();
        good.push(offer(&ticket));

        let judge = Judge::new(settings(false, false));
        if offered == Offered::Used {
            let (first, _) = judge.judge(listener, &request(role, &good), peer);
            assert_eq!(first, Ok(Some(jti.clone())));
        }
        judge.replace(settings(denied, refused));
        let binary = if no_binary { "" } else { "binary, " };
        let protocol = match offered {
            Offered::Missing if no_binary => Some("json".to_owned()),
            Offered::Missing => (case % 2 == 0).then(|| "binary".to_owned()),
            Offered::Twice => Some(format!("{binary}ticket.{ticket}, ticket.{ticket}")),
            _ => Some(format!("{binary}ticket.{ticket}")),
        };
        let origin = if bad_origin {
            Some("Origin: https://bad.example".to_owned())
        } else {
            (case % 3 == 0).then(|| "Origin: https://ok.example".to_owned())
        };
        let mut extra: Vec<String> = forwarded.iter().cloned().collect();
        extra.extend(origin);
        extra.extend(protocol.map(|value| format!("Sec-WebSocket-Protocol: {value}")));
        let before = judge.records();
        let (decision, _) = judge.judge(listener, &request(role, &extra), peer);
        let known = Some(jti.as_str());
        let (status, expected) = if bad_origin {
            (
                403,
                Err(Refusal::OriginNotAllowed("https://bad.example".to_owned())),
            )
        } else if no_binary {
            (400, Err(Refusal::SubprotocolNotSupported))
        } else if offered == Offered::Missing {
            (401, Err(ticket_refusal(TicketError::Missing, None)))
        } else if matches!(offered, Offered::Twice | Offered::BadSignature) {
            (401, Err(ticket_refusal(TicketError::Invalid, None)))
        } else if offered == Offered::Expired {
            (401, Err(ticket_refusal(TicketError::Expired, known)))
        } else if denied {
            (403, Err(Refusal::IpDenied(Some(jti.clone()))))
        } else if refused {
            (403, Err(Refusal::IpNotAllowed(Some(jti.clone()))))
        } else if offered == Offered::Used {
            (401, Err(ticket_refusal(TicketError::Reused, known)))
        } else {
            (101, Ok(Some(jti.clone())))
        };
        assert_eq!(decision, expected, "case {case}: {bits:05b} {offered:?}");
        match &decision {
            Err(refusal) => {
                let answer = String::from_utf8(refusal.answer()).unwrap();
                assert!(
                    answer.starts_with(&format!("HTTP/1.1 {status} ")),
                    "{answer}"
                );
                assert_eq!(answer.matches("HTTP/1.1 ").count(), 1);
                assert_eq!(judge.records(), before, "a refusal records nothing");
                crate::fv::hit("051");
            }
            Ok(_) => {
                assert_eq!(judge.records(), before + 1);
                crate::fv::hit("051");
            }
        }
        // A refused fresh ticket is still usable once every failure is gone.
        if offered == Offered::Fresh && decision.is_err() {
            judge.replace(settings(false, false));
            let (retry, _) = judge.judge(listener, &request(role, &good), peer);
            assert_eq!(retry, Ok(Some(jti.clone())), "case {case}");
            if proxied && denied && !bad_origin && !no_binary {
                crate::fv::hit("051 051/B1");
            }
        }
    }
}

#[test]
fn fv_upgrade_subprotocol_offers_follow_the_role_ticket_switch() {
    let signer = Signer::generate();
    let mut rng = Rng(0x0052_0000_0000_0001);
    for round in 0..rounds(600, 6_000) {
        let role = *rng.pick(&ROLES);
        let listener = *rng.pick(&LISTENERS);
        // The other role's switch never matters.
        let enabled = rng.flip();
        let other_enabled = rng.flip();
        let mut settings = base();
        for candidate_role in ROLES {
            if (candidate_role == role && enabled) || (candidate_role != role && other_enabled) {
                let ticket = role_ticket(candidate_role, &signer);
                match candidate_role {
                    Role::Viewer => settings.relay.ticket.viewer = ticket,
                    Role::Server => settings.relay.ticket.server = ticket,
                }
            }
        }
        let jti = format!("offer-{round}");
        let ticket = signer.sign(&claims(role, &jti));
        let valid = format!("ticket.{ticket}");
        let pool = [
            "binary",
            valid.as_str(),
            "ticket.garbage",
            "Binary",
            "BINARY",
            "binaryx",
            "chat",
            "",
        ];
        // Header lines of comma-separated tokens; the first shapes are fixed.
        let lines: Vec<Vec<&str>> = match round % 8 {
            0 => Vec::new(),
            1 => vec![vec![pool[1]]],
            2 => vec![vec!["binary", pool[1], pool[1]]],
            3 => vec![vec!["binary", pool[1]], vec!["ticket.garbage"]],
            _ => (0..rng.below(4))
                .map(|_| {
                    (0..rng.below(3) + 1)
                        .map(|_| {
                            pool[if rng.flip() {
                                rng.below(2)
                            } else {
                                rng.below(8)
                            }]
                        })
                        .collect()
                })
                .collect(),
        };
        let extra: Vec<String> = lines
            .iter()
            .map(|tokens| {
                let gap = if rng.flip() { "," } else { " , " };
                format!("Sec-WebSocket-Protocol: {}", tokens.join(gap))
            })
            .collect();
        let tokens: Vec<&str> = lines
            .iter()
            .flatten()
            .copied()
            .filter(|token| !token.is_empty())
            .collect();
        let binary = tokens.contains(&"binary");
        let tickets: Vec<&&str> = tokens
            .iter()
            .filter(|token| token.starts_with("ticket."))
            .collect();
        let expected = if !tokens.is_empty() && !binary {
            Err(Refusal::SubprotocolNotSupported)
        } else if !enabled {
            Ok(None)
        } else {
            match tickets.as_slice() {
                [] => Err(ticket_refusal(TicketError::Missing, None)),
                [one] if ***one == valid => Ok(Some(jti.clone())),
                _ => Err(ticket_refusal(TicketError::Invalid, None)),
            }
        };
        let judge = Judge::new(settings);
        let decision = check_upgrade(
            &request(role, &extra),
            ip("127.0.0.1"),
            &judge.policy(listener),
            &mut None,
            &mut None,
            &judge.clock,
        );
        let got = decision
            .as_ref()
            .map(|(_, _, claims)| claims.as_ref().map(|claims| claims.jti.clone()))
            .map_err(Clone::clone);
        assert_eq!(got, expected, "round {round}: {enabled} {lines:?}");
        assert_eq!(
            judge.records(),
            usize::from(matches!(expected, Ok(Some(_))))
        );
        if let Ok((upgrade, _, _)) = &decision {
            let answer = String::from_utf8(switching_protocols(upgrade)).unwrap();
            assert_eq!(
                answer.contains("Sec-WebSocket-Protocol: binary\r\n"),
                binary
            );
            assert!(!answer.contains("ticket."));
        }
        let boundary = tokens.is_empty() || (!binary && !tickets.is_empty()) || tickets.len() == 2;
        crate::fv::hit(if boundary { "052 052/B1" } else { "052" });
    }
}

#[test]
fn fv_upgrade_records_only_tickets_that_pass_the_role_policy() {
    let signers = [Signer::generate(), Signer::generate()];
    let stranger = Signer::generate();
    let mut rng = Rng(0x0053_0000_0000_0001);
    let mut settings = base();
    settings.relay.ticket.viewer = role_ticket(Role::Viewer, &signers[0]);
    settings.relay.ticket.server = role_ticket(Role::Server, &signers[1]);
    let judge = Judge::new(settings);
    for round in 0..rounds(240, 2_400) {
        let index = rng.below(2);
        let (role, other) = (ROLES[index], ROLES[1 - index]);
        let listener = *rng.pick(&LISTENERS);
        let jti = format!("policy-{round}");
        let known = Some(jti.as_str());
        let fault = round % 9;
        let mut payload = claims(role, &jti);
        match fault {
            1 => payload["aud"] = json!(format!("vnc-relay/{}", other.as_str())),
            2 => payload["iss"] = json!(issuer(other)),
            3 => payload["iss"] = json!(format!("{}/", issuer(role))),
            4 => payload["rh"] = json!("Relay.example"),
            5 => payload["rh"] = json!("relay.example:8443"),
            _ => {}
        }
        // Signature and key faults authenticate nothing, so no jti is known.
        let (ticket, jti_known) = match fault {
            6 => (stranger.sign(&payload), None),
            7 => (
                signers[index].sign_text(r#"{"alg":"ES256","kid":"other"}"#, &payload.to_string()),
                None,
            ),
            // The whole ticket of the other role, signed by its own key.
            8 => (signers[1 - index].sign(&claims(other, &jti)), None),
            _ => (signers[index].sign(&payload), known),
        };
        let before = judge.records();
        let (decision, _) = judge.judge(listener, &request(role, &[offer(&ticket)]), "127.0.0.1");
        if fault == 0 {
            assert_eq!(decision, Ok(Some(jti.clone())), "round {round}");
            assert_eq!(judge.records(), before + 1);
        } else {
            assert_eq!(
                decision,
                Err(ticket_refusal(TicketError::Invalid, jti_known)),
                "round {round}: fault {fault}"
            );
            assert_eq!(judge.records(), before, "fault {fault} recorded a use");
            let good = offer(&signers[index].sign(&claims(role, &jti)));
            let (retry, _) = judge.judge(listener, &request(role, &[good]), "127.0.0.1");
            assert_eq!(retry, Ok(Some(jti.clone())), "fault {fault} consumed jti");
        }
        crate::fv::hit(if matches!(fault, 1..=5 | 8) {
            "053 053/B1"
        } else {
            "053"
        });
    }
}

/// A key file with the chosen signers, signer `n` under kid `k<n>`.
fn key_file(signers: &[Signer], chosen: &BTreeSet<usize>) -> vnc_relay_domain::ticket::KeyList {
    let keys: Vec<Value> = chosen
        .iter()
        .map(|&n| {
            let file: Value = serde_json::from_str(&signers[n].jwks()).unwrap();
            let mut key = file["keys"][0].clone();
            key["kid"] = json!(format!("k{n}"));
            key
        })
        .collect();
    crate::ticket::TicketJwksStore
        .parse(json!({ "keys": keys }).to_string().as_bytes())
        .unwrap()
}

#[derive(Debug, Clone)]
struct RoleModel {
    enabled: bool,
    keys: BTreeSet<usize>,
    issuer: usize,
    host: usize,
    max_lifetime: u64,
}

struct Issued {
    role: usize,
    signer: usize,
    issuer: usize,
    host: usize,
    lifetime: u64,
    jti: String,
    compact: String,
}

#[test]
fn fv_upgrade_replacement_keeps_use_records_and_judges_new_requests() {
    const ISSUERS: [&str; 2] = ["issuer.example/old", "issuer.example/new"];
    const HOSTS: [&str; 2] = ["relay.example", "new-relay.example"];
    let signers = [Signer::generate(), Signer::generate(), Signer::generate()];
    let mut rng = Rng(0x0060_0000_0000_0001);
    for sequence in 0..rounds(20, 200) {
        let initial = RoleModel {
            enabled: true,
            keys: BTreeSet::from([0]),
            issuer: 0,
            host: 0,
            max_lifetime: 60,
        };
        let mut model = [initial.clone(), initial];
        let apply = |model: &[RoleModel; 2]| {
            let mut settings = base();
            for (index, role) in model.iter().enumerate() {
                let ticket = TicketRoleSettings {
                    enabled: role.enabled,
                    issuer: Some(ISSUERS[role.issuer].into()),
                    relay_host: Some(HOSTS[role.host].into()),
                    public_keys_file: Some("keys.json".into()),
                    max_lifetime: Duration::from_secs(role.max_lifetime),
                    keys: key_file(&signers, &role.keys),
                };
                match ROLES[index] {
                    Role::Viewer => settings.relay.ticket.viewer = ticket,
                    Role::Server => settings.relay.ticket.server = ticket,
                }
            }
            settings
        };
        let judge = Judge::new(apply(&model));
        let mut issued: Vec<Issued> = Vec::new();
        // (role, jti) with the number of replacements made before its use.
        let mut used: Vec<(usize, String, usize)> = Vec::new();
        let mut replacements = 0;
        for step in 0..rounds(60, 120) {
            // The first steps: use, off, submit, on, submit, rotate, submit.
            let change = match step {
                1 => Some(0),
                3 => Some(1),
                5 => Some(2),
                0 | 2 | 4 | 6 => None,
                _ => (rng.below(3) == 0).then(|| 3 + rng.below(6)),
            };
            if let Some(change) = change {
                let index = if step < 7 { 0 } else { rng.below(2) };
                let role = &mut model[index];
                match change {
                    0 => role.enabled = false,
                    1 => role.enabled = true,
                    2 => role.keys = BTreeSet::from([0, 1]),
                    3 => role.enabled = !role.enabled,
                    4 => {
                        role.keys = (0..3).filter(|_| rng.flip()).collect();
                        if role.keys.is_empty() {
                            role.keys.insert(rng.below(3));
                        }
                    }
                    5 => role.issuer ^= 1,
                    6 => role.host ^= 1,
                    7 => role.max_lifetime = 90 - role.max_lifetime,
                    _ => {}
                }
                judge.replace(apply(&model));
                replacements += 1;
                continue;
            }
            let ticket = if step > 0 && (step < 7 || rng.below(3) != 0) {
                if step < 7 { 0 } else { rng.below(issued.len()) }
            } else {
                let role = if step < 7 { 0 } else { rng.below(2) };
                let current = &model[role];
                let mut new = Issued {
                    role,
                    signer: *current.keys.first().unwrap(),
                    issuer: current.issuer,
                    host: current.host,
                    lifetime: 20,
                    jti: format!("jti-{}", rng.below(12)),
                    compact: String::new(),
                };
                if step > 6 && rng.below(3) == 0 {
                    new.signer = rng.below(3);
                    new.issuer = rng.below(2);
                    new.host = rng.below(2);
                    new.lifetime = *rng.pick(&[20, 40, 60]);
                }
                let mut payload = claims(ROLES[role], &new.jti);
                payload["iss"] = json!(ISSUERS[new.issuer]);
                payload["rh"] = json!(HOSTS[new.host]);
                payload["exp"] = json!(NOW - 10 + new.lifetime);
                let header = format!(r#"{{"alg":"ES256","kid":"k{}"}}"#, new.signer);
                new.compact = signers[new.signer].sign_text(&header, &payload.to_string());
                issued.push(new);
                issued.len() - 1
            };
            let ticket = &issued[ticket];
            let role = &model[ticket.role];
            let prior = used
                .iter()
                .find(|(index, jti, _)| *index == ticket.role && *jti == ticket.jti)
                .map(|(_, _, at)| *at);
            let signed = role.keys.contains(&ticket.signer);
            let passes = signed
                && ticket.issuer == role.issuer
                && ticket.host == role.host
                && ticket.lifetime <= role.max_lifetime;
            let expected = if !role.enabled {
                Ok(None)
            } else if !passes {
                Err(ticket_refusal(
                    TicketError::Invalid,
                    signed.then_some(ticket.jti.as_str()),
                ))
            } else if prior.is_some() {
                Err(ticket_refusal(TicketError::Reused, Some(&ticket.jti)))
            } else {
                Ok(Some(ticket.jti.clone()))
            };
            let listener = *rng.pick(&LISTENERS);
            let head = request(ROLES[ticket.role], &[offer(&ticket.compact)]);
            let (decision, _) = judge.judge(listener, &head, "127.0.0.1");
            assert_eq!(
                decision, expected,
                "sequence {sequence} step {step}: {role:?}"
            );
            if let Ok(Some(jti)) = &expected {
                used.push((ticket.role, jti.clone(), replacements));
            }
            assert_eq!(judge.records(), used.len(), "sequence {sequence}");
            let boundary = prior.is_some_and(|at| at < replacements);
            crate::fv::hit(if boundary { "060 060/B1" } else { "060" });
        }
        let unique: HashSet<_> = used.iter().map(|(role, jti, _)| (role, jti)).collect();
        assert_eq!(unique.len(), used.len());
    }
}

const CLIENT: &str = "198.51.100.7";
pub(super) const PEER: &str = "127.0.0.1";

#[derive(Debug, Clone)]
pub(super) struct Version {
    pub(super) enabled: bool,
    trusted: bool,
    origins: [bool; 2],
    pub(super) allow_peer: bool,
    allow_client: bool,
}

const SITES: [&str; 2] = ["https://one.example", "https://two.example"];

impl Version {
    pub(super) fn generate(rng: &mut Rng) -> Self {
        Self {
            enabled: rng.below(5) != 0,
            trusted: rng.flip(),
            origins: [rng.flip(), rng.flip()],
            allow_peer: rng.flip(),
            allow_client: rng.flip(),
        }
    }

    pub(super) fn settings(&self) -> Settings {
        let mut settings = base();
        let origins: Vec<Origin> = SITES
            .iter()
            .zip(self.origins)
            .filter(|(_, on)| *on)
            .map(|(site, _)| Origin::parse(site).unwrap())
            .collect();
        let mut items = vec!["192.0.2.200"];
        if self.allow_peer {
            items.push(PEER);
        }
        if self.allow_client {
            items.push(CLIENT);
        }
        set_allow(&mut settings, &items);
        both(&mut settings, |ws| {
            ws.viewer.enabled = self.enabled;
            ws.viewer.allowed_origins = origins.clone();
            if self.trusted {
                ws.trusted_proxies = allow(&[PEER]);
            }
        });
        settings
    }

    /// The contract's answer when this one version judges the whole request.
    pub(super) fn judge(
        &self,
        origin: Option<usize>,
        jti: Option<&str>,
    ) -> (Result<Option<String>, Refusal>, Option<PeerIp>) {
        if !self.enabled {
            return (Err(Refusal::NotFound), None);
        }
        let forwarded = self.trusted.then(|| ip(CLIENT));
        if let Some(site) = origin
            && !self.origins[site]
        {
            let refusal = Refusal::OriginNotAllowed(SITES[site].to_owned());
            return (Err(refusal), forwarded);
        }
        let permitted = if self.trusted {
            self.allow_client
        } else {
            self.allow_peer
        };
        let jti = jti.map(str::to_owned);
        let decision = if permitted {
            Ok(jti)
        } else {
            Err(Refusal::IpNotAllowed(jti))
        };
        (decision, forwarded)
    }
}

pub(super) fn versioned_request(origin: Option<usize>, ticket: Option<&str>) -> Vec<u8> {
    let mut extra = vec![format!("X-Forwarded-For: {CLIENT}")];
    extra.extend(origin.map(|site| format!("Origin: {}", SITES[site])));
    extra.extend(ticket.map(offer));
    request(Role::Viewer, &extra)
}

#[test]
fn fv_upgrade_replacement_during_judgment_does_not_mix_versions() {
    let signer = Signer::generate();
    let mut rng = Rng(0x0236_0000_0000_0001);
    let mut replaced = 0;
    for round in 0..rounds(150, 1_500) {
        let (a, b) = (Version::generate(&mut rng), Version::generate(&mut rng));
        let origin = (rng.below(3) != 0).then(|| rng.below(2));
        let jti = format!("version-{round}");
        let ticket = signer.sign(&claims(Role::Viewer, &jti));
        let with_ticket = |version: &Version| {
            let mut settings = version.settings();
            settings.relay.ticket.viewer = role_ticket(Role::Viewer, &signer);
            settings
        };
        let judge = Judge::new(with_ticket(&a));
        // The writer starts while the judgment is between its proxy/origin
        // checks and its deny/allow checks.
        let writer = Arc::new(Mutex::new(None));
        let started = Arc::clone(&writer);
        let cell = Arc::clone(&judge.cell);
        let next = with_ticket(&b);
        *judge.clock.hook.lock().unwrap() = Some(Box::new(move || {
            *started.lock().unwrap() = Some(std::thread::spawn(move || {
                cell.replace(ReloadSnapshot::new(candidate(next), None, None));
            }));
            std::thread::sleep(Duration::from_millis(2));
        }));
        let head = versioned_request(origin, Some(&ticket));
        let got = judge.judge(ListenerKind::Ws, &head, PEER);
        assert_eq!(
            got,
            a.judge(origin, Some(&jti)),
            "round {round}: {a:?} -> {b:?}"
        );
        let thread = writer.lock().unwrap().take();
        if let Some(thread) = thread {
            thread.join().unwrap();
            replaced += 1;
            crate::fv::hit("236");
            // The next request is judged by the replacement alone.
            let jti = format!("next-{round}");
            let head = versioned_request(origin, Some(&signer.sign(&claims(Role::Viewer, &jti))));
            assert_eq!(
                judge.judge(ListenerKind::Ws, &head, PEER),
                b.judge(origin, Some(&jti)),
                "round {round}"
            );
        }
    }
    assert!(replaced > 20, "too few judgments reached the replacement");
}

#[test]
fn fv_upgrade_concurrent_replacement_yields_one_whole_version() {
    let mut rng = Rng(0x0236_0000_0000_0002);
    for round in 0..rounds(40, 400) {
        let (a, b) = (Version::generate(&mut rng), Version::generate(&mut rng));
        let origin = (rng.below(3) != 0).then(|| rng.below(2));
        let judge = Judge::new(a.settings());
        let policy = judge.policy(ListenerKind::Ws);
        let stop = Arc::new(AtomicBool::new(false));
        let flipper = {
            let (cell, stop) = (Arc::clone(&judge.cell), Arc::clone(&stop));
            let versions = [a.settings(), b.settings()];
            std::thread::spawn(move || {
                let mut n = 0;
                while !stop.load(Ordering::Relaxed) {
                    n ^= 1;
                    let next = candidate(versions[n].clone());
                    cell.replace(ReloadSnapshot::new(next, None, None));
                    std::thread::yield_now();
                }
            })
        };
        let head = versioned_request(origin, None);
        let expected = [a.judge(origin, None), b.judge(origin, None)];
        for _ in 0..200 {
            let mut forwarded = None;
            let decision = check_upgrade(
                &head,
                ip(PEER),
                &policy,
                &mut None,
                &mut forwarded,
                &judge.clock,
            )
            .map(|_| None);
            let got = (decision, forwarded);
            assert!(
                expected.contains(&got),
                "round {round}: {got:?} mixes {a:?} and {b:?}"
            );
        }
        stop.store(true, Ordering::Relaxed);
        flipper.join().unwrap();
        crate::fv::hit("236");
    }
}
