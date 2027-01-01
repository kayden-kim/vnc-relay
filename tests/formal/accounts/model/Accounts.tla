------------------------------ MODULE Accounts ------------------------------
EXTENDS Naturals
CONSTANT Break
\* fault: skip_check CheckedBeforePublish
\* fault: stale_precheck CurrentAccount
\* fault: ignore_cancel NoCanceledWrite
VARIABLES op, pc, exists, canceled, approved, valid, checked, committed, old, locked
vars == <<op,pc,exists,canceled,approved,valid,checked,committed,old,locked>>
Allowed == (op = "add") = ~exists
Init == /\ op \in {"add","passwd","remove"} /\ pc = "precheck" /\ exists \in BOOLEAN
        /\ canceled = FALSE /\ approved = FALSE /\ valid = FALSE /\ checked = FALSE
        /\ committed = FALSE /\ old = FALSE /\ locked = FALSE
Move(next) == /\ pc' = next /\ UNCHANGED <<op,exists,canceled,approved,valid,checked,committed,old,locked>>
Precheck == /\ pc = "precheck" /\ Move(IF Allowed THEN "prompt" ELSE "done")
OtherWriter == /\ ~locked /\ pc \in {"prompt","restore","confirm","save","lock"}
               /\ exists' = ~exists /\ UNCHANGED <<op,pc,canceled,approved,valid,checked,committed,old,locked>>
Cancel == /\ pc \in {"prompt","restore","confirm","save"} /\ ~canceled /\ canceled' = TRUE
          /\ UNCHANGED <<op,pc,exists,approved,valid,checked,committed,old,locked>>
Input == /\ pc = "prompt" /\ (Move("done") \/ Move(IF op = "remove" THEN "save" ELSE "restore"))
Restore == /\ pc \in {"restore","confirm"}
           /\ (Move("done") \/ Move(IF pc = "restore" THEN "confirm" ELSE "save"))
Save == /\ pc = "save" /\ Move(IF canceled /\ Break # "ignore_cancel" THEN "done" ELSE "lock")
Acquire == /\ pc = "lock"
           /\ \/ Move("done")
              \/ /\ locked' = TRUE /\ pc' = "read"
                 /\ UNCHANGED <<op,exists,canceled,approved,valid,checked,committed,old>>
Read == /\ pc = "read" /\ old' = exists /\ approved' = Allowed
        /\ pc' = IF Allowed \/ Break = "stale_precheck" THEN "temporary" ELSE "release"
        /\ UNCHANGED <<op,exists,canceled,valid,checked,committed,locked>>
Write == /\ pc = "temporary" /\ valid' \in BOOLEAN /\ pc' = "reread"
         /\ UNCHANGED <<op,exists,canceled,approved,checked,committed,old,locked>>
Check == /\ pc = "reread" /\ checked' = valid
         /\ pc' = IF valid \/ Break = "skip_check" THEN "rename" ELSE "release"
         /\ UNCHANGED <<op,exists,canceled,approved,valid,committed,old,locked>>
Fail == /\ pc \in {"read","temporary","rename"} /\ Move("release")
Publish == /\ pc = "rename" /\ pc' = "sync" /\ committed' = TRUE /\ exists' = (op # "remove")
           /\ UNCHANGED <<op,canceled,approved,valid,checked,old,locked>>
Sync == /\ pc = "sync" /\ Move("release")
Release == /\ pc = "release" /\ pc' = "done" /\ locked' \in BOOLEAN
           /\ UNCHANGED <<op,exists,canceled,approved,valid,checked,committed,old>>
Done == /\ pc = "done" /\ UNCHANGED vars
Next == Precheck \/ OtherWriter \/ Cancel \/ Input \/ Restore \/ Save \/ Acquire \/ Read \/ Write \/ Check \/ Fail \/ Publish \/ Sync \/ Release \/ Done
CheckedBeforePublish == committed => checked /\ valid
CurrentAccount == committed => approved /\ (old = (op # "add"))
NoCanceledWrite == canceled => ~committed
=============================================================================
