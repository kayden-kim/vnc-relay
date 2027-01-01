----------------------------- MODULE Dashboard -----------------------------
(***************************************************************************)
(* The state machines of the dashboard app (web/dashboard/app), the        *)
(* sign-in page (web/dashboard/login), and the preview page.               *)
(*                                                                         *)
(* Init picks one scenario `sc`; `m` is the state of that machine. The     *)
(* scenarios are disjoint because each one is a different screen or        *)
(* component, and a hash change disposes the previous screen.              *)
(*                                                                         *)
(* The page runs on one JavaScript thread, so one action is the code that  *)
(* runs between two `await`s (or one event handler). A request that is     *)
(* sent is answered by a later action, and any other action can run first. *)
(***************************************************************************)
\* fault: mount_during_signout RouteHeldDuringSignOut
\* fault: disposed_screen_renders DisposedScreenSilent
\* fault: applied_not_consumed AppliedNoticeOnce
\* fault: hash_change_ignored MountedRouteMatchesHash
\* fault: signout_reports_success SignOutOutcomeHonest
\* fault: token_epoch_skipped NoTerminateAfterLeave
\* fault: recheck_not_required NoResendBeforeReread
\* fault: stale_read_applied OnlyNewestReadApplies
\* fault: gone_keeps_polling GoneStopsPolling
\* fault: session_no_reschedule SessionPollAlive
\* fault: no_inflight_guard OneRequestPerQuery
\* fault: poll_without_header PollHeaderMatchesOrigin
\* fault: ops_no_reschedule OpsPollAlive
\* fault: keep_data_on_end EndedHoldsNoData
\* fault: review_ignores_notice NoPatchAfterUnverifiedSave
\* fault: review_while_failed NoPatchOnStaleConfig
\* fault: patch_empty_changes EmptyChangeSendsNothing
\* fault: error_resets_inputs RejectedSaveKeepsEdit
\* fault: no_load_guard SingleConfigRead
\* fault: settings_late_reply NoNavigationAfterLeave
\* fault: stale_logs_applied ShownLogsMatchFilter
\* fault: poll_ignores_snapshot NoMixedFilters
\* fault: logs_no_reschedule_after_download LogsPollAlive
\* fault: toggle_keeps_polling PausedSendsNoPoll
\* fault: restart_while_paused PausedSendsNoPoll
\* fault: filters_enabled_during_download DownloadUsesOneFilter
\* fault: period_reply_applied DataMatchesSelection
\* fault: period_no_inflight_guard SinglePeriodRequest
\* fault: poll_after_rejection RejectedStopsAutoPoll
\* fault: dropped_period_not_reasked PeriodPollAlive
\* fault: old_process_points_kept HistoryOneProcess
\* fault: ignore_file_differs NoLostDenyEntry
\* fault: deny_no_busy_guard SingleDenyChange
\* fault: drop_pending_requery RequeryNotLost
\* fault: settle_older_deny FindingDenyFocusAfterOwnRows Focus
\* fault: skip_result_focus MissingCallerGetsResultFocus
\* fault: allow_mixed_range EligibleDenyAction DenyEdit
\* fault: ignore_row_permission EligibleDenyAction DenyEdit
\* fault: patch_pending_deny DenyConfigGate DenyEdit
\* fault: reject_other_pending DenyConfigGate DenyEdit
\* fault: nothing_as_done NoOpDenyRefresh DenyEdit
\* fault: nothing_no_refresh NoOpDenyRefresh DenyEdit
\* fault: unknown_as_success DenyPatchOutcome DenyEdit
\* fault: unknown_no_refresh DenyPatchOutcome DenyEdit
\* fault: retry_unknown OnePatchPerConfirm DenyEdit
\* fault: login_double_submit SingleLoginRequest
\* fault: login_sends_empty NoEmptyCredentials
\* fault: login_keeps_password WrongPasswordCleared
\* fault: login_keeps_notice_query UnconfirmedNoticeOnce
\* fault: preferences_override_saved SavedLanguageWins
\* fault: language_change_refetches LanguageChangeSendsNothing
\* fault: escape_closes_busy BusyDialogStaysOpen
\* fault: preview_ignores_failures PreviewPassOnlyClean
\* fault: preview_stale_pass PreviewPassOnlyClean
EXTENDS Naturals, FiniteSets

CONSTANT Break      \* "none", or a defect that the check must catch.

VARIABLES sc, m

vars == <<sc, m>>

Is(f) == Break = f

----------------------------------------------------------------------------
(* "route": router.js (mountRouter show/navigate/holdLinks), shell.js      *)
(* (signOutUrl, isSigningOut), and dispose() of the screens. A screen      *)
(* instance is a number; its first read is answered later.                 *)

Routes == {"ops", "view", "edit"}

RouteInit ==
  [hash |-> "ops", pending |-> TRUE, screen |-> "none", id |-> 0,
   out |-> {}, applied |-> FALSE, banner |-> FALSE, fromApply |-> FALSE,
   bannerOk |-> TRUE, signing |-> "no", dest |-> "none", reply |-> "none",
   navs |-> 0, mountedWhileOut |-> FALSE, staleRender |-> FALSE]

\* A link click. holdLinks() cancels it while a sign-out runs.
RouteClick(h) ==
  /\ m.signing = "no" /\ m.dest = "none" /\ m.screen # "none"
  /\ m.navs < 4 /\ h # m.hash
  /\ m' = [m EXCEPT !.hash = h, !.pending = TRUE, !.navs = @ + 1]

\* Browser back or forward. Nothing holds it.
RouteHistory(h) ==
  /\ m.dest = "none" /\ m.navs < 4 /\ h # m.hash
  /\ m' = [m EXCEPT !.hash = h, !.pending = TRUE, !.navs = @ + 1]

\* settings.js save(): leave('/#/settings', {applied}) disposes itself first.
RouteApply ==
  /\ m.screen = "edit" /\ m.signing = "no" /\ m.dest = "none"
  /\ ~m.pending /\ m.navs < 4
  /\ m' = [m EXCEPT !.screen = "none", !.hash = "view", !.pending = TRUE,
                    !.applied = TRUE, !.fromApply = TRUE, !.navs = @ + 1]

RouteShow ==
  /\ m.pending /\ m.dest = "none"
  /\ IF (m.signing = "run" /\ ~Is("mount_during_signout"))
        \/ (Is("hash_change_ignored") /\ m.screen # "none")
     THEN m' = [m EXCEPT !.pending = FALSE]
     ELSE m' = [m EXCEPT
            !.pending = FALSE,
            !.screen = m.hash,
            !.id = @ + 1,
            !.out = @ \cup {m.id + 1},
            !.banner = (m.applied /\ m.hash = "view"),
            !.bannerOk = m.fromApply,
            !.fromApply = FALSE,
            !.applied = IF Is("applied_not_consumed") THEN m.applied ELSE FALSE,
            !.mountedWhileOut = @ \/ m.signing = "run"]

