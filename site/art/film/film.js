// The intro film's 4:3 cut, 1440 by 1080, as a page that can be set to any second: seek(t) puts every scene where it is at t, and
// art/film.mjs takes a picture of each thirtieth. Nothing here runs on a clock, so a frame is the same every time.
import "../../src/styles.css";
import demo from "../../src/demo.json";
import take from "../../src/take.json";

const $ = (selector, root = document) => root.querySelector(selector);
const within = (x) => Math.max(0, Math.min(1, x));
const span = (t, from, to) => within((t - from) / (to - from));
const ease = (x) => (x < 0.5 ? 4 * x * x * x : 1 - (-2 * x + 2) ** 3 / 2);
const settle = (x) => 1 - (1 - x) ** 3;
const lerp = (a, b, u) => a + (b - a) * u;
/** How visible a thing is that comes in at `from` and is gone by `to`. */
const held = (t, from, to, fade = 0.5) => Math.min(span(t, from, from + fade), 1 - span(t, to - fade, to));
function show(el, opacity) {
  el.style.opacity = opacity;
  el.style.visibility = opacity <= 0.002 ? "hidden" : "visible";
}
const escape = (text) => text.replace(/[&<>]/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;" })[c]);
const markup = (rows) =>
  rows.map((row) => row.map(([text, fg, bg]) => {
    const style = (fg ? `color:${fg};` : "") + (bg && bg !== "#121212" ? `background:${bg}` : "");
    return style ? `<span style="${style}">${escape(text)}</span>` : escape(text);
  }).join("")).join("\n");
const trimmed = (rows) => rows.filter((row, i, all) => (i > 1 && i < all.length - 2) || row.some(([text]) => text.trim()));
const faded = (label) => [...label].map((letter, i) => `<span style="color:${demo.fade[Math.floor((i * demo.fade.length) / label.length)]}">${escape(letter)}</span>`).join("");

const CLAUDE = `<svg viewBox="0 0 24 24" class="claude-mark"><path d="m4.7144 15.9555 4.7174-2.6471.079-.2307-.079-.1275h-.2307l-.7893-.0486-2.6956-.0729-2.3375-.0971-2.2646-.1214-.5707-.1215-.5343-.7042.0546-.3522.4797-.3218.686.0608 1.5179.1032 2.2767.1578 1.6514.0972 2.4468.255h.3886l.0546-.1579-.1336-.0971-.1032-.0972L6.973 9.8356l-2.55-1.6879-1.3356-.9714-.7225-.4918-.3643-.4614-.1578-1.0078.6557-.7225.8803.0607.2246.0607.8925.686 1.9064 1.4754 2.4893 1.8336.3643.3035.1457-.1032.0182-.0728-.164-.2733-1.3539-2.4467-1.445-2.4893-.6435-1.032-.17-.6194c-.0607-.255-.1032-.4674-.1032-.7285L6.287.1335 6.6997 0l.9957.1336.419.3642.6192 1.4147 1.0018 2.2282 1.5543 3.0296.4553.8985.2429.8318.091.255h.1579v-.1457l.1275-1.706.2368-2.0947.2307-2.6957.0789-.7589.3764-.9107.7468-.4918.5828.2793.4797.686-.0668.4433-.2853 1.8517-.5586 2.9021-.3643 1.9429h.2125l.2429-.2429.9835-1.3053 1.6514-2.0643.7286-.8196.85-.9046.5464-.4311h1.0321l.759 1.1293-.34 1.1657-1.0625 1.3478-.8804 1.1414-1.2628 1.7-.7893 1.36.0729.1093.1882-.0183 2.8535-.607 1.5421-.2794 1.8396-.3157.8318.3886.091.3946-.3278.8075-1.967.4857-2.3072.4614-3.4364.8136-.0425.0304.0486.0607 1.5482.1457.6618.0364h1.621l3.0175.2247.7892.522.4736.6376-.079.4857-1.2142.6193-1.6393-.3886-3.825-.9107-1.3113-.3279h-.1822v.1093l1.0929 1.0686 2.0035 1.8092 2.5075 2.3314.1275.5768-.3218.4554-.34-.0486-2.2039-1.6575-.85-.7468-1.9246-1.621h-.1275v.17l.4432.6496 2.3436 3.5214.1214 1.0807-.17.3521-.6071.2125-.6679-.1214-1.3721-1.9246L14.38 17.959l-1.1414-1.9428-.1397.079-.674 7.2552-.3156.3703-.7286.2793-.6071-.4614-.3218-.7468.3218-1.4753.3886-1.9246.3157-1.53.2853-1.9004.17-.6314-.0121-.0425-.1397.0182-1.4328 1.9672-2.1796 2.9446-1.7243 1.8456-.4128.164-.7164-.3704.0667-.6618.4008-.5889 2.386-3.0357 1.4389-1.882.929-1.0868-.0062-.1579h-.0546l-6.3385 4.1164-1.1293.1457-.4857-.4554.0608-.7467.2307-.2429 1.9064-1.3114Z"/></svg>`;
// The mark, with each part named so the end can bring them in one at a time.
const MARK = `<svg class="mark" viewBox="0 0 32 22"><path class="m-tie" pathLength="1" d="M9 6C16 6 16 16 23 16" fill="none" stroke="#e9e1d0" stroke-width="2.2" stroke-linecap="round" stroke-dasharray="1"/><rect class="m-a" x="1.5" y="1.5" width="9" height="9" rx="2.5" fill="#15120f" stroke="#ff9a5c" stroke-width="2"/><rect class="m-b" x="21.5" y="11.5" width="9" height="9" rx="2.5" fill="#15120f" stroke="#5aa9ff" stroke-width="2"/></svg>`;
const GRAIN = `<svg class="grain"><filter id="grain"><feTurbulence type="fractalNoise" baseFrequency="0.8" numOctaves="2" seed="7"/><feColorMatrix values="0 0 0 0 1  0 0 0 0 1  0 0 0 0 1  0 0 0 0.9 0"/></filter><rect width="100%" height="100%" filter="url(#grain)"/></svg>`;

const stage = $("#stage");
function scene(name, html) {
  const el = document.createElement("section");
  el.className = `scene s-${name}`;
  el.innerHTML = html;
  stage.append(el);
  return el;
}

// The music is 144 beats a minute and its first bar starts 0.03s in. Everything is placed in bars, so every cut
// and every line lands on one. bar(2.5) is the second that the third bar's third beat falls on.
const BAR = (60 / 144) * 4;
const bar = (n) => 0.03 + n * BAR;
const DURATION = bar(54.5);
// The track, recut for the film: [the bar of the track a run starts at, how many bars of it]. Two joins.
// Eight bars come out after the track's sixteenth, where the cards give way to the
// plates: that brings the bar it stops for and the bar it comes back hardest on to 23 and 24, under the name.
// The second is under the cut to the end card, and goes straight to the track's own close: a beat of distortion,
// a hit and a longer run of the distortion, then the stabs and the last hit (found a sixteenth of a bar at a
// time: the distortion starts on the last beat of the track's 75th bar). The track goes quiet on its 57th bar,
// the film's 49, and the drums that lead into its next phrase come in on the second beat of its 61st, the film's
// 52. The bug is held over the first quiet bar and the last card is read over the rest. The end card is cut to
// on that beat, before those drums, so nothing of the next phrase is heard, and the close's hit is a beat into
// the card, on the bar's third.
const MUSIC = [[0, 16], [24, 36.25], [74.75, 2.25]];

// The picture is cut to that music. Its bass drops out for a bar at 5 and at 11, so the quiet line is said on 5
// and the graph is left alone on 11. It stops for 23 and comes back on 24: the knee goes in the silence and the
// name arrives with the drop.
//
// The story, a line at a time: [the bar it comes at, the bar it goes at, the words, where on the frame].
const LINES = [
  [0, 2, "You ask your agent how something works.", "full"],
  [3, 4.75, "It answers in prose.", "low"],
  [5, 6, "You read it twice.", "low"],
  [6, 7.25, "You draw it in your head.", "low"],
  [7.75, 9.75, "But it was never a paragraph.", "low"],
  [10.25, 12, "It was a graph.", "low"],
  [12, 13, "Workflows.", "full"],
  [13, 14, "State machines.", "full"],
  [14, 16, "Most answers have a shape.", "full"],
  [50, 52.25, "A graph your agent draws, that you can rewire and hand back.", "full"],
];
// A line alone is set on a leaf of the atlas, in its ink; a line under something is in the page's own bone.
const captions = { full: scene("full", `<p class="serif"></p><i class="leaf"></i>`), low: scene("low", `<p class="serif"></p>`) };
function linesAt(t) {
  for (const [kind, el] of Object.entries(captions)) {
    const line = LINES.find(([from, to, , where]) => where === kind && t >= bar(from) && t < bar(to));
    if (!line) { show(el, 0); continue; }
    // In fast and out faster: a line is read, then gone on the bar.
    const [from, to, text] = line, u = span(t, bar(from), bar(from) + 0.16);
    el.firstChild.textContent = text;
    // A leaf is cut to and cut from, on the bar, as a page is turned; only its words move.
    show(el, kind === "full" ? 1 : Math.min(u, 1 - span(t, bar(to) - 0.1, bar(to))));
    if (kind === "full") el.firstChild.style.opacity = u;
    el.firstChild.style.transform = `translateY(${lerp(14, 0, settle(u))}px)`;
  }
}

// ── Prose, bars 2 to 12: the paragraph, and the graph that lifts out of it. The question, the nine things and how
// they are joined are the recorded session's first graph (art/session), in the engine's own arrangement of it. ──
const QUESTION = "how does a request get through this app?";
// The paragraph holds everything the graph does: [[a thing]] becomes a box, ((a word)) the label on an edge.
const PROSE = "Every [[request]] goes through one handler, which looks at the method first: [[POST?]] If ((no)), the handler will [[send login form]] and stop. If ((yes)), it will [[read and parse body]], then call [[checkPassword]], and what happens next depends on the [[result]]. A ((wrong)) password gets the login form again. A ((locked)) account gets [[423 locked]]. If it is ((ok)), it is stored in the [[sessions Map]], and the last step is [[set cookie, Signed in]].";
// Where each thing ends up, in the drawing's own columns and rows, and what a column and a row are on the frame.
const X = (column) => 104 + column * 22, Y = (row) => 40 + row * 19;
const NODES = { request: [19.5, 3], "POST?": [19.5, 9], "send login form": [10, 36], "read and parse body": [27, 16.5], checkPassword: [27, 23], result: [27, 29], "423 locked": [27, 36], "sessions Map": [44, 36], "set cookie, Signed in": [44, 42.5] };
// An edge is the corners it turns at, from the middle of one box to the top of another, which it comes down on.
const EDGES = [
  [[19.5, 3], [19.5, 9]], [[19.5, 9], [8, 9], [8, 36]], [[19.5, 9], [19.5, 12], [27, 12], [27, 16.5]], [[27, 16.5], [27, 23]], [[27, 23], [27, 29]],
  [[27, 29], [14, 29], [14, 36]], [[27, 29], [27, 36]], [[27, 29], [44, 29], [44, 36]], [[44, 36], [44, 42.5]],
];
const WIRES = EDGES.map((corners) => {
  const [column, row] = corners.at(-1), x = X(column), tip = Y(row) - 30;
  const d = corners.map(([c, r], i) => (i === 0 ? `M${X(c)} ${Y(r)}` : i === corners.length - 1 ? `L${x} ${tip - 12}` : `L${X(c)} ${Y(r)}`)).join("");
  return [d, `${x},${tip} ${x - 8},${tip - 14} ${x + 8},${tip - 14}`];
});
// (In the order the paragraph says them.)
const TAGS = [["no", 8, 23], ["yes", 27, 13.4], ["wrong", 14, 32.6], ["locked", 27, 32.6], ["ok", 44, 32.6]];
const prose = scene("prose", `
  <p class="ask"><i>&gt;</i> <span></span></p>
  <p class="reply">${PROSE.split(/(\[\[.*?\]\]|\(\(.*?\)\))/).map((part) => part.startsWith("[[") ? `<span class="w n">${part.slice(2, -2)}</span>` : part.startsWith("((") ? `<span class="w n g">${part.slice(2, -2)}</span>` : part.split(/(?<= )/).map((word) => `<span class="w">${word}</span>`).join("")).join("")}</p>
  <svg class="wires" viewBox="0 0 1440 1080">${WIRES.map(([d, head]) => `<path pathLength="1" d="${d}"/><polygon points="${head}"/>`).join("")}</svg>
  ${TAGS.map(([text]) => `<span class="tag">${text}</span>`).join("")}
  ${Object.keys(NODES).map((name) => `<span class="chip">${name}</span>`).join("")}
`);
const words = [...prose.querySelectorAll(".w")];
const chips = [...prose.querySelectorAll(".chip")], tags = [...prose.querySelectorAll(".tag")];
let homes = [], said = [];
function proseAt(t) {
  show(prose, t >= bar(2) && t < bar(12) ? 1 : 0);
  $(".ask span", prose).textContent = QUESTION.slice(0, Math.round(span(t, bar(2.05), bar(2.5)) * QUESTION.length));
  show($(".ask", prose), 1 - span(t, bar(8.4), bar(8.9)));
  // The reply streams in a word at a time, as a model's does.
  const heard = span(t, bar(2.6), bar(4.75)) * words.length;
  const dim = span(t, bar(7.5), bar(8)), gone = span(t, bar(8.4), bar(9.1));
  words.forEach((word, i) => {
    const node = word.classList.contains("n");
    // Once the chips stand over them, the paragraph's own copies of the things in it step back.
    word.style.opacity = i >= heard ? 0 : node ? (dim > 0 ? 0 : 1) : lerp(1, 0.16, dim) * (1 - gone);
  });
  // The nine lift together and take a bar and a half over it, then the wires follow one on another.
  const lift = ease(span(t, bar(8.5), bar(10)));
  chips.forEach((chip, i) => {
    const [x, y] = homes[i], [column, row] = NODES[chip.textContent];
    chip.style.left = `${lerp(x, X(column), lift)}px`;
    chip.style.top = `${lerp(y, Y(row), lift)}px`;
    // Each thing is boxed where it stands in the paragraph, one after another in the order they are said, so the
    // paragraph is seen to hold a graph before anything moves. Then the boxes go to where the graph has them.
    const boxed = span(t, bar(7.5 + i * 0.0625), bar(7.7 + i * 0.0625));
    chip.style.setProperty("--box", boxed);
    show(chip, dim > 0 ? 1 : 0);
    chip.style.color = `color-mix(in srgb, var(--bone) ${boxed * 100}%, #b9b4aa)`;
    // A thing leaves the paragraph at the size it was written there, close in its box so the words beside it are
    // not covered, and is a node's size by the time it is one.
    chip.style.fontSize = `${lerp(35, 28, lift)}px`;
    chip.style.padding = `${lerp(1, 10, lift)}px ${lerp(9, 20, lift)}px`;
  });
  // The words on the edges were in the paragraph too, and go with the things, each to where its edge will be.
  tags.forEach((tag, i) => {
    const [x, y] = said[i], [, column, row] = TAGS[i];
    tag.style.left = `${lerp(x, X(column), lift)}px`;
    tag.style.top = `${lerp(y, Y(row), lift)}px`;
    tag.style.fontSize = `${lerp(35, 22, lift)}px`;
    show(tag, dim > 0 ? 1 : 0);
    // A word that will label an edge is underlined where it stands, after the things are boxed, and the line under
    // it goes as it leaves.
    const lined = span(t, bar(8.05 + i * 0.0625), bar(8.2 + i * 0.0625));
    tag.style.color = `color-mix(in srgb, var(--bone) ${lined * 100}%, #b9b4aa)`;
    tag.style.background = lift < 1 ? "none" : "";
    tag.style.boxShadow = `0 ${lerp(3, 0, lift)}px 0 -0.5px rgb(143 136 123 / ${lined * (1 - lift)})`;
    tag.style.padding = `${lerp(0, 1, lift)}px ${lerp(2, 10, lift)}px`;
  });
  prose.querySelectorAll(".wires path").forEach((path, i) => {
    const drawn = ease(span(t, bar(10 + i * 0.0625), bar(10.5 + i * 0.0625)));
    path.style.strokeDashoffset = 1 - drawn;
    path.style.opacity = span(drawn, 0, 0.25);
    path.nextElementSibling.style.opacity = span(drawn, 0.9, 1);
  });
}

// ── The name, bars 16 to 26. Nobody is told what a ligament is: they watch one made. The knee is a solid thing on
// the film's own dark ground, its bones not yet tied, and it is drawn as the plates are: every point of the frame
// is a ray walked out from the lens until it meets bone or fibre, and bone is given its form as a wash and then
// engraved, with rings round it that swell where it turns from the light and cross where it is darkest. So the
// lines belong to the bone and stay on it as the camera passes. The ligaments are the one thing in colour, and
// their colour is the mark's fade. The scene opens close, inside the joint's own scale, and travels the way the
// ligaments grow; then it draws back, and what the shapes were is plain. The graph is wired on the knee, the knee
// goes, and two of its bones and the ligament between them are the mark. ──
//
// The knee is laid out as the plate's is, 37.6 pixels to the centimetre from where the camera rests, so the graph's
// boxes fall on the bones they name: femur above, tibia and fibula below, the kneecap turned down on its ligament.
const KNEE = `#version 300 es
precision highp float;
uniform vec2 res; uniform vec3 ro, ta, up; uniform float time, air, focus; uniform float grow[5];
out vec4 outColor;
const float PI = 3.14159265;
// The plates' own sepia for the line, and bone.
const vec3 INK = vec3(0.165, 0.110, 0.071), BONE = vec3(0.953, 0.918, 0.839);
float hash1(float n) { return fract(sin(n) * 43758.5453123); }
float hash3(vec3 p) { p = fract(p * 0.3183099 + 0.1); p *= 17.0; return fract(p.x * p.y * p.z * (p.x + p.y + p.z)); }
float noise(vec3 x) {
  vec3 i = floor(x), f = fract(x); f = f * f * (3.0 - 2.0 * f);
  return mix(mix(mix(hash3(i), hash3(i + vec3(1, 0, 0)), f.x), mix(hash3(i + vec3(0, 1, 0)), hash3(i + vec3(1, 1, 0)), f.x), f.y),
             mix(mix(hash3(i + vec3(0, 0, 1)), hash3(i + vec3(1, 0, 1)), f.x), mix(hash3(i + vec3(0, 1, 1)), hash3(i + vec3(1, 1, 1)), f.x), f.y), f.z);
}
float fbm(vec3 p) { float a = 0.5, s = 0.0; for (int i = 0; i < 4; i++) { s += a * noise(p); p = p * 2.03 + 7.1; a *= 0.5; } return s; }
float smin(float a, float b, float k) { float h = clamp(0.5 + 0.5 * (b - a) / k, 0.0, 1.0); return mix(b, a, h) - k * h * (1.0 - h); }
float smax(float a, float b, float k) { return -smin(-a, -b, k); }
float ellipsoid(vec3 p, vec3 r) { float k0 = length(p / r), k1 = length(p / (r * r)); return k0 * (k0 - 1.0) / k1; }
float cone(vec3 p, vec3 a, vec3 b, float r1, float r2) {
  vec3 ba = b - a; float l2 = dot(ba, ba), rr = r1 - r2, a2 = l2 - rr * rr, il2 = 1.0 / l2;
  vec3 pa = p - a; float y = dot(pa, ba), z = y - l2, x2 = dot(pa * l2 - ba * y, pa * l2 - ba * y), y2 = y * y * l2, z2 = z * z * l2;
  float k = sign(rr) * rr * rr * x2;
  if (sign(z) * a2 * z2 > k) return sqrt(x2 + z2) * il2 - r2;
  if (sign(y) * a2 * y2 < k) return sqrt(x2 + y2) * il2 - r1;
  return (sqrt(x2 * a2 * il2) + y * rr) * il2 - r1;
}
float dot2(vec3 v) { return dot(v, v); }
// The nearest point of a curve of three points: how far, and how far along.
vec2 bezier(vec3 pos, vec3 A, vec3 B, vec3 C) {
  vec3 a = B - A, b = A - 2.0 * B + C, c = a * 2.0, d = A - pos;
  float kk = 1.0 / dot(b, b), kx = kk * dot(a, b), ky = kk * (2.0 * dot(a, a) + dot(d, b)) / 3.0, kz = kk * dot(d, a);
  float p = ky - kx * kx, p3 = p * p * p, q = kx * (2.0 * kx * kx - 3.0 * ky) + kz, h = q * q + 4.0 * p3;
  vec2 r;
  if (h >= 0.0) {
    h = sqrt(h); vec2 x = (vec2(h, -h) - q) / 2.0, uv = sign(x) * pow(abs(x), vec2(1.0 / 3.0));
    float t = clamp(uv.x + uv.y - kx, 0.0, 1.0); r = vec2(dot2(d + (c + b * t) * t), t);
  } else {
    float z = sqrt(-p), v = acos(q / (p * z * 2.0)) / 3.0, m = cos(v), n = sin(v) * 1.732050808;
    vec3 t = clamp(vec3(m + m, -n - m, n - m) * z - kx, 0.0, 1.0);
    float dis = dot2(d + (c + b * t.x) * t.x); r = vec2(dis, t.x);
    dis = dot2(d + (c + b * t.y) * t.y); if (dis < r.x) r = vec2(dis, t.y);
  }
  return vec2(sqrt(r.x), r.y);
}
// The five ligaments: the three points of each one's curve, the way it is wide, half its width, and its fibres.
const vec3 LA[5] = vec3[5](vec3(-3.3, 2.6, 0.3), vec3(0.5, 1.9, -0.2), vec3(-0.5, 1.9, 0.3), vec3(3.3, 2.5, -0.2), vec3(0.0, -2.5, 1.95));
const vec3 LB[5] = vec3[5](vec3(-5.05, -0.9, 0.5), vec3(0.3, 0.9, 0.3), vec3(-0.3, 0.9, -0.1), vec3(4.25, 0.6, -0.5), vec3(0.0, -4.2, 2.6));
const vec3 LC[5] = vec3[5](vec3(-1.5, -3.75, 0.5), vec3(-0.35, -0.25, 0.5), vec3(0.35, -0.25, -0.5), vec3(3.9, -1.2, -0.7), vec3(0.0, -5.9, 2.5));
const vec3 LW[5] = vec3[5](vec3(0, 0, 1), vec3(1, 0, 0), vec3(1, 0, 0), vec3(0, 0, 1), vec3(1, 0, 0));
const float LH[5] = float[5](0.5, 0.2, 0.2, 0.22, 0.62);
const float LN[5] = float[5](15.0, 6.0, 6.0, 6.0, 18.0);
float strand, run;
// A ligament on its way: every fibre a cord of its own, growing at its own pace, the front of it open like a hand
// and feeling about until it lands, then drawn tight.
float ligament(vec3 p, int k) {
  float g = grow[k];
  if (g <= 0.0) return 1e5;
  vec3 A = LA[k], B = LB[k], C = LC[k];
  vec2 bz = bezier(p, A, B, C);
  float reach = LH[k] * 2.0 + 0.35;
  if (bz.x > reach + 0.5) return bz.x - reach;
  float t = bz.y, landed = smoothstep(0.88, 1.0, g), tip = smoothstep(g - 0.24, g, t) * (1.0 - landed);
  vec3 P = mix(mix(A, B, t), mix(B, C, t), t), T = normalize(mix(B - A, C - B, t));
  vec3 W = normalize(LW[k] - T * dot(LW[k], T)), N = cross(T, W), d = p - P;
  float len = length(B - A) + length(C - B), wide = LH[k] * (1.0 + 0.75 * tip) * (1.0 - 0.14 * sin(PI * t));
  float cell = wide * 2.0 / LN[k], u = dot(d, W) + wide, i = clamp(floor(u / cell), 0.0, LN[k] - 1.0), h = hash1(i + float(k) * 17.3);
  float gi = pow(g, mix(0.62, 1.5, h)), wave = t * 16.0 + h * 6.283 + time * 3.2;
  vec3 q = vec3(u - (i + 0.5) * cell + cos(wave * 0.7) * 0.03 * tip, dot(d, N) + sin(wave) * 0.07 * tip, max(t - gi, 0.0) * len + dot(d, T));
  strand = h; run = t;
  return (length(q) - cell * 0.56 * (1.0 - 0.5 * smoothstep(gi - 0.1, gi, t) * (1.0 - landed))) * 0.8;
}
float bones(vec3 p) {
  float lump = (fbm(p * 1.3) - 0.5) * 0.07 + (fbm(p * 4.5 + 2.0) - 0.5) * 0.02;
  // The femur: a shaft, and the two condyles it stands on, with the notch between them.
  float femur = smin(cone(p, vec3(0, 3.4, 0), vec3(0, 11, 0), 1.4, 1.12), smin(ellipsoid(p - vec3(-1.9, 1.75, 0), vec3(1.8, 1.55, 2.1)), ellipsoid(p - vec3(1.9, 1.75, 0), vec3(1.8, 1.55, 2.1)), 0.5), 1.5);
  femur = smax(femur, -ellipsoid(p - vec3(0, 0.5, 0.3), vec3(0.62, 1.3, 3.0)), 0.3);
  femur = smax(femur, p.y - 9.2, 0.08);
  // The tibia: its plateau, the shaft under it, the knob the kneecap's ligament holds, the ridge between the condyles.
  float tibia = smin(ellipsoid(p - vec3(0, -1.25, 0), vec3(3.45, 0.95, 2.3)), cone(p, vec3(0, -2.2, 0), vec3(0, -11, 0), 1.9, 1.05), 1.3);
  tibia = smin(tibia, ellipsoid(p - vec3(0, -2.7, 1.5), vec3(0.8, 1.0, 0.6)), 0.6);
  tibia = smin(tibia, ellipsoid(p - vec3(0, -0.35, 0), vec3(0.55, 0.45, 0.8)), 0.35);
  float fibula = smin(cone(p, vec3(3.9, -2.0, -0.7), vec3(3.95, -11, -0.5), 0.5, 0.42), length(p - vec3(3.9, -1.6, -0.7)) - 0.72, 0.4);
  float shin = smax(min(tibia, fibula), -p.y - 9.2, 0.08);
  float cap = ellipsoid(p - vec3(0, -7.1, 2.3), vec3(1.25, 1.45, 0.62));
  return min(min(femur, shin), cap) - lump;
}
float along;
vec2 map(vec3 p) {
  vec2 d = vec2(bones(p), 0.0);
  for (int k = 0; k < 5; k++) { float l = ligament(p, k); if (l < d.x) { d = vec2(l, 1.0 + strand); along = run; } }
  return d;
}
vec3 normal(vec3 p, float e) {
  vec2 k = vec2(1, -1);
  return normalize(k.xyy * map(p + k.xyy * e).x + k.yyx * map(p + k.yyx * e).x + k.yxy * map(p + k.yxy * e).x + k.xxx * map(p + k.xxx * e).x);
}
float shadow(vec3 p, vec3 l) {
  float s = 1.0, t = 0.08;
  // (Only the bones throw one: a cord is too fine, and its shadow breaks up into teeth.)
  for (int i = 0; i < 64; i++) { float h = bones(p + l * t); s = min(s, 7.0 * h / t); t += clamp(h, 0.02, 0.5); if (s < 0.002 || t > 20.0) break; }
  return clamp(s, 0.0, 1.0);
}
float occlusion(vec3 p, vec3 n) {
  float o = 0.0, w = 1.0;
  for (int i = 1; i <= 5; i++) { float h = 0.09 * float(i * i) * 0.45; o += (h - map(p + n * h).x) * w; w *= 0.62; }
  return clamp(1.0 - 1.6 * o, 0.0, 1.0);
}
// One cut of the burin across a field of them: x counts the lines, w is how much of the gap the line fills.
// Lines too close together for the frame to hold are given as the tone they would have made.
float stroke(float x, float soft, float w) { float d = abs(fract(x + 0.5) - 0.5) * 2.0, aa = min(soft * 1.3, 0.5); return w <= 0.0 ? 0.0 : mix(1.0 - smoothstep(w - aa, w + aa, d), w, smoothstep(0.25, 0.5, soft)); }
// Lines along c, about as far apart on the screen however near the camera is: as it comes in, each gap is cut
// again, the new line coming up between two that stay where they were.
float hatch(float c, float w, float dist) {
  float l = log2(dist / 20.0), f = 9.0 * exp2(-floor(l)), soft = fwidth(c);
  return mix(stroke(c * f, soft * f, w), stroke(c * f * 0.5, soft * f * 0.5, w), fract(l));
}
// Dust in the air, which is what shows the camera is moving: motes in a lattice three centimetres to the cell,
// each afloat on a slow swell of its own, most of them the colour of paper and a few the mark's two. They are lit
// from behind, by the light beyond the joint, so one that hangs between the lens and that light is the brightest
// and has a little halo; and each brightens and dims a little, slowly. One near the distance the lens is set to
// is a point; one far from it is a wide faint disc.
vec3 motes(vec3 from, vec3 rd, float depth) {
  vec3 seen = vec3(0.0);
  float lit = 0.75 + 1.9 * exp(-dot2(cross(from, rd)) / 30.0);
  for (int k = 0; k < 38; k++) {
    vec3 cell = floor((from + rd * (1.0 + float(k))) / 3.0);
    float h = hash3(cell * 1.31 + 0.7);
    if (h > 0.2) continue;
    vec3 j = vec3(hash3(cell + 11.1), hash3(cell + 23.7), hash3(cell + 5.3));
    vec3 c = (cell + 0.27 + 0.46 * j) * 3.0 + 0.4 * sin(time * 0.11 + j * 6.283) * vec3(1.0, 0.6, 1.0);
    float tm = dot(c - from, rd);
    if (tm < 0.8 || tm > depth) continue;
    float r = min(0.026 + 0.15 * abs(tm - focus) / max(focus, 1.0), 0.3), away = length(c - from - rd * tm);
    vec3 tint = h < 0.04 ? vec3(1.0, 0.66, 0.42) : h < 0.08 ? vec3(0.45, 0.72, 1.0) : vec3(0.96, 0.89, 0.76);
    float body = smoothstep(r, r * 0.55, away) * min(1.0, 0.003 / (r * r)), halo = 0.16 * smoothstep(r * 4.0, r, away) * min(1.0, 0.0012 / (r * r));
    seen = max(seen, tint * (body + halo) * lit * (0.82 + 0.18 * sin(time * 0.8 + j.x * 6.283)));
  }
  return seen;
}
void main() {
  vec2 uv = (gl_FragCoord.xy - 0.5 * res) / res.y;
  vec3 cw = normalize(ta - ro), cu = normalize(cross(cw, up)), cv = cross(cu, cw);
  vec3 rd = normalize(cw + (uv.x * cu + uv.y * cv) * 0.4802);
  vec3 key = normalize(vec3(-0.45, 0.5, 0.74));
  // Nothing behind it: the knee stands on the film's own ground.
  vec3 col = vec3(0.082, 0.071, 0.059);
  // While the camera is in among the bones there is a warm light somewhere behind the joint, which a ray sees the
  // more of the nearer it passes the middle. It is gone by the time the camera is back.
  col += vec3(0.20, 0.125, 0.07) * exp(-dot2(cross(ro, rd)) / 30.0) * air * 0.7;
  float far = 400.0, depth = far, page = far;
  // Nothing of the knee is further than this from the middle of the joint.
  float b = dot(ro, rd), c = dot(ro, ro) - 14.5 * 14.5, h = b * b - c;
  if (h > 0.0) {
    float t = max(-b - sqrt(h), 0.1), out_ = min(-b + sqrt(h), page);
    vec2 hit = vec2(1.0, 0.0);
    for (int i = 0; i < 160; i++) { hit = map(ro + rd * t); if (hit.x < 0.0012 * t || t > out_) break; t += hit.x * 0.75; }
    if (t < out_ && hit.x < 0.01 * t) {
      depth = t;
      vec3 p = ro + rd * t, n = normal(p, 0.004 + 0.0006 * t);
      float ao = occlusion(p, n), sh = shadow(p + n * 0.02, key);
      float lit = pow(clamp((dot(n, key) + 0.3) / 1.3, 0.0, 1.0), 1.3) * sh;
      // How dark the engraver must make this point: turned from the light, in shadow, or in a hollow.
      float dark = clamp(0.95 * (1.0 - lit) + 0.55 * (1.0 - ao) - 0.14, 0.0, 1.0);
      if (hit.y < 0.5) {
        // Bone: solid first, its form a wash from bone in the light to umber in the shade. Then the burin over
        // all of it but the light: rings round it that swell as it turns away, crossed in the deepest shade, and
        // the pits and grain a bone has, drawn fine.
        float ink = max(hatch(p.y, dark * 0.6 - 0.1, t), hatch(dot(p, vec3(0.62, 0.62, 0.48)), smoothstep(0.72, 1.0, dark) * 0.5 - 0.04, t));
        float pits = smoothstep(0.8, 0.84, noise(p * 75.0)) * (0.3 + 0.4 * smoothstep(0.05, 0.5, dark));
        float grain = fbm(p * vec3(18.0, 3.5, 18.0));
        col = BONE * mix(vec3(0.56, 0.48, 0.38), vec3(1.0), smoothstep(0.0, 0.85, 1.0 - dark)) * (0.9 + 0.18 * grain) * (0.97 + 0.06 * fbm(p * 6.0));
        col = mix(col, INK, clamp(max(ink, pits), 0.0, 1.0) * 0.86);
      } else {
        // Ligament: the mark's own fade, ember where it leaves one bone and sky where it reaches the next, every
        // fibre a little its own shade and drawn down its two sides in the dark of its own colour.
        float where = along;
        vec3 fade = mix(vec3(1.0, 0.604, 0.361), vec3(0.353, 0.663, 1.0), smoothstep(0.08, 0.92, where));
        col = fade * (0.86 + 0.2 * (hit.y - 1.0)) * (1.0 - 0.32 * dark) * (0.95 + 0.1 * fbm(p * 9.0));
        col = mix(col, fade * 0.3, smoothstep(0.45, 0.82, 1.0 - abs(dot(n, rd))) * 0.9);
        // They are a little wet: each cord carries a thin streak of the key light down it, and the light beyond
        // the joint comes through the ones that stand between it and the lens.
        vec3 beyond = normalize(-normalize(ro) * 9.0 - p);
        col += vec3(1.0, 0.95, 0.86) * pow(clamp(dot(reflect(rd, n), key), 0.0, 1.0), 26.0) * 0.42 * lit;
        col += mix(fade, vec3(1.0, 0.9, 0.74), 0.35) * pow(clamp(dot(n, beyond) * 0.5 + 0.5, 0.0, 1.0), 2.0) * smoothstep(0.15, 0.6, 1.0 - abs(dot(n, rd))) * 0.38 * air;
      }
    }
  }
  col += motes(ro, rd, depth) * air;
  outColor = vec4(col, depth);
}`;
// The press: the picture is pulled a little out of true, as a hand's line is, and differently six times a
// second; what is not at the distance the lens is set to is spread over a disc; every edge where one thing stands
// in front of another is drawn in ink; and here and there the ink did not take.
const LENS = `#version 300 es
precision highp float;
uniform sampler2D img; uniform vec2 res; uniform float focus, open, seed, frame, dense;
out vec4 outColor;
const vec3 INK = vec3(0.165, 0.110, 0.071);
// What is nearly at the lens's distance is left exactly sharp.
float disc(float d) { return clamp(open * abs(d - focus) / min(d, 90.0) - 1.5, 0.0, 12.0) * dense; }
float hash(vec2 p) { return fract(sin(dot(p, vec2(12.9898, 78.233))) * 43758.5453); }
float noise(vec2 p) { vec2 i = floor(p), f = fract(p); f = f * f * (3.0 - 2.0 * f); return mix(mix(hash(i), hash(i + vec2(1, 0)), f.x), mix(hash(i + vec2(0, 1)), hash(i + vec2(1, 1)), f.x), f.y); }
void main() {
  vec2 px = gl_FragCoord.xy / dense;
  vec2 uv = (px + (vec2(noise(px / 60.0 + seed), noise(px / 60.0 + seed + 31.7)) - 0.5) * 1.0) * dense / res;
  vec4 here = texture(img, uv);
  float mine = disc(here.a), sum = 1.0;
  vec3 col = here.rgb;
  for (int i = 0; i < 64; i++) {
    float r = sqrt((float(i) + 0.5) / 64.0) * 12.0 * dense, a = float(i) * 2.39996;
    vec4 there = texture(img, uv + vec2(cos(a), sin(a)) * r / res);
    // It reaches here if its own disc is that wide, and either it is in front or this point is itself spread.
    float w = smoothstep(r - dense, r + dense, disc(there.a)) * (there.a < here.a ? 1.0 : smoothstep(r - dense, r + dense, mine));
    col += there.rgb * w; sum += w;
  }
  col /= sum;
  float step_ = 0.0;
  for (int i = 0; i < 4; i++) { float a = float(i) * 1.5708 + 0.4; step_ = max(step_, abs(log(texture(img, uv + vec2(cos(a), sin(a)) * 1.25 * dense / res).a) - log(here.a))); }
  col = mix(col, INK, smoothstep(0.012, 0.045, step_) * (1.0 - smoothstep(2.5, 9.0, mine / dense)) * 0.92);
  // (Only where there is something drawn: the air behind is left alone.)
  float tone = dot(col, vec3(0.33)), inked = step(here.a, 300.0) * (1.0 - smoothstep(0.15, 0.5, tone));
  col = mix(col, vec3(0.898, 0.855, 0.757), smoothstep(0.62, 0.8, noise(px / 1.6 + seed * 3.0)) * inked * 0.2);
  col *= 1.0 - 0.2 * dot(uv - 0.5, uv - 0.5) * 2.0;
  col += (hash(floor(px) + frame) - 0.5) * 0.025;
  outColor = vec4(col, 1.0);
}`;
// The bars each ligament grows over, in the order the shader has them: the inner band, the two that cross in the
// notch, the outer cord, and the one the kneecap hangs on.
const GROWN = [[16.25, 17.7], [17.75, 18.4], [17.85, 18.5], [18.7, 19.45], [19.7, 20.65]];
// The camera at each bar: [the bar, where it is, what it looks at, how far its up is the page's], in centimetres
// from the middle of the joint. Every ligament grows from the thigh toward the shin, and so does the camera go:
// one flight down the length of the leg, looking the way it is going, with each band growing away ahead of it.
// It opens close behind the inner one, where nobody can yet tell what the great pale shapes are, crosses over the
// front of the joint as the two in the notch grow, passes the outer one, and follows the last down to the
// kneecap. Only then does it go up, to rest facing the knee with the femur at the top, and it is a knee.
const REST = [0, 0, 59.8];
const SHOTS = [
  [16, [-7, 9.5, 3.6], [-3.4, 2.4, 0.3], [1]], [17.7, [-7.6, 2.6, 3.4], [-2.4, -3.6, 0.5], [1]], [18.3, [-0.5, 2.6, 8.5], [0, 0.2, 0.3], [1]],
  [18.8, [9, 4.8, 4.2], [3.4, 1.6, -0.3], [1]], [19.45, [7, 0.4, 4.6], [3.9, -1.4, -0.6], [1]], [20.0, [3, -1.6, 8.5], [0, -3.4, 2], [1]], [20.65, [1.6, -4.4, 9], [0, -5.9, 2.5], [1]], [21.75, REST, [0, 0, 0], [0]],
];
// What each ligament is called, said as it is made: [the name, the middle of it in the knee, the bar it is named
// at, the bar the camera has left it by, where the name ends up on the frame]. A name rides on its ligament
// through the flight, and when the camera is back and the graph is wired, it is that edge's label and always was.
const NAMES = [
  ["collateral", [-3.73, -0.74, 0.45], 16.95, 17.95, [839.6, 499.7]],
  ["cruciate", [0, 0.85, 0.1], 18.15, 18.8, [960, 409.7]],
  ["collateral", [3.92, 0.62, -0.48], 19.1, 19.7, [1109.5, 499.7]],
  ["patellar", [0, -3.52, 2.27], 20.15, 30, [960, 750.2]],
];
// This cut gives the graph a bar to itself. The flight is the first cut's, bar for bar, so each ligament still
// grows on its beat; only the last draw back is over a beat sooner.
SHOTS.at(-1)[0] = 21.5;
const plate = scene("plate", `
  <canvas class="knee" width="1920" height="1080"></canvas>
  <div class="names">${NAMES.map(([name]) => `<span class="called">${name}</span>`).join("")}</div>
  <div class="world">
    <svg class="cut" viewBox="0 0 1920 1080"><path fill="none" stroke-linecap="round"/><rect/><rect/></svg>
    <svg class="over wires" viewBox="0 0 1000 1300">
      <g class="edges"><path pathLength="1" d="M415 300H340Q326 300 326 314V866Q326 880 340 880H416"/><path pathLength="1" d="M500 334V840"/><path pathLength="1" d="M585 300H702Q716 300 716 314V840"/><path pathLength="1" d="M500 914V994"/></g>
      <g class="heads"><path d="M425 880l-14 -8v16z"/><path d="M500 848l-8 -14h16z"/><path d="M716 848l-8 -14h16z"/><path d="M500 1002l-8 -14h16z"/></g>
      <g class="labels"><rect x="239" y="573" width="174" height="38" rx="6"/><text x="326" y="600">collateral</text><rect x="428" y="443" width="144" height="38" rx="6"/><text x="500" y="470">cruciate</text><rect x="629" y="573" width="174" height="38" rx="6"/><text x="716" y="600">collateral</text><rect x="428" y="935" width="144" height="38" rx="6"/><text x="500" y="962">patellar</text></g>
    </svg>
    <svg class="over boxes" viewBox="0 0 1000 1300">
      <g class="nodes"><g><rect x="415" y="268" width="170" height="64" rx="12"/><text x="500" y="311">femur</text></g><g><rect x="425" y="848" width="150" height="64" rx="12"/><text x="500" y="891">tibia</text></g><g><rect x="631" y="848" width="170" height="64" rx="12"/><text x="716" y="891">fibula</text></g><g><rect x="406" y="1002" width="188" height="64" rx="12"/><text x="500" y="1045">patella</text></g></g>
    </svg>
  </div>
  <div class="title"><b class="serif">ligament</b><p>${CLAUDE}a Claude Code mod</p><p class="by-line">by Furkan Kalaycioglu · ligament.furkankly.dev</p></div>`);
// The mark's three parts as [x, y, width, height, corner, stroke] and the edge's four points: first lying under
// the graph's femur and fibula and the edge from one to the other, then as the mark itself over the title.
// The scene is laid out on the first cut's frame, 1920 wide, and this one looks at the middle 1440 of it. The lens
// is the same, so the knee is the size it was and there is less empty ground beside it.
Object.assign(plate.style, { left: "-240px", right: "auto", width: "1920px" });
const BONES = { a: [901.2, 275.5, 117.6, 44.3, 8.3, 2.1], b: [1050.7, 676.8, 117.6, 44.3, 8.3, 2.1], tie: [[1018.8, 297.6], [1109.5, 297.6], [1109.5, 297.6], [1109.5, 671.3]] };
const SIGN = { a: [873, 243, 54, 54, 15, 12], b: [993, 303, 54, 54, 15, 12], tie: [[918, 270], [960, 270], [960, 330], [1002, 330]] };
const mixed = (from, to, u) => `color-mix(in srgb, var(--${to}) ${u * 100}%, var(--${from}))`;
const glide = (x) => (1 - Math.cos(Math.PI * x)) / 2;

// The canvas has as many pixels as the page gives it, and the picture is drawn with four for each of those, which
// the lens brings down to one: that is what keeps a fine line fine.
// (Half as dense again as the page, since this cut shows the knee closer than it is drawn.)
const DENSE = window.devicePixelRatio * 1.5, FINE = 2 * DENSE;
$(".knee", plate).width = 1920 * DENSE;
$(".knee", plate).height = 1080 * DENSE;
const gl = $(".knee", plate).getContext("webgl2", { preserveDrawingBuffer: true, antialias: false });
gl.getExtension("EXT_color_buffer_float");
function program(source) {
  const made = gl.createProgram();
  for (const [kind, text] of [[gl.VERTEX_SHADER, "#version 300 es\nvoid main() { gl_Position = vec4(vec2(gl_VertexID % 2, gl_VertexID / 2) * 4.0 - 1.0, 0.0, 1.0); }"], [gl.FRAGMENT_SHADER, source]]) {
    const shader = gl.createShader(kind);
    gl.shaderSource(shader, text);
    gl.compileShader(shader);
    if (!gl.getShaderParameter(shader, gl.COMPILE_STATUS)) throw new Error(gl.getShaderInfoLog(shader));
    gl.attachShader(made, shader);
  }
  gl.linkProgram(made);
  if (!gl.getProgramParameter(made, gl.LINK_STATUS)) throw new Error(gl.getProgramInfoLog(made));
  return made;
}
const knee = program(KNEE), lens = program(LENS), wide = 1920 * FINE, high = 1080 * FINE;
const taken = gl.createTexture(), frame = gl.createFramebuffer();
gl.bindTexture(gl.TEXTURE_2D, taken);
gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA16F, wide, high, 0, gl.RGBA, gl.HALF_FLOAT, null);
for (const [name, value] of [[gl.TEXTURE_MIN_FILTER, gl.LINEAR], [gl.TEXTURE_MAG_FILTER, gl.LINEAR], [gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE], [gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE]]) gl.texParameteri(gl.TEXTURE_2D, name, value);
gl.bindFramebuffer(gl.FRAMEBUFFER, frame);
gl.framebufferTexture2D(gl.FRAMEBUFFER, gl.COLOR_ATTACHMENT0, gl.TEXTURE_2D, taken, 0);
gl.bindVertexArray(gl.createVertexArray());
function shoot(t, at, to, level) {
  gl.bindFramebuffer(gl.FRAMEBUFFER, frame);
  gl.viewport(0, 0, wide, high);
  gl.useProgram(knee);
  gl.uniform2f(gl.getUniformLocation(knee, "res"), wide, high);
  gl.uniform3f(gl.getUniformLocation(knee, "ro"), ...at);
  gl.uniform3f(gl.getUniformLocation(knee, "ta"), ...to);
  gl.uniform3f(gl.getUniformLocation(knee, "up"), 0, 1 - level, level);
  gl.uniform1f(gl.getUniformLocation(knee, "air"), level);
  gl.uniform1f(gl.getUniformLocation(knee, "focus"), Math.hypot(at[0] - to[0], at[1] - to[1], at[2] - to[2]));
  gl.uniform1f(gl.getUniformLocation(knee, "time"), t);
  gl.uniform1fv(gl.getUniformLocation(knee, "grow"), GROWN.map(([from, till]) => glide(span(t, bar(from), bar(till)))));
  // In strips, so that no one draw is long enough for the browser to give up on it.
  gl.enable(gl.SCISSOR_TEST);
  for (let strip = 0; strip < 24; strip++) { gl.scissor(0, (strip * high) / 24, wide, high / 24); gl.drawArrays(gl.TRIANGLES, 0, 3); gl.finish(); }
  gl.disable(gl.SCISSOR_TEST);
  gl.bindFramebuffer(gl.FRAMEBUFFER, null);
  gl.viewport(0, 0, 1920 * DENSE, 1080 * DENSE);
  gl.useProgram(lens);
  const focus = Math.hypot(at[0] - to[0], at[1] - to[1], at[2] - to[2]);
  gl.uniform2f(gl.getUniformLocation(lens, "res"), 1920 * DENSE, 1080 * DENSE);
  gl.uniform1f(gl.getUniformLocation(lens, "dense"), DENSE);
  gl.uniform1f(gl.getUniformLocation(lens, "focus"), focus);
  // Close to, the lens is wide open; from where it rests the whole knee is sharp.
  gl.uniform1f(gl.getUniformLocation(lens, "open"), 20 * (1 - within((focus - 18) / 30)));
  // Six drawings a second, three of them in turn; the grain is new every frame.
  gl.uniform1f(gl.getUniformLocation(lens, "seed"), (Math.floor(t * 6) % 3) * 17.3);
  gl.uniform1f(gl.getUniformLocation(lens, "frame"), Math.floor(t * 30) * 7.13);
  gl.drawArrays(gl.TRIANGLES, 0, 3);
  gl.finish();
}

