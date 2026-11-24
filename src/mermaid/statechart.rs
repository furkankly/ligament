//! One tool's convention, and nothing mermaid says: the colours of a chart
//! written by `/statechart`.
//!
//! `/statechart` (pstack) checks a TLA+ model and writes its states as a
//! `stateDiagram-v2`. It says what a state is with classes: the group it is
//! in (`teal`, `yellow`, `pink`…), whether it breaks a rule (`breaks`,
//! `mayBreak`), whether it is on the shortest path to a bug (`bugPath`) and
//! whether a counterexample repeats it forever (`repeats`). Only `breaks`
//! and `mayBreak` get a `classDef` in the file. The rest are coloured by a
//! stylesheet its own renderer's SVG is given, so to any other reader of the
//! file they are names with no colour, and the path to the bug, which is what
//! the chart is for, is not marked. Its `Legend`, a composite state holding
//! one state per class in use, is then a box of plain boxes.
//!
//! So for a chart with that legend, and only for one, the classes it uses
//! and does not define are given the definitions here, as if the file had
//! carried them. Everything after that is the reader's ordinary work: the
//! colours fold into each state, draw, and are written back as `classDef`
//! lines. Nothing else in this crate knows `/statechart` exists, and deleting
//! this file and its one call in `state::parse` takes all of it away.
//!
//! The colours are not the stylesheet's own. It fills a state with its
//! group's colour and draws a mark as its border, and a terminal has no fill
//! behind text worth the name (`crate::paint`): a node has a border and its
//! text. So a mark keeps the border, in the stylesheet's colour, and a group
//! takes the text, in its hue at a tone that reads as letters on a dark
//! ground and a light one, where the stylesheet's fills are a pastel for one
//! and near black for the other. `color` alone, never with `fill`: written
//! back and drawn by mermaid, text over a fill of its own colour is gone.

use crate::graph::Graph;
use crate::paint;

/// What each class `/statechart` leaves to its stylesheet is drawn with.
///
/// The groups are the seven its `colors` may name. `bugPath` and `repeats`
/// are the stylesheet's light-theme strokes, which read on both grounds, and
/// `repeats` its dashes.
const CLASSES: [(&str, &str); 9] = [
    ("blue", "color:#268bd2"),
    ("orange", "color:#cb4b16"),
    ("purple", "color:#6c71c4"),
    ("yellow", "color:#b58900"),
    ("teal", "color:#2aa198"),
    ("tan", "color:#a08060"),
    ("pink", "color:#d33682"),
    ("bugPath", "stroke:#1680f3"),
    ("repeats", "stroke:#9b35d6,stroke-dasharray:5 5"),
];

/// The id and the title `/statechart` gives its legend, and what each state
/// in it is called: `lg0`, `lg1`…
const LEGEND: (&str, &str) = ("legend", "Legend");

/// Whether `/statechart` wrote this: it has the legend, holding states named
/// as the legend's are and nothing else. The legend is written exactly when
/// a class is in use, so a chart without one has nothing to colour.
fn is_one(graph: &Graph) -> bool {
    let is_entry = |id: &str| {
        id.strip_prefix("lg")
            .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
    };
    let is_legend = graph
        .nodes
        .iter()
        .any(|n| n.id == LEGEND.0 && n.title == LEGEND.1 && n.parent.is_none());
    let mut held = graph
        .nodes
        .iter()
        .filter(|n| n.parent.as_deref() == Some(LEGEND.0))
        .peekable();
    is_legend && held.peek().is_some() && held.all(|n| is_entry(&n.id))
}

