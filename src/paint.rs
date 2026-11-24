//! Colours a graph is asked to be drawn in, as mermaid spells them.
//!
//! A model that draws a diagram reaches for `classDef done fill:#9f9` as
//! readily as for the arrows, and then says in its prose that green means
//! done. Dropping those lines made the prose describe a picture nobody drew,
//! so they are carried and drawn.
//!
//! What mermaid writes is CSS: properties by name, values as written. They are
//! kept that way, sorted by name so one set of colours has one spelling, and
//! read as colours only when drawn. A node draws its `fill` behind it, its
//! `stroke` as its border and its `color` as its text; an edge draws its
//! `stroke` as its line and `color` as its label; a group, which edges run
//! through, has no fill and draws one as its border when it has no stroke.
//!
//! What is asked for is drawn, and what is drawn can be read: a colour that
//! cannot be told from what it stands on ([`shows`]) is not used. A model
//! writes `color` for its `fill`, and a `fill` alone for text it takes to be
//! dark; so text on a fill is the `color` where that reads there, and black
//! or white where it does not ([`readable`]).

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

/// How far apart text and what it stands on have to be to be read: WCAG's
/// figure for large text, and the gap in what was measured (2026-11-24). Of
/// seven classes a model wrote with pastel fills, every `color` is under 2 on
/// a dark node (1.04 to 1.97) and over 8 on its own fill. The colours
/// ligament itself gives a statechart, chosen to be read on both themes, are
/// 3.14 at their least.
pub const TEXT_LEAST: f64 = 3.0;

/// The same for a line, which only has to be seen. Of the 16 strokes and 7
/// link strokes the corpus holds none is under 2 on either theme; `#333`,
/// the border mermaid's own examples give a filled node, is 1.3 on a dark one.
pub const LINE_LEAST: f64 = 2.0;

/// How far apart two colours are, from 1 for the same to 21 for black on
/// white (WCAG's contrast ratio), or nothing for one that names no colour of
/// its own, a terminal's default.
pub fn contrast(a: Color, b: Color) -> Option<f64> {
    let luminance = |c: Color| {
        let rgb = crate::render::cells::word(c);
        (rgb != crate::render::cells::DEFAULT_COLOR).then(|| {
            let channel = |shift: u32| {
                let v = f64::from((rgb >> shift) & 0xff) / 255.0;
                if v <= 0.03928 {
                    v / 12.92
                } else {
                    ((v + 0.055) / 1.055).powf(2.4)
                }
            };
            0.2126 * channel(16) + 0.7152 * channel(8) + 0.0722 * channel(0)
        })
    };
    let (a, b) = (luminance(a)?, luminance(b)?);
    Some((a.max(b) + 0.05) / (a.min(b) + 0.05))
}

/// Whether `colour` can be told from `ground` by at least `least`. A ground
/// with no colour of its own cannot be measured against, and shows anything.
pub fn shows(colour: Color, ground: Color, least: f64) -> bool {
    contrast(colour, ground).is_none_or(|by| by >= least)
}

/// Black or white, whichever is the further from `ground`: what text is
/// drawn in on a fill it was given no colour for, or none that reads there.
pub fn readable(ground: Color) -> Color {
    let (black, white) = (Color::Rgb(0, 0, 0), Color::Rgb(255, 255, 255));
    let far = |c| contrast(c, ground).unwrap_or(0.0);
    if far(black) >= far(white) {
        black
    } else {
        white
    }
}

/// The colour a node is filled with, or nothing for `none`, `transparent`
/// and no fill at all.
pub fn fill(paint: &Paint) -> Option<Color> {
    paint.get("fill").and_then(|v| colour(v))
}

/// The colour a group's border draws in on `ground`: its stroke, or its fill
/// without one or where the stroke would not be seen. A group has no fill
/// behind it, so the border is where its fill can show.
pub fn border(paint: &Paint, ground: Color) -> Option<Color> {
    ["stroke", "fill"]
        .iter()
        .filter_map(|name| paint.get(*name).and_then(|v| colour(v)))
        .find(|c| shows(*c, ground, LINE_LEAST))
}

/// Whether a node's border is asked for in dashes: any `stroke-dasharray`
/// but the two that say a solid line.
pub fn is_dashed(paint: &Paint) -> bool {
    paint
        .get("stroke-dasharray")
        .is_some_and(|v| !matches!(v.trim(), "none" | "0"))
}

/// The colour text draws in on `ground`, where it can be read there.
pub fn text(paint: &Paint, ground: Color) -> Option<Color> {
    let asked = paint.get("color").and_then(|v| colour(v))?;
    shows(asked, ground, TEXT_LEAST).then_some(asked)
}