function plateAt(t) {
  show(plate, t >= bar(16) && t < bar(26) ? 1 : 0);
  if (t < bar(16) || t >= bar(26)) return;
  // The knee is gone from under the graph by the bar the music stops for, and through three beats of that bar the
  // graph is alone on the frame, brought closer: only boxes, edges and their labels. In the fourth it becomes the mark.
  // The knee, the graph and the names are brought closer as one, about the middle of the frame.
  const bare = ease(span(t, bar(22.5), bar(22.75))), canvas = $(".knee", plate);
  // The camera also stops short of where the first cut rested, so the knee stands the height of the frame.
  const near = lerp(1, 1.3, ease(span(t, bar(20), bar(21.5)))) * lerp(1, 1.23, ease(span(t, bar(22.75), bar(23.25))));
  const close = lerp(near, 1, ease(span(t, bar(23.75), bar(24))));
  for (const part of [canvas, $(".world", plate), $(".names", plate)]) { part.style.transformOrigin = "960px 540px"; part.style.transform = `scale(${close.toFixed(4)})`; }
  show(canvas, 1 - bare);
  const last = SHOTS.length - 1, next = SHOTS.findIndex(([at]) => t < bar(at)), i = next < 0 ? last - 1 : Math.max(0, next - 1), at = (n) => bar(SHOTS[n][0]);
  // (Moving when the scene is cut to; at rest only at the end.)
  const slope = (n, k, axis) => (n === last ? 0 : (SHOTS[n + 1][k][axis] - SHOTS[Math.max(n - 1, 0)][k][axis]) / (at(n + 1) - at(Math.max(n - 1, 0))));
  const length = at(i + 1) - at(i), s = within((t - at(i)) / length);
  const along = (k) => SHOTS[0][k].map((_, axis) => (2 * s ** 3 - 3 * s ** 2 + 1) * SHOTS[i][k][axis] + (s ** 3 - 2 * s ** 2 + s) * length * slope(i, k, axis) + (-2 * s ** 3 + 3 * s ** 2) * SHOTS[i + 1][k][axis] + (s ** 3 - s ** 2) * length * slope(i + 1, k, axis));
  const eye = along(1), aim = along(2), level = within(along(3)[0]);
  if (bare < 1) shoot(t, eye, aim, level);
  // Where a point of the knee falls on the frame, by the same lens the shader looks through.
  const minus = (a, b) => a.map((v, n) => v - b[n]), dot = (a, b) => a[0] * b[0] + a[1] * b[1] + a[2] * b[2], cross = (a, b) => [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]], unit = (a) => a.map((v) => v / Math.hypot(...a));
  const ahead = unit(minus(aim, eye)), right = unit(cross(ahead, [0, 1 - level, level])), above = cross(right, ahead);
  const seen = (point) => { const d = minus(point, eye), deep = dot(d, ahead); return [960 + (dot(d, right) / (deep * 0.4802)) * 1080, 540 - (dot(d, above) / (deep * 0.4802)) * 1080, deep]; };
  // A name comes up on its ligament once that is half grown, goes when the camera has left it behind, and they
  // all come back as the camera draws away. Close to they are set larger; at rest they are the graph's own labels.
  const back = span(t, bar(21), bar(21.3)), wired = ease(span(t, bar(21.6), bar(22.2))), lost = 1 - span(t, bar(23.75), bar(23.85));
  plate.querySelectorAll(".called").forEach((name, n) => {
    const [, middle, from, till, home] = NAMES[n], [x, y, deep] = seen(middle), u = span(t, bar(from), bar(from) + 0.2);
    const inside = deep > 0 && x > 140 && x < 1780 && y > -60 && y < 1140 ? 1 : 0;
    show(name, Math.max(Math.min(u, 1 - span(t, bar(till), bar(till + 0.2))) * inside, back) * lost);
    name.style.transform = `translate(${lerp(x, home[0], wired).toFixed(1)}px, ${lerp(y, home[1], wired).toFixed(1)}px) translate(-50%, -50%) scale(${(lerp(0.94, 1, settle(u)) * (1 + 0.9 * level)).toFixed(3)})`;
  });
  const wires = $(".wires", plate), boxes = $(".boxes", plate);
  // A node a beat once the camera is back, then every edge at once.
  [...$(".nodes", boxes).children].forEach((node, n) => {
    const u = span(t, bar(21.5 + n * 0.25), bar(21.62 + n * 0.25));
    node.style.opacity = u;
    node.style.transformBox = "fill-box";
    node.style.transformOrigin = "center";
    node.style.transform = `scale(${lerp(0.94, 1, settle(u))})`;
  });
  // The graph gives up one edge to the mark: from then that edge is the mark's.
  const kept = t >= bar(23.75);
  wires.querySelectorAll(".edges path").forEach((path, n) => {
    const drawn = settle(span(t, bar(22.35), bar(22.5)));
    path.style.strokeDashoffset = 1 - drawn;
    path.style.opacity = drawn > 0 && !(kept && n === 2) ? 1 : 0;
  });
  $(".heads", wires).style.opacity = span(t, bar(22.5), bar(22.6));
  // (The edges' labels are the names that came with the ligaments.)
  $(".labels", wires).style.opacity = 0;
  $(".heads", wires).children[2].style.opacity = kept ? 0 : 1;
  // The rest of the graph goes, and what is left draws in to the mark.
  const gone = 1 - span(t, bar(23.75), bar(23.85));
  show(wires, gone);
  show(boxes, gone);
  const cut = $(".cut", plate), u = ease(span(t, bar(23.75), bar(24)));
  show(cut, kept ? 1 : 0);
  const [edge, a, b] = cut.children;
  [[a, "a", "ember"], [b, "b", "sky"]].forEach(([rect, key, colour]) => {
    const [bx, by, w, h, r, stroke] = BONES[key].map((v, n) => lerp(v, SIGN[key][n], u));
    rect.setAttribute("x", bx); rect.setAttribute("y", by); rect.setAttribute("width", w); rect.setAttribute("height", h); rect.setAttribute("rx", r);
    rect.setAttribute("stroke-width", stroke);
    rect.style.stroke = mixed("bone", colour, u);
  });
  const [q0, q1, q2, q3] = BONES.tie.map((point, n) => point.map((v, k) => lerp(v, SIGN.tie[n][k], u)));
  edge.setAttribute("d", `M${q0}C${q1} ${q2} ${q3}`);
  edge.setAttribute("stroke-width", lerp(3.5, 13, u));
  edge.style.stroke = mixed("ember", "bone", u);
  const title = $(".title", plate);
  // The name is not faded in: it is there on the bar the music comes back.
  show(title, t >= bar(24) ? 1 : 0);
  $("p", title).style.opacity = span(t, bar(24.5), bar(24.7));
  // Whose it is, said here and not only on the last card, which fewer people reach.
  $(".by-line", title).style.opacity = span(t, bar(25), bar(25.2));
}

