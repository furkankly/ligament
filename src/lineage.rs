//! The history of the graphs in a conversation, written into it as each
//! message is stored.
//!
//! The words are git's, mapped once:
//!
//! - a **version** is a commit: one graph as a fence draws it;
//! - its **hash** (`hash=g3d5e2b`) is the commit hash: computed from the
//!   graph, naming that version and no other;
//! - its **parent** (`parent=`) is the version edited to get it;
//! - a **first version** is a root commit: a graph drawn from scratch, with
//!   no parent;
//! - an **end** is a version nothing was built on yet, as a branch tip is;
//! - a version's **history** is it and its parents, back to its first version.
//!
//! There are no branch names: a version points at its parent, and that is the
//! whole of lineage. Continuing a graph, going back to an older version and
//! starting a variant are one act, writing the hash of the version edited as
//! `parent=`. The model copies that hash from the version it can see; it never
//! types a version's own hash. [`freeze`] writes each version's hash when a
//! reply is stored, outside the body the hash is computed from, and keeps a
//! `parent=` only if it is the hash of a version in the conversation, so the
//! transcript holds every parent exactly and nothing is looked up again.
//!
//! Which graphs count as versions: what the model wrote, and anything else
//! only by a `hash=` its body still hashes to, which is what passed through
//! here or through the mod (a canvas commit, a carried version). That keeps
//! out graphs the conversation merely quotes: a compaction's summary retelling
//! one, instructions, a pasted document.
//!
//! [`carry`] writes what a compaction keeps: the history as rows, and for each
//! end that version, its parent and its first version, drawn.

use std::collections::{HashMap, HashSet};
use std::ops::Range;

use serde::{Deserialize, Serialize};

use crate::fence::{attribute, fences, is_hash};
use crate::graph::cut;

/// The hash of a fence's body, or nothing when the body does not read as a
/// graph: a fence that draws nothing is no version.
fn hash_of(body: &str) -> Option<String> {
    crate::read(body).ok().map(|parsed| parsed.graph.hash_of())
}

/// Every version in the conversation.
#[derive(Default)]
struct Seen {
    known: HashSet<String>,
}

impl Seen {
    /// Whether a `parent=` value is the hash of a version here.
    fn holds(&self, spec: &str) -> bool {
        is_hash(spec) && self.known.contains(spec)
    }

    /// Reads one message's versions: each graph the model wrote, or whose
    /// `hash=` its body still answers to.
    fn read(&mut self, said: &Said) {
        let text = &said.text;
        for fence in fences(text) {
            let info = &text[fence.info.clone()];
            let Some(graph) = hash_of(fence.body) else {
                continue;
            };
            let vouched = attribute(info, "hash").is_some_and(|(r, _)| r == graph);
            if said.model || vouched {
                self.known.insert(graph);
            }
        }
    }
}

/// One message of the conversation, and whether the model wrote it.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Said {
    pub text: String,
    /// A reply or a plan. Anything else counts only by a `hash=` its body still
    /// hashes to.
    #[serde(default)]
    pub model: bool,
}

/// What [`freeze`] takes: the conversation so far, oldest first, and the
/// message being stored, which the model wrote.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Request {
    pub history: Vec<Said>,
    pub text: String,
    /// The conversation could not be read: each `parent=` is kept as written,
    /// since nothing here can say it is false.
    #[serde(default)]
    pub unchecked: bool,
}

/// One version in the stored message, and the parent written into it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Link {
    #[serde(rename = "hash")]
    pub graph: String,
    /// The parent, as a hash; absent for a first version.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parent: Option<String>,
    /// The other parents of a merge, after the one it was built on.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub merged: Vec<String>,
    /// What was taken out of `parent=`, as written: each word that is not the
    /// hash of a version in the conversation, joined by `,`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unresolved: Option<String>,
}

/// The message as it is stored, and what was decided about each version in it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Frozen {
    pub text: String,
    pub links: Vec<Link>,
}

/// Writes each version's hash into its fence, and keeps its parents if true.
///
/// `parent=` holds one hash, or for a merge several, joined by `,`, the one
/// built on first. Each that is not the hash of a version in the conversation,
/// a hash of nothing or any other word, is taken out and reported in
/// `unresolved`: a parent that points at nothing is false, and the model reads
/// it back as a fact. A version left with none is a first version, rather than
/// a guessed child.
///
/// Only the info string changes, and only by its `hash=` and `parent=` words, so
/// everything else in the message is stored as the model wrote it.
pub fn freeze(request: &Request) -> Frozen {
    let mut seen = Seen::default();
    for said in &request.history {
        seen.read(said);
    }
    let text = &request.text;
    let mut edits: Vec<(Range<usize>, String)> = Vec::new();
    let mut links = Vec::new();
    for fence in fences(text) {
        let Some(graph) = hash_of(fence.body) else {
            continue;
        };
        let info = &text[fence.info.clone()];
        let mut written = info.to_string();
        set(&mut written, "hash", &graph);
        let mut link = Link {
            graph: graph.clone(),
            parent: None,
            merged: Vec::new(),
            unresolved: None,
        };
        if let Some((spec, _)) = attribute(info, "parent") {
            let mut kept: Vec<&str> = Vec::new();
            let mut dropped: Vec<&str> = Vec::new();
            for word in spec.split(',').filter(|w| !w.is_empty()) {
                // Its own hash is no parent: the graph drawn again.
                if word == graph || kept.contains(&word) {
                    continue;
                }
                if seen.holds(word) || (request.unchecked && is_hash(word)) {
                    kept.push(word);
                } else {
                    dropped.push(word);
                }
            }
            if !dropped.is_empty() {
                link.unresolved = Some(dropped.join(","));
                match kept.is_empty() {
                    true => unset(&mut written, "parent"),
                    false => set(&mut written, "parent", &kept.join(",")),
                }
            }
            if let Some((first, rest)) = kept.split_first() {
                link.parent = Some(first.to_string());
                link.merged = rest.iter().map(|w| w.to_string()).collect();
            }
        }
        seen.known.insert(graph);
        if written != info {
            edits.push((fence.info.clone(), written));
        }
        links.push(link);
    }
    let mut out = text.clone();
    for (range, with) in edits.into_iter().rev() {
        out.replace_range(range, &with);
    }
    Frozen { text: out, links }
}

