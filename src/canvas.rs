//! A canvas that stays alive, so rataflow keeps its own interaction state.
//!
//! A drag in flight, an edge preview following the cursor and a selection box
//! are none of them in a snapshot, and rebuilding them outside rataflow would
//! be a worse state machine than the one already there. So the canvas is a
//! process with a `Flow` in it, and the host does nothing but forward input and
//! paint frames.
//!
//! # Input arrives on a socket
//!
//! A host can write a child's stdin once and it closes, so input comes as HTTP
//! requests on a Unix socket in a directory private to the user: the one
//! channel a host has to a running child that says whether a message arrived.
//! Windows has Unix sockets too, so it is the same there. The host names the
//! socket's path, or the canvas makes the directory and says where it listens.
//! A request's body is lines, each
//!
//! ```text
//! <seq> <verb> [args]
//! ```
//!
//! and its answer says they are held, so the host keeps a line only until it
//! is answered. A line applies once, when its `seq` is higher than any seen:
//! an answer can be lost after its lines were taken, and the host then sends
//! them again.
//!
//! # Output is lines on stdout
//!
//! A frame, written only when the drawing changed:
//!
//! ```text
//! <cols> <rows> <mode> <picture>
//! ```
//!
//! The picture is what the host can draw ([`Picture`]): packed cells in
//! base64, SVG markup starting `<svg`, or rows of styled text starting `[`,
//! neither of which base64 can start with.
//!
//! `mode` says what the canvas is doing, for the host's hint under the
//! picture: `graph`, `node`, `group` or `edge` by what is selected, `editing`
//! while text is typed, `dragging`, or `several` while `m` holds the selection.
//!
//! And, on `s`, the graph as it now stands, or on `q`, that the pane should close,
//! unless text is being typed, when each is a letter. Focus is all-or-nothing:
//! once a click gives the region the keyboard, every key comes here, and only
//! this loop knows which it is.
//!
//! ```text
//! emitted {"changes": "<one line>", "graph": "<mermaid>"}
//! close
//! ```

use std::collections::{HashMap, HashSet};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::time::Duration;

/// How often a canvas with nothing arriving looks whether its host is still
/// there. Input wakes the loop by itself, so this is the only wait there is.
const HOST_CHECK: Duration = Duration::from_secs(1);

use crate::graph::Flow;
use rataflow::TextContent;
use ratatui::style::{Color, Style};

use crate::graph::{
    Direction, Edge, Error, Graph, Look, Node, UNCHANGED, fold, prefix_of, quoted, unfold,
};
use crate::input::Event;
use crate::render;

/// How the canvas runs.
pub struct Options {
    pub columns: u16,
    pub rows: u16,
    pub look: Look,
    /// What a frame's picture is.
    pub picture: Picture,
    /// A cell's height over its width on that host, which an SVG frame is
    /// drawn in proportion to. A terminal's is about two.
    pub cell_aspect: f64,
    /// The room the transcript drew this graph in, so the canvas lays it out
    /// the way round the transcript did: a pane is narrower than the
    /// transcript, and judged by its own width would turn graphs the person
    /// saw drawn as written. `None` lays it out as written.
    pub fit: Option<u16>,
    /// The keys that do each thing here, which a host may say otherwise.
    pub keys: crate::keys::Bindings,
    /// A file that is told which lines were applied, a line for each post
    /// taken: `{"applied":[3,4]}`, and `{"applied":[]}` for a post of lines
    /// all applied before. What a frame shows is the last line of a post, so
    /// a line applied twice or passed over is seen only here, by a check of
    /// the canvas against the model of its socket. A post that ends the
    /// canvas with `quit` is not written. `None` writes nothing.
    #[cfg(feature = "conformance")]
    pub applied: Option<std::path::PathBuf>,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            columns: 80,
            rows: 24,
            look: Look::default(),
            picture: Picture::Cells,
            cell_aspect: 2.0,
            fit: None,
            keys: crate::keys::Bindings::default(),
            #[cfg(feature = "conformance")]
            applied: None,
        }
    }
}

/// What a frame's picture is, for the host it goes to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Picture {
    /// Packed cells, for a terminal's `Raster`.
    Cells,
    /// SVG markup, for a host that draws markup.
    Svg,
    /// Rows of styled text, for a host that draws monospace text in cells.
    Runs,
}

/// One line of input, parsed.
#[derive(Debug, PartialEq)]
enum Command {
    /// Something the person did, handed straight to the flow.
    Input(Event),
    /// The host's pane is a different size: a new grid to draw in.
    Resize { columns: u16, rows: u16 },
    /// Text pasted into the pane: typed into a title being renamed, and
    /// ignored otherwise, since outside a rename every letter is a command.
    Paste(String),
    /// The host took the keys away mid-word: what is being typed is given up.
    Cancel,
    /// The host is done with this canvas.
    Quit,
}

/// The key that starts and ends renaming the selected node.
const EDIT_KEY: &str = "enter";

/// The chord that gives up what is being typed, as [`line_key`] names it. `esc`
/// does too where a host delivers it; Claude Code keeps Escape, and ctrl+c, for
/// itself, and of the chords it does pass on this is the one free of a meaning
/// in a shell's line: "revert".
const GIVE_UP_KEY: &str = "ctrl+r";

/// The keys that step back and forward through the edits, as rataflow's
/// `undo_redo` example has them. Unbound in rataflow's keymap, and text while a
/// name is being typed.
const UNDO_KEY: &str = "u";
const REDO_KEY: &str = "U";

/// The key that reads and edits the selected node's detail. Unbound in rataflow's
/// keymap, and text while something is being typed.
const DETAIL_KEY: &str = "d";

/// The keys that send the graph to the prompt and close the pane, which only the
/// host can do. Decided here rather than there, since whether one is a command or
/// a letter of a name depends on keys ahead of it the host has not yet heard the
/// answer to: `a` then `q` in one post would close the pane.
const SEND_KEY: &str = "s";
const CLOSE_KEY: &str = "q";

/// The key that adds a node. Unbound in rataflow's keymap, and text while a name
/// is being typed.
const ADD_KEY: &str = "a";

/// Cells between a node and one added from it, room for the arrow to read as one.
const ADD_GAP: f64 = 6.0;

/// The key that starts a link from the selected node, and gives it up. Unbound in
/// rataflow's keymap, and text while something is being typed.
///
/// A key because the other way in is a press on a handle, one cell of a node's
/// border: easy to miss, and a miss drags the node instead.
const CONNECT_KEY: &str = "e";

/// The key that shows every key. Unbound in rataflow's keymap, and text while a
/// name is being typed.
const KEYMAP_KEY: &str = "?";

/// Draws a group round the selected nodes, its name open, as `a` adds a node.
const GROUP_KEY: &str = "g";

/// The room a group keeps round what it holds, as the layout draws one: its
/// border, then its name and a row under it above, and two cells beside.
const GROUP_PAD: (f64, f64, f64) = (3.0, 3.0, 2.0);

/// Turns the selected edge to point the other way. An arrow drawn backwards is
/// the commonest thing wrong with a link, and costs a delete and a new link
/// without a key.
const REVERSE_KEY: &str = "r";

/// A blank that is no space to a wrap: the empty braille cell. A no-break space
/// will not do, being white space to Rust, and the wrap splits on that.
const HELD_SPACE: char = '\u{2800}';

/// Drawn after the text being typed, so a node says it is being edited.
const CARET: char = '▌';

/// Renaming a node: whose title, and what it says so far.
///
/// rataflow draws whatever a node's content is and routes pointers and keys,
/// but nothing in it types — so the mode, the caret and the resize are ours.
#[derive(Clone)]
struct Editing {
    target: Typing,
    text: String,
    /// Where the caret is: how many characters of `text` are before it.
    at: usize,
    /// The text as it stood when typing began, to go back to if it is given up.
    was: String,
    /// What was selected before a new node took the selection, to go back to if
    /// it is never named.
    selected_before: Vec<String>,
}

impl Editing {
    /// Typing that opens on `text`, the caret after it, so pressing the key by
    /// accident costs a keystroke and not a label.
    fn on(target: Typing, text: String) -> Self {
        Self {
            target,
            at: text.chars().count(),
            was: text.clone(),
            text,
            selected_before: Vec::new(),
        }
    }

    /// The byte of `text` the caret is before.
    fn byte(&self, at: usize) -> usize {
        self.text
            .char_indices()
            .nth(at)
            .map_or(self.text.len(), |(byte, _)| byte)
    }

    /// Types `more` at the caret.
    fn insert(&mut self, more: &str) {
        let byte = self.byte(self.at);
        self.text.insert_str(byte, more);
        self.at += more.chars().count();
    }

    /// Takes away what is between two places, and leaves the caret at the first.
    fn cut(&mut self, from: usize, to: usize) {
        let (from, to) = (from.min(to), from.max(to));
        let (start, end) = (self.byte(from), self.byte(to));
        self.text.replace_range(start..end, "");
        self.at = from;
    }

    /// Where the word before the caret starts: back over spaces, then over the
    /// letters before them, as a shell's ctrl+w goes.
    fn word_start(&self) -> usize {
        let before: Vec<char> = self.text.chars().take(self.at).collect();
        let letters = before.iter().rev().skip_while(|c| **c == ' ');
        let spaces = before.len() - letters.clone().count();
        before.len() - spaces - letters.take_while(|c| **c != ' ').count()
    }

    /// Acts on a key that edits a line of text, and says whether it was one.
    fn key(&mut self, key: &str) -> bool {
        let end = self.text.chars().count();
        match key {
            "left" => self.at = self.at.saturating_sub(1),
            "right" => self.at = (self.at + 1).min(end),
            "home" | "ctrl+a" => self.at = 0,
            "end" | "ctrl+e" => self.at = end,
            "backspace" if self.at > 0 => self.cut(self.at - 1, self.at),
            "delete" if self.at < end => self.cut(self.at, self.at + 1),
            "backspace" | "delete" => {}
            "ctrl+u" => self.cut(0, self.at),
            "ctrl+k" => self.cut(self.at, end),
            "ctrl+w" => self.cut(self.word_start(), self.at),
            "space" => self.insert(" "),
            other if other.chars().count() == 1 => self.insert(other),
            _ => return false,
        }
        true
    }

    /// The text as it is drawn while typed: the caret where it stands, and
    /// every space where it was typed.
    ///
    /// A drawing wraps a title at its spaces, which drops one at the end of the
    /// text or beside another, and then a press of the space bar moves nothing.
    /// Those are drawn as [`HELD_SPACE`], so each press shows.
    fn shown(&self) -> String {
        let mut letters: Vec<char> = self.text.chars().collect();
        letters.insert(self.at.min(letters.len()), CARET);
        let lone = |c: Option<&char>| c.is_none_or(|c| *c == ' ' || *c == CARET);
        (0..letters.len())
            .map(|i| {
                let before = i.checked_sub(1).and_then(|i| letters.get(i));
                if letters[i] == ' ' && (lone(before) || lone(letters.get(i + 1))) {
                    HELD_SPACE
                } else {
                    letters[i]
                }
            })
            .collect()
    }

    /// The text as it is kept: no space at either end, and one where several
    /// were typed, which is all a drawing shows of them.
    fn kept(&self) -> String {
        self.text.split_whitespace().collect::<Vec<_>>().join(" ")
    }
}

/// What the text being typed goes into.
#[derive(Clone)]
enum Typing {
    /// A node's title, by the node's id.
    Title(String),
    /// An edge's label, by the edge's id.
    Label(String),
    /// A node's detail, by the node's id.
    Detail(String),
}

/// Every node's title, by id: what the person sees named, without the glyph,
/// the wrapping or the caret the drawn label carries. And its detail, the long
/// form behind that title, which no drawing of it holds.
///
/// Kept beside the flow rather than read back off it, because a label is the
/// title after `wrap`, and `wrap` cuts a long word across lines — reading it
/// back would rename a node nobody touched.
#[derive(Clone, PartialEq)]
struct Titles {
    names: HashMap<String, String>,
    details: HashMap<String, String>,
}

impl Titles {
    fn of(graph: &Graph) -> Self {
        Self {
            names: graph
                .nodes
                .iter()
                .map(|n| (n.id.clone(), n.title.clone()))
                .collect(),
            details: graph
                .nodes
                .iter()
                .filter_map(|n| Some((n.id.clone(), n.detail.clone()?)))
                .collect(),
        }
    }
}

/// A node's title is what `titles` means nearly everywhere it is used.
impl std::ops::Deref for Titles {
    type Target = HashMap<String, String>;

    fn deref(&self) -> &Self::Target {
        &self.names
    }
}

impl std::ops::DerefMut for Titles {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.names
    }
}

/// Every node's class, by id, as the graph opened with it: nothing on the
/// canvas changes one. Kept beside the flow for the same reason as [`Titles`]:
/// a flow holds what is drawn, and a class is drawn only as a glyph and a
/// colour.
type Classes = HashMap<String, Option<String>>;

/// Everything an edit can change.
///
/// A whole flow rather than a snapshot, which is what rataflow's example keeps:
/// a flow rebuilt from a snapshot starts from rataflow's defaults, so `dress`
/// and the theme would have to go back on at every restore, and a setting added
/// later could be missed. A copy leaves nothing to put back.
#[derive(Clone)]
struct Step {
    flow: Flow,
    titles: Titles,
}

/// The edits made since the canvas opened, to step back and forward through.
/// Where the camera is, is not an edit: going back leaves it alone.
struct History {
    now: Step,
    back: Vec<Step>,
    forward: Vec<Step>,
}

impl History {
    fn new(flow: &Flow, titles: &Titles) -> Self {
        Self {
            now: Step {
                flow: flow.clone(),
                titles: titles.clone(),
            },
            back: Vec::new(),
            forward: Vec::new(),
        }
    }

    /// An edit has just been made: what stood before it is one step back, and
    /// what had been undone is out of reach.
    fn record(&mut self, flow: &Flow, titles: &Titles) {
        let was = std::mem::replace(self, Self::new(flow, titles));
        self.back = was.back;
        self.back.push(was.now);
    }

    /// Says whether there was anything to go back to.
    fn undo(&mut self, flow: &mut Flow, titles: &mut Titles) -> bool {
        let Some(step) = self.back.pop() else {
            return false;
        };
        self.forward.push(std::mem::replace(&mut self.now, step));
        self.restore(flow, titles);
        true
    }

    /// Says whether there was anything undone to make again.
    fn redo(&mut self, flow: &mut Flow, titles: &mut Titles) -> bool {
        let Some(step) = self.forward.pop() else {
            return false;
        };
        self.back.push(std::mem::replace(&mut self.now, step));
        self.restore(flow, titles);
        true
    }

    fn restore(&self, flow: &mut Flow, titles: &mut Titles) {
        let viewport = flow.viewport;
        *flow = self.now.flow.clone();
        flow.viewport = viewport;
        titles.clone_from(&self.now.titles);
    }
}

/// Typing was just committed: a step if it changed anything. A node or a group
/// added and never named was a change of mind, so it goes, with its edge, and the selection
/// goes back to what it was. Only that: the last step would bring back an older
/// selection, since a selection is no step.
fn named(history: &mut History, renamed: &Editing, flow: &mut Flow, titles: &mut Titles) {
    match &renamed.target {
        Typing::Label(id) => {
            let label_of = |flow: &Flow| flow.edge(id).and_then(|e| e.label.clone());
            if label_of(flow) != label_of(&history.now.flow) {
                history.record(flow, titles);
            }
        }
        Typing::Title(id)
            if !history.now.titles.contains_key(id)
                && titles.get(id).is_none_or(String::is_empty) =>
        {
            // A group never named lets go of what it was drawn round, which
            // the step before it still has as it was.
            if flow.nodes().any(|n| n.parent_id.as_deref() == Some(id)) {
                let viewport = flow.viewport;
                *flow = history.now.flow.clone();
                flow.viewport = viewport;
            } else {
                flow.remove_node(id);
            }
            titles.remove(id);
            flow.clear_selection();
            for was in &renamed.selected_before {
                flow.toggle_node_selection(was);
            }
        }
        Typing::Title(_) | Typing::Detail(_) => {
            if *titles != history.now.titles {
                history.record(flow, titles);
            }
        }
    }
}

/// An edge as the canvas opened with it: its ends, its label and how it was
/// drawn, to tell one the person changed and to draw it as it was again.
struct Was {
    source: String,
    target: String,
    label: Option<String>,
    style: Option<rataflow::EdgeStyle>,
}

/// Every edge of a flow as it stands, by id.
fn edges_as_opened(flow: &Flow) -> HashMap<String, Was> {
    flow.edges()
        .iter()
        .map(|e| {
            let was = Was {
                source: e.source.clone(),
                target: e.target.clone(),
                label: e.label.clone(),
                style: e.content.floating.style,
            };
            (e.id.clone(), was)
        })
        .collect()
}

/// What the person has changed since the canvas opened and not yet sent.
#[derive(Debug, Default, PartialEq)]
struct Pending {
    /// Nodes added, renamed, given another detail, or put in another group.
    /// Whatever the send will say of a node draws it in ligament's colour,
    /// one rule for every change.
    nodes: HashSet<String>,
    /// Edges added, moved to another node, or given another label.
    edges: HashSet<String>,
    /// Nodes and edges taken away, an edge that went with its node not counted.
    gone: usize,
}

impl Pending {
    fn count(&self) -> usize {
        self.nodes.len() + self.edges.len() + self.gone
    }
}

/// Finds what differs from the graph the canvas opened with. Where a node sits
/// is no part of a graph, so a drag is not among them.
fn pending(flow: &Flow, opened: &Graph, titles: &Titles, was: &HashMap<String, Was>) -> Pending {
    let before: HashMap<&str, &Node> = opened.nodes.iter().map(|n| (n.id.as_str(), n)).collect();
    let nodes: HashSet<String> = flow
        .nodes()
        .filter(|n| match before.get(n.id.as_str()) {
            None => true,
            Some(o) => {
                titles.get(&n.id).is_some_and(|title| *title != o.title)
                    || titles.details.get(&n.id) != o.detail.as_ref()
                    || regrouped(flow, opened, n, o)
            }
        })
        .map(|n| n.id.clone())
        .collect();
    let edges: HashSet<String> = flow
        .edges()
        .iter()
        .filter(|e| match was.get(&e.id) {
            None => true,
            Some(o) => o.source != e.source || o.target != e.target || o.label != e.label,
        })
        .map(|e| e.id.clone())
        .collect();
    let stands = |id: &str| flow.node(id).is_some();
    let nodes_gone = opened.nodes.iter().filter(|n| !stands(&n.id)).count();
    let edges_gone = was
        .iter()
        .filter(|(id, o)| flow.edge(id).is_none() && stands(&o.source) && stands(&o.target))
        .count();
    Pending {
        nodes,
        edges,
        gone: nodes_gone + edges_gone,
    }
}

/// Whether a node sits in another group than it opened in. One let out by its
/// group's removal is not: the removal is the change, and is counted.
fn regrouped(flow: &Flow, opened: &Graph, now: &rataflow::Node<TextContent>, was: &Node) -> bool {
    let is_let_out = was.parent.as_deref().is_some_and(|group| {
        let above = opened.nodes.iter().find(|n| n.id == group);
        flow.node(group).is_none() && above.map(|g| &g.parent) == Some(&now.parent_id)
    });
    now.parent_id != was.parent && !is_let_out
}

/// A colour that stands for a link until its cells are known: the flow draws a
/// link in one colour, and which cells that took is only on the drawing. No
/// graph asks for these, a hair off black, and none reaches a host: `fade_pending`
/// replaces every one.
fn marker(of: u8) -> Color {
    Color::Rgb(1, 2, of)
}

/// The marker a link being pulled is drawn in.
const PULLED: Color = Color::Rgb(1, 3, 0);

/// A changed link as drawn: its marker, and the nodes it runs between.
struct Marked {
    marker: Color,
    source: String,
    target: String,
}

/// Draws what is pending in ligament's colour and everything else as the graph
/// asks, so a change taken back loses the colour with it. A changed link's
/// line, its label left as it reads, and a changed node's border are drawn in
/// a marker, which `fade_pending` turns
/// into the fade once it is on the drawing: one look for whatever a send will
/// say, and never one flat colour, which beside Claude Code reads as its own.
///
/// Every node and edge is set each time, not only those that changed: a flow
/// brought back by an undo carries the colours of the moment it was kept.
fn show_pending(
    flow: &mut Flow,
    opened: &Graph,
    was: &HashMap<String, Was>,
    pending: &Pending,
) -> Vec<Marked> {
    let brand = Style::default().fg(crate::graph::brand(&flow.theme));
    let ids: Vec<String> = flow.nodes().map(|n| n.id.clone()).collect();
    for id in ids {
        let paint = opened
            .nodes
            .iter()
            .find(|n| n.id == id)
            .map(|n| opened.paint_of(n))
            .unwrap_or_default();
        let theme = flow.theme;
        if let Some(content) = flow.node_content_mut(&id) {
            crate::graph::paint_node(content, &paint, &theme);
            if pending.nodes.contains(&id) {
                content.border_style = Some(Style::default().fg(NODE_MARK));
            }
        }
    }
    // In one order every time, so a link keeps its marker from frame to frame.
    let mut changed: Vec<&String> = pending.edges.iter().collect();
    changed.sort();
    let marked: Vec<Marked> = changed
        .iter()
        .zip(0..=u8::MAX)
        .filter_map(|(id, of)| {
            let edge = flow.edge(id)?;
            Some(Marked {
                marker: marker(of),
                source: edge.source.clone(),
                target: edge.target.clone(),
            })
        })
        .collect();
    for (id, content) in flow.edges_content_mut() {
        let asked = was.get(id).and_then(|o| o.style);
        let at = changed.iter().position(|c| *c == id);
        content.floating.style = match at.and_then(|at| marked.get(at)) {
            Some(link) => {
                let style = Style::default().fg(link.marker);
                // Its line and not its label: words are read, and a fade
                // across a few letters costs them that.
                Some(asked.unwrap_or_default().with_stroke_style(style))
            }
            // Past the markers there are, a changed link is the near end's colour.
            None if at.is_some() => Some(asked.unwrap_or_default().with_stroke_style(brand)),
            None => asked,
        };
    }
    marked
}

/// The colour a changed node's border is drawn in until `fade_pending` knows
/// its cells, as a changed link's marker is.
const NODE_MARK: Color = Color::Rgb(1, 4, 0);

