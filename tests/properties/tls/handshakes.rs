// attach: crates/adapters/src/tls_listener.rs
use super::*;
use rustls::pki_types::{CertificateDer, ServerName, pem::PemObject};
use std::net::{IpAddr, Ipv4Addr};
use std::path::{Path, PathBuf};
use tokio::io::{AsyncReadExt, AsyncWriteExt, DuplexStream, duplex};
use tokio_rustls::{TlsAcceptor, TlsConnector};
use vnc_relay_application::reload::snapshot::{Cell, ReloadSnapshot};

#[derive(Default)]
struct Events(Mutex<Vec<Event>>);
impl EventSink for Events {
    fn record(&self, event: &Event) {
        self.0.lock().unwrap().push(event.clone());
    }
}

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/tls")
        .join(name)
}

fn snapshot(name: &str, key: &str) -> ReloadSnapshot<TlsAcceptor> {
    let identity = crate::tls::load_acceptor(&fixture(name), &fixture(key)).unwrap();
    let example = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/relay.toml");
    let candidate = crate::config_file::load_candidate(&example).unwrap();
    ReloadSnapshot::new(candidate, Some(identity.clone()), Some(identity))
}

fn open(
    cell: Arc<Cell<TlsAcceptor>>,
    wss: bool,
    events: Arc<Events>,
) -> (DuplexStream, TlsIo<DuplexStream>, Capture) {
    let (client, server) = duplex(65536);
    let source = if wss {
        TlsSource::wss(cell)
    } else {
        TlsSource::management(cell)
    };
    let io = TlsIo::handshaking(
        server,
        &source,
        PeerIp::new(IpAddr::V4(Ipv4Addr::LOCALHOST)),
        None,
        events,
        if wss { "wss" } else { "management" },
    );
    let TlsIo::Handshaking(pending) = &io else {
        panic!("no TLS acceptor")
    };
    let capture = pending.capture.clone();
    (client, io, capture)
}

fn legacy_record(minor: u8, sid: usize) -> Vec<u8> {
    // One RSA cipher suite, null compression and a variable length legacy session ID.
    let mut body = vec![3, minor];
    body.extend([0x17; 32]);
    body.push(sid as u8);
    body.extend(0..sid as u8);
    body.extend([0, 2, 0, 0x2f, 1, 0]);
    let n = body.len() as u8;
    let mut record = vec![22, 3, 1, 0, n + 4, 1, 0, 0, n];
    record.extend(body);
    record
}

#[tokio::test]
async fn fv_legacy_and_truncated_hellos() {
    let cell = Arc::new(Cell::new(snapshot(
        "server-chain.pem",
        "server-key-p256.pem",
    )));
    let lengths = if crate::fv::extended() {
        vec![0, 1, 2, 15, 16, 31, 32]
    } else {
        vec![0, 32]
    };
    for wss in [false, true] {
        for minor in [1, 2] {
            for &sid in &lengths {
                let record = legacy_record(minor, sid);
                for end in 0..=record.len() {
                    let events = Arc::new(Events::default());
                    let (mut client, mut server, capture) = open(cell.clone(), wss, events.clone());
                    client.write_all(&record[..end]).await.unwrap();
                    client.shutdown().await.unwrap();
                    let mut app = [0; 32];
                    assert!(server.read(&mut app).await.is_err());
                    assert!(server.write(b"HTTP/1.1 200 OK").await.is_err());
                    assert!(!server.is_established());
                    assert!(lock(&capture).is_none());
                    let complete = end == record.len();
                    assert_eq!(
                        server.handshake_failure() == Some(TlsHandshakeError::VersionUnsupported),
                        complete,
                        "wss={wss} TLS minor={minor} sid={sid} length={end}"
                    );
                    let events = events.0.lock().unwrap();
                    assert_eq!(events.len(), usize::from(complete));
                    if complete {
                        assert!(matches!(
                            events[0],
                            Event::ConnectionRejected {
                                reason: RejectReason::TlsVersionUnsupported,
                                ..
                            }
                        ));
                        crate::fv::hit("217 217/B1 219 377");
                    } else {
                        crate::fv::hit("218 218/B1 219 377");
                    }
                }
            }
        }
    }
}

