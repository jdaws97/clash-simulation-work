# Clash Lab Architecture

Clash Lab is a deterministic Clash of Clans battle simulator and Base + Army
Co-Evolution / Quality-Diversity (MAP-Elites + PSRO) workspace with one Rust
engine trunk on `main` and a thin Python/PyTorch experiment & viewer layer
(`ml/`, `scripts/`).

## The 4 Layers

1. **Data & Legality (`clash-data`, `clash-layout`)**
   - Static unit/building/spell/hero catalogs (`data/generated/catalog.json`),
     `serde` + `serde_json`-backed `Json` wire model, and hard CoC layout
     admission rules (`admit.rs`: exact 325 walls, 0 interior spawn holes).
   - `clash-dataimport` is an offline-only catalog updater invoked only when
     Supercell ships balance changes.
2. **Battle Physics (`clash-engine`)**
   - Deterministic 0.1 s tick simulator (`#![forbid(unsafe_code)]`, workspace
     dependencies strictly limited to `clash-data` and `clash-layout`).
   - Single plan executor (`PlaybookPlan` + closed-loop reactive micro-controller),
     backed by the 15-case `tests/micro_physics.rs` physics test suite.
   - Emits compact delta-encoded v1 `ReplayTrace` JSON and spatial `BattleTelemetry`.
3. **Universal Armies, Attacker Policy & Scoring (`clash-plans`, `clash-scoring`)**
   - Visible-only hidden-information belief sampling (`clash-scoring::scouting`)
     and War/CWL/Ranked scoring (`clash-scoring::scoring`).
   - Universal `ArmyGenome` (`clash-plans::army_genome`) for arbitrary legal TH17
     troop/spell/siege/CC/hero/equipment/pet compositions + `UniversalPolicy`
     (`clash-plans::universal_policy`) implementing `AttackerPolicy`.
4. **Co-Evolution Lab, CLI & Viewer (`clash-basesearch`, `clash-cli`, `ml/`, `scripts/`)**
   - `clash-basesearch`: 3 competing `BaseGenerator` families (`Procedural`,
     `Freeform`, 45-degree `Diagonal`) + `BaseDescriptor` MAP-Elites cells,
     and deterministic `rayon`-parallel `matrix::evaluate_payoff_matrix` with
     `ReplayTrace` export.
   - `clash-cli`: thin `clap`-derived CLI (`clash lab <generate-bases|evolve-armies|matrix>`
     and `clash th17 <generate|mutate|batch-eval|audit|eval|probe|polish>`)
     emitting JSON/JSONL/f32 tensors only.
   - `ml/lab_coevolve.py`: resumable PSRO + MAP-Elites co-evolution orchestrator
     (`--mode smoke`, `--mode fast`, `--mode campaign`, `--resume`).
   - `scripts/lab_viewer.py`: offline single-file HTML dashboard (`lab.html`) with
     MAP-Elites Base Grid, Evolved Army Recipes, Payoff Matrix, and Canvas Replay Player.

## Quickstart: Running the Co-Evolution Lab

```powershell
# 1. Build the release simulator CLI
cargo build --release --offline -p clash-cli

# 2. Run a ~5-minute Fast Lab (all 3 base families + universal evolved armies + HTML viewer)
.venv\Scripts\python.exe ml/lab_coevolve.py --mode fast --out local/fast-lab

# 3. Or run a resumable Overnight Campaign (resume anytime with --resume)
.venv\Scripts\python.exe ml/lab_coevolve.py --mode campaign --out local/campaign-01 --resume

# 4. Open local/fast-lab/lab.html in your browser to inspect bases, armies, matrix, and replays!
```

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
.venv\Scripts\python.exe -m unittest discover -s ml -p "test_*.py"
.venv\Scripts\python.exe -m unittest discover -s scripts -p "test_*.py"
```
