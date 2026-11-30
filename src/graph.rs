//! The graph a model writes and a person edits.
//!
//! This is the canonical format. Mermaid arrives through
//! [`mermaid::parse`](crate::mermaid::parse) as an importer, because a model
//! that reaches for a diagram writes mermaid unprompted — but mermaid has no
//! syntax of its own for a node's status or the detail behind its label, and
//! the interaction model needs both. One format, one adapter in front of it.

/// How far from a handle a press still counts as grabbing it.
///
/// One cell, which on a three-row node divides it exactly as it looks: the top
/// border row reaches the target handle, the bottom border row reaches the
/// source handle, and the middle row is body you can drag the node by.
///
/// Neither of the obvious values works. rataflow's default of 1.5 is tuned for
/// nodes with room to spare: 1.5 from the top plus 1.5 from the bottom covers
/// all three rows, so pressing the middle starts a connection and the node
/// never moves. Half a cell goes the other way — a press on the border row
/// lands 0.5 away, the comparison is strict, and the handles become unhittable.
const HANDLE_HIT_RADIUS: f64 = 1.0;

use crate::paint::{self, Paint};
use crate::route::Line;
use rataflow::{
    Dagre, Edge as FlowEdge, EdgeMarker, EdgeStroke, EdgeStyle, Handle, HandlePosition,
    HandleStyle, LayoutDirection, Node as FlowNode, TextAnchor, TextContent, Theme,
};

/// Rows a group keeps free inside its top border: one for its name.
const GROUP_HEADER: f64 = 1.0;

/// The flow every drawing and canvas here is, its edges routed around the
/// nodes by [`crate::route`].
pub type Flow = rataflow::Flow<TextContent, Line>;

use ratatui::style::Style;
use ratatui::widgets::BorderType;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};

/// Which way the ranks run.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Direction {
    #[default]
    TopToBottom,
    BottomToTop,
    LeftToRight,
    RightToLeft,
}

impl Direction {
    /// The way the ranks run, as a change line says it.
    pub fn words(self) -> &'static str {
        match self {
            Self::TopToBottom => "top to bottom",
            Self::BottomToTop => "bottom to top",
            Self::LeftToRight => "left to right",
            Self::RightToLeft => "right to left",
        }
    }

    /// The other way round: down for across, across for down.
    pub fn turned(self) -> Self {
        match self {
            Self::TopToBottom => Self::LeftToRight,
            Self::BottomToTop => Self::RightToLeft,
            Self::LeftToRight => Self::TopToBottom,
            Self::RightToLeft => Self::BottomToTop,
        }
    }

    fn layout(self) -> LayoutDirection {
        match self {
            Self::TopToBottom => LayoutDirection::TopToBottom,
            Self::BottomToTop => LayoutDirection::BottomToTop,
            Self::LeftToRight => LayoutDirection::LeftToRight,
            Self::RightToLeft => LayoutDirection::RightToLeft,
        }
    }

    /// The sides an edge comes in by and goes out of, as the flow runs.
    fn sides(self) -> (HandlePosition, HandlePosition) {
        match self {
            Self::TopToBottom => (HandlePosition::Top, HandlePosition::Bottom),
            Self::BottomToTop => (HandlePosition::Bottom, HandlePosition::Top),
            Self::LeftToRight => (HandlePosition::Left, HandlePosition::Right),
            Self::RightToLeft => (HandlePosition::Right, HandlePosition::Left),
        }
    }

    /// Whether ranks stack vertically, which decides whether equal node widths
    /// matter. See [`Graph::to_flow`].
    pub(crate) fn is_vertical(self) -> bool {
        matches!(self, Self::TopToBottom | Self::BottomToTop)
    }
}

/// How a drawing looks, as against what it says.
///
/// Separate from [`Graph`] because none of it is graph data: the same graph
/// drawn light or dark, wrapped at eighteen or thirty, framed or not, is the
/// same graph. It is also why none of this is in a snapshot — presentation is
/// the host's, and the host says so on every call.
#[derive(Debug, Clone, PartialEq)]
pub struct Look {
    /// Which palette, which the host resolves from its own setting.
    pub theme: Theme,
    /// The longest a line of a node's label or an edge's may be before the
    /// label wraps.
    pub max_label: usize,
    /// Whether to fill the drawing's own background.
    ///
    /// This is what makes a drawing readable rather than lucky. A host sets a
    /// theme but draws on the terminal's background, and those can disagree —
    /// Claude Code set to dark in a light terminal leaves edges drawn in a dark
    /// grey on a light field. Filling the area means every foreground here
    /// contrasts with a background we chose, not one we inherited.
    ///
    /// It also replaces a frame. A filled panel already reads as one thing, so
    /// the transcript needs no border, and the canvas needs neither: a pane is
    /// its own frame and its own surface.
    pub panel: bool,
}

/// The shortest and the longest a label's line may be set to. Under six a
/// box holds a word of two letters a line; past eighty a label is a line of
/// the transcript and wraps nothing.
pub const MAX_LABEL: std::ops::RangeInclusive<usize> = 6..=80;

impl Look {
    /// The look with its labels wrapped at `cells`, held to [`MAX_LABEL`]: a
    /// host passes on the number a person set, whatever it is.
    pub fn with_max_label(mut self, cells: usize) -> Self {
        self.max_label = cells.clamp(*MAX_LABEL.start(), *MAX_LABEL.end());
        self
    }
}

impl Default for Look {
    fn default() -> Self {
        Self {
            theme: theme_named("dark"),
            // Eighteen because a box is the label plus two border cells, and
            // three of those side by side still fit the half-width pane a
            // canvas opens at. An edge's label wraps there too: measured on
            // 37 state charts whose labels are sentences, wrapping at 14 to
            // 36 against not at all, eighteen drew them 19% narrower and 4%
            // taller, and no width between drew fewer labels across a line.
            max_label: 18,
            panel: false,
        }
    }
}

/// The colour of what is selected and what can be pressed: a selected node's
/// border, its handles, the name in the strip, a key in the list of keys.
///
/// rataflow's is a lighter grey, which says "selected" only by being brighter
/// than the grey beside it. A hue says it at a glance, and this one is Claude
/// Code's own for a thing to act on, so a pane reads as part of its host.
const ACCENT_ON_DARK: ratatui::style::Color = ratatui::style::Color::Rgb(177, 185, 249);
const ACCENT_ON_LIGHT: ratatui::style::Color = ratatui::style::Color::Rgb(87, 105, 247);

/// ligament's own colour, for the two things that are its own: a version's
/// label, and a link or a node as the person has just made or changed it.
///
/// Not one colour but a fade, from an ember orange into a sky blue: a ligament
/// is what runs between two ends, and so is this. Warm into cool keeps the two
/// ends apart on a link three cells long, where the fade this replaced, the
/// host's periwinkle into an orchid pink, read as one lavender. A changed link
/// fades along its length from where it leaves to where it lands, and a label
/// across its letters. Flat colours were tried first, a rose, an acid lime, a
/// pistachio and a magenta, and each read as some other tool's accent. On a
/// light ground both ends are taken deeper.
const BRAND_ON_DARK: ratatui::style::Color = ratatui::style::Color::Rgb(255, 154, 92);
const BRAND_ON_LIGHT: ratatui::style::Color = ratatui::style::Color::Rgb(194, 80, 15);

/// Where the fade ends. Mixed straight, channel by channel, so its middle is a
/// muted mauve: turned through the hues it passed a pink and a purple and
/// read as a rainbow. Nothing is drawn in either end alone: flat, the orange
/// reads as Claude Code's own and the blue as the selection's.
const BRAND_END_ON_DARK: ratatui::style::Color = ratatui::style::Color::Rgb(90, 169, 255);
const BRAND_END_ON_LIGHT: ratatui::style::Color = ratatui::style::Color::Rgb(30, 100, 220);

/// The near end of the fade and its far end, by which palette a theme is.
fn brand_ends(theme: &Theme) -> (ratatui::style::Color, ratatui::style::Color) {
    if theme.palette().accent == ACCENT_ON_LIGHT {
        (BRAND_ON_LIGHT, BRAND_END_ON_LIGHT)
    } else {
        (BRAND_ON_DARK, BRAND_END_ON_DARK)
    }
}

/// The fade's near end, the orange: what a host is told ligament's colour
/// is, and what a canvas falls back to for a link it has no marker left for.
pub fn brand(theme: &Theme) -> ratatui::style::Color {
    brand_ends(theme).0
}

/// The fade at `along`, from 0 at [`brand`] to 1 at its far end.
pub fn fade(theme: &Theme, along: f64) -> ratatui::style::Color {
    use ratatui::style::Color::Rgb;
    let (Rgb(r0, g0, b0), Rgb(r1, g1, b1)) = brand_ends(theme) else {
        return brand(theme);
    };
    let along = along.clamp(0.0, 1.0);
    let mix = |from: u8, to: u8| {
        (f64::from(from) + (f64::from(to) - f64::from(from)) * along).round() as u8
    };
    Rgb(mix(r0, r1), mix(g0, g1), mix(b0, b1))
}

/// A colour as CSS writes it, for a host that draws ligament's words itself.
pub fn css(colour: ratatui::style::Color) -> Option<String> {
    // A palette may name a colour by its index among a terminal's 256.
    match crate::render::cells::word(colour) {
        crate::render::cells::DEFAULT_COLOR => None,
        rgb => Some(format!("#{rgb:06x}")),
    }
}

/// rataflow's palette for a theme word, dark unless it says light, with the
/// selection in a hue.
fn theme_named(name: &str) -> Theme {
    let (theme, accent) = match name {
        "light" => (Theme::Light, ACCENT_ON_LIGHT),
        _ => (Theme::Dark, ACCENT_ON_DARK),
    };
    let mut palette = theme.palette();
    palette.accent = accent;
    Theme::Custom(palette)
}

impl Look {
    /// The look named by a theme word, or the default theme when it is unknown.
    pub fn with_theme_named(mut self, name: &str) -> Self {
        self.theme = theme_named(name);
        self
    }
}

/// The classes this renderer draws a glyph for.
///
/// A class is whatever the author wrote. These four get a glyph because a plan
/// is the common case, not because the format knows what a plan is — an
/// architecture diagram has no "done", and a state machine's nodes are states
/// rather than tasks. Anything else is carried and not drawn, which is what a
/// hand-written `:::brandColour` needs.
pub(crate) const GLYPHS: [(&str, char); 4] = [
    ("done", '✓'),
    ("doing", '●'),
    ("skipped", '○'),
    ("failed", '✗'),
];

/// The glyph a class draws as, if this renderer knows one for it.
pub(crate) fn glyph_of(class: Option<&str>) -> Option<char> {
    let class = class?;
    GLYPHS
        .iter()
        .find(|(name, _)| *name == class)
        .map(|(_, glyph)| *glyph)
}

/// The glyph and its space, for putting a label back together.
pub(crate) fn prefix_of(class: Option<&str>) -> String {
    glyph_of(class).map(|g| format!("{g} ")).unwrap_or_default()
}

