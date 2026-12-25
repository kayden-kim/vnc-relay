--------------------------- MODULE RelayRegistry ---------------------------
(***************************************************************************)
(* The relay registry (`RelayRuntime` in crates/app/src/relay.rs) while    *)
(* connections match and start sessions, the deny list changes, an         *)
(* administrator terminates a session, and the process shuts down.         *)
(*                                                                         *)
(* One action is one critical section of the registry lock                 *)
(* (`RelayRuntime::lock`). Code that also reads the deny list holds the    *)
(* settings read lock around that section, and `Cell::publish_if` needs    *)
(* the write lock, so a deny list and the registry change it leads to are  *)
(* one step. Code that also holds a session control lock is one step too:  *)
(* every other user of those fields takes the same lock first.             *)
(* Between two actions of one task, any other task can run.                *)
(*                                                                         *)
(* A session is named by the connection whose task runs `run_pair`. Values *)
(* that no code reads again go back to their first value, so that TLC does *)
(* not count the same situation twice.                                     *)
(***************************************************************************)
\* fault: no_check_after_activation BlockReachesEveryone Matching
\* fault: check_before_activation BlockReachesEveryone Matching
\* fault: close_before_publish BlockReachesEveryone Matching
\* fault: waiter_not_flagged BlockReachesEveryone Matching
\* fault: deny_without_wake NoLostWake Matching
\* fault: match_trusts_flag DeniedNeverMatches Matching
\* fault: activate_ignores_shutdown NoLateSession Matching
\* fault: claim_guard_ignores_owner OneOccupant Matching
\* fault: owner_loss_without_completion TerminationAnswered Sessions
EXTENDS Naturals, FiniteSets

CONSTANTS
    Servers, Viewers,   \* Mode II connections. All use the same relay ID.
    Mode1,              \* Mode I Viewers. They have a target, not a relay ID.
    OnA,                \* Connections from address "a". The others use "b".
    MaxPublish,         \* How many times the deny list can change.
    WithAdmin, WithShutdown,
    Break,              \* "none", or a defect that the check must catch.
    None

VARIABLES
    deny,       \* The published deny list: a set of addresses.
    published,  \* How many times it changed.
    reload,     \* `ReloadService::commit_if`: "idle", "flag", or "close".
    todo,       \* `close_denied`: sessions collected and not yet closed.
    lifecycle,  \* "running", "grace", or "force".
    table,      \* `State.matching`: who occupies the relay ID.
    entry,      \* `State.waiting`: the waiting connection, or None.
    active,     \* `State.active`: the sessions in the registry.
    pc,         \* Where the task of each connection is.
    peer,       \* The waiter that this connection matched, or None.
    awake,      \* False while the `wait` task sleeps until someone wakes it.
    due,        \* The W of this waiter has passed.
    closing,    \* `SessionHandle.closing`, set with its close command.
    admin,      \* `request_terminate`: "idle", "found", "waiting", or "none".
    target,     \* The session that the administrator chose.
    result      \* Its `SessionHandle.completion`: "none", "ok", or "err".

vars == <<deny, published, reload, todo, lifecycle, table, entry, active, pc,
          peer, awake, due, closing, admin, target, result>>

Mode2 == Servers \cup Viewers
Conns == Mode2 \cup Mode1
Addr(c) == IF c \in OnA THEN "a" ELSE "b"
SameRole(c, d) == (c \in Servers) = (d \in Servers)
Free == [kind |-> "none", who |-> None]

\* The deny list denies the Viewer or the Mode II Server (`close_if_denied`).
DeniedSession(s) ==
    \/ Addr(s) \in deny
    \/ peer[s] # None /\ Addr(peer[s]) \in deny

Init ==
    /\ deny = {} /\ published = 0 /\ reload = "idle" /\ todo = {}
    /\ lifecycle = "running"
    /\ table = Free /\ entry = None /\ active = {}
    /\ pc = [c \in Conns |-> "new"]
    /\ peer = [c \in Conns |-> None]
    /\ awake = [c \in Conns |-> TRUE]
    /\ due = [c \in Conns |-> FALSE]
    /\ closing = [c \in Conns |-> FALSE]
    /\ admin = "idle" /\ target = None /\ result = "none"

