# Drawing in the transcript: features/drawing.md.
. "$(dirname "$0")/lib.sh"

"$V" paste "$FIRST" draw >/dev/null
check draw-fence "$V" expect-screen 'verify-one@1 · Verify one'
check draw-stored "$V" expect-label '^assistant: ```mermaid version=verify-one@1$'
# A drawing's size is for the debug log; the status line stays the person's.
check draw-status-quiet "$V" expect-screen --absent 'graph: drew'

"$V" ask 'Reply with only one mermaid fence and no other text. Frontmatter title: Left out. Body: flowchart LR, then a[alpha] --> b[beta] on one line, then a --o c on its own line. Use no tools.' left-out >/dev/null
check draw-left-out "$V" expect-screen 'left out: '

# Labels a terminal draws two cells a character. A grid of cells cannot say
# them, so the drawing is text, its borders in line.
"$V" paste "$(printf '%s\n```mermaid\n---\ntitle: Wide\n---\nflowchart LR\n  a[登录 用户] -->|送信| b[検証 ok]\n```' "$QUIET")" wide >/dev/null
check draw-wide "$V" expect-screen '│登录 用户│─+送信─+▶│検証 ok│'

# Seven chains of six steps: too wide for 120 columns down and across, so
# it is listed, a row a node and a row a link.
grid() {
  printf '%s\n```mermaid\n---\ntitle: Grid\n---\nflowchart TB\n' "$QUIET"
  for c in 1 2 3 4 5 6 7; do
    for r in 1 2 3 4 5; do
      printf '  n%d%d[step %d of chain %d] --> n%d%d[step %d of chain %d]\n' "$c" "$r" "$r" "$c" "$c" $((r + 1)) $((r + 1)) "$c"
    done
  done
  printf '```'
}
"$V" paste "$(grid)" listed >/dev/null
check draw-listed-links "$V" expect-screen '→ step 6 of chain 7'
check draw-listed "$V" expect-screen --scroll 4 'needs [0-9]+ columns to draw and has 120'

# The same message in a wider window is the drawing, and the list again in
# the window it began in: the hook draws for the room there is.
. "$VERIFY_RUN/run.env"
rex block call -s "$SESSION" -b "$BLOCK" resize '{"columns":170,"rows":48}' >/dev/null
check draw-listed-widened "$V" expect-screen '│step 6 of chain 1│ +│step 6 of chain 2│'
rex block call -s "$SESSION" -b "$BLOCK" resize '{"columns":120,"rows":48}' >/dev/null
check draw-listed-narrowed "$V" expect-screen '→ step 6 of chain 7'

finish
