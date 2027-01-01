// attach: crates/adapters/src/ops_log.rs
//! Generated logs, filters, cursors and evictions against the real recent-log
//! query (FV-125..127), with an oracle written from management-api-v1 1.15.

use super::*;
use std::net::{IpAddr, Ipv4Addr};
use std::sync::atomic::AtomicUsize;
use std::time::{Duration, UNIX_EPOCH};
use vnc_relay_domain::conn_id::ConnId;
use vnc_relay_domain::entry_point::EntryPoint;
use vnc_relay_domain::session::{Id, Transport};

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
}

struct Session {
    id: Id,
    viewer: ConnId,
    server: Option<ConnId>,
    started: bool,
}

fn peer(rng: &mut Rng) -> PeerIp {
    PeerIp::new(IpAddr::V4(Ipv4Addr::new(192, 0, 2, rng.below(250) as u8)))
}

fn session_started(session: &Session, rng: &mut Rng) -> Event {
    let server = session.server;
    Event::SessionStarted {
        session_id: session.id.clone(),
        mode: if server.is_some() {
            Mode::Mode2
        } else {
            Mode::Mode1
        },
        viewer_transport: Transport::Tcp,
        server_transport: server.map(|_| Transport::Ws),
        viewer_conn_id: session.viewer,
        viewer_peer_ip: peer(rng),
        viewer_forwarded_ip: None,
        server_conn_id: server,
        server_peer_ip: server.map(|_| peer(rng)),
        server_forwarded_ip: None,
        relay_id_ref: None,
        waited_ms: server.map(|_| rng.next() % 100_000),
        target_ip: None,
        target_port: server.is_none().then_some(5900),
        target_host: server.is_none().then(|| "Desk.Example".to_owned()),
    }
}

/// One event of the kinds the session filter has to relate or ignore.
fn event(sessions: &mut [Session], rng: &mut Rng) -> Event {
    let pick = rng.below(sessions.len());
    let kind = rng.below(7);
    let session = &mut sessions[pick];
    // A connection of this session, or one that belongs to none.
    let conn = match rng.below(3) {
        0 => session.viewer,
        1 => session.server.unwrap_or(session.viewer),
        _ => ConnId::next(),
    };
    match kind {
        0 if !session.started => {
            session.started = true;
            session_started(session, rng)
        }
        0 | 1 => Event::ConnectionAccepted {
            conn_id: conn,
            listener: ListenerKind::ALL[rng.below(4)],
            peer_ip: peer(rng),
        },
        2 => Event::HandshakeRejected {
            conn_id: conn,
            entry_point: EntryPoint::ALL[rng.below(6)],
            peer_ip: peer(rng),
            forwarded_ip: None,
            reason: RejectReason::HandshakeInvalid,
            mode: None,
        },
        3 => Event::SessionClosed {
            session_id: session.id.clone(),
            mode: Mode::Mode2,
            viewer_transport: Transport::Wss,
            started_at: UNIX_EPOCH,
            duration_ms: rng.next() % 10_000,
            bytes_viewer_to_target: rng.next() % 1000,
            bytes_target_to_viewer: rng.next(),
            close_cause: CloseCause::PeerEof,
            side: None,
            error_kind: None,
            relay_id_ref: None,
            admin_account: None,
        },
        4 => Event::ReloadRestartRequired {
            config_keys: vec![
                ["Log.Output", "status.LISTEN", "화면 설정", ""][rng.below(4)].to_owned(),
            ],
        },
        5 => Event::ShutdownForced {
            remaining_sessions: rng.below(1000),
        },
        _ => Event::ServerStarting,
    }
}

fn scalars(value: &Value, into: &mut Vec<String>) {
    match value {
        Value::String(text) => into.push(text.clone()),
        Value::Array(items) => items.iter().for_each(|item| scalars(item, into)),
        Value::Object(map) => map.values().for_each(|item| scalars(item, into)),
        other => into.push(other.to_string()),
    }
}

fn is_text(value: &Value, key: &str, expected: &str) -> bool {
    value.get(key).and_then(Value::as_str) == Some(expected)
}

