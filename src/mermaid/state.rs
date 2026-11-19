//! Mermaid state diagrams, read as a [`Graph`].
//!
//! Mermaid itself turns a state diagram into nodes, edges and groups before
//! laying it out, and this reads the same three things: a state is a node, a
//! transition a directed edge with what follows its `:` as the label, and a
//! composite state, `state Name { … }`, a group holding the states first
//! mentioned inside it.
//!
//! `[*]` is a node of its own, one start and one end for each composite and
//! for the diagram, shaped `start` and `stop`: a transition from it starts
//! there and one into it ends there, as mermaid reads the same token by the
//! side it stands on. `<<choice>>` is a `diam`, and `<<fork>>` and `<<join>>`
//! a `fork`, all names a flowchart's `@{ shape: }` knows, so the graph a state
//! diagram makes is written back as a flowchart and read again unchanged.
//!
//! A state's first description, `id: text` or `state "text" as id`, is its
//! title, as mermaid draws it. Further descriptions and every note on the
//! state are its detail, a node here having one line to show and one place for
//! the rest.
//!
//! What has no place in a graph: `--`, which mermaid draws as a line between
//! regions that run at once, and a note tied to no state. The states either
//! side of a `--` are all drawn, each region with a start and end of its own.

use super::{Later, Parsed, Token, declare, finish, read_styling, unquote};
use crate::graph::{Direction, Edge, Error, Graph};

/// Statements that say nothing a graph can hold: how to draw, and what a
/// screen reader is told.
const IGNORED: [&str; 5] = ["hide", "scale", "accTitle", "accDescr", "click"];

/// The pseudo-states' titles, the nearest a cell has to UML's filled dot and
/// ringed dot.
const START: &str = "●";
const END: &str = "◉";

/// What is known part way through a diagram.
#[derive(Clone, Default)]
struct Reader {
    /// `later.open` is the composite states open where the reader is.
    later: Later,
    /// The `--` passed so far in each open composite, innermost last, after
    /// the diagram's own.
    regions: Vec<usize>,
    /// The states whose title a description has already given.
    described: Vec<String>,
    /// Descriptions after a state's first, and notes, by state, as written.
    details: Vec<(String, String)>,
}

/// Reads the lines after the `stateDiagram` header.
pub(super) fn parse<'a>(
    lines: impl Iterator<Item = &'a str>,
    title: Option<String>,
) -> Result<Parsed, Error> {
    let mut graph = Graph {
        direction: Direction::TopToBottom,
        title,
        ..Graph::default()
    };
    let mut reader = Reader {
        regions: vec![0],
        ..Reader::default()
    };
    let mut left = Vec::new();
    // A note written over several lines, and the state it is on.
    let mut note: Option<(String, Vec<&str>)> = None;

    for line in lines {
        if let Some((id, text)) = note.as_mut() {
            if line == "end note" {
                reader.details.push((id.clone(), unquote(&text.join(" "))));
                note = None;
            } else {
                text.push(line);
            }
            continue;
        }
        if line.starts_with("%%") {
            continue;
        }
        if let Some(id) = opens_note(line) {
            note = Some((id.to_string(), Vec::new()));
            continue;
        }
        // Whole or not at all, as a flowchart's statement is.
        let (kept, kept_reader) = (graph.clone(), reader.clone());
        let read = read_statement(&mut graph, &mut reader, line).and_then(|()| graph.check());
        if let Err(e) = read {
            left.push(e.to_string());
            (graph, reader) = (kept, kept_reader);
        }
    }

    for open in reader.later.open.iter().rev() {
        left.push(format!("a `}}` for state `{open}`, closed at the end"));
    }
    let mut later = reader.later;
    for (id, _) in &reader.details {
        if later.details.iter().any(|(seen, _)| seen == id) {
            continue;
        }
        let said = reader.details.iter().filter(|(of, _)| of == id);
        let said: Vec<&str> = said.map(|(_, text)| text.as_str()).collect();
        later.details.push((id.clone(), said.join("; ")));
    }
    // Mermaid draws a state in every class it is given, later over earlier,
    // and a node here has one class. So the colours of all of them become the
    // node's own, under any `style` it has, and the last is the class it keeps.
    let mut styles = Vec::new();
    for (id, class) in &later.classes {
        let has_more = later.classes.iter().filter(|(of, _)| of == id).count() > 1;
        if let Some(paint) = graph.classes.get(class).filter(|_| has_more) {
            styles.push((id.clone(), paint.clone()));
        }
    }
    styles.append(&mut later.styles);
    later.styles = styles;
    finish(graph, later, left)
}

