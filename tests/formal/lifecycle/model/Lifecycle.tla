------------------------------ MODULE Lifecycle ------------------------------
\* Server lifecycle of vnc-relay. Disjoint scenarios, chosen in Init:
\*   serve     src/serve.rs start + listen_until_shutdown, LifecycleService,
\*             RelayService::begin_shutdown/drive_shutdown, SCM status
\*   sup       SupervisedListener + retry of the accept loops
\*   budget    ConnectionBudget/Permit, net.rs admit, AdmittingListener
\*   install   src/service.rs install_with
\*   uninstall Scm::uninstall
\*
\* Break = "none" is the current code. Each fault below breaks one rule.
\* fault: service_allows_stdout ServiceNeedsLogFile
\* fault: partial_bind ReadyNeedsAll
\* fault: leave_status_task ExitReleases
\* fault: mark_ready_store StopNeverUndone
\* fault: no_revoke FatalRevokesReady
\* fault: ignore_early_request NoReadyAfterEarlyRequest
\* fault: spawn_despite_early EarlyRequestNoRelay
\* fault: scm_running_unconditional ScmRunningOnlyReady
\* fault: exit_by_channel ExitMatchesFirstCause
\* fault: stop_is_second ForceHasCause
\* fault: shutdown_waits_for_grace ServiceControlOrder
\* fault: ignore_shutdown_in_grace ServiceControlOrder
\* fault: zero_on_first_stop ServiceControlOrder
\* fault: unbiased_stop NoAcceptAfterStop
\* fault: abort_admin_early AdminOutlivesRelay
\* fault: no_reload_close StoppedIsClean
\* fault: retry_is_fatal OnlyFatalReports
\* fault: last_failure_wins FirstFailureKept
\* fault: split_acquire WithinLimit
\* fault: leak_permit PermitBalance
\* fault: budget_before_allow DeniedNeverTakes
\* fault: share_budget AdminOwnBudget
\* fault: create_before_check CheckBeforeCreate
\* fault: no_rollback InstallAtomic
\* fault: skip_stopped_check DeleteOnlySeenStopped
EXTENDS Naturals, Sequences, FiniteSets

CONSTANT Break
VARIABLE s

All == {"status", "mgmt", "relay"}
Conns == {1, 2, 3}          \* relay connections of the budget scenario; 3 is a denied source
Admins == {1, 2}            \* status/management connections
Lsn == {"status", "tcp"}    \* two supervised listeners

Serve(host, stdout, zero) ==
  [scn |-> "serve", pc |-> "cfg", host |-> host, stdout |-> stdout, zero |-> zero,
   bound |-> {}, bindFail |-> FALSE, tlsBad |-> FALSE, adminUp |-> FALSE,
   life |-> "starting", stopBegan |-> FALSE, failed |-> FALSE,
   pend |-> <<>>, sent |-> 0, early |-> "none", readyLogged |-> FALSE,
   scm |-> IF host = "svc" THEN "startpending" ELSE "none", badRun |-> FALSE,
   entries |-> FALSE, acceptStop |-> FALSE, lateAccept |-> FALSE, conn |-> "none",
   req |-> "none", second |-> FALSE, exit |-> "none", relay |-> "running", cause |-> "none",
   secondClose |-> FALSE,
   reloadClosed |-> FALSE, stopped |-> FALSE]

Sup == [scn |-> "sup", pc |-> "run", l |-> [x \in Lsn |-> "accepting"], stop |-> FALSE,
        retries |-> 0, first |-> "none", report |-> "none", badReport |-> FALSE]

Budget == [scn |-> "budget", pc |-> "run", lim |-> 2, lowered |-> FALSE, used |-> 0,
           c |-> [x \in Conns |-> "new"], aused |-> 0, a |-> [x \in Admins |-> "new"],
           over |-> FALSE, deniedTook |-> FALSE, adminWrong |-> FALSE]

Install == [scn |-> "install", pc |-> "exists", reg |-> "none", precheckFailed |-> FALSE,
            deleteFailed |-> FALSE]

Uninstall == [scn |-> "uninstall", pc |-> "query", running |-> FALSE, seenStopped |-> FALSE,
              deleted |-> FALSE]

Init == s \in {Serve(h, o, z) : h \in {"term", "svc"}, o \in BOOLEAN, z \in BOOLEAN}
              \cup {Sup, Budget, Install, Uninstall,
                    [scn |-> "ticker", pc |-> "starting", checkpoint |-> 1],
                    [scn |-> "waiting", pc |-> "run", ids |-> {}, places |-> 0, limit |-> 2],
                    [scn |-> "id", pc |-> "run", nextId |-> 1, issued |-> {}, calls |-> 0]}