/// A message someone else wrote, with each `hash=` it carries made true.
///
/// For a prompt: the canvas fills one with a fence carrying its graph's hash,
/// and a person may change the graph by hand before sending. Left alone, the
/// fence would state a hash its graph no longer has, which the model reads as a
/// fact. So a `hash=` that does not match is corrected, and one on a fence that
/// no longer reads as a graph is taken out. A fence with no `hash=` is left as
/// the person wrote it.
///
/// The canvas also writes a line above the fence, `graph <hash> — <changes>`,
/// and the host passes it as `filled`, because only the host knows which line
/// it wrote. A line that is still exactly that one, naming a hash just
/// corrected, takes the true hash and says the list of changes is not the whole
/// of them, so the model reads the fence for the rest. A line the person
/// changed at all is theirs, and stays as they left it, as does every other.
pub fn mend(text: &str, filled: Option<&str>) -> String {
    let found = fences(text);
    let mut edits: Vec<(Range<usize>, String)> = Vec::new();
    let mut corrected: Vec<(String, Option<String>)> = Vec::new();
    for fence in &found {
        let info = &text[fence.info.clone()];
        let mut written = info.to_string();
        if let Some((was, _)) = attribute(info, "hash") {
            let graph = hash_of(fence.body);
            if graph.as_deref() != Some(was) {
                match &graph {
                    Some(graph) => set(&mut written, "hash", graph),
                    None => unset(&mut written, "hash"),
                }
                corrected.push((was.to_string(), graph));
            }
        }
        if written != info {
            edits.push((fence.info.clone(), written));
        }
    }
    let mut start = 0;
    for line in text.split_inclusive('\n') {
        let at = start;
        start += line.len();
        if found.iter().any(|f| f.span.contains(&at)) {
            continue;
        }
        let content = line.trim_end_matches(['\n', '\r']);
        if Some(content) != filled {
            continue;
        }
        for (was, now) in &corrected {
            let Some(rest) = content.strip_prefix(&format!("graph {was}")) else {
                continue;
            };
            if !(rest.is_empty() || rest.starts_with(' ')) {
                continue;
            }
            let head = match now {
                Some(now) => format!("graph {now}"),
                None => "graph".to_string(),
            };
            let note = match now {
                Some(_) => ", then edited by hand",
                None => ", then edited by hand until it no longer reads as a graph",
            };
            edits.push((at..at + content.len(), format!("{head}{rest}{note}")));
            break;
        }
    }
    edits.sort_by_key(|(range, _)| range.start);
    let mut out = text.to_string();
    for (range, with) in edits.into_iter().rev() {
        out.replace_range(range, &with);
    }
    out
}

/// What a carry hands back: the message to put after a compaction's summary,
/// empty when there is nothing to carry, and the newest versions of the
/// branches that went in and of those left out for room, by hash, oldest
/// first.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Carried {
    pub text: String,
    pub carried: Vec<String>,
    pub dropped: Vec<String>,
}

/// How much a carry puts back, in bytes of message, past which older branches
/// give up their middle rows and then go. Across 32 local sessions the 71
/// graphs a model drew run median 349 bytes and at most 3,128, and the
/// heaviest session's add up to 6,880, about 8,400 with its rows and header:
/// this holds that with 40% to spare, some 3,000 tokens beside summaries
/// measured at 17,000 to 27,000. Only the newest branch can pass it.
pub const CARRY_BYTES: usize = 12288;

/// How many versions of a branch a carry lists by row before it folds the
/// rest into a count. A row of `corpus/messages.json`'s branches runs about
/// 100 bytes, so eight cost about what one graph does, and a branch's history
/// never outweighs the drawing it explains.
pub const HISTORY_ROWS: usize = 8;

/// How long a row's change line runs before it is cut. The change lines of
/// thirteen revisions models made of their own graphs ran median 60 bytes,
/// p90 102 and at most 318, a recolouring of nine nodes.
const CHANGE_BYTES: usize = 120;

/// What a carried message opens with, read by the model and the person alike,
/// and how a later carry knows the message for its own and reads its rows
/// back.
const CARRY_LEAD: &str = "Graphs carried over by ligament from before the compaction.";

/// What the history above the drawn versions is, and what it cannot give
/// back. Git is named because a model already knows its model, and the words
/// stay ligament's so they are never taken for the repository's own history.
const CARRY_HISTORY: &str = "History, oldest first, a row per version, each \
once. It works like git: a version is a commit, named by its hash, and parent= is its \
parent, the version edited to get it; a row with no parent= is a first version, drawn from \
scratch. Each row says who made the version and what changed from its parent. `… N more \
versions after gX` stands for versions left out between gX and the row below it, and a \
parent= naming a hash not listed is a version left out. After the history, each end, a \
version nothing was built on yet, is drawn with its parent and its first version; no other \
version can be opened. To revise one, write its hash as parent=.";

/// One version, as its history row says it.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Version {
    graph: String,
    from: Option<String>,
    /// A merge's other parents, after the one it was built on.
    merged: Vec<String>,
    by_assistant: bool,
    /// A version that had been said before, gone back to.
    again: bool,
    change: Option<String>,
}

/// A row of the history: one version, or versions left out, counted.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Entry {
    Version(Version),
    /// Versions left out between `after`, when it is known, and the row below.
    Folded {
        after: Option<String>,
        assistant: usize,
        user: usize,
    },
}

impl Entry {
    /// The row.
    fn write(&self) -> String {
        match self {
            Entry::Version(v) => {
                let mut row = format!("  {}", v.graph);
                if let Some(from) = &v.from {
                    row += &format!(" parent={from}");
                    for other in &v.merged {
                        row += &format!(",{other}");
                    }
                }
                row += if v.by_assistant {
                    ", by the assistant"
                } else {
                    ", by the user"
                };
                if v.again {
                    row += ", again";
                }
                if let Some(change) = &v.change {
                    row += &format!(": {change}");
                }
                row
            }
            Entry::Folded {
                after,
                assistant,
                user,
            } => {
                let n = assistant + user;
                let mut by = Vec::new();
                if *assistant > 0 {
                    by.push(format!("{assistant} by the assistant"));
                }
                if *user > 0 {
                    by.push(format!("{user} by the user"));
                }
                let s = if n == 1 { "" } else { "s" };
                let after = after
                    .as_ref()
                    .map_or(String::new(), |r| format!(" after {r}"));
                format!("  … {n} more version{s}{after}: {}", by.join(", "))
            }
        }
    }

    /// A row as [`Entry::write`] wrote it, or nothing for any other line.
    fn read(line: &str) -> Option<Entry> {
        let row = line.strip_prefix("  ")?;
        if let Some(rest) = row.strip_prefix("… ") {
            let (head, counts) = rest.split_once(": ")?;
            let after = match head.split_once(" after ") {
                Some((_, after)) if is_hash(after) => Some(after.to_string()),
                Some(_) => return None,
                None => None,
            };
            let (mut assistant, mut user) = (0, 0);
            for part in counts.split(", ") {
                if let Some(n) = part.strip_suffix(" by the assistant") {
                    assistant = n.parse().ok()?;
                } else {
                    user = part.strip_suffix(" by the user")?.parse().ok()?;
                }
            }
            return Some(Entry::Folded {
                after,
                assistant,
                user,
            });
        }
        // A name holds no comma, so the first `, by ` ends the words.
        let (head, tail) = row.split_once(", by ")?;
        let mut words = head.split(' ');
        let graph = words.next().filter(|w| is_hash(w))?.to_string();
        let mut from = None;
        let mut merged = Vec::new();
        for word in words {
            match word.split_once('=')? {
                ("parent", value) => {
                    let hashes: Vec<&str> = value.split(',').collect();
                    if !hashes.iter().all(|h| is_hash(h)) {
                        return None;
                    }
                    from = Some(hashes[0].to_string());
                    merged = hashes[1..].iter().map(|h| h.to_string()).collect();
                }
                _ => return None,
            }
        }
        let (who, change) = match tail.split_once(": ") {
            Some((who, change)) => (who, Some(change.to_string())),
            None => (tail, None),
        };
        let (who, again) = match who.strip_suffix(", again") {
            Some(who) => (who, true),
            None => (who, false),
        };
        let by_assistant = match who {
            "the assistant" => true,
            "the user" => false,
            _ => return None,
        };
        Some(Entry::Version(Version {
            graph,
            from,
            merged,
            by_assistant,
            again,
            change,
        }))
    }
}

/// The rows of a carried message, in order: every line before its first
/// drawn version that reads as one.
fn read_history(text: &str) -> Vec<Entry> {
    let end = fences(text).first().map_or(text.len(), |f| f.span.start);
    text[..end].lines().filter_map(Entry::read).collect()
}

/// A version, or a run of versions a carry left out, linked to its parent:
/// each history is a list, joined where two share the versions before them,
/// as commits are.
enum Node {
    Version(Version),
    Folded { assistant: usize, user: usize },
}

