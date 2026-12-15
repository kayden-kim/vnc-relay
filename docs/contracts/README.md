# 계약 목록

계약(Contract)은 구성요소가 주고받는 데이터 형식과 버전 호환성을 정한다. 표에서 주고받는 쪽과 형식을 고른다. 현재 버전은 각 계약의 머리말에서, 호환성 규칙은 3절에서 확인한다.

| 계약 | 상태 | 만드는 쪽 → 사용하는 쪽 | 기준 형식 파일 | 관련 스펙 |
| --- | --- | --- | --- | --- |
| [설정 파일 v4(vnc-relay-config)](config-v4.md) | Active | 운영자·관리 API 편집 → `vnc-relay serve`·Windows 서비스(`service install`·`service run`), Windows 트레이 앱(키 4개만) | 없음(Markdown 표) | [운영](../specs/operations.md), [WS·WSS](../specs/websocket.md), [관리](../specs/management.md), [화면](../specs/dashboard.md), [중계](../specs/relay.md), [Windows 트레이 앱](../specs/windows-tray.md) |
| [CLI와 관리자 계정 파일 v1(vnc-relay-cli)](cli-v1.md) | Active | `vnc-relay` 실행파일 → 운영자·스크립트·Windows SCM·Windows 트레이 앱(서비스 이름·등록 명령), `vnc-relay serve`(계정 파일) | 없음(Markdown 표) | [운영](../specs/operations.md), [Windows 트레이 앱](../specs/windows-tray.md) |
| [관리 API v1(management-api)](management-api-v1.md) | Active | 관리 리스너(VNC Relay) → 내장 대시보드, 외부 HTTP 클라이언트 | 없음(Markdown 표) | [관리](../specs/management.md), [화면](../specs/dashboard.md) |
| [WebSocket 중계 v2(websocket-relay)](websocket-relay-v2.md) | Active | 외부 WebSocket 클라이언트 ↔ `vnc-relay` WS·WSS 리스너 | 없음(Markdown 표) | [WS·WSS](../specs/websocket.md), [중계](../specs/relay.md) |
| [Repeater 초기 교환 v1](repeater-handshake-v1.md) | Active | UltraVNC Viewer·Server, 외부 WebSocket 클라이언트 → `vnc-relay` 진입점(뷰어 쪽 시작 바이트는 반대 방향) | 없음(Markdown 표) | [중계](../specs/relay.md), [WS·WSS](../specs/websocket.md) |
| [운영 로그와 상태 엔드포인트 v2(ops-info)](ops-info-v2.md) | Active | `vnc-relay serve`·Windows 서비스 → 운영자의 로그 수집·상태 확인 도구, 관리 API·내장 대시보드, Windows 트레이 앱(`/readyz`만) | 없음(Markdown 표) | [운영](../specs/operations.md), [관리](../specs/management.md), [화면](../specs/dashboard.md), [WS·WSS](../specs/websocket.md), [중계](../specs/relay.md), [Windows 트레이 앱](../specs/windows-tray.md) |
| [메트릭 v1(vnc-relay-metrics)](metrics-v1.md) | Active | `vnc-relay serve`·Windows 서비스 → 운영자의 메트릭 수집 도구(상태 리스너 `/metrics`), 관리 API·내장 대시보드 | 없음(Markdown 표) | [운영](../specs/operations.md), [관리](../specs/management.md), [화면](../specs/dashboard.md) |

## 여러 계약을 함께 바꾼 기능

한 기능이 여러 계약을 함께 바꾼 경우다. 각 계약에서 그 기능을 더한 버전, 같이 바뀐 다른 계약의 버전, 이전·롤백 조건은 연결한 3절의 버전 표에 있다. 자동 시험과 수동 증거를 지원 조합별로 찾는 곳은 각 계약 5절에 있다.

| 기능 | 함께 바뀐 계약 | 결정 |
| --- | --- | --- |
| WS·WSS 리스너 공유와 경로별 역할(호환성을 깨는 변경) | [설정 3.3절](config-v4.md#33-v3-파일을-v4로-옮기기), [운영 정보 3절](ops-info-v2.md#로그-소비자-마이그레이션), [WebSocket 중계 3.1절](websocket-relay-v2.md#31-1x-클라이언트를-200으로-옮기기) | [ADR-0008](../decisions/ADR-0008-shared-ws-listener-path-roles.md) |
| 선택형 접속 ticket(기본 꺼짐) | [설정](config-v4.md#3-호환성-규칙), [WebSocket 중계](websocket-relay-v2.md#3-호환성-규칙), [운영 정보](ops-info-v2.md#3-호환성-규칙), [CLI](cli-v1.md#3-호환성-규칙), [관리 API](management-api-v1.md#3-호환성-규칙) | [ADR-0009](../decisions/ADR-0009-optional-relay-access-ticket.md) |
| Windows 서비스와 트레이 앱 | [CLI](cli-v1.md#3-호환성-규칙). 운영 정보·설정 형식은 바뀌지 않았다. | [ADR-0010](../decisions/ADR-0010-windows-service-and-tray.md) |
| 메트릭(`/metrics` 기본 꺼짐) | [메트릭](metrics-v1.md#3-호환성-규칙), [설정](config-v4.md#3-호환성-규칙), [관리 API](management-api-v1.md#3-호환성-규칙). 운영 정보는 바뀌지 않았다. | [ADR-0011](../decisions/ADR-0011-pull-metrics-on-status-listener.md) |
| 접속 출처의 IP 정보 DB | [설정](config-v4.md#3-호환성-규칙), [관리 API](management-api-v1.md#3-호환성-규칙), [운영 정보](ops-info-v2.md#3-호환성-규칙) | [ADR-0012](../decisions/ADR-0012-local-ip-info-databases.md) |
| 출발지 IP 차단 목록(기본 빈 목록) | [설정](config-v4.md#3-호환성-규칙), [관리 API](management-api-v1.md#3-호환성-규칙), [운영 정보](ops-info-v2.md#3-호환성-규칙), [메트릭](metrics-v1.md#3-호환성-규칙), [WebSocket 중계](websocket-relay-v2.md#3-호환성-규칙) | [ADR-0013](../decisions/ADR-0013-relay-source-deny-list.md) |

## 호환성 검증 기록

| 문서 | 검증 범위 |
| --- | --- |
| [Repeater·UltraVNC·noVNC 호환성 검증 기록](repeater-compat-record.md) | 관찰 허용 검토 결과, 검증 대상 버전과 배포본 해시, 관찰 증거, 모드·전송 조합 검증 결과 |

작성 규칙은 [AGENTS.md](AGENTS.md)를 따른다.
