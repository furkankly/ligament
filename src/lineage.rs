//! The history of the graphs in a conversation, written into it as each
//! message is stored.
//!
//! Five words, git's where git has one:
//!
//! - a **graph** is one diagram across all its versions, named `login-flow`.
//!   Its name is made here from its first title and never changes, so a
//!   retitled graph keeps one history.
//! - a **version** is one drawing of a graph, `login-flow@4`, numbered here in
//!   the order versions appear. `@1` is where the graph started.
//! - a version's **parent** is the version edited to get it.
//! - a graph's **title** is its display name, mermaid's own frontmatter; it
//!   may change and identifies nothing.
//! - a version's **history** is it and its parents, back to `@1`.
//!
//! The model writes one word, `parent=login-flow@2` for an exact version or
//! `parent=login-flow` for that graph's newest, its highest number, and none
//! for a new graph.
//! [`freeze`] writes `version=` when a reply is stored and turns `parent=` into
//! the exact version it names, so the transcript holds every version and
//! parent exactly and nothing is looked up again. A `parent=` naming no
//! version here is taken out, and the graph is a new one.
//!
//! A label is a claim in text, so content checks it. Each version's content is
//! hashed in code, never written: the first fence carrying a label fixes what
//! it holds, and a later one claiming it must hold the same. A prompt's fence
//! counts only when its label is the one the conversation would give it. That
//! keeps out graphs the conversation merely quotes: a compaction's summary
//! retelling one, instructions, a pasted document.
//!
//! [`carry`] writes what a compaction keeps: the history as rows, and for each
//! version nothing was built on yet, it, its parent and its graph's `@1`,
//! drawn.

use std::collections::{HashMap, HashSet};
use std::ops::Range;

use serde::{Deserialize, Serialize};

use crate::fence::{Piece, attribute, fences, pieces};
use crate::graph::{Look, cut};

/// The hash of a fence's body, or nothing when the body does not read as a
/// graph: a fence that draws nothing is no version. Kept in code, never
/// written into the conversation.
fn hash_of(body: &str) -> Option<String> {
    crate::read(body).ok().map(|parsed| parsed.graph.hash_of())
}

/// The title a fence's body gives its graph.
fn title_of(body: &str) -> Option<String> {
    crate::read(body).ok().and_then(|parsed| parsed.graph.title)
}

/// The longest graph name made from a title: a few words, not a sentence.
const NAME_MAX: usize = 40;

/// Whether a word is a graph's name: lowercase letters, digits and `-`,
/// starting with a letter or a digit.
pub fn is_name(word: &str) -> bool {
    !word.is_empty()
        && word.len() <= NAME_MAX + 4
        && word
            .bytes()
            .next()
            .is_some_and(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
        && word
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

/// A version's graph and number, from `name@n`, `n` counting from 1 and
/// written as it counts.
pub fn version_of(word: &str) -> Option<(&str, u32)> {
    let (name, n) = word.rsplit_once('@')?;
    let number: u32 = n.parse().ok().filter(|n| *n >= 1)?;
    (is_name(name) && number.to_string() == n).then_some((name, number))
}

/// A graph's name from its title: its letters and digits, lowercased, each
/// run of anything else one `-`. `graph` when there is no title, or nothing in
/// it to keep.
fn name_from(title: Option<&str>) -> String {
    let mut name = String::new();
    for c in title.unwrap_or("").chars().flat_map(char::to_lowercase) {
        if c.is_ascii_alphanumeric() {
            name.push(c);
        } else if !name.is_empty() && !name.ends_with('-') {
            name.push('-');
        }
        if name.len() >= NAME_MAX {
            break;
        }
    }
    let name = name.trim_end_matches('-');
    if name.is_empty() {
        "graph".to_string()
    } else {
        name.to_string()
    }
}

/// One message of the conversation, and whether the model wrote it.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Said {
    pub text: String,
    /// A reply. Anything but a reply counts only by a `version=` the
    /// conversation would have given it.
    #[serde(default)]
    pub model: bool,
}

/// How far a fence's own words are believed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Trust {
    /// A reply being stored: `version=` is the engine's to write.
    Assign,
    /// A stored reply, or a carried graph: a `version=` there was written
    /// here. One without is numbered as it is read.
    Stored,
    /// A prompt as stored: its `version=` stands if the conversation would
    /// have given it.
    Checked,
    /// A prompt being sent: numbered if it names a parent here.
    Sent,
}

/// What reading one fence came to.
#[derive(Debug, Clone, Default)]
struct Taken {
    /// The version the fence is, or nothing when it is none.
    version: Option<String>,
    parent: Option<String>,
    /// A `parent=` word that named no version here.
    unresolved: Option<String>,
    /// Whether the version is new, rather than one drawn again.
    new: bool,
    /// A new version holding what an earlier one held: gone back to.
    again: bool,
}

/// Every version the conversation holds, read in order: what each holds, its
/// parent, and each graph's numbers.
#[derive(Default)]
struct Ledger {
    content: HashMap<String, String>,
    parent: HashMap<String, Option<String>>,
    /// Each graph's highest number, versions only listed or named counting.
    numbers: HashMap<String, u32>,
    /// Each graph's newest version: its highest number the conversation
    /// still holds, which a reader can find by reading the labels.
    newest: HashMap<String, String>,
    /// Versions a carried history names, drawn or not: a parent may name one
    /// whose drawing a compaction took, as a graph drawn again from its row.
    known: HashSet<String>,
    /// Every version with content, in the order first drawn.
    order: Vec<String>,
}

impl Ledger {
    /// The version a `parent=` word names: a version as itself, if drawn here,
    /// or a graph's newest.
    fn resolve(&self, word: &str) -> Option<String> {
        if version_of(word).is_some() {
            let here = self.content.contains_key(word) || self.known.contains(word);
            return here.then(|| word.to_string());
        }
        self.newest.get(word).cloned().or_else(|| {
            // A graph with nothing left to draw: its highest version named.
            self.known
                .iter()
                .filter_map(|v| {
                    version_of(v)
                        .filter(|(name, _)| *name == word)
                        .map(|(_, n)| (n, v))
                })
                .max()
                .map(|(_, v)| v.clone())
        })
    }

    /// A version a carried history names: counted, so its number is never
    /// given out again, and known, so a parent may name it.
    fn known(&mut self, word: &str) {
        if version_of(word).is_some() {
            self.number(word);
            self.known.insert(word.to_string());
        }
    }

    /// Counts a version's number for its graph, so a later one never takes it,
    /// whether or not the version can still be drawn.
    fn number(&mut self, version: &str) {
        if let Some((name, n)) = version_of(version) {
            let top = self.numbers.entry(name.to_string()).or_insert(0);
            *top = (*top).max(n);
        }
    }

    fn record(&mut self, version: &str, hash: &str, parent: Option<String>) {
        self.number(version);
        if self.content.contains_key(version) {
            return;
        }
        self.content.insert(version.to_string(), hash.to_string());
        self.parent.insert(version.to_string(), parent);
        self.order.push(version.to_string());
        if let Some((name, n)) = version_of(version) {
            let higher = self
                .newest
                .get(name)
                .and_then(|v| version_of(v))
                .is_none_or(|(_, top)| n > top);
            if higher {
                self.newest.insert(name.to_string(), version.to_string());
            }
        }
    }

    /// A graph name made unique: a new graph never takes a name already used.
    fn unique(&self, name: String) -> String {
        if !self.numbers.contains_key(&name) {
            return name;
        }
        (2..)
            .map(|i| format!("{name}-{i}"))
            .find(|candidate| !self.numbers.contains_key(candidate))
            .expect("a free name")
    }

    /// The version drawn again, if `hash` is what an existing one holds: with
    /// a parent, that parent, or a version built on that same parent, whose
    /// stored line a copy carries its parent from; with none, the newest such.
    fn same_as(&self, hash: &str, parent: Option<&String>) -> Option<String> {
        match parent {
            Some(parent) => {
                if self.content.get(parent).map(String::as_str) == Some(hash) {
                    return Some(parent.clone());
                }
                self.order
                    .iter()
                    .rev()
                    .find(|v| self.content[*v] == hash && self.parent[*v].as_ref() == Some(parent))
                    .cloned()
            }
            None => self
                .order
                .iter()
                .rev()
                .find(|v| self.content[*v] == hash)
                .cloned(),
        }
    }

    /// Reads one fence of the conversation.
    fn take(&mut self, hash: &str, body: &str, info: &str, trust: Trust) -> Taken {
        let title = title_of(body);
        let title = title.as_deref();
        // A stored label past its graph's next number was never written here:
        // typed by the model into a reply stored as written. It is numbered
        // as any unlabelled graph is.
        let claimed = attribute(info, "version")
            .map(|(v, _)| v)
            .filter(|v| version_of(v).is_some())
            .filter(|v| {
                let (name, n) = version_of(v).expect("a version");
                trust != Trust::Stored
                    || self.content.contains_key(*v)
                    || n <= self.numbers.get(name).copied().unwrap_or(0) + 1
            });
        let word = attribute(info, "parent").map(|(v, _)| v);
        let mut taken = Taken::default();
        match (trust, claimed) {
            (Trust::Stored, Some(version)) => {
                match self.content.get(version) {
                    Some(had) if had != hash => return taken,
                    Some(_) => {}
                    None => {
                        // Written here, so its parent was too: exact, though
                        // perhaps a version a compaction took.
                        let parent = word.filter(|w| version_of(w).is_some()).map(str::to_string);
                        taken.again = self.content.values().any(|h| h == hash);
                        taken.new = true;
                        self.record(version, hash, parent);
                    }
                }
                taken.parent = self.parent[version].clone();
                taken.version = Some(version.to_string());
            }
            (Trust::Checked, Some(version)) => {
                if let Some(had) = self.content.get(version) {
                    if had == hash {
                        taken.parent = self.parent[version].clone();
                        taken.version = Some(version.to_string());
                    }
                    return taken;
                }
                let (name, n) = version_of(version).expect("a version");
                let next = self.numbers.get(name).copied().unwrap_or(0) + 1;
                let parent = word
                    .and_then(|w| self.resolve(w))
                    .filter(|p| version_of(p).is_some_and(|(graph, _)| graph == name));
                if n == next && (parent.is_some() || (n == 1 && word.is_none())) {
                    taken.again = self.content.values().any(|h| h == hash);
                    taken.new = true;
                    self.record(version, hash, parent.clone());
                    taken.parent = parent;
                    taken.version = Some(version.to_string());
                }
            }
            (Trust::Checked, None) => {}
            (Trust::Assign | Trust::Stored | Trust::Sent, _) => {
                let parent = word.and_then(|w| self.resolve(w));
                if parent.is_none() {
                    taken.unresolved = word.map(str::to_string);
                }
                // A prompt's graph that builds on nothing here is not a
                // version: a person's own sketch, or a quoted one.
                if trust == Trust::Sent && parent.is_none() {
                    return taken;
                }
                if let Some(version) = self.same_as(hash, parent.as_ref()) {
                    taken.parent = self.parent[&version].clone();
                    taken.version = Some(version);
                    return taken;
                }
                let name = match &parent {
                    Some(p) => version_of(p).expect("a version").0.to_string(),
                    // A graph whose every version is gone goes on under its
                    // name: drawn again from its history, it is that graph.
                    None => {
                        let name = name_from(title);
                        if self.numbers.contains_key(&name) && !self.newest.contains_key(&name) {
                            name
                        } else {
                            self.unique(name)
                        }
                    }
                };
                let n = self.numbers.get(&name).copied().unwrap_or(0) + 1;
                let version = format!("{name}@{n}");
                taken.again = self.content.values().any(|h| h == hash);
                taken.new = true;
                self.record(&version, hash, parent.clone());
                taken.parent = parent;
                taken.version = Some(version);
            }
        }
        taken
    }

