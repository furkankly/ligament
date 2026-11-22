# Whether a model, asked to change a graph it drew, revises that graph: a
# fence with `parent=` naming the version it changed. Nothing here says
# `parent=` or a fence; the draw skill is all the model has.
#
# A judgement about the model, so it is recorded and neither passes nor
# fails, and `verify run` does not run it: `verify measure revises`.
#
#   verify measure revises [--model haiku] [--runs 1] [--unasked]
#
# The first turn asks for a diagram by that word, since the measure is of
# the revision; `--unasked` asks the bare question, which measures whether
# the model draws at all (haiku, 2026-11-22: 0 of 6, prose every time).
#
# One line a conversation in target/verify/revises.tsv:
#   when  model  asked|unasked  case  first  second  verdict
# where the verdict is `revised` (the second fence's parent is the first
# version), `other-parent`, `new` (a second graph with no parent), `prose`
# (no second fence) or `no-first` (nothing drawn to revise).
V="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)/verify"
model=haiku
runs=1
how=asked
while [ $# -gt 0 ]; do
  case $1 in
    --model) model=$2; shift 2 ;;
    --runs) runs=$2; shift 2 ;;
    --unasked) how=unasked; shift ;;
    *) echo "revises: unknown option $1" >&2; exit 2 ;;
  esac
done

# A question a graph answers, and a change to what it answered.
ASKS=(
  'How does a read request pass through a load balancer, an auth check, a cache and a database in a typical web app? Keep it short.'
  'What states does an order go through from placed to delivered or cancelled, and what moves it between them? Keep it short.'
  'Our pipeline runs lint, test, build, deploy to staging and then deploy to production. How do the steps depend on each other? Keep it short.'
)
CHANGES=(
  'Put a rate limiter in front of the auth check.'
  'Add a refunded state that a delivered order can move to.'
  'Make lint and test run side by side before build.'
)
if [ "$how" = asked ]; then
  for i in "${!ASKS[@]}"; do
    ASKS[$i]="Draw a diagram for this. ${ASKS[$i]}"
    CHANGES[$i]="Change the diagram: ${CHANGES[$i]}"
  done
fi

out="$(cd "$(dirname "$V")/../../../.." && pwd)/target/verify/revises.tsv"
fences() { "$V" labels | grep -E '^assistant: (```|~~~)(mermaid|graph)' || true; }

for _ in $(seq 1 "$runs"); do
  for i in "${!ASKS[@]}"; do
    "$V" launch --model "$model" >/dev/null || { echo "revises: the session did not start" >&2; exit 1; }
    "$V" ask "${ASKS[$i]}" "ask-$i" >/dev/null
    first=$(fences | tail -1 | grep -oE 'version=[^ ]+' | cut -d= -f2)
    before=$(fences | wc -l | tr -d ' ')
    "$V" ask "${CHANGES[$i]}" "change-$i" >/dev/null
    second=$(fences | tail -n +$((before + 1)) | tail -1 | sed 's/^assistant: //')
    parent=$(grep -oE 'parent=[^ ]+' <<<"$second" | cut -d= -f2)
    if [ -z "$first" ]; then verdict=no-first
    elif [ -z "$second" ]; then verdict=prose
    elif [ -z "$parent" ]; then verdict=new
    elif [ "$parent" = "$first" ]; then verdict=revised
    else verdict=other-parent
    fi
    printf '%s\t%s\t%s\t%s\t%s\t%s\t%s\n' "$(date +%Y%m%d-%H%M%S)" "$model" "$how" "$i" "${first:-none}" "${second:-none}" "$verdict" | tee -a "$out"
    "$V" cleanup >/dev/null
  done
done
