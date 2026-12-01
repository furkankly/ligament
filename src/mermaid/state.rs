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
//! a `fork`, all names a flowchart's `@{ shape: }` knows.
//!
//! [`write`] puts the graph back as a state diagram, so a person's edit goes
//! to the model in the language the model wrote. A canvas adds only what a
//! state diagram can say, a state and a transition; a graph that has come to
//! hold anything else is a flowchart's to write, which is why every shape
//! here is one a flowchart knows.
//!
//! A state's first description, `id: text` or `state "text" as id`, is its
//! title, as mermaid draws it. Further descriptions and every note on the
//! state are its detail, a node here having one line to show and one place for
//! the rest.
//!
//! What has no place in a graph: a note tied to no state, and which region a
//! state is in. `--`, which mermaid draws as a line between regions that run
//! at once, is kept only as far as a `[*]` goes: the states either side of it
//! are all drawn, and each region has a start and an end of its own.

use super::{Later, Parsed, Token, declare, encode, finish, read_styling, unquote};
use crate::graph::{Diagram, Direction, Edge, Error, Graph, Node};
use crate::paint;

/// Statements that say nothing a graph can hold: how to draw, and what a
/// screen reader is told.
const IGNORED: [&str; 7] = [
    "hide",
    "scale",
    "click",
    "accTitle",
    "accTitle:",
    "accDescr",
    "accDescr:",
];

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
        diagram: Diagram::State,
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

    let rows = rows(lines);
    for line in rows.iter().map(String::as_str) {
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
    // The one place a tool's convention is let in: see `statechart`.
    super::statechart::supply(&mut graph, &later.classes);
    finish(graph, later, left)
}

