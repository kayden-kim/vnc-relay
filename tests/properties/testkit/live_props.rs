// attach: crates/testkit/src/live.rs
//! FV-407, FV-408. The real `Server::start_transformed` runs in a child test
//! process whose serve binary is a fixture that follows one step per attempt.

use super::*;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;

/// Step letters come from the fixture directory name:
/// B bind failure with a log line, b bind failure without log, N exit 4 for
/// another reason, O bind message with exit 1, E exit 1, Z exit 0,
/// R ready, W ready after three 503 replies.
const FAKE_SERVE: &str = r#"
use std::io::{Read, Write};
fn append(path: &std::path::Path, line: String) {
    std::fs::OpenOptions::new().create(true).append(true).open(path).unwrap()
        .write_all(line.as_bytes()).unwrap();
}
fn main() {
    let config = std::path::PathBuf::from(std::env::args().nth(3).unwrap());
    let dir = config.parent().unwrap();
    let name = dir.file_name().unwrap().to_string_lossy().into_owned();
    let plan: Vec<char> = name.rsplit("-fv-").next().unwrap().chars().collect();
    let record = std::path::PathBuf::from(std::env::var_os("FV_TESTKIT_SERVE_CHILD").unwrap())
        .join("attempts");
    let attempt = std::fs::read_to_string(&record).map_or(0, |t| t.lines().count());
    let text = std::fs::read_to_string(&config).unwrap();
    let ports: Vec<&str> = text
        .lines()
        .filter_map(|line| line.strip_prefix("listen = \"127.0.0.1:"))
        .map(|line| line.trim_end_matches('"'))
        .collect();
    append(&record, format!("{}\n", ports.join(" ")));
    let step = plan[attempt.min(plan.len() - 1)];
    if step != 'b' {
        append(
            &dir.join("events.jsonl"),
            format!("{{\"event\":\"server_ready\",\"reason\":\"fv_attempt_{attempt}\"}}\n"),
        );
    }
    match step {
        'B' | 'b' => {
            eprintln!("error[listener_bind_failed] key=status.listen: in use");
            std::process::exit(4);
        }
        'N' => {
            eprintln!("error[config_invalid] key=status.listen: invalid");
            std::process::exit(4);
        }
        'O' => {
            eprintln!("error[listener_bind_failed] key=status.listen: in use");
            std::process::exit(1);
        }
        'E' => {
            eprintln!("error[internal] stopped");
            std::process::exit(1);
        }
        'Z' => std::process::exit(0),
        _ => {}
    }
    std::thread::spawn(|| {
        std::thread::sleep(std::time::Duration::from_secs(120));
        std::process::exit(9);
    });
    let listener = std::net::TcpListener::bind(format!("127.0.0.1:{}", ports[1])).unwrap();
    let mut refusals = if step == 'W' { 3 } else { 0 };
    for stream in listener.incoming() {
        let mut stream = stream.unwrap();
        let mut head = Vec::new();
        let mut byte = [0];
        while !head.ends_with(b"\r\n\r\n") && matches!(stream.read(&mut byte), Ok(1)) {
            head.push(byte[0]);
        }
        let status = if refusals > 0 { "503 Wait" } else { "200 OK" };
        refusals -= i32::from(refusals > 0);
        let _ = write!(stream, "HTTP/1.1 {status}\r\nContent-Length: 0\r\n\r\n");
    }
}
"#;

fn compile(dir: &Path, source: &str) -> PathBuf {
    let input = dir.join("fake.rs");
    must(fs::write(&input, source));
    let output = dir.join(format!("fake{}", std::env::consts::EXE_SUFFIX));
    let built = must(
        Command::new(std::env::var_os("RUSTC").unwrap_or_else(|| "rustc".into()))
            .arg("--edition=2024")
            .arg("-o")
            .arg(&output)
            .arg(&input)
            .output(),
    );
    assert!(
        built.status.success(),
        "fixture build failed: {}",
        String::from_utf8_lossy(&built.stderr)
    );
    output
}

fn next(state: &mut u64) -> u64 {
    *state = state.wrapping_add(0x9e37_79b9_7f4a_7c15);
    let mut z = *state;
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z ^ (z >> 31)
}

fn attempt_reasons(events: &[Value]) -> Vec<String> {
    events
        .iter()
        .filter_map(|event| event["reason"].as_str().map(str::to_owned))
        .collect()
}

