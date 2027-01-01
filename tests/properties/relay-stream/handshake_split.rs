//! Generated checks of the real `HandshakeParser` (relay.md:RLY-002, FV-005):
//! chunk boundaries never change the request, the parser takes at most 250 bytes,
//! and it gives no verdict before it has them.
//!
//! Expected values come from repeater-handshake-v1 §1.2–1.3 and are built from the
//! generated parts, never by asking the parser. Every input derives from `SEED`,
//! so the same command replays a failure. Sweeps run in increasing order, so the
//! first failure of a sweep has its smallest split.

use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::path::Path;

use vnc_relay_domain::entry_point::EntryPoint;
use vnc_relay_domain::handshake::{
    HandshakeError, HandshakeParser, HandshakeRequest, Mode, Policy, TargetHost,
};

/// Contract length, not the product constant.
const REQUEST_LEN: usize = 250;
const SEED: u64 = 0x0005_0002_0250_0001;

const EXTENDED: bool = cfg!(feature = "extended");
/// Generated requests; every eight cover all shapes of `Request::generate`.
const REQUESTS: usize = if EXTENDED { 64 } else { 8 };
const RANDOM_PLANS: usize = if EXTENDED { 20_000 } else { 1_000 };
/// Cuts added to the two that always split a random plan's request.
const MAX_EXTRA_CUTS: usize = if EXTENDED { 64 } else { 8 };
/// Longest surplus that arrives with the last missing byte.
const MAX_OVERSHOOT: usize = if EXTENDED { 512 } else { 64 };

/// SplitMix64.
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

    fn pick<T: Copy>(&mut self, values: &[T]) -> T {
        values[self.below(values.len())]
    }

    fn text(&mut self, alphabet: &[u8], len: usize) -> String {
        (0..len).map(|_| char::from(self.pick(alphabet))).collect()
    }

    /// Stream bytes after the request. Half are digits, which would lengthen an
    /// unterminated value if the parser read past the request.
    fn follow_on(&mut self, len: usize) -> Vec<u8> {
        (0..len)
            .map(|_| {
                if self.below(2) == 0 {
                    b'0' + self.below(10) as u8
                } else {
                    self.next() as u8
                }
            })
            .collect()
    }

    /// Appends `count` cut points in `0..=end` and keeps all of them sorted.
    /// Equal neighbors make empty chunks.
    fn cuts(&mut self, cuts: &mut Vec<usize>, count: usize, end: usize) {
        cuts.extend((0..count).map(|_| self.below(end + 1)));
        cuts.sort_unstable();
    }
}

#[derive(Debug, PartialEq)]
enum Verdict {
    Target(TargetHost, u16),
    Relay(String),
    Rejected(HandshakeError),
}

fn finish(parser: HandshakeParser, request: &Request) -> Verdict {
    match parser.finish(request.entry, request.modes) {
        Ok(HandshakeRequest::Mode1(target)) => Verdict::Target(target.host, target.port),
        Ok(HandshakeRequest::Mode2(id)) => Verdict::Relay(id.as_str().to_owned()),
        Err(error) => Verdict::Rejected(error),
    }
}

struct Request {
    entry: EntryPoint,
    modes: Policy,
    wire: [u8; REQUEST_LEN],
    /// Offset of the first NUL, or `REQUEST_LEN` when the value fills the request.
    value_len: usize,
    expected: Verdict,
}

