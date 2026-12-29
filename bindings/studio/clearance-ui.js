// This fixed template is shared by Studio and the portable inspector. Imported
// scene identifiers and engine diagnostics are inserted only as text nodes.
export const layout = `
<style>
:host { display:block; height:100%; width:100%; background:#0c131c; color:#e9f0fa; color-scheme:dark;
  font:14px/1.45 system-ui,sans-serif; --line:#2a3949; --dim:#96acbe; --teal:#51e4d3; --orange:#ffad62; --warn:#f4d26b;
  --mono:ui-monospace,"SFMono-Regular",Consolas,monospace }
* {box-sizing:border-box}
[hidden]{display:none!important}
button,select,.button {font:inherit;font-size:13px; font-weight:550; border:1px solid #354559; color:inherit;
  border-radius:7px; background:#182533; padding:8px 12px; cursor:pointer;white-space:nowrap}
button:hover,select:hover,.button:hover{background:#233347;border-color:#617994}
:focus-visible{outline:2px solid var(--teal);outline-offset:2px}
button:disabled {opacity:.45;cursor:default}
#shell {display:grid;height:100%;grid-template-rows:auto 1fr;overflow:hidden}
#top {display:flex;align-items:center;gap:10px;padding:14px 22px;background:#101a26;border-bottom:1px solid var(--line)}
.brand {display:flex;align-items:center;gap:10px;white-space:nowrap;font-size:16px;font-weight:650;letter-spacing:-.3px}
.brand b {font-weight:850;font-size:16px;letter-spacing:2px}
.brand b:before {content:''; display:inline-block;width:21px;height:15px;transform:skew(-21deg);
  background:repeating-linear-gradient(90deg,#ff995c 0 5px,transparent 5px 8px);margin:0 9px -1px 3px}
.brand i {width:1px;height:20px;background:#3e5063;margin:0 5px}
#case {max-width:34vw;min-width:0;min-height:37px;margin-left:auto;text-overflow:ellipsis}
#top label {display:inline-block}
main {display:grid;grid-template-columns:minmax(0,1fr) clamp(338px,28vw,410px);min-height:0}
#left {min-width:0;display:grid;grid-template-rows:1fr auto;min-height:0}
#stage {position:relative;overflow:hidden;min-height:0;isolation:isolate;background:
 radial-gradient(ellipse at 46% 44%,#273d52a0,#0d1722bd 83%),
 linear-gradient(#4771964a 1px,transparent 1px),linear-gradient(90deg,#4771964a 1px,transparent 1px),#101b29;
 background-size:auto,36px 36px,36px 36px,auto}
canvas {position:absolute;inset:0;width:100%;height:100%}
#overlay{touch-action:none;cursor:grab}
#overlay:active{cursor:grabbing}
#poseLabel,.controls,#footnote,#scale {position:absolute}
#poseLabel {left:22px;top:20px;pointer-events:none;max-width:52%;overflow-wrap:anywhere;text-shadow:0 1px 3px #000}
.eyebrow {font:600 11px/1.5 var(--mono);color:var(--dim);letter-spacing:1.1px;text-transform:uppercase}
#pose {font-size:16px;font-weight:600;margin-top:4px}
#stage[data-close=true] #poseLabel,#stage[data-close=true] #footnote,#stage[data-close=true] #scale {
  background:#101b28ec; box-shadow:0 0 0 7px #101b28ec; border-radius:2px
}
#stage[data-close=true] #scale{background:#101b28ec;box-shadow:0 0 0 14px #101b28ec}
#picked {color:#d2f6ff;margin-top:6px;font:13px var(--mono)}
.controls {right:18px;top:18px;display:flex;gap:5px}
.controls button {padding:5px 10px;background:#101e2bda;min-width:32px}
.controls button:hover{background:#273d52}
#footnote {left:103px;bottom:22px;pointer-events:none;color:var(--dim);font-size:12px}
#scale {right:22px;bottom:24px;pointer-events:none;border:solid #90a5b9;border-width:0 1px 1px;
 line-height:1;text-align:center;color:#c5d5e5;white-space:nowrap;height:7px;font:11px var(--mono)}
#scale span {position:relative;top:-14px}
#renderer {color:var(--dim);font:11px var(--mono);text-transform:uppercase}
aside {background:#111c29;border-left:1px solid var(--line);overflow:auto;min-height:0;scrollbar-color:#41566c transparent}
section {padding:19px 22px;border-bottom:1px solid var(--line)}
.row {display:flex;gap:10px;align-items:center;justify-content:space-between}
#decision {font-size:24px;line-height:1.15;font-weight:650;letter-spacing:-.6px;color:var(--status)}
#decision:before {content:'';display:inline-block;width:10px;height:10px;border-radius:50%;margin:0 11px 3px 0;background:var(--status);box-shadow:0 0 0 5px color-mix(in srgb,var(--status) 10%,transparent)}
[data-state=blocked]{--status:var(--orange)}
[data-state=verified]{--status:var(--teal)}
[data-state=unresolved]{--status:var(--warn)}
#reason {color:#c5d2e2;margin:9px 0 0;overflow-wrap:anywhere;font-size:13px}
#rule,#interval,#progress,#safe,.stat {font:13px var(--mono)}
#rule {margin-top:6px;overflow-wrap:anywhere}
#interval {display:block;margin:6px 0;color:var(--status);overflow-wrap:anywhere}
#stats {display:grid;grid-template-columns:1fr 1fr;gap:16px}
.stat {font-size:15px;display:block;margin-top:5px}
#source {color:var(--dim);font-size:12px;margin:7px 0 0}
.metrics {display:flex;justify-content:space-between;margin:13px 0 16px;gap:10px}
.metric {font:600 clamp(17px,1.45vw,24px) var(--mono);display:block;letter-spacing:-.6px;margin:4px 0}
#gap {color:var(--status)}
.pair {border:1px solid #304255;border-radius:9px;width:100%;text-align:left;display:grid;grid-template-columns:26px minmax(0,1fr);
  gap:3px 10px;align-items:start;margin-top:10px;padding:11px 12px;white-space:normal;background:#152332;overflow-wrap:anywhere}
#surface-a{--tint:var(--teal)}
#surface-b{--tint:var(--orange)}
.pair[aria-pressed=true] {border-color:var(--tint);background:#213347}
.pair b {display:grid;place-items:center;background:var(--tint);color:#0d1e27;width:24px;height:24px;border-radius:50%;grid-row:1/4}
.pair strong {color:var(--tint);font-size:15px}
.pair span {color:#adc1d6;font-weight:400;font-size:12px}
.pair code {font:12px/1.6 var(--mono);color:#e2edf7}
#focus {margin-top:14px;width:100%;background:#203842;color:#9cf8e8;border-color:#35535e}
#focus:hover{background:#29505b}
#transport {background:#101b28;padding:16px 24px 20px;border-top:1px solid var(--line)}
#transport button {padding:6px 10px}
#progress {color:#dfedf9}
#track {position:relative;margin:19px 0 14px;display:flex;align-items:center}
#rail {position:absolute;left:8px;right:8px;height:6px;background:#394959;border-radius:5px;pointer-events:none}
#prefix {display:block;height:100%;background:var(--teal);border-radius:5px}
#limit {position:absolute;width:3px;height:28px;margin:-17px 0 0 -1px;background:var(--orange);border-radius:4px}
#scrub {position:relative;margin:0;width:100%;background:none;appearance:none;cursor:pointer;height:20px}
#scrub::-webkit-slider-thumb {appearance:none;width:16px;height:16px;background:#f2fbff;border:3px solid #1b293a;border-radius:50%;box-shadow:0 0 0 1px #91abbe}
.legend {font-size:12px;color:var(--dim);display:flex;gap:15px;align-items:center;flex-wrap:wrap}
.legend span:before {content:'';display:inline-block;width:9px;height:9px;margin-right:6px;border-radius:2px;background:var(--color)}
.legend #safe {margin-left:auto;font-size:12px}
#error {color:#ffe0c1;background:#402c21;border:1px solid #97582e;overflow-wrap:anywhere;padding:12px;margin:12px}
#leave {padding:7px 10px}
@media(max-width:1000px){
  #top{padding:12px;gap:7px}.brand b,.brand i{display:none}.brand{font-size:14px}
  #footnote{display:none}.legend #safe{width:100%;margin:0}.legend{gap:7px 12px}
}
@media(max-width:770px){
  #shell{overflow:auto;display:block}main{display:block}#left{height:auto;grid-template-rows:clamp(280px,48dvh,480px) auto}
  #top{flex-wrap:wrap;gap:7px;padding:10px 12px}.brand{margin-right:auto}#case{order:5;width:100%;max-width:none}
  #top button,#top label{font-size:12px;padding:7px 8px}#top .long{display:none}
  #poseLabel{top:12px;left:14px}.controls{top:12px;right:12px}.controls button{padding:5px 8px}
  #transport{padding:12px 15px 14px}#transport button{font-size:12px;padding:6px 8px}
  #track{margin:12px 0 8px}aside{border:0;border-top:1px solid var(--line);overflow:visible}
  section{padding:15px 18px}#progress{font-size:12px}#pose{font-size:14px}
}
@media(max-width:395px){.brand{font-size:13px}#top{gap:5px}#top button,#top label{padding:6px}#progress{font-size:11px}}
</style>
<div id="shell">
  <div id="top">
    <div class="brand"><b>FORMA</b><i></i>Clearance inspector</div>
    <select id="case" aria-label="Sweep input"></select>
    <button id="open">Open<span class="long"> sweep</span></button>
    <input id="open-file" type="file" accept=".json,application/json" hidden>
    <button id="report-json">Report ↓</button>
    <button id="export-html" hidden>HTML ↓</button>
    <button id="leave" aria-label="Close inspector">✕</button>
  </div>
  <main>
    <div id="left">
      <div id="stage">
        <canvas id="mesh"></canvas><canvas id="overlay" aria-label="Protected surfaces in world space"></canvas>
        <div id="poseLabel"><div class="eyebrow">Diagnostic pose</div><div id="pose"></div><div id="picked"></div></div>
        <div class="controls"><button id="zoom-out" aria-label="Zoom out">−</button><button id="zoom-in" aria-label="Zoom in">+</button><button id="fit">Fit view</button></div>
        <div id="footnote">Drag to orbit · Shift-drag to pan · Scroll to zoom</div>
        <div id="scale"><span id="scale-text"></span></div>
      </div>
      <div id="transport">
        <div class="row"><div><button id="start">Start</button> <button id="safe-pose">Safe limit</button> <button id="sample">Witness</button></div>
        <output id="progress"></output></div>
        <div id="track"><div id="rail"><i id="prefix"></i><i id="limit"></i></div>
          <input id="scrub" aria-label="Diagnostic sweep fraction" type="range" min="0" max="1" step="any"></div>
        <div class="legend"><span style="--color:var(--teal)">Verified</span><span id="legend-limit" style="--color:var(--orange)">Blocked</span><span id="legend-rest" style="--color:#667b91">Unverified</span><output id="safe"></output></div>
      </div>
    </div>
    <aside>
      <div id="error" role="alert" hidden></div>
      <section>
        <div class="row"><div id="decision" role="status"></div><span id="renderer"></span></div>
        <p id="reason"></p>
      </section>
      <section>
        <div class="eyebrow" id="pair-heading">Limiting surfaces</div>
        <div id="rule"></div>
        <div class="metrics"><div><div class="eyebrow">Gap · mm</div><output id="gap" class="metric"></output></div>
        <div><div class="eyebrow">Required · mm</div><output id="required" class="metric"></output></div></div>
        <button class="pair" id="surface-a"><b>A</b><strong></strong><span></span><code></code></button>
        <button class="pair" id="surface-b"><b>B</b><strong></strong><span></span><code></code></button>
        <div id="source"></div><button id="focus">Inspect gap</button>
      </section>
      <section>
        <div class="eyebrow" id="interval-heading"></div><output id="interval"></output>
      </section>
      <section id="stats"><div><span class="eyebrow">Active rules</span><output class="stat" id="rules"></output></div>
      <div><span class="eyebrow">Queries</span><output class="stat" id="queries"></output></div></section>
    </aside>
  </main>
</div>`;
