// attach: crates/tray/src/main.rs
#![cfg(windows)]

use super::*;
use std::fs::{self, File};
use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Barrier, mpsc};
use std::time::{Duration, Instant};

/// Shared by the registry tests: a private HKCU for one child process.
#[allow(unsafe_code)]
pub(crate) mod hive {
    use std::ffi::c_void;
    use std::os::windows::ffi::OsStrExt as _;
    use std::path::Path;

    #[link(name = "advapi32")]
    unsafe extern "system" {
        fn RegLoadAppKeyW(
            file: *const u16,
            result: *mut *mut c_void,
            access: u32,
            options: u32,
            reserved: u32,
        ) -> i32;
        fn RegOverridePredefKey(key: *mut c_void, new: *mut c_void) -> i32;
    }

    /// Redirects this process's HKEY_CURRENT_USER until it exits.
    pub fn redirect_current_user(file: &Path) {
        const KEY_ALL_ACCESS: u32 = 0xF003F;
        let current_user = 0x8000_0001_u32 as i32 as isize as *mut c_void;
        let file: Vec<u16> = file.as_os_str().encode_wide().chain([0]).collect();
        let mut root = std::ptr::null_mut();
        // SAFETY: the path is NUL terminated and `root` is writable.
        let loaded = unsafe { RegLoadAppKeyW(file.as_ptr(), &mut root, KEY_ALL_ACCESS, 0, 0) };
        assert_eq!(loaded, 0, "cannot load the private hive");
        // SAFETY: `root` is the open key just loaded; it stays open until exit.
        let redirected = unsafe { RegOverridePredefKey(current_user, root) };
        assert_eq!(redirected, 0, "cannot redirect HKEY_CURRENT_USER");
    }
}

const MODE: &str = "FV_TRAY_INSTANCE";
const LOCK: &str = "FV_TRAY_LOCK";

struct Rng(u64);
impl Rng {
    fn below(&mut self, limit: usize) -> usize {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        ((z ^ (z >> 31)) % limit as u64) as usize
    }
}

struct Directory(PathBuf);
impl Directory {
    fn new(label: &str) -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let path = std::env::temp_dir().join(format!(
            "fv-tray-{label}-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).expect("temporary directory");
        Self(path)
    }
}
impl Drop for Directory {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// A second test process that runs the real tray code against a private path.
struct Process {
    child: Child,
    answers: mpsc::Receiver<String>,
}
impl Process {
    /// `test` is the calling test, which acts as the child when `MODE` is set.
    fn spawn(test: &str, mode: &str, variable: &str, value: &std::path::Path) -> Self {
        let module = module_path!();
        let module = module.split_once("::").map_or(module, |(_, rest)| rest);
        let mut child = Command::new(std::env::current_exe().expect("test executable"))
            .arg(format!("{module}::{test}"))
            .args(["--exact", "--nocapture", "--test-threads=1"])
            .env(MODE, mode)
            .env(variable, value)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .expect("child test process");
        let output = BufReader::new(child.stdout.take().expect("child stdout"));
        let (send, answers) = mpsc::channel();
        std::thread::spawn(move || {
            for line in output.lines().map_while(Result::ok) {
                if let Some((_, answer)) = line.split_once("FV-INSTANCE:") {
                    let _ = send.send(answer.to_owned());
                }
            }
        });
        Self { child, answers }
    }

    fn answer(&self) -> String {
        self.answers
            .recv_timeout(Duration::from_secs(20))
            .expect("child answer")
    }