impl Request {
    fn generate(index: usize, rng: &mut Rng) -> Self {
        const DIGITS: &[u8] = b"0123456789";
        const LETTERS: &[u8] = b"abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ";
        let viewer = rng.pick(&[
            EntryPoint::TcpViewer,
            EntryPoint::WsViewer,
            EntryPoint::WssViewer,
        ]);
        let server = rng.pick(&[
            EntryPoint::TcpServer,
            EntryPoint::WsServer,
            EntryPoint::WssServer,
        ]);
        let port = 1 + rng.below(65_535) as u16;
        let mut modes = Policy {
            mode1_enabled: true,
            mode2_enabled: true,
        };
        let (entry, value, expected) = match index % 8 {
            0 => {
                let [a, b, c, d, ..] = rng.next().to_le_bytes();
                let target = TargetHost::Ip(IpAddr::V4(Ipv4Addr::new(a, b, c, d)));
                (
                    viewer,
                    format!("{a}.{b}.{c}.{d}:{port}"),
                    Verdict::Target(target, port),
                )
            }
            1 => {
                let len = 1 + rng.below(20);
                let label = rng.text(LETTERS, len);
                let dot = rng.pick(&["", "."]);
                let name = format!("{}.example", label.to_ascii_lowercase());
                (
                    viewer,
                    format!("{label}.Example{dot}"),
                    Verdict::Target(TargetHost::Name(name), 5900),
                )
            }
            2 => {
                let last = rng.next() as u16;
                let ip = Ipv6Addr::new(0x2001, 0x0db8, 0, 0, 0, 0, 0, last);
                (
                    viewer,
                    format!("[2001:db8::{last:x}]:{port}"),
                    Verdict::Target(TargetHost::Ip(IpAddr::V6(ip)), port),
                )
            }
            3 => {
                let len = 1 + rng.below(20);
                let id = rng.text(DIGITS, len);
                let entry = rng.pick(&[viewer, server]);
                (entry, format!("ID:{id}"), Verdict::Relay(id))
            }
            // The longest ID and name leave no room for a NUL.
            4 => {
                let id = rng.text(DIGITS, REQUEST_LEN - 3);
                let entry = rng.pick(&[viewer, server]);
                (entry, format!("ID:{id}"), Verdict::Relay(id))
            }
            5 => {
                let name = [63, 63, 63, 58].map(|len| rng.text(LETTERS, len)).join(".");
                let expected = TargetHost::Name(name.to_ascii_lowercase());
                (viewer, name, Verdict::Target(expected, 5900))
            }
            6 => (
                server,
                format!("192.0.2.{}:{port}", rng.below(256)),
                Verdict::Rejected(HandshakeError::Invalid),
            ),
            _ => {
                if rng.below(2) == 0 {
                    modes.mode2_enabled = false;
                    let id = rng.text(DIGITS, 4);
                    (
                        rng.pick(&[viewer, server]),
                        format!("ID:{id}"),
                        Verdict::Rejected(HandshakeError::ModeDisabled(Mode::Mode2)),
                    )
                } else {
                    modes.mode1_enabled = false;
                    (
                        viewer,
                        format!("192.0.2.30:{port}"),
                        Verdict::Rejected(HandshakeError::ModeDisabled(Mode::Mode1)),
                    )
                }
            }
        };
        let value_len = value.len();
        let mut wire = [0; REQUEST_LEN];
        wire[..value_len].copy_from_slice(value.as_bytes());
        // Bytes after the first NUL are ignored, whatever they are.
        if value_len + 1 < REQUEST_LEN && rng.below(2) == 0 {
            for byte in &mut wire[value_len + 1..] {
                *byte = rng.next() as u8;
            }
        }
        Self {
            entry,
            modes,
            wire,
            value_len,
            expected,
        }
    }

    fn corpus(rng: &mut Rng) -> Vec<Self> {
        (0..REQUESTS)
            .map(|index| Self::generate(index, rng))
            .collect()
    }
}

/// Feeds `stream` cut at `cuts` and judges every step against a byte count.
/// Returns the offset of the first byte left for the caller.
fn feed_chunks(
    parser: &mut HandshakeParser,
    stream: &[u8],
    cuts: &[usize],
    request: usize,
) -> usize {
    let (mut start, mut filled) = (0, 0);
    for &end in cuts.iter().chain([&stream.len()]) {
        let chunk = &stream[start..end];
        let expected = chunk.len().min(REQUEST_LEN - filled);
        let consumed = parser.feed(chunk);
        assert_eq!(
            consumed, expected,
            "consumed: seed={SEED:#x} request={request} chunk={start}..{end} cuts={cuts:?}"
        );
        filled += consumed;
        assert_eq!(
            parser.is_complete(),
            filled == REQUEST_LEN,
            "is_complete: seed={SEED:#x} request={request} filled={filled} cuts={cuts:?}"
        );
        start = end;
    }
    filled
}

