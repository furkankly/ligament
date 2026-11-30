#!/usr/bin/env node
// Checks the real child, `ligament canvas`, against the model: this script is
// the host the model describes, posts to the child's socket as that host
// would, writes down each step with what the child says it applied
// (`canvas --applied FILE`), and asks everystate whether that run is one the
// model allows.
//
//   conform.mjs            every scenario below
//   conform.mjs once gap   the ones named
//   conform.mjs random 7   the random walk from seed 7
//
// Exit status 0 means every scenario came out as it is expected to. The
// child is built here with the `conformance` feature, which is what gives it
// `--applied`: the `ligament` anyone installs has no such thing. LIGAMENT
// names another binary built so. EVERYSTATE names the checker; the one
// `run.sh` installs by default.
//
// What is real here is the child. The host's half, register.tsx `send` and
// `post`, is not run: its steps are this script's, and
// `mod/tests/control.test.ts` holds it to them.
import { spawn, spawnSync } from "node:child_process";
import fs from "node:fs";
import http from "node:http";
import os from "node:os";
import path from "node:path";

const here = import.meta.dirname;
const root = path.resolve(here, "../../../..");
// A target folder of its own: built in the one every other build uses, the
// feature would have each build undo the other's.
const built = path.join(root, "target/conformance");
const ligament = process.env.LIGAMENT ?? path.join(built, "debug/ligament");
const checker = process.env.EVERYSTATE ?? path.join(root, "target/tla/everystate/bin/everystate");

// everystate conform's exit status: the run is the model's, it is not, or it
// is and breaks a rule the config names.
const CONFORMS = 0;
const DOES_NOT = 20;
const BREAKS_A_RULE = 12;

// The constants a run is checked under. N and Losses are past what `run.sh`
// searches, 4 and 2: a run is one path, so its length costs nothing.
const AS_THE_CODE_IS = { N: 30, Burst: 3, Tries: 3, Losses: 8, InTurn: true, Filter: true, Resend: true };

// A scenario is the host's steps, in the model's words:
//   ["send", k]  `send` numbers k lines and chains a post
//   "begin"      a post begins with every line kept
//   "take"       the request reaches the child, which applies it
//   "answer"     the answer reaches the host
//   "lose"       the post goes unanswered, before the child took it or after
const SCENARIOS = {
  // An answer lost after the child took the line, so the line goes again
  // with the one after it and must be applied once.
  once: {
    expect: CONFORMS,
    steps: [["send", 1], "begin", "take", ["send", 1], "lose", "take", "answer", "begin"],
  },
  // A post lost on its way, tried again, then three tries of one post lost:
  // the host stops, and the next send carries the lines.
  retries: {
    expect: CONFORMS,
    steps: [
      ["send", 2], "begin", "lose", "take", "answer",
      ["send", 1], "begin", "lose", "lose", "lose",
      ["send", 2], "begin", "take", "answer",
    ],
  },
  // As NoResend.cfg has it: a host that drops a post's lines
  // unanswered posts line 3 alone. The model allows that host, and the real
  // child applies 3 with 1 and 2 never applied, which is the rule it breaks.
  gap: {
    constants: { ...AS_THE_CODE_IS, Resend: false },
    expect: BREAKS_A_RULE,
    steps: [["send", 2], "begin", "lose", ["send", 1], "begin", "take"],
  },
  // The check seen failing: `once`, with the child's second report changed to
  // say it applied line 1 again. No child did this; a check that passed it
  // would pass a child that did.
  "twice-doctored": {
    expect: DOES_NOT,
    doctor: (applied, take) => (take === 2 ? [1, ...applied] : applied),
    steps: [["send", 1], "begin", "take", ["send", 1], "lose", "take", "answer", "begin"],
  },
};