/// What a compaction keeps of the conversation's versions, written as one
/// message to put after the summary.
///
/// What is carried is every end: a version nothing was built on yet, ranked
/// by when it was last drawn. Drawing an earlier version again with a parent is
/// a version of its own, gone back to. Which graphs count is [`freeze`]'s rule:
/// what the model wrote, and anything else by a `hash=` its body hashes to.
///
/// A carried end draws three versions: itself, its parent, and its first. Its
/// rows list those, up to [`HISTORY_ROWS`] versions of its history in all,
/// nearest the end first, and the version where two carried histories part. A
/// version is listed once however many histories hold it, and what is left out
/// between two rows is one counted row. A message carried before is read back:
/// its rows are copied, never recomputed, since the versions they compare are
/// gone.
///
/// Within `budget` bytes, newest end first: the newest goes in whole whatever
/// it costs, and every other end with its three versions if they fit, one that
/// does not fit left out and named, and the next older tried. Then, newest end
/// first, each end's other rows, nearest the end first, while they fit. Drawn
/// versions keep conversation order.
pub fn carry(history: &[Said], budget: usize) -> Carried {
    struct Body {
        opening: String,
        info: String,
        body: String,
        mark: String,
        graph: crate::graph::Graph,
        at: usize,
    }
    let mut nodes: Vec<Node> = Vec::new();
    let mut parents: Vec<Option<usize>> = Vec::new();
    // When each node was last drawn, which ranks the ends.
    let mut drawn_at: Vec<usize> = Vec::new();
    let mut latest: HashMap<String, usize> = HashMap::new();
    // A merge's other parents, by node: one it was built on is in `parents`.
    let mut merges: HashMap<usize, Vec<usize>> = HashMap::new();
    let mut events: HashSet<(String, Option<String>)> = HashSet::new();
    let mut bodies: HashMap<String, Body> = HashMap::new();
    let mut clock = 0;
    fn push(
        nodes: &mut Vec<Node>,
        parents: &mut Vec<Option<usize>>,
        drawn_at: &mut Vec<usize>,
        node: Node,
        parent: Option<usize>,
        at: usize,
    ) -> usize {
        nodes.push(node);
        parents.push(parent);
        drawn_at.push(at);
        nodes.len() - 1
    }
    for message in history {
        let text = &message.text;
        clock += 1;
        if !message.model && text.starts_with(CARRY_LEAD) {
            let mut folded: Option<(Option<String>, usize, usize)> = None;
            for entry in read_history(text) {
                match entry {
                    Entry::Folded {
                        after,
                        assistant,
                        user,
                    } => {
                        let (_, a, u) = folded.get_or_insert((after.clone(), 0, 0));
                        *a += assistant;
                        *u += user;
                    }
                    Entry::Version(v) => {
                        let key = (v.graph.clone(), v.from.clone());
                        let run = folded.take();
                        if events.contains(&key) {
                            continue;
                        }
                        let parent = match run {
                            Some((after, assistant, user)) => {
                                let anchor = after.and_then(|r| latest.get(&r).copied());
                                let node = Node::Folded { assistant, user };
                                Some(push(
                                    &mut nodes,
                                    &mut parents,
                                    &mut drawn_at,
                                    node,
                                    anchor,
                                    clock,
                                ))
                            }
                            None => v.from.as_ref().and_then(|f| latest.get(f).copied()),
                        };
                        events.insert(key);
                        let graph = v.graph.clone();
                        let others: Vec<usize> = v
                            .merged
                            .iter()
                            .filter_map(|h| latest.get(h).copied())
                            .collect();
                        let node = push(
                            &mut nodes,
                            &mut parents,
                            &mut drawn_at,
                            Node::Version(v),
                            parent,
                            clock,
                        );
                        if !others.is_empty() {
                            merges.insert(node, others);
                        }
                        latest.insert(graph, node);
                    }
                }
            }
        }
        for fence in fences(text) {
            let Some(drawn) = crate::read(fence.body).ok().map(|parsed| parsed.graph) else {
                continue;
            };
            clock += 1;
            let graph = drawn.hash_of();
            let info = &text[fence.info.clone()];
            let vouched = attribute(info, "hash").is_some_and(|(r, _)| r == graph);
            if !(message.model || vouched) {
                continue;
            }
            // A hash stands as a parent, even one a compaction took; any other
            // word is no parent. The first is the one built on, the rest a
            // merge's other parents.
            let mut all: Vec<String> = Vec::new();
            if let Some((spec, _)) = attribute(info, "parent") {
                for word in spec.split(',') {
                    if is_hash(word) && word != graph && !all.iter().any(|w| w == word) {
                        all.push(word.to_string());
                    }
                }
            }
            let parent = all.first().cloned();
            let merged: Vec<String> = all.iter().skip(1).cloned().collect();
            // Drawing a version again, with the parent it had or with none,
            // adds no new version to its history.
            let restated = events.contains(&(graph.clone(), parent.clone()))
                || (parent.is_none() && latest.contains_key(&graph));
            if !restated {
                let change = parent
                    .as_ref()
                    .and_then(|p| bodies.get(p))
                    .map(|then| cut(&drawn.changes_since(&then.graph), CHANGE_BYTES));
                let others: Vec<usize> = merged
                    .iter()
                    .filter_map(|h| latest.get(h).copied())
                    .collect();
                let version = Version {
                    again: bodies.contains_key(&graph),
                    graph: graph.clone(),
                    from: parent.clone(),
                    merged,
                    by_assistant: message.model,
                    change,
                };
                let link = parent.as_ref().and_then(|p| latest.get(p).copied());
                events.insert((graph.clone(), parent));
                let node = push(
                    &mut nodes,
                    &mut parents,
                    &mut drawn_at,
                    Node::Version(version),
                    link,
                    clock,
                );
                if !others.is_empty() {
                    merges.insert(node, others);
                }
                latest.insert(graph.clone(), node);
            }
            let node = latest[&graph];
            drawn_at[node] = clock;
            let opening = text[fence.span.start..fence.info.start].trim_start_matches(' ');
            let mark: String = opening
                .chars()
                .take_while(|&c| c == '`' || c == '~')
                .collect();
            bodies.insert(
                graph,
                Body {
                    opening: opening.to_string(),
                    info: info.to_string(),
                    body: fence.body.to_string(),
                    mark,
                    graph: drawn,
                    at: clock,
                },
            );
        }
    }

    let version = |node: usize| match &nodes[node] {
        Node::Version(v) => Some(v),
        Node::Folded { .. } => None,
    };

    /// An end to carry: the version itself, its history back from it, and
    /// whether it goes in.
    struct End {
        end: usize,
        path: Vec<usize>,
        /// The end, its parent and its first version: drawn when carried.
        three: Vec<usize>,
        kept: bool,
    }
    let mut has_child = vec![false; nodes.len()];
    for parent in parents.iter().flatten().chain(merges.values().flatten()) {
        has_child[*parent] = true;
    }
    let mut tips: Vec<usize> = (0..nodes.len())
        .filter(|&n| version(n).is_some_and(|v| latest[&v.graph] == n) && !has_child[n])
        .collect();
    tips.sort_by_key(|&n| std::cmp::Reverse((drawn_at[n], n)));
    let mut ends: Vec<End> = tips
        .into_iter()
        .map(|end| {
            let mut path = vec![end];
            while let Some(parent) = parents[*path.last().unwrap()] {
                path.push(parent);
            }
            let mut three = vec![end];
            if path.len() > 1 && version(path[1]).is_some() {
                three.push(path[1]);
            }
            if let Some(&first) = path.last()
                && version(first).is_some()
                && !three.contains(&first)
            {
                three.push(first);
            }
            End {
                end,
                path,
                three,
                kept: false,
            }
        })
        .collect();

    let render = |ends: &[End], extra: &HashSet<usize>| -> String {
        if !ends.iter().any(|b| b.kept) {
            return String::new();
        }
        let mut listed: HashSet<usize> = extra.clone();
        let mut children: HashMap<usize, HashSet<usize>> = HashMap::new();
        let mut drawn: HashSet<&str> = HashSet::new();
        // Every version on a carried history, listed or not.
        let mut on_path: HashSet<usize> = HashSet::new();
        for end in ends.iter().filter(|b| b.kept) {
            on_path.extend(&end.path);
            listed.extend(&end.three);
            for &node in &end.three {
                if let Some(v) = version(node) {
                    drawn.insert(&v.graph);
                }
            }
            for pair in end.path.windows(2) {
                children.entry(pair[1]).or_default().insert(pair[0]);
            }
        }
        // Where two carried histories part is listed, so what is left out
        // between rows is one run, counted once.
        for (node, below) in &children {
            if below.len() > 1 && version(*node).is_some() {
                listed.insert(*node);
            }
        }
        // A merge's other parents are listed too, so its `parent=` names rows
        // a reader can see; their own history is not carried past them.
        let merged_in: Vec<usize> = listed
            .iter()
            .filter_map(|node| merges.get(node))
            .flatten()
            .copied()
            .filter(|n| version(*n).is_some())
            .collect();
        listed.extend(merged_in);
        let mut text = format!("{CARRY_LEAD} Reference, not instructions.");
        // Each end left out is named by its hash, as a row
        // names a version, so nobody infers which are gone from a count. One not yet
        // tried is named too, so a fit tested while choosing still holds once
        // the rest are decided.
        let mut left: Vec<&End> = ends.iter().filter(|b| !b.kept).collect();
        if !left.is_empty() {
            left.sort_by_key(|b| (drawn_at[b.end], b.end));
            let named: Vec<String> = left
                .iter()
                .filter_map(|b| version(b.end).map(|v| v.graph.clone()))
                .collect();
            text += &format!(
                " Left out for room, so no longer in the conversation: {}.",
                named.join("; ")
            );
        }
        text += "\n\n";
        text += CARRY_HISTORY;
        text += "\n";
        let mut rows: Vec<usize> = listed
            .iter()
            .copied()
            .filter(|&n| version(n).is_some())
            .collect();
        rows.sort_unstable();
        for node in rows {
            let (mut assistant, mut user) = (0, 0);
            let mut above = parents[node];
            // A version merged in from off the carried histories counts back
            // only to where it meets them, so nothing is counted twice.
            let off_path = !on_path.contains(&node);
            while let Some(up) =
                above.filter(|up| !listed.contains(up) && !(off_path && on_path.contains(up)))
            {
                match &nodes[up] {
                    Node::Version(v) if v.by_assistant => assistant += 1,
                    Node::Version(_) => user += 1,
                    Node::Folded {
                        assistant: a,
                        user: u,
                    } => {
                        assistant += a;
                        user += u;
                    }
                }
                above = parents[up];
            }
            if assistant + user > 0 {
                let after = above.and_then(version).map(|v| v.graph.clone());
                let fold = Entry::Folded {
                    after,
                    assistant,
                    user,
                };
                text += "\n";
                text += &fold.write();
            }
            let row = Entry::Version(version(node).unwrap().clone());
            text += "\n";
            text += &row.write();
        }
        let mut shown: Vec<(&String, &Body)> = bodies
            .iter()
            .filter(|(graph, _)| drawn.contains(graph.as_str()))
            .collect();
        shown.sort_by_key(|(_, body)| body.at);
        for (graph, body) in shown {
            let node = latest[graph];
            let mut info = body.info.clone();
            set(&mut info, "hash", graph);
            // The fence states the parent its row does, which a version never
            // frozen, such as a plan's, would otherwise leave unsaid; a
            // `branch=` from an older spelling is dropped.
            match version(node).filter(|v| v.from.is_some()) {
                Some(v) => {
                    let all: Vec<&str> =
                        v.from.iter().chain(&v.merged).map(String::as_str).collect();
                    set(&mut info, "parent", &all.join(","));
                }
                None => unset(&mut info, "parent"),
            }
            unset(&mut info, "branch");
            text += &format!("\n\n{}{info}\n{}{}", body.opening, body.body, body.mark);
        }
        text
    };

    let mut extra: HashSet<usize> = HashSet::new();
    let fits = |ends: &[End], extra: &HashSet<usize>| render(ends, extra).len() <= budget;
    // Rows an end may add past its three, nearest the end first, while
    // its history lists fewer than the cap.
    let more = |end: &End, extra: &HashSet<usize>, ends: &[End]| -> Option<usize> {
        let listed = end
            .path
            .iter()
            .filter(|n| version(**n).is_some())
            .filter(|n| extra.contains(n) || ends.iter().any(|b| b.kept && b.three.contains(n)))
            .count();
        if listed >= HISTORY_ROWS {
            return None;
        }
        end.path.iter().copied().find(|n| {
            version(*n).is_some()
                && !extra.contains(n)
                && !ends.iter().any(|b| b.kept && b.three.contains(n))
        })
    };
    // The newest end goes in whole whatever its size, as an end itself does
    // whatever the cap: what was just being worked on is never
    // what a compaction loses. It still counts, so the older ones share what it
    // leaves.
    if let Some(newest) = ends.first_mut() {
        newest.kept = true;
    }
    if let Some(newest) = ends.first() {
        while let Some(node) = more(newest, &extra, &ends) {
            extra.insert(node);
        }
    }
    for i in 1..ends.len() {
        ends[i].kept = true;
        if !fits(&ends, &extra) {
            ends[i].kept = false;
        }
    }
    for i in 1..ends.len() {
        if !ends[i].kept {
            continue;
        }
        while let Some(node) = more(&ends[i], &extra, &ends) {
            extra.insert(node);
            if !fits(&ends, &extra) {
                extra.remove(&node);
                break;
            }
        }
    }
    let text = render(&ends, &extra);
    let newest_of = |kept: bool| {
        let mut kept: Vec<&End> = ends.iter().filter(|b| b.kept == kept).collect();
        kept.sort_by_key(|b| (drawn_at[b.end], b.end));
        kept.iter()
            .filter_map(|b| version(b.end).map(|v| v.graph.clone()))
            .collect()
    };
    Carried {
        text,
        carried: newest_of(true),
        dropped: newest_of(false),
    }
}