\* A read of screen instance i ends. A disposed screen drops it (epoch / ended).
RouteReply(i) ==
  /\ i \in m.out
  /\ LET current == i = m.id /\ m.screen # "none" IN
     m' = [m EXCEPT !.out = @ \ {i},
            !.staleRender = @ \/ (~current /\ Is("disposed_screen_renders"))]

\* A 401 on the current screen: endSession / leave(LOGIN_URL).
RouteUnauthorized ==
  /\ m.id \in m.out /\ m.screen # "none" /\ m.signing = "no" /\ m.dest = "none"
  /\ m' = [m EXCEPT !.out = @ \ {m.id}, !.screen = "none", !.dest = "login",
                    !.reply = "401"]

RouteSignOut ==
  /\ m.screen # "none" /\ m.signing = "no" /\ m.dest = "none"
  /\ m' = [m EXCEPT !.signing = "run", !.screen = "none", !.banner = FALSE]

RouteSignOutEnds(r) ==
  /\ m.signing = "run"
  /\ m' = [m EXCEPT !.signing = "done", !.reply = r, !.pending = FALSE,
            !.dest = IF r \in {"204", "401"} \/ Is("signout_reports_success")
                     THEN "login" ELSE "unconfirmed"]

RouteNext ==
  \/ \E h \in Routes : RouteClick(h) \/ RouteHistory(h)
  \/ RouteApply \/ RouteShow \/ RouteUnauthorized \/ RouteSignOut
  \/ \E i \in m.out : RouteReply(i)
  \/ \E r \in {"204", "401", "fail"} : RouteSignOutEnds(r)

RouteHeldDuringSignOut == sc = "route" => ~m.mountedWhileOut
DisposedScreenSilent == sc = "route" => ~m.staleRender
AppliedNoticeOnce == sc = "route" /\ m.banner => m.bannerOk
MountedRouteMatchesHash ==
  sc = "route" /\ ~m.pending /\ m.signing = "no" /\ m.screen # "none"
    => m.screen = m.hash
SignOutOutcomeHonest == sc = "route" /\ m.reply = "fail" => m.dest = "unconfirmed"

----------------------------------------------------------------------------
(* "session": session.js (SCR-002): bootstrap, reads with a generation,    *)
(* terminate, sign-out. `phase` is "live", "out" (sign-out runs; the epoch *)
(* moved) or "ended" (endSession or dispose).                              *)

SessInit ==
  [boot |-> "run", ready |-> FALSE, csrf |-> FALSE, gen |-> 0, reads |-> {},
   timer |-> FALSE, data |-> FALSE, failed |-> FALSE, recheck |-> FALSE,
   busy |-> FALSE, dialog |-> FALSE, term |-> "idle", gone |-> FALSE,
   phase |-> "live", posts |-> 0, unverified |-> FALSE,
   postAfterLeave |-> FALSE, resent |-> FALSE, staleApplied |-> FALSE]

Live(x) == x.phase = "live"
CanPoll(x) == Live(x) /\ x.ready /\ ~x.gone /\ ~x.busy
CanTerminate(x) ==
  CanPoll(x) /\ (~x.recheck \/ Is("recheck_not_required"))
  /\ ~x.failed /\ x.data
InFlight(x) == x.gen \in x.reads
Read(x) == [x EXCEPT !.gen = @ + 1, !.reads = @ \cup {x.gen + 1}, !.timer = FALSE]

BootOk ==
  /\ m.boot = "run"
  /\ IF Live(m)
     THEN m' = Read([m EXCEPT !.boot = "done", !.ready = TRUE, !.csrf = TRUE])
     ELSE m' = [m EXCEPT !.boot = "done"]

BootFail ==
  /\ m.boot = "run"
  /\ m' = [m EXCEPT !.boot = "idle", !.failed = IF Live(m) THEN TRUE ELSE @]

BootUnauthorized ==
  /\ m.boot = "run" /\ Live(m)
  /\ m' = [m EXCEPT !.boot = "done", !.phase = "ended"]

\* onRefresh(): the Refresh and re-check buttons.
SessRefresh ==
  /\ Live(m) /\ ~m.busy /\ m.gen < 3
  /\ \/ /\ ~m.ready /\ m.boot = "idle"
        /\ m' = [m EXCEPT !.boot = "run"]
     \/ /\ m.ready /\ ~m.gone /\ ~InFlight(m)
        /\ m' = Read(m)

SessTimer ==
  /\ m.timer /\ CanPoll(m) /\ m.gen < 3
  /\ m' = Read(m)

\* The `finally` of runQuery() for the newest run of a live screen.
Settle(x) == [x EXCEPT !.timer = CanPoll(x)]

ReadOk(g) ==
  /\ g \in m.reads
  /\ LET x == [m EXCEPT !.reads = @ \ {g}]
         applies == Live(m) /\ (g = m.gen \/ Is("stale_read_applied"))
     IN IF applies
        THEN m' = Settle([x EXCEPT !.data = TRUE, !.failed = FALSE,
                    !.recheck = FALSE, !.unverified = FALSE,
                    !.staleApplied = @ \/ g # m.gen])
        ELSE m' = x

ReadFail(g) ==
  /\ g \in m.reads
  /\ LET x == [m EXCEPT !.reads = @ \ {g}] IN
     IF Live(m) /\ g = m.gen
     THEN m' = [x EXCEPT !.failed = TRUE,
                  !.timer = IF Is("session_no_reschedule") THEN FALSE ELSE CanPoll(x)]
     ELSE m' = x

\* markGone(): 404, or a terminate that closed the session or found none.
MarkGone(x) ==
  [x EXCEPT !.gone = TRUE, !.data = FALSE, !.dialog = FALSE,
            !.timer = Is("gone_keeps_polling")]

ReadGone(g) ==
  /\ g \in m.reads
  /\ LET x == [m EXCEPT !.reads = @ \ {g}] IN
     IF Live(m) /\ g = m.gen THEN m' = MarkGone(x) ELSE m' = x

ReadUnauthorized(g) ==
  /\ g \in m.reads /\ Live(m) /\ g = m.gen
  /\ m' = [m EXCEPT !.reads = @ \ {g}, !.phase = "ended", !.data = FALSE,
                    !.timer = FALSE, !.dialog = FALSE]

OpenDialog ==
  /\ CanTerminate(m) /\ ~m.dialog /\ m.posts < 2 /\ m.gen < 4
  /\ m' = [m EXCEPT !.dialog = TRUE]

CancelDialog == m.dialog /\ m' = [m EXCEPT !.dialog = FALSE]

Post(x) ==
  [x EXCEPT !.term = "posted", !.posts = @ + 1,
            !.postAfterLeave = @ \/ ~Live(x),
            !.resent = @ \/ x.unverified]

\* The dialog's onConfirm: terminateSessionNow() up to the first await.
Confirm ==
  /\ m.dialog
  /\ IF CanPoll(m)
     THEN LET x == [m EXCEPT !.dialog = FALSE, !.busy = TRUE, !.gen = @ + 1,
                     !.timer = FALSE]
          IN m' = IF x.csrf THEN Post(x) ELSE [x EXCEPT !.term = "token"]
     ELSE m' = [m EXCEPT !.dialog = FALSE]

