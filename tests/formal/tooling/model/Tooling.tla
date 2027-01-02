------------------------------ MODULE Tooling ------------------------------
(* 개발 도구(xtask, scripts), 시험 도구(testkit), 도움말 실행 코드(web/help)의
   상태 기계. 시나리오 하나를 Init에서 고르고 그 시나리오의 동작만 실행한다.
   시나리오끼리는 상태를 나누지 않는다. 코드 대응은 ../README.md의 표에 있다. *)
EXTENDS Naturals, Sequences, FiniteSets

CONSTANT Break

\* fault: gate_continues GateStopsAtFirstFailure
\* fault: gate_error_passes GatePassMeansAllPassed
\* fault: parser_keeps_doctest_target ResultBelongsToRunningTarget
\* fault: marker_flush_keeps_test_flag MarkerOnlyOnTestFunction
\* fault: marker_no_final_flush MarkerNeverDropped
\* fault: spec_any_fence_closes IdsOnlyFromAcceptanceText
\* fault: progress_no_erase StatusErasedBeforeText
\* fault: progress_draws_mid_line NoStatusOnPartialLine
\* fault: progress_unlock_before_write DrawnMatchesTerminal
\* fault: keys_truncate_existing KeysNeverOverwrite
\* fault: keys_no_discard FailedKeysLeaveNoHalfPair
\* fault: keys_hide_cleanup_error NamesRetainedKeys
\* fault: package_keeps_stage ArchiveHoldsOnlyThisRun
\* fault: package_ignores_notices FailedNoticesWriteNoArchive
\* fault: cdp_event_as_reply CdpReturnsOwnReply
\* fault: cdp_retries_any_method CdpRetriesOnlyEvaluate
\* fault: cdp_ring_unbounded CdpNetworkRingBounded
\* fault: nav_skips_loader_wait NavigationReturnsNewDocument
\* fault: browser_released_before_handshake NoOrphanBrowser
\* fault: live_retries_any_exit ServeRetriedOnlyOnBindFailure
\* fault: live_retry_unbounded ServeSpawnsBounded
\* fault: live_keeps_old_log ReadyLogIsOwnAttempt
\* fault: proxy_once_reused OnceFaultUsedOnce
\* fault: proxy_forwards_injected InjectedNeverForwarded
\* fault: proxy_hold_ignored HeldResponseWaitsForRelease
\* fault: proxy_no_join ShutdownJoinsProxyWorkers
\* fault: framing_eof_is_success ProxyOkOnlyWhenComplete
\* fault: framing_interim_is_final ProxyOkOnlyWhenComplete
\* fault: framing_length_first ProxyOkOnlyWhenComplete
\* fault: ansi_osc_ends_on_bel_only AnsiDropsOnlyControl
\* fault: ansi_short_escape AnsiDropsOnlyControl
\* fault: block_returns_first_archive ArchivedLogIsTheHeldFile
\* fault: popup_recaptures_focus PopupReturnsFocus
\* fault: help_reload_while_loading SearchLoadsOneAtATime
\* fault: help_renders_without_sections SearchResultsNeedSections
\* fault: help_no_retry_after_failure SearchReopenRetries
\* fault: lang_prefers_browser RootHonoursSavedChoice
\* fault: lang_unvalidated_saved RootGoesToExistingBook
\* fault: history_skips_trailer HealthyGitNeverUnavailable
\* fault: history_not_closed GitBatchReaped
\* fault: publish_entry_first CompareEntryImpliesBothSides
\* fault: publish_keeps_old_entry CompareEntryImpliesBothSides
\* fault: publish_check_writes CheckModeWritesNothing
\* fault: scenes_no_placeholder SceneEndsAtItsOwnTag
\* fault: pane_accepts_stale_load PaneShowsSelection
\* fault: pane_no_reload PaneNavigationIsUndone

VARIABLES sc, s
vars == <<sc, s>>

B(f) == Break = f
Books == {"ko", "en"}

----------------------------------------------------------------------------
(* gate: xtask/src/gate.rs run. 여섯 검사를 셋으로 줄였다. *)
NChecks == 3
GateInit == [i |-> 1, ran |-> {}, judged |-> {}, bad |-> {}, verdict |-> "none"]
GateNext ==
  /\ s.verdict = "none"
  /\ \/ /\ s.i <= NChecks
        /\ \E r \in {"pass", "fail", "error"} :
             LET ok == r = "pass" \/ (B("gate_error_passes") /\ r = "error")
             IN s' = [s EXCEPT !.ran = @ \cup {s.i},
                               !.bad = IF r = "pass" THEN @ ELSE @ \cup {s.i},
                               !.judged = IF ok THEN @ ELSE @ \cup {s.i},
                               !.i = IF ok \/ B("gate_continues") THEN @ + 1 ELSE @,
                               !.verdict = IF ok \/ B("gate_continues") THEN "none" ELSE "fail"]
     \/ /\ s.i > NChecks
        /\ s' = [s EXCEPT !.verdict = IF s.judged = {} THEN "pass" ELSE "fail"]
GateDone == s.verdict # "none"
GateStopsAtFirstFailure == sc = "gate" => \A f \in s.judged : \A r \in s.ran : r <= f
GatePassMeansAllPassed ==
  sc = "gate" => (s.verdict = "pass" => s.bad = {} /\ s.ran = 1..NChecks)

----------------------------------------------------------------------------
(* testout: xtask/src/scenarios/test_run.rs OutputParser::feed.
   cur는 parser의 current, real은 지금 실제로 출력하는 대상. *)
OutInit == [cur |-> "none", real |-> "none", n |-> 0, rec |-> {}]
OutNext ==
  /\ s.n < 4
  /\ \/ \E t \in {"a", "b"} : s' = [s EXCEPT !.cur = t, !.real = t, !.n = @ + 1]
     \/ s' = [s EXCEPT !.cur = "none", !.real = "unknown", !.n = @ + 1]
     \/ s' = [s EXCEPT !.cur = IF B("parser_keeps_doctest_target") THEN @ ELSE "none",
                       !.real = "doc", !.n = @ + 1]
     \/ s' = [s EXCEPT !.rec = IF s.cur = "none" THEN @ ELSE @ \cup {<<s.cur, s.real>>},
                       !.n = @ + 1]
