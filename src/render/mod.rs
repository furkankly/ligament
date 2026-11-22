//! Geometry to pixels, in the two shapes a host can take.
//!
//! rataflow separates path computation (world-space `f64` geometry) from path
//! rendering (cells in a buffer), and this module sits on the second layer: it
//! rasterizes a laid-out [`Flow`] into a [`Buffer`] and hands the result to an
//! emitter: text rows, packed cells, or SVG drawn on the cell grid. [`svg`]
//! projects cells rather than geometry because the desktop host reports the
//! pointer in cells; an SVG drawn from `Path::points` and node rects would be
//! a sibling of this module, and would need the pointer in pixels first.

pub mod cells;
pub mod outline;
pub mod runs;
pub mod svg;
pub mod text;

use crate::graph::Flow;
use crate::graph::Look;
use rataflow::{FitViewOptions, Viewport};
use ratatui::{
    buffer::Buffer,
    layout::Rect,
    style::{Color, Modifier, Style},
    widgets::Widget,
};

/// Cells of slack between the ink and the edge of the drawing.
const MARGIN: f64 = 1.0;

/// Room to draw into before cropping, as a multiple of the node bounds.
///
/// Edges route outside the box the nodes occupy — a back edge swings wide
/// around the ranks it skips — so node bounds are a lower bound on the drawing,
/// not the drawing. Rather than ask the edge layer where it went, give it far
/// more room than it can need and crop to whatever it inked.
const SLACK: f64 = 1.0;

/// Painted canvas kept around the ink, so a drawing reads as a panel rather
/// than as glyphs floating on whatever is behind it.
const GUTTER: u16 = 1;

/// Rows a detail strip takes under the graph.
///
/// A rule, a title, and two lines of detail. Fixed rather than sized to its
/// content so the frame keeps one height: a host repaints a same-sized frame in
/// place and redraws only when it changes shape, and a strip that grew and
/// shrank with the selection would force a redraw on every click.
pub const STRIP_ROWS: u16 = 4;

/// The grey of a hint in the bar: what to press where nothing is yet. rataflow's
/// own grey for a line all but vanishes on the bar, 1.5 to 1 on the dark and 2.1
/// on the light; this is 4.3 and 3.9.
const HINT: Color = Color::Indexed(244);

/// What a strip says: the selected node, and the long form behind its label.
pub struct Strip<'a> {
    pub title: &'a str,
    pub detail: Option<&'a str>,
    /// Ends the last row when `detail` does not fit, and says what to do about it.
    pub cut: &'a str,
}

/// A rasterized graph: the buffer, and the part of it worth showing.
pub struct Drawing {
    pub buffer: Buffer,
    pub area: Rect,
}

/// Draws the graph at 1:1 to fit `columns` if it can: as written, and, when
/// that is wider, the other way round, keeping the narrower. Returns the
/// flow it drew, which the emitters need for the palette.
///
/// Turned because a model writes `LR` for loops and pipelines whose ranks and
/// back edges then run across: on 29 graphs a model drew unasked, nine were
/// over 120 columns, all `LR`, and each was far narrower `TB` (207 to 83, 164
/// to 71, 157 to 51 columns). The graph keeps the direction it was written
/// in; only this drawing of it is turned, and only when it would not fit.
pub fn natural_within(
    graph: &crate::Graph,
    look: &Look,
    columns: Option<u16>,
) -> Result<(Flow, Drawing), crate::Error> {
    natural_with_direction(graph, look, columns).map(|(flow, drawing, _)| (flow, drawing))
}

/// [`natural_within`], and which way the drawing it kept runs, for a canvas that
/// goes on placing nodes in it.
pub fn natural_with_direction(
    graph: &crate::Graph,
    look: &Look,
    columns: Option<u16>,
) -> Result<(Flow, Drawing, crate::graph::Direction), crate::Error> {
    let draw = |graph: &crate::Graph| -> Result<Option<(Flow, Drawing)>, crate::Error> {
        let mut flow = graph.to_flow(look)?;
        Ok(natural(&mut flow, look).map(|drawing| (flow, drawing)))
    };
    let drawn = draw(graph)?.ok_or_else(|| crate::Error::Parse("the graph drew nothing".into()))?;
    if columns.is_none_or(|c| drawn.1.area.width <= c) {
        return Ok((drawn.0, drawn.1, graph.direction));
    }
    let turned = crate::Graph {
        direction: graph.direction.turned(),
        ..graph.clone()
    };
    Ok(match draw(&turned)? {
        Some(other) if other.1.area.width < drawn.1.area.width => {
            (other.0, other.1, turned.direction)
        }
        _ => (drawn.0, drawn.1, graph.direction),
    })
}

