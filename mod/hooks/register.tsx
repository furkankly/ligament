import {
  type EngineInterface,
  type PluginOptions,
  type Register,
  type RenderElement,
  type SessionMessage,
} from 'claude-code'

import type { CanvasPost, CanvasProps } from './canvas'
import { control, unseen, type Control } from './control'
import {
  canvasColumns,
  canvasRows,
  fits,
  kindFor,
  readChildLine,
  readFrame,
  TEXT_MAX,
  wheelLines,
  wholeLines,
  type CanvasFrame,
  type Drawn,
  type Frame,
} from './frames'
import {
  compactedTexts,
  GRAPH_LINE,
  mayFence,
  mayRefer,
  NAMES_A_PARENT,
  requestTexts,
  type Said,
} from './said'
import {
  carriedToast,
  fillToast,
  GONE_HERE,
  listing,
  openedLine as lineFor,
  outOfStep,
  paneTitle,
  readDescribed,
  storedOf,
  versionLine,
  type Described,
  type Fill,
  type Listed,
  type Shown,
  type Stored,
} from './words'

// A fenced node-link graph in a message, drawn instead of left as source. The
// model decides *when*, a fence says *what*, and ligament decides where every
// box and line goes.
//
// Here are the hooks, and whatever asks the engine or the host for something.
// What only reads what it is handed is beside this file, tested as it is:
//
//   said.ts     what the conversation says, as the engine is handed it
//   words.ts    what ligament says, and how it reads the engine's answers
//   frames.ts   a drawing as the engine hands it over, and whether it fits
//   control.ts  the lines a canvas child is sent on its socket
//   canvas.tsx  the overlay on the picture, which takes the pointer and keys
//
// Two drawings of one layout, because the element tables differ. `Raster` is
// the terminal's alone: a grid of cells, each with its own colours. Everywhere
// else the same graph goes into `Code`, monospace on every surface, which keeps
// the box drawing and loses the colour.

/**
 * A desktop cell's height over its width: its code font's line height over
 * its advance. The desktop lays a tree out in those cells, and only an `Svg`
 * has a size in pixels, so a picture made to fill a box of rows has to be
 * drawn in these proportions; no API reports them. Read off two screenshots,
 * 10.1 by 24.5 CSS pixels in one window and about 7.3 by 17.7 in another,
 * which disagree on every size and agree on this.
 */
const DESKTOP_CELL_ASPECT = 2.43

/**
 * Glyphs of the desktop's `mono` text to one of its cells: the text is set
 * narrower than the cell a pane's width is counted in, so a frame of as many
 * columns as cells stops short of the pane's edge, and a click lands left of
 * where it was aimed. No API reports either width. Two screenshots bound it:
 * 83 cells in 1606 pixels with glyphs of 18.47, and 74 in 1117 with glyphs of
 * 14.26, a pane being up to a cell wider than its count, give 1.0447 to
 * 1.0476 (2026-11-23).
 */
const DESKTOP_GLYPHS_PER_CELL = 1.046

/** Columns to assume when the surface does not say how wide it is. */
const FALLBACK_COLUMNS = 80

/**
 * The renderer, unless the `binary` option names another. A default here and
 * not only in the manifest: nothing promises an unset option arrives.
 */
const DEFAULT_BINARY = 'ligament'

/** The pane the canvas draws in. */
const PANE = 'ligament'

/** Rows the legend takes under the graph: its hint, then its buttons. */
const LEGEND_ROWS = 2

/**
 * A run of a message as the engine cuts it: prose, or a graph fence with its
 * body and what its opening line says. Joined, the pieces are the text.
 */
type Piece =
  | { kind: 'prose'; text: string }
  | { kind: 'graph'; fence: string; body: string; version?: string; parent?: string }

/**
 * How many entries each cache holds before it forgets its oldest. Every entry
 * is a function of its key, so forgetting one costs a spawn, never an answer;
 * the cap only bounds memory, since a cells or SVG frame can run to 128 KB.
 * A few hundred is more graphs than a session draws, so in practice nothing
 * is forgotten but in a long one.
 */
const CACHE_MAX = 256

/**
 * Sets `key` in a cache, as the newest entry, and forgets the oldest past
 * `CACHE_MAX`. A Map keeps insertion order, so the first key is the oldest.
 */
function remember<V>(cache: Map<string, V>, key: string, value: V) {
  cache.delete(key)
  cache.set(key, value)
  while (cache.size > CACHE_MAX) {
    const oldest = cache.keys().next().value
    if (oldest === undefined) break
    cache.delete(oldest)
  }
}

/**
 * Each text's pieces, by the text. The answer is a function of the text alone,
 * so it cannot go stale; only answers are kept, never a failure.
 */
const cut = new Map<string, Piece[]>()

/**
 * Texts cut into pieces by the engine, one call for all of them, so that what
 * is drawn and what is labelled are the same fences. Throws when the engine does not answer; a caller decides what
 * that costs.
 */
async function piecesOf($: EngineInterface, texts: string[]): Promise<Piece[][]> {
  const missing = [...new Set(texts.filter(t => mayFence(t) && !cut.has(t)))]
  if (missing.length > 0) {
    const { exitCode, stdout, stderr } = await $.process.run([binary, 'fences'], {
      stdin: JSON.stringify(missing),
      timeoutMs: 5000,
    })
    if (exitCode !== 0) throw new Error(`fences: exit ${exitCode}: ${stderr.trim().slice(0, 80)}`)
    const answers = JSON.parse(stdout) as Piece[][]
    missing.forEach((text, i) => {
      const pieces = answers[i]
      if (pieces !== undefined) remember(cut, text, pieces)
    })
  }
  return texts.map(text => (mayFence(text) ? cut.get(text) : undefined) ?? [{ kind: 'prose', text }])
}

/**
 * What the engine said about each source, by that source's raw text.
 *
 * A cache, not a record: every entry can be asked for again, and a reload
 * empties it with nothing lost. It exists because naming a graph takes a
 * parse and a render hook runs on every message: the hook spawns once per
 * graph, to draw it, and `frameFor` keeps the name from that same call.
 */
const described = new Map<string, Described>()

/**
 * What the freeze found about each reply it stored, by the text stored: a
 * dropped `parent=` is about one graph, said on that graph's line; a label in
 * the prose that names no version is about the message, said under it.
 */
const found = new Map<string, { version?: string; said: string }>()

/**
 * Asks the engine what a source is, spawning on a cache miss.
 *
 * For a command, a tool call or a canvas send. A render hook reads
 * `described` instead, which its own drawing has already filled.
 */
async function describe($: EngineInterface, source: string): Promise<Described | undefined> {
  const held = described.get(source)
  if (held !== undefined) return held
  try {
    const { exitCode, stdout } = await $.process.run([binary, 'hash'], {
      stdin: source,
      timeoutMs: 5000,
    })
    if (exitCode !== 0) return undefined
    const { said } = readDescribed(stdout)
    if (said !== undefined) remember(described, source, said)
    return said
  } catch {
    return undefined
  }
}

/**
 * Every version in the conversation, in the order first drawn, numbered by the
 * engine.
 *
 * The conversation is what the model reads, so a version a person can open,
 * list, fetch or name is one the model has too: a compaction takes the same
 * graphs from both, whether or not the session restarts after it. Read from
 * what the next request is built from, not the rows: a graph a compaction took
 * is still in the rows, and named it would reach the model as a label to
 * nothing. No index in front of it either: a second record answers for graphs
 * in prompts never sent, and outlives a compaction that forgot them.
 */
