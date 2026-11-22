//! Colours a graph is asked to be drawn in, as mermaid spells them.
//!
//! A model that draws a diagram reaches for `classDef done fill:#9f9` as
//! readily as for the arrows, and then says in its prose that green means
//! done. Dropping those lines made the prose describe a picture nobody drew,
//! so they are carried and drawn.
//!
//! What mermaid writes is CSS: properties by name, values as written. They are
//! kept that way, sorted by name so one set of colours has one spelling, and
//! read as colours only when drawn. A terminal has no fill behind a box's text
//! worth the name — a pastel fill under light text cannot be read — so a node
//! draws its `stroke` as its border, its `fill` there when it has no stroke,
//! and its `color` as its text. An edge draws its `stroke` as its line and
//! `color` as its label.

use std::collections::BTreeMap;

use ratatui::style::Color;

/// CSS properties by name, as `fill:#9f9,stroke:#333` writes them.
pub type Paint = BTreeMap<String, String>;

/// The declarations in `fill:#9f9,stroke:#333`, skipping any that are not
/// `name:value`. A comma inside `rgb(…)` belongs to the value.
pub fn read(text: &str) -> Paint {
    let text = text.trim().trim_end_matches(';');
    let mut out = Paint::new();
    let mut depth = 0usize;
    let mut start = 0;
    let mut parts = Vec::new();
    for (i, c) in text.char_indices() {
        match c {
            '(' => depth += 1,
            ')' => depth = depth.saturating_sub(1),
            ',' if depth == 0 => {
                parts.push(&text[start..i]);
                start = i + 1;
            }
            _ => {}
        }
    }
    parts.push(&text[start..]);
    for part in parts {
        if let Some((name, value)) = part.split_once(':') {
            let (name, value) = (name.trim(), value.trim());
            if is_declaration(name, value) {
                out.insert(name.to_string(), value.to_string());
            }
        }
    }
    out
}

/// The declarations as mermaid writes them.
pub fn write(paint: &Paint) -> String {
    paint
        .iter()
        .map(|(name, value)| format!("{name}:{value}"))
        .collect::<Vec<_>>()
        .join(",")
}

/// Whether `name:value` reads back as itself: a property name, and a value
/// with no comma outside parentheses, no `;` and no line break, any of which
/// would end it early.
pub fn is_declaration(name: &str, value: &str) -> bool {
    let is_name = !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-');
    let mut depth = 0i32;
    let is_value = !value.is_empty()
        && value == value.trim()
        && value.chars().all(|c| {
            depth += match c {
                '(' => 1,
                ')' => -1,
                _ => 0,
            };
            depth >= 0 && !matches!(c, ';' | '\n' | '\r') && !(c == ',' && depth == 0)
        })
        && depth == 0;
    is_name && is_value
}

/// The colour a CSS value names, or nothing for one a terminal cannot draw:
/// `none`, `transparent`, or a name not in the table.
pub fn colour(value: &str) -> Option<Color> {
    let value = value.trim().to_ascii_lowercase();
    if let Some(hex) = value.strip_prefix('#') {
        let digits: Vec<u8> = hex
            .chars()
            .map(|c| c.to_digit(16).map(|d| d as u8))
            .collect::<Option<_>>()?;
        return match digits.len() {
            // `#rgb` and `#rgba`: each digit doubled.
            3 | 4 => Some(Color::Rgb(digits[0] * 17, digits[1] * 17, digits[2] * 17)),
            6 | 8 => Some(Color::Rgb(
                digits[0] * 16 + digits[1],
                digits[2] * 16 + digits[3],
                digits[4] * 16 + digits[5],
            )),
            _ => None,
        };
    }
    if let Some(inner) = value
        .strip_prefix("rgba(")
        .or_else(|| value.strip_prefix("rgb("))
        .and_then(|v| v.strip_suffix(')'))
    {
        let channels: Vec<u8> = inner
            .split([',', ' ', '/'])
            .filter(|c| !c.is_empty())
            .take(3)
            .map(|c| c.parse::<f64>().ok().map(|v| v.clamp(0.0, 255.0) as u8))
            .collect::<Option<_>>()?;
        return match channels[..] {
            [r, g, b] => Some(Color::Rgb(r, g, b)),
            _ => None,
        };
    }
    NAMED
        .iter()
        .find(|(name, _)| *name == value)
        .map(|&(_, (r, g, b))| Color::Rgb(r, g, b))
}