/// The state a line opens a several-line note on: `note left of id`, with no
/// `:` and text after it.
fn opens_note(line: &str) -> Option<&str> {
    let (id, text) = cut_at_colon(note_on(line)?);
    text.is_none().then_some(id)
}

/// What follows `note left of` or `note right of`: the state, and its text if
/// the line holds it.
fn note_on(line: &str) -> Option<&str> {
    let rest = line.strip_prefix("note")?.trim_start();
    let rest = rest
        .strip_prefix("left of")
        .or_else(|| rest.strip_prefix("right of"))?;
    rest.starts_with(char::is_whitespace).then(|| rest.trim())
}

/// Reads one line into the graph.
fn read_statement(graph: &mut Graph, reader: &mut Reader, line: &str) -> Result<(), Error> {
    if line == "}" {
        reader
            .later
            .open
            .pop()
            .ok_or_else(|| Error::Parse("`}` with no composite state open".into()))?;
        reader.regions.pop();
        return Ok(());
    }
    if line == "--" {
        if let Some(region) = reader.regions.last_mut() {
            *region += 1;
        }
        return Ok(());
    }
    if let Some(rest) = note_on(line) {
        if let (id, Some(text)) = cut_at_colon(rest) {
            reader.details.push((id.to_string(), unquote(text)));
        }
        return Ok(());
    }
    // A keyword only when a statement follows it: before `-->` or `:`, or
    // alone, it is a state's id.
    if let Some((keyword, rest)) = line.split_once(char::is_whitespace) {
        let rest = rest.trim();
        let is_statement = !rest.starts_with("-->") && !rest.starts_with(':');
        match keyword.trim_end_matches(':') {
            "state" if is_statement => return read_state(graph, reader, rest),
            "class" | "classDef" | "style" if is_statement => {
                return read_styling(graph, &mut reader.later, keyword, rest);
            }
            "direction" if is_statement => {
                // A composite's own direction, which the layout cannot honour.
                if !reader.later.open.is_empty() {
                    return Ok(());
                }
                graph.direction = match rest {
                    "TB" | "TD" => Direction::TopToBottom,
                    "BT" => Direction::BottomToTop,
                    "LR" => Direction::LeftToRight,
                    "RL" => Direction::RightToLeft,
                    other => {
                        return Err(Error::Parse(format!(
                            "unsupported direction `{other}`, drawn top to bottom"
                        )));
                    }
                };
                return Ok(());
            }
            // A note tied to no state, `note "text" as id`.
            "note" if is_statement => return Ok(()),
            k if IGNORED.contains(&k) && is_statement => return Ok(()),
            _ => {}
        }
    }

    let (head, said) = cut_at_colon(line);
    let Some(arrow) = head.find("-->") else {
        // `id: text`, or a state named and nothing else.
        let id = declare_state(graph, reader, head)?;
        if let Some(text) = said {
            describe(graph, reader, &id, unquote(text));
        }
        return Ok(());
    };
    let from = endpoint(graph, reader, &head[..arrow], START)?;
    let to = endpoint(graph, reader, &head[arrow + 3..], END)?;
    graph.edges.push(Edge {
        from,
        to,
        label: said.map(unquote).filter(|l| !l.is_empty()),
        directed: true,
        two_way: false,
        stroke: None,
        paint: Default::default(),
    });
    Ok(())
}

/// `text` cut at its first `:` that is not part of a `:::class`, which is
/// where a description or a transition's label starts.
fn cut_at_colon(text: &str) -> (&str, Option<&str>) {
    let mut from = 0;
    while let Some(at) = text[from..].find(':').map(|at| at + from) {
        if text[at..].starts_with(":::") {
            from = at + 3;
        } else {
            return (text[..at].trim(), Some(text[at + 1..].trim()));
        }
    }
    (text.trim(), None)
}

