---------------------------- MODULE ReloadConfig ----------------------------
(***************************************************************************)
(* Automatic reload and config editing: the startup baseline               *)
(* (`StartupFileStore`, `RegisteredWatch`), the watcher episode and poll   *)
(* (`ReloadWatcher`), the verification and publication of a candidate      *)
(* (`ReloadService`), PATCH persistence (`ConfigEditService`,              *)
(* `replace_file`) and the shutdown vetoes.                                *)
(*                                                                         *)
(* Files. "cfg" is the config file: A, B, N are valid; N names another     *)
(* ticket key / certificate file ("a2" instead of "a1"); R needs a         *)
(* restart; X does not parse. "a1" and "a2" hold a ticket key or TLS file: *)
(* "k1", "k2" valid, "bad" rejected. A published snapshot is               *)
(* [c, k]: the config and the content of the file it names.                *)
(*                                                                         *)
(* The service lock is held from `ApplyRead` through `ApplyCommit` and     *)
(* from `PatchStart` through `PatchCommit`. External writes can happen     *)
(* between any two actions, including while the lock is held.              *)
(***************************************************************************)
\* fault: no_candidate_paths CandidateWatched
\* fault: baseline_from_disk StartupBytes
\* fault: publish_invalid NeverInvalid
\* fault: skip_restart_check NeverInvalid
\* fault: torn_publish Atomic
\* fault: no_generation_veto NoStaleCommit
\* fault: no_stop_veto NoPublishAfterStop
\* fault: no_closed_check NoWriteAfterClose
\* fault: reject_grace GraceEdit
\* fault: skip_grace_commit GraceEdit
\* fault: publish_failed_temp FailedEditPreservesState
\* fault: lose_file_on_rename_error FailedEditPreservesState
\* fault: skip_final_check NoClobber
\* fault: register_after_read StartupQueued
\* fault: no_retry RetryHeals
\* fault: revert_patch PatchConverged Patch
\* fault: revert_files FileConverged Files
EXTENDS Naturals

CONSTANT Break

VARIABLES
    sc,       \* scenario: "startup", "run", "edit"
    disk,     \* [cfg, a1, a2]
    writes,   \* external writes left
    pub,      \* published snapshot [c, k]
    checked,  \* the pair that the last verification accepted
    held,     \* bytes kept by StartupFileStore
    boot,     \* startup step
    watched,  \* ReloadWatcher.watched (also the notify targets)
    proc,     \* ReloadWatcher.processed; "u" is no entry
    cpaths,   \* ReloadService.candidate_paths
    notify,   \* "off" before registration, "ok", "dead" (events are lost)
    failed,   \* notify_failed
    lost,     \* some change of a watched file produced no event
    wake,     \* generation differs from seen_generation
    dirty,    \* generation differs from the episode window
    moved,    \* stamps differ from the ones recorded before the gap
    wpc, cand, hashes, vk,
    ppc, rev, prep, late,
    stop, closed,
    pending,  \* PATCH saved a file not yet handled by the watcher
    mixed,    \* verification read other key bytes than the recorded hash
    bad       \* names of the event-shaped invariants already broken

Aux == {"a1", "a2"}
Paths == {"cfg"} \cup Aux
AuxOf(c) == IF c = "N" THEN "a2" ELSE "a1"
Values(p) == CASE p = "cfg" -> {"A", "B", "N", "R", "X"}
               [] p = "a1" -> {"k1", "k2", "bad"}
               [] p = "a2" -> {"k1", "bad"}
NoPair == [c |-> "-", k |-> "-"]
NoHashes == [p \in Paths |-> "u"]

vars == <<sc, disk, writes, pub, checked, held, boot, watched, proc, cpaths,
          notify, failed, lost, wake, dirty, moved, wpc, cand, hashes, vk,
          ppc, rev, prep, late, stop, closed, pending, mixed, bad>>

WatcherLocked == wpc \in {"validate", "commit"}
PatchLocked == ppc \in {"temp", "check", "rename", "commit"}
(* The same predicate starts a poll episode and determines whether polling
   still has work. A PATCH can leave disk equal to the old baseline. *)