// ── The loop, bars 26 to 37: the recorded session's own screens (art/session), with the view kept close on where
// the thing is happening, since a whole terminal on a phone is too small to read. ──
const loop = scene("loop", `
  <div class="term" style="--cols:${take.columns};--rows:${take.rows}">
    <p class="bar">${CLAUDE}Claude Code</p>
    <div class="take-screen"><div class="take-zoom"><pre class="take"></pre><i class="term-pointer is-on"></i></div></div>
  </div>
  <div class="beats3 serif"><span>The model draws.</span><span>You change it.</span><span>You send it back.</span></div>`);
document.head.insertAdjacentHTML("beforeend", `<style>${take.styles.map((style, n) => `.take .s${n}{${style}}`).join("")}</style>`);
// (A phone draws the terminal's record sign as an emoji, and so may whatever plays this back.)
const screens = take.lines.map((line) => line.replaceAll("⏺", "●"));
const starts = [];
{ let at = 0; for (const frame of take.frames) { starts.push(at); at += frame.h / 1000; } }
// Each place the pointer rests, and the second it gets there.
const rests = take.frames.flatMap((frame, i) => (frame.p && String(frame.p) !== String(take.frames[i - 1]?.p) ? [{ at: starts[i], p: frame.p }] : []));
// The recording's own seconds against the music's bars: [the bar, the second of the session it shows]. Every
// event is on a beat. /graph is typed on 29. The edit is sent into the bar the track stops for, 33, and the
// sentence is entered on 34, so the model's answer comes back with the track.
const LOOP = [[26, 0.9], [27.25, 4.3], [27.75, 9.82], [28.75, 12.2], [29, 13.09], [29.5, 14.55], [33, 22.2], [34, 27.2], [34.75, 32.39], [36.5, 34.9], [37, 35.6]];
// Where the view is: [the bar it starts moving, the bar it is there by, how close, the column and row it is on].
const VIEW = [
  [26, 26, 2.4, 34, 57], [27.25, 27.75, 1.6, 28, 18], [28, 28.75, 1.6, 28, 36], [28.75, 29, 2.4, 34, 57], [29.5, 29.75, 1, 110, 24],
  [30.25, 30.75, 2.05, 138, 41], [33, 33.25, 2.4, 34, 53], [34, 34.5, 1.6, 32, 13], [35, 36.5, 1.6, 32, 42],
];
const TYPE = 12.6, COLUMN = TYPE * 0.6, ROW = TYPE * 1.32;
let shown = -1;
function loopAt(t) {
  show(loop, t >= bar(26) && t < bar(37) ? 1 : 0);
  if (t < bar(26) || t >= bar(37)) return;
  const next = Math.max(1, LOOP.findIndex(([at]) => t < bar(at))), from = LOOP.at(next - 1), to = LOOP.at(next) ?? from;
  const d = lerp(from[1], to[1], span(t, bar(from[0]), bar(to[0])));
  const beat = t < bar(29) ? 0 : t < bar(33) ? 1 : 2;
  [...$(".beats3", loop).children].forEach((line, i) => (line.style.opacity = i === beat ? 1 : 0.26));
  const i = Math.max(0, starts.findLastIndex((at) => at <= d)), frame = take.frames[i];
  if (i !== shown) $(".take", loop).innerHTML = frame.r.map((row) => `<b>${screens[row]}</b>`).join("");
  shown = i;
  // The view rests on one place, then moves to the next and is there by its bar.
  const now = VIEW.findLastIndex(([leaves]) => t >= bar(leaves)), [leaves, there, ...at] = VIEW[Math.max(0, now)], was = VIEW[Math.max(0, now - 1)].slice(2);
  const u = there > leaves ? ease(span(t, bar(leaves), bar(there))) : 1;
  const [near, column, row] = at.map((value, n) => lerp(was[n], value, u));
  const screen = $(".take-screen", loop), wide = screen.clientWidth, high = screen.clientHeight;
  // (Sideways the view may run past the terminal's left edge, so a drawing at the start of the line can stand in the middle.)
  const fit = (room, size, middle, past = 0) => (size <= room ? (room - size) / 2 : Math.min(past, Math.max(room - size, room / 2 - middle)));
  $(".take-zoom", loop).style.transform = `translate(${fit(wide, take.columns * COLUMN * near, column * COLUMN * near, 360).toFixed(1)}px, ${fit(high, take.rows * ROW * near, row * ROW * near).toFixed(1)}px) scale(${near.toFixed(4)})`;
  // The pointer is on the frames the recording had it on, and glides from each rest to the next.
  const pointer = $(".term-pointer", loop), here = rests.findLastIndex((rest) => rest.at <= d);
  pointer.style.opacity = frame.p ? 1 : 0;
  if (here < 0) return;
  const start = rests[here - 1]?.p ?? rests[here].p, g = ease(span(d, rests[here].at, rests[here].at + 0.35));
  pointer.style.setProperty("--x", lerp(start[0], rests[here].p[0], g) - 2);
  pointer.style.setProperty("--y", lerp(start[1], rests[here].p[1], g));
}