/// Child test process. Each passed plan appends one line to `passed`.
fn run_plans(out: &Path) {
    let rounds = if crate::fv::extended() { 6 } else { 1 };
    let mut state = 0x0407;
    for _ in 0..rounds {
        for retriable in 0..=4_usize {
            for terminal in ['N', 'O', 'E', 'Z', 'R', 'W'] {
                let mut plan: String = (0..retriable)
                    .map(|_| if next(&mut state) & 1 == 0 { 'B' } else { 'b' })
                    .collect();
                plan.push(terminal);
                let _ = fs::remove_file(out.join("attempts"));
                let outcome = catch_unwind(AssertUnwindSafe(|| {
                    Server::start_transformed(
                        &format!("fv-{plan}"),
                        None,
                        false,
                        "",
                        |config, _| config,
                    )
                }));
                let record = must(fs::read_to_string(out.join("attempts")));
                let ports: Vec<Vec<u16>> = record
                    .lines()
                    .map(|line| line.split(' ').map(|port| must(port.parse())).collect())
                    .collect();
                let attempts = (retriable + 1).min(3);
                assert_eq!(ports.len(), attempts, "spawns for plan {plan}");
                for pair in ports.windows(2) {
                    assert!(
                        pair[1].iter().all(|port| !pair[0].contains(port)),
                        "retry kept a port: {pair:?}"
                    );
                }
                let ready = retriable < 3 && matches!(terminal, 'R' | 'W');
                match outcome {
                    Ok(server) => {
                        assert!(ready, "plan {plan} reported a ready server");
                        let used = [&server.ports[..], &[server.ws_port]].concat();
                        assert_eq!(used, ports[attempts - 1], "server ports are stale");
                        let log = must(fs::read_to_string(server.dir().join("events.jsonl")));
                        let events: Vec<Value> = log
                            .lines()
                            .map(|line| must(serde_json::from_str(line)))
                            .collect();
                        let current = vec![format!("fv_attempt_{}", attempts - 1)];
                        assert_eq!(attempt_reasons(&events), current, "old log in {plan}");
                        let diagnostics = server.diagnostics();
                        let seen = diagnostics["backend_events"]
                            .as_array()
                            .unwrap_or_else(|| panic!("backend events missing"));
                        assert_eq!(attempt_reasons(seen), current, "old diagnostics in {plan}");
                    }
                    Err(payload) => {
                        let message = payload
                            .downcast_ref::<String>()
                            .cloned()
                            .unwrap_or_default();
                        assert!(!ready, "plan {plan} failed: {message}");
                        assert!(message.contains("serve exited"), "{plan}: {message}");
                    }
                }
                let mut passed = must(
                    fs::OpenOptions::new()
                        .create(true)
                        .append(true)
                        .open(out.join("passed")),
                );
                must(writeln!(
                    passed,
                    "{}",
                    if ready { "407 408" } else { "407" }
                ));
            }
        }
    }
}

#[test]
fn fv_testkit_serve_restarts_only_on_bind_failure() {
    if let Some(out) = std::env::var_os("FV_TESTKIT_SERVE_CHILD") {
        run_plans(Path::new(&out));
        return;
    }
    let dir = std::env::temp_dir().join(format!("fv-testkit-serve-{}", std::process::id()));
    must(fs::create_dir_all(&dir));
    let fake = compile(&dir, FAKE_SERVE);
    let run = must(
        Command::new(must(std::env::current_exe()))
            .args([
                "fv_testkit_serve_restarts_only_on_bind_failure",
                "--test-threads=1",
                "--nocapture",
            ])
            .env("FV_TESTKIT_SERVE_CHILD", &dir)
            .env("CARGO_BIN_EXE_vnc-relay", &fake)
            .output(),
    );
    let passed = fs::read_to_string(dir.join("passed")).unwrap_or_default();
    assert!(
        run.status.success(),
        "serve plans failed after {} cases: {}{}",
        passed.lines().count(),
        String::from_utf8_lossy(&run.stdout),
        String::from_utf8_lossy(&run.stderr)
    );
    assert_eq!(
        passed.lines().count(),
        if crate::fv::extended() { 180 } else { 30 }
    );
    for ids in passed.lines() {
        crate::fv::hit(ids);
    }
    let _ = fs::remove_dir_all(&dir);
}
