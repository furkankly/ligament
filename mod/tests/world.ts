import type { ApiMessage } from 'claude-code'
import { mock, type TestBody } from 'claude-code/testing'

export type On = Parameters<TestBody>[1]
export type Engine = Parameters<TestBody>[0]

// The world a canvas runs in, for the tests of it. Nothing sits beneath the
// plugin: each hook here stands for the engine, the file system or the canvas
// child.

export const BODY = '---\ntitle: Flow\n---\nflowchart LR\n  a --> b\n'
export const DIR = '/tmp/ligament.0123abcd'
export const SOCKET = `${DIR}/s`

/** Ten by three blank cells, as `render --cells` packs them. */
export const BLANK = btoa(String.fromCharCode(0x20, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0, 1).repeat(30))

export const PANE = {
  plugin: 'ligament',
  component: 'Pane',
  requestId: 'ligament',
  props: {
    title: 'flow@1 · Flow',
    isFocused: true,
    bodyColumns: 80,
    placement: 'dock',
    scroll: { offset: 0, bodyRows: 30 },
    view: {},
  },
} as const

/** A version as a stub engine lists one. */
export type StubListed = { version: string; parent?: string; body: string; end: boolean; newest: boolean }

/**
 * A stand-in for `ligament lineage --show` over the versions a stub lists:
 * enough of the engine's answer to say what the mod did with it. The engine's
 * own tests hold the words and the grammar.
 */
export function showStub(listed: readonly StubListed[], stdin: unknown): string {
  const ask = JSON.parse(String(stdin)) as { word?: string; text?: string }
  const word = ask.word ?? ask.text?.match(/^graph (\S+@\d+)/m)?.[1]
  if (word === undefined) return '{}'
  if (word === '') return JSON.stringify({ version: listed.at(-1), result: listed.map(l => l.version).join('\n') })
  const label = /@\d+$/.test(word) ? word : undefined
  const version = listed.find(l => l.version === word) ?? listed.find(l => l.newest && l.version.startsWith(`${word}@`))
  if (version === undefined) {
    return JSON.stringify({ label, deny: `no version ${word}; a version a /compact did not carry is not part of it` })
  }
  const parent = version.parent === undefined ? '' : ` parent=${version.parent}`
  const result = `\`\`\`mermaid version=${version.version}${parent}\n${version.body.trimEnd()}\n\`\`\``
  return JSON.stringify({ label, version, result })
}

/**
 * A stand-in for `ligament lineage --fill`: the prompt in full, or by label
 * when a listed version holds the same source. Nothing, as the engine exits,
 * for a line that is no JSON.
 */
export function fillStub(listed: readonly StubListed[], stdin: unknown): string | undefined {
  const ask = JSON.parse(String(stdin)) as { emitted: string; opened?: string }
  let emitted: { graph: string; changes?: string }
  try {
    emitted = JSON.parse(ask.emitted) as typeof emitted
  } catch {
    return undefined
  }
  const changed = emitted.changes || 'edited'
  const same = listed.find(l => l.body === emitted.graph)?.version
  if (same !== undefined) return JSON.stringify({ text: `graph ${same} — ${changed}`, same })
  const name = ask.opened?.slice(0, ask.opened.lastIndexOf('@'))
  const line = name ? `graph ${name} — ${changed} (parent ${ask.opened})` : `graph — ${changed}`
  const parent = ask.opened ? ` parent=${ask.opened}` : ''
  return JSON.stringify({
    text: `${line}\n\n\`\`\`graph${parent}\n${emitted.graph.trimEnd()}\n\`\`\`\n`,
    filled: { line, graph: emitted.graph },
  })
}

/** A stand-in for the engine's content hash: the same for the same source. */
function hashOf(source: unknown): string {
  let sum = 0
  for (const letter of String(source)) sum = (sum * 31 + (letter.codePointAt(0) ?? 0)) % 0xffffff
  return `g${sum.toString(16).padStart(6, '0')}`
}

/**
 * The world the canvas runs in: a conversation holding `flow@1`, an engine
 * that lists and draws it, a socket whose posts the test can hold or fail, and
 * a canvas child that says it listens, prints a frame, and then whatever the
 * test tells it to.
 */
