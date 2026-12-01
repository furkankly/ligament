//! The CLI a host drives. Every subcommand but `canvas` is a filter, stdin or
//! a file to stdout; `canvas` runs until told to stop. What each takes and
//! answers is in `usage`, which is what `--help` prints.
//!
//! Arguments are parsed by hand: eight subcommands, `help` and a handful of flags do not
//! justify a dependency, and the engine stays small enough to spawn per call.

use std::io::Read;

use ligament::{Parsed, canvas, fence, graph::Look, lineage, read, render};

mod usage;
use usage::USAGE;

/// Steps of the fade `look` hands a host: a label is a dozen letters or two,
/// and past this many a step is not seen.
const FADE_STEPS: u32 = 12;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(command) = args.first().cloned() else {
        println!("{USAGE}");
        return;
    };
    let rest = &args[1..];
    // Help is asked for three ways, and each answers for the command it was
    // asked of: `help render`, `render --help`, and `--help` alone for the
    // list of them.
    let asks_help = |a: &String| a == "-h" || a == "--help";
    let topic = match command.as_str() {
        "help" => rest.first(),
        _ if rest.iter().any(asks_help) => Some(&command),
        _ => None,
    };
    if asks_help(&command) || (command == "help" && topic.is_none()) {
        println!("{USAGE}");
        return;
    }
    if let Some(topic) = topic {
        match usage::of(topic) {
            Some(help) => println!("{help}"),
            None => fail(&format!("unknown command `{topic}`\n\n{USAGE}"), 2),
        }
        return;
    }
    if command == "-V" || command == "--version" {
        println!("ligament {}", ligament::VERSION);
        return;
    }
    if command == "version" {
        println!("ligament {}", ligament::VERSION);
        if let Some(note) = text(rest, "--mod").and_then(|theirs| ligament::out_of_step(theirs)) {
            println!("note {note}");
        }
        return;
    }
    let wants_cells = rest.iter().any(|a| a == "--cells");
    let wants_svg = rest.iter().any(|a| a == "--svg");
    let wants_runs = rest.iter().any(|a| a == "--runs");
    let path = positional(rest);

    // How it looks, as against what it says: the host resolves its own theme and
    // says so, because nothing in here can see a terminal's background.
    //
    // A panel is on for `render`, whose drawing lands among prose on whatever
    // background the terminal has, and off for a canvas, where the pane is
    // already a surface of its own.
    let mut look = Look::default()
        .with_theme_named(text(rest, "--theme").map(String::as_str).unwrap_or("dark"));
    look = match text(rest, "--max-label").and_then(|n| n.parse::<f64>().ok()) {
        // As a person set it, a fraction or a size out of range included.
        Some(cells) if cells.is_finite() => look.with_max_label(cells.round().max(0.0) as usize),
        _ => look,
    };
    look.panel = !rest.iter().any(|a| a == "--no-panel")
        && (command == "render" || rest.iter().any(|a| a == "--panel"));

    // What a host needs to draw ligament's own words in ligament's colour: no
    // source to read, so it answers before any is asked for.
    if command == "look" {
        let css = |colour| ligament::graph::css(colour).unwrap_or_default();
        println!("brand {}", css(ligament::graph::brand(&look.theme)));
        // The fade in steps, for a label drawn a letter at a time.
        let steps: Vec<String> = (0..FADE_STEPS)
            .map(|i| {
                css(ligament::graph::fade(
                    &look.theme,
                    f64::from(i) / f64::from(FADE_STEPS - 1),
                ))
            })
            .collect();
        println!("fade {}", steps.join(" "));
        // What a canvas is painted on, for a host that draws a frame as rows
        // of text and has the room between two rows to fill.
        println!("canvas {}", css(look.theme.palette().canvas_bg));
        return;
    }

    // Refused before anything is read: a word that is no command would
    // otherwise wait on stdin for a graph it has no use for.
    if usage::of(&command).is_none() {
        fail(&format!("unknown command `{command}`\n\n{USAGE}"), 2);
    }
    let source = match slurp(path.map(String::as_str)) {
        Ok(source) => source,
        Err(message) => fail(&message, 2),
    };

    let out = match command.as_str() {
        "render" => render_command(
            &source,
            wants_cells,
            wants_svg,
            rest.iter().any(|a| a == "--hash"),
            text(rest, "--columns").and_then(|c| c.parse().ok()),
            &look,
        ),
        "normalize" => normalize_command(&source),
        "hash" => read(&source).map(|g| about(&g)).map_err(|e| e.to_string()),
        "fences" => fences_command(&source),
        "lineage" if rest.iter().any(|a| a == "--mend") => mend_command(&source),
        "lineage" if rest.iter().any(|a| a == "--carry") => carry_command(&source),
        "lineage" if rest.iter().any(|a| a == "--list") => list_command(&source),
        "lineage" if rest.iter().any(|a| a == "--show") => show_command(&source),
        "lineage" if rest.iter().any(|a| a == "--fill") => fill_command(&source),
        "lineage" => lineage_command(&source, rest.iter().any(|a| a == "--freeze")),
        "canvas" => canvas_command(
            &source,
            text(rest, "--listen"),
            canvas::Options {
                columns: number(rest, "--columns", 80),
                rows: number(rest, "--rows", 24),
                picture: match (wants_svg, wants_runs) {
                    (true, _) => canvas::Picture::Svg,
                    (_, true) => canvas::Picture::Runs,
                    _ => canvas::Picture::Cells,
                },
                cell_aspect: number(rest, "--cell-aspect", 2.0),
                fit: text(rest, "--fit").and_then(|c| c.parse().ok()),
                #[cfg(feature = "conformance")]
                applied: text(rest, "--applied").map(std::path::PathBuf::from),
                keys: {
                    let said: Vec<String> = rest
                        .windows(2)
                        .filter(|pair| pair[0] == "--bind")
                        .map(|pair| pair[1].clone())
                        .collect();
                    ligament::keys::Bindings::with(&said)
                        .unwrap_or_else(|why| fail(&format!("--bind: {why}"), 2))
                },
                look: look.clone(),
            },
        ),
        _ => unreachable!("a command with help and no arm in main"),
    };

    match out {
        Ok(text) if text.is_empty() => {}
        Ok(text) => println!("{text}"),
        Err(message) => fail(&message, 1),
    }
}