/// Defines the classes of [`CLASSES`] that `used` names and the chart does
/// not define, when `/statechart` wrote it.
pub(super) fn supply(graph: &mut Graph, used: &[(String, String)]) {
    if !is_one(graph) {
        return;
    }
    for (name, declared) in CLASSES {
        let is_used = used.iter().any(|(_, class)| class == name);
        if is_used && !graph.classes.contains_key(name) {
            graph
                .classes
                .insert(name.to_string(), paint::read(declared));
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::paint;

    const CHART: &str = "stateDiagram-v2
  state \"Legend\" as legend {
    lg0: settled
    lg1: Path to the bug
  }
  class lg0 teal
  class lg1 bugPath
  s0: nothing sent
  s1: writes landing
  s2: a line was skipped
  [*] --> s0
  s0 --> s1: the host sends
  s1 --> s2: the child reads
  classDef breaks fill:#ffecee,stroke:#e72e3b,color:#cd2834
  class s0 teal
  class s0 bugPath
  class s1 teal
  class s2 breaks
  class s2 bugPath
";

    /// The path to the bug is what the chart is for, and it was not marked:
    /// a state on it has the mark's border, and keeps its group's text.
    #[test]
    fn a_statechart_draws_its_groups_and_its_bug_path() {
        let graph = crate::read(CHART).unwrap().graph;
        let of = |id: &str| {
            let node = graph.nodes.iter().find(|n| n.id == id).unwrap();
            let paint = graph.paint_of(node);
            // On a ground that hides nothing: what is asked for, not what shows.
            let ground = ratatui::style::Color::Reset;
            (paint::border(&paint, ground), paint::text(&paint, ground))
        };
        let (blue, teal) = (paint::colour("#1680f3"), paint::colour("#2aa198"));
        assert_eq!(of("s0"), (blue, teal), "on the path, and settled");
        assert_eq!(of("s1"), (None, teal), "settled, and not on the path");
        assert_eq!(of("lg0"), (None, teal), "the legend is a key again");
        assert_eq!(of("lg1"), (blue, None));
        // What the file defines is the file's: the mark's border over it, as
        // the stylesheet has it, and its own text.
        assert_eq!(of("s2"), (blue, paint::colour("#cd2834")));
    }

    /// The stylesheet's colours are for both themes: none is one the theme's
    /// own would be drawn in place of.
    #[test]
    fn the_stylesheets_colours_show_on_both_themes() {
        let graph = crate::read(CHART).unwrap().graph;
        for theme in ["dark", "light"] {
            let ground = crate::graph::Look::default()
                .with_theme_named(theme)
                .theme
                .palette()
                .surface;
            for node in &graph.nodes {
                let paint = graph.paint_of(node);
                let free = ratatui::style::Color::Reset;
                assert_eq!(
                    paint::text(&paint, ground),
                    paint::text(&paint, free),
                    "{theme} {}",
                    node.id
                );
                assert_eq!(
                    paint::border(&paint, ground),
                    paint::border(&paint, free),
                    "{theme} {}",
                    node.id
                );
            }
        }
    }

    /// The names are ordinary words, and someone else's `class a teal` with
    /// no `classDef` is theirs to leave uncoloured.
    #[test]
    fn a_chart_without_the_legend_is_left_as_written() {
        for source in [
            "stateDiagram-v2\n  a --> b\n  class a teal\n  class b bugPath\n",
            // A legend of their own, which holds what a legend of
            // `/statechart`'s never does.
            "stateDiagram-v2\n  state \"Legend\" as legend {\n    key: a key\n  }\n  a --> b\n  class a teal\n",
        ] {
            let graph = crate::read(source).unwrap().graph;
            assert!(graph.classes.is_empty(), "{:?}", graph.classes);
        }
    }

    /// What is supplied is in the graph, so it is in what the model reads
    /// back, and reading that gives the same graph.
    #[test]
    fn what_is_supplied_is_written_back_and_read_the_same() {
        let graph = crate::read(CHART).unwrap().graph;
        let text = graph.to_mermaid();
        assert!(text.starts_with("stateDiagram-v2"), "{text}");
        assert!(text.contains("classDef teal color:#2aa198"), "{text}");
        assert!(text.contains("classDef bugPath stroke:#1680f3"), "{text}");
        assert_eq!(crate::read(&text).unwrap().graph.hash_of(), graph.hash_of());
    }
}
