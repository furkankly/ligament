# ligament

Graphs as an interaction surface between humans and coding agents.

A coding agent already decides when a diagram carries something prose would
flatten — it does that unprompted, with nothing in its instructions asking it
to. What it cannot do is lay one out. So ligament splits the work at that line:
the model decides *when* and says *what*, and ligament decides where every box
and line goes.

```
$ ligament render <<'EOF'
flowchart TB
  parse[parse] --> layout[layout]
  layout --> draw[draw]
  parse --> import[import]
EOF
```

```text
         ╭──────╮
         │parse │
         ╰──────╯
             │
     ╭───────┴───────╮
     ▼               ▼
 ╭──────╮        ╭──────╮
 │layout│        │import│
 ╰──────╯        ╰──────╯
     │
     │
     ▼
 ╭──────╮
 │ draw │
 ╰──────╯
```

## Status

Early. A Claude Code mod catches fenced graphs in a reply and draws them in
place, with colour on the terminal and monospace rows everywhere else.

`/graph` opens one as a canvas, where you drag, rewire, rename, add a node,
label a link and edit a node's detail, and sending it back puts the graph and
what you changed into your next prompt. A canvas edit says what was added,
renamed, connected, relabelled or removed, and what was selected. A drag moves
the drawing but is not something the edit reports.

## Why not a diagram renderer

Because that already exists and is better served elsewhere. Rendering mermaid as
terminal art is a solved problem with several implementations, and one of them
ships by default inside another agent. ligament renders because the loop needs
both ends to feel coherent, not because rendering is the idea.