\* `start_close_locked`: no command once the session closes or Force is set.
StartClose(s) ==
    closing' = [closing EXCEPT ![s] = @ \/ lifecycle # "force"]

-----------------------------------------------------------------------------
(* matching.rs `dispatch`: registration, inside `with_current` and one lock. *)

\* The waiter that this arrival must remove first: flagged, denied by the
\* current list, or past its W.
Stale ==
    /\ entry # None
    /\ \/ entry.denied
       \/ Addr(entry.conn) \in deny /\ Break # "match_trusts_flag"
       \/ due[entry.conn]

Arrive(c) ==
    /\ pc[c] = "new"
    /\ UNCHANGED <<deny, published, reload, todo, lifecycle, active,
                   closing, result, admin, target>>
    /\ IF lifecycle # "running" \/ Addr(c) \in deny
       THEN /\ pc' = [pc EXCEPT ![c] = "closed"]
            /\ UNCHANGED <<table, entry, peer, awake, due>>
       ELSE IF table = Free \/ Stale
       THEN \* Take the place of nobody, or of a waiter that had to leave.
            /\ table' = [kind |-> "waiting", who |-> c]
            /\ entry' = [conn |-> c, denied |-> FALSE]
            /\ pc' = [pc EXCEPT ![c] = "waiting"]
            /\ awake' = IF Stale THEN [awake EXCEPT ![entry.conn] = TRUE] ELSE awake
            /\ due' = IF Stale THEN [due EXCEPT ![entry.conn] = FALSE] ELSE due
            /\ UNCHANGED peer
       ELSE IF entry # None /\ ~SameRole(c, entry.conn)
       THEN /\ table' = [kind |-> "claimed", who |-> c]
            /\ entry' = None
            /\ peer' = [peer EXCEPT ![c] = entry.conn]
            /\ pc' = [pc EXCEPT ![c] = "claimed"]
            /\ awake' = [awake EXCEPT ![entry.conn] = TRUE]
            /\ UNCHANGED due
       ELSE \* `duplicate_id`
            /\ pc' = [pc EXCEPT ![c] = "closed"]
            /\ UNCHANGED <<table, entry, peer, awake, due>>

(* matching.rs `wait`: one poll of the waiting task. *)
Owns(c) == entry # None /\ entry.conn = c

LeaveWaiting(c) ==
    /\ table' = Free
    /\ entry' = None
    /\ pc' = [pc EXCEPT ![c] = "leaving"]
    /\ due' = [due EXCEPT ![c] = FALSE]

Poll(c) ==
    /\ pc[c] = "waiting" /\ awake[c]
    /\ IF ~Owns(c)
       THEN pc' = [pc EXCEPT ![c] = "leaving"] /\ UNCHANGED <<table, entry, awake, due>>
       ELSE IF lifecycle # "running" \/ entry.denied \/ due[c]
       THEN LeaveWaiting(c) /\ UNCHANGED awake
       ELSE awake' = [awake EXCEPT ![c] = FALSE] /\ UNCHANGED <<table, entry, pc, due>>
    /\ UNCHANGED <<deny, published, reload, todo, lifecycle, active, peer,
                   closing, result, admin, target>>

\* The waiting socket ends or fails. This wakes the task, and its poll removes
\* the entry. A cancelled task does the same through `WaitingGuard`.
WaitingSocketEnds(c) ==
    /\ pc[c] = "waiting" /\ Owns(c)
    /\ LeaveWaiting(c)
    /\ awake' = [awake EXCEPT ![c] = TRUE]
    /\ UNCHANGED <<deny, published, reload, todo, lifecycle, active, peer,
                   closing, result, admin, target>>