/// Cases judged by one test, including the first failing one. Written when the
/// test ends, also by unwinding, for `scripts/formal_native.py` to collect.
struct Judged {
    test: &'static str,
    cases: u64,
    classes: BTreeMap<&'static str, u64>,
}

impl Judged {
    fn new(test: &'static str) -> Self {
        Self {
            test,
            cases: 0,
            classes: BTreeMap::new(),
        }
    }

    fn case(&mut self, class: &'static str) {
        self.cases += 1;
        *self.classes.entry(class).or_default() += 1;
    }
}

impl Drop for Judged {
    fn drop(&mut self) {
        // Unset in a direct `cargo test`.
        let Some(folder) = std::env::var_os("FORMAL_PARTS") else {
            return;
        };
        let classes: Vec<String> = self
            .classes
            .iter()
            .map(|(class, hits)| format!("\"{class}\":{hits}"))
            .collect();
        let part = format!(
            "{{\"test_id\":\"{}\",\"workload\":{{\"cases\":{},\"class_hits\":{{{}}}}}}}",
            self.test,
            self.cases,
            classes.join(",")
        );
        let path = std::path::Path::new(&folder).join(format!("{}.json", self.test));
        // A missing part leaves this test without a count, which the check rejects.
        if let Err(error) = std::fs::write(path, part) {
            eprintln!("{}: workload not recorded: {error}", self.test);
        }
    }
}

