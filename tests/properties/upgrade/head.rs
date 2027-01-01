// attach: crates/adapters/src/upgrade.rs::tests
//! Generated checks of the real request head reader (FV-042) and path
//! selection (FV-046). Expected values come from websocket-relay-v2 §1.1 and
//! are built from the generated parts, never by asking the product.

use std::pin::Pin;
use std::task::{Context, Poll};

use tokio::io::{AsyncRead, ReadBuf};
use vnc_relay_application::settings::{WsListenerSettings, WsRoleSettings};
use vnc_relay_domain::entry_point::Role;
use vnc_relay_domain::peer_ip::PeerIp;

use crate::upgrade::{HeadRead, Refusal, read_head};

/// Contract size of the largest request head, not the product constant.
const LIMIT: usize = 16 * 1024;

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    fn below(&mut self, bound: usize) -> usize {
        (self.next() % bound as u64) as usize
    }
}

/// Hands out `data` in reads that end at the given positions.
struct Chunked<'a> {
    data: &'a [u8],
    cuts: Vec<usize>,
    at: usize,
}

impl AsyncRead for Chunked<'_> {
    fn poll_read(
        mut self: Pin<&mut Self>,
        _: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<std::io::Result<()>> {
        let at = self.at;
        let cut = self
            .cuts
            .iter()
            .copied()
            .find(|&cut| cut > at)
            .unwrap_or(self.data.len());
        let count = buf.remaining().min(cut - at);
        buf.put_slice(&self.data[at..at + count]);
        self.at += count;
        Poll::Ready(Ok(()))
    }
}

/// A head of exactly `len` bytes (at least 64) with several header lines.
fn head_of(len: usize, rng: &mut Rng) -> Vec<u8> {
    let mut head = b"GET /relay/viewer HTTP/1.1\r\n".to_vec();
    while len - head.len() > 40 {
        let value = rng.below((len - head.len() - 20).min(3000)) + 1;
        head.extend_from_slice(b"X-Pad: ");
        head.extend((0..value).map(|_| b'a' + rng.below(26) as u8));
        head.extend_from_slice(b"\r\n");
    }
    // The last line brings the head to the exact length, blank line included.
    let value = len - head.len() - "Y: \r\n\r\n".len();
    head.extend_from_slice(b"Y: ");
    head.extend(std::iter::repeat_n(b'z', value));
    head.extend_from_slice(b"\r\n\r\n");
    assert_eq!(head.len(), len);
    head
}

#[tokio::test]
async fn fv_upgrade_head_keeps_the_bytes_read_with_it() {
    let mut rng = Rng(0x0042_0000_0000_0001);
    let rounds = if crate::fv::extended() { 4_000 } else { 400 };
    for round in 0..rounds {
        let len = match round % 6 {
            0 => 64 + rng.below(200),
            1 => 1000 + rng.below(50),
            2 => LIMIT - 8 + rng.below(9),
            3 => LIMIT + 1 + rng.below(8),
            4 => 2040 + rng.below(20),
            _ => 64 + rng.below(LIMIT - 64),
        };
        let mut input = head_of(len, &mut rng);
        // What follows the head: a masked frame start, another blank line, noise.
        let follow = match rng.below(4) {
            0 => 0,
            1 => 1 + rng.below(8),
            _ => 1 + rng.below(2600),
        };
        let mut tail = [0x82, 0xfd, 1, 2, 3, 4, 0x0d, 0x0a, 0x0d, 0x0a].to_vec();
        tail.resize(follow.max(tail.len()), 0);
        for byte in &mut tail[10..] {
            *byte = rng.next() as u8;
        }
        tail.truncate(follow);
        input.extend_from_slice(&tail);
        let step = match rng.below(4) {
            0 => 1,
            1 => 7,
            2 => input.len(),
            _ => 1 + rng.below(1500),
        };
        let mut cuts: Vec<usize> = (1..)
            .map(|index| index * step)
            .take_while(|&cut| cut < input.len())
            .collect();
        // Sometimes a read boundary falls inside the blank line.
        if round % 3 == 0 {
            cuts.push(len - 1 - rng.below(3));
            cuts.sort_unstable();
        }
        let mut io = Chunked {
            data: &input,
            cuts,
            at: 0,
        };
        let read = read_head(&mut io).await.unwrap();
        if len > LIMIT {
            assert_eq!(read, HeadRead::TooLarge, "round {round}, head {len}");
            continue;
        }
        let HeadRead::Complete { head, suffix } = read else {
            panic!("round {round}, head {len}: {read:?}");
        };
        assert_eq!(head, input[..len], "round {round}");
        let taken = io.at;
        assert_eq!(suffix, input[len..taken], "round {round}");
        let mut all = head;
        all.extend_from_slice(&suffix);
        all.extend_from_slice(&input[taken..]);
        assert_eq!(all, input, "round {round}: bytes lost or repeated");
        crate::fv::hit(if suffix.is_empty() {
            "042"
        } else {
            "042 042/B1"
        });

        // A head cut short is never reported as complete.
        let short = &input[..rng.below(len)];
        let mut io = Chunked {
            data: short,
            cuts: Vec::new(),
            at: 0,
        };
        assert_eq!(read_head(&mut io).await.unwrap(), HeadRead::Eof);
        crate::fv::hit("042");
    }
}

