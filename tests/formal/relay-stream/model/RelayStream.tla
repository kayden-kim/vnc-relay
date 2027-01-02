---------------------------- MODULE RelayStream ----------------------------
(* One relayed connection, in four disjoint scenarios chosen by Init:
     buffer : one BufferedDirection; offsets before and after partial writes
     hs : the initial repeater exchange (relay/handshake.rs, RelayService::prepare)
     tg : the Mode I target connection (relay/target.rs)
     ss : activation, the session engine composed with the domain Session,
          and finalization (relay/session.rs, domain/session.rs, run_pair)
   Time is abstract: "due" booleans stand for the H/sx, C, E, G deadlines.
   TicketInit separately checks post-101 binding, waiting/claim and active
   expiry with ordered clock samples, without multiplying the I/O states. *)
EXTENDS Naturals

CONSTANT Break

\* fault: feed_overfill ParserNeverOverfills
\* fault: finish_incomplete ParsedOnlyComplete
\* fault: drop_trailing TrailingPreserved
\* fault: greet_server GreetingViewerOnly
\* fault: close_inside_greeting NoCloseMidGreeting
\* fault: no_result_recheck PreparedInTime
\* fault: event_before_release ReleaseBeforeAbortEvent
\* fault: abort_without_event OneInitialOutcome
\* fault: skip_deny DeniedNeverConnects
\* fault: skip_ip_policy OnlyAllowedAddressesTried
\* fault: permit_per_candidate OneTargetPermit
\* fault: dial_without_slot PermitBeforeConnect
\* fault: connecting_leak ConnectingBalanced
\* fault: no_post_connect_check HandoffInTime
\* fault: failure_keeps_viewer FailureReleasesEverything
\* fault: activate_in_grace ActivateOnlyRunning
\* fault: count_on_read CountedIsDelivered
\* fault: read_over_buffer PeerEofDelivered
\* fault: refill_partial PreservedSlice
\* fault: skip_partial_tail PreservedSlice
\* fault: ignore_eof_deadline EndAtCleanupDeadline
\* fault: payload_while_closing NoPayloadAfterCause
\* fault: close_once_ignores_sent SingleWsClose
\* fault: expire_relabels_error FirstCauseStands
\* fault: expiry_after_eof EofNotRelabelled
\* fault: expiry_before_command AcceptedCommandKeepsCause
\* fault: force_without_label FinishedHasCause
\* fault: owner_loss_silent ClosedExactlyOnce
\* fault: record_before_drop StreamsDroppedBeforeRecord

\* fault: mismatch_before_policy InitialChecksFirst Ticket
\* fault: normalize_rid ExactTicketRoute Ticket
\* fault: remove_on_mismatch RejectionKeepsWaiter Ticket
\* fault: sx_wins_tie WaitDeadlineOrder Ticket
\* fault: arrival_w_only WaitDeadlineOrder Arrival
\* fault: skip_claim_sx ClaimDeadlineOrder Ticket
\* fault: wrong_waiter ClaimDeadlineOrder Ticket
\* fault: later_endpoint EarliestEndpoint Ticket
\* fault: drop_lone_endpoint EarliestEndpoint Ticket
\* fault: late_expiry ExpireWhenDue Ticket
\* fault: wrong_expiry_close ExpiredPairClosed Ticket

VARIABLES scen, hs, tg, ss, tk
vars == <<scen, hs, tg, ss, tk>>

Off == "off"

(***************************************************************************)
(* Initial exchange                                                        *)
(***************************************************************************)
HsInit ==
    [pc : {"greet"}, role : {"viewer", "server"}, greet : {0},
     filled : {0}, recv : {0}, trail : {0},   \* HandshakeParser; 2 units = 250 bytes
     due : {FALSE}, stop : {FALSE}, out : {"none"}, late : {FALSE},
     midClose : {FALSE}, held : {TRUE}, events : {0}]

HsAbort(r) == [r EXCEPT !.out = "aborted", !.pc = "closing"]

