// attach: tests/serve.rs
//! FV-198 on the served binary: exhausting the relay budget L leaves the
//! status and management budget Lm usable, and the reverse.
use super::*;

/// Retries `attempt` while the probes of `wait_listening` still hold places.
fn admitted(what: &str, mut attempt: impl FnMut() -> Option<TcpStream>) -> TcpStream {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        if let Some(stream) = attempt() {
            return stream;
        }
        assert!(Instant::now() < deadline, "{what} never admitted");
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn open(port: u16) -> TcpStream {
    let stream = TcpStream::connect(("127.0.0.1", port))
        .unwrap_or_else(|error| panic!("connect {port}: {error}"));
    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap_or_else(|error| panic!("timeout: {error}"));
    stream
}

fn viewer(port: u16) -> Option<TcpStream> {
    let mut stream = open(port);
    let mut greeting = [0; 12];
    stream.read_exact(&mut greeting).ok()?;
    assert_eq!(&greeting, b"RFB 000.000\n");
    Some(stream)
}

/// One request on a connection that stays open and so keeps its Lm place.
fn request(port: u16, path: &str, status: &str) -> Option<TcpStream> {
    let mut stream = open(port);
    stream
        .write_all(format!("GET {path} HTTP/1.1\r\nHost: localhost\r\n\r\n").as_bytes())
        .ok()?;
    let mut head = Vec::new();
    let mut byte = [0];
    while !head.ends_with(b"\r\n\r\n") {
        match stream.read(&mut byte) {
            Ok(1) => head.push(byte[0]),
            _ => return None,
        }
    }
    let head = String::from_utf8_lossy(&head);
    assert!(head.starts_with(status), "{head}");
    Some(stream)
}

fn refused(port: u16) {
    let mut stream = open(port);
    let mut byte = [0];
    match stream.read(&mut byte) {
        Ok(0) => {}
        Err(error) if error.kind() == ErrorKind::ConnectionReset => {}
        other => panic!("port {port} admitted beyond its limit: {other:?}"),
    }
}

#[test]
fn fv_network_relay_and_admin_budgets_do_not_block_each_other() {
    let cases: &[(u32, u32)] = if crate::fv::extended() {
        &[
            (2, 1),
            (2, 2),
            (2, 3),
            (3, 1),
            (3, 2),
            (3, 3),
            (4, 1),
            (4, 2),
        ]
    } else {
        &[(2, 1), (3, 2)]
    };
    for (round, &(relay_limit, admin_limit)) in cases.iter().enumerate() {
        let _lock = lock_ports();
        let ports = Ports::free();
        let config = format!(
            "{}\n[limits]\nrelay_connections = {relay_limit}\nwaiting = 1\nadmin_connections = {admin_limit}\n",
            config_text(ports)
        );
        let path = setup_with(&format!("fv-budgets-{round}"), &config);
        let mut child = Guard(Some(spawn(&path)));
        wait_listening(child.child(), ports);

        let mut relays: Vec<_> = (0..relay_limit)
            .map(|_| admitted("viewer", || viewer(ports.tcp_viewer)))
            .collect();
        refused(ports.tcp_viewer);
        // L is exhausted: Lm places are all free, starting with the first.
        let admins: Vec<_> = (0..admin_limit)
            .map(|index| {
                if (index as usize + round) % 2 == 0 {
                    admitted("status", || {
                        request(ports.status, "/readyz", "HTTP/1.1 200 ")
                    })
                } else {
                    admitted("management", || {
                        request(ports.management, "/api/v1/summary", "HTTP/1.1 401 ")
                    })
                }
            })
            .collect();
        refused(ports.status);
        refused(ports.management);
        refused(ports.tcp_viewer);
        // Lm is exhausted: a freed relay place is still usable.
        drop(relays.pop());
        relays.push(admitted("viewer again", || viewer(ports.tcp_viewer)));
        crate::fv::hit("198 198/B1");

        drop((relays, admins, child));
        let _ = std::fs::remove_dir_all(path.parent().unwrap_or_else(|| panic!("directory")));
    }
}
