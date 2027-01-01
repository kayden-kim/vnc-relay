---
name: verify-reload
description: 설정 자동 재로드와 설정 편집(파일 감시, 알림·debounce·polling, 시작 기준선, `ReloadService` 검증·게시, 설정 API의 파일 저장, ticket 키·TLS 파일 갱신)의 겹치는 순서를 TLA+ 모델로 검사한다. `file_watch.rs`, `file_watch/feed.rs`, `reload/service.rs`, `reload/snapshot.rs`, `reload/ticket_keys.rs`, `management/config.rs`, `config_edit.rs`, `serve.rs`의 시작·종료 순서를 바꾼 뒤, "저장한 설정이 적용되지 않는다", "거절된 설정이 적용됐다", "PATCH가 직접 고친 파일을 덮었다", "종료 중에 재로드가 실행됐다"를 조사할 때, 이 모델이 아직 코드와 맞는지 확인할 때 쓴다.
---

# 설정 재로드와 설정 편집 검사

파일에 저장한 올바른 설정은 결국 실행 중인 값이 되고, 거절한 값은 게시되지 않아야 한다. 깨지면 관리자가 지운 허용 주소·ticket 키·인증서가 계속 쓰이거나, 직접 저장한 파일이 사라진다.

감시 작업, 설정 API 요청, 파일을 저장하는 외부 프로세스가 서로 기다리지 않고 움직인다. 시험 몇 개로는 이 순서를 다 확인할 수 없어서 `ReloadConfig.tla`로 모두 탐색한다.

## 실행

검증 원본은 `tests/formal/reload/`에 있다.