\* sendTerminate() after its getSession: an old epoch sends nothing.
TokenOk ==
  /\ m.term = "token"
  /\ IF Live(m) \/ Is("token_epoch_skipped")
     THEN m' = Post([m EXCEPT !.csrf = TRUE])
     ELSE m' = [m EXCEPT !.term = "idle", !.csrf = TRUE]

\* The end of terminateSessionNow(): an old epoch changes nothing.
TermEnd(o) ==
  IF ~Live(m)
  THEN m' = [m EXCEPT !.term = "idle"]
  ELSE LET x == [m EXCEPT !.term = "idle", !.busy = FALSE] IN
       CASE o = "unauthorized" ->
              m' = [x EXCEPT !.phase = "ended", !.data = FALSE, !.timer = FALSE]
         [] o = "closed" -> m' = MarkGone(x)
         [] OTHER ->
              m' = Read([x EXCEPT !.recheck = TRUE, !.unverified = TRUE,
                           !.csrf = IF o = "rejected" THEN FALSE ELSE @])

SessSignOut ==
  /\ Live(m)
  /\ m' = [m EXCEPT !.phase = "out", !.gen = @ + 1, !.timer = FALSE]

SessLeave ==
  /\ m.phase # "ended"
  /\ m' = [m EXCEPT !.phase = "ended", !.timer = FALSE, !.dialog = FALSE]

SessNext ==
  \/ BootOk \/ BootFail \/ BootUnauthorized
  \/ SessRefresh \/ SessTimer
  \/ \E g \in m.reads : ReadOk(g) \/ ReadFail(g) \/ ReadGone(g) \/ ReadUnauthorized(g)
  \/ OpenDialog \/ CancelDialog \/ Confirm \/ TokenOk
  \/ m.term = "token" /\ \E o \in {"failed", "unauthorized"} : TermEnd(o)
  \/ m.term = "posted" /\
       \E o \in {"closed", "failed", "rejected", "unauthorized"} : TermEnd(o)
  \/ SessSignOut \/ SessLeave

NoTerminateAfterLeave == sc = "session" => ~m.postAfterLeave
NoResendBeforeReread == sc = "session" => ~m.resent
OnlyNewestReadApplies == sc = "session" => ~m.staleApplied
GoneStopsPolling == sc = "session" /\ m.gone => ~m.timer /\ ~m.data
SessionPollAlive == sc = "session" /\ CanPoll(m) /\ ~InFlight(m) => m.timer

----------------------------------------------------------------------------
(* "ops": operations.js (SCR-001): queries that poll on their own. Two     *)
(* stand for the four.                                                     *)

Qs == {"a", "b"}

OpsInit ==
  [boot |-> "run", ready |-> FALSE, phase |-> "live",
   out |-> [q \in Qs |-> 0], timer |-> [q \in Qs |-> FALSE],
   data |-> [q \in Qs |-> FALSE], budget |-> 0,
   badHeader |-> FALSE, overlap |-> FALSE]

\* runQuery(key, manual) on x. `header` is whether X-Relay-Poll is sent.
Start(x, q, manual) ==
  IF x.out[q] > 0 /\ ~Is("no_inflight_guard")
  THEN [x EXCEPT !.timer[q] = FALSE]
  ELSE LET header == ~manual /\ ~Is("poll_without_header") IN
       [x EXCEPT !.timer[q] = FALSE, !.out[q] = @ + 1,
                 !.overlap = @ \/ x.out[q] > 0,
                 !.badHeader = @ \/ header # ~manual]

StartAll(x) == Start(Start(x, "a", TRUE), "b", TRUE)

OpsBootOk ==
  /\ m.boot = "run" /\ m.phase = "live"
  /\ m' = StartAll([m EXCEPT !.boot = "done", !.ready = TRUE])

OpsBootFail ==
  /\ m.boot = "run" /\ m.phase = "live"
  /\ m' = [m EXCEPT !.boot = "idle"]

OpsRefresh ==
  /\ m.phase = "live" /\ m.budget < 2
  /\ IF m.ready
     THEN m' = StartAll([m EXCEPT !.budget = @ + 1])
     ELSE /\ m.boot = "idle"
          /\ m' = [m EXCEPT !.boot = "run", !.budget = @ + 1]

OpsTimer(q) ==
  /\ m.timer[q] /\ m.phase = "live" /\ m.budget < 2
  /\ m' = Start([m EXCEPT !.budget = @ + 1], q, FALSE)

OpsReply(q, ok) ==
  /\ m.out[q] > 0
  /\ IF m.phase = "live"
     THEN m' = [m EXCEPT !.out[q] = @ - 1,
                  !.data[q] = @ \/ ok,
                  !.timer[q] = ok \/ ~Is("ops_no_reschedule")]
     ELSE m' = [m EXCEPT !.out[q] = @ - 1]

OpsEnd ==
  [m EXCEPT !.phase = "ended", !.timer = [q \in Qs |-> FALSE],
            !.data = IF Is("keep_data_on_end") THEN @ ELSE [q \in Qs |-> FALSE]]

\* A 401 of a read, or the end of signOut().
OpsUnauthorized ==
  /\ m.phase = "live" /\ (m.boot = "run" \/ \E q \in Qs : m.out[q] > 0)
  /\ m' = OpsEnd

OpsSignOut ==
  /\ m.phase = "live"
  /\ m' = [m EXCEPT !.phase = "out", !.timer = [q \in Qs |-> FALSE]]

OpsSignOutEnds == m.phase = "out" /\ m' = OpsEnd

OpsNext ==
  \/ OpsBootOk \/ OpsBootFail \/ OpsRefresh
  \/ \E q \in Qs : OpsTimer(q) \/ OpsReply(q, TRUE) \/ OpsReply(q, FALSE)
  \/ OpsUnauthorized \/ OpsSignOut \/ OpsSignOutEnds

OneRequestPerQuery == sc = "ops" => ~m.overlap
PollHeaderMatchesOrigin == sc = "ops" => ~m.badHeader
OpsPollAlive ==
  sc = "ops" /\ m.phase = "live" /\ m.ready =>
    \A q \in Qs : m.out[q] = 0 => m.timer[q]
EndedHoldsNoData ==
  sc = "ops" /\ m.phase = "ended" => \A q \in Qs : ~m.data[q] /\ ~m.timer[q]

----------------------------------------------------------------------------
(* "settings": settings.js (SCR-004, SCR-005): load, review, save.         *)

SetInit ==
  [loads |-> 1, saving |-> FALSE, notice |-> "none", failed |-> FALSE,
   config |-> FALSE, editable |-> TRUE, edit |-> FALSE, dialog |-> FALSE,
   left |-> FALSE, sent |-> 0, reads |-> 0, needRead |-> FALSE,
   patchUnverified |-> FALSE, patchStale |-> FALSE, patchEmpty |-> FALSE,
   lostEdit |-> FALSE, navAfterLeave |-> FALSE]

Blocking == {"unknown", "conflict", "rejected"}

