#!/usr/bin/env bash
# Records the one real Claude Code session every login-flow demo comes from: the page's played demo and its
# figures, the recording on the canvas's page, and the README's. Someone asks how login works in a small app
# (art/session/app), the model answers with a graph, a step is added on the canvas and sent back, the model
# revises it, and a variant is asked for from the first version.
#
# The session runs in a Rex tab, driven by the verify-ligament harness, which is how a person's keys and pointer
# reach it. Nothing is filmed off a screen: Rex is asked for the terminal's own screen, styles and all, several
# times a second, and `render.mjs` sets those screens in the page's type and joins them. So the picture is as
# sharp as text, and what it shows is what the terminal held.
#
#   art/session/record.sh [model]     → art/session/take/  (screens, when the pointer was where, the transcript)
#   node art/session/extract.mjs      → art/session/session.json, what was said and each version drawn
#   node art/record.mjs               → src/demo.json, the page's demo, from that session
#   node art/session/render.mjs       → public/ligament-demo.mp4 and .gif
set -euo pipefail
cd "$(dirname "$0")/../../.."
V=.claude/skills/verify-ligament/scripts/verify
TAKE=site/art/session/take
# Room for the canvas pane to hold the whole graph a model draws of an app this small, about ten nodes downward
# and seventy columns across, with a step added under it: a canvas that has to be moved about is hard to follow.
COLUMNS=172 ROWS=60
unset REX_SESSION REX_BLOCK

rm -rf "$TAKE"; mkdir -p "$TAKE/screens"
# The app the session is asked about, in a folder with a name worth showing.
# The folder is made anew: a session may have edited the last one's files.
rm -rf "$HOME/login-app"; mkdir -p "$HOME/login-app"; cp -R site/art/session/app/. "$HOME/login-app/"
VERIFY_PLAIN=1 VERIFY_DIR="$HOME/login-app" $V launch --model "${1:-sonnet}" >/dev/null
. target/verify/latest/run.env
rex block call -s "$SESSION" -b "$BLOCK" resize "{\"columns\":$COLUMNS,\"rows\":$ROWS}" >/dev/null
echo "$COLUMNS $ROWS" > "$TAKE/size"
sleep 1
# A tab someone is looking at is the size of their window, whatever it was asked to be. The rule across the
# prompt is as wide as the terminal, so it says which this is.
wide() { $V screen 2>/dev/null | python3 -I -c 'import sys,re; print(max((len(m) for m in re.findall("─+", sys.stdin.read())), default=0))'; }
[ "$(wide)" = "$COLUMNS" ] || { echo "the terminal is $(wide) columns wide, not $COLUMNS: the tab is being shown, take it again unwatched" >&2; $V cleanup >/dev/null; exit 2; }

now() { perl -MTime::HiRes=time -e 'printf "%d\n", time*1000'; }
START=$(now)
# The camera: the screen as Rex has it, kept whenever it is asked for, named by when.
( while :; do
    rex block capture -s "$SESSION" -b "$BLOCK" --format=html > "$TAKE/screens/$(( $(now) - START )).html" 2>/dev/null || true
  done ) &
CAMERA=$!
trap 'kill $CAMERA 2>/dev/null || true' EXIT

mark() { echo "$(( $(now) - START )) $*" >> "$TAKE/marks"; }
# Typed a few letters at a time, as a hand does.
typed() {
  local text=$1
  while [ -n "$text" ]; do
    rex send -s "$SESSION" -b "$BLOCK" "${text:0:3}"; text=${text:3}
    perl -e 'select(undef,undef,undef,0.05)'
  done
}
at() { $V find "$1" | head -1; }
# An answer is longer than the window, and its graph is above what the window ends on. So the transcript is
# scrolled up until the newest graph's label is in the window, held there to be looked at, and let back down.
reveal() {
  local label notches=0
  label=$($V labels | sed -n 's/^assistant: .*version=\([^ ]*\).*/\1/p' | tail -1)
  [ -n "$label" ] || return 0
  # The scrolling is marked, so the film can run it at the speed of a hand and not of this script.
  mark scroll
  while [ -z "$($V find "$label ·")" ] && [ "$notches" -lt 40 ]; do $V scroll up 30 20 2 >/dev/null; notches=$((notches + 2)); done
  # A little further, so the label is not the window's first row.
  $V scroll up 30 20 1 >/dev/null; notches=$((notches + 1))
  mark scrolled
  sleep 3
  mark scroll
  $V scroll down 30 20 $((notches + 4)) >/dev/null
  mark scrolled
  sleep 0.8
}

