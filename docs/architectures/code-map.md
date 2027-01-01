# VNC Relay 코드 지도

VNC Relay는 TCP·WS·WSS 뷰어를 Mode I 대상이나 TCP·WS·WSS Mode II 서버와 이어 바이트 스트림을 중계한다. 중계 소켓은 TCP 뷰어·TCP 서버·WS·WSS 네 개다. WS·WSS는 경로로 역할을 나눈다. 이 지도는 코드 위치와 책임, 수락에서 초기 교환·대상 연결 또는 매칭·정리·운영 로그까지의 흐름을 설명한다.

| 항목 | 값 |
| --- | --- |
| 구조 시점 | Current |
| 문서 상태 | Draft |
| 구현 대조 | Verified — [대조 기록](#대조-기록) |
| 관련 PRD | [PRD](../requirements/PRD.md), [유지보수성](../requirements/PRD.md#8-비기능-요구사항), [구현 기술](../requirements/PRD.md#확정-기준) |
| 관련 ADR | [ADR-0001 내장 TLS](../decisions/ADR-0001-built-in-tls.md), [ADR-0003 메모리 상태](../decisions/ADR-0003-single-instance-memory-state.md), [ADR-0004 tokio·rustls](../decisions/ADR-0004-tokio-rustls.md), [ADR-0005 WS 코덱](../decisions/ADR-0005-in-house-ws-streaming-frame-codec.md), [ADR-0006 파일을 통한 설정 편집](../decisions/ADR-0006-config-edit-through-file.md), [ADR-0011 상태 리스너의 메트릭](../decisions/ADR-0011-pull-metrics-on-status-listener.md) |
| 도메인 모델 | [VNC Relay 도메인 모델](domain-model.md) |

제품은 domain·app·adapters·VNC Relay 실행파일 조립·트레이 실행파일 조립의 다섯 crate로 나뉜다. 개발 도구는 별도 `xtask` crate다. 통합 시험이 함께 쓰는 도구는 별도 `crates/testkit` crate가 맡는다. 이 crate는 배포하지 않는다. 정적 대시보드는 `web/dashboard/`에 있다. 코드가 있다는 사실과 스펙 시나리오 전체가 검증되었다는 판단은 다르다. 시나리오별 실행 결과는 [테스트 컨벤션](../conventions/testing.md#7-테스트와-스펙-시나리오-연결)의 보고서가 맡는다.

## 1. 전체 구조

다음 그림은 제품의 현재 실행 경로다. 시험 전용 `crates/testkit`은 실행 경로에 없어서 그리지 않았다(컴파일 의존은 아래 레이어 표를 본다). 모든 실선 화살표는 호출 또는 값 전달이다. `포트` 표시가 있는 화살표는 app이 정의한 trait를 통한 호출이다. 조립 코드가 adapters 구현체를 주입하므로 app은 adapters 타입을 알지 못한다. 오류 변환과 모듈 안의 보조 함수는 생략했다.

```mermaid
flowchart LR
    CLI["src/main·cli·serve·admin·service"]
    CFG["adapters/config_file·accounts_file·tls"]
    NET["adapters/net·websocket"]
    RELAY["app/relay<br/>초기 교환·대상 연결·매칭·중계"]
    TARGET["adapters/target"]
    HTTP["adapters/management_http"]
    MGMT["app/management<br/>로그인·조회·종료·설정 편집"]
    STATUS["adapters/status_http"]
    LIFE["app/lifecycle<br/>준비 상태"]
    WATCH["adapters/file_watch"]
    RELOAD["app/reload"]
    LOG["adapters/ops_log"]
    DOM["domain 업무 규칙"]
    SCM["adapters/windows_service"]
    TRAY["crates/tray<br/>UI·작업 스레드"]
    MET["app/metrics<br/>기록·스냅숏·추이"]
    PROC["adapters/process_stats"]
    SRC["app/sources·ip_info<br/>접속 출처 집계·IP 정보 DB"]
    IPDB["adapters/ip_db<br/>MMDB 읽기"]
    CLI -->|"서비스 등록·해제·dispatcher"| SCM
    SCM -->|"제어 채널·상태 보고자"| CLI
    TRAY -->|"SCM 상태 조회·시작·중지"| SCMOS["Windows SCM"]
    SCM -->|"등록·제어 처리기·상태"| SCMOS
    TRAY -->|"설정 parse"| CFG
    TRAY -->|"GET /readyz"| STATUS
    CLI -->|"설정·계정·TLS 준비"| CFG
    CLI -->|"리스너 시작"| NET
    CLI -->|"관리 서비스 주입·시작"| HTTP
    CLI -->|"상태 리스너 시작"| STATUS
    CLI -->|"감지 시작"| WATCH
    CLI -->|"준비·종료 상태 갱신"| LIFE
    CLI -->|"종료 요청·G 감독"| RELAY
    NET -->|"스트림·문맥·L"| RELAY
    RELAY -->|"포트: DNS·단일 IP 연결"| TARGET
    HTTP -->|"인증·조회·종료·설정 요청"| MGMT
    MGMT -->|"포트: 스냅샷·지정 세션 종료"| RELAY
    MGMT -->|"공유 잠금: 분류·후보 준비·commit"| RELOAD
    MGMT -->|"포트: 원문 읽기·보존 편집·원자 교체"| CFG
    STATUS -->|"준비 상태 조회"| LIFE
    WATCH -->|"해석한 후보·세대 확인 함수"| RELOAD
    RELOAD -->|"포트: 파일·TLS 후보 읽기"| CFG
    RELAY -->|"포트: 사건"| LOG
    MGMT -->|"포트: 사건"| LOG
    RELOAD -->|"포트: 사건"| LOG
    RELAY -->|"규칙 호출"| DOM
    MGMT -->|"규칙 호출"| DOM
    RELOAD -->|"설정의 정책 값"| DOM
    RELAY -->|"초기 교환·대상 연결 시간·전송량 기록"| MET
    NET -->|"WS ping 시간 초과 기록"| MET
    CLI -->|"사건 장식자 주입·10초 추이 기록"| MET
    STATUS -->|"/metrics 스냅숏"| MET
    HTTP -->|"메트릭 API 스냅숏·추이"| MET
    MET -->|"포트: 중계 상태 수"| RELAY
    MET -->|"포트: 관리 세션 수"| MGMT
    MET -->|"포트: 프로세스 값"| PROC
    MET -->|"감싼 사건 기록부로 전달"| SRC
    SRC -->|"감싼 사건 기록부로 전달"| LOG
    CLI -->|"사건 장식자 주입·DB 첫 읽기"| SRC
    HTTP -->|"접속 출처 API 보고서"| SRC
    WATCH -->|"바뀐 DB 경로 다시 읽기"| SRC
    SRC -->|"포트: DB 파일 읽기·국가·ASN 찾기"| IPDB
```

### 레이어와 의존 방향

레이어 규칙은 [아키텍처 작성 규칙](AGENTS.md#작성-규칙)을 따른다. 아래 화살표 `A → B`는 컴파일 의존이다. 실행 중 포트 호출과 구분한다.

| 레이어 | 코드 위치 | 책임 | 의존할 수 있는 레이어 | 의존 위반 확인 방법 |
| --- | --- | --- | --- | --- |
| domain | `crates/domain` (`vnc-relay-domain`) | 초기 교환·매칭·세션·주소·예산·계정 규칙. 입출력·시계·난수 결과는 값으로 받는다. | 없음. 외부 crate도 쓰지 않는다. | 컴파일과 `cargo xtask layers` |
| app | `crates/app` (`vnc-relay-application`) | 중계·관리·재로드·준비 상태·계정 준비 사용 사례. 외부 기능은 포트로 정의한다. | domain. tokio의 동기화·시간·입출력 trait | 컴파일, `cargo xtask layers`, `crates/app/clippy.toml`의 입출력 금지 목록과 `cargo clippy` |
| adapters | `crates/adapters` (`vnc-relay-adapters`) | TCP·TLS·WS·HTTP·파일·운영 로그·난수·터미널. app 포트를 구현한다. | domain, app, [PRD 승인 라이브러리](../requirements/PRD.md#확정-기준) | `cargo xtask layers`, [라이선스 검사](../how-to/check-dependency-licenses.md) |
| 실행파일 조립 | 루트 crate `vnc-relay`의 `src/` | CLI·종료 코드·런타임·OS 신호·객체 연결. 업무 규칙은 두지 않는다. | domain, app, adapters, clap, tokio. rustls는 개발 의존성이다. serde_json·tokio-tungstenite는 실제 VNC Relay로 대시보드를 시험할 때 CDP 통신에 쓴다. aws-lc-rs는 개발 의존성이며 실제 VNC Relay의 접속 ticket 시험에서 ES256 서명에만 쓴다. adapters가 이미 쓰는 [PRD 승인 라이브러리](../requirements/PRD.md#확정-기준)다. windows-sys는 Windows 전용 개발 의존성이며 ConPTY 시험만 쓴다([Rust 컨벤션 2절](../conventions/rust.md#2-규칙) "unsafe" 행). | 코드 리뷰, 컴파일, `cargo xtask layers` |
| 트레이 실행파일 조립 | `crates/tray` (`vnc-relay-tray`) | Windows GUI·메뉴·SCM 제어·설정 읽기·준비 상태 조회·사용자 Run 값. | app, adapters. 외부 crate는 tray-icon, windows-registry, windows-service, windows-sys만 허용한다. | `cargo xtask layers`, [트레이 모듈 설계](windows-tray.md) |
| 시험 도구 | `crates/testkit` (`vnc-relay-testkit`) | 통합 시험이 함께 쓰는 CDP 클라이언트·실제 VNC Relay 기동기·시험용 ticket 서명·MMDB 파일 생성·브라우저 포트 선택. 제품 코드가 아니다. | domain, app, adapters. 외부 crate는 aws-lc-rs, serde_json, tokio, tokio-tungstenite만 허용한다. adapters와 루트 crate는 이 crate를 개발 의존성으로만 쓴다. | `cargo xtask layers` |
| 개발 도구 | `xtask/` | 시나리오 보고·라인 커버리지 측정·레이어 검사·배포 고지 생성과 대조·토큰 생성과 대조·로컬 미리보기·시험용 접속 ticket 발급·전체 완료 검증(`gate`)과 시험 진행 표시 | 제품 crate에 의존하지 않는다. 라인 커버리지는 외부 도구 cargo-llvm-cov를 실행한다. | `cargo xtask layers` |
| 정적 대시보드 | `web/dashboard/` | HTML·CSS·JS 화면·공통 컴포넌트·생성 복사본·미리보기·브라우저 시험 페이지 | 관리 API만 HTTP로 호출한다. JS 외부 의존성이 없다. | [프런트엔드 컨벤션](../conventions/frontend.md), [대시보드 검증](../how-to/verify-dashboard-frontend.md), `cargo xtask tokens --check` |

```mermaid
flowchart LR
    BIN["실행파일 조립"] -->|"의존"| ADP["adapters"]
    BIN -->|"의존"| APP["app"]
    BIN -->|"의존"| DOM["domain"]
    TRAYBIN["트레이 실행파일 조립"] -->|"의존"| ADP
    TRAYBIN -->|"의존"| APP
    ADP -->|"의존"| APP
    ADP -->|"의존"| DOM
    APP -->|"의존"| DOM
```

- domain·app은 바깥 레이어 타입을 알지 못한다. 레이어 경계에서는 domain·app 값과 tokio 입출력 trait를 넘긴다.
- axum 요청·tungstenite 메시지·TOML 값은 app에 넘기지 않는다.
- 대기·활성·최근 종료·관리 세션 상태는 메모리에만 둔다([ADR-0003](../decisions/ADR-0003-single-instance-memory-state.md)).
- 이 구조에서 벗어나려면 [ADR](../decisions/AGENTS.md)을 작성한다.

## 2. 코드 위치와 구성요소

모든 행은 현재 파일이다. 작은 보조 모듈은 함께 묶었다. `코드 위치` 칸에서는 경로 뒤에 그 경로가 정의하는 심볼을 쓴다. `tests/code_map.rs`는 §2의 경로·심볼, §3의 모든 진입점 호출 체인, §4의 모든 인접 단계 사이에 있는 파일 단위 사용 근거를 검사한다. 주석·문자열과 정의 자체는 호출 근거가 아니다. 책임 문장의 의미와 실제 소유권은 사람이 대조한다.

### 2.1 domain

| 코드 위치 | 구성요소 | 주된 책임 | 맡지 않는 책임 | 의존 대상 | 모듈 설계 |
| --- | --- | --- | --- | --- | --- |
| `crates/domain/src/lib.rs` | 모듈 공개 | domain 모듈 경계를 공개한다. | 조립·입출력 | 하위 모듈 | 이 지도 |
| `crates/domain/src/handshake.rs` `HandshakeParser`; `crates/domain/src/relay_id.rs` `RelayId` | 초기 교환 | 250바이트 요청·모드·대상·정확한 ID를 해석한다. 후속 데이터는 소비하지 않는다. | 소켓·H·HMAC | 주소·대상 문법 | [초기 교환](initial-exchange.md) |
| `crates/domain/src/matching.rs` `WaitingTable` `RegistrationPolicy` | Mode II 점유 | Waiting·Claimed·Active·Closing 전이와 중복·만료·식별자 일치를 판정한다. 등록마다 Lw·W를 받고 기존 대기의 deadline은 보존한다. | 소켓·실제 permit | RelayId·ConnId·session::Id | [중계 수명](relay-session.md) |
| `crates/domain/src/session.rs` `session::Id` `Transport` `Session` `Session::finish_after_owner_loss`; `crates/domain/src/recent_closed.rs` `recent_closed::List` | 세션·최근 종료 | 양쪽 전송, 최초 종료 원인·부분 쓰기 카운터·EOF·E·최종 요약과 R 상한을 관리한다. Mode I 대상은 TCP다. | 바이트 전달·시각 읽기 | std 값 | [중계 수명](relay-session.md), [관리자 종료](management-terminate.md) |
| `crates/domain/src/target_policy.rs` `TargetPolicy::permits_name` `TargetPolicy::permits_ip` | 대상 정책 | 설정 항목을 해석하고 이름·포트와 최종 IP·포트를 각각 검사한다. | DNS·연결 | allow_list | [설정](config-loading.md), [중계 수명](relay-session.md) |
| `crates/domain/src/entry_point.rs` `ListenerKind` `EntryPoint` `Role`; `crates/domain/src/conn_id.rs` `ConnId` | 리스너·진입점·연결 ID | 중계 리스너 네 개, 리스너·역할 진입점 여섯 개, TCP 고정 역할과 프로세스 안 연결 식별자를 제공한다. | 소켓 수락·로그 출력 | std | [TCP 진입점](tcp-entry-point.md), [WS 진입점](websocket-entry-point.md) |
| `crates/domain/src/allow_list.rs` `AllowList`; `crates/domain/src/deny_list.rs` `DenyList` `DenyEntry`; `crates/domain/src/origin.rs` `Origin`; `crates/domain/src/peer_ip.rs` `PeerIp`; `crates/domain/src/forwarded_for.rs` `client_ip` `ForwardedForError` | 접근 값 | IP 항목 해석·허용 판정·차단 목록의 원문 보존과 차단 판정·Origin 정규화·상대 IP 표기와 신뢰 프록시 전달 주소 도출 | HTTP·소켓 읽기 | std | [설정](config-loading.md), [WS 진입점](websocket-entry-point.md) |
| `crates/domain/src/ticket.rs` `ticket::Claims` `ticket::Policy` `ticket::Key` `ticket::KeyList` `ticket::UseTable` `split_compact` | 접속 ticket 규칙 | JWS 압축 직렬화를 나누고 클레임 대조·시각 판정을 계약 순서로 한다. 공개 키 목록의 `kid` 중복과 두 역할의 같은 키를 판정한다. 역할별 `jti` 사용 기록을 원자적으로 쓰고 만료 기록을 정리한다. | 서명 계산·JSON 해석·파일 읽기·시각 읽기 | entry_point·relay_id·std | [접속 ticket](relay-access-ticket.md) |
| `crates/domain/src/budget.rs` `ConnectionBudget` `budget::Permit` | 연결 예산 | 사용량만 저장한다. `try_acquire`가 받은 현재 L·Lm·Lw로 자리를 확보하고 permit 해제로 반환한다. 상한 하향은 기존 permit을 취소하지 않는다. | 설정 읽기·연결 수락 | std 원자 값 | [연결 상한](connection-limits.md) |
| `crates/domain/src/account.rs` `Password`; `crates/domain/src/admin_session.rs` `admin_session::Table`; `crates/domain/src/login_limit.rs` `LoginLimiter` | 관리 규칙 | 계정·비밀번호·해시 형식, 세션·CSRF 토큰·만료, 로그인 실패 제한 | 해시 계산·파일·시각 읽기 | std | [계정 준비](admin-accounts.md), [관리 세션](management-session.md) |
| `crates/domain/src/ip_info.rs` `CountryCode` `Asn` `Provider` `is_local` | IP 정보 값 | 국가 코드(영문 대문자 두 글자)·ASN(1~4294967295) 형식, `database_type`으로 제공자 판정, 찾지 않는 로컬 주소 판정 | 파일 읽기·찾기·집계 | std | [접속 출처](source-stats.md) |

### 2.2 app

| 코드 위치 | 구성요소 | 주된 책임 | 맡지 않는 책임 | 의존 대상 | 모듈 설계 |
| --- | --- | --- | --- | --- | --- |
| `crates/app/src/lib.rs` | 모듈 공개 | 사용 사례 모듈을 공개한다. | 구현체 주입 | 하위 모듈 | 이 지도 |
| `crates/app/src/ports.rs` `TargetGateway` `RelayIdSource` `SessionIdSource` `RelayStream` `RelayStateSource` `RelaySessionControl` `RelayDenyControl` `AdminSessionSource` `ProcessStatsSource` `IpDbFileGateway` `IpDbLookupGateway` | 외부 기능 경계 | DNS·단일 IP 연결, ID 계산, 전송·종료·maintenance, 상태 조회·관리자 종료·차단 목록 변경 뒤 종료를 정의한다. 계정·입력·해시·시계·토큰·사건 포트와 메트릭 원천인 관리 세션 수·프로세스 값 포트, IP 정보 DB 파일 읽기와 찾기 포트도 정의한다. | 포트 구현·HTTP | domain·tokio trait | [중계 수명](relay-session.md), [관리 조회](management-query.md), [관리자 종료](management-terminate.md), [메트릭](metrics.md), [접속 출처](source-stats.md) |
| `crates/app/src/settings.rs` `Settings` `RelaySettings` `EntryPointSettings` `WsListenerSettings` `WsRoleSettings` `TicketSettings` `TicketRoleSettings` `RecentLogsSettings` `IpInfoSettings` `ListenerPlan`; `crates/app/src/events.rs` `Event` `ShutdownTrigger` | 설정·사건 | v4의 TCP 설정·공유 WS 리스너·역할 설정·역할별 접속 ticket 설정과 공개 키·출발지 IP 차단 목록·최근 로그 상한·IP 정보 DB 경로와 리스너 계획, ops-info 2.3.0의 선택 역할·서버 전송·ticket 사건·IP 정보 DB 사건·`ip_denied` 값을 정의한다. | TOML·JSON 출력·로그 보관 | domain | [설정](config-loading.md), [운영 로그](ops-log.md), [접속 ticket](relay-access-ticket.md) |
| `crates/app/src/relay.rs` `RelayService::handle_connection` `RelayService::dispatch` `PreparedConnection` `TicketBinding` `RelayRuntime` `relay::State` `run_pair` | 중계 소유권 | 초기 교환을 준비하고 Mode I·II로 분기한다. ticket으로 받은 연결의 중계 ID 대조와 세션 만료 시각을 넘긴다. 공유 상태·활성 등록·정리 guard·최종 사건을 소유한다. B·L은 복제하지 않고 이동한다. 초기 교환 시간과 방향별 전송량을 `Metrics`에 기록한다. | 수락·DNS 구현·프레임·ticket 서명 확인 | domain·ports·tokio·metrics | [초기 교환](initial-exchange.md), [중계 수명](relay-session.md), [접속 ticket](relay-access-ticket.md), [메트릭](metrics.md) |
| `crates/app/src/relay.rs` `RelayRuntime::snapshot` `RelaySnapshot` `ActivePeer` `ClosedSessionSnapshot` `HandshakingGuard` | 관리 상태·제어 | 상태 잠금 한 번으로 메타데이터를 복사한다. 실제 peer 주소·전달 주소·초기 교환 수를 보존한다. 최근 종료 항목에는 활성 때의 양쪽 주소·전달 주소와 단조 지속 시간을 붙인다. RelaySessionControl 구현은 세션 소유자에게 종료를 전달한다. | HTTP·스트림 읽기 | Clock·domain·제어 알림 | [관리 조회](management-query.md), [관리자 종료](management-terminate.md) |
| `crates/app/src/relay/handshake.rs` `exchange`; `crates/app/src/relay/target.rs` `dispatch`; `crates/app/src/relay/matching.rs` `dispatch`; `crates/app/src/relay/session.rs` `run_session_controlled` | 처리 단계 | 각각 시작 바이트·H, 정책·C·대상 L, 대기·W·Lw·원자적 매칭, 두 방향 중계·E·관리자 종료·Kw 진행을 맡는다. | OS 소켓·신호·작업 생성 | RelayRuntime·RelayStream·domain | [중계 수명](relay-session.md), [WS 스트림](websocket-stream.md) |
| `crates/app/src/relay.rs` `RelayService::request_shutdown` `RelayService::request_fatal_shutdown` `RelayService::drive_shutdown`; `crates/app/src/lifecycle.rs` `LifecycleService` `Readiness` | 수명 | RelayService는 최초 종료 원인을 유지하며 Running→Grace→Force와 G 감독을 맡는다. LifecycleService는 시작·준비·종료 중·필수 리스너 실패 상태를 제공한다. | OS 신호 수신·소켓 오류 분류 | 공유 상태·시계·watch | [중계 수명](relay-session.md), [상태 리스너](status-listener.md) |
| `crates/app/src/management.rs` `AdminAuth`; `crates/app/src/management/login.rs`; `crates/app/src/management/session.rs` | 관리 인증 | 로그인·실패 제한·세션 검사·CSRF·로그아웃·감사 사건 | HTTP·쿠키 형식 | domain·ports | [관리 세션](management-session.md) |
| `crates/app/src/management/query.rs` `ManagementQueryService`; `crates/app/src/management/terminate.rs` `ManagementTerminateService` | 관리 사용 사례 | 조회 뷰 조립과 활성 상세 검사. 지정 세션 종료 수락·완료 대기·합류 요청 감사 | HTTP·JSON·스트림 소유 | RelayStateSource·RelaySessionControl·Clock | [관리 조회](management-query.md), [관리자 종료](management-terminate.md) |
| `crates/app/src/management/config.rs` `ConfigEditService` `ConfigService` `ConfigFileStore` `ConfigDocumentGateway` `ConfigView` `ConfigPatch` `ConfigEditOutcome` `ConfigGetError` `ConfigEditError`; `crates/app/src/management/config/items.rs` `ConfigItem` `ConfigReloadKind` `config_items` | 설정 보기·편집 | 실행 값·파일 분류·이력을 조회하고 공유 재로드 잠금 안에서 원문 검증→보존 편집→후보 준비→파일 교체→commit을 진행한다. descriptor가 계약 순서·형식·편집 가능 여부를 제공한다. | TOML·SHA·HTTP·실제 파일 쓰기 | SharedReload·Clock·EventSink·파일/문서 포트 | [설정 보기·편집](config-edit.md) |
| `crates/app/src/reload.rs` `SharedReload` `ConfigCandidate` `ConfigPresence` `FileClassification` `LastReload` `reload::Trigger` `ChangeSource` `WatchError`; `crates/app/src/reload/ports.rs` `ReloadFileStore` `ReloadTlsStore` `ReloadTicketKeyStore` `ReloadClock` `RuntimeSettingsSource` | 재로드 경계 | 후보·명시 키·파일 상태·결과 이력, 공유 트랜잭션 잠금과 파일·TLS·ticket 공개 키·시계·실행 값 읽기 포트를 정의한다. | OS 알림·HTTP | domain·settings | [파일 감지](file-watch.md), [설정 보기·편집](config-edit.md) |
| `crates/app/src/reload/service.rs` `ReloadService` `PreparedReload` `dynamic_changed_keys` `restart_required_keys`; `crates/app/src/reload/snapshot.rs` `reload::snapshot::Cell` `ReloadSnapshot` | 재로드 적용 | 부작용 없는 후보 준비·파일 분류와 실패 없는 commit을 나눈다. Settings·presence·TLS를 한 snapshot으로 발행하고 실제 적용 키·trigger·마지막 결과를 기록한다. | 파일 감지·TLS 라이브러리 | 재로드 포트·EventSink | [파일 감지](file-watch.md) |
| `crates/app/src/reload/ticket_keys.rs` `load` `file_key` | ticket 공개 키 적재 | 켠 역할의 공개 키 파일을 읽어 Settings에 넣고 끈 역할의 키를 비운다. 파일 오류와 두 역할의 같은 키를 `ticket_keys_invalid` 진단으로 바꾼다. 시작과 재로드 후보 준비가 같은 함수를 쓴다. | JWKS 해석·파일 감지 | ReloadFileStore·ReloadTicketKeyStore·domain | [접속 ticket](relay-access-ticket.md), [설정](config-loading.md) |
| `crates/app/src/accounts.rs` `AdminService` `list` | 계정 준비 | 계정 진단·변경 절차·목록 | 숨김 입력·잠금·파일 교체 | domain·ports | [계정 준비](admin-accounts.md) |
| `crates/app/src/metrics.rs` `Metrics` `MetricsSink`; `crates/app/src/metrics/service.rs` `MetricsService` `MetricSources`; `crates/app/src/metrics/history.rs` `History` `history::Window`; `crates/app/src/metrics/snapshot.rs` `MetricsSnapshot` `MetricFamily` | 메트릭 | 사건 장식자로 연결·세션·관리 사건을 센다. 초기 교환·대상 연결 시간, 방향별 전송량, ping 시간 초과를 기록한다. 현재 값과 프로세스 값을 모아 계약 순서의 스냅숏을 만든다. 추이는 10초 간격 최근 1시간 360개와, 그 6번째 점마다 넣는 1분 간격 최근 24시간 1440개를 보관한다. | 텍스트·JSON 표현, HTTP, OS 값 읽기, 추이 기록 주기 | EventSink·RelayStateSource·AdminSessionSource·ProcessStatsSource·RuntimeSettingsSource·Clock·domain 예산 | [메트릭](metrics.md) |
| `crates/app/src/ip_info.rs` `IpLookup` `IpInfoService` `IpDbKey` `IpDbStatus` `Fingerprint`; `crates/app/src/sources.rs` `SourceStats` `SourcesSink`; `crates/app/src/sources/report.rs` `SourcesService` `SourceWindow` `sources::Report` | 접속 출처 | 사건 장식자로 중계 연결 시도·거절·중단·세션을 클라이언트 주소와 함께 최대 100,000개 보관하고, 넣을 때 국가·ASN을 찾는다. WS·WSS 수락은 같은 `conn_id`의 다음 사건까지 보류해 전달 주소로 센다. 조회 때 최근 1시간·24시간을 주소·국가·ASN별로 센다. IP 정보 DB 두 칸을 시작 때 읽고 바뀐 파일만 다시 읽으며 키마다 상태를 둔다. | MMDB 해석·파일 감시·HTTP·국가 이름 표시 | EventSink·IpDbFileGateway·IpDbLookupGateway·Clock·domain IP 정보 | [접속 출처](source-stats.md) |

### 2.3 adapters와 실행파일 조립

| 코드 위치 | 구성요소 | 주된 책임 | 맡지 않는 책임 | 의존 대상 | 모듈 설계 |
| --- | --- | --- | --- | --- | --- |
| `crates/adapters/src/lib.rs` | 모듈 공개 | 외부 연결 구현을 공개하고 HTTP 보조 모듈은 비공개로 둔다. | 업무 규칙 | 하위 모듈 | 이 지도 |
| `crates/adapters/src/net.rs` `TcpEntryPoint` `TcpRelayStream` `accept_connections` `AllowSource` `AcceptedSettings`; `crates/adapters/src/target.rs` `TcpTargetGateway` | TCP | 바인드·공유 수락·현재 IP/L 판정과 CAS, 수락 B/H/U/K를 `AcceptedSettings`로 보존, 공통 초기 교환→dispatch 호출, Linux 오류 분류, DNS와 새 대상 소켓의 현재 K 적용 | 매칭·대상 정책 | app·domain·tokio·socket2 | [TCP 진입점](tcp-entry-point.md), [중계 수명](relay-session.md) |
| `crates/adapters/src/listener.rs` `Listener` `SupervisedListener` `ListenerError` `is_fatal_accept_error` | 리스너 감독 | 취소 가능한 수락 포트, OS별 복구 불가 오류 분류, 최초 장애의 감독 채널 전달 | 재시도 횟수·G·프로세스 종료 판정 | tokio·std 소켓 오류 | [상태 리스너](status-listener.md), [TCP 진입점](tcp-entry-point.md) |
| `crates/adapters/src/websocket.rs` `WsEntryPoint` `check_upgrade` `exchange_handshake`; `crates/adapters/src/upgrade.rs` `read_head` `check` | WS·WSS 진입점 | 공유 리스너 수락·WSS 협상, 경로별 역할과 해당 Origin/IP·M/Kw 검사, 101 뒤 H 읽기와 suffix·선택한 진입점의 공통 서비스 인계 | Repeater 해석·전달 헤더 판정 | app·TLS·헤더 도구 | [WS 진입점](websocket-entry-point.md) |
| `crates/adapters/src/ticket.rs` `TicketJwksStore`; `crates/adapters/src/ticket/jwks.rs`; `crates/adapters/src/ticket/jws.rs` `verify` | 접속 ticket 어댑터 | 공개 키 파일(JWKS)의 크기·키 수·P-256 좌표 해석, JWS 헤더·중복 멤버·ES256 R‖S 서명·클레임 자료형 확인 뒤 domain 정책 호출. 서명 통과 뒤에만 `jti`를 거절에 담는다 | 사용 기록·101 뒤 대조·파일 감시 | aws-lc-rs·serde_json·domain·app 포트 | [접속 ticket](relay-access-ticket.md) |
| `crates/adapters/src/websocket_stream.rs` `WsRelayStream`; `crates/adapters/src/websocket_stream/frame.rs` `FrameDecoder`; `crates/adapters/src/websocket_stream/keepalive.rs` `Keepalive` | WS 스트림 | 페이로드 청크·마스크·분할·논리 M·같은 방향 B·제어 프레임·Close와 고정 Ping·Pong 기한 FIFO. `count_ping_timeouts`로 받은 메트릭에 pong 대기 만료를 센다 | H·C·W·E·G 판정·사건 | RelayStream·tokio·헤더 도구·app 메트릭 | [WS 스트림](websocket-stream.md), [메트릭](metrics.md) |
| `crates/adapters/src/websocket_stream/tests.rs` | WS 내부 시험 | 메모리 스트림·부분 쓰기·M/B·제어·Close·Kw 회귀 시험 | 실제 외부 뷰어 | 테스트 전용 tokio | [WS 스트림 7절](websocket-stream.md#7-테스트-계획) |
| `crates/adapters/src/tls.rs` `load_acceptor` `RustlsTlsStore` `TlsSource`; `crates/adapters/src/tls_listener.rs` `TlsListener` | TLS | 파일 검사·후보 acceptor·실행 중 스냅샷 선택·접속별 협상 | 관리 인증 | rustls·tokio-rustls·app | [TLS](tls.md), [관리 리스너](management-listener.md) |
| `crates/adapters/src/management_http.rs` `ManagementListener` `ManagementServices` `DashboardHints` `answer` `static_answer`; `crates/adapters/src/dashboard_assets.rs` `ASSETS` `find_asset` | 관리 HTTP·정적 파일 | 관리 리스너와 API 분기, 보호 경로 세션 검사, 정확한 내장 파일 표, `DashboardHints`의 동적 E+5 힌트 계산, 응답 보안 헤더 | 관리 업무 규칙 | app·axum·TLS | [관리 리스너](management-listener.md) |
| `crates/adapters/src/management_http/session_api.rs` `answer`; `crates/adapters/src/management_http/query_api.rs` `answer`; `crates/adapters/src/management_http/terminate_api.rs` `answer`; `crates/adapters/src/management_http/config_api.rs` `answer`; `crates/adapters/src/management_http/logs_api.rs` `answer`; `crates/adapters/src/management_http/metrics_api.rs` `answer` | 관리 API 어댑터 | 인증→PATCH 포함 CSRF→경로·메서드·입력 검증, 서비스 호출, 계약 JSON·쿠키. 설정 GET/PATCH는 spawn_blocking에서 실행하고 PATCH 본문은 64KiB로 제한한다. 최근 로그는 링 버퍼에서 조건 검색·페이지네이션한다. 메트릭은 `history_window`·`history_after`를 검사하고 스냅숏과 고른 기간의 추이를 JSON으로 낸다. 종료 수락 뒤 완료 대기에만 U를 멈춘다. | 상태·스트림·파일 소유 | app 관리 서비스·app 메트릭·axum·serde_json | [관리 세션](management-session.md), [조회](management-query.md), [종료](management-terminate.md), [설정 편집](config-edit.md), [메트릭](metrics.md) |
| `crates/adapters/src/status_http.rs` `StatusListener`; `crates/adapters/src/admission.rs` `AdmittingListener` `AdmittedAddr`; `crates/adapters/src/request_deadline.rs` `DeadlineListener` `IdleTimerHandle` | 상태·수락·기한 | /livez·/readyz와 `[metrics] enabled`일 때의 /metrics, 공유 Lm의 현재 상한 읽기·CAS, `AdmittedAddr`로 수락 U 메타데이터 전달, 관리 요청 U와 종료 대기 일시 정지 | 준비 상태 전이·메트릭 값 | app·domain·axum·tokio | [상태 리스너](status-listener.md), [관리 리스너](management-listener.md), [메트릭](metrics.md) |
| `crates/adapters/src/metrics_text.rs` `encode`; `crates/adapters/src/process_stats.rs` `OsProcessStats`; `crates/adapters/src/process_stats/linux.rs`; `crates/adapters/src/process_stats/windows.rs` | 메트릭 표현·프로세스 값 | 스냅숏을 Prometheus 텍스트 0.0.4로 바꾼다. Linux `/proc/self`와 Windows Win32 API로 CPU 시간·메모리·스레드·열린 파일 기술자 또는 핸들 수를 읽는다. `process_stats/windows.rs`는 이 crate의 직접 unsafe 파일이다 | 메트릭 기록·경로 판정 | app 메트릭·std·windows-sys | [메트릭](metrics.md), [Rust 컨벤션](../conventions/rust.md#21-unsafe-예외) |
| `crates/adapters/src/ip_db.rs` `MmdbFileGateway` `MmdbLookupGateway` `fingerprint` | IP 정보 DB 읽기 | 256 MiB 상한·전체 읽기·내용 해시, `maxminddb` 검사, 앞쪽 레코드로 국가·ASN 필드 형식 결정. 오류 문장에 경로와 파일 내용을 넣지 않는다 | 감시·교체 시점·집계 | app 포트·maxminddb·serde_json | [접속 출처](source-stats.md) |
| `crates/adapters/src/management_http/sources_api.rs` `answer` | 접속 출처 API | `GET /api/v1/sources`의 메서드·폴링 헤더·본문·`window` 검사와 보고서 JSON 직렬화. 인증은 `session_api.rs`가 먼저 한다 | 집계·DB 읽기 | app 접속 출처·axum·serde_json | [접속 출처](source-stats.md), [관리 리스너](management-listener.md) |
| `crates/adapters/src/test_support.rs` `metrics_service` | 단위 시험 보조 | 빈 중계 상태·관리 세션과 고정 프로세스 값으로 `MetricsService`를 만든다. `cfg(test)`에서만 컴파일한다 | 제품 코드 경로 | app 메트릭 | [메트릭](metrics.md) |
| `crates/adapters/src/config_file.rs` `load` `load_candidate` `parse_candidate` `load_admin` `read_tcp_listener` `read_websocket_listener` `read_websocket_role` `read_recent_logs` `read_ip_info`; `crates/adapters/src/config_file/reader.rs`; `crates/adapters/src/config_file/listen.rs`; `crates/adapters/src/config_file/alias.rs`; `crates/adapters/src/toml_text.rs` | 설정 읽기 | v4의 부모 listen/TLS/trusted_proxies와 역할별 enabled/allow/Origin, 최근 로그 상한, `[ip_info]` 두 경로를 검증한다. 시작과 후보는 같은 바이트에서 Settings·presence를 만든다. | 재로드 판정·XFF 해석·로그 보관·DB 파일 읽기 | app·domain·toml | [설정](config-loading.md) |
| `crates/adapters/src/config_edit.rs` `FsConfigFileStore` `TomlConfigDocumentGateway` `edit_change` | 설정 파일 편집 | SHA-256 revision, 중첩 역할 테이블·dotted/inline 키의 source span 보존 편집, 임시 파일 동기화→원본 revision 재확인→rename 교체 | 후보 수용·인증·HTTP | app 포트·toml_edit·aws-lc-rs·std 파일 | [설정 보기·편집](config-edit.md) |
| `crates/adapters/src/accounts_file.rs` `load`; `crates/adapters/src/accounts_file/store.rs` `AccountsFile`; `crates/adapters/src/accounts_file/hasher.rs` `Argon2PasswordHashGateway` `Argon2PasswordVerifyGateway` | 계정 파일 | 읽기·검증·잠금·원자적 교체·Argon2id 생성과 검증 | 계정 규칙 | app 포트·toml·argon2 | [계정 준비](admin-accounts.md), [관리 세션](management-session.md) |
| `crates/adapters/src/file_watch.rs` `register` `RegisteredWatch` `ReloadWatcher` `FsReloadFileStore` `StartupFileStore` `SystemReloadClock` `attach_ip_info`; `crates/adapters/src/file_watch/feed.rs` `ChangeQueue` `NotifyWatchGateway` | 변경 감지 | OS 알림·유실 재검사·주기 확인·안정화·세대 관리·후보 읽기. IP 정보 DB 파일의 내용 해시를 비교하고, 설정 후보 처리 뒤 바뀐 DB 경로로 다시 읽기를 부른다. DB 디렉터리는 선택 등록이고 알림 오류에서 DB 경로를 뺀다 | 후보 수용 판정·DB 형식 검사 | notify·tokio·app 재로드·app IP 정보 | [파일 감지](file-watch.md), [접속 출처](source-stats.md) |
| `crates/adapters/src/ops_log.rs` `JsonLinesEventSink` `LogEntry` `RecentLogs` `format_line`; `crates/adapters/src/clock.rs` `SystemClock` `timestamp`; `crates/adapters/src/crypto.rs` `RelayIdKey` `SessionIdKey` `SystemTokenSource` | 운영 기반 | 사건 JSON Lines와 순서 있는 필드 목록, 최근 로그 메모리 링 버퍼, UTC와 단조 시각, ID HMAC·세션 ID 순열·토큰 난수. 같은 출력 잠금 안에서 보관 순번과 줄 순서를 정한다. | 사건 의미·매칭 정책 | app 포트·serde_json·aws-lc-rs | [운영 로그](ops-log.md), [중계 수명](relay-session.md) |
| `crates/adapters/src/terminal.rs`; `crates/adapters/src/terminal/windows_console.rs` | 터미널 | 숨김 입력·확인·Ctrl+C, Windows 콘솔 모드 저장·복구 | 비밀번호 규칙 | rpassword·tokio signal·windows-sys | [계정 준비](admin-accounts.md) |
| `crates/adapters/src/windows_service.rs` `Scm` `Installed` `run` `ServiceSession` `StatusReporter` `StopRequest` | Windows SCM | 서비스 등록·해제·제어 처리기·상태와 checkpoint 보고 | G 계산·VNC Relay 시작 순서 | windows-service·tokio·security | [Windows 서비스](windows-service.md) |
| `crates/adapters/src/windows_service/security.rs` `Operator` `lookup` `grant` `LocalMemory` | 서비스 접근 권한 | 운영자 계정 SID 조회·서비스 DACL에 권한 추가·Win32 메모리 해제. 서비스의 직접 unsafe 경계다. | 파일 ACL 변경·트레이 메뉴 | windows-sys | [Windows 서비스](windows-service.md), [Rust 컨벤션](../conventions/rust.md#21-unsafe-예외) |
| `src/main.rs` `main`; `src/cli.rs` `parse`; `src/admin.rs` `run` | CLI 조립 | 명령·옵션·진단·종료 코드, admin 포트 주입 | 계정 규칙 | clap·app·adapters | [시작](serve-startup.md), [계정 준비](admin-accounts.md) |
| `src/serve.rs` `run` `start` `Host` `check_service_files` `listen_until_shutdown` `config_management` `generate_startup_keys` `ShutdownRequest` `Requests` `HostStatus` `announce_ready` `wait_for_shutdown` `begin_process_shutdown` `begin_relay_shutdown` `finish_relay_shutdown` `sample_history` | VNC Relay 조립 | 터미널·서비스의 같은 시작 경로와 설치 전 파일 검사. 같은 reload cell/source와 SharedReload를 reader·watcher·설정 서비스에 주입한다. `Metrics`·`MetricsSink`·`MetricsService`를 만들어 주입하고 준비됨 뒤 10초 추이 기록 작업을 돌린다. `SourceStats`·`SourcesSink`·`IpInfoService`·`SourcesService`를 만들고 리스너 바인드 전에 IP 정보 DB를 처음 읽는다. 현재 G·첫 원인·종료 요청·SCM 상태·작업 회수를 연결한다. | 매칭·바이트 전달·OS 오류 분류 | 제품 crate·tokio | [시작](serve-startup.md), [Windows 서비스](windows-service.md), [파일 감지](file-watch.md), [설정 편집](config-edit.md), [중계 수명](relay-session.md), [메트릭](metrics.md), [접속 출처](source-stats.md) |
| `crates/adapters/src/file_watch.rs` `reopen_log`; `crates/adapters/src/ops_log.rs` `JsonLinesEventSink::reopen` `file_path` | 로그 파일 교체 | 재로드와 분리한 로그 알림·Dp 재열기, 같은 줄 쓰기 잠금의 핸들 교체, 실패 연속 구간 첫 경고·사건 | 로그 보관·압축·삭제 | notify·tokio·app 사건 | [운영 로그](ops-log.md), [파일 감지](file-watch.md) |
| `src/service.rs` `run` `install` `install_with` `ServiceInstallGateway` `uninstall` `run_service` `ServiceError` | 서비스 명령 조립 | 설치 전 검사·등록 순서·되돌림·진단·종료 코드를 연결한다. `ServiceInstallGateway`의 제품 구현은 Scm이다. | SCM 직접 호출·중계 규칙 | cli·serve·adapters | [Windows 서비스](windows-service.md) |
| `crates/tray/Cargo.toml`; `crates/tray/src/main.rs` `main` `run`; `crates/tray/src/single_instance.rs` `acquire` | 트레이 진입·단일 인스턴스 | Windows GUI 실행파일과 사용자별 파일 잠금. 중복 프로세스는 UI 생성 전에 성공 종료한다. | 서비스 설치·해제 | std·ui | [Windows 트레이](windows-tray.md) |
| `crates/tray/src/ui.rs` `run` `Items` `icon` `brand_mark_rgba`; `crates/tray/src/message_loop.rs` `run` | 트레이 UI | 한 스레드의 아이콘·기본 메뉴·응답 반영·Win32 메시지 펌프. 아이콘은 대시보드 브랜드 표식을 RGBA로 그린다. message_loop만 이 crate의 직접 unsafe 파일이다. | 느린 외부 I/O | tray-icon·windows-sys·worker·rules·copy | [Windows 트레이](windows-tray.md) |
| `crates/tray/src/worker.rs` `spawn` `refresh` `perform` `read_config` `probe_readyz` `Snapshot` `Request` `Reply` | 트레이 작업 | 직렬 SCM 조회·시작·중지, 설정 읽기, 1초 readyz, 탐색기 열기·Run 토글. 2초 주기와 동작 직후 조회 | GUI 객체·관리 API | app·adapters·windows-service·std·registry·rules | [Windows 트레이](windows-tray.md) |
| `crates/tray/src/rules.rs` `State` `Reason` `Pending` `config_path` `dashboard_url` `connect_address` `language_tag` `run_value_matches`; `crates/tray/src/copy.rs` `Language` `Text`; `crates/tray/src/registry.rs` `language` `sign_in` `set_sign_in` | 트레이 규칙·문구·레지스트리 | 상태·1077 생략·활성 표·등록 명령 해석·주소·언어·Run 값 판정과 안전한 레지스트리 접근 | SCM 상태 소유·GUI | std·windows-service 값·windows-registry | [Windows 트레이](windows-tray.md) |

### 2.4 개발 도구와 정적 대시보드

| 코드 위치 | 구성요소 | 주된 책임 | 맡지 않는 책임 | 의존 대상 | 모듈 설계 |
| --- | --- | --- | --- | --- | --- |
| `xtask/src/main.rs` `main`; `xtask/src/cargo.rs` `metadata`; `xtask/src/layers.rs` `check` | 도구 진입·의존 검사 | 하위 명령 선택, Cargo 메타데이터, 허용 crate·버전 요구 검사 | 제품 실행 | std·serde_json | [xtask](xtask.md) |
| `xtask/src/scenarios.rs` `run` `locate`; `xtask/src/scenarios/spec.rs` `parse`; `xtask/src/scenarios/markers.rs` `scan`; `xtask/src/scenarios/test_run.rs` `run`; `xtask/src/scenarios/report.rs` `Report` | 시나리오 보고 | 수용 표·표식·Cargo 테스트 결과 연결과 부분·미연결·실패 판정 | 책임 문장 의미 판정 | Cargo 출력·std | [xtask](xtask.md) |
| `xtask/src/tokens.rs` `run`; `xtask/src/tokens/front_matter.rs` `parse_document`; `xtask/src/tokens/screen_css.rs` `check`; `xtask/src/tokens/shared.rs` `write` `check`; `xtask/src/tokens/fonts.rs` `write` `check`; `xtask/src/dashboard_serve.rs` `run` | 대시보드 도구 | 토큰·`@font-face` 생성·`web/dashboard/`와 `web/help/`의 CSS 검사·로그인 공통 복사본과 글꼴 복사본 대조·루프백 미리보기 | 제품 HTTP 제공 | std·로컬 정적 서버 | [xtask](xtask.md) |
| `xtask/src/notices.rs` `run` `render` `collect_texts` | 배포 의존성 고지 | 두 대상의 일반·빌드 의존성 합집합과 고지 전문, 내장 글꼴 라이선스 전문 생성·대조 | 허용 라이선스 판정·프로젝트 MIT 고지 확정 | Cargo 출력·std·serde_json | [xtask](xtask.md), [라이선스 검사](../how-to/check-dependency-licenses.md) |
| `xtask/src/package.rs` `run` `check_version` `sha256` | 배포 묶음 | 실행한 OS의 release 빌드·고지 대조·묶음 압축·SHA-256 파일, 버전 형식 검사 | Release 게시(GitHub Actions `release` 작업) | Cargo·OS `tar`·std | [xtask](xtask.md), [릴리스 how-to](../how-to/release.md) |
| `xtask/src/static_server.rs` `Site` `bind` `run` `percent_decode` | 로컬 정적 서버 | 두 미리보기 명령의 루프백 바인드, 요청 해석, 마운트 아래 경로 검사, 이동·404·응답 헤더 | 제품 HTTP 제공, 동시 요청 처리 | std | [xtask](xtask.md) |
| `xtask/src/help_site.rs` `run` `LANGUAGES`; `xtask/src/help_site/checks.rs` `check` `chapters` `check_book` `check_references`; `xtask/src/help_site/html.rs` `start_tags` `Tag`; `xtask/src/help_serve.rs` `run` | 도움말 사이트 도구 | mdBook 0.5.4 확인, 책 모으기와 빌드, 사이트 루트·토큰·글꼴 복사, 장 목록·제목·링크·그림·외부 자원 검사, `/vnc-relay/` 미리보기 | Pages 게시(GitHub Actions `help` 워크플로), 브라우저 동작 시험 | mdBook·std·토큰 생성·배포 묶음 복사·로컬 정적 서버 | [xtask](xtask.md), [도움말 게시](../how-to/publish-help.md) |
| `xtask/src/ticket.rs` `parse` `run` `write_keys` `load_key` `issue` | 시험용 접속 ticket | 역할별 P-256 키 쌍과 공개 키 JWKS·개인 JWK 파일 생성, ES256 ticket 서명 | 운영 발급·운영 키 보관, ticket 확인 | aws-lc-rs·serde_json·std | [xtask](xtask.md), [수동 운영 3.10.1절](../how-to/operate-relay.md#3101-시험용-키와-ticket으로-확인하기) |
| `docs/help/ko/`; `docs/help/en/`; `web/help/theme/`; `web/help/site/` | 도움말 원본 | 언어별 책 원문·그림·책 설정, 두 책이 함께 쓰는 테마(머리·상단 막대·CSS·스크립트), 사이트 루트(언어 선택·없는 페이지·공통 자원) | 기준 문서, 대시보드 화면 | mdBook·브라우저 | [도움말 사이트 스펙](../specs/help-site.md), [도움말 작성 규칙](../help/AGENTS.md) |
| `web/dashboard/app/index.html`; `web/dashboard/app/main.js`; `web/dashboard/app/router.js`; `web/dashboard/app/shell.js`; `web/dashboard/app/operations.js`; `web/dashboard/app/session.js`; `web/dashboard/app/settings.js`; `web/dashboard/app/logs.js`; `web/dashboard/app/metrics.js`; `web/dashboard/app/sources.js`; `web/dashboard/app/sources-deny.js` | 화면·라우팅 | 부팅·다섯 항목 셸·운영 현황·세션 상세·설정 보기·동적 설정 편집(차단 목록 입력 포함)·최근 로그·메트릭(`mountMetrics`, 추이 기간 선택)·접속 출처(`mountSources`, 집계 기간 선택, 주소 차단·해제 확인과 결과 알림)·화면 전환. `sources-deny.js`는 차단·해제의 설정 읽기와 전체 목록 `PATCH`, 실패 분류를 DOM 없이 한다 | VNC Relay 규칙 | 공통 JS·관리 API | [대시보드 컴포넌트](dashboard-components.md), [메트릭 화면](dashboard-operations-overview.md#17-메트릭-scr-007), [접속 출처 화면](dashboard-operations-overview.md#18-접속-출처-scr-008) |
| `web/dashboard/app/api.js`; `web/dashboard/app/query.js`; `web/dashboard/app/model.js`; `web/dashboard/app/settings-model.js`; `web/dashboard/app/metrics-model.js`; `web/dashboard/app/sources-model.js`; `web/dashboard/app/panels.js`; `web/dashboard/app/format.js`; `web/dashboard/app/copy.js`; `web/dashboard/app/language.js` | 화면 공통 상태 | API 통신·조회 모델·v4 편집 구역 순서(차단 목록은 접근 정책 구역)·줄 진단 대응·양쪽 전송 경로·전달 주소·목록별 성공 개수·문구·언어. 대기·최근 종료 목록의 주소·시각 셀과 세션 로그 링크(`logsLink`)를 만든다. 최근 로그는 필터·증분·이전 커서와 다운로드 요청을 분리한다. 메트릭은 추이 기간 값(`HISTORY_WINDOWS`)·기간별 응답 해석(`parseMetrics`)·추이 합치기(`mergeHistory`)·핵심 지표·차트 계열(`buildCharts`)·분포·원인 표 계산을 DOM 없이 한다. 접속 출처는 응답 해석(`parseSources`)·요약 값·표 개수·출처 표시·국가 이름(`countryLabel`)·차단 상태 칸 판정(`denyCell`)과 차단·해제 목록 계산을 DOM 없이 한다 | 중계 상태 소유 | 관리 API·브라우저 | [대시보드 컴포넌트](dashboard-components.md), [운영 현황 필드 매핑](dashboard-operations-overview.md#10-계약-필드-매핑), [최근 로그 흐름](dashboard-operations-overview.md#16-최근-로그-scr-006), [메트릭 화면](dashboard-operations-overview.md#17-메트릭-scr-007), [접속 출처 화면](dashboard-operations-overview.md#18-접속-출처-scr-008) |
| `web/dashboard/app/components/`; `web/dashboard/app/styles/`; `web/dashboard/app/app.css`; `web/dashboard/app/tokens.css`; `web/dashboard/app/fonts/` | 공통 표시 | 컴포넌트·공통 스타일·화면 스타일·생성 토큰·글꼴 복사본 | VNC Relay 권한 | 브라우저 | [프런트엔드 컨벤션](../conventions/frontend.md) |
| `web/dashboard/login/index.html`; `web/dashboard/login/main.js`; `web/dashboard/login/login.js`; `web/dashboard/login/login.css`; `web/dashboard/login/components/`; `web/dashboard/login/styles/`; `web/dashboard/login/language.js`; `web/dashboard/login/tokens.css`; `web/dashboard/login/fonts/` | 로그인 | 세션 없는 로그인 화면과 tokens가 만드는 공통·글꼴 복사본 | 보호된 app 파일 직접 참조 | 관리 세션 API | [대시보드 컴포넌트](dashboard-components.md) |
| `web/dashboard/fonts/` | 글꼴 원본 | Pretendard woff2 원본과 OFL 전문. 제공하지 않는다 | 제공 경로 | 없음 | [프런트엔드 컨벤션 2.4절](../conventions/frontend.md#24-글꼴-파일) |
| `web/dashboard/preview/`; `web/dashboard/tests/` | 개발용 페이지 | 공통 미리보기·가짜 API 브라우저 시험. `logs-scenarios.js`의 `shot-*`는 SCR-006 16개 상태, `settings-scenarios.js`의 `shot-scr004-*`·`shot-scr005-*`는 v4 설정 프레임을 실제 화면 함수로 재현한다. `metrics-fixture.js`는 SCR-007 시험의 최근 1시간·최근 24시간 계약 모양 응답을 만든다 | 제품 번들 제공 | 브라우저·Rust 실행기 | [대시보드 검증](../how-to/verify-dashboard-frontend.md) |
| `web/dashboard/tests/help-link-checks.js` | 도움말 링크 시험 조각 | 여섯 시나리오 페이지가 부르는 checkHelpLink·checkHelpLanguageChange 함수로 SCR-001~007의 링크 속성·이름 구성·배치·언어 갱신을 확인한다 | 외부 도움말 사이트 이동·조회 | 화면 시험 DOM·브라우저 | [대시보드 컴포넌트](dashboard-components.md#도움말-링크-조립) |

### 2.5 통합·시스템 시험

아래 영역은 실제 `/// spec:` 표식에서 모았다. `부분` 여부와 실행 결과는 이 목록에서 판정하지 않는다. domain·app·adapters의 단위 시험은 위 소스 파일 안에도 있다. 표식이 없는 시험은 내부 규칙을 확인한다.

| 코드 위치 | 표식의 스펙·시나리오 영역 |
| --- | --- |
| `tests/cli.rs` `service_commands_are_usage_errors_outside_windows`; `tests/dashboard_assets.rs`; `crates/adapters/tests/accounts_contract.rs` | CLI의 Windows 외 서비스 명령은 operations.md: OPS-081 partial이다. 나머지 CLI·정적 파일 표·계정 계약 내부 검사는 표식이 없다. |
| `tests/code_map.rs` `code_map_paths_and_symbols_resolve_to_current_code` | operations.md: OPS-022. §2 경로·정의와 §3·§4 파일 단위 연결 근거 |
| `tests/dependency_notices.rs` `distribution_notices_match_locked_dependencies_and_license_texts` | operations.md: OPS-021 partial. 오프라인 고지 대조만 확인하며 프로젝트 LICENSE는 확인하지 않는다. |
| `tests/admin.rs` | operations.md: OPS-029·030 |
| `tests/windows_service.rs` `service_run_from_a_terminal_exits_2_without_opening_anything` `install_registers_a_stopped_service_and_uninstall_keeps_the_files` `install_refuses_bad_input_and_leaves_no_registration` `the_scm_runs_the_server_and_a_stop_request_applies_the_grace` `a_start_failure_stops_the_service_with_the_serve_exit_code` | operations.md: OPS-074·075·076·077·080·081. 터미널 직접 run만 기본 실행한다. 실제 등록·해제·시작·G·시작 실패 시험 네 개는 승격이 필요한 `#[ignore]`다. |
| `src/service.rs` `install_runs_the_steps_in_order_and_grants_every_operator` `install_refuses_before_registering_anything` `install_deletes_its_registration_when_a_later_step_fails` `uses_the_start_checks_and_needs_a_log_file` | operations.md: OPS-074·075 partial. 주입한 설치 경계의 순서·실패·되돌림과 실제 파일 검사다. |
| `crates/tray/tests/single_instance.rs` `second_process_exits_successfully_before_creating_an_icon`; `crates/tray/src/rules.rs`; `crates/tray/src/single_instance.rs`; `crates/tray/src/worker.rs` | windows-tray.md: TRAY-002·003·007~012 partial. 잠금·상태·주소·설정 명령·언어·Run 비교·readyz 규칙이다. 실제 메뉴·SCM·로그인 전체의 실행 증거는 아니다. |
| `tests/serve.rs` | operations.md: 시작·종료·L/H·상태·관리 보안·IP·중복 시작. `every_relay_entry_point_accepts_only_its_own_source_ip`는 여섯 역할×여섯 IP의 36쌍과 공유 수락 뒤 역할별 403을 다룬다. `server_only_websocket_roles_open_each_shared_listener`는 서버만 켠 공유 소켓·role 없는 수락 사건을 다룬다. `enabled_websocket_roles_require_their_policy_and_shared_tls_at_startup`는 역할 allow·부모 TLS 필수를 다룬다. 기한 시험은 U/H와 경로 판정 전후 role을 구분한다. |
| `tests/unix_shutdown.rs`; `tests/windows_console.rs`; `crates/testkit/src/shutdown.rs` `ServerProcess` | operations.md: OPS-007~010·042·043(양 OS), OPS-044(Windows). Windows는 MGT-027·OPS-029·OPS-030과 Ctrl+C·Ctrl+Break도 확인한다. OPS-030 시험은 ConPTY 출력에서 제어 순서를 뺀 화면 문자로 비교한다(`crates/testkit/src/log_reopen.rs` `plain`). 공통 본문에는 표식이 없다. |
| `tests/dashboard_browser.rs` | dashboard.md: 컴포넌트·목 응답을 쓰는 DASH-001~022·024~091 부분 또는 전체 표식. 설정 화면(DASH-028~053·091)은 `web/dashboard/tests/settings.html`, 최근 로그 화면(DASH-054~061·063)은 `web/dashboard/tests/logs.html`, 메트릭 화면(DASH-068~081)은 `web/dashboard/tests/metrics.html`, 접속 출처 화면(DASH-082~090)은 `web/dashboard/tests/sources.html`의 계약 기반 가짜 API를 쓴다. `automatic_polls_under_one_second_keep_the_status_marks_in_browser`는 DASH-067이다. 운영 현황·세션·로그의 빠른 자동 조회·느린 조회·수동 조회 상태 표식을 `web/dashboard/tests/operations-scenarios.js`·`session-scenarios.js`·`logs-scenarios.js`로 확인한다. |
| `tests/dashboard_live/main.rs`; `tests/dashboard_live/login.rs`; `tests/dashboard_live/overview.rs`; `tests/dashboard_live/detail.rs`; `tests/dashboard_live/cross.rs`; `tests/dashboard_live/settings.rs`; `tests/dashboard_live/settings_view.rs`; `tests/dashboard_live/settings_edit.rs`; `tests/dashboard_live/settings_recovery.rs`; `tests/dashboard_live/help_screenshots.rs` `capture` | dashboard.md: 실제 로그인·중계·관리 조회·상세·종료·언어·폴링·Si 만료의 DASH-001~014·016~022·024~027, 실제 설정 파일·감시기·`GET`·`PATCH /api/v1/config`를 쓰는 설정 보기·편집의 DASH-028~053. management.md: MGT-040·042·043. `cross.rs`는 실제 화면 8개의 공통 요소도 대조한다. `settings.rs`는 세 설정 모듈의 공통 도우미다. 표식은 최상위 Rust 테스트 함수에만 둔다. `help_screenshots.rs`는 표식 없는 Linux 전용 `#[ignore]` 캡처 도구(`capture_help_screenshots`)다. 실제 VNC Relay 화면 12장을 도움말 그림으로 다시 만든다. |
| `tests/dashboard_live/logs.rs`; `tests/dashboard_live/logs_download.rs`; `tests/dashboard_live/logs_states.rs`; `tests/dashboard_live/logs_accessibility.rs`; `tests/dashboard_live/transports.rs` | dashboard.md: DASH-054~063. 실제 사건·로그 GET과 화면 필드·필터·검색·커서·증분을 대조한다. 다운로드는 CDP가 정한 폴더의 파일과 완료 사건을 읽는다. 실패·실제 300초 유휴 만료, 두 폭·두 언어의 키 입력, TCP·WS·WSS 양쪽 조합과 전달 주소를 확인한다. 실행 함수와 전체 표식은 `tests/dashboard_live/main.rs`에만 있다. |
| `tests/dashboard_live/metrics.rs` | dashboard.md: DASH-068·076. 실제 VNC Relay에서 메트릭 메뉴 진입·자동 조회 헤더·이탈 뒤 조회 중지와 늦은 응답·재진입 조회·SCR-005 입력 폐기, 401 처리와 자동 조회가 연장하지 않는 실제 300초 유휴 만료를 확인한다. 실행 함수와 표식은 `tests/dashboard_live/main.rs`에만 있다. |
| `tests/dashboard_live/sources.rs` | dashboard.md: DASH-082~085·089~091과 DASH-020 일부. 실제 VNC Relay에서 접속 출처 메뉴 진입·자동 조회·이탈, 생성한 MMDB와 신뢰 프록시 뒤 WebSocket 클라이언트의 값·링크·DB 상태, 주소 차단·해제의 실제 설정 파일 변경과 연결 거절·범위 항목·편집 꺼짐 표시, SCR-005 차단 목록 입력의 경고·VNC Relay 진단, 차단으로 끊긴 세션의 `ip_denied` 표시를 확인한다. 실행 함수와 표식은 `tests/dashboard_live/main.rs`에만 있다. |
| `tests/help_site.rs` | help-site.md: HELP-001~012·014~018. `cargo xtask help-site`로 만든 사이트를 시험 안의 정적 서버(`/vnc-relay/` 마운트, 없는 경로에 `404.html`)에 올리고 CDP 헤드리스 브라우저로 연다. 언어 링크·상단 막대·복사·검색 요소의 공통 스타일도 대조한다. mdBook 0.5.4가 필요하다(`MDBOOK` 또는 `PATH`). |
| `crates/testkit/src/lib.rs` `loopback::bind` `loopback::connect` `loopback::connect_timeout` | 브라우저·배포 예제·로그 회전·종료 시험의 루프백 소켓을 연다. Windows가 자동 포트 할당에 실패하면(10055) 새 소켓으로 한 번 더 시도한다. 지정 포트 재바인드 검사와 이미 연결한 소켓의 송수신은 반복하지 않는다. |
| `crates/testkit/src/live.rs` `Server` `Pair`; `crates/testkit/src/cdp.rs` `Browser`; `crates/testkit/src/dashboard_cdp.rs`; `crates/testkit/src/dashboard_proxy.rs` `Proxy` `Fault` `Traffic`; `crates/testkit/src/browser_port.rs` `bind` | 실제 VNC Relay·중계 소켓·CDP 브라우저·전달 프록시의 시험 자원 소유자. `cdp.rs`는 브라우저 실행·CDP 명령·탐색·조건 대기와 네트워크·다운로드 사건 수집을 맡는다. `dashboard_cdp.rs`는 같은 `Browser`에 대시보드 입력·로그인 동작을 더한다. Enter는 CDP 문자 값 `\r`도 보내 실제 폼 기본 동작을 실행한다. 일반 데이터는 실제 VNC Relay에서 받고, 프록시가 주입한 지연·실패·유실은 별도로 기록한다. `browser_port.rs`는 Chromium이 막는 포트를 건너뛴다. 프록시는 관리 서버 연결 실패를 해당 요청에 기록하고 다음 연결을 받는다. HTTP 요청은 재전송하지 않는다. 공통 모듈에는 표식이 없다. |
| `tests/websocket_browser.rs` `browser_websocket_relays_mode_i_and_ii_over_ws_and_wss_without_novnc_or_websockify` `novnc_repeater_id_completes_rfb_through_ws_and_wss_in_both_server_orders` | websocket.md: WS-020(Chromium 내장 WebSocket과 실제 실행파일의 WS·WSS Mode I·II), WS-025(고정 noVNC 1.7.0 `repeaterID`와 시험 쪽 최소 RFB 서버, `#[ignore]`). 시험 쪽 정적 HTTP 서버가 빈 페이지와 noVNC 파일을 제공한다. |
| `src/serve/listener_tests.rs` `listener_failures_retry_then_drive_fatal_grace_cleanup_and_preserve_requested_races`; `crates/adapters/src/listener.rs` | operations.md OPS-046: 실제 감독 함수·TCP 중계·상태 HTTP에 수락 포트를 연결한 시험, 일시 오류 재시도·치명 오류·최초 종료 원인·G 정리. 어댑터 내부 시험은 실제 OS 수락 오류와 분류를 확인한다. |
| `tests/management_query.rs` | management.md: MGT-001~007·013·015·016·021·023·024·026. operations.md: OPS-033 |
| `tests/management_session.rs` | management.md: MGT-017·020·027. operations.md: OPS-029, OPS-003 부분(계정 파일 내용 변경의 재시작 뒤 반영) |
| `tests/management_terminate.rs` | management.md: MGT-008~014·023. relay.md: RLY-020. operations.md: OPS-011 |
| `tests/relay_entry_scenarios.rs` | relay.md: RLY-001~005·022·023. operations.md: OPS-039 |
| `tests/relay_target_scenarios.rs` | relay.md: RLY-007~009. operations.md: OPS-023 |
| `tests/relay_matching_scenarios.rs` | relay.md: RLY-012~016. operations.md: OPS-005 |
| `tests/relay_log_scenarios.rs`; `tests/relay_dead_peer_linux.rs` | 로그: operations.md OPS-011·012, relay.md RLY-027. 단절: relay.md RLY-025·026 |
| `tests/reload.rs` | operations.md: OPS-003·024~026·035·038·040·070~072·092. websocket.md: WS-022 |
| `tests/ticket_system/main.rs`; `tests/ticket_system/ticket_server.rs` `Server` `Ws` | 실제 실행파일의 접속 ticket. websocket.md: WS-038·046. relay.md: RLY-029~032. management.md: MGT-052. operations.md: OPS-073. `ticket_server.rs`는 ticket을 켠 실제 VNC Relay·WS 클라이언트·관리 API 도우미와 `sx` 만료를 단조 시계로 재는 `sx_deadline`·`assert_closed_between`을 두며 표식이 없다. 서명은 `vnc-relay-testkit`의 `ticket` 모듈(`crates/testkit/src/ticket.rs`)을 쓴다 |
| `crates/adapters/tests/config_contract.rs` | operations.md: OPS-001·034·038·040·070·092, OPS-095 partial |
| `crates/adapters/tests/management.rs` | operations.md: OPS-006·029·033·034·036·072. management.md: MGT-012~014·017~020·022·025·027·053·056·058·059·061. dashboard.md: DASH-014 |
| `crates/adapters/tests/ops_info_contract.rs` | relay.md: 초기 교환·대상·대기·세션 사건. operations.md: 상한·정리·로그·상태·종료 원인, `/metrics`의 OPS-082~084·094, IP 정보 DB 사건의 OPS-096·097 partial. management.md: MGT-009·023. websocket.md: WS-008·010·019·038~043·045 |
| `tests/metrics.rs` | operations.md: OPS-082·083·085~088·090~092. management.md: MGT-057·058·061. 실제 실행파일에 중계·관리 요청을 보낸 뒤 `/metrics` 텍스트와 메트릭 API 값을 대조한다. `metrics.enabled`를 끈 실행과 켠 실행을 함께 확인한다 |
| `tests/sources.rs` | operations.md: OPS-096~099 partial. management.md: MGT-062~064 partial. 실제 실행파일에 생성한 MMDB 시험 파일을 주고 TCP·WS 중계·신뢰 프록시 요청을 보낸 뒤 `GET /api/v1/sources`의 주소·국가·ASN 수와 DB 상태, 파일 교체 뒤 다시 읽기, 쓸 수 없는 DB의 경고와 시작 계속, DB 없는 새 프로세스의 빈 통계를 확인한다 |
| `tests/deny.rs` | relay.md: RLY-033·034 partial. websocket.md: WS-047·048 partial. management.md: MGT-065·066 partial. operations.md: OPS-100·101 partial. 실제 실행파일의 파일 재로드·설정 편집으로 차단 목록을 바꾸고 TCP 수락 거절, 대기·활성 연결의 `ip_denied` 종료와 WS close 4014, 업그레이드 403, 접속 출처의 차단 필드, 겹침 시작 실패(종료 코드 3)를 확인한다 |
| `crates/adapters/tests/ip_db.rs`; `crates/testkit/src/mmdb.rs` | operations.md: OPS-096 partial. 세 제공자 형식의 MMDB 시험 파일을 만들어 `MmdbFileGateway`의 제공자 판정·국가·ASN·AS 이름 찾기, 필드 없는 파일의 `supports` 거짓, `file_unreadable`·`file_too_large`·`invalid_format`과 경로 없는 `detail`을 확인한다. `mmdb.rs`는 문서용 주소와 RFC 5398 ASN만 쓰는 MMDB 작성기이며 표식이 없다 |
| `crates/adapters/tests/websocket_ticket.rs`; `crates/adapters/tests/relay_ticket.rs`; `crates/testkit/src/ticket.rs` `Signer` | websocket.md: WS-037~046. relay.md: RLY-029~032. management.md: MGT-052. `ticket.rs`는 시험용 ES256 서명과 JWKS를 만들며 표식이 없다 |
| `crates/adapters/tests/relay_delayed_cleanup_scenarios.rs`; `crates/adapters/tests/relay_stream_scenarios.rs`; `crates/adapters/tests/tcp_target.rs` | 각각 relay.md RLY-016, RLY-017~019·021, RLY-009·019 |
| `crates/adapters/tests/relay_state_space.rs` | relay.md: RLY-005·023 등 partial. 실제 중계 서비스와 WS 스트림에 스크립트 소켓을 붙이고, 짧은 동작 순서를 모두 실행해 중계 불변조건을 확인한다 |
| `crates/adapters/tests/tls.rs`; `crates/adapters/tests/websocket.rs` | TLS: operations.md OPS-036, websocket.md WS-013. WS 진입점: websocket.md 업그레이드·Origin·IP·TLS, operations.md U·종료·TLS·허용 목록, relay.md RLY-005 |
| `crates/adapters/tests/websocket_relay.rs`; `crates/adapters/tests/websocket_scenarios.rs` | websocket.md: 실제 중계·M/B·제어·Close·Kw·인증 경계. relay.md: 초기 교환·중계·half-close·E·모드. operations.md: OPS-006·023 |
| `tests/log_reopen.rs`; `crates/testkit/src/log_reopen.rs`; `tests/windows_console.rs`; `crates/adapters/src/file_watch/reopen_tests.rs` | operations.md OPS-045: 실제 바이너리의 회전 전후 줄 보존·첫 실패 진단·복구·정상 종료, 주입한 알림·시계의 Dp·실패 연속 구간 |
| `examples/relay.toml`; `tests/distribution.rs`; `crates/testkit/src/distribution.rs`; `tests/windows_console.rs` | operations.md OPS-019·OPS-031: 실제 설정 로더의 비밀 없는 예시, 예시의 모든 키·기본값 주석과 `config_items` 목록 대조, Linux PTY·Windows ConPTY의 계정 준비→시작→중계→재로드→종료 |
| `tests/performance.rs` | operations.md OPS-017·OPS-018(`#[ignore]`): 실제 실행파일의 TCP·WS·WSS 활성 100세션 측정, 느린 수신자 부하와 새 VNC Relay의 예열·접속·종료 수명 반복의 자원 판정. 기준은 운영 스펙 6절이다. Windows 전용 `handle_snapshot` 모듈은 중계 프로세스의 핸들 목록에서 Event 핸들을 따로 센다(`unsafe` 예외). |

## 3. 진입점

| 진입점 종류 | 코드 위치(파일·심볼) | 시작 조건 | 다음으로 호출하는 곳 |
| --- | --- | --- | --- |
| CLI | `src/main.rs` `main` | 프로세스 실행 | `cli::parse` → `serve::run` 또는 `cli::parse` → `admin::run` 또는 `cli::parse` → `service::run` |
| 서비스 설치·해제 | `src/service.rs` `run` | Windows의 service 명령 | `install` → `install_with` 또는 `uninstall` → `Scm::uninstall` |
| 서비스 실행 | `src/service.rs` `run_service` | SCM의 service run 시작 | `windows_service::run` → `serve::start` |
| SCM 제어 | `crates/adapters/src/windows_service.rs` `service_main`; `src/serve.rs` `Requests::wait` | Stop·Shutdown 제어 채널 | `wait_for_shutdown` → `begin_process_shutdown` |
| 트레이 | `crates/tray/src/main.rs` `main` | Windows GUI 실행파일 시작 | `single_instance::acquire` → `ui::run` → `worker::spawn` |
| TCP | `crates/adapters/src/net.rs` `TcpEntryPoint::run` | 뷰어·서버 수락 | `accept_connections` → `RelayService::handle_connection` → `RelayService::dispatch` |
| WS·WSS | `crates/adapters/src/websocket.rs` `WsEntryPoint::run` | 공유 리스너 수락·TLS·경로별 역할/정책 검사와 101 flush 성공 | `WsRelayStream::new` → `RelayService::handle_connection` → `RelayService::dispatch` |
| 관리 HTTP | `crates/adapters/src/management_http.rs` `answer` | 관리 요청 | `session_api` → `query_api` 또는 `session_api` → `terminate_api` 또는 `session_api` → `config_api` 또는 `session_api` → `logs_api` 또는 `session_api` → `metrics_api` 또는 `session_api` → `sources_api` 또는 `static_answer` |
| 상태 HTTP | `crates/adapters/src/status_http.rs` `StatusListener::run` | 상태 요청 | `LifecycleService::readiness` 또는 `metrics_response` → `MetricsService::snapshot` → `metrics_text::encode` |
| 추이 기록 | `src/serve.rs` `sample_history` | 준비됨 직전 첫 점(`listen_until_shutdown`이 직접), 그 뒤 10초마다 | `MetricsService::sample_history` → `History::push`(6번째 점마다 24시간 추이에도 넣음) |
| 파일 변경 | `crates/adapters/src/file_watch.rs` `ReloadWatcher::run` | OS 알림·주기 확인 | `ReloadService::handle_config_from` 또는 `ReloadService::handle_unreadable` 또는 `IpInfoService::refresh` |
| 종료 신호 | `src/serve.rs` `ShutdownSignal::wait` | Ctrl+C·SIGTERM(Ubuntu)·Ctrl+Break·콘솔 창 닫기(Windows) | `wait_for_shutdown` → `begin_process_shutdown` → `begin_relay_shutdown` → `finish_relay_shutdown` |
| 필수 리스너 장애 | `crates/adapters/src/listener.rs` `SupervisedListener`; `src/serve.rs` `wait_for_shutdown` | 복구 불가 `accept` 오류의 최초 보고 | `wait_for_shutdown` → `begin_process_shutdown` → `LifecycleService::listener_failed` 또는 `wait_for_shutdown` → `begin_process_shutdown` → `RelayService::request_fatal_shutdown` |
| H 기한 | `crates/app/src/relay.rs` `RelayService::handle_connection` | 초기 교환 | `exchange` |
| C 기한 | `crates/app/src/relay/target.rs` `dispatch` | Mode I 대상 연결 | `connect` |
| W 기한 | `crates/app/src/relay/matching.rs` `dispatch` | Mode II 대기 등록 | `wait` |
| E 기한 | `crates/app/src/relay.rs` `run_pair` | 활성 중계·정리 | `run_session_controlled` |
| G 기한 | `crates/app/src/relay.rs` `RelayService::drive_shutdown` | Grace 기한 만료 | `RelayRuntime::force_locked` |
| Ping·Pong 기한 | `crates/adapters/src/websocket_stream.rs` `poll_maintenance` | Kw 진행 | `poll_keepalive` → `Keepalive::poll` |

## 4. 핵심 흐름

다음은 현재 Mode II 흐름이다. 서버가 `ID:0123`으로 먼저 기다리고 뷰어가 같은 ID로 접속한다([RLY-010](../specs/relay.md#7-수용-테스트)). 요청 형식은 [초기 교환 계약](../contracts/repeater-handshake-v1.md), 내부 처리는 [중계 수명 설계](relay-session.md)를 따른다.

| 순서 | 코드 위치(파일·심볼) | 하는 일 | 넘기는 값·바뀌는 상태 |
| --- | --- | --- | --- |
| 1 | `crates/adapters/src/net.rs` `accept_connections` | IP·L·K를 검사하고 수락 사건을 기록한다. | 스트림·ConnectionContext·L permit |
| 2 | `crates/app/src/relay.rs` `handle_connection`; `crates/app/src/relay/handshake.rs` `exchange` | 절대 H 안에서 250바이트를 모은다. 뷰어에만 시작 바이트를 쓴다. | HandshakeParser의 요청 결과와 후속 데이터 |
| 3 | `crates/app/src/relay.rs` `dispatch`; `crates/app/src/relay/matching.rs` `dispatch` | 서버의 Mode II 요청을 등록한다. | 같은 잠금 안에서 점유·스트림·Lw·W 기한을 연결한다. |
| 4 | `crates/app/src/relay/matching.rs` `dispatch`; `crates/domain/src/matching.rs` `WaitingTable` | 같은 ID 뷰어가 도착하면 관찰된 EOF·오류·W 만료를 먼저 확인하고 Claim으로 옮긴다. | Lw 반환, L 두 자리 유지, 한 소유자에게 두 연결 이동 |
| 5 | `crates/app/src/relay.rs` `run_pair`; `crates/app/src/relay/session.rs` `run_session_controlled` | 활성 등록 뒤 후속 데이터를 먼저 전달한다. 두 방향 부분 쓰기를 각각 센다. | 새 session_id, session_started, 방향별 B와 성공 쓰기 카운터 |
| 6 | `crates/app/src/relay/session.rs`; `crates/domain/src/session.rs` `Session` | EOF·E·오류·관리자 종료·Force에 맞춰 한 세션을 정리한다. 최초 원인을 보존한다. | closing 동안 ID 점유. 스트림→L→최종 모델→활성·점유 제거·최근 종료 |
| 7 | `crates/adapters/src/ops_log.rs` `JsonLinesEventSink::record` | 최종 사건을 JSON Lines로 기록한다. | session_closed 한 번 |

Mode I는 3~4단계 대신 `relay/target.rs`가 이름 정책→DNS→최종 IP 정책→같은 L의 대상 자리→단일 주소 연결을 진행한다. 전체가 같은 C 안에 있다. 성공하면 같은 `run_pair`로 간다.

WS·WSS는 1단계의 수락을 공유 리스너에서 한다. 소켓 상대가 `trusted_proxies`에 있거나 켜진 역할 allow 합집합을 통과하면 연결을 수락하고, HTTP `/relay/viewer` 또는 `/relay/server`로 역할을 정한다. 소켓 상대가 신뢰 프록시이면 `X-Forwarded-For`로부터 전달 주소를 도출하고(실패 시 400 `forwarded_for_invalid`), 선택한 역할의 Origin과 클라이언트 주소 IP를 다시 검사한다. 101을 flush한 뒤 `WsRelayStream`과 `EntryPoint::from_parts(listener, role)`, 도출된 `forwarded_ip`의 문맥을 넘긴다. H는 `exchange_at`부터 잰다. 서버에는 시작 바이트를 보내지 않는다. `frame.rs`는 프레임·메시지 경계를 스트림 경계로 쓰지 않는다.

`run_pair`는 양쪽 스트림의 `Transport`를 세션과 조회 스냅샷에 보존한다. Mode I 대상은 `Tcp`, Mode II 대상은 실제 서버 전송이다. 운영 로그의 `session_started.server_transport`는 Mode II에만 있고 관리 목록·상세·최근 종료의 `target_transport`는 두 모드 모두에 있다. Kw와 종료는 각 연결의 스트림 유지 처리를 공통 소유 루프에서 진행한다.

### 관리 조회 흐름(Current)

`management_http::answer`는 API 요청을 `session_api::answer`로 보낸다. 로그인 외 요청은 경로 검사 전에 세션을 인증한다. `query_api::answer`는 메서드·폴링 헤더·본문을 검사한다. `ManagementQueryService`는 `RelayStateSource::snapshot`으로 메타데이터를 받고 조회 뷰를 만든다. HTTP 어댑터가 이를 계약 JSON으로 바꾼다([관리 조회 설계](management-query.md)).

`RelayRuntime::snapshot`은 상태 잠금 안에서 단조 시각을 읽고 대기·활성 경과 시간을 계산한다. 그 뒤 서비스가 `as_of`를 읽는다. L·Lm 예산은 상태 잠금 밖에서 각각 읽는다. 모든 값을 한 순간에 포착한 응답은 아니다. 조회는 스트림을 소비하지 않는다.

### 관리자 종료 흐름(Current)

`session_api`의 인증·CSRF 뒤 `terminate_api`가 경로·메서드·폴링 헤더·ID·실제 본문을 검사한다. `ManagementTerminateService::request_terminate`는 `RelaySessionControl`을 호출한다. `RelayRuntime`은 활성 표의 제어 핸들로 기존 소유자를 깨운다. 완료 대기 동안 해당 요청의 U만 멈춘다.

`run_session_controlled`는 같은 절대 E 또는 더 이른 Force까지 정리한다. `run_pair`가 스트림·L·점유를 회수하고 최종 요약과 감사를 남긴다. 서비스의 `complete` 뒤 HTTP가 결과를 직렬화한다. 합류 요청은 기존 정리를 다시 시작하지 않는다([관리자 종료 설계](management-terminate.md)).
### 설정 GET/PATCH 흐름(Current)

`management_http::answer` → `session_api::answer` → `config_api::answer`가 `/api/v1/config`를 처리한다. 세션 인증은 경로·메서드 판정보다 먼저다. PATCH는 공통 CSRF 검사도 통과해야 한다. `config_api`는 본문을 64KiB까지 읽고 `ConfigService::get` 또는 `patch`를 `spawn_blocking`에서 호출한다. 응답 연결이 끊겨도 시작된 blocking 트랜잭션은 계속된다.

GET의 `ConfigEditService::get`은 `SharedReload` 잠금 안에서 파일 원시 바이트와 revision을 읽는다. `ConfigDocumentGateway::parse`가 만든 후보를 `ReloadService::classify_file`로 분류한다. 응답 items는 파일 후보가 아니라 `running()`·`running_presence()`로 만든다. 조회는 snapshot·사건·이력을 바꾸지 않는다.

PATCH의 `ConfigEditService::patch`는 같은 잠금으로 편집 허용→원본 읽기·revision 일치→원본 전체 검증·재시작 차이 검사→`ConfigDocumentGateway::edit`→후보 `prepare_candidate`→바이트 no-op 검사까지 진행한다. `FsConfigFileStore::replace`는 같은 디렉터리 임시 파일을 쓰고 동기화한 뒤 원본 revision을 다시 확인해 원자 교체한다. 성공하면 준비한 후보 그대로 `commit_prepared(ConfigEdit)`를 호출하고 `ConfigEdited`를 기록한다. 원본 바이트가 그대로인 요청은 파일·실행 값·이력을 바꾸지 않는다. 뒤 watcher의 같은 후보도 다시 적용하지 않는다([설정 보기·편집 설계](config-edit.md), [파일 감지 §10](file-watch.md#10-target--설정-v3-실행-값과-공유-트랜잭션)).

설정 descriptor와 PATCH 검사는 29개 편집 키에 같은 조건을 쓴다. 역할 allow/Origin은 해당 역할이 켜져야 하고 부모 trusted_proxies는 어느 역할이든 켜져야 한다. TCP allow와 Mode I 정책도 각각 해당 기능이 켜져야 한다. TLS 네 경로는 재로드 33개에는 포함되지만 편집 불가다. 역할 enabled·부모 listen·recent_logs.max_entries는 재시작 키다. 문서 편집은 부모 설정을 역할 테이블로 잘못 옮기지 않고 중첩 경로의 leaf만 고친다.

### 최근 로그 조회 흐름(Current)

`management_http::answer` → `session_api::answer` → `logs_api::answer`가 `/api/v1/logs`를 처리한다. 세션 인증이 선행되며 CSRF 검증은 필요하지 않다. `X-Relay-Poll: 1` 자동 갱신 요청은 유휴 만료를 연장하지 않는다. `logs_api`는 쿼리 매개변수를 검증하고 `RecentLogs::query`를 부른다. 버퍼 잠금 안에서 커서 범위를 좁히고 그 범위의 `Arc<LogEntry>`를 복제한다. 세션 필터는 범위 밖의 `session_started` 참조도 확보해 연결 식별자 연계를 보존한다. 일치 검사와 페이지 선택은 잠금 밖에서 한다. `src/serve.rs::run`은 기록 싱크와 관리 서비스에 같은 `Arc<RecentLogs>`를 직접 전달한다.

### 메트릭 기록·조회 흐름(Current)

기록은 두 길로 들어온다. 사건 장식자 `MetricsSink`는 사건을 감싼 기록부에 넘기기 전에 수락·거절·중단·세션·관리 사건을 센다. 사건에 없는 값은 직접 기록한다. `RelayService::prepare`가 잰 초기 교환 시간은 `RelayService::dispatch`가, Mode I 대상 연결 시간은 `relay/target.rs`의 `dispatch`가, 방향별 전송량은 `run_pair`의 갱신 함수가, ping 시간 초과는 `WsRelayStream`이 기록한다. 첫 추이 점은 `src/serve.rs`의 `listen_until_shutdown`이 준비됨 직전에 `MetricsService::sample_history`로 직접 찍는다. 그 뒤 점은 `sample_history` 작업이 10초마다 찍는다. `History::push`는 모든 점을 최근 1시간 추이에 넣고, 6번째 점마다 같은 점을 최근 24시간 추이에도 넣는다.

조회도 두 길이다. 상태 리스너는 `[metrics] enabled`일 때만 `GET /metrics`를 `metrics_response`로 보낸다. `MetricsService::snapshot`이 기록 값을 계열마다 짧게 잠가 복사하고, `RelayStateSource::counts`·L·Lm 예산·`AdminSessionSource`·`ProcessStatsSource`에서 현재 값을 읽는다. `metrics_text::encode`가 이것을 Prometheus 텍스트로 바꾼다. 관리 API는 `management_http::answer` → `session_api::answer` → `metrics_api::answer` 순서다. 세션 인증 뒤 `history_window`·`history_after`를 검사하고, 같은 스냅숏과 `MetricsService::history_after`가 돌려준 고른 기간의 추이를 JSON으로 낸다. `X-Relay-Poll: 1` 요청은 유휴 만료를 연장하지 않는다([메트릭 모듈 설계](metrics.md)).

### 접속 출처 기록·조회 흐름(Current)

기록은 기록부 사슬에서 일어난다. `MetricsSink`가 사건을 센 뒤 `SourcesSink`에 넘기고, `SourcesSink`는 `SourceStats::record`로 중계 리스너 사건을 보관한 뒤 운영 로그 기록부에 넘긴다. TCP 수락은 곧바로 시도로, WS·WSS 수락은 같은 `conn_id`의 다음 사건까지 보류한다. 넣을 때 `IpLookup::find`가 지금 DB에서 국가·ASN을 찾는다. 조회는 `management_http::answer` → `session_api::answer` → `sources_api::answer` → `SourcesService::report` 순서다. 기간 안 사건을 복사해 주소·국가·ASN별로 세고, AS 이름과 두 DB 상태를 붙여 JSON으로 낸다. DB는 `listen_until_shutdown`이 바인드 전에 `IpInfoService::load_startup`으로 읽고, 파일 감시가 내용 변경을 알리면 `IpInfoService::refresh`가 다시 읽는다([접속 출처 모듈 설계](source-stats.md)).

### Windows 서비스·트레이 흐름(Current)

`src/main.rs`의 `main`은 `cli::parse`가 만든 `ServiceAction`을 `src/service.rs`의 `run`에 넘긴다. 설치는 `install_with`에서 기존 등록→운영자 조회→`serve::check_service_files`→현재 실행파일→등록→지연 시작·권한 부여 순서다. 등록 뒤 실패하면 새 등록을 삭제한다. 실행은 adapters의 `windows_service::run`이 받은 `ServiceSession`을 `serve::start`의 `Host::Service`에 전달한다. SCM 상태·종료 요청만 바꾸고 VNC Relay 조립은 공유한다([서비스 모듈](windows-service.md)).

트레이의 `crates/tray/src/main.rs` `run`은 파일 잠금을 보유한 채 `ui::run`을 부른다. UI는 `worker::spawn`이 만든 채널로 동작을 보내고 snapshot을 받는다. 작업 스레드는 SCM 조회·설정 읽기·readyz를 차례로 수행한다. UI 스레드만 메뉴·아이콘을 바꾸며, `message_loop::run`이 메시지를 전달한다([트레이 모듈](windows-tray.md)).

### 자동 조회 상태 표식(Current)

`web/dashboard/app/query.js`의 `beginQuery`는 자동 조회의 busy 표시를 1000 ms 늦춘다. 그 전에 끝나면 `endQuery`가 타이머를 지운다. `viewOf`는 그동안 마지막 성공·실패 상태를 유지한다. `operations.js`·`session.js`·`logs.js`·`metrics.js`가 이 경계를 재사용한다. 수동 조회는 즉시 표시하고 진행 중 자동 조회의 수동 갱신은 `showBusy`로 표시만 바꾼다(DASH-067·077).


## 5. 시작과 연결

- `src/serve.rs` `run`은 설정·로그·계정을 준비한다. 비동기 런타임과 종료 신호 처리기를 준비한 뒤 `listen_until_shutdown`이 두 시작 키·TLS·재로드 스냅샷·감지기를 준비한다. 감지 준비 실패는 리스너 바인드 전에 끝난다.
- 상태 리스너, 관리 리스너, 나머지 리스너 순서로 바인드한다. 상태 리스너는 시작 중에도 응답한다. 준비 완료 뒤 `server_ready`를 쓰고 관리·TCP·WS·WSS 작업을 실행한다.
- 같은 count-only L을 수락과 Mode I 대상에 넣는다. 별도 Lw는 대기 등록에, Lm은 상태·관리에 공유한다. 현재 상한은 같은 `RuntimeSettingsSource` callback 안에서 읽고 permit CAS까지 마친다. 같은 RelayRuntime을 관리 조회·관리자 종료 포트에 넣는다.
- 첫 종료 원인을 고른 뒤 현재 snapshot의 G를 한 번 읽어 Grace deadline을 고정한다. 준비 상태를 종료 중으로 바꾸고 watcher와 새 중계 수락을 멈춘다. 초기 교환·대기·대상 연결을 정리하며 기존 활성은 Grace 안에서 계속 진행한다. 관리 GET/PATCH는 유예 동안 유지한다. 유예 중 G 변경은 시작한 deadline을 바꾸지 않으며 두 번째 신호는 Force를 요청한다.
- 필수 리스너의 `SupervisedListener`는 첫 복구 불가 수락 오류를 `ListenerError`로 알린다. `wait_for_shutdown`이 종료 신호와 이 사건을 함께 기다린다. `begin_process_shutdown`은 리스너 장애에 `LifecycleService::listener_failed`와 `RelayService::request_fatal_shutdown`을 적용한다. 같은 G·자원 정리 경로를 거친 뒤 종료 코드 1을 반환한다. 먼저 선택된 정상 종료 원인은 나중 리스너 오류로 바꾸지 않는다.
- `finish_relay_shutdown`은 모든 진입점 소유자가 끝날 때까지 감독 작업을 유지한다. 그 뒤 관리·상태·감지 작업을 거두고 `server_stopped`를 쓴다.
- `start`는 운영 로그를 연 직후 `Metrics`를 만들고, 모든 사건 기록부 자리에 `MetricsSink`를 넘긴다. `listen_until_shutdown`은 중계 실행 상태를 만든 뒤 `MetricsService`를 만들어 관리 서비스에 넣고, `[metrics] enabled`이면 상태 리스너에도 넣는다. 준비됨 직전에 첫 추이 점을 찍고, 준비됨 뒤 추이 기록 작업을 시작한다. 이 작업은 종료 정리에서 관리·상태 작업 다음에 멈춘다.
- `start`는 운영 로그를 연 직후 빈 `IpLookup`과 `SourceStats`를 만들고 `MetricsSink → SourcesSink → 로그 출력` 사슬을 만든다. `listen_until_shutdown`은 감시 등록 뒤 `attach_ip_info`로 DB 경로를 더하고 `block_in_place` 안에서 DB를 처음 읽은 다음 watcher를 시작한다. `SourcesService`는 관리 서비스에 넣는다. DB 오류는 경고만 남기고 시작을 막지 않는다.
- 설정은 `config_file`이 읽는다. 객체 연결은 `src/serve.rs`와 `src/admin.rs`의 인수·Arc로 한다. DI 프레임워크는 없다.
- 준비 상태의 종료 전이는 `LifecycleService::begin_shutdown`이, 중계 수명 전이는 `RelayService::request_shutdown`이 맡는다.
- WS·WSS의 전체 주소 신뢰 프록시 항목은 시작·재로드 때 `trust_all_proxies` 경고를 만든다. 관리 활성 세션 목록·상세는 `viewer_forwarded_ip`·`target_forwarded_ip`를 제공한다.
- 파일 로그의 원래 경로는 재로드 후보와 분리해 감시한다. 생성·삭제·이름 변경 알림과 독립 Dp 작업이 `JsonLinesEventSink::reopen`으로 핸들을 교체한다. 같은 출력 잠금이 줄 경계를 보존한다. 실패하면 이전 핸들에 계속 쓰고 실패 연속 구간의 첫 실패만 알린다.

## 6. 처음 읽을 코드

1. `src/serve.rs` — 포트 구현체·예산·리스너·종료 감독의 연결을 본다.
2. `crates/app/src/relay.rs`와 `crates/app/src/relay/` — 준비된 연결이 대상·대기·활성으로 이동하는 순서를 본다.
3. `crates/domain/src/matching.rs`와 `crates/domain/src/session.rs` — 매칭 전이와 최초 종료 원인을 본다.
4. `crates/adapters/src/management_http/session_api.rs` — 인증 뒤 조회·종료로 나누는 경계를 본다.

## 7. 확인하지 못한 부분

| 항목 | 확인하지 못한 이유 | 확인 방법 |
| --- | --- | --- |
| 책임 문장의 의미 전체 | 파일 단위 식별자 사용은 호출 근거다. 다만 업무 책임·실행 순서·소유권의 의미를 완전히 판정하지는 못한다. | 자동 위치·연결 검사와 아래 수동 대조를 함께 유지한다. OPS-022는 비부분 표식이다. |
| 외부 VNC 상호운용·OS별 단절·전체 수용 완료 | 구조 대조는 제품 동작 전체를 실행하지 않는다. | [테스트 컨벤션](../conventions/testing.md)과 [개발 환경 검증](../how-to/set-up-and-verify.md)의 별도 증거를 따른다. |

## 대조 기록

대조는 두 층이다. 경로·심볼·파일 단위 호출 연결은 `tests/code_map.rs`(OPS-022)가 시험을 실행할 때마다 자동으로 검사한다. 검사 대상은 §2 표의 "코드 위치" 열, §3 진입점 표의 호출 사슬, §4 흐름 표의 코드 위치다. 책임·실행 순서·소유권의 의미는 아래 수동 대조 범위다. 구조 대조는 동작 시험의 통과를 뜻하지 않는다. 현재 시나리오 결과는 [테스트 컨벤션](../conventions/testing.md#7-테스트와-스펙-시나리오-연결)에 따라 `cargo xtask scenarios`로 생성하는 `scenario-report.md`와 CI에서 확인한다.

| 수동 대조 범위 | 대상 | 환경·방법 | 결과 |
| --- | --- | --- | --- |
| 전체 구조: 수락·초기 교환·대상 dispatch·방향 엔진의 현재 설정 읽기와 인계 경계, §2의 역할별 전송·전달 주소·runtime 생성자 경계 | 커밋 `c0fa253`과 이 문서의 현재 상태 정리 작업 트리(2026-11-19, 기록 커밋 `456c206`). 제품 코드는 변경하지 않았다. | Windows 10.0.26200 x64에서 저장소 소스를 읽고 대조 | 현재 구조는 공통 중계 서비스와 공유 메모리 runtime, 리스너별 수락과 역할별 업그레이드 경계로 나뉜다. |
| 메트릭: §1 그림의 메트릭 노드, §2의 메트릭·관리 API 행, §2.4의 대시보드 행(SCR-007), §2.5의 메트릭·대시보드 시험 행, §3의 상태 HTTP·관리 HTTP·추이 기록 진입점, §4의 메트릭 흐름, §5의 생성 순서 | 2026-11-19 작업 트리. 최근 24시간 추이까지 넣은 마지막 대조의 기록 커밋은 `18dbeec`다. | 소스와 대조. 경로·심볼·호출 연결은 `tests/code_map.rs` | 차이 기록 없음 |
| 접속 출처: §1 그림의 접속 출처 노드, §2의 domain·app·adapters·serve 행과 §2.5의 시험 행, §3의 관리 HTTP·파일 변경 진입점, §4의 접속 출처 흐름, §5의 생성 순서 | 2026-11-20 작업 트리(기록 커밋 `61f3166`) | 소스와 대조. 경로·심볼·호출 연결은 `tests/code_map.rs` | 차이 기록 없음 |

그 뒤에 바뀐 행(주소 차단, 포트·개념 타입 이름 변경, `gate`·`coverage` 등)은 수동 대조 기록이 없다. 이 행들은 `tests/code_map.rs`의 자동 검사 범위까지만 기록으로 확인할 수 있다.

