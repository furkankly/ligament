// What every page says about the site, in one place.
export const SITE = "https://ligament.furkankly.dev";
export const REPO = "https://github.com/furkankly/ligament";
export const TAGLINE = "A graph your agent draws, that you can rewire and hand back.";
/** What a search result and a shared link say under the title. Kept under 160 characters, which is what is shown. */
export const ABOUT =
  "ligament is an open-source Claude Code mod that draws the mermaid diagrams your agent writes, as graphs you can edit on a canvas and send back.";
/** The first page's title in a tab and a search result: the name, then what someone would have searched for. */
export const HOME_TITLE = "ligament: mermaid graphs in Claude Code, drawn and editable";
/** This site's id on umami.furkankly.dev. Empty leaves Umami out; Vercel's count is taken either way. */
export const UMAMI_ID = "bb266e2c-bec0-4d48-bc78-fa523dc6cd0c";

/** What the top of every page offers beside the source. */
export const PAGES = [{ href: "/docs/", name: "Docs" }] as const;

/** The docs, in the order they are read. */
export const DOCS = [
  { href: "/docs/", name: "Install" },
  { href: "/docs/use/", name: "Using it" },
  { href: "/docs/canvas/", name: "The canvas" },
  { href: "/docs/versions/", name: "Versions" },
  { href: "/docs/syntax/", name: "Syntax" },
  { href: "/docs/cli/", name: "Command line" },
  { href: "/docs/design/", name: "Design" },
] as const;

/** pstack's skill that model-checks a TLA+ spec and writes the result as a state diagram. */
export const STATECHART = "https://github.com/cursor/plugins/tree/main/pstack/skills/statechart";
