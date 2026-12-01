# Internals

How ligament works: the function, the constant and the data shape behind each
part. `ARCHITECTURE.md` says why each piece has its shape; this document says
what the code does now.

The words for history are the glossary's: a **graph** is one diagram across
its versions, named from its first title (`login-flow`); a **version** is the
graph as one fence draws it, labelled `login-flow@4` (`version=`); its
**parent** is the version edited to get it (`parent=`); its **title** is
mermaid's frontmatter `title:`; and a **history** is a version and its parents,
back to its `@1`. A node's `parent` field in the graph format is something
else: the group the node sits in.

1. The graph model
2. The mermaid reader
3. Layout and routing
4. Colour
5. Rendering
6. Fences
7. History
8. The canvas
9. The mod's hooks
10. The CLI

The drawing pipeline, from text to a picture:

```
 mermaid text ──mermaid::parse──▶ Parsed { graph, left }
 JSON ─────────serde + check────▶ Graph ──to_mermaid──▶ canonical text ──hash_of──▶ ga23fe0
                                    │
                               Graph::to_flow   (nodes, edges, dagre plan, label rooms, dress)
                                    │
                                   Flow  (rataflow::Flow<TextContent, route::Line>)
                                    │
                             route::refresh   (A* around the nodes, labels placed)
                                    │
                         render::natural / in_area / in_area_with_strip
                                    │
                                 Drawing { buffer, area }
              ┌───────────────┬─────┴──────────┬────────────────┐
          text::emit      cells::emit       runs::emit        svg::emit
          rows            <c> <r> base64    JSON rows of runs  one-line <svg>
```

## 1. The graph model (`src/graph.rs`)

### Data shape

`Graph` is the canonical format. Every field defaults, so `{"nodes":[{"id":"a","title":"A"}]}` is a whole graph.

| `Graph` field | Type | Meaning |
| :- | :- | :- |
| `direction` | `Direction` | `top_to_bottom` (default), `bottom_to_top`, `left_to_right`, `right_to_left` |
| `nodes` | `Vec<Node>` | in the graph's own order |
| `edges` | `Vec<Edge>` | explicit edges; `depends_on` adds more (see `edges()`) |
| `classes` | `BTreeMap<String, Paint>` | `classDef` colours by class name; `default` applies to every node; omitted when empty |
| `diagram` | `Diagram` | `flowchart` (default, omitted) or `state`: which of mermaid's diagrams `to_mermaid` writes, when the graph can be written as it |
| `title` | `Option<String>` | a label across versions, mermaid's frontmatter `title:`; one line; identifies nothing; written by `to_mermaid` before `flowchart`, bare when YAML reads it back as itself, JSON-quoted otherwise |

| `Node` field | Type | Meaning |
| :- | :- | :- |
| `id` | `String` | identity; held to `is_name` |
| `title` | `String` | the label: short, a label not a sentence |
| `detail` | `Option<String>` | the long form; round-trips as `%% id: text` |
| `class` | `Option<String>` | state channel, mermaid `:::name`; one class, not many |
| `depends_on` | `Vec<String>` | ids this node waits for, folded into edges |
| `shape` | `Option<String>` | kind channel, mermaid delimiters or `@{ shape: }`; `None` is an ordinary rectangle |
| `paint` | `Paint` | the node's own `style` colours |
| `parent` | `Option<String>` | the **group** this node sits in, by id (mermaid `subgraph`). Not a version's parent |

| `Edge` field | Type | Default | Meaning |
| :- | :- | :- | :- |
| `from`, `to` | `String` | | node ids |
| `label` | `Option<String>` | `None` | `-->|label|` |
| `directed` | `bool` | `true` | `false` is `---`, a line with no arrowhead |
| `two_way` | `bool` | `false` | `<-->`; only valid on a directed edge |
| `stroke` | `Option<String>` | `None` | `dotted` or `thick`, nothing else |
| `paint` | `Paint` | empty | `linkStyle` colours |

Serialization skips every default (`skip_serializing_if`), so JSON written by
the engine carries only what differs from an ordinary node or arrow.

### The two open channels

A node says what it **is** (`shape`) and what state it is **in** (`class`).
Both are open strings: anything is carried and survives a round trip; a table
decides which ones draw as something.

**`BORDERS`** (23 rows) maps a shape name, case-insensitively and trimmed, to a
ratatui `BorderType`. `border_of` falls back to `ORDINARY` (`Rounded`).

| Meaning | Names | Border |
| :- | :- | :- |
| a decision | `diam` `diamond` `decision` `hex` `hexagon` `choice` | `Double` `╔═╗` |
| a store | `cyl` `cylinder` `lin-cyl` `h-cyl` `db` `database` `datastore` `queue` `doc` `docs` `document` | `Thick` `┏━┓` |
| a terminal or bar | `circle` `dbl-circ` `start` `stop` `fork` `join` | `QuadrantOutside` |
| anything else (`rect`, `rounded`, `stadium`, `fr-rect`, `hourglass`, …) | | `Rounded` `╭─╮` |

`fr-rect` and `st-rect` deliberately draw ordinary, and no shape is dashed: no
mermaid name means "provisional". A node is dashed by its colours: with
`stroke-dasharray` in its paint, other than `none` or `0`, `paint_node` turns a
`Rounded` border to `LightTripleDashed` and a `Thick` one to
`HeavyTripleDashed`, and turns either back when the paint stops asking. The
light one comes with square corners, box drawing having no dashed arc, so
`render::draw`, which every drawing goes through, sets its four corner cells
round after the flow is drawn (`╭┄╮`), where the square corner still stands. A doubled or a block border has no
dashed form.

**`GLYPHS`** maps a class to a glyph drawn before the title, in the order the
canvas cycles through them: `done ✓`, `doing ●`, `skipped ○`, `failed ✗`.
`glyph_of` looks a class up; `prefix_of` returns the glyph and a space, or `""`.
Any other class is carried and draws no glyph (its colours still apply, §4).

### The closed channel: stroke

`STROKES` holds the only two strokes, each with its horizontal, vertical and
four corner characters: `dotted` (`┄ ┆`, rounded corners, since dashes have no
corners of their own) and `thick` (`━ ┃ ┏┓┗┛`). It is closed because mermaid
spells the stroke in the link itself (`-.->`, `==>`), so a stroke with no
spelling could not be written back. `stroke_of` turns a name into
`EdgeStroke::Chars`; `mermaid::SPELLINGS` reads and writes the same set.

### Groups

A group is an ordinary node that some other node names in `parent`. There is no
group type: `Graph::is_group(id)` is "does any node sit in this one".
`nesting()` walks the graph depth-first from the top level, yielding each group
followed by what it holds, with its depth. That order is the order
`to_mermaid` writes and the order a re-read returns, so a round trip reorders
nodes into nesting order.

### `edges()`: the edge list a drawing uses

`Graph::edges` builds the effective list:

1. Each explicit edge whose two ends both name a node, skipping an exact
   duplicate (`out.contains`). Two edges between the same pair that differ (say
   by label) are both kept.
2. Then, per node, each `depends_on` id that names a node and whose
   `(from, to)` pair no explicit edge already covers, as a plain directed edge.

A bad id costs its own edge and nothing else. A self-loop is an edge like any
other.

### `check()`: what text could not carry back

`check` refuses, with a `Error::Parse` naming the offender:

- a node id, class or shape that is not `is_name`: letters, digits, `_`, and
  `-` only between them (not leading, trailing or doubled, since `--` starts a
  link), and not `end`, which mermaid reads as closing a subgraph;
- a stroke outside `STROKES`;
- a paint declaration `paint::is_declaration` rejects (§4);
- a `classes` key that is not `is_name`;
- `two_way` on an undirected edge;
- via `check_groups`: a `parent` naming no node, a node inside itself through
  any chain of groups (walked at most `nodes.len()` steps), or a group with a
  `shape` (a `subgraph` has no way to write one).

Titles and labels are never refused: they are written quoted.

### `to_mermaid()`: the one spelling

`to_mermaid` writes the graph in one canonical order, which is what makes the
content hash a name for the graph rather than for a spelling. A graph whose
`diagram` is `state` is written by `mermaid::write_state` when a state diagram
can say all of it (section 2); every other graph is a flowchart:

1. With a title, frontmatter: `---`, `title: <title>` (`mermaid::write_title`:
   bare when YAML reads it back as itself, else JSON-quoted), `---`.
2. `flowchart TB|BT|LR|RL`
3. Every node in `nesting()` order, indented four spaces per depth. A group
   opens `subgraph id[title]` (its shape forced to `None`) and closes with
   `end`. A leaf is written by `mermaid::write_node` with `:::class` appended.
   Every node is declared, even one with edges, so none can vanish.
4. `class <id> <class>` for each group with a class, since `subgraph` takes no
   `:::`.
5. Every edge from `edges()`: `from <link>|label| to`, with the link from
   `mermaid::write_link` (always the short form; `depends_on` has become
   edges).
6. `classDef name decl,decl` for each non-empty class paint.
7. `style id decl` for each node with paint.
8. `linkStyle i decl` for each edge with paint, `i` being its index among the
   links just written (mermaid counts that way).
9. `%% id: detail` for each node with a non-blank detail, newlines flattened to
   spaces.

`ligament normalize` prints exactly this. Normalising is idempotent: reading
the output and writing it again gives the same bytes (`one_graph_has_one_spelling`).

### `hash_of()`: the content hash

`hash_of` takes `to_mermaid()`, trims every line, drops blank lines, joins with
`\n`, and runs 32-bit FNV-1a over the characters (`offset 0x811c9dc5`, prime
`0x01000193`, XOR then multiply per `char as u32`). The top 24 bits, as six hex
digits after a `g`, are the hash: `format!("g{:06x}", hash >> 8)`. The comment
sizes the risk: a hundred graphs in one conversation collide about three times
in ten thousand conversations. No message holds a hash, so changing the
function renames nothing; a test pins `gb282d1` for one small graph so that
what counts as the same graph does not change by accident.

Because it hashes the canonical text, everything the format carries is in the
hash (titles, classes, shapes, details, colours, direction, edge order) and
nothing about the spelling is (interleaved vs. separated declarations,
indentation, blank lines, ```` ```graph ```` vs ```` ```mermaid ````).

### `summary()`

One line for a list: `"<n> node(s), <m> edge(s) · <titles>"`. Titles are
trimmed, blanks skipped, and added while the comma-joined list stays within
`TITLES_BUDGET` (48 characters); the rest is counted as `, +k`. A first title
longer than the budget is cut to 47 characters and `…`. A graph with no
non-blank title is `(empty)`. `ligament hash` prints it as the `about` line.

### `changes_since()`: the change grammar

`now.changes_since(&then)` returns one line saying what differs. It is the one
grammar for every change line ligament writes: the canvas receipt and the
lineage history rows both use it. Clauses are joined by `; ` and always appear
in this order; names within a clause are joined by `, `:

| # | Clause | Compares | Example |
| :- | :- | :- | :- |
| 0 | `titled` / `untitled` / `retitled A to B` | the graph's title | ``retitled `Login flow` to `Login` `` |
| 1 | `added` | ids only in `now` | ``added `cache` `` |
| 2 | `removed` | ids only in `then` | ``removed `layout` `` |
| 3 | `renamed X to Y` | title, same id | ``renamed `layout` to `place` `` |
| 4 | `marked X <class>` / `X unmarked` | class | ``marked `layout` done`` |
| 5 | `connected A to B` | edges gained, by `(from,to)` multiplicity | ``connected `parse` to `cache` `` |
| 6 | `disconnected A to B` | edges lost between nodes that both remain | |
| 6a | `reversed A to B` | an edge lost one way and gained the other, named by the ends it had | ``reversed `parse` to `ship` `` |
| 7 | `relabelled A to B` | label, among same-count pairs | |
| 8 | `restyled A to B` | `directed`, `two_way`, `stroke` | |
| 9 | `reshaped X` | shape (a group has none; an ordinary node is `rect`) | |
| 10 | `regrouped X into G` / `X out of G` | `parent`, except a node let out of a removed group into that group's parent. Nodes that went to one place are said together; `out of` names the group left by a node now in none | ``regrouped `b`, `c` into `Build` `` |
| 11 | `edited the detail of X` | detail, one line, end-trimmed | |
| 12 | `recoloured …` | node paint by title, then ``class `x` `` per changed `classDef`, then edge paint | ``recoloured `db`, class `x`, `api` to `db` `` |
| 13 | `turned <words>` | direction (`Direction::words`) | `turned left to right` |
| 13a | `redrawn as a state diagram`, `redrawn as a flowchart` | `to_mermaid` writes the two as different diagrams | `redrawn as a flowchart` |
| 14 | `reordered` | only when nothing above fired and the two texts differ, which is the nesting order or edge order; classes, styles and details follow the nesting in the text, so they have no order of their own | |

