#!/usr/bin/env bash
# Replays against the real child, `ligament canvas`, what the model has the
# host post to its socket. A line's effect is visible on stdout: `resize` draws
# a frame of that size, `key s` prints `emitted …`.
#
#   replay.sh once     NoLineTwice, which holds: a line posted again is applied once
#   replay.sh gap      NoLineSkipped, from NoResend.cfg: what the child does with a
#                      post that starts above a line it never had
#   replay.sh answer   the child answers 200 once it holds the lines
#
# Exit status 0 means the real child did what the trace says. LIGAMENT names
# the binary to replay against; `ligament` on PATH by default.
set -euo pipefail
LIGAMENT=${LIGAMENT:-ligament}

dir=$(mktemp -d -t ligament-replay)
trap 'kill "$child" 2>/dev/null || true; wait "$child" 2>/dev/null || true; rm -rf "$dir"' EXIT
socket="$dir/s"
printf 'flowchart LR\n  a[alpha] --> b[beta]\n' >"$dir/graph.mmd"
"$LIGAMENT" canvas --listen "$socket" "$dir/graph.mmd" >"$dir/out" &
child=$!

# One post: its lines as the body, the status it was answered with, then time
# for the loop to apply them.
post() {
  printf '%b' "$1" | curl -s -o /dev/null -w '%{http_code}\n' --unix-socket "$socket" \
    -X POST --data-binary @- http://ligament/
  sleep 0.2
}
frames() { awk '$1 ~ /^[0-9]+$/ && $2 ~ /^[0-9]+$/ { print $1 "x" $2 }' "$dir/out" | tr '\n' ' '; }
emitted() { grep -c '^emitted ' "$dir/out" || true; }

for _ in $(seq 1 50); do grep -q '^listening$' "$dir/out" 2>/dev/null && break; sleep 0.1; done
case "${1:-}" in
once)
  # The answer to line 1's post is lost, so the host posts it again with the
  # line after it: the child must apply 1 only the first time.
  post '1 key s\n' >/dev/null
  post '1 key s\n2 resize 30 8\n' >/dev/null
  echo "frames drawn: $(frames)· emits: $(emitted)"
  [ "$(emitted)" = 1 ] || { echo "line 1 was applied $(emitted) times"; exit 1; }
  case " $(frames)" in *" 30x8 "*) ;; *) echo "line 2 was not applied"; exit 1 ;; esac
  echo "holds: line 1 applied once, line 2 applied"
  ;;
gap)
  # A host that dropped lines 1 and 2 unanswered posts 3 alone; 1 and 2 come
  # after. The current host cannot post this: it shows the child has no
  # defence of its own, which is why the host keeps what was not answered.
  post '3 resize 50 12\n' >/dev/null
  post '1 resize 30 8\n2 resize 40 10\n' >/dev/null
  echo "frames drawn: $(frames)"
  case " $(frames)" in *" 40x10 "*) echo "line 2 was applied: not reproduced"; exit 1 ;; esac
  echo "reproduced: lines 1 and 2 were never applied, and nothing said so"
  ;;
answer)
  status=$(post '1 resize 30 8\n')
  echo "answered: $status · frames drawn: $(frames)"
  [ "$status" = 200 ] || { echo "the child did not answer 200"; exit 1; }
  case " $(frames)" in *" 30x8 "*) ;; *) echo "line 1 was not applied"; exit 1 ;; esac
  echo "holds: the post was answered 200 and its line applied"
  ;;
*)
  echo "usage: replay.sh once|gap|answer" >&2
  exit 2
  ;;
esac
