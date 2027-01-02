// attach: crates/adapters/tests/websocket_ticket.rs
//! FV-377: failed WSS negotiation must not reach the upgrade decision.

use super::*;
use vnc_relay_application::events::Stage;

#[tokio::test]
async fn fv_wss_failed_handshake_never_consumes_tickets() {
    let signer = Signer::generate();
    for role in [Role::Viewer, Role::Server] {
        // Plain HTTP, or a fatal TLS alert followed by the same valid upgrade.
        for prefix in ["", "\x15\x03\x03\x00\x02\x02\x28"] {
            let running = Running::start(
                (role == Role::Viewer).then_some(&signer),
                (role == Role::Server).then_some(&signer),
                900,
            )
            .await;
            let ticket = signer.sign(&claims(role, "tls-only"));
            let request = format!(
                "{prefix}GET /relay/{} HTTP/1.1\r\nHost: ignored.example\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Version: 13\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\nSec-WebSocket-Protocol: binary, ticket.{ticket}\r\n\r\n",
                role.as_str()
            );
            let mut stream = TcpStream::connect(running.wss_addr).await.unwrap();
            stream.write_all(request.as_bytes()).await.unwrap();
            let mut reply = Vec::new();
            if let Err(error) = time::timeout(LIMIT, stream.take(8).read_to_end(&mut reply))
                .await
                .unwrap()
            {
                assert_eq!(error.kind(), std::io::ErrorKind::ConnectionReset);
            }
            assert!(reply.is_empty() || matches!(reply.as_slice(), [0x15, 3, _, 0, 2, _, _]));
            wait_for(&running, |event| {
                matches!(
                    event,
                    Event::ConnectionAborted {
                        stage: Stage::Tls,
                        ..
                    }
                )
            })
            .await;
            assert_no_registration(&running);
            assert!(running.uses.lock().unwrap().is_empty());
            assert!(
                !running
                    .events
                    .events()
                    .iter()
                    .any(|event| matches!(event, Event::UpgradeRejected { .. }))
            );
            let (head, _stream) = running.ticket(true, role, &ticket).await;
            assert_status(&head, 101);
            assert_eq!(running.uses.lock().unwrap().len(), 1);
            crate::fv::hit("377");
        }
    }
}
