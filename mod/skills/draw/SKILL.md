---
name: draw
description: Draw a node graph in the terminal instead of describing one in prose or drawing one by hand. Use before you write any diagram yourself, in ASCII, box-drawing characters or a tree of arrows, and when an answer turns on several things and the relationships between them — a dependency order, a state machine, a request path, a pipeline, a plan whose steps are not a straight line, which modules call which, or when the user asks for a diagram, a graph, a flowchart, or asks how the parts fit together. Also use it to read back an edit the user made to a drawing, and to revise a graph or go back to an earlier version.
---

# Draw a graph

Write a fenced `mermaid` block in your message. The plugin draws it in place
and labels it with its version, `login-flow@1`, which the user can open as an
editable canvas with `/graph`. You call nothing.

Four things make a graph work here; the rest of this page is detail on them:

1. **Draw only when the shape is the answer** — several things and how they
   relate, not a list.
2. **Draw in the message that ends your turn**, with a `title:` on every graph.
3. **Write `parent=` whenever you revise one**, or its history is lost.
4. **Keep each label to a few words.** The sentence goes in a `%%` comment.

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

## Where the graph goes

**In the message that ends your turn, after your last tool call.** Text that
comes before a tool call can come back as a one-line summary in place of what
you wrote, and a graph there is lost to the transcript, to `/graph` and to you
on the next turn. To check something about a graph, check first and draw at
the end.

In plan mode, draw the graph in your reply, not in the plan file: a `mermaid`
block in a plan is shown as source.

## Versions

Graphs you draw have a history. Five words, used the same way everywhere
ligament writes about it:

| Word | Looks like | Means |
|---|---|---|
| **graph** | `login-flow` | one diagram across all its versions, named by the plugin from its first title |
| **version** | `login-flow@4` | the graph as one fence draws it, numbered by the plugin; `@1` is where the graph started |
| **parent** | `parent=login-flow@2` | the version you edited to get this one |
| **title** | `title: Login flow` | the graph's display label, in mermaid's frontmatter |
| **history** | | a version and its parents, back to its `@1` |

This is the graphs' history, kept in the conversation, not the repository's:
never run git for it.

**Give every graph a title,** in mermaid's own frontmatter above `flowchart`.
The plugin names a new graph from its title, so `Login flow` becomes
`login-flow`:

````
```mermaid
---
title: Login flow
---
flowchart LR
  ...
```
````

What you write in the fence's opening line:

