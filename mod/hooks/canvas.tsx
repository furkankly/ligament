import type { ClientKeyEvent, ClientModule, ClientPointerEvent, RenderElement } from 'claude-code'

// A transparent region laid over the graph's Raster, which takes no input of
// its own: `Raster` is a leaf and a `Client`'s element table has no `Raster` in
// it, so the two cannot nest — but they can stack, the picture below and the
// pointer above.
//
// This turns an event into one line of the engine's input and posts it.
// That is the whole job. Nothing here tracks which button is held, assembles a
// gesture or decides when a drag has begun: the `Flow` on the other side of the
// pipe already knows, and a second opinion here would disagree with it.
//
// A post landing in the same frame as an undelivered one replaces it, so each
// carries the newest lines with their numbers and the hooks module appends the
// ones it has not seen.

/**
 * The grid the overlay covers. With `fills`, it takes the pane's width
 * instead, reports it as a `size` line, since only a laid-out region knows its
 * cells, and scales the pointer from its cells to the grid's, which the
 * picture under it is stretched across.
 */
export type CanvasProps = {
  columns: number
  rows: number
  fills?: boolean
  /**
   * The frame itself, as rows of `[text, fg, bg]` runs, when the overlay is
   * the picture as well: on the desktop, where its `mono` text is set in the
   * face the region's cells are measured in. `seq` numbers it.
   */
  runs?: string
  /**
   * The frame as SVG markup, when the overlay said it can draw one
   * (`DRAWS_SVG`): drawn here, a newer one comes back with the next post, as
   * a frame of runs does, where one drawn under the overlay waits on a redraw
   * of the whole pane.
   */
  svg?: string
  seq?: number
  /**
   * Glyphs of the frame's text to a cell of the region, where the two differ:
   * the grid asked for is that many times the cells the region has, so the
   * text reaches its right edge, and the pointer is scaled to it as to any
   * grid.
   */
  glyphsPerCell?: number
  /**
   * The colour the frame is painted on, as the engine names it. A row's text
   * colours its glyphs' height and a host may set rows further apart than
   * that, so the box behind them is given it, or the pane shows between rows.
   */
  ground?: string
}
export type CanvasLine = { seq: number; line: string }
/** Input lines, and which frame the overlay draws, so a newer one comes back. */
export type CanvasPost = { lines: CanvasLine[]; have?: number }

type Run = [text: string, fg: string, bg: string]

/**
 * What an overlay says once when its surface has an `Svg` to draw with. The
 * declared table has none, being the terminal's; the desktop's page takes one.
 */
const DRAWS_SVG = 'draws svg'

/** Lines each post carries. */
const KEPT = 32

/** How often a filling overlay checks the room it was given. */
const MEASURE_MS = 200

/**
 * How often an overlay that draws the frame asks for a newer one, and for how
 * many asks after the last input: frames follow input, so there is nothing to
 * ask for once it stops.
 */
const ASK_MS = 33
const ASKS_AFTER_INPUT = 45

/** Named keys a Client reports, as the engine's input lines name them. */
const KEYS: Record<string, string> = {
  up: 'up',
  down: 'down',
  left: 'left',
  right: 'right',
  return: 'enter',
  tab: 'tab',
  backspace: 'backspace',
  delete: 'delete',
  pageup: 'pageup',
  pagedown: 'pagedown',
  home: 'home',
  end: 'end',
  // A space may arrive as the character or under a name; accept every
  // spelling, or a node's title cannot hold two words.
  ' ': 'space',
  space: 'space',
  spacebar: 'space',
}

/** Modifier words the engine reads in any order. */
function mods(e: { ctrl?: true; shift?: true; alt?: true }): string {
  return [e.ctrl && 'ctrl', e.shift && 'shift', e.alt && 'alt'].filter(Boolean).join(' ')
}

/**
 * The pointer as a control line, or nothing the engine would act on.
 *
 * A move carries the button that is held — the surface says so — so a drag
 * needs no memory here. A move with no button is a hover, which a `Flow` has
 * nothing to say about, and sending one per cell would spend a frame on it.
 */
export function pointerLine(p: ClientPointerEvent, toGrid: (x: number, y: number) => string): string | undefined {
  // Held past the region's edge a move still arrives, with coordinates outside
  // it. Pin them: the engine reads cells, and there is no cell at -3.
  const at = toGrid(Math.max(0, p.x), Math.max(0, p.y))
  const action = p.type === 'down' ? 'down' : p.type === 'up' ? 'up' : 'drag'
  if (p.type !== 'down' && p.type !== 'up' && p.type !== 'move') return undefined
  if (p.button === undefined) return undefined
  return `pointer ${action} ${p.button} ${at} ${mods(p)}`.trimEnd()
}