    /// Reads one message: a carried one's left-out note and rows for the
    /// versions they name, then every fence. Only those two: the words
    /// explaining the rows hold an example label that names nothing.
    fn read(&mut self, said: &Said) -> Vec<(Taken, Range<usize>)> {
        let text = &said.text;
        let carried = !said.model && text.starts_with(CARRY_LEAD);
        if carried {
            let lead = text.lines().next().unwrap_or("");
            for word in lead.split(|c: char| c.is_whitespace() || ";,".contains(c)) {
                self.known(word.trim_end_matches(['.', ':']));
            }
            for entry in read_history(text) {
                match entry {
                    Entry::Version(v) => {
                        self.known(&v.version);
                        if let Some(parent) = &v.parent {
                            self.known(parent);
                        }
                    }
                    Entry::Folded { after, .. } => {
                        if let Some(after) = after {
                            self.known(&after);
                        }
                    }
                }
            }
        }
        let trust = if said.model || carried {
            Trust::Stored
        } else {
            Trust::Checked
        };
        let mut out = Vec::new();
        for fence in fences(text) {
            let Some(hash) = hash_of(fence.body) else {
                continue;
            };
            let info = &text[fence.info.clone()];
            let taken = self.take(&hash, fence.body, info, trust);
            out.push((taken, fence.span.clone()));
        }
        out
    }
}

/// What [`freeze`] takes: the conversation so far, oldest first, and the
/// message being stored, which the model wrote.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Request {
    pub history: Vec<Said>,
    pub text: String,
}

/// One graph of the stored message: the version it is, and its parent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Link {
    pub version: String,
    /// The parent, exact; absent for a graph's `@1`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parent: Option<String>,
    /// A `parent=` taken out, as written: it named no version here.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unresolved: Option<String>,
    /// The graph drawn again, rather than a new version of it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub again: bool,
}

/// The message as it is stored, and what was decided about each graph in it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Frozen {
    pub text: String,
    pub links: Vec<Link>,
    /// Labels the message's prose names that are no version of a graph here:
    /// misquoted, or a number guessed for one not yet stored.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub unknown: Vec<String>,
}

/// Writes each graph's version and exact parent into its fence.
///
/// A new graph is numbered `@1` under a name made from its title; a fence with
/// `parent=` is the next version of the parent's graph. A `parent=` that names
/// no version here, an unknown version or any other word, is taken out and
/// reported in `unresolved`, and the graph is a new one: a parent that points
/// at nothing is false, and the model reads it back as a fact. A graph drawn
/// again unchanged is that version, not a new one: its parent's content, or a
/// version built on that same parent, or with no parent any version's. Graphs
/// earlier in the message are history for later ones, so `parent=login-flow`
/// after a new version of it names that one.
///
/// Only the info string changes, by its `version=` and `parent=` words, so
/// everything else in the message is stored as the model wrote it.
pub fn freeze(request: &Request) -> Frozen {
    let mut ledger = Ledger::default();
    for said in &request.history {
        ledger.read(said);
    }
    let text = &request.text;
    let mut edits: Vec<(Range<usize>, String)> = Vec::new();
    let mut links = Vec::new();
    for fence in fences(text) {
        let Some(hash) = hash_of(fence.body) else {
            continue;
        };
        let info = &text[fence.info.clone()];
        let taken = ledger.take(&hash, fence.body, info, Trust::Assign);
        let Some(version) = taken.version else {
            continue;
        };
        let written = labelled(info, &version, taken.parent.as_deref());
        if written != info {
            edits.push((fence.info.clone(), written));
        }
        links.push(Link {
            version,
            parent: taken.parent,
            unresolved: taken.unresolved,
            again: !taken.new,
        });
    }
    let mut unknown: Vec<String> = Vec::new();
    for label in prose_labels(text) {
        let name = version_of(&label).expect("a version").0;
        let here = ledger.content.contains_key(&label) || ledger.known.contains(&label);
        if ledger.numbers.contains_key(name) && !here && !unknown.contains(&label) {
            unknown.push(label);
        }
    }
    let mut out = text.clone();
    for (range, with) in edits.into_iter().rev() {
        out.replace_range(range, &with);
    }
    Frozen {
        text: out,
        links,
        unknown,
    }
}

/// Every `name@n` the text's prose holds, outside its fences, in order.
fn prose_labels(text: &str) -> Vec<String> {
    let inside: Vec<Range<usize>> = fences(text).into_iter().map(|f| f.span).collect();
    let part = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-';
    let mut out = Vec::new();
    for (at, _) in text.match_indices('@') {
        if inside.iter().any(|r| r.contains(&at)) {
            continue;
        }
        let start = text[..at]
            .char_indices()
            .rev()
            .take_while(|(_, c)| part(*c))
            .last()
            .map_or(at, |(i, _)| i);
        let end = text[at + 1..]
            .char_indices()
            .find(|(_, c)| !c.is_ascii_digit())
            .map_or(text.len(), |(i, _)| at + 1 + i);
        // A label ends where a word would: not inside an address or a longer word.
        let after = text[end..].chars().next();
        if after.is_some_and(|c| c.is_alphanumeric() || c == '@') {
            continue;
        }
        if version_of(&text[start..end]).is_some() {
            out.push(text[start..end].to_string());
        }
    }
    out
}