// ── What and where, bars 37 to 40: what the model wrote, and on the next bar the drawing the engine made of it. ──
const source = demo.source.trimEnd().split("\n").filter((line) => !line.trim().startsWith("%%") && !/^(---|title:)/.test(line));
const where = scene("where", `
  <p class="claim serif">The model says what.<br>The engine decides where.<small>Reasoning is left to the model. Everything deterministic is code.</small></p>
  <pre class="code">${source.map((line) => `<span>${escape(line)}\n</span>`).join("")}</pre>
  <p class="aside serif">about 3 ms later</p>
  <pre class="drawing">${markup(trimmed(demo.drawings[0].rows))}</pre>`);
function whereAt(t) {
  show(where, t >= bar(37) && t < bar(40) ? 1 : 0);
  // What the model wrote is there on the cut; where it goes arrives on the next bar.
  const u = span(t, bar(38), bar(38.1));
  const aside = $(".aside", where);
  show(aside, u);
  aside.style.transform = `translateY(${lerp(14, 0, settle(span(t, bar(38), bar(38.3))))}px)`;
  const drawing = $(".drawing", where);
  show(drawing, u);
  drawing.style.transform = `translateY(${lerp(22, 0, settle(span(t, bar(38), bar(38.3))))}px)`;
}

// ── A history, bars 40 to 44: the session's four versions, a box every two beats, and the branch. Once it is
// whole, what happens to it in a compaction is said under the claim. ──
const first = demo.drawings[0].label, name = first.split("@")[0];
const VERSIONS = [[300, 640, "Claude"], [720, 520, "you"], [1140, 520, "Claude"], [720, 790, "Claude, from @1"]];
const BRANCHES = [["M300 640H510V520H642", "658,520 642,511 642,529"], ["M720 520H1062", "1078,520 1062,511 1062,529"], ["M510 640V790H642", "658,790 642,781 642,799"]];
const tail = (label) => faded(label).split("</span>").slice(name.length).join("</span>");
const versions = scene("versions", `
  <p class="claim serif">A graph has a history.<small>Your edits and the model's, in one history. <span>It survives a compaction.</span></small></p>
  <p class="graph-name">${faded(first).split("</span>").slice(0, name.length).join("</span>")}</span></p>
  <svg class="wires" viewBox="0 0 1440 1080">${BRANCHES.map(([d, head]) => `<path pathLength="1" d="${d}"/><polygon points="${head}"/>`).join("")}</svg>
  ${VERSIONS.map(([x, y, by], i) => `<span class="ver" style="left:${x}px;top:${y}px">${tail(`${name}@${i + 1}`)}</span><span class="by serif" style="left:${x}px;top:${y + 54}px">${by}</span>`).join("")}`);
