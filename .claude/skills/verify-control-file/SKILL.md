---
name: verify-control-file
description: Model-check the canvas control file, the numbered lines the mod writes and the `ligament canvas` child polls, with TLA+. Use before and after changing how mod/hooks/register.tsx `send` writes the file or how src/canvas.rs `run` and `commands` read it, to check whether every line still reaches the child once and in order, and to tell a model gap from a real bug.
---

# Verify the canvas control file

The canvas's input goes host to child through one file. The host
(`mod/hooks/register.tsx`, `send`) numbers each line, keeps every line the
child has not reported applied, and rewrites the file whole, one write at a
time. The child (`src/canvas.rs`, `run`) polls it, applies each line whose
number is above the highest it has applied, and reports that number on
stdout. A lost line is a lost gesture: a drag that never ends, a mark or a
send that never happens.

## What is checked

Three rules, over every order of sends, landed writes and polls in the model:

| Rule | In a sentence | The harm when it breaks |
|---|---|---|
| `NoLineSkipped` | The child never applies a line while a lower one it never applied is lost to it. | A gesture's middle goes missing, a `down` without its `up`, and nothing says so. |
| `NoLineTwice` | No line is applied twice. | A key or a mark repeats on its own. |
| `EverySentLineApplied` | Once the host stops sending, every line it sent is applied. | The last gesture, often `s` (send) or a release, sits unapplied until the next input. |

The tool is TLA+ with TLC, because the question is about the order in which
independent actors act, which is what a model checker searches exhaustively and
tests reach by luck. Read every result with the **/statechart** skill: it turns
a broken rule into its shortest path in plain words and charts the states. Its
pinned TLC jar is the one `model/run.sh` fetches, `target/tla/tla2tools.jar`.

## Run it

```sh
.claude/skills/verify-control-file/model/run.sh
```

It fetches TLC 1.7.4 into `target/tla/` if missing (checked by sha256), checks
each rule alone against each config, so one broken rule cannot hide another,
and prints `as expected` or `CHANGED` per config with the rules it breaks.
Exit status 0 means every config broke exactly the rules `run.sh` expects.
About three seconds.

| Config | Models | Expected |
|---|---|---|
| `ControlFile.cfg` | the code as it is: writes queued, every unreported line kept | everything holds |
| `Overflow.cfg` | the old window of the newest W lines, writes in order | `NoLineSkipped` breaks |
| `Reorder.cfg` | room for every line, overlapping writes landing in any order | `EverySentLineApplied` breaks; the invariants hold |
| `AckedOnly.cfg` | every unreported line kept, writes not queued | `EverySentLineApplied` breaks: the queue is needed too |
| `Sound.cfg` | in order, with room for every line | everything holds |
| `NoFilter.cfg` | broken on purpose: the child skips its seq check | `NoLineTwice` breaks, so that rule can fail |

To check the real child against a counterexample:

```sh
.claude/skills/verify-control-file/model/replay.sh acks       # the child reports applied 2
.claude/skills/verify-control-file/model/replay.sh once       # a re-read line applied once
.claude/skills/verify-control-file/model/replay.sh overflow   # what the child does with a file missing line 2
.claude/skills/verify-control-file/model/replay.sh reorder    # what the child does when the last file is older
```

Each runs `ligament canvas` (or `$LIGAMENT`) and writes the control file in
the order the trace has the writes land, then reads the child's stdout: a
`resize` draws a frame of that size, an `emit` prints `emitted`, and a read
that applied something prints `applied <seq>`. Exit status 0 means the child
did what the trace says. `overflow` and `reorder` write files the old host
could write and the current one cannot: they show the child has no defence of
its own, which is why the host's half matters.

