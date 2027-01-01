// attach: crates/adapters/tests/websocket_scenarios.rs
//! Socket and trusted forwarded addresses from real listeners to the queries.
//! The WS listener trusts the loopback peer as a proxy; WSS and TCP do not.

use super::*;
use vnc_relay_application::management::query::ManagementQueryService;
use vnc_relay_application::management::terminate::ManagementTerminateService;
use vnc_relay_domain::account::Name;

struct FvEnd {
    /// Held open until the session is over.
    wire: Box<dyn Wire>,
    socket: SocketAddr,
    forwarded: Option<PeerIp>,
    transport: Transport,
}

async fn fv_register(
    running: &Running,
    transport: Transport,
    server: bool,
    claimed: std::net::Ipv4Addr,
    relay: &str,
) -> FvEnd {
    let address = match (transport, server) {
        (Transport::Tcp, true) => running.server_addr,
        (Transport::Tcp, false) => running.viewer_addr,
        (Transport::Ws, _) => running.ws_addr,
        (Transport::Wss, _) => running.wss_addr,
    };
    let mut tcp = bounded(TcpStream::connect(address)).await.expect("connect");
    let socket = tcp.local_addr().expect("local address");
    let initial = request(&format!("ID:{relay}"));
    let wire: Box<dyn Wire> = if transport == Transport::Tcp {
        if !server {
            assert_eq!(
                read_tcp(&mut tcp, VIEWER_GREETING.len()).await,
                VIEWER_GREETING
            );
        }
        bounded(tcp.write_all(&initial)).await.expect("request");
        Box::new(tcp)
    } else {
        let secure = transport == Transport::Wss;
        let wire: Box<dyn Wire> = if secure {
            let name = ServerName::try_from("localhost").expect("TLS name");
            Box::new(bounded(connector().connect(name, tcp)).await.expect("TLS"))
        } else {
            Box::new(tcp)
        };
        let mut client = Client { wire, secure };
        let path = if server {
            "/relay/server"
        } else {
            "/relay/viewer"
        };
        let mut head = String::from_utf8(upgrade("GET", path, "13", true)).expect("HTTP");
        head.truncate(head.len() - 2);
        head.push_str(&format!("X-Forwarded-For: {claimed}\r\n\r\n"));
        let response = client.http(head.as_bytes()).await;
        assert!(response.starts_with("HTTP/1.1 101 "), "{response}");
        if !server {
            client.greeting().await;
        }
        client.binary(&initial).await;
        client.wire
    };
    FvEnd {
        wire,
        socket,
        forwarded: (transport == Transport::Ws).then(|| PeerIp::new(claimed.into())),
        transport,
    }
}

async fn fv_until(mut done: impl FnMut() -> bool) {
    bounded(async {
        while !done() {
            time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await;
}

#[tokio::test]
async fn fv_query_forwarded_addresses_survive_real_listeners() {
    let running = Running::start_configured(false, KEEPALIVE, LIMIT, |settings| {
        let list = |items: &[&str]| {
            AllowList::new(
                items
                    .iter()
                    .map(|item| IpItem::parse(item).expect("address item"))
                    .collect(),
            )
        };
        settings.relay.ws.trusted_proxies = list(&["127.0.0.1"]);
        let allow = list(&["127.0.0.1", "203.0.113.0/24"]);
        for role in [
            &mut settings.relay.ws.viewer,
            &mut settings.relay.ws.server,
            &mut settings.relay.wss.viewer,
            &mut settings.relay.wss.server,
        ] {
            role.allow = Some(allow.clone());
        }
    })
    .await;
    let query = ManagementQueryService::new(
        running.runtime.clone(),
        running.budget.clone(),
        ConnectionBudget::new(),
        running.clock.clone(),
        running.cell.clone(),
    );
    let events: Arc<dyn EventSink> = running.events.clone();
    let terminate =
        ManagementTerminateService::new(running.runtime.clone(), running.clock.clone(), events);
    let transports = [Transport::Tcp, Transport::Ws, Transport::Wss];
    let rounds = if crate::fv::extended() { 72 } else { 18 };
    for case in 0..rounds {
        let viewer_transport = transports[case % 3];
        let server_transport = transports[case / 3 % 3];
        let server_first = case / 9 % 2 == 0;
        let viewer_claim = std::net::Ipv4Addr::new(203, 0, 113, (case * 7 + 1) as u8);
        let server_claim = std::net::Ipv4Addr::new(203, 0, 113, (case * 11 + 2) as u8);
        let relay = format!("98{case}");
        let register = |server: bool| {
            fv_register(
                &running,
                if server {
                    server_transport
                } else {
                    viewer_transport
                },
                server,
                if server { server_claim } else { viewer_claim },
                &relay,
            )
        };

        let first = register(server_first).await;
        fv_until(|| query.waiting().items.len() == 1).await;
        let waiting = query.waiting().items.remove(0);
        assert_eq!(waiting.address, first.socket);
        assert_eq!(waiting.forwarded_ip, first.forwarded);
        assert_eq!(waiting.transport, first.transport.as_str());

        let second = register(!server_first).await;
        fv_until(|| query.sessions().items.len() == 1).await;
        let (viewer, server) = if server_first {
            (second, first)
        } else {
            (first, second)
        };
        let active = query.sessions().items.remove(0);
        assert_eq!(active.viewer_address, viewer.socket);
        assert_eq!(active.target_address, server.socket);
        assert_eq!(active.viewer_forwarded_ip, viewer.forwarded);
        assert_eq!(active.target_forwarded_ip, server.forwarded);
        let detail = query.session_detail(&active.session_id).expect("detail");
        assert_eq!(detail.session, active);

        let accepted = terminate
            .request_terminate(
                &active.session_id,
                Name::parse("alice").expect("account"),
                PeerIp::from(viewer.socket),
            )
            .expect("active session");
        let ended = bounded(terminate.complete(accepted))
            .await
            .expect("cleanup");
        let listed = query
            .closed_sessions()
            .items
            .into_iter()
            .find(|item| item.session_id == active.session_id)
            .expect("closed session listed");
        assert_eq!(
            (listed.viewer_address, listed.target_address),
            (viewer.socket, server.socket)
        );
        assert_eq!(
            (listed.viewer_forwarded_ip, listed.target_forwarded_ip),
            (viewer.forwarded, server.forwarded)
        );
        assert_eq!(ended.closed_session.viewer_forwarded_ip, viewer.forwarded);
        assert_eq!(ended.closed_session.target_forwarded_ip, server.forwarded);
        drop((viewer.wire, server.wire));

        let proxied_and_direct = (viewer_transport == Transport::Ws
            && server_transport == Transport::Tcp)
            || (server_transport == Transport::Ws && viewer_transport == Transport::Tcp);
        crate::fv::hit(if proxied_and_direct {
            "098 098/B1"
        } else {
            "098"
        });
    }
    running.finish().await;
}
