// attach: tests/windows_console.rs::pseudo_console
//! FV-210: hidden entry of `vnc-relay admin add|passwd` in a real Windows
//! pseudo console. A helper attached to the same console reads the input mode
//! while the password is read and again after the command ended. The mode a
//! console has at a visible prompt is the reference for "restored".

use std::fs;
use std::path::PathBuf;
use std::time::Duration;

use vnc_relay_testkit::log_reopen;
use vnc_relay_testkit::shutdown::Fixture;

use super::*;

const OUT: &str = "VNC_RELAY_FV_CONSOLE_OUT";
const PID: &str = "VNC_RELAY_FV_CONSOLE_PID";
const ACTION: &str = "VNC_RELAY_FV_CONSOLE_ACTION";

fn console_mode() -> u32 {
    let name = wide(OsStr::new("CONIN$"));
    // SAFETY: name is terminated; the other arguments are access and share
    // flags and null optionals for a console device.
    let raw: HANDLE = unsafe {
        FileSystem::CreateFileW(
            name.as_ptr(),
            GENERIC_READ | GENERIC_WRITE,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            ptr::null(),
            OPEN_EXISTING,
            0,
            ptr::null_mut(),
        )
    };
    assert_ne!(raw, INVALID_HANDLE_VALUE, "open CONIN$");
    // SAFETY: CreateFileW transferred one valid owned handle.
    let input = unsafe { OwnedHandle::from_raw_handle(raw) };
    let mut mode = 0;
    // SAFETY: input is open and mode is writable for this call.
    check(
        unsafe { System::Console::GetConsoleMode(input.as_raw_handle(), &mut mode) },
        "GetConsoleMode",
    );
    mode
}

/// Publishes a value under a name the parent polls for.
fn publish(path: &str, mode: u32) {
    let part = format!("{path}.part");
    fs::write(&part, mode.to_string()).unwrap();
    fs::rename(&part, path).unwrap();
}

/// The helper role: attached only to the console of `PID`.
fn observe(out: &str) {
    let pid: u32 = std::env::var(PID).unwrap().parse().unwrap();
    let action = std::env::var(ACTION).unwrap();
    // SAFETY: a separate helper process; only its own console association
    // changes.
    unsafe { System::Console::FreeConsole() };
    // SAFETY: pid is a live child whose console the parent owns.
    check(
        unsafe { System::Console::AttachConsole(pid) },
        "AttachConsole",
    );
    if action == "hidden" {
        // SAFETY: a synchronize-only handle to the live child.
        let raw = unsafe { Threading::OpenProcess(0x0010_0000, 0, pid) };
        assert!(!raw.is_null(), "OpenProcess");
        // SAFETY: OpenProcess transferred one owned handle.
        let target = unsafe { OwnedHandle::from_raw_handle(raw) };
        let deadline = Instant::now() + Duration::from_secs(20);
        let hidden = loop {
            let mode = console_mode();
            if mode & ENABLE_ECHO_INPUT == 0 {
                break mode;
            }
            assert!(Instant::now() < deadline, "echo stayed on");
            std::thread::sleep(Duration::from_millis(5));
        };
        publish(&format!("{out}.during"), hidden);
        // SAFETY: the handle is owned by this function.
        let waited = unsafe { Threading::WaitForSingleObject(target.as_raw_handle(), 30_000) };
        assert_eq!(waited, WAIT_OBJECT_0);
    }
    publish(out, console_mode());
    // SAFETY: only this helper's console association changes.
    check(unsafe { System::Console::FreeConsole() }, "FreeConsole");
}

fn helper(process: &ConsoleProcess, action: &str, out: &std::path::Path) -> std::process::Child {
    let module = module_path!().split_once("::").unwrap().1;
    Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            &format!("{module}::fv_console_password_entry_hides_and_restores"),
            "--nocapture",
            "--test-threads=1",
        ])
        .env(OUT, out)
        .env(PID, process.process.pid.to_string())
        .env(ACTION, action)
        // A new group also ignores the Ctrl+C that the child raises.
        .creation_flags(DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .unwrap()
}

