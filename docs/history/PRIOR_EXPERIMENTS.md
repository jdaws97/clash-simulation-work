# Prior Experiments and Retired Subsystems

This document preserves the concrete findings, quantitative measurements, and architectural lessons from subsystems retired during the November 2026 repository cleanup. Full original logs remain archived alongside this summary in `docs/history/`.

> **Evidence boundary:** All simulator measurements below are dated synthetic or partial-observation experiments on the stated engine/data baseline; none should be treated as general real-game calibration beyond their documented scope.

---

## 1. `vision/` — Burn ML Video Detector & Full-Attack Reconstruction (V0–V5)

**Archived full record:** [VISION_PLAN.md](VISION_PLAN.md) · **Status:** Retired (`vision/` workspace deleted)

### Setup
- Isolated Rust Cargo workspace (`vision/`, ~8k LOC) using **Burn 0.22.1** (CUDA 12.6 on RTX 4090 for training/inference; `flex` backend for CPU tests) so the core simulator workspace stayed zero-dependency.
- Trained small **CenterNet-style 44-class detectors** (`det-v2`, `det-v3`, `det-v4`) on crops of 12 digitized reference screenshots (`rb10` and `t18d` held out). `det-v3` added copy-paste sprite synthesis across building levels.

### Key Quantitative Results (2026-10-26 / 2026-10-27)
- **Held-out screenshots (36 px/tile, threshold 0.3):** `det-v3` reached 79% defense recall / 59% precision, 89% other-building recall, and 92% wall recall. Full-layout snapping (`layout-eval`) hit 82/94 buildings and 314/323 walls on held-out `rb10`, and 60/93 buildings / 265/300 walls on zoomed-in TH18 `t18d` (missed the V2 gate of ≥95% defense recall within 1 tile). `det-v4` (16k steps vs 8k) overfit and regressed held-out recall.
- **Real video keyframes (`gold-eval`, 115 buildings across 3 keyframes including Patman2013):** `det-v3` achieved **91% building recall within 1 tile** and **98% class accuracy (of found)** at threshold 0.2 (85% recall / 99% class accuracy at threshold 0.3).
- **TH inference from sprite levels:** 14/14 correct on labeled screenshots (10 TH16, 4 TH18).
- **Full-attack video replay on 18 TH18 attacks (`WRFPgMQfRmI`):**
  - End-to-end chain (`clash-vision deploys` → `export-replay` → `clash fidelity observed`, 6 seeds, TH18 caps, no traps, empty CC, 4 assumed defending heroes) initially averaged **49.5% simulated destruction** (mean curve MAE 18.3 pp) vs **98.6% real** (12/18 three-stars).
  - After switching to army-bar hero times + `--auto-abilities`, reconstructed human drops reached **~69% simulated destruction** (68.8% baseline, MAE 13.4 pp) vs **98.6% real**.
  - Running the simulator's *own* playbook planner (`clash fidelity planner`) on the exact same stitched bases and armies achieved **94.0% mean destruction / 58% 3-star rate** vs **98.6% / 67% real** — proving the bottleneck was video drop reconstruction rather than gross unit-stat errors.

### Why Reconstruction Fell Short (~69% vs 98.6%)
1. **Stitched-base omissions:** ~25% of base buildings were missed or mis-stitched across zoomed/panned frames; building modes (e.g., X-Bow ground vs air) were unobserved.
2. **Noisy tap/spell localization:** 89/200 spell casts fell back to assumed positions; several Healer/Warden taps landed in impossible interior tiles. Snapping spells onto the Warden only moved mean final from 68.8% → 69.9%.
3. **Warden survival & pathing divergence:** Real Warden median lifetime was **131 s** (staying ≥95% HP in 13/16 attacks at 60 s), while the simulated Warden died at a median **44 s** (only 6/18 alive at 60 s) after turning inward into core X-Bows/Firespitters while Healers lagged.
4. **Unobserved defense state:** Defending hero rosters/levels, exact Clan Castle contents, hidden traps, and hero ability timing remained assumed. A health-bar/level-badge tracker (`hero-track`) failed because the real Warden rarely took damage and thus rarely displayed his health bar.

---

## 2. `clash-vidmine` — HUD Template Matching, VA1/VA2 & Attack Tempo

