//! Mermaid flowcharts and state diagrams, read as a [`Graph`].
//!
//! The subset a model actually writes when it reaches for a diagram:
//! `flowchart`/`graph` with a direction, `-->`, `---` and `<-->` links including chains,
//! `&` fans and `-->|label|`, statements ended or joined by `;`, node labels in
//! mermaid's delimiter shapes or `@{ }` metadata, and a class as `:::name` or a
//! `class a,b name` statement. `classDef`, `style` and `linkStyle` are kept
//! as the colours they give (see [`crate::paint`]); `click` and YAML
//! frontmatter are a renderer's business, and skipped.
//!
//! A node's detail rides in a `%% id: text` comment, which is how
//! [`Graph::to_mermaid`](crate::Graph::to_mermaid) writes it, so what goes out
//! comes back. A label or title holding syntax is written in `"…"`, and
//! everything here skips over quoted text when it looks for syntax.
//!
//! A `subgraph` is a group: a node of its own, titled, holding the nodes
//! first mentioned inside it, nested as written. Its own `direction` is not
//! read, because the layout lays a group out in the graph's.
//!
//! A `stateDiagram` is a node graph in mermaid's own model, and [`state`]
//! reads it as one. A sequence or class diagram is not, and is refused by
//! name: drawing one anyway would show something that is not what was
//! written. Inside a diagram, a statement this cannot read is left out
//! whole, and said so in [`Parsed::left`], rather than costing the drawing:
//! a model writes mermaid unprompted, the error of a refused drawing reaches
//! nobody who can fix it, and what remains still says most of what was meant.

mod state;
mod statechart;

use crate::graph::{Direction, Edge, Error, Graph, Node};
use crate::paint::{self, Paint};

/// A graph as read, and what of its source was left out of it.
#[derive(Debug)]
pub struct Parsed {
    pub graph: Graph,
    /// Each thing left out, as a reason naming it, in the order written.
    pub left: Vec<String>,
}

/// Reads the mermaid subset, leaving out what it cannot read.
///
/// Refuses only what leaves nothing to draw: a diagram that is not a node
/// graph, or no node read.
pub fn parse(src: &str) -> Result<Parsed, Error> {
    let (src, title) = frontmatter(src);
    let mut lines = src
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .peekable();

    // What stands before the header says nothing of the kind of diagram: a
    // comment, or an `%%{init: …}%%` directive, which sets a theme. They are
    // read after it, where a comment may be a node's detail.
    let mut before = Vec::new();
    while let Some(comment) = lines.next_if(|l| l.starts_with("%%")) {
        before.push(comment);
    }
    // `graph TD;A-->B;` is a whole diagram on its header's line.
    let (header, on_its_line) = match lines.next().map(uncommented) {
        Some(line) => match line.split_once(';') {
            Some((header, rest)) => (header.trim(), Some(rest.trim())),
            None => (line, None),
        },
        None => return Err(Error::Parse("empty input".into())),
    };
    let lines = before
        .into_iter()
        .chain(on_its_line.filter(|rest| !rest.is_empty()))
        .chain(lines);
    let mut words = header.split_whitespace();
    let kind = words.next().unwrap_or("");
    match kind {
        // `-elk` asks mermaid for another layout of the same flowchart.
        "flowchart" | "graph" | "flowchart-elk" => {}
        // One language under two names: both lex to one token in mermaid's
        // grammar, and `-v2` only ever chose a renderer.
        "stateDiagram" | "stateDiagram-v2" => return state::parse(lines, title),
        _ => return Err(Error::Parse(format!("unsupported diagram type: `{kind}`"))),
    }
    let mut left = Vec::new();
    let direction = match words.next().unwrap_or("TB") {
        "TB" | "TD" => Direction::TopToBottom,
        "BT" => Direction::BottomToTop,
        "LR" => Direction::LeftToRight,
        "RL" => Direction::RightToLeft,
        other => {
            left.push(format!(
                "unsupported direction `{other}`, drawn top to bottom"
            ));
            Direction::TopToBottom
        }
    };

    let mut graph = Graph {
        direction,
        title,
        ..Graph::default()
    };
    // Collected first and applied once every node exists, since a detail
    // comment or a `class` statement may come before the node it names.
    let mut later = Later::default();

    for line in lines.map(uncommented) {
        if let Some(rest) = line.strip_prefix("%%") {
            if let Some((id, detail)) = rest.split_once(':') {
                later
                    .details
                    .push((id.trim().to_string(), detail.trim().to_string()));
            }
            continue;
        }
        for statement in split_top(line, ';').into_iter().map(str::trim) {
            if statement.is_empty() {
                continue;
            }
            // Whole or not at all: a statement that fails part way, or would
            // leave the graph one `check` refuses, leaves no node or edge of
            // its own behind. A copy and a check a statement cost 19 µs on the
            // corpus's mean graph and 180 µs on its largest (59 lines), against
            // a render of 3 to 10 ms; reading and applying each statement in
            // two passes would avoid them, for more code than that is worth.
            let (kept, kept_later) = (graph.clone(), later.clone());
            let read =
                read_statement(&mut graph, &mut later, statement).and_then(|()| graph.check());
            if let Err(e) = read {
                left.push(e.to_string());
                (graph, later) = (kept, kept_later);
            }
        }
    }

    // Closed where the source ends, which is where mermaid closes it too.
    for open in later.open.iter().rev() {
        left.push(format!("an `end` for subgraph `{open}`, closed at the end"));
    }
    finish(graph, later, left)
}

/// Applies what was said of nodes before they existed, and answers the graph
/// if anything was read.
fn finish(mut graph: Graph, later: Later, left: Vec<String>) -> Result<Parsed, Error> {
    for (id, detail) in later.details {
        if let Some(node) = graph.nodes.iter_mut().find(|n| n.id == id) {
            node.detail = Some(detail);
        }
    }
    // Mermaid draws a node in every class it is given, later over earlier,
    // and a node here has one class. So from the second on, the colours of
    // each become the node's own, under any `style` it has, and the last is
    // the class it keeps.
    for (id, class) in later.classes {
        let Some(node) = graph.nodes.iter_mut().find(|n| n.id == id) else {
            continue;
        };
        if let Some(earlier) = node.class.as_ref().filter(|earlier| **earlier != class) {
            for name in [earlier, &class] {
                if let Some(paint) = graph.classes.get(name) {
                    node.paint.extend(paint.clone());
                }
            }
        }
        node.class = Some(class);
    }
    for (id, declared) in later.styles {
        if let Some(node) = graph.nodes.iter_mut().find(|n| n.id == id) {
            node.paint.extend(declared);
        }
    }
    // `default` first, so a link's own style outranks it wherever it stands.
    let (defaults, own): (Vec<_>, Vec<_>) = later
        .link_styles
        .into_iter()
        .partition(|(i, _)| i.is_none());
    for (which, declared) in defaults.into_iter().chain(own) {
        let edges = graph.edges.iter_mut().enumerate();
        for (_, edge) in edges.filter(|(i, _)| which.is_none_or(|w| w == *i)) {
            edge.paint.extend(declared.clone());
        }
    }

    if graph.nodes.is_empty() {
        return Err(match left.into_iter().next() {
            Some(first) => Error::Parse(format!("nothing to draw: {first}")),
            None => Error::Parse("nothing to draw: no node".into()),
        });
    }
    graph.check()?;
    Ok(Parsed { graph, left })
}

/// The graph, when the source reads whole: nothing refused and nothing left
/// out. What a test means by a source being read, or refused.
#[cfg(test)]
pub(crate) fn whole(src: &str) -> Option<Graph> {
    parse(src)
        .ok()
        .filter(|p| p.left.is_empty())
        .map(|p| p.graph)
}

/// What a statement says about a node that may not exist yet.
#[derive(Default, Clone)]
struct Later {
    details: Vec<(String, String)>,
    classes: Vec<(String, String)>,
    /// `style` statements, by node id.
    styles: Vec<(String, Paint)>,
    /// `linkStyle` statements, by the link's place in the source, or every
    /// link for `default`.
    link_styles: Vec<(Option<usize>, Paint)>,
    /// The subgraphs open where the reader is, innermost last: what a node
    /// first mentioned here sits in.
    open: Vec<String>,
}

/// A statement that does nothing a graph can hold: `click` binds a handler.
const IGNORED: [&str; 1] = ["click"];

