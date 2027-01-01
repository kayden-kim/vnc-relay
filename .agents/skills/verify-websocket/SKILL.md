---
name: verify-websocket
description: "WS/WSS 소켓 수락, 역할·Origin·신뢰 프록시와 차단 판정, 등록과 차단 갱신, 프레임 해석·조각 메시지, Ping/Pong/Close 쓰기 순서, Close 뒤 처분, keepalive·upgrade·관리 요청 기한을 TLA+로 검사한다. net.rs, upgrade.rs, forwarded_for.rs, websocket.rs, relay.rs와 matching.rs·session.rs, websocket_stream.rs와 frame.rs·keepalive.rs, request_deadline.rs의 상태·순서·가드를 바꾸기 전후에 쓴다."
---

# WebSocket 전송 상태 머신 검사

## 지키는 약속과 깨질 때의 피해

| 약속 | 깨지면 |
|---|---|
| 신뢰 프록시만 소켓 주소 검사를 건너뛴다. 직접 연결은 차단, 켠 역할의 허용 합집합, 자리 순으로 검사한다 | 위조한 전달 헤더로 허용 목록 우회, 자리 유무 노출 |
| 켠 역할의 정확한 경로에서만 전환한다. 신뢰 프록시의 오른쪽 첫 비신뢰 주소, 역할별 Origin과 당시 허용 목록을 사용한다 | 다른 역할의 권한이나 프록시 자신의 주소로 접속 |
| Origin → 서브프로토콜 → ticket 판정 → 차단 → 역할 허용 중 첫 실패만 응답하고 이 단계에서 거절하면 사용 기록을 요청하지 않는다 | 잘못된 거절 사유, 정상 재시도 불가 |
| 101 이후 등록 직전에 차단을 다시 본다. 차단 갱신은 대기자와 세션 양쪽의 클라이언트 주소만 보고 해당 WS에 4014를 선택한다 | 차단된 대기자 등록, 무관한 세션 종료 |
| 한 논리 메시지의 조각 합은 M 이하이고, control 프레임이 끼어도 조각 상태가 유지되며, Close 뒤에는 데이터를 넘기지 않는다 | 크기 제한 우회, 바이트 흐름 손상 |
| 일부만 보낸 프레임 안에 다른 프레임을 쓰지 않는다. Close는 한 번이고 그 뒤에 data·Ping·Pong이 없다. 상대 Close 뒤에는 새 Pong을 시작하지 않는다 | 상대의 프레임 해석이 깨져 RFB 데이터 손상, 프로토콜 오류 |
| 우리가 끝낸 연결은 상대 Close나 EOF 전에 전송을 닫지 않고, 거절한 입력 뒤에는 다시 해석하지 않는다 | Close 코드 유실, 거절한 바이트 처리 |
| 답하지 않은 Ping의 기한은 덮어쓰지 않고, 가장 오래된 기한이 지났을 때만 죽은 연결로 본다 | 죽은 연결 잔류, 살아 있는 연결 절단 |
| U가 지나면 응답 쓰기를 시작하지 않고, 101 flush 전에 중계로 넘기지 않으며, L 자리를 돌려준 뒤 중단을 기록한다 | 기한 뒤 101, 반쯤 열린 세션, 자리 부족 오판 |
| 관리 요청의 첫 머리 기한은 절대 기한이고, 종료 대기 중에는 끊지 않으며, 응답 첫 쓰기는 새 기한을 받는다 | 느린 요청이 연결 점유, 종료 결과 유실 |

## 실행

검증 원본은 `tests/formal/websocket/`에 있다.

