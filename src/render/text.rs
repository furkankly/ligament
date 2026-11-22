//! A drawing as plain rows, for a host with no cell grid of its own.
//!
//! Every surface can show monospaced text in a fenced block, so this is the
//! projection that always works — and the one that drops colour, since there is
//! nowhere for it to go.

use super::Drawing;

/// The drawing as rows, trailing blanks trimmed.
///
/// The gutter the renderer leaves goes with them: it is painted canvas in the
/// cell encoding and nothing but spaces here, so a text drawing would otherwise
/// open and close on a blank line for no reason.
pub fn emit(drawing: &Drawing) -> String {
    let area = drawing.area;
    let rows: Vec<String> = (area.y..area.y + area.height)
        .map(|y| {
            let row: String = super::glyphs(drawing, y).map(|(_, c)| c.symbol()).collect();
            row.trim_end().to_string()
        })
        .collect();
    let first = rows.iter().position(|r| !r.is_empty()).unwrap_or(0);
    let last = rows.iter().rposition(|r| !r.is_empty()).unwrap_or(first);
    rows[first..=last].join("\n")
}

/// The drawing's width in columns, which is what a caller compares against the
/// room it has. It cannot be recovered from the rows: those are characters.
pub fn columns(drawing: &Drawing) -> u16 {
    drawing.area.width
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graph::{Look, columns};

    fn drawn(source: &str) -> (Drawing, String) {
        let graph = crate::read(source).unwrap().graph;
        let look = Look::default();
        let drawing = crate::render::natural_within(&graph, &look, None)
            .unwrap()
            .1;
        let text = emit(&drawing);
        (drawing, text)
    }

    /// A character two cells wide holds one cell of the buffer and blanks the
    /// next. Written cell by cell, `登录` came out `登 录 ` and pushed the
    /// border after it two cells right.
    #[test]
    fn a_wide_label_sits_inside_its_box() {
        let source = "flowchart LR\n a[登录 用户] -->|検証する| b[検証 ✅ ok]\n subgraph 認証グループ\n  b\n end";
        let (drawing, text) = drawn(source);
        for said in ["│登录 用户│", "検証する", "│検証 ✅ ok│", "認証グループ"]
        {
            assert!(text.contains(said), "{said} in\n{text}");
        }
        // Every row is as wide as the drawing says, none a cell past it.
        let widest = text.lines().map(columns).max().unwrap();
        assert!(
            widest <= usize::from(drawing.area.width),
            "{widest}\n{text}"
        );
        // A box's sides stand in one column, top to bottom.
        let rows: Vec<&str> = text.lines().collect();
        let at = |row: &str, glyph: &str| row.find(glyph).map(|i| columns(&row[..i]));
        let top = rows.iter().position(|r| r.contains("╭─────────╮")).unwrap();
        assert_eq!(at(rows[top], "╭─────────╮"), at(rows[top + 1], "│登录"));
        assert_eq!(
            at(rows[top], "╮").map(|c| c + 1),
            at(rows[top + 1], "│──")
                .or(at(rows[top + 1], "│─"))
                .map(|c| c + 1),
            "the right border under the corner\n{text}"
        );
    }

    /// A grid of cells says one glyph a cell, so it holds a drawing only
    /// when nothing in it is wide.
    #[test]
    fn cells_hold_a_drawing_with_no_wide_character() {
        use crate::render::cells::holds;
        assert!(holds(&drawn("flowchart LR\n a[café] --> b[naïve ≈ ok]").0));
        assert!(
            !holds(&drawn("flowchart LR\n a[登录] --> b").0),
            "two cells a character"
        );
        assert!(
            !holds(&drawn("flowchart LR\n a[ok ✅] --> b").0),
            "a wide emoji"
        );
        assert!(
            !holds(&drawn("flowchart LR\n a[go 🚀] --> b").0),
            "past the BMP"
        );
    }

    #[test]
    fn runs_say_a_wide_character_once_and_nothing_for_its_second_cell() {
        let (drawing, _) = drawn("flowchart LR\n a[登录] --> b");
        let frame = crate::render::runs::emit(&drawing);
        let rows: Vec<Vec<(String, String, String)>> = serde_json::from_str(&frame).unwrap();
        let said: Vec<String> = rows
            .iter()
            .map(|row| row.iter().map(|r| r.0.as_str()).collect())
            .collect();
        assert!(said.iter().any(|row| row.contains("│登录│")), "{said:?}");
        for row in &said {
            assert!(columns(row) <= usize::from(drawing.area.width), "{row:?}");
        }
    }
}
