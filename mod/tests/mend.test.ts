import { expect, test, type TestBody } from 'claude-code/testing'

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
