--------------------------- MODULE ControlSocket ---------------------------
(***************************************************************************)
(* The canvas's input, from the host to the canvas child, as HTTP posts    *)
(* to the child's Unix socket.                                             *)
(*                                                                         *)
(* Host, mod/hooks/register.tsx `send` and `post`: numbers each line       *)
(* (`controlSeq`), keeps every line no post has been answered for          *)
(* (`unsent`), and posts them all, one post at a time (`posting`). An      *)
(* answer drops the lines that post carried. A post that is not answered   *)
(* is tried again, POST_TRIES times in all, with the lines unsent by then. *)
(*                                                                         *)
(* Child, src/canvas.rs `serve` and `run`: takes a request's body, answers *)
(* once the loop holds it, and applies each line whose seq is above        *)
(* `applied`, then sets `applied` to it.                                   *)
(*                                                                         *)
(* A line is its seq: what it says does not change how it is delivered.    *)
(***************************************************************************)
EXTENDS Naturals, FiniteSets

CONSTANTS
    N,        \* lines the host sends in all
    Burst,    \* most lines one send appends
    Tries,    \* times one post is tried: POST_TRIES
    Losses,   \* posts that may go unanswered in all
    InTurn,   \* a post waits for the one before it
    Filter,   \* the child skips a line whose seq is not above `applied`
    Resend    \* the host keeps the lines of a post that was not answered

VARIABLES
    sent,     \* host: the newest seq issued, `controlSeq`
    kept,     \* host: the lowest seq no answer has covered; `unsent` is kept..sent
    calls,    \* host: `post` calls chained and not begun
    flight,   \* posts on their way: the lines carried, taken or not, which try
    lost,     \* posts that went unanswered so far
    applied,  \* child: `applied`
    skipped,  \* child: it applied a line with a lower one never applied
    twice     \* child: it applied a line a second time

vars == <<sent, kept, calls, flight, lost, applied, skipped, twice>>

Max(a, b) == IF a > b THEN a ELSE b
Post(lo, hi, try) == [lo |-> lo, hi |-> hi, taken |-> FALSE, try |-> try]

Init ==
    /\ sent = 0
    /\ kept = 1
    /\ calls = 0
    /\ flight = {}
    /\ lost = 0
    /\ applied = 0
    /\ skipped = FALSE
    /\ twice = FALSE

(* `send`: number k lines, keep them, chain one `post`.                    *)
HostSends(k) ==
    /\ sent + k <= N
    /\ sent' = sent + k
    /\ calls' = calls + 1
    /\ UNCHANGED <<kept, flight, lost, applied, skipped, twice>>

(* `post` begins: every line kept goes in one request. With InTurn it      *)
(* waits for the post before it to be over.                                *)
PostBegins ==
    /\ calls > 0
    /\ InTurn => flight = {}
    /\ calls' = calls - 1
    /\ flight' = IF kept <= sent THEN flight \cup {Post(kept, sent, 1)} ELSE flight
    /\ UNCHANGED <<sent, kept, lost, applied, skipped, twice>>

(* `serve` hands the body to `run`, which applies each line of it from the *)
(* first above `applied` (with Filter) or from its first line (without).   *)
ChildTakes(p) ==
    /\ ~p.taken
    /\ LET first == IF Filter THEN Max(p.lo, applied + 1) ELSE p.lo
       IN  /\ applied' = Max(applied, p.hi)
           /\ skipped' = (skipped \/ (p.hi >= first /\ first > applied + 1))
           /\ twice' = (twice \/ (p.hi >= first /\ first <= applied))
    /\ flight' = (flight \ {p}) \cup {[p EXCEPT !.taken = TRUE]}
    /\ UNCHANGED <<sent, kept, calls, lost>>

(* The answer reaches the host: the lines that post carried are dropped.   *)
AnswerArrives(p) ==
    /\ p.taken
    /\ kept' = Max(kept, p.hi + 1)
    /\ flight' = flight \ {p}
    /\ UNCHANGED <<sent, calls, lost, applied, skipped, twice>>

(* A post goes unanswered, before the child took it or after. With Resend  *)
(* the host tries again with the lines kept by then, until Tries; without, *)
(* it drops the lines as if answered.                                      *)
AnswerLost(p) ==
    /\ lost < Losses
    /\ lost' = lost + 1
    /\ IF Resend
       THEN /\ kept' = kept
            /\ flight' = IF p.try < Tries
                         THEN (flight \ {p}) \cup {Post(kept, sent, p.try + 1)}
                         ELSE flight \ {p}
       ELSE /\ kept' = Max(kept, p.hi + 1)
            /\ flight' = flight \ {p}
    /\ UNCHANGED <<sent, calls, applied, skipped, twice>>

(* Nothing left to do: every line issued, every post over.                 *)
Done ==
    /\ sent = N
    /\ calls = 0
    /\ flight = {}
    /\ UNCHANGED vars

SomeChildTakes == \E p \in flight : ChildTakes(p)
SomeAnswerArrives == \E p \in flight : AnswerArrives(p)
SomeAnswerLost == \E p \in flight : AnswerLost(p)

Next ==
    \/ \E k \in 1..Burst : HostSends(k)
    \/ PostBegins
    \/ SomeChildTakes
    \/ SomeAnswerArrives
    \/ SomeAnswerLost
    \/ Done

(* The host may stop sending at any point; a post begins, is taken and is  *)
(* answered whenever it can be, unless it is one of the Losses.            *)
Spec ==
    /\ Init /\ [][Next]_vars
    /\ WF_vars(PostBegins) /\ WF_vars(SomeChildTakes) /\ WF_vars(SomeAnswerArrives)

(***************************************************************************)
(* The promise: every line the host sends is applied once, in order.       *)
(***************************************************************************)

\* No line is passed over: the child never applies a line while a lower one
\* it never applied is still to come.
NoLineSkipped == ~skipped

\* No line is applied twice.
NoLineTwice == ~twice

\* Every line sent is applied in the end, once the host stops sending.
EverySentLineApplied == <>[](applied = sent)
=============================================================================