\* W passes, for a waiter or for the waiter of a claimed pair: the pair keeps
\* that deadline, also after the task of the waiter has ended.
WaitPasses(c) ==
    /\ ~due[c]
    /\ Owns(c) \/ \E owner \in Mode2 : pc[owner] = "claimed" /\ peer[owner] = c
    /\ due' = [due EXCEPT ![c] = TRUE]
    /\ awake' = [awake EXCEPT ![c] = TRUE]
    /\ UNCHANGED <<deny, published, reload, todo, lifecycle, table, entry,
                   active, pc, peer, closing, result, admin, target>>

\* `WaitingGuard` and `ClaimGuard` drop when `dispatch` ends. Both compare the
\* connection, so they never touch a later occupant of the ID.
DropGuards(c) ==
    /\ pc[c] = "leaving"
    /\ pc' = [pc EXCEPT ![c] = "closed"]
    /\ table' = IF table.kind = "claimed"
                   /\ (table.who = c \/ Break = "claim_guard_ignores_owner")
                THEN Free ELSE table
    /\ UNCHANGED <<deny, published, reload, todo, lifecycle, entry, active,
                   peer, awake, due, closing, result, admin, target>>

-----------------------------------------------------------------------------
(* target.rs `dispatch`: Mode I. The deny list and the lifecycle are read    *)
(* in two separate critical sections, then the target connects.              *)
CheckTarget(c) ==
    /\ c \in Mode1 /\ pc[c] = "new"
    /\ pc' = [pc EXCEPT ![c] = IF Addr(c) \in deny THEN "closed" ELSE "admit"]
    /\ UNCHANGED <<deny, published, reload, todo, lifecycle, table, entry,
                   active, peer, awake, due, closing, result, admin, target>>

Admit(c) ==
    /\ pc[c] = "admit"
    /\ pc' = [pc EXCEPT ![c] = IF lifecycle = "running" THEN "connecting" ELSE "closed"]
    /\ UNCHANGED <<deny, published, reload, todo, lifecycle, table, entry,
                   active, peer, awake, due, closing, result, admin, target>>

ConnectFails(c) ==
    /\ pc[c] = "connecting"
    /\ pc' = [pc EXCEPT ![c] = "closed"]
    /\ UNCHANGED <<deny, published, reload, todo, lifecycle, table, entry,
                   active, peer, awake, due, closing, result, admin, target>>

-----------------------------------------------------------------------------
(* relay.rs `run_pair`.                                                      *)

\* The defect "check_before_activation" looks at the deny list too early.
Ready(c) ==
    IF Break = "check_before_activation"
    THEN pc[c] = "checked"
    ELSE pc[c] \in {"claimed", "connecting"}

CheckEarly(c) ==
    /\ Break = "check_before_activation"
    /\ pc[c] \in {"claimed", "connecting"}
    /\ pc' = [pc EXCEPT ![c] = "checked"]
    /\ IF DeniedSession(c) THEN StartClose(c) ELSE UNCHANGED closing
    /\ UNCHANGED <<deny, published, reload, todo, lifecycle, table, entry,
                   active, peer, awake, due, result, admin, target>>

\* Activation reads the lifecycle, the claim, and W under the registry lock.
\* It does not read the deny list.
Activate(c) ==
    /\ Ready(c)
    /\ LET claimed == table = [kind |-> "claimed", who |-> c]
           starts  == /\ lifecycle = "running" \/ Break = "activate_ignores_shutdown"
                      /\ c \in Mode2 => claimed /\ ~due[peer[c]]
       IN IF starts
          THEN /\ active' = active \cup {c}
               /\ table' = IF c \in Mode2 THEN [kind |-> "session", who |-> c] ELSE table
               /\ pc' = [pc EXCEPT ![c] =
                      IF Break = "check_before_activation" THEN "engine" ELSE "check"]
               /\ UNCHANGED peer
          ELSE /\ table' = IF claimed THEN Free ELSE table
               /\ pc' = [pc EXCEPT ![c] = IF c \in Mode2 THEN "leaving" ELSE "closed"]
               /\ peer' = [peer EXCEPT ![c] = None]
               /\ UNCHANGED active
    /\ due' = [d \in Conns |-> due[d] /\ d # peer[c]]
    /\ UNCHANGED <<deny, published, reload, todo, lifecycle, entry, awake,
                   closing, result, admin, target>>

