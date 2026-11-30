// What ligament says, to the person, to the model and into the prompt, and
// how it reads what the engine says of a graph. Words only: which version a
// word names, the line over a drawing, a listing, the prompt a canvas fills.

/**
 * What the engine answers about a graph's content: its hash, which is how two
 * sources are told apart and never shown, its title, one line about it, and
 * what of the mermaid it left out of the drawing, if anything.
 */
export type Described = {
  hash: string
  about: string
  title?: string
  left?: string
  /** How wide the picture's rows are, when the picture is text. */
  columns?: number
}

/**
 * Reads the engine's answer: `hash <g…>` first, then `title <text>` when the
 * graph has one, `about <line>`, and `left <what>` when something was left
 * out; then, from `render --hash`, the picture, with `columns <n>` before it
 * when it is text. The engine counts those, since a character can be two
 * cells wide and only it knows which.
 */
export function readDescribed(stdout: string): { said?: Described; body: string } {
  const lines = stdout.split('\n')
  if (!lines[0]?.startsWith('hash ')) return { body: stdout }
  const said: Record<string, string> = {}
  let read = 0
  for (const line of lines) {
    const key = ['hash', 'title', 'about', 'left', 'columns'].find(k => line.startsWith(`${k} `))
    if (key === undefined || said[key] !== undefined) break
    said[key] = line.slice(key.length + 1).trim()
    read += 1
  }
  const { hash, title, about, left } = said
  const columns = Number(said.columns)
  return {
    said: { hash: hash ?? '', title, about: about ?? '', left, ...(Number.isInteger(columns) ? { columns } : {}) },
    body: lines.slice(read).join('\n'),
  }
}

/**
 * A version of a graph, as `ligament lineage --list` reads the conversation:
 * its label (`login-flow@4`), the version it was made from, and its source.
 *
 * Labels are what let a prompt carry a reference instead of a whole graph: the
 * message says what changed and which version it was, and either end resolves
 * that to the thing itself — the person to a picture, the model through the
 * `graph` tool.
 */
export type Stored = {
  version: string
  parent?: string
  title?: string
  source: string
  about: string
  /** Nothing was built on it yet. */
  end: boolean
  /** The version its graph's name alone names, as `parent=login-flow` does. */
  newest: boolean
}

/**
 * The version a word names: a label, or a graph's name alone for that graph's
 * newest version, as `parent=` reads it.
 */
export function named(kept: readonly Stored[], word: string): Stored | undefined {
  return kept.find(g => g.version === word) ?? kept.find(g => g.newest && g.version.startsWith(`${word}@`))
}

/** The parts there are, joined as every line about a version joins them. */
function line(parts: readonly (string | false | undefined)[]): string {
  return parts.filter(part => typeof part === 'string' && part !== '').join(' · ')
}

/**
 * The line shown with a drawing: its version first, as the word a person gives
 * `/graph`, then its title, then its parent, which the fence holds and the
 * person otherwise never sees, then what the drawing left out, then what the
 * freeze found about it. A graph that is no version, a person's own sketch,
 * shows the rest.
 */
export function versionLine(
  said: Described,
  version: { version?: string; parent?: string } = {},
  found?: string,
): string {
  return line([
    version.version,
    said.title,
    version.parent === undefined ? undefined : `parent ${version.parent}`,
    said.left ? `left out: ${said.left}` : undefined,
    found,
  ])
}

/**
 * A version as the pane names it above the picture, in the drawing's own
 * words, so a version reads the same everywhere.
 */
export function openedLine(stored: Stored): string {
  return line([stored.version, stored.title, stored.parent === undefined ? undefined : `parent ${stored.parent}`])
}

/** The title of the pane a version is open in. */
export function paneTitle(stored: Stored): string {
  return line([stored.version, stored.title])
}

/**
 * What every path says when there is nothing to resolve.
 *
 * It names compaction because that is the surprising half: a compaction
 * draws each version nothing was built on, its parent and its graph's first
 * version, and any other version drawn before it is not in this conversation
 * any more. That is the behaviour rather than a gap. A store that kept
 * answering would resolve a label from an unrelated session, with none of the
 * reasoning around it.
 */
export const GONE = 'a version a /compact did not carry is not part of it'

export const NONE = `no graph found in this conversation; ${GONE}`

/** Why a version named to the person cannot be opened, in their words. */
export const GONE_HERE = 'after a /compact, only the versions it carried can be opened'

/**
 * What `/graph list` answers: a header first, since the host prefixes the
 * output with the plugin's name, which would otherwise push the first entry
 * out of the column; then each version with its parent, and which is its
 * graph's newest: what the graph's name alone opens, and what a revision
 * usually starts from.
 */
