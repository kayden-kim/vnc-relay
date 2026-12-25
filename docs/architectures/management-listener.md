# 관리 리스너 모듈 설계

관리 리스너(`[management] listen`)가 접속을 받고, 관리 HTTPS(내장 TLS)와 루프백 평문 HTTP를 처리하는 구조를 다룬다. 접속은 상태 리스너와 같은 관리·상태 연결 상한 Lm을 쓴다. 관리 리스너의 접속은 L을 쓰지 않는다. 로그인·세션 검사, 조회·종료·설정 업무 처리는 각 서비스가 맡는다.

| 항목 | 값 |
| --- | --- |
| 구조 시점 | Current |
| 문서 상태 | Active |
| 채택 근거 | [채택 당시의 범위](https://github.com/kayden-kim/vnc-relay/blob/6f0cbc2ac9f9bba09d04621c1cbf1b36647f50d9/docs/architectures/management-listener.md) — 기존 관리 접속 경계와 설정 v3의 조회·편집 경로. 설정 편집의 결정은 [ADR-0006](../decisions/ADR-0006-config-edit-through-file.md)을 따른다. |
| 구현 대조 | Verified — [대조 기록](#대조-기록) |
| 코드 위치 | `crates/adapters/src/admission.rs`(`AdmittingListener`, `Admitted`), `crates/adapters/src/tls_listener.rs`(`TlsListener`, `TlsIo`, `Handshake`, `Recorded`, `offers_no_tls12`), `crates/adapters/src/request_deadline.rs`(`DeadlineListener`, `Deadlined`), `crates/adapters/src/management_http.rs`(`ManagementListener`, `PeerAddr`, `answer`, `static_answer`, `static_file`), `crates/adapters/src/management_http/session_api.rs`(`answer`), `crates/adapters/src/status_http.rs`(`StatusListener`), `crates/adapters/src/dashboard_assets.rs`(`Asset`, `ASSETS`, `find_asset`), `crates/adapters/src/config_file.rs`(`read_management`), `crates/app/src/events.rs`(`Stage::Tls`, `RejectReason::TlsVersionUnsupported`), `crates/app/src/settings.rs`(`Settings::management_listener`, `Settings::other_listeners`), `src/serve.rs`(`listen_until_shutdown`, `stop_task`) |
| 코드 지도 | [코드 지도 2절](code-map.md#2-코드-위치와-구성요소), [3절](code-map.md#3-진입점) |
| 관련 스펙 | [운영 스펙 2절](../specs/operations.md#2-상태와-검증-매개변수)의 OPS-014, OPS-034, OPS-033(관리 연결), OPS-004(관리 연결을 L에 세지 않음), OPS-036, OPS-006(관리 TLS 협상과 첫 요청 머리의 U), [관리 스펙 7절](../specs/management.md#7-수용-테스트)의 MGT-015, [대시보드 스펙 7절](../specs/dashboard.md#7-수용-테스트)의 DASH-014(세션 없이 `/app/` 파일을 직접 요청하면 로그인 화면으로 보냄) |
| 관련 계약 | [관리 API 계약 1.1·1.3·1.4.1·1.11절](../contracts/management-api-v1.md#11-공통-규칙)(라우팅 순서, 쿠키, 정적 경로), [2.1·2.2절](../contracts/management-api-v1.md#21-오류-본문과-상태-코드)(401 본문과 헤더), [운영 정보 계약 1.5·1.6절](../contracts/ops-info-v2.md#15-사건-목록)(`connection_rejected`, `tls_version_unsupported`), [설정 계약 1.2절](../contracts/config-v4.md#12-키-표)(`management.listen`, `management.cert_file`·`key_file`), [프런트엔드 컨벤션 1.1·1.2절](../conventions/frontend.md#11-정적-파일-구조)(정적 파일 구조, 실행 파일 내장) |
| 관련 ADR | [ADR-0001 내장 TLS](../decisions/ADR-0001-built-in-tls.md), [ADR-0004 tokio·rustls](../decisions/ADR-0004-tokio-rustls.md) |

## 1. 책임과 경계

- 맡는 책임:
  - 접속 수락: 관리 리스너는 바인드한 뒤 접속을 받는다. 수락 직후 Lm 예산의 자리를 잡는다. 자리가 없으면 `connection_rejected`(`listener` = `management`, `stage` = `accept`, `reason` = `admin_connection_limit`, `limit`)를 기록하고 HTTP 응답 없이 닫는다.
  - 관리 HTTPS: `[management] cert_file`·`key_file`이 있으면 수락한 접속마다 내장 TLS 핸드셰이크를 한다(`TlsAcceptor`). TLS 1.2 미만만 제안한 클라이언트는 `connection_rejected`(`listener` = `management`, `stage` = `tls`, `reason` = `tls_version_unsupported`)를 기록하고 평문 응답 없이 닫는다(OPS-036).
  - 평문 HTTP: 두 파일이 모두 없으면 평문 HTTP를 쓴다. 설정 검사가 주소를 루프백으로 제한한다(`config_file.rs` `read_management`, 설정 계약 1.2절). 관리 리스너는 이 제한을 다시 검사하지 않는다.
  - 요청 처리 순서(3·4절): `POST /api/v1/session`은 로그인이다. 세션을 보지 않고 로그인 처리로 넘긴다(관리 로그인과 세션 설계 4절). 나머지 `/api/v1/` 요청은 관리 세션을 먼저 본다. 세션이 없으면 경로·메서드와 관계없이 401을 준다(관리 API 계약 1.3절 2단계). 정적 경로는 1.11절 표를 따른다.
  - 응답 헤더: 모든 관리 응답에 `Cache-Control: no-store`를 붙인다(1.1절). 모든 401에 `WWW-Authenticate: Session realm="vnc-relay"`를 붙인다(2.1절). 쿠키가 있었던 401은 `relay_admin_session` 쿠키를 지운다(1.4.1절). HTTPS 리스너가 보낸 지우기 쿠키에는 `Secure`를 붙인다.
  - 상대 주소: 관리 응답에 들어가는 주소는 소켓의 실제 상대 주소다. 전달 헤더(`Forwarded`·`X-Forwarded-For`)는 읽지 않는다(1.1절, 관리 스펙 MGT-015).
  - 요청 시간 제한: 접속마다 U(`[timeouts] tls_upgrade_secs`)를 건다. TLS 핸드셰이크와 첫 요청 머리가 끝날 때까지는 수락 때부터 잰 절대 기한이다. 그 뒤에는 읽기·쓰기가 있을 때마다 U를 다시 잰다. 기한이 지나면 평문 응답 없이 닫는다(4·6절). 검증·수락된 관리자 종료 요청이 정리 완료를 기다릴 때만 U를 멈추고 응답 쓰기부터 다시 잰다. `IdleTimerHandle::pause_for_termination`과 `Deadlined::resume_for_response`가 이 예외를 구현한다. 요청별·본문별 절대 기한은 없으므로 전송 간격이 U보다 짧으면 Lm 자리를 계속 점유할 수 있다.
  - 정적 파일 제공: 실행 파일에 넣은 대시보드 파일을 준다. 제공 경로와 Content-Type은 `dashboard_assets.rs` 표가 정한다(프런트엔드 컨벤션 1.2절). `/login/` 아래 파일은 세션 없이 받는다. `/`(`app/index.html`)와 `/app/` 아래 파일은 세션이 있어야 받는다. 없으면 `/login/`으로 303한다. 정적 요청의 세션 확인은 읽기만 하고 유휴 기한을 늘리지 않는다(계약 1.4.2절).
- 맡지 않는 책임:
  - 로그인 처리와 관리 세션 발급([관리 로그인과 세션 설계](management-session.md)).
  - 관리 세션 검사·CSRF 검사·유휴 만료([관리 로그인과 세션 설계](management-session.md)).
  - 중계 조회·종료의 업무 처리([관리 조회](management-query.md), [관리자 종료](management-terminate.md)), 설정 파일 조회·편집의 업무 처리([설정 보기·편집](config-edit.md)). 리스너는 서비스 주입과 인증 뒤 HTTP 분기만 연결한다.
  - 관리 리스너의 연결 기록 `connection_accepted`. 운영 정보 계약 1.5절은 관리 리스너에 이 사건을 정하지 않는다.
  - TLS 핸드셰이크 실패 가운데 버전 거절이 아닌 것(인증서 오류, 클라이언트 중단)의 기록.
- 다른 모듈에 공개하는 기능:
  - `vnc_relay_adapters::management_http::ManagementListener`
  - `vnc_relay_adapters::tls_listener::TlsListener`(관리 HTTPS가 쓴다. WSS 진입점은 `TlsIo`를 소켓마다 직접 쓴다)
  - `vnc_relay_adapters::admission::AdmittingListener`(상태·관리 리스너가 같이 쓴다)

## 2. 내부 구조

화살표는 실행 중 호출이다. 현재 코드와 목표 구조를 한 그림에 섞지 않는다. 이 그림은 현재 구조다.

```mermaid
flowchart LR
    SERVE["src/serve.rs<br/>listen_until_shutdown"] -->|"1 관리 리스너 바인드<br/>(bind 계획 management)"| BIND["adapters net.rs<br/>bind"]
    SERVE -->|"2 spawn (준비됨 뒤)"| MGMT["adapters management_http.rs<br/>ManagementListener::run"]
    MGMT -->|"3 수락 직후 Lm 자리"| ADM["adapters admission.rs<br/>AdmittingListener"]
    ADM -->|"Lm 거절 Event"| SINK["app ports.rs<br/>EventSink::record"]
    ADM -->|"4 HTTPS일 때 감쌈"| TLSL["adapters tls_listener.rs<br/>TlsListener"]
    TLSL -->|"5 읽기·쓰기 때 핸드셰이크<br/>(TlsAcceptor)"| TLS["adapters tls.rs<br/>load_acceptor 결과"]
    TLSL -->|"TLS 1.2 미만 거절 Event"| SINK
    MGMT -->|"6 HTTP 요청 처리<br/>fallback 라우터"| ROUTE["adapters management_http.rs<br/>answer"]
    SERVE -->|"관리 TLS acceptor 전달"| MGMT
    MGMT -->|"U 기한 래퍼가 가장 바깥"| DL["adapters request_deadline.rs<br/>DeadlineListener"]
    DL -->|"감싼 리스너(HTTPS는 TlsListener, 평문은 AdmittingListener)"| TLSL
```

| 요소(파일·심볼) | 역할 | 만들어지는 시점과 소유자 | 의존 대상 |
| --- | --- | --- | --- |
| `crates/adapters/src/admission.rs` `AdmittingListener` | 수락 직후 Lm 자리를 잡는다. 자리가 없으면 거절 Event를 기록하고 닫는다. 리스너 이름(`management`·`status`)을 받는다. | 관리·상태 리스너의 `run` 안에서 만든다 | tokio, app, domain |
| `crates/adapters/src/admission.rs` `Admitted` | Lm 자리를 든 접속. 자리는 접속이 끝나면 돌아간다. TCP 스트림만 감싼다. | `AdmittingListener::accept`가 만든다 | tokio, domain |
| `crates/adapters/src/tls_listener.rs` `TlsListener` | `axum::serve::Listener`를 감싼다. 수락 때는 핸드셰이크를 기다리지 않는다. 접속의 `Io`가 읽기·쓰기 때 핸드셰이크를 진행한다. | HTTPS 관리 리스너가 `run` 안에서 만든다 | tokio-rustls, app, domain |
| `crates/adapters/src/request_deadline.rs` `DeadlineListener`, `Deadlined` | `axum::serve::Listener`를 감싼다. 접속마다 U 타이머를 든다. 첫 요청 머리가 끝나기 전에는 수락 때부터 잰 절대 기한이다. 머리는 요청 줄이 온 뒤의 빈 줄에서 끝난다. 끝난 뒤에는 읽기·쓰기가 있을 때마다 U를 다시 건다. 기한이 지나면 `TimedOut` 오류를 돌려준다. | `ManagementListener::run`이 HTTPS·평문 모두에서 `axum::serve`에 넘기는 가장 바깥 리스너로 만든다 | tokio, axum |
| `crates/adapters/src/management_http.rs` `ManagementListener` | 관리 리스너 하나. 관리 HTTPS 또는 루프백 평문 HTTP를 처리한다. | `serve`가 관리 리스너를 바인드한 뒤 띄운다. 종료 때 `serve`가 멈춘다. | axum, tokio, tokio-rustls, adapters 내부 모듈 |
| `crates/adapters/src/management_http.rs` `answer` | fallback 라우터. 4절 순서로 응답을 고른다. `/api/v1/` 요청은 `management_http/session_api.rs`의 `answer`로 넘긴다. 정적 경로(`/`·`/login/`·`/app/`)는 `static_answer`로 넘긴다. 그 밖의 경로는 303이다. | `ManagementListener::run`이 만든다 | axum, serde_json |
| `crates/adapters/src/management_http.rs` `static_answer`, `static_file` | 정적 경로 응답을 만든다(4절 6–8단계). 메서드를 검사하고, `/`·`/app/`은 세션을 읽기만 확인한 뒤 `dashboard_assets.rs` 표에서 파일을 찾는다. 파일 응답에 헤더를 붙인다. | `answer`가 정적 경로일 때 부른다 | axum, app(`AdminAuth::authorize`), `dashboard_assets.rs` |
| `crates/adapters/src/management_http.rs` `PeerAddr` | 접속의 상대 소켓 주소를 `PeerIp`로 바꾼다(IPv4 매핑 IPv6는 IPv4로). 로그인 제한 키와 로그 `peer_ip`가 같은 값을 쓴다. `axum::extract::connect_info::Connected`를 구현한다. | `ManagementListener::run`이 `into_make_service_with_connect_info::<PeerAddr>()`로 만든다 | domain(`PeerIp`), axum |
| `crates/adapters/src/management_http/session_api.rs` `answer` | `/api/v1/`의 인증 경계다. 로그인 이외는 세션→POST/PATCH/DELETE CSRF→경로/메서드 순으로 검사한 뒤 session/config/terminate/logs/query/metrics/sources handler로 전달한다. `/api/v1/sources`는 `sources_api::answer`로 보낸다([접속 출처 모듈 설계](source-stats.md)). | `management_http.rs` `answer`가 호출 | axum, app `AdminAuth` |
| `crates/adapters/src/management_http/config_api.rs` `answer`, `patch_body`, `view_body`, `edit_error` | 설정 GET/PATCH 본문·64 KiB 상한·오류 직렬화·blocking 서비스 호출을 맡는다. 성공한 사용자 행동만 세션 유휴 기한을 연장한다. | 인증/CSRF 이후 요청마다 | app `ConfigService`, axum, serde_json |
| `crates/adapters/src/status_http.rs` `StatusListener` | 상태 리스너. `AdmittingListener`를 `status` 이름으로 쓴다. | `serve`가 상태 리스너를 바인드한 직후 띄운다. | `admission` 모듈 |
| `crates/adapters/src/dashboard_assets.rs` `Asset`, `ASSETS`, `find_asset` | 정적 파일 표. 한 항목은 제공 경로, Content-Type, `include_bytes!`로 넣은 본문을 가진다. `find_asset`은 요청 경로와 정확히 같은 항목만 찾는다. `preview/`·`tests/`는 넣지 않는다. | 빌드 때 상수로 실행 파일에 들어간다 | 없음(std) |
| `crates/app/src/events.rs` `Stage::Tls`, `RejectReason::TlsVersionUnsupported` | `connection_rejected`의 `stage` 값 `tls`와 `reason` 값 `tls_version_unsupported` | 사건이 생길 때 | 없음 |
| `crates/adapters/src/config_file.rs` `read_management` | 평문 HTTP 주소가 루프백이 아니면 `config_plaintext_management_not_loopback` 설정 오류를 낸다. 관리 리스너는 이 검사를 다시 하지 않는다. | 설정 읽기 때 | 없음 |
| `crates/app/src/settings.rs` `Settings::management_listener`, `Settings::other_listeners` | `management_listener`는 관리 리스너 바인드 계획(이름 `management`, 키 `management.listen`)을 만든다. `other_listeners`는 관리 리스너를 넣지 않는다. | `serve`가 바인드 전에 부른다 | 없음 |
| `src/serve.rs` `listen_until_shutdown`, `config_management` | 같은 `SharedReload`를 watcher와 `ConfigEditService`에 주입하고 관리 서비스를 조립한다. WSS·관리 TLS는 실행 스냅샷을 읽는 `TlsSource`로 전달한다. 종료 유예 뒤 관리 작업을 멈춘다. | serve 실행마다 | adapters, app, domain, tokio |

## 3. 데이터 모델

| 이름 | 필드·형태 | 저장 위치 | 제약과 항상 지켜야 할 조건 |
| --- | --- | --- | --- |
| `ManagementListener` | listener, `tls: Option<TlsSource>`, admin budget, `Arc<dyn RuntimeSettingsSource>`, services, dashboard hints | 메모리, `run`이 소비 | TLS 존재 여부는 시작 때 정한다. 수락 시 Lm·U를 같은 runtime 세대에서 읽는다. |
| `TlsListener<L>` | inner, `TlsSource`, log, listener name | 메모리 | 새 TLS 협상은 현재 스냅샷의 수락기를 쓴다. 진행 중인 협상의 수락기는 유지한다. |
| `TlsIo<IO>` | `Handshaking(Handshake<IO>)`, `Established(TlsStream<Recorded<IO>>)`, `Failed(TlsHandshakeError)` | 접속 하나의 `Io`값 | 상태는 앞으로만 간다: `Handshaking` → `Established` 또는 `Failed`. `Failed`에서는 되돌아가지 않는다. |
| `Handshake<IO>` | `accept: Accept<Recorded<IO>>`, `capture: Capture`, `peer: PeerIp`, `log: Arc<dyn EventSink>`, `name: &'static str` | `TlsIo::Handshaking` 안 | 핸드셰이크가 끝나면 `Accept`를 버린다. 버전 거절을 기록할 때 `peer`를 쓴다. |
| `Recorded<IO>` | `io: IO`, `capture: Capture`(`Arc<Mutex<Option<Vec<u8>>>>`) | 접속 하나. `Accept`가 읽는 `Io`를 감싼다 | 핸드셰이크 동안 읽은 바이트를 `capture`에 복사한다(최대 `CAPTURE_LIMIT` = 5 + 16 384 바이트). 핸드셰이크가 끝나면 `capture`를 `None`으로 바꾼다. |
| `Admitted` | `stream: TcpStream`, `_permit: budget::Permit` | 접속 하나 | `_permit`은 `Admitted`가 사라질 때 Lm으로 돌아간다. 핸드셰이크 중에도 자리를 든다. |
| `Deadlined<IO>` | `io: IO`, `limit: Duration`(U), `timer: Pin<Box<Sleep>>`, `head_done: bool`, `head_started: bool`, `line_has_content: bool`, `idle: IdleTimerHandle` | 접속 하나 | `head_done`은 내용 있는 줄 뒤에 빈 줄을 읽으면 참이 되고 되돌아가지 않는다. HTTP 해석기처럼 요청 줄 앞의 빈 줄은 무시하고, 줄 끝은 CR이 없어도 LF로 본다. `head_started`와 `line_has_content`는 머리 끝을 찾는다. 기한이 지나면 읽기·쓰기가 `TimedOut`을 돌려준다. `idle`은 수락된 종료 완료 대기의 U 중지를 공유한다. |
| 관리 응답 본문 | `{"error":{"code":"unauthenticated","message":…}}`, `{"error":{"code":"not_found","message":…}}` | HTTP 응답 | 2.1절 형식만 쓴다. `message`는 요청 입력값을 담지 않는다. |
| 지우기 쿠키 | `relay_admin_session=; Path=/; Max-Age=0; HttpOnly; SameSite=Strict` (HTTPS면 `; Secure` 추가) | `Set-Cookie` 헤더 | 1.4.1절 속성과 맞춘다. 값은 비운다. |
| `Asset` | `path: &'static str`(제공 경로, 예: `/app/tokens.css`), `content_type: &'static str`, `body: &'static [u8]`(`include_bytes!`) | 실행 파일의 상수(`ASSETS`) | 경로는 `/login/`·`/app/`로 시작하거나 `/`(`app/index.html`에 대응)다. 확장자는 `.html`·`.css`·`.js`·`.woff2`(글꼴, `font/woff2`)만 쓴다. `preview/`·`tests/` 경로는 넣지 않는다. 대조 시험(`tests/dashboard_assets.rs`)이 표와 `web/dashboard/` 파일 목록을 비교한다. |

## 4. 처리 순서

| 순서 | 코드 위치 | 조건·계산 | 바뀌는 상태 | 결과를 쓰는 곳 |
| --- | --- | --- | --- | --- |
| 1 | `admission.rs` `AdmittingListener::accept` | TCP 수락 뒤 Lm 자리를 잡는다. 일시 수락 오류는 기존 지연 뒤 재시도한다. 복구 불가능 오류는 `SupervisedListener`가 감독자에게 보고하고 수락을 멈춘다. | Lm 사용량 +1 | 자리 없음: `connection_rejected`(`stage=accept`, `admin_connection_limit`), 연결 닫음 |
| 2 | `tls_listener.rs` `TlsListener::accept` | 평문이면 이 단계를 건너뛴다(`tls` = `None`일 때 `serve`가 `TlsListener`를 만들지 않는다). HTTPS면 `TlsIo::Handshaking`을 만든다. 핸드셰이크는 하지 않는다. | `TlsIo` 상태 `Handshaking` | 없음 |
| 3 | `tls_listener.rs` `TlsIo::poll_handshake` | `poll_read`·`poll_write`·`poll_flush`가 먼저 부른다. 핸드셰이크를 진행한다. 성공하면 `Established`로 바꾸고 캡처를 `None`으로 바꾼다. 실패하면 캡처한 ClientHello 바이트(레코드 한 개 분)로 버전을 판정한다. `supported_versions`가 있으면 그 목록에 TLS 1.2 이상이 없을 때, 없으면 `legacy_version`이 TLS 1.2 미만일 때 버전 거절이다. 버전 거절이면 기록을 먼저 쓴다. 그다음 `Failed`로 바꾸고 `io::Error`를 돌려준다. | `TlsIo` 상태 `Established` 또는 `Failed` | 버전 거절: `connection_rejected`(`listener` = `management`, `stage` = `tls`, `reason` = `tls_version_unsupported`). 그 밖의 실패: 기록 없음. |
| 4 | `request_deadline.rs` `Deadlined::poll_read`·`poll_write`·`poll_flush` | 읽기·쓰기 전에 타이머를 먼저 본다. 기한이 지났으면 `TimedOut`을 돌려준다. 첫 요청 머리가 끝나기 전에는 절대 기한(수락 + U)이다. 끝난 뒤 바이트가 오가면 U를 다시 건다. 2·3단계의 TLS 핸드셰이크도 이 안에서 진행된다. | 타이머, `head_done`, `head_started`, `line_has_content` | 기한이 지나면 axum이 접속을 닫는다(6절). 머리가 끝나면 axum이 요청을 5단계(`answer`)로 넘긴다. |
| 5 | `management_http.rs` `answer`, `session_api::answer` | `/api/v1/`이면 로그인만 세션 검사 없이 처리한다. 나머지는 세션→CSRF(`POST`·`PATCH`·`DELETE`)→경로→메서드 순이다. 설정 경로는 `config_api::answer`에 전달하며 허용 메서드는 GET/PATCH다. 세션 실패는 경로·편집 허용·진단보다 먼저 401과 필요 시 쿠키 삭제를 반환한다. | 성공한 사용자 행동만 유휴 기한 연장 | `WWW-Authenticate`, `Cache-Control: no-store`와 각 handler 응답 |
| 6 | `management_http.rs` `answer` 2단계, `static_answer` | 경로가 `/`, `/login/`, `/app/`로 시작하면(정적 경로) 메서드가 `GET`·`HEAD`가 아닐 때 `405`(`Allow: GET, HEAD`, `invalid_request` 본문). 세션은 보지 않는다. | 없음 | 응답 |
| 7 | `static_answer` 3단계 | 경로가 `/`이거나 `/app/`로 시작하면(보호 경로) `AdminAuth::authorize`로 세션을 읽기만 확인한다. 세션이 없으면 `303`, `Location: /login/`, 본문 없음. 쿠키는 지우지 않고 유휴 기한은 늘리지 않는다(계약 1.4.2절). | 없음 | 응답 |
| 8 | `static_answer` 4단계, `dashboard_assets.rs` `find_asset` | 표에서 요청 경로와 정확히 같은 항목을 찾는다. 있으면 `200`: GET은 본문, HEAD는 본문 없이 같은 `Content-Length`. 헤더는 파일 응답 규칙(`Content-Type`, `Cache-Control`, 보안 헤더)을 따른다. 없으면 `404`와 JSON `not_found` 본문을 보낸다. 세션이 있는 `/`는 `app/index.html`을 제공한다. `/app/` 아래 하위 디렉터리 파일도 같은 표에서 찾는다. | 없음 | 응답 |
| 9 | `management_http.rs` `answer` 4단계 | 나머지 경로는 메서드와 관계없이 `303`, `Location: /login/`, 본문 없음. 계약 1.11절 표는 존재하는 그 밖의 경로에 `404`를, 없는 경로에 `303`을 준다. 이 리스너에는 존재하는 그 밖의 경로가 없어 모두 `303`이다. | 없음 | 응답 |

5단계에서 검증·수락된 terminate 요청이 정리 완료를 기다리는 동안만 연결의 U를 멈춘다. `terminate_api`가 수락 뒤 `IdleTimerHandle::pause_for_termination`을 부르고, `Deadlined::resume_for_response`가 첫 응답 쓰기에서 U를 다시 잰다(`crates/adapters/src/request_deadline.rs`). 인증·CSRF·경로·본문 검사와 그 밖의 요청에는 U를 적용한다. 기준은 [설정 계약 1.2절](../contracts/config-v4.md#12-키-표)과 [종료 설계 4.2절](management-terminate.md#42-중계-소유자의-정리와-알림)이다.

관리 응답은 모두 `Cache-Control: no-store`를 가진다. 로그인 화면의 정적 응답도 같다. 정적 보안 헤더(`X-Content-Type-Options`·`Referrer-Policy`·`Content-Security-Policy`, 계약 1.11절)는 정적 파일 응답(200)에만 붙인다. 303과 404 응답에는 보안 헤더를 붙이지 않는다.

`ManagementServices.config: Arc<dyn ConfigService>`를 `Shared`에 전달한다. `session_api::answer`는 인증과 POST/PATCH/DELETE CSRF 검사 뒤 `/api/v1/config`를 `config_api::answer`로 보낸다. GET/PATCH의 파일 작업은 `spawn_blocking`에서 수행하므로 응답 유실이 이미 시작한 트랜잭션을 취소하지 않는다. PATCH에는 terminate 전용 U 중지 예외를 적용하지 않는다. U는 관리 연결 수락 때 현재값으로 고정한다. `DashboardHints::terminate_timeout_secs`는 로그인·세션 조회 응답 때 현재 E+5를 만든다([설정 보기·편집](config-edit.md#6-http시간-제한종료-유예), [API 요청 처리 순서](../contracts/management-api-v1.md#13-요청-처리-순서)).

## 5. 상태와 초기화

- 관리 리스너는 바인드 뒤 `serve`가 준비됨 전환과 `server_ready` 기록을 마친 뒤 접속을 받는다. 상태 리스너처럼 준비 전 응답은 없다.
- Lm 사용량은 접속마다 하나씩 늘고 접속이 끝나면 줄어든다. 관리 연결과 상태 연결이 같은 예산을 쓴다.
- 관리 TLS는 시작 단계에서 검사하고 `TlsSource`를 만든다. 유효한 TLS 경로·내용 변경은 원자 교체된 스냅샷을 통해 새 핸드셰이크부터 사용한다. HTTP/HTTPS 전환은 여전히 재시작 필요다. 협상 중 파일을 직접 다시 읽지 않는다.
- 종료 요청을 받으면 신규 중계 접속을 멈추고 종료 유예 G를 시작한다. `serve`의 `begin_relay_shutdown`이 `shutdown_started`를 기록한다. 유예 중 관리 처리는 유지한다. 중계 정리 뒤 관리 리스너 작업을 멈춘다([중계 수명 설계 5.2절](relay-session.md#52-정상-종료와-g)).

## 6. 오류 처리

| 실패 지점 | 처리 방법 | 남는 상태 | 관련 스펙 시나리오 |
| --- | --- | --- | --- |
| Lm 자리 없음 | `connection_rejected`(`stage` = `accept`, `admin_connection_limit`, `limit`). HTTP 응답 없이 닫는다. | 접속 없음. L은 바뀌지 않는다. | OPS-033(일부), OPS-004(일부) |
| TLS 1.2 미만만 제안 | 평문 응답 없이 닫는다. 같은 접속에서 평문으로 바꾸지 않는다. `connection_rejected`(`stage` = `tls`, `tls_version_unsupported`). 버전 판정은 접속의 첫 TLS 레코드(5 + 16384 = 16389바이트)만 본다. ClientHello가 그 레코드를 넘으면 판정하지 못해 기록하지 않는다. rustls는 그래도 접속을 거절한다. | 접속 없음 | OPS-036 |
| 그 밖의 TLS 핸드셰이크 실패(인증서 오류, 클라이언트가 중간에 끊음) | 평문 응답 없이 닫는다. 기록하지 않는다. | 접속 없음. 자리는 돌아간다. | OPS-036(일부) |
| TLS 핸드셰이크가 U 안에 끝나지 않음 | 수락 때부터 U가 지나면 읽기·쓰기가 `TimedOut`으로 끝나고 axum이 접속을 닫는다. 평문 응답을 보내지 않는다. 기록하지 않는다(구현 판단: `connection_aborted`는 `conn_id`가 필요하다). | 접속 없음. Lm 자리는 돌아간다. | OPS-006(일부), OPS-033(일부) |
| 첫 요청 머리가 U 안에 끝나지 않음 | 같은 방법으로 닫는다. 기록하지 않는다(구현 판단). | 접속 없음. Lm 자리는 돌아간다. | OPS-006(일부), OPS-033(일부) |
| 첫 요청 뒤 읽기·쓰기가 U 동안 없음(keep-alive 유휴) | 같은 방법으로 닫는다. 기록하지 않는다. | 접속 없음. Lm 자리는 돌아간다. | OPS-006(일부) |
| 수락 오류 | 일시 오류는 기존 `ACCEPT_RETRY_DELAY` 뒤 재시도한다. 복구 불가능 오류는 감독자에게 보고하고 axum 수락을 대기시킨다. 기존 연결은 중계 G·정리 뒤 HTTP 작업을 멈출 때까지 남는다. OS 분류는 [운영 정보 계약 1.12절](../contracts/ops-info-v2.md#112-상태-리스너와-엔드포인트)을 따른다. | 장애 종료 | OPS-046 |
| 관리 요청의 읽기 오류 | axum이 접속을 닫는다. 기록하지 않는다(`connection_aborted`는 `conn_id`가 필요하다). | 접속 없음 | 구현 판단 |
| 보호 정적 경로(`/`, `/app/`)에 세션이 없거나 만료됨 | `303`, `Location: /login/`, 본문 없음. 쿠키를 지우지 않는다. 유휴 기한을 늘리지 않는다(계약 1.4.2절). | 없음 | DASH-014(일부) |

## 7. 설계 선택

| 선택 | 이유 | 검토한 다른 방법 | 근거 |
| --- | --- | --- | --- |
| TLS 핸드셰이크를 `TlsIo`의 읽기·쓰기 때 진행한다 | 한 클라이언트가 핸드셰이크를 멈춰도 다른 접속의 수락이 막히지 않는다. axum이 접속마다 작업을 만든다. | 수락 루프에서 `TlsAcceptor::accept`를 기다린다(수락이 한 접속에 묶임). 수락마다 백그라운드 작업과 채널을 만든다(구조가 커짐). | ADR-0004 tokio·rustls. 설계의 같은 접속 수락 원칙(tcp-entry-point 설계). |
| Lm 자리를 TLS 핸드셰이크 전에 잡는다 | 핸드셰이크 작업도 Lm 안에 들어가 자원을 제한한다. 관리 TLS는 Lm을 넘지 않는다. | 핸드셰이크 뒤에 자리를 잡는다(핸드셰이크 작업이 Lm 밖에서 늘어남). | OPS-033(Lm은 관리·상태 연결 상한). |
| `TlsListener<L>`을 일반 `Listener`로 만든다 | 관리 HTTPS가 이 wrapper를 쓴다. WSS 진입점은 `TlsIo`를 소켓마다 직접 쓴다(`Wire`). | 관리 리스너 안에 TLS 코드를 넣는다(WSS 중복). | tls.md 1절(연결 수락은 진입점 모듈) |
| `Admitted`는 `TcpStream`만 감싼다 | 관리·상태 리스너 모두 평문 TCP 위에 Lm을 세운다. TLS는 그 위에 쌓는다. | `Admitted<S>`로 일반화한다(사용처가 없다). | 이 문서 2절 |
| 관리 라우팅은 fallback 한 곳에서 한다 | 1.3절 순서(세션 확인이 경로·메서드 판정보다 먼저)를 한 함수에 둔다. 상태 리스너와 같은 방식이다. | 경로마다 axum 라우트를 둔다(순서가 흩어지고 HEAD·405 기본 응답이 계약과 다르다). | 관리 API 계약 1.3절, `status_http.rs` 주석 |
| 지우기 쿠키의 `Secure`는 리스너 종류로 정한다 | 1.4.1절 표가 HTTPS 리스너에만 `Secure`를 정한다. | 요청 헤더로 판정한다(전달 헤더를 쓰지 않는다는 1.1절과 충돌). | 관리 API 계약 1.4.1절, MGT-017 |
| 관리 요청 읽기와 TLS 핸드셰이크에 U를 쓴다. 첫 요청 머리가 끝날 때까지 접속 수락 때부터 잰다. 그 뒤에는 읽기·쓰기가 한 번 있을 때마다 U를 다시 잰다. | 멈춘 클라이언트가 Lm 자리를 무기한 잡지 못하게 한다. U는 WS·WSS 업그레이드와 같은 설정 값이다. | 새 설정 키를 만든다(계약 변경). 제한 없이 둔다(멈춘 클라이언트가 자리를 무기한 잡는다). | 설정 계약 1.2절 U 행, 운영 스펙 1절 U, OPS-006 |
| 시간 제한은 `serve::Listener` 래퍼(`request_deadline.rs`)로 건다 | `axum::serve`에는 읽기 제한 설정이 없다. 래퍼는 HTTPS와 평문에 같은 규칙을 준다. | hyper 연결 설정을 직접 쓴다(hyper를 직접 크레이트로 쓰는 결정이 없다). | axum 0.8.9 `serve` |
| ALPN을 쓰지 않는다 | `tls.rs`가 ALPN을 설정하지 않는다. 관리 API는 HTTP/1.1만 쓴다. | `http/1.1` 광고 | [TLS 설계](tls.md) |
| 버전 거절은 ClientHello 바이트로 판정한다(RFC 8446 4.2.1). | rustls는 버전을 보기 전에 `signature_algorithms` 확장을 검사한다(`server/hs.rs` `process_client_hello`). rustls 오류 변형으로 판정하면 TLS 1.0·1.1 클라이언트를 버전 거절로 못 보고, `signature_algorithms`가 없는 TLS 1.2 클라이언트를 잘못 거절한다. | rustls 오류 변형으로 판정(기각). | rustls 0.23.46 `server/hs.rs`, RFC 8446 4.2.1 |
| 루트 시험(`tests/serve.rs`)은 `rustls`를 개발 의존성으로 쓴다. 공개 주소의 HTTPS 401과 평문 요청 거절을 확인한다. 동기 `rustls::StreamOwned`와 `TcpStream`을 쓰며 `tokio-rustls`와 `rustls-pki-types`를 직접 쓰지 않는다. | OPS-014의 공개 주소 조건은 루트 시험에서 확인한다. 어댑터 시험의 루프백 HTTPS 401은 공개 주소의 수락을 보여 주지 않는다. | 어댑터 시험만 사용, 수동 확인만 사용 | PRD 구현 기술, `xtask/src/layers.rs` 루트 외부 crate 목록, 코드 지도 실행파일 조립 |
| 정적 파일을 `include_bytes!` 표로 실행 파일에 넣는다. 제공 경로는 표의 정확한 문자열과 비교한다. | 배포 파일이 실행 파일 하나에 들어가고 실행 위치의 파일에 의존하지 않는다. 표가 한 곳에 있어 대조 시험(`tests/dashboard_assets.rs`)이 목록 어긋남을 잡는다. | `build.rs` 표 생성, 실행 파일 옆 디렉터리 읽기, 새 crate 사용 | 프런트엔드 컨벤션 1.2절 |

## 대조 기록

| 날짜 | 대상 | 환경 | 확인 방법 | 실제 결과 |
| --- | --- | --- | --- | --- |
| 2026-11-08 | 작업 트리의 `ManagementServices`, `ManagementListener::run`, `DashboardHints`, `session_api::answer`, `config_api::answer` | 저장소 소스 읽기 | 서비스 주입, 인증·CSRF 뒤 설정 경로 분기, 응답 시 종료 제한 시간 계산을 대조했다. | 기재한 경계와 호출 흐름이 소스와 일치한다. |

자동 시험의 현재 결과는 [테스트 컨벤션](../conventions/testing.md)에 따라 `cargo xtask scenarios`가 만드는 `scenario-report.md`와 CI에서 확인한다.