/// The shapes this renderer draws a border for.
///
/// A shape is whatever the author wrote, in mermaid's vocabulary: since 11.3 it
/// names ~30 of them, and the names carry the meaning — `cyl` is documented as
/// a database, `diam` as a decision, `circle` as a start, `dbl-circ` as a stop.
/// These get a border because a terminal has about five legible ones and these
/// are the distinctions worth one, not because the format knows what a diagram
/// is for. Anything else is carried and drawn like any other node.
///
/// What is deliberately absent: `fr-rect` and `st-rect` — a subroutine and a
/// multi-process — draw ordinary. There is no border that says "framed", and a
/// subroutine drawn like a database is worse than one drawn plain.
///
/// No shape is given a dashed border. Nothing in mermaid's vocabulary means
/// *provisional*, and inventing a name for one would be this file having an
/// opinion about what a graph is for. A node is dashed when its colours ask,
/// with `stroke-dasharray`, which is how mermaid is asked ([`paint_node`]).
const BORDERS: [(&str, BorderType); 23] = [
    // A decision.
    ("diam", BorderType::Double),
    ("diamond", BorderType::Double),
    ("decision", BorderType::Double),
    ("hex", BorderType::Double),
    ("hexagon", BorderType::Double),
    ("choice", BorderType::Double),
    // A store.
    ("cyl", BorderType::Thick),
    ("cylinder", BorderType::Thick),
    ("lin-cyl", BorderType::Thick),
    ("h-cyl", BorderType::Thick),
    ("db", BorderType::Thick),
    ("database", BorderType::Thick),
    ("datastore", BorderType::Thick),
    ("queue", BorderType::Thick),
    ("doc", BorderType::Thick),
    ("docs", BorderType::Thick),
    ("document", BorderType::Thick),
    // A terminal, or a bar: the things a diagram draws filled.
    ("circle", BorderType::QuadrantOutside),
    ("dbl-circ", BorderType::QuadrantOutside),
    ("start", BorderType::QuadrantOutside),
    ("stop", BorderType::QuadrantOutside),
    ("fork", BorderType::QuadrantOutside),
    ("join", BorderType::QuadrantOutside),
];

/// The border a node draws with: the shape's, if this renderer knows one.
pub(crate) fn border_of(shape: Option<&str>) -> BorderType {
    let Some(shape) = shape else {
        return ORDINARY;
    };
    BORDERS
        .iter()
        .find(|(name, _)| name.eq_ignore_ascii_case(shape.trim()))
        .map(|(_, border)| *border)
        .unwrap_or(ORDINARY)
}

/// What a node draws like when nothing says otherwise.
const ORDINARY: BorderType = BorderType::Rounded;

/// The narrowest a node with an edge back to itself is drawn: a top of three
/// cells between its corners, so the loop lands a cell away from the middle,
/// where an edge from the rank above does.
pub(crate) const LOOP_WIDTH: f64 = 7.0;

/// The strokes an edge can be drawn with, and the characters for each:
/// horizontal, vertical, and corners clockwise from the top left. Dashed lines
/// have no corner glyphs of their own, so a dotted edge turns on rounded ones.
pub(crate) const STROKES: [(&str, char, char, [char; 4]); 2] = [
    ("dotted", '┄', '┆', ['╭', '╮', '╰', '╯']),
    ("thick", '━', '┃', ['┏', '┓', '┗', '┛']),
];

/// The line an edge draws with, if it names a stroke other than the ordinary
/// one.
fn stroke_of(stroke: Option<&str>) -> Option<EdgeStroke> {
    let (_, horizontal, vertical, corners) =
        STROKES.iter().find(|(name, ..)| Some(*name) == stroke)?;
    Some(EdgeStroke::Chars {
        horizontal: *horizontal,
        vertical: *vertical,
        corners: *corners,
    })
}

/// The handle characters that match a border, clockwise from the top.
///
/// Read off the border's own symbol set rather than tabulated, because a
/// handle is drawn over the border and anything else punches a hole in it —
/// and because the sides are not always mirror images: a quadrant border's
/// left is `▌` and its right is `▐`.
pub(crate) fn handle_chars(border: BorderType) -> (char, char, char, char) {
    let set = BorderType::border_symbols(border);
    let first = |s: &str| s.chars().next().unwrap_or('─');
    (
        first(set.horizontal_top),
        first(set.vertical_right),
        first(set.horizontal_bottom),
        first(set.vertical_left),
    )
}

/// How many changed edges are named before the line gives up and counts them.
const NAMED_EDGES: usize = 3;

/// An edge's two ends, by node id: what a change line matches edges by.
type Ends<'a> = (&'a str, &'a str);

/// Edges grouped by their ends, and the ends in the order first written.
fn by_ends(edges: &[Edge]) -> (Vec<Ends<'_>>, HashMap<Ends<'_>, Vec<&Edge>>) {
    let mut order = Vec::new();
    let mut held: HashMap<Ends, Vec<&Edge>> = HashMap::new();
    for edge in edges {
        let ends = (edge.from.as_str(), edge.to.as_str());
        let list = held.entry(ends).or_default();
        if list.is_empty() {
            order.push(ends);
        }
        list.push(edge);
    }
    (order, held)
}

/// The links `gained` holds beyond `lost`, by their ends. Each edge more
/// between two nodes is one link, so a pair joined twice over counts twice.
fn more<'a>(
    ends: &[Ends<'a>],
    gained: &HashMap<Ends<'a>, Vec<&'a Edge>>,
    lost: &HashMap<Ends<'a>, Vec<&'a Edge>>,
) -> Vec<Ends<'a>> {
    let count = |held: &HashMap<Ends<'a>, Vec<&'a Edge>>, ends: &Ends<'a>| {
        held.get(ends).map_or(0, Vec::len)
    };
    ends.iter()
        .flat_map(|e| std::iter::repeat_n(*e, count(gained, e).saturating_sub(count(lost, e))))
        .collect()
}

/// How many characters of node titles a one-line summary spends.
const TITLES_BUDGET: usize = 48;

/// How much of a title the diff line quotes before cutting it.
///
/// A title is a label, not a sentence — but nothing stops someone typing a
/// sentence into a node, and the diff line is one line in a prompt.
const NAMED_TITLE: usize = 24;

/// One node: a short title for the box, and the detail that does not fit in it.
///
/// `title` is a label, not a sentence. A plan step as a model writes it runs to
/// a full line, and a graph of those is 441 columns wide at four nodes —
/// measured, not guessed. The long form belongs in `detail`, which a canvas
/// shows for the selected node and a transcript leaves to the prose around the
/// drawing.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Node {
    pub id: String,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    /// A class, as mermaid's `:::name` carries one.
    ///
    /// Open on purpose: the format should not have opinions about what a graph
    /// is for. [`GLYPHS`] decides which classes draw as something; the rest are
    /// kept so they survive a round trip and mean whatever the author meant.
    ///
    /// One, not many: `:::` takes a single class, and a `Vec` here would need
    /// syntax mermaid does not have.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub class: Option<String>,
    /// Ids this node waits for, folded into edges by [`Graph::edges`].
    ///
    /// The reason to accept prerequisites per node as well as an edge list: a
    /// model asked for edges narrates them in reading order and emits a chain
    /// where the truth is a fan. Asked instead what each step waits for, it
    /// answers each on its own terms, and genuine parallelism survives.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub depends_on: Vec<String>,
    /// What this node is, as mermaid's `@{ shape: }` names it.
    ///
    /// Open for the same reason [`Node::class`] is, and the pair is the whole
    /// vocabulary: `shape` is what a node *is* and draws as a border,
    /// `class` is what state it is *in* and draws as a glyph. Neither is a
    /// closed set, so a state machine, an architecture and a plan can each
    /// bring their own words and lose nothing on the way through.
    ///
    /// [`BORDERS`] decides which shapes draw as something; the rest are kept so
    /// they survive a round trip and mean whatever the author meant.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shape: Option<String>,
    /// Colours of its own, as mermaid's `style` gives them; they outrank its
    /// class's. See [`crate::paint`].
    #[serde(default, skip_serializing_if = "Paint::is_empty")]
    pub paint: Paint,
    /// The group this node sits in, by its id, as a mermaid `subgraph` holds
    /// its nodes.
    ///
    /// A group is a node like any other, with a title, a class and edges of
    /// its own; what makes it one is that others name it here. Kept on the
    /// child rather than as a list on the group, because that is how rataflow
    /// and dagre take it, and one node cannot then sit in two. Not a version's
    /// parent, which is `parent=` in a fence's info string and about history.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent: Option<String>,
}

/// One edge, pointing somewhere or merely joining two nodes.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Edge {
    pub from: String,
    pub to: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// Whether the edge carries an arrowhead.
    ///
    /// Mermaid's `---` is a link with no direction, and an architecture diagram
    /// is full of them: two services that talk, a module that belongs to a
    /// layer. Drawing one as an arrow asserts a direction nobody wrote.
    #[serde(default = "yes", skip_serializing_if = "is_yes")]
    pub directed: bool,
    /// Whether it points back as well, as mermaid's `<-->` says: two parts
    /// that each call the other. Only a directed edge can.
    #[serde(default, skip_serializing_if = "is_no")]
    pub two_way: bool,
    /// How the line is drawn, as mermaid's `-.->` and `==>` say it: `dotted`
    /// or `thick`, and absent for an ordinary line.
    ///
    /// Closed, unlike [`Node::shape`]: mermaid spells a stroke in the link
    /// itself and has nowhere to carry one it does not know, so [`STROKES`]
    /// is the whole vocabulary and [`Graph::check`] refuses the rest.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stroke: Option<String>,
    /// Colours, as mermaid's `linkStyle` gives them. See [`crate::paint`].
    #[serde(default, skip_serializing_if = "Paint::is_empty")]
    pub paint: Paint,
}

/// Whether `name` can be written bare: letters, digits, `_`, and `-` only
/// between them, since a `-` beside another starts a link. Not `end`, which
/// mermaid reads as the close of a subgraph wherever it stands.
pub(crate) fn is_name(name: &str) -> bool {
    name != "end"
        && !name.is_empty()
        && !name.starts_with('-')
        && !name.ends_with('-')
        && !name.contains("--")
        && name
            .chars()
            .all(|c| c.is_alphanumeric() || c == '_' || c == '-')
}

fn yes() -> bool {
    true
}

fn is_yes(b: &bool) -> bool {
    *b
}

fn is_no(b: &bool) -> bool {
    !*b
}

/// Which of mermaid's diagrams a graph is written as.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Diagram {
    #[default]
    Flowchart,
    State,
}

fn is_flowchart(diagram: &Diagram) -> bool {
    *diagram == Diagram::Flowchart
}

/// A whole graph, as it crosses between a model, a person and this engine.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Graph {
    #[serde(default)]
    pub direction: Direction,
    #[serde(default)]
    pub nodes: Vec<Node>,
    #[serde(default)]
    pub edges: Vec<Edge>,
    /// The colours each class is drawn in, as mermaid's `classDef` gives
    /// them; `default` is every node's. See [`crate::paint`].
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub classes: BTreeMap<String, Paint>,
    /// A label for the graph across its versions, as mermaid's frontmatter
    /// `title:` gives it. It identifies nothing: two graphs may share one, and
    /// a version links to another only by `parent=`. It is part of the text the
    /// hash is computed from, so a new title is a new version.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// The diagram this graph asks to be written as. One read from a
    /// `stateDiagram` goes back out as one, so whoever wrote it reads their
    /// own language back, for as long as a state diagram can say all the
    /// graph holds; past that it is written as a flowchart, which can.
    #[serde(default, skip_serializing_if = "is_flowchart")]
    pub diagram: Diagram,
}