function versionsAt(t) {
  show(versions, t >= bar(40) && t < bar(44) ? 1 : 0);
  const kept = $("small span", versions);
  kept.style.opacity = span(t, bar(42.5), bar(42.7));
  kept.style.transform = `translateY(${lerp(10, 0, settle(span(t, bar(42.5), bar(42.8))))}px)`;
  const born = [40.5, 41, 41.5, 42].map(bar);
  versions.querySelectorAll(".ver").forEach((box, i) => {
    const u = span(t, born[i], born[i] + 0.18);
    show(box, u);
    show(box.nextElementSibling, span(t, born[i] + 0.1, born[i] + 0.25));
    box.style.transform = `translate(-50%, -50%) scale(${lerp(0.94, 1, settle(u))})`;
  });
  versions.querySelectorAll(".wires path").forEach((path, i) => {
    const drawn = ease(span(t, born[i + 1] - 0.2, born[i + 1]));
    path.style.strokeDashoffset = 1 - drawn;
    path.style.opacity = drawn > 0 ? 1 : 0;
    path.nextElementSibling.style.opacity = span(drawn, 0.9, 1);
  });
}

// ── A model check, bars 44 to 50: what /statechart (pstack) charted of ligament's own canvas messages, checked with
// the canvas's guard against repeats taken out, as the engine draws it (art/checked.mmd). It is seen whole, and
// then the view goes down the path to the bug a state at a time, a beat to move and a beat to rest, and ends on the
// state that breaks the rule. It is whole for nearly two bars and the bug is held for nearly two. The last line is said three bars before the
// cut, so there is time to read it. ──
const chartRows = trimmed(demo.checked.rows);
// A filled box seen close to: each run of one ground is one piece, spread a little past its own edge, since letters
// enlarged by a part of a pixel leave a hair of the pane showing between two pieces and between two rows.
const filled = (rows) => rows.map((row) => {
  const runs = [];
  for (const [text, fg, bg] of row) {
    const ground = bg && bg !== "#121212" ? bg : "";
    if (runs.at(-1)?.ground !== ground) runs.push({ ground, html: "" });
    runs.at(-1).html += fg ? `<span style="color:${fg}">${escape(text)}</span>` : escape(text);
  }
  return runs.map(({ ground, html }) => (ground ? `<span style="background:${ground};box-shadow:0 0 0 0.6px ${ground}">${html}</span>` : html)).join("");
}).join("\n");
const checked = scene("checked", `
  <p class="claim serif">Formal verification, drawn.<small>Supports pstack's /statechart for TLA+, highlighting the state that fails and the steps that lead to it. <span>ligament's own canvas is checked this way.</span></small></p>
  <div class="chart"><pre class="chart-zoom">${filled(chartRows)}</pre></div>
  <div class="beats3 serif"><span>Every state.</span><span>The path to a bug.</span><span>The bug.</span></div>`);