/// Draws at 1:1 and crops to the ink, for a graph with no fixed room to fill.
///
/// Deliberately not `fit_view`: fitting scales to the canvas, and any zoom below
/// 1.0 shrinks node bodies until their own text is clipped. A drawing bound for
/// a transcript has no canvas to fit — it comes out at its natural size, and the
/// caller decides whether that is too wide for the room it has.
pub fn natural(flow: &mut Flow, look: &Look) -> Option<Drawing> {
    let (mut buffer, whole, ink) = inked(flow)?;
    // A panel wants a cell of air around the ink; without one the fill ends
    // flush against the node borders and reads as a clipped box.
    let gutter = if look.panel { GUTTER + 1 } else { GUTTER };
    let area = grow(ink, whole, gutter);
    if look.panel {
        // Only where nothing has decided already. A node body is painted
        // `surface`, a shade off the canvas, and filling over it would flatten
        // the one depth cue the drawing has. So this fills the gaps the
        // terminal would otherwise show through — the gutter, the space
        // between boxes, the cells the edges run across.
        let canvas = flow.theme.palette().canvas_bg;
        for y in area.y..area.y + area.height {
            for x in area.x..area.x + area.width {
                if let Some(cell) = buffer.cell_mut((x, y))
                    && cell.bg == Color::Reset
                {
                    cell.set_bg(canvas);
                }
            }
        }
    }
    Some(Drawing { buffer, area })
}

/// Draws the flow, then rounds the corners of every dashed border.
///
/// A dashed border comes with square corners, the box-drawing set having no
/// dashed arc, and a node beside it has round ones. So the four corner cells
/// are drawn round after the fact, as a dotted edge's turns are: only where
/// the square corner still stands, which an edge joined to it or a node
/// drawn over it has replaced.
fn draw(flow: &mut Flow, area: Rect, buffer: &mut Buffer) {
    (&mut *flow).render(area, buffer);
    let dashed: Vec<String> = flow
        .nodes()
        .filter(|n| {
            !n.hidden && n.content.border_type == ratatui::widgets::BorderType::LightTripleDashed
        })
        .map(|n| n.id.clone())
        .collect();
    for id in dashed {
        let Some((left, top, right, bottom)) = flow.node_terminal_rect(&id) else {
            continue;
        };
        let corners = [
            (left, top, "┌", "╭"),
            (right - 1, top, "┐", "╮"),
            (left, bottom - 1, "└", "╰"),
            (right - 1, bottom - 1, "┘", "╯"),
        ];
        for (x, y, square, round) in corners {
            let (Ok(x), Ok(y)) = (u16::try_from(x), u16::try_from(y)) else {
                continue;
            };
            if let Some(cell) = buffer.cell_mut((x, y)).filter(|c| c.symbol() == square) {
                cell.set_symbol(round);
            }
        }
    }
}

/// The glyphs of one row, each with the column it starts in.
///
/// A character drawn two cells wide holds one cell of the buffer and leaves
/// the next blank, so a row read cell by cell says it with a space after it
/// and comes out a cell too long for each. Every emitter that writes text
/// reads a row here.
pub(crate) fn glyphs(
    drawing: &Drawing,
    y: u16,
) -> impl Iterator<Item = (u16, &ratatui::buffer::Cell)> {
    let area = drawing.area;
    let mut covered = 0;
    (area.x..area.x + area.width).filter_map(move |x| {
        let cell = drawing.buffer.cell((x, y))?;
        if covered > 0 {
            covered -= 1;
            return None;
        }
        covered = crate::graph::columns(cell.symbol()).saturating_sub(1);
        Some((x, cell))
    })
}

