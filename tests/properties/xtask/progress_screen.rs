// attach: xtask/src/progress.rs
//! FV-399: the bytes of `Screen::frame` and of concurrent `StatusLine` writes
//! are replayed on a small terminal model (80 columns, `\r`, `\n`, wide Hangul),
//! and the screen is compared with the log text that was written.

use std::process::Command;

use super::*;

const COLUMNS: usize = 80;
const MODE: &str = "FV_XTASK_SCREEN";

struct Rng(u64);

impl Rng {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % n as u64) as usize
    }
}

/// Columns of the characters these tests write: Hangul syllables take two.
fn columns(c: char) -> usize {
    if ('가'..='힣').contains(&c) { 2 } else { 1 }
}

/// Rows of cells; the second cell of a wide character holds `\0`.
struct Terminal {
    /// (cells, continues the row above by wrapping)
    rows: Vec<(Vec<char>, bool)>,
    column: usize,
}

impl Terminal {
    fn new() -> Self {
        Self {
            rows: vec![(Vec::new(), false)],
            column: 0,
        }
    }

    fn write(&mut self, bytes: &[u8]) {
        for c in std::str::from_utf8(bytes).unwrap().chars() {
            match c {
                '\r' => self.column = 0,
                '\n' => {
                    self.rows.push((Vec::new(), false));
                    self.column = 0;
                }
                c => {
                    let width = columns(c);
                    if self.column + width > COLUMNS {
                        self.rows.push((Vec::new(), true));
                        self.column = 0;
                    }
                    let cells = &mut self.rows.last_mut().unwrap().0;
                    if cells.len() < self.column + width {
                        cells.resize(self.column + width, ' ');
                    }
                    cells[self.column] = c;
                    if width == 2 {
                        cells[self.column + 1] = '\0';
                    }
                    self.column += width;
                }
            }
        }
    }

    /// Logical lines with wrapped rows joined and trailing blanks removed.
    fn lines(&self) -> Vec<String> {
        let mut lines: Vec<String> = Vec::new();
        for (cells, wrapped) in &self.rows {
            let text = cells.iter().filter(|c| **c != '\0');
            match lines.last_mut() {
                Some(line) if *wrapped => line.extend(text),
                _ => lines.push(text.collect()),
            }
        }
        for line in &mut lines {
            line.truncate(line.trim_end().len());
        }
        lines
    }
}

/// Log words without spaces at the end, so that blanks left on screen are visible.
fn words(rng: &mut Rng) -> String {
    let mut text = String::new();
    for i in 0..1 + rng.below(12) {
        if i > 0 {
            text.push(' ');
        }
        text.push_str(
            [
                "test",
                "a::b",
                "ok",
                "실패",
                "경고:",
                "0123456789",
                "…",
                "한글경로",
            ][rng.below(8)],
        );
    }
    text
}

#[test]
fn fv_xtask_status_never_covers_or_leaves_residue() {
    let runs: u64 = if crate::fv::extended() { 20_000 } else { 2_000 };
    for seed in 1..=runs {
        let mut rng = Rng(seed.wrapping_mul(0x2545_F491_4F6C_DD1D));
        let label = ["", "[1/6]", "[5/6]", "[6/6]"][rng.below(4)];
        let mut screen = Screen::new(label);
        let mut terminal = Terminal::new();
        // What the log alone looks like: finished lines and the unfinished tail.
        let mut finished: Vec<String> = Vec::new();
        let mut partial = String::new();
        let mut elapsed = Duration::ZERO;
        let mut trace = Vec::new();
        for _ in 0..1 + rng.below(30) {
            elapsed += Duration::from_secs(rng.below(400) as u64);
            let text = match rng.below(8) {
                0 => {
                    let total = [None, Some(0), Some(7), Some(100_000)][rng.below(4)];
                    screen.tests = Some(TestCount {
                        total,
                        ..TestCount::default()
                    });
                    trace.push(format!("begin {total:?}"));
                    continue;
                }
                1 => {
                    if let Some(tests) = &mut screen.tests {
                        tests.done += 1 + rng.below(2_000);
                        tests.failed += rng.below(2) * rng.below(500);
                        let long = "crates/경로/session_api_scenarios_".repeat(rng.below(5));
                        tests.current = match rng.below(3) {
                            0 => String::new(),
                            1 => "tests/a.rs".to_owned(),
                            _ => format!("{}{long}.rs", words(&mut rng)),
                        };
                        trace.push(format!("progress {tests:?}"));
                    }
                    continue;
                }
                2 => {
                    screen.tests = None;
                    String::new()
                }
                3 => String::new(),
                4 => {
                    let mut text = words(&mut rng);
                    if rng.below(5) == 0 {
                        text = text.repeat(12);
                    }
                    text
                }
                _ => {
                    let end = if rng.below(4) == 0 { "\r\n" } else { "\n" };
                    let mut text = String::new();
                    for _ in 0..1 + rng.below(3) {
                        text.push_str(&words(&mut rng));
                        text.push_str(end);
                    }
                    text
                }
            };
            trace.push(format!("{elapsed:?} write {text:?}"));
            terminal.write(&screen.frame(text.as_bytes(), elapsed));
            for c in text.chars() {
                match c {
                    '\n' => finished.push(std::mem::take(&mut partial).trim_end().to_owned()),
                    '\r' => {}
                    c => partial.push(c),
                }
            }
            let mut lines = terminal.lines();
            let last = lines.pop().unwrap();
            assert_eq!(lines, finished, "seed {seed}: {trace:#?}");
            match &screen.tests {
                Some(tests) if partial.is_empty() => {
                    let total = tests.total.map(|total| total.max(tests.done));
                    let start = match total {
                        Some(total) => format!("시험 {}/{total} (", tests.done),
                        None => format!("시험 {} 완료", tests.done),
                    };
                    let start = if label.is_empty() {
                        start
                    } else {
                        format!("{label} {start}")
                    };
                    assert!(last.starts_with(&start), "seed {seed}: {last:?} {trace:#?}");
                    let width: usize = last.chars().map(columns).sum();
                    assert!(width < COLUMNS, "seed {seed}: {last:?}");
                    assert_eq!(screen.drawn, width, "seed {seed}: {last:?} {trace:#?}");
                }
                _ => {
                    assert_eq!(last, partial.trim_end(), "seed {seed}: {trace:#?}");
                    assert_eq!(screen.drawn, 0, "seed {seed}: {trace:#?}");
                }
            }
        }
        crate::fv::hit("399");
    }
}

