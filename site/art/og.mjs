// The pictures a link and a tab show for the page, photographed from the running site so they are set in its own
// type: public/og.png from art/og.html, and the tab's mark at the two sizes a phone and an old browser ask for.
// Run with: pnpm art:serve, then pnpm og (it needs Chrome).
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { chromium } from "playwright-core";

const out = (name) => fileURLToPath(new URL(`../public/${name}`, import.meta.url));
const browser = await chromium.launch({ channel: "chrome", headless: true });

const card = await browser.newPage({ viewport: { width: 1200, height: 630 } });
await card.goto("http://127.0.0.1:4338/art/og.html");
await card.evaluate(() => document.fonts.ready);
await card.waitForFunction(() => document.querySelector("img").complete);
// The element, not the window: a headless window shorter than its viewport tiles what it photographs.
await card.locator(".card").screenshot({ path: out("og.png") });

// The mark, with the room around it a home screen wants, on the page's ground.
const mark = readFileSync(out("favicon.svg"), "utf8");
for (const [name, size, inset] of [["favicon-96.png", 96, 0], ["apple-touch-icon.png", 180, 18]]) {
  const page = await browser.newPage({ viewport: { width: size, height: size } });
  await page.setContent(`<body style="margin:0;background:#15120f;display:grid;place-items:center;height:${size}px"><div style="width:${size - inset * 2}px;height:${size - inset * 2}px">${mark}</div></body>`);
  await page.screenshot({ path: out(name) });
}
await browser.close();
console.log("→ public/og.png, favicon-96.png, apple-touch-icon.png");
