------------------------------ MODULE Telemetry ------------------------------
(* Telemetry state machines of vnc-relay: operation log sink and reopen,     *)
(* recent-log ring, connection source statistics, recent closed sessions,    *)
(* IP information database refresh, metrics history.                         *)
(*                                                                           *)
(* The scenarios are disjoint: Init picks one, and each step changes only    *)
(* the state record `s` of that scenario. One action is one lock section (or *)
(* one unlocked computation) of the code.                                    *)
(*                                                                           *)
(* Faults selected by the constant Break, with the invariant each violates:  *)
\* fault: no_stopped_flag StoppedIsLast
\* fault: no_torn_newline NoMergedLine
\* fault: carry_torn NoBlankLine Rotation
\* fault: ring_before_lock RingFollowsFile
\* fault: ring_no_evict RingBounded
\* fault: no_failed_latch OneWriteNotice
\* fault: no_streak_flag OneReopenLinePerStreak
\* fault: drop_handle_on_fail HandleKept
\* fault: overflow_discards AttemptNotLost
\* fault: overflow_keeps_pending AttemptOnce
\* fault: append_unsorted StoreSorted
\* fault: no_store_cap StoreBounded
\* fault: dropped_before_overwrite DroppedBeforeCovers
\* fault: keep_evicted_metadata MetadataMatchesList
\* fault: no_closed_evict ClosedBounded
\* fault: push_front ClosedNewestFirst
\* fault: evict_newest ClosedKeepsNewest
\* fault: swap_one_by_one NoMixedPair
\* fault: clear_on_failure FailureKeepsPrevious
\* fault: processed_from_probe ProcessedMeansApplied
\* fault: no_failure_dedup NoRepeatedDbEvent
\* fault: day_after_hour_push DayFollowsStride
\* fault: history_no_evict HistoryBounded
\* fault: ready_before_sample ReadyHasPoint
EXTENDS Integers, Sequences, FiniteSets

CONSTANT Break

VARIABLES scen, s

vars == <<scen, s>>

Range(q) == {q[i] : i \in 1..Len(q)}
Min(a, b) == IF a < b THEN a ELSE b
Max(a, b) == IF a > b THEN a ELSE b

(***************************************************************************)
(* Scenario "log": ops_log.rs JsonLinesEventSink and RecentLogs.           *)
(* Writers 1, 2 record ordinary events, writer 3 records server_stopped.   *)
(* File 1 is open at start; a rotation makes the path mean file 2.         *)
(***************************************************************************)
Writers == {1, 2, 3}
StopW == 3
ReopenLine == 9
RingCap == 2

LogInit ==
    s = [pc |-> [w \in Writers |-> "new"],
         files |-> <<<<>>, <<>>>>, handle |-> 1, path |-> 1, blocked |-> FALSE,
         blocks |-> 0, fails |-> 0, torn |-> FALSE, stopped |-> FALSE,
         failed |-> FALSE, notices |-> 0, streakFlag |-> FALSE, streakLines |-> 0,
         ring |-> <<>>, nextSeq |-> 1, out |-> <<>>]

RingPush(st, id) ==
    LET q == Append(st.ring, [seq |-> st.nextSeq, id |-> id])
    IN [st EXCEPT !.ring = IF Len(q) > RingCap /\ Break # "ring_no_evict" THEN Tail(q) ELSE q,
                  !.nextSeq = @ + 1]

\* write_record: ends a partial line first, then writes; kind is "ok",
\* "none" (nothing written) or "part" (stopped partway).
Write(st, id, kind) ==
    LET h == st.handle
        base == IF st.torn /\ Break # "no_torn_newline"
                THEN Append(st.files[h], <<"nl", 0>>) ELSE st.files[h]
    IN IF h = 0 THEN st
       ELSE IF kind = "ok"
            THEN [st EXCEPT !.files[h] = Append(base, <<"line", id>>), !.torn = FALSE,
                            !.out = Append(@, id)]
       ELSE IF kind = "part"
            THEN [st EXCEPT !.files[h] = Append(base, <<"part", id>>), !.torn = TRUE]
       ELSE [st EXCEPT !.files[h] = base, !.torn = FALSE]

\* prepare(): the entry and the line are built outside the output lock.
Prepare(w) ==
    /\ s.pc[w] = "new"
    /\ LET st == [s EXCEPT !.pc[w] = "ready"]
       IN s' = IF Break = "ring_before_lock" THEN RingPush(st, w) ELSE st

