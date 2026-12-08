# Example 10: a live dashboard, served by http-nu and fed by a live query.
#
#   machines/gateway --POST /readings--> http-nu + cbl --> scores --live query--> /events (SSE) --> browser
#
# This is the dashboard for example 7 (machine telemetry). Everything that touches Couchbase Lite
# lives in this one process:
#
#   POST /readings   a batch of readings: written with `cbl doc import`, then ONE query averages each
#                    machine's last 30 seconds and asks the ONNX model for a failure risk with
#                    PREDICTION(); the scores are stored in their own collection
#   GET  /events     Server-Sent Events fed by `cbl watch --query` over the scores: the browser gets
#                    a new set of rows each time a score changes. No polling.
#   GET  /           the page: a bar and a sparkline per machine, and a banner when one is risky
#
# `--heartbeat` matters here: a browser that closes the page ends the stream, and a watcher that is
# not producing anything would never notice. With a heartbeat it writes, finds out, and stops.
#
# Run it (the enterprise edition of the plugin, and http-nu 0.19 or later, which embeds the same
# nushell version as the plugin, 0.117), from the repository root:
#
#   http-nu --plugin path/to/nu_plugin_cbl.exe 127.0.0.1:3003 examples/10-dashboard/dashboard.nu
#
# then open http://127.0.0.1:3003 and, in another terminal, send it readings:
#
#   nu examples/10-dashboard/feed.nu            (press-03 starts to overheat after 30 seconds)
#
# The data goes to ./example-data/dashboard (DASH_DATA) and is deleted at start.

let dir = ($env.DASH_DATA? | default "./example-data/dashboard")
let model = "examples/07-machine-telemetry/model.onnx"   # relative to where you run http-nu

# --- Setup (runs once, when the script loads) ---------------------------------------------------

rm -rf $dir
mkdir $dir
cbm-env register cbl dash $dir | ignore
cbm-env use cbl dash | ignore
cbl collection create plant readings | ignore
cbl collection create plant scores | ignore

# --- The page -----------------------------------------------------------------------------------

let page = r#'<!doctype html>
<meta charset="utf-8"><title>Plant dashboard</title>
<style>
 body{font:16px system-ui;max-width:46rem;margin:2rem auto;background:#12141c;color:#dde}
 h1{font-weight:500} #banner{padding:.7rem 1rem;border-radius:8px;background:#5a1e24;display:none;margin:1rem 0}
 .m{display:grid;grid-template-columns:7rem 1fr 4rem 9rem;gap:1rem;align-items:center;margin:.8rem 0}
 .bar{height:14px;background:#262a38;border-radius:7px;overflow:hidden}.bar i{display:block;height:100%;background:#4cc38a;transition:width .4s}
 .risky .bar i{background:#e5484d} small{color:#889} svg{width:9rem;height:28px}
 polyline{fill:none;stroke:#78c8ff;stroke-width:1.5}
</style>
<h1>Plant dashboard</h1><div id="banner"></div><div id="rows"></div>
<small id="status">connecting...</small>
<script>
const history = {}, rows = document.getElementById("rows"), banner = document.getElementById("banner");
const src = new EventSource("/events");
src.onopen = () => document.getElementById("status").textContent = "live: a new row arrives when a score changes";
src.onerror = () => document.getElementById("status").textContent = "disconnected";
src.addEventListener("scores", e => {
  const list = JSON.parse(e.data);
  for (const r of list) { (history[r.machine] = history[r.machine] || []).push(r.risk); history[r.machine] = history[r.machine].slice(-40); }
  rows.innerHTML = list.map(r => {
    const h = history[r.machine], pts = h.map((v, i) => (i * 220 / 39).toFixed(1) + "," + (26 - v * 24).toFixed(1)).join(" ");
    return `<div class="m ${r.risk > 0.5 ? "risky" : ""}"><b>${r.machine}</b><div class="bar"><i style="width:${Math.round(r.risk * 100)}%"></i></div>
      <span>${r.risk.toFixed(2)}</span><svg viewBox="0 0 220 28"><polyline points="${pts}"/></svg></div>`;
  }).join("");
  const bad = list.filter(r => r.risk > 0.5);
  banner.style.display = bad.length ? "block" : "none";
  banner.textContent = bad.map(r => r.machine + ": failure risk " + r.risk.toFixed(2) + ", schedule maintenance").join(" / ");
});
</script>'#

# --- Scoring ------------------------------------------------------------------------------------

# nushell unloads a plugin that has been idle for a few seconds, and a registered model lives in the
# plugin process: so the model is registered again before each use (a no-op when it is still there).
def ensure-model [] {
    try { cbl prediction register machine_risk --onnx $model | ignore }
}

# Stores a batch of readings, then scores each machine on its last 30 seconds.
def ingest [readings: list] {
    ensure-model
    $readings | each { |r| $r | insert id $"($r.machine)-($r.ts)" } | cbl doc import -d dash --path $dir -s plant -c readings | ignore
    let cut = (($readings | get ts | math max) - 30)
    let scores = (cbl query $"SELECT machine, AVG\(temp\) AS temp_avg, AVG\(vib\) AS vib_avg, PREDICTION\(machine_risk, {'input': [AVG\(temp\), AVG\(vib\), MAX\(vib\)]}\).score AS risk FROM plant.readings WHERE ts > ($cut) GROUP BY machine" -d dash --path $dir)
    let scores = if ($scores | describe | str starts-with "record") { [$scores] } else { $scores }
    for s in $scores {
        let doc = {machine: $s.machine, risk: ($s.risk | math round --precision 2), temp_avg: ($s.temp_avg | math round --precision 1), vib_avg: ($s.vib_avg | math round --precision 2)}
        cbl doc upsert $s.machine $doc -d dash --path $dir -s plant -c scores | ignore
    }
    $scores | length
}

# --- The server ---------------------------------------------------------------------------------

{|req|
    match [$req.method $req.path] {
        ["GET" "/"] => ($page | metadata set --content-type "text/html")
        ["GET" "/events"] => {
            cbl watch -d dash --path $dir -s plant -c scores --heartbeat 15sec --query 'SELECT machine, risk, temp_avg, vib_avg FROM plant.scores ORDER BY machine'
                | where { |e| $e.type == "results" and ($e.rows | is-not-empty) }
                | each { |e| {event: "scores", data: ($e.rows | to json --raw)} }
                | to sse
        }
        ["POST" "/readings"] => {
            let scored = (ingest ($in | from json))
            {scored: $scored}
        }
        _ => ({error: "not found"} | metadata set { merge {'http.response': {status: 404}} })
    }
}