/// Draws at 1:1 into room enough for anything the edges do, and finds the ink:
/// the buffer, the room, and the cells inked, or `None` when nothing drew.
fn inked(flow: &mut Flow) -> Option<(Buffer, Rect, Rect)> {
    let (min_x, min_y, max_x, max_y) = bounds(flow)?;
    let (graph_w, graph_h) = (max_x - min_x, max_y - min_y);
    // Room for the slack, the margin, and a frame's gutter if one is coming,
    // and across, for a label set beside a line at the graph's edge.
    let label = flow
        .edges()
        .iter()
        .filter_map(|e| e.label.as_deref())
        .flat_map(str::lines)
        .map(crate::graph::columns)
        .max()
        .unwrap_or(0) as f64;
    let (pad_x, pad_y) = (
        graph_w * SLACK + MARGIN + 2.0 + label,
        graph_h * SLACK + MARGIN + 2.0,
    );
    let width = (graph_w + pad_x * 2.0).ceil() as u16;
    let height = (graph_h + pad_y * 2.0).ceil() as u16;

    flow.viewport = Viewport::new(pad_x - min_x, pad_y - min_y, 1.0);
    crate::route::refresh(flow);
    let whole = Rect::new(0, 0, width.max(1), height.max(1));
    let mut buffer = Buffer::empty(whole);
    draw(flow, whole, &mut buffer);

    let ink = ink_bounds(&buffer, whole)?;
    Some((buffer, whole, ink))
}

/// Draws into a fixed region with a strip beneath describing the selection.
///
/// The strip is where `detail` becomes visible. A node's label has to stay
/// short — a box is eighteen characters wide — so everything that does not fit
/// in one lives in `detail`, and this is the one place a person reads it.
pub fn in_area_with_strip(
    flow: &mut Flow,
    columns: u16,
    rows: u16,
    strip: Option<Strip<'_>>,
    marked: &[String],
) -> Drawing {
    let columns = columns.max(1);
    let rows = rows.max(1);
    let area = Rect::new(0, 0, columns, rows);
    let graph_rows = rows.saturating_sub(STRIP_ROWS).max(1);
    let palette = flow.theme.palette();

    let mut buffer = Buffer::empty(area);
    crate::route::refresh(flow);
    draw(flow, Rect::new(0, 0, columns, graph_rows), &mut buffer);
    mark_details(&mut buffer, flow, marked, columns, graph_rows);
    ground(&mut buffer, flow, columns, graph_rows);

    if rows > graph_rows {
        // A bar under the canvas, a shade off it, so what it says reads as about
        // the graph and not as part of it.
        let bar = Style::default().bg(palette.surface);
        for row in graph_rows..rows {
            buffer.set_string(0, row, " ".repeat(columns as usize), bar);
        }
        match strip {
            // A pane two rows high has the bar and no row for words under it.
            Some(_) if graph_rows + 1 >= rows => {}
            Some(Strip { title, detail, cut }) => {
                // The name on the accent, as a selected node's border is: the
                // same thing said twice, once on the graph and once here.
                let chip = Style::default()
                    .bg(palette.accent)
                    .fg(palette.canvas_bg)
                    .add_modifier(Modifier::BOLD);
                buffer.set_stringn(
                    1,
                    graph_rows + 1,
                    format!(" {title} "),
                    (columns as usize).saturating_sub(2),
                    chip,
                );
                let body = detail.unwrap_or("no detail — d to edit");
                let text = bar.fg(if detail.is_some() { palette.text } else { HINT });
                let room_across = (columns as usize).saturating_sub(2).max(1);
                let wrapped = crate::graph::wrap(body, room_across);
                let lines: Vec<&str> = wrapped.lines().collect();
                let room = (rows - graph_rows).saturating_sub(2) as usize;
                for (i, line) in lines.iter().take(room).enumerate() {
                    let row = graph_rows + 2 + i as u16;
                    if i + 1 == room && lines.len() > room {
                        let keep = room_across.saturating_sub(crate::graph::columns(cut));
                        let mut across = 0;
                        let line: String = line
                            .chars()
                            .take_while(|c| {
                                across += crate::graph::columns(c.encode_utf8(&mut [0; 4]));
                                across <= keep
                            })
                            .collect();
                        let line = format!("{}{cut}", line.trim_end());
                        buffer.set_stringn(1, row, line, room_across, text);
                    } else {
                        buffer.set_stringn(1, row, line, room_across, text);
                    }
                }
            }
            None if graph_rows + 1 >= rows => {}
            None => {
                buffer.set_stringn(
                    1,
                    graph_rows + 1,
                    "click a node for its detail",
                    (columns as usize).saturating_sub(2),
                    bar.fg(HINT),
                );
            }
        }
    }

    Drawing { buffer, area }
}