OutDone == s.n = 4
ResultBelongsToRunningTarget == sc = "testout" => \A p \in s.rec : p[1] = p[2]

----------------------------------------------------------------------------
(* marker: xtask/src/scenarios/markers.rs scan. pend는 pending 표식 수,
   flag는 is_test, real은 직전 항목 경계 뒤에 #[test]가 정말 있었는지. *)
MarkInit == [pend |-> 0, flag |-> FALSE, real |-> FALSE, seen |-> 0, attached |-> 0,
             bad |-> 0, wrong |-> FALSE, done |-> FALSE, n |-> 0]
Flushed(r) == [r EXCEPT !.bad = @ + r.pend, !.pend = 0,
                        !.flag = IF B("marker_flush_keeps_test_flag") THEN @ ELSE FALSE,
                        !.real = FALSE]
MarkNext ==
  /\ ~s.done
  /\ \/ /\ s.n < 5
        /\ \/ s.seen < 2 /\ s' = [s EXCEPT !.pend = @ + 1, !.seen = @ + 1, !.n = @ + 1]
           \/ s' = [s EXCEPT !.flag = TRUE, !.real = TRUE, !.n = @ + 1]
           \/ IF s.flag /\ s.pend > 0
              THEN s' = [s EXCEPT !.attached = @ + s.pend, !.pend = 0, !.flag = FALSE,
                                  !.real = FALSE, !.wrong = @ \/ ~s.real, !.n = @ + 1]
              ELSE s' = [Flushed(s) EXCEPT !.n = @ + 1]
           \/ s' = [Flushed(s) EXCEPT !.n = @ + 1]
     \/ s' = IF B("marker_no_final_flush") THEN [s EXCEPT !.done = TRUE]
             ELSE [Flushed(s) EXCEPT !.done = TRUE]
MarkDone == s.done
MarkerOnlyOnTestFunction == sc = "marker" => ~s.wrong
MarkerNeverDropped == sc = "marker" => (s.done => s.attached + s.bad = s.seen)

----------------------------------------------------------------------------
(* spec: xtask/src/scenarios/spec.rs parse. fence/sec는 parser,
   tf/ts는 Markdown 규칙대로 읽은 값. 0은 fence 밖. *)
SpecInit == [fence |-> 0, sec |-> FALSE, tf |-> 0, ts |-> FALSE, wrong |-> FALSE, n |-> 0]
SpecNext ==
  /\ s.n < 5
  /\ \/ \E h \in BOOLEAN :
          s' = [s EXCEPT !.sec = IF s.fence = 0 THEN h ELSE @,
                         !.ts = IF s.tf = 0 THEN h ELSE @, !.n = @ + 1]
     \/ \E len \in {3, 4} :
          s' = [s EXCEPT
                  !.fence = IF s.fence = 0 THEN len
                            ELSE IF len >= s.fence \/ B("spec_any_fence_closes") THEN 0 ELSE @,
                  !.tf = IF s.tf = 0 THEN len ELSE IF len >= s.tf THEN 0 ELSE @,
                  !.n = @ + 1]
     \/ s' = [s EXCEPT !.wrong = @ \/ (s.fence = 0 /\ s.sec /\ (s.tf # 0 \/ ~s.ts)),
                       !.n = @ + 1]
SpecDone == s.n = 5
IdsOnlyFromAcceptanceText == sc = "spec" => ~s.wrong

----------------------------------------------------------------------------
(* screen: xtask/src/progress.rs Screen::frame과 write_frame. 화면 Mutex를 쥔
   채로 frame을 만들고 stderr에 쓰므로 한 단계다. line은 터미널에 상태줄이 있는지,
   partial은 끝나지 않은 로그 줄이 있는지. held는 잠금을 먼저 푸는 고장에서만 쓴다. *)
ScrInit == [line |-> FALSE, drawn |-> FALSE, start |-> TRUE, partial |-> FALSE,
            tests |-> TRUE, corrupt |-> FALSE, held |-> "none", n |-> 0]
\* text: "none"(tick), "full"(개행으로 끝남), "part"(개행 없음)
Draws(text) ==
  LET start == IF text = "none" THEN s.start ELSE text = "full"
  IN s.tests /\ (start \/ B("progress_draws_mid_line"))
Frame(text) ==
  LET start == IF text = "none" THEN s.start ELSE text = "full"
      erase == s.drawn /\ ~B("progress_no_erase")
      left  == s.line /\ ~erase
      mid   == IF text = "none" THEN s.partial ELSE text = "part"
  IN [s EXCEPT !.start = start,
               !.corrupt = @ \/ (text # "none" /\ left),
               !.line = left \/ Draws(text),
               !.drawn = Draws(text),
               !.partial = mid,
               !.n = @ + 1]
ScrNext ==
  \/ /\ s.n < 5
     /\ \/ \E text \in {"full", "part"} : s' = Frame(text)
        \/ /\ ~B("progress_unlock_before_write")
           /\ s' = Frame("none")
        \/ /\ B("progress_unlock_before_write") /\ s.held = "none"
           /\ s' = [s EXCEPT !.drawn = Draws("none"), !.held = "tick", !.n = @ + 1]
        \/ /\ s.tests
           /\ s' = [s EXCEPT !.tests = FALSE, !.n = @ + 1]
  \/ /\ s.held = "tick"
     /\ s' = [s EXCEPT !.line = s.drawn, !.held = "none"]
ScrDone == s.n = 5 /\ s.held = "none"
StatusErasedBeforeText == sc = "screen" => ~s.corrupt
NoStatusOnPartialLine == sc = "screen" => (s.line => ~s.partial)
DrawnMatchesTerminal == sc = "screen" => s.drawn = s.line

----------------------------------------------------------------------------
(* keys: xtask/src/ticket.rs write_keys, write_new, discard. 다른 프로세스가
   검사와 생성 사이에 파일을 만들 수 있다. *)
KeyInit == [pc |-> "check", priv |-> "absent", pub |-> "absent", over |-> FALSE,
            stuck |-> {}, named |-> {}, result |-> "none"]
\* Separate removal attempts: failure to remove the public file must not
\* hide either error or prevent the private-file cleanup.
RemoveKey(key, next) ==
  \E removed \in BOOLEAN :
    s' = [s EXCEPT ![key] = IF removed THEN "absent" ELSE @,
                   !.stuck = IF removed THEN @ ELSE @ \cup {key},
                   !.named = IF removed \/ B("keys_hide_cleanup_error") THEN @ ELSE @ \cup {key},
                   !.pc = next, !.result = IF next = "end" THEN "err" ELSE @]
