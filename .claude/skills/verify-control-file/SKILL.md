---
name: verify-control-file
description: Model-check the canvas control file, the numbered lines the mod writes and the `ligament canvas` child polls, with TLA+. Use before and after changing how mod/hooks/register.tsx `send` writes the file or how src/canvas.rs `run` and `commands` read it, to check whether every line still reaches the child once and in order, and to tell a model gap from a real bug.
---

# Verify the canvas control file

The canvas's input goes host to child through one file. The host
(`mod/hooks/register.tsx`, `send`) numbers each line, keeps the newest 64, and
rewrites the file whole. The child (`src/canvas.rs`, `run`) polls it and applies
each line whose number is above the highest it has applied. A lost line is a
lost gesture: a drag that never ends, a mark or a send that never happens.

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
| `ControlFile.cfg` | the code as it is | `NoLineSkipped` and `EverySentLineApplied` break |
| `Overflow.cfg` | writes land in order; more lines between two reads than the file keeps | `NoLineSkipped` breaks |
| `Reorder.cfg` | room for every line; overlapping writes land in any order | `EverySentLineApplied` breaks; the invariants hold |
| `Sound.cfg` | in order, with room: what the protocol needs | everything holds |
| `NoFilter.cfg` | broken on purpose: the child skips its seq check | `NoLineTwice` breaks, so that rule can fail |

To check the real child against a counterexample:

```sh
.claude/skills/verify-control-file/model/replay.sh overflow   # line 2 never applied
.claude/skills/verify-control-file/model/replay.sh reorder    # the final emit stranded
.claude/skills/verify-control-file/model/replay.sh once       # a re-read line applied once
```

Each runs `ligament canvas` (or `$LIGAMENT`) and writes the control file in
the order the trace has the writes land, then reads the child's stdout: a
`resize` draws a frame of that size, an `emit` prints `emitted`. Exit status 0
means the child did what the trace says.

## What the current code does

Both findings are about the code at the sync commit below, replayed against
the real child on 2026-11-02.

1. **A line is skipped when more lines arrive between two reads than the
   file keeps.** Lines 1–4 are sent with room for two: the child reads line 1,
   the next file it reads starts at 3, and it applies 3 and 4. Line 2 was never
   in a file it read. At LOG_KEPT = 64 this takes more than 64 lines between two
   polls, which a child stalled on a slow paint during a drag or wheel can
   meet: it polls every 16 ms only while it is not painting. `replay.sh
   overflow` draws 30x8, then 50x12, never 40x10, and the child reports
   nothing.
2. **The last lines are stranded when overlapping writes land out of order.**
   Three sends are in flight; the newest write lands first and the oldest
   last, so the file ends holding only line 1. The host sends nothing more,
   and lines 2–4 stay unapplied until it does. `replay.sh reorder` strands the
   emit in each of three runs. Seven call sites of `send` run in separate async
   contexts (register.tsx 528, 672, 1525, 1635–1637 with `void`, 1695, 1699,
   1727, 1765), so two writes can be in flight together, and `$.fs.write`'s
   contract says nothing about the order they land in.

Neither is fixed here. Product code is not this skill's to change.

## Scope: what a pass would and would not cover

- **Bounds.** N = 4 lines, W = 2 standing for LOG_KEPT, Burst = 2 lines a
  send. The overflow needs only that a burst between two reads exceeds W, so
  it holds at 64 as at 2; the reorder needs three writes in flight.
- **Assumed.** Overlapping `$.fs.write` calls may land in any order, since the
  API promises none. A write is non-atomic: a read during one sees its first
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
| `HostSends`, W, Burst | `mod/hooks/register.tsx`: `send` (650), `LOG_KEPT` (478), its callers listed above |
| `WriteLands`, `WriteDone`, InOrder | `$.fs.write` in `send` (657) |
| `Init` | `start` (760): `controlSeq = 0`, `controlLog = []`, the empty file |
| `Reads`, `ChildPolls`, Filter | `src/canvas.rs`: `run` (168), the read (193), the seq check (196), `commands` (678) |

**Sync commit: `ec0e19e`.** The model was confirmed to describe the code above
at this commit. Move it forward only after confirming the model still
describes the code at the new commit.

## When the code changes

1. `git diff ec0e19e -- mod/hooks/register.tsx src/canvas.rs`, which includes
   uncommitted work, plus any file `send`'s callers moved to. A change touches the model if it
   changes how lines are numbered or windowed, how or when the file is
   written, who calls `send`, or how the child reads, filters or applies.
2. Change the model from the code, before rerunning: an action stays one step
   only if it is one step in the code. Examples: the host serialising its
   writes makes `InOrder = TRUE` in `ControlFile.cfg`; the child noticing a
   gap is a new action and a new rule; a different window is W's meaning, not
   its bound.
3. Run `model/run.sh`. A `CHANGED` line is a question: replay the new
   counterexample against the real code with a `replay.sh` scenario, step for
   step. If a step cannot happen in the code, the model is wrong: fix it. If
   every step can, it is a bug: report the path in the code's words and the
   commit that brought it.
4. Update the `expected` table in `run.sh` and the table above only for a
   change that was meant, and say why. Never weaken a rule to make it pass.
5. Update the coverage record and the sync commit.

For changes that skipped this skill, run `/maintain-formal-verification-skill`.
