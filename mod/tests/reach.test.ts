import type { ApiMessage, SessionMessage } from 'claude-code'
import { expect, test, type TestBody } from 'claude-code/testing'
import { showStub } from './world'

type On = Parameters<TestBody>[1]

// Nothing sits beneath the plugin: each hook here stands for the engine.

const KEPT = 'flowchart LR\n  a --> b\n'
const APPROVED = 'flowchart TB\n  plan --> edited\n'
const COMPACTED = 'flowchart LR\n  old --> gone\n'

/** The versions the engine would number each body as. */
const VERSIONS: Record<string, string> = { [KEPT]: 'flow@1', [APPROVED]: 'plan@1', [COMPACTED]: 'old@1' }

const fenced = (body: string) => `\`\`\`mermaid\n${body}\`\`\``

/**
 * A live session just after a `/compact`: the rows still hold the graph drawn
 * before it, and the request is the summary, a reply, and a plan approved with
 * a graph in it, which arrives as a tool's result.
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
        { type: 'tool_use', id: 'plan1', name: 'ExitPlanMode', input: {} },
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

/** The engine listing the versions in a conversation, and saying what a word names in it. */
function engine(on: On) {
  on('process.run', (_, e) => {
    const stdin = String(e.init?.stdin)
    let stdout = ''
    if (e.argv[1] === 'lineage' && (e.argv[2] === '--list' || e.argv[2] === '--show')) {
      const { history } = JSON.parse(stdin) as { history: { text: string }[] }
      const listed = history.flatMap(({ text }) => {
        const body = text.match(/```mermaid\n([\s\S]*?)```/)?.[1]
        if (body === undefined) return []
        return [{ version: VERSIONS[body] ?? '', body, end: true, newest: true }]
      })
      stdout = e.argv[2] === '--list' ? JSON.stringify(listed) : showStub(listed, stdin)
    } else if (e.argv[1] === 'fences') {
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
      stdout = `hash g000001\nabout a graph\n`
    }
    return {
      value: { exitCode: 0, stdout, stderr: '', isStdoutTruncated: false, isStderrTruncated: false },
    }
  })
}

test('the graph tool reaches what the model reads', async ($, on) => {
  compacted(on)
  engine(on)

  const kept = await $.tool.call({ tool: 'mcp__ligament__graph', version: 'flow@1' })

  expect(kept.result).toBe(`\`\`\`mermaid version=flow@1\n${KEPT}\`\`\``)
})

test("a graph in an approved plan is a tool's output, and no version", async ($, on) => {
  compacted(on)
  engine(on)

  const approved = await $.tool.call({ tool: 'mcp__ligament__graph', version: 'plan@1' }).catch(e => e)

  expect(String(approved?.deny ?? approved?.message ?? approved)).toContain('a /compact did not carry')
})

test('a graph a compaction took is out of reach though the rows still hold it', async ($, on) => {
  compacted(on)
  engine(on)

  const gone = await $.tool.call({ tool: 'mcp__ligament__graph', version: 'old@1' }).catch(e => e)

  expect(String(gone?.deny ?? gone?.message ?? gone)).toContain('a /compact did not carry')
})

const QUEUED = 'flowchart LR\n  sent --> mid\n'
const OUTPUT = 'flowchart LR\n  cat --> file\n'
VERSIONS[QUEUED] = 'queued@1'
VERSIONS[OUTPUT] = 'output@1'

/**
 * A turn that ran a tool while the person sent a graph: Claude Code hands the
 * model the prompt inside the tool's result, as a reminder after the output,
 * and the output itself holds a graph the tool printed.
 */
function sentMidTurn(on: On) {
  const request: ApiMessage[] = [
    { role: 'user', content: [{ type: 'text', text: 'run the tool' }] },
    { role: 'assistant', content: [{ type: 'tool_use', id: 'bash1', name: 'Bash', input: { command: 'cat' } }] },
    {
      role: 'user',
      content: [
        {
          type: 'tool_result',
          tool_use_id: 'bash1',
          content:
            `${fenced(OUTPUT)}\n\n<system-reminder>\nThe user sent a new message while you were working:\n` +
            `<pasted_content id="d33c">\n${fenced(QUEUED)}\n</pasted_content id="d33c">\n</system-reminder>`,
        },
      ],
    },
  ]
  on('session.messages', (_, e) => ({ value: e.as === 'api' ? request : [] }))
}

test('a graph sent mid-turn reaches the graph tool, from the reminder it arrived in', async ($, on) => {
  sentMidTurn(on)
  engine(on)

  const queued = await $.tool.call({ tool: 'mcp__ligament__graph', version: 'queued@1' })

  expect(queued.result).toBe(`\`\`\`mermaid version=queued@1\n${QUEUED}\`\`\``)
})

test("a graph in a tool's own output is not part of the conversation", async ($, on) => {
  sentMidTurn(on)
  engine(on)

  const printed = await $.tool.call({ tool: 'mcp__ligament__graph', version: 'output@1' }).catch(e => e)

  expect(String(printed?.deny ?? printed?.message ?? printed)).toContain('a /compact did not carry')
})
