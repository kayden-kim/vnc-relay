---
name: verify-matching
description: 중계 등록부(`RelayRuntime`)의 매칭·세션 활성화·차단 목록 적용·관리자 종료·프로세스 종료가 겹치는 순서를 TLA+ 모델로 검사한다. `relay.rs`, `relay/matching.rs`, `relay/target.rs`, `domain/src/matching.rs`, `reload/service.rs`의 `commit_if`, `reload/snapshot.rs`, `management/terminate.rs`나 `websocket_stream.rs`의 차단 코드를 바꾼 뒤, "차단하지 않은 세션도 끊긴다", "같은 중계 ID로 두 세션이 열린다", "종료 요청이 새 세션에 적용된다", "두 관리자 모두 종료를 시작했다고 나온다"를 조사할 때 쓴다.
---

# 중계 등록부의 동시성 검사

차단 목록을 바꾸면 그 주소의 대기 연결과 세션이 모두 닫히는 중이어야 한다. 이 약속이 깨지면 차단한 상대가 원격 제어를 계속한다.

매칭과 활성화, 활성화와 차단 재확인, 목록 게시와 연결 정리 사이에는 등록부 잠금이 풀린다. 이 사이에 다른 스레드가 끼어드는 순서는 시험 몇 개로 다 확인할 수 없어서 TLA+ 모델로 모두 탐색한다.

## 실행

검증 원본은 `tests/formal/matching/`에 있다.

