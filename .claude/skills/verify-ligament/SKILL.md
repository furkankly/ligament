---
name: verify-ligament
description: Drive a real Claude Code session with the ligament mod loaded, in a background Rex tab, and prove what a person sees — graphs drawn in the transcript, version labels, the compaction carry, and the /graph canvas with mouse and keys. Use to verify a change to the engine or the mod end to end, to run a live check from docs/TODO.md, or whenever a test with `$` mocked is not enough.
---

# Verify ligament

The surface is a Claude Code session in a terminal, with the mod loaded and
the `ligament` engine on `PATH`. Everything here goes through one helper,
`scripts/verify`, run from the repository root:

```sh
V=.claude/skills/verify-ligament/scripts/verify
```

It needs a reachable Rex server, `claude`, `jq`, `python3` and `perl`. From
inside a Rex pane, runs open their tabs in that session (`REX_SESSION`);
otherwise in a Rex session of their own, labelled `verify-ligament`, made the
first time and reused after. The desktop app is a second surface the canvas draws on;
nothing here reaches it, so a desktop behaviour stays unverified.

The feature map is in [`features/`](features/README.md): read its README, then
the file for the feature you are proving.

## Doctor

Run it first, and again whenever anything surprises you:

```sh
$V doctor
```

It checks, read-only:

- Rex is reachable and `claude`, `jq`, `python3`, `perl` are on `PATH`.
- The `ligament` on `PATH` is newer than every file in `src/`, `Cargo.toml`,
  `Cargo.lock` and `../rataflow/src`. The mod runs that binary, not
  `target/`, so a stale one fails here with the files that are newer. Fix it
  with `cargo install --path .`.
- `ligament render` draws a two-node graph.
- `~/.claude/skills/ligament` is a symlink to this checkout's `mod/`. Hook
  edits are live through it; nothing is copied.
- With a run open, the session is at a prompt.

Exit status 0 means every check passed.

## Launch

```sh
$V launch                  # haiku: dictated fences, labels, canvas, carry
$V launch --model default  # your default model: only for judgement journeys
```

`VERIFY_CLAUDE_ARGS` adds words to the `claude` command, such as
`--plugin-dir <dir>` to load a probe plugin into that session alone.

It makes an empty folder with `mktemp -d -t ligament-verify`, opens `claude`
there in a background Rex tab named `verify-ligament`, resizes the terminal to
120x48, answers the folder-trust prompt (which defaults to "No, exit"), and
waits for the `❯` prompt. Ready means that prompt is on screen and nothing
says `esc to interrupt`.

The run's state and evidence go to `target/verify/<timestamp>/`, and
`target/verify/latest` points at the newest run. Every other subcommand acts on
`latest`; set `VERIFY_RUN=target/verify/<timestamp>` to act on another.

Two runs can go side by side: each has its own folder, its own transcript
folder under `~/.claude/projects/`, and each canvas its own `mktemp` folder.
The mod keeps no state outside the conversation.

## Run the checks

```sh
$V run                      # every feature
$V run canvas versions      # some
```

For each feature it launches a fresh session, runs
`scripts/journeys/<feature>.sh`, cleans up, and ends with a table of
`PASS`, `FAIL` and `STOP` lines, one per sub-feature ID from the feature map.
Exit status 0 means every check passed. A `FAIL` line carries what was there
instead; a `STOP` means a precondition failed and the rest of that journey did
not run. Each run's `results.tsv` sits beside its screens.

A check is a command that fails, never a screen someone reads. Write a new
one the same way: drive with the subcommands below, then assert with an
`expect-*` that names the line or text that proves it.

## Measure

```sh
$V measure revises                    # haiku, one pass of three conversations
$V measure revises --model default --runs 3
$V measure revises --unasked          # the bare question: does it draw at all
```

A judgement about the model and not a check of ligament: it is recorded in
`target/verify/revises.tsv`, neither passes nor fails, and `run` never runs
it. `revises` asks for a diagram, then for a change to it, naming neither
`parent=` nor a fence, and says whether the second fence's parent is the
first version. Measures are `scripts/measures/<name>.sh`.

