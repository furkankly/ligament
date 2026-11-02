# Compaction carry with large graphs: features/compaction.md, `carry-large-*`
# and `carry-rebuild-*`. Three graphs of 120 steps, which with their @1s come
# within 600 bytes of the carry's 20 KB, and a small one of four versions;
# compacted twice, then a version the carry no longer draws rebuilt, and
# compacted again.
. "$(dirname "$0")/lib.sh"

# A graph's title from its name: big-a is Big A, small is Small.
titled() { case "$1" in small) echo Small ;; big-*) echo "Big $(tr a-z A-Z <<<"${1#big-}")" ;; *) echo "Big $(tr a-z A-Z <<<"$1")" ;; esac; }

"$V" ask 'Reply with three mermaid fences and no other text. First: frontmatter title Big A, flowchart LR, a1[step 1 of Big A] --> a2[step 2 of Big A]. Second: frontmatter title Big B, the same with b1, b2 and Big B. Third: frontmatter title Big C, the same with c1, c2 and Big C. Use no tools.' first >/dev/null
for g in a b c; do
  need "big-$g@1 stored" "$V" expect-label "^assistant: \`\`\`mermaid version=big-$g@1\$"
done
for g in a b c; do
  "$V" paste "$(big "parent=big-$g" "$(titled "$g")" "$g" 120)" "big-$g" >/dev/null
  need "big-$g@2 stored" "$V" expect-label "^user: \`\`\`mermaid version=big-$g@2 parent=big-$g@1\$"
done

# A small graph with four versions: the carry draws @4, its parent and @1,
# so @2 is in the history and drawn nowhere, which is what a rebuild is for.
"$V" ask 'Reply with only one mermaid fence and no other text. Frontmatter title Small, flowchart LR, s1[step 1 of Small] --> s2[step 2 of Small]. Use no tools.' small >/dev/null
need 'small@1 stored' "$V" expect-label '^assistant: ```mermaid version=small@1$'
for n in 2 3 4; do
  "$V" paste "$(big "parent=small" Small s $((n + 1)))" "small-$n" >/dev/null
  need "small@$n stored" "$V" expect-label "^user: \`\`\`mermaid version=small@$n parent=small@$((n - 1))\$"
done

# Every graph's newest version drawn in the newest carry, as a fence that can
# be opened.
everyNewestDrawn() {
  for g in a b c; do "$V" expect-carry --last "^\`\`\`mermaid version=big-$g@2 parent=big-$g@1" || return 1; done
}
# The status line names what the carry drew, cut short past its width: at
# least one drawing for each of the four graphs.
everyGraphReported() { "$V" expect-status 'drew ([0-9]+x[0-9]+ ){4,}as cells'; }

"$V" ask '/compact' compact >/dev/null
check carry-large-drawn everyNewestDrawn
"$V" ask '/compact' compact-again >/dev/null
check carry-large-second-drawn everyNewestDrawn
check carry-large-second-status everyGraphReported

# A version in the newest carry's history that it draws nowhere, rebuilt
# with parent= that version.
gone=$(comm -23 \
  <("$V" carry --last | grep -oE '^  [a-z0-9-]+@[0-9]+' | tr -d ' ' | sort -u) \
  <("$V" carry --last | grep -oE '^```mermaid version=[a-z0-9-]+@[0-9]+' | sed 's/.*version=//' | sort -u) | head -1)
if [ -z "$gone" ]; then
  skip carry-rebuild "the newest carry draws every version in its history"
else
  name=${gone%@*}
  "$V" ask "$gone is gone. Rebuild it from what you know: reply with only one mermaid fence and no other text, opening line \`\`\`mermaid parent=$gone, frontmatter title $(titled "$name"), flowchart LR, r1[step 1 of $(titled "$name")] --> r2[step 2 of $(titled "$name")] --> r3[step 3 of $(titled "$name")]. Use no tools." rebuild >/dev/null
  check carry-rebuild-stored "$V" expect-label "^assistant: \`\`\`mermaid version=$name@[0-9]+ parent=$gone\$"
  "$V" ask '/compact' compact-third >/dev/null
  check carry-rebuild-row "$V" expect-carry --last "$name@[0-9]+ parent=$gone, by the assistant"
fi

finish