\* load(): the Refresh and Reload buttons.
SetLoad ==
  /\ ~m.left /\ ~m.saving /\ ~m.dialog /\ m.reads < 2
  /\ m.loads = 0 \/ (Is("no_load_guard") /\ m.loads = 1)
  /\ m' = [m EXCEPT !.loads = @ + 1, !.reads = @ + 1, !.failed = FALSE]

SetLoadOk ==
  /\ m.loads > 0
  /\ IF m.left THEN m' = [m EXCEPT !.loads = @ - 1]
     ELSE m' = [m EXCEPT !.loads = @ - 1, !.config = TRUE, !.editable = TRUE,
                  !.edit = FALSE, !.notice = "none", !.failed = FALSE,
                  !.needRead = FALSE]

SetLoadFail ==
  /\ m.loads > 0
  /\ m' = [m EXCEPT !.loads = @ - 1, !.failed = IF m.left THEN @ ELSE TRUE]

SetType ==
  /\ ~m.left /\ m.config /\ m.editable /\ m.loads = 0 /\ ~m.saving
  /\ ~m.dialog /\ m.notice # "unknown" /\ ~m.edit
  /\ m' = [m EXCEPT !.edit = TRUE]

SetReview ==
  /\ ~m.left /\ ~m.saving /\ m.loads = 0 /\ m.config /\ m.editable /\ ~m.dialog
  /\ ~m.failed \/ Is("review_while_failed")
  /\ m.notice \notin Blocking \/ Is("review_ignores_notice")
  /\ m' = [m EXCEPT !.dialog = TRUE]

SetCancel == m.dialog /\ m' = [m EXCEPT !.dialog = FALSE]

\* The dialog's onConfirm: save() up to the PATCH.
SetConfirm ==
  /\ m.dialog /\ m.sent < 2
  /\ IF ~m.edit /\ ~Is("patch_empty_changes")
     THEN m' = [m EXCEPT !.dialog = FALSE, !.left = TRUE]
     ELSE m' = [m EXCEPT !.dialog = FALSE, !.saving = TRUE, !.sent = @ + 1,
                  !.notice = "none",
                  !.patchEmpty = @ \/ ~m.edit,
                  !.patchUnverified = @ \/ m.needRead,
                  !.patchStale = @ \/ m.failed]

\* The PATCH answers. A screen that was left ignores it (epoch).
SetPatch(o) ==
  /\ m.saving
  /\ IF m.left
     THEN m' = [m EXCEPT !.saving = FALSE,
                  !.navAfterLeave = @ \/
                     (Is("settings_late_reply") /\ o \in {"applied", "unauthorized"})]
     ELSE CASE o \in {"applied", "unauthorized"} ->
                 m' = [m EXCEPT !.saving = FALSE, !.left = TRUE]
            [] o \in Blocking ->
                 m' = [m EXCEPT !.saving = FALSE, !.notice = o, !.needRead = TRUE]
            [] o \in {"invalid", "writeFailed"} ->
                 m' = [m EXCEPT !.saving = FALSE, !.notice = "none",
                         !.edit = IF Is("error_resets_inputs") THEN FALSE ELSE @,
                         !.lostEdit = @ \/ Is("error_resets_inputs")]
            [] OTHER ->  \* "notEditable": edit off, restart pending, bad file
                 m' = [m EXCEPT !.saving = FALSE, !.editable = FALSE,
                         !.edit = FALSE]

SetLeave ==
  /\ ~m.left
  /\ m' = [m EXCEPT !.left = TRUE, !.dialog = FALSE]

SetNext ==
  \/ SetLoad \/ SetLoadOk \/ SetLoadFail \/ SetType \/ SetReview \/ SetCancel
  \/ SetConfirm \/ SetLeave
  \/ \E o \in {"applied", "unauthorized", "unknown", "conflict", "rejected",
               "invalid", "writeFailed", "notEditable"} : SetPatch(o)

NoPatchAfterUnverifiedSave == sc = "settings" => ~m.patchUnverified
NoPatchOnStaleConfig == sc = "settings" => ~m.patchStale
EmptyChangeSendsNothing == sc = "settings" => ~m.patchEmpty
RejectedSaveKeepsEdit == sc = "settings" => ~m.lostEdit
SingleConfigRead == sc = "settings" => m.loads <= 1
NoNavigationAfterLeave == sc = "settings" => ~m.navAfterLeave

----------------------------------------------------------------------------
(* "logs": logs.js (SCR-006). `cur` is the read of the current epoch;      *)
(* `old` are reads that were aborted but whose handlers have not run.      *)
(* The session read is taken as done: poll interval and timeout are known. *)

None == [k |-> "none", f |-> 0]

LogInit ==
  [f |-> 0, cur |-> [k |-> "init", f |-> 0], old |-> {}, shown |-> 0,
   snap |-> FALSE, timer |-> FALSE, auto |-> TRUE, levelErr |-> FALSE,
   dl |-> FALSE, dlf |-> 0, left |-> FALSE, budget |-> 0,
   mixed |-> FALSE, pausedPoll |-> FALSE]

\* schedulePoll()
Sched(x) == x.auto /\ ~x.levelErr /\ ~x.left

\* fetchInitialLogs() on x.
Fetch(x) ==
  IF x.levelErr \/ x.left \/ x.dl THEN x
  ELSE [x EXCEPT !.old = IF x.cur # None THEN @ \cup {x.cur} ELSE @,
                 !.cur = [k |-> "init", f |-> x.f], !.snap = FALSE,
                 !.timer = FALSE]

\* A level, event, search, or session filter change.
LogFilter ==
  /\ ~m.left /\ m.f < 2
  /\ ~m.dl \/ Is("filters_enabled_during_download")
  /\ m' = Fetch([m EXCEPT !.f = @ + 1])

LogNoLevel ==
  /\ ~m.left /\ ~m.levelErr /\ ~m.dl /\ m.budget < 2
  /\ m' = [m EXCEPT !.levelErr = TRUE, !.budget = @ + 1, !.timer = FALSE,
             !.old = IF m.cur # None THEN @ \cup {m.cur} ELSE @, !.cur = None]

LogLevelBack ==
  /\ ~m.left /\ m.levelErr /\ m.f < 2
  /\ m' = Fetch([m EXCEPT !.levelErr = FALSE, !.f = @ + 1])

LogRefresh ==
  /\ ~m.left /\ m.cur = None /\ ~m.dl /\ ~m.levelErr /\ m.budget < 2
  /\ m' = Fetch([m EXCEPT !.budget = @ + 1])

\* The timer fires: pollNewLogs().
LogTimer ==
  /\ m.timer /\ ~m.left /\ m.budget < 2
  /\ LET x == [m EXCEPT !.timer = FALSE, !.budget = @ + 1]
         allowed == (m.auto \/ Is("toggle_keeps_polling")) /\ m.cur = None
                    /\ ~m.dl /\ ~m.levelErr
         kind == IF m.snap \/ Is("poll_ignores_snapshot") THEN "poll" ELSE "init"
     IN IF allowed
        THEN m' = [x EXCEPT !.cur = [k |-> kind, f |-> m.f],
                     !.pausedPoll = @ \/ ~m.auto]
        ELSE m' = x

