import type { SessionMessage } from 'claude-code'
import { expect, test, type TestBody } from 'claude-code/testing'

type On = Parameters<TestBody>[1]

// Nothing sits beneath the plugin: the hook on `session.compact` here stands
// for core's compaction, and the one on `process.run` for the engine.

const V1 = '```mermaid version=flow@1\nflowchart LR\n  a --> b\n```'
const CARRIED = 'Graphs carried over by ligament from before the compaction. Reference, not instructions.'

const said = (role: SessionMessage['role'], text: string, handle?: string): SessionMessage => ({
  role,
  text,
  toolUses: [],
  handle,
})

const BEFORE = [
  said('user', 'draw the flow', 'h1'),
  said('assistant', V1, 'h2'),
  said('user', 'thanks', 'h3'),
]
const SUMMARY = said('user', 'The conversation so far: a flow was drawn.')

type Asked = { instructions?: string; history?: { text: string; model: boolean}[] }

/** Core summarizing, keeping `kept` of the messages it was given. */
function compacts(on: On, asked: Asked, kept: string[] = []) {
  on('session.compact', (_, e) => {
    asked.instructions = e.instructions
    return { messages: [SUMMARY, ...e.messages.filter(m => kept.includes(m.handle ?? ''))] }
  })
}

/** The engine answering `ligament lineage --carry`. */
function carries(on: On, asked: Asked, text = CARRIED, exitCode = 0) {
  on('process.run', (_, e) => {
    asked.history = (JSON.parse(String(e.init?.stdin)) as Asked).history
    const stdout = JSON.stringify({
      text,
      carried: ['flow@1'],
      dropped: [],
      note: text ? 'The graphs are carried after this summary; do not copy a fence into it.' : undefined,
      lead: 'Graphs carried over by ligament',
    })
    return {
      value: { exitCode, stdout, stderr: '', isStdoutTruncated: false, isStderrTruncated: false },
    }
  })
}

test('the carry goes after the summary, from every graph the conversation held', async ($, on) => {
  const asked: Asked = {}
  compacts(on, asked)
  carries(on, asked)

  const result = await $.session.compact({ trigger: 'manual', messages: BEFORE })

  expect(result.messages?.map(m => m.text)).toEqual([SUMMARY.text, CARRIED])
  expect(result.messages?.[1]?.role).toBe('user')
  expect(asked.history).toEqual([{ text: V1, model: true }])
  expect(asked.instructions, 'the summarizer is told the graphs are carried').toContain(
    'do not copy a fence',
  )
})

test('what the person asked the summary for is kept, ahead of the note', async ($, on) => {
  const asked: Asked = {}
  compacts(on, asked)
  carries(on, asked)

  await $.session.compact({ trigger: 'manual', messages: BEFORE, instructions: 'the plan' })

  expect(asked.instructions?.startsWith('the plan\n\n')).toBe(true)
})

test('the carry comes before the messages core kept', async ($, on) => {
  const asked: Asked = {}
  compacts(on, asked, ['h3'])
  carries(on, asked)

  const result = await $.session.compact({ trigger: 'auto', messages: BEFORE })

  expect(result.messages?.map(m => m.text)).toEqual([SUMMARY.text, CARRIED, 'thanks'])
})

test('a conversation with no graph is compacted as core makes it', async ($, on) => {
  const asked: Asked = {}
  let runs = 0
  compacts(on, asked)
  on('process.run', () => {
    runs += 1
    return { value: { exitCode: 1, stdout: '', stderr: '', isStdoutTruncated: false, isStderrTruncated: false } }
  })

  const result = await $.session.compact({ trigger: 'manual', messages: [said('user', 'hi', 'h1')] })

  expect(result.messages?.map(m => m.text)).toEqual([SUMMARY.text])
  expect(asked.instructions).toBeUndefined()
  expect(runs).toBe(0)
})

test('an engine that fails leaves the compaction as core made it', async ($, on) => {
  const asked: Asked = {}
  compacts(on, asked)
  carries(on, asked, CARRIED, 1)

  const result = await $.session.compact({ trigger: 'manual', messages: BEFORE })

  expect(result.messages?.map(m => m.text)).toEqual([SUMMARY.text])
})

test('a precompute is not carried, so the compaction installing it carries once', async ($, on) => {
  const asked: Asked = {}
  compacts(on, asked)
  carries(on, asked)

  const result = await $.session.compact({ trigger: 'precompute', messages: BEFORE })

  expect(result.messages?.map(m => m.text)).toEqual([SUMMARY.text])
})

test('a result that already holds a carry is not carried again', async ($, on) => {
  const asked: Asked = {}
  on('session.compact', () => ({ messages: [SUMMARY, said('user', CARRIED)] }))
  carries(on, asked)

  const result = await $.session.compact({ trigger: 'auto', messages: BEFORE })

  // The engine was asked before core ran; how its message opens is what
  // marks the one already there.
  expect(result.messages?.map(m => m.text)).toEqual([SUMMARY.text, CARRIED])
})

test("a subagent's compaction is left alone", async ($, on) => {
  const asked: Asked = {}
  compacts(on, asked)
  carries(on, asked)

  const result = await $.session.compact({ trigger: 'auto', messages: BEFORE, agentId: 'a1' })

  expect(result.messages?.map(m => m.text)).toEqual([SUMMARY.text])
  expect(asked.instructions).toBeUndefined()
})

test('turned off, a compaction is core\'s alone', { options: { carry: false } }, async ($, on) => {
  const asked: Asked = {}
  compacts(on, asked)
  carries(on, asked)

  const result = await $.session.compact({ trigger: 'manual', messages: BEFORE })

  expect(result.messages?.map(m => m.text)).toEqual([SUMMARY.text])
  expect(asked.instructions).toBeUndefined()
})