const WRITERS: usize = 3;
const LINES: usize = 150;

/// Writes to the real stderr from several threads; the parent test reads it.
fn screen_child(mode: &str) {
    let status = if mode == "terminal" {
        // As `StatusLine::new` on a terminal, with the ticker run below.
        StatusLine {
            interactive: true,
            screen: Arc::new(Mutex::new(Screen::new("[5/6]"))),
            stop: None,
            ticker: None,
        }
    } else {
        StatusLine::new("[5/6]")
    };
    status.begin_tests(Some(WRITERS * LINES));
    let done = std::sync::atomic::AtomicBool::new(false);
    std::thread::scope(|scope| {
        if status.interactive {
            scope.spawn(|| {
                while !done.load(std::sync::atomic::Ordering::Relaxed) {
                    write_frame(&status.screen, &[]).unwrap();
                    std::thread::yield_now();
                }
            });
        }
        let writers: Vec<_> = (0..WRITERS)
            .map(|writer| {
                let status = &status;
                scope.spawn(move || {
                    for line in 0..LINES {
                        status.set_current(Some("tests/검사.rs"));
                        let text = format!("test w{writer}::{line} 결과 ... ok\n");
                        status.log(text.as_bytes()).unwrap();
                        status.finish_test(line % 7 == 0);
                    }
                })
            })
            .collect();
        for writer in writers {
            writer.join().unwrap();
        }
        done.store(true, std::sync::atomic::Ordering::Relaxed);
    });
    status.end_tests();
    status.log(b"after tests\n").unwrap();
}

#[test]
fn fv_xtask_concurrent_status_writes_keep_every_log_line() {
    if let Ok(mode) = std::env::var(MODE) {
        screen_child(&mode);
        return;
    }
    let rounds = if crate::fv::extended() { 40 } else { 6 };
    for round in 0..rounds {
        let mode = if round % 3 == 2 { "plain" } else { "terminal" };
        let output = Command::new(std::env::current_exe().unwrap())
            .args([
                "fv_xtask_concurrent_status_writes_keep_every_log_line",
                "--nocapture",
                "--test-threads=1",
            ])
            .env(MODE, mode)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let mut terminal = Terminal::new();
        terminal.write(&output.stderr);
        let mut next = [0; WRITERS];
        let mut lines = terminal.lines();
        if mode == "plain" {
            // Without a terminal, progress is extra whole lines.
            lines.retain(|line| !line.starts_with("시험 진행:"));
        }
        assert_eq!(lines.pop().as_deref(), Some(""), "{mode}");
        assert_eq!(lines.pop().as_deref(), Some("after tests"), "{mode}");
        for line in lines {
            let written = (0..WRITERS)
                .find(|&writer| line == format!("test w{writer}::{} 결과 ... ok", next[writer]));
            let writer = written.unwrap_or_else(|| panic!("{mode} round {round}: {line:?}"));
            next[writer] += 1;
        }
        assert_eq!(next, [LINES; WRITERS], "{mode} round {round}");
        crate::fv::hit("399");
    }
}
