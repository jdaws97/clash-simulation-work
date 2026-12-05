# Rust reference engine and build contract

Rust is the executable reference and all supported workflows are Rust only.
Python parity and legacy compatibility forwarder binaries are retired; historical
cleanup receipts are archived in [history/CLEANUP_G4.md](history/CLEANUP_G4.md)
and [history/PRIOR_EXPERIMENTS.md](history/PRIOR_EXPERIMENTS.md).

The root Cargo workspace has one lockfile, one release profile, zero external
Rust dependencies, and forbids `unsafe` code. `cargo tree -p clash-engine --offline`
contains only `clash-data` and `clash-layout`.

| Owner | Source paths |
| --- | --- |
| Data, parser, catalog, wire/hash helpers, snapshot readers | `crates/clash-data/src/` |
| Layout model, admission, geometry, runtime rules, renderer | `crates/clash-layout/src/` |
| Battle runtime and attacker executor | `crates/clash-engine/src/`, including `plans/attacker.rs` |
| Army composition, move registry and playbook compilation/fitting | `crates/clash-plans/src/` |
| Scoring and scouting | `crates/clash-scoring/src/` |
| Army and base search | `crates/clash-{armysearch,basesearch}/src/` |
| Catalog construction, account caps and keyless battle logs | `crates/clash-dataimport/src/` |
| CLI dispatch, jobs, golden/move checks and local rule derivation | `crates/clash-cli/src/` |

Rule import orchestration stays in `clash-cli`. Shared share-code parsing and
snapshot/hash semantics are `clash-data`-owned. Engine private tests read frozen
synthetic prepared plans in `fixtures/playbooks/executor.jsonl`; `clash-plans`
tests separately check that compiling those inputs reproduces the same plans.

The regression gate is the 868-case battle golden suite plus the compiled-plan
golden suite, documented in [GOLDEN.md](GOLDEN.md). It freezes complete per-tick
traces and outcomes against committed fixtures and catalog data. Intended
mechanics or data changes require audited diffs and an explicit re-record note;
matching averages is insufficient.

## Build and check

The workspace is std-only, forbids unsafe code, and needs no downloads:

```sh
export CARGO_TARGET_DIR=/tmp/clash-target-ws
export CLASH_CATALOG="$PWD/data/generated/catalog.json"
cargo build --workspace --all-targets --release --locked --offline --manifest-path Cargo.toml
"$CARGO_TARGET_DIR/release/clash" compile custom:user-rr-oct25 0 123 /tmp/plan.json --root "$PWD"
"$CARGO_TARGET_DIR/release/clash" guardian-check
"$CARGO_TARGET_DIR/release/clash" armysearch-proof --root "$PWD" --out /tmp/armysearch-proof
"$CARGO_TARGET_DIR/release/clash" golden check fixtures/golden/cases.jsonl fixtures/golden/expected.jsonl --threads 4
cargo fmt --manifest-path Cargo.toml --all -- --check
scripts/verify.sh /tmp/clash-target-ws
```

The gate can also be invoked from outside the repo using the absolute script
path. It passes absolute catalog, fixture, root, account and temporary report
paths; failing build/test/check commands propagate their exit status directly.
Battle goldens run at one and four workers. Armysearch checks one/four/sixteen
workers; the M2 basesearch proof checks one/four/sixteen/one workers. Clippy is
strict with `-D warnings`; unavailable components and failing checks fail the
gate without installing anything.

`clash` exposes `dataimport`, `playbook moves`, `simulate`, `plan`,
`armysearch`, `basesearch`, `layout`, `golden`, `compile`, `score`, `jobs`,
`trace-job`, `bench-runner`, and `guardian-check`.

On Windows use `release/clash.exe` and the same catalog and golden files. Both
Windows and Linux/WSL must reproduce identical golden traces; any platform
mismatch must be investigated rather than accepted as a separate baseline.

## Runtime contract

- `setup.rs` constructs worker-local battles; `runner.rs` preserves input/result
  order across threads. `compile.rs` builds and validates native plans.
- Battles use a 0.1-second tick and half-tile, eight-neighbour lazy Dijkstra
  navigation fields (`grid.rs`).
- `detmath.rs` provides fixed musl-derived sin/cos/atan2/pow/exp algorithms.
  `geom.rs` retains compensated hypot and rounding. Use these wrappers, preserve
  arithmetic and iteration order, and avoid platform transcendental functions.
  The mathematical contract is platform-identical Rust golden traces.
- `pyrandom.rs` keeps deterministic MT19937 streams. Consume randomness in a
  documented order; keep scouting and evaluation seed domains separate.
- Catalog presence does not establish executable support. Compile and setup
  reject unsupported equipment/pets with admission errors before deployment.

## Inputs and scoring

`data/generated/catalog.json` supplies resolved game statistics; the minimal
sourced siege-cap table is `data/generated/clan_castle.json`. Synthetic default
search targets are committed under `data/generated/target17.json` and
`target18.json`. No wiki mirror or generated `output/` file is required.
Explicit paths, such as `--manifest`, `--catalog`, `--account`, score bundles
and `BASELAB_CALIBRATION`, remain caller-selected. Personal profiles stay
outside Git in `private/`.

Army search accepts TH16–18 account snapshots through `--account FILE`.
Capacities come from the account's actual camp/factory/castle levels. A
manifest's top-level `modifier` accepts null, `legend3`, `legend2`, or `legend1`
and follows scenarios, jobs, cache identity, replays and reports.

`score` defaults to `scout_policy: "visible"`; `random` and the labelled
`oracle` upper bound are explicit alternatives. See [SCOUTING.md](SCOUTING.md)
for hidden priors, independent seeds and budgets.
