---- MODULE Tray ----
EXTENDS Naturals, Sequences, FiniteSets

\* Model of crates/tray/src. Disjoint scenarios, chosen in Init:
\*   proc: single instance lock, startup order, loop exit (main.rs, single_instance.rs, ui.rs run, message_loop.rs)
\*   act:  menu clicks, pending gates, worker, replies, Run value, exit (ui.rs, worker.rs, rules.rs Pending, registry.rs)
\*   view: polling, service state to menu lines and enabled items (worker.rs refresh, rules.rs State, ui.rs Items)
\*
\* fault: drop_lock_early AtMostOneIcon
\* fault: stale_file_blocks RejectOnlyWhileHeld
\* fault: handler_after_icon HandlerBeforeIcon
\* fault: no_pending_gate OneIntentInFlight
\* fault: answer_any_snapshot ReenableOnlyAfterFreshRead
\* fault: accept_stale_failure FailureIsForLatestClick
\* fault: snapshot_clears_failure FailureKeptUntilNextClick
\* fault: keep_native_toggle CheckShowsObserved
\* fault: sign_in_toggles SignInAppliesIntent
\* fault: refresh_writes_run RunWrittenOnlyByClick
\* fault: exit_stops_service ExitSendsNothing
\* fault: skip_readyz RunningMeansReady
\* fault: stop_while_starting MenuFollowsState
\* fault: keep_old_config_line ConfigLineMatchesSnapshot
\* fault: failure_line_at_one ConfigLineAboveFailure

CONSTANT Break

VARIABLES scn, s
vars == <<scn, s>>

Procs == {1, 2}
MaxGen == 2

----
\* scenario proc

InitProc ==
    [pc |-> [p \in Procs |-> "off"], holder |-> 0, file |-> FALSE,
     icon |-> {}, handler |-> {}, badReject |-> FALSE]

Live(p) == s.pc[p] \notin {"off", "done", "second"}
To(p, x) == [s EXCEPT !.pc[p] = x]
Release(p) == IF s.holder = p THEN 0 ELSE s.holder

Launch(p) == s.pc[p] = "off" /\ s' = To(p, "lock")

\* single_instance::acquire: open(create) + try_lock. The file outlives every run.
Acquire(p) ==
    /\ s.pc[p] = "lock"
    /\ LET free == s.holder = 0 /\ ~(Break = "stale_file_blocks" /\ s.file)
       IN IF free
          THEN s' = [To(p, "items") EXCEPT !.file = TRUE,
                        !.holder = IF Break = "drop_lock_early" THEN 0 ELSE p]
          ELSE s' = [To(p, "second") EXCEPT !.file = TRUE,
                        !.badReject = s.badReject \/ s.holder = 0]

\* Items::new (menu only), then set_event_handler, then TrayIconBuilder::build.
MakeItems(p) == s.pc[p] = "items" /\ s' = To(p, "handler")

HandlerStep == IF Break = "handler_after_icon" THEN "build" ELSE "handler"
BuildStep == IF Break = "handler_after_icon" THEN "handler" ELSE "build"

SetHandler(p) ==
    /\ s.pc[p] = HandlerStep
    /\ s' = [To(p, IF Break = "handler_after_icon" THEN "spawn" ELSE "build")
                EXCEPT !.handler = @ \cup {p}]

Build(p) ==
    /\ s.pc[p] = BuildStep
    /\ s' = [To(p, IF Break = "handler_after_icon" THEN "build" ELSE "spawn")
                EXCEPT !.icon = @ \cup {p}]

\* worker::spawn + requests.send(Refresh), then message_loop::run
Spawn(p) == s.pc[p] = "spawn" /\ s' = To(p, "loop")

\* Exit item, WM_QUIT, MsgWaitForMultipleObjects failure, or a UI error from the callback
LeaveLoop(p) == s.pc[p] = "loop" /\ s' = To(p, "drop")

