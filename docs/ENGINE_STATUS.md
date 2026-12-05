# Current engine scope

Rust is the executable reference in the root Cargo workspace (`#![forbid(unsafe_code)]`,
zero external dependencies in `Cargo.lock`, and `clash-engine` depending strictly on
`clash-data` and `clash-layout`). The [runtime contract](RUST_PORT.md),
[golden policy](GOLDEN.md), [scouting contract](SCOUTING.md),
[parameter inventory](PARAMS.md), and [validation contract](SIM_ACCURACY.md) describe
current behavior. `scripts/verify.sh` is the offline acceptance gate.

Catalog presence does not establish executable support. Admission rejects
unsupported equipment, pets, and event content before a battle. Preserve those
checks, deterministic arithmetic (`detmath`), ordered randomness, and the frozen
goldens. The native gate checks regression behavior and internal invariants; it
does not certify real-game win rates.

## Clash Lab v2 Engine Capabilities

### 1. Realism Defaults (`ModelParams` / `Params`)

All four RM1 realism rules are **ON by default** in Clash Lab v2 (while
`ModelParams::legacy_v29()` remains available for diagnostic comparison):

- **`target_list = true`**: Rule-of-3 target-list pathing (`TARGET_LIST_SIZE = 3`,
  `MAX_TARGET_LIST_SIZE = 6`, `EXTRA_TARGET_PATH_COST_PENALTY = 5.0`, target
  memory, and wall-break retention).
- **`hidden_information = true`**: Unrevealed Hidden Teslas, traps, and Clan
  Castle contents stay invisible to attacker planning, scouting, and navigation
  until legitimately triggered or revealed.
- **`warden_spatial = true`**: Seed-centered spatial grouping for Grand Warden
  and Apprentice Warden (`TargetGroupsRadius`, `TargetGroupsMinWeight`).
- **`defender_separation = true`**: Defending units apply the same collision
  separation rule as attacking units.

### 2. Tier-1 / Tier-2 Physics & Combat Mechanics

- **Corner-safe wall pathing (`grid.rs`)**: `wall_step_cost` prevents free
  diagonal squeezing between touching walls and eliminates half-cost corner
  clipping.
- **Localized Hidden Tesla reveal (`defense.rs`)**: Tesla reveals trigger
  localized retargeting (`force_new_target_tesla_max_noise`) instead of a global
  instant redirect.
- **Projectile flight & arming delays (`combat.rs`, `defense.rs`, `traps.rs`, `units.rs`)**:
  Explicit travel time and/or arming delays for Town Hall Inferno Artillery,
  Monolith, Ricochet Cannon, Super Wizard Tower, non-tracking Firespitter bursts
  with mid-burst reload, homing Air Bombs, Seeking Air Mine retargeting, and
  Sky Wagon barrel flight.
- **Hook Tower & multi-phase crafting**: Real Hook Tower pull dynamics with all
  crafting phases unblocked.
- **Traps, siege & defense geometry**: Smooth wall-slide Tornado Trap motion
  (fixing wall-freeze lockups), Battle Blimp ~1.15 s post-blast CC cargo delay,
  Freeze Spell / Ice Golem `0.9×` outer-ring effective radius, Revenge Tower
  4.5-tile bounce, Eagle Artillery 580 ms delay, defending hero patrol radius,
  Wall Breaker smart enclosure targeting, Stick Horse open-path preference,
  TH13–TH16 Giga Inferno support, and multi-target Giant Arrow / Fireball
  collateral scoring.
- **Hero pet defaults (`heroes.rs`, `clash-plans::armies`)**: Default pet
  assignments pair `Royal Champion -> Spirit Fox` and `Barbarian King -> Frosty`
  across distinct default pets without overwriting explicit custom loadouts.
- **Zero stat-fudging (`ExecutionProfile`)**: Skill tiers (`perfect`, `war_pro`,
  `legends`, `casual`) keep exact `1.0` catalog HP/DPS stats and model human
  execution exclusively through `reaction_delay`, `tap_jitter`, `switch_jitter`,
  `spell_sigma`, and `ability_jitter`.

### 3. In-Engine Closed-Loop Reactive Micro-Controller

Both `AttackPlan` and `PlaybookPlan` run a visible-state-only reactive
micro-controller (zero hidden-information leakage, paced by `ExecutionProfile`):

- **RC Invisibility & auto-Recall**: Synchronizes with the Spirit Fox cloak
  cycle, places Invisibility behind the Royal Champion relative to her target
  defense so defenses remain visible, and triggers Recall on low-HP danger,
  emerged CC overwhelm, revealed Tesla farms, or active Tornado stalls.
