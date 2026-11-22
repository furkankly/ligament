//! A graph as a list, for the room no drawing of it fits.
//!
//! A drawing has a least width, and turned the other way it has another; a
//! graph too wide for the room both ways was shown as its source. A list has
//! no least width: every node on a line of its own, in its group, and under
//! it each link that leaves it, by the names a drawing would show. It says
//! what the drawing would, nodes and what links to what, and nothing of where.

use crate::graph::{Edge, Graph, columns, prefix_of, wrap};

/// The fewest columns a list is laid out in, whatever the room.
const LEAST: usize = 24;

/// The graph as rows no wider than `room`, and the widest of them.
///
/// `drawn` is how wide the narrower drawing came out, which the first row
/// says, with what to do about it: a host asks again when its room changes,
/// so a window made that wide shows the drawing in the list's place.
pub fn emit(graph: &Graph, drawn: u16, room: u16) -> (String, u16) {
    let room = usize::from(room).max(LEAST);
    let edges = graph.edges();
    let name = |id: &str| -> String {
        graph
            .nodes
            .iter()
            .find(|n| n.id == id)
            .map_or_else(
                || id.to_string(),
                |n| format!("{}{}", prefix_of(n.class.as_deref()), n.title),
            )
            .replace('\n', " ")
    };
    let mut rows: Vec<String> = Vec::new();
    // A row wrapped to the room, its later lines set in under its first.
    let mut say = |indent: usize, lead: &str, text: &str| {
        let hang = indent + columns(lead);
        let wrapped = wrap(text, room.saturating_sub(hang).max(1));
        for (i, line) in wrapped.lines().enumerate() {
            let lead = if i == 0 { lead } else { "" };
            let pad = hang - columns(lead);
            rows.push(format!("{:pad$}{lead}{line}", ""));
        }
    };
    say(
        0,
        "",
        &format!(
            "needs {drawn} columns to draw and has {room}: widen the window and it is drawn. Listed until then."
        ),
    );
    for (node, depth) in graph.nesting() {
        let indent = depth * 2;
        let title = name(&node.id);
        if graph.is_group(&node.id) {
            say(indent, "▾ ", &title);
        } else {
            say(indent, "", &title);
        }
        for edge in edges.iter().filter(|e| e.from == node.id) {
            let to = if edge.to == edge.from {
                "itself".to_string()
            } else {
                name(&edge.to)
            };
            let said = match edge.label.as_deref().map(|l| l.replace('\n', " ")) {
                Some(label) if !label.trim().is_empty() => format!("{to}: {label}"),
                _ => to,
            };
            say(indent + 2, arrow(edge), &said);
        }
    }
    let widest = rows.iter().map(|r| columns(r)).max().unwrap_or(0);
    (rows.join("\n"), widest as u16)
}

/// How a link is drawn in a list: the way it points, and its stroke.
fn arrow(edge: &Edge) -> &'static str {
    match (edge.two_way, edge.directed, edge.stroke.as_deref()) {
        (true, _, _) => "↔ ",
        (_, false, _) => "─ ",
        (_, _, Some("dotted")) => "⇢ ",
        (_, _, Some("thick")) => "⇒ ",
        _ => "→ ",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn listed(source: &str, room: u16) -> String {
        emit(&crate::read(source).unwrap().graph, 200, room).0
    }

    #[test]
    fn every_node_is_a_row_with_its_links_under_it() {
        let source = "flowchart LR\n  a[Sign in] -->|ok| b[Issue token]\n  a -.-> c[Ask again]\n  c --> c\n  b <--> d[(Store)]\n  b --- e[Log]\n  b ==> e\n  subgraph Session\n    b\n    d\n  end";
        let rows = listed(source, 100);
        let expected = "\
needs 200 columns to draw and has 100: widen the window and it is drawn. Listed until then.
Sign in
  → Issue token: ok
  ⇢ Ask again
Ask again
  → itself
Log
▾ Session
  Issue token
    ↔ Store
    ─ Log
    ⇒ Log
  Store";
        assert_eq!(rows, expected);
    }

    /// The point of a list is that it fits: no row passes the room, a long
    /// name or label going on under where it began.
    #[test]
    fn a_row_too_long_for_the_room_goes_on_beneath_itself() {
        let source = "flowchart LR\n  a[The first of the two steps] -->|when the write lands and nothing older does| b[登录して検証するステップ]";
        let (rows, widest) = emit(&crate::read(source).unwrap().graph, 200, 30);
        assert!(rows.lines().all(|r| columns(r) <= 30), "{rows}");
        assert_eq!(
            usize::from(widest),
            rows.lines().map(columns).max().unwrap()
        );
        assert!(
            rows.contains("\n  → 登录して検証するステップ:\n    when the write lands and\n"),
            "{rows}"
        );
    }

    #[test]
    fn a_state_keeps_the_glyph_its_drawing_has() {
        let rows = listed("stateDiagram-v2\n  [*] --> idle\n  idle --> [*]", 40);
        assert!(rows.contains("●\n  → idle\nidle\n  → ◉\n◉"), "{rows}");
    }
}
