// attach: crates/testkit/src/log_reopen.rs
//! FV-412 with generated terminal output, FV-413 with a racing log writer.

use super::*;
use std::fs::{File, OpenOptions};
use std::io::Write;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;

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
    fn pick(&mut self, from: &str) -> char {
        let count = from.chars().count();
        from.chars().nth(self.below(count)).unwrap_or(' ')
    }
    fn word(&mut self, from: &str, most: usize) -> String {
        (0..self.below(most + 1)).map(|_| self.pick(from)).collect()
    }
}

fn ok<T, E: std::fmt::Debug>(result: Result<T, E>) -> T {
    result.unwrap_or_else(|error| panic!("fixture operation: {error:?}"))
}

/// One control sequence and the text that must remain of it.
fn control(rng: &mut Rng) -> (String, &'static str) {
    match rng.below(4) {
        0 | 1 => {
            let params = rng.word("0123456789;?:=>", 6);
            let middle = rng.word(" !\"$'*+", 1);
            let last = if rng.below(3) == 0 {
                rng.pick("HfE")
            } else {
                rng.pick("@ABCDFGJKLMPSTXZ`abcdghlmnpqrsu{|}~")
            };
            let kept = if matches!(last, 'H' | 'f' | 'E') {
                "\n"
            } else {
                ""
            };
            (format!("\u{1b}[{params}{middle}{last}"), kept)
        }
        2 => {
            let title = rng.word("0;title C:\\Users[]~mH한", 16);
            let end = ["\u{7}", "\u{1b}\\"][rng.below(2)];
            (format!("\u{1b}]{title}{end}"), "")
        }
        _ => (format!("\u{1b}{}", rng.pick("=>78DEHMNOZc")), ""),
    }
}

#[test]
fn fv_testkit_plain_removes_only_control_sequences() {
    const TEXT: &str = "aZ09 []();?~@\\=>mHfE\r\n\t\u{7}한é:_.";
    const BODY: &str = "aZ09 []();?~@\\=>mHfE한é:_.";
    const PREFIX_TEXT: &str = "warning[log_reopen_failed] key=log.output: ";
    let rounds = if crate::fv::extended() { 40_000 } else { 4_000 };
    let mut rng = Rng(0x0412);
    for _ in 0..rounds {
        let mut input = String::new();
        let mut expected = String::new();
        for _ in 0..rng.below(9) {
            if rng.below(2) == 0 {
                let text = rng.word(TEXT, 8);
                input.push_str(&text);
                expected.push_str(&text);
            } else {
                let (sequence, kept) = control(&mut rng);
                input.push_str(&sequence);
                expected.push_str(kept);
            }
        }
        // ConPTY output can end inside a sequence.
        if rng.below(8) == 0 {
            input.push_str(["\u{1b}", "\u{1b}[", "\u{1b}[12;", "\u{1b}]0;half"][rng.below(4)]);
        }
        assert_eq!(plain(&input), expected, "input {input:?}");
        crate::fv::hit("412");

        // A warning line survives colouring and any kind of row break.
        let mut screen = String::new();
        let mut warnings = Vec::new();
        for _ in 0..1 + rng.below(5) {
            let warning = rng.below(2) == 0;
            let line = if warning {
                format!("{PREFIX_TEXT}{}", rng.word(BODY, 12))
            } else {
                format!("info {}", rng.word(BODY, 12))
            };
            for c in line.chars() {
                if rng.below(10) == 0 {
                    let (sequence, kept) = control(&mut rng);
                    if kept.is_empty() {
                        screen.push_str(&sequence);
                    }
                }
                screen.push(c);
            }
            if warning {
                warnings.push(line);
            }
            screen.push_str(["\r\n", "\n", "\u{1b}[3;1H", "\u{1b}[E"][rng.below(4)]);
        }
        assert_eq!(warning_lines(&screen), warnings, "screen {screen:?}");
        crate::fv::hit("412");
    }
}

/// ECMA-35 sequences with intermediate bytes, e.g. `ESC ( B`, are one control.
#[test]
fn fv_testkit_plain_removes_designation_sequences() {
    let mut rng = Rng(0x1412);
    for _ in 0..200 {
        let before = rng.word("abc 한", 6);
        let after = rng.word("abc 한", 6);
        let sequence = format!("\u{1b}{}{}", rng.pick("()*+#%"), rng.pick("B0A8G@"));
        let input = format!("{before}{sequence}{after}");
        assert_eq!(plain(&input), format!("{before}{after}"), "input {input:?}");
        crate::fv::hit("412");
    }
}

struct Idle;
impl LogProcess for Idle {
    fn start(_: &Path) -> Self {
        Self
    }
    fn output(&self) -> String {
        String::new()
    }
    fn request_stop(&mut self) {}
    fn try_wait(&mut self) -> Option<i32> {
        None
    }
    fn finish_output(&mut self) -> String {
        String::new()
    }
}

fn append(path: &Path) -> std::io::Result<File> {
    OpenOptions::new().append(true).create_new(true).open(path)
}

#[test]
fn fv_testkit_block_path_archives_the_held_log() {
    let extended = crate::fv::extended();
    let (least, wanted) = if extended { (400, 100) } else { (80, 20) };
    let root =
        Fixture(std::env::temp_dir().join(format!("fv-testkit-block-{}", std::process::id())));
    ok(std::fs::create_dir_all(&root.0));
    let mut rng = Rng(0x0413);
    let mut collisions = 0;
    let mut round = 0;
    // The rename-to-mkdir window is hit by racing, so continue until it was.
    while round < least || collisions < wanted {
        assert!(round < 3_000, "the writer never won the race: {collisions}");
        let dir = root.0.join(round.to_string());
        ok(std::fs::create_dir(&dir));
        let path = dir.join("relay.log");
        let mut held = ok(append(&path));
        ok(writeln!(held, "generation 0"));
        let budget = rng.below(4);
        let stop = AtomicBool::new(false);
        let spinning = AtomicBool::new(false);
        let (archived, mut held, made) = thread::scope(|scope| {
            // Like the relay watcher: recreate a missing log and switch to it.
            let writer = scope.spawn(|| {
                let mut made = 0;
                spinning.store(true, Ordering::Release);
                while made < budget && !stop.load(Ordering::Acquire) {
                    if let Ok(mut file) = append(&path) {
                        made += 1;
                        ok(writeln!(file, "generation {made}"));
                        held = file;
                    }
                }
                (held, made)
            });
            while !spinning.load(Ordering::Acquire) {
                std::hint::spin_loop();
            }
            let archived = block_path(&mut Idle, &path, &dir);
            stop.store(true, Ordering::Release);
            let (held, made) = ok(writer.join());
            (archived, held, made)
        });
        ok(writeln!(held, "written after blocking"));
        assert!(path.is_dir(), "log path is not blocked");
        assert_eq!(
            read(&archived),
            format!("generation {made}\nwritten after blocking\n"),
            "archived file is not the one being written"
        );
        assert_eq!(archived, dir.join(format!("failed-{made}.log")));
        for earlier in 0..made {
            assert_eq!(
                read(&dir.join(format!("failed-{earlier}.log"))),
                format!("generation {earlier}\n")
            );
        }
        collisions += made;
        round += 1;
        crate::fv::hit("413");
    }
}