/// The colour an edge's line draws in on `ground`, where it is seen there.
pub fn line(paint: &Paint, ground: Color) -> Option<Color> {
    let asked = paint.get("stroke").and_then(|v| colour(v))?;
    shows(asked, ground, LINE_LEAST).then_some(asked)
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
    fn a_colour_is_drawn_only_where_it_shows() {
        let (dark, light) = (Color::Rgb(0x1c, 0x1c, 0x1c), Color::Rgb(0xff, 0xff, 0xff));
        // What a model writes for a pastel fill: dark text, a mid stroke.
        let class = read("fill:#dbeafe,stroke:#2563eb,color:#1e3a8a");
        assert_eq!(text(&class, dark), None, "dark blue on a dark node");
        assert_eq!(text(&class, light), Some(Color::Rgb(0x1e, 0x3a, 0x8a)));
        assert_eq!(border(&class, dark), Some(Color::Rgb(0x25, 0x63, 0xeb)));
        // Mermaid's own example on a group, which has no fill behind it: the
        // stroke is lost on a dark ground, and the fill is the border.
        let example = read("fill:#f9f,stroke:#333");
        assert_eq!(border(&example, dark), Some(Color::Rgb(0xff, 0x99, 0xff)));
        assert_eq!(border(&example, light), Some(Color::Rgb(0x33, 0x33, 0x33)));
        assert_eq!(
            line(&read("stroke:#333"), Color::Rgb(0x12, 0x12, 0x12)),
            None
        );
        // A terminal's own ground cannot be measured against.
        assert_eq!(
            text(&class, Color::Reset),
            Some(Color::Rgb(0x1e, 0x3a, 0x8a))
        );
        assert_eq!(readable(Color::Rgb(0xff, 0x99, 0xff)), Color::Rgb(0, 0, 0));
        assert_eq!(
            readable(Color::Rgb(0x1f, 0x29, 0x37)),
            Color::Rgb(255, 255, 255)
        );
        assert_eq!(fill(&read("fill:none")), None);
        let black_on_white = contrast(Color::Rgb(0, 0, 0), light).unwrap();
        assert!((black_on_white - 21.0).abs() < 0.01, "{black_on_white}");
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
             classDef done stroke:#0f0\n  style c color:#58a6ff\n  linkStyle 1 stroke:#f00",
        )
        .unwrap()
        .graph;
        let mut flow = graph.to_flow(&Look::default()).unwrap();
        let drawing = crate::render::natural(&mut flow, &Look::default()).unwrap();
        let fg: Vec<Color> = drawing.buffer.content().iter().map(|c| c.fg).collect();
        for colour in [
            Color::Rgb(0, 255, 0),
            Color::Rgb(0x58, 0xa6, 0xff),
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
        assert_eq!(
            border(&read("fill:#f00"), Color::Reset),
            Some(Color::Rgb(255, 0, 0))
        );
        assert_eq!(
            border(&read("fill:#f00,stroke:#00f"), Color::Reset),
            Some(Color::Rgb(0, 0, 255))
        );
    }

    /// What a class asks for is what a node is drawn in, and its text reads
    /// on it whichever theme it is drawn for.
    #[test]
    fn a_node_is_filled_as_asked_and_its_text_reads_on_the_fill() {
        use ratatui::style::Color::Rgb;
        let graph = crate::read(
            "flowchart LR\n  a[plain] --> b[pale]:::pale --> c[pink]:::pink --> d[deep]:::deep\n  \
             subgraph G[group]\n    e[in]\n  end\n  \
             classDef pale fill:#dbeafe,stroke:#2563eb,color:#1e3a8a\n  \
             classDef pink fill:#f9f,stroke:#333\n  classDef deep fill:#1f2937,color:#111827\n  \
             style G fill:#fef9c3,stroke:#ca8a04\n",
        )
        .unwrap()
        .graph;
        for theme in ["dark", "light"] {
            let look = crate::graph::Look::default().with_theme_named(theme);
            let mut flow = graph.to_flow(&look).unwrap();
            let mut of = |id: &str| {
                let c = flow.node_content_mut(id).unwrap();
                (
                    c.background,
                    c.text_style.and_then(|s| s.fg),
                    c.border_style.and_then(|s| s.fg),
                )
            };
            assert_eq!(of("a"), (None, None, None), "{theme}: the theme's own");
            let pale = (
                Some(Some(Rgb(0xdb, 0xea, 0xfe))),
                Some(Rgb(0x1e, 0x3a, 0x8a)),
                Some(Rgb(0x25, 0x63, 0xeb)),
            );
            assert_eq!(of("b"), pale, "{theme}: as written");
            // No colour for its text: black, which reads on pink.
            assert_eq!(of("c").1, Some(Rgb(0, 0, 0)), "{theme}");
            // A colour that does not read on its own fill gives way to one that does.
            assert_eq!(of("d").1, Some(Rgb(255, 255, 255)), "{theme}");
            // Edges run through a group: its fill is not drawn behind it.
            assert_eq!(of("G").0, Some(None), "{theme}");
            assert_eq!(of("G").2, Some(Rgb(0xca, 0x8a, 0x04)), "{theme}");
        }
    }
}