-----------------------------------------------------------------------------
\* serve

Is(p) == s.scn = "serve" /\ s.pc = p
Fail(r, code) == [r EXCEPT !.pc = "ret", !.exit = code]
\* LifecycleService::begin_stop: CAS from Starting|Ready only.
Stop(r, how) == [r EXCEPT !.life = IF @ \in {"starting", "ready"} THEN how ELSE @,
                          !.stopBegan = TRUE]
\* RelayRuntime::force_locked
Force(r, why) == IF r.relay = "force" THEN r ELSE [r EXCEPT !.relay = "force", !.cause = why]
\* RelayService::begin_shutdown with trigger Requested / FatalError (one mutex section)
Begin(r, zero, fatal) ==
  CASE r.relay = "running" ->
         IF zero THEN Force([r EXCEPT !.relay = "grace"], "zero") ELSE [r EXCEPT !.relay = "grace"]
    [] r.relay = "grace" -> IF fatal THEN r ELSE Force(r, "second")
    [] OTHER -> r

\* Stages 1-3 and the pre-bind part of stage 4.
Config ==
  /\ Is("cfg")
  /\ \/ IF s.host = "svc" /\ s.stdout /\ Break # "service_allows_stdout"
        THEN s' = Fail(s, "config")
        ELSE s' = [s EXCEPT !.pc = "acct"]
     \/ s' = Fail(s, "config")          \* invalid config or log file open failure
Accounts == Is("acct") /\ (s' = Fail(s, "accounts") \/ s' = [s EXCEPT !.pc = "watch"])
Watch == Is("watch") /\ (s' = Fail(s, "runtime") \/ s' = [s EXCEPT !.pc = "prep"])
\* dummy hash, tokio runtime, ShutdownSignal::register, startup keys
Prepare == Is("prep") /\ (s' = Fail(s, "runtime") \/ s' = [s EXCEPT !.pc = "tls"])
\* TLS identities, ticket keys, reload service, watcher baselines
Tls == /\ Is("tls")
       /\ \/ s' = [s EXCEPT !.pc = "bindS"]
          \/ s' = Fail(s, "config")
          \/ Break = "partial_bind" /\ s' = [s EXCEPT !.pc = "bindS", !.tlsBad = TRUE]

BindOne(p, next, name) ==
  /\ Is(p)
  /\ \/ s' = [s EXCEPT !.pc = next, !.bound = @ \cup {name},
                       !.adminUp = @ \/ name = "status"]
     \/ s' = [s EXCEPT !.pc = next, !.bindFail = TRUE]
\* Failure path: drop listeners, stop_task(status), stop and join the watcher.
BindCheck ==
  /\ Is("bindChk")
  /\ IF s.bindFail /\ Break # "partial_bind"
     THEN s' = [Fail(s, "listener") EXCEPT
                  !.bound = IF Break = "leave_status_task" THEN @ ELSE {},
                  !.adminUp = IF Break = "leave_status_task" THEN @ ELSE FALSE]
     ELSE s' = [s EXCEPT !.pc = "announce"]

\* Windows signal poll gives console close priority; SCM controls are FIFO.
Pick == IF s.host = "term" /\ \E i \in DOMAIN s.pend : s.pend[i] = "close"
        THEN "close" ELSE Head(s.pend)
Without(x) == LET i == CHOOSE i \in DOMAIN s.pend : s.pend[i] = x
              IN SubSeq(s.pend, 1, i - 1) \o SubSeq(s.pend, i + 1, Len(s.pend))

\* announce_ready: poll once for a delivered request
Announce ==
  /\ Is("announce")
  /\ IF s.pend # <<>>
     THEN LET t == [s EXCEPT !.pc = "log", !.early = Pick, !.pend = Without(Pick)]
          IN s' = IF Break = "ignore_early_request" THEN t ELSE Stop(t, "shutting")
     ELSE s' = [s EXCEPT !.pc = "log"]
LogReady ==
  /\ Is("log")
  /\ IF s.life = "starting"
     THEN s' = [s EXCEPT !.pc = "mark", !.readyLogged = TRUE]
     ELSE s' = [s EXCEPT !.pc = "scmReady"]
