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
            let row: String = (area.x..area.x + area.width)
                .filter_map(|x| drawing.buffer.cell((x, y)).map(|c| c.symbol()))
                .collect();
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
