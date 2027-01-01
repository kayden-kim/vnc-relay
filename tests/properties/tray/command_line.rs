// attach: crates/tray/src/rules.rs
use super::*;
use std::os::windows::process::CommandExt as _;
use std::process::Command;

const CHILD: &str = "FV_TRAY_ARGV_CHILD";
const SENTINEL: &str = "fv-argv-sentinel";

struct Rng(u64);
impl Rng {
    fn below(&mut self, limit: usize) -> usize {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        ((z ^ (z >> 31)) % limit as u64) as usize
    }
    fn pick<'a>(&mut self, values: &[&'a str]) -> &'a str {
        values[self.below(values.len())]
    }
}

/// The encoder that inverts the CRT argument rules.
fn quote(argument: &str, force: bool) -> String {
    if !force && !argument.is_empty() && !argument.contains([' ', '\t', '"']) {
        return argument.to_owned();
    }
    let mut out = String::from("\"");
    let mut slashes = 0;
    for c in argument.chars() {
        if c == '\\' {
            slashes += 1;
            continue;
        }
        let emitted = if c == '"' { slashes * 2 + 1 } else { slashes };
        out.extend(std::iter::repeat_n('\\', emitted));
        out.push(c);
        slashes = 0;
    }
    out.extend(std::iter::repeat_n('\\', slashes * 2));
    out.push('"');
    out
}