// Where the view is: [the bar it starts moving, the bar it is there by, how close, the column and row it is on].
const PATH = [[44, 44, 0.63, 62, 26], [45.75, 46.25, 1.9, 86, 13], [46.5, 46.75, 1.9, 86, 21], [47, 47.25, 1.9, 86, 30], [47.5, 47.75, 1.9, 86, 39], [48, 48.25, 1.9, 82, 45]];
function checkedAt(t) {
  show(checked, t >= bar(44) && t < bar(50) ? 1 : 0);
  if (t < bar(44) || t >= bar(50)) return;
  // What the view is on is said under it, in three, as the session's three steps were.
  const beat = t < bar(45.75) ? 0 : t < bar(48) ? 1 : 2;
  [...$(".beats3", checked).children].forEach((line, i) => (line.style.opacity = i === beat ? 1 : 0.26));
  const kept = $("small span", checked);
  kept.style.opacity = span(t, bar(47), bar(47.2));
  kept.style.transform = `translateY(${lerp(10, 0, settle(span(t, bar(47), bar(47.3))))}px)`;
  const now = PATH.findLastIndex(([leaves]) => t >= bar(leaves)), [leaves, there, ...at] = PATH[Math.max(0, now)], was = PATH[Math.max(0, now - 1)].slice(2);
  const u = there > leaves ? ease(span(t, bar(leaves), bar(there))) : 1;
  const [near, column, row] = at.map((value, n) => lerp(was[n], value, u));
  const room = $(".chart", checked);
  $(".chart-zoom", checked).style.transform = `translate(${(room.clientWidth / 2 - column * COLUMN * near).toFixed(1)}px, ${(room.clientHeight / 2 - (row + 0.5) * ROW * near).toFixed(1)}px) scale(${near.toFixed(4)})`;
}

