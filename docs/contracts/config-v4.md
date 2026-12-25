# 설정 파일 v4 계약

운영자가 쓰는 TOML 설정 파일의 키, 자료형, 기본값, 유효 범위, 항목 문법, 재로드 구분을 정한다. `vnc-relay serve`는 이 계약에 맞지 않는 파일로 시작하지 않으며, 실행 중에도 이 계약에 맞지 않는 재로드 후보를 적용하지 않는다. 이 문서는 파일 형식만 정한다. 시작·재로드의 외부 동작은 [운영 스펙](../specs/operations.md)이 정하고, 관리자 계정 파일과 하위 명령은 [CLI·계정 파일 계약](cli-v1.md)이 정한다.

이 계약은 Active다. v1 파일은 [3.1절](#31-v1-파일을-v2로-옮기기), v2 파일은 [3.2절](#32-v2-파일을-v3로-옮기기), v3 파일은 [3.3절](#33-v3-파일을-v4로-옮기기)에 따라 옮긴다. 계약 시험 연결과 현재 결과 확인 방법은 5절을 따른다.

| 항목 | 값 |
| --- | --- |
| 이름과 버전 | `vnc-relay-config` 4.4.0. 이전 버전과의 차이는 [3절 버전 표](#3-호환성-규칙)에 있다. |
| 상태 | Active |
| 채택 근거 | 사용자 확정(2026-10-16) — 설정 키·구조·값과 오류 처리. v4의 리스너·역할 분리는 2026-11-08(Q181·Q188)에 채택했다. 이후 항목은 [3절의 버전별 결정](#3-호환성-규칙)을 따른다. |
| 소유자 | vnc-relay 프로젝트 관리자 |
| 만드는 쪽(Producer) | 운영자(설정 파일 작성자), 편집 기능을 켰을 때의 관리 API |
| 사용하는 쪽(Consumer) | `vnc-relay serve`(시작 검증·자동 재로드·관리 API 편집 적용). Windows의 `vnc-relay service run`도 `serve`와 같이 읽고, `vnc-relay service install`은 등록 전에 같은 검증을 한다([CLI 계약 1.9절](cli-v1.md#19-windows-서비스-실행)). `vnc-relay admin` 하위 명령은 `[admin]` 테이블만 읽는다. Windows 트레이 앱은 `management.listen`·`management.cert_file`·`status.listen`·`log.output`만 쓴다([Windows 트레이 앱 스펙](../specs/windows-tray.md)). |
| 방향 | 운영자가 쓴 파일을 VNC Relay가 읽는다. `management.config_edit = true`이면 관리 API도 같은 파일을 쓴다(1.10절). |
| 스키마 기준 파일 | 없음. 이 문서의 Markdown 표가 형식의 기준이다. |
| 기준 스펙 | [설정·프로세스 수명·운영 보안 스펙](../specs/operations.md) |
| 관련 요구사항 | [PRD](../requirements/PRD.md) FR-02·FR-05·FR-06·FR-07·FR-08, [7절 보안 및 신뢰 경계](../requirements/PRD.md#7-보안-및-신뢰-경계). |
| 호환성 범위 | 설정 파일 v4(`vnc-relay-config` 4.4.0). Windows 11 x64·Ubuntu 24.04 LTS x64. 파일 안에 형식 버전 키는 없다. v1→v2는 3.1절, v2→v3는 3.2절, v3→v4와 롤백은 3.3절을 따른다. v4 VNC Relay는 v3 표를 읽지 않는다. ticket 표나 `[metrics]`·`[ip_info]`·`[relay.deny]` 표를 쓴 파일을 이전 4.x VNC Relay로 되돌리는 방법은 3절을 따른다. |
| 관련 테스트 | [운영 스펙 수용 테스트](../specs/operations.md#7-수용-테스트) OPS-001~006·OPS-016·OPS-023~027·OPS-031·OPS-034~042·OPS-047~073·OPS-092·OPS-095~097·OPS-100·OPS-101, [WS·WSS 스펙](../specs/websocket.md#7-수용-테스트) WS-015·WS-022·WS-024·WS-027~046, [중계 스펙](../specs/relay.md#7-수용-테스트) RLY-007·RLY-008·RLY-022~027. 계약 시험은 5절에 연결한다. |

용어는 [VNC Relay 용어집](../../GLOSSARY.md)을 따른다. 테스트·검증 기호 L~Dp 등은 [운영 스펙 2절](../specs/operations.md#2-상태와-검증-매개변수)의 기호이며, 이 계약이 각 기호를 키에 연결한다.

관련 문서: [CLI·계정 파일 계약](cli-v1.md)(`[admin]` 테이블 사용, 종료 코드), [관리 API 계약](management-api-v1.md)(`[dashboard]`·`[recent_closed]`·`[management]`의 값 전달, `[ip_info]` DB 상태 전달, `[relay.deny]` 편집), [WebSocket 중계 계약](websocket-relay-v2.md)(`allowed_origins`·WS 키 사용, 차단 검사 순서), [Repeater 초기 교환 계약](repeater-handshake-v1.md)(`handshake_secs`·`[mode1]`·`[mode2]` 사용), [운영 정보 계약](ops-info-v2.md)(경고·재로드 사건 이름, `[log]`·`[status]`, IP 정보 DB 사건), [메트릭 계약](metrics-v1.md)(`[metrics]`가 켜는 `/metrics`), [ADR-0001 내장 TLS](../decisions/ADR-0001-built-in-tls.md), [ADR-0013 허용 목록과 공통 차단 목록](../decisions/ADR-0013-relay-source-deny-list.md), [ADR-0004 tokio·rustls](../decisions/ADR-0004-tokio-rustls.md).

접속 ticket의 보안 경계는 [ADR-0009](../decisions/ADR-0009-optional-relay-access-ticket.md)를 따른다. 운영자가 둔 IP 정보 DB 파일을 쓰는 이유와 대안은 [ADR-0012](../decisions/ADR-0012-local-ip-info-databases.md)를 따른다.

## 1. 형식과 의미

이 절의 표가 형식의 기준이다. TOML에는 `null`이 없다. "필수 아님"은 키를 생략할 수 있다는 뜻이다.

### 1.1 파일 규칙

| 항목 | 규칙 |
| --- | --- |
| 형식 | TOML. UTF-8 텍스트 한 파일. 파일 이름·확장자는 정하지 않는다. 경로는 `--config`로 받는다. |
| 시간 | 정수 초. 키 이름이 `_secs`로 끝난다. 분·시 단위가 자연스러운 값도 초로 적는다. |
| 크기 | 정수 바이트. 키 이름이 `_bytes`로 끝난다. `4KiB` 같은 단위 문자열은 받지 않는다. |
| 자료형 | 키 표의 자료형과 TOML 자료형이 정확히 같아야 한다. 정수 키에 문자열(`"10"`)이나 실수(`10.0`)를 쓰면 `config_type_mismatch`다. |
| 경로 값 | 문자열. 빈 문자열은 받지 않는다. 상대 경로는 실행 위치가 아니라 설정 파일이 있는 디렉터리를 기준으로 푼다. Windows에서 `C:keys\x`처럼 드라이브 문자 뒤에 `\`가 없는 경로는 실행 위치에 따라 달라지므로 `config_value_out_of_range`로 거절한다. Windows 경로는 TOML 리터럴 문자열(작은따옴표)이나 `/`를 쓰기를 권장한다. 큰따옴표 문자열의 `\`는 이스케이프로 해석된다. |
| 주소 값 | `listen`은 `"IP:포트"`다. IPv6는 `"[IP]:포트"`다. 호스트 이름은 받지 않는다. 포트는 1~65535다. 포트 0은 받지 않는다. `relay.tcp_viewer`·`relay.tcp_server`의 `listen`만 포트를 생략할 수 있다(1.2절 진입점 기본 포트). |
| 알 수 없는 테이블·키 | 설정 오류 `config_unknown_key`다. 무시하거나 경고만 하지 않는다. 오타가 보안 경계를 조용히 끄는 일을 막기 위해서다. |
| 중복 키·구문 오류 | TOML 구문 오류 `config_syntax_error`다. |
| 기본값 | 키를 생략하면 아래 표의 기본값을 쓴다. 보안 경계 키에는 기본 허용 값을 두지 않는다. 필수 키는 기본값이 없다. |
| 비밀 | 설정 파일에는 비밀번호·해시·개인키 내용을 넣지 않는다. 개인키는 `key_file`이 가리키는 별도 파일에 둔다. |
| 환경 변수·명령행 덮어쓰기 | 없다. 설정 값은 파일에서만 받는다. |

### 1.2 키 표

기호는 [운영 스펙 2절](../specs/operations.md#2-상태와-검증-매개변수)의 검증 기호다. "재로드"는 1.8절의 구분이다. 재로드 열 또는 표 아래 문장에 대상으로 적지 않은 키는 모두 재시작이 필요하다. 다른 계약은 이 표의 수치를 반복하지 않고 키 이름과 이 문서 링크로 인용한다.

#### `[admin]`

| 키(기호) | 자료형 | 필수 여부 | 기본값 | 유효 범위·의미 |
| --- | --- | --- | --- | --- |
| `accounts_file` | 문자열(경로) | 필수 | 없음 | 관리자 계정 파일 경로. 형식은 [CLI·계정 파일 계약](cli-v1.md)이 정한다. `vnc-relay admin` 하위 명령과 `serve`가 같은 경로를 쓴다. |
| `argon2.memory_kib`(Argon2id 메모리) | 정수 | 아님 | 19456 | 19456~1048576. 새 해시를 만들 때 쓴다. 19456 미만은 거절한다. |
| `argon2.iterations`(Argon2id 반복) | 정수 | 아님 | 2 | 2~10. |
| `argon2.parallelism`(Argon2id 병렬) | 정수 | 아님 | 1 | 1~16. |

`[admin.argon2]`는 테이블 이름이다. 값 19456 KiB는 19 MiB다. 승인된 하한 미만은 이 설정에서도, 계정 파일에 저장된 해시에서도 거절한다([CLI·계정 파일 계약 1.4절](cli-v1.md#14-해시-문자열-형식)).

#### TCP 진입점: `[relay.tcp_viewer]`, `[relay.tcp_server]`

TCP 리스너는 역할 하나를 고정해 받는다. 두 테이블의 키는 같다.

| 키 | 자료형 | 필수 여부 | 기본값 | 유효 범위·의미 | 재로드 |
| --- | --- | --- | --- | --- | --- |
| `enabled` | 불리언 | 아님 | `false` | `true`일 때 리스너를 연다. | 재시작 |
| `listen` | 문자열(주소) | `enabled = true`이면 필수 | 없음 | `"IP:포트"`(1.1절). 주소만 쓰면 아래 기본 포트를 붙인다. | 재시작 |
| `allow` | 문자열 배열 | `enabled = true`이면 필수 | 없음 | 출발지 IP 항목 배열(1.3절). `[]`은 모두 거절한다. 생략은 시작 실패다. | 대상·편집 대상 |

#### WS·WSS 리스너: `[relay.ws]`, `[relay.wss]`

한 리스너가 뷰어·서버 역할을 함께 받는다. 경로 `/relay/viewer`는 뷰어, `/relay/server`는 서버를 고른다. 경로 규칙은 [WebSocket 계약 1.7절](websocket-relay-v2.md#17-경로와-역할)이 정한다. 어느 역할이든 켜면 리스너를 연다. 기본 포트는 없다.

| 키 | 자료형 | 필수 여부 | 기본값 | 유효 범위·의미 | 재로드 |
| --- | --- | --- | --- | --- | --- |
| `listen` | 문자열(주소) | 이 리스너의 역할이 하나라도 켜져 있으면 필수 | 없음 | `"IP:포트"`(1.1절). 포트까지 써야 한다. | 재시작 |
| `trusted_proxies` | 문자열 배열 | 아님 | `[]` | IP 항목(1.3절)과 일치하는 소켓 상대의 `X-Forwarded-For`만 읽는다. `[]`이면 읽지 않는다. 차단 목록 `relay.deny.sources`의 항목과 겹치면 안 된다(1.6절). 전달 주소 판정은 [WebSocket 중계 계약 1.8절](websocket-relay-v2.md#18-신뢰-프록시와-x-forwarded-for)을 따른다. | 대상·편집 대상 |
| `cert_file` | 문자열(경로) | `[relay.wss]`만. WSS 역할이 하나라도 켜져 있으면 필수 | 없음 | PEM 인증서 체인 파일(1.9절). | 대상(경로와 파일 내용)·편집 불가 |
| `key_file` | 문자열(경로) | `cert_file`과 같음 | 없음 | PEM 개인키 파일(1.9절). | 대상(경로와 파일 내용)·편집 불가 |

#### WS·WSS 역할: `[relay.ws.viewer]`, `[relay.ws.server]`, `[relay.wss.viewer]`, `[relay.wss.server]`

| 키 | 자료형 | 필수 여부 | 기본값 | 유효 범위·의미 | 재로드 |
| --- | --- | --- | --- | --- | --- |
| `enabled` | 불리언 | 아님 | `false` | 이 리스너에서 해당 역할을 받는다. | 재시작 |
| `allow` | 문자열 배열 | `enabled = true`이면 필수 | 없음 | 클라이언트 주소와 비교하는 출발지 IP 항목(1.3절). `[]`은 모두 거절한다. 생략은 시작 실패다. | 대상·편집 대상 |
| `allowed_origins` | 문자열 배열 | 아님 | `[]` | 역할별 Origin 허용 값(1.4절). `[]`은 Origin 헤더가 있는 요청을 모두 거절한다. Origin이 없으면 Origin 비교를 생략한다. IP 검사와 켠 역할의 접속 ticket 확인은 그대로 한다. | 대상·편집 대상 |

TCP 테이블은 `allowed_origins`·`trusted_proxies`·`cert_file`·`key_file`을 받지 않는다. `[relay.ws]`는 `cert_file`·`key_file`을 받지 않는다. 알 수 없는 키는 `config_unknown_key`다. 꺼진 역할·리스너도 값의 형식·범위를 검사한다. 꺼진 역할과 모든 역할이 꺼진 리스너는 필수 키 검사를 생략한다.

수락 때는 소켓 상대가 `trusted_proxies` 또는 켜진 역할의 `allow` 합집합에 있어야 한다. 소켓 상대가 신뢰 프록시가 아니면 이 합집합 검사 앞에 차단 목록 검사를 한다(`[relay.deny]`). 업그레이드 때는 선택한 역할의 `allow`를 클라이언트 주소에 적용하며, 그 바로 앞에서 클라이언트 주소에 차단 목록 검사를 한다. 신뢰 프록시는 전달 주소를 쓰고, 그 밖은 소켓 상대 IP를 쓴다. 검사 순서와 실패 응답은 [WebSocket 중계 계약](websocket-relay-v2.md)이 정한다. 프록시 TLS 종료의 공식 지원 범위는 중계 WS·WSS뿐이다. 관리 리스너의 내장 HTTPS·루프백 HTTP 제한은 바뀌지 않는다.

`trusted_proxies`에는 프록시 주소만 넣어야 한다. 클라이언트 범위를 넣으면 안 된다. 신뢰 프록시의 전달 헤더가 없거나 비어 있거나, 검사한 요소가 잘못됐거나, 모든 요소가 신뢰 프록시 주소이면 HTTP 400 `forwarded_for_invalid`로 거절한다. 마지막 경우는 프록시 주소가 역할 `allow`에 있어도 같다. 등록하지 않고 `forwarded_ip`도 기록하지 않는다([WS-036](../specs/websocket.md#7-수용-테스트)). 신뢰 프록시 호스트나 그 범위 안의 클라이언트는 프록시를 거치면 이 조건으로 거절될 수 있다. 같은 출발지에서 그 리스너에 직접 접속해도 신뢰 프록시 연결로 취급한다. 그래서 유효한 전달 헤더가 없으면 거절되고, 있으면 같은 전달 주소 판정과 역할 `allow` 검사를 받는다. 전달 헤더 없이 직접 접속하려면 출발지가 그 리스너의 `trusted_proxies` 밖에 있고 해당 역할의 `allow`에 들어야 한다.

기본 포트는 UltraVNC Repeater의 기본 포트를 따른다. 공식 안내 [Repeater 안내 PDF](https://www.uvnc.eu/download/1210/Repeater.pdf)는 "Default VNC ports 5901, 5500"이라 적는다. 같은 문서에서 Server는 `-connect www.uvnc.com:5500`으로, Viewer는 "viewer port 5901"로 Repeater에 접속한다.

| 진입점 | 기본 포트 | 근거 |
| --- | --- | --- |
| `relay.tcp_viewer` | 5901 | 위 문서의 Viewer 접속 포트 |
| `relay.tcp_server` | 5500 | 위 문서의 Server `-connect` 포트 |
| `relay.ws`·`relay.wss` | 없음. 포트 필수 | UltraVNC에 대응하는 포트가 없다. |

1. 주소에는 기본값이 없다. `listen`을 생략하거나 임의의 공개 주소로 대체하지 않는다([운영 스펙 3.1절](../specs/operations.md#31-설정-검증과-시작)). 켠 TCP 진입점과 역할이 하나라도 켜진 WS·WSS 리스너의 `listen`은 필수다.
2. `tcp_viewer`·`tcp_server`의 `listen`은 주소만 쓰면 기본 포트를 붙인다. IPv4는 `"203.0.113.10"`(`tcp_viewer`면 5901, `tcp_server`면 5500), IPv6는 대괄호로 묶는다(`"[2001:db8::1]"`). 대괄호가 없는 IPv6는 `config_listen_invalid`다.
3. 포트를 쓰면 쓴 포트를 쓴다.
4. `relay.ws.listen`·`relay.wss.listen`·`management.listen`·`status.listen`은 주소만 쓰면 `config_listen_invalid`다. UltraVNC에 대응하는 포트가 없어 기본 포트를 두지 않는다.
5. 리스너 주소 중복 검사(1.6절)는 기본 포트를 붙인 뒤의 값에 적용한다.
6. Repeater의 웹 GUI 기본 포트 80은 이 제품의 관리 HTTPS와 역할이 달라 적용하지 않는다.

#### 접속 ticket: `[relay.ticket.viewer]`, `[relay.ticket.server]`

접속 ticket 확인은 기본으로 꺼져 있다. 설정으로 켠 역할은 유효한 ticket이 없으면 업그레이드를 거절한다. 두 표의 키는 같다.

| 키 | 자료형 | 필수 여부 | 기본값 | 유효 범위·의미 | 재로드 |
| --- | --- | --- | --- | --- | --- |
| `enabled` | 불리언 | 아님 | `false` | 이 역할의 WS·WSS 업그레이드에서 접속 ticket을 확인한다([WebSocket 계약 1.9절](websocket-relay-v2.md#19-접속-ticket)). TCP 진입점에는 적용하지 않는다. | 대상·편집 대상 |
| `issuer` | 문자열 | `enabled = true`이면 필수 | 없음 | 1~256바이트. ticket의 `iss`와 바이트 단위로 같아야 한다. | 대상·편집 대상 |
| `relay_host` | 문자열 | `enabled = true`이면 필수 | 없음 | 1~256바이트. ticket의 `rh`와 같아야 한다. 요청의 `Host`와 비교하지 않는다. | 대상·편집 대상 |
| `public_keys_file` | 문자열(경로) | `enabled = true`이면 필수 | 없음 | JWKS 공개 키 파일([1.11절](#111-접속-ticket-공개-키-파일-형식)). | 대상(경로와 파일 내용)·편집 불가 |
| `max_lifetime_secs` | 정수 | 아님 | `60` | 10~600. ticket의 `exp − iat` 상한. | 대상·편집 대상 |

두 표는 WS·WSS 리스너의 해당 역할에 함께 적용한다. 꺼진 표도 값의 형식·범위를 검사한다. `enabled = false`이면 필수 키 검사를 생략한다. 시계 오차는 5초 고정이며 설정 키가 없다. 범위 밖 값·빈 문자열은 `config_value_out_of_range`다.

#### 차단 목록: `[relay.deny]`

차단 목록은 중계 진입점 6개(TCP 뷰어, TCP 서버, WS 뷰어, WS 서버, WSS 뷰어, WSS 서버)가 하나를 함께 쓴다. 기본은 빈 목록이다. 관리 리스너와 상태 리스너에는 적용하지 않는다. 만료는 없다. 운영자가 항목을 지울 때까지 차단한다.

| 키 | 자료형 | 필수 여부 | 기본값 | 유효 범위·의미 | 재로드 |
| --- | --- | --- | --- | --- | --- |
| `sources` | 문자열 배열 | 아님 | `[]` | 출발지 IP 항목 배열(1.3절). 클라이언트 주소가 항목 하나라도 일치하면 허용 목록과 관계없이 거절한다. `[]`은 아무것도 차단하지 않는다. | 대상·편집 대상 |

`[]`의 뜻은 허용 목록과 반대다. `allow`의 `[]`은 모두 거절이고, `relay.deny.sources`의 `[]`은 아무것도 거절하지 않는다. 차단 검사는 허용 검사보다 앞선다. 판정 주소는 클라이언트 주소다. 신뢰 프록시를 거친 WS·WSS는 전달 주소를, 그 밖의 접속은 소켓 상대 주소를 쓴다. 이 표는 진입점이 꺼져 있어도 값의 형식을 검사한다. 항목 문법과 오류 코드는 1.3절, 신뢰 프록시와 겹침 검사는 1.6절, 적용 시점과 열린 연결 끊기는 1.8절이 정한다. 검사 순서와 실패 응답은 [WebSocket 중계 계약](websocket-relay-v2.md)과 [운영 스펙](../specs/operations.md)이 정한다.

#### `[mode1]`, `[mode2]`

| 키 | 자료형 | 필수 여부 | 기본값 | 유효 범위·의미 | 재로드 |
| --- | --- | --- | --- | --- | --- |
| `mode1.enabled` | 불리언 | 아님 | `false` | Mode I 요청을 받는다. 꺼져 있으면 대기 등록·대상 연결 전에 거절한다([RLY-R17](../specs/relay.md#21-판정-가능한-규칙)). | 재시작 |
| `mode1.allow_targets` | 문자열 배열 | `mode1.enabled = true`이면 필수 | 없음 | 대상 허용 항목 배열(1.5절). 빈 배열은 모든 대상 거절. 생략은 시작 실패. | 대상 |
| `mode2.enabled` | 불리언 | 아님 | `false` | Mode II 요청을 받는다. | 재시작 |

#### `[limits]`

| 키(기호) | 자료형 | 필수 여부 | 기본값 | 유효 범위 | 의미 |
| --- | --- | --- | --- | --- | --- |
| `relay_connections`(L) | 정수 | 아님 | 1000 | 2~65535 | 중계 측 연결 소켓 상한. 집계 범위는 [운영 스펙 2절](../specs/operations.md#2-상태와-검증-매개변수)의 L이다. |
| `admin_connections`(Lm) | 정수 | 아님 | 64 | 1~1024 | 관리·상태 리스너 연결 소켓 상한. L과 독립이다. |
| `waiting`(Lw) | 정수 | 아님 | 200 | 1~`relay_connections` | Mode II 대기 연결 상한. L도 함께 적용한다. |
| `buffer_bytes`(B) | 정수(바이트) | 아님 | 131072 (128 KiB) | 16384~4194304 (16 KiB~4 MiB) | 연결당 중계 버퍼 상한. |
| `ws_message_bytes`(M) | 정수(바이트) | 아님 | 1048576 (1 MiB) | 65536~16777216 (64 KiB~16 MiB) | WebSocket 논리 메시지 크기 상한. 프레임 분할 전후에 같은 제한이다. B와 M 사이에 크기 제약은 없다. |

모든 `[limits]` 키는 재로드 대상이다. 적용 시점은 1.8절을 따른다.

프레임 안에서 스트리밍하며 방향당 미전달 보관 바이트는 B 이하다. B보다 큰 유효 프레임도 전체를 저장하지 않고 수락한다. 분할 프레임을 합친 논리 메시지가 M을 넘으면 1009로 닫고 추가 전달을 멈춘다.

#### `[timeouts]`

| 키(기호) | 자료형 | 필수 여부 | 기본값 | 유효 범위 | 의미 |
| --- | --- | --- | --- | --- | --- |
| `handshake_secs`(H) | 정수(초) | 아님 | 10 | 1~120 | Repeater 초기 교환 제한 시간. 초기 교환 상태에 들어간 때부터 잰다. WS·WSS에서는 초기 교환 상태가 `101` 응답을 보낸 때 들어가므로, 그때부터 잰다. |
| `tls_upgrade_secs`(U) | 정수(초) | 아님 | 10 | 1~120 | WSS의 TLS 협상과 WS·WSS의 HTTP 업그레이드를 합친 제한 시간. 접속 수락 때부터 잰다. 관리 리스너에서는 TLS 협상과 첫 요청 머리 읽기에 쓴다. 관리 리스너는 첫 요청 머리가 끝나기 전에는 수락 때부터 잰 절대 기한이고, 머리가 끝난 뒤에는 읽기·쓰기가 없는 동안만 잰다. 예외: 검증·수락된 관리자 종료 요청의 정리 완료 대기 중에만 U를 멈추고, 응답 쓰기부터 다시 잰다. |
| `wait_secs`(W) | 정수(초) | 아님 | 3600 | 10~86400 | Mode II 상대 대기 제한 시간. 유효한 대기 등록부터 매칭까지다. |
| `connect_secs`(C) | 정수(초) | 아님 | 10 | 1~120 | Mode I 대상 연결 제한 시간. 주소 해석 시작부터 TCP 연결 성립까지를 하나로 잰다. |
| `close_secs`(E) | 정수(초) | 아님 | 10 | 1~120 | EOF 이후 반대 방향 전달과 종료 교환(WebSocket close 포함)을 기다리는 제한 시간. |
| `shutdown_grace_secs`(G) | 정수(초) | 아님 | 30 | 0~600 | 정상 종료 때 활성 세션에 주는 유예 시간. 0은 유예 없이 바로 정리한다. |

모든 `[timeouts]` 키는 재로드 대상이다. 적용 시점은 1.8절을 따른다.

#### `[keepalive]`

| 키(기호) | 자료형 | 필수 여부 | 기본값 | 유효 범위 | 의미 |
| --- | --- | --- | --- | --- | --- |
| `tcp_idle_secs`(K 유휴) | 정수(초) | 아님 | 60 | 10~3600 | TCP keepalive 첫 탐색 전의 유휴 시간. |
| `tcp_interval_secs`(K 탐색 간격) | 정수(초) | 아님 | 10 | 1~300 | 탐색 사이의 간격. |
| `tcp_probes`(K 탐색 횟수) | 정수 | 아님 | 6 | 1~20 | 응답 없는 탐색을 몇 번 보낸 뒤 끊긴 연결로 볼지 정한다. |
| `ws_ping_secs`(Kw ping) | 정수(초) | 아님 | 30 | 5~300 | WS·WSS 연결에 보내는 ping 주기. |
| `ws_pong_timeout_secs`(Kw pong 제한) | 정수(초) | 아님 | 30 | 5~300 | ping 뒤 pong을 기다리는 제한 시간. |

K의 감지 시간은 `tcp_idle_secs + tcp_interval_secs × tcp_probes`다. 기본값은 120초다. 중계 측 TCP 소켓 전체에 적용한다(WS·WSS 하부 TCP 포함). 모든 `[keepalive]` 키는 재로드 대상이다. 적용 시점은 1.8절을 따른다.

#### `[management]`, `[management.login_limit]`, `[management.session]`

| 키(기호) | 자료형 | 필수 여부 | 기본값 | 유효 범위·의미 |
| --- | --- | --- | --- | --- |
| `management.listen` | 문자열(주소) | 필수 | 없음 | 관리 리스너 주소(1.1절). 포트까지 필수다. 루프백도 쓸 수 있다. |
| `management.cert_file` | 문자열(경로) | 아님. `key_file`과 함께 쓴다. | 없음 | PEM 인증서 체인(1.9절). 두 키를 모두 쓰면 HTTPS, 모두 생략하면 평문 HTTP다. 평문 HTTP는 루프백 주소에서만 허용한다. |
| `management.key_file` | 문자열(경로) | 아님. `cert_file`과 함께 쓴다. | 없음 | PEM 개인키(1.9절). |
| `management.config_edit` | 불리언 | 아님 | `false` | `true`이면 관리 API·대시보드에서 편집 대상 키를 바꿀 수 있다(1.8·1.10절). 재시작 필요. 편집 대상 아님. |
| `management.login_limit.per_account`(F 계정별 횟수) | 정수 | 아님 | 5 | 1~100. 계정별로 `window_secs` 안에 센 로그인 실패 횟수 기준. |
| `management.login_limit.per_source`(F 출발지별 횟수) | 정수 | 아님 | 20 | 1~100. 출발지 IP별로 `window_secs` 안에 센 실패 횟수 기준. |
| `management.login_limit.window_secs`(F 집계 시간) | 정수(초) | 아님 | 900 (15분) | 60~86400 (1~1440분). 실패를 세는 시간 창. |
| `management.login_limit.lockout_secs`(F 제한 시간) | 정수(초) | 아님 | 900 (15분) | 60~86400 (1~1440분). 기준을 넘은 뒤 로그인을 거절하는 시간. |
| `management.session.idle_secs`(Si) | 정수(초) | 아님 | 1800 (30분) | 300~28800 (5~480분). 관리 세션 유휴 만료 시간. 사용자 행동 요청만 연장한다. |
| `management.session.max_lifetime_secs`(Sa) | 정수(초) | 아님 | 43200 (12시간) | 3600~259200 (1~72시간). 관리 세션 절대 최대 수명. |

`management.cert_file`·`key_file`이 있으면 두 경로 값과 가리키는 파일 내용은 재로드 대상이다. HTTP·HTTPS 전환(두 키를 쓰는지 여부), `management.listen`, 로그인 제한, 세션 키는 재시작이 필요하다. 로그인 제한 응답은 [관리 스펙 3.0절](../specs/management.md#30-관리자-로그인과-세션)이, 쿠키·교환 형식은 관리 API 계약이 정한다.

#### `[dashboard]`, `[recent_closed]`, `[status]`, `[log]`, `[reload]`

아래 표는 `[recent_logs]`와 `[metrics]`도 함께 정한다.

| 키(기호) | 자료형 | 필수 여부 | 기본값 | 유효 범위·의미 |
| --- | --- | --- | --- | --- |
| `dashboard.poll_secs`(P) | 정수(초) | 아님 | 2 | 1~60. 대시보드 폴링 주기. 화면은 VNC Relay의 값을 따른다. |
| `dashboard.query_timeout_secs` | 정수(초) | 아님 | 5 | 1~60. 폴링 조회의 제한 시간. |
| `recent_closed.max_entries`(R) | 정수 | 아님 | 100 | 0~10000. 최근 종료 목록의 최대 항목 수. 0이면 목록을 보관하지 않는다. |
| `recent_logs.max_entries` | 정수 | 아님 | 1000 | 0~10000. 메모리에 보관할 최근 운영 로그 사건 수. 0이면 보관하지 않는다. 재시작하면 목록이 빈다. `log.output`이나 출력 쓰기 성공 여부와 무관하다. |
| `status.listen` | 문자열(주소) | 필수 | 없음 | 상태 리스너 주소(1.1절). 포트까지 필수다. 루프백을 쓰기를 권장한다. 루프백이 아니면 경고 `status_listen_not_loopback`을 기록한다. |
| `metrics.enabled` | 불리언 | 아님 | `false` | `true`이면 상태 리스너가 `GET /metrics`에 [메트릭 계약](metrics-v1.md)의 Prometheus 텍스트로 응답한다. `false`이면 그 경로는 404다. 관리 API·대시보드의 메트릭 화면은 이 값과 관계없이 쓸 수 있다. 재시작 필요. 편집 대상 아님. |
| `log.output` | 문자열 | 아님 | `"stdout"` | `"stdout"`(표준 출력) 또는 로그 파일 경로. 파일이면 이어 쓴다. 파일이 없으면 만든다. 이름이 `stdout`인 파일은 `"./stdout"`으로 쓴다. VNC Relay가 읽는 설정·계정·TLS·ticket 공개 키·IP 정보 DB 파일과 같은 파일이면 로그가 그 파일을 덧써서 망가뜨리므로 `config_value_out_of_range`다. 운영자가 파일을 교체하면 같은 경로를 다시 연다([운영 정보 계약 1.1절](ops-info-v2.md#11-로그-일반-규칙) "파일 다시 열기"). 회전 시점·보관은 운영자 책임이다. Windows 서비스 실행(`service install`·`service run`)에서는 파일 경로여야 한다. `"stdout"`이면 `service_log_stdout`이다([CLI 계약 1.9절](cli-v1.md#19-windows-서비스-실행)). |
| `reload.settle_secs`(D) | 정수(초) | 아님 | 5 | 1~60. 마지막 변경을 감지한 뒤 적용·실패 결과를 확인할 때까지의 최대 시간. |
| `reload.poll_secs`(Dp) | 정수(초) | 아님 | 30 | 5~600. OS 파일 알림을 놓친 변경을 찾는 주기 확인 간격. 로그 파일을 다시 여는 주기도 이 값이다. |

`[dashboard]`·`[recent_closed]`·`[recent_logs]`·`[status]`·`[metrics]`·`[log]`·`[reload]`의 모든 키는 재시작이 필요하다. `status.listen`은 UltraVNC에 대응하는 기본 포트가 없어 포트까지 필수로 둔다. D의 이름 `settle_secs`는 "안정될 때까지 기다리는 시간"으로 읽을 수 있다. 이 계약에서 D는 [운영 스펙 2절](../specs/operations.md#2-상태와-검증-매개변수)의 정의대로 결과 확인 제한 시간이다. 변경 안정화 대기는 D 안에서 구현이 정한다.

#### `[ip_info]`

| 키(기호) | 자료형 | 필수 여부 | 기본값 | 유효 범위·의미 |
| --- | --- | --- | --- | --- |
| `ip_info.country_db` | 문자열(경로) | 아님 | 없음 | 국가 조회에 쓸 IP 정보 DB 파일 경로(1.1절 경로 값). 형식은 1.12절을 따른다. 생략하면 접속 출처 통계에 국가를 쓰지 않는다. |
| `ip_info.asn_db` | 문자열(경로) | 아님 | 없음 | ASN(인터넷 경로를 운영하는 조직의 번호) 조회에 쓸 IP 정보 DB 파일 경로. 형식은 1.12절을 따른다. 생략하면 ASN을 쓰지 않는다. `country_db`와 같은 경로여도 된다. |

`[ip_info]`의 두 키는 재시작이 필요하며 편집 대상이 아니다. 가리키는 파일의 내용은 설정 재로드와 따로 감시해 다시 읽는다(1.12절). 파일이 없거나 형식이 맞지 않아도 설정 오류가 아니다. 경고 `ip_db_unavailable`(2.2절)을 기록하고 그 정보 없이 운영한다. 값을 쓰는 조회는 [관리 API 계약](management-api-v1.md)의 접속 출처 조회가 정한다.

### 1.3 IP 항목 문법

`allow`·`trusted_proxies`·`relay.deny.sources` 배열의 각 문자열은 항목 하나다. 세 키는 같은 IP 항목 문법을 쓴다. 한 문자열에 여러 항목을 넣을 수 없다. 공백은 어디에도 허용하지 않는다. 빈 문자열은 잘못된 표기다. IPv4와 IPv6를 모두 쓴다.

| 형태 | 문법 | 규칙 | 예 |
| --- | --- | --- | --- |
| 단일 IPv4 | 십진수 4개를 점으로 이은 표기 | 각 자리 0~255. 앞자리 0(`01`)은 받지 않는다. | `198.51.100.7` |
| 단일 IPv6 | RFC 4291 텍스트 표기 | 압축(`::`)과 대소문자 혼용을 받는다. 대괄호·영역 ID(`%eth0`)·점 표기 IPv4는 받지 않는다. | `2001:db8::1` |
| CIDR | `주소/접두사` | 접두사는 십진수. IPv4 0~32, IPv6 0~128. 주소의 호스트 비트가 모두 0이어야 한다. | `198.51.100.0/24`, `2001:db8::/32` |
| 범위 | `주소-주소` | 두 주소는 같은 체계다. 시작 ≤ 끝이다. 양 끝을 모두 포함한다. | `203.0.113.10-203.0.113.20` |

다음은 설정 오류다.

| 조건 | 오류 코드 |
| --- | --- |
| 표기 오류(위 문법에 맞지 않음, 공백, 빈 문자열, 와일드카드, 접두사 범위 초과, 호스트 비트가 0이 아닌 CIDR) | `config_ip_item_invalid` |
| 범위의 시작이 끝보다 큼 | `config_ip_range_reversed` |
| 범위의 두 주소가 서로 다른 체계(IPv4와 IPv6) | `config_ip_range_family_mixed` |

항목의 주소가 `::ffff:0:0/96`(IPv4-mapped IPv6) 안에 있으면 `config_ip_item_invalid`다. VNC Relay는 이 대역의 상대 주소를 IPv4 주소로 바꿔 비교한다. 겹치거나 중복된 항목은 오류도 경고도 아니다. 상대 IP가 항목 중 하나라도 일치하면 허용이다.

`relay.deny.sources`는 같은 문법과 같은 오류 코드를 쓴다. 진단 `key`는 `relay.deny.sources[i]`다. 이 목록에서는 상대 IP가 항목 중 하나라도 일치하면 거절이다. 빈 배열은 아무것도 차단하지 않는다. 한 체계 전체를 덮는 항목(`0.0.0.0/0`, `::/0`)에 대한 특별한 경고나 오류는 없다.

`allow`의 IPv4 또는 IPv6 한 체계 전체를 덮는 항목은 허용하며 경고 `allow_all_source`를 시작·재로드 때 기록한다. 표기와 관계없이 항목 하나가 그 체계의 전체 주소를 덮으면 해당한다. `0.0.0.0/0`, `::/0`이 해당하고, 같은 효과를 내는 범위(`0.0.0.0-255.255.255.255`, `::-ffff:ffff:ffff:ffff:ffff:ffff:ffff:ffff`)도 해당한다. 서로 다른 여러 항목을 합쳐야 전체가 되는 경우(예: `0.0.0.0/1`과 `128.0.0.0/1`)는 판정하지 않는다. 합집합 계산을 요구하지 않기 위해서이며, 범위가 넓은 목록은 운영자가 직접 확인한다.

위 전체 주소 판정은 `trusted_proxies`에도 같다. 이 목록의 전체 주소 항목은 모든 상대가 전달 주소를 제시하도록 신뢰하므로 주의해야 한다. 시작·재로드 때 `listener`, `item`, `phase`를 가진 `trust_all_proxies` 경고를 기록한다. `allow_all_source`는 WS·WSS 역할 목록이면 `role`도 기록한다.

### 1.4 Origin 값 문법과 비교

각 WS·WSS 역할의 `allowed_origins` 문자열은 브라우저가 보내는 `Origin` 헤더와 비교할 값 하나다. 와일드카드는 없다. `trusted_proxies`는 Origin 허용 목록을 대신하지 않는다. 신뢰 프록시를 거친 요청도 선택한 역할의 Origin 검사를 받는다.

| 부분 | 규칙 |
| --- | --- |
| 형식 | `scheme://host[:port]`. 경로·쿼리·조각·사용자 정보·끝의 `/`·공백은 받지 않는다. |
| `scheme` | `http` 또는 `https`. 대소문자를 구분하지 않고 받는다. |
| `host` | ASCII 도메인 이름, IPv4, 또는 대괄호로 묶은 IPv6(`[2001:db8::1]`). 한글 등 비ASCII 도메인은 punycode로 적는다. `*` 같은 와일드카드는 받지 않는다. |
| `port` | 생략하거나 1~65535의 십진수. |
| 오류 | 위 규칙에 맞지 않으면 `config_origin_invalid`. 값 `null`도 받지 않는다. |

비교 규칙. 이 절이 Origin 값 문법과 정규화의 유일한 기준이며 [WebSocket 중계 계약 1.3절](websocket-relay-v2.md#13-origin-비교)은 이 규칙을 인용한다. VNC Relay는 허용 값과 요청의 `Origin` 헤더 값을 같은 방식으로 정규화한 뒤 비교한다.

1. 스킴과 호스트는 ASCII 소문자로 바꿔 비교한다. 요청 값에 비ASCII 문자가 있으면 일치하지 않는다.
2. 기본 포트(http 80, https 443)를 생략한 표기는 그 포트를 명시한 표기와 같은 값이다. 그 밖의 포트는 숫자가 같을 때만 일치한다.
3. 정규화한 스킴·호스트·포트가 모두 같을 때만 일치한다. 하위 도메인은 다른 호스트다.
4. 호스트가 IPv6이면 대괄호를 포함한 소문자 문자열로 비교한다. 주소를 풀어 쓰거나 줄여 쓴 표기를 같은 값으로 보지 않는다.
5. 요청 값의 스킴이 `http`·`https`가 아니면(`null` 포함) 일치하지 않는다. 요청 값에 경로·쿼리·후행 슬래시·사용자 정보가 있으면 일치하지 않는다.
6. 정규화한 값이 같은 항목이 둘 이상이어도 오류가 아니다.
7. 요청에 `Origin` 헤더가 없으면 이 비교를 하지 않는다. IP 검사와 켠 역할의 접속 ticket 확인(1.2절)은 그대로 한다([WS 스펙 2절](../specs/websocket.md#2-상태와-리스너-책임)). 요청에 `Origin` 헤더가 둘 이상이면 비교하지 않고 요청 오류다(HTTP 상태는 WebSocket 중계 계약이 정한다).

### 1.5 Mode I 대상 허용 항목 문법

`mode1.allow_targets`의 각 문자열은 `대상:포트` 항목이다. 이 정책은 출발지 IP 허용 목록과 별개다.

| 부분 | 문법 | 규칙 |
| --- | --- | --- |
| 대상 | IP 항목(1.3절) 또는 DNS 이름 | IPv6 항목(단일·CIDR·범위)은 대괄호로 묶는다. |
| DNS 이름 | 점으로 구분한 라벨. ASCII 영문·숫자·하이픈 | 라벨 1~63자, 전체 253자 이하. 하이픈으로 시작·끝나지 않는다. 끝의 점은 지운다. 대소문자를 구분하지 않는다. 와일드카드·비ASCII는 받지 않는다. |
| 포트 | `포트` 또는 `시작-끝` | 각 포트 1~65535. 시작 ≤ 끝. 생략·`*`는 받지 않는다. |

구분은 다음 순서로 한다.

1. 문자열이 `[`로 시작하면 짝이 되는 `]`까지가 대상이고, 바로 뒤에 `:포트`가 와야 한다.
2. `[`로 시작하지 않으면 `:`는 정확히 하나여야 한다. 앞이 대상, 뒤가 포트다.
3. 대상에 `/`가 있거나, 숫자·점·하이픈만으로 이루어졌거나, `:`가 있으면 IP 항목이다. 그 밖은 DNS 이름이다. 숫자·점만으로 된 이름 모양이 IPv4 문법에 맞지 않으면 `config_target_item_invalid`다.

예: `192.0.2.20:5900`, `192.0.2.0/24:5900-5905`, `[2001:db8::/32]:5900`, `[2001:db8::1-2001:db8::9]:5900-5901`, `pc1.example:5900`.

표기 오류, 시작이 끝보다 큰 포트 범위, IP 항목의 오류(역순 범위·체계 혼합)는 모두 `config_target_item_invalid`다. 메시지에 세부 원인을 적는다.

판정은 최종 연결 IP에도 적용한다([PRD FR-02](../requirements/PRD.md#fr-02-mode-i--대상-지정-중계), [중계 스펙 3.2절](../specs/relay.md#32-mode-i)). 판정 순서는 다음과 같다.

| 뷰어가 지정한 대상 | 허용 조건 |
| --- | --- |
| IP | 그 IP와 포트가 IP 항목 중 하나와 일치한다. |
| DNS 이름 | (1) 이름과 포트가 이름 항목 중 하나와 일치하고, (2) 주소 해석 결과 중 실제로 연결할 IP와 포트가 IP 항목 중 하나와 일치한다. |

이름 항목은 이름만 허용한다. 이름이 어떤 IP로 해석되든 IP 항목에 없으면 연결하지 않는다. 해석 결과 중 IP 항목에 맞지 않는 주소는 시도하지 않고, 맞는 주소가 없으면 거절한다. 검사한 IP가 아닌 주소로는 연결하지 않는다. 이름 항목이 없으면 이름으로 지정한 대상은 모두 거절한다. 빈 배열은 모든 대상을 거절한다.

대상의 IP 항목이 포트와 관계없이 한 체계의 전체 주소를 덮으면(판정은 1.3절 규칙과 같다) 허용하되 경고 `allow_all_target`을 시작·재로드 때 기록한다. 임의 대상에 접속하는 공개 프록시가 되지 않도록 운영자가 항목을 좁혀야 한다.

### 1.6 값 관계 검사

시작과 재로드 후보 검증에서 모두 검사한다. 위반은 `config_relation_violated` 또는 지정한 코드다.

| 관계 | 조건 | 위반 코드 |
| --- | --- | --- |
| Lw ≤ L | `limits.waiting` ≤ `limits.relay_connections` | `config_value_out_of_range`(범위의 상한이 L이다) |
| Si ≤ Sa | `management.session.idle_secs` ≤ `management.session.max_lifetime_secs` | `config_relation_violated` |
| 평문 관리 리스너는 루프백만 | `management.cert_file`·`key_file`이 모두 없으면 `management.listen`의 IP가 루프백(`127.0.0.0/8` 또는 `::1`)이어야 한다. `0.0.0.0`·`::`는 루프백이 아니다. | `config_plaintext_management_not_loopback` |
| 관리 TLS 파일 쌍 | `management.cert_file`과 `management.key_file`은 둘 다 쓰거나 둘 다 생략한다. | `config_tls_pair_incomplete` |
| WSS 파일 필수 | `relay.wss.viewer.enabled` 또는 `relay.wss.server.enabled`가 `true`이면 `relay.wss.cert_file`·`relay.wss.key_file`이 모두 있어야 한다. | `config_missing_key` |
| 리스너 주소 중복 금지 | 켠 TCP 리스너, 역할이 하나라도 켜진 `relay.ws.listen`·`relay.wss.listen`, `management.listen`, `status.listen` 중 두 곳의 `IP:포트`가 완전히 같으면 안 된다. WS·WSS의 두 역할은 같은 리스너를 쓰므로 역할끼리는 중복으로 세지 않는다. TCP는 기본 포트를 붙인 값으로 비교한다. 와일드카드와 구체 주소의 겹침은 OS가 바인드 때 알려 준다. `trusted_proxies`는 이 검사에 영향을 주지 않는다. | `config_listen_conflict` |
| Argon2id 하한 | `admin.argon2` 값이 하한(19456·2·1) 미만이면 안 된다. | `config_value_out_of_range` |
| 역할별 공개 키 분리 | `relay.ticket.viewer.enabled`와 `relay.ticket.server.enabled`가 모두 `true`이면 두 `public_keys_file`에 같은 공개 키(같은 `x`·`y`)가 없어야 한다. | `ticket_keys_invalid` |
| 차단 목록과 신뢰 프록시 분리 | `relay.deny.sources`의 항목이 역할이 하나라도 켜진 `relay.ws`·`relay.wss` 리스너의 `trusted_proxies` 항목과 주소를 하나라도 공유하면 안 된다. 같은 체계에서 두 항목의 주소 구간이 겹치는지 본다. 진단 `key`는 `relay.deny.sources[i]`다. 역할이 모두 꺼진 리스너의 `trusted_proxies`는 비교하지 않는다. 시작에서 위반하면 시작 실패(종료 코드 3)다. 재로드·편집 후보에서 위반하면 후보 전체를 거절하며, 관리 API 편집은 `400 config_invalid`다. | `config_deny_overlaps_proxy` |

### 1.7 시작 때 필수 키

| 조건 | 필수 키 | 누락 때 결과 |
| --- | --- | --- |
| 항상 | `admin.accounts_file`, `management.listen`, `status.listen` | `config_missing_key`, 시작 실패 |
| TCP 진입점 `enabled = true` | 그 테이블의 `listen`, `allow` | `config_missing_key`, 시작 실패 |
| WS·WSS 리스너의 역할이 하나라도 켜짐 | 그 리스너 테이블의 `listen` | `config_missing_key`, 시작 실패 |
| WS·WSS 역할 `enabled = true` | 그 역할 테이블의 `allow` | `config_missing_key`, 시작 실패 |
| WSS 역할이 하나라도 켜짐 | `relay.wss.cert_file`, `relay.wss.key_file` | `config_missing_key`, 시작 실패 |
| `mode1.enabled = true` | `mode1.allow_targets` | `config_missing_key`, 시작 실패 |
| `relay.ticket.viewer.enabled` 또는 `relay.ticket.server.enabled`가 `true` | 그 표의 `issuer`, `relay_host`, `public_keys_file` | `config_missing_key`, 시작 실패 |

`config_missing_key`의 오류는 키의 전체 경로를 알려 준다. 준비된 관리자 계정이 없는 경우는 설정 오류가 아니라 계정 파일 오류다([CLI·계정 파일 계약 2.2절](cli-v1.md#22-오류-코드)). 켠 진입점의 허용 목록 생략을 공개 허용으로 바꾸지 않는다.

### 1.8 재로드 구분

[운영 스펙 3.3절](../specs/operations.md#33-파일-변경-자동-감지와-부분-재로드)을 키에 적용한 표다. 재로드 대상은 아래 44개다. 목록에 없는 키는 모두 "재시작 필요"다. 이미 맺은 연결·이미 시작한 타이머·이미 설정한 소켓 옵션은 이전 값을 유지한다. IP·프록시·ticket 검사의 적용 시점은 아래 표를 따른다. 차단 목록은 예외로, 열린 연결 일부를 바로 끊는다.

| 재로드 대상 | 적용 시점 |
| --- | --- |
| `relay.tcp_viewer.allow` | 새 TCP 뷰어 접속부터 |
| `relay.tcp_server.allow` | 새 TCP 서버 접속부터 |
| `relay.ws.trusted_proxies` | 교체 뒤 다음 수락 시점 또는 업그레이드 시점 검사부터. 이미 통과한 검사의 결과는 유지한다. |
| `relay.wss.trusted_proxies` | 교체 뒤 다음 수락 시점 또는 업그레이드 시점 검사부터. 이미 통과한 검사의 결과는 유지한다. |
| `relay.ws.viewer.allow` | 교체 뒤 새 수락 시점의 켜진 역할 합집합 검사와 새 업그레이드 시점의 역할 검사부터 |
| `relay.ws.server.allow` | 교체 뒤 새 수락 시점의 켜진 역할 합집합 검사와 새 업그레이드 시점의 역할 검사부터 |
| `relay.wss.viewer.allow` | 교체 뒤 새 수락 시점의 켜진 역할 합집합 검사와 새 업그레이드 시점의 역할 검사부터 |
| `relay.wss.server.allow` | 교체 뒤 새 수락 시점의 켜진 역할 합집합 검사와 새 업그레이드 시점의 역할 검사부터 |
| `relay.ws.viewer.allowed_origins` | 교체 뒤 Origin 검사를 받는 새 업그레이드 요청부터 |
| `relay.ws.server.allowed_origins` | 교체 뒤 Origin 검사를 받는 새 업그레이드 요청부터 |
| `relay.wss.viewer.allowed_origins` | 교체 뒤 Origin 검사를 받는 새 업그레이드 요청부터 |
| `relay.wss.server.allowed_origins` | 교체 뒤 Origin 검사를 받는 새 업그레이드 요청부터 |
| `relay.deny.sources` | 교체 뒤 새 수락·새 업그레이드·새 등록부터. 교체 직후에는 열린 활성 세션과 대기 연결도 검사한다. 목록 값이 이전과 다르면, 클라이언트 주소가 항목과 일치하는 대기 연결과 활성 세션(세션 전체)을 바로 끊는다. 활성 세션은 뷰어나 Mode II 서버의 클라이언트 주소로 판정하며 Mode I 대상 주소는 보지 않는다. 이미 정리 중인 세션은 기존 종료 원인을 유지한다. 목록이 그대로이거나 줄기만 하면 끊을 연결이 없다. 끊김의 원인·코드는 [ops-info](ops-info-v2.md#16-원인-코드)·[WebSocket 계약](websocket-relay-v2.md#15-close-코드)이 정한다. |
| `relay.wss.cert_file` | 경로 값과 파일 내용. 새 TLS 핸드셰이크부터. 기존 TLS 연결 유지 |
| `relay.wss.key_file` | 경로 값과 파일 내용. 새 TLS 핸드셰이크부터. 기존 TLS 연결 유지 |
| `management.cert_file` | 경로 값과 파일 내용. 새 TLS 핸드셰이크부터. 기존 TLS 연결 유지 |
| `management.key_file` | 경로 값과 파일 내용. 새 TLS 핸드셰이크부터. 기존 TLS 연결 유지 |
| `relay.ticket.viewer.enabled` | 교체 뒤 새 업그레이드 요청부터. 이미 101을 보낸 연결의 중계 ID 대조와 `sx` 타이머, 사용 기록은 유지한다. |
| `relay.ticket.viewer.issuer` | 교체 뒤 ticket 확인을 시작하는 새 업그레이드 요청부터 |
| `relay.ticket.viewer.relay_host` | 교체 뒤 ticket 확인을 시작하는 새 업그레이드 요청부터 |
| `relay.ticket.viewer.public_keys_file` | 경로 값과 파일 내용. 교체 뒤 새 ticket 확인부터 |
| `relay.ticket.viewer.max_lifetime_secs` | 교체 뒤 ticket 확인을 시작하는 새 업그레이드 요청부터 |
| `relay.ticket.server.enabled` | 교체 뒤 새 업그레이드 요청부터. 이미 101을 보낸 연결의 중계 ID 대조와 `sx` 타이머, 사용 기록은 유지한다. |
| `relay.ticket.server.issuer` | 교체 뒤 ticket 확인을 시작하는 새 업그레이드 요청부터 |
| `relay.ticket.server.relay_host` | 교체 뒤 ticket 확인을 시작하는 새 업그레이드 요청부터 |
| `relay.ticket.server.public_keys_file` | 경로 값과 파일 내용. 교체 뒤 새 ticket 확인부터 |
| `relay.ticket.server.max_lifetime_secs` | 교체 뒤 ticket 확인을 시작하는 새 업그레이드 요청부터 |
| `mode1.allow_targets` | 교체 뒤 시작하는 Mode I 대상 연결의 허용 판정부터. 이미 성립한 세션 유지 |
| `limits.relay_connections`(L), `limits.admin_connections`(Lm) | 교체 뒤 새 연결 수락 판정부터. 올리면 바로 적용한다. 낮춘 뒤 사용량이 새 상한 이상이면 기존 연결은 유지하고, 사용량이 새 상한 아래로 내려갈 때까지 새 연결을 거절한다. VNC Relay 요약의 상한도 새 값 |
| `limits.waiting`(Lw) | 교체 뒤 새 대기 등록부터. 새 상한을 넘는 기존 대기도 유지 |
| `limits.buffer_bytes`(B) | 교체 뒤 수락하는 연결부터 |
| `limits.ws_message_bytes`(M) | 교체 뒤 업그레이드하는 WS·WSS 연결부터 |
| `timeouts.handshake_secs`(H) | 교체 뒤 시작하는 초기 교환부터 |
| `timeouts.tls_upgrade_secs`(U) | 교체 뒤 수락하는 WS·WSS·관리 연결부터 |
| `timeouts.wait_secs`(W) | 교체 뒤 등록하는 대기 연결부터. 기존 대기 기한 유지 |
| `timeouts.connect_secs`(C) | 교체 뒤 시작하는 대상 연결 시도부터 |
| `timeouts.close_secs`(E) | 교체 뒤 시작하는 종료 교환부터. 세션 정보 응답의 `dashboard.terminate_timeout_secs`도 그 뒤 응답부터 E + 5초 |
| `timeouts.shutdown_grace_secs`(G) | 교체 뒤 시작하는 정상 종료부터. 이미 시작한 유예 유지 |
| `keepalive.tcp_idle_secs`, `keepalive.tcp_interval_secs`, `keepalive.tcp_probes` | 교체 뒤 수락·연결하는 TCP 소켓부터 |
| `keepalive.ws_ping_secs`, `keepalive.ws_pong_timeout_secs` | 교체 뒤 업그레이드하는 WS·WSS 연결부터 |

재시작이 필요한 변경에는 다음이 포함된다: TCP 진입점·WS·WSS 역할·모드의 `enabled`, 모든 `listen`, `admin.accounts_file`, `admin.argon2`, `[management]`의 인증서·개인키 이외 키(HTTP·HTTPS 전환과 `management.config_edit` 포함), `[dashboard]`, `[recent_closed]`, `[recent_logs]`, `[status]`, `[metrics]`, `[ip_info]`, `[log]`, `[reload]`. 접속 ticket 표의 `enabled`는 재로드 대상이다.

규칙:

1. 감시 대상은 설정 파일과, 역할이 하나라도 켜진 WSS 리스너·관리 리스너가 쓰는 `cert_file`·`key_file`, `enabled = true`인 ticket 표의 `public_keys_file`이 가리키는 파일이다. 모든 WSS 역할이 꺼져 있으면 그 리스너의 TLS 파일은 감시하지 않는다. 계정 파일은 감시하지 않는다([CLI·계정 파일 계약 1.7절](cli-v1.md#17-vnc-relay-실행-중-계정-파일-변경)).
2. 후보는 파일을 읽어 기본값을 채운 유효 설정이다. 설정 값이 같으면 주석·공백·키 순서·기본값 명시 여부가 달라도 차이가 없다.
3. 후보 검증은 이 문서 1.1~1.7절과 접속 ticket 공개 키 파일 검사(1.11절)를 모두 포함한다. 알 수 없는 키와 모든 필수 키 검사도 같다. 인증서·개인키 쌍은 개인키가 인증서에 맞아야 한다. 한쪽 파일만 바뀌어 맞지 않으면 후보는 유효하지 않다.
4. 재로드 대상이 아닌 값이 실행 중 값과 다르면 후보 전체를 `reload_restart_required`로 거절한다. 그 차이가 파일에 남아 있는 동안 이후 재로드 대상 변경(IP·인증서·관리 API 편집 포함)도 모두 거절한다.
5. 후보가 유효하고 차이가 재로드 대상뿐이면 재로드 대상 값을 한 번에 교체한다. 일부만 적용하지 않는다.
6. 검증 실패는 `reload_rejected`다. 실패 원인 코드(2절)를 함께 알린다. 기존 설정·연결을 유지한다.
7. OS 파일 알림을 놓친 변경은 `reload.poll_secs`(Dp) 주기 확인으로 감지한다. 감시 자체가 실패하면 `reload_watch_failed`를 알리고 이전 유효 설정으로 계속 운영한다. 알림을 놓친 변경의 최대 지연은 Dp + D다.
8. 편집 대상은 재로드 대상 44개에서 인증서·개인키 경로 4개(`relay.wss.cert_file`, `relay.wss.key_file`, `management.cert_file`, `management.key_file`)와 공개 키 파일 경로 2개(`relay.ticket.viewer.public_keys_file`, `relay.ticket.server.public_keys_file`)를 뺀 38개다. 이 6개 경로는 설정 보기에만 나온다. 인증서 갱신과 공개 키 교체는 같은 경로의 파일 내용을 바꾸는 방식으로 한다.
9. TCP 진입점의 `allow`와 WS·WSS 역할의 `allow`·`allowed_origins`는 해당 진입점·역할이 켜져 있을 때만 편집할 수 있다. 리스너의 `trusted_proxies`는 역할이 하나라도 켜져 있을 때 편집할 수 있다. ticket 표의 편집 대상 4개(`enabled`, `issuer`, `relay_host`, `max_lifetime_secs`)는 그 역할이 `[relay.ws]` 또는 `[relay.wss]`에서 하나라도 켜져 있을 때만 편집할 수 있다. `mode1.allow_targets`는 `mode1.enabled = true`일 때만 편집할 수 있다. `relay.deny.sources`는 중계 진입점이 모두 꺼져 있어도 항상 편집할 수 있다. 꺼진 진입점·역할·리스너·모드의 키는 보기에만 나온다. 값이 없으면 API에서 `null`로 보인다.
10. 파일 변경 감지와 관리 API 편집은 같은 후보 검증·전체 교체 규칙을 쓴다. 관리 API는 파일 쓰기 성공 뒤 같은 후보를 즉시 한 번 교체한다. `reload_applied.trigger`는 파일 변경 감지이면 `file_watch`, 관리 API 편집이면 `config_edit`다. 뒤따르는 파일 감지는 차이가 없으므로 다시 교체하거나 `reload_applied`를 기록하지 않는다.
11. `[ip_info]`가 가리키는 IP 정보 DB 파일도 감시 대상이지만 재로드 후보에 넣지 않는다. 파일 내용 변경은 1.12절에 따라 따로 다시 읽는다. 그 결과는 `reload_applied`·`reload_rejected`에 나오지 않는다. 재시작이 필요한 차이가 파일에 남아 있어도 DB 다시 읽기는 막지 않는다.

### 1.9 인증서·개인키 파일 형식

PEM을 쓴다. 파일 내용 검증은 VNC Relay가 한다.

| 키 | 형식 |
| --- | --- |
| `cert_file` | PEM 인코딩 X.509 인증서 한 개 이상. 첫 번째가 서버(리프) 인증서이고 뒤에 중간 인증서를 이어 붙인다. |
| `key_file` | 위 서버 인증서의 개인키 한 개를 담은 PEM. PKCS#8(`BEGIN PRIVATE KEY`)을 권장한다. 지원하는 키는 RSA(PKCS#1·PKCS#8), ECDSA P-256·P-384·P-521(SEC1·PKCS#8), Ed25519(PKCS#8)다. 그 밖의 키(X25519 등)와 손상된 키는 `tls_file_invalid`로 거절한다. |

TLS 1.2 미만은 거절한다. 허용 암호 스위트는 rustls의 aws-lc-rs 암호 모듈(CryptoProvider)이 제공하는 rustls 기본 목록이다. 설정 키가 없으므로 운영자가 바꿀 수 없다. 개인키 파일은 VNC Relay를 실행하는 OS 계정만 읽도록 권한을 제한하기를 권장한다. 인증서·개인키 내용은 로그·오류 메시지에 쓰지 않는다.

### 1.10 관리 API 편집의 파일 쓰기

관리 API는 `serve`가 읽는 같은 TOML 파일에 38개 편집 대상 키의 값을 기록한다. 결과 파일은 같은 로더가 읽는 v4 파일이다. 별도 동적 설정 파일이나 메모리 전용 적용은 없다. 요청·오류 형식은 [관리 API 계약](management-api-v1.md)이 정한다.

| 항목 | 규칙 |
| --- | --- |
| 바꾸는 내용 | `toml_edit`로 실제 바뀐 키의 값만 교체한다. 다른 값·주석·공백·키 순서를 보존한다. |
| 없는 키·테이블 | 키가 없으면 기존 테이블에 넣는다. 테이블도 없으면 파일 끝에 새 테이블로 더한다. |
| 인코딩·줄바꿈 | UTF-8을 쓴다. 새 줄은 파일에서 처음 나오는 줄바꿈 방식을 따른다. 줄바꿈이 없으면 LF를 쓴다. 고치지 않은 바이트는 그대로 유지하며 혼합된 줄바꿈을 통일하지 않는다(제안). |
| 검증 | 고친 내용을 시작·재로드와 같은 로더로 검증한다. 오류이면 파일과 실행 값을 바꾸지 않는다. 편집 전후 파일 바이트가 같으면 쓰기·교체·실행 값 적용을 하지 않는다(제안). |
| 쓰기·교체 | 공유 잠금 안에서 같은 디렉터리의 임시 파일을 쓰고 flush한다. 원자 교체 바로 전에 현재 파일을 다시 읽어 `revision`을 비교한다. 다르면 임시 파일을 지우고 `409 config_conflict`로 거절한다. 이번 요청은 파일·실행 값을 바꾸지 않는다. 같으면 원자 교체 뒤 같은 후보를 한 번에 적용한다(1.8절 규칙 10). 마지막 재확인과 교체 사이의 아주 짧은 틈은 보장 범위가 아니다. 재확인에서 읽기에 실패해도 임시 파일을 지우고 `409 config_conflict`로 거절한다. 이때도 교체·적용하지 않고 `config_edit_rejected.reason = config_conflict`를 기록한다(제안). 그 밖의 쓰기·교체 실패이면 원본 파일과 실행 값을 유지한다. |
| `revision` | 현재 설정 파일 바이트의 SHA-256이다. `sha256:` 뒤에 소문자 16진수 64자를 붙인다. 의미가 같아도 바이트가 바뀌면 달라진다. UTF-8이 아니어도 바이트를 읽었으면 그 바이트의 SHA-256을 반환한다. 보기 응답의 `null`은 바이트를 읽지 못했을 때만 쓴다(제안). |
| OS 쓰기 권한 | `management.config_edit = true`일 때만 서비스 실행 계정에 설정 파일·같은 디렉터리의 임시 파일 생성·원자적 교체에 필요한 쓰기 권한이 필요하다. 편집을 끄면 읽기 권한만으로 운영할 수 있다. |

### 1.11 접속 ticket 공개 키 파일 형식

`public_keys_file`은 [JWKS 파일(RFC 7517 5절)](https://www.rfc-editor.org/rfc/rfc7517#section-5)이다. 형식과 키 교체 규칙은 다음과 같다.

| 항목 | 규칙 |
| --- | --- |
| 파일 | 64 KiB 이하의 UTF-8 JSON 객체다. `keys` 배열에 공개 키 1~16개를 둔다. |
| 키 종류 | `kty`는 `"EC"`, `crv`는 `"P-256"`이어야 한다. |
| 좌표 | `x`·`y`는 패딩 없는 base64url로 인코딩한 각각 32바이트다. 두 좌표는 P-256 곡선 위의 점이어야 한다. |
| 키 식별자 | `kid`는 1~128바이트 문자열이다. 파일 안에서 고유해야 한다. |
| 선택 멤버 | `use`가 있으면 `"sig"`, `alg`가 있으면 `"ES256"`이어야 한다. |
| 금지 멤버 | 개인키 멤버 `d`가 있으면 거절한다. |
| 그 밖의 멤버 | 무시한다. |
| 오류 | 이 형식을 어기거나 두 역할의 공개 키가 같으면(1.6절) `ticket_keys_invalid`다. 파일 내용은 로그·오류 메시지에 쓰지 않는다. |

키를 교체할 때는 새 공개 키를 파일에 더한다. 발급 쪽을 새 서명 키로 바꾼다. 그 역할의 `max_lifetime_secs` + 10초 뒤에 옛 공개 키를 뺀다.

### 1.12 IP 정보 DB 파일 형식

`ip_info.country_db`·`ip_info.asn_db`가 가리키는 파일은 [MaxMind DB 파일 형식](https://maxmind.github.io/MaxMind-DB/) 2.x(MMDB) 파일이다. 운영자가 제공자 사이트에서 내려받아 둔다. VNC Relay는 이 파일을 읽기만 하며, IP 정보를 찾으려고 외부에 요청하지 않는다. 지원하는 제공자는 DB-IP Lite(국가·ASN), IPinfo Lite(국가와 ASN을 담은 한 파일), MaxMind GeoLite(Country·City·ASN)와 같은 필드를 쓰는 GeoIP2 파일이다.

| 항목 | 규칙 |
| --- | --- |
| 파일 | MMDB 2.x 파일 하나. 256 MiB(268,435,456바이트) 이하. 파일 전체를 메모리로 읽은 뒤 닫는다. 압축 파일(`.gz`·`.tar.gz`)은 받지 않는다. 풀어서 둔다. |
| 검사 | 메타데이터와 검색 트리·데이터 영역 전체를 검사한다. 그 뒤 앞쪽 레코드 4096개 안에서 아래 필드를 찾아 필드 형식을 정한다. |
| 국가 필드 | `country_code`(IPinfo Lite) 또는 `country.iso_code`(DB-IP, MaxMind). 앞의 필드가 있는 레코드가 하나라도 있으면 그 필드를 쓴다. 영문 대문자 두 글자(ISO 3166-1 alpha-2) 값만 국가로 쓴다. 그 밖의 값과 빈 값은 국가 없음이다. |
| ASN 필드 | `asn`(IPinfo Lite, `AS` 뒤 십진수)·`as_name` 또는 `autonomous_system_number`·`autonomous_system_organization`(DB-IP, MaxMind). 앞의 필드가 있는 레코드가 하나라도 있으면 그 필드를 쓴다. 번호는 1~4294967295만 쓴다. 이름은 선택이다. |
| 한 파일 | 두 키가 같은 경로를 가리키면 한 번 읽어 함께 쓴다. 각 키의 필드 검사는 따로 한다. |
| 제공자 | 메타데이터의 `database_type`으로 출처 표시에 쓸 제공자를 정한다. `DBIP-`로 시작하면 DB-IP, 대소문자 구분 없이 `ipinfo`를 담으면 IPinfo, `GeoLite`로 시작하면 MaxMind GeoLite, `GeoIP`로 시작하면 MaxMind, 그 밖은 알 수 없음이다. 제공자 판정은 필드 선택에 쓰지 않는다. |
| 오류 | 아래 원인이면 그 키의 DB를 쓰지 않는다(시작). 실행 중이면 이전 DB를 계속 쓴다. 시작·재로드를 거절하지 않으며 경고 `ip_db_unavailable`(2.2절)을 기록한다. |

| 원인 코드 | 조건 |
| --- | --- |
| `file_unreadable` | 파일이 없거나, 읽을 권한이 없거나, 디렉터리이거나, 읽는 중 입출력 오류가 났다. |
| `file_too_large` | 파일이 256 MiB를 넘는다. 내용은 끝까지 읽지 않는다. |
| `invalid_format` | MMDB 2.x 파일이 아니거나 검사에 실패했다. 복사가 끝나지 않은 파일도 여기에 해당할 수 있다. |
| `unsupported_data` | MMDB 파일이지만 그 키에 필요한 국가 또는 ASN 필드를 찾지 못했다. 예: ASN 전용 파일을 `country_db`에 지정했다. |

규칙:

1. 시작 때는 설정 검증과 로그 출력 준비, 변경 감지 준비가 끝난 뒤, 리스너 준비 전에 각 키의 파일을 읽는다. 결과는 키마다 `ip_db_loaded` 또는 `ip_db_unavailable`(`phase = startup`)로 기록한다.
2. 실행 중에는 설정 파일과 같은 OS 파일 알림과 `reload.poll_secs`(Dp) 주기 확인으로 파일 내용 변경을 감지한다. 크기와 수정 시각이 같아도 내용이 다르면 변경이다. 알림을 놓친 변경의 최대 지연은 Dp + D다. 내용이 바뀌면 다시 읽는다. 읽기와 검사 시간은 파일 크기에 비례하므로 큰 파일에서는 이 지연에 더해질 수 있다.
   DB 파일의 디렉터리를 OS 파일 알림에 등록하지 못하면(예: 디렉터리가 아직 없음) 그 파일은 주기 확인으로만 감지한다. 시작 실패나 경고가 아니며 Dp마다 등록을 다시 시도한다. 주기 확인에서 파일을 읽지 못한 것도 `reload_watch_failed`가 아니라 이 절의 `file_unreadable`로 다룬다.
3. 다시 읽기에 성공하면 그 뒤 사건부터 새 DB로 찾고 `ip_db_loaded`(`phase = reload`)를 기록한다. 실패하면 이전 DB를 계속 쓰고 `ip_db_unavailable`(`phase = reload`)을 기록한다. 시작 때 읽지 못했다면 계속 그 정보 없이 운영한다. 실패한 내용과 같은 내용을 다시 감지하면 경고를 다시 쓰지 않는다.
4. 이미 센 사건의 국가·ASN은 바꾸지 않는다.
5. 경로 값을 바꾸려면 재시작해야 한다(1.8절).
6. 파일 경로와 내용은 운영 로그·진단에 쓰지 않는다. IP 정보 DB 사건은 경로 대신 설정 키를 쓴다. 감시 실패의 `detail`에도 DB 파일 경로와 DB 파일만을 위해 등록한 디렉터리를 쓰지 않는다. 접속 출처 조회는 DB의 `database_type`·빌드 시각·제공자와 읽은 시각만 보여 준다. 경로 값은 다른 경로 키와 같이 설정 보기에만 나온다.

제공자의 내려받기·갱신 방법과 라이선스 조건은 [수동 운영 안내](../how-to/operate-relay.md)를 따른다.


## 2. 오류

### 2.1 설정 오류와 준비 실패

모든 진단은 `code`, `key`(점으로 이은 전체 경로. 배열은 0부터 센 `[i]` 첨자), `message`(사람이 읽는 문장)를 가진다. `code`와 `key`는 안정적인 값이다. `message`는 바뀔 수 있다. 진단에 비밀·파일 내용을 넣지 않는다. 시작에서는 가능한 모든 설정 오류를 모아 보고한다. 출력 형식은 [CLI·계정 파일 계약 1.5절](cli-v1.md#15-입력과-출력-규칙)이, 종료 코드는 [2.1절](cli-v1.md#21-종료-코드)이 정한다.

UTF-8이 아닌 파일도 `config_file_unreadable` 진단에 해당한다. 관리 API에서는 `file.state = unreadable`, `diagnostics = []`로 표시한다. 바이트 읽기에 성공했으면 `revision`은 그 바이트의 SHA-256이며, 바이트를 읽지 못했을 때만 `null`이다. 편집 요청은 관리 API 처리 3단계에서 `409 config_file_invalid`와 빈 진단 배열로 거절한다(제안). 요청 처리 순서는 [관리 API 계약](management-api-v1.md)을 따른다.

| 오류 코드 | 의미·형식 | 시작 | 재로드 후보 | 관련 스펙 시나리오 |
| --- | --- | --- | --- | --- |
| `config_file_unreadable` | 설정 파일이 없거나 읽을 수 없거나 UTF-8이 아니다. | 시작 실패 | 일시 소멸 포함, 후보 거절 | OPS-001, OPS-026 |
| `config_syntax_error` | TOML 구문 오류, 중복 키. | 시작 실패 | 후보 거절 | OPS-001, OPS-026 |
| `config_unknown_key` | 알 수 없는 테이블·키. v3 전용 표도 거절한다(3.3절). 메시지에 3.3절을 안내할 수 있으나 문구는 계약이 아니다. | 시작 실패 | 후보 거절 | OPS-001, OPS-066 |
| `config_missing_key` | 필수 키 누락(1.7절). 켠 진입점의 `allow` 생략을 포함한다. | 시작 실패 | 후보 거절 | OPS-001, OPS-038 |
| `config_type_mismatch` | 키의 자료형이 다르다. | 시작 실패 | 후보 거절 | OPS-001 |
| `config_value_out_of_range` | 값이 유효 범위 밖이다. `waiting`이 L 초과인 경우 포함. | 시작 실패 | 후보 거절 | OPS-001, OPS-004~006 |
| `config_relation_violated` | 키 사이 관계(1.6절)를 어겼다. | 시작 실패 | 후보 거절 | OPS-001 |
| `config_listen_invalid` | `listen`이 1.1절의 주소 형식이 아니다. 주소만 쓸 수 없는 키에서 포트를 생략한 경우와 대괄호 없는 IPv6를 포함한다(1.2절). | 시작 실패 | 후보 거절 | OPS-001 |
| `config_listen_conflict` | 두 리스너의 주소·포트가 같다. | 시작 실패 | 후보 거절 | OPS-001 |
| `config_ip_item_invalid` | IP 항목 표기 오류(1.3절). | 시작 실패 | 후보 전체 거절 | OPS-040 |
| `config_ip_range_reversed` | 범위의 시작이 끝보다 크다. | 시작 실패 | 후보 전체 거절 | OPS-040 |
| `config_ip_range_family_mixed` | 범위의 두 주소가 IPv4와 IPv6로 다르다. | 시작 실패 | 후보 전체 거절 | OPS-040 |
| `config_deny_overlaps_proxy` | 차단 목록 항목이 역할이 하나라도 켜진 WS·WSS 리스너의 `trusted_proxies` 항목과 한 주소라도 겹친다(1.6절). `key`는 `relay.deny.sources[i]`다. | 시작 실패(종료 코드 3) | 후보 전체 거절 | OPS-100 |
| `config_origin_invalid` | Origin 값 표기 오류(1.4절). | 시작 실패 | 후보 거절 | WS-027 |
| `config_target_item_invalid` | Mode I 대상 항목 표기 오류(1.5절). | 시작 실패 | 후보 거절 | RLY-007, RLY-008 |
| `config_plaintext_management_not_loopback` | 평문 HTTP 관리 리스너가 루프백이 아닌 주소다. | 시작 실패 | 후보 거절 | OPS-014, OPS-034 |
| `config_tls_pair_incomplete` | `management.cert_file`·`key_file` 중 하나만 있다. | 시작 실패 | 후보 거절 | OPS-034 |
| `tls_file_invalid` | 인증서·개인키 경로·형식 오류. 파일이 없거나 읽을 수 없거나 PEM이 아니거나 지원하지 않는 키 종류이거나 서로 맞지 않는다. 시작 종료 코드는 설정 오류와 같은 3이다([CLI·계정 파일 계약 2.1절](cli-v1.md#21-종료-코드)). | 시작 실패(설정 오류와 같은 종료 코드) | 후보 거절, 기존 인증서 유지 | OPS-002, OPS-026 |
| `ticket_keys_invalid` | 접속 ticket 공개 키 파일 오류다. 파일 없음, 읽을 수 없음, 64 KiB 초과, JSON·JWKS 아님, 1.11절 위반, `kid` 중복, 두 역할의 같은 공개 키(1.6절)가 해당한다. 시작 종료 코드는 설정 오류와 같은 3이다. | 시작 실패(설정 오류와 같은 종료 코드) | 후보 거절, 기존 공개 키 유지 | OPS-070, OPS-072 |
| `log_file_unavailable` | `log.output`이 가리키는 로그 파일을 이어 쓰기로 열 수 없다. 디렉터리가 없거나 권한이 없거나 디렉터리이거나 입출력 오류다. `key`는 `log.output`이다. 설정 검증이 끝난 뒤 시작 때만 검사한다. 시작 종료 코드는 설정 오류와 같은 3이다([CLI·계정 파일 계약 2.1절](cli-v1.md#21-종료-코드)). | 시작 실패(설정 오류와 같은 종료 코드) | 검사하지 않는다. `log.output`은 재시작이 필요한 키다(1.8절). | 없음 |

후보에 설정 오류가 있으면 어느 키의 오류든 후보 전체를 `reload_rejected`로 거절한다. 오류가 없고 재로드 대상이 아닌 값이 실행 중 값과 다르면 `reload_restart_required`다(1.8절).

### 2.2 경고

경고는 시작·재로드를 막지 않는다. 운영 로그의 경고로 기록한다([PRD FR-08](../requirements/PRD.md#fr-08-운영-정보)). 로그 사건 이름은 아래 경고 코드를 그대로 쓴다. 필드는 [운영 정보 계약 1.5절](ops-info-v2.md#15-사건-목록)이 정한다.

| 경고 코드 | 조건 | 관련 스펙 시나리오 |
| --- | --- | --- |
| `allow_all_source` | `allow`에 한 체계 전체를 덮는 항목(1.3절)이 있다. 시작·재로드 때. WS·WSS 역할 목록이면 `role`도 기록한다. | OPS-038, OPS-069 |
| `plaintext_ws_enabled` | `[relay.ws.*]` 역할이 하나라도 켜져 있다. 시작 때 `listener = ws`로 기록한다. | OPS-016, WS-024 |
| `trust_all_proxies` | `trusted_proxies`에 한 체계 전체를 덮는 항목이 있다. 시작·재로드 때 `listener`, `item`, `phase`를 기록한다. | OPS-067 |
| `allow_all_target` | `mode1.allow_targets`에 한 체계 전체를 덮는 IP 항목이 있다. 시작·재로드 때(`phase` = `startup` 또는 `reload`). | RLY-007, OPS-058 |
| `status_listen_not_loopback` | `status.listen`이 루프백이 아니다. 시작 때. | OPS-032 |
| `ticket_tcp_bypass` | ticket을 켠 역할의 TCP 진입점이 켜져 있다(뷰어 ↔ `relay.tcp_viewer.enabled`, 서버 ↔ `relay.tcp_server.enabled`). 시작·재로드 때 `role`, `listener`, `phase`를 기록한다. | OPS-071 |
| `ticket_plaintext_ws` | ticket을 켠 역할이 `[relay.ws]` 리스너에서 켜져 있다. 그 구간은 믿을 수 있는 망 안에 있어야 한다. 시작·재로드 때 `role`, `listener = ws`, `phase`를 기록한다. | OPS-071 |
| `ip_db_unavailable` | `ip_info.country_db` 또는 `ip_info.asn_db`가 가리키는 IP 정보 DB 파일을 쓸 수 없다(1.12절). 시작 때와 실행 중 파일 내용이 바뀌었을 때. `config_key`, `reason`, `phase`를 기록한다. 그 정보 없이, 또는 이전 DB로 계속 운영한다. | OPS-096, OPS-097 |

### 2.3 재로드 결과

관리 API 편집도 1.8절의 같은 재로드 결과 코드를 쓴다. HTTP 요청의 거절·쓰기 실패 코드는 [관리 API 계약](management-api-v1.md)이 따로 정한다.

| 결과 코드 | 의미 | 관련 스펙 시나리오 |
| --- | --- | --- |
| `reload_applied` | 후보가 유효하고 재로드 대상 값을 적용했다. | OPS-024, OPS-025, OPS-041 |
| `reload_rejected` | 후보가 유효하지 않다. 원인 코드(2.1절)를 함께 알린다. 기존 설정·연결 유지. | OPS-026, OPS-027 |
| `reload_restart_required` | 재로드 대상이 아닌 값이 실행 중 값과 다르다. 후보 전체 미적용. | OPS-003, OPS-035 |
| `reload_watch_failed` | 변경 감지에 실패했다. 이전 유효 설정으로 계속 운영한다. 시작 때 감시를 준비할 수 없으면 시작 실패다. | OPS-028 |

## 3. 호환성 규칙

- VNC Relay는 알 수 없는 테이블·키를 `config_unknown_key` 오류로 거절해야 한다. 허용 형식 밖의 값(예: 허용하지 않는 Origin 스킴)은 해당 값의 오류 코드(`config_origin_invalid` 등)로 거절해야 한다. 무시하거나 경고만 하지 않는다.
- 호환 변경(minor 올림): 기본값이 있고 생략해도 기존 동작이 같은 새 선택 키 추가, 유효 범위 넓힘, 오류 메시지 문구 변경. 새 키를 쓴 파일은 그 키를 모르는 이전 VNC Relay가 `config_unknown_key`로 거절한다. 그래서 새 키를 쓰려면 VNC Relay를 먼저 올리고, 실행파일을 되돌리기 전에는 그 버전이 더한 표를 지운다. 버전마다 지울 표는 아래 버전 표에 있다.
- 호환성을 깨는 변경(새 major 버전): 키 이름·자료형·단위 변경이나 삭제, 필수 키 추가, 기본값 변경, 유효 범위 좁힘, 재로드 구분 변경, 항목 문법 변경, 보안 검사 완화. major를 올리고 마이그레이션(이전 파일을 새 형식으로 바꾸는 방법)과 롤백(새 형식 파일을 이전 VNC Relay로 되돌리는 방법) 계획을 함께 작성한다. 2.0.0의 계획은 3.1절, 3.0.0은 3.2절, 4.0.0은 3.3절에 있다.
- 모든 값의 의미는 키 표에 있다. 키 순서와 주석은 의미가 없다.

| 버전 | 바뀐 점 | 이전 VNC Relay로 되돌릴 때 | 같은 기능으로 바뀐 다른 계약·결정 |
| --- | --- | --- | --- |
| 1.1.0 | `log_file_unavailable` 추가 | 해당 없음 | 없음 |
| 1.2.0 | 관리 TLS·첫 요청 머리 읽기에 U 적용, 감시 대상 명확화 | 해당 없음 | 없음 |
| 2.0.0(major) | `limits.initial_message_bytes`(I)와 관계 I ≤ B 삭제. B와 M 사이에는 대소 제약이 없다 | 3.1절 | 없음 |
| 3.0.0(major) | 재로드 대상 8개에서 27개로 확대, `management.config_edit`와 관리 API 파일 쓰기 추가 | 3.2절 | 관리 API의 설정 보기·편집(1.1.0 범위), [ADR-0006](../decisions/ADR-0006-config-edit-through-file.md) |
| 4.0.0(major) | WS·WSS 리스너 표와 역할 표 분리, 서버 역할·신뢰 프록시·최근 로그 보관과 재로드·편집 구분 추가 | 3.3절 | 운영 정보 2.0.0([3절](ops-info-v2.md#로그-소비자-마이그레이션)), [ADR-0008](../decisions/ADR-0008-shared-ws-listener-path-roles.md) |
| 4.1.0 | 기본으로 꺼진 역할별 접속 ticket 표 `[relay.ticket.*]`와 공개 키 파일 형식(1.11절), 재로드·편집 구분 | 4.0.0 VNC Relay 전에 `[relay.ticket.*]`를 지운다 | WebSocket 중계 2.1.0, 운영 정보 2.1.0, CLI 1.7.0, 관리 API 1.1.0, [ADR-0009](../decisions/ADR-0009-optional-relay-access-ticket.md) |
| 4.2.0 | 기본으로 꺼진 `[metrics] enabled` | 4.1.0 이하 VNC Relay 전에 `[metrics]`를 지운다 | 관리 API 1.2.0, 메트릭 1.0.0. 운영 정보는 2.1.0 유지. [ADR-0011](../decisions/ADR-0011-pull-metrics-on-status-listener.md) |
| 4.3.0 | 국가·ASN 조회용 IP 정보 DB 파일 경로를 담는 `[ip_info]`와 그 파일 형식(1.12절) | 4.2.0 이하 VNC Relay 전에 `[ip_info]`를 지운다. DB 파일은 남겨도 된다 | 관리 API 1.4.0, 운영 정보 2.2.0, [ADR-0012](../decisions/ADR-0012-local-ip-info-databases.md) |
| 4.4.0 | 출발지 IP 차단 목록 `[relay.deny]`와 키 `sources`, 신뢰 프록시 항목과의 겹침 검사(1.6절), 재로드·편집 대상 추가(1.8절) | 4.3.0 이하 VNC Relay 전에 `[relay.deny]`를 지운다. 지우면 그 차단도 없어진다 | WebSocket 중계 2.2.0, 운영 정보 2.3.0, 메트릭 1.2.0, 관리 API 1.5.0, [ADR-0013](../decisions/ADR-0013-relay-source-deny-list.md) |

### 3.1 v1 파일을 v2로 옮기기

| 항목 | 내용 |
| --- | --- |
| 바뀐 점 | `limits.initial_message_bytes`(I) 키와 관계 I ≤ B를 지웠다. 다른 키·기본값·유효 범위·문법·재로드 구분은 1.2.0과 같다. |
| v2 VNC Relay가 v1 파일을 읽을 때 | `initial_message_bytes`가 없는 파일은 그대로 읽는다. 있으면 `config_unknown_key`로 시작하지 않는다. 실행 중 재로드 후보이면 `reload_rejected`로 거절한다. |
| 마이그레이션 | 1. `[limits]`에서 `initial_message_bytes` 줄을 지운다. 2. VNC Relay를 새 버전으로 재시작한다. 고친 파일은 v1 VNC Relay도 읽으므로 이 순서에서는 시작 실패가 없다. 지운 값이 4096이 아니었다면, 실행 중인 v1 VNC Relay는 그 변경을 `reload_restart_required`로 거절한다. 다음 재시작에서 해소된다. |
| 롤백 | v2 파일은 v1 VNC Relay(1.2.0)도 그대로 읽는다. v1에서 I는 선택 키이므로 생략하면 기본값 4096을 쓴다. VNC Relay만 이전 버전으로 되돌린다. |
| 지원 기간 | 두지 않는다. v2 VNC Relay는 v1 전용 키를 받지 않으며 이 계약이 v1을 대체한다. |

### 3.2 v2 파일을 v3로 옮기기

| 항목 | 내용 |
| --- | --- |
| 바뀐 점 | 재로드 대상 19개를 더해 총 27개로 넓혔다. `management.config_edit` 선택 키를 더했다(기본 `false`, 재시작 필요). 다른 기존 키의 뜻·기본값·유효 범위·문법은 같다. |
| v3 VNC Relay가 v2 파일을 읽을 때 | 모든 v2 파일을 고치지 않고 같은 뜻으로 읽는다. 파일에 버전 키를 더하지 않는다. |
| 마이그레이션 | 파일 수정 없이 v3 VNC Relay로 재시작한다. 다만 19개 키를 다음 재시작용으로 미리 고쳐 두면 이제 자동 적용된다. 이를 원하지 않는 운영자는 사본에서 고친 뒤 재시작할 때 파일을 바꿔 넣는다. |
| 롤백 | `management.config_edit`를 쓰지 않은 v3 파일은 v2 VNC Relay(릴리스 v2026.11.0)가 그대로 읽는다. 이 키를 썼으면 해당 줄을 지운 뒤 v2 VNC Relay로 되돌린다. 줄을 남기면 v2 VNC Relay는 `config_unknown_key`로 시작하지 않는다. |
| 지원 기간 | 두지 않는다. v3 VNC Relay가 모든 v2 파일을 같은 뜻으로 읽기 때문이다. |

### 3.3 v3 파일을 v4로 옮기기

| 항목 | 내용 |
| --- | --- |
| 바뀐 점 | WS·WSS의 리스너·역할 표를 나눴다. 서버 역할과 `trusted_proxies`, `[recent_logs]`를 더했다. 재로드 대상은 33개, 편집 대상은 29개다. |
| v4 VNC Relay가 v3 파일을 읽을 때 | `[relay.ws_viewer]`·`[relay.wss_viewer]`가 있으면 `config_unknown_key`로 시작하지 않는다. 재로드 후보이면 `reload_rejected`다. 이 표들이 없는 파일은 다른 v4 규칙을 만족하면 읽는다. |
| 마이그레이션 | VNC Relay를 시작하기 전에 아래 대응표대로 파일을 옮겨야 한다. 실행 중인 v3 VNC Relay가 읽는 파일은 그대로 두고 사본을 준비한 뒤, VNC Relay를 멈추고 v4 파일·VNC Relay로 함께 바꾼다. 뷰어 동작은 같다. 뷰어 경로는 새 VNC Relay가 구현한 WebSocket 계약을 따른다. `websocket-relay` 2.0.0부터는 `/relay/viewer`다([WebSocket 계약 3.1절](websocket-relay-v2.md#31-1x-클라이언트를-200으로-옮기기)). 로그 `listener` 표기는 ops-info 2.0.0에 맞춰 바뀐다. |
| 롤백 | 서버 역할 표, `trusted_proxies`, `[recent_logs]`를 쓰지 않는 v4 파일은 아래 대응표를 거꾸로 적용하면 v3 VNC Relay(릴리스 v2026.11.1)가 읽는다. 새 기능을 쓰고 있으면 그 사용을 멈추고 해당 표·키를 제거한 사본을 준비해야 한다. v4 VNC Relay를 멈춘 뒤 v3 파일·VNC Relay로 함께 되돌린다. v3는 새 표·키를 남기면 `config_unknown_key`로 시작하지 않는다. |
| 지원 기간 | 두지 않는다. v4 VNC Relay는 v3 전용 표를 읽지 않는다. |

| v3 | v4 |
| --- | --- |
| `[relay.ws_viewer] enabled` | `[relay.ws.viewer] enabled` |
| `[relay.ws_viewer] listen` | `[relay.ws] listen` |
| `[relay.ws_viewer] allow`, `allowed_origins` | `[relay.ws.viewer] allow`, `allowed_origins` |
| `[relay.wss_viewer] enabled` | `[relay.wss.viewer] enabled` |
| `[relay.wss_viewer] listen`, `cert_file`, `key_file` | `[relay.wss] listen`, `cert_file`, `key_file` |
| `[relay.wss_viewer] allow`, `allowed_origins` | `[relay.wss.viewer] allow`, `allowed_origins` |



## 4. 버전과 지원 단계

| 상태 | 조건 | 지원 종료·대체 |
| --- | --- | --- |
| Draft | 채택 전 상태. | 해당 없음 |
| Active | 현재 4.4.0. 계약 시험과 결과 확인 방법은 5절을 따른다. | v1은 3.1절, v2는 3.2절, v3는 3.3절의 지원 기간 규칙대로 대체한다. 4.3.0 이하 4.x는 호환 추가인 4.4.0으로 대체한다. |
| Deprecated | 대체 계약이 Active이다. | 지원 종료 날짜는 대체 계약에서 정한다. |
| Retired | 지원 종료. | 새 구현의 근거로 쓰지 않는다. |

## 5. 예제와 계약 테스트

예제의 포트는 테스트용 임의값이며 기본값이 아니다. IP는 문서용 대역이다. 비밀은 없다. 개인키 내용은 파일 경로로만 가리킨다. 기본 포트를 쓰는 형태는 `listen = "203.0.113.10"`(`tcp_viewer`는 5901, `tcp_server`는 5500)이다.

배포 설정 예시는 [`examples/relay.toml`](../../examples/relay.toml)에 둔다. 루프백 TCP Mode II와 루프백 관리 HTTP로 시작하며 평문 WS는 끈다. 공개 배치의 주소·IP 정책·TLS 파일은 운영자가 준비한다. 이 예시 구성은 제안이다. 예시는 1.2절의 모든 키를 한 번씩 담는다. 예시가 정한 값은 활성 줄로 쓰고 나머지는 `# 키 = 값` 주석 줄로 쓴다. 주석 값은 기본값이다. 기본값이 없는 키는 루프백 주소나 문서용 이름의 예시 값을 쓴다. 설명 주석은 `# 키 = 값` 모양을 쓰지 않는다. 이 표기 방식은 제안이다. 실제 로더·비밀 검사와 키 목록 대조는 아래 배포 시험으로 확인한다.

최소 예제(TCP 뷰어·TCP 서버·Mode II, 평문 루프백 관리 리스너):

```toml
[admin]
accounts_file = "admin-accounts.toml"

[relay.tcp_viewer]
enabled = true
listen = "0.0.0.0:15901"
allow = ["198.51.100.0/24"]

[relay.tcp_server]
enabled = true
listen = "0.0.0.0:15902"
allow = ["203.0.113.10-203.0.113.20", "2001:db8::/32"]

[mode2]
enabled = true

[management]
listen = "127.0.0.1:18080"

[status]
listen = "127.0.0.1:18081"
```

WSS 공유 리스너의 두 역할·신뢰 프록시·Mode I·관리 HTTPS를 더한 예제(생략한 키는 기본값):

```toml
[admin]
accounts_file = "admin-accounts.toml"

[relay.wss]
listen = "0.0.0.0:15903"
trusted_proxies = ["192.0.2.10"]
cert_file = "certs/relay.pem"
key_file = "certs/relay.key"

[relay.wss.viewer]
enabled = true
allow = ["198.51.100.0/24"]
allowed_origins = ["https://viewer.example", "https://viewer.example:8443"]

[relay.wss.server]
enabled = true
allow = ["203.0.113.10-203.0.113.20"]
allowed_origins = []

[mode1]
enabled = true
allow_targets = ["192.0.2.0/24:5900-5905", "[2001:db8::/32]:5900", "pc1.example:5900"]

[mode2]
enabled = true

[management]
listen = "0.0.0.0:18443"
cert_file = "certs/admin.pem"
key_file = "certs/admin.key"
config_edit = false # true로 바꾸고 재시작하면 관리 API·대시보드 편집을 켠다.

[status]
listen = "127.0.0.1:18081"

[metrics]
enabled = true # 상태 리스너의 /metrics를 켠다. 바꾸면 재시작해야 한다.

[ip_info]
country_db = "ipdb/dbip-country-lite.mmdb" # 운영자가 내려받아 둔 파일. 바꾸면 재시작해야 한다.
asn_db = "ipdb/dbip-asn-lite.mmdb"

[recent_logs]
max_entries = 1000

[log]
output = "stdout"
```

두 번째 예제의 `192.0.2.0/24:5900-5905`와 `[2001:db8::/32]:5900`는 최종 연결 IP 항목이다. `pc1.example:5900`은 이름 항목이다. `pc1.example`이 이 두 IP 항목 밖의 주소로 해석되면 연결하지 않는다.

두 번째 예제에서 뷰어 접속 ticket을 켜려면 다음 표를 더한다. 값은 문서용이다. 공개 키 파일은 1.11절 형식으로 별도 준비한다. 이 표는 WSS 뷰어 역할에 적용하며, TCP 진입점에는 적용하지 않는다.

```toml
[relay.ticket.viewer]
enabled = true
issuer = "admin.example/prod"
relay_host = "relay.example"
public_keys_file = "keys/viewer-ticket.jwks"
max_lifetime_secs = 60
```

같은 예제에서 차단 목록을 쓰려면 다음 표를 더한다. 값은 문서용이다. 이 목록은 중계 진입점 6개에 함께 적용하며, 허용 목록에 있는 주소도 막는다. `trusted_proxies`의 `192.0.2.10`과 겹치는 항목은 `config_deny_overlaps_proxy`다.

```toml
[relay.deny]
sources = ["198.51.100.7", "203.0.113.64/26", "2001:db8:bad::/48"]
```

설정 로더의 시험은 `crates/adapters/tests/config_contract.rs`와 domain 단위 시험에 있다. 현재 자동 시험 결과는 `cargo xtask scenarios`가 만드는 `scenario-report.md`와 CI에서 확인한다. 실행 방법과 판정 기준은 [테스트 규칙](../conventions/testing.md)을 따른다.

지원 조합별 근거는 다음과 같다. 자동 시험은 모두 현재 작업 트리의 실행파일과 로더를 쓴다.

| 지원 조합 | 주체·테스트 위치 | 확인할 계약 규칙 | 검증 근거 |
| --- | --- | --- | --- |
| 운영자가 쓴 4.4.0 파일 ↔ 같은 릴리스의 `serve`·`service run`, Windows 11 x64·Ubuntu 24.04 LTS x64 | Consumer: `crates/adapters/tests/config_contract.rs`, domain 단위 시험, `tests/serve.rs`, `tests/reload.rs` | 1·2절 | 각 OS의 시나리오 보고서와 CI |
| 관리 API 편집(Producer) ↔ 같은 실행파일의 재로드(Consumer) | 아래 "확대 재로드·설정 편집"·"v4 재로드·편집" 계약 시험 | 1.8·1.10절 | 시나리오 보고서와 CI |
| 배포 예시 [`examples/relay.toml`](../../examples/relay.toml) ↔ 같은 릴리스 실행파일 | `tests/distribution.rs`, `tests/windows_console.rs` | 1.2절, 5절 예시 규칙 | 시나리오 보고서와 CI. release 묶음은 [수동 운영 안내 4절](../how-to/operate-relay.md#4-검증) |
| v3 파일 → 4.x VNC Relay 이관과 v4 → v3 롤백(3.3절) | 아래 "v3 마이그레이션·롤백" 계약 시험(현재 실행파일이 v3 표를 거절하는지와 대응표로 옮긴 파일의 동작) | 3.3절 | 자동 결과는 시나리오 보고서. Windows의 실제 이관은 [수동 운영 안내 4절](../how-to/operate-relay.md#4-검증)에 있다. 관리 재로그인, 실제 v3 실행파일로의 롤백, Ubuntu 이관은 미실행이다. 따라서 롤백 조합은 3.3절 규칙으로만 뒷받침된다 |
| 4.1.0~4.4.0 표를 쓴 파일 ↔ 그 표를 모르는 이전 4.x VNC Relay | 이전 릴리스 실행파일을 쓰는 시험은 저장소에 없다 | 3절 버전 표 | 미실행. 시험은 현재 실행파일만 쓰기 때문이다. 되돌릴 때는 버전 표대로 표를 지워야 하며, 남기면 이전 VNC Relay가 `config_unknown_key`로 시작하지 않는다 |
| Windows 트레이 앱이 읽는 네 키 | [Windows 트레이 앱 스펙](../specs/windows-tray.md)의 수용 테스트 | 사용하는 쪽 행 | 시나리오 보고서. 수동 결과는 [개발 환경·검증 how-to 4절](../how-to/set-up-and-verify.md#4-검증) |

| 주체·테스트 위치 | 확인할 계약 규칙 |
| --- | --- |
| Consumer·계약 테스트 파일 `reports_every_problem_in_one_pass`, `rejects_syntax_errors_and_duplicate_keys_with_one_diagnostic`, `rejects_missing_unreadable_and_non_utf8_files`, `rejects_non_table_values_in_place_of_tables` | 구문 오류, 알 수 없는 키, 자료형 오류, 필수 키 누락(1.1·1.7절)을 모두 모아 진단으로 돌려준다. [OPS-001](../specs/operations.md#7-수용-테스트)의 설정 검증 부분 |
| Consumer·`tests/serve.rs` `rejects_invalid_config_with_exit_code_3_and_every_cause`, `rejects_toml_syntax_error_and_missing_config_file_with_exit_code_3` | 위 진단이 시작 실패(종료 코드 3)와 비밀 없는 원인 표시(`error[<code>] key=<key>: <message>`)로 이어진다. stdout에는 진단마다 운영 로그 `startup_failed` 줄이 있고 설정 값은 없다. [OPS-001](../specs/operations.md#7-수용-테스트) |
| Consumer·계약 테스트 파일 `accepts_minimal_example_and_fills_every_default`, `checks_every_numeric_key_at_its_bounds`, `checks_relations_between_values` | 승인 수치의 기본값, 최소·최대와 그 바깥(1.2절). Lw ≤ L, Si ≤ Sa(1.6절). 지운 키 `initial_message_bytes`는 `config_unknown_key`(3.1절). 수치가 각 기능에 주는 효과는 [OPS-004~006](../specs/operations.md#7-수용-테스트)·[OPS-023](../specs/operations.md#7-수용-테스트)의 기능 시험에서 확인한다. |
| Consumer·`tests/serve.rs` `initial_tls_and_upgrade_deadlines_have_distinct_causes_and_release_capacity` | H=1초·U=2초 설정을 실제 실행파일에 적용한다. TCP 뷰어·TCP 서버·WS·WSS 초기 교환은 H를, WS 업그레이드와 WSS TLS·업그레이드는 U를 적용한다. 원인·단계·통신 응답을 구분하고 L=2의 두 자리가 다시 수락되는지 확인한다. [OPS-006](../specs/operations.md#7-수용-테스트)(비부분) |
| Consumer·계약 테스트 파일 `applies_default_ports_only_to_tcp_entry_points`, `rejects_listen_conflicts_after_default_ports` | 기본 포트: 주소만 쓴 `tcp_viewer`는 5901, `tcp_server`는 5500, IPv6는 대괄호 필수. `relay.ws`·`relay.wss`·관리·상태 `listen`의 포트 생략은 `config_listen_invalid`. 충돌 검사는 기본 포트를 붙인 뒤 적용(1.2·1.6절). [OPS-001](../specs/operations.md#7-수용-테스트) |
| Consumer·`crates/domain/src/allow_list.rs` 단위 테스트, 계약 테스트 파일 `accepts_single_cidr_and_range_items_of_both_families`, `rejects_bad_ip_items_with_their_own_codes`, `requires_allow_list_only_for_enabled_entry_points`, `accepts_an_empty_allow_list`, `accepts_items_covering_a_whole_family_with_warnings` | IP 항목: 단일·CIDR·범위 해석, 역순 범위·체계 혼합·표기 오류의 코드, 목록 누락은 오류, 빈 목록은 받음, 전체 허용 항목의 경고 대상 계산(1.3·2절). [OPS-038](../specs/operations.md#7-수용-테스트), [OPS-040](../specs/operations.md#7-수용-테스트)의 설정 검증 부분 |
| Consumer·`tests/serve.rs` `every_relay_entry_point_accepts_only_its_own_source_ip`, `applies_item_boundaries_and_an_empty_list_at_accept`, `tests/reload.rs` `allow_list_modes_hold_at_start_and_at_reload` | 경계 주소의 허용·거절, 빈 목록의 모든 출발지 거절, 진입점별 목록, 전체 허용 경고 기록(1.3·2절). 첫 시험은 TCP 뷰어·TCP 서버·WS 뷰어·WSS 뷰어의 서로 다른 출발지 IP 4개로 16쌍을 검사한다. [OPS-037](../specs/operations.md#7-수용-테스트)(비부분), [OPS-038](../specs/operations.md#7-수용-테스트), [OPS-040](../specs/operations.md#7-수용-테스트) |
| Consumer·`crates/domain/src/origin.rs` 단위 테스트, 계약 테스트 파일 `checks_origin_values_and_entry_point_specific_keys` | Origin 문법과 정규화·정확 일치(1.4절). 진입점별로 쓸 수 있는 키 |
| Consumer·`crates/adapters/tests/websocket.rs` `origin_must_equal_the_allowed_value`, `origin_must_equal_the_allowed_value_on_wss`, `allowed_source_with_disallowed_origin_is_refused_with_403`, `allowed_source_with_disallowed_origin_is_refused_with_403_on_wss` | 업그레이드 요청의 Origin 비교. [WS-027](../specs/websocket.md#7-수용-테스트), [WS-015](../specs/websocket.md#7-수용-테스트) |
| Consumer·`crates/domain/src/target_policy.rs` 단위 테스트, 계약 테스트 파일 `checks_mode1_targets`, `accepts_tls_example_and_resolves_relative_paths` | Mode I 대상 항목 문법과 세부 원인(1.5절), `mode1.enabled = true`일 때 필수 |
| Consumer·`tests/relay_target_scenarios.rs` `forbidden_ip_and_forbidden_port_never_create_target_connections`·`allowed_hostname_cannot_connect_to_a_forbidden_resolved_ip`, `tests/relay_entry_scenarios.rs` `disabled_modes_reject_before_waiting_registration_or_target_connect` | 최종 IP 판정(1.5절). 꺼진 모드 거절. [RLY-007](../specs/relay.md#7-수용-테스트), [RLY-008](../specs/relay.md#7-수용-테스트), [RLY-022](../specs/relay.md#7-수용-테스트) |
| Consumer·계약 테스트 파일 `allows_plaintext_management_only_on_loopback`, `warns_for_plaintext_ws_and_non_loopback_status` | 평문 관리 리스너는 루프백만, 관리 TLS 파일 쌍, 평문 WS·비루프백 상태 리스너의 경고 대상 계산(1.6·2.2절) |
| Consumer·`tests/serve.rs` `refuses_plaintext_management_on_a_public_address_with_exit_code_3` | 비루프백 평문 관리 설정은 시작 실패다. 종료 코드 3, `error[config_plaintext_management_not_loopback] key=management.listen` 한 줄, stdout에 `startup_failed`(`config_key`는 `management.listen`), 포트를 잡지 않음(1.6·2.1절). 루프백 평문 시작 뒤 로그인 없는 401은 `answers_api_queries_with_401_without_login_on_loopback_plaintext`가 확인한다([관리 API 계약 5절](management-api-v1.md#5-예제와-계약-테스트)). 두 조건은 `refuses_public_plaintext_and_answers_login_less_queries_with_401_on_loopback`(OPS-034, 비부분)이 함께 실행한다. [OPS-014](../specs/operations.md#7-수용-테스트)(`public_management_never_starts_on_plaintext_or_without_tls_or_an_account`, 비부분: 세 시작 거절과 공개 HTTPS의 평문 무응답·로그인 없는 401을 확인한다), [OPS-034](../specs/operations.md#7-수용-테스트) |
| Consumer·`tests/serve.rs` `plaintext_ws_listener_is_off_by_default_and_warns_at_start_when_enabled` | 평문 WS는 명시적으로 켠 경우만 열림, 경고 기록. 켜지 않으면 다른 진입점(WSS·관리 HTTPS·TCP)이 평문 업그레이드를 받지 않는다. [OPS-016](../specs/operations.md#7-수용-테스트), [WS-024](../specs/websocket.md#7-수용-테스트) |
| Consumer·계약 테스트 파일 `rejects_empty_paths_and_reads_log_output`, `load_resolves_relative_paths_against_the_config_directory` | 빈 경로 거절, 상대 경로는 설정 파일 디렉터리 기준, `log.output`의 `"stdout"`과 경로 구분(1.1·1.2절) |
| Consumer·`tests/serve.rs` `fails_with_exit_code_3_when_the_log_file_cannot_be_opened`, `writes_the_log_to_the_configured_file_from_start_to_stop` | `log.output` 파일을 열 수 없으면 `log_file_unavailable`(`key=log.output`)로 시작 실패, 종료 코드 3. 열 수 있으면 기존 내용 뒤에 이어 쓴다(1.2·2.1절) |
| Consumer·재로드 통합 테스트 `tests/reload.rs` 10건과 단위 시험(`file_watch.rs`, `reload/service.rs`, `src/serve.rs`) | 재로드 대상과 재시작 필요 구분, 비재로드 차이가 남은 후보 거절, 후보 실패 시 기존 유지, 주기 확인(1.8·2.3절), 시작 때 감시 등록 실패(`watch_unavailable`). [OPS-003](../specs/operations.md#7-수용-테스트), [OPS-024~028](../specs/operations.md#7-수용-테스트), [OPS-035](../specs/operations.md#7-수용-테스트), [OPS-038](../specs/operations.md#7-수용-테스트), [OPS-040](../specs/operations.md#7-수용-테스트), [OPS-041](../specs/operations.md#7-수용-테스트), [WS-022](../specs/websocket.md#7-수용-테스트). |
| Consumer·`crates/adapters/src/net.rs` `sets_keepalive_from_the_settings_and_turns_nagle_off`; `tests/relay_dead_peer_linux.rs` `removes_unresponsive_waiting_server_and_reuses_id_and_l`·`removes_unresponsive_active_peers_without_harming_other_sessions`; `tests/relay_log_scenarios.rs` `idle_active_sessions_survive_longer_than_k_and_transfer_data`; `crates/adapters/tests/websocket_scenarios.rs` `ws_and_wss_kw_keeps_idle_peers_and_drops_unresponsive_peers`; `tests/unix_shutdown.rs`·`tests/windows_console.rs`의 종료 유예 시험; `crates/adapters/tests/management.rs` `limited_logins_refuse_alike_and_the_right_password_works_after_the_locks`·`idle_polling_and_absolute_activity_expiry_leave_existing_relays_alive`; `tests/management_query.rs` `recent_closed_fifo_overflow_and_restart_clears_list`; `tests/dashboard_live/main.rs` `dashboard_022_real_configured_and_default_polling_on_both_screens` | K·Kw·G·F·Si·Sa·P·R 값이 각 기능에 반영. [RLY-025~027](../specs/relay.md#7-수용-테스트), [WS-026](../specs/websocket.md#7-수용-테스트), [OPS-008](../specs/operations.md#7-수용-테스트)·[OPS-009](../specs/operations.md#7-수용-테스트)·[OPS-042](../specs/operations.md#7-수용-테스트), [MGT-022](../specs/management.md#7-수용-테스트), [MGT-024](../specs/management.md#7-수용-테스트), [MGT-025](../specs/management.md#7-수용-테스트), [DASH-022](../specs/dashboard.md#7-수용-테스트) |
| Producer·`tests/distribution.rs` `repository_example_loads_without_secrets`, `repository_example_lists_every_key_once_with_its_default`, `example_cli_account_relay_reload_and_graceful_stop`(Linux), `tests/windows_console.rs`의 같은 실행파일 시험(Windows) | [`examples/relay.toml`](../../examples/relay.toml)을 실제 로더로 읽는다. 상대 경로·안전한 진입점·비밀과 기본 비밀번호 없음도 확인한다. 1.2절의 모든 키가 활성 줄이나 `# 키 = 값` 주석 줄로 한 번씩 있는지 `config_items` 목록과 대조한다. 주석을 모두 풀어도 로더가 읽는지, 기본값이 있는 키의 주석 값이 기본값과 같은지도 확인한다. 예시 복사본으로 CLI 계정 준비·시작·중계·IP 재로드·종료를 확인한다. [OPS-031](../specs/operations.md#7-수용-테스트)의 자동 시험 범위. 전체 판정에는 두 OS의 [수동 안내](../how-to/operate-relay.md) 실행 기록도 필요하다. |
| Producer·Consumer / 확대 재로드·설정 편집 계약 시험 | 44개 재로드 대상·38개 편집 대상과 꺼진 진입점·모드 제외(1.8절), `config_edit` 기본값·재시작 구분(1.2절), 주석·서식·줄바꿈 보존·없는 키 추가·원자적 교체·SHA-256 revision(1.10절), v2 마이그레이션·롤백(3.2절). [OPS-047~064](../specs/operations.md#7-수용-테스트) |

| 주체·테스트 위치 | 확인할 계약 규칙 |
| --- | --- |
| Producer·Consumer / v4 설정 로더·시작 계약 시험 | TCP·리스너·역할 표, 역할 하나 이상일 때 리스너 열기, 켠 역할의 `allow`, WSS 파일 필수, 꺼진 역할 형식·범위 검사, WS·WSS 포트 필수와 중복 검사(1.2·1.6·1.7절). [OPS-065](../specs/operations.md#7-수용-테스트) |
| Producer·Consumer / v3 마이그레이션·롤백 계약 시험 | v3 전용 표는 `config_unknown_key`. 3.3절 대응표로 옮긴 뷰어의 동작 유지. 뷰어 경로는 [WebSocket 계약 1.7절](websocket-relay-v2.md#17-경로와-역할)을 따른다. 새 기능 표·키를 제거하고 역변환한 파일은 v3로 롤백 가능. [OPS-066](../specs/operations.md#7-수용-테스트) |
| Producer·Consumer / v4 재로드·편집 계약 시험 | 44개 재로드·38개 편집 대상, TLS 경로 4개·공개 키 경로 2개 편집 불가, `trusted_proxies`와 역할 키의 적용 시점, 기존 연결 유지, 전체 범위 경고 `trust_all_proxies`. [OPS-067](../specs/operations.md#7-수용-테스트) |
| Consumer / 최근 로그 계약 시험 | 기본 1000, 0·10000 경계와 범위 밖 거절, 0이면 보관 안 함, 재시작 필요·목록 초기화, 기록 순서와 오래된 항목 제거, 출력 경로·쓰기 성공과 독립. [OPS-068](../specs/operations.md#7-수용-테스트) |
| Consumer / 설정 경고·사건 계약 시험 | ops-info 2.0.0의 `ws`·`wss` 리스너 값, 역할 확정 전 `role` 없음, `allow_all_source.role`, `plaintext_ws_enabled.listener = ws`. [OPS-069](../specs/operations.md#7-수용-테스트) |
| Consumer / WS·WSS 역할·프록시 계약 시험 | 서버 경로·Mode II, 경로별 역할·IP·Origin, 신뢰 프록시의 전달 주소, 잘못된 헤더와 모든 요소가 신뢰 프록시인 체인의 400, 비신뢰 헤더 무시, 프록시 TLS 종료 배치. [WS-028~036](../specs/websocket.md#7-수용-테스트) |

| 주체·테스트 위치 | 확인할 계약 규칙 |
| --- | --- |
| Producer·Consumer / 접속 ticket 설정 로더·시작 계약 시험 | ticket 표의 기본값·형식·필수 키·수명 경계, JWKS 형식·크기·`kid` 중복·개인키 금지, 역할 간 같은 공개 키 거절, 시작 종료 코드 3과 리스너 미바인드(1.2·1.6·1.7·1.11·2.1절). [OPS-070](../specs/operations.md#7-수용-테스트) |
| Consumer / 접속 ticket 설정 경고 계약 시험 | 같은 역할의 TCP 진입점·평문 WS를 함께 켰을 때 시작·재로드 경고와 계속 진행(2.2절). [OPS-071](../specs/operations.md#7-수용-테스트) |
| Producer·Consumer / 접속 ticket 재로드·편집 계약 시험 | ticket 키 10개 재로드, 경로 2개 편집 불가, 44개 재로드·38개 편집 대상, 공개 키 파일 내용 감시·교체, 실패 시 기존 설정·공개 키·연결 유지(1.8절). [OPS-072](../specs/operations.md#7-수용-테스트), [WS-046](../specs/websocket.md#7-수용-테스트) |
| Consumer / 접속 ticket 비노출 계약 시험 | 진단·운영 로그·상태 응답·관리 API 응답에 ticket 원문과 공개 키 파일 내용 없음(2.1절). [OPS-073](../specs/operations.md#7-수용-테스트) |
| Producer·Consumer / 메트릭 설정 계약 시험 | `metrics.enabled` 기본 `false`, 불리언이 아닌 값의 `config_type_mismatch`, 재시작 필요 구분과 편집 대상 아님(1.2·1.8절). [OPS-092](../specs/operations.md#7-수용-테스트) |
| Producer·Consumer / IP 정보 DB 설정 계약 시험 | `[ip_info]` 두 키는 선택이며 빈 경로·문자열이 아닌 값은 설정 오류, 상대 경로는 설정 파일 디렉터리 기준, 재시작 필요와 편집 대상 아님(1.1·1.2·1.8절). DB-IP·IPinfo·MaxMind 형식의 필드 판정과 제공자 판정, 네 원인 코드, 같은 경로 공유(1.12절), 경고 `ip_db_unavailable`(2.2절). [OPS-095~097](../specs/operations.md#7-수용-테스트) |
| Producer·Consumer / 차단 목록 설정 계약 시험 | `relay.deny.sources`의 기본 `[]`·항목 문법·진단 키 `relay.deny.sources[i]`(1.2·1.3절), 신뢰 프록시와 겹치면 `config_deny_overlaps_proxy`(시작 실패·재로드 후보 거절, 역할이 모두 꺼진 리스너는 제외, 1.6·2.1절), 44개 재로드·38개 편집 대상과 진입점이 꺼져도 편집 가능(1.8절). [OPS-100](../specs/operations.md#7-수용-테스트) |
| Consumer / 차단 목록 재로드 계약 시험 | 교체 뒤 새 수락·업그레이드·등록의 차단, 값이 달라졌을 때 열린 활성 세션·대기 연결 끊기, 목록이 그대로이거나 줄 때 유지(1.8절). [OPS-101](../specs/operations.md#7-수용-테스트) |


### 계약 테스트 실행 기록

현재 자동 시험 결과는 `cargo xtask scenarios`가 만드는 `scenario-report.md`와 CI에서 확인한다. 실행 방법과 판정 기준은 [테스트 규칙](../conventions/testing.md)을 따른다. 수동 설정 이관·롤백의 증거는 [운영 안내의 검증 기록](../how-to/operate-relay.md#4-검증)을 따른다.

| 날짜 | 대상 | 환경 | 방법 | 실제 결과 |
| --- | --- | --- | --- | --- |
| 2026-11-04 | 제품과 같은 `OpenOptions::append(true).create(true)`를 쓰는 관찰 프로그램 | Windows 11 | 파일을 연 상태에서 이름 바꾸기·삭제 후 기록 위치 관찰 | 쓰는 중에도 이름 바꾸기와 삭제가 됐다. 이름을 바꾼 뒤에는 옛 파일에 계속 썼다. |

## 6. 초안을 확정하기 전에 해결할 사항

- Windows 파일 권한 설정은 관찰이 필요하다. 소유자는 프로젝트 관리자다.
