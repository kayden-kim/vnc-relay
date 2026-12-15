# ADR 목록

ADR(Architecture Decision Record, 기술 결정 기록)은 중요한 기술·구조 선택과 당시의 근거를 남긴다. [대체·종료된 결정](AGENTS.md#기존-결정의-변경과-종료)도 목록에 남긴다.

| ADR | 상태 | 결정 |
| --- | --- | --- |
| [ADR-0001](ADR-0001-built-in-tls.md) | Superseded by ADR-0007 | WSS·관리 HTTPS의 내장 TLS에 관한 결정이다. 현재 TLS 종료 기준은 ADR-0007이다. |
| [ADR-0002](ADR-0002-source-ip-allowlist.md) | Superseded by ADR-0013 | 진입점별 출발지 IP 허용 목록. 리스너·역할별 검사와 신뢰 프록시 전달 주소를 연결한다. 현재 중계 접근 통제 기준은 ADR-0013이다. |
| [ADR-0003](ADR-0003-single-instance-memory-state.md) | Accepted | 단일 인스턴스로 운영하고 상태를 메모리에만 둔다. |
| [ADR-0004](ADR-0004-tokio-rustls.md) | Accepted | 비동기 런타임은 tokio, TLS는 rustls를 쓴다. |
| [ADR-0005](ADR-0005-in-house-ws-streaming-frame-codec.md) | Accepted | WebSocket 데이터 프레임 처리는 자체 스트리밍 상태 머신을 쓴다. |
| [ADR-0006](ADR-0006-config-edit-through-file.md) | Accepted | 대시보드 편집을 같은 설정 파일에 서식을 보존해 기록하고 같은 재로드 규칙으로 적용한다. |
| [ADR-0007](ADR-0007-proxy-tls-termination.md) | Accepted | 내장 TLS를 유지하고 중계 WS·WSS 앞의 프록시 TLS 종료와 신뢰 프록시 전달 주소를 지원한다. 관리 리스너는 제외한다. |
| [ADR-0008](ADR-0008-shared-ws-listener-path-roles.md) | Accepted | WS·WSS 리스너를 공유하고 경로로 뷰어·서버 역할을 고른다. 설정 v4·ops-info v2를 따른다. |
| [ADR-0009](ADR-0009-optional-relay-access-ticket.md) | Accepted | 진입점별 출발지 IP 허용 목록과 함께 WS·WSS 역할별 선택형 접속 ticket 확인을 제공한다. TCP에는 적용하지 않는다. |
| [ADR-0010](ADR-0010-windows-service-and-tray.md) | Accepted | Windows 11에서 같은 실행파일의 `service` 하위 명령으로 서비스를 설치·실행한다. 별도 GUI 실행파일인 트레이 앱으로 상태 확인과 시작·중지를 한다. Ubuntu는 수동 실행한다. |
| [ADR-0011](ADR-0011-pull-metrics-on-status-listener.md) | Accepted | OpenTelemetry 호환 메트릭을 상태 리스너의 `/metrics`에서 Prometheus 텍스트로 내보낸다(pull, 기본 꺼짐). 별도 라이브러리 없이 집계하며 관리 API와 대시보드도 같은 값을 쓴다. [추이 조회 기간](../contracts/metrics-v1.md#18-추이)은 메트릭 계약을 따른다. |
| [ADR-0012](ADR-0012-local-ip-info-databases.md) | Accepted | 접속 출처의 국가·ASN을 운영자가 둔 로컬 MMDB 파일(DB-IP Lite·IPinfo Lite·MaxMind)에서 찾는다. VNC Relay는 외부에 요청하지 않고, 파일 전체를 읽어 검사하며, 실패하면 경고하고 계속한다. |
| [ADR-0013](ADR-0013-relay-source-deny-list.md) | Accepted | 중계 접근 통제를 진입점별 허용 목록과 중계 진입점 여섯 곳의 공통 차단 목록으로 한다. 차단이 허용보다 우선하고, 목록이 바뀌면 그 주소의 열린 세션·대기 연결을 바로 끊는다. 만료는 없다. ADR-0002를 대체한다. |

작성 규칙은 [AGENTS.md](AGENTS.md)를 따른다.
