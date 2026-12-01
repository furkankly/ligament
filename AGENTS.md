# ligament

Graphs as an interaction surface between humans and coding agents: a Rust
engine that lays out and draws graphs, on
[rataflow](https://github.com/furkankly/rataflow), and a Claude Code mod that
puts them in the transcript and on an editable canvas.

**The model decides when and says what; this engine decides where everything
goes.** A model already draws a diagram unprompted when prose would flatten
something, and fails at laying one out past a handful of nodes. So the model is
never asked for coordinates, and the engine never decides whether a graph was
warranted. Every design question resolves against that line.

`docs/ARCHITECTURE.md` is the standing design and why, and `docs/INTERNALS.md`
how each part works.

## Layers

```
src/graph.rs      the canonical format, and the choices a drawing is made with
src/mermaid.rs    an importer, because models emit mermaid unprompted
src/fence.rs      which runs of a message are graph fences, for every caller
src/lineage.rs    each version's label and parent, and what a compaction carries
src/paint.rs      the colours `classDef`, `style` and `linkStyle` ask for
src/route.rs      edges routed around the nodes, from where the nodes are
src/render/       geometry to pixels: text rows, or a packed cell grid
src/canvas.rs     a live Flow behind a pane: lines in on a socket, frames out
src/input.rs      the person's pointer and keys, handed to the canvas's flow
src/keys.rs       what a key does on the canvas, and the keys bound to it
src/main.rs       the CLI (`ligament --help`), and no logic of its own
mod/              the Claude Code plugin; mod/skills/draw/ is when to draw
site/             the website; its demo is recorded from the engine, never drawn
```

## Rules that decide where code goes

- **The host is transport and presentation.** The mod picks an element and
  passes bytes; it does not lay out, measure, colour or decide. Anything that
  could live in either language belongs in Rust. Logic drifting into
  TypeScript is the main way this architecture goes wrong.
- **The conversation is the store.** A label, `login-flow@4`, is counted from
  the conversation and written into the stored message. Nothing uses `$.state`
  or `$.store`. A memo of what the conversation says is fine if it can be
  thrown away and is cleared when the conversation changes; the freeze, `mend`,
  the `graph` tool and the carry always read the conversation fresh.
- **The mod reads only what the model reads**, `$.session.messages({ as: 'api' })`:
  what a person can open, list or name is what the model can see.
- **Open strings, tables decide.** A node's `shape` and `class` are open; add a
  row to `BORDERS` or `GLYPHS`, never a variant to an enum. An edge's `stroke`
  is the closed exception.
- **The canvas is a process**, since rataflow's interaction state does not
  serialize. Every other subcommand is a filter, about 3ms a call.

## Conventions

1. **Measure before tuning.** A constant that looks arbitrary says in a comment
   what was compared to arrive at it.
2. **Titles are labels, not sentences.** Long form goes in `detail`.
3. **A bad edge costs itself, not the drawing.** What cannot be read is left out
   and named; only a source with nothing to draw is refused.
4. **What goes out comes back.** `to_mermaid` then `mermaid::parse` is the
   identity for any graph `Graph::check` accepts; a proptest holds it.
5. **Never cache a failure.**
6. **Comments say why, in the present tense.** History is the commit log's.
7. Tests go inline in `#[cfg(test)]`. Test the things that broke.

## Running and deploying

```bash
cargo fmt && cargo clippy --all-targets && cargo test   # clippy: no warnings
claude plugin validate mod   # reads the hooks module as the engine will
claude plugin test mod       # the hooks, with the engine and `$` both mocked
bun run check                # type-checks mod/, strict (`bun install` once)
cargo install --path .       # the engine the mod runs, from PATH, not target/
```

An engine change is not live until installed. The mod loads from
`~/.claude/skills/ligament`, a symlink to `mod/`, and picks up a hooks edit on
reload. `.claude/skills/verify-ligament/scripts/verify doctor` checks what the
mod actually runs.

## Commits

[Conventional Commits](https://www.conventionalcommits.org/), lowercase
imperative subject. Scope is a module: `graph`, `mermaid`, `render`, `canvas`,
`input`, `cli`, `mod`, `docs`.
