// attach: crates/tray/src/worker.rs
use super::*;
use std::net::{Shutdown, TcpListener};
use std::sync::atomic::{AtomicU64, Ordering};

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

fn listen() -> TcpListener {
    with_ephemeral_port(|| TcpListener::bind("127.0.0.1:0")).expect("listener")
}

/// Answers one request with `chunks`, each after `pause`, and returns the request.
fn serve(
    chunks: Vec<Vec<u8>>,
    pause: Duration,
    close_after: bool,
) -> (SocketAddr, thread::JoinHandle<Vec<u8>>) {
    let listener = listen();
    let address = listener.local_addr().expect("address");
    listener.set_nonblocking(true).expect("nonblocking");
    let server = thread::spawn(move || {
        let deadline = Instant::now() + Duration::from_secs(5);
        let mut stream = loop {
            match listener.accept() {
                Ok((stream, _)) => break stream,
                Err(error)
                    if error.kind() == io::ErrorKind::WouldBlock && Instant::now() < deadline =>
                {
                    thread::sleep(Duration::from_millis(1));
                }
                Err(error) => panic!("no probe connection: {error}"),
            }
        };
        stream.set_nonblocking(false).expect("blocking");
        stream
            .set_read_timeout(Some(Duration::from_secs(5)))
            .expect("timeout");
        let mut request = Vec::new();
        let mut buffer = [0; 256];
        while !request.ends_with(b"\r\n\r\n") {
            match stream.read(&mut buffer) {
                Ok(0) | Err(_) => break,
                Ok(count) => request.extend_from_slice(&buffer[..count]),
            }
        }
        for chunk in chunks {
            thread::sleep(pause);
            // The probe may already have decided and left.
            if stream.write_all(&chunk).is_err() {
                break;
            }
        }
        if close_after {
            let _ = stream.shutdown(Shutdown::Write);
        }
        while matches!(stream.read(&mut buffer), Ok(count) if count > 0) {}
        request
    });
    (address, server)
}

#[test]
fn fv_tray_readyz_needs_a_complete_200_line() {
    let cases = if crate::fv::extended() { 1_500 } else { 200 };
    let mut rng = Rng(391);
    for case in 0..cases {
        let good_version = rng.below(4) != 0;
        let version = if good_version {
            rng.pick(&["HTTP/1.1", "HTTP/1.0"])
        } else {
            rng.pick(&[
                "HTTP/2",
                "HTTP/1.2",
                "http/1.1",
                "HTTP/1.10",
                "XHTTP/1.1",
                "HTTP",
                "200",
            ])
        };
        let good_code = rng.below(3) != 0;
        let code = if good_code {
            "200"
        } else {
            rng.pick(&[
                "201", "204", "503", "500", "2000", "20", "200x", "x200", "0200",
            ])
        };
        let separator = rng.pick(&[" ", " ", "  ", "\t"]);
        let mut line = format!("{version}{separator}{code}");
        line.push_str(rng.pick(&["", " OK", " 200", " Service Unavailable"]));
        let end = rng.pick(&["\r\n", "\n"]);
        // The accepted status line is at most 128 bytes including its LF.
        if rng.below(4) == 0 {
            let length = 126 + rng.below(5);
            if line.len() + 1 + end.len() <= length {
                line.push(' ');
                while line.len() + end.len() < length {
                    line.push('a');
                }
            }
        }
        let complete = rng.below(5) != 0;
        if complete {
            line.push_str(end);
        }
        let fits = line.len() <= 128;
        let expected = good_version && good_code && complete && fits;
        if complete && rng.below(2) == 0 {
            line.push_str("Content-Length: 200\r\n\r\nHTTP/1.1 200 OK\r\n");
        }
        let mut bytes = if rng.below(20) == 0 {
            Vec::new()
        } else {
            line.clone().into_bytes()
        };
        let expected = expected && !bytes.is_empty();
        let mut chunks = Vec::new();
        while !bytes.is_empty() {
            let rest = bytes.split_off((1 + rng.below(40)).min(bytes.len()));
            chunks.push(std::mem::replace(&mut bytes, rest));
        }
        let (address, server) = serve(chunks, Duration::ZERO, true);
        // A wildcard listener address is probed on loopback.
        let mut configured = address;
        if rng.below(2) == 0 {
            configured.set_ip([0, 0, 0, 0].into());
        }
        let actual = readyz(configured);
        let request = server.join().expect("server");
        assert_eq!(actual, expected, "case {case}: {line:?}");
        let request = String::from_utf8(request).expect("ascii request");
        assert!(
            request.starts_with("GET /readyz HTTP/1.1\r\n"),
            "{request:?}"
        );
        assert!(
            request.contains(&format!("\r\nHost: {address}\r\n")),
            "{request:?}"
        );
        crate::fv::hit("391");
    }
}

