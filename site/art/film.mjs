// The intro film: art/film/ set to each thirtieth of a second and photographed, over a track of music.
//
//   pnpm art:serve  the art, on 127.0.0.1:4338, which serves the film's page
//   pnpm film       → film/ligament-intro.mp4, 1440 by 1080: the master, which public/film/ligament-intro.mp4 is
//                     a smaller encoding of for the website
//
// The music is film/track.mp3. The film's page is cut to its bars and says
// which of them to play in what order, so another track wants its tempo and its bars written there. FILM_FPS=6 makes a quick draft to check the cut.
import { execFileSync } from "node:child_process";
import { mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { chromium } from "playwright-core";

const FPS = Number(process.env.FILM_FPS ?? 30);
// FILM_SCALE=2 draws every frame with twice the pixels each way: 3840 by 2160.
const SCALE = Number(process.env.FILM_SCALE ?? 1);
const CUT = process.env.FILM_CUT;
const PAGE = `http://127.0.0.1:4338/art/film/${CUT ?? "index"}.html`;
// FILM_NAME=draft.mp4 writes there, and leaves the master as it is while a change is tried.
const NAME = process.env.FILM_NAME ?? `ligament-intro${CUT ? `-${CUT}` : ""}.mp4`;
const out = fileURLToPath(new URL("../film/", import.meta.url)), frames = out + "frames/";
rmSync(frames, { recursive: true, force: true });
mkdirSync(frames, { recursive: true });

// The graphics card is asked for by name: a headless Chrome has no WebGL without it, and one cut is drawn with it.
const browser = await chromium.launch({ channel: "chrome", headless: true, args: ["--use-angle=metal", "--ignore-gpu-blocklist", "--enable-gpu"] });
const page = await browser.newPage({ viewport: { width: 1920, height: 1080 }, deviceScaleFactor: SCALE });
page.on("pageerror", (error) => console.log("page:", error.message));
await page.goto(PAGE);
await page.waitForFunction(() => window.ready);
const { duration, music, bar, width, height } = await page.evaluate(() => window.film);
// A cut says its own frame if it is not the first one's: the 4:3 cut is 1440 by 1080.
if (width) await page.setViewportSize({ width, height });

const count = Math.round(duration * FPS);
console.log(`${duration.toFixed(1)}s, ${count} frames at ${FPS} a second`);
for (let frame = 0; frame < count; frame++) {
  await page.evaluate((t) => window.seek(t), frame / FPS);
  await page.screenshot({ path: `${frames}${String(frame).padStart(5, "0")}.jpg`, type: "jpeg", quality: 96 });
}
await browser.close();

// The music: the track as it is, or recut by the page's list of runs of bars. A run is joined to the one before on
// the bar line, where the track's own drum hides the join; the old run fades out under the new over 20ms.
let sound = `${out}track.mp3`;
if (music) {
  const RATE = 44100, FIRST = 0.03, raw = `${out}track.raw`;
  execFileSync("ffmpeg", ["-y", "-v", "error", "-i", sound, "-ac", "2", "-ar", String(RATE), "-f", "s16le", raw]);
  const bytes = readFileSync(raw), track = new Int16Array(bytes.buffer, bytes.byteOffset, bytes.length / 2);
  const at = (n) => Math.round((n === 0 ? 0 : FIRST + n * bar) * RATE), tail = Math.round(0.02 * RATE);
  const cut = new Float32Array(Math.ceil((duration + 1) * RATE) * 2);
  let to = 0;
  for (const [from, count] of music) {
    const start = at(from), length = at(from + count) - start;
    for (let i = 0; i < length + tail; i++) {
      // Past its own end a run is only its fade, lying under the start of the next.
      const gain = i < length ? 1 : 1 - (i - length) / tail;
      for (let side = 0; side < 2; side++) cut[(to + i) * 2 + side] += (track[(start + i) * 2 + side] ?? 0) * gain;
    }
    to += length;
  }
  const pcm = Buffer.alloc(cut.length * 2);
  cut.forEach((sample, i) => pcm.writeInt16LE(Math.max(-32768, Math.min(32767, Math.round(sample))), i * 2));
  writeFileSync(raw, pcm);
  sound = `${out}track-cut.wav`;
  execFileSync("ffmpeg", ["-y", "-v", "error", "-f", "s16le", "-ar", String(RATE), "-ac", "2", "-i", raw, sound]);
  rmSync(raw);
}

// A little under full so it is not the loudest thing in a feed. The music ends itself; the fade only closes it.
execFileSync("ffmpeg", [
  "-y", "-v", "error", "-framerate", String(FPS), "-i", `${frames}%05d.jpg`, "-i", sound,
  "-map", "0:v", "-map", "1:a", "-af", `volume=0.8,afade=t=out:st=${(duration - 0.3).toFixed(2)}:d=0.3`,
  "-r", "30", "-c:v", "libx264", "-crf", "17", "-preset", "slow", "-pix_fmt", "yuv420p",
  "-c:a", "aac", "-b:a", "224k", "-t", duration.toFixed(3), "-movflags", "+faststart", out + NAME,
], { stdio: "inherit" });
rmSync(frames, { recursive: true, force: true });
console.log(`→ ${out}${NAME}`);