async function graphsIn($: EngineInterface): Promise<Stored[]> {
  try {
    const history = await conversationTexts($)
    const { exitCode, stdout } = await $.process.run([binary, 'lineage', '--list'], {
      stdin: JSON.stringify({ history }),
      timeoutMs: 5000,
    })
    if (exitCode !== 0) return []
    return (JSON.parse(stdout) as Listed[]).map(storedOf)
  } catch {
    // A transcript that will not answer costs the list, not the session.
    return []
  }
}

/**
 * What a word names in the conversation, as the engine resolves it: a label,
 * a graph's name alone for its newest version, or, given a message's `text`,
 * the version a line of it refers to. Nothing when the engine did not answer,
 * which is not the same as naming nothing.
 */
async function shownFor($: EngineInterface, ask: { word: string } | { text: string }): Promise<Shown | undefined> {
  try {
    const history = await conversationTexts($)
    const { exitCode, stdout } = await $.process.run([binary, 'lineage', '--show'], {
      stdin: JSON.stringify({ history, ...ask }),
      timeoutMs: 5000,
    })
    return exitCode === 0 ? (JSON.parse(stdout) as Shown) : undefined
  } catch {
    return undefined
  }
}

/**
 * Each message's pieces as the engine labels them against the conversation,
 * by the message's text: a memo of what the conversation says, never a second
 * record of it. Every labelled message on screen is drawn again on a redraw,
 * so an answer is kept until a row is appended, a compaction runs or a
 * session starts, when `forgetNumbered` empties it. Only answers are kept.
 */
const numbered = new Map<string, Piece[]>()

/** Counts the conversation's changes, so an answer about an older one is not kept. */
let conversation = 0

/** The call to the engine that is away, which the next waits for. */
let numbering: Promise<void> | undefined

/** The conversation changed: every label is asked for again. */
function forgetNumbered() {
  numbered.clear()
  conversation += 1
}

/** Whether a message's fences say a version at all. */
const claims = (parts: Piece[]) => parts.some(p => p.kind === 'graph' && p.version !== undefined)

/**
 * A message's pieces with each graph labelled as the conversation holds it,
 * which is the engine's to say (`ligament fences` given the conversation): a
 * fence's own `version=` is only its word. A message whose fences say no
 * version is not asked about, so a reply streaming in reads nothing. An
 * engine that does not answer leaves the fences' own words.
 *
 * One call answers for every message on hand that will ask: after a change
 * to the conversation each of them is drawn again, and would otherwise send
 * the whole conversation for itself.
 */
async function asNumbered($: EngineInterface, text: string, parts: Piece[]): Promise<Piece[]> {
  if (!claims(parts)) return parts
  while (numbering !== undefined) await numbering
  const held = numbered.get(text)
  if (held !== undefined) return held
  const others = [...cut].filter(([other, pieces]) => other !== text && claims(pieces) && !numbered.has(other))
  const texts = [text, ...others.map(([other]) => other)]
  const asked = conversation
  numbering = (async () => {
    try {
      const history = await conversationTexts($)
      const { exitCode, stdout } = await $.process.run([binary, 'fences'], {
        stdin: JSON.stringify({ texts, history }),
        timeoutMs: 5000,
      })
      if (exitCode !== 0 || asked !== conversation) return
      const answers = JSON.parse(stdout) as Piece[][]
      texts.forEach((each, i) => {
        const pieces = answers[i]
        if (pieces !== undefined) remember(numbered, each, pieces)
      })
    } catch {
      // A conversation that will not answer costs the labels, not the drawing.
    } finally {
      numbering = undefined
    }
  })()
  await numbering
  return numbered.get(text) ?? parts
}

/**
 * How the engine should draw, resolved once per load.
 *
 * The API exposes the host theme's *name* and nothing in a mod can see a
 * terminal's background, so one bit, light or dark, is all there is to pass.
 */
let look: { theme: string; maxLabel: number; fade?: string[]; canvas?: string } = {
  theme: 'dark',
  maxLabel: 18,
}

/**
 * The version this mod is, and the engine it shipped with: a test of the
 * engine's holds this line to the engine's own version.
 */
const VERSION = '0.1.1'

/**
 * Says so when the engine is not the one this mod shipped with, each session:
 * it may have been put right since the last.
 */
async function resolveVersion($: EngineInterface) {
  try {
    const answer = await $.process.run([binary, 'version', '--mod', VERSION], { timeoutMs: 5000 })
    const note = outOfStep(answer, VERSION)
    if (note !== undefined) $.ui.toast(note)
  } catch {
    // An engine that cannot be run is not one of another version.
  }
}

/** The engine's look flags, for any invocation. */
function lookArgs(): string[] {
  return ['--theme', look.theme, '--max-label', String(look.maxLabel)]
}

/**
 * ligament's own colours for the theme, as the engine names them: a version's
 * label is drawn here, in words, and the colours are the engine's to choose.
 * They are a fade, in steps, from one end of ligament's own colour to the other.
 */