\* `close_if_denied` right after the session is registered.
CheckAfterActivation(c) ==
    /\ pc[c] = "check"
    /\ pc' = [pc EXCEPT ![c] = "engine"]
    /\ IF DeniedSession(c) /\ Break # "no_check_after_activation"
       THEN StartClose(c)
       ELSE UNCHANGED closing
    /\ UNCHANGED <<deny, published, reload, todo, lifecycle, table, entry,
                   active, peer, awake, due, result, admin, target>>

\* One poll of the session engine leaves Active: a command, Force, G, or the
\* end of a socket. The relay ID stays occupied until `Finish`.
EngineCloses(c) ==
    /\ pc[c] = "engine"
    /\ pc' = [pc EXCEPT ![c] = "closing"]
    /\ closing' = [closing EXCEPT ![c] = TRUE]
    /\ UNCHANGED <<deny, published, reload, todo, lifecycle, table, entry,
                   active, peer, awake, due, result, admin, target>>

Release(c, outcome) ==
    /\ active' = active \ {c}
    /\ table' = IF table = [kind |-> "session", who |-> c] THEN Free ELSE table
    /\ result' = IF target = c THEN outcome ELSE result
    /\ pc' = [pc EXCEPT ![c] = IF c \in Mode2 THEN "leaving" ELSE "closed"]
    /\ peer' = [peer EXCEPT ![c] = None]
    /\ closing' = [closing EXCEPT ![c] = FALSE]
    /\ UNCHANGED <<deny, published, reload, todo, lifecycle, entry, awake, due,
                   admin, target>>

\* The end of `run_pair`, after both sockets and L places are released.
Finish(c) == pc[c] = "closing" /\ Release(c, "ok")

\* The session task is cancelled: `Drop for ActiveGuard`.
OwnerLost(c) ==
    /\ pc[c] \in {"engine", "closing"}
    /\ Release(c, IF Break = "owner_loss_without_completion" THEN "none" ELSE "err")

-----------------------------------------------------------------------------
(* reload/service.rs `commit_if`, then relay.rs `close_denied`. One reload   *)
(* runs at a time: its callers hold the reload service lock.                 *)
Publish ==
    /\ reload = "idle" /\ published < MaxPublish
    /\ \E next \in SUBSET {"a", "b"} \ {deny} : deny' = next
    /\ published' = published + 1
    /\ reload' = IF Break = "close_before_publish" THEN "idle" ELSE "flag"
    /\ UNCHANGED <<todo, lifecycle, table, entry, active, pc, peer, awake, due,
                   closing, result, admin, target>>

\* `close_denied`: one registry lock flags the waiter and collects sessions.
FlagDenied ==
    /\ reload = "flag"
    /\ LET hit == /\ entry # None
                  /\ Addr(entry.conn) \in deny
                  /\ Break # "waiter_not_flagged"
           found == {s \in active : DeniedSession(s)}
       IN /\ entry' = IF hit THEN [entry EXCEPT !.denied = TRUE] ELSE entry
          /\ awake' = IF hit /\ Break # "deny_without_wake"
                      THEN [awake EXCEPT ![entry.conn] = TRUE] ELSE awake
          /\ todo' = found
          /\ reload' = IF found = {} THEN "idle" ELSE "close"
    /\ UNCHANGED <<deny, published, lifecycle, table, active, pc, peer, due,
                   closing, result, admin, target>>

\* `close_if_denied` for one collected session. It can have ended by now.
CloseCollected(s) ==
    /\ reload = "close" /\ s \in todo
    /\ todo' = todo \ {s}
    /\ reload' = IF todo = {s} THEN "idle" ELSE "close"
    /\ IF s \in active /\ DeniedSession(s)
       THEN StartClose(s)
       ELSE UNCHANGED closing
    /\ UNCHANGED <<deny, published, lifecycle, table, entry, active, pc, peer,
                   awake, due, result, admin, target>>

