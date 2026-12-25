---
name: verify-ticket
description: 접속 ticket 검증·역할 구분·만료 경계와 사용 기록 정리 관련 코드 변경이나 순서에 따른 오류를 확인할 때 사용한다.
---

# 접속 ticket 사용 기록

기록 시각에 만료된 요청은 받지 않고(ValidAtRecord), 기록이 유효한 동안 같은 역할의 같은 식별자를 두 번 받지 않으며(NoDuplicate), 다른 역할의 기록은 독립적이다(IndependentRoles). 위반하면 접속을 잘못 허용하거나 거절한다. JSON 멤버 이름은 객체마다 따로 비교해야 한다(MemberScope).

저장소 루트에서 `uv run --script .agents/skills/check.py ticket`를 실행한다. Java 11 이상과 uv가 필요하다. 첫 실행은 SHA-256을 확인한 TLC 1.7.4를 사용한다. 기본 모델과 각 `fault:` 변형의 예상 위반을 검사한다. 0은 통과, 1은 검사 실패, 2는 대상 파일 변경이다. 성공과 실패 모두 `statechart` 스킬로 `.work/tmp/verification/ticket/` 아래 각 결과의 모델과 설정을 읽는다.

## 코드와 전이

동기화 커밋: `0bf36bc6690fe98990b5b790ddd092fdd546f582`

| 파일 | 함수 | 대응·원자성 |
| --- | --- | --- |
| `crates/adapters/src/ticket/jws.rs` | `verify, duplicate_members` | Scan은 구문 검증 뒤 객체와 배열의 구조 토큰을 읽는다. 같은 이름의 중첩 멤버는 새 집합에서 시작한다. |
| `crates/domain/src/ticket.rs` | `Policy::check, UseTable::try_record` | Verify와 Record를 분리한다. Record의 정리·만료 검사·역할별 삽입은 하나의 잠금 구간이다. |
| `crates/adapters/src/websocket.rs` | `check_upgrade` | 설정 읽기 안에서 검사하고 허용된 요청만 사용표 잠금 안에서 시간을 다시 읽는다. |

요청 3개, 역할 2개, 같은 jti 하나, exp=15, 허용 오차 5초, 벽시계 19↔20초. seen은 만료 정리 전까지 수락한 역할의 독립 기록이다. 시계가 돌아가고 이미 지워진 기록의 재사용은 보장하지 않는다. 발급 조건은 만족하고 sx는 없다고 둔다. Scan은 디코딩된 이름 하나와 부모·자식 객체, 선택적 배열만 본다. 서명·바이트 파싱·시작 키·전송은 제외한다.

## 판정과 갱신

`uv run --script .agents/skills/check.py ticket --scratch`는 격리된 사본에서 `try_record`의 `if expires_at <= now {`를 `if expires_at < now {`로 바꾼다. 만료 시각과 기록 시각이 같아도 요청을 받으므로 `a_ticket_that_ended_by_the_record_time_is_not_recorded_again`이 실패해야 한다. 복원한 뒤에는 같은 시험이 통과해야 한다. 별도로 모델의 `stale_time`에서 19초에 검사한 요청을 20초에 기록하면 `ValidAtRecord`가 깨져야 한다.

정상 모델이 실패하면 `tlc.log`의 첫 위반까지 위 표의 함수와 잠금 경계를 따라간다. 가능한 순서면 실제 코드의 회귀 시험으로 재현해 보고한다. 불가능하면 이를 막는 코드 근거를 찾아 전이를 고친다. 변형을 놓치면 통과도 신뢰하지 않는다. 규칙을 약하게 만들지 않는다. 변경 파일뿐 아니라 새 호출자·상태 소유자도 확인하고 전이·표·고장·사본을 함께 맞춘다. 새 커밋의 코드와 일치함을 확인하고 다시 검사한 뒤에만 동기화 커밋을 갱신한다.
