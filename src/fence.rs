//! Which parts of a message are graph fences, read once for every caller.
//!
//! A host draws a fence, indexes it under its hash, offers it to `/graph`, and
//! [`crate::lineage`] reads it as a version and links it to its parent. All of
//! them have to agree on what a fence is, or a graph is drawn that is no
//! version, or is a version and is never drawn. So there is one reader,
//! here, and a host asks it rather than keeping a pattern of its own.

use std::ops::Range;

use serde::Serialize;

/// The fence languages a host draws: our own format, and mermaid because
/// models write it unprompted.
const LANGUAGES: [&str; 2] = ["graph", "mermaid"];

/// A graph fence in a message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fence<'a> {
    /// The whole fence, from the opening line's first byte to the end of the
    /// closing run, its line break left to the prose after it.
    pub span: Range<usize>,
    /// The bytes of the opening line after the language word, up to the line
    /// end: where `hash=` and `parent=` are read and written.
    pub info: Range<usize>,
    /// What the fence holds: what its hash is computed from.
    pub body: &'a str,
}

/// Every graph fence in `text`, in order.
///
/// Read the way Markdown reads them, because a host draws what Markdown shows:
/// a fence closes on a run of the same character at least as long as the one
/// that opened it, with nothing after it, so three backticks inside a longer
/// fence neither open nor close anything. A graph quoted in an example is not a
/// graph. A fence still open at the end of the text is not one either.
pub fn fences(text: &str) -> Vec<Fence<'_>> {
    struct Open {
        mark: u8,
        run: usize,
        from: usize,
        graph: Option<(Range<usize>, usize)>,
    }
    let mut found = Vec::new();
    let mut open: Option<Open> = None;
    let mut start = 0;
    for line in text.split_inclusive('\n') {
        let end = start + line.trim_end_matches(['\n', '\r']).len();
        let content = &text[start..end];
        let indent = content.len() - content.trim_start_matches(' ').len();
        let rest = &content[indent..];
        let mark = rest.bytes().next().filter(|&b| b == b'`' || b == b'~');
        let run = mark.map_or(0, |m| rest.bytes().take_while(|&b| b == m).count());
        let after = &rest[run..];
        match &open {
            Some(fence) => {
                if indent <= 3
                    && mark == Some(fence.mark)
                    && run >= fence.run
                    && after.trim().is_empty()
                {
                    if let Some((info, body)) = fence.graph.clone() {
                        found.push(Fence {
                            span: fence.from..start + indent + run,
                            info,
                            body: &text[body..start],
                        });
                    }
                    open = None;
                }
            }
            None => {
                // A backtick fence's info string cannot hold a backtick, or
                // inline code at a line start would open one.
                let opens = indent <= 3 && run >= 3 && !(mark == Some(b'`') && after.contains('`'));
                if let (true, Some(mark)) = (opens, mark) {
                    let word = after.split_whitespace().next().unwrap_or("");
                    let graph = LANGUAGES.contains(&word).then(|| {
                        let at = end - after.len() + after.find(word).unwrap_or(0) + word.len();
                        (at..end, start + line.len())
                    });
                    open = Some(Open {
                        mark,
                        run,
                        from: start,
                        graph,
                    });
                }
            }
        }
        start += line.len();
    }
    found
}

/// The value of `key=` in an info string, and where that word sits in it.
pub fn attribute<'a>(info: &'a str, key: &str) -> Option<(&'a str, Range<usize>)> {
    let mut at = 0;
    for word in info.split_whitespace() {
        let offset = at + info[at..].find(word).unwrap_or(0);
        at = offset + word.len();
        if let Some(value) = word.strip_prefix(key).and_then(|w| w.strip_prefix('=')) {
            return Some((value, offset..at));
        }
    }
    None
}

/// Whether a word is a hash, `g` and six hex digits: what a hash looks like.
pub fn is_hash(word: &str) -> bool {
    word.len() == 7
        && word.starts_with('g')
        && word[1..]
            .bytes()
            .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// A run of a message: prose, or a graph fence with what its info string says.
///
/// Whole strings rather than offsets, because a host indexes text in units of
/// its own (UTF-16 in a JavaScript host) and a byte offset from here would
/// land mid-character there.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Piece {
    Prose {
        text: String,
    },
    Graph {
        /// The fence as written, opening line to closing run, for a host that
        /// leaves a graph it cannot draw as source.
        fence: String,
        body: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        parent: Option<String>,
    },
}