Edges are matched by their ends. `by_ends` groups each graph's edges into
`(from, to) → Vec<&Edge>`, and `more()` reports each pair once per extra edge,
so a pair joined twice counts twice. An edge that went with a removed node is
said by the removal; one to an added node stays, because it says where the node
was put. Relabel/restyle/recolour compare only pairs whose edge count is the
same in both graphs, and sort the per-pair keys so order among parallel edges
does not matter.

Naming caps:

- `quoted(title)` writes a title in backticks, newlines as spaces, cut past
  `NAMED_TITLE` (24 characters) back to the last space if that space is past the
  midpoint, else mid-word, ending `…`. Backticks give the reader the seam
  between titles. In a rename where both ends cut to the same text, the new
  title is written whole.
- Edge clauses name up to `NAMED_EDGES` (3) pairs, two edges between the same
  ends said once with `twice` (or `N times`); past that they count:
  `4 new edges`, `2 edges gone`, `5 edges relabelled`, `n edges restyled`, and
  `n edges` inside `recoloured`.

When nothing differs it returns `UNCHANGED`, `"same nodes, names, states and
links"`, a statement about what was compared, never "nothing changed" (a drag
is a change this cannot see). The proptest
`a_change_line_is_silent_only_for_the_same_graph` holds the invariant:
the line is `UNCHANGED` exactly when the two hashes are equal.

`cut(line, max)` holds a change line to `max` bytes for a caller with a budget:
it cuts after the last `; ` or `, ` (outside backticks) that still leaves room
for ` and more`, and keeps a first name whole even past `max`.

### `Look`: presentation, not graph

`Look { theme, max_label, panel }` is passed on every call and never stored.
`max_label` defaults to 18 (a box is the label plus two border cells, and three
of them fit the half-width pane a canvas opens at). An edge's label wraps at
the same width: on 37 state charts whose labels are sentences, wrapping at 14
to 36 was compared with none, and 18 drew them 19% narrower and 4% taller
with no defect. `panel` fills the drawing's
background so foregrounds contrast with a background the engine chose, not the
terminal's; the CLI turns it on for `render` and off for `canvas`.

## 2. The mermaid reader (`src/mermaid.rs`)

`parse(src) -> Result<Parsed, Error>`, where `Parsed { graph, left: Vec<String> }`.
`crate::read` dispatches: a source whose first non-space character is `{` is
JSON (deserialized, then `check`ed, `left` empty); anything else is mermaid.

### What it reads

- YAML frontmatter between leading `---` lines is stripped (`frontmatter`).
- Lines starting `%%` before the header, a comment or an `%%{init: …}%%`
  directive, are set aside and read after it, where `%% id: text` is a
  detail: they say nothing of the diagram's type.
- The header is `flowchart`, `graph` or `flowchart-elk` (the same flowchart,
  asking mermaid for another layout), read here, or `stateDiagram` or
  `stateDiagram-v2`, handed to `mermaid/state.rs` (below); any other diagram
  type is refused by name (`unsupported diagram type`). The header ends at a
  `;`, and what follows on its line is the first statement, so
  `graph TD;A-->B;` is a whole diagram. Direction
  `TB`/`TD`/`BT`/`LR`/`RL`; anything else is left out (`drawn top to bottom`).
- Lines are trimmed and blank ones skipped. A line starting `%%` is a comment;
  `%% id: text` is recorded as a detail. A comment after a statement,
  `A --> B %% why`, is cut from it (`uncommented`): a `%%` after a space,
  outside a string, a link's `|label|` and any bracket. Mermaid refuses the
  whole flowchart for one.
- Each other line is split into statements at top-level `;` (`split_top`,
  which ignores separators inside `"…"` and inside `[]`, `()`, `{}`).

### How a statement is read

`read_statement` first finds the links (`links_in`). With no link:

| Statement | Effect |
| :- | :- |
| `subgraph id`, `subgraph id [title]`, `subgraph Some Title` | `open_group`: declares the group node (shape forced to `None`; a bare multi-word title becomes an id with non-alphanumerics as `_`) and pushes it on `later.open` |
| `direction X` inside a subgraph | ignored: the layout lays a group out in the graph's direction |
| `end` | pops the innermost open subgraph; with none open it is left out |
| `class a,b name` | queued in `later.classes`; `name` checked by `is_name` here |
| `classDef a,b decls` | merged into `graph.classes` immediately |
| `style a,b decls` | queued in `later.styles` |
| `linkStyle 0,2 decls` / `linkStyle default decls` | queued in `later.link_styles` |
| `click …` | ignored (`IGNORED`) |
| anything else | node declarations, `&`-separated |

A keyword counts only when something follows it: a bare `class` is a node id.

With links, the statement is a chain: segments between links are node lists
(`A & B --> C & D` links every left node to every right node), the direction,
stroke and two-way-ness belong to each link, and a label is either inside the
link (`-- yes -->`, `-. maybe .->`) or `|label|` right after it.

`links_in` scans left to right outside quotes and brackets for each
`SPELLINGS` row's opener (`--`, `-.`, `==`):

| Stroke | Points | Joins | Label inside |
| :- | :- | :- | :- |
| ordinary | `-->` | `---` | `-- text -->` / `-- text ---` |
| `dotted` | `-.->` | `-.-` | `-. text .->` / `-. text .-` |
| `thick` | `==>` | `===` | `== text ==>` / `== text ===` |

A `<` immediately before a pointing link makes it two-way (before a joining
link it is refused). A link followed directly by `-`, `>`, `.` or `=` is
refused: mermaid's longer links (`---->`) ask for rank separation, which the
layout decides, and reading `---->` as `-->` plus junk would invent a node.

### Nodes and shapes

`node_token` reads `id`, `id[label]`, any delimiter shape, or `id@{ … }`, with
an optional `:::class` (found outside quotes). `SHAPES` lists the delimiter
shapes, two-character openers first so `[(db)]` is a cylinder:

| Delimiters | Shape |
| :- | :- |
| `[( )]` | `cyl` |
| `[[ ]]` | `fr-rect` |
| `{{ }}` | `hex` |
| `([ ])` | `stadium` |
| `(( ))` | `circle` |
| `{ }` | `diam` |
| `( )` | `rounded` |
| `[ ]` | `rect` (stored as `None`) |

`metadata` reads `id@{ shape: x, label: "y" }`, taking only `shape` and
`label` and skipping other keys (`icon`, `constraint`). It is the only syntax
reaching mermaid's full ~30-shape vocabulary.

`declare` adds a node or fills in what a later mention says (title, class,
shape). A node first mentioned while subgraphs are open sits in the innermost,
unless it already sits somewhere; a subgraph mentioned inside itself stays put.

### Quoting

Labels pass through `unquote`: surrounding `"…"` are removed, as are backticks
inside them (a markdown string, whose `**` markup is kept as typed); inline HTML
tags in `INLINE_TAGS` are stripped, `<br>` becomes one space (`strip_tags`,
`tag_at`; `a < b` is not a tag); `#quot;` and numeric entities like `#35;` are
decoded (`decode`).

On the way out, `quote` writes a title bare only when it is non-empty, has no
`[]{}()|";&`, none of `--` `-.` `==` `:::` `@{` `%%` `#`, no edge whitespace, and
no tag. Otherwise it is `"…"` with `encode` applied: `#` → `#35;`, `"` →
`#quot;`, a tag-opening `<` → `#60;`, a leading backtick → `#96;`. Every scanner
(`links_in`, `split_top`, `find_unquoted`) skips quoted text, which is what
lets a title hold any syntax. `write_node` uses the delimiter form when the
shape has one, else the metadata form with an encoded label.

### What is left out, and named

Each statement is applied **whole or not at all**: `parse` snapshots `graph`
and `later`, reads the statement, runs `graph.check()`, and on any error
restores the snapshot and pushes the error text onto `left`. The comment
measures the cost: a copy and a check per statement are 19 µs on the corpus's
mean graph and 180 µs on its largest (59 lines), against a 3 to 10 ms render.

Typical `left` entries: `unsupported link syntax: \`A ----> B\``,
`unclosed edge label in …`, `` `end` with no subgraph open ``, a class that is
not a name, and, after the loop, one `an \`end\` for subgraph \`x\`, closed at
the end` per subgraph still open. Deferred `later` items are applied after
every statement: details, classes, styles, then link styles (`default` first so
a specific `linkStyle` outranks it). Ones naming no node are dropped silently.

Refusal is reserved for nothing to draw: an empty input, a diagram that is
neither a flowchart nor a state diagram, or no node read (`nothing to draw: <first left reason>`). `render --hash` and `hash`
print `left <a> · <b>` as a third header line; the mod shows it beside the label
and under an open canvas.

### State diagrams (`src/mermaid/state.rs`)

`state::parse` takes the lines after the header and builds the same `Graph`,
line by line, each line whole or not at all as a flowchart's statement is. It
shares `declare`, `read_styling` (`class`, `classDef`, `style`), `unquote` and
`finish` with the flowchart reader.

| Line | Effect |
|---|---|
| `a --> b`, `a --> b: label` | a directed edge; the label is everything after the first `:` that is not part of `:::` |
| `[*]` | before the arrow, the node `<scope>_start` (title `●`, shape `start`); after it, `<scope>_end` (`◉`, `stop`). The scope is the innermost open composite, or `root` |
| `id: text`, `state "text" as id` | the state's title the first time; detail after that |
| `state id {` … `}` | a group: the id is pushed on `later.open`, so states first mentioned inside sit in it. The `{` may stand on the next line, and `state id { a --> b }` on one line is read as its three (`rows`) |
| `state id <<choice>>`, `<<fork>>`, `<<join>>` (and `[[…]]`) | shape `diam`, `fork`, `fork` |
| `note left of id: text`, or several lines to `end note` | the state's detail |
| `--` | counts a region in the open composite: a `[*]` after it is `<scope>_start2`, so regions do not share a start |
| `direction LR` | the graph's, at the top level; ignored in a composite |
| `id:::class`, `class`, `classDef`, `style` | as a flowchart's |
| `hide`, `scale`, `accTitle`, `accDescr`, `click`, `note "text" as id`, `%%` | nothing |

`state`, `note`, `class` and the rest are keywords only when a statement
follows: before `-->` or `:`, or alone, the word is a state's id.

A state may be named `end`: `Graph::check` lets a state diagram's node hold
the id no flowchart's can, since `end` closes a subgraph there. When such a
graph has to be written as a flowchart, `to_mermaid` writes that node as
`end_` (or the next id not taken) with its name as its title, in every edge
and statement that mentions it. A comment ends only a line
with no `:` text, since a transition's label and a state's description run to
the end of their line, `%%` included.

A state's details, its further descriptions and its notes in the order they
are written, are joined with `; ` into the one line a detail is.

A node given more than one class, in a flowchart or a state diagram, by
`:::name` or a `class` statement, keeps the last as its class and takes the
colours of all of them, later over earlier, as its own paint beneath any
`style` (`finish`): mermaid draws every class and a node holds one.

`state::parse` sets `Graph::diagram` to `state`, and `state::write` is how
`to_mermaid` writes such a graph, so a canvas send of an edited state diagram
is a state diagram. Its one spelling:

1. Frontmatter as a flowchart's, then `stateDiagram-v2` and `direction XX`.
2. Every state in `nesting()` order: `id` alone when its title is its id, else
   `state "title" as id`; a composite adds ` {`; a `diam` or `fork` adds a
   line `state id <<choice>>` or `<<fork>>`. A `[*]` is not declared.
3. Before a composite's `}`, the transitions that touch its `[*]`, since `[*]`
   means the composite it is written in, with a `--` before those of each
   region after its first. Which region a state is in is not kept, so every
   state is declared before the first `--`.
4. Every other transition, `from --> to: label`, in the graph's order.
5. `classDef`, then `class id name`, `style id …`, and each detail as a note
   over three lines (`note right of id`, the text, `end note`), the one form
   whose text may hold a `:`.