LogOlder ==
  /\ ~m.left /\ m.cur = None /\ m.snap /\ ~m.dl /\ ~m.levelErr /\ m.budget < 2
  /\ m' = [m EXCEPT !.cur = [k |-> "older", f |-> m.f], !.timer = FALSE,
             !.budget = @ + 1]

LogToggle ==
  /\ ~m.left /\ m.budget < 2
  /\ LET x == [m EXCEPT !.auto = ~@, !.budget = @ + 1] IN
     m' = [x EXCEPT !.timer =
             IF x.auto THEN Sched(x) ELSE (Is("toggle_keeps_polling") /\ m.timer)]

\* pollNewLogs(): a backwards cursor invalidates the previous process's
\* snapshot. Pause may have happened while waiting for the response.
LogRestart ==
  /\ m.cur.k = "poll" /\ ~m.left
  /\ LET retry == m.auto \/ Is("restart_while_paused")
     IN m' = [m EXCEPT !.snap = FALSE, !.timer = FALSE,
                       !.cur = IF retry THEN [k |-> "init", f |-> m.f] ELSE None,
                       !.pausedPoll = @ \/ (retry /\ ~m.auto)]

LogReply(ok) ==
  /\ m.cur # None
  /\ LET x == [m EXCEPT !.cur = None]
         y == IF ~ok THEN x
              ELSE IF m.cur.k = "init"
              THEN [x EXCEPT !.shown = m.cur.f, !.snap = TRUE]
              ELSE [x EXCEPT !.mixed = @ \/ m.cur.f # m.shown]
     IN m' = [y EXCEPT !.timer = Sched(y)]

\* An aborted read ends. Its epoch is old, so only a poll or older read
\* runs its `finally` (schedulePoll).
LogOldReply(r) ==
  /\ r \in m.old
  /\ LET x == [m EXCEPT !.old = @ \ {r}] IN
     IF Is("stale_logs_applied") /\ ~m.left
     THEN m' = [x EXCEPT !.shown = r.f, !.snap = TRUE]
     ELSE IF r.k # "init" THEN m' = [x EXCEPT !.timer = Sched(x)]
     ELSE m' = x

LogDownload ==
  /\ ~m.left /\ ~m.dl /\ m.cur = None /\ ~m.levelErr /\ m.budget < 2
  /\ m' = [m EXCEPT !.dl = TRUE, !.dlf = m.f, !.timer = FALSE, !.budget = @ + 1]

LogDownloadEnds ==
  /\ m.dl /\ ~m.left
  /\ LET x == [m EXCEPT !.dl = FALSE, !.dlf = 0] IN
     m' = [x EXCEPT !.timer =
             IF Is("logs_no_reschedule_after_download") THEN m.timer ELSE Sched(x)]

LogLeave ==
  /\ ~m.left
  /\ m' = [m EXCEPT !.left = TRUE, !.timer = FALSE, !.cur = None, !.old = {},
             !.dl = FALSE, !.snap = FALSE]

LogNext ==
  \/ LogFilter \/ LogNoLevel \/ LogLevelBack \/ LogRefresh \/ LogTimer
  \/ LogOlder \/ LogToggle \/ LogRestart \/ LogReply(TRUE) \/ LogReply(FALSE)
  \/ \E r \in m.old : LogOldReply(r)
  \/ LogDownload \/ LogDownloadEnds \/ LogLeave

ShownLogsMatchFilter ==
  sc = "logs" /\ m.snap /\ ~m.levelErr => m.shown = m.f
NoMixedFilters == sc = "logs" => ~m.mixed
LogsPollAlive ==
  sc = "logs" /\ Sched(m) /\ ~m.dl /\ m.cur = None => m.timer
PausedSendsNoPoll == sc = "logs" => ~m.pausedPoll
DownloadUsesOneFilter == sc = "logs" /\ m.dl => m.dlf = m.f

----------------------------------------------------------------------------
(* "period": the load() loop shared in shape by metrics.js (SCR-007) and   *)
(* sources.js (SCR-008), with the metrics history merge. `proc` is the     *)
(* relay process; `points` is the set of processes the kept points are     *)
(* from, `kept` the period they belong to.                                 *)

NoReq == [p |-> "none", n |-> 0, manual |-> FALSE, after |-> FALSE]

PerInit ==
  [sel |-> "1h", n |-> 0, cur |-> [p |-> "1h", n |-> 0, manual |-> TRUE, after |-> FALSE],
   timer |-> FALSE, stopped |-> FALSE, left |-> FALSE, kept |-> "1h",
   points |-> {}, proc |-> 1, budget |-> 0,
   badApply |-> FALSE, overlap |-> FALSE]

Load(x, manual) ==
  [x EXCEPT !.timer = FALSE,
     !.overlap = @ \/ x.cur # NoReq,
     !.cur = [p |-> x.sel, n |-> x.n, manual |-> manual,
              after |-> ~manual /\ x.kept = x.sel /\ x.points # {}]]

\* The Refresh button (onRefresh) and the period select (onPeriodChange).
PerRefresh ==
  /\ ~m.left /\ m.budget < 3
  /\ m.cur = NoReq \/ Is("period_no_inflight_guard")
  /\ m' = Load([m EXCEPT !.budget = @ + 1], TRUE)

PerSelect ==
  /\ ~m.left /\ m.n < 2
  /\ LET x == [m EXCEPT !.sel = IF @ = "1h" THEN "24h" ELSE "1h", !.n = @ + 1]
     IN IF m.cur = NoReq THEN m' = Load(x, TRUE) ELSE m' = x

PerTimer ==
  /\ m.timer /\ ~m.left /\ m.cur = NoReq /\ m.budget < 3
  /\ m' = Load([m EXCEPT !.budget = @ + 1], FALSE)

PerRestart ==
  /\ ~m.left /\ m.proc = 1
  /\ m' = [m EXCEPT !.proc = 2]

PerOk ==
  /\ m.cur # NoReq /\ ~m.left
  /\ LET r == m.cur
         x == [m EXCEPT !.cur = NoReq]
         newProc == r.after /\ m.points # {m.proc}
     IN IF r.n # m.n /\ ~Is("period_reply_applied")
        THEN m' = IF Is("dropped_period_not_reasked") THEN x ELSE Load(x, TRUE)
        ELSE IF newProc /\ ~Is("old_process_points_kept")
        THEN m' = Load([x EXCEPT !.points = {}], FALSE)
        ELSE m' = [x EXCEPT
                !.points = IF r.after THEN @ \cup {m.proc} ELSE {m.proc},
                !.kept = r.p,
                !.badApply = @ \/ r.n # m.n,
                !.stopped = FALSE,
                !.timer = TRUE]

\* A failure; `rejected` is a 400 or 405.
PerFail(rejected) ==
  /\ m.cur # NoReq /\ ~m.left
  /\ LET x == [m EXCEPT !.cur = NoReq] IN
     IF m.cur.n # m.n
     THEN m' = IF Is("dropped_period_not_reasked") THEN x ELSE Load(x, TRUE)
     ELSE LET stopped == m.stopped \/ rejected IN
          m' = [x EXCEPT !.stopped = stopped,
                  !.timer = ~stopped \/ (rejected /\ Is("poll_after_rejection"))]

