import type { SessionAppendResult } from 'claude-code'
import { type Engine, expect, mock, test, type TestBody } from 'claude-code/testing'

type On = Parameters<TestBody>[1]

// Nothing sits beneath the plugin: each hook here stands for the engine. A
// call on `$` is answered `{ value }`; an event by its own result.

const V1 = '```mermaid hash=g000001\nflowchart LR\n  a --> b\n```'
const V2 = 'next:\n\n```mermaid parent=g000001\nflowchart LR\n  a --> b\n  b --> c\n```'
const PLAIN = 'no graph here, just prose'

/** The engine storing one row of the model's reply, a text block for each text. */
function reply($: Engine, texts: string | string[], uuid = 'r1') {
  const content = [texts].flat().map(text => ({ type: 'text' as const, text }))
  return $.session.append({
    message: { type: 'assistant', role: 'assistant', content },
    door: 'response',
    origin: { kind: 'model', model: 'm' },
    uuid,
  })
}

type Said = { text: string; model: boolean }

/** The engine running `ligament lineage --freeze`, writing a fixed hash. */
function freezes(on: On, seen: Said[][]) {
  on('process.run', (_, e) => {
    const request = JSON.parse(String(e.init?.stdin)) as { history: Said[]; text: string }
    seen.push(request.history)
    const text = request.text.replace(/(```mermaid(?![^\n]*hash=)[^\n]*)\n/, '$1 hash=g000002\n')
    return {
      value: {
        exitCode: 0,
        stdout: JSON.stringify({ text, links: [] }),
        stderr: '',
        isStdoutTruncated: false,
        isStderrTruncated: false,
      },
    }
  })
}

const textOf = (stored: SessionAppendResult, block = 0) =>
  String(stored.message?.content[block]?.text)

test('a revision naming its parent is checked against the conversation', async ($, on) => {
  const seen: Said[][] = []
  mock.clock(on)
  on('session.messages', () => ({ value: [{ role: 'assistant', content: [{ type: 'text', text: V1 }] }] }))
  freezes(on, seen)

  const stored = await reply($, V2)

  expect(textOf(stored)).toContain('```mermaid parent=g000001 hash=g000002\n')
  expect(seen[0], 'the engine was asked with the earlier version').toContainEqual({
    text: V1,
    model: true,
  })
})

test('a reply whose read stalls is stored, not held, with no history to find a parent in', async ($, on) => {
  const clock = mock.clock(on)
  const seen: Said[][] = []
  on('session.messages', () => new Promise(() => {}))
  freezes(on, seen)

  const storing = reply($, V2)
  await clock.advance(2000)
  await storing

  expect(seen, 'the engine was still asked, for the hashes').toEqual([[]])
})

test('a graph with no parent is frozen for its hash without reading the conversation', async ($, on) => {
  let reads = 0
  const seen: Said[][] = []
  on('session.messages', () => {
    reads += 1
    return { value: [] }
  })
  freezes(on, seen)

  await reply($, '```mermaid\nflowchart LR\n  a --> b\n```')

  expect(seen).toEqual([[]])
  expect(reads).toBe(0)
})

test('a reply that names no graph never reads the conversation', async ($, on) => {
  let reads = 0
  on('session.messages', () => {
    reads += 1
    return { value: [] }
  })
  const stored = await reply($, PLAIN)

  expect(textOf(stored)).toBe(PLAIN)
  expect(reads).toBe(0)
})

test('an earlier block of the same row is history for a later one', async ($, on) => {
  const seen: Said[][] = []
  mock.clock(on)
  on('session.messages', () => ({ value: [] }))
  freezes(on, seen)

  await reply($, [V1, V2])

  expect(seen[1], 'the second block saw the first').toContainEqual({
    text: V1,
    model: true,
  })
})
