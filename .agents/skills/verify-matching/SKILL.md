---
name: verify-matching
description: 중계 등록부(`RelayRuntime`)의 매칭·세션 활성화·차단 목록 적용·관리자 종료·프로세스 종료가 여러 스레드에서 겹치는 순서를 TLA+ 모델로 검사한다. `crates/app/src/relay.rs`, `relay/matching.rs`, `relay/target.rs`, `crates/domain/src/matching.rs`, `reload/service.rs`의 `commit_if`나 `reload/snapshot.rs`를 바꾼 뒤, "차단한 주소의 세션이 남는다", "같은 중계 ID로 두 세션이 열린다", "종료 요청이 응답하지 않는다"를 조사할 때, 이 모델이 아직 코드와 맞는지 확인할 때 쓴다.
---

# 중계 등록부의 동시성 검사

차단 목록을 바꾸면 그 주소의 대기 연결과 세션이 모두 닫히는 중이어야 한다. 이 약속이 깨지면 차단한 상대가 원격 제어를 계속한다.

매칭과 활성화, 활성화와 차단 재확인, 목록 게시와 연결 정리 사이에는 등록부 잠금이 풀린다. 이 사이에 다른 스레드가 끼어드는 순서는 시험 몇 개로 다 확인할 수 없어서 TLA+ 모델로 모두 탐색한다.

## 실행

저장소 루트에서 실행한다. Java 11 이상과 `uv`가 필요하다. TLC 1.7.4는 처음 한 번 `.work/downloads/`에 내려받고 SHA-256을 확인한다.

```shell
uv run --script .agents/skills/check.py matching
```

이 명령은 세 가지를 확인한다.

