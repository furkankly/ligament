# Compaction carry: features/compaction.md.
. "$(dirname "$0")/lib.sh"

"$V" paste "$FIRST" first >/dev/null
need 'verify-one@1 stored' "$V" expect-label '^assistant: ```mermaid version=verify-one@1$'
"$V" paste "$(typed 'parent=verify-one' 'fail --> log[log]')" second >/dev/null
need 'verify-one@2 stored' "$V" expect-label '^user: ```mermaid version=verify-one@2 parent=verify-one@1$'

"$V" ask '/compact' compact >/dev/null
check carry-message "$V" expect-carry 'verify-one@1, by the assistant'
check carry-message-user "$V" expect-carry 'verify-one@2 parent=verify-one@1, by the user'
# Only the carry has this row; the drawings before the compaction do not.
check carry-on-screen "$V" expect-screen --scroll 4 'verify-one@2 parent=verify-one@1, by the user'

"$V" paste "$(typed 'parent=verify-one' 'ship --> done[done]')" after >/dev/null
check carry-numbering "$V" expect-label '^user: ```mermaid version=verify-one@3 parent=verify-one@2$'

# docs/TODO.md: the second compaction's carry was not seen on screen.
"$V" ask '/compact' compact-again >/dev/null
check carry-second-message "$V" expect-carry 'verify-one@3 parent=verify-one@2, by the user'
check carry-second-on-screen "$V" expect-screen --scroll 4 'verify-one@3 parent=verify-one@2, by the user'

finish