async function resolveBrand($: EngineInterface) {
  try {
    const { exitCode, stdout } = await $.process.run([binary, 'look', '--theme', look.theme], {
      timeoutMs: 5000,
    })
    const steps = exitCode === 0 ? /^fade ((?:#[0-9a-f]{6} ?)+)$/m.exec(stdout)?.[1] : undefined
    look.fade = steps?.trim().split(' ')
    look.canvas = exitCode === 0 ? /^canvas (#[0-9a-f]{6})$/m.exec(stdout)?.[1] : undefined
  } catch {
    // An engine that will not say leaves the label as the host draws dim text.
    look.fade = undefined
    look.canvas = undefined
  }
}

/**
 * A version's label across the engine's fade, a step to a letter in order, and
 * the rest of its line dim.
 */
function labelled(Text: any, line: string, key?: string): RenderElement {
  const label = line.split(' · ')[0] ?? ''
  const steps = look.fade
  return (
    <Text key={key} wrap="truncate-end">
      {steps === undefined || steps.length === 0 ? (
        <Text bold dimColor>
          {label}
        </Text>
      ) : (
        [...label].map((letter, i) => (
          <Text key={`l${i}`} bold color={steps[Math.floor((i * steps.length) / label.length)]}>
            {letter}
          </Text>
        ))
      )}
      <Text dimColor>{line.slice(label.length)}</Text>
    </Text>
  )
}

/** Reads the host's theme, unless the plugin's option names one outright. */
async function resolveLook($: EngineInterface, options: PluginOptions) {
  // As the person set it: the range a label's width has is the engine's.
  if (typeof options.maxLabel === 'number' && Number.isFinite(options.maxLabel)) {
    look.maxLabel = options.maxLabel
  }
  const asked = typeof options.theme === 'string' ? options.theme : 'auto'
  if (asked === 'light' || asked === 'dark') {
    look.theme = asked
    return
  }
  try {
    const settings = (await $.settings.read()) as { theme?: unknown }
    const name = typeof settings.theme === 'string' ? settings.theme : ''
    // Theme names vary (`dark`, `light-ansi`, `dark-daltonized`); which half
    // they belong to is all that matters. `auto` follows a terminal background
    // nothing here can see, so it takes the host's own default, dark.
    look.theme = name === 'auto' ? 'dark' : name.includes('light') ? 'light' : 'dark'
  } catch {
    // A host that will not say keeps the default.
  }
}

/** Which version the open canvas came from, for the prompt it emits. */
let openedVersion: string | undefined
/**
 * That version as the pane names it above the picture: a graph's name alone
 * opens its newest, so the line says which one that was, or a person reading
 * `/graph login-flow` as its first version edits the wrong one unknowingly.
 */
let openedLine: string | undefined
/**
 * The line the canvas last wrote above a graph in the prompt, and the graph it
 * emitted, until the next send: only the mod knows which words in the prompt
 * box are its own, and `mend` numbers that line only while it is still exactly
 * this, and says so when the graph under it is no longer the one emitted.
 */
let filled: { line: string; graph: string } | undefined
/**
 * What of the open graph's mermaid the canvas does not hold, said under the
 * picture: a send gives back only what the canvas holds.
 */
let openedLeft: string | undefined

/**
 * The mark on a drawing unfurled from a label rather than carried in the
 * message, as a chat client unfurls a link. `↗` already reads as "from
 * elsewhere".
 */
const UNFURLED = '↗'

/**
 * The keys and gestures worth a cap under the picture, by the mode the engine
 * says the canvas is in: what is selected, or what is under way. Each row
 * fits a pane docked beside a 120-column transcript, 51 cells. The rest are
 * the engine's, behind `?`.
 */
type Hint = [key: string, does: string]

/** With nothing selected, and for a mode this table does not know. */
const GRAPH_HINTS: Hint[] = [
  ['click', 'select'],
  ['a', 'add'],
  ['s', 'send'],
]

/**
 * Hints that differ on the desktop. Enter after a letter is held back there
 * for about a second, and Tab is the app's own, walking its buttons, so what
 * ends a name there is ctrl+s or a press anywhere else (2026-11-23).
 */
const DESKTOP_HINTS: Record<string, Hint[]> = {
  editing: [
    ['ctrl+s', 'or click away: save'],
    ['ctrl+r', 'cancel'],
  ],
}

/**
 * The canvas's keys where the desktop's differ, for the engine to act on and
 * to list: no key selects the next, Tab being the app's own, and a name is
 * saved by ctrl+s before Enter.
 */
const DESKTOP_KEYS = ['--bind', 'select-next=', '--bind', 'save-name=ctrl+s,enter']

const HINTS: Record<string, Hint[]> = {
  graph: GRAPH_HINTS,
  node: [
    ['drag', 'move'],
    ['e', 'connect'],
    ['g', 'group'],
  ],
  group: [
    ['drag', 'move'],
    ['enter', 'rename'],
    ['del', 'ungroup'],
  ],
  edge: [
    ['enter', 'label'],
    ['r', 'reverse'],
    ['del', 'remove'],
  ],
  dragging: [['drop', 'into a group, or out of one']],
  editing: [
    ['enter', 'save'],
    ['ctrl+r', 'cancel'],
  ],
  several: [
    ['click', 'select or deselect'],
    ['g', 'group'],
    ['m', 'stop'],
  ],
}

/** The frame on screen, and its number, so the overlay can say which it draws. */
let frame: (CanvasFrame & { seq: number }) | undefined

/** The number the next frame gets. */
let frameSeq = 0

/**
 * What a desktop canvas is drawn as: text in the overlay's own cells, which
 * the pointer reports in, or SVG under it, scaled to them by
 * `DESKTOP_CELL_ASPECT`. Each leans on one measured proportion: text on
 * `DESKTOP_GLYPHS_PER_CELL` across, SVG on the cell's aspect down. Text is
 * the quicker to drag, patched a row at a time where an SVG is redrawn whole,
 * and the rows of its fills and lines stand a little apart; SVG is behind
 * `SHOWS_PICTURE_SWITCH`.
 */
let desktopPicture: 'runs' | 'svg' = 'runs'

/**
 * Whether the pane has the button that switches a desktop canvas between
 * the two. Hidden: text is the one a person is given, and the SVG stays here
 * to turn to should the desktop come to draw one as cheaply.
 */
const SHOWS_PICTURE_SWITCH = false

/**
 * Whether the overlay said it draws SVG itself, and the longest markup it is
 * handed: an overlay's tree is bounded at 100,000 characters, and a frame
 * past that is drawn under it, as before the overlay could.
 */
let overlayDrawsSvg = false
/** The overlay's word for it, as `canvas.tsx` posts it: a module of the page's, which shares no code with this one. */
const DRAWS_SVG = 'draws svg'
const OVERLAY_SVG_MOST = 90_000

/** Whether the overlay is what draws this frame. */
function isOverlays(shown: NonNullable<typeof frame>): boolean {
  if (shown.kind === 'runs') return true
  return shown.kind === 'svg' && overlayDrawsSvg && shown.picture.length <= OVERLAY_SVG_MOST
}

/** The source the open canvas was started on, to start again on a switch. */
let openSource: string | undefined


/**
 * The surface the pane last drew on, which decides what the child draws: cells
 * for a terminal's Raster, SVG for the desktop, which has no Raster.
 */
let canvasSurface = 'terminal'

/** The sender to the running child's socket, while one runs. */
let sender: Control | undefined

/**
 * A post names no machine: the socket is where it goes, and this only fills
 * the request's `Host`.
 */
const SOCKET_URL = 'http://ligament/'

/** The newest line passed on, by the overlay's own count. */
let overlaySeq = 0

/**
 * What the pane last drew at, and what the child has been told.
 *
 * A pane's body size is known only once it has drawn, so the canvas starts
 * when a render reports a real one, and `sent` turns a later change — someone
 * dragging the pane's edge — into a `resize`.
 */
let wanted = { columns: 0, rows: 0 }
let sent = { columns: 0, rows: 0 }

/**
 * The cells a filling overlay found it covers, which outranks the pane's body
 * size: on the desktop the two have disagreed, and the overlay's is the grid
 * the pointer reports in.
 */
let measured: { columns: number; rows: number } | undefined


/** The graph `/graph` opened, held until a real size is known to start it. */
let pending: string | undefined

/** How often the size the pane drew at is acted on. */
const SYNC_MS = 120

/** Stops the size watcher when the pane closes. */
let stopSync: (() => void) | undefined

/**
 * Starts the canvas once the pane has said how big it is, and passes on later
 * changes.
 *
 * On a timer because it cannot live in the render hook: a render hook that
 * writes a file invalidates the drawing, re-enters the hook and writes again.
 */
async function sync($: EngineInterface) {
  if (wanted.columns === 0 || wanted.rows === 0) return
  if (pending !== undefined && sender === undefined) {
    const source = pending
    pending = undefined
    sent = { ...wanted }
    void start($, source, wanted.columns, wanted.rows)
    return
  }
  if (sender !== undefined && (wanted.columns !== sent.columns || wanted.rows !== sent.rows)) {
    sent = { ...wanted }
    await send($, [`resize ${sent.columns} ${sent.rows}`])
  }
}

/** The engine to run: the `binary` option when it names one. */
let binary = DEFAULT_BINARY

/** What the canvas child said when it failed, shown in its pane. */
let canvasError = ''

/**
 * Frames by how they were asked for and from what. A graph is drawn at its
 * natural size and the width only decides whether it fits, so the source and
 * the kind are the whole key. Only what drew is kept: a cached failure would
 * make one bad call permanent for the session.
 */
const frames = new Map<string, Frame>()

/**
 * The room each graph was last drawn in, by source, so a canvas opened on it
 * lays it out the way round the transcript drew it.
 */
const drawnIn = new Map<string, number>()

/**
 * Ask the renderer for a fence, once per distinct source, kind and room.
 *
 * The room goes to the engine, which draws a graph too wide for it the other
 * way round as well and keeps the narrower: which way to draw is layout, so
 * the engine's. A picture scales to its column, so it is given none.
 */
async function frameFor(
  $: EngineInterface,
  source: string,
  kind: Frame['kind'],
  room?: number,
): Promise<Drawn> {
  const fit = kind === 'svg' || room === undefined ? [] : ['--columns', String(room)]
  if (fit.length > 0) remember(drawnIn, source, room as number)
  const key = `${kind}:${fit.join(' ')}:${source}`
  const cached = frames.get(key)
  if (cached !== undefined) return { frame: cached }

  let frame: Frame | undefined
  let error = 'no frame'
  try {
    const argv = [
      binary,
      'render',
      `--${kind === 'rows' ? 'text' : kind}`,
      '--hash',
      ...fit,
      ...lookArgs(),
    ]
    const { exitCode, stdout, stderr } = await $.process.run(argv, {
      stdin: source,
      timeoutMs: 5000,
    })
    // The header, then the picture: one parse answers all of it.
    const { said, body } = readDescribed(stdout)
    if (said !== undefined) remember(described, source, said)
    if (exitCode !== 0) {
      error = `exit ${exitCode}: ${(stderr || stdout).trim().slice(0, 80)}`
    } else {
      const read = readFrame(kind, body, said?.columns)
      frame = read.frame
      error = read.error ?? error
    }
  } catch (err) {
    error = `spawn failed: ${String(err).slice(0, 80)}`
  }
  if (frame === undefined) return { error }
  remember(frames, key, frame)
  return { frame }
}

/**
 * Whether the running child has stopped answering: no try of the last post
 * reached it. It is alive, since a child that ends ends the canvas, so the
 * pane says so in place of its hints; the lines go again with the next sent.
 */
let isStalled = false

/** Sends lines to the running child, if one runs. */
async function send($: EngineInterface, lines: readonly string[]) {
  const to = sender
  if (to === undefined) return
  const isHeld = await to.send(lines)
  if (to !== sender || isStalled === !isHeld) return
  isStalled = !isHeld
  $.ui.invalidate('ui.render')
}

/** What the overlay is handed for a frame: its grid, and the frame itself when it draws one. */
function overlayProps(shown: NonNullable<typeof frame>): CanvasProps {
  // The desktop's cells are measured, so a picture there fills the pane's
  // width; a terminal's are the cells the frame was drawn in.
  const fills = canvasSurface === 'desktop'
  const grid = { columns: shown.columns, rows: shown.rows, fills }
  if (shown.kind === 'runs') {
    const glyphsPerCell = fills ? DESKTOP_GLYPHS_PER_CELL : undefined
    return { ...grid, runs: shown.picture, seq: shown.seq, ground: look.canvas, glyphsPerCell }
  }
  return isOverlays(shown) ? { ...grid, svg: shown.picture, seq: shown.seq } : grid
}

/** Starts the open graph again, drawn the other way. */
async function switchPicture($: EngineInterface) {
  desktopPicture = desktopPicture === 'runs' ? 'svg' : 'runs'
  if (openSource === undefined) return
  if (sender !== undefined) await send($, ['quit'])
  frame = undefined
  pending = openSource
  $.ui.invalidate('ui.render')
}

/**
 * Paints a frame in place, falling back to a redraw when the size changed, or
 * the mode, which the hint under the picture says and a blit cannot reach.
 */
async function paint($: EngineInterface, next: NonNullable<typeof frame>) {
  const isSameSize = frame?.columns === next.columns && frame.rows === next.rows
  const isSameMode = frame?.mode === next.mode
  frame = next
  // Only a Raster can be blitted; any other frame is a redraw, or reaches the
  // overlay in reply to its next post, whichever comes first.
  if (isSameSize && isSameMode && next.kind === 'cells') {
    const { deny } = await $.ui.blit({ requestId: PANE, key: 'graph', cells: next.picture })
    if (deny === undefined) return
  }
  $.ui.invalidate('ui.render')
}

/**
 * Puts the graph a canvas emitted into the prompt.
 *
 * In full when the conversation holds no version with its content, because the
 * model needs it now and the message is the only durable copy: a canvas graph
 * is in no transcript until a message carries it. By label when it does,
 * because the label resolves from the earlier message and sending it twice is
 * duplication.
 *
 * Filled, not sent: the graph proposes, the person still speaks.
 */
async function fillPrompt($: EngineInterface, payload: string) {
  // The engine writes the prompt: it reads the line and the fence back when
  // the prompt is sent, and knows which version already holds this content.
  const { exitCode, stdout, stderr } = await $.process.run([binary, 'lineage', '--fill'], {
    stdin: JSON.stringify({ history: await conversationTexts($), emitted: payload, opened: openedVersion }),
    timeoutMs: 5000,
  })
  if (exitCode !== 0) {
    const why = stderr.trim().split('\n')[0]?.slice(0, 80) || 'the engine did not answer'
    $.ui.toast(`ligament: ${why}, so nothing was put in the prompt`)
    return
  }
  const fill = JSON.parse(stdout) as Fill
  const { isFilled } = await $.prompt.fill({ text: fill.text, mode: 'replace' })
  if (!isFilled) {
    // A dialog holds the prompt, or the surface has none: the edit stays on
    // the canvas, which stays open, to be sent again.
    $.ui.toast('ligament: the prompt could not take your edit — it is still on the canvas, send it again')
    return
  }
  filled = fill.filled
  $.ui.toast(fillToast(fill, openedVersion))
  // Closed, because the pane keeps the keys while it is open: the Enter that
  // sends the prompt would rename a node instead. No call hands them back.
  await closePane($)
}

/** A send that goes wrong costs that send, never the canvas the edit is on. */
async function filling($: EngineInterface, payload: string) {
  try {
    await fillPrompt($, payload)
  } catch (error) {
    $.ui.toast(`ligament: your edit was not put in the prompt — ${String(error).slice(0, 80)}`)
  }
}

/** The pane is going: the child stops, and with it the watcher that would start one. */
async function letChildGo($: EngineInterface) {
  stopSync?.()
  stopSync = undefined
  pending = undefined
  // `quit` lets the child exit on its own; the loop in `start` then cleans up.
  await send($, ['quit'])
}

/**
 * Closes the pane from the loop reading the child's output or from a button,
 * whose calls do not reach the `ui.close` hook: left to it, the child would poll
 * on behind a closed pane until the next `/graph`.
 */
async function closePane($: EngineInterface) {
  await letChildGo($)
  await $.ui.close({ id: PANE })
}

/**
 * Runs a canvas on `source` until it exits, painting every frame it writes.
 *
 * The loop is the child's life: leaving it kills the canvas, so it runs on
 * after the command that started it returns. Its socket lives in a
 * directory the child makes private to this user and says the path of, since
 * a host has nothing to make one with on every system, nor to remove one: the
 * child takes it away when it ends, and what one that was killed left, the
 * next does.
 */
async function start($: EngineInterface, source: string, columns: number, rows: number) {
  if (sender !== undefined) return
  frame = undefined
  canvasError = ''
  isStalled = false
  overlaySeq = 0
  sent = { columns, rows }
  // Made before there is a socket, so a line sent while the child starts
  // waits for it: nothing is posted until the child says it listens.
  let socketPath = ''
  const toChild = control({
    post: async body => (await $.http.fetch(SOCKET_URL, { method: 'POST', body, socketPath })).ok,
    sleep: ms => $.clock.sleep(ms),
  })
  sender = toChild
  const ended = () => {
    toChild.close()
    if (sender === toChild) sender = undefined
    frame = undefined
    $.ui.invalidate('ui.render')
  }

  let buffered = ''
  try {
    const child = $.process.spawn({
      argv: [
        binary,
        'canvas',
        '--columns',
        String(columns),
        '--rows',
        String(rows),
        ...(drawnIn.has(source) ? ['--fit', String(drawnIn.get(source))] : []),
        ...(canvasSurface === 'terminal'
          ? []
          : desktopPicture === 'runs'
            ? ['--runs']
            : ['--svg', '--cell-aspect', String(DESKTOP_CELL_ASPECT)]),
        ...(canvasSurface === 'desktop' ? DESKTOP_KEYS : []),
        ...lookArgs(),
      ],
      input: source,
    })
    for await (const { stream, text } of child) {
      if (stream === 'stderr') {
        canvasError = (canvasError + text).slice(-200)
        continue
      }
      const { lines, rest } = wholeLines(buffered + text)
      buffered = rest
      // Every graph the child emits is acted on. Of the frames, only the
      // newest is painted: the others are already behind the pointer.
      let newest: CanvasFrame | undefined
      for (const line of lines) {
        const said = readChildLine(line)
        if (said?.says === 'listening') {
          socketPath = said.socket
          toChild.listens()
        }
        else if (said?.says === 'emitted') await filling($, said.payload)
        else if (said?.says === 'close') await closePane($)
        else if (said?.says === 'frame') newest = said.frame
      }
      if (newest !== undefined) await paint($, { ...newest, seq: (frameSeq += 1) })
    }
  } catch (err) {
    canvasError = `canvas failed to start: ${String(err).slice(0, 120)}`
  }
  ended()
}

/** A drawn graph as the element its kind is drawn with. */
// eslint-disable-next-line @typescript-eslint/no-explicit-any -- as `draw`'s.
function elementFor($: EngineInterface, e: any, frame: Frame, key: string): RenderElement {
  if (frame.kind === 'cells') {
    const { Raster } = $.ui.resolve(e)
    return <Raster key={key} columns={frame.columns} rows={frame.rows} cells={frame.cells} />
  }
  if (frame.kind === 'svg') {
    const { Svg } = $.ui.resolve(e)
    return <Svg key={key} source={frame.svg} alt="graph" />
  }
  // No `language` and no `path`, so no highlighter tokenises box drawing.
  const { Code } = $.ui.resolve(e)
  return <Code key={key} source={frame.text} />
}

/**
 * The rest of a render: the plugins beneath, then the engine's own drawing.
 * One shape for the two message components and every surface; the engine
 * narrows on `surface` inside.
 */
// eslint-disable-next-line @typescript-eslint/no-explicit-any -- as `draw`'s.
type Shows = (e: any) => Promise<RenderElement>

/**
 * A message ligament did not draw, as the engine draws it, with a line under it
 * saying why: on the message it is about, where it stays, rather than on the
 * status line, which the next report takes.
 */
// eslint-disable-next-line @typescript-eslint/no-explicit-any -- as `draw`'s.
async function withNote($: EngineInterface, e: any, next: Shows, why: string) {
  const { Box, Text } = $.ui.resolve(e)
  return (
    <Box flexDirection="column">
      {await next(e)}
      <Text dimColor>{why}</Text>
    </Box>
  )
}

/**
 * Draws the fences in one message's text, whoever wrote it.
 *
 * Shared by the assistant's messages and the person's: a canvas fills the
 * prompt with the graph as mermaid, so a sent graph sits in their own message
 * and should read as a picture there too.
 */
// eslint-disable-next-line @typescript-eslint/no-explicit-any -- one shape for
// two components; the engine narrows on `surface` inside.
async function draw($: EngineInterface, e: any, next: Shows) {
  const text = e.props.text

  // The hot path, run for every message on every redraw: two scans and no
  // I/O before a message with neither a fence nor a version's line leaves.
  const hasFence = mayFence(text)
  if (!hasFence && !text.includes('graph ')) return next(e)

  // A message that names a version instead of carrying one: draw what it
  // names, so a prompt can be a reference and still read as a picture.
  const referred = hasFence || !mayRefer(text) ? undefined : await shownFor($, { text })
  const label = referred?.label
  if (label !== undefined) {
    // Each bail says why; a silent fall-through looks identical to the mod not
    // running.
    const named = referred?.version && storedOf(referred.version)
    const source = named?.source
    if (named === undefined || source === undefined) {
      return withNote($, e, next, `${label} is not in this conversation — ${GONE_HERE}`)
    }
    const room = e.viewport?.columns ?? FALLBACK_COLUMNS
    const { frame, error } = await frameFor($, source, kindFor(e.surface), room)
    if (frame === undefined) {
      return withNote($, e, next, `${label} not drawn — ${error}`)
    }
    if (!fits(frame, room)) {
      return withNote($, e, next, `${label} not drawn — too wide for this terminal`)
    }
    const { Box, Markdown, Text } = $.ui.resolve(e)
    return (
      <Box flexDirection="column">
        <Markdown key="said" text={text.trim()} />
        {/*
          Marked as unfurled, because this drawing is not part of what was
          sent: without the mark it reads as a pasted diagram the model is
          reading.
        */}
        <Text key="note" dimColor>
          {`${UNFURLED} ${versionLine(described.get(source) ?? { hash: '', about: '' }, named)}`}
        </Text>
        {elementFor($, e, frame, 'unfurled')}
      </Box>
    )
  }
  if (!hasFence) return next(e)

  let parts: Piece[]
  try {
    parts = (await piecesOf($, [text]))[0] ?? []
  } catch (error) {
    return withNote($, e, next, `not drawn — ${String(error)}`)
  }
  // A code block that is not a graph is the ordinary case, not worth a line.
  if (!parts.some(p => p.kind === 'graph')) return next(e)
  parts = await asNumbered($, text, parts)
  if (parts.some(p => p.kind === 'prose' && p.text.length > TEXT_MAX)) {
    $.ui.log('graph: a prose run past what Markdown takes', { to: 'debug' })
    return next(e)
  }

  const kind = kindFor(e.surface)
  const room = e.viewport?.columns ?? FALLBACK_COLUMNS
  const answers = await Promise.all(
    parts.map(async p =>
      p.kind === 'graph' ? await frameFor($, p.body, kind, room) : undefined,
    ),
  )
  const drawn = answers.map(a => a?.frame)
  // The titles came back with the frames, from the call that drew them.
  const saids = parts.map(p => (p.kind === 'graph' ? described.get(p.body) : undefined))
  const versions = parts.map(p => (p.kind === 'graph' ? p.version : undefined))
  const sizes = drawn
    .filter((f): f is Frame => f !== undefined)
    .map(f => (f.kind === 'cells' ? `${f.columns}x${f.rows}` : `${f.columns} wide`))
    .join(' ')
  if (!drawn.some(f => fits(f, room))) {
    const why = sizes ? 'too wide for this terminal' : answers.find(a => a?.error)?.error ?? 'nothing drew'
    return withNote($, e, next, `not drawn — ${why}`)
  }

  const { Box, Markdown, Text } = $.ui.resolve(e)
  const children: unknown[] = []
  parts.forEach((part, i) => {
    const frame = drawn[i]
    if (part.kind === 'graph' && fits(frame, room) && frame !== undefined) {
      // The version on its own line above the drawing, so the person can name
      // it to `/graph`, and beside it what the drawing leaves out of what was
      // written.
      const said = saids[i]
      const about = found.get(text)
      const line =
        said === undefined
          ? ''
          : versionLine(said, part, about?.version === part.version ? about?.said : undefined)
      if (line) {
        // Only a line that starts with a version has a label to colour.
        children.push(
          part.version === undefined ? (
            <Text key={`r${i}`} dimColor>
              {line}
            </Text>
          ) : (
            labelled(Text, line, `r${i}`)
          ),
        )
      }
      children.push(elementFor($, e, frame, `g${i}`))
      return
    }
    if (part.kind === 'graph') {
      // Too wide, or it did not parse: show the source, as the fence read.
      children.push(
        <Text key={`s${i}`} dimColor>
          {part.body.trimEnd()}
        </Text>,
      )
      return
    }
    const prose = part.text.trim()
    if (prose) children.push(<Markdown key={`p${i}`} text={prose} />)
  })

  const note = found.get(text)
  if (note !== undefined && note.version === undefined) {
    children.push(
      <Text key="found" dimColor>
        {note.said}
      </Text>,
    )
  }
  $.ui.log(
    `graph: drew ${sizes} as ${kind} in ${room} cols · ${versions.filter(v => v !== undefined).join(' ')}`,
    { to: 'debug' },
  )

  return <Box flexDirection="column">{children}</Box>
}

/**
 * A prompt with each graph that names a parent here numbered by the engine,
 * and the canvas's own line above it, while untouched, given the number too.
 * Nothing else changes. Anything that goes wrong sends the prompt as typed.
 * `again` is for a prompt numbered once already: the engine finds the line by
 * its shape, and its words still say whether the graph was edited by hand, so
 * only its number moves.
 */
async function mend(
  $: EngineInterface,
  text: string,
  history: Said[],
  filled?: { line: string; graph: string } | 'again',
): Promise<string> {
  const canvas = filled === 'again' ? { again: true } : { filled: filled?.line, canvas: filled?.graph }
  const { exitCode, stdout } = await $.process.run([binary, 'lineage', '--mend'], {
    stdin: JSON.stringify({ text, ...canvas, history }),
    timeoutMs: 5000,
  })
  if (exitCode !== 0) return text
  const mended = JSON.parse(stdout) as unknown
  return typeof mended === 'string' ? mended : text
}

/**
 * A prompt is numbered at Enter, but a reply being written then is stored
 * first, and may take that number. So it is numbered again where it joins the
 * conversation: the same number when nothing came between, the next one free
 * when something did, and the canvas's line, as `prompt.submit` left it, moves
 * with it.
 */
async function joining($: EngineInterface, e: any, next: (input: any) => any) {
  if (e.agentId !== undefined || e.message.isMeta) return next(e)
  const named = (block: { type: string; text?: unknown }) =>
    block.type === 'text' && typeof block.text === 'string' && NAMES_A_PARENT.test(block.text)
  if (!e.message.content.some(named)) return next(e)
  const history = await conversationTexts($)
  const content = []
  for (const block of e.message.content) {
    if (!named(block)) {
      content.push(block)
      continue
    }
    content.push({ ...block, text: await mend($, String(block.text), history, 'again') })
  }
  return next({ ...e, message: { ...e.message, content } })
}

/**
 * How long a reply waits for the conversation, which numbers its versions,
 * before it is stored as written. Reading the conversation from this hook
 * answers in about 2ms and the engine in about 7ms, so this only trips on a
 * stall; a `$` call's wait does not count against a hook's budget, so without
 * it a stall would hold the row.
 */
const FREEZE_MS = 2000

/** The conversation as the model reads it: its runs that may hold a fence. */
async function conversationTexts($: EngineInterface): Promise<Said[]> {
  return requestTexts(await $.session.messages({ as: 'api' })).filter(run => mayFence(run.text))
}

/**
 * Writes each version's label and exact parent into a reply before it is
 * stored, so the transcript holds every history exactly and the model never
 * numbers a version itself. Anything that goes wrong stores the reply as
 * written.
 */
async function freeze($: EngineInterface, history: Said[], text: string): Promise<string> {
  const { exitCode, stdout } = await $.process.run([binary, 'lineage', '--freeze'], {
    stdin: JSON.stringify({ history, text }),
    timeoutMs: 5000,
  })
  if (exitCode !== 0) return text
  const frozen = JSON.parse(stdout) as { text?: unknown; links?: unknown; unknown?: unknown }
  type Link = { version: string; parent?: string; unresolved?: string }
  const links = Array.isArray(frozen.links) ? (frozen.links as Link[]) : []
  const unknown = Array.isArray(frozen.unknown) ? (frozen.unknown as string[]) : []
  // What the engine found, the worst first, for the person, since the stored
  // fence no longer shows what was written: a `parent=` that named nothing
  // and was taken out; a label in the prose that names no version.
  const dropped = links.find(link => typeof link.unresolved === 'string')
  const stored = typeof frozen.text === 'string' ? frozen.text : text
  if (dropped) {
    remember(found, stored, {
      version: dropped.version,
      said: `parent=${dropped.unresolved} named no version, so this is a new graph`,
    })
  } else if (unknown.length > 0) {
    remember(found, stored, { said: `the reply names ${unknown.join(', ')}, which is no version in the conversation` })
  }
  return stored
}

/**
 * What `ligament lineage --carry` answers: the message, the versions that
 * went in and that did not fit, what to tell whoever writes the summary, and
 * how a carried message opens, which marks one already added.
 */
type Carried = { text: string; carried: string[]; dropped: string[]; note: string; lead: string }

/** What a compaction keeps of every graph, by `ligament lineage --carry`. */
async function carry($: EngineInterface, history: Said[]): Promise<Carried | undefined> {
  const { exitCode, stdout } = await $.process.run([binary, 'lineage', '--carry'], {
    stdin: JSON.stringify({ history }),
    timeoutMs: 5000,
  })
  if (exitCode !== 0) return undefined
  const carried = JSON.parse(stdout) as Partial<Carried>
  if (typeof carried.text !== 'string') return undefined
  return {
    text: carried.text,
    carried: carried.carried ?? [],
    dropped: carried.dropped ?? [],
    note: carried.note ?? '',
    lead: carried.lead ?? '',
  }
}

export const register: Register = (on, options) => {
  if (typeof options.binary === 'string' && options.binary) binary = options.binary
  const carrying = options.carry !== false

  on('ui.render', { component: 'UserMessage' }, async ($, e, next) => draw($, e, next))

  on('ui.render', { component: 'AssistantMessage' }, async ($, e, next) => draw($, e, next))

  // A subagent never saw the main conversation's
  // versions, so a parent there cannot be one of them.
  // Any row appended changes the conversation the drawings are labelled by.
  on('session.append', async ($, e, next) => {
    if (e.agentId === undefined) forgetNumbered()
    return next(e)
  })

  on('session.append', { door: 'response' }, async ($, e, next) => {
    if (e.agentId !== undefined) return next(e)
    const texts = (block: { type: string; text?: unknown }) =>
      block.type === 'text' && typeof block.text === 'string'
    const graphs = (block: { type: string; text?: unknown }) =>
      texts(block) && GRAPH_LINE.test(String(block.text))
    if (!e.message.content.some(graphs)) return next(e)
    // Every graph is numbered against the conversation: a new one needs a
    // name not taken, and one drawn again is the version it already was.
    const read = await Promise.race([
      conversationTexts($).catch(() => undefined),
      $.clock.sleep(FREEZE_MS).then(() => undefined),
    ])
    // Late, the reply is stored as written: a reply's fence with no `version=`
    // is numbered as the conversation is read, `parent=` and all, which is
    // what writing it in now would have done.
    if (read === undefined) {
      $.ui.log("ligament: this reply's graphs were stored without version labels — the conversation took too long to read")
      return next(e)
    }
    // Blocks earlier in this row are history for the later ones.
    const history: Said[] = [...read]
    const content = []
    for (const block of e.message.content) {
      if (!texts(block)) {
        content.push(block)
        continue
      }
      const text = String(block.text)
      const frozen = graphs(block) ? await freeze($, history, text).catch(() => text) : text
      history.push({ text: frozen, model: true })
      content.push({ ...block, text: frozen })
    }
    return next({ ...e, message: { ...e.message, content } })
  })
    // Whatever went wrong, the reply is stored as the model wrote it.
    .catch(($, e, next) => next(e))

  // A graph the canvas put in the prompt names the version it was opened
  // from, and is numbered here, as it is sent, so the transcript holds its
  // label as a reply's graph does. Here, before the prompt is recorded, is
  // where a prompt's words are changed: the fence's `version=`, and the
  // canvas's own line while it is untouched, never the person's words. A
  // command's line and a hidden prompt take no rewrite.
  on('prompt.submit', async ($, e, next) => {
    if (e.command !== undefined || e.isMeta) return next(e)
    // The canvas's line is for the prompt it filled, sent or not.
    const canvas = filled
    filled = undefined
    if (!NAMES_A_PARENT.test(e.text)) return next(e)
    const text = await mend($, e.text, await conversationTexts($), canvas)
    return next(text === e.text ? e : { ...e, text })
  })
    // Whatever went wrong, the prompt is sent as typed.
    .catch(($, e, next) => next(e))

  // It joins as its own row after the turn when the model only writes, and is
  // delivered into the turn past a tool call. Whatever went wrong, the prompt
  // is stored as `prompt.submit` left it.
  on('session.append', { door: 'prompt' }, joining).catch(($, e, next) => next(e))
  on('session.append', { door: 'delivery' }, async ($, e, next) =>
    e.message.name === 'queued_command' ? joining($, e, next) : next(e),
  ).catch(($, e, next) => next(e))

  // A compaction replaces the conversation, and with it every graph, which
  // `/graph`, the tool and a label read from the conversation alone. So the
  // engine's carry goes into what the transcript becomes, after the summary:
  // stored like any message, it survives a resume, and the next compaction
  // reads its rows back, with nothing kept anywhere but the conversation.
  // A subagent's graphs never reach the main conversation, and a precompute
  // is carried when the compaction it was made for installs it.
  on('session.compact', async ($, e, next) => {
    if (e.agentId !== undefined) return next(e)
    // Cleared again once core has made the compaction: its messages arrive by
    // this hook's answer, not as appended rows.
    forgetNumbered()
    if (!carrying) {
      const made = await next(e)
      forgetNumbered()
      return made
    }
    // Asked before the compaction, of the conversation it is about to
    // replace: with something to carry, the engine also says what to tell
    // whoever writes the summary.
    let carried: Carried | undefined
    let input = e
    try {
      const history = compactedTexts(e.messages)
      carried = history.length > 0 ? await carry($, history) : undefined
      if (carried?.text && carried.note) {
        const instructions = e.instructions ? `${e.instructions}\n\n${carried.note}` : carried.note
        input = { ...e, instructions }
      }
    } catch {
      carried = undefined
    }
    const result = await next(input)
    forgetNumbered()
    if (result.skip !== undefined || e.trigger === 'precompute' || !carried?.text) {
      return result
    }
    const { text, lead } = carried
    const went = carried
    // Whatever goes wrong from here, the compaction stands as core made it.
    try {
      const handles = new Set(e.messages.map(message => message.handle))
      const made = result.messages.filter(message => !handles.has(message.handle))
      if (lead && made.some(message => message.text.startsWith(lead))) return result
      if (made.length === 0) return result
      // After the summary and before any message core kept, which the
      // carried versions come before in the conversation.
      const kept = result.messages.findIndex(message => handles.has(message.handle))
      const at = kept === -1 ? result.messages.length : kept
      const message: SessionMessage = { role: 'user', text, toolUses: [] }
      $.ui.toast(carriedToast(went.carried.length, went.dropped.length))
      return {
        ...result,
        messages: [...result.messages.slice(0, at), message, ...result.messages.slice(at)],
      }
    } catch {
      return result
    }
  })

  on('session.start', async ($, e, next) => {
    forgetNumbered()
    await resolveLook($, options)
    await resolveBrand($)
    await resolveVersion($)

    // The other half of a reference: a graph travels in the message that
    // carries it, and this points back at one.
    await $.tool.register({
      name: 'graph',
      description:
        'Read a version of a graph this conversation drew, by the label shown above it ' +
        '(login-flow@2), or by the graph\'s name alone for its newest version (login-flow). ' +
        'Answers it as a mermaid fence whose opening line names the version it is and its parent. ' +
        'Called with no version, lists every version and its parent. ' +
        'Use it when a message refers to a graph you cannot see the whole of. ' +
        'To revise a graph, draw it again in a fence with `parent=` set to the version you edited.',
      inputSchema: {
        type: 'object',
        properties: {
          version: {
            type: 'string',
            description: 'A version such as `login-flow@2`, or a graph name such as `login-flow`.',
          },
        },
      },
    })

    await $.command.register({
      name: 'graph',
      description: 'Open the last graph of this conversation as an editable canvas',
      argumentHint: '[version | name | file | list | close]',
      immediate: true,
    })
    return next(e)
  })

  on('command.run', { command: 'graph' }, async ($, e) => {
    const arg = e.args.trim()
    if (arg === 'close') {
      await $.ui.close({ id: PANE })
      return {}
    }

    if (arg === 'list') return { text: listing(await graphsIn($)) }

    // A label opens that version, a graph's name its newest, a path a file,
    // and nothing the newest one that draws. Which of those a word is, the
    // engine says: a label that names nothing here is not tried as a path.
    const asked = await shownFor($, { word: arg })
    const stored = asked?.version && storedOf(asked.version)
    if (stored !== undefined && asked?.skipped?.length) {
      $.ui.toast(`ligament: ${asked.skipped.join(', ')} could not be drawn, so ${stored.version} is open`)
    }
    const source = stored?.source ?? (arg && asked?.label === undefined ? await $.fs.read(arg).catch(() => '') : '')
    if (!source) {
      if (arg) return { text: `no ${arg} in this conversation — /graph list shows the versions there are` }
      return { text: 'no graph in this conversation' }
    }
    openedVersion = stored?.version
    openedLine = stored === undefined ? undefined : lineFor(stored)

    // A canvas is panned, not scaled: it opens at the pane's size and the
    // person moves around inside it.
    const columns = canvasColumns(e.presentation.columns / 2 - 2)
    const rows = 20
    openedLeft = (await describe($, source))?.left
    await $.ui.open({
      id: PANE,
      title: stored === undefined ? arg || 'graph' : paneTitle(stored),
      focus: true,
      columns: columns + 2,
      rows: rows + LEGEND_ROWS + (openedLine ? 1 : 0) + 2,
    })
    // One canvas at a time: an open one is asked to quit, and the watcher
    // starts this graph once it has gone. The size asked for is a request;
    // what the pane gives is known once it has drawn.
    if (sender !== undefined) await send($, ['quit'])
    frame = undefined
    pending = source
    openSource = source
    wanted = { columns: 0, rows: 0 }
    measured = undefined
    stopSync?.()
    const timer = $.clock.every(SYNC_MS, () => void sync($))
    stopSync = () => timer.cancel()

    return {}
  })

  on('ui.render', { component: 'Pane', requestId: PANE }, async ($, e) => {
    if (e.surface !== 'terminal' && e.surface !== 'desktop') {
      const { Text } = $.ui.resolve(e)
      return <Text dimColor>the canvas draws in the terminal and the desktop app.</Text>
    }
    canvasSurface = e.surface
    const { Box, Button, Client, Text } = $.ui.resolve(e)

    // Recorded before anything else: this is the only place a real body size
    // exists. The hook records; the timer acts.
    // The legend is in the surface's own font, taller than a cell there.
    const around =
      LEGEND_ROWS + (openedLine ? 1 : 0) + (openedLeft ? 1 : 0) + (e.surface === 'desktop' ? 1 : 0)
    wanted = {
      columns: measured?.columns ?? canvasColumns(e.props.bodyColumns),
      rows: canvasRows(e.props.scroll.bodyRows, around),
    }

    if (frame === undefined) {
      const why = sender !== undefined || pending !== undefined ? 'starting…' : 'no graph open'
      return <Text dimColor>{canvasError || why}</Text>
    }

    const shown = frame
    const overlay = overlayProps(shown)
    // The child draws for the surface it started on. A pane that moved to the
    // other one shows why it is blank rather than a picture it cannot draw.
    let picture: RenderElement | null
    if (e.surface === 'terminal' && shown.kind === 'cells') {
      const { Raster } = $.ui.resolve(e)
      picture = <Raster key="graph" columns={shown.columns} rows={shown.rows} cells={shown.picture} />
    } else if (e.surface === 'desktop' && shown.kind === 'svg' && isOverlays(shown)) {
      picture = null
    } else if (e.surface === 'desktop' && shown.kind === 'svg') {
      // No size: the markup says it is far wider than any pane, so it draws
      // as wide as the slot and as tall as its proportions make it there.
      const { Svg } = $.ui.resolve(e)
      picture = <Svg key="graph" source={shown.picture} alt="graph canvas" />
    } else if (shown.kind === 'runs') {
      // The overlay draws it, in the cells it takes the pointer in: on the
      // desktop, and in a terminal for a frame a Raster cannot hold, one
      // with a character two cells wide in it.
      picture = null
    } else {
      return <Text dimColor>this canvas started on another surface — run /graph again here</Text>
    }
    // Every box here is laid out in cells, the desktop's too, so the picture
    // and the overlay are both given its rows: a picture with no rows of its
    // own takes one in the layout and paints past it, over whatever follows.
    // The box clips the picture to them should the proportions be off.
    const fills = overlay.fills
    return (
      <Box flexDirection="column" width={fills ? '100%' : undefined}>
        {/* In the body as well as the title, which a host may cut short. */}
        {openedLine ? labelled(Text, openedLine) : null}
        <Box
          position="relative"
          width={fills ? '100%' : shown.columns}
          height={shown.rows}
          overflow={fills ? 'hidden' : undefined}
        >
          {picture}
          <Box position="absolute" top={0} left={0} right={0} bottom={0}>
            <Client
              key="input"
              module="./canvas.tsx"
              props={overlay}
              width={fills ? '100%' : shown.columns}
              height={shown.rows}
            />
          </Box>
        </Box>
        {/* Not the status line, which is the transcript's and redraws as the
            pane narrows it. */}
        {openedLeft ? (
          <Text dimColor wrap="truncate-end">{`left out: ${openedLeft}`}</Text>
        ) : null}
        {/* A row of its own: beside the buttons a docked pane leaves it a dozen
            cells. The rest of the keys are the engine's, behind `?`. */}
        {isStalled ? (
          <Text color="warning" wrap="truncate-end">
            the canvas is not answering — q closes it, /graph opens it again
          </Text>
        ) : (
          <Text wrap="truncate-end">
            {((e.surface === 'desktop' ? DESKTOP_HINTS[shown.mode] : undefined) ?? HINTS[shown.mode] ?? GRAPH_HINTS).map(([key, does]) => (
              <Text key={key}>
                <Text backgroundColor="subtle" color="text">{` ${key} `}</Text>
                <Text dimColor>{` ${does}   `}</Text>
              </Text>
            ))}
          </Text>
        )}
        <Box flexDirection="row" columnGap={2}>
          {/* No hotkey: a hotkey is a digit or a lowercase letter, and every
              letter worth having is already the graph's. A key is drawn as a
              cap, the way the row above draws the ones that are only pressed. */}
          <Button key="keys" plain onPress={() => void send($, ['key ?'])}>
            <Text backgroundColor="subtle" color="text">{' ? '}</Text>
            <Text dimColor>{' keys'}</Text>
          </Button>
          {/* For a pointer with no wheel the pane hears, and for anyone who
              has not clicked the graph to give it the keys. */}
          <Button key="zoom-in" plain onPress={() => void send($, ['key +'])}>
            <Text backgroundColor="subtle" color="text">{' + '}</Text>
          </Button>
          <Button key="zoom-out" plain onPress={() => void send($, ['key -'])}>
            <Text backgroundColor="subtle" color="text">{' − '}</Text>
          </Button>
          <Button key="fit" plain onPress={() => void send($, ['key f'])}>
            <Text backgroundColor="subtle" color="text">{' f '}</Text>
            <Text dimColor>{' fit'}</Text>
          </Button>
          {e.surface === 'desktop' && SHOWS_PICTURE_SWITCH ? (
            <Button
              key="picture"
              hotkey="v"
              label={desktopPicture === 'runs' ? 'draw as svg' : 'draw as text'}
              plain
              dimColor
              onPress={() => void switchPicture($)}
            />
          ) : null}
          {/* As the host draws a Button with a hotkey, `q: close`: the letter is
              the pane's own to press, before a click has given the graph the keys. */}
          <Button
            key="close"
            hotkey="q"
            label="close"
            plain
            dimColor
            onPress={() => void closePane($)}
          />
        </Box>
      </Box>
    )
  })

  // The overlay's pointer and keys, passed on once each. Every numbered line
  // is sent, not only the newest: posts coalesce, and a dropped `down` is a
  // drag the engine never sees begin.
  on('ui.message', { requestId: PANE, element: 'input' }, async ($, e, next) => {
    const post = e.data as CanvasPost
    if (!Array.isArray(post?.lines)) return next(e)
    const passed = unseen(post.lines, overlaySeq)
    overlaySeq = passed.seen
    const fresh = passed.lines
    // The overlay's own size is for the size watcher, not the child.
    const size = fresh.findLast(line => line.startsWith('size '))
    if (size !== undefined) {
      const [, columns = 0, rows = 0] = size.split(' ').map(Number)
      measured = { columns: canvasColumns(columns), rows }
      wanted = { ...wanted, columns: measured.columns }
    }
    if (fresh.includes(DRAWS_SVG) && !overlayDrawsSvg) {
      overlayDrawsSvg = true
      $.ui.invalidate('ui.render')
    }
    const forChild = fresh.filter(line => !line.startsWith('size ') && line !== DRAWS_SVG)
    await send($, forChild)

    // A text frame newer than the one the overlay draws goes back as its next
    // props, without waiting on a redraw of the pane.
    const shown = frame
    if (shown !== undefined && isOverlays(shown) && (post.have ?? 0) < shown.seq) {
      await next(e)
      return { props: overlayProps(shown) }
    }
    return next(e)
  })

  // The wheel over the graph zooms it at the pointer instead of scrolling the
  // pane; answering keeps the pane where it is.
  // Escape hands the keys back to the prompt and never reaches the canvas, and
  // nothing says the canvas lost them. A key typed into the prompt while a name
  // is still open on the canvas is the first sign the person left it, so the
  // engine is told to give the name up: what Escape means everywhere else.
  on('prompt.edit', ($, e, next) => {
    if (sender !== undefined && frame?.isEditing) void send($, ['cancel'])
    return next(e)
  })

  on('ui.scroll', { requestId: PANE }, async ($, e, next) => {
    if (e.origin.kind !== 'person' || frame === undefined) return next(e)
    // The version's line, when there is one, sits above the graph.
    const above = openedLine ? 1 : 0
    const at = e.pointer && { column: e.pointer.column, row: e.pointer.row - above }
    const lines = wheelLines(e.by, at ?? undefined, frame)
    if (lines === undefined) return next(e)
    await send($, lines)

    return {}
  })

  on('tool.call', { tool: 'mcp__ligament__graph' }, async ($, e) => {
    const asked = (e as { version?: unknown }).version
    const word = typeof asked === 'string' ? asked.trim() : ''
    const shown = await shownFor($, { word })
    if (shown?.result !== undefined) return { result: shown.result }
    return { deny: shown?.deny ?? 'ligament could not read this conversation for its graphs; try again' }
  })

  on('ui.close', async ($, e, next) => {
    if (e.id === PANE) {
      await letChildGo($)
      // The next pane's overlay says so again.
      overlayDrawsSvg = false
    }
    return next(e)
  })
}
