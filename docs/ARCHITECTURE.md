# Workspace architecture

The root workspace builds one supported `clash` CLI and eight libraries. Rust
is the executable reference. The five reusable libraries are data, layout,
engine, plans and scoring; the other three libraries implement search and data
import workflows. The crate table in the [root README](../README.md) describes
their purposes.

Arrows below mean **depends on** and reflect the workspace manifests, including
the current CLI-owned rule importer. All dependencies are local workspace paths.
There are no external Rust package dependencies.

```mermaid
graph TD
    cli[clash-cli] --> data[clash-data]
    cli --> layout[clash-layout]
    cli --> engine[clash-engine]
    cli --> plans[clash-plans]
    cli --> scoring[clash-scoring]
    cli --> army[clash-armysearch]
    cli --> base[clash-basesearch]
    cli --> import[clash-dataimport]
    layout --> data
    engine --> data
    engine --> layout
    plans --> data
    plans --> engine
    scoring --> data
    scoring --> layout
    scoring --> engine
    scoring --> plans
    army --> data
    army --> engine
    army --> plans
    army --> scoring
    base --> data
    base --> layout
    base --> engine
    base --> plans
    base --> scoring
    base --> army
    import --> data
```

`clash-engine` depends only on data and layout, including its test dependency
closure. It owns battle state, deterministic math, targeting, movement, combat,
and attacker/playbook execution. It does not import compiler, scoring or tool
code. `clash-plans` owns army composition, compilation/fitting, and the cited
move registry (`clash_plans::moves`); `clash-scoring` owns scenario
construction, scouting and result scoring; `clash-cli` hosts the
`clash playbook moves` check/index/lower wrapper alongside the simulation,
golden, layout, proof and search commands.

## Data flow

Arrows here mean **produces or supplies**:

```mermaid
flowchart LR
    source[data/source] --> importer[clash dataimport catalog]
    importer --> generated[data/generated]
    generated --> engine[clash-engine]
    source --> plans[clash-plans]
    plans --> engine
    engine --> scoring[clash-scoring]
    scoring --> tools[armysearch / basesearch]
    tools --> local[local/ reports, checkpoints and guides]
```

The catalog builder reads the ClashKing snapshot, CSV mechanics, balance overrides,
warden weights, native model declarations and an explicitly available normalized
wiki mirror. It computes the registry and runtime catalog without reading their
previous generated outputs. See [DATA_PIPELINE.md](DATA_PIPELINE.md) for source
precedence, wiki input hashes, number/array equality and legacy CRLF hash rules.

`data/generated/` pins `catalog.json`, `registry.json`, `base_rules.json`,
`clan_castle.json`, `manifest.json` and the declared synthetic `target17.json` /
`target18.json`. Rule import uses `clash layout import-rules ROOT OUT`;
the Castle table and search targets remain pinned artifacts with their original
source contracts. The historical manifest records its original G5a inventory
and hashes; relocation/cleanup does not claim it is a fresh manifest of the
current tree.

`data/source/` contains external snapshots, reviewed model/evidence inputs,
armies, playbooks, the move registry, calibration priors (`meta-calibration-r8.json`,
`baselab-calibration.json`), setup options, reference layouts and the synthetic
public account. Licenses live in `data/licenses/`. Wiki acquisition cache files
under `data/source/wiki/` are ignored; the normal verification gate requires
none of them. The [G5a move log](history/RESTRUCTURE_LOG.md) records the
historical file moves.

Runtime paths resolve from an explicit root, with catalog precedence:
explicit command/config path → `CLASH_CATALOG` → legacy `BASELAB_CATALOG` →
`ROOT/data/generated/catalog.json`. Low-level `Catalog::load` and `BaseRules::load`
continue to accept explicit paths. Search fingerprints enumerate the inputs and
compiler/playbook files; new identities cannot relabel old checkpoints. Personal
input selection belongs in ignored `local/` or `private/` storage.

An army or playbook compiles to an executable plan. A layout and plan become
worker-local engine battles; the runner preserves job/result order across
threads. Scouting samples its declared hidden ensemble and scoring aggregates
outcomes. Search crates call these reusable APIs; they do not replace the
engine.

## Regression boundary

`fixtures/` holds declared regression inputs. The three files in
`fixtures/golden/` freeze battle inputs, full traces/outcomes and compiled plans.
Engine executor tests use frozen synthetic prepared plans; compiler tests verify
that they still compile identically. Synthetic checks do not establish real-game
calibration. Unsupported content must continue to fail explicitly.

`scripts/verify.sh` runs formatting, locked offline release build/tests, strict
Clippy (`-D warnings`) and native golden/moves/guardian/search/layout proofs. It
uses temporary report directories with cleanup and absolute pinned input paths.
The gate works outside the repository working directory. See [GOLDEN.md](GOLDEN.md)
and [RUST_PORT.md](RUST_PORT.md) for the execution contract.

Derived reports, checkpoints, build guides and experiments belong in ignored
`local/`. Do not keep downloaded videos or credentials in Git; use keyless or
explicit local data sources. Retired subsystems (`vision/`, `clash-vidmine`,
`digitize/`, `clash-playbook-tools`, `clash-fidelity`) are documented in
[history/PRIOR_EXPERIMENTS.md](history/PRIOR_EXPERIMENTS.md).
