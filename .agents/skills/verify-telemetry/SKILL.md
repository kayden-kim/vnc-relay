---
name: verify-telemetry
description: 운영 로그·로그 파일 다시 열기·최근 로그 버퍼, 접속 출처 통계, 최근 종료 세션, IP 정보 DB 갱신, 메트릭 이력을 TLA+로 검증한다. ops_log.rs, sources.rs, recent_closed.rs, ip_info.rs, ip_db.rs, metrics/history.rs, file_watch.rs의 reopen_log·refresh_ip_db, serve.rs의 sample_history를 바꾸거나 "로그 회전", "출처 집계", "IP DB 갱신", "메트릭 이력"의 동시성·순서를 확인할 때 쓴다.
---

# 운영 정보 검증 (telemetry)

모델: `Telemetry.tla`, 설정: `Telemetry.cfg`. 시나리오 다섯 개(`log`, `src`, `closed`, `ipdb`, `hist`)는 서로 상태를 나누지 않고 `Init`에서 하나를 고른다.

검증 원본은 `tests/formal/telemetry/`에 있다.

- 모델·설정: [`Telemetry.tla`](../../../tests/formal/telemetry/model/Telemetry.tla), [`Telemetry.cfg`](../../../tests/formal/telemetry/model/Telemetry.cfg), [`Rotation.cfg`](../../../tests/formal/telemetry/model/Rotation.cfg), [`view.mjs`](../../../tests/formal/telemetry/model/view.mjs)
- 실행 명세 [`manifest.json`](../../../tests/formal/telemetry/manifest.json), 코드 대조 기록 [`coverage.json`](../../../tests/formal/telemetry/coverage.json), 제품 코드 변형 [`scratch.json`](../../../tests/formal/telemetry/scratch.json)
- [입력 변경과 재사용](../../../docs/how-to/set-up-and-verify.md#상태-전이-검사)

`just formal --subsystem telemetry`로 강제 실행하고 `just formal-sync --subsystem telemetry`로 동기화 커밋 이후의 코드를 대조한다. 코드 대조 기록의 `covers`는 이 문서의 전이 설명과 함께 관리한다. 코드와 대조한 뒤에만 `sync_commit`을 갱신한다.

## 실행

```
uv run --script scripts/formal_tlc.py telemetry
uv run --script scripts/formal_tlc.py telemetry --scratch
```

결과는 통과든 실패든 `statechart` 스킬로 읽는다. 상태 이름은 `--view tests/formal/telemetry/model/view.mjs`로 표시한다. 위반은 코드 용어로 된 최단 경로로, 통과는 상태 이동 그림으로 보고한다.

## 지키는 약속과 깨질 때의 피해

| 불변식 | 약속 | 피해 | 위반을 만드는 fault |
| --- | --- | --- | --- |
| StoppedIsLast | `server_stopped` 뒤에는 줄을 쓰지 않는다 | 종료 확인 도구와 운영자가 종료 시점을 잘못 본다 | `no_stopped_flag` |
| NoMergedLine | 중간에 끊긴 줄 뒤에 다음 기록을 이어 붙이지 않는다 | 실패한 줄과 성공한 줄이 함께 깨진다 | `no_torn_newline` |
| NoBlankLine | 회전 뒤 새 파일의 첫 줄은 빈 줄이 아니다 | 첫 줄을 JSON으로 읽지 못한다 | `carry_torn` (`Rotation.cfg`) |
| RingFollowsFile | 최근 로그 순서는 파일 줄 순서와 같다 | 대시보드와 파일의 사건 순서가 다르다 | `ring_before_lock` |
| RingBounded | 최근 로그는 상한을 넘지 않고 `seq`가 연속이다 | 메모리 증가, 조회 커서 누락 | `ring_no_evict` |
| OneWriteNotice | 쓰기 실패 알림은 한 번이다 | stderr가 넘친다 | `no_failed_latch` |
| OneReopenLinePerStreak | 다시 열기 실패가 이어지는 동안 `log_reopen_failed`는 한 번이다 | Dp마다 같은 줄이 쌓인다 | `no_streak_flag` |
| HandleKept | 다시 열기에 실패해도 이전 파일을 계속 쓴다 | 회전 중 로그 전체 유실 | `drop_handle_on_fail` |
| AttemptNotLost | 수락한 연결의 시도는 보관·대기·용량 초과 중 하나로 남는다 | 출처 통계에서 공격 시도가 사라진다 | `overflow_discards` |
| AttemptOnce | 한 연결의 시도는 한 번만 센다 | 시도 수 부풀림 | `overflow_keeps_pending` |
| StoreSorted | 출처 사건은 시간순이다 | 기간 조회(`partition_point`)가 틀린 개수를 낸다 | `append_unsorted` |
| StoreBounded | 출처 사건은 `CAPACITY`를 넘지 않는다 | 메모리 증가 | `no_store_cap` |
| DroppedBeforeCovers | `dropped_before`는 버린 모든 사건의 시각 이상이다 | 화면이 빠진 구간을 완전한 값으로 보인다 | `dropped_before_overwrite` |
| MetadataMatchesList | 최근 종료 목록과 끝점 메타데이터의 키가 같다 | 항목이 조회에서 빠지거나 메타데이터가 샌다 | `keep_evicted_metadata` |
| ClosedBounded | 최근 종료는 R개 이하다(R=0 포함) | 메모리 증가 | `no_closed_evict` |
| ClosedNewestFirst | `ended_at` 내림차순이다 | 벽시계가 뒤로 가면 순서가 뒤섞인다 | `push_front` |
| ClosedKeepsNewest | 버린 세션은 남긴 세션보다 새롭지 않다 | 방금 끝난 세션이 안 보인다 | `evict_newest` |
| NoMixedPair | 한 파일의 국가·ASN은 함께 바뀐다 | 조회가 새 국가와 옛 ASN을 섞는다 | `swap_one_by_one` |
| FailureKeepsPrevious | 읽기 실패는 직전 DB를 유지한다 | 잘못된 파일 하나로 출처 정보가 사라진다 | `clear_on_failure` |
| ProcessedMeansApplied | 감지기가 처리했다고 기억한 내용은 실제로 읽은 내용이다 | 바뀐 DB를 다시 읽지 않는다 | `processed_from_probe` |
| NoRepeatedDbEvent | 같은 내용의 같은 결과 사건을 연달아 쓰지 않는다 | 로그 반복 | `no_failure_dedup` |
| DayFollowsStride | 24시간 점은 1시간 `seq`가 6의 배수인 점이다(첫 점 포함) | 두 기간의 차트가 어긋난다 | `day_after_hour_push` |
| HistoryBounded | 이력은 360·1440점 이하다 | 메모리 증가 | `history_no_evict` |
| ReadyHasPoint | 준비됨 전에 첫 이력 점이 있다 | 준비 직후 대시보드가 빈 이력을 받는다 | `ready_before_sample` |

## 로그 회전 (`Rotation.cfg`)

`reopen()`은 출력 잠금을 잡은 채 새 핸들을 연다. `torn`이 참이고 다시 연 파일이 비어 있지 않으면 같은 파일일 수 있다. 이때 **이전 핸들로만** LF를 써서 끊긴 줄을 끝낸다. 빈 파일에는 LF가 필요 없다. 핸들을 바꾸면서 `torn`을 지운다. 길이 확인이나 LF 쓰기가 실패하면 `ReopenFail`처럼 이전 핸들을 유지한다.

`Rotation.cfg`는 `NoBlankLine`을 별도로 검사한다. `Telemetry.cfg`의 `NoMergedLine`은 같은 파일을 다시 열 때도 다음 사건이 끊긴 줄과 합쳐지지 않는지 검사한다.

## 범위 대응표

| 파일 | 기호 | 모델 동작 | 잠금·원자 경계 |
| --- | --- | --- | --- |
| `crates/adapters/src/ops_log.rs` | `JsonLinesEventSink::record`, `prepare`, `report_write_result` | `Prepare`, `Commit` | `prepare`는 잠금 밖, `stopped` 확인·링 기록·쓰기는 `output` 뮤텍스 한 구간, 첫 실패 알림은 `failed.swap` |
| `crates/adapters/src/ops_log.rs` | `write_record`, `Output::torn` | `Write` | `output` 뮤텍스 안 |
| `crates/adapters/src/ops_log.rs` | `JsonLinesEventSink::reopen` | `ReopenOk`, `ReopenFail` | `output` 뮤텍스 한 구간 |
| `crates/adapters/src/ops_log.rs` | `RecentLogs::record` | `RingPush` | `output` 뮤텍스 안에서 `inner` 뮤텍스 |
| `crates/adapters/src/file_watch.rs` | `reopen_log` | `ReopenOk`, `ReopenFail`의 임의 시점 실행 | 알림·Dp 타이머, 재로드 루프와 별개 |
| `crates/app/src/sources.rs` | `SourceStats::record`, `plan` | `Accept`, `Finish`, `Session` | 첫 `store` 잠금: hold·settle. `lookup.find`는 잠금 밖 |
| `crates/app/src/sources.rs` | `Store::insert` | `Flush`, `Insert` | 둘째 `store` 잠금 |
| `crates/domain/src/recent_closed.rs` | `List::push` | `PushClosed` | 호출자의 registry 잠금 |
| `crates/app/src/relay.rs` | `recent_metadata`와 `recent.push` 두 곳 | `PushClosed` | registry 뮤텍스 한 구간 |
| `crates/app/src/ip_info.rs` | `IpInfoService::read_keys`, `settle`, `IpLookup::set_all` | `Settle`, `Swap2`(fault 전용) | `states` 뮤텍스 안에서 `slots` 쓰기 잠금 한 번. 사건은 잠금 밖 |
| `crates/adapters/src/ip_db.rs` | `fingerprint`, `MmdbFileGateway::read` | `Probe`, `Read` | 잠금 없음. 둘 사이에 파일이 바뀔 수 있다 |
| `crates/adapters/src/file_watch.rs` | `ReloadWatcher::ip_db_changed`, `refresh_ip_db`, `attach_ip_info` | `Probe`, `Done_`(`processed`) | 감지기 태스크 하나, `spawn_blocking`을 기다린다 |
| `crates/app/src/metrics/history.rs` | `History::push`, `Ring::push` | `Sample`, `RingAdd` | `MetricsService.history` 뮤텍스 |
| `crates/app/src/metrics/service.rs` | `MetricsService::sample_history` | `Sample` | 스냅숏은 잠금 밖, 삽입만 잠금 안. 작성자는 하나 |
| `src/serve.rs` | 첫 `sample_history` 호출, `sample_history` 태스크 | `FirstPoint`, `Ready`, `Tick`, `StopSampler` | 첫 점 → 준비됨 → 태스크 시작 순서 |

## 범위 안의 상태 기계 목록

1. 로그 출력: 열린 핸들, `torn`, `stopped`, `failed`, `reopen_failed` 연속 구간.
2. 최근 로그 링: `next_seq`, 밀어내기.
3. 접속 출처: 연결별 대기 수락(`pending`) → 정산 → 시간순 보관 → `dropped_before`.
4. 최근 종료 목록과 메타데이터.
5. IP DB 키별 상태(`not_configured`/`loaded`/`stale`/`unavailable`)와 감지기의 `processed` 지문.
6. 메트릭 이력 두 링과 샘플러 수명.

`process_stats`(Linux·Windows)는 호출마다 읽는 무상태 함수라 모델에 없다. `ThreadSnapshot`은 `Drop` 하나로 닫는다. `Metrics`의 카운터·히스토그램은 가족별 잠금 안의 단조 누적이라 모델에 없다.

## 한계

- 유한 범위: 기록자 3(그중 하나는 `server_stopped`), 쓰기 실패 2, 회전 1, 다시 열기 실패 구간 2, 링 2 / 연결 3, 대기 1, 보관 2 / 종료 세션 3, R ∈ {0, 2}, 시각 1..3 / DB 내용 `A`·`B`·`bad`, 변경 3 / 이력 stride 2, 상한 3·2, 표본 7.
- 같은 동작을 하는 일반 기록자 두 명은 출력 잠금을 얻는 순서로 번호를 붙인다. 준비 순서는 자유다. 회전 대상은 빈 파일로 두며 이미 기록이 있는 교체 파일은 Rust 시험에서 다룬다. `log_reopen_failed` 자체의 쓰기 실패와 외부 프로세스의 동시 쓰기는 모델에 없다.
- IP DB는 두 키가 같은 경로인 경우만 본다. 두 경로, 한 키만 지원하는 파일(`unsupported_data`), 지문 `Unreadable`·`TooLarge`, 지문 해시 충돌은 빠진다.
- 벽시계가 뒤로 가는 출처 사건 시각, `report()`의 집계·정렬·100개 자르기, `RecentLogs::query`의 필터·커서, `history_after`는 순수 계산이라 빠진다.
- stdout 출력의 `flush`, 감시 디렉터리 등록 실패와 재시도(`optional_missing`, `notify_failed`), 설정 재로드 에피소드의 안정화, MMDB 파싱, 살아 있음(결국 다시 연다·결국 다시 읽는다)은 검증하지 않는다.
- `MetricsSink → SourcesSink → 출력` 순서 배선은 모델에 없다.

## 실패 분류

1. `formal_tlc.py`가 cfg의 기준 실행에서 위반을 내면 `statechart`로 경로를 읽고 대응표의 코드에서 단계마다 대조한다.
   - 코드가 그 순서를 막는다(잠금·가드가 있다) → 모델 오류. 동작의 원자 경계나 가드를 코드에 맞춘다.
   - 코드에서도 가능하다 → 결함. 불변식을 약하게 하지 말고 보고한다.
   - 코드가 의도적으로 바뀌었다 → 동기화 어긋남. 아래 절차를 따른다.
2. fault 실행이 기대한 불변식을 위반하지 않으면 검사가 힘을 잃은 것이다. 모델을 고친다.
3. 파싱·Java 오류는 검증 결과가 아니다.

## 실제 코드 결함 재현 (scratch)

`--scratch`는 `crates/adapters/src/ops_log.rs`의 임시 사본에 `scratch.json`의 변경을 하나씩 적용한다. 해당 시험이 실패하고 원복 뒤 같은 시험이 통과해야 한다.

| fault | 변경과 기대 경로 | Rust 시험 |
| --- | --- | --- |
| `no_stopped_flag` | `output.stopped`를 항상 거짓으로 둔다. `record(ServerStopped)` 뒤에도 줄을 쓴다(`StoppedIsLast`). | `nothing_is_recorded_after_server_stopped` |
| `carry_torn` | 핸들을 바꾼 뒤 `output.torn`을 지우지 않는다. `FailingOnce`가 일부만 쓴 뒤 실패 → 이름 변경 → 새 파일 열기 → 다음 사건 앞에 LF가 붙는다(`NoBlankLine`). | `reopening_after_a_partial_write_keeps_the_separator_on_the_original_file` |

## 갱신

1. `git diff <동기화 커밋> -- <대응표의 파일>`로 바뀐 기호를 찾는다.
2. 잠금 구간이 나뉘거나 합쳐지면 해당 동작을 같은 모양으로 고친다. 새 상태나 경로는 그 시나리오의 `s`에 더한다.
3. 새 불변식에는 `Break` fault와 `\* fault: 이름 불변식` 주석을 함께 더한다. 별도 설정이면 주석 끝에 확장자 없는 설정 이름을 붙인다. 상태 수는 30,000 미만으로 둔다(현재 19,208).
4. 위 명령을 실행하고 `statechart`로 결과를 읽는다. 모델이 새 코드를 설명하는 것을 확인한 뒤에만 동기화 커밋을 옮긴다.