/// Cells between the dots of a canvas's ground, across and down: a square to
/// the eye, a cell being about twice as tall as it is wide.
const GROUND_GAP: (i32, i32) = (4, 2);

/// Gives a canvas a ground of its own: its background, and a grid of dots that
/// moves with the graph.
///
/// The background makes a pane's canvas one surface, a shade under the nodes on
/// it, where the host's own is a shade over them. The dots are what says a
/// thing can be moved here: they stay with the nodes as the view pans, so a pan
/// reads as movement and not as a redraw. Only where nothing is drawn, so no
/// line or label is covered.
fn ground(buffer: &mut Buffer, flow: &Flow, columns: u16, rows: u16) {
    let palette = flow.theme.palette();
    // Under the lines, or the ground reads before the graph on it. On the dark
    // palette rataflow's `subtle` is brighter than the grey its lines are in,
    // so the dots take a grey between that one and the background.
    let is_dark = palette.subtle == rataflow::Theme::Dark.palette().subtle;
    let faint = if is_dark {
        Color::Indexed(235)
    } else {
        palette.subtle
    };
    let dot = Style::default().fg(faint).bg(palette.canvas_bg);
    let (across, down) = GROUND_GAP;
    let (pan_x, pan_y) = (
        flow.viewport.x.floor() as i32,
        flow.viewport.y.floor() as i32,
    );
    for y in 0..rows {
        for x in 0..columns {
            let Some(cell) = buffer.cell_mut((x, y)) else {
                continue;
            };
            if cell.bg == Color::Reset {
                cell.set_bg(palette.canvas_bg);
            }
            let on_grid = (i32::from(x) - pan_x).rem_euclid(across) == 0
                && (i32::from(y) - pan_y).rem_euclid(down) == 0;
            if on_grid && cell.symbol() == " " && cell.bg == palette.canvas_bg {
                cell.set_symbol("·").set_style(dot);
            }
        }
    }
}

/// Writes a few words at the right of the bar's first row, above the name: what
/// is true of the whole canvas and not of the selection.
pub fn bar_note(drawing: &mut Drawing, flow: &Flow, words: &str, colour: impl Fn(f64) -> Color) {
    let area = drawing.area;
    let Some(row) = area.height.checked_sub(STRIP_ROWS).filter(|row| *row > 0) else {
        return;
    };
    let width = crate::graph::columns(words) as u16;
    let Some(left) = area.width.checked_sub(width + 1) else {
        return;
    };
    let ground = Style::default().bg(flow.theme.palette().surface);
    let last = f64::from(width.saturating_sub(1).max(1));
    for (i, letter) in words.chars().enumerate() {
        let style = ground.fg(colour(i as f64 / last));
        drawing
            .buffer
            .set_string(left + i as u16, row, letter.to_string(), style);
    }
}

/// Says on its border that a node has a detail behind it, so that a person can
/// see which do without selecting each. On the border rather than in the title,
/// so the box keeps its size and nothing moves when one is added.
fn mark_details(buffer: &mut Buffer, flow: &Flow, marked: &[String], columns: u16, rows: u16) {
    let muted = Style::default().fg(flow.theme.palette().muted);
    let viewport = flow.viewport;
    for id in marked {
        let Some(node) = flow.node_bounds(id) else {
            continue;
        };
        let right = (node.x() + node.width()) * viewport.zoom + viewport.x;
        let bottom = (node.y() + node.height()) * viewport.zoom + viewport.y;
        // The cell before the corner: the middle of a side may hold a handle.
        let (x, y) = (right.round() - 2.0, bottom.round() - 1.0);
        if x >= 0.0 && y >= 0.0 && x < f64::from(columns) && y < f64::from(rows) {
            buffer.set_string(x as u16, y as u16, "…", muted);
        }
    }
}