\* record(): under the output lock, then report_write_result.
Commit(w, kind) ==
    /\ s.pc[w] = "ready"
    \* Label the interchangeable ordinary writers by lock acquisition order.
    /\ w = 2 => s.pc[1] = "done"
    /\ kind # "ok" => s.fails < 2
    /\ LET st0 == [s EXCEPT !.pc[w] = "done"]
       IN IF st0.stopped THEN s' = st0
          ELSE LET st1 == [st0 EXCEPT !.stopped = (w = StopW /\ Break # "no_stopped_flag")]
                   st2 == IF Break = "ring_before_lock" THEN st1 ELSE RingPush(st1, w)
                   st3 == Write(st2, w, kind)
               IN s' = IF kind = "ok" THEN st3
                       ELSE [st3 EXCEPT !.fails = @ + 1,
                                        !.notices = IF ~st3.failed \/ Break = "no_failed_latch"
                                                    THEN @ + 1 ELSE @,
                                        !.failed = TRUE]

Rotate == /\ s.path = 1 /\ s' = [s EXCEPT !.path = 2]

Block ==
    /\ ~s.blocked /\ s.blocks < 2
    /\ s' = [s EXCEPT !.blocked = TRUE, !.blocks = @ + 1]

Unblock == /\ s.blocked /\ s' = [s EXCEPT !.blocked = FALSE]

\* reopen(): notify or tick, serialized with writes by the output lock.
ReopenOk ==
    /\ ~s.blocked
    /\ s.handle # s.path \/ s.streakFlag \/ s.torn
    /\ LET repair == s.torn /\ s.files[s.path] # <<>> /\ Break # "carry_torn"
       IN s' = [s EXCEPT !.handle = s.path, !.streakFlag = FALSE, !.streakLines = 0,
                         !.files[s.handle] = IF repair THEN Append(@, <<"nl", 0>>) ELSE @,
                         !.torn = @ /\ Break = "carry_torn"]

ReopenFail ==
    /\ s.blocked
    /\ ~s.streakFlag /\ ~s.stopped
    /\ s.streakLines < 2
    /\ LET st0 == IF Break = "drop_handle_on_fail" THEN [s EXCEPT !.handle = 0] ELSE s
           st1 == [st0 EXCEPT !.streakFlag = (Break # "no_streak_flag"),
                              !.streakLines = @ + 1]
       IN s' = Write(RingPush(st1, ReopenLine), ReopenLine, "ok")

LogNext ==
    \/ \E w \in Writers : Prepare(w) \/ \E k \in {"ok", "none", "part"} : Commit(w, k)
    \/ Rotate \/ Block \/ Unblock \/ ReopenOk \/ ReopenFail

StoppedIsLast ==
    scen = "log" =>
        \A i \in 1..Len(s.out) : s.out[i] = StopW => i = Len(s.out)

NoMergedLine ==
    scen = "log" =>
        \A f \in 1..2 : \A i \in 1..Len(s.files[f]) :
            s.files[f][i][1] = "part" /\ i < Len(s.files[f]) => s.files[f][i+1][1] = "nl"

\* Retained ring items that reached a file are in file order.
Pos(q, x) == CHOOSE i \in 1..Len(q) : q[i] = x
RingFollowsFile ==
    scen = "log" =>
        \A i, j \in 1..Len(s.ring) :
            i < j /\ s.ring[i].id \in Writers /\ s.ring[j].id \in Writers
                  /\ s.ring[i].id \in Range(s.out) /\ s.ring[j].id \in Range(s.out)
            => Pos(s.out, s.ring[i].id) < Pos(s.out, s.ring[j].id)

RingBounded ==
    scen = "log" =>
        /\ Len(s.ring) <= RingCap
        /\ \A i \in 1..Len(s.ring) : s.ring[i].seq = s.nextSeq - Len(s.ring) + i - 1

OneWriteNotice == scen = "log" => s.notices <= 1
OneReopenLinePerStreak == scen = "log" => s.streakLines <= 1
HandleKept == scen = "log" => s.handle # 0

\* Rotation.cfg checks this separately so it cannot mask later failures.
NoBlankLine ==
    scen = "log" => \A f \in 1..2 : s.files[f] # <<>> => s.files[f][1][1] # "nl"

(***************************************************************************)
(* Scenario "src": sources.rs SourceStats::record.                         *)
(* v and c are WS connections (accept is held), t is a TCP connection.     *)
(* PendingCap stands for 65,536 and StoreCap for 100,000.                  *)
(***************************************************************************)
PendingCap == 1
StoreCap == 2
Conns == {"v", "c", "t"}
ConnRank(x) == IF x = "v" THEN 1 ELSE IF x = "c" THEN 2 ELSE 3
Ev(n, c, k) == [at |-> n, conn |-> c, kind |-> k, via |-> "event"]
\* A held accept: counted with the client address when an event settles it,
\* with the socket peer address when the pending map overflows.
HeldEv(n, c, v) == [at |-> n, conn |-> c, kind |-> "attempt", via |-> v]

SrcInit ==
    s = [task |-> [c \in Conns |-> "new"], clock |-> 0, pending |-> {},
         flight |-> [c \in Conns |-> <<>>], store |-> <<>>,
         dropped |-> {}, before |-> 0]

\* First half of record(): read the clock, hold or settle under the lock.
Accept(c) ==
    /\ s.task[c] = "new" /\ s.flight[c] = <<>>
    /\ LET now == s.clock + 1
           st == [s EXCEPT !.clock = now, !.task[c] = "accepted"]
       IN IF c = "t"
          THEN s' = [st EXCEPT !.flight[c] = <<Ev(now, c, "attempt")>>]
          ELSE LET p == st.pending \cup {[conn |-> c, at |-> now]}
                   old == CHOOSE x \in p : \A y \in p : ConnRank(x.conn) <= ConnRank(y.conn)
               IN IF Cardinality(p) <= PendingCap THEN s' = [st EXCEPT !.pending = p]
                  ELSE s' = [st EXCEPT
                        !.pending = IF Break = "overflow_keeps_pending" THEN p ELSE p \ {old},
                        !.flight[c] = IF Break = "overflow_discards" THEN <<>>
                                      ELSE <<HeldEv(old.at, old.conn, "overflow")>>]

Held(c) == {x \in s.pending : x.conn = c}
Settled(c) == IF Held(c) = {} THEN <<>>
              ELSE <<HeldEv((CHOOSE x \in Held(c) : TRUE).at, c, "settled")>>

\* A rejected or aborted event settles the held accept and counts itself.
Finish(c) ==
    /\ s.task[c] = "accepted" /\ s.flight[c] = <<>>
    /\ LET now == s.clock + 1
       IN s' = [s EXCEPT !.clock = now, !.task[c] = "done",
                         !.pending = @ \ Held(c),
                         !.flight[c] = Settled(c) \o <<Ev(now, c, "rejected")>>]