PerLeave ==
  /\ ~m.left
  /\ m' = [m EXCEPT !.left = TRUE, !.timer = FALSE, !.cur = NoReq, !.points = {}]

PerNext ==
  \/ PerRefresh \/ PerSelect \/ PerTimer \/ PerRestart \/ PerOk
  \/ PerFail(TRUE) \/ PerFail(FALSE) \/ PerLeave

DataMatchesSelection == sc = "period" => ~m.badApply
SinglePeriodRequest == sc = "period" => ~m.overlap
RejectedStopsAutoPoll == sc = "period" /\ m.stopped => ~m.timer
PeriodPollAlive ==
  sc = "period" /\ ~m.left /\ m.cur = NoReq /\ ~m.stopped => m.timer
HistoryOneProcess == sc = "period" => Cardinality(m.points) <= 1

----------------------------------------------------------------------------
(* "deny": sources.js block/unblock with sources-deny.js changeDenyList(). *)
(* "x" is the row's address, "y" the entry another administrator adds.     *)
(* `file` is the deny list in the config file, `run` the one in effect.    *)
(* `ver` counts changes made here; a sources request remembers the `ver`   *)
(* it was sent at.                                                         *)

NoSrc == [v |-> 0, deny |-> FALSE, on |-> FALSE]

DenyInit ==
  [run |-> {}, file |-> {}, rev |-> 0, stage |-> "idle", action |-> "block",
   next |-> {}, read |-> 0, src |-> NoSrc, pending |-> FALSE,
   requery |-> FALSE, owed |-> FALSE, ver |-> 0, focus |-> 0,
   lost |-> FALSE, double |-> FALSE, earlyFocus |-> FALSE, missedResult |-> FALSE]

Src(x, deny) == [x EXCEPT !.src = [v |-> x.ver, deny |-> deny, on |-> TRUE]]

\* Another administrator saves "y"; the relay has not reloaded it yet.
DenyOtherEdit ==
  /\ "y" \notin m.file
  /\ m' = [m EXCEPT !.file = @ \cup {"y"}, !.rev = @ + 1]

DenyReload ==
  /\ m.run # m.file
  /\ m' = [m EXCEPT !.run = m.file]

\* The automatic poll of the sources request.
DenyPoll ==
  /\ ~m.src.on /\ m.ver < 2
  /\ m' = Src(m, FALSE)

\* Two separate visible rows. While the first query is in flight its row
\* cannot offer the inverse action; the other row can still be blocked.
DenyOpen(a) ==
  /\ m.stage = "idle" /\ m.ver < 2
  /\ IF m.ver = 1 /\ m.src.on THEN a = "block" ELSE TRUE
  /\ m' = [m EXCEPT !.stage = "dialog", !.action = a]

DenyCancel == m.stage = "dialog" /\ m' = [m EXCEPT !.stage = "idle"]

DenyConfirm ==
  /\ \/ m.stage = "dialog"
     \/ Is("deny_no_busy_guard") /\ m.stage \in {"get", "patch"}
  /\ m' = [m EXCEPT !.stage = "get", !.double = @ \/ m.stage # "dialog"]

\* finishDeny(): close the dialog; ask once for new rows, after a running read.
Finish(x) ==
  LET y == [x EXCEPT !.stage = "idle", !.requery = TRUE, !.owed = TRUE,
                     !.focus = x.ver]
  IN IF y.src.on
     THEN [y EXCEPT !.pending = ~Is("drop_pending_requery")]
     ELSE Src(y, TRUE)

\* Even a stale row whose single entry has disappeared needs fresh rows.
NeedsRows(result) ==
  \/ result \in {"done", "disabled"}
  \/ result = "nothing" /\ ~Is("nothing_no_refresh")
  \/ result = "unknown" /\ ~Is("unknown_no_refresh")

NoChange(action) ==
  IF action = "block" \/ Is("nothing_as_done") THEN "done" ELSE "nothing"

\* The config read. `items` holds the running list; config_keys names the
\* key when the file differs.
DenyGet ==
  /\ m.stage = "get"
  /\ IF m.file # m.run /\ ~Is("ignore_file_differs")
     THEN m' = [m EXCEPT !.stage = "idle"]
     ELSE LET row == IF m.ver = 1 /\ m.action = "block" THEN "z" ELSE "x"
              next == IF m.action = "block" THEN m.run \cup {row}
                      ELSE m.run \ {row}
          IN IF next = m.run
             THEN m' = IF NeedsRows(NoChange(m.action))
                       THEN Finish(m) ELSE [m EXCEPT !.stage = "idle"]
             ELSE m' = [m EXCEPT !.stage = "patch", !.next = next, !.read = m.rev]

\* PATCH: a moved revision is 409 config_conflict.
DenyPatch ==
  /\ m.stage = "patch"
  /\ IF m.read # m.rev
     THEN m' = [m EXCEPT !.stage = "idle", !.next = {}]
     ELSE m' = Finish([m EXCEPT !.file = m.next, !.run = m.next, !.next = {},
                        !.rev = @ + 1, !.ver = @ + 1,
                        !.lost = @ \/ ("y" \in m.file /\ "y" \notin m.next)])

\* `finally` drains a pending refresh even if the prior read failed.
Drain(x) ==
  IF x.pending THEN Src([x EXCEPT !.pending = FALSE], x.requery) ELSE x

\* Only a successful read paints rows. At the second save no further
\* dialog can clear the result; sample both presence and loss of its caller.
DenySrcEnds ==
  /\ m.src.on
  /\ \E rows \in {"failed", "caller", "gone"} :
       LET r == m.src
           settle == r.deny /\ (~m.pending \/ Is("settle_older_deny"))
           focusResult == settle /\ m.focus = r.v /\ rows = "gone" /\ ~Is("skip_result_focus")
           x == [m EXCEPT !.src = NoSrc,
                   !.requery = IF settle THEN FALSE ELSE @,
                   !.owed = IF r.deny /\ ~m.pending /\ r.v = m.ver THEN FALSE ELSE @,
                   !.earlyFocus = @ \/ (settle /\ r.v < m.focus),
                   !.missedResult = @ \/ (r.deny /\ r.v = 2 /\ ~m.pending /\
                                          rows = "gone" /\ ~focusResult),
                   !.focus = IF settle THEN 0 ELSE @]
       IN m' = Drain(x)

DenyNext ==
  \/ DenyOtherEdit \/ DenyReload \/ DenyPoll
  \/ \E a \in {"block", "unblock"} : DenyOpen(a)
  \/ DenyCancel \/ DenyConfirm \/ DenyGet \/ DenyPatch
  \/ DenySrcEnds
  \/ UNCHANGED m    \* the screen stays open

NoLostDenyEntry == sc = "deny" => ~m.lost
SingleDenyChange == sc = "deny" => ~m.double
RequeryNotLost == sc = "deny" /\ m.owed =>
  m.src.on /\ (m.pending \/ (m.src.deny /\ m.src.v = m.ver))