MarkReady ==
  /\ Is("mark")
  /\ s' = [s EXCEPT !.pc = "scmReady",
                    !.life = IF @ = "starting" \/ Break = "mark_ready_store" THEN "ready" ELSE @]
ScmReady ==
  /\ Is("scmReady")
  /\ IF s.host = "svc" /\ (s.life = "ready" \/ Break = "scm_running_unconditional")
     THEN s' = [s EXCEPT !.pc = "spawn", !.scm = "running", !.badRun = s.life # "ready"]
     ELSE s' = [s EXCEPT !.pc = "spawn"]
Spawn ==
  /\ Is("spawn")
  /\ s' = [s EXCEPT !.pc = "wait",
                    !.entries = s.early = "none" \/ Break = "spawn_despite_early"]

\* wait_for_shutdown (biased: request before listener failure), then
\* watch_stop and status.stopping()
Stopping(r) == [r EXCEPT !.pc = "arb1", !.scm = IF r.host = "svc" THEN "stoppending" ELSE @]
Wait ==
  /\ Is("wait")
  /\ IF s.early # "none" THEN s' = Stopping([s EXCEPT !.req = s.early])
     ELSE IF s.pend # <<>>
          THEN s' = Stopping([s EXCEPT !.req = Pick, !.pend = Without(Pick)])
          ELSE s.failed /\ s' = Stopping([s EXCEPT !.req = "fail"])
\* begin_process_shutdown: lifecycle transition ...
Arbitrate1 ==
  /\ Is("arb1")
  /\ IF s.req = "fail"
     THEN s' = [Stop(s, "failed") EXCEPT !.pc = "rel", !.exit = "runtime"]
     ELSE s' = [Stop(s, "shutting") EXCEPT !.pc = "arb2"]
\* ... then the separate read of the failure channel
Arbitrate2 ==
  /\ Is("arb2")
  /\ IF s.failed /\ (s.life = "failed" \/ Break = "exit_by_channel")
     THEN s' = [s EXCEPT !.pc = "rel", !.exit = "runtime", !.second = TRUE]
     ELSE s' = [s EXCEPT !.pc = "rel", !.exit = "ok"]
Request ==
  /\ Is("rel")
  /\ LET zero == s.zero \/ (Break = "zero_on_first_stop" /\ s.host = "svc" /\ s.req = "int")
     IN s' = [Begin(s, zero, s.exit = "runtime") EXCEPT !.pc = "rel2"]
RequestAgain ==
  /\ Is("rel2")
  /\ LET t == [s EXCEPT !.pc = "stopAccept"]
     IN s' = IF s.second THEN Force(t, "second")
             ELSE IF s.req = "close" /\ Break # "shutdown_waits_for_grace" THEN Force(t, "close")
             ELSE IF Break = "stop_is_second" /\ s.req = "int" THEN Force(t, "first")
             ELSE t
StopAccept ==
  /\ Is("stopAccept")
  /\ s' = [s EXCEPT !.pc = "drain", !.acceptStop = TRUE,
                    !.adminUp = IF Break = "abort_admin_early" THEN FALSE ELSE @]
\* finish_relay_shutdown: join entry points ...
Drained ==
  /\ Is("drain")
  /\ s.conn # "held"
  /\ s' = [s EXCEPT !.pc = "abortAdmin"]
\* ... or a further request forces
SecondRequest ==
  /\ Is("drain") /\ s.pend # <<>>
  /\ LET close == s.host = "svc" /\ Pick = "close"
         taken == [s EXCEPT !.pend = Without(Pick), !.secondClose = close]
     IN s' = IF close /\ Break = "ignore_shutdown_in_grace" THEN taken ELSE Force(taken, "second")
AbortAdmin == Is("abortAdmin") /\ s' = [s EXCEPT !.pc = "close", !.adminUp = FALSE, !.bound = {}]
CloseReload == Is("close") /\ s' = [s EXCEPT !.pc = "stopped", !.reloadClosed = Break # "no_reload_close"]
ServerStopped == Is("stopped") /\ s' = [s EXCEPT !.pc = "ret", !.stopped = TRUE]
\* StatusReporter::stopped(code) / process exit
Return == Is("ret") /\ s' = [s EXCEPT !.pc = "done",
                                     !.scm = IF s.host = "svc" THEN "stopped" ELSE @]

\* environment
Listening == s.scn = "serve" /\ s.pc \in {"bindS", "bindM", "bindO", "bindChk", "announce",
                "log", "mark", "scmReady", "spawn", "wait", "arb1", "arb2", "rel", "rel2",
                "stopAccept", "drain"}
