import { expect, mock, test, type TestBody } from 'claude-code/testing'

type On = Parameters<TestBody>[1]

// Nothing sits beneath the plugin: each hook here stands for the engine.

const BODY = 'flowchart LR\n  a --> b\n'

/** A prompt as the canvas fills it. */
const FILLED = `graph flow — edited (parent flow@1)\n\n\`\`\`graph parent=flow@1\n${BODY}\`\`\``

/** The engine running `ligament lineage --mend`, writing a fixed version. */
function mends(on: On, asked: string[]) {
  on('process.run', (_, e) => {
    const { text } = JSON.parse(String(e.init?.stdin)) as { text: string }
    asked.push(text)
    return {
      value: {
        exitCode: 0,
        stdout: JSON.stringify(text.replace('parent=flow@1', 'version=flow@2 parent=flow@1')),
        stderr: '',
        isStdoutTruncated: false,
        isStderrTruncated: false,
      },
    }
  })
}

/** A prompt as the person sends it, with Enter at the prompt. */
function typed(text: string) {
  return { text, wait: false, origin: { kind: 'composer' as const } }
}

/** What reached the engine as the prompt. */
function receives(on: On, sent: string[]) {
  on('prompt.submit', (_, e) => {
    sent.push(e.text)
    return { text: e.text }
  })
}

test('a graph naming its parent in the prompt is sent numbered', async ($, on) => {
  const asked: string[] = []
  const sent: string[] = []
  on('session.messages', () => ({ value: [] }))
  mends(on, asked)
  receives(on, sent)

  await $.prompt.submit(typed(FILLED))

  expect(asked).toEqual([FILLED])
  expect(sent).toEqual([FILLED.replace('parent=flow@1', 'version=flow@2 parent=flow@1')])
})

test('a prompt graph naming no parent is sent untouched, with no engine call', async ($, on) => {
  const asked: string[] = []
  const sent: string[] = []
  mends(on, asked)
  receives(on, sent)
  const plain = `look at this\n\n\`\`\`mermaid\n${BODY}\`\`\``

  await $.prompt.submit(typed(plain))

  expect(asked).toEqual([])
  expect(sent).toEqual([plain])
})

/** The person's prompt joining the conversation, as the session raises it. */
function joins(text: string) {
  return {
    message: { type: 'user' as const, role: 'user' as const, content: [{ type: 'text' as const, text }] },
    door: 'prompt' as const,
    origin: { kind: 'composer' as const },
    uuid: 'p1',
  }
}

test('a prompt numbered at Enter is numbered again as it joins, after the reply it waited behind', async ($, on) => {
  // Sent while a reply was being written, the prompt was numbered `flow@2`;
  // the reply, stored first, took `flow@2` too.
  const reply = `\`\`\`graph version=flow@2 parent=flow@1\n${BODY}  b --> c\n\`\`\``
  on('session.messages', () => ({ value: [{ role: 'assistant', content: [{ type: 'text', text: reply }] }] }))
  const asked: { text: string; filled?: string; again?: boolean; history: { text: string }[] }[] = []
  on('process.run', (_, e) => {
    const input = JSON.parse(String(e.init?.stdin)) as (typeof asked)[number]
    asked.push(input)
    return {
      value: {
        exitCode: 0,
        stdout: JSON.stringify(input.text.replaceAll('flow@2', 'flow@3')),
        stderr: '',
        isStdoutTruncated: false,
        isStderrTruncated: false,
      },
    }
  })
  const session = mock.session(on)
  const sent = FILLED.replace('graph flow', 'graph flow@2').replace('parent=flow@1', 'version=flow@2 parent=flow@1')

  await $.session.append(joins(sent))

  expect(asked.map(a => a.history.map(h => h.text))).toEqual([[reply]])
  // Which line is the canvas's by then, the engine finds by its shape.
  expect(asked[0]?.again, 'the engine was not asked to find the canvas line again').toBe(true)
  expect(asked[0]?.filled).toBeUndefined()
  const stored = session.appended().at(-1)?.message.content[0]
  expect(stored && 'text' in stored ? stored.text : undefined).toBe(sent.replaceAll('flow@2', 'flow@3'))
})

test('a prompt graph naming no parent joins untouched, with no engine call', async ($, on) => {
  const asked: string[] = []
  mends(on, asked)
  const session = mock.session(on)
  const plain = `look at this\n\n\`\`\`mermaid\n${BODY}\`\`\``

  await $.session.append(joins(plain))

  expect(asked).toEqual([])
  const stored = session.appended().at(-1)?.message.content[0]
  expect(stored && 'text' in stored ? stored.text : undefined).toBe(plain)
})

test('a prompt folded into a running turn is numbered again as it arrives, after the reply ahead of it', async ($, on) => {
  const reply = `\`\`\`graph version=flow@2 parent=flow@1\n${BODY}  b --> c\n\`\`\``
  on('session.messages', () => ({ value: [{ role: 'assistant', content: [{ type: 'text', text: reply }] }] }))
  on('process.run', (_, e) => {
    const input = JSON.parse(String(e.init?.stdin)) as { text: string }
    return {
      value: {
        exitCode: 0,
        stdout: JSON.stringify(input.text.replaceAll('flow@2', 'flow@3')),
        stderr: '',
        isStdoutTruncated: false,
        isStderrTruncated: false,
      },
    }
  })
  const session = mock.session(on)
  const sent = FILLED.replace('parent=flow@1', 'version=flow@2 parent=flow@1')

  await $.session.append({
    message: {
      type: 'attachment',
      name: 'queued_command',
      role: 'user',
      content: [{ type: 'text', text: sent }],
    },
    door: 'delivery',
    origin: { kind: 'composer' },
    uuid: 'q1',
  })

  const stored = session.appended().at(-1)?.message.content[0]
  expect(stored && 'text' in stored ? stored.text : undefined).toBe(sent.replaceAll('flow@2', 'flow@3'))
})

test('a delivery that is no queued prompt is left alone, graph or not', async ($, on) => {
  const asked: string[] = []
  mends(on, asked)
  const session = mock.session(on)

  await $.session.append({
    message: {
      type: 'attachment',
      name: 'task_notification',
      role: 'user',
      content: [{ type: 'text', text: FILLED }],
    },
    door: 'delivery',
    origin: { kind: 'engine' },
    uuid: 'm1',
  })

  expect(asked).toEqual([])
  const stored = session.appended().at(-1)?.message.content[0]
  expect(stored && 'text' in stored ? stored.text : undefined).toBe(FILLED)
})

test('a hidden queued prompt is left alone, as it is at Enter', async ($, on) => {
  const asked: string[] = []
  mends(on, asked)
  const session = mock.session(on)

  await $.session.append({
    message: {
      type: 'attachment',
      name: 'queued_command',
      role: 'user',
      isMeta: true,
      content: [{ type: 'text', text: FILLED }],
    },
    door: 'delivery',
    origin: { kind: 'engine' },
    uuid: 'h1',
  })

  expect(asked).toEqual([])
  const stored = session.appended().at(-1)?.message.content[0]
  expect(stored && 'text' in stored ? stored.text : undefined).toBe(FILLED)
})