/// Reads one statement into the graph.
fn read_statement(graph: &mut Graph, later: &mut Later, statement: &str) -> Result<(), Error> {
    let links = links_in(statement)?;
    if links.is_empty() {
        // A keyword only when something follows it: alone, it is a node's id.
        if let Some((keyword, rest)) = statement.split_once(char::is_whitespace) {
            match keyword {
                "subgraph" => return open_group(graph, later, rest),
                // A subgraph's own direction, which the layout cannot honour.
                "direction" if !later.open.is_empty() => return Ok(()),
                "end" => {
                    return Err(Error::Parse(format!(
                        "`{statement}`: `end` closes a subgraph and takes nothing after it"
                    )));
                }
                "class" | "classDef" | "style" | "linkStyle" => {
                    return read_styling(graph, later, keyword, rest);
                }
                k if IGNORED.contains(&k) => return Ok(()),
                _ => {}
            }
        }
        if statement == "subgraph" {
            return Err(Error::Parse("a subgraph with no name".into()));
        }
        if statement == "end" {
            return match later.open.pop() {
                Some(_) => Ok(()),
                None => Err(Error::Parse(
                    "`end` with no subgraph open: `end` is not a node's id".into(),
                )),
            };
        }
        for token in nodes_in(statement)? {
            declare(graph, &later.open, token);
        }
        return Ok(());
    }

    // `A --> B --- C` is a chain, and the direction belongs to each link
    // rather than the line. `A & B --> C` links every node on one side to
    // every node on the other.
    let mut prev: Vec<String> = Vec::new();
    let mut cut = 0;
    // One more segment than there are links: the tail after the last one.
    let ends = links
        .iter()
        .map(|l| (l.at, l.len))
        .chain([(statement.len(), 0)]);
    for (i, (at, len)) in ends.enumerate() {
        let segment = &statement[cut..at];
        cut = at + len;
        let written = i
            .checked_sub(1)
            .and_then(|before| links[before].text.clone());
        let (label, rest) = match (i > 0, segment.trim_start()) {
            (true, s) if s.starts_with('|') => {
                let end = find_unquoted(&s[1..], "|")
                    .ok_or_else(|| Error::Parse(format!("unclosed edge label in `{statement}`")))?;
                (Some(unquote(&s[1..=end])), &s[end + 2..])
            }
            _ => (written, segment),
        };
        let mut ids = Vec::new();
        for token in nodes_in(rest)? {
            ids.push(token.id.clone());
            declare(graph, &later.open, token);
        }
        for from in &prev {
            for to in &ids {
                graph.edges.push(Edge {
                    from: from.clone(),
                    to: to.clone(),
                    label: label.clone(),
                    directed: links[i - 1].directed,
                    two_way: links[i - 1].two_way,
                    stroke: links[i - 1].stroke.map(str::to_string),
                    paint: Default::default(),
                });
            }
        }
        prev = ids;
    }
    Ok(())
}

/// Reads `class`, `classDef`, `style` or `linkStyle`, which a flowchart and a
/// state diagram spell alike.
fn read_styling(
    graph: &mut Graph,
    later: &mut Later,
    keyword: &str,
    rest: &str,
) -> Result<(), Error> {
    match keyword {
        "class" => {
            let mut words = rest.split_whitespace();
            if let (Some(ids), Some(class)) = (words.next(), words.next()) {
                // Checked here, since it is applied after every
                // statement is read, where it could only cost the
                // drawing.
                if !crate::graph::is_name(class) {
                    return Err(Error::Parse(format!(
                        "`{class}` is not a class: use letters, digits, `_` and `-`"
                    )));
                }
                for id in ids.split(',') {
                    later.classes.push((id.to_string(), class.to_string()));
                }
            }
            Ok(())
        }
        "classDef" => {
            if let Some((names, declarations)) = rest.trim().split_once(char::is_whitespace) {
                let declared = paint::read(declarations);
                let names = names.split(',').map(str::trim).filter(|n| !n.is_empty());
                for name in names.filter(|_| !declared.is_empty()) {
                    let paint = graph.classes.entry(name.to_string()).or_default();
                    paint.extend(declared.clone());
                }
            }
            Ok(())
        }
        "style" => {
            if let Some((ids, declarations)) = rest.trim().split_once(char::is_whitespace) {
                for id in ids.split(',').map(str::trim) {
                    later
                        .styles
                        .push((id.to_string(), paint::read(declarations)));
                }
            }
            Ok(())
        }
        "linkStyle" => {
            if let Some((which, declarations)) = rest.trim().split_once(char::is_whitespace) {
                let declared = paint::read(declarations);
                if which == "default" {
                    later.link_styles.push((None, declared));
                } else {
                    for i in which.split(',').filter_map(|i| i.trim().parse().ok()) {
                        later.link_styles.push((Some(i), declared.clone()));
                    }
                }
            }
            Ok(())
        }
        _ => Ok(()),
    }
}

/// Every node in `A & B[two] & C`, which is one node more often than not.
fn nodes_in(text: &str) -> Result<Vec<Token>, Error> {
    split_top(text, '&').into_iter().map(node_token).collect()
}

/// One link in a line: where it sits, how wide it is, what it says about the
/// edge, and the label written inside it, as `-- yes -->` writes one.
struct Link {
    at: usize,
    len: usize,
    directed: bool,
    two_way: bool,
    stroke: Option<&'static str>,
    text: Option<String>,
}

/// How mermaid spells a link of one stroke: pointing, joining, and around a
/// label held inside it, as `-- yes -->` and `-. maybe .->` hold one.
struct Spelling {
    stroke: Option<&'static str>,
    points: &'static str,
    joins: &'static str,
    opens: &'static str,
    closes_pointing: &'static str,
    closes_joining: &'static str,
}

/// One row per stroke [`crate::graph::STROKES`] draws, and the ordinary one.
const SPELLINGS: [Spelling; 3] = [
    Spelling {
        stroke: None,
        points: "-->",
        joins: "---",
        opens: "--",
        closes_pointing: "-->",
        closes_joining: "---",
    },
    Spelling {
        stroke: Some("dotted"),
        points: "-.->",
        joins: "-.-",
        opens: "-.",
        closes_pointing: ".->",
        closes_joining: ".-",
    },
    Spelling {
        stroke: Some("thick"),
        points: "==>",
        joins: "===",
        opens: "==",
        closes_pointing: "==>",
        closes_joining: "===",
    },
];

/// The link `to_mermaid` writes for an edge. Always the short form: a label
/// goes after it as `|label|`, which reads the same for every stroke.
pub(crate) fn write_link(directed: bool, two_way: bool, stroke: Option<&str>) -> String {
    let spelling = SPELLINGS
        .iter()
        .find(|s| s.stroke == stroke)
        .unwrap_or(&SPELLINGS[0]);
    match (directed, two_way) {
        (true, true) => format!("<{}", spelling.points),
        (true, false) => spelling.points.to_string(),
        (false, _) => spelling.joins.to_string(),
    }
}

/// Finds every link outside quotes and brackets in a line, left to right.
///
/// Each stroke in [`SPELLINGS`] points or joins, and can hold a label inside
/// the link. A `<` against the start makes a pointing link point both ways. Mermaid also writes longer versions to ask for more rank
/// separation, which our layout decides for itself — so they are refused
/// rather than read as a short link with a stray character after it.
fn links_in(line: &str) -> Result<Vec<Link>, Error> {
    let refuse = || Error::Parse(format!("unsupported link syntax: `{line}`"));
    let mut out = Vec::new();
    let mut is_quoted = false;
    let mut depth = 0usize;
    let mut resume = 0;
    for (at, c) in line.char_indices() {
        if at < resume {
            continue;
        }
        match c {
            '"' => is_quoted = !is_quoted,
            _ if is_quoted => {}
            '[' | '(' | '{' => depth += 1,
            ']' | ')' | '}' => depth = depth.saturating_sub(1),
            _ => {}
        }
        if is_quoted || depth > 0 {
            continue;
        }
        let rest = &line[at..];
        let Some(spelling) = SPELLINGS.iter().find(|s| rest.starts_with(s.opens)) else {
            continue;
        };
        let short = |len: usize, directed: bool| Link {
            at,
            len,
            directed,
            two_way: false,
            stroke: spelling.stroke,
            text: None,
        };
        let link = if rest.starts_with(spelling.points) {
            short(spelling.points.len(), true)
        } else if rest.starts_with(spelling.joins) {
            short(spelling.joins.len(), false)
        } else {
            // The label runs to the next thing shaped like this stroke's
            // closer, which then has to be one.
            let open = at + spelling.opens.len();
            let closer = &spelling.closes_joining[..2];
            let close = open + find_unquoted(&line[open..], closer).ok_or_else(refuse)?;
            let tail = &line[close..];
            let (len, directed) = if tail.starts_with(spelling.closes_pointing) {
                (spelling.closes_pointing.len(), true)
            } else if tail.starts_with(spelling.closes_joining) {
                (spelling.closes_joining.len(), false)
            } else {
                return Err(refuse());
            };
            Link {
                at,
                len: close + len - at,
                directed,
                two_way: false,
                stroke: spelling.stroke,
                text: Some(unquote(&line[open..close])),
            }
        };
        let mut link = link;
        if line[..at].ends_with('<') {
            if !link.directed {
                return Err(refuse());
            }
            link.at -= 1;
            link.len += 1;
            link.two_way = true;
        }
        let after = &line[link.at + link.len..];
        if after.starts_with(['-', '>', '.', '=']) {
            return Err(refuse());
        }
        resume = link.at + link.len;
        out.push(link);
    }
    Ok(out)
}

/// A line without the comment that ends it: `A --> B %% why`. A line that is
/// all comment is kept, since `%% id: text` is a node's detail. Only a `%%`
/// after a space, outside a string, a link's `|label|` and any bracket,
/// starts one, so a label may hold `%%`.
///
/// Mermaid reads this in a state diagram and refuses the whole flowchart for
/// it; here the statement before it is read in either.
pub(super) fn uncommented(line: &str) -> &str {
    if line.starts_with("%%") {
        return line;
    }
    // A string and a link's label are told apart: `|"…"|` is a string inside
    // a label, and counted as one thing the first quote would close both.
    let mut is_string = false;
    let mut is_label = false;
    let mut depth = 0usize;
    let mut was_space = false;
    for (at, c) in line.char_indices() {
        match c {
            '"' => is_string = !is_string,
            '|' if !is_string => is_label = !is_label,
            _ if is_string || is_label => {}
            '[' | '(' | '{' => depth += 1,
            ']' | ')' | '}' => depth = depth.saturating_sub(1),
            '%' if was_space && depth == 0 && line[at..].starts_with("%%") => {
                return line[..at].trim_end();
            }
            _ => {}
        }
        was_space = c.is_whitespace();
    }
    line
}