1. 아래 [대상 표](#대상-코드와-모델)의 함수가 있는 파일을 동기화 커밋과 비교한다.
2. 두 범위(`Matching.cfg`, `Sessions.cfg`)에서 도달할 수 있는 상태를 모두 검사한다.
3. 일부러 넣은 고장 9가지가 각각 기대한 속성을 깨는지 확인한다.

| 종료 코드 | 뜻 | 할 일 |
| ---: | --- | --- |
| 0 | 모델이 통과했고 대상 코드가 그대로다 | 없음 |
| 1 | 속성이 깨졌거나 고장을 잡지 못했다 | [실패를 읽는 법](#실패를-읽는-법) |
| 2 | 모델은 통과했지만 대상 코드가 바뀌었다 | [코드가 바뀌었을 때](#코드가-바뀌었을-때) |

모델의 동작을 바꿨으면 `--full`도 실행한다. 연결 5개로 약 1,900만 상태를 탐색하며 몇 분 동안 CPU를 모두 쓴다. 제한 시간이 짧은 시험(`management_terminate`, 브라우저 시험)과 함께 돌리면 그 시험이 실패할 수 있다.

## 지켜야 할 속성

| 속성 | 뜻 | 깨지면 |
| --- | --- | --- |
| `BlockReachesEveryone` | 차단 목록 적용이 끝나면 그 주소의 대기 연결과 세션은 모두 닫으라는 지시를 받았다 | 차단한 상대가 연결을 유지한다 |
| `DeniedNeverMatches` | 현재 목록이 차단한 연결은 매칭되지 않는다 | 차단한 대기 연결이 다른 사용자와 짝지어진다 |
| `NoLostWake` | 나가야 할 이유가 생긴 대기 작업은 깨어 있다 | 차단·만료·종료 뒤에도 대기 연결이 남는다 |
| `OneOccupant` | 중계 ID 하나의 소유자는 하나이고 대기표·점유표·세션 목록이 같은 소유자를 가리킨다 | 한 ID에 두 세션이 열리거나 매칭한 쌍을 잃는다 |
| `NoLateSession` | 종료를 시작한 뒤에는 세션이 시작되지 않는다 | 종료 중에 새 원격 제어가 열린다 |
| `TerminationAnswered` | 받아들인 관리자 종료 요청은 세션이 끝나면 결과를 받는다 | 관리 화면의 종료 요청이 끝나지 않는다 |

## 대상 코드와 모델

동기화 커밋: `0bf36bc6690fe98990b5b790ddd092fdd546f582`

모델은 이 커밋의 아래 코드를 설명한다. `check.py`가 이 표를 읽어 코드를 비교하므로 첫 두 열의 형식을 유지한다.

| 파일 | 함수 | 모델 동작 | 한 단계인 근거 |
| --- | --- | --- | --- |
| `crates/app/src/relay/matching.rs` | `fn dispatch` | `Arrive`, `Stale`, `DropGuards` | 설정 읽기 잠금과 등록부 잠금을 한 번 잡고 등록·매칭·거절까지 끝낸다 |
| `crates/app/src/relay/matching.rs` | `fn wait` | `Poll`, `WaitingSocketEnds`, `WaitPasses` | poll 한 번이 등록부 잠금 하나 안에서 판단·제거·waker 저장을 한다 |
| `crates/app/src/relay/matching.rs` | `fn removal_reason` | `Stale`, `Poll` | 부르는 쪽의 등록부 잠금 안에서 읽는다 |
| `crates/app/src/relay/matching.rs` | `fn deny` | `FlagDenied` | 부르는 쪽의 등록부 잠금 안에서 표시하고 깨운다 |
| `crates/app/src/relay/matching.rs` | `fn into_connection` | `Arrive`의 `awake` | 매칭할 때 등록부 잠금 안에서 대기 작업을 깨운다 |
| `crates/app/src/relay/matching.rs` | `Drop for WaitingGuard` | `WaitingSocketEnds` | 등록부 잠금 하나 |
| `crates/app/src/relay/matching.rs` | `Drop for ClaimGuard` | `DropGuards` | 등록부 잠금 하나 |
| `crates/app/src/relay/target.rs` | `fn dispatch` | `CheckTarget`, `Admit`, `ConnectFails` | 차단 확인(설정 잠금)과 접수(등록부 잠금)는 서로 다른 단계다 |
| `crates/app/src/relay.rs` | `fn run_pair` | `Activate`, `CheckAfterActivation`, `EngineCloses`, `Finish` | 활성화, 차단 재확인, 엔진 poll, 마무리마다 잠금을 새로 잡는다 |
| `crates/app/src/relay.rs` | `fn start_close_locked` | `StartClose` | 부르는 쪽이 세션 제어 잠금과 등록부 잠금을 모두 잡고 있다 |
| `crates/app/src/relay.rs` | `fn close_if_denied` | `CheckAfterActivation`, `CloseCollected` | 세션 제어 → 설정 읽기 → 등록부 잠금을 한꺼번에 잡는다 |
| `crates/app/src/relay.rs` | `fn close_denied` | `FlagDenied`, `CloseCollected` | 표시·수집은 한 단계이고, 세션 닫기는 세션마다 한 단계다 |
| `crates/app/src/relay.rs` | `fn request_terminate` | `FindSession`, `Terminate` | 제어 조회 뒤 등록부 잠금을 풀고 제어 잠금을 잡는다 |
| `crates/app/src/relay.rs` | `fn begin_shutdown` | `Shutdown` | 등록부 잠금 하나 |
| `crates/app/src/relay.rs` | `fn force_if_due` | `Shutdown` | 등록부 잠금 하나 |
| `crates/app/src/relay.rs` | `fn force_locked` | `Shutdown` | 부르는 쪽의 등록부 잠금 안에서 바꾼다 |
| `crates/app/src/relay.rs` | `Drop for ActiveGuard` | `OwnerLost` | 세션 제어 잠금과 등록부 잠금을 함께 잡는다 |
| `crates/domain/src/matching.rs` | `fn arrive` | `Arrive` | 부르는 쪽의 등록부 잠금 안에서 바꾼다 |
| `crates/domain/src/matching.rs` | `fn remove_waiting` | `LeaveWaiting` | 위와 같다 |
| `crates/domain/src/matching.rs` | `fn activate` | `Activate` | 위와 같다 |
| `crates/domain/src/matching.rs` | `fn cancel_claim` | `Activate`, `DropGuards` | 위와 같다. 두 연결이 모두 같을 때만 지운다 |
| `crates/domain/src/matching.rs` | `fn begin_closing` | `Release` | 위와 같다 |
| `crates/domain/src/matching.rs` | `fn release` | `Release` | 위와 같다. 세션 ID가 같을 때만 지운다 |
| `crates/app/src/reload/service.rs` | `fn commit_if` | `Publish`, `FlagDenied` | 게시와 `close_denied`는 서로 다른 단계다. 재로드끼리는 서비스 잠금으로 하나씩 실행된다 |
| `crates/app/src/reload/snapshot.rs` | `fn publish_if` | `Publish` | 설정 쓰기 잠금 하나 |
| `crates/app/src/reload/snapshot.rs` | `fn with_current` | 설정을 읽는 모든 동작 | 읽는 함수가 끝날 때까지 읽기 잠금을 쥔다 |

### 검사하는 범위

| 설정 | 연결 | 차단 목록 변경 | 그 밖의 동작 |
| --- | --- | ---: | --- |
| `Matching.cfg` | 같은 중계 ID의 서버 2, 뷰어 2 | 2번 | 종료 절차 |
| `Sessions.cfg` | 서버 1, 뷰어 1, Mode I 뷰어 1 | 2번 | 종료 절차, 관리자 종료 1번 |
| `Full.cfg` | 서버 2, 뷰어 2, Mode I 뷰어 1 | 2번 | 종료 절차, 관리자 종료 1번 |

연결의 주소는 두 가지다. 통과는 이 범위 안에 반례가 없다는 뜻이며 연결 수에 제한이 없는 증명은 아니다.

### 다루지 않는 것

- 잠금 순서와 교착 상태. 코드는 세션 제어 → 설정 → 등록부 순서로 잠근다. 새 코드가 이 순서를 지키는지는 직접 읽어 확인한다.
- 중계 엔진이 닫기 지시를 받은 뒤 E 안에 끝내는지, 데이터 순서와 소켓 닫기 순서. `crates/adapters/tests/relay_state_space.rs`가 실제 엔진으로 탐색한다.
- L·Lw 자리 수, 접속 ticket의 `sx`, 이벤트 기록의 순서와 내용.
- 초기 교환 중이거나 Mode I 대상에 연결 중인 연결의 즉시 차단. 코드는 이 연결을 등록·활성화할 때 확인한다.
- 스레드가 패닉한 뒤의 상태.

## 실패를 읽는 법

`.work/tmp/verification/matching/<이름>/`에 실행한 모델과 `tlc.log`가 남는다. 로그의 `State 1`부터가 속성을 깨는 가장 짧은 순서다. 성공과 실패 모두 `statechart` 스킬로 각 결과 폴더의 모델과 설정을 읽는다. 옵션은 그 스킬의 설명을 따른다.

그다음 반례의 단계를 대상 표를 따라 코드와 하나씩 맞춘다.

- **모든 단계가 코드에서 가능하면 코드의 버그다.** `crates/app/src/relay.rs`의 `mod tests`에서 가짜 스트림과 시계로 같은 순서를 만들어 먼저 실패시킨다. `deny_change_racing_a_target_connect_closes_the_session_at_activation`과 `an_arrival_never_matches_a_waiter_that_the_current_deny_list_covers`가 두 단계 사이에 목록을 바꾸는 예다. 속성이나 모델을 느슨하게 바꿔 통과시키지 않는다. 고칠지는 받은 요청의 범위를 따르고, 범위 밖이면 반례를 보고한다.
- **코드에서 불가능한 단계가 있으면 모델의 오류다.** 코드가 그 단계를 막는 줄을 찾아 모델에 옮긴다. 막는 줄을 찾지 못하면 코드의 버그로 다룬다.
- **고장을 잡지 못했다고 나오면** 모델이 그 동작을 더는 거치지 않거나 속성이 너무 약하다. 통과 결과도 믿지 않는다.

## 코드가 바뀌었을 때

1. `check.py`가 표시한 파일의 변경을 읽고, 잠금을 잡는 구간·조건·순서가 달라졌는지 본다.
2. 달라졌으면 `RelayRegistry.tla`의 해당 동작과 대상 표를 코드에 맞춘다. 단계의 경계는 잠금의 경계와 같아야 한다. 새 조건을 지키는 코드에는 그 조건을 뺀 고장을 `Break`와 모듈의 `fault:` 주석에 더한다.
3. 등록부 상태를 바꾸는 함수를 새로 만들었으면 대상 표에 넣는다.
4. `uv run --script .agents/skills/check.py matching --full`을 실행한다. 종료 코드 1이면 위의 기준으로 버그와 모델 오류를 가른다.
5. 코드를 커밋한 뒤, 모델이 그 커밋의 코드를 설명한다고 확인했을 때만 동기화 커밋을 그 해시로 바꾼다. 종료 코드를 0으로 만들려고 해시만 옮기지 않는다.

## 검출력 확인

`uv run --script .agents/skills/check.py matching --scratch`는 격리된 사본에서 `relay/matching.rs`의 `dispatch`가 대기 연결의 주소를 현재 차단 목록과 대조하는 부분을 지운다. 목록을 게시했지만 대기표에 아직 표시하지 않은 사이에 뷰어가 도착하면 차단된 서버와 매칭된다. `an_arrival_never_matches_a_waiter_that_the_current_deny_list_covers`가 실패하고 복원한 뒤에는 통과해야 한다. 별도로 모델의 `match_trusts_flag`에서 같은 순서로 `DeniedNeverMatches`가 깨져야 한다.