/// What follows `state`: an id, `"title" as id`, either opening a composite
/// with `{`, or an id and the kind of pseudo-state it is.
fn read_state(graph: &mut Graph, reader: &mut Reader, rest: &str) -> Result<(), Error> {
    const KINDS: [(&str, &str); 6] = [
        ("<<choice>>", "diam"),
        ("[[choice]]", "diam"),
        ("<<fork>>", "fork"),
        ("[[fork]]", "fork"),
        ("<<join>>", "fork"),
        ("[[join]]", "fork"),
    ];
    if let Some((id, shape)) = KINDS
        .iter()
        .find_map(|(mark, shape)| Some((rest.strip_suffix(mark)?.trim(), shape)))
    {
        let token = Token {
            shape: Some(Some(shape.to_string())),
            ..state_token(id)?
        };
        declare(graph, &reader.later.open, token);
        return Ok(());
    }

    let (rest, opens) = match rest.strip_suffix('{') {
        Some(rest) => (rest.trim(), true),
        None => (rest, false),
    };
    let (id, title) = match rest.strip_prefix('"').and_then(|r| r.split_once('"')) {
        Some((title, after)) => {
            let id = after.trim().strip_prefix("as").ok_or_else(|| {
                Error::Parse(format!(
                    "`state {rest}`: a title is followed by `as` and an id"
                ))
            })?;
            (id.trim(), Some(unquote(title)))
        }
        None => (rest, None),
    };
    let id = declare_state(graph, reader, id)?;
    if let Some(title) = title {
        describe(graph, reader, &id, title);
    }
    if opens {
        reader.later.open.push(id);
        reader.regions.push(0);
    }
    Ok(())
}

/// One end of a transition: a state, or `[*]`, which is the start or the end
/// of the composite it is written in, by the side it stands on.
fn endpoint(
    graph: &mut Graph,
    reader: &mut Reader,
    text: &str,
    pseudo: &str,
) -> Result<String, Error> {
    if text.trim() != "[*]" {
        return declare_state(graph, reader, text);
    }
    // Mermaid's own ids for them, `root_start` and `<composite>_end`, and a
    // number for every region after a composite's first.
    let scope = reader.later.open.last().map_or("root", String::as_str);
    let side = if pseudo == START { "start" } else { "end" };
    let region = match reader.regions.last() {
        Some(0) | None => String::new(),
        Some(passed) => (passed + 1).to_string(),
    };
    let id = format!("{scope}_{side}{region}");
    let shape = if pseudo == START { "start" } else { "stop" };
    let token = Token {
        id: id.clone(),
        title: Some(pseudo.to_string()),
        class: None,
        shape: Some(Some(shape.to_string())),
    };
    declare(graph, &reader.later.open, token);
    Ok(id)
}

/// Adds the state `text` names, `id` or `id:::class`, and answers its id.
fn declare_state(graph: &mut Graph, reader: &mut Reader, text: &str) -> Result<String, Error> {
    let token = state_token(text)?;
    let id = token.id.clone();
    declare(graph, &reader.later.open, token);
    Ok(id)
}

/// `id` or `id:::class`.
fn state_token(text: &str) -> Result<Token, Error> {
    let (id, class) = match text.split_once(":::") {
        Some((id, class)) => (id.trim(), Some(class.trim().to_string())),
        None => (text.trim(), None),
    };
    if id.is_empty() {
        return Err(Error::Parse("a state with no name".into()));
    }
    Ok(Token {
        id: id.to_string(),
        title: None,
        class: class.filter(|c| !c.is_empty()),
        shape: None,
    })
}

/// Gives a state its description: the title if it has none yet, and detail
/// after that.
fn describe(graph: &mut Graph, reader: &mut Reader, id: &str, text: String) {
    if reader.described.iter().any(|seen| seen == id) {
        reader.details.push((id.to_string(), text));
        return;
    }
    reader.described.push(id.to_string());
    if let Some(node) = graph.nodes.iter_mut().find(|n| n.id == id) {
        node.title = text;
    }
}

#[cfg(test)]
mod tests {
    use crate::mermaid::{parse, whole};