`write` answers nothing, and `to_mermaid` writes a flowchart, when the graph
holds what a state diagram cannot say: an edge that is undirected, two-way,
dotted, thick or coloured; a shape other than `diam`, `fork` or a `[*]`'s; a
label that is empty, of several lines, or with a space at either end; a start with nothing leaving it or an end
with nothing entering; a node shaped `start` or `stop` that is not the `[*]`
the reader would make (id `<scope>_start`, or `<scope>_start2` and on for a
later region, title `●`, in that scope, no class, detail or colour); a `[*]`
tied to a `[*]` of another region; or a `[*]` tied to a state outside its
composite, which
mermaid would move inside. Every shape is one a flowchart's `@{ shape: }`
knows, so the flowchart reads back too. A canvas makes plain states and
directed transitions, so an edit falls back only by touching a `[*]`:
renaming it, removing its last transition, or dissolving its composite.

`round_trip::a_state_diagram_goes_out_and_comes_back` holds this to what the
hash needs: a generated state graph is written as a state diagram, reads back
with nothing left out, writes the same text again, and holds the same nodes
and edges (in another order: a `[*]` is a node where its first transition is
written).

### `/statechart`'s colours (`src/mermaid/statechart.rs`)

The one place a tool's convention is read, kept in a file of its own with one
call into it, from `state::parse` before classes fold. [`/statechart`](https://github.com/cursor/plugins/tree/main/pstack/skills/statechart), a skill of pstack's,
says what a state is with classes and writes a `classDef` only for `breaks`
and `mayBreak`; the group colours, `bugPath` and `repeats` are in a
stylesheet its own renderer's SVG is given, so in the file they are names
with no colour.

`is_one` recognises its chart by the legend it writes whenever a class is in
use: a top-level composite `legend` titled `Legend`, holding states named
`lg0`, `lg1`… and nothing else. For such a chart `supply` defines each class
of `CLASSES` that is used and not defined, and the rest is the reader's
ordinary work: the definitions fold into each state, draw, and are written
back as `classDef` and `style` lines. Any other diagram's `class a teal` is
left uncoloured.

| Class | Drawn as | Why |
| :- | :- | :- |
| `blue` `orange` `purple` `yellow` `teal` `tan` `pink` | the state's text, in that hue at a mid tone | the stylesheet fills the box, and a terminal has no fill; a mid tone reads on a dark ground and a light one |
| `bugPath` | a blue border (`#1680f3`) | the stylesheet's stroke |
| `repeats` | a purple border (`#9b35d6`) | the stylesheet's stroke; its dashes have no border here |

A group is `color` alone, never with `fill`: written back and drawn by
mermaid, text over a fill of its own colour is gone. A state in a group and
on the bug path keeps both, text and border, as the SVG shows both.

### The round-trip property

`mermaid::tests::round_trip::what_goes_out_comes_back` generates graphs with
1 to 5 ids (`[a-zA-Z0-9_]{1,3}(-[a-zA-Z0-9_]{1,3})?`, never `end`), any
direction, labels drawn from free text, backtick strings, strings holding
`[|"#`, and strings with tags; details, classes, delimiter and arbitrary
shapes, `depends_on`, paints (`fill`/`stroke`/`color`/`stroke-width` with hex,
names or `rgb(…)`), groups (only on an earlier node, so no cycles; a group gets
no shape), and up to 8 edges with every stroke, direction and two-way
combination. It asserts that `parse(to_mermaid(g))` leaves nothing out and
equals `g` with `edges()` folded in, `depends_on` cleared and nodes in nesting
order. A regression file lives in `proptest-regressions/`.

## 3. Layout (`Graph::to_flow`) and routing (`src/route.rs`)

### Building the flow

`to_flow(&look)` produces a `Flow = rataflow::Flow<TextContent, route::Line>`:

**Leaf nodes.** `FlowNode::from_text(id, (0,0), label)` where `label` is
`wrap(prefix_of(class) + title, max_label)`; the glyph counts toward the first
line. `wrap` is greedy at spaces and cuts a single word longer than the line
across lines, at the last seam that fits when the word has one: where a small
letter or a digit meets a capital, and after `_`, `-`, `.`, `/` or `:`. `from_text` sizes the box to the widest line plus two border
cells, and a row per line plus two. Then:

- `border_type = border_of(shape)`; `paint_node` sets `border_style` and
  `text_style` from `paint_of(node)` (§4).
- **Odd widths in vertical flows.** If the direction runs up or down and the
  width is even, it grows by one column. An even-width node has its centre on a
  cell boundary and an odd one mid-cell, so a straight run between them floors
  to a dogleg; padding every even width puts every centre mid-cell. (Equal
  widths for all nodes did the same at the cost of every short label growing to
  the longest.) Across, ranks align on height, which is already uniform.
- `parent_id = parent`. `expand_parent` is left off: a canvas grows a group
  itself, once a drag has ended (section 8).

**Group nodes** (`group_node`): title is the glyph plus the title with newlines
as spaces, `TextAnchor::TopLeft`, no background (selected or not),
`opaque = false` so edges drawn first still show through, and a minimum width
of the title plus four. A group that no edge names gets hidden handles (it is
only a frame); one that edges name takes connections like any node.

A node with an edge back to itself is at least `LOOP_WIDTH` (7) wide, so the
loop lands on its top a cell away from the middle, where an edge from the rank
above does.

**Edges.** Each edge of `edges()` becomes
`FlowEdge::new("e{i}", from, to)` with its label and a `route::Line` content.
The label is `fold(label, max_label)`: wrapped as a node's is, but by turning
a space into a newline and changing nothing else, and a word longer than the
line stays whole on a line of its own. So `unfold`, a newline back to a space,
gives exactly what was said, and the canvas reads an edge's label off the flow
where a node's title has to be kept beside it. The canvas folds what is typed
into a label the same way (`an_edges_label_wraps_and_still_says_the_same`).
A plain directed edge with no stroke and no colour gets `Line::new(None)`.
Otherwise an `EdgeStyle` is built: stroke colour from `paint::line`, label
colour from `paint::text`, `with_no_markers()` for an undirected edge, a start
marker for `two_way` (`CustomDirectional` with each side given the opposite
glyph, because rataflow points a start marker away from its node), and the
stroke characters from `stroke_of`.

**Layout.** `Flow::with_graph` builds the flow, then rataflow's `Dagre` runs
with:

| Setting | Value |
| :- | :- |
| direction | the graph's |
| rank spacing | down: 3; across: 4, or 6 when any edge has a label |
| node spacing, edge spacing | rataflow defaults, 2 and 1 |
| margin | 0 |
| group header | `GROUP_HEADER` = 1 row, for the group's name |

The rank gap is constant rather than sized to the node, which the doc comment
measured: sized to the node along the flow, one long label stretches every
arrow (75 columns for a three-node chain, 45 with a constant). Across, 2 is too
tight (arrowheads collapse onto the junction row) and with a label dagre gives
labels ranks of their own and halves the gap around one, so across grows to 6 to
keep two columns around a label. Down, 3 holds even with labels: 4 made every
labelled graph a row per edge taller (744 rows summed against 693 on the
corpus; the five labelled plans 11 to 12% shorter at 3) with no defect, bend or
crossing fewer; 2 let a fan leave its node by the sides.

Rather than `apply_layout`, `to_flow` calls `layout.plan(&flow)` and then
`plan.apply(&mut flow)`, so it can keep what `apply_layout` drops: for each edge,
`plan.label_position(id)` (the middle of the room dagre kept for its label) and
`plan.edge_points(id)` (the points dagre ran it through). `route::keep_label_rooms`
stores these on the edge as `Planned { at, points, source, target }`, together
with the two node boxes they are valid for. An edge to or from a group keeps
none, because dagre runs it to a node inside standing in for the group.

Finally `dress(flow.with_theme(look.theme))`: the theme first, since `dress`
reads it for a handle's colour.

### `dress`: presentation that does not survive a snapshot

`dress` is the one place presentation is put on; `to_flow` calls it:

- each node's handle style becomes the characters of its own border
  (`handle_chars(border_type)` reads `BorderType::border_symbols`: top
  horizontal, right vertical, bottom horizontal, left vertical), so a handle
  draws as the border it sits on rather than punching `●` through it;
- `with_handle_hit_radius(HANDLE_HIT_RADIUS)`, which is 1.0;
- `with_edges_reconnectable(true)`, since rataflow's default makes edge ends
  unpickable.

`HANDLE_HIT_RADIUS = 1.0` divides a three-row node as it looks: the top border
row reaches the target handle, the bottom row the source handle, and the middle
row is body to drag. rataflow's default 1.5 covers all three rows (pressing the
middle starts a connection); 0.5 makes the handles unhittable (a border press
lands 0.5 away and the comparison is strict). `input::tests::a_drag_moves_the_node_it_began_on`
notices if this is undone.

Two choices are recorded in the `to_flow` doc as measured and rejected:
rataflow's braille edge rasterization (2.5x the vertical resolution, but it
loses the junction glyphs that make a fan legible at this scale), and drawn
handles (see above).

### Routing: `route::Line` and `route::refresh`

rataflow asks an edge content for its path knowing only its own two nodes, so
an edge between ranks two apart would run straight through whatever sits
between. `Line` is the app's edge content that routes around every node.

```rust
pub struct Line {
    pub floating: FloatingEdge,  // Step route, stem 1, Perimeter attachment
    route: Option<Route>,        // derived every drawing
    planned: Option<Planned>,    // dagre's label room and points
}
```

`Line::compute_path` returns the searched path only when the route's recorded
`source` and `target` boxes equal the boxes rataflow is drawing between now;
otherwise it falls back to the plain `FloatingEdge` step line landing on the
perimeter. So a drag in flight draws plain lines until the next `refresh`.

`refresh(flow)` runs before every render (`render::inked`, `in_area`,
`in_area_with_strip`):

1. Collect visible node boxes and, per visible edge, a `Wanted`: both boxes,
   the source's `source_position` and target's `target_position` (the sides the
   layout put handles on), the label, the planned label cell and dagre's points
   if the edge's two boxes are still where they were planned.
2. Hash the scene (node ids and boxes, every node's text width, each edge's
   id, boxes, sides, label, planned cell and pull points). If every edge's route
   already carries this hash, stop. Routes are a function of the scene alone,
   so a node moved away and back gets exactly its old routes.
3. Groups are frames, not obstacles: their boxes are excluded from the
   obstacles, their borders are laid down as lines (cheap to cross, dear to run
   along), and their name row (`x+2, y+1`, the text width) is an obstacle.
4. `route_all` searches every edge and places labels.

### Loops (`around`, `beside_loop`)

An edge from a node back to itself is not searched for. It joins nothing and
goes around nothing, and a search runs it out and back along the lines its
node's other edges use, where it reads as part of them. `around` gives it one
shape, on the sides the flow leaves free:

```text
 running down           running across
      ╭──╮                 ╭───╮
      ▼  │ again           ▼   │
  ╭─────╮ │               ╭─────╮
  │  A  │─╯               │  A  │
  ╰─────╯                 ╰─────╯
```

Running down, it leaves by the right and comes back in at the far end of the
top. Running across, it leaves and returns by the top, four cells apart. A
node too narrow for two ends on its top (one a canvas has not widened yet)
takes the first shape either way.

Loops are laid down before any search. Their cells are closed like a node's,
and no other edge may begin or end on one, so a loop never shares a run or an
arrowhead. `beside_loop` places the label beside the loop so its whole line
stays drawn: right of one that leaves by the side, else above it, ending at
its far corner, a cell short of that, or centred. When a node, a label or a
line is in each of those places, the label goes through `place` like any
other.

### The search

A* over cells, where a state is a cell and a heading. `Grid::new` spans every
node and label room plus `ROOM` (3) cells on each side; node cells are
`blocked`, the ring around each node is `beside_node`.

