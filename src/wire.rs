//! The stateless protocol: a snapshot and a gesture in, a snapshot and a
//! drawing back.
//!
//! For a host that cannot hold a process. `open` and `apply` are pure
//! functions, affordable per gesture because the whole round trip — spawn,
//! parse, lay out, render, encode — is about 3ms in release. The Claude Code
//! mod does not use them: it runs [`canvas`](crate::canvas), which keeps
//! what a snapshot cannot. The [`Event`] type and [`settle`] are shared by
//! both.
//!
//! # Why a sequence of events rather than one
//!
//! A snapshot carries nodes, edges, the viewport and per-node selection, but
//! not rataflow's interaction state — the drag in flight, the half-drawn
//! connection — so a `down` in one process is forgotten by the next. The
//! client therefore sends the gesture, not the moment: the `down` that began
//! it and the position now, replayed so rataflow's own state machine stays the
//! only thing deciding what a drag means. What no gesture can carry — an edge
//! preview, a box selection, undo — needs the canvas.

use rataflow::{
    EventResponse, FlowEvent, KeyCode, KeyEvent, Modifiers, MouseButton, MouseEvent, MouseEventKind,
};

use crate::graph::{Flow, FlowSnapshot};
use serde::{Deserialize, Serialize};

use crate::graph::Error;
use crate::render;

/// Which button an event carries.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Button {
    #[default]
    Left,
    Right,
    Middle,
}

impl From<Button> for MouseButton {
    fn from(b: Button) -> Self {
        match b {
            Button::Left => Self::Left,
            Button::Right => Self::Right,
            Button::Middle => Self::Middle,
        }
    }
}

/// What the pointer did, in the host's words.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PointerAction {
    Down,
    Drag,
    Up,
    Moved,
    ScrollUp,
    ScrollDown,
}

/// Modifier keys held, each absent unless true.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Mods {
    #[serde(default)]
    pub ctrl: bool,
    #[serde(default)]
    pub shift: bool,
    #[serde(default)]
    pub alt: bool,
}

impl From<Mods> for Modifiers {
    fn from(m: Mods) -> Self {
        Self {
            ctrl: m.ctrl,
            shift: m.shift,
            alt: m.alt,
        }
    }
}

/// One thing the person did.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Event {
    Pointer {
        action: PointerAction,
        #[serde(default)]
        button: Button,
        /// Cells from the region's top left; the host clamps its own edges.
        x: u16,
        y: u16,
        #[serde(default, flatten)]
        mods: Mods,
    },
    Key {
        /// A named key (`up`, `enter`, `esc`, `tab`, …) or the character typed.
        key: String,
        #[serde(default, flatten)]
        mods: Mods,
    },
}

impl Event {
    /// Hands the event to the flow, which decides what it means, and returns
    /// what it said about it.
    ///
    /// The response matters: rataflow never mutates the graph behind the app's
    /// back, so a completed connection or reconnection arrives as a *report* and
    /// goes nowhere unless someone acts on it. Dropping this is how a canvas
    /// ends up letting you drag an edge and keeping none of them.
    pub(crate) fn apply_to(&self, flow: &mut Flow) -> EventResponse {
        match self {
            Self::Pointer {
                action,
                button,
                x,
                y,
                mods,
            } => {
                let button = MouseButton::from(*button);
                let kind = match action {
                    PointerAction::Down => MouseEventKind::Down(button),
                    PointerAction::Drag => MouseEventKind::Drag(button),
                    PointerAction::Up => MouseEventKind::Up(button),
                    PointerAction::Moved => MouseEventKind::Moved,
                    PointerAction::ScrollUp => MouseEventKind::ScrollUp,
                    PointerAction::ScrollDown => MouseEventKind::ScrollDown,
                };
                flow.handle_mouse_event(MouseEvent::with_modifiers(
                    kind,
                    *x,
                    *y,
                    Modifiers::from(*mods),
                ))
            }
            // The viewport's keys first — `+` `-` zoom, `0` resets, `f` fits —
            // then the graph's, the order rataflow documents for the two tables.
            Self::Key { key, mods } => {
                let event = KeyEvent::with_modifiers(key_code(key), Modifiers::from(*mods));
                match flow.handle_controls_key_event(event) {
                    EventResponse::NotHandled => flow.handle_key_event(event),
                    handled => handled,
                }
            }
        }
    }
}

