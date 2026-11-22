# Canvas: features/canvas.md. Every edit is checked twice: on the pane as it
# happens, and in the line the send stores.
. "$(dirname "$0")/lib.sh"

# The rightmost hit is the pane's, at 120 columns.
at() { "$V" find "$1" | head -1; }
rowOf() { at "$1" | cut -d' ' -f1; }
clickOn() { local r c; read -r r c < <(at "$1"); "$V" click "$((c + 1))" "$r"; }
isAtRow() { [ "$(rowOf "$1")" = "$2" ] || { echo "$1 is at row $(rowOf "$1"), not $2" >&2; return 1; }; }

"$V" paste "$FIRST" first >/dev/null
need 'verify-one@1 stored' "$V" expect-label '^assistant: ```mermaid version=verify-one@1$'

"$V" ask '/graph verify-one' open >/dev/null
check canvas-open "$V" expect-pane 'verify-one@1 · Verify one'

# The button works before a click has given the graph the keys, when `?` is
# still Claude Code's own.
pressKeys() { local r c; read -r r c < <(at '?  keys'); "$V" click "$((c + 1))" "$r"; }
pressKeys
check canvas-keys-open "$V" expect-pane 'undo / redo'
pressKeys
check canvas-keys-close "$V" expect-pane --absent 'undo / redo'

# The row under the picture says the keys for what is selected.
check canvas-hint-nothing "$V" expect-pane 'click +select'
clickOn parse
check canvas-select "$V" expect-pane '●parse●'
check canvas-hint-node "$V" expect-pane 'drag +move +e +connect'

# Any key closes it and does nothing else: `d` would open the node's detail.
"$V" type '?'
check canvas-keys-open-selected "$V" expect-pane 'undo / redo'
"$V" type d
check canvas-keys-any-key "$V" expect-pane --absent 'undo / redo'
check canvas-keys-key-swallowed "$V" expect-pane --absent 'detail of parse'

# So does a click, which leaves the selection where it was. On the box's own
# words: it covers the nodes, so a search for one finds the transcript's copy.
"$V" type '?'
read -r srow scol < <(at 'undo / redo')
"$V" click "$((scol + 1))" "$srow"
check canvas-keys-click "$V" expect-pane --absent 'undo / redo'
check canvas-keys-click-swallowed "$V" expect-pane '●parse●'

read -r row col < <(at parse)
"$V" drag "$((col + 1))" "$row" "$((col + 1))" "$((row + 6))"
check canvas-drag isAtRow parse "$((row + 6))"

# From parse's right handle to ship's left border, its target handle.
read -r hrow hcol < <(at '●parse●')
read -r srow scol < <(at ship)
"$V" drag "$((hcol + 6))" "$hrow" "$((scol - 1))" "$srow"

# What is changed and not yet sent is counted on the bar: the link just made.
check canvas-pending "$V" expect-pane '1 change · s sends'

# Typing is given up by its chord, the name as it was; and by a key typed into
# the prompt after Escape has handed the keys back, which is all Escape can do.
clickOn build
"$V" key enter
"$V" key x ctrl+r
check canvas-type-cancel "$V" expect-pane --absent '▌'
check canvas-type-cancel-kept "$V" expect-pane '●build●'
"$V" key enter
"$V" key x esc
"$V" key z
check canvas-type-escape "$V" expect-pane --absent '▌'
"$V" key backspace

clickOn fail
"$V" key enter
check canvas-rename-hint "$V" expect-pane 'enter  save'
"$V" key backspace backspace backspace backspace
"$V" type reject
"$V" key enter
check canvas-rename "$V" expect-pane 'reject'

# An edge's label, on the `no` edge, whose ends stay until the send: selected,
# says itself, typed over.
clickOn '─no─'
check canvas-edge-select "$V" expect-pane 'valid\? → reject'
"$V" key enter
check canvas-edge-hint "$V" expect-pane 'enter  save'
"$V" key backspace backspace
"$V" type refused
"$V" key enter
check canvas-edge-label "$V" expect-pane 'refused'
check canvas-edge-label-gone "$V" expect-pane --absent '─no─'

