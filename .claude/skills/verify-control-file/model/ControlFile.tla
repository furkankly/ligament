---------------------------- MODULE ControlFile ----------------------------
(***************************************************************************)
(* The canvas control file, between the host and the canvas child.        *)
(*                                                                         *)
(* Host, mod/hooks/register.tsx `send`: numbers each line (`controlSeq`),  *)
(* keeps the newest LOG_KEPT = 64 (`controlLog.slice(-LOG_KEPT)`), and     *)
(* rewrites the file whole with one `$.fs.write`, awaited by its caller    *)
(* or not (`void send(...)` from the canvas buttons).                      *)
(*                                                                         *)
(* Child, src/canvas.rs `run` and `commands`: reads the whole file each    *)
(* poll, drops a last line with no newline, and applies each line whose    *)
(* seq is above `applied`, then sets `applied` to it.                      *)
(*                                                                         *)
(* A line is its seq: what it says does not change how it is delivered.    *)
(* W stands for LOG_KEPT and Burst for the lines one `send` appends.       *)
(***************************************************************************)
EXTENDS Naturals, Sequences

CONSTANTS
    N,        \* lines the host sends in all
    W,        \* lines the file keeps: LOG_KEPT
    Burst,    \* most lines one send appends
    InOrder,  \* writes land in the order they were issued
    Filter,   \* the child skips a line whose seq is not above `applied`
    Acked     \* the host keeps every line above the last `applied` the child
              \* reported, instead of the newest W

VARIABLES
    sent,     \* host: the newest seq issued, `controlSeq`
    pending,  \* writes issued and not landed, each the window it writes
    file,     \* the window of the write that landed last
    partial,  \* that write is still landing: a read sees only its first lines
    applied,  \* child: `applied`
    skipped,  \* child: it applied a line with a lower one never applied
    twice,    \* child: it applied a line a second time
    acked     \* host: the highest seq the child has reported applied

vars == <<sent, pending, file, partial, applied, skipped, twice, acked>>

Window(lo, hi) == [lo |-> lo, hi |-> hi]
Max(a, b) == IF a > b THEN a ELSE b
Without(s, i) == SubSeq(s, 1, i - 1) \o SubSeq(s, i + 1, Len(s))

Init ==
    /\ sent = 0
    /\ pending = <<>>
    /\ file = Window(1, 0)
    /\ partial = FALSE
    /\ applied = 0
    /\ skipped = FALSE
    /\ twice = FALSE
    /\ acked = 0

(* `send`: append k numbered lines, keep the newest W, issue one write of  *)
(* them. Nothing waits for an earlier write.                                *)
HostSends(k) ==
    /\ sent + k <= N
    /\ sent' = sent + k
    /\ pending' = Append(pending, Window(IF Acked THEN acked + 1 ELSE Max(1, sent + k - W + 1), sent + k))
    /\ UNCHANGED <<file, partial, applied, skipped, twice, acked>>

(* The child's `applied <seq>` on stdout reaches the host, some time after it  *)
(* applied that line.                                                        *)
ChildReports ==
    /\ Acked
    /\ acked < applied
    /\ acked' = applied
    /\ UNCHANGED <<sent, pending, file, partial, applied, skipped, twice>>

(* A write lands: the file is truncated and refilled with its window. With *)
(* InOrder FALSE any issued write may be the next to land.                  *)
WriteLands(i) ==
    /\ InOrder => i = 1
    /\ file' = pending[i]
    /\ partial' = TRUE
    /\ pending' = Without(pending, i)
    /\ UNCHANGED <<sent, applied, skipped, twice, acked>>

WriteDone ==
    /\ partial
    /\ partial' = FALSE
    /\ UNCHANGED <<sent, pending, file, applied, skipped, twice, acked>>

(* What one `read_to_string` can return: the file, or while a write is     *)
(* landing, its first lines; a cut line has no newline and is dropped.      *)
Reads ==
    IF partial THEN {Window(file.lo, k) : k \in (file.lo - 1)..file.hi}
    ELSE {file}

(* `run`: apply each line of what was read, from the first above `applied` *)
(* (with Filter) or from the first line (without).                          *)
ChildPolls ==
    \E r \in Reads :
        LET first == IF Filter THEN Max(r.lo, applied + 1) ELSE r.lo
        IN  /\ r.hi >= first
            /\ applied' = Max(applied, r.hi)
            /\ skipped' = (skipped \/ first > applied + 1)
            /\ twice' = (twice \/ first <= applied)
            /\ UNCHANGED <<sent, pending, file, partial, acked>>

(* Nothing left to do: every line issued, every write landed.               *)
Done ==
    /\ sent = N
    /\ pending = <<>>
    /\ ~partial
    /\ UNCHANGED vars

SomeWriteLands == \E i \in 1..Len(pending) : WriteLands(i)

Next ==
    \/ \E k \in 1..Burst : HostSends(k)
    \/ SomeWriteLands
    \/ WriteDone
    \/ ChildPolls
    \/ ChildReports
    \/ Done

(* The host may stop sending at any point; writes land and the child polls *)
(* whenever it can.                                                         *)
Spec ==
    /\ Init /\ [][Next]_vars
    /\ WF_vars(SomeWriteLands) /\ WF_vars(WriteDone) /\ WF_vars(ChildPolls)

(***************************************************************************)
(* The promise: every line the host sends is applied once, in order.       *)
(***************************************************************************)

\* No line is passed over: the child never applies a line while a lower one
\* it never applied is lost to it.
NoLineSkipped == ~skipped

\* No line is applied twice.
NoLineTwice == ~twice

\* Every line sent is applied in the end, once the host stops sending.
EverySentLineApplied == <>[](applied = sent)
=============================================================================
