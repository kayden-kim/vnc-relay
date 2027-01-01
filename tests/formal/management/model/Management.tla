--------------------------- MODULE Management ---------------------------
EXTENDS Naturals
CONSTANT Break
\* fault: expired_accept LiveAcceptance
\* fault: unbounded_idle AbsoluteBound
\* fault: bypass_limit Lockout
\* fault: report_early Completion
\* fault: release_on_disconnect SlotHeld
\* fault: no_csrf CsrfBeforeEffect Access
\* fault: clear_all LogoutIsolation Access
\* fault: keep_prior ReplacesPrior Access
\* fault: reveal_unknown SameRefusal Access
\* fault: retain_restart FreshProcess Access
\* fault: public_query ProtectedRead Access
\* fault: touch_poll PollLeavesIdle Access
\* fault: early_lock FailureWindow Limits
\* fault: keep_boundary FailureWindow Limits
\* fault: ignore_source BothKeys Limits
\* fault: ignore_account BothKeys Limits
VARIABLE sample
VARIABLES slot, connected, busy
VARIABLES t, failAt, lockedUntil, token, idle, absolute, request, acceptedLate,
          bypassed, initiated, outcome, response
workers == <<slot,connected,busy>>
vars == <<t, failAt, lockedUntil, token, idle, absolute, request, acceptedLate,
          bypassed, initiated, outcome, response>>
CoreInit == /\ t = 0 /\ failAt = 0 /\ lockedUntil = 0 /\ token = "none"
        /\ idle = 0 /\ absolute = 0 /\ request = "new" /\ acceptedLate = FALSE
        /\ bypassed = FALSE /\ initiated = FALSE /\ outcome = "pending" /\ response = "none"
        /\ slot \in {"queued","session"} /\ connected = TRUE /\ busy = FALSE
Submit == /\ slot = "queued" /\ slot' = "held" /\ busy' = TRUE /\ UNCHANGED connected
Disconnect == /\ slot \in {"queued","held"} /\ connected /\ connected' = FALSE
              /\ slot' = IF slot = "queued" \/ Break = "release_on_disconnect" THEN "free" ELSE slot
              /\ UNCHANGED busy
FinishJob == /\ busy /\ slot' = "free" /\ busy' = FALSE /\ UNCHANGED connected
Live == token = "current" /\ t < idle /\ t < absolute
Tick == /\ t < 6 /\ t' = t+1
        /\ UNCHANGED <<failAt,lockedUntil,token,idle,absolute,request,acceptedLate,bypassed,initiated,outcome,response>>
\* One account and one source: both scopes have the same threshold and clock.
\* failAt stores the first failure's window end. Password check finishes before this lock.
Attempt(ok) ==
    /\ token = "none" /\ t <= 2
    /\ IF lockedUntil > t /\ Break # "bypass_limit"
       THEN UNCHANGED <<token,idle,absolute,failAt,lockedUntil,bypassed>>
       ELSE IF ok
            THEN /\ token' = "current" /\ idle' = t+2 /\ absolute' = t+3
                 /\ bypassed' = (t < lockedUntil) /\ UNCHANGED <<failAt,lockedUntil>>
            ELSE /\ failAt' = IF t < failAt THEN 0 ELSE t+2
                 /\ lockedUntil' = IF t < failAt THEN t+2 ELSE 0
                 /\ UNCHANGED <<token,idle,absolute,bypassed>>
    /\ UNCHANGED <<t,request,acceptedLate,initiated,outcome,response>>
Authorize == /\ request = "new" /\ Live /\ request' = "csrf"
             /\ UNCHANGED <<t,failAt,lockedUntil,token,idle,absolute,acceptedLate,bypassed,initiated,outcome,response>>
Check == /\ request = "csrf" /\ request' \in {"body","invalid"}
         /\ UNCHANGED <<t,failAt,lockedUntil,token,idle,absolute,acceptedLate,bypassed,initiated,outcome,response>>
EndToken == /\ token = "current" /\ token' \in {"logout","replaced"}
            /\ UNCHANGED <<t,failAt,lockedUntil,idle,absolute,request,acceptedLate,bypassed,initiated,outcome,response>>
Extend == idle' = IF t+2 > absolute /\ Break # "unbounded_idle" THEN absolute ELSE t+2
Touch == /\ Live /\ Extend
         /\ UNCHANGED <<t,failAt,lockedUntil,token,absolute,request,acceptedLate,bypassed,initiated,outcome,response>>