/// `text` cut into prose and graph fences, in order; joined, the pieces are
/// `text` again.
pub fn pieces(text: &str) -> Vec<Piece> {
    let mut out = Vec::new();
    let mut last = 0;
    for fence in fences(text) {
        if fence.span.start > last {
            out.push(Piece::Prose {
                text: text[last..fence.span.start].to_string(),
            });
        }
        let info = &text[fence.info.clone()];
        let value = |key| attribute(info, key).map(|(v, _)| v.to_string());
        out.push(Piece::Graph {
            fence: text[fence.span.clone()].to_string(),
            body: fence.body.to_string(),
            parent: value("parent"),
        });
        last = fence.span.end;
    }
    if last < text.len() {
        out.push(Piece::Prose {
            text: text[last..].to_string(),
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: &str = "flowchart LR\n  a --> b\n";
    const B: &str = "flowchart LR\n  a --> b\n  b --> c\n";

    fn fence(info: &str, body: &str) -> String {
        format!("```mermaid{info}\n{body}```\n")
    }

    /// The pieces joined back, which must be the text they came from.
    fn joined(pieces: &[Piece]) -> String {
        pieces
            .iter()
            .map(|p| match p {
                Piece::Prose { text } => text.as_str(),
                Piece::Graph { fence, .. } => fence.as_str(),
            })
            .collect()
    }

    #[test]
    fn fences_are_found_with_their_info_and_body() {
        let text = format!("prose\n{}more\n~~~graph\n{A}~~~\n", fence(" branch=x", B));
        let found = fences(&text);
        assert_eq!(found.len(), 2);
        assert_eq!(&text[found[0].info.clone()], " branch=x");
        assert_eq!(found[0].body, B);
        assert_eq!(&text[found[1].info.clone()], "");
        assert_eq!(found[1].body, A);
    }

    #[test]
    fn a_graph_quoted_inside_a_longer_fence_is_not_a_graph() {
        let text = format!("````\n{}````\n", fence(" parent=g000000", A));
        assert!(fences(&text).is_empty());
    }

    #[test]
    fn three_backticks_with_words_after_them_do_not_close_a_fence() {
        let text = format!("```mermaid\n{A}```not a close\n  c --> d\n```\n");
        let found = fences(&text);
        assert_eq!(found.len(), 1);
        assert!(found[0].body.ends_with("c --> d\n"), "{:?}", found[0].body);
    }

    #[test]
    fn other_languages_and_unclosed_fences_are_not_graphs() {
        assert!(fences("```rust\nfn main() {}\n```\n").is_empty());
        assert!(fences("```mermaidx\na --> b\n```\n").is_empty());
        assert!(fences(&format!("```mermaid\n{A}")).is_empty());
        assert!(fences(&format!("    ```mermaid\n{A}    ```\n")).is_empty());
    }

    #[test]
    fn a_span_runs_from_the_opening_line_to_the_closing_run() {
        let text = format!("lead\n  ```mermaid branch=x\n{A}  ```  \ntail");
        let found = fences(&text);
        assert_eq!(
            &text[found[0].span.clone()],
            format!("  ```mermaid branch=x\n{A}  ```")
        );
    }

    #[test]
    fn pieces_join_back_to_the_text() {
        let texts = [
            String::new(),
            "no fence at all".to_string(),
            fence("", A),
            format!(
                "before\n{}between\n{}after",
                fence(" branch=x", A),
                fence("", B)
            ),
            format!("````\n{}````\n", fence(" branch=x", A)),
            format!("é ü\n{}ß\r\n", fence(" branch=ñ", A)),
            format!("```mermaid\n{A}"),
        ];
        for text in texts {
            assert_eq!(joined(&pieces(&text)), text);
        }
    }

    #[test]
    fn pieces_carry_the_parent_from_the_info_string_only() {
        let text = fence(" parent=y", "flowchart LR\n  a[parent=z] -->|parent=w| b\n");
        let [Piece::Graph { parent, .. }, Piece::Prose { .. }] = &pieces(&text)[..] else {
            panic!("one graph");
        };
        assert_eq!(parent.as_deref(), Some("y"));
    }

    #[test]
    fn a_word_that_only_ends_in_a_key_is_not_that_key() {
        let text = fence(" grandparent=y", A);
        let [Piece::Graph { parent, .. }, Piece::Prose { .. }] = &pieces(&text)[..] else {
            panic!("one graph");
        };
        assert_eq!(*parent, None);
    }

    #[test]
    fn a_quoted_fence_is_prose() {
        let text = format!("````\n{}````\n", fence(" parent=g000000", A));
        assert!(matches!(&pieces(&text)[..], [Piece::Prose { .. }]));
    }
}