MissingCallerGetsResultFocus == sc = "deny" => ~m.missedResult
\* Focus.cfg checks the stale response separately from the other rules.
FindingDenyFocusAfterOwnRows == sc = "deny" => ~m.earlyFocus

(***************************************************************************)
(* DenyEdit.cfg: one displayed row, one confirmation. Keep this independent *)
(* of the two-save race. The row is a snapshot, not the current GET value. *)
(***************************************************************************)
EditInit ==
  /\ sc = "denyEdit"
  /\ \E editable, local \in BOOLEAN, entries \in SUBSET {"x", "cidr", "dash"} :
       m = [editable |-> editable, local |-> local, entries |-> entries,
            action |-> "none", stage |-> "row", gate |-> "none", current |-> {},
            patches |-> 0, reply |-> "none", notice |-> "none",
            src |-> NoSrc, ver |-> 0, focus |-> 0, requery |-> FALSE,
            owed |-> FALSE, pending |-> FALSE, refreshed |-> FALSE]

EditCell ==
  IF (~m.editable /\ ~Is("ignore_row_permission")) \/ m.local THEN "none"
  ELSE IF m.entries = {} THEN "block"
  ELSE IF m.entries \cap {"cidr", "dash"} # {} /\
          ~("x" \in m.entries /\ Is("allow_mixed_range")) THEN "none"
  ELSE "unblock"

EditOpen ==
  /\ m.stage = "row" /\ EditCell # "none"
  /\ m' = [m EXCEPT !.stage = "dialog", !.action = EditCell]

EditConfirm ==
  /\ m.stage = "dialog"
  /\ m' = [m EXCEPT !.stage = "get"]

\* Each gate is a class of GET replies. "other" names only a different
\* pending key. A CIDR can replace x between display and confirmation.
EditGet ==
  /\ m.stage = "get"
  /\ \E gate \in {"failed", "disabled", "invalid", "readonly", "pending", "other", "ok"},
        current \in SUBSET {"x", "cidr"} :
       LET x == [m EXCEPT !.gate = gate, !.current = current, !.stage = "reply"]
           next == IF m.action = "block" THEN current \cup {"x"} ELSE current \ m.entries
       IN m' = CASE gate \in {"failed", "disabled"} -> [x EXCEPT !.reply = gate]
                 [] gate \in {"invalid", "readonly"} \/
                    (gate = "pending" /\ ~Is("patch_pending_deny")) \/
                    (gate = "other" /\ Is("reject_other_pending")) ->
                      [x EXCEPT !.reply = "file"]
                 [] OTHER ->
                      IF next = current THEN [x EXCEPT !.reply = NoChange(m.action)]
                      ELSE [x EXCEPT !.stage = "patch", !.patches = 1]

\* A lost response is indistinguishable from a timeout or a malformed
\* success. Do not infer whether the relay applied it from the next read.
EditPatch ==
  /\ m.stage = "patch"
  /\ \E reply \in {"applied", "conflict", "disabled", "unknown"} :
       m' = [m EXCEPT !.reply = reply, !.stage = "reply"]

\* The continuation of confirmDeny runs after changeDenyList resolves.
EditFinish ==
  /\ m.stage = "reply"
  /\ LET result == IF m.reply = "applied" \/ (m.reply = "unknown" /\ Is("unknown_as_success"))
                   THEN "done" ELSE m.reply
         x == [m EXCEPT !.notice = result, !.stage = "idle"]
     IN m' = IF NeedsRows(result) THEN Finish(x) ELSE x

EditRetry ==
  /\ Is("retry_unknown") /\ m.reply = "unknown" /\ m.stage = "idle"
  /\ m' = [m EXCEPT !.stage = "patch", !.patches = @ + 1]

EditReadEnds ==
  /\ m.src.on
  /\ m' = Drain([m EXCEPT !.src = NoSrc, !.refreshed = m.src.deny,
                          !.requery = IF m.src.deny THEN FALSE ELSE @,
                          !.owed = IF m.src.deny THEN FALSE ELSE @])

EditNext ==
  /\ UNCHANGED sc
  /\ \/ EditOpen \/ EditConfirm \/ EditGet \/ EditPatch \/ EditFinish \/ EditRetry
     \/ m.stage # "idle" /\ ~m.src.on /\ m' = Src(m, FALSE)
     \/ EditReadEnds
     \/ (m.stage = "idle" \/ (m.stage = "row" /\ EditCell = "none")) /\ UNCHANGED m

EligibleDenyAction ==
  (IF m.editable /\ ~m.local /\ m.entries \subseteq {"x"}
   THEN IF m.entries = {} THEN "block" ELSE "unblock"
   ELSE "none") = EditCell
  /\ (m.action # "none" => m.action = EditCell)

AllowedGet == m.gate \in {"ok", "other"}
ChangesList == (m.action = "unblock") = ("x" \in m.current)

DenyConfigGate ==
  /\ (m.stage \in {"patch", "reply", "idle"} /\ ChangesList =>
       (m.patches > 0) = AllowedGet)
  /\ (AllowedGet => m.reply # "file")
  /\ (m.gate \in {"invalid", "readonly", "pending"} =>
       m.patches = 0 /\ m.reply = "file")
  /\ (m.gate = "failed" => m.patches = 0 /\ m.reply = "failed")
  /\ (m.gate = "disabled" => m.patches = 0 /\ m.reply = "disabled")

\* A poll started before finish cannot satisfy the obligation. A manual
\* query must have started, completed, or be queued behind that poll.
RefreshAccounted ==
  m.refreshed \/ (m.src.on /\ (m.src.deny \/ m.pending))

NoOpDenyRefresh ==
  AllowedGet /\ ~ChangesList =>
    /\ m.patches = 0
    /\ (m.stage = "idle" =>
         m.notice = (IF m.action = "block" THEN "done" ELSE "nothing") /\ RefreshAccounted)

DenyPatchOutcome ==
  m.stage = "idle" =>
    /\ m.notice = (IF m.reply = "applied" THEN "done" ELSE m.reply)
    /\ RefreshAccounted = (m.reply \in {"unknown", "disabled", "applied", "nothing", "done"})

OnePatchPerConfirm == m.patches <= 1

----------------------------------------------------------------------------
(* "login": web/dashboard/login/login.js. `query` is ?notice= in the URL.  *)

LoginInit ==
  [acct |-> FALSE, pw |-> FALSE, busy |-> 0, notice |-> "logout-unconfirmed",
   query |-> TRUE, left |-> FALSE, failedNow |-> FALSE, emptySent |-> FALSE,
   reloads |-> 0, shownAgain |-> FALSE]

\* mountLogin() removes the query right after it read it.
LoginStrip ==
  /\ m.query /\ ~Is("login_keeps_notice_query")
  /\ m' = [m EXCEPT !.query = FALSE]

LoginReload ==
  /\ m.busy = 0 /\ ~m.left /\ m.reloads < 1 /\ (~m.query \/ Is("login_keeps_notice_query"))
  /\ m' = [m EXCEPT !.reloads = 1, !.acct = FALSE, !.pw = FALSE,
             !.failedNow = FALSE,
             !.notice = IF m.query THEN "logout-unconfirmed" ELSE "required",
             !.shownAgain = m.query]

LoginType ==
  /\ ~m.left
  /\ \/ m' = [m EXCEPT !.acct = ~@]
     \/ m' = [m EXCEPT !.pw = ~@, !.failedNow = FALSE]

LoginSubmit ==
  /\ ~m.left /\ m.busy < 2
  /\ m.busy = 0 \/ Is("login_double_submit")
  /\ IF (~m.acct \/ ~m.pw) /\ ~Is("login_sends_empty")
     THEN m' = [m EXCEPT !.notice = "none", !.failedNow = FALSE]
     ELSE m' = [m EXCEPT !.busy = @ + 1, !.notice = "checking",
                  !.failedNow = FALSE,
                  !.emptySent = @ \/ ~m.acct \/ ~m.pw]

