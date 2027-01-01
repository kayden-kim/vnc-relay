// attach: crates/adapters/src/ops_log.rs
//! Generated write, reopen and shutdown faults against the real log sink
//! (FV-114..116, 118..120, 122..124, 367, 379).

use super::*;
use std::collections::BTreeMap;
use std::io::Read;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::atomic::AtomicUsize;
use std::sync::mpsc::channel;
use std::thread;
use std::time::{Duration, UNIX_EPOCH};
use vnc_relay_application::events::Phase;
use vnc_relay_domain::allow_list::IpItem;
use vnc_relay_domain::conn_id::ConnId;
use vnc_relay_domain::entry_point::EntryPoint;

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

fn cases(quick: usize, extended: usize) -> usize {
    if crate::fv::extended() {
        extended
    } else {
        quick
    }
}

struct Scratch(PathBuf);

impl Scratch {
    fn new(tag: &str) -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let path = std::env::temp_dir().join(format!(
            "vnc-relay-fv-logging-{}-{}-{tag}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn marker(name: &str) -> Event {
    Event::ReloadRestartRequired {
        config_keys: vec![name.to_owned()],
    }
}

/// An event whose formatting takes long enough for another thread to overtake it.
fn slow_event(name: &str) -> Event {
    let mut config_keys = vec![name.to_owned()];
    config_keys.resize(200_000, "k".to_owned());
    Event::ReloadRestartRequired { config_keys }
}

fn label(line: &str) -> String {
    match serde_json::from_str::<Value>(line) {
        Ok(value) if value["event"] == "reload_restart_required" => {
            value["config_keys"][0].as_str().unwrap().to_owned()
        }
        Ok(value) => value["event"].as_str().unwrap_or(line).to_owned(),
        Err(_) => format!("fragment:{line}"),
    }
}

fn read(path: &Path) -> String {
    std::fs::read_to_string(path).unwrap()
}

fn labels(path: &Path) -> Vec<String> {
    read(path).lines().map(label).collect()
}

fn file_sink(path: &Path) -> (JsonLinesEventSink, Arc<AtomicUsize>, Arc<AtomicUsize>) {
    let writes = Arc::new(AtomicUsize::new(0));
    let reopens = Arc::new(AtomicUsize::new(0));
    let (write_copy, reopen_copy) = (writes.clone(), reopens.clone());
    let sink = JsonLinesEventSink::open(
        &LogOutput::File(path.to_path_buf()),
        move |_| {
            write_copy.fetch_add(1, Ordering::SeqCst);
        },
        move |_| {
            reopen_copy.fetch_add(1, Ordering::SeqCst);
        },
    )
    .unwrap();
    (sink, writes, reopens)
}

fn swap_handle(sink: &JsonLinesEventSink, file: File) {
    let mut output = sink.output.lock().unwrap();
    let Target::File { handle, .. } = &mut output.target else {
        panic!("file sink expected");
    };
    *handle = file;
}

/// A handle every write fails on: the file is opened for reading only.
fn read_only_handle(dir: &Path) -> File {
    let path = dir.join("read-only");
    std::fs::write(&path, b"").unwrap();
    File::open(path).unwrap()
}

/// Accepts `room` bytes and then fails, like a device that fills up.
struct Room<'a> {
    out: &'a mut File,
    room: usize,
}

impl Write for Room<'_> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if self.room == 0 {
            return Err(io::Error::other("device full"));
        }
        let taken = buf.len().min(self.room);
        let written = self.out.write(&buf[..taken])?;
        self.room -= written;
        Ok(written)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.out.flush()
    }
}

/// Leaves exactly `room` bytes of `line` in the sink's file through the real writer.
fn leave_fragment(sink: &JsonLinesEventSink, line: &str, room: usize) {
    let mut output = sink.output.lock().unwrap();
    let Output { target, torn, .. } = &mut *output;
    let Target::File { handle, .. } = target else {
        panic!("file sink expected");
    };
    let mut device = Room { out: handle, room };
    write_record(&mut device, line.as_bytes(), torn).unwrap_err();
}

