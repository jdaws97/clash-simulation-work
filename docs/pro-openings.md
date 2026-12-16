# Reading and breaking the opening

This TH17 experiment starts with an attacker's decision. Can the Queen and Duke take enough value from opposite sides to open a path for the main army? Search for the line on a visible village, try to break it, scout again and play the attack on both layouts. A layout name or a high geometry score cannot settle the comparison.

## Evidence behind the decisions

| Observation | Implemented decision | Limits |
|---|---|---|
| [Blueprint's Hydra walkthrough](https://blueprintcoc.com/blogs/town-hall-18/best-th18-hydra-army-link) uses Duke and Queen on opposing flanks and sends the air push between them. [Stars' attacks](https://blueprintcoc.com/blogs/coc-legend-league/new-best-legend-attacks) give further context. | Add a two-flank proposal when the army carries both tools. Start with the Duke, follow with the Queen and position the two heroes on opposite sides of the entry axis. | The geometric filter describes an opening. It cannot confirm a clean funnel, an isolated corner cleanup, or the timing of Earthquake. |
| [Ninj's Backpack Throwers](https://blueprintcoc.com/blogs/coc-attack-strategies/ninj-backpack-throwers-pro-tips) attacks a Rage Tower before the main push. [TH19 Throwers](https://blueprintcoc.com/blogs/town-hall-19/top-3-th19-army-links) also use opposing flanks. | Allow equipped Thrower builds to propose the same opening. Count Spell Towers and Clan Castle, skip air-only targets for a ground push. | No fixed bonus for a specific tower. The guides do not establish a numeric value for it. |
| [Blueprint's anti-Duke designs](https://blueprintcoc.com/blogs/town-hall-18/best-th18-anti-dragon-duke-base-links) separate important defenses. [TH17 examples](https://blueprintcoc.com/blogs/town-hall-17/best-th17-base-layouts) use spaced defensive coverage. | Keep dangerous Arrow lines even if their general score is low. Exchange an exposed defense with a same-size site and scout the entire modified village again. | One swap can leave another attack stronger. Audit success only qualifies a candidate for testing. |
| [Supercell's damage table](https://supercell.com/en/games/clashofclans/blog/news/state-of-gameplay-part-2/) specifies double Giant Arrow damage against Air Defense. | Use one damage rule in combat, scouting and aiming. Other targets including Sweepers take normal damage. | The damage table does not establish the hitbox, aim or timing. |

[Bob the Builder](https://www.youtube.com/watch?v=rYehPsOcKw4) and [Sawan](https://www.youtube.com/watch?v=-Skwv7AvFVo) are additional video leads from indexed descriptions. The evidence here comes from written guides and official mechanics. No frame timings were extracted. Older TH18 examples inform strategy, not current balance or attack frequencies.

## How to read the results

- The cyan line is the Queen's predicted aim. The orange line is a center-directed Rocket Backpack estimate. Rings are projected removals on the visible village. Yellow requires both abilities. The display shows a threatening pair before an entry is chosen. Actual attacks can choose another pair, walk, turn or miss.
- The forecast compares distinct key targets removed, then damage capped at the HP available. The order, hit radii and angular tests are engineering assumptions. The implementation does not give the attack plan or base points for matching the forecast.
- The planner compares this proposal with the existing plans using the same hidden-state samples. Existing army, movement, spell timing and search heuristics still matter. The focused comparison uses no learned hints and gives each build equal weight. Ranked compares mean simulated defender trophies against TH18 and TH19. War compares triples across all three levels.
- The air route study uses only two attack families and separate seeds. Keep those results separate from the broader roster. Repetitions within a scouting seed can share plans. Compare seed by seed and use fresh seeds after selecting candidates.
- Use friendly challenges to record the first targets hit, surviving Air Defenses and Sweepers, the first split, siege release, Clone placement, Tome timing, time left, stars and destruction. Check these events before inferring a balance problem from the final stars. TH19 uses adapted builds. This experiment cannot establish a live defense rate.

## Air attack checks

The flight viewer lists deployment order, casts, barrel launches and direct copies. Separate a plan's intended target from the troops actually copied.

- The current TH18 mass Totem stress army has nine camp Totems and four donated Totems. The Hydra guide above uses four Totems and a different composition. Treat this stress army as a specific counter. Its frequency in live matches is unknown.
- The Blimp model adds 1.15 seconds after the death blast to release all passengers. [Existing video measurements](VIDEO_MEASUREMENTS.md) contain one clean arrival at the Town Hall. Manual release and early destruction may behave differently.
- The Clone planner aims at a live Super Yeti where available. The simulation processes eligible units by spawn time, then spawn sequence. An older Balloon in range can use the spell capacity before a Super Yeti. This ordering needs independent verification. Check troop mix before interpreting a Hydra result as a Super Yeti clone.
- [Blueprint's December 2026 CWL release](https://blueprintcoc.com/blogs/coc-base-layouts/best-cwl-base-every-th) includes a TH17 reference layout. Public popularity cannot establish its hold rate.

## Reproducing a comparison

Run from the repository root using a legal TH17 layout and a fresh directory. The comparison keeps every generated swap and the original in the same guide.

```powershell
cargo build --release --offline -p clash-cli
python scripts/th17_openings.py local/war.json --out local/compare-01 --limit 4 --seeds 819127 178913 586297
```

For individual stages, use fresh output files. The audit accepts a layout JSON. Batch evaluation accepts JSONL records with id, style and layout fields.

```powershell
target/release/clash.exe th17 audit local/war.json --opening-repairs local/openings.jsonl --limit 4
target/release/clash.exe th17 batch-eval --focus --th19-dips --layouts local/openings.jsonl --out local/checked.jsonl --seed 819127 --confirm
```

Add `--ranked` for ranked scouting. Only use `--baseline` for a control in focused evaluation. It records failed design checks in `baseline_audit` while retaining strict village admission. A failed control cannot enter the repair pool through this option.
