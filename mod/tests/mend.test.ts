import { expect, test, type TestBody } from 'claude-code/testing'

type On = Parameters<TestBody>[1]

// Nothing sits beneath the plugin: each hook here stands for the engine.

const BODY = 'flowchart LR\n  a --> b\n'

/** A prompt as the canvas fills it, its graph then changed by hand. */
const EDITED = `graph g582c7d — edited\n\n\`\`\`graph hash=g000000 parent=gabc123\n${BODY}\`\`\``

/** The engine running `ligament lineage --mend`, writing a fixed hash. */
function mends(on: On, asked: string[]) {
  on('process.run', (_, e) => {
    const { text } = JSON.parse(String(e.init?.stdin)) as { text: string }
    asked.push(text)
    return {
      value: {
        exitCode: 0,
        stdout: JSON.stringify(text.replace('hash=g000000', 'hash=g582c7d')),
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

test('a graph changed by hand in the prompt is sent with its true hash', async ($, on) => {
  const asked: string[] = []
  const sent: string[] = []
  mends(on, asked)
  receives(on, sent)

  await $.prompt.submit(typed(EDITED))

  expect(asked).toEqual([EDITED])
  expect(sent).toEqual([EDITED.replace('hash=g000000', 'hash=g582c7d')])
})

test('a prompt with no hash in a graph fence is sent untouched, with no engine call', async ($, on) => {
  const asked: string[] = []
  const sent: string[] = []
  mends(on, asked)
  receives(on, sent)
  const plain = `look at this\n\n\`\`\`mermaid\n${BODY}\`\`\``

  await $.prompt.submit(typed(plain))

  expect(asked).toEqual([])
  expect(sent).toEqual([plain])
})