# A detail: none yet, then one typed, on its border, whole in the box, then sent.
clickOn parse
check canvas-detail-none "$V" expect-pane 'no detail — d to edit'
check canvas-detail-unmarked "$V" expect-pane --absent '…'
"$V" type d
check canvas-detail-box "$V" expect-pane 'detail of parse'
check canvas-detail-hint "$V" expect-pane 'enter  save'
"$V" type 'reads the source and hands back tokens, then the words go on to the check with every one of their positions kept for the errors'
"$V" key enter
check canvas-detail-closed "$V" expect-pane --absent 'detail of parse'
check canvas-detail-marked "$V" expect-pane '…╯'
check canvas-detail-cut "$V" expect-pane 'd for the rest'
"$V" type d
check canvas-detail-whole "$V" expect-pane 'for the errors'
"$V" key enter

clickOn build
"$V" key delete
check canvas-delete "$V" expect-pane --absent 'build'

"$V" type u
check canvas-undo "$V" expect-pane 'build'
"$V" type U
check canvas-redo "$V" expect-pane --absent 'build'

# A link by key: `e` on a node, then a click on where it goes, no handle
# pressed. `e` again gives one up.
clickOn reject
"$V" type e
check canvas-connect-key-hint "$V" expect-pane 'reject → …'
"$V" type e
check canvas-connect-key-given-up "$V" expect-pane --absent 'to cancel'
"$V" type e
clickOn ship
check canvas-connect-key "$V" expect-pane --absent 'to cancel'

# A new node, from the selection, named as it is made. With no name it is gone.
clickOn ship
"$V" type a
check canvas-add-names "$V" expect-pane 'enter  save'
"$V" key enter
check canvas-add-unnamed "$V" expect-pane --absent '▌'
check canvas-add-unnamed-hint "$V" expect-pane --absent 'enter  save'
check canvas-add-unnamed-selection "$V" expect-pane '●ship●'
# `a` and a name starting with a command's letter, pressed together, which the
# overlay posts as one.
"$V" key a q
check canvas-add-letter-not-close "$V" expect-pane 'q▌'
"$V" key backspace enter
"$V" key a s
check canvas-add-letter-not-send "$V" expect-pane 's▌'
"$V" key backspace enter
"$V" type a
"$V" type notify
"$V" key enter
check canvas-add "$V" expect-pane 'notify'

"$V" type s
# The fence, not the line above it, which a tall prompt scrolls out of view.
check canvas-send-prompt "$V" expect-screen '```graph parent=verify-one@1'
"$V" key enter
"$V" wait sent >/dev/null
check canvas-send-stored "$V" expect-label '^user: ```graph version=verify-one@2 parent=verify-one@1$'
check canvas-send-connect "$V" expect-label '^user: graph verify-one@2 — .*connected `parse` to `ship`'
check canvas-send-connect-key "$V" expect-label '^user: graph verify-one@2 — .*`reject` to `ship`'
check canvas-send-rename "$V" expect-label '^user: graph verify-one@2 — .*renamed `fail` to `reject`'
check canvas-send-label "$V" expect-label '^user: graph verify-one@2 — .*relabelled `valid\?` to `reject`'
check canvas-send-detail "$V" expect-label '^user: graph verify-one@2 — .*edited the detail of `parse`'
check canvas-send-add "$V" expect-label '^user: graph verify-one@2 — .*added `notify`.*connected .*`ship` to `notify`'
check canvas-send-delete "$V" expect-label '^user: graph verify-one@2 — .*removed `build`'

# The model may answer the send by drawing a version of its own, which is then
# the newest: the check is for whichever is, as the stored labels say.
newest=$("$V" labels | grep -oE 'version=verify-one@[0-9]+' | sed 's/.*@//' | sort -n | tail -1)
"$V" ask '/graph verify-one' reopen >/dev/null
check canvas-open-newest "$V" expect-pane "verify-one@$newest · Verify one"
clickOn parse
"$V" type q
check canvas-close "$V" expect-no-pane