KeyNext ==
  \/ /\ s.pc \in {"check", "priv", "pub"}
     /\ \/ s.priv = "absent" /\ s' = [s EXCEPT !.priv = "theirs"]
        \/ s.pub = "absent" /\ s' = [s EXCEPT !.pub = "theirs"]
  \/ /\ s.pc = "check"
     /\ s' = IF s.priv = "absent" /\ s.pub = "absent" THEN [s EXCEPT !.pc = "priv"]
             ELSE [s EXCEPT !.pc = "end", !.result = "err"]
  \/ /\ s.pc = "priv"
     /\ IF s.priv # "absent" /\ ~B("keys_truncate_existing")
        THEN s' = [s EXCEPT !.pc = "end", !.result = "err"]
        ELSE s' = [s EXCEPT !.priv = "mine", !.pc = "writePriv",
                            !.over = @ \/ s.priv = "theirs"]
  \/ /\ s.pc = "writePriv"
     /\ \E step \in {"pub", "removePriv"} : s' = [s EXCEPT !.pc = step]
  \/ /\ s.pc = "pub"
     /\ \/ /\ s.pub = "absent"
           /\ s' = [s EXCEPT !.pub = "mine", !.pc = "writePub"]
        \/ s' = [s EXCEPT !.pc = "removePriv"]
  \/ /\ s.pc = "writePub"
     /\ \/ s' = [s EXCEPT !.pc = "end", !.result = "ok"]
        \/ s' = [s EXCEPT !.pc = "removePub"]
  \/ /\ s.pc = "removePub" /\ RemoveKey("pub", "removePriv")
  \/ /\ s.pc = "removePriv"
     /\ IF B("keys_no_discard") THEN s' = [s EXCEPT !.pc = "end", !.result = "err"]
        ELSE RemoveKey("priv", "end")
KeyDone == s.pc = "end"
KeysNeverOverwrite == sc = "keys" => ~s.over
FailedKeysLeaveNoHalfPair ==
  sc = "keys" /\ s.result = "err" =>
    \A key \in {"priv", "pub"} : s[key] = "mine" => key \in s.stuck
NamesRetainedKeys == sc = "keys" /\ s.result = "err" => s.named = s.stuck

----------------------------------------------------------------------------
(* package: xtask/src/package.rs run. stage에 이전 실행의 파일이 남아 있을 수 있다. *)
PkgInit(dirty) == [pc |-> "build", stage |-> dirty, archive |-> "old", noticesBad |-> FALSE]
PkgNext ==
  \/ /\ s.pc = "build"
     /\ \/ s' = [s EXCEPT !.pc = "notices"]
        \/ s' = [s EXCEPT !.pc = "end"]
  \/ /\ s.pc = "notices"
     /\ \/ s' = [s EXCEPT !.pc = "stage"]
        \/ s' = [s EXCEPT !.noticesBad = TRUE,
                          !.pc = IF B("package_ignores_notices") THEN "stage" ELSE "end"]
  \/ /\ s.pc = "stage"
     /\ s' = [s EXCEPT !.stage = IF B("package_keeps_stage") THEN @ ELSE FALSE, !.pc = "rm"]
  \/ /\ s.pc = "rm"
     /\ s' = [s EXCEPT !.archive = "none", !.pc = "tar"]
  \/ /\ s.pc = "tar"
     /\ \/ s' = [s EXCEPT !.archive = IF s.stage THEN "mixed" ELSE "fresh", !.pc = "end"]
        \/ s' = [s EXCEPT !.pc = "end"]
PkgDone == s.pc = "end"
ArchiveHoldsOnlyThisRun == sc = "package" => s.archive # "mixed"
FailedNoticesWriteNoArchive == sc = "package" => (s.noticesBad => s.archive = "old")

----------------------------------------------------------------------------
(* cdp: crates/testkit/src/cdp.rs Browser::command. 명령은 동기이며 그 사이에
   id 없는 이벤트가 올 수 있다. Runtime.evaluate만 context 소멸 때 새 id로 다시 보낸다. *)
Cap == 2
CdpInit(m) == [method |-> m, id |-> 1, sends |-> 1, ring |-> 0, result |-> "none",
               from |-> 0, n |-> 0]
CdpNext ==
  /\ s.result = "none"
  /\ \/ /\ s.n < 4
        /\ \/ IF B("cdp_event_as_reply")
              THEN s' = [s EXCEPT !.result = "ok", !.from = 0]
              ELSE s' = [s EXCEPT !.ring = IF @ < Cap \/ B("cdp_ring_unbounded")
                                           THEN @ + 1 ELSE @,
                                  !.n = @ + 1]
           \/ IF s.method = "eval" \/ B("cdp_retries_any_method")
              THEN s' = [s EXCEPT !.id = @ + 1, !.sends = @ + 1, !.n = @ + 1]
              ELSE s' = [s EXCEPT !.result = "panic"]
     \/ s' = [s EXCEPT !.result = "ok", !.from = s.id]
     \/ s' = [s EXCEPT !.result = "panic"]  \* 오류 응답, Close, 기한 초과
