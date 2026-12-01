// A filmstrip of a page: a screenshot every part of a window's height down it, to look at how it reads in motion.
// Run with: node art/strip.mjs <url> <folder> [step, in windows: 0.45] [width] [height]. It needs Chrome.
// What moves on the site moves with the scroll, so a page is only seen whole as a strip: this is how to check
// that nothing written ever lands on something drawn.
import { chromium } from "playwright-core";
import { mkdirSync } from "node:fs";
const [url, out, step = "0.45", width = "1440", height = "900"] = process.argv.slice(2);
mkdirSync(out, { recursive: true });
const browser = await chromium.launch({ channel: "chrome", headless: true });
const page = await browser.newPage({ viewport: { width: +width, height: +height } });
await page.goto(url);
await page.evaluate(() => { document.documentElement.style.scrollBehavior = "auto"; return document.fonts.ready; });
await page.waitForTimeout(800);
const total = await page.evaluate(() => document.documentElement.scrollHeight - innerHeight);
let n = 0;
for (let y = 0; y <= total + 1; y += +height * +step) {
  await page.evaluate((to) => scrollTo(0, to), Math.min(y, total));
  await page.waitForTimeout(700);
  await page.screenshot({ path: `${out}/${String(n++).padStart(3, "0")}.jpg`, type: "jpeg", quality: 80 });
}
console.log(n, "frames", total);
await browser.close();