\* session_started settles both sides of one session in one record() call.
Session ==
    /\ s.task["v"] = "accepted" /\ s.task["c"] = "accepted"
    /\ s.flight["v"] = <<>> /\ s.flight["c"] = <<>>
    /\ LET now == s.clock + 1
       IN s' = [s EXCEPT !.clock = now, !.task["v"] = "done", !.task["c"] = "done",
                         !.pending = @ \ (Held("v") \cup Held("c")),
                         !.flight["v"] = Settled("v") \o Settled("c")
                             \o <<Ev(now, "v", "session"), Ev(now, "c", "session")>>]

\* Store::insert for one event.
Insert(st, e) ==
    LET n == Len(st.store)
        idx == IF Break = "append_unsorted" THEN n
               ELSE Cardinality({i \in 1..n : st.store[i].at <= e.at})
        q == SubSeq(st.store, 1, idx) \o <<e>> \o SubSeq(st.store, idx + 1, n)
    IN IF Len(q) > StoreCap /\ Break # "no_store_cap"
       THEN [st EXCEPT !.store = Tail(q), !.dropped = @ \cup {Head(q)},
                       !.before = IF Break = "dropped_before_overwrite"
                                  THEN Head(q).at ELSE Max(@, Head(q).at)]
       ELSE [st EXCEPT !.store = q]

RECURSIVE InsertAll(_, _)
InsertAll(st, q) == IF q = <<>> THEN st ELSE InsertAll(Insert(st, Head(q)), Tail(q))

\* Second half of record(): lookups ran unlocked, then insert under the lock.
Flush(c) ==
    /\ s.flight[c] # <<>>
    /\ s' = InsertAll([s EXCEPT !.flight[c] = <<>>], s.flight[c])

SrcNext ==
    \/ \E c \in Conns : Accept(c) \/ Finish(c) \/ Flush(c)
    \/ Session

Kept == Range(s.store) \cup s.dropped \cup UNION {Range(s.flight[c]) : c \in Conns}
Attempts(c) == {e \in Kept : e.conn = c /\ e.kind = "attempt"}

AttemptOnce ==
    scen = "src" => \A c \in Conns : Cardinality(Attempts(c)) <= 1

AttemptNotLost ==
    scen = "src" =>
        \A c \in Conns : s.task[c] # "new" => Attempts(c) # {} \/ Held(c) # {}

