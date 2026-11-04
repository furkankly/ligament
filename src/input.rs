//! The person's pointer and keys, in the words the control file gives them,
//! handed to the [`canvas`](crate::canvas)'s flow.

use rataflow::{
    EventResponse, FlowEvent, KeyCode, KeyEvent, Modifiers, MouseButton, MouseEvent, MouseEventKind,
};

use crate::graph::Flow;

/// Which button an event carries.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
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
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PointerAction {
    Down,
    Drag,
    Up,
    Moved,
    ScrollUp,
    ScrollDown,
}

/// Modifier keys held, each absent unless true.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Mods {
    pub ctrl: bool,
    pub shift: bool,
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
#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    Pointer {
        action: PointerAction,
        button: Button,
        /// Cells from the region's top left; the host clamps its own edges.
        x: u16,
        y: u16,
        mods: Mods,
    },
    Key {
        /// A named key (`up`, `enter`, `esc`, `tab`, …) or the character typed.
        key: String,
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
        let mut flow = graph().to_flow(&crate::graph::Look::default()).unwrap();
        crate::render::center(&mut flow);
        // Hit testing turns cells into world positions, which needs the area.
        let _ = crate::render::in_area(&mut flow, 44, 16);
        let b = flow.node("b").unwrap();
        let was = b.position;
        let vp = flow.viewport;
        let cx = (b.position.x * vp.zoom + vp.x + b.width / 2.0).round() as u16;
        let cy = (b.position.y * vp.zoom + vp.y + b.height / 2.0).round() as u16;
        for (action, x) in [(PointerAction::Down, cx), (PointerAction::Drag, cx + 6)] {
            let event = Event::Pointer {
                action,
                button: Button::Left,
                x,
                y: cy,
                mods: Mods::default(),
            };
            let response = event.apply_to(&mut flow);
            settle(&mut flow, &response);
        }
        let now = flow.node("b").unwrap().position;
        assert!(
            now.x > was.x,
            "drag should move the node right: {was:?} -> {now:?}"
        );
    }
}
