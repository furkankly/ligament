// The plates: a knee engraved as in an old anatomy atlas, on bone paper. A ligament ties bone to bone, so the joint is
// the picture of the name. Everything is seeded, so a plate comes out the same every time. render.mjs turns these
// into images, because the page stays flat and the texture is baked in.
export const mulberry = (seed) => () => { seed |= 0; seed = (seed + 0x6d2b79f5) | 0; let t = Math.imul(seed ^ (seed >>> 15), 1 | seed); t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t; return ((t ^ (t >>> 14)) >>> 0) / 4294967296; };
export const f = (n) => n.toFixed(1);
export const clamp = (v, lo = 0, hi = 1) => Math.max(lo, Math.min(hi, v));
export const smooth = (a, b, v) => { const t = clamp((v - a) / (b - a)); return t * t * (3 - 2 * t); };

// Sepia for the plate's line, and sanguine, the red chalk of anatomical drawing, for what ties the bones.
export const INK = "#2a1c12";
export const SANGUINE = "#9c3f25";
export const SANGUINE_DEEP = "#5e2414";
export const BONE = "#f3ead6";
export const PAPER = "#e5dac1";

// The engraver's hand: a slight wander in every line, and ink that did not take everywhere.
const DEFS = `
  <filter id="engrave" x="-3%" y="-3%" width="106%" height="106%" color-interpolation-filters="sRGB">
    <feTurbulence type="fractalNoise" baseFrequency="0.035" numOctaves="2" seed="4" result="wob"/>
    <feDisplacementMap in="SourceGraphic" in2="wob" scale="3.2" xChannelSelector="R" yChannelSelector="G" result="wobbled"/>
    <feTurbulence type="fractalNoise" baseFrequency="0.9" numOctaves="2" seed="9" result="grain"/>
    <feColorMatrix in="grain" type="matrix" values="0 0 0 0 0  0 0 0 0 0  0 0 0 0 0  7 0 0 0 -1.7" result="flecks"/>
    <feComposite in="wobbled" in2="flecks" operator="in" result="printed"/>
    <feGaussianBlur in="printed" stdDeviation="0.3"/>
  </filter>
  <filter id="wash" x="-10%" y="-10%" width="120%" height="120%" color-interpolation-filters="sRGB">
    <feTurbulence type="fractalNoise" baseFrequency="0.02" numOctaves="3" seed="21" result="soft"/>
    <feDisplacementMap in="SourceGraphic" in2="soft" scale="7" xChannelSelector="G" yChannelSelector="R" result="moved"/>
    <feGaussianBlur in="moved" stdDeviation="2.4"/>
  </filter>`;

