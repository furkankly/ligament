# ligament verification map

The maintained source for verifying what a person sees of ligament in Claude
Code. Read this index before driving, then use the feature file as the recipe.
`$V` is `.claude/skills/verify-ligament/scripts/verify`, run from the
repository root.

## Baseline preconditions

- `$V doctor` passes: the engine on `PATH` is current and the mod is this
  checkout's.
- A run started with `$V launch`, at its `❯` prompt, in a fresh folder: no
  graphs in the conversation yet.
- Never drive a session this run did not launch, and never your own.

## Driving conventions

- Start each recipe from a fresh run unless it says it continues another.
  Recipes that continue say so in `Preconditions:`.
- Dictate the fence: "Reply with only one mermaid fence and no other text …
  Use no tools." The journey tests ligament, not what the model chose to draw.
- Every prompt goes through `$V ask` with text. Enter on an empty prompt
  sends Claude Code's suggested prompt, which nobody wrote.
- Find a node with `$V find`, then click or drag at the `row col` it prints.
- Run `$V cleanup` at the end of a run, failed or not.

## Proof and skip reporting

- Show the screen after the action, saved by `ask` or `screen`, and for
  anything stored, the `$V labels` or `$V carry` line.
- Name the sub-feature ID with each piece of evidence.
- A sub-feature reached by another path is not verified: say which path ran.
- Report one that cannot be reached with the command tried and what was
  missing.

## Feature entry contract

Each feature file starts with an H1 title and one paragraph describing the
behaviour a person sees, then exactly four H2 sections in this order:
`Sub-features`, `How to get to it (user POV)`, `Driving it with verify`, and
`Gotchas`. Implementation details stay out; user paths, commands and
observable results go in.

## Features

Run them with `$V run`. Each feature's checks are its
`scripts/journeys/<feature>.sh`; compaction has a second, `compaction-large.sh`.

| Feature | Covers | `$V run` on 2026-11-02 |
|---|---|---|
| [Drawing in the transcript](drawing.md) | a fence drawn, stored and reported; a line left out; wide characters; a graph too wide listed; the draw skill firing | 7 pass; `draw-skill-fires` recorded 2026-11-03: fired 3 of 3, held back 2 of 2 |
| [Versions and labels](versions.md) | `@1`, revising by name or exact version from the person and from the model, an unknown parent, a revision sent mid-turn, a typed label | 11 pass |
| [Compaction carry](compaction.md) | the carry message and its rows, on screen, numbering after, a second compaction; large graphs and a rebuild (`compaction-large`) | 11 pass; `carry-resume` not scripted |
| [Canvas](canvas.md) | `/graph`, select, drag, connect, rename, delete, send, close | 14 pass |

## Measures

Judgements about a model, recorded and neither passed nor failed, run only
by `verify measure <name>`:

- `revises`: asked to change a diagram it drew, does the model write a fence
  whose `parent=` is the version it changed? Haiku 5.5 on 2.1.323,
  2026-11-22: 6 of 6 revised (`read-request-path@2 parent=read-request-path@1`
  and the like). With `--unasked`, the bare question and no word "diagram":
  0 of 6 drew anything, each answer a list in prose, and the change was
  taken as a request to edit code.
