//! Edges that go around the nodes they do not join.
//!
//! rataflow asks an edge for its path knowing only its own two nodes, so a
//! stepped edge between ranks two apart runs straight through whatever sits
//! between them. Going around needs every node's box, which only the app has.
//! So the app routes: [`refresh`] searches a path for every edge on the cell
//! grid, around every node, and leaves it on the edge before each drawing.
//!
//! A route is a function of the nodes alone — their boxes, and the sides their
//! handles are on, which is how React Flow's layouts say which way a graph
//! runs — and of no history. The same places give the same routes, so a node
//! dragged away and back leaves every edge as it was. An edge keeps its route only for
//! the two boxes it was searched between, and draws its plain floating path
//! for any others, which is what a drag in flight shows until the next frame.
//!
//! The search is A* over cells, where a turn costs more than a step, running
//! beside a node costs a little, and running along another edge costs a lot.
//! Edges are routed shortest first, so a long edge goes around the short ones
//! rather than the other way. Labels are placed afterwards, on their own path
//! or beside it, where they cover no node and no other label.

use std::cmp::Reverse;
use std::collections::hash_map::DefaultHasher;
use std::collections::{BinaryHeap, HashMap, HashSet};
use std::hash::{Hash, Hasher};

use rataflow::{
    Dimensions, EdgeContent, EdgePathContext, EdgeRenderContext, EdgeStyle, FloatingAttachment,
    FloatingEdge, FloatingRoute, HandlePosition, Path, Position, Rect,
};
use ratatui::buffer::Buffer;

use crate::graph::Flow;

/// What a cell costs to cross, in units where a step is [`STEP`]. Each weight
/// was tuned against eight corpus graphs; `docs/DECISIONS.md` has the sweep.
///
/// A turn is worth three steps: enough that a route takes a detour of a
/// couple of cells to stay straight, not so much that it swings wide around
/// the graph to save one elbow. Running along another edge is the one thing
/// worth a long way round, since two lines in one cell are one line.
const STEP: u32 = 2;
const TURN: u32 = 6;
const BESIDE_NODE: u32 = 1;
const ALONG_EDGE: u32 = 8;
const ACROSS_EDGE: u32 = 2;
/// Crossing the cell where another edge leaves a node or arrives, its stem
/// or its arrowhead: a line through an arrowhead hides which way it points.
const ACROSS_END: u32 = 16;

/// What leaving or arriving by a side other than the node's handle costs.
///
/// The handle's side is where the layout put the flow — the bottom of a node
/// in a graph running down — and a route keeps to it unless the other way
/// round is three turns longer, as a back edge in a state machine is.
const OFF_SIDE: u32 = 3 * TURN;

/// What each cell an end sits from its ideal place costs.
const MOVED_OVER: u32 = 1;

/// What a label beside its line rather than on it costs, in cells from the
/// middle of the route.
const ASIDE: usize = 3;

/// What a label costs for each cell of another edge's line it covers, in
/// cells from the middle of the route.
const CUTS_A_LINE: usize = 20;
/// What a label costs for each node or other label it covers, when no place
/// is left that covers none: far past anything else, so it is the last thing
/// given up.
const COVERS_A_NODE_OR_LABEL: usize = 10_000;
/// What a label costs for each cell of another edge's line against its ends
/// or beside its gap, where the two read as one, in the same cells.
const TOUCHES_A_LINE: usize = 8;

/// Cells of room around the nodes a route may use to go around the outside.
const ROOM: i32 = 3;

/// An edge's line: a route around the nodes when [`refresh`] has found one
/// for where its nodes are, and otherwise a stepped line between its nodes,
/// landing where the line toward the other node crosses each border.
///
/// Landing on the perimeter keeps edges from different directions apart where
/// they meet a node, and slides each end along the border as its node moves.
#[derive(Debug, Clone)]
pub struct Line {
    pub floating: FloatingEdge,
    /// Derived from the node places on every drawing, so it is not data.
    route: Option<Route>,
    /// Where the layout made room for the label, and the two boxes it was
    /// planned between: used while they stay where they were.
    planned: Option<Planned>,
}

#[derive(Debug, Clone)]
struct Route {
    /// The nodes and edges it was searched among.
    scene: u64,
    source: Rect,
    target: Rect,
    /// `None` when no way around was found.
    path: Option<Path>,
    /// Which of the label's rules found it a place: 0 the room the layout
    /// kept, 1 the placer's strictest, past that each asking less (`place`).
    #[cfg_attr(not(test), expect(dead_code, reason = "read by the corpus measure"))]
    label_step: usize,
}

/// Room a layout kept for an edge's label, valid between these two boxes.
#[derive(Debug, Clone)]
struct Planned {
    /// The middle of the room for the label, for an edge with one.
    at: Option<Position>,
    /// The layout's own points for the edge, the way it ran it.
    points: Vec<Position>,
    source: Rect,
    target: Rect,
}

/// Keeps, on each edge, where the layout made room for its label.
///
/// Room a layout kept is room for where it put the nodes. So it holds only
/// while the edge's two nodes stay where they are, and the router asks no
/// more of it than that: what is drawn is a function of where the nodes are
/// now, so a node moved away and back gets the same label in the same
/// place. An edge to a group keeps none: the layout runs it to a node
/// inside, standing in for the group.
pub fn keep_label_rooms(flow: &mut Flow, plan: impl Fn(&str) -> (Option<Position>, Vec<Position>)) {
    let groups: HashSet<String> = flow.nodes().filter_map(|n| n.parent_id.clone()).collect();
    let ends: HashMap<String, (Rect, Rect)> = flow
        .edges()
        .iter()
        .filter(|e| !groups.contains(&e.source) && !groups.contains(&e.target))
        .filter_map(|e| {
            Some((
                e.id.clone(),
                (flow.node_bounds(&e.source)?, flow.node_bounds(&e.target)?),
            ))
        })
        .collect();
    for (id, content) in flow.edges_content_mut() {
        let (at, points) = plan(id);
        content.planned = ends.get(id).map(|&(source, target)| Planned {
            at,
            points,
            source,
            target,
        });
    }
}

impl Line {
    pub fn new(style: Option<EdgeStyle>) -> Self {
        Self {
            floating: FloatingEdge {
                route: FloatingRoute::Step { stem_length: 1.0 },
                attachment: Some(FloatingAttachment::Perimeter),
                style,
                ..FloatingEdge::default()
            },
            route: None,
            planned: None,
        }
    }
}

impl Default for Line {
    fn default() -> Self {
        Self::new(None)
    }
}

impl EdgeContent for Line {
    fn compute_path(&self, ctx: &EdgePathContext) -> Path {
        match &self.route {
            Some(Route {
                source,
                target,
                path: Some(path),
                ..
            }) if *source == ctx.source_bounds && Some(*target) == ctx.target_bounds => {
                path.clone()
            }
            _ => self.floating.compute_path(ctx),
        }
    }

    fn render(&self, ctx: &EdgeRenderContext, buf: &mut Buffer) {
        self.floating.render(ctx, buf);
    }
}

