import { expect, test } from 'claude-code/testing'
import {
  canvasColumns,
  canvasRows,
  fits,
  kindFor,
  readCanvasFrame,
  readChildLine,
  readFrame,
  SVG_MAX,
  TEXT_MAX,
  wheelLines,
  wholeLines,
  widthOf,
} from '../hooks/frames'

test('a terminal takes cells, the desktop a picture, and anywhere else rows', () => {
  expect(kindFor('terminal')).toBe('cells')
  expect(kindFor('desktop')).toBe('svg')
  expect(kindFor('vscode')).toBe('rows')
  expect(kindFor('mobile')).toBe('rows')
})

test('a drawing is as wide as its widest row, counted in characters', () => {
  expect(widthOf('╭──╮\n│ab│\n╰──╯')).toBe(4)
  expect(widthOf('a\nlonger row\nb')).toBe(10)
  expect(widthOf('')).toBe(0)
})

test('cells are read as their size and their packing', () => {
  expect(readFrame('cells', '10 3 QUJD\n')).toEqual({ frame: { kind: 'cells', columns: 10, rows: 3, cells: 'QUJD' } })
  expect(readFrame('cells', '10 3\n').error).toBe('the renderer answered no cells')
  expect(readFrame('cells', 'ten 3 QUJD').error).toBe('the renderer answered no cells')
  expect(readFrame('cells', '').error).toBe('the renderer answered no cells')
})

test('asked for cells, rows are taken when the engine says how wide they are', () => {
  // A label two cells a character: four characters and two borders, ten columns.
  const rows = '╭────────╮\n│登录用户│\n╰────────╯'
  expect(readFrame('cells', `${rows}\n`, 10)).toEqual({ frame: { kind: 'rows', columns: 10, text: rows } })
  expect(readFrame('rows', rows, 10).frame?.columns).toBe(10)
  // Unsaid, the width is the characters there are, which is short for these.
  expect(readFrame('rows', '│登录用户│').frame?.columns).toBe(6)
  expect(readFrame('cells', rows).error).toBe('the renderer answered no cells')
  expect(readFrame('cells', '\n', 10).error).toBe('the renderer drew nothing')
})

test('a picture is read with its width from the viewBox, ten units a column', () => {
  const svg = '<svg viewBox="0 0 420 180" xmlns="http://www.w3.org/2000/svg"></svg>'
  expect(readFrame('svg', `\n${svg}\n`)).toEqual({ frame: { kind: 'svg', columns: 42, svg } })
  expect(readFrame('svg', 'error: no graph').error).toBe('the renderer answered no svg')
  expect(readFrame('svg', '<svg></svg>').error).toBe('the renderer answered no svg')
})

test('rows are read as written, less the blank lines after them', () => {
  expect(readFrame('rows', '╭─╮\n╰─╯\n\n')).toEqual({ frame: { kind: 'rows', columns: 3, text: '╭─╮\n╰─╯' } })
  expect(readFrame('rows', '\n\n').error).toBe('the renderer drew nothing')
})

test('cells and rows fit when no wider than the room, and rows only up to what Code takes', () => {
  expect(fits({ kind: 'cells', columns: 80, rows: 9, cells: 'x' }, 80)).toBe(true)
  expect(fits({ kind: 'cells', columns: 81, rows: 9, cells: 'x' }, 80)).toBe(false)
  expect(fits({ kind: 'rows', columns: 10, text: 'x'.repeat(TEXT_MAX) }, 80)).toBe(true)
  expect(fits({ kind: 'rows', columns: 10, text: 'x'.repeat(TEXT_MAX + 1) }, 80)).toBe(false)
  expect(fits(undefined, 80)).toBe(false)
})

test('a picture scales to its column, so only its size can keep it out', () => {
  expect(fits({ kind: 'svg', columns: 400, svg: '<svg/>' }, 80)).toBe(true)
  expect(fits({ kind: 'svg', columns: 10, svg: 'x'.repeat(SVG_MAX + 1) }, 80)).toBe(false)
})

