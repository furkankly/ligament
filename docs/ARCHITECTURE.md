# ligament Architecture

Why the pieces are the shape they are, as they stand.

A reference, not an argument. Each section covers one subsystem and gives that
subsystem's own reasons, with the alternatives that do not work — a reader who
does not know what was ruled out will propose it.

Two rules recur and are named where they decide something: **format per
boundary**, and **derive it, don't keep it**. They are not a theory the rest
descends from, and most of what follows is not an instance of either.

No account of how any of it came to be: what was tried, what was measured and
what was rejected are not this file's. How each part works, function by
function, is `docs/INTERNALS.md`.

## The problem

Node-link information moves badly between a person and an agent. The agent can
describe a graph in prose and the person has to rebuild it in their head; the
person can describe one back and the agent has to guess what they meant. Both
directions lose the thing that matters, which is the shape.

Rendering is the easy half, and it was mostly solved before this existed.
ligament is aimed at two harder ones:

- **Invocation.** A drawing that needs asking for does not happen. Something has
  to put a graph into the conversation at the moment the conversation is about a
  graph.
- **Interaction.** A picture is a dead end. The person has to be able to move
  it, rewire it, rename it, and hand it back as a statement about the work.

Everything below follows from those two.

## Layer Overview

One format in the middle, one layout engine, four emitters, two seams.

```
                      mermaid text                    ← what agents write and read
                           ↕
                     Graph  (JSON)                     ← canonical: ids, titles,
                           │                             detail, class, shape,
                           │                             depends_on, direction
                           ↓
              to_flow + dagre  (rataflow)              ← geometry: positions and
                           │                             dimensions assigned here
            ┌──────────────┴──────────────┐
            ↓                             ↓
    FlowSnapshot (JSON)            rataflow render
    ids, positions, sizes                 │
            │                        Drawing  (cell buffer + the region with ink)
            ↓                             │
   any vector renderer          ┌─────────┴─────────┐
   (React Flow, SVG)            ↓                   ↓
   — not built                text::emit        cells::emit
                              monospace rows    packed u32 triplets
                              every surface     terminal only, in colour
```

| Module | What it is |
| :- | :- |
| `src/graph.rs` | the canonical format, and every choice a drawing is made with |
| `src/mermaid.rs`, `src/mermaid/` | an importer and an exporter, because models emit mermaid unprompted; state diagrams, and a model check's chart |
| `src/fence.rs` | which runs of a message are graph fences, for every caller |
| `src/lineage.rs` | each version's label and parent, and what a compaction carries |
| `src/paint.rs` | the colours `classDef`, `style` and `linkStyle` ask for |
| `src/route.rs` | edges routed around the nodes, from where the nodes are |
| `src/render/` | geometry to pixels: `text` rows, a packed `cells` grid, `runs`, `svg` |
| `src/render/mod.rs` | `natural` (crop to ink), `in_area`, `center`, the `Drawing` type |
| `src/canvas.rs` | a process that holds a live flow |
| `src/input.rs` | the person's pointer and keys, handed to that flow |
| `src/keys.rs` | which keys do what on the canvas, and a host's own bindings |
| `src/main.rs` | the CLI: eight subcommands and `help` (`ligament --help`), and no logic of its own |
| `src/usage.rs` | what `--help` and `help <command>` say, a row a command |
| `mod/` | the Claude Code plugin |
| `mod/skills/draw/` | when a graph is worth drawing, which is judgement, not code |

`graph` is the format and `mermaid` sits in front of it. Nothing in `graph`
knows what a diagram is *for*: see **Two open channels** in `docs/INTERNALS.md`.

### What crosses each boundary

**Format per boundary**: there is no house format, and each boundary carries
whatever its consumer reads best.

| Boundary | Format |
| :- | :- |
| model ↔ transcript, `graph` tool, filled prompt | mermaid |
| engine → a surface | packed cells, or monospace rows |
| host → canvas child | `<seq> <verb> [args]` lines |

The two JSONs sit at different heights and are not interchangeable:

| | Holds | Answers |
| :- | :- | :- |
| `Graph` | ids, titles, detail, class, shape, `depends_on` | what a graph *means* |
| `FlowSnapshot` | ids, positions, dimensions | what it takes to *draw* it |

Conflating them puts coordinates in the canonical format, which **Layout is
derived** rejects.

## Why mermaid is the agent-facing format

Because a model has to *reason over* the graph, not just produce one — and in
mermaid the relationships are stated, while in a picture they are implied by
geometry.