/// Routes every edge around the nodes, unless nothing has moved since the last
/// time.
pub fn refresh(flow: &mut Flow) {
    let nodes: Vec<(String, Rect)> = flow
        .nodes()
        .filter(|n| !n.hidden)
        .filter_map(|n| flow.node_bounds(&n.id).map(|b| (n.id.clone(), b)))
        .collect();
    // What the layout planned for an edge, while its nodes are where it was
    // planned for.
    fn kept<'a>(flow: &Flow, e: &'a rataflow::Edge<Line>) -> Option<&'a Planned> {
        e.content.planned.as_ref().filter(|p| {
            Some(p.source) == flow.node_bounds(&e.source)
                && Some(p.target) == flow.node_bounds(&e.target)
        })
    }
    let edges: Vec<Wanted> = flow
        .edges()
        .iter()
        .filter(|e| !e.hidden)
        .filter_map(|e| {
            let is_loop = e.source == e.target;
            Some(Wanted {
                id: e.id.clone(),
                source: flow.node_bounds(&e.source)?,
                target: flow.node_bounds(&e.target)?,
                leave: flow.node(&e.source)?.source_position,
                land: flow.node(&e.target)?.target_position,
                label: e.label.clone(),
                is_loop,
                // A loop has one shape, so nothing the layout planned moves it.
                planned: kept(flow, e)
                    .filter(|_| !is_loop)
                    .and_then(|p| p.at.map(|at| (at.x.floor() as i32, at.y.floor() as i32))),
                pull: kept(flow, e)
                    .filter(|_| !is_loop)
                    .map(|p| p.points.iter().map(|q| (q.x, q.y)).collect())
                    .unwrap_or_default(),
            })
        })
        .collect();

    let scene = {
        let mut hasher = DefaultHasher::new();
        for (id, b) in &nodes {
            id.hash(&mut hasher);
            bits(b).hash(&mut hasher);
        }
        // A group renamed keeps its box but not the width of its name, which
        // edges keep clear of.
        for n in flow.nodes() {
            n.content.text.width().hash(&mut hasher);
        }
        for e in &edges {
            let sides = (outward(e.leave), outward(e.land));
            (&e.id, bits(&e.source), bits(&e.target), sides, &e.label).hash(&mut hasher);
            e.is_loop.hash(&mut hasher);
            e.planned.hash(&mut hasher);
            for (x, y) in &e.pull {
                (x.to_bits(), y.to_bits()).hash(&mut hasher);
            }
        }
        hasher.finish()
    };
    let is_current = flow
        .edges()
        .iter()
        .filter(|e| !e.hidden)
        .all(|e| e.content.route.as_ref().is_some_and(|r| r.scene == scene));
    if is_current {
        return;
    }

    // A group is a frame, not something in the way: an edge crosses its
    // border to reach what it holds, and the nodes inside are obstacles of
    // their own.
    let groups: HashSet<&str> = flow
        .nodes()
        .filter_map(|n| n.parent_id.as_deref())
        .collect();
    let mut boxes: Vec<Rect> = nodes
        .iter()
        .filter(|(id, _)| !groups.contains(id.as_str()))
        .map(|(_, b)| *b)
        .collect();
    let frames: Vec<Rect> = nodes
        .iter()
        .filter(|(id, _)| groups.contains(id.as_str()))
        .map(|(_, b)| *b)
        .collect();
    // A group's name is text on its first row inside, a cell in from the
    // border, and kept clear like any node's: an edge through it would run
    // over the letters.
    let named = boxes.len();
    for n in flow.nodes().filter(|n| groups.contains(n.id.as_str())) {
        let Some(b) = flow.node_bounds(&n.id) else {
            continue;
        };
        let width = n.content.text.width() as f64;
        boxes.push(Rect::new(
            Position::new(b.x() + 2.0, b.y() + 1.0),
            Dimensions::new(width, 1.0),
        ));
    }
    let mut found = route_all(&boxes, &boxes[named..], &frames, &edges);
    for (id, content) in flow.edges_content_mut() {
        content.route = found
            .remove(id)
            .map(|(source, target, path, label_step)| Route {
                scene,
                source,
                target,
                path,
                label_step,
            });
    }
}

/// An edge as the router sees it: its two boxes, the sides their nodes put
/// their handles on, and its label.
struct Wanted {
    id: String,
    source: Rect,
    target: Rect,
    leave: HandlePosition,
    land: HandlePosition,
    label: Option<String>,
    /// From a node back to itself: drawn as [`around`], not searched for.
    is_loop: bool,
    /// The cell the layout kept for the label, while its nodes are where it
    /// was planned for.
    planned: Option<(i32, i32)>,
    /// The layout's own points for the edge, which the route leans toward.
    pull: Vec<(f64, f64)>,
}

fn bits(r: &Rect) -> [u64; 4] {
    [r.x(), r.y(), r.width(), r.height()].map(f64::to_bits)
}

/// A rectangle of cells, `x1` and `y1` exclusive.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Cells {
    x0: i32,
    y0: i32,
    x1: i32,
    y1: i32,
}

impl Cells {
    /// The cells a node draws on: rataflow floors a world coordinate to a cell.
    fn of(r: &Rect) -> Self {
        Self {
            x0: r.x().floor() as i32,
            y0: r.y().floor() as i32,
            x1: r.right().floor() as i32,
            y1: r.bottom().floor() as i32,
        }
    }

    fn contains(&self, (x, y): (i32, i32)) -> bool {
        x >= self.x0 && x < self.x1 && y >= self.y0 && y < self.y1
    }

    fn overlaps(&self, other: &Cells) -> bool {
        self.x0 < other.x1 && other.x0 < self.x1 && self.y0 < other.y1 && other.y0 < self.y1
    }
}

/// Up, right, down, left: the order `HandlePosition::ALL` names the sides in.
const DELTA: [(i32, i32); 4] = [(0, -1), (1, 0), (0, 1), (-1, 0)];

fn outward(side: HandlePosition) -> usize {
    match side {
        HandlePosition::Top => 0,
        HandlePosition::Right => 1,
        HandlePosition::Bottom => 2,
        HandlePosition::Left => 3,
    }
}

fn is_horizontal(direction: usize) -> bool {
    direction % 2 == 1
}

fn step((x, y): (i32, i32), direction: usize) -> (i32, i32) {
    (x + DELTA[direction].0, y + DELTA[direction].1)
}

/// The cells just outside `side` of a node, by what each costs as an end for
/// a line toward `toward`.
///
/// Cheapest, on the side facing `toward`, is where the line between the two
/// centres crosses it, so edges from different directions meet a node apart;
/// on any other side, the middle. Each cell further along costs a little, so
/// an edge moves over for one already there rather than share its cell.
/// Never a corner cell, which would draw the line out of the border's turn.
fn beside(node: &Rect, side: HandlePosition, toward: Position) -> Vec<((i32, i32), u32)> {
    let cells = Cells::of(node);
    let centre = node.center();
    let (dx, dy) = (toward.x - centre.x, toward.y - centre.y);
    let faces = match side {
        HandlePosition::Top => dy < 0.0,
        HandlePosition::Bottom => dy > 0.0,
        HandlePosition::Left => dx < 0.0,
        HandlePosition::Right => dx > 0.0,
    };
    let (lo, hi, mid, offset) = if side.is_vertical() {
        let offset = if faces {
            dx * node.height() / 2.0 / dy.abs()
        } else {
            0.0
        };
        (cells.x0, cells.x1, centre.x, offset)
    } else {
        let offset = if faces {
            dy * node.width() / 2.0 / dx.abs()
        } else {
            0.0
        };
        (cells.y0, cells.y1, centre.y, offset)
    };
    let (lo, hi) = if hi - lo >= 3 {
        (lo + 1, hi - 2)
    } else {
        ((lo + hi) / 2, (lo + hi) / 2)
    };
    let ideal = ((mid + offset).floor() as i32).clamp(lo, hi);
    (lo..=hi)
        .map(|along| {
            let cell = match side {
                HandlePosition::Top => (along, cells.y0 - 1),
                HandlePosition::Bottom => (along, cells.y1),
                HandlePosition::Left => (cells.x0 - 1, along),
                HandlePosition::Right => (cells.x1, along),
            };
            (cell, along.abs_diff(ideal) * MOVED_OVER)
        })
        .collect()
}

/// The world point that draws on `cell` as an edge's end on `side`.
///
/// rataflow draws an end on the top or left a cell further out than the
/// point, so the point there sits on the border itself.
fn end_point((x, y): (i32, i32), side: HandlePosition) -> Position {
    match side {
        HandlePosition::Top => Position::new(x as f64, (y + 1) as f64),
        HandlePosition::Left => Position::new((x + 1) as f64, y as f64),
        HandlePosition::Bottom | HandlePosition::Right => Position::new(x as f64, y as f64),
    }
}

/// Where a route may begin or end: the cell beside a side, and what using
/// that side costs.
#[derive(Debug, Clone, Copy)]
struct End {
    cell: (i32, i32),
    side: HandlePosition,
    cost: u32,
}

/// Every end of a node, its handle's side cheapest.
fn ends(node: &Rect, toward: Position, preferred: HandlePosition) -> Vec<End> {
    HandlePosition::ALL
        .into_iter()
        .flat_map(|side| {
            let cost = if side == preferred { 0 } else { OFF_SIDE };
            beside(node, side, toward)
                .into_iter()
                .map(move |(cell, moved)| End {
                    cell,
                    side,
                    cost: cost + moved,
                })
        })
        .collect()
}

/// A found route: the cells it crosses, and the sides it left and arrived by.
struct Found {
    cells: Vec<(i32, i32)>,
    leave: HandlePosition,
    land: HandlePosition,
}

/// The cells every edge is routed on, and what each costs.
struct Grid {
    x0: i32,
    y0: i32,
    width: i32,
    height: i32,
    blocked: Vec<bool>,
    /// Rooms the layout kept for labels: closed to every route but the one
    /// whose label it is, which is told so as `through`.
    rooms: Vec<bool>,
    /// Where a route found so far leaves its node or arrives at one.
    ends: Vec<bool>,
    beside_node: Vec<bool>,
    /// Bit 0: an edge runs across this cell. Bit 1: one runs down it.
    lines: Vec<u8>,
}