/// Acts on what the flow reported, for the events it leaves to the app.
///
/// rataflow draws a connection as you pull it and then tells you where it
/// landed; the edge exists only if someone adds it. Same for a reconnection:
/// the report carries the new ends and nothing has moved yet.
pub(crate) fn settle(flow: &mut Flow, response: &EventResponse) {
    for event in response.events() {
        match event {
            FlowEvent::ConnectionCompleted(connection) => {
                flow.add_edge_from_connection(connection.clone(), crate::route::Line::default());
            }
            FlowEvent::ReconnectionCompleted {
                edge_id,
                new_connection,
                ..
            } => {
                flow.reconnect_edge(edge_id, new_connection.clone());
            }
            _ => {}
        }
    }
}

/// A key by the name the host gives it, or the character itself.
fn key_code(key: &str) -> KeyCode {
    match key {
        "up" => KeyCode::Up,
        "down" => KeyCode::Down,
        "left" => KeyCode::Left,
        "right" => KeyCode::Right,
        "enter" | "return" => KeyCode::Enter,
        "tab" => KeyCode::Tab,
        "backtab" => KeyCode::Tab,
        "backspace" => KeyCode::Backspace,
        "delete" => KeyCode::Delete,
        "esc" | "escape" => KeyCode::Esc,
        "home" => KeyCode::Home,
        "end" => KeyCode::End,
        "pageup" => KeyCode::PageUp,
        "pagedown" => KeyCode::PageDown,
        "space" => KeyCode::Char(' '),
        other => {
            let mut chars = other.chars();
            match (chars.next(), chars.next()) {
                (Some(c), None) => KeyCode::Char(c),
                _ => KeyCode::Other,
            }
        }
    }
}

/// What the host sends: where the graph stands, how much room there is, and the
/// gesture to replay into it.
#[derive(Debug, Deserialize)]
pub struct Request {
    pub snapshot: FlowSnapshot,
    pub columns: u16,
    pub rows: u16,
    /// The gesture, oldest first. A click is one event; a drag step is the
    /// `down` that began it and the position now.
    #[serde(default)]
    pub events: Vec<Event>,
}

/// What the host gets back: the graph as it now stands, and its picture.
#[derive(Debug, Serialize)]
pub struct Response {
    pub snapshot: FlowSnapshot,
    pub columns: u16,
    pub rows: u16,
    pub cells: String,
}

/// A canvas's first frame: a graph laid out, centred, and drawn.
///
/// The response is `apply`'s, so a host handles one shape for the whole
/// lifetime of a pane: `open` once, `apply` per gesture.
pub fn open(
    graph: &crate::Graph,
    columns: u16,
    rows: u16,
    look: &crate::graph::Look,
) -> Result<Response, Error> {
    let mut flow = graph.to_flow(look)?;
    render::center(&mut flow);
    Ok(draw(&mut flow, columns, rows))
}

/// Replays the gesture and redraws.
pub fn apply(request: Request) -> Result<Response, Error> {
    let mut flow = crate::graph::dress(Flow::from_snapshot(request.snapshot).map_err(Error::Flow)?);
    // The region has to be known before the first event: hit testing turns
    // cells into world positions, and that transform needs the canvas area.
    let _ = render::in_area(&mut flow, request.columns, request.rows);
    for event in &request.events {
        let response = event.apply_to(&mut flow);
        settle(&mut flow, &response);
    }
    Ok(draw(&mut flow, request.columns, request.rows))
}