/// What the contract says the response holds, from the retained lines alone.
fn expected(retained: &[(u64, Value)], filter: &LogsFilter) -> (Vec<u64>, bool) {
    let mut related = Vec::new();
    if let Some(sid) = &filter.session_id {
        for (_, value) in retained {
            if is_text(value, "event", "session_started") && is_text(value, "session_id", sid) {
                for key in ["viewer_conn_id", "server_conn_id"] {
                    related.extend(value.get(key).and_then(Value::as_str));
                }
            }
        }
    }
    let named = |set: &Option<BTreeSet<String>>, value: &Value, key: &str| {
        set.as_ref()
            .is_none_or(|set| set.iter().any(|name| is_text(value, key, name)))
    };
    let matching: Vec<u64> = retained
        .iter()
        .filter(|(seq, value)| {
            filter.after.is_none_or(|after| *seq > after)
                && filter.before.is_none_or(|before| *seq < before)
                && named(&filter.levels, value, "level")
                && named(&filter.events, value, "event")
                && filter.session_id.as_ref().is_none_or(|sid| {
                    is_text(value, "session_id", sid)
                        || related.iter().any(|conn| is_text(value, "conn_id", conn))
                })
                && filter.q.as_ref().is_none_or(|q| {
                    let mut texts = Vec::new();
                    scalars(value, &mut texts);
                    let q = q.to_ascii_lowercase();
                    texts
                        .iter()
                        .any(|text| text.to_ascii_lowercase().contains(&q))
                })
        })
        .map(|(seq, _)| *seq)
        .collect();
    let more = matching.len() > filter.limit;
    let count = matching.len().min(filter.limit);
    let page = if filter.after.is_some() {
        matching[..count].to_vec()
    } else {
        matching[matching.len() - count..].to_vec()
    };
    (page, more)
}

struct Log {
    sink: JsonLinesEventSink,
    buffer: Arc<RecentLogs>,
    path: PathBuf,
    /// Every line recorded so far, by the sequence number it must have.
    lines: Vec<(u64, Value)>,
    read: usize,
}