\* Signals are registered before the TLS stage. The SCM sends only accepted controls.
Signal ==
  /\ Listening /\ s.sent < 2
  /\ \E x \in {"int", "close"} :
       /\ s.host = "svc" => IF x = "int" THEN s.scm = "running"
                            ELSE s.scm \in {"running", "stoppending"}
       /\ s' = [s EXCEPT !.pend = Append(@, x), !.sent = @ + 1]
\* SupervisedListener::accept: revoke and report under the channel lock
ListenerFails ==
  /\ Listening /\ s.adminUp /\ ~s.failed
  /\ s' = IF Break = "no_revoke" THEN [s EXCEPT !.failed = TRUE]
          ELSE [Stop(s, "failed") EXCEPT !.failed = TRUE]
\* drive_shutdown deadline
GraceTimer ==
  /\ Listening /\ s.relay = "grace"
  /\ s' = Force(s, "timer")
ConnAccept ==
  /\ s.scn = "serve" /\ s.entries /\ s.conn = "none" /\ s.pc # "done"
  /\ ~s.acceptStop \/ Break = "unbiased_stop"
  /\ s' = [s EXCEPT !.conn = "held", !.lateAccept = s.acceptStop]
ConnEnd ==
  /\ s.scn = "serve" /\ s.conn = "held"
  /\ s' = [s EXCEPT !.conn = "done"]

ServeNext ==
  \/ Config \/ Accounts \/ Watch \/ Prepare \/ Tls
  \/ BindOne("bindS", "bindM", "status") \/ BindOne("bindM", "bindO", "mgmt")
  \/ BindOne("bindO", "bindChk", "relay") \/ BindCheck
  \/ Announce \/ LogReady \/ MarkReady \/ ScmReady \/ Spawn
  \/ Wait \/ Arbitrate1 \/ Arbitrate2 \/ Request \/ RequestAgain \/ StopAccept
  \/ Drained \/ SecondRequest \/ AbortAdmin \/ CloseReload \/ ServerStopped \/ Return
  \/ Signal \/ ListenerFails \/ GraceTimer \/ ConnAccept \/ ConnEnd

-----------------------------------------------------------------------------
\* sup: accept errors and retry

Report(r, x) ==
  [r EXCEPT !.l[x] = "closed",
            !.first = IF @ = "none" THEN x ELSE @,
            !.report = IF @ = "none" \/ Break = "last_failure_wins" THEN x ELSE @]
SupNext ==
  /\ s.scn = "sup" /\ s.pc = "run"
  /\ \/ \E x \in Lsn :
          \/ /\ s.l[x] = "accepting" /\ s.retries < 2          \* retryable error
             /\ s' = IF Break = "retry_is_fatal"
                     THEN [Report(s, x) EXCEPT !.retries = @ + 1, !.badReport = TRUE]
                     ELSE [s EXCEPT !.retries = @ + 1, !.l[x] = "retry"]
          \/ s.l[x] = "accepting" /\ s' = Report(s, x)          \* fatal error
          \/ s.l[x] = "retry" /\ ~s.stop /\ s' = [s EXCEPT !.l[x] = "accepting"]  \* 100 ms
          \/ s.stop /\ s.l[x] # "closed" /\ s' = [s EXCEPT !.l[x] = "closed"]
     \/ ~s.stop /\ s' = [s EXCEPT !.stop = TRUE]
     \/ (\A x \in Lsn : s.l[x] = "closed") /\ s' = [s EXCEPT !.pc = "done"]

-----------------------------------------------------------------------------
\* budget: each try_acquire is one atomic try_update; drop is one fetch_sub

