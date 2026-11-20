# Canvas

`/graph <name>` opens a version as an editable canvas in a pane. A person
selects, drags, connects, renames and removes nodes, then sends: the
pane closes and the prompt holds a line saying what changed and the graph,
which is stored with the next version number when sent.

## Sub-features

- `canvas-open` `/graph <name>` opens the newest version, the person's or the model's, its header the drawing's own line, `<name>@n · <Title> · parent …`.
- `canvas-select` a click selects a node: `●` handles on its border, its title and detail under the picture.
- `canvas-drag` dragging a node moves it and re-routes its edges.
- `canvas-connect` dragging from a selected node's `●` handle to another node's handle adds an edge.
- `canvas-rename` `enter` on a selected node edits its name, `enter` again keeps the edit.
- `canvas-delete` `delete` removes the selected node.
- `canvas-connect-key` `e` starts a link from the selected node, and the strip says its ends and what to press; selecting another node aims it, by arrows, `tab` or a click; a click makes it, as does `enter`; `e` again gives it up.
- `canvas-loop` a link started with `e` and aimed back at its own start, by a click on it or `enter`, is a loop: drawn over its node with ends of its own, and sent as `connected X to X`.
- `canvas-reverse` `r` turns the selected edge round, the strip saying its ends the other way; `r` again puts it back and nothing is pending.
- `canvas-regroup` a node dropped with its middle outside its group leaves it, and one dropped in a group joins it. The group's border stays put during the drag, and the strip says `drop to move it out of X` or `drop to move it into X`; a node dropped inside and sticking out grows the group.
- `canvas-group` `g` draws a group round the selected nodes with its name open, as `a` adds a node; `enter` on no name takes it away again.
- `canvas-several` `m` holds the selection so a click selects another node or deselects one, and no edge can be selected; and the strip says `selecting several · n selected` and the ways out; no node can be dragged until `m` again or `g` ends it.
- `canvas-type` a name, a label or a detail is typed as a line is in a shell: the arrows, `home` and `end` move the caret, `ctrl+w` and `ctrl+u` take a word or the line away, and every space typed shows. `enter` or a click elsewhere keeps it; `ctrl+r` gives it up, as does typing in the prompt after Escape.
- `canvas-pending` what has changed since the canvas opened and is not yet sent is counted on the bar, `2 changes · s sends`, and gone from it when undone.
- `canvas-add` `a` adds a node connected from the selected one, with its name open; `enter` on no name takes it away again.
- `canvas-edge-label` a click selects an edge and the strip says its ends and label; `enter` types over its label, and an empty one takes it away.
- `canvas-detail` `d` opens the selected node's detail in a box to read and type in; a node with one has `…` on its border, one without says `no detail — d to edit`, and an empty one takes it away.
- `canvas-undo` `u` takes the last edit back: `delete`'s node returns.
- `canvas-redo` `U` makes it again.
- `canvas-send` `s` closes the pane and puts `graph <name> — <changes> (parent <name>@n)` and the graph in the prompt; sending stores it as `<name>@n+1`.
- `canvas-close` `q` closes the pane without sending.
- `canvas-hint` the row under the picture names the keys and gestures for what is selected or under way: a node (`drag move`, `e connect`, `g group`), a group, an edge (`enter label`, `r reverse`, `del remove`), a drag (`drop into a group, or out of one`), several, typing, or nothing.
- `canvas-keys` `?`, or the `? keys` button, covers the graph with every key; any key or click closes it and does nothing else.

Checked by `scripts/journeys/canvas.sh`: each edit on the pane as it happens,
then again in the line the send stores (`canvas-send-connect`,
`canvas-send-rename`, `canvas-send-delete`, `canvas-send-reverse`,
`canvas-send-regroup`, `canvas-send-group`), and
`canvas-open-newest` for the person's version opening as the newest,
`canvas-send-after-agent` for a send landing after a version the agent drew
while the canvas was open, and `canvas-send-burst` for an edit and `s` pressed
together. The
journey deletes `build` rather than `ship`, so the connection to `ship` is
still there to be named.