test("a canvas frame is its size, its mode, and the rest of the line as its picture", () => {
  expect(readCanvasFrame('40 12 node QUJD')).toEqual({
    columns: 40,
    rows: 12,
    picture: 'QUJD',
    kind: 'cells',
    mode: 'node',
    isEditing: false,
  })
  // Markup has spaces in it, and all of it is the picture.
  const svg = readCanvasFrame('40 12 graph <svg viewBox="0 0 400 120"><text>a b</text></svg>')
  expect(svg?.kind).toBe('svg')
  expect(svg?.picture).toBe('<svg viewBox="0 0 400 120"><text>a b</text></svg>')
  expect(readCanvasFrame('40 12 editing [[["a","",""]]]')).toMatchObject({ kind: 'runs', isEditing: true })
})

test('a line that is no frame is not painted', () => {
  for (const not of ['', 'listening', '40 12 node', '40 12', 'forty 12 node QUJD', '40 x node QUJD']) {
    expect(readCanvasFrame(not), not).toBeUndefined()
  }
})

test("a child's output is cut into whole lines, the last part kept until its end arrives", () => {
  expect(wholeLines('listening\n10 3 graph QU')).toEqual({ lines: ['listening'], rest: '10 3 graph QU' })
  expect(wholeLines('no end yet')).toEqual({ lines: [], rest: 'no end yet' })
  expect(wholeLines('a\nb\n')).toEqual({ lines: ['a', 'b'], rest: '' })
})

test('each line a child writes is one of the four things it says, or nothing', () => {
  expect(readChildLine('listening /tmp/ligament.0123abcd/s')).toEqual({
    says: 'listening',
    socket: '/tmp/ligament.0123abcd/s',
  })
  expect(readChildLine('listening C:\\Users\\A B\\Temp\\ligament.0123abcd\\s'), 'a path may hold a space').toEqual({
    says: 'listening',
    socket: 'C:\\Users\\A B\\Temp\\ligament.0123abcd\\s',
  })
  expect(readChildLine('listening'), 'a child that says no path is nowhere to post').toBeUndefined()
  expect(readChildLine('close')).toEqual({ says: 'close' })
  expect(readChildLine('emitted {"graph":"flowchart LR"}')).toEqual({
    says: 'emitted',
    payload: '{"graph":"flowchart LR"}',
  })
  expect(readChildLine('10 3 graph QUJD')?.says).toBe('frame')
  expect(readChildLine('')).toBeUndefined()
  expect(readChildLine('a warning it printed')).toBeUndefined()
})

test('a canvas is drawn within the widths and heights it takes', () => {
  expect(canvasColumns(78.4)).toBe(78)
  expect(canvasColumns(3)).toBe(20)
  expect(canvasColumns(9000)).toBe(512)
  expect(canvasRows(30, 3)).toBe(27)
  expect(canvasRows(5, 3)).toBe(4)
  expect(canvasRows(900, 3)).toBe(256)
})

test('a wheel over the picture zooms at the pointer, a tick a line and four at most', () => {
  const frame = { columns: 40, rows: 12 }
  expect(wheelLines(-1, { column: 5, row: 2 }, frame)).toEqual(['pointer scrollup left 5 2'])
  expect(wheelLines(2, { column: 5, row: 2 }, frame)).toEqual([
    'pointer scrolldown left 5 2',
    'pointer scrolldown left 5 2',
  ])
  expect(wheelLines(-9, { column: 0, row: 0 }, frame)?.length).toBe(4)
})

test('a wheel off the picture, or with no pointer, is left to the pane', () => {
  const frame = { columns: 40, rows: 12 }
  expect(wheelLines(1, undefined, frame)).toBeUndefined()
  expect(wheelLines(1, { column: 40, row: 2 }, frame)).toBeUndefined()
  expect(wheelLines(1, { column: 5, row: 12 }, frame)).toBeUndefined()
  expect(wheelLines(1, { column: 5, row: -1 }, frame)).toBeUndefined()
})