Take(r, x) == [r EXCEPT !.c[x] = "held", !.used = @ + 1, !.over = @ \/ r.used + 1 > r.lim]
Release(r, x) == [r EXCEPT !.c[x] = "done", !.used = @ - 1]
BudgetNext ==
  /\ s.scn = "budget" /\ s.pc = "run"
  /\ \/ \E x \in {1, 2} :
          \/ /\ s.c[x] = "new" /\ Break # "split_acquire"
             /\ s' = IF s.used < s.lim THEN Take(s, x) ELSE [s EXCEPT !.c[x] = "done"]
          \/ /\ s.c[x] = "new" /\ Break = "split_acquire"
             /\ s' = [s EXCEPT !.c[x] = IF s.used < s.lim THEN "checked" ELSE "done"]
          \/ s.c[x] = "checked" /\ s' = Take(s, x)
          \/ s.c[x] = "held" /\ s' = Release(s, x)              \* connection ends
          \/ /\ s.c[x] = "held"                                 \* keepalive setup fails
             /\ s' = IF Break = "leak_permit" THEN [s EXCEPT !.c[x] = "done"] ELSE Release(s, x)
     \/ /\ s.c[3] = "new"                                       \* denied source
        /\ s' = IF Break = "budget_before_allow" /\ s.used < s.lim
                THEN [Take(s, 3) EXCEPT !.deniedTook = TRUE]
                ELSE [s EXCEPT !.c[3] = "done"]
     \/ s.c[3] = "held" /\ s' = Release(s, 3)
     \/ ~s.lowered /\ s' = [s EXCEPT !.lowered = TRUE, !.lim = 1]   \* hot reload
     \/ \E y \in Admins :                                       \* AdmittingListener, Lm = 1
          \/ /\ s.a[y] = "new"
             /\ LET full == IF Break = "share_budget" THEN s.used >= s.lim ELSE s.aused >= 1
                IN s' = IF full THEN [s EXCEPT !.a[y] = "done", !.adminWrong = @ \/ s.aused < 1]
                        ELSE [s EXCEPT !.a[y] = "held", !.aused = @ + 1]
          \/ s.a[y] = "held" /\ s' = [s EXCEPT !.a[y] = "done", !.aused = @ - 1]
     \/ /\ \A x \in Conns : s.c[x] = "done"
        /\ \A y \in Admins : s.a[y] = "done"
        /\ s' = [s EXCEPT !.pc = "done"]

-----------------------------------------------------------------------------
\* service install / uninstall

InstallNext ==
  /\ s.scn = "install"
  /\ \/ /\ s.pc = "exists"                       \* steps 2 and 3
        /\ \/ s' = [s EXCEPT !.pc = IF Break = "create_before_check" THEN "create" ELSE "check"]
           \/ s' = [s EXCEPT !.pc = "done", !.precheckFailed = TRUE]
     \/ /\ s.pc = "check"                        \* step 4
        /\ \/ s' = [s EXCEPT !.pc = IF s.reg = "none" THEN "create" ELSE "configure"]
           \/ s' = [s EXCEPT !.pc = "done", !.precheckFailed = TRUE]
     \/ /\ s.pc = "create"                       \* step 5
        /\ \/ s' = [s EXCEPT !.pc = IF Break = "create_before_check" THEN "check" ELSE "configure",
                             !.reg = "partial"]
           \/ s' = [s EXCEPT !.pc = "done"]
     \/ /\ s.pc = "configure"                    \* steps 5b and 6
        /\ \/ s' = [s EXCEPT !.pc = "done", !.reg = "full"]
           \/ s' = [s EXCEPT !.pc = IF Break = "no_rollback" THEN "done" ELSE "undo"]
     \/ /\ s.pc = "undo"
        /\ \/ s' = [s EXCEPT !.pc = "done", !.reg = "none"]
           \/ s' = [s EXCEPT !.pc = "done", !.deleteFailed = TRUE]

UninstallNext ==
  /\ s.scn = "uninstall"
  /\ \/ /\ s.pc # "done" /\ ~s.running            \* someone starts the service
        /\ s' = [s EXCEPT !.running = TRUE]
     \/ /\ s.pc = "query"                         \* query_status
        /\ IF s.running /\ Break # "skip_stopped_check"
           THEN s' = [s EXCEPT !.pc = "done"]
           ELSE s' = [s EXCEPT !.pc = "delete", !.seenStopped = ~s.running]
     \/ s.pc = "delete" /\ s' = [s EXCEPT !.pc = "done", !.deleted = TRUE]

-----------------------------------------------------------------------------
Done == s.pc = "done" /\ UNCHANGED s

\* fault: keep_checkpoint CheckpointState
Ticker ==
    /\ s.scn = "ticker" /\ s.pc # "done"
    /\ \/ /\ s.pc \in {"starting", "stopping"}
          /\ s' = [s EXCEPT !.checkpoint = IF @ < 2 THEN @ + 1 ELSE @]
       \/ /\ s.pc = "starting"
          /\ s' = [s EXCEPT !.pc = "running", !.checkpoint = IF Break = "keep_checkpoint" THEN @ ELSE 0]
       \/ s.pc = "running" /\ s' = [s EXCEPT !.pc = "stopping", !.checkpoint = 1]
       \/ s' = [s EXCEPT !.pc = "done", !.checkpoint = 0]
