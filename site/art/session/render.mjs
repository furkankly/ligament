// Sets the screens `record.sh` kept in the page's type and joins them: public/ligament-demo.mp4 and .gif.
//
// A screen is Rex's own account of the terminal, as HTML, the scrollback above it; only the terminal's rows are
// shown, from the bottom up, as the terminal showed them. Screens that say the same thing are one frame held for
// as long, and a wait on the model is cut to WAIT, since nothing moves in it. The pointer is drawn from the marks
// the recording kept of where it was, a terminal's screen having none.
// Run with: node art/session/render.mjs (it needs Chrome and ffmpeg).
import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import { mkdirSync, readFileSync, readdirSync, rmSync, writeFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { chromium } from "playwright-core";

const here = (path) => fileURLToPath(new URL(path, import.meta.url));
const take = here("take/"), frames = here("frames/"), out = here("../../public/");
const [COLUMNS, ROWS] = readFileSync(take + "size", "utf8").trim().split(" ").map(Number);
const WAIT = 1100, LAST = 3200, SIZE = 14, LINE = 1.32, SCALE = 2;
const marks = readFileSync(take + "marks", "utf8").trim().split("\n").map((line) => { const [at, what, col, row] = line.split(" "); return { at: +at, what, col: +col, row: +row }; });
const end = marks.find((mark) => mark.what === "end").at;

// Where the pointer is at a moment, in cells from the terminal's corner, or nowhere.
function pointer(at) {
  const places = marks.filter((mark) => !Number.isNaN(mark.col));
  const away = marks.find((mark) => mark.what === "away");
  if (!places.length || at < places[0].at || at > away.at) return undefined;
  // It rests where it was last put, and between a press and its drop it is on its way.
  const next = places.findIndex((mark) => mark.at > at);
  if (next < 0) return [places[places.length - 1].col, places[places.length - 1].row];
  const from = places[next - 1], to = places[next];
  // Reaching for the next thing takes the last third of the wait before it.
  const along = Math.max(0, (at - from.at) / (to.at - from.at) * (to.what.startsWith("drop") ? 1 : 3) - (to.what.startsWith("drop") ? 0 : 2));
  return [from.col + (to.col - from.col) * along, from.row + (to.row - from.row) * along];
}

// The screens in order, each with how long it stood, a run of the same screen and pointer being one.
const times = readdirSync(take + "screens").map((name) => parseInt(name)).filter((at) => at <= end).sort((a, b) => a - b);
const shots = [];
for (const [i, at] of times.entries()) {
  const html = readFileSync(`${take}screens/${at}.html`, "utf8");
  if (!html.trim()) continue;
  const where = pointer(at)?.map((n) => Math.round(n * 2) / 2);
  const key = createHash("sha1").update(html).update(String(where)).digest("hex");
  const held = (times[i + 1] ?? at + LAST) - at;
  if (shots.length && shots[shots.length - 1].key === key) shots[shots.length - 1].held += held;
  else shots.push({ key, html, where, held, at });
}
for (const shot of shots) shot.held = Math.min(shot.held, WAIT);
shots[shots.length - 1].held = LAST;

// The film's pace is a watcher's, not the session's. The model working is run fast, a whole turn of it in a
// couple of seconds: the terminal says it is working with a turning mark, a word and an ellipsis. The transcript
// being scrolled, which the recording marked, is run evenly, since the script that scrolled it stopped to look
// between turns of the wheel. And what the person types is held for as long as a hand takes over it, and looked
// at closely: while input is being given the film moves in on where it is given.
const text = (html) => html.replace(/<[^>]+>/g, "").replace(/&#(\d+);/g, (_, code) => String.fromCodePoint(Number(code)));
/** How far in the film moves on input, and where a view that close stands, in cells from the screen's corner. */
const view = (close, col, row) => [close, Math.min(0, Math.max(COLUMNS - COLUMNS * close, COLUMNS / 2 - col * close)), Math.min(0, Math.max(ROWS - ROWS * close, ROWS / 2 - row * close))].map((n) => Math.round(n * 100) / 100);
{
  const scrolls = [];
  for (const mark of marks) if (mark.what === "scroll") scrolls.push([mark.at]); else if (mark.what === "scrolled") scrolls[scrolls.length - 1]?.push(mark.at);
  const screens = shots.map((shot) => text(shot.html).split("\n").slice(-ROWS - 1));
  // A scroll up to a graph is watched, the scroll back down after it only has to be seen to happen.
  const scrolled = (shot) => scrolls.findIndex(([from, to]) => shot.at >= from && shot.at <= (to ?? from));
  // The model is at work from when the terminal first says so until the line that says how long it took: while
  // an answer is being written out the mark is not on the screen, and that is most of the wait.
  const rules = (rows) => rows.flatMap((row, n) => (/^─{20,}/.test(row.trim()) ? [n] : [])).slice(-2);
  const working = (rows) => rows.some((row) => /^\s*[^\w\s]\s?[A-Z][a-zé]+…/.test(row));
  const finished = (rows) => /^[^\w\s] [A-Z][a-zé]+ for \d/.test(rows.slice(0, rules(rows)[0] ?? rows.length).findLast((row) => row.trim())?.trim() ?? "");
  // A command the mod answers, such as /graph, turns the mark for a moment and ends with no such line: the wait
  // is also over once the person is at work again, on the canvas or in the prompt.
  const said = (rows) => { const [above, below] = rules(rows); return below === undefined ? "" : rows.slice(above + 1, below).join("\n").replace(/^❯\s?/, "").trim(); };
  let busy = false;
  const turns = screens.map((rows, n) => { if (working(rows)) busy = true; else if (busy && (finished(rows) || shots[n].where || said(rows))) busy = false; return busy; });
  const kind = (shot, n) => (scrolled(shot) >= 0 ? (scrolled(shot) % 2 ? "down" : "up") : turns[n] ? "model" : "");
  const MOST = { model: 2600, up: 1100, down: 800 }, LOOK = 2200, LEAST = 33;
  // A scroll moves as the film's view does: off slowly, fast through its middle, and slowly to rest. This is
  // when, of its time, it has come a given part of its way.
  const when = (part) => (part < 0.5 ? Math.cbrt(part / 4) : 1 - Math.cbrt(2 * (1 - part)) / 2);

  // A scroll was recorded a few rows at a jump. The rows between two of its screens are the same transcript at
  // the places in between, so those screens are made from the two, a row at a time, and the scroll glides.
  const split = (html) => html.trim().replace(/^<div[^>]*>/, "").replace(/<\/div>$/, "").split("\n").slice(-ROWS);
  const glide = (a, b) => {
    const A = split(a.html), B = split(b.html), top = rules(B.map(text))[0] ?? ROWS - 4;
    let by = 0, most = 0;
    for (let k = -30; k <= 30; k++) {
      let same = 0, of = 0;
      for (let j = 0; j < top; j++) { const from = j - k; if (from < 0 || from >= top) continue; of++; if (A[from] === B[j]) same++; }
      if (k && of > 8 && same / of > 0.7 && same > most) { by = k; most = same; }
    }
    const between = [];
    for (let m = 1; m < Math.abs(by); m++) {
      const shift = Math.sign(by) * m, rows = B.slice();
      for (let j = 0; j < top; j++) { const from = j - shift; rows[j] = from >= 0 && from < top ? A[from] : (B[j + by - shift] ?? B[j]); }
      between.push({ ...b, html: `<div style="font-family: monospace; white-space: pre;">${rows.join("\n")}</div>`, key: `${b.key}:${m}` });
    }
    return between;
  };

  // What is in the prompt: the rows between the two rules at the screen's foot, and which row its last line is.
  const input = (rows) => {
    const [above, below] = rules(rows);
    if (below === undefined) return { said: "", row: rows.length - 4, wide: 0 };
    const lines = rows.slice(above + 1, below).map((row) => row.replace(/\s+$/, ""));
    const last = lines.findLastIndex((line) => line.trim());
    return { said: lines.join("\n").replace(/^❯\s?/, "").trimEnd(), row: above + 1 + Math.max(0, last), wide: (lines[last] ?? "").length };
  };
  // Typing is the prompt growing by a few letters. A suggestion, or what the canvas fills in, arrives at once.
  let typing = false;
  for (const [n, shot] of shots.entries()) {
    const now = input(screens[n]), was = n ? input(screens[n - 1]) : { said: "" };
    const grew = now.said.length - was.said.length;
    const typed = !kind(shot, n) && grew > 0 && grew <= 12 && now.said.startsWith(was.said) && (typing || was.said.length > 0 || grew <= 6);
    // The same words standing after the last key are still being given: they are read, and then sent.
    const stands = typing && !kind(shot, n) && now.said === was.said && now.said.length > 0;
    typing = typed || stands;
    if (typed) shot.held = Math.max(shot.held, Math.min(330, Math.max(90, grew * 55)));
    if (typing) shot.zoom = view(1.9, Math.max(34, Math.min(now.wide * 0.6, COLUMNS - 34)), now.row);
    // The canvas is worked by the pointer, and the film stands nearer to where the pointer is.
    else if (shot.where) shot.zoom = view(1.45, shot.where[0], shot.where[1]);
  }
  // What was typed is left standing long enough to be read before it goes.
  for (const [n, shot] of shots.entries()) if (shot.zoom?.[0] === 1.9 && shots[n + 1]?.zoom?.[0] !== 1.9) shot.held = Math.max(shot.held, 1000);

  const kept = [];
  for (let from = 0; from < shots.length; ) {
    const what = kind(shots[from], from);
    let to = from + 1;
    while (to < shots.length && kind(shots[to], to) === what) to++;
    // A scroll's frames, with those between them, are spread over its time so that it eases off and to rest, and
    // where it stops on a graph it stays to be looked at. A turn of the model's is fitted to its time, and its frames thinned to what
    // that time can show.
    const even = what === "up" || what === "down";
    const run = even ? shots.slice(from, to).flatMap((shot, n, all) => (n ? [...glide(all[n - 1], shot), shot] : [shot])) : shots.slice(from, to);
    const took = run.reduce((sum, shot) => sum + shot.held, 0);
    const fast = what === "model" ? Math.max(1, took / MOST.model) : 1;
    let owed = 0;
    for (const [n, shot] of run.entries()) {
      owed += even ? MOST[what] * (when((n + 1) / run.length) - when(n / run.length)) : shot.held / fast;
      // A frame too brief to see gives its time to the next, but for the last of its stretch, which is shown.
      if (owed < LEAST && n < run.length - 1) continue;
      kept.push({ ...shot, held: Math.round(owed) + (what === "up" && n === run.length - 1 ? LOOK : 0) });
      owed = 0;
    }
    from = to;
  }
  shots.length = 0;
  shots.push(...kept);
}

// The same frames for the page, which plays them as the text they are: each screen's rows, a row kept once
// however many frames show it, with the styles Rex gave its runs kept as a short list. So what the page shows of
// the session is the session's own screens, and nothing made to look like them.
{
  const styles = new Map(), rows = new Map();
  const index = (map, key) => { if (!map.has(key)) map.set(key, map.size); return map.get(key); };
  const plain = (row) => row.replace(/<[^>]+>/g, "").replace(/&gt;|&#62;/g, ">").replace(/&lt;|&#60;/g, "<").replace(/&amp;|&#38;/g, "&").replace(/\u00a0/g, " ");
  const texts = [];
  const cut = shots.map((shot) => {
    const inner = shot.html.trim().replace(/^<div[^>]*>/, "").replace(/<\/div>$/, "");
    const lines = inner.split("\n").slice(-ROWS).map((line) => line
      .replace(/<div style="display: inline;([^"]*)">/g, (_, style) => `<i class="s${index(styles, style)}">`)
      .replace(/<\/div>/g, "</i>")
      // A character Rex wrote by its number is written as itself, but for the three markup reads.
      .replace(/&#(\d+);/g, (whole, code) => (["38", "60", "62"].includes(code) ? whole : String.fromCodePoint(Number(code)))).replace(/&quot;/g, '"')
      .replace(/\s+$/, ""));
    texts.push(lines.map(plain));
    return { r: lines.map((line) => index(rows, line)), h: shot.held, ...(shot.where && { p: shot.where }), ...(shot.zoom && { z: shot.zoom }) };
  });
  // Where each beat of the story starts: the conversation, the canvas being asked for, and the edit being sent.
  const asked = texts.findIndex((screen, n) => n > 0 && screen.some((row) => /^❯ \/g/.test(row.trim())));
  const away = marks.find((mark) => mark.what === "away").at;
  let at = 0;
  const sent = shots.findIndex((shot) => { const here = at; at += 1; return shot.at >= away; });
  const takeOut = here("../../src/take.json");
  writeFileSync(takeOut, JSON.stringify({ columns: COLUMNS, rows: ROWS, styles: [...styles.keys()], lines: [...rows.keys()], frames: cut, beats: [0, Math.max(0, asked - 1), sent] }));
  console.log(`${cut.length} frames, ${rows.size} rows, ${styles.size} styles → ${takeOut}`);
}
if (process.argv.includes("--screens")) process.exit(0);

rmSync(frames, { recursive: true, force: true });
mkdirSync(frames, { recursive: true });
const font = (weight) => `data:font/woff2;base64,${readFileSync(here(`../../node_modules/jetbrains-mono/fonts/webfonts/JetBrainsMono-${weight}.woff2`)).toString("base64")}`;
const browser = await chromium.launch({ channel: "chrome", headless: true });
const page = await browser.newPage({ viewport: { width: 1200, height: 900 }, deviceScaleFactor: SCALE });
await page.setContent(`<!doctype html><style>
  @font-face { font-family: "JetBrains Mono"; src: url(${font("Regular")}) format("woff2"); font-weight: 400; }
  @font-face { font-family: "JetBrains Mono"; src: url(${font("Bold")}) format("woff2"); font-weight: 700; }
  body { margin: 0; background: #15120f; }
  .window { display: inline-block; margin: 0; padding: 0 0 14px; background: #121212; border: 1px solid #322b24; border-radius: 10px; overflow: hidden; }
  .bar { display: flex; align-items: center; gap: 8px; height: 37px; padding: 0 16px; border-bottom: 1px solid #322b24; color: #a89e8b; font: ${SIZE}px "JetBrains Mono"; }
  .bar i { width: 11px; height: 11px; border-radius: 50%; background: #322b24; }
  .bar span { margin-left: 8px; }
  .screen { position: relative; display: flex; flex-direction: column; justify-content: flex-end; width: ${COLUMNS}ch; height: ${ROWS * LINE}em; margin: 12px 16px 0; overflow: hidden;
    color: #c8c8c8; font: ${SIZE}px/${LINE} "JetBrains Mono"; font-variant-ligatures: none; }
  .screen > div { flex: none; }
  .screen div { font-family: inherit !important; }
  .pointer { position: absolute; left: calc(var(--x) * 1ch); top: calc(var(--y) * ${LINE}em); width: 1.25em; height: 1.25em; background: #e9e1d0;
    clip-path: polygon(0 0, 0 82%, 24% 62%, 42% 100%, 58% 92%, 40% 56%, 72% 56%); filter: drop-shadow(0 0 1px #000); }
</style><div class="window"><div class="bar"><i></i><i></i><i></i><span>claude</span></div><div class="screen"></div></div>`);
await page.evaluate(() => document.fonts.ready);
const windowBox = page.locator(".window");
const list = [];
// The film's view moves between where it stands and where it is asked to stand over a little more than half a
// second, eased at both ends, and is photographed every thirtieth of a second while it moves.
const WHOLE = [1, 0, 0], MOVE = 650, STEP = 1000 / 30;
const ease = (t) => (t < 0.5 ? 4 * t * t * t : 1 - Math.pow(-2 * t + 2, 3) / 2);
let move = { from: WHOLE, to: WHOLE, since: -MOVE }, now = 0, count = 0;
const stands = (at) => { const along = ease(Math.min(1, (at - move.since) / MOVE)); return move.from.map((n, k) => n + (move.to[k] - n) * along); };
async function photograph(shot, at, held) {
  const [close, x, y] = stands(at);
  await page.evaluate(([html, where, rows, close, x, y, line]) => {
    const screen = document.querySelector(".screen");
    // Only the terminal's own rows, so the view's corner is the screen's.
    const inner = html.trim().replace(/^<div[^>]*>/, "").replace(/<\/div>$/, "").split("\n").slice(-rows).join("\n");
    screen.innerHTML = `<div style="font-family: monospace; white-space: pre; transform-origin: 0 0; transform: translate(${x}ch, ${y * line}em) scale(${close});">${inner}</div>`;
    if (where) {
      const mark = document.createElement("i");
      mark.className = "pointer";
      // A cell is named from 1, and the pointer's tip is its top left corner, on the middle of the cell.
      mark.style.setProperty("--x", String(x + (where[0] - 0.5) * close));
      mark.style.setProperty("--y", String(y + (where[1] - 0.5) * close));
      mark.style.transform = `scale(${close})`;
      mark.style.transformOrigin = "0 0";
      screen.append(mark);
    }
  }, [shot.html, shot.where, ROWS, close, x, y, LINE]);
  const name = `${String(count++).padStart(5, "0")}.png`;
  await windowBox.screenshot({ path: frames + name });
  list.push(`file '${name}'\nduration ${(held / 1000).toFixed(3)}`);
}
for (const shot of shots) {
  const to = shot.zoom ?? WHOLE;
  if (to.some((n, k) => n !== move.to[k])) move = { from: stands(now), to, since: now };
  let left = shot.held;
  while (left > 0 && now < move.since + MOVE) { const step = Math.min(left, STEP); await photograph(shot, now + step / 2, step); now += step; left -= step; }
  if (left > 0) { await photograph(shot, now, left); now += left; }
}
await browser.close();
writeFileSync(frames + "list.txt", list.join("\n") + `\nfile '${String(count - 1).padStart(5, "0")}.png'\n`);

const even = "scale=trunc(iw/2)*2:trunc(ih/2)*2";
execFileSync("ffmpeg", ["-y", "-v", "error", "-f", "concat", "-i", frames + "list.txt", "-vf", `fps=30,scale=1920:-2:flags=lanczos,${even}`, "-c:v", "libx264", "-crf", "24", "-preset", "slow", "-pix_fmt", "yuv420p", "-movflags", "+faststart", out + "ligament-demo.mp4"], { stdio: "inherit" });
// A GIF for a README, which plays nothing else: fewer frames, half the pixels, and a palette of its own.
execFileSync("ffmpeg", ["-y", "-v", "error", "-f", "concat", "-i", frames + "list.txt", "-vf", "fps=6,scale=880:-1:flags=lanczos,split[a][b];[a]palettegen=max_colors=64:stats_mode=diff[p];[b][p]paletteuse=dither=none:diff_mode=rectangle", out + "ligament-demo.gif"], { stdio: "inherit" });
rmSync(frames, { recursive: true, force: true });
console.log(`→ ${out}ligament-demo.mp4, ligament-demo.gif`);
