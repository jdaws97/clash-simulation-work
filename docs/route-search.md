# TH17 War and CWL route search

Build the release CLI from the same checkout as the Python driver. Use a new directory under local/ for every run. The default campaign uses the Python standard library.

```powershell
cargo build --release --offline -p clash-cli
python scripts/th17_routes.py --out local/routes-01 --seed 291983 --pool 100 --train 24 --explore 8 --parents 3 --rounds 2 --screen 6 --control 16 --threads 14
Start-Process local/routes-01/TH17.html
```

## Read the result

The War pick prioritizes TH17. The CWL pick prioritizes the harder of TH18 and TH19. The same base can win both. Choose the matching control tab to compare the earlier search. The saved `war.json` and `cwl.json` contain layouts. A guide coordinate starts at one and a JSON coordinate starts at zero. The guide also shows ranked performance for reference.

Check the per-army rows under the map. If a build triples on every seed, the base still has a known counter. Even a large change in the average cannot establish that the base will hold against a prepared opponent. Repeat against independent seeds and use matched friendly challenges before relying on a candidate.

## Design and selection

1. The Rust generator anchors the Town Hall, Clan Castle, Monolith, two Spell Towers and four Air Defenses. It enumerates legal horizontal and vertical room cuts, reserves the anchor footprints and greedily favors cuts that separate objectives within the wall budget. The actual packer fills the remaining slots. A shallow or flank entrance is chosen where the geometry permits it.
2. Each route must pass admission and structural hygiene. The existing Giant Arrow cap allows at most two Air Defenses per ray. The additional route check allows only one per modeled center-directed Rocket Backpack lane after translation and rotation. Together these bound the projected loss to three Air Defenses from the two lines alone. Walking, timing, additional troops and retargeting can still remove the fourth.
3. The driver collapses duplicate wall plans under rotations and reflections. It samples layouts across cells defined by Town Hall offset, distance to the Monolith, closed compartment count and Spell Tower modes. Each cell keeps its strongest candidate for each objective at the front of the queue. Additional candidates fill unused slots.
4. A pilot uses the ordinary 16-build War and dip roster with one hidden-defense belief sample, two tactical candidates plus the paired opening where available, and two scored battles per build. Scouts see visible information only. Each round re-scouts selected parents and tests local changes on that same seed. Proposals include a Sweeper adjustment, a single wall moved toward ground traffic, a defense swap to break a combined opening and hidden changes. Edits must pass admission, hygiene and the route exposure cap. Only edits improving at least one objective on that paired pilot enter the archive.
5. Each shortlisted layout faces two full fast screens on separate seeds and a TH17 stress roster. Repeats of a build are averaged before selecting the strongest variant in its family. Ice Hound Hydra counts separately. War compares the worst family, top three, mean triple rate, stars, destruction and time left on successful clears. CWL compares the worse dip tier on the first three criteria before using the two tiers together. The other objective breaks remaining ties.
6. Picks are saved before two new confirmation runs. Each run uses nine battles per build, 13 TH17 builds and eight each at TH18 and TH19. This gives 234 same-tier and 288 dip attacks per distinct finalist across both War runs. The guide reports equal-weight build averages within each tier. Ranked confirmation runs separately. Neither confirmation roster feeds selection.

## Reproduction and performance

- `--control N` screens N layouts from each of the previous procedural and template generators, using the earlier structural shortlist and War/CWL picker. Zero disables it. Both pipelines use the same simulator and confirmation seeds. Their selection budgets differ. Compare the stage times in `timings.json` and the number of rows screened before comparing throughput.
- `--epochs 15` enables the optional PyTorch ensemble with CUDA when available. Use the Python environment containing the ML dependencies. The ensemble learns from pilot reports and heatmaps with wall-grouped validation. A nonpositive out-of-fold rank correlation disables learned proposals. Positive correlations can still be noise. The model gets at most half the exploration slots. Predictions never count as wins. Check `critic.json` and `acquisition.json` before attributing changes to the model.
- The CLI keeps a bounded, process-local cache of selected visible plans for identical scout configurations. Hidden edits reuse plans within a batch. Every scored fight still runs with that layout's real hidden defenses. Hinted and traced runs bypass reuse.
- `th17 generate --legacy` reproduces the earlier procedural seed stream. New procedural genomes separate the partition seed from entrance choice and width. For an edited candidate, use its full layout to replay it. A parent's genome cannot reconstruct local edits.
- `--strict` rechecks input layouts in batch evaluation. The driver also checks row order, roster, seed count, finite outcomes and mode. Keep generated campaigns, checkpoints and local replay records out of version control.

Run `python -X utf8 -m unittest discover -s scripts` for the Python checks. Run the workspace formatting, test and Clippy commands from AGENTS.md for Rust.