- 모델·설정: [`RelayRegistry.tla`](../../../tests/formal/matching/model/RelayRegistry.tla), [`Matching.cfg`](../../../tests/formal/matching/model/Matching.cfg), [`Sessions.cfg`](../../../tests/formal/matching/model/Sessions.cfg), [`Isolation.cfg`](../../../tests/formal/matching/model/Isolation.cfg), [`Addresses.cfg`](../../../tests/formal/matching/model/Addresses.cfg), [`Full.cfg`](../../../tests/formal/matching/model/Full.cfg)
- 실행 명세 [`manifest.json`](../../../tests/formal/matching/manifest.json), 코드 대조 기록 [`coverage.json`](../../../tests/formal/matching/coverage.json), 제품 코드 변형 [`scratch.json`](../../../tests/formal/matching/scratch.json)
- [입력 변경과 재사용](../../../docs/how-to/set-up-and-verify.md#상태-전이-검사)

저장소 루트에서 실행한다. Java 11 이상과 `uv`가 필요하다. TLC 1.7.4는 처음 한 번 `.work/downloads/`에 내려받고 SHA-256을 확인한다.

```shell
uv run --script scripts/formal_tlc.py matching
```

이 명령은 세 가지를 확인한다.

1. 아래 [대상 표](#대상-코드와-모델)의 함수가 있는 파일을 동기화 커밋과 비교한다.
2. `Matching.cfg`, `Sessions.cfg`, `Isolation.cfg`, `Addresses.cfg`의 도달 가능한 상태를 검사한다.
3. 일부러 넣은 고장 18가지가 각각 기대한 속성을 깨는지 확인한다.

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
| `OnlySelected` | 수락한 요청은 지정한 세션에만 닫기를 지시한다. 다른 활성 세션의 등록·상대·닫기 상태를 유지한다 | 다른 사용자의 중계가 끊긴다 |
| `NoRetarget` | 사라진 세션은 최초 조회와 제어 잠금 후 재확인 모두 `not_found`다. 같은 중계 ID의 후속 세션을 대신 쓰지 않는다 | 옛 화면에서 보낸 요청으로 새 원격 제어가 끊긴다 |
| `TerminationOutcomes` | 수락 시 닫기를 시작하면 `primary`, 이미 닫는 중이면 `join`이다. 정리 성공 시 각각 `terminated`, `already_closed`이고 소유자 취소는 모두 `failed`다 | 합류자가 자신이 종료를 시작했다고 오인한다 |
| `OnlyDeniedClients` | 차단 목록에 든 클라이언트의 대기자와 세션만 수집하고, 활성화 직후와 수집 후 해당 세션만 닫는다 | 프록시나 Mode I 대상 주소 때문에 무관한 세션이 끊기거나 차단한 쪽이 남는다 |
| `DeniedRegistration` | 차단 뒤 등록하는 Mode II 연결은 등록부를 바꾸지 않고 `Denied`가 된다. WS 닫기 동작은 4014 `ip_denied`다 | 차단한 연결이 대기자로 남거나 잘못된 종료 코드를 받는다 |

기준: [관리 스펙 MGT-R06·07, MGT-009~011](../../../docs/specs/management.md#7-수용-테스트), [관리 계약 1.9](../../../docs/contracts/management-api-v1.md), [WS-R24·WS-048](../../../docs/specs/websocket.md#7-수용-테스트), [WS 계약 1.6](../../../docs/contracts/websocket-relay-v2.md).

## 대상 코드와 모델

`just formal --subsystem matching`으로 강제 실행하고 `just formal-sync --subsystem matching`으로 동기화 커밋 이후의 코드를 대조한다. 코드 대조 기록의 `covers`는 이 문서의 전이 설명과 함께 관리한다. 코드와 대조한 뒤에만 `sync_commit`을 갱신한다.

모델은 동기화 커밋의 아래 코드를 설명한다. `formal_tlc.py`는 `coverage.json`의 경로를 기준으로 코드를 비교한다.

| 파일 | 함수 | 모델 동작 | 한 단계인 근거 |
| --- | --- | --- | --- |
| `crates/app/src/relay/matching.rs` | `fn dispatch` | `Arrive`, `Stale`, `DropGuards` | 설정 읽기 잠금과 등록부 잠금을 한 번 잡고 등록·매칭·거절까지 끝낸다 |
| `crates/app/src/relay/matching.rs` | `fn register` | `RejectDenied` | 등록부 잠금 밖에서 `Registration::Denied`를 `IpDenied` 동작으로 넘긴다 |
| `crates/app/src/relay.rs` | `fn reject_connection` | `RejectDenied` | 닫기 동작은 고정한 채 스트림에 전달한다. 비동기 쓰기는 제외한다 |
| `crates/adapters/src/websocket_stream.rs` | `fn poll_close` | `RejectDenied` | 첫 Close 선택 시 동작을 코드와 사유로 바꾸는 분기만 본다 |
| `crates/app/src/relay.rs` | `fn client_ip` | `Addr`, `DeniedClient` | 연결에 고정된 전달 주소를 우선하고 없으면 소켓 상대 주소를 쓴다 |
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
| `crates/app/src/relay.rs` | `fn request_terminate` | `FindSession`, `Terminate`; `Isolation`의 `Lookup`, `Accept` | 세션 ID로 제어를 복제한 뒤 등록부 잠금을 푼다. 제어 잠금 안에서 완료를 재확인하고, 설정·등록부 잠금 안에서 시작 여부를 고정한다. 구독까지 제어 잠금은 유지한다 |
| `crates/app/src/management/terminate.rs` | `fn request_terminate` | `Lookup`, `Accept` | 정규 세션 ID만 가정한다. 제어를 못 찾거나 이미 완료했으면 `None`을 `not_found`로 해석한다 |
| `crates/app/src/management/terminate.rs` | `fn complete` | `Complete` | 요청마다 보존된 완료 값과 수락 때 고정한 `initiated`로 응답을 결정한다. 등록부 잠금을 다시 잡지 않는다 |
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
| `Isolation.cfg` | Mode II 1쌍과 Mode I 1개 활성, 후속 Mode II 1쌍 | 없음 | 같은 세션에 관리자 요청 2건, 자연 종료·취소·중계 ID 재사용 |
| `Addresses.cfg` | 같은 프록시 경유 서버·뷰어 각 1, 직접 연결 Mode I 뷰어 1 | 1번 | 세 클라이언트·프록시·Mode I 대상 중 하나 차단, 등록 거절과 세션별 명령 |
| `Full.cfg` | 서버 2, 뷰어 2, Mode I 뷰어 1 | 2번 | 종료 절차, 관리자 종료 1번 |

`Matching`·`Sessions`·`Full`은 주소 두 가지와 기존 요청 수를 유지한다. 새 두 범위를 이 설정들과 곱하지 않는다. 통과는 유한 범위 안에 반례가 없다는 뜻이다.

- `IsolationSpec`은 이미 활성인 두 세션 중 어느 쪽도 선택할 수 있다. 다른 소유자의 독립 종료는 멈춘다. 선택한 Mode II 세션이 빠진 뒤에만 새 연결 두 개가 같은 중계 ID로 `Arrive`와 `Activate`를 거친다. 연결 작업을 세션 식별자로 쓰며, 세션 ID를 재발급하지 않는다고 가정한다. 두 요청의 조회·수락·응답 순서는 서로 독립이다. `Release`는 제어와 등록부 잠금을 잡은 채 제거와 완료 통지를 함께 한다.
- `Addresses`에서는 각 연결 이름이 실제 클라이언트 주소다. `Addr`가 전달 주소와 소켓 상대 중 하나를 고르고 속성은 이를 거치지 않고 연결 이름과 차단 목록을 대조한다. WS·WSS의 101과 초기 교환 성공은 `new`에 포함한다. `Arrive` 뒤 `RejectDenied` 전에도 다른 작업이 실행될 수 있다.

### 다루지 않는 것

- 잠금 순서와 교착 상태. 코드는 세션 제어 → 설정 → 등록부 순서로 잠근다. 새 코드가 이 순서를 지키는지는 직접 읽어 확인한다.
- 중계 엔진이 닫기 지시를 받은 뒤 E 안에 끝내는지, 데이터 순서와 소켓 닫기 순서. `crates/adapters/tests/relay_state_space.rs`가 실제 엔진으로 탐색한다.
- L·Lw 자리 수, 접속 ticket의 `sx`, 이벤트 기록의 순서와 내용.
- 초기 교환 중이거나 Mode I 대상에 연결 중인 연결의 즉시 차단. 코드는 이 연결을 등록·활성화할 때 확인한다.
- `Isolation`은 등록부와 명령의 격리만 검사한다. 데이터 전송 지속, ID 생성·파싱, HTTP 상태 직렬화, 감사 로그, 계정·E 보존, 응답 도착 시한, 프로세스 강제 종료와 두 요청의 동시 경합은 제외한다.
- `Addresses`는 전달 주소의 신뢰 판정, CIDR 계산, 101 전 검사, WS Close 쓰기·수신, 대기자·활성 세션의 실제 종료 코드를 검사하지 않는다. 4014 선택은 등록 거절 경로에 한한다.
- 스레드가 패닉한 뒤의 상태.

## 실패를 읽는 법

`.work/tmp/verification/matching/<이름>/`에 실행한 모델과 `tlc.log`가 남는다. 로그의 `State 1`부터가 속성을 깨는 가장 짧은 순서다. 성공과 실패 모두 `statechart` 스킬로 각 결과 폴더의 모델과 설정을 읽는다. 옵션은 그 스킬의 설명을 따른다.

`statechart`에는 결과 폴더의 `RelayRegistry.tla`와 `RelayRegistry.cfg`를 함께 준다. `IsolationSpec`에서는 `target`, `table.who`, `active`, `closing`, 요청별 `admin`, `result`를, `Addresses`에서는 `deny`, `entry`, `todo`, `pc`, `closing`을 남긴다. 다음 고장별로 첫 위반까지의 경로를 확인한다.

| 고장 | 깨지는 경로 |
| --- | --- |
| `close_all` | 두 활성 세션 → 한쪽 조회·수락 → 다른 쪽도 닫기 시작 |
| `retry_relay_id` | 옛 세션 제거 → 같은 중계 ID로 재매칭·활성화 → 옛 ID 조회가 성공 |
| `trust_completed_handle` | 조회 → 소유자 제거 → 복제해 둔 제어로 요청 수락 |
| `join_initiates`, `join_reports_terminated` | 자연 종료 또는 첫 수락 → 합류도 시작자로 수락하거나, 정리 성공 뒤 합류자에게 `terminated` 반환 |
| `proxy_instead_of_client`, `deny_mode1_target` | 전달 주소 대신 프록시 주소를 검사하거나 Mode I 대상을 검사 → 수집 또는 활성화 재확인에서 잘못된 세션 선택 |
| `register_denied`, `reject_as_duplicate` | 목록 게시 → 차단된 연결 등록 → 대기 등록 또는 4014 대신 4004 선택 |

그다음 반례의 단계를 대상 표를 따라 코드와 하나씩 맞춘다.

- **모든 단계가 코드에서 가능하면 코드의 버그다.** `crates/app/src/relay.rs`의 `mod tests`에서 가짜 스트림과 시계로 같은 순서를 만들어 먼저 실패시킨다. `deny_change_racing_a_target_connect_closes_the_session_at_activation`과 `an_arrival_never_matches_a_waiter_that_the_current_deny_list_covers`가 두 단계 사이에 목록을 바꾸는 예다. 속성이나 모델을 느슨하게 바꿔 통과시키지 않는다. 고칠지는 받은 요청의 범위를 따르고, 범위 밖이면 반례를 보고한다.
- **코드에서 불가능한 단계가 있으면 모델의 오류다.** 코드가 그 단계를 막는 줄을 찾아 모델에 옮긴다. 막는 줄을 찾지 못하면 코드의 버그로 다룬다.
- **고장을 잡지 못했다고 나오면** 모델이 그 동작을 더는 거치지 않거나 속성이 너무 약하다. 통과 결과도 믿지 않는다.

## 코드가 바뀌었을 때

1. `formal_tlc.py`가 표시한 파일의 변경을 읽고, 잠금을 잡는 구간·조건·순서가 달라졌는지 본다.
2. 달라졌으면 `RelayRegistry.tla`의 해당 동작과 대상 표를 코드에 맞춘다. 단계의 경계는 잠금의 경계와 같아야 한다. 새 조건을 지키는 코드에는 그 조건을 뺀 고장을 `Break`와 모듈의 `fault:` 주석에 더한다.
3. 등록부 상태를 바꾸는 함수를 새로 만들었으면 대상 표에 넣는다.
4. `uv run --script scripts/formal_tlc.py matching --full`을 실행한다. 종료 코드 1이면 위의 기준으로 버그와 모델 오류를 가른다.
5. 코드를 커밋한 뒤, 모델이 그 커밋의 코드를 설명한다고 확인했을 때만 동기화 커밋을 그 해시로 바꾼다. 종료 코드를 0으로 만들려고 해시만 옮기지 않는다.

## 검출력 확인

`uv run --script scripts/formal_tlc.py matching --scratch`는 격리된 사본에서 `relay/matching.rs`의 `dispatch`가 대기 연결의 주소를 현재 차단 목록과 대조하는 부분을 지운다. 목록을 게시했지만 대기표에 아직 표시하지 않은 사이에 뷰어가 도착하면 차단된 서버와 매칭된다. `an_arrival_never_matches_a_waiter_that_the_current_deny_list_covers`가 실패하고 복원한 뒤에는 통과해야 한다. 별도로 모델의 `match_trusts_flag`에서 같은 순서로 `DeniedNeverMatches`가 깨져야 한다.

또 다른 사본 변형은 `management/terminate.rs`의 `complete`가 성공한 합류자에게도 `terminated`를 반환하게 한다. `join_waits_then_audits_already_closed_with_the_same_summary`가 `AlreadyClosed` 비교에서 실패하고 복원 뒤 통과해야 한다. 이 시험은 이미 정해진 합류 표지를 사용한다. 모델은 `join_reports_terminated`와 별개로 `join_initiates`를 넣어 수락 시점의 표지 결정도 검사한다.
