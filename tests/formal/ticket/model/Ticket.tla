------------------------------- MODULE Ticket -------------------------------
EXTENDS Naturals
CONSTANT Break
\* fault: stale_time ValidAtRecord
\* fault: drop_entry NoDuplicate
\* fault: cross_role IndependentRoles
\* fault: reuse_parent MemberScope
\* fault: missing_binary OfferOrder Policy
\* fault: consume_disabled OfferOrder Policy
\* fault: wrong_audience RoleBeforeUse Policy
\* fault: future_issue RoleBeforeUse Policy
\* fault: allow_start_equal AfterRestart Policy
\* fault: skew_session ExactExpiry Policy
\* fault: stale_session_clock SessionWindow Policy
\* fault: lose_record_on_failure SessionWindow Policy
\* fault: record_denied RecordAfterAdmission Policy
\* fault: record_past_exp RecordAfterAdmission Policy
VARIABLE offer
VARIABLES now, pc, roles, retained, stale, duplicate, wrongRole, seen, stack, scopeError
vars == <<now,pc,roles,retained,stale,duplicate,wrongRole,seen,stack,scopeError>>
Requests == 1..3
Roles == {"server","viewer"}
\* Same jti, exp + 5 = 20. Issuance, startup and session checks pass in this window.
CoreInit == /\ now = 19 /\ pc = [i \in Requests |-> "new"] /\ roles \in [Requests -> Roles]
        /\ retained = {} /\ stale = FALSE /\ duplicate = FALSE /\ wrongRole = FALSE /\ seen = {}
        /\ stack \in {"use","root"} /\ scopeError = FALSE
\* Structural tokens after JSON validation; one decoded member name, two levels.
Scan ==
    /\ stack \in {"root","rootKey","nested","nestedKey","array"}
    /\ UNCHANGED <<now,pc,roles,retained,stale,duplicate,wrongRole,seen>>
    /\ \/ /\ stack = "root" /\ stack' = "rootKey" /\ UNCHANGED scopeError
       \/ /\ stack = "rootKey" /\ stack' \in {"duplicate","nested","array","done"} /\ UNCHANGED scopeError
       \/ /\ stack = "array" /\ stack' \in {"nested","rootKey"} /\ UNCHANGED scopeError
       \/ /\ stack = "nested" /\ scopeError' = (Break = "reuse_parent")
          /\ stack' = IF scopeError' THEN "duplicate" ELSE "nestedKey"
       \/ /\ stack = "nestedKey" /\ stack' \in {"duplicate","rootKey"} /\ UNCHANGED scopeError
Clock == /\ now' \in {19,20} \ {now}
         /\ UNCHANGED <<pc,roles,retained,stale,duplicate,wrongRole>>
\* Valid offer or a refusal before taking the use table mutex (including policy denial).
Verify(i) == /\ pc[i] = "new"
             /\ \E next \in (IF now < 20 THEN {"checked","refused"} ELSE {"refused"}) :
                    pc' = [pc EXCEPT ![i] = next]
             /\ UNCHANGED <<now,roles,retained,stale,duplicate,wrongRole>>
Record(i) ==
    /\ pc[i] = "checked"
    /\ LET at == IF Break = "stale_time" THEN 19 ELSE now
           live == IF now >= 20 THEN {} ELSE retained
           hit == IF Break = "cross_role" THEN live # {} ELSE roles[i] \in live
           accept == at < 20 /\ ~hit
       IN /\ pc' = [pc EXCEPT ![i] = IF accept THEN "used" ELSE "refused"]
          /\ retained' = IF accept /\ Break # "drop_entry" THEN live \cup {roles[i]} ELSE live
          /\ stale' = (stale \/ (accept /\ now >= 20))
          /\ duplicate' = (duplicate \/ (accept /\ roles[i] \in seen))
          /\ seen' = IF now >= 20 THEN {} ELSE IF accept THEN seen \cup {roles[i]} ELSE seen
          /\ wrongRole' = (wrongRole \/ (hit /\ roles[i] \notin live))
    /\ UNCHANGED <<now,roles>>
Use == /\ stack = "use" /\ UNCHANGED <<stack,scopeError>>
       /\ \/ Clock /\ UNCHANGED seen
          \/ \E i \in Requests : (Verify(i) /\ UNCHANGED seen) \/ Record(i)
Done == stack \in {"duplicate","done"} /\ UNCHANGED vars
Init == CoreInit /\ offer = "unused"
Next == \/ Scan /\ UNCHANGED offer
        \/ Use /\ UNCHANGED offer
        \/ Done /\ UNCHANGED offer
MemberScope == ~scopeError
ValidAtRecord == ~stale
NoDuplicate == ~duplicate
IndependentRoles == ~wrongRole

\* Policy.cfg: one new jti. The existing Use scenario covers concurrent insertions.
\* Wall time at verification = 20, process start = 5, maximum lifetime = 20.
\* The key/signature verifier and string comparisons give equality classes.
Good == [role |-> "viewer", aud |-> "viewer", valid |-> TRUE,
         iat |-> 11, exp |-> 16, sx |-> 0]
Inputs ==
    { [Good EXCEPT !.iat = i, !.exp = e, !.sx = s] :
        i \in {9,10,11,25,26}, e \in {11,15,16,30,31,32}, s \in {0,19,20,21,22} }
    \cup { [Good EXCEPT !.role = r, !.aud = a, !.valid = v] :
           r \in Roles, a \in Roles, v \in BOOLEAN }