CheckpointState == s.scn = "ticker" => (s.checkpoint > 0) = (s.pc \in {"starting", "stopping"})

\* fault: miss_return WaitingBalance
Waiting ==
    /\ s.scn = "waiting"
    /\ \/ s.limit = 2 /\ s' = [s EXCEPT !.limit = 1]
       \/ \E id \in {1,2} \ s.ids :
            /\ Cardinality(s.ids) < s.limit
            /\ s' = [s EXCEPT !.ids = @ \cup {id}, !.places = @ + 1]
       \/ \E id \in s.ids :
            s' = [s EXCEPT !.ids = @ \ {id}, !.places = IF Break = "miss_return" THEN @ ELSE @ - 1]
WaitingBalance == s.scn = "waiting" => Cardinality(s.ids) = s.places

\* fault: id_not_advanced DistinctConnections
Issue ==
    /\ s.scn = "id" /\ s.pc = "run"
    /\ s' = [s EXCEPT !.calls = @ + 1, !.issued = @ \cup {s.nextId},
                      !.nextId = IF Break = "id_not_advanced" THEN @ ELSE @ + 1,
                      !.pc = IF s.calls = 2 THEN "done" ELSE @]
DistinctConnections == s.scn = "id" => Cardinality(s.issued) = s.calls

Next == ServeNext \/ SupNext \/ BudgetNext \/ InstallNext \/ UninstallNext \/ Ticker \/ Waiting \/ Issue \/ Done

Spec == Init /\ [][Next]_s

-----------------------------------------------------------------------------
\* invariants
Sv == s.scn = "serve"
ServiceNeedsLogFile == Sv /\ s.host = "svc" /\ s.stdout => s.pc \in {"cfg", "ret", "done"}
ReadyNeedsAll == Sv /\ s.pc = "wait" /\ s.readyLogged => s.bound = All /\ ~s.tlsBad
ExitReleases == Sv /\ s.pc = "done" /\ ~s.stopped => s.bound = {} /\ ~s.adminUp
StopNeverUndone == Sv /\ s.stopBegan => s.life # "ready"
FatalRevokesReady == Sv /\ s.failed => s.life \notin {"starting", "ready"}
NoReadyAfterEarlyRequest == Sv /\ s.early # "none" => ~s.readyLogged
EarlyRequestNoRelay == Sv /\ s.early # "none" => s.conn = "none"
ScmRunningOnlyReady == Sv => ~s.badRun
\* The first lifecycle transition decides the exit code.
ExitMatchesFirstCause == Sv /\ s.stopped => (s.exit = "runtime" <=> s.life = "failed")
ForceHasCause == Sv /\ s.relay = "force" => s.cause \in {"zero", "timer", "second", "close"}
ServiceControlOrder ==
  Sv /\ s.host = "svc" =>
    /\ s.req = "int" /\ ~s.zero /\ s.pc = "rel2" => s.relay = "grace" \/ s.cause = "timer"
    /\ s.req = "close" /\ s.pc = "stopAccept" => s.relay = "force"
    /\ s.secondClose => s.relay = "force"
NoAcceptAfterStop == Sv => ~s.lateAccept
AdminOutlivesRelay == Sv /\ s.conn = "held" => s.adminUp
StoppedIsClean == Sv /\ s.stopped => /\ s.conn # "held"
                                    /\ s.reloadClosed /\ ~s.adminUp /\ s.relay # "running"
OnlyFatalReports == s.scn = "sup" => ~s.badReport
FirstFailureKept == s.scn = "sup" => s.report = s.first
WithinLimit == s.scn = "budget" => ~s.over
PermitBalance == s.scn = "budget" =>
                   /\ s.used = Cardinality({x \in Conns : s.c[x] = "held"})
                   /\ s.aused = Cardinality({y \in Admins : s.a[y] = "held"})
DeniedNeverTakes == s.scn = "budget" => ~s.deniedTook
AdminOwnBudget == s.scn = "budget" => ~s.adminWrong
CheckBeforeCreate == s.scn = "install" /\ s.precheckFailed => s.reg = "none"
InstallAtomic == s.scn = "install" /\ s.pc = "done" /\ s.reg = "partial" => s.deleteFailed
DeleteOnlySeenStopped == s.scn = "uninstall" /\ s.deleted => s.seenStopped
=============================================================================