The idea is that agents have text in and text out, and no primitive for
structured spatial input. A graph you can rewire and hand back is that
primitive, and it needs an editor rather than a renderer — which is why this is
built on [rataflow](https://github.com/furkankly/rataflow), where the graph
model, hit testing, drag and selection already live.

## Install

Not installable from crates.io yet. The engine builds against a rataflow fix
that has not been released, through a path dependency on `../rataflow`, so for
now it builds only from a checkout beside a rataflow carrying that fix:

```bash
cargo install --path .
```

Once the fix ships in a rataflow release, the dependency becomes a version and
this becomes `cargo install ligament`.

Then add the mod: point Claude Code at `mod/`, or install the plugin from this
repo. It needs `ligament` on `PATH`, or the path set in the plugin's `binary`
option.

### Options

Set them with `/plugin configure ligament` in Claude Code; all four are
optional.

| Option | Default | What it is for |
| :- | :- | :- |
| `binary` | `ligament` | The engine the mod runs: a name on `PATH`, or a path to it. |
| `theme` | `auto` | The palette drawings use. `auto` follows Claude Code's own theme; `light` or `dark` says which outright. |
| `maxLabel` | `18` | How many cells wide a label may be before it wraps onto another line, from 6 to 80. A character drawn two cells wide counts as two. |
| `carry` | on | Whether a compaction adds the message that carries each graph's versions over it (see [Across a compaction](#across-a-compaction)). |

## Use

```bash
ligament render [--text|--cells|--svg] [f]  # draw a graph
ligament hash [file]                       # its content hash and one line about it
ligament normalize [file]                 # its one canonical mermaid spelling
ligament canvas --listen PATH [--svg] [f]   # a live, editable canvas
ligament fences [file]                    # which parts of messages are graphs
ligament lineage --freeze [file]          # write each version's label and parent
ligament lineage --list [file]            # every version in a conversation
ligament lineage --carry [file]           # what a compaction keeps of each graph
```

Each takes the native JSON graph, or mermaid flowchart or state diagram
source. `canvas` is what the plugin runs.

Reads stdin when given no file.

In Claude Code, the plugin does the calling. A fenced `mermaid` block in any
message is drawn where it stood, labelled with its version; `/graph` opens the
last one as a canvas, and sending it back puts the graph and what you changed
into your next prompt. The bundled `draw` skill is what decides a drawing is
worth it in the first place — the mechanism exists either way, but a mechanism
nobody reaches for draws nothing.

### Versions

Graphs have a history. A **graph** is one diagram across its versions, named
from its first **title**, mermaid's own frontmatter: `title: Login flow`
makes `login-flow`. Each time it is drawn is a **version**, numbered in that
graph: `login-flow@4`, where `@1` is where it started. A version's **parent**
(`parent=`) is the version edited to get it.

To revise a graph, the model names what it edited in the new fence's opening
line: `` ```mermaid parent=login-flow `` for the graph's newest version, or
`` ```mermaid parent=login-flow@2 `` for an exact one. Continuing, going back
and starting a variant are the same act. When a message is stored, the plugin
writes each version's label and makes its parent exact,
`version=login-flow@5 parent=login-flow@2`, and keeps the parent only if the
conversation holds that version. Nobody types a version's number. A version
you send from `/graph` carries the version you opened as its parent and is
numbered as you send it, so the model's next version builds on yours.

The pane is the way to edit a graph. If you change one by hand in the prompt
box before sending, it is still numbered as the prompt is sent, and the line
the canvas wrote above it, if you left that line exactly as written, says the
graph was edited by hand. That is the only change the plugin makes to what you
send: the `version=` and `parent=` words in a graph fence's opening line, and
that line. Your own words are never changed.

What you can reach is what the model can see. `/graph`, `/graph list`, the
`graph` tool and a `graph login-flow@4` line in a prompt all read the
conversation the next request is built from, so a graph no longer in it is out
of reach for both of you. Its drawing stays in your scrollback, but opening it
says it is no longer in the conversation.

### Across a compaction

A compaction replaces the conversation with a summary, which would take every
version with it. So when one runs, the plugin adds a message after the
summary that carries them on. It lists the history, a row per version, each
once, with its label, its parent, who made it (`by the assistant`, `by the
user`) and what changed. Below it, each version nothing was built on yet is
drawn, with its parent and its graph's `@1` as room allows, and can still be
opened, so what a
graph was about survives however many compactions fold its middle into a
count. The version being worked on is always drawn; past 20 KB, older
ones give up their middle rows, then their parents' and first versions'
drawings, then go, newest kept longest. Every graph kept is drawn, never
listed as changes alone, and the message names any it left out. Numbering
goes on where it was. The summarizer is also told the graphs are
carried, so it does not copy them.

The message is an ordinary part of the conversation: it survives a resume,
and the next compaction reads its rows back and adds to them, so a
version's history runs across any number of compactions. Nothing is written anywhere
else. The usual way to keep something across a compaction is to archive the
transcript before it runs and inject it back afterwards; that means reading
the transcript file and keeping a store outside the session, which this
plugin does neither of. A compaction run by a subagent is left alone. To turn
this off, turn off the plugin's `carry` option (`/plugin configure ligament`):
graphs from before a compaction can then no longer be opened or continued.

## Testing

`cargo test` runs the engine's tests, and `claude plugin test mod` the mod's
hooks against a mocked host. Neither proves what a person sees, so
`.claude/skills/verify-ligament` drives a real Claude Code session with the
mod loaded: its journeys draw graphs, check version labels, run a compaction
and work the canvas with mouse and keys, and each check is a command that
fails. The journeys need the Rex terminal, which opens the session in a
background tab and reads its screen; without it they do not run.
`.claude/skills/verify-control-socket` model-checks the canvas's socket
protocol with TLA+.

## Design

`docs/ARCHITECTURE.md` covers the standing choices: why mermaid is the
agent-facing format and JSON the canonical one, why layout is derived rather
than stored, how the canvas runs as a process, how labels name versions and
the conversation counts them, how versions cross a compaction, and
where a second renderer would attach. `docs/INTERNALS.md` is how each part
works, function by function. `docs/DECISIONS.md` is every decision with its
reasons, measurements and the alternatives turned down. `docs/TODO.md` is
what is open. rataflow's own `TRADEOFFS.md` covers what a node-graph engine
gives up against a dedicated static-diagram renderer.

## License

MIT
