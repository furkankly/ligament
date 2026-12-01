import demo from "../demo.json";
import take from "../take.json";
import boneA from "../plate/bone-a.webp";
import boneB from "../plate/bone-b.webp";
import boneC from "../plate/bone-c.webp";
import bandEmber from "../plate/band-ember.webp";
import bandSky from "../plate/band-sky.webp";

// The demo: a session as it ran (art/session), its words and its graphs, with the canvas frames the engine made
// of the edit in it. One recording for every screen: a phone shows it smaller and lets it be moved sideways.

// Whether to hold still, for someone whose system asks for less motion.
const STILL = matchMedia("(prefers-reduced-motion: reduce)").matches;

// A row of a drawing as the engine gives it: runs of text, each with its colours.
type Run = [text: string, fg: string, bg: string];
type Row = Run[];
interface Step {
  beat: string;
  frame: number;
  pointer?: number[];
}

const PANE = "#121212";
const escape = (text: string) => text.replace(/[&<>]/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;" })[c]!);

/** Rows of runs as markup: a span wherever the engine named a colour. */
function markup(rows: Row[]): string {
  return rows
    .map((row) =>
      row
        .map(([text, fg, bg]) => {
          const style = (fg ? `color:${fg};` : "") + (bg && bg !== PANE ? `background:${bg}` : "");
          return style ? `<span style="${style}">${escape(text)}</span>` : escape(text);
        })
        .join(""),
    )
    .join("\n");
}

/** A version's label across the engine's fade, a step to a letter, as the mod writes it in the transcript. */
function faded(label: string): string {
  return [...label].map((letter, i) => `<span style="color:${demo.fade[Math.floor((i * demo.fade.length) / label.length)]}">${escape(letter)}</span>`).join("");
}

// A drawing has blank rows above and below that a terminal wants and a figure on a page does not.
const trimmed = (rows: Row[]) => rows.filter((row, i, all) => (i > 1 && i < all.length - 2) || row.some(([text]) => text.trim()));


/** Fills every figure on the page with the engine's drawing it names, and every label with its fade. */
function figures() {
  const drawings: Record<string, Row[]> = {
    knee: demo.knee.rows as Row[],
    first: demo.drawings[0]!.rows as Row[],
    versions: demo.versions.rows as Row[],
    styled: demo.styled.rows as Row[],
    grouped: demo.grouped.rows as Row[],
    states: demo.states.rows as Row[],
    listed: demo.listed.rows as Row[],
    checked: demo.checked.rows as Row[],
  };
  for (const el of document.querySelectorAll<HTMLElement>("[data-drawing]")) el.innerHTML = plain(markup(trimmed(drawings[el.dataset.drawing!]!)));
  for (const el of document.querySelectorAll<HTMLElement>("[data-source]")) el.textContent = demo.source.trimEnd();
  for (const el of document.querySelectorAll<HTMLElement>("[data-label]")) el.innerHTML = faded(el.textContent!);
  // The history a compaction keeps, a row per version as the engine wrote it, with each label in its fade.
  for (const el of document.querySelectorAll<HTMLElement>("[data-carry]"))
    el.innerHTML = demo.carry.rows
      .map((row) => {
        const label = row.split(/[ ,]/, 1)[0]!;
        return `<p><b>${faded(label)}</b>${escape(row.slice(label.length))}</p>`;
      })
      .join("");
  for (const el of document.querySelectorAll<HTMLElement>("[data-carried]")) el.innerHTML = demo.carry.drawn.map((label) => `<b class="label">${faded(label)}</b>`).join(" and ");
}

// A scene is a tall track with a stage pinned inside it. --p is how far through the track the scroll is, from 0
// to 1, and everything in the stage is drawn from it in CSS: nothing here knows what a scene shows.
let scenes: HTMLElement[] = [];
let queued = false;
function turn() {
  queued = false;
  for (const scene of scenes) {
    const track = scene.querySelector<HTMLElement>("[data-track]") ?? scene;
    const stage = scene.querySelector<HTMLElement>("[data-stage]");
    const box = track.getBoundingClientRect();
    const room = box.height - (stage?.offsetHeight ?? innerHeight);
    scene.style.setProperty("--p", Math.max(0, Math.min(1, -box.top / Math.max(1, room))).toFixed(4));
  }
  tie();
}
addEventListener("scroll", () => { if (!queued) { queued = true; requestAnimationFrame(turn); } }, { passive: true });
/**
 * Terminal text for a phone, which draws some of a terminal's signs as coloured emoji. The record sign becomes
 * the round mark Claude Code prints elsewhere, which the page's own face has, as it has the arrowheads: those
 * are left bare, since Safari takes a sign marked as text from another face, wider than a cell, and every cell
 * after it in the row is then out of line. Only the asterisk, which the face lacks, is marked to be drawn as text.
 */
function plain(text: string) {
  return text.replaceAll("\u23fa", "\u25cf").replaceAll("\u2733", "\u2733\ufe0e");
}

/**
 * A drawing or a source wider than its box is set smaller until it fits. Rows of text cannot wrap, so this is
 * how one stays whole on a narrow screen: it is never scrolled.
 */
function fit() {
  for (const el of document.querySelectorAll<HTMLElement>("pre.boxed, pre.source")) {
    if (el.closest(".plate")) continue;
    el.style.fontSize = "";
    const room = el.clientWidth, needs = el.scrollWidth;
    if (needs <= room + 1) continue;
    const size = parseFloat(getComputedStyle(el).fontSize), pad = parseFloat(getComputedStyle(el).paddingLeft) * 2;
    el.style.fontSize = `${Math.max(5, (size * (room - pad)) / (needs - pad) - 0.05).toFixed(2)}px`;
  }
}

// A page of another width is another length, so the chain is laid again once the window has stopped changing.
// Only its width counts: a phone's address bar coming and going changes the height at every scroll, and a chain
// laid again for that would jump under the reader.
let relay = 0, laid = document.documentElement.clientWidth;
addEventListener("resize", () => {
  turn();
  if (document.documentElement.clientWidth === laid) return;
  clearTimeout(relay);
  relay = window.setTimeout(() => { laid = document.documentElement.clientWidth; fit(); chain(); turn(); }, 160);
});

// The site's ground: small engraved bones tied by ligaments, behind everything, the length of the page. It
// says nothing and stands for nothing but the name; it is there to be the look of the place, seen through the
// veil.
//
// The bones keep to the margins, where nothing is written, and there they make things: a fan, a ring, a spine
// with its ribs, a tree, a hub, a diamond. Each is a handful of bones of different sizes, the shapes a graph
// takes. From one thing to the next, across the page and behind what is written on it, runs a single thin
// strand, the faintest thing here. Every joint is tied in one of the site's two colours, and a tie is let out
// as the page is scrolled to it, so a whole thing comes together at once.
//
// It is laid out here from the page's own size and its address, so a page looks the same on every visit and no
// two pages look alike.
// A picture is its address or a thing that has one, by which of two tools read the import.
const address = (plate: unknown) => (typeof plate === "string" ? plate : (plate as { src: string }).src);
const PLATES = [boneA, boneB, boneC].map(address);
const BANDS = [bandEmber, bandSky].map(address);
/** How much of a bone's picture is bone, and how wide the picture is for its length. */
const BONE_OF_PLATE = 430 / 470, PLATE_ASPECT = 180 / 470;
type Point = [x: number, y: number];
/** A thing is lines of bones, each a run of joints, in a square two across with its middle at nought. */
type Thing = (rand: () => number) => Point[][];
const round = (n: number, of: number, far = 1, from = 0): Point => [Math.sin(from + (n / of) * Math.PI * 2) * far, -Math.cos(from + (n / of) * Math.PI * 2) * far];
const THINGS: Thing[] = [
  // A fan: fingers from one wrist, each of two or three bones, shorter toward its tip.
  (rand) => {
    const fingers = 4 + Math.floor(rand() * 2);
    return Array.from({ length: fingers }, (_, n): Point[] => {
      const lean = -0.85 + (1.7 * n) / (fingers - 1), reach = [0.62, 1.12, 1.46].slice(0, 2 + Math.floor(rand() * 2));
      return [[0, 0.8], ...reach.map((far): Point => [Math.sin(lean) * far, 0.8 - Math.cos(lean) * far])];
    });
  },
  // A ring: bones end to end, back to where they began.
  (rand) => { const n = 5 + Math.floor(rand() * 3), ring = Array.from({ length: n + 1 }, (_, k) => round(k, n, 0.86)); return [ring]; },
  // A spine: short bones in a leaning column, with a rib to each side of every other joint.
  (rand) => {
    const n = 7 + Math.floor(rand() * 2), spine = Array.from({ length: n }, (_, k): Point => [Math.sin((k / (n - 1)) * 2.2) * 0.22 - 0.1, -1 + (2 * k) / (n - 1)]);
    const ribs = spine.flatMap(([x, y], k) => (k % 2 === 1 && k < n - 1 ? [[[x, y], [x - 0.62, y + 0.2]], [[x, y], [x + 0.62, y + 0.2]]] as Point[][] : []));
    return [spine, ...ribs];
  },
  // A tree: a trunk, two boughs, and two twigs to each.
  () => [[[0, -1], [0, -0.3]], ...[-1, 1].flatMap((side) => [[[0, -0.3], [side * 0.56, 0.22], [side * 0.86, 0.95]], [[side * 0.56, 0.22], [side * 0.22, 0.9]]] as Point[][])],
  // A hub: spokes from a middle, long and short by turns.
  (rand) => { const n = 5 + Math.floor(rand() * 3), turn = rand() * 6; return Array.from({ length: n }, (_, k) => [[0, 0], round(k, n, k % 2 ? 0.58 : 0.92, turn)] as Point[]); },
  // A diamond: out two ways and back to one, with a bone on from there.
  () => [[[0, -1], [-0.62, -0.1], [0, 0.62], [0.1, 1.2]], [[0, -1], [0.62, -0.1], [0, 0.62]]],
  // A chain: a few bones end to end, each leaning the other way.
  (rand) => { const n = 4 + Math.floor(rand() * 3); return [Array.from({ length: n }, (_, k): Point => [(k % 2 ? 0.34 : -0.34) * (0.6 + rand() * 0.6), -1 + (2 * k) / (n - 1)])]; },
  // A triangle, the smallest ring.
  (rand) => [Array.from({ length: 4 }, (_, k) => round(k, 3, 0.8, rand() * 0.4))],
  // A fork: a stem and two tines.
  () => [[[0, 1], [0, 0.1], [-0.5, -0.9]], [[0, 0.1], [0.5, -0.9]]],
  // A ladder: two rails and the rungs between them.
  (rand) => {
    const n = 3 + Math.floor(rand() * 2), rail = (x: number) => Array.from({ length: n }, (_, k): Point => [x, -1 + (2 * k) / (n - 1)]);
    const left = rail(-0.42), right = rail(0.42);
    return [left, right, ...left.map((joint, k) => [joint, right[k]!] as Point[])];
  },
  // An arc: bones along part of a circle, open at one side.
  (rand) => { const n = 5 + Math.floor(rand() * 2); return [Array.from({ length: n }, (_, k) => round(k, n * 1.9, 0.92, -0.9))]; },
  // A pair: two bones and the one tie between them.
  () => [[[-0.2, -0.9], [0.1, 0], [-0.15, 0.9]]],
  // Layers: rows of one to three, and from each node an edge or two to the row below. What a flowchart is.
  (rand) => {
    const counts = [1, 2 + Math.floor(rand() * 2), 1 + Math.floor(rand() * 3), 1], last = counts.length - 1;
    const rows = counts.map((n, r) => Array.from({ length: n }, (_, k): Point => [n === 1 ? 0 : -0.8 + (1.6 * k) / (n - 1), -1 + (2 * r) / last]));
    return rows.slice(0, last).flatMap((row, r) => {
      const below = rows[r + 1]!, to = (k: number) => below[Math.min(below.length - 1, Math.round((k / Math.max(1, row.length - 1)) * (below.length - 1)))]!;
      // Every node goes on to the one nearest beneath it, and every node beneath is come to from somewhere.
      const down = row.map((node, k) => [node, to(k)] as Point[]);
      const reached = below.filter((node) => !down.some(([, end]) => end === node)).map((node, k) => [row[k % row.length]!, node] as Point[]);
      return [...down, ...reached];
    });
  },
  // A binary tree, three rows deep.
  () => [-1, 1].flatMap((side) => [[[0, -1], [side * 0.52, -0.1]], [[side * 0.52, -0.1], [side * 0.82, 0.9]], [[side * 0.52, -0.1], [side * 0.24, 0.9]]] as Point[][]),
  // A loop with a way in and a way out: a state machine.
  (rand) => {
    const n = 3 + Math.floor(rand() * 3), at = (k: number) => round(k, n, 0.56);
    return [[[0, -1.1], at(0)], ...Array.from({ length: n }, (_, k) => [at(k), at(k + 1)] as Point[]), [at(Math.ceil(n / 2)), [0.2, 1.15]]];
  },
  // A lattice: two columns of three, each node tied to the one beside it and the one beneath.
  () => {
    const at = (c: number, r: number): Point => [c ? 0.45 : -0.45, -0.9 + r * 0.9];
    return [0, 1, 2].flatMap((r) => [[at(0, r), at(1, r)], ...(r < 2 ? [[at(0, r), at(0, r + 1)], [at(1, r), at(1, r + 1)]] : [])] as Point[][]);
  },
  // Out and back in: one node to three and the three to one.
  () => [-0.75, 0, 0.75].flatMap((x) => [[[0, -1], [x, 0]], [[x, 0], [0, 1]]] as Point[][]),
];
let tied: { el: HTMLElement | SVGPathElement; top: number; end: number; lag: number }[] = [];

function chain() {
  const ground = document.querySelector<HTMLElement>(".ground");
  if (!ground) return;
  // The ground is measured out of the way: left at its last height it would be what the page's length is.
  ground.style.height = "0";
  const wide = document.documentElement.clientWidth, tall = document.documentElement.scrollHeight, high = innerHeight;
  // The same numbers every time for the same page: a small generator seeded from the address.
  let seed = [...location.pathname].reduce((sum, letter) => (sum * 31 + letter.charCodeAt(0)) | 0, 7);
  const rand = () => { seed = (seed + 0x6d2b79f5) | 0; let t = Math.imul(seed ^ (seed >>> 15), 1 | seed); t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t; return ((t ^ (t >>> 14)) >>> 0) / 4294967296; };
  const between = (low: number, top: number) => low + rand() * (top - low);

  const parts: string[] = [], threads: string[] = [];
  const turnOf = (from: Point, to: Point) => ((Math.atan2(to[0] - from[0], -(to[1] - from[1])) * 180) / Math.PI).toFixed(1);
  const far = (a: Point, b: Point) => Math.hypot(b[0] - a[0], b[1] - a[1]);
  const along = (a: Point, b: Point, part: number): Point => [a[0] + (b[0] - a[0]) * part, a[1] + (b[1] - a[1]) * part];
  // What a piece is told: where its thing begins and ends down the page, how plainly it is drawn, and how long
  // after the first of its thing it comes, so a thing comes together a bone at a time.
  let span: [number, number] = [0, 0], strong = 1, lag = 0;
  const told = () => `--strong:${strong}" data-top="${span[0].toFixed(0)}" data-end="${span[1].toFixed(0)}" data-lag="${(lag += 0.035).toFixed(3)}`;
  const put = (kind: string, middle: Point, size: string, turn: string, src: string) =>
    parts.push(`<img class="${kind}" src="${src}" alt="" loading="lazy" style="left:${middle[0].toFixed(1)}px;top:${middle[1].toFixed(1)}px;${size};--turn:${turn}deg;${told()}">`);
  // A bone lies along the middle of the stretch between two joints, and a tie covers the gap it leaves at one.
  const bone = (from: Point, to: Point) => put("ground-bone", along(from, to, 0.5), `height:${((far(from, to) * 0.78) / BONE_OF_PLATE).toFixed(1)}px`, turnOf(from, to), PLATES[Math.floor(rand() * PLATES.length)]!);
  const tieAt = (before: Point, joint: Point, after: Point) => {
    // It takes hold a little way onto each bone, and is as thick as the thinner of the two.
    const from = along(joint, before, 0.22), to = along(joint, after, 0.22), thin = Math.min(far(before, joint), far(joint, after));
    put("ground-band", along(from, to, 0.5), `height:${far(from, to).toFixed(1)}px;width:${Math.max(3, thin * 0.78 * PLATE_ASPECT * 0.5).toFixed(1)}px`, turnOf(from, to), BANDS[rand() < 0.4 ? 1 : 0]!);
  };

  // The page in bands down its length, and each band in five places across. A band has two or three things in
  // it, more often at its edges than its middle. One in a margin, where nothing is written, is drawn plainly
  // and may be large; one behind the page's column is smaller and drawn at a third of the strength, a shape
  // noticed after the words and never before them.
  const column = Math.min(1240, wide), margin = Math.max((wide - column) / 2 + 40, 60);
  const narrow = wide < 900;
  const things: { at: Point; size: number; ends: [number, number]; plain: number }[] = [];
  let deal: number[] = [];
  for (let y = high * 0.12; y < tall - 40; y += high * between(0.3, 0.44)) {
    const places = [0, 4, ...(rand() < 0.75 ? [[1, 2, 3][Math.floor(rand() * 3)]!] : []), ...(rand() < 0.3 ? [[0, 4][Math.floor(rand() * 2)]!] : [])];
    for (const place of places) {
      if (!deal.length) deal = [...THINGS.keys()].sort(() => rand() - 0.5);
      const inside = place > 0 && place < 4;
      // Sizes run from a thing no bigger than a word to one a hand across, small ones the commoner.
      const size = (inside ? between(26, 78) : Math.min(between(0.3, 0.62) * margin, between(30, 168))) * (rand() < 0.3 ? 1.35 : 1) * (narrow ? 0.8 : 1);
      const x = inside ? margin + ((place - 0.5 + between(-0.4, 0.4)) / 3) * (wide - 2 * margin) : place ? wide - margin * between(0.2, 0.7) : margin * between(0.2, 0.7);
      const at: Point = [narrow && !inside ? (place ? wide + size * 0.1 : -size * 0.1) : x, y + between(-0.12, 0.12) * high];
      const spin = between(-0.7, 0.7), flip = rand() < 0.5 ? -1 : 1;
      const set = ([px, py]: Point): Point => [at[0] + (px * flip * Math.cos(spin) - py * Math.sin(spin)) * size, at[1] + (px * flip * Math.sin(spin) + py * Math.cos(spin)) * size];
      const lines = THINGS[deal.pop()!]!(rand).map((line) => line.map(set));
      const ys = lines.flat().map(([, py]) => py);
      span = [Math.min(...ys), Math.max(...ys)];
      strong = inside ? 0.34 : 1;
      lag = 0;
      let short = Infinity;
      for (const line of lines) for (let k = 0; k + 1 < line.length; k++) {
        const reach = far(line[k]!, line[k + 1]!);
        if (reach < 12) continue;
        short = Math.min(short, reach);
        bone(line[k]!, line[k + 1]!);
        if (k > 0) tieAt(line[k - 1]!, line[k]!, line[k + 1]!);
      }
      // Where a line starts or stops there is a node: a small box, upright however its thing is turned, as a
      // node is in a drawing. So a bone is an edge, and a thing reads as the graph it has the shape of. A joint
      // partway along a line keeps its ligament. A box is sized by the shortest bone it could sit on.
      const boxes = new Map<string, Point>();
      for (const line of lines) for (const end of [line[0]!, line[line.length - 1]!]) boxes.set(`${Math.round(end[0])} ${Math.round(end[1])}`, end);
      const across = Math.max(11, Math.min(34, short * 0.44));
      for (const [x, y] of boxes.values())
        parts.push(`<i class="ground-node is-${rand() < 0.42 ? "sky" : "ember"}" style="left:${x.toFixed(1)}px;top:${y.toFixed(1)}px;width:${across.toFixed(1)}px;--strong:${strong}" data-top="${span[0].toFixed(0)}" data-end="${span[1].toFixed(0)}" data-lag="${(lag += 0.02).toFixed(3)}"></i>`);
      things.push({ at, size, ends: span, plain: strong });
    }
  }

  // Between things that lie near each other, a thread: slack, hanging in a curve as a loose fibre does, two
  // hairs wide. It is what ties one thing to the next, and it is barely there.
  things.sort((a, b) => a.at[1] - b.at[1]);
  for (const [i, thing] of things.entries()) {
    const next = things.slice(i + 1, i + 5).find((other) => Math.abs(other.at[0] - thing.at[0]) > wide * 0.16 && other.at[1] - thing.at[1] < high * 0.7);
    if (!next || rand() < 0.25) continue;
    const from = thing.at, to = next.at, reach = far(from, to);
    // The curve's middle hangs below the straight line between its ends, by more the longer it is.
    const hang = reach * between(0.14, 0.3), lean = between(-0.12, 0.12) * reach;
    const hair = (off: number) => `M${from[0].toFixed(1)} ${from[1].toFixed(1)}Q${((from[0] + to[0]) / 2 + lean + off).toFixed(1)} ${((from[1] + to[1]) / 2 + hang + off * 1.6).toFixed(1)} ${to[0].toFixed(1)} ${to[1].toFixed(1)}`;
    const colour = rand() < 0.5 ? "ember" : "sky";
    for (const off of [0, between(5, 11)]) threads.push(`<path class="ground-thread is-${colour}" pathLength="1" d="${hair(off)}" data-top="${Math.min(from[1], to[1]).toFixed(0)}" data-end="${(Math.max(from[1], to[1]) + hang).toFixed(0)}" data-lag="${off ? 0.12 : 0.04}"/>`);
  }

  ground.style.height = `${tall}px`;
  ground.innerHTML = `<svg class="ground-threads" width="${wide}" height="${tall}" viewBox="0 0 ${wide} ${tall}">${threads.join("")}</svg>${parts.join("")}`;
  tied = [...ground.querySelectorAll<HTMLElement | SVGPathElement>("img, path, i")].map((el) => ({ el, top: Number(el.dataset.top), end: Number(el.dataset.end), lag: Number(el.dataset.lag) }));
}

/**
 * Each piece is there only while the page is near it: it comes as its thing is scrolled up into the window, a
 * bone settling in and a tie let out, and goes the same way as the thing leaves by the top. So what is on the
 * ground is always being made somewhere and unmade somewhere else.
 */
function tie() {
  const foot = scrollY + innerHeight * 0.96, head = scrollY + innerHeight * 0.02, come = innerHeight * 0.26, go = innerHeight * 0.22;
  for (const { el, top, end, lag } of tied) {
    const coming = (foot - top) / come - lag * 4, going = (end - head) / go - lag * 2;
    el.style.setProperty("--in", Math.max(0, Math.min(1, coming, going)).toFixed(3));
  }
}

// What is below the first screen arrives as it is reached: once, and not at all for someone who asked for stillness.
let arrivals: IntersectionObserver | undefined;
function arrive() {
  arrivals?.disconnect();
  const waiting = [...document.querySelectorAll<HTMLElement>("[data-arrive]")];
  if (STILL) return waiting.forEach((el) => el.classList.add("is-here"));
  arrivals = new IntersectionObserver(
    (entries) => {
      for (const entry of entries) if (entry.isIntersecting) { entry.target.classList.add("is-here"); arrivals!.unobserve(entry.target); }
    },
    { rootMargin: "0px 0px -12% 0px" },
  );
  waiting.forEach((el) => arrivals!.observe(el));
}

/**
 * The film at the foot of the first page. It runs silent and out of focus behind the last thing said, only
 * while that is on the screen, and asked for it plays where it ran, in focus and with its sound.
 */
let screening: IntersectionObserver | undefined;
function film() {
  screening?.disconnect();
  const section = document.querySelector<HTMLElement>(".close");
  const back = section?.querySelector<HTMLVideoElement>("[data-backdrop]"), player = section?.querySelector<HTMLVideoElement>(".film-player");
  if (!section || !back || !player) return;
  screening = new IntersectionObserver(([entry]) => {
    if (entry!.isIntersecting && !section.classList.contains("is-playing")) void back.play().catch(() => undefined);
    else back.pause();
  }, { rootMargin: "200px 0px" });
  screening.observe(section);
  // The page is another length with the film in place of its sentence, and the ground is laid to the page's
  // length, so it is laid again; left as it was, it would hold the page open below its foot.
  const show = (playing: boolean) => { section.classList.toggle("is-playing", playing); player.hidden = !playing; chain(); tie(); };
  section.querySelector("[data-film]")?.addEventListener("click", () => { show(true); back.pause(); void player.play().catch(() => undefined); });
  player.addEventListener("ended", () => { show(false); void back.play().catch(() => undefined); });
}

let run = 0;
let seen: IntersectionObserver | undefined;
class Stopped extends Error {}

/**
 * The session, played: the screens of the recorded Claude Code session (art/session), a frame at a time, each
 * held as long as it stood, with the pointer where it was. A beat starts it from where that part begins.
 */
function terminal() {
  run++;
  seen?.disconnect();
  const found = document.querySelector<HTMLElement>(".term");
  if (!found) return;
  const term: HTMLElement = found;
  const screen = term.querySelector<HTMLElement>("[data-take]")!, pointer = term.querySelector<HTMLElement>("[data-pointer]")!;
  const zoom = term.querySelector<HTMLElement>("[data-zoom]")!;
  const scroller = document.querySelector<HTMLElement>(".term-scroll")!;
  const beats = [...document.querySelectorAll<HTMLButtonElement>("[data-beat]")];
  // Said on the wrap, where the type's size is worked out from them.
  const wrap = term.closest<HTMLElement>(".term-wrap")!;
  wrap.style.setProperty("--cols", String(take.columns));
  wrap.style.setProperty("--rows", String(take.rows));
  // The colours and weights the terminal gave its runs, once for the page.
  if (!document.getElementById("take-styles")) {
    const styles = document.createElement("style");
    styles.id = "take-styles";
    styles.textContent = take.styles.map((style, n) => `.take .s${n}{${style}}`).join("");
    document.head.append(styles);
  }
  const [, opened, sent] = take.beats as [number, number, number];
  let beat = -1;
  const rows = take.lines.map(plain);
  const show = (n: number) => {
    const frame = take.frames[n]! as { r: number[]; h: number; p?: number[]; z?: number[] };
    // Each row is a box of its own height. Left as lines of one block, WebKit rounds a line's height down to a
    // whole pixel, and at this size sixty rows end well short of the screen they are meant to fill.
    screen.innerHTML = frame.r.map((row) => `<b>${rows[row]}</b>`).join("");
    // How close the view stands and where, in cells: the film's own, so the page and the film move alike.
    const [close, x, y] = frame.z ?? [1, 0, 0];
    zoom.style.transform = `translate(${x}ch, ${y! * 1.32}em) scale(${close})`;
    pointer.classList.toggle("is-on", !!frame.p);
    if (frame.p) {
      pointer.style.setProperty("--x", String(frame.p[0]! - 0.5));
      pointer.style.setProperty("--y", String(frame.p[1]! - 0.5));
    }
    const now = n >= sent ? 2 : n >= opened ? 1 : 0;
    if (now === beat) return;
    beat = now;
    beats.forEach((el, i) => (i === now ? el.setAttribute("aria-current", "step") : el.removeAttribute("aria-current")));

  };
  async function play(from: number) {
    const mine = ++run;
    term.classList.remove("is-done");
    for (let n = from; n < take.frames.length; n++) {
      show(n);
      await new Promise((done) => setTimeout(done, take.frames[n]!.h));
      if (mine !== run) return;
    }
    term.classList.add("is-done");
  }
  beats.forEach((el, i) => el.addEventListener("click", () => void play((take.beats as number[])[i]!)));
  document.querySelector("[data-replay]")!.addEventListener("click", () => void play(0));

  // It starts by itself once, when most of the terminal is on screen. With motion turned down nothing starts
  // unasked: the terminal shows how the session ends, and Replay plays it.
  show(STILL ? take.frames.length - 1 : 0);
  seen = new IntersectionObserver(
    (entries) => {
      if (!entries.some((entry) => entry.isIntersecting)) return;
      seen!.disconnect();
      if (!STILL) void play(0);
    },
    { threshold: 0.5 },
  );
  seen.observe(scroller);
}

// A copy button copies the commands in the box it sits over, and says so for a moment. Listened for once, on the
// document, since the router swaps the pages beneath it.
document.addEventListener("click", (event) => {
  const button = (event.target as Element).closest<HTMLButtonElement>("[data-copy]");
  const text = button?.parentElement?.querySelector("pre")?.textContent;
  if (!button || !text) return;
  navigator.clipboard.writeText(text.trim()).then(() => {
    button.textContent = "Copied";
    button.classList.add("is-done");
    setTimeout(() => {
      button.textContent = "Copy";
      button.classList.remove("is-done");
    }, 1600);
  });
});

// Every page is set up as it arrives, the first and each one the router swaps in.
document.addEventListener("astro:page-load", () => {
  figures();
  fit();
  scenes = [...document.querySelectorAll<HTMLElement>("[data-scene]")];
  chain();
  turn();
  arrive();
  film();
  terminal();
});
