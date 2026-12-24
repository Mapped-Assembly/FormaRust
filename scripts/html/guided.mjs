// Pack a trusted no-modules wasm-bindgen build and an inert checkpoint as one file.
// Run from the repository root. No runtime server or external resources.
import { readFileSync, writeFileSync } from 'node:fs';

const [, , input, output] = process.argv;
if (!input || !output) throw Error('Usage: node scripts/html/guided.mjs TURN.json OUTPUT.html');
const glue = readFileSync('target/guided/forma_wasm.js', 'utf8');
const wasm = readFileSync('target/guided/forma_wasm_bg.wasm').toString('base64');
const data = readFileSync(input).toString('base64');
writeFileSync(output, `<!doctype html>
<html lang="en"><meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1">
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; script-src 'unsafe-inline' 'wasm-unsafe-eval'; style-src 'unsafe-inline'">
<title>Forma · Guided project</title>
<style>
*{box-sizing:border-box}body{margin:0 auto;padding:2rem 5%;max-width:900px;background:#f5f6f3;color:#182926;font:16px/1.5 system-ui}
header{color:#276555;letter-spacing:.12em;font-weight:700;font-size:.8rem}h1{margin:.3rem 0}h2{font-size:1.15rem}
section,details{background:white;border:1px solid #d4ded9;border-radius:12px;margin:1rem 0;padding:1rem}
summary{cursor:pointer;font-weight:600}pre,textarea{white-space:pre-wrap;overflow-wrap:anywhere;font:14px/1.5 monospace}
textarea{width:100%;padding:1rem;border:1px solid #95a6a0;border-radius:8px}
button{padding:.7rem 1rem;background:#155745;color:white;border:none;border-radius:7px;font:inherit;cursor:pointer}
#notice{color:#923900;white-space:pre-line}#state{font-weight:600;color:#216452}
#review{overflow:auto;border-top:4px solid #bf7a29}
table{border-collapse:collapse;width:100%;font-size:14px}th,td{text-align:left;vertical-align:top;border-bottom:1px solid #dee5e1;padding:.55rem}
#inputs{background:#f5f6f3;padding:1rem}#review p{color:#715027}
</style>
<header>FORMA &nbsp; / &nbsp; OFFLINE WORKSPACE</header>
<h1>Guided project</h1>
<p id="brief"></p><p id="state" role="status"></p>
<div id="notice" role="alert"></div>
<main hidden id="workspace">
<section id="review" hidden>
<h2>Provisional specifications</h2>
<p>Review the model’s assumptions before CAD. Contact checks cover width only. Strength, fit and stability remain unverified.</p>
<table><thead><tr><th>Part</th><th>Fixed</th><th>Proposed</th><th>Contact limit</th></tr></thead><tbody id="proposals"></tbody></table>
</section>
<section><h2 id="step"></h2><p id="instructions"></p>
<button hidden id="resume">Recover interrupted step</button>
<div id="manual" hidden>
<pre id="inputs" hidden></pre>
<details><summary>Response schema</summary><pre id="schema"></pre></details>
<label for="answer">Answer this step with JSON</label>
<textarea rows="8" spellcheck="false" id="answer"></textarea>
<button id="submit">Validate and continue</button></div>
<pre id="result"></pre></section>
<details id="graph" hidden><summary>Components and dependencies</summary><pre id="dependencies"></pre></details>
<details><summary>Accepted work</summary><pre id="accepted"></pre></details>
<button id="save">Save checkpoint</button>
</main>
<script>${glue}</script>
<script>
const el = id => document.getElementById(id);
const bytes = s => Uint8Array.from(atob(s), c => c.charCodeAt(0));
const pretty = x => JSON.stringify(x, null, 2);
let raw = new TextDecoder().decode(bytes('${data}'));
let turn;
function review(records) {
  const proposals = el('proposals');
  proposals.replaceChildren();
  const describe = fields => Object.entries(fields).map(([key,value]) =>
    key.endsWith('_mm') ? key.slice(0,-3).replaceAll('_',' ') + ' ' + value + ' mm' : value
  ).join(' · ') || 'None';
  for (const [id,record] of Object.entries(records || {})) {
    const row = proposals.insertRow();
    const limit = record.checks.max_mount_width_mm;
    for (const cell of [id,describe(record.fixed),describe(record.proposed),limit ? limit + ' mm' : '—']) {
      row.insertCell().textContent = cell;
    }
  }
  el('review').hidden = !proposals.rows.length;
}
function advance(submit = false, recover = false) {
  try {
    const response = submit ? JSON.stringify({...turn.submission_template, response:JSON.parse(el('answer').value)}) : undefined;
    raw = wasm_bindgen.guided_turn(raw, response, recover);
    const next = JSON.parse(raw);
    const action = next.next_action;
    if (turn?.next_action?.action_id !== action?.action_id) el('answer').value = '';
    turn = next;
    el('workspace').hidden = false;
    el('brief').textContent = turn.continuation.state.brief;
    el('state').textContent = turn.accepted.length + ' accepted · Revision ' + turn.revision + ' · ' + ({
      awaiting_agent:'Waiting for a model or manual answer', in_flight:'Unconfirmed inference',
      exhausted:'Attempt budget exhausted',completed:'Workflow complete'
    })[turn.status];
    el('notice').textContent = (action?.findings || []).join('\\n');
    el('step').textContent = action ? (action.task_id || action.kind.replaceAll('_',' ')) + ' · ' + turn.remaining_attempts + ' attempts left' : 'Engineering result';
    el('instructions').textContent = [action?.instructions, action?.inputs.specification].filter(Boolean).join(' ');
    review(turn.assumptions);
    el('inputs').hidden = action?.kind !== 'refine_specification';
    el('inputs').textContent = el('inputs').hidden ? '' : pretty(action.inputs);
    el('resume').hidden = turn.status !== 'in_flight';
    el('manual').hidden = !turn.submission_template;
    el('schema').textContent = action ? pretty(action.response_schema) : '';
    el('graph').hidden = !turn.decomposition;
    el('dependencies').textContent = turn.decomposition ? pretty(turn.decomposition) : '';
    el('accepted').textContent = pretty(turn.accepted);
    el('result').textContent = turn.result ? pretty(turn.result) : '';
  } catch (e) { el('notice').textContent = e.message; }
}
el('resume').onclick = () => advance(false,true);
el('submit').onclick = () => advance(true);
el('save').onclick = () => {
  const link = document.createElement('a');
  link.href = URL.createObjectURL(new Blob([raw], {type:'application/json'}));
  link.download = 'guided-r' + turn.revision + '.json';
  link.click();
  setTimeout(() => URL.revokeObjectURL(link.href), 1000);
};
try {
  wasm_bindgen.initSync({module:bytes('${wasm}')});
  advance();
} catch(e) { el('notice').textContent = e.message; }
</script></html>`, {flag:'wx'});