// A sheet of bone paper with a deckle edge: mottled, fibrous, foxed, darker toward the edge.
function sheet(w, h, seed, inset = 26) {
  const rand = mulberry(seed);
  let specks = "";
  for (let i = 0; i < (w * h) / 5200; i++) { const big = rand() < 0.06; const r = big ? 1.3 + rand() * 1.8 : 0.4 + rand() * 0.9; specks += `<circle cx="${f(inset + rand() * (w - inset * 2))}" cy="${f(inset + rand() * (h - inset * 2))}" r="${r.toFixed(2)}" fill="#7a4f2a" opacity="${(0.1 + rand() * (big ? 0.2 : 0.32)).toFixed(2)}"/>`; }
  const box = `x="${inset}" y="${inset}" width="${w - inset * 2}" height="${h - inset * 2}"`;
  return `<defs>
    <filter id="deckle" x="-5%" y="-5%" width="110%" height="110%"><feTurbulence type="fractalNoise" baseFrequency="0.011" numOctaves="2" seed="${seed}" result="slow"/><feDisplacementMap in="SourceGraphic" in2="slow" scale="16" xChannelSelector="R" yChannelSelector="G" result="a"/><feTurbulence type="fractalNoise" baseFrequency="0.22" numOctaves="3" seed="${seed + 1}" result="fast"/><feDisplacementMap in="a" in2="fast" scale="4" xChannelSelector="G" yChannelSelector="R"/></filter>
    <filter id="grain" x="0" y="0" width="100%" height="100%"><feTurbulence type="fractalNoise" baseFrequency="0.85" numOctaves="3" seed="3"/><feColorMatrix type="matrix" values="0 0 0 0 0.42  0 0 0 0 0.34  0 0 0 0 0.24  0.5 0 0 0 -0.14"/></filter>
    <filter id="mottle" x="0" y="0" width="100%" height="100%"><feTurbulence type="fractalNoise" baseFrequency="0.0065" numOctaves="4" seed="${seed + 2}"/><feColorMatrix type="matrix" values="0 0 0 0 0.6  0 0 0 0 0.46  0 0 0 0 0.3  0.7 0 0 0 -0.3"/></filter>
    <filter id="fibres" x="0" y="0" width="100%" height="100%"><feTurbulence type="fractalNoise" baseFrequency="0.09 0.5" numOctaves="2" seed="8"/><feColorMatrix type="matrix" values="0 0 0 0 0.45  0 0 0 0 0.37  0 0 0 0 0.27  0.2 0 0 0 -0.06"/></filter>
    <radialGradient id="edge" cx="50%" cy="50%" r="72%"><stop offset="60%" stop-color="#7a5a35" stop-opacity="0"/><stop offset="100%" stop-color="#7a5a35" stop-opacity="0.5"/></radialGradient>
    <clipPath id="sheet"><rect ${box}/></clipPath>
  </defs>
  <g filter="url(#deckle)"><g clip-path="url(#sheet)"><rect ${box} fill="${PAPER}"/><rect ${box} filter="url(#mottle)"/><rect ${box} filter="url(#fibres)"/><rect ${box} filter="url(#grain)"/><rect ${box} fill="url(#edge)"/>${specks}</g></g>`;
}

// A bone is its outline and a profile, [y, left, right] down its length, which the shading reads to know how far
// across the bone a point is. Light comes from the upper left, so the right of every bone is in shadow.
export const across = (profile, x, y) => {
  let i = 0;
  while (i < profile.length - 2 && y > profile[i + 1][0]) i++;
  const [y0, l0, r0] = profile[i], [y1, l1, r1] = profile[i + 1], t = clamp((y - y0) / (y1 - y0));
  const l = l0 + (l1 - l0) * t, r = r0 + (r1 - r0) * t;
  return ((x - l) / (r - l)) * 2 - 1;
};
export const round = (n) => smooth(0, 1, n) * 0.9 + smooth(-0.45, -1, n) * 0.5;

// Lines whose weight follows the shade under them, as a burin's does: each is cut into short runs, a run takes one
// of a few weights, and where the bone is lit there is no line at all.
export function shaded(lines, shade, color = INK, weights = [0.8, 1.2, 1.7, 2.3]) {
  const paths = weights.map(() => "");
  for (const points of lines) {
    let open = -1;
    for (let i = 0; i < points.length; i++) {
      const [x, y] = points[i], s = shade(x, y), level = s < 0.12 ? -1 : Math.min(weights.length - 1, Math.floor(((s - 0.12) / 0.88) * weights.length));
      if (level !== open) { if (level >= 0 && i > 0 && open >= 0) paths[level] += `M${f(points[i - 1][0])} ${f(points[i - 1][1])}L${f(x)} ${f(y)}`; else if (level >= 0) paths[level] += `M${f(x)} ${f(y)}`; open = level; }
      else if (level >= 0) paths[level] += `L${f(x)} ${f(y)}`;
    }
  }
  return paths.map((d, i) => (d ? `<path d="${d}" fill="none" stroke="${color}" stroke-width="${weights[i]}" stroke-linecap="round"/>` : "")).join("");
}

