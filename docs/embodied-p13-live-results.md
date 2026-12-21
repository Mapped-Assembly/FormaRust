# P13 installed live-provider acceptance

## Installation and provenance

Performed December 13, 2026, on Windows with WSL Ubuntu, Linux x86_64,
Python 3.12, Rust 1.95.0 and MuJoCo 3.3.7.

- FormaRust: `a860053852446b2d0d1edbc205c6d57885e43909`
- OpenIndustries: `cbbce2bd8eda71f21aea7392487f0ff89500be24`
- OpenForma: `237a3b4f265a4673629c54da375970d70bc8cd9f`
- OpenForma wheel: `0.4.7`, built locally; no release published.
- Workspace archive SHA-256: `193c2088cc3277e5234f22336358bea534a20a5a9083da8e953d7d778736b145`

Fetched all three repositories and synchronized to dev. The existing dirty
OpenIndustries checkout was preserved. Clean Linux clones avoided Windows/WSL
Git file-status differences. Built using `scripts/package_demo.py
--embodied-agent`, as used by OpenForma's distribution workflow. Installed the
wheel in a fresh CLI venv, acquired the local archive through `forma install
--manifest`, then launched the isolated project through `forma start`.
The installed runtime uses its bundled components, not source imports.

Playwright operated real Chromium at 1440 × 1000. No mock runner or scripted
robot solution was substituted. OpenAI `gpt-5.5` credentials stayed on the host.
The host imposed a $2 per-session allocation without increasing runtime limits:
240 seconds, 80 requests, 100 tools, 40 mutations, 1,000,000 reported tokens,
and 4,096 output tokens per request. Reported token usage can cross the limit
on the final completed provider response.

## Test A — original objective

> Pick up the blue block and place it inside the green open-top container. Release it, leave the gripper clear, and leave the other blocks undisturbed.

Session: `cf173a60-6daf-47e1-9b85-779414ff1e27`.

**Physical placement failed; UI displayed Budget Exhausted.** This is not a
successful manipulation. The saved evaluation, evaluation returned to the UI,
and a separate invocation of the independent scorer matched exactly.
All 24 displayed native observations matched the raw native response journal.
The independent scorer evaluated 1,088 chronological physical samples.

| Measurement | Result |
| --- | --- |
| Runtime elapsed | 194.0134 s |
| Final simulation time | 21.686 s |
| Maximum payload lift | 0.000197583 m |
| Confirmed retention | 0 s |
| Final horizontal error | 0.10868505 m |
| Final height error | 0.00406120 m |
| Maximum displacement of each other block | 0.000123829 m |
| Provider requests / tools / mutation attempts | 57 / 89 / 11 |
| Input / cached input / output tokens | 1,004,428 / 911,872 / 13,265 |
| Reported total tokens | 1,017,693 |
| Estimated inference cost | $1.316666 |

Lift, retention, release, positioning, containment, floor support, tool clearance
and settling checks failed. Both untouched-object checks passed.

An initial browser automation attempt timed out locating the objective field
before starting a session. Its screenshot and private record were retained;
the locator was corrected before this live attempt.

## Test B — interactive attempt

Session: `2095d127-ee30-4e30-99ce-4fc8c1bd08fc`.

**Incomplete: UI displayed Provider Error during the question.** Execution
advanced to 1.556 simulated seconds with one mutation attempt. Pause was
acknowledged approximately 0.40 seconds after the pre-pause checkpoint at
runtime revision 779. The browser submitted “What are you holding?”; the session
ended before the question was acknowledged. The automation subsequently timed
out awaiting that acknowledgement. No answer, refresh, revised goal or resume
was verified. The saved failure was `Expected a text answer`: the handler
required text-only message blocks, rejecting reasoning-model metadata beside
an answer. Fix `8197580` permits private reasoning metadata while extracting
only public text; action-bearing and empty replies remain rejected. It also
emits usage telemetry after question completion, including rejected answers.
Regression tests: 18 passed, 10 environment-dependent tests ignored.
The installed live rerun below verified the fix.

The last displayed usage was 11 requests, 16 tools, one mutation attempt,
68,072 reported tokens (65,274 input, including 52,736 cached; 2,798 output),
and $0.172998 estimated cost. The private final trace includes the question:
70,724 tokens (67,799 input, 52,736 cached; 2,925 output), $0.189433.
Thus complete reported A+B cost is $1.506099; the earlier UI-only total
underreported the final question by $0.016435.

## Test C — cancellation and persistence

Session: `30ed65e3-25c5-42bc-80d7-737244cb3e78`.