- **Weighted Set-Cover Freeze**: Solves 3.5-tile set-cover (with edge-adjusted
  midpoints and `0.9×` outer-ring weighting) over active visible defenses,
  revealed Teslas, and emerged high-DPS CC/heroes.
- **Cluster-Centered Rage / Heal / Totem**: Selects the dominant
  housing-weighted (or hurt-weighted for Heal) live troop cluster and casts
  ahead along its heading.
- **Predictive Grand Warden Eternal Tome**: Anticipates armed Giga Bomb fuses,
  imminent Town Hall death blasts, heavy Monolith / Scattershot / Single Inferno
  / Eagle locks on major housing clusters, Battle Blimp core escorts, and
  visible Tornado stalls.
- **Reactive hidden-info handlers**: Velocity-led Poison on Clan Castle emerge,
  reserve Headhunters against engaging defending heroes, emergency Freeze on
  high-burst CC defenders, and reactive revealed-Tesla / Tornado handling.

### 4. Performance & Native `ReplayTrace` v1

- **Throughput**: Pure-arithmetic `round6`, squared-distance hot paths,
  precompiled catalog hot tables, shared `CompiledLayout` + `StaticSpatialGrid`,
  unit spatial bucketing, and a fast pending queue deliver **~98–105
  battles/s (1T)** and **~308–367 battles/s (4T)** on shared-base release
  benchmarks (~12–15× over the legacy ~5–9 battles/s baseline) while preserving
  bit-exact determinism across thread counts.
- **Native replay capture (`clash-engine::replay`)**: `Battle::run_with_replay`,
  `run_battle_with_replay`, and `run_compiled_with_replay` emit schema-v1
  `ReplayTrace` JSON directly for the standalone 60fps HTML5 Canvas Replay
  Viewer and embedded Base/Army Dossiers.

## Active Workspace Capabilities

- **Simulation, tactical planning & goldens (`clash-engine`, `clash-plans`)**:
  Deterministic 0.1 s tick simulator, visible-only `TacticalMap`, base-adaptive
  `clash-plans::tactical` + `meta_v2`, playbook/move compilation, and frozen
  battle/plan goldens.
- **Player-first CLI & interactive deliverables (`clash-cli`)**: Five flagship
  workflows — `clash base design`, `clash base audit [--vs]`,
  `clash army design [--vs-base]`, `clash replay`, and
  `clash validate probes|log` — producing standalone offline HTML5 Base
  Dossiers, Army Guides, Replay Viewers, and validation reports alongside legacy
  plumbing commands.
- **Base & army search (`clash-basesearch`, `clash-armysearch`, `clash-scoring`)**:
  TH16–TH18 war and ranked base generation (`clash-basesearch::v2` topological
  search, MAP-Elites + PSRO red-teaming, paired CRN confirmation, trap/setup
  optimization) and multi-base / vs-base Pareto army design
  (`clash-armysearch::v2`); see
  [crates/clash-basesearch/README.md](../crates/clash-basesearch/README.md).
- **Offline data pipeline (`clash-dataimport`)**:
  [Catalog regeneration](DATA_PIPELINE.md) from pinned snapshots/balance
  overrides, account capacity helpers, and keyless battle-log decoding/fetching.
- **Move-library validation (`clash playbook moves`)**: Schema and lossless
  lowering checks against the pinned playbooks and catalog.

## Remaining Limitations & Open Questions

- Native catalog building consumes an existing normalized wiki mirror; it does
  not refresh that mirror automatically.
- Offline search, audit, and golden outputs carry the `[Synthetic Model]`
  provenance badge until backed by held-out real-game observations
  (`clash validate log`: `n >= 20` for preliminary Brier validation, `n >= 40`
  for full Brier + MAE validation) and controlled friendly-challenge trials
  (`clash validate probes`, 9 official probe cards).
- Historical analysis of targeting, crowding, Warden grouping, hidden
  information, siege/CC release, tornado dynamics, and animation timing is
  archived in [history/GAP_ANALYSIS.md](history/GAP_ANALYSIS.md),
  [history/RUST_REVIEW_2026-10-25.md](history/RUST_REVIEW_2026-10-25.md), and
  [history/PRIOR_EXPERIMENTS.md](history/PRIOR_EXPERIMENTS.md).
- Retained working outputs and tool defaults use ignored `local/`; player data
  belongs in ignored `private/`.

The [documentation index](README.md) separates active contracts from archived
research, milestone receipts, and retired subsystems.
