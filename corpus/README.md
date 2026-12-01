# Corpus

Graphs every change to layout, routing or drawing is measured against
(`route::corpus` in `src/route.rs`): the tests hold each to no hard defects,
and `cargo test corpus_report -- --ignored --nocapture` prints the soft
measures for comparing one change with another.

| Files | Where from |
|---|---|
| `route-*.mmd` | The graphs edge routing was tuned on: a skip edge, a state machine, an architecture, a fan, a merge, two of them flipped (`-bt`, `-rl`), and a seeded random 40-node graph (`route-big`). Written by hand to show one problem each. |
| `plan-*.mmd` | Written by a model in plan mode, unprompted for the shape, during the 2026-10-17 measurement of plan graphs: one plan per task, as the model wrote it. |
| `model-*.mmd` | Written by a model (Claude, headless, the plugin loaded, tools limited to `Skill` so each run saw only its own question) answering 35 ordinary coding questions on 2026-10-21, none asking for a diagram: 29 drew one, six chose a list. The closest thing here to real use, and the set to judge looks by. |
| `group-*.mmd` | Subgraphs, written by hand when groups were built: two groups in a pipeline, nesting, an architecture of four groups, nesting left to right. |
| `messages.json` | Not graphs but whole messages, for `lineage::corpus` in `src/lineage.rs`: the replies and canvas sends holding a graph fence from the 2026-10-24 to 2026-10-27 session that built lineage, in order, each with whether the model wrote it. They are older than labels, so they are written in what came before them (`branch=`, `hash=`, `from=`), and hold what nobody would write on purpose: fences quoted inside fences, stray words like `probe=`, and one line of work, `restart-check`, built by two replies and three sends, two of those changed by hand. Replayed, each message has to cut into pieces that join back, and freezing or carrying it a second time has to change nothing more. |

Add a graph when a drawing looks wrong: the corpus is the record of what has
gone wrong before.
