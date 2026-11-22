import { expect, test } from 'claude-code/testing'
import { control, POST_RETRY_MS, POST_TRIES, unseen } from '../hooks/control'

// The sender alone, with a socket the test answers for: what the TLA+ model
// (`verify-control-socket`) says of the protocol, held here of the code.

/** The numbered lines of one post. */
const linesOf = (body: string) => body.split('\n').filter(Boolean)

/**
 * A child's socket: every post recorded, answered as taken unless told to
 * fail, and held while the test holds it.
 */
function socket() {
  const posts: string[] = []
  const sleeps: number[] = []
  let failing = 0
  let throws = false
  let gate: Promise<void> | undefined
  let open = 0
  let most = 0
  return {
    posts,
    sleeps,
    mostAtOnce: () => most,
    /** Posts away now. */
    away: () => open,
    fail(count: number) {
      failing = count
    },
    /** Posts reject, as a socket with nothing behind it does. */
    refuse() {
      throws = true
    },
    hold() {
      let release: () => void = () => undefined
      gate = new Promise<void>(resolve => {
        release = resolve
      })
      return () => {
        gate = undefined
        release()
      }
    },
    channel: {
      async post(body: string) {
        open += 1
        most = Math.max(most, open)
        if (gate !== undefined) await gate
        open -= 1
        posts.push(body)
        if (throws) throw new Error('no socket')
        if (failing > 0) {
          failing -= 1
          return false
        }
        return true
      },
      async sleep(ms: number) {
        sleeps.push(ms)
      },
    },
  }
}

test('lines are numbered from one, in the order sent, a post to a send', async () => {
  const child = socket()
  const to = control(child.channel)
  to.listens()

  await to.send(['key a', 'key b'])
  await to.send(['resize 80 24'])

  expect(child.posts.map(linesOf)).toEqual([['1 key a', '2 key b'], ['3 resize 80 24']])
  expect(to.waiting()).toBe(0)
})

test('nothing is posted until the child says it listens, and then all of it is', async () => {
  const child = socket()
  const to = control(child.channel)

  const first = to.send(['key a'])
  const second = to.send(['key b'])
  await Promise.resolve()
  expect(child.posts, 'a post went to a socket that is not there yet').toEqual([])

  to.listens()
  await Promise.all([first, second])
  // The first post finds both lines waiting and carries them together.
  expect(child.posts.map(linesOf)).toEqual([['1 key a', '2 key b']])
  expect(to.waiting()).toBe(0)
})

test('two posts are never away together, and a line sent meanwhile goes in the next', async () => {
  const child = socket()
  const to = control(child.channel)
  to.listens()
  const release = child.hold()

  const first = to.send(['key a'])
  // Until the first post is away: the second line is sent while it is.
  for (let i = 0; i < 10 && child.away() === 0; i += 1) await Promise.resolve()
  expect(child.away()).toBe(1)
  const second = to.send(['key b'])
  await Promise.resolve()
  release()
  await Promise.all([first, second])

  expect(child.mostAtOnce()).toBe(1)
  expect(child.posts.map(linesOf)).toEqual([['1 key a'], ['2 key b']])
})

test('a post not answered goes again with the same numbers, after a wait', async () => {
  const child = socket()
  const to = control(child.channel)
  to.listens()
  child.fail(1)

  expect(await to.send(['key a']), 'answered on the second try').toBe(true)

  expect(child.posts.map(linesOf)).toEqual([['1 key a'], ['1 key a']])
  expect(child.sleeps).toEqual([POST_RETRY_MS])
  expect(to.waiting()).toBe(0)
})

test('after the last try the lines are kept, and go with the next send', async () => {
  const child = socket()
  const to = control(child.channel)
  to.listens()
  child.fail(POST_TRIES)

  expect(await to.send(['key a']), 'a post no try of which was answered').toBe(false)
  expect(child.posts.length, 'tried as often as it says, and no more').toBe(POST_TRIES)
  expect(to.waiting(), 'the line is still owed').toBe(1)

  expect(await to.send(['key b'])).toBe(true)
  expect(linesOf(child.posts.at(-1) ?? '')).toEqual(['1 key a', '2 key b'])
  expect(to.waiting()).toBe(0)
})

test('a socket that rejects is a post not answered, never an error', async () => {
  const child = socket()
  const to = control(child.channel)
  to.listens()
  child.refuse()

  await to.send(['key a'])

  expect(child.posts.length).toBe(POST_TRIES)
  expect(to.waiting()).toBe(1)
})

test('once closed nothing is sent, and a send that waited for the child ends', async () => {
  const child = socket()
  const to = control(child.channel)

  // The child went before it ever listened: the send must not wait for ever.
  const waited = to.send(['key a'])
  to.close()
  // Nothing is owed a child that is gone.
  expect(await waited).toBe(true)
  expect(await to.send(['key b'])).toBe(true)

  expect(child.posts).toEqual([])
})

test('an empty send posts nothing', async () => {
  const child = socket()
  const to = control(child.channel)
  to.listens()

  await to.send([])

  expect(child.posts).toEqual([])
})

const numbered = (from: number, lines: string[]) => lines.map((line, i) => ({ seq: from + i, line }))

test("each of the overlay's lines is passed on once, though every post repeats its last few", () => {
  const first = unseen(numbered(1, ['pointer down left 1 1', 'pointer drag left 2 1']), 0)
  expect(first).toEqual({ lines: ['pointer down left 1 1', 'pointer drag left 2 1'], seen: 2 })

  // The next post carries the two again, and one more.
  const next = unseen(numbered(1, ['pointer down left 1 1', 'pointer drag left 2 1', 'pointer up left 2 1']), first.seen)
  expect(next).toEqual({ lines: ['pointer up left 2 1'], seen: 3 })

  expect(unseen(numbered(1, ['a', 'b', 'c']), 3)).toEqual({ lines: [], seen: 3 })
})

test('an overlay mounted again counts from one, and its lines are new', () => {
  expect(unseen(numbered(1, ['key a']), 40)).toEqual({ lines: ['key a'], seen: 1 })
})

test('a post with no line leaves the count where it was', () => {
  expect(unseen([], 7)).toEqual({ lines: [], seen: 7 })
})