export function listing(kept: readonly Stored[]): string {
  if (kept.length === 0) return 'no graph in this conversation'
  const rows = kept.map(g => {
    const about = line([g.title, g.parent && `parent ${g.parent}`, g.newest && 'newest', g.about])
    return `  ${g.version}  ${about}`
  })
  return [`${kept.length} version${kept.length === 1 ? '' : 's'}:`, ...rows].join('\n')
}

/**
 * What the `graph` tool answers the model: every version when it names none,
 * the one it names as the conversation holds it, or why there is none.
 *
 * As a fence whose opening line says which version it is, so a name alone
 * says which version it named. A line above the body instead would end up
 * inside a fence the model copies it into, where it hides the title's
 * frontmatter.
 */
export function toolAnswer(kept: readonly Stored[], word: string): { result: string } | { deny: string } {
  if (!word) {
    const rows = kept.map(g => `${g.version}${g.parent ? ` parent=${g.parent}` : ''}: ${g.about}`)
    return { result: rows.length ? rows.join('\n') : NONE }
  }
  const stored = named(kept, word)
  if (stored === undefined) {
    const has = kept.map(g => g.version).join(', ')
    return {
      deny: has ? `no version ${word} in this conversation, which has ${has}; ${GONE}` : `no version ${word}. ${NONE}`,
    }
  }
  const parent = stored.parent === undefined ? '' : ` parent=${stored.parent}`
  return { result: `\`\`\`mermaid version=${stored.version}${parent}\n${stored.source.trimEnd()}\n\`\`\`` }
}

/** What a canvas wrote: the graph as it stands, and what was changed. */
export type Emitted = { graph: string; changed: string }

/** Reads the canvas's `emitted` line; nothing when it holds no graph. */
export function readEmitted(payload: string): Emitted | undefined {
  const emitted = JSON.parse(payload) as { changes?: unknown; graph?: unknown } | null
  if (typeof emitted?.graph !== 'string') return undefined
  const changed = typeof emitted.changes === 'string' && emitted.changes ? emitted.changes : 'edited'
  return { graph: emitted.graph, changed }
}

/** The prompt a canvas send becomes, and what the person is told of it. */
export type Fill = {
  text: string
  toast: string
  /** The canvas's own line and graph, for `mend` to number as it is sent. */
  filled?: { line: string; graph: string }
}

/**
 * The prompt for a graph a canvas emitted.
 *
 * By label when the conversation holds a version with its content (`same`),
 * because the label resolves from the earlier message and sending it twice is
 * duplication. In full when it holds none, because the model needs it now and
 * the message is the only durable copy: a canvas graph is in no transcript
 * until a message carries it.
 *
 * In full, the parent goes in the fence's info string, where lineage reads
 * it: the canvas knows exactly which version it opened, so nothing is
 * guessed. The version is numbered as the prompt is sent, by `mend`, which
 * puts it in the line's place of the graph's name. A file opened by path is
 * no version, and so neither is what it became.
 */
export function fillFor(emitted: Emitted, opened: string | undefined, same: string | undefined): Fill {
  const { graph, changed } = emitted
  if (same !== undefined) {
    return {
      text: `graph ${same} — ${changed}`,
      toast:
        same === opened
          ? `ligament: no changes to ${same}, so the prompt names it — send it or edit it`
          : `ligament: your edit matches ${same}, so the prompt names it — send it or edit it`,
    }
  }
  const name = opened?.slice(0, opened.lastIndexOf('@'))
  const line = name ? `graph ${name} — ${changed} (parent ${opened})` : `graph — ${changed}`
  const parent = opened ? ` parent=${opened}` : ''
  return {
    // It ends on a line of its own, where the person's own words go: typed onto the fence's last line they
    // would stop it closing, and the graph would be sent as a fence that never ends.
    text: `${line}\n\n\`\`\`graph${parent}\n${graph.trimEnd()}\n\`\`\`\n`,
    toast: opened
      ? `ligament: your edit of ${opened} is in the prompt — sending it makes the next version`
      : 'ligament: your edit is in the prompt',
    filled: { line, graph },
  }
}

/** What the person is told a compaction carried. */
/**
 * What to tell the person when the engine is not the one this mod shipped
 * with, from what it answered `version --mod <version>`: nothing for the same
 * version, the engine's own words for another, and for an engine that does
 * not know the question, that it is the older.
 */
export function outOfStep(answer: { exitCode: number; stdout: string }, version: string): string | undefined {
  if (answer.exitCode !== 0) {
    return (
      `ligament: the engine is older than the mod (${version}), and they ship together: ` +
      'update the engine with `cargo install ligament`'
    )
  }
  const note = /^note (.+)$/m.exec(answer.stdout)?.[1]
  return note === undefined ? undefined : `ligament: ${note}`
}

export function carriedToast(carried: number, dropped: number): string {
  return (
    `ligament: ${carried} graph${carried === 1 ? '' : 's'} carried through the compaction` +
    (dropped > 0 ? `; ${dropped} left out for room` : '')
  )
}
