import type { ApiMessage } from 'claude-code'
import { expect, mock, test, type TestBody } from 'claude-code/testing'
import { showStub } from './world'

type On = Parameters<TestBody>[1]

// Nothing sits beneath the plugin: each hook here stands for the engine.

const FIRST = '---\ntitle: Flow\n---\nflowchart LR\n  a --> b\n'
const SECOND = '---\ntitle: Flow\n---\nflowchart LR\n  a --> b\n  b --> c\n'

const ORPHAN = '---\ntitle: Orphan\n---\nflowchart LR\n  x --> y\n'

/** The versions the engine numbers the conversation's graphs as, by body. */
const LISTED: Record<string, string> = { [FIRST]: 'flow@1', [SECOND]: 'flow@2', [ORPHAN]: 'orphan@1' }

/**
 * Ten by three blank cells as `render --cells` packs them: each a space and
 * the default colour twice, three little-endian words.
 */
const BLANK = btoa(String.fromCharCode(0x20, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0, 1).repeat(30))

const fence = (info: string, body: string) => `\`\`\`mermaid${info}\n${body}\`\`\``

/**
 * A conversation holding `held`, each with the role given; `fence` reads a
 * fence's own words, as the engine's `fences` does, and the listing numbers
 * only what the conversation holds and believes.
 */
function conversation(
  on: On,
  held: { role: 'user' | 'assistant'; text: string }[],
  believed: string[],
  /** Whether the engine answers when asked to label against the conversation. */
  labels = true,
) {
  const request: ApiMessage[] = held.map(({ role, text }) => ({ role, content: [{ type: 'text', text }] }))
  const seen = { count: 0, statuses: [] as string[], debug: [] as string[], notices: [] as string[] }
  on('session.messages', (_, e) => {
    if (e.as === 'api') seen.count += 1
    return { value: e.as === 'api' ? request : [] }
  })
  // What draws a message when no plugin does, and the status line: neither is
  // what these tests look at.
  on('ui.render', ($, e) => {
    const { Text } = $.ui.resolve(e)
    return Text({ children: String((e.props as { text?: unknown }).text ?? '') })
  })
  on('ui.status', (_, e) => {
    seen.statuses.push(e.text ?? '')
    return { value: undefined }
  })
  on('ui.log', (_, e) => {
    ;(e.to === 'debug' ? seen.debug : seen.notices).push(e.text)
    return { value: undefined }
  })
  on('process.run', (_, e) => {
    const stdin = String(e.init?.stdin)
    let stdout = ''
    let exitCode = 0
    // The versions the conversation holds and believes, as the engine lists them.
    const listing = (history: { text: string }[]) => {
      const bodies = history.flatMap(({ text }) => {
        const body = text.match(/```mermaid[^\n]*\n([\s\S]*?)```/)?.[1]
        return body !== undefined && believed.includes(body) ? [body] : []
      })
      return [...new Set(bodies)].map(body => ({
        version: LISTED[body] ?? '',
        parent: body === SECOND ? 'flow@1' : undefined,
        body,
        end: body === SECOND,
        newest: body === SECOND,
      }))
    }
    if (e.argv[1] === 'fences') {
      // A list of texts is cut by each fence's own words; with the
      // conversation, each graph is labelled as the listing holds its body.
      const asked = JSON.parse(stdin) as string[] | { texts: string[]; history: { text: string }[] }
      const texts = Array.isArray(asked) ? asked : asked.texts
      const listed = Array.isArray(asked) ? undefined : listing(asked.history)
      if (listed !== undefined && !labels) exitCode = 1
      stdout = JSON.stringify(
        texts.map(text => {
          const found = text.match(/```mermaid([^\n]*)\n([\s\S]*?)```/)
          if (found === null) return [{ kind: 'prose', text }]
          const [, info = '', body = ''] = found
          const own = { version: info.match(/version=(\S+)/)?.[1], parent: info.match(/parent=(\S+)/)?.[1] }
          const held = listed?.find(l => l.body === body)
          const said = listed === undefined ? own : { version: held?.version, parent: held?.parent }
          return [{ kind: 'graph', fence: found[0], body, ...said }]
        }),
      )
    } else if (e.argv[1] === 'render') {
      const title = stdin.match(/^title: (.*)$/m)?.[1] ?? ''
      stdout = `hash g000001\ntitle ${title}\nabout a graph\n10 3 ${BLANK}\n`
    } else if (e.argv[1] === 'lineage' && e.argv[2] === '--freeze') {
      // A parent naming nothing here is taken out and the graph numbered new.
      const { text } = JSON.parse(stdin) as { text: string }
      const dropped = text.includes(' parent=nothing-here@4')
      stdout = JSON.stringify({
        text: text.replace(' parent=nothing-here@4', ' version=orphan@1'),
        links: dropped ? [{ version: 'orphan@1', unresolved: 'nothing-here@4' }] : [],
      })
    } else if (e.argv[1] === 'lineage' && (e.argv[2] === '--list' || e.argv[2] === '--show')) {
      const listed = listing((JSON.parse(stdin) as { history: { text: string }[] }).history)
      stdout = e.argv[2] === '--list' ? JSON.stringify(listed) : showStub(listed, stdin)
    }
    return {
      value: { exitCode, stdout, stderr: '', isStdoutTruncated: false, isStderrTruncated: false },
    }
  })
  return seen
}

