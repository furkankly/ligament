# Shared by every journey. A journey runs against VERIFY_RUN, records one line
# per check in its results.tsv, and exits 1 when any check failed.
V="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)/verify"
RESULTS="$(cd "${VERIFY_RUN:?a journey runs inside a run; use \`verify run\`}" && pwd -P)/results.tsv"
: >>"$RESULTS"
failed=0

# A sub-feature: PASS or FAIL, and the journey goes on.
check() {
  local id=$1 out
  shift
  if out=$("$@" 2>&1); then
    printf 'PASS\t%s\n' "$id" | tee -a "$RESULTS"
  else
    printf 'FAIL\t%s\t%s\n' "$id" "$(tr '\n' ' ' <<<"$out")" | tee -a "$RESULTS"
    failed=1
  fi
}

# A precondition: every later check would fail for the same reason, so the
# journey stops and says which one.
need() {
  local what=$1 out
  shift
  out=$("$@" 2>&1) && return 0
  printf 'STOP\t%s\t%s\n' "$what" "$(tr '\n' ' ' <<<"$out")" | tee -a "$RESULTS"
  exit 1
}

# A sub-feature this run could not reach, and why: neither a pass nor a fail.
skip() { printf 'SKIP\t%s\t%s\n' "$1" "$2" | tee -a "$RESULTS"; }

finish() { exit "$failed"; }

# The first graph of every journey, given whole for the model to write back:
# asked to compose a fence from a description, haiku now and then left the
# title out, or the fence, and the journey stopped on a graph named `graph@1`.
# Sent with `paste`, its newlines being part of it.
FIRST='Reply with exactly this fence, character for character, and no other text. Use no tools.
```mermaid
---
title: Verify one
---
flowchart LR
    parse[parse] --> check{valid?}
    check -->|yes| build[build]
    check -->|no| fail[fail]
    build --> ship[ship]
```'

# Said above every fence the person sends, so the model answers it without
# drawing a version of its own, which would take the next number.
QUIET='Reply with only the word ok and draw nothing.'

# A chain of `nodes` steps, typed by the person: large enough to crowd a carry.
big() { # opening line, title, node prefix, nodes
  printf '%s\n```mermaid %s\n---\ntitle: %s\n---\nflowchart LR\n' "$QUIET" "$1" "$2"
  for i in $(seq 2 "$4"); do
    printf '  %s%d[step %d of %s] --> %s%d[step %d of %s]\n' "$3" $((i - 1)) $((i - 1)) "$2" "$3" "$i" "$i" "$2"
  done
  printf '```'
}

# A revision typed by the person: numbered by the mod as it is sent, with no
# model in the way.
typed() { # opening line, extra statement
  printf '%s\n```mermaid %s\n---\ntitle: Verify one\n---\nflowchart LR\n  parse[parse] --> check{valid?}\n  check -->|yes| build[build]\n  check -->|no| fail[fail]\n  build --> ship[ship]\n  %s\n```' "$QUIET" "$1" "$2"
}