\* Empty body has arrived. Recheck, command acceptance and idle extension share the auth lock.
Accept ==
    /\ request = "body"
    /\ IF Live \/ (Break = "expired_accept" /\ token = "current")
       THEN \/ /\ request' = "waiting" /\ initiated' \in BOOLEAN /\ Extend /\ acceptedLate' = ~Live
            \/ /\ request' = "missing" /\ UNCHANGED <<acceptedLate,idle,initiated>>
       ELSE /\ request' = "refused" /\ UNCHANGED <<acceptedLate,idle,initiated>>
    /\ UNCHANGED <<t,failAt,lockedUntil,token,absolute,bypassed,outcome,response>>
Notify == /\ request = "waiting" /\ outcome = "pending" /\ outcome' \in {"closed","failed"}
          /\ UNCHANGED <<t,failAt,lockedUntil,token,idle,absolute,request,acceptedLate,bypassed,initiated,response>>
Reply == /\ request = "waiting" /\ (outcome # "pending" \/ Break = "report_early")
         /\ request' = "done" /\ response' = IF outcome = "failed" THEN "error" ELSE IF initiated THEN "terminated" ELSE "alreadyClosed"
         /\ UNCHANGED <<t,failAt,lockedUntil,token,idle,absolute,acceptedLate,bypassed,initiated,outcome>>
Done == /\ t = 6 /\ request \notin {"csrf","body","waiting"} /\ UNCHANGED vars
Session == Tick \/ Attempt(TRUE) \/ Attempt(FALSE) \/ Authorize \/ Check \/ EndToken \/ Touch \/ Accept \/ Notify \/ Reply \/ Done
Init == CoreInit /\ sample = "unused"
Next ==
    \/ slot = "session" /\ Session /\ UNCHANGED <<workers,sample>>
    \/ UNCHANGED <<vars,sample>> /\ (Submit \/ Disconnect \/ FinishJob)
    \/ slot = "free" /\ UNCHANGED <<vars,workers,sample>>
SlotHeld == busy => slot = "held"
LiveAcceptance == ~acceptedLate
AbsoluteBound == idle <= absolute
Lockout == ~bypassed
Completion == response \in {"terminated","alreadyClosed"} => outcome = "closed"

\* Access.cfg. Start with two live sessions. Each row of the session table
\* stands for a distinct token, not an account. Session clocks are in CoreInit's
\* original scenario; this one isolates the effects of successful and refused calls.
InitialTokens == {"prior","other"}
AccessInit ==
    /\ CoreInit /\ slot = "session"
    /\ sample = [stage |-> "start", live |-> InitialTokens, before |-> {}, cmd |-> "none",
                 csrf |-> "none", terminated |-> FALSE, old |-> FALSE,
                 cookie |-> "none", read |-> FALSE, idle |-> 2, poll |-> FALSE]

\* One login decision under AdminAuth's lock after credential verification.
LoginResult ==
    /\ sample.stage \in {"start","restarted"}
    /\ \E result \in {"correct","wrong","unknown"} :
        LET ok == result = "correct"
            keep == IF Break = "keep_prior" THEN sample.live ELSE sample.live \ {"prior"}
        IN sample' = [sample EXCEPT
            !.stage = IF ok THEN "loggedIn"
                      ELSE IF result = "unknown" /\ Break = "reveal_unknown" THEN "unknown"
                      ELSE "loginFailed",
            !.live = IF ok THEN keep \cup {"new"} ELSE @]
Restart ==
    /\ sample.stage = "start"
    /\ sample' = [sample EXCEPT !.stage = "restarted", !.old = TRUE,
                   !.live = IF Break = "retain_restart" THEN @ ELSE {}]

\* A second request can address either original token, the fresh token, or none.
AuthorizeCall ==
    /\ sample.stage \in {"start","restarted","loggedIn","loginFailed","loggedOut"}
    /\ \E cookie \in {"prior","other","new","none"},
          cmd \in (IF sample.stage = "loggedOut" THEN {"read"} ELSE {"read","terminate","logout"}) :
        LET allowed == cookie \in sample.live \/ (cmd = "read" /\ Break = "public_query")
        IN sample' = [sample EXCEPT !.cmd = cmd, !.cookie = cookie, !.before = sample.live,
                      !.stage = IF ~allowed THEN "refused"
                                ELSE IF cmd = "read" THEN "query" ELSE "check"]
CheckHeader ==
    /\ sample.stage = "check"
    /\ \E header \in {"same","other","missing"} :
        sample' = [sample EXCEPT !.csrf = header,
                   !.stage = IF header = "same" \/ Break = "no_csrf" THEN "body" ELSE "invalid"]
