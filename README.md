# Clash Lab

Clash Lab builds max TH17 Clash of Clans layouts and looks for attacks that beat them. Use it to choose candidates for friendly challenges. A simulated triple rate describes a specific roster and scouting budget. It has no established conversion to live War or ranked results.

## Build and compare

Run from the repository root with Rust and Python 3.10 or later. The core search uses only the Python standard library. Give each search a fresh output directory.

```powershell
cargo build --release --offline -p clash-cli
python scripts/th17_search.py --out local/search-01
Start-Process local/search-01/TH17.html
```

The offline guide contains a 44 × 44 grid, layer controls, banner assignments, defense modes, Clan Castle contents, attack results and the strongest same-level counter. Use one-based coordinates in the guide. JSON stores zero-based coordinates. Build manually in the village editor. The JSON is an input to Clash Lab.

The default budget generates 175 candidates per generator and screens 16 per generator. Change it with `--pool`, `--screen`, `--threads` and `--seed`. Add `--air-defense` for another procedural population with four dual-mode X-Bows, one or two single Infernos, air-oriented traps and varied Clan Castle defenses. The default seed is 441201. Keep campaigns, replays, checkpoints and personal records under ignored local/ or private/ directories.

## Search for TH17 War and CWL routes

Run the [route search](docs/route-search.md) to design around likely entries, compare local repairs against each parent and keep different layouts in contention. The optional control runs the earlier selection method alongside the new one. The final guide shows both results.

```powershell
python scripts/th17_routes.py --out local/routes-01 --control 16
Start-Process local/routes-01/TH17.html
```

## Test the Queen and Duke opening

Use the [opening study](docs/pro-openings.md) to compare an existing TH17 layout with small defensive edits. Each candidate gets fresh scouting. The offline guide shows the projected lines on the Opening layer, alongside separate ranked and War results.

```powershell
python scripts/th17_openings.py local/war.json --out local/compare-01 --limit 4 --seeds 819127 178913 586297
```

## Focus on Dragons, Throwers and RC Root Riders

Use a JSONL shortlist with unique `id`, `style` and `layout` fields. Run from the repository root.

```powershell
python scripts/th17_matchups.py --layouts local/search-01/finalists.jsonl --out local/matchups-01
```

Add `--matrix` to screen all 16 ordered tower pairs. Both fixed sites must pass the coverage audit for Rage and Invisibility. The Rust CLI accepts `th17 batch-eval --focus --th19-dips` for individual batches. Use `--ranked` for trophy tests. The Python script scores the per-army rows separately from the CLI's general summary.

The fast screen tests 15 builds twice. War traffic suggests alternative trap placements and ranks 1,024 joint Firespitter and Sweeper orientations. The best estimated bearings, trap edits, combined edits and unchanged parents get fresh scouts. Confirmation runs nine battles for each of 24 builds on a new seed. Read `picks.json`, `ranked.json`, `war.json` and the per-army reports in the output folder.

The assumed mix is 45% Dragons including Hydra, 40% Throwers and 15% RC Root Riders. Each family splits its weight equally among variants. Ranked maximizes defender trophies against TH18 and TH19 equally. War/CWL minimizes the worst triple rate, then averages the family maxima and family means with equal weight for TH17, TH18 and TH19. Check for saturated counters even when a layout wins. These weights are a scenario, not observed attack frequencies.

## What the search measures

1. The default Rust generator splits space into shared-wall compartments with a wall budget, assigns room roles and packs buildings. It still favors rectilinear layouts. The comparison group uses ten historical templates via `--templates`. Both paths use the same audit. Template names describe geometry. Always use the actual defense modes shown in the guide.
2. The builder checks the inventory, all 325 walls, interior deployment holes, wall blobs and alleys, storage protection, trap spacing and five-tile Queen access to key defenses. The exterior flood ignores removable buildings. The aim heuristic compares approaches to the Town Hall and Monolith after losing the nearest Air Defense. Geometry helps shortlist layouts. It cannot establish defensive strength.
3. The fast screen uses eight TH17, four TH18 and four TH19 armies with two battle seeds per army. War planning samples possible hidden defenses from the visible base, tests alternate entries and then plays the selected plan on the full base. Ranked uses a smaller scouting budget. Army legality and troop housing are checked before evaluation.
4. War selection combines the ordinary and stress screens. It takes the strongest attack in each same-level family, then minimizes the worst triple rate, top three and mean. Ice Hound Hydra has its own group. A siege or spell swap can expose a weakness without multiplying a family’s votes. CWL selection prioritizes the worst dip and stars conceded on dips. Ranked maximizes average defender trophies per attack, with Town Hall survival as a tiebreaker. The separate confirmation tables give each army equal weight within the relevant roster. Actual opponent frequencies may differ.
5. The script freezes the screen picks before testing. Two confirmation runs use 13 TH17, eight TH18 and eight TH19 builds with nine battles per build per mode. Screening uses the base seed plus 10000. Confirmations add 30000 and 80000. They reuse some army families and each group of nine battles shares one selected plan. Inspect per-army failures even when the mean looks good.