/// Turns each marker on a drawing into the fade: a changed link from where it
/// leaves its node to where it lands, a link being pulled the same way out
/// from where it started, and a changed node's border from its top left
/// corner to its bottom right.
fn fade_pending(drawing: &mut render::Drawing, flow: &Flow, marked: &[Marked]) {
    let middle = |id: &str| {
        let b = flow.node_bounds(id)?;
        let at = flow.viewport.world_to_canvas(rataflow::Position::new(
            b.x() + b.width() / 2.0,
            b.y() + b.height() / 2.0,
        ));
        Some((at.x, at.y))
    };
    // A cell is about twice as tall as wide, so a row counts double: the fade
    // then runs as evenly down a link as along one.
    let apart = |(x0, y0): (f64, f64), (x1, y1): (f64, f64)| (x1 - x0, (y1 - y0) * 2.0);
    let area = drawing.area;
    let pulled_from = flow.edge_preview().and_then(|p| middle(&p.from_node_id));
    let mut pulled: Vec<((u16, u16), f64)> = Vec::new();
    for y in area.y..area.y + area.height {
        for x in area.x..area.x + area.width {
            let Some(cell) = drawing.buffer.cell_mut((x, y)) else {
                continue;
            };
            let here = (f64::from(x), f64::from(y));
            if cell.fg == NODE_MARK {
                // Corner to corner, a row counting double as a link's does.
                let over = flow.nodes().find_map(|n| {
                    let (left, top, right, bottom) = flow.node_terminal_rect(&n.id)?;
                    let (cx, cy) = (i32::from(x), i32::from(y));
                    let is_on = cx >= left && cx < right && cy >= top && cy < bottom;
                    let is_edge = cx == left || cx == right - 1 || cy == top || cy == bottom - 1;
                    (is_on && is_edge).then(|| {
                        let span = f64::from((right - 1 - left) + 2 * (bottom - 1 - top));
                        let at = f64::from((cx - left) + 2 * (cy - top));
                        if span > 0.0 { at / span } else { 0.0 }
                    })
                });
                cell.set_fg(crate::graph::fade(&flow.theme, over.unwrap_or(0.0)));
                continue;
            }
            if cell.fg == PULLED {
                let (dx, dy) = pulled_from.map_or((0.0, 0.0), |from| apart(from, here));
                pulled.push(((x, y), dx.hypot(dy)));
                continue;
            }
            let Some(link) = marked.iter().find(|m| m.marker == cell.fg) else {
                continue;
            };
            let along = match (middle(&link.source), middle(&link.target)) {
                (Some(from), Some(to)) => {
                    let (ax, ay) = apart(from, to);
                    let (bx, by) = apart(from, here);
                    let length = ax * ax + ay * ay;
                    if length > 0.0 {
                        (ax * bx + ay * by) / length
                    } else {
                        1.0
                    }
                }
                _ => 1.0,
            };
            cell.set_fg(crate::graph::fade(&flow.theme, along));
        }
    }
    let furthest = pulled.iter().map(|(_, far)| *far).fold(0.0, f64::max);
    for ((x, y), far) in pulled {
        let along = if furthest > 0.0 { far / furthest } else { 1.0 };
        if let Some(cell) = drawing.buffer.cell_mut((x, y)) {
            cell.set_fg(crate::graph::fade(&flow.theme, along));
        }
    }
}

/// What to tell the host for `key`, if it is one of the host's: never while text
/// is being typed, when it is a letter.
fn for_the_host(
    key: &str,
    is_typing: bool,
    flow: &Flow,
    opened: &Graph,
    titles: &Titles,
    classes: &Classes,
) -> Option<String> {
    match key {
        _ if is_typing => None,
        CLOSE_KEY => Some("close".to_string()),
        SEND_KEY => {
            let now = harvest(flow, opened, titles, classes);
            let line = serde_json::json!({
                "changes": receipt(&now, opened, flow, titles),
                "graph": now.to_mermaid(),
            });
            Some(format!("emitted {line}"))
        }
        _ => None,
    }
}

/// Starts a link by key from the one selected node, and says which that is.
///
/// Nothing for a selection of none or several, or a node with no handle to
/// leave by: a group that is only a frame.
fn begin_connecting(flow: &mut Flow) -> Option<String> {
    let selected: Vec<String> = flow
        .nodes()
        .filter(|n| n.selected)
        .map(|n| n.id.clone())
        .collect();
    let [from] = selected.as_slice() else {
        return None;
    };
    flow.start_edge_preview(from, None, rataflow::HandleType::Source)
        .then(|| from.clone())
}

/// Points the link at the node now selected, its own start included, which
/// makes a loop, or at nothing when that is several nodes or none.
///
/// The selection is what aims it, so every way of selecting a node, the arrows,
/// `tab` or a click, is a way of saying where the link goes.
fn aim(flow: &mut Flow, from: &str) {
    let selected: Vec<String> = flow
        .nodes()
        .filter(|n| n.selected)
        .map(|n| n.id.clone())
        .collect();
    // Started again, since a preview has no way to let go of a node it was
    // pointed at.
    flow.start_edge_preview(from, None, rataflow::HandleType::Source);
    if let [to] = selected.as_slice() {
        flow.preview_to_node(to);
    }
}

/// Makes the link if it points at a node it may go to, and says whether it did.
/// The start is selected again, as it is after a link pulled from a handle.
fn finish_connecting(flow: &mut Flow, from: &str) -> bool {
    let Some(connection) = flow.complete_edge_preview() else {
        return false;
    };
    flow.add_edge_from_connection(connection, crate::route::Line::default());
    widen_for_loop(flow, from);
    flow.clear_selection();
    flow.select_node(from);
    true
}

/// Keeps a link under way pointed at the selection after the flow has had an
/// event, and makes it on a click, saying whether it did.
///
/// A click on a node is the whole answer to "where to", so it needs no `enter`;
/// a key only moves the aim, since the arrows pass over nodes on the way. A
/// press that took a handle is a link being pulled by hand, which replaces this
/// one, and a drag moved a node and chose nothing.
fn follow(flow: &mut Flow, from: &str, event: &Event, response: &rataflow::EventResponse) -> bool {
    use crate::input::PointerAction;
    if !flow.edge_preview().is_some_and(|p| p.from_node_id == from) {
        return false;
    }
    let dragged = response
        .events()
        .iter()
        .any(|e| matches!(e, rataflow::FlowEvent::NodeDragEnded { .. }));
    match event {
        Event::Key { .. } => {
            aim(flow, from);
            false
        }
        Event::Pointer {
            action: PointerAction::Up,
            ..
        } if !dragged => {
            aim(flow, from);
            finish_connecting(flow, from)
        }
        Event::Pointer { .. } => false,
    }
}

/// Gives the link up, the start selected again.
fn stop_connecting(flow: &mut Flow, from: &str) {
    flow.clear_edge_preview();
    flow.clear_selection();
    flow.select_node(from);
}

/// What the strip says while a link is being made by key: its ends so far, and
/// what to press, since nothing else says a link is under way.
fn connecting_strip(flow: &Flow, titles: &Titles, from: &str) -> (String, String) {
    let named = |id: &str| titles.get(id).cloned().unwrap_or_else(|| id.to_string());
    let preview = flow.edge_preview();
    let to = preview.and_then(|p| p.to_node_id.as_deref());
    let ends = format!("{} → {}", named(from), to.map_or("…".to_string(), named));
    let hint = match (to, preview.and_then(|p| p.is_valid)) {
        (Some(_), Some(true)) => "enter to connect — e to cancel",
        (Some(_), _) => "already connected — select another, e to cancel",
        (None, _) => "select where it goes: arrows, tab or a click — e to cancel",
    };
    (ends, hint.to_string())
}

/// Whether what the flow reported finishes an edit of the graph. A drag counts
/// when it ends, so one drag is one step.
fn is_edit(response: &rataflow::EventResponse) -> bool {
    use rataflow::FlowEvent::{ConnectionCompleted, Deleted, NodeDragEnded, ReconnectionCompleted};
    response.events().iter().any(|event| {
        matches!(
            event,
            ConnectionCompleted(_)
                | ReconnectionCompleted { .. }
                | NodeDragEnded { .. }
                | Deleted { .. }
        )
    })
}

/// Runs until a line says `quit` or the host goes away. `lines` is what
/// [`listen`] hands over: each item the body of one request.
pub fn run(graph: &Graph, options: Options, lines: &Receiver<String>) -> Result<(), Error> {
    // The graph stays as written, `graph` below; only its layout is turned.
    let (mut flow, _, runs) = render::natural_with_direction(graph, &options.look, options.fit)?;
    let mut titles = Titles::of(graph);
    let as_opened = edges_as_opened(&flow);
    // A link being pulled is ligament's own thing and fades like one made; one
    // that cannot land keeps rataflow's colour for a mistake.
    flow.set_preview_style(Some(
        rataflow::EdgePreviewStyle::default()
            .with_valid_color(PULLED)
            .with_no_target_color(PULLED),
    ));
    let classes = classes_of(graph);
    let mut editing: Option<Editing> = None;
    // Where a link being made by key starts, while one is.
    let mut connecting: Option<String> = None;
    let mut history = History::new(&flow, &titles);
    let mut columns = options.columns;
    let mut rows = options.rows;
    render::center(&mut flow);

    let mut applied = 0u64;
    #[cfg(feature = "conformance")]
    let mut told = options.applied.as_ref().and_then(|path| {
        std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
            .ok()
    });
    let mut screen = Screen {
        painted: String::new(),
        picture: options.picture,
        cell_aspect: options.cell_aspect,
        shows_keymap: false,
        keys: options.keys.listed(),
        saves: options
            .keys
            .of("save-name")
            .first()
            .map_or(EDIT_KEY, String::as_str)
            .to_string(),
        dragged: None,
    };
    paint(
        &mut flow,
        &titles,
        graph,
        &as_opened,
        columns,
        rows,
        None,
        None,
        &mut screen,
    );

    let started_by = host();
    loop {
        let text = match lines.recv_timeout(HOST_CHECK) {
            Ok(text) => text,
            // A host that died without a `quit` leaves nobody to send one.
            Err(RecvTimeoutError::Timeout) if is_hosted(started_by) => continue,
            Err(_) => return Ok(()),
        };
        let mut is_dirty = false;
        #[cfg(feature = "conformance")]
        let mut took: Vec<String> = Vec::new();
        for (seq, command) in commands(&text) {
            if seq <= applied {
                continue;
            }
            applied = seq;
            #[cfg(feature = "conformance")]
            took.push(seq.to_string());
            match command {
                Command::Quit => return Ok(()),
                Command::Resize {
                    columns: c,
                    rows: r,
                } => {
                    columns = c.max(1);
                    rows = r.max(1);
                }
                Command::Cancel => {
                    let renaming = editing.clone();
                    if let Some(renamed) = &renaming
                        && edit(
                            &mut flow,
                            &mut editing,
                            &mut titles,
                            &classes,
                            "esc",
                            &options.look,
                        )
                    {
                        named(&mut history, renamed, &mut flow, &mut titles);
                        is_dirty = true;
                    }
                    continue;
                }
                Command::Paste(text) => {
                    if paste(&mut flow, &mut editing, &classes, &text, &options.look) {
                        is_dirty = true;
                    }
                    continue;
                }
                Command::Input(event) => {
                    // From here a key is the one its action is read by,
                    // whichever the person pressed for it.
                    let Some(event) = options.keys.bound(event, editing.is_some()) else {
                        continue;
                    };
                    let host_key = typed(&event).and_then(|key| {
                        for_the_host(&key, editing.is_some(), &flow, graph, &titles, &classes)
                    });
                    if let Some(line) = host_key {
                        let mut out = std::io::stdout().lock();
                        let _ = writeln!(out, "{line}");
                        let _ = out.flush();
                        continue;
                    }
                    // Open, the keymap covers the graph, so whatever comes next
                    // only closes it: a key or a click must not act on what the
                    // person cannot see.
                    if screen.shows_keymap {
                        screen.shows_keymap = false;
                        is_dirty = true;
                        continue;
                    }
                    // The box a detail is typed in covers the graph, so the
                    // pointer has nothing there it could mean.
                    let is_in_box = matches!(
                        &editing,
                        Some(Editing {
                            target: Typing::Detail(_),
                            ..
                        })
                    );
                    if is_in_box && typed(&event).is_none() {
                        continue;
                    }
                    // A link under way takes `enter`, which would rename, and
                    // ends at any key that edits the graph some other way, which
                    // then acts on the node the person sees selected. The keys
                    // that move the selection or the view are left alone: they
                    // are how its other end is found.
                    if let (Some(from), Some(key)) = (connecting.clone(), typed(&event)) {
                        match key.as_str() {
                            EDIT_KEY => {
                                if finish_connecting(&mut flow, &from) {
                                    connecting = None;
                                    history.record(&flow, &titles);
                                }
                                is_dirty = true;
                                continue;
                            }
                            // The same key gives it up, since a host may keep
                            // `esc` for itself, as Claude Code does.
                            "esc" | CONNECT_KEY => {
                                stop_connecting(&mut flow, &from);
                                connecting = None;
                                is_dirty = true;
                                continue;
                            }
                            ADD_KEY | GROUP_KEY | DETAIL_KEY | UNDO_KEY | REDO_KEY | "delete"
                            | "backspace" => {
                                flow.clear_edge_preview();
                                connecting = None;
                            }
                            _ => {}
                        }
                    }
                    // While renaming, keys are text and the graph does not see
                    // them; the pointer still belongs to the canvas.
                    // A press elsewhere while a name or a label is open keeps
                    // it, as a click away from a field does, and then is the
                    // press it was: what was typed is never lost to a click.
                    let is_press = matches!(
                        &event,
                        Event::Pointer {
                            action: crate::input::PointerAction::Down,
                            ..
                        }
                    );
                    if is_press
                        && let Some(open) = editing.clone()
                        && edit(
                            &mut flow,
                            &mut editing,
                            &mut titles,
                            &classes,
                            EDIT_KEY,
                            &options.look,
                        )
                    {
                        named(&mut history, &open, &mut flow, &mut titles);
                        is_dirty = true;
                    }
                    let renaming = editing.clone();
                    let as_text = if editing.is_some() {
                        line_key(&event)
                    } else {
                        typed(&event)
                    };
                    if let Some(key) = as_text
                        && edit(
                            &mut flow,
                            &mut editing,
                            &mut titles,
                            &classes,
                            &key,
                            &options.look,
                        )
                    {
                        // A rename is one step, taken when it is committed, and
                        // an add is the same step as the name it is given.
                        if let (Some(renamed), None) = (&renaming, &editing) {
                            named(&mut history, renamed, &mut flow, &mut titles);
                        }
                        is_dirty = true;
                        continue;
                    }
                    if typed(&event).as_deref() == Some(ADD_KEY) {
                        add(
                            &mut flow,
                            &mut editing,
                            &mut titles,
                            &classes,
                            graph,
                            runs,
                            &options.look,
                        );
                        is_dirty = true;
                        continue;
                    }
                    if typed(&event).as_deref() == Some(CONNECT_KEY) {
                        connecting = begin_connecting(&mut flow);
                        is_dirty = true;
                        continue;
                    }
                    if typed(&event).as_deref() == Some(GROUP_KEY) {
                        is_dirty |= group(
                            &mut flow,
                            &mut editing,
                            &mut titles,
                            &classes,
                            graph,
                            &options.look,
                        );
                        continue;
                    }
                    if typed(&event).as_deref() == Some(REVERSE_KEY) {
                        if reverse_selected(&mut flow) {
                            history.record(&flow, &titles);
                            is_dirty = true;
                        }
                        continue;
                    }
                    if typed(&event).as_deref() == Some(KEYMAP_KEY) {
                        screen.shows_keymap = true;
                        is_dirty = true;
                        continue;
                    }
                    if typed(&event).as_deref() == Some(UNDO_KEY) {
                        is_dirty |= history.undo(&mut flow, &mut titles);
                        continue;
                    }
                    if typed(&event).as_deref() == Some(REDO_KEY) {
                        is_dirty |= history.redo(&mut flow, &mut titles);
                        continue;
                    }
                    if matches!(typed(&event).as_deref(), Some("delete" | "backspace")) {
                        dissolve_selected_groups(&mut flow);
                    }
                    let response = event.apply_to(&mut flow);
                    crate::input::settle(&mut flow, &response);
                    hold_to_nodes(&mut flow);
                    for event in response.events() {
                        match event {
                            rataflow::FlowEvent::NodeDragStarted { node_id } => {
                                screen.dragged = Some(node_id.clone());
                            }
                            rataflow::FlowEvent::NodeDragEnded { .. } => {
                                screen.dragged = None;
                                regroup(&mut flow, &history.now.flow);
                            }
                            _ => {}
                        }
                    }
                    let mut is_linked = false;
                    if let Some(from) = connecting.clone() {
                        is_linked = follow(&mut flow, &from, &event, &response);
                        let is_ours = flow.edge_preview().is_some_and(|p| p.from_node_id == from);
                        if is_linked || !is_ours {
                            connecting = None;
                        }
                    }
                    // Mid-rename the flow holds the caret, which is no step to
                    // come back to.
                    if editing.is_none() && (is_linked || is_edit(&response)) {
                        history.record(&flow, &titles);
                    }
                }
            }
            is_dirty = true;
        }
        #[cfg(feature = "conformance")]
        if let Some(told) = &mut told {
            // Whole, in one write: a reader between two would see half a line.
            let line = format!("{{\"applied\":[{}]}}\n", took.join(","));
            let _ = told.write_all(line.as_bytes());
        }
        if is_dirty {
            paint(
                &mut flow,
                &titles,
                graph,
                &as_opened,
                columns,
                rows,
                editing.as_ref(),
                connecting.as_deref(),
                &mut screen,
            );
        }
    }
}

/// The process that started this one, which changes when that one dies.
fn host() -> u32 {
    #[cfg(unix)]
    return std::os::unix::process::parent_id();
    #[cfg(not(unix))]
    0
}

/// Whether the host that started this canvas is still there.
#[cfg(unix)]
fn is_hosted(started_by: u32) -> bool {
    host() == started_by
}

/// Whether the host that started this canvas is still there.
///
/// Nothing here says whose child a process is, so the host is written an
/// empty line, which it reads as nothing: a host that is gone has closed the
/// pipe, and the write fails.
#[cfg(not(unix))]
fn is_hosted(_: u32) -> bool {
    let mut out = std::io::stdout().lock();
    out.write_all(b"\n").and_then(|()| out.flush()).is_ok()
}

/// Listens on a Unix socket and hands each request's body to the receiver,
/// answering once it has: `listening <path>` on stdout says the socket is
/// there to post to, and the path is answered with too.
///
/// The socket is at `path`, or with none given, in a directory made for it
/// that is its user's alone: a host that cannot make one, having no `mktemp`
/// to run, starts a canvas this way.
///
/// HTTP because that is what a host can speak to a socket, and no more of it
/// than a host sends: a request line, headers, and a body of the length given.
pub fn listen(path: Option<&Path>) -> std::io::Result<(PathBuf, Receiver<String>)> {
    let path = match path {
        Some(path) => path.to_path_buf(),
        None => own_directory()?.join(SOCKET_NAME),
    };
    let (heard, lines) = std::sync::mpsc::channel();
    if let Err(error) = on_socket(&path, heard) {
        forget(&path);
        return Err(error);
    }
    let mut out = std::io::stdout().lock();
    writeln!(out, "listening {}", path.display())?;
    out.flush()?;
    Ok((path, lines))
}

/// What a socket is called in a directory made for it. One letter, because a
/// socket's whole path has about a hundred bytes.
const SOCKET_NAME: &str = "s";

/// How long a directory made for a socket has stood before one nothing
/// listens in is taken for left behind. A canvas binds its socket in the call
/// after the one that makes the directory, so there is no gap to wait out:
/// a minute is for a clock that is wrong, not for a canvas that is slow.
const LEFT_BEHIND_AFTER: Duration = Duration::from_secs(60);

/// Whether `name` is one [`own_directory`] gives: `ligament.` and eight hex
/// digits.
fn is_own_directory(name: &std::ffi::OsStr) -> bool {
    name.to_str()
        .and_then(|name| name.strip_prefix("ligament."))
        .is_some_and(|digits| {
            digits.len() == 8
                && digits
                    .bytes()
                    .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
        })
}

/// Takes away, from under `temp`, what canvases that were killed left: a
/// directory made for a socket, `after` old, that nothing listens in.
///
/// A canvas that ends takes its own ([`forget`]), and one killed cannot. A
/// host could remove it and has no `rm` on every system, so the next canvas
/// does, here, and a host removes nothing. Only what `forget` would take
/// goes: the socket, and the directory when that leaves it empty. Another
/// user's is refused by the system, and that is all that happens.
fn sweep(temp: &Path, after: Duration) {
    let Ok(entries) = std::fs::read_dir(temp) else {
        return;
    };
    for entry in entries.flatten() {
        if !is_own_directory(&entry.file_name()) {
            continue;
        }
        let stood = entry
            .metadata()
            .and_then(|about| about.modified())
            .ok()
            .and_then(|made| made.elapsed().ok());
        if stood.is_none_or(|stood| stood < after) {
            continue;
        }
        let socket = entry.path().join(SOCKET_NAME);
        if !is_listened(&socket) {
            forget(&socket);
        }
    }
}

/// Whether anything takes a connection to the socket at `path`.
#[cfg(unix)]
fn is_listened(path: &Path) -> bool {
    std::os::unix::net::UnixStream::connect(path).is_ok()
}

/// Whether anything takes a connection to the socket at `path`.
#[cfg(windows)]
fn is_listened(path: &Path) -> bool {
    use socket2::{Domain, SockAddr, Socket, Type};
    Socket::new(Domain::UNIX, Type::STREAM, None)
        .and_then(|socket| socket.connect(&SockAddr::unix(path)?))
        .is_ok()
}

/// Nothing listens where there is no socket to listen on; and nothing is
/// taken away either, [`on_socket`] having made nothing.
#[cfg(not(any(unix, windows)))]
fn is_listened(_: &Path) -> bool {
    true
}