## How to get to it (user POV)

- Type `/graph <name>` or `/graph <name>@n`.
- Click and drag over the pane; keys go to the canvas once it has been clicked.

## Driving it with verify

Preconditions:

- The run from [versions.md](versions.md) continued: `verify-one@3` is the
  newest version, with nodes `parse`, `valid?`, `build`, `fail`, `ship`.
- The terminal is 120x48, as `launch` leaves it.

`<row> <col>` below is what `$V find` prints first: the rightmost hit, which
is the one in the pane. The coordinates in the results are from the
2026-11-02 run.

- **Open (`canvas-open`).** Run `$V ask '/graph verify-one' open`. The pane
  opens right of the transcript, its header
  `verify-one@3 · Verify one · parent verify-one@1`. The graph is drawn with
  `click a node for its detail` under it.
- **Select (`canvas-select`).** `$V find parse` (21 70), then
  `$V click <col+1> <row>` and `$V screen select`: the node reads `●parse●`
  and the lines under the picture read `parse` and `no detail`.
- **Drag (`canvas-drag`).** `$V drag <col+1> <row> <col+1> <row+6>` and
  `$V screen drag`: `parse` sits six rows lower (27) and its edge to `valid?`
  bends down to reach it.
- **Connect (`canvas-connect`).** With `parse` selected, `$V find '●parse●'`
  gives its left handle (27 69); the right handle, where an edge starts, is 6
  columns after it (75). `$V find ship` (18 115) gives the word; the target
  handle is the left border, one column before it (114). Run
  `$V drag 75 27 114 18` with your numbers and `$V screen connect`: an edge
  runs from `parse` into `ship`.
- **Rename (`canvas-rename`).** Click `fail` as in Select, then `$V key enter`
  to edit its name, `$V key backspace backspace backspace backspace` to clear
  it, `$V type reject`, `$V key enter`, `$V screen rename`: the node reads
  `reject`, and so does the line under the picture.
- **Delete (`canvas-delete`).** Click `ship`, then `$V key delete` and
  `$V screen delete`: `ship` and its edges are gone from the pane.
- **Send (`canvas-send`).** `$V type s` and `$V screen sent`: the pane is
  closed and the prompt holds the line and a `graph parent=verify-one@3`
  fence. Then `$V key enter` and `$V wait sent`. `$V labels` ends with
  ``user: graph verify-one@4 — removed `ship`; renamed `fail` to `reject` (parent verify-one@3)``
  and ``user: ```graph version=verify-one@4 parent=verify-one@3``.
- **Close (`canvas-close`).** `$V ask '/graph verify-one' reopen`: the title
  now reads the newest version, the person's, or one the model drew in
  answer to the send. Click a node, `$V type q`,
  `$V screen closed`: no `✕` on screen and the prompt is empty.

## Gotchas

- The mouse must go in as pixel reports; `click` and `drag` do that. Cell
  reports select nothing, and the pane gives no sign it ignored them.
- At 80x24, the size of a tab no app shows, the pane has no rows for the
  picture and draws only its title and legend. `launch` resizes to 120x48.
- Keys reach the canvas only after a click on the graph. Before that, `d` or
  `s` are typed into the prompt.
- A connection ends only within 2 cells of the target's handle, strictly. A
  release in the middle of a five-letter node is 2 away and adds nothing,
  silently; release on the border.
- `enter` keeps the old name with the cursor at its end: typing appends
  (`failreject`). Clear it first.
- At 120 columns the pane cuts its legend short, so `typing a name — enter to
  finish` never shows. Judge a rename by the node.
- After a send or a reply, the prompt may show a grey suggested reply such as
  `yes, add log back as @5`. Never press enter on it: type, then press enter.
- A drag is a change the send line does not report: only renames,
  connections, deletions and selections are named. A connection to a node
  removed later is not named either.
- The desktop app draws the canvas as SVG or text and is not reached here.