// A walk over whichever steps the host may take, chosen by a seeded generator
// so a run that fails can be run again.
function randomSteps(seed, constants) {
  let x = seed >>> 0;
  const next = () => {
    x = (x + 0x6d2b79f5) >>> 0;
    let t = Math.imul(x ^ (x >>> 15), 1 | x);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
  const host = new Host(constants);
  const steps = [];
  for (;;) {
    const open = host.enabled();
    if (open.length === 0) return steps;
    // A kind of step first, then which: picked from all alike, three sends in
    // five steps left a walk of 12 lines with two posts in it.
    const kinds = [...new Set(open.map((step) => (Array.isArray(step) ? "send" : step)))];
    const kind = kinds[Math.floor(next() * kinds.length)];
    const of = open.filter((step) => (Array.isArray(step) ? "send" : step) === kind);
    const step = of[Math.floor(next() * of.length)];
    host.step(step);
    steps.push(step);
  }
}

// The host of the model: `send` and `post`, as ControlSocket.tla has them.
class Host {
  constructor(constants) {
    this.c = constants;
    this.sent = 0;
    this.kept = 1;
    this.calls = 0;
    this.flight = null;
    this.lost = 0;
  }
  post(attempt) {
    return { lo: this.kept, hi: this.sent, taken: false, try: attempt };
  }
  enabled() {
    const open = [];
    for (let k = 1; k <= this.c.Burst; k++) if (this.sent + k <= this.c.N) open.push(["send", k]);
    if (this.calls > 0 && !this.flight) open.push("begin");
    if (this.flight && !this.flight.taken) open.push("take");
    if (this.flight?.taken) open.push("answer");
    if (this.flight && this.lost < this.c.Losses) open.push("lose");
    return open;
  }
  // What the step is called in the model, and what the host knows after it.
  step(step) {
    const flight = () => (this.flight ? [{ ...this.flight }] : []);
    if (Array.isArray(step)) {
      this.sent += step[1];
      this.calls += 1;
      return { action: "HostSends", params: [step[1]], state: { sent: this.sent, calls: this.calls } };
    }
    switch (step) {
      case "begin":
        this.calls -= 1;
        if (this.kept <= this.sent) this.flight = this.post(1);
        return { action: "PostBegins", state: { calls: this.calls, flight: flight() } };
      case "take":
        this.flight.taken = true;
        return { action: "SomeChildTakes", state: { flight: flight() } };
      case "answer":
        this.kept = Math.max(this.kept, this.flight.hi + 1);
        this.flight = null;
        return { action: "SomeAnswerArrives", state: { kept: this.kept, flight: flight() } };
      case "lose": {
        const tried = this.flight.try;
        this.lost += 1;
        if (!this.c.Resend) this.kept = Math.max(this.kept, this.flight.hi + 1);
        this.flight = this.c.Resend && tried < this.c.Tries ? this.post(tried + 1) : null;
        return { action: "SomeAnswerLost", state: { lost: this.lost, kept: this.kept, flight: flight() } };
      }
      default:
        throw new Error(`no such step: ${step}`);
    }
  }
}

const sleep = (ms) => new Promise((done) => setTimeout(done, ms));

// One post to the child, as `post` in register.tsx makes it.
function post(socketPath, body) {
  return new Promise((done, failed) => {
    const request = http.request({ socketPath, method: "POST", path: "/" }, (response) => {
      response.resume();
      response.on("end", () => done(response.statusCode));
    });
    request.on("error", failed);
    request.end(body);
  });
}

async function run(name, scenario) {
  const constants = scenario.constants ?? AS_THE_CODE_IS;
  const work = path.join(root, "target/tla/conform", name);
  fs.rmSync(work, { recursive: true, force: true });
  fs.mkdirSync(work, { recursive: true });
  // A socket's path has a short limit, so it is not under the work folder.
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "ligament-conform-"));
  const socket = path.join(dir, "s");
  const childTrace = path.join(work, "child.jsonl");
  fs.writeFileSync(path.join(dir, "graph.mmd"), "flowchart LR\n  a[alpha] --> b[beta]\n");

  const child = spawn(ligament, ["canvas", "--listen", socket, "--applied", childTrace, path.join(dir, "graph.mmd")], {
    stdio: ["ignore", "pipe", "inherit"],
  });
  try {
    await new Promise((done, failed) => {
      let said = "";
      child.stdout.on("data", (chunk) => {
        said += chunk;
        if (said.includes("listening")) done();
      });
      child.on("exit", () => failed(new Error(`${ligament} canvas ended before it listened`)));
      child.on("error", failed);
    });

    const host = new Host(constants);
    // What the child has done, from what it says and nothing the model says.
    const child_ = { applied: 0, ever: new Set(), skipped: false, twice: false, takes: 0 };
    const observations = [
      { state: { sent: 0, kept: 1, calls: 0, flight: [], lost: 0, applied: 0, skipped: false, twice: false } },
    ];
    // The lines the child has finished writing: what follows the last
    // newline is one it is in the middle of.
    const reports = () =>
      fs.existsSync(childTrace) ? fs.readFileSync(childTrace, "utf8").split("\n").slice(0, -1) : [];

    for (const step of scenario.steps) {
      const flown = host.flight && { ...host.flight };
      const observed = host.step(step);
      if (step === "take") {
        const before = reports().length;
        let body = "";
        for (let seq = flown.lo; seq <= flown.hi; seq++) body += `${seq} resize ${20 + seq} ${6 + seq}\n`;
        const status = await post(socket, body);
        if (status !== 200) throw new Error(`the child answered ${status}`);
        let said = reports();
        for (let waited = 0; said.length === before; waited += 10) {
          if (waited > 5000) throw new Error("the child took a post and wrote nothing: is this binary built with --features conformance?");
          await sleep(10);
          said = reports();
        }
        child_.takes += 1;
        let applied = JSON.parse(said[before]).applied;
        if (scenario.doctor) applied = scenario.doctor(applied, child_.takes);
        for (const seq of applied) {
          if (child_.ever.has(seq)) child_.twice = true;
          if (seq > child_.applied + 1) child_.skipped = true;
          child_.ever.add(seq);
          child_.applied = Math.max(child_.applied, seq);
        }
        Object.assign(observed.state, {
          applied: child_.applied,
          skipped: child_.skipped,
          twice: child_.twice,
        });
        observed.childApplied = applied;
      }
      observations.push(observed);
    }

    fs.writeFileSync(path.join(work, "trace.jsonl"), observations.map((o) => JSON.stringify(o)).join("\n") + "\n");
    fs.copyFileSync(path.join(here, "ControlSocket.tla"), path.join(work, "ControlSocket.tla"));
    const tla = (value) => (typeof value === "boolean" ? String(value).toUpperCase() : value);
    fs.writeFileSync(
      path.join(work, "check.cfg"),
      ["SPECIFICATION Spec", "CONSTANTS", ...Object.entries(constants).map(([k, v]) => `    ${k} = ${tla(v)}`),
        "INVARIANTS NoLineSkipped NoLineTwice", ""].join("\n"),
    );
    const checked = spawnSync(checker, ["conform", "-config", "check.cfg", "-trace", "trace.jsonl", "ControlSocket.tla"], {
      cwd: work,
      encoding: "utf8",
    });
    if (checked.error) throw new Error(`cannot run ${checker}: ${checked.error.message}. model/run.sh installs it.`);
    fs.writeFileSync(path.join(work, "out.txt"), checked.stdout + checked.stderr);
    const lines = host.sent;
    const ok = checked.status === scenario.expect;
    const said = { [CONFORMS]: "conforms", [DOES_NOT]: "does not conform", [BREAKS_A_RULE]: "conforms and breaks a rule" };
    console.log(
      `${ok ? "as expected " : "CHANGED     "} ${name.padEnd(15)} ${said[checked.status] ?? `exit ${checked.status}`}` +
        ` (${scenario.steps.length} steps, ${lines} lines, ${child_.takes} posts taken)` +
        (ok ? "" : `; expected: ${said[scenario.expect]} (target/tla/conform/${name}/out.txt)`),
    );
    return ok;
  } finally {
    child.kill();
    fs.rmSync(dir, { recursive: true, force: true });
  }
}