**Archived full records:** [ACTION_TIMELINES.md](ACTION_TIMELINES.md) · [ACTION_RECORDS.md](ACTION_RECORDS.md) · [VIDEO_TEMPO.md](VIDEO_TEMPO.md) · [VIDEO_SHOTLIST.md](VIDEO_SHOTLIST.md) · **Status:** Retired (`clash-vidmine` crate and 1,734 template files deleted)

### Key Findings
- **VA1 (230 saved Patman attacks, 12 videos, 11,008 crops):** Clustered portraits into 822 slot + 280 army RGB templates (`va1-slots/`, `va1-army/`). On a frozen 200-crop holdout, army crops hit 95.3% precision (20.6% abstention, 77.9% recall of identifiable crops), while slot crops suffered **80.6% abstention** (83.3% precision on just 18 named samples).
- **VA2 (`WRFPgMQfRmI`, 10 fps + 60 fps burst refinement):** Against partial manual count-loss labels on attacks 1, 6, and 18 (147 labeled actions):
  - **Troops:** 85.3% precision / **76.4% recall** (81/106).
  - **Spells:** 76.9% precision / **74.1% recall** (20/27).
  - **Siege, hero deploys, hero abilities:** **0% recall** (0/14; portrait scrolling, grass bleed, and grey-card flicker confounded hero state).
  - **Timing accuracy:** ~0.10 s median point-time error on the narrowest brackets, but only 46/101 matches had brackets ≤0.3 s.
  - **Drop positions failed:** Only 4/7 manual markers produced any proposal, with **75.3 px median error** and no valid absolute-tile registration. Replay drafts failed layout admission.
- **Attack Tempo Benchmark (`VIDEO_TEMPO.md`, 324 timing-usable video attacks vs 3,520 native sim battles):**
  - Real video attacks (TH16 estimate cohort, n=90) had median destruction **41% at 60 s**, median time to 50% of **69.2 s** (all videos), time to 90% of **119.1 s**, and **last detected deployment at 98.8–99.8 s** (89.1% still deploying past 60 s, 62.8% past 90 s).
  - The playbook simulator (TH16 → TH16, r8) was **+17 pp ahead at 60 s** (58% vs 41%), reached 50% **14.5 s earlier**, reached 90% **24.8 s earlier**, and **finished its last deployment ~42 s earlier** (**56.7 s vs 98.8 s**), ending failed attacks at median ~120–124 s (offense exhausted) vs ~173 s in real logs.
- **What was kept:** Frame-by-frame empirical timing constants (`0.133 s` held-deploy cadence, spell tap serialization) remain preserved in [VIDEO_MEASUREMENTS.md](../VIDEO_MEASUREMENTS.md) and `crates/clash-engine/src/params.rs`.

---

## 3. Screenshot Digitizer (`clash-dataimport/src/digitize/`)

**Archived full records:** [BUILDER_SCREENSHOTS.md](BUILDER_SCREENSHOTS.md) · **Status:** Retired (`digitize/` module and `data/source/builder-bases/` deleted)

- Native Rust port (3,750 LOC, zero external dependencies, custom PNG/PPM decoder in `clash-layout::render`) of the Python screenshot-to-layout pipeline (`digitize.py`, `grid_overlay.py`, `complete_digitized.py`).
- Fitted isometric village grids from anchor points (`fit`, `refine`, `lattice` harmonic fitting), detected wall runs via fixed color masks (`legacy`, `pale`, `bright`, `gold`, `dark`, `cyan`), proposed building pads via cyan lower-V footprints, and completed/repaired layouts with explicit assumption receipts (`complete`, `finish`, `repair`, `symmetry`, `merge`, `seed`).
- **Verification result:** Reproduced all 14 committed reference layouts (`rb01`–`rb10`, `r18a`–`r18d`) exactly under historical geometry flags and reproduced all 807 saved wall candidates on `t18a`. Retired because manual/semi-manual screenshot digitization was superseded by generated/structured layouts and direct battle-log / JSON workflows, while `clash-layout::render` remains available for rendering.

---

## 4. Playbook Harvesting & Citation Queue (`clash-playbook-tools`)

**Archived full records:** [PLAYBOOK_PIPELINE.md](PLAYBOOK_PIPELINE.md) · [MOVES.md](MOVES.md) · [MOVE_LIBRARY_DESIGN.md](MOVE_LIBRARY_DESIGN.md) · [PB1A.md](PB1A.md) · [PB1B.md](PB1B.md) · [playbook-extraction.md](playbook-extraction.md) · [playbook-consolidation.md](playbook-consolidation.md) · [playbook-completion.md](playbook-completion.md) · **Status:** Retired (`moves check` inlined into `clash-cli`; 3.5k-LOC harvesting crate deleted)