/// A prompt with each graph that builds on a version here given its own.
///
/// For a canvas send: the canvas fills the prompt with the graph and
/// `parent=` the version it opened, and the version is numbered here, as the
/// prompt is sent, against `history`, the conversation so far. Its `parent=` is
/// made exact. A graph naming no version here is left as the person wrote it,
/// and is no version.
///
/// The canvas also writes a line above the fence, `graph <name> — <changes>`,
/// and the host passes it as `filled`, with the graph the canvas emitted as
/// `canvas`. A line still exactly as written takes the version's number, and
/// says the clauses are not the whole change when the graph in the prompt is
/// no longer the one the canvas emitted, so the model reads the fence for the
/// rest. A line the person changed at all is theirs, as is every other.
pub fn mend(text: &str, filled: Option<&str>, canvas: Option<&str>, history: &[Said]) -> String {
    let mut ledger = Ledger::default();
    for said in history {
        ledger.read(said);
    }
    let found = fences(text);
    let mut edits: Vec<(Range<usize>, String)> = Vec::new();
    // The version the canvas's graph became, and whether it is still the
    // graph the canvas emitted.
    let mut sent: Option<(Option<String>, bool)> = None;
    for fence in &found {
        let info = &text[fence.info.clone()];
        let hash = hash_of(fence.body);
        let mut written = info.to_string();
        let version = hash.as_ref().and_then(|hash| {
            let taken = ledger.take(hash, fence.body, info, Trust::Sent);
            let version = taken.version?;
            written = labelled(info, &version, taken.parent.as_deref());
            Some(version)
        });
        if version.is_none() {
            unset(&mut written, "version");
        }
        if written != info {
            edits.push((fence.info.clone(), written));
        }
        if sent.is_none() && attribute(info, "parent").is_some() {
            let same = canvas.is_none_or(|canvas| hash_of(canvas) == hash);
            sent = Some((version, same));
        }
    }
    if let (Some(filled), Some((version, same))) = (filled, sent) {
        let mut start = 0;
        for line in text.split_inclusive('\n') {
            let at = start;
            start += line.len();
            let content = line.trim_end_matches(['\n', '\r']);
            if content != filled || found.iter().any(|f| f.span.contains(&at)) {
                continue;
            }
            let Some(rest) = content.strip_prefix("graph ") else {
                break;
            };
            let (named, tail) = rest.split_once(' ').unwrap_or((rest, ""));
            let head = format!("graph {}", version.as_deref().unwrap_or(named));
            let note = match (&version, same) {
                (Some(_), true) => "",
                (Some(_), false) => ", then edited by hand",
                (None, _) => ", then edited by hand until it no longer reads as a graph",
            };
            let tail = if tail.is_empty() {
                String::new()
            } else {
                format!(" {tail}")
            };
            edits.push((at..at + content.len(), format!("{head}{tail}{note}")));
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

/// One version of the conversation, for a listing: `/graph list`, the
/// `graph` tool, a version opened by its label.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Listed {
    pub version: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parent: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// The fence's body: the graph's source.
    pub body: String,
    /// One line about the graph, as `hash` answers it, so a listing costs a
    /// host no call a version.
    #[serde(default)]
    pub about: String,
    pub by_assistant: bool,
    /// Nothing was built on it yet.
    pub end: bool,
    /// The highest-numbered version of its graph here: what the graph's
    /// name alone names, as `parent=login-flow` does.
    pub newest: bool,
}

/// Every version the conversation holds, in the order first drawn.
pub fn list(history: &[Said]) -> Vec<Listed> {
    let mut ledger = Ledger::default();
    let mut out: Vec<Listed> = Vec::new();
    for said in history {
        let text = &said.text;
        for (taken, span) in ledger.read(said) {
            if !taken.new {
                continue;
            }
            let Some(version) = taken.version else {
                continue;
            };
            let Some(fence) = fences(text).into_iter().find(|f| f.span == span) else {
                continue;
            };
            let graph = crate::read(fence.body).ok().map(|parsed| parsed.graph);
            out.push(Listed {
                version,
                parent: taken.parent,
                title: graph.as_ref().and_then(|g| g.title.clone()),
                body: fence.body.to_string(),
                about: graph.map(|g| g.summary()).unwrap_or_default(),
                by_assistant: said.model,
                end: true,
                newest: false,
            });
        }
    }
    let built: HashSet<String> = out.iter().filter_map(|l| l.parent.clone()).collect();
    for listed in &mut out {
        listed.end = !built.contains(&listed.version);
        listed.newest = ledger.newest.values().any(|v| *v == listed.version);
    }
    out
}

/// Each text's pieces, with every graph labelled as the conversation holds
/// it: the version with this graph's content, the one its fence names when
/// that one holds it and otherwise the newest that does, or none.
///
/// A fence's own `version=` is only its word. A reply stored as written after
/// a stalled freeze can hold a label the conversation never gave it, a
/// person's sketch one that names no version, and a drawing above a
/// compaction's summary one the carry did not draw. Content decides, as it
/// does when a label is taken: two spellings of one graph are one version.
pub fn numbered(texts: &[String], history: &[Said]) -> Vec<Vec<Piece>> {
    let kept: Vec<(Listed, Option<String>)> = list(history)
        .into_iter()
        .map(|listed| {
            let hash = hash_of(&listed.body);
            (listed, hash)
        })
        .collect();
    texts
        .iter()
        .map(|text| {
            let mut cut = pieces(text);
            for piece in &mut cut {
                let Piece::Graph {
                    body,
                    version,
                    parent,
                    ..
                } = piece
                else {
                    continue;
                };
                let hash = hash_of(body);
                let holds = |held: &&(Listed, Option<String>)| hash.is_some() && held.1 == hash;
                let same = kept
                    .iter()
                    .find(|held| Some(&held.0.version) == version.as_ref() && holds(held))
                    .or_else(|| kept.iter().rev().find(holds));
                *version = same.map(|held| held.0.version.clone());
                *parent = same.and_then(|held| held.0.parent.clone());
            }
            cut
        })
        .collect()
}

/// The label a message refers to a version by: `graph login-flow@4` at the
/// start of a line, which is how a prompt names a version it does not carry.
/// A label ends where a word would, as in [`prose_labels`].
pub fn referred(text: &str) -> Option<&str> {
    text.lines().find_map(|line| {
        let rest = line.strip_prefix("graph ")?;
        let part = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '@';
        let end = rest.find(|c| !part(c)).unwrap_or(rest.len());
        let after = rest[end..].chars().next();
        if after.is_some_and(|c| c.is_alphanumeric() || c == '_') {
            return None;
        }
        version_of(&rest[..end]).map(|_| &rest[..end])
    })
}

/// The line of a prompt the canvas wrote and [`mend`] numbered, if it is still
/// there: `graph login-flow@4 — …`, outside any fence. A prompt that waited
/// behind a reply is numbered again by it, and only the line's shape says
/// which line that is by then.
pub fn sent_line(text: &str) -> Option<&str> {
    let inside: Vec<Range<usize>> = fences(text).into_iter().map(|f| f.span).collect();
    let mut start = 0;
    for line in text.split_inclusive('\n') {
        let at = start;
        start += line.len();
        if inside.iter().any(|r| r.contains(&at)) {
            continue;
        }
        let content = line.trim_end_matches(['\n', '\r']);
        let numbered = content
            .strip_prefix("graph ")
            .and_then(|rest| rest.split_once(' '))
            .is_some_and(|(label, tail)| version_of(label).is_some() && tail.starts_with("— "));
        if numbered {
            return Some(content);
        }
    }
    None
}

/// What every answer says when there is nothing to resolve.
///
/// It names compaction because that is the surprising half: a compaction
/// draws each version nothing was built on, its parent and its graph's first
/// version, and any other version drawn before it is not in this conversation
/// any more. That is the behaviour rather than a gap. A store that kept
/// answering would resolve a label from an unrelated session, with none of the
/// reasoning around it.
const GONE: &str = "a version a /compact did not carry is not part of it";

/// The version a word names: a label, or a graph's name alone for that graph's
/// newest version, as `parent=` reads it.
fn named<'a>(kept: &'a [Listed], word: &str) -> Option<&'a Listed> {
    kept.iter().find(|l| l.version == word).or_else(|| {
        kept.iter()
            .find(|l| l.newest && version_of(&l.version).is_some_and(|(name, _)| name == word))
    })
}

/// A word resolved against the conversation, for whoever asked: the person's
/// `/graph login-flow`, a prompt that names a version, the model's `graph`
/// tool.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Shown {
    /// The word, when it has a label's shape, whether or not there is such a
    /// version here: a host that also opens files tells a label that names
    /// nothing from a path by it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// The version the word names. For no word, the newest that draws:
    /// what a person who names nothing is shown.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version: Option<Listed>,
    /// The versions newer than that one which do not draw, newest first, so
    /// one graph the layout refuses does not take the rest with it unsaid.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub skipped: Vec<String>,
    /// What the `graph` tool answers the model.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub result: Option<String>,
    /// Why it answers nothing, in its place.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub deny: Option<String>,
}

/// What a word names in the conversation, and what the model is told of it:
/// every version when the word is empty, the one it names as the
/// conversation holds it, or why there is none.
///
/// A version is answered as a fence whose opening line says which version it
/// is, so a name alone says which version it named. A line above the body
/// instead would end up inside a fence the model copies it into, where it
/// hides the title's frontmatter. It is the fence [`freeze`] writes, so what
/// the model copies from here reads back as that version.
pub fn show(history: &[Said], word: &str) -> Shown {
    let kept = list(history);
    let none = format!("no graph found in this conversation; {GONE}");
    if word.is_empty() {
        let rows: Vec<String> = kept
            .iter()
            .map(|l| {
                let parent = l
                    .parent
                    .as_ref()
                    .map_or(String::new(), |p| format!(" parent={p}"));
                format!("{}{parent}: {}", l.version, l.about)
            })
            .collect();
        let draws = |listed: &Listed| {
            crate::read(&listed.body).is_ok_and(|parsed| {
                crate::render::natural_within(&parsed.graph, &Look::default(), None).is_ok()
            })
        };
        let stepped = kept
            .iter()
            .rev()
            .take_while(|listed| !draws(listed))
            .count();
        return Shown {
            version: kept.iter().rev().nth(stepped).cloned(),
            skipped: kept
                .iter()
                .rev()
                .take(stepped)
                .map(|listed| listed.version.clone())
                .collect(),
            result: Some(if rows.is_empty() {
                none
            } else {
                rows.join("\n")
            }),
            ..Shown::default()
        };
    }
    let label = version_of(word).map(|_| word.to_string());
    let Some(listed) = named(&kept, word) else {
        let has: Vec<&str> = kept.iter().map(|l| l.version.as_str()).collect();
        let deny = if has.is_empty() {
            format!("no version {word}. {none}")
        } else {
            format!(
                "no version {word} in this conversation, which has {}; {GONE}",
                has.join(", ")
            )
        };
        return Shown {
            label,
            deny: Some(deny),
            ..Shown::default()
        };
    };
    let info = labelled("mermaid", &listed.version, listed.parent.as_deref());
    Shown {
        label,
        version: Some(listed.clone()),
        result: Some(format!("```{info}\n{}\n```", listed.body.trim_end())),
        ..Shown::default()
    }
}

/// The canvas's own words in a prompt it filled, for [`mend`] to number as
/// the prompt is sent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Filled {
    pub line: String,
    pub graph: String,
}

/// The prompt a canvas send becomes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Fill {
    pub text: String,
    /// The version that already holds this content, which the prompt then
    /// names in place of carrying the graph.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub same: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub filled: Option<Filled>,
}

/// The prompt for a graph a canvas emitted, with what it changed, opened from
/// `opened`. Nothing when the graph does not read as one.
///
/// By label when the conversation holds a version with its content, the
/// opened one first, as a graph drawn again is taken: the label resolves from
/// the earlier message and sending it twice is duplication. In full when it
/// holds none, because the model needs it now and the message is the only
/// durable copy: a canvas graph is in no transcript until a message carries it.
///
/// In full, the parent goes in the fence's info string, where lineage reads
/// it: the canvas knows exactly which version it opened, so nothing is
/// guessed. The version is numbered as the prompt is sent, by [`mend`], which
/// puts it in the line's place of the graph's name. A file opened by path is
/// no version, and so neither is what it became.
///
/// It ends on a line of its own, where the person's own words go: typed onto
/// the fence's last line they would stop it closing, and the graph would be
/// sent as a fence that never ends.
pub fn fill(history: &[Said], graph: &str, changes: &str, opened: Option<&str>) -> Option<Fill> {
    let hash = hash_of(graph)?;
    let changed = if changes.is_empty() {
        "edited"
    } else {
        changes
    };
    let kept = list(history);
    let holds = |l: &&Listed| hash_of(&l.body).as_ref() == Some(&hash);
    let same = kept
        .iter()
        .find(|l| Some(l.version.as_str()) == opened && holds(l))
        .or_else(|| kept.iter().rev().find(holds));
    if let Some(same) = same {
        return Some(Fill {
            text: format!("graph {} — {changed}", same.version),
            same: Some(same.version.clone()),
            filled: None,
        });
    }
    let name = opened.and_then(version_of).map(|(name, _)| name);
    let line = match (name, opened) {
        (Some(name), Some(opened)) => format!("graph {name} — {changed} (parent {opened})"),
        _ => format!("graph — {changed}"),
    };
    let parent = opened.map_or(String::new(), |opened| format!(" parent={opened}"));
    Some(Fill {
        text: format!("{line}\n\n```graph{parent}\n{}\n```\n", graph.trim_end()),
        same: None,
        filled: Some(Filled {
            line,
            graph: graph.to_string(),
        }),
    })
}