    fn node<'a>(graph: &'a crate::Graph, id: &str) -> &'a crate::graph::Node {
        graph.nodes.iter().find(|n| n.id == id).unwrap()
    }

    fn edges(graph: &crate::Graph) -> Vec<(&str, &str, Option<&str>)> {
        graph
            .edges
            .iter()
            .map(|e| (e.from.as_str(), e.to.as_str(), e.label.as_deref()))
            .collect()
    }

    #[test]
    fn both_spellings_read_as_the_same_graph() {
        let body = "\n  [*] --> idle\n  idle --> busy: start\n  busy --> [*]\n";
        let old = whole(&format!("stateDiagram{body}")).unwrap();
        let new = whole(&format!("stateDiagram-v2{body}")).unwrap();
        assert_eq!(old.to_mermaid(), new.to_mermaid());
    }

    #[test]
    fn a_star_is_a_start_before_the_arrow_and_an_end_after_it() {
        let graph = whole("stateDiagram-v2\n [*] --> idle\n idle --> [*]: done\n").unwrap();
        assert_eq!(
            edges(&graph),
            [
                ("root_start", "idle", None),
                ("idle", "root_end", Some("done"))
            ]
        );
        assert_eq!(node(&graph, "root_start").shape.as_deref(), Some("start"));
        assert_eq!(node(&graph, "root_end").shape.as_deref(), Some("stop"));
        assert_eq!(node(&graph, "root_start").title, "●");
    }

    #[test]
    fn a_first_description_is_the_title_and_the_rest_with_notes_the_detail() {
        let graph = whole(
            "stateDiagram-v2\n  s1: Waiting for input\n  s1: at most a minute\n  \
             state \"Checking\" as s2\n  s1 --> s2\n  note right of s1: nothing is kept\n  \
             note left of s2\n    reads the\n    whole file\n  end note\n",
        )
        .unwrap();
        assert_eq!(node(&graph, "s1").title, "Waiting for input");
        assert_eq!(
            node(&graph, "s1").detail.as_deref(),
            Some("at most a minute; nothing is kept")
        );
        assert_eq!(node(&graph, "s2").title, "Checking");
        assert_eq!(
            node(&graph, "s2").detail.as_deref(),
            Some("reads the whole file")
        );
    }

    #[test]
    fn a_composite_state_is_a_group_with_a_start_of_its_own() {
        let graph = whole(
            "stateDiagram-v2\n  [*] --> Active\n  state Active {\n    [*] --> a\n    a --> b\n  \
             }\n  state \"Shut down\" as Off {\n    c\n  }\n  Active --> Off: stop\n",
        )
        .unwrap();
        assert_eq!(node(&graph, "a").parent.as_deref(), Some("Active"));
        assert_eq!(
            node(&graph, "Active_start").parent.as_deref(),
            Some("Active")
        );
        assert_eq!(node(&graph, "root_start").parent, None);
        assert_eq!(node(&graph, "Off").title, "Shut down");
        assert_eq!(node(&graph, "c").parent.as_deref(), Some("Off"));
        assert!(edges(&graph).contains(&("Active", "Off", Some("stop"))));
    }

    #[test]
    fn each_region_of_a_composite_has_its_own_start() {
        let graph =
            whole("stateDiagram-v2\n  state Both {\n    [*] --> a\n    --\n    [*] --> b\n  }\n")
                .unwrap();
        assert_eq!(
            edges(&graph),
            [("Both_start", "a", None), ("Both_start2", "b", None)]
        );
    }

    #[test]
    fn a_choice_and_a_fork_are_shapes_a_flowchart_can_say() {
        let graph = whole(
            "stateDiagram-v2\n  state ok <<choice>>\n  state split <<fork>>\n  \
             state merge [[join]]\n  ok --> split: yes\n  split --> merge\n",
        )
        .unwrap();
        assert_eq!(node(&graph, "ok").shape.as_deref(), Some("diam"));
        assert_eq!(node(&graph, "split").shape.as_deref(), Some("fork"));
        assert_eq!(node(&graph, "merge").shape.as_deref(), Some("fork"));
    }

    #[test]
    fn a_state_in_two_classes_is_drawn_in_both_and_keeps_the_last() {
        let graph = whole(
            "stateDiagram-v2\n  a --> b:::quiet\n  classDef loud fill:#f00,stroke:#900\n  \
             classDef late stroke:#00f\n  class a loud\n  class a late\n",
        )
        .unwrap();
        let a = node(&graph, "a");
        assert_eq!(a.class.as_deref(), Some("late"));
        assert_eq!(a.paint.get("fill").map(String::as_str), Some("#f00"));
        assert_eq!(a.paint.get("stroke").map(String::as_str), Some("#00f"));
        assert_eq!(node(&graph, "b").class.as_deref(), Some("quiet"));
        assert!(node(&graph, "b").paint.is_empty());
    }

    #[test]
    fn a_label_keeps_its_colons_and_entities_are_read() {
        let graph = whole(
            "stateDiagram-v2\n  direction LR\n  a --> b: retry [when n #lt; 3]: again\n  \
             b: x#58; #quot;0#quot;\n",
        )
        .unwrap();
        assert_eq!(graph.direction, crate::graph::Direction::LeftToRight);
        assert_eq!(
            graph.edges[0].label.as_deref(),
            Some("retry [when n < 3]: again")
        );
        assert_eq!(node(&graph, "b").title, "x: \"0\"");
    }

    #[test]
    fn a_state_named_like_a_keyword_is_a_state() {
        let graph = whole("stateDiagram-v2\n  note --> state: class\n  state --> [*]\n").unwrap();
        assert_eq!(
            edges(&graph),
            [
                ("note", "state", Some("class")),
                ("state", "root_end", None)
            ]
        );
    }

    #[test]
    fn what_cannot_be_read_is_left_out_and_named() {
        let parsed =
            parse("stateDiagram-v2\n  a --> b\n  two words --> c\n  }\n  state Open {\n    d\n")
                .unwrap();
        assert_eq!(parsed.graph.edges.len(), 1);
        assert_eq!(parsed.left.len(), 3, "{:?}", parsed.left);
        assert!(parsed.left[0].contains("two words"));
        assert!(parsed.left[2].contains("`}` for state `Open`"));
    }

    #[test]
    fn a_state_diagram_goes_out_as_a_flowchart_that_reads_back_the_same() {
        let graph = whole(
            "---\ntitle: Door\n---\nstateDiagram-v2\n  [*] --> closed\n  state Moving {\n    \
             [*] --> opening\n    opening --> closing: reverse\n  }\n  closed --> Moving: push\n  \
             state ok <<choice>>\n  Moving --> ok\n  ok --> [*]: jammed\n  \
             note right of closed: the resting state\n",
        )
        .unwrap();
        let written = graph.to_mermaid();
        assert!(written.contains("flowchart TB"), "{written}");
        assert_eq!(whole(&written).unwrap().to_mermaid(), written);
    }

    /// The spelling the `/statechart` skill writes, which is the writer this
    /// reader was asked for: a legend, regions that run at once, each a
    /// composite, and marks as classes.
    #[test]
    fn a_chart_as_the_statechart_skill_writes_one_reads_whole() {
        let graph = whole(
            "---\ntitle: \"Two phase\"\n---\nstateDiagram-v2\n  direction LR\n  \
             state \"Legend\" as legend {\n    lg0: Breaks Consistent in some cases\n  }\n  \
             class lg0 mayBreak\n  state \"At the same time\" as all {\n    \
             state \"Manager\" as r0 {\n      s0: init\n      s1: done\n      [*] --> s0\n      \
             s0 --> s1: Commit [when r1 is prepared]\n    }\n    --\n    \
             state \"r1\" as r1 {\n      s2: working\n      [*] --> s2\n    }\n  }\n  \
             classDef mayBreak fill:#fff3e6,stroke:#e8730c\n  class s0 bugPath\n  \
             class s1 mayBreak\n",
        )
        .unwrap();
        assert_eq!(graph.title.as_deref(), Some("Two phase"));
        assert_eq!(node(&graph, "r0").parent.as_deref(), Some("all"));
        assert_eq!(node(&graph, "s0").parent.as_deref(), Some("r0"));
        assert_eq!(node(&graph, "r0_start").parent.as_deref(), Some("r0"));
        assert_eq!(node(&graph, "r1_start").parent.as_deref(), Some("r1"));
        assert_eq!(node(&graph, "s1").class.as_deref(), Some("mayBreak"));
        assert_eq!(
            graph.edges[1].label.as_deref(),
            Some("Commit [when r1 is prepared]")
        );
    }
}
