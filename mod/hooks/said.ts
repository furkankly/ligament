import type { ApiMessage, SessionMessage } from 'claude-code'

// What the conversation says, as the engine is handed it. Nothing here asks
// the engine or the host anything: each function is its input's alone, so
// the readers that decide which graphs are versions can be tested as they are.

/**
 * Whether a text can hold a fence at all: the one test made here, so a message
 * with no fence never reaches the engine. Which runs are graphs is the
 * engine's to say (`ligament fences`).
 */
export function mayFence(text: string): boolean {
  return text.includes('```') || text.includes('~~~')
}

/**
 * A reply that may hold a graph fence, by an opening line. Tested before
 * anything is spawned, because every reply passes through the hook and most
 * hold no graph; the engine decides the rest.
 */
export const GRAPH_LINE = /^ {0,3}(?:`{3,}|~{3,})(?:graph|mermaid)\b/m

/**
 * A prompt graph fence naming a `parent=`, which is what the canvas fills one
 * with: only such a prompt is mended, since a graph that builds on nothing
 * here is the person's own and no version.
 */
export const NAMES_A_PARENT = /^ {0,3}(?:`{3,}|~{3,})(?:graph|mermaid)\b[^\n]*\sparent=/m

/** The canvas's line once `mend` has numbered it: `graph login-flow@4 — …`. */
export const SENT_LINE = /^graph [^ ]+@[0-9]+ — /

/** What a version's label looks like, so a path is not mistaken for one. */
export const VERSION_SHAPE = /^[a-z0-9-]+@[1-9][0-9]*$/

/** The line a message refers to a version by. */
export const VERSION_LINE = /^graph ([a-z0-9-]+@[1-9][0-9]*)(?![\w@-])/m

/**
 * A run of text that can carry a graph, and whether the model wrote it, which
 * decides how the engine weighs its graphs. A reply's graphs are versions;
 * anything else counts only by a `version=` the conversation would have given
 * it.
 */
export type Said = { text: string; model: boolean }

/** The text a tool result carries, whether it came as a string or as blocks. */
export function resultText(content: unknown): string {
  if (typeof content === 'string') return content
  if (!Array.isArray(content)) return ''
  return content
    .map((block: { type?: unknown; text?: unknown } | null | undefined) =>
      block?.type === 'text' && typeof block.text === 'string' ? block.text : '',
    )
    .join('\n')
}

/**
 * What Claude Code appended to a tool's result, after the tool's own output:
 * a prompt the person sent while the model was answering arrives this way,
 * as the model reads it. The output is the tool's, and a graph it printed,
 * a file read or a log, is no version.
 */
export function reminders(text: string): string[] {
  return [...text.matchAll(/<system-reminder>([\s\S]*?)<\/system-reminder>/g)].map(found => found[1] ?? '')
}

/**
 * Every run of text in the request messages that can carry a graph. A summary,
 * an instruction or a pasted document arrives as the user's, so the role is
 * the one mark the request form carries of who wrote it.
 *
 * A tool result is read for its reminders alone, as the user's: what a tool
 * printed, a plan as approved among it, is no version.
 */
export function requestTexts(messages: readonly ApiMessage[]): Said[] {
  return messages.flatMap(message => {
    const model = message.role === 'assistant'
    return message.content.flatMap((block): Said[] => {
      if (block.type === 'text' && typeof block.text === 'string') {
        return [{ text: block.text, model }]
      }
      if (block.type === 'tool_result') {
        return reminders(resultText(block.content)).map(text => ({ text, model: false }))
      }
      return []
    })
  })
}

/**
 * The transcript a compaction runs over as the engine reads it for lineage:
 * each message's text.
 */
export function compactedTexts(messages: readonly SessionMessage[]): Said[] {
  return messages
    .map(message => ({ text: message.text, model: message.role === 'assistant' }))
    .filter(run => mayFence(run.text))
}

/**
 * The line of a prompt the canvas wrote and `mend` numbered, if it is still
 * there: a prompt that waited behind a reply is numbered again by it.
 */
export function sentLine(text: string): string | undefined {
  return text.split('\n').find(line => SENT_LINE.test(line))
}