/// A box over the middle of a drawing, its title on the top border and its inside
/// empty: where it is, by its left column and top row.
fn panel(buffer: &mut Buffer, flow: &Flow, title: &str, width: u16, height: u16) -> (u16, u16) {
    let palette = flow.theme.palette();
    let area = *buffer.area();
    let left = (area.width - width) / 2;
    let top = (area.height - height) / 2;
    let line = Style::default().bg(palette.surface).fg(palette.accent);
    for row in top..top + height {
        let (start, fill, end) = match row {
            _ if row == top => ('╭', '─', '╮'),
            _ if row == top + height - 1 => ('╰', '─', '╯'),
            _ => ('│', ' ', '│'),
        };
        let middle: String = std::iter::repeat_n(fill, width.saturating_sub(2) as usize).collect();
        buffer.set_string(left, row, format!("{start}{middle}{end}"), line);
    }
    let chip = Style::default()
        .bg(palette.accent)
        .fg(palette.canvas_bg)
        .add_modifier(Modifier::BOLD);
    buffer.set_stringn(left + 2, top, title, width.saturating_sub(4) as usize, chip);
    (left, top)
}

/// Covers the middle of a drawing with a box of text, wrapped to fit: the way to
/// read what the strip's two rows cut short. Past the box's room the end stays,
/// since that is where the caret is.
pub fn text_box(drawing: &mut Drawing, flow: &Flow, title: &str, text: &str) {
    /// Wide enough to read a sentence at a time and narrow enough to read at all.
    const MOST_COLUMNS: u16 = 60;
    let area = drawing.area;
    let width = (MOST_COLUMNS + 4).min(area.width);
    let room = width.saturating_sub(4) as usize;
    let wrapped = crate::graph::wrap(text, room.max(1));
    let lines: Vec<&str> = wrapped.lines().collect();
    let height = (lines.len().max(1) as u16 + 2).min(area.height);
    let (left, top) = panel(&mut drawing.buffer, flow, title, width, height);
    let shown = height.saturating_sub(2) as usize;
    let style = Style::default()
        .bg(flow.theme.palette().surface)
        .fg(flow.theme.palette().text);
    let skipped = lines.len().saturating_sub(shown);
    for (i, line) in lines.iter().skip(skipped).enumerate() {
        drawing
            .buffer
            .set_stringn(left + 2, top + 1 + i as u16, line, room, style);
    }
}

/// Covers the middle of a drawing with a box listing `keys`, each a key and what
/// it does. Past the box's room, the last rows and the ends of lines are cut.
///
/// Drawn into the buffer, so every surface shows the same box, whichever way it
/// draws a frame.
pub fn keymap(drawing: &mut Drawing, flow: &Flow, keys: &[(&str, &str)]) {
    const TITLE: &str = " keys · any key closes ";
    let palette = flow.theme.palette();
    let area = drawing.area;
    let buffer = &mut drawing.buffer;
    let widest = |of: fn(&(&str, &str)) -> usize| keys.iter().map(of).max().unwrap_or(0);
    let key_width = widest(|(key, _)| key.chars().count());
    let does_width = widest(|(_, does)| does.chars().count());
    // A border and a space on each side, and two spaces between the columns.
    let inside = (key_width + 2 + does_width).max(TITLE.chars().count());
    let width = ((inside + 4) as u16).min(area.width);
    let height = (keys.len() as u16 + 2).min(area.height);
    let (left, top) = panel(buffer, flow, TITLE, width, height);
    let room = width.saturating_sub(4) as usize;

    let ground = Style::default().bg(palette.surface);
    for (i, (key, does)) in keys
        .iter()
        .take(height.saturating_sub(2) as usize)
        .enumerate()
    {
        let row = top + 1 + i as u16;
        let key_style = ground.fg(palette.accent);
        buffer.set_stringn(left + 2, row, key, room, key_style);
        let at = key_width + 2;
        if at < room {
            let text = ground.fg(palette.text);
            buffer.set_stringn(left + 2 + at as u16, row, does, room - at, text);
        }
    }
}

