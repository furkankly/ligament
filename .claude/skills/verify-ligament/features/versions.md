# Versions and labels

Every graph drawn gets a version label, `verify-one@3`, written into the
stored message's opening line together with its exact parent, so the model and
the person name the same version later. A revision names its parent by graph
name or by exact version, and a parent that names nothing is dropped.

## Sub-features

- `label-new` a new graph is stored as `version=<name>@1`, its name made from its title.
- `label-by-name` a fence the person sends with `parent=<name>` is stored as the next number, with the exact parent.
- `label-exact` a fence the person sends with `parent=<name>@k` is stored as the next number, with `parent=<name>@k`.
- `label-by-name-model` the same through the model: a reply with `parent=<name>`.
- `label-drawn` the drawing's line reads `<name>@n · <Title> · parent <name>@k`.
- `label-unknown-parent` a `parent=` naming no version is taken out and the graph stored as new.
- `label-unknown-said` the graph's line tells the person: `<v> · <Title> · parent=<x> named no version, so this is a new graph`.
- `label-mid-turn-queued` a revision the person sends while the model answers is numbered as it is sent, and stored as a queued prompt.
- `label-mid-turn-unique` that revision and the reply the turn ends with do not take the same label.
- `label-mid-turn-reach` once the turn is over, `/graph <label>` opens that revision.
- `label-typed-not-shown` a fence stored with a `version=` the engine does not believe is not drawn under that label.
- `label-mid-reply-unique` a revision sent while the model only writes, which goes out after the turn, does not take the label of the reply it waited behind.
- `label-mid-tool-unique` a revision sent while the model writes a graph and then a tool call, delivered into the turn after the tool, does not take that graph's label.
- `label-mid-tool-listed` `/graph list` holds that revision as the newest version, as the model reads it.

Checked by `scripts/journeys/versions.sh`.

## How to get to it (user POV)

- The model writes a fence with or without `parent=`.
- The person sends a fence with `parent=` in a prompt, typed or from the canvas.

## Driving it with verify

Preconditions:

- A fresh run from `$V launch`.

The person's fences go in with `$V paste`, built by `typed` in
`scripts/journeys/lib.sh`: the mod numbers them as they are sent, with no
model in the way, so these checks fail only for ligament's reasons.

- **New graph (`label-new`).** `$V paste "$FIRST" first`, then
  ``$V expect-label '^assistant: ```mermaid version=verify-one@1$'`` (a
  precondition: the journey stops without it) and
  `$V expect-screen 'verify-one@1 · Verify one'`.
- **By name (`label-by-name`).** `$V paste "$(typed 'parent=verify-one' 'fail --> log[log]')" by-name`,
  then ``$V expect-label '^user: ```mermaid version=verify-one@2 parent=verify-one@1$'``.
- **Exact (`label-exact`).** `$V paste "$(typed 'parent=verify-one@1' 'ship --> done[done]')" exact`,
  then ``$V expect-label '^user: ```mermaid version=verify-one@3 parent=verify-one@1$'``.
- **By name, through the model (`label-by-name-model`, `label-drawn`).**
  `$V ask 'Revise the newest version of that graph: add node audit[audit] with build --> audit. Reply with only the fence, opening line ```mermaid parent=verify-one, keep the title. Use no tools.' model`,
  then ``$V expect-label '^assistant: ```mermaid version=verify-one@4 parent=verify-one@3$'``
  and `$V expect-screen 'verify-one@4 · Verify one · parent verify-one@3'`.
- **Unknown parent (`label-unknown-parent`, `label-unknown-said`).**
  `$V ask 'Reply with only one mermaid fence and no other text, opening line ```mermaid parent=nothing-here@4, frontmatter title: Orphan, body flowchart LR, a --> b. Use no tools.' unknown`,
  then ``$V expect-label '^assistant: ```mermaid version=orphan@1$'`` and
  `$V expect-screen 'orphan@1 · Orphan · parent=nothing-here@4 named no version'`.