CdpDone == s.result # "none"
CdpReturnsOwnReply == sc = "cdp" => (s.result = "ok" => s.from = s.id)
CdpRetriesOnlyEvaluate == sc = "cdp" => (s.method # "eval" => s.sends = 1)
CdpNetworkRingBounded == sc = "cdp" => s.ring <= Cap

----------------------------------------------------------------------------
(* nav: Browser::navigate(cdp.rs)와 reload(dashboard_cdp.rs). loaderId가 바뀐 것을
   본 다음에 readyState를 기다린다. *)
NavInit == [doc |-> "old",
            pc |-> IF B("nav_skips_loader_wait") THEN "ready" ELSE "loader"]
NavNext ==
  \/ s.doc = "old" /\ s' = [s EXCEPT !.doc = "loading"]
  \/ s.doc = "loading" /\ s' = [s EXCEPT !.doc = "new"]
  \/ s.pc = "loader" /\ s.doc # "old" /\ s' = [s EXCEPT !.pc = "ready"]
  \/ s.pc = "ready" /\ s.doc # "loading" /\ s' = [s EXCEPT !.pc = "returned"]
NavDone == s.pc = "returned" /\ s.doc = "new"
NavigationReturnsNewDocument == sc = "nav" => (s.pc = "returned" => s.doc = "new")

----------------------------------------------------------------------------
(* browser: Browser::start의 프로세스 소유권. StartingBrowser와 Browser의 Drop이
   패닉 때 프로세스를 끝낸다. 손에서 놓은 (child, dir) 튜플은 끝내지 않는다. *)
BrInit == [pc |-> 1, owner |-> "starting", alive |-> TRUE, over |-> FALSE]
\* pc: 1 DevTools 포트 대기, 2 대상 조회, 3 WebSocket 연결, 4 설정 명령, 5 사용
BrNext ==
  /\ ~s.over
  /\ \/ /\ s.pc < 5
        /\ s' = [s EXCEPT !.pc = @ + 1,
                          !.owner = IF s.pc = 2 /\ B("browser_released_before_handshake")
                                    THEN "none"
                                    ELSE IF s.pc = 3 THEN "browser" ELSE @]
     \/ \* 패닉 또는 정상 종료: 지금 소유자의 Drop
        s' = [s EXCEPT !.over = TRUE, !.alive = (s.owner = "none")]
BrDone == s.over
NoOrphanBrowser == sc = "browser" => (s.over => ~s.alive)

----------------------------------------------------------------------------
(* serve: crates/testkit/src/live.rs Server::start_transformed의 재시도.
   logged는 events.jsonl에 줄을 남긴 시도 번호의 집합. *)
SrvInit == [retries |-> 2, attempt |-> 1, logged |-> {1}, pc |-> "wait",
            badRetry |-> FALSE]
SrvRetry(cause) ==
  s' = [s EXCEPT !.retries = IF B("live_retry_unbounded") THEN @ ELSE @ - 1,
                 !.attempt = @ + 1,
                 !.logged = (IF B("live_keeps_old_log") THEN @ ELSE {}) \cup {s.attempt + 1},
                 !.badRetry = @ \/ cause # "bind"]
SrvNext ==
  /\ s.pc = "wait"
  /\ \/ s' = [s EXCEPT !.pc = "ready"]
     \/ \E cause \in {"bind", "other"} :
          IF s.retries > 0 /\ (cause = "bind" \/ B("live_retries_any_exit"))
                /\ s.attempt < 4
          THEN SrvRetry(cause)
          ELSE s' = [s EXCEPT !.pc = "panic"]
     \/ s' = [s EXCEPT !.pc = "panic"]  \* readiness 기한
SrvDone == s.pc # "wait"
ServeRetriedOnlyOnBindFailure == sc = "serve" => ~s.badRetry
ServeSpawnsBounded == sc = "serve" => s.attempt <= 3
ReadyLogIsOwnAttempt == sc = "serve" => (s.pc = "ready" => s.logged = {s.attempt})

----------------------------------------------------------------------------
(* proxy: crates/testkit/src/dashboard_proxy.rs Proxy::start, exchange, forward,
   shutdown. 연결 둘, 규칙 하나. 규칙을 고르고 지우는 것은 rules 잠금 하나 안이다.
   once 규칙 하나만 다룬다. *)
W == {1, 2}
PxInit(k) == [kind |-> k, rule |-> TRUE, ph |-> [w \in W |-> "idle"],
              got |-> [w \in W |-> "none"], fwd |-> {}, wrote |-> {},
              released |-> FALSE, stop |-> FALSE, joined |-> FALSE]
PxWrite(w) == s' = [s EXCEPT !.wrote = @ \cup {w}, !.ph[w] = "done"]
PxNext ==
  \/ \E w \in W :
       \/ s.ph[w] = "idle" /\ ~s.stop /\ s' = [s EXCEPT !.ph[w] = "read"]
       \/ /\ s.ph[w] = "read"  \* 규칙 선택
          /\ s' = [s EXCEPT !.got[w] = IF s.rule THEN s.kind ELSE "none",
                            !.rule = IF B("proxy_once_reused") THEN @ ELSE FALSE,
                            !.ph[w] = "forward"]
       \/ /\ s.ph[w] \in {"forward", "retry"}
          /\ IF s.got[w] = "error"
             THEN s' = [s EXCEPT !.wrote = @ \cup {w}, !.ph[w] = "done",
                                 !.fwd = IF B("proxy_forwards_injected") THEN @ \cup {w} ELSE @]
             ELSE \/ s.ph[w] = "forward" /\ s' = [s EXCEPT !.ph[w] = "retry"]
                  \/ s' = [s EXCEPT !.ph[w] = "done"]  \* 연결 실패: 이 요청만 끝낸다.
                  \/ s' = [s EXCEPT !.fwd = @ \cup {w}, !.ph[w] = "respond"]
       \/ /\ s.ph[w] = "respond"
          /\ IF s.got[w] = "hold"
             THEN \/ (s.released \/ B("proxy_hold_ignored")) /\ PxWrite(w)
                  \/ s.stop /\ s' = [s EXCEPT !.ph[w] = "done"]
             ELSE PxWrite(w)
  \/ ~s.released /\ s' = [s EXCEPT !.released = TRUE]
  \/ ~s.stop /\ s' = [s EXCEPT !.stop = TRUE]
  \/ /\ s.stop /\ ~s.joined
     /\ B("proxy_no_join") \/ \A w \in W : s.ph[w] \in {"idle", "done"}
     /\ s' = [s EXCEPT !.joined = TRUE]