\* drop(tray) runs before main drops _instance
DropTray(p) == s.pc[p] = "drop" /\ s' = [To(p, "return") EXCEPT !.icon = @ \ {p}]

\* process end, normal return, startup error (`?`) or crash: the OS releases the handle lock
End(p) == /\ Live(p)
          /\ s' = [To(p, "done") EXCEPT !.holder = Release(p), !.icon = @ \ {p}]

ProcNext ==
    \E p \in Procs :
        \/ Launch(p) \/ Acquire(p) \/ MakeItems(p) \/ SetHandler(p)
        \/ Build(p) \/ Spawn(p) \/ LeaveLoop(p) \/ DropTray(p) \/ End(p)

ProcDone == \A p \in Procs : s.pc[p] \in {"done", "second"}

----
\* scenario act

\* ui.rs Items::set_enabled = Pending::gate over the last applied snapshot
ActMenu(st, psvc, psi) ==
    LET gsvc == psvc = 0 \/ Break = "no_pending_gate"
        gsi == psi = 0 \/ Break = "no_pending_gate"
    IN [start |-> st = "stopped" /\ gsvc,
        stop |-> st = "running" /\ gsvc,
        sign |-> gsi]

\* Groups bound the state space: "svc" = service items with outside service stops,
\* "sign" = sign-in item with outside Run edits, "mix" = both gates together.
Kinds(group) ==
    CASE group = "svc" -> {"start", "stop", "dash"}
      [] group = "sign" -> {"sign", "dash"}
      [] group = "mix" -> {"start", "sign", "dash"}

ActInit(group, svc, run) ==
    [group |-> group, svc |-> svc, run |-> run, env |-> IF group = "mix" THEN 0 ELSE 1,
     gen |-> 0, psvc |-> 0, psi |-> 0,
     inbox |-> <<>>, outbox |-> <<>>,
     wpc |-> "idle", cur |-> [k |-> "refresh", g |-> 0, want |-> FALSE],
     handled |-> 0, performed |-> 0, rsi |-> FALSE,
     ui |-> [st |-> "unknown", si |-> FALSE],
     check |-> FALSE, menu |-> ActMenu("unknown", 0, 0),
     fail |-> 0, delivered |-> 0,
     lastSvc |-> 0, lastSi |-> 0, appliedRead |-> 0,
     badIntent |-> FALSE, badRun |-> FALSE, exitSent |-> FALSE,
     exited |-> FALSE, ended |-> FALSE]

IsSvc(k) == k \in {"start", "stop"}

\* One menu choice and its handling in the callback. Events are drained before replies,
\* and the popup menu's modal loop keeps the callback from running while it is open.
Click(k) ==
    /\ ~s.exited /\ s.gen < MaxGen /\ k \in Kinds(s.group)
    /\ CASE k = "start" -> s.menu.start
         [] k = "stop" -> s.menu.stop
         [] k = "sign" -> s.menu.sign
         [] k = "dash" -> s.ui.st = "running"
    /\ LET g == s.gen + 1
           psvc == IF IsSvc(k) THEN g ELSE s.psvc
           psi == IF k = "sign" THEN g ELSE s.psi
       IN s' = [s EXCEPT !.gen = g, !.psvc = psvc, !.psi = psi,
                  !.menu = ActMenu(s.ui.st, psvc, psi),
                  !.fail = 0, !.delivered = 0,
                  !.check = IF k = "sign" /\ Break = "keep_native_toggle" THEN ~s.check ELSE s.ui.si,
                  !.lastSvc = IF IsSvc(k) THEN g ELSE @,
                  !.lastSi = IF k = "sign" THEN g ELSE @,
                  !.inbox = Append(@, [k |-> k, g |-> g, want |-> ~s.ui.si])]

