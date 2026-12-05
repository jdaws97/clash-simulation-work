# Documentation

Active contracts, architecture, and domain references are listed below. Dated
results establish only their stated scope; synthetic regressions are not
real-game calibration. Use `scripts/verify.sh` for offline verification, and
see the [root README](../README.md) for the five player-first CLI workflows
(`clash base design`, `clash base audit`, `clash army design`, `clash replay`,
and `clash validate probes|log`).

| Active document | Purpose |
| --- | --- |
| [ARCHITECTURE.md](ARCHITECTURE.md) | Crate dependencies, input ownership, runtime paths, and data flow. |
| [ENGINE_STATUS.md](ENGINE_STATUS.md) | Supported native scope, Clash Lab v2 realism/micro features, unsupported-content guards, and unresolved limitations. |
| [RUST_PORT.md](RUST_PORT.md) | Workspace ownership, deterministic runtime behavior, and offline build/verification. |
| [GOLDEN.md](GOLDEN.md) | Frozen battle/plan regression policy and audited re-record receipts. |
| [DATA_PIPELINE.md](DATA_PIPELINE.md) | Offline source-to-registry/catalog construction and balance overrides. |
| [PARAMS.md](PARAMS.md) | Runtime model parameters and evidence labels. |
| [SCOUTING.md](SCOUTING.md) | Visible/random/oracle scouting policy, seed separation, and budgets. |
| [BASE_DESIGN_PRINCIPLES.md](BASE_DESIGN_PRINCIPLES.md) | Cited Clash base-design principles, contested claims, and source quality. |
| [BASE_SEARCH_CONTRACTS.md](BASE_SEARCH_CONTRACTS.md) | Layout admission, instance identities, and search contracts. |
| [SIM_ACCURACY.md](SIM_ACCURACY.md) | 3-Tier validation pyramid (`clash validate probes|log`), honest evidence tiers, and held-out calibration rules. |
| [VIDEO_MEASUREMENTS.md](VIDEO_MEASUREMENTS.md) | Empirical frame-by-frame timing measurements referenced by engine parameters. |

Tool guide:

- [Base search CLI and design workflow](../crates/clash-basesearch/README.md)

## Historical records and retired subsystems

Prior experiments, retired subsystems (`vision/`, `clash-vidmine`, screenshot
digitizer, playbook harvesting, `clash-fidelity`, TH16/TH17 base-search proofs),
completed migration logs, and numerical evidence snapshots are preserved in
[docs/history/README.md](history/README.md) — start with
[docs/history/PRIOR_EXPERIMENTS.md](history/PRIOR_EXPERIMENTS.md) for the
consolidated summary of lessons and numbers.

Working data, personal logs, dossiers, replays, transcripts, and scratch
reports belong in ignored `local/` or explicit `private/` paths. Pinned inputs
live in `data/source/`, generated runtime catalogs/rules live in
`data/generated/`, and licenses live in `data/licenses/`.