PxDone == s.joined /\ s.released /\ \A w \in W : s.ph[w] \in {"idle", "done"}
OnceFaultUsedOnce == sc = "proxy" => Cardinality({w \in W : s.got[w] # "none"}) <= 1
InjectedNeverForwarded == sc = "proxy" => \A w \in W : s.got[w] = "error" => w \notin s.fwd
HeldResponseWaitsForRelease ==
  sc = "proxy" => \A w \in s.wrote : s.got[w] = "hold" => s.released
ShutdownJoinsProxyWorkers ==
  sc = "proxy" => (s.joined => \A w \in W : s.ph[w] \in {"idle", "done"})

----------------------------------------------------------------------------
(* framing: final_head skips a provisional response (not 101). head marks
   the final header. A transfer coding overrides Content-Length: 0. *)
FrInit(m) == [mode |-> m, interim |-> FALSE, head |-> FALSE,
              units |-> 0, last |-> FALSE, eof |-> FALSE, result |-> "none"]
Chunked(m) == m \in {"chunked", "chunked+length"}
CloseDelimited(m) == m \in {"close", "other-coding+length"}
Complete(r) ==
  /\ r.head
  /\ \/ r.mode \in {"length", "request"} /\ r.units = 2
     \/ Chunked(r.mode) /\ r.last
     \/ CloseDelimited(r.mode) /\ r.eof
FrNext ==
  /\ s.result = "none"
  /\ IF Complete(s)
     THEN s' = [s EXCEPT !.result = "ok"]
     ELSE \/ ~s.head /\ ~s.interim /\ s.mode # "request"
             /\ s' = [s EXCEPT !.interim = TRUE,
                      !.result = IF B("framing_interim_is_final") THEN "ok" ELSE "none"]
          \/ ~s.head /\ s' = [s EXCEPT !.head = TRUE]
          \/ s.head /\ s.mode \in {"chunked+length", "other-coding+length"}
             /\ B("framing_length_first") /\ s' = [s EXCEPT !.result = "ok"]
          \/ s.head /\ s.units < 2 /\ ~s.last /\ s' = [s EXCEPT !.units = @ + 1]
          \/ s.head /\ Chunked(s.mode) /\ ~s.last /\ s' = [s EXCEPT !.last = TRUE]
          \/ s' = [s EXCEPT !.eof = TRUE,
                   !.result = IF s.head /\ (CloseDelimited(s.mode) \/ B("framing_eof_is_success"))
                              THEN "ok" ELSE "err"]
FrDone == s.result # "none"
ProxyOkOnlyWhenComplete == sc = "framing" => (s.result = "ok" => Complete(s))

----------------------------------------------------------------------------
(* ansi: crates/testkit/src/log_reopen.rs plain. 입력은 잘 만든 조각(글자, 문자 집합 지정, CSI,
   BEL로 끝나는 OSC, ESC \ 로 끝나는 OSC)의 열이다. 각 글자에는 출력해야 하는지(p)가 있다. *)
C(c, p) == [c |-> c, p |-> p]
Segments ==
  { <<C("t", TRUE)>>,
    <<C("esc", FALSE), C("+", FALSE), C("0", FALSE)>>,
    <<C("esc", FALSE), C("+", FALSE), C("+", FALSE), C("0", FALSE)>>,
    <<C("esc", FALSE), C("[", FALSE), C("1", FALSE), C("m", FALSE)>>,
    <<C("esc", FALSE), C("]", FALSE), C("t", FALSE), C("bel", FALSE)>>,
    <<C("esc", FALSE), C("]", FALSE), C("t", FALSE), C("esc", FALSE), C("\\", FALSE)>> }
AnsiInit == [q |-> <<>>, st |-> "text", escaped |-> FALSE, segs |-> 0, lost |-> FALSE,
             leaked |-> FALSE]
AnsiStep(ch) ==
  LET c == ch.c
      emit == s.st = "text" /\ c # "esc"
      next == CASE s.st = "text" -> IF c = "esc" THEN "esc" ELSE "text"
                [] s.st = "esc"  -> (CASE c = "[" -> "csi"
                                       [] c = "]" -> "osc"
                                       [] c = "+" /\ ~B("ansi_short_escape") -> "intermediate"
                                       [] OTHER -> "text")
                [] s.st = "intermediate" -> IF c = "+" THEN "intermediate" ELSE "text"
                [] s.st = "csi"  -> IF c = "m" THEN "text" ELSE "csi"
                [] s.st = "osc"  ->
                     IF c = "bel" \/ (s.escaped /\ c = "\\" /\ ~B("ansi_osc_ends_on_bel_only"))
                     THEN "text" ELSE "osc"
  IN [s EXCEPT !.q = Tail(@), !.st = next, !.escaped = (s.st = "osc" /\ c = "esc"),
               !.lost = @ \/ (ch.p /\ ~emit), !.leaked = @ \/ (~ch.p /\ emit)]
AnsiNext ==
  \/ s.q = <<>> /\ s.segs < 3 /\ \E g \in Segments : s' = [s EXCEPT !.q = g, !.segs = @ + 1]
  \/ s.q # <<>> /\ s' = AnsiStep(Head(s.q))
AnsiDone == s.q = <<>> /\ s.segs = 3
AnsiDropsOnlyControl == sc = "ansi" => ~s.lost /\ ~s.leaked

----------------------------------------------------------------------------
(* block: log_reopen.rs block_path. relay의 watcher가 rename과 mkdir 사이에 파일을
   다시 만들 수 있다. 파일은 번호이고 held는 relay가 연 파일이다. *)