#[tokio::test]
async fn fv_capture_bound_across_reads() {
    const ONE_RECORD: usize = 5 + 16384;
    let data: Vec<_> = (0..ONE_RECORD + 257).map(|n| n as u8).collect();
    for cut in [
        0,
        1,
        4,
        5,
        ONE_RECORD - 1,
        ONE_RECORD,
        ONE_RECORD + 1,
        data.len(),
    ] {
        let capture = Arc::new(Mutex::new(Some(Vec::new())));
        let mut stream = Recorded {
            io: data.as_slice(),
            capture: capture.clone(),
        };
        let mut buffer = vec![0; data.len()];
        stream.read_exact(&mut buffer[..cut]).await.unwrap();
        assert_eq!(
            lock(&capture).as_deref(),
            Some(&data[..cut.min(ONE_RECORD)])
        );
        stream.read_exact(&mut buffer[cut..]).await.unwrap();
        assert_eq!(buffer, data);
        assert_eq!(lock(&capture).as_deref(), Some(&data[..ONE_RECORD]));
        crate::fv::hit("219");
    }
    // A full capture at the point of failure must still be discarded.
    let cell = Arc::new(Cell::new(snapshot(
        "server-chain.pem",
        "server-key-p256.pem",
    )));
    for wss in [false, true] {
        let (mut client, mut server, capture) =
            open(cell.clone(), wss, Arc::new(Events::default()));
        *lock(&capture) = Some(data[..ONE_RECORD].to_vec());
        client.write_all(b"GET / HTTP/1.1\r\n\r\n").await.unwrap();
        client.shutdown().await.unwrap();
        assert!(server.read_u8().await.is_err());
        assert!(lock(&capture).is_none());
        assert!(server.read_u8().await.is_err());
        crate::fv::hit("219 219/B1 377");
    }
}

#[tokio::test]
async fn fv_acceptor_belongs_to_connection() {
    let mut roots = rustls::RootCertStore::empty();
    roots
        .add(CertificateDer::from_pem_file(fixture("root-ca.pem")).unwrap())
        .unwrap();
    let a = snapshot("server-chain.pem", "server-key-p256.pem");
    let b = snapshot("ecdsa-p384-chain.pem", "ecdsa-p384-key.pem");
    for wss in [false, true] {
        for version in [&rustls::version::TLS12, &rustls::version::TLS13] {
            let config = rustls::ClientConfig::builder_with_provider(Arc::new(
                rustls::crypto::aws_lc_rs::default_provider(),
            ))
            .with_protocol_versions(&[version])
            .unwrap()
            .with_root_certificates(roots.clone())
            .with_no_client_auth();
            let client = TlsConnector::from(Arc::new(config));
            let cell = Arc::new(Cell::new(a.clone()));
            let old = open(cell.clone(), wss, Arc::new(Events::default()));
            cell.replace(b.clone());
            let new = open(cell, wss, Arc::new(Events::default()));
            for ((wire, mut io, capture), chain) in
                [(old, "server-chain.pem"), (new, "ecdsa-p384-chain.pem")]
            {
                let send = async {
                    let mut session = client
                        .connect(ServerName::try_from("localhost").unwrap(), wire)
                        .await
                        .unwrap();
                    session.write_all(b"x").await.unwrap();
                    let leaf = CertificateDer::from_pem_file(fixture(chain)).unwrap();
                    assert_eq!(session.get_ref().1.peer_certificates().unwrap()[0], leaf);
                    // Keep the peer available for the server's TLS 1.3 session tickets.
                    session
                };
                let (_peer, result) = tokio::join!(send, io.read_u8());
                assert_eq!(result.unwrap(), b'x');
                assert!(io.is_established());
                assert!(lock(&capture).is_none());
                crate::fv::hit("217 219 220 220/B1");
            }
        }
    }
}