StoreSorted ==
    scen = "src" => \A i \in 1..Len(s.store) - 1 : s.store[i].at <= s.store[i+1].at

StoreBounded == scen = "src" => Len(s.store) <= StoreCap

DroppedBeforeCovers ==
    scen = "src" => \A e \in s.dropped : e.at <= s.before

(***************************************************************************)
(* Scenario "closed": recent_closed::List::push with the metadata map of   *)
(* relay.rs, all under the registry lock. Wall end times may go backwards. *)
(***************************************************************************)
Sids == 1..3
ClosedInit ==
    \E r \in {0, 2} :
        s = [r |-> r, list |-> <<>>, meta |-> {}, done |-> {}, out |-> {}]

PushClosed(id, at) ==
    /\ id \notin s.done
    /\ LET n == Len(s.list)
           e == [id |-> id, at |-> at]
           idx == IF Break = "push_front" THEN 0
                  ELSE Cardinality({i \in 1..n : s.list[i].at > at})
           reject == s.r = 0 \/ (idx >= s.r /\ Break # "no_closed_evict")
           full == n = s.r /\ Break # "no_closed_evict"
           victim == IF Break = "evict_newest" THEN 1 ELSE n
           base == IF full
                   THEN SubSeq(s.list, 1, victim - 1) \o SubSeq(s.list, victim + 1, n)
                   ELSE s.list
           at_i == Min(idx, Len(base))
           q == SubSeq(base, 1, at_i) \o <<e>> \o SubSeq(base, at_i + 1, Len(base))
           gone == IF reject THEN {e} ELSE IF full THEN {s.list[victim]} ELSE {}
       IN s' = [s EXCEPT !.done = @ \cup {id},
                         !.list = IF reject THEN @ ELSE q,
                         !.out = @ \cup gone,
                         !.meta = (@ \cup {id}) \
                             (IF Break = "keep_evicted_metadata" THEN {}
                              ELSE {x.id : x \in gone})]

ClosedNext == \E id \in Sids, at \in 1..3 : PushClosed(id, at)

MetadataMatchesList == scen = "closed" => s.meta = {e.id : e \in Range(s.list)}
ClosedBounded == scen = "closed" => Len(s.list) <= s.r
ClosedNewestFirst ==
    scen = "closed" => \A i \in 1..Len(s.list) - 1 : s.list[i].at >= s.list[i+1].at
ClosedKeepsNewest ==
    scen = "closed" => \A x \in s.out, y \in Range(s.list) : x.at <= y.at

(***************************************************************************)
(* Scenario "ipdb": IpInfoService::read_keys with both keys on one path,   *)
(* driven by ReloadWatcher::refresh_ip_db. A and B are usable contents,    *)
(* bad is a content the loader rejects. The fingerprint is the content.    *)
(***************************************************************************)
Contents == {"A", "B", "bad"}
Good(x) == x \in {"A", "B"}
NoDb == "none"

IpInit ==
    \E d \in {"A", "bad"} :
        s = [disk |-> d, changes |-> 0, pc |-> "idle", probe |-> d, read |-> d,
             processed |-> d,
             slot |-> <<IF Good(d) THEN d ELSE NoDb, IF Good(d) THEN d ELSE NoDb>>,
             lastGood |-> IF Good(d) THEN d ELSE NoDb,
             fail |-> IF Good(d) THEN NoDb ELSE d,
             last |-> <<d, "startup">>, repeated |-> FALSE]

DiskChange ==
    /\ s.changes < 3
    /\ \E d \in Contents \ {s.disk} : s' = [s EXCEPT !.disk = d, !.changes = @ + 1]

\* db_fingerprints(): a probe without keeping the bytes.
Probe ==
    /\ s.pc = "idle" /\ s.disk # s.processed
    /\ s' = [s EXCEPT !.pc = "read", !.probe = s.disk]

\* loader.read(), outside the state lock. It can see newer content.
Read ==
    /\ s.pc = "read"
    /\ s' = [s EXCEPT !.pc = "settle", !.read = s.disk]

Done_(st) ==
    [st EXCEPT !.pc = "idle",
               !.processed = IF Break = "processed_from_probe" THEN st.probe ELSE st.read]

