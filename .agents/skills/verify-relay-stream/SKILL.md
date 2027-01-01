---
name: verify-relay-stream
description: "VNC Relay의 초기 repeater 교환, Mode I target 연결, 101 뒤 ticket의 rid 대조와 대기·예약·활성 sx 만료, relay 세션 엔진과 domain Session을 TLA+로 검증한다. relay/handshake.rs, relay/target.rs, relay/matching.rs의 만료 판정, relay/session.rs, dispatch·run_pair, domain/session.rs, domain/handshake.rs, TCP·WS 종료를 바꾸거나 close_cause·half-close·H/C/E/G/W/sx 마감·stream과 permit 해제를 점검할 때 사용한다. /verify-relay-stream."
---

# relay stream 상태 머신 검증

검증 원본은 `tests/formal/relay-stream/`에 있다.

- 모델·설정: [`RelayStream.tla`](../../../tests/formal/relay-stream/model/RelayStream.tla), [`RelayStream.cfg`](../../../tests/formal/relay-stream/model/RelayStream.cfg), [`Ticket.cfg`](../../../tests/formal/relay-stream/model/Ticket.cfg), [`Arrival.cfg`](../../../tests/formal/relay-stream/model/Arrival.cfg)
- 실행 명세 [`manifest.json`](../../../tests/formal/relay-stream/manifest.json), 코드 대조 기록 [`coverage.json`](../../../tests/formal/relay-stream/coverage.json), 제품 코드 변형 [`scratch.json`](../../../tests/formal/relay-stream/scratch.json)
- [입력 변경과 재사용](../../../docs/how-to/set-up-and-verify.md#상태-전이-검사)

`just formal --subsystem relay-stream`으로 강제 실행하고 `just formal-sync --subsystem relay-stream`으로 동기화 커밋 이후의 코드를 대조한다. 코드 대조 기록의 `covers`는 이 문서의 전이 설명과 함께 관리한다. 코드와 대조한 뒤에만 `sync_commit`을 갱신한다.

```
uv run --script scripts/formal_tlc.py relay-stream
```

`RelayStream.tla`를 세 설정으로 검사한다. `RelayStream.cfg`는 초기 교환·대상 연결·세션 엔진, `Ticket.cfg`는 101 뒤 대조·만료, `Arrival.cfg`는 등록 잠금 안에서 두 번 읽은 시각이 다를 수 있는 경우다. 결과는 통과든 위반이든 모두 `statechart` 스킬로 읽는다. `--scratch`를 붙이면 격리된 소스 사본에서 아래 변형을 적용하고 복원하며 Rust 시험도 실행한다.

`FV-062`는 `Ticket.cfg`와 `Arrival.cfg` 모두에서 `WaitDeadlineOrder`·`ClaimDeadlineOrder`를 검사한다. 대기 기한을 지난 것도 확실한 경우에 더 이른 세션 기한을 놓치지 않는지 `arrival_w_only`로 확인한다.

초기 요청의 분할 경계는 `just properties --subsystem relay-stream`으로 실제 Rust 파서에서도 확인한다. [기본·확장 범위](../../../docs/how-to/set-up-and-verify.md#구현-속성-테스트)는 설계 모델과 별도로 판정한다.

## 검증 대상

| 파일 | 심볼 | 모델 action·원자 단계 |
|---|---|---|
| `crates/domain/src/handshake.rs` | `HandshakeParser` (`feed`, `is_complete`, `finish`) | `HsNext`의 읽기 단계: `filled`, `trail`, `parsed`. 동기 코드 |
| `crates/app/src/relay/handshake.rs` | `exchange`, `read_request` | `HsNext`: greeting, 읽기, 결과 재확인. 한 await가 한 단계 |
| `crates/app/src/relay.rs` | `RelayService::prepare`, `close_bounded`, `started_greeting` | `HsNext`의 `closing`, `release` |
| `crates/domain/src/relay_id.rs` | `RelayId::parse`, `PartialEq` | `BindingStep`의 원래 자릿수를 유지한 문자열 비교 |
| `crates/app/src/relay.rs` | `RelayService::dispatch`, `RelayService::run_pair` | `BindingStep`: `HandshakeParser::finish` 통과 뒤 `rid` 검사, 실패 시 등록·대상 연결 전에 반환. `WaitStep`: 잠금 안에서 대기자 식별·마감 재검사·예약 취소 또는 활성화. `PairStep`: 양쪽 마감 선택, 종료 뒤 `SessionClosed`와 최근 종료 목록에 같은 원인 전달 |
| `crates/app/src/relay/matching.rs` | `dispatch`, `waiting_expiry`, `removal_reason`, `wait`, `register`, `cleanup` | `WaitStep`: 대기 검사·제거 또는 예약이 한 잠금, 활성화는 별도 잠금. 도메인이 W 경과를 알린 뒤에도 `waiting_expiry`가 원래 기한을 비교한다. `code`는 Close 선택이며 전송 완료가 아니다 |
| `crates/domain/src/matching.rs` | `WaitingTable::arrive` | `BindingStep`의 정상 등록·예약, `WaitStep`에서 W만 아는 도메인이 새 시각에 내리는 `Expired` 판정 |
| `crates/adapters/src/clock.rs` | `SystemClock::monotonic` | `ArrivalNext`의 `now`와 `arrived`: 같은 잠금에서도 각각 `elapsed()`를 읽는다 |
| `crates/app/src/relay/session.rs` | `run_session_controlled`, `close_actions`, `close_once` | `PairStep`의 반복문 첫머리와 `ApplySx`, 양쪽 종료 동작 선택 |
| `crates/adapters/src/websocket_stream.rs` | `WsRelayStream::poll_close` | `BindingStep`, `WaitStep`, `PairStep`의 1008·4008·4012·4001·4013 매핑. 새 Close를 시작할 때의 코드만 본다 |
| `crates/app/src/relay/target.rs` | `dispatch`, `connect`, `check`, `bounded` | `TgNext`: deny 재확인, `connecting` 증가(registry lock), 후보별 policy·permit·connect, 실패 시 close |
| `crates/app/src/ports.rs` | `TargetGateway`, `RelayStream`, `RelayLifecycle` | 환경 event의 경계 |
| `crates/adapters/src/target.rs` | `TcpTargetGateway` | `TgNext`의 `connect` 결과(성공, 거절, 오류, keepalive 실패) |
| `crates/adapters/src/net.rs` | `TcpRelayStream`, `classify_socket_error` | TCP `poll_close`는 write half shutdown, dead 분류는 `dead_connection` 선택지 |
| `crates/app/src/relay/session.rs` | `run_session_controlled`, `close_once`, `SessionCommand::begin`, `BufferedDirection` | `Top`(await 없는 loop 앞부분 전체가 한 단계), `Poll`, `PollStep`, `PollWsClosing`, `Wake` |
| `crates/domain/src/session.rs` | `Session` (`observe_eof`, `complete_direction`, `io_error`, `dead_connection`, `begin_admin_close`, `begin_session_expiry`, `begin_ip_denied_close`, `force_server_shutdown`, `expire_close`, `finish`, `finish_after_owner_loss`) | `Select`, `ApplyCmd`, `ApplySx`, `ApplyE`, `ForceShutdown`, `Finalize`, `OwnerLoss` |
| `crates/app/src/relay.rs` | `RelayService::run_pair`, `ActiveGuard::drop`, `RelayRuntime::start_close_locked` | `activate`(registry lock 안에서 lifecycle 확인과 등록), `Finalize`, `OwnerLoss`, 명령 수락(control lock: engine이 poll 중이 아닐 때만) |

상태 머신 목록: `HandshakeParser` 채움, 초기 교환, Mode I 연결(후보 순회, `connecting` 수, 둘째 L permit), domain `Session`(Active, Closing, Finished와 첫 close 원인), 방향별 `BufferedDirection`(읽기, 버퍼, EOF, 완료), WebSocket Viewer의 비대칭 Close(`ws_close_sent`, `terminal`), engine이 보는 lifecycle(Running, Grace, Force), 활성화와 최종 정리.

## 지키는 것과 깨졌을 때의 피해

| 불변식 | 내용 → 피해 | fault |
|---|---|---|
| `ParserNeverOverfills`, `ParsedOnlyComplete`, `TrailingPreserved` | 250바이트만 소비하고, 다 모인 뒤에만 해석하며, 남은 바이트를 보존한다 → 잘못된 대상 해석, payload 손실 | `feed_overfill`, `finish_incomplete`, `drop_trailing` |
| `GreetingViewerOnly`, `NoCloseMidGreeting` | greeting은 Viewer에게만 보내고 쓰던 frame 안에 Close를 넣지 않는다 → 프로토콜 오류 | `greet_server`, `close_inside_greeting` |
| `PreparedInTime` | H/sx 만료나 종료 뒤에는 준비 완료가 없다 | `no_result_recheck` |
| `InitialChecksFirst` | 서버의 `ID:` 필수 → 모드 활성 → 값 문법을 먼저 검사한다. 꺼진 Mode I에 4012를 보내면 기존 오류를 가린다 | `mismatch_before_policy` |
| `ExactTicketRoute`, `RejectionKeepsWaiter` | 두 역할 모두 Mode II이고 `rid`와 바이트가 같을 때만 등록·예약한다. 그 외 정상 문법 요청은 4012로 닫고 기존 상대를 건드리지 않는다 | `normalize_rid`, `remove_on_mismatch` |
| `WaitDeadlineOrder` | `sx < W`이면 `sx`부터 세션 만료(4013), 그 밖에는 W부터 대기 만료(4001)다. 동률은 W다 | `sx_wins_tie`, `arrival_w_only` |
| `ClaimDeadlineOrder` | 예약 뒤 활성화 전에 **원래 대기자**의 기한을 재검사한다. 이미 W까지 지났더라도 더 이른 `sx`를 놓치면 안 된다 | `skip_claim_sx`, `wrong_waiter` |
| `EarliestEndpoint`, `ExpireWhenDue` | 양쪽에 있는 기한 중 가장 이른 시각부터 반복문 첫머리에서 `session_expired`를 선택한다. 둘 다 없으면 만료시키지 않는다 | `later_endpoint`, `drop_lone_endpoint`, `late_expiry` |
| `ExpiredPairClosed` | 만료 시 WS·WSS는 4013, TCP는 소켓 종료를 선택하고 종료 사건과 최근 종료 목록에 `session_expired`를 넘긴다 | `wrong_expiry_close` |
| `ReleaseBeforeAbortEvent`, `OneInitialOutcome` | stream·permit을 놓은 뒤 event 하나를 남긴다 → 한도 누수, 로그 불일치 | `event_before_release`, `abort_without_event` |
| `DeniedNeverConnects`, `OnlyAllowedAddressesTried` | 거부된 client나 허용 밖 주소로 연결하지 않는다 → 접근 통제 우회 | `skip_deny`, `skip_ip_policy` |
| `OneTargetPermit`, `ConnectingBalanced`, `FailureReleasesEverything` | L 자리는 하나만 잡고 실패하면 모두 되돌린다 | `permit_per_candidate`, `connecting_leak`, `failure_keeps_viewer` |
| `HandoffInTime`, `ActivateOnlyRunning` | C 만료·종료 뒤 연결을 넘기거나 세션을 만들지 않는다 | `no_post_connect_check`, `activate_in_grace` |
| `CountedIsDelivered`, `PeerEofDelivered` | 전달한 바이트만 세고, 정상 `peer_eof`는 읽은 데이터를 모두 전달했다 → 조용한 데이터 손실 | `count_on_read`, `read_over_buffer` |
| `NoPayloadAfterCause`, `SingleWsClose` | 원인이 정해지면 payload를 더 보내지 않고 WS Close는 한 번이다 | `payload_while_closing`, `close_once_ignores_sent` |
| `FirstCauseStands`, `EofNotRelabelled`, `AcceptedCommandKeepsCause` | 첫 원인을 덮지 않고(관리자 종료의 `close_timeout`만 예외), 수락한 명령이 원인이 된다 → 감사 기록 오류 | `expire_relabels_error`, `expiry_after_eof`, `expiry_before_command` |
| `FinishedHasCause`, `ClosedExactlyOnce`, `StreamsDroppedBeforeRecord` | 끝난 세션은 원인과 `session_closed` 하나를 가지며, 그 전에 socket을 놓는다 | `force_without_label`, `owner_loss_silent`, `record_before_drop` |

`Break`를 fault 이름으로 바꾸면 표의 불변식이 위반돼야 한다. 위반이 안 나면 모델이 검사를 못 하는 것이다.

## 범위와 빠진 것

- `RelayStream.cfg`: 방향마다 chunk 1개, 후보 주소 2개, parser는 2단위(1단위 = 125바이트), 읽기 크기 1–3단위. WebSocket은 Viewer 쪽만 켜고 끈다. H/sx·C·E·G는 도달 여부만 본다. 초기 교환의 H와 `sx` 사유 구분, `MAX_TIMER_STEP`, E를 읽는 시점, reload 뒤의 값은 다루지 않는다.
- [Active 중계 스펙](../../../docs/specs/relay.md) RLY-R21·R22, RLY-029~032 및 [WebSocket 계약 1.9.5절](../../../docs/contracts/websocket-relay-v2.md#195-101-뒤의-중계-id-대조와-세션-만료)을 따른다. `Ticket.cfg`는 `binding`, `wait`, `pair`를 독립적으로 시작한다. `binding`은 101 뒤 양 역할, `0123`·`123`·`124`, 접두어 유무, 선택한 모드의 활성 여부, 문법 결과와 같은 요청 ID의 반대 역할 대기자 0·1명이다. 정상 등록에는 빈 자리와 유효한 두 연결을 가정한다.
- `wait`는 W=2, 각 `sx`는 없음(0) 또는 1·2·3, 관측 시각은 0~3이다. 기한의 순서·동률·경과를 나타내며 실제 초 단위가 아니다. `Ticket.cfg`는 예약할 때 같은 시각을 두 번 읽는 경우, `Arrival.cfg`는 두 번째 시각이 더 늦을 수도 있는 경우다. 활성화 직전 시각은 양쪽 설정에서 모두 독립적으로 진행한다. 기존 대기자만 재검사하고 도착자의 `sx`는 등록 전 유효한 경우로 한정한다.
- `pair`는 각 끝이 TCP 또는 WS·WSS이며 `sx`를 가진 쪽은 WS·WSS다. 양쪽 기한이 없거나 한쪽만 있거나 둘 다 있을 수 있다. `actions`의 1은 TCP 종료다. 경합 없는 정상 정리에서 양쪽 종료 선택과 기록을 검사한다. Close 전달 성공, 종료 목록 보관·축출, 사건 필드 전체는 검사하지 않는다. 명령·종료·EOF와의 경합은 `RelayStream.cfg`의 단일 `sx` 신호로 검사한다.
- 안전성만 본다. 언젠가 끝난다는 성질, 32회마다의 yield, 방향 공정성은 보지 않는다.
- WebSocket frame codec, ping/pong, 진행 중 frame의 나머지 쓰기(`poll_started_frame`), 제어 frame flush 오류, TLS·upgrade는 다루지 않는다.
- ticket 발급·서명·재사용·101 전 검사, `sx`의 단조 시각 변환, 문법 파서 내부, 등록 한도·중복·예약 소유권 전반, metrics 값, TCP accept loop는 다루지 않는다. ticket 시나리오는 Running이며 차단이나 무관한 대기자 교체가 없다고 가정한다.
- `ActiveGuard`가 취소로 drop될 때는 `SessionPair`의 필드 순서 때문에 Viewer permit이 Server/target socket보다 먼저 풀린다(동기 drop 안의 짧은 순간). `StreamsDroppedBeforeRecord`는 이 순서를 보지 않는다.

## 실패 판별

`statechart`에 `tests/formal/relay-stream/model/RelayStream.tla`와 같은 폴더의 해당 설정을 `--config`로 넘긴다. `scen`과 `tk.pc`로 단계를 나누고 `waiter`·`ends`·`now`·`arrived`·`code`를 보존한다. 잠금 안의 두 표본을 별도 전이로 나누지 않는다. 상태가 많아 그림이 생략되면 `.work/tmp/verification/relay-stream/<설정 또는 fault>/tlc.log`에서 최단 경로를 읽는다.

- `arrival_w_only` (`Arrival.cfg`): 뷰어 대기(`sx=1`, W=2) → `sx` 없는 서버 도착 → `removal_reason`이 0을 읽어 유지 → `WaitingTable::arrive`가 2를 읽어 `Expired` 반환. 이때 더 이른 `sx`를 무시하면 4013 대신 4001을 선택한다. 사본에서 이 변형을 넣으면 `arrival_crossing_both_deadlines_preserves_earlier_ticket_expiry`가 실패해야 한다. 원복 후에는 기존 뷰어의 `SessionExpired`와 새 서버의 대기 등록을 확인한다.
- `normalize_rid`: `ID:123`과 `rid=0123`을 같다고 보고 등록 단계 진입 → `ExactTicketRoute` 위반. `remove_on_mismatch`는 4012로 거절하면서 상대까지 제거한다.
- `sx_wins_tie`: `sx=W=2`에 4013을 선택한다. `skip_claim_sx`: `sx=1`인 대기자를 0에 예약 → 2에 재검사하면서 4001을 선택한다. `scratch.json`은 각각 `<`를 `<=`로, 예약 후 `deadline.filter`를 항상 거짓으로 바꾼다. `ticket_waiting_uses_earlier_sx_or_w_and_w_wins_ties`, `ticket_sx_crossed_during_claim_never_activates_even_after_w`가 각각 실패하고 복원 후 통과해야 한다.
- `later_endpoint`: 두 기한 1·2 중 2를 선택한다. `late_expiry`는 기한과 같은 시각에 활성으로 남고, `wrong_expiry_close`는 만료 원인을 선택하고도 WS에 4001을 보낸다.

1. `statechart`로 가장 짧은 경로를 읽고, 각 단계를 위 표의 심볼에서 확인한다.
2. 코드도 같은 순서를 허용하면 제품 결함이다. 반례를 코드 용어로 보고한다. 모델이나 불변식을 약화하지 않는다.
3. 코드가 그 단계를 막거나 원자 단위가 다르면 모델 오류다. 모델을 코드에 맞춘다.
4. 시험적 변경 확인: `crates/domain/src/session.rs`의 `begin_session_expiry`에서 아래를 지우면 EOF 뒤의 `sx` 만료가 `session_expired`로 원인을 바꾼다. 같은 내용이 `scratch.json`에 있고, 대응 fault는 `expiry_after_eof`다.

   ```rust
   if self.state != State::Active {
       return Ok(false);
   }
   ```

   `session_expiry_never_replaces_an_existing_close_transition`의 EOF 사례가 실패하고 복원한 뒤에는 통과해야 한다. 모델의 예상 경로는 활성화 → 한 방향 EOF → `sx` 도달 → 반복문 첫머리에서 원인 선택 → `EofNotRelabelled` 위반이다.

## 동기화

위 표의 파일이 바뀌면 바뀐 심볼을 읽고 action, 원자 단계, 범위를 고친 뒤 명령을 다시 실행한다. 새 close 원인, `Step`·`Wake` 종류, lifecycle 단계, 초기 교환 결과가 생기면 모델에도 넣는다. 모델이 새 커밋의 코드를 설명한다고 확인한 뒤에만 동기화 커밋을 옮긴다. 정리는 `formal-verification` 스킬을 따른다.
