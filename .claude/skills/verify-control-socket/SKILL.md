---
name: verify-control-socket
description: Model-check the canvas control socket, the numbered lines the mod posts and the `ligament canvas` child applies, with TLA+. Use before and after changing how mod/hooks/register.tsx `send` and `post` send lines or how src/canvas.rs `listen`, `serve`, `run` and `commands` take them, to check whether every line still reaches the child once and in order, and to tell a model gap from a real bug.
---

# Verify the canvas control socket

The canvas's input goes host to child as HTTP posts to a Unix socket the child
listens on. The host (`mod/hooks/register.tsx`, `send` and `post`) numbers
each line, keeps every line no post has been answered for, and posts them all,
one post at a time, trying a post that was not answered again. The child
(`src/canvas.rs`, `serve` and `run`) answers a post once its loop holds the
lines, and applies each line whose number is above the highest it has applied.
A lost line is a lost gesture: a drag that never ends, a send that never
happens.

## What is checked

Three rules, over every order of sends, posts, takes, answers and lost answers
in the model:

| Rule | In a sentence | The harm when it breaks |
|---|---|---|
| `NoLineSkipped` | The child never applies a line while a lower one it never applied is still to come. | A gesture's middle goes missing, a `down` without its `up`, and nothing says so. |
| `NoLineTwice` | No line is applied twice. | A key repeats on its own: an undo takes two steps. |
| `EverySentLineApplied` | Once the host stops sending, every line it sent is applied. | The last gesture, often `s` (send) or a release, sits unapplied until the next input. |

