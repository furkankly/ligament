import { expect, test } from 'claude-code/testing'
import {
  carriedToast,
  fillToast,
  listing,
  openedLine,
  outOfStep,
  paneTitle,
  readDescribed,
  storedOf,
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

test('a version the engine lists is held with its source and its line', () => {
  expect(storedOf({ version: 'flow@2', parent: 'flow@1', body: 'flowchart LR', about: '2 nodes', end: true, newest: true })).toEqual({
    version: 'flow@2',
    parent: 'flow@1',
    title: undefined,
    source: 'flowchart LR',
    about: '2 nodes',
    end: true,
    newest: true,
  })
  // An engine that says nothing about a graph leaves its line empty.
  expect(storedOf({ version: 'flow@1', body: '', end: true, newest: true }).about).toBe('')
})

test('a filled prompt is said as what it holds: an edit, a file, or a version there already is', () => {
  const whole = { text: '…', filled: { line: 'graph flow — edited (parent flow@2)', graph: 'flowchart LR' } }
  expect(fillToast(whole, 'flow@2')).toContain('your edit of flow@2 is in the prompt')
  expect(fillToast(whole, undefined)).toBe('ligament: your edit is in the prompt')
  expect(fillToast({ text: 'graph flow@2 — edited', same: 'flow@2' }, 'flow@2')).toContain('no changes to flow@2')
  // Edited back to what an earlier version was.
  expect(fillToast({ text: 'graph flow@1 — edited', same: 'flow@1' }, 'flow@2')).toContain('your edit matches flow@1')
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