- 모델·설정: [`ReloadConfig.tla`](../../../tests/formal/reload/model/ReloadConfig.tla), [`ReloadConfig.cfg`](../../../tests/formal/reload/model/ReloadConfig.cfg), [`Patch.cfg`](../../../tests/formal/reload/model/Patch.cfg), [`Files.cfg`](../../../tests/formal/reload/model/Files.cfg), [`view.mjs`](../../../tests/formal/reload/model/view.mjs)
- 실행 명세 [`manifest.json`](../../../tests/formal/reload/manifest.json), 코드 대조 기록 [`coverage.json`](../../../tests/formal/reload/coverage.json), 제품 코드 변형 [`scratch.json`](../../../tests/formal/reload/scratch.json)
- [입력 변경과 재사용](../../../docs/how-to/set-up-and-verify.md#상태-전이-검사)

저장소 루트에서 실행한다.

```shell
uv run --script scripts/formal_tlc.py reload
```

기본 명령은 `Break = "none"`으로 `Patch.cfg`와 `Files.cfg`에서 수렴을 각각 확인하고 `ReloadConfig.cfg`에서 나머지 속성을 검사한다. 한 반례가 다른 검사를 가리지 않도록 실행을 나눴다. `fault:`의 고장 검출과 [대상 표](#대상-코드와-모델)의 파일 변경 검사도 실행한다.

| 종료 코드 | 뜻 | 할 일 |
| ---: | --- | --- |
| 0 | 모델이 통과했고 대상 코드가 그대로다 | 없음 |
| 1 | 속성이 깨졌거나 고장을 잡지 못했다 | [실패를 읽는 법](#실패를-읽는-법) |
| 2 | 모델은 통과했지만 대상 코드가 바뀌었다 | [코드가 바뀌었을 때](#코드가-바뀌었을-때) |

## 상태 기계 목록

| 상태 기계 | 상태 | 모델의 변수 |
| --- | --- | --- |
| 시작 기준선 (`StartupFileStore`) | 읽은 bytes 보관 → `finish` 뒤 디스크 읽기 | `boot`, `held` |
| 시작 순서 (`serve::start`) | 설정 읽기 → OS 감시 등록 → 키·TLS 파일 읽기 → 기준선 → 감시 실행, 실패하면 종료 | `boot` |
| 감시 episode (`ReloadWatcher`) | idle → 조용한 창 Q → 간격 G → 읽기 → 검증 → 게시 → idle, 종료 | `wpc` |
| 알림 큐 (`ChangeQueue`) | generation·놓친 wake·처리한 generation | `wake`, `dirty` |
| 감시 상태 (`notify_failed`) | 정상 ↔ 등록 실패(poll tick마다 재시도) | `notify`, `failed` |
| poll 기준 (`processed`, `watched`) | 검증에서 실제로 읽은 내용으로 파일별 비교 기준 갱신 | `hashes`, `proc`, `watched` |
| PATCH 뒤 재검사 (`patch_pending`) | 저장 성공 → 재검사 필요 → 감시가 후보 처리 → 재검사 완료 | `pending` |
| 후보 판정 (`handle_config_from`) | Applied, Rejected, RestartRequired, Unchanged, Discarded | `ApplyCommit` |
| 게시 snapshot (`snapshot::Cell`) | 설정·인증서·키가 한 번에 바뀌는 세대 | `pub`, `checked` |
| 감시 대상 확장 (`candidate_paths`) | 거절한 후보가 가리키는 파일도 감시 | `cpaths` |
| 설정 편집 (`patch`, `replace_file`) | GET → 잠금·검증 → 임시 파일 → 마지막 revision 확인 → rename → 게시 | `ppc` |
| 종료 veto | 감시 정지 → 감시 작업 종료 → `close` | `stop`, `closed` |

`ConfigFileState`(`classify_file`)와 `LastReload`는 위 상태에서 계산하거나 기록만 하는 값이라 모델에 두지 않았다.

## 지켜야 할 속성

| 속성 | 뜻 | 깨지면 |
| --- | --- | --- |
| `Converged` (`PatchConverged`: 편집 시나리오, `FileConverged`: 그 외 전부) | 감시가 할 일이 없고 디스크가 올바르면 실행 값이 디스크와 같다 | 저장한 변경이 다음 변경까지 적용되지 않는다 |
| `StartupBytes` | 시작 때 읽은 내용이 최초 비교 기준이다 | 시작 중 저장을 놓친다 |
| `CandidateWatched` | 해석한 후보가 가리키는 경로를 감시 대상으로 넘긴다 | 거절 뒤 파일을 고쳐도 재검증하지 않는다 |
| `NeverInvalid` | 잘못된 파일이나 재시작이 필요한 값은 게시되지 않는다 | 거절해야 할 키·인증서·listener 설정으로 동작한다 |
| `Atomic` | 게시한 설정과 키·인증서는 함께 검증한 한 쌍이다 | 새 설정이 옛 키나 인증서와 섞인다 |
| `NoStaleCommit` | 조용한 창 뒤에 알림이 온 후보는 게시하지 않는다 | 저장 중인 중간 상태를 게시한다 |
| `NoPublishAfterStop` | 감시 정지 뒤에는 감시가 게시하지 않는다 | 종료 중에 설정이 바뀌고 event가 남는다 |
| `NoWriteAfterClose` | `close` 뒤에는 PATCH가 파일을 쓰지 않는다 | `server_stopped` 뒤에 파일이 바뀐다 |
| `NoClobber` | PATCH는 마지막 revision 확인 전의 외부 저장을 덮지 않는다 | 관리자가 직접 고친 설정이 사라진다 |
| `StartupQueued` | 키·TLS 파일을 읽은 뒤의 저장은 알림 큐에 남는다 | 시작 직후 교체한 인증서가 poll 주기까지 늦어진다 |
| `RetryHeals` | 감시 등록 실패는 poll tick에서 다시 시도한다 | 알림이 다시 살아나지 않는다 |

## 알림을 놓쳤을 때의 수렴

두 검사 모두 감시가 처리할 일이 없을 때 올바른 파일과 실행 값이 일치하는지 본다. 모든 실행이 그 상태에 도달한다는 보장은 아니다. OS 알림이 없어도 다음 두 경우에는 `Tick`이 검사를 시작해야 한다.

1. `PatchConverged` — 실행 값과 비교 기준이 A인 상태에서 PATCH가 B를 저장한다. 외부에서 다음 poll 전에 A를 복원하면 파일은 비교 기준과 같지만 실행 값은 B다. `PatchCommit`은 서비스 잠금 안에서 `pending`을 켠다. `Tick`은 이 표시만으로도 재검사를 시작한다. 감시가 같은 잠금 안에서 후보를 처리해야 `ApplyCommit`이 표시를 끈다. 후보를 버린 경우나 앞선 검사의 `Refresh`에서는 끄지 않는다.
2. `FileConverged` — 설정을 B로 저장한다. `ApplyRead`가 보조 파일 k1을 읽고, `ApplyValidate`가 일시적으로 잘못된 내용을 읽은 뒤 파일이 k1로 돌아온다. `Refresh`는 최초의 k1이 아니라 검증이 거절한 내용을 비교 기준으로 삼는다. 다음 poll에서 k1을 발견해 B를 다시 검증한다. 중간 내용이 올바른 다른 키여도 같은 방식으로 복원을 발견한다.

## 대상 코드와 모델

`just formal --subsystem reload`로 강제 실행하고 `just formal-sync --subsystem reload`로 동기화 커밋 이후의 코드를 대조한다. 코드 대조 기록의 `covers`는 이 문서의 전이 설명과 함께 관리한다. 코드와 대조한 뒤에만 `sync_commit`을 갱신한다.

`formal_tlc.py`는 `coverage.json`의 경로를 기준으로 코드를 비교한다.

| 파일 | 함수 | 모델 동작 | 한 단계인 근거·가정 |
| --- | --- | --- | --- |
| `src/serve.rs` | `fn start` | `BootReadConfig`, `BootRegister` | 설정 읽기 뒤 등록한다. 그사이 설정 저장은 알림이 없고 poll이 찾는다 |
| `src/serve.rs` | `fn listen_until_shutdown` | `BootReadAux`, `BootBaseline`, `Stop`, `Close` | 기준선 뒤 `files.finish()`. 종료는 `watch_stop` → 감시 작업 join → `close` |
| `crates/adapters/src/file_watch.rs` | `fn register` | `BootRegister` | 디렉터리 등록 뒤의 event는 큐에 남는다 |
| `crates/adapters/src/file_watch.rs` | `fn into_watcher` | `BootBaseline` | `StartupFileStore`의 보관 bytes를 hash한다 |
| `crates/adapters/src/file_watch.rs` | `fn held_or` | `BootReadConfig`, `BootReadAux`, `BootBaseline` | 처음 읽은 bytes를 `finish`까지 반복한다 |
| `crates/adapters/src/file_watch.rs` | `fn on_wake` | `Wake` | 처리한 generation과 다를 때만 episode를 연다 |
| `crates/adapters/src/file_watch.rs` | `fn on_tick` | `Tick` | 감시 작업 하나가 순서대로 실행한다 |
| `crates/adapters/src/file_watch.rs` | `fn read_poll` | `Tick` | 캐시한 `watched`만 읽는다 |
| `crates/adapters/src/file_watch.rs` | `fn poll_check` | `PollDiff`, `Tick` | `processed`와 다르거나 PATCH 뒤 재검사가 필요하면 검사를 시작한다 |
| `crates/adapters/src/file_watch.rs` | `fn episode` | `Quiet`, `WatcherExit` | Q와 G는 시간이 아니라 순서로만 모델링한다 |
| `crates/adapters/src/file_watch.rs` | `fn apply` | `ApplyRead`, `ApplyValidate`, `ApplyCommit` | 서비스 잠금 하나를 끝까지 쥔다. 외부 저장은 막지 않는다 |
| `crates/adapters/src/file_watch.rs` | `ValidationFileStore::record` | `ApplyValidate` | 후보가 거절돼도 검증에서 실제로 읽은 값이나 읽기 실패를 `hashes`에 반영한다 |
| `crates/adapters/src/file_watch.rs` | `fn refresh_watch_set` | `Refresh` | `apply`에서 잠금을 놓은 뒤 `current_watched`가 다시 잠근다. 그 사이 PATCH가 가능하다 |
| `crates/adapters/src/file_watch/feed.rs` | `fn offer_event` | `Event`, `NotifyFail` | 감시 대상 이름의 event만 generation을 올린다 |
| `crates/app/src/reload/service.rs` | `fn prepare_candidate` | `PatchStart` | PATCH는 원래 파일 저장소를 사용한다 |
| `crates/app/src/reload/service.rs` | `fn prepare_from` | `ApplyValidate`, `PatchStart` | 전달받은 저장소에서 TLS·키 파일을 읽는다 |
| `crates/app/src/reload/service.rs` | `fn patch_pending` | `PollDiff` | 감시가 처리하지 않은 PATCH 저장이 있는지 확인한다 |
| `crates/app/src/reload/service.rs` | `fn handle_config_from` | `ApplyValidate`, `ApplyCommit` | `is_current`가 거짓이면 아무 상태도 바꾸지 않는다. 해석한 후보는 거절해도 `candidate_paths`를 바꾼다 |
| `crates/app/src/reload/service.rs` | `fn commit_prepared` | `PatchCommit` | 게시할 차이가 없어도 PATCH 저장 성공을 표시한다 |
| `crates/app/src/reload/service.rs` | `fn acknowledge_patch` | `ApplyCommit` | `Discarded`가 아니면 잠금을 놓기 전에 표시를 끈다 |
| `crates/app/src/reload/service.rs` | `fn commit_if` | `ApplyCommit`, `PatchCommit` | snapshot 하나를 교체한다 |
| `crates/app/src/reload/snapshot.rs` | `fn publish_if` | `ApplyCommit`, `PatchCommit` | 설정 쓰기 잠금 안에서 veto를 다시 본다 |
| `crates/app/src/reload/ticket_keys.rs` | `fn load` | `ApplyValidate`, `PatchStart` | 켠 역할의 키를 후보에 함께 담는다 |
| `crates/app/src/management/config.rs` | `fn patch` | `PatchStart`, `PatchCheck`, `PatchRename`, `PatchCommit` | 서비스 잠금 하나를 끝까지 쥔다 |
| `crates/app/src/management/config.rs` | `fn get` | `PatchGet` | 서비스 잠금 안에서 파일과 revision을 읽는다 |
| `crates/adapters/src/config_edit.rs` | `fn replace_file` | `PatchCheck`, `PatchRename` | 마지막 확인과 rename 사이의 저장은 보장 밖(Q178)이라 `late`로 표시한다 |
| `crates/adapters/src/tls.rs` | `fn acceptor` | (`Atomic`의 전제) | 연결마다 그때의 snapshot에서 acceptor를 가져온다 |

### 검사하는 범위

| 시나리오 (`sc`) | 외부 저장 | 그 밖의 동작 | 알림 |
| --- | ---: | --- | --- |
| `startup` | 2 | 시작 거절 | 정상, 죽음 |
| `run` | 정상 2, 죽음 3 | 감시 정지, 등록 실패와 복구 1번, `a2`가 처음부터 잘못된 경우 | 정상, 죽음 |
| `edit` | 1 | GET·PATCH 1번, 감시 정지, `close` | 정상, 죽음 |

파일은 설정 1개와 키·인증서 2개, 내용은 올바른 설정 3개(하나는 다른 파일을 가리킨다)·재시작 필요·parse 실패, 올바른 키 2개·잘못된 내용이다. 통과는 이 범위 안에 반례가 없다는 뜻이며 증명은 아니다.

### 다루지 않는 것

- 시간 상한(적용 지연 D, Q·G·Dp). 순서만 본다.
- 크기와 수정 시각이 같은 저장, hash 충돌, 파일 삭제와 읽기 권한 오류(`read_poll`의 오류 처리), symlink.
- wake 채널 overflow와 rescan. 놓친 알림으로만 근사한다.
- 임시 파일 생성·권한·sync 실패, rename 뒤 전원 장애.
- TOML 편집이 원문 bytes를 지키는지, 검증 규칙 자체, 차단 목록 게시 뒤 연결 정리(`verify-matching`).
- IP 정보 DB 다시 읽기와 로그 파일 다시 열기(`reopen_log`).
- TLS 파일 쌍의 내용 불일치처럼 두 파일을 각각 읽는 사이의 교체. 파일 하나로 합쳐 모델링했다.
- 같은 경로를 여러 번 읽어 결과가 다른 경우와 ticket 키 파일의 읽기 길이 제한. 모델은 검증할 때 참조 파일 하나를 한 번 읽는다.

## 실패를 읽는 법

`statechart` 스킬로 실행이 남긴 모델·설정 결과를 빠짐없이 읽는다. 통과 결과와 고장별 반례 모두 해당한다. 상태 이름은 `--view tests/formal/reload/model/view.mjs`로 표시한다. 사용법은 그 스킬을 따른다.

그다음 반례의 단계를 대상 표를 따라 코드와 하나씩 맞춘다.

- **모든 단계가 코드에서 가능하면 코드의 버그다.** `file_watch.rs`의 `mod tests`나 `management/config/tests.rs`에서 같은 순서를 만들어 먼저 실패시킨다. 예외를 추가해 통과시키지 않는다. 수정 요청이 없으면 반례를 보고한다.
- **코드에서 불가능한 단계가 있으면 모델의 오류다.** 그 단계를 막는 줄을 찾아 모델에 옮긴다. 못 찾으면 코드의 버그로 다룬다.
- **고장을 잡지 못했다고 나오면** 모델이 그 동작을 더는 거치지 않거나 속성이 너무 약하다. 통과 결과도 믿지 않는다.
- 수렴 반례가 달라지면 [알림을 놓쳤을 때의 수렴](#알림을-놓쳤을-때의-수렴)과 실제 코드의 처리 순서를 대조한다.

## 코드가 바뀌었을 때

1. `formal_tlc.py`가 표시한 파일의 diff를 읽고, 잠금 구간·veto 조건·읽는 순서·감시 대상이 달라졌는지 본다.
2. 달라졌으면 `ReloadConfig.tla`의 동작과 대상 표를 코드에 맞춘다. 단계의 경계는 코드에서 다른 쪽이 끼어들 수 있는 지점이어야 한다. 새 조건에는 그 조건을 뺀 `Break` 값과 `\* fault:` 주석을 더한다.
3. 다시 실행한다. 상태가 3만 개를 넘으면 `Init`의 저장 횟수를 확인한다.
4. 코드를 커밋한 뒤, 모델이 그 커밋의 코드를 설명한다고 확인했을 때만 동기화 커밋을 그 해시로 바꾼다. 종료 코드를 0으로 만들려고 해시만 옮기지 않는다.

## 검출력 확인

`uv run --script scripts/formal_tlc.py reload --scratch`로 격리한 사본에서 `scratch.json`의 변형을 하나씩 적용한다. 각 변형에서 지정한 Rust 시험이 실패하고 원복 뒤 통과해야 한다. 모델의 고장은 별도로 주입한다. Rust를 모델로 자동 번역하지 않는다.

| 고장 | 제거한 처리 | 기대하는 반례 |
| --- | --- | --- |
| `no_stop_veto` | `apply`에서 감시 정지 확인 생략 | 검증 뒤 감시를 정지해도 게시한다(`NoPublishAfterStop`) |
| `revert_patch` | `commit_prepared`에서 PATCH 뒤 재검사 표시 생략 | PATCH 저장 뒤 원본 복원을 놓친다(`PatchConverged`, `Patch.cfg`) |
| `revert_files` | `apply`에서 `ValidationFileStore` 대신 원래 저장소로 검증 | 검증 중 잠시 바뀐 보조 파일의 복원을 놓친다(`FileConverged`, `Files.cfg`) |
