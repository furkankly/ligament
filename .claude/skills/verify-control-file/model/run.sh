#!/usr/bin/env bash
# The check: runs TLC on every config of the control-file model and compares
# each verdict with the one this skill expects. Exit status 0 means every
# config came out as expected, broken rules included.
set -euo pipefail

here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../../../.." && pwd)
jar="$root/target/tla/tla2tools.jar"
# TLC 1.7.4, the version /statechart pins.
url=https://github.com/tlaplus/tlaplus/releases/download/v1.7.4/tla2tools.jar
sum=936a262061c914694dfd669a543be24573c45d5aa0ff20a8b96b23d01e050e88

if [ ! -f "$jar" ]; then
  mkdir -p "$(dirname "$jar")"
  curl -fsSL -o "$jar" "$url"
fi
echo "$sum  $jar" | shasum -a 256 -c - >/dev/null || { echo "run.sh: $jar is not TLC 1.7.4" >&2; exit 1; }

# The rules each config breaks, checked one rule at a time so one broken rule
# cannot hide another. Change a line here only with the model, and say why in
# the skill.
expected() {
  case "$1" in
    ControlFile) echo "none" ;;
    Overflow) echo "NoLineSkipped" ;;
    Reorder) echo "EverySentLineApplied" ;;
    Sound) echo "none" ;;
    NoFilter) echo "NoLineTwice" ;;
    AckedOnly) echo "EverySentLineApplied" ;;
  esac
}

# One rule: `breaks`, `holds`, or `error`.
verdict() { # config, rule
  local work="$root/target/tla/run/$1/$2"
  rm -rf "$work" && mkdir -p "$work"
  # The config's constants, with this rule alone to check.
  sed -e '/^INVARIANTS/d' -e '/^PROPERTY/d' "$here/$1.cfg" >"$work/check.cfg"
  case "$2" in
    EverySentLineApplied) echo "PROPERTY $2" >>"$work/check.cfg" ;;
    *) echo "INVARIANT $2" >>"$work/check.cfg" ;;
  esac
  # TLC reads a config only from beside the spec, so the spec is copied in.
  cp "$here/ControlFile.tla" "$work/"
  (cd "$work" && java -XX:+UseParallelGC -cp "$jar" tlc2.TLC -workers 1 -metadir states \
    -config check.cfg ControlFile.tla >tlc.out 2>&1) || true
  if grep -q 'No error has been found' "$work/tlc.out"; then echo holds
  elif grep -qE 'is violated|Temporal properties were violated' "$work/tlc.out"; then echo breaks
  else echo "error"; fi
}

status=0
for config in ControlFile Overflow Reorder Sound NoFilter AckedOnly; do
  broken=()
  for rule in EverySentLineApplied NoLineSkipped NoLineTwice; do
    case "$(verdict "$config" "$rule")" in
      breaks) broken+=("$rule") ;;
      error) broken+=("error:$rule") ;;
    esac
  done
  got="${broken[*]:-none}"
  if [ "$got" = "$(expected "$config")" ]; then
    printf 'as expected  %-12s breaks: %s\n' "$config" "$got"
  else
    printf 'CHANGED      %-12s breaks: %s; expected %s (TLC output: target/tla/run/%s/)\n' \
      "$config" "$got" "$(expected "$config")" "$config"
    status=1
  fi
done
exit "$status"
