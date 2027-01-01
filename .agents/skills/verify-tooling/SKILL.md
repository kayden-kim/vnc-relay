---
name: verify-tooling
description: 개발 도구(`xtask`), `scripts/`, 시험 도구(`crates/testkit`), 도움말 실행 코드(`web/help`)의 상태 기계를 TLA+ 모델로 검사한다. `cargo xtask gate`·`scenarios`의 결과 판정과 출력·표식 parser, 진행 표시줄, `xtask ticket keys`·`package`, CDP client와 시험 proxy, 시험 서버 기동 재시도, 도움말 검색·단축키·언어 선택, 디자인 시안 대조 스크립트를 바꾼 뒤, "gate가 실패했는데 통과라고 한다", "키 파일이 덮어써진다", "브라우저 프로세스가 남는다", "검색 결과가 늦게 바뀐다"를 조사할 때, 이 모델이 아직 코드와 맞는지 확인할 때 쓴다.
---

# 도구·시험 도구·도움말 실행 코드의 상태 기계 검사

도구가 틀리면 제품의 실패가 통과로 보이고, 개발자의 파일이 바뀌고, 프로세스가 남는다. 이 모델은 그런 순서를 끝까지 탐색한다. 모델 `Tooling.tla` 하나에 서로 상태를 나누지 않는 시나리오 22개가 있다.

## 실행

저장소 루트에서 실행한다. Java 11 이상과 `uv`가 필요하다.

```shell
uv run --script scripts/formal_tlc.py tooling
```

[정상 설정](../../../tests/formal/tooling/model/Tooling.cfg)의 모든 상태를 검사하고, [모델](../../../tests/formal/tooling/model/Tooling.tla)의 `\* fault:` 줄마다 그 고장을 넣어 적힌 속성이 깨지는지 확인한다. 결과는 통과든 위반이든 모두 `statechart` 스킬로 읽는다.

