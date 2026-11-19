import type { ApiMessage } from 'claude-code'
import { expect, mock, test, type TestBody } from 'claude-code/testing'

type On = Parameters<TestBody>[1]
type Engine = Parameters<TestBody>[0]

// Nothing sits beneath the plugin: each hook here stands for the engine, the
// file system or the canvas child. The canvas's socket is the channel under
// test: what the host posts to it, in what order, and what it sends again.

const BODY = '---\ntitle: Flow\n---\nflowchart LR\n  a --> b\n'
const DIR = '/tmp/ligament-test'
const SOCKET = `${DIR}/s`

/** Ten by three blank cells, as `render --cells` packs them. */
const BLANK = btoa(String.fromCharCode(0x20, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0, 1).repeat(30))

const PANE = {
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

/**
 * The world the canvas runs in: a conversation holding `flow@1`, an engine
 * that lists and draws it, a socket whose posts the test can hold or fail, and
 * a canvas child that says it listens, prints a frame, and then whatever the
 * test tells it to.
 */
function world(on: On) {
  const request: ApiMessage[] = [
    { role: 'assistant', content: [{ type: 'text', text: `\`\`\`mermaid version=flow@1\n${BODY}\`\`\`` }] },
  ]
  on('session.messages', (_, e) => ({ value: e.as === 'api' ? request : [] }))
  on('process.run', (_, e) => {
    let stdout = ''
    if (e.argv[0] === 'mktemp') stdout = `${DIR}\n`
    else if (e.argv[1] === 'lineage' && e.argv[2] === '--list') {
      stdout = JSON.stringify([{ version: 'flow@1', body: BODY, end: true, newest: true }])
    } else if (e.argv[1] === 'render') stdout = `hash g000001\ntitle Flow\nabout a graph\n10 3 ${BLANK}\n`
    else if (e.argv[1] === 'hash') stdout = 'hash g000002\ntitle Flow\nabout a graph\n'
    return { value: { exitCode: 0, stdout, stderr: '', isStdoutTruncated: false, isStderrTruncated: false } }
  })
  on('ui.open', () => ({ value: { isPlaced: true } }))
  on('ui.close', () => ({ value: {} }))
  on('prompt.fill', () => ({ isFilled: true }))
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

  // The child: a frame first, then each line the test hands it.
  const said: string[] = []
  let wake: (() => void) | undefined
  on('process.spawn', async function* () {
    yield { stream: 'stdout' as const, text: `listening\n10 3 normal ${BLANK}\n` }
    for (;;) {
      while (said.length === 0) await new Promise<void>(resolve => (wake = resolve))
      const line = said.shift() ?? ''
      if (line === 'exit') return { code: 0 }
      yield { stream: 'stdout' as const, text: `${line}\n` }
    }
  })

  return {
    posts,
    blits,
    /** The most posts ever in flight together. */
    mostAtOnce: () => most,
    /** Has the next `count` posts answered as a child that did not take them. */
    fail(count: number) {
      failing = count
    },
    /** Holds every post until the returned call lets them go. */
    hold() {
      let release = () => {}
      gate = new Promise<void>(resolve => (release = resolve))
      return () => {
        gate = undefined
        release()
      }
    },
    /** A line the child prints on stdout. */
    say(line: string) {
      said.push(line)
      wake?.()
    },
  }
}

/** The numbered lines of one post. */
const linesOf = (text: string | undefined) =>
  (text ?? '')
    .split('\n')
    .filter(Boolean)
    .map(line => ({ seq: Number(line.split(' ')[0]), line: line.slice(line.indexOf(' ') + 1) }))

/** What the child applies of every post: each line once, by its number, in order. */
const applied = (posts: string[]) => {
  let highest = 0
  return posts.flatMap(linesOf).filter(l => l.seq > highest && ((highest = l.seq), true))
}

/** Lets pending work run: the canvas starts, a frame arrives, a write lands. */
async function settle() {
  for (let i = 0; i < 20; i += 1) await new Promise(resolve => setTimeout(resolve, 0))
}

/** `/graph flow@1`, its pane drawn, its child started and its first frame in. */
async function opened($: Engine, on: On) {
  const clock = mock.clock(on)
  const files = world(on)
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
const post = (from: number, lines: string[]) => ({
  lines: lines.map((line, i) => ({ seq: from + i, line })),
  have: 0,
})

test('a post waits for the one before it, and every line is carried once', async ($, on) => {
  const { ui, files } = await opened($, on)
  const before = files.posts.length
  const release = files.hold()

  await ui.post(post(1, ['key a']), { in: 'input' })
  await ui.post(post(2, ['key b']), { in: 'input' })
  await settle()
  release()
  await settle()

  expect(files.mostAtOnce(), 'two posts were in flight together').toBe(1)
  const carried = files.posts.slice(before).flatMap(linesOf)
  expect(carried.map(l => l.line)).toEqual(['key a', 'key b'])
  files.say('exit')
})

test('a line whose post was not answered goes again, under the number it had', async ($, on) => {
  const { ui, files, clock } = await opened($, on)
  const before = files.posts.length
  files.fail(1)

  await ui.post(post(1, ['key a']), { in: 'input' })
  await settle()
  await clock.advance(100)
  await settle()

  const tries = files.posts.slice(before).map(linesOf)
  expect(tries.length, 'the post was tried again').toBe(2)
  expect(tries[1]).toEqual(tries[0])

  // And answered, it is not sent a third time with the line after it.
  await ui.post(post(2, ['key b']), { in: 'input' })
  await settle()
  expect(linesOf(files.posts.at(-1)).map(l => l.line)).toEqual(['key b'])
  expect(applied(files.posts.slice(before)).map(l => l.line)).toEqual(['key a', 'key b'])
  files.say('exit')
})

/** What the child has applied, in order, without the pane's own resizes. */
const toChild = (posts: string[]) =>
  applied(posts)
    .map(l => l.line)
    .filter(line => !line.startsWith('resize '))

test('`s` and `q` go to the child with the lines around them, in order', async ($, on) => {
  const { ui, files } = await opened($, on)

  await ui.post(post(1, ['key u', 'key s', 'key a', 'key q']), { in: 'input' })
  await settle()

  expect(toChild(files.posts)).toEqual(['key u', 'key s', 'key a', 'key q'])
  files.say('exit')
})

test('the pane closes when the child says so, and not on a `q` alone', async ($, on) => {
  const { ui, files } = await opened($, on)
  await ui.post(post(1, ['key q']), { in: 'input' })
  await settle()
  expect(toChild(files.posts)).toEqual(['key q'])

  files.say('close')
  await settle()
  expect(toChild(files.posts)).toEqual(['key q', 'quit'])
  files.say('exit')
})

test('a send closes the pane and the child goes with it', async ($, on) => {
  const { ui, files } = await opened($, on)
  await ui.post(post(1, ['key s']), { in: 'input' })
  await settle()

  files.say(`emitted ${JSON.stringify({ changes: 'marked', graph: BODY })}`)
  await settle()
  expect(toChild(files.posts)).toEqual(['key s', 'quit'])
  files.say('exit')
})

test('a same-sized frame paints in place, unless the mode the hint reads has changed', async ($, on) => {
  const { files } = await opened($, on)
  const before = files.blits.length

  files.say(`10 3 normal ${BLANK}`)
  await settle()
  expect(files.blits.length, 'the same mode paints in place').toBe(before + 1)

  files.say(`10 3 editing ${BLANK}`)
  await settle()
  expect(files.blits.length, 'a change of mode redraws the pane').toBe(before + 1)

  files.say(`10 3 editing ${BLANK}`)
  await settle()
  expect(files.blits.length, 'and it paints in place again').toBe(before + 2)

  files.say(`10 3 several ${BLANK}`)
  await settle()
  expect(files.blits.length, 'selecting several is a mode of its own').toBe(before + 2)
  files.say('exit')
})