sleep 1.2
typed "how does a request get through this app?"
sleep 0.6
$V key enter >/dev/null
$V wait drawn >/dev/null
# Whether the answer is a graph is the model's call. A take in which it was not one is given up here.
[ -n "$($V labels)" ] || { echo "the model answered without a graph: take it again" >&2; kill $CAMERA 2>/dev/null; cp "$(ls -t "$PROJECT"/*.jsonl | head -1)" "$TAKE/transcript.jsonl"; $V cleanup >/dev/null; exit 1; }
sleep 2.5
[ "$(wide)" = "$COLUMNS" ] || { echo "the terminal changed size during the take: take it again" >&2; kill $CAMERA 2>/dev/null; $V cleanup >/dev/null; exit 2; }
reveal

typed "/graph"
sleep 0.5
$V key enter >/dev/null
sleep 3

# The canvas is the pane on the right, and the transcript beside it holds the same words, so a word is looked for
# past the pane's edge. A graph drawn too wide for the pane leaves the word outside it, and then the take is
# given up: fitting the graph to the pane would shrink its boxes past their labels.
PANE=$((COLUMNS * 66 / 118))
in_pane() { $V find "$1" | awk -v edge=$PANE '$2 > edge' | head -1; }
# The step is added from the node that starts a session, whatever the model called it.
for word in startSession 'start session' session; do read -r row col <<<"$(in_pane "$word")"; [ -z "${col:-}" ] || break; done
[ -n "${col:-}" ] || { echo "no \`session\` on the canvas: take it again" >&2; kill $CAMERA 2>/dev/null; $V screen > "$TAKE/gave-up.txt" 2>/dev/null; cp "$(ls -t "$PROJECT"/*.jsonl | head -1)" "$TAKE/transcript.jsonl"; $V cleanup >/dev/null; exit 1; }
col=$((col + 3))
# Select `session`, add a node from it and name it.
mark pointer "$col" "$row"
sleep 0.8
$V click "$col" "$row" >/dev/null
mark press "$col" "$row"
sleep 0.9
$V type a >/dev/null
sleep 0.4
for letter in r e m e m b e r ' ' m e; do rex send -s "$SESSION" -b "$BLOCK" "$letter"; perl -e 'select(undef,undef,undef,0.09)'; done
sleep 0.7
$V key enter >/dev/null
sleep 1.0
sleep 0.6
mark away
$V type s >/dev/null
sleep 2.2
# The prompt now holds the graph and the line saying what changed, and a person adds what they want of it.
typed "what else has to change for this?"
sleep 0.6
$V key enter >/dev/null
$V wait revised >/dev/null
sleep 2
reveal
mark variant
typed "what if the form sent a magic link instead? start from the first one"
sleep 0.6
$V key enter >/dev/null
$V wait variant >/dev/null
sleep 2
reveal
sleep 1
mark end

kill $CAMERA 2>/dev/null || true
cp "$(ls -t "$PROJECT"/*.jsonl | head -1)" "$TAKE/transcript.jsonl"
[ "$(wide)" = "$COLUMNS" ] || { echo "the terminal changed size during the take: take it again" >&2; $V cleanup >/dev/null; exit 2; }
$V labels > "$TAKE/labels" || true
# What was said, as Claude Code stored it: the newest transcript of the folder the session ran in.
cp "$(ls -t "$PROJECT"/*.jsonl | head -1)" "$TAKE/transcript.jsonl"
$V cleanup >/dev/null
echo "$(ls "$TAKE/screens" | wc -l | tr -d ' ') screens → $TAKE"