/// The lines as statements, one a row: a composite's `{` on a line of its
/// own goes back on the `state` line it opens, and a composite written on one
/// line, `state P { a --> b }`, is opened, read and closed as three.
fn rows<'a>(lines: impl Iterator<Item = &'a str>) -> Vec<String> {
    let mut rows: Vec<String> = Vec::new();
    // Inside a note written over several lines every line is its text, `%%`
    // and braces and all.
    let mut in_note = false;
    for line in lines {
        if in_note {
            in_note = line != "end note";
            if !line.is_empty() {
                rows.push(line.to_string());
            }
            continue;
        }
        in_note = opens_note(line).is_some();
        // A transition's label and a state's description run to the end of
        // their line, `%%` and all; only a line with neither ends in a comment.
        let line = match cut_at_colon(line) {
            (_, Some(_)) => line,
            _ => super::uncommented(line),
        };
        if line.is_empty() {
            continue;
        }
        let opens = |row: &String| row.starts_with("state ") && !row.ends_with('{');
        if line == "{" && rows.last().is_some_and(opens) {
            if let Some(row) = rows.last_mut() {
                row.push_str(" {");
            }
            continue;
        }
        let whole = line
            .strip_suffix('}')
            .filter(|_| line.starts_with("state "))
            .and_then(|open| open.split_once('{'))
            // A brace inside a title's quotes opens nothing.
            .filter(|(head, _)| head.matches('"').count() % 2 == 0);
        match whole {
            Some((head, inside)) => {
                rows.push(format!("{} {{", head.trim_end()));
                let said = inside.split(';').map(str::trim).filter(|s| !s.is_empty());
                rows.extend(said.map(str::to_string));
                rows.push("}".to_string());
            }
            None => rows.push(line.to_string()),
        }
    }
    rows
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
        match keyword {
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
    // Its quotes go to `unquote` with it, which keeps what is inside them as
    // written, a space at either end included.
    let closing = rest
        .strip_prefix('"')
        .and_then(|inner| inner.find('"'))
        .map(|at| at + 1);
    let (id, title) = match closing {
        Some(end) => {
            let id = rest[end + 1..].trim().strip_prefix("as").ok_or_else(|| {
                Error::Parse(format!(
                    "`state {rest}`: a title is followed by `as` and an id"
                ))
            })?;
            (id.trim(), Some(unquote(&rest[..=end])))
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

/// Whether a node is a `[*]` the reader makes for its composite, and which:
/// its side, and the region it stands in, counted from 0. It has the id,
/// title and shape the reader gives one, and nothing a `[*]` cannot carry.
fn pseudo_of(graph: &Graph, node: &Node) -> Option<(&'static str, usize)> {
    let scope = node.parent.as_deref().unwrap_or("root");
    let (side, word) = match (node.shape.as_deref(), node.title.as_str()) {
        (Some("start"), START) => (START, "start"),
        (Some("stop"), END) => (END, "end"),
        _ => return None,
    };
    let numbered = node.id.strip_prefix(scope)?.strip_prefix('_')?;
    // The number as `endpoint` writes it: none for a first region, and from
    // 2 for the ones after.
    let region = match numbered.strip_prefix(word)? {
        "" => 0,
        number => {
            let nth: usize = number.parse().ok().filter(|nth| *nth >= 2)?;
            (nth.to_string() == number).then_some(nth - 1)?
        }
    };
    let is_bare = node.class.is_none()
        && node.detail.is_none()
        && node.paint.is_empty()
        && !graph.is_group(&node.id);
    is_bare.then_some((side, region))
}

/// Writes `graph` as a state diagram, or nothing when a state diagram cannot
/// say all of it: then it is a flowchart's to write.
///
/// In the one spelling [`parse`] reads back as the text it came from, which
/// the graph's hash rests on: states declared in nesting order, each
/// composite closing on the transitions that touch its `[*]`, a `--` before
/// those of each region after its first, then every other transition,
/// classes, styles and notes.
///
/// What a state diagram cannot say: an edge that is undirected, two-way,
/// dotted, thick or coloured; a shape other than a choice or a fork; a start
/// with nothing leaving it or an end with nothing entering; and a `[*]` tied
/// to a state outside its composite, which mermaid would move inside.
pub(super) fn write(graph: &Graph) -> Option<String> {
    let edges = graph.edges();
    let node = |id: &str| graph.nodes.iter().find(|n| n.id == id);
    let pseudo = |id: &str| node(id).and_then(|n| pseudo_of(graph, n).map(|(side, _)| side));
    let region = |id: &str| node(id).and_then(|n| pseudo_of(graph, n).map(|(_, region)| region));
    let is_within = |id: &str, group: &str| {
        let mut at = node(id).and_then(|n| n.parent.as_deref());
        // A walk longer than the graph has met a cycle, which `check` refuses.
        for _ in 0..graph.nodes.len() {
            match at {
                Some(up) if up == group => return true,
                Some(up) => at = node(up).and_then(|n| n.parent.as_deref()),
                None => break,
            }
        }
        false
    };

    for n in &graph.nodes {
        let is_sayable = match n.shape.as_deref() {
            None | Some("diam" | "fork") => true,
            Some(_) => pseudo_of(graph, n).is_some(),
        };
        let is_tied = edges.iter().any(|e| e.from == n.id || e.to == n.id);
        if !is_sayable || (pseudo_of(graph, n).is_some() && !is_tied) {
            return None;
        }
    }
    // The composite each transition is written in, and the region of it: the
    // ones whose `[*]` it touches, since a `[*]` means where it stands.
    let mut scopes: Vec<(Option<&str>, usize)> = Vec::with_capacity(edges.len());
    for e in &edges {
        let is_plain = e.directed && !e.two_way && e.stroke.is_none() && e.paint.is_empty();
        let is_labelled = e
            .label
            .as_deref()
            .is_none_or(|l| !l.is_empty() && l.trim() == l && !l.contains('\n'));
        if !is_plain || !is_labelled || pseudo(&e.from) == Some(END) || pseudo(&e.to) == Some(START)
        {
            return None;
        }
        let scope_of =
            |id: &str| region(id).map(|at| (node(id).and_then(|n| n.parent.as_deref()), at));
        let scope = match (scope_of(&e.from), scope_of(&e.to)) {
            (Some(from), Some(to)) if from != to => return None,
            (Some(scope), _) | (None, Some(scope)) => scope,
            (None, None) => (None, 0),
        };
        if let (Some(group), _) = scope {
            let is_inside = |id: &str| pseudo(id).is_some() || is_within(id, group);
            if !is_inside(&e.from) || !is_inside(&e.to) {
                return None;
            }
        }
        scopes.push(scope);
    }

    let end = |id: &str| if pseudo(id).is_some() { "[*]" } else { id }.to_string();
    // A scope's transitions, region by region. A region none of them is in
    // still has its `--`, which is what numbers the ones after it.
    let transitions = |out: &mut String, scope: Option<&str>, pad: &str| {
        let within = || scopes.iter().filter(|(s, _)| *s == scope);
        let Some(last) = within().map(|(_, region)| *region).max() else {
            return;
        };
        for region in 0..=last {
            if region > 0 {
                out.push_str(&format!("{pad}--\n"));
            }
            for (e, _) in edges
                .iter()
                .zip(&scopes)
                .filter(|(_, s)| **s == (scope, region))
            {
                let label = e.label.as_deref().map(|l| format!(": {}", encode(l)));
                out.push_str(&format!(
                    "{pad}{} --> {}{}\n",
                    end(&e.from),
                    end(&e.to),
                    label.unwrap_or_default()
                ));
            }
        }
    };

    let mut out = String::new();
    if let Some(title) = &graph.title {
        out.push_str(&format!("---\ntitle: {}\n---\n", super::write_title(title)));
    }
    out.push_str("stateDiagram-v2\n");
    out.push_str(&format!("    direction {}\n", graph.direction.mermaid()));

    let nested = graph.nesting();
    // The composites open where the writer is, innermost last.
    let mut open: Vec<&str> = Vec::new();
    let close = |out: &mut String, open: &mut Vec<&str>, to: usize| {
        while open.len() > to {
            let pad = "    ".repeat(open.len());
            if let Some(group) = open.pop() {
                transitions(out, Some(group), &format!("{pad}    "));
            }
            out.push_str(&format!("{pad}}}\n"));
        }
    };
    for &(n, depth) in &nested {
        close(&mut out, &mut open, depth);
        if pseudo_of(graph, n).is_some() {
            continue;
        }
        let pad = "    ".repeat(depth + 1);
        let is_group = graph.is_group(&n.id);
        let named = if n.title == n.id {
            n.id.clone()
        } else {
            format!(
                "state \"{}\" as {}",
                encode(&n.title.replace('\n', " ")),
                n.id
            )
        };
        match (is_group, n.title == n.id) {
            (true, true) => out.push_str(&format!("{pad}state {named} {{\n")),
            (true, false) => out.push_str(&format!("{pad}{named} {{\n")),
            (false, _) => out.push_str(&format!("{pad}{named}\n")),
        }
        if is_group {
            open.push(&n.id);
        }
        match n.shape.as_deref() {
            Some("diam") => out.push_str(&format!("{pad}state {} <<choice>>\n", n.id)),
            Some("fork") => out.push_str(&format!("{pad}state {} <<fork>>\n", n.id)),
            _ => {}
        }
    }
    close(&mut out, &mut open, 0);
    transitions(&mut out, None, "    ");

    for (name, declared) in graph.classes.iter().filter(|(_, p)| !p.is_empty()) {
        out.push_str(&format!("    classDef {name} {}\n", paint::write(declared)));
    }
    for (n, _) in &nested {
        if let Some(class) = &n.class {
            out.push_str(&format!("    class {} {class}\n", n.id));
        }
    }
    for (n, _) in nested.iter().filter(|(n, _)| !n.paint.is_empty()) {
        out.push_str(&format!("    style {} {}\n", n.id, paint::write(&n.paint)));
    }
    // Over several lines, the one form of a note whose text may hold a `:`.
    for (n, _) in &nested {
        if let Some(detail) = n.detail.as_deref().filter(|d| !d.trim().is_empty()) {
            out.push_str(&format!(
                "    note right of {}\n        {}\n    end note\n",
                n.id,
                encode(&detail.replace('\n', " "))
            ));
        }
    }
    Some(out)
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
    fn a_composite_opens_on_the_next_line_or_holds_all_on_one() {
        let usual = whole("stateDiagram-v2\n  state P {\n    a --> b\n  }\n  P --> c").unwrap();
        for source in [
            "stateDiagram-v2\n  state P\n  {\n    a --> b\n  }\n  P --> c",
            "stateDiagram-v2\n  state P { a --> b }\n  P --> c",
        ] {
            assert_eq!(whole(source).as_ref(), Some(&usual), "{source}");
        }
        let titled = whole("stateDiagram-v2\n  state \"a {b}\" as P").unwrap();
        assert_eq!(
            node(&titled, "P").title,
            "a {b}",
            "a brace in a title opens nothing"
        );
    }

    /// A transition's label runs to the end of its line, so only a line
    /// without one ends in a comment.
    #[test]
    fn a_comment_ends_a_line_that_has_no_label() {
        let graph = whole("stateDiagram-v2\n  A --> B %% why\n  B --> C: half %% done").unwrap();
        assert_eq!(
            edges(&graph),
            [("A", "B", None), ("B", "C", Some("half %% done"))]
        );
        assert_eq!(whole(&graph.to_mermaid()).as_ref(), Some(&graph));
    }

    /// `end` closes a subgraph in a flowchart and names a state like any
    /// other here. Written as a flowchart, which a dotted link makes it, the
    /// state takes an id a flowchart can hold and keeps its name.
    #[test]
    fn a_state_may_be_named_end() {
        let graph = whole("stateDiagram-v2\n  A --> end\n  end --> B\n  class end done").unwrap();
        assert_eq!(edges(&graph), [("A", "end", None), ("end", "B", None)]);
        assert_eq!(node(&graph, "end").class.as_deref(), Some("done"));
        let written = graph.to_mermaid();
        assert!(written.contains("A --> end\n"), "{written}");
        assert_eq!(whole(&written).as_ref(), Some(&graph));

        let mut dotted = graph.clone();
        dotted.edges[0].stroke = Some("dotted".into());
        let flowchart = whole(&dotted.to_mermaid()).unwrap();
        assert_eq!(node(&flowchart, "end_").title, "end");
        assert_eq!(
            edges(&flowchart),
            [("A", "end_", None), ("end_", "B", None)],
            "every mention goes with it"
        );

        let taken = whole("stateDiagram-v2\n  end_ --> end").unwrap();
        let mut taken = taken.clone();
        taken.edges[0].stroke = Some("dotted".into());
        let ids: Vec<String> = whole(&taken.to_mermaid())
            .unwrap()
            .nodes
            .into_iter()
            .map(|n| n.id)
            .collect();
        assert_eq!(ids, ["end_", "end__"], "an id already taken is passed over");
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

    const DOOR: &str = "---\ntitle: Door\n---\nstateDiagram-v2\n  [*] --> closed\n  \
        state Moving {\n    [*] --> opening\n    opening --> closing: reverse\n  }\n  \
        closed --> Moving: push\n  state ok <<choice>>\n  Moving --> ok\n  \
        ok --> [*]: jammed #quot;hard#quot;\n  closed: Closed, at rest\n  \
        note right of closed: the resting state; locked: no\n  class closed quiet\n  \
        classDef quiet stroke:#888\n";

    #[test]
    fn a_state_diagram_goes_out_as_one_and_reads_back_the_same() {
        let graph = whole(DOOR).unwrap();
        let written = graph.to_mermaid();
        assert_eq!(
            written,
            "---\ntitle: Door\n---\nstateDiagram-v2\n    direction TB\n    \
             state \"Closed, at rest\" as closed\n    state Moving {\n        opening\n        \
             closing\n        [*] --> opening\n    }\n    ok\n    state ok <<choice>>\n    \
             [*] --> closed\n    opening --> closing: reverse\n    closed --> Moving: push\n    \
             Moving --> ok\n    ok --> [*]: jammed #quot;hard#quot;\n    \
             classDef quiet stroke:#888\n    class closed quiet\n    \
             note right of closed\n        the resting state; locked: no\n    end note\n"
        );
        let back = whole(&written).unwrap();
        assert_eq!(back.to_mermaid(), written);
        assert_eq!(back.hash_of(), graph.hash_of());
    }

    #[test]
    fn regions_go_out_with_their_own_starts_and_read_back_the_same() {
        let graph = whole(
            "stateDiagram-v2\n  state Both {\n    [*] --> a\n    a --> [*]\n    --\n    \
             c --> d\n    --\n    [*] --> b: go\n    b --> [*]\n  }\n  [*] --> Both\n",
        )
        .unwrap();
        let written = graph.to_mermaid();
        assert_eq!(
            written,
            "stateDiagram-v2\n    direction TB\n    state Both {\n        a\n        c\n        \
             d\n        b\n        [*] --> a\n        a --> [*]\n        --\n        --\n        \
             [*] --> b: go\n        b --> [*]\n    }\n    c --> d\n    [*] --> Both\n"
        );
        let back = whole(&written).unwrap();
        assert_eq!(back.to_mermaid(), written);
        assert_eq!(back.hash_of(), graph.hash_of());
    }

    /// The reader and the writer are held to each other: a diagram one of
    /// these tests reads whole is one the writer can say.
    #[test]
    fn every_diagram_read_here_goes_out_as_a_state_diagram() {
        let regions =
            "stateDiagram-v2\n  state Both {\n    [*] --> a\n    --\n    [*] --> b\n  }\n";
        let nested = "stateDiagram-v2\n  [*] --> Active\n  state Active {\n    [*] --> x\n    \
                      state Inner {\n      [*] --> y\n      --\n      [*] --> z\n      z --> [*]\n    }\n  }\n";
        for source in [DOOR, regions, nested] {
            let graph = whole(source).unwrap();
            let written = graph.to_mermaid();
            assert!(written.contains("stateDiagram-v2"), "{written}");
            let back = whole(&written).unwrap();
            assert_eq!(back.to_mermaid(), written);
            assert_eq!(back.hash_of(), graph.hash_of());
        }
    }

    #[test]
    fn what_a_state_diagram_cannot_say_goes_out_as_a_flowchart() {
        let graph = whole(DOOR).unwrap();
        let flowchart = |change: &dyn Fn(&mut crate::Graph)| {
            let mut now = graph.clone();
            change(&mut now);
            let written = now.to_mermaid();
            assert_eq!(whole(&written).unwrap().to_mermaid(), written);
            written.contains("flowchart TB")
        };
        assert!(!flowchart(&|_| {}));
        assert!(!flowchart(&|g| g.nodes[1].title = "  \"spaced\" ".into()));
        assert!(flowchart(&|g| g.edges[1].directed = false));
        assert!(flowchart(&|g| g.edges[1].stroke = Some("dotted".into())));
        assert!(flowchart(&|g| g.nodes[1].shape = Some("cyl".into())));
        // A start renamed is a state like any other; one left with no
        // transition could not be written at all; one outside its composite
        // would not mean it.
        assert!(flowchart(&|g| g.nodes[0].title = "begin".into()));
        assert!(flowchart(&|g| {
            g.edges.remove(0);
        }));
        assert!(flowchart(&|g| {
            let start = g.nodes.iter_mut().find(|n| n.id == "Moving_start");
            start.unwrap().parent = None;
        }));
        // Tied to a state outside the composite, which mermaid would move in.
        assert!(flowchart(&|g| {
            let edge = g.edges.iter_mut().find(|e| e.from == "Moving_start");
            edge.unwrap().to = "closed".into();
        }));
    }

    #[test]
    fn a_change_line_says_when_the_diagram_is_no_longer_a_state_diagram() {
        let was = whole(DOOR).unwrap();
        let mut now = was.clone();
        now.diagram = crate::graph::Diagram::Flowchart;
        assert_eq!(now.changes_since(&was), "redrawn as a flowchart");
        assert_eq!(was.changes_since(&now), "redrawn as a state diagram");
        assert_ne!(now.hash_of(), was.hash_of());
    }

    #[test]
    fn a_state_named_like_a_keyword_can_be_described() {
        let graph =
            whole("stateDiagram-v2\n  state: Resting\n  hide: Hidden\n  state --> hide\n").unwrap();
        assert_eq!(node(&graph, "state").title, "Resting");
        assert_eq!(node(&graph, "hide").title, "Hidden");
        let written = graph.to_mermaid();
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
