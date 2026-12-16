"""Offline single-file HTML Lab Viewer for Clash Lab Co-Evolution runs.

Reads a `ml/lab_coevolve.py` output directory (`payoff_matrix.json`,
`bases_archive.jsonl`, `armies_archive.jsonl`, optional `replays.json`,
optional `history.json`) and generates a self-contained `<run_dir>/lab.html`
with 4 interactive tabs:
  1. MAP-Elites Base Grid (with 44x44 village canvas & hidden-trap toggle)
  2. Evolved Armies & Meta Anchors (with copy-ready troop/spell/hero recipes)
  3. Payoff Matrix (Bases x Armies heatmap + Nash weights & chosen openers)
  4. Replay Spot-Checker (HTML5 Canvas player for v1 delta ReplayTrace JSONs)
"""

from __future__ import annotations

import argparse
import json
from pathlib import Path
from typing import Any


def read_json_optional(path: Path, default: Any) -> Any:
    if not path.is_file():
        return default
    return json.loads(path.read_text(encoding="utf-8"))


def read_jsonl_optional(path: Path) -> list[dict[str, Any]]:
    if not path.is_file():
        return []
    rows: list[dict[str, Any]] = []
    with path.open("r", encoding="utf-8") as f:
        for line in f:
            line = line.strip()
            if line:
                rows.append(json.loads(line))
    return rows


def safe_embed_json(obj: Any) -> str:
    """Serialize JSON safely for inline <script> embedding (no `</script>` breakout)."""
    return json.dumps(obj, separators=(",", ":")).replace("</", "<\\/")


def load_run_bundle(run_dir: Path) -> dict[str, Any]:
    return {
        "run_name": run_dir.name,
        "matrix": read_json_optional(run_dir / "payoff_matrix.json", {}),
        "bases": read_jsonl_optional(run_dir / "bases_archive.jsonl"),
        "armies": read_jsonl_optional(run_dir / "armies_archive.jsonl"),
        "replays": read_json_optional(run_dir / "replays.json", []),
        "history": read_json_optional(run_dir / "history.json", []),
    }


