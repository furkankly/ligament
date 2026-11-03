#!/usr/bin/env bash
# Replays the two counterexamples TLC finds against the real child,
# `ligament canvas`, writing the control file as `send` would in the order each
# trace has the writes land. A line's effect is visible on stdout: `resize`
# draws a frame of that size, `emit` prints `emitted …`.
#
#   replay.sh overflow   NoLineSkipped, from Overflow.cfg
#   replay.sh reorder    EverySentLineApplied, from Reorder.cfg
#   replay.sh once       NoLineTwice, which holds: a re-read line is not applied again
#   replay.sh acks       the child reports the highest line it applied, `applied <seq>`
#
# Exit status 0 means the real child did what the trace says. LIGAMENT names
# the binary to replay against; `ligament` on PATH by default.
set -euo pipefail
LIGAMENT=${LIGAMENT:-ligament}

dir=$(mktemp -d -t ligament-replay)
trap 'kill "$child" 2>/dev/null || true; wait "$child" 2>/dev/null || true; rm -rf "$dir"' EXIT
control="$dir/control"
: >"$control"
printf 'flowchart LR\n  a[alpha] --> b[beta]\n' >"$dir/graph.mmd"
"$LIGAMENT" canvas --control "$control" "$dir/graph.mmd" >"$dir/out" &
child=$!

# One landed write: the whole file at once, then time for a poll or two.
lands() { printf '%b' "$1" >"$control.next" && mv "$control.next" "$control"; sleep "${2:-0.3}"; }
frames() { awk '$1 ~ /^[0-9]+$/ && $2 ~ /^[0-9]+$/ { print $1 "x" $2 }' "$dir/out" | tr '\n' ' '; }
emitted() { grep -c '^emitted ' "$dir/out" || true; }

sleep 0.5
case "${1:-}" in
overflow)
  # Lines 1..4 sent: `1 resize 30 8`, `2 resize 40 10`, `3 resize 50 12`,
  # `4 emit`, with room for two. Line 1 is read; the next file the child reads
  # already starts at 3; the write holding 2 lands after it.
  lands '1 resize 30 8\n'
  lands '3 resize 50 12\n4 emit\n'
  lands '1 resize 30 8\n2 resize 40 10\n'
  echo "frames drawn: $(frames)· emits: $(emitted)"
  case " $(frames)" in *" 40x10 "*) echo "line 2 was applied: not reproduced"; exit 1 ;; esac
  echo "reproduced: line 2 (resize 40 10) was never applied, and nothing said so"
  ;;
reorder)
  # Lines 1..4 sent by three overlapping sends. The newest write lands first,
  # then the middle one, read only up to line 1 while it lands, then the
  # oldest, holding line 1 alone. The host sends nothing more.
  lands '1 resize 30 8\n2 resize 40 10\n3 resize 50 12\n4 emit\n' 0
  lands '1 resize 30 8\n2 resize 40 10\n3 resize 50 12\n' 0
  lands '1 resize 30 8\n'
  lands '1 resize 30 8\n' 1
  echo "frames drawn: $(frames)· emits: $(emitted)"
  [ "$(emitted)" = 0 ] || { echo "line 4 was applied: not reproduced (a poll saw the newest write)"; exit 1; }
  echo "reproduced: lines 2-4 were never applied; the emit is stranded until the host sends again"
  ;;
once)
  # Every send rewrites the lines before it: the child reads line 1, then a
  # file holding 1 and 2, and must apply 1 only the first time.
  lands '1 emit\n'
  lands '1 emit\n2 resize 30 8\n'
  echo "frames drawn: $(frames)· emits: $(emitted)"
  [ "$(emitted)" = 1 ] || { echo "line 1 was applied $(emitted) times"; exit 1; }
  case " $(frames)" in *" 30x8 "*) ;; *) echo "line 2 was not applied"; exit 1 ;; esac
  echo "holds: line 1 applied once, line 2 applied"
  ;;
acks)
  # The host drops a line only once the child says it applied it.
  lands '1 resize 30 8\n2 resize 40 10\n'
  reported=$(grep -E '^applied [0-9]+$' "$dir/out" | tail -1 || true)
  echo "frames drawn: $(frames)· last report: ${reported:-none}"
  [ "$reported" = "applied 2" ] || { echo "the child did not report applying line 2"; exit 1; }
  echo "holds: the child reported applied 2"
  ;;
*)
  echo "usage: replay.sh overflow|reorder|once|acks" >&2
  exit 2
  ;;
esac