fn value(rng: &mut Rng) -> String {
    match rng.below(10) {
        0 => String::new(),
        1 => rng.pick(&["--x", "--config", "--config=a"]).to_owned(),
        _ => {
            let mut path = rng
                .pick(&[r"C:\", r"D:\Relay Data\", r"\\host\share\", "", r".\"])
                .to_owned();
            for _ in 0..=rng.below(3) {
                path.push_str(rng.pick(&[
                    "relay",
                    "a b",
                    "tab\there",
                    "설정",
                    "x=y",
                    "-",
                    "q\"q",
                    r"s\\",
                    r#"e\""#,
                ]));
                path.push_str(rng.pick(&[r"\", "", ".toml"]));
            }
            path
        }
    }
}

#[test]
fn fv_tray_config_path_encoded_commands() {
    let cases = if crate::fv::extended() { 40_000 } else { 4_000 };
    let mut rng = Rng(394);
    for case in 0..cases {
        let exe = rng.pick(&[
            r"C:\Program Files\VNC Relay\vnc-relay.exe",
            "vnc-relay.exe",
            // The first token is never read as an option.
            r"--config=C:\decoy.toml",
        ]);
        let mut arguments: Vec<Vec<String>> = (0..rng.below(4))
            .map(|_| {
                vec![
                    rng.pick(&[
                        "service",
                        "run",
                        "--configfile=a",
                        "--config-dir",
                        "-config",
                        "--Config",
                        "--conf",
                        "x --config y",
                        r"C:\other.toml",
                        "",
                    ])
                    .to_owned(),
                ]
            })
            .collect();
        let occurrences = [0, 1, 1, 1, 1, 2, 3][rng.below(7)];
        let mut values = Vec::new();
        for _ in 0..occurrences {
            let value = value(&mut rng);
            let at = rng.below(arguments.len() + 1);
            let option = if rng.below(2) == 0 {
                vec!["--config".to_owned(), value.clone()]
            } else {
                vec![format!("--config={value}")]
            };
            arguments.insert(at, option);
            values.push(value);
        }
        let dangling = rng.below(8) == 0;
        if dangling {
            arguments.push(vec!["--config".to_owned()]);
        }
        let flat: Vec<String> = arguments.into_iter().flatten().collect();
        let mut command = quote(exe, false);
        for argument in &flat {
            command.push_str(rng.pick(&[" ", "  ", "\t", " \t "]));
            match argument.strip_prefix("--config=") {
                // Both `"--config=v"` and `--config="v"` are legal spellings.
                Some(value) if rng.below(2) == 0 => {
                    command.push_str("--config=");
                    command.push_str(&quote(value, true));
                }
                _ => command.push_str(&quote(argument, rng.below(4) == 0)),
            }
        }
        command.push_str(rng.pick(&["", " ", "\t"]));
        let mut expected_tokens = vec![exe.to_owned()];
        expected_tokens.extend(flat.iter().cloned());
        assert_eq!(
            split_command(&command),
            expected_tokens,
            "case {case}: {command:?}"
        );
        let expected = match values.as_slice() {
            [only] if !dangling && !only.is_empty() && !only.starts_with("--") => {
                Some(only.as_str())
            }
            _ => None,
        };
        let actual = config_path(&command);
        // Compare spellings: path equality would ignore a trailing backslash.
        assert_eq!(
            actual.as_ref().map(|path| path.as_os_str()),
            expected.map(std::ffi::OsStr::new),
            "case {case}: {command:?}"
        );
        crate::fv::hit("394");
    }
}

/// Run in the launched process: reports the arguments it received.
fn report_arguments() {
    let mut line = String::from("FV-ARGV:");
    for argument in std::env::args().skip_while(|a| a != SENTINEL).skip(1) {
        for byte in argument.bytes() {
            line.push_str(&format!("{byte:02x}"));
        }
        line.push(';');
    }
    println!("{line}");
}

/// The service is a Rust program, so the arguments it receives are what the
/// standard library parses from the same raw command line.
#[test]
fn fv_tray_config_path_matches_the_launched_process() {
    if std::env::var_os(CHILD).is_some() {
        return report_arguments();
    }
    let cases = if crate::fv::extended() { 1_500 } else { 150 };
    let module = module_path!();
    let module = module.split_once("::").map_or(module, |(_, rest)| rest);
    let child = format!("{module}::fv_tray_config_path_matches_the_launched_process");
    let executable = std::env::current_exe().expect("test executable");
    let mut rng = Rng(3940);
    for case in 0..cases {
        let mut raw = String::new();
        if rng.below(2) == 0 {
            raw.push_str(rng.pick(&["--config ", "--config=", "\"--config\" ", "--con\"fig\" "]));
        }
        for _ in 0..rng.below(16) {
            raw.push_str(rng.pick(&[
                "\"",
                "\"",
                "\"\"",
                "\\",
                "\\",
                " ",
                " ",
                "\t",
                "a",
                "é",
                "=",
                "-",
                " --config ",
                " --config=",
            ]));
        }
        let output = Command::new(&executable)
            .arg(&child)
            .args(["--exact", "--nocapture", "--test-threads=1", "--", SENTINEL])
            .raw_arg(&raw)
            .env(CHILD, "1")
            .output()
            .expect("argv child");
        assert!(output.status.success(), "case {case}: {raw:?}");
        let text = String::from_utf8_lossy(&output.stdout);
        let encoded = text
            .split_once("FV-ARGV:")
            .and_then(|(_, rest)| rest.lines().next())
            .expect("argv report");
        let arguments: Vec<String> = encoded
            .split_terminator(';')
            .map(|hex| {
                let bytes = (0..hex.len())
                    .step_by(2)
                    .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).expect("hex"))
                    .collect();
                String::from_utf8(bytes).expect("utf-8 argument")
            })
            .collect();
        let command = format!("x {raw}");
        assert_eq!(
            split_command(&command)[1..],
            arguments[..],
            "case {case}: {raw:?}"
        );
        let mut found = Vec::new();
        for (index, argument) in arguments.iter().enumerate() {
            if argument == "--config" {
                found.push(arguments.get(index + 1).map(String::as_str));
            } else if let Some(value) = argument.strip_prefix("--config=") {
                found.push(Some(value));
            }
        }
        let expected = match found.as_slice() {
            [Some(only)] if !only.is_empty() && !only.starts_with("--") => Some(*only),
            _ => None,
        };
        assert_eq!(
            config_path(&command).as_ref().map(|path| path.as_os_str()),
            expected.map(std::ffi::OsStr::new),
            "case {case}: {raw:?}"
        );
        crate::fv::hit("394");
    }
}

#[test]
fn fv_tray_pending_answers_only_performed_requests() {
    let cases = if crate::fv::extended() { 40_000 } else { 4_000 };
    let mut rng = Rng(386);
    for case in 0..cases {
        let generation = |rng: &mut Rng| (rng.below(3) > 0).then(|| rng.below(6) as u64 + 1);
        let service = generation(&mut rng);
        let sign_in = generation(&mut rng);
        let handled = rng.below(8) as u64;
        let mut pending = Pending { service, sign_in };
        pending.answer(handled);
        let service = service.filter(|sent| *sent > handled);
        let sign_in = sign_in.filter(|sent| *sent > handled);
        assert_eq!(
            (pending.service, pending.sign_in),
            (service, sign_in),
            "case {case}"
        );
        let bits = rng.below(64);
        let bit = |n: usize| bits & (1 << n) != 0;
        let before = Enabled {
            start: bit(0),
            stop: bit(1),
            dashboard: bit(2),
            log: bit(3),
            config: bit(4),
            sign_in: bit(5),
        };
        let expected = Enabled {
            start: before.start && service.is_none(),
            stop: before.stop && service.is_none(),
            sign_in: before.sign_in && sign_in.is_none(),
            ..before
        };
        assert_eq!(pending.gate(before), expected, "case {case}");
        crate::fv::hit("386");
    }
}