# The agent draws a version while a canvas is open on an older one. The send
# lands last, so it takes the next number, and its parent stays what it edited.
"$V" type 'Run the shell command sleep 15 with the Bash tool. After it finishes, reply with only one mermaid fence, opening line ```mermaid parent=verify-one, the newest version of the graph, title kept, plus ship --> agentnode[agentnode].'
"$V" key enter
sleep 4
opened=$("$V" labels | grep -oE 'version=verify-one@[0-9]+' | sed 's/.*@//' | sort -n | tail -1)
"$V" type '/graph verify-one'
"$V" key enter
sleep 4
need 'the canvas opened while the agent is at work' "$V" expect-pane "verify-one@$opened · Verify one"
clickOn reject
"$V" key enter
"$V" type 2
"$V" key enter
agentDrew() {
  local i
  for i in $(seq 1 24); do
    "$V" labels | grep -qE "^assistant: \`\`\`mermaid version=verify-one@$((opened + 1)) parent=" && return 0
    sleep 5
  done
  echo "the agent drew no version while the canvas was open" >&2
  return 1
}
need 'the agent drew a version while the canvas was open' agentDrew
"$V" type s
"$V" key enter
"$V" wait branch >/dev/null
check canvas-send-after-agent "$V" expect-label "^user: \`\`\`graph version=verify-one@$((opened + 2)) parent=verify-one@$opened\$"
check canvas-send-after-agent-unique "$V" expect-unique-labels

# An edit and the send pressed together, which the overlay posts as one: the
# edit is in what is sent. Two keys, not typed text, which arrives as a paste.
"$V" ask '/graph verify-one' burst >/dev/null
clickOn ship
"$V" key delete s
check canvas-send-burst "$V" expect-screen '^❯.{1,2}graph verify-one — .*removed `ship`'

# An edge turned round, a node dragged out of its group and a group drawn
# round two nodes, on a graph with a group. `r` twice is the edge as it was,
# with nothing to send.
"$V" ask 'Reply with only one mermaid fence and no other text. Frontmatter title: Verify group. Body: flowchart LR, then these statements each on its own line: alpha[alpha] -->|first| beta[beta] ; subgraph grp [Group] ; beta --> gamma[gamma] ; end ; gamma --> delta[delta]. Use no tools.' grouped >/dev/null
need 'verify-group@1 stored' "$V" expect-label '^assistant: ```mermaid version=verify-group@1$'
"$V" ask '/graph verify-group' open-grouped >/dev/null
clickOn first
check canvas-hint-edge "$V" expect-pane 'r +reverse'
"$V" type r
check canvas-reverse "$V" expect-pane 'beta → alpha'
check canvas-reverse-pending "$V" expect-pane '1 change · s sends'
"$V" type r
check canvas-reverse-back "$V" expect-pane 'alpha → beta'
check canvas-reverse-back-clean "$V" expect-pane --absent 's sends'
"$V" type r
# A link aimed back at its own start is a loop: one more change, and the
# link no longer under way. On `beta`, which the pane shows whole.
clickOn beta
"$V" type e
check canvas-loop-aiming "$V" expect-pane 'beta → …'
clickOn beta
check canvas-loop "$V" expect-pane '2 changes · s sends'
check canvas-loop-made "$V" expect-pane --absent 'to cancel'
read -r grow gcol < <(at gamma)
"$V" drag "$((gcol + 1))" "$grow" "$((gcol + 1))" "$((grow + 9))"
check canvas-regroup "$V" expect-pane '3 changes · s sends'
# Fitted, since a node cut by the pane's edge is found in the transcript.
# `m` holds the selection while a second node is clicked, and says so; `g`
# lets go of it, so a node can be dragged again.
"$V" type f
"$V" type m
check canvas-several "$V" expect-pane 'selecting several · 1 selected'
clickOn delta
"$V" type g
check canvas-group-names "$V" expect-pane 'enter  save'
check canvas-several-ended "$V" expect-pane --absent 'selecting several'
"$V" type Tail
"$V" key enter
check canvas-group "$V" expect-pane '│ Tail'
"$V" type s
"$V" key enter
"$V" wait regrouped >/dev/null
check canvas-send-reverse "$V" expect-label '^user: graph verify-group@2 — .*reversed `alpha` to `beta`'
check canvas-send-regroup "$V" expect-label '^user: graph verify-group@2 — .*regrouped `gamma`'
check canvas-send-group "$V" expect-label '^user: graph verify-group@2 — .*added `Tail`.*regrouped .*`delta`'
check canvas-send-loop "$V" expect-label '^user: graph verify-group@2 — .*connected .*`beta` to `beta`'

finish
