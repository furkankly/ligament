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

/** Rows the legend takes under the graph: its hint, then its buttons. */
const LEGEND_ROWS = 2

/**
 * A version of a graph, as `ligament lineage --list` reads the conversation:
 * its label (`login-flow@4`), the version it was made from, and its source.
 *
 * Labels are what let a prompt carry a reference instead of a whole graph: the
 * message says what changed and which version it was, and either end resolves
 * that to the thing itself — the person to a picture, the model through the
 * `graph` tool.
 */
type Stored = {
  version: string
  parent?: string
  title?: string
  source: string
  about: string
  inPlan: boolean
  /** Nothing was built on it yet. */
  end: boolean
  /** The version its graph's name alone names, as `parent=login-flow` does. */
  newest: boolean
}

/** One version as the engine lists it. */
type Listed = {
  version: string
  parent?: string
  title?: string
  body: string
  plan?: boolean
  end: boolean
  newest: boolean
}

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

/** The graph pieces of a text, in order. */
function graphsOf(pieces: Piece[]): Extract<Piece, { kind: 'graph' }>[] {
  return pieces.filter((p): p is Extract<Piece, { kind: 'graph' }> => p.kind === 'graph')
}

/**
 * The tool a plan is presented with. Its graphs are versions like any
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
 * What the engine answers about a graph's content: its hash, which is how two
 * sources are told apart and never shown, its title, one line about it, and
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
 * The line shown with a drawing: its version first, as the word a person gives
 * `/graph`, then its title, then its parent, which the fence holds and the
 * person otherwise never sees, then what the drawing left out, then what the
 * freeze found about it. A graph that is no version, a person's own sketch,
 * shows the rest.
 */