\* Empty body. The independent Session scenario interleaves expiry and logout here.
ApplyCommand ==
    /\ sample.stage = "body"
    /\ IF sample.cmd = "logout"
       THEN sample' = [sample EXCEPT !.stage = "logoutResult",
              !.live = IF Break = "clear_all" THEN {} ELSE @ \ {sample.cookie}]
       ELSE sample' = [sample EXCEPT !.stage = "accepted", !.terminated = TRUE]
\* Permit one subsequent read of the old cookie after logout (no unbounded loop).
AfterLogout ==
    /\ sample.stage = "logoutResult"
    /\ sample' = [sample EXCEPT !.stage = "loggedOut", !.csrf = "none"]
ReadCall ==
    /\ sample.stage = "query"
    /\ \E auto \in BOOLEAN :
        sample' = [sample EXCEPT !.stage = "shown", !.read = TRUE, !.poll = auto,
                   !.idle = IF auto /\ Break # "touch_poll" THEN @ ELSE 3]
AccessDone ==
    /\ sample.stage \in {"invalid","refused","shown","accepted","unknown"}
    /\ UNCHANGED sample
AccessNext ==
    /\ UNCHANGED <<vars,workers>>
    /\ (LoginResult \/ Restart \/ AuthorizeCall \/ CheckHeader \/ ApplyCommand
        \/ AfterLogout \/ ReadCall \/ AccessDone)

CsrfBeforeEffect ==
    sample.csrf \in {"missing","other"} =>
        sample.stage = "invalid" /\ ~sample.terminated /\ sample.live = sample.before
LogoutIsolation ==
    sample.stage = "logoutResult" =>
        sample.live = sample.before \ {sample.cookie} /\ ~sample.terminated
ReplacesPrior ==
    sample.stage = "loggedIn" =>
        sample.live = (IF sample.old THEN {"new"} ELSE {"new","other"})
SameRefusal ==
    /\ sample.stage # "unknown"
    /\ sample.stage = "loginFailed" => sample.live = (IF sample.old THEN {} ELSE InitialTokens)
FreshProcess == sample.old => sample.live \subseteq {"new"}
ProtectedRead == sample.read => sample.cookie \in sample.live
PollLeavesIdle == sample.read => sample.idle = (IF sample.poll THEN 2 ELSE 3)

\* Limits.cfg: F=1 per key. Two failures from arbitrary (account, peer)
\* pairs, then one correct attempt. An old failure drops at age two.
Keys == {"a","b","ip1","ip2"}
Pair == { {a,p} : a \in {"a","b"}, p \in {"ip1","ip2"} }
LimitsInit ==
    /\ CoreInit /\ slot = "session"
    /\ sample = [step |-> 0, first |-> {}, locks |-> {},
                 until |-> 0, expected |-> {}, granted |-> FALSE, current |-> {}, at |-> 0]
FirstFailure ==
    /\ sample.step = 0
    /\ \E pair \in Pair :
        sample' = [sample EXCEPT !.step = 1, !.first = pair,
                   !.locks = IF Break = "early_lock" THEN pair ELSE {}]
SecondFailure ==
    /\ sample.step = 1
    /\ \E pair \in Pair, at \in 0..2 :
        LET older == IF at < 2 \/ Break = "keep_boundary" THEN sample.first ELSE {}
            locked == {k \in Keys : k \in pair /\ k \in older}
        IN sample' = [sample EXCEPT !.step = 2, !.locks = locked,
                      !.until = at+2, !.at = at, !.expected = IF at = 2 THEN {} ELSE pair \cap sample.first]
CorrectAttempt ==
    /\ sample.step = 2
    /\ \E pair \in Pair, at \in sample.at..sample.until :
        LET hit == pair \cap sample.locks
            account == hit \cap {"a","b"} # {} /\ Break # "ignore_account"
            source == hit \cap {"ip1","ip2"} # {} /\ Break # "ignore_source"
        IN sample' = [sample EXCEPT !.step = 3, !.at = at, !.current = pair,
                      !.granted = at >= sample.until \/ ~(account \/ source)]
LimitsNext ==
    /\ UNCHANGED <<vars,workers>>
    /\ (FirstFailure \/ SecondFailure \/ CorrectAttempt \/ (sample.step = 3 /\ UNCHANGED sample))
FailureWindow == sample.locks = sample.expected
BothKeys ==
    sample.step = 3 =>
        sample.granted = (sample.at = sample.until \/ sample.current \cap sample.expected = {})
=============================================================================