// Rings around a bone, sagging in the middle, the way a cylinder seen from a little above is hatched.
export function rings(rand, profile, gap, sag) {
  const lines = [], top = profile[0][0], bottom = profile[profile.length - 1][0];
  for (let y = top - sag; y < bottom; y += gap * (0.86 + rand() * 0.28)) {
    const points = [];
    for (let n = -1; n <= 1.001; n += 0.04) {
      const yy = y + sag * (1 - n * n);
      let i = 0;
      while (i < profile.length - 2 && yy > profile[i + 1][0]) i++;
      const [y0, l0, r0] = profile[i], [y1, l1, r1] = profile[i + 1], t = clamp((yy - y0) / (y1 - y0));
      const l = l0 + (l1 - l0) * t, r = r0 + (r1 - r0) * t;
      points.push([l + ((n + 1) / 2) * (r - l), yy]);
    }
    lines.push(points);
  }
  return lines;
}

// Straight hatching at an angle across a box, for the deepest shadow.
export function cross(rand, [x0, y0, x1, y1], gap, angle) {
  const lines = [], dx = Math.cos(angle), dy = Math.sin(angle), reach = Math.hypot(x1 - x0, y1 - y0);
  for (let d = -reach; d < reach; d += gap * (0.85 + rand() * 0.3)) {
    const points = [];
    const ox = (x0 + x1) / 2 - dy * d, oy = (y0 + y1) / 2 + dx * d;
    for (let t = -reach / 2; t <= reach / 2; t += 5) points.push([ox + dx * t, oy + dy * t]);
    lines.push(points);
  }
  return lines;
}

let clips = 0;
function bone(rand, { d, profile, box, sag = 16, gap = 7, extra = () => 0 }) {
  const id = `bone-${clips++}`;
  const shade = (x, y) => clamp(round(across(profile, x, y)) + extra(x, y));
  return `<clipPath id="${id}"><path d="${d}"/></clipPath>
    <path d="${d}" fill="${BONE}"/>
    <g clip-path="url(#${id})">
      ${shaded(rings(rand, profile, gap, sag), shade)}
      ${shaded(cross(rand, box, 8, 0.95), (x, y) => clamp((shade(x, y) - 0.5) * 1.6), INK, [0.7, 1, 1.4])}
    </g>
    <path d="${d}" fill="none" stroke="${INK}" stroke-width="3" stroke-linejoin="round"/>`;
}

// What ties bone to bone: a band of fibres from one point to another, tinted sanguine.
function band(rand, [p0, c1, c2, p3], w0, w1, { fibres = 7, tint = SANGUINE, deep = SANGUINE_DEEP } = {}) {
  const points = [];
  for (let i = 0; i <= 40; i++) { const t = i / 40, u = 1 - t; points.push([u * u * u * p0[0] + 3 * u * u * t * c1[0] + 3 * u * t * t * c2[0] + t * t * t * p3[0], u * u * u * p0[1] + 3 * u * u * t * c1[1] + 3 * u * t * t * c2[1] + t * t * t * p3[1]]); }
  const at = (i, offset) => {
    const [x, y] = points[i], [ax, ay] = points[Math.max(i - 1, 0)], [bx, by] = points[Math.min(i + 1, 40)];
    const len = Math.hypot(bx - ax, by - ay) || 1, w = w0 + (w1 - w0) * (i / 40);
    // A band waists a little between its two ends.
    // It also rounds off at each end, where it takes hold of the bone.
    const foot = Math.pow(Math.sin(Math.PI * clamp(Math.min(i, 40 - i) / 5, 0.12, 0.5)), 0.6);
    const waist = (1 - 0.14 * Math.sin((Math.PI * i) / 40)) * foot;
    return [x - ((by - ay) / len) * w * waist * offset, y + ((bx - ax) / len) * w * waist * offset];
  };
  const edge = (offset) => points.map((_, i) => at(i, offset));
  const left = edge(-0.5), right = edge(0.5).reverse();
  const outline = `M${[...left, ...right].map(([x, y]) => `${f(x)} ${f(y)}`).join("L")}Z`;
  let lines = "";
  for (let n = 1; n < fibres; n++) {
    const offset = n / fibres - 0.5 + (rand() - 0.5) * 0.05, from = 1 + Math.floor(rand() * 4), to = 39 - Math.floor(rand() * 4);
    lines += `<path d="M${edge(offset).slice(from, to + 1).map(([x, y]) => `${f(x)} ${f(y)}`).join("L")}" fill="none" stroke="${deep}" stroke-width="${(0.8 + rand() * 0.8).toFixed(2)}" opacity="${(0.55 + rand() * 0.4).toFixed(2)}"/>`;
  }
  return { tint: `<path d="${outline}" fill="${tint}"/>`, line: `<path d="${outline}" fill="${PAPER}" opacity="0.86"/>${lines}<path d="${outline}" fill="none" stroke="${deep}" stroke-width="2.2" stroke-linejoin="round"/>` };
}

