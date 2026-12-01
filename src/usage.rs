//! What `ligament --help` and `ligament help <command>` say.
//!
//! Two readers, two texts. A person asking what the tool does gets the
//! commands. Whoever writes a host gets one command's flags and the exact
//! shape of what it takes and answers, by asking for that command. Every line
//! fits 80 columns, which a test holds: a wrapped line's tail lands under the
//! wrong column.

/// The flags of a drawing's look, which `render`, `canvas` and `look` share.
macro_rules! look {
    () => {
        "
How the drawing looks:
  --theme dark|light   the palette (default dark); a host says which, since
                       nothing here can see a terminal's background
  --max-label N        the longest line of a label before it wraps (default
                       18), held to 6 through 80
  --panel, --no-panel  fill the drawing's own background or leave the
                       terminal's: on for render, off for canvas"
    };
}

pub const USAGE: &str = "\
ligament — graphs as an interaction surface for coding agents

usage: ligament <command> [options] [file]

  render      draw a graph, as text, cells or svg
  normalize   a graph's one canonical mermaid spelling
  hash        a graph's content hash and what it is
  fences      which parts of messages are graphs
  lineage     the versions in a conversation: label them, list them, name
              one, and say what a compaction keeps
  canvas      a canvas that stays alive: lines in on a socket, frames out
  look        ligament's own colours in a theme
  version     this engine's version
  help        a command's flags, and what it takes and answers

A graph is a mermaid flowchart or state diagram, or ligament's own JSON
graph, read from the file or, with none given, from stdin.

`ligament help <command>` says the rest of each.";

