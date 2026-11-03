# Versions and labels: features/versions.md.
. "$(dirname "$0")/lib.sh"

"$V" ask "$FIRST" first >/dev/null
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
check label-unknown-said "$V" expect-screen 'orphan@1 · Orphan · parent=nothing-here@4 names no version'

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
read -r row col < <("$V" find parse | head -1)
"$V" click "$((col + 1))" "$row"
"$V" type q

# A label typed into a fence that is stored as written. A stalled freeze stores
# a reply so; a fence the person types with no parent= is stored so too, and
# reaches the same drawing, which reads the fence's own version=.
"$V" paste "$(typed 'version=verify-one@9' 'fail --> retry[retry]')" typed-label >/dev/null
check label-typed-not-shown "$V" expect-screen --absent 'verify-one@9 · '

finish
