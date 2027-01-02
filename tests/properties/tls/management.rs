// attach: crates/adapters/tests/management.rs
//! FV-377: the same login must reach the verifier over HTTPS only.

use super::*;

#[tokio::test]
async fn fv_https_failed_handshake_never_checks_credentials() {
    let verifier = Arc::new(SpyCountingPasswordVerifier::default());
    let running = start_with_ports(
        Some(tls_acceptor()),
        ROOMY_LM,
        UPGRADE,
        session_policy(),
        limit_policy(),
        verifier.clone(),
        Arc::new(SystemClock::new()),
    )
    .await;
    let login = login_request(ACCOUNT, PASSWORD);
    for mut bytes in [
        Vec::new(),
        client_hello([3, 1], &[]),
        client_hello([3, 2], &[]),
    ] {
        // A complete, otherwise valid HTTP request is already on the wire
        // when TLS rejects the peer. Do not retry it on a plain connection.
        bytes.extend_from_slice(&login);
        let mut stream = TcpStream::connect(running.addr).await.unwrap();
        stream.write_all(&bytes).await.unwrap();
        let mut reply = Vec::new();
        if let Err(error) = time::timeout(LIMIT, stream.read_to_end(&mut reply))
            .await
            .unwrap()
        {
            assert_eq!(error.kind(), std::io::ErrorKind::ConnectionReset);
        }
        assert!(reply.is_empty() || matches!(reply.as_slice(), [0x15, 3, _, 0, 2, _, _]));
        assert_eq!(verifier.calls(), 0, "login reached the HTTP handler");
        crate::fv::hit("377");
    }
    let reply = https_exchange(running.addr, &[&TLS13], &login).await;
    assert_eq!(reply.status, 200);
    assert_eq!(verifier.calls(), 1);
}
