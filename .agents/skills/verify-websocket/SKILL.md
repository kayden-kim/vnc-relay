---
name: verify-websocket
description: "WS/WSS 프레임 해석·조각 메시지, Ping/Pong/Close 쓰기 순서, Close 뒤 처분, keepalive 기한, upgrade 접수와 U 기한, 관리 요청 기한(request_deadline)을 TLA+ 모델로 검사한다. websocket_stream.rs, websocket_stream/frame.rs, websocket_stream/keepalive.rs, websocket.rs, request_deadline.rs의 상태·순서·가드를 바꾸기 전후에 쓴다."
---

# WebSocket 전송 상태 머신 검사

## 지키는 약속과 깨질 때의 피해

| 약속 | 깨지면 |
|---|---|
| 한 논리 메시지의 조각 합은 M 이하이고, control 프레임이 끼어도 조각 상태가 유지되며, Close 뒤에는 데이터를 넘기지 않는다 | 크기 제한 우회, 바이트 흐름 손상 |
| 일부만 보낸 프레임 안에 다른 프레임을 쓰지 않는다. Close는 한 번이고 그 뒤에 data·Ping·Pong이 없다. 상대 Close 뒤에는 새 Pong을 시작하지 않는다 | 상대의 프레임 해석이 깨져 RFB 데이터 손상, 프로토콜 오류 |
| 우리가 끝낸 연결은 상대 Close나 EOF 전에 전송을 닫지 않고, 거절한 입력 뒤에는 다시 해석하지 않는다 | Close 코드 유실, 거절한 바이트 처리 |
| 답하지 않은 Ping의 기한은 덮어쓰지 않고, 가장 오래된 기한이 지났을 때만 죽은 연결로 본다 | 죽은 연결 잔류, 살아 있는 연결 절단 |
| U가 지나면 응답 쓰기를 시작하지 않고, 101 flush 전에 중계로 넘기지 않으며, L 자리를 돌려준 뒤 중단을 기록한다 | 기한 뒤 101, 반쯤 열린 세션, 자리 부족 오판 |
| 관리 요청의 첫 머리 기한은 절대 기한이고, 종료 대기 중에는 끊지 않으며, 응답 첫 쓰기는 새 기한을 받는다 | 느린 요청이 연결 점유, 종료 결과 유실 |

## 실행

```sh
uv run --script .agents/skills/check.py websocket
```

`WebSocket.cfg`의 `Break = "none"`은 현재 코드 모델이다. `WebSocket.tla`의 `\* fault: 이름 불변식` 줄마다 그 결함을 넣으면 해당 불변식이 깨져야 한다. 모든 결과(통과와 위반)는 `statechart` 스킬로 읽는다.

## 다루는 코드

| 파일 | 함수·타입 | 모델 동작과 원자 단계 |
|---|---|---|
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

## 경계와 빠진 것

- decode: M=2, 프레임 길이 0–3, 프레임 4개. wire: data 2개(머리 1 + payload 2 단위), Ping 2개, 받은 Ping 2개. keepalive: 간격 2, Pong 기한 4, 시각 11까지. upgrade: U=2. deadline: U=2, 시각 5까지.
- 시나리오는 서로 분리되어 있다. keepalive 만료와 writer의 상호작용(만료 뒤 `poll_close`는 shutdown만 함)은 모델 밖이다.
- 안전 성질만 본다. 진행성(waker 등록, 32개 non-data 프레임마다 양보, Close가 결국 나감)은 검사하지 않는다. 그래서 `data_write_failed` 검사 제거처럼 영원히 `Pending`이 되는 결함은 잡지 못한다.
- 쓰기 오류는 영구적이라고 가정한다. `poll_flush_pending_close`는 오류 때 전진한 `written`을 저장하지 않으므로, 일시적 오류 뒤 재시도가 가능한 전송이면 이 가정을 다시 봐야 한다.
- Pong은 `Keepalive::sent`(flush 완료) 뒤에 온다고 가정한다. 그 전에 온 Pong은 코드가 무시한다.
- `refuse`의 쓰기가 `Pending`인 동안 U나 멈춤이 오면 `connection_rejected`와 `connection_aborted`가 둘 다 남는다. 연결당 기록 한 줄은 검사하지 않는다.
- 접속 ticket(검증·소모·`sx`), 머리 문법과 거절 순서, `X-Forwarded-For`·Origin·subprotocol 판정, Close 코드 대응표, TLS, TCP accept 루프는 뺐다. 세션 쪽 호출 순서(`crates/app/src/relay/session.rs`의 `poll_started_frame`, `close_once`, E/G/Force)는 다른 검사의 몫이다. 이 모델은 호출자가 시작한 data 프레임을 같은 바이트로 이어 쓴다고 가정한다.

## 실패했을 때

1. `statechart` 스킬로 가장 짧은 경로를 읽고, 각 단계를 위 표의 함수에 대응시킨다.
2. 그 순서가 코드에서 가능하면(가드가 없고 `await`/`Pending`에서 끼어들 수 있으면) 제품 결함이다. 모델이나 불변식을 약하게 고치지 말고 경로를 보고한다.
3. 코드가 막는 순서를 모델이 허용하면 모델 오류다. 빠진 가드를 코드 근거와 함께 넣는다.
4. `Deadlock`은 끝 상태가 아닌데 할 동작이 없는 것이다. `Done` 동작을 넓혀 숨기지 않는다.
5. 결함을 넣었는데 통과하면 그 불변식은 아무것도 지키지 못한다. 동기화를 옮기기 전에 고친다.

## 검사기 확인용 임시 변경

`--scratch`는 `scratch.json`에 따라 `crates/adapters/src/websocket_stream.rs` 사본의 `poll_close`에서 `pending_write_len() > 0` 검사를 건너뛴다. `finishes_started_frames_before_replying_to_close_within_e`는 20바이트 중 10바이트만 보낸 뒤 상대 Close를 받으면 `poll_close`가 `Pending`을 반환하는지 확인한다. 변경한 사본에서는 Close를 바로 써서 실패하고, 복원하면 통과해야 한다. 모델에서는 `close_ignores_payload`가 남은 payload를 버리고 열린 data 프레임 안에 Close를 써서 `NoInterleave`를 깬다.

## 코드가 바뀌면

1. 위 파일의 `git diff`를 동기화 커밋부터 읽는다.
2. 바뀐 가드·순서·상태를 `WebSocket.tla`에 옮기고, 새 약속에는 불변식과 결함을 함께 넣는다.
3. 검사 명령을 실행해 통과와 모든 결함 위반을 확인한다.
4. 모델이 새 코드를 설명한다고 확인한 뒤에만 동기화 커밋을 옮긴다.

동기화 커밋: `0bf36bc6690fe98990b5b790ddd092fdd546f582`