/// Makes a directory under the system's temporary one that is its user's
/// alone, as `mktemp -d` would, and answers with it, having first taken away
/// what canvases that were killed left there ([`sweep`]).
///
/// On Windows nothing is set: the temporary directory is inside the user's
/// own, and a directory made there is as private as that one.
fn own_directory() -> std::io::Result<PathBuf> {
    use std::hash::{BuildHasher, Hasher};
    sweep(&std::env::temp_dir(), LEFT_BEHIND_AFTER);
    let mut builder = std::fs::DirBuilder::new();
    let builder = {
        #[cfg(unix)]
        std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
        &mut builder
    };
    loop {
        // A name nothing else has, and no secret: the directory's mode is
        // what keeps others out. Eight digits, the path being short.
        let name = std::collections::hash_map::RandomState::new()
            .build_hasher()
            .finish();
        let dir = std::env::temp_dir().join(format!("ligament.{:08x}", name & 0xffff_ffff));
        match builder.create(&dir) {
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
            made => return made.map(|()| dir),
        }
    }
}

/// Serves a Unix socket at `path`, its owner's alone.
#[cfg(unix)]
fn on_socket(path: &Path, heard: Sender<String>) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let listener = std::os::unix::net::UnixListener::bind(path)?;
    // The directory is what keeps other users out; this is so one made too
    // open does not leave the socket open with it.
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))?;
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let heard = heard.clone();
            std::thread::spawn(move || serve(stream, &heard));
        }
    });
    Ok(())
}

/// Serves a Unix socket at `path`, as open as the directory it is in.
///
/// The standard library has no Unix socket on Windows, so the socket is
/// `socket2`'s; a host posts to it as to any other.
#[cfg(windows)]
fn on_socket(path: &Path, heard: Sender<String>) -> std::io::Result<()> {
    use socket2::{Domain, SockAddr, Socket, Type};
    use std::io::ErrorKind::{ConnectionAborted, ConnectionReset, Interrupted};
    let listener = Socket::new(Domain::UNIX, Type::STREAM, None)?;
    listener.bind(&SockAddr::unix(path)?)?;
    listener.listen(128)?;
    std::thread::spawn(move || {
        loop {
            match listener.accept() {
                Ok((stream, _)) => {
                    let heard = heard.clone();
                    std::thread::spawn(move || serve(stream, &heard));
                }
                // A connection that went before it was taken costs itself.
                Err(error)
                    if matches!(
                        error.kind(),
                        ConnectionAborted | ConnectionReset | Interrupted
                    ) => {}
                Err(_) => return,
            }
        }
    });
    Ok(())
}

#[cfg(not(any(unix, windows)))]
fn on_socket(_: &Path, _: Sender<String>) -> std::io::Result<()> {
    Err(std::io::Error::other("the canvas needs a Unix socket"))
}

/// Takes away the socket a canvas listened on, and the directory it was in
/// when that leaves it empty.
///
/// A host removes neither: a canvas that ends takes its own, a session
/// closed with a canvas open leaves the canvas to notice and go, and what a
/// canvas that was killed left the next one takes ([`sweep`]). The directory
/// goes only empty, so one made for this socket alone goes and any other
/// stays.
pub fn forget(path: &Path) {
    let _ = std::fs::remove_file(path);
    if let Some(dir) = path.parent() {
        let _ = std::fs::remove_dir(dir);
    }
}

/// Answers every request on one connection until it closes.
fn serve(stream: impl std::io::Read + Write, heard: &Sender<String>) {
    let mut reader = std::io::BufReader::new(stream);
    while let Some(body) = request(&mut reader) {
        // Answered only once the loop holds the lines: the answer is what lets
        // the host forget them.
        let status = if heard.send(body).is_ok() {
            "200 OK"
        } else {
            "503 Service Unavailable"
        };
        let out = reader.get_mut();
        let answer = format!("HTTP/1.1 {status}\r\nContent-Length: 0\r\n\r\n");
        if out
            .write_all(answer.as_bytes())
            .and_then(|()| out.flush())
            .is_err()
        {
            return;
        }
    }
}

/// The body of the next request, or nothing once the connection has closed or
/// what arrived is not a request.
fn request(reader: &mut impl std::io::BufRead) -> Option<String> {
    let mut length = None;
    let mut line = String::new();
    loop {
        line.clear();
        if reader.read_line(&mut line).ok()? == 0 {
            return None;
        }
        let header = line.trim_end();
        if header.is_empty() {
            break;
        }
        if let Some((name, value)) = header.split_once(':')
            && name.eq_ignore_ascii_case("content-length")
        {
            length = value.trim().parse::<usize>().ok();
        }
    }
    let mut body = vec![0; length.filter(|&l| l <= MAX_REQUEST)?];
    reader.read_exact(&mut body).ok()?;
    String::from_utf8(body).ok()
}

/// The longest body read. A host sends at most 100,000 characters in a call,
/// so more than this is not a host.
const MAX_REQUEST: usize = 1 << 20;

/// What the host is sent frames as, and the last one sent.
struct Screen {
    painted: String,
    picture: Picture,
    cell_aspect: f64,
    shows_keymap: bool,
    /// What the keymap lists, and the key that saves what is being typed, as
    /// this host has them.
    keys: Vec<(String, String)>,
    saves: String,
    /// The node a drag holds, while one does.
    dragged: Option<String>,
}

/// Draws, and writes the frame only when it differs from the one before.
///
/// The host repaints in place, so an unchanged frame is a wasted write and a
/// wasted blit; a flow has no "has anything moved" to ask instead.
#[expect(clippy::too_many_arguments, reason = "the loop's whole state, drawn")]
fn paint(
    flow: &mut Flow,
    titles: &Titles,
    opened: &Graph,
    was: &HashMap<String, Was>,
    columns: u16,
    rows: u16,
    editing: Option<&Editing>,
    connecting: Option<&str>,
    screen: &mut Screen,
) {
    // Not under a drag: a border that stays put is what shows a node leaving.
    if screen.dragged.is_none() {
        fit_groups(flow);
    }
    // Before the handles, which take their node's border colour.
    let changed = pending(flow, opened, titles, was);
    let marked = show_pending(flow, opened, was, &changed);
    reveal_selection(flow);
    let selected = flow.nodes().find(|n| n.selected).map(|n| n.id.clone());
    let title = selected.as_deref().and_then(|id| titles.get(id));
    let detail = selected
        .as_deref()
        .and_then(|id| titles.details.get(id))
        .map(String::as_str);
    let edge = edge_strip(flow, titles);
    let link = connecting.map(|from| connecting_strip(flow, titles, from));
    let several = several_strip(flow);
    let dropping = screen
        .dragged
        .as_deref()
        .and_then(|id| dropping_strip(flow, titles, id));
    let strip = match (title, &edge) {
        _ if dropping.is_some() => dropping.as_ref().map(|(node, says)| render::Strip {
            title: node,
            detail: Some(says),
            cut: "…",
        }),
        _ if link.is_some() => link.as_ref().map(|(ends, hint)| render::Strip {
            title: ends,
            detail: Some(hint),
            cut: "…",
        }),
        _ if several.is_some() => several.as_ref().map(|(says, hint)| render::Strip {
            title: says,
            detail: Some(hint),
            cut: "…",
        }),
        (Some(title), _) => Some(render::Strip {
            title,
            detail,
            cut: "… d for the rest",
        }),
        (None, Some((ends, label))) => Some(render::Strip {
            title: ends,
            detail: Some(label),
            cut: "…",
        }),
        (None, None) => None,
    };
    let with_detail: Vec<String> = flow
        .nodes()
        .filter(|n| titles.details.contains_key(&n.id))
        .map(|n| n.id.clone())
        .collect();
    let mut drawing = render::in_area_with_strip(flow, columns, rows, strip, &with_detail);
    fade_pending(&mut drawing, flow, &marked);
    // What `s` would send, counted, in the colour the changes are drawn in.
    let note = match changed.count() {
        0 => None,
        1 => Some("1 change · s sends".to_string()),
        n => Some(format!("{n} changes · s sends")),
    };
    if let Some(note) = note {
        let theme = flow.theme;
        render::bar_note(&mut drawing, flow, &note, |along| {
            crate::graph::fade(&theme, along)
        });
    }
    if let Some(open) = editing
        && let Typing::Detail(id) = &open.target
    {
        let name = titles.get(id).map_or(id.as_str(), String::as_str);
        let title = format!(
            " detail of {name} · {} saves · ctrl+r cancels ",
            screen.saves
        );
        render::text_box(&mut drawing, flow, &title, &open.shown());
    }
    if screen.shows_keymap {
        let keys: Vec<(&str, &str)> = screen
            .keys
            .iter()
            .map(|(key, does)| (key.as_str(), does.as_str()))
            .collect();
        render::keymap(&mut drawing, flow, &keys);
    }
    let mode = mode_of(flow, editing.is_some(), screen.dragged.is_some());
    // `<columns> <rows> <mode> <picture>`: packed cells, markup starting
    // `<svg`, or rows starting `[`, neither of which base64 can.
    let picture = match screen.picture {
        Picture::Svg => {
            let palette = flow.theme.palette();
            render::svg::emit(
                &drawing,
                palette.text,
                palette.canvas_bg,
                render::svg::Fit::Fill {
                    cell_aspect: screen.cell_aspect,
                },
            )
        }
        // A grid of cells cannot say a character two cells wide, so a frame
        // with one, a label in Chinese or an emoji, goes as text for as long
        // as it holds one: a host tells the two apart by how a frame starts.
        Picture::Cells if render::cells::holds(&drawing) => render::cells::emit(&drawing).base64,
        Picture::Runs | Picture::Cells => render::runs::emit(&drawing),
    };
    let area = drawing.area;
    let frame = format!("{} {} {mode} {picture}", area.width, area.height);
    if frame == screen.painted {
        return;
    }
    screen.painted = frame;
    let mut out = std::io::stdout().lock();
    // A host reading lines wants each frame now, not when the pipe buffer fills.
    let _ = writeln!(out, "{}", screen.painted);
    let _ = out.flush();
}

/// Turns the one selected edge to point the other way, and says whether it
/// did. In place, under the id it has: turned back, it is the edge the canvas
/// opened with again, and nothing is pending.
fn reverse_selected(flow: &mut Flow) -> bool {
    let mut edges = flow.edges().to_vec();
    let mut selected = edges.iter_mut().filter(|e| e.selected);
    let (Some(edge), None) = (selected.next(), selected.next()) else {
        return false;
    };
    std::mem::swap(&mut edge.source, &mut edge.target);
    // A handle is a source or a target, so neither end can keep the one it
    // had; unnamed, each takes its node's own.
    edge.source_handle = None;
    edge.target_handle = None;
    flow.set_edges(edges).is_ok()
}

/// Whether a node is a group's box: drawn as one, with or without anything in
/// it now. A group every node was dragged out of is still there to drop one
/// into, which "the nodes with something in them" would not say.
fn is_frame(flow: &Flow, id: &str) -> bool {
    flow.node(id).is_some_and(|n| !n.opaque)
}

/// What the canvas is doing, for the host's hint under the picture: which
/// keys and gestures mean something now is the flow's to know.
fn mode_of(flow: &Flow, is_editing: bool, is_dragging: bool) -> &'static str {
    let mut nodes = flow.selected_nodes();
    match (nodes.next(), flow.selected_edges().next()) {
        _ if is_editing => "editing",
        _ if is_dragging => "dragging",
        _ if flow.multi_select_mode => "several",
        (Some(node), _) if is_frame(flow, &node.id) => "group",
        (Some(_), _) => "node",
        (None, Some(_)) => "edge",
        (None, None) => "graph",
    }
}

/// The group a node would be in if it were dropped where it is: the innermost
/// one whose box holds the node's middle, not the node or anything in it.
fn group_under(flow: &Flow, id: &str) -> Option<String> {
    let parent = |id: &str| flow.node(id).and_then(|n| n.parent_id.clone());
    let depth = |id: &str| std::iter::successors(parent(id), |up| parent(up)).count();
    let is_within =
        |inner: &str| std::iter::successors(parent(inner), |up| parent(up)).any(|up| up == id);
    let middle = flow.node_bounds(id)?.center();
    flow.nodes()
        .map(|n| n.id.as_str())
        .filter(|g| *g != id && !is_within(g) && is_frame(flow, g))
        .filter(|g| {
            flow.node_bounds(g)
                .is_some_and(|b| b.contains_point(&middle))
        })
        .max_by_key(|g| depth(g))
        .map(str::to_string)
}

/// Puts what a drag dropped into the group it was dropped in, and takes it
/// out of one it was dropped outside, and says whether it did either.
///
/// By the node's middle: a group's border stays where it is while a node is
/// dragged across it, so where the node is dropped shows which side it is on.
/// What the drag moved is what stands somewhere other than in `before`, the
/// flow as the last step holds it, less what a moved group carried.
fn regroup(flow: &mut Flow, before: &Flow) -> bool {
    let parent = |flow: &Flow, id: &str| flow.node(id).and_then(|n| n.parent_id.clone());
    let moved: Vec<String> = before
        .nodes()
        .filter(|n| {
            let (Some(was), Some(now)) = (before.node_bounds(&n.id), flow.node_bounds(&n.id))
            else {
                return false;
            };
            was.x() != now.x() || was.y() != now.y()
        })
        .map(|n| n.id.clone())
        .collect();
    let is_carried = |id: &str| {
        std::iter::successors(parent(flow, id), |up| parent(flow, up)).any(|up| moved.contains(&up))
    };
    let dropped: Vec<(String, Option<String>)> = moved
        .iter()
        .filter(|id| !is_carried(id))
        .map(|id| (id.clone(), group_under(flow, id)))
        .filter(|(id, into)| *into != parent(flow, id))
        .collect();
    for (id, into) in &dropped {
        // Where it shows, which `set_node_parent` keeps. A refusal names a
        // node that is gone or a group inside the node, and neither is here.
        let _ = flow.set_node_parent(id, into.as_deref());
    }
    !dropped.is_empty()
}

/// Grows each group to hold what is in it, with the room the layout gives one.
///
/// Only grows: a group is as big as the layout made it or a person stretched
/// it by what they put there, and taking a node out is not asking for the
/// rest to be packed. Deepest first, so a group grown is held by the one
/// round it. What it holds stays where it shows, which a group growing left
/// or up moves its own place for.
fn fit_groups(flow: &mut Flow) {
    let parent = |flow: &Flow, id: &str| flow.node(id).and_then(|n| n.parent_id.clone());
    let depth = |flow: &Flow, id: &str| {
        std::iter::successors(parent(flow, id), |up| parent(flow, up)).count()
    };
    let mut groups: Vec<String> = flow
        .nodes()
        .filter(|g| {
            flow.nodes()
                .any(|n| n.parent_id.as_deref() == Some(g.id.as_str()))
        })
        .map(|g| g.id.clone())
        .collect();
    groups.sort_by_key(|id| std::cmp::Reverse(depth(flow, id)));
    let (beside, above, below) = GROUP_PAD;
    for group in groups {
        let held: Vec<(String, rataflow::Rect)> = flow
            .nodes()
            .filter(|n| n.parent_id.as_deref() == Some(group.as_str()))
            .filter_map(|n| Some((n.id.clone(), flow.node_bounds(&n.id)?)))
            .collect();
        let Some(frame) = flow.node_bounds(&group) else {
            continue;
        };
        let least = |of: &dyn Fn(&rataflow::Rect) -> f64| {
            held.iter().map(|(_, b)| of(b)).fold(f64::MAX, f64::min)
        };
        let most = |of: &dyn Fn(&rataflow::Rect) -> f64| {
            held.iter().map(|(_, b)| of(b)).fold(f64::MIN, f64::max)
        };
        // Inside the border and under the name is enough to be left alone,
        // so a group the layout drew is never touched; one that must grow
        // is given the layout's room.
        let (right, bottom) = (frame.x() + frame.width(), frame.y() + frame.height());
        let left = if least(&|b| b.x()) < frame.x() + 1.0 {
            least(&|b| b.x()) - beside
        } else {
            frame.x()
        };
        let top = if least(&|b| b.y()) < frame.y() + 2.0 {
            least(&|b| b.y()) - above
        } else {
            frame.y()
        };
        let right = if most(&|b| b.x() + b.width()) > right - 1.0 {
            most(&|b| b.x() + b.width()) + beside
        } else {
            right
        };
        let bottom = if most(&|b| b.y() + b.height()) > bottom - 1.0 {
            most(&|b| b.y() + b.height()) + below
        } else {
            bottom
        };
        let (by_x, by_y) = (left - frame.x(), top - frame.y());
        if by_x == 0.0
            && by_y == 0.0
            && right == frame.x() + frame.width()
            && bottom == frame.y() + frame.height()
        {
            continue;
        }
        let Some(at) = flow.node(&group).map(|n| n.position) else {
            continue;
        };
        flow.set_node_position(&group, (at.x + by_x, at.y + by_y));
        flow.set_node_dimensions(&group, right - left, bottom - top);
        // Each is placed from the group's corner, which has just moved.
        let back: Vec<(String, rataflow::Position)> = held
            .iter()
            .filter_map(|(id, _)| {
                let at = flow.node(id)?.position;
                Some((
                    id.clone(),
                    rataflow::Position::new(at.x - by_x, at.y - by_y),
                ))
            })
            .collect();
        flow.set_node_positions(back);
    }
}

/// What the strip says while a node is dragged to where a drop would change
/// its group: the node, and what the drop would do.
fn dropping_strip(flow: &Flow, titles: &Titles, dragged: &str) -> Option<(String, String)> {
    let named = |id: &str| titles.get(id).cloned().unwrap_or_else(|| id.to_string());
    let now = flow.node(dragged)?.parent_id.clone();
    let into = group_under(flow, dragged);
    let says = match (&now, &into) {
        (now, into) if now == into => return None,
        (_, Some(into)) => format!("drop to move it into {}", quoted(&named(into))),
        (Some(now), None) => format!("drop to move it out of {}", quoted(&named(now))),
        (None, None) => return None,
    };
    Some((named(dragged), says))
}

/// While `m` holds the selection it is of nodes, which is what several are
/// selected for, to be grouped: an edge selected before or clicked since is
/// let go, so the count the strip gives is of what `g` would take.
fn hold_to_nodes(flow: &mut Flow) {
    if !flow.multi_select_mode {
        return;
    }
    let edges: Vec<String> = flow.selected_edges().map(|e| e.id.clone()).collect();
    for id in edges {
        flow.toggle_edge_selection(&id);
    }
}

/// What the strip says while `m` holds the selection: that it does, and what
/// that costs, since until it ends a press on a node selects it and a drag
/// moves nothing. The frame's mode, `several`, tells the host, which says
/// the ways out.
fn several_strip(flow: &Flow) -> Option<(String, String)> {
    flow.multi_select_mode.then(|| {
        let count = flow.selected_nodes().count();
        (
            format!("selecting several · {count} selected"),
            "a drag moves nothing while selecting several".to_string(),
        )
    })
}

/// What the strip says of a selected edge: its ends, and its label or how to
/// give it one, since nothing else says an edge can be labelled.
fn edge_strip(flow: &Flow, titles: &Titles) -> Option<(String, String)> {
    let edge = flow.edges().iter().find(|e| e.selected)?;
    let named = |id: &str| titles.get(id).cloned().unwrap_or_else(|| id.to_string());
    let ends = format!("{} → {}", named(&edge.source), named(&edge.target));
    let label = edge
        .label
        .as_deref()
        .map(unfold)
        .unwrap_or_else(|| "no label — enter to label".to_string());
    Some((ends, label))
}

/// The graph as it now stands, with what the flow cannot hold merged back in.
///
/// Topology comes off the flow, because that is where it was edited, and
/// titles and classes from beside it. `detail` and `shape` do not live in a
/// flow, so they come from the graph this canvas opened with, matched by id.
fn harvest(flow: &Flow, opened: &Graph, titles: &Titles, classes: &Classes) -> Graph {
    let was: HashMap<&str, &Node> = opened.nodes.iter().map(|n| (n.id.as_str(), n)).collect();
    let nodes = flow
        .nodes()
        .map(|n| {
            let was = was.get(n.id.as_str());
            Node {
                id: n.id.clone(),
                title: titles.get(&n.id).cloned().unwrap_or_else(|| n.id.clone()),
                detail: titles.details.get(&n.id).cloned(),
                class: classes.get(&n.id).cloned().flatten(),
                depends_on: Vec::new(),
                shape: was.and_then(|o| o.shape.clone()),
                paint: was.map(|o| o.paint.clone()).unwrap_or_default(),
                parent: n.parent_id.clone(),
            }
        })
        .collect::<Vec<_>>();
    let opened_edges = opened.edges();
    // Direction, a second arrowhead, stroke and colour are not something the canvas can be asked for, so
    // they are carried across by endpoints. A connection dragged here is an
    // ordinary arrow, which is the right default.
    let was_edge: HashMap<(&str, &str), &Edge> = opened_edges
        .iter()
        .rev()
        .map(|e| ((e.from.as_str(), e.to.as_str()), e))
        .collect();
    let stands = |from: &str, to: &str| {
        flow.edges()
            .iter()
            .any(|e| e.source == from && e.target == to)
    };
    let drawn = flow.edges().iter().map(|e| {
        // One turned round keeps what it was drawn with, unless the link it
        // would take that from still stands and is another.
        let turned = was_edge
            .get(&(e.target.as_str(), e.source.as_str()))
            .filter(|_| !stands(&e.target, &e.source));
        let was = was_edge
            .get(&(e.source.as_str(), e.target.as_str()))
            .or(turned);
        Edge {
            from: e.source.clone(),
            to: e.target.clone(),
            label: e.label.as_deref().map(unfold),
            directed: was.is_none_or(|o| o.directed),
            two_way: was.is_some_and(|o| o.two_way),
            stroke: was.and_then(|o| o.stroke.clone()),
            paint: was.map(|o| o.paint.clone()).unwrap_or_default(),
        }
    });
    Graph {
        direction: opened.direction,
        edges: drawn.collect(),
        nodes,
        classes: opened.classes.clone(),
        title: opened.title.clone(),
        diagram: opened.diagram,
    }
}

/// Every node's class as the graph has it.
fn classes_of(graph: &Graph) -> Classes {
    graph
        .nodes
        .iter()
        .map(|n| (n.id.clone(), n.class.clone()))
        .collect()
}