The host's half is checked by `mod/tests/control.test.ts`, under `claude
plugin test mod`: a write waits for the one before it, no line leaves the file
before the child reports it, and a reported line is left out of the next write.

## What the code did, and what fixed it

The model found two ways the canvas lost input, both replayed on the real
child on 2026-11-02 and fixed on 2026-11-03:

1. **A line skipped.** The host kept the newest 64 lines (`LOG_KEPT`); more
   than that between two of the child's reads pushed the oldest out unread,
   and the child applied the rest without noticing. Fixed by acknowledgement:
   the child prints `applied <seq>`, and the host drops only lines at or below
   it.
2. **The last lines stranded.** `send` had callers in separate async contexts,
   three not waiting (`void`), and `$.fs.write` promises no order; an older
   write landing last left the newest lines, often a send or a release,
   unapplied until the next input. Fixed by queueing: each write waits for the
   one before and writes the log as it stands when its turn comes.

`AckedOnly.cfg` shows the first fix alone does not cover the second.

## Scope: what a pass would and would not cover

- **Bounds.** N = 4 lines, W = 2, Burst = 2 lines a send in every config;
  `ControlFile.cfg` was also checked at N = 7, Burst = 3 (7,532 states, no
  rule broken). W is the old window, which the current host no longer has.
- **Assumed.** Overlapping `$.fs.write` calls may land in any order, since the
  API promises none; the queue makes them land one at a time, in order. The
  child's `applied` report reaches the host at any later time. A write is non-atomic: a read during one sees its first
  lines, and a cut line has no newline and is dropped (`commands`).
- **Left out.** Two non-atomic writes interleaving can leave the tail of one
  after the other. That tail's first line is a fragment; it is assumed never
  to parse as a seq above `applied`, because a fragment of a number is a
  suffix of it and smaller. A line the child cannot parse (`parse` returns
  `None`) is not modelled. What a line says, including `quit` and `emit`, is
  not modelled: a line is its number.
- **Not covered.** The overlay-to-host posts (`mod/hooks/canvas.tsx`,
  `KEPT = 32`, and `overlaySeq` in register.tsx's `ui.message` hook) are a
  second numbered channel with their own window, outside this model.

## Coverage record

| Model part | Code |
|---|---|
| `HostSends`, Burst, Acked | `mod/hooks/register.tsx`: `send` (716), `controlLog` (528), its callers (587, 743, 1651, 1761–1763, 1821, 1825, 1853, 1891) |
| `WriteLands`, `WriteDone`, InOrder | the queued `$.fs.write` in `send` (`writing`, 537) |
| `ChildReports`, `acked` | `applied <seq>` read at 900, `heard` (709), `acked` (531) |
| `Init` | `start` (839): `controlSeq`, `controlLog`, `acked` and `writing` reset, the empty file |
| `Reads`, `ChildPolls`, Filter | `src/canvas.rs`: `run` (175), the read (200), the seq check (203), the report (280), `commands` (688) |

**Sync commit: `849272a`.** The model was confirmed to describe the code above
at this commit. Move it forward only after confirming the model still
describes the code at the new commit.

## When the code changes

1. `git diff 849272a -- mod/hooks/register.tsx src/canvas.rs`, which includes
   uncommitted work, plus any file `send`'s callers moved to. A change touches the model if it
   changes how lines are numbered or windowed, how or when the file is
   written, who calls `send`, or how the child reads, filters or applies.
2. Change the model from the code, before rerunning: an action stays one step
   only if it is one step in the code. Examples: a send that stops waiting
   for the write before makes `InOrder = FALSE` in `ControlFile.cfg`; the host
   trimming before the child reports makes `Acked = FALSE`; the child noticing
   a gap is a new action and a new rule.
3. Run `model/run.sh`. A `CHANGED` line is a question: replay the new
   counterexample against the real code with a `replay.sh` scenario, step for
   step. If a step cannot happen in the code, the model is wrong: fix it. If
   every step can, it is a bug: report the path in the code's words and the
   commit that brought it.
4. Update the `expected` table in `run.sh` and the table above only for a
   change that was meant, and say why. Never weaken a rule to make it pass.
5. Update the coverage record and the sync commit.

For changes that skipped this skill, run `/maintain-formal-verification-skill`.
