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
check label-unknown-status "$V" expect-status 'parent=nothing-here@4 names no version'

finish