/// Draws into a fixed region, for a canvas whose size the host decides.
///
/// Here the viewport is the graph's own: a pane has a width and a height, and
/// panning and zooming inside it are the person's business, not the renderer's.
pub fn in_area(flow: &mut Flow, columns: u16, rows: u16) -> Drawing {
    let area = Rect::new(0, 0, columns.max(1), rows.max(1));
    let mut buffer = Buffer::empty(area);
    crate::route::refresh(flow);
    draw(flow, area, &mut buffer);
    Drawing { buffer, area }
}

/// Asks for the graph to be centred at 1:1, at the next render.
///
/// Deferred rather than computed here, which is rataflow's own mechanism: a fit
/// requested now is applied at render time *after* `set_canvas_area`, so it uses
/// the canvas it will actually be drawn in, and it re-applies until that size
/// stops changing. Centring by hand would use whatever size the caller guessed,
/// and a host can only guess until its pane has drawn once.
///
/// Zoom is pinned to 1.0 at both ends, which turns a fit into a centring: a
/// graph smaller than the canvas is not magnified, and a larger one is not
/// shrunk until its labels clip. What does not fit is panned to, not scaled.
///
/// What is centred is the ink, not the nodes: an edge routed around the
/// outermost node draws past the nodes' box, and centring the box alone leaves
/// the spare cell of an odd pane wherever the rounding puts it, cutting that
/// edge off when it lands on the other side.
pub fn center(flow: &mut Flow) {
    let mut options = FitViewOptions::default()
        .with_min_zoom(1.0)
        .with_max_zoom(1.0);
    if let Some((_, _, ink)) = inked(flow) {
        // Drawn at 1:1, so a cell is a world unit, offset by the pan.
        let vp = flow.viewport;
        options = options.with_bounds(rataflow::Rect::from_coords(
            ink.x as f64 - vp.x,
            ink.y as f64 - vp.y,
            ink.width as f64,
            ink.height as f64,
        ));
    }
    flow.request_fit_view_with_options(options);
}

/// The world-space box the nodes occupy, or `None` for an empty graph.
fn bounds(flow: &Flow) -> Option<(f64, f64, f64, f64)> {
    let mut seen = false;
    let b = flow.nodes().fold(
        (f64::MAX, f64::MAX, f64::MIN, f64::MIN),
        |(lx, ty, rx, by), node| {
            seen = true;
            let (w, h) = (node.dimensions().width, node.dimensions().height);
            (
                lx.min(node.position.x),
                ty.min(node.position.y),
                rx.max(node.position.x + w),
                by.max(node.position.y + h),
            )
        },
    );
    seen.then_some(b)
}

/// The smallest rect holding every inked cell, or `None` when nothing drew.
fn ink_bounds(buffer: &Buffer, area: Rect) -> Option<Rect> {
    let (mut left, mut top, mut right, mut bottom) = (u16::MAX, u16::MAX, 0u16, 0u16);
    for y in 0..area.height {
        for x in 0..area.width {
            let is_ink = buffer
                .cell((x, y))
                .is_some_and(|c| !c.symbol().trim().is_empty());
            if is_ink {
                left = left.min(x);
                top = top.min(y);
                right = right.max(x);
                bottom = bottom.max(y);
            }
        }
    }
    (left != u16::MAX).then(|| Rect::new(left, top, right - left + 1, bottom - top + 1))
}

