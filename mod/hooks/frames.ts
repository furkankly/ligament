// A drawing as the engine hands it over, and whether it can be shown: reading
// the engine's answers and measuring them against the room there is. Nothing
// here spawns or draws.

/** What one `Markdown` or `Code` element takes. */
export const TEXT_MAX = 10000

/** What one `Svg` element takes. */
export const SVG_MAX = 131072

/**
 * A drawn graph: cells where a Raster can take them, SVG on the desktop, which
 * has no Raster, and rows everywhere else.
 */
export type Frame =
  | { kind: 'cells'; columns: number; rows: number; cells: string }
  | { kind: 'svg'; columns: number; svg: string }
  | { kind: 'rows'; columns: number; text: string }

/**
 * A fence drawn, or why it was not. The reason travels with the answer rather
 * than in a shared variable, because one message draws its fences at once.
 */
export type Drawn = { frame: Frame; error?: undefined } | { frame?: undefined; error: string }

/** Which drawing a surface takes. */
export function kindFor(surface: string): Frame['kind'] {
  if (surface === 'terminal') return 'cells'
  if (surface === 'desktop') return 'svg'
  return 'rows'
}

/**
 * The widest row of a drawn graph, in characters: its columns when no
 * character in it is wide, and what there is to go by when the engine did
 * not say.
 */
export function widthOf(text: string): number {
  return text.split('\n').reduce((w, line) => Math.max(w, [...line].length), 0)
}

/** Packed cells as `render --cells` writes them: `<columns> <rows> <base64>`, one line. */
const CELLS = /^(\d+) (\d+) ([A-Za-z0-9+/]+=*)$/

/**
 * The picture `render` answered, after its header, as a frame of `kind`.
 *
 * Asked for cells, the engine answers rows when a grid of cells cannot say
 * the drawing, a label in Chinese or an emoji being two cells wide: `columns`
 * is then the width it counted, and the frame is rows.
 */
export function readFrame(kind: Frame['kind'], body: string, columns?: number): Drawn {
  if (kind === 'svg') {
    const svg = body.trim()
    // The viewBox is ten units a column, which is all the width check needs.
    const columns = Number(svg.match(/viewBox="0 0 (\d+) /)?.[1]) / 10
    if (svg.startsWith('<svg') && Number.isInteger(columns)) return { frame: { kind, columns, svg } }
    return { error: 'the renderer answered no svg' }
  }
  const cells = kind === 'cells' ? body.trim().match(CELLS) : null
  if (cells) {
    return { frame: { kind: 'cells', columns: Number(cells[1]), rows: Number(cells[2]), cells: cells[3] ?? '' } }
  }
  // Rows where cells were asked for only when the engine says so, by saying
  // how wide they are: anything else there is an answer gone wrong.
  if (kind === 'cells' && columns === undefined) return { error: 'the renderer answered no cells' }
  const text = body.replace(/\n+$/, '')
  if (text) return { frame: { kind: 'rows', columns: columns ?? widthOf(text), text } }
  return { error: 'the renderer drew nothing' }
}

/** Whether this frame can be drawn in the room there is. */
export function fits(frame: Frame | undefined, room: number): boolean {
  if (frame === undefined) return false
  // A picture scales down to the column it is given; only its size is capped.
  if (frame.kind === 'svg') return frame.svg.length <= SVG_MAX
  if (frame.columns > room) return false
  return frame.kind === 'cells' || frame.text.length <= TEXT_MAX
}

/** One frame of an open canvas, as its child wrote it. */
export type CanvasFrame = {
  columns: number
  rows: number
  picture: string
  /** Packed cells for a `Raster`, SVG markup, or rows of styled text. */
  kind: 'cells' | 'svg' | 'runs'
  /**
   * From the engine, because only the flow knows whether `q` closes the pane
   * or is a letter typed into a name, and whether a press drags a node or
   * adds it to a selection. It picks the hint under the picture.
   */
  mode: string
  isEditing: boolean
}

/**
 * A line of a canvas child's output as a frame: `<columns> <rows> <mode>
 * <picture>`, the picture the rest of the line, since SVG markup has spaces
 * in it. Nothing for a line that is no frame.
 */
export function readCanvasFrame(line: string): CanvasFrame | undefined {
  const [c, r, mode] = line.split(' ', 3)
  const picture = line.split(' ').slice(3).join(' ').trim()
  const columns = Number(c)
  const rows = Number(r)
  if (!picture || !c || !r || !Number.isInteger(columns) || !Number.isInteger(rows)) return undefined
  return {
    columns,
    rows,
    picture,
    kind: picture.startsWith('<svg') ? 'svg' : picture.startsWith('[') ? 'runs' : 'cells',
    mode: mode ?? 'graph',
    isEditing: mode === 'editing',
  }
}

/** The fewest and the most columns a canvas is drawn in. */
const CANVAS_COLUMNS = [20, 512] as const

/** A width a canvas can be drawn in, nearest the one there is. */
export function canvasColumns(columns: number): number {
  return Math.max(CANVAS_COLUMNS[0], Math.min(CANVAS_COLUMNS[1], Math.round(columns)))
}

/**
 * The rows a canvas has in a pane's body: what is left under and over the
 * lines the pane draws around the picture, within what a canvas takes.
 */
export function canvasRows(bodyRows: number, around: number): number {
  return Math.max(4, Math.min(256, bodyRows - around))
}

/**
 * A wheel over the picture as the engine's pointer lines, a tick each and
 * four at most; nothing when the pointer is not over the picture, where the
 * wheel is the pane's to scroll by.
 */
export function wheelLines(
  by: number,
  at: { column: number; row: number } | undefined,
  frame: { columns: number; rows: number },
): string[] | undefined {
  if (at === undefined) return undefined
  const isOver = at.column >= 0 && at.row >= 0 && at.column < frame.columns && at.row < frame.rows
  if (!isOver) return undefined
  const kind = by < 0 ? 'scrollup' : 'scrolldown'
  const ticks = Math.min(4, Math.abs(by))
  return Array.from({ length: ticks }, () => `pointer ${kind} left ${at.column} ${at.row}`)
}

/** The whole lines of a child's output so far, and the part of a line left over. */
export function wholeLines(buffered: string): { lines: string[]; rest: string } {
  const end = buffered.lastIndexOf('\n')
  if (end < 0) return { lines: [], rest: buffered }
  return { lines: buffered.slice(0, end).split('\n'), rest: buffered.slice(end + 1) }
}

/** What a canvas child says on a line of its output. */
export type ChildLine =
  /** Its socket is there, at this path. */
  | { says: 'listening'; socket: string }
  /** On `s`: the graph as it now stands, and what changed, as JSON. */
  | { says: 'emitted'; payload: string }
  /** On `q`: the pane should close. */
  | { says: 'close' }
  | { says: 'frame'; frame: CanvasFrame }

/** A line of a canvas child's output, or nothing for one that says nothing. */
export function readChildLine(line: string): ChildLine | undefined {
  if (line.startsWith('listening ')) return { says: 'listening', socket: line.slice('listening '.length) }
  if (line === 'close') return { says: 'close' }
  if (line.startsWith('emitted ')) return { says: 'emitted', payload: line.slice('emitted '.length) }
  const frame = readCanvasFrame(line)
  return frame === undefined ? undefined : { says: 'frame', frame }
}