This is not a question of what a model can emit. A model can write SVG, and it
can write box drawing. The question is what survives the trip *back*, because
the graph travels in both directions: the model writes one, the person edits it,
and it returns to the model — through the `graph` tool, through the prompt after
a canvas edit, through the model's own earlier message still in context. In that
direction, only a symbolic encoding keeps the relationships recoverable without
inference.

One graph, to compare encodings against:

```
flowchart TB
  parse[parse the file] --> check{valid?}
  check -->|yes| build[build the graph]
  check -->|no| fail[report the error]
  build --> cache[(cache)]
```

| Encoding | An edge is | To know `a → b`, a reader must |
| :- | :- | :- |
| mermaid | `a --> b` | read one line |
| adjacency JSON | `{"from":"a","to":"b"}` | read one object |
| SVG | `<path d="M240,72 C240,120 240,120 240,168"/>` | match endpoint coordinates against two rectangles |
| our own drawing | `╰───┬──▶` spread over several rows | recover the topology from a raster |

That `path` is the first edge of it, `parse --> check`, as an SVG generated
from the real layout. Nothing in it says so: its identity lives in the agreement
between four numbers and the bounds of two rectangles elsewhere in the document,
and every step of that agreement is a place to be wrong. Box drawing is worse:
the same edge is a run of glyphs across several rows, and reading it means
parsing a picture.

**So the two ends get two projections of one artifact, and the model's is the
symbolic one.** The `graph` tool answers mermaid and never the drawing. The
person gets the projection with coordinates in it, because a picture is what a
person reads faster than a list; the model gets the projection with relations in
it, for the same reason in reverse. Neither is a copy of the other — both are
functions of the same source.

It is also the cheap projection, which matters because labels exist to keep
context small and the dereference should not undo that. That graph, measured:

```
mermaid                161 bytes
our drawing, as text   907 bytes   ← `ligament render --text`
our drawing, as SVG  5,385 bytes   ← `ligament render --svg`
```

Box drawing tokenises badly on top of being long.

And it makes an edit *local*. One line is one fact, so a model can change a
graph by changing a line and compare two graphs by comparing lines. In any
encoding carrying coordinates, the smallest change is a global re-layout — which
is the same decision as **Layout is derived** seen from the other side.

### Why not JSON, then

The table above rates adjacency JSON as fine on the relational axis, and it is.
`Graph` JSON is the canonical format and `ligament render` draws from it, so
mermaid could be dropped from the agent-facing channel tomorrow and the picture
would be identical. Nothing structural keeps it.

**One root reason, and it is about fluency rather than syntax.** A model is
fluent in mermaid: asked for a diagram it writes one with nothing in its
instructions asking for it, and Claude Code draws ASCII diagrams unprompted on
nothing but model disposition. That is stated as the observable behaviour, not
as a claim about training corpora, which nothing here can verify.

Two things follow from that one fact, and they are the whole case:

- **Invocation comes free.** The model reaches for a graph at the moment the
  conversation is about one. If the format were `ligament.json`, every graph in
  existence would need a skill or a system prompt to exist, and the first of the
  two problems above would have exactly one path instead of several. So:
  **the model keeps deciding *when*, a fence says *what*, and ligament
  decides where every box and line goes.** A model is good at the
  first and cannot do the third; a layout engine is the reverse.
- **No schema in context.** `flowchart TB` needs nothing known in advance. JSON
  needs field names and enum spellings, and a model writing them from memory
  drifts — `title` or `label`, `from` or `source`, `TopToBottom` or
  `top_to_bottom`. Familiarity with the codebase does not prevent it; the
  spelling has to be in context or recalled exactly. The alternative is to carry
  the schema in a system prompt or a tool definition, which is a cost paid every
  turn.

**Two smaller reasons that do not come from fluency**, and the credit for both
belongs to the format's *shape* rather than to mermaid:

- **Failure is line-scoped, not document-scoped.** In JSON, one wrong enum
  value rejects the whole document. A malformed mermaid line costs its own line —
  `Graph::edges` is explicit about it, a bad id costs its own edge and nothing
  else. For output that sometimes drifts, the difference between losing an edge
  and losing a graph is the difference between a correction and a retry.
- **Density.** The graph above is 161 bytes as mermaid and 409 as `Graph` JSON,
  and it is re-read from context every turn it stays relevant.

Both of those are properties of being line-oriented and terse, not of being
mermaid. A one-fact-per-line JSON would have the first and narrow the second.

