import type { CanvasLine } from './canvas'

// The lines a canvas child is sent, numbered and posted to its socket. The
// child applies a line once, when its number is higher than any it has seen,
// so the host's whole duty is here: number every line, send it until a post
// carrying it is answered, and never have two posts away together. The
// protocol has a TLA+ model (`verify-control-socket`); this is its code.

/**
 * How often a post is tried, and the wait between. An answer lost after the
 * child took the lines is the case there is, and the child applies a line it
 * has seen once; a child that is gone ends the canvas by itself.
 */
export const POST_TRIES = 3
export const POST_RETRY_MS = 50

/** The way to one child: its socket, and the clock a retry waits on. */
export type Channel = {
  /** Posts numbered lines; true when the child answered that it holds them. */
  post: (body: string) => Promise<boolean>
  sleep: (ms: number) => Promise<unknown>
}

export type Control = {
  /**
   * Numbers lines and posts them, after the post before. False when no try
   * of that post was answered: the lines are kept, and go with the next send.
   */
  send: (lines: readonly string[]) => Promise<boolean>
  /** The child said its socket is there: posts may go. */
  listens: () => void
  /** The child is gone, or going: nothing more is sent, and no post waits. */
  close: () => void
  /** Lines no post has been answered for. */
  waiting: () => number
}

/** The sender for one child, from its first line to its last. */
export function control(channel: Channel): Control {
  let seq = 0
  // Every line sent that no post has been answered for. An answer says the
  // child holds the lines it carried, so a line leaves here only then.
  let unsent: string[] = []
  // The post in flight, which the next waits for: two together could arrive
  // in either order.
  let posting: Promise<boolean> = Promise.resolve(true)
  let isOpen = true
  let heard: () => void = () => undefined
  const listening = new Promise<void>(resolve => {
    heard = resolve
  })

  // Posts every line not yet answered for, and keeps the ones a failed post
  // carried: after the last try they wait for the next send to go again.
  // Whether nothing is owed for it: answered, nothing to post, or closed.
  async function post(): Promise<boolean> {
    await listening
    for (let tries = 0; tries < POST_TRIES && isOpen && unsent.length > 0; tries += 1) {
      // Lines sent while this post is away stay for the next.
      const carried = unsent.length
      const isHeld = await channel.post(unsent.join('\n') + '\n').catch(() => false)
      if (isHeld) {
        unsent = unsent.slice(carried)
        return true
      }
      await channel.sleep(POST_RETRY_MS)
    }
    return !isOpen || unsent.length === 0
  }

  return {
    async send(lines) {
      if (!isOpen || lines.length === 0) return true
      for (const line of lines) {
        seq += 1
        unsent.push(`${seq} ${line}`)
      }
      posting = posting.then(post).catch(() => false)
      return posting
    },
    listens: () => heard(),
    close() {
      isOpen = false
      heard()
    },
    waiting: () => unsent.length,
  }
}

/**
 * The overlay's lines not yet passed on, and the newest of them, by the
 * overlay's own count. Every numbered line is passed on, not only the newest:
 * the overlay's posts coalesce, so each carries its last few, and a dropped
 * `down` is a drag the engine never sees begin. A remounted overlay counts
 * from one again.
 */
export function unseen(lines: readonly CanvasLine[], seen: number): { lines: string[]; seen: number } {
  const newest = lines.at(-1)?.seq
  // A post with no line says nothing of the count.
  if (newest === undefined) return { lines: [], seen }
  let highest = newest < seen ? 0 : seen
  const fresh: string[] = []
  for (const { seq, line } of lines) {
    if (seq <= highest) continue
    highest = seq
    fresh.push(line)
  }
  return { lines: fresh, seen: highest }
}
