// Renders the plates to images in src/plate, in a real browser because they lean on SVG filters.
// Run with: node art/render.mjs (it needs Chrome). Name plates to render only those.
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { chromium } from "playwright-core";
import * as art from "./art.mjs";

const out = fileURLToPath(new URL("../src/plate/", import.meta.url));
const scratch = mkdtempSync(join(tmpdir(), "ligament-plate-"));
const font = (path) => `data:font/woff2;base64,${readFileSync(fileURLToPath(new URL(`../node_modules/${path}`, import.meta.url))).toString("base64")}`;
const serif = font("@fontsource-variable/bodoni-moda/files/bodoni-moda-latin-opsz-italic.woff2");

// Each plate: its drawing, the size it is drawn at, the width and quality it is kept at, and how many pixels to
// a unit it is drawn with when a camera will go in close on it.
const plates = {
  knee: [() => art.knee(serif), 1400, 1820, 1200, 0.84],
  tie: [() => art.tie(serif), 1400, 560, 1400, 0.84],
  leaf: [() => art.leaf(), 1920, 1080, 1920, 0.84],
  table: [() => art.table(), 4400, 2100, 4400, 0.86],
  // The pieces of the site's ground, drawn at twice the size they are kept at.
  "bone-a": [() => art.loneBone(101), 360, 940, 360, 0.88, 2],
  "bone-b": [() => art.loneBone(207, { waist: 30, knob: 52 }), 360, 940, 360, 0.88, 2],
  "bone-c": [() => art.loneBone(313, { waist: 44, knob: 64 }), 360, 940, 360, 0.88, 2],
  "band-ember": [() => art.loneBand(419, art.TIES.ember), 240, 640, 240, 0.88, 2],
  "band-sky": [() => art.loneBand(523, art.TIES.sky), 240, 640, 240, 0.88, 2],
  ...Object.fromEntries(["sheet", "deep", "pit", "shin", "thigh", "bands", "cap"].map((part) => [`knee-${part}`, [() => art.kneeLayers(serif)[part], 1400, 1820, 2400, 0.86, 2]])),
};

const only = process.argv.slice(2);
const browser = await chromium.launch({ channel: "chrome", headless: true });
for (const [name, [draw, width, height, finalWidth, quality, density = 1]] of Object.entries(plates)) {
  if (only.length && !only.includes(name)) continue;
  const page = await browser.newPage({ viewport: { width, height }, deviceScaleFactor: density });
  const file = join(scratch, `${name}.html`);
  writeFileSync(file, `<!doctype html><html><body style="margin:0;background:transparent">${draw()}</body></html>`);
  await page.goto(`file://${file}`);
  await page.evaluate(() => document.fonts.ready);
  await page.waitForTimeout(150);
  const png = await page.screenshot({ omitBackground: true });
  // Chrome encodes it too, so transparency survives and there's nothing else to install.
  const data = await page.evaluate(
    async ({ source, finalWidth, quality }) => {
      const image = new Image();
      image.src = source;
      await image.decode();
      const canvas = document.createElement("canvas");
      canvas.width = finalWidth;
      canvas.height = Math.round((image.height * finalWidth) / image.width);
      const context = canvas.getContext("2d");
      context.imageSmoothingQuality = "high";
      context.drawImage(image, 0, 0, canvas.width, canvas.height);
      return canvas.toDataURL("image/webp", quality);
    },
    { source: `data:image/png;base64,${png.toString("base64")}`, finalWidth, quality },
  );
  await page.close();
  writeFileSync(join(out, `${name}.webp`), Buffer.from(data.split(",")[1], "base64"));
  if (process.env.PLATE_PNG) writeFileSync(join(process.env.PLATE_PNG, `${name}.png`), png);
  console.log(`${name}.webp ${Math.round(Buffer.from(data.split(",")[1], "base64").length / 1024)} KB`);
}
await browser.close();
rmSync(scratch, { recursive: true });