/// Partial, interrupted, zero-length and failed writes chosen by the seed.
struct Faulty {
    out: Vec<u8>,
    rng: Rng,
}

impl Write for Faulty {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        match self.rng.below(12) {
            0 => Err(io::Error::from(ErrorKind::Interrupted)),
            1 => Ok(0),
            2 => Err(io::Error::other("injected")),
            pick => {
                let taken = if pick < 8 {
                    buf.len()
                } else {
                    1 + self.rng.below(buf.len())
                };
                self.out.extend_from_slice(&buf[..taken]);
                Ok(taken)
            }
        }
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// FV-114: whatever the device does, no line holds bytes of two records, no
/// line is blank, and every record reported as written stands on its own line.
#[test]
fn fv_logging_write_faults_never_merge_records() {
    for seed in 0..cases(600, 20_000) as u64 {
        let mut pick = Rng(seed);
        let mut writer = Faulty {
            out: Vec::new(),
            rng: Rng(seed ^ 0xa5a5),
        };
        let mut torn = false;
        let mut records = Vec::new();
        let mut partial_failure = false;
        let mut recovered = false;
        for index in 0..2 + pick.below(10) {
            let line = format!("#{index}:{};\n", "x".repeat(pick.below(12)));
            let before = writer.out.len();
            let was_torn = torn;
            let result = write_record(&mut writer, line.as_bytes(), &mut torn);
            let body = (writer.out.len() - before).saturating_sub(usize::from(was_torn));
            match &result {
                Ok(()) => recovered |= partial_failure,
                Err(_) => partial_failure |= body > 0,
            }
            records.push((line, result.is_ok()));
        }
        let text = String::from_utf8(writer.out).unwrap();
        let mut segments: Vec<&str> = text.split('\n').collect();
        if segments.last() == Some(&"") {
            segments.pop();
        }
        let mut from = 0;
        for (line, written) in &records {
            if !written {
                continue;
            }
            let line = line.trim_end_matches('\n');
            let found = segments[from..].iter().position(|segment| *segment == line);
            let at = found.unwrap_or_else(|| panic!("seed {seed}: lost {line} in {text:?}"));
            from += at + 1;
        }
        for segment in &segments {
            assert!(!segment.is_empty(), "seed {seed}: blank line in {text:?}");
            assert_eq!(
                segment.matches('#').count(),
                1,
                "seed {seed}: merged line {segment:?}"
            );
            assert!(
                records.iter().any(|(line, _)| line.starts_with(segment)),
                "seed {seed}: unknown line {segment:?}"
            );
        }
        crate::fv::hit("114");
        if recovered {
            crate::fv::hit("114/B1");
        }
    }
}

/// FV-114/B1 and FV-120: a fragment left by the real writer, followed by the
/// sink's own record and reopen paths, for every kind of rotation target.
#[test]
fn fv_logging_fragment_then_record_and_rotation() {
    let mut rng = Rng(0x120);
    for case in 0..cases(48, 600) {
        let dir = Scratch::new("fragment");
        let path = dir.0.join("relay.log");
        let old = dir.0.join("old.log");
        let (sink, ..) = file_sink(&path);
        let earlier = rng.below(3);
        for index in 0..earlier {
            sink.record(&marker(&format!("earlier{index}")));
        }
        let before = read(&path);
        let torn_line = format_line(&marker("torn"), UNIX_EPOCH);
        let room = 1 + rng.below(torn_line.len() - 1);
        leave_fragment(&sink, &torn_line, room);
        let fragment = &torn_line[..room];
        // 0: same file, 1: missing, 2: empty, 3: already holds a line.
        let rotation = case % 4;
        let foreign = "{\"event\":\"foreign\"}\n";
        if rotation != 0 {
            std::fs::rename(&path, &old).unwrap();
        }
        if rotation == 2 {
            std::fs::write(&path, "").unwrap();
        }
        if rotation == 3 {
            std::fs::write(&path, foreign).unwrap();
        }
        if rotation != 0 || rng.below(2) == 0 {
            sink.reopen();
        }
        sink.record(&marker("next"));
        let now = read(&path);
        let context = format!("case {case} room {room}: {now:?}");
        assert!(!now.contains("\n\n") && !now.starts_with('\n'), "{context}");
        match rotation {
            0 => {
                let rest = now.strip_prefix(&before).unwrap();
                let rest = rest.strip_prefix(fragment).expect(&context);
                // A fragment that lacks only the newline is completed by it.
                let line = rest.strip_prefix('\n').expect(&context);
                assert_eq!(label(line.trim_end()), "next", "{context}");
                assert_eq!(line.matches('\n').count(), 1, "{context}");
                crate::fv::hit("114 114/B1");
            }
            1 | 2 => {
                assert_eq!(labels(&path), ["next"], "{context}");
                assert!(now.ends_with('\n'), "{context}");
                assert_eq!(read(&old), format!("{before}{fragment}"), "{context}");
                crate::fv::hit("120 120/B1");
            }
            _ => {
                assert_eq!(labels(&path), ["foreign", "next"], "{context}");
                assert_eq!(read(&old), format!("{before}{fragment}\n"), "{context}");
                crate::fv::hit("114 114/B1 120");
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum At {
    File(usize),
    Missing,
    Blocked,
}

/// FV-118, FV-119: rename, block, recover and reopen in generated order,
/// compared with which physical file each line must reach.
#[test]
fn fv_logging_reopen_failure_streaks_keep_the_old_file() {
    for seed in 0..cases(80, 1500) as u64 {
        let mut rng = Rng(seed.wrapping_mul(31) + 118);
        let dir = Scratch::new("reopen");
        let path = dir.0.join("relay.log");
        let (sink, writes, notices) = file_sink(&path);
        let mut files: Vec<(PathBuf, Vec<String>)> = vec![(path.clone(), Vec::new())];
        let mut state = At::File(0);
        let mut handle = 0;
        let mut failures_in_streak = 0;
        let mut streaks = 0;
        let mut long_streak_recovered = false;
        let mut failed_again = false;
        let mut kept_while_blocked = false;
        // Half the cases start with: fail, fail, recover, fail again.
        let script: &[usize] = if seed % 2 == 0 {
            &[0, 1, 2, 4, 4, 0, 3, 4, 0, 1, 2, 4, 0]
        } else {
            &[]
        };
        let steps = script.len() + 5 + rng.below(30);
        for step in 0..steps {
            let op = script
                .get(step)
                .copied()
                .unwrap_or_else(|| rng.below(8).min(6));
            match op {
                0 => {
                    let name = format!("m{step}");
                    sink.record(&marker(&name));
                    files[handle].1.push(name);
                    kept_while_blocked |= failures_in_streak > 0 && state == At::Blocked;
                }
                1 => {
                    if let At::File(id) = state {
                        let moved = dir.0.join(format!("moved{step}"));
                        std::fs::rename(&path, &moved).unwrap();
                        files[id].0 = moved;
                        state = At::Missing;
                    }
                }
                2 => {
                    if state == At::Missing {
                        std::fs::create_dir(&path).unwrap();
                        state = At::Blocked;
                    }
                }
                3 => {
                    if state == At::Blocked {
                        std::fs::remove_dir(&path).unwrap();
                        state = At::Missing;
                    }
                }
                4 | 5 => {
                    sink.reopen();
                    match state {
                        At::Blocked => {
                            if failures_in_streak == 0 {
                                streaks += 1;
                                files[handle].1.push("log_reopen_failed".to_owned());
                                failed_again |= long_streak_recovered;
                            }
                            failures_in_streak += 1;
                        }
                        At::File(id) => {
                            handle = id;
                            long_streak_recovered |= failures_in_streak > 1;
                            failures_in_streak = 0;
                        }
                        At::Missing => {
                            handle = files.len();
                            files.push((path.clone(), Vec::new()));
                            state = At::File(handle);
                            long_streak_recovered |= failures_in_streak > 1;
                            failures_in_streak = 0;
                        }
                    }
                }
                _ => {
                    if state == At::Missing {
                        std::fs::write(&path, "{\"event\":\"foreign\"}\n").unwrap();
                        state = At::File(files.len());
                        files.push((path.clone(), vec!["foreign".to_owned()]));
                    }
                }
            }
            assert_eq!(
                notices.load(Ordering::SeqCst),
                streaks,
                "seed {seed} step {step}"
            );
        }
        assert_eq!(writes.load(Ordering::SeqCst), 0, "seed {seed}");
        for (id, (file, expected)) in files.iter().enumerate() {
            assert_eq!(&labels(file), expected, "seed {seed} file {id}");
            assert!(
                !read(file).contains("relay.log"),
                "seed {seed}: path leaked"
            );
        }
        crate::fv::hit("118 119");
        if kept_while_blocked {
            crate::fv::hit("118/B1");
        }
        if failed_again {
            crate::fv::hit("119/B1");
        }
    }
}

/// FV-115: one notice per sink however many writes fail, from records, from the
/// reopen failure line and from concurrent writers.
#[test]
fn fv_logging_write_failure_notice_is_given_once() {
    for seed in 0..cases(60, 800) as u64 {
        let mut rng = Rng(seed + 115);
        let dir = Scratch::new("notice");
        let path = dir.0.join("relay.log");
        let (sink, notices, _) = file_sink(&path);
        let mut broken = false;
        let mut blocked = false;
        let mut streak = false;
        let mut failures = 0_usize;
        for step in 0..6 + rng.below(30) {
            match rng.below(6) {
                0 => {
                    swap_handle(&sink, read_only_handle(&dir.0));
                    broken = true;
                }
                1 => {
                    if !blocked {
                        let kept = dir.0.join(format!("kept{step}"));
                        std::fs::rename(&path, &kept).unwrap();
                        std::fs::create_dir(&path).unwrap();
                    } else {
                        std::fs::remove_dir(&path).unwrap();
                        std::fs::write(&path, "").unwrap();
                    }
                    blocked = !blocked;
                }
                2 => {
                    sink.reopen();
                    if blocked {
                        failures += usize::from(!streak && broken);
                        streak = true;
                    } else {
                        streak = false;
                        broken = false;
                    }
                }
                3 => {
                    thread::scope(|scope| {
                        for _ in 0..4 {
                            scope.spawn(|| sink.record(&marker("parallel")));
                        }
                    });
                    failures += if broken { 4 } else { 0 };
                }
                _ => {
                    sink.record(&marker("one"));
                    failures += usize::from(broken);
                }
            }
            assert_eq!(
                notices.load(Ordering::SeqCst),
                failures.min(1),
                "seed {seed} step {step}: {failures} failed writes"
            );
        }
        if failures > 0 {
            crate::fv::hit("115");
        }
        if failures > 1 {
            crate::fv::hit("115/B1");
        }
    }
}

/// FV-116: after `server_stopped` neither an event nor a reopen failure is written.
#[test]
fn fv_logging_nothing_follows_server_stopped() {
    for seed in 0..cases(60, 800) as u64 {
        let mut rng = Rng(seed + 116);
        let dir = Scratch::new("stopped");
        let path = dir.0.join("relay.log");
        let (sink, ..) = file_sink(&path);
        let mut expected = Vec::new();
        for index in 0..rng.below(6) {
            let name = format!("before{index}");
            sink.record(&marker(&name));
            expected.push(name);
        }
        sink.record(&Event::ServerStopped);
        expected.push("server_stopped".to_owned());
        let mut written = path.clone();
        for index in 0..1 + rng.below(6) {
            match rng.below(3) {
                0 => sink.record(&marker(&format!("after{index}"))),
                1 => sink.record(&Event::ServerStopped),
                _ => {
                    if written == path {
                        written = dir.0.join("kept.log");
                        std::fs::rename(&path, &written).unwrap();
                        std::fs::create_dir(&path).unwrap();
                    }
                    sink.reopen();
                }
            }
        }
        assert_eq!(labels(&written), expected, "seed {seed}");
        crate::fv::hit("116");
    }
}

/// FV-116/B1: a record that is still being prepared when `server_stopped` is
/// written takes the output lock afterwards and must be dropped.
#[test]
fn fv_logging_prepared_record_after_stop_is_dropped() {
    let mut observed = 0;
    for case in 0..cases(6, 40) {
        let dir = Scratch::new("stop-race");
        let path = dir.0.join("relay.log");
        let (sink, ..) = file_sink(&path);
        let event = slow_event("late");
        let (started, start) = channel();
        let overtaken = thread::scope(|scope| {
            let slow = scope.spawn(|| {
                started.send(()).unwrap();
                sink.record(&event);
            });
            start.recv().unwrap();
            thread::sleep(Duration::from_millis(1 + case as u64 % 3));
            sink.record(&Event::ServerStopped);
            let pending = !slow.is_finished();
            slow.join().unwrap();
            pending
        });
        let seen = labels(&path);
        assert_eq!(
            seen.last().map(String::as_str),
            Some("server_stopped"),
            "case {case}: {} lines",
            seen.len()
        );
        crate::fv::hit("116");
        if overtaken && seen == ["server_stopped"] {
            observed += 1;
            crate::fv::hit("116/B1");
        }
    }
    assert!(observed > 0, "the late record never lost the race");
}

fn assert_window(buffer: &RecentLogs, total: u64) {
    let (entries, oldest, latest) = buffer.snapshot();
    let kept = total.min(buffer.max_entries() as u64);
    assert_eq!(entries.len() as u64, kept);
    let expected: Vec<u64> = (total - kept + 1..=total).collect();
    let seqs: Vec<u64> = entries.iter().map(|item| item.seq).collect();
    assert_eq!(seqs, expected);
    assert_eq!(oldest, expected.first().copied());
    assert_eq!(latest, expected.last().copied());
}

/// FV-122: the list never exceeds its limit and holds the newest sequence range.
#[test]
fn fv_logging_recent_window_is_bounded_and_contiguous() {
    let mut rng = Rng(0x122);
    for case in 0..cases(60, 600) {
        let capacity = [0, 1, 2, 3, 5, 8, 64][case % 7];
        let dir = Scratch::new("window");
        let buffer = Arc::new(RecentLogs::new(capacity));
        let (sink, ..) = file_sink(&dir.0.join("relay.log"));
        let sink = sink.with_recent_logs(buffer.clone());
        let total = rng.below(3 * capacity + 4);
        for index in 0..total {
            sink.record(&marker(&format!("s{index}")));
        }
        assert_window(&buffer, if capacity == 0 { 0 } else { total as u64 });
        let threads = 2 + rng.below(6);
        let each = 1 + rng.below(20);
        thread::scope(|scope| {
            for _ in 0..threads {
                scope.spawn(|| {
                    for _ in 0..each {
                        sink.record(&marker("parallel"));
                    }
                });
            }
        });
        let all = total + threads * each;
        assert_window(&buffer, if capacity == 0 { 0 } else { all as u64 });
        // A restart builds a new buffer: empty, numbering from 1.
        assert_window(&RecentLogs::new(capacity), 0);
        crate::fv::hit("122");
        if capacity > 0 && all > capacity {
            crate::fv::hit("122/B1");
        }
    }
}

fn assert_follows_file(buffer: &RecentLogs, file: &Path) {
    let (entries, ..) = buffer.snapshot();
    let text = read(file);
    let lines: Vec<&str> = text.lines().collect();
    let kept: Vec<String> = entries.iter().map(|item| item.entry.to_string()).collect();
    assert_eq!(kept, lines[lines.len() - kept.len()..]);
}

/// FV-123: the retained entries are the last lines of the file, in file order.
#[test]
fn fv_logging_recent_order_follows_the_file() {
    let mut rng = Rng(0x123);
    for _ in 0..cases(40, 400) {
        let dir = Scratch::new("order");
        let path = dir.0.join("relay.log");
        let buffer = Arc::new(RecentLogs::new(1 + rng.below(40)));
        let (sink, ..) = file_sink(&path);
        let sink = sink.with_recent_logs(buffer.clone());
        let threads = 2 + rng.below(6);
        let each = 1 + rng.below(16);
        thread::scope(|scope| {
            for worker in 0..threads {
                let sink = &sink;
                scope.spawn(move || {
                    for index in 0..each {
                        sink.record(&marker(&format!("t{worker}-{index}")));
                    }
                });
            }
        });
        sink.record(&Event::ServerStopped);
        assert_follows_file(&buffer, &path);
        crate::fv::hit("123");
    }
}

/// FV-123/B1: the record prepared first (earlier `ts`) takes the lock second.
#[test]
fn fv_logging_recent_order_when_preparation_order_differs() {
    let mut observed = 0;
    for case in 0..cases(4, 30) {
        let dir = Scratch::new("order-race");
        let path = dir.0.join("relay.log");
        let buffer = Arc::new(RecentLogs::new(4));
        let (sink, ..) = file_sink(&path);
        let sink = sink.with_recent_logs(buffer.clone());
        let event = slow_event("first");
        let (started, start) = channel();
        thread::scope(|scope| {
            scope.spawn(|| {
                started.send(()).unwrap();
                sink.record(&event);
            });
            start.recv().unwrap();
            thread::sleep(Duration::from_millis(5));
            sink.record(&marker("second"));
        });
        assert_follows_file(&buffer, &path);
        let text = read(&path);
        let lines: Vec<Value> = text
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect();
        assert_eq!(lines.len(), 2, "case {case}");
        crate::fv::hit("123");
        if lines[0]["config_keys"][0] == "second"
            && lines[1]["ts"].as_str() < lines[0]["ts"].as_str()
        {
            observed += 1;
            crate::fv::hit("123/B1");
        }
    }
    assert!(observed > 0, "preparation and lock order never differed");
}

#[cfg(unix)]
fn pipe_file(writer: std::io::PipeWriter) -> File {
    File::from(std::os::fd::OwnedFd::from(writer))
}

#[cfg(windows)]
fn pipe_file(writer: std::io::PipeWriter) -> File {
    File::from(std::os::windows::io::OwnedHandle::from(writer))
}

/// FV-124: events whose write fails stay in the list, including one that the
/// device accepted only in part (a pipe whose reader leaves mid-record).
#[test]
fn fv_logging_failed_output_is_still_retained() {
    let mut rng = Rng(0x124);
    for case in 0..cases(12, 120) {
        let dir = Scratch::new("retained");
        let path = dir.0.join("relay.log");
        let buffer = Arc::new(RecentLogs::new(16));
        let (sink, notices, _) = file_sink(&path);
        let sink = sink.with_recent_logs(buffer.clone());
        let mut expected = Vec::new();
        for index in 0..rng.below(3) {
            let name = format!("ok{index}");
            sink.record(&marker(&name));
            expected.push(name);
        }
        for index in 0..rng.below(3) {
            swap_handle(&sink, read_only_handle(&dir.0));
            let name = format!("refused{index}");
            sink.record(&marker(&name));
            expected.push(name);
        }
        // Far larger than any pipe buffer, so the write blocks and then breaks.
        let mut config_keys = vec!["partial".to_owned()];
        config_keys.resize(200_000, "k".to_owned());
        let partial = Event::ReloadRestartRequired {
            config_keys: config_keys.clone(),
        };
        let (mut reader, writer) = std::io::pipe().unwrap();
        swap_handle(&sink, pipe_file(writer));
        let mut head = vec![0; 1 + rng.below(8192)];
        thread::scope(|scope| {
            scope.spawn(|| sink.record(&partial));
            reader.read_exact(&mut head).unwrap();
            drop(reader);
        });
        expected.push("partial".to_owned());
        assert!(head.starts_with(b"{"), "case {case}");
        assert_eq!(notices.load(Ordering::SeqCst), 1, "case {case}");
        let response = buffer.query(
            &LogsFilter {
                limit: 100,
                ..LogsFilter::default()
            },
            || UNIX_EPOCH,
        );
        let listed: Vec<String> = response
            .items
            .iter()
            .map(|item| item.entry["config_keys"][0].as_str().unwrap().to_owned())
            .collect();
        assert_eq!(listed, expected, "case {case}");
        let last = response.items.last().unwrap();
        assert_eq!(last.entry["config_keys"], json!(config_keys), "case {case}");
        crate::fv::hit("124 124/B1");
    }
}

/// FV-367 (log writer part): an unusable log path never puts the path, which is
/// a config value, into the error or the `log_reopen_failed` line.
#[test]
fn fv_logging_log_path_stays_out_of_errors() {
    let mut rng = Rng(0x367);
    for case in 0..cases(30, 300) {
        let dir = Scratch::new("path-secret");
        let secret = format!("SECRET{:016x}", rng.next());
        let path = match case % 3 {
            0 => dir.0.join(&secret).join("relay.log"),
            1 => {
                let path = dir.0.join(&secret);
                std::fs::create_dir(&path).unwrap();
                path
            }
            _ => {
                let parent = dir.0.join(&secret);
                std::fs::write(&parent, "").unwrap();
                parent.join("relay.log")
            }
        };
        let error = JsonLinesEventSink::open(&LogOutput::File(path), |_| {}, |_| {})
            .err()
            .expect("the path cannot be opened");
        assert!(!error.to_string().contains(&secret), "case {case}: {error}");

        let live = dir.0.join(format!("{secret}.log"));
        let kept = dir.0.join("kept.log");
        let told = Arc::new(Mutex::new(String::new()));
        let copy = told.clone();
        let sink = JsonLinesEventSink::open(
            &LogOutput::File(live.clone()),
            |_| {},
            move |error| copy.lock().unwrap().push_str(&error.to_string()),
        )
        .unwrap();
        std::fs::rename(&live, &kept).unwrap();
        std::fs::create_dir(&live).unwrap();
        sink.reopen();
        assert_eq!(labels(&kept), ["log_reopen_failed"], "case {case}");
        let told = told.lock().unwrap();
        assert!(!told.is_empty() && !told.contains(&secret), "case {case}");
        assert!(!read(&kept).contains(&secret), "case {case}");
        crate::fv::hit("367");
    }
}

/// FV-379: which of `listener`, `role` and `log_contract` each accept, start and
/// warning event carries (ops-info-v2 1.4, 1.5).
#[test]
fn fv_logging_listener_role_and_contract_fields() {
    let entry_points = [
        (EntryPoint::TcpViewer, "tcp_viewer", "viewer", false),
        (EntryPoint::TcpServer, "tcp_server", "server", false),
        (EntryPoint::WsViewer, "ws", "viewer", true),
        (EntryPoint::WsServer, "ws", "server", true),
        (EntryPoint::WssViewer, "wss", "viewer", true),
        (EntryPoint::WssServer, "wss", "server", true),
    ];
    let check = |event: &Event, name: &str, listener: Option<&str>, role: Option<&str>| {
        let line = format_line(event, UNIX_EPOCH);
        let value: Value = serde_json::from_str(&line).unwrap();
        assert_eq!(value["event"], name, "{line}");
        assert_eq!(
            value.get("listener").and_then(Value::as_str),
            listener,
            "{line}"
        );
        assert_eq!(value.get("role").and_then(Value::as_str), role, "{line}");
        assert_eq!(
            value.get("log_contract").and_then(Value::as_str),
            (name == "server_starting").then_some("ops-info/2.3.0"),
            "{line}"
        );
        crate::fv::hit("379");
    };
    check(&Event::ServerStarting, "server_starting", None, None);
    let mut rng = Rng(0x379);
    for _ in 0..cases(40, 1000) {
        let address = IpAddr::V4(Ipv4Addr::from(rng.next() as u32));
        let listen = SocketAddr::new(address, rng.next() as u16);
        let peer_ip = PeerIp::new(address);
        let item = IpItem::parse(&address.to_string()).unwrap();
        let phase = [Phase::Startup, Phase::Reload][rng.below(2)];
        let warning = |warning| Event::ConfigWarning { warning, phase };
        check(
            &warning(ConfigWarning::PlaintextWsEnabled { listen }),
            "plaintext_ws_enabled",
            Some("ws"),
            None,
        );
        let (entry_point, listener, role, shared) = entry_points[rng.below(6)];
        check(
            &warning(ConfigWarning::AllowAllSource {
                entry_point,
                item: item.clone(),
            }),
            "allow_all_source",
            Some(listener),
            shared.then_some(role),
        );
        let (proxy, proxy_name) =
            [(ListenerKind::Ws, "ws"), (ListenerKind::Wss, "wss")][rng.below(2)];
        check(
            &warning(ConfigWarning::TrustAllProxies {
                listener: proxy,
                item,
            }),
            "trust_all_proxies",
            Some(proxy_name),
            None,
        );
        check(
            &warning(ConfigWarning::StatusListenNotLoopback { listen }),
            "status_listen_not_loopback",
            None,
            None,
        );
        let (role, role_name, tcp) = [
            (Role::Viewer, "viewer", "tcp_viewer"),
            (Role::Server, "server", "tcp_server"),
        ][rng.below(2)];
        check(
            &warning(ConfigWarning::TicketTcpBypass { role }),
            "ticket_tcp_bypass",
            Some(tcp),
            Some(role_name),
        );
        check(
            &warning(ConfigWarning::TicketPlaintextWs { role }),
            "ticket_plaintext_ws",
            Some("ws"),
            Some(role_name),
        );
        for (kind, name, fixed) in [
            (ListenerKind::TcpViewer, "tcp_viewer", Some("viewer")),
            (ListenerKind::TcpServer, "tcp_server", Some("server")),
            (ListenerKind::Ws, "ws", None),
            (ListenerKind::Wss, "wss", None),
        ] {
            let accepted = Event::ConnectionAccepted {
                conn_id: ConnId::next(),
                listener: kind,
                peer_ip,
            };
            check(&accepted, "connection_accepted", Some(name), fixed);
        }
        let (kind, name) = [(ListenerKind::Ws, "ws"), (ListenerKind::Wss, "wss")][rng.below(2)];
        check(
            &Event::TicketAccepted {
                conn_id: ConnId::next(),
                listener: kind,
                role,
                peer_ip,
                forwarded_ip: None,
                ticket_jti: "jti".to_owned(),
                ticket_sub: None,
                session_expires_at: None,
            },
            "ticket_accepted",
            Some(name),
            Some(role_name),
        );
        let resolved = rng.below(2) == 0;
        check(
            &Event::UpgradeRejected {
                conn_id: ConnId::next(),
                listener: name,
                role: resolved.then_some(role),
                reason: RejectReason::InvalidUpgrade,
                peer_ip,
                forwarded_ip: None,
                origin: None,
                ticket_jti: None,
            },
            "connection_rejected",
            Some(name),
            resolved.then_some(role_name),
        );
    }
    // Every warning above is a distinct entry of the listener table.
    let table: BTreeMap<_, _> = entry_points
        .iter()
        .map(|(entry_point, listener, role, _)| (*entry_point, (*listener, *role)))
        .collect();
    for entry_point in EntryPoint::ALL {
        let (listener, role) = table[&entry_point];
        check(
            &Event::ConfigWarning {
                warning: ConfigWarning::AllowAllSource {
                    entry_point,
                    item: IpItem::parse("0.0.0.0/0").unwrap(),
                },
                phase: Phase::Startup,
            },
            "allow_all_source",
            Some(listener),
            listener.starts_with('w').then_some(role),
        );
    }
}
