//! Graphs as an interaction surface between humans and coding agents.
//!
//! A coding agent decides, unprompted, when a diagram carries something prose
//! would flatten — it does so today with nothing in its instructions asking it
//! to. What it cannot do is lay one out: positions, routing, junctions and
//! crossing minimisation are a search problem, and a model types them by hand.
//!
//! So the work is split at that line. The model decides *when* and says *what*;
//! this engine decides where every box and line goes, and hands back both a
//! picture and the graph that produced it. The picture is for people. The graph
//! is the thing that crosses back.
//!
//! # Shape
//!
//! Two ways to run:
//!
//! - **One-shot filters.** [`render`] takes source and draws it, which is what
//!   a transcript shows. Each is a process per call, affordable because the
//!   round trip is about 3ms in release.
//! - **A canvas that stays alive.** [`canvas::run`] keeps a `Flow` for as long
//!   as a pane is open, input posted to a socket and frames out on stdout,
//!   because a drag in flight and an edge preview live in rataflow and do not
//!   survive a snapshot. This is what the Claude Code mod runs.
//!
//! Nothing here opens a terminal or needs a backend.
//!
//! # Layers
//!
//! [`graph`] is the format, [`mermaid`] an importer in front of it, [`render`]
//! the projections, and [`canvas`] a live flow, with [`input`] what reaches it.
//! Everything a host could plausibly do in its own language
//! belongs here instead: a host is transport and presentation, and logic that
//! drifts into it stops being testable.

pub mod canvas;
pub mod fence;
pub mod graph;
pub mod input;
pub mod keys;
pub mod lineage;
pub mod mermaid;
pub mod paint;
pub mod render;
pub mod route;

pub use graph::{Direction, Edge, Error, Graph, Node};
pub use mermaid::Parsed;

/// This engine's version. The mod has the same one when the two are the
/// pair that shipped together, which is the only pair that is tried.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// What to tell a person whose mod is version `theirs`, or nothing when it is
/// this engine's: which of the two is behind, and how it is brought up.
///
/// The engine words it since the engine is what knows both: a mod is told
/// its own version and passes it on, and an engine too old to be asked says
/// so by not knowing the question.
pub fn out_of_step(theirs: &str) -> Option<String> {
    if theirs == VERSION {
        return None;
    }
    let parts = |version: &str| -> Option<Vec<u64>> {
        version.split('.').map(|part| part.parse().ok()).collect()
    };
    let said = format!("the engine is {VERSION} and the mod {theirs}, and they ship together");
    let engine = "update the engine with `cargo install ligament` or `brew upgrade ligament`";
    let the_mod = "update the mod with `claude plugin update ligament`";
    Some(match (parts(VERSION), parts(theirs)) {
        (Some(ours), Some(theirs)) if ours < theirs => format!("{said}: {engine}"),
        (Some(ours), Some(theirs)) if ours > theirs => format!("{said}: {the_mod}"),
        // One does not read as numbers, so which is behind is not known.
        _ => format!("{said}: {engine}, or {the_mod}"),
    })
}

/// Reads a graph from either format, telling them apart by what it finds.
///
/// JSON first, since that is the canonical one; mermaid when the source is not
/// JSON at all. A malformed graph in either format reports that format's own
/// error rather than the other's. Mermaid leaves out what it cannot read and
/// says so in [`Parsed::left`]; JSON is written by a tool that is told its
/// error, so it leaves nothing out.
pub fn read(source: &str) -> Result<Parsed, Error> {
    let trimmed = source.trim_start();
    if !trimmed.starts_with('{') {
        return mermaid::parse(source);
    }
    let graph: Graph = serde_json::from_str(source).map_err(|e| Error::Parse(e.to_string()))?;
    graph.check()?;
    Ok(Parsed {
        graph,
        left: Vec::new(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_mod_of_another_version_is_told_which_of_the_two_to_update() {
        assert_eq!(out_of_step(VERSION), None);
        let newer = out_of_step("999.0.0").unwrap();
        assert!(newer.contains("update the engine"), "{newer}");
        assert!(!newer.contains("update the mod"), "{newer}");
        let older = out_of_step("0.0.0").unwrap();
        assert!(older.contains("update the mod"), "{older}");
        assert!(!older.contains("update the engine"), "{older}");
        let unread = out_of_step("next").unwrap();
        assert!(unread.contains("update the engine") && unread.contains("update the mod"));
    }

    /// The mod passes its version on and the engine compares it with its own,
    /// so the three places a version is written have to say the same.
    #[test]
    fn the_mod_is_the_version_the_engine_is() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let manifest =
            std::fs::read_to_string(root.join("mod/.claude-plugin/plugin.json")).unwrap();
        let manifest: serde_json::Value = serde_json::from_str(&manifest).unwrap();
        assert_eq!(
            manifest["version"], VERSION,
            "mod/.claude-plugin/plugin.json"
        );
        let hooks = std::fs::read_to_string(root.join("mod/hooks/register.tsx")).unwrap();
        assert!(
            hooks.contains(&format!("const VERSION = '{VERSION}'")),
            "mod/hooks/register.tsx passes the engine another version than {VERSION}"
        );
    }

    #[test]
    fn json_and_mermaid_are_told_apart_by_their_source() {
        let json = r#"{"nodes":[{"id":"a","title":"A"}]}"#;
        assert_eq!(read(json).unwrap().graph.nodes[0].title, "A");

        let mmd = "flowchart TB\na[A] --> b[B]";
        assert_eq!(read(mmd).unwrap().graph.nodes.len(), 2);
    }

    #[test]
    fn prerequisites_become_edges_and_a_typo_costs_only_its_edge() {
        let json = r#"{"nodes":[
            {"id":"a","title":"A"},
            {"id":"b","title":"B","depends_on":["a"]},
            {"id":"c","title":"C","depends_on":["nope"]}
        ]}"#;
        let graph = read(json).unwrap().graph;
        let edges = graph.edges();
        assert_eq!(edges.len(), 1);
        assert_eq!((edges[0].from.as_str(), edges[0].to.as_str()), ("a", "b"));
    }

    #[test]
    fn a_graph_renders_at_its_natural_size() {
        let graph = read("flowchart TB\na[parse] --> b[layout]").unwrap().graph;
        let mut flow = graph.to_flow(&graph::Look::default()).unwrap();
        let drawing =
            render::natural(&mut flow, &graph::Look::default()).expect("something should draw");
        let text = render::text::emit(&drawing);
        assert!(text.contains("parse"), "{text}");
        assert!(text.contains("layout"), "{text}");
        assert!(text.contains('▼'), "an arrow should point down:\n{text}");
    }

    #[test]
    fn a_known_class_shows_as_a_glyph_before_the_title() {
        let json = r#"{"nodes":[{"id":"a","title":"ship","class":"done"}]}"#;
        let graph = read(json).unwrap().graph;
        let mut flow = graph.to_flow(&graph::Look::default()).unwrap();
        let drawing = render::natural(&mut flow, &graph::Look::default()).unwrap();
        assert!(render::text::emit(&drawing).contains("✓ ship"));
    }
}