/// What a graph is called and what it is, as two lines a caller can read off,
/// and a third saying what was left out of it, when anything was.
///
/// All come from the parser, so all belong here: a caller computing any of
/// them for itself would need a parser of its own. The name is the drawn
/// graph's, so it names what the person sees.
fn about(parsed: &Parsed) -> String {
    let graph = &parsed.graph;
    let mut out = format!("hash {}", graph.hash_of());
    if let Some(title) = &graph.title {
        out.push_str(&format!("\ntitle {title}"));
    }
    out.push_str(&format!("\nabout {}", graph.summary()));
    if !parsed.left.is_empty() {
        out.push_str(&format!("\nleft {}", parsed.left.join(" · ")));
    }
    out
}

/// The one spelling a graph has.
///
/// Two texts can mean the same graph — `a[A] --> b[B]` says what three lines
/// say — and a hash of the text calls them different things. A host that names
/// a graph by its content needs this first, because deciding which spellings
/// mean the same graph takes the parser, and the parser lives here.
fn normalize_command(source: &str) -> Result<String, String> {
    let graph = read(source).map_err(|e| e.to_string())?.graph;
    Ok(graph.to_mermaid())
}

fn render_command(
    source: &str,
    wants_cells: bool,
    wants_svg: bool,
    wants_hash: bool,
    columns: Option<u16>,
    look: &Look,
) -> Result<String, String> {
    let parsed = read(source).map_err(|e| e.to_string())?;
    // The name costs nothing here and a second process everywhere else: this
    // call has already parsed the text, which is the whole of the work.
    let name = wants_hash.then(|| format!("{}\n", about(&parsed)));
    let graph = parsed.graph;
    let (flow, drawing) =
        render::natural_within(&graph, look, columns).map_err(|e| e.to_string())?;
    // A grid of cells holds one glyph a cell, so a drawing with a character
    // two cells wide in it, a label in Chinese or an emoji, is answered as
    // text whatever was asked for: the rows, and how wide they are, which a
    // host cannot count without knowing which characters are wide.
    // A drawing wider than the room it was asked to fit, turned or not, is
    // answered as a list, which fits any room.
    let too_wide = columns.filter(|room| !wants_svg && drawing.area.width > *room);
    let picture = if let Some(room) = too_wide {
        let (rows, widest) = render::outline::emit(&graph, drawing.area.width, room);
        match wants_hash {
            true => format!("columns {widest}\n{rows}"),
            false => rows,
        }
    } else if wants_cells && render::cells::holds(&drawing) {
        render::cells::emit(&drawing).to_string()
    } else if wants_svg {
        let palette = flow.theme.palette();
        render::svg::emit(
            &drawing,
            palette.text,
            palette.canvas_bg,
            render::svg::Fit::Natural,
        )
    } else {
        let rows = render::text::emit(&drawing);
        match wants_hash {
            true => format!("columns {}\n{rows}", render::text::columns(&drawing)),
            false => rows,
        }
    };
    Ok(match name {
        Some(name) => name + &picture,
        None => picture,
    })
}

