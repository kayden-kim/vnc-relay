---
name: verify-tls
description: TlsIo의 수락·협상·오류 분류·재로드와 캡처 수명 관련 코드 변경이나 순서에 따른 오류를 확인할 때 사용한다.
---

# 내장 TLS 연결

클라이언트 바이트는 한 레코드까지만 모으고(OneRecord) 협상 종료 뒤 보관하지 않는다(Released). 수락한 연결에는 당시 acceptor를 계속 사용한다(StableAcceptor). 불완전한 정보만으로 지원하지 않는 버전이라고 기록하지 않는다(Classification). 위반하면 메모리를 낭비하거나 기존 연결의 인증서 선택과 진단이 달라진다.

저장소 루트에서 `uv run --script scripts/formal_tlc.py tls`를 실행한다. Java 11 이상과 uv가 필요하다. 첫 실행은 SHA-256을 확인한 TLC 1.7.4를 사용한다. 기본 모델과 각 `fault:` 변형의 예상 위반을 검사한다. 0은 통과, 1은 검사 실패, 2는 대상 파일 변경이다. 성공과 실패 모두 `statechart` 스킬로 `.work/tmp/verification/tls/` 아래 각 결과의 모델과 설정을 읽는다. 상태 이름은 `--view tests/formal/tls/model/view.mjs`로 표시한다.

## 코드와 전이

검증 원본은 `tests/formal/tls/`에 있다.

- 모델·설정: [`Tls.tla`](../../../tests/formal/tls/model/Tls.tla), [`Tls.cfg`](../../../tests/formal/tls/model/Tls.cfg), [`view.mjs`](../../../tests/formal/tls/model/view.mjs)
- 실행 명세 [`manifest.json`](../../../tests/formal/tls/manifest.json), 코드 대조 기록 [`coverage.json`](../../../tests/formal/tls/coverage.json), 제품 코드 변형 [`scratch.json`](../../../tests/formal/tls/scratch.json)
- [입력 변경과 재사용](../../../docs/how-to/set-up-and-verify.md#상태-전이-검사)

`just formal --subsystem tls`로 강제 실행하고 `just formal-sync --subsystem tls`로 동기화 커밋 이후의 코드를 대조한다. 코드 대조 기록의 `covers`는 이 문서의 전이 설명과 함께 관리한다. 코드와 대조한 뒤에만 `sync_commit`을 갱신한다.

| 파일 | 함수 | 대응·원자성 |
| --- | --- | --- |
| `crates/adapters/src/tls_listener.rs` | `TlsIo::handshaking, poll_handshake` | Accept는 acceptor를 한 번 읽는다. Succeed·Fail은 단일 소유자가 poll 결과를 반영한 시점이다. |
| `crates/adapters/src/tls_listener.rs` | `Recorded::poll_read, offers_tls12` | Read는 capture 잠금 안에서 누적한다. 먼저 읽은 한 레코드만 분류한다. |
| `crates/adapters/src/tls_listener.rs` | `poll_shutdown` | Shutdown은 호출 후 소유자가 연결을 버린 경우다. 협상 전에는 종료 호출만으로 상태가 바뀌지 않는다. |
| `crates/app/src/reload/snapshot.rs` | `publish_if` | Reload는 새 설정이 게시된 한 시점이다. |

연결 하나, 교체 한 번, 한 레코드 크기(16,389바이트)를 두 조각으로 줄였다. hello는 분류할 수 없음·지원·미지원 세 결과다. 버전별 바이트 해석·TLS 라이브러리 내부·실제 오류 출력·협상 시간은 검사하지 않는다.

## 판정과 갱신

`uv run --script scripts/formal_tlc.py tls --scratch`는 `crates/adapters/src/tls_listener.rs` 사본에서 누적량을 빼지 않고 읽을 때마다 `CAPTURE_LIMIT`만큼 더 저장하도록 바꾼다. `captures_only_one_record_across_reads`는 한 바이트만 더 저장할 수 있을 때 두 바이트를 읽는다. 둘 다 전달하되 첫 바이트만 저장해야 한다. 변경한 사본에서는 저장량이 한도를 넘어 실패하고, 복원하면 통과해야 한다. 모델에서는 한 레코드를 채운 뒤 더 읽으면 `unbounded_capture`가 `OneRecord`를 깬다.

정상 모델이 실패하면 `tlc.log`의 첫 위반까지 위 표의 함수와 잠금 경계를 따라간다. 가능한 순서면 실제 코드의 회귀 시험으로 재현해 보고한다. 불가능하면 이를 막는 코드 근거를 찾아 전이를 고친다. 변형을 놓치면 통과도 신뢰하지 않는다. 규칙을 약하게 만들지 않는다. 변경 파일뿐 아니라 새 호출자·상태 소유자도 확인하고 전이·표·고장·사본을 함께 맞춘다. 새 커밋의 코드와 일치함을 확인하고 다시 검사한 뒤에만 동기화 커밋을 갱신한다.
