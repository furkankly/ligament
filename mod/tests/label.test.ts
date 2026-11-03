import type { ApiMessage } from 'claude-code'
import { expect, test, type TestBody } from 'claude-code/testing'

type On = Parameters<TestBody>[1]

// Nothing sits beneath the plugin: each hook here stands for the engine.

const FIRST = '---\ntitle: Flow\n---\nflowchart LR\n  a --> b\n'
const SECOND = '---\ntitle: Flow\n---\nflowchart LR\n  a --> b\n  b --> c\n'

/** The versions the engine numbers the conversation's graphs as, by body. */
const LISTED: Record<string, string> = { [FIRST]: 'flow@1', [SECOND]: 'flow@2' }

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
function conversation(on: On, held: { role: 'user' | 'assistant'; text: string }[], believed: string[]) {
  const request: ApiMessage[] = held.map(({ role, text }) => ({ role, content: [{ type: 'text', text }] }))
  const reads = { count: 0 }
  on('session.messages', (_, e) => {
    if (e.as === 'api') reads.count += 1
    return { value: e.as === 'api' ? request : [] }
  })
  // What draws a message when no plugin does, and the status line: neither is
  // what these tests look at.
  on('ui.render', () => ({ value: null }))
  on('ui.status', () => ({ value: undefined }))
  on('process.run', (_, e) => {
    const stdin = String(e.init?.stdin)
    let stdout = ''
    if (e.argv[1] === 'fences') {
      const texts = JSON.parse(stdin) as string[]
      stdout = JSON.stringify(
        texts.map(text => {
          const found = text.match(/```mermaid([^\n]*)\n([\s\S]*?)```/)
          if (found === null) return [{ kind: 'prose', text }]
          const [, info = '', body = ''] = found
          return [
            {
              kind: 'graph',
              fence: found[0],
              body,
              version: info.match(/version=(\S+)/)?.[1],
              parent: info.match(/parent=(\S+)/)?.[1],
            },
          ]
        }),
      )
    } else if (e.argv[1] === 'render') {
      stdout = `hash g000001\ntitle Flow\nabout a graph\n10 3 ${BLANK}\n`
    } else if (e.argv[1] === 'lineage' && e.argv[2] === '--list') {
      const { history } = JSON.parse(stdin) as { history: { text: string }[] }
      const bodies = history.flatMap(({ text }) => {
        const body = text.match(/```mermaid[^\n]*\n([\s\S]*?)```/)?.[1]
        return body !== undefined && believed.includes(body) ? [body] : []
      })
      stdout = JSON.stringify(
        [...new Set(bodies)].map(body => ({
          version: LISTED[body],
          parent: body === SECOND ? 'flow@1' : undefined,
          body,
          end: body === SECOND,
          newest: body === SECOND,
        })),
      )
    }
    return {
      value: { exitCode: 0, stdout, stderr: '', isStdoutTruncated: false, isStderrTruncated: false },
    }
  })
  return reads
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
  return JSON.stringify(tree)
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

test('an engine that lists nothing leaves every label as written', async ($, on) => {
  const stalled = fence(' version=flow@9 parent=flow@1', SECOND)
  conversation(on, [{ role: 'assistant', text: stalled }], [])

  const words = await shown($, 'AssistantMessage', stalled)

  expect(words).toContain('flow@9 · Flow · parent flow@1')
})

test('a redraw with nothing new reads nothing, and a new row is read again', async ($, on) => {
  const stalled = fence(' version=flow@9 parent=flow@1', SECOND)
  const reads = conversation(
    on,
    [
      { role: 'assistant', text: fence(' version=flow@1', FIRST) },
      { role: 'assistant', text: stalled },
    ],
    [FIRST, SECOND],
  )

  await shown($, 'AssistantMessage', stalled)
  const first = reads.count
  // The canvas invalidates every message on each frame it draws.
  await shown($, 'AssistantMessage', stalled)
  expect(reads.count, 'a redraw read the conversation again').toBe(first)

  await $.session.append({
    message: { type: 'assistant', role: 'assistant', content: [{ type: 'text', text: 'more' }] },
    door: 'response',
    origin: { kind: 'model', model: 'm' },
    uuid: 'r1',
  })
  const words = await shown($, 'AssistantMessage', stalled)
  expect(reads.count, 'a new row was not read').toBeGreaterThan(first)
  expect(words).toContain('flow@2 · Flow · parent flow@1')
})
