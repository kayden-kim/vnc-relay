------------------------------ MODULE WebSocket ------------------------------
\* Disjoint scenarios, selected by s.scn, over one record variable:
\*   decode    FrameDecoder header/payload/control states and fragmentation
\*   wire      WsRelayStream outbound data/Pong/Ping/Close writers
\*   dispose   poll_terminal_disposal
\*   keepalive fixed Ping cadence and oldest-first Pong deadlines
\*   upgrade   websocket.rs accept -> 101 / refusal / abort under U
\*   deadline  request_deadline.rs management request timer
\*
\* fault: skip_fragment_accumulation MessageWithinM
\* fault: accept_binary_inside_fragment NoBoundaryLoss
\* fault: control_resets_fragment FragmentStateTracks
\* fault: parse_after_close NoDeliveryAfterClose
\* fault: close_ignores_payload NoInterleave
\* fault: control_inside_data NoInterleave
\* fault: write_after_close NothingAfterClose
\* fault: close_twice CloseOnce
\* fault: keep_pong_on_close NoPongStartAfterPeerClose
\* fault: shutdown_without_peer_close ShutdownAfterPeerClose
\* fault: reparse_after_reject NoParseAfterReject
\* fault: ring_too_small NoDeadlineOverwrite
\* fault: pong_drops_newest ExpiresOnlyWhenOverdue
\* fault: skip_expiry_check NoAnswerAfterU
\* fault: handoff_before_flush HandoffAfterFlush
\* fault: log_before_release AbortAfterRelease
\* fault: restart_on_head_bytes HeadDeadlineAbsolute
\* fault: blank_line_ends_head HeadDeadlineAbsolute
\* fault: ignore_pause PausedNeverTimesOut
\* fault: resume_without_restart ResumeGetsFreshWindow
EXTENDS Naturals, Sequences

CONSTANT Break
VARIABLE s

-----------------------------------------------------------------------------
\* decode: M = 2 bytes, at most 4 frames, payload delivered one byte a step.
M == 2
MaxFrames == 4

DecodeInit ==
  [scn |-> "decode", st |-> "header", n |-> 0, frag |-> FALSE, cur |-> 0,
   left |-> 0, fin |-> FALSE, ctl |-> "none",
   gopen |-> FALSE, gbytes |-> 0, gclosed |-> FALSE,
   lost |-> FALSE, after |-> FALSE]

\* try_parse_header accepts a continuation of `len` bytes. in_fragmented_message
\* stays set until a final payload has been delivered.
Accept(len, fin, total) ==
  IF len = 0
  THEN s' = [s EXCEPT !.n = @ + 1, !.cur = IF fin THEN 0 ELSE total,
               !.frag = ~fin, !.gopen = ~fin]
  ELSE s' = [s EXCEPT !.n = @ + 1, !.st = "payload", !.left = len,
               !.fin = fin, !.cur = total]

Fail == s' = [s EXCEPT !.st = "failed", !.n = @ + 1]

Binary(len, fin) ==
  IF s.frag /\ Break # "accept_binary_inside_fragment" THEN Fail
  ELSE IF len > M THEN Fail
  ELSE LET lost == s.gopen
       IN IF len = 0
          THEN s' = [s EXCEPT !.n = @ + 1, !.cur = 0, !.frag = ~fin,
                       !.gopen = ~fin, !.gbytes = 0, !.lost = @ \/ lost]
          ELSE s' = [s EXCEPT !.n = @ + 1, !.st = "payload", !.left = len,
                       !.fin = fin, !.cur = len, !.frag = ~fin,
                       !.gopen = TRUE, !.gbytes = 0, !.lost = @ \/ lost]

Continue(len, fin) ==
  IF ~s.frag THEN Fail
  ELSE IF (IF Break = "skip_fragment_accumulation" THEN len ELSE s.cur + len) > M
       THEN Fail
       ELSE IF Break = "skip_fragment_accumulation"
            THEN Accept(len, fin, len)
            ELSE Accept(len, fin, s.cur + len)