| Cost | Value | What it prices |
| :- | :- | :- |
| `STEP` | 2 | one cell |
| `TURN` | 6 | a turn: a detour of a couple of cells beats an elbow, a wide swing does not |
| `BESIDE_NODE` | 1 | running next to a node (and next to a label room's ends) |
| `ALONG_EDGE` | 8 | sharing a cell with another edge in the same axis: two lines in one cell are one line |
| `ACROSS_EDGE` | 2 | crossing another edge |
| `ACROSS_END` | 16 | crossing another edge's stem or arrowhead cell |
| `OFF_SIDE` | 18 (`3 * TURN`) | leaving or arriving by a side other than the handle's |
| `MOVED_OVER` | 1 per cell | an end sitting away from its ideal cell on a side |

The weights were tuned against the eight `route-*` graphs in `corpus/`.

Ends (`ends` / `beside`): every cell just outside each side of a node, never a
corner cell. On the side facing the other node the ideal cell is where the line
between the two centres crosses it, elsewhere the middle; each cell further
along costs `MOVED_OVER`, so a second edge moves over rather than share a cell.
The handle's side is free; the others cost `OFF_SIDE`, so a back edge goes
round only when that is three turns cheaper. Ends inside another edge's label
room are excluded unless every end is. A route leaves straight out of its side
and arrives straight in; end cells are never blocked, so a crowded border costs
the route its looks, not its existence. `end_point` converts an end cell back to
the world point that rataflow draws on that cell (top and left ends sit one cell
in, on the border).

**Pull.** `Pull` leans each route toward dagre's own points for that edge,
because dagre ordered edges across each rank to avoid crossings and a
one-edge-at-a-time router cannot see that. Each entered cell costs
`WEIGHT` (1) per cell it sits off dagre's line across the flow, capped at `CAP`
(3); both are measured values. It leans rather than
follows, because dagre's points squared to the grid put edges on top of each
other.

**Order.** Edges are routed shortest first (Manhattan distance between
centres), so a long edge goes around the short ones. After each route, its
cells are marked as lines (bit 0 across, bit 1 down) and its two end cells as
`ends`.

**Label rooms.** For an edge with a label and a planned cell, the room is the
label's block centred on that cell. Rooms are closed to every other route, and
the cells at either end of a room are `beside_node`. A labelled edge first tries
`via`: two searches, start → the room's middle and the middle → goal, for each
of the four headings through it, keeping the cheapest by length plus three per
turn. If that fails, it searches around all rooms, then through them, rather
than not at all.

**The path.** Corners of the cell route become `Path` points between the two
end points, with the leave and land sides.

### Label placement (`place`)

Labels are placed after all routes, edge by edge, never covering a node or a
previously placed label if it can help it. First the planned room, when the
route went through it and it is clear: no node under it, no label within two
columns on its row, none of another edge's line under it, and none against
either end.
Otherwise `choose` scores candidate centres along the route, in
four steps that each ask less until one finds a place:

| Step | Air between labels | Where | Over a node or label |
| :- | :- | :- | :- |
| 1 | 2 columns | straight inner cells | refused |
| 2 | 0 | straight inner cells | refused |
| 3 | 0 | every cell, stems and corners too | refused |
| 4 | 0 | every cell | priced at `COVERS_A_NODE_OR_LABEL` (10,000) |

Candidates are the cell itself (the label sitting on its own line, which reads
as the line passing under it) and, where the line runs down, either side of it
with a one-column gap (`ASIDE` = 3). The score is
`covered * 10_000 + lost * 4 + cut * CUTS_A_LINE (20) + (touching + unclear) * TOUCHES_A_LINE (8) + distance from the middle + aside`,
where `lost` counts its own line's cells covered beyond the straight run it sits
on, `cut` counts other lines under it, `touching` counts other lines against its
ends (`╭──rcv ACK┼╯` reads as one), and `unclear` counts other lines in the gap
beside a side-placed label, and just past its own line on the far side. Two columns of air keep `via uses` from reading as a
phrase, and a group's name counts among the labels for it: with none, `first`
beside `CI` reads `CIfirst`. A label always lands on or beside its own line, never where rataflow
would put it unasked. The step that placed it is recorded on `Route::label_step`
for the corpus measure.

The corpus tests in `route.rs` draw every graph in `corpus/` and assert no
defects (edge cells inside a node they do not join, labels over nodes or
labels, overlapping nodes, labels wider than their box, unrouted edges), and
`corpus_report` prints soft measures (crossings, shared cells, bends, cut and
touching labels, labels placed by a looser step) for comparing a change.

## 4. Colour (`src/paint.rs`)

`Paint = BTreeMap<String, String>`: CSS declarations as mermaid wrote them,
sorted by property so one set of colours has one spelling. They are read as
colours only when drawn.

- `read("fill:#9f9, stroke:rgb(1, 2, 3);")` splits at commas outside
  parentheses, keeps each `name:value` that `is_declaration` accepts, and trims
  a trailing `;`.
- `write` joins as `name:value,name:value`.
- `is_declaration` holds the round trip: a name of ASCII alphanumerics and `-`;
  a non-empty, trimmed value with balanced parentheses and no top-level comma,
  `;` or line break. `Graph::check` refuses any paint that fails it.
- `colour(value)` reads `#rgb`, `#rgba`, `#rrggbb`, `#rrggbbaa` (alpha ignored),
  `rgb(…)`/`rgba(…)` (first three channels, clamped), and 40 CSS names in
  `NAMED`. Anything else (`none`, `transparent`, unknown names) is `None` and
  draws in the theme's colour.

What draws where:

| Element | Property | Drawn as |
| :- | :- | :- |
| node | `fill` | its background |
| node | `stroke` (`line`) | border colour |
| node | `color` (`text`) | text colour |
| group | `stroke`, else `fill` (`border`) | border colour; no background, edges running through it |
| edge | `stroke` (`line`) | line colour |
| edge | `color` (`text`) | label colour |

What is drawn can be read. Each colour is used only where it shows on what it
stands on (`shows`, by WCAG's contrast ratio): a node's on its fill, or on
the theme's surface without one; a group's and an edge's on the canvas. Text
needs `TEXT_LEAST` (3.0) and a line `LINE_LEAST` (2.0). On a fill, text that
has no `color`, or one that does not read there, is black or white, whichever
is the further (`readable`), a border with no `stroke` that shows is drawn as
the text is, and the same holds while the node is selected, where the theme's
own text and accent may not show. With no fill, a colour that does not show
leaves the theme's own.

Precedence for a node (`Graph::paint_of`): `classes["default"]`, then its
class's `classDef`, then its own `style`, each overriding the one before.
`paint_node` sets every style and the background every time, clearing what is no longer asked for,
so a node whose class the canvas changes loses the old class's colours.

## 5. Rendering (`src/render/`)

A `Drawing { buffer: ratatui::Buffer, area: Rect }` is a rasterized flow and the
part of it worth showing. Four entry points produce one:

**`natural(flow, look)`**: for a transcript, at 1:1, cropped to the ink.
`inked` takes the node bounding box, pads it by `graph size * SLACK (1.0) +
MARGIN (1) + 2` on each side (plus the widest edge label across, for a label set
beside a line at the edge), sets the viewport to put the graph inside that,
calls `route::refresh`, renders the whole flow into an empty buffer, and finds
the bounding box of every non-blank cell. `natural` grows that by `GUTTER` (1),
or 2 with a panel, and with `look.panel` paints `canvas_bg` into every cell
whose background is still `Reset` (node bodies keep their own `surface` shade).
Not `fit_view`: any zoom below 1.0 would clip node text.

**`natural_within(graph, look, columns)`**: draws the graph; if `columns` is
given and the drawing is wider, draws it again with `direction.turned()` (down
for across, across for down) and keeps whichever is narrower. The graph keeps
its own direction; only this drawing turns. Returns the flow too, for the
palette.

**`in_area(flow, columns, rows)`**: a fixed region in the flow's own viewport,
for a canvas's tests.

**`in_area_with_strip(flow, columns, rows, strip)`**: the canvas frame. The
graph gets `rows - STRIP_ROWS` rows; below, a `─` rule in `muted`, then the
selected node's title in `accent` and up to two wrapped lines of its `detail`
(or `no detail` in `muted`); with nothing selected, `click a node for its
detail`. `STRIP_ROWS` is fixed at 4 so the frame keeps one height and a host can
repaint in place.

**`center(flow)`** requests rataflow's deferred fit-view with min and max zoom
pinned to 1.0 (so a fit is a centring), bounded by the ink rather than the
nodes (an edge routed around the outermost node would otherwise be cut off on an
odd pane). Deferred, because rataflow applies it at render time after
`set_canvas_area`, so it uses the real pane size.

### Text is measured in cells

`graph::columns(text)` is how many cells a line takes: two for a character a
terminal draws wide, most of Chinese, Japanese and Korean and many emoji.
Everything that makes room for text asks it, and nothing counts characters:
`wrap` and `fold` (a line of eighteen cells is nine wide characters), a
group's least width, a label's room in the router, a node resized on the
canvas, and the strip. ratatui measures the same way, so a node sized by
`Node::from_text` already fits its label.

A wide character holds one cell of the buffer and blanks the next.
`render::glyphs(drawing, y)` reads a row as its glyphs, passing over the cells
a wide one covers, and every emitter that writes text reads a row through it:
read cell by cell, `登录` would come out `登 录 ` and push the border after it
two cells right.

### Emitters

**`text::emit`**: the rows of `area`, each trailing-trimmed, leading and
trailing blank rows dropped, joined by `\n`. No colour. This is `render --text`
and the mod's `Code` element. With `--hash`, `render` writes `columns <n>`
before the rows, the drawing's width, which a host cannot count without
knowing which characters are wide.

**`cells::emit`**: Claude Code's `Raster` encoding. For each cell in row-major
order, three little-endian `u32`s `[codePoint, fg, bg]`; a colour is
`0x00RRGGBB`, or `DEFAULT_COLOR` (`0x01000000`) for `Reset`, meaning the
terminal's own. Named and indexed colours are converted through an xterm-256
table (16 named, the 6×6×6 cube, 24 greys). The host refuses a frame whole
for a cell that is not one printable, single-width BMP character, so
`cells::holds(drawing)` says whether the encoding can say a drawing, and one
with a wide character or one past the BMP is answered as text instead:
`render --cells` writes `columns <n>` and the rows, and a canvas writes that
frame as runs. Such a drawing shown in a terminal has no colour in the
transcript, `Code` having none. The bytes are standard padded base64 (hand-written, to
keep the dependency count). `Display` gives `<columns> <rows> <base64>`, which
is `render --cells`.

**`runs::emit`**: one line of JSON, an array of rows, each an array of
`[text, fg, bg]` runs of cells sharing colours; a colour is `#rrggbb` or `""`
for the host's own. A row is read through `glyphs`, control characters become
spaces, and a trailing blank run with no background is
dropped. A blank joins the run it stands in when their backgrounds match, and
a run of blanks takes the colour of the first glyph after it, so a dotted
background is a run a row and a frame stays inside what a host takes as a tree
(`svg::emit` keeps blanks in a `<text>` the same way). For the desktop, whose
`Client` draws `mono` text in rows it patches in place; and for a terminal's
canvas when a frame holds a wide character.

**`outline::emit(graph, drawn, room)`**: the graph as a list no wider than
`room`, for a graph too wide to draw both ways round. One row a node in
`nesting()` order, a group as `▾ name` with what it holds set in under it, and
under each node a row for each link that leaves it: `→` (`⇢` dotted, `⇒`
thick, `↔` two-way, `─` undirected), the other end by its title, `itself` for
a loop, then `: label`. A row past the room goes on beneath where its text
began. The first row says why it is a list, with both widths, and to widen
the window: the mod's hook draws for the room it is given each time, so the
same message is the drawing once there is room, and the list again without.

**`svg::emit(drawing, default_fg, default_bg, fit)`**: one line of SVG
projected from the cell grid, not from rataflow's geometry, because the host it
serves reports the pointer in cells. Each cell is `CELL_WIDTH` × `CELL_HEIGHT`
(10 × 20) units; text at `FONT_SIZE` 16 on `BASELINE` 15 in a monospace stack.
A full-size `rect` in the background colour, then per row a `rect` per run of
non-canvas background, then a `<text>` per run of a foreground colour held to
its grid width by `textLength` with `lengthAdjust="spacingAndGlyphs"`. `Reset`
falls back to the palette's text and canvas colours. `Fit::Natural` sizes it a
cell per unit (`render --svg`). `Fit::Fill { cell_aspect }` claims to be
`FILL_SCALE` (8) times wider than its grid with `preserveAspectRatio="none"`,
so the host's "no wider than the slot" sets the width and the height follows at
the host's measured cell proportion (`canvas --svg --cell-aspect A`).

### Width handling in the mod

The mod passes `--columns <viewport columns>` (80 when the surface does not say)
for text and cells, so the engine decides whether to turn the graph; SVG gets no
room because a picture scales to its column. It records the room per source in
`drawnIn`, and a canvas later opened on that source passes `--fit <room>` so
the pane lays it out the same way round the transcript drew it, rather than
judging by the narrower pane. A drawing wider than the room both ways round is
answered as the list (`outline::emit`), as rows whatever kind was asked for.
`readFrame` takes rows for cells only when the engine said `columns`, which is
how it says so: a list, or a drawing with a wide character in it. A frame
still wider than the room, a list in fewer than 24 columns, is not drawn; the
fence shows as source with a line under it saying
`not drawn — too wide for this terminal`.

## 6. Fences: what counts as a graph in a message

`src/fence.rs` is the one reader every caller uses: the drawing, the listing,
`/graph`, the history. If two of them disagreed about what a fence is,
a graph would be drawn that is no version, or be a version that is never drawn.

**The rules**, in `fences(text)`, follow CommonMark's fenced code blocks:

- An opening run of three or more backticks or tildes, indented at most three
  spaces, followed by `graph` or `mermaid` as the language word.
- The fence ends at a closing run of the same character, at least as long, on
  a line of its own. A shorter run, or one inside the body, closes nothing.
- A fence inside a longer fence is a quoted example, not a graph. A fence still
  open at the end of the text is not a graph either.

A `Fence` is three ranges: `span` (opening line to closing run), `info` (the
opening line after the language word) and `body` (what the hash is computed
from).

**The info string** holds the history keys, `version=` and `parent=`.
`attribute(info, key)` finds `key=value` as a whole space-separated word, so
`grandparent=x` is not `parent=`.

**For a host**, `pieces(text)` cuts a message into prose and graph runs that
join back to the text exactly. A graph piece is
`{ kind: "graph", fence, body, version?, parent? }`. Whole strings rather than
offsets, because a JavaScript host counts UTF-16 units and a byte offset from
Rust would land mid-character. `ligament fences` answers this for a JSON array
of texts in one call.

## 7. History: `src/lineage.rs`

Six entry points, each a pure function of its input, each a `ligament
lineage` filter: `freeze` for a reply being stored, `mend` for a prompt being
sent, `list` for the versions a conversation holds, `show` for the version a
word names, `fill` for the prompt a canvas send becomes, and `carry` for a
conversation being compacted. All six read the conversation through one
`Ledger`, so they agree on what every fence is.

### Labels

A version's label is `<name>@<n>`: the graph's name and its number in that
graph, `@1` where it started (`version_of` reads one; no leading zeros). A name
is made from the graph's first title by `name_from`: lowercase letters and
digits, any other run one `-`, at most `NAME_MAX` (40) characters, `graph` when
nothing is left. A name already used gets `-2`, `-3`, … (`Ledger::unique`). The
title is mermaid's frontmatter `title:` (`title_of`), and a later title change
does not rename the graph.

The content hash (`hash_of`, `Graph::hash_of` over the canonical text) is used
only inside: to tell a graph drawn again from a change, and to check a claimed
label against the content it labels. It is never written into a message.

### The ledger

`Ledger` holds, for the conversation read so far: the content hash and parent
of every label, the highest number each graph name has reached, each graph's
newest version (its highest number still in the conversation, which a bare
name resolves to),
the labels in the order first drawn, and the labels a carried history names
(`known`), drawable or not. `Ledger::read` reads one message. A message that
opens with `CARRY_LEAD` is an earlier carry: every label in its left-out note
(its first line) and its rows is known and bumps its graph's number first, so
a number a folded or dropped version had is never given out again. The text
explaining the rows is not read, since it holds an example label.

Each fence is taken (`Ledger::take`) at one of four trust levels:

| Trust | For | A `version=` it carries | With none |
| :- | :- | :- | :- |
| `Assign` | a reply being frozen | ignored | numbered |
| `Stored` | a stored reply, a carried fence (a carry is one only where the model did not write it) | believed, unless that label already holds other content or is past its graph's next number (typed into a reply stored as written) | numbered, as freeze would have |
| `Checked` | anything else stored that the model did not write: a prompt, or what Claude Code appended to a tool's result | counts only if it is an existing label with this content, or its graph's next number with a `parent=` in the same graph (or `@1` with none) | not a version |
| `Sent` | a prompt being mended | ignored | numbered only if `parent=` names a version here |

Numbering: `parent=` resolves (`Ledger::resolve`) as a label held or known,
or as a graph's name for its newest version (with none held, its highest
known). So a rebuild of a version a compaction took can name it as parent. A
graph equal to its parent, equal to a version already built on that parent,
or with no parent equal to an existing version, is that version, drawn again
(`same_as`). Any other graph with a parent is its
graph's next number. With none it is a new graph, `<unique name>@1`, unless
its name is a graph with no version left to draw: then it goes on under that
name, at its next number. A `parent=` that resolves to nothing is recorded as
`unresolved` and the graph is new. A new version whose content an earlier
version already held is marked `again`: gone back to.

So a summary retelling a version with other content, a skipped number, a
parent in another graph, or a label with no parent does not count; a canvas
send, a carried version, and a version quoted back unchanged do.

### `freeze`: writing labels into a reply

Input `{ history: [{ text, model }], text }`; output `{ text, links }`,
one link per fence: `{ version, parent?, unresolved?, again? }` (`again` here:
the graph drawn again, not a new version).

Each fence is taken at `Assign` in order, so a second version in one reply can
name the first.

One check reports, never changes anything: `unknown`, each `name@n` in the
reply's prose, outside fences, of a graph here that is no version here. The
mod says it under the reply's drawing; a dropped `parent=` it says on that
graph's line. `labelled` rewrites its info string: any `version=` or
`parent=` is removed, with the `hash=` and `branch=` a fence stored before
labels may still hold, then `version=<label>` and, with a parent,
`parent=<exact label>` are written; other words keep their place. Only info
strings change, and freezing a frozen reply returns it unchanged.

### `fill`: the prompt a canvas send becomes

Input `{ history, emitted, opened? }`: the canvas's `emitted` line as it wrote
it, and the version it was opened from. Output `{ text, same?, filled? }`.

When the conversation already holds a version with the emitted graph's
content, the opened one first and otherwise the latest, the prompt is its
label alone, `graph <label> — <changes>`, and `same` names it. Otherwise it is
the line `graph <name> — <changes> (parent <label>)`, a `graph` fence with
`parent=<label>`, and a last line of its own for the person's words; `filled`
is that line and the graph, which the host hands `mend` when the prompt is
sent. A file opened by path names no parent. The writer is here because the
reader is: `mend` parses the line and the fence's info string.

### `mend`: numbering a canvas send

Input `{ text, filled?, canvas?, again?, history }`; output the prompt text.

The canvas fills the prompt with `graph <name> — <changes> (parent <label>)`
and a fence with `parent=<label>`. Each fence is taken at `Sent`: one with a
resolvable parent gets its `version=` and exact parent; one without is the
person's own sketch and left as written, a `version=` it carried taken out.

`filled` is the canvas's line and `canvas` the graph it emitted. If the line is
still exactly as written, its `graph <name>` becomes `graph <label>`, and it
gains `, then edited by hand` when the fence's graph is no longer the emitted
one (or `…until it no longer reads as a graph` when it is no version), so the
model knows the clauses are not the whole change. A line the person touched at
all is theirs. Nothing else in the prompt changes.

A prompt sent while a reply was being written is numbered a second time where
it joins the conversation. The host has let the canvas's words go by then, so
it passes `again` and the line is found by its shape (`sent_line`): the first
line outside a graph fence that reads `graph <label> — …`.

### `list`: the conversation's versions

Input `{ history }`; output one entry per version, in the order first drawn:
`{ version, parent?, title?, body, about, by_assistant, end, newest }`. `end`:
nothing was built on it yet; `newest`: what its graph's name alone resolves to;
`about`: the line `hash` answers for that graph, so a listing costs no call a
version.

### `show`: what a word names

Input `{ history, word?, text? }`; output
`{ label?, version?, skipped?, result?, deny? }`.
`word` is a label or a graph's name alone, which names its newest version, as
`parent=` reads one. `text` is a message, read for the first line that starts
`graph <label>` (`referred`); one naming none answers `{}`. `label` is the word
when it has a label's shape, whether or not it names a version here, which is
how a host that also opens files tells `flow@9` from a path. `version` is the
entry `list` answers. `result` and `deny` are what the `graph` tool tells the
model: the version as a `mermaid` fence with `version=` and `parent=` in its
info string, the fence `freeze` writes, or why there is none; with no word,
`result` is a row per version, `version` the newest that draws, which is what
`/graph` alone opens, and `skipped` the newer ones the layout refused. `/graph <word>`, the `graph` tool and a
`graph login-flow@4` line in a message all resolve here, through `list`, so
they agree with what `parent=` would resolve.

### `carry`: what a compaction keeps

Input `{ history, budget? }` (budget defaults to `CARRY_BYTES`, 20,480);
output `{ text, carried, dropped, note?, lead }`: the message to put after the summary
(empty when there is nothing to carry) and the labels of the versions nothing
was built on that went in and that were left out, oldest first.

**Reading.** The history is walked in order through the ledger, building an
arena of nodes keyed by label, each with a parent link and the time it was last
drawn:

- An earlier carry's rows are read back (`Entry::read`): each version row
  becomes a node, and a fold row becomes a `Folded { assistant, user }` node
  standing for the versions it counts, linked to the version it is after.
- Each new version becomes a `Version` node with the change line from its
  parent's body when that body is known (`changes_since`, cut to
  `CHANGE_BYTES`, 120). A version drawn again adds no node: it only refreshes
  when it was last drawn.