fn fences_command(source: &str) -> Result<String, String> {
    #[derive(serde::Deserialize)]
    #[serde(untagged)]
    enum Fences {
        Texts(Vec<String>),
        Numbered {
            texts: Vec<String>,
            history: Vec<lineage::Said>,
        },
    }
    let pieces: Vec<_> = match serde_json::from_str(source).map_err(|e| e.to_string())? {
        Fences::Texts(texts) => texts.iter().map(|t| fence::pieces(t)).collect(),
        Fences::Numbered { texts, history } => lineage::numbered(&texts, &history),
    };
    serde_json::to_string(&pieces).map_err(|e| e.to_string())
}

/// JSON both ways, so the message comes back to the byte: printed raw, it
/// would gain the line break every answer ends with.
fn mend_command(source: &str) -> Result<String, String> {
    #[derive(serde::Deserialize)]
    struct Mend {
        text: String,
        filled: Option<String>,
        canvas: Option<String>,
        #[serde(default)]
        again: bool,
        #[serde(default)]
        history: Vec<lineage::Said>,
    }
    let mend: Mend = serde_json::from_str(source).map_err(|e| e.to_string())?;
    // Numbered once already, the line is known by its shape alone: the host
    // that held the canvas's own words let them go when the prompt was sent.
    let filled = match mend.again {
        true => lineage::sent_line(&mend.text),
        false => mend.filled.as_deref(),
    };
    let mended = lineage::mend(&mend.text, filled, mend.canvas.as_deref(), &mend.history);
    serde_json::to_string(&mended).map_err(|e| e.to_string())
}

fn carry_command(source: &str) -> Result<String, String> {
    #[derive(serde::Deserialize)]
    struct Carry {
        history: Vec<lineage::Said>,
        budget: Option<usize>,
    }
    let carry: Carry = serde_json::from_str(source).map_err(|e| e.to_string())?;
    let budget = carry.budget.unwrap_or(lineage::CARRY_BYTES);
    serde_json::to_string(&lineage::carry(&carry.history, budget)).map_err(|e| e.to_string())
}

fn list_command(source: &str) -> Result<String, String> {
    #[derive(serde::Deserialize)]
    struct List {
        history: Vec<lineage::Said>,
    }
    let list: List = serde_json::from_str(source).map_err(|e| e.to_string())?;
    serde_json::to_string(&lineage::list(&list.history)).map_err(|e| e.to_string())
}

fn show_command(source: &str) -> Result<String, String> {
    #[derive(serde::Deserialize)]
    struct Show {
        history: Vec<lineage::Said>,
        word: Option<String>,
        text: Option<String>,
    }
    let show: Show = serde_json::from_str(source).map_err(|e| e.to_string())?;
    let word = match (&show.word, &show.text) {
        (Some(word), _) => word.trim(),
        (None, Some(text)) => match lineage::referred(text) {
            Some(label) => label,
            None => return Ok("{}".into()),
        },
        (None, None) => "",
    };
    serde_json::to_string(&lineage::show(&show.history, word)).map_err(|e| e.to_string())
}