[실행 명세](../../../tests/formal/tooling/manifest.json) · [소스 변형](../../../tests/formal/tooling/scratch.json) · [입력 변경과 재사용](../../../docs/how-to/set-up-and-verify.md#상태-전이-검사). `just formal --subsystem tooling`으로 강제 실행하고 `just formal-sync --subsystem tooling`으로 대조 대상을 확인한다. [코드 대조 기록](../../../tests/formal/tooling/coverage.json)의 `covers`는 이 문서의 전이 설명과 함께 관리한다. 코드와 대조한 뒤에만 `sync_commit`을 갱신한다.

## 지켜야 할 속성

| 시나리오 | 속성 | 깨지면 |
| --- | --- | --- |
| gate | `GateStopsAtFirstFailure`, `GatePassMeansAllPassed` | 실패한 저장소가 완료 검사를 통과한다 |
| testout | `ResultBelongsToRunningTarget` | 다른 target의 결과가 시나리오 보고서에 들어간다 |
| marker | `MarkerOnlyOnTestFunction`, `MarkerNeverDropped` | 검증하지 않은 시나리오가 연결되거나 잘못 쓴 표식이 조용히 사라진다 |
| spec | `IdsOnlyFromAcceptanceText` | 예시나 다른 절의 ID가 시나리오로 센다 |
| screen | `StatusErasedBeforeText`, `NoStatusOnPartialLine`, `DrawnMatchesTerminal` | 진행 표시줄이 로그를 덮거나 지운다 |
| keys | `KeysNeverOverwrite`, `FailedKeysLeaveNoHalfPair` | 기존 개인키를 잃거나 짝 없는 키가 남는다 |
| package | `ArchiveHoldsOnlyThisRun`, `FailedNoticesWriteNoArchive` | 이전 파일이나 고지가 틀린 배포 묶음이 나간다 |
| cdp | `CdpReturnsOwnReply`, `CdpRetriesOnlyEvaluate`, `CdpNetworkRingBounded` | 시험이 다른 응답을 읽거나 입력이 두 번 실행된다 |
| nav | `NavigationReturnsNewDocument` | 이전 문서를 검사하고 통과한다 |
| browser | `NoOrphanBrowser` | 패닉한 시험이 Chromium 프로세스를 남긴다 |
| serve | `ServeRetriedOnlyOnBindFailure`, `ServeSpawnsBounded`, `ReadyLogIsOwnAttempt` | 진짜 기동 실패가 가려지거나 이전 시도의 로그를 검사한다 |
| proxy | `OnceFaultUsedOnce`, `InjectedNeverForwarded`, `HeldResponseWaitsForRelease`, `ShutdownJoinsProxyWorkers` | 브라우저 시험의 주입 조건이 말과 다르거나 thread가 남는다 |
| framing | `ProxyOkOnlyWhenComplete` | 잘린 응답이 정상 응답으로 전달된다 |
| ansi | `AnsiDropsOnlyControl` | ConPTY 출력의 경고 줄이 사라지거나 제어 문자가 섞인다 |
| block | `ArchivedLogIsTheHeldFile` | 로그 실패 시험이 relay가 쓰지 않는 파일을 검사한다 |
| popup | `PopupReturnsFocus` | 단축키 도움말을 닫으면 keyboard 위치를 잃는다 |
| search | `SearchLoadsOneAtATime`, `SearchResultsNeedSections`, `SearchReopenRetries` | 검색 자료를 겹쳐 받거나, 없는 자료로 결과를 보이거나, 실패에서 벗어나지 못한다 |
| lang | `RootHonoursSavedChoice`, `RootGoesToExistingBook` | 고른 언어가 무시되거나 없는 책으로 이동한다 |
| history | `HealthyGitNeverUnavailable`, `GitBatchReaped` | 시안 대조가 수동 확인으로 잘못 넘어가거나 `git` 프로세스가 남는다 |
| publish | `CompareEntryImpliesBothSides`, `CheckModeWritesNothing` | 한쪽이 오래된 비교 화면을 보이거나 검사 모드가 파일을 바꾼다 |
| scenes | `SceneEndsAtItsOwnTag` | 시안 장면의 변경을 놓친다 |
| pane | `PaneShowsSelection`, `PaneNavigationIsUndone` | 비교 화면이 선택과 다른 페이지를 보인다 |

## 대상 코드와 모델

`formal_tlc.py`가 `coverage.json`의 파일을 동기화 커밋과 비교한다. 한 단계의 경계는 코드에서 다른 것이 끼어들 수 있는 지점이다.

| 파일 | 함수 | 모델 동작 | 한 단계인 근거 |
| --- | --- | --- | --- |
| `xtask/src/gate.rs` | `run` | `GateNext` | 검사 하나가 끝나야 다음을 시작한다. 여섯 검사를 셋으로 줄였다 |
| `xtask/src/scenarios/test_run.rs` | `OutputParser::feed` | `OutNext` | 출력 한 줄 |
| `xtask/src/scenarios/markers.rs` | `scan`, `flush` | `MarkNext`, `Flushed` | token 하나. `mod`·`{`·`}`·`;`는 항목 경계 하나로 본다 |
| `xtask/src/scenarios/spec.rs` | `parse` | `SpecNext` | Markdown 한 줄 |
| `xtask/src/progress.rs` | `Screen::frame`, `write_frame`, `StatusLine::end_tests` | `Frame`, `ScrNext` | 화면 `Mutex`를 쥔 채 frame을 만들고 stderr에 쓴다. ticker thread와 호출 thread가 같은 잠금을 쓴다 |
| `xtask/src/ticket.rs` | `write_keys`, `write_new`, `discard` | `KeyNext` | 파일 시스템 호출 하나. 다른 프로세스는 검사와 생성 사이에 파일을 만들 수 있다 |
| `xtask/src/package.rs` | `run` | `PkgNext` | 단계마다 하위 프로세스나 파일 작업 하나 |
| `crates/testkit/src/cdp.rs` | `Browser::command` | `CdpNext` | WebSocket message 하나 |
| `crates/testkit/src/cdp.rs` | `Browser::navigate`, `Browser::wait` | `NavNext` | CDP 질의 한 번. 브라우저의 commit·load는 그 사이에 일어난다 |
| `crates/testkit/src/dashboard_cdp.rs` | `Browser::reload` | `NavNext` | 위와 같다 |
| `crates/testkit/src/cdp.rs` | `Browser::start`, `StartingBrowser::take`, `Drop for StartingBrowser`, `Drop for Browser` | `BrNext` | 소유권 이동은 `take` 한 번이다 |
| `crates/testkit/src/live.rs` | `Server::start_transformed`, `restart_on_fresh_ports`, `Drop for Server` | `SrvNext`, `SrvRetry` | 자식 상태 확인 한 번 |
| `crates/testkit/src/dashboard_proxy.rs` | `Proxy::start`, `exchange`, `forward`, `pause`, `Proxy::shutdown` | `PxNext` | 규칙 선택·제거는 `rules` 잠금 하나. 연결마다 thread 하나 |
| `crates/testkit/src/lib.rs` | `loopback::connect`, `loopback::connect_timeout`, `loopback::ephemeral` | `PxNext` | 요청을 보내기 전 Windows 자동 포트 할당 오류 10055에 한해 새 소켓으로 한 번 더 연결한다. 최종 연결 실패는 해당 요청만 끝낸다. 모델은 오류 번호와 시간 대신 재시도 가능 여부를 구분한다. |
| `crates/testkit/src/dashboard_proxy.rs` | `final_head`, `response_bytes`, `request_bytes` | `FrNext` | 중간 응답(101 제외) 한 번, 최종 헤더, 본문 두 조각까지, 끝 청크 또는 EOF. 전송 코딩과 길이 0이 함께 오면 전송 코딩을 따른다. |
| `crates/testkit/src/log_reopen.rs` | `plain` | `AnsiStep` | 문자 하나. CSI·OSC 외에 문자 집합 지정의 중간 바이트 1~2개와 끝 바이트를 구분한다. |
| `crates/testkit/src/log_reopen.rs` | `block_path` | `BlkNext` | `rename`, `create_dir` 하나. relay의 watcher가 그 사이에 파일을 다시 만든다 |
| `web/help/theme/help.js` | `setupShortcuts` | `PopNext` | `MutationObserver` 콜백 하나 |
| `web/help/theme/help.js` | `setupSearch`(`load`, `render`, `openSearch`, `closeSearch`) | `SeNext`, `Opened`, `Rendered` | JavaScript 콜백 하나와 그 microtask |
| `web/help/theme/help.js` | `setupLanguageLink`, `saveLanguage` | `LangNext` | click 콜백 하나 |
| `web/help/site/assets/lang.js` | `savedLanguage`, `saveLanguage`, `languageFromPreferences` | `LangNext` | 문서 하나의 module 실행 |
| `scripts/design_check.py` | `History.object`, `History.close`, `main` | `HsNext`, `HsRequest`, `HsClose` | `cat-file --batch` 요청 하나 |
| `scripts/design_check.py` | `Scenes.handle_starttag`, `Scenes.handle_endtag` | `ScnNext` | 태그 하나 |
| `scripts/design_catalog.py` | `main`, `emit`, `check_output` | `PubNext` | 파일 묶음 하나 쓰기. 각 단계는 실패할 수 있다 |
| `scripts/catalog_compare.html` | `renderPane`, `loadPane` | `PnNext` | 비교 화면 선택과 로드 완료는 별개다 |

## 범위와 빠진 것

각 시나리오는 작은 범위만 탐색한다. 검사 3개, 출력 줄 4개, 표식 token 5개(표식 2개까지), 스펙 줄 5개, 화면 사건 5개, CDP 이벤트·재시도 4번, proxy 연결 2개와 once 규칙 1개, ANSI 조각 3개, 검색 사건 5번과 요청 3개, 중첩 장면 깊이 3이다. 통과는 이 범위에 반례가 없다는 뜻이다.

다루지 않는 것:

- 개별 시험 스크립트(`scripts/test_*.py`, `tests/`, `web/dashboard/tests/`)와 `testkit`의 시험 흐름(`shutdown.rs`, `distribution.rs`, `log_reopen::exercise_failure_and_recovery`). 이들은 대상이 아니라 검사 자체다.
- 입력만으로 결과가 정해지는 문자 단위 parser: `markers.rs`의 `lex`, `coverage.rs`의 `parse_export`, `ticket.rs`의 base64url, `help_site/html.rs`, `help_site/checks.rs`, `tokens/front_matter.rs`·`screen_css.rs`, `docs_check.py`, `design_implementation.py`, `help.js`의 `chapterSections`·`excerpt`. 단위 시험이 있거나 생성 입력으로 검사하는 편이 낫다.
- 순환 검사만 있는 재귀: `design_sources.py`의 include, `design_catalog.py`의 token `resolve`.
- 분기 없이 `?`로 이어지는 명령 순서: `coverage`, `notices`, `tokens`, `help-site`, `help-serve`, `dashboard-serve`, 요청마다 독립인 `static_server.rs`.
- 표시만 바꾸는 코드: `progress.rs`의 `due_line` 간격, `catalog.html`의 테마·미리보기 크기, `help.js`의 목차 `aria-expanded`와 복사 버튼.
- 시간 기한의 길이, 소켓·프로세스·브라우저의 실제 동작, thread panic 뒤의 상태.

## 실패를 읽는 법

`.work/tmp/verification/tooling/<이름>/tlc.log`의 `State 1`부터가 가장 짧은 순서다. `statechart` 스킬로 상태도와 말로 읽는다. 각 상태의 `sc`가 시나리오이고, 위 표의 함수와 단계를 하나씩 맞춘다.

- 모든 단계가 코드에서 가능하면 코드의 버그다. 가장 가까운 시험(`xtask`의 `mod tests`, `scripts/test_*.py`, `testkit`을 쓰는 시험)에서 같은 순서를 재현한다. 속성이나 모델을 느슨하게 바꾸지 않는다.
- 코드가 막는 단계가 모델에 있으면 모델의 오류다. 막는 줄을 찾아 옮긴다. 찾지 못하면 버그로 다룬다.
- 고장이 기대한 속성을 깨지 않으면 모델이 그 동작을 거치지 않거나 속성이 약하다. 통과 결과도 믿지 않는다.

## 코드가 바뀌었을 때

1. `formal_tlc.py`가 알려 준 파일의 `git diff`에서 조건, 순서, 잠금, 소유권 이동이 바뀌었는지 본다.
2. 바뀌었으면 해당 동작과 위 표를 맞추고, 새 조건마다 그 조건을 뺀 `Break` 분기와 `\* fault: <이름> <속성>` 줄, 새 속성이면 `Tooling.cfg`의 `INVARIANT` 줄을 더한다.
3. 새 상태 소유자나 새 상태 기계를 만들었으면 시나리오를 더하거나 빠진 것에 이유를 적는다.
4. 실행해 통과하고 모든 고장이 검출되면, 커밋한 코드를 모델이 설명한다고 확인한 뒤에만 동기화 커밋을 그 해시로 바꾼다.

## 검출력 확인

`--scratch`는 `scratch.json`에 따라 `xtask/src/scenarios/spec.rs` 사본에서 코드 블록을 닫는 기호 수를 여는 기호 수 대신 3과 비교한다. `reads_indented_rows_and_skips_code_examples`는 백틱 4개로 연 블록 안의 백틱 3개 뒤에 예시 행을 둔다. 변경한 사본에서는 블록을 일찍 닫아 `RLY-004`를 실제 시나리오로 세므로 실패하고, 복원하면 통과해야 한다. 모델에서는 `spec_any_fence_closes`가 `IdsOnlyFromAcceptanceText`를 깬다.