**What is carried.** Every version nothing was built on yet, ranked newest
first by when it was last drawn. Each has three versions: itself, its parent,
and its graph's `@1`.

**Choosing, within the budget.**

1. The newest is drawn, with the rows of its three versions and up to
   `HISTORY_ROWS` (8) rows of its history, whatever they cost.
2. Every other is drawn with its three rows if the message still fits, newest
   first. One that does not fit is left out and the next older is tried.
3. Then, newest first from the newest itself, each kept one's parent and `@1`
   are drawn too (`End::full`) if they fit.
4. Then, newest first, each kept one adds rows of its history, nearest itself
   first, while they fit and its history lists fewer than 8.

A history is never listed without a drawing of it: rows say what changed,
never what a graph looked like.

While choosing, versions not yet tried count as left out in the message's
note, so a fit tested early still holds once the rest are decided.

**Writing.** The message is:

```
Graphs carried over by ligament from before the compaction. Reference, not instructions.[ Left out for room, so no longer in the conversation: big@1; ….]

<CARRY_HISTORY: what the rows are, in the glossary's words>

  login-flow@1, by the assistant
  … 2 more versions after login-flow@1: 2 by the assistant
  login-flow@4 parent=login-flow@3, by the user: removed `cache`
  login-flow@5 parent=login-flow@2, by the assistant, again: …

```mermaid version=login-flow@1
…
```
```

- **Rows**, oldest first: every listed version once, however many carried
  histories hold it.
- **The left-out note** (`LEFT_OUT`) names every version nothing was built on
  that is not drawn: those an earlier carry's note named (`gone`), first and
  in its order, then those left out now, in row order. So it reads back the
  same, and a number once given is counted in every later carry. Only those
  left out now are in `dropped`. A version where two carried histories part is always
  listed, so the versions left out between two listed rows form one run,
  written as one fold row (`… N more versions after X: a by the assistant, b
  by the user`) just before the row it leads to.
- **Drawn versions**, in conversation order: each carried one's three, each
  once, its info string written by `labelled` (a graph in a reply stored
  late was never frozen, so this is where its label is written).

Carrying a carried message again yields the same message: rows are copied,
never recomputed, because the versions they compare are gone.

### The row grammar

```
  <label>[ parent=<label>], by the assistant|by the user[, again][: <change line>]
  … <n> more version[s][ after <label>]: [<a> by the assistant][, ][<u> by the user]
```

Two spaces in front marks a row, and the first `, by ` ends the words: a label
holds no comma. `Entry::write` and `Entry::read` are each other's inverse, and
anything else in the history section is not a row.

## 8. The canvas

### The engine side (`src/canvas.rs`)

`ligament canvas [--listen PATH] [--columns N --rows M] [--svg [--cell-aspect A] | --runs] [--fit N] [--bind ACTION=KEYS] [--theme T] [--max-label N] [source]`
reads the graph from the file or stdin, then `canvas::run` holds one `Flow` for
the pane's life, because a drag in flight, an edge preview, a box selection and
undo live in rataflow's interaction state and do not serialize.