The square and diamond views show the same grid. The War and CWL guide columns show the fraction of attacks that took all three stars. The ranked column shows trophies kept. The tab names identify how the candidates advanced. A screen winner can lose in confirmation.

## Optional GPU comparison

Use a Python environment with NumPy and PyTorch. CUDA is used when available.

```powershell
.venv/Scripts/python.exe ml/compare_search.py local/search-01 --confirm
.venv/Scripts/python.exe -m unittest discover -s ml -p test_search.py
```

The critic learns from War results and spatial heatmaps. The attacker uses planes 0 through 31 plus the visible Giga Bomb on plane 33. Start a new policy and replay buffer after this change. Older 32-plane policy checkpoints are incompatible. Validation keeps rotations and reflections of a wall plan together and computes normalization on the training fold. The comparison removes previously screened wall plans, then gives the critic and the geometry rule eight choices per generator. The two methods share trial conditions. With `--confirm`, the top two by War/CWL composite score from each method enter both broad trials and appear in the guide. Run independent campaigns before treating the result as reliable. Neural predictions alone never count as battle results.

`ml/coevolve.py` is a separate experimental mutation loop. It rejects replay buffers from incompatible scoring versions. Its attacker proposes entry angles from visible channels and keeps the compiled timing. Candidate generation and deployment legality stay in Rust.

## Inspect an individual layout

```powershell
target/release/clash.exe th17 audit local/search-01/cwl.json
target/release/clash.exe th17 eval local/search-01/cwl.json --confirm --th19-dips --seed 471201 --out local/search-01/report.json
target/release/clash.exe th17 eval local/search-01/cwl.json --confirm --th19-dips --ranked --seed 471201 --out local/search-01/ranked-report.json
```

Use the th17 commands for the current inventory. They add the Squad Barracks and default to no historical Crafting Station. TH19 attackers use the offense overlay and adapted TH18 compositions with expanded Clan Castle capacity. Squad combat, some newer abilities and complete TH19 army diversity are missing. This search has no TH12, TH18 or TH19 defender generator. It does not model an entire war with adaptive cleanup hits.

## Validation priorities

- Challenge the same layout with mass Totem Sky Wagon Dragons, RC charge Dragons and a ground smash. Record the build ID, actual army, entry side, spell placement, Town Hall fall, stars, destruction and time. Keep first hits separate from repeat attacks.
- Check a replay against the simulator before adjusting scores. Look for differences in early targeting, Totem placement, barrel timing, hero paths, spell use and defense activation. Uniform triples across layouts give the search little information about how to improve.
- Keep a separate set of real defenses for validation. Avoid mixing personal records or generated campaigns into source control.

## Replay checks

Run `target/release/clash.exe th17 probe local/search-01/cwl.json --confirm --out local/war-cwl.json` after building. Add `--ranked` for a separate run. The ten TH17 probes use the existing visible scouting and legality checks. They log deployment steps, actual spell casts, stars, destruction and elapsed seconds. The search uses them in its War screen and as a CWL tiebreaker. The broad confirmation roster remains separate. Run `th17 batch-eval --probes --fast` with the ordinary layout and output arguments to evaluate this stress set directly.

