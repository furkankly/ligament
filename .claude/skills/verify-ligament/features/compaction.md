# Compaction carry

`/compact` replaces the conversation with a summary. ligament then adds a
message carrying every graph's history and its newest versions drawn, so a
graph can still be opened and revised, and numbering goes on from where it
was.

## Sub-features

- `carry-message` the transcript holds a message starting `Graphs carried over by ligament`, with a history row per version, such as `verify-one@1, by the assistant`.
- `carry-message-user` a version the person sent is a row too: `verify-one@2 parent=verify-one@1, by the user: …`.
- `carry-on-screen` the carry is drawn in the transcript, just above `/compact ⎿ Compacted`: its header, the history rows, then each carried version under its label.
- `carry-numbering` a revision after the compaction takes the next number after every version before it.
- `carry-second-message`, `carry-second-on-screen` the same after a second compaction, which `docs/TODO.md` reported missing from the screen.
- `carry-large-drawn`, `carry-large-second-drawn` with three graphs of 120 steps each, every graph's newest version is drawn in the carry after the first compaction and after the second.
- `carry-large-second-status` the status line reports the carry's drawings after the second.
- `carry-rebuild-stored`, `carry-rebuild-row` a version the carry left out for room, rebuilt with `parent=` that version, is stored so, and the next carry's row names it as the parent.
- `carry-resume` after leaving and resuming the session, every version still resolves.

Checked by `scripts/journeys/compaction.sh` and, for `carry-large-*` and
`carry-rebuild-*`, `scripts/journeys/compaction-large.sh`; `carry-resume` is
not checked.

## How to get to it (user POV)

- Type `/compact`.
- Claude Code compacts on its own when the context fills.

## Driving it with verify

Preconditions:

- A fresh run, with `verify-one@1` from the model and `verify-one@2` from
  the person: `$V ask "$FIRST" first`, then
  `$V paste "$(typed 'parent=verify-one' 'fail --> log[log]')" second`.

- **Compact (`carry-message`, `carry-message-user`).** `$V ask '/compact' compact`,
  then `$V expect-carry 'verify-one@1, by the assistant'` and
  `$V expect-carry 'verify-one@2 parent=verify-one@1, by the user'`.
- **On screen (`carry-on-screen`).** The view stays at the bottom, so the
  carry is above it: `$V expect-screen --scroll 4 'verify-one@2 parent=verify-one@1, by the user'`.
  Only the carry has that row, so the drawings from before the compaction
  cannot satisfy it.
- **Numbering goes on (`carry-numbering`).**
  `$V paste "$(typed 'parent=verify-one' 'ship --> done[done]')" after`, then
  ``$V expect-label '^user: ```mermaid version=verify-one@3 parent=verify-one@2$'``.
- **A second compaction (`carry-second-message`, `carry-second-on-screen`).**
  `$V ask '/compact' compact-again`, then
  `$V expect-carry 'verify-one@3 parent=verify-one@2, by the user'` and
  `$V expect-screen --scroll 4 'verify-one@3 parent=verify-one@2, by the user'`.

- **Large graphs (`carry-large-*`).** Three graphs from the model,
  `big-a@1` to `big-c@1`, then a revision of each pasted by the person,
  `big "parent=big-a" "Big A" a 120` from `lib.sh`. `$V ask '/compact' compact`,
  then for each graph
  ``$V expect-carry --last '^```mermaid version=big-a@2 parent=big-a@1'``;
  again after a second `/compact`, with
  `$V expect-status 'drew ([0-9]+x[0-9]+ ){6}as cells'`.
- **A rebuild (`carry-rebuild-*`).** The newest carry's first line names what
  it left out for room. Ask the model to rebuild the first of them with
  `parent=` that version, then
  ``$V expect-label '^assistant: ```mermaid version=<name>@[0-9]+ parent=<gone>$'``,
  `/compact` a third time, and
  `$V expect-carry --last '<name>@[0-9]+ parent=<gone>, by the assistant'`.
  When nothing was left out, the journey reports `SKIP carry-rebuild`.

## Gotchas

- The status line is cut short past its width: with six versions it ends
  `big-a@2 …`, so count its drawings rather than look for each label.

- The screen right after `Compacted` shows no carry: it is scrolled out of
  view, not missing. Every on-screen check here pages up.
- A carry row puts the parent between the label and who made it:
  `verify-one@2 parent=verify-one@1, by the user`.
- Compaction takes 10–20 seconds and runs SessionStart hooks afterwards;
  `ask` waits until the screen no longer says `Running SessionStart`.
- `carry-resume` is not scripted: `launch` cannot resume a session yet.
- Three graphs of 30 steps fit the 20 KB carry with nothing left out; the
  large journey uses 120.