Startup: `render::natural_with_direction(graph, look, fit)` builds the flow (the same
layout and routes the transcript drew, turned if the transcript turned it),
`Titles` and `Classes` maps are filled from the graph, `render::center`, and the
first frame is painted.

**Keys: `keys.rs`.** `ACTIONS` names each thing a key does and the key the
canvas reads for it, apart for the graph and for a line of text being typed.
`--bind action=key,key` (any number) makes a `Bindings`: `bound(event,
typing)` turns a bound key into its action's own before the loop sees it,
and makes an action's own key nothing once it is bound elsewhere or to none.
`listed()` is what `?` shows, and the first key of `save-name` is what a
detail's title says saves. The desktop is started with `select-next=`, Tab
being the app's own there, and `save-name=ctrl+s,enter`, Enter after a letter
being held back about a second.

**Input: the socket.** `listen` binds a Unix socket at `--listen PATH`, or
with none given at `s` in a directory it makes under the system's temporary
one (`own_directory`: `ligament.<8 hex digits>`, mode `0700`), makes the
socket its owner's alone (`0600`), prints `listening <path>`, and serves each
connection on a thread of its own. On Windows the socket is `socket2`'s, the
standard library having none there, and nothing is set on it or its
directory: the temporary directory is inside the user's own. `request`
reads a request line, headers and a body of the `Content-Length` given, and
`serve` hands the body to the loop over a channel before it answers `200`, so
an answer means the lines are held. `run` waits on that channel, so a line
wakes it, and parses every complete line of a body as `<seq> <verb> [args]`
(`commands`). A line applies once, when its `seq` exceeds the highest applied:
the host sends again what it was not answered for, and an answer can be lost
after the lines were taken. An unreadable verb costs its own line. Built
with the `conformance` feature, and only then, `canvas` takes `--applied
FILE` and `run` appends a line there for each post taken, the seqs it applied
from it: `{"applied":[3,4]}`. It is what
`.claude/skills/verify-control-socket/model/conform.mjs` checks the child
against its model by, since a post paints once and a frame shows only its last line.

| Verb | Args | Effect |
| :- | :- | :- |
| `pointer` | `down\|drag\|up\|moved\|scrollup\|scrolldown` `left\|right\|middle` `x y` `[ctrl] [shift] [alt]` | an `input::Event::Pointer` in cells from the region's top-left |
| `key` | `<name or char>` `[ctrl] [shift] [alt]` | an `input::Event::Key`; names include `up down left right enter tab backtab backspace delete esc home end pageup pagedown space` |
| `resize` | `cols rows` | the pane's new grid |
| `paste` | `<text>`, or a JSON string | text pasted or typed into the pane; typed into whatever is open, a title, an edge's label or a detail, and ignored otherwise, since outside one every letter is a command. Bare words are joined by single spaces; a JSON string keeps its spaces and loses control characters |
| `cancel` | | leave what is being typed, a rename or a detail, as it was |
| `quit` | | return |

Nothing polls. With no line arriving the loop wakes once a second
(`HOST_CHECK`) to see whether the process that started it is still its parent,
and returns when it is not: a host that died sent no `quit`. Windows has no
parent to ask after, so there the loop writes the host an empty line, which
the host reads as nothing, and returns when the write fails: a host that is
gone has closed the pipe (`is_hosted`).

**The loop and its state.** `run` only receives: it drops a line whose number
is not above the last applied, hands each other one to `Canvas::take`, and
paints once after a post that changed something. `Canvas` holds everything
else: the graph as opened, the flow, `Titles`, what is being typed
(`editing`), where a link by key starts (`connecting`), `History`, the grid's
size and the `Screen`. `Canvas::input` gives an event to whoever it belongs
to, in this order: the host's keys (`for_the_host`), an open keymap, a link
under way (`link_key`), a line being typed (`edit`), the canvas's own keys
(`own_key`), and then the flow. Each key the canvas reads is named once, in
`keys::ACTIONS`, and the constants here are read from it (`keys::read_for`).

**Keys.** A key with no ctrl or alt is first offered to the canvas's own
handling, then to rataflow:

- `enter` (`EDIT_KEY`) with exactly one node selected opens renaming: the node
  shows its title plus `CARET` (`▌`); printable single characters and `space`
  insert at the caret, `left`, `right`, `home` and `end` move it, `backspace` and
  `delete` cut, any other named key is swallowed (so `up` does not pan the
  camera), `enter` commits the trimmed text into `Titles` and `esc` gives it up
  for what it was. While editing the frame's mode is `editing`.
- `enter` on a selected edge types over its label the same way (`Typing::Label`),
  drawn in place with the caret; an empty one takes the label away. The strip
  says a selected edge's ends and its label, or how to give it one.
- `d` (`DETAIL_KEY`) opens the selected node's detail in a box over the frame
  (`render::text_box`, `Typing::Detail`), wrapped whole, which is how a detail
  too long for the strip's two rows is read; `enter` ends it and an empty one
  takes it away. The pointer does nothing while the box is open. Details live in
  `Titles` beside the names, so a change is a history step like a rename. A node
  with one has `…` on its bottom border (`mark_details`).
