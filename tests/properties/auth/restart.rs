// attach: tests/management_session.rs
//! Real `serve` processes on loopback with temporary config and accounts: cookies of an
//! earlier process have no rights (FV-091), and no management answer carries relayed
//! bytes or credentials (FV-366).

use super::*;

const PATHS: [&str; 9] = [
    "/api/v1/session",
    "/api/v1/summary",
    "/api/v1/waiting",
    "/api/v1/sessions",
    "/api/v1/closed-sessions",
    "/api/v1/logs",
    "/api/v1/metrics",
    "/api/v1/sources",
    "/api/v1/config",
];

#[test]
fn fv_auth_cookies_of_an_earlier_process_are_refused() {
    let _guard = lock_ports();
    let dir = setup_dir("fv-auth-restart");
    write_accounts(&dir);
    let restarts = if crate::fv::extended() { 5 } else { 2 };
    let mut ports = free_ports();
    let mut server = Server::start(&dir, ports);
    let mut old: Vec<(String, String)> = Vec::new();
    for restart in 0..restarts {
        for index in 0..=restart % 3 + 1 {
            let (account, password) = if (restart + index) % 2 == 0 {
                (ALICE, ALICE_PASSWORD)
            } else {
                (BOB, BOB_PASSWORD)
            };
            let reply = login(ports[0], account, password);
            assert_eq!(reply.status, 200, "{}", reply.body);
            let pair = cookie_pair(&reply);
            assert_eq!(query(ports[0], &pair, "/api/v1/summary").status, 200);
            old.push((pair, field(&reply.body, "csrf_token").to_owned()));
        }
        server.stop();
        ports = free_ports();
        server = Server::start(&dir, ports);
        for (pair, csrf) in &old {
            for path in PATHS {
                assert_unauthenticated(&query(ports[0], pair, path));
            }
            assert_unauthenticated(&terminate(
                ports[0],
                pair,
                csrf,
                "ses_aaaaaaaaaaaaaaaaaaaaaaaaaa",
            ));
            crate::fv::hit("091");
        }
        let reply = login(ports[0], ALICE, ALICE_PASSWORD);
        assert_eq!(reply.status, 200, "{}", reply.body);
        let pair = cookie_pair(&reply);
        for path in PATHS {
            assert_eq!(query(ports[0], &pair, path).status, 200, "{path}");
        }
        for (stale, _) in &old {
            assert_unauthenticated(&query(ports[0], stale, "/api/v1/summary"));
        }
        crate::fv::hit("091 091/B1");
    }
    server.stop();
    let _ = fs::remove_dir_all(&dir);
}

/// Sends `bytes` through both directions of the relay and waits for their arrival.
fn relay_bytes(relay: &mut RelayPair, bytes: &[u8]) {
    let mut got = vec![0; bytes.len()];
    relay
        .viewer
        .write_all(bytes)
        .unwrap_or_else(|e| panic!("viewer write: {e}"));
    relay
        .target
        .read_exact(&mut got)
        .unwrap_or_else(|e| panic!("target read: {e}"));
    assert_eq!(got, bytes);
    relay
        .target
        .write_all(bytes)
        .unwrap_or_else(|e| panic!("target write: {e}"));
    relay
        .viewer
        .read_exact(&mut got)
        .unwrap_or_else(|e| panic!("viewer read: {e}"));
    assert_eq!(got, bytes);
}

#[test]
fn fv_auth_no_answer_carries_relayed_bytes_or_credentials() {
    let _guard = lock_ports();
    let dir = setup_dir("fv-auth-streams");
    write_accounts(&dir);
    let ports = free_ports();
    let server = Server::start(&dir, ports);
    let reply = login(ports[0], ALICE, ALICE_PASSWORD);
    assert_eq!(reply.status, 200, "{}", reply.body);
    let cookie = cookie_pair(&reply);
    let token = cookie.trim_start_matches("relay_admin_session=").to_owned();
    let csrf = field(&reply.body, "csrf_token").to_owned();
    let rounds = if crate::fv::extended() { 12 } else { 3 };
    for round in 0..rounds {
        let mut relay = RelayPair::start(ports, &cookie);
        let marker = format!("fvSTREAM{round:02}{}", "q".repeat(1 + round * 7 % 40));
        relay_bytes(&mut relay, marker.as_bytes());
        let hex: String = marker.bytes().map(|b| format!("{b:02x}")).collect();
        let secrets = [
            marker.as_str(),
            "fvSTREAM",
            hex.as_str(),
            ALICE_PASSWORD,
            BOB_PASSWORD,
            "$argon2",
            token.as_str(),
        ];
        let clean = |reply: &Reply, context: &str, session_view: bool| {
            for secret in secrets {
                assert!(!reply.body.contains(secret), "{context}: {}", reply.body);
            }
            if !session_view {
                assert!(!reply.body.contains(&csrf), "{context}: {}", reply.body);
            }
            crate::fv::hit("366");
        };
        let detail = format!("/api/v1/sessions/{}", relay.sid);
        for path in PATHS.iter().copied().chain([detail.as_str()]) {
            let reply = query(ports[0], &cookie, path);
            assert_eq!(reply.status, 200, "{path}: {}", reply.body);
            clean(&reply, path, path == "/api/v1/session");
        }
        clean(&login(ports[0], ALICE, &marker), "refused login", false);
        clean(
            &terminate(ports[0], &cookie, &marker, &relay.sid),
            "bad csrf",
            false,
        );
        let closed = terminate(ports[0], &cookie, &csrf, &relay.sid);
        assert_eq!(closed.status, 200, "{}", closed.body);
        clean(&closed, "terminate", false);
        clean(
            &terminate(ports[0], &cookie, &csrf, &relay.sid),
            "terminate again",
            false,
        );
        for path in [
            "/api/v1/closed-sessions",
            "/api/v1/logs",
            detail.as_str(),
            "/api/v1/sources",
        ] {
            clean(&query(ports[0], &cookie, path), path, false);
        }
    }
    server.stop();
    let _ = fs::remove_dir_all(&dir);
}
