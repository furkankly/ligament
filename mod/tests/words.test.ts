import { expect, test } from 'claude-code/testing'
import {
  carriedToast,
  fillFor,
  GONE,
  listing,
  named,
  NONE,
  openedLine,
  outOfStep,
  paneTitle,
  readDescribed,
  readEmitted,
  toolAnswer,
  versionLine,
  type Stored,
} from '../hooks/words'

const version = (label: string, more: Partial<Stored> = {}): Stored => ({
  version: label,
  source: `flowchart LR\n  ${label.replace(/\W/g, '_')} --> b\n`,
  about: '2 nodes, 1 edge',
  end: true,
  newest: true,
  ...more,
})

const KEPT = [
  version('flow@1', { title: 'Flow', newest: false, end: false }),
  version('flow@2', { title: 'Flow', parent: 'flow@1' }),
  version('flow-chart@1'),
]

test("the engine's answer about a graph is read line by line, and the picture is what follows", () => {
  const { said, body } = readDescribed('hash g1a2b3c\ntitle Login flow\nabout 3 nodes\nleft a click\n10 3 QUJD\n')
  expect(said).toEqual({ hash: 'g1a2b3c', title: 'Login flow', about: '3 nodes', left: 'a click' })
  expect(body).toBe('10 3 QUJD\n')
})

test('a picture in text comes with how wide its rows are', () => {
  const { said, body } = readDescribed('hash g1a2b3c\nabout 2 nodes\ncolumns 10\n╭────────╮\n')
  expect(said?.columns).toBe(10)
  expect(body).toBe('╭────────╮\n')
})

test('a graph with no title and nothing left out says neither', () => {
  const { said, body } = readDescribed('hash g1a2b3c\nabout 3 nodes\n')
  expect(said).toEqual({ hash: 'g1a2b3c', title: undefined, about: '3 nodes', left: undefined })
  expect(body).toBe('')
})

test("a picture that starts like a header line is still the picture's", () => {
  // Rows of a drawing can begin with any word; a key met twice ends the header.
  const { said, body } = readDescribed('hash g1\nabout a graph\nabout to start\nhash browns\n')
  expect(said?.about).toBe('a graph')
  expect(body).toBe('about to start\nhash browns\n')
})

test('an answer with no hash is all picture, or all error', () => {
  expect(readDescribed('error: nothing to draw')).toEqual({ body: 'error: nothing to draw' })
  expect(readDescribed('')).toEqual({ body: '' })
})

test("a label names its version, and a graph's name alone its newest", () => {
  expect(named(KEPT, 'flow@1')?.version).toBe('flow@1')
  expect(named(KEPT, 'flow')?.version).toBe('flow@2')
  // A name that another graph's only starts with is not that graph.
  expect(named(KEPT, 'flow-chart')?.version).toBe('flow-chart@1')
  expect(named(KEPT, 'flo')).toBeUndefined()
  expect(named(KEPT, 'flow@9')).toBeUndefined()
})

test('the line over a drawing says its version, title, parent, what was left out and what was found', () => {
  const said = { hash: 'g1', about: '', title: 'Flow', left: 'a click' }
  expect(versionLine(said, { version: 'flow@2', parent: 'flow@1' }, 'parent=x named no version')).toBe(
    'flow@2 · Flow · parent flow@1 · left out: a click · parent=x named no version',
  )
  expect(versionLine({ hash: 'g1', about: '' }, { version: 'flow@1' })).toBe('flow@1')
  // A person's own sketch is no version, and shows the rest.
  expect(versionLine({ hash: 'g1', about: '', title: 'Sketch' })).toBe('Sketch')
  expect(versionLine({ hash: 'g1', about: '' })).toBe('')
})

test('an open version is named in the pane as it is over a drawing', () => {
  const stored = KEPT[1] as Stored
  expect(openedLine(stored)).toBe('flow@2 · Flow · parent flow@1')
  expect(paneTitle(stored)).toBe('flow@2 · Flow')
  expect(paneTitle(KEPT[2] as Stored)).toBe('flow-chart@1')
})

test('the listing is a count, then a row for each version with what tells it apart', () => {
  expect(listing(KEPT)).toBe(
    [
      '3 versions:',
      '  flow@1  Flow · 2 nodes, 1 edge',
      '  flow@2  Flow · parent flow@1 · newest · 2 nodes, 1 edge',
      '  flow-chart@1  newest · 2 nodes, 1 edge',
    ].join('\n'),
  )
  expect(listing([version('flow@1')]).split('\n')[0]).toBe('1 version:')
  expect(listing([])).toBe('no graph in this conversation')
})