function versionLine(
  said: Described,
  version: { version?: string; parent?: string } = {},
  found?: string,
): string {
  return [
    version.version,
    said.title,
    version.parent === undefined ? undefined : `parent ${version.parent}`,
    said.left ? `left out: ${said.left}` : undefined,
    found,
  ]
    .filter(part => part !== undefined)
    .join(' · ')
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
 *
 * `mayAsk` says whether this caller may spawn to describe a graph this load
 * has not drawn yet; without it, such a version is listed with no line about it.
 */
async function graphsIn($: EngineInterface, mayAsk: boolean): Promise<Stored[]> {
  try {
    const history = await conversationTexts($)
    const { exitCode, stdout } = await $.process.run([binary, 'lineage', '--list'], {
      stdin: JSON.stringify({ history }),
      timeoutMs: 5000,
    })
    if (exitCode !== 0) return []
    const stored: Stored[] = []
    for (const listed of JSON.parse(stdout) as Listed[]) {
      const said = mayAsk ? await describe($, listed.body) : described.get(listed.body)
      stored.push({
        version: listed.version,
        parent: listed.parent,
        title: listed.title,
        source: listed.body,
        about: said?.about ?? '',
        inPlan: listed.plan ?? false,
        end: listed.end,
        newest: listed.newest,
      })
    }
    return stored
  } catch {
    // A transcript that will not answer costs the list, not the session.
    return []
  }
}

/**
 * The engine's listing of the conversation, held between changes to it: a
 * memo of what the conversation says, never a second record of it. Every
 * labelled message on screen is drawn again on a redraw, so the listing is
 * kept until a row is appended, a compaction runs or a session starts, and
 * an empty one, perhaps a failure, is not kept.
 */
let numbered: Stored[] | undefined

/**
 * Each graph of a message labelled as the engine lists the conversation: the
 * version it can open with this graph's content, or none. A fence's own
 * `version=` is only its word: a reply stored as written after a stalled
 * freeze can hold a label the engine never gave it, a person's sketch one
 * that names no version, and a drawing above a compaction's summary one the
 * carry did not draw. A message whose fences say no version is not looked
 * up, so a reply streaming in reads nothing; an empty listing changes nothing.
 */
async function asNumbered($: EngineInterface, parts: Piece[]): Promise<Piece[]> {
  if (!parts.some(p => p.kind === 'graph' && p.version !== undefined)) return parts
  const kept = numbered ?? (await graphsIn($, false))
  if (kept.length === 0) return parts
  numbered = kept
  return parts.map(p => {
    if (p.kind !== 'graph') return p
    const same =
      kept.find(g => g.version === p.version && g.source === p.body) ??
      [...kept].reverse().find(g => g.source === p.body)
    return { ...p, version: same?.version, parent: same?.parent }
  })
}

/**
 * The version a word names: a label, or a graph's name alone for that graph's
 * newest version, as `parent=` reads it.
 */
function named(kept: readonly Stored[], word: string): Stored | undefined {
  return kept.find(g => g.version === word) ?? kept.find(g => g.newest && g.version.startsWith(`${word}@`))
}

/**
 * What every path says when there is nothing to resolve.
 *
 * It names compaction because that is the surprising half: a compaction
 * draws each version nothing was built on, its parent and its graph's first
 * version, and any other version drawn before it is not in this conversation
 * any more. That is the behaviour rather than a gap. A store that kept
 * answering would resolve a label from an unrelated session, with none of the
 * reasoning around it.
 */
const GONE = 'a version a /compact did not carry is not part of it'

const NONE = `no graph found in this conversation; ${GONE}`

/** Why a version named to the person cannot be opened, in their words. */
const GONE_HERE = 'after a /compact, only the versions it carried can be opened'

/**
 * How the engine should draw, resolved once per load.
 *
 * The API exposes the host theme's *name* and nothing in a mod can see a
 * terminal's background, so one bit, light or dark, is all there is to pass.
 */
let look: { theme: string; maxLabel: number; fade?: string[] } = { theme: 'dark', maxLabel: 18 }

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
  } catch {
    // An engine that will not say leaves the label as the host draws dim text.
    look.fade = undefined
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

/** Whether that graph is part of a plan, which the agent revises rather than answers. */
let openedInPlan = false

/** What a version's label looks like, so a path is not mistaken for one. */
const VERSION_SHAPE = /^[a-z0-9-]+@[1-9][0-9]*$/

/**
 * The mark on a drawing unfurled from a label rather than carried in the
 * message, as a chat client unfurls a link. `↗` already reads as "from
 * elsewhere".
 */
const UNFURLED = '↗'

/** The line a message refers to a version by. */
const VERSION_LINE = /^graph ([a-z0-9-]+@[1-9][0-9]*)(?![\w@-])/m

/**
 * The frame on screen.
 *
 * `mode` comes from the engine, because only the flow knows whether `q`
 * closes the pane or is a letter typed into a name, and whether a press
 * drags a node or adds it to a selection. It picks the hint under the picture.
 */
/**
 * The keys and gestures worth a cap under the picture, by the mode the engine
 * says the canvas is in: what is selected, or what is under way. Each row
 * fits a pane docked beside a 120-column transcript, 51 cells. The rest are
 * the engine's, behind `?`.
 */
const HINTS: Record<string, [string, string][]> = {
  graph: [
    ['click', 'select'],
    ['a', 'add'],
    ['s', 'send'],
  ],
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

let frame:
  | {
      columns: number
      rows: number
      picture: string
      /** Packed cells for a `Raster`, SVG markup, or rows of styled text. */
      kind: 'cells' | 'svg' | 'runs'
      mode: string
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

/** The socket the child takes input on, and the number of the last line sent. */
let socketPath = ''
let controlSeq = 0

/**
 * Every line sent that no post has been answered for. An answer says the child
 * holds the lines it carried, so a line leaves here only then.
 */
let unsent: string[] = []

/** Settles once the child says its socket is there, or has gone without. */
let listening: Promise<void> = Promise.resolve()
let heardListening: () => void = () => undefined

/**
 * The post in flight, which the next waits for: two together could arrive in
 * either order.
 */
let posting: Promise<void> = Promise.resolve()

/**
 * A post names no machine: the socket is where it goes, and this only fills
 * the request's `Host`.
 */
const SOCKET_URL = 'http://ligament/'

/**
 * How often a post is tried, and the wait between. An answer lost after the
 * child took the lines is the case there is, and the child applies a line it
 * has seen once; a child that is gone ends the canvas by itself.
 */
const POST_TRIES = 3
const POST_RETRY_MS = 50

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
  remember(frames, key, frame)
  return { frame }
}

/** Numbers lines and posts them to the child, after the post before. */
async function send($: EngineInterface, lines: readonly string[]) {
  if (!isRunning || lines.length === 0) return
  for (const line of lines) {
    controlSeq += 1
    unsent.push(`${controlSeq} ${line}`)
  }
  posting = posting.then(() => post($)).catch(() => undefined)
  await posting
}

/** Posts every line not yet answered for, and keeps the ones a failed post carried. */
async function post($: EngineInterface) {
  await listening
  for (let tries = 0; tries < POST_TRIES && isRunning && unsent.length > 0; tries += 1) {
    // Lines sent while this post is away stay for the next.
    const carried = unsent.length
    const answer = await $.http
      .fetch(SOCKET_URL, { method: 'POST', body: unsent.join('\n') + '\n', socketPath })
      .catch(() => undefined)
    if (answer?.ok) {
      unsent = unsent.slice(carried)
      return
    }
    await $.clock.sleep(POST_RETRY_MS)
  }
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
  let emitted: { changes?: unknown; graph?: unknown }
  try {
    emitted = JSON.parse(payload)
  } catch {
    $.ui.toast('ligament: the canvas sent something unreadable, so nothing was put in the prompt')
    return
  }
  if (typeof emitted.graph !== 'string') return
  const graph = emitted.graph
  const hash = (await describe($, graph))?.hash
  if (hash === undefined) {
    $.ui.toast('ligament: the edited graph could not be read, so nothing was put in the prompt')
    return
  }
  const changed = typeof emitted.changes === 'string' && emitted.changes ? emitted.changes : 'edited'
  // A plan's graph is changed by revising the plan, prose and all, and
  // presenting it again: the agent writes the plan, so it stays one piece.
  const where = openedInPlan ? ', a graph in your plan' : ''
  // The version that already holds this content, the opened one first, as the
  // engine takes a graph drawn again.
  const kept = await graphsIn($, true)
  const holds = (g: Stored) => described.get(g.source)?.hash === hash
  const same = kept.find(g => g.version === openedVersion && holds(g)) ?? [...kept].reverse().find(holds)
  if (same !== undefined) {
    filled = undefined
    await $.prompt.fill({ text: `graph ${same.version} — ${changed}${where}`, mode: 'replace' })
    $.ui.toast(
      same.version === openedVersion
        ? `ligament: no changes to ${same.version}, so the prompt names it — send it or edit it`
        : `ligament: your edit matches ${same.version}, so the prompt names it — send it or edit it`,
    )
  } else {
    // The parent goes in the fence's info string, where lineage reads it: the
    // canvas knows exactly which version it opened, so nothing is guessed. The
    // version is numbered as the prompt is sent, by `mend`, which puts it in
    // the line's place of the graph's name. A file opened by path is no
    // version, and so neither is what it became.
    const name = openedVersion?.slice(0, openedVersion.lastIndexOf('@'))
    const line = name
      ? `graph ${name} — ${changed} (parent ${openedVersion})${where}`
      : `graph — ${changed}${where}`
    const parent = openedVersion ? ` parent=${openedVersion}` : ''
    filled = { line, graph }
    await $.prompt.fill({
      text: `${line}\n\n\`\`\`graph${parent}\n${graph.trimEnd()}\n\`\`\``,
      mode: 'replace',
    })
    $.ui.toast(
      openedVersion
        ? `ligament: your edit of ${openedVersion} is in the prompt — sending it makes the next version`
        : 'ligament: your edit is in the prompt',
    )
  }
  // Closed, because the pane keeps the keys while it is open: the Enter that
  // sends the prompt would rename a node instead. No call hands them back.
  await closePane($)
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
 * directory `mktemp` makes private to this user, removed when the child exits.
 */
async function start($: EngineInterface, source: string, columns: number, rows: number) {
  if (isRunning) return
  isRunning = true
  frame = undefined
  canvasError = ''
  controlSeq = 0
  unsent = []
  posting = Promise.resolve()
  listening = new Promise(resolve => (heardListening = resolve))
  overlaySeq = 0
  sent = { columns, rows }

  const made = await $.process
    .run(['mktemp', '-d', '-t', 'ligament.XXXXXX'], { timeoutMs: 5000 })
    .catch(() => undefined)
  const dir = made?.exitCode === 0 ? made.stdout.trim() : ''
  if (!dir.startsWith('/')) {
    canvasError = 'canvas failed to start: no private directory for its socket'
    isRunning = false
    heardListening()
    $.ui.invalidate('ui.render')
    return
  }
  // A short name: a socket's whole path has about a hundred bytes.
  socketPath = `${dir}/s`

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
        '--listen',
        socketPath,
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
        if (line === 'listening') heardListening()
        else if (line.startsWith('emitted ')) await fillPrompt($, line.slice('emitted '.length))
        else if (line === 'close') await closePane($)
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
          mode: mode ?? 'graph',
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
  socketPath = ''
  heardListening()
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
 * A message ligament did not draw, as the engine draws it, with a line under it
 * saying why: on the message it is about, where it stays, rather than on the
 * status line, which the next report takes.
 */
// eslint-disable-next-line @typescript-eslint/no-explicit-any -- as `draw`'s.
async function withNote($: EngineInterface, e: any, next: (input: unknown) => unknown, why: string) {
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
async function draw($: EngineInterface, e: any, next: (input: unknown) => unknown) {
  const text = e.props.text

  // The hot path, run for every message on every redraw: two scans and no
  // I/O before a message with neither a fence nor a version's line leaves.
  const hasFence = mayFence(text)
  if (!hasFence && !text.includes('graph ')) return next(e)

  // A message that names a version instead of carrying one: draw what it
  // names, so a prompt can be a reference and still read as a picture.
  const label = hasFence ? undefined : text.match(VERSION_LINE)?.[1]
  if (label !== undefined) {
    // Each bail says why; a silent fall-through looks identical to the mod not
    // running.
    const named = (await graphsIn($, false)).find(g => g.version === label)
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
  parts = await asNumbered($, parts)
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
 * A plan's text with each graph that draws in place of its fence, under its
 * version, and the versions.
 *
 * Text, not elements, because on approval the box is Claude Code's and takes
 * the plan as Markdown; so the drawing is the text kind in a plain block. A
 * graph that will not draw keeps its fence, so the plan still says what it is.
 */
async function drawnPlan(
  $: EngineInterface,
  plan: string,
  room: number,
): Promise<{ text: string; versions: string[] }> {
  const pieces = (await piecesOf($, [plan]))[0] ?? []
  const answers = await Promise.all(
    pieces.map(p => (p.kind === 'graph' ? frameFor($, p.body, 'rows', room) : undefined)),
  )
  // A plan is not rewritten as it is stored, so its graphs carry no label;
  // the engine numbers them as it reads the conversation.
  const kept = await graphsIn($, false)
  const versions: string[] = []
  let text = ''
  pieces.forEach((piece, i) => {
    if (piece.kind === 'prose') {
      text += piece.text
      return
    }
    // The titles came back with the frames, from the call that drew them.
    const said = described.get(piece.body)
    const frame = answers[i]?.frame
    const stored = [...kept].reverse().find(g => g.source === piece.body)
    if (stored !== undefined) versions.push(stored.version)
    const line = said === undefined ? '' : versionLine(said, stored ?? piece)
    if (line) text += `\`${line}\`\n`
    text += frame?.kind === 'rows' && fits(frame, room) ? `\`\`\`\n${frame.text}\n\`\`\`` : piece.fence
  })
  return { text, versions }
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
 * under its version.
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
  let drawn: { text: string; versions: string[] }
  try {
    drawn = await drawnPlan($, plan, room)
  } catch (error) {
    return withNote($, e, next, `the plan's graphs not drawn — ${String(error)}`)
  }
  const { text, versions } = drawn
  if (versions.length > 0) $.ui.log(`graph: plan ${versions.join(' ')}`, { to: 'debug' })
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
        $.ui.toast(`ligament: ${skipped.join(', ')} could not be drawn (${error}), so ${graph.version} is open`)
      }
      return graph
    }
    skipped.push(graph.version)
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
 * A prompt graph fence naming a `parent=`, which is what the canvas fills one
 * with: only such a prompt is mended, since a graph that builds on nothing
 * here is the person's own and no version.
 */
const NAMES_A_PARENT = /^ {0,3}(?:`{3,}|~{3,})(?:graph|mermaid)\b[^\n]*\sparent=/m

/** The canvas's line once `mend` has numbered it: `graph login-flow@4 — …`. */
const SENT_LINE = /^graph [^ ]+@[0-9]+ — /

/**
 * A prompt with each graph that names a parent here numbered by the engine,
 * and the canvas's own line above it, while untouched, given the number too.
 * Nothing else changes. Anything that goes wrong sends the prompt as typed.
 * A line given without its graph was numbered once already, and its words
 * still say whether the graph was edited by hand, so only its number moves.
 */
async function mend(
  $: EngineInterface,
  text: string,
  history: Said[],
  filled?: { line: string; graph?: string },
): Promise<string> {
  const { exitCode, stdout } = await $.process.run([binary, 'lineage', '--mend'], {
    stdin: JSON.stringify({ text, filled: filled?.line, canvas: filled?.graph, history }),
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
    const text = String(block.text)
    const line = text.split('\n').find(said => SENT_LINE.test(said))
    content.push({ ...block, text: await mend($, text, history, line ? { line } : undefined) })
  }
  return next({ ...e, message: { ...e.message, content } })
}

/**
 * A run of text that can carry a graph: whether the model wrote it, which
 * decides how the engine weighs its graphs, and whether it is a plan. A
 * reply's and a plan's graphs are versions; anything else counts only by a
 * `version=` the conversation would have given it.
 */
type Said = { text: string; model: boolean; plan: boolean }

/**
 * How long a reply waits for the conversation, which numbers its versions,
 * before it is stored as written. Reading the conversation from this hook
 * answers in about 2ms and the engine in about 7ms, so this only trips on a
 * stall; a `$` call's wait does not count against a hook's budget, so without
 * it a stall would hold the row.
 */
const FREEZE_MS = 2000

/**
 * What Claude Code appended to a tool's result, after the tool's own output:
 * a prompt the person sent while the model was answering arrives this way,
 * as the model reads it. The output is the tool's, and a graph it printed,
 * a file read or a log, is no version.
 */
function reminders(text: string): string[] {
  return [...text.matchAll(/<system-reminder>([\s\S]*?)<\/system-reminder>/g)].map(found => found[1] ?? '')
}

/**
 * Every run of text in the request messages that can carry a graph. A summary,
 * an instruction or a pasted document arrives as the user's, so the role is
 * the one mark the request form carries of who wrote it.
 *
 * A plan is read twice: as the call presented it, and as its result, which is
 * the plan as approved, with whatever the person changed at the dialog. Any
 * other tool result is read for its reminders alone, as the user's.
 */
function requestTexts(messages: ApiMessage[]): Said[] {
  const plans = new Set<unknown>()
  return messages.flatMap(message => {
    const model = message.role === 'assistant'
    return message.content.flatMap((block): Said[] => {
      if (block.type === 'text' && typeof block.text === 'string') {
        return [{ text: block.text, model, plan: false }]
      }
      if (block.type === 'tool_use' && block.name === PLAN_TOOL) {
        plans.add(block.id)
        return [{ text: planText(block.input), model, plan: true }]
      }
      if (block.type === 'tool_result' && plans.has(block.tool_use_id)) {
        return [{ text: resultText(block.content), model, plan: true }]
      }
      if (block.type === 'tool_result') {
        return reminders(resultText(block.content)).map(text => ({ text, model: false, plan: false }))
      }
      return []
    })
  })
}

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
 * What the summarizer is told when the conversation holds a graph. A message
 * after the summary carries each graph exactly, so a fence copied into the
 * summary spends its length on source the carry already holds.
 */
const SUMMARY_NOTE =
  'A message from ligament after this summary carries the conversation\'s graphs (its ' +
  '```mermaid and ```graph fences) exactly, with their history. Refer to a graph by its ' +
  'version, such as login-flow@2; do not copy a fence into the summary.'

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
    const said: Said[] = [{ text: message.text, model, plan: false }]
    for (const use of message.toolUses) {
      if (use.tool !== PLAN_TOOL) continue
      plans.add(use.tool_use_id)
      said.push({ text: planText(use.input), model, plan: true })
    }
    for (const result of message.toolResults ?? []) {
      if (plans.has(result.tool_use_id)) said.push({ text: result.text, model, plan: true })
    }
    return said.filter(run => mayFence(run.text))
  })
}

type Carried = { text: string; carried: string[]; dropped: string[] }

/** What a compaction keeps of every graph, by `ligament lineage --carry`. */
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
  // Any row appended changes the conversation the drawings are labelled by.
  on('session.append', async ($, e, next) => {
    if (e.agentId === undefined) numbered = undefined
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
      history.push({ text: frozen, model: true, plan: false })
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
    numbered = undefined
    if (!carrying) {
      const made = await next(e)
      numbered = undefined
      return made
    }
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
    numbered = undefined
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
        `ligament: ${lines} graph${lines === 1 ? '' : 's'} carried through the compaction` +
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
    numbered = undefined
    await resolveLook($, options)
    await resolveBrand($)

    // The other half of a reference: a graph travels in the message that
    // carries it, and this points back at one.
    await $.tool.register({
      name: 'graph',
      description:
        'Read a version of a graph this conversation drew, by the label shown above it ' +
        '(login-flow@2), or by the graph\'s name alone for its newest version (login-flow). ' +
        'Answers it as a mermaid fence whose opening line names the version it is and its parent. ' +
        'Called with no version, lists every version and its parent. ' +
        'Use it when a message refers to a graph you cannot see the whole of.',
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

    const kept = await graphsIn($, true)
    if (arg === 'list') {
      if (kept.length === 0) return { text: 'no graph in this conversation' }
      // A header first: the host prefixes this output with the plugin's name,
      // which would otherwise push the first entry out of the column.
      // Each version with its parent, and which is its graph's newest: what
      // the graph's name alone opens, and what a revision usually starts from.
      const lines = kept.map(g => {
        const about = [g.title, g.parent && `parent ${g.parent}`, g.newest && 'newest', g.about || undefined]
          .filter(part => typeof part === 'string' && part !== '')
          .join(' · ')
        return `  ${g.version}  ${about}`
      })
      return {
        text: [`${kept.length} version${kept.length === 1 ? '' : 's'}:`, ...lines].join('\n'),
      }
    }

    // A label opens that version, a graph's name its newest, a path a file,
    // and nothing the newest one that draws.
    const stored = arg ? named(kept, arg) : await newestThatDraws($, kept)
    const source = stored?.source ?? (arg && !VERSION_SHAPE.test(arg) ? await $.fs.read(arg).catch(() => '') : '')
    if (!source) {
      if (arg) return { text: `no ${arg} in this conversation — /graph list shows the versions there are` }
      return { text: 'no graph in this conversation' }
    }
    openedVersion = stored?.version
    openedInPlan = stored?.inPlan ?? false
    // In the drawing's own words, so a version reads the same everywhere.
    openedLine =
      stored === undefined
        ? undefined
        : [stored.version, stored.title, stored.parent === undefined ? undefined : `parent ${stored.parent}`]
            .filter(part => part !== undefined)
            .join(' · ')

    // A canvas is panned, not scaled: it opens at the pane's size and the
    // person moves around inside it.
    const columns = Math.max(20, Math.min(512, Math.round(e.presentation.columns / 2) - 2))
    const rows = 20
    openedLeft = (await describe($, source))?.left
    await $.ui.open({
      id: PANE,
      title: stored === undefined ? arg || 'graph' : [stored.version, stored.title].filter(Boolean).join(' · '),
      focus: true,
      columns: columns + 2,
      rows: rows + LEGEND_ROWS + (openedLine ? 1 : 0) + 2,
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
          e.props.scroll.bodyRows -
            LEGEND_ROWS -
            (openedLine ? 1 : 0) -
            (openedLeft ? 1 : 0) -
            (e.surface === 'desktop' ? 2 : 0),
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
        {/* In the body as well as the title, which a host may cut short. */}
        {openedLine ? labelled(Text, openedLine) : null}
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
          <Text dimColor wrap="truncate-end">{`left out: ${openedLeft}`}</Text>
        ) : null}
        {/* A row of its own: beside the buttons a docked pane leaves it a dozen
            cells. The rest of the keys are the engine's, behind `?`. */}
        <Text wrap="truncate-end">
          {(HINTS[frame.mode] ?? HINTS.graph).map(([key, does]) => (
            <Text key={key}>
              <Text backgroundColor="subtle" color="text">{` ${key} `}</Text>
              <Text dimColor>{` ${does}   `}</Text>
            </Text>
          ))}
        </Text>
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
    await send($, forChild)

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
  // Escape hands the keys back to the prompt and never reaches the canvas, and
  // nothing says the canvas lost them. A key typed into the prompt while a name
  // is still open on the canvas is the first sign the person left it, so the
  // engine is told to give the name up: what Escape means everywhere else.
  on('prompt.edit', ($, e, next) => {
    if (isRunning && frame?.isEditing) void send($, ['cancel'])
    return next(e)
  })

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
    const asked = (e as { version?: unknown }).version
    const word = typeof asked === 'string' ? asked.trim() : ''
    const kept = await graphsIn($, true)
    if (!word) {
      const lines = kept.map(g => `${g.version}${g.parent ? ` parent=${g.parent}` : ''}: ${g.about}`)
      return { result: lines.length ? lines.join('\n') : NONE }
    }
    const stored = named(kept, word)
    if (stored === undefined) {
      const has = kept.map(g => g.version).join(', ')
      return {
        deny: has
          ? `no version ${word} in this conversation, which has ${has}; ${GONE}`
          : `no version ${word}. ${NONE}`,
      }
    }
    // As the conversation holds it, so a name alone says which version it
    // named. A line above the body instead would end up inside a fence the
    // model copies it into, where it hides the title's frontmatter.
    const parent = stored.parent === undefined ? '' : ` parent=${stored.parent}`
    return { result: `\`\`\`mermaid version=${stored.version}${parent}\n${stored.source.trimEnd()}\n\`\`\`` }
  })

  on('ui.close', async ($, e, next) => {
    if (e.id === PANE) await letChildGo($)
    return next(e)
  })
}