\* Exit item: callback returns false, nothing is sent
ExitClick ==
    /\ ~s.exited
    /\ s' = [s EXCEPT !.exited = TRUE,
               !.exitSent = Break = "exit_stops_service",
               !.inbox = IF Break = "exit_stops_service"
                         THEN Append(@, [k |-> "stop", g |-> s.gen + 1, want |-> FALSE])
                         ELSE @]

ProcessEnd == s.exited /\ ~s.ended /\ s' = [s EXCEPT !.ended = TRUE]

\* recv_timeout returns a queued request
Receive ==
    /\ s.wpc = "idle" /\ s.inbox # <<>>
    /\ LET r == Head(s.inbox)
       IN s' = [s EXCEPT !.inbox = Tail(@), !.cur = r, !.handled = r.g, !.wpc = "perform"]

\* recv_timeout expiry (next_refresh). The outbox bound stands for the UI draining
\* every 100 ms against a 2 s period.
Tick ==
    /\ s.wpc = "idle" /\ s.inbox = <<>> /\ s.outbox = <<>>
    /\ s' = [s EXCEPT !.wpc = "reg"]

Perform ==
    /\ s.wpc = "perform"
    /\ LET k == s.cur.k
           done == [s EXCEPT !.wpc = "reg", !.performed = s.cur.g]
       IN \/ \* success
             /\ s' = CASE k = "start" ->
                           [done EXCEPT !.svc = IF s.svc = "stopped" THEN "starting" ELSE @]
                       [] k = "stop" -> [done EXCEPT !.svc = "stopped"]
                       [] k = "dash" -> done
                       [] k = "sign" ->
                           LET new == IF Break = "sign_in_toggles"
                                      THEN IF s.run = "mine" THEN "none" ELSE "mine"
                                      ELSE IF s.cur.want THEN "mine" ELSE "none"
                           IN [done EXCEPT !.run = new,
                                 !.badIntent = @ \/ ((new = "mine") # s.cur.want)]
          \/ \* Failure reply is sent before the refresh
             s' = [done EXCEPT !.outbox =
                      Append(@, [t |-> "fail", g |-> s.cur.g, st |-> "-", si |-> FALSE,
                                 h |-> 0, read |-> 0])]

\* refresh(): Run value first, then SCM
ReadRun ==
    /\ s.wpc = "reg"
    /\ s' = [s EXCEPT !.wpc = "scm",
               !.rsi = IF Break = "refresh_writes_run" THEN TRUE ELSE s.run = "mine",
               !.run = IF Break = "refresh_writes_run" THEN "mine" ELSE @,
               !.badRun = @ \/ Break = "refresh_writes_run"]

ReadScm ==
    /\ s.wpc = "scm"
    /\ s' = [s EXCEPT !.wpc = "idle",
               !.outbox = Append(@, [t |-> "snap", g |-> 0, st |-> s.svc, si |-> s.rsi,
                                     h |-> s.handled, read |-> s.performed])]

ApplyReply ==
    /\ ~s.exited /\ s.outbox # <<>>
    /\ LET m == Head(s.outbox)
       IN IF m.t = "snap"
          THEN LET any == Break = "answer_any_snapshot"
                   psvc == IF any \/ s.psvc <= m.h THEN 0 ELSE s.psvc
                   psi == IF any \/ s.psi <= m.h THEN 0 ELSE s.psi
               IN s' = [s EXCEPT !.outbox = Tail(@),
                          !.ui = [st |-> m.st, si |-> m.si],
                          !.psvc = psvc, !.psi = psi,
                          !.menu = ActMenu(m.st, psvc, psi),
                          !.check = m.si,
                          !.appliedRead = m.read,
                          !.fail = IF Break = "snapshot_clears_failure" THEN 0 ELSE @]
          ELSE IF m.g = s.gen \/ Break = "accept_stale_failure"
               THEN s' = [s EXCEPT !.outbox = Tail(@), !.fail = m.g,
                            !.delivered = IF m.g = s.gen THEN m.g ELSE @]
               ELSE s' = [s EXCEPT !.outbox = Tail(@)]