Header ==
  /\ s.st = "header" /\ s.n < MaxFrames
  /\ \/ \E len \in 0..3, fin \in BOOLEAN : Binary(len, fin) \/ Continue(len, fin)
     \/ \E c \in {"ping", "close"} :
          s' = [s EXCEPT !.n = @ + 1, !.st = "control", !.ctl = c]
     \/ Fail  \* unmasked, RSV, text, reserved opcode, bad length, bad control

Payload ==
  /\ s.st = "payload"
  /\ LET end == s.left = 1
     IN s' = [s EXCEPT !.left = @ - 1,
                !.gbytes = @ + 1,
                !.after = @ \/ s.gclosed,
                !.st = IF end THEN "header" ELSE "payload",
                !.frag = IF end /\ s.fin THEN FALSE ELSE @,
                !.cur = IF end /\ s.fin THEN 0 ELSE @,
                !.gopen = IF end /\ s.fin THEN FALSE ELSE @]

\* finish_control_frame. An invalid Close payload is the Fail branch of Header.
Control ==
  /\ s.st = "control"
  /\ IF s.ctl = "ping"
     THEN IF Break = "control_resets_fragment"
          THEN s' = [s EXCEPT !.st = "header", !.frag = FALSE, !.cur = 0]
          ELSE s' = [s EXCEPT !.st = "header"]
     ELSE s' = [s EXCEPT !.gclosed = TRUE,
                  !.st = IF Break = "parse_after_close" THEN "header"
                         ELSE "peerclosed"]

DecodeDone ==
  /\ \/ s.st \in {"failed", "peerclosed"}
     \/ s.st = "header" /\ s.n >= MaxFrames
  /\ UNCHANGED s

DecodeNext == Header \/ Payload \/ Control \/ DecodeDone

-----------------------------------------------------------------------------
\* wire: a data frame is 3 write units (header 1, payload 2); Pong, Ping and
\* Close are 2. `open` is the frame left partially written on the transport.
\* -1 means "no such frame pending".
WireInit ==
  [scn |-> "wire", open |-> "none", df |-> FALSE, dw |-> 0, dfail |-> FALSE,
   nd |-> 0, pongq |-> FALSE, pa |-> 0 - 1, pg |-> 0 - 1, npg |-> 0, nrp |-> 0,
   cl |-> 0 - 1, sent |-> FALSE, peer |-> FALSE, closes |-> 0,
   inter |-> FALSE, late |-> FALSE, latepong |-> FALSE]

Closing == s.sent \/ s.cl >= 0 \/ s.peer
PongStartable == s.pongq /\ ((s.cl < 0 /\ ~s.sent) \/ Break = "keep_pong_on_close")

\* One write of `who`; `rest` says whether bytes of that frame remain.
Emit(r, who, rest) ==
  [r EXCEPT !.inter = @ \/ (s.open \notin {"none", who}),
            !.open = IF rest THEN who ELSE "none",
            !.late = @ \/ (who # "close" /\ s.closes > 0)]

RecvPing ==
  /\ ~s.peer /\ s.nrp < 2
  /\ s' = [s EXCEPT !.pongq = TRUE, !.nrp = @ + 1]

RecvClose ==
  /\ ~s.peer
  /\ s' = [s EXCEPT !.peer = TRUE,
             !.pongq = IF Break = "keep_pong_on_close" THEN @ ELSE FALSE]

PingDue ==
  /\ ~Closing /\ s.pg < 0 /\ s.npg < 2
  /\ s' = [s EXCEPT !.pg = 0, !.npg = @ + 1]

\* poll_flush_pending_pong: take + first write is one step, because an unwritten
\* Pong returns to the decoder slot when the write is Pending.
PongStep ==
  /\ (~s.df \/ Break = "control_inside_data")
  /\ s.pg <= 0
  /\ IF s.pa < 0
     THEN /\ PongStartable
          /\ s' = Emit([s EXCEPT !.pongq = FALSE, !.pa = 1,
                          !.latepong = @ \/ s.peer], "pong", TRUE)
     ELSE s' = Emit([s EXCEPT !.pa = 0 - 1], "pong", FALSE)