impl Graph {
    /// Every edge, the `depends_on` prerequisites folded in.
    ///
    /// An edge or prerequisite naming no node is dropped rather than refused: a
    /// model mistyping one id should cost that edge, not the drawing. So is a
    /// repeat — an edge written twice, or a prerequisite an edge already says —
    /// since rataflow would draw both on one path and the text would name one
    /// graph two ways.
    pub fn edges(&self) -> Vec<Edge> {
        let ids: HashSet<&str> = self.nodes.iter().map(|n| n.id.as_str()).collect();
        let mut out: Vec<Edge> = Vec::new();
        let mut seen: HashSet<(&str, &str)> = HashSet::new();
        for edge in &self.edges {
            if !ids.contains(edge.from.as_str()) || !ids.contains(edge.to.as_str()) {
                continue;
            }
            seen.insert((&edge.from, &edge.to));
            if !out.contains(edge) {
                out.push(edge.clone());
            }
        }
        for node in &self.nodes {
            for from in &node.depends_on {
                if ids.contains(from.as_str()) && seen.insert((from, &node.id)) {
                    out.push(Edge {
                        from: from.clone(),
                        to: node.id.clone(),
                        label: None,
                        directed: true,
                        two_way: false,
                        stroke: None,
                        paint: Paint::new(),
                    });
                }
            }
        }
        out
    }

    /// Refuses what the mermaid text could not carry back.
    ///
    /// A title can hold anything, because it is written quoted. An id, a class
    /// and a shape are written bare — mermaid has no quoting for them — so each
    /// is held to letters, digits, `_` and single `-`. A stroke is spelled by
    /// the link itself, so only one in [`STROKES`] can be written.
    pub fn check(&self) -> Result<(), Error> {
        // One line, since frontmatter holds it as one.
        if let Some(title) = self
            .title
            .as_ref()
            .filter(|t| t.chars().any(char::is_control))
        {
            return Err(Error::Parse(format!(
                "`{}` is not a title: one line of text",
                title.escape_debug()
            )));
        }
        for node in &self.nodes {
            let names = [
                ("node id", Some(&node.id)),
                ("class", node.class.as_ref()),
                ("shape", node.shape.as_ref()),
            ];
            // `end` closes a subgraph and names a state: an id a state
            // diagram may hold, which `to_mermaid` renames in a flowchart.
            let is_end_state = |what: &str, name: &str| {
                what == "node id" && name == "end" && self.diagram == Diagram::State
            };
            for (what, name) in names {
                if let Some(name) = name.filter(|n| !is_name(n) && !is_end_state(what, n)) {
                    return Err(Error::Parse(format!(
                        "`{name}` is not a {what}: use letters, digits, `_` and `-`"
                    )));
                }
            }
        }
        for stroke in self.edges.iter().filter_map(|e| e.stroke.as_deref()) {
            if !STROKES.iter().any(|(name, ..)| *name == stroke) {
                return Err(Error::Parse(format!(
                    "`{stroke}` is not a stroke: `dotted`, `thick`, or none"
                )));
            }
        }
        let paints = self
            .classes
            .values()
            .chain(self.nodes.iter().map(|n| &n.paint))
            .chain(self.edges.iter().map(|e| &e.paint));
        for (name, value) in paints.flatten() {
            if !paint::is_declaration(name, value) {
                return Err(Error::Parse(format!(
                    "`{name}:{value}` is not a colour declaration mermaid can carry"
                )));
            }
        }
        if let Some(name) = self.classes.keys().find(|n| !is_name(n)) {
            return Err(Error::Parse(format!(
                "`{name}` is not a class: use letters, digits, `_` and `-`"
            )));
        }
        if let Some(e) = self.edges.iter().find(|e| e.two_way && !e.directed) {
            return Err(Error::Parse(format!(
                "`{} -> {}` points both ways but not at all: a two-way edge is directed",
                e.from, e.to
            )));
        }
        self.check_groups()
    }

    /// Every group a node's `parent` names is a node, no group holds itself
    /// however deep, and a group has no shape: its border is what makes it
    /// one, and `subgraph` has no way to write another.
    ///
    /// Refused rather than dropped, unlike an edge naming no node: a node out
    /// of its group is silently somewhere else, and the writer, which walks
    /// the groups from the top, would not reach a node inside a cycle at all.
    fn check_groups(&self) -> Result<(), Error> {
        let parent: HashMap<&str, Option<&str>> = self
            .nodes
            .iter()
            .map(|n| (n.id.as_str(), n.parent.as_deref()))
            .collect();
        for node in &self.nodes {
            let Some(group) = node.parent.as_deref() else {
                continue;
            };
            if !parent.contains_key(group) {
                return Err(Error::Parse(format!(
                    "`{}` sits in `{group}`, which is not a node",
                    node.id
                )));
            }
            // A walk up that meets the node again is a cycle; one longer than
            // the graph has met another cycle above it, reported from there.
            let mut at = Some(group);
            for _ in 0..self.nodes.len() {
                let Some(up) = at else { break };
                if up == node.id {
                    return Err(Error::Parse(format!(
                        "`{}` sits inside itself, through `{group}`",
                        node.id
                    )));
                }
                at = parent.get(up).copied().flatten();
            }
        }
        let groups: HashSet<&str> = self
            .nodes
            .iter()
            .filter_map(|n| n.parent.as_deref())
            .collect();
        if let Some(n) = self
            .nodes
            .iter()
            .find(|n| n.shape.is_some() && groups.contains(n.id.as_str()))
        {
            return Err(Error::Parse(format!(
                "`{}` is a group, which has no shape but its box",
                n.id
            )));
        }
        Ok(())
    }

    /// The nodes in the order they are written: each group followed by what
    /// it holds, depth first, and the depth of each.
    ///
    /// Also the order a read gives back, so a graph's nodes come out of a
    /// round trip in this order whatever order they went in.
    pub fn nesting(&self) -> Vec<(&Node, usize)> {
        fn walk<'a>(
            graph: &'a Graph,
            group: Option<&str>,
            depth: usize,
            out: &mut Vec<(&'a Node, usize)>,
        ) {
            for node in graph.nodes.iter().filter(|n| n.parent.as_deref() == group) {
                out.push((node, depth));
                walk(graph, Some(node.id.as_str()), depth + 1, out);
            }
        }
        let mut out = Vec::with_capacity(self.nodes.len());
        walk(self, None, 0, &mut out);
        out
    }

    /// Whether some node sits in this one.
    pub fn is_group(&self, id: &str) -> bool {
        self.nodes.iter().any(|n| n.parent.as_deref() == Some(id))
    }

    /// The colours a node draws in: every node's class, then its own, then
    /// its `style`, each outranking the one before.
    pub(crate) fn paint_of(&self, node: &Node) -> Paint {
        let mut out = self.classes.get("default").cloned().unwrap_or_default();
        if let Some(own) = node.class.as_deref().and_then(|c| self.classes.get(c)) {
            out.extend(own.clone());
        }
        out.extend(node.paint.clone());
        out
    }

    /// A group as a node: a frame with its name on the first row inside,
    /// from the top-left, so the border is left to the edges that cross it
    /// and the rest of the frame to what it holds. The layout sizes it to hold
    /// them and keeps the name's row clear (`Dagre::with_group_header`).
    ///
    /// No background of its own, selected or not, and not opaque, so the
    /// edges inside it and across it, drawn first, still show: a background
    /// counts as drawing every cell, and would blank them. That is how
    /// rataflow's own hierarchy example builds a group.
    pub(crate) fn group_node(&self, n: &Node, theme: &Theme) -> FlowNode<TextContent> {
        let title = format!(
            "{}{}",
            prefix_of(n.class.as_deref()),
            n.title.replace('\n', " ")
        );
        let mut node = FlowNode::from_text(n.id.as_str(), (0.0, 0.0), title.as_str());
        node.content.text_anchor = TextAnchor::TopLeft;
        node.content.background = Some(None);
        node.content.selected_background = Some(None);
        paint_node(&mut node.content, &self.paint_of(n), theme);
        node.opaque = false;
        // Handles as the graph says: a group some edge names takes part in
        // connections like any node, with the handles any node has; one whose
        // edges all go to what it holds is only a frame, where a handle would
        // be noise.
        let is_linked = self.edges().iter().any(|e| e.from == n.id || e.to == n.id);
        if !is_linked {
            let (into, out_of) = self.direction.sides();
            node.handles = vec![
                Handle::target(into).with_hidden(true),
                Handle::source(out_of).with_hidden(true),
            ];
        }
        // At least as wide as its name with a cell either side, inside the
        // border; the layout takes this as the least a group may be.
        node.width = (columns(&title) + 4) as f64;
        node.parent_id = n.parent.clone();
        node
    }

    /// The node label as it is drawn: the status glyph, then the title, wrapped.
    ///
    /// The glyph counts toward the first line's width, which is why wrapping
    /// happens after it is joined on rather than to the title alone.
    fn label(node: &Node, look: &Look) -> String {
        let whole = format!("{}{}", prefix_of(node.class.as_deref()), node.title);
        wrap(&whole, look.max_label)
    }

    /// Builds a laid-out [`Flow`], with the choices this renderer has settled on.
    ///
    /// Four choices were measured rather than chosen, and each looks arbitrary
    /// without the comparison that produced it:
    ///
    /// - **Handles blended into the border.** A handle is where you aim a
    ///   connection; drawn as itself it punches `●` through every node's edge
    ///   and the graph reads as a bullet list gone wrong. Styled as the border
    ///   character it sits on, it disappears.
    /// - **Odd widths, vertical flows only.** A node of even width has its
    ///   centre on a cell boundary and one of odd width mid-cell, so a straight
    ///   run between the two floors to a dogleg. Padding every even width by a
    ///   column puts every centre mid-cell; equal widths did the same at the cost
    ///   of every short label growing to the longest. Flowing left to right the
    ///   ranks align on height, which is already uniform.
    /// - **Box drawing, not braille.** rataflow can rasterize an edge as braille
    ///   sub-cell dots, which carries two and a half times the vertical
    ///   resolution and crosses other edges without merging. Compared side by
    ///   side at this scale it reads worse: a graph of ten nodes has no curves
    ///   to resolve, and braille loses the junction glyphs that make a fan
    ///   legible. It stays the better choice for dense or diagonal work.
    /// - **A constant rank gap.** Sized to the node along the flow axis, one
    ///   long label stretches every arrow in the diagram — 75 columns for a
    ///   three-node chain, 45 with a constant. Three rows down, four columns
    ///   across: two is too tight and the arrowheads collapse onto the junction
    ///   row. With an edge label anywhere, dagre gives labels ranks of their own
    ///   and halves the gap either side of one, so across it grows to six
    ///   columns to keep two around a label. Down, three holds: measured on
    ///   the corpus, four made every edge in a graph with one label a row
    ///   taller than in a graph with none (744 rows summed against 693; the
    ///   five plans with a label 11 to 12% shorter at three), with no defect,
    ///   bend or crossing more; two let a fan leave its node by the sides.
    pub fn to_flow(&self, look: &Look) -> Result<Flow, Error> {
        let loops: HashSet<String> = self
            .edges()
            .into_iter()
            .filter(|e| e.from == e.to)
            .map(|e| e.from)
            .collect();
        let nodes: Vec<FlowNode<TextContent>> = self
            .nodes
            .iter()
            .map(|n| {
                if self.is_group(&n.id) {
                    return self.group_node(n, &look.theme);
                }
                let mut node = FlowNode::from_text(n.id.as_str(), (0.0, 0.0), Self::label(n, look));
                node.content.border_type = border_of(n.shape.as_deref());
                paint_node(&mut node.content, &self.paint_of(n), &look.theme);
                // A loop's two ends need a top with room for both.
                if loops.contains(&n.id) {
                    node.width = node.width.max(LOOP_WIDTH);
                }
                if self.direction.is_vertical() && node.width % 2.0 == 0.0 {
                    node.width += 1.0;
                }
                node.parent_id = n.parent.clone();
                node
            })
            .collect();
        let edges: Vec<FlowEdge<Line>> = self
            .edges()
            .iter()
            .enumerate()
            .map(|(i, e)| {
                let edge = FlowEdge::new(format!("e{i}"), e.from.as_str(), e.to.as_str());
                let edge = match &e.label {
                    Some(l) => edge.with_label(fold(l, look.max_label)),
                    None => edge,
                };
                let stroke = stroke_of(e.stroke.as_deref());
                let canvas = look.theme.palette().canvas_bg;
                let (stroked, text) =
                    (paint::line(&e.paint, canvas), paint::text(&e.paint, canvas));
                let is_plain = stroked.is_none() && text.is_none();
                if e.directed && !e.two_way && stroke.is_none() && is_plain {
                    return edge.with_content(Line::new(None));
                }
                let mut style = EdgeStyle::default();
                if let Some(c) = stroked {
                    style = style.with_stroke_style(Style::default().fg(c));
                }
                if let Some(c) = text {
                    style = style.with_label_style(Style::default().fg(c));
                }
                // A line, not an arrow: rataflow draws an arrowhead by default,
                // and an undirected link should not claim one.
                if !e.directed {
                    style = style.with_no_markers();
                }
                // rataflow points a start marker away from its node, the way
                // the line leaves; the arrowhead `<-->` asks for points in, so
                // each side gets the glyph of the opposite one.
                if e.two_way {
                    style = style.with_marker_start(EdgeMarker::CustomDirectional {
                        left: '▶',
                        right: '◀',
                        top: '▼',
                        bottom: '▲',
                    });
                }
                if let Some(stroke) = stroke {
                    style = style.with_stroke(stroke);
                }
                edge.with_content(Line::new(Some(style)))
            })
            .collect();

        let mut flow = Flow::with_graph(nodes, edges).map_err(Error::Flow)?;
        let has_labels = flow.edges().iter().any(|e| e.label.is_some());
        let rank_spacing = match (self.direction.is_vertical(), has_labels) {
            (true, false) => 3.0,
            (true, true) => 3.0,
            (false, false) => 4.0,
            (false, true) => 6.0,
        };
        let layout = Dagre::new()
            .with_direction(self.direction.layout())
            .with_rank_spacing(rank_spacing)
            .with_margin(0.0)
            .with_group_header(GROUP_HEADER);
        // Planned rather than applied, to keep where dagre made room for each
        // label: it is laid out as a box in a rank of its own, which is what
        // a labelled graph's taller ranks pay for. The edges are this app's,
        // so the room goes on them, for as long as their nodes stay put.
        if let Some(plan) = layout.plan(&flow) {
            plan.apply(&mut flow);
            crate::route::keep_label_rooms(&mut flow, |id| {
                let points = plan.edge_points(id).map(<[_]>::to_vec).unwrap_or_default();
                (plan.label_position(id), points)
            });
        }

        Ok(dress(flow.with_theme(look.theme)))
    }
}