\* the service and the Run value also change outside the tray
ServiceRuns == s.svc = "starting" /\ s' = [s EXCEPT !.svc = "running"]
Outside ==
    /\ s.env > 0
    /\ \/ s.group = "svc" /\ s.svc # "stopped" /\ s' = [s EXCEPT !.svc = "stopped", !.env = @ - 1]
       \/ s.group = "sign" /\ s' = [s EXCEPT !.run = IF @ = "mine" THEN "none" ELSE "mine", !.env = @ - 1]

ActNext ==
    /\ ~s.ended
    /\ \/ \E k \in {"start", "stop", "sign", "dash"} : Click(k)
       \/ ExitClick \/ ProcessEnd \/ Receive \/ Tick \/ Perform \/ ReadRun \/ ReadScm
       \/ ApplyReply \/ ServiceRuns \/ Outside

----
\* scenario view

Services == {"missing", "stopped", "startp", "running", "stopp", "paused"}

\* rules.rs State::enabled (and Snapshot fields that survive a config error)
ViewMenu(st, err) ==
    [start |-> st = "Stopped",
     stop |-> st \in {"Running", "NotReady"} \/ (Break = "stop_while_starting" /\ st = "Starting"),
     dash |-> st = "Running" /\ ~err,
     log |-> st # "Missing" /\ st # "Unknown" /\ ~err,
     config |-> st # "Missing" /\ st # "Unknown"]

NoSnap == [st |-> "Unknown", err |-> FALSE, ok |-> FALSE]

InitView ==
    [svc |-> "stopped", cfg |-> "ok", ready |-> FALSE,
     wpc |-> "idle", seen |-> "stopped", bad |-> FALSE,
     out |-> <<>>, ui |-> NoSnap, lines |-> <<>>,
     menu |-> ViewMenu("Unknown", FALSE)]

WorldChange ==
    \/ \E x \in Services \ {s.svc} : s' = [s EXCEPT !.svc = x, !.ready = FALSE]
    \/ s' = [s EXCEPT !.cfg = IF @ = "ok" THEN "bad" ELSE "ok"]
    \/ s.svc = "running" /\ s' = [s EXCEPT !.ready = ~@]

\* SCM query and config read; handles are closed afterwards
Query ==
    /\ s.wpc = "idle" /\ s.out = <<>>
    /\ s' = [s EXCEPT !.wpc = "probe", !.seen = s.svc, !.bad = s.cfg = "bad"]

\* State::from_service after the optional /readyz probe
Probe ==
    /\ s.wpc = "probe"
    /\ LET err == s.seen # "missing" /\ s.bad
           ready == s.seen = "running" /\ ~s.bad /\ (s.ready \/ Break = "skip_readyz")
           st == CASE s.seen = "missing" -> "Missing"
                   [] s.seen = "stopped" -> "Stopped"
                   [] s.seen = "startp" -> "Starting"
                   [] s.seen = "stopp" -> "Stopping"
                   [] s.seen = "running" -> IF ready THEN "Running" ELSE "NotReady"
                   [] OTHER -> "Unknown"
       IN s' = [s EXCEPT !.wpc = "idle",
                  !.out = <<[st |-> st, err |-> err,
                             ok |-> s.seen = "running" /\ ~s.bad /\ s.ready]>>]

Has(q, x) == \E i \in 1..Len(q) : q[i] = x
Without(q, x) == SelectSeq(q, LAMBDA y : y # x)

\* Items::apply: remove the old config line, insert the new one right after the status line
ViewApply ==
    /\ s.out # <<>>
    /\ LET m == Head(s.out)
           base == IF Break = "keep_old_config_line" THEN s.lines ELSE Without(s.lines, "config")
           lines == IF m.err THEN <<"config">> \o base ELSE base
       IN s' = [s EXCEPT !.out = <<>>, !.ui = m, !.lines = lines,
                  !.menu = ViewMenu(m.st, m.err)]

