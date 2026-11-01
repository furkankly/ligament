import {
  type EngineInterface,
  type PluginOptions,
  type Register,
  type ApiMessage,
  type RenderElement,
  type SessionMessage,
} from 'claude-code'

import type { CanvasPost, CanvasProps } from './canvas'

// A fenced node-link graph in a message, drawn instead of left as source. The
// model decides *when*, a fence says *what*, and ligament decides where every
// box and line goes.
//
// Two drawings of one layout, because the element tables differ. `Raster` is
// the terminal's alone: a grid of cells, each with its own colours. Everywhere
// else the same graph goes into `Code`, monospace on every surface, which keeps
// the box drawing and loses the colour.
//
// Every path out sets the status line, so a fence left as source says which
// path took it.

/**
 * Whether a text can hold a fence at all: the one test made here, so a message
 * with no fence never reaches the engine. Which runs are graphs is the
 * engine's to say (`ligament fences`).
 */
function mayFence(text: string): boolean {
  return text.includes('```') || text.includes('~~~')
}

/** What one `Markdown` or `Code` element takes. */
const TEXT_MAX = 10000

/** What one `Svg` element takes. */
const SVG_MAX = 131072

/**
 * A desktop cell's height over its width: its code font's line height over
 * its advance. The desktop lays a tree out in those cells, and only an `Svg`
 * has a size in pixels, so a picture made to fill a box of rows has to be
 * drawn in these proportions; no API reports them. Read off two screenshots,
 * 10.1 by 24.5 CSS pixels in one window and about 7.3 by 17.7 in another,
 * which disagree on every size and agree on this.
 */
const DESKTOP_CELL_ASPECT = 2.43

/** Columns to assume when the surface does not say how wide it is. */
const FALLBACK_COLUMNS = 80

/**
 * The renderer, unless the `binary` option names another. A default here and
 * not only in the manifest: nothing promises an unset option arrives.
 */
const DEFAULT_BINARY = 'ligament'

/** The pane the canvas draws in. */
const PANE = 'ligament'

/** Rows the legend takes under the graph. */
const LEGEND_ROWS = 1

/**
 * A graph under its hash.
 *
 * Hashes are what let a prompt carry a reference instead of a whole graph: the
 * message says what changed and which graph it was, and either end resolves
 * that to the thing itself — the person to a picture, the model through the
 * `graph` tool.
 */
type Stored = { hash: string; source: string; about: string; inPlan: boolean; parent?: string; title?: string }

/**
 * A run of a message as the engine cuts it: prose, or a graph fence with its
 * body and what its opening line says. Joined, the pieces are the text.
 */
type Piece =
  | { kind: 'prose'; text: string }
  | { kind: 'graph'; fence: string; body: string; parent?: string }

/**
 * Each text's pieces, by the text. The answer is a function of the text alone,
 * so it cannot go stale; only answers are kept, never a failure.
 */
const cut = new Map<string, Piece[]>()

/**
 * Texts cut into pieces by the engine, one call for all of them, so that what
 * is drawn, what is indexed under a hash and what is linked to a parent are the
 * same fences. Throws when the engine does not answer; a caller decides what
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
      if (pieces !== undefined) cut.set(text, pieces)
    })
  }
  return texts.map(text => (mayFence(text) ? cut.get(text) : undefined) ?? [{ kind: 'prose', text }])
}

/** The graph pieces of a text, in order. */
function graphsOf(pieces: Piece[]): Extract<Piece, { kind: 'graph' }>[] {
  return pieces.filter((p): p is Extract<Piece, { kind: 'graph' }> => p.kind === 'graph')
}

/**
 * The tool a plan is presented with. Its graphs answer to hashes like any
 * message's, so one can be opened and edited before the plan is approved.
 */
const PLAN_TOOL = 'ExitPlanMode'

/**
 * What plan mode's reminder gains: a plan's diagram goes in a fence, where it
 * is drawn, rather than drawn by hand.
 *
 * Said where plan mode reads, because the skill does not reach it: offered in
 * ten plans whose steps were not a line, it was loaded in none, while thirteen
 * of twenty such plans drew their steps by hand in box drawing, skill or not.
 * So this says the format, which the model lacked, and leaves *when* to it.
 * `TB` because a plan drawn `LR` measured 140 to 212 columns, and `TD` 41 to 81.
 */
const PLAN_DIAGRAMS =
  'When the plan\'s steps are not a straight line (some run in parallel, one waits on others, ' +
  'a step branches), show them as a ```mermaid block starting `flowchart TB` in the plan, not ' +
  'drawn by hand with box-drawing characters or ASCII arrows: the block is laid out and drawn ' +
  'for the user, who can open and edit it before approving. Title each node with the short ' +
  'name of its step. A plan that is a straight sequence needs no diagram; a numbered list is it.'

/** The plan a plan call presented. */
function planText(input: unknown): string {
  const plan = (input as { plan?: unknown } | undefined)?.plan
  return typeof plan === 'string' ? plan : ''
}

/** The text a tool result carries, whether it came as a string or as blocks. */
function resultText(content: unknown): string {
  if (typeof content === 'string') return content
  if (!Array.isArray(content)) return ''
  return content
    .map(block => (block?.type === 'text' && typeof block.text === 'string' ? block.text : ''))
    .join('\n')
}

/**
 * What the engine answers about a graph: its name, one line about it, and
 * what of the mermaid it left out of the drawing, if anything.
 */
type Described = { hash: string; about: string; title?: string; left?: string }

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
 * Asks the engine what a source is called and is, spawning on a cache miss.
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
    if (said !== undefined) described.set(source, said)
    return said
  } catch {
    return undefined
  }
}

/**
 * Reads the engine's answer: `hash <g…>` first, then `title <text>` when the
 * graph has one, `about <line>`, and `left <what>` when something was left
 * out; then, from `render --hash`, the picture.
 */
function readDescribed(stdout: string): { said?: Described; body: string } {
  const lines = stdout.split('\n')
  if (!lines[0]?.startsWith('hash ')) return { body: stdout }
  const said: Record<string, string> = {}
  let read = 0
  for (const line of lines) {
    const key = ['hash', 'title', 'about', 'left'].find(k => line.startsWith(`${k} `))
    if (key === undefined || said[key] !== undefined) break
    said[key] = line.slice(key.length + 1).trim()
    read += 1
  }
  const { hash, title, about, left } = said
  return { said: { hash: hash ?? '', title, about: about ?? '', left }, body: lines.slice(read).join('\n') }
}

/**
 * A version's hash as shown with its drawing: the hash first, as the word a
 * person gives `/graph`, then its title, then its parent, which the transcript
 * holds and the person otherwise never sees, then what the drawing left out.
 */
