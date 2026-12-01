# ligament for Claude Code

The Claude Code mod of [ligament](https://github.com/furkankly/ligament). A
fenced `mermaid` block in a message, the model's or yours, is drawn in the
transcript where it stood and labelled with its version. `/graph` opens it as
a canvas beside the conversation, where you drag, connect, rename and add, and
what you changed goes back to the model in your next prompt, as the graph's
next version.

## Installation

You need Claude Code and a Rust toolchain.

```bash
cargo install ligament
claude plugin marketplace add furkankly/claude-plugins
claude plugin install ligament@furkankly
```

The first line installs the ligament engine, which does the drawing; without
a Rust toolchain it is `brew install furkankly/tap/ligament`, or a prebuilt
binary from a [release](https://github.com/furkankly/ligament/releases). The
other two install this mod, from
[the marketplace that lists it](https://github.com/furkankly/claude-plugins).

It runs `ligament` from `PATH`, or from the path in its `binary` option. The
engine and the mod carry one version number, and when the two differ the mod
says which to update.

Made with Claude Code 2.1.325. A mod needs 2.1.287 or later.

## What it adds

| | |
| :- | :- |
| Drawings | A graph fence in any message is drawn in place, with its version over it: `login-flow@2`. |
| `/graph` | Opens a graph as a canvas: the newest, one by name, an exact version, or a file. `/graph list` lists every version, `/graph close` closes it. |
| The `graph` tool | What the model looks a version up with, when it revises a graph or goes back to an earlier one. |
| The `draw` skill | Tells the model when a graph is worth drawing, and when a list or a sentence is better. |

[The repository's README](https://github.com/furkankly/ligament#usage) has the
canvas's keys, how versions are counted and the four options.

## What it runs, reads and writes

- **It runs one program, the ligament engine.** Every drawing, every version
  label and every listing is a short call to it: text in on stdin, an answer
  out. `/graph` starts one more, `ligament canvas`, which lives while the pane
  is open and is ended when it closes.
- **It talks to that canvas over a local socket**, in a directory of its own
  under the system's temporary one. Nothing else listens there, and nothing is
  sent over the network: the mod makes no request to any server.
- **It reads the conversation**, as the model is sent it, to find the graphs
  in it and count their versions. It reads Claude Code's own `theme` setting
  to pick a palette, and a file only when you hand `/graph` a path.
- **It writes into the conversation and nowhere else.** A version label goes
  into a message as it is stored. After a compaction it adds one message that
  carries each graph's versions over, unless `carry` is off. Pressing `s` on
  the canvas fills your prompt with the edited graph, and you still press
  enter.
- **It keeps no store.** No file or database is written beside the session,
  and no conversation text leaves the machine.

## License

[MIT](LICENSE).