HsNext(r, n) ==
    \* The H (or earlier sx) deadline and the first Grace arrive at any await.
    \/ /\ r.pc \in {"greet", "read", "parsed"} /\ ~r.due
       /\ n = [r EXCEPT !.due = TRUE]
    \/ /\ r.pc \in {"greet", "read", "parsed"} /\ ~r.stop
       /\ n = [r EXCEPT !.stop = TRUE]
    \* exchange(): stop, then deadline, are polled before the read future.
    \/ /\ r.pc \in {"greet", "read"} /\ (r.due \/ r.stop)
       /\ n = HsAbort(r)
    \* read_request(): greeting for the viewer entry point only.
    \/ /\ r.pc = "greet" /\ ~r.due /\ ~r.stop
       /\ IF r.role = "viewer" \/ Break = "greet_server"
          THEN \/ r.greet = 0 /\ n = [r EXCEPT !.greet = 1]
               \/ n = [r EXCEPT !.greet = 2, !.pc = "read"]
          ELSE n = [r EXCEPT !.pc = "read"]
    \* Peer EOF or I/O error while writing the greeting or reading.
    \/ /\ r.pc \in {"greet", "read"} /\ ~r.due /\ ~r.stop
       /\ n = HsAbort(r)
    \* One read of 1..3 units; feed() consumes only what the 250-byte buffer
    \* still needs and the rest of that read is kept as trailing bytes.
    \/ /\ r.pc = "read" /\ ~r.due /\ ~r.stop
       /\ \E k \in 1..3 :
            LET c == IF Break = "feed_overfill" \/ k < 2 - r.filled
                     THEN k ELSE 2 - r.filled
                full == r.filled + c >= 2 \/ Break = "finish_incomplete"
            IN n = [r EXCEPT !.filled = @ + c, !.recv = @ + k,
                             !.trail = IF Break = "drop_trailing" THEN 0 ELSE k - c,
                             !.pc = IF full THEN "parsed" ELSE "read"]
    \* Once ready, exchange() reads the published phase directly: a pending
    \* wake-up does not imply Running. The parser verdict comes last.
    \/ /\ r.pc = "parsed"
       /\ IF (r.due \/ r.stop) /\ Break # "no_result_recheck"
          THEN n = HsAbort(r)
          ELSE \/ n = [r EXCEPT !.out = "prepared", !.pc = "done",
                                !.late = r.due \/ r.stop]
               \/ n = [r EXCEPT !.out = "rejected", !.pc = "closing"]
    \* prepare(): finish a started greeting frame, then Close (bounded by E/G;
    \* the bound may also give up without any Close).
    \/ /\ r.pc = "closing"
       /\ \/ r.greet = 1 /\ Break # "close_inside_greeting"
             /\ n = [r EXCEPT !.greet = 2]
          \/ (r.greet # 1 \/ Break = "close_inside_greeting")
             /\ n = [r EXCEPT !.midClose = (r.greet = 1), !.pc = "release"]
          \/ n = [r EXCEPT !.pc = "release"]
    \* drop(resources) precedes the one rejected/aborted event.
    \/ /\ r.pc = "release"
       /\ n = [r EXCEPT !.held = (Break = "event_before_release"),
                        !.events = IF Break = "abort_without_event" /\ r.out = "aborted"
                                   THEN 0 ELSE 1,
                        !.pc = "done"]

(***************************************************************************)
(* Mode I target connection                                                *)
(***************************************************************************)
TgInit ==
    [pc : {"gate"}, denied : BOOLEAN, byName : BOOLEAN, nameOk : BOOLEAN,
     allowed : SUBSET {1, 2}, idx : {1}, free : BOOLEAN, permit : {FALSE},
     acquired : {0}, connecting : {0}, tried : {{}}, due : {FALSE},
     stop : {FALSE}, out : {"none"}, late : {FALSE}, viewer : {TRUE}]

TgCands(r) == IF r.byName THEN 2 ELSE 1
TgFail(r) == [r EXCEPT !.out = "failed", !.pc = "failing"]

TgNext(r, n) ==
    \/ /\ r.pc \in {"admit", "resolve", "cand", "reserved", "connect"} /\ ~r.due
       /\ n = [r EXCEPT !.due = TRUE]
    \/ /\ r.pc \in {"gate", "admit", "resolve", "cand", "reserved", "connect"} /\ ~r.stop
       /\ n = [r EXCEPT !.stop = TRUE]
    \* Deny list is re-checked before any target work (OPS-R55).
    \/ /\ r.pc = "gate"
       /\ IF r.denied /\ Break # "skip_deny"
          THEN n = TgFail(r)
          ELSE n = [r EXCEPT !.pc = "admit"]
    \* connecting += 1 only while Running, under the registry lock.
    \/ /\ r.pc = "admit"
       /\ IF r.stop THEN n = TgFail(r)
          ELSE n = [r EXCEPT !.connecting = 1,
                             !.pc = IF r.byName THEN "resolve" ELSE "cand"]
    \* A monitored (WebSocket) viewer ends during resolve or connect.
    \/ /\ r.pc \in {"resolve", "connect"}
       /\ n = TgFail(r)
    \/ /\ r.pc = "resolve"
       /\ IF ~r.nameOk THEN n = TgFail(r)
          ELSE IF r.stop \/ r.due THEN n = TgFail(r)
          ELSE \/ n = [r EXCEPT !.pc = "cand"]
               \/ n = TgFail(r)          \* resolve_failed
    \* One candidate: policy, check(), the second L place once, then connect.
    \/ /\ r.pc = "cand"
       /\ IF r.idx > TgCands(r) THEN n = TgFail(r)
          ELSE IF r.idx \notin r.allowed /\ Break # "skip_ip_policy"
          THEN n = [r EXCEPT !.idx = @ + 1]
          ELSE IF r.stop \/ r.due THEN n = TgFail(r)
          ELSE IF ~r.permit /\ ~r.free
          THEN n = IF Break = "dial_without_slot" THEN [r EXCEPT !.pc = "reserved"] ELSE TgFail(r)
          ELSE n = [r EXCEPT
                 !.acquired = IF ~r.permit \/ Break = "permit_per_candidate"
                              THEN @ + 1 ELSE @,
                 !.permit = TRUE, !.pc = "reserved"]
    \* bounded checks shutdown and C again before polling the connector.
    \/ /\ r.pc = "reserved"
       /\ IF r.stop \/ r.due THEN n = TgFail(r)
          ELSE n = [r EXCEPT !.tried = @ \cup {r.idx}, !.pc = "connect"]
    \* bounded(connect): stop and C are checked before and after it resolves.
    \/ /\ r.pc = "connect"
       /\ \/ /\ (r.stop \/ r.due) /\ n = TgFail(r)
          \/ /\ (~r.stop /\ ~r.due) \/ Break = "no_post_connect_check"
             /\ n = [r EXCEPT !.out = "handoff", !.pc = "done",
                              !.connecting = IF Break = "connecting_leak" THEN 1 ELSE 0,
                              !.late = r.stop \/ r.due]
          \/ /\ ~r.stop /\ ~r.due              \* refused / error: next address
             /\ n = [r EXCEPT !.idx = @ + 1, !.pc = "cand"]
          \/ /\ ~r.stop /\ ~r.due              \* keepalive_failed ends the loop
             /\ n = TgFail(r)
    \* reject_connection: close and drop the viewer (and the local permit),
    \* then record one failure event.
    \/ /\ r.pc = "failing"
       /\ n = [r EXCEPT !.permit = FALSE,
                        !.viewer = (Break = "failure_keeps_viewer"),
                        !.connecting = IF Break = "connecting_leak" THEN @ ELSE 0,
                        !.pc = "done"]

(***************************************************************************)
(* Activation, session engine + domain Session, finalization.              *)
(* Index "v" = Viewer input, "o" = Server/target input.                    *)
(***************************************************************************)
Dirs == {"v", "o"}
Other(i) == IF i = "v" THEN "o" ELSE "v"
Dir == [pend : {1}, buf : {0}, got : {0}, cnt : {0}, eof : {FALSE}, done : {FALSE}]
InitDir == CHOOSE d \in Dir : TRUE

SsInit ==
    [pc : {"activate"}, ws : BOOLEAN, life : {"run"},
     gdue : {FALSE}, sx : {FALSE}, ed : {FALSE}, cmd : {"none"},
     cause : {"none"}, first : {"none"}, feof : {"none"},
     d : {[i \in Dirs |-> InitDir]}, term : {[i \in Dirs |-> FALSE]},
     sent : {FALSE}, closes : {0}, late : {FALSE}, eofFirst : {FALSE},
     forced : {FALSE}, lost : {FALSE}, closed : {0}, open : {TRUE},
     bad : {FALSE}]

Active(r) == r.cause = "none" /\ r.feof = "none"
BothDone(r) == r.d["v"].done /\ r.d["o"].done
Closing(r) == r.cause # "none" \/ BothDone(r)

\* Domain select_cause; `first` is the history of the first selected cause.
Select(r, c) ==
    IF r.cause # "none" THEN r
    ELSE [r EXCEPT !.cause = c, !.first = c]

\* close_once / a terminal close: a WS Close is emitted only if not yet sent.
CloseWs(r) ==
    IF r.ws /\ (~r.sent \/ Break = "close_once_ignores_sent")
    THEN [r EXCEPT !.closes = @ + 1, !.sent = TRUE] ELSE r

ApplyCmd(r) ==
    IF r.cmd # "none" /\ Active(r) THEN Select(r, r.cmd) ELSE r

ApplySx(r) ==
    IF r.life # "force" /\ ~(r.life = "grace" /\ r.gdue) /\ r.sx
       /\ (Active(r) \/ (Break = "expiry_after_eof" /\ r.cause = "none"))
    THEN Select(r, "session_expired") ELSE r

\* expire_close: only no-cause (provisional EOF) or administrator cleanup.
ApplyE(r) ==
    IF r.ed
       /\ ~Active(r)
       /\ ~(Break = "ignore_eof_deadline" /\ r.feof # "none")
       /\ (r.cause \in {"none", "admin"} \/ Break = "expire_relabels_error")
    THEN [r EXCEPT !.cause = "close_timeout",
                   !.first = IF @ = "none" THEN "close_timeout" ELSE @]
    ELSE r

ForceShutdown(r) ==
    IF r.cause # "none" \/ Break = "force_without_label" THEN r
    ELSE IF r.feof # "none" THEN Select(r, "peer_eof")
    ELSE Select(r, "server_shutdown")

\* One synchronous loop top of run_session_controlled.
Top(r) ==
    LET a == IF Break = "expiry_before_command"
             THEN ApplyCmd(ApplySx(r)) ELSE ApplySx(ApplyCmd(r))
        b == ApplyE(a)
    IN IF b.life = "force" \/ (b.life = "grace" /\ b.gdue)
       THEN [CloseWs(ForceShutdown(b)) EXCEPT !.forced = TRUE, !.pc = "returned"]
       ELSE IF Closing(b) /\ b.ed
       THEN [CloseWs(b) EXCEPT !.pc = "returned"]
       ELSE IF Closing(b) /\ b.term["v"] /\ b.term["o"]
       THEN [b EXCEPT !.pc = "returned"]
       ELSE [b EXCEPT !.pc = "poll"]

SelectErr(r, c) == [Select(r, c) EXCEPT !.pc = "top"]

ObserveEof(r, i) ==
    [r EXCEPT !.d[i].eof = TRUE, !.feof = IF @ = "none" THEN i ELSE @,
              !.eofFirst = @ \/ r.cause = "none", !.pc = "top"]

Write(r, i) ==
    [r EXCEPT !.d[i].buf = 0, !.d[i].got = 1,
              !.d[i].cnt = IF Break = "count_on_read" THEN @ ELSE 1,
              !.late = @ \/ r.cause # "none", !.pc = "top"]

WsClosingFirst(r, i) ==     \* output_closed_first: the WS viewer closed first
    r.ws /\ i = "o" /\ r.d["v"].eof /\ r.feof = "v"

\* BufferedDirection::poll_step_ws_closing for the direction into the WS peer.
PollWsClosing(r, i, n) ==
    LET e == [r EXCEPT !.d[i].buf = 0] IN
    /\ ~r.d[i].done
    /\ IF ~e.sent
       THEN IF e.d["v"].done
            THEN n = [CloseWs(e) EXCEPT !.term["v"] = TRUE, !.pc = "top"]
            ELSE r.d[i].buf = 1 /\ n = e
       ELSE IF ~e.d[i].eof
       THEN \/ e.d[i].pend = 1 /\ n = [e EXCEPT !.d[i].pend = 0, !.d[i].got = 1,
                                                !.d[i].cnt = 1, !.pc = "top"]
            \/ n = ObserveEof(e, i)
            \/ n = SelectErr(e, "connection_error")
       ELSE n = [e EXCEPT !.d[i].done = TRUE, !.term["v"] = TRUE, !.pc = "top"]

\* BufferedDirection::poll_step: write buffered, else shut down, else read.
PollStep(r, i, n) ==
    /\ ~r.d[i].done
    /\ \/ /\ r.d[i].buf = 1
          /\ \/ n = Write(r, i)
             \/ n = SelectErr(r, "connection_error")
             \/ n = SelectErr(r, "dead_connection")
       \/ /\ r.d[i].buf = 0 /\ r.d[i].eof
          /\ \/ n = [(IF r.ws /\ i = "o" THEN CloseWs(r) ELSE r) EXCEPT
                       !.d[i].done = TRUE,
                       !.term["v"] = @ \/ (r.ws /\ i = "o"), !.pc = "top"]
             \/ n = SelectErr(r, "connection_error")
       \/ /\ ~r.d[i].eof /\ (r.d[i].buf = 0 \/ Break = "read_over_buffer")
          /\ \/ /\ r.d[i].pend = 1
                /\ n = [r EXCEPT !.d[i].pend = 0, !.d[i].buf = 1,
                          !.d[i].cnt = IF Break = "count_on_read" THEN 1 ELSE @,
                          !.pc = "top"]
             \/ n = [ObserveEof(r, i) EXCEPT !.d[i].buf = 0]
             \/ n = SelectErr(r, "connection_error")
             \/ n = SelectErr(r, "dead_connection")

Poll(r, n) ==
    IF Closing(r) /\ Break # "payload_while_closing"
    THEN \E i \in Dirs :
           /\ ~r.term[i]
           /\ n = [(IF i = "v" THEN CloseWs(r) ELSE r) EXCEPT
                     !.term[i] = TRUE, !.pc = "top"]
    ELSE \/ \E i \in Dirs :
              IF WsClosingFirst(r, i) THEN PollWsClosing(r, i, n)
              ELSE PollStep(r, i, n)
         \/ \E i \in Dirs :
              /\ Closing(r) /\ ~r.term[i]
              /\ n = [(IF i = "v" THEN CloseWs(r) ELSE r) EXCEPT
                        !.term[i] = TRUE, !.pc = "top"]

\* An environment event wakes the engine; it is polled before any payload.
Wake(r, x) == IF r.pc = "poll" THEN [x EXCEPT !.pc = "top"] ELSE x
Suspended(r) == r.pc \in {"activate", "start", "poll"}

\* drop streams, drop permits, Session::finish, then SessionClosed.
Finalize(r) ==
    LET c == IF r.cause = "none" /\ BothDone(r) THEN Select(r, "peer_eof") ELSE r
    IN [c EXCEPT !.pc = "done", !.closed = @ + 1,
                 !.open = (Break = "record_before_drop")]

\* ActiveGuard::drop: apply a pending command, then finish_after_owner_loss.
OwnerLoss(r) ==
    LET a == ApplyCmd(r)
        b == IF a.cause # "none" THEN a
             ELSE IF a.feof # "none" THEN Select(a, "peer_eof")
             ELSE Select(a, IF a.life # "run" THEN "server_shutdown"
                            ELSE "internal_error")
    IN [b EXCEPT !.pc = "done", !.lost = TRUE, !.open = FALSE,
                 !.closed = IF Break = "owner_loss_silent" THEN @ ELSE @ + 1]

SsNext(r, n) ==
    \* run_pair: the lifecycle gate and registration share the registry lock.
    \/ /\ r.pc = "activate"
       /\ IF r.life = "run" \/ Break = "activate_in_grace"
          THEN n = [r EXCEPT !.pc = "start", !.bad = (r.life # "run")]
          ELSE n = [r EXCEPT !.pc = "refused", !.open = FALSE]
    \/ /\ r.pc \in {"start", "top"} /\ n = Top(r)
    \/ /\ r.pc = "poll" /\ Poll(r, n)
    \* request_terminate / close_if_denied: only while not closing, not Force.
    \/ /\ r.pc \in {"start", "poll"} /\ r.cmd = "none" /\ Active(r)
       /\ r.life # "force" /\ ~(r.life = "grace" /\ r.gdue)
       /\ \E c \in {"admin", "ip"} : n = Wake(r, [r EXCEPT !.cmd = c])
    \/ /\ Suspended(r) /\ r.life = "run"
       /\ n = Wake(r, [r EXCEPT !.life = "grace"])
    \/ /\ Suspended(r) /\ r.life = "grace" /\ ~r.gdue
       /\ n = Wake(r, [r EXCEPT !.gdue = TRUE])
    \/ /\ Suspended(r) /\ r.life = "grace"      \* second shutdown request
       /\ n = Wake(r, [r EXCEPT !.life = "force"])
    \/ /\ Suspended(r) /\ r.pc # "activate" /\ ~r.sx
       /\ n = Wake(r, [r EXCEPT !.sx = TRUE])
    \/ /\ r.pc = "poll" /\ ~r.ed /\ (~Active(r) \/ BothDone(r))
       /\ n = Wake(r, [r EXCEPT !.ed = TRUE])
    \/ /\ r.pc \in {"start", "poll"} /\ n = OwnerLoss(r)
    \/ /\ r.pc = "returned" /\ n = Finalize(r)

(***************************************************************************)
(* poll_step for one direction. Byte identity is its offset in a stream of
   six distinct bytes. base is the offset of storage[0]; start..end is live.
   A blocked write leaves the interval unchanged. *)
BufferInit ==
    UNION { { [capacity |-> b, base |-> 0, start |-> 0, end |-> trailing,
               read |-> trailing, sent |-> 0] : trailing \in 0..b } : b \in 1..3 }

BufferNext(r, n) ==
    \/ /\ r.start = r.end \/ (Break = "refill_partial" /\ r.start > 0)
       /\ \E size \in 1..r.capacity :
            /\ r.read + size <= 6
            /\ n = [r EXCEPT !.base = r.read, !.start = 0, !.end = size,
                              !.read = @ + size]
    \/ /\ r.start < r.end
       /\ \/ n = r
          \/ \E size \in 1..(r.end - r.start) :
                n = [r EXCEPT !.sent = @ + size,
                              !.start = IF Break = "skip_partial_tail" THEN r.end ELSE @ + size]

PreservedSlice ==
    scen = "buffer" =>
        /\ ss.start <= ss.end /\ ss.end <= ss.capacity
        /\ ss.base + ss.start = ss.sent
        /\ ss.base + ss.end = ss.read

Init ==
    /\ tk = Off
    /\ \/ scen = "hs" /\ hs \in HsInit /\ tg = Off /\ ss = Off
       \/ scen = "tg" /\ tg \in TgInit /\ hs = Off /\ ss = Off
       \/ scen = "ss" /\ ss \in SsInit /\ hs = Off /\ tg = Off
       \/ scen = "buffer" /\ ss \in BufferInit /\ hs = Off /\ tg = Off

Terminal ==
    \/ scen = "hs" /\ hs.pc = "done"
    \/ scen = "tg" /\ tg.pc = "done"
    \/ scen = "ss" /\ ss.pc \in {"done", "refused"}
    \/ scen = "buffer" /\ ss.sent = 6

Next ==
    \/ scen = "hs" /\ HsNext(hs, hs') /\ UNCHANGED <<scen, tg, ss, tk>>
    \/ scen = "tg" /\ TgNext(tg, tg') /\ UNCHANGED <<scen, hs, ss, tk>>
    \/ scen = "ss" /\ SsNext(ss, ss') /\ UNCHANGED <<scen, hs, tg, tk>>
    \/ scen = "buffer" /\ BufferNext(ss, ss') /\ UNCHANGED <<scen, hs, tg, tk>>
    \/ Terminal /\ UNCHANGED vars

(***************************************************************************)
(* Invariants                                                              *)
(***************************************************************************)
H(p) == scen = "hs" => p
T(p) == scen = "tg" => p
S(p) == scen = "ss" => p

GreetingViewerOnly == H(hs.role = "server" => hs.greet = 0)
NoCloseMidGreeting == H(~hs.midClose)
ParserNeverOverfills == H(hs.filled <= 2)
ParsedOnlyComplete == H(hs.pc = "parsed" \/ hs.out \in {"prepared", "rejected"} => hs.filled >= 2)
TrailingPreserved == H(hs.out = "prepared" => hs.filled + hs.trail = hs.recv)
PreparedInTime == H(hs.out = "prepared" => ~hs.late)
ReleaseBeforeAbortEvent == H(hs.events > 0 => ~hs.held)
OneInitialOutcome ==
    H(hs.pc = "done" => hs.events = (IF hs.out = "prepared" THEN 0 ELSE 1))

DeniedNeverConnects == T(tg.denied => tg.tried = {})
OnlyAllowedAddressesTried == T(tg.tried \subseteq tg.allowed)
OneTargetPermit == T(tg.acquired <= 1)
PermitBeforeConnect ==
    T(/\ tg.pc = "connect" => tg.viewer /\ tg.permit /\ tg.acquired > 0
      /\ ~tg.free => tg.tried = {})
ConnectingBalanced == T(tg.pc = "done" => tg.connecting = 0)
HandoffInTime == T(tg.out = "handoff" => ~tg.late)
FailureReleasesEverything ==
    T(tg.pc = "done" /\ tg.out # "handoff" => ~tg.permit /\ ~tg.viewer)

ActivateOnlyRunning == S(~ss.bad)
CountedIsDelivered == S(\A i \in Dirs : ss.d[i].cnt = ss.d[i].got)
\* A normal peer_eof (not forced, not owner loss) drained both directions, and
\* lost no read byte unless the WS viewer itself closed first.
PeerEofDelivered ==
    S(ss.pc = "done" /\ ss.cause = "peer_eof" /\ ~ss.forced /\ ~ss.lost =>
        /\ BothDone(ss)
        /\ \A i \in Dirs : (ss.ws /\ i = "o" /\ ss.feof = "v")
                           \/ ss.d[i].pend + ss.d[i].got = 1)
\* At E the next synchronous loop top must return, not poll the other direction.
EndAtCleanupDeadline ==
    S(ss.feof # "none" /\ ss.ed /\ ss.pc # "top" =>
        ss.pc \in {"returned","done"} /\ ss.cause # "none")
NoPayloadAfterCause == S(~ss.late)
SingleWsClose == S(ss.closes <= 1)
FirstCauseStands ==
    S(ss.first # "none" =>
        ss.cause = ss.first
        \/ (ss.first = "admin" /\ ss.cause = "close_timeout"))
EofNotRelabelled ==
    S(ss.eofFirst => ss.cause \notin
        {"session_expired", "server_shutdown", "admin", "ip", "internal_error"})
AcceptedCommandKeepsCause ==
    S(ss.pc = "done" /\ ss.cmd # "none" =>
        ss.cause = ss.cmd \/ (ss.cmd = "admin" /\ ss.cause = "close_timeout"))
FinishedHasCause == S(ss.pc = "done" => ss.cause # "none")
ClosedExactlyOnce == S(ss.pc = "done" => ss.closed = 1)
StreamsDroppedBeforeRecord == S(ss.closed > 0 => ~ss.open)

(***************************************************************************)
(* Ticket.cfg: successful upgrade, Running, no competing termination.       *)
(***************************************************************************)
Ids == {"0123", "123", "124"}
BindingInit ==
    [pc : {"finish"}, role : {"viewer", "server"}, hasId : BOOLEAN,
     enabled : BOOLEAN, valid : BOOLEAN, rid : Ids, requested : Ids,
     old : {"empty", "opposite"}, slot : {"unchanged"}, code : {0}]

BindingStep(r, n) ==
    \* HandshakeParser::finish: hasId denotes the ID: prefix, valid the body.
    \/ /\ r.pc = "finish"
       /\ IF r.role = "server" /\ ~r.hasId
          THEN n = [r EXCEPT !.pc = "done", !.code = 4008]
          ELSE IF ~r.enabled /\ Break # "mismatch_before_policy"
          THEN n = [r EXCEPT !.pc = "done", !.code = 1008]
          ELSE IF ~r.valid
          THEN n = [r EXCEPT !.pc = "done", !.code = 4008]
          ELSE n = [r EXCEPT !.pc = "dispatch"]
    \* RelayService::dispatch rejects before target or registry dispatch.
    \/ /\ r.pc = "dispatch"
       /\ IF r.hasId /\ (r.rid = r.requested \/
                 (Break = "normalize_rid" /\ {r.rid, r.requested} = {"0123", "123"}))
          THEN n = [r EXCEPT !.pc = "register"]
          ELSE n = [r EXCEPT !.pc = "done", !.code = 4012,
                      !.slot = IF Break = "remove_on_mismatch" THEN "empty" ELSE @]
    \/ /\ r.pc = "register"
       /\ n = [r EXCEPT !.pc = "done",
                !.slot = IF r.old = "opposite" THEN "claimed" ELSE "waiting"]

InitialCode(r) ==
    CASE r.role = "server" /\ ~r.hasId -> 4008
      [] OTHER -> IF ~r.enabled THEN 1008 ELSE IF ~r.valid THEN 4008 ELSE 0
InitialChecksFirst ==
    scen = "binding" /\ tk.pc # "finish" /\ InitialCode(tk) # 0 =>
        tk.pc = "done" /\ tk.code = InitialCode(tk)
ExactTicketRoute ==
    scen = "binding" /\ tk.pc # "finish" /\ InitialCode(tk) = 0 =>
        IF tk.hasId /\ tk.rid = tk.requested
        THEN tk.code = 0 /\ (tk.pc = "done" =>
             tk.slot = (IF tk.old = "opposite" THEN "claimed" ELSE "waiting"))
        ELSE tk.pc = "dispatch" \/ (tk.pc = "done" /\ tk.code = 4012)
RejectionKeepsWaiter ==
    scen = "binding" /\ tk.code # 0 /\ tk.old = "opposite" => tk.slot = "unchanged"

\* Times 1..3 are absolute; 0 in a deadline field denotes None.
W == 2
Due(endAt, t) == endAt # 0 /\ t >= endAt
WaitInit ==
    [pc : {"waiting"}, waiter : Dirs, ends : [Dirs -> 0..3],
     now : {0}, arrived : {0}, code : {0}, checked : {"none"}]

WaitStep(r, n, split) ==
    \* One removal_reason observation (timer or arrival). An opposite peer
    \* may claim a live waiter. The activation lock is acquired separately.
    \/ /\ r.pc = "waiting"
       /\ \E t \in r.now..3 :
          LET endAt == r.ends[r.waiter]
              first == endAt # 0 /\ (endAt < W \/ (Break = "sx_wins_tie" /\ endAt = W))
              a == [r EXCEPT !.now = t, !.checked = "wait"]
          IN IF first /\ t >= endAt
             THEN n = [a EXCEPT !.pc = "done", !.code = 4013]
             ELSE IF t >= W THEN n = [a EXCEPT !.pc = "done", !.code = 4001]
             ELSE \/ n = a
                  \/ /\ ~Due(r.ends[Other(r.waiter)], t)
                     \* Same lock, but WaitingTable::arrive samples time again
                     \* and only knows W. Arrival.cfg allows both samples to differ.
                     /\ \E u \in (IF split THEN t..3 ELSE {t}) :
                          IF u >= W
                          THEN n = [a EXCEPT !.pc = "done", !.arrived = u,
                                    !.code = IF first /\ Break # "arrival_w_only" THEN 4013 ELSE 4001]
                          ELSE n = [a EXCEPT !.pc = "claimed", !.arrived = u]
    \* run_pair: use the original waiter's deadline, not the arriving peer's.
    \/ /\ r.pc = "claimed"
       /\ \E t \in r.arrived..3 :
          LET endAt == r.ends[IF Break = "wrong_waiter" THEN Other(r.waiter) ELSE r.waiter]
              earlier == endAt # 0 /\ endAt < W /\ Break # "skip_claim_sx"
              a == [r EXCEPT !.now = t, !.checked = "claim"]
          IN IF ~earlier /\ t >= W THEN n = [a EXCEPT !.pc = "done", !.code = 4001]
             ELSE IF earlier /\ t >= endAt THEN n = [a EXCEPT !.pc = "done", !.code = 4013]
             ELSE n = [a EXCEPT !.pc = "active"]

WaitResult(r, live) ==
    LET sx == r.ends[r.waiter] IN
    IF r.now < W /\ ~Due(sx, r.now) THEN r.pc \in live /\ r.code = 0
    ELSE r.pc = "done" /\ r.code = (IF Due(sx, r.now) /\ sx < W THEN 4013 ELSE 4001)
WaitDeadlineOrder ==
    scen = "wait" /\ tk.checked = "wait" =>
        WaitResult(IF tk.arrived >= W THEN [tk EXCEPT !.now = tk.arrived] ELSE tk,
                   {"waiting", "claimed"})
ClaimDeadlineOrder ==
    scen = "wait" /\ tk.checked = "claim" => WaitResult(tk, {"active"})

PairInit ==
    [pc : {"select"}, ends : [Dirs -> 0..3], ws : SUBSET Dirs,
     deadline : {0}, now : {0}, life : {"run"}, gdue : {FALSE}, sx : {FALSE},
     feof : {"none"}, first : {"none"}, cause : {"none"},
     actions : {[i \in Dirs |-> 0]}, event : {"none"}, recent : {"none"}]

PairDeadline(v, o) ==
    IF v # 0 /\ o # 0
    THEN IF Break = "later_endpoint" THEN (IF v > o THEN v ELSE o)
         ELSE IF v < o THEN v ELSE o
    ELSE IF Break = "drop_lone_endpoint" THEN 0 ELSE IF v # 0 THEN v ELSE o

PairStep(r, n) ==
    \/ /\ r.pc = "select"
       /\ n = [r EXCEPT !.pc = "active", !.deadline = PairDeadline(r.ends["v"], r.ends["o"])]
    \* One engine loop top, sharing the domain transition with the I/O model.
    \/ /\ r.pc = "active"
       /\ \E t \in r.now..3 :
          LET due == Due(r.deadline, t) /\ (Break # "late_expiry" \/ t > r.deadline)
              a == ApplySx([r EXCEPT !.now = t, !.sx = due])
          IN n = IF Active(a) THEN a ELSE [a EXCEPT !.pc = "closing"]
    \* Close action on each side; 1 represents TCP shutdown.
    \/ /\ r.pc = "closing"
       /\ n = [r EXCEPT !.pc = "returned", !.actions = [i \in Dirs |->
                       IF i \notin r.ws THEN 1 ELSE IF Break = "wrong_expiry_close" THEN 4001 ELSE 4013]]
    \/ /\ r.pc = "returned"
       /\ n = [r EXCEPT !.pc = "done", !.event = r.cause, !.recent = r.cause]

EarliestEndpoint ==
    scen = "pair" /\ tk.pc # "select" =>
        \A t \in 0..3 : Due(tk.deadline, t) = (\E i \in Dirs : Due(tk.ends[i], t))
ExpireWhenDue ==
    scen = "pair" /\ tk.pc # "select" =>
        IF \E i \in Dirs : Due(tk.ends[i], tk.now)
        THEN tk.pc # "active" /\ tk.cause = "session_expired"
        ELSE tk.pc = "active" /\ tk.cause = "none"
ExpiredPairClosed ==
    scen = "pair" /\ tk.pc = "done" =>
        /\ tk.event = "session_expired" /\ tk.recent = tk.event
        /\ \A i \in Dirs : tk.actions[i] = (IF i \in tk.ws THEN 4013 ELSE 1)

TicketInit ==
    /\ hs = Off /\ tg = Off /\ ss = Off
    /\ \/ scen = "binding" /\ tk \in BindingInit
       \/ scen = "wait" /\ tk \in WaitInit
       \/ scen = "pair" /\ tk \in PairInit /\ \A i \in Dirs : tk.ends[i] # 0 => i \in tk.ws

TicketNext ==
    /\ UNCHANGED <<scen, hs, tg, ss>>
    /\ \/ scen = "binding" /\ BindingStep(tk, tk')
       \/ scen = "wait" /\ WaitStep(tk, tk', FALSE)
       \/ scen = "pair" /\ PairStep(tk, tk')
       \/ (tk.pc = "done" \/ (scen = "wait" /\ tk.pc = "active")) /\ UNCHANGED tk

ArrivalInit == TicketInit /\ scen = "wait"
ArrivalNext ==
    /\ UNCHANGED <<scen, hs, tg, ss>>
    /\ \/ WaitStep(tk, tk', TRUE)
       \/ tk.pc \in {"active", "done"} /\ UNCHANGED tk
=============================================================================