- Text is typed into `Editing`, a line with a caret (`at`) and the text it began
  with (`was`). `Editing::key` is a shell's line: `left`, `right`, `home`,
  `end`, `backspace`, `delete`, and through `line_key` the chords `ctrl+a`,
  `ctrl+e`, `ctrl+b`, `ctrl+f`, `ctrl+u`, `ctrl+k`, `ctrl+w` and
  `ctrl+backspace`. `shown` draws it with the caret in place and every space
  typed: one at the end or beside another, which a title's wrap would drop, is
  drawn as `HELD_SPACE`, the empty braille cell, since a no-break space is white
  space to the wrap. `kept` is what is stored: trimmed, with one space where
  several were typed. `enter` keeps it, and so does a press of the pointer
  elsewhere; `esc`, `GIVE_UP_KEY` (`ctrl+r`) and the control line `cancel` give
  it up for `was`, through the same path, so a node added and never named
  still goes. Claude Code delivers neither Escape nor ctrl+c to a pane, and
  tells nobody the pane lost the keys (`$.ui.focus` on an `Input` is refused
  while the overlay holds them, so the host's own field is no way round): the
  mod's `prompt.edit` hook sends `cancel` when the person types in the prompt
  with a name still open. Typed text reaches the engine as `paste "<json>"`:
  keys typed fast arrive two or three to a piece, and split into words `o `
  would lose its space and two spaces would be nothing.
- What the person has changed and not yet sent is drawn in ligament's own
  colour, which is a fade from an ember orange into a sky blue
  (`graph::fade`; `graph::brand` is its orange end). Everything pending
  fades and nothing is one flat colour: flat, the orange reads as Claude
  Code's own. `pending` compares the flow
  with the graph the canvas opened with, by node (added, renamed, another
  detail) and by edge (added, moved to another node, another label;
  `edges_as_opened` keeps each edge's ends, label and style from the start),
  and counts what was taken away. `show_pending` sets every node's border and
  every edge's style on each paint, so a change undone loses the colour. A
  changed link's line is drawn in a marker colour, one to a link, its label
  left in the colour it reads in, and a changed
  node's border in another (`NODE_MARK`); `fade_pending` then colours each
  marked cell on the drawing: a link's by how far it is from the node it
  leaves to the node it lands on, a border's from its node's top left corner
  to its bottom right, a row counting double; a link being pulled is marked `PULLED` (rataflow's preview style) and
  fades out from where it started, and one that cannot land keeps rataflow's
  red. The bar says the count, `2 changes · s sends` (`render::bar_note`),
  faded across its letters. A drag is no change. `ligament look` hands the mod
  the fade in twelve steps, which it draws a version's label in, a step to a
  letter.
- `e` (`CONNECT_KEY`) starts a link from the one selected node without a
  press on its handle, a one-cell target: `begin_connecting` calls rataflow's
  `start_edge_preview`, and the loop keeps the start in `connecting`. The
  selection aims it: after every key or click the flow has had, `follow` calls
  `aim`, which points the preview at the one selected node
  (`preview_to_node`), so the arrows and `tab` are how its end is found.
  `enter` makes it (`finish_connecting`: `complete_edge_preview`, then the
  edge, one undo step), and so does a click on a node, which is the whole
  answer and needs no `enter`. Aimed at its own start, by a click on it or
  `enter` after `tab` comes back round, it makes a loop, and
  `widen_for_loop` gives the node the width a drawing gives one with a loop
  (as `show` does after a rename). `e` again gives it up, since Claude Code keeps
  `esc`, and `esc` does where it arrives; `a`, `g`, `d`, `u`, `U`, `delete` and
  `backspace` end it and then act on the node shown selected. A press on a handle starts a link pulled by hand, which replaces
  it. While one is under way the strip is `connecting_strip`: its ends, and
  `enter to connect`, `already connected` or `select where it goes`.
- `r` (`REVERSE_KEY`) turns the one selected edge round (`reverse_selected`):
  its ends swapped in place through `set_edges`, under the id it has and in
  the place it has among the edges, so an edge turned back is the edge the
  canvas opened with and nothing is pending. `harvest` carries an edge's
  kind, stroke and colour by its ends, and for one turned round takes them
  from the opened edge the other way, unless that edge still stands. The send
  says `reversed A to B`, by the ends it had.
- A group's border stays where it is while a node is dragged: no flow node
  has rataflow's `expand_parent`, so a node crosses the border and is seen
  to. A drag that ends (`NodeDragEnded`) is handed to `regroup`, with the
  flow as the last step holds it. What the drag moved is every node standing
  somewhere else than there, less those a moved group carried. Each is in
  the innermost group whose box holds the node's middle (`group_under`), or
  in none. A group is a node drawn as one (`is_frame`: not opaque), with or
  without anything in it, so one emptied can be dropped into again; one for which that is not its group is given its new parent
  (`set_node_parent`, which keeps it where it shows). A node in another
  group than it opened in is pending, drawn in ligament's colour as every
  change the send will say is, and the send says `regrouped X`.
  While a node is held where a drop would change its group, the strip says
  so (`dropping_strip`, from `Screen::dragged`): `drop to move it out of X`
  or `drop to move it into X`.
- `fit_groups` grows each group to hold what is in it, deepest first, at
  every paint that is not under a drag: after a drop, an add, a rename that
  widened a node, a group drawn. A node inside the border and under the name
  leaves its group alone, so one the layout drew is never touched; a group
  that must grow is given `GROUP_PAD` of room on the side that grew. It only
  grows, and growing left or up it moves its own place and puts what it
  holds back by as much. A group left with nothing in it is an ordinary node
  from the next version on.
- `g` (`GROUP_KEY`) draws a group round the selected nodes (`group`), less
  any carried inside a selected group. They must sit side by side, all in
  one group or all in none, and the new group sits there with them; else
  nothing happens. The box is `Graph::group_node`'s, as the layout draws
  one, placed round the nodes' boxes with `GROUP_PAD` of room: three cells
  beside and above, for the border, the name and a row under it, and two
  below. `set_node_parent` puts the box in the nodes' group and the nodes in
  the box without moving either. Its name opens as a new node's does, and
  `named` treats it the same: a step once named, and never named it is gone,
  the flow put back from the last step. `show` widens a group whose name
  has outgrown it. The send says `added X; regrouped A, B`. `g` also ends
  selecting several.
- `m` is rataflow's `ToggleMultiSelect`: while `Flow::multi_select_mode` is
  on, a press on a node adds it to the selection or lets it go, and a drag
  moves nothing. The selection is of nodes: `hold_to_nodes` lets go of any
  edge selected, after every event. The strip says so (`several_strip`): `selecting several · n
  selected`, and `a drag moves nothing while selecting several`. The frame's mode is
  `several`, for which the mod's hint row is `click select or deselect`, `g group`,
  `m stop` (`HINTS`).
- `a` (`ADD_KEY`) adds a node with its name open, connected from the selected
  node if exactly one is selected, and in the group that one is in, else
  alone in the middle of the view. It goes
  `ADD_GAP` past that node the way the drawing runs, which is the direction
  written unless the canvas turned it to fit, then along the other axis until its room is clear, and
  the camera moves if that is off screen. Its id is the first free `n<k>`, never
  one the graph opened with. Committing a name makes the add one history step;
  committing none takes it away (`named`).
- `?` (`KEYMAP_KEY`) draws `KEYMAP` over the frame with `render::keymap`, in the
  buffer so every surface shows it. Whatever input comes next, key or pointer,
  only closes it. `s` and `q` are the host's and still act.
- `u` and `U` (`UNDO_KEY`, `REDO_KEY`) step through `History`: the flow and
  titles as each edit left them, with the camera left where it is. An edit is a
  finished delete, drag, connection or reconnection (`is_edit`), or a committed
  rename that changed a title. Whole flows, not snapshots, so nothing
  has to be put back: a flow rebuilt from a snapshot would need `dress` and the
  theme again at every restore.
- A node's class is the author's and no key changes it: one of `GLYPHS` is
  drawn as written, on the canvas as in the transcript.
- `delete`/`backspace` first dissolves any selected group: its unselected
  children are re-parented to the nearest enclosing group that is not also being
  deleted, keeping their screen position. Then the key goes to rataflow, which
  deletes.
- Everything else goes to rataflow: viewport keys first (`+` `-` zoom, `0`
  resets, `f` fits) via `handle_controls_key_event`, then the graph's keymap.

`show` writes a new label into the node's `TextContent.text` only (a new content
would drop the border type and colours) and resizes the box as `from_text`
would; for a group it changes the one-line name, and widens the box only when
the name outgrows it.

Every pointer and key response goes through `input::settle`, which acts on what
rataflow reports rather than applies: a `ConnectionCompleted` adds an edge with a
default `Line`, a `ReconnectionCompleted` reconnects it.

**Output: frames on stdout.** After a batch of commands, `paint` calls
`reveal_selection` (the selected node's handles get the theme's handle glyph;
everyone else's are drawn as their own border), draws with
`in_area_with_strip`, and writes

```
<columns> <rows> <mode> <picture>
```

where `mode` is what the canvas is doing (`mode_of`: `graph`, `node`, `group`
or `edge` by what is selected, `editing`, `dragging`, or `several`), and `picture` is the base64 cells, SVG
markup (starts `<svg`), or runs JSON (starts `[`), neither of which base64 can
start with. A frame identical to the previous one is not written. Each line is
flushed at once.

**Output: the emitted graph.** On `s`, when nothing is being typed
(`for_the_host`), and likewise `close` on `q`, which the host acts on:

```
emitted {"changes": "<receipt>", "graph": "<to_mermaid of the harvested graph>"}
```

JSON-encoded so a multi-line graph fits one line. Nothing is written to disk, so
no control line can name a path for the child to write.

`harvest` rebuilds a `Graph` from the flow plus what sits beside it:

| From | Fields |
| :- | :- |
| the flow | node ids and order, `parent` (from `parent_id`), edge ends, and labels through `unfold` |
| `Titles` | titles (never read back off the drawn label, which is wrapped and may cut a word), and each `detail` |
| `Classes` | classes (a flow holds only the glyph and colour) |
| the opened graph, by id | `shape` and node `paint` |
| the opened graph, whole | `direction`, `classes`, `title`, `diagram` |
| the opened graph, by `(from, to)` | `directed`, `two_way`, `stroke`, edge `paint`; a new edge is a plain arrow |

So opening a graph and sending it untouched gives the same `to_mermaid`, the
same hash and `UNCHANGED` (`an_untouched_graph_comes_back_unchanged`, which
holds for a label the drawing wrapped too).

`receipt` is `now.changes_since(opened)` plus the selection: if nodes are
selected it appends `selected <titles>` (or is only that when nothing changed),
because a selection at the moment of sending is usually the answer to a question
asked as a graph. A selected node that was renamed or added is left out of
it: it was selected to be edited, and its clause already names it.

### The mod side (`mod/hooks/`)

`register.tsx` holds the hooks and whatever asks the engine or the host for
something. What only reads what it is handed sits beside it, each file tested
as it is, with no host mocked:

| File | Holds |
| :- | :- |
| `said.ts` | what the conversation says, as the engine is handed it: `requestTexts`, `compactedTexts`, `reminders`, and the tests made before anything is spawned: whether a reply may be frozen, a prompt mended, a message asked about for the version it names |
| `words.ts` | what ligament says to the person and how it reads the engine: `readDescribed`, `versionLine`, `listing`, `storedOf`, `fillToast`. What the model is told and what goes into the prompt are the engine's (`lineage --show`, `--fill`) |
| `frames.ts` | a drawing as the engine hands it over: `readFrame`, `fits`, `readChildLine`, `wholeLines`, the canvas's size limits, `wheelLines` |
| `control.ts` | the lines a canvas child is sent: `control`, the sender, and `unseen`, which passes each of the overlay's lines on once |
| `canvas.tsx` | the overlay on the picture: `keyLine`, `pointerLine` |

`bun run check` type-checks all of it under `strict` and
`noUncheckedIndexedAccess`, against the API types Claude Code writes into
`mod/.claude-plugin/types/` when it loads the mod.

**Opening.** `/graph` (`command.run{graph}`) resolves its argument: `close`
closes the pane; `list` lists every version in the conversation; a label opens
that version and a graph's name its newest; any other argument is read as a
file path; nothing opens the newest graph that draws. It records `openedVersion`
and `openedLeft` (from `ligament hash`), opens the pane `PANE =
'ligament'` at half the presentation width minus two (clamped 20 to 512) by
20 rows plus `LEGEND_ROWS` and borders, asks any running child to `quit`, holds
the source in `pending`, and starts a `SYNC_MS` (120 ms) timer running `sync`.

**First-frame sizing.** Only the pane's render hook knows a real body size, and
it cannot start the child itself (a render hook that writes a file invalidates
the drawing and re-enters). So the render hook records `wanted` (body columns
clamped 20 to 512, or the overlay's `measured` columns; body rows minus the
legend, minus a row for a `left` line, minus one on the desktop, clamped 4 to
256), and `sync` acts: with a pending source and a real size it calls `start`;
with a running child and a changed size it sends `resize cols rows`.

**`start`.** Spawns

```
ligament canvas --columns C --rows R [--fit <drawnIn>]
                [--runs | --svg --cell-aspect 2.43]   # desktop only
                [--bind select-next= --bind save-name=ctrl+s,enter]   # desktop only
                --theme <light|dark> --max-label <n>
```

with the source on stdin and no `--listen`, so the child makes the socket's
directory itself; the socket's name is one letter because a socket's
whole path has about a hundred bytes. It reads stdout line by line:
`listening <path>` says where the socket is and lets the first post go; every `emitted …` line
goes to `fillPrompt`, which hands it to `lineage --fill` unread; of the frame lines in a chunk only the newest is painted,
the rest being behind the pointer. Stderr's last 200 characters become
`canvasError`. When the child exits it clears the state, and removes
nothing: a host has no `rm` on every system. The child removes its own socket
and the directory when that leaves it empty (`canvas::forget`), as it ends by
a `quit` or, its host gone first, by itself (`HOST_CHECK`). What a child that
was killed left, the next canvas takes as it makes its own directory
(`canvas::sweep`): any `ligament.<8 hex digits>` under the temporary
directory that has stood a minute (`LEFT_BEHIND_AFTER`) and whose socket
takes no connection, by the same `forget`, so nothing but a socket and its
empty directory ever goes.

**The sender (`control.ts`).** `start` makes one `control` for the child,
before the socket exists, so a line sent while the child starts waits for it.
`send(lines)` numbers each line `"<seq> <line>"` into the lines not yet
answered for and chains a post after the one before it. A post waits until the
child has said `listening`, then sends every such line as one body with
`$.http.fetch(SOCKET_URL, { method: 'POST', body, socketPath })`; the URL names
no machine, the socket being where the request goes. An answer drops the
lines that post carried, and lines sent meanwhile stay for the next. A post
that is not answered is tried again, `POST_TRIES` (3) times `POST_RETRY_MS`
(50 ms) apart, and the child's seq check makes a second arrival harmless.
`send` answers whether its post was answered. When none of the tries was, the
lines are kept for the next send and the pane says `the canvas is not
answering` in place of its hints (`isStalled`), until a post gets through.
`close` ends it with the child: nothing more is sent and no post waits.

**Painting.** `paint` stores the frame and, when it is cells and the same size
as the last, blits it in place (`$.ui.blit`); anything else invalidates the pane
for a redraw. The pane shows, stacked in one box: the picture (`Raster` for
cells on the terminal; nothing for runs, because the overlay draws them, nor
for an SVG frame the overlay said it draws; else `Svg` on the desktop), and over it, absolutely positioned, a `Client` running
`canvas.tsx`; then the `left out:` line when there is one; then a
hint on its own row, each key drawn as a cap on the host's `subtle` colour
(the `HINTS` row for the frame's mode: `drag move`, `e connect`,
`g group` with a node selected, `enter label`, `r reverse`, `del remove` with
an edge, `drop into a group, or out of one` under a drag, and so on),
then buttons drawn the same way, `?` keys (which sends
`key ?`), `+`, `−`, `fit` (which send `key +`, `key -`, `key f`), and `q` to
close. The desktop's button that switches between runs and SVG (restarting the
child) is behind `SHOWS_PICTURE_SWITCH`, off: text is what a person is given
there. A pane that moved to another surface than the child draws for says so
rather than draw. On the desktop the hint while a name is open is
`DESKTOP_HINTS`': ctrl+s or a click away saves.

**The overlay (`canvas.tsx`).** A `Client` module laid over the picture, because
a `Raster` is a leaf and cannot take input. It turns each event into one control
line and posts it; it keeps no gesture state.

- Pointer: `down`, `up`, and a move with a button held (`drag`) become
  `pointer <action> <button> <x> <y> [mods]`, coordinates pinned at 0. A move
  with no button (a hover) is dropped. When `fills` (any non-cells frame), the
  overlay takes the pane's width and scales its cells to the frame's grid.
- Keys: named keys through `KEYS` (`return` → `enter`, every spelling of space
  → `space`), single characters as themselves without shift (a typed `+` is
  already shifted), shift-tab as `backtab`; anything with meta is dropped.
- Each post carries the newest `KEPT` (32) numbered lines; consecutive drags
  collapse into the latest. A filling overlay also posts `size <cols> <rows>`
  every `MEASURE_MS` (200 ms) when its size changes. With runs, it asks again
  every `ASK_MS` (33 ms) for `ASKS_AFTER_INPUT` (45) asks after input, saying
  which frame (`have`) it draws, and renders the rows itself as `mono` `Text`
  in a box painted `ground`, the canvas's colour as `ligament look` names it,
  since a host may set rows further apart than a glyph is tall.
- On the desktop a glyph is narrower than the cell a pane is counted in, by
  `DESKTOP_GLYPHS_PER_CELL` (1.046, measured): the size it posts is its cells
  times that, floored, so the text reaches the pane's edge and the pointer is
  scaled onto the same grid.
- Where its surface has an `Svg` it posts `draws svg` once, and is then handed
  an SVG frame of at most `OVERLAY_SVG_MOST` (90,000) characters as it is a
  frame of runs; a longer one the pane draws under it.

The `ui.message` hook takes each post's lines newer than `overlaySeq` (`unseen`;
reset when a remounted overlay counts from one again), turns the last `size` line into
`measured` for the size watcher, and sends the rest to the child through `send`,
in order, `s` and `q` among them: whether either is a command only the child can
tell, since a key ahead of it in the same post may have opened a name. A close
from the loop reading the child's output (`close`, or after a send) or from the
close button tells the child to quit itself (`closePane`), since those calls do
not reach the `ui.close` hook. A runs
frame newer than the overlay's `have`
goes back as its next props. The `ui.scroll` hook turns a wheel over the graph into up to four
`pointer scrollup|scrolldown left <col> <row>` lines (zooming at the pointer) and
leaves a wheel elsewhere to scroll the pane; the row is counted from under the
version's line when there is one. The desktop raises no `ui.scroll` over a
`Client`, so zoom there is the keys and buttons.

**Sending.** `fillPrompt` hands the `emitted` line to `ligament lineage
--fill` unread, with the conversation and the version the canvas opened, and
fills the prompt with the text it answers (§7, *`fill`*): a version's line
alone when the conversation already holds that graph, and otherwise a line
naming the graph and a fence with its parent. The version is numbered as the
prompt is sent, by `mend`, which puts the label in the line's place of the
name. The prompt is
filled with `mode: 'replace'`, not sent (the person still speaks), `filled`
records the line and the emitted graph for the prompt hook, and the pane
closes, because an open pane keeps the keys and the Enter that sends would
rename a node instead. When the prompt cannot take it (`isFilled` false: a
dialog holds it, or the surface has none) the pane stays open with the edit
on it and a toast says to send again; a send that throws costs that send and
leaves the canvas running (`filling`).

**Closing.** `ui.close` for the pane stops the size watcher, drops `pending` and
sends `quit`; the child exits and removes its own socket and directory.

## 9. The mod's hooks

`mod/hooks/register.tsx` registers sixteen hooks. The ones that touch history
and reach:

```mermaid
flowchart TB
  reply[a reply] --> append[session.append response]
  append -->|lineage --freeze| stored[(transcript)]
  prompt[a prompt] --> submit[prompt.submit]
  submit -->|lineage --mend| joins[session.append prompt, delivery]
  joins -->|lineage --mend again| stored
  canvas[canvas send] -->|fills| prompt
  compact[a compaction] --> hook[session.compact]
  hook -->|lineage --carry| stored
  stored --> api[api view]
  api --> reach[/graph, tool, unfurl]
  api --> append
```

**`session.append` on `response`** freezes a reply before it is stored. It
skips a subagent's reply (a subagent never saw the main conversation's
versions) and a reply with no graph fence (`GRAPH_LINE`). It reads the
conversation, which every label is numbered against, racing the read against
`FREEZE_MS` (2 s): a stalled read stores the reply as written and says so; its
fences are numbered as the conversation is read, as freezing would have. The
history is the api view as `requestTexts` reads it: every text block, and the
`<system-reminder>` sections of a tool result, as the user's. A prompt sent while the model answers
arrives there, after the output of the tool that was running; a graph the
tool itself printed is no version. Text blocks earlier in the same reply are
history for later ones. A dropped `parent=`, or a label in the prose that
names no version, is kept by the text stored (`found`) for the reply's
drawing: the dropped parent on that graph's line, the label under the
message. Any failure stores the reply as the model wrote it.