impl Grid {
    /// A grid over `reach`, everything a route may need to get to, with
    /// `nodes` in the way.
    fn new(nodes: &[Cells], reach: &[Cells]) -> Option<Self> {
        let x0 = reach.iter().map(|n| n.x0).min()? - ROOM;
        let y0 = reach.iter().map(|n| n.y0).min()? - ROOM;
        let x1 = reach.iter().map(|n| n.x1).max()? + ROOM;
        let y1 = reach.iter().map(|n| n.y1).max()? + ROOM;
        let (width, height) = (x1 - x0, y1 - y0);
        let size = (width * height) as usize;
        let mut grid = Self {
            x0,
            y0,
            width,
            height,
            blocked: vec![false; size],
            rooms: vec![false; size],
            ends: vec![false; size],
            beside_node: vec![false; size],
            lines: vec![0; size],
        };
        for n in nodes {
            for y in n.y0 - 1..n.y1 + 1 {
                for x in n.x0 - 1..n.x1 + 1 {
                    if let Some(i) = grid.index((x, y)) {
                        if n.contains((x, y)) {
                            grid.blocked[i] = true;
                        } else {
                            grid.beside_node[i] = true;
                        }
                    }
                }
            }
        }
        Some(grid)
    }

    fn index(&self, (x, y): (i32, i32)) -> Option<usize> {
        let (cx, cy) = (x - self.x0, y - self.y0);
        (cx >= 0 && cy >= 0 && cx < self.width && cy < self.height)
            .then(|| (cy * self.width + cx) as usize)
    }

    fn cell(&self, i: usize) -> (i32, i32) {
        let i = i as i32;
        (self.x0 + i % self.width, self.y0 + i / self.width)
    }

    /// The cheapest way from one of `starts` to one of `goals`, leaving each
    /// start straight out of its side and arriving straight into the goal's,
    /// leaning on `pull`, with `through` open even where a label's room
    /// closes it: the cells of this edge's own label.
    ///
    /// The cells an end uses are never blocked: a node crowding another's
    /// border should cost the route its looks, not its existence.
    fn search_through(
        &self,
        starts: &[End],
        goals: &[End],
        through: &[(i32, i32)],
        pull: &Pull,
    ) -> Option<Found> {
        let through: HashSet<usize> = through.iter().filter_map(|&c| self.index(c)).collect();
        let states = self.blocked.len() * 4;
        let mut cost = vec![u32::MAX; states];
        let mut came_from = vec![u32::MAX; states];
        let mut queue = BinaryHeap::new();
        let mut open = Vec::new();
        let guess = |(x, y): (i32, i32)| {
            goals
                .iter()
                .map(|g| (x.abs_diff(g.cell.0) + y.abs_diff(g.cell.1)) * STEP)
                .min()
                .unwrap_or(0)
        };

        // A goal is reached heading into its node, and costs its side then.
        let mut arrivals = Vec::new();
        for g in goals {
            let Some(i) = self.index(g.cell) else {
                continue;
            };
            open.push(i);
            arrivals.push((i * 4 + (outward(g.side) + 2) % 4, g.cost));
        }
        for s in starts {
            let out = outward(s.side);
            let first = step(s.cell, out);
            let (Some(i), Some(f)) = (self.index(s.cell), self.index(first)) else {
                continue;
            };
            open.extend([i, f]);
            let state = f * 4 + out;
            let taken = [i, f].iter().any(|&c| self.lines[c] != 0);
            let total = STEP + s.cost + if taken { ALONG_EDGE } else { 0 };
            if total < cost[state] {
                cost[state] = total;
                queue.push(Reverse((total + guess(first), state)));
            }
        }

        let mut end = None;
        while let Some(Reverse((_, state))) = queue.pop() {
            if arrivals.iter().any(|&(a, _)| a == state) {
                end = Some(state);
                break;
            }
            let (here, heading) = (state / 4, state % 4);
            let at = self.cell(here);
            for turn in 0..4 {
                if turn == (heading + 2) % 4 {
                    continue;
                }
                let next = step(at, turn);
                let Some(n) = self.index(next) else { continue };
                let is_open = open.contains(&n);
                if (self.blocked[n] || (self.rooms[n] && !through.contains(&n))) && !is_open {
                    continue;
                }
                let along = if is_horizontal(turn) { 1 } else { 2 };
                let next_state = n * 4 + turn;
                let mut total = cost[state] + STEP;
                if turn != heading {
                    total += TURN;
                }
                if self.beside_node[n] && !is_open {
                    total += BESIDE_NODE;
                }
                if self.ends[n] && !is_open {
                    total += ACROSS_END;
                }
                total += pull.cost(next);
                if self.lines[n] & along != 0 {
                    total += ALONG_EDGE;
                } else if self.lines[n] != 0 {
                    total += ACROSS_EDGE;
                }
                if let Some(&(_, side)) = arrivals.iter().find(|&&(a, _)| a == next_state) {
                    total += side;
                }
                if total < cost[next_state] {
                    cost[next_state] = total;
                    came_from[next_state] = state as u32;
                    queue.push(Reverse((total + guess(next), next_state)));
                }
            }
        }

        let end = end?;
        let mut cells = vec![self.cell(end / 4)];
        let mut state = end;
        while came_from[state] != u32::MAX {
            state = came_from[state] as usize;
            cells.push(self.cell(state / 4));
        }
        let out = state % 4;
        let first = self.cell(state / 4);
        cells.push((first.0 - DELTA[out].0, first.1 - DELTA[out].1));
        cells.reverse();
        Some(Found {
            cells,
            leave: HandlePosition::ALL[out],
            land: HandlePosition::ALL[(end % 4 + 2) % 4],
        })
    }

    /// Marks the cells a route crosses, so later routes keep off them.
    fn draw(&mut self, cells: &[(i32, i32)]) {
        for pair in cells.windows(2) {
            let along = if pair[0].1 == pair[1].1 { 1 } else { 2 };
            for cell in pair {
                if let Some(i) = self.index(*cell) {
                    self.lines[i] |= along;
                }
            }
        }
    }
}

/// A route that runs through `at`, the middle of the room a layout kept for
/// the label, straight through it: down or up it, as the layout's own edge
/// ran (dagre reverses an edge going back to lay it out), or across it,
/// where the route runs across there and turning to cross it would loop.
/// Whichever is shortest, turns counted; `room` is open to it.
fn via(
    grid: &Grid,
    starts: &[End],
    at: (i32, i32),
    room: &[(i32, i32)],
    goals: &[End],
    pull: &Pull,
) -> Option<Found> {
    let through = |heading: HandlePosition| {
        // Arriving at `at` heading `heading`, and leaving it so.
        let into = End {
            cell: at,
            side: heading.opposite(),
            cost: 0,
        };
        let out = End {
            cell: at,
            side: heading,
            cost: 0,
        };
        let first = grid.search_through(starts, &[into], room, pull)?;
        let second = grid.search_through(&[out], goals, room, pull)?;
        let mut cells = first.cells;
        cells.extend_from_slice(&second.cells[1..]);
        Some(Found {
            cells,
            leave: first.leave,
            land: second.land,
        })
    };
    let cost = |f: &Found| {
        let turns = f
            .cells
            .windows(3)
            .filter(|w| (w[0].0 == w[1].0) != (w[1].0 == w[2].0))
            .count();
        f.cells.len() + turns * (TURN / STEP) as usize
    };
    HandlePosition::ALL
        .into_iter()
        .filter_map(through)
        .min_by_key(cost)
}

/// A lean toward the layout's own line for an edge: each cell a route enters
/// costs `weight` a cell it sits off that line, across the flow, up to `CAP`.
/// The layout put each edge across each rank in an order that keeps edges
/// from crossing, which the router, finding one edge at a time, cannot see.
///
/// A lean, not a line to follow: drawn along the layout's points, squared to
/// the grid, edges piled onto each other (cells shared 140 → 570).
struct Pull {
    points: Vec<(f64, f64)>,
    /// Whether the flow runs down, so off the line is a column away.
    down: bool,
    weight: u32,
}

impl Pull {
    /// A step a cell off, and no more than three. Measured on the corpus at
    /// 150 columns against no lean: weight 1 took crossings 186 → 152, with
    /// bends 809 → 808; 2 and 4 bent routes more (875, 960) for no fewer
    /// crossings. At weight 1, a cap of 3 took crossings to 140 and bends to
    /// 779; 6, 10 and 20 bent more and crossed more.
    const WEIGHT: u32 = 1;
    /// Cells off the line past which it pulls no harder.
    const CAP: f64 = 3.0;

