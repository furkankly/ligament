import { expect, test } from 'claude-code/testing'
import { applied, BODY, DIR, opened, PANE, post, settle, SOCKET } from './world'

// A canvas from `/graph` to its child's end: what starts it, what the person
// does on the picture reaching it, and what is left when it goes.

/** What the child has applied, in order. */
const toChild = (posts: string[]) => applied(posts).map(l => l.line)

test('the child is started on the socket in a directory of its own, at the size the pane drew', async ($, on) => {
  const { files } = await opened($, on)

  expect(files.spawned.length).toBe(1)
  const argv = files.spawned[0] ?? []
  expect(argv.slice(1, 2)).toEqual(['canvas'])
  expect(argv[argv.indexOf('--listen') + 1]).toBe(SOCKET)
  // The pane's body, less the two rows of the legend and the open version's line.
  expect(argv[argv.indexOf('--columns') + 1]).toBe('80')
  expect(argv[argv.indexOf('--rows') + 1]).toBe('27')
  files.say('exit')
})

test('a key pressed on the picture reaches the child as its line', async ($, on) => {
  const { ui, files } = await opened($, on)

  await ui.key({ key: 'a', in: 'input' })
  await ui.key({ key: 'return', in: 'input' })
  await settle()

  expect(toChild(files.posts)).toEqual(['key a', 'key enter'])
  files.say('exit')
})

test('a drag reaches the child as its press, where the pointer got to, and its release', async ($, on) => {
  const { ui, files } = await opened($, on)
  // Held, so the steps of the drag gather in the overlay as they would in a
  // frame: each replaces the one before it.
  const release = files.hold()

  await ui.pointer({ type: 'down', x: 2, y: 1, button: 'left', in: 'input' })
  await ui.pointer({ type: 'move', x: 3, y: 1, button: 'left', in: 'input' })
  await ui.pointer({ type: 'move', x: 4, y: 1, button: 'left', in: 'input' })
  await ui.pointer({ type: 'up', x: 4, y: 1, button: 'left', in: 'input' })
  release()
  await settle()

  const lines = toChild(files.posts)
  expect(lines[0]).toBe('pointer down left 2 1')
  expect(lines.at(-1)).toBe('pointer up left 4 1')
  expect(lines.at(-2)).toBe('pointer drag left 4 1')
  // The press is never dropped for a later step: a drag begins with it.
  expect(lines.filter(line => line.startsWith('pointer down')).length).toBe(1)
  files.say('exit')
})

test('a pane given a new size tells the child, once the size watcher next looks', async ($, on) => {
  const { ui, files, clock } = await opened($, on)

  await ui.redraw({ ...PANE.props, bodyColumns: 60, scroll: { offset: 0, bodyRows: 20 } })
  await clock.advance(200)
  await settle()

  expect(toChild(files.posts)).toEqual(['resize 60 17'])
  files.say('exit')
})

test('with no directory for its socket no child is started, and the pane says why', async ($, on) => {
  const { ui, files } = await opened($, on, world => world.loseDirectory())

  expect(files.spawned).toEqual([])
  expect(files.posts).toEqual([])
  expect(await ui.find({ text: /canvas failed to start: no private directory/ })).toBeDefined()
})

test("a child that ends takes its directory with it, and the pane shows no graph", async ($, on) => {
  const { ui, files } = await opened($, on)
  expect(await ui.find({ key: 'graph' }), 'the frame was drawn').toBeDefined()

  files.say('exit')
  await settle()

  expect(files.runs).toContainEqual(['rm', '-rf', DIR])
  expect(await ui.find({ key: 'graph' })).toBeUndefined()
  expect(await ui.find({ text: 'no graph open' })).toBeDefined()
})

test('what a child said as it failed is shown in its pane', async ($, on) => {
  const { ui, files } = await opened($, on, world => world.startSilent())

  files.complain('error: nothing to draw\n')
  files.say('exit')
  await settle()

  expect(await ui.find({ text: /error: nothing to draw/ })).toBeDefined()
})

test('a line sent before the child listens waits for it, and then goes', async ($, on) => {
  const { ui, files, clock } = await opened($, on, world => world.startSilent())

  // No frame yet, so no picture to press on: the pane's new size is the line.
  await ui.redraw({ ...PANE.props, bodyColumns: 60, scroll: { offset: 0, bodyRows: 20 } })
  await clock.advance(200)
  await settle()
  expect(files.posts, 'posted to a socket that is not there yet').toEqual([])

  files.say('listening')
  await settle()
  expect(toChild(files.posts)).toEqual(['resize 60 17'])
  files.say('exit')
})

test('a second `/graph` asks the open canvas to quit before it starts another', async ($, on) => {
  const { files, clock } = await opened($, on)

  await $.command.run({
    command: 'graph',
    args: 'flow@1',
    presentation: { isFullscreen: true, columns: 160 },
  } as never)
  await settle()
  expect(toChild(files.posts)).toEqual(['quit'])
  expect(files.spawned.length, 'started beside the one still going').toBe(1)

  files.say('exit')
  await settle()
  await clock.advance(200)
  await settle()
  expect(files.spawned.length, 'started once the first had gone').toBe(2)
  files.say('exit')
})

test('a child that stops answering is said in the pane, until a post reaches it again', async ($, on) => {
  const { ui, files, clock } = await opened($, on)
  files.fail(3)

  await ui.post(post(1, ['key a']), { in: 'input' })
  for (let i = 0; i < 3; i += 1) {
    await clock.advance(100)
    await settle()
  }
  expect(await ui.find({ text: /not answering/ }), 'three tries went unanswered').toBeDefined()

  await ui.post(post(2, ['key b']), { in: 'input' })
  await settle()
  expect(await ui.find({ text: /not answering/ })).toBeUndefined()
  expect(toChild(files.posts), 'and the line it missed went with the next').toEqual(['key a', 'key b'])
  files.say('exit')
})

const EMITTED = `emitted ${JSON.stringify({ changes: 'renamed a to c', graph: BODY.replace('a -->', 'c -->') })}`

test('a send fills the prompt with the edit, its parent the version that was open', async ($, on) => {
  const { files } = await opened($, on)

  files.say(EMITTED)
  await settle()

  expect(files.fills.length).toBe(1)
  expect(files.fills[0]).toContain('graph flow — renamed a to c (parent flow@1)')
  expect(files.fills[0]).toContain('```graph parent=flow@1\n')
  expect(toChild(files.posts), 'and the canvas closes').toEqual(['quit'])
  files.say('exit')
})

test('a send the prompt cannot take stays on the canvas, which stays open', async ($, on) => {
  const { ui, files } = await opened($, on, world => world.refuseFill())

  files.say(EMITTED)
  await settle()

  expect(files.fills).toEqual([])
  expect(toChild(files.posts), 'the child was told to quit').toEqual([])
  expect(await ui.find({ key: 'graph' }), 'the picture is still there').toBeDefined()
  files.say('exit')
})

test('a send that cannot be read costs nothing but that send', async ($, on) => {
  const { ui, files } = await opened($, on)

  files.say('emitted {"graph":')
  await settle()

  expect(files.fills).toEqual([])
  expect(await ui.find({ key: 'graph' })).toBeDefined()
  files.say('exit')
})