HTML_TEMPLATE = r"""<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1">
<title>Clash Lab · Co-Evolution Dashboard</title>
<style>
*{box-sizing:border-box}
:root{--bg:#0d1419;--panel:#152028;--card:#1b2a34;--line:#2b3e4b;--ink:#eaf2f5;--muted:#93aab6;--gold:#f7c96b;--teal:#5eead4;--green:#4ade80;--amber:#fbbf24;--red:#f87171;--violet:#c084fc}
body{margin:0;background:var(--bg);color:var(--ink);font:14px/1.45 system-ui,-apple-system,Segoe UI,sans-serif}
header{background:linear-gradient(180deg,#15232d,var(--bg));border-bottom:1px solid var(--line);padding:18px 24px 12px}
.wrap{max-width:1360px;margin:0 auto}
.kicker{font-size:11px;font-weight:700;letter-spacing:.14em;color:var(--gold);text-transform:uppercase}
h1{margin:4px 0 6px;font-size:26px;letter-spacing:-.5px}
.sub{color:var(--muted);margin:0 0 14px;font-size:13px}
.stats{display:flex;flex-wrap:wrap;gap:10px;margin-bottom:14px}
.stat{background:var(--panel);border:1px solid var(--line);border-radius:10px;padding:8px 14px;min-width:135px}
.stat span{display:block;font-size:11px;color:var(--muted);text-transform:uppercase;letter-spacing:.08em}
.stat strong{font-size:18px;color:var(--ink);font-variant-numeric:tabular-nums}
.tabs{display:flex;gap:8px;flex-wrap:wrap}
.tab{background:var(--panel);border:1px solid var(--line);color:var(--muted);padding:8px 16px;border-radius:9px 9px 0 0;cursor:pointer;font-weight:600;font-size:13px}
.tab.active{background:var(--card);color:var(--gold);border-color:var(--gold);border-bottom-color:var(--card)}
main{max-width:1360px;margin:0 auto;padding:20px 24px 48px}
.pane{display:none}.pane.active{display:block}
.split{display:grid;grid-template-columns:1.1fr 1fr;gap:20px;align-items:start}
@media(max-width:960px){.split{grid-template-columns:1fr}}
.panel{background:var(--panel);border:1px solid var(--line);border-radius:12px;padding:16px}
.filters{display:flex;gap:8px;flex-wrap:wrap;margin-bottom:12px;align-items:center}
button,select{font:inherit;background:var(--card);color:var(--ink);border:1px solid var(--line);border-radius:7px;padding:6px 11px;cursor:pointer}
button:hover,select:hover{border-color:var(--gold)}
button.active{background:#273a47;border-color:var(--gold);color:var(--gold)}
.grid{display:grid;grid-template-columns:repeat(auto-fill,minmax(215px,1fr));gap:10px;max-height:740px;overflow:auto;padding-right:4px}
.card{background:var(--card);border:1px solid var(--line);border-radius:10px;padding:11px;cursor:pointer;transition:border-color .15s}
.card:hover,.card.sel{border-color:var(--gold);box-shadow:0 0 0 1px rgba(247,201,107,.35)}
.badge{display:inline-block;padding:2px 7px;border-radius:99px;font-size:11px;font-weight:700;text-transform:uppercase;letter-spacing:.05em}
.fam-procedural{background:#1d3a4d;color:#7dd3fc}
.fam-freeform{background:#2f2249;color:#d8b4fe}
.fam-diagonal{background:#183a34;color:#5eead4}
.fam-anchor{background:#423118;color:#fcd34d}
.fam-evo{background:#183b28;color:#86efac}
.kv{display:flex;justify-content:space-between;font-size:12px;color:var(--muted);margin-top:4px;font-variant-numeric:tabular-nums}
.kv b{color:var(--ink)}
canvas{width:100%;height:auto;display:block;border-radius:10px;border:1px solid var(--line);background:#0c171e}
.army-grid{display:grid;grid-template-columns:repeat(auto-fill,minmax(320px,1fr));gap:14px}
.recipe{background:#101920;border:1px solid var(--line);border-radius:8px;padding:9px 11px;font-size:12px;margin-top:8px;white-space:pre-wrap;color:#d2e2ea;font-family:ui-monospace,Consolas,monospace}
.mat-wrap{overflow:auto;border:1px solid var(--line);border-radius:10px}
table{border-collapse:collapse;width:100%;font-size:12px;font-variant-numeric:tabular-nums}
th,td{border:1px solid #22323d;padding:6px 8px;text-align:center;white-space:nowrap}
th{background:#15222b;color:var(--muted);position:sticky;top:0;z-index:2}
td.row-hdr{text-align:left;background:#131f27;font-weight:600;position:sticky;left:0;z-index:1}
.cell-btn{cursor:pointer;font-weight:700}
.controls{display:flex;gap:8px;align-items:center;flex-wrap:wrap;margin:10px 0}
input[type=range]{flex:1;min-width:160px;accent-color:var(--gold)}
.events{max-height:240px;overflow:auto;font-size:12px;border-top:1px solid var(--line);margin-top:10px;padding-top:8px}
.ev{padding:3px 0;border-bottom:1px solid #1e2d36;color:var(--muted)}.ev b{color:var(--gold)}
.toast{position:fixed;bottom:18px;right:18px;background:var(--gold);color:#111;padding:8px 14px;border-radius:8px;font-weight:700;opacity:0;pointer-events:none;transition:opacity .2s}
.toast.show{opacity:1}
</style>
</head>
<body>
<header>
  <div class="wrap">
    <div class="kicker">CLASH LAB · BASE &amp; ARMY CO-EVOLUTION</div>
    <h1 id="title">Lab Run Dashboard</h1>
    <p class="sub" id="subtitle">Offline MAP-Elites Base Archive, Universal Evolved Armies, Payoff Matrix, and Replay Spot-Checker.</p>
    <div class="stats" id="topStats"></div>
    <div class="tabs">
      <button class="tab active" data-tab="bases">1. MAP-Elites Bases</button>
      <button class="tab" data-tab="armies">2. Evolved Armies</button>
      <button class="tab" data-tab="matrix">3. Payoff Matrix</button>
      <button class="tab" data-tab="replays">4. Replay Spot-Checker</button>
    </div>
  </div>
</header>
<main>
  <section class="pane active" id="pane-bases">
    <div class="split">
      <div class="panel">
        <div class="filters" id="famFilters"></div>
        <div class="grid" id="baseCards"></div>
      </div>
      <div class="panel">
        <div class="filters" style="justify-content:space-between">
          <div><strong id="selBaseTitle">Select a base</strong> <span id="selBaseBadge"></span></div>
          <div style="display:flex;gap:6px">
            <button id="toggleHidden" class="active">Show Hidden Traps/Teslas</button>
            <button id="copyBaseJson">Copy Layout JSON</button>
          </div>
        </div>
        <canvas id="baseCanvas" width="792" height="792"></canvas>
        <div id="baseDetails" style="margin-top:10px"></div>
      </div>
    </div>
  </section>

  <section class="pane" id="pane-armies">
    <div class="filters" id="armyFilters"></div>
    <div class="army-grid" id="armyCards"></div>
  </section>

  <section class="pane" id="pane-matrix">
    <div class="panel">
      <div class="filters" style="justify-content:space-between">
        <div><strong>Bases &times; Armies Payoff Matrix</strong> <span style="color:var(--muted)">(stars / destruction% · click a cell for details)</span></div>
        <div id="matrixDetail" style="color:var(--gold);font-size:13px"></div>
      </div>
      <div class="mat-wrap" id="matrixWrap"></div>
    </div>
  </section>

  <section class="pane" id="pane-replays">
    <div class="split">
      <div class="panel">
        <div class="filters">
          <label style="color:var(--muted)">Matchup</label>
          <select id="replaySelect" style="flex:1"></select>
        </div>
        <canvas id="replayCanvas" width="792" height="792"></canvas>
        <div class="controls">
          <button id="rpPlay">Play</button>
          <button id="rpPrev">-1</button>
          <button id="rpNext">+1</button>
          <input type="range" id="rpScrub" min="0" max="0" value="0">
          <select id="rpSpeed">
            <option value="0.5">0.5x</option>
            <option value="1" selected>1x</option>
            <option value="2">2x</option>
            <option value="4">4x</option>
          </select>
        </div>
      </div>
      <div class="panel">
        <h3 id="rpHeader" style="margin:0 0 8px">Replay Info</h3>
        <div id="rpMeta"></div>
        <div class="events" id="rpEvents"></div>
      </div>
    </div>
  </section>
</main>
<div class="toast" id="toast">Copied!</div>

<script>
"use strict";
const DATA = /*LAB_DATA*/{};
const $ = id => document.getElementById(id);
const escHtml = s => String(s ?? "").replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;").replace(/"/g, "&quot;").replace(/'/g, "&#39;");
const toast = msg => { const t = $("toast"); t.textContent = msg; t.classList.add("show"); setTimeout(() => t.classList.remove("show"), 1400); };
const copyText = txt => {
  if (navigator.clipboard && navigator.clipboard.writeText) {
    navigator.clipboard.writeText(txt).then(() => toast("Copied to clipboard")).catch(() => fallbackCopy(txt));
  } else {
    fallbackCopy(txt);
  }
};
function fallbackCopy(txt) {
  try {
    const ta = document.createElement("textarea");
    ta.value = txt; ta.style.position = "fixed"; ta.style.opacity = "0";
    document.body.appendChild(ta); ta.select();
    const ok = document.execCommand("copy");
    document.body.removeChild(ta);
    toast(ok ? "Copied to clipboard" : "Copy failed");
  } catch { toast("Copy failed"); }
}

// Tabs
document.querySelectorAll(".tab").forEach(btn => {
  btn.addEventListener("click", () => {
    document.querySelectorAll(".tab").forEach(b => b.classList.remove("active"));
    document.querySelectorAll(".pane").forEach(p => p.classList.remove("active"));
    btn.classList.add("active");
    $("pane-" + btn.dataset.tab).classList.add("active");
  });
});

// Top header stats
$("title").textContent = "Clash Lab · " + (DATA.run_name || "Run");
const hist = DATA.history || [];
const lastH = hist[hist.length - 1] || {};
const bases = DATA.bases || [];
const armies = DATA.armies || [];
const replays = DATA.replays || [];
const matrix = DATA.matrix || {};

const statItems = [
  ["Rounds", hist.length],
  ["MAP-Elites Cells", bases.length],
  ["Armies (Anchors+Evo)", armies.length],
  ["Top Base Score", lastH.best_base_score != null ? lastH.best_base_score.toFixed(1) : (bases[0]?.psro_score?.toFixed?.(1) ?? "-")],
  ["Top Anchor Breaker", lastH.best_anchor_breaker != null ? "+" + lastH.best_anchor_breaker.toFixed(2) : "-"],
  ["Spot-Check Replays", replays.length],
];
$("topStats").innerHTML = statItems.map(([k, v]) => `<div class="stat"><span>${escHtml(k)}</span><strong>${escHtml(v)}</strong></div>`).join("");

// ---- Tab 1: MAP-Elites Base Grid + 44x44 Village Canvas ----
const B_SIZE = {th:4,camp:4,workshop:4,herohall:4,inferno:2,st:2,sweeper:2,bh:2,banner:2,tesla:2,bob:2};
const B_LABEL = {th:"TH",cc:"CC",mono:"MO",scatter:"SC",inferno:"IT",firespitter:"FS",st:"ST",ad:"AD",xbow:"XB",ric:"RC",mat:"MA",mgt:"MG",crafting:"CR",eagle:"EA",sweeper:"AS",tesla:"TS",wt:"WT",at:"AT",bt:"BT",mortar:"MT",bh:"BH",gs:"GS",es:"ES",ds:"DS",banner:"HR"};
const B_COLOR = {th:"#facc15",cc:"#38bdf8",mono:"#a855f7",scatter:"#f97316",inferno:"#ef4444",firespitter:"#fb7185",st:"#2dd4bf",ad:"#f43f5e",xbow:"#fb923c",ric:"#f59e0b",mat:"#ec4899",mgt:"#eab308",crafting:"#e879f9",sweeper:"#60a5fa",tesla:"#22d3ee",wt:"#818cf8",at:"#94a3b8",bt:"#fb7185",mortar:"#64748b",bh:"#94a3b8",gs:"#84cc16",es:"#c084fc",ds:"#475569",banner:"#fde047"};
let activeFam = "all", selBaseIdx = 0, showHidden = true;

function drawBaseLayout(canvas, layout, includeHidden) {
  const ctx = canvas.getContext("2d");
  const W = canvas.width, cell = W / 44;
  ctx.fillStyle = "#0e1b22";
  ctx.fillRect(0, 0, W, W);
  ctx.strokeStyle = "rgba(255,255,255,0.04)";
  ctx.lineWidth = 1;
  for (let i = 0; i <= 44; i++) {
    ctx.beginPath(); ctx.moveTo(i * cell, 0); ctx.lineTo(i * cell, W); ctx.stroke();
    ctx.beginPath(); ctx.moveTo(0, i * cell); ctx.lineTo(W, i * cell); ctx.stroke();
  }
  // Walls
  ctx.fillStyle = "#cbd5e1";
  for (const w of (layout.walls || [])) {
    const wx = Array.isArray(w) ? w[0] : w.x, wy = Array.isArray(w) ? w[1] : w.y;
    ctx.fillRect(wx * cell + 1, wy * cell + 1, cell - 2, cell - 2);
  }
  // Buildings
  ctx.textAlign = "center"; ctx.textBaseline = "middle";
  for (const b of (layout.buildings || [])) {
    if (!includeHidden && b.key === "tesla") continue;
    const sz = B_SIZE[b.key] || 3;
    const col = B_COLOR[b.key] || "#334155";
    ctx.fillStyle = col;
    ctx.globalAlpha = b.key === "tesla" ? 0.65 : 0.88;
    ctx.fillRect(b.x * cell + 1.5, b.y * cell + 1.5, sz * cell - 3, sz * cell - 3);
    ctx.globalAlpha = 1;
    ctx.strokeStyle = "#091015"; ctx.lineWidth = 1.2;
    ctx.strokeRect(b.x * cell + 1.5, b.y * cell + 1.5, sz * cell - 3, sz * cell - 3);
    const lbl = B_LABEL[b.key];
    if (lbl) {
      ctx.fillStyle = "#091015";
      ctx.font = `700 ${Math.max(9, Math.floor(sz * cell * 0.34))}px system-ui`;
      ctx.fillText(lbl, (b.x + sz / 2) * cell, (b.y + sz / 2) * cell);
    }
  }
  // Traps (2x2 traps giant/giga center at +1.0, 1x1 traps center at +0.5)
  if (includeHidden) {
    for (const tr of (layout.traps || [])) {
      const col = tr.key === "giga" ? "#f43f5e" : tr.key === "tornado" ? "#38bdf8" : tr.key === "seeking" ? "#facc15" : "#fb923c";
      const off = (tr.key === "giant" || tr.key === "giga") ? 1.0 : 0.5;
      ctx.fillStyle = col;
      ctx.beginPath();
      ctx.arc((tr.x + off) * cell, (tr.y + off) * cell, cell * (off > 0.5 ? 0.55 : 0.36), 0, Math.PI * 2);
      ctx.fill();
    }
  }
  // Spell Tower Aura Rings (Rage 5.0t purple, Invis 4.5t cyan, Poison 5.0t orange, EQ 4.7t amber)
  for (const b of (layout.buildings || [])) {
    if (b.key !== "st") continue;
    const mode = b.mode || "rage";
    const r = mode === "invis" ? 4.5 : (mode === "eq" || mode === "quake") ? 4.7 : 5.0;
    const col = mode === "invis" ? "rgba(56,189,248,0.85)" : mode === "rage" ? "rgba(192,132,252,0.85)" : mode === "poison" ? "rgba(251,146,60,0.80)" : "rgba(250,204,21,0.80)";
    const fill = mode === "invis" ? "rgba(56,189,248,0.09)" : mode === "rage" ? "rgba(192,132,252,0.10)" : mode === "poison" ? "rgba(251,146,60,0.08)" : "rgba(250,204,21,0.08)";
    ctx.save();
    ctx.fillStyle = fill;
    ctx.strokeStyle = col;
    ctx.lineWidth = 2;
    ctx.setLineDash([6, 4]);
    ctx.beginPath();
    ctx.arc((b.x + 1.0) * cell, (b.y + 1.0) * cell, r * cell, 0, Math.PI * 2);
    ctx.fill();
    ctx.stroke();
    ctx.restore();
  }
}

function renderBaseFilters() {
  const fams = ["all", ...Array.from(new Set(bases.map(b => b.family || "custom")))];
  $("famFilters").innerHTML = fams.map(f => `<button class="${f === activeFam ? "active" : ""}" data-fam="${escHtml(f)}">${escHtml(f)}</button>`).join("");
  $("famFilters").querySelectorAll("button").forEach(btn => btn.onclick = () => { activeFam = btn.dataset.fam; renderBaseFilters(); renderBaseCards(); });
}

function renderBaseCards() {
  const filtered = bases.map((b, i) => ({b, i})).filter(({b}) => activeFam === "all" || (b.family || "custom") === activeFam);
  if (!filtered.length) { $("baseCards").innerHTML = "<p style='color:var(--muted)'>No bases in archive.</p>"; return; }
  if (!filtered.some(x => x.i === selBaseIdx)) selBaseIdx = filtered[0].i;
  $("baseCards").innerHTML = filtered.map(({b, i}) => {
    const m = b.metrics || {};
    const fam = b.family || "custom";
    const cell = b.descriptor?.cell_label || m.cell_label || "cell";
    return `<div class="card ${i === selBaseIdx ? "sel" : ""}" data-idx="${i}">
      <div style="display:flex;justify-content:space-between;align-items:center;gap:6px">
        <strong style="font-size:13px">${escHtml(b.id)}</strong>
        <span class="badge fam-${escHtml(fam)}">${escHtml(fam)}</span>
      </div>
      <div style="font-size:11px;color:var(--muted);margin-top:3px">${escHtml(cell)}</div>
      <div class="kv"><span>PSRO Score</span><b>${(b.psro_score ?? m.defense_score ?? 0).toFixed(1)}</b></div>
      <div class="kv"><span>Mean / Worst ★</span><b>${(m.mean_stars ?? 0).toFixed(2)} / ${(m.worst_stars ?? 0).toFixed(2)}</b></div>
      <div class="kv"><span>Hold %</span><b>${((m.hold_rate ?? 0) * 100).toFixed(0)}%</b></div>
    </div>`;
  }).join("");
  $("baseCards").querySelectorAll(".card").forEach(c => c.onclick = () => { selBaseIdx = Number(c.dataset.idx); renderBaseCards(); renderSelectedBase(); });
  renderSelectedBase();
}

function renderSelectedBase() {
  const b = bases[selBaseIdx];
  if (!b) return;
  const m = b.metrics || {};
  const d = b.descriptor || {};
  const a = b.audit || {};
  const fam = b.family || "custom";
  $("selBaseTitle").textContent = b.id;
  $("selBaseBadge").innerHTML = `<span class="badge fam-${escHtml(fam)}">${escHtml(fam)}</span>`;
  drawBaseLayout($("baseCanvas"), b.layout || {}, showHidden);
  const bldgs = (b.layout && b.layout.buildings) || [];
  const DEF_KEYS = new Set(["th","cc","mono","scatter","firespitter","inferno","mgt","crafting","xbow","ric","mat","ad","bt","wt","at"]);
  const stSummary = bldgs.filter(x => x.key === "st").map(st => {
    const mode = st.mode || "rage";
    const sx = st.x + 1.0, sy = st.y + 1.0;
    const hit = bldgs.filter(o => {
      if (o === st || !DEF_KEYS.has(o.key)) return false;
      if (mode === "invis" && (o.key === "bt" || o.key === "wt" || o.key === "at")) return false;
      if (mode !== "invis" && o.key === "cc") return false;
      const sz = B_SIZE[o.key] || 3, bx = o.x + sz / 2, by = o.y + sz / 2;
      if (mode === "rage") {
        const hh = Math.max(1, sz - 1) * 0.5;
        return Math.hypot(Math.max(0, Math.abs(bx - sx) - hh), Math.max(0, Math.abs(by - sy) - hh)) <= 5.0;
      }
      if (mode === "invis") return Math.hypot(bx - sx, by - sy) <= 4.5;
      return Math.hypot(bx - sx, by - sy) <= 6.5;
    });
    const tags = hit.map(o => B_LABEL[o.key] || o.key.toUpperCase()).join(",");
    return `${mode.toUpperCase()}@${st.x},${st.y} (${hit.length}: ${tags || "none"})`;
  }).join(" · ") || "-";
  $("baseDetails").innerHTML = `
    <div class="kv"><span>MAP-Elites Cell</span><b>${escHtml(d.cell_label || m.cell_label || "-")}</b></div>
    <div class="kv"><span>Spell Towers</span><b>${escHtml(stSummary)}</b></div>
    <div class="kv"><span>TH Centrality / Compartments / Core Spread</span><b>${(d.th_centrality ?? 0).toFixed(1)}t / ${escHtml(d.closed_compartments ?? "-")} / ${(d.core_spread ?? 0).toFixed(1)}t</b></div>
    <div class="kv"><span>Anchor Stars vs Evolved Stars</span><b>${(m.anchor_mean_stars ?? 0).toFixed(2)}★ vs ${(m.evolved_mean_stars ?? 0).toFixed(2)}★</b></div>
    <div class="kv"><span>Hygiene Audit</span><b>${a.passed ? "PASSED" : "LEGAL ONLY"} (score ${(a.hygiene_score ?? 0).toFixed(1)})</b></div>`;
}

$("toggleHidden").onclick = () => { showHidden = !showHidden; $("toggleHidden").classList.toggle("active", showHidden); renderSelectedBase(); };
$("copyBaseJson").onclick = () => { const b = bases[selBaseIdx]; if (b?.layout) copyText(JSON.stringify(b.layout, null, 2)); };
renderBaseFilters(); renderBaseCards();

// ---- Tab 2: Evolved Armies & Meta Anchors ----
let armyFilter = "all";
function formatArmyRecipe(a) {
  const g = a.genome || {};
  const fmt = pairs => (pairs || []).map(([n, c]) => `${c}x ${n}`).join(", ") || "None";
  const heroes = (g.heroes || []).map(h => `  ${h.hero}: ${(h.equipment || []).join(" + ")} [${h.pet}]`).join("\n");
  return `TH${g.th || 17} · Warden: ${g.warden_mode || "ground"} · Tempo: ${(g.tempo_scale ?? 1).toFixed(2)}x\nTroops: ${fmt(g.troops)}\nSpells: ${fmt(g.spells)}\nSiege: ${g.siege || "-"}\nCC: ${fmt(g.cc_troops)} | ${fmt(g.cc_spells)}\nHeroes:\n${heroes}`;
}
function renderArmies() {
  $("armyFilters").innerHTML = ["all", "evolved", "anchors"].map(f => `<button class="${f === armyFilter ? "active" : ""}" data-af="${f}">${f}</button>`).join("");
  $("armyFilters").querySelectorAll("button").forEach(b => b.onclick = () => { armyFilter = b.dataset.af; renderArmies(); });
  const list = armies.filter(a => armyFilter === "all" || (armyFilter === "anchors" ? a.is_anchor : !a.is_anchor));
  $("armyCards").innerHTML = list.map((a, idx) => {
    const m = a.metrics || {};
    const recipe = formatArmyRecipe(a);
    const breaker = Number(m.anchor_breaker_bonus ?? 0);
    return `<div class="panel">
      <div style="display:flex;justify-content:space-between;align-items:center;gap:6px">
        <strong>${escHtml(a.id)}</strong>
        <span class="badge ${a.is_anchor ? "fam-anchor" : "fam-evo"}">${a.is_anchor ? "meta anchor" : "evolved"}</span>
      </div>
      <div style="font-size:11px;color:var(--muted);margin:3px 0 6px">${escHtml(a.niche_key || m.niche_key || "-")}</div>
      <div class="kv"><span>Offense / PSRO Score</span><b>${(a.psro_score ?? m.offense_score ?? 0).toFixed(1)}</b></div>
      <div class="kv"><span>Mean ★ / 3★ Rate / Dest</span><b>${(m.mean_stars ?? 0).toFixed(2)}★ / ${((m.three_star_rate ?? 0) * 100).toFixed(0)}% / ${(m.mean_destruction ?? 0).toFixed(1)}%</b></div>
      ${!a.is_anchor ? `<div class="kv"><span>Anchor-Breaker Bonus</span><b style="color:${breaker > 0 ? "var(--green)" : "var(--muted)"}">+${breaker.toFixed(2)}</b></div>` : ""}
      <div class="recipe">${escHtml(recipe)}</div>
      <div style="margin-top:8px"><button data-copy-army="${idx}">Copy Recipe</button></div>
    </div>`;
  }).join("");
  $("armyCards").querySelectorAll("[data-copy-army]").forEach(btn => btn.onclick = () => copyText(formatArmyRecipe(list[Number(btn.dataset.copyArmy)])));
}
renderArmies();

// ---- Tab 3: Payoff Matrix Heatmap ----
function cellColor(stars) {
  if (stars >= 2.75) return "rgba(248,113,113,0.34)";
  if (stars >= 2.0) return "rgba(251,191,36,0.28)";
  if (stars >= 1.2) return "rgba(94,234,212,0.20)";
  return "rgba(74,222,128,0.30)";
}
function renderMatrix() {
  const mb = matrix.bases || [], ma = matrix.armies || [], cells = matrix.cells || [];
  if (!mb.length || !ma.length) { $("matrixWrap").innerHTML = "<p style='padding:14px;color:var(--muted)'>No payoff matrix data.</p>"; return; }
  const wb = matrix.nash_base_weights || [], wa = matrix.nash_army_weights || [];
  let html = "<table><thead><tr><th>Base (Family · Nash w)</th>";
  ma.forEach((a, ai) => {
    const w = wa[ai] != null ? `<br><small>w=${(wa[ai] * 100).toFixed(0)}%</small>` : "";
    html += `<th title="${escHtml(a.niche_key)}">${escHtml(a.id)}${a.is_anchor ? " ★" : ""}${w}</th>`;
  });
  html += "<th>Def Score</th></tr></thead><tbody>";
  mb.forEach((b, bi) => {
    const w = wb[bi] != null ? ` · w=${(wb[bi] * 100).toFixed(0)}%` : "";
    html += `<tr><td class="row-hdr">${escHtml(b.id)} <span class="badge fam-${escHtml(b.family)}">${escHtml(b.family)}</span><small style="color:var(--muted)">${w}</small></td>`;
    ma.forEach((a, ai) => {
      const c = cells[bi]?.[ai];
      if (!c) { html += "<td>-</td>"; return; }
      html += `<td class="cell-btn" data-bi="${bi}" data-ai="${ai}" style="background:${cellColor(c.stars)}">${c.stars.toFixed(1)}★<br><small style="color:var(--muted)">${c.destruction.toFixed(0)}%</small></td>`;
    });
    html += `<td><strong>${b.defense_score.toFixed(1)}</strong></td></tr>`;
  });
  html += "</tbody></table>";
  $("matrixWrap").innerHTML = html;
  $("matrixWrap").querySelectorAll(".cell-btn").forEach(td => td.onclick = () => {
    const bi = Number(td.dataset.bi), ai = Number(td.dataset.ai), c = cells[bi][ai];
    $("matrixDetail").textContent = `${mb[bi].id} vs ${ma[ai].id}: ${c.stars.toFixed(2)}★ (${c.destruction.toFixed(1)}%, ${c.time_s.toFixed(0)}s) · Opener: ${c.chosen_plan_label} · Trap dmg: ${c.trap_damage.toFixed(0)}`;
  });
}
renderMatrix();

// ---- Tab 4: Replay Spot-Checker (v1 Delta ReplayTrace Canvas Player) ----
let rpFrames = [], rpIdx = 0, rpPlaying = false, rpTimer = null, rpCur = null;

function decodeReplay(rec) {
  const tr = rec.trace || {};
  const udefs = new Map();
  for (const [id, name, flags, maxHp] of (tr.unit_defs || [])) {
    udefs.set(id, {name, isDef: !!(flags & 1), isAir: !!(flags & 2), isHero: !!(flags & 4), maxHp});
  }
  const bHp = new Map();
  for (const b of (tr.buildings || [])) bHp.set(b.id, b.max_hp);
  const deadWalls = new Set();
  const trigTraps = new Set();
  let curDest = 0, curStars = 0;
  const decoded = [];
  const allEvents = [];
  for (const f of (tr.frames || [])) {
    if (f.destruction != null) curDest = f.destruction;
    if (f.stars != null) curStars = f.stars;
    for (const [bid, hp] of (f.b_hp || [])) bHp.set(bid, hp);
    for (const wi of (f.w_dead || [])) deadWalls.add(wi);
    for (const ti of (f.traps_triggered || [])) trigTraps.add(ti);
    for (const ev of (f.events || [])) allEvents.push({t: f.t, ...ev});
    const units = (f.units || []).map(u => {
      const def = udefs.get(u[0]) || {name: "Unit", isDef: false, isAir: false, isHero: false, maxHp: 1000};
      let tx = null, ty = null, invis = false, maxHp = def.maxHp;
      if (u.length === 5) { invis = !!u[4]; }
      else if (u.length === 6) { tx = u[4]; ty = u[5]; }
      else if (u.length === 7) { tx = u[4]; ty = u[5]; invis = !!u[6]; }
      else if (u.length >= 8) { tx = u[4]; ty = u[5]; invis = !!u[6]; maxHp = u[7]; }
      return {...def, id: u[0], x: u[1], y: u[2], hp: u[3], maxHp, tx, ty, invis};
    });
    decoded.push({
      t: f.t, destruction: curDest, stars: curStars,
      bHp: new Map(bHp), deadWalls: new Set(deadWalls), trigTraps: new Set(trigTraps),
      units, fields: f.fields || [], projectiles: f.projectiles || []
    });
  }
  return {rec, tr, frames: decoded, allEvents};
}

function drawReplayFrame() {
  if (!rpCur || !rpFrames.length) return;
  const f = rpFrames[rpIdx], tr = rpCur.tr;
  const canvas = $("replayCanvas"), ctx = canvas.getContext("2d");
  const W = canvas.width, cell = W / 44;
  ctx.fillStyle = "#0e1b22"; ctx.fillRect(0, 0, W, W);

  // Walls
  (tr.walls || []).forEach((w, wi) => {
    if (f.deadWalls.has(wi)) return;
    ctx.fillStyle = "#94a3b8";
    ctx.fillRect(w[0] * cell + 1, w[1] * cell + 1, cell - 2, cell - 2);
  });

  // Buildings (ReplayTrace emits top-left village coordinates b.x, b.y)
  for (const b of (tr.buildings || [])) {
    const hp = f.bHp.get(b.id) ?? b.max_hp;
    const alive = hp > 0.5;
    const x0 = b.x * cell, y0 = b.y * cell;
    ctx.fillStyle = !alive ? "#1e293b" : b.is_th ? "#facc15" : b.is_cc ? "#38bdf8" : b.is_defense ? "#f97316" : "#475569";
    ctx.globalAlpha = alive ? 0.85 : 0.35;
    ctx.fillRect(x0 + 1, y0 + 1, b.w * cell - 2, b.h * cell - 2);
    ctx.globalAlpha = 1;
    if (alive && hp < b.max_hp) {
      const frac = Math.max(0, Math.min(1, hp / Math.max(1, b.max_hp)));
      ctx.fillStyle = "#091015"; ctx.fillRect(x0 + 2, y0 + 2, b.w * cell - 4, 4);
      ctx.fillStyle = frac > 0.5 ? "#4ade80" : frac > 0.25 ? "#fbbf24" : "#f87171";
      ctx.fillRect(x0 + 2, y0 + 2, (b.w * cell - 4) * frac, 4);
    }
  }

  // Traps
  for (const trp of (tr.traps || [])) {
    const popped = f.trigTraps.has(trp.id);
    ctx.strokeStyle = popped ? "#ef4444" : "rgba(251,146,60,0.45)";
    ctx.lineWidth = popped ? 2 : 1;
    ctx.beginPath(); ctx.arc(trp.x * cell, trp.y * cell, cell * 0.35, 0, Math.PI * 2); ctx.stroke();
  }

  // Spell fields
  const F_COL = {invis:"rgba(148,163,184,0.28)",rage:"rgba(192,132,252,0.28)",freeze:"rgba(56,189,248,0.32)",heal:"rgba(250,204,21,0.25)",overgrowth:"rgba(74,222,128,0.32)",poison:"rgba(249,115,22,0.30)",clone:"rgba(94,234,212,0.28)"};
  for (const [kind, fx, fy, fr] of f.fields) {
    ctx.fillStyle = F_COL[kind] || "rgba(255,255,255,0.18)";
    ctx.beginPath(); ctx.arc(fx * cell, fy * cell, fr * cell, 0, Math.PI * 2); ctx.fill();
  }

  // Projectiles
  for (const p of f.projectiles) {
    const hasKind = typeof p[0] === "string";
    const [x0, y0, x1, y1, prog] = hasKind ? p.slice(1) : p;
    const px = x0 + (x1 - x0) * prog, py = y0 + (y1 - y0) * prog;
    ctx.strokeStyle = hasKind && p[0] === "fireball" ? "#fb923c" : "rgba(254,240,138,0.65)";
    ctx.lineWidth = hasKind && p[0] === "fireball" ? 3 : 1.5;
    ctx.beginPath(); ctx.moveTo(x0 * cell, y0 * cell); ctx.lineTo(px * cell, py * cell); ctx.stroke();
  }

  // Units
  for (const u of f.units) {
    const r = u.isHero ? cell * 0.52 : u.isAir ? cell * 0.38 : cell * 0.30;
    ctx.globalAlpha = u.invis ? 0.38 : 0.95;
    ctx.fillStyle = u.isDef ? "#f43f5e" : u.isHero ? "#facc15" : u.isAir ? "#38bdf8" : "#4ade80";
    ctx.beginPath(); ctx.arc(u.x * cell, u.y * cell, r, 0, Math.PI * 2); ctx.fill();
    ctx.strokeStyle = "#091015"; ctx.lineWidth = 1.2; ctx.stroke();
    ctx.globalAlpha = 1;
  }

  $("rpScrub").value = rpIdx;
  $("rpHeader").textContent = `${rpCur.rec.base_id} vs ${rpCur.rec.army_id}`;
  $("rpMeta").innerHTML = `
    <div class="kv"><span>Reason</span><b>${escHtml(rpCur.rec.reason)}</b></div>
    <div class="kv"><span>Clock</span><b>${f.t.toFixed(2)}s / ${(tr.duration_s ?? 180).toFixed(1)}s</b></div>
    <div class="kv"><span>Live Score</span><b>${f.stars}★ · ${f.destruction.toFixed(1)}%</b></div>
    <div class="kv"><span>Final Result</span><b>${rpCur.rec.stars}★ · ${rpCur.rec.destruction.toFixed(1)}%</b></div>
    <div class="kv"><span>Active Units</span><b>${f.units.length}</b></div>`;
}

function stopReplay() { rpPlaying = false; $("rpPlay").textContent = "Play"; if (rpTimer) { clearInterval(rpTimer); rpTimer = null; } }
function loadReplay(idx) {
  stopReplay();
  if (!replays[idx]) return;
  rpCur = decodeReplay(replays[idx]);
  rpFrames = rpCur.frames;
  rpIdx = 0;
  $("rpScrub").max = Math.max(0, rpFrames.length - 1);
  $("rpEvents").innerHTML = rpCur.allEvents.map(e => `<div class="ev"><b>${e.t.toFixed(1)}s</b> [${escHtml(e.kind)}] ${escHtml(e.label)}</div>`).join("") || "<div class='ev'>No milestone events recorded.</div>";
  drawReplayFrame();
}

if (replays.length) {
  $("replaySelect").innerHTML = replays.map((r, i) => `<option value="${i}">${escHtml(r.reason)}: ${escHtml(r.base_id)} vs ${escHtml(r.army_id)} (${r.stars}★ ${r.destruction.toFixed(0)}%)</option>`).join("");
  $("replaySelect").onchange = e => loadReplay(Number(e.target.value));
  $("rpScrub").oninput = e => { rpIdx = Number(e.target.value); drawReplayFrame(); };
  $("rpPrev").onclick = () => { stopReplay(); rpIdx = Math.max(0, rpIdx - 1); drawReplayFrame(); };
  $("rpNext").onclick = () => { stopReplay(); rpIdx = Math.min(Math.max(0, rpFrames.length - 1), rpIdx + 1); drawReplayFrame(); };
  $("rpPlay").onclick = () => {
    if (rpPlaying) { stopReplay(); return; }
    if (rpIdx >= rpFrames.length - 1) rpIdx = 0;
    rpPlaying = true; $("rpPlay").textContent = "Pause";
    const stepMs = Math.max(25, Math.round(250 / Number($("rpSpeed").value)));
    rpTimer = setInterval(() => {
      if (rpIdx < rpFrames.length - 1) { rpIdx++; drawReplayFrame(); } else { stopReplay(); }
    }, stepMs);
  };
  $("rpSpeed").onchange = () => { if (rpPlaying) { stopReplay(); $("rpPlay").click(); } };
  loadReplay(0);
} else {
  $("rpHeader").textContent = "No replays recorded in this run.";
}
</script>
</body>
</html>
"""


def render_lab_html(run_dir: Path, out_path: Path | None = None) -> Path:
    bundle = load_run_bundle(run_dir)
    payload = safe_embed_json(bundle)
    html = HTML_TEMPLATE.replace("/*LAB_DATA*/{}", payload, 1)
    target = out_path if out_path is not None else (run_dir / "lab.html")
    target.parent.mkdir(parents=True, exist_ok=True)
    target.write_text(html, encoding="utf-8", newline="\n")
    return target


def main(argv: list[str] | None = None) -> None:
    ap = argparse.ArgumentParser(description="Build offline lab.html viewer for a Clash Lab run")
    ap.add_argument("run_dir", help="Path to a ml/lab_coevolve.py output directory")
    ap.add_argument("--out", default=None, help="Optional explicit HTML output path")
    args = ap.parse_args(argv)
    out = render_lab_html(Path(args.run_dir), Path(args.out) if args.out else None)
    print(f"Wrote {out}")


if __name__ == "__main__":
    main()
