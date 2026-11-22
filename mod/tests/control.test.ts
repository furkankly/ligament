import { expect, test } from 'claude-code/testing'
import { applied, BLANK, BODY, linesOf, opened, post, settle } from './world'

// The canvas's socket is the channel under test: what the host posts to it,
// in what order, and what it sends again.

test('a post waits for the one before it, and every line is carried once', async ($, on) => {
  const { ui, files } = await opened($, on)
  const before = files.posts.length
  const release = files.hold()

  await ui.post(post(1, ['key a']), { in: 'input' })
  await ui.post(post(2, ['key b']), { in: 'input' })
  await settle()
  release()
  await settle()

  expect(files.mostAtOnce(), 'two posts were in flight together').toBe(1)
  const carried = files.posts.slice(before).flatMap(linesOf)
  expect(carried.map(l => l.line)).toEqual(['key a', 'key b'])
  files.say('exit')
})

test('a line whose post was not answered goes again, under the number it had', async ($, on) => {
  const { ui, files, clock } = await opened($, on)
  const before = files.posts.length
  files.fail(1)

  await ui.post(post(1, ['key a']), { in: 'input' })
  await settle()
  await clock.advance(100)
  await settle()

  const tries = files.posts.slice(before).map(linesOf)
  expect(tries.length, 'the post was tried again').toBe(2)
  expect(tries[1]).toEqual(tries[0])

  // And answered, it is not sent a third time with the line after it.
  await ui.post(post(2, ['key b']), { in: 'input' })
  await settle()
  expect(linesOf(files.posts.at(-1)).map(l => l.line)).toEqual(['key b'])
  expect(applied(files.posts.slice(before)).map(l => l.line)).toEqual(['key a', 'key b'])
  files.say('exit')
})

/** What the child has applied, in order, without the pane's own resizes. */
const toChild = (posts: string[]) =>
  applied(posts)
    .map(l => l.line)
    .filter(line => !line.startsWith('resize '))

test('`s` and `q` go to the child with the lines around them, in order', async ($, on) => {
  const { ui, files } = await opened($, on)

  await ui.post(post(1, ['key u', 'key s', 'key a', 'key q']), { in: 'input' })
  await settle()

  expect(toChild(files.posts)).toEqual(['key u', 'key s', 'key a', 'key q'])
  files.say('exit')
})

test('the pane closes when the child says so, and not on a `q` alone', async ($, on) => {
  const { ui, files } = await opened($, on)
  await ui.post(post(1, ['key q']), { in: 'input' })
  await settle()
  expect(toChild(files.posts)).toEqual(['key q'])

  files.say('close')
  await settle()
  expect(toChild(files.posts)).toEqual(['key q', 'quit'])
  files.say('exit')
})

test('a send closes the pane and the child goes with it', async ($, on) => {
  const { ui, files } = await opened($, on)
  await ui.post(post(1, ['key s']), { in: 'input' })
  await settle()

  files.say(`emitted ${JSON.stringify({ changes: 'marked', graph: BODY })}`)
  await settle()
  expect(toChild(files.posts)).toEqual(['key s', 'quit'])
  files.say('exit')
})

test('a same-sized frame paints in place, unless the mode the hint reads has changed', async ($, on) => {
  const { files } = await opened($, on)
  const before = files.blits.length

  files.say(`10 3 normal ${BLANK}`)
  await settle()
  expect(files.blits.length, 'the same mode paints in place').toBe(before + 1)

  files.say(`10 3 editing ${BLANK}`)
  await settle()
  expect(files.blits.length, 'a change of mode redraws the pane').toBe(before + 1)

  files.say(`10 3 editing ${BLANK}`)
  await settle()
  expect(files.blits.length, 'and it paints in place again').toBe(before + 2)

  files.say(`10 3 several ${BLANK}`)
  await settle()
  expect(files.blits.length, 'selecting several is a mode of its own').toBe(before + 2)
  files.say('exit')
})