function hashLine(said: Described, version: { parent?: string } = {}): string {
  return [
    said.hash,
    said.title,
    version.parent === undefined
      ? undefined
      : version.parent.includes(',')
        ? `parents ${version.parent.split(',').join(', ')}`
        : `parent ${version.parent}`,
    said.left ? `left out: ${said.left}` : undefined,
  ]
    .filter(part => part !== undefined)
    .join(' · ')
}

/**
 * Every version in the conversation, newest last.
 *
 * The conversation is what the model reads, so a graph a person can open,
 * list, fetch or name is one the model has too: a compaction takes the same
 * graphs from both, whether or not the session restarts after it. `mayAsk`
 * says whether this caller may spawn to name a graph this load has not drawn
 * yet; without it, such a graph is skipped.
 */
async function graphsIn($: EngineInterface, mayAsk: boolean): Promise<Stored[]> {
  const found = new Map<string, Stored>()
  const keep = (said: Described, source: string, inPlan: boolean, parent?: string) => {
    const { hash, about, title } = said
    const already = found.get(hash)
    if (already === undefined) {
      found.set(hash, { hash, source, about, inPlan, parent, title })
    } else if (already.source === source) {
      // Drawn again without its parent, it keeps the one it first had.
      if (already.parent === undefined) already.parent = parent
    } else {
      // Two different graphs under one hash: rare, and worth catching, since
      // the alternative is the `graph` tool confidently answering the wrong one.
      ambiguous.add(hash)
    }
  }
  try {
    const runs = await conversationTexts($)
    const cuts = await piecesOf($, runs.map(run => run.text))
    for (const [i, { inPlan }] of runs.entries()) {
      for (const { body, parent } of graphsOf(cuts[i] ?? [])) {
        const said = mayAsk ? await describe($, body) : described.get(body)
        if (said !== undefined) keep(said, body, inPlan, parent)
      }
    }
  } catch {
    // A transcript that will not answer costs the list, not the session.
  }
  return [...found.values()]
}

/** Hashes that two different graphs in this conversation both answer to. */
const ambiguous = new Set<string>()

/**
 * Whether what the model reads already carries this graph, which decides
 * between sending the graph and sending its name. Read from what the next
 * request is built from, not the rows: a graph a compaction took is still in
 * the rows, and sent by name it would reach the model as a hash to nothing.
 *
 * On failure it answers no, so the graph goes in. A duplicate costs tokens; a
 * missing graph costs the turn.
 */
async function inConversation($: EngineInterface, hash: string): Promise<boolean> {
  try {
    const texts = (await conversationTexts($)).map(said => said.text)
    for (const pieces of await piecesOf($, texts)) {
      for (const { body } of graphsOf(pieces)) {
        if ((await describe($, body))?.hash === hash) return true
      }
    }
  } catch {
    // Unanswerable, so answer the safe way.
  }
  return false
}

/**
 * The source behind a hash, straight from the conversation.
 *
 * No index in front of it: a second record of what the conversation holds
 * answers for graphs in prompts never sent, and outlives a compaction that
 * forgot them.
 */
async function sourceFor(
  $: EngineInterface,
  hash: string,
  mayAsk: boolean,
): Promise<string | undefined> {
  return (await graphsIn($, mayAsk)).find(graph => graph.hash === hash)?.source
}

/**
 * What every path says when there is nothing to resolve.
 *
 * It names compaction because that is the surprising half: a compaction
 * carries each end, its parent and its first version, and any
 * other version drawn before it is not in this conversation any more. That is
 * the behaviour rather than a gap. A store that kept answering would resolve a
 * hash from an unrelated session, with none of the reasoning around it.
 */
const GONE = 'a version a /compact did not carry is not part of it'

const NONE = `no graph found in this conversation; ${GONE}`

/**
 * How the engine should draw, resolved once per load.
 *
 * The API exposes the host theme's *name* and nothing in a mod can see a
 * terminal's background, so one bit, light or dark, is all there is to pass.
 */
let look = { theme: 'dark', maxLabel: 18 }

/** The engine's look flags, for any invocation. */
function lookArgs(): string[] {
  return ['--theme', look.theme, '--max-label', String(look.maxLabel)]
}

