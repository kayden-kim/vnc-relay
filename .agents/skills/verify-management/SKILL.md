---
name: verify-management
description: 관리 로그인 제한, 비밀번호 작업 슬롯, 세션 만료·로그아웃과 관리자 종료 관련 코드 변경이나 순서에 따른 오류를 확인할 때 사용한다.
---

# 관리 로그인과 명령 수락

검사 중인 작업은 슬롯을 유지하고(SlotHeld), 제한 중 로그인은 거절한다(Lockout). 유휴 기한은 절대 기한을 넘지 않고(AbsoluteBound), 종료 접수 시 세션이 살아 있어야 하며(LiveAcceptance), 성공 응답에는 종료 결과가 필요하다(Completion). 깨지면 작업 수 상한을 넘거나 만료된 요청이 세션을 끊고 잘못된 성공을 보고할 수 있다.

저장소 루트에서 `uv run --script .agents/skills/check.py management`를 실행한다. Java 11 이상과 uv가 필요하다. 첫 실행은 SHA-256을 확인한 TLC 1.7.4를 사용한다. 기본 모델과 각 `fault:` 변형의 예상 위반을 검사한다. 0은 통과, 1은 검사 실패, 2는 대상 파일 변경이다. 성공과 실패 모두 `statechart` 스킬로 `.work/tmp/verification/management/` 아래 각 결과의 모델과 설정을 읽는다.

## 코드와 전이

동기화 커밋: `0bf36bc6690fe98990b5b790ddd092fdd546f582`

| 파일 | 함수 | 대응·원자성 |
| --- | --- | --- |
| `crates/adapters/src/management_http/session_api.rs` | `answer, check_in_slot, get_session` | Submit·Disconnect·FinishJob: 요청과 별도 작업이 슬롯을 소유한다. Authorize와 Check 뒤 본문을 기다린다. 자동 조회는 Touch하지 않는다. |
| `crates/app/src/management/login.rs` | `login` | Attempt: 검증 결과를 받은 뒤 상태 잠금 안에서 제한과 신규 등록을 판단한다. 이전 토큰 교체는 EndToken이다. |
| `crates/domain/src/login_limit.rs` | `count_failure, settle` | Attempt에서 창 안 두 번째 실패가 잠금을 시작한다. |
| `crates/domain/src/admin_session.rs` | `is_live, extend_idle` | Tick과 구별해 단조 시각으로 Live와 Extend를 계산한다. |
| `crates/app/src/management/session.rs` | `authorize, logout, touch, accept` | EndToken과 Accept는 같은 잠금으로 직렬화한다. 명령이 거절되면 갱신하지 않는다. |
| `crates/adapters/src/management_http/terminate_api.rs` | `answer` | 본문 대기 후 Accept에서 재검사한다. |
| `crates/app/src/management/terminate.rs` | `request_terminate, complete` | 시작·합류·대상 없음은 접수 결과, Notify와 Reply는 별도다. 닫힌 채널의 결과 없음은 실패다. |

한 계정·한 출발지의 같은 임계값 1, 창과 잠금 2틱, 로그인 시각 0~2, 시각 0~6, 유휴 2·절대 3틱, 한 토큰과 종료 요청 하나. 슬롯 1개는 별도 시나리오다. 접근 판정 시각을 기준으로 하며 암호 계산·토큰 내용·HTTP 전송·다른 계정 간 제한·관리 명령 내부 잠금은 제외한다.

## 판정과 갱신

`uv run --script .agents/skills/check.py management --scratch`는 격리된 사본에서 `accept`의 `.filter(|session| session.is_live(mono))`를 지운다. 인증·CSRF 검사 후 유휴 기한에 도달해도 명령을 실행하므로 `expiry_after_authorization_prevents_command_execution`이 실패해야 한다. 복원한 뒤에는 같은 시험이 통과해야 한다. 별도로 모델의 `expired_accept`에서 로그인 → 인증·CSRF 통과 → 본문 대기 중 만료 → 종료 접수 순으로 `LiveAcceptance`가 깨져야 한다.

정상 모델이 실패하면 `tlc.log`의 첫 위반까지 위 표의 함수와 잠금 경계를 따라간다. 가능한 순서면 실제 코드의 회귀 시험으로 재현해 보고한다. 불가능하면 이를 막는 코드 근거를 찾아 전이를 고친다. 변형을 놓치면 통과도 신뢰하지 않는다. 규칙을 약하게 만들지 않는다. 변경 파일뿐 아니라 새 호출자·상태 소유자도 확인하고 전이·표·고장·사본을 함께 맞춘다. 새 커밋의 코드와 일치함을 확인하고 다시 검사한 뒤에만 동기화 커밋을 갱신한다.