The [CWL roster](https://www.youtube.com/watch?v=AO5xIQj7r74&t=29s) supplies the five Root Riders and twelve Valkyries. The paired test delays the main group until at least 50 seconds, within the two sampled deployment windows. The [Hydra roster](https://www.youtube.com/watch?v=irSl2_fharQ&t=289s) supplies the Ice Hound variant. The [revenge opening](https://www.youtube.com/watch?v=WeRHnYL2FLY&t=17s) supplies an eleven-Invisibility test. The Hydra build uses the linked hero equipment and pets. The other two approximate gear and reinforcements. All three assume max levels. The siege and spell swaps are synthetic comparisons. Each variant scouts independently with shared seeds.

Keep source notes under local/. Run `python scripts/replay_review.py local/observations.json --probes local/war-cwl.json --out local/Review.md`. Use the sample in `scripts/test_replay_review.py` for the JSON array entries. Each frame contains video second, live battle seconds remaining, damage percent and remaining count of the tracked troop. Only use the live 180-second clock. Replay countdowns can end at zero on early finishes. Use mode `guide` with an empty frame list and a video `start` second for strategy references.

The report uses the later of the [TH19 release](https://supercell.com/en/games/clashofclans/blog/release-notes/the-clash-of-titans-update-is-rolling-out/) and 28 days before review. Supply `--patch YYYY-MM-DD` after a newer balance change. A dated example needs a verified matchup, `tiers_verified`, `battle_date` and `date_evidence`. Upload dates alone cannot establish battle age. Edited highlights and selected wins are unsuitable for estimating army frequencies or hold rates.

## Diagnose Sky Wagon and Clone Blimp Hydra

For a single TH17 layout, run the normal visible scout with the TH19 offense overlay. Each of the six army and tier combinations keeps its winning plan for all paired trials. Use a fresh output path for each layout, mode and seed.

```powershell
target/release/clash.exe th17 probe local/war.json --air --confirm --seed 275011 --out local/air-war.json
target/release/clash.exe th17 probe local/ranked.json --air --ranked --confirm --seed 711821 --out local/air-ranked.json
python scripts/air_review.py local/air-war.json local/air-ranked.json > local/air.md
```

The full trial checks the normal evaluator's triple rate, mean destruction and duration. Only full inventories compete in scouting. Other trials are sensitivity tests with the same battle seed. They can change later targeting and reactions. Some removals leave an army unchanged, such as removing Duke gear from TH17 Hydra. TH17 Hydra carries no Totem and skips that trial.

- `mode_timing` enables the War Pro or Legends execution profile after scouting. The normal evaluator uses perfect execution timing. Neither profile measures human error rates.
- `queen_adjacent` shifts the intended Queen deployment by one tile along the edge before legal placement snapping. It changes her path as well as her shot.
- `no_siege_cc` removes the siege and its passengers. Donated spells remain available. `no_cc_troops` leaves the siege and built-in barrel troops intact. `yeti_only` removes other passengers without replacing their housing.
- `direct_copies` counts actual Clone spell spawns by troop. The `clone/` entries under `units` can include their offspring. The Hydra plan aims at a Super Yeti when available, but any eligible troop in the spell area can consume capacity.
- `no_arrow_building_damage`, `no_backpack_building_damage` and `no_both_building_damage` switch off just the specified structure hits. Heroes retain their passive boosts, movement and damage to defending units. Later paths and casts can diverge. TH17 Hydra uses a Royal Champion in place of the Duke, so only the Arrow control applies.
- `no_gear` retains heroes and pets and removes both active and passive equipment effects. The damage counters for Totems and Tome cannot be added to estimate the hitpoints saved.
- `peak_rage_housing` includes live recipients with a lingering Rage Gem boost. The model reserves space until expiry and fills available slots at each 300 ms pulse. The [260-space cap](https://supercell.com/en/games/clashofclans/blog/release-notes/the-clash-of-titans-update-is-rolling-out/) is documented. Reservation order is a simulation assumption.
- `air_siege` measures Sky Wagon or Battle Blimp flight at the end of each tick. Air Defense range and locks count only active Air Defense buildings. Other sources such as X-Bows contribute to damage taken. Trap damage is a subset of total damage. `wagon_launches` records launch times in battle seconds, with projectile flight still to follow.

## Inspect siege routes

Use `--air-routes` instead of `--air` to replay only the six full builds after scouting. The viewer reads the original layout and one or more probe reports per case.

```powershell
target/release/clash.exe th17 probe local/war.json --air-routes --confirm --seed 275011 --out local/war-route.json
python scripts/air_routes.py --case local/war.json local/war-route.json --out local/routes.html
```

Repeat `--case` with another layout and its reports to compare placements. The route samples a live siege every half second, in village coordinates. Per-site durations use every simulated tick. A destroyed site counts as destroyed only while the siege crosses its former range. Each site is counted independently, so overlapping rings can contribute twice. The flight summary counts overlapping rings once. A lock records the target at the end of a tick. A projectile may arrive after that lock has changed. Damage is reported separately by source. The attacker has no access to these observations.

The full-battle panel uses `route.combat`. Building HP removed excludes walls and overkill, includes HP restored by repairs and separates clones from their originals. `opening_hp` covers t < 20 seconds, `ad_hp` covers Air Defenses throughout the battle. Both are subsets of `building_hp`. The milestone rows count live, deployed Dragons and Dragon Riders including reinforcements and excluding clones. Missing rows indicate a threshold the attack never reached. `cadence` measures consecutive strikes by the same unit on the same target. `missed_direct` and `direct_resolved_raw` cover only direct building projectiles resolved against attacking units.

## Rust checks

```powershell
cargo fmt --all -- --check
cargo test --workspace --offline
cargo clippy --workspace --all-targets --offline -- -D warnings
```