- **Mid-turn (`label-mid-turn-queued`, `label-mid-turn-unique`).** Start a
  turn that runs a 20-second `sleep` and ends with a fence
  `parent=verify-one`: `$V type '…'`, `$V key enter`, then `$V expect-busy`
  (a precondition). While it runs,
  `$V paste "$(typed 'parent=verify-one' 'ship --> early[early]')" mid-turn`.
  Then ``$V expect-label '^queued: ```mermaid version=verify-one@[0-9]+ parent=verify-one@[0-9]+$'``
  and `$V expect-unique-labels`, then `$V ask "/graph $queued" reach` and
  `$V expect-pane "$queued · Verify one"`. A precondition between them: the
  turn ended with a version of its own, or uniqueness proves nothing.
- **A typed label (`label-typed-not-shown`).**
  `$V paste "$(typed 'version=verify-one@99' 'fail --> retry[retry]')" typed-label`,
  then `$V expect-screen --absent 'verify-one@99 · '`. A fence the person types
  with no `parent=` is stored as written, as a reply is after a stalled
  freeze, and reaches the same drawing; a stall cannot be made on purpose.
- **Mid-reply (`label-mid-reply-unique`).** Start a turn that uses no tools,
  writes about 3000 words and ends with a fence `parent=verify-one` adding a
  node nothing has drawn yet: `$V type '…'`, `$V key enter`, then
  `$V expect-busy` (a precondition). While it writes,
  `$V paste "$(typed 'parent=verify-one' 'fail --> notify[notify]')" mid-reply`,
  which waits for both turns. A precondition: the row before the revision is
  the reply, with a label no earlier assistant row holds, or there is nothing
  to collide with. Then `$V expect-unique-labels`. The queue's record of the
  revision keeps the number it was given at Enter; the stored row has the one
  it took as it joined.
- **Mid-tool (`label-mid-tool-unique`, `label-mid-tool-listed`).** The same,
  with a fence and then a 15-second `sleep` in one response, and the revision
  sent with no quiet line. A precondition: the row before the `queued:` one is
  the reply, a new version. Then `$V expect-unique-labels`, `$V ask '/graph list'`
  and `$V expect-screen "$delivered  Verify one · parent .*· newest"`. The
  attachment's `prompt` keeps the number from Enter; `$V labels` reads its
  `rendered` text, which is what the model reads and what a resume restores.

## Gotchas

- While a prompt waits behind a reply being written, the screen shows the
  queued prompt and `ctrl+enter to send now` in place of the spinner; the
  busy check reads that line too (2.1.317).
- A copy of a version keeps its label, so two rows with one label are fine
  when their graphs are the same: `expect-unique-labels` compares hashes.
- `/graph` may open the pane scrolled, the first node past its left edge;
  click a middle node such as `build` to give it the keys.

- `$V labels` reads only user and assistant messages. A plain `grep` of the
  `.jsonl` also matches the prompts that dictated the fences.
- `label-by-name-model` depends on the model writing `parent=`. One run
  stored a dictated revision as a new graph, `verify-one-2@1`; the stored
  message cannot show whether haiku left `parent=` out or the mod dropped it.
  `label-by-name` and `label-exact` take the model out of it: if they pass and
  this fails, look at the model's reply first.
- The freeze's report about a reply is drawn with it: a dropped `parent=` at
  the end of that graph's line, which is what `label-unknown-said` reads.
- A prompt sent mid-turn is not a user message: Claude Code delivers it into
  the running turn and stores it as a `queued_command` attachment. `labels`
  reads those as `queued:`; a check of `user:` lines never sees them.
- The queued prompt reaches the model, and the api view, inside the running
  tool's result as a `<system-reminder>`, not as a text block of its own.
  Before the mod read those, `label-mid-turn-unique` and `label-mid-turn-reach`
  failed: both `verify-one@4 parent=verify-one@3`, and `/graph` could not find
  the queued one.
- The mid-turn step stops if haiku botches its own opening line (once:
  ```` ```mermaid title Verify one ````, no `parent=`); rerun it.
- Haiku's prose about versions can be wrong; judge the stored labels.
