# Versions and labels: features/versions.md.
. "$(dirname "$0")/lib.sh"

"$V" paste "$FIRST" first >/dev/null
need 'verify-one@1 stored' "$V" expect-label '^assistant: ```mermaid version=verify-one@1$'
check label-new "$V" expect-screen 'verify-one@1 · Verify one'

"$V" paste "$(typed 'parent=verify-one' 'fail --> log[log]')" by-name >/dev/null
check label-by-name "$V" expect-label '^user: ```mermaid version=verify-one@2 parent=verify-one@1$'

"$V" paste "$(typed 'parent=verify-one@1' 'ship --> done[done]')" exact >/dev/null
check label-exact "$V" expect-label '^user: ```mermaid version=verify-one@3 parent=verify-one@1$'

"$V" ask 'Revise the newest version of that graph: add node audit[audit] with build --> audit. Reply with only the fence, opening line ```mermaid parent=verify-one, keep the title. Use no tools.' model >/dev/null
check label-by-name-model "$V" expect-label '^assistant: ```mermaid version=verify-one@4 parent=verify-one@3$'
check label-drawn "$V" expect-screen 'verify-one@4 · Verify one · parent verify-one@3'

"$V" ask 'Reply with only one mermaid fence and no other text, opening line ```mermaid parent=nothing-here@4, frontmatter title: Orphan, body flowchart LR, a --> b. Use no tools.' unknown >/dev/null
check label-unknown-parent "$V" expect-label '^assistant: ```mermaid version=orphan@1$'
check label-unknown-said "$V" expect-screen 'orphan@1 · Orphan · parent=nothing-here@4 named no version'

# A revision sent while the model answers. Claude Code delivers it into the
# running turn as a queued prompt, numbered when it is sent, while the reply
# that turn ends with is numbered when it is stored.
"$V" type 'Run the shell command sleep 20 with the Bash tool. After it finishes, reply with only one mermaid fence, opening line ```mermaid parent=verify-one, title Verify one, the newest version of the graph plus build --> late[late].'
"$V" key enter
sleep 5
need 'the model is still answering' "$V" expect-busy
# Without the quiet line: the turn must still end with its own version, or
# there is nothing for the queued one to collide with.
QUIET='' "$V" paste "$(QUIET='' typed 'parent=verify-one' 'ship --> early[early]')" mid-turn >/dev/null
check label-mid-turn-queued "$V" expect-label '^queued: ```mermaid version=verify-one@[0-9]+ parent=verify-one@[0-9]+$'
replyAfterQueued() {
  "$V" labels | sed -n '/^queued: /,$p' | grep -qE '^assistant: ```mermaid version=verify-one@[0-9]+ parent=' ||
    { echo "the turn ended without a version of its own" >&2; return 1; }
}
need 'the turn ended with its own version' replyAfterQueued
check label-mid-turn-unique "$V" expect-unique-labels
# Once the turn is over, the revision sent during it can still be opened.
queued=$("$V" labels | sed -n 's/^queued: ```mermaid version=\([^ ]*\).*/\1/p' | head -1)
"$V" ask "/graph $queued" reach >/dev/null
check label-mid-turn-reach "$V" expect-pane "$queued · Verify one"
# Keys reach the pane after a click on a node; one that missed leaves it open.
# The pane may open scrolled, with the first node past its left edge.
closePane() {
  read -r row col < <("$V" find build | head -1)
  "$V" click "$((col + 1))" "$row"
  "$V" type q
  "$V" expect-no-pane
}
closePane >/dev/null 2>&1 || need 'the pane is closed' closePane

# A label typed into a fence that is stored as written. A stalled freeze stores
# a reply so; a fence the person types with no parent= is stored so too, and
# reaches the same drawing, which reads the fence's own version=.
"$V" paste "$(typed 'version=verify-one@99' 'fail --> retry[retry]')" typed-label >/dev/null
check label-typed-not-shown "$V" expect-screen --absent 'verify-one@99 · '

# A revision sent while the model only writes. With no tool call to end, it
# waits for the turn and goes out after it, so the reply ahead of it is stored
# first, and the revision is numbered after that reply.
"$V" type 'Use no tools. Write about 3000 words on the history of rivers in plain prose, in at least twelve sections. End with one mermaid fence. Its opening line is exactly three backticks then: mermaid parent=verify-one   Its body is the newest version of the graph, frontmatter title kept, with one line added: parse --> source[source]'
"$V" key enter
sleep 2
need 'the model is still writing' "$V" expect-busy
"$V" paste "$(typed 'parent=verify-one' 'fail --> notify[notify]')" mid-reply >/dev/null
# The reply must be a new version, not a copy of one, or there is nothing for
# the revision to collide with.
replyBeforeSent() {
  local reply
  reply=$("$V" labels | grep -B1 -E '^user: ```mermaid .*parent=' | tail -2 | head -1 |
    sed -n 's/^assistant: ```mermaid version=\(verify-one@[0-9]*\) parent=.*/\1/p')
  [ -n "$reply" ] || { echo "the reply ahead of the revision stored no version of its own" >&2; return 1; }
  [ "$("$V" labels | grep -E '^assistant: ' | grep -c "version=$reply ")" -eq 1 ] ||
    { echo "the reply ahead of the revision is a copy of $reply" >&2; return 1; }
}
need 'the reply ahead of the revision is a new version' replyBeforeSent
check label-mid-reply-unique "$V" expect-unique-labels

# The same while the reply holds a graph and then a tool call. The revision is
# numbered at Enter, the reply is stored, and the revision is delivered into
# the turn after the tool.
"$V" type 'Write about 2000 words on the history of rivers in plain prose, in at least eight sections. Then revise the graph with one fence, opening line ```mermaid parent=verify-one, keep the title, the newest version of the graph plus parse --> origin[origin]. Right after the fence, in the same response, run the shell command sleep 15 with the Bash tool. After it finishes, reply with only the word finished and draw nothing.'
"$V" key enter
sleep 2
need 'the model is still writing, before its tool call' "$V" expect-busy
QUIET='' "$V" paste "$(QUIET='' typed 'parent=verify-one' 'fail --> page[page]')" mid-tool >/dev/null
replyBeforeDelivered() {
  local reply
  reply=$("$V" labels | grep -B1 -E '^queued: ' | tail -2 | head -1 |
    sed -n 's/^assistant: ```mermaid version=\(verify-one@[0-9]*\) parent=.*/\1/p')
  [ -n "$reply" ] || { echo "the reply ahead of the revision stored no version of its own" >&2; return 1; }
  [ "$("$V" labels | grep -E '^assistant: ' | grep -c "version=$reply ")" -eq 1 ] ||
    { echo "the reply ahead of the revision is a copy of $reply" >&2; return 1; }
}
need 'the reply ahead of the delivered revision is a new version' replyBeforeDelivered
check label-mid-tool-unique "$V" expect-unique-labels
delivered=$("$V" labels | sed -n 's/^queued: ```mermaid version=\([^ ]*\).*/\1/p' | tail -1)
"$V" ask '/graph list' mid-tool-list >/dev/null
check label-mid-tool-listed "$V" expect-screen "$delivered  Verify one · parent .*· newest"

finish