\* Items::show_failure: clear, then insert at 1 + usize::from(config_error.is_some())
ShowFailure ==
    LET base == Without(s.lines, "failure")
        below == Has(base, "config") /\ Break # "failure_line_at_one"
    IN s' = [s EXCEPT !.lines =
              IF below THEN <<Head(base), "failure">> \o Tail(base)
              ELSE <<"failure">> \o base]

\* clear_failure on the next click
ClearFailure == Has(s.lines, "failure") /\ s' = [s EXCEPT !.lines = Without(@, "failure")]

ViewNext == WorldChange \/ Query \/ Probe \/ ViewApply \/ ShowFailure \/ ClearFailure

----
\* fault: split_inside_quotes QuotedToken
\* fault: accept_duplicate UniqueConfig
\* fault: accept_incomplete ProbeComplete
\* fault: read_default_path ReadOnlyResolvedConfig
\* fault: promote_missing_config ReadySnapshot
\* fault: promote_partial_line ReadySnapshot
ParseStep ==
    \/ s.done /\ UNCHANGED s
    \/ /\ ~s.done
       /\ \/ s' = [s EXCEPT !.done = TRUE]
          \/ s' = [s EXCEPT !.quoted = ~@]
          \/ s' = [s EXCEPT !.splitWrong = s.quoted /\ Break = "split_inside_quotes"]
          \/ UNCHANGED s
ConfigStep ==
    \/ s.checked /\ UNCHANGED s
    \/ /\ s.done /\ ~s.checked
       /\ s' = [s EXCEPT !.checked = TRUE, !.read = s.accepted \/ Break = "read_default_path"]
    \/ /\ ~s.done
       /\ \/ s' = [s EXCEPT !.done = TRUE, !.accepted = s.found /\ ~s.pending]
          \/ s' = [s EXCEPT !.done = TRUE]
          \/ ~s.pending /\ s' = [s EXCEPT !.pending = TRUE]
          \/ s' = [s EXCEPT !.pending = FALSE, !.found = TRUE, !.duplicate = s.found,
                            !.done = s.found /\ Break # "accept_duplicate"]
\* refresh: an unsuccessful read or non-running service skips the HTTP request.
\* After the probe, construct one snapshot from this same set of observations.
ProbeStep ==
    \/ s.published /\ UNCHANGED s
    \/ /\ s.done /\ ~s.published
       /\ s' = [s EXCEPT !.published = TRUE,
                         !.running = (s.scm /\ s.config /\ s.ok)
                           \/ (Break = "promote_missing_config" /\ s.scm /\ ~s.config)
                           \/ (Break = "promote_partial_line" /\ s.scm /\ s.config
                               /\ s.left = 0 /\ s.valid /\ ~s.lf)]
    \/ /\ ~s.done
       /\ \/ s' = [s EXCEPT !.done = TRUE]
          \/ s.left > 0 /\ s' = [s EXCEPT !.left = @ - 1]
          \/ /\ s.left = 0
             /\ \/ s' = [s EXCEPT !.done = TRUE, !.lf = TRUE, !.ok = s.valid]
                \/ s' = [s EXCEPT !.done = TRUE, !.ok = s.valid /\ Break = "accept_incomplete"]
                \/ s.n < 2 /\ s' = [s EXCEPT !.n = @ + 1]

Init ==
    \/ scn = "quote" /\ s = [quoted |-> FALSE, splitWrong |-> FALSE, done |-> FALSE]
    \/ scn = "args" /\ s = [found |-> FALSE, pending |-> FALSE, duplicate |-> FALSE,
                             done |-> FALSE, accepted |-> FALSE, checked |-> FALSE, read |-> FALSE]
    \/ /\ scn = "probe"
       /\ \E v, scm, config \in BOOLEAN :
            s = [left |-> 2, n |-> 0, valid |-> v, lf |-> FALSE, ok |-> FALSE,
                 scm |-> scm, config |-> config, done |-> ~(scm /\ config),
                 running |-> FALSE, published |-> FALSE]
    \/ scn = "proc" /\ s = InitProc
    \/ /\ scn = "act"
       /\ \/ \E svc \in {"stopped", "running"} : s = ActInit("svc", svc, "none")
          \/ \E run \in {"none", "mine"} : s = ActInit("sign", "running", run)
          \/ s = ActInit("mix", "stopped", "none")
    \/ scn = "view" /\ s = InitView

