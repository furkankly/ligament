import type { ApiMessage, SessionMessage } from 'claude-code'
import { expect, test, type TestBody } from 'claude-code/testing'

type On = Parameters<TestBody>[1]

// Nothing sits beneath the plugin: each hook here stands for the engine.

const KEPT = 'flowchart LR\n  a --> b\n'
const APPROVED = 'flowchart TB\n  plan --> edited\n'
const COMPACTED = 'flowchart LR\n  old --> gone\n'

/** The hashes the engine would name each body by. */
const REFS: Record<string, string> = { [KEPT]: 'g000001', [APPROVED]: 'g000002', [COMPACTED]: 'g000003' }

const fenced = (body: string) => `\`\`\`mermaid\n${body}\`\`\``

/**
 * A live session just after a `/compact`: the rows still hold the graph drawn
 * before it, and the request is the summary, a reply, and a plan approved with
 * the person's edit to its graph.
 */
function compacted(on: On) {
  // A stand-in row, holding only what a reader of the rows would look at.
  const rows = [{ role: 'assistant', text: fenced(COMPACTED) }] as unknown as SessionMessage[]
  const request: ApiMessage[] = [
    { role: 'user', content: [{ type: 'text', text: 'This session is being continued…' }] },
    {
      role: 'assistant',
      content: [
        { type: 'text', text: `here:\n\n${fenced(KEPT)}` },
        { type: 'tool_use', id: 'plan1', name: 'ExitPlanMode', input: { plan: 'no graph yet' } },
      ],
    },
    {
      role: 'user',
      content: [
        {
          type: 'tool_result',
          tool_use_id: 'plan1',
          content: `User has approved your plan.\n\n## Approved Plan:\n${fenced(APPROVED)}`,
        },
      ],
    },
  ]
  on('session.messages', (_, e) => ({ value: e.as === 'api' ? request : rows }))
}

/** The engine cutting texts into fences, and naming a graph by its body. */
function engine(on: On) {
  on('process.run', (_, e) => {
    const stdin = String(e.init?.stdin)
    let stdout = ''
    if (e.argv[1] === 'fences') {
      const texts = JSON.parse(stdin) as string[]
      stdout = JSON.stringify(
        texts.map(text => {
          const body = text.match(/```mermaid\n([\s\S]*?)```/)?.[1]
          return body === undefined
            ? [{ kind: 'prose', text }]
            : [{ kind: 'graph', fence: fenced(body), body }]
        }),
      )
    } else if (e.argv[1] === 'hash') {
      stdout = `hash ${REFS[stdin] ?? 'gffffff'}\nabout a graph\n`
    }
    return {
      value: { exitCode: 0, stdout, stderr: '', isStdoutTruncated: false, isStderrTruncated: false },
    }
  })
}

test('the graph tool reaches what the model reads, an approved plan included', async ($, on) => {
  compacted(on)
  engine(on)

  const kept = await $.tool.call({ tool: 'mcp__ligament__graph', hash: 'g000001' })
  const approved = await $.tool.call({ tool: 'mcp__ligament__graph', hash: 'g000002' })

  expect(kept.result).toBe(KEPT)
  expect(approved.result, 'the plan as the person approved it').toBe(APPROVED)
})

test('a graph a compaction took is out of reach though the rows still hold it', async ($, on) => {
  compacted(on)
  engine(on)

  const gone = await $.tool.call({ tool: 'mcp__ligament__graph', hash: 'g000003' }).catch(e => e)

  expect(String(gone?.deny ?? gone?.message ?? gone)).toContain('a /compact did not carry')
})
