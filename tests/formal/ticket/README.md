# 접속 ticket 사용 기록

접속 ticket의 역할과 만료 경계, 사용 기록의 생성·정리 순서를 검사한다.

기록 시각에 만료된 요청은 받지 않고(ValidAtRecord), 기록이 유효한 동안 같은 역할의 같은 식별자를 두 번 받지 않으며(NoDuplicate), 다른 역할의 기록은 독립적이다(IndependentRoles). 위반하면 접속을 잘못 허용하거나 거절한다. JSON 멤버 이름은 객체마다 따로 비교해야 한다(MemberScope).

## 실행

- 모델·설정: [`Ticket.tla`](model/Ticket.tla), [`Ticket.cfg`](model/Ticket.cfg), [`Policy.cfg`](model/Policy.cfg)
- 실행 명세 [`manifest.json`](manifest.json), 코드 대조 기록 [`coverage.json`](coverage.json), 제품 코드 변형 [`scratch.json`](scratch.json)
- [공통 실행·판독 절차](../../../docs/how-to/set-up-and-verify.md#상태-전이-검사) · 설계 검사 `just formal --subsystem ticket` · 코드 대조 `just formal-sync --subsystem ticket`

직접 실행: `uv run --script scripts/formal_tlc.py ticket`. 결과는 `statechart`로 읽는다.

## 코드와 전이

| 파일 | 함수 | 대응·원자성 |
| --- | --- | --- |
| `crates/adapters/src/upgrade.rs` | `check` | Head: 서브프로토콜에 binary가 있는지 먼저 검사하고 제안 개수를 분류한다. |
| `crates/adapters/src/ticket/jws.rs` | `verify, duplicate_members` | Scan은 구문 검증 뒤 객체와 배열의 구조 토큰을 읽는다. 같은 이름의 중첩 멤버는 새 집합에서 시작한다. |
| `crates/domain/src/ticket.rs` | `Policy::check, UseTable::try_record` | Verify와 Record를 분리한다. Record의 정리·만료 검사·역할별 삽입은 하나의 잠금 구간이다. |
| `crates/adapters/src/websocket.rs` | `check_upgrade` | 설정 읽기 안에서 검사하고 허용된 요청만 사용표 잠금 안에서 시간을 다시 읽는다. |
| `crates/adapters/src/websocket.rs` | `upgrade`, `session_deadline` | 사용표 잠금을 놓은 뒤 101 쓰기와 flush의 성공·실패를 `Send101`로 구분한다. `BindDeadline`은 flush 뒤 별도로 읽은 벽시계로 남은 시간을 정한다. |

`Ticket.cfg`는 요청 3개, 역할 2개, 같은 jti 하나, exp=15, 허용 오차 5초, 벽시계 19↔20초다. seen은 만료 정리 전까지 수락한 역할의 독립 기록이다. 시계가 돌아가고 이미 지워진 기록의 재사용은 보장하지 않는다. 이 경로에서는 발급 조건을 만족하고 sx는 없다. Scan은 디코딩된 이름 하나와 부모·자식 객체, 선택적 배열만 본다.

`Policy.cfg`는 한 번의 설정 읽기 안에서 `Head → CheckPolicy → CheckAddress → Insert` 순서를 검사한다. 역할별 설정은 이 사이 바뀌지 않는다. 새 jti 하나를 사용하고 기록 잠금을 얻을 때 시각을 다시 읽는다. `send`는 기록까지 성공한 상태다. 이후 101 전송에 실패해도 기록은 되돌리지 않는다.

| 속성 | 지키는 규칙과 결함 경로 |
| --- | --- |
| `OfferOrder` | WS-037·039·040. 헤더 생략, binary 유무, ticket 0·1·2개를 구분한다. binary 없이 ticket만 제시하면 역할 정책보다 먼저 거절한다. 꺼진 역할이 ticket을 검사하거나 사용하지 않는다. |
| `RoleBeforeUse` | WS-040·045. 역할이 다른 aud, 발급자·호스트·키 검증 실패, 잘못된 수명 또는 미래 발급은 주소 확인 전에 거절한다. |
| `ExactExpiry` | WS-041. 검사 시각이 exp+5 또는 sx와 같으면 이미 만료다. sx에 오차를 주면 만료한 요청이 통과한다. |
| `AfterRestart` | WS-043. 기동+5초와 같은 iat까지 거절한다. 만료와 겹치면 만료를 먼저 알린다. |
| `RecordAfterAdmission` | WS-044·045. 역할과 주소 검사를 모두 통과한 요청만 사용 표에 도달한다. 주소 거절을 무시하면 정당한 다음 시도에 쓸 기록을 소모한다. |
| `SessionWindow` | WS-041·042. 기록 뒤 101 전송이 실패해도 사용 기록을 취소하지 않는다. 성공하면 flush 뒤의 시각으로 `sx`까지 남은 시간을 정한다. 정책 검사 시각을 재사용하면 이미 끝난 세션에 시간이 남는다. |

기동 5초, 검사 20초, 최대 수명 20초다. iat는 9·10·11·25·26, exp는 11·15·16·30·31·32, sx는 없음 또는 19·20·21·22로 조합한다. 기록 시각은 20·21·22초 또는 exp+5다. flush 뒤 시계는 기록 시각에서 0~2초 진행한다. `sx`는 정책 검사 시각에 판정하며, 기록 전에 `sx`가 지나도 101 자체를 막지는 않는다. [계약 1.9.3~1.9.5](../../../docs/contracts/websocket-relay-v2.md#193-확인-순서와-거절)에 따라 이때의 남은 시간은 0이다. 이후 첫 프레임과 등록 여부는 `tests/properties/credentials/ticket_live.rs`에서 실제 WS·WSS로 확인한다.

양 역할·aud와 다른 검증 결과의 조합은 유효한 시각 하나에서 따로 검사한다. 키·서명 검증과 문자열 비교는 통과 여부로, 주소 판정은 허용 여부로 받는다. 원시 바이트, 분할 쓰기, 시계 역행과 정수 최댓값, 설정 교체, 다른 요청의 만료 기록 정리는 이 경로에 없다.

## 실제 코드 변형과 기대 결과

`uv run --script scripts/formal_tlc.py ticket --scratch`는 격리된 사본에서 `try_record`의 `if expires_at <= now {`를 `if expires_at < now {`로 바꾼다. 만료 시각과 기록 시각이 같아도 요청을 받으므로 `a_ticket_that_ended_by_the_record_time_is_not_recorded_again`이 실패해야 한다. 복원한 뒤에는 같은 시험이 통과해야 한다. 별도로 모델의 `stale_time`에서 19초에 검사한 요청을 20초에 기록하면 `ValidAtRecord`가 깨져야 한다.

같은 명령은 `Policy::check`의 기동 시각 경계(`allow_start_equal`), sx 동등 시각(`skew_session`), 요청 역할과 aud 비교(`wrong_audience`)도 사본에서 하나씩 바꾼다. `scratch.json`에 지정한 각 시험이 실패하고 원복 뒤 통과해야 한다. 헤더와 주소의 고장은 모델 검사만 한다.
