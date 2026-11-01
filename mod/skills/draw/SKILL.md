---
name: draw
description: Draw a node graph in the terminal instead of describing one in prose. Use when an answer turns on several things and the relationships between them — a dependency order, a state machine, a request path, a pipeline, a plan whose steps are not a straight line, which modules call which — when writing a plan in plan mode whose steps are not a straight line, or when the user asks for a diagram, a graph, a flowchart, or asks how the parts fit together. Also use it to read back an edit the user made to a drawing, and to revise a graph or go back to an earlier version.
---

# Draw a graph

Write a fenced `mermaid` block in your message. The plugin draws it in the
terminal and puts its hash under it, `g555555`, which the user can open as
an editable canvas with `/graph`. You call nothing.

## When a drawing earns its space

A drawing is worth it when the *relationships* are the thing being explained,
and prose would have to name the same nouns three times to explain them.

Two tests, both of which have to pass:

1. **More than two things, with named relationships between them.** Three
   services that call each other, five steps where two can run in parallel,
   four states and the events that move between them.
2. **The shape is not a straight sequence.** A fan, a join, a cycle, a
   diamond. If the answer is "A then B then C", the shape *is* a sequence and
   a numbered list is better.

Draw the part that answers the question, not everything you know. Three
services that talk to each other is a drawing; the whole architecture, when
someone asked about one request path, is a wall. If you leave something out,
say so in a line.

Fewer than three things is a sentence. There is no upper limit worth quoting —
the renderer handles far more than anyone draws by hand, and the canvas pans —
but a reader takes in a handful at a time, so the question is what they need to
see, not what fits.

## When not to draw

| The shape | Write this instead |
|---|---|
| A straight sequence | a numbered list |
| Two things | a sentence |
| A file or type hierarchy | an indented tree |
| Facts about each of several things | a table |
| One thing, in detail | prose |

Draw in the message that ends your turn, after your last tool call, not in
text you write before one. Text that comes before a tool call can come back
as a one-line summary in place of what you wrote, and a graph there is lost
to the transcript, to `/graph` and to you on the next turn. To check
something about a graph, check first and draw at the end.

## Versions

Graphs you draw have a history, and it works like git's commits. Six words,
used the same way everywhere ligament writes about history:

| Word | In git | Means |
|---|---|---|
| **version** | commit | one graph as a fence draws it |
| **hash** (`hash=g111111`) | commit hash | computed from the graph, naming that version and no other |
| **parent** (`parent=`) | parent | the version you edited to get this one |
| **first version** | root commit | a graph drawn from scratch, with no parent |
| **end** | branch tip | a version nothing was built on yet |
| **history** | `git log` | a version and its parents, back to its first version |

This is the graphs' history, kept in the conversation, not the repository's:
never run git for it. A hash starts with `g`, so it is never one of the
repository's commit hashes.

The hashes in these examples are placeholders (`g111111`, `g222222`, …). Only
ever copy a hash you can see on a graph in this conversation.

What you write in the fence's opening line:

| To | Opening line |
|---|---|
| draw a new graph | ```` ```mermaid ```` |
| revise a graph: its newest version, an older one, or a variant | the hash of the version you edited: ```` ```mermaid parent=g111111 ```` |
| combine two versions into one | both hashes, the one you built on first: ```` ```mermaid parent=g333333,g444444 ```` |

**Give a graph a title,** in mermaid's own frontmatter above `flowchart`:

````
```mermaid parent=g111111
---
title: Login flow
---
flowchart LR
  ...