- 모델·설정: [`WebSocket.tla`](../../../tests/formal/websocket/model/WebSocket.tla), [`WebSocket.cfg`](../../../tests/formal/websocket/model/WebSocket.cfg), [`Admission.cfg`](../../../tests/formal/websocket/model/Admission.cfg)
- 실행 명세 [`manifest.json`](../../../tests/formal/websocket/manifest.json), 코드 대조 기록 [`coverage.json`](../../../tests/formal/websocket/coverage.json), 제품 코드 변형 [`scratch.json`](../../../tests/formal/websocket/scratch.json)
- [입력 변경과 재사용](../../../docs/how-to/set-up-and-verify.md#상태-전이-검사)

```sh
uv run --script scripts/formal_tlc.py websocket
```

`WebSocket.cfg`(전송·기한)와 `Admission.cfg`(접근 판정·차단 갱신)의 `Break = "none"`은 현재 코드 모델이다. `WebSocket.tla`의 `\* fault: 이름 불변식 [설정 이름]` 줄마다 그 결함을 넣으면 해당 불변식이 깨져야 한다. 모든 결과(통과와 위반)는 `statechart` 스킬로 읽는다.

## 다루는 코드

| 파일 | 함수·타입 | 모델 동작과 원자 단계 |
|---|---|---|
| `crates/adapters/src/net.rs` | `admit`, `AllowSource::denies_in`, `permits_in` | `Admit`: `with_current` 한 번 안에서 소켓 차단·허용과 L 획득 결과를 결정한다. 거절하면 머리를 읽지 않는다 |
| `crates/adapters/src/upgrade.rs` | `check`, `Refusal::answer` | `Route`, `Forward`, `CheckUpgrade`: 요청 문법 통과 뒤 쿼리 분리, 켠 역할 선택, 전달 주소, Origin, 서브프로토콜 순서. 결과에 HTTP 상태와 사유를 함께 표시 |
| `crates/domain/src/forwarded_for.rs` | `client_ip` | `Scan`, `Forward`: 필드와 요소를 각각 역순으로 읽어 첫 비신뢰 IP 또는 잘못된 요소에서 멈춘다 |
| `crates/adapters/src/websocket.rs` | `check_upgrade`, `upgrade`, `connection` | `CheckUpgrade`: 수락과 다른 `with_current` 한 번 안에서 `check`, ticket 판정 입력, 현재 차단·역할 허용, 사용 기록 호출 경계까지. `flush` 성공 뒤 초기 교환 중 `Publish` 가능 |
| `crates/app/src/relay/matching.rs` | `dispatch`, `removal_reason` | `Dispatch`: 실행 중이며 초기 교환을 마친 연결을 현재 설정과 등록 잠금 아래 차단 또는 대기 등록한다. `reject`에서 닫기 선택. 기존 대기자는 차단 표시와 소유자의 제거(`flagged`)를 분리 |
| `crates/app/src/relay.rs` | `ConnectionContext::client_ip`, `RelayRuntime::close_denied`, `close_if_denied` | `LiveNext`: 설정과 등록 잠금 아래 대기 표시·활성 후보 선택(`scan`), 잠금 해제 뒤 목록 교체 가능(`selected`), 세션 제어 잠금 아래 현재 설정 재검사와 종료 지시(`control`) |
| `crates/app/src/relay/session.rs` | `SessionCommand`, `close_actions` | `closing`: 다른 종료 원인이 없는 세션에서 차단 명령을 양쪽 닫기 동작으로 투영한다 |
| `crates/adapters/src/websocket_stream.rs` | `poll_close` | `DeniedCode`: 새로 선택한 `IpDenied`를 WS 종료 코드 4014로 변환한다. 전송 완료와 별개다 |
| `crates/adapters/src/websocket_stream/frame.rs` | `FrameDecoder::try_parse_header` | decode `Header`(`Binary`, `Continue`, `Fail`): 머리 하나의 검증과 상태 전이. `&mut self`라 잠금 없음 |
| `crates/adapters/src/websocket_stream/frame.rs` | `read_payload_from_leftover`, `advance_payload`, `process_control_frame` | decode `Payload`(1바이트씩), `Control` |
| `crates/adapters/src/websocket_stream.rs` | `poll_read` | decode 동작 구동, `RecvPing`, `RecvClose` |
| `crates/adapters/src/websocket_stream.rs` | `poll_write`, `poll_flush` | wire `DataStart`, `DataWrite`, `DataFail`. 쓰기 호출 하나가 단위 하나 |
| `crates/adapters/src/websocket_stream.rs` | `poll_flush_pending_pong` | wire `PongStep`. 못 쓴 Pong은 decoder 칸으로 돌아가므로 꺼내기와 첫 쓰기가 한 단계 |
| `crates/adapters/src/websocket_stream.rs` | `poll_keepalive` | wire `PingStep`(마지막 단위에 flush와 `sent` 포함) |
| `crates/adapters/src/websocket_stream.rs` | `poll_close`, `poll_flush_pending_close` | wire `CloseSelect`(`pending_close` 설정까지), `CloseWrite` |
| `crates/adapters/src/websocket_stream.rs` | `poll_terminal_disposal` | dispose `Decode`, `RawShutdown`, `RawDrain` |
| `crates/adapters/src/websocket_stream/keepalive.rs` | `Keepalive::poll`, `sent`, `pong`, `skip_ticks` | keepalive `Poll`, `Sent`, `Pong`. 시간(`Clock`)은 poll과 따로 흐른다 |
| `crates/adapters/src/websocket.rs` | `connection`(biased `select!`), `upgrade`, `check_upgrade`, `refuse` | upgrade `Preempt`(멈춤 먼저, 그다음 U), `HeadRead`, `StartAnswer`, `WriteDone`. 설정 읽기 콜백은 동기라 판정 안에서 양보하지 않는다 |
| `crates/adapters/src/upgrade.rs` | `read_head`, `check` | Collect는 읽기 한 번마다 1~2단위, 머리 한도 3으로 축소한다. 구분자가 완성된 위치를 입력으로 받아 뒤따른 프레임을 잃지 않는지 검사한다(HeadConserved). upgrade는 `HeadRead`의 결과로 시작한다. |
| `crates/adapters/src/request_deadline.rs` | `Deadlined::note_read`, `expired`, `resume_for_response`, `IdleTimerHandle::pause_for_termination` | deadline `Read`, `Pause`, `Write`. pause 표시는 `AtomicBool` 하나 |

### 상태 머신 목록

명시적: `DecodeState`, `HeadRead`/`Step`. 암묵적: 조각 상태(`in_fragmented_message`, `current_message_len`), `outbound_frame`, `active_pong`/`pending_pong`/`pong_flush_pending`, `pending_ping`, `pending_close`/`close_sent`/`terminal_close`, `raw_terminal_disposal`/`transport_eof`, `data_write_failed`, `Keepalive`의 기한 고리와 `expired`, `connection`의 단계, `Deadlined`의 `head_done`/`head_started`/`line_has_content`와 pause 표시.

### 접근 판정에서 고장을 넣으면 깨지는 경로

[Active 웹소켓 스펙](../../../docs/specs/websocket.md)의 WS-R10·14·15·21·24 기준이다. `Admission.cfg`는 `access`의 입력군(`suite`)과 `live`를 따로 검사한다.

| 규칙 | 불변식 | 결함을 넣었을 때의 대표 경로 |
|---|---|---|
| WS-014·030·047 | `AcceptBeforeHttp` | 차단된 신뢰 프록시를 직접 연결처럼 거절하거나 꺼진 역할만 허용한 직접 연결을 HTTP로 넘김 |
| WS-029 | `EnabledPath` | `/relay`를 뷰어로 받거나 쿼리가 붙은 정상 경로를 404로 거절 |
| WS-032·033·034·036 | `RightmostClient`, `NoProxyFallback` | 앞 필드의 위조 주소를 고르거나 비신뢰 소켓의 헤더를 신뢰함. 모두 신뢰 주소인 경우 프록시 자신으로 전환 |
| WS-031 | `RoleOrigin` | 서버에서 뷰어 전용 Origin을 허용 |
| WS-044·047 | `FirstRefusal`, `RecordOnlyAfterAccess` | ticket 오류보다 차단을 먼저 응답하거나 차단보다 허용 누락을 먼저 응답. 차단 거절 전에 사용 기록 호출. 정상 경로는 차단 해제 뒤 같은 유효 제안으로 새 소켓에서 재시도 |
| WS-022·030 | `CurrentRoleAllow` | 수락 때 합집합으로 전환까지 통과하거나 전환 완료 뒤 허용 삭제만으로 종료 |
| WS-048 | `RegistrationBarrier`, `DeniedClose` | 101 flush 뒤 초기 교환 중 차단했는데 새 대기자로 등록하거나 차단 종료를 4005로 선택 |
| WS-048 | `SessionClientsOnly` | 전달 주소 대신 소켓이나 Mode I 대상 주소로 종료하거나 후보 선정 뒤 차단을 풀었는데도 종료 |

## 경계와 빠진 것

- decode: M=2, 프레임 길이 0–3, 프레임 4개. wire: data 2개(머리 1 + payload 2 단위), Ping 2개, 받은 Ping 2개. keepalive: 간격 2, Pong 기한 4, 시각 11까지. upgrade: U=2. deadline: U=2, 시각 5까지.
- 시나리오는 서로 분리되어 있다. keepalive 만료와 writer의 상호작용(만료 뒤 `poll_close`는 shutdown만 함)은 모델 밖이다.
- 안전 성질만 본다. 진행성(waker 등록, 32개 non-data 프레임마다 양보, Close가 결국 나감)은 검사하지 않는다. 그래서 `data_write_failed` 검사 제거처럼 영원히 `Pending`이 되는 결함은 잡지 못한다.
- 쓰기 오류는 영구적이라고 가정한다. `poll_flush_pending_close`는 오류 때 전진한 `written`을 저장하지 않으므로, 일시적 오류 뒤 재시도가 가능한 전송이면 이 가정을 다시 봐야 한다.
- Pong은 `Keepalive::sent`(flush 완료) 뒤에 온다고 가정한다. 그 전에 온 Pong은 코드가 무시한다.
- `refuse`의 쓰기가 `Pending`인 동안 U나 멈춤이 오면 `connection_rejected`와 `connection_aborted`가 둘 다 남는다. 연결당 기록 한 줄은 검사하지 않는다.
- `access`: 소켓 하나와 차단 해제 뒤 새 소켓 재시도 한 번. 두 역할 중 하나 이상 켜짐, L 자리 유무, 경로 6종과 쿼리 유무, XFF 최대 두 필드·필드당 세 요소인 7개 입력, Origin 생략·역할별 값·다른 포트, 우선순위 다섯 조건의 모든 성공·실패 조합을 입력군별로 검사한다. 수락과 전환 사이에 프록시 신뢰나 허용 목록이 바뀔 수 있다. 문법이 맞는 GET과 필수 머리, 파싱·정규화된 주소와 Origin을 가정한다. 잘못된 XFF 요소는 `bad` 하나로 대표한다. IP 문자열·CIDR·쿼리 파서, 관리 API·로그 출력은 검사하지 않는다.
- ticket 검증과 서브프로토콜 판정은 각각 통과 여부만 입력으로 받는다. `recordCall`은 유효한 ticket을 사용 표에 넘기는 지점이다. 사용 표는 성공한다고 가정한다. 실제 소비·재사용·만료·`sx`·경합은 검사하지 않는다. `101`은 전환 결정이고 전송 성공이 아니다. 여기서는 U 이내 쓰기와 flush 성공을 전제한다. U·중단은 별도 `upgrade`에서 검사한다.
- `register`는 실행 중인 Mode II의 빈 ID와 대기 여유를 가정한다. `live`는 차단 한 주소에 대해 등록 행 하나씩 검사한다. 대기 역할은 주소 판정이 같아 하나로 합치고, 활성은 WS 뷰어와 WS·TCP 서버 또는 Mode I 대상을 둔다. WS와 WSS는 같은 정책이다. 활성 후보 선택 뒤 차단 해제를 허용한다. 여러 행의 동시 순회, 매칭 중 활성화와 깨우기는 `verify-matching`의 몫이다.
- 차단 시 다른 종료·오류·상대 Close가 없으며 닫기 선택까지 진행하는 경로만 본다. 4014 이외의 코드 대응표, TCP 실제 닫기, TLS, accept 루프, 세션의 `poll_started_frame`, `close_once`, E/G/Force는 뺐다. 전송 모델은 호출자가 시작한 data 프레임을 같은 바이트로 이어 쓴다고 가정한다.

## 실패했을 때

1. `statechart` 스킬로 가장 짧은 경로를 읽고, 각 단계를 위 표의 함수에 대응시킨다. 접근 판정은 `tests/formal/websocket/model/WebSocket.tla --config tests/formal/websocket/model/Admission.cfg`를 쓴다. 결함 경로는 `.work/tmp/verification/websocket/<결함 이름>/`의 모델과 `WebSocket.cfg` 사본을 쓴다. `suite`, `pc`, 선택한 역할·전달 주소·응답 사유를 구분하고, `live`에서는 후보 선택과 재검사를 합치지 않는다. 500상태를 넘으면 정상 그래프 없이 위반 경로만 나올 수 있다.
2. 그 순서가 코드에서 가능하면(가드가 없고 `await`/`Pending`에서 끼어들 수 있으면) 제품 결함이다. 모델이나 불변식을 약하게 고치지 말고 경로를 보고한다.
3. 코드가 막는 순서를 모델이 허용하면 모델 오류다. 빠진 가드를 코드 근거와 함께 넣는다.
4. `Deadlock`은 끝 상태가 아닌데 할 동작이 없는 것이다. `Done` 동작을 넓혀 숨기지 않는다.
5. 결함을 넣었는데 통과하면 그 불변식은 아무것도 지키지 못한다. 동기화를 옮기기 전에 고친다.

## 검사기 확인용 임시 변경

`--scratch`는 `scratch.json`에 따라 `crates/adapters/src/websocket_stream.rs` 사본의 `poll_close`에서 `pending_write_len() > 0` 검사를 건너뛴다. `finishes_started_frames_before_replying_to_close_within_e`는 20바이트 중 10바이트만 보낸 뒤 상대 Close를 받으면 `poll_close`가 `Pending`을 반환하는지 확인한다. 변경한 사본에서는 Close를 바로 써서 실패하고, 복원하면 통과해야 한다. 모델에서는 `close_ignores_payload`가 남은 payload를 버리고 열린 data 프레임 안에 Close를 써서 `NoInterleave`를 깬다.

또한 `crates/domain/src/forwarded_for.rs` 사본에서 필드 역순 순회를 정순으로 바꾼다. `selects_rightmost_untrusted_ip_across_fields_and_ignores_left_prefix`는 앞 필드의 위조 IP를 골라 실패하고 복원하면 통과해야 한다. `first_field_first`가 같은 순서를 바꿔 `RightmostClient`를 깬다.

## 코드가 바뀌면

1. 위 파일의 `git diff`를 동기화 커밋부터 읽는다.
2. 바뀐 가드·순서·상태를 `WebSocket.tla`에 옮기고, 새 약속에는 불변식과 결함을 함께 넣는다.
3. 검사 명령을 실행해 통과와 모든 결함 위반을 확인한다.
4. 모델이 새 코드를 설명한다고 확인한 뒤에만 동기화 커밋을 옮긴다.

`just formal --subsystem websocket`으로 강제 실행하고 `just formal-sync --subsystem websocket`으로 동기화 커밋 이후의 코드를 대조한다. 코드 대조 기록의 `covers`는 이 문서의 전이 설명과 함께 관리한다. 코드와 대조한 뒤에만 `sync_commit`을 갱신한다.
