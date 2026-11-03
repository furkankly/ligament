# ligament

Graphs as an interaction surface between humans and coding agents. A Rust engine
that lays out and draws graphs, and a Claude Code mod that puts them in front of
a person — in the transcript today, on an editable canvas next.

Built on [rataflow](https://github.com/furkankly/rataflow), which supplies the
graph model, layout, hit testing, drag and selection.

## The premise, because it decides what goes where

A coding agent already decides when a diagram carries something prose would
flatten. It does that unprompted, with nothing in its instructions asking for
it. What it cannot do is lay one out: positions, routing, junctions and crossing
minimisation are a search problem, and a model types them by hand and fails past
a handful of nodes.

So the split is: **the model decides when and says what; this engine decides
where everything goes.** Every design question resolves against that line. The
model is never asked for coordinates. The engine never decides whether a graph
was warranted.

See `docs/ARCHITECTURE.md` for the standing design — why mermaid, why JSON
underneath, why the layout is derived, how history works, how a second renderer
would attach — `docs/INTERNALS.md` for how each part works,
`docs/DECISIONS.md` for every decision with its reasons and measurements, and
`docs/TODO.md` for what is open.

## Layers

```
src/graph.rs      the canonical format, and the choices a drawing is made with
src/mermaid.rs    an importer, because models emit mermaid unprompted
src/fence.rs      which runs of a message are graph fences, for every caller
src/lineage.rs    each version's label and parent, and what a compaction carries
src/paint.rs      the colours `classDef`, `style` and `linkStyle` ask for
src/route.rs      edges routed around the nodes, from where the nodes are
src/render/       geometry to pixels: text rows, or a packed cell grid
src/canvas.rs     a live Flow behind a pane: control file in, frames out
src/wire.rs       the stateless protocol, for a host that cannot hold a process
src/main.rs       the CLI: eight subcommands, and no logic of its own
mod/              the Claude Code plugin
mod/skills/draw/  when a graph is worth drawing, which is a judgement, not code
```

A version's label, `login-flow@4`, is counted from the conversation and
written into the stored message, not kept anywhere. There is nowhere right to
keep a counter — `$.state` does not survive `/clear` or a resume and `$.store`
is shared by every session on the machine — so the conversation is both the
counter and the index. Nothing in this mod uses `$.state` or `$.store`.

No second record of versions, then, but a memo of what the conversation says
is fine: pieces, frames, descriptions, the listing drawings are labelled by.
A memo can always be thrown away and read again, is cleared when the
conversation changes if it depends on it, and is never what the freeze,
`mend`, the `graph` tool or the carry read: those read the conversation fresh.

The conversation is what the model reads, `$.session.messages({ as: 'api' })`,
and the mod reads no other view: what a person can open, list, fetch or name
is what the model can see. The rows keep a graph a `/compact` took until the
session restarts, so reading them makes reach depend on something nobody sees.

The skill is the fourth way a graph gets drawn, beside a model writing mermaid
unprompted, `/graph`, and the `graph` tool. It is the only one that addresses
*reliability* — the others are mechanism, and a mechanism nobody reaches for
draws nothing.

`graph` is the format and `mermaid` sits in front of it. Native JSON is
canonical because the interaction model needs node ids, status and the detail
behind a label, and mermaid has syntax for none of them.

### Two open channels

A node says what it **is** and what state it is **in**, and both are open
strings with a table deciding what draws:

| channel | field | draws as | table | mermaid |
|---|---|---|---|---|
| kind | `shape` | its border | `BORDERS` | delimiters, `@{ shape: }` |
| state | `class` | a glyph before the title | `GLYPHS` | `:::name` |

Neither is a closed set, because a state machine, an architecture diagram and a
plan bring different words and the format should have no opinion about which.
Anything the table does not know is carried and drawn plain. Add a row to a
table; do not add a variant to an enum.

An edge's `stroke` (`dotted`, `thick`) is the exception, and closed: mermaid
spells it in the link and cannot carry one it does not know. `STROKES` draws
it, `SPELLINGS` reads and writes it, and `Graph::check` refuses the rest.

## Filters, and one process that stays

```bash
ligament render [--text|--cells|--svg] [--hash] [--columns N] [f]  # a drawing: what a transcript shows
ligament hash [file]                           # a graph's content hash and one line about it
ligament normalize [file]                     # a graph's one canonical spelling
ligament canvas --control PATH [--svg|--runs] [f]  # a live canvas: what /graph runs
ligament open [--columns N --rows M] [f]      # stateless canvas: first frame
ligament apply [file]                         # stateless canvas: gesture replayed
ligament fences [file]                        # messages cut into prose and graph fences
ligament lineage --freeze [file]              # a reply with each version's label and parent written in
ligament lineage --mend [file]                # a canvas send, numbered as the prompt is sent
ligament lineage --list [file]                # every version a conversation holds
ligament lineage --carry [file]               # what a compaction keeps: each graph and its history
```

Everything but `canvas` is a filter: nothing held between calls, about 3ms per
round trip in release, so the mod spawns one per render without a second
thought.

**The canvas is a process.** A drag in flight, an edge being pulled, a box
selection and undo live in rataflow's interaction state, which does not
serialize. So `/graph` runs `ligament canvas`, which keeps one `Flow` for the
pane's life: the host rewrites a control file in a private `mktemp -d`
directory with every `<seq> <verb> [args]` line the child has not reported
applied, one write at a time, the child polls it every 16ms while input
arrives, and frames, the emitted graph and `applied <seq>` come back as lines
on stdout. `open`/`apply` replay a gesture
against a snapshot instead, for a host that cannot hold a process; the mod
does not use them.

**Titles are data, not read back off the drawing.** A drawn label is the title
after the status glyph and `wrap`, which cuts long words across lines. The
canvas keeps every title beside the flow and harvests from that; reading the
label back renames nodes nobody touched.

**Presentation does not survive a snapshot, so every entry point re-applies it.**
Style fields are `#[serde(skip)]` in rataflow by design: presentation is the
app's, not the graph's. `graph::dress` is the one place that puts it back, and
both `Graph::to_flow` and `wire::apply` call it. Skipping it there is invisible
until a handle swallows a click.

## The host is transport and presentation

The mod chooses an element and passes bytes. It does not lay out, measure,
colour or decide. Anything that could live in either language belongs in Rust,
where it is testable and where rataflow already is; logic drifting into
TypeScript is the main way this architecture goes wrong.

What the mod legitimately owns: the hooks, the `Client` surface module that
turns pointer and key events into control lines, the canvas child's lifecycle
and its private directory, the caches, the width fallback, and the choice of
`Raster` (terminal) or `Code` (everywhere else).

## Conventions

1. **Measure before tuning.** Every constant that looks arbitrary has a comment
   saying what was compared to arrive at it. `HANDLE_HIT_RADIUS`, the rank gap
   and the odd-width rule are all results, not preferences.
2. **Titles are labels, not sentences.** A plan step as a model writes it runs to
   a full line, and a graph of those is 441 columns wide at four nodes. Long
   form goes in `detail`.
3. **A bad edge costs itself, not the drawing.** An edge or prerequisite naming
   no node is dropped; a self-loop, which rataflow refuses, is kept in the graph
   and left out of the drawing. A mermaid statement the reader cannot read is
   left out whole and named (`Parsed::left`, the `left` line of `--hash`); only
   a source with nothing to draw is refused.
4. **What goes out comes back.** `to_mermaid` then `mermaid::parse` is the
   identity for any graph `Graph::check` accepts, whatever a person typed into
   a title — a proptest holds it to that. A title holding syntax is written
   quoted, and the reader skips quoted text.
5. **Never cache a failure.** A renderer that refused once will be asked again;
   remembering the refusal makes one bad call permanent for a session.
6. **Comments say why, in the present tense.** How something came to be goes
   in `docs/DECISIONS.md`; a comment narrating history goes stale.
7. Tests go inline in `#[cfg(test)]` modules. Test the things that broke:
   coordinate round trips, hit testing, the wire protocol, the cell encoding.

## Running

```bash
cargo fmt
cargo clippy --all-targets   # must pass with no warnings
cargo test
claude plugin validate mod   # reads the hooks module as the engine will
claude plugin test mod       # the hooks against the engine, `$` mocked beneath
```

## Deploying a change

The mod runs `ligament` from `PATH`, not `target/`. An engine change is not
live until it is installed, and verifying against `./target/release/ligament`
while the mod runs a months-old copy has cost two debugging sessions already.

```bash
cargo install --path .        # the engine the mod actually runs
claude plugin validate mod    # parses the module, lists its hooks
```

The hooks module needs no copying: the mod loads from `~/.claude/skills/ligament`,
a symlink to this checkout's `mod/`, and a session picks up an edit when it
reloads the module. Check what the mod runs, not what the repo builds:
`.claude/skills/verify-ligament/scripts/verify doctor` fails when the installed
engine is older than its sources or the symlink points elsewhere.

## Commits

[Conventional Commits](https://www.conventionalcommits.org/), lowercase
imperative subject. Scope is a module: `graph`, `mermaid`, `render`, `canvas`,
`wire`, `cli`, `mod`, `docs`.