## Drive

| Do | Run | Then |
|---|---|---|
| send a prompt or a slash command, wait for the turn to end | `$V ask '<text>' [name]` | prints the screen file it saved |
| type without pressing enter (canvas keys `s`, `q`, a new name) | `$V type '<text>'` | |
| press keys | `$V key enter`, `$V key delete`, `$V key backspace` | Rex key names |
| wait for a turn started by a key, such as enter on a canvas send | `$V wait [name]` | prints the screen file it saved |
| save and print the screen | `$V screen [name]` | |
| find text on screen | `$V find '<text>'` | `row col` lines, rightmost first |
| click a cell | `$V click <col> <row>` | |
| drag between cells | `$V drag <col> <row> <col2> <row2>` | press, a move per cell, release |
| send a multi-line prompt as typed, such as a fence | `$V paste '<text>' [name]` | bracketed, so newlines stay in the prompt |
| stored fence lines and canvas lines | `$V labels` | `assistant:` / `user:` per line |
| the carry message after a compaction | `$V carry` | |

Each assertion exits 1 and says what it saw instead:

| Assert | Run |
|---|---|
| a stored line matches | `$V expect-label '<regex>'` |
| no label names two different graphs (a copy keeps its label) | `$V expect-unique-labels` |
| the carry message holds; with `--last`, the newest carry | `$V expect-carry [--last] '<regex>'` |
| the model is answering | `$V expect-busy` |
| the status line says | `$V expect-status '<regex>'` |
| the canvas pane shows, or no longer shows | `$V expect-pane [--absent] '<regex>'` |
| no pane is open | `$V expect-no-pane` |
| the transcript shows, paging up at most N pages | `$V expect-screen [--scroll N] '<regex>'` |
| the screen does not show | `$V expect-screen --absent '<regex>'` |

Screen checks retry for five seconds before failing, since the screen redraws
after the input that changed it. The prompt is `❯` and a non-breaking space,
not a space: match it as `^❯.{1,2}`.

`labels` reads user and assistant messages and prompts queued mid-turn, which
Claude Code stores as `queued_command` attachments: those lines start
`queued:`. A turn counts as busy while the spinner line (a glyph and a verb
ending in `…`, its running time added once it has one) or a running tool is
on screen, or while the screen is changing: Claude Code 2.1.323 shows neither
while a long reply streams, and no `esc to interrupt` at all.

Rows and columns are 1-based screen cells, as `find` prints them. The mouse
goes in as SGR pixel reports, because Claude Code turns on pixel mode (1016):
a report in cells lands in the wrong place and selects nothing. `click` and
`drag` convert using the terminal's cell size.

At 120 columns the canvas pane opens to the right of the transcript, so a
node's rightmost `find` hit is the one in the pane; the transcript keeps the
same words further left.

Dictate what the model writes. On haiku a reply follows an instruction like
"Reply with only one mermaid fence and no other text … Use no tools." closely
enough that the label, not the model, is what gets tested.

## Evidence

Every `ask` and `screen` saves a numbered screen in
`target/verify/<run>/screens/`, and `cleanup` copies the session's `.jsonl`
into `target/verify/<run>/transcript/`. `target/` is ignored by git; the
evidence stays until you delete it.

A proof has the action and the state it produced: the screen before and after,
and for anything stored, the `labels` or `carry` line from the transcript,
which is what the model reads back. A drawing on screen is not proof that the
stored message is labelled, and a stored label is not proof that anything was
drawn: show both.

## Cleanup

```sh
$V cleanup
```

It copies the transcript into the evidence, closes only the Rex window this
run opened, and removes the run's folder and its `~/.claude/projects/` folder.
It never kills by process name. Run it after every failed attempt too, then
check the evidence is still there:

```sh
ls target/verify/latest/screens target/verify/latest/transcript
```