| To | Opening line |
|---|---|
| draw a new graph | ```` ```mermaid ```` |
| revise a graph's newest version, its highest number | its name: ```` ```mermaid parent=login-flow ```` |
| revise an older version, or start a variant | that version: ```` ```mermaid parent=login-flow@2 ```` |

- **Never type `version=`.** When your message is stored, the plugin writes
  each version's label into its opening line, and makes its parent exact:
  `version=login-flow@5 parent=login-flow@4`. The version you are drawing has
  no number until it is stored, so don't cite one in prose for it.
- **`parent=` is the version you edited.** Continuing a graph, going back to
  an earlier version and starting a variant are the same act; the new version
  takes the graph's next number either way, so `parent=login-flow@2` after
  `@4` gives `@5`. Only name a graph or version you can see in this
  conversation. A `parent=` that names none is taken out, and the graph is
  stored as a new one.
- **Write `parent=` every time you revise.** A revision without it is cut
  off from its history and stored as a new graph.
- **A parent is the version you edited to get this one:** the same diagram
  with something moved, added or removed. A graph you would draw from scratch
  is a new graph, with no `parent=`, even when it is about the same system or
  shares some of its nodes: a closer look at one part, the next step of a
  process, another view of the same code.
- **Combining two versions:** draw the result with `parent=` the one you
  built on, and say in a sentence which other version it takes from.
- **Draw a new version only when something changed,** and say what moved. To
  show or point at a version still in the conversation, cite its label; don't
  redraw it. On a line of its own, `graph login-flow@3` is drawn in place in a
  message holding no other graph, and the user can always open it with
  `/graph login-flow@3`. A graph drawn again unchanged is the version it already was, not
  a new one.
- **Keep the title from version to version.** Change it only when what the
  graph is about changes; the graph's name stays what it was.

The user revises too. They can open any version with `/graph`, change it and
send it, and it arrives numbered, with `parent=` the version they opened.
Your next version of their work names theirs as its parent. `parent=` with a
graph's name alone takes its newest version, the highest number, theirs or
yours. When the highest number is not the line you are working on (a variant,
or an old version rebuilt), name the exact version you are continuing.

When you cannot see a version in full, or are not sure which one a line of
work ends on, call the `graph` tool. With a label or a graph's name it answers
that version as a fence you can edit from; with no version it lists every
version and its parent.

### After a compaction

A compaction replaces the conversation with a summary. A message from
ligament after the summary carries the versions on:

- **The history:** a row per version, oldest first, each version once, with
  its label, its parent, who made it and what changed from its parent. `by
  the assistant` is a version you drew; `by the user` is one the user drew or
  edited.
- **The drawn versions:** below the history, each version nothing was built
  on yet, and, as room allows, its parent and its graph's `@1`. These can be
  opened and revised, by label or by the graph's name.
- **What is gone:** only a drawn version can be opened. A version listed in
  the history but not drawn, or named as left out for room, is gone. To go
  back to one, say it is gone, rebuild it from what its rows and you know, and
  draw it with `parent=` that version, so the history records it as a rebuild
  of it. A `… N more versions after login-flow@1` row
  stands for versions left out; the drawn versions are still the ones to build
  on.
- **Numbering goes on.** A graph's next version takes the number after every
  one the history counts, drawn or not.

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
  selected one, and a person can edit there. This is where a sentence goes.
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
  sees a graph missing what that line said.
- **A `stateDiagram-v2` is drawn too**, when another skill or habit writes
  one: states, `[*]`, labelled transitions and composite states. Any other
  diagram type is not drawn at all. An edit to one made on the canvas comes
  back as a state diagram.

## Labels are labels, not sentences

**Two or three words, about eighteen characters.** A longer label is wrapped
onto more lines, and a node of five lines beside one of one is hard to read.
A step as you would write it in prose runs to a full line, and four of those
is a graph 441 columns wide — measured, not guessed. Put the short form in the
node and the long form in a `%%` comment.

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
`parent=` the graph's name, as the work moves.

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
- **Style it as mermaid is styled.** `fill`, `stroke` and `color` on a
  `classDef` or a `style` mean what they mean there. Text is kept readable
  for you: a colour that cannot be read where it lands is replaced by one
  that can, so a class never makes a node unreadable.
- **You do not know the background**, dark or light. A node with a `fill`
  brings its own and looks the same on both; give it a `color` that reads on
  that fill. A class with a `stroke` alone sits on the reader's background, so
  use a mid-tone that holds up on both, such as green `#3fb950`, amber
  `#d29922`, red `#f85149`, blue `#58a6ff`, purple `#bc8cff`, grey `#8b949e`.
- **A group takes a colour on its frame.** Links run through a subgraph, so
  it has no fill; `style id stroke:#58a6ff` colours its border.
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
as nodes, or which steps of a plan something is true of, draw it and say what
you want back: "open it with `/graph`, select the approach you want and send
it", or "select what is already done". On the canvas, selecting nodes and
sending names them. A click and a key beats typing the same answer, and it
arrives tied to the nodes it is about.

## Reading back an edit

The user can open any drawing with `/graph`, move nodes, connect them,
rename or remove them, select some, and send it. Your next prompt then
holds a line like ``graph login-flow@6 — renamed `layout` to `layout v2`
(parent login-flow@4)``: the version they sent, what they changed, and its
parent, the version they opened. The changes are clauses such as
``connected `parse` to `cache` ``, ``removed `import` `` or
``selected `retry` ``. When the version is new to the
conversation, it follows the line in full, its opening line holding its
`version=` and `parent=`. When the line says `then edited by hand`, the user
also changed the graph in the prompt box, so the clauses are not the whole of
it: read the graph for the rest. Fetch a version you cannot see the whole of
with the `graph` tool, as under *Versions*; a label names that exact version.

That line is a decision about the work, not a note about the picture. Act on
it: if they connected two steps, that is a dependency they are telling you
about. If they renamed a step, use their name. `selected` is what they
pointed at when they sent it — the answer, if you asked them to choose. Confirm what you understood in a
sentence rather than redrawing the graph back at them.
