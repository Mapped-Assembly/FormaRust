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
was verified. Root cause remains under investigation.

The last displayed usage was 11 requests, 16 tools, one mutation attempt,
68,072 reported tokens (65,274 input, including 52,736 cached; 2,798 output),
and $0.172998 estimated cost. Total reported cost for A and B is $1.489664;
an unsuccessful request may have unreported usage.

## Screenshots and remaining checks

- [A: final failed placement / exhausted budget](../evidence/embodied-p13/live/A-terminal.png)
- [B: provider error before question acknowledgement](../evidence/embodied-p13/live/B-error.png)

Complete raw traces and automation records remain private on the test host at
`/home/isayah/forma-p13-live/private`; they are not included in this repository.

Test B's remaining controls and Test C (cancellation/restart/history) are pending.
Issue #93 must remain open until the outstanding results have been assessed.