// ── The end, from the second beat of bar 52, over the track's own close: the mark ties itself. ──
const end = scene("end", `<div>${MARK}<b class="serif">ligament</b><p class="serif">an open-source Claude Code mod</p><p class="where site">ligament.furkankly.dev</p><p class="where">github.com/furkankly/ligament · MIT licensed</p><p class="where">by Furkan Kalaycioglu, furkankly.dev</p></div>`);
function endAt(t) {
  // The card stays to the last frame, which is what a player shows once the film has stopped: the addresses are
  // still there to be read and typed.
  show(end, t >= bar(52.25) ? 1 : 0);
  const pop = (el, from) => {
    const u = span(t, from, from + 0.3);
    el.style.opacity = u;
    el.style.transformBox = "fill-box";
    el.style.transformOrigin = "center";
    el.style.transform = `scale(${lerp(0.6, 1, settle(u))})`;
  };
  pop($(".m-a", end), bar(52.25));
  pop($(".m-b", end), bar(52.5));
  $(".m-tie", end).style.strokeDashoffset = 1 - ease(span(t, bar(52.75), bar(53.1)));
  $(".m-tie", end).style.opacity = t > bar(52.75) ? 1 : 0;
  const rise = (el, from) => {
    el.style.opacity = span(t, from, from + 0.3);
    el.style.transform = `translateY(${lerp(16, 0, settle(span(t, from, from + 0.6)))}px)`;
  };
  rise($("b", end), bar(53));
  rise($("p.serif", end), bar(53.25));
  end.querySelectorAll(".where").forEach((line, i) => rise(line, bar(53.5 + i * 0.125)));
}

stage.insertAdjacentHTML("beforeend", `<div class="shade"></div>${GRAIN}`);
const scenes = [linesAt, proseAt, plateAt, loopAt, whereAt, versionsAt, checkedAt, endAt];
window.seek = (t) => scenes.forEach((at) => at(t));
window.film = { duration: DURATION, music: MUSIC, bar: BAR, width: 1440, height: 1080 };
document.fonts.ready.then(() => {
  // Where each thing sits in the paragraph, before anything has moved.
  const middle = (el) => { const box = el.getBoundingClientRect(); return [box.left + box.width / 2, box.top + box.height / 2]; };
  homes = [...prose.querySelectorAll(".w.n:not(.g)")].map(middle);
  said = [...prose.querySelectorAll(".w.g")].map(middle);
  window.seek(Number(new URLSearchParams(location.search).get("t") ?? 0));
  window.ready = true;
});
