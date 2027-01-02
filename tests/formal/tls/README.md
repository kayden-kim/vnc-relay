# 내장 TLS 연결

TLS 협상과 오류 분류, 재로드 때 연결별 설정과 캡처 수명을 검사한다.

클라이언트 바이트는 한 레코드까지만 모으고(OneRecord) 협상 종료 뒤 보관하지 않는다(Released). 수락한 연결에는 당시 acceptor를 계속 사용한다(StableAcceptor). 불완전한 정보만으로 지원하지 않는 버전이라고 기록하지 않는다(Classification). 위반하면 메모리를 낭비하거나 기존 연결의 인증서 선택과 진단이 달라진다.

WSS와 관리 HTTPS에서 TLS 협상이 실패하면 HTTP 요청을 읽거나 응답을 내보낼 수 없다(`NoPlaintext`, WS-013·OPS-036). 평문으로 처리를 계속하면 접속 ticket이나 관리 자격 증명이 보호되지 않는다.

## 실행

- 모델·설정: [`Tls.tla`](model/Tls.tla), [`Tls.cfg`](model/Tls.cfg), [`view.mjs`](model/view.mjs)
- 실행 명세 [`manifest.json`](manifest.json), 코드 대조 기록 [`coverage.json`](coverage.json), 제품 코드 변형 [`scratch.json`](scratch.json)
- [공통 실행·판독 절차](../../../docs/how-to/set-up-and-verify.md#상태-전이-검사) · 설계 검사 `just formal --subsystem tls` · 코드 대조 `just formal-sync --subsystem tls`

직접 실행: `uv run --script scripts/formal_tlc.py tls`. 결과는 `statechart`로 읽는다. 상태 이름은 `model/view.mjs`를 사용한다.

## 코드와 전이

| 파일 | 함수 | 대응·원자성 |
| --- | --- | --- |
| `crates/adapters/src/tls_listener.rs` | `TlsIo::handshaking, poll_handshake` | Accept는 acceptor를 한 번 읽는다. Succeed·Fail은 단일 소유자가 poll 결과를 반영한 시점이다. |
| `crates/adapters/src/tls_listener.rs` | `Recorded::poll_read, offers_tls12` | Read는 capture 잠금 안에서 누적한다. 먼저 읽은 한 레코드만 분류한다. |
| `crates/adapters/src/tls_listener.rs` | `TlsIo::poll_read, poll_write, poll_write_vectored` | `ApplicationIO`는 협상 결과가 정해진 뒤 한 번의 요청 읽기 또는 응답 쓰기가 허용되는지를 관찰한다. `used`는 실제 협상 성공 때만 정해진다. 실패 뒤 설정을 바꿔도 그 연결은 실패 상태다. |
| `crates/adapters/src/tls_listener.rs` | `poll_shutdown` | Shutdown은 호출 후 소유자가 연결을 버린 경우다. 협상 전에는 종료 호출만으로 상태가 바뀌지 않는다. |
| `crates/app/src/reload/snapshot.rs` | `publish_if` | Reload는 새 설정이 게시된 한 시점이다. |

연결 하나, 교체 한 번, 한 레코드 크기(16,389바이트)를 두 조각으로 줄였다. hello는 분류할 수 없음·지원·미지원 세 결과다. 버전별 바이트 해석·TLS 라이브러리 내부·실제 오류 출력·협상 시간은 검사하지 않는다.

`plaintext_fallback`은 실패한 연결에서도 HTTP 읽기·쓰기를 허용한다. 수락기가 없거나 협상이 실패한 뒤 HTTP를 전달하면 `NoPlaintext` 위반이다. 두 리스너가 `TlsIo`를 선택한 뒤의 공통 경계만 모델링한다. 실제 리스너 선택과 요청 처리 여부는 `just properties --subsystem tls`로 확인한다. 실패한 접속의 로그인 검사 횟수와 ticket 사용 기록은 0이어야 하며, 정상 TLS로 같은 요청을 다시 보내면 성공해야 한다.

## 실제 코드 변형과 기대 결과

`uv run --script scripts/formal_tlc.py tls --scratch`는 `crates/adapters/src/tls_listener.rs` 사본에서 누적량을 빼지 않고 읽을 때마다 `CAPTURE_LIMIT`만큼 더 저장하도록 바꾼다. `captures_only_one_record_across_reads`는 한 바이트만 더 저장할 수 있을 때 두 바이트를 읽는다. 둘 다 전달하되 첫 바이트만 저장해야 한다. 변경한 사본에서는 저장량이 한도를 넘어 실패하고, 복원하면 통과해야 한다. 모델에서는 한 레코드를 채운 뒤 더 읽으면 `unbounded_capture`가 `OneRecord`를 깬다.