const FEMUR = {
  d: "M438 150 C440 268 432 352 400 424 C372 476 300 488 302 545 C304 600 360 624 420 614 C452 608 468 586 474 558 C480 530 520 530 526 558 C532 586 548 608 580 614 C640 624 696 600 698 545 C700 488 628 476 600 424 C568 352 560 268 562 150 Z",
  profile: [[150, 438, 562], [380, 425, 575], [450, 385, 615], [520, 302, 698], [625, 318, 682]],
  box: [300, 150, 700, 625],
  // The underside of each condyle turns away from the light.
  extra: (x, y) => smooth(560, 618, y) * 0.5 + smooth(60, 0, Math.abs(x - 500)) * smooth(520, 560, y) * 0.5,
};
const TIBIA = {
  d: "M312 668 C330 650 420 654 470 650 L486 630 L500 646 L514 630 L530 650 C580 654 670 650 688 668 C700 700 680 742 640 772 C600 812 575 880 568 960 C562 1040 560 1090 558 1150 L442 1150 C440 1090 438 1040 432 960 C425 880 400 812 360 772 C320 742 300 700 312 668 Z",
  profile: [[630, 312, 688], [700, 304, 696], [772, 360, 640], [880, 414, 586], [960, 432, 568], [1150, 442, 558]],
  box: [300, 630, 700, 1150],
  sag: 14,
  // The plateau's lip catches light; under it the bone falls into shadow.
  extra: (x, y) => smooth(668, 720, y) * smooth(790, 720, y) * 0.3,
};
const FIBULA = {
  d: "M690 716 C712 700 744 712 746 742 C748 772 730 792 726 832 C720 920 718 1040 716 1150 L676 1150 C678 1040 684 920 688 832 C690 802 676 782 676 754 C676 736 680 722 690 716 Z",
  profile: [[705, 678, 746], [790, 678, 730], [1150, 676, 716]],
  box: [670, 700, 750, 1150],
  sag: 6,
  gap: 6.5,
};
const PATELLA = {
  d: "M500 962 C522 962 540 984 556 1012 C574 1044 572 1078 544 1094 C518 1106 482 1106 456 1094 C428 1078 426 1044 444 1012 C460 984 478 962 500 962 Z",
  profile: [[962, 480, 520], [1010, 446, 554], [1060, 430, 570], [1104, 462, 538]],
  box: [430, 965, 570, 1100],
  sag: 12,
  gap: 6,
};

// A letter in the margin and a fine line from it to the part it names.
const leader = (letter, [lx, ly], [tx, ty]) => {
  const side = lx < tx ? 1 : -1;
  return `<path d="M${lx + side * 22} ${ly - 9} L${tx} ${ty}" fill="none" stroke="${INK}" stroke-width="1.3"/><text x="${lx}" y="${ly}" text-anchor="middle" font-size="31" font-style="italic">${letter}</text>`;
};