**So this choice is empirical and perishable, not principled.** It rests on what
models are currently fluent in, and it would be re-decided by measuring emission
reliability rather than by reasoning about syntax. Two things would change it: a
different graph notation becoming the one models reach for, or tool-schema
adherence becoming reliable enough that drift stops being the dominant cost. The
replacement should still be line-oriented and terse, for the two reasons above.

### Agent-to-agent

Mermaid too. The reasons it wins at the model boundary — fluency, line-scoped
failure, density — have nothing to do with a person being present, so they do
not weaken when the person leaves. The exception is the envelope rather than the
graph: provenance, which agent asserted what and how sure, are fields, and
mermaid's answer to a field is a `%%` comment. So the graph stays mermaid and
any envelope around it is JSON.

### The format does not constrain the rendering

Choosing mermaid for reasoning costs nothing in how a graph is drawn, and this
is structural rather than lucky: **mermaid is parsed once, at the boundary, and
nothing downstream of `src/mermaid.rs` knows it exists.** The whole render path
consumes `Graph`, then `Flow`, then `Drawing` — never text. `src/render/` does
not contain the word.

Mermaid appears exactly twice in the engine, at the two ends of the same pipe:

| Where | What it does |
| :- | :- |
| `mermaid::parse` | text in, at the boundary |
| `Graph::to_mermaid` | text out, for the agent-facing channel and for telling two graphs apart |

Everything between them is a graph, and a renderer attaches to whichever form
suits it. So the terminal gets box drawing today because that is what a terminal
can show; a desktop or a web surface can get SVG, or React Flow, or a canvas,
and the agent-facing format does not move. The two decisions were never coupled:
one is about what a model can reason over, the other about what a platform can
display. See **Rendering: one layout, many emitters**.

### What else followed

- **It degrades to something readable.** Export the conversation, or open it
  without the plugin, and the fence is still a graph — mermaid source, which
  renders on GitHub and in the desktop app. This is a fallback, not a reason: in
  normal use nobody reads it, because the whole job of the renderer is that they
  do not have to. A private format would make the transcript useless the moment
  the plugin is not there, which is a cost avoided rather than a benefit gained.
- **It is what tells two graphs apart.** A graph's content hash is computed
  from its canonical mermaid text, so two fences that spell one graph are one
  graph. See **The content hash**.

What it costs: every feature has to be sayable in mermaid or it goes one-way.
`detail` is how that gets paid: mermaid has nothing for it, so it rides in a
comment, `%% id: text`, which any other reader of the fence skips.

## Why JSON underneath

Mermaid is a notation for drawing graphs, not for holding them. Three things
the interaction model needs that it cannot say:

| Needed | Mermaid |
| :- | :- |
| the long form behind a short label | no syntax — carried as a `%% id:` comment by convention |
| what each node waits for, as a property of the node | only edges, written in reading order |
| a stable identity for a node across edits | ids exist, but nothing distinguishes an id from a label |

So `Graph` is canonical and mermaid is an adapter in front of it. The practical
difference shows in `depends_on`: asked for edges, a model narrates them in
reading order and emits a chain where the truth is a fan. Asked instead what
each step waits for, it answers each on its own terms and genuine parallelism
survives. `Graph::edges()` folds those into the edge list, and a bad id costs
its own edge and nothing else. An edge from a node back to itself is drawn in
one fixed shape, with ends no other edge shares.

A mermaid statement the reader cannot read costs itself the same way. Mermaid
reaches the engine unprompted, in a reply, where a refused drawing's error
reaches nobody who can fix it; so the statement is left out whole, nothing of
it behind, and `render --hash` names it on a `left` line that the mod draws
beside the version and under an open canvas. Only a source with nothing left to
draw, or a diagram that is not a node graph, is refused: a flowchart and a
state diagram are read, a sequence or class diagram is not. The round trip is held
to more: what `to_mermaid` writes must read back with nothing left out.

An edge's stroke — `-.->` dotted, `==>` thick — is the one closed field. A
shape or a class is a word mermaid carries whatever it is, but a stroke is
spelled by the link itself, so a stroke mermaid has no link for could not be
written back. `Graph::check` refuses one; the rest draw with rataflow's
per-edge line characters.