/// Colours a node's border and text as its paint asks, and clears what it no
/// longer asks for, so a node whose class changes on the canvas loses the old
/// class's colours.
///
/// A node is filled as it asks and stands on that, or on the theme's surface;
/// a group has no background, edges running through it, and stands on the
/// canvas. Each colour is drawn where it shows there, and on a fill the text
/// is always one that reads: selected too, where the theme's own would not.
pub(crate) fn paint_node(content: &mut TextContent, painted: &Paint, theme: &Theme) {
    let palette = theme.palette();
    let fg = |c| Style::default().fg(c);
    if content.background == Some(None) {
        let ground = palette.canvas_bg;
        content.border_style = paint::border(painted, ground).map(fg);
        content.text_style = paint::text(painted, ground).map(fg);
    } else {
        let fill = paint::fill(painted);
        let ground = fill.unwrap_or(palette.surface);
        let text = paint::text(painted, ground).or(fill.map(|_| paint::readable(ground)));
        let on_fill = fill.and(text);
        content.background = fill.map(Some);
        content.selected_background = fill.map(Some);
        content.text_style = text.map(fg);
        content.selected_text_style = on_fill.map(fg);
        content.border_style = paint::line(painted, ground).or(on_fill).map(fg);
        // The theme marks a selected node by its accent, which a fill may hide.
        content.selected_border_style = on_fill
            .filter(|_| !paint::shows(palette.accent, ground, paint::LINE_LEAST))
            .map(|c| fg(c).add_modifier(ratatui::style::Modifier::BOLD));
    }
    content.border_type = dashed(content.border_type, paint::is_dashed(painted));
}

/// A border with its lines dashed, or solid again.
///
/// No shape draws dashed, so a dashed border is always one of the two here
/// and goes back to the one it came from. Only the borders drawn in single
/// lines have a dashed form: a decision's doubled line and a terminal's
/// blocks stay as they are. The light one's corners come square and are
/// drawn round once the flow is (`render::draw`).
fn dashed(border: BorderType, is_dashed: bool) -> BorderType {
    match (border, is_dashed) {
        (BorderType::Rounded | BorderType::Plain, true) => BorderType::LightTripleDashed,
        (BorderType::Thick, true) => BorderType::HeavyTripleDashed,
        (BorderType::LightTripleDashed, false) => ORDINARY,
        (BorderType::HeavyTripleDashed, false) => BorderType::Thick,
        (other, _) => other,
    }
}

/// A title as a receipt names it: in backticks, so a reader can tell where one
/// ends — `renamed a fence? to a fence? it seems to work` has no seam — and cut
/// at a word, because the same title can appear twice in one line.
pub(crate) fn quoted(title: &str) -> String {
    let title = title.replace('\n', " ");
    match title.char_indices().nth(NAMED_TITLE) {
        Some((at, _)) => {
            // Back up to a word boundary, unless that throws away most of the
            // line — a title whose first word runs past the cap is better cut
            // mid-word than reduced to nothing.
            let head = &title[..at];
            let end = head
                .rfind(' ')
                .filter(|space| *space > NAMED_TITLE / 2)
                .unwrap_or(head.len());
            format!("`{}…`", head[..end].trim_end())
        }
        None => format!("`{title}`"),
    }
}

/// What [`Graph::changes_since`] says when none of what it compares differs.
///
/// Only when the two graphs have the same hash. Still not "nothing changed":
/// where the nodes sit is no part of a graph, and a drag the person made is a
/// change this cannot see.
pub const UNCHANGED: &str = "same nodes, names, states and links";

/// A change line held to `max` bytes: cut after the last whole clause or name
/// that fits, ending `and more`, so what is said is still said whole.
///
/// The cut falls only between the `; ` that joins clauses and the `, ` that
/// joins names, never inside a quoted title. A first name longer than `max`
/// is kept whole, since a line naming nothing tells a reader less than a long
/// one.
pub fn cut(line: &str, max: usize) -> String {
    const MORE: &str = " and more";
    if line.len() <= max {
        return line.to_string();
    }
    let mut quoted = false;
    let mut last = None;
    for (at, ch) in line.char_indices() {
        match ch {
            '`' => quoted = !quoted,
            ';' | ',' if !quoted && line[at + 1..].starts_with(' ') => {
                if last.is_some() && at + MORE.len() > max {
                    break;
                }
                last = Some(at);
            }
            _ => {}
        }
    }
    match last {
        Some(at) => format!("{}{MORE}", &line[..at]),
        None => line.to_string(),
    }
}

/// Applies everything that is presentation rather than graph data.
///
/// A snapshot carries nodes, edges and the viewport — deliberately, since style
/// is the app's and not the graph's. So none of this survives a round trip: a
/// flow rebuilt from a snapshot needs it again, or a handle swallows a click.
pub fn dress(mut flow: Flow) -> Flow {
    // A handle draws its own character over the node's border, so it has to be
    // the border's own line or it punches a hole in it. The border type is read
    // back off the node rather than taken from the shape: it survives a
    // snapshot, and it is what is actually on screen.
    let ids: Vec<String> = flow.nodes().map(|n| n.id.clone()).collect();
    for id in ids {
        let style = hidden_handle(&flow, &id);
        flow.set_handle_styles(&id, style);
    }
    // An edge end can only be picked up if the edge allows it, and the default
    // is off. A canvas whose edges cannot be rewired is a picture.
    flow.with_handle_hit_radius(HANDLE_HIT_RADIUS)
        .with_edges_reconnectable(true)
}

/// A handle drawn as the stretch of border it sits on: the border's own line,
/// thick or double as it is, in the border's own colour. In rataflow's colour
/// for a handle it is a brighter notch in every border, and a grey one in a
/// border the graph coloured.
pub(crate) fn hidden_handle(flow: &Flow, id: &str) -> Option<HandleStyle> {
    let content = &flow.node(id)?.content;
    let (top, right, bottom, left) = handle_chars(content.border_type);
    let colour = content
        .border_style
        .and_then(|style| style.fg)
        .unwrap_or(flow.theme.palette().muted);
    Some(
        HandleStyle::default()
            .with_directional_chars(top, right, bottom, left)
            .with_char_style(Style::default().fg(colour)),
    )
}

/// How many cells across `text` takes on one line: two for a character a
/// terminal draws wide, as most of Chinese, Japanese and Korean is and many
/// emoji are, none for one that joins the character before it.
///
/// Everything that makes room for text asks this, and nothing counts
/// characters: a box sized by the count draws its right border through a
/// wide label's second half.
pub(crate) fn columns(text: &str) -> usize {
    ratatui::text::Line::raw(text).width()
}

/// A label broken onto lines no wider than `max` cells, at spaces where it can be.
///
/// Greedy and word-aware, with one exception: a single word longer than `max`
/// is cut, because an unbroken identifier would otherwise widen the box as far
/// as it liked and defeat the point. It is cut at the last [`seam`] that fits
/// on the line when it has one: a rule's name, `EverySentLineApplied`, is one
/// word of several, and cut by count alone it reads `EverySentLineAppli`,
/// `ed`.
pub(crate) fn wrap(text: &str, max: usize) -> String {
    let max = max.max(1);
    let mut lines: Vec<String> = Vec::new();
    let mut line = String::new();

    for word in text.split_whitespace() {
        let mut word = word;
        // A word that cannot fit on any line is cut across lines.
        while columns(word) > max {
            if !line.is_empty() {
                lines.push(std::mem::take(&mut line));
            }
            // As many characters as fit, and one at least: a character
            // wider than a line still has to go somewhere.
            let mut across = 0;
            let mut cut = word.len();
            let mut last_seam = None;
            let mut before: Option<char> = None;
            for (at, c) in word.char_indices() {
                across += columns(c.encode_utf8(&mut [0; 4]));
                if across > max && at > 0 {
                    cut = at;
                    break;
                }
                if before.is_some_and(|b| seam(b, c)) {
                    last_seam = Some(at);
                }
                before = Some(c);
            }
            let cut = last_seam.unwrap_or(cut);
            lines.push(word[..cut].to_string());
            word = &word[cut..];
        }
        if word.is_empty() {
            continue;
        }
        let would_be = if line.is_empty() {
            columns(word)
        } else {
            columns(&line) + 1 + columns(word)
        };
        if would_be > max && !line.is_empty() {
            lines.push(std::mem::take(&mut line));
        }
        if !line.is_empty() {
            line.push(' ');
        }
        line.push_str(word);
    }
    if !line.is_empty() {
        lines.push(line);
    }
    if lines.is_empty() {
        return String::new();
    }
    lines.join("\n")
}