// Tab. I: the right knee from the front, its patella turned down on the ligament that holds it.
export function knee(serifUrl) {
  clips = 0;
  const rand = mulberry(11);
  const w = 1000, h = 1300;
  const cruciateA = band(rand, [[524, 540], [520, 580], [492, 610], [486, 652]], 22, 20, { fibres: 5 });
  const cruciateB = band(rand, [[478, 540], [482, 580], [512, 612], [518, 652]], 20, 22, { fibres: 5 });
  const medial = band(rand, [[326, 498], [306, 600], [322, 700], [358, 800]], 44, 34, { fibres: 9 });
  const lateral = band(rand, [[682, 506], [704, 580], [712, 650], [712, 724]], 20, 22, { fibres: 5 });
  const patellar = band(rand, [[500, 790], [504, 850], [496, 910], [500, 978]], 56, 64, { fibres: 11 });
  const meniscus = (x0, x1) => `<path d="M${x0} 648 C${x0 + (x1 - x0) * 0.3} 622 ${x0 + (x1 - x0) * 0.7} 622 ${x1} 648 C${x0 + (x1 - x0) * 0.7} 656 ${x0 + (x1 - x0) * 0.3} 658 ${x0} 648Z" fill="${BONE}" stroke="${INK}" stroke-width="2.2"/>`;
  // The dark of the joint behind everything, cut close.
  const depth = shaded(cross(rand, [330, 560, 670, 670], 5, 0.5).concat(cross(rand, [330, 560, 670, 670], 5, -0.6)), () => 0.7, INK, [0.8, 1.1, 1.5]);
  // The top of the femur is sawn through, as a plate shows a bone that goes on past it.
  const sawn = `<path d="M438 150 C458 140 478 158 500 148 C522 138 542 158 562 150" fill="none" stroke="${INK}" stroke-width="2.2"/><path d="M450 160 C470 152 486 168 506 160 C526 152 540 166 552 162" fill="none" stroke="${INK}" stroke-width="1.2" opacity="0.7"/>`;
  const tints = [cruciateA, cruciateB, medial, lateral, patellar].map((b) => b.tint).join("");
  return `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 ${w} ${h}" width="${w * 1.4}" height="${h * 1.4}"><defs>
    <style>@font-face { font-family: "Plate"; src: url("${serifUrl}") format("woff2"); font-weight: 400 900; font-style: italic; } text { font-family: "Plate", serif; fill: ${INK}; }</style>
    ${DEFS}<clipPath id="joint"><ellipse cx="500" cy="622" rx="164" ry="46"/><rect x="470" y="540" width="60" height="90"/></clipPath></defs>
  ${sheet(w, h, 31)}
  <rect x="112" y="104" width="776" height="1076" fill="none" stroke="#6b5234" stroke-width="1.6" opacity="0.5"/>
  <rect x="115" y="107" width="770" height="1070" fill="none" stroke="#fff8e6" stroke-width="1.4" opacity="0.5"/>
  <g filter="url(#wash)" opacity="0.72" style="mix-blend-mode:multiply">${tints}</g>
  <g filter="url(#engrave)">
    <g clip-path="url(#joint)">${depth}</g>
    ${cruciateB.line}${cruciateA.line}
    ${bone(rand, FIBULA)}
    ${bone(rand, TIBIA)}
    ${meniscus(322, 472)}${meniscus(528, 678)}
    ${bone(rand, FEMUR)}${sawn}
    <path d="M500 742 C524 742 536 772 532 800 C528 826 472 826 468 800 C464 772 476 742 500 742" fill="none" stroke="${INK}" stroke-width="1.6" opacity="0.8"/>
    ${medial.line}${lateral.line}${patellar.line}
    ${bone(rand, PATELLA)}
    <path d="M500 984 C496 1020 498 1060 502 1092" fill="none" stroke="${INK}" stroke-width="1.4" opacity="0.6"/>
    ${leader("a", [196, 300], [444, 286])}
    ${leader("b", [196, 930], [440, 912])}
    ${leader("c", [806, 960], [712, 944])}
    ${leader("d", [806, 1060], [556, 1040])}
    ${leader("e", [806, 610], [514, 598])}
    ${leader("f", [196, 650], [314, 640])}
    <text x="872" y="92" text-anchor="end" font-size="27" letter-spacing="1.5">Tab. I.</text>
    <text x="500" y="1218" text-anchor="middle" font-size="30">Articulatio genus: the knee, from the front.</text>
    <text x="500" y="1252" text-anchor="middle" font-size="22" opacity="0.85" xml:space="preserve">a. femur    b. tibia    c. fibula    d. patella    e. ligg. cruciata    f. lig. collaterale</text>
  </g>
  </svg>`;
}