/** The words a drawn message shows, its line over the drawing among them. */
async function shown($: Parameters<TestBody>[0], component: 'AssistantMessage' | 'UserMessage', text: string) {
  const tree = await $.ui.render({
    surface: 'terminal',
    component,
    requestId: 'm1',
    viewport: { columns: 80, rows: 40 },
    props: { text, isFirstOfReply: true },
  } as never)
  // The words as a person reads them, a line to each row: a label and the rest
  // of its line are two runs of one Text. The whole tree after them, for what
  // is not words.
  const words = (node: unknown): string => {
    if (typeof node === 'string') return node
    if (Array.isArray(node)) return node.map(words).join('')
    const children = (node as { children?: unknown } | null)?.children
    return children === undefined ? '' : words(children)
  }
  const rows = (tree as { children?: unknown[] } | null)?.children ?? []
  return `${rows.map(words).join('\n')}\n${JSON.stringify(tree)}`
}

test('a reply stored as written is labelled as the engine numbers it, not by its own words', async ($, on) => {
  // A freeze that stalled stored the model's own `version=`, past the next
  // number: the engine lists that graph as flow@2.
  const stalled = fence(' version=flow@9 parent=flow@1', SECOND)
  conversation(
    on,
    [
      { role: 'assistant', text: fence(' version=flow@1', FIRST) },
      { role: 'assistant', text: stalled },
    ],
    [FIRST, SECOND],
  )

  const words = await shown($, 'AssistantMessage', stalled)

  expect(words).toContain('flow@2 · Flow · parent flow@1')
  expect(words).not.toContain('flow@9')
})

test("a person's sketch with a version= of its own is drawn as no version", async ($, on) => {
  const sketch = fence(' version=flow@9', SECOND)
  conversation(
    on,
    [
      { role: 'assistant', text: fence(' version=flow@1', FIRST) },
      { role: 'user', text: sketch },
    ],
    [FIRST],
  )

  const words = await shown($, 'UserMessage', sketch)

  expect(words).toContain('Flow')
  expect(words).not.toContain('flow@9')
})

test('a drawing whose version a compaction did not carry shows no label', async ($, on) => {
  // Above a compaction's summary: still on screen, and its version, flow@2,
  // kept only as a row, so nothing can open it.
  const before = fence(' version=flow@2 parent=flow@1', SECOND)
  conversation(
    on,
    [
      { role: 'user', text: 'This session is being continued…' },
      { role: 'user', text: `Graphs carried over by ligament…\n\n${fence(' version=flow@1', FIRST)}` },
    ],
    [FIRST],
  )

  const words = await shown($, 'AssistantMessage', before)

  expect(words).toContain('Flow')
  expect(words).not.toContain('flow@2')
})