\* poll_keepalive writing 89 00; the last unit includes flush and Keepalive::sent.
PingStep ==
  /\ s.pg >= 0
  /\ Closing => s.pg > 0
  /\ (~s.df \/ Break = "control_inside_data")
  /\ s.pg > 0 \/ (s.pa < 0 /\ ~PongStartable)
  /\ IF s.pg = 0
     THEN s' = Emit([s EXCEPT !.pg = 1], "ping", TRUE)
     ELSE s' = Emit([s EXCEPT !.pg = 0 - 1], "ping", FALSE)

CanWrite == s.cl < 0 /\ (~s.sent \/ Break = "write_after_close")

DataStart ==
  /\ ~s.df /\ ~s.dfail /\ s.nd < 2
  /\ s.pg <= 0 /\ s.pa < 0 /\ ~PongStartable
  /\ CanWrite
  /\ s' = [s EXCEPT !.df = TRUE, !.dw = 0, !.nd = @ + 1]

DataWrite ==
  /\ s.df /\ ~s.dfail /\ s.pg <= 0 /\ CanWrite
  /\ s' = Emit([s EXCEPT !.dw = IF @ = 2 THEN 0 ELSE @ + 1, !.df = s.dw < 2],
               "data", s.dw < 2)

DataFail ==
  /\ s.df /\ ~s.dfail /\ s.pg <= 0 /\ CanWrite
  /\ s' = [s EXCEPT !.dfail = TRUE]

\* poll_close up to and including `pending_close = Some(..)`.
CloseSelect ==
  /\ ~s.dfail
  /\ s.pg <= 0
  /\ ~(s.df /\ s.dw > 0) \/ Break = "close_ignores_payload"
  /\ ~s.sent \/ Break = "close_twice"
  /\ s.cl < 0 /\ s.closes < 2
  /\ s' = [s EXCEPT !.cl = 0, !.pg = 0 - 1, !.df = FALSE, !.dw = 0]

\* poll_flush_pending_close: an active Pong goes first, a queued one is dropped.
CloseWrite ==
  /\ s.cl >= 0 /\ s.pa < 0 /\ ~s.df
  /\ IF s.cl = 0
     THEN s' = Emit([s EXCEPT !.cl = 1, !.pongq = FALSE], "close", TRUE)
     ELSE s' = Emit([s EXCEPT !.cl = 0 - 1, !.sent = TRUE, !.closes = @ + 1],
                    "close", FALSE)

WireDone == (s.sent \/ s.dfail) /\ UNCHANGED s

WireNext ==
  \/ RecvPing \/ RecvClose \/ PingDue \/ PongStep \/ PingStep
  \/ DataStart \/ DataWrite \/ DataFail \/ CloseSelect \/ CloseWrite
  \/ WireDone

-----------------------------------------------------------------------------
\* dispose: after our terminal Close. raw = rejected input (1002/1003/1009).
DisposeInit(raw) ==
  [scn |-> "dispose", raw |-> raw, rejected |-> raw, peer |-> FALSE,
   eof |-> FALSE, down |-> FALSE, done |-> FALSE, n |-> 0,
   early |-> FALSE, reparsed |-> FALSE]

Decode ==
  /\ ~s.done /\ ~s.raw
  /\ IF s.peer \/ s.eof \/ Break = "shutdown_without_peer_close"
     THEN s' = [s EXCEPT !.done = TRUE, !.down = TRUE,
                  !.early = ~(s.peer \/ s.eof)]
     ELSE \/ s.n < 3 /\ s' = [s EXCEPT !.n = @ + 1,
                                !.reparsed = @ \/ s.rejected]
          \/ s' = [s EXCEPT !.peer = TRUE, !.reparsed = @ \/ s.rejected]
          \/ s' = [s EXCEPT !.eof = TRUE]
          \/ ~s.rejected /\ s' = [s EXCEPT !.rejected = TRUE,
                                    !.raw = Break # "reparse_after_reject"]

