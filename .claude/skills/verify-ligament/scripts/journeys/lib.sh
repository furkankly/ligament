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

finish() { exit "$failed"; }

# The first graph of every journey, dictated so the model has nothing to decide.
FIRST='Reply with only one mermaid fence and no other text. Frontmatter title: Verify one. Body: flowchart LR, nodes parse[parse] --> check{valid?}, check -->|yes| build[build], check -->|no| fail[fail], build --> ship[ship]. Use no tools.'

# A revision typed by the person: numbered by the mod as it is sent, with no
# model in the way.
typed() { # opening line, extra statement
  printf '```mermaid %s\n---\ntitle: Verify one\n---\nflowchart LR\n  parse[parse] --> check{valid?}\n  check -->|yes| build[build]\n  check -->|no| fail[fail]\n  build --> ship[ship]\n  %s\n```' "$1" "$2"
}