/** The knee again, taken apart: the same drawing as six sheets, back to front, for a camera that moves round it. */
export function kneeLayers(serifUrl) {
  clips = 0;
  const rand = mulberry(11);
  const w = 1000, h = 1300;
  // Drawn in the order knee() draws them, so every line falls where it does on the plate.
  const cruciateA = band(rand, [[524, 540], [520, 580], [492, 610], [486, 652]], 22, 20, { fibres: 5 });
  const cruciateB = band(rand, [[478, 540], [482, 580], [512, 612], [518, 652]], 20, 22, { fibres: 5 });
  const medial = band(rand, [[326, 498], [306, 600], [322, 700], [358, 800]], 44, 34, { fibres: 9 });
  const lateral = band(rand, [[682, 506], [704, 580], [712, 650], [712, 724]], 20, 22, { fibres: 5 });
  const patellar = band(rand, [[500, 790], [504, 850], [496, 910], [500, 978]], 56, 64, { fibres: 11 });
  const meniscus = (x0, x1) => `<path d="M${x0} 648 C${x0 + (x1 - x0) * 0.3} 622 ${x0 + (x1 - x0) * 0.7} 622 ${x1} 648 C${x0 + (x1 - x0) * 0.7} 656 ${x0 + (x1 - x0) * 0.3} 658 ${x0} 648Z" fill="${BONE}" stroke="${INK}" stroke-width="2.2"/>`;
  const depth = shaded(cross(rand, [330, 560, 670, 670], 5, 0.5).concat(cross(rand, [330, 560, 670, 670], 5, -0.6)), () => 0.7, INK, [0.8, 1.1, 1.5]);
  const sawn = `<path d="M438 150 C458 140 478 158 500 148 C522 138 542 158 562 150" fill="none" stroke="${INK}" stroke-width="2.2"/><path d="M450 160 C470 152 486 168 506 160 C526 152 540 166 552 162" fill="none" stroke="${INK}" stroke-width="1.2" opacity="0.7"/>`;
  const fibula = bone(rand, FIBULA), tibia = bone(rand, TIBIA), femur = bone(rand, FEMUR), patella = bone(rand, PATELLA);
  const wrap = (inner) => `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 ${w} ${h}" width="${w * 1.4}" height="${h * 1.4}"><defs>
    <style>@font-face { font-family: "Plate"; src: url("${serifUrl}") format("woff2"); font-weight: 400 900; font-style: italic; } text { font-family: "Plate", serif; fill: ${INK}; }</style>
    ${DEFS}<clipPath id="joint"><ellipse cx="500" cy="622" rx="164" ry="46"/><rect x="470" y="540" width="60" height="90"/></clipPath></defs>${inner}</svg>`;
  const washed = (...bands) => `<g filter="url(#wash)" opacity="0.72">${bands.map((b) => b.tint).join("")}</g>`;
  const cut = (inner) => `<g filter="url(#engrave)">${inner}</g>`;
  return {
    sheet: wrap(`${sheet(w, h, 31)}
      <rect x="112" y="104" width="776" height="1076" fill="none" stroke="#6b5234" stroke-width="1.6" opacity="0.5"/>
      <rect x="115" y="107" width="770" height="1070" fill="none" stroke="#fff8e6" stroke-width="1.4" opacity="0.5"/>
      ${cut(`<text x="872" y="92" text-anchor="end" font-size="27" letter-spacing="1.5">Tab. I.</text>
        <text x="500" y="1218" text-anchor="middle" font-size="30">Articulatio genus: the knee, from the front.</text>
        <text x="500" y="1252" text-anchor="middle" font-size="22" opacity="0.85" xml:space="preserve">a. femur    b. tibia    c. fibula    d. patella    e. ligg. cruciata    f. lig. collaterale</text>`)}`),
    deep: wrap(`<g clip-path="url(#joint)"><rect x="330" y="540" width="340" height="130" fill="${PAPER}"/></g>${washed(cruciateA, cruciateB)}${cut(`<g clip-path="url(#joint)">${depth}</g>${cruciateB.line}${cruciateA.line}`)}`),
    // The joint with nothing in it yet, for a film that grows the ligaments itself.
    pit: wrap(`<g clip-path="url(#joint)"><rect x="330" y="540" width="340" height="130" fill="${PAPER}"/></g>${cut(`<g clip-path="url(#joint)">${depth}</g>`)}`),
    shin: wrap(cut(`${fibula}${tibia}${meniscus(322, 472)}${meniscus(528, 678)}<path d="M500 742 C524 742 536 772 532 800 C528 826 472 826 468 800 C464 772 476 742 500 742" fill="none" stroke="${INK}" stroke-width="1.6" opacity="0.8"/>`)),
    thigh: wrap(cut(`${femur}${sawn}`)),
    bands: wrap(`${washed(medial, lateral, patellar)}${cut(`${medial.line}${lateral.line}${patellar.line}`)}`),
    cap: wrap(cut(`${patella}<path d="M500 984 C496 1020 498 1060 502 1092" fill="none" stroke="${INK}" stroke-width="1.4" opacity="0.6"/>`)),
  };
}

