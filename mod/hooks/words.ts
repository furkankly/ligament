// What ligament says to the person, and how it reads what the engine says of
// a graph. Words only: the line over a drawing, a listing, a toast. What the
// model is told, and what goes into the prompt, the engine writes, since it
// is the one that reads them back.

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
 * A version as `ligament lineage --list` answers one, and `--show` the one a
 * word names.
 */
export type Listed = {
  version: string
  parent?: string
  title?: string
  body: string
  about?: string
  end: boolean
  newest: boolean
}

/** A listed version as the mod holds it. */
export function storedOf(listed: Listed): Stored {
  return {
    version: listed.version,
    parent: listed.parent,
    title: listed.title,
    source: listed.body,
    about: listed.about ?? '',
    end: listed.end,
    newest: listed.newest,
  }
}

/**
 * What `ligament lineage --show` answers for a word: the word when it has a
 * label's shape, the version it names, and what the `graph` tool tells the
 * model, a version as a fence or why there is none. For no word, the version
 * is the newest that draws, and `skipped` the newer ones that do not. Those words are the
 * engine's, since the fence it writes is the one it reads back.
 */
export type Shown = { label?: string; version?: Listed; skipped?: string[]; result?: string; deny?: string }

/**
 * What `ligament lineage --fill` answers for a canvas send: the prompt, the
 * version that already holds the graph when one does, and otherwise the
 * canvas's own line and graph, for `mend` to number as the prompt is sent.
 */
export type Fill = { text: string; same?: string; filled?: { line: string; graph: string } }

/** What the person is told of a prompt a canvas filled. */
export function fillToast(fill: Fill, opened: string | undefined): string {
  if (fill.same !== undefined) {
    return fill.same === opened
      ? `ligament: no changes to ${fill.same}, so the prompt names it — send it or edit it`
      : `ligament: your edit matches ${fill.same}, so the prompt names it — send it or edit it`
  }
  return opened
    ? `ligament: your edit of ${opened} is in the prompt — sending it makes the next version`
    : 'ligament: your edit is in the prompt'
}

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
      'update the engine with `cargo install ligament` or `brew upgrade ligament`'
    )
  }
  const note = /^note (.+)$/m.exec(answer.stdout)?.[1]
  return note === undefined ? undefined : `ligament: ${note}`
}

/** What the person is told a compaction carried. */
export function carriedToast(carried: number, dropped: number): string {
  return (
    `ligament: ${carried} graph${carried === 1 ? '' : 's'} carried through the compaction` +
    (dropped > 0 ? `; ${dropped} left out for room` : '')
  )
}