BlkInit == [path |-> 0, held |-> 0, files |-> 0, arch |-> 99, first |-> 99, pc |-> "rename"]
\* path: 파일 번호, 100 = 없음, 101 = 디렉터리
BlkNext ==
  \/ s.pc = "rename" /\ s' = [s EXCEPT !.arch = s.path, !.path = 100, !.pc = "mkdir",
                                       !.first = IF s.first = 99 THEN s.path ELSE @]
  \/ /\ s.path = 100 /\ s.files < 2
     /\ s' = [s EXCEPT !.files = @ + 1, !.path = s.files + 1, !.held = s.files + 1]
  \/ /\ s.pc = "mkdir"
     /\ IF s.path = 100
        THEN s' = [s EXCEPT !.path = 101, !.pc = "done",
                            !.arch = IF B("block_returns_first_archive") THEN s.first ELSE @]
        ELSE s' = [s EXCEPT !.pc = "rename"]
BlkDone == s.pc = "done"
ArchivedLogIsTheHeldFile == sc = "block" => (s.pc = "done" => s.arch = s.held)

----------------------------------------------------------------------------
(* popup: web/help/theme/help.js setupShortcuts의 MutationObserver. orig는 열기 직전의
   focus, ret은 returnFocus. *)
PopInit == [open |-> FALSE, focus |-> "a", ret |-> "none", orig |-> "a", closed |-> FALSE,
            n |-> 0]
PopNext ==
  /\ s.n < 6
  /\ \/ /\ ~s.open
        /\ \E f \in {"a", "b"} : s' = [s EXCEPT !.focus = f, !.closed = FALSE, !.n = @ + 1]
     \/ /\ ~s.open
        /\ s' = [s EXCEPT !.open = TRUE, !.orig = s.focus, !.ret = s.focus,
                          !.focus = "popup", !.closed = FALSE, !.n = @ + 1]
     \/ /\ s.open  \* style 속성이 다시 바뀜
        /\ s' = [s EXCEPT !.ret = IF B("popup_recaptures_focus") THEN s.focus ELSE @,
                          !.n = @ + 1]
     \/ /\ s.open
        /\ s' = [s EXCEPT !.open = FALSE, !.focus = s.ret, !.ret = "none", !.closed = TRUE,
                          !.n = @ + 1]
PopDone == s.n = 6
PopupReturnsFocus == sc = "popup" => (s.closed => s.focus = s.orig)

----------------------------------------------------------------------------
(* search: help.js setupSearch의 openSearch, closeSearch, load, render. JavaScript
   콜백 하나가 한 단계다(then과 finally는 같은 microtask 비우기 안에서 끝난다).
   loading은 진행 중 요청 번호(0 = null), flight는 아직 끝나지 않은 요청. *)
SeInit == [hidden |-> TRUE, loading |-> 0, flight |-> {}, gen |-> 0, have |-> FALSE,
           failed |-> FALSE, query |-> FALSE, shown |-> "none", stale |-> FALSE, n |-> 0]
Rendered(r) ==
  [r EXCEPT !.shown = IF r.failed THEN "error"
                      ELSE IF ~r.query THEN "none"
                      ELSE IF ~r.have /\ ~B("help_renders_without_sections") THEN "loading"
                      ELSE "results"]
Opened ==
  LET reopened == s.hidden
      cond == IF B("help_reload_while_loading") THEN s.failed \/ ~s.have
              ELSE IF B("help_no_retry_after_failure")
                   THEN ~s.failed /\ ~s.have /\ s.loading = 0
                   ELSE s.failed \/ (~s.have /\ s.loading = 0)
      r == [s EXCEPT !.hidden = FALSE, !.n = @ + 1]
      l == IF reopened /\ cond
           THEN [r EXCEPT !.failed = FALSE, !.have = FALSE, !.gen = @ + 1,
                          !.loading = s.gen + 1, !.flight = @ \cup {s.gen + 1}]
           ELSE r
  IN [Rendered(l) EXCEPT !.stale = reopened /\ l.failed]
SeNext ==
  \/ /\ s.n < 5
     /\ \/ s.gen < 3 /\ s' = Opened
        \/ ~s.hidden /\ s' = [s EXCEPT !.hidden = TRUE, !.stale = FALSE, !.n = @ + 1]
        \/ /\ ~s.hidden
           /\ s' = Rendered([s EXCEPT !.query = ~@, !.stale = FALSE, !.n = @ + 1])
  \/ \E g \in s.flight :
       LET r == [s EXCEPT !.flight = @ \ {g}, !.stale = FALSE]
       IN \/ s' = IF s.loading = g
                  THEN Rendered([r EXCEPT !.have = TRUE, !.loading = 0])
                  ELSE r
          \/ s' = IF s.loading = g
                  THEN Rendered([r EXCEPT !.failed = TRUE, !.loading = 0])
                  ELSE r
SeDone == s.n = 5 /\ s.flight = {}
SearchLoadsOneAtATime == sc = "search" => Cardinality(s.flight) <= 1
SearchResultsNeedSections == sc = "search" => (s.shown = "results" => s.have)
SearchReopenRetries == sc = "search" => ~s.stale

----------------------------------------------------------------------------
(* lang: web/help/site/assets/lang.js와 help.js setupLanguageLink. saved는
   localStorage, chosen은 저장에 성공한 마지막 선택. junk는 다른 코드가 남긴 값. *)
LangInit(saved, pref, blocked) ==
  [saved |-> saved, pref |-> pref, blocked |-> blocked, chosen |-> "none",
   dest |-> "none", n |-> 0]
