//! A drawing as a cell grid, for a host that paints cells itself.
//!
//! The encoding is Claude Code's `Raster` element: `columns * rows` little-endian
//! `u32` triplets `[codePoint, foreground, background]`, standard padded base64.
//! A colour is `0x00RRGGBB`, or [`DEFAULT_COLOR`] where the terminal decides.
//!
//! The host refuses a frame whole if any cell is not a printable, single-width
//! BMP character. What this renderer draws of its own is all that: box
//! drawing, braille, blocks. A label can hold anything, so a caller asks
//! [`holds`] first, and a drawing with a wide character in it, Chinese or an
//! emoji, goes out as text instead.

use ratatui::style::Color;

use super::Drawing;

/// What the encoding uses for "whatever colour the terminal already uses".
pub const DEFAULT_COLOR: u32 = 0x0100_0000;

/// A drawing packed for a host that paints cells.
pub struct Cells {
    pub columns: u16,
    pub rows: u16,
    /// Standard padded base64 of the packed triplets.
    pub base64: String,
}

impl std::fmt::Display for Cells {
    /// `<columns> <rows> <base64>`, one line, as the CLI writes it.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} {} {}", self.columns, self.rows, self.base64)
    }
}

/// Whether the encoding can say this drawing: every cell a glyph one cell
/// wide, of one character, in the BMP.
pub fn holds(drawing: &Drawing) -> bool {
    let area = drawing.area;
    let fits = |symbol: &str| {
        let mut chars = symbol.chars();
        match (chars.next(), chars.next()) {
            (Some(c), None) => (c as u32) <= 0xFFFF && crate::graph::columns(symbol) == 1,
            (None, _) => true,
            _ => false,
        }
    };
    (area.y..area.y + area.height).all(|y| {
        (area.x..area.x + area.width)
            .all(|x| drawing.buffer.cell((x, y)).is_none_or(|c| fits(c.symbol())))
    })
}

/// Packs the drawing's cells. A glyph the encoding cannot say is a space:
/// [`holds`] is how a caller knows there is none.
pub fn emit(drawing: &Drawing) -> Cells {
    let area = drawing.area;
    let count = area.width as usize * area.height as usize;
    let mut bytes = Vec::with_capacity(count * 12);
    for y in area.y..area.y + area.height {
        for x in area.x..area.x + area.width {
            let cell = drawing.buffer.cell((x, y));
            let glyph = cell
                .and_then(|c| c.symbol().chars().next())
                .filter(|c| !c.is_control() && (*c as u32) <= 0xFFFF)
                .unwrap_or(' ');
            let fg = cell.map_or(DEFAULT_COLOR, |c| word(c.fg));
            let bg = cell.map_or(DEFAULT_COLOR, |c| word(c.bg));
            for value in [glyph as u32, fg, bg] {
                bytes.extend_from_slice(&value.to_le_bytes());
            }
        }
    }
    Cells {
        columns: area.width,
        rows: area.height,
        base64: base64(&bytes),
    }
}

/// A ratatui colour in the encoding's form.
pub(crate) fn word(color: Color) -> u32 {
    let (r, g, b) = match color {
        Color::Reset => return DEFAULT_COLOR,
        Color::Rgb(r, g, b) => (r, g, b),
        Color::Indexed(i) => xterm(i),
        Color::Black => xterm(0),
        Color::Red => xterm(1),
        Color::Green => xterm(2),
        Color::Yellow => xterm(3),
        Color::Blue => xterm(4),
        Color::Magenta => xterm(5),
        Color::Cyan => xterm(6),
        Color::Gray => xterm(7),
        Color::DarkGray => xterm(8),
        Color::LightRed => xterm(9),
        Color::LightGreen => xterm(10),
        Color::LightYellow => xterm(11),
        Color::LightBlue => xterm(12),
        Color::LightMagenta => xterm(13),
        Color::LightCyan => xterm(14),
        Color::White => xterm(15),
    };
    ((r as u32) << 16) | ((g as u32) << 8) | b as u32
}

/// One xterm-256 entry as RGB: the 16 named colours, the 6x6x6 cube, 24 greys.
fn xterm(index: u8) -> (u8, u8, u8) {
    const NAMED: [(u8, u8, u8); 16] = [
        (0, 0, 0),
        (128, 0, 0),
        (0, 128, 0),
        (128, 128, 0),
        (0, 0, 128),
        (128, 0, 128),
        (0, 128, 128),
        (192, 192, 192),
        (128, 128, 128),
        (255, 0, 0),
        (0, 255, 0),
        (255, 255, 0),
        (0, 0, 255),
        (255, 0, 255),
        (0, 255, 255),
        (255, 255, 255),
    ];
    match index {
        0..=15 => NAMED[index as usize],
        16..=231 => {
            let i = index - 16;
            let step = |v: u8| if v == 0 { 0 } else { 55 + 40 * v };
            (step(i / 36), step((i % 36) / 6), step(i % 6))
        }
        _ => {
            let grey = 8 + 10 * (index - 232);
            (grey, grey, grey)
        }
    }
}

/// Standard padded base64, so the engine keeps its three dependencies.
fn base64(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let trio = [
            chunk[0],
            *chunk.get(1).unwrap_or(&0),
            *chunk.get(2).unwrap_or(&0),
        ];
        let n = ((trio[0] as u32) << 16) | ((trio[1] as u32) << 8) | trio[2] as u32;
        out.push(ALPHABET[(n >> 18) as usize & 63] as char);
        out.push(ALPHABET[(n >> 12) as usize & 63] as char);
        out.push(if chunk.len() > 1 {
            ALPHABET[(n >> 6) as usize & 63] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            ALPHABET[n as usize & 63] as char
        } else {
            '='
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_matches_the_standard_padding() {
        assert_eq!(base64(b""), "");
        assert_eq!(base64(b"f"), "Zg==");
        assert_eq!(base64(b"fo"), "Zm8=");
        assert_eq!(base64(b"foo"), "Zm9v");
        assert_eq!(base64(b"foobar"), "Zm9vYmFy");
    }

    #[test]
    fn the_cube_and_greys_land_where_xterm_puts_them() {
        assert_eq!(xterm(16), (0, 0, 0));
        assert_eq!(xterm(231), (255, 255, 255));
        assert_eq!(xterm(232), (8, 8, 8));
        assert_eq!(xterm(255), (238, 238, 238));
    }

    #[test]
    fn reset_is_the_hosts_own_colour_and_rgb_is_packed() {
        assert_eq!(word(Color::Reset), DEFAULT_COLOR);
        assert_eq!(word(Color::Rgb(0xff, 0x88, 0x00)), 0x00ff_8800);
    }
}