Mermaid is also where a person's words go back out, and a title is whatever
someone typed into a node: `x --> y`, `a[b]`, a quote. `to_mermaid` writes any
title holding syntax in `"…"` (a quote inside as `#quot;` and a `#` as
`#35;`, mermaid's own entities), and the reader skips quoted text when it looks
for links, labels, classes and metadata. Ids, classes and shapes cannot be
quoted, so `Graph::check` refuses one that would not read back. So `to_mermaid`
then `parse` is the identity for every graph that passes it — a proptest says
so — and an ordinary title is written bare, keeping the spelling — and the
hash — it always had.

The JSON is also what a non-agent caller writes. `ligament render` takes either:
a source starting with `{` is JSON, anything else is mermaid.

## Layout is derived, not stored

`Graph` has no position field, and `to_mermaid` never writes a coordinate.
Every render runs the layout again.

This is **derive it, don't keep it** applied to geometry, and it is the reason
one mermaid source draws the same everywhere. The graph is the artifact; the
arrangement is a function of it. Three things fall out:

- **A drawing is reproducible from its text alone.** Anyone with the source gets
  the same picture, in a transcript, in a pane, in a pipe, next year.
- **A hash of the text is a complete identity.** Nothing about a graph lives
  outside what is hashed.
- **A canvas edit that only drags nodes changes nothing.** The harvested graph
  is byte-identical, `changes_since` returns `"same nodes, names, states and links"`,
  and the hash is the same — which is correct, because it is the same graph.
  That holds because the canvas keeps titles as data beside the flow: a drawn
  label is the title after `wrap`, which cuts long words, and reading it back
  would rename nodes nobody touched.

Dragging is therefore for reading, not for recording: you pull a node aside to
see what it connects to, and the arrangement lasts as long as the canvas is
open. What the canvas *records* is topology and naming — connect, reconnect,
rename, delete — because those are statements about the work rather than about
the view.

Storing positions is the obvious alternative and it does not work. It means a
`%% pos: id x y` line or a JSON-only field, which then has to answer what
happens when a stored layout meets a graph that gained a node: either the new
node has nowhere to go, or the layout is re-run and the stored positions were a
lie. Keeping the layout derived means that question never arises.

## Rendering: one layout, many emitters

The agent-facing format is settled and it does not reach here. What a platform
can show is a separate question with a separate answer per platform, and the
only thing every answer shares is the layout.

Two seams, and they are at different heights on purpose.

**Below the raster.** `Drawing` is a rataflow `Buffer` plus the region that has
ink in it. Anything that wants a grid of characters branches here, and four
things do:

| Emitter | Output | Where it goes |
| :- | :- | :- |
| `render::text` | monospace rows | `Code` — every surface, a pipe, a README |
| `render::cells` | `<cols> <rows> <base64>` of little-endian u32 triplets `[codePoint, fg, bg]` | `Raster` — terminal only, in colour |
| `render::runs` | rows of same-coloured runs, as JSON | the desktop canvas, as text |
| `render::svg` | one `<svg>`, a text element per run of cells | `Svg` — desktop, in colour, projected from the cell grid so a click lands on the cell it looks like |

Four drawings of one layout, because what a surface can show differs.
`Raster` is the terminal's alone and `Svg` the desktop's; anywhere neither
is there the same graph goes into `Code`, which keeps the box drawing and
loses the colour.

**Above the raster.** A vector renderer does not want a cell buffer — it wants
the geometry. That is the second seam, and it already exists as data:
rataflow's `FlowSnapshot`, with its `serde` feature, serialises ids, positions
and dimensions. Nothing here emits it today.

React Flow's own node shape is `{ id, position: {x, y}, data: { label } }` and
its edge shape is `{ id, source, target }`. So a desktop renderer is a
projection of a snapshot, not a second layout engine: `Graph` → `to_flow` →
dagre → snapshot → JSON → whatever draws. The hard part — ranking, ordering,
routing — is already done and shared, which is the only way two renderers stay
honest about being the same graph.

An SVG emitter from the snapshot is the same move with a different consumer.
Neither is built: `render::svg` is below the raster, a picture of the cells,
not a vector drawing of the geometry.
What matters architecturally is that neither needs the format, the importer, or
the layout to change, and that the seam they attach to is above `Drawing`
rather than below it.

**Every emitter here is for a person.** None of them is what the model reads —
that is the mermaid, and adding a renderer does not change it. So the question
"why not hand the model the SVG instead" belongs to **Why mermaid is the
agent-facing format**, and the question "are we stuck with box drawing because
we chose a text format" answers itself: a renderer never sees the text.

## The mod

Sixteen hooks in `mod/hooks/register.tsx`, by job:

| Hook | Job |
| :- | :- |
| `ui.render{UserMessage}`, `ui.render{AssistantMessage}` | draw a fence where it stands; unfurl a message that names a graph |
| `session.append` | forget the listing drawings are labelled by, since a row changed the conversation |
| `session.append{response}` | write each version's label and exact parent into a reply before it is stored |
| `prompt.submit` | number a canvas send, and its line, as the prompt is sent |
| `session.append{prompt}`, `session.append{delivery}` | number it again as it joins, after a reply it waited behind |
| `session.compact` | carry each graph and its history into what the conversation becomes |
| `ui.render{Pane, requestId=ligament}` | the canvas pane, and the only place a real pane size exists |
| `ui.message`, `ui.scroll` | pointer and key events from the pane into control lines |
| `prompt.edit` | leave a rename the canvas has open when the person goes back to the prompt |
| `command.run{graph}` | `/graph`, `/graph list`, `/graph <version>`, `/graph <name>`, `/graph <path>`, `/graph close` |
| `tool.call{mcp__ligament__graph}` | the model fetching a version by label, or a graph's newest by name |
| `session.start` | resolve the theme, register the tool and the command |
| `ui.close` | tell the canvas child to quit |

The mod declares no `$.state` and touches no `$.store`.

**The skill is the fourth way a graph gets drawn**, beside a model writing
mermaid unprompted, `/graph`, and the `graph` tool, and the only one that
addresses reliability: the others are mechanism, and a mechanism nobody
reaches for draws nothing.

**Why a binary and a protocol rather than a library.** The mod sandbox has no
`WebAssembly`, deliberately — compiled code runs in a process of its own
through `$.process.run`. So the engine is a CLI and the plugin is a client.
This is a better split than it is a constraint: the same binary serves a
terminal pane, a pipe, a test, and any other host.

**Theming is one bit.** The plugin reads `theme` from the host's own settings
and passes light or dark. The API exposes the theme's *name*, not the colours
behind it, and nothing in a mod can see a terminal's background — so one bit is
all there is to pass, and `auto` resolves to the host's own default with the
`theme` option as the override.

**Caches of pure answers, not records of the conversation.** `frames` holds
rendered frames under `"<emitter>:<width>:<source>"`, so scrolling past a
drawing does not re-run the binary. `described` holds what the engine said
about each source — its content hash, title and a one-line summary. `cut`
holds each message text cut into prose and fences. `drawnIn` holds the width
each source was last drawn at, so a canvas opens laid out as the transcript
showed it. Each entry is a function of its key, written once on a miss and
never changed, so none can go stale and a compaction leaves nothing to fix: an
entry for a graph the conversation no longer holds is unused, not wrong, and
every lookup by label reads the conversation. What is in the conversation is
never answered from these. The one memo of the conversation, the listing
drawings are labelled by, is thrown away whenever a row is appended, and the
freeze, `mend`, the `graph` tool and the carry never read it. Each cache forgets its oldest entry past
`CACHE_MAX` (256), which bounds memory, since a cells or SVG frame can run to
128 KB; forgetting costs a spawn, never an answer. All are module-level and
emptied by a reload.

**What is mutable and cannot be derived** is short: the running child process
and its private directory, the number of the last line sent it, the pane's last
known size, and the last error. Everything else the mod needs, it computes.

## The canvas is a process

A gesture cannot be replayed from a snapshot. The snapshot carries nodes, edges,
viewport and per-node selection; it does not carry drag state, the edge preview
being pulled, or a box selection in progress, so a call per gesture cannot
express a drag.

So `ligament canvas` holds a live `Flow` for as long as the pane is open. Two
channels, because a child's stdin is written once and closed:

- **In: a Unix socket**, in a directory the child makes private to the
  user, as `mktemp -d` would, and says the path of: a host has nothing to
  make one with on every system, Windows having Unix sockets and no
  `mktemp`. The child takes socket and directory with it when it ends, and
  what a child that was killed left, the next canvas takes: the host removes
  nothing, having no `rm` on every system either. The child listens there and
  the host posts to it with `$.http.fetch` and a `socketPath`, the one way a
  mod has to reach a running child and be told the message arrived. A post's
  body is lines, `<seq> <verb> [args]`, and its answer says the child's loop
  holds them. The host keeps every line no post has been answered for and
  posts them all, one post at a time; a post that is not answered is tried
  again, and the child applies each line once, by sequence number, since an
  answer can be lost after the lines were taken. The line wakes the loop, so
  nothing polls: a key reaches the child in about 1 ms. It is lines rather
  than JSON because a line
  is what the loop already applies one at a time.
- **Out: frames on stdout.** `<cols> <rows> <mode> <picture>`, emitted only
  when the drawing changed — the host repaints in place, so an unchanged frame
  is a wasted write and a wasted blit. The picture is what the host can draw:
  packed cells, SVG, or rows of styled text. `mode` says what the canvas is
  doing (`graph`, `node`, `group` or `edge` by what is selected, `editing`,
  `dragging`, `several`), for the host's hint. And, when `s` is pressed and nothing is being typed, one line
  `emitted {"changes": …, "graph": …}`: the diff line and the mermaid,
  JSON-encoded so a multi-line graph fits one line; on `q`, likewise, `close`.
  The child decides because only it knows the mode: `a` then `q` can reach the
  host in one post, ahead of any frame saying a name is open. Nothing is written to disk
  on the way out, so no control line can name a path for the child to write.

**First-frame sizing.** The pane's real size is known only once it has drawn, so
`/graph` opens the pane and holds the graph; the pane's render hook records the
body size it drew at, and a watcher starts the child once a real size exists and
turns any later change into a `resize`. The obvious home for this — the render
hook itself — cannot have it: a render hook that writes a file invalidates the
drawing, re-enters the hook, and writes again. Centring is rataflow's deferred
fit-view, requested and applied after `set_canvas_area`, with zoom pinned to 1.0
at both ends so a fit becomes a centring.

## Labels name versions; they do not carry them

A version is named by a label, `login-flow@4`: its graph's name, made from the
graph's first title, and its number in that graph. The engine works the label
out from the conversation and writes it into the fence when the message is
stored, so the transcript holds it and nothing else does (see **Versions**).

A label is an address, not a compression scheme. The graph it names travels in
the message, both when a model writes one and when a person sends one back from
the canvas; the label is how either side points at it afterwards.

A label alone on a send costs *more* than the graph — the line, plus the tool
call, plus the result, which is a transcript row like any other — and it only
pays off if the model chooses not to fetch, which for a graph someone just
deliberately edited is the wrong outcome. A graph in the conversation is not
overhead: it is what both sides are reasoning about, and they would each pay
for it anyway.

So the rule, applied when the canvas fills the prompt:

| Sent | Prompt carries | Because |
| :- | :- | :- |
| a graph the conversation has not seen | the sentence **and** the graph | nobody has the content, and the message is its only durable copy |
| a graph it has already seen | the sentence alone | the content is already in the conversation, and the label resolves from the message that carried it |

Telling those apart takes a name computed from the content, beside the label:
the content hash, which never leaves the code.

### The diff line is a receipt, not a transport

The sentence beside the label says what the person just did: `renamed …;
connected `dim source` to `cells``. It is not how the graph travels, and it does
a job the graph cannot — the graph is the *state*, the sentence is *which part
they touched*. Recovering that from the state alone means finding the parent
version and diffing it, which is derivable in principle and unreliable in
practice, because the cost falls on a reader's attention.

So it is a pointer into the graph, not a transport for it. The graph in the
same message is what a reader relies on; the sentence says where to look.

It still has to be true. The same line is a row of a graph's history, where no
graph stands beside it, so `Graph::changes_since` names every part the content
hash covers: titles, classes, shapes, groups, details, links and their labels
and styles, colours, direction and order. A property test holds it to saying
`same nodes, names, states and links` exactly when the two hashes are equal,
so a change the hash sees does not go unsaid.

What it may be is short. Past three links it counts them instead of naming
them, and a caller with a budget cuts it at a whole clause, ending `and more`.
Neither is a wrong statement, and the graph it points into has the rest.

The one rule that follows: it never claims more than it compared. An unchanged
graph reports `same nodes, names, states and links` and not `nothing changed`,
because where a node sits is no part of a graph, and a drag the person made is
a change the line cannot see.

### No size threshold

An obvious optimisation is to inline only up to some size and fall back to a
label beyond it. It is not here, and the reasons are worth keeping:

- **Nothing about the engine needs it.** rataflow renders orders of magnitude
  more than anyone draws by hand, and a canvas pans, so size is not a
  rendering limit. The only limit is how much a reader takes in at once, which
  is an editorial question the `draw` skill handles.
- **The cost is already visible where the decision is made.** A graph enters
  the conversation when someone commits one from the canvas. That makes the
  price explicit at the moment of the act, which regulates better than a
  threshold nobody sees.
- **A threshold is a second mechanism** with its own boundary conditions,
  bought against a case that has not appeared. A graph large enough to matter
  is already a graph too large to be explaining anything.

If a real one turns up, the shape of the fix is a size check and a line under
the message saying which path ran — not a summary that tries to stand in for
content.

Pointing is free and looking costs once. Mentioning `login-flow@4` is a word;
resolving one through the `graph` tool is a fetch, which is the
right price for an old version that turned out to matter. Most never do, and the
tool's traffic should be close to nothing.

### The content hash

A graph's content hash is `g` plus six hex characters of FNV-1a over its
canonical mermaid source: `g49107b`. It is never written into a message. It
tells a graph drawn again from a change, so a repeat is the version it already
was and a canvas send that changed nothing goes by its label; and it keeps a
label honest, since a label claimed on a graph whose content is not that
version's does not count. **Derive it, don't keep it**: a name computed from
the thing it names needs no store, so there is nothing to invalidate.

**What is hashed** is the graph's canonical spelling, which the engine decides.
A hash of the text as typed names *spellings*, not graphs: `a[A] --> b[B]` and
the three lines that say the same thing are one graph and two texts, so a canvas
round trip would rename a graph nobody had changed. Telling which texts mean one
graph takes the parser, so `ligament normalize` answers with `to_mermaid`'s
output — declarations, then edges, then comments — and the hash goes over that.
Normalising is idempotent, or every round trip would mint a new name.

The engine computes it — `Graph::hash_of` over `to_mermaid`'s output — and
`render --hash` answers with it beside the picture, because that call has
already parsed the text and the parse is the work. A host that hashed the text
it was handed would be naming spellings, and would need a parser of its own to
stop. So nothing outside the engine hashes: the host keeps a cache of
source-to-hash and never computes one. A canvas send is compared with the
conversation's versions by the engine too (`ligament lineage --fill`), before
any message carries it.

**Within that spelling, what is hashed** is the graph, not the fence: not the
markers, not the language word, not the info string. `hash_of` trims every line
of the canonical text and drops the blank ones. So:

```
ga23fe0    the graph above
ga23fe0    ```graph instead of ```mermaid
ga23fe0    reindented, blank lines added
gaa20b9    a title changed
g609395    a class added
g4a92f5    a %% detail comment added
gcd6c54    direction LR instead of TB
```

Everything the format carries in text is in the hash; everything that is
presentation *of the text* is out. That is what makes two copies of one graph
agree across a seam: the transcript holds a message's raw text while a render
hook is handed the text as it will be drawn, and those are not promised to be
the same string.

### The conversation is the store

A number needs somewhere to keep the count, and there is nowhere right outside
the conversation. `$.state` is the session's, and `/clear`, `/resume` and
`/branch` reset it *without* firing `session.start` again. `$.store` outlives
the session but is documented as one store that every session on the machine
shares, so the key has to be the project's directory — too wide: two sessions
in one repo both read the count, both mint `login-flow@3`, and the second write
replaces the first, because a `get` followed by a `set` is not atomic. What the
key wanted to name was the *conversation*, and nothing stable does; the session
id is the thing that changes on a resume.

So the count is the conversation's own: the engine reads every label the
conversation holds, and the next version of a graph is one past the highest.
The label is then written into the stored message, so it is read back, never
worked out again, and a later read cannot renumber it. Nothing is kept, reset
or raced; a resume reads the same transcript and gets the same numbers.

**Resolution** reads the live conversation, which is the only record that
belongs to this conversation alone and survives a resume: `lineage --list`
answers every version in it with its label, parent and source, and
`lineage --show` the one a word names, with what the `graph` tool tells the
model of it.

**A label is scoped to a conversation, and a compaction decides what the
conversation still holds.** A compaction replaces the messages before it with
a summary: they leave the model's context *and* the list the interface draws
from, so scrolling back does not reach them either. The carry puts back each
version nothing was built on, its parent and its graph's `@1`, in a message
after the summary (see **Versions**), and those resolve as before. Any other
version is gone: its history row says what it was, and its label resolves to
nothing. Nothing dangles — the message that drew it is gone too. Its number
stays taken: the rows count it.

This is the behaviour and not a gap, and durability is the alternative that
does not work. A `$.store` keyed by `graph:<cwd>:<label>` would survive
compaction — but the key has to be the project, and then `login-flow@2` from an
unrelated session in the same directory resolves. The model would receive a
graph with none of the reasoning
around it and nothing marking it as foreign, which is worse than a denial:
confidently answering with out-of-scope data rather than saying it does not have
it. The tool's own description promises "a graph *this conversation* drew", and
denying is that promise being kept.

So the conversation is the index. If the conversation forgot, so did we — and
every path says so in the same sentence, naming compaction because that is the
surprising half.

**The collision story.** Twenty-four bits is about seven in a hundred thousand
for a conversation with fifty graphs. A label is unique by construction, so a
collision cannot answer the `graph` tool wrongly; at worst a changed
graph whose content hashes alike reads as drawn again, and keeps its old label.

## Versions

History is which version a graph was edited from. Five words, the same for the
model, the person and the code:

| Word | Looks like | Means | Who writes it |
| :- | :- | :- | :- |
| graph | `login-flow` | one diagram across all its versions | the engine, from the first title, never changed |
| version | `login-flow@4` | the graph as one fence draws it; `@1` is where it started | the engine, as `version=` |
| parent | `parent=login-flow@2` | the version edited to get this one | the model, as `parent=login-flow` or an exact version |
| title | `title: Login flow` | a display label, in mermaid's frontmatter | the model |
| history | | a version and its parents, back to its `@1` | |

No hashes in the text, no branches and no merges. A version that points at its
parent is the whole of lineage, and the graph's name groups its versions the way
a model and a person already talk about them ("the login flow"). Combining two
versions is said in prose beside a version with one parent: one parent per
version keeps the history a list a reader can follow, and a version made from
two is, read plainly, the next version of the one built on.

**The model chooses; the engine writes.** Whether a graph continues another is
intent, so it is the model's call, as whether to draw at all is. It writes
`parent=login-flow` for that graph's newest version, its highest number, or `parent=login-flow@2` for an exact one, and that one act covers
continuing, going back and starting a variant. When a reply is stored,
`lineage --freeze` writes each fence's `version=` and makes its parent exact,
in the fence's info string, outside the body:

- a graph with a parent that names a version here is its graph's next number,
  whichever version it was built on;
- a graph with none is a new graph, named from its title, made unique with
  `-2`, `-3`;
- a graph drawn again, equal to its parent or with no parent to an existing
  version, is that version, not a new one;
- a `parent=` that names nothing is taken out, and the graph is new: a parent
  that points at nothing is false, and the model reads it back as a fact.

From then on the transcript holds every label and parent, and nothing is
worked out again. A canvas send carries `parent=` the version opened and is
numbered as it is sent, by `lineage --mend`, so the person's edit is a version
like any other, and again as it joins the conversation, since a prompt sent
while the model writes joins after the reply that was being written.

**Which graphs count as versions.** What the model wrote and a carried
version, at the label they hold or, with none, the label they would be given.
Anything else only by a label the conversation would have given it: an existing
version with the same content, or its graph's next number with a parent in the
same graph. A summary retelling a graph, an instruction or a pasted document
does not count.

**Across a compaction.** `session.compact` hands a hook the conversation it is
about to become, and the hook puts one message after the summary, written by
`lineage --carry`. It lists the history, a row per version, each once, oldest
first: its label, its parent, who made it (`by the assistant`, `by the user`)
and what changed from its parent in the one change grammar. Below it each
version nothing was built on is drawn with its parent and its graph's `@1`,
as room allows, which says what the graph was about however much of the
middle is folded. Past eight rows a graph's history folds its middle into one
counted row. Within 20 KB: the newest version is drawn with its history
whatever it costs; every other one is drawn if it fits, newest first; then
their parents and `@1`s; then the middle rows. A history is listed only beside
a drawing of it, since rows say what changed and never what a graph looked
like. A version left out is named, in that carry and every later one, so its
number stays taken and a rebuild of it can name it as parent. The next compaction reads the rows
back, numbers included, so a history and its count are relayed by the
conversation alone: there is no archive and no store.

## What is deliberately absent

- **No positions in the format.** See **Layout is derived**.
- **No style beyond colour.** `shape` and `class` name meaning and a table
  decides what that draws. Colour is the one exception, because a model that
  writes `classDef done fill:#9f9` then says in prose that green means done:
  dropping it would draw a picture the text does not describe. It is carried as
  the CSS mermaid wrote and read as colours only when drawn.
- **No implicit mutation.** A completed connection is reported, not applied —
  the canvas acts on it because a canvas should, and a library caller decides
  for itself.
- **No second transport.** A sent canvas fills the prompt with the graph and a
  sentence, the same way a drawn graph arrives in a message — one artifact and
  one path in both directions. Labels name versions; they do not carry them.
- **No node renderer of our own.** rataflow takes a custom `NodeContent`, so
  real outlines — a diamond, a cylinder — are available and not taken: a
  diamond needs six rows for a six-character label against three for a bordered
  box, and both break the fixed three-row node that handle hit-testing depends
  on. Border weight is the right channel for anything interactive.