Stop was acknowledged as Cancelled about 0.29 s after the browser received
the cancel response. Measurements remained unchanged for the subsequent
3.19 s: simulation time 0, runtime revision 0, zero mutation attempts.
The last reported usage was one completed request, 1,562 tokens and
$0.008585. A cancelled in-flight request can have unreported provider charges.
The journal ends after a read-only observation and its next inference boundary;
it does not explicitly log provider request dispatch, so precise in-flight
timing is not independently proven.

Stopped and restarted with the installed `forma` CLI. All three sessions
persisted. Browser-selected archives were explicitly read-only, their event
sliders worked, Start/Resume were absent, and archive interaction issued no
POST requests. Pending-inference cancellation timing remains qualified as above.

## Fixed installed reruns

Rebuilt through the same packaging workflow at FormaRust `8197580`
(OpenIndustries and OpenForma revisions unchanged), then installed a fresh
workspace because existing component pins are immutable. Fixed archive SHA-256:
`a47348ab32ca1941163c0251e0b30fd3bc4552c7c6bf0192dbac20fce928fd52`.

### B2 — interactive control passed; physical result unverified

Session `b63b621d-fdec-41d4-9298-7bb731c99475`:

- One native motion completed before pause. Pause acknowledgement arrived
  approximately 1.00 s after its HTTP response.
- Answer: “I am holding nothing. Confirmed grasp: none. Gripper contact force
  on blocks: 0 N.” This matched absent confirmed grasp and zero force on both
  jaws for all three blocks.
- Measurements were identical at pause, answer, browser refresh/reconnection
  and revision: time 1.646 s, runtime revision 824, one mutation attempt.
- Asked, revised and resumed once each, with control sequences 1–4 acknowledged
  in order. Reconnection retained the same session; no action was duplicated.
- Replacement objective: “Place the blue block on the tabletop beside the green
  open-top container, rather than inside it. Release it, leave the gripper clear,
  and leave the other blocks undisturbed.”
- The handoff at timeline index 16 reset the motion conversation and observation
  gate. Its first native operation was `observe`, followed by five grasp queries,
  one trajectory query and another observation. No further mutation occurred.
  This verifies fresh replanning, not a completed revised placement.
- Clean completion displayed **Unverified**, with no original-goal evaluation.
  Runtime elapsed 114.2893 s; 23 requests, 31 tools, one mutation attempt.
  Tokens: 146,789 input (108,032 cached), 6,802 output; 153,591 total.
  Estimated cost $0.451861.

### C2 — pending question cancellation and restart passed

Session `1cdc256a-8cf4-4244-b8de-4e48bcd36bbf`:

- Paused, submitted the question, then cancelled while `pending=ask`,
  request count was 3 and only 2 usage completions existed in the journal.
  No answer acknowledgement or third usage completion arrived.
- Cancelled acknowledgement was observed 0.406 s after the cancel HTTP response.
  State stayed identical for the following 3.181 s: time 0, revision 0,
  zero mutations. The journal contains no later native mutation.
- Three reserved requests, three tools; 4,619 reported input tokens, 355 output,
  4,974 total; estimated reported cost $0.033745. The cancelled request's
  unreported provider usage is not counted as zero.
- Restarted with `forma stop` / `forma start`. Both B2 and C2 histories survived;
  selected each archive and scrubbed first and final events. Both remained
  read-only with no Start/Resume controls and no playback POST requests.

**Total recorded cost across A, B, C, B2 and C2: $2.000290**, plus any unreported
charges from interrupted requests. Limits were not increased.

## Screenshots and evidence

- [A: final failed placement / exhausted budget](../evidence/embodied-p13/live/A-terminal.png)
- [B: provider error before question acknowledgement](../evidence/embodied-p13/live/B-error.png)
- [B2: grounded answer while paused](../evidence/embodied-p13/live/B2-answer.png)
- [B2: revised outcome unverified](../evidence/embodied-p13/live/B2-terminal.png)
- [C2: cancelled archive after restart](../evidence/embodied-p13/live/C2-archive.png)
- Sanitized verification summaries: [A](../evidence/embodied-p13/live/verified-A.json),
  [B2](../evidence/embodied-p13/live/verified-B2.json),
  [C2](../evidence/embodied-p13/live/verified-C2.json).

Complete raw traces and automation records remain private on the test host at
`/home/isayah/forma-p13-live/private`; they are not included in this repository.

The live walkthrough is demonstrated on the fixed feature-branch package.
The original dev package's question defect and failed manipulation remain
preserved. Keep #93 open pending review/integration of the fix in PR #97.
No release was published and nothing was merged.