RawShutdown ==
  /\ ~s.done /\ s.raw /\ ~s.down
  /\ s' = [s EXCEPT !.down = TRUE]

RawDrain ==
  /\ ~s.done /\ s.raw /\ s.down
  /\ \/ s.n < 3 /\ s' = [s EXCEPT !.n = @ + 1]
     \/ s' = [s EXCEPT !.eof = TRUE, !.done = TRUE]

DisposeDone == s.done /\ UNCHANGED s
DisposeNext == Decode \/ RawShutdown \/ RawDrain \/ DisposeDone

-----------------------------------------------------------------------------
\* keepalive: ws_ping = 2, ws_pong_timeout = 4 ticks, so limit = 3.
I == 2
T == 4
Limit == IF Break = "ring_too_small" THEN 2 ELSE 3
MaxT == 11

KeepInit ==
  [scn |-> "keepalive", now |-> 0, next |-> I, q |-> <<>>, out |-> <<>>,
   pend |-> FALSE, expired |-> FALSE, lost |-> FALSE]

Overdue(q) == Len(q) > 0 /\ s.now >= Head(q)
SkipTicks(next) ==
  IF s.now >= next THEN next + I * (((s.now - next) \div I) + 1) ELSE next
Push(q, x) == IF Len(q) >= Limit THEN Append(Tail(q), x) ELSE Append(q, x)

Clock ==
  /\ ~s.expired /\ s.now < MaxT
  /\ s' = [s EXCEPT !.now = @ + 1]

Poll ==
  /\ ~s.expired
  /\ IF Overdue(s.q)
     THEN s' = [s EXCEPT !.expired = TRUE]
     ELSE s' = [s EXCEPT !.pend = @ \/ s.now >= s.next,
                  !.next = SkipTicks(@)]

\* Keepalive::sent, after the two bytes are written and flushed.
Sent ==
  /\ ~s.expired /\ s.pend
  /\ IF Overdue(s.q)
     THEN s' = [s EXCEPT !.pend = FALSE]
     ELSE s' = [s EXCEPT !.pend = FALSE, !.next = SkipTicks(@),
                  !.q = Push(@, s.now + T), !.out = Append(@, s.now + T),
                  !.lost = @ \/ Len(s.q) >= Limit]

\* An empty Pong; poll_read ran poll_keepalive first, so nothing is overdue.
Pong ==
  /\ ~s.expired /\ ~Overdue(s.q) /\ Len(s.q) > 0
  /\ s' = [s EXCEPT
       !.q = IF Break = "pong_drops_newest" THEN SubSeq(@, 1, Len(@) - 1)
             ELSE Tail(@),
       !.out = IF Len(@) > 0 THEN Tail(@) ELSE @]

KeepDone == (s.expired \/ s.now = MaxT) /\ UNCHANGED s
KeepNext == Clock \/ Poll \/ Sent \/ Pong \/ KeepDone

-----------------------------------------------------------------------------
\* upgrade: U = 2 ticks from accept.
U == 2

UpInit ==
  [scn |-> "upgrade", pc |-> "reading", now |-> 0, stop |-> FALSE,
   released |-> FALSE, flushed |-> FALSE, handoff |-> FALSE,
   rejected |-> FALSE, abort |-> "none", answer |-> "none",
   late |-> FALSE, unreleased |-> FALSE]

Abort(reason) ==
  s' = [s EXCEPT !.pc = "done", !.abort = reason,
          !.released = Break # "log_before_release",
          !.unreleased = Break = "log_before_release"]

Tick ==
  /\ s.pc # "done" /\ s.now < 3
  /\ s' = [s EXCEPT !.now = @ + 1]

StopSignal ==
  /\ s.pc # "done" /\ ~s.stop
  /\ s' = [s EXCEPT !.stop = TRUE]