#[test]
fn fv_upgrade_only_exact_enabled_paths_select_a_role() {
    let mut rng = Rng(0x0046_0000_0000_0001);
    let rounds = if crate::fv::extended() { 20_000 } else { 2_000 };
    let paths = [
        "/relay/viewer",
        "/relay/server",
        "/relay",
        "/relay/",
        "/relay/viewer/",
        "/relay/server/",
        "//relay/viewer",
        "/relay//server",
        "/Relay/viewer",
        "/relay/Server",
        "/relay/VIEWER",
        "/relay/%76iewer",
        "/relay%2Fviewer",
        "/relay/./viewer",
        "/relay/server/../viewer",
        "/relay/viewerx",
        "/relay/view",
        "/x/relay/viewer",
        "/api/",
        "/api/v1/session",
        "/api/v1/relay/viewer",
        "/",
        "*",
        "http://relay.example/relay/viewer",
    ];
    let queries = [
        "",
        "?",
        "?id=1",
        "?/relay/server",
        "?path=/relay/viewer",
        "??",
        "?a/",
    ];
    for round in 0..rounds {
        let path = if round % 2 == 0 {
            paths[rng.below(2)]
        } else {
            paths[rng.below(paths.len())]
        };
        let query = queries[rng.below(queries.len())];
        let (viewer, server) = (rng.below(4) != 0, rng.below(4) != 0);
        let role_settings = |enabled| WsRoleSettings {
            enabled,
            ..Default::default()
        };
        let listener = WsListenerSettings {
            viewer: role_settings(viewer),
            server: role_settings(server),
            ..Default::default()
        };
        let head = format!(
            "GET {path}{query} HTTP/1.1\r\nHost: h\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Version: 13\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\n\r\n"
        );
        let expected = match path {
            "/relay/viewer" if viewer => Some(Role::Viewer),
            "/relay/server" if server => Some(Role::Server),
            _ => None,
        };
        let mut resolved = None;
        let decision = crate::upgrade::check(
            head.as_bytes(),
            &listener,
            &mut resolved,
            PeerIp::new(std::net::Ipv4Addr::LOCALHOST.into()),
            &mut None,
        );
        assert_eq!(resolved, expected, "{path}{query} {viewer} {server}");
        match expected {
            Some(role) => assert_eq!(decision.map(|upgrade| upgrade.role), Ok(role)),
            None => assert_eq!(decision, Err(Refusal::NotFound), "{path}{query}"),
        }
        let boundary = !query.is_empty() || path.ends_with('/') || path == "/relay";
        crate::fv::hit(if boundary { "046 046/B1" } else { "046" });
    }
}
