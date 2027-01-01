// attach: crates/adapters/src/websocket_stream.rs
//! Generated properties of the real `WsRelayStream` decoder, encoder and
//! keepalive (FV-064..070, 072, 074..078). Expected values come from the frames
//! the generator built and from websocket-relay-v2 §1.4-1.6, never from the
//! decoder. The transport is an in-memory double with generated chunking.

use std::collections::VecDeque;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::task::{Wake, Waker};
use std::time::Duration;

use tokio::time::{self, Instant};

use super::*;

const B: usize = 16 * 1024;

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

    fn chance(&mut self, one_in: usize) -> bool {
        self.below(one_in) == 0
    }

    /// Bytes below 0x40: they never look like a server control frame header.
    fn data(&mut self, len: usize) -> Vec<u8> {
        (0..len).map(|_| (self.next() & 0x3f) as u8).collect()
    }

    fn mask(&mut self) -> [u8; 4] {
        (self.next() as u32 | 1).to_be_bytes()
    }
}

fn iterations(default: usize, extended: usize) -> usize {
    if crate::fv::extended() {
        extended
    } else {
        default
    }
}

struct Net {
    input: VecDeque<u8>,
    eof: bool,
    output: Vec<u8>,
    allowance: usize,
    shutdowns: usize,
    max_read: usize,
    stutter: bool,
    stutter_next: bool,
    broken: bool,
    rng: Rng,
}

type Shared = Arc<Mutex<Net>>;

struct Pipe {
    net: Shared,
    vectored: bool,
}

impl Pipe {
    fn write_slices(&self, slices: &[&[u8]]) -> Poll<io::Result<usize>> {
        let mut net = self.net.lock().expect("net");
        if net.broken {
            return Poll::Ready(Err(io::ErrorKind::ConnectionReset.into()));
        }
        if net.allowance == 0 {
            return Poll::Pending;
        }
        let mut written = 0;
        for slice in slices {
            let count = slice.len().min(net.allowance);
            net.output.extend_from_slice(&slice[..count]);
            if net.allowance != usize::MAX {
                net.allowance -= count;
            }
            written += count;
            if count < slice.len() {
                break;
            }
        }
        Poll::Ready(Ok(written))
    }
}

impl AsyncRead for Pipe {
    fn poll_read(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        let mut net = self.net.lock().expect("net");
        if net.stutter {
            net.stutter_next = !net.stutter_next;
            if net.stutter_next {
                cx.waker().wake_by_ref();
                return Poll::Pending;
            }
        }
        if net.input.is_empty() {
            return if net.eof {
                Poll::Ready(Ok(()))
            } else {
                Poll::Pending
            };
        }
        let max = net.max_read;
        let chunk = 1 + net.rng.below(max);
        let count = chunk.min(buf.remaining()).min(net.input.len());
        for byte in net.input.drain(..count) {
            buf.put_slice(&[byte]);
        }
        Poll::Ready(Ok(()))
    }
}

impl AsyncWrite for Pipe {
    fn poll_write(
        self: Pin<&mut Self>,
        _: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        self.write_slices(&[buf])
    }

