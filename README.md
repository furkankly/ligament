<p align="center">
  <img src="https://raw.githubusercontent.com/furkankly/ligament/main/site/public/favicon.svg" alt="" width="72">
</p>

<h1 align="center">ligament</h1>

<p align="center">
  <em>A graph your agent draws, that you can rewire and hand back. A Claude Code mod.</em>
</p>

<p align="center">
  <a href="https://crates.io/crates/ligament"><img src="https://img.shields.io/crates/v/ligament.svg?style=flat&labelColor=15120f&color=ff9a5c&logo=Rust&logoColor=e9e1d0" alt="crates.io"></a>
  <a href="https://docs.rs/ligament"><img src="https://img.shields.io/docsrs/ligament?style=flat&labelColor=15120f&color=ff9a5c&logo=docs.rs&logoColor=e9e1d0" alt="docs.rs"></a>
  <a href="https://crates.io/crates/ligament"><img src="https://img.shields.io/crates/d/ligament.svg?style=flat&labelColor=15120f&color=ff9a5c" alt="downloads"></a>
  <a href="https://github.com/furkankly/ligament/actions/workflows/ci.yml"><img src="https://img.shields.io/github/actions/workflow/status/furkankly/ligament/ci.yml?branch=main&style=flat&labelColor=15120f&color=ff9a5c&logo=GitHub%20Actions&logoColor=e9e1d0" alt="build status"></a>
  <a href="https://crates.io/crates/ligament"><img src="https://img.shields.io/crates/msrv/ligament?style=flat&labelColor=15120f&color=ff9a5c&label=MSRV" alt="minimum supported Rust version"></a>
</p>

<p align="center">
  <a href="https://ligament.furkankly.dev"><b>ligament.furkankly.dev</b></a>
</p>

