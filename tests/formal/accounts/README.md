# 계정 파일 교체와 입력 취소

`admin add`·`passwd`·`remove`에서 입력을 취소하거나 잠금 중 다른 명령이 계정 파일을 바꾸는 경우를 검사한다.

저장 직전 취소된 명령은 쓰지 않고(NoCanceledWrite), 잠금 안의 최신 계정으로 판단하며(CurrentAccount), 다시 읽어 확인한 임시 파일만 공개한다(CheckedBeforePublish). 깨지면 취소한 계정 변경이나 손상된 파일로 운영자가 로그인하지 못한다.

## 실행

- 모델·설정: [`Accounts.tla`](model/Accounts.tla), [`Accounts.cfg`](model/Accounts.cfg), [`view.mjs`](model/view.mjs)
- 실행 명세 [`manifest.json`](manifest.json), 코드 대조 기록 [`coverage.json`](coverage.json), 제품 코드 변형 [`scratch.json`](scratch.json)
- [공통 실행·판독 절차](../../../docs/how-to/set-up-and-verify.md#상태-전이-검사) · 설계 검사 `just formal --subsystem accounts` · 코드 대조 `just formal-sync --subsystem accounts`

직접 실행: `uv run --script scripts/formal_tlc.py accounts`. 결과는 `statechart`로 읽는다. 상태 이름은 `model/view.mjs`를 사용한다.

## 코드와 전이

| 파일 | 함수 | 대응·원자성 |
| --- | --- | --- |
| `crates/app/src/accounts.rs` | `add, passwd, remove, new_hash, save` | Precheck → Input → Save. 최초 존재 검사와 잠금 안 change 콜백은 별개다. |
| `crates/adapters/src/terminal.rs` | `hidden, line, read_on_thread` | Cancel은 별도 스레드의 플래그. 입력·확인과 모드 복구 실패는 중단으로 합친다. |
| `crates/adapters/src/terminal/windows_console.rs` | `SavedInputMode::restore` | Restore: 각 숨김 입력 뒤 복구 성공 또는 오류. |
| `crates/adapters/src/accounts_file/store.rs` | `update, replace, fill_and_check` | Acquire의 배타 생성부터 Release까지 다른 정상 작성자가 들어오지 않는다. Read, Write, Check, Publish(rename), Sync는 별개다. |

계정 하나의 존재 여부, 명령 하나, 잠금 전 다른 작성자의 추가·삭제를 반복한다. 삭제 확인 생략은 승인과 같다. 잠금 정리 실패는 잠금이 남는 종료다. 저장 검사 이후 취소, 비협조적 작성자, 전원 손실, 터미널 실제 모드와 파일 권한은 제외한다.

## 실제 코드 변형과 기대 결과

`uv run --script scripts/formal_tlc.py accounts --scratch`는 격리된 사본에서 `save`의 취소 검사를 `if false {`로 바꾼다. 입력을 마친 뒤 취소해도 저장을 시도하므로 `stops_before_saving_on_invalid_mismatched_or_canceled_input`이 실패해야 한다. 복원한 뒤에는 같은 시험이 통과해야 한다. 별도로 모델의 `ignore_cancel`에서 입력 후 취소 → 저장 검사 누락 → 잠금과 검증 → 교체 순으로 `NoCanceledWrite`가 깨져야 한다.