/// `rect` widened by `gutter` on every side, kept inside `bounds`.
fn grow(rect: Rect, bounds: Rect, gutter: u16) -> Rect {
    let x = rect.x.saturating_sub(gutter);
    let y = rect.y.saturating_sub(gutter);
    Rect::new(
        x,
        y,
        (rect.width + (rect.x - x) + gutter).min(bounds.width - x),
        (rect.height + (rect.y - y) + gutter).min(bounds.height - y),
    )
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_keymap_covers_the_graph_and_lists_what_it_is_given() {
        let graph = crate::read("flowchart LR\n parse --> ship\n")
            .unwrap()
            .graph;
        let mut flow = graph.to_flow(&Look::default()).unwrap();
        let mut drawing = in_area(&mut flow, 60, 20);
        keymap(
            &mut drawing,
            &flow,
            &[("u / U", "undo / redo"), ("q", "close")],
        );
        let drawn = text::emit(&drawing);
        assert!(drawn.contains("keys · any key closes"), "{drawn}");
        assert!(drawn.contains("u / U  undo / redo"), "{drawn}");
        assert!(drawn.contains("q      close"), "{drawn}");
    }

    /// The row of the frame's text holding `word`.
    fn row_with<'a>(drawn: &'a str, word: &str) -> &'a str {
        drawn.lines().find(|l| l.contains(word)).unwrap_or("")
    }

    #[test]
    fn a_node_with_a_detail_says_so_on_its_border_and_no_other_does() {
        let graph = crate::read("flowchart LR\n parse --> ship\n")
            .unwrap()
            .graph;
        let mut flow = graph.to_flow(&Look::default()).unwrap();
        center(&mut flow);
        let marked = ["parse".to_string()];
        let drawing = in_area_with_strip(&mut flow, 60, 20, None, &marked);
        let drawn = text::emit(&drawing);
        let bottoms: Vec<&str> = drawn.lines().filter(|l| l.contains('╰')).collect();
        assert_eq!(bottoms.len(), 1, "{drawn}");
        assert_eq!(bottoms[0].matches('…').count(), 1, "{drawn}");
        let (at, _) = bottoms[0].split_once('…').unwrap();
        assert!(
            at.contains('╰') && !at.contains('╯'),
            "on parse, the first: {drawn}"
        );
    }

    #[test]
    fn a_detail_too_long_for_the_strip_says_how_to_read_the_rest() {
        let graph = crate::read("flowchart LR\n parse --> ship\n")
            .unwrap()
            .graph;
        let mut flow = graph.to_flow(&Look::default()).unwrap();
        let long = "word ".repeat(60);
        let strip = Strip {
            title: "parse",
            detail: Some(&long),
            cut: "… d for the rest",
        };
        let drawn = text::emit(&in_area_with_strip(&mut flow, 40, 20, Some(strip), &[]));
        assert!(drawn.contains("… d for the rest"), "{drawn}");

        let strip = Strip {
            title: "parse",
            detail: Some("short"),
            cut: "… d for the rest",
        };
        let drawn = text::emit(&in_area_with_strip(&mut flow, 40, 20, Some(strip), &[]));
        assert!(!drawn.contains("for the rest"), "{drawn}");
        assert_eq!(row_with(&drawn, "short").trim(), "short");
    }

    #[test]
    fn a_node_with_no_detail_says_how_to_give_it_one() {
        let graph = crate::read("flowchart LR\n parse --> ship\n")
            .unwrap()
            .graph;
        let mut flow = graph.to_flow(&Look::default()).unwrap();
        let strip = Strip {
            title: "parse",
            detail: None,
            cut: "",
        };
        let drawn = text::emit(&in_area_with_strip(&mut flow, 40, 20, Some(strip), &[]));
        assert!(drawn.contains("no detail — d to edit"), "{drawn}");
    }

    #[test]
    fn a_box_of_text_shows_it_all_and_its_end_when_it_cannot() {
        let graph = crate::read("flowchart LR\n parse --> ship\n")
            .unwrap()
            .graph;
        let mut flow = graph.to_flow(&Look::default()).unwrap();
        let long = (0..40)
            .map(|i| format!("w{i}"))
            .collect::<Vec<_>>()
            .join(" ");

        let mut drawing = in_area(&mut flow, 60, 30);
        text_box(&mut drawing, &flow, " detail of parse ", &long);
        let drawn = text::emit(&drawing);
        assert!(drawn.contains("w0 ") && drawn.contains("w39"), "{drawn}");

        // No room for it all: the end stays, where the caret is.
        let mut drawing = in_area(&mut flow, 20, 5);
        text_box(&mut drawing, &flow, " detail of parse ", &long);
        let drawn = text::emit(&drawing);
        assert!(drawn.contains("w39"), "{drawn}");

        for (columns, rows) in [(1, 1), (3, 2), (5, 40)] {
            let mut drawing = in_area(&mut flow, columns, rows);
            text_box(&mut drawing, &flow, " detail of parse ", &long);
            text_box(&mut drawing, &flow, " detail of parse ", "");
        }
    }

    /// The smallest pane a host can leave: what does not fit is cut, and nothing
    /// is drawn outside the frame.
    #[test]
    fn a_keymap_in_a_tiny_frame_stays_inside_it() {
        let graph = crate::read("flowchart LR\n parse --> ship\n")
            .unwrap()
            .graph;
        let mut flow = graph.to_flow(&Look::default()).unwrap();
        let long = "does something with far more words than this frame has room for";
        for (columns, rows) in [(1, 1), (3, 2), (20, 4), (5, 40)] {
            let mut drawing = in_area(&mut flow, columns, rows);
            keymap(
                &mut drawing,
                &flow,
                &[("a key", long), ("b", "c"), ("d", "e")],
            );
            assert_eq!(drawing.buffer.area, drawing.area);
        }
    }

    use super::*;

    /// A chain written across: far wider than it is tall.
    const ACROSS: &str = "flowchart LR\n a[first step] --> b[second step] --> c[third step] --> d[fourth step] --> e[fifth step]";

    #[test]
    fn a_drawing_that_fits_is_drawn_as_written() {
        let graph = crate::read(ACROSS).unwrap().graph;
        let look = Look::default();
        let (_, as_written) = natural_within(&graph, &look, None).unwrap();
        let (_, roomy) = natural_within(&graph, &look, Some(500)).unwrap();
        assert_eq!(roomy.area, as_written.area);
    }

    /// A canvas places new nodes in the drawing it was given, so it is told which
    /// way that runs: not the way the graph was written, once it is turned.
    #[test]
    fn the_direction_said_is_the_one_drawn() {
        use crate::graph::Direction;
        let graph = crate::read(ACROSS).unwrap().graph;
        let look = Look::default();
        let (.., roomy) = natural_with_direction(&graph, &look, Some(500)).unwrap();
        assert_eq!(roomy, Direction::LeftToRight);
        let (.., fitted) = natural_with_direction(&graph, &look, Some(40)).unwrap();
        assert_eq!(fitted, Direction::TopToBottom);
    }

    /// Too wide for its room, a graph is drawn the other way round, and the
    /// graph itself keeps the way it was written.
    #[test]
    fn a_drawing_too_wide_is_turned_and_the_graph_is_not() {
        let graph = crate::read(ACROSS).unwrap().graph;
        let look = Look::default();
        let (_, as_written) = natural_within(&graph, &look, None).unwrap();
        let (_, fitted) = natural_within(&graph, &look, Some(40)).unwrap();
        assert!(
            fitted.area.width < as_written.area.width,
            "{} is not narrower than {}",
            fitted.area.width,
            as_written.area.width
        );
        assert!(
            fitted.area.height > as_written.area.height,
            "it runs down now"
        );
        assert_eq!(graph.direction, crate::Direction::LeftToRight);
    }

    /// Centred in a pane exactly its size, a drawing loses nothing, though
    /// some of its edges run past the box its nodes occupy.
    #[test]
    fn a_centred_drawing_its_pane_fits_is_whole() {
        let graph = crate::read(
            "flowchart TB\n app[app servers] ==> pool[connection pooler]\n \
             pool ==>|writes + reads| primary[(primary)]\n pool -.->|reads| r1[(replica 1)]\n \
             pool -.->|reads| r2[(replica 2)]\n primary -->|WAL stream| r1\n \
             primary -->|WAL stream| r2\n mgr{failover manager} --- primary\n mgr --- r1\n \
             mgr --- r2\n mgr -->|reroute on failover| pool\n dcs[(consensus store)] --- mgr\n",
        )
        .unwrap()
        .graph;
        let look = Look::default();
        let (_, _, ink) = inked(&mut graph.to_flow(&look).unwrap()).unwrap();

        let mut flow = graph.to_flow(&look).unwrap();
        center(&mut flow);
        let drawn = in_area(&mut flow, ink.width, ink.height);
        let on_pane = ink_bounds(&drawn.buffer, drawn.area).unwrap();
        assert_eq!((on_pane.width, on_pane.height), (ink.width, ink.height));
    }
}
