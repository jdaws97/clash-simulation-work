# Accuracy & Validation Contract

Passing offline regression checks establishes deterministic repeatability over
pinned inputs; it does **not** establish real-game win rates or predictive
calibration. Keep synthetic fixtures, public game-data claims, model
assumptions, and live measured observations strictly distinguishable.

## The 3-Tier Validation Pyramid

Clash Lab separates model verification into three explicit tiers, exposed
directly through `scripts/verify.sh` and `clash validate`:

| Tier | Question Answered | Executable Workflow | Evidence Scope |
| --- | --- | --- | --- |
| **Tier 1: Physics & Mechanics Invariants** | Are game-data stats, engine math, legality rules, visible-only scouting, and determinism internally consistent? | `scripts/verify.sh`, `cargo test --workspace --release --offline --locked`, `clash golden check` (1T & 4T), `clash golden plans check`, `clash guardian-check`, `clash layout proof`, `clash armysearch-proof`, `clash basesearch-proof`. | Synthetic & deterministic. Proves zero-oracle hygiene, legality, and regression stability; never proves live win rates. |
| **Tier 2: Friendly-Challenge Mechanics Probes** | Do troop targeting, wall-detour crossover, target memory, retarget noise, Warden spatial clustering, defender separation, and hidden-Tesla navigation match the live Clash client? | `clash validate probes --out local/probes` (and `--observations pairs.json` to grade recorded 60fps trials against tolerance bands). | Controlled micro-mechanics validation over 9 official cards (`T1`–`T5`, `W1`–`W2`, `C1`, `H1`; see [archived probe card definitions](history/PROBE_CARDS.md)). |
| **Tier 3: Live Battle-Log Calibration & Base A/B** | Do full-battle simulator forecasts beat constant baselines on unseen real defenses/attacks, and does Base B genuinely hold better than Base A in live play? | `clash validate log <battles.jsonl> [--base-a ID --base-b ID] [--out local/val]`. | Real-game outcome calibration (3★ Brier Score & BSS, Destruction MAE & bias, 4-bin RPS, 60s/90s/failed-median tempo deltas, per-family breakdown) plus Wilson 95% CIs, Welch & paired Student-t Base A/B significance, and 80%-power sample-size estimates. |

## Honest Evidence Tiers on Every Deliverable

Every HTML Base Dossier and Army Dossier stamps an explicit provenance badge
derived from the validation rules in `crates/clash-cli/src/validate_kit.rs`:

- **`[Synthetic Model]` (`synthetic-unvalidated`)** — Default badge for all
  offline search and audit outputs until backed by live held-out data. Relative
  rankings reflect Clash Lab v2's visible-scout simulation with exact `1.0`
  game stats, not empirically calibrated live win rates.
- **`preliminary-validated`** — Requires `n >= 20` held-out live battles
  beating the constant-rate baseline on 3★ Brier Score.
- **`[Validated]` (`validated`)** — Requires `n >= 40` held-out live battles
  beating the constant baseline on **both** 3★ Brier Score and Destruction MAE.

## Methodological Boundaries

1. **No oracle leakage:** All v2 base audits, army searches, and base searches
   evaluate attackers using strictly visible layouts (`TacticalMap::analyze` +
   geometry-conditioned `hidden_sample` belief rollouts). Oracle rollouts may
   only be used as labeled upper-bound diagnostics (see [SCOUTING.md](SCOUTING.md)).
2. **Zero stat-fudging:** Clash Lab v2 evaluates every skill tier (`casual`,
   `legends`, `war-pro`) at exact `1.0` catalog HP/DPS stats, modeling skill
   exclusively through scouting depth and human execution cadence/jitter.
3. **Strict train/eval separation:** Fit or tune model parameters on training
   observations only; never claim calibration from in-sample examples, a single
   selected replay, or a historical average.
4. **Honest reporting of missing data:** Report failed, unmeasured, or
   underpowered metrics explicitly. Matching a historical average does not
   establish ranking power across bases or armies.
5. **Statistical significance on A/B comparisons:** Base promotions in
   `clash-basesearch::v2` require paired Common-Random-Numbers confirmation
   (`>= 2σ`) over rotating waves plus an untouched held-out wave. Live base A/B
   verdicts in `clash validate log --base-a ... --base-b ...` report exact
   Student-t p-values and 95% CIs alongside the estimated battles per base
   required for 80% statistical power.

## Supporting Evidence & Historical References

| Topic | Reference |
| --- | --- |
| Offline catalog & source hash acceptance | [DATA_PIPELINE.md](DATA_PIPELINE.md) |
| Engine scope, v2 realism flags, and limitations | [ENGINE_STATUS.md](ENGINE_STATUS.md) |
| Frozen battle/plan goldens & audited receipts | [GOLDEN.md](GOLDEN.md) |
| Empirical frame-by-frame timing measurements | [VIDEO_MEASUREMENTS.md](VIDEO_MEASUREMENTS.md) |
| Base-search contracts & admission rules | [BASE_SEARCH_CONTRACTS.md](BASE_SEARCH_CONTRACTS.md) and [base-search guide](../crates/clash-basesearch/README.md) |
| Archived RM1 mechanics evidence & probe design | [history/RM1_EVIDENCE.md](history/RM1_EVIDENCE.md) and [history/PROBE_CARDS.md](history/PROBE_CARDS.md) |
| Archived October 2026 scorecards & fidelity logs | [history/PRIOR_EXPERIMENTS.md](history/PRIOR_EXPERIMENTS.md), [history/SIM_ACCURACY_2026-10-20.md](history/SIM_ACCURACY_2026-10-20.md), [history/FIDELITY_RESULTS.md](history/FIDELITY_RESULTS.md), [history/FIDELITY_RUST.md](history/FIDELITY_RUST.md), and [history/PLAYBOOK_PIPELINE.md](history/PLAYBOOK_PIPELINE.md) |
