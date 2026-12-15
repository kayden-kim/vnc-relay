# VNC Relay — PRD

Rust로 독립 구현하는 VNC Relay. UltraVNC Repeater와 호환된다. TCP 중계, WS·WSS ↔ TCP 프록시와 웹 대시보드를 제공한다.

| 항목 | 내용 |
| --- | --- |
| 문서 상태 | Active |
| 버전 | 0.20 |
| 제품명 | `vnc-relay` |
| 미채택 변경 | AC-59 |
| 기존 채택 근거 | [확정 기준](#확정-기준), [채택된 스펙](../specs/README.md), [상태 결정](#15-변경-이력) |
| 관련 스펙 | [스펙 목록](../specs/README.md) |
| 관련 아키텍처 문서 | [아키텍처 문서 목록](../architectures/README.md) |
| 관련 계약 | [계약 목록](../contracts/README.md) |
| 관련 ADR | [ADR 목록](../decisions/README.md) |

## 1. 문서의 결정 수준

이 문서는 채택된 제품 요구사항과 미확정 사항을 구분한다. 채택은 구현 완료나 호환성 검증 결과를 의미하지 않는다.

| 구분 | 내용 |
| --- | --- |
| 사용자 확정 | Rust 독립 구현(tokio·rustls), TCP·WS·WSS와 Mode I·II, Windows 11 x64·Ubuntu 24.04 LTS x64, 실행파일 하나의 CLI, TOML 설정, 내장 TLS, VNC Relay 내장 관리 로그인·조회·종료·동적 설정 편집, 진입점별 출발지 IP 허용 목록과 중계 진입점 공통의 출발지 IP 차단 목록(차단이 허용보다 우선하고, 목록이 바뀌면 그 주소의 열린 세션·대기 연결을 끊음), 공유 WS·WSS 리스너의 경로별 뷰어·서버 역할, 역할별 선택형 접속 ticket 확인, 중계 WS·WSS 리스너 앞의 프록시 TLS 종료와 신뢰 프록시 전달 주소, Origin 정확 일치, 최근 종료 목록과 최근 로그 화면, 정적 HTML·JS 대시보드와 한국어·영어 지원, 44개 키의 부분 재로드와 38개 키의 편집, 단일 인스턴스, 연결 상한·끊긴 연결 감지·정상 종료, 독립 구현과 MIT, 실제 UltraVNC 호환 검증, noVNC는 외부 검증 도구로만 사용, 한국어·영어 운영 도움말 사이트와 GitHub Pages 게시, Windows 11의 서비스 실행과 별도 실행파일의 트레이 앱, OpenTelemetry 호환 메트릭(상태 리스너의 `/metrics`, 기본 꺼짐)과 대시보드 메트릭 화면, 운영자가 둔 IP 정보 DB(DB-IP·IPinfo·MaxMind의 MMDB 파일)를 쓰는 접속 출처 통계와 대시보드 접속 출처 화면. 세부 범위와 근거는 아래 확정 기준 표를 따른다 |
| 구현 원칙 | 기존 UltraVNC·websockify 소스의 복사·번역·포팅 없이 통신 규칙을 독립 구현 |
| 미확정 | 파일 감지의 플랫폼별 세부와 주소 재사용 같은 OS 동작의 관찰 확인. 검증 범위와 남은 항목은 [12절](#12-미확정-결정과-주요-위험)을 따른다 |

[확정 기준](#확정-기준)과 채택된 스펙의 동작을 적용한다. 헤더에 미채택으로 표시한 AC-59, 본문에서 제안으로 표시한 동작, [미확정 사항](#12-미확정-결정과-주요-위험)은 이 문서 상태로 확정되지 않는다.

TCP·WS·WSS와 아래 기준은 확정한 요구사항이다. WS는 TLS 없는 WebSocket(`ws://`), WSS는 TLS로 보호하는 WebSocket(`wss://`)이다. 중계 리스너는 내장 TLS와 프록시 TLS 종료를 지원한다. 확정한 지원 목표는 구현·테스트 완료를 뜻하지 않는다.

### 확정 기준

| 항목 | 확정 내용 |
| --- | --- |
| 중계 모드 | Mode I·II 모두 구현·검증 |
| VNC Relay 플랫폼 | Windows 11 x64·Ubuntu 24.04 LTS x64, 양쪽에서 실행·종료·호환성 검증. Windows Server는 제외 |
| 실행 형태 | VNC Relay 실행파일 하나에 하위 명령을 둠. VNC Relay 실행과 관리자 계정 준비는 같은 실행파일의 서로 다른 하위 명령. Windows에서는 같은 실행파일의 `service` 하위 명령으로 Windows 서비스를 설치·해제하고 서비스로 실행한다. Windows 트레이 앱은 별도 GUI 실행파일 `vnc-relay-tray.exe`다. 하위 명령 이름·옵션·종료 코드는 [CLI 계약](../contracts/cli-v1.md)이 정함(Active). 인증서·개인키 파일 오류는 설정 오류와 같은 종료 코드를 쓰고 리스너 바인드 실패와 구분. 시작 키(RelayIdKey·SessionIdKey)는 OS 난수원으로 생성하며 실패 시 `runtime_unavailable`(종료 코드 1)로 멈춤 |
| 설정 형식 | 설정 파일은 TOML. 키 이름·구조는 [설정 계약 v4](../contracts/config-v4.md)의 `vnc-relay-config` 4.4.0을 따름. WS·WSS 리스너와 역할 표를 분리한 4.0.0은 호환성 파괴 변경이며 v3 파일은 [3.3절](../contracts/config-v4.md#33-v3-파일을-v4로-옮기기)에 따라 옮겨야 함. 4.1.0은 접속 ticket 표를, 4.2.0은 `[metrics]` 표를, 4.3.0은 `[ip_info]` 표를, 4.4.0은 `[relay.deny]` 표를 더하는 호환 변경이다 |
| 수치 기본값 | 한도·시간·세션·해시 매개변수의 기본값과 유효 범위, 진입점·모드의 기본 비활성, TCP 진입점의 기본 포트는 [설정 계약](../contracts/config-v4.md)을 따름 |
| TLS 종료 | WSS·관리 HTTPS의 내장 TLS는 유지. 중계 WS·WSS 리스너 앞에서는 역방향 프록시 TLS 종료도 지원. 관리 리스너는 이 지원에서 제외하며 내장 HTTPS 또는 루프백 평문 HTTP 규칙을 유지. 내장 TLS는 1.2 미만 협상을 거절. 암호 스위트는 aws-lc-rs의 rustls 기본 목록이며 변경 키가 없음. [ADR-0007](../decisions/ADR-0007-proxy-tls-termination.md) 참조 |
| 관리 접근 | 외부 HTTPS 접근 허용, VNC Relay 내장 관리자 로그인 필수. 관리 리스너는 HTTPS가 원칙이며, 평문 HTTP는 루프백 주소에 바인딩한 경우에만 허용. 루프백이 아닌 주소에 평문 HTTP를 설정하면 시작 실패. 루프백에서도 관리자 로그인은 생략하지 않음 |
| 관리 로그인 보호 | 로그인 실패를 계정별·출발지 IP별로 세며, 기준을 넘으면 일정 시간 로그인을 지연하거나 거절. 응답은 계정 존재 여부를 드러내지 않음. 제한 중에는 올바른 비밀번호도 거절. 기준과 제한 시간은 설정 계약에서 정함 |
| 관리 세션 수명 | 유휴 만료 시간과 절대 최대 수명을 가짐. 대시보드 자동 폴링은 유휴 만료를 연장하지 않음. 절대 최대 수명이 지나면 활동과 관계없이 무효화. 수치와 요청 구분 방식은 설정 계약과 관리 API 계약에서 정함 |
| 관리 세션 보관 | VNC Relay 메모리에 보관하고 불투명 식별자 쿠키를 사용. 프로세스를 재시작하면 이전 관리 세션은 모두 무효이며 다시 로그인해야 함 |
| 관리 세션 쿠키 | HttpOnly, SameSite=Strict. HTTPS에서는 Secure를 붙임. 평문 HTTP 루프백 관리 리스너에서는 Secure만 빼고 HttpOnly·SameSite=Strict를 유지. CSRF 방어는 별도로 유지 |
| 관리 기능 | VNC Relay 상태·대기 연결·활성 세션 조회, 최근 종료 목록·최근 로그 조회, 메트릭과 최근 1시간·최근 24시간 추이 조회, 접속 출처(클라이언트 주소·국가·ASN) 통계 조회, 확인 절차를 거친 활성 세션 종료, 설정 보기·동적 설정 편집 |
| 관리 API | JSON over HTTP, 경로 접두사 `/api/v1/`. 개별 경로·메서드·오류 본문·로그인 교환은 [관리 API 계약](../contracts/management-api-v1.md)이 정함(Active). 인증 실패 401 응답에는 `WWW-Authenticate: Session realm="vnc-relay"`를 붙임. 브라우저가 기본 인증 창을 띄우는지는 구현에서 확인 |
| 대시보드 구현 | 별도 빌드 단계 없는 정적 HTML·JS로 만들고 실행파일에 넣어 관리 리스너가 제공. Node 빌드 체인·JS 프레임워크 의존성을 추가하지 않음. 시각 기준(색·간격·토큰·배치)은 [디자인 기준](../design/DESIGN.md)과 그 HTML 시안을 따름 |
| 화면·브라우저 | 데스크톱 폭과 모바일 폭, 최신 Chrome·Edge·Firefox·Safari를 지원. 두 폭 모두에서 필수 정보와 상세 이동·종료·취소·로그아웃 행동을 쓸 수 있어야 함. 모바일 폭의 구체 배치(중단점·표 표시 방식)는 디자인 기준이 정함 |
| 대시보드 언어 | 화면 문구는 한국어·영어. 저장된 선택이 없으면 브라우저 선호 언어 목록에서 처음 만나는 한국어 또는 영어를 쓰고, 둘 다 없으면 영어. 언어 선택은 상단 막대와 로그인 화면에 두며, 직접 고른 언어는 브라우저 저장소에 남겨 자동 선택보다 우선. 시각·전송량 형식은 언어와 관계없이 같고 문구만 번역 |
| 최근 종료 목록 | 정리가 끝난 활성 세션만 메모리에 보관. 보관 최대 개수는 설정 계약에서 정하며, 초과하면 가장 오래된 항목부터 제거. 재시작하면 비어 있음. 장기 이력 검색이 아님 |
| 최근 로그 | 운영 로그 사건의 최근 N개를 메모리에 보관하고 SCR-006 로그(`/#/logs`)에서 조회. `recent_logs.max_entries`는 기본 1000, 범위 0~10000이며 0이면 보관하지 않음. 재시작이 필요하며 재시작 뒤 목록은 비어 있음. 수준·사건 이름 필터, 값 검색, 일시 정지 가능한 P 주기 자동 갱신, 세션 상세에서 해당 세션 로그 열기, 현재 필터 결과 전체의 JSON Lines 내려받기를 제공. 최근 종료 목록의 각 항목에서도 해당 세션 로그를 연다 |
| 전송량·시각 표현 | 방향별 전송량은 상대 전송 계층에 쓰기 성공한 바이트로 센다. 관리 API는 시각을 UTC ISO 8601로, 전송량을 바이트 정수로 제공. 대시보드는 브라우저 현지 시각(시간대 표시)과 KiB·MiB(이진 단위)로 표시 |
| 관리자 종료 응답·종료 중 집계 | 관리자 종료 요청은 정리가 끝난 뒤 완료 응답한다. 별도 "처리 중" 응답 상태는 두지 않음. 응답 시간은 최대 정리 제한 시간 E까지 길어질 수 있음. 종료 중인 세션은 정리가 끝날 때까지 활성 수에 포함 |
| 관리 권한 | 단일 관리자 역할. 로그인한 모든 관리자 계정이 같은 권한(조회·활성 세션 종료·동적 설정 변경)을 가짐. 활성 세션 종료와 동적 설정 변경에는 유효한 관리 세션이 필요함. 관리자 종료·설정 편집 사건 로그에 수행한 계정명을 기록하고, 편집 사건에는 바뀐 키도 기록하되 값은 기록하지 않음 |
| 상태 확인 | 생존·준비 상태는 관리 리스너와 분리한 상태 리스너에서 제공. 기본 바인딩은 루프백이며, 인증 없이 생존·준비 결과만 응답. 세션 목록·중계 ID·상대 주소·인증 비밀은 포함하지 않음. 같은 리스너의 `/metrics`는 아래 메트릭 행을 따름 |
| 메트릭 | OpenTelemetry 의미 규칙의 이름·단위·속성을 쓰는 메트릭을 상태 리스너의 `GET /metrics`에서 Prometheus 텍스트 형식 0.0.4로 제공(pull). `[metrics] enabled`로 켜며 기본은 꺼짐, 재시작 필요, 편집 대상 아님. 인증은 없고 속성에 중계 ID·세션 식별자·주소·계정명·ticket 값·비밀을 넣지 않음. 범위는 연결 수락·거절·중단과 진행 중 연결, L·Lm 사용량, 초기 교환·대기·세션·Mode I 대상 연결 시간 분포, 활성 세션·대기 수와 방향별 전송량, 접속 ticket·WebSocket ping 시간 초과, 관리 로그인·관리자 종료·설정 재로드·편집 결과, 프로세스 CPU·메모리·스레드·핸들 수. 관리 API `GET /api/v1/metrics`와 SCR-007 메트릭 화면은 설정과 관계없이 로그인한 관리자에게 같은 값과 추이를 제공. 추이는 10초 간격 360개의 최근 1시간과 1분 간격 1440개의 최근 24시간 두 가지이며 화면에서 고름(최근 24시간 추가는 사용자 결정 2026-11-19). 값과 추이는 메모리에만 두며 재시작하면 0부터 다시 셈. OTLP 내보내기(push)와 장기 보관은 하지 않음. 형식은 [메트릭 계약](../contracts/metrics-v1.md), 이유는 [ADR-0011](../decisions/ADR-0011-pull-metrics-on-status-listener.md)을 따름 |
| 접속 출처 | 중계 리스너의 연결 사건을 클라이언트 주소마다 세어 최근 1시간 또는 최근 24시간의 연결 시도·거절·중단·세션 참여 수를 주소·국가·ASN별로 보여 준다(사용자 결정 2026-11-20). 관리 API `GET /api/v1/sources`와 SCR-008 접속 출처 화면(`/#/sources`, 상단 막대에서 메트릭 다음)이 제공하며 로그인한 관리자만 본다. 사건은 메모리에 최대 100,000개 보관하고, 넘으면 가장 오래된 사건부터 버린다. 이 한도는 고정이며 설정 키가 없다. 재시작하면 비어 있다. 국가·ASN은 운영자가 내려받아 `[ip_info]`에 경로를 적은 MMDB 파일에서 사건 때 찾는다. DB-IP Lite, IPinfo Lite, MaxMind GeoLite(GeoIP2 호환 형식 포함)를 지원하며 국가 DB와 ASN DB를 따로 또는 한 파일로 쓸 수 있다. VNC Relay는 IP 정보를 찾으려고 외부에 요청하지 않는다. 배포 묶음은 DB 파일을 담지 않는다. 시작 때 DB를 읽지 못하면 경고를 남기고 그 정보 없이 시작한다. 실행 중에는 DB 파일 변경을 감지해 다시 읽고, 실패하면 이전 DB를 계속 쓴다. 경로를 바꾸려면 재시작해야 한다. 화면은 사설·루프백 등이 아닌 주소와 ASN에 ipinfo.io 조회 링크를 두며, 관리자가 누를 때만 새 탭으로 연다. 화면은 읽은 DB마다 제공자가 요구하는 출처 표시를 한다. 통계는 `/metrics`와 운영 로그에 넣지 않는다. 형식은 [관리 API 계약](../contracts/management-api-v1.md)과 [설정 계약](../contracts/config-v4.md), 이유는 [ADR-0012](../decisions/ADR-0012-local-ip-info-databases.md)를 따른다 |
| WS·WSS 중계 접근 | WS·WSS 공유 리스너에서 `/relay/viewer`는 뷰어, `/relay/server`는 서버 역할. 출발지 IP 허용 목록은 리스너와 역할의 조합인 진입점마다 분리. 접속 수락 때는 켠 역할 목록의 합집합 또는 신뢰 프록시 여부를 검사하고, 업그레이드 때는 해당 역할 목록으로 클라이언트 주소를 검사. 관리자 로그인과 분리. 접속 ticket은 기본으로 쓰지 않고, 설정으로 켠 WS·WSS 역할에서만 확인. 평문 WS는 기본 비활성이며 명시적으로 켠 경우에만 열림 |
| 접속 ticket | 기본 꺼짐이며 역할마다 켠다. 같은 역할의 WS·WSS에 함께 적용한다. 켠 역할은 ticket이 필수이며 실패는 101 전 HTTP 401로 거절한다. ticket 연결은 `rid`와 같은 중계 ID로만 등록·매칭하고 뷰어 Mode I는 거절한다. `sx`가 있으면 그 시각에 끝낸다. 재시작 뒤 `iat ≤ 기동 시각 + 5초`인 ticket을 거절한다. 역할마다 최대 수명과 서로 다른 서명 키를 둔다. TCP에는 적용하지 않으며 같은 역할의 열린 TCP 진입점과 평문 WS 사용은 경고한다. 평문 WS 구간은 믿을 수 있는 망 안에 있어야 한다. 켜고 끄는 키는 재로드·편집 대상이며 기존 연결은 유지한다. 형식은 [WebSocket 계약 1.9절](../contracts/websocket-relay-v2.md#19-접속-ticket), 이유는 [ADR-0009](../decisions/ADR-0009-optional-relay-access-ticket.md)를 따른다. 제품은 ticket을 발급하지 않는다. 시험용 키와 ticket은 개발 전용 `cargo xtask ticket`이 만들며 실행파일과 배포 묶음에는 넣지 않는다. |
| Origin | Origin 헤더가 있으면 해당 역할의 허용 값과 `scheme://host[:port]` 정확 일치일 때만 업그레이드. 와일드카드는 없음. 스킴·호스트·포트 중 하나라도 다르면 거절. 없으면 Origin 검사만 생략하며 IP 검사와 켠 역할의 ticket 확인은 유지. 정규화 세부는 [설정 계약](../contracts/config-v4.md) 1.4절과 [WebSocket 계약](../contracts/websocket-relay-v2.md)이 정함 |
| TCP 중계 접근 | 뷰어·서버 역접속 각각 진입점별 실제 출발지 IP 허용 목록. TCP 접속 수락 직후, 데이터 읽기 전에 검사 |
| Repeater 초기 교환 | 형식은 [Repeater 초기 교환 계약](../contracts/repeater-handshake-v1.md)이 정함(Active). 중계 ID는 ASCII 숫자 1~247자리이고, 바이트열이 정확히 같을 때만 같은 ID다(`0123`과 `123`은 다른 ID). Mode I 대상은 대괄호로 묶은 IPv6 리터럴도 받고, 이름은 IPv4·IPv6 해석 결과를 모두 씀. 이 IPv6 처리는 대상 버전 Repeater에 없는 확장이라 호환 지원으로 표기하지 않음. 초기 요청 검사 순서는 빈 뷰어 요청도 모드 판정을 먼저 적용 |
| 중복 ID | Mode II에서 대기 중이거나 활성 세션이 쓰는 중계 ID에 같은 역할이 오면 뒤에 온 연결을 바로 닫아 거절함(TCP는 FIN, WS·WSS는 close 4004). 기존 연결·세션은 유지하고 교체하지 않음. 대상 버전 Repeater는 뒤에 온 연결을 닫지 않고 두므로 결과가 다름([Repeater 초기 교환 계약 3.1절](../contracts/repeater-handshake-v1.md#31-대상-버전-repeater와-다르게-처리하는-입력)). 활성 세션 ID의 중복은 대상 버전에서 관찰하지 않음 |
| TCP 한쪽 종료 | 한쪽 TCP가 정상 EOF로 끝나면 이미 받은 데이터를 전달한 뒤 상대 쓰기 방향만 닫음. 반대 방향은 정리 제한 시간 E까지 계속 전달. WebSocket이 섞인 경우의 종료는 WebSocket 규칙을 따름 |
| 출발지 IP 허용 목록 규칙 | 목록은 진입점마다 따로 둔다. 켠 진입점의 목록이 없으면 시작 실패. 명시적으로 빈 목록이면 그 진입점의 모든 출발지를 거절. 항목은 단일 IP, CIDR, 범위(`a-b`)이며 IPv4·IPv6 모두 쓸 수 있음. 전체 허용은 `0.0.0.0/0`·`::/0`으로 명시하면 허용하고 시작·재로드 때 경고를 기록. 범위의 시작이 끝보다 크거나 두 주소의 체계가 다르거나 표기가 잘못되면 설정 오류(시작이면 시작 실패, 재로드면 후보 전체 거절). 목록을 생략한 기본 허용은 하지 않음. 출발지 IP 차단 목록이 허용 목록보다 우선함(아래 출발지 IP 차단 목록 행) |
| 출발지 IP 차단 목록 | 중계 진입점 여섯 곳(TCP·WS·WSS의 뷰어·서버)이 함께 쓰는 차단 목록 하나를 둔다(사용자 결정 2026-11-20). 설정은 `[relay.deny]`의 `sources`이며 기본은 `[]`다. `[]`는 아무것도 차단하지 않는다. 허용 목록의 `[]`는 모두 거절이라 뜻이 반대다. 항목 문법과 오류 처리는 허용 목록과 같다(단일 IP, CIDR, 범위 `a-b`, IPv4·IPv6). 차단은 허용보다 우선한다. 판정 주소는 클라이언트 주소다(신뢰 프록시를 거친 WS·WSS는 전달 주소, 그 밖에는 소켓 상대 주소). TCP·WS·WSS의 접속 수락 때, WS·WSS의 업그레이드 때, 초기 교환을 마친 뒤 등록 때 검사해 거절한다. 만료는 없고 운영자가 지울 때까지 차단한다. 차단 목록이 바뀌면(설정 파일의 재로드와 대시보드 편집 모두) 서버가 그 주소의 열린 활성 세션과 대기 연결을 바로 끊는다. 차단 항목이 신뢰 프록시 항목과 한 주소라도 겹치면 설정 오류다(시작이면 시작 실패, 재로드·편집이면 후보 전체 거절). 관리 리스너와 상태 리스너에는 적용하지 않는다. 재로드·편집 대상이며 편집은 중계 진입점이 꺼져 있어도 할 수 있다. 대시보드의 차단·해제는 기존 설정 편집 경로와 권한(`PATCH /api/v1/config`, `management.config_edit = true`일 때만)을 쓰며 전용 API는 없다. SCR-008 주소별 표의 [차단]·[차단 해제]와 "차단됨" 배지, SCR-004·005의 목록 편집을 제공한다. 형식은 [설정 계약](../contracts/config-v4.md), 이유는 [ADR-0013](../decisions/ADR-0013-relay-source-deny-list.md)을 따른다 |
| 연결 상한 | 중계 측 연결(TLS·업그레이드 단계 포함, Mode I 대상 연결 포함)과 관리·상태 리스너 연결을 따로 센다. 한쪽이 고갈돼도 다른 쪽 수락을 막지 않음 |
| 끊긴 연결 감지 | 중계 측 TCP 소켓(WS·WSS 하부 TCP 포함)에 TCP keepalive를 적용하고, WS·WSS 연결에는 WebSocket ping을 보내 응답 없는 대기·활성 연결을 끊긴 연결로 판정·회수. 상대가 살아 있는 유휴 연결은 끊지 않음. 활성 세션 유휴 제한과 관리자의 대기 연결 강제 해제는 추가하지 않음. 다만 출발지 IP 차단 목록의 교체로 그 주소의 대기 연결을 끊는 것은 예외임. 감지 시간 수치는 설정 계약에서 정함 |
| 연결 수 표시 | VNC Relay 요약에 초기 교환 중 연결 수, Mode I 대상 연결 중 연결 수, 중계 측 연결 상한과 관리·상태 연결 상한의 현재 사용량·상한을 표시 |
| 폴링 주기 | 대시보드 폴링 주기는 설정 가능하며 기본값은 2초. 재시작이 필요한 설정이며, 유효 범위와 조회 제한 시간은 설정 계약에서 정함 |
| 인스턴스 | 단일 인스턴스 운영. 프로세스 사이에 대기·세션·카운터 상태를 공유하지 않음. 이미 사용 중인 리스너 주소로 두 번째 프로세스를 시작하면 시작 실패 |
| 종료 유예 중 동작 | 정상 종료 유예 중에도 관리 조회·관리자 로그인·관리자 종료를 처리하고 VNC Relay 상태를 유예 중으로 표시. 상태 리스너의 준비 확인은 준비 아님. 유예 중 두 번째 종료 요청은 남은 유예를 건너뛰고 남은 세션을 즉시 강제 정리. 강제 정리 시점에 아직 정리를 시작하지 않은 세션에만 `server_shutdown`을 기록하고, 이미 정리를 시작한 세션은 최초 정리 시작 원인을 유지. Windows 콘솔 창 닫기는 G 없이 남은 세션을 즉시 강제 정리하는 종료 요청으로 처리하고 OS가 프로세스를 끝내기 전에 종료 기록을 마침. 터미널에서 실행한 `serve`에서는 Windows 로그오프·시스템 종료를 강제 종료로 봄. Windows 서비스로 실행하면 중지 요청은 G를 적용하는 정상 종료이고, 시스템 종료·재시작은 콘솔 창 닫기와 같이 G 없이 즉시 강제 정리함 |
| 호환 버전 | 검증 시작 시 공식 최신 안정판 Server·Viewer·Repeater 버전을 각각 기록해 고정. Server·Viewer는 1.8.3.0(설치 파일 기준)이며 Viewer 파일 버전은 설치 뒤 확인한다. Repeater(Windows)는 파일 버전 1.6.0.0이며 공식 표기 1.4.0.0과 다르다. Repeater(Ubuntu 24.04)는 고정 범위 밖이다. Ubuntu 쪽 서버·클라이언트 검증은 별도 기록한다. 상세는 [호환성 검증 기록](../contracts/repeater-compat-record.md)을 따른다 |
| noVNC 사용 범위 | 제품 구현·번들링·배포물·제품 의존성에 넣지 않음. 외부 상호운용 검증 도구로만 사용하며, 검증에 쓰는 noVNC 버전도 기록해 고정 |
| 초기 규모 | 단일 VNC Relay 인스턴스의 동시 활성 세션 100개, 세션 한 개는 연결 한 쌍 |
| 라이선스 | 독립 구현 코드는 MIT, 의존성의 라이선스·고지 의무는 별도 준수 |
| 구현 기술 | 비동기 런타임 tokio, TLS rustls. TLS 어댑터는 tokio-rustls, 인증서·개인키 PEM 읽기는 rustls-pki-types, HTTP는 axum(hyper 기반), WebSocket은 tokio-tungstenite, 설정은 toml·serde, JSON은 serde_json, 비밀번호 해시는 argon2, 숨김 비밀번호 입력은 rpassword, 파일 감지는 notify, CLI는 clap을 쓴다. 설정 파일의 주석·공백·키 순서를 보존하는 편집에는 toml_edit 0.25(MIT OR Apache-2.0)를 쓴다([ADR-0006](../decisions/ADR-0006-config-edit-through-file.md)). WebSocket 데이터 프레임 처리는 자체 스트리밍 상태 머신을 쓴다. tungstenite 0.30.0에서는 공개 `FrameHeader::parse`/`format`과 `derive_accept_key`만 재사용한다. 페이로드 청킹·인플레이스 언마스킹·프레임 분할·제어 프레임·Close 상태 머신은 RFC 6455만으로 자체 구현하며 새 crate 의존성은 두지 않는다([ADR-0005](../decisions/ADR-0005-in-house-ws-streaming-frame-codec.md)). 운영 로그는 별도 로그 라이브러리 없이 serde_json으로 JSON Lines를 직접 쓴다(tracing·tracing-subscriber 제외). 메트릭도 OpenTelemetry SDK·prometheus 계열 라이브러리 없이 직접 집계하고 Prometheus 텍스트를 직접 쓴다. 프로세스 값은 Ubuntu에서 `/proc/self`를 읽고, Windows에서 windows-sys의 Win32 호출로 읽는다([ADR-0011](../decisions/ADR-0011-pull-metrics-on-status-listener.md)). IP 정보 DB(MMDB) 읽기는 maxminddb 0.33(ISC)을 기본 기능으로 쓴다. 파일 전체를 메모리로 읽으며 `mmap` 기능은 켜지 않는다([ADR-0012](../decisions/ADR-0012-local-ip-info-databases.md)). HMAC·운영체제 난수는 rustls 암호 모듈인 aws-lc-rs를 직접 쓴다. TCP keepalive의 유휴 시간·탐색 간격·탐색 횟수는 socket2로 설정한다. 의존성 라이선스는 허용 목록(MIT·Apache-2.0·ISC·BSD-3-Clause·Unlicense·CC0-1.0·BSL-1.0·Unicode-3.0·MIT-0) 안에 있어야 한다. 검사 방법은 [의존성 라이선스 검사](../how-to/check-dependency-licenses.md)를 따른다. 이 행에 없는 라이브러리를 더하려면 이 행을 갱신하고 검사를 통과해야 한다. Windows 콘솔 입력 모드 저장·복원, 서비스 접근 권한 설정, 트레이 메시지 루프와 프로세스 메트릭의 Win32 호출은 windows-sys를 직접 쓴다([Rust 코드 컨벤션](../conventions/rust.md)의 `unsafe` 예외). Windows 서비스 실행은 windows-service 0.8.1, 트레이 앱의 알림 영역 아이콘·메뉴는 tray-icon 0.26.1, 로그인할 때 시작 레지스트리 값은 windows-registry 0.100.0을 쓴다([ADR-0010](../decisions/ADR-0010-windows-service-and-tray.md)). 세 라이브러리는 Windows 대상에서만 쓰며 라이선스는 모두 MIT OR Apache-2.0이다. tray-icon은 `default-features = false`로 쓴다. 따라서 Linux 전용 하위 의존성 option-ext(MPL-2.0)·target-lexicon(Apache-2.0 WITH LLVM-exception)은 `Cargo.lock`에 없다. 배포 고지는 [의존성 라이선스 검사 3.1절](../how-to/check-dependency-licenses.md#31-배포-고지-생성과-대조)의 `cargo xtask notices`로 생성·대조한다. 제안: 라이선스 검사는 두 대상 의존성 그래프의 합집합으로 실행하며 허용 목록은 유지한다. 합집합 검사는 대상별 검사보다 검사 범위가 좁지 않다 |
| 관리자 계정 준비 | 로컬 CLI에서 숨김 비밀번호 입력, Argon2id 검증용 해시만 저장(매개변수는 설정 계약에서 정함). 여러 계정을 준비할 수 있음. 준비된 계정이 하나도 없으면 시작 실패. 공개 웹 가입·기본 비밀번호 제외 |
| 배포 산출물 | Windows 11 x64·Ubuntu 24.04 LTS x64용 실행파일, 비밀 없는 설정 예시, 수동 운영 안내. 설정 예시는 모든 설정 키를 활성 값이나 주석 줄로 보여 준다. Windows 11 묶음에는 트레이 실행파일 `vnc-relay-tray.exe`를 함께 넣고, Windows 서비스는 `vnc-relay service install`로 등록한다. Ubuntu의 OS 서비스 등록과 컨테이너 제외. 묶음은 각 OS에서 `cargo xtask package`로 만든다. Windows는 zip, Ubuntu는 tar.gz이며 실행파일·설정 예시·`README.md`·`LICENSE`·`THIRD-PARTY-NOTICES.txt`·`docs/`·`GLOSSARY.md`와 SHA-256 파일을 낸다. GitHub Actions가 push·PR마다 두 OS에서 빠른 검사와 묶음 빌드를 하고, 전체 시험은 로컬 게이트가 맡는다. `v<버전>` 태그를 올리면 GitHub Release에 두 OS 묶음을 붙인다. 절차는 [릴리스 how-to](../how-to/release.md) |
| 버전 규칙 | `연.월.순서`(예: `2026.4.0`). 연은 네 자리, 월은 1~12, 순서는 그 달의 몇 번째 릴리스인지를 0부터 센다. 연월이 바뀌면 순서를 0으로 되돌린다. Cargo가 앞자리 0을 받지 않으므로 Cargo·묶음 이름·`--version`은 앞자리 0 없는 같은 버전 문자열을 쓴다. 태그는 그 앞에 `v`만 붙인다(예: `v2026.4.0`). 첫 버전은 `2026.11.0`이다 |
| 재로드 범위 | 44개 키를 재시작 없이 교체: `relay.tcp_viewer.allow`·`relay.tcp_server.allow` 2개, `relay.ws.trusted_proxies`·`relay.wss.trusted_proxies` 2개, `relay.{ws,wss}.{viewer,server}.allow`·`allowed_origins` 8개, `relay.wss.cert_file`·`key_file`와 `management.cert_file`·`key_file` 4개, `mode1.allow_targets` 1개, `relay.deny.sources` 1개, `[limits]` 5개, `[timeouts]` 6개, `[keepalive]` 5개, `[relay.ticket.viewer]`·`[relay.ticket.server]` 각 5개. 리스너·리스너 하위 역할의 `enabled`·`listen`과 나머지 키는 재시작 필요. ticket 표의 `enabled`는 재로드 대상이다. 관리 로그인 제한·관리 세션 수명·`dashboard.*`·`recent_closed.max_entries`·`recent_logs.max_entries`·`metrics.enabled`·`ip_info.*`도 재시작 필요. 키별 적용 시점은 [설정 계약 1.8절](../contracts/config-v4.md#18-재로드-구분)이 정함 |
| 재로드 거절 기준 | 재로드 후보는 실행 중 유효 설정과 비교. 재로드 대상이 아닌 값이 실행 중 값과 다르면 후보 전체를 "재시작 필요"로 거절. 그 차이가 파일에 남아 있는 동안에는 이후 재로드 대상 변경도 모두 거절(급한 인증서 교체와 관리 API 편집 포함). 운영자는 그 값을 되돌리거나 재시작해야 함 |
| IP 변경 효과 | 허용 목록·신뢰 프록시를 바꾸면 이미 통과한 판정과 초기 교환·대기·활성 연결은 유지. 새 수락 시 합집합 검사와 새 업그레이드 시 역할 목록·신뢰 프록시 검사부터 적용. 차단 목록을 바꾸면 새 수락·새 업그레이드·새 등록부터 적용하고, 그 주소의 열린 활성 세션과 대기 연결은 바로 끊음 |
| 재로드 실행 | 설정 파일과 참조한 인증서·개인키 파일, 켠 ticket 표의 공개 키 파일 변경·교체 저장 자동 감지, 실패 시 이전 유효 설정 유지. OS 파일 알림으로 감지하고 주기 확인으로 보조하며, 알림을 놓친 변경도 주기 확인으로 감지. 안정화 시간·주기 확인 간격의 수치는 설정 계약을 따르고, 플랫폼별 세부는 운영 스펙에서 정함. 관리 API 편집도 `serve`가 읽는 같은 설정 파일에 바뀐 키만 기록하고 같은 재로드 검증·전체 적용 규칙으로 반영. 주석·공백·키 순서·다른 값은 유지하고 재시작 뒤에도 남김. 수동 재로드 API·CLI는 추가하지 않음. 설정한 IP 정보 DB 파일도 같은 방식으로 변경을 감지해 다시 읽는다. 이것은 설정 재로드와 별개이며 읽지 못하면 이전 DB를 계속 쓴다(접속 출처 행) |
| 로그 보관·형식 | 운영 로그는 JSON Lines(한 줄에 사건 하나, 줄마다 JSON 객체 하나). 표준 출력 또는 파일로 출력하며 최근 N개를 메모리에 별도 보관. 로그 파일 교체 때 같은 경로를 다시 열고, 알림을 놓쳐도 주기 확인으로 감지. 다시 열기 실패 시 이전 파일을 유지하고 원인을 알림. 회전·장기 보관·접근 권한은 운영자 책임. 필드와 상태 응답은 [운영 정보 계약 2.3.0](../contracts/ops-info-v2.md)을 따름 |
| WS 버퍼와 메시지 상한 | B와 M 사이에는 대소 제약이 없고, 프레임 안에서 스트리밍하며 방향당 미전달 보관 바이트를 B 이내로 유지. 논리 메시지가 M을 초과하면 1009로 닫고 추가 전달 중지 |
| WS Mode I 대상 연결 상한 | 101 성공 후 Mode I 대상 연결용 L 슬롯이 없으면 close 4011(`relay_connection_limit`)로 거절 |
| Mode II 대기 등록 중단 | Mode II 초기 교환 완료 후 대기 등록 완료 전에 VNC Relay 종료 시 `stage=register`, `reason=server_shutdown` |
| WS Close 수신 시 프레임 완료 | 클라이언트 Close 수신 시 전송 중 프레임의 남은 페이로드만 E 안에서 전송 완료하고 새 메시지 전송 및 Close 이후 TCP 데이터 전달 금지 |
| 설정 보기·편집 기능 | 설정 보기는 항상 제공. 편집 기능은 `management.config_edit`로 켜며 기본은 꺼짐. 편집 기능 켜기는 재시작 필요이며 편집 대상이 아님 |
| 편집 대상 | 재로드 대상 44개에서 `relay.wss.cert_file`·`relay.wss.key_file`·`management.cert_file`·`management.key_file` 4개와 `relay.ticket.viewer.public_keys_file`·`relay.ticket.server.public_keys_file` 2개를 뺀 38개 키. 역할의 `allow`·`allowed_origins`와 리스너의 `trusted_proxies`는 편집 가능. `relay.deny.sources`는 중계 진입점이 꺼져 있어도 편집 가능. ticket 표는 `enabled`·`issuer`·`relay_host`·`max_lifetime_secs`를 편집하며 그 역할이 WS·WSS 리스너에서 하나라도 켜져 있어야 함. TLS·공개 키 파일 경로는 조회만 제공하며 같은 경로의 파일 교체로 갱신. 대시보드에서 편집 대상 ticket 키를 입력한다 |
| 운영 도움말 | 운영자용 도움말 사이트를 둔다. 범위는 설치, 빠른 시작, UltraVNC·noVNC 연결 구성, 설정, 대시보드, 접속 ticket, 운영, 문제 해결, 참조다. 정확한 키·형식은 GitHub의 계약 문서로 연결한다. 한국어와 영어로 쓰고, 대시보드 설명에는 실제 화면 캡처를 싣는다. 대시보드에 도움말 링크를 둔다 |
| 도움말 게시 | 기준은 `main`이며 `main`에 push할 때마다 GitHub Pages로 다시 게시한다. 첫 페이지에 최신 Release와 다른 점을 적는다. mdBook으로 만들고 대시보드 디자인 기준에 맞춘 테마를 쓴다. 저장소 About의 웹사이트는 Pages 주소다 |
| 도움말 라이선스 | 도움말 사이트에만 수정하지 않은 mdBook 프런트엔드 파일(MPL-2.0), Font Awesome Free 6.2.0 아이콘(CC BY 4.0), Pretendard(OFL-1.1)를 싣는다. 이미 허용 목록에 있는 highlight.js 10.1.1(BSD-3-Clause)·clipboard.js 2.0.4(MIT)도 싣는다. 사이트에 고지 페이지를 둔다 |
| Windows 서비스·트레이 | Windows 11에만 둔다. Ubuntu는 수동 실행만 한다. 서비스 이름은 `vnc-relay` 하나로 고정한다. 실행 계정은 가상 계정 `NT SERVICE\vnc-relay`다. 파일은 운영자가 정한 디렉터리에 두며 `%ProgramData%\vnc-relay\`를 권장한다. 시작 유형은 자동(지연 시작)이고 복구 동작은 두지 않는다. 설치·해제는 관리자 권한 터미널의 `vnc-relay service install --config <path>`·`vnc-relay service uninstall`이며, 설치는 등록 전에 설정을 검사한다. 시작·중지 권한은 설치 때 준다. 시작·중지할 때 UAC 확인은 없다. 권한을 받을 사용자·그룹은 `--operator`로 지정하며 여러 번 쓸 수 있다. 지정하지 않으면 관리자만 시작·중지한다. 서비스 실행에서 `log.output = "stdout"`은 설정 오류다. 시스템 종료·재시작은 G 없이 즉시 강제 정리한다. 트레이 앱은 별도 실행파일이다. 메뉴는 상태 줄·시작·중지·대시보드 열기·로그 파일 위치 열기·설정 파일 위치 열기·로그인할 때 시작·트레이 끝내기이며 다시 시작은 없다. 중지는 확인 없이 보낸다. 서비스가 없으면 "서비스 없음"을 표시하고 시작·중지·대시보드 열기를 끈다. 대시보드 주소는 서비스 설정에서 만든다. 메뉴 언어는 Windows 표시 언어가 한국어이면 한국어, 그 밖에는 영어다. 로그인할 때 시작은 기본 꺼짐이며 windows-registry로 사용자 Run 키에 쓴다. 아이콘은 대시보드 브랜드 표식과 같은 그림 하나를 모든 상태에 쓴다 |

## 2. 배경과 문제

UltraVNC Server와 Viewer 사이의 TCP 연결을 중계하면서, WS 또는 WSS를 사용하는 외부 클라이언트도 같은 중계 기능을 이용할 수 있는 VNC Relay가 필요하다. 운영자는 별도 화면 뷰어 없이 접속 대기와 활성 세션을 확인하고 관리할 수 있어야 한다.

기존 코드를 다른 언어로 옮기는 방식이 아니라, 외부 통신 동작을 근거로 독립적인 Rust 구현을 만든다. 원본 프로그램의 내부 구조나 UI를 복제하는 것은 목표가 아니다.

## 3. 목표

1. 선정된 UltraVNC Server/Viewer 버전과 Repeater 연결 호환성을 확보한다.
2. TCP·WS·WSS 클라이언트가 동일한 중계 기능을 이용하게 한다.
3. 운영자가 대기 연결, 활성 세션, 전송량과 종료 원인을 대시보드에서 확인하게 한다.
4. 연결 수명과 리소스 사용을 제한하고, 운영상 실패가 다른 세션으로 전파되지 않게 한다.
5. 코드 출처와 의존성 라이선스를 관리하여 독립 구현 경위를 설명할 수 있게 한다.

## 4. 범위

### 4.1 포함

- Repeater Mode I: 뷰어가 요청한 대상으로 TCP 연결을 생성하고 중계.
- Repeater Mode II: 서버와 뷰어의 연결을 ID 기준으로 매칭하고 중계.
- WS·WSS ↔ TCP/중계 스트림 변환.
- 연결·세션 상태와 설정 보기·동적 설정 편집, 메트릭, 접속 출처 통계를 제공하는 관리 API.
- 웹 대시보드: VNC Relay 상태, 대기 연결, 활성 세션, 세션 상세, 최근 종료 목록, 최근 로그, 메트릭과 최근 1시간·최근 24시간 추이, 접속 출처(클라이언트 주소·국가·ASN), 활성 세션 종료, 설정 보기, 동적 설정 편집.
- 운영 설정, 부분 재로드와 설정 파일 편집, 상태 확인 엔드포인트, OpenTelemetry 호환 메트릭 엔드포인트(기본 꺼짐), 구조화된 운영 로그.
- 운영자가 둔 IP 정보 DB(MMDB) 파일 읽기: DB-IP Lite, IPinfo Lite, MaxMind GeoLite의 국가·ASN 조회와 파일 변경 감지.
- 출발지 IP 차단 목록: 중계 진입점 공통 목록의 판정, 목록 교체 직후 열린 활성 세션·대기 연결 끊기, 대시보드의 주소별 차단·해제와 차단 목록 편집.
- 운영 도움말 사이트: 한국어·영어의 설치·설정·운영·문제 해결 안내, GitHub Pages 게시, 대시보드의 도움말 링크.
- Windows 11의 서비스 실행: 같은 실행파일의 서비스 설치·해제 하위 명령과 서비스 제어 관리자를 통한 시작·중지. 서비스 상태 표시·시작·중지·대시보드 열기를 제공하는 Windows 트레이 앱.
- 실제 UltraVNC 실행 파일을 이용한 호환성 검증.

### 4.2 제외

- noVNC 클라이언트의 제품 구현·번들링·배포물·제품 의존성 추가. noVNC는 외부 상호운용 검증 도구로만 사용한다.
- 대시보드 내 원격 화면 표시, 키보드·마우스 제어.
- VNC 서버 또는 뷰어 자체 구현.
- 화면 인코딩 변환, 영상 트랜스코딩, 클립보드·파일 전송의 독자적 해석.
- VNC 인증을 대신 수행하거나 기존 인증을 우회하는 기능.
- UltraVNC 전용 암호화 플러그인이나 SSL Repeater 변형의 별도 종단 처리. WSS를 위한 TLS 종료는 이 제외 범위에 해당하지 않는다.
- 세션 녹화, 원격 에이전트 배포, 자동 업데이트.
- 다중 노드 매칭, 클러스터링, 무중단 세션 이동.
- 접속 ticket 발급. 제품은 외부 발급 쪽이 서명한 ticket을 확인만 한다([확정 기준](#확정-기준)의 접속 ticket 행).
- Ubuntu의 OS 서비스 등록과 컨테이너 배포. Windows 서비스의 복구 동작(실패 뒤 자동 재시작)과 한 PC의 여러 서비스 등록.
- OTLP 메트릭 내보내기(push), 메트릭 장기 보관·집계, 분산 추적(trace). 장기 보관과 집계는 운영자의 메트릭 수집 도구가 맡는다.
- IP 정보 DB 파일을 배포 묶음에 넣거나 자동으로 내려받는 기능. VNC Relay가 IP 정보를 찾으려고 외부 서비스에 보내는 요청. 접속 출처 통계의 장기 보관·내보내기와 도시 단위 위치 표시.

단순 바이트 중계가 가능한 확장은 그대로 통과할 수 있으나, 이를 검증된 기능 지원으로 표기하지 않는다. VNC Relay가 인증·암호화를 종단 처리해야 하는 변형은 별도 범위 결정이 필요하다.

## 5. 사용자와 주요 시나리오

| 사용자 | 시나리오 | 기대 결과 |
| --- | --- | --- |
| UltraVNC Viewer 사용자 | Mode I. VNC Relay는 내부망의 VNC 서버에 연결할 수 있지만 뷰어는 바깥에 있다. 뷰어가 뷰어 진입점에 대상 주소를 보내 그 서버에 접속한다. 서버는 역접속 설정 없이 VNC 포트에서 기다린다 | 대상 허용 정책 안의 대상으로만 연결되고 기존 VNC 통신이 유지됨. 바깥에는 뷰어 진입점만 열면 됨 |
| 원격 지원 담당자 | Mode II. 지원받는 PC가 NAT·방화벽 뒤에 있어 바깥에서 들어오는 연결을 받을 수 없다. 그 PC의 서버가 미리 정한 중계 ID로 VNC Relay에 역접속하고, 담당자의 뷰어도 같은 중계 ID로 접속한다 | 서버가 들어오는 연결을 받지 않아도 접속 순서에 관계없이 서로 매칭됨 |
| 외부 WebSocket 클라이언트 개발자 | WS 또는 WSS로 Repeater 스트림에 접속 | 자체 뷰어를 사용하면서 VNC Relay의 중계 기능을 이용함 |
| VNC Relay 운영자 | 접속 장애와 세션 상태 확인 | 대기·중계·종료 상태와 원인을 구분할 수 있음 |
| VNC Relay 운영자 | 특정 세션 관리자 종료 | 해당 연결만 해제되고 다른 세션은 유지됨 |
| VNC Relay 운영자 | 설치·설정·문제 해결 방법 찾기 | 자기 언어의 도움말에서 목차·검색으로 해당 절을 찾고, 정확한 키·형식은 연결된 계약 문서에서 확인함 |

## 6. 기능 요구사항

상세 조건은 아래의 같은 ID 절을 따른다. 시나리오 링크는 각 조건을 나누어 확인할 수 있게 연결한다.

| ID | 요구사항 | 관련 스펙 시나리오 |
| --- | --- | --- |
| FR-01 | [TCP 접속과 프로토콜 처리](#fr-01-tcp-접속과-프로토콜-처리) | [RLY-001](../specs/relay.md#7-수용-테스트), [RLY-002](../specs/relay.md#7-수용-테스트), [RLY-003](../specs/relay.md#7-수용-테스트), [RLY-004](../specs/relay.md#7-수용-테스트), [RLY-005](../specs/relay.md#7-수용-테스트), [RLY-021](../specs/relay.md#7-수용-테스트), [RLY-022](../specs/relay.md#7-수용-테스트), [RLY-023](../specs/relay.md#7-수용-테스트), [RLY-024](../specs/relay.md#7-수용-테스트), [RLY-028](../specs/relay.md#7-수용-테스트), [RLY-033](../specs/relay.md#7-수용-테스트) |
| FR-02 | [Mode I — 대상 지정 중계](#fr-02-mode-i--대상-지정-중계) | [RLY-006](../specs/relay.md#7-수용-테스트), [RLY-007](../specs/relay.md#7-수용-테스트), [RLY-008](../specs/relay.md#7-수용-테스트), [RLY-009](../specs/relay.md#7-수용-테스트) |
| FR-03 | [Mode II — ID 기반 연결 매칭](#fr-03-mode-ii--id-기반-연결-매칭) | [RLY-010](../specs/relay.md#7-수용-테스트), [RLY-011](../specs/relay.md#7-수용-테스트), [RLY-012](../specs/relay.md#7-수용-테스트), [RLY-013](../specs/relay.md#7-수용-테스트), [RLY-014](../specs/relay.md#7-수용-테스트), [RLY-015](../specs/relay.md#7-수용-테스트), [RLY-016](../specs/relay.md#7-수용-테스트), [RLY-025](../specs/relay.md#7-수용-테스트), [RLY-028](../specs/relay.md#7-수용-테스트), [RLY-029](../specs/relay.md#7-수용-테스트), [RLY-030](../specs/relay.md#7-수용-테스트), [RLY-031](../specs/relay.md#7-수용-테스트), [RLY-032](../specs/relay.md#7-수용-테스트), [RLY-034](../specs/relay.md#7-수용-테스트), [WS-028](../specs/websocket.md#7-수용-테스트), [WS-035](../specs/websocket.md#7-수용-테스트) |
| FR-04 | [양방향 스트림 중계](#fr-04-양방향-스트림-중계) | [RLY-017](../specs/relay.md#7-수용-테스트), [RLY-018](../specs/relay.md#7-수용-테스트), [RLY-019](../specs/relay.md#7-수용-테스트), [RLY-020](../specs/relay.md#7-수용-테스트), [RLY-021](../specs/relay.md#7-수용-테스트), [RLY-025](../specs/relay.md#7-수용-테스트), [RLY-026](../specs/relay.md#7-수용-테스트), [RLY-027](../specs/relay.md#7-수용-테스트), [RLY-034](../specs/relay.md#7-수용-테스트), [WS-011](../specs/websocket.md#7-수용-테스트), [WS-016](../specs/websocket.md#7-수용-테스트), [WS-017](../specs/websocket.md#7-수용-테스트), [WS-026](../specs/websocket.md#7-수용-테스트) |
| FR-05 | [WS·WSS 프록시](#fr-05-wswss-프록시) | [RLY-028](../specs/relay.md#7-수용-테스트), [RLY-029](../specs/relay.md#7-수용-테스트), [RLY-030](../specs/relay.md#7-수용-테스트), [RLY-031](../specs/relay.md#7-수용-테스트), [RLY-032](../specs/relay.md#7-수용-테스트), [WS-001](../specs/websocket.md#7-수용-테스트), [WS-002](../specs/websocket.md#7-수용-테스트), [WS-003](../specs/websocket.md#7-수용-테스트), [WS-004](../specs/websocket.md#7-수용-테스트), [WS-005](../specs/websocket.md#7-수용-테스트), [WS-006](../specs/websocket.md#7-수용-테스트), [WS-007](../specs/websocket.md#7-수용-테스트), [WS-008](../specs/websocket.md#7-수용-테스트), [WS-009](../specs/websocket.md#7-수용-테스트), [WS-010](../specs/websocket.md#7-수용-테스트), [WS-011](../specs/websocket.md#7-수용-테스트), [WS-012](../specs/websocket.md#7-수용-테스트), [WS-013](../specs/websocket.md#7-수용-테스트), [WS-014](../specs/websocket.md#7-수용-테스트), [WS-015](../specs/websocket.md#7-수용-테스트), [WS-016](../specs/websocket.md#7-수용-테스트), [WS-017](../specs/websocket.md#7-수용-테스트), [WS-018](../specs/websocket.md#7-수용-테스트), [WS-019](../specs/websocket.md#7-수용-테스트), [WS-020](../specs/websocket.md#7-수용-테스트), [WS-021](../specs/websocket.md#7-수용-테스트), [WS-022](../specs/websocket.md#7-수용-테스트), [WS-023](../specs/websocket.md#7-수용-테스트), [WS-024](../specs/websocket.md#7-수용-테스트), [WS-025](../specs/websocket.md#7-수용-테스트), [WS-026](../specs/websocket.md#7-수용-테스트), [WS-027](../specs/websocket.md#7-수용-테스트), [WS-028](../specs/websocket.md#7-수용-테스트), [WS-029](../specs/websocket.md#7-수용-테스트), [WS-030](../specs/websocket.md#7-수용-테스트), [WS-031](../specs/websocket.md#7-수용-테스트), [WS-032](../specs/websocket.md#7-수용-테스트), [WS-033](../specs/websocket.md#7-수용-테스트), [WS-034](../specs/websocket.md#7-수용-테스트), [WS-035](../specs/websocket.md#7-수용-테스트), [WS-036](../specs/websocket.md#7-수용-테스트), [WS-037](../specs/websocket.md#7-수용-테스트), [WS-038](../specs/websocket.md#7-수용-테스트), [WS-039](../specs/websocket.md#7-수용-테스트), [WS-040](../specs/websocket.md#7-수용-테스트), [WS-041](../specs/websocket.md#7-수용-테스트), [WS-042](../specs/websocket.md#7-수용-테스트), [WS-043](../specs/websocket.md#7-수용-테스트), [WS-044](../specs/websocket.md#7-수용-테스트), [WS-045](../specs/websocket.md#7-수용-테스트), [WS-046](../specs/websocket.md#7-수용-테스트), [WS-047](../specs/websocket.md#7-수용-테스트), [WS-048](../specs/websocket.md#7-수용-테스트) |
| FR-06 | [관리 API와 대시보드](#fr-06-관리-api와-대시보드) | [DASH-001](../specs/dashboard.md#7-수용-테스트), [DASH-002](../specs/dashboard.md#7-수용-테스트), [DASH-003](../specs/dashboard.md#7-수용-테스트), [DASH-004](../specs/dashboard.md#7-수용-테스트), [DASH-005](../specs/dashboard.md#7-수용-테스트), [DASH-006](../specs/dashboard.md#7-수용-테스트), [DASH-007](../specs/dashboard.md#7-수용-테스트), [DASH-008](../specs/dashboard.md#7-수용-테스트), [DASH-009](../specs/dashboard.md#7-수용-테스트), [DASH-010](../specs/dashboard.md#7-수용-테스트), [DASH-011](../specs/dashboard.md#7-수용-테스트), [DASH-012](../specs/dashboard.md#7-수용-테스트), [DASH-013](../specs/dashboard.md#7-수용-테스트), [DASH-014](../specs/dashboard.md#7-수용-테스트), [DASH-015](../specs/dashboard.md#7-수용-테스트), [DASH-016](../specs/dashboard.md#7-수용-테스트), [DASH-017](../specs/dashboard.md#7-수용-테스트), [DASH-018](../specs/dashboard.md#7-수용-테스트), [DASH-019](../specs/dashboard.md#7-수용-테스트), [DASH-020](../specs/dashboard.md#7-수용-테스트), [DASH-021](../specs/dashboard.md#7-수용-테스트), [DASH-022](../specs/dashboard.md#7-수용-테스트), [DASH-023](../specs/dashboard.md#7-수용-테스트), [DASH-024](../specs/dashboard.md#7-수용-테스트), [DASH-025](../specs/dashboard.md#7-수용-테스트), [DASH-026](../specs/dashboard.md#7-수용-테스트), [DASH-027](../specs/dashboard.md#7-수용-테스트), [DASH-028](../specs/dashboard.md#7-수용-테스트), [DASH-029](../specs/dashboard.md#7-수용-테스트), [DASH-030](../specs/dashboard.md#7-수용-테스트), [DASH-031](../specs/dashboard.md#7-수용-테스트), [DASH-032](../specs/dashboard.md#7-수용-테스트), [DASH-033](../specs/dashboard.md#7-수용-테스트), [DASH-034](../specs/dashboard.md#7-수용-테스트), [DASH-035](../specs/dashboard.md#7-수용-테스트), [DASH-036](../specs/dashboard.md#7-수용-테스트), [DASH-037](../specs/dashboard.md#7-수용-테스트), [DASH-038](../specs/dashboard.md#7-수용-테스트), [DASH-039](../specs/dashboard.md#7-수용-테스트), [DASH-040](../specs/dashboard.md#7-수용-테스트), [DASH-041](../specs/dashboard.md#7-수용-테스트), [DASH-042](../specs/dashboard.md#7-수용-테스트), [DASH-043](../specs/dashboard.md#7-수용-테스트), [DASH-044](../specs/dashboard.md#7-수용-테스트), [DASH-045](../specs/dashboard.md#7-수용-테스트), [DASH-046](../specs/dashboard.md#7-수용-테스트), [DASH-047](../specs/dashboard.md#7-수용-테스트), [DASH-048](../specs/dashboard.md#7-수용-테스트), [DASH-049](../specs/dashboard.md#7-수용-테스트), [DASH-050](../specs/dashboard.md#7-수용-테스트), [DASH-051](../specs/dashboard.md#7-수용-테스트), [DASH-052](../specs/dashboard.md#7-수용-테스트), [DASH-053](../specs/dashboard.md#7-수용-테스트), [DASH-054](../specs/dashboard.md#7-수용-테스트), [DASH-055](../specs/dashboard.md#7-수용-테스트), [DASH-056](../specs/dashboard.md#7-수용-테스트), [DASH-057](../specs/dashboard.md#7-수용-테스트), [DASH-058](../specs/dashboard.md#7-수용-테스트), [DASH-059](../specs/dashboard.md#7-수용-테스트), [DASH-060](../specs/dashboard.md#7-수용-테스트), [DASH-061](../specs/dashboard.md#7-수용-테스트), [DASH-062](../specs/dashboard.md#7-수용-테스트), [DASH-063](../specs/dashboard.md#7-수용-테스트), [DASH-065](../specs/dashboard.md#7-수용-테스트), [DASH-066](../specs/dashboard.md#7-수용-테스트), [DASH-067](../specs/dashboard.md#7-수용-테스트), [DASH-068](../specs/dashboard.md#7-수용-테스트), [DASH-069](../specs/dashboard.md#7-수용-테스트), [DASH-070](../specs/dashboard.md#7-수용-테스트), [DASH-071](../specs/dashboard.md#7-수용-테스트), [DASH-072](../specs/dashboard.md#7-수용-테스트), [DASH-073](../specs/dashboard.md#7-수용-테스트), [DASH-074](../specs/dashboard.md#7-수용-테스트), [DASH-075](../specs/dashboard.md#7-수용-테스트), [DASH-076](../specs/dashboard.md#7-수용-테스트), [DASH-077](../specs/dashboard.md#7-수용-테스트), [DASH-078](../specs/dashboard.md#7-수용-테스트), [DASH-079](../specs/dashboard.md#7-수용-테스트), [DASH-080](../specs/dashboard.md#7-수용-테스트), [DASH-081](../specs/dashboard.md#7-수용-테스트), [DASH-082](../specs/dashboard.md#7-수용-테스트), [DASH-083](../specs/dashboard.md#7-수용-테스트), [DASH-084](../specs/dashboard.md#7-수용-테스트), [DASH-085](../specs/dashboard.md#7-수용-테스트), [DASH-086](../specs/dashboard.md#7-수용-테스트), [DASH-087](../specs/dashboard.md#7-수용-테스트), [DASH-088](../specs/dashboard.md#7-수용-테스트), [DASH-089](../specs/dashboard.md#7-수용-테스트), [DASH-090](../specs/dashboard.md#7-수용-테스트), [DASH-091](../specs/dashboard.md#7-수용-테스트), [MGT-001](../specs/management.md#7-수용-테스트), [MGT-002](../specs/management.md#7-수용-테스트), [MGT-003](../specs/management.md#7-수용-테스트), [MGT-004](../specs/management.md#7-수용-테스트), [MGT-005](../specs/management.md#7-수용-테스트), [MGT-006](../specs/management.md#7-수용-테스트), [MGT-007](../specs/management.md#7-수용-테스트), [MGT-008](../specs/management.md#7-수용-테스트), [MGT-009](../specs/management.md#7-수용-테스트), [MGT-010](../specs/management.md#7-수용-테스트), [MGT-011](../specs/management.md#7-수용-테스트), [MGT-012](../specs/management.md#7-수용-테스트), [MGT-013](../specs/management.md#7-수용-테스트), [MGT-014](../specs/management.md#7-수용-테스트), [MGT-015](../specs/management.md#7-수용-테스트), [MGT-016](../specs/management.md#7-수용-테스트), [MGT-017](../specs/management.md#7-수용-테스트), [MGT-018](../specs/management.md#7-수용-테스트), [MGT-019](../specs/management.md#7-수용-테스트), [MGT-020](../specs/management.md#7-수용-테스트), [MGT-021](../specs/management.md#7-수용-테스트), [MGT-022](../specs/management.md#7-수용-테스트), [MGT-023](../specs/management.md#7-수용-테스트), [MGT-024](../specs/management.md#7-수용-테스트), [MGT-025](../specs/management.md#7-수용-테스트), [MGT-026](../specs/management.md#7-수용-테스트), [MGT-027](../specs/management.md#7-수용-테스트), [MGT-028](../specs/management.md#7-수용-테스트), [MGT-029](../specs/management.md#7-수용-테스트), [MGT-030](../specs/management.md#7-수용-테스트), [MGT-031](../specs/management.md#7-수용-테스트), [MGT-032](../specs/management.md#7-수용-테스트), [MGT-033](../specs/management.md#7-수용-테스트), [MGT-034](../specs/management.md#7-수용-테스트), [MGT-035](../specs/management.md#7-수용-테스트), [MGT-036](../specs/management.md#7-수용-테스트), [MGT-037](../specs/management.md#7-수용-테스트), [MGT-038](../specs/management.md#7-수용-테스트), [MGT-039](../specs/management.md#7-수용-테스트), [MGT-040](../specs/management.md#7-수용-테스트), [MGT-041](../specs/management.md#7-수용-테스트), [MGT-042](../specs/management.md#7-수용-테스트), [MGT-043](../specs/management.md#7-수용-테스트), [MGT-044](../specs/management.md#7-수용-테스트), [MGT-045](../specs/management.md#7-수용-테스트), [MGT-046](../specs/management.md#7-수용-테스트), [MGT-047](../specs/management.md#7-수용-테스트), [MGT-048](../specs/management.md#7-수용-테스트), [MGT-049](../specs/management.md#7-수용-테스트), [MGT-050](../specs/management.md#7-수용-테스트), [MGT-051](../specs/management.md#7-수용-테스트), [MGT-052](../specs/management.md#7-수용-테스트), [MGT-053](../specs/management.md#7-수용-테스트), [MGT-054](../specs/management.md#7-수용-테스트), [MGT-055](../specs/management.md#7-수용-테스트), [MGT-056](../specs/management.md#7-수용-테스트), [MGT-057](../specs/management.md#7-수용-테스트), [MGT-058](../specs/management.md#7-수용-테스트), [MGT-059](../specs/management.md#7-수용-테스트), [MGT-060](../specs/management.md#7-수용-테스트), [MGT-061](../specs/management.md#7-수용-테스트), [MGT-062](../specs/management.md#7-수용-테스트), [MGT-063](../specs/management.md#7-수용-테스트), [MGT-064](../specs/management.md#7-수용-테스트), [MGT-065](../specs/management.md#7-수용-테스트), [MGT-066](../specs/management.md#7-수용-테스트), [MGT-067](../specs/management.md#7-수용-테스트), [OPS-029](../specs/operations.md#7-수용-테스트), [OPS-030](../specs/operations.md#7-수용-테스트), [OPS-043](../specs/operations.md#7-수용-테스트), [OPS-057](../specs/operations.md#7-수용-테스트), [OPS-060](../specs/operations.md#7-수용-테스트), [OPS-061](../specs/operations.md#7-수용-테스트), [OPS-062](../specs/operations.md#7-수용-테스트), [OPS-068](../specs/operations.md#7-수용-테스트), [OPS-098](../specs/operations.md#7-수용-테스트), [OPS-101](../specs/operations.md#7-수용-테스트) |
| FR-07 | [설정과 프로세스 수명](#fr-07-설정과-프로세스-수명) | [MGT-028](../specs/management.md#7-수용-테스트), [MGT-029](../specs/management.md#7-수용-테스트), [MGT-030](../specs/management.md#7-수용-테스트), [MGT-031](../specs/management.md#7-수용-테스트), [MGT-032](../specs/management.md#7-수용-테스트), [MGT-033](../specs/management.md#7-수용-테스트), [MGT-034](../specs/management.md#7-수용-테스트), [MGT-035](../specs/management.md#7-수용-테스트), [MGT-036](../specs/management.md#7-수용-테스트), [MGT-037](../specs/management.md#7-수용-테스트), [MGT-038](../specs/management.md#7-수용-테스트), [MGT-039](../specs/management.md#7-수용-테스트), [MGT-040](../specs/management.md#7-수용-테스트), [MGT-041](../specs/management.md#7-수용-테스트), [MGT-042](../specs/management.md#7-수용-테스트), [MGT-043](../specs/management.md#7-수용-테스트), [MGT-044](../specs/management.md#7-수용-테스트), [MGT-045](../specs/management.md#7-수용-테스트), [MGT-053](../specs/management.md#7-수용-테스트), [MGT-066](../specs/management.md#7-수용-테스트), [OPS-001](../specs/operations.md#7-수용-테스트), [OPS-002](../specs/operations.md#7-수용-테스트), [OPS-003](../specs/operations.md#7-수용-테스트), [OPS-004](../specs/operations.md#7-수용-테스트), [OPS-005](../specs/operations.md#7-수용-테스트), [OPS-006](../specs/operations.md#7-수용-테스트), [OPS-007](../specs/operations.md#7-수용-테스트), [OPS-008](../specs/operations.md#7-수용-테스트), [OPS-009](../specs/operations.md#7-수용-테스트), [OPS-010](../specs/operations.md#7-수용-테스트), [OPS-023](../specs/operations.md#7-수용-테스트), [OPS-024](../specs/operations.md#7-수용-테스트), [OPS-025](../specs/operations.md#7-수용-테스트), [OPS-026](../specs/operations.md#7-수용-테스트), [OPS-027](../specs/operations.md#7-수용-테스트), [OPS-028](../specs/operations.md#7-수용-테스트), [OPS-029](../specs/operations.md#7-수용-테스트), [OPS-030](../specs/operations.md#7-수용-테스트), [OPS-031](../specs/operations.md#7-수용-테스트), [OPS-033](../specs/operations.md#7-수용-테스트), [OPS-035](../specs/operations.md#7-수용-테스트), [OPS-037](../specs/operations.md#7-수용-테스트), [OPS-038](../specs/operations.md#7-수용-테스트), [OPS-039](../specs/operations.md#7-수용-테스트), [OPS-040](../specs/operations.md#7-수용-테스트), [OPS-041](../specs/operations.md#7-수용-테스트), [OPS-042](../specs/operations.md#7-수용-테스트), [OPS-043](../specs/operations.md#7-수용-테스트), [OPS-044](../specs/operations.md#7-수용-테스트), [OPS-046](../specs/operations.md#7-수용-테스트), [OPS-047](../specs/operations.md#7-수용-테스트), [OPS-048](../specs/operations.md#7-수용-테스트), [OPS-049](../specs/operations.md#7-수용-테스트), [OPS-050](../specs/operations.md#7-수용-테스트), [OPS-051](../specs/operations.md#7-수용-테스트), [OPS-052](../specs/operations.md#7-수용-테스트), [OPS-053](../specs/operations.md#7-수용-테스트), [OPS-054](../specs/operations.md#7-수용-테스트), [OPS-055](../specs/operations.md#7-수용-테스트), [OPS-056](../specs/operations.md#7-수용-테스트), [OPS-057](../specs/operations.md#7-수용-테스트), [OPS-058](../specs/operations.md#7-수용-테스트), [OPS-059](../specs/operations.md#7-수용-테스트), [OPS-060](../specs/operations.md#7-수용-테스트), [OPS-061](../specs/operations.md#7-수용-테스트), [OPS-062](../specs/operations.md#7-수용-테스트), [OPS-063](../specs/operations.md#7-수용-테스트), [OPS-064](../specs/operations.md#7-수용-테스트), [OPS-065](../specs/operations.md#7-수용-테스트), [OPS-066](../specs/operations.md#7-수용-테스트), [OPS-067](../specs/operations.md#7-수용-테스트), [OPS-068](../specs/operations.md#7-수용-테스트), [OPS-070](../specs/operations.md#7-수용-테스트), [OPS-071](../specs/operations.md#7-수용-테스트), [OPS-072](../specs/operations.md#7-수용-테스트), [OPS-076](../specs/operations.md#7-수용-테스트), [OPS-077](../specs/operations.md#7-수용-테스트), [OPS-078](../specs/operations.md#7-수용-테스트), [OPS-092](../specs/operations.md#7-수용-테스트), [OPS-095](../specs/operations.md#7-수용-테스트), [OPS-096](../specs/operations.md#7-수용-테스트), [OPS-100](../specs/operations.md#7-수용-테스트), [OPS-101](../specs/operations.md#7-수용-테스트), [WS-022](../specs/websocket.md#7-수용-테스트), [WS-046](../specs/websocket.md#7-수용-테스트) |
| FR-08 | [운영 정보](#fr-08-운영-정보) | [MGT-013](../specs/management.md#7-수용-테스트), [MGT-030](../specs/management.md#7-수용-테스트), [MGT-031](../specs/management.md#7-수용-테스트), [MGT-033](../specs/management.md#7-수용-테스트), [MGT-034](../specs/management.md#7-수용-테스트), [MGT-035](../specs/management.md#7-수용-테스트), [MGT-036](../specs/management.md#7-수용-테스트), [MGT-038](../specs/management.md#7-수용-테스트), [MGT-046](../specs/management.md#7-수용-테스트), [MGT-047](../specs/management.md#7-수용-테스트), [MGT-048](../specs/management.md#7-수용-테스트), [MGT-049](../specs/management.md#7-수용-테스트), [MGT-050](../specs/management.md#7-수용-테스트), [MGT-051](../specs/management.md#7-수용-테스트), [MGT-052](../specs/management.md#7-수용-테스트), [MGT-056](../specs/management.md#7-수용-테스트), [MGT-057](../specs/management.md#7-수용-테스트), [MGT-058](../specs/management.md#7-수용-테스트), [MGT-059](../specs/management.md#7-수용-테스트), [MGT-060](../specs/management.md#7-수용-테스트), [MGT-061](../specs/management.md#7-수용-테스트), [OPS-011](../specs/operations.md#7-수용-테스트), [OPS-012](../specs/operations.md#7-수용-테스트), [OPS-013](../specs/operations.md#7-수용-테스트), [OPS-028](../specs/operations.md#7-수용-테스트), [OPS-032](../specs/operations.md#7-수용-테스트), [OPS-045](../specs/operations.md#7-수용-테스트), [OPS-046](../specs/operations.md#7-수용-테스트), [OPS-058](../specs/operations.md#7-수용-테스트), [OPS-059](../specs/operations.md#7-수용-테스트), [OPS-060](../specs/operations.md#7-수용-테스트), [OPS-061](../specs/operations.md#7-수용-테스트), [OPS-067](../specs/operations.md#7-수용-테스트), [OPS-068](../specs/operations.md#7-수용-테스트), [OPS-069](../specs/operations.md#7-수용-테스트), [OPS-070](../specs/operations.md#7-수용-테스트), [OPS-071](../specs/operations.md#7-수용-테스트), [OPS-072](../specs/operations.md#7-수용-테스트), [OPS-073](../specs/operations.md#7-수용-테스트), [OPS-082](../specs/operations.md#7-수용-테스트), [OPS-083](../specs/operations.md#7-수용-테스트), [OPS-084](../specs/operations.md#7-수용-테스트), [OPS-085](../specs/operations.md#7-수용-테스트), [OPS-086](../specs/operations.md#7-수용-테스트), [OPS-087](../specs/operations.md#7-수용-테스트), [OPS-088](../specs/operations.md#7-수용-테스트), [OPS-089](../specs/operations.md#7-수용-테스트), [OPS-090](../specs/operations.md#7-수용-테스트), [OPS-091](../specs/operations.md#7-수용-테스트), [OPS-092](../specs/operations.md#7-수용-테스트), [OPS-093](../specs/operations.md#7-수용-테스트), [OPS-094](../specs/operations.md#7-수용-테스트), [OPS-096](../specs/operations.md#7-수용-테스트), [OPS-097](../specs/operations.md#7-수용-테스트), [OPS-098](../specs/operations.md#7-수용-테스트), [OPS-099](../specs/operations.md#7-수용-테스트), [OPS-101](../specs/operations.md#7-수용-테스트), [RLY-029](../specs/relay.md#7-수용-테스트), [RLY-030](../specs/relay.md#7-수용-테스트), [RLY-031](../specs/relay.md#7-수용-테스트), [RLY-032](../specs/relay.md#7-수용-테스트), [WS-038](../specs/websocket.md#7-수용-테스트), [WS-039](../specs/websocket.md#7-수용-테스트), [WS-040](../specs/websocket.md#7-수용-테스트), [WS-041](../specs/websocket.md#7-수용-테스트), [WS-042](../specs/websocket.md#7-수용-테스트), [WS-043](../specs/websocket.md#7-수용-테스트), [WS-044](../specs/websocket.md#7-수용-테스트), [WS-045](../specs/websocket.md#7-수용-테스트) |
| FR-09 | [운영 도움말](#fr-09-운영-도움말) | [DASH-064](../specs/dashboard.md#7-수용-테스트), [HELP-001](../specs/help-site.md#7-수용-테스트), [HELP-002](../specs/help-site.md#7-수용-테스트), [HELP-003](../specs/help-site.md#7-수용-테스트), [HELP-004](../specs/help-site.md#7-수용-테스트), [HELP-005](../specs/help-site.md#7-수용-테스트), [HELP-006](../specs/help-site.md#7-수용-테스트), [HELP-007](../specs/help-site.md#7-수용-테스트), [HELP-008](../specs/help-site.md#7-수용-테스트), [HELP-009](../specs/help-site.md#7-수용-테스트), [HELP-010](../specs/help-site.md#7-수용-테스트), [HELP-011](../specs/help-site.md#7-수용-테스트), [HELP-012](../specs/help-site.md#7-수용-테스트), [HELP-014](../specs/help-site.md#7-수용-테스트), [HELP-015](../specs/help-site.md#7-수용-테스트), [HELP-016](../specs/help-site.md#7-수용-테스트), [HELP-017](../specs/help-site.md#7-수용-테스트), [HELP-018](../specs/help-site.md#7-수용-테스트) |
| FR-10 | [Windows 서비스와 트레이 앱](#fr-10-windows-서비스와-트레이-앱) | [OPS-074](../specs/operations.md#7-수용-테스트), [OPS-075](../specs/operations.md#7-수용-테스트), [OPS-076](../specs/operations.md#7-수용-테스트), [OPS-077](../specs/operations.md#7-수용-테스트), [OPS-078](../specs/operations.md#7-수용-테스트), [OPS-079](../specs/operations.md#7-수용-테스트), [OPS-080](../specs/operations.md#7-수용-테스트), [OPS-081](../specs/operations.md#7-수용-테스트), [TRAY-001](../specs/windows-tray.md#7-수용-테스트), [TRAY-002](../specs/windows-tray.md#7-수용-테스트), [TRAY-003](../specs/windows-tray.md#7-수용-테스트), [TRAY-004](../specs/windows-tray.md#7-수용-테스트), [TRAY-005](../specs/windows-tray.md#7-수용-테스트), [TRAY-006](../specs/windows-tray.md#7-수용-테스트), [TRAY-007](../specs/windows-tray.md#7-수용-테스트), [TRAY-008](../specs/windows-tray.md#7-수용-테스트), [TRAY-009](../specs/windows-tray.md#7-수용-테스트), [TRAY-010](../specs/windows-tray.md#7-수용-테스트), [TRAY-011](../specs/windows-tray.md#7-수용-테스트), [TRAY-012](../specs/windows-tray.md#7-수용-테스트), [TRAY-013](../specs/windows-tray.md#7-수용-테스트) |

### FR-01. TCP 접속과 프로토콜 처리

- 뷰어용과 서버 역접속용 리스닝 주소·포트를 설정할 수 있어야 한다.
- Repeater 초기 교환의 메시지 방향, 길이, 필드와 패딩은 [Repeater 초기 교환 계약](../contracts/repeater-handshake-v1.md) 1절을 따른다.
- TCP의 분할 수신과 병합 수신에 영향을 받지 않아야 한다. 단일 읽기를 단일 메시지로 가정하지 않는다.
- 초기 메시지와 함께 들어온 후속 데이터는 유실하지 않고 보존한다.
- 잘못된 요청, 불완전한 초기 교환과 시간 초과를 구분하고 자원을 해제한다.
- TCP 접속은 수락 직후, 데이터를 읽기 전에 출발지 IP 차단 목록을 허용 목록보다 먼저 검사한다. 차단된 주소는 소켓을 바로 닫는다. 초기 교환을 마친 뒤 대기 등록·매칭·Mode I 대상 연결 전에 현재 차단 목록으로 한 번 더 검사한다([7절](#7-보안-및-신뢰-경계)).
- 공개 문서에서 확인되지 않은 바이트 형식을 추정하여 호환 명세로 확정하지 않는다.

### FR-02. Mode I — 대상 지정 중계

- 뷰어가 지정한 대상 주소를 호환 규칙에 맞게 해석한다.
- 허용된 대상에만 연결하며, 연결 성공 후 양방향 스트림을 중계한다.
- 대상 연결 실패는 연결 거절, 주소 해석 실패, 시간 초과 등으로 구분하여 운영자가 확인할 수 있어야 한다.
- 임의 대상에 접속하는 공개 프록시가 되지 않도록 대상 주소·포트 허용 정책을 제공한다.
- 정책은 최종 연결 IP에도 적용한다. DNS 이름을 허용하는 경우 주소 해석 결과로 정책을 우회할 수 없어야 한다.

### FR-03. Mode II — ID 기반 연결 매칭

- 서버와 뷰어의 연결을 같은 ID로 매칭한다.
- 서버 선접속과 뷰어 선접속을 모두 지원한다.
- 한 쌍을 연결할 때 매칭을 원자적으로 처리하여 하나의 연결이 여러 세션에 할당되지 않게 한다.
- ID 형식과 비교 규칙은 [Repeater 초기 교환 계약](../contracts/repeater-handshake-v1.md)을 따른다. 임의의 정규화로 다른 ID를 합치지 않는다.
- 대기 연결에는 제한 시간을 적용한다. 상대가 없으면 종료하고 등록 정보를 제거한다.
- 중복 ID의 같은 역할 연결은 후발 연결을 거절한다. 기존 연결을 묵시적으로 교체하지 않는다.
- 중복 ID 동작은 실제 제품 동작과 비교하고, 호환성 차이가 있으면 문서에 명시한다. 대상 버전과의 차이(후발 연결을 닫음)는 [Repeater 초기 교환 계약 3.1절](../contracts/repeater-handshake-v1.md#31-대상-버전-repeater와-다르게-처리하는-입력)에 있다. 활성 세션 ID의 중복은 대상 버전에서 관찰하지 않았다.
- 활성 세션은 중계 ID와 별개의 고유 세션 식별자를 가진다. 종료·재접속 시 이전 상태가 새 연결에 섞이지 않아야 한다.

### FR-04. 양방향 스트림 중계

- 초기 Repeater 메시지 처리 후에는 RFB 메시지 내용을 수정하지 않고 전달한다.
- 화면 압축, VNC 인증, 키보드·마우스 처리는 양 끝점의 책임으로 유지한다.
- 느린 수신자에 맞춰 읽기 속도를 제어하고, 버퍼가 무제한 증가하지 않게 한다.
- EOF, 연결 오류, 관리자 종료 시 세션 자원을 정리하고 종료 원인을 남긴다.
- 중계 측 TCP 소켓(뷰어·서버·Mode I 대상, WS·WSS 하부 TCP 포함)에 TCP keepalive를 적용한다. 응답하지 않는 상대의 대기·활성 연결은 감지 시간 K 안에 끊긴 연결로 판정하고 회수한다.
- keepalive에 응답하는 연결은 데이터가 없다는 이유만으로 종료하지 않는다. 활성 세션의 유휴 제한과 관리자의 대기 연결 강제 해제는 추가하지 않는다. 출발지 IP 차단 목록의 교체로 그 주소의 열린 활성 세션과 대기 연결을 끊는 것은 예외다.
- 한쪽 TCP 연결이 정상 EOF로 끝나면, 이미 받은 데이터를 전달한 뒤 상대 쓰기 방향만 닫는다. 반대 방향은 정리 제한 시간 E까지 계속 전달한다. WebSocket이 섞인 경우의 종료는 WebSocket 규칙을 따르며, 의미 차이는 계약에 명시한다.

### FR-05. WS·WSS 프록시

- 외부 클라이언트가 WS와 WSS 모두에서 바이너리 WebSocket 메시지로 중계 스트림을 주고받을 수 있어야 한다.
- 평문 WS 리스너는 기본 비활성이며, 설정에서 명시적으로 켠 경우에만 연다([7절](#7-보안-및-신뢰-경계)).
- 공유 WS·WSS 리스너에서 정확한 경로 `/relay/viewer`는 뷰어, `/relay/server`는 서버 역할을 선택한다. 꺼진 역할의 경로와 나머지 경로는 `/relay`를 포함해 404로 거절한다.
- 바이너리 페이로드의 연결 순서가 보존되어야 하며, WebSocket 메시지 경계를 RFB 메시지 경계로 취급하지 않는다.
- 뷰어 역할은 Mode I·II를 제공한다. 다만 접속 ticket을 켠 뷰어 역할은 Mode I 요청을 거절한다. 서버 역할은 TCP 서버와 같은 Mode II 초기 교환을 사용하며 `ID:`를 보낸다. 서버에 greeting을 보내지 않는다. 바이트 형식은 [Repeater 초기 교환 계약](../contracts/repeater-handshake-v1.md)을 따른다.
- WS·WSS Mode II 상호운용은 검증 시작 시 고정한 noVNC 버전의 repeaterID 옵션으로 확인한다. noVNC는 검증 도구이며 제품 의존성이 아니다.
- URL로 직접 대상이나 ID를 선택하는 별도 API는 초기 범위에 추가하지 않는다.
- ping/pong, close, 프레임 분할과 메시지 크기 제한을 처리한다. 텍스트 데이터 메시지는 지원하지 않는 계약으로 명시한다.
- WS·WSS 연결에 주기 Kw로 ping을 보낸다. 응답 제한 시간 안에 pong이 없으면 끊긴 연결로 처리해 정리한다. pong에 응답하는 유휴 클라이언트는 유지한다. ping은 TCP 스트림에 섞이지 않는다.
- 관리 API(`/api/v1/` 접두사)와 WebSocket 업그레이드 경로를 구분한다. 경로·서브프로토콜·Origin·인증·종료 코드 계약은 구현 전에 문서화한다.
- noVNC 소스나 websockify 실행 파일 없이 프록시 기능을 제공한다.
- WS·WSS는 TCP 접속 수락 직후(TLS 협상과 HTTP 처리 전)에 소켓 상대 IP를 검사한다. 해당 리스너의 켠 역할 목록 합집합에 없고 신뢰 프록시도 아니면 HTTP 응답 없이 닫는다.
- 업그레이드 직전에는 그 시점에 유효한 해당 역할 목록으로 클라이언트 주소를 검사한다. 리스너별 `trusted_proxies`에 속한 상대의 `X-Forwarded-For`를 오른쪽부터 읽어 첫 비신뢰 주소를 쓴다. 헤더 누락·오류 또는 모든 요소가 신뢰 프록시인 체인은 400 `forwarded_for_invalid`로 거절한다. `trusted_proxies`에는 프록시 주소만 넣어야 하며 클라이언트 범위를 넣어서는 안 된다. 세부 규칙은 [WebSocket 계약 1.8절](../contracts/websocket-relay-v2.md#18-신뢰-프록시와-x-forwarded-for)을 따른다.
- 출발지 IP 차단 목록은 WS·WSS 수락 때 소켓 상대가 신뢰 프록시이면 건너뛰고, 아니면 합집합 검사보다 먼저 검사한다. 업그레이드 때는 역할 허용 검사 앞에서 클라이언트 주소를 차단 목록과 대조하며, 차단이면 HTTP 403으로 거절하고 ticket은 소비하지 않는다. 초기 교환 뒤 등록 때 다시 검사해 차단이면 close 4014 `ip_denied`로 닫는다. 차단 목록이 바뀌면 그 클라이언트 주소의 대기·활성 연결을 close 4014 `ip_denied`로 끊는다.
- Origin 헤더가 있으면 해당 역할의 허용 값과 `scheme://host[:port]`가 정확히 일치할 때만 업그레이드한다. 와일드카드는 없다. Origin이 없으면 Origin 검사만 생략한다. IP 검사와 켠 역할의 ticket 확인은 유지한다. 정규화 세부는 WebSocket 계약을 따른다.
- 관리자 로그인 쿠키·중계 ID로 IP 제한을 우회하지 못하게 한다. 신뢰하지 않는 상대의 전달 헤더는 무시한다. 신뢰 프록시의 전달 주소에도 역할별 IP 제한을 적용한다.
- 접속 ticket 확인은 기본으로 꺼져 있다. 역할마다 켜며 같은 역할의 WS·WSS에 함께 적용한다. 켠 역할은 유효한 ticket 하나를 받아야 한다. 없음·무효·만료·기동 전 발급·재사용은 101 전에 HTTP 401로 거절한다. ticket은 초기 요청의 중계 ID와 일치해야 하며, `sx`가 있으면 그 시각에 연결을 끝낸다. 형식과 판정은 [WebSocket 계약 1.9절](../contracts/websocket-relay-v2.md#19-접속-ticket)을 따른다.

### FR-06. 관리 API와 대시보드

- 실행 상태, 가동 시간, 대기 연결 수, 활성 세션 수를 표시한다.
- VNC Relay 요약에 초기 교환 중 연결 수와 Mode I 대상 연결 중 연결 수를 표시한다. 중계 측 연결 상한 L과 관리·상태 연결 상한 Lm의 현재 사용량과 상한도 표시한다.
- 대기 연결 목록에서 역할, 중계 ID, 전송 경로, 소켓 상대 주소, 접속 시각, 대기 시간을 확인할 수 있어야 한다. 신뢰 프록시를 거친 연결은 전달 주소도 구분해 표시한다.
- 활성 세션 목록과 상세에서 모드, 뷰어와 서버의 전송 경로, 시작 시각, 양방향 누적 전송 바이트 수, 소켓 상대 주소를 확인한다. 신뢰 프록시를 거친 쪽은 전달 주소도 구분해 표시한다.
- 방향별 전송량은 상대 전송 계층에 쓰기 성공한 바이트로 센다. 관리 API는 시각을 UTC ISO 8601로, 전송량을 바이트 정수로 제공한다. 대시보드는 시각을 브라우저 현지 시각(시간대 표시)으로, 전송량을 KiB·MiB(이진 단위)로 표시한다.
- 최근 종료 목록을 제공한다. 정리가 끝난 활성 세션만 담으며, 세션 식별자, 모드, 뷰어와 서버의 전송 경로, 시작·종료 시각, 지속 시간, 양 끝의 소켓 상대 주소와 전달 주소, 방향별 최종 누적 바이트 수, 종료 원인을 보여준다. 대기 만료 등 활성 세션이 되지 못한 연결의 종료는 운영 로그에만 남긴다.
- 종료 원인은 정상 EOF, 연결 오류, 관리자 종료, 세션 만료(`session_expired`), 끊긴 연결 감지, 정리 제한 시간 초과, VNC Relay 종료(정상 종료 유예 만료나 유예 중 두 번째 종료 요청으로 강제 정리), 내부 오류로 구분한다. 세션 만료는 ticket의 `sx`에 도달해 활성 세션을 끝낸 경우다. 내부 오류는 Running 중 세션 소유 작업이 버그로 끝났고 기존 종료 원인이 없는 경우다([관리 스펙 2.3절](../specs/management.md#23-최근-종료-목록)). 목록은 메모리에만 두며 보관 최대 개수는 설정 계약에서 정한다. 최대 개수를 넘으면 가장 오래된 항목부터 제거한다. 재시작하면 비어 있다. 장기 이력 검색 기능이 아니며, 종료된 세션 식별자로 상세나 종료를 요청하면 대상 없음으로 응답한다.
- 중계 ID는 인증 비밀이 아니지만 운영 정보로 취급하고, 로그 노출 범위를 제한한다.
- 활성 세션 종료에는 유효한 관리 세션과 UI 확인 절차를 적용한다. 종료 대상은 고유 세션 식별자로 지정한다.
- 관리자 종료 요청은 정리가 끝난 뒤 완료 응답한다. 별도 "처리 중" 응답 상태는 두지 않는다. 응답 시간은 최대 정리 제한 시간 E까지 길어질 수 있다. 응답을 받지 못했을 때 결과를 다시 조회하는 규칙은 관리 스펙을 따른다. 종료 중인 세션은 정리가 끝날 때까지 활성 세션 수에 포함한다.
- 대시보드·관리 API는 VNC Relay 내장 관리자 로그인으로 보호한다. 대시보드 중 로그인 화면만 인증 없이 접근할 수 있다. 상태·메트릭 엔드포인트는 관리 리스너가 아니므로 이 규칙 대상이 아니다. 로그인·관리 세션 만료·로그아웃 동작은 관리 스펙에서 정한다.
- 관리 API는 JSON over HTTP이며 경로 접두사는 `/api/v1/`다. 개별 경로·메서드·오류 본문·로그인 교환은 관리 스펙에서 정한다.
- 관리자 로그인 실패는 계정별·출발지 IP별로 센다. 실패 기준을 넘으면 제한 시간 동안 로그인을 지연하거나 거절한다. 이 응답은 계정 존재 여부를 드러내지 않는다. 제한 중에는 올바른 비밀번호도 거절한다.
- 관리 세션은 유휴 만료 시간과 절대 최대 수명을 가진다. 사용자 행동 요청만 유휴 만료를 연장한다. 대시보드의 자동 폴링 요청은 연장하지 않는다. 절대 최대 수명이 지나면 활동과 관계없이 무효화한다. 자동 요청과 사용자 요청을 구분하는 방식은 관리 API 계약에서 정한다.
- 관리 세션은 VNC Relay 메모리에 보관하며 불투명 식별자 쿠키를 쓴다. 쿠키는 HttpOnly·SameSite=Strict이며 HTTPS에서는 Secure를 붙인다. 평문 HTTP 루프백 관리 리스너에서는 Secure만 뺀다. CSRF 방어는 별도로 유지한다. 프로세스를 재시작하면 이전 관리 세션은 모두 무효이며, 관리자는 다시 로그인해야 한다.
- 관리자 계정은 로컬 CLI로 준비한다. 여러 계정을 준비할 수 있으며, 로그인한 모든 관리자 계정은 같은 권한(조회·활성 세션 종료·동적 설정 변경)을 가진다. 비밀번호는 Argon2id 해시로 저장한다. 계정 준비의 입력·저장·실패 동작은 운영 스펙이 소유하며 웹 계정 생성 기능은 추가하지 않는다.
- 종료 실패, 조회 실패, 연결 없음 상태를 빈 목록과 구분하여 표시한다.
- 대시보드 폴링 주기 P는 설정할 수 있으며 기본값은 2초다. 화면은 VNC Relay 설정의 P를 따르고 마지막 갱신 시각을 표시한다. P는 재시작이 필요한 설정이다. 유효 범위와 조회 제한 시간은 설정 계약에서 정한다.
- SCR-006 로그(`/#/logs`)에서 최근 로그를 확인한다. 수준·사건 이름 필터, 값 검색, 일시 정지 가능한 P 주기 자동 갱신, 세션 상세에서 해당 세션으로 거른 로그 열기, 현재 필터 결과 전체의 JSON Lines 내려받기를 제공한다. 최근 종료 목록의 각 항목에서도 해당 세션으로 거른 로그를 연다.
- SCR-007 메트릭(`/#/metrics`)에서 핵심 지표, 최근 1시간 또는 최근 24시간 추이 차트, 시간 분포, 원인별 수, 프로세스 자원을 P 주기로 갱신해 보여 준다. 추이 기간은 화면에서 고른다. 관리 API `GET /api/v1/metrics`가 같은 값과 추이를 준다. 둘 다 `[metrics] enabled`와 관계없이 로그인한 관리자가 쓴다. 기록이 쌓이기 전, 조회 실패, 읽지 못한 값을 0이나 빈 목록과 구분해 표시한다. 화면 동작은 [화면 스펙](../specs/dashboard.md#scr-007-메트릭)이 정한다.
- SCR-008 접속 출처(`/#/sources`)에서 최근 1시간 또는 최근 24시간의 연결 시도·거절·중단·세션 참여 수를 클라이언트 주소·국가·ASN별 표로 P 주기마다 갱신해 보여 준다. 기간은 화면에서 고른다. 관리 API `GET /api/v1/sources`가 같은 값을 준다. 국가·ASN은 설정한 IP 정보 DB에서 찾으며, DB가 없거나 읽지 못한 상태를 빈 결과와 구분해 표시한다. 사설·루프백 등이 아닌 주소와 ASN에는 ipinfo.io 조회 링크를 두고, 읽은 DB의 출처 표시를 한다. 화면 동작은 [화면 스펙](../specs/dashboard.md#scr-008-접속-출처)이 정한다.
- SCR-008의 주소별 표는 로컬이 아닌 주소에 차단 상태를 보인다. 차단되지 않은 주소에는 [차단], 단일 주소 항목으로 차단된 주소에는 [차단 해제]와 "차단됨" 배지를 둔다. 범위 항목으로 차단된 주소에는 버튼 없이 안내를 보이고 설정에서 해제한다. 차단·해제는 확인 대화상자를 거쳐 설정 편집 API로 `relay.deny.sources`를 바꾸며, 차단하면 그 주소의 열린 세션과 대기 연결이 바로 끊긴다. `management.config_edit = false`이면 버튼을 그리지 않는다. 관리 API `GET /api/v1/sources`가 최상위 `deny_editable`과 주소별 `deny_entries`를 준다. 화면 동작은 [화면 스펙](../specs/dashboard.md#scr-008-접속-출처)이 정한다.
- 브라우저에서 원격 화면을 열거나 조작하는 기능은 제공하지 않는다.
- 대시보드는 별도 빌드 단계 없는 정적 HTML·JS로 만들고 실행파일에 넣어 관리 리스너가 제공한다. Node 빌드 체인과 JS 프레임워크 의존성을 추가하지 않는다. 시각 기준(색·간격·토큰·배치)은 [디자인 기준](../design/DESIGN.md)을 따른다.
- 대시보드는 데스크톱 폭과 모바일 폭, 최신 Chrome·Edge·Firefox·Safari를 지원한다. 두 폭 모두에서 필수 정보와 상세 이동·종료·취소·로그아웃 행동을 쓸 수 있어야 한다. 모바일 폭의 구체 배치(중단점·표 표시 방식)는 디자인 기준이 정한다.
- 대시보드 화면 문구는 한국어와 영어로 제공한다. 저장된 선택이 없으면 브라우저 선호 언어로 자동 선택하고, 한국어·영어가 모두 없으면 영어를 쓴다. 사용자가 상단 막대나 로그인 화면에서 고른 언어는 브라우저에 저장해 자동 선택보다 우선한다. 시각·전송량 형식은 언어와 관계없이 같다. 세부 동작은 [화면 스펙](../specs/dashboard.md#화면-언어)이 정한다.
- 설정 보기 화면을 항상 제공한다. 실행 중 유효 설정과 파일의 반영 상태를 구분해 볼 수 있어야 한다. 인증서·개인키와 접속 ticket 공개 키는 경로만 표시하고 파일 내용은 표시하지 않는다.
- 동적 설정 편집 화면을 제공한다. 편집 기능은 기본으로 꺼져 있으며 설정 키로 켜고 재시작해야 쓸 수 있다. 관리 API의 편집 대상은 38개 키다. 진입점·모드에 속한 키는 그 진입점·모드가 켜져 있을 때만 편집할 수 있다. `relay.deny.sources`는 중계 진입점이 꺼져 있어도 편집할 수 있다. TLS 경로 4개와 접속 ticket 공개 키 파일 경로 2개는 편집에서 제외한다. SCR-005는 편집할 수 있는 ticket 키를 마지막 구역 "접속 ticket"에 둔다. SCR-004·005는 접근 정책 묶음에 차단 목록(`relay.deny.sources`)을 둔다. `session_expired` 표시 문구를 제공한다. 화면 흐름·입력 검증·실패와 복구는 [화면 스펙](../specs/dashboard.md)이 정한다.
- 장기 세션 이력 검색은 초기 범위에 포함하지 않는다.

### FR-07. 설정과 프로세스 수명

- TCP 리스너와 WS·WSS 공유 리스너의 주소·포트, 역할·모드 활성화 여부, 진입점별 출발지 IP 허용 목록, 중계 진입점 공통 출발지 IP 차단 목록, 리스너별 신뢰 프록시, 대상 허용 정책, 연결 수·시간 제한, 관리·상태 리스너를 구성할 수 있어야 한다. 내장 TLS는 유지하며 중계 WS·WSS 앞의 프록시 TLS 종료도 지원한다. 프록시 인증 종료는 전제로 하지 않는다. 관리 리스너는 프록시 TLS 종료 지원에서 제외한다.
- v4에서는 `[relay.ws]`·`[relay.wss]`가 리스너 주소·신뢰 프록시·WSS 인증서를 갖고, 하위 `[relay.{ws,wss}.{viewer,server}]`가 역할별 `enabled`·`allow`·`allowed_origins`를 갖는다. `recent_logs.max_entries`는 최근 로그 보관 개수이며 재시작으로 적용한다. 정확한 키와 이전·롤백은 [설정 계약](../contracts/config-v4.md)을 따른다.
- `[relay.ticket.viewer]`·`[relay.ticket.server]`로 접속 ticket 확인을 역할마다 구성한다. 각 표는 `enabled`·`issuer`·`relay_host`·`public_keys_file`·`max_lifetime_secs`를 가진다. 10개 키 모두 재로드 대상이며 공개 키 파일 경로 2개를 뺀 8개는 편집 대상이다. 기본 꺼짐, 역할별 수명 상한과 서로 다른 공개 키의 검증은 [설정 계약](../contracts/config-v4.md#111-접속-ticket-공개-키-파일-형식)을 따른다.
- 비밀값을 로그나 대시보드에 노출하지 않는다.
- 잘못된 설정은 시작 시 명확한 오류로 거절하며, 보안 설정 누락을 조용히 완화하지 않는다.
- 다음 설정은 시작 실패로 거절한다: 준비된 관리자 계정이 없음, 켠 진입점의 출발지 IP 허용 목록 누락, 루프백이 아닌 주소에 대한 평문 HTTP 관리 리스너 설정. 이미 사용 중인 리스너 주소로 두 번째 프로세스를 시작하는 경우도 시작 실패로 보고한다.
- 출발지 IP 허용 목록 항목은 단일 IP, CIDR, 범위(`a-b`)만 받는다(IPv4·IPv6 모두). 잘못된 표기, 시작이 끝보다 큰 범위, 주소 체계가 섞인 범위는 설정 오류다. 시작이면 시작 실패로, 재로드면 후보 전체 거절로 처리한다.
- `[relay.deny]`의 `sources`로 출발지 IP 차단 목록을 구성한다. 선택 키이며 기본은 `[]`(차단 없음)다. 항목 문법과 오류 처리는 허용 목록과 같다. 차단 항목이 역할이 하나 이상 켜진 WS·WSS 리스너의 `trusted_proxies` 항목과 한 주소라도 겹치면 설정 오류다(시작이면 시작 실패, 재로드·편집이면 후보 전체 거절). `0.0.0.0/0`·`::/0` 차단 항목에는 특별한 경고나 오류가 없다. 이 키는 재로드·편집 대상이다. 교체하면 새 수락·새 업그레이드·새 등록부터 적용하고, 그 주소의 열린 활성 세션과 대기 연결을 바로 끊는다.
- 설정 파일은 TOML이며 `vnc-relay-config` 4.4.0을 따른다. VNC Relay 실행과 관리자 계정 준비는 같은 실행파일의 서로 다른 하위 명령이다. 확정 기준 표의 44개 키를 파일 변경 자동 감지로 재로드한다. 켠 ticket 표의 공개 키 파일도 감시한다. OS 파일 알림을 놓친 변경도 주기 확인으로 감지한다. 이미 통과한 판정·기존 연결·시작한 타이머·설정한 소켓 옵션은 유지한다. 다만 차단 목록의 교체는 그 주소의 열린 연결을 끊는다. 새 값의 적용 경계는 [설정 계약 1.8절](../contracts/config-v4.md#18-재로드-구분)을 따른다.
- 재로드 후보는 실행 중 유효 설정과 비교한다. 재로드 대상이 아닌 값이 실행 중 값과 다르면 후보 전체를 "재시작 필요"로 거절한다. 그 차이가 파일에 남아 있는 동안에는 이후 재로드 대상 변경도 모두 거절한다(급한 인증서 교체와 관리 API 편집 포함). 운영자는 그 값을 되돌리거나 재시작해야 한다.
- 재로드 후보 검증 실패나 재시작이 필요한 변경은 후보 전체를 미적용하고 이전 유효 설정·연결을 유지한다. 리스너·리스너 하위 역할의 `enabled`와 리스너의 `listen`, 계정·관리 로그인 제한·관리 세션 수명·`dashboard.*`·`recent_closed.max_entries`·`recent_logs.max_entries`·`metrics.enabled`·`ip_info.*` 등 재로드 대상이 아닌 변경은 정상 종료·재시작으로 적용한다. 접속 ticket 표의 `enabled`는 재로드 대상이다.
- `[metrics] enabled`로 상태 리스너의 `/metrics`를 켠다. 기본은 꺼짐이며 재시작이 필요하고 편집 대상이 아니다. 관리 API·대시보드의 메트릭은 이 값과 관계없이 동작한다.
- `[ip_info]`의 `country_db`·`asn_db`로 국가·ASN 조회에 쓸 IP 정보 DB 파일을 지정한다. 둘 다 선택이며 같은 파일을 가리켜도 된다. 경로를 바꾸려면 재시작해야 하며 편집 대상이 아니다. 파일 형식과 지원 범위는 [설정 계약 1.12절](../contracts/config-v4.md#112-ip-정보-db-파일-형식)을 따른다. DB 파일을 읽지 못해도 시작·재로드를 거절하지 않는다.
- 설정 조회·편집 관리 API를 제공한다. 편집은 같은 설정 파일의 바뀐 키만 기록하고 나머지 내용의 주석·공백·키 순서·다른 값을 보존한다. 같은 재로드 검증·전체 적용 규칙으로 반영하고 재시작 뒤에도 유지한다. API 형식·충돌과 파일 쓰기 실패는 [관리 API 계약](../contracts/management-api-v1.md)이 정한다.
- 재로드의 자동 감지·원자적 적용·실패 결과·키별 적용 경계는 [운영 스펙](../specs/operations.md)이 정한다. 수동 재로드 API·수동 재로드 CLI는 추가하지 않는다.
- 종료 요청 시 신규 접속을 중지하고, 대기 연결을 해제하며, 활성 세션에 유예 시간을 준 뒤 정리한다.
- 정상 종료 유예 중에도 관리 조회·관리자 로그인·관리자 종료를 처리한다. VNC Relay 상태는 유예 중으로 표시하고 상태 리스너의 준비 확인은 준비 아님이다.
- 유예 중 두 번째 종료 요청을 받으면 남은 유예를 건너뛰고 남은 세션을 즉시 강제 정리한다. 종료 원인은 VNC Relay 종료다.
- 재시작 후 기존 TCP 세션의 복구나 자동 재매칭을 보장하지 않는다.
- 단일 인스턴스로 운영한다. 프로세스 사이에 대기·세션·카운터 상태를 공유하지 않는다.

### FR-08. 운영 정보

- 접속 수락·거절, 대기 등록, 매칭, 연결 실패, 종료를 구조화된 로그로 기록한다. 로그는 JSON Lines다. 한 줄에 사건 하나를 쓰고, 줄마다 JSON 객체 하나를 쓴다. 관리자의 활성 세션 종료 사건 로그에는 수행한 계정명을 기록한다. 평문 WS 활성화와 전체 허용 항목 사용은 시작·재로드 때 경고로 기록한다.
- 설정 편집 성공·거절 사건을 기록한다. 편집 사건에는 수행한 관리자 계정명과 바뀐 키 또는 요청한 키를 남기되 설정 값은 남기지 않는다. 사건·필드의 형식은 [운영 정보 계약](../contracts/ops-info-v2.md)이 정한다.
- ticket을 켠 역할에 같은 역할의 TCP 진입점이 열려 있으면 `ticket_tcp_bypass`, 평문 WS에서 그 역할이 열려 있으면 `ticket_plaintext_ws`를 시작·재로드 때 경고한다. 경고만으로 시작·재로드를 거절하지 않는다. 평문 WS 구간은 믿을 수 있는 망 안에 있어야 한다.
- 접속 ticket 원문(JWS 전체·서명 부분)과 공개 키 파일 내용을 운영 로그·진단·상태 응답·관리 API 응답에 넣지 않는다. 허용 필드는 [운영 정보 계약](../contracts/ops-info-v2.md)을 따른다.
- 세션 식별자, 역할, 모드, 시각, 종료 원인으로 장애를 추적할 수 있어야 한다.
- 화면 데이터, 입력 내용, VNC 인증 데이터, 전체 원시 페이로드를 로그에 기록하지 않는다.
- 프로세스 생존과 리스너 준비 여부를 확인하는 상태 엔드포인트를 관리 리스너와 분리한 상태 리스너에서 제공한다. 기본 바인딩은 루프백이며, 인증 없이 생존·준비 결과만 응답한다. 세션 목록·중계 ID·상대 주소·인증 비밀은 노출하지 않는다.
- `[metrics] enabled = true`이면 같은 상태 리스너가 `GET /metrics`에 [메트릭 계약](../contracts/metrics-v1.md)의 Prometheus 텍스트로 응답한다. 인증은 없다. 운영자의 Prometheus나 OpenTelemetry Collector가 이 주소를 주기적으로 읽는다.
- IP 정보 DB를 읽으면 `ip_db_loaded`를, 읽지 못하면 경고 `ip_db_unavailable`을 시작 때와 파일 변경 때 기록한다. 읽지 못한 DB는 그 정보 없이 운영하며, 실행 중이면 이전 DB를 계속 쓴다.
- 접속 출처 통계는 메모리에만 두고 관리 API로만 제공한다. `/metrics`와 운영 로그에 새 주소 정보를 더하지 않는다.
- 출발지 IP 차단 목록이 거절하거나 끊은 연결은 원인 `ip_denied`로 기록한다. 거절 원인(`stage`는 `accept`·`upgrade`·`register`), 세션 종료 원인, 대기 해제 원인에 이 값이 있다. 설정 오류 코드는 `config_deny_overlaps_proxy`다. 끊은 연결의 요약 사건은 따로 두지 않는다.
- 운영 로그 사건에서 세는 메트릭은 같은 프로세스가 기록한 사건 수와 같아야 한다. 시간 분포는 히스토그램으로 내며, 방향별 전송량은 활성 세션의 쓰기 성공 바이트를 실시간으로 더한다. 프로세스 값은 두 OS에서 읽고, 읽지 못한 값은 0으로 쓰지 않고 뺀다.
- 메트릭 속성은 계약이 정한 고정 값만 쓴다. 중계 ID·세션 식별자·상대 주소·전달 주소·계정명·ticket 값·비밀은 넣지 않는다.
- 활성 세션 상태와 카운터는 메모리에 유지한다. 장기 저장용 데이터베이스는 초기 필수 요소로 두지 않는다.
- 최근 운영 로그 사건을 `recent_logs.max_entries`개까지 기록 순서대로 메모리에 보관한다. 가득 차면 가장 오래된 사건부터 제거한다. `log.output`과 출력 쓰기 성공 여부에 영향받지 않는다. 0이면 보관하지 않으며 재시작하면 비어 있다.
- 소켓 상대 IP인 `peer_ip`는 유지한다. 신뢰 프록시의 전달 주소를 구한 WS·WSS 연결 사건에는 `forwarded_ip`를 제공한다. 리스너와 역할의 구분은 `ops-info` 2.0.0의 의미를 따르며, 접속 ticket 사건·필드·값은 2.1.0을, IP 정보 DB 사건은 2.2.0을, 차단 목록의 원인 값과 설정 오류 코드는 2.3.0을 따른다.

### FR-09. 운영 도움말

- 운영자용 도움말 사이트를 한국어와 영어로 제공한다. 범위는 설치, 빠른 시작, UltraVNC·noVNC 연결 구성, 설정, 대시보드, 접속 ticket, 운영, 문제 해결, 참조다.
- 도움말은 기준 문서가 아니다. 정확한 키·형식·오류 코드는 GitHub의 계약 문서로 연결하고 계약의 표를 복제하지 않는다.
- 기준 시점은 `main`이다. `main`에 push할 때마다 GitHub Pages로 다시 게시한다. 첫 페이지에 최신 Release와 다른 동작을 적는다.
- mdBook으로 만들고 대시보드 디자인 기준에 맞춘 테마를 쓴다. 대시보드 설명에는 실제 화면 캡처를 쓴다.
- 대시보드에는 현재 화면 언어의 도움말을 새 탭에서 여는 링크를 둔다. 대시보드는 도움말 사이트에 요청을 보내지 않는다.
- 사이트에 싣는 제3자 파일의 이름·버전·라이선스·출처를 사이트의 고지 페이지에 적는다. 사이트는 외부 출처의 글꼴·스크립트·그림을 불러오지 않는다.
- 화면 동작은 [도움말 사이트 스펙](../specs/help-site.md)과 [대시보드 화면 스펙](../specs/dashboard.md)이 정한다.

### FR-10. Windows 서비스와 트레이 앱

Windows 서비스·트레이의 수용 기준은 AC-57~59다. 실제 계정·서비스·브라우저·로그인 환경의 수동 확인 범위와 결과는 [Windows 서비스 시험](../how-to/set-up-and-verify.md#windows-서비스-시험)을 따른다.

- Windows 11에서 VNC Relay를 Windows 서비스로 실행할 수 있다. Ubuntu는 수동 실행이다.
- 서비스 설치·해제는 같은 실행파일의 하위 명령 `vnc-relay service install --config <path>`·`vnc-relay service uninstall`이다. 관리자 권한 터미널에서 실행한다. 설치는 등록 전에 설정을 검사한다.
- 서비스 이름은 `vnc-relay` 하나로 고정하며 한 PC에 서비스 하나만 둔다. 서비스는 가상 계정 `NT SERVICE\vnc-relay`로 실행한다. 시작 유형은 자동(지연 시작)이다. 실패 뒤 자동 재시작 같은 복구 동작은 설정하지 않는다.
- 설치 때 `--operator <사용자 또는 그룹>`으로 지정한 서비스 운영자는 관리자 권한 없이 서비스를 시작·중지할 수 있다. 지정하지 않으면 관리자만 할 수 있다. 시작·중지할 때 UAC 확인은 없다.
- 서비스로 실행할 때 로그는 파일로 써야 한다. `log.output = "stdout"`이면 설치와 시작을 거절한다.
- 서비스 중지 요청은 정상 종료 유예 G를 적용한다. Windows 시스템 종료·재시작은 콘솔 창 닫기처럼 G 없이 즉시 강제 정리한다.
- 트레이 앱은 별도 GUI 실행파일 `vnc-relay-tray.exe`다. 알림 영역 아이콘과 메뉴로 서비스 상태를 보여 준다. 메뉴는 상태 줄, 시작, 중지, 대시보드 열기, 로그 파일 위치 열기, 설정 파일 위치 열기, 로그인할 때 시작, 트레이 끝내기다. 다시 시작은 없다. 중지는 확인 없이 바로 보낸다.
- 서비스가 없으면 트레이는 "서비스 없음"을 보여 주고 시작·중지·대시보드 열기를 끈다. 대시보드 주소는 서비스의 설정 파일에서 만든다. 관리 리스너에 인증서가 있으면 `https`, 없으면 `http`다. `0.0.0.0`·`::`는 `127.0.0.1`·`[::1]`로 바꾼다. 메뉴 언어는 Windows 표시 언어가 한국어이면 한국어, 그 밖에는 영어다. 로그인할 때 시작은 기본 꺼짐이며 사용자 Run 레지스트리 값을 쓴다.
- 동작은 [운영 스펙 3.7절](../specs/operations.md#37-windows-서비스-실행)과 [Windows 트레이 앱 스펙](../specs/windows-tray.md)이 정한다. 명령 형식은 [CLI 계약 1.9절](../contracts/cli-v1.md#19-windows-서비스-실행), 결정 이유는 [ADR-0010](../decisions/ADR-0010-windows-service-and-tray.md)을 따른다.

## 7. 보안 및 신뢰 경계

- **중계 ID는 인증 수단이 아니다.** ID를 안다는 이유만으로 접속 권한이 있다고 간주하지 않는다.
- 대시보드·관리 API의 외부 공개는 HTTPS와 VNC Relay 내장 관리자 로그인을 필수로 한다. 관리 리스너는 HTTPS가 원칙이다. 평문 HTTP는 루프백 주소에 바인딩한 경우에만 허용한다. 루프백이 아닌 주소에 평문 HTTP를 설정하면 시작에 실패한다. 기본 바인딩을 루프백으로 두더라도 관리자 로그인을 생략하지 않는다.
- TCP 뷰어·서버 역접속은 진입점별 실제 출발지 IP 허용 목록을 적용한다. TCP 접속 수락 직후, 데이터를 읽기 전에 검사한다. 기존 호환 초기 교환에 임의 인증 필드를 추가하지 않는다. Mode I 대상 허용 정책과 출발지 제한은 별개다.
- 출발지 IP 허용 목록은 TCP 뷰어·TCP 서버·WS 뷰어·WS 서버·WSS 뷰어·WSS 서버마다 따로 둔다. WS·WSS는 수락 때 켠 역할 목록의 합집합 또는 신뢰 프록시 여부를 검사하고, 업그레이드 때 해당 역할 목록을 검사한다. 한 역할의 허용이 다른 역할의 업그레이드를 허용하지 않는다. 켠 진입점의 목록이 없으면 시작에 실패하며, 빈 목록은 모두 거절한다.
- 0.0.0.0/0·::/0 같은 전체 허용 항목을 명시적으로 쓰면 허용하고, 시작·재로드 때 경고를 기록한다. 항목은 단일 IP, CIDR, 범위(`a-b`)이며 IPv4·IPv6 모두 쓸 수 있다. 범위의 시작이 끝보다 크거나 두 주소의 체계가 다르거나 표기가 잘못되면 설정 오류로 처리한다. 목록을 생략한 기본 허용은 하지 않는다. 출발지 IP 허용은 같은 공인 IP를 공유한 개별 사용자를 구분하지 못한다.
- 출발지 IP 차단 목록은 중계 진입점 여섯 곳이 함께 쓰며 허용 목록보다 우선한다. 판정 주소는 클라이언트 주소다. 차단은 수락·업그레이드·초기 교환 뒤 등록에서 거절하고, 목록이 바뀌면 그 주소의 열린 활성 세션과 대기 연결을 끊는다. 관리 리스너와 상태 리스너에는 적용하지 않는다. 차단 항목이 신뢰 프록시 항목과 겹치면 설정 오류다. 차단은 주소 단위이며 같은 공인 IP를 공유한 사용자도 함께 차단된다. 대시보드의 차단·해제는 설정 편집과 같은 경로·권한이며 `management.config_edit = true`이고 로그인한 관리자만 쓴다.
- 관리 세션은 중계 접속 권한이 아니다. 관리 세션 쿠키는 HttpOnly·SameSite=Strict이며 HTTPS에서는 Secure를 붙인다. 평문 HTTP 루프백에서는 Secure만 뺀다. 관리 상태 변경 요청(POST·DELETE·PATCH)에는 CSRF 방어를 적용한다. WS·WSS 중계는 출발지 IP 허용 목록과 별도로 Origin 정책을 검사한다. Origin은 허용 값과 `scheme://host[:port]` 정확 일치로 비교하며 와일드카드는 없다.
- 접속 ticket은 출발지 IP 허용 목록 위에 더하는 선택 확인이다. 외부 발급 쪽이 서명하며 관리 세션과 무관하다. TCP 진입점은 ticket을 확인하지 못한다. 평문 WS에서는 ticket이 노출되므로 그 구간은 믿을 수 있는 망 안에 있어야 한다. 같은 역할의 열린 TCP 진입점과 평문 WS 사용은 경고하며, 출발지 IP 허용 목록은 계속 적용한다.
- 관리 HTTPS와 중계 WSS의 내장 TLS는 유지한다. TLS 1.2 미만 협상을 거절한다. 암호 스위트는 aws-lc-rs의 rustls 기본 목록이며 변경 키가 없다. 중계 WS·WSS 앞의 프록시 TLS 종료도 지원한다. 운영자는 프록시→VNC Relay 구간을 보호해야 한다.
- 전달 헤더는 중계 WS·WSS 리스너의 `trusted_proxies`에 속한 소켓 상대에게서만 신뢰한다. 목록 오류는 주소 위조로 이어질 수 있다. 관리 리스너는 전달 헤더를 무시하며 쿠키 Secure 판단과 로그인 제한의 주소 기준을 바꾸지 않는다.
- 평문 WS 리스너는 기본 비활성이다. 설정에서 명시적으로 켠 경우에만 열고, 켜면 시작 시 경고를 기록한다. 보호된 네트워크인지 판단하는 책임은 운영자에게 있다.
- WSS가 보호하는 범위는 WebSocket 연결 구간이다. 별도의 평문 TCP 구간까지 암호화되는 것으로 설명하지 않는다.
- 중계 측 연결 상한은 중계 리스너가 수락한 연결(TLS·업그레이드 단계 포함)과 Mode I 대상 연결을 센다.
- 관리 리스너·상태 리스너 연결은 중계 측 연결 상한과 별도로 센다. 한쪽이 고갈돼도 다른 쪽 수락을 막아서는 안 된다.
- 대기 수, WebSocket 메시지 크기, 초기 교환·대기·대상 연결 시간을 별도로 제한한다. 초기 요청은 250바이트 고정이다.
- Mode I의 허용 대상은 명시적으로 설정한다. 내부망 접근이 목적일 수 있으므로 사설 IP 전체를 무조건 금지하는 정책으로 대체하지 않는다.
- VNC Relay는 운영 로그를 표준 출력 또는 파일로 출력하고 최근 N개를 메모리에 보관한다. 파일 교체·장기 보관 기간·접근 권한은 운영자 책임이다. 최근 로그는 장기 이력 저장소가 아니다.
- 상태 리스너의 `/metrics`는 인증이 없다. 기본으로 꺼져 있으며, 켜면 연결·세션 수, 처리량, L·Lm 상한, 프로세스 자원, 버전을 읽을 수 있다. 속성에는 고정 값만 쓰며 식별자·주소·계정명·비밀은 넣지 않는다. 상태 리스너를 루프백 밖에 두면 그 주소의 접근 보호는 운영자 책임이다.
- 접속 출처 화면은 클라이언트 IP와 국가·ASN을 로그인한 관리자에게만 보여 준다. VNC Relay는 IP 정보를 찾으려고 외부에 요청하지 않는다. ipinfo.io 조회 링크는 관리자가 누를 때만 브라우저가 새 탭으로 열며, 그때 그 IP나 ASN이 ipinfo.io에 전달된다. 사설·루프백·링크 로컬·공유 주소에는 링크를 두지 않는다.
- 편집 기능을 켜면 VNC Relay를 실행하는 서비스 계정에 설정 파일 쓰기 권한이 필요하다. 같은 디렉터리에서 임시 파일 생성과 설정 파일 교체도 허용해야 한다. 이 권한은 설정을 보는 권한과 구분하며, OS별 권한 안내는 [수동 운영 안내](../how-to/operate-relay.md)에 둔다.
- Windows 서비스는 가상 계정 `NT SERVICE\vnc-relay`로 실행한다. 이 계정이 설정·계정·인증서·개인키·접속 ticket 공개 키 파일을 읽고 로그 파일에 쓸 수 있게 운영자가 파일 권한을 정한다. 서비스 시작·중지 권한은 관리자와 설치 때 지정한 서비스 운영자에게만 준다. 제안: 트레이 앱은 관리 API에 로그인하지 않고, 계정 파일·개인키·접속 ticket 공개 키 파일을 읽지 않는다.

### 보안 시나리오 연결

기능 요구사항과 수용 기준이 이미 다루는 보안 결과는 같은 ID를 쓴다. 아래 표는 다른 결과와 구분해 확인할 보안 기준이다.

| ID | 요구사항 | 관련 스펙 시나리오 |
| --- | --- | --- |
| NFR-01 | 공개 관리 리스너는 평문 HTTP 접속을 수락하지 않는다. | [OPS-014](../specs/operations.md#7-수용-테스트) |
| NFR-02 | 관리 세션 쿠키에 HttpOnly·SameSite=Strict를 붙인다. Secure는 HTTPS에서만 붙인다. | [MGT-017](../specs/management.md#7-수용-테스트) |
| NFR-03 | 평문 WS는 기본으로 열지 않는다. 역할을 켜서 평문 리스너를 열면 시작 경고를 기록한다. | [OPS-016](../specs/operations.md#7-수용-테스트), [WS-024](../specs/websocket.md#7-수용-테스트) |
| NFR-04 | Mode I은 허용되지 않은 대상 주소·포트 또는 최종 IP에 연결하지 않는다. | [RLY-007](../specs/relay.md#7-수용-테스트), [RLY-008](../specs/relay.md#7-수용-테스트) |
| NFR-05 | 스트림의 비밀·인증 데이터·사용자 입력 원문은 운영 로그나 상태 응답에 노출하지 않는다. | [OPS-012](../specs/operations.md#7-수용-테스트) |
| NFR-06 | 상태 리스너의 메트릭 응답에 중계 ID·세션 식별자·주소·계정명·비밀을 넣지 않는다. | [OPS-091](../specs/operations.md#7-수용-테스트) |

## 8. 비기능 요구사항

| ID | 요구사항 | 관련 스펙 시나리오 |
| --- | --- | --- |
| NFR-07 | 중계한 바이트는 입력 순서와 내용을 보존한다. | [OPS-018](../specs/operations.md#7-수용-테스트), [RLY-003](../specs/relay.md#7-수용-테스트), [RLY-017](../specs/relay.md#7-수용-테스트), [WS-028](../specs/websocket.md#7-수용-테스트), [WS-035](../specs/websocket.md#7-수용-테스트) |
| NFR-08 | 서로 다른 세션의 데이터를 섞지 않는다. | [OPS-018](../specs/operations.md#7-수용-테스트), [RLY-012](../specs/relay.md#7-수용-테스트), [RLY-013](../specs/relay.md#7-수용-테스트) |
| NFR-09 | 개별 연결 오류에도 프로세스와 다른 세션을 유지한다. | [RLY-026](../specs/relay.md#7-수용-테스트), [WS-017](../specs/websocket.md#7-수용-테스트) |
| NFR-10 | 설정한 연결 상한을 넘겨 중계 소켓을 수락하거나 생성하지 않는다. | [OPS-023](../specs/operations.md#7-수용-테스트) |
| NFR-11 | 중계 버퍼의 자원 사용이 설정 상한 안에 머문다. | [OPS-017](../specs/operations.md#7-수용-테스트), [WS-011](../specs/websocket.md#7-수용-테스트) |
| NFR-12 | 중계 연결 종료 뒤 소켓과 해당 대기 등록을 회수한다. | [OPS-017](../specs/operations.md#7-수용-테스트), [RLY-025](../specs/relay.md#7-수용-테스트), [RLY-026](../specs/relay.md#7-수용-테스트) |
| NFR-13 | 활성 100세션에서 세션마다 양방향 각 1 Mbit/s로 10분간 중계한다. | [OPS-018](../specs/operations.md#7-수용-테스트) |
| NFR-14 | 중계로 늘어난 지연의 p99가 10 ms 이하다. | [OPS-018](../specs/operations.md#7-수용-테스트) |
| NFR-15 | VNC Relay 프로세스 CPU 사용량은 평균 1코어 이하다. | [OPS-018](../specs/operations.md#7-수용-테스트) |
| NFR-16 | VNC Relay 프로세스 RSS는 256 MiB 이하다. | [OPS-018](../specs/operations.md#7-수용-테스트) |
| NFR-17 | 측정 구간 시작 뒤 VNC Relay 프로세스 RSS 증가는 10% 이하다. | [OPS-018](../specs/operations.md#7-수용-테스트) |
| NFR-18 | 프로토콜 처리·매칭·중계·관리 인터페이스의 책임을 구분한다. | [OPS-022](../specs/operations.md#7-수용-테스트) |
| NFR-19 | Windows 11 x64·Ubuntu 24.04 LTS x64에서 시작·중계·정상 종료를 확인한다. | [OPS-019](../specs/operations.md#7-수용-테스트) |
| NFR-20 | 두 OS에 실행파일·비밀 없는 설정 예시·수동 운영 안내를 제공하여, 별도 서비스 등록·컨테이너 없이 운영할 수 있게 한다. | [OPS-031](../specs/operations.md#7-수용-테스트) |

- **부하 측정 조건(NFR-13~17):** 개발 PC 한 대의 Windows 11 x64와 같은 PC의 WSL2 Ubuntu 24.04 LTS x64에서 루프백으로 접속한다. TCP·WS·WSS 조합마다 측정한다. 부하 동안 데이터 유실과 혼입은 0건이어야 한다(NFR-07·08). 판정 세부는 [운영 스펙 6절](../specs/operations.md#6-비기능호환성출처-수용-조건)을 따른다.
- **운영성:** 시작 실패 보고와 정상 종료는 FR-07, 상태 조회·메트릭 수집·세션별 종료 원인 기록은 FR-08을 따른다.
- **구조 제약:** 불필요한 분산 구조는 도입하지 않는다.
- **플랫폼 판정:** 각 조합의 빌드·실행·종료·호환성 증거 전에는 지원 완료라고 표기하지 않는다. Windows Server는 제외한다.
- **배포 범위:** 로컬 CLI 관리자 계정 준비를 포함한다. Windows 11에는 서비스 설치·해제 하위 명령과 트레이 실행파일을 제공한다(FR-10). Ubuntu의 OS 서비스 등록과 컨테이너 배포는 제외한다.

## 9. 호환성 조사와 독립 구현 원칙

1. 공식 사용 문서와 공개 RFB 명세로 역할·연결 흐름을 정리한다.
2. 사용 권한이 있는 실행 파일과 통제된 테스트 환경에서 초기 통신과 오류 동작을 관찰한다.
3. 메시지 방향·길이·필드·패딩·상태 전이를 별도 명세로 기록하고, 근거와 대상 버전을 함께 남긴다.
4. 명세를 바탕으로 자체 구현한다. 원본 코드를 AI 또는 변환 도구에 넣어 다른 언어로 번역하는 방식도 사용하지 않는다.
5. 실제 UltraVNC Server/Viewer와 검증하여 지원 범위와 차이를 기록한다.

패킷 관찰과 역공학 절차의 허용 여부는 관할법·제품 약관·사용 권한에 따라 별도 검토한다. 독립 구현 가능성이 모든 분석 행위의 법적 허용을 보장하는 것은 아니다.

엄격한 클린룸 인증을 완료했다고 주장하지 않는다. 필요하면 분석자와 구현자 분리 및 법률 검토를 별도 절차로 결정한다.

| ID | 요구사항 | 관련 스펙 시나리오 |
| --- | --- | --- |
| NFR-21 | 고정한 상호운용 대상 버전·배포본 해시·모드와 전송 조합별 검증 결과와 차이를 기록한다. | [OPS-020](../specs/operations.md#7-수용-테스트) |

### 9.1 조사에서 확정할 항목

- 뷰어 및 서버 측 초기 메시지 방향과 형식.
- Mode I 대상 주소·포트 문법과 기본값 처리.
- Mode II ID 형식, 길이, 비교·중복 처리.
- 매칭 전후에 이미 수신된 데이터의 처리 순서.
- 연결 종료·재접속과 대상 버전별 차이.
- WebSocket으로 같은 스트림을 제공할 때 외부 클라이언트가 지켜야 할 계약.

뷰어·서버 초기 메시지, Mode I 대상 문법, Mode II ID, 수신 데이터 순서, 종료·재접속과 대상 버전 차이는 [호환성 검증 기록 3절](../contracts/repeater-compat-record.md#3-관찰-증거)과 [Repeater 초기 교환 계약](../contracts/repeater-handshake-v1.md)을 따른다. 같은 역할 중복 ID는 후발 연결을 거절한다. 외부 WebSocket 클라이언트의 계약은 [WebSocket 중계 계약](../contracts/websocket-relay-v2.md)을 따른다. noVNC 1.7.0은 `Sec-WebSocket-Protocol` 헤더를 보내지 않는다. 해당 클라이언트의 업그레이드 규칙은 같은 계약 1.2절을 따른다.

## 10. 검증 및 수용 기준

아래는 제품의 수용 기준이며 현재 검증 결과가 아니다. 자동 테스트의 최신 커버리지·결과는 [테스트 컨벤션](../conventions/testing.md)에 따라 `cargo xtask scenarios`로 생성하는 `scenario-report.md`와 CI 결과에서 확인한다. 수동 실행 증거는 [검증 기록](../AGENTS.md#검증-기록)에 따른 기록을 참조하며 이 문서에 복제하지 않는다.

| ID | 시나리오 | 수용 기준 | 관련 스펙 시나리오 |
| --- | --- | --- | --- |
| AC-01 | 실제 뷰어의 Mode I 연결 | 허용 대상의 실제 VNC 화면 확인 및 입력 동작. 금지 대상은 연결되지 않음 | [RLY-006](../specs/relay.md#7-수용-테스트), [RLY-007](../specs/relay.md#7-수용-테스트), [RLY-008](../specs/relay.md#7-수용-테스트) |
| AC-02 | 실제 서버/뷰어의 Mode II 연결 | 양쪽 접속 순서를 각각 바꿔도 같은 ID의 원격 제어 세션 성립 | [RLY-010](../specs/relay.md#7-수용-테스트), [RLY-011](../specs/relay.md#7-수용-테스트) |
| AC-03 | ID 분리와 동시 매칭 | 서로 다른 ID는 연결되지 않고, 동시 접속에서도 한 연결은 한 세션에만 할당 | [RLY-012](../specs/relay.md#7-수용-테스트), [RLY-013](../specs/relay.md#7-수용-테스트) |
| AC-04 | 중복 ID·재접속 | 명시한 중복 정책대로 동작하며, 종료 후 재접속이 이전 세션에 섞이지 않음 | [RLY-015](../specs/relay.md#7-수용-테스트), [RLY-016](../specs/relay.md#7-수용-테스트) |
| AC-05 | WS·WSS 경로 | WS와 WSS 각각에서 noVNC 의존성 없이 실제 대상과 왕복 바이트·프레임 경계 독립성을 확인. WSS는 클라이언트부터 VNC Relay까지 TLS 확인. 출발지 IP 제한을 우회하지 못함 | [WS-001](../specs/websocket.md#7-수용-테스트), [WS-002](../specs/websocket.md#7-수용-테스트), [WS-003](../specs/websocket.md#7-수용-테스트), [WS-004](../specs/websocket.md#7-수용-테스트), [WS-005](../specs/websocket.md#7-수용-테스트), [WS-006](../specs/websocket.md#7-수용-테스트), [WS-007](../specs/websocket.md#7-수용-테스트), [WS-009](../specs/websocket.md#7-수용-테스트), [WS-011](../specs/websocket.md#7-수용-테스트), [WS-014](../specs/websocket.md#7-수용-테스트), [WS-018](../specs/websocket.md#7-수용-테스트), [WS-020](../specs/websocket.md#7-수용-테스트), [WS-022](../specs/websocket.md#7-수용-테스트) |
| AC-06 | 스트림 경계와 무결성 | 초기 메시지의 분할·병합 및 후속 데이터 동시 수신에서 바이트 유실·중복 없음 | [RLY-002](../specs/relay.md#7-수용-테스트), [RLY-003](../specs/relay.md#7-수용-테스트), [WS-018](../specs/websocket.md#7-수용-테스트) |
| AC-07 | 오류와 자원 정리 | 불완전 초기 교환, 대기 시간 초과, 연결 거절, 양쪽 종료 후 관련 소켓·대기 등록 회수 | [OPS-006](../specs/operations.md#7-수용-테스트), [RLY-005](../specs/relay.md#7-수용-테스트), [RLY-009](../specs/relay.md#7-수용-테스트), [RLY-019](../specs/relay.md#7-수용-테스트), [RLY-020](../specs/relay.md#7-수용-테스트), [WS-016](../specs/websocket.md#7-수용-테스트), [WS-017](../specs/websocket.md#7-수용-테스트) |
| AC-08 | 느린 수신자와 연결 제한 | 메모리가 설정된 버퍼·연결 상한 안에서 유지되고 기존의 다른 세션은 계속 동작 | [OPS-004](../specs/operations.md#7-수용-테스트), [OPS-005](../specs/operations.md#7-수용-테스트), [OPS-017](../specs/operations.md#7-수용-테스트), [RLY-018](../specs/relay.md#7-수용-테스트), [WS-011](../specs/websocket.md#7-수용-테스트) |
| AC-09 | 대시보드 | 실제 대기·매칭·종료 변화가 폴링 주기와 요청 처리 시간을 고려한 다음 갱신에 반영되고 전송 카운터 의미가 일치 | [DASH-001](../specs/dashboard.md#7-수용-테스트), [DASH-005](../specs/dashboard.md#7-수용-테스트), [DASH-006](../specs/dashboard.md#7-수용-테스트), [DASH-007](../specs/dashboard.md#7-수용-테스트), [DASH-016](../specs/dashboard.md#7-수용-테스트), [MGT-001](../specs/management.md#7-수용-테스트), [MGT-002](../specs/management.md#7-수용-테스트), [MGT-003](../specs/management.md#7-수용-테스트), [MGT-005](../specs/management.md#7-수용-테스트), [MGT-006](../specs/management.md#7-수용-테스트), [MGT-007](../specs/management.md#7-수용-테스트), [MGT-016](../specs/management.md#7-수용-테스트) |
| AC-10 | 관리자 로그인·종료·접근 통제 | 내장 로그인·관리 세션 만료·로그아웃·CSRF 방어 확인. 비인가 요청 거절, 승인된 종료는 선택 세션에만 적용 | [DASH-010](../specs/dashboard.md#7-수용-테스트), [DASH-011](../specs/dashboard.md#7-수용-테스트), [DASH-014](../specs/dashboard.md#7-수용-테스트), [DASH-017](../specs/dashboard.md#7-수용-테스트), [DASH-018](../specs/dashboard.md#7-수용-테스트), [DASH-019](../specs/dashboard.md#7-수용-테스트), [MGT-008](../specs/management.md#7-수용-테스트), [MGT-009](../specs/management.md#7-수용-테스트), [MGT-010](../specs/management.md#7-수용-테스트), [MGT-011](../specs/management.md#7-수용-테스트), [MGT-014](../specs/management.md#7-수용-테스트), [MGT-017](../specs/management.md#7-수용-테스트), [MGT-018](../specs/management.md#7-수용-테스트), [MGT-019](../specs/management.md#7-수용-테스트), [MGT-020](../specs/management.md#7-수용-테스트), [MGT-021](../specs/management.md#7-수용-테스트) |
| AC-11 | 종료·재시작 | 종료 유예 정책대로 자원 정리. 재시작 후 리스너와 신규 접속 정상 동작 | [OPS-003](../specs/operations.md#7-수용-테스트), [OPS-007](../specs/operations.md#7-수용-테스트), [OPS-008](../specs/operations.md#7-수용-테스트), [OPS-009](../specs/operations.md#7-수용-테스트), [OPS-010](../specs/operations.md#7-수용-테스트) |
| AC-12 | 소스·의존성 출처 | 원본 코드 복사·번역 없음에 대한 검토 기록과 사용 의존성의 라이선스 목록 확보 | [OPS-021](../specs/operations.md#7-수용-테스트) |
| AC-13 | 자동 부분 재로드 | v4의 44개 대상 키와 인증서·개인키·접속 ticket 공개 키 파일 교체를 감지해 후보 전체를 적용. 기존 연결·판정·타이머·소켓 옵션·ticket 사용 기록은 유지(차단 목록 교체는 그 주소의 열린 연결을 끊음). 새 검사부터 역할 목록·신뢰 프록시·ticket 설정을 적용 | [OPS-024](../specs/operations.md#7-수용-테스트), [OPS-025](../specs/operations.md#7-수용-테스트), [OPS-026](../specs/operations.md#7-수용-테스트), [OPS-027](../specs/operations.md#7-수용-테스트), [OPS-047](../specs/operations.md#7-수용-테스트), [OPS-048](../specs/operations.md#7-수용-테스트), [OPS-049](../specs/operations.md#7-수용-테스트), [OPS-050](../specs/operations.md#7-수용-테스트), [OPS-051](../specs/operations.md#7-수용-테스트), [OPS-052](../specs/operations.md#7-수용-테스트), [OPS-053](../specs/operations.md#7-수용-테스트), [OPS-054](../specs/operations.md#7-수용-테스트), [OPS-055](../specs/operations.md#7-수용-테스트), [OPS-056](../specs/operations.md#7-수용-테스트), [OPS-057](../specs/operations.md#7-수용-테스트), [OPS-058](../specs/operations.md#7-수용-테스트), [OPS-059](../specs/operations.md#7-수용-테스트), [OPS-063](../specs/operations.md#7-수용-테스트), [OPS-064](../specs/operations.md#7-수용-테스트), [OPS-067](../specs/operations.md#7-수용-테스트), [OPS-072](../specs/operations.md#7-수용-테스트), [OPS-101](../specs/operations.md#7-수용-테스트), [WS-022](../specs/websocket.md#7-수용-테스트), [WS-046](../specs/websocket.md#7-수용-테스트) |
| AC-14 | 로컬 관리자 계정 준비·배포 | 두 OS 실행파일에서 비밀번호 숨김·해시 저장·실패 시 기존 정보 유지. 설정 예시·수동 안내로 서비스 등록·컨테이너 없이 실행 검증 | [OPS-029](../specs/operations.md#7-수용-테스트), [OPS-030](../specs/operations.md#7-수용-테스트), [OPS-031](../specs/operations.md#7-수용-테스트) |
| AC-15 | 중계 출발지 IP 경계 | 여섯 진입점의 역할별 목록을 적용. TCP는 수락 때, WS·WSS는 합집합 수락 뒤 역할 목록으로 업그레이드 때 판정. 누락은 시작 실패, 빈 목록은 거절, 전체 허용은 경고 | [OPS-037](../specs/operations.md#7-수용-테스트), [OPS-038](../specs/operations.md#7-수용-테스트), [OPS-065](../specs/operations.md#7-수용-테스트), [RLY-023](../specs/relay.md#7-수용-테스트), [RLY-024](../specs/relay.md#7-수용-테스트), [WS-030](../specs/websocket.md#7-수용-테스트) |
| AC-16 | WS·WSS 접근 경계 | 평문 WS는 기본 비활성. 켜면 경고. 신뢰 프록시가 아니며 켠 역할 목록 합집합에도 없는 소켓 상대는 TLS·HTTP 전에 종료. 합집합만 통과한 주소는 다른 역할의 업그레이드를 우회하지 못함 | [WS-023](../specs/websocket.md#7-수용-테스트), [WS-024](../specs/websocket.md#7-수용-테스트), [WS-030](../specs/websocket.md#7-수용-테스트) |
| AC-17 | noVNC 외부 상호운용 | 고정 버전 noVNC `repeaterID`로 WS·WSS Mode II 매칭(TCP 서버 선접속·후접속)과 RFB 연결 완료. 제품은 noVNC에 의존하지 않음 | [WS-025](../specs/websocket.md#7-수용-테스트) |
| AC-18 | 연결 상한 분리 | 중계 측 상한과 관리·상태 상한이 서로의 수락을 막지 않음 | [OPS-033](../specs/operations.md#7-수용-테스트) |
| AC-19 | 최근 종료 목록 | 종료 원인·종료 시각·방향별 최종 바이트 표시, 최대 개수 초과 시 오래된 항목 제거, 재시작 후 비어 있음 | [DASH-020](../specs/dashboard.md#7-수용-테스트), [MGT-023](../specs/management.md#7-수용-테스트), [MGT-024](../specs/management.md#7-수용-테스트) |
| AC-20 | 관리자 로그인 실패 제한 | 계정별·출발지별 실패 기준 초과 시 지연·거절, 제한 중 올바른 비밀번호도 거절, 계정 존재 여부 미노출 | [MGT-022](../specs/management.md#7-수용-테스트) |
| AC-21 | 관리 세션 수명 | 자동 폴링은 유휴 만료를 연장하지 않음, 절대 수명 경과 시 무효화, 기존 중계 유지 | [MGT-025](../specs/management.md#7-수용-테스트) |
| AC-22 | 관리 전송 보안 | 평문 HTTP 관리 리스너는 루프백에서만 열림, TLS 1.2 미만 협상 거절 | [OPS-034](../specs/operations.md#7-수용-테스트), [OPS-036](../specs/operations.md#7-수용-테스트) |
| AC-23 | 상태 리스너 | 기본 루프백의 별도 리스너에서 인증 없이 생존·준비만 응답 | [OPS-032](../specs/operations.md#7-수용-테스트) |
| AC-24 | 재로드 비교 기준 | 재시작이 필요한 차이가 남은 동안 이후 재로드 대상 변경(IP·인증서 포함)도 거절, 되돌리면 적용 | [OPS-035](../specs/operations.md#7-수용-테스트) |
| AC-25 | 관리자 계정 구성 | 계정이 없으면 시작 실패, 여러 계정이 같은 권한으로 로그인, 관리자 종료 로그에 수행 계정명 | [OPS-001](../specs/operations.md#7-수용-테스트), [OPS-011](../specs/operations.md#7-수용-테스트), [OPS-029](../specs/operations.md#7-수용-테스트) |
| AC-26 | 끊긴 연결 감지 | 응답 없는 대기·활성 연결을 K·Kw 안에 회수, 살아 있는 유휴 연결 유지 | [RLY-025](../specs/relay.md#7-수용-테스트), [RLY-026](../specs/relay.md#7-수용-테스트), [RLY-027](../specs/relay.md#7-수용-테스트), [WS-026](../specs/websocket.md#7-수용-테스트) |
| AC-27 | 연결 수·상한 사용량 표시 | 초기 교환 중·Mode I 대상 연결 중 연결 수와 L·Lm 사용량(현재 수/상한)이 실제와 일치 | [DASH-021](../specs/dashboard.md#7-수용-테스트), [MGT-026](../specs/management.md#7-수용-테스트) |
| AC-28 | 폴링 주기 설정 | 설정한 P와 기본 2초로 각각 조회 | [DASH-022](../specs/dashboard.md#7-수용-테스트) |
| AC-29 | 단일 인스턴스 | 같은 리스너 주소의 두 번째 프로세스는 시작 실패, 기존 프로세스 영향 없음 | [OPS-039](../specs/operations.md#7-수용-테스트) |
| AC-30 | 관리 세션 재시작 무효 | 재시작 전 관리 세션 쿠키는 모두 거절되고 다시 로그인해야 함 | [MGT-027](../specs/management.md#7-수용-테스트) |
| AC-31 | 화면 폭·브라우저 | 데스크톱·모바일 폭과 최신 Chrome·Edge·Firefox·Safari에서 필수 정보와 상세·종료·취소·로그인·로그아웃 행동 사용 가능 | [DASH-023](../specs/dashboard.md#7-수용-테스트) |
| AC-32 | IP 허용 목록 표기 | 단일 IP·CIDR·범위를 IPv4·IPv6에서 경계까지 정확히 판정, 잘못된 표기는 시작 실패·재로드 거절 | [OPS-040](../specs/operations.md#7-수용-테스트) |
| AC-33 | Origin 정확 일치 | 스킴·호스트·포트가 모두 같은 Origin만 업그레이드 | [WS-027](../specs/websocket.md#7-수용-테스트) |
| AC-34 | 파일 감지 보조 | OS 알림을 놓친 변경도 주기 확인으로 감지 | [OPS-041](../specs/operations.md#7-수용-테스트) |
| AC-35 | 종료 유예 중 동작 | 유예 중 관리 조회·로그인·종료 처리, 두 번째 종료 요청 시 즉시 강제 정리, Windows 콘솔 창 닫기 시 즉시 강제 정리 | [OPS-042](../specs/operations.md#7-수용-테스트), [OPS-043](../specs/operations.md#7-수용-테스트), [OPS-044](../specs/operations.md#7-수용-테스트) |
| AC-36 | 대시보드 언어 | 브라우저 선호 언어에 따라 한국어·영어 자동 선택(둘 다 없으면 영어), 직접 고른 언어가 즉시 적용되고 다시 열어도 유지, 시각·전송량 형식은 같음 | [DASH-024](../specs/dashboard.md#7-수용-테스트), [DASH-025](../specs/dashboard.md#7-수용-테스트) |
| AC-37 | 로그 파일 교체 | 운영자가 로그 파일을 교체하면 알림 즉시 또는 주기 확인 간격 안에 같은 경로를 다시 열어 이어 씀, 다시 열기 실패 시 이전 파일에 계속 쓰고 원인 알림 | [OPS-045](../specs/operations.md#7-수용-테스트) |
| AC-38 | 설정 보기 | 편집 기능의 켜짐 여부와 관계없이 인증한 관리자가 실행 중 모든 유효 설정과 파일 반영 상태를 조회. 인증서·개인키는 경로만 표시 | [DASH-029](../specs/dashboard.md#7-수용-테스트), [DASH-030](../specs/dashboard.md#7-수용-테스트), [DASH-031](../specs/dashboard.md#7-수용-테스트), [DASH-032](../specs/dashboard.md#7-수용-테스트), [DASH-033](../specs/dashboard.md#7-수용-테스트), [DASH-034](../specs/dashboard.md#7-수용-테스트), [MGT-028](../specs/management.md#7-수용-테스트) |
| AC-39 | 동적 설정 편집 성공 | 허용된 편집을 같은 설정 파일에 기록하고 같은 재로드 규칙으로 한 번 적용. 바뀐 키 밖의 주석·공백·키 순서·다른 값을 보존. 실제 변경이 없으면 파일을 쓰지 않음 | [DASH-039](../specs/dashboard.md#7-수용-테스트), [DASH-052](../specs/dashboard.md#7-수용-테스트), [MGT-031](../specs/management.md#7-수용-테스트), [MGT-039](../specs/management.md#7-수용-테스트), [MGT-041](../specs/management.md#7-수용-테스트), [OPS-060](../specs/operations.md#7-수용-테스트) |
| AC-40 | 설정 편집 거절 | 인증·CSRF·기능 켜짐·편집 대상·파일 버전·검증·쓰기 실패를 계약대로 구분해 거절. 거절한 편집은 파일과 실행 값에 적용하지 않음 | [DASH-036](../specs/dashboard.md#7-수용-테스트), [DASH-040](../specs/dashboard.md#7-수용-테스트), [DASH-041](../specs/dashboard.md#7-수용-테스트), [DASH-043](../specs/dashboard.md#7-수용-테스트), [DASH-044](../specs/dashboard.md#7-수용-테스트), [MGT-029](../specs/management.md#7-수용-테스트), [MGT-030](../specs/management.md#7-수용-테스트), [MGT-032](../specs/management.md#7-수용-테스트), [MGT-033](../specs/management.md#7-수용-테스트), [MGT-034](../specs/management.md#7-수용-테스트), [MGT-035](../specs/management.md#7-수용-테스트), [MGT-036](../specs/management.md#7-수용-테스트), [MGT-037](../specs/management.md#7-수용-테스트), [MGT-038](../specs/management.md#7-수용-테스트), [OPS-061](../specs/operations.md#7-수용-테스트) |
| AC-41 | 설정 조회·편집 복구 | 조회 실패·충돌·편집 불가·쓰기 실패를 해소한 뒤 명시적으로 재조회하거나 재시도. 결과 불명 때 자동 재전송하지 않고 설정 보기로 결과 확인 | [DASH-042](../specs/dashboard.md#7-수용-테스트), [DASH-045](../specs/dashboard.md#7-수용-테스트), [DASH-046](../specs/dashboard.md#7-수용-테스트), [DASH-047](../specs/dashboard.md#7-수용-테스트), [DASH-049](../specs/dashboard.md#7-수용-테스트), [MGT-040](../specs/management.md#7-수용-테스트), [MGT-043](../specs/management.md#7-수용-테스트), [MGT-044](../specs/management.md#7-수용-테스트), [MGT-045](../specs/management.md#7-수용-테스트), [OPS-062](../specs/operations.md#7-수용-테스트) |
| AC-42 | 설정 편집 추적 | 편집 성공·거절 사건에 수행 계정명과 바뀐 키 또는 요청한 키를 기록하고 설정 값은 기록하지 않음 | [MGT-030](../specs/management.md#7-수용-테스트), [MGT-031](../specs/management.md#7-수용-테스트), [MGT-033](../specs/management.md#7-수용-테스트), [MGT-034](../specs/management.md#7-수용-테스트), [MGT-035](../specs/management.md#7-수용-테스트), [MGT-036](../specs/management.md#7-수용-테스트), [MGT-038](../specs/management.md#7-수용-테스트), [OPS-060](../specs/operations.md#7-수용-테스트), [OPS-061](../specs/operations.md#7-수용-테스트) |
| AC-43 | 설정 화면 접근성·언어 | 설정 보기·동적 설정 편집을 두 화면 폭과 한국어·영어로 사용. 키보드 이동·진단 초점·관리 세션 만료·미저장 이탈을 화면 스펙대로 처리 | [DASH-050](../specs/dashboard.md#7-수용-테스트), [DASH-051](../specs/dashboard.md#7-수용-테스트), [DASH-053](../specs/dashboard.md#7-수용-테스트) |
| AC-44 | WS·WSS 서버 역할 | 공유 리스너의 `/relay/server`로 Mode II 서버가 접속. TCP·WS·WSS 뷰어와 양쪽 접속 순서에서 양방향 바이트 보존. 꺼진 역할·다른 경로는 404. 역할별 IP·Origin·중복 ID 규칙 유지. | [RLY-028](../specs/relay.md#7-수용-테스트), [WS-028](../specs/websocket.md#7-수용-테스트), [WS-029](../specs/websocket.md#7-수용-테스트), [WS-030](../specs/websocket.md#7-수용-테스트), [WS-031](../specs/websocket.md#7-수용-테스트) |
| AC-45 | 프록시 클라이언트 주소 | 오른쪽 첫 비신뢰 전달 주소로 허용 판정·로그·API 표시. 헤더 누락·오류·모든 요소가 신뢰 프록시인 체인은 400이며 등록·`forwarded_ip` 없음. 비신뢰 상대의 헤더는 무시. 프록시 TLS 종료로 뷰어·서버 매칭. | [MGT-051](../specs/management.md#7-수용-테스트), [WS-032](../specs/websocket.md#7-수용-테스트), [WS-033](../specs/websocket.md#7-수용-테스트), [WS-034](../specs/websocket.md#7-수용-테스트), [WS-035](../specs/websocket.md#7-수용-테스트), [WS-036](../specs/websocket.md#7-수용-테스트) |
| AC-46 | 최근 로그 화면 | 최근 N개 보관·필터·값 검색·P 주기 갱신과 일시 정지·세션 로그 열기·필터 결과 전체 JSON Lines 내려받기. 자동 폴링은 유휴 만료를 연장하지 않음. 비활성·빈 목록·조회 실패·만료·두 폭·두 언어·키보드 상태 구분. | [DASH-054](../specs/dashboard.md#7-수용-테스트), [DASH-055](../specs/dashboard.md#7-수용-테스트), [DASH-056](../specs/dashboard.md#7-수용-테스트), [DASH-057](../specs/dashboard.md#7-수용-테스트), [DASH-059](../specs/dashboard.md#7-수용-테스트), [DASH-060](../specs/dashboard.md#7-수용-테스트), [DASH-061](../specs/dashboard.md#7-수용-테스트), [DASH-063](../specs/dashboard.md#7-수용-테스트), [MGT-046](../specs/management.md#7-수용-테스트), [MGT-047](../specs/management.md#7-수용-테스트), [MGT-048](../specs/management.md#7-수용-테스트), [MGT-049](../specs/management.md#7-수용-테스트), [MGT-050](../specs/management.md#7-수용-테스트), [OPS-068](../specs/operations.md#7-수용-테스트) |
| AC-47 | 설정 v4 이전 | 리스너·역할 표의 필수 키와 형식 검사. v3 표는 시작 실패. 이전 뒤 뷰어 동작 유지. ops-info 2.0.0의 리스너 이름과 역할 생략 규칙 준수. | [OPS-065](../specs/operations.md#7-수용-테스트), [OPS-066](../specs/operations.md#7-수용-테스트), [OPS-069](../specs/operations.md#7-수용-테스트) |
| AC-48 | 양쪽 전송 경로와 전달 주소 | 세션·최근 종료 목록에서 서버 전송 경로를 제공. 소켓 주소와 전달 주소를 구분해 표시. | [DASH-062](../specs/dashboard.md#7-수용-테스트), [DASH-066](../specs/dashboard.md#7-수용-테스트), [MGT-051](../specs/management.md#7-수용-테스트) |
| AC-49 | 접속 ticket 업그레이드 | ticket을 켜지 않은 역할은 기존 판정을 유지. 켠 역할은 유효한 ticket만 101로 수락. 없음·무효·만료·기동 전 발급·재사용은 101 전 HTTP 401로 거절. | [WS-037](../specs/websocket.md#7-수용-테스트), [WS-038](../specs/websocket.md#7-수용-테스트), [WS-039](../specs/websocket.md#7-수용-테스트), [WS-040](../specs/websocket.md#7-수용-테스트), [WS-041](../specs/websocket.md#7-수용-테스트), [WS-042](../specs/websocket.md#7-수용-테스트), [WS-043](../specs/websocket.md#7-수용-테스트), [WS-044](../specs/websocket.md#7-수용-테스트), [WS-045](../specs/websocket.md#7-수용-테스트), [WS-046](../specs/websocket.md#7-수용-테스트) |
| AC-50 | ticket 중계 ID와 세션 만료 | ticket 연결은 `rid`와 같은 중계 ID로만 등록·매칭. 뷰어 Mode I는 거절. `sx`가 있으면 그 시각에 끝내고 활성 세션의 종료 원인은 `session_expired`. | [RLY-029](../specs/relay.md#7-수용-테스트), [RLY-030](../specs/relay.md#7-수용-테스트), [RLY-031](../specs/relay.md#7-수용-테스트), [RLY-032](../specs/relay.md#7-수용-테스트) |
| AC-51 | ticket 설정·운영 경계 | 필수 키·범위·공개 키 파일·역할별 키 분리 검사. 열린 TCP·평문 WS 경고. 44개 재로드·38개 편집. ticket 원문과 공개 키 파일 내용 비노출. | [OPS-070](../specs/operations.md#7-수용-테스트), [OPS-071](../specs/operations.md#7-수용-테스트), [OPS-072](../specs/operations.md#7-수용-테스트), [OPS-073](../specs/operations.md#7-수용-테스트) |
| AC-52 | ticket 관리 API | 최근 종료 목록에 `session_expired` 제공. ticket 키 10개 조회. 경로 2개를 뺀 8개 편집과 역할별 편집 조건 적용. | [MGT-052](../specs/management.md#7-수용-테스트), [MGT-053](../specs/management.md#7-수용-테스트) |
| AC-53 | 도움말 사이트 | 두 언어의 책이 같은 장 구성. 자동 언어 선택·같은 장 언어 전환·두 언어 검색·목차·키보드·코드 복사·없는 페이지·고지. 외부 요청과 깨진 링크가 없고, 320px 폭과 200% 확대에서 페이지 가로 스크롤이 없음. | [HELP-001](../specs/help-site.md#7-수용-테스트), [HELP-002](../specs/help-site.md#7-수용-테스트), [HELP-003](../specs/help-site.md#7-수용-테스트), [HELP-004](../specs/help-site.md#7-수용-테스트), [HELP-005](../specs/help-site.md#7-수용-테스트), [HELP-006](../specs/help-site.md#7-수용-테스트), [HELP-007](../specs/help-site.md#7-수용-테스트), [HELP-008](../specs/help-site.md#7-수용-테스트), [HELP-009](../specs/help-site.md#7-수용-테스트), [HELP-010](../specs/help-site.md#7-수용-테스트), [HELP-011](../specs/help-site.md#7-수용-테스트), [HELP-012](../specs/help-site.md#7-수용-테스트), [HELP-014](../specs/help-site.md#7-수용-테스트), [HELP-015](../specs/help-site.md#7-수용-테스트), [HELP-016](../specs/help-site.md#7-수용-테스트), [HELP-017](../specs/help-site.md#7-수용-테스트), [HELP-018](../specs/help-site.md#7-수용-테스트) |
| AC-54 | 대시보드 도움말 링크 | 모든 화면에서 현재 화면 언어의 도움말 첫 페이지를 새 탭으로 연다. 대시보드는 도움말 사이트에 요청하지 않음. | [DASH-064](../specs/dashboard.md#7-수용-테스트) |
| AC-55 | 도움말 게시 | `main` push 뒤 Pages 워크플로가 고정한 mdBook으로 빌드·검사하고 게시. 게시 주소가 언어 선택 화면(HLP-002)을 응답하고 저장소 About의 웹사이트가 그 주소. | [HELP-002](../specs/help-site.md#7-수용-테스트) |
| AC-56 | 대기·최근 종료 목록 정보 | 대기 항목에 전송 경로·소켓 상대 주소·전달 주소를 제공. 최근 종료 항목과 관리자 종료 응답의 `closed_session`에 지속 시간·양 끝의 소켓 상대 주소·전달 주소를 제공. 대시보드는 두 목록에 이 값을 표시하고, 최근 종료 항목에서 그 세션으로 거른 로그를 연다. | [DASH-065](../specs/dashboard.md#7-수용-테스트), [DASH-066](../specs/dashboard.md#7-수용-테스트), [MGT-054](../specs/management.md#7-수용-테스트), [MGT-055](../specs/management.md#7-수용-테스트) |
| AC-57 | Windows 서비스 설치·해제 | 관리자 권한 터미널에서 설정 검사를 통과한 설정으로 설치하면 서비스 `vnc-relay` 하나를 가상 계정·자동(지연 시작)·복구 동작 없음으로 등록하고, 지정한 서비스 운영자에게 시작·중지 권한을 준다. 관리자 권한 없음·같은 이름 있음·설정 오류·`log.output = "stdout"`·없는 서비스 운영자는 등록하지 않는다. 해제는 중지된 서비스만 지우고 파일은 남긴다. `service run`을 터미널에서 실행하거나 Ubuntu에서 `service`를 쓰면 사용법 오류다. | [OPS-074](../specs/operations.md#7-수용-테스트), [OPS-075](../specs/operations.md#7-수용-테스트), [OPS-080](../specs/operations.md#7-수용-테스트), [OPS-081](../specs/operations.md#7-수용-테스트) |
| AC-58 | Windows 서비스 실행과 종료 | 준비됨 뒤에만 실행 중으로 보고하고 중계·관리 기능이 동작한다. 중지 요청은 G를 적용한 정상 종료다. 시작 실패는 실행 중으로 보고하지 않고 CLI 종료 코드를 서비스 종료 코드로 남긴다. 시스템 종료·재시작은 G 없이 즉시 강제 정리하고 종료 기록을 남긴다. 서비스 운영자와 관리자만 시작·중지할 수 있다. | [OPS-076](../specs/operations.md#7-수용-테스트), [OPS-077](../specs/operations.md#7-수용-테스트), [OPS-078](../specs/operations.md#7-수용-테스트), [OPS-079](../specs/operations.md#7-수용-테스트) |
| AC-59 | Windows 트레이 앱 | 콘솔 창 없이 알림 영역에 사용자 세션마다 하나만 뜬다. 서비스 상태를 표시하고 시작·중지·대시보드 열기·로그와 설정 파일 위치 열기·로그인할 때 시작·트레이 끝내기가 동작한다. 서비스가 없으면 서비스 없음을 표시하고 관련 항목을 끈다. 메뉴 언어는 Windows 표시 언어를 따른다. 트레이를 끝내도 서비스는 그대로다. | [TRAY-001](../specs/windows-tray.md#7-수용-테스트), [TRAY-002](../specs/windows-tray.md#7-수용-테스트), [TRAY-003](../specs/windows-tray.md#7-수용-테스트), [TRAY-004](../specs/windows-tray.md#7-수용-테스트), [TRAY-005](../specs/windows-tray.md#7-수용-테스트), [TRAY-006](../specs/windows-tray.md#7-수용-테스트), [TRAY-007](../specs/windows-tray.md#7-수용-테스트), [TRAY-008](../specs/windows-tray.md#7-수용-테스트), [TRAY-009](../specs/windows-tray.md#7-수용-테스트), [TRAY-010](../specs/windows-tray.md#7-수용-테스트), [TRAY-011](../specs/windows-tray.md#7-수용-테스트), [TRAY-012](../specs/windows-tray.md#7-수용-테스트), [TRAY-013](../specs/windows-tray.md#7-수용-테스트) |
| AC-60 | 메트릭 엔드포인트 | `[metrics] enabled = false`(기본)이면 `/metrics`는 404다. 켜면 상태 리스너가 인증 없이 Prometheus 텍스트 0.0.4로 응답한다. 사건에서 세는 값이 같은 프로세스의 운영 로그 사건 수와 같다. 초기 교환·대기·세션·Mode I 대상 연결 히스토그램, 방향별 전송량, WebSocket ping 시간 초과, 프로세스 값을 두 OS에서 낸다. 읽지 못한 프로세스 값은 0으로 쓰지 않는다. 응답에 중계 ID·세션 식별자·주소·계정명·ticket 값이 없다. 값을 바꾸면 재시작이 필요하다. | [OPS-082](../specs/operations.md#7-수용-테스트), [OPS-083](../specs/operations.md#7-수용-테스트), [OPS-084](../specs/operations.md#7-수용-테스트), [OPS-085](../specs/operations.md#7-수용-테스트), [OPS-086](../specs/operations.md#7-수용-테스트), [OPS-087](../specs/operations.md#7-수용-테스트), [OPS-088](../specs/operations.md#7-수용-테스트), [OPS-089](../specs/operations.md#7-수용-테스트), [OPS-090](../specs/operations.md#7-수용-테스트), [OPS-091](../specs/operations.md#7-수용-테스트), [OPS-092](../specs/operations.md#7-수용-테스트), [OPS-093](../specs/operations.md#7-수용-테스트), [OPS-094](../specs/operations.md#7-수용-테스트) |
| AC-61 | 메트릭 관리 API | 로그인한 관리자만 `GET /api/v1/metrics`로 같은 값과 최근 1시간 또는 최근 24시간 추이를 받는다. `history_window`로 추이를 고르고 `history_after`로 새 점만 받으며, 잘못된 값은 400이다. `[metrics] enabled`와 관계없이 응답하며, 읽지 못한 프로세스 값은 0이 아니라 확인 불가로 구분한다. | [MGT-056](../specs/management.md#7-수용-테스트), [MGT-057](../specs/management.md#7-수용-테스트), [MGT-058](../specs/management.md#7-수용-테스트), [MGT-059](../specs/management.md#7-수용-테스트), [MGT-060](../specs/management.md#7-수용-테스트), [MGT-061](../specs/management.md#7-수용-테스트) |
| AC-62 | 메트릭 화면 | SCR-007이 핵심 지표, 고른 기간(최근 1시간·최근 24시간)의 추이 차트, 시간 분포, 원인별 표, 프로세스 자원을 P 주기로 갱신해 데스크톱·모바일 폭과 한국어·영어로 보여 준다. 상단 막대에서 들어가며, 기록이 쌓이기 전·조회 실패·확인 불가 값을 0이나 빈 목록과 구분한다. | [DASH-068](../specs/dashboard.md#7-수용-테스트), [DASH-069](../specs/dashboard.md#7-수용-테스트), [DASH-070](../specs/dashboard.md#7-수용-테스트), [DASH-071](../specs/dashboard.md#7-수용-테스트), [DASH-072](../specs/dashboard.md#7-수용-테스트), [DASH-073](../specs/dashboard.md#7-수용-테스트), [DASH-074](../specs/dashboard.md#7-수용-테스트), [DASH-075](../specs/dashboard.md#7-수용-테스트), [DASH-078](../specs/dashboard.md#7-수용-테스트), [DASH-079](../specs/dashboard.md#7-수용-테스트), [DASH-080](../specs/dashboard.md#7-수용-테스트), [DASH-081](../specs/dashboard.md#7-수용-테스트) |
| AC-63 | IP 정보 DB | `[ip_info]`에 경로를 적으면 DB-IP Lite·IPinfo Lite·MaxMind GeoLite 형식의 국가·ASN DB를 읽고 `ip_db_loaded`를 기록한다. 없거나 읽을 수 없거나 형식이 틀린 파일은 경고 `ip_db_unavailable`을 남기고 그 정보 없이 시작한다. 실행 중 파일을 바꾸면 다시 읽고, 실패하면 이전 DB를 유지한다. 경로 변경은 재시작이 필요하다. | [MGT-063](../specs/management.md#7-수용-테스트), [OPS-095](../specs/operations.md#7-수용-테스트), [OPS-096](../specs/operations.md#7-수용-테스트), [OPS-097](../specs/operations.md#7-수용-테스트) |
| AC-64 | 접속 출처 관리 API | 로그인한 관리자만 `GET /api/v1/sources`로 최근 1시간 또는 최근 24시간의 클라이언트 주소·국가·ASN별 시도·거절·중단·세션 참여 수와 DB 상태를 받는다. 관리·상태 리스너 연결은 세지 않는다. 100,000개를 넘은 오래된 사건은 버리고 그 사실을 알린다. 재시작하면 비어 있다. | [MGT-062](../specs/management.md#7-수용-테스트), [MGT-063](../specs/management.md#7-수용-테스트), [MGT-064](../specs/management.md#7-수용-테스트), [OPS-098](../specs/operations.md#7-수용-테스트), [OPS-099](../specs/operations.md#7-수용-테스트) |
| AC-65 | 접속 출처 화면 | SCR-008이 상단 막대에서 들어가며 고른 기간의 요약과 주소·국가·ASN 표를 P 주기로 갱신해 데스크톱·모바일 폭과 한국어·영어로 보여 준다. 로컬이 아닌 주소와 ASN에는 ipinfo.io 링크를 새 탭으로 두고, DB 없음·DB 읽기 실패·사건 없음·조회 실패를 구분한다. 읽은 DB의 출처 표시를 한다. | [DASH-082](../specs/dashboard.md#7-수용-테스트), [DASH-083](../specs/dashboard.md#7-수용-테스트), [DASH-084](../specs/dashboard.md#7-수용-테스트), [DASH-085](../specs/dashboard.md#7-수용-테스트), [DASH-086](../specs/dashboard.md#7-수용-테스트), [DASH-087](../specs/dashboard.md#7-수용-테스트), [DASH-088](../specs/dashboard.md#7-수용-테스트) |
| AC-66 | 중계 차단 판정과 끊기 | 차단 목록의 주소는 허용 목록에 있어도 여섯 진입점에서 거절된다. TCP·WS·WSS 수락, WS·WSS 업그레이드(HTTP 403, ticket 소비 없음), 초기 교환 뒤 등록에서 원인 `ip_denied`로 거절한다. 신뢰 프록시를 거친 WS·WSS는 전달 주소로 판정한다. 차단 목록이 바뀌면 그 주소의 열린 활성 세션과 대기 연결을 바로 끊고(종료·대기 해제 원인 `ip_denied`, WS·WSS close 4014) 다른 주소의 연결은 유지한다. 관리·상태 리스너에는 적용하지 않는다. | [OPS-101](../specs/operations.md#7-수용-테스트), [RLY-033](../specs/relay.md#7-수용-테스트), [RLY-034](../specs/relay.md#7-수용-테스트), [WS-047](../specs/websocket.md#7-수용-테스트), [WS-048](../specs/websocket.md#7-수용-테스트) |
| AC-67 | 차단 목록 설정 검사·재로드·편집 | `relay.deny.sources`의 문법 오류와 신뢰 프록시 겹침은 시작 실패·재로드 거절·`400 config_invalid`로 처리한다. 빈 목록은 차단하지 않는다. 키는 재로드 대상 44개와 편집 대상 38개에 들며 중계 진입점이 꺼져 있어도 편집할 수 있다. 편집은 같은 재로드 규칙으로 한 번 적용한다. | [DASH-091](../specs/dashboard.md#7-수용-테스트), [MGT-066](../specs/management.md#7-수용-테스트), [OPS-100](../specs/operations.md#7-수용-테스트), [OPS-101](../specs/operations.md#7-수용-테스트) |
| AC-68 | 차단 화면 | SCR-008 주소별 표가 `deny_entries`에 따라 [차단], [차단 해제], "차단됨" 배지, 범위 항목 안내를 구분해 보인다. 차단·해제는 확인 대화상자를 거쳐 설정 편집 경로로 반영하고, 실패와 결과 불명을 기존 설정 편집 규칙대로 처리한다. `management.config_edit`가 꺼져 있으면 버튼이 없다. SCR-004·005에서 차단 목록을 편집할 수 있다. | [DASH-089](../specs/dashboard.md#7-수용-테스트), [DASH-090](../specs/dashboard.md#7-수용-테스트), [DASH-091](../specs/dashboard.md#7-수용-테스트), [MGT-065](../specs/management.md#7-수용-테스트) |

AC-55에서 HELP-002는 게시 주소가 제공해야 할 언어 선택 화면의 동작만 확인한다. 워크플로 실행·게시 주소·저장소 About의 대조는 [도움말 게시 how-to 4절](../how-to/publish-help.md#4-검증)에서 별도로 확인한다.

외부 WebSocket 뷰어의 화면 렌더링 자체는 수용 범위가 아니다. 대신 WebSocket 프록시의 바이트 전달 계약을 실제 대상과 검증한다. noVNC 검증(AC-17)의 수용 판정은 WS·WSS Mode II의 매칭 성립과 noVNC의 RFB 연결 완료 관찰이다. noVNC 화면 렌더링은 VNC Relay의 수용 기준이 아니다. TCP 기반 UltraVNC 호환성은 실제 화면·입력까지 별도로 확인한다.

자동 회귀 검증은 매칭 경쟁, 스트림 경계, 정책 우회, 자원 회수 등 소비자에게 영향을 주는 동작을 중심으로 둔다. 문구나 내부 구현 구조를 고정하는 검증으로 대체하지 않는다.

## 11. 구현 순서 제안

| 단계 | 산출물 | 완료 조건 |
| --- | --- | --- |
| 1. 호환 계약 확정 | 대상 버전 목록, 통신 관찰 기록, 초기 프로토콜 명세 | Mode I·II 초기 흐름을 추정 없이 설명 가능 |
| 2. TCP Repeater | Mode I·II, 매칭, 중계, 연결 제한·종료 | AC-01~04 및 관련 AC-06~07·AC-15·AC-18·AC-26 통과. AC-08은 5단계 성능 측정에서 확인한다 |
| 3. WS·WSS 진입점 | 외부 클라이언트 계약, 바이너리 스트림 중계, VNC Relay 내장 TLS와 출발지 IP 검증 | WS·WSS 각각 AC-05·AC-16~17·AC-33 및 WebSocket 관련 경계·종료 검증 통과 |
| 4. 관리 기능 | 로컬 CLI 계정 준비, 내장 로그인·관리 세션, 관리 API·대시보드 | AC-09~10·AC-14의 계정 준비 검증·AC-19~22·AC-25·AC-27~28·AC-30~31·AC-36 통과 |
| 5. 운영·배포 검증 | 자동 부분 재로드, 실행파일·설정 예시·수동 안내, 성능 측정, 호환성·라이선스 기록 | AC-08(TCP 부분)·AC-11~14·AC-23~24·AC-29·AC-32·AC-34~35와 전체 수용 기준 충족 |
| 6. 설정 보기·동적 설정 편집 | 시안·이름·문구, 부분 재로드, 조회·편집 API, 운영 사건, 화면과 운영 안내 | AC-38~43과 AC-13 통과 |
| 7. 접속 ticket | 역할별 선택 확인, 중계 ID 대조·세션 만료, 설정 검증·재로드·관리 API, 시나리오와 계약 테스트 | AC-49~52와 AC-13 충족 |
| 8. 운영 도움말 | 도움말 원본(ko·en), 테마·검색·언어 전환, 빌드·검사 명령, Pages 워크플로, 대시보드 도움말 링크 | AC-53~55 충족 |
| 9. Windows 서비스·트레이 | `service` 하위 명령과 서비스 실행 경로, 트레이 실행파일, 코드 지도·모듈 설계, 배포 묶음과 운영 안내·도움말 | AC-57~59 충족 |
| 10. 메트릭 | 메트릭 계약, 사건 기반 집계·직접 기록·프로세스 값, `/metrics`, 관리 API, SCR-007 시안·구현, 코드 지도·모듈 설계, 운영 안내·도움말 | AC-60~62 충족 |
| 11. 접속 출처 | IP 정보 DB 설정·읽기·변경 감지, 사건 기반 주소·국가·ASN 집계, 관리 API, SCR-008 시안·구현, ADR·모듈 설계, 운영 안내·도움말 | AC-63~65 충족 |
| 12. 출발지 IP 차단 목록 | 설정 `[relay.deny]`의 검사·재로드·편집, 여섯 진입점의 판정과 교체 직후 끊기, 관리 API 필드, SCR-008·SCR-004·005 화면, ADR-0013, 운영 안내·도움말 | AC-66~68과 AC-13 충족 |

단계별 산출물은 전체 제품의 완료를 의미하지 않는다. 전체 범위의 수용 기준 충족을 제품 완료 조건으로 한다.

## 12. 미확정 결정과 주요 위험

| 항목 | 현재 제약 / 미확정 사항과 담당 |
| --- | --- |
| 지원 플랫폼 | Windows 11 x64·Ubuntu 24.04 LTS x64의 빌드·실행·종료·호환성 증거로 지원 범위를 판정한다. Ubuntu 자동 시험은 Ubuntu 쪽 호환성 증거로 인정한다. 실제 UltraVNC·noVNC 조합과 지원 차이는 [호환성 검증 기록](../contracts/repeater-compat-record.md) 6절을 따른다 |
| UltraVNC 버전 | 버전·배포본 해시는 [호환성 검증 기록](../contracts/repeater-compat-record.md)에 고정한다. Repeater Ubuntu 버전은 고정 범위 밖이다. Windows의 공식 표기와 파일 버전 차이, 관찰 설정, 모드·전송 조합과 Repeater 1.6.0.0과의 차이도 같은 기록을 따른다. 버전을 바꾸면 새 증거가 필요하다 |
| 파일 감지·OS 동작 | 편집기 공유 모드·디렉터리 삭제·주소 재사용의 OS별 관찰은 미확정이다. 플랫폼별 제약은 [파일 변경 감지 모듈 설계](../architectures/file-watch.md)를 따른다. 담당은 프로젝트 요구사항·운영 결정 담당자다 |
| 끊긴 연결 점유 | 감지 시간 K·Kw가 지나기 전까지 응답 없는 대기 연결이 같은 ID를 점유할 수 있다. 기본값은 설정 계약을 따른다. 그동안 같은 ID·역할로 다시 접속한 끝점은 후발 거절된다. 대상 버전 관찰은 [호환성 검증 기록](../contracts/repeater-compat-record.md) 3.5절을 따른다 |
| 라이선스 고지 | 저작권자는 `vnc-relay contributors`, 적용 연도는 `2026`이다. 루트 [`LICENSE`](../../LICENSE)가 MIT 라이선스를 부여한다. 이 PRD는 라이선스 부여 문서가 아니다 |
| 호환 명세 불완전 | 공개 사용 문서는 완결된 wire 명세가 아니므로 실행 관찰과 상호운용 검증으로 보완한다 |
| ID 도용·세션 탈취 | ID는 인증이 아니다. TCP는 소켓 상대 IP, WS·WSS는 역할별 클라이언트 주소 제한을 적용한다. 문제가 있는 주소는 공통 차단 목록으로 막고 열린 연결을 끊는다. 신뢰 프록시 설정 오류로 전달 주소를 위조할 수 있다. 허용 IP 내부의 개별 사용자 구분은 보장하지 않는다 |
| 공개 프록시 악용·프록시 구간 노출 | Mode I 최종 대상 제한과 진입점 경계를 적용한다. 프록시 TLS 종료는 중계 WS·WSS만 지원한다. 운영자가 프록시→VNC Relay 구간과 신뢰 프록시 목록을 관리해야 한다 |
| RFB 확장 불일치 | 중계 성공과 양 끝점의 기능 호환을 구분하여 지원 범위를 문서화한다 |
| 라이선스 고지 충돌 | 공식 웹페이지와 현행 소스의 고지가 다르다. 원본 코드는 재사용하지 않으며 필요하면 해당 배포본과 권리자에게 확인한다 |
| 도움말과 제품의 차이 | 도움말은 `main`의 동작을 설명한다. 빌드 때 링크를 검사하고, Release마다 [릴리스 how-to](../how-to/release.md)에 따라 설치 예시의 버전을 맞춘다 |
| Windows 서비스·트레이 | 미결정은 트레이 문구([TRAY-TBD-001](../specs/windows-tray.md#8-미결정-사항)), 시스템 종료 때의 시간 한도([OPS-TBD-014](../specs/operations.md#8-미결정-사항)), `service run` 이름·새 오류 코드·서비스 표시 이름의 채택([CLI 계약 6절](../contracts/cli-v1.md#6-초안을-확정하기-전에-해결할-사항))이다. 담당은 프로젝트 요구사항·운영 결정 담당자다. 아이콘은 대시보드 브랜드 표식과 같은 그림 하나를 모든 상태에 쓴다. Windows 표시 언어는 레지스트리로 읽는다. OPS-TBD-013의 서비스 중지 중 두 번째 중지 요청은 SCM이 1061로 거절하므로 서비스에는 전달되지 않는다. 파일 ACL 제한은 운영자 책임이다. 수동 시험 범위·결과는 [Windows 서비스 시험](../how-to/set-up-and-verify.md#windows-서비스-시험), 구현 판단은 [ADR-0010 6절](../decisions/ADR-0010-windows-service-and-tray.md#6-결과), 라이선스 검토 근거는 [ADR-0010 7절](../decisions/ADR-0010-windows-service-and-tray.md#7-검증)을 따른다 |
| 메트릭 노출 | `/metrics`는 인증이 없어 상태 리스너에 닿는 누구나 연결 수·처리량·버전을 읽을 수 있다. 기본 꺼짐·루프백 권장·고정 속성 값으로 줄인다. 루프백 밖에 둘 때의 접근 보호는 운영자 책임이다. 메트릭 이름·버킷 경계·추이 계열은 [메트릭 계약](../contracts/metrics-v1.md)이 정하며, 바꾸면 계약 버전 규칙을 따른다 |
| IP 정보 DB | 국가·ASN은 DB 제공자의 추정이며 정확도를 보장하지 않는다. 프록시·VPN·이동통신 주소는 실제 위치와 다를 수 있다. 운영자가 DB를 내려받고 제공자의 라이선스를 지킨다. DB-IP Lite는 CC BY 4.0, IPinfo Lite·MaxMind GeoLite는 CC BY-SA 4.0이며 화면은 읽은 DB의 출처를 표시한다. MaxMind GeoLite 약관은 새 판이 나오면 30일 안에 옛 판을 지우라고 요구한다. 갱신 주기와 보관은 운영자 책임이다. 제공자가 형식을 바꾸면 `ip_db_unavailable`로 드러난다 |

## 13. 참고 자료

아래 링크는 프로토콜·기능·라이선스 판단을 위한 참고 자료이며 코드 재사용 허가나 법률 의견을 대신하지 않는다.

- [RFB 공개 명세 — RFC 6143](https://www.rfc-editor.org/rfc/rfc6143): 기본 RFB 통신 명세. UltraVNC Repeater 확장 전체를 규정하지 않는다.
- [UltraVNC Repeater 공식 문서](https://uvnc.com/addons/repeater.html): Mode I·II의 사용·설정 설명. 페이지 하단에는 BSD 라이선스가 기재되어 있다.
- [UltraVNC Repeater 연결 구조](https://uvnc.com/pchelpware/sc/repeater.html): 양쪽 외부 연결 및 ID 사용 예시. 오래된 설명은 대상 버전으로 재확인한다.
- [UltraVNC Repeater 현행 소스의 고지](https://github.com/ultravnc/UltraVNC/blob/main/repeater/repeater.cpp): 조회 시 헤더는 `GPL-3.0-or-later`, 프로그램 출력은 GPLv2-or-later로 표기되어 공식 웹페이지와 차이가 있다. 본 프로젝트의 구현 코드로 재사용하지 않는다.
- [GNU GPL FAQ — 언어 번역](https://www.gnu.org/licenses/gpl-faq.html#TranslateCode): 언어 변경만으로 파생저작물 문제가 사라지지 않는다는 설명.
- [GNU GPL FAQ — 별개 프로그램과 결합](https://www.gnu.org/licenses/gpl-faq.html#MereAggregation): 프로그램 결합의 판단에 관한 설명.
- [MaxMind DB 파일 형식 명세](https://maxmind.github.io/MaxMind-DB/): 세 제공자가 쓰는 MMDB 2.x 형식.
- [DB-IP Lite 무료 DB](https://db-ip.com/db/lite.php), [IPinfo Lite](https://ipinfo.io/lite), [MaxMind GeoLite 약관](https://www.maxmind.com/en/geolite/eula): IP 정보 DB의 내려받기·라이선스·출처 표시 조건.

## 14. 관련 스펙과 추적

중계·WS·WSS·관리·대시보드·운영 스펙과 도움말 사이트 스펙은 Active다. Windows 트레이 앱 스펙은 Draft이며 문구는 미결정이다. 문서의 채택과 구현·테스트 완료는 구분한다.

Mode I·II 및 TCP·WS·WSS의 지원 조합은 모두 검증 대상이다. 각 스펙의 규칙 ID는 기존 FR ID를 세부 동작으로 나누어 추적하며 상위 요구사항 ID를 대체하지 않는다. 접속 ticket은 AC-49~52, 운영 도움말은 AC-53~55, 목록 정보는 AC-56, Windows 서비스·트레이는 AC-57~59, 메트릭은 AC-60~62, 접속 출처는 AC-63~65, 출발지 IP 차단 목록은 AC-66~68의 각 행에서 스펙 시나리오로 연결한다.

자동 테스트의 현재 결과는 `cargo xtask scenarios`의 `scenario-report.md`와 CI에서 확인한다([테스트 컨벤션](../conventions/testing.md)). 도움말 게시 확인은 [도움말 게시 how-to 4절](../how-to/publish-help.md#4-검증), Windows 서비스·트레이 수동 확인은 [Windows 서비스 시험](../how-to/set-up-and-verify.md#windows-서비스-시험)을 따른다.

미결정 사항은 각 스펙의 8절에서 담당 주체·제약·확정 위치를 관리한다. 테스트 결과와 실행 증거는 [검증 기록](../AGENTS.md#검증-기록)에 따른 커버리지·결과 보고서에서 관리하며, 이 PRD와 스펙의 수용 테스트 표에는 복제하지 않는다.

## 15. 변경 이력

| 버전 | 날짜 | 변경 | 근거 |
| --- | --- | --- | --- |
| 0.20 | 2026-12-15 | 문서 상태를 Active로 바꾸고 요구사항과 스펙 시나리오를 양방향으로 연결했다. 트레이 세부 수용 기준 AC-59와 기존 미확정 사항은 채택하지 않았다. | 사용자 상태 결정, [확정 기준](#확정-기준), [스펙 목록](../specs/README.md) |
