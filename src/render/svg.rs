//! A drawing as SVG text, for a host that draws markup but not cells.
//!
//! Projected from the cell grid, not from rataflow's geometry: the one desktop
//! host this serves reports the pointer in cells, so a picture laid out on the
//! same grid is what keeps a click on the node it looks like it hits. In a
//! transcript the markup has a size of its own, a cell per unit, which the host
//! scales down to the column it has. On a canvas it is drawn to fill the pane's
//! width: its own size is far wider than any pane, so the host scales it down to
//! the slot, and its height follows in the proportions of the host's cells,
//! which the host measures and passes in.
//!
//! A run of cells sharing a colour is one `<text>` held to its grid width by
//! `textLength`, so the font the host picks cannot drift a column. Box-drawing
//! glyphs come from that font too, which is the known cost: lines may not meet
//! across rows the way a terminal's do.

use ratatui::style::Color;

use super::Drawing;
use super::cells::{DEFAULT_COLOR, word};

/// Units per cell. The aspect is a terminal's, about one to two; the absolute
/// size only sets the font's, since the markup is stretched to its box.
const CELL_WIDTH: u32 = 10;
const CELL_HEIGHT: u32 = 20;

/// The font size and baseline that sit a monospace glyph inside a cell.
const FONT_SIZE: u32 = 16;
const BASELINE: u32 = 15;

/// How many times wider than its grid a filling picture says it is, so that
/// the host's "no wider than the slot" is what sets its width.
const FILL_SCALE: f64 = 8.0;

/// How the markup is sized.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Fit {
    /// A cell per unit, at a terminal's aspect.
    Natural,
    /// As wide as the slot, and as tall as the grid is at `cell_aspect`, a
    /// cell's height over its width where it is drawn.
    Fill { cell_aspect: f64 },
}

/// The drawing as one line of SVG, `default_fg` and `default_bg` standing in
/// for the colours a terminal would have chosen.
pub fn emit(drawing: &Drawing, default_fg: Color, default_bg: Color, fit: Fit) -> String {
    let area = drawing.area;
    let (width, height) = (
        u32::from(area.width) * CELL_WIDTH,
        u32::from(area.height) * CELL_HEIGHT,
    );
    let colour = |c: Color, fallback: Color| -> String {
        let value = match word(c) {
            DEFAULT_COLOR => word(fallback),
            v => v,
        };
        // Still the terminal's own after the fallback: there is no terminal.
        let value = if value == DEFAULT_COLOR { 0 } else { value };
        format!("#{value:06x}")
    };
    let size = match fit {
        Fit::Fill { cell_aspect } => {
            let unit = f64::from(CELL_WIDTH) * FILL_SCALE;
            format!(
                r#"width="{}" height="{}" preserveAspectRatio="none""#,
                (f64::from(area.width) * unit).round(),
                (f64::from(area.height) * unit * cell_aspect).round(),
            )
        }
        Fit::Natural => format!(r#"width="{width}" height="{height}""#),
    };
    let mut out = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {width} {height}" {size} font-family="ui-monospace,SFMono-Regular,Menlo,Consolas,monospace" font-size="{FONT_SIZE}"><rect width="{width}" height="{height}" fill="{}"/>"#,
        colour(default_bg, Color::Black)
    );

    for (row, y) in (area.y..area.y + area.height).enumerate() {
        let top = row as u32 * CELL_HEIGHT;
        let cells: Vec<(char, String, String)> = (area.x..area.x + area.width)
            .map(|x| {
                let cell = drawing.buffer.cell((x, y));
                let glyph = cell
                    .and_then(|c| c.symbol().chars().next())
                    .filter(|c| !c.is_control())
                    .unwrap_or(' ');
                let fg = colour(cell.map_or(Color::Reset, |c| c.fg), default_fg);
                let bg = colour(cell.map_or(Color::Reset, |c| c.bg), default_bg);
                (glyph, fg, bg)
            })
            .collect();

        // Backgrounds first, a rect per run, skipping the canvas colour the
        // whole picture already has.
        let canvas = colour(default_bg, Color::Black);
        for (start, len, bg) in runs(&cells, |c| c.2.clone()) {
            if bg != canvas {
                out.push_str(&format!(
                    r#"<rect x="{}" y="{top}" width="{}" height="{CELL_HEIGHT}" fill="{bg}"/>"#,
                    start as u32 * CELL_WIDTH,
                    len as u32 * CELL_WIDTH,
                ));
            }
        }
        // A blank shows no foreground, so it stays in the run it stands in:
        // a dotted background is one `<text>` a row, not one a dot, which is
        // what keeps a frame within what a host takes as markup (a 200 by 60
        // canvas: 181,422 characters a text a dot, 2026-11-23).
        let mut inked: Vec<(usize, usize, &str)> = Vec::new();
        for (i, (glyph, fg, _)) in cells.iter().enumerate() {
            if *glyph == ' ' {
                continue;
            }
            match inked.last_mut() {
                Some((_, end, last)) if *last == fg.as_str() => *end = i + 1,
                _ => inked.push((i, i + 1, fg.as_str())),
            }
        }
        for (start, end, fg) in inked {
            let text: String = cells[start..end].iter().map(|c| c.0).collect();
            out.push_str(&format!(
                r#"<text x="{}" y="{}" fill="{fg}" textLength="{}" lengthAdjust="spacingAndGlyphs" xml:space="preserve">{}</text>"#,
                start as u32 * CELL_WIDTH,
                top + BASELINE,
                (end - start) as u32 * CELL_WIDTH,
                escape(&text),
            ));
        }
    }
    out.push_str("</svg>");
    out
}