test('a drawing whose version the carry drew keeps its label', async ($, on) => {
  const before = fence(' version=flow@1', FIRST)
  conversation(
    on,
    [
      { role: 'user', text: 'This session is being continued…' },
      { role: 'user', text: `Graphs carried over by ligament…\n\n${before}` },
    ],
    [FIRST],
  )

  const words = await shown($, 'AssistantMessage', before)

  expect(words).toContain('flow@1 · Flow')
})

test('an engine that does not answer leaves every label as written', async ($, on) => {
  const stalled = fence(' version=flow@9 parent=flow@1', SECOND)
  conversation(on, [{ role: 'assistant', text: stalled }], [], false)

  const words = await shown($, 'AssistantMessage', stalled)

  expect(words).toContain('flow@9 · Flow · parent flow@1')
})

test('a conversation that holds no version labels nothing, whatever a fence says', async ($, on) => {
  const stalled = fence(' version=flow@9 parent=flow@1', SECOND)
  conversation(on, [{ role: 'assistant', text: stalled }], [])

  const words = await shown($, 'AssistantMessage', stalled)

  expect(words).not.toContain('flow@9')
})

test('a redraw with nothing new reads nothing, and a new row is read again', async ($, on) => {
  const stalled = fence(' version=flow@9 parent=flow@1', SECOND)
  const seen = conversation(
    on,
    [
      { role: 'assistant', text: fence(' version=flow@1', FIRST) },
      { role: 'assistant', text: stalled },
    ],
    [FIRST, SECOND],
  )

  await shown($, 'AssistantMessage', stalled)
  const first = seen.count
  // The canvas invalidates every message on each frame it draws.
  await shown($, 'AssistantMessage', stalled)
  expect(seen.count, 'a redraw read the conversation again').toBe(first)

  await $.session.append({
    message: { type: 'assistant', role: 'assistant', content: [{ type: 'text', text: 'more' }] },
    door: 'response',
    origin: { kind: 'model', model: 'm' },
    uuid: 'r1',
  })
  const words = await shown($, 'AssistantMessage', stalled)
  expect(seen.count, 'a new row was not read').toBeGreaterThan(first)
  expect(words).toContain('flow@2 · Flow · parent flow@1')
})

test("what the freeze found about a graph is on that graph's label line", async ($, on) => {
  // Stored with its parent taken out, then drawn: the drawing's own line comes
  // second and would take the status line from the freeze's.
  const stored = fence(' version=orphan@1', ORPHAN)
  mock.clock(on)
  const seen = conversation(on, [{ role: 'assistant', text: stored }], [ORPHAN])

  await $.session.append({
    message: {
      type: 'assistant',
      role: 'assistant',
      content: [{ type: 'text', text: fence(' parent=nothing-here@4', ORPHAN) }],
    },
    door: 'response',
    origin: { kind: 'model', model: 'm' },
    uuid: 'r1',
  })
  const words = await shown($, 'AssistantMessage', stored)

  expect(words).toContain(
    'orphan@1 · Orphan · parent=nothing-here@4 named no version, so this is a new graph',
  )
  expect(seen.statuses.join('\n')).not.toContain('drew')
})

test("a drawing's size and the room it had go to the debug log alone", async ($, on) => {
  const stored = fence(' version=flow@1', FIRST)
  const seen = conversation(on, [{ role: 'assistant', text: stored }], [FIRST])

  await shown($, 'AssistantMessage', stored)

  expect(seen.debug.join('\n')).toContain('drew 10x3 as cells in 80 cols · flow@1')
  expect(seen.statuses.join('\n')).not.toContain('drew')
  expect(seen.notices).toEqual([])
})

test('a version named on its own line that the conversation lacks is said on that message', async ($, on) => {
  const seen = conversation(on, [{ role: 'assistant', text: fence(' version=flow@1', FIRST) }], [FIRST])

  const words = await shown($, 'AssistantMessage', 'graph flow@7')

  expect(words).toContain('flow@7 is not in this conversation')
  expect(seen.statuses).toEqual([])
})
