import type { ApiMessage, SessionMessage } from 'claude-code'
import { expect, test } from 'claude-code/testing'
import {
  compactedTexts,
  GRAPH_LINE,
  mayFence,
  NAMES_A_PARENT,
  reminders,
  requestTexts,
  resultText,
  sentLine,
  VERSION_LINE,
  VERSION_SHAPE,
} from '../hooks/said'

const FENCE = '```mermaid\nflowchart LR\n  a --> b\n```'

test('a text with no fence mark is never asked about', () => {
  expect(mayFence('a plain reply, with `code` in it')).toBe(false)
  expect(mayFence(FENCE)).toBe(true)
  expect(mayFence('~~~graph\n{}\n~~~')).toBe(true)
})

test('a reply is frozen only when a line opens a graph fence', () => {
  expect(GRAPH_LINE.test(FENCE)).toBe(true)
  expect(GRAPH_LINE.test('text\n   ~~~~graph parent=flow\n')).toBe(true)
  // A fence of something else, an indented code block, a word that only starts so.
  expect(GRAPH_LINE.test('```ts\nconst mermaid = 1\n```')).toBe(false)
  expect(GRAPH_LINE.test('    ```mermaid\n')).toBe(false)
  expect(GRAPH_LINE.test('```mermaidjs\n')).toBe(false)
  expect(GRAPH_LINE.test('see ```mermaid inline')).toBe(false)
})

test('a prompt is mended only when its graph fence names a parent', () => {
  expect(NAMES_A_PARENT.test('```graph parent=flow@1\n{}\n```')).toBe(true)
  expect(NAMES_A_PARENT.test('```mermaid version=flow@2 parent=flow@1\n')).toBe(true)
  expect(NAMES_A_PARENT.test(FENCE)).toBe(false)
  // The words in the prose, or in the graph, are not the fence's.
  expect(NAMES_A_PARENT.test('set parent=flow@1\n```mermaid\n  a --> b\n```')).toBe(false)
  expect(NAMES_A_PARENT.test('```mermaid\n  a[ parent=x]\n```')).toBe(false)
})

test('a label is told from a path, and a line that names one from prose that does not', () => {
  expect(VERSION_SHAPE.test('login-flow@4')).toBe(true)
  for (const not of ['login-flow', 'login-flow@0', 'docs/flow@2.mmd', 'Flow@1', 'flow@1 ']) {
    expect(VERSION_SHAPE.test(not), not).toBe(false)
  }
  expect('graph login-flow@4 — renamed a to b'.match(VERSION_LINE)?.[1]).toBe('login-flow@4')
  expect('first\ngraph flow@12\nlast'.match(VERSION_LINE)?.[1]).toBe('flow@12')
  // Mid-line, with no number, or running on into more of a word.
  expect('the graph flow@1 is here'.match(VERSION_LINE)).toBeNull()
  expect('graph flow — edited'.match(VERSION_LINE)).toBeNull()
  expect('graph flow@1@2'.match(VERSION_LINE)).toBeNull()
  expect('graph flow@1-old'.match(VERSION_LINE)).toBeNull()
})

test("the canvas's line is found once it is numbered, and not before", () => {
  expect(sentLine('graph flow@2 — renamed a (parent flow@1)\n\n```graph parent=flow@1\n```')).toBe(
    'graph flow@2 — renamed a (parent flow@1)',
  )
  expect(sentLine('graph flow — renamed a (parent flow@1)\n')).toBeUndefined()
  expect(sentLine('my own words')).toBeUndefined()
})

test("a tool result's text is read whether it is a string or blocks", () => {
  expect(resultText('plain')).toBe('plain')
  expect(resultText([{ type: 'text', text: 'one' }, { type: 'image' }, { type: 'text', text: 'two' }])).toBe('one\n\ntwo')
  expect(resultText(undefined)).toBe('')
  expect(resultText([null, 3])).toBe('\n')
})

test('each reminder in a tool result is read, and nothing around them', () => {
  const text = 'output\n<system-reminder>first</system-reminder>\nmore\n<system-reminder>\nsecond\n</system-reminder>'
  expect(reminders(text)).toEqual(['first', '\nsecond\n'])
  expect(reminders('no reminder here')).toEqual([])
})

test('the request is read as text blocks by role, and tool results for their reminders alone', () => {
  const request: ApiMessage[] = [
    { role: 'user', content: [{ type: 'text', text: 'draw it' }] },
    {
      role: 'assistant',
      content: [
        { type: 'text', text: FENCE },
        { type: 'tool_use', id: 't1', name: 'Bash', input: { command: `echo '${FENCE}'` } },
      ],
    },
    {
      role: 'user',
      content: [
        {
          type: 'tool_result',
          tool_use_id: 't1',
          content: `${FENCE}\n<system-reminder>sent meanwhile: ${FENCE}</system-reminder>`,
        },
      ],
    },
  ]

  expect(requestTexts(request)).toEqual([
    { text: 'draw it', model: false },
    { text: FENCE, model: true },
    { text: `sent meanwhile: ${FENCE}`, model: false },
  ])
})

test('a compaction is read as each message that may hold a fence, by who wrote it', () => {
  const rows = [
    { role: 'user', text: 'draw it', toolUses: [] },
    { role: 'assistant', text: FENCE, toolUses: [] },
    { role: 'user', text: `mine: ${FENCE}`, toolUses: [] },
  ] as unknown as SessionMessage[]

  expect(compactedTexts(rows)).toEqual([
    { text: FENCE, model: true },
    { text: `mine: ${FENCE}`, model: false },
  ])
})