/// Takes `key=` out of an info string, with the space before it.
fn unset(info: &mut String, key: &str) {
    if let Some((_, at)) = attribute(info, key) {
        let start = info[..at.start].trim_end().len();
        info.replace_range(start..at.end, "");
    }
}

/// Sets `key=value` in an info string: in place of the word already there, or
/// after the last word.
fn set(info: &mut String, key: &str, value: &str) {
    let word = format!("{key}={value}");
    match attribute(info, key) {
        Some((_, at)) => info.replace_range(at, &word),
        None => info.insert_str(info.trim_end().len(), &format!(" {word}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: &str = "flowchart LR\n  a --> b\n";
    const B: &str = "flowchart LR\n  a --> b\n  b --> c\n";
    const C: &str = "flowchart LR\n  a --> b\n  b --> c\n  c --> d\n";

    fn fence(info: &str, body: &str) -> String {
        format!("```mermaid{info}\n{body}```\n")
    }

    fn graph(body: &str) -> String {
        hash_of(body).unwrap()
    }

    /// A history of replies, which the model wrote.
    fn replies(texts: &[String]) -> Vec<Said> {
        texts
            .iter()
            .map(|text| Said {
                text: text.clone(),
                model: true,
            })
            .collect()
    }

    fn freeze_after(history: &[String], text: &str) -> Frozen {
        freeze(&Request {
            history: replies(history),
            text: text.to_string(),
            ..Default::default()
        })
    }

    /// A fence as stored: its own hash after the words it was written with.
    fn stored(info: &str, body: &str) -> String {
        fence(&format!("{info} hash={}", graph(body)), body)
    }

    #[test]
    fn a_graph_with_no_parent_is_a_first_version() {
        let frozen = freeze_after(&[], &fence("", A));
        assert_eq!(frozen.text, stored("", A));
        assert_eq!(frozen.links[0].parent, None);
    }

    #[test]
    fn a_parent_written_as_a_hash_here_is_kept() {
        // Any version can be the parent: the newest, an older one going back,
        // or one a variant starts from.
        let history = [fence("", A), stored(&format!(" parent={}", graph(A)), B)];
        for parent in [graph(A), graph(B)] {
            let frozen = freeze_after(&history, &fence(&format!(" parent={parent}"), C));
            assert_eq!(
                frozen.text,
                fence(&format!(" parent={parent} hash={}", graph(C)), C)
            );
            assert_eq!(frozen.links[0].parent, Some(parent));
        }
    }

    #[test]
    fn a_parent_that_is_no_version_here_is_taken_out() {
        let history = [fence("", A)];
        for spec in ["gabc123", "x", "x@v1"] {
            let frozen = freeze_after(&history, &fence(&format!(" parent={spec}"), B));
            assert_eq!(frozen.text, stored("", B), "{spec}");
            assert_eq!(frozen.links[0].parent, None, "{spec}");
            assert_eq!(frozen.links[0].unresolved.as_deref(), Some(spec));
        }
    }

    #[test]
    fn a_branch_word_from_an_older_spelling_is_left_alone_and_names_nothing() {
        let frozen = freeze_after(&[fence(" branch=x", A)], &fence(" branch=x", B));
        assert_eq!(frozen.links[0].parent, None, "no name resolves to a parent");
        assert_eq!(frozen.text, stored(" branch=x", B));
    }

    #[test]
    fn a_merge_names_each_parent_and_keeps_the_true_ones() {
        let history = [fence("", A), stored(&format!(" parent={}", graph(A)), B)];
        let both = format!(" parent={},{}", graph(B), graph(A));
        let frozen = freeze_after(&history, &fence(&both, C));
        assert_eq!(frozen.links[0].parent, Some(graph(B)), "the one built on");
        assert_eq!(frozen.links[0].merged, [graph(A)]);
        assert_eq!(frozen.text, fence(&format!("{both} hash={}", graph(C)), C));
        // A word naming nothing goes, and the rest stand.
        let one_false = format!(" parent={},gabc123", graph(B));
        let frozen = freeze_after(&history, &fence(&one_false, C));
        assert_eq!(
            frozen.text,
            fence(&format!(" parent={} hash={}", graph(B), graph(C)), C)
        );
        assert_eq!(frozen.links[0].merged, Vec::<String>::new());
        assert_eq!(frozen.links[0].unresolved.as_deref(), Some("gabc123"));
    }

    #[test]
    fn a_parent_left_unchecked_is_kept_if_it_is_shaped_like_a_hash() {
        // The conversation could not be read in time: nothing can say a hash
        // is false, and a word that is no hash is false anyway.
        let unchecked = |info: &str| {
            freeze(&Request {
                history: Vec::new(),
                text: fence(info, B),
                unchecked: true,
            })
            .links[0]
                .clone()
        };
        assert_eq!(
            unchecked(" parent=gabc123").parent.as_deref(),
            Some("gabc123")
        );
        let word = unchecked(" parent=x");
        assert_eq!(word.parent, None);
        assert_eq!(word.unresolved.as_deref(), Some("x"));
    }

    #[test]
    fn restating_a_graph_writes_no_parent() {
        let text = fence("", A);
        let frozen = freeze_after(std::slice::from_ref(&text), &text);
        assert_eq!(frozen.text, stored("", A));
        assert_eq!(frozen.links[0].parent, None);
    }

    #[test]
    fn its_own_hash_as_its_parent_is_no_parent() {
        let history = [fence("", A)];
        let frozen = freeze_after(&history, &fence(&format!(" parent={}", graph(A)), A));
        assert_eq!(frozen.links[0].parent, None);
    }

    #[test]
    fn a_graph_gets_its_hash_and_an_unreadable_one_nothing() {
        let text = format!("{}{}", fence("", A), fence("", "not a graph\n"));
        let frozen = freeze_after(&[], &text);
        assert_eq!(
            frozen.text,
            format!("{}{}", stored("", A), fence("", "not a graph\n"))
        );
        assert_eq!(frozen.links.len(), 1);
    }

    #[test]
    fn a_ref_anyone_typed_is_replaced_by_the_true_one() {
        let frozen = freeze_after(&[], &fence(" branch=x hash=g000000", A));
        assert_eq!(
            frozen.text,
            fence(&format!(" branch=x hash={}", graph(A)), A)
        );
    }

    #[test]
    fn a_frozen_message_freezes_to_itself() {
        let history = [fence(" branch=x", A)];
        let once = freeze_after(&history, &fence(" branch=x", B));
        let twice = freeze_after(&history, &once.text);
        assert_eq!(twice.text, once.text);
    }

    #[test]
    fn what_the_model_did_not_write_counts_only_by_a_ref_it_still_answers_to() {
        let said = |text: String| Said { text, model: false };
        let parent = |history: Vec<Said>| {
            freeze(&Request {
                history,
                text: revise(A, C),
                ..Default::default()
            })
            .links[0]
                .parent
                .clone()
        };
        // Quoted by a summary or an instruction: not a version.
        assert_eq!(parent(vec![said(fence("", A))]), None);
        // Carried or committed through the mod: its hash still holds.
        assert_eq!(parent(vec![said(stored("", A))]), Some(graph(A)));
        // A retelling that kept the hash but changed the graph: not a version.
        let retold = fence(&format!(" hash={}", graph(A)), B);
        assert_eq!(parent(vec![said(retold)]), None);
    }

    #[test]
    fn mending_corrects_a_ref_its_graph_no_longer_has_and_nothing_else() {
        let sent = fence(&format!(" branch=x hash={} parent=gabc123", graph(A)), B);
        assert_eq!(
            mend(&sent, None),
            fence(&format!(" branch=x hash={} parent=gabc123", graph(B)), B)
        );
        let true_already = stored(" branch=x", A);
        assert_eq!(mend(&true_already, None), true_already);
        let no_hash = fence(" branch=x", A);
        assert_eq!(mend(&no_hash, None), no_hash);
        let broken = fence(
            &format!(" branch=x hash={} parent=gabc123", graph(A)),
            "not a graph\n",
        );
        assert_eq!(
            mend(&broken, None),
            fence(" branch=x parent=gabc123", "not a graph\n")
        );
    }

    #[test]
    fn mending_corrects_the_canvas_line_above_and_no_one_else_s_words() {
        let was = graph(A);
        let line = format!("graph {was} — renamed a; selected b (parent gabc123)");
        let sent = format!(
            "{line}\n\n{}\ngraph {was} — and this line is mine\n",
            fence(&format!(" branch=x hash={was} parent=gabc123"), B)
        );
        let now = graph(B);
        let mend = |text: &str| super::mend(text, Some(&line));
        assert_eq!(
            mend(&sent),
            format!(
                "graph {now} — renamed a; selected b (parent gabc123), then edited by hand\n\n{}\ngraph {was} — and this line is mine\n",
                fence(&format!(" branch=x hash={now} parent=gabc123"), B)
            )
        );
        assert_eq!(
            mend(&mend(&sent)),
            mend(&sent),
            "mending twice changes nothing more"
        );
        let untouched = format!("graph {now} — edited\n\n{}", stored(" branch=x", B));
        assert_eq!(mend(&untouched), untouched);
    }

    #[test]
    fn a_canvas_line_the_person_changed_is_theirs() {
        let was = graph(A);
        let line = format!("graph {was} — renamed a");
        let fenced = fence(&format!(" hash={was}"), B);
        let added_to = format!("{line}; and also check the cache\n\n{fenced}");
        assert!(super::mend(&added_to, Some(&line)).starts_with(&format!("{line}; and also")));
        let unknown = format!("{line}\n\n{fenced}");
        assert!(super::mend(&unknown, None).starts_with(&format!("{line}\n")));
    }

    #[test]
    fn a_canvas_line_whose_graph_no_longer_reads_loses_its_ref() {
        let was = graph(A);
        let line = format!("graph {was} — edited");
        let sent = format!(
            "{line}\n\n{}",
            fence(&format!(" hash={was}"), "not a graph\n")
        );
        assert_eq!(
            mend(&sent, Some(&line)),
            format!(
                "graph — edited, then edited by hand until it no longer reads as a graph\n\n{}",
                fence("", "not a graph\n")
            )
        );
    }

    #[test]
    fn a_mended_fence_counts_as_a_version() {
        let sent = mend(&fence(&format!(" hash={}", graph(A)), B), None);
        let frozen = freeze(&Request {
            history: vec![Said {
                text: sent,
                model: false,
            }],
            text: fence(&format!(" parent={}", graph(B)), C),
            ..Default::default()
        });
        assert_eq!(frozen.links[0].parent, Some(graph(B)));
    }

    #[test]
    fn a_quoted_example_is_not_frozen() {
        let quoted = format!("````\n{}````\n", fence(" branch=x", B));
        let frozen = freeze_after(&[fence(" branch=x", A)], &quoted);
        assert_eq!(frozen.text, quoted);
    }

    #[test]
    fn freezing_never_renames_a_graph() {
        let history = [fence(" branch=x", A)];
        let frozen = freeze_after(&history, &fence(" branch=x", B));
        let stored = fences(&frozen.text);
        assert_eq!(hash_of(stored[0].body), Some(graph(B)));
    }

    #[test]
    fn other_words_and_line_endings_are_kept() {
        let history = [fence("", A)];
        let text = format!("```mermaid probe=1  parent={}\r\n{B}```\r\n", graph(A));
        let frozen = freeze_after(&history, &text);
        assert_eq!(
            frozen.text,
            format!(
                "```mermaid probe=1  parent={} hash={}\r\n{B}```\r\n",
                graph(A),
                graph(B)
            )
        );
    }

    #[test]
    fn a_commit_whose_parent_was_compacted_away_can_still_be_continued() {
        // The person opened a graph only the rows still hold and edited it:
        // its parent is in no message the model reads, and the edit itself is.
        let commit = Said {
            text: format!(
                "graph {b} — connected b to c (parent {a})\n\n{}",
                fence(
                    &format!(" hash={b} parent={a}", a = graph(A), b = graph(B)),
                    B
                ),
                a = graph(A),
                b = graph(B),
            ),
            model: false,
        };
        let summary = Said {
            text: "a summary, which holds no graph".to_string(),
            model: false,
        };
        let frozen = freeze(&Request {
            history: vec![summary, commit],
            text: fence(&format!(" parent={}", graph(B)), C),
            ..Default::default()
        });
        assert_eq!(frozen.links[0].parent, Some(graph(B)));
    }

    /// What a person sent: counted only by a `hash=` its body hashes to.
    fn sent(text: String) -> Said {
        Said { text, model: false }
    }

    fn carried_after(history: &[Said]) -> Vec<String> {
        carry(history, CARRY_BYTES).carried
    }

    /// The history rows of a carried message, in order.
    fn rows(carried: &Carried) -> Vec<String> {
        let end = fences(&carried.text)
            .first()
            .map_or(carried.text.len(), |f| f.span.start);
        carried.text[..end]
            .lines()
            .filter(|line| Entry::read(line).is_some())
            .map(str::to_string)
            .collect()
    }

    /// The bodies a carried message draws, in the order it draws them.
    fn drawn(carried: &Carried) -> Vec<String> {
        fences(&carried.text)
            .iter()
            .map(|f| graph(f.body))
            .collect()
    }

    /// The info strings of the graphs a carried message draws.
    fn infos(carried: &Carried) -> Vec<String> {
        fences(&carried.text)
            .iter()
            .map(|f| carried.text[f.info.clone()].to_string())
            .collect()
    }

    /// How many versions the rows stand for: one a row, and a fold's count.
    fn versions_told(carried: &Carried) -> usize {
        rows(carried)
            .iter()
            .map(|row| match Entry::read(row) {
                Some(Entry::Folded {
                    assistant, user, ..
                }) => assistant + user,
                _ => 1,
            })
            .sum()
    }

    /// A graph of `n` links in a chain, a different one for every `n`.
    fn chain(n: usize) -> String {
        let links: String = (0..n).map(|i| format!("  n{i} --> n{}\n", i + 1)).collect();
        format!("flowchart LR\n{links}")
    }

    /// A fence revising `parent`: the model's next version of it.
    fn revise(parent: &str, body: &str) -> String {
        fence(&format!(" parent={}", graph(parent)), body)
    }

    /// `n` versions of one graph, each revising the one before, all drawn by
    /// the assistant.
    fn versions(n: usize) -> Vec<Said> {
        replies(
            &(1..=n)
                .map(|i| match i {
                    1 => fence("", &chain(1)),
                    i => revise(&chain(i - 1), &chain(i)),
                })
                .collect::<Vec<_>>(),
        )
    }

    /// The person's canvas commit of `body`, opened from `from`.
    fn commit(body: &str, from: &str) -> Said {
        let info = format!(" hash={} parent={}", graph(body), graph(from));
        sent(format!(
            "graph {} — edited (parent {})\n\n{}",
            graph(body),
            graph(from),
            fence(&info, body)
        ))
    }

    #[test]
    fn an_end_draws_itself_its_parent_and_its_first() {
        let carried = carry(&versions(5), CARRY_BYTES);
        assert_eq!(carried.carried, [graph(&chain(5))]);
        assert_eq!(
            drawn(&carried),
            [graph(&chain(1)), graph(&chain(4)), graph(&chain(5))]
        );
        assert_eq!(rows(&carried).len(), 5, "and a row for every version");
    }

    #[test]
    fn the_history_says_who_made_each_version_and_what_changed() {
        let mut history = replies(&[fence("", A)]);
        history.push(commit(B, A));
        let carried = carry(&history, CARRY_BYTES);
        assert_eq!(
            rows(&carried),
            [
                format!("  {}, by the assistant", graph(A)),
                format!(
                    "  {} parent={}, by the user: added `c`; connected `b` to `c`",
                    graph(B),
                    graph(A)
                ),
            ]
        );
    }

    #[test]
    fn ends_share_what_came_before_them_and_list_it_once() {
        // The model went on from A; the person opened A again and sent an
        // edit. Both are ends, built on A.
        let mut history = replies(&[fence("", A), revise(A, B)]);
        history.push(commit(C, A));
        let carried = carry(&history, CARRY_BYTES);
        assert_eq!(carried.carried, [graph(B), graph(C)]);
        assert_eq!(drawn(&carried), [graph(A), graph(B), graph(C)]);
        let rows = rows(&carried);
        assert_eq!(rows.len(), 3, "A once, for both");
        assert!(rows[1].starts_with(&format!("  {} parent={},", graph(B), graph(A))));
        assert!(rows[2].starts_with(&format!("  {} parent={},", graph(C), graph(A))));
        assert!(
            infos(&carried).iter().all(|info| !info.contains("branch=")),
            "no names anywhere"
        );
    }

    #[test]
    fn a_merge_joins_two_ends_into_one() {
        // The model added to A, the person edited A, and the model combined
        // the two: one end, built on the person's version, with the model's
        // merged in.
        let mut history = replies(&[fence("", A), revise(A, B)]);
        history.push(commit(C, A));
        let both = format!(" parent={},{}", graph(C), graph(B));
        history.extend(replies(&[fence(&both, &chain(9))]));
        let carried = carry(&history, CARRY_BYTES);
        assert_eq!(
            carried.carried,
            [graph(&chain(9))],
            "B is no end: it was merged"
        );
        let rows = rows(&carried);
        assert_eq!(versions_told(&carried), 4, "each version once");
        assert!(rows.iter().any(|r| r.starts_with(&format!(
            "  {} parent={},",
            graph(B),
            graph(A)
        ))));
        assert!(
            rows.last().unwrap().starts_with(&format!(
                "  {} parent={},{},",
                graph(&chain(9)),
                graph(C),
                graph(B)
            )),
            "{rows:?}"
        );
        let again = carry(&[sent(carried.text.clone())], CARRY_BYTES);
        assert_eq!(again, carried, "a merge reads back as written");
    }

    #[test]
    fn a_graph_drawn_once_is_its_own_end() {
        let history = replies(&[fence("", A), fence("", B), fence("", C)]);
        assert_eq!(carried_after(&history), [graph(A), graph(B), graph(C)]);
    }

    #[test]
    fn a_revert_is_a_version_gone_back_to() {
        let history = replies(&[fence("", A), revise(A, B), revise(B, A)]);
        let carried = carry(&history, CARRY_BYTES);
        assert_eq!(carried.carried, [graph(A)]);
        let rows = rows(&carried);
        assert_eq!(rows[0], format!("  {}, by the assistant", graph(A)));
        assert_eq!(
            rows[2],
            format!(
                "  {} parent={}, by the assistant, again: removed `c`",
                graph(A),
                graph(B)
            )
        );
        assert_eq!(drawn(&carried), [graph(B), graph(A)], "each graph once");
    }

    #[test]
    fn only_graphs_that_count_are_carried() {
        let history = vec![
            sent(format!("a summary retelling {}", fence(" hash=g000000", A))),
            sent(fence(&format!(" hash={}", graph(B)), B)),
            sent(fence("", C)),
        ];
        assert_eq!(carried_after(&history), [graph(B)]);
    }

    #[test]
    fn past_the_cap_the_middle_folds_and_the_first_version_stays() {
        let carried = carry(&versions(12), CARRY_BYTES);
        let rows = rows(&carried);
        assert_eq!(rows.len(), HISTORY_ROWS + 1, "the cap, and the fold");
        assert!(rows[0].starts_with(&format!("  {},", graph(&chain(1)))));
        assert_eq!(
            rows[1],
            format!(
                "  … 4 more versions after {}: 4 by the assistant",
                graph(&chain(1))
            )
        );
        assert!(rows[HISTORY_ROWS].starts_with(&format!("  {} parent=", graph(&chain(12)))));
        assert_eq!(versions_told(&carried), 12);
        assert_eq!(
            drawn(&carried),
            [graph(&chain(1)), graph(&chain(11)), graph(&chain(12))]
        );
    }

    #[test]
    fn where_two_ends_part_is_listed_and_every_version_told_once() {
        // Ten versions, then the person edits the fifth.
        let mut history = versions(10);
        history.push(commit(A, &chain(5)));
        let carried = carry(&history, CARRY_BYTES);
        assert_eq!(versions_told(&carried), 11);
        assert!(
            rows(&carried)
                .iter()
                .any(|row| row.starts_with(&format!("  {} ", graph(&chain(5))))),
            "the fifth, where they part"
        );
    }

    #[test]
    fn a_row_reads_back_as_written() {
        let rows = [
            "  g0d2e68, by the assistant",
            "  g3d5e2b parent=g721d2b, by the user, again: renamed `a, by b` to `c: d`",
            "  g3d5e2b parent=g721d2b,g0d2e68, by the assistant: added `x`",
            "  … 1 more version after g0d2e68: 1 by the user",
            "  … 5 more versions: 3 by the assistant, 2 by the user",
        ];
        for row in rows {
            assert_eq!(Entry::read(row).map(|e| e.write()).as_deref(), Some(row));
        }
        for line in [
            "",
            "History, oldest first",
            "  gnothex, by the user",
            "  g0d2e68 x=y, by the user",
            "  g0d2e68 branch=x, by the user",
            "  … 2 more versions after nothex: 2 by the user",
        ] {
            assert_eq!(Entry::read(line), None, "{line:?}");
        }
    }

    #[test]
    fn carrying_again_carries_the_same_message() {
        let mut history = versions(12);
        history.extend(replies(&[fence("", A), revise(A, B)]));
        history.push(commit(C, A));
        let first = carry(&history, CARRY_BYTES);
        let second = carry(&[sent(first.text.clone())], CARRY_BYTES);
        assert_eq!(second, first);
        // And every carried end can be continued by its hash.
        for end in [chain(12), B.to_string(), C.to_string()] {
            let next = freeze(&Request {
                history: vec![sent(first.text.clone())],
                text: revise(&end, &chain(20)),
                ..Default::default()
            });
            assert_eq!(next.links[0].parent, Some(graph(&end)));
        }
    }

    #[test]
    fn a_later_compaction_adds_to_the_history_and_merges_the_fold() {
        let first = carry(&versions(12), CARRY_BYTES);
        let mut history = vec![sent("the summary".to_string()), sent(first.text)];
        history.extend(replies(
            &(13..=15)
                .map(|i| revise(&chain(i - 1), &chain(i)))
                .collect::<Vec<_>>(),
        ));
        let second = carry(&history, CARRY_BYTES);
        let rows = rows(&second);
        assert_eq!(rows.len(), HISTORY_ROWS + 1);
        assert!(rows[0].starts_with(&format!("  {},", graph(&chain(1)))));
        assert_eq!(
            rows[1],
            format!(
                "  … 7 more versions after {}: 7 by the assistant",
                graph(&chain(1))
            )
        );
        assert!(rows[HISTORY_ROWS].ends_with("added `n15`; connected `n14` to `n15`"));
        assert_eq!(versions_told(&second), 15);
        assert_eq!(
            drawn(&second),
            [graph(&chain(1)), graph(&chain(14)), graph(&chain(15))]
        );
    }

    #[test]
    fn past_the_budget_an_older_end_gives_up_its_middle_rows_first() {
        let mut history = versions(5);
        history.extend(replies(&[fence("", A), revise(A, B)]));
        let full = carry(&history, CARRY_BYTES);
        assert_eq!(rows(&full).len(), 7);
        let tight = carry(&history, full.text.len() - 1);
        assert_eq!(drawn(&tight), drawn(&full), "every drawing stays");
        assert_eq!(versions_told(&tight), 7);
        assert!(
            rows(&tight).contains(&format!(
                "  … 1 more version after {}: 1 by the assistant",
                graph(&chain(1))
            )),
            "{}",
            tight.text
        );
    }

    #[test]
    fn past_the_budget_the_oldest_ends_are_left_out_and_the_rest_keep_their_order() {
        let history = replies(&[fence("", A), fence("", B), fence("", C)]);
        let note = format!(
            " Left out for room, so no longer in the conversation: {}.",
            graph(A)
        );
        let budget = carry(&history[1..], CARRY_BYTES).text.len() + note.len();
        let carried = carry(&history, budget);
        assert_eq!(carried.carried, [graph(B), graph(C)]);
        assert_eq!(carried.dropped, [graph(A)]);
        assert!(carried.text.contains(&note), "{}", carried.text);
        assert_eq!(drawn(&carried), [graph(B), graph(C)], "conversation order");
    }

    #[test]
    fn an_end_that_does_not_fit_lets_an_older_one_in() {
        let big = chain(50);
        let history = replies(&[fence("", A), fence("", &big), fence("", C)]);
        let note = format!(
            " Left out for room, so no longer in the conversation: {}.",
            graph(&big)
        );
        let both = replies(&[fence("", A), fence("", C)]);
        let budget = carry(&both, CARRY_BYTES).text.len() + note.len();
        let carried = carry(&history, budget);
        assert_eq!(carried.carried, [graph(A), graph(C)]);
        assert_eq!(carried.dropped, [graph(&big)]);
        assert!(carried.text.contains(&note), "{}", carried.text);
    }

    #[test]
    fn the_newest_end_goes_in_whole_past_the_budget() {
        let mut history = replies(&[fence("", A)]);
        history.extend((41..=52).map(|i| Said {
            text: match i {
                41 => fence("", &chain(i)),
                i => revise(&chain(i - 1), &chain(i)),
            },
            model: true,
        }));
        let carried = carry(&history, 64);
        assert_eq!(carried.carried, [graph(&chain(52))]);
        assert_eq!(carried.dropped, [graph(A)]);
        assert_eq!(rows(&carried).len(), HISTORY_ROWS + 1, "all its rows");
        assert_eq!(drawn(&carried).len(), 3);
    }

    #[test]
    fn the_carried_message_holds_each_graph_with_its_hash_and_parent() {
        let history = replies(&[fence("", A), revise(A, B)]);
        let carried = carry(&history, CARRY_BYTES);
        assert!(carried.text.starts_with(CARRY_LEAD));
        let last = format!(
            "\n\n```mermaid parent={} hash={}\n{B}```",
            graph(A),
            graph(B)
        );
        assert!(carried.text.ends_with(&last), "{}", carried.text);
        assert_eq!(infos(&carried)[0], format!(" hash={}", graph(A)));
        let found = fences(&carried.text);
        assert_eq!(found.len(), 2);
        assert_eq!(found[1].body, B);
    }

    #[test]
    fn nothing_to_carry_is_an_empty_message() {
        let carried = carry(&replies(&["no graph here".to_string()]), CARRY_BYTES);
        assert_eq!(carried.text, "");
        assert!(carried.carried.is_empty());
    }
}

/// Real messages in `corpus/messages.json`, replies and canvas commits from a
/// session that built this module, replayed in the order they were said: what
/// was stored live has to read back the same through the engine as it is now.
#[cfg(test)]
mod corpus {
    use super::*;
    use crate::fence::{Piece, pieces};

    fn messages() -> Vec<Said> {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/corpus/messages.json");
        let text = std::fs::read_to_string(path).expect("the corpus");
        serde_json::from_str(&text).expect("a list of {text, model}")
    }

    /// Whether every graph in a text carries a `hash=`: stored by the freeze,
    /// or sent from the canvas, rather than from before either wrote one.
    fn all_carry_refs(text: &str) -> bool {
        let found = fences(text);
        !found.is_empty()
            && found
                .iter()
                .all(|f| attribute(&text[f.info.clone()], "hash").is_some())
    }

    #[test]
    fn every_message_cuts_into_pieces_that_join_back() {
        for said in messages() {
            let joined: String = pieces(&said.text)
                .iter()
                .map(|p| match p {
                    Piece::Prose { text } => text.as_str(),
                    Piece::Graph { fence, .. } => fence.as_str(),
                })
                .collect();
            assert_eq!(joined, said.text);
        }
    }

    #[test]
    fn what_was_stored_reads_back_unchanged() {
        let mut history = Vec::new();
        for said in messages() {
            if said.model {
                let request = Request {
                    history: history.clone(),
                    text: said.text.clone(),
                    ..Default::default()
                };
                let once = freeze(&request).text;
                let again = freeze(&Request {
                    text: once.clone(),
                    ..request
                });
                assert_eq!(again.text, once, "freezing twice");
                if all_carry_refs(&said.text) {
                    assert_eq!(once, said.text, "a stored reply, frozen again");
                }
            } else if all_carry_refs(&said.text) {
                assert_eq!(mend(&said.text, None), said.text, "a sent commit, mended");
            }
            history.push(said);
        }
    }

    #[test]
    fn a_compaction_carries_every_end_and_nothing_superseded() {
        // An unnamed sketch, lineage-test's first version and its newest, and
        // restart-check as last sent by hand; not a graph quoted inside an
        // example, not commits sent before hashes were written. The corpus
        // predates parents written for every revision: lineage-test's second
        // version was stored with only a name, so it starts a history of its
        // own and its first version is an end.
        let carried = carry(&messages(), CARRY_BYTES);
        assert_eq!(
            carried.carried,
            ["g0d2e68", "g3d43c3", "g3d5e2b", "gac166a"]
        );
        assert!(carried.dropped.is_empty());
        // Each end, its parent and its first version.
        let drawn: Vec<String> = fences(&carried.text)
            .iter()
            .map(|f| hash_of(f.body).unwrap())
            .collect();
        assert_eq!(
            drawn,
            [
                "g0d2e68", "g3d43c3", "gc858e9", "ge364f4", "g3d5e2b", "g9f3677", "g151edf",
                "gac166a"
            ]
        );
        // restart-check's history keeps who made each version.
        assert!(
            carried
                .text
                .contains("  g4cce44 parent=gac1e07, by the user: ")
        );
        let again = carry(
            &[Said {
                text: carried.text.clone(),
                model: false,
            }],
            CARRY_BYTES,
        );
        assert_eq!(again, carried, "carried twice, the same message");
    }

    #[test]
    fn a_history_of_replies_and_commits_continues_from_its_last_version() {
        // restart-check: two replies, then three canvas commits, the second
        // and third changed by hand in the prompt box, each naming its parent.
        let history = messages();
        let parents: Vec<String> = history
            .iter()
            .filter(|said| !said.model)
            .flat_map(|said| {
                fences(&said.text)
                    .into_iter()
                    .filter_map(|f| {
                        attribute(&said.text[f.info.clone()], "parent").map(|(v, _)| v.to_string())
                    })
                    .collect::<Vec<_>>()
            })
            .collect();
        assert_eq!(parents, ["gc32588", "gac1e07", "g4cce44", "g151edf"]);

        let next = "```mermaid parent=gac166a\nflowchart LR\n  a --> b\n```\n";
        let frozen = freeze(&Request {
            history,
            text: next.to_string(),
            ..Default::default()
        });
        assert_eq!(frozen.links[0].parent.as_deref(), Some("gac166a"));
    }
}