const args = process.argv.slice(2);
const wanted = [];
for (let i = 0; i < args.length; i++) {
  if (args[i] === "random") {
    const seed = Number(args[i + 1]);
    if (!Number.isInteger(seed)) throw new Error("usage: conform.mjs random SEED");
    wanted.push([`random-${seed}`, { expect: CONFORMS, steps: randomSteps(seed, AS_THE_CODE_IS) }]);
    i++;
  } else if (SCENARIOS[args[i]]) {
    wanted.push([args[i], SCENARIOS[args[i]]]);
  } else {
    console.error(`usage: conform.mjs [${Object.keys(SCENARIOS).join("|")}|random SEED]...`);
    process.exit(2);
  }
}
if (wanted.length === 0) {
  wanted.push(...Object.entries(SCENARIOS));
  // Twenty walks, which with the scenarios above take about a second.
  for (let seed = 1; seed <= 20; seed++) {
    wanted.push([`random-${seed}`, { expect: CONFORMS, steps: randomSteps(seed, AS_THE_CODE_IS) }]);
  }
}
if (!process.env.LIGAMENT) {
  const build = spawnSync("cargo", ["build", "--quiet", "--features", "conformance", "--target-dir", built], {
    cwd: root,
    stdio: ["ignore", "inherit", "inherit"],
  });
  if (build.status !== 0) process.exit(1);
}
let failed = false;
for (const [name, scenario] of wanted) {
  try {
    if (!(await run(name, scenario))) failed = true;
  } catch (error) {
    console.log(`ERROR        ${name.padEnd(15)} ${error.message}`);
    failed = true;
  }
}
process.exit(failed ? 1 : 0);
