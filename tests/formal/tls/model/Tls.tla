------------------------------ MODULE Tls ------------------------------
EXTENDS Naturals
CONSTANT Break
\* fault: unbounded_capture OneRecord
\* fault: keep_capture Released
\* fault: switch_acceptor StableAcceptor
\* fault: guess_version Classification
\* fault: plaintext_fallback NoPlaintext
VARIABLES phase, current, selected, used, size, capture, hello, rejected
vars == <<phase,current,selected,used,size,capture,hello,rejected>>
Init == /\ phase = "accept" /\ current \in {"none","A"} /\ selected = "none" /\ used = "none"
        /\ size = 0 /\ capture = FALSE /\ hello = "incomplete" /\ rejected = FALSE
Accept == /\ phase = "accept" /\ phase' = IF current = "none" THEN "failed" ELSE "handshake"
          /\ selected' = current /\ capture' = (current # "none") /\ UNCHANGED <<current,used,size,hello,rejected>>
Reload == /\ current # "B" /\ current' = "B" /\ UNCHANGED <<phase,selected,used,size,capture,hello,rejected>>
Read == /\ phase = "handshake" /\ capture /\ size < 3
        /\ size' = IF size = 2 /\ Break # "unbounded_capture" THEN size ELSE size+1
        /\ hello' \in (IF size' = 2 /\ size = 1 THEN {"legacy","supported","incomplete"} ELSE {hello})
        /\ UNCHANGED <<phase,current,selected,used,capture,rejected>>
Succeed == /\ phase = "handshake" /\ size = 2 /\ hello # "legacy"
           /\ phase' = "established" /\ capture' = (Break = "keep_capture") /\ size' = IF capture' THEN size ELSE 0
           /\ used' = IF Break = "switch_acceptor" THEN current ELSE selected
           /\ UNCHANGED <<current,selected,hello,rejected>>
Fail == /\ phase = "handshake" /\ phase' = "failed" /\ capture' = FALSE /\ size' = 0
        /\ rejected' = (hello = "legacy" \/ (hello = "incomplete" /\ Break = "guess_version"))
        /\ UNCHANGED <<current,selected,used,hello>>
\* One application I/O attempt after poll_handshake returns. Reads expose
\* request bytes to HTTP; writes expose response bytes to the peer.
ApplicationIO == /\ phase \in {"established", "failed"}
                 /\ phase' \in IF phase = "established" \/ Break = "plaintext_fallback"
                               THEN {"httpRead", "httpWrite"} ELSE {"refused"}
                 /\ UNCHANGED <<current,selected,used,size,capture,hello,rejected>>
Shutdown == /\ phase # "accept" /\ phase # "closed" /\ phase' = "closed" /\ capture' = FALSE /\ size' = 0
            /\ UNCHANGED <<current,selected,used,hello,rejected>>
Done == phase = "closed" /\ UNCHANGED vars
Next == Accept \/ Reload \/ Read \/ Succeed \/ Fail \/ ApplicationIO \/ Shutdown \/ Done
OneRecord == size <= 2
Released == phase # "handshake" => ~capture /\ size = 0
StableAcceptor == used # "none" => used = selected
Classification == rejected => hello = "legacy"
NoPlaintext == phase \in {"httpRead", "httpWrite"} => used # "none"
=============================================================================