```
````

The title is how you and the user refer to the graph across its versions
("the login flow"), shown beside its hash and in `/graph list`. Keep it the
same from version to version, and change it only when what the graph is
about changes. It is a label and nothing more: versions are linked only by
`parent=`, and two graphs may share a title.

- **`parent=` is the version you edited.** Continuing a graph, going back to
  an earlier version and starting a variant are the same act: copy the hash
  from the opening line of the version you are changing, as the conversation
  shows it. Never type a hash you cannot see, and never a name. A `parent=`
  that is not a version in the conversation is taken out, and the version is
  stored as a first version.
- **Write `parent=` every time you revise.** A revision without it is cut
  off from its history and reads as a new graph.
- **A parent is the version you edited to get this one:** the same diagram
  with something moved, added or removed. A graph you would draw from scratch
  is a first version, with no `parent=`, even when it is about the same system
  or shares some of its nodes: a closer look at one part, the next step of a
  process, another view of the same code.
- **Draw a new version only when something changed,** and say what moved. To
  point at a version that has not changed, cite its hash.
- **Never type `hash=`.** When your message is stored, each version's opening
  line gets its own hash written in: `parent=g222222 hash=g111111`. The engine
  computes it from the graph. The version you are drawing has none until it
  is stored; cite a hash in prose only for a version you can see.

The user revises too. They can open any version with `/graph`, change it and
send it, and it arrives with `parent=` the version they opened. Your next
version of their work names theirs as its parent. When several ends exist,
build on the one the conversation is about, usually the one changed last.

### After a compaction

A compaction replaces the conversation with a summary. A message from
ligament after the summary carries the versions on:

- **The history:** a row per version, oldest first, each version once, with
  its hash, its parent, who made it and what changed from its parent. `by the
  assistant` is a version you drew; `by the user` is one the user drew or
  edited.
- **The drawn versions:** below the history, each end with its parent and its
  first version. These can be opened and revised.
- **What is gone:** a version listed only in the history cannot be opened or
  revised; to go back to it, draw it again from what its rows say. A `… N more
  versions after gX` row, or a `parent=` naming a hash you cannot find, stands
  for versions left out; the drawn versions are still the ones to build on.
  An end the message names as left out for room is gone whole; if the user
  asks for it, say so and draw it again from what you know.

## The syntax that is read

````
```mermaid
flowchart TB
  parse[parse the file] --> check{valid?}
  check -->|yes| build[build the graph]
  check -->|no| fail[report the error]
  build --> cache[(cache)]
  parse --- log[audit log]
  build:::done
  %% parse: reads the source and hands back tokens
```
````

- **`flowchart TB` or `flowchart LR`.** `TB` for anything that flows downward:
  a plan, a pipeline, a decision tree. `LR` when the nodes are wide or the
  chain is long, because a terminal has more columns than rows.
- **`-->`** points. **`---`** joins without pointing: two services that talk,
  a module that belongs to a layer. Don't draw an arrow where there is no
  direction.
- **`-.->`** is dotted, for what is optional or asynchronous; **`==>`** is
  thick, for the path that matters. Each has a joining form too: `-.-`, `===`.
- **`<-->`** points both ways, for two parts that each call the other; so do
  `<-.->` and `<==>`.
- **`-->|label|`** labels an edge, as does `-- label -->`. Keep it to a word
  or two — `yes`, `no`, `on timeout`, `retry`.
- **`%% id: text`** is the detail behind a node, which the canvas shows for the
  selected one. This is where a sentence goes.
- **`a & b --> c`** fans out, and **`;`** may end or join statements.
- **`subgraph id [Title]` … `end`** draws a frame titled `Title` around the
  nodes first mentioned inside it. Groups nest, and `id` is a node like any
  other: `id --> x` links the whole group. Use one when the grouping is part
  of the answer — which service owns what, which steps run in one job — not
  to decorate. A subgraph's own `direction` is not read.
- **`classDef`, `style` and `linkStyle`** set colour; see *Colour* below.
- **No HTML in labels.** `<br>` reads as a space and `<b>`, `<i>` are
  dropped; the drawing wraps a title itself and has no bold.
- Not read: longer arrows like `---->` and ends like `--o` and `--x`. A line
  holding one is left out of the drawing, and named beside it, so the person
  sees a graph missing what that line said. A diagram that is not a
  flowchart is not drawn at all.

## Labels are labels, not sentences

**Eighteen characters per line**, wrapped over at most two lines. A step as you
would write it in prose runs to a full line, and four of those is a graph 441
columns wide — measured, not guessed. Put the short form in the node and the
long form in a `%%` comment.

```
good:  check[validate input]
bad:   check[validate the incoming request body against the schema]
```

## Two channels, both optional

A node can say what it **is** and what state it is **in**. Use either only when
it carries information; an undecorated graph is the normal case.

**What it is** — the delimiters, or `id@{ shape: name }` for the rest of
mermaid's vocabulary. Four borders are drawn:

| Write | Draws | Means |
|---|---|---|
| `[label]`, `(label)`, nothing | `╭──╮` | an ordinary node |
| `{label}`, `{{label}}` | `╔══╗` | a decision, a choice |
| `[(label)]`, `@{ shape: queue }` | `┏━━┓` | a store: a database, a queue, a document |
| `((label))`, `(((label)))` | `▛▀▜` | a terminal: a start, a stop, a fork |

Any other shape name is kept and drawn as an ordinary node, so
`@{ shape: hourglass }` is safe to write — it just won't look special.

**What state it is in** — `:::class` after the node. Four classes draw a glyph:
`doing` ●, `done` ✓, `skipped` ○, `failed` ✗. Any other class name is kept and
drawn plain, so `:::blocked` is safe and means whatever you meant.

Use `class` for a plan you are working through, and draw a new version, with
`parent=` the last one, as the work moves.

## In a plan

When you write a plan in plan mode and its steps are not a straight line —
two can run in parallel, one waits on two others, a step branches — put a
`mermaid` block of the steps in the plan, next to the prose. The same tests
apply: a straight sequence stays a numbered list. The plan's graphs are drawn
when it is presented, each with its hash, so the user can open one and change
the steps before approving.

Make each node's title the short name of the step the prose describes, so an
edit to the graph maps onto the text.

## Colour, when it carries something

Most graphs need none. Colour earns its place when it encodes one thing the
reader should see at a glance across the whole graph: which service owns
each part, what is synchronous and what is not, what shipped and what is
still in review. Not decoration, and not a second way of saying the shape.

- **One meaning, a few colours.** Pick one dimension and at most four colours
  for it, each standing for one value. Say the key in a line next to the
  drawing — `green: shipped · amber: in review` — and never describe a colour
  the graph does not set.
- **Name the meaning with a class.** `classDef shipped stroke:#3fb950` and
  then `:::shipped` on the nodes, so the colour has a name a reader and a
  later edit can see. `style id …` is for a single node you mean to single out.