**`prompt.submit`** mends a prompt holding a fence with `parent=`
(`NAMES_A_PARENT`), passing the conversation, and the canvas's line and graph
as `filled` and `canvas`. A command or a
hidden prompt is not touched. Any failure sends the prompt as typed.

**`session.append` on `prompt` and `delivery`** (`joining`) mends the prompt
again as it joins the conversation. A reply being written when the person
presses Enter is frozen without the prompt and may take the number it was
given there. With no tool call to end, the prompt waits for the turn and joins
as its own row (`prompt`); past a tool call it is delivered into the turn as a
`queued_command` attachment (`delivery`). Mended against the conversation it
joins, it keeps that number when nothing came between and takes the next one
free when something did; its parent stays the version it was revised from. A
hidden row and any other delivery are not touched. The prompt is mended
`again`, so the engine finds the line `prompt.submit` numbered (`sent_line`)
and only its number moves. The queue's own record of the prompt, and an attachment's stored
`prompt`, which the model never reads, keep the number given at Enter; the
attachment's `rendered` text, which it does and a resume restores, has the
new one. Any failure stores the prompt as
`prompt.submit` left it.

**`session.compact`** carries. With the `carry` option off, or for a
subagent's compaction, it does nothing. Otherwise:

1. It reads the messages being compacted (`compactedTexts`: each message's
   text) and runs `lineage --carry` over them, before core compacts. With
   something to carry, the answer's `note` is appended to the summarizer's
   instructions, after any the person typed.
2. It lets core compact (`next`). A skip, a precompute (installed later, when
   its compaction runs) or nothing to carry leaves the result alone.
3. If a message core made already starts with the answer's `lead`, it was
   carried already. Otherwise the message is inserted, as the user's, after
   the summary and before the first message core kept.
4. A toast says how many versions went over and how many were left out. Any
   failure after `next` returns core's result untouched.

**Reach.** Everything a person or the model can open, list, fetch or name is
read from the api view, `$.session.messages({ as: 'api' })`: what the next
request is built from. `graphsIn` runs `lineage --list` over it, for `/graph`
and `/graph list`; `shownFor` runs `lineage --show`, for `/graph <label>`,
`/graph <name>` (its newest), the `graph` tool (`{ version }`, a label or a
name) and a `graph login-flow@4` line in a message (drawn in place, marked
`↗`). The mod resolves no word itself. `/graph list` shows each
version with its title, its parent when it has one, and `newest` on each
graph's newest. A label not found says so and points at `/graph list`.
Whatever was asked for, a name alone included, the answer names the version it
resolved to, in the drawing's own words: the pane's title is `login-flow@4 ·
Login flow`, the line above its picture is `login-flow@4 · Login flow · parent
login-flow@3`, the same as the drawing's line, and the `graph` tool answers a fence
whose opening line is `mermaid version=login-flow@4 parent=login-flow@3`, as
the conversation holds it, never a line above the body, which a model copying
it into a fence would put ahead of the title's frontmatter.

**The line over a drawing** (`versionLine`) is `login-flow@4 · Login flow ·
parent login-flow@2`, and `· left out: …` when the reader skipped something.
The label comes from the engine, asked with the conversation (`asNumbered`
runs `fences` with `{ texts, history }`): the version holding this graph's
content, the fence's own when it is one, or none, with two spellings of one
graph the same content. So a label is always one `/graph` can open. A reply stored as written after a stall shows the number the engine
gave it; a person's sketch shows no label; a drawing above a compaction's
summary keeps its label when the carry drew that version and shows none when
it kept only a row. A message whose fences say no version is not asked about,
so a reply streaming in reads nothing, and an engine that does not answer
leaves the fences' own words. One call answers for every message on hand that
will ask, and each answer is kept (`numbered`, by the message's text) until a
row is appended, a session starts, or a compaction starts or ends: a
compaction's messages arrive by the hook's answer, not as appended rows.

**Where the person is told things.** Each kind of message has one home,
chosen by how long it has to last: a fact about one graph on that graph's line
(`versionLine`: version, title, parent, what was left out, a dropped
`parent=`); why a message was not drawn, or a label its prose names that is no
version, on a dim line under the engine's own drawing of that message
(`withNote`); an event the person might want, a reply stored unlabelled, as a
notice in the transcript (`$.ui.log`, never sent to the model); an outcome of
an action, a canvas send or `/graph` skipping a version, as a toast; and what
is only for development, a drawing's size and room, to the
debug log (`{ to: 'debug' }`). Nothing goes on the status line: one slot, the
next report takes it.

**Plans.** Nothing here knows plan mode. A plan is a file the model writes
and a dialog the engine alone draws, so a graph written into one shows as
source where it is approved, and after approval it arrives as a tool's result,
which is no version. A graph for a plan is drawn in a reply, as anywhere else.

## 10. The CLI (`src/main.rs`)

Every subcommand but `canvas` is a filter: one file argument or stdin in,
stdout out, exit 1 on a refused input with the message on stderr (exit 2 for an
unreadable file or an unknown command). Arguments are parsed by hand;
`positional` skips the value of `--columns --rows --listen --mod --theme
--max-label --cell-aspect --fit --bind`. The look flags, read by `render`, `canvas` and `look`:
`--theme light|dark` (default dark), `--max-label N` (default 18, held to 6 through 80), `--panel` /
`--no-panel` (the panel is on for `render` only by default).

| Subcommand | Input | Output |
| :- | :- | :- |
| `render [--text\|--cells\|--svg] [--hash] [--columns N]` | mermaid or `Graph` JSON | `--text` (default): rows; `--cells`: `<cols> <rows> <base64>`; `--svg`: one `<svg>` line at natural size. With `--hash`, prefixed by `hash <g…>`, `title <title>` when it has one, `about <summary>` and, when anything was left out, `left <a> · <b>`. `--columns` turns a too-wide drawing |
| `hash` | the same | those header lines only |
| `normalize` | the same | `to_mermaid()`, the canonical spelling |
| `canvas [--listen PATH] [--columns --rows] [--svg [--cell-aspect A] \| --runs] [--fit N] [--bind ACTION=KEYS]` | mermaid or JSON | frames, `listening`, then `emitted` lines until `quit`; prints nothing at exit |
| `look` | nothing | `brand`, `fade` and `canvas` lines: ligament's own colours in the theme, for a host that draws a label in them |
| `version [--mod V]` | nothing | `ligament <version>`; and, for a mod of another version, `note <what to update>` (`out_of_step`) |
| `fences` | JSON array of message texts, or `{ texts, history }` | per text, its pieces (`{kind: prose, text}` / `{kind: graph, fence, body, version?, parent?}`). The version and parent are the fence's own words, or, given the conversation, the version that holds that graph there (`lineage::numbered`) |
| `lineage --freeze \| --mend \| --list \| --show \| --fill \| --carry` | JSON | see §7 |

### Reproducing a drawing without Claude Code

Everything the mod shows it gets from these filters, so a wrong drawing or a
wrong label is reproduced from a shell, with the source in a file and no
session. The mod's own calls, as `register.tsx` makes them:

```bash
# A fence as the transcript draws it, in a room of 100 columns: the header
# the mod reads (`hash`, `title`, `about`, `left`, `columns`), then the rows.
ligament render --text --hash --columns 100 --theme dark --max-label 18 graph.mmd

# The same as the terminal's cells, and unpacked to see them: each cell is
# twelve bytes, a character and its colours (`src/render/cells.rs`).
ligament render --cells graph.mmd | cut -d' ' -f1,2

# Which runs of a message are graphs, as `draw` and the freeze cut it.
jq -Rs '[.]' message.md | ligament fences

# What a conversation's versions are: `history` is every run of text that may
# hold a fence, oldest first, `model` true for a reply.
jq -n --rawfile a reply1.md --rawfile b reply2.md \
  '{history: [{text: $a, model: true}, {text: $b, model: true}]}' | ligament lineage --list

# A canvas with no pane: frames on stdout, input posted to its socket (fit,
# send, quit), in a directory made for it.
mkdir -p /tmp/lg
ligament canvas --listen /tmp/lg/s --columns 80 --rows 24 --runs graph.mmd &
curl --unix-socket /tmp/lg/s -d $'1 key f\n2 key s\n3 quit\n' http://ligament/
```

A drawing that differs between a shell and a session is then the mod's: the
room it passed (`graph: drew … in N cols`, in the debug log), the theme it
resolved, or the pieces `fences` cut. `claude plugin test mod` runs the hooks
with these same commands and the host both mocked, so it needs no engine; `.claude/skills/verify-ligament` runs them
in a real session.

## Invariants, collected

| Invariant | Held by |
| :- | :- |
| `parse(to_mermaid(g)) == g` (edges folded, nesting order) with nothing left out, for every `g` that passes `check` | `what_goes_out_comes_back` proptest |
| normalising is idempotent | `one_graph_has_one_spelling` |
| `changes_since` is `UNCHANGED` exactly when the hashes agree | `a_change_line_is_silent_only_for_the_same_graph` proptest |
| a statement mermaid cannot read costs itself and is named in `left` | `parse`'s snapshot-and-restore |
| a bad edge costs that edge | `Graph::edges` |
| a loop has ends and cells no other edge uses | `around`, `route_all`'s `looped`; `a_loop_has_its_own_ends_down_and_across` |
| routes are a function of node places only | `refresh`'s scene hash; `a_node_moved_away_and_back_leaves_its_edges_as_they_were` |
| an untouched canvas emits the same graph | `Titles`/`Classes` beside the flow; `an_untouched_graph_comes_back_unchanged` |
| the pane opens on the transcript's drawing | `--fit`; `the_pane_opens_on_the_drawing_the_transcript_showed` |
| every corpus graph draws without defects | `the_corpus_draws_without_defects` |
| freezing a frozen reply changes nothing | `freezing_a_frozen_reply_changes_nothing`, the corpus replay |
| a prompt's label counts only if the conversation would have given it | `a_prompt_counts_only_by_the_version_the_conversation_would_give_it` |
| a number is never given out twice, across compactions | `carrying_again_carries_the_same_message_and_numbering_goes_on`, `a_version_left_out_for_room_is_named_not_listed_and_keeps_its_number` |
| a history row reads back as written | `a_row_reads_back_as_written` |
| carrying a carried message gives the same message | `carrying_again_carries_the_same_message_and_numbering_goes_on`, the corpus carry |
| every version is listed once or counted once in a fold | `two_lines_of_one_graph_share_what_came_before_and_list_it_once`, `past_the_cap_the_middle_folds_and_the_first_version_stays` |
| the newest is carried whole, past any budget | `the_newest_goes_in_whole_past_the_budget` |
