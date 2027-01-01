---
name: verify-accounts
description: admin add·passwd·remove의 입력 취소, 파일 잠금과 교체 관련 코드 변경이나 순서에 따른 오류를 확인할 때 사용한다.
---

# 계정 파일 교체와 입력 취소

저장 직전 취소된 명령은 쓰지 않고(NoCanceledWrite), 잠금 안의 최신 계정으로 판단하며(CurrentAccount), 다시 읽어 확인한 임시 파일만 공개한다(CheckedBeforePublish). 깨지면 취소한 계정 변경이나 손상된 파일로 운영자가 로그인하지 못한다.

저장소 루트에서 `uv run --script scripts/formal_tlc.py accounts`를 실행한다. Java 11 이상과 uv가 필요하다. 첫 실행은 SHA-256을 확인한 TLC 1.7.4를 사용한다. 기본 모델과 각 `fault:` 변형의 예상 위반을 검사한다. 0은 통과, 1은 검사 실패, 2는 대상 파일 변경이다. 성공과 실패 모두 `statechart` 스킬로 `.work/tmp/verification/accounts/` 아래 각 결과의 모델과 설정을 읽는다. 상태 이름은 `--view tests/formal/accounts/model/view.mjs`로 표시한다.

## 코드와 전이

검증 원본은 `tests/formal/accounts/`에 있다.

- 모델·설정: [`Accounts.tla`](../../../tests/formal/accounts/model/Accounts.tla), [`Accounts.cfg`](../../../tests/formal/accounts/model/Accounts.cfg), [`view.mjs`](../../../tests/formal/accounts/model/view.mjs)
- 실행 명세 [`manifest.json`](../../../tests/formal/accounts/manifest.json), 코드 대조 기록 [`coverage.json`](../../../tests/formal/accounts/coverage.json), 제품 코드 변형 [`scratch.json`](../../../tests/formal/accounts/scratch.json)
- [입력 변경과 재사용](../../../docs/how-to/set-up-and-verify.md#상태-전이-검사)

`just formal --subsystem accounts`로 강제 실행하고 `just formal-sync --subsystem accounts`로 동기화 커밋 이후의 코드를 대조한다. 코드 대조 기록의 `covers`는 이 문서의 전이 설명과 함께 관리한다. 코드와 대조한 뒤에만 `sync_commit`을 갱신한다.

| 파일 | 함수 | 대응·원자성 |
| --- | --- | --- |
| `crates/app/src/accounts.rs` | `add, passwd, remove, new_hash, save` | Precheck → Input → Save. 최초 존재 검사와 잠금 안 change 콜백은 별개다. |
| `crates/adapters/src/terminal.rs` | `hidden, line, read_on_thread` | Cancel은 별도 스레드의 플래그. 입력·확인과 모드 복구 실패는 중단으로 합친다. |
| `crates/adapters/src/terminal/windows_console.rs` | `SavedInputMode::restore` | Restore: 각 숨김 입력 뒤 복구 성공 또는 오류. |
| `crates/adapters/src/accounts_file/store.rs` | `update, replace, fill_and_check` | Acquire의 배타 생성부터 Release까지 다른 정상 작성자가 들어오지 않는다. Read, Write, Check, Publish(rename), Sync는 별개다. |

계정 하나의 존재 여부, 명령 하나, 잠금 전 다른 작성자의 추가·삭제를 반복한다. 삭제 확인 생략은 승인과 같다. 잠금 정리 실패는 잠금이 남는 종료다. 저장 검사 이후 취소, 비협조적 작성자, 전원 손실, 터미널 실제 모드와 파일 권한은 제외한다.

## 판정과 갱신

`uv run --script scripts/formal_tlc.py accounts --scratch`는 격리된 사본에서 `save`의 취소 검사를 `if false {`로 바꾼다. 입력을 마친 뒤 취소해도 저장을 시도하므로 `stops_before_saving_on_invalid_mismatched_or_canceled_input`이 실패해야 한다. 복원한 뒤에는 같은 시험이 통과해야 한다. 별도로 모델의 `ignore_cancel`에서 입력 후 취소 → 저장 검사 누락 → 잠금과 검증 → 교체 순으로 `NoCanceledWrite`가 깨져야 한다.

정상 모델이 실패하면 `tlc.log`의 첫 위반까지 위 표의 함수와 잠금 경계를 따라간다. 가능한 순서면 실제 코드의 회귀 시험으로 재현해 보고한다. 불가능하면 이를 막는 코드 근거를 찾아 전이를 고친다. 변형을 놓치면 통과도 신뢰하지 않는다. 규칙을 약하게 만들지 않는다. 변경 파일뿐 아니라 새 호출자·상태 소유자도 확인하고 전이·표·고장·사본을 함께 맞춘다. 새 커밋의 코드와 일치함을 확인하고 다시 검사한 뒤에만 동기화 커밋을 갱신한다.