    /// Ends normally: closing stdin lets the holder drop its handle.
    fn close(mut self) {
        drop(self.child.stdin.take());
        let deadline = Instant::now() + Duration::from_secs(20);
        while self.child.try_wait().expect("child status").is_none() {
            assert!(Instant::now() < deadline, "child did not end");
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}
impl Drop for Process {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// The part of a test that runs in the second process.
fn child(mode: &std::ffi::OsStr) {
    if mode == "hold" {
        let path = PathBuf::from(std::env::var_os(LOCK).expect("lock path"));
        let held = single_instance::acquire(&path).expect("acquire");
        println!(
            "FV-INSTANCE:{}",
            if held.is_some() { "held" } else { "busy" }
        );
        std::io::stdout().flush().expect("flush");
        let mut line = String::new();
        let _ = std::io::stdin().read_line(&mut line);
        drop(held);
        return;
    }
    let local = PathBuf::from(std::env::var_os("LOCALAPPDATA").expect("private LOCALAPPDATA"));
    assert!(local.starts_with(std::env::temp_dir()));
    let directory = local.join("vnc-relay");
    if fs::create_dir_all(&directory).is_ok() {
        // `run` must never reach the real UI from a test.
        assert!(
            !matches!(
                single_instance::acquire(&directory.join("tray.lock")),
                Ok(Some(_))
            ),
            "the lock is free, so run() would create a tray icon"
        );
    }
    println!(
        "FV-INSTANCE:{}",
        if run().is_ok() { "quiet" } else { "error" }
    );
}

#[test]
fn fv_tray_instance_handle_sequences() {
    let steps = if crate::fv::extended() { 4000 } else { 600 };
    let directory = Directory::new("sequence");
    let paths = [directory.0.join("a.lock"), directory.0.join("b 잠금.lock")];
    let mut held: [Option<File>; 2] = [None, None];
    let mut rng = Rng(384);
    for step in 0..steps {
        let which = rng.below(2);
        match rng.below(5) {
            0..=2 => {
                let got = single_instance::acquire(&paths[which]).expect("acquire");
                assert_eq!(got.is_some(), held[which].is_none(), "step {step}");
                if let Some(file) = got {
                    held[which] = Some(file);
                }
            }
            3 => held[which] = None,
            // A leftover file with any content, or none, is not a held lock.
            _ if held[which].is_none() => {
                if rng.below(2) == 0 {
                    fs::write(&paths[which], vec![b'x'; rng.below(64)]).expect("stale file");
                } else {
                    let _ = fs::remove_file(&paths[which]);
                }
                let probe = single_instance::acquire(&paths[which]).expect("acquire stale");
                assert!(probe.is_some(), "step {step}");
            }
            _ => {}
        }
        crate::fv::hit("384");
    }
}

#[test]
fn fv_tray_instance_open_failures_are_not_quiet() {
    let directory = Directory::new("failures");
    let file = directory.0.join("plain");
    fs::write(&file, b"x").expect("plain file");
    for path in [
        directory.0.clone(),
        directory.0.join("missing").join("tray.lock"),
        file.join("tray.lock"),
    ] {
        // `Ok(None)` is the silent second-instance exit; a failure must not be.
        assert!(single_instance::acquire(&path).is_err(), "{path:?}");
        crate::fv::hit("384");
    }
}

#[test]
fn fv_tray_instance_thread_race() {
    let rounds = if crate::fv::extended() { 200 } else { 30 };
    let directory = Directory::new("race");
    let path = directory.0.join("tray.lock");
    let mut rng = Rng(3840);
    for round in 0..rounds {
        let count = 2 + rng.below(5);
        let start = Arc::new(Barrier::new(count));
        let threads: Vec<_> = (0..count)
            .map(|_| {
                let (start, path) = (Arc::clone(&start), path.clone());
                std::thread::spawn(move || {
                    start.wait();
                    single_instance::acquire(&path).expect("acquire")
                })
            })
            .collect();
        // Handles stay alive until every contender has been judged.
        let results: Vec<_> = threads
            .into_iter()
            .map(|thread| thread.join().expect("contender"))
            .collect();
        assert_eq!(
            results.iter().filter(|held| held.is_some()).count(),
            1,
            "round {round} of {count}"
        );
        crate::fv::hit("384");
    }
}

#[test]
fn fv_tray_instance_across_processes() {
    if let Some(mode) = std::env::var_os(MODE) {
        return child(&mode);
    }
    let rounds = if crate::fv::extended() { 12 } else { 3 };
    for round in 0..rounds {
        let directory = Directory::new("processes");
        let path = directory.0.join("tray.lock");
        let mut contenders: Vec<_> = (0..3)
            .map(|_| Process::spawn("fv_tray_instance_across_processes", "hold", LOCK, &path))
            .collect();
        let answers: Vec<_> = contenders.iter().map(Process::answer).collect();
        assert_eq!(
            answers.iter().filter(|answer| *answer == "held").count(),
            1,
            "round {round}: {answers:?}"
        );
        assert!(single_instance::acquire(&path).expect("busy").is_none());
        let winner = answers
            .iter()
            .position(|answer| answer == "held")
            .expect("winner");
        let winner = contenders.swap_remove(winner);
        // The processes that lost leave first; only the holder keeps the lock.
        contenders.into_iter().for_each(Process::close);
        assert!(single_instance::acquire(&path).expect("busy").is_none());
        // Odd rounds kill the holder as a crash would.
        if round % 2 == 0 {
            winner.close();
        } else {
            drop(winner);
        }
        assert!(path.exists(), "the lock file survives its holder");
        // Windows may release a dead process's lock shortly after it ends.
        let deadline = Instant::now() + Duration::from_secs(5);
        while single_instance::acquire(&path)
            .expect("reacquire")
            .is_none()
        {
            assert!(
                Instant::now() < deadline,
                "round {round}: stale lock stays held"
            );
            std::thread::sleep(Duration::from_millis(10));
        }
        crate::fv::hit("384");
    }
}

#[test]
fn fv_tray_instance_second_run() {
    if let Some(mode) = std::env::var_os(MODE) {
        return child(&mode);
    }
    let spawn = |local: &std::path::Path| {
        Process::spawn("fv_tray_instance_second_run", "run", "LOCALAPPDATA", local)
    };
    for name in ["plain", "With Space", "사용자 폴더"] {
        let directory = Directory::new("second");
        let local = directory.0.join(name);
        fs::create_dir_all(local.join("vnc-relay")).expect("data directory");
        let held = single_instance::acquire(&local.join("vnc-relay").join("tray.lock"))
            .expect("acquire")
            .expect("first holder");
        let second = spawn(&local);
        assert_eq!(second.answer(), "quiet", "{name}");
        second.close();
        drop(held);
        crate::fv::hit("384");
    }
    // Failing to take the lock for another reason is not a quiet success.
    let directory = Directory::new("second-error");
    let file = directory.0.join("not-a-directory");
    fs::write(&file, b"x").expect("plain file");
    let blocked = directory.0.join("blocked");
    fs::create_dir_all(blocked.join("vnc-relay").join("tray.lock")).expect("directory as lock");
    for local in [file, blocked] {
        let second = spawn(&local);
        assert_eq!(second.answer(), "error", "{local:?}");
        second.close();
        crate::fv::hit("384");
    }
}