/// One writer for this binary. Both crates are pure Rust, with no build scripts,
/// external crates, or runtime fixtures. Observe the source trees and Cargo
/// configuration independently of the manifest and the adapter's rustc dep-info.
fn record_inputs() -> io::Result<()> {
    let Some(trace) = std::env::var_os("FORMAL_READS") else {
        return Ok(());
    };
    let package = Path::new(env!("CARGO_MANIFEST_DIR"));
    let root = package.ancestors().nth(3).unwrap();
    let domain = root.join("crates/domain");
    let mut inputs = Vec::new();
    for dir in [package, &domain.join("src")] {
        for entry in fs::read_dir(dir)? {
            let path = entry?.path();
            if path.extension().is_some_and(|ext| ext == "rs") {
                inputs.push(path);
            }
        }
    }
    for dir in [package, domain.as_path(), root] {
        inputs.push(dir.join("Cargo.toml"));
        for name in [
            "Cargo.lock",
            ".cargo/config",
            ".cargo/config.toml",
            "rust-toolchain",
            "rust-toolchain.toml",
        ] {
            let file = dir.join(name);
            if file.try_exists()? {
                inputs.push(file);
            }
        }
    }
    let mut paths = Vec::with_capacity(inputs.len());
    for input in inputs {
        let path = input
            .strip_prefix(root)
            .unwrap()
            .to_str()
            .ok_or_else(|| io::Error::other("non-UTF-8 source path"))?;
        let path = path.replace(std::path::MAIN_SEPARATOR, "/");
        if path.contains(['"', '\\']) || path.contains(char::is_control) {
            return Err(io::Error::other("unsupported source path in input trace"));
        }
        paths.push(format!("\"{path}\""));
    }
    fs::write(
        trace,
        format!(r#"{{"files":[{}],"complete":true}}"#, paths.join(",")),
    )
}

#[test]
fn split_plans_fill_exactly_one_request() {
    record_inputs().expect("record parser build inputs");
    let mut rng = Rng(SEED);
    let requests = Request::corpus(&mut rng);
    let mut judged = Judged::new("split_plans_fill_exactly_one_request");
    let judge = |index: usize, stream: &[u8], cuts: &[usize]| {
        let request = &requests[index];
        let mut parser = HandshakeParser::new();
        let leftover = feed_chunks(&mut parser, stream, cuts, index);
        assert_eq!(
            &stream[leftover..],
            &stream[REQUEST_LEN..],
            "leftover: seed={SEED:#x} request={index} cuts={cuts:?}"
        );
        assert_eq!(
            finish(parser, request),
            request.expected,
            "verdict: seed={SEED:#x} request={index} entry={:?} value={:?} cuts={cuts:?}",
            request.entry,
            String::from_utf8_lossy(&request.wire[..request.value_len])
        );
    };
    let streams: Vec<Vec<u8>> = requests
        .iter()
        .map(|request| {
            let len = rng.below(65);
            [&request.wire[..], &rng.follow_on(len)].concat()
        })
        .collect();

    for (index, stream) in streams.iter().enumerate() {
        for split in 0..=REQUEST_LEN {
            judged.case("two_chunk_split");
            // A split at 250 without follow-on bytes ends in an empty chunk.
            judge(index, stream, &[split]);
        }
        judged.case("one_byte_chunks");
        let every: Vec<usize> = (1..stream.len()).collect();
        judge(index, stream, &every);
    }
    let mut cuts = Vec::new();
    for plan in 0..RANDOM_PLANS {
        let index = plan % REQUESTS;
        let stream = &streams[index];
        // Two distinct cuts inside the request make at least three parts of it.
        let first = 1 + rng.below(REQUEST_LEN - 2);
        let second = first + 1 + rng.below(REQUEST_LEN - 1 - first);
        cuts.clear();
        cuts.extend([first, second]);
        let extra = rng.below(MAX_EXTRA_CUTS + 1);
        rng.cuts(&mut cuts, extra, stream.len());
        judged.case("multi_chunk");
        judge(index, stream, &cuts);
    }
}

#[test]
fn truncated_requests_stay_incomplete() {
    let mut rng = Rng(SEED);
    let requests = Request::corpus(&mut rng);
    let mut judged = Judged::new("truncated_requests_stay_incomplete");
    let mut cuts = Vec::new();
    for (index, request) in requests.iter().enumerate() {
        for received in 0..REQUEST_LEN {
            // Past the first NUL the value is already whole; the request is not.
            judged.case(if received > request.value_len {
                "truncated_after_nul"
            } else {
                "truncated_before_nul"
            });
            cuts.clear();
            let count = rng.below(MAX_EXTRA_CUTS + 1);
            rng.cuts(&mut cuts, count, received);
            let mut parser = HandshakeParser::new();
            feed_chunks(&mut parser, &request.wire[..received], &cuts, index);
            assert_eq!(
                finish(parser, request),
                Verdict::Rejected(HandshakeError::Incomplete),
                "verdict: seed={SEED:#x} request={index} received={received} cuts={cuts:?}"
            );
        }
    }
}

/// FV-005:B1: one byte is missing and a longer chunk arrives.
#[test]
fn one_remaining_byte_ignores_overshoot() {
    let mut rng = Rng(SEED);
    let requests = Request::corpus(&mut rng);
    let mut judged = Judged::new("one_remaining_byte_ignores_overshoot");
    let mut cuts = Vec::new();
    for (index, request) in requests.iter().enumerate() {
        let stream = [&request.wire[..], &rng.follow_on(MAX_OVERSHOOT)].concat();
        for surplus in 0..=MAX_OVERSHOOT {
            judged.case(if surplus == 0 {
                "last_byte_exact"
            } else {
                "last_byte_overshoot"
            });
            cuts.clear();
            let count = rng.below(MAX_EXTRA_CUTS + 1);
            rng.cuts(&mut cuts, count, REQUEST_LEN - 1);
            cuts.push(REQUEST_LEN - 1);
            let mut parser = HandshakeParser::new();
            let chunk = &stream[..REQUEST_LEN + surplus];
            let leftover = feed_chunks(&mut parser, chunk, &cuts, index);
            assert_eq!(
                &chunk[leftover..],
                &chunk[REQUEST_LEN..],
                "leftover: seed={SEED:#x} request={index} surplus={surplus}"
            );
            assert_eq!(
                parser.feed(b"123"),
                0,
                "consumed after completion: seed={SEED:#x} request={index} surplus={surplus}"
            );
            assert_eq!(
                finish(parser, request),
                request.expected,
                "verdict: seed={SEED:#x} request={index} surplus={surplus} cuts={cuts:?}"
            );
        }
    }
}