-----------------------------------------------------------------------------
(* relay.rs `request_terminate`: find the control, then use it.              *)
FindSession(s) ==
    /\ WithAdmin /\ admin = "idle" /\ s \in active
    /\ admin' = "found" /\ target' = s
    /\ UNCHANGED <<deny, published, reload, todo, lifecycle, table, entry,
                   active, pc, peer, awake, due, closing, result>>

Terminate ==
    /\ admin = "found"
    /\ IF result # "none"
       THEN admin' = "none" /\ UNCHANGED closing
       ELSE admin' = "waiting" /\ StartClose(target)
    /\ UNCHANGED <<deny, published, reload, todo, lifecycle, table, entry,
                   active, pc, peer, awake, due, result, target>>

(* relay.rs `begin_shutdown`, `force_locked`. Every waiting task wakes.      *)
Shutdown ==
    /\ WithShutdown
    /\ \/ lifecycle = "running" /\ lifecycle' \in {"grace", "force"}
       \/ lifecycle = "grace" /\ lifecycle' = "force"
    /\ awake' = [c \in Conns |-> TRUE]
    /\ UNCHANGED <<deny, published, reload, todo, table, entry, active, pc,
                   peer, due, closing, result, admin, target>>

\* Every task ended. Not a deadlock.
Done ==
    /\ \A c \in Conns : pc[c] = "closed"
    /\ UNCHANGED vars

Next ==
    \/ \E c \in Mode2 : \/ Arrive(c) \/ Poll(c) \/ WaitingSocketEnds(c)
                        \/ WaitPasses(c) \/ DropGuards(c)
    \/ \E c \in Mode1 : CheckTarget(c) \/ Admit(c) \/ ConnectFails(c)
    \/ \E c \in Conns : \/ CheckEarly(c) \/ Activate(c) \/ CheckAfterActivation(c)
                        \/ EngineCloses(c) \/ Finish(c) \/ OwnerLost(c)
                        \/ CloseCollected(c) \/ FindSession(c)
    \/ Publish \/ FlagDenied \/ Terminate \/ Shutdown \/ Done

Spec == Init /\ [][Next]_vars

-----------------------------------------------------------------------------
(* What must hold.                                                           *)

\* Once a deny list change has been carried out, every waiting connection and
\* every session of a denied address has been told to close.
BlockReachesEveryone ==
    reload = "idle" =>
        /\ entry # None /\ Addr(entry.conn) \in deny => entry.denied
        /\ \A s \in active :
              pc[s] # "check" /\ DeniedSession(s) => closing[s] \/ lifecycle = "force"

\* A denied waiter is never matched, even before `close_denied` reaches it.
DeniedNeverMatches ==
    [][\A c \in Mode2 : pc[c] # "claimed" /\ pc'[c] = "claimed" =>
          Addr(c) \notin deny /\ Addr(peer'[c]) \notin deny]_vars

\* A waiting task that has a reason to leave is never left asleep.
NoLostWake ==
    entry # None /\ (entry.denied \/ due[entry.conn] \/ lifecycle # "running")
        => awake[entry.conn]

\* The relay ID has one occupant, and the registry agrees on who it is. So two
\* sessions never share an ID, and a task never loses the pair it claimed.
OneOccupant ==
    /\ (entry # None) = (table.kind = "waiting")
    /\ entry # None => table.who = entry.conn /\ pc[entry.conn] = "waiting"
    /\ \A c \in Mode2 : pc[c] = "claimed" => table = [kind |-> "claimed", who |-> c]
    /\ \A s \in active \cap Mode2 : table = [kind |-> "session", who |-> s]

\* No session starts after shutdown begins.
NoLateSession == [][active' \subseteq active \/ lifecycle = "running"]_vars

\* An accepted termination request always gets an answer when the session ends.
TerminationAnswered ==
    admin = "waiting" /\ target \notin active => result # "none"
=============================================================================