test('the tool answers a version as a fence that says which it is and what it was made from', () => {
  expect(toolAnswer(KEPT, 'flow')).toEqual({
    result: '```mermaid version=flow@2 parent=flow@1\nflowchart LR\n  flow_2 --> b\n```',
  })
  expect(toolAnswer(KEPT, 'flow@1')).toEqual({
    result: '```mermaid version=flow@1\nflowchart LR\n  flow_1 --> b\n```',
  })
})

test('the tool asked for nothing lists every version and its parent', () => {
  expect(toolAnswer(KEPT, '')).toEqual({
    result: 'flow@1: 2 nodes, 1 edge\nflow@2 parent=flow@1: 2 nodes, 1 edge\nflow-chart@1: 2 nodes, 1 edge',
  })
  expect(toolAnswer([], '')).toEqual({ result: NONE })
})

test('the tool asked for a version there is none of says which there are, and why one may be gone', () => {
  expect(toolAnswer(KEPT, 'old@1')).toEqual({
    deny: `no version old@1 in this conversation, which has flow@1, flow@2, flow-chart@1; ${GONE}`,
  })
  expect(toolAnswer([], 'old@1')).toEqual({ deny: `no version old@1. ${NONE}` })
})

test("a canvas's send is read as its graph and what changed", () => {
  expect(readEmitted('{"changes":"renamed a to b","graph":"flowchart LR"}')).toEqual({
    graph: 'flowchart LR',
    changed: 'renamed a to b',
  })
  expect(readEmitted('{"graph":"flowchart LR"}')?.changed).toBe('edited')
  expect(readEmitted('{"changes":"","graph":"flowchart LR"}')?.changed).toBe('edited')
  expect(readEmitted('{"changes":"x"}')).toBeUndefined()
  expect(readEmitted('null')).toBeUndefined()
  expect(() => readEmitted('{"graph":')).toThrow()
})

const EMITTED = { graph: 'flowchart LR\n  a --> c\n', changed: 'connected a to c' }

test('an edit of a version goes in the prompt whole, its parent in the fence, for mend to number', () => {
  const fill = fillFor(EMITTED, 'flow@2', undefined)
  expect(fill.text).toBe(
    'graph flow — connected a to c (parent flow@2)\n\n```graph parent=flow@2\nflowchart LR\n  a --> c\n```\n',
  )
  expect(fill.filled).toEqual({ line: 'graph flow — connected a to c (parent flow@2)', graph: EMITTED.graph })
  expect(fill.toast).toContain('your edit of flow@2 is in the prompt')
})

test('an edit of a file is no version, and names no parent', () => {
  const fill = fillFor(EMITTED, undefined, undefined)
  expect(fill.text).toBe('graph — connected a to c\n\n```graph\nflowchart LR\n  a --> c\n```\n')
  expect(fill.filled?.line).toBe('graph — connected a to c')
  expect(fill.toast).toBe('ligament: your edit is in the prompt')
})

test('a send the conversation already holds goes by its label, with no line for mend to number', () => {
  const unchanged = fillFor(EMITTED, 'flow@2', 'flow@2')
  expect(unchanged.text).toBe('graph flow@2 — connected a to c')
  expect(unchanged.filled).toBeUndefined()
  expect(unchanged.toast).toContain('no changes to flow@2')

  // Edited back to what an earlier version was.
  const earlier = fillFor(EMITTED, 'flow@2', 'flow@1')
  expect(earlier.text).toBe('graph flow@1 — connected a to c')
  expect(earlier.toast).toContain('your edit matches flow@1')
})

test('an engine of another version is said in its own words, and one too old to be asked as the older', () => {
  expect(outOfStep({ exitCode: 0, stdout: 'ligament 0.2.0\n' }, '0.2.0')).toBeUndefined()
  expect(
    outOfStep({ exitCode: 0, stdout: 'ligament 0.2.0\nnote the engine is 0.2.0 and the mod 0.3.0: update it\n' }, '0.3.0'),
  ).toBe('ligament: the engine is 0.2.0 and the mod 0.3.0: update it')
  // `unknown command`: an engine from before it could be asked.
  expect(outOfStep({ exitCode: 2, stdout: '' }, '0.3.0')).toContain('the engine is older than the mod (0.3.0)')
})

test('what a compaction carried is said in the singular and the plural, with what was left out', () => {
  expect(carriedToast(1, 0)).toBe('ligament: 1 graph carried through the compaction')
  expect(carriedToast(3, 2)).toBe('ligament: 3 graphs carried through the compaction; 2 left out for room')
})