/** Reads the host's theme, unless the plugin's option names one outright. */
async function resolveLook($: EngineInterface, options: PluginOptions) {
  if (typeof options.maxLabel === 'number' && options.maxLabel > 0) {
    look.maxLabel = Math.min(80, Math.max(6, Math.round(options.maxLabel)))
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

/** Which hash the open canvas came from, for the prompt it emits. */
let openedHash: string | undefined
/** The name that graph went by, which its edit goes on under. */
/**
 * The line the canvas last wrote above a graph in the prompt, until the next
 * send: only the mod knows which words in the prompt box are its own, and
 * `mend` corrects that line only while it is still exactly this.
 */
let filled: string | undefined
/**
 * What of the open graph's mermaid the canvas does not hold, said under the
 * picture: a send gives back only what the canvas holds.
 */
let openedLeft: string | undefined

/** Whether that graph is part of a plan, which the agent revises rather than answers. */
let openedInPlan = false

/** What a hash looks like on its own, so a path is not mistaken for one. */
const HASH_SHAPE = /^g[0-9a-f]{6}$/

/**
 * The mark on a drawing unfurled from a hash rather than carried in the
 * message, as a chat client unfurls a link. `↗` already reads as "from
 * elsewhere".
 */
const UNFURLED = '↗'

/** The line a message refers to a version by. */
const HASH_LINE = /^graph (g[0-9a-f]{6})\b/m

/**
 * The frame on screen.
 *
 * `isEditing` comes from the engine, because only the flow knows whether `q`
 * closes the pane or is a letter typed into a name.
 */
let frame:
  | {
      columns: number
      rows: number
      picture: string
      /** Packed cells for a `Raster`, SVG markup, or rows of styled text. */
      kind: 'cells' | 'svg' | 'runs'
      isEditing: boolean
      /** Counts frames, so the overlay can say which it already draws. */
      seq: number
    }
  | undefined

/** The number the next frame gets. */
let frameSeq = 0

/**
 * What a desktop canvas is drawn as: text in the overlay's own cells, which
 * the pointer reports in, or SVG under it, scaled to them by
 * `DESKTOP_CELL_ASPECT`. The overlay's text is `mono`, the face the desktop
 * measures its cells in, so text needs no proportion; SVG stays one key away
 * (`v`) to compare.
 */
let desktopPicture: 'runs' | 'svg' = 'runs'

/** The source the open canvas was started on, to start again on a switch. */
let openSource: string | undefined


/**
 * The surface the pane last drew on, which decides what the child draws: cells
 * for a terminal's Raster, SVG for the desktop, which has no Raster.
 */
let canvasSurface = 'terminal'

/**
 * The newest pointer line the overlay sent, shown under a desktop canvas so a
 * person can check where a click lands against where the picture says it
 * should. The desktop's cell size is not known from here; this is how to find
 * out.
 */
let lastPointer = ''

/**
 * The last wheel the pane heard, shown beside it: whether the desktop sends a
 * pane's wheel at all, and with a pointer, is not documented.
 */
let lastWheel = ''

/** Whether a canvas child is running; the loop ends with it. */
let isRunning = false

/** Where the child reads input, and the rolling log written there. */
let controlPath = ''
let controlSeq = 0
let controlLog: string[] = []

/** Lines the control file keeps. The child applies each once, by number. */
const LOG_KEPT = 64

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
  if (pending !== undefined && !isRunning) {
    const source = pending
    pending = undefined
    sent = { ...wanted }
    void start($, source, wanted.columns, wanted.rows)
    return
  }
  if (isRunning && (wanted.columns !== sent.columns || wanted.rows !== sent.rows)) {
    sent = { ...wanted }
    await send($, [`resize ${sent.columns} ${sent.rows}`])
  }
}

/**
 * A drawn graph: cells where a Raster can take them, SVG on the desktop, which
 * has no Raster, and rows everywhere else.
 */
type Frame =
  | { kind: 'cells'; columns: number; rows: number; cells: string }
  | { kind: 'svg'; columns: number; svg: string }
  | { kind: 'rows'; columns: number; text: string }

/** Which drawing a surface takes. */
function kindFor(surface: string): Frame['kind'] {
  if (surface === 'terminal') return 'cells'
  if (surface === 'desktop') return 'svg'
  return 'rows'
}

/** One piece of a block: prose as written, or a graph to draw. */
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

/** The widest row of a drawn graph, in columns. */
function widthOf(text: string): number {
  return text.split('\n').reduce((w, line) => Math.max(w, [...line].length), 0)
}

/**
 * A fence drawn, or why it was not. The reason travels with the answer rather
 * than in a shared variable, because one message draws its fences at once.
 */
type Drawn = { frame: Frame; error?: undefined } | { frame?: undefined; error: string }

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
  if (fit.length > 0) drawnIn.set(source, room as number)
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
    if (said !== undefined) described.set(source, said)
    if (exitCode !== 0) {
      error = `exit ${exitCode}: ${(stderr || stdout).trim().slice(0, 80)}`
    } else if (kind === 'svg') {
      const svg = body.trim()
      // The viewBox is ten units a column, which is all the width check needs.
      const columns = Number(svg.match(/viewBox="0 0 (\d+) /)?.[1]) / 10
      if (svg.startsWith('<svg') && Number.isInteger(columns)) {
        frame = { kind: 'svg', columns, svg }
      } else {
        error = 'the renderer answered no svg'
      }
    } else if (kind === 'cells') {
      const [c, r, cells] = body.trim().split(' ')
      const columns = Number(c)
      const rows = Number(r)
      if (cells && Number.isInteger(columns) && Number.isInteger(rows)) {
        frame = { kind: 'cells', columns, rows, cells }
      } else {
        error = 'the renderer answered no cells'
      }
    } else {
      const text = body.replace(/\n+$/, '')
      if (text) frame = { kind: 'rows', columns: widthOf(text), text }
      else error = 'the renderer drew nothing'
    }
  } catch (err) {
    error = `spawn failed: ${String(err).slice(0, 80)}`
  }
  if (frame === undefined) return { error }
  frames.set(key, frame)
  return { frame }
}

/** Appends lines to the control log the child polls, in one write. */
async function send($: EngineInterface, lines: readonly string[]) {
  if (!isRunning || !controlPath || lines.length === 0) return
  for (const line of lines) {
    controlSeq += 1
    controlLog.push(`${controlSeq} ${line}`)
  }
  controlLog = controlLog.slice(-LOG_KEPT)
  await $.fs.write(controlPath, controlLog.join('\n') + '\n')
}

/** What the overlay is handed for a frame: its grid, and the frame itself when it draws one. */
function overlayProps(shown: NonNullable<typeof frame>): CanvasProps {
  const fills = shown.kind !== 'cells'
  return shown.kind === 'runs'
    ? { columns: shown.columns, rows: shown.rows, fills, runs: shown.picture, seq: shown.seq }
    : { columns: shown.columns, rows: shown.rows, fills }
}

/** Starts the open graph again, drawn the other way. */
async function switchPicture($: EngineInterface) {
  desktopPicture = desktopPicture === 'runs' ? 'svg' : 'runs'
  if (openSource === undefined) return
  if (isRunning) await send($, ['quit'])
  frame = undefined
  pending = openSource
  $.ui.invalidate('ui.render')
}

/** Paints a frame in place, falling back to a redraw when the size changed. */
async function paint($: EngineInterface, next: NonNullable<typeof frame>) {
  const isSameSize = frame?.columns === next.columns && frame.rows === next.rows
  frame = next
  // Only a Raster can be blitted; any other frame is a redraw, or reaches the
  // overlay in reply to its next post, whichever comes first.
  if (isSameSize && next.kind === 'cells') {
    const { deny } = await $.ui.blit({ requestId: PANE, key: 'graph', cells: next.picture })
    if (deny === undefined) return
  }
  $.ui.invalidate('ui.render')
}

/**
 * Puts the graph a canvas emitted into the prompt.
 *
 * In full when the conversation has not seen it, because the model needs it
 * now and the message is the only durable copy: a canvas graph is in no
 * transcript until a message carries it. By name when it has, because the hash
 * resolves from the earlier message and sending it twice is duplication.
 *
 * Filled, not sent: the graph proposes, the person still speaks.
 */
async function fillPrompt($: EngineInterface, payload: string) {
  let emitted: { changes?: unknown; graph?: unknown }
  try {
    emitted = JSON.parse(payload)
  } catch {
    $.ui.status('graph: the canvas answered something unreadable')
    return
  }
  if (typeof emitted.graph !== 'string') return
  const graph = emitted.graph
  const hash = (await describe($, graph))?.hash
  if (hash === undefined) {
    $.ui.status('graph: the edited graph has no hash — the engine refused it')
    return
  }
  const changed = typeof emitted.changes === 'string' && emitted.changes ? emitted.changes : 'edited'
  const opened = openedHash !== undefined && openedHash !== hash ? ` (parent ${openedHash})` : ''
  // The parent goes in the fence's info string too, where lineage reads it:
  // the canvas knows exactly which version it opened, so nothing is guessed.
  // A file opened by path has no hash, and so no parent.
  const parent =
    openedHash !== undefined && openedHash !== hash && HASH_SHAPE.test(openedHash) ? ` parent=${openedHash}` : ''
  // A plan's graph is changed by revising the plan, prose and all, and
  // presenting it again: the agent writes the plan, so it stays one piece.
  const where = openedInPlan ? ', a graph in your plan' : ''
  const line = `graph ${hash} — ${changed}${opened}${where}`
  const seen = await inConversation($, hash)
  // Its own hash goes in too, as the engine writes one on every stored version:
  // it is what lets this fence count as a version though the person sent it.
  const text = seen
    ? line
    : `${line}\n\n\`\`\`graph hash=${hash}${parent}\n${graph.trimEnd()}\n\`\`\``
  filled = seen ? undefined : line
  await $.prompt.fill({ text, mode: 'replace' })
  $.ui.status(`graph: ${hash} put in the prompt ${seen ? 'by name' : 'in full'} — edit it or send it`)
  // Closed, because the pane keeps the keys while it is open: the Enter that
  // sends the prompt would rename a node instead. No call hands them back.
  await $.ui.close({ id: PANE })
}

/**
 * Runs a canvas on `source` until it exits, painting every frame it writes.
 *
 * The loop is the child's life: leaving it kills the canvas, so it runs on
 * after the command that started it returns. The control file lives in a
 * directory `mktemp` makes private to this user, removed when the child exits.
 */
async function start($: EngineInterface, source: string, columns: number, rows: number) {
  if (isRunning) return
  isRunning = true
  frame = undefined
  canvasError = ''
  controlSeq = 0
  controlLog = []
  overlaySeq = 0
  sent = { columns, rows }

  const made = await $.process
    .run(['mktemp', '-d', '-t', 'ligament.XXXXXX'], { timeoutMs: 5000 })
    .catch(() => undefined)
  const dir = made?.exitCode === 0 ? made.stdout.trim() : ''
  if (!dir.startsWith('/')) {
    canvasError = 'canvas failed to start: no private directory for its control file'
    isRunning = false
    $.ui.invalidate('ui.render')
    return
  }
  controlPath = `${dir}/control`
  await $.fs.write(controlPath, '')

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
        '--control',
        controlPath,
        ...(drawnIn.has(source) ? ['--fit', String(drawnIn.get(source))] : []),
        ...(canvasSurface === 'terminal'
          ? []
          : desktopPicture === 'runs'
            ? ['--runs']
            : ['--svg', '--cell-aspect', String(DESKTOP_CELL_ASPECT)]),
        ...lookArgs(),
      ],
      input: source,
    })
    for await (const { stream, text } of child) {
      if (stream === 'stderr') {
        canvasError = (canvasError + text).slice(-200)
        continue
      }
      buffered += text
      const end = buffered.lastIndexOf('\n')
      if (end < 0) continue
      const lines = buffered.slice(0, end).split('\n')
      buffered = buffered.slice(end + 1)
      // Every graph the child emits is acted on. Of the frames, only the
      // newest is painted: the others are already behind the pointer.
      let newest: string | undefined
      for (const line of lines) {
        if (line.startsWith('emitted ')) await fillPrompt($, line.slice('emitted '.length))
        else if (line) newest = line
      }
      if (newest === undefined) continue
      // `<columns> <rows> <mode> <picture>`, the picture the rest of the line:
      // SVG markup has spaces in it.
      const [c, r, mode] = newest.split(' ', 3)
      const picture = newest.split(' ').slice(3).join(' ').trim()
      const frameColumns = Number(c)
      const frameRows = Number(r)
      if (picture && Number.isInteger(frameColumns) && Number.isInteger(frameRows)) {
        await paint($, {
          columns: frameColumns,
          rows: frameRows,
          picture,
          kind: picture.startsWith('<svg') ? 'svg' : picture.startsWith('[') ? 'runs' : 'cells',
          isEditing: mode === 'editing',
          seq: (frameSeq += 1),
        })
      }
    }
  } catch (err) {
    canvasError = `canvas failed to start: ${String(err).slice(0, 120)}`
  }
  isRunning = false
  frame = undefined
  controlPath = ''
  await $.process.run(['rm', '-rf', dir], { timeoutMs: 5000 }).catch(() => undefined)
  $.ui.invalidate('ui.render')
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

