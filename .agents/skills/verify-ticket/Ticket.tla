------------------------------- MODULE Ticket -------------------------------
EXTENDS Naturals
CONSTANT Break
\* fault: stale_time ValidAtRecord
\* fault: drop_entry NoDuplicate
\* fault: cross_role IndependentRoles
\* fault: reuse_parent MemberScope
VARIABLES now, pc, roles, retained, stale, duplicate, wrongRole, seen, stack, scopeError
vars == <<now,pc,roles,retained,stale,duplicate,wrongRole,seen,stack,scopeError>>
Requests == 1..3
Roles == {"server","viewer"}
\* Same jti, exp + 5 = 20. Issuance, startup and session checks pass in this window.
Init == /\ now = 19 /\ pc = [i \in Requests |-> "new"] /\ roles \in [Requests -> Roles]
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
Next == Scan \/ Use \/ Done
MemberScope == ~scopeError
ValidAtRecord == ~stale
NoDuplicate == ~duplicate
IndependentRoles == ~wrongRole
=============================================================================
