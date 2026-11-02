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
- `label-unknown-status` the person is told: `parent=<x> names no version in the conversation; stored as a new graph, <v>`.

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

- **New graph (`label-new`).** `$V ask "$FIRST" first`, then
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
- **Unknown parent (`label-unknown-parent`, `label-unknown-status`).**
  `$V ask 'Reply with only one mermaid fence and no other text, opening line ```mermaid parent=nothing-here@4, frontmatter title: Orphan, body flowchart LR, a --> b. Use no tools.' unknown`,
  then ``$V expect-label '^assistant: ```mermaid version=orphan@1$'`` and
  `$V expect-status 'parent=nothing-here@4 names no version'`.

## Gotchas

- `$V labels` reads only user and assistant messages. A plain `grep` of the
  `.jsonl` also matches the prompts that dictated the fences.
- `label-by-name-model` depends on the model writing `parent=`. One run
  stored a dictated revision as a new graph, `verify-one-2@1`; the stored
  message cannot show whether haiku left `parent=` out or the mod dropped it.
  `label-by-name` and `label-exact` take the model out of it: if they pass and
  this fails, look at the model's reply first.
- `label-unknown-status` failed on 2026-11-02: the stored graph is right, but
  by the end of the turn the status line shows the drawing's
  `drew … · orphan@1` instead. A product gap, not a broken check.
- Haiku's prose about versions can be wrong; judge the stored labels.