\* settle() for both keys and set_all, under the state lock; event after it.
Settle ==
    /\ s.pc = "settle"
    /\ LET x == s.read
           cur == s.lastGood
       IN IF Good(x)
          THEN IF x = cur /\ s.fail = NoDb THEN s' = Done_(s)
               ELSE LET st == [s EXCEPT !.lastGood = x, !.fail = NoDb,
                                        !.repeated = @ \/ s.last = <<x, "loaded">>,
                                        !.last = <<x, "loaded">>]
                    IN IF Break = "swap_one_by_one"
                       THEN s' = [st EXCEPT !.pc = "swap2", !.slot[1] = x]
                       ELSE s' = Done_([st EXCEPT !.slot = <<x, x>>])
          ELSE IF s.fail = x /\ Break # "no_failure_dedup" THEN s' = Done_(s)
               ELSE s' = Done_([s EXCEPT !.fail = x,
                           !.slot = IF Break = "clear_on_failure" THEN <<NoDb, NoDb>> ELSE @,
                           !.repeated = @ \/ s.last = <<x, "unavailable">>,
                           !.last = <<x, "unavailable">>])

Swap2 ==
    /\ s.pc = "swap2"
    /\ s' = Done_([s EXCEPT !.slot[2] = s.read])

IpNext == DiskChange \/ Probe \/ Read \/ Settle \/ Swap2

NoMixedPair == scen = "ipdb" => s.slot[1] = s.slot[2]
FailureKeepsPrevious ==
    (scen = "ipdb" /\ s.pc = "idle") => s.slot = <<s.lastGood, s.lastGood>>
ProcessedMeansApplied ==
    (scen = "ipdb" /\ s.pc = "idle" /\ s.processed = s.disk) =>
        IF Good(s.disk) THEN s.lastGood = s.disk /\ s.fail = NoDb ELSE s.fail = s.disk
NoRepeatedDbEvent == scen = "ipdb" => ~s.repeated

(***************************************************************************)
(* Scenario "hist": History::push and the sampler of serve.rs. Stride 2    *)
(* stands for 6, the capacities 3 and 2 for 360 and 1440. A point's tag v  *)
(* is the number of samples taken before it.                               *)
(***************************************************************************)
Stride == 2
HourCap == 3
DayCap == 2
Samples == 7

HistInit ==
    s = [n |-> 0, ready |-> FALSE, stop |-> FALSE,
         hour |-> <<>>, hourSeq |-> 0, day |-> <<>>, daySeq |-> 0]

RingAdd(q, p, cap) ==
    LET r == Append(q, p)
    IN IF Len(r) > cap /\ Break # "history_no_evict" THEN Tail(r) ELSE r

Sample(st) ==
    LET check == IF Break = "day_after_hour_push" THEN st.hourSeq + 1 ELSE st.hourSeq
        a == [st EXCEPT !.hour = RingAdd(@, [seq |-> st.hourSeq, v |-> st.n], HourCap),
                        !.hourSeq = @ + 1, !.n = @ + 1]
    IN IF check % Stride = 0
       THEN [a EXCEPT !.day = RingAdd(@, [seq |-> st.daySeq, v |-> st.n], DayCap),
                      !.daySeq = @ + 1]
       ELSE a

FirstPoint ==
    /\ s.n = 0 /\ ~s.ready
    /\ Break # "ready_before_sample"
    /\ s' = Sample(s)

Ready ==
    /\ ~s.ready /\ (s.n > 0 \/ Break = "ready_before_sample")
    /\ s' = [s EXCEPT !.ready = TRUE]

Tick ==
    /\ s.ready /\ ~s.stop /\ s.n < Samples
    /\ s' = Sample(s)

StopSampler ==
    /\ s.ready /\ ~s.stop
    /\ s' = [s EXCEPT !.stop = TRUE]

HistNext == FirstPoint \/ Ready \/ Tick \/ StopSampler

HistoryBounded == scen = "hist" => Len(s.hour) <= HourCap /\ Len(s.day) <= DayCap
DayFollowsStride ==
    scen = "hist" =>
        /\ s.daySeq = (s.hourSeq + Stride - 1) \div Stride
        /\ \A i \in 1..Len(s.day) : s.day[i].v = s.day[i].seq * Stride
ReadyHasPoint == scen = "hist" => (s.ready => s.hour # <<>>)

(***************************************************************************)
Init ==
    \/ scen = "log" /\ LogInit
    \/ scen = "src" /\ SrcInit
    \/ scen = "closed" /\ ClosedInit
    \/ scen = "ipdb" /\ IpInit
    \/ scen = "hist" /\ HistInit

Work ==
    /\ UNCHANGED scen
    /\ \/ scen = "log" /\ LogNext
       \/ scen = "src" /\ SrcNext
       \/ scen = "closed" /\ ClosedNext
       \/ scen = "ipdb" /\ IpNext
       \/ scen = "hist" /\ HistNext

\* Self loop only where no step of the scenario is possible.
Done == ~ENABLED Work /\ UNCHANGED vars

Next == Work \/ Done
=============================================================================
