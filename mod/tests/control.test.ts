import type { ApiMessage } from 'claude-code'
import { expect, mock, test, type TestBody } from 'claude-code/testing'

type On = Parameters<TestBody>[1]
type Engine = Parameters<TestBody>[0]

// Nothing sits beneath the plugin: each hook here stands for the engine, the
// file system or the canvas child. The canvas's control file is the channel
// under test: what the host writes into it, in what order, and what it keeps.

const BODY = '---\ntitle: Flow\n---\nflowchart LR\n  a --> b\n'
const DIR = '/tmp/ligament-test'
const CONTROL = `${DIR}/control`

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
 * that lists and draws it, a control file whose writes the test can hold, and
 * a canvas child that prints a frame and then whatever the test tells it to.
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
    return { value: { exitCode: 0, stdout, stderr: '', isStdoutTruncated: false, isStderrTruncated: false } }
  })
  on('ui.open', () => ({ value: { isPlaced: true } }))
  on('ui.close', () => ({ value: {} }))
  const blits: string[] = []
  on('ui.blit', (_, e) => {
    blits.push(e.key)
    return { value: {} }
  })
  on('ui.status', () => ({ value: undefined }))
  on('ui.toast', () => ({ value: undefined }))

  // The control file: every write recorded, and held while the test holds it.
  const writes: string[] = []
  let gate: Promise<void> | undefined
  let open = 0
  let most = 0
  on('fs.write', async (_, e) => {
    if (e.path === CONTROL && e.text !== '') {
      open += 1
      most = Math.max(most, open)
      if (gate !== undefined) await gate
      writes.push(e.text)
      open -= 1
    }
    return { value: undefined }
  })

  // The child: a frame first, then each line the test hands it.
  const said: string[] = []
  let wake: (() => void) | undefined
  on('process.spawn', async function* () {
    yield { stream: 'stdout' as const, text: `10 3 normal ${BLANK}\n` }
    for (;;) {
      while (said.length === 0) await new Promise<void>(resolve => (wake = resolve))
      const line = said.shift() ?? ''
      if (line === 'exit') return { code: 0 }
      yield { stream: 'stdout' as const, text: `${line}\n` }
    }
  })

  return {
    writes,
    blits,
    /** The most control-file writes ever in flight together. */
    mostAtOnce: () => most,
    /** Holds every control-file write until the returned call lets them go. */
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

/** The numbered lines the last write left in the control file. */
const linesOf = (text: string | undefined) =>
  (text ?? '')
    .split('\n')
    .filter(Boolean)
    .map(line => ({ seq: Number(line.split(' ')[0]), line: line.slice(line.indexOf(' ') + 1) }))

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
  return { ui, files }
}

/** What the canvas overlay posts: input lines numbered from `from`. */
const post = (from: number, lines: string[]) => ({
  lines: lines.map((line, i) => ({ seq: from + i, line })),
  have: 0,
})

test('a write waits for the one before it, so the last to land holds every line', async ($, on) => {
  const { ui, files } = await opened($, on)
  const release = files.hold()

  await ui.post(post(1, ['key a']), { in: 'input' })
  await ui.post(post(2, ['key b']), { in: 'input' })
  await settle()
  release()
  await settle()

  expect(files.mostAtOnce(), 'two writes were in flight together').toBe(1)
  const last = linesOf(files.writes.at(-1)).map(l => l.line)
  expect(last).toContain('key a')
  expect(last).toContain('key b')
  files.say('exit')
})

test('no line leaves the file before the child has said it applied it', async ($, on) => {
  const { ui, files } = await opened($, on)
  // Not q, s or x, which close the pane, send it and mark a node.
  const plain = 'abcdefghijklmnoprtuvwyz'
  const keys = Array.from({ length: 70 }, (_, i) => `key ${plain[i % plain.length]}`)

  await ui.post(post(1, keys), { in: 'input' })
  await settle()

  const last = linesOf(files.writes.at(-1))
  expect(last.filter(l => l.line.startsWith('key ')).length).toBe(70)
  files.say('exit')
})

/** What the control file has held, in order, without the pane's own resizes. */
const toChild = (writes: string[]) =>
  linesOf(writes.at(-1))
    .map(l => l.line)
    .filter(line => !line.startsWith('resize '))

test('an edit in the same post as `s` reaches the child ahead of the send', async ($, on) => {
  const { ui, files } = await opened($, on)

  await ui.post(post(1, ['key x', 'key s']), { in: 'input' })
  await settle()

  expect(toChild(files.writes)).toEqual(['key x', 'emit'])
  files.say('exit')
})

test('a line after `s` in the same post still reaches the child', async ($, on) => {
  const { ui, files } = await opened($, on)

  await ui.post(post(1, ['key s', 'key a']), { in: 'input' })
  await settle()

  expect(toChild(files.writes)).toEqual(['emit', 'key a'])
  files.say('exit')
})

test('`s` then `q` in one post sends the graph before the pane closes', async ($, on) => {
  const { ui, files } = await opened($, on)

  await ui.post(post(1, ['key s', 'key q']), { in: 'input' })
  await settle()

  expect(toChild(files.writes)).toEqual(['emit', 'quit'])
  files.say('exit')
})

test('`q` then `s` in one post closes the pane and sends nothing', async ($, on) => {
  const { ui, files } = await opened($, on)

  await ui.post(post(1, ['key q', 'key s']), { in: 'input' })
  await settle()

  expect(toChild(files.writes)).toEqual(['quit'])
  files.say('exit')
})

test('while a name is being typed, `s` and `q` are text', async ($, on) => {
  const { ui, files } = await opened($, on)
  files.say(`10 3 editing ${BLANK}`)
  await settle()

  await ui.post(post(1, ['key s', 'key q']), { in: 'input' })
  await settle()

  expect(toChild(files.writes)).toEqual(['key s', 'key q'])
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
  files.say('exit')
})

test('a line the child said it applied is left out of the next write', async ($, on) => {
  const { ui, files } = await opened($, on)
  await ui.post(post(1, ['key a', 'key b', 'key c']), { in: 'input' })
  await settle()
  const before = linesOf(files.writes.at(-1))
  const confirmed = before[before.length - 1]?.seq ?? 0

  files.say(`applied ${confirmed}`)
  await settle()
  await ui.post(post(4, ['key d']), { in: 'input' })
  await settle()

  const after = linesOf(files.writes.at(-1))
  expect(after.map(l => l.line)).toEqual(['key d'])
  expect(after.every(l => l.seq > confirmed)).toBe(true)
  files.say('exit')
})