/// Maximal runs of cells sharing `key`, as `(start, length, key)`.
fn runs<T, K: PartialEq>(cells: &[T], key: impl Fn(&T) -> K) -> Vec<(usize, usize, K)> {
    let mut out: Vec<(usize, usize, K)> = Vec::new();
    for (i, cell) in cells.iter().enumerate() {
        let k = key(cell);
        match out.last_mut() {
            Some((_, len, last)) if *last == k => *len += 1,
            _ => out.push((i, 1, k)),
        }
    }
    out
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graph::Look;

    #[test]
    fn a_drawing_is_one_line_of_svg_with_every_label_in_it() {
        let graph = crate::read("flowchart LR\n  a[parse <x>] --> b[a & b]")
            .unwrap()
            .graph;
        let mut flow = graph.to_flow(&Look::default()).unwrap();
        let drawing = crate::render::natural(&mut flow, &Look::default()).unwrap();
        let svg = emit(&drawing, Color::White, Color::Black, Fit::Natural);
        assert!(svg.starts_with("<svg") && svg.ends_with("</svg>"));
        assert!(!svg.contains('\n'), "a frame is one line");
        assert!(svg.contains("parse &lt;x&gt;"), "{svg}");
        assert!(svg.contains("a &amp; b"), "{svg}");
    }

    #[test]
    fn glyphs_of_one_colour_with_blanks_between_are_one_text() {
        use ratatui::{buffer::Buffer, layout::Rect, style::Style};
        let area = Rect::new(0, 0, 9, 1);
        let mut buffer = Buffer::empty(area);
        let dot = Style::default().fg(Color::Rgb(0x26, 0x26, 0x26));
        buffer.set_string(2, 0, "·", dot);
        buffer.set_string(6, 0, "·", dot);
        let svg = emit(
            &Drawing { buffer, area },
            Color::White,
            Color::Black,
            Fit::Natural,
        );
        assert_eq!(svg.matches("<text").count(), 1, "{svg}");
        assert!(
            svg.contains(r##"x="20" y="15" fill="#262626" textLength="50""##),
            "{svg}"
        );
        assert!(svg.contains(">·   ·</text>"), "{svg}");
    }
}