#[test]
fn fv_tray_readyz_deadline_covers_the_whole_probe() {
    let line = b"HTTP/1.1 200 OK\r\n";
    let bytes: Vec<Vec<u8>> = line.iter().map(|byte| vec![*byte]).collect();
    let pieces: Vec<Vec<u8>> = line.chunks(3).map(<[u8]>::to_vec).collect();
    // Every gap is well under one second; only the sum decides. Cases that must
    // pass keep most of the second spare for a loaded machine.
    for (chunks, pause, expected) in [
        (vec![line.to_vec()], 200, true),
        (pieces, 20, true),
        (bytes, 150, false),
        (vec![line[..8].to_vec(), line[8..].to_vec()], 700, false),
        (vec![line.to_vec()], 1_400, false),
        // Connected, but no complete line and no close.
        (vec![line[..12].to_vec()], 0, false),
    ] {
        let count = chunks.len();
        let (address, server) = serve(chunks, Duration::from_millis(pause), false);
        let started = Instant::now();
        assert_eq!(
            readyz(address),
            expected,
            "{count} chunks, {pause} ms apart"
        );
        assert!(
            started.elapsed() < Duration::from_millis(2_500),
            "{count} chunks, {pause} ms apart: {:?}",
            started.elapsed()
        );
        server.join().expect("server");
        crate::fv::hit("391");
    }
}

#[test]
fn fv_tray_readyz_refused_connection_is_not_ready() {
    let listener = listen();
    let address = listener.local_addr().expect("address");
    drop(listener);
    assert!(!readyz(address));
    crate::fv::hit("391");
}

#[test]
fn fv_tray_config_is_readable_only_when_it_parses() {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let cases = if crate::fv::extended() { 600 } else { 80 };
    let directory = std::env::temp_dir().join(format!(
        "fv-tray-config-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    fs::create_dir_all(&directory).expect("temporary directory");
    let mut rng = Rng(3910);
    for case in 0..cases {
        let path = directory.join(format!("relay-{case}.toml"));
        let status = 20_000 + rng.below(1_000) as u16;
        let output = rng.pick(&["relay.log", "stdout"]);
        let valid = format!(
            "[admin]\naccounts_file = 'accounts.toml'\n[management]\nlisten = '127.0.0.1:18001'\n\
             [status]\nlisten = '127.0.0.1:{status}'\n[relay.tcp_viewer]\nenabled = true\n\
             listen = '127.0.0.1:18002'\nallow = ['127.0.0.1']\n[log]\noutput = '{output}'\n"
        );
        let expected = match rng.below(7) {
            0 => Err(Some(Reason::NotFound)),
            1 => {
                fs::write(&path, b"\xff\xfe[admin]").expect("config");
                Err(Some(Reason::Invalid))
            }
            2 => {
                let broken = match rng.below(4) {
                    0 => valid[..valid.len() - 2].to_owned(),
                    1 => format!("{valid}unknown_key = 1\n"),
                    2 => valid.replace("accounts_file = 'accounts.toml'\n", ""),
                    _ => valid.replace(&format!("127.0.0.1:{status}"), "nowhere"),
                };
                fs::write(&path, broken).expect("config");
                Err(Some(Reason::Invalid))
            }
            3 => {
                fs::create_dir(&path).expect("directory in place of the file");
                // The OS decides which cause reading a directory reports.
                Err(None)
            }
            _ => {
                fs::write(&path, &valid).expect("config");
                Ok(())
            }
        };
        match (read_config(&path), expected) {
            (Ok(config), Ok(())) => {
                assert_eq!(config.status, SocketAddr::from(([127, 0, 0, 1], status)));
                assert_eq!(
                    config.log,
                    (output == "relay.log").then(|| directory.join("relay.log")),
                    "case {case}"
                );
            }
            (Err(actual), Err(expected)) => {
                assert!(
                    expected.is_none_or(|expected| expected == actual),
                    "case {case}"
                );
            }
            (actual, _) => panic!("case {case}: readable = {}", actual.is_ok()),
        }
        crate::fv::hit("391");
    }
    fs::remove_dir_all(directory).expect("remove temporary directory");
}