/// What the person did, and what they were pointing at when they sent it.
///
/// The selection is the answer when the model asked a question as a graph —
/// "which of these?" — and is named whatever else changed, since a selection
/// at the moment of sending is rarely an accident and costs one clause.
fn receipt(now: &Graph, opened: &Graph, flow: &Flow, titles: &Titles) -> String {
    let changes = now.changes_since(opened);
    // A node renamed was selected to be edited, not pointed at, and its clause
    // already names it.
    let edited = |id: &str| {
        let was = opened.nodes.iter().find(|n| n.id == id);
        let is = now.nodes.iter().find(|n| n.id == id);
        match (was, is) {
            (Some(was), Some(is)) => was.title != is.title,
            // Its clause is the one that says it was added.
            (None, Some(_)) => true,
            _ => false,
        }
    };
    let selected: Vec<String> = flow
        .nodes()
        .filter(|n| n.selected && !edited(&n.id))
        .map(|n| quoted(titles.get(&n.id).map_or(n.id.as_str(), String::as_str)))
        .collect();
    match (selected.is_empty(), changes == UNCHANGED) {
        (true, _) => changes,
        (false, true) => format!("selected {}", selected.join(", ")),
        (false, false) => format!("{changes}; selected {}", selected.join(", ")),
    }
}

/// Readies a delete that takes a group: what the group holds stays where it
/// is on screen, in the nearest group around it that is not going too.
///
/// A group is a box drawn around some nodes, and removing the box is not
/// removing them. Done before the delete, because a node is placed relative
/// to its group and keeping it still needs the group's place.
fn dissolve_selected_groups(flow: &mut Flow) {
    let selected: HashSet<String> = flow
        .nodes()
        .filter(|n| n.selected)
        .map(|n| n.id.clone())
        .collect();
    let parent_of = |flow: &Flow, id: &str| {
        flow.nodes()
            .find(|n| n.id == id)
            .and_then(|n| n.parent_id.clone())
    };
    for group in &selected {
        let held: Vec<String> = flow
            .nodes()
            .filter(|n| n.parent_id.as_deref() == Some(group.as_str()) && !n.selected)
            .map(|n| n.id.clone())
            .collect();
        if held.is_empty() {
            continue;
        }
        let mut up = parent_of(flow, group);
        while let Some(id) = up.clone().filter(|id| selected.contains(id)) {
            up = parent_of(flow, &id);
        }
        for id in held {
            // A refusal names a node that is not there or a cycle, and moving
            // up through groups that exist can make neither.
            let _ = flow.set_node_parent(&id, up.as_deref());
        }
    }
}

/// The key an event carries, if it could be text.
fn typed(event: &Event) -> Option<String> {
    match event {
        Event::Key { key, mods } if !mods.ctrl && !mods.alt => Some(key.clone()),
        _ => None,
    }
}

/// The key an event is to a line of text being typed: what [`typed`] says, and
/// the chords a shell edits a line with, which are no text and no command of
/// the graph's.
fn line_key(event: &Event) -> Option<String> {
    match event {
        Event::Key { key, mods } if mods.ctrl && !mods.alt => match key.as_str() {
            "a" | "e" | "u" | "k" | "w" | "r" => Some(format!("ctrl+{key}")),
            "b" => Some("left".to_string()),
            "f" => Some("right".to_string()),
            "backspace" => Some("ctrl+w".to_string()),
            _ => None,
        },
        _ => typed(event),
    }
}

/// Handles a key as text, and says whether it was taken.
///
/// [`EDIT_KEY`] with exactly one node selected starts, and keeps what was typed;
/// `esc` gives it up for what was there before. In between every key is the
/// line's (`Editing::key`), which is why the graph's own keymap is unreachable
/// while a title is open: the alternative being that typing `o` in a name jumps
/// the camera.
///
/// A host that keeps Escape for itself never delivers it: [`GIVE_UP_KEY`] is the
/// chord there, and the host says `cancel` when it sees the person typing
/// somewhere else, which is where Escape sent them.
fn edit(
    flow: &mut Flow,
    editing: &mut Option<Editing>,
    titles: &mut Titles,
    classes: &Classes,
    key: &str,
    look: &Look,
) -> bool {
    let Some(open) = editing.as_mut() else {
        if key != EDIT_KEY && key != DETAIL_KEY {
            return false;
        }
        let selected: Vec<String> = flow
            .nodes()
            .filter(|n| n.selected)
            .map(|n| n.id.clone())
            .collect();
        let edges: Vec<String> = flow
            .edges()
            .iter()
            .filter(|e| e.selected)
            .map(|e| e.id.clone())
            .collect();
        // The caret opens where the text ends, so pressing the edit key by
        // accident costs a keystroke rather than a label.
        let (target, text) = match (selected.as_slice(), edges.as_slice()) {
            ([node_id], _) if key == DETAIL_KEY => (
                Typing::Detail(node_id.clone()),
                titles.details.get(node_id).cloned().unwrap_or_default(),
            ),
            _ if key == DETAIL_KEY => return false,
            ([node_id], _) => (
                Typing::Title(node_id.clone()),
                titles.get(node_id).cloned().unwrap_or_default(),
            ),
            ([], [edge_id]) => (
                Typing::Label(edge_id.clone()),
                flow.edge(edge_id)
                    .and_then(|e| e.label.as_deref().map(unfold))
                    .unwrap_or_default(),
            ),
            _ => return false,
        };
        let open = Editing::on(target, text);
        show_typing(flow, &open, classes, look);
        *editing = Some(open);
        return true;
    };
    match key {
        "esc" | GIVE_UP_KEY | EDIT_KEY => {
            // Given up, it ends as it would kept, on the text it began with: a
            // node added and never named still goes, in `named`.
            if key != EDIT_KEY {
                open.text = open.was.clone();
            }
            let typed = open.kept();
            match &open.target {
                Typing::Title(id) => {
                    let prefix = prefix_for(classes, id);
                    show(flow, id, &typed, &prefix, look);
                    titles.insert(id.clone(), typed);
                }
                // An edge with nothing to say has no label at all.
                Typing::Label(id) => {
                    let drawn = (!typed.is_empty()).then(|| fold(&typed, look.max_label));
                    flow.set_edge_label(id, drawn);
                }
                Typing::Detail(id) if typed.is_empty() => {
                    titles.details.remove(id);
                }
                Typing::Detail(id) => {
                    titles.details.insert(id.clone(), typed);
                }
            }
            *editing = None;
            return true;
        }
        // A key that means nothing to a line of text is swallowed all the same,
        // so `up` does not move the selection out from under the title.
        other => {
            if !open.key(other) {
                return true;
            }
        }
    }
    show_typing(flow, open, classes, look);
    true
}

/// Draws the text being typed where it will end up, the caret where it stands.
fn show_typing(flow: &mut Flow, open: &Editing, classes: &Classes, look: &Look) {
    let shown = open.shown();
    match &open.target {
        Typing::Title(id) => show(flow, id, &shown, &prefix_for(classes, id), look),
        Typing::Label(id) => flow.set_edge_label(id, Some(fold(&shown, look.max_label))),
        // Typed in a box over the frame, in `paint`: nothing in the flow holds it.
        Typing::Detail(_) => {}
    }
}

/// Types pasted text into the title or label being typed, and says whether there
/// was one. Control characters are dropped, so a pasted line break cannot end
/// up inside a title.
fn paste(
    flow: &mut Flow,
    editing: &mut Option<Editing>,
    classes: &Classes,
    text: &str,
    look: &Look,
) -> bool {
    let Some(open) = editing.as_mut() else {
        return false;
    };
    let clean: String = text.chars().filter(|c| !c.is_control()).collect();
    open.insert(&clean);
    show_typing(flow, open, classes, look);
    true
}

/// Adds a node with its name open: connected from the selected node if exactly
/// one is selected, and otherwise on its own in the middle of the view.
///
/// It stays out of the history until it is named, in [`named`]. An id the graph
/// opened with is not reused, even after a delete: the send would read the new
/// node as the old one changed.
fn add(
    flow: &mut Flow,
    editing: &mut Option<Editing>,
    titles: &mut Titles,
    classes: &Classes,
    opened: &Graph,
    runs: Direction,
    look: &Look,
) {
    let selected: Vec<String> = flow
        .nodes()
        .filter(|n| n.selected)
        .map(|n| n.id.clone())
        .collect();
    let from = match selected.as_slice() {
        [only] => Some(only.clone()),
        _ => None,
    };
    let selected_before = selected.clone();
    let id = fresh_id(flow, opened);
    let (x, y) = free_place(flow, from.as_deref(), runs, look);

    // Beside the node it is added from, so in the group that one is in.
    let group = from
        .as_deref()
        .and_then(|id| flow.node(id))
        .and_then(|n| n.parent_id.clone());
    let mut node = rataflow::Node::from_text(id.as_str(), (x, y), "");
    node.content.border_type = crate::graph::border_of(None);
    if flow.add_node(node).is_err() {
        return;
    }
    // After it is added where it shows, which keeps it there.
    let _ = flow.set_node_parent(&id, group.as_deref());
    if let Some(source) = from {
        flow.add_edge_from_connection(
            rataflow::Connection {
                source,
                source_handle: None,
                target: id.clone(),
                target_handle: None,
            },
            crate::route::Line::default(),
        );
    }
    bring_into_view(flow, x, y, look);
    flow.clear_selection();
    flow.select_node(&id);
    titles.insert(id, String::new());
    edit(flow, editing, titles, classes, EDIT_KEY, look);
    if let Some(open) = editing {
        open.selected_before = selected_before;
    }
}

/// An id for a new node. One the graph opened with is not reused, even after
/// a delete: the send would read the new node as the old one changed.
fn fresh_id(flow: &Flow, opened: &Graph) -> String {
    let is_taken = |id: &str| flow.node(id).is_some() || opened.nodes.iter().any(|n| n.id == id);
    (1..)
        .map(|i| format!("n{i}"))
        .find(|id| !is_taken(id))
        .expect("the numbers do not run out")
}

/// Draws a group round the selected nodes, with its name open to type, and
/// says whether it did.
///
/// Round nodes that sit side by side, in one group or in none, and the new
/// group sits there with them: a box round nodes of two groups would have to
/// take them out of one. Like a node from `a`, it stays out of the history
/// until it is named, and never named it is gone.
fn group(
    flow: &mut Flow,
    editing: &mut Option<Editing>,
    titles: &mut Titles,
    classes: &Classes,
    opened: &Graph,
    look: &Look,
) -> bool {
    let selected: Vec<String> = flow.selected_nodes().map(|n| n.id.clone()).collect();
    let parent = |id: &str| flow.node(id).and_then(|n| n.parent_id.clone());
    let is_carried = |id: &str| {
        std::iter::successors(parent(id), |up| parent(up)).any(|up| selected.contains(&up))
    };
    // What the box is drawn round: not a node inside a group that is too.
    let held: Vec<String> = selected
        .iter()
        .filter(|id| !is_carried(id))
        .cloned()
        .collect();
    let Some(first) = held.first() else {
        return false;
    };
    let around = parent(first);
    if held.iter().any(|id| parent(id) != around) {
        return false;
    }
    let boxes: Vec<rataflow::Rect> = held.iter().filter_map(|id| flow.node_bounds(id)).collect();
    let least = |of: &dyn Fn(&rataflow::Rect) -> f64| boxes.iter().map(of).fold(f64::MAX, f64::min);
    let most = |of: &dyn Fn(&rataflow::Rect) -> f64| boxes.iter().map(of).fold(f64::MIN, f64::max);
    let (left, top) = (least(&|b| b.x()), least(&|b| b.y()));
    let (right, bottom) = (most(&|b| b.x() + b.width()), most(&|b| b.y() + b.height()));
    let (beside, above, below) = GROUP_PAD;

    let id = fresh_id(flow, opened);
    let mut node = opened.group_node(
        &Node {
            id: id.clone(),
            title: String::new(),
            detail: None,
            class: None,
            depends_on: Vec::new(),
            shape: None,
            paint: Default::default(),
            parent: None,
        },
        &flow.theme,
    );
    node.position = rataflow::Position::new(left - beside, top - above);
    node.width = right - left + 2.0 * beside;
    node.height = bottom - top + above + below;
    if flow.add_node(node).is_err() {
        return false;
    }
    // Each where it shows, which `set_node_parent` keeps: the box into the
    // group its nodes were in, then the nodes into the box.
    let _ = flow.set_node_parent(&id, around.as_deref());
    for held in &held {
        let _ = flow.set_node_parent(held, Some(&id));
    }
    // Several were selected to be grouped, and are. Left on, selecting
    // several keeps every press for the selection, and no node can be dragged.
    flow.multi_select_mode = false;
    flow.clear_selection();
    flow.select_node(&id);
    titles.insert(id, String::new());
    edit(flow, editing, titles, classes, EDIT_KEY, look);
    if let Some(open) = editing {
        open.selected_before = selected;
    }
    true
}

/// The room a new node may come to fill: as wide as a name can wrap at.
fn new_node_size(look: &Look) -> (f64, f64) {
    (look.max_label as f64 + 2.0, 3.0)
}

/// Where a new node goes: past `from`, the way the graph is drawn to run, or the
/// middle of the view. Then along the other axis until nothing is in its way, so
/// its name has room to grow.
///
/// `runs` rather than the edges' own directions, whose sum a loop's back edges
/// can turn against the graph, and then the arrow points backwards.
fn free_place(flow: &Flow, from: Option<&str>, runs: Direction, look: &Look) -> (f64, f64) {
    let (width, height) = new_node_size(look);
    let from_box = from.and_then(|id| flow.node_bounds(id));
    let (mut x, mut y) = match &from_box {
        Some(b) => match runs {
            Direction::LeftToRight => (b.x() + b.width() + ADD_GAP, b.y()),
            Direction::RightToLeft => (b.x() - width - ADD_GAP, b.y()),
            Direction::TopToBottom => (b.x(), b.y() + b.height() + ADD_GAP),
            Direction::BottomToTop => (b.x(), b.y() - height - ADD_GAP),
        },
        None => {
            let area = flow.canvas_area();
            let middle = flow.viewport.canvas_to_world(rataflow::Position::new(
                f64::from(area.width) / 2.0,
                f64::from(area.height) / 2.0,
            ));
            (middle.x, middle.y)
        }
    };
    let is_free = |x: f64, y: f64| {
        flow.nodes().all(|n| {
            flow.node_bounds(&n.id).is_none_or(|b| {
                x + width + 1.0 <= b.x()
                    || b.x() + b.width() + 1.0 <= x
                    || y + height + 1.0 <= b.y()
                    || b.y() + b.height() + 1.0 <= y
            })
        })
    };
    // More steps than a pane has rows or a graph has room to be crowded in.
    for _ in 0..256 {
        if is_free(x, y) {
            break;
        }
        if runs.is_vertical() {
            x += width + 1.0;
        } else {
            y += height + 1.0;
        }
    }
    (x, y)
}

/// Moves the camera the least that shows a new node's room, since the person is
/// about to type into it.
fn bring_into_view(flow: &mut Flow, x: f64, y: f64, look: &Look) {
    let (width, height) = new_node_size(look);
    let area = flow.canvas_area();
    let zoom = flow.viewport.zoom;
    let shift = |start: f64, size: f64, room: f64| {
        let end = start + size;
        if start < 0.0 || size > room {
            -start
        } else if end > room {
            room - end
        } else {
            0.0
        }
    };
    flow.viewport.x += shift(
        x * zoom + flow.viewport.x,
        width * zoom,
        f64::from(area.width),
    );
    flow.viewport.y += shift(
        y * zoom + flow.viewport.y,
        height * zoom,
        f64::from(area.height),
    );
}

/// Puts `text` in the node and resizes the box around it.
///
/// Dimensions are explicit in rataflow — nothing measures itself — so a title
/// that grew past its border stays clipped until someone says otherwise.
fn show(flow: &mut Flow, node_id: &str, text: &str, prefix: &str, look: &Look) {
    // A group's size is what it holds, so a rename or a mark changes its
    // name, one line at its top-left, and only widens the box to fit it.
    if is_frame(flow, node_id) {
        let name = format!("{prefix}{}", text.replace('\n', " "));
        // At least as wide as its name with a cell either side, inside the
        // border, as the layout makes one.
        let room = (crate::graph::columns(&name) + 4) as f64;
        if let Some(content) = flow.node_content_mut(node_id) {
            content.text = TextContent::from(name).text;
        }
        if let Some(now) = flow.node(node_id).filter(|n| n.width < room) {
            let height = now.height;
            flow.set_node_dimensions(node_id, room, height);
        }
        return;
    }
    let label = crate::graph::wrap(&format!("{prefix}{text}"), look.max_label);
    // The text only: the content also carries the shape's border and the
    // colours, which a new `TextContent` would drop.
    if let Some(content) = flow.node_content_mut(node_id) {
        content.text = TextContent::from(label.clone()).text;
    }
    // Sized as `Node::from_text` sizes one: the widest line plus its borders,
    // and a row per line.
    let width = label.lines().map(crate::graph::columns).max().unwrap_or(1) as f64 + 2.0;
    let height = label.lines().count().max(1) as f64 + 2.0;
    flow.set_node_dimensions(node_id, width.max(3.0), height);
    widen_for_loop(flow, node_id);
}

/// Widens a node with an edge back to itself to the least a drawing gives
/// one, so a loop made or kept here has the two ends it is sent back with.
fn widen_for_loop(flow: &mut Flow, node_id: &str) {
    let loops = flow
        .edges()
        .iter()
        .any(|e| e.source == node_id && e.target == node_id);
    let narrow = flow
        .node(node_id)
        .filter(|n| loops && n.width < crate::graph::LOOP_WIDTH)
        .map(|n| n.height);
    if let Some(height) = narrow {
        flow.set_node_dimensions(node_id, crate::graph::LOOP_WIDTH, height);
    }
}

/// The glyph a node is drawn with, from the class it has now.
fn prefix_for(classes: &Classes, node_id: &str) -> String {
    prefix_of(classes.get(node_id).and_then(|c| c.as_deref()))
}

/// Shows the selected node's handles and hides everyone else's.
///
/// Handles are drawn as the border they sit on, so nothing says a connection
/// can start there. Revealing them on the selection alone teaches the gesture
/// when it is relevant and costs nothing the rest of the time. `None` restores
/// the theme's own handle glyph.
fn reveal_selection(flow: &mut Flow) {
    let nodes: Vec<(String, bool)> = flow.nodes().map(|n| (n.id.clone(), n.selected)).collect();
    for (id, is_selected) in nodes {
        let hidden = crate::graph::hidden_handle(flow, &id);
        flow.set_handle_styles(&id, if is_selected { None } else { hidden });
    }
}

/// Every complete line of a request's body, as `(seq, command)`.
///
/// A trailing line with no newline is dropped: a body ends each line with one,
/// so half a command is not one the host sent.
fn commands(text: &str) -> Vec<(u64, Command)> {
    let mut out = Vec::new();
    for line in text.split_inclusive('\n') {
        if !line.ends_with('\n') {
            break;
        }
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let mut words = line.split_whitespace();
        let Some(seq) = words.next().and_then(|w| w.parse::<u64>().ok()) else {
            continue;
        };
        // Text is sent as a JSON string, the one form that keeps its spaces:
        // split into words, two typed together would come back as one.
        let quoted = line
            .split_once(char::is_whitespace)
            .and_then(|(_, rest)| rest.trim_start().strip_prefix("paste "))
            .and_then(|text| serde_json::from_str::<String>(text.trim()).ok());
        if let Some(text) = quoted {
            if !text.is_empty() {
                out.push((seq, Command::Paste(text)));
            }
            continue;
        }
        if let Some(command) = parse(words) {
            out.push((seq, command));
        }
    }
    out
}

/// One command, or nothing when the verb or its arguments make no sense.
fn parse<'a>(mut words: impl Iterator<Item = &'a str>) -> Option<Command> {
    match words.next()? {
        "quit" => Some(Command::Quit),
        "cancel" => Some(Command::Cancel),
        // The rest of the line, its words joined by single spaces: a
        // command is one line.
        "paste" => {
            let text = words.collect::<Vec<_>>().join(" ");
            (!text.is_empty()).then_some(Command::Paste(text))
        }
        "resize" => {
            let columns = words.next()?.parse().ok()?;
            let rows = words.next()?.parse().ok()?;
            Some(Command::Resize { columns, rows })
        }
        "key" => {
            let key = words.next()?.to_string();
            Some(Command::Input(Event::Key {
                key,
                mods: mods(words),
            }))
        }
        "pointer" => {
            let action = match words.next()? {
                "down" => crate::input::PointerAction::Down,
                "drag" => crate::input::PointerAction::Drag,
                "up" => crate::input::PointerAction::Up,
                "moved" => crate::input::PointerAction::Moved,
                "scrollup" => crate::input::PointerAction::ScrollUp,
                "scrolldown" => crate::input::PointerAction::ScrollDown,
                _ => return None,
            };
            let button = match words.next()? {
                "right" => crate::input::Button::Right,
                "middle" => crate::input::Button::Middle,
                _ => crate::input::Button::Left,
            };
            let x = words.next()?.parse().ok()?;
            let y = words.next()?.parse().ok()?;
            Some(Command::Input(Event::Pointer {
                action,
                button,
                x,
                y,
                mods: mods(words),
            }))
        }
        _ => None,
    }
}