/// The canvas's line goes in as it was written, so a host passes it on
/// unread; what is wrong with it is said in words a host can show.
fn fill_command(source: &str) -> Result<String, String> {
    #[derive(serde::Deserialize)]
    struct Fill {
        history: Vec<lineage::Said>,
        emitted: String,
        opened: Option<String>,
    }
    #[derive(serde::Deserialize)]
    struct Emitted {
        graph: String,
        changes: Option<String>,
    }
    let fill: Fill = serde_json::from_str(source).map_err(|e| e.to_string())?;
    let emitted: Emitted = serde_json::from_str(&fill.emitted)
        .map_err(|_| "the canvas sent something unreadable".to_string())?;
    let filled = lineage::fill(
        &fill.history,
        &emitted.graph,
        emitted.changes.as_deref().unwrap_or(""),
        fill.opened.as_deref(),
    )
    .ok_or("the edited graph could not be read")?;
    serde_json::to_string(&filled).map_err(|e| e.to_string())
}

fn lineage_command(source: &str, freeze: bool) -> Result<String, String> {
    if !freeze {
        return Err("lineage needs --freeze, --mend, --carry, --list, --show or --fill".into());
    }
    let request: lineage::Request = serde_json::from_str(source).map_err(|e| e.to_string())?;
    serde_json::to_string(&lineage::freeze(&request)).map_err(|e| e.to_string())
}

/// The first argument that is neither a flag nor a flag's value.
///
/// Worth spelling out rather than filtering on a leading `--`: `--rows 16`
/// would otherwise leave `16` looking exactly like a filename.
fn positional(args: &[String]) -> Option<&String> {
    const TAKES_VALUE: &[&str] = &[
        "--columns",
        "--rows",
        "--listen",
        #[cfg(feature = "conformance")]
        "--applied",
        "--mod",
        "--theme",
        "--max-label",
        "--cell-aspect",
        "--fit",
        "--bind",
    ];
    let mut is_value = false;
    for arg in args {
        if is_value {
            is_value = false;
            continue;
        }
        if TAKES_VALUE.contains(&arg.as_str()) {
            is_value = true;
            continue;
        }
        if !arg.starts_with("--") {
            return Some(arg);
        }
    }
    None
}

/// The value after `flag`, as it was written.
fn text<'a>(args: &'a [String], flag: &str) -> Option<&'a String> {
    args.iter()
        .position(|a| a == flag)
        .and_then(|i| args.get(i + 1))
}

/// The value after `flag`, or `fallback` when it is absent or unreadable.
fn number<T: std::str::FromStr>(args: &[String], flag: &str, fallback: T) -> T {
    args.iter()
        .position(|a| a == flag)
        .and_then(|i| args.get(i + 1))
        .and_then(|v| v.parse().ok())
        .unwrap_or(fallback)
}

/// Runs a canvas until a line posted to its socket says to stop. Writes
/// frames, not text, so it answers with nothing for the caller to print.
fn canvas_command(
    source: &str,
    listen: Option<&String>,
    options: canvas::Options,
) -> Result<String, String> {
    let graph = read(source).map_err(|e| e.to_string())?.graph;
    let (socket, lines) = canvas::listen(listen.map(std::path::Path::new)).map_err(|e| {
        format!(
            "cannot listen{}: {e}",
            listen.map_or(String::new(), |path| format!(" at {path}"))
        )
    })?;
    let ran = canvas::run(&graph, options, &lines);
    canvas::forget(&socket);
    ran.map_err(|e| e.to_string())?;
    Ok(String::new())
}

fn slurp(path: Option<&str>) -> Result<String, String> {
    match path {
        Some(path) => std::fs::read_to_string(path).map_err(|e| format!("cannot read {path}: {e}")),
        None => {
            let mut buf = String::new();
            std::io::stdin()
                .read_to_string(&mut buf)
                .map(|_| buf)
                .map_err(|e| format!("cannot read stdin: {e}"))
        }
    }
}

fn fail(message: &str, code: i32) -> ! {
    eprintln!("{message}");
    std::process::exit(code)
}