// A closed, smooth outline through a profile: down its left side and back up its right.
export function outline(profile) {
  const points = [...profile.map(([y, l]) => [l, y]), ...profile.map(([y, , r]) => [r, y]).reverse()];
  const n = points.length, at = (i) => points[((i % n) + n) % n];
  let d = `M${f(at(0)[0])} ${f(at(0)[1])}`;
  for (let i = 0; i < n; i++) {
    const [p0, p1, p2, p3] = [at(i - 1), at(i), at(i + 1), at(i + 2)];
    d += `C${f(p1[0] + (p2[0] - p0[0]) / 6)} ${f(p1[1] + (p2[1] - p0[1]) / 6)} ${f(p2[0] - (p3[0] - p1[0]) / 6)} ${f(p2[1] - (p3[1] - p1[1]) / 6)} ${f(p2[0])} ${f(p2[1])}`;
  }
  return `${d}Z`;
}

// Tab. II: any two bones and what ties them, which is all a graph is.
export function tie(serifUrl) {
  clips = 0;
  const rand = mulberry(23);
  const w = 1400, h = 560;
  // A finger bone, its knuckle at the top; the second is the same bone met end to end.
  const head = [[0, -30, 30], [12, -56, 56], [44, -64, 64], [84, -52, 52], [150, -36, 36], [300, -38, 38], [372, -56, 56], [416, -62, 62], [430, -38, 38]];
  const foot = head.map(([y, l, r]) => [430 - y, l, r]).reverse();
  const each = (profile) => bone(rand, { d: outline(profile), profile, box: [-70, 0, 70, 430], sag: 10, gap: 6.5, extra: (x, y) => smooth(60, 0, Math.min(y, 430 - y)) * 0.25 });
  const across = band(rand, [[560, 280], [650, 268], [760, 292], [850, 280]], 74, 74, { fibres: 13 });
  const note = (x, y, text) => `<text x="${x}" y="${y}" text-anchor="middle" font-size="25">${text}</text>`;
  return `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 ${w} ${h}" width="${w}" height="${h}"><defs>
    <style>@font-face { font-family: "Plate"; src: url("${serifUrl}") format("woff2"); font-weight: 400 900; font-style: italic; } text { font-family: "Plate", serif; font-style: italic; fill: ${INK}; }</style>
    ${DEFS}</defs>
  ${sheet(w, h, 47)}
  <rect x="88" y="78" width="1224" height="372" fill="none" stroke="#6b5234" stroke-width="1.6" opacity="0.5"/>
  <rect x="91" y="81" width="1218" height="366" fill="none" stroke="#fff8e6" stroke-width="1.4" opacity="0.5"/>
  <g transform="translate(700 262) scale(1.22) translate(-705 -280)">
    <g filter="url(#wash)" opacity="0.72" style="mix-blend-mode:multiply">${across.tint}</g>
    <g filter="url(#engrave)">
      <g transform="translate(690 280) rotate(90)">${each(head)}</g>
      <g transform="translate(1150 280) rotate(90)">${each(foot)}</g>
      ${across.line}
      <path d="M440 356 L440 388 M970 356 L970 388 M705 330 L705 388" fill="none" stroke="${INK}" stroke-width="1.2"/>
      ${note(440, 414, "a node")}${note(970, 414, "a node")}${note(705, 414, "an edge")}
    </g>
  </g>
  <g filter="url(#engrave)">
    <text x="1296" y="64" text-anchor="end" font-size="24" letter-spacing="1.5">Tab. II.</text>
    <text x="700" y="496" text-anchor="middle" font-size="27">Ligamentum, from ligare, to tie.</text>
  </g>
  </svg>`;
}