LangNext ==
  /\ s.dest = "none"
  /\ \/ /\ s.n < 2
        /\ \E l \in Books :
             s' = IF s.blocked THEN [s EXCEPT !.n = @ + 1]
                  ELSE [s EXCEPT !.saved = l, !.chosen = l, !.n = @ + 1]
     \/ LET read == IF s.blocked THEN "none" ELSE s.saved
            auto == IF s.pref \in Books THEN s.pref ELSE "en"
            valid == read \in Books \/ (B("lang_unvalidated_saved") /\ read # "none")
        IN s' = [s EXCEPT !.dest = IF valid /\ ~B("lang_prefers_browser") THEN read ELSE auto]
LangDone == s.dest # "none"
RootHonoursSavedChoice ==
  sc = "lang" => (s.dest # "none" /\ s.chosen # "none" => s.dest = s.chosen)
RootGoesToExistingBook == sc = "lang" => s.dest \in Books \cup {"none"}

----------------------------------------------------------------------------
(* history: scripts/design_check.py History.object, close, main의 finally.
   batch: "none" = None, "live" = Popen, "off" = False. left는 pipe에 남은 개행. *)
HsInit == [batch |-> "none", alive |-> FALSE, left |-> FALSE, ioerr |-> FALSE,
           unavailable |-> FALSE, n |-> 0, over |-> FALSE]
HsClose(r) ==
  [r EXCEPT !.batch = "off", !.alive = IF r.batch = "live" THEN FALSE ELSE @]
HsRequest ==
  LET r == [s EXCEPT !.n = @ + 1]
  IN \/ /\ s.batch = "none"  \* Popen 실패
        /\ s' = [r EXCEPT !.batch = "off", !.ioerr = TRUE, !.unavailable = TRUE]
     \/ /\ s.batch = "off"
        /\ s' = [r EXCEPT !.unavailable = TRUE]
     \/ /\ s.batch \in {"none", "live"}
        /\ LET live == [r EXCEPT !.batch = "live", !.alive = TRUE]
           IN IF s.left
              THEN \* 남은 개행을 header로 읽어 unpack이 실패한다
                   s' = [HsClose(live) EXCEPT !.unavailable = TRUE]
              ELSE \/ \* blob: header, content, 개행
                      s' = [live EXCEPT !.left = B("history_skips_trailer")]
                   \/ s' = live  \* missing, ambiguous: header만
                   \/ s' = [HsClose(live) EXCEPT !.ioerr = TRUE, !.unavailable = TRUE]
HsNext ==
  /\ ~s.over
  /\ \/ s.n < 3 /\ HsRequest
     \/ \* 정상 반환 또는 예외: finally의 close()
        s' = [(IF B("history_not_closed") THEN s ELSE HsClose(s)) EXCEPT !.over = TRUE]
HsDone == s.over
\* ioerr가 없으면 batch가 꺼질 이유가 없으므로 unavailable 답도 없어야 한다.
HealthyGitNeverUnavailable == sc = "history" => (s.unavailable => s.ioerr)
GitBatchReaped == sc = "history" => (s.over => ~s.alive)

----------------------------------------------------------------------------
(* publish: scripts/design_catalog.py main --compare와 emit, --check. *)
PubInit(m) == [mode |-> m, pc |-> "unlink", entry |-> "old", written |-> {}]
Sides == {"after", "before"}
PubFail == s' = [s EXCEPT !.pc = "end"]
PubNext ==
  \/ /\ s.mode = "compare"
     /\ \/ /\ s.pc = "unlink"
           /\ s' = [s EXCEPT !.entry = IF B("publish_keeps_old_entry") THEN @ ELSE "absent",
                             !.pc = "build"]
        \/ s.pc = "build" /\ (PubFail \/ s' = [s EXCEPT !.pc = "after"])
        \/ /\ s.pc = "after"
           /\ \/ PubFail
              \/ s' = [s EXCEPT !.written = @ \cup {"after"}, !.pc = "before",
                                !.entry = IF B("publish_entry_first") THEN "new" ELSE @]
        \/ /\ s.pc = "before"
           /\ PubFail \/ s' = [s EXCEPT !.written = @ \cup {"before"}, !.pc = "entry"]
        \/ /\ s.pc = "entry"
           /\ PubFail \/ s' = [s EXCEPT !.entry = "new", !.pc = "end"]
  \/ /\ s.mode = "check" /\ s.pc = "unlink"
     /\ \/ s' = [s EXCEPT !.pc = "end"]  \* 모두 같음
        \/ \* 누락 또는 불일치: emit은 쓰지 않고 ValueError
           s' = [s EXCEPT !.pc = "end",
                          !.written = IF B("publish_check_writes") THEN {"after"} ELSE @]
PubDone == s.pc = "end"
CompareEntryImpliesBothSides ==
  sc = "publish" /\ s.mode = "compare" =>
    /\ s.entry = "new" => s.written = Sides
    /\ s.entry = "old" => s.written = {}
CheckModeWritesNothing == sc = "publish" /\ s.mode = "check" => s.written = {}

----------------------------------------------------------------------------
(* scenes: scripts/design_check.py Scenes.handle_starttag, handle_endtag의 tag별 _open.
   real은 실제 요소 중첩(TRUE = 장면), open은 parser가 가진 항목. 태그는 div 하나. *)
ScnInit == [real |-> <<>>, open |-> <<>>, wrong |-> FALSE, n |-> 0]
ScnNext ==
  /\ s.n < 6
  /\ \/ /\ Len(s.real) < 3
        /\ \E scene \in BOOLEAN :
             s' = [s EXCEPT
                     !.real = Append(@, scene),
                     !.open = IF scene THEN Append(@, TRUE)
                              ELSE IF @ # <<>> /\ ~B("scenes_no_placeholder")
                                   THEN Append(@, FALSE) ELSE @,
                     !.n = @ + 1]
     \/ /\ s.real # <<>>
        /\ LET n == Len(s.real)
               isScene == s.real[n]
               k == Len(s.open)
               ends == k > 0 /\ s.open[k]
           IN s' = [s EXCEPT !.real = SubSeq(@, 1, n - 1),
                             !.open = IF k > 0 THEN SubSeq(@, 1, k - 1) ELSE @,
                             !.wrong = @ \/ (ends /\ ~isScene),
                             !.n = @ + 1]
ScnDone == s.n = 6
SceneEndsAtItsOwnTag == sc = "scenes" => ~s.wrong

