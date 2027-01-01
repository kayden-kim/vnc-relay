---
name: verify-management
description: 관리자 로그인과 계정·출발지별 실패 제한, 비밀번호 작업 슬롯, 관리 세션 갱신·재시작·로그아웃, 운영 조회·자동 폴링, CSRF 거절과 관리자 종료의 모델을 검사한다. 인증 처리와 해당 API를 바꾸거나 호출 순서에 따른 오류를 조사할 때 사용한다.
---

# 관리 로그인과 명령 수락

검사 중인 작업은 슬롯을 유지하고(SlotHeld), 제한 중 로그인은 거절한다(Lockout). 유휴 기한은 절대 기한을 넘지 않고(AbsoluteBound), 종료 접수 시 세션이 살아 있어야 하며(LiveAcceptance), 성공 응답에는 종료 결과가 필요하다(Completion). 깨지면 작업 수 상한을 넘거나 만료된 요청이 세션을 끊고 잘못된 성공을 보고할 수 있다.

저장소 루트에서 `uv run --script scripts/formal_tlc.py management`를 실행한다. Java 11 이상과 uv가 필요하다. 첫 실행은 SHA-256을 확인한 TLC 1.7.4를 사용한다. 기본 모델과 각 `fault:` 변형의 예상 위반을 검사한다. 0은 통과, 1은 검사 실패, 2는 대상 파일 변경이다. 성공과 실패 모두 `statechart` 스킬로 `.work/tmp/verification/management/` 아래 각 결과의 모델과 설정을 읽는다.

## 코드와 전이

검증 원본은 `tests/formal/management/`에 있다.