    fn cost(&self, (x, y): (i32, i32)) -> u32 {
        if self.weight == 0 || self.points.len() < 2 {
            return 0;
        }
        // Along the flow and across it, at the cell's middle.
        let (along, across) = if self.down {
            (y as f64 + 0.5, x as f64 + 0.5)
        } else {
            (x as f64 + 0.5, y as f64 + 0.5)
        };
        let key = |p: &(f64, f64)| if self.down { (p.1, p.0) } else { (p.0, p.1) };
        for pair in self.points.windows(2) {
            let ((a0, a1), (b0, b1)) = (key(&pair[0]), key(&pair[1]));
            let (lo, hi) = (a0.min(b0), a0.max(b0));
            if along < lo || along > hi {
                continue;
            }
            let t = if hi > lo {
                (along - a0) / (b0 - a0)
            } else {
                0.0
            };
            let line = a1 + (b1 - a1) * t;
            return ((across - line).abs().min(Self::CAP)) as u32 * self.weight;
        }
        0
    }
}

/// A route for every edge, by id, with the two boxes it was searched between.
///
/// `names` are the boxes that are a group's name: in the way like the rest,
/// and text besides, which a label keeps its air from.
fn route_all(
    boxes: &[Rect],
    names: &[Rect],
    frames: &[Rect],
    edges: &[Wanted],
) -> HashMap<String, (Rect, Rect, Option<Path>, usize)> {
    let nodes: Vec<Cells> = boxes.iter().map(Cells::of).collect();
    let mut found = HashMap::new();
    // The rooms the layout kept for labels, closed to every other edge, so
    // none runs under a label or lands an arrowhead in it.
    let rooms: Vec<Vec<(i32, i32)>> = edges
        .iter()
        .map(|e| match (e.planned, e.label.as_deref()) {
            (Some((x, y)), Some(label)) => {
                let width = label.lines().map(crate::graph::columns).max().unwrap_or(0) as i32;
                let height = label.lines().count().max(1) as i32;
                let (x0, y0) = (x - width / 2, y - height / 2);
                (y0..y0 + height)
                    .flat_map(|y| (x0..x0 + width).map(move |x| (x, y)))
                    .collect()
            }
            _ => Vec::new(),
        })
        .collect();
    // The grid reaches every room: dagre can keep one for a long edge's
    // label further out than any node.
    let reach: Vec<Cells> = nodes
        .iter()
        .copied()
        .chain(rooms.iter().flatten().map(|&(x, y)| Cells {
            x0: x,
            y0: y,
            x1: x + 1,
            y1: y + 1,
        }))
        .collect();
    let Some(mut grid) = Grid::new(&nodes, &reach) else {
        return found;
    };
    // A group's border is laid down as lines, so an edge prices it as it
    // prices another edge: cheap to cross, dear to run along.
    for frame in frames.iter().map(Cells::of) {
        let (x0, y0, x1, y1) = (frame.x0, frame.y0, frame.x1 - 1, frame.y1 - 1);
        for y in [y0, y1] {
            grid.draw(&(x0..=x1).map(|x| (x, y)).collect::<Vec<_>>());
        }
        for x in [x0, x1] {
            grid.draw(&(y0..=y1).map(|y| (x, y)).collect::<Vec<_>>());
        }
    }

    for cell in rooms.iter().flatten() {
        if let Some(i) = grid.index(*cell) {
            grid.rooms[i] = true;
        }
    }
    // And kept a cell clear of at their ends, as a node is all round: a line
    // against a label's end reads as part of it.
    for room in rooms.iter().filter(|r| !r.is_empty()) {
        for &(x, y) in room {
            for beside in [(x - 1, y), (x + 1, y)] {
                if let Some(i) = grid.index(beside).filter(|&i| !grid.rooms[i]) {
                    grid.beside_node[i] = true;
                }
            }
        }
    }
    let every_room: Vec<(i32, i32)> = rooms.iter().flatten().copied().collect();

    // Shortest first: a short edge has one sensible way, and a long one can
    // afford to go around it.
    let mut order: Vec<usize> = (0..edges.len()).collect();
    let span = |e: &Wanted| {
        let (a, b) = (e.source.center(), e.target.center());
        (a.x - b.x).abs() + (a.y - b.y).abs()
    };
    order.sort_by(|&a, &b| span(&edges[a]).total_cmp(&span(&edges[b])).then(a.cmp(&b)));

    // Each with whether it runs through the room the layout kept for its
    // label, which is then where the label goes.
    let mut routes: Vec<Option<(Found, bool)>> = (0..edges.len()).map(|_| None).collect();
    // Loops first, so every searched route goes around one as it does a node,
    // and none begins or ends on a cell of one: two edges out of one cell
    // read as one edge that forks.
    let mut looped: HashSet<(i32, i32)> = HashSet::new();
    for (i, e) in edges.iter().enumerate().filter(|(_, e)| e.is_loop) {
        let route = around(&Cells::of(&e.source), e.leave.is_vertical());
        grid.draw(&route.cells);
        for end in [route.cells.first(), route.cells.last()]
            .into_iter()
            .flatten()
        {
            if let Some(c) = grid.index(*end) {
                grid.ends[c] = true;
            }
        }
        // Closed like a node: a line through a loop this small reads as the
        // loop going on somewhere.
        for &cell in &route.cells {
            if let Some(c) = grid.index(cell) {
                grid.blocked[c] = true;
            }
        }
        looped.extend(route.cells.iter().copied());
        routes[i] = Some((route, false));
    }
    for &i in &order {
        let e = &edges[i];
        if e.is_loop {
            continue;
        }
        // Not into another edge's label room, where an arrowhead would land
        // on a letter, unless every end is in one.
        let mine: HashSet<&(i32, i32)> = rooms[i].iter().collect();
        let clear = |all: Vec<End>| {
            let kept: Vec<End> = all
                .iter()
                .filter(|end| !looped.contains(&end.cell))
                .filter(|end| {
                    mine.contains(&end.cell) || grid.index(end.cell).is_none_or(|c| !grid.rooms[c])
                })
                .cloned()
                .collect();
            if kept.is_empty() { all } else { kept }
        };
        let starts = clear(ends(&e.source, e.target.center(), e.leave));
        let goals = clear(ends(&e.target, e.source.center(), e.land));
        let pull = Pull {
            points: e.pull.clone(),
            down: e.leave.is_vertical(),
            weight: Pull::WEIGHT,
        };
        let through = e
            .planned
            .and_then(|at| via(&grid, &starts, at, &rooms[i], &goals, &pull));
        // Without its room, around the others; and past them all, rather
        // than not at all.
        let route = match through {
            Some(route) => Some((route, true)),
            None => grid
                .search_through(&starts, &goals, &[], &pull)
                .or_else(|| grid.search_through(&starts, &goals, &every_room, &pull))
                .map(|route| (route, false)),
        };
        if let Some((route, _)) = &route {
            grid.draw(&route.cells);
            for end in [route.cells.first(), route.cells.last()]
                .into_iter()
                .flatten()
            {
                if let Some(c) = grid.index(*end) {
                    grid.ends[c] = true;
                }
            }
        }
        routes[i] = route;
    }

    // A group's name counts among the labels placed so far: beside it with
    // no air, a label reads as part of the name, `CIfirst`.
    let mut labels: Vec<Cells> = names.iter().map(Cells::of).collect();
    for (i, e) in edges.iter().enumerate() {
        let path = routes[i].as_ref().map(|(route, is_through)| {
            let cells = &route.cells;
            let is_corner = |k: usize| {
                k > 0 && k + 1 < cells.len() && {
                    let (a, b) = (cells[k - 1], cells[k + 1]);
                    a.0 != b.0 && a.1 != b.1
                }
            };
            let mut points = vec![end_point(cells[0], route.leave)];
            points.extend(
                (1..cells.len() - 1)
                    .filter(|&k| is_corner(k))
                    .map(|k| Position::new(cells[k].0 as f64, cells[k].1 as f64)),
            );
            points.push(end_point(cells[cells.len() - 1], route.land));
            let path = Path::new(points, route.leave, route.land);
            match e.label.as_deref().and_then(|l| {
                // The kept room, which the route was found through.
                let planned = e.planned.filter(|_| *is_through);
                e.is_loop
                    .then(|| beside_loop(l, cells, route.leave, &nodes, &labels, &grid))
                    .flatten()
                    .or_else(|| place(l, cells, planned, &nodes, &labels, &grid))
            }) {
                Some((at, room, step)) => {
                    labels.push(room);
                    let path = path.with_label_position(Position::new(at.0 as f64, at.1 as f64));
                    (path, step)
                }
                None => (path, 0),
            }
        });
        let (path, label_step) = match path {
            Some((path, step)) => (Some(path), step),
            None => (None, 0),
        };
        found.insert(e.id.clone(), (e.source, e.target, path, label_step));
    }
    found
}