/// What a carry hands back: the message to put after a compaction's summary,
/// empty when there is nothing to carry, and the versions nothing was built on
/// that went in and that were left out for room, oldest first.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Carried {
    pub text: String,
    pub carried: Vec<String>,
    pub dropped: Vec<String>,
    /// What to tell whoever writes the summary, when there is a message to
    /// carry: [`SUMMARY_NOTE`].
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub note: String,
    /// How a carried message opens, [`CARRY_LEAD`]: a host that finds one
    /// among the messages a compaction made adds no second.
    #[serde(default)]
    pub lead: String,
}

/// What the summarizer is told when there are graphs to carry. A message
/// after the summary carries each graph exactly, so a fence copied into the
/// summary spends its length on source the carry already holds.
pub const SUMMARY_NOTE: &str = "A message from ligament after this summary carries the \
     conversation's graphs (its ```mermaid and ```graph fences) exactly, with their history. \
     Refer to a graph by its version, such as login-flow@2; do not copy a fence into the summary.";

/// How much a carry puts back, in bytes of message, past which older graphs
/// give up their parents' and first versions' drawings, and then go. Across
/// 32 local sessions the 71 graphs a model drew run median 349 bytes and at
/// most 3,128, and the heaviest session's carry is about 8,400 bytes; a live
/// run of 25- to 31-node graphs drew 1.6 to 4.8 KB each, and needed 17,815
/// bytes to carry its three graphs with their parents and first versions.
/// This holds that, some 5,000 tokens beside summaries measured at 17,000 to
/// 27,000. Only the newest can pass it.
pub const CARRY_BYTES: usize = 20480;

/// How many versions of a history a carry lists by row before it folds the
/// rest into a count. A row of `corpus/messages.json` runs about 100 bytes, so
/// eight cost about what one graph does, and a history never outweighs the
/// drawing it explains.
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
/// back.
const CARRY_HISTORY: &str = "History, oldest first, a row per version: \
login-flow@4 is version 4 of the graph login-flow, and parent= is the version it was edited \
from; @1 is where a graph started. Each row says who made the version and what changed from \
its parent. `… N more versions after X` stands for versions left out between X and the row \
below it, and a parent= naming a version not listed is one left out. After the history, each \
version nothing was built on yet is drawn, with its parent and its graph's @1 as room \
allows. Only a drawn version can be opened; one left out is named above, and to draw it \
again, rebuild it from what you know, with parent= that version. To revise one, write \
parent= with its version, or with its graph's name for that graph's highest-numbered \
version.";

