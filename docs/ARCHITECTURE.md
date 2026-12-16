# Clash Lab Architecture

Clash Lab is a deterministic Clash of Clans battle simulator and base/army
search workspace with one Rust engine trunk on `main` and a thin Python/PyTorch
experiment layer (`ml/`, `scripts/`).

## The 4 Layers

1. **Data & Legality (`clash-data`, `clash-layout`)**
   - Static unit/building/spell/hero catalogs (`data/generated/catalog.json`),
     `serde` + `serde_json`-backed `Json` wire model, and hard CoC layout
     admission rules (`admit.rs`).
   - `clash-dataimport` is an offline-only catalog updater invoked only when
     Supercell ships balance changes.
2. **Battle Physics (`clash-engine`)**
   - Deterministic 0.1 s tick simulator (`#![forbid(unsafe_code)]`, workspace
     dependencies strictly limited to `clash-data` and `clash-layout`).
   - Single plan executor (`PlaybookPlan` + closed-loop reactive micro-controller).
   - Emits compact `ReplayTrace` JSON and spatial `BattleTelemetry`.
3. **Attacker Policy & Scoring (`clash-plans`, `clash-scoring`)**
   - Visible-only hidden-information belief sampling (`clash-scoring::scouting`)
     and War/CWL/Ranked scoring (`clash-scoring::scoring`).
   - Pluggable `AttackerPolicy` trait (`clash-plans::policy`) separating army
     specifications from visible-only tactical execution (`TacticalPolicy`).
4. **Search, CLI & Viewer (`clash-basesearch`, `clash-cli`, `ml/`, `scripts/`)**
   - `clash-basesearch`: `BaseGenerator` + `BaseDescriptor` (MAP-Elites
     diversity), hygiene audit, surgical polish, and `rayon`-parallel red-team
     evaluation.
   - `clash-cli`: thin `clap`-derived CLI (`clash th17 <generate|mutate|batch-eval|audit|eval|probe|polish>`)
     emitting JSON/JSONL/f32 tensors only (no embedded Rust HTML generator).
   - `ml/` & `scripts/`: RTX 4090 PyTorch critic/co-evolution and standalone HTML
     guides (`scripts/th17_guide.html`, `scripts/air_routes.html`).

## Workspace Dependency Graph

```mermaid
graph TD
    cli[clash-cli + clap + rayon] --> base[clash-basesearch + rayon]
    cli --> import[clash-dataimport]
    base --> plans[clash-plans]
    base --> scoring[clash-scoring]
    scoring --> plans
    plans --> engine[clash-engine]
    engine --> layout[clash-layout]
    engine --> data[clash-data + serde_json]
    layout --> data
    import --> data
```

## Verification Gate

```powershell
cargo fmt --all -- --check
cargo test --workspace --offline
cargo clippy --workspace --all-targets --offline -- -D warnings
python -m unittest discover -s scripts -p "test_*.py"
```
