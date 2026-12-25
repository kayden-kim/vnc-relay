--------------------------- MODULE Management ---------------------------
EXTENDS Naturals
CONSTANT Break
\* fault: expired_accept LiveAcceptance
\* fault: unbounded_idle AbsoluteBound
\* fault: bypass_limit Lockout
\* fault: report_early Completion
\* fault: release_on_disconnect SlotHeld
VARIABLES slot, connected, busy
VARIABLES t, failAt, lockedUntil, token, idle, absolute, request, acceptedLate,
          bypassed, initiated, outcome, response
workers == <<slot,connected,busy>>
vars == <<t, failAt, lockedUntil, token, idle, absolute, request, acceptedLate,
          bypassed, initiated, outcome, response>>
Init == /\ t = 0 /\ failAt = 0 /\ lockedUntil = 0 /\ token = "none"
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
Next == \/ slot = "session" /\ Session /\ UNCHANGED workers
        \/ UNCHANGED vars /\ (Submit \/ Disconnect \/ FinishJob)
        \/ slot = "free" /\ UNCHANGED <<vars,workers>>
SlotHeld == busy => slot = "held"
LiveAcceptance == ~acceptedLate
AbsoluteBound == idle <= absolute
Lockout == ~bypassed
Completion == response \in {"terminated","alreadyClosed"} => outcome = "closed"
=============================================================================