/// The CSS colour names models write, by their CSS values.
const NAMED: [(&str, (u8, u8, u8)); 40] = [
    ("black", (0, 0, 0)),
    ("white", (255, 255, 255)),
    ("red", (255, 0, 0)),
    ("green", (0, 128, 0)),
    ("blue", (0, 0, 255)),
    ("yellow", (255, 255, 0)),
    ("orange", (255, 165, 0)),
    ("purple", (128, 0, 128)),
    ("pink", (255, 192, 203)),
    ("gray", (128, 128, 128)),
    ("grey", (128, 128, 128)),
    ("cyan", (0, 255, 255)),
    ("magenta", (255, 0, 255)),
    ("lime", (0, 255, 0)),
    ("navy", (0, 0, 128)),
    ("teal", (0, 128, 128)),
    ("maroon", (128, 0, 0)),
    ("olive", (128, 128, 0)),
    ("silver", (192, 192, 192)),
    ("gold", (255, 215, 0)),
    ("brown", (165, 42, 42)),
    ("coral", (255, 127, 80)),
    ("salmon", (250, 128, 114)),
    ("violet", (238, 130, 238)),
    ("indigo", (75, 0, 130)),
    ("crimson", (220, 20, 60)),
    ("tomato", (255, 99, 71)),
    ("orchid", (218, 112, 214)),
    ("khaki", (240, 230, 140)),
    ("lightgreen", (144, 238, 144)),
    ("lightblue", (173, 216, 230)),
    ("darkgreen", (0, 100, 0)),
    ("darkred", (139, 0, 0)),
    ("darkblue", (0, 0, 139)),
    ("lightgray", (211, 211, 211)),
    ("lightgrey", (211, 211, 211)),
    ("darkgray", (169, 169, 169)),
    ("darkgrey", (169, 169, 169)),
    ("steelblue", (70, 130, 180)),
    ("skyblue", (135, 206, 235)),
];

/// The colour a node's border draws in: its stroke, or its fill without one.
pub fn border(paint: &Paint) -> Option<Color> {
    ["stroke", "fill"]
        .iter()
        .find_map(|name| paint.get(*name).and_then(|v| colour(v)))
}

/// Whether a node's border is asked for in dashes: any `stroke-dasharray`
/// but the two that say a solid line.
pub fn is_dashed(paint: &Paint) -> bool {
    paint
        .get("stroke-dasharray")
        .is_some_and(|v| !matches!(v.trim(), "none" | "0"))
}

/// The colour text draws in.
pub fn text(paint: &Paint) -> Option<Color> {
    paint.get("color").and_then(|v| colour(v))
}

/// The colour an edge's line draws in.
pub fn line(paint: &Paint) -> Option<Color> {
    paint.get("stroke").and_then(|v| colour(v))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn declarations_read_and_write_back() {
        let paint = read("fill:#9f9, stroke:rgb(1, 2, 3),stroke-width:2px;");
        assert_eq!(
            paint.get("stroke").map(String::as_str),
            Some("rgb(1, 2, 3)")
        );
        assert_eq!(
            write(&paint),
            "fill:#9f9,stroke:rgb(1, 2, 3),stroke-width:2px"
        );
        assert_eq!(read(&write(&paint)), paint);
        assert!(read("nonsense, :x, y:").is_empty());
    }

    #[test]
    fn colours_mermaid_writes_are_read() {
        assert_eq!(colour("#9f9"), Some(Color::Rgb(153, 255, 153)));
        assert_eq!(colour("#1A2b3C"), Some(Color::Rgb(26, 43, 60)));
        assert_eq!(colour("rgb(255, 0, 10)"), Some(Color::Rgb(255, 0, 10)));
        assert_eq!(colour("Green"), Some(Color::Rgb(0, 128, 0)));
        assert_eq!(colour("none"), None);
        assert_eq!(colour("#12"), None);
    }

    /// What the prose says is green has to be green in the picture.
    #[test]
    fn a_styled_graph_draws_in_its_colours() {
        use crate::graph::Look;
        let graph = crate::read(
            "flowchart LR\n  a[parse]:::done --> b[layout]\n  b --> c[draw]\n  \
             classDef done stroke:#0f0\n  style c color:#00f\n  linkStyle 1 stroke:#f00",
        )
        .unwrap()
        .graph;
        let mut flow = graph.to_flow(&Look::default()).unwrap();
        let drawing = crate::render::natural(&mut flow, &Look::default()).unwrap();
        let fg: Vec<Color> = drawing.buffer.content().iter().map(|c| c.fg).collect();
        for colour in [
            Color::Rgb(0, 255, 0),
            Color::Rgb(0, 0, 255),
            Color::Rgb(255, 0, 0),
        ] {
            assert!(fg.contains(&colour), "{colour:?} is not drawn");
        }
        assert_eq!(
            crate::mermaid::parse(&graph.to_mermaid()).unwrap().graph,
            graph
        );
    }

    #[test]
    fn a_node_without_a_stroke_borders_in_its_fill() {
        assert_eq!(border(&read("fill:#f00")), Some(Color::Rgb(255, 0, 0)));
        assert_eq!(
            border(&read("fill:#f00,stroke:#00f")),
            Some(Color::Rgb(0, 0, 255))
        );
    }
}