LoginReply(status) ==
  /\ m.busy > 0 /\ ~m.left
  /\ CASE status = 200 -> m' = [m EXCEPT !.left = TRUE]
       [] status = 401 ->
            m' = [m EXCEPT !.busy = @ - 1, !.notice = "failed", !.failedNow = TRUE,
                    !.pw = IF Is("login_keeps_password") THEN @ ELSE FALSE]
       [] OTHER ->
            m' = [m EXCEPT !.busy = @ - 1, !.notice = "request-failed"]

LoginNext ==
  \/ LoginStrip \/ LoginReload \/ LoginType \/ LoginSubmit
  \/ \E s \in {200, 401, 500} : LoginReply(s)

SingleLoginRequest == sc = "login" => m.busy <= 1
NoEmptyCredentials == sc = "login" => ~m.emptySent
WrongPasswordCleared == sc = "login" /\ m.failedNow => ~m.pw
UnconfirmedNoticeOnce == sc = "login" => ~m.shownAgain

----------------------------------------------------------------------------
(* "lang": language.js chooseLanguage/saveLanguage and onLanguageChange.   *)

Langs == {"ko", "en"}

Choose(saved, pref) ==
  IF saved \in Langs /\ ~Is("preferences_override_saved") THEN saved
  ELSE IF pref \in Langs THEN pref ELSE "en"

LangInits ==
  {[saved |-> s, pref |-> p, blocked |-> b, lang |-> Choose(s, p),
    fetched |-> FALSE] :
     s \in {"none", "ko", "en", "fr"}, p \in {"ko", "en", "ja"}, b \in BOOLEAN}

LangSwitch(v) ==
  /\ v # m.lang
  /\ m' = [m EXCEPT !.lang = v,
             !.saved = IF m.blocked THEN @ ELSE v,
             !.fetched = @ \/ Is("language_change_refetches")]

LangReload == m' = [m EXCEPT !.lang = Choose(m.saved, m.pref)]

LangNext == (\E v \in Langs : LangSwitch(v)) \/ LangReload

SavedLanguageWins ==
  sc = "lang" /\ m.saved \in Langs /\ ~m.blocked => m.lang = m.saved
LanguageChangeSendsNothing == sc = "lang" => ~m.fetched

----------------------------------------------------------------------------
(* "dialog": components/dialog.js, with closeOnConfirm and setBusy.        *)

DlgInits ==
  {[keep |-> k, open |-> FALSE, busy |-> FALSE] : k \in BOOLEAN}

DlgShow == ~m.open /\ ~m.busy /\ m' = [m EXCEPT !.open = TRUE]

\* Confirm: a caller with closeOnConfirm false calls setBusy().
DlgConfirm ==
  /\ m.open /\ ~m.busy
  /\ m' = IF m.keep THEN [m EXCEPT !.busy = TRUE] ELSE [m EXCEPT !.open = FALSE]

DlgCancel == m.open /\ ~m.busy /\ m' = [m EXCEPT !.open = FALSE]

DlgEscape ==
  /\ m.open
  /\ ~m.busy \/ Is("escape_closes_busy")
  /\ m' = [m EXCEPT !.open = FALSE]

DlgDone == m.busy /\ m' = [m EXCEPT !.busy = FALSE, !.open = FALSE]

DlgNext == DlgShow \/ DlgConfirm \/ DlgCancel \/ DlgEscape \/ DlgDone

BusyDialogStaysOpen == sc = "dialog" /\ m.busy => m.open

----------------------------------------------------------------------------
(* "preview": a queued CSP report can invalidate a published pass. *)

PreviewInit == [result |-> "running", failures |-> {}]

\* A failed sample, a missing sample, a CSP violation, or an overflow.
PreviewFail(f) ==
  /\ m.result = "running" \/ f = "csp-violation"
  /\ m' = [m EXCEPT !.failures = @ \cup {f},
                   !.result = IF m.result = "pass" /\ ~Is("preview_stale_pass")
                              THEN "fail" ELSE @]

PreviewFinish ==
  /\ m.result = "running"
  /\ m' = [m EXCEPT !.result =
             IF m.failures = {} \/ Is("preview_ignores_failures")
             THEN "pass" ELSE "fail"]

PreviewNext ==
  \/ \E f \in {"render-error", "missing-sample", "csp-violation", "overflow-x"} :
       PreviewFail(f)
  \/ PreviewFinish

PreviewPassOnlyClean ==
  sc = "preview" /\ m.result = "pass" => m.failures = {}

----------------------------------------------------------------------------
Init ==
  \/ sc = "route" /\ m = RouteInit
  \/ sc = "session" /\ m = SessInit
  \/ sc = "ops" /\ m = OpsInit
  \/ sc = "settings" /\ m = SetInit
  \/ sc = "logs" /\ m = LogInit
  \/ sc = "period" /\ m = PerInit
  \/ sc = "deny" /\ m = DenyInit
  \/ sc = "login" /\ m = LoginInit
  \/ sc = "lang" /\ m \in LangInits
  \/ sc = "dialog" /\ m \in DlgInits
  \/ sc = "preview" /\ m = PreviewInit

\* The page or screen is gone. Requests still out may end without effect.
Terminal ==
  \/ sc = "route" /\ m.dest # "none"
  \/ sc = "session" /\ m.phase = "ended"
  \/ sc = "ops" /\ m.phase = "ended"
  \/ sc = "settings" /\ m.left
  \/ sc = "logs" /\ m.left
  \/ sc = "period" /\ m.left
  \/ sc = "login" /\ m.left
  \/ sc = "preview" /\ m.result # "running"

Done == Terminal /\ UNCHANGED vars

Next ==
  \/ /\ UNCHANGED sc
     /\ \/ sc = "route" /\ RouteNext
        \/ sc = "session" /\ SessNext
        \/ sc = "ops" /\ OpsNext
        \/ sc = "settings" /\ SetNext
        \/ sc = "logs" /\ LogNext
        \/ sc = "period" /\ PerNext
        \/ sc = "deny" /\ DenyNext
        \/ sc = "login" /\ LoginNext
        \/ sc = "lang" /\ LangNext
        \/ sc = "dialog" /\ DlgNext
        \/ sc = "preview" /\ PreviewNext
  \/ Done

=============================================================================
