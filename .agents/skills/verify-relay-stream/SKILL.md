---
name: verify-relay-stream
description: "VNC Relay의 초기 repeater 교환, Mode I target 연결, relay 세션 엔진과 domain Session의 상태 머신을 TLA+로 검증한다. relay/handshake.rs, relay/target.rs, relay/session.rs, run_pair의 활성화·종료, domain/session.rs, domain/handshake.rs의 HandshakeParser, TCP stream 종료를 바꿀 때, 또는 close_cause·half-close·H/C/E/G/sx 마감·stream과 permit 해제를 점검할 때 사용한다. /verify-relay-stream. 대기 표와 ID 짝짓기(registry)는 다루지 않는다."
---

# relay stream 상태 머신 검증

동기화 커밋: `0bf36bc6690fe98990b5b790ddd092fdd546f582`

```
uv run --script .agents/skills/check.py relay-stream
```

모델은 `RelayStream.tla`, 설정은 `RelayStream.cfg`다. 결과는 통과든 위반이든 모두 `statechart` 스킬로 읽는다. `--scratch`를 붙이면 격리된 소스 사본에서 아래 변형을 적용하고 복원하며 Rust 시험도 실행한다.

## 검증 대상

| 파일 | 심볼 | 모델 action·원자 단계 |
|---|---|---|
| `crates/domain/src/handshake.rs` | `HandshakeParser` (`feed`, `is_complete`, `finish`) | `HsNext`의 읽기 단계: `filled`, `trail`, `parsed`. 동기 코드 |
| `crates/app/src/relay/handshake.rs` | `exchange`, `read_request` | `HsNext`: greeting, 읽기, 결과 재확인. 한 await가 한 단계 |
| `crates/app/src/relay.rs` | `RelayService::prepare`, `close_bounded`, `started_greeting` | `HsNext`의 `closing`, `release` |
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

- 방향마다 chunk 1개, 후보 주소 2개, parser는 2단위(1단위 = 125바이트), 읽기 크기 1–3단위. WebSocket은 Viewer 쪽만 켜고 끈다. 전체 상태는 30,000개 미만이다.
- 시간은 마감 도달 여부만 있다. 마감 값, 시계 점프, `MAX_TIMER_STEP`, E를 읽는 시점, reload 뒤의 값은 다루지 않는다.
- 안전성만 본다. 언젠가 끝난다는 성질, 32회마다의 yield, 방향 공정성은 보지 않는다.
- WebSocket frame codec, ping/pong, 진행 중 frame의 나머지 쓰기(`poll_started_frame`), 제어 frame flush 오류, TLS·upgrade는 다루지 않는다.
- 대기 표, ID 짝짓기, claim, `WaitingExpired` 경로, ticket 불일치, metrics 값, TCP accept loop는 다루지 않는다.
- 요청 문법(`ID:` 접두어, 대상 주소 파싱)은 순수 함수라 모델에 없다. 단위 시험이 담당한다.
- `ActiveGuard`가 취소로 drop될 때는 `SessionPair`의 필드 순서 때문에 Viewer permit이 Server/target socket보다 먼저 풀린다(동기 drop 안의 짧은 순간). `StreamsDroppedBeforeRecord`는 이 순서를 보지 않는다.

## 실패 판별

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

위 표의 파일이 바뀌면 바뀐 심볼을 읽고 action, 원자 단계, 범위를 고친 뒤 명령을 다시 실행한다. 새 close 원인, `Step`·`Wake` 종류, lifecycle 단계, 초기 교환 결과가 생기면 모델에도 넣는다. 모델이 새 커밋의 코드를 설명한다고 확인한 뒤에만 동기화 커밋을 옮긴다. 정리는 `maintain-formal-verification-skill`을 따른다.
