---
name: verify-lifecycle
description: "vnc-relay의 서버 수명 주기(serve 시작 단계, readiness, 종료 신호와 유예·강제 종료, 리스너 감시·재시도, Windows 서비스 설치·해제·상태 보고, 연결 수 제한 permit)를 TLA+로 검사한다. src/serve.rs, src/service.rs, lifecycle.rs, listener.rs, windows_service.rs, budget.rs, admission.rs, accept 루프, RelayService의 종료 전이를 바꾸거나 /verify-lifecycle 요청이 있을 때 쓴다."
---

# 수명 주기 검증

모델 `Lifecycle.tla`(설정 `Lifecycle.cfg`)는 가능한 모든 순서를 검사한다. 시험이 거의 닿지 않는 "시작 중에 온 종료 신호", "종료 처리 중에 난 리스너 실패" 같은 순서가 대상이다.

검증 원본은 `tests/formal/lifecycle/`에 있다.

- 모델·설정: [`Lifecycle.tla`](../../../tests/formal/lifecycle/model/Lifecycle.tla), [`Lifecycle.cfg`](../../../tests/formal/lifecycle/model/Lifecycle.cfg)
- 실행 명세 [`manifest.json`](../../../tests/formal/lifecycle/manifest.json), 코드 대조 기록 [`coverage.json`](../../../tests/formal/lifecycle/coverage.json), 제품 코드 변형 [`scratch.json`](../../../tests/formal/lifecycle/scratch.json)
- [입력 변경과 재사용](../../../docs/how-to/set-up-and-verify.md#상태-전이-검사)

`just formal --subsystem lifecycle`로 강제 실행하고 `just formal-sync --subsystem lifecycle`로 동기화 커밋 이후의 코드를 대조한다. 코드 대조 기록의 `covers`는 이 문서의 전이 설명과 함께 관리한다. 코드와 대조한 뒤에만 `sync_commit`을 갱신한다.

`Watch`는 `serve::start`에서 TLS·ticket 파일을 읽기 전에 실행하는 `file_watch::register`다. 등록 이후 `RegisteredWatch::into_watcher`가 초기 비교 기준을 만드는 과정은 `verify-reload`에서 검사한다.

## 실행

```
uv run --script scripts/formal_tlc.py lifecycle
```

결과는 통과든 위반이든 모두 `statechart` 스킬로 읽는다. `--scratch`를 붙이면 격리한 소스 사본에서 아래 Rust 시험도 실행한다.

## 지키는 약속과 깨졌을 때의 피해

| invariant | 약속 | 피해 |
|---|---|---|
| ServiceNeedsLogFile | 로그가 stdout인 서비스는 시작하지 않는다 | 서비스 로그가 모두 사라진다 |
| ReadyNeedsAll | ready를 알렸으면 필수 리스너가 모두 바인드됐고 검사를 통과했다 | 일부 포트가 없는데 정상으로 보인다 |
| ExitReleases | 시작 실패로 끝나면 바인드와 status task를 남기지 않는다 | 포트가 잡힌 채 남는다 |
| StopNeverUndone / FatalRevokesReady | 종료·리스너 실패 뒤에는 ready가 아니다 | 로드 밸런서가 죽는 서버로 계속 보낸다 |
| NoReadyAfterEarlyRequest / EarlyRequestNoRelay | 시작 중 온 종료 요청 뒤에는 ready 기록도 중계 연결도 없다 | 끄라고 한 서버가 연결을 받는다 |
| ScmRunningOnlyReady | SCM에 Running은 ready일 때만 보고한다 | 트레이·SCM이 실패한 서버를 실행 중으로 표시한다 |
| ExitMatchesFirstCause | 첫 원인이 exit code를 정한다(리스너 실패만 runtime 실패) | 정상 종료가 실패로 끝나거나 그 반대 |
| ForceHasCause | 강제 종료는 유예 0, 타이머, 두 번째 요청, 콘솔 닫기·시스템 종료에만 | Ctrl+C 한 번에 세션이 즉시 끊긴다 |
| NoAcceptAfterStop | 정지 신호 뒤에는 연결을 받지 않는다 | 종료 중 새 세션이 생긴다 |
| AdminOutlivesRelay / StoppedIsClean | 관리·status 리스너는 중계 연결이 끝날 때까지 살고, `server_stopped`는 정리 뒤에 남긴다 | 유예 중 관찰 불가, 종료 뒤 설정이 바뀐다 |
| OnlyFatalReports / FirstFailureKept | 재시도 가능한 accept 오류는 종료를 부르지 않고, 첫 실패가 남는다 | 자원 부족 한 번에 서버가 내려가거나 원인 기록이 틀린다 |
| WithinLimit / PermitBalance / DeniedNeverTakes / AdminOwnBudget | L·Lm을 넘지 않고, 연결이 끝나면 반납하며, 거부된 주소는 자리를 쓰지 않고, L이 차도 관리 접속은 된다 | 한도 초과, 자리 누수, 관리 화면 접속 불가 |
| CheckBeforeCreate / InstallAtomic | 사전 검사 실패 때는 등록하지 않고, 중간 실패는 등록을 지운다(지우지 못하면 알린다) | 반쯤 설정된 서비스가 남는다 |
| DeleteOnlySeenStopped | 중지 상태를 확인한 뒤에만 삭제한다 | 실행 중인 서비스가 삭제 표시된다 |

## 적용 범위

| 파일 | symbol | 모델 action, 원자 단위(lock 경계) |
|---|---|---|
| `src/serve.rs` | `start`, `load_running`, `early_log`, `watch_unavailable` | `Config`, `Accounts`, `Watch`, `Prepare`: 단계마다 순차 실행 |
| `src/serve.rs` | `listen_until_shutdown` | `Tls`, `BindOne`, `BindCheck`, `Spawn`, `StopAccept`, `AbortAdmin`, `CloseReload`(`reload` mutex), `ServerStopped`, `Return` |
| `src/serve.rs` | `announce_ready` | `Announce`, `LogReady`, `MarkReady`: 읽기·기록·CAS는 따로 |
| `src/serve.rs` | `wait_for_shutdown`, `Requests::wait`, `ShutdownSignal::wait` | `Wait`, `Signal`, `Pick`: biased select, Windows는 close 우선 |
| `src/serve.rs` | `begin_process_shutdown`, `begin_relay_shutdown` | `Arbitrate1`(lifecycle CAS), `Arbitrate2`(별도 channel 읽기), `Request`, `RequestAgain` |
| `src/serve.rs` | `finish_relay_shutdown`, `stop_task` | `Drained`, `SecondRequest`, `AbortAdmin` |
| `src/serve.rs` | `HostStatus::ready`, `HostStatus::stopping` | `ScmReady`(readiness 읽기 뒤 보고), `Wait` |
| `crates/app/src/lifecycle.rs` | `LifecycleService::mark_ready`, `begin_shutdown`, `listener_failed` | `Stop`, `MarkReady`: atomic CAS 하나 |
| `crates/app/src/relay.rs` | `RelayService::begin_shutdown`, `drive_shutdown`, `RelayRuntime::force_locked` | `Begin`, `Force`, `GraceTimer`: runtime lock 하나 |
| `crates/adapters/src/listener.rs` | `SupervisedListener::accept`, `is_fatal_accept_error` | `ListenerFails`, `Report`: watch channel lock 안에서 revoke와 기록 |
| `crates/adapters/src/net.rs` | `accept_connections_with_keepalive`, `admit` | `ConnAccept`, `ConnEnd`, `SupNext`, `BudgetNext`: stop 우선 biased select, deny→allow→L |
| `crates/adapters/src/websocket.rs` | `connection` | `ConnEnd`, permit 반납 |
| `crates/adapters/src/admission.rs` | `AdmittingListener::accept` | `BudgetNext`의 `Admins`; fatal은 pending, 그 밖은 재시도 |
| `crates/domain/src/budget.rs` | `ConnectionBudget::try_acquire`, `Permit::drop` | `Take`, `Release`: atomic 갱신 하나 |
| `crates/adapters/src/windows_service.rs` | `service_main`, `StatusReporter`, `Reporter::set`, `Reporter::report` | `scm` 상태(startpending→running→stoppending→stopped), 받는 control은 `Signal`; `state` mutex 하나 |
| `src/service.rs` | `install_with`, `uninstall` | `InstallNext`, `UninstallNext`: SCM 호출마다 한 step |
| `crates/adapters/src/windows_service.rs` | `Scm::uninstall` | `UninstallNext`: `query_status`와 `delete`는 따로 |
| `crates/adapters/src/windows_service.rs` | `Reporter::tick_until_stopped, set, StatusReporter::stopped` | Ticker: 잠금마다 대기 중에만 진행 번호가 양수다(CheckpointState). 잘못 보고하면 서비스 진행 상태가 틀린다. 포화값을 2로 축소했다. |
| `crates/app/src/relay/matching.rs` | `dispatch, into_connection` | Waiting: 등록부 잠금 안에서 ID 두 개의 대기표와 Lw 자리를 함께 갱신한다(WaitingBalance). Lw를 2에서 1로 낮춰도 기존 자리는 유지한다. 누수되면 새 대기를 거절한다. |
| `crates/domain/src/conn_id.rs` | `ConnId::next` | Issue: 원자 증가 3회에서 ID가 겹치면 로그가 섞인다(DistinctConnections). u64 순환은 제외한다. |

## 한계와 빠진 것

- 유한 범위: serve는 중계 연결 1개, 종료 요청 2개, 리스너 실패 1번. sup는 리스너 2개, 재시도 2번. budget은 L=2(reload로 1), Lm=1, 연결 3+2개. install의 `--operator` lookup은 사전 검사 하나로 합쳤다.
- 안전성만 본다. 종료가 결국 끝나는지, `ACCEPT_RETRY_DELAY`·G·SCM wait hint 같은 시간은 검사하지 않는다.
- 빠진 것: 신호 등록 전에 온 신호, 리스너별 spawn 순서, TLS·upgrade·handshake 내부, Lw와 매칭의 복합 순서, hot reload와 파일 감시 내부, `service run`의 dispatcher 오류 분류, axum이 따로 띄운 관리 연결 task(종료 때 Lm 반납은 약속하지 않는다).
- `Scm::uninstall`은 조회와 삭제가 원자적이지 않다. 그 사이에 서비스를 시작하면 Windows는 삭제 표시만 한다. 모델은 "삭제 전에 중지를 봤다"까지만 보장하며 "삭제 시점에 중지"는 보장하지 않는다.
- 문서화된 설계라 위반으로 보지 않는 것: 요청을 처리하기 전에 리스너가 먼저 실패하면 Ctrl+C 한 번도 두 번째 요청으로 세어 바로 강제 종료한다. `server_ready` 기록과 `mark_ready` 사이의 실패는 로그에 ready가 남는다.

## 실패를 가르는 법

1. trace를 `statechart`로 읽고 각 step을 위 표의 함수에 대응시킨다.
2. 코드에서 그 순서가 가능하면 코드 결함이다. 모델이나 invariant를 약하게 만들지 말고 반례를 보고한다.
3. 코드가 막고 있는 순서(lock, biased select, CAS)를 모델이 나눴거나 조건을 빠뜨렸으면 모델 drift다. 모델을 고치고 모든 fault가 여전히 해당 invariant를 깨는지 확인한다.

## 변경 뒤 맞추기

`git diff <동기화 커밋> -- <위 표의 파일>`로 바뀐 함수를 찾는다. 순서·조건·lock 경계가 바뀌면 해당 action을 고친다. 새 invariant에는 `Lifecycle.tla`에 `\* fault: <name> <Invariant>` 줄, 그 `Break` 분기, `Lifecycle.cfg`의 `INVARIANT` 줄을 함께 더한다. 통과와 fault 실패를 확인한 뒤에만 동기화 커밋을 옮긴다.

## 실제 코드로 실패 확인

`--scratch`는 `scratch.json`에 따라 `crates/domain/src/budget.rs` 사본에서 `Permit::drop`이 사용량을 1 대신 0만큼 줄이게 한다. `holds_at_most_limit_places_and_takes_a_released_one_back`은 한도 2를 채우고 하나를 반납한 뒤 다시 자리를 얻어야 한다. 변경한 사본에서는 자리를 얻지 못해 실패하고, 복원하면 통과해야 한다. 모델에서는 반납 뒤 사용량과 실제 점유 수가 달라진다(`leak_permit`, `PermitBalance`).
