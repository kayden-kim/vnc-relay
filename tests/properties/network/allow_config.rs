// attach: crates/adapters/src/config_file.rs
//! FV-373: one malformed address item anywhere rejects the whole candidate.
use super::*;

const LISTS: [&str; 9] = [
    "relay.tcp_viewer.allow",
    "relay.tcp_server.allow",
    "relay.ws.trusted_proxies",
    "relay.ws.viewer.allow",
    "relay.ws.server.allow",
    "relay.wss.trusted_proxies",
    "relay.wss.viewer.allow",
    "relay.wss.server.allow",
    "relay.deny.sources",
];

/// Items that the contract refuses, one per kind of mistake.
const BAD: [&str; 12] = [
    "203.0.113.20-203.0.113.10",
    "2001:db8::9-2001:db8::1",
    "192.0.2.1-2001:db8::1",
    "192.0.2.1/24",
    "2001:db8::1/32",
    "192.0.2.0/33",
    "2001:db8::/129",
    "::ffff:192.0.2.1",
    "192.0.02.1",
    "*",
    "",
    "192.0.2.1 ",
];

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

fn good(rng: &mut Rng) -> String {
    let n = 1 + rng.below(200);
    match rng.below(6) {
        0 => format!("192.0.2.{n}"),
        1 => format!("198.51.{n}.0/24"),
        2 => format!("203.0.113.{n}-203.0.113.{}", n + rng.below(50)),
        3 => format!("2001:db8::{n:x}"),
        4 => format!("2001:db8:{n:x}::/48"),
        _ => format!("2001:db8::{n:x}-2001:db8::{:x}", n + rng.below(50)),
    }
}

fn config(lists: &[Vec<String>]) -> String {
    let array = |index: usize| {
        let items: Vec<_> = lists[index]
            .iter()
            .map(|item| format!("'{item}'"))
            .collect();
        format!("[{}]", items.join(", "))
    };
    format!(
        "[admin]\naccounts_file='accounts.toml'\n[management]\nlisten='127.0.0.1:8443'\n\
         [status]\nlisten='127.0.0.1:9090'\n\
         [relay.tcp_viewer]\nenabled=true\nlisten='127.0.0.1:5900'\nallow={}\n\
         [relay.tcp_server]\nallow={}\n\
         [relay.ws]\ntrusted_proxies={}\n[relay.ws.viewer]\nallow={}\n[relay.ws.server]\nallow={}\n\
         [relay.wss]\ntrusted_proxies={}\n[relay.wss.viewer]\nallow={}\n[relay.wss.server]\nallow={}\n\
         [relay.deny]\nsources={}\n",
        array(0),
        array(1),
        array(2),
        array(3),
        array(4),
        array(5),
        array(6),
        array(7),
        array(8),
    )
}

#[test]
fn fv_network_one_bad_address_item_rejects_the_whole_config() {
    let mut rng = Rng(0x2373);
    let rounds = if crate::fv::extended() { 40 } else { 2 };
    for round in 0..rounds {
        for (list, path) in LISTS.iter().enumerate() {
            for bad in BAD {
                let mut lists: Vec<Vec<String>> = (0..LISTS.len())
                    .map(|_| (0..rng.below(4)).map(|_| good(&mut rng)).collect())
                    .collect();
                let valid = config(&lists);
                let settings = parse(&valid, Path::new("."))
                    .unwrap_or_else(|error| panic!("round {round}: {error:?}\n{valid}"));
                assert_eq!(
                    settings
                        .relay
                        .tcp_viewer
                        .allow
                        .map(|allow| allow.items().len()),
                    Some(lists[0].len())
                );
                let at = usize::try_from(rng.below(lists[list].len() as u64 + 1)).unwrap();
                lists[list].insert(at, bad.to_owned());
                let text = config(&lists);
                let diagnostics = match parse(&text, Path::new(".")) {
                    Ok(_) => panic!("accepted {bad:?} in {path}"),
                    Err(diagnostics) => diagnostics,
                };
                let key = format!("{path}[{at}]");
                assert!(
                    diagnostics.iter().any(|d| d.key == key),
                    "{bad:?} at {key}: {diagnostics:?}"
                );
                crate::fv::hit("373");
            }
        }
    }
}
