import type { ClientKeyEvent, ClientPointerEvent } from 'claude-code'
import { expect, test } from 'claude-code/testing'
import { keyLine, pointerLine } from '../hooks/canvas'

// The overlay turns an event into one line of the engine's input. These are
// those lines, as `src/input.rs` reads them.

const key = (k: string, held: Partial<ClientKeyEvent> = {}) => keyLine({ key: k, ...held })
const cells = (x: number, y: number) => `${x} ${y}`
const pointer = (p: Partial<ClientPointerEvent>) =>
  pointerLine({ type: 'down', x: 3, y: 4, button: 'left', ...p } as ClientPointerEvent, cells)

test('a typed character is a key, and says nothing of shift, which it already holds', () => {
  expect(key('a')).toBe('key a')
  expect(key('+', { shift: true })).toBe('key +')
  expect(key('A', { shift: true })).toBe('key A')
  expect(key('r', { ctrl: true })).toBe('key r ctrl')
})

test("a named key goes by the engine's name for it, with what is held", () => {
  expect(key('return')).toBe('key enter')
  expect(key('delete')).toBe('key delete')
  expect(key('up', { shift: true })).toBe('key up shift')
  expect(key('tab')).toBe('key tab')
  expect(key('tab', { shift: true })).toBe('key backtab')
})

test('a space is a key under every spelling it arrives in', () => {
  for (const spelled of [' ', 'space', 'spacebar']) expect(key(spelled), spelled).toBe('key space')
})

test('several characters at once are a paste, as typed, spaces kept and line breaks made spaces', () => {
  expect(key('hello world')).toBe('paste "hello world"')
  expect(key('o ')).toBe('paste "o "')
  expect(key('two\nlines')).toBe('paste "two lines"')
  expect(key('say "hi"')).toBe('paste "say \\"hi\\""')
})

test("a key the host has no name for, and one held with meta, are not the canvas's", () => {
  expect(key('\u001b[15~')).toBeUndefined()
  expect(key('a', { meta: true })).toBeUndefined()
})

test('a press, a release and a move with a button held are pointer lines in cells', () => {
  expect(pointer({ type: 'down' })).toBe('pointer down left 3 4')
  expect(pointer({ type: 'up' })).toBe('pointer up left 3 4')
  expect(pointer({ type: 'move' })).toBe('pointer drag left 3 4')
  expect(pointer({ type: 'down', button: 'right', shift: true })).toBe('pointer down right 3 4 shift')
})

test('a move with no button is a hover, which is not sent', () => {
  expect(pointer({ type: 'move', button: undefined })).toBeUndefined()
})

test('a drag held past the edge is pinned to the first cell, since there is none before it', () => {
  expect(pointer({ type: 'move', x: -3, y: -1 })).toBe('pointer drag left 0 0')
})