/** Whether this frame can be drawn in the room there is. */
function fits(frame: Frame | undefined, room: number): boolean {
  if (frame === undefined) return false
  // A picture scales down to the column it is given; only its size is capped.
  if (frame.kind === 'svg') return frame.svg.length <= SVG_MAX
  if (frame.columns > room) return false
  return frame.kind === 'cells' || frame.text.length <= TEXT_MAX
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
async function draw($: EngineInterface, e: any, next: (input: unknown) => unknown) {
  const text = e.props.text

  // The hot path, run for every message on every redraw: two substring scans
  // and no I/O before a message with neither a fence nor a hash leaves.
  const hasFence = mayFence(text)
  if (!hasFence && !text.includes('graph g')) return next(e)

  // A message that names a graph instead of carrying one: draw what it names,
  // so a prompt can be a reference and still read as a picture.
  const named = hasFence ? undefined : text.match(HASH_LINE)?.[1]
  if (named !== undefined) {
    // Each bail says why; a silent fall-through looks identical to the mod not
    // running.
    const source = await sourceFor($, named, false)
    if (source === undefined) {
      $.ui.status(`graph: ${named} is not in this conversation — ${GONE}`)
      return next(e)
    }
    const room = e.viewport?.columns ?? FALLBACK_COLUMNS
    const { frame, error } = await frameFor($, source, kindFor(e.surface), room)
    if (frame === undefined) {
      $.ui.status(`graph: ${named} did not draw — ${error}`)
      return next(e)
    }
    if (!fits(frame, room)) {
      const size = frame.kind === 'cells' ? `${frame.columns}x${frame.rows}` : `${frame.columns} wide`
      $.ui.status(`graph: ${named} not drawn — ${size} in ${room} cols`)
      return next(e)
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
          {`${UNFURLED} ${named}`}
        </Text>
        {elementFor($, e, frame, 'hash')}
      </Box>
    )
  }
  if (!hasFence) return next(e)

  let parts: Piece[]
  try {
    parts = (await piecesOf($, [text]))[0] ?? []
  } catch (error) {
    $.ui.status(`graph: not drawn — ${String(error)}`)
    return next(e)
  }
  // A code block that is not a graph is the ordinary case, not worth a line.
  if (!parts.some(p => p.kind === 'graph')) return next(e)
  if (parts.some(p => p.kind === 'prose' && p.text.length > TEXT_MAX)) {
    $.ui.status('graph: a prose run past what Markdown takes')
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
  // The names came back with the frames, from the call that drew them.
  const saids = parts.map(p => (p.kind === 'graph' ? described.get(p.body) : undefined))
  const hashes = saids.map(said => said?.hash)
  const sizes = drawn
    .filter((f): f is Frame => f !== undefined)
    .map(f => (f.kind === 'cells' ? `${f.columns}x${f.rows}` : `${f.columns} wide`))
    .join(' ')
  if (!drawn.some(f => fits(f, room))) {
    const why = sizes ? `${sizes} in ${room} cols` : answers.find(a => a?.error)?.error ?? 'nothing drew'
    $.ui.status(`graph: not drawn — ${why}`)
    return next(e)
  }

  const { Box, Markdown, Text } = $.ui.resolve(e)
  const children: unknown[] = []
  parts.forEach((part, i) => {
    const frame = drawn[i]
    if (part.kind === 'graph' && fits(frame, room) && frame !== undefined) {
      // The hash on its own line above the drawing, so the person can name the
      // graph to `/graph`, and beside it what the drawing leaves out of what
      // was written.
      const said = saids[i]
      if (said !== undefined) {
        children.push(
          <Text key={`r${i}`} dimColor>
            {hashLine(said, part)}
          </Text>,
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

  $.ui.status(
    `graph: drew ${sizes} as ${kind} in ${room} cols · ${hashes
      .filter(r => r !== undefined)
      .join(' ')}`,
  )

  return <Box flexDirection="column">{children}</Box>
}

/**
 * A plan's text with each graph that draws in place of its fence, under its
 * hash, and the hashes.
 *
 * Text, not elements, because on approval the box is Claude Code's and takes
 * the plan as Markdown; so the drawing is the text kind in a plain block. A
 * graph that will not draw keeps its fence, so the plan still says what it is.
 */
async function drawnPlan(
  $: EngineInterface,
  plan: string,
  room: number,
): Promise<{ text: string; hashes: string[] }> {
  const pieces = (await piecesOf($, [plan]))[0] ?? []
  const answers = await Promise.all(
    pieces.map(p => (p.kind === 'graph' ? frameFor($, p.body, 'rows', room) : undefined)),
  )
  const hashes: string[] = []
  let text = ''
  pieces.forEach((piece, i) => {
    if (piece.kind === 'prose') {
      text += piece.text
      return
    }
    // The names came back with the frames, from the call that drew them.
    const said = described.get(piece.body)
    const frame = answers[i]?.frame
    if (said !== undefined) {
      hashes.push(said.hash)
      text += `\`${hashLine(said, piece)}\`\n`
    }
    text += frame?.kind === 'rows' && fits(frame, room) ? `\`\`\`\n${frame.text}\n\`\`\`` : piece.fence
  })
  return { text, hashes }
}

/** The plan a call presented, from the transcript, which keeps the call's input. */
async function presented($: EngineInterface, toolUseId: string): Promise<string> {
  for (const message of await $.session.messages({ as: 'api' })) {
    for (const block of message.content) {
      if (block.type === 'tool_use' && block.id === toolUseId) return planText(block.input)
    }
  }
  return ''
}

/**
 * Draws a plan's graphs in its result box, in place of their fences, each
 * under its hash.
 *
 * In the box rather than beside it, so a graph shows once, where the plan put
 * it. Approved, the box is Claude Code's, given the plan with its graphs
 * drawn. Rejected, its output is only the words of the rejection and it finds
 * the plan elsewhere, so this draws the box itself. Either way the stored
 * result, which the model reads, keeps the plan as written. The dialog before
 * it has no render site, so it shows the fences as source.
 */
// eslint-disable-next-line @typescript-eslint/no-explicit-any -- as `draw`'s.
async function drawPlan($: EngineInterface, e: any, next: (input: unknown) => unknown) {
  const output = e.props.output
  const approved = typeof output?.plan === 'string'
  const rejected = e.props.isErrored && /reject/i.test(String(output))
  if (!approved && !rejected) return next(e)

  const plan: string = approved ? output.plan : await presented($, e.props.tool_use_id)
  if (!mayFence(plan)) return next(e)
  const room = e.viewport?.columns ?? FALLBACK_COLUMNS
  let drawn: { text: string; hashes: string[] }
  try {
    drawn = await drawnPlan($, plan, room)
  } catch (error) {
    $.ui.status(`graph: plan not drawn — ${String(error)}`)
    return next(e)
  }
  const { text, hashes } = drawn
  if (hashes.length > 0) $.ui.status(`graph: plan ${hashes.join(' ')}`)
  if (approved) return next({ ...e, props: { ...e.props, output: { ...output, plan: text } } })
  if (text.length > TEXT_MAX) return next(e)

  // Hung off the call's row the way Claude Code hangs its own results.
  const { Box, Markdown, Text } = $.ui.resolve(e)
  return (
    <Box flexDirection="row">
      <Text key="hang" dimColor>
        {'  ⎿  '}
      </Text>
      <Box key="box" flexDirection="column">
        <Text key="h" color="red">
          User rejected Claude's plan:
        </Text>
        <Markdown key="m" text={text} />
      </Box>
    </Box>
  )
}

/**
 * The newest graph that the engine will actually draw.
 *
 * Walks newest first and reports the ones it stepped over, so one block the
 * parser refuses does not take `/graph` with it.
 */
async function newestThatDraws(
  $: EngineInterface,
  kept: readonly Stored[],
): Promise<Stored | undefined> {
  const skipped: string[] = []
  let error = ''
  for (let i = kept.length - 1; i >= 0; i -= 1) {
    const graph = kept[i]
    const drawn = await frameFor($, graph.source, 'rows')
    if (drawn.frame !== undefined) {
      if (skipped.length > 0) {
        $.ui.status(`graph: opened ${graph.hash}, skipped ${skipped.join(', ')} — ${error}`)
      }
      return graph
    }
    skipped.push(graph.hash)
    error = drawn.error
  }
  return undefined
}

/**
 * A reply that may hold a graph fence, by an opening line. Tested before
 * anything is spawned, because every reply passes through the hook and most
 * hold no graph; the engine decides the rest.
 */
const GRAPH_LINE = /^ {0,3}(?:`{3,}|~{3,})(?:graph|mermaid)\b/m

/**
 * A graph fence with `parent=` in its info string: only then is the
 * conversation read, to check that the parent is a version there. A fence's
 * own hash needs no reading.
 */
const NAMES_A_PARENT = /^ {0,3}(?:`{3,}|~{3,})(?:graph|mermaid)\b[^\n]*\sparent=/m

/**
 * A prompt holding a graph fence that carries `hash=`, which is what the canvas
 * fills one with: only such a prompt is mended.
 */
const CARRIES_A_HASH = /^ {0,3}(?:`{3,}|~{3,})(?:graph|mermaid)\b[^\n]*\shash=/m

/**
 * A prompt with each `hash=` it carries made true by the engine, which changes
 * nothing else. Anything that goes wrong sends the prompt as typed.
 */
async function mend($: EngineInterface, text: string, filled?: string): Promise<string> {
  const { exitCode, stdout } = await $.process.run([binary, 'lineage', '--mend'], {
    stdin: JSON.stringify({ text, filled }),
    timeoutMs: 5000,
  })
  if (exitCode !== 0) return text
  const mended = JSON.parse(stdout) as unknown
  return typeof mended === 'string' ? mended : text
}

/**
 * A message's text and whether the model wrote it, which decides how the
 * engine weighs its graphs: the model's own count as versions, anything else
 * only by a `hash=` its body still hashes to.
 */
type Said = { text: string; model: boolean }

/** A run of text that can carry a graph, and whether it is in a plan. */
type Run = Said & { inPlan: boolean }

/**
 * How long a reply waits for its versions' parents before it is stored as
 * written. Reading the conversation from this hook answers in about 2ms and the
 * engine in about 7ms, so this only trips on a stall; a `$` call's wait does
 * not count against a hook's budget, so without it a stall would hold the row.
 */
const FREEZE_MS = 2000

/**
 * Every run of text in the request messages that can carry a graph. A summary,
 * an instruction or a pasted document arrives as the user's, so the role is
 * the one mark the request form carries of who wrote it.
 *
 * A plan is read twice: as the call presented it, and as its result, which is
 * the plan as approved, with whatever the person changed at the dialog.
 */
function requestTexts(messages: ApiMessage[]): Run[] {
  const plans = new Set<unknown>()
  return messages.flatMap(message => {
    const model = message.role === 'assistant'
    return message.content.flatMap((block): Run[] => {
      if (block.type === 'text' && typeof block.text === 'string') {
        return [{ text: block.text, model, inPlan: false }]
      }
      if (block.type === 'tool_use' && block.name === PLAN_TOOL) {
        plans.add(block.id)
        return [{ text: planText(block.input), model, inPlan: true }]
      }
      if (block.type === 'tool_result' && plans.has(block.tool_use_id)) {
        return [{ text: resultText(block.content), model, inPlan: true }]
      }
      return []
    })
  })
}

async function conversationTexts($: EngineInterface): Promise<Run[]> {
  return requestTexts(await $.session.messages({ as: 'api' })).filter(run => mayFence(run.text))
}

/**
 * Writes each version's hash and parent into a reply before it is stored, so
 * the transcript holds every history exactly and the model never types a
 * hash it did not copy. Anything that goes wrong stores the reply as written.
 */
async function freeze(
  $: EngineInterface,
  history: Said[],
  text: string,
  unchecked = false,
): Promise<string> {
  const { exitCode, stdout } = await $.process.run([binary, 'lineage', '--freeze'], {
    stdin: JSON.stringify({ history, text, unchecked }),
    timeoutMs: 5000,
  })
  if (exitCode !== 0) return text
  const frozen = JSON.parse(stdout) as { text?: unknown; links?: unknown }
  // A `parent=` that named nothing is taken out of what is stored; the person
  // is told, since the stored fence no longer shows what was written.
  const links = Array.isArray(frozen.links) ? (frozen.links as { unresolved?: string }[]) : []
  const dropped = links.find(link => typeof link.unresolved === 'string')
  if (dropped) {
    $.ui.status(
      `graph: parent=${dropped.unresolved} names no version in the conversation; stored as a first version`,
    )
  }
  return typeof frozen.text === 'string' ? frozen.text : text
}

/**
 * What the summarizer is told when the conversation holds a graph. A message
 * after the summary carries each graph exactly, so a fence copied into the
 * summary spends its length on source the carry already holds.
 */
const SUMMARY_NOTE =
  'A message from ligament after this summary carries the conversation\'s graphs (its ' +
  '```mermaid and ```graph fences) exactly, with their history. Refer to a graph by its ' +
  'hash; do not copy a fence into the summary.'

/** How the engine's carried message opens, which marks one already added. */
const CARRY_LEAD = 'Graphs carried over by ligament from before the compaction.'

/**
 * The transcript a compaction runs over as the engine reads it for lineage:
 * each message's text, and a plan as presented and as approved, as
 * `requestTexts` reads the request form.
 */
function compactedTexts(messages: readonly SessionMessage[]): Said[] {
  const plans = new Set<string>()
  return messages.flatMap(message => {
    const model = message.role === 'assistant'
    const said: Said[] = [{ text: message.text, model }]
    for (const use of message.toolUses) {
      if (use.tool !== PLAN_TOOL) continue
      plans.add(use.tool_use_id)
      said.push({ text: planText(use.input), model })
    }
    for (const result of message.toolResults ?? []) {
      if (plans.has(result.tool_use_id)) said.push({ text: result.text, model })
    }
    return said.filter(run => mayFence(run.text))
  })
}

type Carried = { text: string; carried: string[]; dropped: string[] }

/** What a compaction keeps of every end, by `ligament lineage --carry`. */
async function carry($: EngineInterface, history: Said[]): Promise<Carried | undefined> {
  const { exitCode, stdout } = await $.process.run([binary, 'lineage', '--carry'], {
    stdin: JSON.stringify({ history }),
    timeoutMs: 5000,
  })
  if (exitCode !== 0) return undefined
  const carried = JSON.parse(stdout) as Partial<Carried>
  if (typeof carried.text !== 'string') return undefined
  return { text: carried.text, carried: carried.carried ?? [], dropped: carried.dropped ?? [] }
}

export const register: Register = (on, options) => {
  if (typeof options.binary === 'string' && options.binary) binary = options.binary
  const carrying = options.carry !== false

  on('ui.render', { component: 'UserMessage' }, async ($, e, next) => draw($, e, next))

  on('ui.render', { component: 'AssistantMessage' }, async ($, e, next) => draw($, e, next))

  on('prompt.attachment', { type: 'plan_mode' }, async ($, e, next) =>
    next({ ...e, text: `${e.text}\n\n${PLAN_DIAGRAMS}` }),
  )

  on('ui.render', { component: 'ToolResult' }, async ($, e, next) =>
    e.props.tool === PLAN_TOOL ? drawPlan($, e, next) : next(e),
  )

  // A plan's graph is in a tool call, which this hook cannot rewrite, so it
  // is not frozen here. A subagent never saw the main conversation's
  // versions, so a parent there cannot be one of them.
  on('session.append', { door: 'response' }, async ($, e, next) => {
    if (e.agentId !== undefined) return next(e)
    const texts = (block: { type: string; text?: unknown }) =>
      block.type === 'text' && typeof block.text === 'string'
    const graphs = (block: { type: string; text?: unknown }) =>
      texts(block) && GRAPH_LINE.test(String(block.text))
    if (!e.message.content.some(graphs)) return next(e)
    const names = e.message.content.some(
      block => texts(block) && NAMES_A_PARENT.test(String(block.text)),
    )
    const read = names
      ? await Promise.race([
          conversationTexts($).catch(() => undefined),
          $.clock.sleep(FREEZE_MS).then(() => undefined),
        ])
      : []
    // Late, the hashes are still written; only the parents are missing, and the
    // status line says so.
    // Late, the hashes are still written and each `parent=` is kept as the
    // model wrote it, unchecked; the status line says so.
    const unchecked = read === undefined
    if (unchecked) {
      $.ui.status('graph: parents kept unchecked — the conversation could not be read in time')
    }
    // Blocks earlier in this row are history for the later ones.
    const history: Said[] = (read ?? []).map(({ text, model }) => ({ text, model }))
    const content = []
    for (const block of e.message.content) {
      if (!texts(block)) {
        content.push(block)
        continue
      }
      const text = String(block.text)
      const frozen = graphs(block) ? await freeze($, history, text, unchecked).catch(() => text) : text
      history.push({ text: frozen, model: true })
      content.push({ ...block, text: frozen })
    }
    return next({ ...e, message: { ...e.message, content } })
  })
    // Whatever went wrong, the reply is stored as the model wrote it.
    .catch(($, e, next) => next(e))

  // A graph the canvas put in the prompt carries its hash, and the person may
  // change the graph by hand before sending; left alone, the transcript would
  // state a hash the graph no longer has. Here, before the prompt is recorded,
  // is where a prompt's words are changed: the fence's hash, and the canvas's
  // own line while it is untouched, never the person's words. A command's
  // line and a hidden prompt take no rewrite.
  on('prompt.submit', async ($, e, next) => {
    if (e.command !== undefined || e.isMeta) return next(e)
    // The canvas's line is for the prompt it filled, sent or not.
    const line = filled
    filled = undefined
    if (!CARRIES_A_HASH.test(e.text)) return next(e)
    const text = await mend($, e.text, line)
    return next(text === e.text ? e : { ...e, text })
  })
    // Whatever went wrong, the prompt is sent as typed.
    .catch(($, e, next) => next(e))

  // A compaction replaces the conversation, and with it every graph, which
  // `/graph`, the tool and a hash read from the conversation alone. So the
  // engine's carry goes into what the transcript becomes, after the summary:
  // stored like any message, it survives a resume, and the next compaction
  // reads its rows back, with nothing kept anywhere but the conversation.
  // A subagent's graphs never reach the main conversation, and a precompute
  // is carried when the compaction it was made for installs it.
  on('session.compact', async ($, e, next) => {
    if (!carrying || e.agentId !== undefined) return next(e)
    let history: Said[] = []
    let input = e
    try {
      history = compactedTexts(e.messages)
      if (history.some(said => GRAPH_LINE.test(said.text))) {
        const instructions = e.instructions ? `${e.instructions}\n\n${SUMMARY_NOTE}` : SUMMARY_NOTE
        input = { ...e, instructions }
      }
    } catch {
      history = []
    }
    const result = await next(input)
    if (result.skip !== undefined || e.trigger === 'precompute' || history.length === 0) {
      return result
    }
    // Whatever goes wrong from here, the compaction stands as core made it.
    try {
      const handles = new Set(e.messages.map(message => message.handle))
      const made = result.messages.filter(message => !handles.has(message.handle))
      if (made.some(message => message.text.startsWith(CARRY_LEAD))) return result
      if (made.length === 0) return result
      const carried = await carry($, history)
      if (carried === undefined || carried.text === '') return result
      // After the summary and before any message core kept, which the
      // carried versions come before in the conversation.
      const kept = result.messages.findIndex(message => handles.has(message.handle))
      const at = kept === -1 ? result.messages.length : kept
      const message: SessionMessage = { role: 'user', text: carried.text, toolUses: [] }
      const lines = carried.carried.length
      const left = carried.dropped.length
      $.ui.toast(
        `ligament carried ${lines} graph${lines === 1 ? '' : 's'} over the compaction` +
          (left > 0 ? `; ${left} left out for room` : ''),
      )
      return {
        ...result,
        messages: [...result.messages.slice(0, at), message, ...result.messages.slice(at)],
      }
    } catch {
      return result
    }
  })

  on('session.start', async ($, e, next) => {
    await resolveLook($, options)

    // The other half of a reference: a graph travels in the message that
    // carries it, and this points back at one.
    await $.tool.register({
      name: 'graph',
      description:
        'Read a graph this conversation drew, by the hash shown above it (g1a2b3c). ' +
        'Answers its mermaid source. Called with no hash, lists every graph and its hash. ' +
        'Use it when a message refers to a graph you cannot see the whole of.',
      inputSchema: {
        type: 'object',
        properties: { hash: { type: 'string', description: 'A hash such as `g1a2b3c`.' } },
      },
    })

    await $.command.register({
      name: 'graph',
      description: 'Open the last graph of this conversation as an editable canvas',
      argumentHint: '[hash | file | list | close]',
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

    const kept = await graphsIn($, true)
    if (arg === 'list') {
      if (kept.length === 0) return { text: NONE }
      // A header first: the host prefixes this output with the plugin's name,
      // which would otherwise push the first entry out of the column.
      // Each version with its parent, and which are ends: versions nothing
      // was built on yet, the ones a revision usually starts from.
      const built = new Set(kept.flatMap(g => (g.parent ? g.parent.split(',') : [])))
      const lines = kept.map(g => {
        const from = g.parent
          ? `${g.parent.includes(',') ? 'parents' : 'parent'} ${g.parent.split(',').join(', ')}`
          : 'first version'
        const end = built.has(g.hash) ? '' : ' · end'
        return `  ${g.hash}  ${g.title ? `${g.title} · ` : ''}${from}${end} · ${g.about}`
      })
      return {
        text: [`${kept.length} graph${kept.length === 1 ? '' : 's'}:`, ...lines].join('\n'),
      }
    }

    // A hash opens that version, a path opens a file, nothing opens the newest
    // one that draws.
    const stored = arg ? kept.find(g => g.hash === arg) : await newestThatDraws($, kept)
    const source = stored?.source ?? (arg && !HASH_SHAPE.test(arg) ? await $.fs.read(arg).catch(() => '') : '')
    if (!source) {
      if (arg) return { text: `graph: no ${arg} in this conversation — ${GONE}; /graph list shows what is` }
      return { text: NONE }
    }
    openedHash = stored?.hash ?? arg
    openedInPlan = stored?.inPlan ?? false

    // A canvas is panned, not scaled: it opens at the pane's size and the
    // person moves around inside it.
    const columns = Math.max(20, Math.min(512, Math.round(e.presentation.columns / 2) - 2))
    const rows = 20
    openedLeft = (await describe($, source))?.left
    await $.ui.open({
      id: PANE,
      title: openedHash ? `graph ${openedHash}` : 'graph',
      focus: true,
      columns: columns + 2,
      rows: rows + LEGEND_ROWS + 2,
    })
    // One canvas at a time: an open one is asked to quit, and the watcher
    // starts this graph once it has gone. The size asked for is a request;
    // what the pane gives is known once it has drawn.
    if (isRunning) await send($, ['quit'])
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
    wanted = {
      columns: measured?.columns ?? Math.max(20, Math.min(512, e.props.bodyColumns)),
      // The legend is in the surface's own font, taller than a cell there, and
      // the desktop has a line of sizes above the picture.
      rows: Math.max(
        4,
        Math.min(
          256,
          e.props.scroll.bodyRows - LEGEND_ROWS - (openedLeft ? 1 : 0) - (e.surface === 'desktop' ? 2 : 0),
        ),
      ),
    }

    if (frame === undefined) {
      const why = isRunning || pending !== undefined ? 'starting…' : 'no graph open'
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
    } else if (e.surface === 'desktop' && shown.kind === 'svg') {
      // No size: the markup says it is far wider than any pane, so it draws
      // as wide as the slot and as tall as its proportions make it there.
      const { Svg } = $.ui.resolve(e)
      picture = <Svg key="graph" source={shown.picture} alt="graph canvas" />
    } else if (e.surface === 'desktop' && shown.kind === 'runs') {
      // The overlay draws it, in the cells it takes the pointer in.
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
        {fills ? (
          <Text dimColor>{`${lastPointer || 'no pointer yet'} · body ${e.props.bodyColumns}x${e.props.scroll.bodyRows} · measured ${measured ? `${measured.columns}x${measured.rows}` : '?'} · drawn ${shown.columns}x${shown.rows} as ${shown.kind === 'runs' ? 'text' : shown.kind} · ${lastWheel || 'no wheel yet'}`}</Text>
        ) : null}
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
          <Text dimColor wrap="truncate-end">{`left out of the source: ${openedLeft}`}</Text>
        ) : null}
        <Box flexDirection="row" columnGap={2}>
          <Text dimColor>
            {frame.isEditing
              ? 'typing a name — enter to finish'
              : 'drag to move · border to connect · enter renames · x marks · del removes · + − zoom · s sends'}
          </Text>
          {/* For a pointer with no wheel the pane hears, and for anyone who
              has not clicked the graph to give it the keys. */}
          <Button key="zoom-in" label="+" plain dimColor onPress={() => void send($, ['key +'])} />
          <Button key="zoom-out" label="−" plain dimColor onPress={() => void send($, ['key -'])} />
          <Button key="fit" label="fit" plain dimColor onPress={() => void send($, ['key f'])} />
          {e.surface === 'desktop' ? (
            <Button
              key="picture"
              hotkey="v"
              label={desktopPicture === 'runs' ? 'draw as svg' : 'draw as text'}
              plain
              dimColor
              onPress={() => void switchPicture($)}
            />
          ) : null}
          <Button
            key="close"
            hotkey="q"
            label="close"
            plain
            dimColor
            onPress={() => $.ui.close({ id: PANE })}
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
    const newest = post.lines.at(-1)?.seq ?? 0
    // A remounted overlay counts from one again.
    if (newest < overlaySeq) overlaySeq = 0
    const fresh: string[] = []
    for (const { seq, line } of post.lines) {
      if (seq <= overlaySeq) continue
      overlaySeq = seq
      fresh.push(line)
    }
    // The overlay's own size is for the size watcher, not the child.
    const size = fresh.findLast(line => line.startsWith('size '))
    if (size !== undefined) {
      const [, columns, rows] = size.split(' ').map(Number) as [number, number, number]
      measured = { columns: Math.max(20, Math.min(512, columns)), rows }
      wanted = { ...wanted, columns: measured.columns }
    }
    const forChild = fresh.filter(line => !line.startsWith('size '))
    const pointer = fresh.findLast(line => line.startsWith('pointer '))
    if (pointer !== undefined && frame !== undefined && frame.kind !== 'cells') {
      lastPointer = pointer.slice('pointer '.length)
    }
    // Two keys the host keeps for itself, unless a name is being typed: `q`
    // closes, `s` sends the graph to the prompt.
    if (!frame?.isEditing) {
      if (fresh.includes('key q')) {
        await $.ui.close({ id: PANE })
        return next(e)
      }
      if (fresh.includes('key s')) {
        await send($, ['emit'])
        return next(e)
      }
    }
    if (forChild.length > 0) await send($, forChild)

    // A text frame newer than the one the overlay draws goes back as its next
    // props, without waiting on a redraw of the pane.
    const shown = frame
    if (shown?.kind === 'runs' && (post.have ?? 0) < shown.seq) {
      await next(e)
      return { props: overlayProps(shown) }
    }
    return next(e)
  })

  // The wheel over the graph zooms it at the pointer instead of scrolling the
  // pane; answering keeps the pane where it is.
  on('ui.scroll', { requestId: PANE }, async ($, e, next) => {
    if (e.origin.kind !== 'person' || frame === undefined) return next(e)
    lastWheel = `wheel ${e.by} at ${e.pointer ? `${e.pointer.column},${e.pointer.row}` : 'no pointer'}`
    // On the desktop a line of sizes sits above the graph.
    const above = frame.kind === 'cells' ? 0 : 1
    const at = e.pointer && { column: e.pointer.column, row: e.pointer.row - above }
    const isOverGraph =
      at !== undefined && at.column >= 0 && at.row >= 0 && at.column < frame.columns && at.row < frame.rows
    if (!isOverGraph) {
      $.ui.invalidate('ui.render')
      return next(e)
    }
    const kind = e.by < 0 ? 'scrollup' : 'scrolldown'
    const ticks = Math.min(4, Math.abs(e.by))
    await send(
      $,
      Array.from({ length: ticks }, () => `pointer ${kind} left ${at.column} ${at.row}`),
    )

    return {}
  })

  on('tool.call', { tool: 'mcp__ligament__graph' }, async ($, e) => {
    const hash = typeof (e as { hash?: unknown }).hash === 'string' ? (e as { hash: string }).hash : ''
    const kept = await graphsIn($, true)
    if (!hash) {
      const lines = kept.map(g => `${g.hash}: ${g.about}`)
      return { result: lines.length ? lines.join('\n') : NONE }
    }
    if (ambiguous.has(hash)) {
      return {
        deny: `${hash} names more than one graph in this conversation — ask for the one you mean by its titles, or ask for the graph to be drawn again`,
      }
    }
    const source = kept.find(g => g.hash === hash)?.source
    if (source === undefined) {
      const has = kept.map(g => g.hash).join(', ')
      return {
        deny: has
          ? `no graph ${hash} in this conversation, which has ${has}; ${GONE}`
          : `no graph ${hash}. ${NONE}`,
      }
    }
    return { result: source }
  })

  on('ui.close', async ($, e, next) => {
    // `quit` lets the child exit on its own; the loop in `start` then cleans up.
    if (e.id === PANE) {
      stopSync?.()
      stopSync = undefined
      pending = undefined
      await send($, ['quit'])
    }
    return next(e)
  })
}