export function keyLine(k: ClientKeyEvent): string | undefined {
  if (k.meta) return undefined
  // A paste arrives as one key holding the whole text. Sent as keys, its
  // letters would be commands outside a rename; as a paste, the canvas types
  // it into a title being renamed and ignores it otherwise.
  //
  // Keys typed fast arrive the same way, two or three to a piece, so the text
  // goes as it is: trimmed, `o ` would lose the space after a word, and two
  // spaces would be nothing at all. As a JSON string, since a control line is
  // split into words and would give two spaces back as one. A line break
  // becomes a space: a title is one line.
  if (KEYS[k.key] === undefined && [...k.key].length > 1 && !k.ctrl) {
    // A key the host has no name for, a function key, arrives as the bytes the
    // terminal sent for it: an escape and a code, which is nothing typed.
    if (k.key.startsWith('\u001b')) return undefined
    const text = k.key.replace(/[\u0000-\u001f\u007f]+/g, ' ')
    return text ? `paste ${JSON.stringify(text)}` : undefined
  }
  if (k.key === 'tab' && k.shift) return 'key backtab'
  const isTyped = KEYS[k.key] === undefined && [...k.key].length === 1
  const named = KEYS[k.key] ?? (isTyped ? k.key : undefined)
  // A typed character already says shift: `+` is `+`, not shift and `=`.
  const held = isTyped ? { ctrl: k.ctrl } : k
  return named === undefined ? undefined : `key ${named} ${mods(held)}`.trimEnd()
}

type CanvasState = {
  push: (line: string | undefined) => void
  /** The newest props, for the timers set up on the first call. */
  current: { props: CanvasProps }
}

/** The surface's `Svg`, where its page has one. */
function svgOf(elements: object): ((props: { source: string; alt: string }) => RenderElement) | undefined {
  return (elements as { Svg?: (props: { source: string; alt: string }) => RenderElement }).Svg
}

const Canvas: ClientModule<CanvasProps, CanvasState> = (props, surface) => {
  let state = surface.state
  if (state === undefined) {
    let seq = 0
    let lines: CanvasLine[] = []
    let asks = 0
    const current = { props }
    const push = (line: string | undefined) => {
      if (line === undefined) return
      asks = ASKS_AFTER_INPUT
      seq += 1
      // A drag step replaces the one before it: the engine wants where the
      // pointer is, not every cell it crossed.
      const last = lines.at(-1)?.line
      const isDragRun = last?.startsWith('pointer drag ') && line.startsWith('pointer drag ')
      lines = [...(isDragRun ? lines.slice(0, -1) : lines), { seq, line }].slice(-KEPT)
      surface.post({ lines, have: current.props.seq ?? 0 })
    }
    // The frame an input causes is drawn after the post that carried it, so
    // the overlay asks again for a while; the answer is its next props.
    surface.every(ASK_MS, () => {
      if ((current.props.runs ?? current.props.svg) === undefined || asks <= 0) return
      asks -= 1
      surface.post({ lines, have: current.props.seq ?? 0 })
    })
    surface.onKey(k => push(keyLine(k)))
    if (typeof svgOf(surface.elements) === 'function') push(DRAWS_SVG)
    if (props.fills) {
      let said = ''
      const measure = () => {
        if (surface.columns === 0 || surface.rows === 0) return
        const columns = Math.floor(surface.columns * (current.props.glyphsPerCell ?? 1))
        const size = `size ${columns} ${surface.rows}`
        if (size !== said) push((said = size))
      }
      surface.every(MEASURE_MS, measure)
    }
    state = { push, current }
    surface.setState(state)
  }
  state.current.props = props

  // Set on every call, so the grid a pointer is scaled to is the newest one.
  const { push } = state
  const scale = (cell: number, cells: number, grid: number) =>
    cells > 0 ? Math.min(grid - 1, Math.floor(((cell + 0.5) * grid) / cells)) : cell
  const toGrid = props.fills
    ? (x: number, y: number) =>
        `${scale(x, surface.columns, props.columns)} ${scale(y, surface.rows, props.rows)}`
    : (x: number, y: number) => `${x} ${y}`
  surface.onPointer(p => push(pointerLine(p, toGrid)))

  const { Box, Text } = surface.elements
  const Svg = svgOf(surface.elements)
  if (props.svg !== undefined && typeof Svg === 'function') {
    // No size: the markup says it is far wider than any pane, so it is drawn
    // as wide as the box and as tall as its proportions make it there.
    return Box({
      width: '100%',
      height: props.rows,
      overflow: 'hidden',
      children: Svg({ source: props.svg, alt: 'graph canvas' }),
    })
  }
  if (props.runs !== undefined) {
    let rows: Run[][] = []
    try {
      rows = JSON.parse(props.runs) as Run[][]
    } catch {
      rows = []
    }
    // `mono`: without it the desktop sets Text in its proportional face, and
    // a grid of box drawing comes apart.
    return Box({
      flexDirection: 'column',
      width: props.fills ? '100%' : props.columns,
      height: props.rows,
      overflow: 'hidden',
      backgroundColor: props.ground,
      children: rows.map(row =>
        Text({
          mono: true,
          wrap: 'truncate',
          children: row.length
            ? row.map(([text, fg, bg]) =>
                Text({ mono: true, color: fg || undefined, backgroundColor: bg || undefined, children: text }),
              )
            : ' ',
        }),
      ),
    })
  }
  return props.fills
    ? Box({ width: '100%', height: props.rows })
    : Box({ width: props.columns, height: props.rows })
}

export default Canvas
