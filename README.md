# Clash Lab v3 — TH17 War & CWL Base Co-Evolution Engine

Clash Lab v3 pairs a deterministic, `#![forbid(unsafe_code)]` Rust simulation & constructive TH17 base-architecture core with PyTorch CUDA neural co-evolution (`ml/`) for designing competitive **Max TH17 War & CWL bases** defending against **both TH17 War meta and TH18/TH19 CWL dip armies**.

## Architecture

| Component | Purpose |
| --- | --- |
| `clash-data` | Offline catalogs (TH17/18 + TH19 offense overlay), JSON/wire formats, and deterministic hashing. |
| `clash-layout` | Strict 325-wall 0-hole layout admission (`HolePolicy::Forbid`), wall/hole math, and visible-only `TacticalMap` geometry analysis (Fireball clusters, Giant Arrow rays, Sweeper/Firespitter cones, CC 12-tile deploy mask). |
| `clash-engine` | Pure-std `#![forbid(unsafe_code)]` deterministic battle simulator (depends only on `clash-data` and `clash-layout`) with exact CoC integer-floor destruction, CoC diagonal-wall pathing, reactive hero/spell micro, and 60fps `ReplayTrace` recording. |
| `clash-plans` | Catalog-legal TH17/18/19 `meta_v2` army library and visible-only base-adaptive `tactical` plan synthesizer. |
| `clash-scoring` | Visible-only War scouting (`ScoutMode::WarDeep`, `hidden_sample`) and statistical evaluation utilities. |
| `clash-basesearch` | Constructive Wall-First TH17 Base Architect across 5 competitive styles (`AsymmetricDiamond`, `DoubleIslandChannel`, `TeaserBox`, `OffsetLabyrinth`, `AntiDipFortress`), Pro Structural Hygiene Auditor, wall-aware non-clumped Trap & Tesla Farm Engineer, 44-channel spatial tensor encoder (strictly separating visible `0..32` from hidden `32..44`), and 24h-Scout Red-Team minimax evaluator with trap-stripped deception ambush measurement. |
| `clash-cli` | Unified `clash` binary (`th17 generate\|mutate\|batch-eval\|audit\|eval\|dossier`, `replay`, `simulate`, `layout`, `dataimport`). |
| `ml/` | PyTorch CUDA RTX 4090 **Multi-Army UNet Critic** (`Th17DefenseCriticNet`) + **Visible-Only 24h-Scout Neural Attacker** (`VisibleScoutAttackerNet`) + MAP-Elites / PSRO co-evolution loop (`ml/coevolve.py`). |

## Quick Start

### 1. Build the Offline Release CLI

```powershell
cargo build --release -p clash-cli --offline
```

### 2. Run RTX 4090 Co-Evolution (Builds a Verified 5-Style TH17 CWL Pack)

```powershell
# Quick verification run (~1 min)
.\.venv\Scripts\python.exe -u ml\coevolve.py --preset smoke --out local\v3-th17-smoke --threads 14

# Standard War/CWL campaign (~15-25 min)
.\.venv\Scripts\python.exe -u ml\coevolve.py --preset standard --out local\v3-th17-standard --threads 14

# Deep multi-hour RTX 4090 PSRO campaign (20 rounds, 1000-child pools per round)
.\.venv\Scripts\python.exe -u ml\coevolve.py --preset deep --out local\v3-th17-deep --threads 14
```

Outputs written under ignored `local/<out>/`:
- `winner_<style>.json` — Strictly admitted 325-wall, 0-hole TH17 base JSON for each competitive style.
- `dossier_<style>.html` — Standalone interactive HTML5 dossier with tactical overlays, Pro Hygiene Audit, War/CWL + Dip breakdown, and clickable 60fps battle replays.
- `report_<style>.json` & `summary.json` — Full multi-seed held-out confirmation metrics (TH17 War worst/top-3/mean 3★, TH18/19 CWL Dip 3★ & avg stars, hidden-trap Deception Ambush delta, and Critic OOF Spearman ρ).
- `replay_buffer.npz` & `checkpoints/` — Persisted RTX 4090 training data and Critic/Attacker checkpoints.

### 3. Direct Rust CLI Commands

```powershell
# Audit any TH17 base layout for Pro Structural Hygiene + ASCII map
.\target\release\clash.exe th17 audit local\v3-th17-campaign\winner_double-island-channel.json --ascii

# Run held-out 24h-Scout Red-Team confirmation (TH17 War + TH18/19 Dips + Trap Deception) + HTML5 Dossier
.\target\release\clash.exe th17 eval local\v3-th17-campaign\winner_double-island-channel.json `
  --confirm --th19-dips --threads 14 `
  --out local\report.json --dossier local\dossier.html

# Generate a batch of 100% hygiene-passing TH17 candidates + 44x44x44 tensors
.\target\release\clash.exe th17 generate --count 50 --seed 20261205 --out local\gen-batch

# Render an interactive 60fps HTML5 Canvas replay of a single battle
.\target\release\clash.exe replay local\v3-th17-campaign\winner_double-island-channel.json `
  --army rc-charge-root-rider-17-1 --mode war --out local\replay.html
```

Pass `--no-crafting` to `generate`, `mutate`, or `ml\coevolve.py` if you want TH17 layouts without the Crafting Station.

## Verification

```powershell
cargo fmt --all -- --check
cargo test --workspace --offline
cargo clippy --workspace --all-targets --offline -- -D warnings
```
