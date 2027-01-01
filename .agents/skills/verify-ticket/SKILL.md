---
name: verify-ticket
description: 접속 ticket 검증·역할 구분·만료 경계와 사용 기록 정리 관련 코드 변경이나 순서에 따른 오류를 확인할 때 사용한다.
---

# 접속 ticket 사용 기록

기록 시각에 만료된 요청은 받지 않고(ValidAtRecord), 기록이 유효한 동안 같은 역할의 같은 식별자를 두 번 받지 않으며(NoDuplicate), 다른 역할의 기록은 독립적이다(IndependentRoles). 위반하면 접속을 잘못 허용하거나 거절한다. JSON 멤버 이름은 객체마다 따로 비교해야 한다(MemberScope).

저장소 루트에서 `uv run --script scripts/formal_tlc.py ticket`를 실행한다. Java 11 이상과 uv가 필요하다. 첫 실행은 SHA-256을 확인한 TLC 1.7.4를 사용한다. 기본 모델과 각 `fault:` 변형의 예상 위반을 검사한다. 0은 통과, 1은 검사 실패, 2는 대상 파일 변경이다. 성공과 실패 모두 `statechart` 스킬로 `.work/tmp/verification/ticket/` 아래 각 결과의 모델과 설정을 읽는다.

## 코드와 전이

검증 원본은 `tests/formal/ticket/`에 있다.

- 모델·설정: [`Ticket.tla`](../../../tests/formal/ticket/model/Ticket.tla), [`Ticket.cfg`](../../../tests/formal/ticket/model/Ticket.cfg), [`Policy.cfg`](../../../tests/formal/ticket/model/Policy.cfg)
- 실행 명세 [`manifest.json`](../../../tests/formal/ticket/manifest.json), 코드 대조 기록 [`coverage.json`](../../../tests/formal/ticket/coverage.json), 제품 코드 변형 [`scratch.json`](../../../tests/formal/ticket/scratch.json)
- [입력 변경과 재사용](../../../docs/how-to/set-up-and-verify.md#상태-전이-검사)

`just formal --subsystem ticket`으로 강제 실행하고 `just formal-sync --subsystem ticket`으로 동기화 커밋 이후의 코드를 대조한다. 코드 대조 기록의 `covers`는 이 문서의 전이 설명과 함께 관리한다. 코드와 대조한 뒤에만 `sync_commit`을 갱신한다.

| 파일 | 함수 | 대응·원자성 |
| --- | --- | --- |
| `crates/adapters/src/upgrade.rs` | `check` | Head: 서브프로토콜에 binary가 있는지 먼저 검사하고 제안 개수를 분류한다. |
| `crates/adapters/src/ticket/jws.rs` | `verify, duplicate_members` | Scan은 구문 검증 뒤 객체와 배열의 구조 토큰을 읽는다. 같은 이름의 중첩 멤버는 새 집합에서 시작한다. |
| `crates/domain/src/ticket.rs` | `Policy::check, UseTable::try_record` | Verify와 Record를 분리한다. Record의 정리·만료 검사·역할별 삽입은 하나의 잠금 구간이다. |
| `crates/adapters/src/websocket.rs` | `check_upgrade` | 설정 읽기 안에서 검사하고 허용된 요청만 사용표 잠금 안에서 시간을 다시 읽는다. |

`Ticket.cfg`는 요청 3개, 역할 2개, 같은 jti 하나, exp=15, 허용 오차 5초, 벽시계 19↔20초다. seen은 만료 정리 전까지 수락한 역할의 독립 기록이다. 시계가 돌아가고 이미 지워진 기록의 재사용은 보장하지 않는다. 이 경로에서는 발급 조건을 만족하고 sx는 없다. Scan은 디코딩된 이름 하나와 부모·자식 객체, 선택적 배열만 본다.

`Policy.cfg`는 한 번의 설정 읽기 안에서 `Head → CheckPolicy → CheckAddress → Insert` 순서를 검사한다. 역할별 설정은 이 사이 바뀌지 않는다. 새 jti 하나를 사용하고 기록 잠금을 얻을 때 시각을 다시 읽는다. `switch`는 업그레이드 허용 판정이며 101 전송 성공이 아니다.

| 속성 | 지키는 규칙과 결함 경로 |
| --- | --- |
| `OfferOrder` | WS-037·039·040. 헤더 생략, binary 유무, ticket 0·1·2개를 구분한다. binary 없이 ticket만 제시하면 역할 정책보다 먼저 거절한다. 꺼진 역할이 ticket을 검사하거나 사용하지 않는다. |
| `RoleBeforeUse` | WS-040·045. 역할이 다른 aud, 발급자·호스트·키 검증 실패, 잘못된 수명 또는 미래 발급은 주소 확인 전에 거절한다. |
| `ExactExpiry` | WS-041. 검사 시각이 exp+5 또는 sx와 같으면 이미 만료다. sx에 오차를 주면 만료한 요청이 통과한다. |
| `AfterRestart` | WS-043. 기동+5초와 같은 iat까지 거절한다. 만료와 겹치면 만료를 먼저 알린다. |
| `RecordAfterAdmission` | WS-044·045. 역할과 주소 검사를 모두 통과한 요청만 사용 표에 도달한다. 주소 거절을 무시하면 정당한 다음 시도에 쓸 기록을 소모한다. |

기동 5초, 검사 20초, 최대 수명 20초다. iat는 9·10·11·25·26, exp는 11·15·16·30·31·32, sx는 없음 또는 19·20·21로 조합한다. 기록 시각은 검사 시각 또는 exp+5다. 양 역할·aud와 다른 검증 결과의 조합은 유효한 시각 하나에서 따로 검사한다. 키·서명 검증과 문자열 비교는 통과 여부로, 주소 판정은 허용 여부로 받는다. 원시 헤더·바이트 파싱, 정수 최댓값, 기록까지 기다리는 사이의 sx 경과, 전송과 설정 교체는 이 경로에 없다.

## 판정과 갱신

`uv run --script scripts/formal_tlc.py ticket --scratch`는 격리된 사본에서 `try_record`의 `if expires_at <= now {`를 `if expires_at < now {`로 바꾼다. 만료 시각과 기록 시각이 같아도 요청을 받으므로 `a_ticket_that_ended_by_the_record_time_is_not_recorded_again`이 실패해야 한다. 복원한 뒤에는 같은 시험이 통과해야 한다. 별도로 모델의 `stale_time`에서 19초에 검사한 요청을 20초에 기록하면 `ValidAtRecord`가 깨져야 한다.

같은 명령은 `Policy::check`의 기동 시각 경계(`allow_start_equal`), sx 동등 시각(`skew_session`), 요청 역할과 aud 비교(`wrong_audience`)도 사본에서 하나씩 바꾼다. `scratch.json`에 지정한 각 시험이 실패하고 원복 뒤 통과해야 한다. 헤더와 주소의 고장은 모델 검사만 한다.

정상 모델이 실패하면 `tlc.log`의 첫 위반까지 위 표의 함수와 잠금 경계를 따라간다. 가능한 순서면 실제 코드의 회귀 시험으로 재현해 보고한다. 불가능하면 이를 막는 코드 근거를 찾아 전이를 고친다. 변형을 놓치면 통과도 신뢰하지 않는다. 규칙을 약하게 만들지 않는다. 변경 파일뿐 아니라 새 호출자·상태 소유자도 확인하고 전이·표·고장·사본을 함께 맞춘다. 새 커밋의 코드와 일치함을 확인하고 다시 검사한 뒤에만 동기화 커밋을 갱신한다.
