# Drawing in the transcript: features/drawing.md.
. "$(dirname "$0")/lib.sh"

"$V" ask "$FIRST" draw >/dev/null
check draw-fence "$V" expect-screen 'verify-one@1 · Verify one'
check draw-stored "$V" expect-label '^assistant: ```mermaid version=verify-one@1$'
# A drawing's size is for the debug log; the status line stays the person's.
check draw-status-quiet "$V" expect-screen --absent 'graph: drew'

"$V" ask 'Reply with only one mermaid fence and no other text. Frontmatter title: Left out. Body: flowchart LR, then a[alpha] --> b[beta] on one line, then a --o c on its own line. Use no tools.' left-out >/dev/null
check draw-left-out "$V" expect-screen 'left out: '

# Not checked: the engine reflows a fence down to 21 columns wide, so no
# terminal a person works in leaves one too wide to draw (features/drawing.md).

finish
