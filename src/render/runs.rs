//! A drawing as rows of styled text, for a host that draws text in cells but
//! has no `Raster`.
//!
//! The desktop lays a pane out in cells of its code font, and a `Client`'s
//! `mono` text is set a little narrower than a cell, by a proportion its host
//! measures: a picture drawn as text inside the region that takes the pointer
//! is patched row by row where an `Svg` is redrawn whole, which is what makes
//! it the quicker of the two to drag in. One frame is a JSON array of rows, each an array of
//! `[text, fg, bg]` runs: a stretch of cells sharing colours, a colour as
//! `#rrggbb` or `""` for the host's own.

use ratatui::style::Color;
use serde_json::{Value, json};

use super::Drawing;
use super::cells::{DEFAULT_COLOR, word};

/// The drawing as one line of JSON.
pub fn emit(drawing: &Drawing) -> String {
    let area = drawing.area;
    let colour = |c: Color| match word(c) {
        DEFAULT_COLOR => String::new(),
        v => format!("#{v:06x}"),
    };
    let rows: Vec<Value> = (area.y..area.y + area.height)
        .map(|y| {
            let mut runs: Vec<(String, String, String)> = Vec::new();
            for (_, cell) in super::glyphs(drawing, y) {
                let glyph = cell.symbol();
                if glyph.is_empty() {
                    continue;
                }
                let glyph = if glyph.chars().any(char::is_control) {
                    " "
                } else {
                    glyph
                };
                let (fg, bg) = (colour(cell.fg), colour(cell.bg));
                // A blank shows no foreground, so it joins whatever run its
                // background allows, and a run of blanks takes the colour of
                // the first glyph after it. A host bounds the tree a frame
                // becomes, and a dotted background would otherwise be two runs
                // a dot: 3,177 elements for a 200 by 60 canvas, where this
                // makes 394 (2026-11-23).
                let is_blank = glyph.trim().is_empty();
                match runs.last_mut() {
                    Some(run) if run.2 == bg && (run.1 == fg || is_blank) => run.0.push_str(glyph),
                    Some(run) if run.2 == bg && run.0.trim().is_empty() => {
                        run.0.push_str(glyph);
                        run.1 = fg;
                    }
                    _ => runs.push((glyph.to_string(), fg, bg)),
                }
            }
            // Blank cells at the end of a row draw nothing a host has to lay out.
            if runs
                .last()
                .is_some_and(|r| r.2.is_empty() && r.0.trim().is_empty())
            {
                runs.pop();
            }
            Value::Array(runs.into_iter().map(|(t, f, b)| json!([t, f, b])).collect())
        })
        .collect();
    Value::Array(rows).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graph::Look;

    #[test]
    fn a_frame_is_rows_of_runs_as_wide_as_the_drawing() {
        let graph = crate::read("flowchart LR\n  a[parse] --> b[\"a & b\"]")
            .unwrap()
            .graph;
        let mut flow = graph.to_flow(&Look::default()).unwrap();
        let drawing = crate::render::natural(&mut flow, &Look::default()).unwrap();
        let frame = emit(&drawing);
        assert!(frame.starts_with('[') && !frame.contains('\n'));
        let rows: Vec<Vec<(String, String, String)>> = serde_json::from_str(&frame).unwrap();
        assert_eq!(rows.len(), drawing.area.height as usize);
        let text: String = rows.iter().flatten().map(|r| r.0.as_str()).collect();
        assert!(text.contains("parse") && text.contains("a & b"), "{text}");
        for row in &rows {
            let width: usize = row.iter().map(|r| r.0.chars().count()).sum();
            assert!(width <= drawing.area.width as usize);
        }
    }

    #[test]
    fn blanks_between_glyphs_of_one_colour_do_not_break_a_run() {
        use ratatui::{buffer::Buffer, layout::Rect, style::Style};
        let area = Rect::new(0, 0, 9, 1);
        let mut buffer = Buffer::empty(area);
        let dot = Style::default().fg(Color::Rgb(0x26, 0x26, 0x26));
        buffer.set_string(2, 0, "·", dot);
        buffer.set_string(6, 0, "·", dot);
        buffer.set_string(8, 0, "x", Style::default().fg(Color::Rgb(0xff, 0xff, 0xff)));
        let frame = emit(&Drawing { buffer, area });
        assert_eq!(
            frame,
            r##"[[["  ·   · ","#262626",""],["x","#ffffff",""]]]"##
        );
    }
}