fn read_mode(path: &std::path::Path, child: &mut std::process::Child) -> u32 {
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        if let Ok(text) = fs::read_to_string(path) {
            return text.parse().unwrap();
        }
        if let Some(status) = child.try_wait().unwrap() {
            assert!(
                path.exists(),
                "console helper ended without a result: {status}"
            );
        }
        assert!(Instant::now() < deadline, "no console mode from the helper");
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn admin(fixture: &Fixture, command: &str) -> ConsoleProcess {
    ConsoleProcess::spawn(
        &[
            OsStr::new("admin"),
            OsStr::new(command),
            OsStr::new(if command == "add" { "bob" } else { "alice" }),
            OsStr::new("--config"),
            fixture.config.as_os_str(),
        ],
        false,
    )
}

struct Rng(u64);

impl Rng {
    fn below(&mut self, bound: usize) -> usize {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        ((z ^ (z >> 31)) % bound as u64) as usize
    }

    /// A password that no prompt or diagnostic can contain by chance.
    fn canary(&mut self) -> String {
        const CHARS: &[u8] = b"QXZJKVWqxzjkvw0123456789";
        (0..16 + self.below(12))
            .map(|_| char::from(CHARS[self.below(CHARS.len())]))
            .collect()
    }
}

#[derive(Clone, Copy, Debug)]
enum Entry {
    InterruptEmpty,
    InterruptTyping,
    InterruptConfirming,
    EndOfInput,
    TooShort,
    Mismatch,
    Saved,
}

#[test]
fn fv_console_password_entry_hides_and_restores() {
    if let Ok(out) = std::env::var(OUT) {
        observe(&out);
        return;
    }
    let fixture = Fixture::new("fv-console-hidden", 1);
    let accounts: PathBuf = fixture.config.with_file_name("admin-accounts.toml");
    let out = fixture.config.with_file_name("console-mode");

    // The console as it is while nothing is being hidden.
    let mut terminal = admin(&fixture, "remove");
    terminal.wait_for("[y/N]");
    let mut child = helper(&terminal, "mode", &out);
    let normal = read_mode(&out, &mut child);
    assert!(child.wait().unwrap().success());
    terminal.send(b"n\r");
    assert_eq!(crate::wait_exit(&mut terminal).0, 1);
    fs::remove_file(&out).unwrap();
    assert_ne!(normal & ENABLE_ECHO_INPUT, 0, "reference mode {normal:#x}");

    let entries = [
        Entry::InterruptEmpty,
        Entry::InterruptTyping,
        Entry::InterruptConfirming,
        Entry::EndOfInput,
        Entry::TooShort,
        Entry::Mismatch,
        Entry::Saved,
    ];
    let mut rng = Rng(0x0210_0001);
    let rounds = if crate::fv::extended() { 4 } else { 1 };
    for (round, command) in (0..rounds).flat_map(|n| [(n, "passwd"), (n, "add")]) {
        let original = fs::read(&accounts).unwrap();
        for entry in entries {
            let password = rng.canary();
            let other = rng.canary();
            let partial = format!("{}\x03", &password[..1 + rng.below(password.len())]);
            let line = |text: &str| format!("{text}\r");
            let (inputs, code): (Vec<String>, Option<&str>) = match entry {
                Entry::InterruptEmpty => (vec!["\x03".into()], Some("input_canceled")),
                Entry::InterruptTyping => (vec![partial], Some("input_canceled")),
                Entry::InterruptConfirming => {
                    (vec![line(&password), partial], Some("input_canceled"))
                }
                Entry::EndOfInput => (vec!["\x04".into()], Some("input_canceled")),
                Entry::TooShort => (vec![line(&password[..11])], Some("password_invalid")),
                Entry::Mismatch => (
                    vec![line(&password), line(&other)],
                    Some("password_mismatch"),
                ),
                Entry::Saved => (vec![line(&password), line(&password)], None),
            };
            let before = fs::read(&accounts).unwrap();
            let mut terminal = admin(&fixture, command);
            let mut observed = None;
            for (index, input) in inputs.iter().enumerate() {
                let prompt = match (index, command) {
                    (0, "add") => "비밀번호:",
                    (0, _) => "새 비밀번호:",
                    _ => "비밀번호 확인:",
                };
                terminal.wait_for(prompt);
                if index + 1 == inputs.len() {
                    // Stays attached until the command ended.
                    let mut child = helper(&terminal, "hidden", &out);
                    let during_path = PathBuf::from(format!("{}.during", out.display()));
                    let mode = read_mode(&during_path, &mut child);
                    observed = Some((child, mode, during_path));
                } else {
                    terminal.helper("hidden");
                }
                terminal.send(input.as_bytes());
            }
            let (mut child, hidden, during_path) = observed.unwrap();
            let after = read_mode(&out, &mut child);
            assert!(child.wait().unwrap().success());
            fs::remove_file(&out).unwrap();
            fs::remove_file(&during_path).unwrap();
            let (status, raw) = crate::wait_exit(&mut terminal);
            let text = log_reopen::plain(&raw);

            assert_eq!(hidden & ENABLE_ECHO_INPUT, 0, "{entry:?}");
            assert_eq!(after, normal, "{entry:?}: mode not restored");
            for secret in [&password[..8], &other[..8]] {
                assert!(
                    !raw.contains(secret) && !text.contains(secret),
                    "{entry:?} round {round}: typed text is visible: {text}"
                );
            }
            match code {
                Some(code) => {
                    assert_eq!(status, 1, "{entry:?}: {text}");
                    assert!(
                        text.contains(&format!("error[{code}]")),
                        "{entry:?}: {text}"
                    );
                    assert_eq!(fs::read(&accounts).unwrap(), before, "{entry:?}");
                }
                None => {
                    assert_eq!(status, 0, "{entry:?}: {text}");
                    let saved = fs::read_to_string(&accounts).unwrap();
                    assert!(!saved.contains(&password));
                    assert_ne!(saved.as_bytes(), before);
                }
            }
            match entry {
                Entry::InterruptTyping | Entry::InterruptConfirming => crate::fv::hit("210 210/B1"),
                _ => crate::fv::hit("210"),
            }
        }
        // The successful add was last. Each new round needs bob absent.
        if command == "add" {
            fs::write(&accounts, original).unwrap();
        }
    }
}
