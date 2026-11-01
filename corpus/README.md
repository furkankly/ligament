# Corpus

Graphs every change to layout, routing or drawing is measured against
(`route::corpus` in `src/route.rs`): the tests hold each to no hard defects,
and `cargo test corpus_report -- --ignored --nocapture` prints the soft
measures for comparing one change with another.

| Files | Where from |
|---|---|
| `route-*.mmd` | The graphs edge routing was tuned on (TODO item 25): a skip edge, a state machine, an architecture, a fan, a merge, two of them flipped (`-bt`, `-rl`), and a seeded random 40-node graph (`route-big`). Written by hand to show one problem each. |
| `plan-*.mmd` | Written by a model in plan mode, unprompted for the shape, during the 2026-10-17 measurement of plan graphs (TODO, Plans): one plan per task, as the model wrote it. |
| `model-*.mmd` | Written by a model (Claude, headless, the plugin loaded, tools limited to `Skill` so each run saw only its own question) answering 35 ordinary coding questions on 2026-10-21, none asking for a diagram: 29 drew one, six chose a list. The closest thing here to real use, and the set to judge looks by. |
| `group-*.mmd` | Subgraphs, written by hand when groups were built (item 27): two groups in a pipeline, nesting, an architecture of four groups, nesting left to right. |
| `messages.json` | Not graphs but whole messages, for `lineage::corpus` in `src/lineage.rs`: the replies and canvas commits holding a graph fence from the 2026-10-24 to 2026-10-27 session that built lineage, in order, each with whether the model wrote it. Quoted fences, words like `probe=`, refs frozen live, and one line, `restart-check`, built by two replies and three commits, two of them changed by hand. Replayed, what was stored has to read back unchanged. |

Add a graph when a drawing looks wrong: the corpus is the record of what has
gone wrong before.