- Implemented YouTube video discovery (`harvest`), caption normalization (`transcript` for json3/timedtext XML), LLM extraction/consolidation/completion prompt queues, and 4-line window citation verification (`verify`, `consolidate`, `complete`, `gaps`) against gitignored `local/sources/transcripts/`.
- Produced the 11 committed production playbooks (`data/source/playbooks/*.json`) and the M1 move registry (`data/source/moves/{library,occurrences,roles}.json`, 754 mapped occurrences).
- Because all actual move-library validation and lossless lowering already lived in `crates/clash-plans/src/moves/`, only the ~100-LOC `clash playbook moves check` CLI wrapper was kept (inlined in `clash-cli`) to preserve the offline verification gate (`scripts/verify.sh`).

---

## 5. Fidelity Calibration & Battle-Log Replay (`clash-fidelity`)

**Archived full records:** [FIDELITY_RESULTS.md](FIDELITY_RESULTS.md) · [FIDELITY_RUST.md](FIDELITY_RUST.md) · [FIDELITY_RF1.md](FIDELITY_RF1.md) · **Status:** Retired (`clash-fidelity` crate deleted; `meta-calibration-r8.json` and `baselab-calibration.json` retained for `clash-scoring`)

### Key Findings (2026-10-26 / 2026-10-27)
- **Exact recorded attack replay (`2026-10-21-maroon-machine.json`):** With exact base, levels, traps, and share-code army, the simulator tracked the real destruction curve within **2–4 percentage points**, clearing 5/6 seeds at raw strength (1.0) vs 1/6 at r8 (which scaled Dragons down to 0.83).
- **22-defense held-out CV on user's TH16 base (20 seeds, r8 prior, full visible scouting):**
  - Baseline: **55.9% sim 3★** vs **68.2% real**, Brier **0.2225** (constant predictor 0.219), destruction MAE **7.22** (constant 8.17).
  - Oracle side choice (best of candidates) raised sim 3★ to **68.2%** (Brier 0.218, MAE 6.1), showing the gap on known defenses was mainly attacker plan quality / side selection rather than hidden-trap knowledge.
- **Human-style attacker lanes (HA1 / HA2):**
  - **HA1 (reactive surplus spells, 0.5 s delay) — Rejected:** Lowered 3★ rate (55.9% → 53.2%), worsened MAE (7.22 → 7.43), and failed to fix the tempo gap (still stopped deploying around 60 s).
  - **HA2 (army-fitted recipes) — Merged:** Picked complete recipes the army could actually execute and added a main-first Dragon recipe; moved CV to **56.1% 3★**, Brier **0.2190**, MAE **6.79** (first run marginally beating constant predictor on Brier).
- **Public meta calibration refits (`meta-fit`, r8 vs r9 vs r10):**
  - **r8** (historical Python fit scaling meta builds from 0.83 Dragons to 1.20 Root Rider/Thrower) stayed the default for `clash-scoring`.
  - **r9** (refitted on 10 public ranked TH16 transcriptions) degraded CV (50.7% 3★, Brier 0.288, MAE 8.81) because 5/10 transcribed layouts had empty defending hero rosters, making the pool too easy and pulling fitted strengths down.
  - **r10** (refitted after imputing modal defending heroes) moved strengths back toward r8 (Dragons 0.78, Root Rider 1.05–1.15) but still trailed r8 on the user's own base (51.6% 3★, Brier 0.283, MAE 9.02) due to r8 having seen the user's layout in its original pool.
- **Diagnostics D4 / D5 & Re-target research R1:** Failed sim attacks ended because the army died (median ~120 s vs 173 s real), not clock timeout. Largest sensitivities: removing re-target waits (+14–25 pp 3★, rejected by R1 since CoC patch notes confirm unit-specific first-attack/re-target delays), defending hero damage (+12 pp), skill quantile (+25 pp), full scouting (+11 pp).

---

## 6. Prior TH16 & TH17 Base-Search Lessons

**Archived full records:** [BASE_PROOF.md](BASE_PROOF.md) · [BASE_SEARCH_RUST_DESIGN.md](BASE_SEARCH_RUST_DESIGN.md) · **Local experiment logs:** `local/war-codex/report.md`, `local/th17-bases/`