/// The graph as it now stands, and its picture.
fn draw(flow: &mut Flow, columns: u16, rows: u16) -> Response {
    let drawing = render::in_area(flow, columns, rows);
    let cells = render::cells::emit(&drawing);
    Response {
        snapshot: flow.to_snapshot(),
        columns: cells.columns,
        rows: cells.rows,
        cells: cells.base64,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::read;

    fn graph() -> crate::Graph {
        read("flowchart TB\n a[parse] --> b[layout]\n a --> c[import]\n")
            .unwrap()
            .graph
    }

    /// `+` and `-` are the viewport's, and reached it only through the
    /// controls table: the graph's own has nothing for them.
    #[test]
    fn plus_and_minus_zoom() {
        let mut flow = graph().to_flow(&crate::graph::Look::default()).unwrap();
        let at = flow.viewport.zoom;
        let key = |k: &str| Event::Key {
            key: k.into(),
            mods: Mods::default(),
        };
        key("+").apply_to(&mut flow);
        assert!(
            flow.viewport.zoom > at,
            "{} after + from {at}",
            flow.viewport.zoom
        );
        key("-").apply_to(&mut flow);
        key("-").apply_to(&mut flow);
        assert!(flow.viewport.zoom < at);
    }

    /// Pulling from one node's handle to another's adds the edge.
    ///
    /// rataflow reports the completed connection and adds nothing itself, so
    /// this is really a test that [`settle`] is being called — without it the
    /// canvas draws the pull and keeps none of it.
    #[test]
    fn a_pull_between_handles_becomes_an_edge() {
        use rataflow::{MouseButton as B, MouseEvent as M, MouseEventKind as K};
        let graph = read("flowchart TB\n a[parse] --> b[layout]\n a --> c[import]\n")
            .unwrap()
            .graph;
        let mut flow = graph.to_flow(&crate::graph::Look::default()).unwrap();
        crate::render::center(&mut flow);
        let _ = crate::render::in_area(&mut flow, 44, 20);
        let before = flow.edges().len();

        // A source handle sits on the bottom border, a target handle on the top.
        let at = |id: &str, bottom: bool| {
            let n = flow.node(id).unwrap();
            let vp = flow.viewport;
            let x = (n.position.x * vp.zoom + vp.x + n.width / 2.0).floor() as u16;
            // The centre of the border row, which is the cell a person presses.
            let edge = if bottom { n.height - 0.5 } else { 0.5 };
            let y = (n.position.y * vp.zoom + vp.y + edge).floor() as u16;
            (x, y)
        };
        let (from_x, from_y) = at("b", true);
        let (to_x, to_y) = at("c", false);

        for (kind, x, y) in [
            (K::Down(B::Left), from_x, from_y),
            (K::Drag(B::Left), to_x, to_y),
            (K::Up(B::Left), to_x, to_y),
        ] {
            let response = flow.handle_mouse_event(M::new(kind, x, y));
            settle(&mut flow, &response);
        }

        assert_eq!(
            flow.edges().len(),
            before + 1,
            "pulling b -> c should have added an edge; edges: {:?}",
            flow.edges()
                .iter()
                .map(|e| format!("{}->{}", e.source, e.target))
                .collect::<Vec<_>>()
        );
    }

    /// The centre of a node is the body, not a handle.
    ///
    /// It is only true because [`HANDLE_HIT_RADIUS`](crate::graph) is tightened:
    /// at rataflow's default a three-row node has no graspable middle, and this
    /// test is what notices if that tightening is ever undone.
    #[test]
    fn a_drag_moves_the_node_it_began_on() {
        let opened = open(&graph(), 44, 16, &crate::graph::Look::default()).unwrap();
        let b = opened
            .snapshot
            .nodes
            .iter()
            .find(|n| n.id == "b")
            .unwrap()
            .clone();
        let vp = opened.snapshot.viewport;
        let cx = (b.position.x * vp.zoom + vp.x + b.width / 2.0).round() as u16;
        let cy = (b.position.y * vp.zoom + vp.y + b.height / 2.0).round() as u16;
        let request = Request {
            snapshot: opened.snapshot.clone(),
            columns: 44,
            rows: 16,
            events: vec![
                Event::Pointer {
                    action: PointerAction::Down,
                    button: Button::Left,
                    x: cx,
                    y: cy,
                    mods: Mods::default(),
                },
                Event::Pointer {
                    action: PointerAction::Drag,
                    button: Button::Left,
                    x: cx + 6,
                    y: cy,
                    mods: Mods::default(),
                },
            ],
        };
        let after = apply(request).unwrap();
        let moved = after.snapshot.nodes.iter().find(|n| n.id == "b").unwrap();
        assert!(
            moved.position.x > b.position.x,
            "drag should move the node right: {:?} -> {:?}",
            b.position,
            moved.position
        );
    }
}