    fn poll_write_vectored(
        self: Pin<&mut Self>,
        _: &mut Context<'_>,
        bufs: &[io::IoSlice<'_>],
    ) -> Poll<io::Result<usize>> {
        if self.vectored {
            let slices: Vec<&[u8]> = bufs.iter().map(|slice| &**slice).collect();
            self.write_slices(&slices)
        } else {
            let first = bufs.iter().find(|slice| !slice.is_empty());
            self.write_slices(&[first.map_or(&[][..], |slice| &**slice)])
        }
    }

    fn is_write_vectored(&self) -> bool {
        self.vectored
    }

    fn poll_flush(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<io::Result<()>> {
        Poll::Ready(Ok(()))
    }

    fn poll_shutdown(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<io::Result<()>> {
        self.net.lock().expect("net").shutdowns += 1;
        Poll::Ready(Ok(()))
    }
}

#[derive(Default)]
struct Wakes(AtomicUsize);

impl Wake for Wakes {
    fn wake(self: Arc<Self>) {
        self.0.fetch_add(1, Ordering::SeqCst);
    }
}

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
enum End {
    /// Waiting for more input.
    Idle,
    Eof,
    Failed(ConnectionErrorKind),
}

struct Drive {
    ws: WsRelayStream<Pipe>,
    net: Shared,
    wakes: Arc<Wakes>,
    waker: Waker,
}

struct Setup {
    m: usize,
    budget: usize,
    suffix: Vec<u8>,
    ping: Duration,
    pong: Duration,
}

impl Default for Setup {
    fn default() -> Self {
        Self {
            m: 1 << 20,
            budget: B,
            suffix: Vec::new(),
            ping: Duration::from_secs(300),
            pong: Duration::from_secs(300),
        }
    }
}

impl Drive {
    fn new(rng: &mut Rng, setup: Setup) -> Self {
        let net = Arc::new(Mutex::new(Net {
            input: VecDeque::new(),
            eof: false,
            output: Vec::new(),
            allowance: usize::MAX,
            shutdowns: 0,
            max_read: usize::MAX >> 1,
            stutter: false,
            stutter_next: false,
            broken: false,
            rng: Rng(rng.next()),
        }));
        let pipe = Pipe {
            net: net.clone(),
            vectored: rng.chance(2),
        };
        let ws = WsRelayStream::new(
            pipe,
            setup.suffix,
            setup.m,
            setup.budget,
            Transport::Ws,
            KeepaliveSettings {
                tcp_idle: Duration::from_secs(60),
                tcp_interval: Duration::from_secs(10),
                tcp_probes: 6,
                ws_ping: setup.ping,
                ws_pong_timeout: setup.pong,
            },
        );
        let wakes = Arc::new(Wakes::default());
        let waker = Waker::from(wakes.clone());
        Self {
            ws,
            net,
            wakes,
            waker,
        }
    }

    fn net(&self) -> std::sync::MutexGuard<'_, Net> {
        self.net.lock().expect("net")
    }

    fn feed(&self, bytes: &[u8]) {
        self.net().input.extend(bytes);
    }

    fn output(&self) -> Vec<u8> {
        self.net().output.clone()
    }

    fn read(&mut self, len: usize) -> Poll<io::Result<Vec<u8>>> {
        let mut cx = Context::from_waker(&self.waker);
        let mut bytes = vec![0; len];
        let mut buf = ReadBuf::new(&mut bytes);
        match Pin::new(&mut self.ws).poll_read(&mut cx, &mut buf) {
            Poll::Ready(Ok(())) => {
                let filled = buf.filled().len();
                bytes.truncate(filled);
                Poll::Ready(Ok(bytes))
            }
            Poll::Ready(Err(error)) => Poll::Ready(Err(error)),
            Poll::Pending => Poll::Pending,
        }
    }

    /// Reads until the stream waits for input, ends or fails.
    fn drain(&mut self, rng: &mut Rng, max_buf: usize, out: &mut Vec<u8>) -> End {
        for _ in 0..2_000_000 {
            let woken = self.wakes.0.load(Ordering::SeqCst);
            let len = 1 + rng.below(max_buf);
            match self.read(len) {
                Poll::Ready(Ok(bytes)) if bytes.is_empty() => return End::Eof,
                Poll::Ready(Ok(bytes)) => out.extend_from_slice(&bytes),
                Poll::Ready(Err(error)) => return End::Failed(RelayStreamError::classify(&error)),
                Poll::Pending if self.wakes.0.load(Ordering::SeqCst) == woken => return End::Idle,
                Poll::Pending => {}
            }
        }
        panic!("read never settles");
    }

    fn write(&mut self, bytes: &[u8]) -> Poll<io::Result<usize>> {
        let mut cx = Context::from_waker(&self.waker);
        Pin::new(&mut self.ws).poll_write(&mut cx, bytes)
    }

    fn flush(&mut self) -> Poll<io::Result<()>> {
        let mut cx = Context::from_waker(&self.waker);
        Pin::new(&mut self.ws).poll_flush(&mut cx)
    }

    fn maintain(&mut self) -> Poll<io::Result<()>> {
        let mut cx = Context::from_waker(&self.waker);
        Pin::new(&mut self.ws).poll_maintenance(&mut cx)
    }

    fn close(&mut self, action: RelayCloseAction) -> Poll<io::Result<()>> {
        let mut cx = Context::from_waker(&self.waker);
        Pin::new(&mut self.ws).poll_close(&mut cx, action)
    }
}

/// A raw client frame: `b0` is FIN, RSV and opcode; `marker` and `extended`
/// are the length encoding as given, canonical or not.
fn raw(b0: u8, marker: u8, extended: &[u8], mask: Option<[u8; 4]>, payload: &[u8]) -> Vec<u8> {
    let mut out = vec![b0, marker | if mask.is_some() { 0x80 } else { 0 }];
    out.extend_from_slice(extended);
    match mask {
        Some(mask) => {
            out.extend_from_slice(&mask);
            out.extend(payload.iter().enumerate().map(|(i, b)| b ^ mask[i % 4]));
        }
        None => out.extend_from_slice(payload),
    }
    out
}

fn length(len: usize) -> (u8, Vec<u8>) {
    if len <= 125 {
        (len as u8, Vec::new())
    } else if len <= 65535 {
        (126, (len as u16).to_be_bytes().to_vec())
    } else {
        (127, (len as u64).to_be_bytes().to_vec())
    }
}

fn frame(rng: &mut Rng, fin: bool, opcode: u8, payload: &[u8]) -> Vec<u8> {
    let (marker, extended) = length(payload.len());
    let mask = rng.mask();
    raw(
        if fin { 0x80 } else { 0 } | opcode,
        marker,
        &extended,
        Some(mask),
        payload,
    )
}

fn close_frame(rng: &mut Rng, code: Option<u16>, reason: &[u8]) -> Vec<u8> {
    let mut payload = Vec::new();
    if let Some(code) = code {
        payload.extend_from_slice(&code.to_be_bytes());
        payload.extend_from_slice(reason);
    }
    frame(rng, true, 8, &payload)
}

#[derive(Debug)]
struct Sent {
    op: u8,
    payload: Vec<u8>,
    complete: bool,
}

/// Parses the server side of the wire. Panics on any malformed header, which is
/// what a frame inserted inside another frame produces.
fn parse(mut wire: &[u8]) -> Vec<Sent> {
    let mut frames = Vec::new();
    while wire.len() >= 2 {
        let op = wire[0];
        assert!(
            matches!(op, 0x82 | 0x88 | 0x89 | 0x8a),
            "server frame start {op:#x}"
        );
        assert_eq!(wire[1] & 0x80, 0, "server frames are unmasked");
        let (header, len) = match wire[1] {
            126 if wire.len() >= 4 => {
                let len = usize::from(u16::from_be_bytes([wire[2], wire[3]]));
                assert!(len > 125, "canonical length");
                (4, len)
            }
            127 if wire.len() >= 10 => {
                let len = u64::from_be_bytes(wire[2..10].try_into().expect("length")) as usize;
                assert!(len > 65535, "canonical length");
                (10, len)
            }
            126 | 127 => break,
            len => (2, usize::from(len)),
        };
        let end = wire.len().min(header + len);
        frames.push(Sent {
            op: op & 0x0f,
            payload: wire[header..end].to_vec(),
            complete: end == header + len,
        });
        wire = &wire[end..];
    }
    frames
}

fn close_payload(frames: &[Sent]) -> Vec<&[u8]> {
    frames
        .iter()
        .filter(|f| f.op == 8 && f.complete)
        .map(|f| f.payload.as_slice())
        .collect()
}

fn small_len(rng: &mut Rng) -> usize {
    match rng.below(8) {
        0 => 0,
        1 => rng.pick(&[1, 2, 3, 4, 5]),
        2 => rng.pick(&[124, 125, 126, 127]),
        _ => rng.below(40),
    }
}

/// spec: websocket.md:WS-007
#[tokio::test(start_paused = true)]
async fn fv_frames_payload_survives_every_boundary() {
    let mut rng = Rng(0x6500);
    for case in 0..iterations(400, 4000) {
        let mut wire = Vec::new();
        let mut expected = Vec::new();
        // Payload offsets at which a new non-empty data frame starts.
        let mut starts = Vec::new();
        let mut longest = 1;
        for _ in 0..1 + rng.below(4) {
            let fragments = 1 + rng.below(4);
            let mut message = 0;
            for index in 0..fragments {
                let len = if case % 97 == 0 && index == 0 {
                    rng.pick(&[65535, 65536, 65537])
                } else {
                    small_len(&mut rng)
                };
                let payload = rng.data(len);
                message += len;
                if len > 0 {
                    starts.push(expected.len());
                }
                expected.extend_from_slice(&payload);
                let opcode = if index == 0 { 2 } else { 0 };
                wire.extend(frame(&mut rng, index + 1 == fragments, opcode, &payload));
            }
            longest = longest.max(message);
        }
        let split = rng.below(wire.len().min(1023) + 1);
        let setup = Setup {
            m: longest + rng.below(3),
            suffix: wire[..split].to_vec(),
            ..Setup::default()
        };
        let mut drive = Drive::new(&mut rng, setup);
        drive.net().max_read = rng.pick(&[1, 3, 7, 64, 5000]);
        drive.net().stutter = rng.chance(2);
        drive.feed(&wire[split..]);
        let max_buf = rng.pick(&[1, 5, 64, 4096]);
        let mut got = Vec::new();
        // Cumulative payload offsets where one read call ended.
        let mut ends = Vec::new();
        loop {
            let woken = drive.wakes.0.load(Ordering::SeqCst);
            match drive.read(1 + rng.below(max_buf)) {
                Poll::Ready(Ok(bytes)) => {
                    assert!(!bytes.is_empty(), "case {case}: empty message is not EOF");
                    got.extend_from_slice(&bytes);
                    ends.push(got.len());
                }
                Poll::Ready(Err(error)) => panic!("case {case}: {error}"),
                Poll::Pending if drive.wakes.0.load(Ordering::SeqCst) == woken => break,
                Poll::Pending => {}
            }
            assert!(drive.ws.holding_rx_bytes() <= B);
        }
        assert_eq!(got, expected, "case {case}");

        // The other direction: M splits the writes, never the bytes.
        let m = 1 + rng.below(300);
        let mut drive = Drive::new(
            &mut rng,
            Setup {
                m,
                ..Setup::default()
            },
        );
        let sent_len = rng.below(2000);
        let data = rng.data(sent_len);
        let mut accepted = 0;
        while accepted < data.len() || drive.ws.pending_write_len() > 0 {
            drive.net().allowance = 1 + rng.below(50);
            let end = data.len().min(accepted + 1 + rng.below(700));
            match drive.write(&data[accepted..end]) {
                Poll::Ready(Ok(count)) => accepted += count,
                Poll::Ready(Err(error)) => panic!("case {case}: {error}"),
                Poll::Pending => {}
            }
        }
        let sent: Vec<u8> = parse(&drive.output())
            .into_iter()
            .flat_map(|f| {
                assert!(f.op == 2 && f.complete && f.payload.len() <= m);
                f.payload
            })
            .collect();
        assert_eq!(sent, data, "case {case}");

        crate::fv::hit("065");
        // B1: a masked frame is consumed by several reads and the next follows.
        let split_then_followed = starts
            .windows(2)
            .any(|w| ends.iter().any(|&end| end > w[0] && end < w[1]));
        if split_then_followed {
            crate::fv::hit("065/B1");
        }
    }
}

/// Empty or small Pings and Pongs; returns the Ping payloads in order.
fn controls(rng: &mut Rng, wire: &mut Vec<u8>, pings: &mut Vec<Vec<u8>>) -> (bool, bool) {
    let (mut pinged, mut ponged) = (false, false);
    for _ in 0..rng.below(3) {
        let len = rng.pick(&[0, 1, 5, 125]);
        let mut payload = rng.data(len);
        if let Some(first) = payload.first_mut() {
            *first = pings.len() as u8;
        }
        if rng.chance(2) {
            wire.extend(frame(rng, true, 9, &payload));
            pings.push(payload);
            pinged = true;
        } else {
            wire.extend(frame(rng, true, 10, &payload));
            ponged = true;
        }
    }
    (pinged, ponged)
}

/// spec: websocket.md:WS-007, WS-009
#[tokio::test(start_paused = true)]
async fn fv_frames_fragment_state_survives_controls() {
    let mut rng = Rng(0x6400);
    for case in 0..iterations(600, 6000) {
        let empty_tail = rng.chance(2);
        let count = 1 + rng.below(4);
        let mut wire = Vec::new();
        let mut expected = Vec::new();
        let mut pings = Vec::new();
        let (mut pinged, mut ponged) = (false, false);
        let mut last_len = 0;
        for index in 0..count {
            let len = if empty_tail && index + 1 == count {
                0
            } else {
                small_len(&mut rng)
            };
            let payload = rng.data(len);
            expected.extend_from_slice(&payload);
            last_len = len;
            wire.extend(frame(
                &mut rng,
                false,
                if index == 0 { 2 } else { 0 },
                &payload,
            ));
            let (ping, pong) = controls(&mut rng, &mut wire, &mut pings);
            pinged |= ping;
            ponged |= pong;
        }
        let intrude = rng.chance(2);
        let m;
        let expected_end;
        if intrude {
            // A new binary message before the fragmented one ended.
            let len = small_len(&mut rng);
            let payload = rng.data(len);
            let fin = rng.chance(2);
            wire.extend(frame(&mut rng, fin, 2, &payload));
            m = expected.len() + payload.len() + rng.below(3);
            expected_end = End::Failed(ConnectionErrorKind::WsProtocolError);
        } else {
            let len = small_len(&mut rng);
            let payload = rng.data(len);
            wire.extend(frame(&mut rng, true, 0, &payload));
            let total = expected.len() + payload.len();
            // Control frames count nothing: the message fits M exactly, or
            // exceeds it by one whatever was interleaved.
            if !payload.is_empty() && rng.chance(3) {
                // The last frame does not fit and delivers nothing.
                m = total - 1;
                expected_end = End::Failed(ConnectionErrorKind::WsMessageTooLarge);
            } else {
                m = total;
                expected.extend_from_slice(&payload);
                // The next message starts from zero.
                let next = rng.data(total);
                wire.extend(frame(&mut rng, true, 2, &next));
                expected.extend_from_slice(&next);
                expected_end = End::Idle;
            }
        }
        let mut drive = Drive::new(
            &mut rng,
            Setup {
                m,
                ..Setup::default()
            },
        );
        drive.net().max_read = rng.pick(&[1, 7, 5000]);
        drive.feed(&wire);
        let mut got = Vec::new();
        let max_buf = rng.pick(&[1, 16, 4096]);
        let end = drive.drain(&mut rng, max_buf, &mut got);
        assert_eq!(end, expected_end, "case {case}");
        assert_eq!(
            got, expected,
            "case {case}: controls never reach the stream"
        );
        let pongs: Vec<Vec<u8>> = parse(&drive.output())
            .into_iter()
            .map(|f| {
                assert!(f.op == 10 && f.complete, "case {case}: {f:?}");
                f.payload
            })
            .collect();
        // Pongs may be coalesced, but answer Pings in order and end with the last.
        let mut left = pings.iter();
        for pong in &pongs {
            assert!(left.any(|ping| ping == pong), "case {case}: unknown Pong");
        }
        if expected_end == End::Idle {
            assert_eq!(pongs.last(), pings.last(), "case {case}");
        }
        crate::fv::hit("067");
        if pinged && ponged {
            crate::fv::hit("067/B1");
        }
        if intrude {
            crate::fv::hit("064");
            if last_len == 0 {
                crate::fv::hit("064/B1");
            }
        }
    }
}

/// spec: websocket.md:WS-010
#[tokio::test(start_paused = true)]
async fn fv_frames_message_limit_counts_all_fragments() {
    let mut rng = Rng(0x6600);
    for case in 0..iterations(600, 6000) {
        let m: usize = match case % 50 {
            0 => 65535,
            1 => 65536,
            _ => rng.pick(&[0, 1, 2, 125, 126, 127, 200]),
        };
        let mut wire = Vec::new();
        let mut expected = Vec::new();
        let mut failed = false;
        let mut boundary = false;
        // The first message stays within M, so a stale count would show.
        for message in 0..2 {
            let total = if message == 0 {
                rng.pick(&[m, m.saturating_sub(1), m / 2])
            } else {
                let over = m + 1 + rng.below(70);
                rng.pick(&[m, m + 1, m.saturating_sub(1), over])
            };
            let parts = 1 + rng.below(5);
            let mut cuts: Vec<usize> = (1..parts).map(|_| rng.below(total + 1)).collect();
            cuts.sort_unstable();
            cuts.push(total);
            boundary |= message == 1 && parts > 1 && (total == m || total == m + 1);
            let mut start = 0;
            for (index, &end) in cuts.iter().enumerate() {
                let payload = rng.data(end - start);
                let opcode = if index == 0 { 2 } else { 0 };
                wire.extend(frame(&mut rng, index + 1 == parts, opcode, &payload));
                if rng.chance(4) {
                    wire.extend(frame(&mut rng, true, 9, &[0x55; 3]));
                }
                failed |= end > m;
                if !failed {
                    expected.extend_from_slice(&payload);
                }
                start = end;
            }
        }
        // A declared length far past M is a size violation, not a parse error,
        // as a first frame and as a continuation whose sum would overflow.
        if !failed && case % 7 == 0 {
            let huge: u64 = rng.pick(&[1 << 40, (1 << 63) - 1]);
            let mut op = 2;
            if rng.chance(2) {
                let len = m.min(1);
                let payload = rng.data(len);
                wire.extend(frame(&mut rng, false, 2, &payload));
                expected.extend_from_slice(&payload);
                op = 0;
            }
            let mask = rng.mask();
            wire.extend(raw(0x80 | op, 127, &huge.to_be_bytes(), Some(mask), &[]));
            failed = true;
        }
        let mut drive = Drive::new(
            &mut rng,
            Setup {
                m,
                ..Setup::default()
            },
        );
        drive.net().max_read = rng.pick(&[3, 100, 100_000]);
        drive.feed(&wire);
        let mut got = Vec::new();
        let max_buf = rng.pick(&[1, 64, 70_000]);
        let end = drive.drain(&mut rng, max_buf, &mut got);
        assert_eq!(
            end,
            if failed {
                End::Failed(ConnectionErrorKind::WsMessageTooLarge)
            } else {
                End::Idle
            },
            "case {case} m={m}"
        );
        assert_eq!(got, expected, "case {case}: nothing past M");
        if failed {
            let before = drive.output().len();
            assert!(
                drive
                    .close(RelayCloseAction::StreamError(
                        ConnectionErrorKind::WsMessageTooLarge
                    ))
                    .is_pending()
            );
            let output = drive.output();
            assert_eq!(&output[output.len() - 4..], [0x88, 2, 0x03, 0xf1]);
            assert!(output.len() >= before + 4);
        }
        crate::fv::hit("066");
        if boundary {
            crate::fv::hit("066/B1");
        }
    }
}

struct Invalid {
    bytes: Vec<u8>,
    kind: ConnectionErrorKind,
}

const INVALID_KINDS: usize = 13;

/// One frame the contract rejects; its payload bytes are 0xEE where possible.
fn invalid(rng: &mut Rng, kind: usize, fragmented: bool) -> (Invalid, bool) {
    use ConnectionErrorKind::{WsProtocolError as Protocol, WsTextMessage as Text};
    let body = vec![0xee; 1 + rng.below(20)];
    let data_op = if fragmented { 0 } else { 2 };
    let mask = Some(rng.mask());
    let n = body.len() as u8;
    let mut split = false;
    let (bytes, error) = match kind {
        0 => {
            split = fragmented;
            let fin = rng.chance(2);
            (
                frame(rng, fin, 1, &body),
                if fragmented { Protocol } else { Text },
            )
        }
        1 => {
            split = true;
            let op = rng.pick(&[8, 9, 10]);
            (frame(rng, false, op, &[0xee, 0xee]), Protocol)
        }
        2 => {
            let op = rng.pick(&[8, 9, 10]);
            let len = rng.pick(&[126, 127, 200]);
            (frame(rng, true, op, &vec![0xee; len]), Protocol)
        }
        3 => {
            let op = rng.pick(&[3, 4, 5, 6, 7, 11, 12, 13, 14, 15]);
            (frame(rng, true, op, &body), Protocol)
        }
        4 => {
            let rsv = rng.pick(&[0x40, 0x20, 0x10]);
            (raw(0x80 | rsv | data_op, n, &[], mask, &body), Protocol)
        }
        5 => {
            let op = rng.pick(&[data_op, 9]);
            (raw(0x80 | op, n, &[], None, &body), Protocol)
        }
        6 => (frame(rng, true, 8, &[0xee]), Protocol),
        7 => {
            let code = rng.pick(&[0, 999, 1004, 1005, 1006, 1015, 1016, 2999, 5000, 65535]);
            (close_frame(rng, Some(code), b""), Protocol)
        }
        8 => {
            let reason = rng.pick(&[&b"\xff"[..], b"\xc3", b"ok\xed\xa0\x80"]);
            (close_frame(rng, Some(1000), reason), Protocol)
        }
        // A data frame that does not fit the message sequence.
        9 => {
            let opcode = if fragmented { 2 } else { 0 };
            (frame(rng, true, opcode, &body), Protocol)
        }
        10 => (
            raw(
                0x80 | data_op,
                126,
                &u16::from(n).to_be_bytes(),
                mask,
                &body,
            ),
            Protocol,
        ),
        11 => (
            raw(
                0x80 | data_op,
                127,
                &u64::from(n).to_be_bytes(),
                mask,
                &body,
            ),
            Protocol,
        ),
        _ => (
            raw(
                0x80 | data_op,
                127,
                &(1_u64 << 63 | 70_000).to_be_bytes(),
                mask,
                &body,
            ),
            Protocol,
        ),
    };
    (Invalid { bytes, kind: error }, split)
}

/// Data and controls the decoder accepts, optionally ending mid-message.
fn valid_prefix(rng: &mut Rng, wire: &mut Vec<u8>, expected: &mut Vec<u8>) -> bool {
    for _ in 0..rng.below(3) {
        let len = small_len(rng);
        let payload = rng.data(len);
        wire.extend(frame(rng, true, 2, &payload));
        expected.extend_from_slice(&payload);
    }
    let fragmented = rng.chance(2);
    if fragmented {
        for index in 0..1 + rng.below(3) {
            let len = small_len(rng);
            let payload = rng.data(len);
            wire.extend(frame(rng, false, if index == 0 { 2 } else { 0 }, &payload));
            expected.extend_from_slice(&payload);
        }
    }
    fragmented
}

/// spec: websocket.md:WS-008, WS-019
#[tokio::test(start_paused = true)]
async fn fv_frames_invalid_frames_deliver_nothing() {
    let mut rng = Rng(0x6800);
    for case in 0..iterations(520, 5200) {
        let mut wire = Vec::new();
        let mut expected = Vec::new();
        let fragmented = valid_prefix(&mut rng, &mut wire, &mut expected);
        let (bad, boundary) = invalid(&mut rng, case % INVALID_KINDS, fragmented);
        wire.extend(&bad.bytes);
        wire.extend(frame(&mut rng, true, 2, b"\x01\x02"));
        let mut drive = Drive::new(&mut rng, Setup::default());
        drive.net().max_read = rng.pick(&[1, 5, 5000]);
        drive.feed(&wire);
        let mut got = Vec::new();
        let max_buf = rng.pick(&[1, 4096]);
        let end = drive.drain(&mut rng, max_buf, &mut got);
        assert_eq!(end, End::Failed(bad.kind), "case {case}");
        assert_eq!(got, expected, "case {case}");
        crate::fv::hit("068");
        if boundary {
            crate::fv::hit("068/B1");
        }

        // Valid Close payloads are the negative control: they end cleanly.
        let code = rng.pick(&[
            None,
            Some(1000),
            Some(1001),
            Some(1002),
            Some(1003),
            Some(1007),
            Some(1011),
            Some(3000),
            Some(4999),
        ]);
        let mut drive = Drive::new(&mut rng, Setup::default());
        let close = close_frame(&mut rng, code, "끝".as_bytes());
        drive.feed(&close);
        assert_eq!(
            drive.drain(&mut rng, 64, &mut Vec::new()),
            End::Eof,
            "{code:?}"
        );
    }
}

/// spec: websocket.md:WS-016
#[tokio::test(start_paused = true)]
async fn fv_frames_no_payload_after_peer_close() {
    let mut rng = Rng(0x6900);
    for case in 0..iterations(400, 4000) {
        let mut wire = Vec::new();
        let mut expected = Vec::new();
        let fragmented = valid_prefix(&mut rng, &mut wire, &mut expected);
        let code = rng.pick(&[None, Some(1000), Some(4001)]);
        wire.extend(close_frame(&mut rng, code, b"bye"));
        for _ in 0..1 + rng.below(4) {
            let op = if fragmented {
                rng.pick(&[0, 9, 8])
            } else {
                rng.pick(&[2, 9, 8])
            };
            let fin = op != 0 || rng.chance(2);
            let len = 2 + rng.below(30);
            let payload = if op == 8 {
                1000_u16.to_be_bytes().to_vec()
            } else {
                rng.data(len)
            };
            wire.extend(frame(&mut rng, fin, op, &payload));
        }
        let split = rng.below(wire.len().min(1023) + 1);
        let mut drive = Drive::new(
            &mut rng,
            Setup {
                suffix: wire[..split].to_vec(),
                ..Setup::default()
            },
        );
        drive.net().max_read = rng.pick(&[1, 5, 5000]);
        drive.feed(&wire[split..]);
        let mut got = Vec::new();
        let max_buf = rng.pick(&[1, 4096]);
        assert_eq!(drive.drain(&mut rng, max_buf, &mut got), End::Eof, "{case}");
        for _ in 0..3 {
            assert_eq!(drive.drain(&mut rng, 4096, &mut got), End::Eof, "{case}");
        }
        assert_eq!(got, expected, "case {case}");
        assert!(
            drive.output().is_empty(),
            "case {case}: no Pong after Close"
        );
        crate::fv::hit("069");
        if fragmented {
            crate::fv::hit("069/B1");
        }
    }
}

const PING_EVERY: Duration = Duration::from_secs(5);

/// State the outbound schedules share: what the app wrote and which Pings the
/// peer sent. The wire must stay a sequence of whole frames made of these.
struct Outbound {
    drive: Drive,
    data: Vec<u8>,
    accepted: usize,
    pings: Vec<Vec<u8>>,
}

impl Outbound {
    fn new(rng: &mut Rng, m: usize) -> Self {
        let drive = Drive::new(
            rng,
            Setup {
                m,
                ping: PING_EVERY,
                ..Setup::default()
            },
        );
        drive.net().allowance = 0;
        Self {
            drive,
            data: rng.data(6000),
            accepted: 0,
            pings: Vec::new(),
        }
    }

    fn grant(&mut self, bytes: usize) {
        let mut net = self.drive.net();
        net.allowance = net.allowance.saturating_add(bytes);
    }

    fn write(&mut self, len: usize) -> Option<io::ErrorKind> {
        let end = self.data.len().min(self.accepted + len);
        match self.drive.write(&self.data[self.accepted..end]) {
            Poll::Ready(Ok(count)) => {
                self.accepted += count;
                None
            }
            Poll::Ready(Err(error)) => Some(error.kind()),
            Poll::Pending => None,
        }
    }

    fn peer_ping(&mut self, rng: &mut Rng) {
        // 0x40.. bytes: distinct from data and from frame starts.
        let id = self.pings.len() as u8;
        let mut payload = vec![0x40 + (id & 0x3f)];
        payload.extend((0..rng.below(20)).map(|_| 0x40 | (rng.next() as u8 & 0x3f)));
        let bytes = frame(rng, true, 9, &payload);
        self.drive.feed(&bytes);
        self.pings.push(payload);
        self.receive(rng);
    }

    fn receive(&mut self, rng: &mut Rng) -> End {
        let mut got = Vec::new();
        let end = self.drive.drain(rng, 64, &mut got);
        assert!(got.is_empty());
        end
    }

    /// Checks the whole wire against what was accepted and returns it.
    fn check(&self) -> Vec<Sent> {
        let frames = parse(&self.drive.output());
        let mut data = Vec::new();
        let mut pings = self.pings.iter();
        for (index, sent) in frames.iter().enumerate() {
            assert!(sent.complete || index + 1 == frames.len());
            match sent.op {
                2 => data.extend_from_slice(&sent.payload),
                9 => assert!(sent.payload.is_empty(), "server Ping is empty"),
                10 if sent.complete => {
                    assert!(pings.any(|ping| *ping == sent.payload), "Pong {sent:?}");
                }
                10 => {}
                8 => assert_eq!(index + 1, frames.len(), "nothing follows Close"),
                _ => unreachable!(),
            }
        }
        assert_eq!(
            data,
            self.data[..self.accepted],
            "accepted bytes on the wire"
        );
        frames
    }
}

fn any_action(rng: &mut Rng) -> RelayCloseAction {
    use ConnectionErrorKind::{IoError, WsMessageTooLarge, WsProtocolError, WsTextMessage};
    use RelayCloseAction as A;
    rng.pick(&[
        A::WriteHalf,
        A::HandshakeInvalid,
        A::HandshakeTimeout,
        A::ModeDisabled,
        A::RejectDuplicate,
        A::WaitingExpired,
        A::WaitingFull,
        A::TargetConnectFailed,
        A::TargetNotAllowed,
        A::TargetConnectionLimit,
        A::PeerEof,
        A::StreamError(WsProtocolError),
        A::StreamError(WsTextMessage),
        A::StreamError(WsMessageTooLarge),
        A::StreamError(IoError),
        A::DeadConnection,
        A::AdminTerminated,
        A::ServerShutdown,
        A::TicketRelayMismatch,
        A::SessionExpired,
        A::IpDenied,
    ])
}

/// websocket-relay-v2 §1.5 codes. `peer` is the received Close, if any.
fn close_code(action: RelayCloseAction, peer: Option<Option<u16>>) -> (u16, &'static str) {
    use ConnectionErrorKind::{
        IoError, TlsFailed, WsMessageTooLarge, WsProtocolError, WsTextMessage,
    };
    use RelayCloseAction as A;
    let echo = || (peer.flatten().unwrap_or(1000), "");
    match action {
        A::WriteHalf => (1000, ""),
        A::HandshakeInvalid => (4008, "handshake_invalid"),
        A::HandshakeTimeout => (4009, "handshake_timeout"),
        A::ModeDisabled => (1008, "mode_disabled"),
        A::RejectDuplicate => (4004, "duplicate_id"),
        A::WaitingExpired => (4001, "wait_timeout"),
        A::WaitingFull => (4010, "waiting_full"),
        A::TargetConnectFailed => (4002, "target_connect_failed"),
        A::TargetNotAllowed => (4003, "target_not_allowed"),
        A::TargetConnectionLimit => (4011, "relay_connection_limit"),
        A::PeerEof => echo(),
        A::StreamError(WsProtocolError) => (1002, ""),
        A::StreamError(WsTextMessage) => (1003, ""),
        A::StreamError(WsMessageTooLarge) => (1009, ""),
        A::StreamError(IoError) => (4007, "peer_closed"),
        A::StreamError(TlsFailed) => unreachable!("no Close on broken TLS"),
        A::DeadConnection => (4006, "dead_connection"),
        A::AdminTerminated => (4005, "admin_terminated"),
        A::ServerShutdown if peer.is_some() => echo(),
        A::ServerShutdown => (1001, "server_shutdown"),
        A::TicketRelayMismatch => (4012, "ticket_relay_mismatch"),
        A::SessionExpired => (4013, "session_expired"),
        A::IpDenied => (4014, "ip_denied"),
    }
}

fn expected_close(action: RelayCloseAction, peer: Option<Option<u16>>) -> Vec<u8> {
    let (code, reason) = close_code(action, peer);
    let mut payload = code.to_be_bytes().to_vec();
    payload.extend_from_slice(reason.as_bytes());
    payload
}

/// spec: websocket.md:WS-009, WS-016
#[tokio::test(start_paused = true)]
async fn fv_frames_partial_writes_never_interleave() {
    let mut rng = Rng(0x7000);
    for case in 0..iterations(600, 6000) {
        let m = rng.pick(&[1, 5, 126, 300, 70_000]);
        let mut out = Outbound::new(&mut rng, m);
        let mut closing = None;
        // Seen while one data frame has its header on the wire.
        let (mut ping_due, mut peer_pinged, mut close_wanted) = (false, false, false);
        let mut boundary = false;
        let scripted = case % 2 == 0;
        for step in 0..60 {
            let op = if scripted && step < 5 {
                // Header plus a little payload, then Ping, Pong and Close wait.
                [0, 1, 5, 2, 6][step]
            } else {
                rng.below(7)
            };
            let in_flight = out.drive.ws.pending_write_len() > 0;
            match op {
                0 => {
                    let bytes = if scripted && step == 0 {
                        3 + rng.below(9)
                    } else {
                        rng.pick(&[1, 2, 3, 7, 50, 1000])
                    };
                    out.grant(bytes);
                }
                // After Close was requested the app only finishes a frame.
                1 if closing.is_none() || in_flight => {
                    let len = if scripted && step == 1 {
                        200
                    } else {
                        rng.pick(&[1, 4, 30, 130, 400])
                    };
                    assert_eq!(out.write(len), None, "case {case}");
                }
                2 => {
                    out.peer_ping(&mut rng);
                    peer_pinged |= in_flight;
                }
                3 => {
                    let _ = out.drive.flush();
                }
                4 => {
                    let _ = out.drive.maintain();
                }
                5 => {
                    // Stays well inside the 300 s Pong limit.
                    time::advance(PING_EVERY).await;
                    let _ = out.drive.maintain();
                    ping_due |= in_flight && closing.is_none();
                }
                6 if closing.is_some() || scripted || rng.chance(4) => {
                    let action = *closing.get_or_insert_with(|| any_action(&mut rng));
                    let _ = out.drive.close(action);
                    close_wanted |= in_flight;
                }
                _ => {}
            }
            if out.drive.ws.pending_write_len() == 0 {
                boundary |= ping_due && peer_pinged && close_wanted;
                (ping_due, peer_pinged, close_wanted) = (false, false, false);
            }
            out.check();
        }
        out.grant(usize::MAX);
        while out.drive.ws.pending_write_len() > 0 {
            assert_eq!(out.write(1000), None, "case {case}");
        }
        let _ = out.drive.flush();
        let _ = out.drive.maintain();
        let _ = out.drive.flush();
        let action = closing.unwrap_or_else(|| any_action(&mut rng));
        let _ = out.drive.close(action);
        let frames = out.check();
        assert!(frames.iter().all(|f| f.complete), "case {case}: {frames:?}");
        assert_eq!(
            close_payload(&frames),
            [expected_close(action, None)],
            "case {case}"
        );

        // A transport failure inside a data frame: nothing, Close included,
        // may be written into the unfinished frame.
        let mut broken = Outbound::new(&mut rng, 4096);
        broken.grant(2 + rng.below(20));
        assert_eq!(broken.write(100), None);
        broken.peer_ping(&mut rng);
        assert!(broken.drive.ws.pending_write_len() > 0);
        broken.drive.net().broken = true;
        assert_eq!(broken.write(100), Some(io::ErrorKind::ConnectionReset));
        broken.drive.net().broken = false;
        broken.grant(usize::MAX);
        let wire = broken.drive.output();
        let action = any_action(&mut rng);
        assert!(matches!(broken.drive.close(action), Poll::Ready(Ok(()))));
        assert_eq!(broken.drive.output(), wire, "case {case}");
        assert!(broken.drive.net().shutdowns > 0);
        crate::fv::hit("070");
        if boundary {
            crate::fv::hit("070/B1");
        }
    }
}

/// spec: websocket.md:WS-016
#[tokio::test(start_paused = true)]
async fn fv_frames_close_is_sent_once_and_last() {
    let mut rng = Rng(0x7200);
    for case in 0..iterations(600, 6000) {
        let mut out = Outbound::new(&mut rng, 4096);
        out.grant(usize::MAX);
        if rng.chance(2) {
            assert_eq!(out.write(1 + rng.below(100)), None);
        }
        let written = out.drive.output().len();
        // How much of a Pong reaches the wire before the Close decision.
        let started = rng.pick(&[0, 0, 1, 2, usize::MAX]);
        out.drive.net().allowance = started;
        out.peer_ping(&mut rng);
        let pong_len = out.pings[0].len() + 2;
        let on_wire = (out.drive.output().len() - written).min(pong_len);
        let peer = if rng.chance(2) {
            let code = rng.pick(&[None, Some(1000), Some(1001), Some(4321)]);
            let bytes = close_frame(&mut rng, code, b"r");
            out.drive.feed(&bytes);
            assert_eq!(out.receive(&mut rng), End::Eof);
            Some(code)
        } else {
            None
        };
        // On a failed TLS transport no Close is written at all.
        let tls_failed = rng.chance(10);
        let first = if tls_failed {
            RelayCloseAction::StreamError(ConnectionErrorKind::TlsFailed)
        } else {
            any_action(&mut rng)
        };
        let mut closes = 0;
        for step in 0..20 {
            let op = if step < 2 { 0 } else { rng.below(6) };
            match op {
                0 => {
                    let action = if closes == 0 {
                        first
                    } else {
                        any_action(&mut rng)
                    };
                    let _ = out.drive.close(action);
                    closes += 1;
                }
                1 => out.grant(rng.pick(&[1, 3, 10, 500])),
                2 => {
                    assert_eq!(out.write(10), Some(io::ErrorKind::BrokenPipe), "{case}");
                }
                3 => {
                    let _ = out.drive.flush();
                }
                4 => {
                    time::advance(PING_EVERY).await;
                    let _ = out.drive.maintain();
                }
                _ => {
                    let _ = out.drive.flush();
                    if peer.is_none() {
                        out.peer_ping(&mut rng);
                    } else {
                        // Bytes after the peer's Close are never answered.
                        let bytes = frame(&mut rng, true, 9, &[0x7f; 2]);
                        out.drive.feed(&bytes);
                        assert_eq!(out.receive(&mut rng), End::Eof);
                    }
                }
            }
            out.check();
        }
        out.grant(usize::MAX);
        let _ = out.drive.close(any_action(&mut rng));
        let _ = out.drive.flush();
        let frames = out.check();
        assert!(frames.iter().all(|f| f.complete), "case {case}: {frames:?}");
        let closes_sent: Vec<Vec<u8>> = close_payload(&frames)
            .into_iter()
            .map(<[u8]>::to_vec)
            .collect();
        if tls_failed {
            assert!(closes_sent.is_empty(), "case {case}");
            assert!(out.drive.net().shutdowns > 0, "case {case}");
        } else {
            assert_eq!(
                closes_sent,
                [expected_close(first, peer)],
                "case {case} {first:?} {peer:?}"
            );
        }
        if peer.is_some() {
            let pongs = frames.iter().filter(|f| f.op == 10).count();
            assert_eq!(
                pongs,
                usize::from(on_wire > 0),
                "case {case}: no Pong starts after the peer's Close"
            );
        }
        crate::fv::hit("072");
        if peer.is_some() && on_wire == 0 && closes >= 2 {
            crate::fv::hit("072/B1");
        }
    }
}

fn normal_terminal_action(rng: &mut Rng) -> RelayCloseAction {
    loop {
        let action = any_action(rng);
        let rejected = matches!(
            action,
            RelayCloseAction::StreamError(
                ConnectionErrorKind::WsProtocolError
                    | ConnectionErrorKind::WsTextMessage
                    | ConnectionErrorKind::WsMessageTooLarge
            )
        );
        if !rejected {
            return action;
        }
    }
}

/// spec: websocket.md:WS-017
#[tokio::test(start_paused = true)]
async fn fv_frames_terminal_close_waits_for_peer() {
    let mut rng = Rng(0x7400);
    for case in 0..iterations(400, 4000) {
        let mut drive = Drive::new(&mut rng, Setup::default());
        drive.net().max_read = rng.pick(&[1, 9, 5000]);
        let action = normal_terminal_action(&mut rng);
        if matches!(
            action,
            RelayCloseAction::WriteHalf | RelayCloseAction::PeerEof
        ) {
            // Half of an exchange: the caller keeps the transport open.
            assert!(matches!(drive.close(action), Poll::Ready(Ok(()))), "{case}");
            assert_eq!(drive.net().shutdowns, 0, "case {case}");
            assert_eq!(close_payload(&parse(&drive.output())).len(), 1);
            crate::fv::hit("074");
            continue;
        }
        assert!(drive.close(action).is_pending(), "case {case}");
        let close = drive.output();
        assert_eq!(
            close_payload(&parse(&close)),
            [expected_close(action, None)]
        );
        let mut fragmented = false;
        let mut data = false;
        for _ in 0..rng.below(6) {
            let op = match (fragmented, rng.below(4)) {
                (_, 0) => 9,
                (_, 1) => 10,
                (true, _) => 0,
                (false, _) => 2,
            };
            let len = if op < 8 {
                rng.pick(&[1, 30, 1500, 40_000])
            } else {
                rng.below(9)
            };
            let fin = op > 2 || rng.chance(2);
            if op < 8 {
                data = true;
                fragmented = !fin;
            }
            let payload = rng.data(len);
            let bytes = frame(&mut rng, fin, op, &payload);
            drive.feed(&bytes);
            drive.net().max_read = if len > 100 { 5000 } else { 7 };
            // Repeated polls while the peer has answered nothing.
            for _ in 0..1000 {
                assert!(drive.close(action).is_pending(), "case {case}");
                assert_eq!(drive.net().shutdowns, 0, "case {case}");
                if drive.net().input.is_empty() {
                    break;
                }
            }
            assert!(drive.net().input.is_empty(), "case {case}: input discarded");
        }
        if rng.chance(2) {
            let bytes = close_frame(&mut rng, Some(1000), b"");
            drive.feed(&bytes);
        } else {
            drive.net().eof = true;
        }
        let mut done = false;
        for _ in 0..100 {
            match drive.close(action) {
                Poll::Ready(Ok(())) => {
                    done = true;
                    break;
                }
                Poll::Ready(Err(error)) => panic!("case {case}: {error}"),
                Poll::Pending => {}
            }
        }
        assert!(done, "case {case}");
        assert!(drive.net().shutdowns > 0, "case {case}");
        assert_eq!(
            drive.output(),
            close,
            "case {case}: only the Close was sent"
        );
        crate::fv::hit("074");
        if data {
            crate::fv::hit("074/B1");
        }
    }
}

/// spec: websocket.md:WS-019
#[tokio::test(start_paused = true)]
async fn fv_frames_rejected_input_is_never_parsed_again() {
    use ConnectionErrorKind::WsMessageTooLarge;
    let mut rng = Rng(0x7500);
    for case in 0..iterations(400, 4000) {
        // Path: rejected while relaying, or met while waiting for the Close reply.
        let waiting = case % 2 == 1;
        let m = 1000;
        let mut drive = Drive::new(
            &mut rng,
            Setup {
                m,
                ..Setup::default()
            },
        );
        drive.net().max_read = rng.pick(&[1, 5, 5000]);
        let mut valid = Vec::new();
        let mut expected = Vec::new();
        let fragmented = if waiting {
            false
        } else {
            valid_prefix(&mut rng, &mut valid, &mut expected)
        };
        let kind = rng.below(INVALID_KINDS + 1);
        let bad = if kind == INVALID_KINDS {
            let payload = rng.data(m + 1);
            Invalid {
                bytes: frame(&mut rng, true, if fragmented { 0 } else { 2 }, &payload),
                kind: WsMessageTooLarge,
            }
        } else {
            invalid(&mut rng, kind, fragmented).0
        };
        let mut tail = frame(&mut rng, true, 9, b"ping");
        tail.extend(close_frame(&mut rng, Some(1000), b""));
        tail.extend(frame(&mut rng, true, 2, b"data"));
        let action;
        if waiting {
            action = loop {
                let action = normal_terminal_action(&mut rng);
                if !matches!(
                    action,
                    RelayCloseAction::WriteHalf | RelayCloseAction::PeerEof
                ) {
                    break action;
                }
            };
            assert!(drive.close(action).is_pending());
            if rng.chance(2) {
                valid.extend(frame(&mut rng, true, 2, b"ok"));
            }
            drive.feed(&valid);
            drive.feed(&bad.bytes);
            drive.feed(&tail);
        } else {
            drive.feed(&valid);
            drive.feed(&bad.bytes);
            drive.feed(&tail);
            let mut got = Vec::new();
            assert_eq!(drive.drain(&mut rng, 4096, &mut got), End::Failed(bad.kind));
            assert_eq!(got, expected, "case {case}");
            action = RelayCloseAction::StreamError(bad.kind);
        }
        // The answering Close bytes must not complete the exchange: only EOF.
        for _ in 0..4000 {
            assert!(drive.close(action).is_pending(), "case {case} kind {kind}");
            if drive.net().input.is_empty() {
                break;
            }
        }
        assert!(drive.net().input.is_empty(), "case {case}: raw drain");
        assert!(drive.close(action).is_pending(), "case {case}");
        assert!(drive.net().shutdowns > 0, "case {case}");
        let output = drive.output();
        let frames = parse(&output);
        assert_eq!(close_payload(&frames), [expected_close(action, None)]);
        assert_eq!(frames.len(), 1, "case {case}: {frames:?}");
        drive.net().eof = true;
        assert!(matches!(drive.close(action), Poll::Ready(Ok(()))), "{case}");
        assert_eq!(drive.output(), output, "case {case}");
        crate::fv::hit("075");
        if waiting {
            crate::fv::hit("075/B1");
        }
    }
}

/// The contract model of Kw: a FIFO of one deadline per flushed Ping.
struct Kw {
    drive: Drive,
    epoch: Instant,
    ping: Duration,
    pong: Duration,
    deadlines: VecDeque<Instant>,
    pings: usize,
    last_slot: u128,
    /// A due Ping stayed unsent because the transport took no bytes.
    held: bool,
    /// A held Ping left after the following tick with others outstanding.
    delayed_ping: bool,
    overlapped: bool,
    answered_oldest: bool,
}

impl Kw {
    fn new(rng: &mut Rng, ping: Duration, pong: Duration) -> Self {
        let epoch = Instant::now();
        let drive = Drive::new(
            rng,
            Setup {
                ping,
                pong,
                ..Setup::default()
            },
        );
        Self {
            drive,
            epoch,
            ping,
            pong,
            deadlines: VecDeque::new(),
            pings: 0,
            last_slot: 0,
            held: false,
            delayed_ping: false,
            overlapped: false,
            answered_oldest: false,
        }
    }

    fn overdue(&self) -> bool {
        self.deadlines
            .front()
            .is_some_and(|deadline| Instant::now() >= *deadline)
    }

    /// Records Pings whose two bytes reached the wire in the last call.
    fn observe(&mut self) {
        let output = self.drive.output();
        assert!(output.chunks(2).all(|c| c == [0x89, 0] || c == [0x89]));
        let pings = output.len() / 2;
        let slot = (Instant::now() - self.epoch).as_nanos() / self.ping.as_nanos();
        if pings == self.pings {
            self.held |= slot > self.last_slot && self.drive.net().allowance < 2;
            return;
        }
        assert_eq!(pings, self.pings + 1, "at most one Ping per call");
        self.pings = pings;
        assert!(slot > self.last_slot, "one Ping per interval");
        self.delayed_ping |= self.held && slot > self.last_slot + 1 && !self.deadlines.is_empty();
        self.held = false;
        self.last_slot = slot;
        self.overlapped |= !self.deadlines.is_empty();
        self.deadlines.push_back(Instant::now() + self.pong);
        let limit = self.pong.as_millis().div_ceil(self.ping.as_millis()) + 1;
        assert!(self.deadlines.len() as u128 <= limit);
    }

    /// Returns whether the connection was judged dead.
    fn maintain(&mut self) -> bool {
        let overdue = self.overdue();
        let dead = match self.drive.maintain() {
            Poll::Ready(Err(error)) => {
                assert!(RelayStreamError::is_dead_connection(&error), "{error}");
                true
            }
            Poll::Ready(Ok(())) | Poll::Pending => false,
        };
        assert_eq!(
            dead,
            overdue,
            "at {:?}, deadlines {:?}",
            Instant::now() - self.epoch,
            self.deadlines
                .iter()
                .map(|d| *d - self.epoch)
                .collect::<Vec<_>>()
        );
        self.observe();
        dead
    }

    /// The peer sends `pongs` empty Pongs and possibly unrelated frames.
    fn peer(&mut self, rng: &mut Rng, pongs: usize) -> bool {
        for _ in 0..rng.below(2) {
            // A Pong with a payload and data answer no Ping.
            let op = rng.pick(&[10, 2]);
            let bytes = frame(rng, true, op, b"x");
            self.drive.feed(&bytes);
        }
        for _ in 0..pongs {
            let bytes = frame(rng, true, 10, b"");
            self.drive.feed(&bytes);
        }
        let overdue = self.overdue();
        let mut got = Vec::new();
        let end = self.drive.drain(rng, 64, &mut got);
        assert_eq!(
            end == End::Failed(ConnectionErrorKind::IoError),
            overdue,
            "a Pong read at the deadline does not revive"
        );
        self.observe();
        if !overdue {
            assert_eq!(end, End::Idle);
            for _ in 0..pongs {
                if self.deadlines.len() >= 2 {
                    self.answered_oldest = true;
                }
                self.deadlines.pop_front();
            }
        }
        overdue
    }
}

fn millis(value: u64) -> Duration {
    Duration::from_millis(value)
}

/// spec: websocket.md:WS-026
#[tokio::test(start_paused = true)]
async fn fv_frames_keepalive_follows_the_oldest_unanswered_ping() {
    let mut rng = Rng(0x7600);
    for case in 0..iterations(300, 3000) {
        let ping = millis(rng.pick(&[5_000, 7_000, 10_000]));
        let pong = millis(rng.pick(&[5_000, 12_000, 23_000, 61_000, 300_000]));
        let mut kw = Kw::new(&mut rng, ping, pong);
        // Peers that answer some Pings reach the late states.
        let answer_rate = rng.pick(&[0, 1, 2, 4]);
        let mut dead = false;
        let mut pong_at_deadline = false;
        for _ in 0..80 {
            let to_deadline = kw
                .deadlines
                .front()
                .map_or(ping, |d| d.saturating_duration_since(Instant::now()));
            let step = match rng.below(9) {
                0 => millis(1),
                1 => millis(500),
                2 => ping.saturating_sub(millis(1)),
                3 | 4 => ping,
                5 => ping + millis(1),
                6 => to_deadline.saturating_sub(millis(1)),
                7 if rng.chance(3) => to_deadline,
                _ => ping / 2,
            };
            time::advance(step).await;
            kw.drive.net().allowance = rng.pick(&[0, 1, usize::MAX, usize::MAX, usize::MAX]);
            let pongs = if answer_rate > 0 && rng.chance(answer_rate) {
                1 + rng.below(2)
            } else {
                0
            };
            if pongs > 0 && kw.overdue() {
                pong_at_deadline = true;
                dead = kw.peer(&mut rng, pongs);
            } else {
                dead = kw.maintain() || (pongs > 0 && kw.peer(&mut rng, pongs));
            }
            if dead {
                break;
            }
        }
        if !dead {
            kw.drive.net().allowance = usize::MAX;
            // Finish a half-written Ping, then make sure one is outstanding.
            dead = kw.maintain();
            while !dead && kw.deadlines.is_empty() {
                time::advance(ping).await;
                dead = kw.maintain();
            }
        }
        if !dead {
            let oldest = kw.deadlines[0];
            time::advance(
                oldest
                    .saturating_duration_since(Instant::now())
                    .saturating_sub(millis(1)),
            )
            .await;
            assert!(!kw.maintain(), "case {case}: not before the deadline");
            let woken = kw.drive.wakes.0.load(Ordering::SeqCst);
            time::advance(millis(1)).await;
            assert!(
                kw.drive.wakes.0.load(Ordering::SeqCst) > woken,
                "case {case}: the deadline wakes the owner"
            );
            assert!(kw.maintain(), "case {case}");
        }
        // Dead stays dead, and closing sends no frame.
        let wire = kw.drive.output();
        for _ in 0..2 {
            assert!(matches!(kw.drive.maintain(), Poll::Ready(Err(_))));
            assert!(matches!(
                kw.drive.close(RelayCloseAction::DeadConnection),
                Poll::Ready(Ok(()))
            ));
        }
        assert_eq!(kw.drive.output(), wire, "case {case}: code-less");
        assert!(kw.drive.net().shutdowns > 0);
        crate::fv::hit("077 078");
        if kw.overlapped {
            crate::fv::hit("076");
        }
        if kw.delayed_ping {
            crate::fv::hit("076/B1");
        }
        if kw.answered_oldest {
            crate::fv::hit("077/B1");
        }
        if pong_at_deadline {
            crate::fv::hit("078/B1");
        }
    }
}

/// spec: websocket.md:WS-026
#[tokio::test(start_paused = true)]
async fn fv_frames_keepalive_expires_while_a_full_buffer_hides_the_pong() {
    let mut rng = Rng(0x7800);
    for case in 0..iterations(40, 400) {
        let ping = millis(rng.pick(&[5_000, 10_000]));
        let pong = millis(rng.pick(&[5_000, 30_000]));
        let budget = rng.pick(&[B, 20_000, 65_536]);
        let mut drive = Drive::new(
            &mut rng,
            Setup {
                budget,
                ping,
                pong,
                ..Setup::default()
            },
        );
        time::advance(ping).await;
        assert!(drive.maintain().is_pending());
        assert_eq!(drive.output(), [0x89, 0]);
        let deadline = Instant::now() + pong;
        let len = budget + 1 + rng.below(budget);
        let payload = rng.data(len);
        let data = frame(&mut rng, true, 2, &payload);
        let hidden = frame(&mut rng, true, 10, b"");
        drive.feed(&data);
        drive.feed(&hidden);
        // The owner reads until its B-sized buffer is full, then only
        // maintains the connection.
        let mut held = 0;
        while held < budget {
            match drive.read(1 + rng.below(budget - held)) {
                Poll::Ready(Ok(bytes)) if !bytes.is_empty() => held += bytes.len(),
                other => panic!("case {case}: {other:?}"),
            }
        }
        time::advance(pong - millis(1)).await;
        assert!(drive.maintain().is_pending(), "case {case}");
        time::advance(deadline - Instant::now()).await;
        match drive.maintain() {
            Poll::Ready(Err(error)) => assert!(RelayStreamError::is_dead_connection(&error)),
            other => panic!("case {case}: {other:?}"),
        }
        assert!(drive.ws.holding_rx_bytes() <= budget);
        assert!(!drive.net().input.is_empty(), "the Pong stayed unread");
        crate::fv::hit("078 078/B1");
    }
}