Done ==
    /\ \/ scn = "proc" /\ ProcDone
       \/ scn = "act" /\ s.ended
    /\ UNCHANGED vars

Next ==
    \/ scn = "quote" /\ ParseStep /\ UNCHANGED scn
    \/ scn = "args" /\ ConfigStep /\ UNCHANGED scn
    \/ scn = "probe" /\ ProbeStep /\ UNCHANGED scn
    \/ scn = "proc" /\ ProcNext /\ UNCHANGED scn
    \/ scn = "act" /\ ActNext /\ UNCHANGED scn
    \/ scn = "view" /\ ViewNext /\ UNCHANGED scn
    \/ Done

----
Count(q, x) == Cardinality({i \in 1..Len(q) : q[i] = x})

QuotedToken == scn = "quote" => ~s.splitWrong
UniqueConfig == scn = "args" /\ s.accepted => ~s.duplicate
ProbeComplete == scn = "probe" /\ s.ok => s.lf /\ s.valid /\ s.left = 0
ReadOnlyResolvedConfig == scn = "args" /\ s.checked => s.read = s.accepted
ReadySnapshot ==
    scn = "probe" /\ s.published =>
        s.running = (s.scm /\ s.config /\ s.left = 0 /\ s.lf /\ s.valid)

AtMostOneIcon == scn = "proc" => Cardinality(s.icon) <= 1
RejectOnlyWhileHeld == scn = "proc" => ~s.badReject
HandlerBeforeIcon == scn = "proc" => s.icon \subseteq s.handler

InFlight(kinds) ==
    Cardinality({i \in 1..Len(s.inbox) : s.inbox[i].k \in kinds})
    + IF s.wpc = "perform" /\ s.cur.k \in kinds THEN 1 ELSE 0

OneIntentInFlight ==
    (scn = "act" /\ ~s.exited) => InFlight({"start", "stop"}) <= 1 /\ InFlight({"sign"}) <= 1
ReenableOnlyAfterFreshRead ==
    scn = "act" =>
        /\ s.psvc = 0 => s.appliedRead >= s.lastSvc
        /\ s.psi = 0 => s.appliedRead >= s.lastSi
FailureIsForLatestClick == scn = "act" => s.fail \in {0, s.gen}
FailureKeptUntilNextClick == scn = "act" => (s.delivered # 0 => s.fail = s.delivered)
CheckShowsObserved == scn = "act" => s.check = s.ui.si
SignInAppliesIntent == scn = "act" => ~s.badIntent
RunWrittenOnlyByClick == scn = "act" => ~s.badRun
ExitSendsNothing == scn = "act" => ~s.exitSent

RunningMeansReady == (scn = "view" /\ s.ui.st = "Running") => s.ui.ok
MenuFollowsState ==
    scn = "view" =>
        /\ s.menu.start = (s.ui.st = "Stopped")
        /\ s.menu.stop = (s.ui.st \in {"Running", "NotReady"})
        /\ s.menu.dash = (s.ui.st = "Running" /\ ~s.ui.err)
ConfigLineMatchesSnapshot ==
    scn = "view" => Count(s.lines, "config") = IF s.ui.err THEN 1 ELSE 0
ConfigLineAboveFailure ==
    (scn = "view" /\ Has(s.lines, "config") /\ Has(s.lines, "failure"))
        => Head(s.lines) = "config"
====