/** A leaf with nothing on it but its rule: the paper the film sets its lines on. */
// The pieces the site's ground is made of: a long bone and a ligament, each alone on nothing, drawn as the
// plates draw them so that what moves behind a page is the same hand as what stands on it. A seed gives each
// bone its own hatching, and a build its own proportions: how thick its shaft is and how heavy its ends.
export function loneBone(seed, { waist = 37, knob = 60 } = {}) {
  clips = 0;
  const rand = mulberry(seed);
  const profile = [[0, -knob * 0.5, knob * 0.5], [12, -knob * 0.92, knob * 0.92], [44, -knob, knob], [84, -knob * 0.84, knob * 0.84], [150, -waist, waist], [300, -waist - 2, waist + 2], [372, -knob * 0.9, knob * 0.9], [416, -knob, knob], [430, -knob * 0.6, knob * 0.6]];
  const drawn = bone(rand, { d: outline(profile), profile, box: [-70, 0, 70, 430], sag: 10, gap: 6.5, extra: (x, y) => smooth(60, 0, Math.min(y, 430 - y)) * 0.25 });
  return `<svg xmlns="http://www.w3.org/2000/svg" viewBox="-90 -20 180 470" width="360" height="940"><defs>${DEFS}</defs><g filter="url(#engrave)">${drawn}</g></svg>`;
}

// A ligament in one of the site's two colours, as the plates tint theirs in sanguine: ember for a tie the model
// made, sky for one a person did.
export const TIES = { ember: ["#e8824a", "#8c3f18"], sky: ["#5d9fe6", "#1f4f8c"] };
export function loneBand(seed, [tint, deep] = [SANGUINE, SANGUINE_DEEP]) {
  clips = 0;
  const rand = mulberry(seed);
  const across = band(rand, [[60, 16], [52, 110], [68, 210], [60, 304]], 62, 62, { fibres: 12, tint, deep });
  return `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 120 320" width="240" height="640"><defs>${DEFS}</defs><g filter="url(#engrave)">${across.line}</g><g filter="url(#wash)" opacity="0.62" style="mix-blend-mode:multiply">${across.tint}</g></svg>`;
}

export function leaf() {
  clips = 0;
  const w = 1920, h = 1080;
  return `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 ${w} ${h}" width="${w}" height="${h}"><defs>${DEFS}</defs>
  ${sheet(w, h, 61)}
  <rect x="96" y="88" width="1728" height="904" fill="none" stroke="#6b5234" stroke-width="1.8" opacity="0.5"/>
  <rect x="99.5" y="91.5" width="1721" height="897" fill="none" stroke="#fff8e6" stroke-width="1.5" opacity="0.5"/>
  </svg>`;
}

/** The table sheet of the atlas film: one wide leaf the camera travels over, with nothing on it but its rule. */
export function table() {
  clips = 0;
  const w = 4400, h = 2100;
  return `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 ${w} ${h}" width="${w}" height="${h}">
  ${sheet(w, h, 73, 40)}
  <rect x="170" y="150" width="4060" height="1800" fill="none" stroke="#6b5234" stroke-width="2.4" opacity="0.5"/>
  <rect x="175" y="155" width="4050" height="1790" fill="none" stroke="#fff8e6" stroke-width="2" opacity="0.5"/>
  </svg>`;
}