- 모델·설정: [`Management.tla`](../../../tests/formal/management/model/Management.tla), [`Management.cfg`](../../../tests/formal/management/model/Management.cfg), [`Access.cfg`](../../../tests/formal/management/model/Access.cfg), [`Limits.cfg`](../../../tests/formal/management/model/Limits.cfg)
- 실행 명세 [`manifest.json`](../../../tests/formal/management/manifest.json), 코드 대조 기록 [`coverage.json`](../../../tests/formal/management/coverage.json), 제품 코드 변형 [`scratch.json`](../../../tests/formal/management/scratch.json)
- [입력 변경과 재사용](../../../docs/how-to/set-up-and-verify.md#상태-전이-검사)

`just formal --subsystem management`로 강제 실행하고 `just formal-sync --subsystem management`로 동기화 커밋 이후의 코드를 대조한다. 코드 대조 기록의 `covers`는 이 문서의 전이 설명과 함께 관리한다. 코드와 대조한 뒤에만 `sync_commit`을 갱신한다.

| 파일 | 함수 | 대응·원자성 |
| --- | --- | --- |
| `crates/adapters/src/management_http/session_api.rs` | `answer, check_in_slot, get_session, delete_session, csrf_header, poll_flag` | Submit·Disconnect·FinishJob: 요청과 별도 작업이 슬롯을 소유한다. AuthorizeCall → CheckHeader → 본문 확인 뒤 ApplyCommand. 조회는 ReadCall로 간다. |
| `crates/adapters/src/management_http/query_api.rs` | `answer` | ReadCall: 성공한 사용자 조회만 연장한다. |
| `crates/adapters/src/management_http/logs_api.rs` | `answer` | ReadCall: 자동 조회는 연장하지 않는다. |
| `crates/adapters/src/management_http/metrics_api.rs` | `answer` | ReadCall: 자동 조회는 연장하지 않는다. |
| `crates/adapters/src/management_http/sources_api.rs` | `answer` | ReadCall: 자동 조회는 연장하지 않는다. |
| `crates/adapters/src/management_http/config_api.rs` | `answer` | ReadCall은 GET 성공만 다룬다. |
| `crates/app/src/management.rs` | `AdminAuth::new` | Restart: 새 프로세스의 관리 세션 표는 비어 있다. |
| `crates/app/src/management/login.rs` | `login` | Attempt·LoginResult·FirstFailure·SecondFailure·CorrectAttempt는 암호 확인 이후 상태 잠금 한 번이다. 성공 시 제출한 기존 토큰을 지우고 새 토큰을 넣는다. |
| `crates/domain/src/login_limit.rs` | `count_failure, settle, check, record_failure` | 두 키를 같은 시각에 검사한다. 창 안의 실패가 F를 넘을 때 잠금을 시작한다. |
| `crates/domain/src/admin_session.rs` | `Table::remove, Table::prune, is_live, extend_idle` | Tick과 구별해 단조 시각으로 Live와 Extend를 계산한다. |
| `crates/app/src/management/session.rs` | `authorize, check_csrf, logout, touch, accept` | 인증은 잠금 안에서, CSRF는 읽어 둔 세션과 비교한다. EndToken과 Accept는 같은 잠금으로 직렬화한다. 명령이 거절되면 갱신하지 않는다. |
| `crates/adapters/src/management_http/terminate_api.rs` | `answer` | 본문 대기 후 Accept에서 재검사한다. |
| `crates/app/src/management/terminate.rs` | `request_terminate, complete` | 시작·합류·대상 없음은 접수 결과, Notify와 Reply는 별도다. 닫힌 채널의 결과 없음은 실패다. |

## 검사 범위와 결함 판독

- `Management.cfg`: 계정·출발지 각 하나, F=1, 창과 잠금 2틱, 로그인 0~2틱, 시계 0~6틱, 유휴 2·절대 3틱. 한 토큰으로 인증한 뒤 종료를 접수하기 전에 로그아웃·재로그인·만료가 끼어들 수 있다. 슬롯 1개는 별도 경로다.
- `Access.cfg`: 처음 유효한 관리 세션 두 개, 선택적 재시작 한 번, 로그인 최대 한 번, 보호 요청 한 번과 로그아웃 뒤 추가 조회 한 번. 다른 작업이 동시에 표를 바꾸지 않는 구간이다. 조회는 공통 인증 분기와 성공 후 사용자 활동 처리만 본다. 자동/사용자 조회는 시각 1, 유휴 기한 2, 절대 기한 3으로 구분한다. 경로마다 다른 응답 본문·헤더 파싱, 실제 중계 엔진, 암호 계산과 토큰 생성은 검사하지 않는다.
- `Limits.cfg`: 계정 두 개와 소켓 출발지 두 개. 0틱과 0~2틱에 실패한 뒤 두 번째 실패부터 잠금 종료까지 올바른 자격으로 한 번 시도한다. F=1, 창·잠금 길이 2틱이다. 실제 시간이나 모든 임계값에 대한 증명이 아니다.

| 시나리오·속성 | 결함을 넣으면 관찰되는 일 |
| --- | --- |
| MGT-014 `CsrfBeforeEffect` | 누락 또는 불일치한 CSRF를 통과시켜 로그아웃·종료 본문 처리로 넘어간다. 거절할 때 두 세션과 종료 상태가 그대로여야 한다. |
| MGT-020 `LogoutIsolation` | 한 세션의 로그아웃이 다른 토큰도 지운다. |
| MGT-017·018 `ReplacesPrior`, `SameRefusal` | 재로그인 후 이전 세션도 남거나, 없는 계정과 암호 오류를 다른 결과로 노출한다. |
| MGT-027·021 `FreshProcess`, `ProtectedRead` | 재시작한 뒤 과거 세션이 남거나 유효한 세션 없이 운영 데이터를 읽는다. |
| MGT-025 `PollLeavesIdle` | 자동 조회가 유휴 기한을 연장해 관리자가 자리를 떠나도 로그인이 유지된다. |
| MGT-022 `FailureWindow`, `BothKeys` | 첫 실패에 잠그거나 창 경계의 실패를 남긴다. 계정만 또는 출발지만 잠겼는데도 접속을 허용한다. |

## 판정과 갱신

`uv run --script scripts/formal_tlc.py management --scratch`는 격리된 사본에서 `accept`의 `.filter(|session| session.is_live(mono))`를 지운다. 인증·CSRF 검사 후 유휴 기한에 도달해도 명령을 실행하므로 `expiry_after_authorization_prevents_command_execution`이 실패해야 한다. 복원한 뒤에는 같은 시험이 통과해야 한다. 별도로 모델의 `expired_accept`에서 로그인 → 인증·CSRF 통과 → 본문 대기 중 만료 → 종료 접수 순으로 `LiveAcceptance`가 깨져야 한다.

같은 명령은 `scratch.json`의 CSRF 누락, 다른 세션까지 삭제, 이전 토큰 유지, 창 경계 포함, 출발지 제한 누락도 각각 독립된 변경으로 검사한다. 지정 시험 하나만 실패하고 원복 후 통과해야 한다. `--scratch`가 모든 모델 변형을 제품에 넣는 것은 아니다.

정상 모델이 실패하면 `tlc.log`의 첫 위반까지 위 표의 함수와 잠금 경계를 따라간다. 가능한 순서면 실제 코드의 회귀 시험으로 재현해 보고한다. 불가능하면 이를 막는 코드 근거를 찾아 전이를 고친다. 변형을 놓치면 통과도 신뢰하지 않는다. 규칙을 약하게 만들지 않는다. 변경 파일뿐 아니라 새 호출자·상태 소유자도 확인하고 전이·표·고장·사본을 함께 맞춘다. 새 커밋의 코드와 일치함을 확인하고 다시 검사한 뒤에만 동기화 커밋을 갱신한다.
