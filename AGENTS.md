# Working rules (v3-th17-rewrite)

- **Architecture:** Rust core workspace (`clash-data`, `clash-layout`, `clash-engine`,
  `clash-plans`, `clash-scoring`, `clash-basesearch`, `clash-cli`) for deterministic
  simulation, layout construction, surgical red-team planning, and batch evaluation,
  paired with PyTorch CUDA (`ml/`) on the RTX 4090 for neural attacker, multi-army
  critic, failure-heatmap prediction, and PSRO co-evolution.
- **Deterministic simulation core:** Preserve deterministic pure-std `#![forbid(unsafe_code)]`
  math in `clash-data`, `clash-layout`, and `clash-engine`. Keep `clash-engine`
  dependency closure limited to `clash-data` and `clash-layout`.
- **Target focus:** Max TH17 War/CWL bases defending against BOTH TH17 War meta
  and TH18/TH19 CWL dip armies.
- **Pro base hygiene:** Every generated TH17 base must pass strict structural
  hygiene (exact 325 walls, 0 interior spawn holes, 0 2x2 wall blobs, 0 1-tile
  parallel double-wall alleys, Queen 5-tile standoff discipline, interior tanking
  storages, wall-aware non-clumped traps, contour-hugging trash ring) AND be
  evaluated under visible-only 24h-scout War/CWL minimax scoring.
- **Verification:** Before committing, run `cargo fmt --all -- --check`,
  `cargo test --workspace --offline`, and `cargo clippy --workspace --all-targets --offline -- -D warnings`.
- **Data & privacy:** Keep personal inputs, trained checkpoints, generated base
  campaigns, and derived artifacts in ignored `local/` or `private/` paths.
  Never commit credentials, raw memory captures, or downloaded videos.