PollDiff == pending \/ (\E p \in watched : disk[p] # proc[p])
Flag(name, cond) == IF cond THEN bad \cup {name} ELSE bad

Init ==
    /\ sc \in {"startup", "run", "edit"}
    /\ \E a2 \in IF sc = "run" THEN {"k1", "bad"} ELSE {"k1"} :
         disk = [cfg |-> "A", a1 |-> "k1", a2 |-> a2]
    /\ pub = [c |-> "A", k |-> "k1"]
    /\ checked = pub
    /\ held = NoPair
    /\ boot = IF sc = "startup" THEN "cfg" ELSE "done"
    /\ watched = {"cfg", "a1"}
    /\ proc = IF sc = "startup" THEN NoHashes
              ELSE [cfg |-> "A", a1 |-> "k1", a2 |-> "u"]
    /\ cpaths = {}
    /\ IF sc = "startup" THEN notify = "off" ELSE notify \in {"ok", "dead"}
    (* Three writes are needed for write-and-restore under a dead watch. *)
    /\ writes = IF sc = "edit" THEN 1
                ELSE IF sc = "run" /\ notify = "dead" THEN 3 ELSE 2
    /\ failed = FALSE /\ lost = FALSE
    /\ wake = FALSE /\ dirty = FALSE /\ moved = FALSE
    /\ wpc = IF sc = "startup" THEN "boot" ELSE "idle"
    /\ cand = "-" /\ hashes = NoHashes /\ vk = "-"
    /\ ppc = "off" /\ rev = "-" /\ prep = NoPair /\ late = FALSE
    /\ stop = FALSE /\ closed = FALSE
    /\ pending = FALSE /\ mixed = FALSE
    /\ bad = {}

(* An OS event for a write of `p`, by anyone. *)
Event(p) ==
    IF p \in watched /\ notify = "ok"
    THEN wake' = TRUE /\ dirty' = TRUE /\ UNCHANGED lost
    ELSE /\ lost' = (lost \/ (p \in watched /\ notify = "dead")
                        \/ (WatcherLocked /\ cand # "X" /\ p = AuxOf(cand) /\ p \notin watched))
         /\ UNCHANGED <<wake, dirty>>

External ==
    /\ writes > 0
    /\ \E p \in Paths : \E v \in Values(p) \ {disk[p]} :
         /\ (sc # "run" => p # "a2")
         /\ disk' = [disk EXCEPT ![p] = v]
         /\ Event(p)
         /\ late' = (late \/ (ppc = "rename" /\ p = "cfg"))
    /\ moved' = TRUE
    /\ writes' = writes - 1
    /\ UNCHANGED <<sc, pub, checked, held, boot, watched, proc, cpaths, notify,
                   failed, wpc, cand, hashes, vk, ppc, rev, prep, stop, closed,
                   pending, mixed, bad>>

(* Startup: config (stage 1), OS watches (stage 3), key files (stage 4). *)
BootReadConfig ==
    /\ boot = "cfg"
    /\ held' = [held EXCEPT !.c = disk.cfg]
    /\ boot' = IF Break = "register_after_read" THEN "aux" ELSE "register"
    /\ UNCHANGED <<sc, disk, writes, pub, checked, watched, proc, cpaths,
                   notify, failed, lost, wake, dirty, moved, wpc, cand, hashes,
                   vk, ppc, rev, prep, late, stop, closed, pending, mixed, bad>>

(* A start on a refused config or key file exits before any watcher exists. *)
BootExit ==
    /\ wpc' = "done" /\ boot' = "done"

BootRegister ==
    /\ boot = "register"
    /\ \E n \in {"ok", "dead"} : notify' = n
    /\ boot' = IF Break = "register_after_read" THEN "baseline" ELSE "aux"
    /\ UNCHANGED <<sc, disk, writes, pub, checked, held, watched, proc, cpaths,
                   failed, lost, wake, dirty, moved, wpc, cand, hashes, vk, ppc,
                   rev, prep, late, stop, closed, pending, mixed, bad>>

BootReadAux ==
    /\ boot = "aux"
    /\ IF held.c \in {"A", "B", "N"} /\ disk[AuxOf(held.c)] # "bad"
       THEN /\ held' = [held EXCEPT !.k = disk[AuxOf(held.c)]]
            /\ boot' = IF Break = "register_after_read" THEN "register" ELSE "baseline"
            /\ watched' = {"cfg", AuxOf(held.c)}
            /\ UNCHANGED wpc
       ELSE BootExit /\ UNCHANGED <<held, watched>>
    /\ UNCHANGED <<sc, disk, writes, pub, checked, proc, cpaths, notify, failed,
                   lost, wake, dirty, moved, cand, hashes, vk, ppc, rev, prep,
                   late, stop, closed, pending, mixed, bad>>

(* `into_watcher` hashes the kept bytes; `finish` drops them. *)
BootBaseline ==
    /\ boot = "baseline"
    /\ LET a == AuxOf(held.c) IN
       /\ proc' = [p \in Paths |->
            IF p \notin {"cfg", a} THEN "u"
            ELSE IF Break = "baseline_from_disk" THEN disk[p]
            ELSE IF p = "cfg" THEN held.c ELSE held.k]
       /\ pub' = held /\ checked' = held
       /\ bad' = Flag("startup", notify = "ok" /\ disk[a] # held.k /\ ~wake)
                 \cup (IF proc'["cfg"] # held.c \/ proc'[a] # held.k THEN {"baseline"} ELSE {})
    /\ boot' = "done" /\ wpc' = "idle"
    /\ UNCHANGED <<sc, disk, writes, held, watched, cpaths, notify, failed, lost,
                   wake, dirty, moved, cand, hashes, vk, ppc, rev, prep, late,
                   stop, closed, pending, mixed>>

(* The OS watch breaks: `report_notify_error`. *)
NotifyFail ==
    /\ sc = "run" /\ notify = "ok" /\ ~failed /\ writes = 2
    /\ notify' = "dead" /\ failed' = TRUE
    /\ UNCHANGED <<sc, disk, writes, pub, checked, held, boot, watched, proc,
                   cpaths, lost, wake, dirty, moved, wpc, cand, hashes, vk, ppc,
                   rev, prep, late, stop, closed, pending, mixed, bad>>

(* `on_wake` *)
Wake ==
    /\ wpc = "idle" /\ wake /\ ~stop
    /\ wpc' = "quiet" /\ dirty' = FALSE
    /\ UNCHANGED <<sc, disk, writes, pub, checked, held, boot, watched, proc,
                   cpaths, notify, failed, lost, wake, moved, cand, hashes, vk,
                   ppc, rev, prep, late, stop, closed, pending, mixed, bad>>

(* `on_tick`: retry a failed registration, then `poll_check`. *)
Tick ==
    /\ wpc = "idle" /\ ~stop
    /\ failed \/ PollDiff
    /\ IF failed /\ Break # "no_retry"
       THEN failed' = FALSE /\ notify' = "ok"
       ELSE UNCHANGED <<failed, notify>>
    /\ bad' = Flag("retry", failed /\ Break = "no_retry")
    /\ IF PollDiff
       THEN wpc' = "quiet" /\ dirty' = FALSE
       ELSE UNCHANGED <<wpc, dirty>>
    /\ UNCHANGED <<sc, disk, writes, pub, checked, held, boot, watched, proc,
                   cpaths, lost, wake, moved, cand, hashes, vk, ppc, rev, prep,
                   late, stop, closed, pending, mixed>>

(* `wait_quiet`: an event restarts it, otherwise the stamps are recorded. *)
Quiet ==
    /\ wpc = "quiet" /\ ~stop
    /\ IF dirty
       THEN dirty' = FALSE /\ UNCHANGED <<wpc, moved>>
       ELSE wpc' = "gap" /\ moved' = FALSE /\ UNCHANGED dirty
    /\ UNCHANGED <<sc, disk, writes, pub, checked, held, boot, watched, proc,
                   cpaths, notify, failed, lost, wake, cand, hashes, vk, ppc,
                   rev, prep, late, stop, closed, pending, mixed, bad>>

(* `apply`: take the service lock, read and hash, compare stamps and window. *)
ApplyRead ==
    /\ wpc = "gap" /\ ~stop /\ ~PatchLocked
    /\ IF moved \/ dirty
       THEN /\ wpc' = "quiet" /\ dirty' = FALSE
            /\ UNCHANGED <<cand, hashes>>
       ELSE /\ cand' = disk.cfg
            /\ hashes' = [p \in Paths |->
                 IF p \in watched \/ (disk.cfg # "X" /\ p = AuxOf(disk.cfg))
                 THEN disk[p] ELSE "u"]
            /\ wpc' = "validate" /\ UNCHANGED dirty
    /\ UNCHANGED <<sc, disk, writes, pub, checked, held, boot, watched, proc,
                   cpaths, notify, failed, lost, wake, moved, vk, ppc, rev,
                   prep, late, stop, closed, pending, mixed, bad>>

(* `prepare_from` reads the key files again. Even a failed validation
   replaces the preliminary fingerprint with what validation actually saw. *)
ApplyValidate ==
    /\ wpc = "validate"
    /\ vk' = IF cand = "X" THEN "-" ELSE disk[AuxOf(cand)]
    /\ hashes' = IF cand = "X" \/ Break = "revert_files" THEN hashes
                 ELSE [hashes EXCEPT ![AuxOf(cand)] = vk']
    /\ wpc' = "commit"
    /\ UNCHANGED <<sc, disk, writes, pub, checked, held, boot, watched, proc,
                   cpaths, notify, failed, lost, wake, dirty, moved, cand,
                   ppc, rev, prep, late, stop, closed, pending, mixed, bad>>

(* `handle_config_from`/`publish_if` under lock. Release it before refreshing targets. *)
ApplyCommit ==
    /\ wpc = "commit"
    /\ LET current == /\ (~dirty \/ Break = "no_generation_veto")
                      /\ (~stop \/ Break = "no_stop_veto")
           parsed == cand # "X"
           accepted ==
             /\ parsed
             /\ (cand # "R" \/ Break = "skip_restart_check")
             /\ (vk # "bad" \/ Break = "publish_invalid")
           next == [c |-> cand, k |-> vk]
           shown == IF Break = "torn_publish" THEN [c |-> cand, k |-> pub.k] ELSE next
           newpaths == IF parsed /\ (accepted \/ Break # "no_candidate_paths")
                       THEN {AuxOf(cand)} ELSE cpaths
           newpub == IF current /\ accepted THEN shown ELSE pub
       IN /\ pub' = newpub
          /\ checked' = IF current /\ accepted THEN next ELSE checked
          /\ mixed' = IF current /\ parsed THEN vk # hashes[AuxOf(cand)] ELSE mixed
          /\ IF current
             THEN /\ cpaths' = newpaths
                  /\ UNCHANGED <<watched, proc>>
                  /\ pending' = FALSE
             ELSE UNCHANGED <<cpaths, watched, proc, pending>>
          /\ bad' = bad
               \cup (IF current /\ dirty THEN {"stale"} ELSE {})
               \cup (IF current /\ parsed /\ AuxOf(cand) \notin newpaths THEN {"unwatched"} ELSE {})
               \cup (IF stop /\ newpub # pub THEN {"stopped"} ELSE {})
    /\ wake' = dirty
    /\ wpc' = IF (~dirty \/ Break = "no_generation_veto") /\ (~stop \/ Break = "no_stop_veto") THEN "refresh" ELSE "idle"
    /\ cand' = "-" /\ UNCHANGED hashes /\ vk' = "-"
    /\ UNCHANGED <<sc, disk, writes, held, boot, notify, failed, lost, dirty,
                   moved, ppc, rev, prep, late, stop, closed>>

Refresh ==
    /\ wpc = "refresh" /\ ~PatchLocked
    /\ watched' = {"cfg", AuxOf(pub.c)} \cup cpaths
    /\ proc' = [p \in Paths |-> IF p \in watched' THEN hashes[p] ELSE "u"]
    /\ hashes' = NoHashes /\ wpc' = "idle"
    /\ UNCHANGED <<sc,disk,writes,pub,checked,held,boot,cpaths,notify,failed,lost,wake,
                   dirty,moved,cand,vk,ppc,rev,prep,late,stop,closed,pending,mixed,bad>>

WatcherExit ==
    /\ stop /\ wpc \in {"idle", "quiet", "gap"}
    /\ wpc' = "done"
    /\ UNCHANGED <<sc, disk, writes, pub, checked, held, boot, watched, proc,
                   cpaths, notify, failed, lost, wake, dirty, moved, cand,
                   hashes, vk, ppc, rev, prep, late, stop, closed, pending, mixed,
                   bad>>

(* The client reads the revision (`ConfigEditService::get`). *)
PatchGet ==
    /\ sc = "edit" /\ ppc = "off" /\ ~WatcherLocked
    /\ rev' = disk.cfg /\ ppc' = "ready"
    /\ UNCHANGED <<sc, disk, writes, pub, checked, held, boot, watched, proc,
                   cpaths, notify, failed, lost, wake, dirty, moved, wpc, cand,
                   hashes, vk, prep, late, stop, closed, pending, mixed, bad>>

(* `patch` steps 1-8: lock, closed, revision, verify the file and the edit. *)
PatchStart ==
    /\ ppc = "ready" /\ ~WatcherLocked
    /\ \E next \in {"A", "B"} \ {rev} :
         LET valid == /\ disk.cfg = rev /\ rev \in {"A", "B"}
                      /\ disk[AuxOf(rev)] # "bad" /\ disk[AuxOf(next)] # "bad"
         IN /\ IF valid /\ (~closed \/ Break = "no_closed_check")
                  /\ ~(stop /\ Break = "reject_grace")
               THEN /\ prep' = [c |-> next, k |-> disk[AuxOf(next)]]
                    /\ ppc' = "temp"
               ELSE ppc' = "done" /\ UNCHANGED prep
            /\ bad' = Flag("grace", stop /\ ~closed /\ valid /\ ppc' # "temp")
    /\ UNCHANGED <<sc, disk, writes, pub, checked, held, boot, watched, proc,
                   cpaths, notify, failed, lost, wake, dirty, moved, wpc, cand,
                   hashes, vk, rev, late, stop, closed, pending, mixed>>

(* Creation, write, flush and sync have the same observable success boundary.
   Only the original file is in disk. An external save is a separate step. *)
PatchTemp ==
    /\ ppc = "temp" /\ ppc' = "check"
    /\ UNCHANGED <<sc, disk, writes, pub, checked, held, boot, watched, proc,
                   cpaths, notify, failed, lost, wake, dirty, moved, wpc, cand,
                   hashes, vk, rev, prep, late, stop, closed, pending, mixed, bad>>

PatchFailed ==
    /\ ppc \in {"temp", "rename"}
    /\ disk' = IF ppc = "rename" /\ Break = "lose_file_on_rename_error"
               THEN [disk EXCEPT !.cfg = "X"] ELSE disk
    /\ pub' = IF ppc = "temp" /\ Break = "publish_failed_temp" THEN prep ELSE pub
    /\ ppc' = "done" /\ prep' = NoPair /\ late' = FALSE /\ rev' = "-"
    /\ bad' = Flag("failedEdit", disk' # disk \/ pub' # pub)
    /\ UNCHANGED <<sc, writes, checked, held, boot, watched, proc, cpaths, notify,
                   failed, lost, wake, dirty, moved, wpc, cand, hashes, vk,
                   stop, closed, pending, mixed>>

(* `replace_file`: the temp file is synced, then the revision is read again. *)
PatchCheck ==
    /\ ppc = "check"
    /\ ppc' = IF disk.cfg = rev \/ Break = "skip_final_check" THEN "rename" ELSE "done"
    /\ UNCHANGED <<sc, disk, writes, pub, checked, held, boot, watched, proc,
                   cpaths, notify, failed, lost, wake, dirty, moved, wpc, cand,
                   hashes, vk, rev, prep, late, stop, closed, pending, mixed, bad>>

(* `fs::rename`. A save after the check is outside the guarantee (`late`). *)
PatchRename ==
    /\ ppc = "rename"
    /\ disk' = [disk EXCEPT !.cfg = prep.c]
    /\ Event("cfg")
    /\ moved' = TRUE
    /\ bad' = bad
         \cup (IF disk.cfg # rev /\ ~late THEN {"clobber"} ELSE {})
         \cup (IF closed THEN {"closed"} ELSE {})
    /\ ppc' = "commit"
    /\ UNCHANGED <<sc, writes, pub, checked, held, boot, watched, proc, cpaths,
                   notify, failed, wpc, cand, hashes, vk, rev, prep, late, stop,
                   closed, pending, mixed>>

(* Mark the save under the same lock as publication. `Refresh` cannot
   consume it, even when a prior `ApplyCommit` is still awaiting refresh. *)
PatchCommit ==
    /\ ppc = "commit"
    /\ pub' = IF stop /\ Break = "skip_grace_commit" THEN pub ELSE prep
    /\ checked' = prep
    /\ bad' = Flag("grace", stop /\ pub' # prep)
    /\ pending' = (Break # "revert_patch") /\ mixed' = FALSE
    /\ ppc' = "done" /\ prep' = NoPair /\ late' = FALSE /\ rev' = "-"
    /\ UNCHANGED <<sc, disk, writes, held, boot, watched, proc, cpaths, notify,
                   failed, lost, wake, dirty, moved, wpc, cand, hashes, vk,
                   stop, closed>>

(* `watch_stop.send_replace(true)` *)
Stop ==
    /\ sc \in {"run", "edit"} /\ ~stop /\ boot = "done"
    /\ stop' = TRUE
    /\ UNCHANGED <<sc, disk, writes, pub, checked, held, boot, watched, proc,
                   cpaths, notify, failed, lost, wake, dirty, moved, wpc, cand,
                   hashes, vk, ppc, rev, prep, late, closed, pending, mixed, bad>>

(* `ReloadService::close` after the watch task ended. *)
Close ==
    /\ sc = "edit" /\ stop /\ wpc = "done" /\ ~closed /\ ~PatchLocked
    /\ closed' = TRUE
    /\ UNCHANGED <<sc, disk, writes, pub, checked, held, boot, watched, proc,
                   cpaths, notify, failed, lost, wake, dirty, moved, wpc, cand,
                   hashes, vk, ppc, rev, prep, late, stop, pending, mixed, bad>>

(* Terminal: the watcher ended and no edit is in progress, or a start has     *)
(* settled and nothing can change any more.                                  *)
Done ==
    /\ \/ wpc = "done" /\ ~PatchLocked
       \/ sc = "startup" /\ wpc = "idle" /\ writes = 0 /\ ~wake /\ ~PollDiff
    /\ UNCHANGED vars

Next ==
    \/ External
    \/ BootReadConfig \/ BootRegister \/ BootReadAux \/ BootBaseline
    \/ NotifyFail \/ Wake \/ Tick \/ Quiet
    \/ ApplyRead \/ ApplyValidate \/ ApplyCommit \/ Refresh \/ WatcherExit
    \/ PatchGet \/ PatchStart \/ PatchTemp \/ PatchCheck \/ PatchRename \/ PatchCommit
    \/ PatchFailed
    \/ Stop \/ Close \/ Done

(***************************************************************************)
(* Properties                                                              *)
(***************************************************************************)
Quiescent ==
    /\ wpc = "idle" /\ ~stop /\ ~wake /\ ~failed /\ ~PollDiff
    /\ ppc \in {"off", "ready", "done"}

ValidDisk == disk.cfg \in {"A", "B", "N"} /\ disk[AuxOf(disk.cfg)] # "bad"

Converged == (Quiescent /\ ValidDisk) => pub = [c |-> disk.cfg, k |-> disk[AuxOf(disk.cfg)]]
PatchConverged == sc = "edit" => Converged
FileConverged == sc # "edit" => Converged
StartupBytes == "baseline" \notin bad
CandidateWatched == "unwatched" \notin bad

NeverInvalid == pub.c \in {"A", "B", "N"} /\ pub.k # "bad"
Atomic == pub = checked
NoStaleCommit == "stale" \notin bad
NoPublishAfterStop == "stopped" \notin bad
NoWriteAfterClose == "closed" \notin bad
GraceEdit == "grace" \notin bad
FailedEditPreservesState == "failedEdit" \notin bad
NoClobber == "clobber" \notin bad
StartupQueued == "startup" \notin bad
RetryHeals == "retry" \notin bad
=============================================================================