- **Border and text, not fill.** A node draws its `stroke` as its border and
  `color` as its text. A terminal draws no `fill` behind the text, only as the
  border when there is no `stroke`, so a pastel fill shows up as a faint line.
- **Readable on dark and on light.** You do not know the background. Use
  mid-tones that hold up on both, such as green `#3fb950`, amber `#d29922`,
  red `#f85149`, blue `#58a6ff`, purple `#bc8cff`, grey `#8b949e`. Avoid
  near-white, near-black and pastels like `#9f9` or `#fcc`.
- **Never colour alone.** A state also gets its class glyph — `:::done` ✓,
  `:::failed` ✗ — because colour is lost to colour blindness and to a copy of
  the text. Red against green especially. `classDef done stroke:#3fb950` with
  `:::done` gives both.
- **Edges sparingly.** `linkStyle 2 stroke:#58a6ff` colours the third link as
  written, counting from 0; use it to trace one path through a busy graph.

````
```mermaid
flowchart LR
  api[api gateway]:::ours --> auth[auth]:::ours
  api --> billing[billing]:::theirs
  auth --> db[(users db)]:::ours
  classDef ours stroke:#58a6ff
  classDef theirs stroke:#d29922
```
````
blue: our services · amber: the billing team's

## Asking for a reaction

A graph can be a question. When the answer is a choice among options laid out
as nodes, or a verdict on each step of a plan, draw it and say what you want
back: "open it with `/graph`, select the approach you want and send it", or
"mark what is already done". On the canvas, selecting nodes and sending names
them, and `x` steps a node through `done`, `doing`, `skipped` and `failed`. A
click and a key beats typing the same answer, and it arrives tied to the nodes
it is about.

## Reading back an edit

The user can open any drawing with `/graph`, move nodes, connect them,
rename, mark or remove them, select some, and send it. Your next prompt then
holds a line like ``graph g666666 — renamed `layout` to `layout v2` (parent
g777777)``: the hash of the version they sent, what they changed, and its
parent, the version they opened. The changes are clauses such as
``connected `parse` to `cache` ``, ``removed `import` ``, ``marked `parse`
done`` or ``selected `retry` ``. When the version is new to the
conversation, it follows the line in full, its opening line holding its
`hash=` and `parent=` the version they opened. When
the line says `then edited by hand`, the user also changed the graph in the
prompt box, so the clauses are not the whole of it: read the graph for the
rest. Fetch a version with the `graph` tool when you need the whole of one
you cannot see; a hash names that exact version and no other.

That line is a decision about the work, not a note about the picture. Act on
it: if they connected two steps, that is a dependency they are telling you
about. If they renamed a step, use their name. A mark is a status they are
reporting, and `selected` is what they pointed at when they sent it — the
answer, if you asked them to choose. Confirm what you understood in a
sentence rather than redrawing the graph back at them.

When the line ends `a graph in your plan`, the user rejected your plan to
change that graph. Revise the plan: copy the version they sent into it
unchanged, replacing its parent, so the plan's graph carries the very hash
they sent and they can see their edit is the one in the plan. If you
think the graph should differ from what they sent, say so rather than
changing it. Then bring the prose into line with it (a removed step leaves the
text too, a new edge is a dependency the steps must respect), and present the
plan again. Don't start the work; approving it is theirs.