/// Where `pattern` first occurs in `text` outside a `"…"` string.
fn find_unquoted(text: &str, pattern: &str) -> Option<usize> {
    let mut is_quoted = false;
    for (at, c) in text.char_indices() {
        if c == '"' {
            is_quoted = !is_quoted;
        } else if !is_quoted && text[at..].starts_with(pattern) {
            return Some(at);
        }
    }
    None
}

/// `text` split at every `separator` outside a `"…"` string and outside any
/// bracket, so `a[x & y]` is one node and `a & b` is two.
fn split_top(text: &str, separator: char) -> Vec<&str> {
    let mut out = Vec::new();
    let mut is_quoted = false;
    let mut depth = 0usize;
    let mut start = 0;
    for (at, c) in text.char_indices() {
        match c {
            '"' => is_quoted = !is_quoted,
            _ if is_quoted => {}
            '[' | '(' | '{' => depth += 1,
            ']' | ')' | '}' => depth = depth.saturating_sub(1),
            _ if c == separator && depth == 0 => {
                out.push(&text[start..at]);
                start = at + c.len_utf8();
            }
            _ => {}
        }
    }
    out.push(&text[start..]);
    out
}

/// A label as written, with its quotes and mermaid's entities undone.
///
/// A quoted label in backticks is mermaid's markdown string. Its text is kept
/// as typed, `**` and all, because a drawing here is plain text and stripping
/// the markup would change what the author wrote.
fn unquote(text: &str) -> String {
    let text = text.trim();
    let Some(inner) = text.strip_prefix('"').and_then(|t| t.strip_suffix('"')) else {
        return decode(&strip_tags(text));
    };
    let inner = inner
        .strip_prefix('`')
        .and_then(|t| t.strip_suffix('`'))
        .unwrap_or(inner);
    decode(&strip_tags(inner))
}

/// Inline tags mermaid renders as formatting, which a drawing here has none
/// of: the text inside is kept and the tags go.
const INLINE_TAGS: [&str; 12] = [
    "b", "i", "u", "s", "em", "strong", "code", "small", "sub", "sup", "span", "font",
];

/// How long the tag starting `text` is, and what it reads as: a `<br>` is a
/// space, since the drawing wraps titles itself, and an inline tag is nothing.
fn tag_at(text: &str) -> Option<(usize, &'static str)> {
    let end = text.find('>')?;
    let inner = text[1..end].to_ascii_lowercase();
    // `a < b` and `x <y <z>` are comparisons, not tags.
    if !inner.starts_with(|c: char| c.is_ascii_alphabetic() || c == '/') || inner.contains('<') {
        return None;
    }
    let inner = inner.strip_suffix('/').unwrap_or(&inner).trim_end();
    let closing = inner.strip_prefix('/');
    let name = closing
        .unwrap_or(inner)
        .split(|c: char| c.is_ascii_whitespace())
        .next()?;
    if name == "br" && closing.is_none() && name.len() == inner.len() {
        return Some((end + 1, " "));
    }
    // Only an opening `span` or `font` carries attributes.
    let is_bare = name.len() == closing.unwrap_or(inner).len();
    let has_attributes = closing.is_none() && matches!(name, "span" | "font");
    (INLINE_TAGS.contains(&name) && (is_bare || has_attributes)).then_some((end + 1, ""))
}

