#!/usr/bin/env bash
# The check: runs everystate, a TLA+ model checker with TLC's command line, on
# every config of the control-socket model and compares each verdict with the
# one this skill expects. Exit status 0 means every config came out as
# expected, broken rules included.
set -euo pipefail

here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../../../.." && pwd)
# everystate 0.4.3: the version whose verdicts, state counts and traces were
# compared with TLC 1.7.4's on every config here. EVERYSTATE names another.
version=0.4.3
checker=${EVERYSTATE:-$root/target/tla/everystate/bin/everystate}

if [ -z "${EVERYSTATE:-}" ] && ! "$checker" -h 2>/dev/null | grep -q "^everystate $version "; then
  cargo install everystate --version "$version" --locked --root "$root/target/tla/everystate" >&2
fi

# The rules each config breaks, checked one rule at a time so one broken rule
# cannot hide another. Change a line here only with the model, and say why in
# the skill.
expected() {
  case "$1" in
    ControlSocket) echo "none" ;;
    Together) echo "none" ;;
    NoResend) echo "EverySentLineApplied NoLineSkipped" ;;
    NoFilter) echo "NoLineTwice" ;;
    GivesUp) echo "EverySentLineApplied" ;;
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
  cp "$here/ControlSocket.tla" "$work/"
  local status=0
  (cd "$work" && "$checker" -workers 1 -config check.cfg ControlSocket.tla >tlc.out 2>&1) || status=$?
  # The checker's exit status, which is TLC's: 12 a rule that must always
  # hold, 13 one that must hold in the end.
  case "$status" in
    0) echo holds ;;
    12 | 13) echo breaks ;;
    *) echo "error" ;;
  esac
}

status=0
for config in ControlSocket Together NoResend NoFilter GivesUp; do
  broken=()
  for rule in EverySentLineApplied NoLineSkipped NoLineTwice; do
    case "$(verdict "$config" "$rule")" in
      breaks) broken+=("$rule") ;;
      error) broken+=("error:$rule") ;;
    esac
  done
  got="${broken[*]:-none}"
  if [ "$got" = "$(expected "$config")" ]; then
    printf 'as expected  %-13s breaks: %s\n' "$config" "$got"
  else
    printf 'CHANGED      %-13s breaks: %s; expected %s (checker output: target/tla/run/%s/)\n' \
      "$config" "$got" "$(expected "$config")" "$config"
    status=1
  fi
done
exit "$status"