![A Claude Code session: the model draws a login flow, a step is added and moved on the canvas, and the edit comes back as the next version](https://raw.githubusercontent.com/furkankly/ligament/main/site/public/ligament-demo.gif)

A coding agent already reaches for a diagram when prose would flatten
something, and it writes one as mermaid. ligament draws that diagram in the
transcript where it stood. `/graph` opens it as a canvas beside the
conversation, where you drag, connect, rename and add, and what you changed
goes back to the model in your next prompt, as the graph's next version.

The model decides when to draw and says what is in the graph. ligament decides
where every box and line goes, so the model is never asked for coordinates.

Built on [ratatui](https://ratatui.rs) and [rataflow](https://github.com/furkankly/rataflow).

## Installation

You need Claude Code and a Rust toolchain.

```bash
cargo install ligament
claude plugin marketplace add furkankly/claude-plugins
claude plugin install ligament@furkankly
```

The first line installs the engine, which lays out and draws graphs. The
other two install the Claude Code mod that runs it, from
[my marketplace](https://github.com/furkankly/claude-plugins). The mod runs
`ligament` from `PATH`, or from the path in its `binary` option.

The engine without a Rust toolchain, in place of the first line:

- **Homebrew**, on macOS and Linux: `brew install furkankly/tap/ligament`.
- **A prebuilt binary**: every
  [release](https://github.com/furkankly/ligament/releases) carries archives
  for macOS (Apple Silicon and Intel), Linux (`musl`, arm64 and x86_64) and
  Windows (x86_64). Unpack one and put `ligament` on your `PATH`.

Or from source: clone this repository and run `cargo install --path .`.

## Usage

There is nothing to call. Start Claude Code and ask something with a shape:
how a request gets through your app, what depends on what, or for a diagram
outright. A fenced `mermaid` block in any message, the model's or yours, is
drawn in place and labelled with its version. The bundled `draw` skill tells
the model when a graph is worth drawing, and when a list or a sentence is
better.

| Command | What it does |
| :- | :- |
| `/graph` | Open the conversation's newest graph as a canvas. |
| `/graph login-flow` | Open that graph's newest version. |
| `/graph login-flow@2` | Open that exact version. |
| `/graph list` | List every version the conversation holds, with its parent. |
| `/graph path/to/file.mmd` | Open a graph from a file: mermaid, or ligament's own JSON. |
| `/graph close` | Close the canvas. So does `q` on it. |

### The canvas

The canvas takes the mouse and the keys. Nothing you do there reaches the
model until you send it.

| Key | Action |
| :- | :- |
| drag | move a node, into a group or out of one; pull from a handle to connect two |
| `a` / `e` / `r` | add a node from the selected one / connect from it / reverse an edge |
| `enter` | rename a node, or label an edge |
| `d` | read or write the detail behind a node |
| `g` / `m` / `del` | group what is selected / select several / remove |
| `u` / `U` | undo / redo |
| `+` / `-` / `f` | zoom in / out / fit; in a terminal the wheel zooms at the pointer |
| `s` | send the graph back |
| `?` | every key, listed on the canvas itself |

`s` fills your prompt with the graph and one line saying what you did to it:

```text
login-flow@2 — added `remember me`; connected `sessions Map` to `remember me` (parent login-flow@1)
```

You still press enter, so you can add a sentence of your own first. The line
says what you added, renamed, connected, relabelled, regrouped or removed, and
what was selected, so picking one of three options the model drew as nodes is
an answer in itself. It leaves out where you dragged things: a drag changes
the picture, not the graph.

### Versions

A graph has a history. It is named from its first title, so `title: Login
flow` makes `login-flow`, and each time it is drawn is a version of it:
`login-flow@4`, where `@1` is where it started. A version's parent is the
version it was edited from, so continuing a graph, going back to an earlier
one and starting a variant are the same act. Nobody types a number. The mod
counts versions from the conversation and writes each label in as its message
is stored, and an edit you send from the canvas is a version like any other,
which the model's next one builds on.

What you can open is what the model can see. `/graph`, `/graph list` and the
`graph` tool the model looks a version up with all read the conversation the
next request is built from.

A compaction would take every version with it, so when one runs the mod adds
a message after the summary that carries them over: the history of each
graph, a row per version, and a drawing of each version nothing was built on
yet. Those can still be opened and continued, and numbering goes on where it
was. The message is an ordinary part of the conversation. Nothing is written
outside the session.

[Versions](https://ligament.furkankly.dev/docs/versions/) on the website has
the whole of it.

### A model check's chart

[pstack's `/statechart` skill](https://github.com/cursor/plugins/tree/main/pstack/skills/statechart)
checks a TLA+ model and writes what it found as a state diagram. ligament
draws that diagram in the conversation and supplies the colours the skill
leaves to its own renderer: a state that breaks a rule has a red border, and
the states on the shortest path to it a blue one. The chart is a graph like
any other, so it gets a version label and opens on the canvas with `/graph`.

### Options

Set them with `/plugin configure ligament` in Claude Code. All four are
optional.

| Option | Default | What it is for |
| :- | :- | :- |
| `binary` | `ligament` | The engine the mod runs: a name on `PATH`, or a path to it. |
| `theme` | `auto` | The palette drawings use. `auto` follows Claude Code's own theme; `light` or `dark` forces one. |
| `maxLabel` | `18` | How many cells wide a label may be before it wraps, from 6 to 80. |
| `carry` | on | Whether a compaction adds the message that carries each graph's versions over it. |

### Where it runs

| | |
| :- | :- |
| Claude Code in a terminal | What it is made for. Drawings are in colour, and the canvas takes the mouse, the wheel and the keys. |
| The Claude desktop app | Graphs are drawn and the canvas works. The canvas is drawn as text there, and `+` and `-` zoom it in place of the wheel. |

## The engine on its own

The mod does the calling, but the engine is an ordinary command. Each of
these takes a mermaid flowchart or state diagram, or ligament's own JSON
graph, from a file or from stdin:

```bash
ligament render [--text|--cells|--svg] [file]   # draw a graph
ligament normalize [file]                       # its one canonical mermaid spelling
ligament hash [file]                            # its content hash and one line about it
ligament canvas [file]                          # a live canvas: input on a socket, frames out
```

`ligament --help` lists the rest, the calls the mod makes to find the graphs
in a message and to number their versions, and
[the CLI page](https://ligament.furkankly.dev/docs/cli/) describes each.
Mermaid that cannot be read costs only its own line: the rest is drawn, and
what was left out is named beside the drawing.
[What is read](https://ligament.furkankly.dev/docs/syntax/) lists the syntax.

## Under the hood

- **The model never sees coordinates.** Layout is derived from the graph each
  time it is drawn and is never stored, so what goes back to the model is the
  graph and not a picture of it.
- **Mermaid in, one canonical graph inside.** Models write mermaid unprompted,
  so that is the format they are met in. Inside, a graph is ligament's own
  JSON, and every graph has one mermaid spelling: writing one out and reading
  it back is the identity, and a property test holds it.
- **The conversation is the store.** Version labels are counted from the
  messages the model reads and written into them. Nothing is kept beside
  the session, so nothing can fall out of step with it.
- **The canvas is a process, everything else a filter.** A drag in progress
  and an undo history cannot be saved between calls, so `/graph` starts a
  process that holds the live graph while the pane is open. Every other
  command is text in and a drawing out, about 3 ms a call.
- **The canvas's socket is model-checked.** The mod posts numbered lines and
  resends what was not acknowledged, and the canvas applies each number once.
  That exchange is specified in TLA+ and checked over every order of sends,
  retries and lost answers.

See [`docs/ARCHITECTURE.md`](https://github.com/furkankly/ligament/blob/main/docs/ARCHITECTURE.md)
for the standing design and why, and
[`docs/INTERNALS.md`](https://github.com/furkankly/ligament/blob/main/docs/INTERNALS.md)
for how each part works.

## Contributing

Pull requests are welcome.

- This project follows [Conventional Commits](https://www.conventionalcommits.org/) for all commit messages, with a module as the scope (e.g. `fix(mod): end a sent fence on a line of its own`).
- Run `cargo fmt`, `cargo clippy --all-targets` and `cargo test` before opening a PR. For a change to the mod, `claude plugin validate mod`, `claude plugin test mod` and `bun run check` as well.
- Those run the mod's hooks against a mocked host, which does not prove what a person sees. [`.claude/skills/verify-ligament`](https://github.com/furkankly/ligament/tree/main/.claude/skills/verify-ligament) drives a real Claude Code session with the mod loaded, and [`.claude/skills/verify-control-socket`](https://github.com/furkankly/ligament/tree/main/.claude/skills/verify-control-socket) model-checks the canvas's socket. The first needs the Rex terminal.

## License

[MIT](https://github.com/furkankly/ligament/blob/main/LICENSE).

## Acknowledgements

- [ratatui](https://github.com/ratatui/ratatui) for the terminal UI framework
- [mermaid](https://mermaid.js.org) for the syntax models already write
- [pstack](https://github.com/cursor/plugins) for `/statechart`, whose charts ligament draws, and for the skills the verification here was made with
- [everystate](https://github.com/mattzcarey/everystate) for the TLA+ model checker behind the canvas socket's check