export function world(on: On) {
  const request: ApiMessage[] = [
    { role: 'assistant', content: [{ type: 'text', text: `\`\`\`mermaid version=flow@1\n${BODY}\`\`\`` }] },
  ]
  on('session.messages', (_, e) => ({ value: e.as === 'api' ? request : [] }))
  const runs: string[][] = []
  const listed: StubListed[] = [{ version: 'flow@1', body: BODY, end: true, newest: true }]
  on('process.run', (_, e) => {
    runs.push([...e.argv])
    let stdout = ''
    let exitCode = 0
    let stderr = ''
    if (e.argv[1] === 'lineage' && e.argv[2] === '--list') stdout = JSON.stringify(listed)
    else if (e.argv[1] === 'lineage' && e.argv[2] === '--show') stdout = showStub(listed, e.init?.stdin)
    else if (e.argv[1] === 'lineage' && e.argv[2] === '--fill') {
      const fill = fillStub(listed, e.init?.stdin)
      stdout = fill ?? ''
      if (fill === undefined) {
        exitCode = 1
        stderr = 'the canvas sent something unreadable\n'
      }
    } else if (e.argv[1] === 'render') stdout = `hash ${hashOf(e.init?.stdin)}\ntitle Flow\nabout a graph\n10 3 ${BLANK}\n`
    else if (e.argv[1] === 'hash') stdout = `hash ${hashOf(e.init?.stdin)}\ntitle Flow\nabout a graph\n`
    return { value: { exitCode, stdout, stderr, isStdoutTruncated: false, isStderrTruncated: false } }
  })
  on('ui.open', () => ({ value: { isPlaced: true } }))
  on('ui.close', () => ({ value: undefined }))
  const fills: string[] = []
  let takesFill = true
  on('prompt.fill', (_, e) => {
    if (takesFill) fills.push(e.text)
    return takesFill ? { isFilled: true } : { isFilled: false, refusal: 'dialog' as const }
  })
  const blits: string[] = []
  on('ui.blit', (_, e) => {
    blits.push(e.key)
    return { value: {} }
  })
  on('ui.status', () => ({ value: undefined }))
  on('ui.toast', () => ({ value: undefined }))

  // The socket: every post recorded, held while the test holds it, and
  // answered as the child would unless the test has it fail.
  const posts: string[] = []
  let gate: Promise<void> | undefined
  let open = 0
  let most = 0
  let failing = 0
  on('http.fetch', async (_, e) => {
    if (e.init?.socketPath !== SOCKET) throw new Error(`a fetch to ${e.url}, not the socket`)
    open += 1
    most = Math.max(most, open)
    if (gate !== undefined) await gate
    posts.push(typeof e.init.body === 'string' ? e.init.body : '')
    open -= 1
    const status = failing > 0 ? 503 : 200
    failing = Math.max(0, failing - 1)
    return { value: { status, ok: status === 200, headers: {}, text: '' } }
  })

  // The child: it listens and draws a frame, unless the test has it start
  // silent, then each line the test hands it.
  const said: { stream: 'stdout' | 'stderr'; text: string }[] = []
  const spawned: string[][] = []
  let wake: (() => void) | undefined
  let isSilent = false
  on('process.spawn', async function* (_, e) {
    spawned.push([...e.argv])
    if (!isSilent) yield { stream: 'stdout' as const, text: `listening ${SOCKET}\n10 3 normal ${BLANK}\n` }
    for (;;) {
      while (said.length === 0) await new Promise<void>(resolve => (wake = resolve))
      const next = said.shift()
      if (next === undefined) continue
      if (next.text === 'exit\n') return { value: { code: 0, signal: null } }
      yield next
    }
  })

  return {
    posts,
    blits,
    /** What the prompt box was filled with. */
    fills,
    /** The prompt box takes nothing from here on, as under a dialog. */
    refuseFill() {
      takesFill = false
    },
    /** Every command run, as its words. */
    runs,
    /** Every child started, as its words. */
    spawned,
    /** The next child says nothing until the test has it speak. */
    startSilent() {
      isSilent = true
    },
    /** The most posts ever in flight together. */
    mostAtOnce: () => most,
    /** Has the next `count` posts answered as a child that did not take them. */
    fail(count: number) {
      failing = count
    },
    /** Holds every post until the returned call lets them go. */
    hold() {
      let release: () => void = () => undefined
      gate = new Promise<void>(resolve => (release = resolve))
      return () => {
        gate = undefined
        release()
      }
    },
    /** A line the child prints on stdout. */
    say(line: string) {
      said.push({ stream: 'stdout', text: `${line}\n` })
      wake?.()
    },
    /** What the child prints on stderr. */
    complain(text: string) {
      said.push({ stream: 'stderr', text })
      wake?.()
    },
  }
}

/** The numbered lines of one post. */
export const linesOf = (text: string | undefined) =>
  (text ?? '')
    .split('\n')
    .filter(Boolean)
    .map(line => ({ seq: Number(line.split(' ')[0]), line: line.slice(line.indexOf(' ') + 1) }))

/** What the child applies of every post: each line once, by its number, in order. */
export const applied = (posts: string[]) => {
  let highest = 0
  return posts.flatMap(linesOf).filter(l => l.seq > highest && ((highest = l.seq), true))
}

/** Lets pending work run: the canvas starts, a frame arrives, a write lands. */
export async function settle() {
  for (let i = 0; i < 20; i += 1) await new Promise(resolve => setTimeout(resolve, 0))
}

/** `/graph flow@1`, its pane drawn, its child started and its first frame in. */
export async function opened($: Engine, on: On, prepare?: (files: ReturnType<typeof world>) => void) {
  const clock = mock.clock(on)
  const files = world(on)
  prepare?.(files)
  await $.command.run({
    command: 'graph',
    args: 'flow@1',
    presentation: { isFullscreen: true, columns: 160 },
  } as never)
  const ui = await $.ui.mount({ ...PANE, surface: 'terminal' })
  // The pane's size is known once drawn; the sync timer then starts the child.
  await clock.advance(200)
  await settle()
  await clock.advance(200)
  await settle()
  return { ui, files, clock }
}

/** What the canvas overlay posts: input lines numbered from `from`. */
export const post = (from: number, lines: string[]) => ({
  lines: lines.map((line, i) => ({ seq: from + i, line })),
  have: 0,
})