impl Log {
    fn new(capacity: usize) -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let path = std::env::temp_dir().join(format!(
            "vnc-relay-fv-logging-query-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = std::fs::remove_file(&path);
        let buffer = Arc::new(RecentLogs::new(capacity));
        let sink = JsonLinesEventSink::open(&LogOutput::File(path.clone()), |_| {}, |_| {})
            .unwrap()
            .with_recent_logs(buffer.clone());
        Self {
            sink,
            buffer,
            path,
            lines: Vec::new(),
            read: 0,
        }
    }

    fn record(&mut self, event: &Event) {
        self.sink.record(event);
    }

    fn retained(&mut self) -> Vec<(u64, Value)> {
        let text = std::fs::read_to_string(&self.path).unwrap();
        for line in text[self.read..].lines() {
            let seq = self.lines.len() as u64 + 1;
            self.lines.push((seq, serde_json::from_str(line).unwrap()));
        }
        self.read = text.len();
        let capacity = self.buffer.max_entries();
        self.lines[self.lines.len().saturating_sub(capacity)..].to_vec()
    }

    /// Queries and compares everything in the response with the oracle.
    fn check(&mut self, filter: &LogsFilter, context: &str) -> Vec<u64> {
        let retained = self.retained();
        let (seqs, more) = expected(&retained, filter);
        let at = UNIX_EPOCH + Duration::from_millis(1234);
        let response = self.buffer.query(filter, || at);
        let context = format!("{context} {filter:?}");
        let got: Vec<u64> = response.items.iter().map(|item| item.seq).collect();
        assert_eq!(got, seqs, "{context}");
        assert_eq!(response.has_more, more, "{context}");
        assert_eq!(
            response.oldest_seq,
            retained.first().map(|line| line.0),
            "{context}"
        );
        assert_eq!(
            response.latest_seq,
            retained.last().map(|line| line.0),
            "{context}"
        );
        assert_eq!(response.max_entries, self.buffer.max_entries());
        assert_eq!(response.as_of, "1970-01-01T00:00:01.234Z");
        let body: Value = serde_json::from_str(&response.to_json_string()).unwrap();
        let items: Vec<Value> = seqs
            .iter()
            .map(|seq| json!({ "seq": seq, "entry": self.lines[*seq as usize - 1].1 }))
            .collect();
        assert_eq!(
            body,
            json!({
                "as_of": response.as_of,
                "max_entries": response.max_entries,
                "oldest_seq": retained.first().map(|line| line.0),
                "latest_seq": retained.last().map(|line| line.0),
                "has_more": more,
                "items": items,
            }),
            "{context}"
        );
        got
    }
}

impl Drop for Log {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

fn set(rng: &mut Rng, names: &[&str]) -> Option<BTreeSet<String>> {
    (rng.below(3) == 0).then(|| {
        (0..1 + rng.below(3))
            .map(|_| names[rng.below(names.len())].to_owned())
            .collect()
    })
}

fn needle(rng: &mut Rng, retained: &[(u64, Value)]) -> String {
    let fixed = [
        "C-",
        "INFO",
        "conn_id",
        "level",
        "desk.EXAMPLE",
        "화면",
        "ses_",
        "no such text",
        "1",
        "00",
    ];
    if retained.is_empty() || rng.below(2) == 0 {
        return fixed[rng.below(fixed.len())].to_owned();
    }
    let mut texts = Vec::new();
    scalars(&retained[rng.below(retained.len())].1, &mut texts);
    let text: Vec<char> = texts[rng.below(texts.len())].chars().collect();
    if text.is_empty() {
        return "info".to_owned();
    }
    let start = rng.below(text.len());
    let end = start + 1 + rng.below(text.len() - start);
    text[start..end]
        .iter()
        .map(|c| {
            if rng.below(2) == 0 {
                c.to_ascii_uppercase()
            } else {
                *c
            }
        })
        .collect()
}

fn filter(rng: &mut Rng, sessions: &[Session], retained: &[(u64, Value)]) -> LogsFilter {
    let cursor = |rng: &mut Rng| match rng.below(5) {
        0 => 0,
        1 => u64::MAX,
        2 => retained.first().map_or(1, |line| line.0),
        3 => retained.last().map_or(1, |line| line.0),
        _ => {
            retained
                .get(rng.below(retained.len().max(1)))
                .map_or(2, |line| line.0)
                + rng.below(3) as u64
        }
    };
    let (before, after) = match rng.below(3) {
        0 => (Some(cursor(rng)), None),
        1 => (None, Some(cursor(rng))),
        _ => (None, None),
    };
    LogsFilter {
        levels: set(rng, &["info", "warn", "error"]),
        events: set(
            rng,
            &[
                "session_started",
                "session_closed",
                "connection_accepted",
                "connection_rejected",
                "shutdown_forced",
                "no_such_event",
            ],
        ),
        q: (rng.below(3) == 0).then(|| needle(rng, retained)),
        session_id: (rng.below(3) == 0)
            .then(|| sessions[rng.below(sessions.len())].id.as_str().to_owned()),
        before,
        after,
        limit: [1, 2, 3, 5, 200, 1000][rng.below(6)],
    }
}

fn sessions(rng: &mut Rng) -> Vec<Session> {
    (0..3)
        .map(|index| {
            let mut block = [0; 16];
            block[..8].copy_from_slice(&rng.next().to_be_bytes());
            block[15] = index;
            Session {
                id: Id::from_block(block),
                viewer: ConnId::next(),
                server: (index != 2).then(ConnId::next),
                started: false,
            }
        })
        .collect()
}

/// FV-125, FV-126, FV-127 over generated logs, filters, cursors and capacities.
#[test]
fn fv_logging_query_matches_the_contract() {
    let count = if crate::fv::extended() { 1500 } else { 60 };
    for seed in 0..count {
        let mut rng = Rng(seed + 125);
        let capacity = [0, 1, 3, 8, 20, 64][rng.below(6)];
        let mut log = Log::new(capacity);
        let mut pool = sessions(&mut rng);
        for round in 0..6 {
            for _ in 0..rng.below(8) {
                let event = event(&mut pool, &mut rng);
                log.record(&event);
            }
            for _ in 0..8 {
                let retained = log.retained();
                let filter = filter(&mut rng, &pool, &retained);
                log.check(&filter, &format!("seed {seed} round {round}"));
                crate::fv::hit("125 126 127");
                if capacity == 0 {
                    crate::fv::hit("127/B1");
                }
            }
        }
    }
}

/// FV-125/B1: the same session filter before and after its start event leaves.
#[test]
fn fv_logging_session_links_end_with_the_start_event() {
    let mut rng = Rng(0x125);
    for case in 0..if crate::fv::extended() { 300 } else { 30 } {
        let capacity = 4 + rng.below(8);
        let mut log = Log::new(capacity);
        let mut pool = sessions(&mut rng);
        let pick = rng.below(2);
        pool[pick].started = true;
        let session = &pool[pick];
        let (viewer, server) = (session.viewer, session.server.unwrap());
        let accepted = |conn_id| Event::ConnectionAccepted {
            conn_id,
            listener: ListenerKind::TcpViewer,
            peer_ip: PeerIp::new(IpAddr::V4(Ipv4Addr::LOCALHOST)),
        };
        let filter = LogsFilter {
            session_id: Some(session.id.as_str().to_owned()),
            limit: 1000,
            ..LogsFilter::default()
        };
        log.record(&session_started(session, &mut rng));
        log.record(&accepted(viewer));
        log.record(&accepted(server));
        log.record(&accepted(ConnId::next()));
        assert_eq!(log.check(&filter, &format!("case {case}")), [1, 2, 3]);
        for _ in 0..capacity - 3 {
            log.record(&Event::ServerStarting);
        }
        // The start event is gone; its connections are still retained or repeated.
        log.record(&accepted(viewer));
        assert!(
            log.check(&filter, &format!("case {case} evicted"))
                .is_empty()
        );
        crate::fv::hit("125 125/B1");
    }
}

/// FV-126/B1: paging backwards and forwards while entries are evicted; the entry
/// at the cursor is never repeated.
#[test]
fn fv_logging_cursor_pages_survive_eviction() {
    let mut rng = Rng(0x126);
    for case in 0..if crate::fv::extended() { 300 } else { 30 } {
        let capacity = 6 + rng.below(20);
        let limit = 1 + rng.below(4);
        let mut log = Log::new(capacity);
        for _ in 0..capacity {
            log.record(&Event::ServerStarting);
        }
        let mut filter = LogsFilter {
            limit,
            ..LogsFilter::default()
        };
        let mut page = log.check(&filter, &format!("case {case} first"));
        let backwards = case % 2 == 0;
        if !backwards {
            filter.after = Some(0);
            page = log.check(&filter, &format!("case {case} oldest"));
        }
        while let Some(edge) = if backwards {
            page.first().copied()
        } else {
            page.last()
                .copied()
                .filter(|seq| *seq < 3 * capacity as u64)
        } {
            let evicted = 1 + rng.below(3);
            for _ in 0..evicted {
                log.record(&Event::ServerStarting);
            }
            if backwards {
                filter.before = Some(edge);
            } else {
                filter.after = Some(edge);
            }
            page = log.check(&filter, &format!("case {case}"));
            assert!(!page.contains(&edge), "case {case}: cursor repeated");
            crate::fv::hit("126 126/B1");
        }
    }
}

/// FV-127/B1: bounds stay when only the filter is empty, and are null when the
/// list is, including a limit of 0.
#[test]
fn fv_logging_bounds_follow_the_whole_list() {
    let mut rng = Rng(0x127);
    for case in 0..if crate::fv::extended() { 300 } else { 30 } {
        let capacity = if case % 3 == 0 { 0 } else { 1 + rng.below(10) };
        let mut log = Log::new(capacity);
        let nothing = LogsFilter {
            q: Some("no such text".to_owned()),
            limit: 1 + rng.below(1000),
            ..LogsFilter::default()
        };
        assert!(
            log.check(&nothing, &format!("case {case} unused"))
                .is_empty()
        );
        for _ in 0..1 + rng.below(30) {
            log.record(&Event::ServerStarting);
        }
        assert!(log.check(&nothing, &format!("case {case}")).is_empty());
        let outside = LogsFilter {
            after: Some(u64::MAX),
            limit: 1,
            ..LogsFilter::default()
        };
        assert!(log.check(&outside, &format!("case {case}")).is_empty());
        let response = log.buffer.query(&nothing, || UNIX_EPOCH);
        assert_eq!(response.oldest_seq.is_none(), capacity == 0, "case {case}");
        assert_eq!(response.latest_seq.is_none(), capacity == 0, "case {case}");
        crate::fv::hit("127 127/B1");
    }
}