/// Whether a word reads as two between `before` and `after`: where a small
/// letter or a digit meets a capital, as in `camelCase`, and after a mark
/// that joins words, as in `snake_case`, `a-b`, `a.b` and `a/b`.
fn seam(before: char, after: char) -> bool {
    ((before.is_lowercase() || before.is_numeric()) && after.is_uppercase())
        || (matches!(before, '_' | '-' | '.' | '/' | ':') && after.is_alphanumeric())
}

/// An edge's label as it is drawn: broken onto lines no longer than `max`,
/// each break a space become a newline and nothing else changed, so
/// [`unfold`] gives back exactly what was said. A word longer than `max` is
/// a line of its own, whole: cut, it would come back as two words.
pub(crate) fn fold(label: &str, max: usize) -> String {
    let mut out: Vec<char> = Vec::with_capacity(label.len());
    // How many cells the line being filled takes, and the last space on it
    // that has a word before it, with the cells up to and past it.
    let mut across = 0;
    let mut start = 0;
    let mut space: Option<(usize, usize)> = None;
    for c in label.chars() {
        if c == ' ' && out.len() > start && out.last() != Some(&' ') {
            space = Some((out.len(), across + 1));
        }
        out.push(c);
        across += columns(c.encode_utf8(&mut [0; 4]));
        if c != ' '
            && across > max
            && let Some((at, before)) = space.take()
        {
            out[at] = '\n';
            start = at + 1;
            across -= before;
        }
    }
    out.into_iter().collect()
}

/// What a label drawn by [`fold`] says.
pub(crate) fn unfold(label: &str) -> String {
    label.replace('\n', " ")
}

impl Direction {
    pub(crate) fn mermaid(self) -> &'static str {
        match self {
            Self::TopToBottom => "TB",
            Self::BottomToTop => "BT",
            Self::LeftToRight => "LR",
            Self::RightToLeft => "RL",
        }
    }
}

impl Graph {
    /// One line describing this graph, for a list of them.
    ///
    /// Here and not in a host for the same reason [`hash_of`] is: counting the
    /// nodes of a mermaid source means knowing which delimiters declare one,
    /// and that is the parser.
    ///
    /// A character budget rather than a title count: four sentence-length
    /// labels make a line that wraps, and a wrapped line undoes the column a
    /// list lines up.
    ///
    /// [`hash_of`]: Graph::hash_of
    pub fn summary(&self) -> String {
        let titles: Vec<&str> = self
            .nodes
            .iter()
            .map(|n| n.title.trim())
            .filter(|t| !t.is_empty())
            .collect();
        if titles.is_empty() {
            return "(empty)".to_string();
        }
        let edges = self.edges().len();
        let size = format!(
            "{} node{}, {edges} edge{}",
            titles.len(),
            if titles.len() == 1 { "" } else { "s" },
            if edges == 1 { "" } else { "s" }
        );

        let mut shown = String::new();
        let mut dropped = titles.len();
        for title in &titles {
            let next = if shown.is_empty() {
                (*title).to_string()
            } else {
                format!("{shown}, {title}")
            };
            if next.chars().count() > TITLES_BUDGET {
                break;
            }
            shown = next;
            dropped -= 1;
        }
        if shown.is_empty() {
            let head: String = titles[0].chars().take(TITLES_BUDGET - 1).collect();
            shown = format!("{head}…");
        } else if dropped > 0 {
            shown = format!("{shown}, +{dropped}");
        }
        format!("{size} · {shown}")
    }