### TH16 Lessons (`BASE_PROOF.md` & `war-codex`)
1. **The starting-layout generator was the primary bottleneck:** Legacy `Grid`/`Wide`/`Scatter` presets had 0–2 compartments and compact 21-tile radii (scoring −6.7 to −9.6 vs the user's base). Single-operator local mutations (`basesearch mutate` on `rb02` and `Design-1/2`) could not escape local optima; good human bases were local optima under single moves, and 50-group screens selected noise.
2. **Structural generators (`Design`, `Freewall`, `Pattern`) closed the gap:** Packing walled-in rooms around the TH (`Design-226 + setup`, `Design-206 + setup`) and irregular rooms (`snug-111`) matched or beat the user's base and tied top digitized pro bases (`f04`, `f05`) in ranked and war sweeps, with novelty equal to distinct human bases (14–16 tiles / 74–82% differing walls).
3. **Walls and side-sweep matter strongly:** Removing half or all walls on `Design-226` jumped 3★ rate from **49% → 74% / 71%**. Adding `sides: "sweep"` (attacker takes worst opposite-side pair) immediately exposed directional weak sides (e.g., `Design-116`'s 3–7 pair conceded 44% vs 22% on 0–4).
4. **Setup layer gave the biggest reliable jumps:** On `Design-206` (TH16 War, 300-group confirmation), tuning CC (`Inferno Dragon + Furnace + Ice Golem`) + Spell Towers (`Rage + Poison`) lifted war performance to **59.3% hold (40.7% 3★)** vs 32.7% hold on the user's base (`local/war-codex/report.md`). Neither 3-AD Giant Arrow swap nor raw Fireball cluster count alone predicted paired outcomes in `war-codex` without accounting for the full attacker mix.
5. **Known engine caveats surfaced during search:** `synthetic_account` originally wrote TH level under `"gm"` (fixed to `"th"`), and **Meteor Golem** was excluded from scoring due to a Meteormite re-merge deadlock in `units.rs` (0–7% 3★ vs 41% real).

### TH17 Lessons (`phantom-cake` vs `split-viper` / `viper-v3`)
1. **Ranked (`phantom-moat-v3` + `cake`) excelled (17.61 trophies, 17.4% 3★, 1.81 avg stars, 77.4% dest on 80-group meta-weighted `sides: drawn` + `visible`):**
   - Low Fireball cluster density (`MaxFireballHeavy = 5`), central moat + double-Invis TH island with Tornado + Giga Bomb synergy (1.6 tiles apart), spread AD diamond (min 21.2 tiles), opposing Sweepers + Firespitters (0 double-blind sides).
   - Manually discovered TH17 setup knobs produced large gains that `defense_setup.rs` did not search: Crafting Station **`cake`** added **+1.73 trophies** over `candle` (15.88 → 17.61); swapping AQ out for **Dragon Duke** (`BK + DD + MP + RC`) added **+1.85 trophies**; `TH17-D` (55-space CC) punished slow moat walks.
2. **War bases (`split-viper`, `viper-v2`, `viper-v3`) struggled (37.5%–56.2% 3★ under `sides: sweep` + `oracle`, regressing from v1 to v3):**
   - **Directional weak sides are fatal under `sweep` + `oracle`:** `viper-v2/v3` pointed both Sweepers East, leaving West completely blind to both Sweepers and Firespitters, and isolated the TH in the NW corner with no AD within 11 tiles — letting `dragon` triple **6/6 (100%)** on nearly every layout.
   - **8-defense Fireball killbox:** Packing 8 heavy defenses inside one 6-tile radius in the SE quadrant let `druid-ruin-witch` (Fireball Mass Ruin Witches) triple **67–100%**.
   - **1-tile spacing & misplaced traps:** 22 key-defense pairs ≤1 tile apart regressed `electro-dragon` from 2/6 (`split-viper`) to 5–6/6 (`viper-v2/v3`). Placing SAMs 10–16 tiles from ADs wasted them on Lava Hounds/funnels.
   - **Optimizer limitations:** Binary `war-hold` (`100*(1 - 3★)`) gave **zero gradient** on 6/6-tripled families and overfit 40-group setup noise (`mean > 0.0` accepted Sweeper flips that created blind spots); `trapplan.rs` overwrote all traps greedily and regressed −3.1 to −10.0 points on every TH17 base; and `design` lacked a building-placement optimization stage and TH17 setup knobs (X-Bow modes, Crafting Station modes, hero roster, Skeleton trap modes).
