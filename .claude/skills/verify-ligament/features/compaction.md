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
- `carry-resume` after leaving and resuming the session, every version still resolves.

Checked by `scripts/journeys/compaction.sh`, except `carry-resume`.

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

## Gotchas

- The screen right after `Compacted` shows no carry: it is scrolled out of
  view, not missing. Every on-screen check here pages up.
- A carry row puts the parent between the label and who made it:
  `verify-one@2 parent=verify-one@1, by the user`.
- Compaction takes 10–20 seconds and runs SessionStart hooks afterwards;
  `ask` waits until the screen no longer says `Running SessionStart`.
- `carry-resume` is not scripted: `launch` cannot resume a session yet.
- Large graphs crowd the carry (`docs/TODO.md`); this journey uses small ones.