/// A command and what `help` says of it. A command added to `main` is a row
/// added here.
pub const TOPICS: &[(&str, &str)] = &[
    (
        "render",
        concat!(
            "\
ligament render [--text|--cells|--svg] [--hash] [--columns N] [file]

Draws a graph: the native JSON graph, or mermaid flowchart or state diagram
source, from the file or from stdin.

  --text     rows of text, the default
  --cells    a grid of cells; answers text where cells cannot say the
             drawing: a label with a character two cells wide, or a graph
             listed
  --svg      an svg
  --hash     prefixes the output with the lines `hash` answers, so a caller
             that draws a graph learns what it is without parsing it twice,
             and with `columns <n>` when what follows is text, its width
  --columns  the room the drawing has: one wider than that is drawn the
             other way round as well, and the narrower kept; still too
             wide, the graph is listed, a row a node and a row a link
",
            look!()
        ),
    ),
    (
        "normalize",
        "\
ligament normalize [file]

Takes what render takes, and answers the one spelling that graph has, as
mermaid.",
    ),
    (
        "hash",
        "\
ligament hash [file]

Takes what render takes, and answers what the graph is, a line each:

  hash <g…>             its content hash
  title <title>         its title, when it has one
  about <line>          what is in it
  left <what> · <what>  the mermaid that could not be read and was left out
                        of the graph, when any was",
    ),
    (
        "fences",
        "\
ligament fences [file]

Takes a JSON array of message texts; answers one array per text of its
pieces in order, { kind: prose, text } or { kind: graph, fence, body,
version?, parent? }, which join back to the text. The version and parent
are the fence's own words.

Given { texts, history } instead, they are the conversation's: the version
that holds that graph there, the one the fence names if it does and
otherwise the newest that does, or none.",
    ),
    (
        "lineage",
        "\
ligament lineage --freeze|--mend|--carry|--list|--show|--fill [file]

Reads and writes the versions of a conversation's graphs. Each takes JSON
and answers JSON. `history` is the conversation, oldest first, as
[{ text, model }], where `model` is whether the model wrote it.

--freeze  takes { history, text }: the conversation and a reply being
          stored; answers { text, links }, the reply with each graph's
          `version=` written into its fence and its `parent=` made exact;
          a `parent=` naming no version here is taken out and named in
          `links`

--mend    takes { text, filled?, canvas?, again?, history }: a prompt, the
          line and graph the canvas wrote into it, and the conversation so
          far; answers the prompt as a JSON string with each graph that
          names a parent here given its `version=`, and that line, if
          still exactly as written, given the version; nothing else
          changes. With `again`, for a prompt numbered once already, the
          line is the one that reads `graph <version> — …`

--list    takes { history }: answers every version in the conversation, in
          the order first drawn, as { version, parent?, title?, body,
          about, by_assistant, end, newest }

--show    takes { history, word?, text? }: a label (login-flow@2) or a
          graph's name alone for its newest version, or a message to read
          for the line that names one (`graph login-flow@2 …`); answers
          { label?, version?, skipped?, result?, deny? }: the word when it
          has a label's shape, the version it names as --list answers one,
          and what the `graph` tool tells the model, the version as a
          fence or why there is none. With neither, `result` lists every
          version, `version` is the newest that draws, and `skipped` the
          newer ones that do not. A `text` naming no version answers {}

--fill    takes { history, emitted, opened? }: the line a canvas wrote on
          `s`, as it wrote it, and the version it was opened from; answers
          { text, same?, filled? }: the prompt, by label alone when the
          conversation already holds that content as `same`, and otherwise
          in full with the line and graph to hand --mend

--carry   takes { history, budget? }: the conversation a compaction is
          about to replace, and the bytes of message to spend; answers
          { text, carried, dropped, note?, lead }: the message to put
          after the summary (empty when there is nothing to carry), which
          is the history, a row per version, each once, with each version
          nothing was built on drawn with its parent and its graph's @1;
          the versions that went in and those that did not fit, oldest
          first; `note`, what to tell whoever writes the summary, when
          there is a message; and `lead`, how a carried message opens, by
          which a host knows one already there",
    ),
    (
        "canvas",
        concat!(
            "\
ligament canvas [--listen PATH] [--svg [--cell-aspect A] | --runs]
                [--columns N] [--rows N] [--fit N] [--bind ACTION=K,K]…
                [file]

A canvas that stays alive, on the source render takes: input is posted to
a socket and frames are written to stdout, until a line says to stop.

  --listen PATH      where the socket is. With none, it is in a directory
                     the canvas makes, and says: `listening <path>`
  --columns, --rows  its size (default 80 by 24)
  --fit N            lays it out the way round render --columns N drew it
  --bind ACTION=K,K  the keys for an action from then on, where its host's
                     differ: the first is the one a person is told of, and
                     none after the `=` is no key. Given once for each
                     action to change. A desktop that keeps tab and holds
                     enter back after a letter says
                     `--bind select-next= --bind save-name=ctrl+s,enter`.
                     The actions: add, connect, reverse, group, rename,
                     save-name, cancel, detail, remove, undo, redo, send,
                     close, keys, select-next
",
            look!()
        ),
    ),
    (
        "look",
        concat!(
            "\
ligament look

Takes no source; answers ligament's own colours in the --theme, for a host
that draws a version's label in words:

  brand #rrggbb   ligament's own colour
  fade #rrggbb …  the steps from it to the fade's far end
  canvas #rrggbb  what a canvas is painted on
",
            look!()
        ),
    ),
    (
        "version",
        "\
ligament version [--mod V]

Answers `ligament <version>`, this engine's version; `ligament --version`
answers the same. With --mod V, for a mod of another version, a second
line says what to update: `note …`",
    ),
];

/// What `help` says of a command, or nothing for a word that is not one.
pub fn of(command: &str) -> Option<&'static str> {
    TOPICS
        .iter()
        .find(|(name, _)| *name == command)
        .map(|(_, text)| *text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_line_fits_eighty_columns() {
        let texts = TOPICS.iter().map(|(_, text)| *text).chain([USAGE]);
        for text in texts {
            for line in text.lines() {
                let width = line.chars().count();
                assert!(width < 80, "{width} columns: {line}");
            }
        }
    }

    #[test]
    fn every_command_the_usage_lists_has_its_own_help() {
        let listed: Vec<&str> = USAGE
            .lines()
            .filter(|line| line.starts_with("  ") && !line.starts_with("   "))
            .filter_map(|line| line.split_whitespace().next())
            .filter(|command| *command != "help")
            .collect();
        assert_eq!(listed.len(), TOPICS.len());
        for command in listed {
            assert!(of(command).is_some(), "no help for {command}");
        }
    }
}