/// Modifier words in any order; anything else is ignored.
fn mods<'a>(words: impl Iterator<Item = &'a str>) -> crate::input::Mods {
    let mut mods = crate::input::Mods::default();
    for word in words {
        match word {
            "ctrl" => mods.ctrl = true,
            "shift" => mods.shift = true,
            "alt" => mods.alt = true,
            _ => {}
        }
    }
    mods
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::input::{Button, PointerAction};

    /// A canvas on `source` with `id` selected, as `run` would set one up.
    fn opened(source: &str, id: &str) -> (Graph, Flow, Titles, Look) {
        let graph = crate::read(source).unwrap().graph;
        let look = Look::default();
        let mut flow = graph.to_flow(&look).unwrap();
        flow.select_node(id);
        let titles = Titles::of(&graph);
        (graph, flow, titles, look)
    }

    #[test]
    fn a_half_written_last_line_waits_for_the_next_read() {
        let got = commands("1 key a\n2 pointer do");
        assert_eq!(got.len(), 1, "{got:?}");
        assert_eq!(got[0].0, 1);
    }

    #[test]
    fn a_pointer_line_carries_its_button_position_and_modifiers() {
        let got = commands("7 pointer drag left 12 4 shift\n");
        let Command::Input(Event::Pointer {
            action,
            button,
            x,
            y,
            mods,
        }) = &got[0].1
        else {
            panic!("{got:?}");
        };
        assert_eq!(*action, PointerAction::Drag);
        assert_eq!(*button, Button::Left);
        assert_eq!((*x, *y), (12, 4));
        assert!(mods.shift && !mods.ctrl);
    }

    #[test]
    fn an_unreadable_verb_costs_its_line_and_nothing_else() {
        let got = commands("1 nonsense\n2 key b\n");
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].0, 2);
    }

    /// A node's hidden handle is drawn as its own border: a thin line in a
    /// store's thick border cut into it.
    #[test]
    fn hidden_handles_are_the_border_they_sit_on() {
        let (_, mut flow, _, _) = opened("flowchart TB\n db[(store)] --> b[next]\n", "b");
        reveal_selection(&mut flow);
        let drawn = render::text::emit(&render::in_area(&mut flow, 40, 12));
        let top = drawn.lines().find(|l| l.contains('┏')).expect("the store");
        assert!(!top.contains('─'), "{drawn}");
    }

    const CHAIN: &str = "flowchart LR\n a[a] --> b[b]\n b --> c[c]\n";

    /// A key as the loop hands it to the flow.
    fn press(flow: &mut Flow, key: &str) -> rataflow::EventResponse {
        let event = Event::Key {
            key: key.into(),
            mods: Default::default(),
        };
        let response = event.apply_to(flow);
        crate::input::settle(flow, &response);
        response
    }

    /// Types `more` onto the selected node's name, and commits it.
    fn rename(flow: &mut Flow, titles: &mut Titles, classes: &Classes, look: &Look, more: &str) {
        let mut editing = None;
        let mut keys = vec!["enter".to_string()];
        keys.extend(more.chars().map(String::from));
        keys.push("enter".to_string());
        for key in keys {
            assert!(edit(flow, &mut editing, titles, classes, &key, look));
        }
    }

    /// What is sent if the person sends now.
    fn sent(flow: &Flow, graph: &Graph, titles: &Titles, classes: &Classes) -> String {
        harvest(flow, graph, titles, classes).to_mermaid()
    }

    #[test]
    fn undo_brings_back_a_deleted_node_and_its_edges_and_redo_removes_them() {
        let (graph, mut flow, mut titles, _) = opened(CHAIN, "b");
        let classes = classes_of(&graph);
        let mut history = History::new(&flow, &titles);
        let before = sent(&flow, &graph, &titles, &classes);

        let response = press(&mut flow, "delete");
        assert!(is_edit(&response));
        history.record(&flow, &titles);
        let gone = sent(&flow, &graph, &titles, &classes);
        assert_ne!(gone, before);

        assert!(history.undo(&mut flow, &mut titles));
        assert_eq!(sent(&flow, &graph, &titles, &classes), before);
        assert_eq!(flow.edges().len(), 2);

        assert!(history.redo(&mut flow, &mut titles));
        assert_eq!(sent(&flow, &graph, &titles, &classes), gone);
    }

    /// A rename lives beside the flow as well as on it, so going back has to
    /// reach both: what is drawn and what is sent.
    #[test]
    fn undo_takes_back_a_rename_as_drawn_and_as_sent() {
        let (graph, mut flow, mut titles, look) = opened(CHAIN, "b");
        let classes = classes_of(&graph);
        let mut history = History::new(&flow, &titles);
        let before = sent(&flow, &graph, &titles, &classes);
        let label = |flow: &Flow| {
            let b = flow.nodes().find(|n| n.id == "b").unwrap();
            b.content.text.to_string()
        };

        rename(&mut flow, &mut titles, &classes, &look, "xy");
        history.record(&flow, &titles);
        assert_eq!(titles["b"], "bxy");
        assert_eq!(label(&flow), "bxy");

        assert!(history.undo(&mut flow, &mut titles));
        assert_eq!(titles["b"], "b");
        assert_eq!(label(&flow), "b");
        assert_eq!(sent(&flow, &graph, &titles, &classes), before);
    }

    /// The loop's part for a key while a link is under way.
    fn aim_with(flow: &mut Flow, from: &str, key: &str) {
        let event = Event::Key {
            key: key.into(),
            mods: Default::default(),
        };
        let response = event.apply_to(flow);
        assert!(!follow(flow, from, &event, &response), "a key only aims");
    }

    /// The whole of it by key: `e` on a node, the selection moved to another,
    /// `enter`. No handle is pressed, which is the one-cell target this is for.
    #[test]
    fn a_link_is_made_by_key_from_the_selected_node_to_the_next_one_selected() {
        let (graph, mut flow, titles, _) = opened(CHAIN, "a");
        let from = begin_connecting(&mut flow).expect("a is selected");
        assert_eq!(from, "a");
        let said = |flow: &Flow| connecting_strip(flow, &titles, "a");
        assert_eq!(said(&flow).0, "a → …");

        // b is already joined to a, and says so; c is not.
        aim_with(&mut flow, "a", "tab");
        assert_eq!(said(&flow).0, "a → b");
        assert!(said(&flow).1.starts_with("already connected"));
        assert!(!finish_connecting(&mut flow, "a"));
        aim_with(&mut flow, "a", "tab");
        assert_eq!(said(&flow).0, "a → c");
        assert!(said(&flow).1.starts_with("enter to connect"));

        assert!(finish_connecting(&mut flow, "a"));
        assert!(flow.edge_preview().is_none());
        assert!(flow.nodes().any(|n| n.id == "a" && n.selected));
        let now = harvest(&flow, &graph, &titles, &classes_of(&graph));
        assert_eq!(now.changes_since(&graph), "connected `a` to `c`");
    }

    /// A link aimed back at its own start is a loop: half of what a state
    /// machine says, and until rataflow took one, nothing the canvas could
    /// make. Its node widens to hold both of the loop's ends.
    #[test]
    fn a_link_aimed_at_its_own_start_is_a_loop() {
        let (graph, mut flow, titles, _) = opened(CHAIN, "a");
        begin_connecting(&mut flow).expect("a is selected");
        aim(&mut flow, "a");
        let said = connecting_strip(&flow, &titles, "a");
        assert_eq!(said.0, "a → a");
        assert!(said.1.starts_with("enter to connect"), "{}", said.1);

        assert!(finish_connecting(&mut flow, "a"));
        assert_eq!(flow.node("a").unwrap().width, crate::graph::LOOP_WIDTH);
        let now = harvest(&flow, &graph, &titles, &classes_of(&graph));
        assert_eq!(now.changes_since(&graph), "connected `a` to `a`");

        // And only one: a second is the link that is already there.
        begin_connecting(&mut flow).expect("a is selected");
        aim(&mut flow, "a");
        assert!(!finish_connecting(&mut flow, "a"));
    }

    /// A click on a node is where the link goes, with no `enter` after it.
    #[test]
    fn a_click_on_a_node_ends_a_link_started_by_key() {
        let (graph, mut flow, titles, _) = opened(CHAIN, "a");
        render::in_area(&mut flow, 60, 12);
        let from = begin_connecting(&mut flow).unwrap();
        let c = flow.node_bounds("c").unwrap();
        let at = flow.viewport.world_to_canvas(rataflow::Position::new(
            c.x() + c.width() / 2.0,
            c.y() + c.height() / 2.0,
        ));
        let mut is_linked = false;
        for action in [PointerAction::Down, PointerAction::Up] {
            let event = Event::Pointer {
                action,
                button: Button::Left,
                x: at.x as u16,
                y: at.y as u16,
                mods: Default::default(),
            };
            let response = event.apply_to(&mut flow);
            crate::input::settle(&mut flow, &response);
            is_linked |= follow(&mut flow, &from, &event, &response);
        }
        assert!(is_linked);
        let now = harvest(&flow, &graph, &titles, &classes_of(&graph));
        assert_eq!(now.changes_since(&graph), "connected `a` to `c`");
    }

    #[test]
    fn a_link_given_up_adds_nothing_and_selects_its_start_again() {
        let (graph, mut flow, titles, _) = opened(CHAIN, "a");
        let from = begin_connecting(&mut flow).unwrap();
        aim_with(&mut flow, &from, "tab");
        aim_with(&mut flow, &from, "tab");
        stop_connecting(&mut flow, &from);
        assert!(flow.edge_preview().is_none());
        assert!(flow.nodes().any(|n| n.id == "a" && n.selected));
        assert!(!flow.nodes().any(|n| n.id == "c" && n.selected));
        let now = harvest(&flow, &graph, &titles, &classes_of(&graph));
        assert_eq!(now.changes_since(&graph), UNCHANGED);
    }

    /// A link made and taken back is no change: the send says nothing of it.
    #[test]
    fn a_link_made_by_key_and_undone_is_not_in_what_is_sent() {
        let (graph, mut flow, mut titles, _) = opened(CHAIN, "a");
        let classes = classes_of(&graph);
        let mut history = History::new(&flow, &titles);
        let before = sent(&flow, &graph, &titles, &classes);

        let from = begin_connecting(&mut flow).unwrap();
        aim_with(&mut flow, &from, "tab");
        aim_with(&mut flow, &from, "tab");
        assert!(finish_connecting(&mut flow, &from));
        history.record(&flow, &titles);
        assert_ne!(sent(&flow, &graph, &titles, &classes), before);

        assert!(history.undo(&mut flow, &mut titles));
        assert_eq!(sent(&flow, &graph, &titles, &classes), before);
        let now = harvest(&flow, &graph, &titles, &classes);
        assert_eq!(receipt(&now, &graph, &flow, &titles), "selected `a`");
        assert!(flow.edge_preview().is_none());
    }

    /// The pointer pressed on `from`, moved a cell at a time to `to`, and let go.
    fn drag(flow: &mut Flow, from: (i32, i32), to: (i32, i32)) -> Vec<rataflow::EventResponse> {
        let at = |action, (x, y): (i32, i32)| Event::Pointer {
            action,
            button: Button::Left,
            x: x.max(0) as u16,
            y: y.max(0) as u16,
            mods: Default::default(),
        };
        let steps = (to.0 - from.0).abs().max((to.1 - from.1).abs()).max(1);
        let mut events = vec![at(PointerAction::Down, from)];
        for i in 1..=steps {
            let along = |a: i32, b: i32| a + (b - a) * i / steps;
            events.push(at(
                PointerAction::Drag,
                (along(from.0, to.0), along(from.1, to.1)),
            ));
        }
        events.push(at(PointerAction::Up, to));
        events
            .into_iter()
            .map(|event| {
                let response = event.apply_to(flow);
                crate::input::settle(flow, &response);
                response
            })
            .collect()
    }

    /// The cell a world point is drawn in.
    fn cell(flow: &Flow, x: f64, y: f64) -> (i32, i32) {
        let at = flow.viewport.world_to_canvas(rataflow::Position::new(x, y));
        (at.x.floor() as i32, at.y.floor() as i32)
    }

    /// A label typed on a link that is dotted, thick, plain or two-way leaves
    /// the link as it was drawn: the send says relabelled, and nothing else.
    #[test]
    fn a_label_typed_on_a_styled_link_keeps_its_style() {
        let source = "flowchart LR\n a[a] -.-> b[b]\n a --- c[c]\n a <--> d[d]\n a ==> e[e]\n";
        let (graph, mut flow, mut titles, look) = opened(source, "missing");
        let classes = classes_of(&graph);
        let mut history = History::new(&flow, &titles);
        let ids: Vec<String> = flow.edges().iter().map(|e| e.id.clone()).collect();
        for id in &ids {
            flow.clear_selection();
            flow.select_edge(id);
            let keys = ["enter", "o", "k", "enter"];
            typed_into(&mut history, &mut flow, &mut titles, &classes, &look, &keys);
        }
        let now = harvest(&flow, &graph, &titles, &classes);
        let said = now.changes_since(&graph);
        assert_eq!(said, "4 edges relabelled");
        let text = now.to_mermaid();
        for link in ["-.->|ok|", "---|ok|", "<-->|ok|", "==>|ok|"] {
            assert!(text.contains(link), "{link} is not in {text}");
        }
        let back = crate::read(&text).unwrap().graph;
        assert_eq!(back.changes_since(&now), UNCHANGED);
    }

    /// A group has a detail like any node, and keeps its box and what it holds.
    #[test]
    fn d_gives_a_group_a_detail() {
        let (graph, mut flow, mut titles, look) = opened(GROUPED, "ci");
        let before = flow.node_bounds("ci").unwrap();
        let classes = classes_of(&graph);
        let mut history = History::new(&flow, &titles);
        let keys = ["d", "j", "o", "b", "enter"];
        typed_into(&mut history, &mut flow, &mut titles, &classes, &look, &keys);
        assert_eq!(flow.node_bounds("ci").unwrap(), before);
        let now = harvest(&flow, &graph, &titles, &classes);
        assert_eq!(now.changes_since(&graph), "edited the detail of `CI`");
        let back = crate::read(&now.to_mermaid()).unwrap().graph;
        let ci = back.nodes.iter().find(|n| n.id == "ci").unwrap();
        assert_eq!(ci.detail.as_deref(), Some("job"));
        assert_eq!(back.changes_since(&now), UNCHANGED);
    }

    /// A pane of any size draws: the strip, the keys and the detail box each
    /// fit what room there is, down to a single cell.
    #[test]
    fn a_pane_too_small_for_its_parts_still_draws() {
        let (_, mut flow, _, _) = opened(CHAIN, "b");
        let long = "reads the source and hands back tokens ".repeat(6);
        for columns in [1, 2, 5, 20, 60] {
            for rows in 1..=9 {
                let strip = render::Strip {
                    title: "b",
                    detail: Some(&long),
                    cut: "… d for the rest",
                };
                let marked = ["b".to_string()];
                let mut drawing =
                    render::in_area_with_strip(&mut flow, columns, rows, Some(strip), &marked);
                render::text_box(&mut drawing, &flow, " detail of b ", &long);
                let listed = crate::keys::Bindings::default().listed();
                let keys: Vec<(&str, &str)> = listed
                    .iter()
                    .map(|(key, does)| (key.as_str(), does.as_str()))
                    .collect();
                render::keymap(&mut drawing, &flow, &keys);
                let drawn = render::text::emit(&drawing);
                assert!(drawn.lines().count() <= rows as usize, "{columns}x{rows}");
            }
        }
    }

    /// A node dragged away and back by the pointer is the graph it was, drawn
    /// as it was.
    #[test]
    fn a_node_dragged_away_and_back_changes_nothing() {
        let (graph, mut flow, titles, _) = opened(CHAIN, "missing");
        render::center(&mut flow);
        let before = render::text::emit(&render::in_area(&mut flow, 60, 16));
        let b = flow.node_bounds("b").unwrap();
        let on = cell(&flow, b.x() + b.width() / 2.0, b.y() + b.height() / 2.0);
        let off = (on.0 + 7, on.1 + 5);
        drag(&mut flow, on, off);
        let moved = render::text::emit(&render::in_area(&mut flow, 60, 16));
        assert_ne!(moved, before);
        let responses = drag(&mut flow, off, on);
        assert!(responses.iter().any(is_edit), "a drag is a step");
        assert_eq!(
            render::text::emit(&render::in_area(&mut flow, 60, 16)),
            before
        );
        let now = harvest(&flow, &graph, &titles, &classes_of(&graph));
        assert_eq!(now.changes_since(&graph), UNCHANGED);
    }

    /// A selected link's end, pulled from the node it reaches onto another:
    /// the send says where it went from and to.
    #[test]
    fn a_link_end_dragged_to_another_node_is_reconnected() {
        let source = "flowchart LR\n a[a] --> b[b]\n a --> c[c]\n c --> d[d]\n";
        let (graph, mut flow, titles, _) = opened(source, "missing");
        render::center(&mut flow);
        render::in_area(&mut flow, 60, 16);
        let id = flow
            .edges()
            .iter()
            .find(|e| e.source == "a" && e.target == "b")
            .map(|e| e.id.clone())
            .unwrap();
        flow.select_edge(&id);
        // The target handle is on the side the graph runs into: the left.
        let (b, d) = (
            flow.node_bounds("b").unwrap(),
            flow.node_bounds("d").unwrap(),
        );
        let from = cell(&flow, b.x(), b.y() + 1.0);
        let to = cell(&flow, d.x(), d.y() + 1.0);
        let responses = drag(&mut flow, from, to);
        assert!(responses.iter().any(is_edit), "{responses:?}");
        let now = harvest(&flow, &graph, &titles, &classes_of(&graph));
        assert_eq!(
            now.changes_since(&graph),
            "connected `a` to `d`; disconnected `a` to `b`"
        );
    }

    /// A group that is only a frame has no handle to leave by or arrive at;
    /// one some link names takes part like any node.
    #[test]
    fn a_link_by_key_starts_from_a_linked_group_and_not_from_a_frame() {
        let (_, mut flow, _, _) = opened(GROUPED, "ci");
        assert_eq!(begin_connecting(&mut flow), None);
        flow.clear_selection();
        flow.select_node("start");
        let from = begin_connecting(&mut flow).unwrap();
        flow.clear_selection();
        flow.select_node("ci");
        aim(&mut flow, &from);
        assert!(!finish_connecting(&mut flow, &from), "a frame is no end");

        let linked = format!("{GROUPED} ci --> after\n");
        let (graph, mut flow, titles, _) = opened(&linked, "ci");
        let from = begin_connecting(&mut flow).expect("a linked group has handles");
        flow.clear_selection();
        flow.select_node("start");
        aim(&mut flow, &from);
        assert!(finish_connecting(&mut flow, &from));
        let now = harvest(&flow, &graph, &titles, &classes_of(&graph));
        assert_eq!(now.changes_since(&graph), "connected `CI` to `start`");
    }

    /// What is pending is what a send would say changed, drawn in ligament's
    /// colour, and a change taken back is neither.
    #[test]
    fn a_change_is_pending_and_in_ligaments_colour_until_it_is_undone() {
        let (graph, mut flow, mut titles, look) = opened(CHAIN, "a");
        let as_opened = edges_as_opened(&flow);
        let classes = classes_of(&graph);
        let mut history = History::new(&flow, &titles);
        assert_eq!(pending(&flow, &graph, &titles, &as_opened).count(), 0);

        // A link by key, and a rename.
        let from = begin_connecting(&mut flow).unwrap();
        aim_with(&mut flow, &from, "tab");
        aim_with(&mut flow, &from, "tab");
        assert!(finish_connecting(&mut flow, &from));
        history.record(&flow, &titles);
        rename(&mut flow, &mut titles, &classes, &look, "x");
        history.record(&flow, &titles);

        let changed = pending(&flow, &graph, &titles, &as_opened);
        assert_eq!(changed.nodes, HashSet::from(["a".to_string()]));
        assert_eq!((changed.edges.len(), changed.gone), (1, 0));
        show_pending(&mut flow, &graph, &as_opened, &changed);
        // The marker a drawing's cells are faded from.
        let brand = Some(NODE_MARK);
        let border = |flow: &Flow, id: &str| {
            flow.node(id)
                .unwrap()
                .content
                .border_style
                .and_then(|s| s.fg)
        };
        assert_eq!(border(&flow, "a"), brand);
        assert_eq!(border(&flow, "b"), None);

        assert!(history.undo(&mut flow, &mut titles));
        assert!(history.undo(&mut flow, &mut titles));
        let changed = pending(&flow, &graph, &titles, &as_opened);
        assert_eq!(changed, Pending::default());
        show_pending(&mut flow, &graph, &as_opened, &changed);
        assert_eq!(border(&flow, "a"), None);
    }

    /// A changed link is drawn as a fade from where it leaves to where it lands,
    /// and no marker is left on the drawing for a host to see.
    #[test]
    fn a_changed_link_fades_along_its_length_and_leaves_no_marker() {
        let (graph, mut flow, titles, _) = opened(CHAIN, "a");
        render::center(&mut flow);
        render::in_area(&mut flow, 60, 12);
        let as_opened = edges_as_opened(&flow);
        let from = begin_connecting(&mut flow).unwrap();
        aim_with(&mut flow, &from, "tab");
        aim_with(&mut flow, &from, "tab");
        assert!(finish_connecting(&mut flow, &from));

        let changed = pending(&flow, &graph, &titles, &as_opened);
        let marked = show_pending(&mut flow, &graph, &as_opened, &changed);
        assert_eq!(marked.len(), 1);
        let mut drawing = render::in_area_with_strip(&mut flow, 60, 12, None, &[]);
        let is_marker = |fg: Color| fg == marked[0].marker;
        let drawn = drawing
            .buffer
            .content()
            .iter()
            .filter(|c| is_marker(c.fg))
            .count();
        assert!(drawn > 3, "the link is on the drawing, {drawn} cells of it");

        fade_pending(&mut drawing, &flow, &marked);
        let cells = drawing.buffer.content();
        assert!(!cells.iter().any(|c| is_marker(c.fg)), "a marker is left");
        let (start, end) = (
            crate::graph::fade(&flow.theme, 0.0),
            crate::graph::fade(&flow.theme, 1.0),
        );
        assert_ne!(start, end);
        let shades: HashSet<String> = cells
            .iter()
            .map(|c| format!("{:?}", c.fg))
            .filter(|fg| fg.starts_with("Rgb"))
            .collect();
        assert!(shades.len() > 3, "one colour is no fade: {shades:?}");
    }

    /// A changed node's border fades as a changed link does, from one corner
    /// to the other, and no marker is left on the drawing.
    #[test]
    fn a_changed_nodes_border_fades_from_corner_to_corner() {
        // Alone, so nothing is drawn over the border a longer name grows.
        let (graph, mut flow, mut titles, look) = opened("flowchart LR\n a[a]\n", "a");
        render::center(&mut flow);
        render::in_area(&mut flow, 60, 12);
        let as_opened = edges_as_opened(&flow);
        let classes = classes_of(&graph);
        rename(&mut flow, &mut titles, &classes, &look, " longer");
        flow.clear_selection();

        let changed = pending(&flow, &graph, &titles, &as_opened);
        let marked = show_pending(&mut flow, &graph, &as_opened, &changed);
        let mut drawing = render::in_area_with_strip(&mut flow, 60, 12, None, &[]);
        fade_pending(&mut drawing, &flow, &marked);
        let (left, top, right, bottom) = flow.node_terminal_rect("a").unwrap();
        let at = |x: i32, y: i32| drawing.buffer[(x as u16, y as u16)].fg;
        let (first, last) = (
            crate::graph::fade(&flow.theme, 0.0),
            crate::graph::fade(&flow.theme, 1.0),
        );
        assert_eq!(at(left, top), first);
        assert_eq!(at(right - 1, bottom - 1), last);
        let cells = drawing.buffer.content();
        assert!(!cells.iter().any(|c| c.fg == NODE_MARK), "a marker is left");
    }

    /// A node taken away is one change, its edges with it; a drag is none.
    #[test]
    fn a_removal_counts_once_and_a_drag_not_at_all() {
        let (graph, mut flow, titles, _) = opened(CHAIN, "b");
        let as_opened = edges_as_opened(&flow);
        let at = flow.nodes().find(|n| n.id == "c").unwrap().position;
        flow.set_node_position("c", (at.x + 4.0, at.y + 2.0));
        assert_eq!(pending(&flow, &graph, &titles, &as_opened).count(), 0);
        press(&mut flow, "delete");
        let changed = pending(&flow, &graph, &titles, &as_opened);
        assert_eq!((changed.count(), changed.gone), (1, 1));
    }

    #[test]
    fn no_link_starts_by_key_from_nothing_or_from_several() {
        let (_, mut flow, _, _) = opened(CHAIN, "a");
        flow.toggle_node_selection("b");
        assert_eq!(begin_connecting(&mut flow), None);
        flow.clear_selection();
        assert_eq!(begin_connecting(&mut flow), None);
    }

    #[test]
    fn nothing_to_undo_or_redo_changes_nothing() {
        let (_, mut flow, mut titles, _) = opened(CHAIN, "b");
        let mut history = History::new(&flow, &titles);
        assert!(!history.undo(&mut flow, &mut titles));
        assert!(!history.redo(&mut flow, &mut titles));
    }

    #[test]
    fn an_edit_after_an_undo_leaves_nothing_to_redo() {
        let (graph, mut flow, mut titles, look) = opened(CHAIN, "b");
        let classes = classes_of(&graph);
        let mut history = History::new(&flow, &titles);
        press(&mut flow, "delete");
        history.record(&flow, &titles);
        assert!(history.undo(&mut flow, &mut titles));

        rename(&mut flow, &mut titles, &classes, &look, "x");
        history.record(&flow, &titles);
        assert!(!history.redo(&mut flow, &mut titles));
        assert!(flow.nodes().any(|n| n.id == "b"), "the delete stays undone");
    }

    /// The selection is not a step, so it can have moved since the last one. A
    /// change of mind about adding keeps it, and the next add starts from it.
    #[test]
    fn a_node_never_named_leaves_the_selection_as_it_was_since_the_last_step() {
        let (graph, mut flow, mut titles, look) = opened(CHAIN, "c");
        let classes = classes_of(&graph);
        let mut history = History::new(&flow, &titles);
        flow.clear_selection();
        flow.select_node("b");
        let edges = flow.edges().len();

        add_named(
            &mut history,
            &mut flow,
            &mut titles,
            &classes,
            &graph,
            &look,
            "",
        );
        assert!(flow.nodes().any(|n| n.id == "b" && n.selected), "still b");
        assert!(
            !flow.nodes().any(|n| n.id == "c" && n.selected),
            "not the last step's c"
        );
        assert_eq!(flow.edges().len(), edges, "its edge went with it");

        let id = add_named(
            &mut history,
            &mut flow,
            &mut titles,
            &classes,
            &graph,
            &look,
            "notify",
        );
        let now = harvest(&flow, &graph, &titles, &classes);
        assert!(now.edges().iter().any(|e| e.from == "b" && e.to == id));
    }

    const LABELLED: &str = "flowchart LR\n a[a] -->|yes| b[b]\n b --> c[c]\n";

    /// A canvas on `LABELLED` with the edge leaving `from` selected.
    fn on_edge(from: &str) -> (Graph, Flow, Titles, Look) {
        let (graph, mut flow, titles, look) = opened(LABELLED, "missing");
        let id = flow
            .edges()
            .iter()
            .find(|e| e.source == from)
            .map(|e| e.id.clone())
            .unwrap();
        flow.select_edge(&id);
        (graph, flow, titles, look)
    }

    /// Keys as the loop hands them to [`edit`], ending with the commit's step.
    fn typed_into(
        history: &mut History,
        flow: &mut Flow,
        titles: &mut Titles,
        classes: &Classes,
        look: &Look,
        keys: &[&str],
    ) {
        let mut editing = None;
        for key in keys {
            let renaming = editing.clone();
            assert!(
                edit(flow, &mut editing, titles, classes, key, look),
                "{key}"
            );
            if let (Some(renamed), None) = (&renaming, &editing) {
                named(history, renamed, flow, titles);
            }
        }
    }

    fn label_from(flow: &Flow, from: &str) -> Option<String> {
        flow.edges()
            .iter()
            .find(|e| e.source == from)?
            .label
            .clone()
    }

    #[test]
    fn enter_on_a_selected_edge_gives_it_a_label() {
        let (graph, mut flow, mut titles, look) = on_edge("b");
        let classes = classes_of(&graph);
        let mut history = History::new(&flow, &titles);
        let keys = ["enter", "o", "k", "space", "n", "o", "w", "enter"];
        typed_into(&mut history, &mut flow, &mut titles, &classes, &look, &keys);

        assert_eq!(label_from(&flow, "b").as_deref(), Some("ok now"));
        let now = harvest(&flow, &graph, &titles, &classes);
        assert_eq!(now.changes_since(&graph), "relabelled `b` to `c`");
        assert!(
            now.to_mermaid().contains("|ok now|"),
            "{}",
            now.to_mermaid()
        );
    }

    #[test]
    fn typing_on_an_edge_opens_at_its_label_and_can_change_it() {
        let (graph, mut flow, mut titles, look) = on_edge("a");
        let classes = classes_of(&graph);
        let mut history = History::new(&flow, &titles);
        let keys = [
            "enter",
            "backspace",
            "backspace",
            "backspace",
            "n",
            "o",
            "enter",
        ];
        typed_into(&mut history, &mut flow, &mut titles, &classes, &look, &keys);
        assert_eq!(label_from(&flow, "a").as_deref(), Some("no"));
    }

    #[test]
    fn a_label_typed_away_leaves_no_label() {
        let (graph, mut flow, mut titles, look) = on_edge("a");
        let classes = classes_of(&graph);
        let mut history = History::new(&flow, &titles);
        let keys = ["enter", "backspace", "backspace", "backspace", "enter"];
        typed_into(&mut history, &mut flow, &mut titles, &classes, &look, &keys);
        assert_eq!(label_from(&flow, "a"), None);
        let back = crate::read(&harvest(&flow, &graph, &titles, &classes).to_mermaid());
        assert!(back.unwrap().graph.edges()[0].label.is_none());
    }

    #[test]
    fn a_new_label_is_a_step_and_an_unchanged_one_is_not() {
        let (graph, mut flow, mut titles, look) = on_edge("a");
        let classes = classes_of(&graph);
        let mut history = History::new(&flow, &titles);

        typed_into(
            &mut history,
            &mut flow,
            &mut titles,
            &classes,
            &look,
            &["enter", "enter"],
        );
        assert!(!history.undo(&mut flow, &mut titles), "nothing changed");

        let keys = [
            "enter",
            "backspace",
            "backspace",
            "backspace",
            "n",
            "o",
            "enter",
        ];
        typed_into(&mut history, &mut flow, &mut titles, &classes, &look, &keys);
        assert!(history.undo(&mut flow, &mut titles));
        assert_eq!(label_from(&flow, "a").as_deref(), Some("yes"));
        assert!(history.redo(&mut flow, &mut titles));
        assert_eq!(label_from(&flow, "a").as_deref(), Some("no"));
    }

    #[test]
    fn a_selected_edge_says_its_ends_and_its_label_or_how_to_give_one() {
        let (graph, flow, titles, _) = on_edge("a");
        let _ = graph;
        assert_eq!(
            edge_strip(&flow, &titles),
            Some(("a → b".to_string(), "yes".to_string()))
        );
        let (_, flow, titles, _) = on_edge("b");
        let (_, label) = edge_strip(&flow, &titles).unwrap();
        assert!(label.contains("enter"), "{label}");
    }

    /// Whatever a person types in a label comes back from the mermaid it goes
    /// out as.
    #[test]
    fn a_label_with_mermaids_own_marks_survives_a_send() {
        let (graph, mut flow, mut titles, look) = on_edge("b");
        let classes = classes_of(&graph);
        let mut history = History::new(&flow, &titles);
        let mut editing = None;
        assert!(edit(
            &mut flow,
            &mut editing,
            &mut titles,
            &classes,
            "enter",
            &look
        ));
        assert!(paste(
            &mut flow,
            &mut editing,
            &classes,
            "a|b \"c\" --> d",
            &look
        ));
        let renamed = editing.clone().unwrap();
        assert!(edit(
            &mut flow,
            &mut editing,
            &mut titles,
            &classes,
            "enter",
            &look
        ));
        named(&mut history, &renamed, &mut flow, &mut titles);

        let now = harvest(&flow, &graph, &titles, &classes);
        let back = crate::read(&now.to_mermaid()).unwrap();
        assert!(
            back.left.is_empty(),
            "left out: {:?}\n{}",
            back.left,
            now.to_mermaid()
        );
        let edge = back
            .graph
            .edges()
            .into_iter()
            .find(|e| e.from == "b")
            .unwrap();
        assert_eq!(edge.label.as_deref(), Some("a|b \"c\" --> d"));
    }

    const CHAINED: &str = "flowchart LR\n a[a] --> b[b]\n  %% a: reads the source\n";

    fn detail_of(
        flow: &Flow,
        graph: &Graph,
        titles: &Titles,
        classes: &Classes,
        id: &str,
    ) -> Option<String> {
        let now = harvest(flow, graph, titles, classes);
        now.nodes.iter().find(|n| n.id == id)?.detail.clone()
    }

    #[test]
    fn d_gives_a_node_a_detail_that_goes_out_with_the_send() {
        let (graph, mut flow, mut titles, look) = opened(CHAINED, "b");
        let classes = classes_of(&graph);
        let mut history = History::new(&flow, &titles);
        // Letters that are commands elsewhere are text here.
        let keys = [
            "d", "q", "s", "x", "u", "a", "d", ":", "space", "?", "enter",
        ];
        typed_into(&mut history, &mut flow, &mut titles, &classes, &look, &keys);

        assert_eq!(
            detail_of(&flow, &graph, &titles, &classes, "b").as_deref(),
            Some("qsxuad: ?")
        );
        let now = harvest(&flow, &graph, &titles, &classes);
        assert_eq!(now.changes_since(&graph), "edited the detail of `b`");
        let back = crate::read(&now.to_mermaid()).unwrap().graph;
        let b = back.nodes.iter().find(|n| n.id == "b").unwrap();
        assert_eq!(b.detail.as_deref(), Some("qsxuad: ?"));
    }

    #[test]
    fn d_opens_at_the_detail_a_node_has_and_can_change_or_clear_it() {
        let (graph, mut flow, mut titles, look) = opened(CHAINED, "a");
        let classes = classes_of(&graph);
        let mut history = History::new(&flow, &titles);
        typed_into(
            &mut history,
            &mut flow,
            &mut titles,
            &classes,
            &look,
            &["d", "!", "enter"],
        );
        assert_eq!(
            detail_of(&flow, &graph, &titles, &classes, "a").as_deref(),
            Some("reads the source!")
        );

        let mut keys = vec!["d"];
        keys.extend(std::iter::repeat_n("backspace", "reads the source!".len()));
        keys.push("enter");
        typed_into(&mut history, &mut flow, &mut titles, &classes, &look, &keys);
        assert_eq!(detail_of(&flow, &graph, &titles, &classes, "a"), None);
        let written = harvest(&flow, &graph, &titles, &classes).to_mermaid();
        assert!(!written.contains("%%"), "{written}");
    }

    #[test]
    fn a_changed_detail_is_a_step_and_reading_one_is_not() {
        let (graph, mut flow, mut titles, look) = opened(CHAINED, "a");
        let classes = classes_of(&graph);
        let mut history = History::new(&flow, &titles);

        typed_into(
            &mut history,
            &mut flow,
            &mut titles,
            &classes,
            &look,
            &["d", "enter"],
        );
        assert!(!history.undo(&mut flow, &mut titles), "only read");

        typed_into(
            &mut history,
            &mut flow,
            &mut titles,
            &classes,
            &look,
            &["d", "!", "enter"],
        );
        assert!(history.undo(&mut flow, &mut titles));
        assert_eq!(
            detail_of(&flow, &graph, &titles, &classes, "a").as_deref(),
            Some("reads the source")
        );
        assert!(history.redo(&mut flow, &mut titles));
        assert_eq!(
            detail_of(&flow, &graph, &titles, &classes, "a").as_deref(),
            Some("reads the source!")
        );
    }

    #[test]
    fn a_node_added_on_the_canvas_can_have_a_detail() {
        let (graph, mut flow, mut titles, look) = opened(CHAINED, "b");
        let classes = classes_of(&graph);
        let mut history = History::new(&flow, &titles);
        let id = add_named(
            &mut history,
            &mut flow,
            &mut titles,
            &classes,
            &graph,
            &look,
            "new",
        );
        typed_into(
            &mut history,
            &mut flow,
            &mut titles,
            &classes,
            &look,
            &["d", "h", "i", "enter"],
        );
        assert_eq!(
            detail_of(&flow, &graph, &titles, &classes, &id).as_deref(),
            Some("hi")
        );
    }

    #[test]
    fn d_needs_exactly_one_node() {
        let (graph, mut flow, mut titles, look) = opened(CHAINED, "missing");
        let classes = classes_of(&graph);
        let mut editing = None;
        assert!(!edit(
            &mut flow,
            &mut editing,
            &mut titles,
            &classes,
            "d",
            &look
        ));
        flow.select_node("a");
        flow.toggle_node_selection("b");
        assert!(!edit(
            &mut flow,
            &mut editing,
            &mut titles,
            &classes,
            "d",
            &look
        ));
    }

    /// The host cannot tell these apart: `a` then `q` can reach it in one post,
    /// before any frame has said a name is open.
    #[test]
    fn s_and_q_are_the_hosts_unless_text_is_being_typed() {
        let (graph, flow, titles, _) = opened(CHAIN, "b");
        let classes = classes_of(&graph);
        let said = |key, is_typing| for_the_host(key, is_typing, &flow, &graph, &titles, &classes);

        assert_eq!(said("q", false).as_deref(), Some("close"));
        assert!(said("s", false).unwrap().starts_with("emitted {"));
        assert_eq!(said("q", true), None);
        assert_eq!(said("s", true), None);
        assert_eq!(said("x", false), None);
    }

    /// `a` as the loop runs it, then a name typed and committed.
    fn add_named(
        history: &mut History,
        flow: &mut Flow,
        titles: &mut Titles,
        classes: &Classes,
        graph: &Graph,
        look: &Look,
        name: &str,
    ) -> String {
        let mut editing = None;
        add(
            flow,
            &mut editing,
            titles,
            classes,
            graph,
            graph.direction,
            look,
        );
        let id = editing
            .as_ref()
            .map(|e: &Editing| match &e.target {
                Typing::Title(id) | Typing::Label(id) | Typing::Detail(id) => id.clone(),
            })
            .unwrap();
        for c in name.chars() {
            assert!(edit(
                flow,
                &mut editing,
                titles,
                classes,
                &c.to_string(),
                look
            ));
        }
        let renamed = editing.clone().unwrap();
        assert!(edit(flow, &mut editing, titles, classes, EDIT_KEY, look));
        assert!(editing.is_none());
        named(history, &renamed, flow, titles);
        id
    }

    #[test]
    fn a_node_added_from_the_selection_is_connected_and_named_as_it_is_made() {
        let (graph, mut flow, mut titles, look) = opened(CHAIN, "c");
        let classes = classes_of(&graph);
        let mut history = History::new(&flow, &titles);
        let id = add_named(
            &mut history,
            &mut flow,
            &mut titles,
            &classes,
            &graph,
            &look,
            "notify",
        );

        let now = harvest(&flow, &graph, &titles, &classes);
        assert_eq!(
            now.nodes.iter().find(|n| n.id == id).unwrap().title,
            "notify"
        );
        assert!(now.edges().iter().any(|e| e.from == "c" && e.to == id));
        // What goes out comes back, with the new node in it.
        let back = crate::read(&now.to_mermaid()).unwrap().graph;
        assert_eq!(back.to_mermaid(), now.to_mermaid());

        let said = receipt(&now, &graph, &flow, &titles);
        assert!(said.contains("added `notify`"), "{said}");
        assert!(said.contains("connected `c` to `notify`"), "{said}");
        assert!(!said.contains("selected"), "{said}");
    }

    #[test]
    fn a_node_added_and_never_named_leaves_nothing_behind() {
        let (graph, mut flow, mut titles, look) = opened(CHAIN, "c");
        let classes = classes_of(&graph);
        let mut history = History::new(&flow, &titles);
        let before = sent(&flow, &graph, &titles, &classes);

        let id = add_named(
            &mut history,
            &mut flow,
            &mut titles,
            &classes,
            &graph,
            &look,
            "",
        );

        assert!(flow.node(&id).is_none());
        assert_eq!(sent(&flow, &graph, &titles, &classes), before);
        assert!(flow.nodes().any(|n| n.id == "c" && n.selected), "as it was");
        assert!(
            !history.undo(&mut flow, &mut titles),
            "a change of mind is no step to undo"
        );
    }

    #[test]
    fn an_added_node_and_its_name_are_one_step_to_undo() {
        let (graph, mut flow, mut titles, look) = opened(CHAIN, "c");
        let classes = classes_of(&graph);
        let mut history = History::new(&flow, &titles);
        let before = sent(&flow, &graph, &titles, &classes);
        let id = add_named(
            &mut history,
            &mut flow,
            &mut titles,
            &classes,
            &graph,
            &look,
            "notify",
        );
        let with = sent(&flow, &graph, &titles, &classes);

        assert!(history.undo(&mut flow, &mut titles));
        assert_eq!(sent(&flow, &graph, &titles, &classes), before);
        assert!(flow.node(&id).is_none());

        assert!(history.redo(&mut flow, &mut titles));
        assert_eq!(sent(&flow, &graph, &titles, &classes), with);
    }

    #[test]
    fn with_nothing_selected_a_node_is_added_on_its_own() {
        let (graph, mut flow, mut titles, look) = opened(CHAIN, "missing");
        let _ = render::in_area(&mut flow, 80, 24);
        let classes = classes_of(&graph);
        let mut history = History::new(&flow, &titles);
        let edges = flow.edges().len();
        let id = add_named(
            &mut history,
            &mut flow,
            &mut titles,
            &classes,
            &graph,
            &look,
            "alone",
        );
        assert!(flow.node(&id).is_some());
        assert_eq!(flow.edges().len(), edges);
    }

    /// A new node goes the way the graph runs, and several from one node do not
    /// land on each other.
    #[test]
    fn added_nodes_follow_the_flow_and_stay_clear_of_each_other() {
        for (source, is_right) in [
            ("flowchart LR\n a --> b\n", true),
            ("flowchart TB\n a --> b\n", false),
        ] {
            let (graph, mut flow, mut titles, look) = opened(source, "b");
            let classes = classes_of(&graph);
            let mut history = History::new(&flow, &titles);
            let b = flow.node_bounds("b").unwrap();
            let mut ids = Vec::new();
            for name in ["one", "two", "three"] {
                flow.clear_selection();
                flow.select_node("b");
                ids.push(add_named(
                    &mut history,
                    &mut flow,
                    &mut titles,
                    &classes,
                    &graph,
                    &look,
                    name,
                ));
            }
            let first = flow.node_bounds(&ids[0]).unwrap();
            if is_right {
                assert!(
                    first.x() >= b.x() + b.width(),
                    "{first:?} is not right of {b:?}"
                );
            } else {
                assert!(
                    first.y() >= b.y() + b.height(),
                    "{first:?} is not below {b:?}"
                );
            }
            let boxes: Vec<_> = flow
                .nodes()
                .map(|n| flow.node_bounds(&n.id).unwrap())
                .collect();
            for (i, p) in boxes.iter().enumerate() {
                for q in &boxes[i + 1..] {
                    let apart = p.x() + p.width() <= q.x()
                        || q.x() + q.width() <= p.x()
                        || p.y() + p.height() <= q.y()
                        || q.y() + q.height() <= p.y();
                    assert!(apart, "{p:?} overlaps {q:?} in {source}");
                }
            }
        }
    }

    /// A loop's back edges run against the graph, and can outweigh the ones with
    /// it. A new node still goes the way the graph is written to run, or its arrow
    /// points backwards.
    #[test]
    fn a_graph_with_back_edges_still_adds_forwards() {
        let source = "flowchart LR\n a --> b\n b --> c\n c --> a\n c --> b\n";
        let (graph, mut flow, mut titles, look) = opened(source, "b");
        let classes = classes_of(&graph);
        let mut history = History::new(&flow, &titles);
        let b = flow.node_bounds("b").unwrap();
        let id = add_named(
            &mut history,
            &mut flow,
            &mut titles,
            &classes,
            &graph,
            &look,
            "next",
        );
        let new = flow.node_bounds(&id).unwrap();
        assert!(
            new.x() >= b.x() + b.width(),
            "{new:?} is not right of {b:?}"
        );
    }

    /// The send reads an id it opened with as that node changed, so a new node
    /// never takes one, even after the node that had it is deleted.
    #[test]
    fn a_new_node_does_not_take_the_id_of_one_deleted() {
        let (graph, mut flow, mut titles, look) = opened("flowchart LR\n n1 --> n2\n", "n1");
        let classes = classes_of(&graph);
        let mut history = History::new(&flow, &titles);
        press(&mut flow, "delete");
        history.record(&flow, &titles);
        let id = add_named(
            &mut history,
            &mut flow,
            &mut titles,
            &classes,
            &graph,
            &look,
            "fresh",
        );
        assert_eq!(id, "n3");
    }

    /// The person is about to type into it, so it cannot be off the edge.
    #[test]
    fn an_added_node_is_brought_into_view() {
        let (graph, mut flow, mut titles, look) = opened(CHAIN, "c");
        let _ = render::in_area(&mut flow, 30, 12);
        let classes = classes_of(&graph);
        let mut history = History::new(&flow, &titles);
        let id = add_named(
            &mut history,
            &mut flow,
            &mut titles,
            &classes,
            &graph,
            &look,
            "notify",
        );
        let b = flow.node_bounds(&id).unwrap();
        let area = flow.canvas_area();
        let left = b.x() * flow.viewport.zoom + flow.viewport.x;
        let right = left + b.width() * flow.viewport.zoom;
        assert!(
            left >= 0.0 && right <= f64::from(area.width),
            "{left}..{right} in {}",
            area.width
        );
    }

    /// Going back is about the graph: the camera stays where the person put it.
    #[test]
    fn undo_leaves_the_camera_where_it_is() {
        let (_, mut flow, mut titles, _) = opened(CHAIN, "b");
        let mut history = History::new(&flow, &titles);
        press(&mut flow, "delete");
        history.record(&flow, &titles);
        flow.viewport.x += 7.0;
        let camera = flow.viewport.x;

        assert!(history.undo(&mut flow, &mut titles));
        assert_eq!(flow.viewport.x, camera);
    }

    /// Looking around is not an edit: it would be a step that seems to do
    /// nothing when undone.
    #[test]
    fn only_a_change_to_the_graph_is_a_step() {
        let (_, mut flow, _, _) = opened(CHAIN, "missing");
        assert!(
            !is_edit(&press(&mut flow, "delete")),
            "nothing was selected"
        );
        assert!(!is_edit(&press(&mut flow, "+")));
        assert!(!is_edit(&press(&mut flow, "tab")));
    }

    const GROUPED: &str =
        "flowchart TB\n start --> lint\n subgraph ci [CI]\n lint --> test\n end\n test --> ship\n";

    /// Nothing touched, nothing changed: the groups come back as they went.
    #[test]
    fn a_grouped_graph_harvests_as_it_was() {
        let (graph, flow, titles, _) = opened(GROUPED, "ci");
        let now = harvest(&flow, &graph, &titles, &classes_of(&graph));
        assert_eq!(now.to_mermaid(), graph.to_mermaid());
    }

    /// A group's border stays where it is while a node is dragged across
    /// it, which is what shows the node leaving. Dropped still inside and
    /// sticking out, the group grows to hold it, with room; and a group as
    /// the layout drew it is left alone.
    #[test]
    fn a_group_grows_to_hold_a_node_dropped_at_its_border_and_not_before() {
        let (_, before, mut flow, _) = grouped();
        fit_groups(&mut flow);
        assert_eq!(
            flow.node_bounds("ci"),
            before.node_bounds("ci"),
            "as laid out"
        );

        let ci = before.node_bounds("ci").unwrap();
        let test = before.node_bounds("test").unwrap();
        // Until its right border is past the group's, its middle still inside.
        let by = (ci.x() + ci.width() - (test.x() + test.width())) as i32 + 2;
        drag_by(&mut flow, "test", (by, 0));
        assert_eq!(flow.node_bounds("ci"), Some(ci), "the border has not moved");
        assert!(!regroup(&mut flow, &before));
        fit_groups(&mut flow);
        let (ci, test) = (
            flow.node_bounds("ci").unwrap(),
            flow.node_bounds("test").unwrap(),
        );
        assert_eq!(ci.x() + ci.width(), test.x() + test.width() + 3.0);
        assert_eq!(flow.node_bounds("lint"), before.node_bounds("lint"));
    }

    /// A group that grows left or up keeps what it holds where it shows.
    #[test]
    fn a_group_growing_left_leaves_what_it_holds_in_place() {
        let (_, before, mut flow, _) = grouped();
        let (ci, test) = (
            before.node_bounds("ci").unwrap(),
            before.node_bounds("test").unwrap(),
        );
        let by = (test.x() - ci.x()) as i32 + 1;
        drag_by(&mut flow, "test", (-by, -2));
        let dropped = flow.node_bounds("test").unwrap();
        assert!(!regroup(&mut flow, &before));
        fit_groups(&mut flow);
        let ci = flow.node_bounds("ci").unwrap();
        assert_eq!(flow.node_bounds("test"), Some(dropped));
        assert_eq!(flow.node_bounds("lint"), before.node_bounds("lint"));
        assert_eq!(ci.x(), dropped.x() - 3.0);
        assert!(
            ci.contains(&before.node_bounds("ci").unwrap()),
            "it only grows"
        );
    }

    /// A group every node was dragged out of is still a group to drop one
    /// into.
    #[test]
    fn an_emptied_group_takes_a_node_back() {
        let (graph, before, mut flow, titles) = grouped();
        for id in ["lint", "test"] {
            flow.set_node_parent(id, None).unwrap();
        }
        let ci = flow.node_bounds("ci").unwrap();
        assert!(
            ci.contains(&flow.node_bounds("test").unwrap()),
            "still on it"
        );
        assert_eq!(group_under(&flow, "test").as_deref(), Some("ci"));
        let emptied = flow.clone();
        flow.set_node_position("test", (ci.x() + 3.0, ci.y() + 4.0));
        assert!(regroup(&mut flow, &emptied));
        assert_eq!(flow.node("test").unwrap().parent_id.as_deref(), Some("ci"));
        let _ = (graph, before, titles);
    }

    /// The mode a frame carries follows what is selected and what is under
    /// way, which is what the host's hint is chosen by.
    #[test]
    fn the_mode_says_what_the_keys_mean_now() {
        let (_, mut flow, _, _) = opened(GROUPED, "missing");
        assert_eq!(mode_of(&flow, false, false), "graph");
        flow.select_node("lint");
        assert_eq!(mode_of(&flow, false, false), "node");
        assert_eq!(mode_of(&flow, false, true), "dragging");
        assert_eq!(mode_of(&flow, true, true), "editing");
        press(&mut flow, "m");
        assert_eq!(mode_of(&flow, false, false), "several");
        press(&mut flow, "m");
        flow.clear_selection();
        flow.select_node("ci");
        assert_eq!(mode_of(&flow, false, false), "group");
        flow.clear_selection();
        let edge = flow.edges()[0].id.clone();
        flow.select_edge(&edge);
        assert_eq!(mode_of(&flow, false, false), "edge");
    }

    /// While a node is held where a drop would change its group, the strip
    /// says what the drop would do.
    #[test]
    fn a_drag_says_what_dropping_here_would_do() {
        let (_, before, mut flow, titles) = grouped();
        assert_eq!(dropping_strip(&flow, &titles, "test"), None);
        let ci = before.node_bounds("ci").unwrap();
        flow.set_node_position("test", (ci.width() + 10.0, 0.0));
        assert_eq!(
            dropping_strip(&flow, &titles, "test"),
            Some(("test".into(), "drop to move it out of `CI`".into()))
        );
        let at = flow.node("ship").unwrap().position;
        let ship = before.node_bounds("ship").unwrap();
        let into = (ci.x() + ci.width() / 2.0, ci.y() + ci.height() / 2.0);
        flow.set_node_position("ship", (at.x + into.0 - ship.x(), at.y + into.1 - ship.y()));
        assert_eq!(
            dropping_strip(&flow, &titles, "ship"),
            Some(("ship".into(), "drop to move it into `CI`".into()))
        );
    }

    /// A canvas on `GROUPED`, drawn, and the flow as a step would hold it.
    fn grouped() -> (Graph, Flow, Flow, Titles) {
        let (graph, mut flow, titles, _) = opened(GROUPED, "missing");
        render::center(&mut flow);
        let _ = render::in_area(&mut flow, 70, 40);
        (graph, flow.clone(), flow, titles)
    }

    /// Drags a node by its middle, by `(columns, rows)`.
    fn drag_by(flow: &mut Flow, id: &str, by: (i32, i32)) {
        let b = flow.node_bounds(id).unwrap();
        let on = cell(flow, b.x() + b.width() / 2.0, b.y() + b.height() / 2.0);
        drag(flow, on, (on.0 + by.0, on.1 + by.1));
    }

    /// Dropped with its middle outside its group, a node leaves it: the group
    /// is the size it was, and the node where it was dropped.
    #[test]
    fn a_node_dropped_outside_its_group_leaves_it() {
        let (graph, before, mut flow, titles) = grouped();
        let ci = before.node_bounds("ci").unwrap();
        drag_by(&mut flow, "test", (ci.width() as i32 + 6, 0));
        let dropped = flow.node_bounds("test").unwrap();
        assert_eq!(flow.node_bounds("ci"), Some(ci), "the border has not moved");

        assert!(regroup(&mut flow, &before));
        fit_groups(&mut flow);
        assert_eq!(flow.node("test").unwrap().parent_id, None);
        assert_eq!(flow.node_bounds("ci").unwrap(), ci);
        assert_eq!(flow.node_bounds("test").unwrap(), dropped);
        assert_eq!(flow.node_bounds("lint"), before.node_bounds("lint"));
        let now = harvest(&flow, &graph, &titles, &classes_of(&graph));
        assert_eq!(now.changes_since(&graph), "regrouped `test` out of `CI`");
        // Counted and drawn in ligament's colour, as any change the send says.
        let changed = pending(&flow, &graph, &titles, &edges_as_opened(&before));
        assert_eq!(changed.nodes, HashSet::from(["test".to_string()]));
        assert_eq!(changed.count(), 1);
    }

    /// Dropped with its middle in a group, a node joins it, and the group
    /// holds it.
    #[test]
    fn a_node_dropped_in_a_group_joins_it() {
        let (graph, before, mut flow, titles) = grouped();
        let (ci, ship) = (
            before.node_bounds("ci").unwrap(),
            before.node_bounds("ship").unwrap(),
        );
        let to = cell(&flow, ci.x() + ci.width() / 2.0, ci.y() + ci.height() / 2.0);
        let from = cell(
            &flow,
            ship.x() + ship.width() / 2.0,
            ship.y() + ship.height() / 2.0,
        );
        drag(&mut flow, from, to);
        assert!(regroup(&mut flow, &before));
        fit_groups(&mut flow);
        assert_eq!(flow.node("ship").unwrap().parent_id.as_deref(), Some("ci"));
        let (ci, ship) = (
            flow.node_bounds("ci").unwrap(),
            flow.node_bounds("ship").unwrap(),
        );
        assert!(ci.contains(&ship), "{ship:?} is outside {ci:?}");
        let now = harvest(&flow, &graph, &titles, &classes_of(&graph));
        assert_eq!(now.changes_since(&graph), "regrouped `ship` into `CI`");
        let text = now.to_mermaid();
        assert_eq!(crate::read(&text).unwrap().graph.to_mermaid(), text);
    }

    /// Moved about inside its group, a node stays in it, and so does a group
    /// dragged whole with what it holds.
    #[test]
    fn a_node_moved_within_its_group_stays_in_it() {
        let (graph, before, mut flow, titles) = grouped();
        drag_by(&mut flow, "test", (2, 0));
        assert!(!regroup(&mut flow, &before));
        assert_eq!(flow.node("test").unwrap().parent_id.as_deref(), Some("ci"));

        let (_, before, mut flow, _) = grouped();
        let ci = before.node_bounds("ci").unwrap();
        // By its title, the one cell of a group that is not something it holds.
        let on = cell(&flow, ci.x() + 2.0, ci.y() + 1.0);
        drag(&mut flow, on, (on.0 + 9, on.1 + 3));
        assert_ne!(flow.node_bounds("ci"), Some(ci), "the group moved");
        assert!(!regroup(&mut flow, &before));
        let now = harvest(&flow, &graph, &titles, &classes_of(&graph));
        assert_eq!(now.changes_since(&graph), UNCHANGED);
    }

    /// A node added from one in a group is beside it, in the group.
    #[test]
    fn a_node_added_from_one_in_a_group_is_in_the_group() {
        let (graph, mut flow, mut titles, look) = opened(GROUPED, "lint");
        let mut history = History::new(&flow, &titles);
        let classes = classes_of(&graph);
        let id = add_named(
            &mut history,
            &mut flow,
            &mut titles,
            &classes,
            &graph,
            &look,
            "cover",
        );
        assert_eq!(flow.node(&id).unwrap().parent_id.as_deref(), Some("ci"));
        fit_groups(&mut flow);
        let (ci, new) = (
            flow.node_bounds("ci").unwrap(),
            flow.node_bounds(&id).unwrap(),
        );
        assert!(ci.contains(&new), "{new:?} is outside {ci:?}");
        let now = harvest(&flow, &graph, &titles, &classes);
        assert!(
            now.to_mermaid().contains("lint --> n1"),
            "{}",
            now.to_mermaid()
        );
        let text = now.to_mermaid();
        assert_eq!(crate::read(&text).unwrap().graph.to_mermaid(), text);
    }

    /// Presses `g` on the selection and types the group's name, as the loop
    /// does. Answers the group's id, or nothing when no group was drawn.
    fn group_named(
        history: &mut History,
        flow: &mut Flow,
        titles: &mut Titles,
        graph: &Graph,
        name: &str,
    ) -> Option<String> {
        let (classes, look) = (classes_of(graph), Look::default());
        let mut editing = None;
        if !group(flow, &mut editing, titles, &classes, graph, &look) {
            return None;
        }
        let Some(Typing::Title(id)) = editing.as_ref().map(|e: &Editing| e.target.clone()) else {
            panic!("a new group opens at its name");
        };
        for c in name.chars() {
            assert!(edit(
                flow,
                &mut editing,
                titles,
                &classes,
                &c.to_string(),
                &look
            ));
        }
        let renamed = editing.clone().unwrap();
        assert!(edit(flow, &mut editing, titles, &classes, EDIT_KEY, &look));
        named(history, &renamed, flow, titles);
        Some(id)
    }

    /// `g` draws a group round the selected nodes where they stand, named as
    /// it is made, and it goes out as a subgraph: one step to undo.
    #[test]
    fn g_draws_a_named_group_round_the_selected_nodes() {
        let (graph, mut flow, mut titles, _) = opened(CHAIN, "b");
        flow.toggle_node_selection("c");
        let mut history = History::new(&flow, &titles);
        let stood = [flow.node_bounds("b"), flow.node_bounds("c")];

        let id = group_named(&mut history, &mut flow, &mut titles, &graph, "Build").unwrap();
        assert_eq!(
            flow.node("b").unwrap().parent_id.as_deref(),
            Some(id.as_str())
        );
        assert_eq!(
            flow.node("c").unwrap().parent_id.as_deref(),
            Some(id.as_str())
        );
        assert_eq!(flow.node("a").unwrap().parent_id, None);
        assert_eq!([flow.node_bounds("b"), flow.node_bounds("c")], stood);
        let frame = flow.node_bounds(&id).unwrap();
        for held in stood.iter().flatten() {
            assert!(frame.contains(held), "{held:?} is outside {frame:?}");
            assert!(held.y() - frame.y() >= 3.0, "room for its name above");
        }

        let now = harvest(&flow, &graph, &titles, &classes_of(&graph));
        let text = now.to_mermaid();
        assert!(text.contains("subgraph n1[Build]"), "{text}");
        assert_eq!(
            now.changes_since(&graph),
            "added `Build`; regrouped `b`, `c` into `Build`"
        );
        assert_eq!(crate::read(&text).unwrap().graph.to_mermaid(), text);

        assert!(history.undo(&mut flow, &mut titles));
        assert!(flow.node(&id).is_none());
        assert_eq!(flow.node("b").unwrap().parent_id, None);
        assert!(!history.undo(&mut flow, &mut titles), "it was one step");
    }

    /// A group never named is gone, and what it was drawn round is as it was,
    /// selected as it was, with no step to undo.
    #[test]
    fn a_group_never_named_leaves_its_nodes_as_they_were() {
        let (graph, mut flow, mut titles, _) = opened(CHAIN, "b");
        flow.toggle_node_selection("c");
        let mut history = History::new(&flow, &titles);
        let classes = classes_of(&graph);
        let before = sent(&flow, &graph, &titles, &classes);

        let id = group_named(&mut history, &mut flow, &mut titles, &graph, "").unwrap();
        assert!(flow.node(&id).is_none());
        assert_eq!(flow.node("b").unwrap().parent_id, None);
        assert_eq!(sent(&flow, &graph, &titles, &classes), before);
        let selected: Vec<&str> = flow.selected_nodes().map(|n| n.id.as_str()).collect();
        assert_eq!(selected, ["b", "c"]);
        assert!(!history.undo(&mut flow, &mut titles));
    }

    /// Round nodes in a group, the new group is in that group; round nodes
    /// of two groups, or nothing, there is none.
    #[test]
    fn g_groups_nodes_that_sit_together_and_no_others() {
        let (graph, mut flow, mut titles, _) = opened(GROUPED, "lint");
        flow.toggle_node_selection("test");
        let mut history = History::new(&flow, &titles);
        let id = group_named(&mut history, &mut flow, &mut titles, &graph, "Checks").unwrap();
        assert_eq!(flow.node(&id).unwrap().parent_id.as_deref(), Some("ci"));
        fit_groups(&mut flow);
        assert_eq!(
            flow.node("lint").unwrap().parent_id.as_deref(),
            Some(id.as_str())
        );
        let (ci, frame) = (
            flow.node_bounds("ci").unwrap(),
            flow.node_bounds(&id).unwrap(),
        );
        assert!(ci.contains(&frame), "{frame:?} is outside {ci:?}");
        let now = harvest(&flow, &graph, &titles, &classes_of(&graph));
        assert_eq!(
            now.changes_since(&graph),
            "added `Checks`; regrouped `lint`, `test` into `Checks`"
        );

        let (graph, mut flow, mut titles, _) = opened(GROUPED, "lint");
        flow.toggle_node_selection("ship");
        let mut history = History::new(&flow, &titles);
        assert_eq!(
            group_named(&mut history, &mut flow, &mut titles, &graph, "x"),
            None
        );
        flow.clear_selection();
        assert_eq!(
            group_named(&mut history, &mut flow, &mut titles, &graph, "x"),
            None
        );
    }

    /// `m` holds a selection so a click adds to it, and while it does a node
    /// cannot be dragged: the strip says so, and `g` lets go of it, the
    /// selection having been what it was for.
    #[test]
    fn selecting_several_is_said_and_ends_when_they_are_grouped() {
        let (graph, mut flow, mut titles, _) = opened(CHAIN, "b");
        assert_eq!(several_strip(&flow), None);
        press(&mut flow, "m");
        flow.toggle_node_selection("c");
        let (says, hint) = several_strip(&flow).unwrap();
        assert_eq!(says, "selecting several · 2 selected");
        assert_eq!(hint, "a drag moves nothing while selecting several");

        // An edge is not among the several: one selected is let go.
        let edge = flow.edges()[0].id.clone();
        flow.toggle_edge_selection(&edge);
        hold_to_nodes(&mut flow);
        assert_eq!(flow.selected_edges().count(), 0);
        assert_eq!(flow.selected_nodes().count(), 2);

        let mut history = History::new(&flow, &titles);
        let id = group_named(&mut history, &mut flow, &mut titles, &graph, "Build").unwrap();
        assert_eq!(several_strip(&flow), None);
        render::center(&mut flow);
        let _ = render::in_area(&mut flow, 70, 30);
        let was = flow.node_bounds("b").unwrap();
        drag_by(&mut flow, "b", (3, 2));
        assert_ne!(
            flow.node_bounds("b").unwrap(),
            was,
            "a node can be dragged again"
        );
        assert!(flow.node(&id).is_some());
    }

    /// A group's name longer than its box widens the box.
    #[test]
    fn a_group_is_as_wide_as_its_name() {
        let (graph, mut flow, mut titles, _) = opened(CHAIN, "b");
        let mut history = History::new(&flow, &titles);
        let name = "everything after the parse";
        let id = group_named(&mut history, &mut flow, &mut titles, &graph, name).unwrap();
        let frame = flow.node_bounds(&id).unwrap();
        assert!(frame.width() >= (name.len() + 4) as f64, "{frame:?}");
    }

    /// `r` turns the selected edge round, with its label and how it is drawn;
    /// turned back it is the edge it was, and nothing is pending.
    #[test]
    fn r_reverses_the_selected_edge_and_again_puts_it_back() {
        let source = "flowchart LR\n a[a] --> b[b]\n b -.->|then| c[c]\n c --> d[d]\n";
        let (graph, mut flow, titles, _) = opened(source, "missing");
        let was = edges_as_opened(&flow);
        assert!(!reverse_selected(&mut flow), "nothing is selected");
        let id = flow
            .edges()
            .iter()
            .find(|e| e.source == "b")
            .unwrap()
            .id
            .clone();
        flow.select_edge(&id);

        assert!(reverse_selected(&mut flow));
        let now = harvest(&flow, &graph, &titles, &classes_of(&graph));
        assert!(
            now.to_mermaid().contains("c -.->|then| b"),
            "{}",
            now.to_mermaid()
        );
        assert_eq!(now.changes_since(&graph), "reversed `b` to `c`");
        let changed = pending(&flow, &graph, &titles, &was);
        assert_eq!((changed.edges.len(), changed.count()), (1, 1));
        assert!(flow.edges().iter().any(|e| e.selected), "still selected");

        assert!(reverse_selected(&mut flow));
        let now = harvest(&flow, &graph, &titles, &classes_of(&graph));
        assert_eq!(now.to_mermaid(), graph.to_mermaid());
        assert_eq!(pending(&flow, &graph, &titles, &was).count(), 0);
    }

    /// Deleting a group removes the box, not what it held: those stay where
    /// they were, out of it.
    #[test]
    fn deleting_a_group_leaves_what_it_held_where_it_was() {
        let (graph, mut flow, titles, _) = opened(GROUPED, "ci");
        let before = [
            flow.node_bounds("lint").unwrap(),
            flow.node_bounds("test").unwrap(),
        ];
        dissolve_selected_groups(&mut flow);
        let delete = Event::Key {
            key: "delete".into(),
            mods: Default::default(),
        };
        let response = delete.apply_to(&mut flow);
        crate::input::settle(&mut flow, &response);
        assert!(flow.node_bounds("ci").is_none());
        let after = [
            flow.node_bounds("lint").unwrap(),
            flow.node_bounds("test").unwrap(),
        ];
        assert_eq!(after, before, "they stay where they were on screen");
        let now = harvest(&flow, &graph, &titles, &classes_of(&graph));
        assert!(now.nodes.iter().all(|n| n.parent.is_none()));
        assert_eq!(now.changes_since(&graph), "removed `CI`");
    }

    /// The selection is the answer to a question asked as a graph, and rides
    /// along with any edit; a node selected only to be edited is named by its
    /// edit alone.
    #[test]
    fn a_send_names_what_is_selected() {
        let (graph, mut flow, mut titles, look) = opened(
            "flowchart TB\n q{which?} --> a[retry]\n q --> b[give up]\n",
            "a",
        );
        let classes = classes_of(&graph);
        let now = harvest(&flow, &graph, &titles, &classes);
        assert_eq!(receipt(&now, &graph, &flow, &titles), "selected `retry`");

        rename(&mut flow, &mut titles, &classes, &look, "!");
        let now = harvest(&flow, &graph, &titles, &classes);
        let renamed = "renamed `retry` to `retry!`";
        assert_eq!(receipt(&now, &graph, &flow, &titles), renamed);
        flow.toggle_node_selection("b");
        assert_eq!(
            receipt(&now, &graph, &flow, &titles),
            format!("{renamed}; selected `give up`")
        );
    }

    /// Renaming replaced the node's content wholesale, which turned a
    /// decision's double border into a plain one and dropped its colour.
    #[test]
    fn renaming_keeps_the_shape_and_the_colour() {
        let (graph, mut flow, mut titles, look) = opened(
            "flowchart TB\n q{which?}:::hot --> a\n classDef hot stroke:#f85149\n",
            "q",
        );
        let before = flow.nodes().find(|n| n.id == "q").unwrap().content.clone();
        let mut editing = None;
        for key in [EDIT_KEY, "!", EDIT_KEY] {
            edit(
                &mut flow,
                &mut editing,
                &mut titles,
                &classes_of(&graph),
                key,
                &look,
            );
        }
        let after = &flow.nodes().find(|n| n.id == "q").unwrap().content;
        assert_eq!(titles["q"], "which?!");
        assert_eq!(after.border_type, before.border_type);
        assert_eq!(after.border_style, before.border_style);
    }

    #[test]
    fn a_title_can_be_typed_into_and_committed() {
        let (graph, mut flow, mut titles, look) =
            opened("flowchart TB\n a[parse] --> b[layout]\n", "b");
        let mut editing = None;
        let mut press = |key: &str, editing: &mut Option<Editing>| {
            edit(
                &mut flow,
                editing,
                &mut titles,
                &classes_of(&graph),
                key,
                &look,
            )
        };

        assert!(press(EDIT_KEY, &mut editing), "should start");
        for key in ["X", "Y"] {
            assert!(press(key, &mut editing), "should take text");
        }
        assert_eq!(
            editing.as_ref().map(|e| e.text.as_str()),
            Some("layoutXY"),
            "the buffer holds what was typed"
        );
        assert!(press(EDIT_KEY, &mut editing), "should commit");
        assert!(editing.is_none(), "the mode should close");
        assert!(!press("o", &mut editing), "keys belong to the graph again");
        assert_eq!(titles["b"], "layoutXY");
    }

    /// Escape, or the host saying the keys went elsewhere, gives up what was
    /// typed: the title is the one it began with, drawn as it was.
    #[test]
    fn typing_given_up_leaves_the_title_as_it_was() {
        let (graph, mut flow, mut titles, look) =
            opened("flowchart TB\n a[parse] --> b[layout]\n", "b");
        let classes = classes_of(&graph);
        let drawn = |flow: &Flow| flow.node("b").unwrap().content.text.to_string();
        let before = drawn(&flow);
        let mut editing = None;
        for key in [EDIT_KEY, "X", "space", "Y", "esc"] {
            assert!(edit(
                &mut flow,
                &mut editing,
                &mut titles,
                &classes,
                key,
                &look
            ));
        }
        assert!(editing.is_none());
        assert_eq!(titles["b"], "layout");
        // The chord a host that keeps Escape passes on does the same.
        let chord = Event::Key {
            key: "r".into(),
            mods: crate::input::Mods {
                ctrl: true,
                ..Default::default()
            },
        };
        assert_eq!(line_key(&chord).as_deref(), Some(GIVE_UP_KEY));
        for key in [EDIT_KEY, "Z", GIVE_UP_KEY] {
            assert!(edit(
                &mut flow,
                &mut editing,
                &mut titles,
                &classes,
                key,
                &look
            ));
        }
        assert!(editing.is_none());
        assert_eq!(titles["b"], "layout");
        assert_eq!(drawn(&flow), before);
        let now = harvest(&flow, &graph, &titles, &classes);
        assert_eq!(now.changes_since(&graph), UNCHANGED);
    }

    /// A line of text is edited as a shell's is: the caret moves, and what is
    /// typed or taken away is at the caret.
    #[test]
    fn the_caret_moves_and_typing_happens_where_it_is() {
        let mut open = Editing::on(Typing::Title("b".into()), "one two".into());
        let keys = |open: &mut Editing, keys: &[&str]| {
            for key in keys {
                assert!(open.key(key), "{key}");
            }
            (open.text.clone(), open.at)
        };
        assert_eq!(
            keys(&mut open, &["left", "left", "left", "X"]),
            ("one Xtwo".into(), 5)
        );
        assert_eq!(keys(&mut open, &["home", "delete"]), ("ne Xtwo".into(), 0));
        assert_eq!(keys(&mut open, &["end", "backspace"]), ("ne Xtw".into(), 6));
        assert_eq!(keys(&mut open, &["ctrl+w"]), ("ne ".into(), 3));
        assert_eq!(keys(&mut open, &["ctrl+w"]), ("".into(), 0));
        assert_eq!(
            keys(&mut open, &["a", "b", "c", "ctrl+a", "right", "ctrl+k"]),
            ("a".into(), 1)
        );
        assert_eq!(keys(&mut open, &["z", "ctrl+u"]), ("".into(), 0));
        assert_eq!(
            keys(&mut open, &["backspace", "delete", "left", "right"]),
            ("".into(), 0)
        );
        assert!(!open.key("up"), "no key of a line's");
        assert_eq!(open.shown(), CARET.to_string());
    }

    /// Every press of the space bar shows, where a drawing's wrap would drop a
    /// space at the end or beside another; what is kept has one where several
    /// were typed and none at either end.
    #[test]
    fn every_space_typed_is_drawn_and_what_is_kept_is_tidy() {
        let mut open = Editing::on(Typing::Title("b".into()), "a".into());
        let shown = |open: &Editing| open.shown().replace(HELD_SPACE, "_");
        for (key, drawn) in [
            ("space", "a_▌"),
            ("space", "a__▌"),
            ("b", "a__b▌"),
            ("space", "a__b_▌"),
        ] {
            assert!(open.key(key));
            assert_eq!(shown(&open), drawn, "after {key}");
        }
        // A space between two words, alone, is one a line may break at.
        let two = Editing::on(Typing::Title("b".into()), "a b".into());
        assert_eq!(two.shown(), "a b▌");
        assert_eq!(open.kept(), "a b");

        // On a node, drawn through the wrap, both spaces are there.
        let (graph, mut flow, mut titles, look) =
            opened("flowchart TB\n a[parse] --> b[ab]\n", "b");
        let classes = classes_of(&graph);
        let mut editing = None;
        for key in [EDIT_KEY, "space", "space"] {
            assert!(edit(
                &mut flow,
                &mut editing,
                &mut titles,
                &classes,
                key,
                &look
            ));
        }
        let drawn = flow.node("b").unwrap().content.text.to_string();
        assert_eq!(drawn.replace(HELD_SPACE, "_"), "ab__▌");
        for key in ["c", EDIT_KEY] {
            assert!(edit(
                &mut flow,
                &mut editing,
                &mut titles,
                &classes,
                key,
                &look
            ));
        }
        assert_eq!(titles["b"], "ab c");
    }

    /// Text arrives whole, as a JSON string: typed fast, two keys come as one
    /// piece, and a space in it or two alone are what was typed.
    #[test]
    fn typed_text_keeps_its_spaces_on_the_way_in() {
        let read = |line: &str| match commands(line).pop() {
            Some((_, Command::Paste(text))) => Some(text),
            _ => None,
        };
        assert_eq!(read("4 paste \"o \"\n").as_deref(), Some("o "));
        assert_eq!(read("5 paste \"  \"\n").as_deref(), Some("  "));
        assert_eq!(read("6 paste \" x\"\n").as_deref(), Some(" x"));
        assert_eq!(read("7 paste \"a  b\"\n").as_deref(), Some("a  b"));
        assert_eq!(
            read("8 paste \"say \\\"hi\\\"\"\n").as_deref(),
            Some("say \"hi\"")
        );
        // As an older host writes it, in words.
        assert_eq!(read("9 paste a b\n").as_deref(), Some("a b"));
        assert_eq!(commands("10 cancel\n")[0].1, Command::Cancel);
    }

    #[test]
    fn a_paste_types_into_a_title_and_nowhere_else() {
        let (graph, mut flow, mut titles, look) =
            opened("flowchart TB\n a[parse] --> b[layout]\n", "b");
        let classes = classes_of(&graph);
        let mut editing = None;
        assert!(
            !paste(&mut flow, &mut editing, &classes, "sx", &look),
            "outside a rename a paste does nothing, so its letters are no commands"
        );
        assert!(edit(
            &mut flow,
            &mut editing,
            &mut titles,
            &classes,
            EDIT_KEY,
            &look
        ));
        for _ in 0.."layout".len() {
            edit(
                &mut flow,
                &mut editing,
                &mut titles,
                &classes,
                "backspace",
                &look,
            );
        }
        assert!(paste(
            &mut flow,
            &mut editing,
            &classes,
            "place\tnodes",
            &look
        ));
        edit(
            &mut flow,
            &mut editing,
            &mut titles,
            &classes,
            EDIT_KEY,
            &look,
        );
        assert_eq!(titles["b"], "placenodes", "control characters are dropped");
        assert!(
            matches!(parse("paste identity  service".split_whitespace()), Some(Command::Paste(t)) if t == "identity service")
        );
    }

    /// The bug this guards: a title is wrapped to draw, `wrap` cuts a long word
    /// across lines, and reading the label back joined the pieces with spaces —
    /// so opening a graph and sending it untouched reported a rename.
    #[test]
    fn an_untouched_graph_comes_back_unchanged() {
        let source = "flowchart TB\n a[supercalifragilisticexpialidocious] --> b[two  spaces]\n b:::done\n a --> a\n b -->|the host sends lines or  a write lands| a";
        let (graph, flow, titles, _) = opened(source, "a");
        let now = harvest(&flow, &graph, &titles, &classes_of(&graph));
        assert_eq!(now.changes_since(&graph), UNCHANGED);
        assert_eq!(
            now.hash_of(),
            graph.hash_of(),
            "the same graph keeps its name"
        );
        let loops = now.edges().iter().filter(|e| e.from == e.to).count();
        assert_eq!(loops, 1, "a loop is on the drawing, and read off it once");
        let drawn = flow.edges().iter().find_map(|e| e.label.clone()).unwrap();
        assert!(
            drawn.contains('\n'),
            "the label is drawn wrapped: {drawn:?}"
        );
    }

    /// Neither a shape nor an undirected link is in the flow in a form the
    /// canvas can be asked for, so both are carried across from the open — a
    /// drag must not quietly turn a database into a box or a line into an
    /// arrow.
    #[test]
    fn a_shape_and_a_plain_link_survive_being_edited() {
        let (graph, mut flow, titles, _) = opened(
            "flowchart LR\nweb[web] --- db[(index)]\nweb --> cache[cache]",
            "db",
        );
        let at = flow.nodes().find(|n| n.id == "db").unwrap().position;
        flow.set_node_position("db", (at.x + 4.0, at.y + 2.0));

        let now = harvest(&flow, &graph, &titles, &classes_of(&graph));
        let shape = |id: &str| now.nodes.iter().find(|n| n.id == id).unwrap().shape.clone();
        assert_eq!(shape("db").as_deref(), Some("cyl"));
        assert_eq!(shape("web"), None);
        let joined = now.edges.iter().find(|e| e.to == "db").unwrap();
        let pointed = now.edges.iter().find(|e| e.to == "cache").unwrap();
        assert!(!joined.directed, "the line stayed a line");
        assert!(pointed.directed, "the arrow stayed an arrow");
    }

    /// The round trip both ends depend on: edit the flow, harvest it, write
    /// mermaid, and have the parser read back what was meant — whatever was
    /// typed into the name.
    #[test]
    fn an_edited_graph_comes_back_as_mermaid_that_parses() {
        let (graph, mut flow, mut titles, look) = opened(
            r#"{"nodes":[
                {"id":"a","title":"parse","detail":"read the source","class":"done"},
                {"id":"b","title":"layout","depends_on":["a"]}
            ]}"#,
            "b",
        );
        let mut editing = None;
        for key in [
            EDIT_KEY, "space", "-", "-", ">", "space", "[", "v", "2", "]", EDIT_KEY,
        ] {
            edit(
                &mut flow,
                &mut editing,
                &mut titles,
                &classes_of(&graph),
                key,
                &look,
            );
        }

        let now = harvest(&flow, &graph, &titles, &classes_of(&graph));
        assert_eq!(
            now.changes_since(&graph),
            "renamed `layout` to `layout --> [v2]`"
        );
        let a = now.nodes.iter().find(|n| n.id == "a").unwrap();
        assert_eq!(a.class.as_deref(), Some("done"));
        assert_eq!(a.detail.as_deref(), Some("read the source"));

        let reread = crate::mermaid::whole(&now.to_mermaid()).expect("our own output reads whole");
        assert_eq!(reread.nodes.len(), 2);
        assert_eq!(
            reread.nodes.iter().find(|n| n.id == "b").unwrap().title,
            "layout --> [v2]"
        );
        assert_eq!(reread.edges().len(), 1, "the a -> b edge survives");
    }

    #[test]
    fn a_space_reaches_the_title() {
        let (graph, mut flow, mut titles, look) =
            opened("flowchart TB\n a[parse] --> b[two]\n", "b");
        let mut editing = None;
        edit(
            &mut flow,
            &mut editing,
            &mut titles,
            &classes_of(&graph),
            EDIT_KEY,
            &look,
        );
        for key in ["space", "w", "o", "r", "d"] {
            assert!(
                edit(
                    &mut flow,
                    &mut editing,
                    &mut titles,
                    &classes_of(&graph),
                    key,
                    &look
                ),
                "`{key}` should be text"
            );
        }
        edit(
            &mut flow,
            &mut editing,
            &mut titles,
            &classes_of(&graph),
            EDIT_KEY,
            &look,
        );
        assert_eq!(titles["b"], "two word");
    }

    #[test]
    fn a_request_is_its_body_whatever_case_its_headers_are_in() {
        let mut two = std::io::Cursor::new(
            "POST / HTTP/1.1\r\nHost: ligament\r\ncontent-LENGTH: 8\r\n\r\n1 key a\n\
             POST / HTTP/1.1\r\nContent-Length: 7\r\n\r\n2 quit\n",
        );
        assert_eq!(request(&mut two).as_deref(), Some("1 key a\n"));
        assert_eq!(request(&mut two).as_deref(), Some("2 quit\n"));
        assert_eq!(request(&mut two), None, "and then the connection is done");
    }

    #[test]
    fn a_request_with_no_length_or_a_body_cut_short_is_not_one() {
        let mut bare = std::io::Cursor::new("POST / HTTP/1.1\r\n\r\n1 quit\n");
        assert_eq!(request(&mut bare), None);
        let mut short = std::io::Cursor::new("POST / HTTP/1.1\r\nContent-Length: 9\r\n\r\n1 qu");
        assert_eq!(request(&mut short), None);
    }

    /// A connection to the socket at `path`, as a host makes one.
    #[cfg(unix)]
    fn connect(path: &Path) -> impl std::io::Read + Write {
        std::os::unix::net::UnixStream::connect(path).unwrap()
    }

    #[cfg(windows)]
    fn connect(path: &Path) -> impl std::io::Read + Write {
        use socket2::{Domain, SockAddr, Socket, Type};
        let stream = Socket::new(Domain::UNIX, Type::STREAM, None).unwrap();
        stream.connect(&SockAddr::unix(path).unwrap()).unwrap();
        stream
    }

    #[cfg(any(unix, windows))]
    #[test]
    fn lines_posted_to_the_socket_are_held_before_they_are_answered() {
        use std::io::Read;
        let dir = std::env::temp_dir().join(format!("ligament-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("s");
        let (at, lines) = listen(Some(&path)).unwrap();
        assert_eq!(at, path, "it listens where it was told to");
        #[cfg(unix)]
        {
            let mode = std::os::unix::fs::PermissionsExt::mode(
                &std::fs::metadata(&path).unwrap().permissions(),
            );
            assert_eq!(mode & 0o777, 0o600, "the socket is its owner's alone");
        }
        let mut stream = connect(&path);
        for body in ["1 key a\n", "2 key b\n3 quit\n"] {
            write!(
                stream,
                "POST / HTTP/1.1\r\nContent-Length: {}\r\n\r\n{body}",
                body.len()
            )
            .unwrap();
            let mut answer = [0; 38];
            stream.read_exact(&mut answer).unwrap();
            assert!(answer.starts_with(b"HTTP/1.1 200 OK"));
            assert_eq!(
                lines.try_recv().as_deref(),
                Ok(body),
                "held by the time it answers"
            );
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// A host with no `mktemp` names no path, so the canvas makes the
    /// directory: its user's alone, and gone with the socket.
    #[cfg(any(unix, windows))]
    #[test]
    fn a_canvas_told_no_path_listens_in_a_directory_it_makes_and_takes_away() {
        use std::io::Read;
        let (path, lines) = listen(None).unwrap();
        let dir = path.parent().unwrap().to_path_buf();
        assert!(dir.starts_with(std::env::temp_dir()));
        assert!(
            path.as_os_str().len() < 100,
            "a socket's path has about a hundred bytes: {path:?}"
        );
        #[cfg(unix)]
        {
            let mode = std::os::unix::fs::PermissionsExt::mode(
                &std::fs::metadata(&dir).unwrap().permissions(),
            );
            assert_eq!(mode & 0o777, 0o700, "the directory is its owner's alone");
        }
        let mut stream = connect(&path);
        write!(
            stream,
            "POST / HTTP/1.1\r\nContent-Length: 7\r\n\r\n1 quit\n"
        )
        .unwrap();
        let mut answer = [0; 38];
        stream.read_exact(&mut answer).unwrap();
        assert_eq!(lines.try_recv().as_deref(), Ok("1 quit\n"));
        drop(stream);
        forget(&path);
        assert!(!dir.exists(), "the directory it made goes with the socket");
    }

    /// A canvas that was killed leaves its socket and directory, and no host
    /// has an `rm` on every system: the next canvas takes them, and nothing
    /// that is listened in, just made, or not a canvas's.
    #[cfg(any(unix, windows))]
    #[test]
    fn a_canvas_takes_away_what_one_that_was_killed_left() {
        let temp = std::env::temp_dir().join(format!("ligament-sweep-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&temp);
        let made = |name: &str| {
            let dir = temp.join(name);
            std::fs::create_dir_all(&dir).unwrap();
            dir
        };
        // Killed: its socket is there and nothing listens on it.
        let killed = made("ligament.0000dead");
        std::fs::write(killed.join(SOCKET_NAME), "").unwrap();
        // Killed before it bound: a directory and nothing in it.
        let unbound = made("ligament.00000bad");
        // Alive: one that answers.
        let alive = made("ligament.000a11fe");
        let _lines = listen(Some(&alive.join(SOCKET_NAME))).unwrap();
        // Not a canvas's, though nothing listens in it.
        let other = made("ligament-test");
        std::fs::write(other.join(SOCKET_NAME), "").unwrap();
        // Seven digits, where a canvas's has eight.
        let named_alike = made("ligament.0000dea");
        std::fs::write(named_alike.join(SOCKET_NAME), "").unwrap();

        sweep(&temp, LEFT_BEHIND_AFTER);
        assert!(
            killed.exists(),
            "one just made is not taken for left behind"
        );

        sweep(&temp, Duration::ZERO);
        assert!(!killed.exists(), "the socket and its directory go");
        assert!(!unbound.exists(), "and a directory nothing was bound in");
        assert!(alive.join(SOCKET_NAME).exists(), "one listened in stays");
        assert!(other.join(SOCKET_NAME).exists(), "and what no canvas made");
        assert!(named_alike.join(SOCKET_NAME).exists());

        forget(&alive.join(SOCKET_NAME));
        std::fs::remove_dir_all(&temp).unwrap();
    }

    /// A session closed with a canvas open removes nothing, so the canvas
    /// takes what it listened on with it: the socket, and its directory when
    /// that was all it held.
    #[cfg(any(unix, windows))]
    #[test]
    fn a_canvas_that_ends_takes_its_socket_and_its_empty_directory() {
        let made = |name: &str| {
            let dir = std::env::temp_dir().join(format!("ligament-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir(&dir).unwrap();
            dir
        };
        let alone = made("alone");
        let _ = listen(Some(&alone.join("s"))).unwrap();
        forget(&alone.join("s"));
        assert!(
            !alone.exists(),
            "a directory made for the socket goes with it"
        );

        let shared = made("shared");
        std::fs::write(shared.join("kept"), "theirs").unwrap();
        let _ = listen(Some(&shared.join("s"))).unwrap();
        forget(&shared.join("s"));
        assert!(!shared.join("s").exists());
        assert!(shared.join("kept").exists(), "anything else there stays");
        std::fs::remove_dir_all(&shared).unwrap();

        // Called again, or on what was never there, it does nothing.
        forget(&alone.join("s"));
    }

    #[test]
    fn a_control_line_for_a_space_parses() {
        let got = commands("1 key space\n");
        assert_eq!(got.len(), 1, "{got:?}");
        let Command::Input(Event::Key { key, .. }) = &got[0].1 else {
            panic!("{got:?}")
        };
        assert_eq!(key, "space");
    }

    #[test]
    fn resize_emit_and_quit_parse() {
        assert_eq!(
            commands("1 resize 60 20\n")[0].1,
            Command::Resize {
                columns: 60,
                rows: 20,
            }
        );
        assert_eq!(commands("3 quit\n")[0].1, Command::Quit);
    }
}