PolicyInit ==
    /\ CoreInit /\ stack = "use" /\ roles = [i \in Requests |-> "viewer"]
    /\ offer = [phase |-> "head", enabled |-> FALSE, binary |-> FALSE,
                count |-> 0, claims |-> Good, permits |-> TRUE, recorded |-> FALSE,
                recordAt |-> 0, afterFlush |-> 0, remaining |-> 0]

\* upgrade::check, then ticket_settings.enabled and TicketOffer classification.
Head ==
    /\ offer.phase = "head"
    /\ \E en, b \in BOOLEAN, n \in 0..2 :
        LET stage == IF ~b /\ n > 0 /\ Break # "missing_binary" THEN "protocol"
                     ELSE IF ~en /\ Break # "consume_disabled" THEN "plain"
                     ELSE IF n = 0 THEN "missing"
                     ELSE IF n = 2 THEN "invalid"
                     ELSE "verify"
        IN offer' = [offer EXCEPT !.phase = stage, !.enabled = en, !.binary = b, !.count = n]

CheckClaims(c) ==
    IF ~c.valid \/ (c.aud # c.role /\ Break # "wrong_audience")
       \/ c.iat >= c.exp \/ c.exp > c.iat + 20
       \/ (c.iat > 25 /\ Break # "future_issue") THEN "invalid"
    ELSE IF 20 >= c.exp + 5 \/ (c.sx # 0 /\ (20 > c.sx \/ (20 = c.sx /\ Break # "skew_session")))
         THEN "expired"
    ELSE IF c.iat < 10 \/ (c.iat = 10 /\ Break # "allow_start_equal") THEN "beforeStart"
    ELSE "address"
CheckPolicy ==
    /\ offer.phase = "verify"
    /\ \E c \in Inputs : offer' = [offer EXCEPT !.claims = c, !.phase = CheckClaims(c)]
CheckAddress ==
    /\ offer.phase = "address"
    /\ \E permit \in BOOLEAN :
        offer' = [offer EXCEPT !.permits = permit,
                  !.phase = IF permit \/ Break = "record_denied" THEN "record" ELSE "denied"]
\* The use-table lock protects expiry and insertion, not the response write.
Insert ==
    /\ offer.phase = "record"
    /\ \E at \in {20,21,22,offer.claims.exp + 5} :
        LET accepted == at < offer.claims.exp + 5 \/ Break = "record_past_exp"
        IN offer' = [offer EXCEPT !.recorded = accepted, !.recordAt = at,
                      !.phase = IF accepted THEN "send" ELSE "late"]
\* Only the outcome of writing and flushing the 101 matters to the binding.
Send101 ==
    /\ offer.phase = "send"
    /\ \/ offer' = [offer EXCEPT !.phase = "flushed"]
       \/ offer' = [offer EXCEPT !.phase = "failed",
                     !.recorded = (Break # "lose_record_on_failure")]
BindDeadline ==
    /\ offer.phase = "flushed"
    /\ \E at \in offer.recordAt..(offer.recordAt + 2) :
        LET sx == offer.claims.sx
            sample == IF Break = "stale_session_clock" THEN 20 ELSE at
        IN offer' = [offer EXCEPT !.phase = "bound", !.afterFlush = at,
                      !.remaining = IF sx = 0 THEN "absent"
                                    ELSE IF sample < sx THEN sx - sample ELSE 0]
PolicyDone == offer.phase \notin {"head","verify","address","record","send","flushed"}
              /\ UNCHANGED offer
PolicyNext == (Head \/ CheckPolicy \/ CheckAddress \/ Insert \/ Send101
               \/ BindDeadline \/ PolicyDone) /\ UNCHANGED vars

OfferOrder ==
    offer.phase # "head" =>
        IF ~offer.binary /\ offer.count # 0 THEN offer.phase = "protocol"
        ELSE IF ~offer.enabled THEN offer.phase = "plain" /\ ~offer.recorded
        ELSE IF offer.count = 0 THEN offer.phase = "missing"
        ELSE IF offer.count = 2 THEN offer.phase = "invalid"
        ELSE offer.phase \notin {"plain","protocol","missing"}
WellFormed(c) ==
    c.valid /\ c.aud = c.role /\ c.iat <= 25 /\ c.exp > c.iat /\ c.exp <= 20 + c.iat
WithinTime(c) == c.exp > 15 /\ (c.sx = 0 \/ c.sx > 20)
Checked == offer.enabled /\ offer.binary /\ offer.count = 1 /\ offer.phase # "verify"
RoleBeforeUse == Checked => (offer.phase = "invalid") = (~WellFormed(offer.claims))
ExactExpiry ==
    Checked /\ WellFormed(offer.claims) =>
        (offer.phase = "expired") = (~WithinTime(offer.claims))
AfterRestart ==
    Checked /\ WellFormed(offer.claims) /\ WithinTime(offer.claims) =>
        (offer.phase = "beforeStart") = (offer.claims.iat <= 10)
RecordAfterAdmission ==
    /\ offer.recorded => offer.phase \in {"send","flushed","failed","bound"}
    /\ offer.recordAt # 0 => (offer.phase = "late") = (offer.recordAt >= offer.claims.exp + 5)
    /\ offer.phase \in {"record","late","send","flushed","failed","bound"} =>
          offer.permits /\ Checked /\ WellFormed(offer.claims)
          /\ WithinTime(offer.claims) /\ offer.claims.iat > 10

SessionWindow ==
    /\ offer.phase \in {"send","flushed","failed","bound"} => offer.recorded
    /\ offer.phase = "bound" =>
        IF offer.claims.sx = 0 THEN offer.remaining = "absent"
        ELSE IF offer.claims.sx <= offer.afterFlush THEN offer.remaining = 0
        ELSE offer.remaining + offer.afterFlush = offer.claims.sx
=============================================================================