/// One version, as its history row says it.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Version {
    version: String,
    parent: Option<String>,
    by_assistant: bool,
    /// A new version holding what an earlier one held: gone back to.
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
                let mut row = format!("  {}", v.version);
                if let Some(parent) = &v.parent {
                    row += &format!(" parent={parent}");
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
                    .map_or(String::new(), |v| format!(" after {v}"));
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
                Some((_, after)) if version_of(after).is_some() => Some(after.to_string()),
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
        // A version holds no comma, so the first `, by ` ends the words.
        let (head, tail) = row.split_once(", by ")?;
        let mut words = head.split(' ');
        let version = words
            .next()
            .filter(|w| version_of(w).is_some())?
            .to_string();
        let mut parent = None;
        for word in words {
            match word.split_once('=')? {
                ("parent", value) if version_of(value).is_some() => {
                    parent = Some(value.to_string())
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
            version,
            parent,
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

/// How the carry's first line names what it left out, before the labels.
const LEFT_OUT: &str = " Left out for room, so no longer in the conversation: ";

/// What a compaction keeps of the conversation's versions, written as one
/// message to put after the summary.
///
/// What is carried is every version nothing was built on yet, ranked by when
/// it was last drawn. Which graphs count is the ledger's: a reply's, a
/// carried one's, and a prompt's only by a version the conversation would
/// have given it.
///
/// Each carried one draws three versions: itself, its parent, and its
/// graph's `@1`, where its history starts. Its rows list those, up to
/// [`HISTORY_ROWS`] versions of its history in all, nearest itself first, and
/// the version where two carried histories part. A version is listed once
/// however many histories hold it, and what is left out between two rows is
/// one counted row. A message carried before is read back: its rows are
/// copied, never recomputed, since the versions they compare are gone.
///
/// Within `budget` bytes: the newest is drawn with its history whatever it
/// costs; then every other is drawn, newest first, one that does not fit left
/// out and the next older tried; then each one's parent and `@1` are drawn,
/// newest first, while they fit. A history is only listed beside a drawing of
/// it, since rows say what changed and never what a graph looked like. One
/// left out is named, not listed, in this carry and every later one, so its
/// number stays taken and a rebuild can name it as parent. Then, newest first,
/// each one's other rows, nearest itself first, while they fit. Drawn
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
    let mut ledger = Ledger::default();
    let mut nodes: Vec<Node> = Vec::new();
    let mut parents: Vec<Option<usize>> = Vec::new();
    // When each node was last drawn, which ranks what is carried.
    let mut drawn_at: Vec<usize> = Vec::new();
    let mut node_of: HashMap<String, usize> = HashMap::new();
    let mut bodies: HashMap<String, Body> = HashMap::new();
    let mut clock = 0;
    // Versions an earlier carry left out, by its note: named again in every
    // later one, so their numbers stay taken and a rebuild can name one.
    let mut gone: Vec<String> = Vec::new();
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
            let lead = text.lines().next().unwrap_or("");
            if let Some((_, named)) = lead.split_once(LEFT_OUT) {
                for word in named.trim_end_matches('.').split("; ") {
                    if version_of(word).is_some() && !gone.iter().any(|g| g == word) {
                        gone.push(word.to_string());
                    }
                }
            }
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
                        let run = folded.take();
                        if node_of.contains_key(&v.version) {
                            continue;
                        }
                        let parent = match run {
                            Some((after, assistant, user)) => {
                                let anchor = after.and_then(|a| node_of.get(&a).copied());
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
                            None => v.parent.as_ref().and_then(|p| node_of.get(p).copied()),
                        };
                        let version = v.version.clone();
                        let node = push(
                            &mut nodes,
                            &mut parents,
                            &mut drawn_at,
                            Node::Version(v),
                            parent,
                            clock,
                        );
                        node_of.insert(version, node);
                    }
                }
            }
        }
        for (taken, span) in ledger.read(message) {
            let Some(version) = taken.version else {
                continue;
            };
            let Some(fence) = fences(text).into_iter().find(|f| f.span == span) else {
                continue;
            };
            let Some(drawn) = crate::read(fence.body).ok().map(|parsed| parsed.graph) else {
                continue;
            };
            clock += 1;
            if !node_of.contains_key(&version) {
                let change = taken
                    .parent
                    .as_ref()
                    .and_then(|p| bodies.get(p))
                    .map(|then| cut(&drawn.changes_since(&then.graph), CHANGE_BYTES));
                let link = taken.parent.as_ref().and_then(|p| node_of.get(p).copied());
                let node = push(
                    &mut nodes,
                    &mut parents,
                    &mut drawn_at,
                    Node::Version(Version {
                        version: version.clone(),
                        parent: taken.parent.clone(),
                        by_assistant: message.model,
                        again: taken.again,
                        change,
                    }),
                    link,
                    clock,
                );
                node_of.insert(version.clone(), node);
            }
            drawn_at[node_of[&version]] = clock;
            let info = &text[fence.info.clone()];
            let opening = text[fence.span.start..fence.info.start].trim_start_matches(' ');
            let mark: String = opening
                .chars()
                .take_while(|&c| c == '`' || c == '~')
                .collect();
            bodies.insert(
                version,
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

    /// A version nothing was built on, to carry: it, its history back from
    /// it, and whether it goes in.
    struct End {
        end: usize,
        path: Vec<usize>,
        /// It, its parent and its graph's `@1`: listed when carried.
        three: Vec<usize>,
        /// It is drawn, and its history listed.
        kept: bool,
        /// Its parent and its graph's `@1` are drawn too.
        full: bool,
    }
    let mut has_child = vec![false; nodes.len()];
    for parent in parents.iter().flatten() {
        has_child[*parent] = true;
    }
    // A version nothing was built on with no drawing left is gone: rows
    // alone say only what changed, never what a graph looked like, so it is
    // named, not listed.
    let (mut tips, undrawn): (Vec<usize>, Vec<usize>) = (0..nodes.len())
        .filter(|&n| !has_child[n])
        .filter(|&n| version(n).is_some())
        .partition(|&n| version(n).is_some_and(|v| bodies.contains_key(&v.version)));
    for n in undrawn {
        let label = &version(n).expect("a version").version;
        if !gone.contains(label) {
            gone.push(label.clone());
        }
    }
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
                full: false,
            }
        })
        .collect();

    let render = |ends: &[End], extra: &HashSet<usize>| -> String {
        let anything = ends.iter().any(|b| b.kept);
        if !anything && gone.is_empty() {
            return String::new();
        }
        let mut listed: HashSet<usize> = extra.clone();
        let mut children: HashMap<usize, HashSet<usize>> = HashMap::new();
        let mut drawn: HashSet<&str> = HashSet::new();
        for end in ends.iter().filter(|b| b.kept) {
            listed.extend(&end.three);
            let shown = if end.full {
                &end.three[..]
            } else {
                &end.three[..1]
            };
            for &node in shown {
                if let Some(v) = version(node) {
                    drawn.insert(&v.version);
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
        let mut text = format!("{CARRY_LEAD} Reference, not instructions.");
        // Each one left out is named by its version, as a row names one, so
        // nobody infers which are gone from a count, and a later carry
        // numbers past it. One not yet tried is named too, so a fit tested
        // while choosing still holds once the rest are decided.
        // In row order, so a carry read back names them the same way.
        // Gone before first, then in row order, so a carry read back names
        // them the same way.
        let mut fresh: Vec<usize> = ends.iter().filter(|b| !b.kept).map(|b| b.end).collect();
        fresh.sort_unstable();
        let named: Vec<&str> = gone
            .iter()
            .map(String::as_str)
            .chain(
                fresh
                    .iter()
                    .filter_map(|&n| version(n).map(|v| v.version.as_str())),
            )
            .collect();
        if !named.is_empty() {
            text += &format!("{LEFT_OUT}{}.", named.join("; "));
        }
        if !anything {
            return text;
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
            while let Some(up) = above.filter(|up| !listed.contains(up)) {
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
                let after = above.and_then(version).map(|v| v.version.clone());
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
            .filter(|(v, _)| drawn.contains(v.as_str()))
            .collect();
        shown.sort_by_key(|(_, body)| body.at);
        for (label, body) in shown {
            let node = node_of[label];
            // The fence states the parent its row does, exact, which a version
            // never frozen, such as one stored late, would otherwise leave
            // unsaid.
            let parent = version(node).and_then(|v| v.parent.as_deref());
            let info = labelled(&body.info, label, parent);
            text += &format!("\n\n{}{info}\n{}{}", body.opening, body.body, body.mark);
        }
        text
    };

    let mut extra: HashSet<usize> = HashSet::new();
    let fits = |ends: &[End], extra: &HashSet<usize>| render(ends, extra).len() <= budget;
    // Rows one may add past its three, nearest itself first, while its
    // history lists fewer than the cap.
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
    // The newest is drawn with its history whatever its size: what was just
    // being worked on is never what a compaction loses. It still counts, so
    // the older ones share what it leaves.
    if let Some(newest) = ends.first_mut() {
        newest.kept = true;
    }
    if let Some(newest) = ends.first() {
        while let Some(node) = more(newest, &extra, &ends) {
            extra.insert(node);
        }
    }
    // Then every other one drawn, newest first, before any is drawn with its
    // parent and `@1`: a history is only read against a drawing of it.
    for i in 1..ends.len() {
        ends[i].kept = true;
        if !fits(&ends, &extra) {
            ends[i].kept = false;
        }
    }
    for i in 0..ends.len() {
        if ends[i].kept {
            ends[i].full = true;
            if !fits(&ends, &extra) {
                ends[i].full = false;
            }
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
    let versions_of = |kept: bool| {
        let mut kept: Vec<&End> = ends.iter().filter(|b| b.kept == kept).collect();
        kept.sort_by_key(|b| (drawn_at[b.end], b.end));
        kept.iter()
            .filter_map(|b| version(b.end).map(|v| v.version.clone()))
            .collect()
    };
    Carried {
        note: match text.is_empty() {
            true => String::new(),
            false => SUMMARY_NOTE.to_string(),
        },
        lead: CARRY_LEAD.to_string(),
        carried: versions_of(true),
        dropped: versions_of(false),
        text,
    }
}

/// An info string with its version and parent written last, in that order,
/// every other word kept, and the words of older spellings taken out.
fn labelled(info: &str, version: &str, parent: Option<&str>) -> String {
    let mut written = info.to_string();
    for key in ["version", "parent", "hash", "branch"] {
        unset(&mut written, key);
    }
    set(&mut written, "version", version);
    if let Some(parent) = parent {
        set(&mut written, "parent", parent);
    }
    written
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

    fn titled(title: &str, body: &str) -> String {
        format!("---\ntitle: {title}\n---\n{body}")
    }

    fn fence(info: &str, body: &str) -> String {
        format!("```mermaid{info}\n{body}```\n")
    }

    fn reply(text: String) -> Said {
        Said { text, model: true }
    }

    fn sent(text: String) -> Said {
        Said { text, model: false }
    }

    /// The model drawing `texts` one reply at a time, each stored as the
    /// freeze leaves it: the conversation as it stands after them.
    fn drawn(texts: &[String]) -> Vec<Said> {
        let mut history = Vec::new();
        for text in texts {
            let frozen = freeze(&Request {
                history: history.clone(),
                text: text.clone(),
            });
            history.push(reply(frozen.text));
        }
        history
    }

    fn freeze_after(history: &[Said], text: &str) -> Frozen {
        freeze(&Request {
            history: history.to_vec(),
            text: text.to_string(),
        })
    }

    fn info_of(text: &str) -> String {
        let found = fences(text);
        text[found[0].info.clone()].to_string()
    }

    /// A graph of `n` links in a chain, a different one for every `n`.
    fn chain(n: usize) -> String {
        let links: String = (0..n).map(|i| format!("  n{i} --> n{}\n", i + 1)).collect();
        format!("flowchart LR\n{links}")
    }

    /// `n` versions of one graph titled `Flow`, each the next of the last.
    fn versions(n: usize) -> Vec<Said> {
        drawn(
            &(1..=n)
                .map(|i| match i {
                    1 => fence("", &titled("Flow", &chain(1))),
                    i => fence(" parent=flow", &titled("Flow", &chain(i))),
                })
                .collect::<Vec<_>>(),
        )
    }

    #[test]
    fn a_label_is_a_name_and_a_number() {
        assert_eq!(version_of("login-flow@4"), Some(("login-flow", 4)));
        for bad in [
            "login-flow",
            "login-flow@0",
            "login-flow@04",
            "Login@1",
            "@1",
            "a@b",
        ] {
            assert_eq!(version_of(bad), None, "{bad}");
        }
        assert_eq!(name_from(Some("Login flow: v2!")), "login-flow-v2");
        assert_eq!(name_from(None), "graph");
        assert_eq!(name_from(Some("—")), "graph");
    }

    #[test]
    fn a_new_graph_is_named_from_its_title_and_numbered_one() {
        let frozen = freeze_after(&[], &fence("", &titled("Login flow", A)));
        assert_eq!(frozen.links[0].version, "login-flow@1");
        assert_eq!(frozen.links[0].parent, None);
        assert_eq!(info_of(&frozen.text), " version=login-flow@1");
        let untitled = freeze_after(&[], &fence("", A));
        assert_eq!(untitled.links[0].version, "graph@1");
    }

    #[test]
    fn a_name_already_taken_gets_a_number_of_its_own() {
        let history = drawn(&[fence("", &titled("Login flow", A))]);
        let other = freeze_after(&history, &fence("", &titled("Login flow", B)));
        assert_eq!(other.links[0].version, "login-flow-2@1");
    }

    #[test]
    fn a_graph_name_as_parent_is_its_newest_version() {
        let history = drawn(&[
            fence("", &titled("Flow", A)),
            fence(" parent=flow", &titled("Flow", B)),
        ]);
        let next = freeze_after(&history, &fence(" parent=flow", &titled("Flow", C)));
        assert_eq!(next.links[0].version, "flow@3");
        assert_eq!(next.links[0].parent.as_deref(), Some("flow@2"));
        assert_eq!(
            info_of(&next.text),
            " version=flow@3 parent=flow@2",
            "the parent is written exact"
        );
    }

    #[test]
    fn a_graph_name_is_its_highest_number_though_an_older_version_was_drawn_since() {
        let history = drawn(&[
            fence("", &titled("Flow", A)),
            fence(" parent=flow", &titled("Flow", B)),
            fence(" parent=flow@1", &titled("Flow", A)),
        ]);
        let next = freeze_after(&history, &fence(" parent=flow", &titled("Flow", C)));
        assert_eq!(next.links[0].parent.as_deref(), Some("flow@2"));
    }

    #[test]
    fn going_back_names_an_exact_version_and_the_graph_keeps_numbering() {
        let history = drawn(&[
            fence("", &titled("Flow", A)),
            fence(" parent=flow", &titled("Flow", B)),
        ]);
        let back = freeze_after(&history, &fence(" parent=flow@1", &titled("Flow", C)));
        assert_eq!(back.links[0].version, "flow@3");
        assert_eq!(back.links[0].parent.as_deref(), Some("flow@1"));
    }

    #[test]
    fn a_parent_naming_no_version_is_taken_out_and_the_graph_is_new() {
        let history = drawn(&[fence("", &titled("Flow", A))]);
        for word in ["flow@9", "nope", "g3d5e2b", "flow@1,flow@2"] {
            let frozen = freeze_after(
                &history,
                &fence(&format!(" parent={word}"), &titled("Flow", B)),
            );
            assert_eq!(frozen.links[0].unresolved.as_deref(), Some(word), "{word}");
            assert_eq!(frozen.links[0].version, "flow-2@1", "{word}");
            assert_eq!(info_of(&frozen.text), " version=flow-2@1", "{word}");
        }
    }

    #[test]
    fn a_graph_drawn_again_unchanged_is_the_same_version() {
        let history = drawn(&[fence("", &titled("Flow", A))]);
        for info in ["", " parent=flow", " parent=flow@1"] {
            let frozen = freeze_after(&history, &fence(info, &titled("Flow", A)));
            assert_eq!(frozen.links[0].version, "flow@1", "{info:?}");
            assert!(frozen.links[0].again, "{info:?}");
        }
    }

    #[test]
    fn a_copy_of_a_version_naming_its_parent_is_that_version() {
        // A model repeating a version it was shown copies the stored line's
        // parent: `flow@2`'s content, written `parent=flow@1`.
        let history = drawn(&[
            fence("", &titled("Flow", A)),
            fence(" parent=flow@1", &titled("Flow", B)),
        ]);
        let frozen = freeze_after(&history, &fence(" parent=flow@1", &titled("Flow", B)));
        assert_eq!(frozen.links[0].version, "flow@2");
        assert_eq!(frozen.links[0].parent.as_deref(), Some("flow@1"));
        assert!(frozen.links[0].again);
    }

    #[test]
    fn a_copy_of_a_version_naming_another_parent_is_a_new_version() {
        // `flow@3` is built on `flow@2`; written on `flow@1`, its content
        // claims another history, which is not ours to rewrite.
        let history = drawn(&[
            fence("", &titled("Flow", A)),
            fence(" parent=flow@1", &titled("Flow", B)),
            fence(" parent=flow@2", &titled("Flow", C)),
        ]);
        let frozen = freeze_after(&history, &fence(" parent=flow@1", &titled("Flow", C)));
        assert_eq!(frozen.links[0].version, "flow@4");
        assert_eq!(frozen.links[0].parent.as_deref(), Some("flow@1"));
        assert!(!frozen.links[0].again);
    }

    #[test]
    fn two_versions_in_one_reply_chain_in_the_order_written() {
        let text = format!(
            "{}then\n{}",
            fence("", &titled("Flow", A)),
            fence(" parent=flow", &titled("Flow", B))
        );
        let frozen = freeze_after(&[], &text);
        assert_eq!(frozen.links[0].version, "flow@1");
        assert_eq!(frozen.links[1].version, "flow@2");
        assert_eq!(frozen.links[1].parent.as_deref(), Some("flow@1"));
    }

    #[test]
    fn a_label_typed_past_the_next_number_and_stored_as_written_is_renumbered() {
        let mut history = drawn(&[fence("", &titled("Flow", A))]);
        // A freeze that stalled stores the reply as the model wrote it.
        history.push(reply(fence(
            " version=flow@9 parent=flow",
            &titled("Flow", B),
        )));
        let listed: Vec<String> = list(&history).into_iter().map(|l| l.version).collect();
        assert_eq!(listed, ["flow@1", "flow@2"]);
    }

    #[test]
    fn a_label_in_prose_that_names_no_version_is_reported() {
        let history = drawn(&[fence("", &titled("Flow", A))]);
        let text = format!(
            "As in flow@1, not flow@7; mail me@2x or see other@3.\n\n{}",
            fence(" parent=flow", &titled("Flow", B))
        );
        let frozen = freeze_after(&history, &text);
        assert_eq!(frozen.unknown, ["flow@7"]);
    }

    #[test]
    fn a_version_the_model_types_is_replaced_by_the_true_one() {
        let frozen = freeze_after(
            &[],
            &fence(" version=flow@7 hash=gabc123", &titled("Flow", A)),
        );
        assert_eq!(info_of(&frozen.text), " version=flow@1");
    }

    #[test]
    fn freezing_a_frozen_reply_changes_nothing() {
        let history = drawn(&[fence("", &titled("Flow", A))]);
        let once = freeze_after(&history, &fence(" parent=flow", &titled("Flow", B))).text;
        let again = freeze_after(&history, &once).text;
        assert_eq!(again, once);
    }

    #[test]
    fn other_words_and_line_endings_are_kept() {
        let history = drawn(&[fence("", &titled("Flow", A))]);
        let text = format!(
            "```mermaid probe=1  parent=flow\r\n{}```\r\n",
            titled("Flow", B)
        );
        let frozen = freeze_after(&history, &text);
        assert!(
            frozen
                .text
                .starts_with("```mermaid probe=1 version=flow@2 parent=flow@1\r\n"),
            "{}",
            frozen.text
        );
    }

    #[test]
    fn a_quoted_example_is_not_frozen() {
        let text = format!("````\n{}````\n", fence("", A));
        assert_eq!(freeze_after(&[], &text).text, text);
    }

    #[test]
    fn a_prompt_counts_only_by_the_version_the_conversation_would_give_it() {
        let history = drawn(&[fence("", &titled("Flow", A))]);
        let next = |info: &str, body: &str| {
            let mut with = history.clone();
            with.push(sent(fence(info, body)));
            list(&with).len()
        };
        // A canvas send, numbered as it was sent.
        assert_eq!(next(" version=flow@2 parent=flow@1", &titled("Flow", B)), 2);
        // A summary retelling a version with other content, a skipped number,
        // a parent in another graph, a label with no parent: none count.
        assert_eq!(next(" version=flow@1", &titled("Flow", B)), 1);
        assert_eq!(next(" version=flow@5 parent=flow@1", &titled("Flow", B)), 1);
        assert_eq!(
            next(" version=other@2 parent=flow@1", &titled("Flow", B)),
            1
        );
        assert_eq!(next(" version=flow@2", &titled("Flow", B)), 1);
        // A version quoted unchanged is that version.
        assert_eq!(next(" version=flow@1", &titled("Flow", A)), 1);
    }

    #[test]
    fn a_canvas_send_is_numbered_as_it_is_sent() {
        let history = drawn(&[
            fence("", &titled("Flow", A)),
            fence(" parent=flow", &titled("Flow", B)),
        ]);
        let line = "graph flow — renamed a (parent flow@1)";
        let prompt = format!("{line}\n\n{}", fence(" parent=flow@1", &titled("Flow", C)));
        let mended = mend(&prompt, Some(line), Some(&titled("Flow", C)), &history);
        assert_eq!(
            mended,
            format!(
                "graph flow@3 — renamed a (parent flow@1)\n\n{}",
                fence(" version=flow@3 parent=flow@1", &titled("Flow", C))
            )
        );
        // Changed by hand in the prompt box: the line says so.
        let edited = format!(
            "{line}\n\n{}",
            fence(" parent=flow@1", &titled("Flow", &chain(7)))
        );
        let mended = mend(&edited, Some(line), Some(&titled("Flow", C)), &history);
        assert!(
            mended.starts_with("graph flow@3 — renamed a (parent flow@1), then edited by hand\n")
        );
        // A line the person changed is theirs.
        let theirs = format!(
            "graph flow — mine\n\n{}",
            fence(" parent=flow@1", &titled("Flow", C))
        );
        assert!(
            mend(&theirs, Some(line), Some(&titled("Flow", C)), &history)
                .starts_with("graph flow — mine\n")
        );
    }

    #[test]
    fn a_prompt_graph_naming_no_parent_here_is_left_alone() {
        let prompt = fence("", A);
        assert_eq!(mend(&prompt, None, None, &[]), prompt);
        let wrong = fence(" parent=nope", A);
        assert_eq!(mend(&wrong, None, None, &[]), wrong);
    }

    /// `flow@1`, `flow@2` built on it, and `flow-chart@1`: a name that is
    /// another's beginning.
    fn three_versions() -> Vec<Said> {
        drawn(&[
            fence("", &titled("Flow", A)),
            fence(" parent=flow", &titled("Flow", B)),
            fence("", &titled("Flow chart", C)),
        ])
    }

    #[test]
    fn a_drawn_graph_is_labelled_as_the_conversation_holds_it_not_as_its_fence_says() {
        let history = drawn(&[
            fence("", &titled("Flow", A)),
            fence(" parent=flow", &titled("Flow", B)),
        ]);
        let labels = |text: String| -> Vec<(Option<String>, Option<String>)> {
            numbered(&[text], &history)[0]
                .iter()
                .filter_map(|piece| match piece {
                    Piece::Graph {
                        version, parent, ..
                    } => Some((version.clone(), parent.clone())),
                    Piece::Prose { .. } => None,
                })
                .collect()
        };
        let some = |word: &str| Some(word.to_string());
        // As stored, it is what it says.
        assert_eq!(
            labels(history[1].text.clone()),
            [(some("flow@2"), some("flow@1"))]
        );
        // A label the conversation never gave this content is taken off.
        assert_eq!(
            labels(fence(" version=flow@9", &titled("Flow", &chain(5)))),
            [(None, None)]
        );
        // The right content under the wrong label is the version that holds it.
        assert_eq!(
            labels(fence(" version=flow@9", &titled("Flow", A))),
            [(some("flow@1"), None)]
        );
        // Another spelling of a graph is the same graph.
        let respelled = titled("Flow", "flowchart LR\n  a --> b\n\n  b --> c\n");
        assert_eq!(
            labels(fence(" version=flow@2", &respelled)),
            [(some("flow@2"), some("flow@1"))]
        );
        // With no label of its own it is named too, and prose is left alone.
        let text = format!("before\n{}after\n", fence("", &titled("Flow", A)));
        let cut = numbered(std::slice::from_ref(&text), &history);
        assert_eq!(cut[0].len(), 3);
        assert!(matches!(&cut[0][1], Piece::Graph { version: Some(v), .. } if v == "flow@1"));
        let joined: String = cut[0]
            .iter()
            .map(|piece| match piece {
                Piece::Prose { text } => text.as_str(),
                Piece::Graph { fence, .. } => fence.as_str(),
            })
            .collect();
        assert_eq!(joined, text, "the pieces are still the text");
        // A conversation holding nothing labels nothing.
        assert_eq!(
            labels_in(&numbered(&[fence(" version=flow@1", &titled("Flow", A))], &[])[0]),
            [None]
        );
    }

    fn labels_in(cut: &[Piece]) -> Vec<Option<String>> {
        cut.iter()
            .filter_map(|piece| match piece {
                Piece::Graph { version, .. } => Some(version.clone()),
                Piece::Prose { .. } => None,
            })
            .collect()
    }

    #[test]
    fn with_no_word_the_newest_that_draws_is_shown() {
        let history = three_versions();
        let shown = show(&history, "");
        assert_eq!(
            shown.version.map(|l| l.version).as_deref(),
            Some("flow-chart@1")
        );
        assert!(shown.skipped.is_empty());
        assert_eq!(show(&[], "").version, None);
    }

    #[test]
    fn a_carry_says_what_to_tell_the_summarizer_and_how_its_message_opens() {
        let carried = carry(&three_versions(), CARRY_BYTES);
        assert!(carried.text.starts_with(&carried.lead));
        assert_eq!(carried.note, SUMMARY_NOTE);
        let nothing = carry(&[], CARRY_BYTES);
        assert_eq!(nothing.text, "");
        assert_eq!(nothing.note, "", "nothing to carry, nothing to tell");
        assert_eq!(nothing.lead, carried.lead);
    }

    #[test]
    fn a_word_names_its_version_and_a_name_alone_the_newest() {
        let history = three_versions();
        let version = |word: &str| show(&history, word).version.map(|l| l.version);
        assert_eq!(version("flow@1").as_deref(), Some("flow@1"));
        assert_eq!(version("flow").as_deref(), Some("flow@2"));
        assert_eq!(version("flow-chart").as_deref(), Some("flow-chart@1"));
        assert_eq!(version("flo"), None, "a name's beginning is not the name");
        assert_eq!(version("flow@9"), None);
        // A label that names nothing is still a label, and a name is none:
        // which of the two a host may take for a file.
        assert_eq!(show(&history, "flow@9").label.as_deref(), Some("flow@9"));
        assert_eq!(show(&history, "flow").label, None);
        assert_eq!(show(&history, "notes/flow.mmd").label, None);
    }

    #[test]
    fn the_tool_answers_a_version_as_the_fence_a_freeze_writes() {
        let history = three_versions();
        let shown = show(&history, "flow");
        let result = shown.result.expect("flow names a version");
        assert_eq!(
            result,
            format!(
                "```mermaid version=flow@2 parent=flow@1\n{}\n```",
                titled("Flow", B).trim_end()
            )
        );
        // What the model copies from the answer reads back as that version.
        let mut again = history.clone();
        again.push(sent(format!("{result}\n")));
        assert_eq!(list(&again).len(), 3, "a version shown is no new version");
        assert_eq!(
            show(&history, "flow@1").result.as_deref(),
            Some(
                format!(
                    "```mermaid version=flow@1\n{}\n```",
                    titled("Flow", A).trim_end()
                )
                .as_str()
            )
        );
    }

    #[test]
    fn the_tool_asked_for_nothing_lists_every_version_and_its_parent() {
        let history = three_versions();
        let rows = show(&history, "").result.expect("a listing");
        let rows: Vec<&str> = rows.lines().collect();
        assert_eq!(rows.len(), 3);
        assert!(rows[0].starts_with("flow@1: "), "{rows:?}");
        assert!(rows[1].starts_with("flow@2 parent=flow@1: "), "{rows:?}");
        assert!(rows[2].starts_with("flow-chart@1: "), "{rows:?}");
        assert!(
            rows.iter().all(|row| !row.ends_with(": ")),
            "each says what it is: {rows:?}"
        );
        assert_eq!(
            show(&[], "").result.as_deref(),
            Some(
                "no graph found in this conversation; a version a /compact did not carry is not part of it"
            )
        );
    }

    #[test]
    fn the_tool_asked_for_a_version_there_is_none_of_says_which_there_are() {
        let history = three_versions();
        let shown = show(&history, "old@1");
        assert_eq!(shown.result, None);
        assert_eq!(
            shown.deny.as_deref(),
            Some(
                "no version old@1 in this conversation, which has flow@1, flow@2, flow-chart@1; \
                 a version a /compact did not carry is not part of it"
            )
        );
        assert_eq!(
            show(&[], "old@1").deny.as_deref(),
            Some(
                "no version old@1. no graph found in this conversation; \
                 a version a /compact did not carry is not part of it"
            )
        );
    }

    #[test]
    fn a_message_refers_to_a_version_by_a_line_that_starts_with_it() {
        assert_eq!(
            referred("graph login-flow@4 — renamed a to b"),
            Some("login-flow@4")
        );
        assert_eq!(referred("first\ngraph flow@12\nlast"), Some("flow@12"));
        assert_eq!(referred("first\r\ngraph flow@2\r\n"), Some("flow@2"));
        for not in [
            "the graph flow@1 is here",
            "graph flow — edited",
            "graph flow@1@2",
            "graph flow@1-old",
            "graph flow@1x",
            "graph flow@0",
            "graph Flow@1",
            "graph  flow@1",
        ] {
            assert_eq!(referred(not), None, "{not}");
        }
    }

    #[test]
    fn the_line_a_canvas_wrote_is_found_once_numbered_and_outside_a_fence() {
        let line = "graph flow@2 — renamed a (parent flow@1)";
        assert_eq!(
            sent_line(&format!("{line}\n\n```graph parent=flow@1\n{A}```\n")),
            Some(line)
        );
        assert_eq!(
            sent_line("graph flow — renamed a (parent flow@1)\n"),
            None,
            "not numbered yet"
        );
        assert_eq!(sent_line("my own words"), None);
        assert_eq!(
            sent_line("graph flow@2 is the one I mean"),
            None,
            "a person's sentence"
        );
        assert_eq!(
            sent_line(&format!("```mermaid\n{line}\n```\n")),
            None,
            "inside a graph's fence, it is the graph's and no line of the prompt's"
        );
    }

    #[test]
    fn an_edit_goes_in_the_prompt_whole_with_its_parent_for_mend_to_number() {
        let history = three_versions();
        let graph = titled("Flow", &chain(4));
        let fill = fill(&history, &graph, "connected a to c", Some("flow@2")).expect("a graph");
        let line = "graph flow — connected a to c (parent flow@2)";
        assert_eq!(
            fill.text,
            format!(
                "{line}\n\n```graph parent=flow@2\n{}\n```\n",
                graph.trim_end()
            )
        );
        assert_eq!(fill.same, None);
        assert_eq!(
            fill.filled,
            Some(Filled {
                line: line.to_string(),
                graph: graph.clone()
            })
        );
        // The two ends meet: what was filled, sent, is the next version.
        let filled = fill.filled.expect("filled in full");
        let mended = mend(
            &fill.text,
            Some(&filled.line),
            Some(&filled.graph),
            &history,
        );
        assert!(
            mended.starts_with("graph flow@3 — connected a to c (parent flow@2)\n"),
            "{mended}"
        );
        assert!(
            mended.contains("```graph version=flow@3 parent=flow@2\n"),
            "{mended}"
        );
        // And numbered again where it joins, the line is found by its shape.
        assert_eq!(mend(&mended, sent_line(&mended), None, &history), mended);
    }

    #[test]
    fn an_edit_of_a_file_is_no_version_and_names_no_parent() {
        let graph = chain(4);
        let fill = fill(&[], &graph, "", None).expect("a graph");
        assert_eq!(
            fill.text,
            format!("graph — edited\n\n```graph\n{}\n```\n", graph.trim_end())
        );
        assert_eq!(
            fill.filled.map(|f| f.line).as_deref(),
            Some("graph — edited")
        );
        assert_eq!(super::fill(&[], "not a graph", "", None), None);
    }

    #[test]
    fn a_send_the_conversation_holds_goes_by_its_label_alone() {
        let history = three_versions();
        let unchanged =
            fill(&history, &titled("Flow", B), "edited", Some("flow@2")).expect("a graph");
        assert_eq!(unchanged.text, "graph flow@2 — edited");
        assert_eq!(unchanged.same.as_deref(), Some("flow@2"));
        assert_eq!(unchanged.filled, None);
        // Edited back to what an earlier version was.
        let earlier =
            fill(&history, &titled("Flow", A), "removed c", Some("flow@2")).expect("a graph");
        assert_eq!(earlier.text, "graph flow@1 — removed c");
        assert_eq!(earlier.same.as_deref(), Some("flow@1"));
    }

    #[test]
    fn the_listing_holds_each_version_once_and_marks_what_nothing_built_on() {
        let mut history = drawn(&[
            fence("", &titled("Flow", A)),
            fence(" parent=flow", &titled("Flow", B)),
            fence(" parent=flow@1", &titled("Flow", C)),
            fence("", &titled("Flow", A)),
        ]);
        history.push(reply(fence("", &titled("Plan", &chain(3)))));
        let listed = list(&history);
        let summary: Vec<(&str, Option<&str>, bool)> = listed
            .iter()
            .map(|l| (l.version.as_str(), l.parent.as_deref(), l.end))
            .collect();
        assert_eq!(
            summary,
            [
                ("flow@1", None, false),
                ("flow@2", Some("flow@1"), true),
                ("flow@3", Some("flow@1"), true),
                ("plan@1", None, true),
            ]
        );
        let newest: Vec<&str> = listed
            .iter()
            .filter(|l| l.newest)
            .map(|l| l.version.as_str())
            .collect();
        assert_eq!(
            newest,
            ["flow@3", "plan@1"],
            "the highest, though flow@1 was drawn last"
        );
        assert_eq!(listed[0].title.as_deref(), Some("Flow"));
    }

    // The carry.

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

    fn versions_drawn(carried: &Carried) -> Vec<String> {
        fences(&carried.text)
            .iter()
            .filter_map(|f| {
                attribute(&carried.text[f.info.clone()], "version").map(|(v, _)| v.to_string())
            })
            .collect()
    }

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

    #[test]
    fn a_carry_draws_each_version_nothing_built_on_with_its_parent_and_its_first() {
        let carried = carry(&versions(5), CARRY_BYTES);
        assert_eq!(carried.carried, ["flow@5"]);
        assert_eq!(versions_drawn(&carried), ["flow@1", "flow@4", "flow@5"]);
        assert_eq!(rows(&carried).len(), 5);
    }

    #[test]
    fn the_history_says_who_made_each_version_and_what_changed() {
        let mut history = drawn(&[fence("", &titled("Flow", A))]);
        history.push(sent(fence(
            " version=flow@2 parent=flow@1",
            &titled("Flow", B),
        )));
        let carried = carry(&history, CARRY_BYTES);
        assert_eq!(
            rows(&carried),
            [
                "  flow@1, by the assistant".to_string(),
                "  flow@2 parent=flow@1, by the user: added `c`; connected `b` to `c`".to_string(),
            ]
        );
    }

    #[test]
    fn two_lines_of_one_graph_share_what_came_before_and_list_it_once() {
        let mut history = drawn(&[
            fence("", &titled("Flow", A)),
            fence(" parent=flow", &titled("Flow", B)),
        ]);
        history.push(sent(fence(
            " version=flow@3 parent=flow@1",
            &titled("Flow", C),
        )));
        let carried = carry(&history, CARRY_BYTES);
        assert_eq!(carried.carried, ["flow@2", "flow@3"]);
        assert_eq!(versions_drawn(&carried), ["flow@1", "flow@2", "flow@3"]);
        assert_eq!(rows(&carried).len(), 3);
    }

    #[test]
    fn past_the_cap_the_middle_folds_and_the_first_version_stays() {
        let carried = carry(&versions(12), CARRY_BYTES);
        let rows = rows(&carried);
        assert_eq!(rows.len(), HISTORY_ROWS + 1);
        assert!(rows[0].starts_with("  flow@1,"));
        assert_eq!(
            rows[1],
            "  … 4 more versions after flow@1: 4 by the assistant"
        );
        assert!(rows[HISTORY_ROWS].starts_with("  flow@12 parent=flow@11"));
        assert_eq!(versions_told(&carried), 12);
    }

    #[test]
    fn a_row_reads_back_as_written() {
        for row in [
            "  flow@1, by the assistant",
            "  flow@3 parent=flow@1, by the user, again: renamed `a, by b` to `c: d`",
            "  … 1 more version after flow@1: 1 by the user",
            "  … 5 more versions: 3 by the assistant, 2 by the user",
        ] {
            assert_eq!(Entry::read(row).map(|e| e.write()).as_deref(), Some(row));
        }
        for line in [
            "",
            "History",
            "  g0d2e68, by the user",
            "  flow@1 x=y, by the user",
        ] {
            assert_eq!(Entry::read(line), None, "{line:?}");
        }
    }

    #[test]
    fn carrying_again_carries_the_same_message_and_numbering_goes_on() {
        let mut history = versions(12);
        let other = freeze_after(&history, &fence("", &titled("Other", A)));
        history.push(reply(other.text));
        let first = carry(&history, CARRY_BYTES);
        let second = carry(&[sent(first.text.clone())], CARRY_BYTES);
        assert_eq!(second, first);
        // After the compaction, a version of `flow` is its thirteenth, never
        // a number a folded version had.
        let next = freeze_after(
            &[sent(first.text.clone())],
            &fence(" parent=flow", &titled("Flow", &chain(20))),
        );
        assert_eq!(next.links[0].version, "flow@13");
        assert_eq!(next.links[0].parent.as_deref(), Some("flow@12"));
    }

    #[test]
    fn a_later_compaction_adds_to_the_history_and_merges_the_fold() {
        let first = carry(&versions(12), CARRY_BYTES);
        let mut history = vec![sent("the summary".to_string()), sent(first.text)];
        for i in 13..=15 {
            let frozen = freeze_after(&history, &fence(" parent=flow", &titled("Flow", &chain(i))));
            history.push(reply(frozen.text));
        }
        let second = carry(&history, CARRY_BYTES);
        let rows = rows(&second);
        assert_eq!(rows.len(), HISTORY_ROWS + 1);
        assert_eq!(
            rows[1],
            "  … 7 more versions after flow@1: 7 by the assistant"
        );
        assert!(rows[HISTORY_ROWS].starts_with("  flow@15 parent=flow@14"));
        assert_eq!(versions_told(&second), 15);
    }

    #[test]
    fn a_version_left_out_for_room_is_named_not_listed_and_keeps_its_number() {
        let history = drawn(&[
            fence("", &titled("Big", &chain(50))),
            fence("", &titled("Small", A)),
        ]);
        let carried = carry(&history, 64);
        assert_eq!(carried.carried, ["small@1"]);
        assert_eq!(carried.dropped, ["big@1"]);
        assert!(
            carried
                .text
                .contains("Left out for room, so no longer in the conversation: big@1.")
        );
        assert_eq!(rows(&carried), ["  small@1, by the assistant"]);
        assert_eq!(versions_drawn(&carried), ["small@1"]);
        // Drawn again with no parent, it goes on under its name.
        let next = freeze_after(&[sent(carried.text)], &fence("", &titled("Big", B)));
        assert_eq!(next.links[0].version, "big@2");
        assert_eq!(next.links[0].parent, None);
    }

    #[test]
    fn a_gone_version_can_be_named_as_parent_by_label_or_by_its_graph() {
        let history = drawn(&[
            fence("", &titled("Big", &chain(50))),
            fence("", &titled("Small", A)),
        ]);
        let carried = sent(carry(&history, 64).text);
        for word in ["big@1", "big"] {
            let next = freeze_after(
                std::slice::from_ref(&carried),
                &fence(&format!(" parent={word}"), &titled("Big", B)),
            );
            assert_eq!(next.links[0].version, "big@2", "{word}");
            assert_eq!(next.links[0].parent.as_deref(), Some("big@1"), "{word}");
        }
    }

    #[test]
    fn a_gone_version_stays_named_across_compactions() {
        let history = drawn(&[
            fence("", &titled("Big", &chain(50))),
            fence("", &titled("Small", A)),
        ]);
        let first = carry(&history, 64);
        let mut later = vec![sent(first.text.clone())];
        let small = freeze_after(&later, &fence(" parent=small", &titled("Small", B)));
        later.push(reply(small.text));
        let second = carry(&later, 64);
        assert!(!rows(&second).iter().any(|r| r.contains("big@1")));
        assert!(
            second
                .text
                .contains("no longer in the conversation: big@1.")
        );
        assert_eq!(
            second.dropped,
            Vec::<String>::new(),
            "dropped before, not now"
        );
        // Carried again unchanged, the message is the same.
        assert_eq!(carry(&[sent(first.text.clone())], 64).text, first.text);
    }

    #[test]
    fn every_graph_is_drawn_before_any_is_drawn_with_its_parent_and_first() {
        let history = drawn(&[
            fence("", &titled("Flow", &chain(1))),
            fence(" parent=flow", &titled("Flow", &chain(30))),
            fence("", &titled("Other", &chain(20))),
            fence(" parent=flow", &titled("Flow", &chain(31))),
        ]);
        // One byte short of drawing everything.
        let room = carry(&history, CARRY_BYTES).text.len() - 1;
        let carried = carry(&history, room);
        assert_eq!(carried.carried, ["other@1", "flow@3"]);
        assert_eq!(carried.dropped, Vec::<String>::new());
        assert!(versions_drawn(&carried).contains(&"other@1".to_string()));
        assert!(versions_drawn(&carried).contains(&"flow@3".to_string()));
        assert!(
            versions_drawn(&carried).len() < 4,
            "{:?}",
            versions_drawn(&carried)
        );
        // The parent not drawn keeps its row.
        assert!(
            rows(&carried)
                .iter()
                .any(|r| r.starts_with("  flow@2 parent=flow@1"))
        );
    }

    #[test]
    fn a_rebuild_names_the_gone_version_it_rebuilds() {
        let history = drawn(&[
            fence("", &titled("Flow", A)),
            fence(" parent=flow@1", &titled("Flow", &chain(40))),
            fence(" parent=flow@1", &titled("Flow", C)),
        ]);
        let carried = carry(&history, 600);
        assert_eq!(carried.dropped, ["flow@2"]);
        let mut later = vec![sent(carried.text)];
        let rebuilt = freeze_after(
            &later,
            &fence(" parent=flow@2", &titled("Flow", &chain(41))),
        );
        assert_eq!(rebuilt.links[0].version, "flow@4");
        assert_eq!(rebuilt.links[0].parent.as_deref(), Some("flow@2"));
        later.push(reply(rebuilt.text));
        let rows = rows(&carry(&later, CARRY_BYTES));
        assert!(
            rows.contains(&"  flow@4 parent=flow@2, by the assistant".to_string()),
            "{rows:?}"
        );
    }

    #[test]
    fn the_example_in_the_rows_explanation_names_no_version() {
        let history = drawn(&[fence("", &titled("Login flow", A))]);
        let carried = carry(&history, CARRY_BYTES);
        assert!(
            carried.text.contains("login-flow@4"),
            "the example is there"
        );
        let next = freeze_after(
            &[sent(carried.text)],
            &fence(" parent=login-flow", &titled("Login flow", B)),
        );
        assert_eq!(next.links[0].version, "login-flow@2");
    }

    #[test]
    fn the_newest_goes_in_whole_past_the_budget() {
        let history = drawn(&[
            fence("", &titled("Small", A)),
            fence("", &titled("Big", &chain(50))),
        ]);
        let carried = carry(&history, 64);
        assert_eq!(carried.carried, ["big@1"]);
        assert_eq!(carried.dropped, ["small@1"]);
    }

    #[test]
    fn the_carried_message_holds_each_graph_with_its_version_and_parent() {
        let history = drawn(&[
            fence("", &titled("Flow", A)),
            fence(" parent=flow", &titled("Flow", B)),
        ]);
        let carried = carry(&history, CARRY_BYTES);
        assert!(carried.text.starts_with(CARRY_LEAD));
        assert!(
            carried.text.ends_with(&format!(
                "\n\n```mermaid version=flow@2 parent=flow@1\n{}```",
                titled("Flow", B)
            )),
            "{}",
            carried.text
        );
        assert_eq!(list(&[sent(carried.text)]).len(), 2, "both count, carried");
    }

    #[test]
    fn nothing_to_carry_is_an_empty_message() {
        let carried = carry(&[reply("no graph here".to_string())], CARRY_BYTES);
        assert_eq!(carried.text, "");
    }
}

/// Real messages in `corpus/messages.json`, replies and canvas commits from a
/// session that built this module, replayed in the order they were said. They
/// predate labels, so the replay holds the rules that do not depend on them.
#[cfg(test)]
mod corpus {
    use super::*;
    use crate::fence::{Piece, pieces};

    fn messages() -> Vec<Said> {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/corpus/messages.json");
        let text = std::fs::read_to_string(path).expect("the corpus");
        serde_json::from_str(&text).expect("a list of {text, model}")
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
    fn freezing_twice_and_carrying_twice_change_nothing_more() {
        let mut history: Vec<Said> = Vec::new();
        for said in messages() {
            if said.model {
                let request = Request {
                    history: history.clone(),
                    text: said.text.clone(),
                };
                let once = freeze(&request).text;
                let again = freeze(&Request {
                    text: once.clone(),
                    ..request
                });
                assert_eq!(again.text, once, "freezing twice");
                history.push(Said { text: once, ..said });
            } else {
                history.push(said);
            }
        }
        let carried = carry(&history, CARRY_BYTES);
        assert!(!carried.carried.is_empty());
        let again = carry(
            &[Said {
                text: carried.text.clone(),
                model: false,
            }],
            CARRY_BYTES,
        );
        assert_eq!(again, carried, "carried twice, the same message");
    }
}
