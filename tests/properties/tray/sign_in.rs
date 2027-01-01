// attach: crates/tray/src/worker.rs
//
// The registry is exercised only in a child process whose HKEY_CURRENT_USER is
// redirected to a private hive file, so the user's registry is never touched.
use super::*;
use windows_registry::CURRENT_USER;

const CHILD: &str = "FV_TRAY_HIVE";
const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const RUN_VALUE: &str = "vnc-relay-tray";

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

#[derive(Debug, Clone, PartialEq)]
enum Stored {
    Text(String),
    Number(u32),
}

fn stored() -> Option<Stored> {
    let key = CURRENT_USER.open(RUN_KEY).ok()?;
    match key.get_string(RUN_VALUE) {
        Ok(text) => Some(Stored::Text(text)),
        Err(_) => key.get_u32(RUN_VALUE).ok().map(Stored::Number),
    }
}

fn exercise(steps: usize) {
    let executables = [
        r"C:\Apps\VNC Relay\vnc-relay-tray.exe",
        r"D:\사용자 도구\vnc-relay-tray.exe",
        r"C:\a\vnc-relay-tray.exe",
    ];
    // Start-up reads never create the value or its key.
    for executable in executables {
        assert!(!registry::sign_in(Path::new(executable)));
        let _ = registry::language();
        assert!(CURRENT_USER.open(RUN_KEY).is_err());
        println!("FV-HIT:both");
    }
    // Turning off what was never on succeeds and leaves no value.
    let first = Path::new(executables[0]);
    assert_eq!(registry::set_sign_in(first, false), Ok(()));
    assert_eq!(stored(), None);
    println!("FV-HIT:write");
    let other = CURRENT_USER.create(RUN_KEY).expect("private Run key");
    other
        .set_string("other-app", "keep")
        .expect("neighbour value");

    let mut rng = Rng(389);
    let mut model: Option<Stored> = None;
    // Whether the model value points to each executable.
    let mut points_to: Option<usize> = None;
    let snapshot = Snapshot::initial();
    for step in 0..steps {
        let index = rng.below(executables.len());
        let executable = Path::new(executables[index]);
        let mut wrote = false;
        match rng.below(6) {
            // The user chooses on or off, directly or through the worker.
            0 | 1 => {
                let wanted = rng.below(2) == 0;
                let result = if rng.below(2) == 0 {
                    registry::set_sign_in(executable, wanted)
                } else {
                    perform(Action::SignIn(wanted), &snapshot, executable)
                };
                assert_eq!(result, Ok(()), "step {step}");
                model = wanted.then(|| Stored::Text(format!("\"{}\"", executables[index])));
                points_to = wanted.then_some(index);
                wrote = true;
            }
            // Someone else changes the value behind the tray's back.
            2 => {
                let key = CURRENT_USER.create(RUN_KEY).expect("private Run key");
                let exe = executables[index];
                let (value, target) = match rng.below(6) {
                    0 => (Some(Stored::Text(exe.to_owned())), Some(index)),
                    1 => (
                        Some(Stored::Text(format!("\"{}\"", exe.to_uppercase()))),
                        Some(index),
                    ),
                    2 => (Some(Stored::Text(format!("\"{exe}\" --x"))), None),
                    3 => (Some(Stored::Text(r#""C:\other.exe""#.into())), None),
                    4 => (Some(Stored::Number(rng.below(2) as u32)), None),
                    _ => (None, None),
                };
                match &value {
                    Some(Stored::Text(text)) => key.set_string(RUN_VALUE, text),
                    Some(Stored::Number(number)) => key.set_u32(RUN_VALUE, *number),
                    None => {
                        let _ = key.remove_value(RUN_VALUE);
                        Ok(())
                    }
                }
                .expect("external change");
                model = value;
                points_to = target;
            }
            // Other choices and every query leave the value alone.
            3 => {
                let chosen = [Action::Dashboard, Action::Log, Action::Config][rng.below(3)];
                assert_eq!(
                    perform(chosen, &snapshot, executable),
                    Err(Reason::NoConfig)
                );
            }
            _ => {
                let _ = registry::language();
                assert_eq!(
                    registry::sign_in(executable),
                    points_to == Some(index),
                    "step {step}: {model:?}"
                );
            }
        }
        assert_eq!(stored(), model, "step {step}");
        assert_eq!(
            registry::sign_in(executable),
            points_to == Some(index),
            "step {step}: check mark for {model:?}"
        );
        assert_eq!(stored(), model, "step {step}: a query wrote");
        assert_eq!(
            other.get_string("other-app").ok().as_deref(),
            Some("keep"),
            "step {step}"
        );
        println!("FV-HIT:{}", if wrote { "write" } else { "both" });
    }
}

/// Run in the second process, which owns the redirection.
fn exercise_private_hive(directory: &std::ffi::OsStr) {
    crate::fv_tray_instance::hive::redirect_current_user(&Path::new(directory).join("hive.dat"));
    // The real hive always has `Software`; the new private one must not. This
    // is checked before anything can write.
    assert!(
        CURRENT_USER.open("Software").is_err(),
        "HKEY_CURRENT_USER is not redirected"
    );
    let steps = std::env::var("FV_TRAY_STEPS")
        .ok()
        .and_then(|steps| steps.parse().ok())
        .expect("step count");
    println!();
    exercise(steps);
}

#[test]
fn fv_tray_run_value_follows_the_user_choice() {
    if let Some(directory) = std::env::var_os(CHILD) {
        return exercise_private_hive(&directory);
    }
    let directory = std::env::temp_dir().join(format!("fv-tray-hive-{}", std::process::id()));
    let _ = fs::remove_dir_all(&directory);
    fs::create_dir_all(&directory).expect("temporary directory");
    let steps = if crate::fv::extended() { 3_000 } else { 400 };
    let module = module_path!();
    let module = module.split_once("::").map_or(module, |(_, rest)| rest);
    let output = Command::new(std::env::current_exe().expect("test executable"))
        .arg(format!(
            "{module}::fv_tray_run_value_follows_the_user_choice"
        ))
        .args(["--exact", "--nocapture", "--test-threads=1"])
        .env(CHILD, &directory)
        .env("FV_TRAY_STEPS", steps.to_string())
        .output()
        .expect("child test process");
    let text = String::from_utf8_lossy(&output.stdout);
    for line in text.lines() {
        match line {
            "FV-HIT:write" => crate::fv::hit("389"),
            "FV-HIT:both" => crate::fv::hit("388 389"),
            _ => {}
        }
    }
    let errors = String::from_utf8_lossy(&output.stderr);
    fs::remove_dir_all(&directory).expect("remove private hive");
    assert!(output.status.success(), "{text}\n{errors}");
    assert!(text.contains("FV-HIT:"), "the child judged nothing: {text}");
}