/// The one shape an edge from a node back to itself is drawn in.
///
/// A loop joins nothing and goes around nothing, so there is nothing to
/// search for, and a search runs it out and back along the lines its node's
/// other edges use, where it reads as part of them. A fixed shape has an end
/// of its own each way, on the sides the flow leaves free.
///
/// Running down, the flow uses the top and bottom: the loop leaves by the
/// right and comes back in at the top's far end, a cell out from the node.
/// Running across, it uses the left and right: the loop leaves and returns by
/// the top, four cells apart. A node too narrow for two ends on its top takes
/// the first shape either way.
///
/// ```text
///      ╭──╮       ╭───╮
///      ▼  │       ▼   │
///  ╭─────╮ │     ╭─────╮
///  │  A  │─╯     │  A  │
///  ╰─────╯       ╰─────╯
/// ```
fn around(node: &Cells, down: bool) -> Found {
    let far = (node.x1 - 2).max(node.x0 + 1);
    let near = (far - 4).max(node.x0 + 1);
    let (above, top) = (node.y0 - 2, node.y0 - 1);
    if !down && far - near >= 2 {
        let mut cells = vec![(far, top)];
        cells.extend((near..=far).rev().map(|x| (x, above)));
        cells.push((near, top));
        return Found {
            cells,
            leave: HandlePosition::Top,
            land: HandlePosition::Top,
        };
    }
    let middle = (node.y0 + node.y1 - 1) / 2;
    let out = node.x1 + 1;
    let mut cells = vec![(node.x1, middle)];
    cells.extend((above..=middle).rev().map(|y| (out, y)));
    cells.extend((far..out).rev().map(|x| (x, above)));
    cells.push((far, top));
    Found {
        cells,
        leave: HandlePosition::Right,
        land: HandlePosition::Top,
    }
}

/// Where a loop's label goes: beside the loop, so the whole of its short
/// line stays drawn. Right of one that leaves by the side, and above any,
/// ending at its far corner or centred on it; `None` when a node, a label or
/// a line is in each of those places, and the label is then placed as any
/// other edge's is.
fn beside_loop(
    label: &str,
    cells: &[(i32, i32)],
    leave: HandlePosition,
    nodes: &[Cells],
    labels: &[Cells],
    grid: &Grid,
) -> Option<((i32, i32), Cells, usize)> {
    let width = label.lines().map(crate::graph::columns).max()? as i32;
    let height = label.lines().count().max(1) as i32;
    let right = cells.iter().map(|c| c.0).max()?;
    let left = cells.iter().map(|c| c.0).min()?;
    let top = cells.iter().map(|c| c.1).min()?;
    let beside = (leave != HandlePosition::Top).then_some((right + 2, top + 1 - height / 2));
    let above = [
        (right + 1 - width, top - height),
        (right - width, top - height),
        ((left + right) / 2 - width / 2, top - height),
    ];
    let own: HashSet<(i32, i32)> = cells.iter().copied().collect();
    beside.into_iter().chain(above).find_map(|(x0, y0)| {
        let room = Cells {
            x0,
            y0,
            x1: x0 + width,
            y1: y0 + height,
        };
        // A cell clear at each end as well: a line against a label's end
        // reads as part of it.
        let is_taken = nodes.iter().chain(labels).any(|n| n.overlaps(&room))
            || (room.y0..room.y1)
                .flat_map(|y| (room.x0 - 1..room.x1 + 1).map(move |x| (x, y)))
                .any(|c| !own.contains(&c) && grid.index(c).is_some_and(|i| grid.lines[i] != 0));
        // rataflow centres each line on the point, and the block of lines on it.
        (!is_taken).then_some(((x0 + width / 2, y0 + height / 2), room, 1))
    })
}

