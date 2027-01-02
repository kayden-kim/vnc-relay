# 트레이 앱 상태 검증

단일 인스턴스 잠금, 시작·종료 순서, 메뉴 요청과 응답, 상태 표시와 로그인할 때 시작 설정을 검사한다.

- 모델·설정: [`Tray.tla`](model/Tray.tla), [`Tray.cfg`](model/Tray.cfg)
- 실행 명세 [`manifest.json`](manifest.json), 코드 대조 기록 [`coverage.json`](coverage.json), 제품 코드 변형 [`scratch.json`](scratch.json)
- [공통 실행·판독 절차](../../../docs/how-to/set-up-and-verify.md#상태-전이-검사) · 설계 검사 `just formal --subsystem tray` · 코드 대조 `just formal-sync --subsystem tray`

## 실행

```sh
uv run --script scripts/formal_tlc.py tray
```

모든 결과(통과와 위반)는 `statechart` 스킬로 읽는다. `--scratch`는 Windows에서 실행한다. 다른 운영체제에서는 `rules` 시험이 빌드되지 않는다.

## 지키는 약속

| invariant | 약속 | 깨지면 생기는 피해 |
|---|---|---|
| `QuotedToken` | 따옴표 안의 공백은 인수를 나누지 않는다 | 공백이 있는 설정 경로가 잘린다 |
| `UniqueConfig` | `--config`가 중복되면 경로를 채택하지 않는다 | 잘못된 설정 파일로 준비 상태를 조회한다 |
| `ProbeComplete` | 요청을 끝까지 보내고 줄바꿈으로 끝난 올바른 HTTP 200 상태 줄을 받아야 성공한다 | 불완전한 응답을 준비 완료로 표시한다 |
| `ReadOnlyResolvedConfig` | 명령행에서 경로 하나를 채택했을 때만 `refresh`가 파일 읽기를 시도한다 | 경로가 없을 때 다른 설정 파일을 읽는다 |
| `ReadySnapshot` | 한 조회에서 SCM 실행 중, 설정 읽기 성공, 완전한 200 상태 줄이 모두 있어야 실행 중으로 발표한다 | 설정 누락이나 중간에 끊긴 응답을 정상으로 표시한다 |
| `AtMostOneIcon` | 아이콘은 한 사용자에 하나다 | 아이콘이 둘 생기고 서로 다른 요청을 보낸다 |
| `RejectOnlyWhileHeld` | 다른 프로세스가 잠금을 보유할 때만 조용히 끝난다 | 남은 `tray.lock` 파일 때문에 앱이 다시 켜지지 않는다 |
| `HandlerBeforeIcon` | 아이콘 이벤트 처리기를 아이콘보다 먼저 건다 | 마우스 이동 이벤트가 한도 없는 채널에 쌓인다 |
| `OneIntentInFlight` | 시작·중지와 로그인 시작 요청은 각각 하나만 처리 중이다 | 같은 요청이 두 번 SCM·레지스트리에 간다 |
| `ReenableOnlyAfterFreshRead` | 항목은 그 요청 뒤에 읽은 snapshot이 와야 다시 켜진다 | 요청 전의 오래된 상태로 메뉴가 열린다 |
| `FailureIsForLatestClick` | 실패 줄은 마지막 동작의 것이다 | 이전 동작의 실패가 새 동작의 것처럼 보인다 |
| `FailureKeptUntilNextClick` | 실패 줄은 다음 선택 전까지 남는다 | 2초 갱신이 원인을 지운다 |
| `CheckShowsObserved` | 체크 표시는 읽은 Run 값이다 | 적용되지 않은 설정이 켜진 것처럼 보인다 |
| `SignInAppliesIntent` | Run 값은 사용자가 고른 켬·끔을 따른다 | 밖에서 값이 바뀌면 반대로 적용된다 |
| `RunWrittenOnlyByClick` | 조회·시작은 Run 값을 쓰지 않는다 | 사용자가 끈 자동 시작이 되살아난다 |
| `ExitSendsNothing` | 종료는 서비스·Run 요청을 보내지 않는다 | 트레이를 닫자 서비스가 멈춘다 |
| `RunningMeansReady` | `실행 중`은 SCM Running, 읽힌 설정, `/readyz` 200이다 | 준비되지 않은 relay를 정상으로 안내한다 |
| `MenuFollowsState` | 시작·중지·대시보드 활성은 상태 표를 따른다 | 전이 중에 잘못된 요청을 보낸다 |
| `ConfigLineMatchesSnapshot` | 설정 오류 줄은 오류가 있을 때 정확히 하나다 | 고친 뒤에도 오류가 남거나 줄이 쌓인다 |
| `ConfigLineAboveFailure` | 설정 오류 줄이 실패 줄 위에 있다 | 메뉴 줄 순서가 갱신에 따라 뒤바뀐다 |

## 범위와 한계

`Init`은 여섯 시나리오 중 하나를 고른다. 각 시나리오를 따로 검사하며, 한 시나리오의 출력이 다른 시나리오의 입력으로 전달되지는 않는다.

| 시나리오 | 상태 기계 | 상한 |
|---|---|---|
| `quote` | 따옴표 안팎에서 공백을 만났을 때 인수 분리 여부 | 따옴표 안팎과 잘못된 분리 여부만 구분 |
| `args` | `--config` 옵션과 값 읽기 → 경로 채택 또는 거절 | 값 대기 여부, 이미 찾은 경로의 유무와 중복 여부 |
| `probe` | 요청 전송 → 상태 줄 읽기 → 성공 또는 실패 | 요청 2단위, 상태 줄 3단위. 연결 실패는 전송 전 실패로 처리 |
| `proc` | 잠금 확보 → 메뉴 → 처리기 → 아이콘 → 작업 스레드 → 메시지 루프 → `drop(tray)` → 종료, 임의 시점의 실패·충돌 | 프로세스 2개, 각각 1번 실행 |
| `act` | 메뉴 선택, `Pending`, 요청·응답 채널(FIFO), 작업 스레드의 수행과 두 단계 조회, Run 값, `종료` | 선택 2번. `svc`(시작·중지와 밖의 서비스 중지 1번), `sign`(로그인 시작과 밖의 Run 변경 1번), `mix`(두 요청 동시) |
| `view` | SCM 조회 → `/readyz` → 상태 → 메뉴 활성·설정 오류 줄·실패 줄 | 서비스 상태 6종이 언제든 바뀜, 설정 ok/bad, 처리 안 된 snapshot 1개 |

가정:

- 팝업 메뉴가 열린 동안 UI callback이 돌지 않고, 한 번 고른 항목은 다음 선택 전에 처리한다. 100 ms 안의 두 번 선택은 없다.
- 주기 조회는 UI가 이전 응답을 비운 뒤에만 시작한다(100 ms 대 2초).
- 성공한 시작은 `StartPending`, 성공한 중지는 곧바로 `Stopped`로 본다.

넣지 않은 것:

- 명령행의 실제 역슬래시 개수, 경로 문자, 상태 줄의 바이트 문법, 1초 마감, 2초·100 ms 시간 값.
- `with_ephemeral_port`의 연결 전 오류 10055 처리. 재시도 중에는 `ProbeStep`의 전송량과 응답 상태가 바뀌지 않는다. 재시도 횟수는 `worker::tests::retries_port_allocation_only_once_on_10055`로, 응답과 조회 기한은 [트레이 속성 시험](../../properties/tray/readiness.rs)으로 확인한다.
- `registry::language`의 대체 순서, 아이콘 그리기, 문구.
- `refresh`의 SCM 오류 분류와 종료 코드 표시(1060, 1077).
- 작업 스레드 panic. UI는 응답 채널 끊김을 무시하고, 다음 선택의 `send` 실패로 끝난다.
- `종료`는 처리 중이거나 대기 중인 요청을 기다리지 않는다. 그 요청이 수행됐는지는 보장하지 않는다.
- 실제 SCM·Win32·tray-icon·레지스트리의 동작, 충돌 뒤 작업 표시줄에 남는 아이콘.

## 코드 대응

| 파일 | 심볼 | 모델 동작, 원자성·잠금 경계 |
|---|---|---|
| `crates/tray/src/main.rs` | `run` | `Launch`, `Acquire`, `End`. `_instance`가 `run`이 끝날 때까지 잠금을 보유한다 |
| `crates/tray/src/single_instance.rs` | `acquire` | `Acquire`. open과 `try_lock`은 한 단계, 배타성은 OS 파일 잠금 |
| `crates/tray/src/message_loop.rs` | `run` | `LeaveLoop`. `WM_QUIT`, 대기 실패, `wake() == false` |
| `crates/tray/src/ui.rs` | `run` | `MakeItems`, `SetHandler`, `Build`, `Spawn`, `DropTray`, `Click`, `ExitClick`, `ApplyReply`. UI 스레드 하나, 선택·응답 하나가 한 단계 |
| `crates/tray/src/ui.rs` | `Items` | `ActMenu`, `ViewApply`, `ShowFailure`, `ClearFailure` |
| `crates/tray/src/worker.rs` | `spawn` | `Receive`, `Tick`, `ProcessEnd`. 채널 FIFO, 수행 전에 `handled` 기록 |
| `crates/tray/src/worker.rs` | `perform` | `Perform`. 결과와 `Failure` 전송이 한 단계 |
| `crates/tray/src/worker.rs` | `refresh` | `act`: `ReadRun`, `ReadScm`. `view`: `Query`, `Probe`. 조회 사이에 밖의 상태가 바뀔 수 있다 |
| `crates/tray/src/worker.rs` | `refresh`, `read_config` | `args`: 해석 종료 뒤 파일 읽기 여부를 별도로 기록한다. `probe`: 한 번 조회한 SCM·설정 결과에서 시작해 필요할 때만 요청하고 응답 판정 후 snapshot을 만든다. 파일 내용과 상태 줄 문법은 각각 성공 여부로 받는다. |
| `crates/tray/src/rules.rs` | `split_command, config_path` | ParseStep은 이스케이프 판정 후 따옴표 전환·공백·일반 문자를, ConfigStep은 옵션과 값을 읽는다. 인용부 분리(QuotedToken)나 중복 경로 허용(UniqueConfig)은 다른 설정을 읽게 한다. |
| `crates/tray/src/worker.rs` | `probe_readyz` | ProbeStep은 요청 전송 2단위·상태 줄 3단위 안에서 LF와 올바른 200 응답을 확인한다(ProbeComplete). 미완료를 성공으로 보면 준비 표시가 틀린다. |
| `crates/tray/src/rules.rs` | `Pending` | `Click`의 gate, `ApplyReply`의 `answer` |
| `crates/tray/src/rules.rs` | `State` | `Probe`의 `from_service`, `ViewMenu`의 `enabled` |
| `crates/tray/src/registry.rs` | `set_sign_in` | `Perform`의 `sign`, `ReadRun`의 `sign_in` 읽기 |

## 실패 판정

1. `statechart`의 최단 경로를 한 단계씩 위 표의 코드와 대조한다.
2. 코드가 그 순서를 허용하면 제품 결함이다. invariant나 모델을 약하게 만들지 말고 코드의 말로 보고한다. 제품 코드는 요청이 있을 때만 고친다.
3. 코드가 막는 순서면 모델 오류다. 빠진 guard나 잘못 묶은 단계를 고친다.
4. 파싱·도구 오류는 검사 결과가 아니다.
5. 통과는 위 상한 안의 모델에 대한 것이다. 실제 메뉴·SCM·레지스트리 확인을 대신하지 않는다.

## 검사가 실패할 수 있는지 확인

`Tray.tla` 머리의 `\* fault:` 줄마다 `Break` 값 하나가 해당 invariant를 깨야 한다. 실행기가 이를 확인한다.

`--scratch`는 `scratch.json`에 따라 `crates/tray/src/rules.rs` 사본에서 `State::enabled`의 중지 허용 상태에 `Starting`을 추가한다. 서비스가 시작 중인데 중지 메뉴가 켜져 `maps_states_and_enable_table`이 실패하고, 복원하면 통과해야 한다. 모델에서도 시작 중 상태를 표시할 때 `stop_while_starting`이 `MenuFollowsState`를 깨야 한다.

## 동기화

코드 대응 표의 파일이 동기화 커밋 뒤에 바뀌면 `git diff <동기화 커밋> -- crates/tray/src`로 확인한다.

1. 바뀐 guard·순서·원자성 경계를 모델과 표에 반영한다. 새 상태 기계는 시나리오나 동작으로 넣고, 넣지 않으면 "넣지 않은 것"에 적는다.
2. 새 invariant에는 `Break` 값과 `\* fault:` 줄을 함께 추가한다.
3. 실행 명령을 돌려 통과와 모든 fault의 위반을 확인한다. 상태 수는 30,000 미만으로 유지한다.
4. 모델이 그 커밋의 코드를 설명한다고 확인한 뒤에만 동기화 커밋을 옮긴다.