----------------------------------------------------------------------------
(* pane: scripts/catalog_compare.html renderPane, loadPane의 iframe load 처리.
   frame은 지금 pane.frame의 번호, src는 그 frame의 href(=선택 번호),
   events는 아직 처리하지 않은 load 이벤트 <<frame, href>>. *)
PnInit == [sel |-> 1, frame |-> 1, src |-> 1, loaded |-> {}, events |-> {<<1, 1>>},
           navigated |-> FALSE, n |-> 0]
Load(r, href) ==
  [r EXCEPT !.frame = @ + 1, !.src = href, !.navigated = FALSE,
            !.events = @ \cup {<<r.frame + 1, href>>}]
PnNext ==
  \/ /\ s.n < 3
     /\ \/ s' = Load([s EXCEPT !.sel = 3 - @, !.n = @ + 1], 3 - s.sel)
        \/ /\ s.frame \in s.loaded /\ ~s.navigated  \* 미리보기 안의 전체 페이지 이동
           /\ s' = [s EXCEPT !.navigated = TRUE, !.n = @ + 1,
                             !.events = @ \cup {<<s.frame, s.src>>}]
  \/ \E e \in s.events :
       LET r == [s EXCEPT !.events = @ \ {e}]
           current == e[1] = s.frame \/ B("pane_accepts_stale_load")
       IN s' = IF ~current THEN r
               ELSE IF e[1] \in s.loaded /\ ~B("pane_no_reload") THEN Load(r, e[2])
               ELSE [r EXCEPT !.loaded = @ \cup {e[1]}]
  \/ \* 교체된 frame이 이미 load를 한 번 마친 뒤 늦은 load를 보낼 수 있다
     /\ s.n < 3
     /\ \E f \in s.loaded : f < s.frame /\ <<f, 3 - s.sel>> \notin s.events
                            /\ s' = [s EXCEPT !.events = @ \cup {<<f, 3 - s.sel>>},
                                              !.n = @ + 1]
PnDone == s.n = 3 /\ s.events = {}
PaneShowsSelection == sc = "pane" => s.src = s.sel
PaneNavigationIsUndone ==
  sc = "pane" => (s.navigated => <<s.frame, s.src>> \in s.events)

----------------------------------------------------------------------------
Init ==
  \/ sc = "gate" /\ s = GateInit
  \/ sc = "testout" /\ s = OutInit
  \/ sc = "marker" /\ s = MarkInit
  \/ sc = "spec" /\ s = SpecInit
  \/ sc = "screen" /\ s = ScrInit
  \/ sc = "keys" /\ s = KeyInit
  \/ sc = "package" /\ \E d \in BOOLEAN : s = PkgInit(d)
  \/ sc = "cdp" /\ \E m \in {"eval", "other"} : s = CdpInit(m)
  \/ sc = "nav" /\ s = NavInit
  \/ sc = "browser" /\ s = BrInit
  \/ sc = "serve" /\ s = SrvInit
  \/ sc = "proxy" /\ \E k \in {"error", "hold"} : s = PxInit(k)
  \/ sc = "framing" /\ \E m \in {"length", "chunked", "close", "request",
                                   "chunked+length", "other-coding+length"} : s = FrInit(m)
  \/ sc = "ansi" /\ s = AnsiInit
  \/ sc = "block" /\ s = BlkInit
  \/ sc = "popup" /\ s = PopInit
  \/ sc = "search" /\ s = SeInit
  \/ sc = "lang" /\ \E v \in {"none", "ko", "en", "junk"}, p \in {"ko", "en", "fr"},
                       b \in BOOLEAN : s = LangInit(v, p, b)
  \/ sc = "history" /\ s = HsInit
  \/ sc = "publish" /\ \E m \in {"compare", "check"} : s = PubInit(m)
  \/ sc = "scenes" /\ s = ScnInit
  \/ sc = "pane" /\ s = PnInit

Step ==
  \/ sc = "gate" /\ GateNext
  \/ sc = "testout" /\ OutNext
  \/ sc = "marker" /\ MarkNext
  \/ sc = "spec" /\ SpecNext
  \/ sc = "screen" /\ ScrNext
  \/ sc = "keys" /\ KeyNext
  \/ sc = "package" /\ PkgNext
  \/ sc = "cdp" /\ CdpNext
  \/ sc = "nav" /\ NavNext
  \/ sc = "browser" /\ BrNext
  \/ sc = "serve" /\ SrvNext
  \/ sc = "proxy" /\ PxNext
  \/ sc = "framing" /\ FrNext
  \/ sc = "ansi" /\ AnsiNext
  \/ sc = "block" /\ BlkNext
  \/ sc = "popup" /\ PopNext
  \/ sc = "search" /\ SeNext
  \/ sc = "lang" /\ LangNext
  \/ sc = "history" /\ HsNext
  \/ sc = "publish" /\ PubNext
  \/ sc = "scenes" /\ ScnNext
  \/ sc = "pane" /\ PnNext

Done ==
  \/ sc = "gate" /\ GateDone
  \/ sc = "testout" /\ OutDone
  \/ sc = "marker" /\ MarkDone
  \/ sc = "spec" /\ SpecDone
  \/ sc = "screen" /\ ScrDone
  \/ sc = "keys" /\ KeyDone
  \/ sc = "package" /\ PkgDone
  \/ sc = "cdp" /\ CdpDone
  \/ sc = "nav" /\ NavDone
  \/ sc = "browser" /\ BrDone
  \/ sc = "serve" /\ SrvDone
  \/ sc = "proxy" /\ PxDone
  \/ sc = "framing" /\ FrDone
  \/ sc = "ansi" /\ AnsiDone
  \/ sc = "block" /\ BlkDone
  \/ sc = "popup" /\ PopDone
  \/ sc = "search" /\ SeDone
  \/ sc = "lang" /\ LangDone
  \/ sc = "history" /\ HsDone
  \/ sc = "publish" /\ PubDone
  \/ sc = "scenes" /\ ScnDone
  \/ sc = "pane" /\ PnDone

Next ==
  \/ Step /\ sc' = sc
  \/ Done /\ UNCHANGED vars
=============================================================================