The tool is TLA+, because the question is about the order in which
independent actors act, which is what a model checker searches exhaustively and
tests reach by luck. The checker is [everystate](https://github.com/mattzcarey/everystate),
which has TLC's command line, output and exit status and needs no Java:
`model/run.sh` installs 0.4.3 with cargo into `target/tla/everystate/`. On the
five configs here, each whole and each rule alone, it gave TLC 1.7.4's
verdict, state counts and search depth in all 20 runs (2026-11-30).

Read every result with the **/statechart** skill: it turns a broken rule into
its shortest path in plain words and charts the states. It runs `java`, and
`model/java` stands in for it with the same checker, through `everystate
java`, which answers as the TLC that /statechart pins does:

```sh
TLA2TOOLS=/none JAVA=$PWD/.claude/skills/verify-control-socket/model/java \
  <statechart> ControlSocket.tla --config NoResend.cfg --view view.mjs
```

That gives TLC's chart and report for every config but `NoResend.cfg`, where
everystate's path to `EverySentLineApplied` is 5 steps and TLC's 9: both are
ways the rule breaks.

## Run it

```sh
.claude/skills/verify-control-socket/model/run.sh
```

It installs everystate into `target/tla/` if missing (45 seconds, once), checks
each rule alone against each config, so one broken rule cannot hide another,
and prints `as expected` or `CHANGED` per config with the rules it breaks.
Exit status 0 means every config broke exactly the rules `run.sh` expects.
Half a second.

| Config | Models | Expected |
|---|---|---|
| `ControlSocket.cfg` | the code as it is: posts in turn, unanswered lines kept and sent again, two posts lost where a post is tried three times | everything holds |
| `Together.cfg` | posts not in turn, taken in either order, one lost | everything holds: every post starts at the lowest line kept, so order costs nothing |
| `NoResend.cfg` | the host drops a post's lines whether or not it was answered | `EverySentLineApplied` and `NoLineSkipped` break |
| `NoFilter.cfg` | broken on purpose: the child skips its seq check | `NoLineTwice` breaks: a line sent again is applied again |
| `GivesUp.cfg` | as many posts lost as a post is tried | `EverySentLineApplied` breaks: the host stops trying |

## Check the real child against the model

A pass above is about the model. `model/conform.mjs` asks whether the real
child behaves like it: the script is the model's host, posts to a real
`ligament canvas` as that host would, records each step with the lines the
child says it applied, and has `everystate conform` say whether that run is
one the model allows.

```sh
.claude/skills/verify-control-socket/model/conform.mjs            # every scenario: two seconds, once the child is built
.claude/skills/verify-control-socket/model/conform.mjs random 7   # one random walk, by its seed
```

| Scenario | What the host does | Expected |
|---|---|---|
| `once` | an answer is lost after the child took the line, so it goes again | conforms |
| `retries` | a post lost on its way, then one lost three times and carried by the next send | conforms |
| `random-1` to `random-20` | a seeded walk over whatever the host may do: 30 lines, up to 8 posts lost | conforms |
| `gap` | under `Resend = FALSE`, drops two lines and posts the third | conforms and breaks `NoLineSkipped`: the real child applies 3 with 1 and 2 never applied |
| `twice-doctored` | `once`, with the child's report changed to say line 1 was applied again | does not conform: the check seen failing |

It prints `as expected` or `CHANGED` per scenario, and exit status 0 means
every one came out as expected. The checker's words are in
`target/tla/conform/<scenario>/out.txt`, beside the run as recorded,
`trace.jsonl`. Against a child built without its seq check, `once` and 19 of
the 20 walks stop conforming, at the post where a line is applied again
(2026-11-30).

What is real in it is the child. The host's steps are the script's own,
written from the model; `mod/tests/control.test.ts` holds `send` and `post`
to them.

The child says what it applied only when built with the `conformance`
feature, which gives it `canvas --applied FILE`: a line there for each post
taken, `{"applied":[3,4]}`. A frame cannot say it, since a post paints once,
after its last line. `conform.mjs` builds that child itself, into
`target/conformance/`; the `ligament` anyone installs has no such flag.
`LIGAMENT` names another binary built so.

`gap` posts what the current host cannot: it shows the child has no defence
of its own against a missing line, which is why the host's half matters.

The host's half is checked by `mod/tests/control.test.ts`, under `claude
plugin test mod`: a post waits for the one before it, and a line whose post
was not answered goes again under the number it had. The child's half is
checked by three tests in `src/canvas.rs`: a request is its body, a request
with no length or a short body is not one, and lines posted to a real socket
are held by the time they are answered.

## What the model says about the design

- **The numbers are what a second try needs.** An answer can be lost after the
  child took the lines. `NoFilter.cfg` is that case without the seq check.
- **Keeping unanswered lines is what makes it lossless.** `NoResend.cfg` loses
  a line, and applies the ones after it, on the first post that fails.
- **Turn-taking is not what makes it safe.** `Together.cfg` holds every rule:
  a post always starts at the lowest line kept, which is never above the
  child's next line. The host posts in turn so that a drag's lines are not
  each carried twice, and because `post` drops what it carried by count.
- **Three failed tries strand the lines.** `GivesUp.cfg`: after `POST_TRIES`
  the host waits for the next `send` to try again, and nothing on screen says
  so. A child that is gone ends the canvas by itself; a child that is alive
  and not answering is the case left.

## Scope: what a pass would and would not cover

- **Bounds.** N = 4 lines, Burst = 2 lines a send, Tries = 3 in every config.
  `Together.cfg` is the largest, 6,973 states.
- **Assumed.** A post is taken whole or not at all: HTTP gives a body its
  length, and `request` refuses a short one. An answer the host sees as failed
  may follow a post the child took. `$.http.fetch` calls in flight together
  may arrive in either order.
- **Left out.** The wait for `listening` before the first post. A line the
  child cannot parse (`parse` returns `None`). What a line says, including
  `quit`: a line is its number. A body past `MAX_REQUEST`.
- **Not covered.** The overlay-to-host posts (`mod/hooks/canvas.tsx`,
  `KEPT = 32`, and `overlaySeq` in register.tsx's `ui.message` hook) are a
  second numbered channel with their own window, outside this model.

## Coverage record

| Model part | Code |
|---|---|
| `HostSends`, Burst, `calls` | `mod/hooks/register.tsx`: `send` (764), `controlSeq` (562), `unsent` (568) |
| `PostBegins`, InTurn | `posting` (578), the chain in `send` |
| `AnswerArrives`, `AnswerLost`, Tries, Resend | `post` (775): `carried`, the `slice`, `POST_TRIES` (591) |
| `Init` | `start` (922): `controlSeq`, `unsent`, `posting` and `listening` reset |
| `ChildTakes`, Filter | `src/canvas.rs`: `serve` (1480), `request` (1504), `run` (1206), the seq check (1232), `commands` (2532) |

**Sync commit: the one that adds this file.** The model was confirmed to
describe the code above at that commit. Move it forward only after confirming
the model still describes the code at the new commit.

## When the code changes

1. `git diff <sync commit> -- mod/hooks/register.tsx src/canvas.rs`, which
   includes uncommitted work. A change touches the model if it changes how
   lines are numbered or kept, when a post is made or tried again, who calls
   `send`, or how the child takes, filters or applies.
2. Change the model from the code, before rerunning: an action stays one step
   only if it is one step in the code. Examples: a `send` that stops chaining
   makes `InTurn = FALSE`; dropping a post's lines on failure makes
   `Resend = FALSE`; the child noticing a gap is a new action and a new rule.
3. Run `model/run.sh`. A `CHANGED` line is a question: replay the new
   counterexample against the real code as a scenario in `conform.mjs`, step
   for step. If a step cannot happen in the code, the model is wrong: fix it. If
   every step can, it is a bug: report the path in the code's words and the
   commit that brought it.
4. Update the `expected` table in `run.sh` and the table above only for a
   change that was meant, and say why. Never weaken a rule to make it pass.
5. Update the coverage record and the sync commit.

For changes that skipped this skill, run `/maintain-formal-verification-skill`.