/// The text with every tag [`tag_at`] knows taken out.
fn strip_tags(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('<') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        match tag_at(rest) {
            Some((len, said)) => {
                // A `<br>` between two spaced words is one space, not three.
                if said == " " && out.ends_with(' ') {
                    out.pop();
                }
                out.push_str(said);
                rest = &rest[len..];
                if said == " " {
                    rest = rest.trim_start_matches(' ');
                }
            }
            None => {
                out.push('<');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// Mermaid's named `#quot;`, `#lt;`, `#gt;` and `#amp;` and numeric `#35;`
/// entities, read back as characters. Anything else after a `#` is kept as
/// written.
fn decode(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('#') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let entity = rest[1..].find(';').map(|end| &rest[1..=end]);
        let char = match entity {
            Some("quot") => Some('"'),
            Some("lt") => Some('<'),
            Some("gt") => Some('>'),
            Some("amp") => Some('&'),
            Some(code) if !code.is_empty() && code.bytes().all(|b| b.is_ascii_digit()) => {
                code.parse().ok().and_then(char::from_u32)
            }
            _ => None,
        };
        match (char, entity) {
            (Some(c), Some(entity)) => {
                out.push(c);
                rest = &rest[entity.len() + 2..];
            }
            _ => {
                out.push('#');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// What a quoted label cannot hold as itself: `"` ends it, `#` would start an
/// entity, a `<` that opens a tag would be read as formatting, and a leading
/// backtick would make it a markdown string.
fn encode(text: &str) -> String {
    let text = text.replace('#', "#35;").replace('"', "#quot;");
    let mut text = text;
    while let Some(at) = text
        .match_indices('<')
        .map(|(at, _)| at)
        .find(|&at| tag_at(&text[at..]).is_some())
    {
        text.replace_range(at..=at, "#60;");
    }
    match text.strip_prefix('`') {
        Some(rest) => format!("#96;{rest}"),
        None => text,
    }
}

/// A label ready to write: as it is when that reads back unchanged, quoted
/// when it holds anything the reader would take for syntax.
fn quote(text: &str) -> String {
    let text = text.replace('\n', " ");
    const SYNTAX: [&str; 7] = ["--", "-.", "==", ":::", "@{", "%%", "#"];
    // Empty is quoted too: `a[()]` is a rectangle titled `()`, `a[("")]` an
    // untitled cylinder.
    let is_plain = !text.is_empty()
        && !text.contains(['[', ']', '(', ')', '{', '}', '|', '"', ';', '&'])
        && !SYNTAX.iter().any(|s| text.contains(s))
        && text.trim() == text
        && strip_tags(&text) == text;
    if is_plain {
        text
    } else {
        format!("\"{}\"", encode(&text))
    }
}

/// One node as a line mentions it. Everything but the id is optional, because
/// `A --> B` mentions two nodes and says nothing else about either.
struct Token {
    id: String,
    title: Option<String>,
    class: Option<String>,
    /// `None` when the mention says nothing about shape; `Some(None)` when it
    /// says the node is an ordinary rectangle.
    shape: Option<Option<String>>,
}

/// Opens a subgraph: `subgraph id`, `subgraph id [title]`, or `subgraph`
/// and a title alone, whose words make its id.
fn open_group(graph: &mut Graph, later: &mut Later, rest: &str) -> Result<(), Error> {
    let rest = rest.trim();
    let mut token = match rest.find('[') {
        // `id [title]` is `id[title]` with a space mermaid allows here.
        Some(at) => node_token(&format!("{}{}", rest[..at].trim_end(), &rest[at..]))?,
        None if !rest.contains(char::is_whitespace) => node_token(rest)?,
        None => Token {
            id: rest
                .split_whitespace()
                .map(|w| w.replace(|c: char| !c.is_alphanumeric() && c != '-', "_"))
                .collect::<Vec<_>>()
                .join("_"),
            title: Some(unquote(rest)),
            class: None,
            shape: None,
        },
    };
    // Brackets around a title say nothing about a shape here: a group has
    // none but its box.
    token.shape = None;
    let id = token.id.clone();
    declare(graph, &later.open, token);
    later.open.push(id);
    Ok(())
}

/// Adds a node, or fills in what a later mention says about one already seen.
///
/// A node mentioned while a subgraph is open sits in the innermost one, if it
/// sits in none yet: mermaid's rule, so a node declared above a subgraph and
/// linked inside it joins it. A subgraph mentioned inside itself stays put.
fn declare(graph: &mut Graph, open: &[String], token: Token) {
    let group = open.last().filter(|_| !open.contains(&token.id)).cloned();
    match graph.nodes.iter_mut().find(|n| n.id == token.id) {
        Some(node) => {
            if node.parent.is_none() {
                node.parent = group;
            }
            if let Some(title) = token.title {
                node.title = title;
            }
            if token.class.is_some() {
                node.class = token.class;
            }
            if let Some(shape) = token.shape {
                node.shape = shape;
            }
        }
        None => graph.nodes.push(Node {
            title: token.title.unwrap_or_else(|| token.id.clone()),
            id: token.id,
            detail: None,
            class: token.class,
            depends_on: Vec::new(),
            shape: token.shape.flatten(),
            paint: Default::default(),
            parent: group,
        }),
    }
}

/// Mermaid's `---` YAML frontmatter, as the source after it and the `title:`
/// it holds. The rest of it is renderer config, not graph data, and skipped.
fn frontmatter(src: &str) -> (&str, Option<String>) {
    let trimmed = src.trim_start();
    if !trimmed.starts_with("---") {
        return (src, None);
    }
    let Some(end) = trimmed[3..].find("\n---") else {
        return (src, None);
    };
    let block = &trimmed[3..3 + end];
    let title = block
        .lines()
        .find_map(|line| line.trim().strip_prefix("title:"))
        .and_then(read_title);
    (&trimmed[3..][end + 4..], title)
}

/// A frontmatter value as YAML writes one on a line: bare, `"…"` with
/// backslash escapes, or `'…'` with a quote doubled. Empty is no title.
fn read_title(value: &str) -> Option<String> {
    let value = value.trim();
    let text = if value.starts_with('"') {
        serde_json::from_str::<String>(value).ok()?
    } else if let Some(inner) = value.strip_prefix('\'').and_then(|v| v.strip_suffix('\'')) {
        inner.replace("''", "'")
    } else {
        value.to_string()
    };
    (!text.trim().is_empty()).then_some(text)
}

/// A title as a frontmatter value: bare when YAML reads it back as itself,
/// quoted when it holds anything YAML would read as syntax.
pub(crate) fn write_title(title: &str) -> String {
    let bare = title.trim() == title
        && title
            .chars()
            .all(|c| c.is_alphanumeric() || " -_.,()/?!&+".contains(c))
        && title.chars().next().is_some_and(char::is_alphanumeric);
    if bare {
        title.to_string()
    } else {
        serde_json::to_string(title).unwrap_or_default()
    }
}

/// `A`, `A[Label]`, `A["Label"]`, any delimiter shape or `A@{ … }`, each
/// optionally followed by `:::class`.
fn node_token(token: &str) -> Result<Token, Error> {
    let token = token.trim();
    let (token, class) = match find_unquoted(token, ":::") {
        Some(at) => {
            let name = token[at + 3..].trim();
            (
                token[..at].trim(),
                (!name.is_empty()).then(|| name.to_string()),
            )
        }
        None => (token, None),
    };
    if token.is_empty() {
        return Err(Error::Parse("a node with no name".into()));
    }
    if let Some(meta) = metadata(token) {
        return meta.map(|t| Token { class, ..t });
    }
    let Some(open) = token.find(['[', '(', '{']) else {
        return Ok(Token {
            id: token.to_string(),
            title: None,
            class,
            shape: None,
        });
    };
    let closer = match &token[open..=open] {
        "[" => ']',
        "(" => ')',
        _ => '}',
    };
    let close = token
        .rfind(closer)
        .ok_or_else(|| Error::Parse(format!("unclosed label in `{token}`")))?;
    let id = token[..open].trim().to_string();
    if id.is_empty() {
        return Err(Error::Parse(format!(
            "a label with no node name: `{token}`"
        )));
    }
    // The delimiters are the shape. Two characters before one, so `[(db)]`
    // is a cylinder and not a rectangle holding `(db)`.
    let fenced = &token[open..=close];
    let (shape, title) = SHAPES
        .iter()
        .find(|(o, c, _)| {
            fenced.len() > o.len() + c.len() && fenced.starts_with(o) && fenced.ends_with(c)
        })
        .map(|(o, c, shape)| (*shape, &fenced[o.len()..fenced.len() - c.len()]))
        .unwrap_or(("rect", &token[open + 1..close]));
    Ok(Token {
        id,
        title: Some(unquote(title)),
        class,
        // `rect` is how mermaid spells an ordinary node; absent says the same
        // thing without every node in every graph naming a shape.
        shape: Some((shape != "rect").then(|| shape.to_string())),
    })
}

/// Reads mermaid's metadata form, `id@{ shape: cyl, label: "Postgres" }`.
///
/// The only syntax that reaches the whole shape vocabulary — the delimiters
/// cover eight of about thirty. `shape` and `label` are read and any other key
/// is skipped: an `icon` or a `constraint` is for a renderer this is not.
fn metadata(token: &str) -> Option<Result<Token, Error>> {
    let at = find_unquoted(token, "@{")?;
    let (head, rest) = (&token[..at], &token[at + 2..]);
    let Some(body) = rest.trim_end().strip_suffix('}') else {
        return Some(Err(Error::Parse(format!("unclosed `@{{` in `{token}`"))));
    };
    let id = head.trim();
    if id.is_empty() {
        return Some(Err(Error::Parse(format!(
            "a shape with no node name: `{token}`"
        ))));
    }
    let mut shape = None;
    let mut title = None;
    for field in split_top(body, ',') {
        let Some((key, value)) = field.split_once(':') else {
            continue;
        };
        let value = unquote(value.trim().trim_matches('\''));
        match key.trim() {
            "shape" => shape = Some(value),
            "label" => title = Some(value),
            _ => {}
        }
    }
    Some(Ok(Token {
        id: id.to_string(),
        title,
        class: None,
        shape: Some(shape.filter(|s| s != "rect")),
    }))
}

/// The graph as a state diagram, if a state diagram can say all of it.
pub(crate) fn write_state(graph: &Graph) -> Option<String> {
    state::write(graph)
}

/// Writes a node declaration back out, shape and all.
///
/// The delimiter form when the shape has one, because it renders in any
/// mermaid; the metadata form otherwise, which needs mermaid 11.3 and is the
/// only way to say `hourglass`.
pub(crate) fn write_node(node: &Node, class: &str) -> String {
    let shape = node.shape.as_deref().unwrap_or("rect");
    match SHAPES.iter().find(|(_, _, name)| *name == shape) {
        Some((open, close, _)) => {
            format!("{}{open}{}{close}{class}", node.id, quote(&node.title))
        }
        None => format!(
            "{}@{{ shape: {shape}, label: \"{}\" }}{class}",
            node.id,
            encode(&node.title.replace('\n', " "))
        ),
    }
}

/// An edge label ready to write between `|`s.
pub(crate) fn write_label(label: &str) -> String {
    quote(label)
}

/// Mermaid's delimiter shapes, two characters before one, and the name each
/// one means in the vocabulary `@{ shape: }` uses.
///
/// Read in both directions: this is also the table that writes a shape back as
/// delimiters rather than metadata. `rect` is last of the one-character forms
/// so that writing finds `[` for it, and it is what anything unrecognised falls
/// back to — the right answer for a label that merely holds a bracket.
const SHAPES: [(&str, &str, &str); 8] = [
    ("[(", ")]", "cyl"),
    ("[[", "]]", "fr-rect"),
    ("{{", "}}", "hex"),
    ("([", "])", "stadium"),
    ("((", "))", "circle"),
    ("{", "}", "diam"),
    ("(", ")", "rounded"),
    ("[", "]", "rect"),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chained_edges_become_separate_edges() {
        let graph = parse("flowchart LR\nA --> B --> C").unwrap().graph;
        assert_eq!(graph.nodes.len(), 3);
        assert_eq!(graph.edges.len(), 2);
        assert_eq!(graph.edges[0].from, "A");
        assert_eq!(graph.edges[1].to, "C");
    }

    #[test]
    fn a_later_declaration_fills_in_a_title() {
        let graph = parse("flowchart LR\nA\nA --> B\nA[Label A]").unwrap().graph;
        let a = graph.nodes.iter().find(|n| n.id == "A").unwrap();
        assert_eq!(a.title, "Label A");
    }

    #[test]
    fn frontmatter_is_not_graph_data() {
        let src = "---\nconfig:\n  layout: elk\n---\nflowchart TB\nFoo[\"Foo\"] --> Bar[\"Bar\"]";
        let graph = parse(src).unwrap().graph;
        assert_eq!(graph.direction, Direction::TopToBottom);
        assert_eq!(graph.nodes[0].title, "Foo");
    }

    #[test]
    fn an_edge_label_is_kept_and_not_read_as_a_node() {
        let graph = parse("flowchart TB\nA -->|yes| B").unwrap().graph;
        assert_eq!(graph.edges[0].label.as_deref(), Some("yes"));
        assert_eq!(graph.nodes.len(), 2);
    }

    /// A line may mix the two tokens, and the direction belongs to the link
    /// rather than the line.
    #[test]
    fn a_plain_link_joins_without_pointing() {
        let graph = parse("flowchart LR\nA --- B --> C\nC ---|talks to| D")
            .unwrap()
            .graph;
        let directed: Vec<bool> = graph.edges.iter().map(|e| e.directed).collect();
        assert_eq!(directed, vec![false, true, false]);
        assert_eq!(graph.nodes.len(), 4, "`---` declares its ends like `-->`");
        assert_eq!(graph.edges[2].label.as_deref(), Some("talks to"));
    }

    /// Undirectedness is graph data, so it has to survive the text and not just
    /// the JSON.
    #[test]
    fn a_plain_link_survives_a_round_trip() {
        let before = parse("flowchart LR\nweb --- db\nweb --> cache")
            .unwrap()
            .graph;
        let after = whole(&before.to_mermaid()).expect("our own output reads whole");
        let joined = after
            .edges()
            .iter()
            .find(|e| e.to == "db")
            .unwrap()
            .directed;
        let pointed = after
            .edges()
            .iter()
            .find(|e| e.to == "cache")
            .unwrap()
            .directed;
        assert!(!joined, "`---` came back a line");
        assert!(pointed, "`-->` came back an arrow");
    }

    /// Reading a longer link as a short one would silently invent a node
    /// called `- B`.
    #[test]
    fn a_longer_link_is_left_out_rather_than_misread() {
        assert!(whole("flowchart LR\nA ----> B").is_none());
        assert!(whole("flowchart LR\nA ---- B").is_none());
        assert!(whole("flowchart LR\nA ---> B").is_none());
    }

    /// A hyphen inside a label is not a link, and scanning for it must not cut
    /// the line in a place that is not a character boundary.
    #[test]
    fn a_hyphen_in_a_label_is_not_a_link() {
        let graph = parse("flowchart LR\nA[well-known café] --> B[Ünicode]")
            .unwrap()
            .graph;
        assert_eq!(graph.edges.len(), 1);
        assert_eq!(graph.nodes[0].title, "well-known café");
        assert_eq!(graph.nodes[1].title, "Ünicode");
    }

    #[test]
    fn a_shape_is_read_and_its_delimiters_do_not_leak_into_the_label() {
        let graph = parse(
            "flowchart TB\nstep[do the thing] --> ok{valid?}\nok --> db[(index)]\ndb --> sub[[warm]]\nsub --> pill([ready])\npill --> fin(((done)))",
        )
        .unwrap()
        .graph;
        let of = |id: &str| graph.nodes.iter().find(|n| n.id == id).unwrap();
        assert_eq!(of("step").shape.as_deref(), None, "a rectangle is ordinary");
        assert_eq!(of("ok").shape.as_deref(), Some("diam"));
        assert_eq!(of("db").shape.as_deref(), Some("cyl"));
        assert_eq!(of("sub").shape.as_deref(), Some("fr-rect"));
        assert_eq!(of("pill").shape.as_deref(), Some("stadium"));
        assert_eq!(of("db").title, "index", "not `(index)`");
        assert_eq!(of("sub").title, "warm");
        assert_eq!(of("pill").title, "ready", "not `[ready]`");
    }

    /// The border is the renderer's decision, not the format's: an unknown
    /// shape is carried and drawn like any other node.
    #[test]
    fn a_shape_decides_a_border_and_an_unknown_one_draws_ordinary() {
        use crate::graph::border_of;
        use ratatui::widgets::BorderType;
        assert_eq!(border_of(Some("diam")), BorderType::Double);
        assert_eq!(border_of(Some("hexagon")), BorderType::Double);
        assert_eq!(border_of(Some("cyl")), BorderType::Thick);
        assert_eq!(border_of(Some("queue")), BorderType::Thick);
        assert_eq!(border_of(Some("dbl-circ")), BorderType::QuadrantOutside);
        assert_eq!(border_of(Some("hourglass")), BorderType::Rounded);
        assert_eq!(border_of(Some("brandShape")), BorderType::Rounded);
        assert_eq!(border_of(None), BorderType::Rounded);
        assert_eq!(
            border_of(Some("fr-rect")),
            BorderType::Rounded,
            "a subroutine drawn like a database would be a lie"
        );
    }

    #[test]
    fn the_metadata_form_is_read_and_written() {
        let graph = parse(
            "flowchart LR\nwait@{ shape: hourglass, label: \"collate\" } --> done@{ shape: dbl-circ }",
        )
        .unwrap().graph;
        let of = |id: &str| graph.nodes.iter().find(|n| n.id == id).unwrap();
        assert_eq!(of("wait").shape.as_deref(), Some("hourglass"));
        assert_eq!(of("wait").title, "collate", "the label came from the block");
        assert_eq!(of("done").shape.as_deref(), Some("dbl-circ"));
        assert_eq!(of("done").title, "done", "no label falls back to the id");

        let text = graph.to_mermaid();
        assert!(
            text.contains("shape: hourglass"),
            "a shape with no delimiters writes as metadata: {text}"
        );
        let again = whole(&text).expect("our own output reads whole");
        assert_eq!(
            again.nodes.iter().find(|n| n.id == "wait").unwrap().title,
            "collate"
        );
    }

    #[test]
    fn a_shape_survives_a_round_trip() {
        let before = parse("flowchart TB\nok{valid?} --> db[(index)]\ndb --> pill([ready])")
            .unwrap()
            .graph;
        let text = before.to_mermaid();
        assert!(text.contains("db[(index)]"), "delimiters preferred: {text}");
        let after = whole(&text).expect("our own output reads whole");
        let of = |id: &str| after.nodes.iter().find(|n| n.id == id).unwrap();
        assert_eq!(of("ok").shape.as_deref(), Some("diam"));
        assert_eq!(of("db").shape.as_deref(), Some("cyl"));
        assert_eq!(of("pill").shape.as_deref(), Some("stadium"));
        assert_eq!(of("db").title, "index");
    }

    /// Mermaid's answer to a parenthesis in a label is to quote it, and
    /// quoting has to be enough here too.
    #[test]
    fn a_parenthesis_in_a_quoted_label_is_not_a_shape() {
        let graph = parse("flowchart LR\nA[\"(optional) step\"] --> B")
            .unwrap()
            .graph;
        assert_eq!(graph.nodes[0].title, "(optional) step");
        assert_eq!(graph.nodes[0].shape, None);
    }

    /// A title is whatever someone typed into a node on the canvas, so every
    /// one has to come back from the text exactly — syntax included.
    #[test]
    fn a_title_holding_syntax_survives_a_round_trip() {
        let titles = [
            "x --> y",
            "a[b]",
            "say \"hi\"",
            "pipe | here",
            "a:::b",
            "x@{ y }",
            "(optional) {maybe}",
            "== %% #1",
        ];
        for shape in [None, Some("cyl"), Some("hourglass")] {
            let before = Graph {
                nodes: titles
                    .iter()
                    .enumerate()
                    .map(|(i, title)| Node {
                        id: format!("n{i}"),
                        title: title.to_string(),
                        detail: None,
                        class: Some("done".into()),
                        depends_on: Vec::new(),
                        shape: shape.map(str::to_string),
                        paint: Paint::new(),
                        parent: None,
                    })
                    .collect(),
                edges: vec![Edge {
                    from: "n0".into(),
                    to: "n1".into(),
                    label: Some("on | \"retry\" --> again".into()),
                    directed: true,
                    two_way: false,
                    stroke: None,
                    paint: Paint::new(),
                }],
                ..Graph::default()
            };
            let text = before.to_mermaid();
            let after = whole(&text).unwrap_or_else(|| panic!("{text}"));
            let read: Vec<&str> = after.nodes.iter().map(|n| n.title.as_str()).collect();
            assert_eq!(read, titles, "{text}");
            assert!(
                after
                    .nodes
                    .iter()
                    .all(|n| n.class.as_deref() == Some("done"))
            );
            assert_eq!(after.edges.len(), 1, "{text}");
            assert_eq!(
                after.edges[0].label.as_deref(),
                Some("on | \"retry\" --> again")
            );
        }
    }

    /// Quoting is only for titles that need it, so an ordinary graph keeps the
    /// spelling it has always had — and with it, its hash.
    #[test]
    fn an_ordinary_title_is_written_bare() {
        let graph = parse("flowchart TB\na[parse the file] --> b{valid?}")
            .unwrap()
            .graph;
        assert!(graph.to_mermaid().contains("a[parse the file]"));
        assert!(graph.to_mermaid().contains("b{valid?}"));
    }

    #[test]
    fn a_class_and_a_detail_survive_a_round_trip() {
        let before = crate::read(
            r#"{"nodes":[
                {"id":"a","title":"parse","detail":"read the source","class":"done"},
                {"id":"b","title":"layout","class":"doing","depends_on":["a"]}
            ]}"#,
        )
        .unwrap()
        .graph;

        let after = whole(&before.to_mermaid()).expect("our own output reads whole");

        let a = after.nodes.iter().find(|n| n.id == "a").unwrap();
        assert_eq!(a.class.as_deref(), Some("done"), "the class came back");
        assert_eq!(
            a.detail.as_deref(),
            Some("read the source"),
            "detail came back"
        );
        let b = after.nodes.iter().find(|n| n.id == "b").unwrap();
        assert_eq!(b.class.as_deref(), Some("doing"));
        assert_eq!(after.edges().len(), 1, "the a -> b edge survives");
    }

    /// An unknown class is carried, not dropped and not refused: the format
    /// does not decide which classes are allowed to exist.
    #[test]
    fn a_class_this_knows_nothing_about_is_kept_and_drawn_plain() {
        let graph = parse("flowchart TB\n a[one]:::brandColour --> b[two]")
            .unwrap()
            .graph;
        assert_eq!(graph.nodes[0].title, "one");
        assert_eq!(graph.nodes[0].class.as_deref(), Some("brandColour"));
        assert_eq!(crate::graph::glyph_of(Some("brandColour")), None);
        assert!(graph.to_mermaid().contains(":::brandColour"));
    }

    #[test]
    fn a_diagram_that_is_not_a_node_graph_is_refused_by_name() {
        let err = parse("sequenceDiagram\nA->B: hi").unwrap_err();
        assert!(format!("{err}").contains("sequenceDiagram"), "{err}");
    }

    /// What stands before the header is no diagram type: a comment, or the
    /// directive that sets a theme. Each cost the whole drawing.
    #[test]
    fn a_comment_or_a_directive_may_come_before_the_header() {
        let plain = whole("flowchart LR\n a --> b").unwrap();
        for before in [
            "%% the login flow",
            "%%{init: {\"theme\": \"dark\"}}%%",
            "%% one\n%%{init: {'theme':'base'}}%%",
        ] {
            let read = whole(&format!("{before}\nflowchart LR\n a --> b"));
            assert_eq!(read.as_ref(), Some(&plain), "after {before:?}");
        }
        let detailed = whole("%% a: said before the header\nflowchart LR\n a --> b").unwrap();
        assert_eq!(
            detailed.nodes[0].detail.as_deref(),
            Some("said before the header"),
            "a detail is a detail wherever its comment stands"
        );
    }

    #[test]
    fn a_whole_diagram_reads_from_its_headers_line() {
        let graph = whole("graph TD;A-->B;B-->C;").unwrap();
        assert_eq!(graph.direction, Direction::TopToBottom);
        assert_eq!((graph.nodes.len(), graph.edges.len()), (3, 2));
        assert!(whole("flowchart LR;\n a --> b").is_some());
    }

    #[test]
    fn another_layout_asked_for_is_the_same_flowchart() {
        assert_eq!(
            whole("flowchart-elk LR\n a --> b"),
            whole("flowchart LR\n a --> b")
        );
    }

    /// Mermaid refuses a flowchart for this, whole; the statement before the
    /// comment is read, and a `%%` inside a label is the label's.
    #[test]
    fn a_quoted_label_may_hold_what_would_start_a_comment() {
        let line = "a ---|\"x %%\"| b";
        assert_eq!(uncommented(line), line);
        assert_eq!(uncommented("a ---|x %% y| b %% why"), "a ---|x %% y| b");
    }

    #[test]
    fn a_comment_after_a_statement_costs_nothing() {
        let graph = whole("flowchart LR %% across\n a --> b %% first\n b --> c").unwrap();
        assert_eq!(graph.direction, Direction::LeftToRight);
        assert_eq!(graph.edges.len(), 2);
        let kept = whole("flowchart LR\n a[50 %% done] -->|x %% y| b[\"q %% r\"]").unwrap();
        assert_eq!(kept.nodes[0].title, "50 %% done");
        assert_eq!(kept.nodes[1].title, "q %% r");
        assert_eq!(kept.edges[0].label.as_deref(), Some("x %% y"));
    }

    /// Mermaid draws a node in every class it is given. One class is kept,
    /// the last, and the colours of the others are the node's own.
    #[test]
    fn a_node_given_two_classes_is_drawn_in_both() {
        let source = "flowchart LR\n a:::good --> b\n class a warn\n classDef good fill:#efe,color:#060\n classDef warn stroke:#f00";
        let graph = whole(source).unwrap();
        let a = &graph.nodes[0];
        assert_eq!(a.class.as_deref(), Some("warn"));
        let painted = graph.paint_of(a);
        for (name, value) in [("fill", "#efe"), ("color", "#060"), ("stroke", "#f00")] {
            assert_eq!(painted.get(name).map(String::as_str), Some(value), "{name}");
        }
        assert_eq!(
            whole(&graph.to_mermaid()).as_ref(),
            Some(&graph),
            "and comes back"
        );
        let once = whole("flowchart LR\n a:::good\n classDef good fill:#efe").unwrap();
        assert!(once.nodes[0].paint.is_empty(), "one class is only named");
    }

    /// `stroke-dasharray` is how mermaid is asked for dashes, on a node's
    /// `style` or in a class. Only single-line borders have a dashed form.
    #[test]
    fn a_node_asked_for_in_dashes_has_a_dashed_border() {
        use crate::graph::Look;
        use ratatui::widgets::BorderType;
        let source = "flowchart LR\n a --> b[(store)] --> c{ask} --> d\n style a stroke-dasharray: 5 5\n class b,c,d dash\n classDef dash stroke-dasharray:3\n style d stroke-dasharray:none";
        let graph = whole(source).unwrap();
        let flow = graph.to_flow(&Look::default()).unwrap();
        let border = |id: &str| flow.node(id).unwrap().content.border_type;
        assert_eq!(border("a"), BorderType::LightTripleDashed);
        assert_eq!(border("b"), BorderType::HeavyTripleDashed);
        assert_eq!(
            border("c"),
            BorderType::Double,
            "a doubled line has no dashes"
        );
        assert_eq!(border("d"), BorderType::Rounded, "`none` is a solid line");

        // Its corners are round, as its neighbours' are, and its sides dashed.
        let drawn = crate::render::natural_within(&graph, &Look::default(), None).unwrap();
        let text = crate::render::text::emit(&drawn.1);
        assert!(text.contains("╭┄╮") && text.contains("╰┄╯"), "{text}");
        assert!(!text.contains('┌') && !text.contains('┘'), "{text}");
    }

    #[test]
    fn a_statement_ends_at_a_semicolon_and_a_fan_at_an_ampersand() {
        let graph = parse("flowchart TB\na --> b & c;\nb --> d; c --> d\nx[one & two]")
            .unwrap()
            .graph;
        let ids: Vec<&str> = graph.nodes.iter().map(|n| n.id.as_str()).collect();
        assert_eq!(ids, ["a", "b", "c", "d", "x"]);
        assert_eq!(
            graph.nodes[4].title, "one & two",
            "an ampersand in a label is text"
        );
        let edges: Vec<(&str, &str)> = graph
            .edges
            .iter()
            .map(|e| (e.from.as_str(), e.to.as_str()))
            .collect();
        assert_eq!(edges, [("a", "b"), ("a", "c"), ("b", "d"), ("c", "d")]);

        let both = parse("flowchart TB\na & b -->|go| c & d").unwrap().graph;
        assert_eq!(
            both.edges.len(),
            4,
            "every node on one side to every one on the other"
        );
        assert!(both.edges.iter().all(|e| e.label.as_deref() == Some("go")));
    }

    #[test]
    fn presentation_is_skipped_and_a_class_statement_is_read() {
        let graph = parse(
            "flowchart TB\n\
             classDef done fill:#f00\n\
             class a,b done\n\
             a --> b\n\
             style a fill:#fff\n\
             linkStyle 0 stroke:red\n\
             click a href \"https://example.com\"",
        )
        .unwrap()
        .graph;
        assert_eq!(graph.nodes.len(), 2, "no statement became a node");
        assert!(
            graph
                .nodes
                .iter()
                .all(|n| n.class.as_deref() == Some("done"))
        );
    }

    #[test]
    fn a_keyword_alone_is_a_node() {
        let graph = parse("flowchart TB\nstyle --> class").unwrap().graph;
        assert_eq!(graph.edges.len(), 1);
        assert_eq!(graph.nodes[0].id, "style");
    }

    #[test]
    fn a_subgraph_is_a_group_holding_what_is_first_mentioned_inside_it() {
        let src = "flowchart LR
  ci[CI]
  subgraph build [Build stage]
    direction TB
    lint --> test
    subgraph pkg
      bundle
    end
  end
  subgraph Deploy it
    stage --> prod
    ci
  end
  test --> stage
  build --> Deploy_it";
        let graph = parse(src).unwrap().graph;
        let node = |id: &str| graph.nodes.iter().find(|n| n.id == id).unwrap();
        let sits = |id: &str| node(id).parent.as_deref();
        assert_eq!(sits("build"), None);
        assert_eq!(sits("lint"), Some("build"));
        assert_eq!(
            sits("pkg"),
            Some("build"),
            "a subgraph inside one sits in it"
        );
        assert_eq!(sits("bundle"), Some("pkg"));
        assert_eq!(
            sits("ci"),
            Some("Deploy_it"),
            "declared above, mentioned inside: joins it"
        );
        assert_eq!(sits("prod"), Some("Deploy_it"));
        assert_eq!(node("build").title, "Build stage");
        assert_eq!(node("pkg").title, "pkg");
        assert_eq!(node("Deploy_it").title, "Deploy it");
        assert_eq!(
            node("build").shape,
            None,
            "a group's brackets are its title's"
        );
        assert!(
            graph
                .edges
                .iter()
                .any(|e| e.from == "build" && e.to == "Deploy_it"),
            "a link to a group is an edge"
        );
        assert_eq!(
            graph.direction,
            Direction::LeftToRight,
            "a subgraph's own is not read"
        );
        assert!(
            !graph.nodes.iter().any(|n| n.id == "end"),
            "`end` closes; it is no node"
        );
    }

    #[test]
    fn a_subgraph_left_open_or_an_end_closing_nothing_is_not_read_whole() {
        for src in [
            "flowchart TB\nsubgraph X\na --> b",
            "flowchart TB\na --> b\nend",
            "flowchart TB\nsubgraph\nend",
        ] {
            assert!(whole(src).is_none(), "{src}");
        }
    }

    #[test]
    fn an_id_mermaid_cannot_carry_is_refused() {
        let err = crate::read(r#"{"nodes":[{"id":"a b","title":"x"}]}"#).unwrap_err();
        assert!(format!("{err}").contains("`a b`"), "{err}");
        assert!(crate::read(r#"{"nodes":[{"id":"a","title":"x","class":"two words"}]}"#).is_err());
        assert!(crate::read(r#"{"nodes":[{"id":"step-2_b","title":"x"}]}"#).is_ok());
    }

    #[test]
    fn mermaid_entities_are_read_as_characters() {
        let graph = parse("flowchart TB\na[\"#35;1 #quot;q#quot; #x; 5#\"]")
            .unwrap()
            .graph;
        assert_eq!(graph.nodes[0].title, "#1 \"q\" #x; 5#");
    }

    #[test]
    fn a_label_can_sit_inside_its_link() {
        let graph = parse(
            "flowchart TB\n\
             ok{ready?} -- yes --> go\n\
             ok -- \"not | yet\" --- wait\n\
             a[x -- y] --> b",
        )
        .unwrap()
        .graph;
        let edges: Vec<_> = graph
            .edges
            .iter()
            .map(|e| {
                (
                    e.from.as_str(),
                    e.to.as_str(),
                    e.label.as_deref(),
                    e.directed,
                )
            })
            .collect();
        assert_eq!(
            edges,
            [
                ("ok", "go", Some("yes"), true),
                ("ok", "wait", Some("not | yet"), false),
                ("a", "b", None, true),
            ]
        );
        assert_eq!(
            graph.nodes[3].title, "x -- y",
            "a link inside a label is text"
        );
        assert!(
            graph.to_mermaid().contains("ok -->|yes| go"),
            "written the one way"
        );
    }

    #[test]
    fn a_link_label_left_open_is_left_out() {
        for src in ["flowchart TB\na -- yes b", "flowchart TB\na -- yes --x b"] {
            assert!(whole(src).is_none(), "{src}");
        }
    }

    #[test]
    fn a_markdown_string_is_read_as_its_text() {
        let graph = parse("flowchart TB\na[\"`**Bold** step`\"] -->|\"`why`\"| b[`ticks`]")
            .unwrap()
            .graph;
        assert_eq!(graph.nodes[0].title, "**Bold** step");
        assert_eq!(graph.edges[0].label.as_deref(), Some("why"));
        assert_eq!(
            graph.nodes[1].title, "`ticks`",
            "only a quoted one is markdown"
        );
    }

    #[test]
    fn a_dotted_or_thick_link_keeps_its_stroke() {
        let graph = parse(
            "flowchart TB\n\
             a -.-> b -.- c\n\
             c ==> d === e\n\
             a -. maybe .-> d\n\
             b == must ==> e\n\
             c -. joined .- e",
        )
        .unwrap()
        .graph;
        let edges: Vec<_> = graph
            .edges
            .iter()
            .map(|e| (e.stroke.as_deref(), e.directed, e.label.as_deref()))
            .collect();
        assert_eq!(
            edges,
            [
                (Some("dotted"), true, None),
                (Some("dotted"), false, None),
                (Some("thick"), true, None),
                (Some("thick"), false, None),
                (Some("dotted"), true, Some("maybe")),
                (Some("thick"), true, Some("must")),
                (Some("dotted"), false, Some("joined")),
            ]
        );
        let text = graph.to_mermaid();
        assert!(text.contains("a -.->|maybe| d"), "{text}");
        assert!(text.contains("b ==>|must| e"), "{text}");
    }

    #[test]
    fn a_longer_link_of_any_stroke_is_left_out() {
        for link in ["---->", "-..->", "====>", "-.-.", "==="] {
            let src = format!("flowchart TB\na {link}> b");
            assert!(whole(&src).is_none(), "{src}");
        }
    }

    #[test]
    fn a_tag_in_a_label_reads_as_mermaid_draws_it() {
        let graph = parse(
            "flowchart TB\n\
             a[\"<b>Parser</b><br/>reads <i>mermaid</i>\"] -->|on <br> ok| b[x <BR /> y]\n\
             c[\"a < b <x> <span class='k'>c</span>\"]",
        )
        .unwrap()
        .graph;
        let titles: Vec<_> = graph.nodes.iter().map(|n| n.title.as_str()).collect();
        assert_eq!(titles, ["Parser reads mermaid", "x y", "a < b <x> c"]);
        assert_eq!(graph.edges[0].label.as_deref(), Some("on ok"));

        // A title that means the tag literally is written so it reads back.
        let mut typed = graph.clone();
        typed.nodes[0].title = "use <br> here".into();
        let text = typed.to_mermaid();
        assert!(text.contains("#60;br>"), "{text}");
        assert_eq!(parse(&text).unwrap().graph.nodes[0].title, "use <br> here");
    }

    #[test]
    fn a_link_points_both_ways_in_every_stroke() {
        let graph = parse(
            "flowchart TB\n\
             L3 <--> renderer\n\
             a<-.->b\n\
             b <==> c\n\
             c <-- calls --> a",
        )
        .unwrap()
        .graph;
        let edges: Vec<_> = graph
            .edges
            .iter()
            .map(|e| (e.from.as_str(), e.two_way, e.stroke.as_deref()))
            .collect();
        assert_eq!(
            edges,
            [
                ("L3", true, None),
                ("a", true, Some("dotted")),
                ("b", true, Some("thick")),
                ("c", true, None),
            ]
        );
        let text = graph.to_mermaid();
        assert!(text.contains("c <-->|calls| a"), "{text}");

        for joining in ["a <--- b", "a <-.- b", "a <=== b"] {
            let src = format!("flowchart TB\n{joining}");
            assert!(whole(&src).is_none(), "{src}");
        }
        let json = r#"{"nodes":[{"id":"a","title":"a"},{"id":"b","title":"b"}],
                       "edges":[{"from":"a","to":"b","directed":false,"two_way":true}]}"#;
        assert!(crate::read(json).is_err());
    }

    #[test]
    fn a_stroke_mermaid_cannot_spell_is_refused() {
        let json = r#"{"nodes":[{"id":"a","title":"a"},{"id":"b","title":"b"}],
                       "edges":[{"from":"a","to":"b","stroke":"wavy"}]}"#;
        let err = crate::read(json).unwrap_err();
        assert!(format!("{err}").contains("`wavy`"), "{err}");
    }

    #[test]
    fn end_is_never_a_node() {
        let err = parse("flowchart TB\nend --> b").unwrap_err();
        assert!(format!("{err}").contains("`end`"), "{err}");
        assert!(crate::read(r#"{"nodes":[{"id":"end","title":"x"}]}"#).is_err());
        assert!(
            whole("flowchart TB\nEnd --> b").is_some(),
            "only the keyword's spelling"
        );
    }

    #[test]
    fn a_statement_it_cannot_read_costs_only_itself() {
        let read =
            parse("flowchart LR\na[one] --> b[two]\nb --o c\nc ----> d\nb --> e[three]").unwrap();
        let ids: Vec<&str> = read.graph.nodes.iter().map(|n| n.id.as_str()).collect();
        assert_eq!(ids, ["a", "b", "e"]);
        assert_eq!(read.graph.edges.len(), 2);
        assert_eq!(read.left.len(), 2, "{:?}", read.left);
        assert!(read.left[0].contains("b --o c"), "{:?}", read.left);
        assert!(read.left[1].contains("c ----> d"), "{:?}", read.left);
    }

    #[test]
    fn a_statement_left_out_leaves_nothing_of_itself_behind() {
        // Fails at its last node, after the first two and their link were read.
        let read = parse("flowchart TB\nx --> y\na --> b[fine] --> c[open").unwrap();
        let ids: Vec<&str> = read.graph.nodes.iter().map(|n| n.id.as_str()).collect();
        assert_eq!(ids, ["x", "y"]);
        assert_eq!(read.graph.edges.len(), 1);
        assert_eq!(read.left.len(), 1);
    }

    #[test]
    fn a_name_the_format_cannot_carry_costs_its_statement() {
        for src in [
            "flowchart TB\na --> b\nb:::two.words --> c",
            "flowchart TB\na --> b\nclass a two.words",
        ] {
            let read = parse(src).unwrap();
            assert_eq!(read.graph.edges.len(), 1, "{src}");
            assert!(read.graph.nodes.iter().all(|n| n.class.is_none()), "{src}");
            assert!(read.left[0].contains("two.words"), "{src}: {:?}", read.left);
        }
    }

    #[test]
    fn an_unknown_direction_is_drawn_top_to_bottom_and_said() {
        let read = parse("flowchart XY\na --> b").unwrap();
        assert_eq!(read.graph.direction, crate::graph::Direction::TopToBottom);
        assert!(read.left[0].contains("`XY`"), "{:?}", read.left);
    }

    #[test]
    fn a_subgraph_left_open_closes_where_the_source_ends_and_says_so() {
        let read = parse("flowchart TB\nsubgraph X\na --> b").unwrap();
        let held = read
            .graph
            .nodes
            .iter()
            .filter(|n| n.parent.as_deref() == Some("X"));
        assert_eq!(held.count(), 2);
        assert!(read.left[0].contains("`X`"), "{:?}", read.left);

        let read = parse("flowchart TB\na --> b\nend").unwrap();
        assert_eq!(read.graph.nodes.len(), 2);
        assert_eq!(read.left.len(), 1);
    }

    #[test]
    fn nothing_left_to_draw_is_refused_with_the_first_reason() {
        let err = parse("flowchart TB\nA ----> B\nC --o D").unwrap_err();
        let err = err.to_string();
        assert!(err.starts_with("nothing to draw"), "{err}");
        assert!(err.contains("A ----> B"), "{err}");
    }

    mod round_trip {
        use super::*;
        use crate::graph::Direction;
        use proptest::prelude::*;

        fn name() -> impl Strategy<Value = String> {
            "[a-zA-Z0-9_]{1,3}(-[a-zA-Z0-9_]{1,3})?".prop_filter("a keyword", |n| n != "end")
        }

        fn label() -> impl Strategy<Value = String> {
            prop_oneof![
                "[^\n]{0,12}",
                // Shaped like the syntax the reader treats specially.
                "`[^\n]{0,6}`",
                "`[^\n]{0,4}[\\[|\"#][^\n]{0,4}`",
                "[a-z ]{0,4}</?(b|br|i|span|x) ?/?>[a-z <]{0,4}",
            ]
        }

        fn shape() -> impl Strategy<Value = Option<String>> {
            let named = SHAPES
                .iter()
                .map(|(_, _, s)| s.to_string())
                .collect::<Vec<_>>();
            prop_oneof![
                Just(None),
                proptest::sample::select(named).prop_map(Some),
                name().prop_map(Some),
            ]
            .prop_map(|s| s.filter(|s| s != "rect"))
        }

        fn paint() -> impl Strategy<Value = Paint> {
            let name = proptest::sample::select(vec!["fill", "stroke", "color", "stroke-width"]);
            let value = prop_oneof![
                "#[0-9a-f]{3}",
                "[a-z]{3,8}",
                "rgb\\([0-9]{1,3}, ?[0-9]{1,3}, ?[0-9]{1,3}\\)",
            ];
            proptest::collection::btree_map(name.prop_map(str::to_string), value, 0..3)
        }

        fn graph() -> impl Strategy<Value = Graph> {
            let ids = proptest::collection::btree_set(name(), 1..6);
            let direction = proptest::sample::select(vec![
                Direction::TopToBottom,
                Direction::BottomToTop,
                Direction::LeftToRight,
                Direction::RightToLeft,
            ]);
            (ids, direction).prop_flat_map(|(ids, direction)| {
                let ids: Vec<String> = ids.into_iter().collect();
                let n = ids.len();
                let node = (
                    label(),
                    proptest::option::of("[^\n]{1,12}".prop_filter("trimmed", |d| d.trim() == d)),
                    proptest::option::of(name()),
                    shape(),
                    proptest::collection::vec(0..n, 0..2),
                    paint(),
                    // A group, kept only when it comes earlier, so no node
                    // holds itself.
                    proptest::option::weighted(0.4, 0..n),
                );
                let stroke = proptest::sample::select(vec![None, Some("dotted"), Some("thick")]);
                let edge = (
                    0..n,
                    0..n,
                    proptest::option::of(label()),
                    any::<bool>(),
                    any::<bool>(),
                    stroke,
                    paint(),
                );
                let classes = proptest::collection::btree_map(
                    name(),
                    paint().prop_filter("declares something", |p| !p.is_empty()),
                    0..3,
                );
                // Any one line a person might type, YAML's syntax included.
                let title =
                    proptest::option::of("[^\n]{1,16}".prop_filter("one visible line", |t| {
                        !t.trim().is_empty() && !t.chars().any(char::is_control)
                    }));
                (
                    proptest::collection::vec(node, n),
                    proptest::collection::vec(edge, 0..8),
                    classes,
                    title,
                )
                    .prop_map(move |(nodes, edges, classes, title)| {
                        let parents: Vec<Option<usize>> = nodes
                            .iter()
                            .enumerate()
                            .map(|(i, node)| node.6.filter(|p| *p < i))
                            .collect();
                        let nodes = ids
                            .iter()
                            .zip(nodes)
                            .enumerate()
                            .map(
                                |(i, (id, (title, detail, class, shape, deps, paint, _)))| Node {
                                    paint,
                                    id: id.clone(),
                                    title,
                                    detail,
                                    class,
                                    // A group has no shape but its box.
                                    shape: shape.filter(|_| !parents.contains(&Some(i))),
                                    depends_on: deps.into_iter().map(|i| ids[i].clone()).collect(),
                                    parent: parents[i].map(|p| ids[p].clone()),
                                },
                            )
                            .collect();
                        Graph {
                            diagram: Default::default(),
                            classes,
                            direction,
                            title,
                            nodes,
                            edges: edges
                                .into_iter()
                                .map(|(from, to, label, directed, two_way, stroke, paint)| Edge {
                                    paint,
                                    from: ids[from].clone(),
                                    to: ids[to].clone(),
                                    label,
                                    directed,
                                    two_way: two_way && directed,
                                    stroke: stroke.map(str::to_string),
                                })
                                .collect(),
                        }
                    })
            })
        }

        /// A graph a state diagram can say: plain directed transitions, a
        /// choice or a fork for a shape, and a `[*]` before some of them.
        fn state_graph() -> impl Strategy<Value = Graph> {
            let starts = proptest::collection::vec(any::<bool>(), 8);
            (graph(), starts).prop_map(|(mut graph, starts)| {
                graph.diagram = crate::graph::Diagram::State;
                graph.edges = graph.edges();
                for node in &mut graph.nodes {
                    node.depends_on.clear();
                    let shape = node.shape.take();
                    node.shape =
                        shape.map(|s| if s.len() % 2 == 0 { "diam" } else { "fork" }.into());
                }
                for (edge, is_start) in graph.edges.iter_mut().zip(starts) {
                    edge.directed = true;
                    edge.two_way = false;
                    edge.stroke = None;
                    edge.paint.clear();
                    let label = edge.label.take().map(|l| l.trim().to_string());
                    edge.label = label.filter(|l| !l.is_empty());
                    if !is_start {
                        continue;
                    }
                    let scope = graph.nodes.iter().find(|n| n.id == edge.to);
                    let scope = scope.and_then(|n| n.parent.clone());
                    edge.from = format!("{}_start", scope.as_deref().unwrap_or("root"));
                    if graph.nodes.iter().all(|n| n.id != edge.from) {
                        graph.nodes.push(Node {
                            id: edge.from.clone(),
                            title: "●".into(),
                            detail: None,
                            class: None,
                            depends_on: Vec::new(),
                            shape: Some("start".into()),
                            paint: Default::default(),
                            parent: scope,
                        });
                    }
                }
                // A state given a start has become a composite, which has no
                // shape but its box.
                let groups: Vec<String> = graph
                    .nodes
                    .iter()
                    .filter_map(|n| n.parent.clone())
                    .collect();
                for node in graph.nodes.iter_mut().filter(|n| groups.contains(&n.id)) {
                    node.shape = None;
                }
                // Two edges made alike above are one.
                graph.edges = graph.edges();
                graph
            })
        }

        proptest! {
            /// Convention 4 for a state diagram: it is written as one, what
            /// is written reads back whole as the same text, which the hash
            /// rests on, and as the same states and transitions.
            #[test]
            fn a_state_diagram_goes_out_and_comes_back(graph in state_graph()) {
                let text = graph.to_mermaid();
                prop_assert!(text.contains("stateDiagram-v2\n"), "{}", text);
                let read = parse(&text).map_err(|e| TestCaseError::fail(format!("{e}\n{text}")))?;
                prop_assert!(read.left.is_empty(), "left out {:?}\n{}", read.left, text);
                let read = read.graph;
                prop_assert_eq!(&read.to_mermaid(), &text);
                // A `[*]` is a node where its first transition is written.
                let sorted = |graph: &Graph| {
                    let mut graph = graph.clone();
                    graph.nodes.sort_by(|a, b| a.id.cmp(&b.id));
                    graph.edges.sort_by_key(|e| format!("{e:?}"));
                    graph
                };
                prop_assert_eq!(sorted(&read), sorted(&graph), "{}", text);
            }

            /// Convention 4, as a property: what `to_mermaid` writes, `parse`
            /// reads back as the same graph, prerequisites folded into edges.
            #[test]
            fn what_goes_out_comes_back(graph in graph()) {
                let text = graph.to_mermaid();
                let read = parse(&text).map_err(|e| TestCaseError::fail(format!("{e}\n{text}")))?;
                prop_assert!(read.left.is_empty(), "left out {:?}\n{}", read.left, text);
                let read = read.graph;
                let mut expected = graph.clone();
                expected.edges = graph.edges();
                // Groups come back in the order they are written in.
                expected.nodes = graph.nesting().into_iter().map(|(n, _)| n.clone()).collect();
                for node in &mut expected.nodes {
                    node.depends_on.clear();
                }
                prop_assert_eq!(read, expected, "{}", text);
            }

            /// A change line is a history row once a compaction takes the
            /// graphs it compares, so it has to say something whenever there
            /// is something: it reads unchanged exactly when the hash is the
            /// same.
            #[test]
            fn a_change_line_is_silent_only_for_the_same_graph(
                was in graph(),
                other in graph(),
                pick in proptest::collection::vec(0..13usize, 1..3),
            ) {
                let mut now = was.clone();
                let n = now.nodes.len();
                for (i, what) in pick.into_iter().enumerate() {
                    let theirs = &other.nodes[i % other.nodes.len()];
                    let first = now.nodes[0].id.clone();
                    let node = &mut now.nodes[i % n];
                    match what {
                        9 => node.parent = None,
                        // Into the first node's group, which no node can be
                        // its own way into.
                        10 if i % n > 0 => node.parent = Some(first),
                        11 => {
                            now.edges.pop();
                        }
                        12 => now.title = other.title.clone(),
                        0 => node.title = theirs.title.clone(),
                        1 => node.detail = theirs.detail.clone(),
                        2 => node.class = theirs.class.clone(),
                        3 => node.shape = theirs.shape.clone(),
                        4 => node.paint = theirs.paint.clone(),
                        5 => now.direction = other.direction,
                        6 => now.classes = other.classes.clone(),
                        7 => {
                            for (edge, theirs) in now.edges.iter_mut().zip(&other.edges) {
                                edge.label = theirs.label.clone();
                                edge.directed = theirs.directed;
                                edge.two_way = theirs.two_way && theirs.directed;
                                edge.stroke = theirs.stroke.clone();
                                edge.paint = theirs.paint.clone();
                            }
                        }
                        _ => now.nodes.reverse(),
                    }
                }
                let line = now.changes_since(&was);
                prop_assert_eq!(
                    line == crate::graph::UNCHANGED,
                    now.hash_of() == was.hash_of(),
                    "{}\n---\n{}\n---\n{}", line, was.to_mermaid(), now.to_mermaid()
                );
            }
        }
    }
}