\* The biased select drops the upgrade future at any await.
Preempt ==
  /\ s.pc \in {"reading", "writing101", "refusing"}
  /\ \/ s.stop /\ Abort("server_shutdown")
     \/ ~s.stop /\ s.now >= U /\ Abort("tls_upgrade_timeout")

HeadRead ==
  /\ s.pc = "reading"
  /\ \/ \E a \in {"switch", "refuse"} :
          s' = [s EXCEPT !.pc = "checked", !.answer = a]
     \/ Abort(IF s.now < U THEN "peer_eof" ELSE "tls_upgrade_timeout")
     \/ Abort("io_error")

\* The last expired() check, then the refusal log and the start of the write.
StartAnswer ==
  /\ s.pc = "checked"
  /\ IF s.now >= U /\ Break # "skip_expiry_check"
     THEN Abort("tls_upgrade_timeout")
     ELSE s' = [s EXCEPT
            !.pc = IF s.answer = "switch" THEN "writing101" ELSE "refusing",
            !.rejected = s.answer = "refuse",
            !.handoff = s.answer = "switch" /\ Break = "handoff_before_flush",
            !.late = s.now >= U]

WriteDone ==
  \/ /\ s.pc = "writing101"
     /\ s' = [s EXCEPT !.pc = "done", !.flushed = TRUE, !.handoff = TRUE]
  \/ /\ s.pc = "refusing"
     /\ s' = [s EXCEPT !.pc = "done", !.released = TRUE]
  \/ s.pc = "writing101" /\ Abort("io_error")

UpDone == s.pc = "done" /\ UNCHANGED s
UpNext == Tick \/ StopSignal \/ Preempt \/ HeadRead \/ StartAnswer
          \/ WriteDone \/ UpDone

-----------------------------------------------------------------------------
\* deadline: request_deadline.rs Deadlined, U = 2 ticks.
\* g* variables are the correct reading of the request head.
ReqInit ==
  [scn |-> "deadline", now |-> 0, dl |-> U, head |-> FALSE, started |-> FALSE,
   line |-> FALSE, ghead |-> FALSE, gstarted |-> FALSE, gline |-> FALSE,
   paused |-> FALSE, waited |-> FALSE, timedout |-> FALSE,
   late |-> FALSE, pausedout |-> FALSE, stale |-> FALSE]

Expired(paused, dl) ==
  (~paused \/ Break = "ignore_pause") /\ s.now >= dl

TimeOut == s' = [s EXCEPT !.timedout = TRUE, !.pausedout = s.paused]

ReqClock ==
  /\ ~s.timedout /\ s.now < 5
  /\ s' = [s EXCEPT !.now = @ + 1]

\* One transferred byte class: "text" or "lf" (CR is ignored by note_read).
Read(b) ==
  /\ ~s.timedout
  /\ IF Expired(s.paused, s.dl)
     THEN TimeOut
     ELSE LET ends == b = "lf" /\ ~s.line /\
                      (s.started \/ Break = "blank_line_ends_head")
              gends == b = "lf" /\ ~s.gline /\ s.gstarted
              done == s.head \/ ends
              restart == done \/ Break = "restart_on_head_bytes"
          IN s' = [s EXCEPT
               !.late = @ \/ (~s.ghead /\ ~s.paused /\ s.now >= U),
               !.head = done,
               !.dl = IF restart THEN s.now + U ELSE @,
               !.started = @ \/ (~s.head /\ b = "lf" /\ s.line),
               !.line = IF s.head THEN @ ELSE b = "text",
               !.ghead = @ \/ gends,
               !.gstarted = @ \/ (~s.ghead /\ b = "lf" /\ s.gline),
               !.gline = IF s.ghead THEN @ ELSE b = "text"]

Pause ==
  /\ ~s.timedout /\ s.head /\ ~s.paused /\ ~s.waited
  /\ s' = [s EXCEPT !.paused = TRUE, !.waited = TRUE]

