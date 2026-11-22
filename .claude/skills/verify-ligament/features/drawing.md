# Drawing in the transcript

A `mermaid` fence in a message is drawn in place as a graph, under a line
naming its version and title. What was drawn and how big goes to the debug
log, never the status line. A fence that cannot be drawn whole says so on a
line under the message instead of failing silently.

## Sub-features

- `draw-fence` draws a titled flowchart, with `<name>@1 · <Title>` above it.
- `draw-stored` the stored reply's fence reads `version=<name>@1`.
- `draw-status-quiet` an ordinary drawing leaves the status line alone; its size goes to the debug log.
- `draw-left-out` leaves out a line the reader cannot read and names it beside the drawing, `left out: …`.
- `draw-wide` draws labels in characters two cells wide, as text, with the boxes' borders in line.
- `draw-listed` a graph too wide to draw both ways round is listed under a line saying so.
- `draw-listed-links` the list has a row for each link, by the names a drawing shows.
- `draw-listed-widened` the same message is the drawing once the window is wide enough, 170 columns.
- `draw-listed-narrowed` and the list again when it is narrowed back.
- `draw-skill-fires` the model draws, unasked, when an answer turns on several related things.

Checked by `scripts/journeys/drawing.sh`, except `draw-skill-fires`, which is
a judgement and is recorded, not passed or failed.

## How to get to it (user POV)

- The model replies with a `mermaid` fence.
- The user writes a `mermaid` fence in a prompt.

## Driving it with verify

Preconditions:

- A fresh run from `$V launch` (haiku), except `draw-skill-fires`.

- **Draw a titled graph (`draw-fence`, `draw-stored`, `draw-status-quiet`).**
  `$V paste "$FIRST" draw`, with `FIRST` the dictated prompt in
  `scripts/journeys/lib.sh`. Then
  `$V expect-screen 'verify-one@1 · Verify one'`,
  ``$V expect-label '^assistant: ```mermaid version=verify-one@1$'`` and
  `$V expect-screen --absent 'graph: drew'`.
- **A line left out (`draw-left-out`).**
  `$V ask 'Reply with only one mermaid fence and no other text. Frontmatter title: Left out. Body: flowchart LR, then a[alpha] --> b[beta] on one line, then a --o c on its own line. Use no tools.' left-out`,
  then `$V expect-screen 'left out: '`.
- **Wide characters (`draw-wide`).** `$V paste` a fence with the labels
  `登录 用户` and `検証 ok` and an edge labelled `送信`, then
  `$V expect-screen '│登录 用户│─+送信─+▶│検証 ok│'`.
- **Too wide to draw (`draw-listed`, `draw-listed-links`).** `$V paste` seven
  chains of six steps (`grid` in `scripts/journeys/drawing.sh`), then
  `$V expect-screen '→ step 6 of chain 7'` and
  `$V expect-screen --scroll 4 'needs [0-9]+ columns to draw and has 120'`:
  the list is 78 rows, so its first is pages up.
  Then resize to 170 columns (`rex block call … resize`) and
  `$V expect-screen '│step 6 of chain 1│ +│step 6 of chain 2│'`, back to 120 and
  `$V expect-screen '→ step 6 of chain 7'`.
- **The skill fires (`draw-skill-fires`).** Launch with
  `$V launch --model default`, then
  `$V ask 'In a typical web app, how do the request handler, the auth check, the cache and the database call each other on a read? Keep it short.' skill`.
  Record whether the reply holds a drawing. This is evidence of a judgement,
  not a pass or a fail; repeat with other prompts before concluding anything.

## Gotchas

- A drawing is checked on screen; that it was stored labelled is
  [Versions and labels](versions.md).
- On an 80-column terminal the same graph reports `in 80 cols`; `launch`
  always makes it 120.
- A chain turns to fit, so a graph too wide both ways needs width in both:
  a twelve-node chain at 120 comes out 19 wide and 69 tall (2026-11-02),
  where seven chains of six are 138 wide at their narrowest and are listed
  (2026-11-22). `not drawn — too wide for this terminal` is reachable only
  where a list does not fit either, under 24 columns.
- `draw-skill-fires`, 2026-11-03, Opus 5.5 with high effort, a fresh session
  per prompt: three graph-shaped prompts that never said "diagram" (a
  request path, a service split with dependencies, TCP's states) each loaded
  `ligament:draw` and drew a graph; two that were not (mutex against
  semaphore in two sentences, making tea) loaded nothing and drew nothing, the
  tea as a numbered list. Evidence of a judgement on five prompts, not a
  guarantee; the runs are in `target/verify/skill-fires.tsv`.
- Haiku may add a sentence despite "no other text"; that does not change what
  is drawn.