/// Where on its route a label goes: by a cell of the route where the label
/// covers no node and no other label, and as few other lines and turns of its
/// own as it can, as near the middle as that allows.
///
/// A label on its own line reads as the line passing under it, so that is
/// where one goes first. Beside a line running down is next: it is the only
/// way past a second line running alongside, which a label across both would
/// cut.
fn place(
    label: &str,
    cells: &[(i32, i32)],
    planned: Option<(i32, i32)>,
    nodes: &[Cells],
    labels: &[Cells],
    grid: &Grid,
) -> Option<((i32, i32), Cells, usize)> {
    let lines: Vec<&str> = label.lines().collect();
    let width = lines.iter().map(|l| crate::graph::columns(l)).max()? as i32;
    let height = lines.len() as i32;
    let middle = cells.len() / 2;
    // rataflow centres each line on the point, and the block of lines on it.
    let room = |(x, y): (i32, i32)| {
        let x0 = x - width / 2;
        let y0 = y - height / 2;
        Cells {
            x0,
            y0,
            x1: x0 + width,
            y1: y0 + height,
        }
    };
    let is_straight = |k: usize| {
        let (a, b) = (cells[k - 1], cells[k + 1]);
        a.0 == b.0 || a.1 == b.1
    };
    // The straight run through cell `k`, which a label sitting there covers
    // without losing anything.
    let run = |k: usize| {
        let same = |j: usize| {
            if cells[k - 1].1 == cells[k + 1].1 {
                cells[j].1 == cells[k].1
            } else {
                cells[j].0 == cells[k].0
            }
        };
        let first = (1..=k).rev().take_while(|&j| same(j)).last().unwrap_or(k);
        let last = (k..cells.len() - 1)
            .take_while(|&j| same(j))
            .last()
            .unwrap_or(k);
        (first..=last)
            .filter(|&j| is_straight(j))
            .map(|j| cells[j])
            .collect::<HashSet<_>>()
    };
    // Lines that are not this edge's: another edge's, or a group's border.
    let own: HashSet<(i32, i32)> = cells.iter().copied().collect();
    let other =
        |c: (i32, i32)| !own.contains(&c) && grid.index(c).is_some_and(|i| grid.lines[i] != 0);
    let inside = |r: &Cells| {
        (r.y0..r.y1)
            .flat_map(|y| (r.x0..r.x1).map(move |x| (x, y)))
            .collect::<Vec<_>>()
    };
    // Of its own line, what the label covers past the straight run it sits on.
    let lost = |r: &Cells, kept: &HashSet<(i32, i32)>| {
        inside(r)
            .into_iter()
            .filter(|c| own.contains(c) && !kept.contains(c))
            .count()
    };
    // Another edge's line under the label, which it cuts.
    let cut = |r: &Cells| inside(r).into_iter().filter(|&c| other(c)).count();
    // Another edge's line against either end of it, where the two read as
    // one: `╭──rcv ACK┼╯`.
    let touching = |r: &Cells| {
        (r.y0..r.y1)
            .map(|y| usize::from(other((r.x0 - 1, y))) + usize::from(other((r.x1, y))))
            .sum::<usize>()
    };
    // Nodes and other labels under it, other labels counted with `air`
    // columns either side of them on their row.
    let over = |r: &Cells, air: i32| {
        let nodes = nodes.iter().filter(|n| n.overlaps(r)).count();
        let labels = labels
            .iter()
            .filter(|l| {
                let wide = Cells {
                    x0: l.x0 - air,
                    x1: l.x1 + air,
                    ..**l
                };
                wide.overlaps(r)
            })
            .count();
        nodes + labels
    };
    // Two columns of air between labels on one row: with one, `via uses`
    // reads as a phrase.
    let is_clear = |r: &Cells| over(r, 2) == 0;

    // The room the layout kept for it, which its route runs straight
    // through: laid out as a box of its own, it is clear unless a node was
    // put over it since, or another edge's line runs against an end of it,
    // and then it is looked for along the route. Against an end, measured
    // on the corpus at 150 columns: labels touching a line 9 → 4, nothing
    // else moved.
    if let Some(at) = planned {
        let r = room(at);
        if is_clear(&r) && cut(&r) == 0 && touching(&r) == 0 {
            return Some((at, r, 0));
        }
    }

    // The best place along the route under one set of rules: the air kept
    // between labels on a row, whether the stems and corners are places too,
    // and whether a place over a node or a label is refused or only priced.
    let choose = |air: i32, anywhere: bool, refuse: bool| {
        let mut best: Option<(usize, (i32, i32), Cells)> = None;
        // Not on the stems, unless nowhere else will do: a label there sits
        // against the border it leaves.
        let places: Vec<usize> = if anywhere {
            (0..cells.len()).collect()
        } else {
            (1..cells.len().saturating_sub(1))
                .filter(|&k| is_straight(k))
                .collect()
        };
        for k in places {
            let (x, y) = cells[k];
            let along = k.abs_diff(middle);
            let inner = k > 0 && k + 1 < cells.len();
            let kept = if inner && is_straight(k) {
                run(k)
            } else {
                HashSet::new()
            };
            let mut candidates = vec![((x, y), kept, 0, 0)];
            if inner && cells[k - 1].0 == cells[k + 1].0 {
                let none = HashSet::new();
                // A space between the line and the label, on either side;
                // another line in that space, or just past its own, leaves
                // the label between two lines and either could be its.
                let unclear = |gap: i32, past: i32| {
                    (-(height / 2)..height - height / 2)
                        .map(|dy| {
                            usize::from(other((gap, y + dy))) + usize::from(other((past, y + dy)))
                        })
                        .sum::<usize>()
                };
                candidates.push((
                    (x + 2 + width / 2, y),
                    none.clone(),
                    ASIDE,
                    unclear(x + 1, x - 1),
                ));
                candidates.push((
                    (x - 1 - width + width / 2, y),
                    none,
                    ASIDE,
                    unclear(x - 1, x + 1),
                ));
            }
            for (at, kept, aside, unclear) in candidates {
                let r = room(at);
                let covered = over(&r, air);
                if refuse && covered > 0 {
                    continue;
                }
                let score = covered * COVERS_A_NODE_OR_LABEL
                    + lost(&r, &kept) * 4
                    + cut(&r) * CUTS_A_LINE
                    + (touching(&r) + unclear) * TOUCHES_A_LINE
                    + along
                    + aside;
                if best.as_ref().is_none_or(|(b, _, _)| score < *b) {
                    best = Some((score, at, r));
                }
            }
        }
        best
    };
    // Each step asks less, until one finds a place: then two labels side by
    // side, then the stems and corners, then anywhere on its own line, a node
    // or a label under it priced far past anything else. A label always
    // lands on its own line, never where rataflow would put it unasked.
    let steps = [
        (2, false, true),
        (0, false, true),
        (0, true, true),
        (0, true, false),
    ];
    steps
        .into_iter()
        .enumerate()
        .find_map(|(step, (air, anywhere, refuse))| {
            choose(air, anywhere, refuse).map(|(_, at, r)| (at, r, step + 1))
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graph::Look;

    fn drawn(source: &str) -> String {
        let graph = crate::read(source).unwrap().graph;
        let mut flow = graph.to_flow(&Look::default()).unwrap();
        let drawing = crate::render::natural(&mut flow, &Look::default()).unwrap();
        crate::render::text::emit(&drawing)
    }

    /// A searched loop ran out and back along its node's other edges, and
    /// read as the start leading to "again". The fixed shape has an end of
    /// its own each way, its label beside it, and no other edge on its cells.
    #[test]
    fn a_loop_has_its_own_ends_down_and_across() {
        let trim = |s: String| s.lines().map(str::trim_end).collect::<Vec<_>>().join("\n");
        assert_eq!(
            trim(drawn("flowchart TB\n a --> a\n a -->|again| a2[b]\n")),
            trim(drawn("flowchart TB\n a -->|again| a2[b]\n a --> a\n")),
            "the same wherever the loop is said"
        );
        let down = trim(drawn("flowchart TB\n s --> a\n a -->|again| a\n a --> b"));
        for row in ["│ ╭──╮", "▼ ▼  │ again", "│  a  │─╯"] {
            assert!(down.contains(row), "{row:?} in\n{down}");
        }
        let across = trim(drawn("flowchart LR\n s --> a\n a -->|again| a\n a --> b"));
        for row in ["again", "╭───╮", "▼   │", "▶│  a  │─"] {
            assert!(across.contains(row), "{row:?} in\n{across}");
        }
    }

    /// A group's name is text, and a label against it reads as part of it:
    /// `CIfirst`. With the node above moved down until the edge's middle is
    /// on the name's row, the label keeps its air from the name as it does
    /// from another label.
    #[test]
    fn a_label_keeps_clear_of_a_groups_name() {
        let source =
            "flowchart TB\n a[start] -->|first| b\n subgraph CI\n b[build] --> c[test]\n end";
        let graph = crate::read(source).unwrap().graph;
        let look = Look::default();
        for (dx, dy) in (-8..=8).flat_map(|dx| (0..=5).map(move |dy| (dx, dy))) {
            let mut flow = graph.to_flow(&look).unwrap();
            let at = flow.node_bounds("a").unwrap();
            flow.set_node_position("a", (at.x() + f64::from(dx), at.y() + f64::from(dy)));
            let drawing = crate::render::natural(&mut flow, &look).unwrap();
            let text = crate::render::text::emit(&drawing);
            let row = text.lines().find(|l| l.contains("CI")).unwrap();
            assert!(
                !row.contains("CIfirst") && !row.contains("CI first"),
                "moved by {dx},{dy}:\n{text}"
            );
        }
    }

    /// A dragged node's edges are routed for where it is mid-drag: rataflow
    /// keeps every position current between events, so the routes found
    /// before the render are for the boxes it draws.
    #[test]
    fn a_dragged_nodes_edges_are_routed_where_it_is() {
        use crate::input::{Button, Event, Mods, PointerAction};
        let graph = crate::read("flowchart TB\n a[alpha] --> b[beta]\n a --> c[gamma]")
            .unwrap()
            .graph;
        let mut flow = graph.to_flow(&Look::default()).unwrap();
        crate::render::in_area(&mut flow, 60, 20);
        let (l, t, r, b) = flow.node_terminal_rect("b").unwrap();
        let (x, y) = (((l + r) / 2) as u16, ((t + b) / 2) as u16);
        let at = |action, x| Event::Pointer {
            action,
            button: Button::Left,
            x,
            y,
            mods: Mods::default(),
        };
        for event in [
            at(PointerAction::Down, x),
            at(PointerAction::Drag, x + 6),
            at(PointerAction::Drag, x + 12),
        ] {
            let response = event.apply_to(&mut flow);
            crate::input::settle(&mut flow, &response);
        }
        crate::render::in_area(&mut flow, 60, 20);
        let edge = flow.edges().iter().find(|e| e.target == "b").unwrap();
        let route = edge.content.route.as_ref().unwrap();
        assert_eq!(
            Some(route.target),
            flow.node_bounds("b"),
            "routed for the old box"
        );
    }

    /// Boxed in by other labels everywhere the strict rules would put it, a
    /// label still lands on its own line or beside it, by a looser step,
    /// rather than nowhere.
    #[test]
    fn a_label_with_no_clear_place_still_lands_on_its_line() {
        let cells: Vec<(i32, i32)> = (0..12).map(|y| (10, y)).collect();
        let grid = Grid::new(
            &[],
            &[Cells {
                x0: 0,
                y0: 0,
                x1: 20,
                y1: 12,
            }],
        )
        .unwrap();
        // A label on every row the line crosses, a column from it each side.
        let labels: Vec<Cells> = (0..12)
            .flat_map(|y| {
                [
                    Cells {
                        x0: 4,
                        y0: y,
                        x1: 9,
                        y1: y + 1,
                    },
                    Cells {
                        x0: 12,
                        y0: y,
                        x1: 17,
                        y1: y + 1,
                    },
                ]
            })
            .collect();
        let (at, room, step) = place("retry", &cells, None, &[], &labels, &grid).unwrap();
        assert!(step > 1, "the strict rules found a place at {at:?}");
        // On the line at x 10, or beside it with a space between.
        assert!(
            room.x0 <= 12 && room.x1 >= 9,
            "{room:?} is away from its line"
        );
        assert!(
            (0..12).contains(&room.y0),
            "{room:?} is past its line's ends"
        );
    }

    /// A room the layout kept with another edge's line against its end is
    /// left for a place along the route where the two do not read as one,
    /// as `rcv SYN+ACK / ACK` beside `◀╮` in `tcp-states` was.
    #[test]
    fn a_label_leaves_its_room_for_a_line_against_its_end() {
        let cells: Vec<(i32, i32)> = (0..12).map(|y| (10, y)).collect();
        let mut grid = Grid::new(
            &[],
            &[Cells {
                x0: 0,
                y0: 0,
                x1: 20,
                y1: 12,
            }],
        )
        .unwrap();
        // "retry" kept at (10, 6) spans columns 8 to 12; this runs down 13.
        let other: Vec<(i32, i32)> = (0..12).map(|y| (13, y)).collect();
        grid.draw(&other);
        let (at, room, _) = place("retry", &cells, Some((10, 6)), &[], &[], &grid).unwrap();
        assert_ne!(at, (10, 6), "kept in its room");
        let against = |x: i32| other.iter().any(|&(ox, oy)| ox == x && oy == room.y0);
        assert!(
            !against(room.x0 - 1) && !against(room.x1),
            "{room:?} is against the line"
        );
    }

    /// The lean costs nothing on the layout's line, a step a cell off it,
    /// no more past the cap, and nothing beyond the line's two ends.
    #[test]
    fn a_route_leans_toward_the_layouts_line() {
        let pull = Pull {
            points: vec![(10.5, 0.0), (10.5, 10.0), (20.5, 20.0)],
            down: true,
            weight: 1,
        };
        assert_eq!(pull.cost((10, 4)), 0, "on it");
        assert_eq!(pull.cost((12, 4)), 2, "two off");
        assert_eq!(pull.cost((30, 4)), Pull::CAP as u32, "capped");
        assert_eq!(pull.cost((15, 14)), 0, "on its slant");
        assert_eq!(pull.cost((10, 25)), 0, "past its end");
    }

    /// A labelled edge's label goes where the layout kept room for it, its
    /// route runs through there, and no other edge's does.
    #[test]
    fn a_label_goes_where_the_layout_kept_room_and_others_keep_out() {
        let graph = crate::read(
            "flowchart TB\n a -->|retry later| b\n a --> c\n c --> b\n d --> b\n a --> d",
        )
        .unwrap()
        .graph;
        let look = Look::default();
        let mut flow = graph.to_flow(&look).unwrap();
        crate::render::natural(&mut flow, &look).unwrap();
        let cell = |p: Position| (p.x.floor() as i32, p.y.floor() as i32);
        let labelled = flow.edges().iter().find(|e| e.label.is_some()).unwrap();
        let kept = labelled
            .content
            .planned
            .as_ref()
            .and_then(|p| p.at)
            .expect("room kept");
        let path = labelled
            .content
            .route
            .as_ref()
            .unwrap()
            .path
            .as_ref()
            .unwrap();
        assert_eq!(cell(path.label_position), cell(kept));

        let (x, y) = cell(kept);
        let width = "retry later".len() as i32;
        let room: Vec<(i32, i32)> = (x - width / 2..x - width / 2 + width)
            .map(|x| (x, y))
            .collect();
        for other in flow.edges().iter().filter(|e| e.label.is_none()) {
            let path = other.content.route.as_ref().unwrap().path.as_ref().unwrap();
            for pair in path.points.windows(2) {
                let (a, b) = (cell(pair[0]), cell(pair[1]));
                for c in &room {
                    let between = |p: i32, q: i32, v: i32| p.min(q) <= v && v <= p.max(q);
                    assert!(
                        !(between(a.0, b.0, c.0) && between(a.1, b.1, c.1)),
                        "{} runs through the label at {c:?}",
                        other.id
                    );
                }
            }
        }
    }

    /// The edge that skips a rank goes around the node in that rank, not
    /// through it.
    #[test]
    fn an_edge_goes_around_a_node_in_its_way() {
        let graph = crate::read("flowchart TB\n  a --> b\n  b --> c\n  a --> c")
            .unwrap()
            .graph;
        let mut flow = graph.to_flow(&Look::default()).unwrap();
        refresh(&mut flow);
        let b = Cells::of(&flow.node_bounds("b").unwrap());
        let skip = flow
            .edges()
            .iter()
            .find(|e| e.source == "a" && e.target == "c")
            .unwrap();
        let path = skip.content.route.as_ref().unwrap().path.as_ref().unwrap();
        for pair in path.points.windows(2) {
            let (p, q) = (pair[0], pair[1]);
            let segment = Cells {
                x0: p.x.min(q.x).floor() as i32,
                y0: p.y.min(q.y).floor() as i32,
                x1: p.x.max(q.x).floor() as i32 + 1,
                y1: p.y.max(q.y).floor() as i32 + 1,
            };
            assert!(!segment.overlaps(&b), "{segment:?} crosses b at {b:?}");
        }
    }

    /// Where the nodes are decides the routes, so a node moved away and back
    /// leaves every edge as it was.
    #[test]
    fn a_node_moved_away_and_back_leaves_its_edges_as_they_were() {
        let graph =
            crate::read("flowchart TB\n  a --> b\n  b --> c\n  a --> c\n  a --> d\n  d --> c")
                .unwrap()
                .graph;
        let mut flow = graph.to_flow(&Look::default()).unwrap();
        let paths = |flow: &mut Flow| {
            refresh(flow);
            flow.edges()
                .iter()
                .map(|e| e.content.route.as_ref().and_then(|r| r.path.clone()))
                .collect::<Vec<_>>()
        };
        let before = paths(&mut flow);
        let at = flow.node("b").unwrap().position;
        flow.set_node_position("b", Position::new(at.x + 15.0, at.y + 2.0));
        assert_ne!(paths(&mut flow), before);
        flow.set_node_position("b", at);
        assert_eq!(paths(&mut flow), before);
    }

    /// An edge whose nodes moved since the last route draws its plain line
    /// rather than a route searched for somewhere else.
    #[test]
    fn a_route_holds_only_for_the_boxes_it_was_found_between() {
        let graph = crate::read("flowchart LR\n  a --> b").unwrap().graph;
        let mut flow = graph.to_flow(&Look::default()).unwrap();
        refresh(&mut flow);
        let edge = &flow.edges()[0];
        let source = flow.node_bounds("a").unwrap();
        let mut target = flow.node_bounds("b").unwrap();
        target.position.y += 9.0;
        let ctx = EdgePathContext {
            from: source.center(),
            to: target.center(),
            source_position: HandlePosition::Right,
            target_position: HandlePosition::Left,
            source_bounds: source,
            target_bounds: Some(target),
        };
        assert_eq!(
            edge.content.compute_path(&ctx),
            edge.content.floating.compute_path(&ctx)
        );
    }

    #[test]
    fn labels_land_clear_of_nodes_and_of_each_other() {
        let text = drawn(
            "flowchart TB\n  a --> |frames on stdout| b\n  a --> |control file| b\n  \
             b --> c\n  a --> |skip| c",
        );
        for label in ["frames on stdout", "control file", "skip"] {
            assert!(text.contains(label), "{label} is not whole in\n{text}");
        }
    }
}

/// The corpus in `corpus/`, drawn and checked for what makes a drawing
/// wrong, and measured for what makes one better or worse.
#[cfg(test)]
mod corpus {
    use super::*;
    use crate::graph::Look;

    /// What is wrong with a drawing, which no graph should have, and what
    /// it costs, which a change should not raise without reason.
    #[derive(Debug, Default)]
    struct Measured {
        /// Cells of an edge inside a node it does not join.
        through_node: usize,
        /// Labels over a node, or over another label.
        label_over_node: usize,
        label_over_label: usize,
        /// Two nodes overlapping, neither holding the other.
        overlapping: usize,
        /// Node labels wider than their box.
        cut_labels: usize,
        /// Edges drawn without a route around the nodes.
        unrouted: usize,
        /// Cells where two edges cross, and where two run along each other.
        crossings: usize,
        shared: usize,
        /// Turns, over every edge.
        bends: usize,
        /// Label cells over another edge's line, which the label cuts.
        label_over_edge: usize,
        /// Labels with another edge's line in the cell just before or after
        /// them on a row, where the two read as one.
        label_touching: usize,
        /// Labels the placer's strictest rules found no place for, placed
        /// by a later, looser step.
        label_relaxed: usize,
        columns: u16,
        rows: u16,
    }

    impl Measured {
        fn defects(&self) -> usize {
            self.through_node
                + self.label_over_node
                + self.label_over_label
                + self.overlapping
                + self.cut_labels
                + self.unrouted
        }
    }

    fn graphs() -> Vec<(String, String)> {
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/corpus");
        let mut graphs: Vec<(String, String)> = std::fs::read_dir(dir)
            .expect("the corpus")
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| p.extension().is_some_and(|x| x == "mmd"))
            .map(|p| {
                let name = p.file_stem().unwrap().to_string_lossy().to_string();
                (name, std::fs::read_to_string(&p).unwrap())
            })
            .collect();
        graphs.sort();
        graphs
    }

    /// The cells a path of axis-aligned segments passes through, each with
    /// whether it runs across there (bit 0) or down (bit 1).
    fn cells_of(path: &Path) -> Vec<((i32, i32), u8)> {
        let mut out = Vec::new();
        for pair in path.points.windows(2) {
            let (a, b) = (pair[0], pair[1]);
            let (x0, y0) = (a.x.floor() as i32, a.y.floor() as i32);
            let (x1, y1) = (b.x.floor() as i32, b.y.floor() as i32);
            let along = if y0 == y1 { 1 } else { 2 };
            let steps = (x1 - x0).abs().max((y1 - y0).abs());
            for i in 0..=steps {
                let t = |p: i32, q: i32| p + (q - p).signum() * i.min((q - p).abs());
                out.push(((t(x0, x1), t(y0, y1)), along));
            }
        }
        out
    }

    fn measure(source: &str) -> Measured {
        let graph = crate::read(source).unwrap().graph;
        let look = Look::default();
        // At the room a wide terminal gives, as a transcript draws it.
        let (flow, drawing) = crate::render::natural_within(&graph, &look, Some(150)).unwrap();
        let mut m = Measured {
            columns: drawing.area.width,
            rows: drawing.area.height,
            ..Measured::default()
        };

        let groups: HashSet<&str> = flow
            .nodes()
            .filter_map(|n| n.parent_id.as_deref())
            .collect();
        let boxes: Vec<(&str, Cells)> = flow
            .nodes()
            .filter(|n| !groups.contains(n.id.as_str()))
            .filter_map(|n| Some((n.id.as_str(), Cells::of(&flow.node_bounds(&n.id)?))))
            .collect();
        let held_by = |child: &str, group: &str| {
            let mut at = flow
                .nodes()
                .find(|n| n.id == child)
                .and_then(|n| n.parent_id.clone());
            while let Some(p) = at {
                if p == group {
                    return true;
                }
                at = flow
                    .nodes()
                    .find(|n| n.id == p)
                    .and_then(|n| n.parent_id.clone());
            }
            false
        };

        let mut used: HashMap<(i32, i32), Vec<(usize, u8)>> = HashMap::new();
        let mut labels: Vec<(usize, Cells)> = Vec::new();
        for (i, edge) in flow.edges().iter().enumerate() {
            let Some(path) = edge.content.route.as_ref().and_then(|r| r.path.as_ref()) else {
                m.unrouted += 1;
                continue;
            };
            if edge
                .content
                .route
                .as_ref()
                .is_some_and(|r| r.label_step > 1)
            {
                m.label_relaxed += 1;
            }
            let cells = cells_of(path);
            m.bends += cells.windows(2).filter(|w| w[0].1 != w[1].1).count();
            for &(cell, along) in &cells {
                if boxes
                    .iter()
                    .any(|(id, b)| *id != edge.source && *id != edge.target && b.contains(cell))
                {
                    m.through_node += 1;
                }
                let at = used.entry(cell).or_default();
                if !at.iter().any(|(e, _)| *e == i) {
                    at.push((i, along));
                }
            }
            if let Some(label) = edge.label.as_deref() {
                let width = label.lines().map(crate::graph::columns).max().unwrap_or(0) as i32;
                let height = label.lines().count().max(1) as i32;
                let (x, y) = (path.label_position.x as i32, path.label_position.y as i32);
                let (x0, y0) = (x - width / 2, y - height / 2);
                labels.push((
                    i,
                    Cells {
                        x0,
                        y0,
                        x1: x0 + width,
                        y1: y0 + height,
                    },
                ));
            }
        }
        for at in used.values().filter(|at| at.len() > 1) {
            if at.iter().any(|(_, a)| *a == 1) && at.iter().any(|(_, a)| *a == 2) {
                m.crossings += 1;
            } else {
                m.shared += 1;
            }
        }
        let others = |edge: usize, cell: (i32, i32)| {
            used.get(&cell)
                .is_some_and(|at| at.iter().any(|(e, _)| *e != edge))
        };
        for (i, (edge, l)) in labels.iter().enumerate() {
            m.label_over_node += boxes.iter().filter(|(_, b)| b.overlaps(l)).count();
            m.label_over_label += labels[i + 1..]
                .iter()
                .filter(|(_, o)| o.overlaps(l))
                .count();
            let n = (l.y0..l.y1)
                .flat_map(|y| (l.x0..l.x1).map(move |x| (x, y)))
                .filter(|&c| others(*edge, c))
                .count();
            m.label_over_edge += n;
            if (l.y0..l.y1).any(|y| others(*edge, (l.x0 - 1, y)) || others(*edge, (l.x1, y))) {
                m.label_touching += 1;
            }
        }

        let all: Vec<_> = flow.nodes().collect();
        for (i, a) in all.iter().enumerate() {
            for b in &all[i + 1..] {
                if held_by(&a.id, &b.id) || held_by(&b.id, &a.id) {
                    continue;
                }
                let (x, y) = (
                    flow.node_bounds(&a.id).unwrap(),
                    flow.node_bounds(&b.id).unwrap(),
                );
                if Cells::of(&x).overlaps(&Cells::of(&y)) {
                    m.overlapping += 1;
                }
            }
            let room = flow.node_bounds(&a.id).unwrap().width() as usize;
            let inset = if groups.contains(a.id.as_str()) { 3 } else { 2 };
            let widest = a
                .content
                .text
                .lines
                .iter()
                .map(|l| l.width())
                .max()
                .unwrap_or(0);
            if widest + inset > room {
                m.cut_labels += 1;
            }
        }
        m
    }

    /// A graph opened in the pane draws as the transcript drew it: the same
    /// routes and the same labels, whatever the pane's size, since both
    /// route the same flow and only frame it differently.
    #[test]
    fn the_pane_opens_on_the_drawing_the_transcript_showed() {
        let look = Look::default();
        // Each edge's path, points and label place, as text to compare.
        let routes = |flow: &Flow| -> Vec<String> {
            flow.edges()
                .iter()
                .map(|e| {
                    let path = e.content.route.as_ref().and_then(|r| r.path.as_ref());
                    format!("{} {path:?}", e.id)
                })
                .collect()
        };
        for (name, source) in graphs() {
            let graph = crate::read(&source).unwrap().graph;
            let (mut transcript, _) =
                crate::render::natural_within(&graph, &look, Some(150)).unwrap();
            crate::render::natural(&mut transcript, &look).unwrap();
            let (mut pane, _) = crate::render::natural_within(&graph, &look, Some(150)).unwrap();
            crate::render::in_area_with_strip(&mut pane, 70, 40, None, &[]);
            assert_eq!(routes(&transcript), routes(&pane), "{name}");
        }
    }

    /// Every graph in the corpus draws with nothing wrong with it.
    #[test]
    fn the_corpus_draws_without_defects() {
        let wrong: Vec<String> = graphs()
            .into_iter()
            .filter_map(|(name, source)| {
                let m = measure(&source);
                (m.defects() > 0).then(|| format!("{name}: {m:?}"))
            })
            .collect();
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    }

    /// The soft measures, one row a graph, for comparing a change with what
    /// came before it.
    #[test]
    #[ignore]
    fn corpus_report() {
        println!(
            "{:<26} {:>8} {:>6} {:>6} {:>6} {:>6} {:>7} {:>7} {:>7}",
            "graph", "size", "bends", "cross", "shared", "l-cut", "l-touch", "relaxed", "defects"
        );
        let mut total = Measured::default();
        for (name, source) in graphs() {
            let m = measure(&source);
            println!(
                "{name:<26} {:>8} {:>6} {:>6} {:>6} {:>6} {:>7} {:>7} {:>7}",
                format!("{}x{}", m.columns, m.rows),
                m.bends,
                m.crossings,
                m.shared,
                m.label_over_edge,
                m.label_touching,
                m.label_relaxed,
                m.defects()
            );
            total.bends += m.bends;
            total.crossings += m.crossings;
            total.shared += m.shared;
            total.label_over_edge += m.label_over_edge;
            total.label_touching += m.label_touching;
            total.label_relaxed += m.label_relaxed;
            total.columns += m.columns;
            total.rows += m.rows;
        }
        println!(
            "{:<26} {:>8} {:>6} {:>6} {:>6} {:>6} {:>7} {:>7}",
            "total",
            format!("{}x{}", total.columns, total.rows),
            total.bends,
            total.crossings,
            total.shared,
            total.label_over_edge,
            total.label_touching,
            total.label_relaxed
        );
    }
}