Write ==
  /\ ~s.timedout
  /\ LET resumed == s.paused
         dl == IF resumed /\ Break # "resume_without_restart"
               THEN s.now + U ELSE s.dl
     IN IF Expired(FALSE, dl)
        THEN s' = [s EXCEPT !.timedout = TRUE, !.paused = FALSE,
                     !.stale = resumed]
        ELSE s' = [s EXCEPT !.paused = FALSE,
                     !.dl = IF s.head THEN s.now + U ELSE dl]

ReqDone == (s.timedout \/ s.now = 5) /\ UNCHANGED s
ReqNext == ReqClock \/ (\E b \in {"text", "lf"} : Read(b)) \/ Pause \/ Write
           \/ ReqDone

-----------------------------------------------------------------------------
\* fault: discard_suffix HeadConserved
\* One unit is one read fragment. 'end' is the first complete delimiter.
Collect ==
  \/ s.st # "reading" /\ UNCHANGED s
  \/ s.st = "reading" /\
     (\/ s' = [s EXCEPT !.st = "eof"]
      \/ \E n \in 1..2 : \E end \in 0..n :
           LET total == s.n + n
               cut == s.n + end
           IN IF end # 0 /\ cut <= 3
              THEN s' = [s EXCEPT !.st = "complete", !.n = total, !.head = cut,
                                  !.suffix = IF Break = "discard_suffix" THEN 0 ELSE total - cut]
              ELSE s' = [s EXCEPT !.n = total, !.st = IF total >= 3 THEN "large" ELSE "reading"])
HeadConserved == s.scn = "collect" /\ s.st = "complete" => s.n = s.head + s.suffix

Init ==
  \/ s = [scn |-> "collect", st |-> "reading", n |-> 0, head |-> 0, suffix |-> 0]
  \/ s = DecodeInit
  \/ s = WireInit
  \/ \E raw \in BOOLEAN : s = DisposeInit(raw)
  \/ s = KeepInit
  \/ s = UpInit
  \/ s = ReqInit

Next ==
  \/ s.scn = "collect" /\ Collect
  \/ s.scn = "decode" /\ DecodeNext
  \/ s.scn = "wire" /\ WireNext
  \/ s.scn = "dispose" /\ DisposeNext
  \/ s.scn = "keepalive" /\ KeepNext
  \/ s.scn = "upgrade" /\ UpNext
  \/ s.scn = "deadline" /\ ReqNext

-----------------------------------------------------------------------------
MessageWithinM == s.scn = "decode" => s.gbytes <= M
NoBoundaryLoss == s.scn = "decode" => ~s.lost
FragmentStateTracks ==
  s.scn = "decode" /\ s.st = "header" => s.frag = s.gopen
NoDeliveryAfterClose == s.scn = "decode" => ~s.after

NoInterleave == s.scn = "wire" => ~s.inter
NothingAfterClose == s.scn = "wire" => ~s.late
CloseOnce == s.scn = "wire" => s.closes <= 1
NoPongStartAfterPeerClose == s.scn = "wire" => ~s.latepong

ShutdownAfterPeerClose == s.scn = "dispose" => ~s.early
NoParseAfterReject == s.scn = "dispose" => ~s.reparsed

NoDeadlineOverwrite == s.scn = "keepalive" => ~s.lost
ExpiresOnlyWhenOverdue ==
  s.scn = "keepalive" /\ s.expired => Overdue(s.out)

NoAnswerAfterU == s.scn = "upgrade" => ~s.late
HandoffAfterFlush == s.scn = "upgrade" /\ s.handoff => s.flushed
AbortAfterRelease == s.scn = "upgrade" => ~s.unreleased

HeadDeadlineAbsolute == s.scn = "deadline" => ~s.late
PausedNeverTimesOut == s.scn = "deadline" => ~s.pausedout
ResumeGetsFreshWindow == s.scn = "deadline" => ~s.stale
=============================================================================