    /// This graph's hash, computed from its one spelling: what names it as a
    /// version.
    ///
    /// Here rather than in a host, because naming a graph by its content means
    /// first deciding which texts are the same graph, and that is [`to_mermaid`]
    /// — the parser's job. A host that hashed the text it was handed would name
    /// spellings instead, and a graph coming back from a canvas would be
    /// renamed although nobody had changed it.
    ///
    /// FNV-1a over the canonical text, twenty-four bits of it. Not a
    /// cryptographic hash and not trying to be: the question is whether two
    /// graphs in one conversation collide, and at sixteen million values a
    /// hundred graphs collide about three times in ten thousand conversations.
    ///
    /// [`to_mermaid`]: Graph::to_mermaid
    pub fn hash_of(&self) -> String {
        let mermaid = self.to_mermaid();
        let canonical = mermaid
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty())
            .collect::<Vec<_>>()
            .join("\n");
        let mut hash: u32 = 0x811c_9dc5;
        for ch in canonical.chars() {
            hash ^= ch as u32;
            hash = hash.wrapping_mul(0x0100_0193);
        }
        format!("g{:06x}", hash >> 8)
    }

    /// Writes the graph as mermaid, in the one spelling it has.
    ///
    /// Mermaid because it is one artifact both ends read: a model reads the
    /// topology off the text, and a person sees the same thing drawn. Every
    /// field survives [`mermaid::parse`](crate::mermaid::parse): a class as
    /// `:::name`, a shape as delimiters or `@{ }`, a detail in a `%% id:`
    /// comment, and any title holding syntax in quotes.
    ///
    /// Nodes, then edges, then details, each in the graph's own order — so two
    /// texts that mean the same graph come out identical, which [`hash_of`]
    /// depends on.
    ///
    /// [`hash_of`]: Graph::hash_of
    pub fn to_mermaid(&self) -> String {
        if let Some(state) = self.as_state() {
            return state;
        }
        // A state named `end`, in a graph a state diagram can no longer say:
        // a flowchart reads that word as the close of a subgraph, so the node
        // goes under the nearest id it can hold, with its name as written.
        if self.nodes.iter().any(|n| n.id == "end") {
            let mut id = String::from("end_");
            while self.nodes.iter().any(|n| n.id == id) {
                id.push('_');
            }
            let renamed = |name: &mut String| {
                if name == "end" {
                    name.clone_from(&id);
                }
            };
            let mut graph = self.clone();
            for node in &mut graph.nodes {
                renamed(&mut node.id);
                node.parent.iter_mut().for_each(&renamed);
                node.depends_on.iter_mut().for_each(&renamed);
            }
            for edge in &mut graph.edges {
                renamed(&mut edge.from);
                renamed(&mut edge.to);
            }
            return graph.to_mermaid();
        }
        let mut out = String::new();
        if let Some(title) = &self.title {
            out.push_str(&format!(
                "---\ntitle: {}\n---\n",
                crate::mermaid::write_title(title)
            ));
        }
        out.push_str(&format!("flowchart {}\n", self.direction.mermaid()));
        let edges = self.edges();

        // A node with no edge would vanish, so declare every one of them, each
        // inside its group. A group's class goes in a `class` statement, since
        // `subgraph` takes no `:::`.
        let nested = self.nesting();
        let mut open = 0;
        for &(node, depth) in &nested {
            for closing in (depth..open).rev() {
                out.push_str(&format!("{}end\n", "    ".repeat(closing + 1)));
            }
            open = depth;
            let pad = "    ".repeat(depth + 1);
            if self.is_group(&node.id) {
                let titled = crate::mermaid::write_node(
                    &Node {
                        shape: None,
                        ..node.clone()
                    },
                    "",
                );
                out.push_str(&format!("{pad}subgraph {titled}\n"));
                open = depth + 1;
                continue;
            }
            let class = node
                .class
                .as_deref()
                .map(|c| format!(":::{c}"))
                .unwrap_or_default();
            out.push_str(&format!(
                "{pad}{}\n",
                crate::mermaid::write_node(node, &class)
            ));
        }
        for closing in (0..open).rev() {
            out.push_str(&format!("{}end\n", "    ".repeat(closing + 1)));
        }
        // Classes, styles and details draw the same wherever they sit, so they
        // follow the declarations rather than the order the graph holds nodes
        // in: two graphs that draw alike read alike, and hash alike.
        for (node, _) in nested.iter().filter(|(n, _)| self.is_group(&n.id)) {
            if let Some(class) = &node.class {
                out.push_str(&format!("    class {} {class}\n", node.id));
            }
        }
        for edge in &edges {
            let label = edge
                .label
                .as_deref()
                .map(|l| format!("|{}|", crate::mermaid::write_label(l)))
                .unwrap_or_default();
            let link =
                crate::mermaid::write_link(edge.directed, edge.two_way, edge.stroke.as_deref());
            out.push_str(&format!("    {} {link}{label} {}\n", edge.from, edge.to));
        }
        for (name, declared) in self.classes.iter().filter(|(_, p)| !p.is_empty()) {
            out.push_str(&format!("    classDef {name} {}\n", paint::write(declared)));
        }
        for (node, _) in nested.iter().filter(|(n, _)| !n.paint.is_empty()) {
            out.push_str(&format!(
                "    style {} {}\n",
                node.id,
                paint::write(&node.paint)
            ));
        }
        // By place among the links written above, which is how mermaid counts.
        for (i, edge) in edges
            .iter()
            .enumerate()
            .filter(|(_, e)| !e.paint.is_empty())
        {
            out.push_str(&format!(
                "    linkStyle {i} {}\n",
                paint::write(&edge.paint)
            ));
        }
        for (node, _) in &nested {
            if let Some(detail) = node.detail.as_deref().filter(|d| !d.trim().is_empty()) {
                out.push_str(&format!(
                    "    %% {}: {}\n",
                    node.id,
                    detail.replace('\n', " ")
                ));
            }
        }
        out
    }

    /// The graph as a state diagram, when it asks to be one and can be.
    fn as_state(&self) -> Option<String> {
        (self.diagram == Diagram::State)
            .then(|| crate::mermaid::write_state(self))
            .flatten()
    }

    /// What changed between this graph and `then`, in one line.
    ///
    /// The state says what the graph is; this says what someone did to it, and
    /// that is the part a final snapshot cannot hold. Reconstructing intent by
    /// comparing against what was proposed is possible and worse.
    ///
    /// One grammar for every line ligament writes about a change, the canvas's
    /// and a carried history row's alike, because a history row outlives the
    /// versions it compares and is read back: clauses joined by `; `, always in
    /// this order, each a verb and what it names, names joined by `, `.
    ///
    /// Nodes are added, removed, renamed X to Y, marked X done (or X
    /// unmarked), reshaped, regrouped, and have their detail edited. Links
    /// are connected, disconnected, reversed (named by the ends they had),
    /// relabelled and restyled A to B, named up
    /// to three and counted past that (`4 new edges`, `2 edges gone`, `5 edges
    /// relabelled`). Colours are recoloured: nodes, `class x`, links. Then
    /// `turned left to right`, `redrawn as a state diagram` (or `as a
    /// flowchart`), and `reordered` when only the order differs.
    /// A title is quoted in backticks and cut past 24 characters.
    ///
    /// It says something whenever the two hashes differ, and [`UNCHANGED`] only
    /// when they are the same, which a property test holds it to.
    pub fn changes_since(&self, then: &Graph) -> String {
        let before: HashMap<&str, &Node> = then.nodes.iter().map(|n| (n.id.as_str(), n)).collect();
        let after: HashMap<&str, &Node> = self.nodes.iter().map(|n| (n.id.as_str(), n)).collect();
        let added: Vec<&str> = self
            .nodes
            .iter()
            .map(|n| n.id.as_str())
            .filter(|id| !before.contains_key(id))
            .collect();
        let removed: Vec<&str> = then
            .nodes
            .iter()
            .map(|n| n.id.as_str())
            .filter(|id| !after.contains_key(id))
            .collect();

        let renamed: Vec<String> = self
            .nodes
            .iter()
            .filter_map(|now| {
                let was = before.get(now.id.as_str())?;
                (was.title != now.title).then(|| {
                    let (from, to) = (quoted(&was.title), quoted(&now.title));
                    // Cut alike, the two would read as a rename to itself; the
                    // new title is the one the reader must use, so it goes whole.
                    let to = if to == from {
                        format!("`{}`", now.title.replace('\n', " "))
                    } else {
                        to
                    };
                    format!("{from} to {to}")
                })
            })
            .collect();

        // A state is what a class means to whoever wrote it, so the line
        // names the class rather than a glyph.
        let marked: Vec<String> = self
            .nodes
            .iter()
            .filter_map(|now| {
                let was = before.get(now.id.as_str())?;
                (was.class != now.class).then(|| match &now.class {
                    Some(class) => format!("{} {class}", quoted(&now.title)),
                    None => format!("{} unmarked", quoted(&now.title)),
                })
            })
            .collect();

        // Edges are matched by their ends. Two nodes can be joined more than
        // once, so each pair holds a list, and a list growing or shrinking is
        // a link made or taken away.
        let (edges_then, edges_now) = (then.edges(), self.edges());
        let (ends_then, held_then) = by_ends(&edges_then);
        let (ends_now, held_now) = by_ends(&edges_now);
        let linked = more(&ends_now, &held_now, &held_then);
        // An edge that went with its node is said by the node's removal. One
        // to an added node stays: it says where the node was put.
        let mut unlinked: Vec<Ends> = more(&ends_then, &held_then, &held_now)
            .into_iter()
            .filter(|(from, to)| after.contains_key(from) && after.contains_key(to))
            .collect();
        // A link gone one way and new the other is one act, a reversal, and
        // is said as one, by the ends it had.
        let mut linked = linked;
        let mut reversed: Vec<Ends> = Vec::new();
        unlinked.retain(|&(from, to)| {
            let Some(back) = linked.iter().position(|&(f, t)| f == to && t == from) else {
                return true;
            };
            linked.remove(back);
            reversed.push((from, to));
            false
        });
        // The links between the same two nodes as before, changed in what
        // they say, how they are drawn or what colour: each looked at on its
        // own, so a link relabelled and recoloured says both.
        let kept: Vec<(Ends, &Vec<&Edge>, &Vec<&Edge>)> = ends_now
            .iter()
            .filter_map(|ends| {
                let (was, now) = (held_then.get(ends)?, &held_now[ends]);
                (was.len() == now.len()).then_some((*ends, was, now))
            })
            .collect();
        let differ = |key: &dyn Fn(&Edge) -> String| -> Vec<Ends> {
            kept.iter()
                .filter(|(_, was, now)| {
                    let sorted = |edges: &Vec<&Edge>| {
                        let mut keys: Vec<String> = edges.iter().map(|e| key(e)).collect();
                        keys.sort();
                        keys
                    };
                    sorted(was) != sorted(now)
                })
                .map(|(ends, _, _)| *ends)
                .collect()
        };
        let relabelled = differ(&|e| format!("{:?}", e.label));
        let restyled = differ(&|e| format!("{} {} {:?}", e.directed, e.two_way, e.stroke));
        let repainted = differ(&|e| paint::write(&e.paint));

        let title_of = |nodes: &HashMap<&str, &Node>, id: &str| {
            nodes
                .get(id)
                .map(|n| n.title.clone())
                .unwrap_or_else(|| id.to_string())
        };
        let titles = |ids: &[&str], nodes: &HashMap<&str, &Node>| -> String {
            ids.iter()
                .map(|id| quoted(&title_of(nodes, id)))
                .collect::<Vec<_>>()
                .join(", ")
        };
        // The nodes in both graphs that differ by `differs`, by title.
        let common = |differs: &dyn Fn(&Node, &Node) -> bool| -> Vec<&str> {
            self.nodes
                .iter()
                .filter(|now| {
                    before
                        .get(now.id.as_str())
                        .is_some_and(|was| differs(was, now))
                })
                .map(|now| now.id.as_str())
                .collect()
        };
        // What a node is written as: a group's box has no shape, an
        // ordinary node's is `rect`, and a detail is one line, its end
        // trimmed, or nothing when there is nothing in it.
        let shape = |graph: &Graph, node: &Node| {
            (!graph.is_group(&node.id))
                .then(|| node.shape.clone().unwrap_or_else(|| "rect".to_string()))
        };
        let detail = |node: &Node| {
            node.detail
                .as_deref()
                .filter(|d| !d.trim().is_empty())
                .map(|d| d.replace('\n', " ").trim_end().to_string())
        };
        let reshaped = common(&|was, now| shape(then, was) != shape(self, now));
        // A node let out of a group that was removed, into the group that
        // held that one, is said by the removal, as its edges are.
        let let_out = |was: &Node, now: &Node| {
            was.parent.as_deref().is_some_and(|group| {
                !after.contains_key(group)
                    && before.get(group).map(|g| &g.parent) == Some(&now.parent)
            })
        };
        let regrouped = common(&|was, now| was.parent != now.parent && !let_out(was, now));
        let redetailed = common(&|was, now| detail(was) != detail(now));
        let recoloured = common(&|was, now| was.paint != now.paint);
        let declared =
            |graph: &Graph, name: &str| graph.classes.get(name).filter(|p| !p.is_empty()).cloned();
        let mut classes: Vec<&str> = then
            .classes
            .keys()
            .chain(self.classes.keys())
            .map(String::as_str)
            .filter(|name| declared(then, name) != declared(self, name))
            .collect();
        classes.sort();
        classes.dedup();

        let mut parts = Vec::new();
        match (&then.title, &self.title) {
            (None, Some(now)) => parts.push(format!("titled {}", quoted(now))),
            (Some(was), None) => parts.push(format!("untitled {}", quoted(was))),
            (Some(was), Some(now)) if was != now => {
                parts.push(format!("retitled {} to {}", quoted(was), quoted(now)))
            }
            _ => {}
        }
        if !added.is_empty() {
            parts.push(format!("added {}", titles(&added, &after)));
        }
        if !removed.is_empty() {
            parts.push(format!("removed {}", titles(&removed, &before)));
        }
        if !renamed.is_empty() {
            parts.push(format!("renamed {}", renamed.join(", ")));
        }
        if !marked.is_empty() {
            parts.push(format!("marked {}", marked.join(", ")));
        }
        // Named rather than counted, up to a point. `1 new edge` tells a reader
        // nothing they can act on and makes the model fetch the graph to find
        // out which; `connected parse to cache` is the whole change. Past a few
        // the names stop fitting on a line, and fetching is the better answer
        // anyway.
        // Two edges between the same ends are said once with a count, since
        // the same pair named twice reads as a mistake.
        let named = |pairs: &[Ends], nodes: &HashMap<&str, &Node>| -> Option<String> {
            (pairs.len() <= NAMED_EDGES).then(|| {
                let mut counted: Vec<(&Ends, usize)> = Vec::new();
                for pair in pairs {
                    match counted.iter_mut().find(|(seen, _)| *seen == pair) {
                        Some((_, n)) => *n += 1,
                        None => counted.push((pair, 1)),
                    }
                }
                counted
                    .iter()
                    .map(|((from, to), n)| {
                        let times = match n {
                            1 => String::new(),
                            2 => " twice".to_string(),
                            n => format!(" {n} times"),
                        };
                        format!(
                            "{} to {}{times}",
                            quoted(&title_of(nodes, from)),
                            quoted(&title_of(nodes, to))
                        )
                    })
                    .collect::<Vec<_>>()
                    .join(", ")
            })
        };
        let edges =
            |verb: &str, pairs: &[Ends], nodes: &HashMap<&str, &Node>, counted: &str| match named(
                pairs, nodes,
            ) {
                Some(names) => format!("{verb} {names}"),
                None => format!("{} {counted}", pairs.len()),
            };
        if !linked.is_empty() {
            parts.push(edges("connected", &linked, &after, "new edges"));
        }
        if !unlinked.is_empty() {
            parts.push(edges("disconnected", &unlinked, &before, "edges gone"));
        }
        if !reversed.is_empty() {
            parts.push(edges("reversed", &reversed, &after, "edges reversed"));
        }
        if !relabelled.is_empty() {
            parts.push(edges("relabelled", &relabelled, &after, "edges relabelled"));
        }
        if !restyled.is_empty() {
            parts.push(edges("restyled", &restyled, &after, "edges restyled"));
        }
        if !reshaped.is_empty() {
            parts.push(format!("reshaped {}", titles(&reshaped, &after)));
        }
        if !regrouped.is_empty() {
            // Where each went, the nodes that went to one place said
            // together: the line is read before the graph, and without the
            // group it names a move and not where to.
            // Into a group, or out of the one it was in to stand in none.
            let place = |id: &str| -> Place {
                match after.get(id).and_then(|n| n.parent.as_deref()) {
                    Some(group) => (true, Some(group)),
                    None => (false, before.get(id).and_then(|n| n.parent.as_deref())),
                }
            };
            type Place<'a> = (bool, Option<&'a str>);
            let mut places: Vec<(Place, Vec<&str>)> = Vec::new();
            for id in &regrouped {
                match places.iter_mut().find(|(at, _)| *at == place(id)) {
                    Some((_, ids)) => ids.push(id),
                    None => places.push((place(id), vec![id])),
                }
            }
            let moves: Vec<String> = places
                .iter()
                .map(|((is_into, group), ids)| {
                    let (word, nodes) = if *is_into {
                        ("into", &after)
                    } else {
                        ("out of", &before)
                    };
                    let group = group
                        .map(|g| quoted(&title_of(nodes, g)))
                        .unwrap_or_default();
                    format!("{} {word} {group}", titles(ids, &after))
                })
                .collect();
            parts.push(format!("regrouped {}", moves.join(", ")));
        }
        if !redetailed.is_empty() {
            parts.push(format!(
                "edited the detail of {}",
                titles(&redetailed, &after)
            ));
        }
        let mut colours: Vec<String> = Vec::new();
        if !recoloured.is_empty() {
            colours.push(titles(&recoloured, &after));
        }
        colours.extend(classes.iter().map(|name| format!("class `{name}`")));
        if !repainted.is_empty() {
            colours.push(
                named(&repainted, &after).unwrap_or_else(|| format!("{} edges", repainted.len())),
            );
        }
        if !colours.is_empty() {
            parts.push(format!("recoloured {}", colours.join(", ")));
        }
        if then.direction != self.direction {
            parts.push(format!("turned {}", self.direction.words()));
        }
        match (then.as_state().is_some(), self.as_state().is_some()) {
            (false, true) => parts.push("redrawn as a state diagram".to_string()),
            (true, false) => parts.push("redrawn as a flowchart".to_string()),
            _ => {}
        }
        // Everything above the same, the text can still differ by the order
        // it lists nodes and edges in, which its hash is computed from; saying
        // so keeps a line from calling two hashes the same graph.
        if parts.is_empty() && then.to_mermaid() != self.to_mermaid() {
            parts.push("reordered".to_string());
        }
        if parts.is_empty() {
            UNCHANGED.to_string()
        } else {
            parts.join("; ")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every cell of a drawing that is not text: its colour, by its symbol.
    fn lines_of(source: &str) -> Vec<(String, ratatui::style::Color)> {
        let graph = crate::read(source).unwrap().graph;
        let mut flow = graph.to_flow(&Look::default()).unwrap();
        let drawing = crate::render::in_area(&mut flow, 60, 14);
        let text = flow.theme.palette().text;
        drawing
            .buffer
            .content()
            .iter()
            .filter(|cell| cell.symbol().trim() != "" && cell.fg != text)
            .map(|cell| (cell.symbol().to_string(), cell.fg))
            .collect()
    }

    /// A graph that asks for no colour is drawn in the palette's one grey for
    /// lines, handles included: none shows as a brighter notch in its border.
    /// Room is made in cells, and a character can take two of them.
    #[test]
    fn text_is_measured_in_cells_wherever_room_is_made_for_it() {
        assert_eq!(columns("login"), 5);
        assert_eq!(columns("café"), 4);
        assert_eq!(columns("登录"), 4);
        assert_eq!(columns("ok ✅"), 5);

        // Eighteen cells a line, which is nine wide characters and not eighteen.
        let wrapped = wrap("認証グループを確認するステップです", 18);
        assert!(wrapped.lines().count() > 1, "{wrapped}");
        assert!(wrapped.lines().all(|l| columns(l) <= 18), "{wrapped}");
        assert_eq!(
            wrapped.replace('\n', ""),
            "認証グループを確認するステップです"
        );
        assert_eq!(
            wrap("登录 用户 验证 完成 发送", 9),
            "登录 用户\n验证 完成\n发送"
        );
        assert_eq!(
            wrap("a wider than the line 录", 1).lines().last(),
            Some("录")
        );

        let folded = fold("検証する 送信する 完了する", 18);
        assert_eq!(folded, "検証する 送信する\n完了する");
        assert_eq!(unfold(&folded), "検証する 送信する 完了する");

        let source = "flowchart TB\n subgraph 認証グループ\n  a\n end";
        let graph = crate::read(source).unwrap().graph;
        let flow = graph.to_flow(&Look::default()).unwrap();
        let group = flow.node_bounds("認証グループ").unwrap();
        assert!(
            group.width() >= 16.0,
            "a name of twelve cells and two either side"
        );
    }

    #[test]
    fn a_plain_graph_is_drawn_in_the_line_grey_and_nothing_else() {
        let cells = lines_of("flowchart LR\n a[parse] --> b{valid?}\n b --> c[(store)]\n");
        assert!(cells.len() > 20, "{cells:?}");
        let line = Look::default().theme.palette().muted;
        let other: Vec<_> = cells.iter().filter(|(_, fg)| *fg != line).collect();
        assert!(other.is_empty(), "{other:?}");
    }

    /// A node the graph coloured has its whole border in that colour, the
    /// stretches its handles sit on too.
    #[test]
    fn a_coloured_node_has_no_grey_in_its_border() {
        let source = "flowchart LR\n a[parse]:::ours\n classDef ours stroke:#58a6ff\n";
        let cells = lines_of(source);
        let blue = ratatui::style::Color::Rgb(0x58, 0xa6, 0xff);
        assert!(cells.len() >= 14, "{cells:?}");
        let other: Vec<_> = cells.iter().filter(|(_, fg)| *fg != blue).collect();
        assert!(other.is_empty(), "{other:?}");
    }

    #[test]
    fn a_label_wraps_at_spaces() {
        assert_eq!(wrap("read the source files", 10), "read the\nsource\nfiles");
    }

    #[test]
    fn a_label_that_fits_is_left_alone() {
        assert_eq!(wrap("layout", 18), "layout");
    }

    /// An edge's label is read back off the drawing, so what wrapping does
    /// to it has to come undone exactly: a space is the only thing changed.
    #[test]
    fn an_edges_label_wraps_and_still_says_the_same() {
        assert_eq!(
            fold("the host sends lines or a write lands", 18),
            "the host sends\nlines or a write\nlands"
        );
        for said in [
            "skip",
            "two  spaces and a trailing one ",
            "RMRcvAbortMsgWhenManagerIsDone and then on",
            " led by a space, and long enough to wrap",
        ] {
            let drawn = fold(said, 18);
            assert_eq!(unfold(&drawn), said);
            let whole_words = said.split(' ').all(|w| drawn.contains(w));
            assert!(whole_words, "no word is cut: {drawn:?}");
        }
    }

    #[test]
    fn a_word_longer_than_the_line_is_cut_rather_than_widening_the_box() {
        assert_eq!(wrap("supercalifragilistic", 8), "supercal\nifragili\nstic");
    }

    /// A `/statechart` legend names its rules, and a rule's name is one word.
    #[test]
    fn a_word_longer_than_the_line_is_cut_where_it_reads_as_two() {
        assert_eq!(
            wrap("Path to the EverySentLineApplied bug", 18),
            "Path to the\nEverySentLine\nApplied bug"
        );
        assert_eq!(
            wrap("every_sent_line_applied", 18),
            "every_sent_line_\napplied"
        );
        assert_eq!(wrap("src/render/cells.rs", 12), "src/render/\ncells.rs");
        // No seam on the line: as many characters as fit, as before.
        assert_eq!(wrap("Supercalifragilistic", 8), "Supercal\nifragili\nstic");
    }

    /// A summary counts what the parser sees, not what a regex over `[...]`
    /// happens to catch — every shape is a node and `---` is an edge.
    #[test]
    fn a_summary_counts_every_shape_and_every_link() {
        let graph = crate::read(
            "flowchart TB\n  a[rect] --> b(round)\n  b --> c{diam}\n  c --- d[(cyl)]\n  d --> e((circ))",
        )
        .unwrap().graph;
        let summary = graph.summary();
        assert!(summary.starts_with("5 nodes, 4 edges"), "{summary}");
        assert!(summary.contains("rect, round, diam"), "{summary}");

        let empty = crate::read("flowchart TB\n  a[ ]").unwrap().graph;
        assert_eq!(empty.summary(), "(empty)");
    }

    /// A hash names the graph, not the text it arrived as. The value is pinned
    /// because changing it renames every graph in every transcript.
    #[test]
    fn a_hash_names_the_graph_whatever_spelling_it_arrived_in() {
        let interleaved = crate::read("flowchart TB\n  a((start)) --> b[step]\n  b --> c[(store)]")
            .unwrap()
            .graph;
        let separated = crate::read(
            "flowchart TB\n  a((start))\n  b[step]\n  c[(store)]\n  a --> b\n  b --> c",
        )
        .unwrap()
        .graph;
        assert_eq!(interleaved.hash_of(), separated.hash_of());
        assert_eq!(
            interleaved.hash_of(),
            "gb282d1",
            "pinned: a hash is forever"
        );

        let changed = crate::read("flowchart TB\n  a((start)) --> b[other]")
            .unwrap()
            .graph;
        assert_ne!(interleaved.hash_of(), changed.hash_of());
    }

    /// A graph has one spelling, which is what lets a host name it by content.
    /// Two texts that mean the same graph must come out identical.
    #[test]
    fn one_graph_has_one_spelling() {
        let interleaved = crate::read(
            "flowchart TB\n  a((start)) --> b[step]\n  b --> c[(store)]\n  %% b: the middle",
        )
        .unwrap()
        .graph;
        let separated = crate::read(
            "flowchart TB\n  a((start))\n  b[step]\n  c[(store)]\n  a --> b\n  b --> c\n  %% b: the middle",
        )
        .unwrap().graph;
        assert_eq!(
            interleaved.to_mermaid(),
            separated.to_mermaid(),
            "the spelling is the graph's, not the author's"
        );

        // And it is a fixed point: normalising twice changes nothing, or a host
        // that hashes the output would get a new name on every round trip.
        let once = interleaved.to_mermaid();
        let twice = crate::read(&once).unwrap().graph.to_mermaid();
        assert_eq!(once, twice, "normalising is idempotent");
    }

    /// The diff line is what a prompt carries instead of the graph, so a small
    /// change has to be legible without fetching it.
    #[test]
    fn a_changed_edge_is_named_while_a_pile_of_them_is_counted() {
        let before = crate::read("flowchart LR\n  a[parse] --> b[layout]\n  b --> c[cache]")
            .unwrap()
            .graph;

        let mut one = before.clone();
        one.edges.push(Edge {
            from: "a".into(),
            to: "c".into(),
            label: None,
            directed: true,
            two_way: false,
            stroke: None,
            paint: Paint::new(),
        });
        assert_eq!(one.changes_since(&before), "connected `parse` to `cache`");
        let mut two = one.clone();
        two.edges.push(Edge {
            label: Some("again".into()),
            ..one.edges.last().unwrap().clone()
        });
        assert_eq!(
            two.changes_since(&before),
            "connected `parse` to `cache` twice"
        );

        let gone = Graph {
            direction: before.direction,
            nodes: before.nodes.clone(),
            edges: vec![before.edges[1].clone()],
            classes: BTreeMap::new(),
            title: None,
            diagram: Diagram::Flowchart,
        };
        assert_eq!(
            gone.changes_since(&before),
            "disconnected `parse` to `layout`"
        );

        let removed = crate::read("flowchart LR\n  a[parse]\n  c[cache]")
            .unwrap()
            .graph;
        assert_eq!(
            removed.changes_since(&before),
            "removed `layout`",
            "the edges that went with a node are said by its removal"
        );

        assert_eq!(
            before.changes_since(&before),
            UNCHANGED,
            "a claim about what was compared, not about everything"
        );

        let mut long = before.clone();
        long.nodes[1].title = "layout, which is the slow part and also the interesting one".into();
        assert_eq!(
            long.changes_since(&before),
            "renamed `layout` to `layout, which is the…`",
            "a sentence in a node does not take the whole line"
        );

        let mut unbroken = before.clone();
        unbroken.nodes[1].title = "supercalifragilisticexpialidocious".into();
        assert_eq!(
            unbroken.changes_since(&before),
            "renamed `layout` to `supercalifragilisticexpi…`",
            "one long word is cut mid-word rather than reduced to nothing"
        );

        let mut was = before.clone();
        was.nodes[1].title = "Prod smoke check, rollback on failure".into();
        let mut now = was.clone();
        now.nodes[1].title = "Prod smoke check, rollback on failure, finishing now".into();
        assert_eq!(
            now.changes_since(&was),
            "renamed `Prod smoke check,…` to `Prod smoke check, rollback on failure, finishing now`",
            "two titles cut alike would read as a rename to itself"
        );

        let mut many = before.clone();
        for (to, directed) in [("a", true), ("b", true), ("c", true), ("a", false)] {
            many.edges.push(Edge {
                from: "c".into(),
                to: to.into(),
                label: None,
                directed,
                two_way: false,
                stroke: None,
                paint: Paint::new(),
            });
        }
        assert_eq!(
            many.changes_since(&before),
            "4 new edges",
            "past the cap it counts, because the names stop fitting"
        );
    }

    /// What a model changes when it redraws a graph, beyond what the canvas
    /// edits: in the revisions measured (TODO, Carrying graphs), a quarter
    /// changed only details or colours and read as unchanged.
    #[test]
    fn a_title_reads_from_frontmatter_and_writes_back() {
        for title in ["Login flow", "auth: v2 # draft", "it's \"quoted\""] {
            let mut graph = crate::mermaid::parse("flowchart LR\n  a --> b\n")
                .unwrap()
                .graph;
            graph.title = Some(title.to_string());
            let text = graph.to_mermaid();
            assert!(text.starts_with("---\ntitle: "), "{text}");
            let back = crate::mermaid::parse(&text).unwrap().graph;
            assert_eq!(back.title.as_deref(), Some(title), "{text}");
        }
        let bare = crate::mermaid::parse(
            "---\ntitle: Login flow\nconfig: x\n---\nflowchart LR\n  a --> b\n",
        )
        .unwrap()
        .graph;
        assert_eq!(bare.title.as_deref(), Some("Login flow"));
        let mut renamed = bare.clone();
        renamed.title = Some("Login, with MFA".into());
        assert_eq!(
            renamed.changes_since(&bare),
            "retitled `Login flow` to `Login, with MFA`"
        );
        assert_ne!(
            renamed.hash_of(),
            bare.hash_of(),
            "a title is part of the version"
        );
    }

    #[test]
    fn every_kind_of_change_is_named() {
        let read = |text: &str| crate::read(text).unwrap().graph;
        let was = read(
            "flowchart TB\n  subgraph g [svc]\n    a[api]\n  end\n  b[db]\n  a -->|reads| b\n  %% a: serves",
        );
        let changed = |text: &str| read(text).changes_since(&was);
        let base = "  subgraph g [svc]\n    a[api]\n  end\n  b[db]\n";
        assert_eq!(
            changed(&format!(
                "flowchart TB\n{base}  a -->|reads| b\n  %% a: serves requests"
            )),
            "edited the detail of `api`"
        );
        assert_eq!(
            changed(&format!(
                "flowchart TB\n{base}  a -->|writes| b\n  %% a: serves"
            )),
            "relabelled `api` to `db`"
        );
        assert_eq!(
            changed(&format!(
                "flowchart TB\n{base}  a -.->|reads| b\n  %% a: serves"
            )),
            "restyled `api` to `db`"
        );
        assert_eq!(
            changed(
                "flowchart TB\n  subgraph g [svc]\n    a[api]\n  end\n  b[(db)]\n  a -->|reads| b\n  %% a: serves"
            ),
            "reshaped `db`"
        );
        assert_eq!(
            changed(
                "flowchart TB\n  subgraph g [svc]\n    a[api]\n    b[db]\n  end\n  a -->|reads| b\n  %% a: serves"
            ),
            "regrouped `db` into `svc`"
        );
        assert_eq!(
            changed(&format!(
                "flowchart TB\n{base}  a -->|reads| b\n  classDef x stroke:#f00\n  style b stroke:#0f0\n  linkStyle 0 stroke:#00f\n  %% a: serves"
            )),
            "recoloured `db`, class `x`, `api` to `db`"
        );
        assert_eq!(
            changed(&format!(
                "flowchart LR\n{base}  a -->|reads| b\n  %% a: serves"
            )),
            "turned left to right"
        );
        assert_eq!(
            changed(
                "flowchart TB\n  b[db]\n  subgraph g [svc]\n    a[api]\n  end\n  a -->|reads| b\n  %% a: serves"
            ),
            "reordered"
        );
    }

    #[test]
    fn lines_whose_order_draws_nothing_follow_the_nodes() {
        // One node inside the next, so the declarations read the same in either
        // stored order. Groups' classes, styles and details could still move,
        // and where they sit in the text changes no drawing.
        let read = |text: &str| crate::read(text).unwrap().graph;
        let was = read(
            "flowchart LR\n  subgraph o [outer]\n    subgraph i [inner]\n      x\n    end\n  end\n  class o done\n  class i doing\n  style o stroke:#f00\n  style x stroke:#0f0\n  %% o: holds\n  %% x: inside",
        );
        let mut now = was.clone();
        now.nodes.reverse();
        assert_eq!(now.to_mermaid(), was.to_mermaid());
        assert_eq!(now.changes_since(&was), crate::graph::UNCHANGED);
    }

    #[test]
    fn a_long_change_line_is_cut_between_whole_names() {
        let line = "added `a`, `b, c`, `d`; connected `a` to `b`";
        assert_eq!(cut(line, 100), line, "a line that fits is left alone");
        assert_eq!(cut(line, 30), "added `a`, `b, c` and more");
        assert_eq!(
            cut(line, 20),
            "added `a` and more",
            "never inside a quoted name"
        );
        assert_eq!(
            cut(line, 3),
            "added `a` and more",
            "the first name is kept whole"
        );
        assert_eq!(cut("renamed `a` to `b`", 3), "renamed `a` to `b`");
    }

    /// Convention 3, for the edge list as well as `depends_on`.
    #[test]
    fn an_edge_naming_no_node_costs_only_itself() {
        let graph = crate::read(
            r#"{"nodes":[{"id":"a","title":"A"},{"id":"b","title":"B"}],
                "edges":[{"from":"a","to":"b"},{"from":"a","to":"nope"}]}"#,
        )
        .unwrap()
        .graph;
        assert_eq!(graph.edges().len(), 1);
        assert!(graph.to_flow(&Look::default()).is_ok());
        assert!(!graph.to_mermaid().contains("nope"));
    }

    #[test]
    fn an_edge_said_twice_is_one_edge() {
        let graph: Graph = serde_json::from_str(
            r#"{"nodes":[{"id":"a","title":"a"},{"id":"b","title":"b","depends_on":["a"]}],
                "edges":[{"from":"a","to":"b","label":"feeds"},{"from":"a","to":"b","label":"feeds"},
                         {"from":"a","to":"b","label":"other"}]}"#,
        )
        .unwrap();
        let labels: Vec<_> = graph.edges().into_iter().map(|e| e.label).collect();
        assert_eq!(
            labels,
            [Some("feeds".into()), Some("other".into())],
            "a repeat and the prerequisite go; a different label is a different edge"
        );
    }

    /// `idle --> idle` is half of what a state machine says, so it is an edge
    /// like any other, and its node is wide enough for both its ends.
    #[test]
    fn a_self_loop_is_drawn() {
        let graph = crate::read("flowchart TB\n a --> a\n a --> b")
            .unwrap()
            .graph;
        let flow = graph.to_flow(&Look::default()).expect("draws");
        assert_eq!(flow.edges().len(), 2);
        assert_eq!(flow.node("a").unwrap().width, LOOP_WIDTH);
        assert!(flow.node("b").unwrap().width < LOOP_WIDTH);
        assert!(graph.to_mermaid().contains("a --> a"));
    }

    /// A group the graph links takes connections like any node; one whose
    /// edges all go inside is a frame, with none showing. Either way its name
    /// is drawn whole, however much wider it is than what the group holds.
    #[test]
    fn a_group_has_handles_when_an_edge_names_it() {
        let graph = crate::read(
            "flowchart TB\n start --> pipeline\n subgraph pipeline [the whole release pipeline]\n a --> b\n end\n subgraph quiet [quiet]\n c\n end\n b --> c",
        )
        .unwrap().graph;
        let flow = graph.to_flow(&Look::default()).unwrap();
        let handles = |id: &str| flow.nodes().find(|n| n.id == id).unwrap().handles.clone();
        assert!(handles("pipeline").iter().all(|h| !h.hidden));
        assert!(handles("quiet").iter().all(|h| h.hidden));

        let mut flow = flow;
        let drawn = crate::render::text::emit(
            &crate::render::natural(&mut flow, &Look::default()).unwrap(),
        );
        assert!(
            drawn.contains("│ the whole release pipeline"),
            "a name wider than what the group holds is drawn whole\n{drawn}"
        );
    }

    /// However deep and whichever way the flow runs, a group keeps a cell
    /// clear of everything it holds and overlaps nothing it does not.
    #[test]
    fn groups_keep_clear_of_what_they_hold_and_of_everything_else() {
        let graphs = [
            "flowchart TB\n subgraph a [A]\n subgraph b [B]\n subgraph c [C]\n x --> y\n end\n z\n end\n w --> x\n end\n y --> out",
            "flowchart LR\n subgraph a [Outer]\n subgraph b [Inner]\n p --> q\n end\n r --> p\n q --> t\n end\n in --> r\n t --> out",
            "flowchart TB\n subgraph c [Client]\n web\n mobile\n end\n subgraph s [Services]\n api --> orders\n api --> users\n end\n web --> api\n mobile --> api\n orders --> db\n users --> db",
        ];
        for source in graphs {
            let graph = crate::read(source).unwrap().graph;
            let flow = graph.to_flow(&Look::default()).unwrap();
            let bounds = |id: &str| flow.node_bounds(id).unwrap();
            let within = |id: &str, of: &str| {
                let mut at = graph
                    .nodes
                    .iter()
                    .find(|n| n.id == id)
                    .and_then(|n| n.parent.clone());
                while let Some(p) = at {
                    if p == of {
                        return true;
                    }
                    at = graph
                        .nodes
                        .iter()
                        .find(|n| n.id == p)
                        .and_then(|n| n.parent.clone());
                }
                false
            };
            for a in &graph.nodes {
                for b in &graph.nodes {
                    let (x, y) = (bounds(&a.id), bounds(&b.id));
                    if within(&a.id, &b.id) {
                        assert!(
                            x.x() > y.x() + 1.0
                                && x.y() > y.y() + 1.0
                                && x.x() + x.width() < y.x() + y.width() - 1.0
                                && x.y() + x.height() < y.y() + y.height() - 1.0,
                            "{} not a cell clear inside {} in\n{source}",
                            a.id,
                            b.id
                        );
                    } else if a.id < b.id && !within(&b.id, &a.id) {
                        let apart = x.x() + x.width() <= y.x()
                            || y.x() + y.width() <= x.x()
                            || x.y() + x.height() <= y.y()
                            || y.y() + y.height() <= x.y();
                        assert!(apart, "{} overlaps {} in\n{source}", a.id, b.id);
                    }
                }
            }
        }
    }

    /// A group is a frame: its children inside it with a cell to spare, its
    /// title on the first row inside, and an edge into it ranked like any other.
    #[test]
    fn a_group_is_drawn_as_a_frame_around_what_it_holds() {
        let graph = crate::read(
            "flowchart TB
  start --> lint
  subgraph ci [CI]
    subgraph inner [checks]
      lint --> test
    end
    build
  end
  ci --> ship",
        )
        .unwrap()
        .graph;
        let flow = graph.to_flow(&Look::default()).unwrap();
        let bounds = |id: &str| flow.node_bounds(id).unwrap();
        let holds = |group: &str, child: &str| {
            let (g, c) = (bounds(group), bounds(child));
            c.x() > g.x()
                && c.y() > g.y()
                && c.x() + c.width() < g.x() + g.width()
                && c.y() + c.height() < g.y() + g.height()
        };
        for (group, child) in [
            ("ci", "inner"),
            ("inner", "lint"),
            ("inner", "test"),
            ("ci", "build"),
        ] {
            assert!(holds(group, child), "{child} is not clear inside {group}");
        }
        let (ci, ship) = (bounds("ci"), bounds("ship"));
        assert!(
            ship.y() >= ci.y() + ci.height(),
            "an edge from a group ranks what it points at"
        );

        let mut flow = flow;
        let drawn = crate::render::text::emit(
            &crate::render::natural(&mut flow, &Look::default()).unwrap(),
        );
        assert!(
            drawn.contains("│ CI "),
            "the name is inside, top-left\n{drawn}"
        );
        assert!(drawn.contains("│ checks"), "{drawn}");
    }

    #[test]
    fn a_class_glyph_counts_toward_the_first_line() {
        let node = Node {
            id: "a".into(),
            title: "read the source files".into(),
            detail: None,
            class: Some("done".into()),
            depends_on: Vec::new(),
            shape: None,
            paint: Paint::new(),
            parent: None,
        };
        let look = Look::default();
        let label = Graph::label(&node, &look);
        assert!(label.starts_with("✓ read"), "{label}");
        assert!(
            label.lines().all(|l| l.chars().count() <= look.max_label),
            "every line within the cap: {label:?}"
        );
    }
}

/// What can go wrong turning source into a drawing.
#[derive(Debug)]
pub enum Error {
    /// The graph is not one rataflow accepts, such as two nodes sharing an id.
    Flow(rataflow::Error),
    /// The source could not be read as this format.
    Parse(String),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Flow(e) => write!(f, "{e}"),
            Self::Parse(m) => write!(f, "{m}"),
        }
    }
}

impl std::error::Error for Error {}
