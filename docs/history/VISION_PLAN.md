# Vision: full action records from attack videos

Goal: turn unedited attack videos (Patman2013's ranked sessions first) into
replayable records: the defending base, every deployment with its tile
position and time, hero deploys and abilities, and the real destruction curve.
Each record then runs through `clash fidelity observed`, like the user's
recorded Maroon attack, so the simulator can be checked against hundreds of
real human attacks.

The VA2 pilot ([ACTION_RECORDS.md](ACTION_RECORDS.md)) showed that hand-written
template matching recovers troop and spell timing (about 75% recall, 0.1 s)
but not drop positions, hero actions or base layouts. Those need a trained
detector.

## Architecture

- `vision/` is a separate Cargo workspace with its own lockfile, so the
  simulator workspace keeps zero external dependencies and its offline gate.
- Rust only, using [Burn](https://burn.dev) 0.22.1: the CUDA backend trains and
  runs on the local RTX 4090 inside WSL (CUDA 12.6); the `flex` backend runs
  tests on CPU.
- Models are small CenterNet-style detectors: a convolutional backbone that
  outputs a heatmap per class plus offset and size. Simple to train and fast
  enough for video.
- The vision tools write JSON (detections, grid fits, layouts, positions) that
  `clash-vidmine` and `clash-dataimport` consume. Weights and generated
  datasets live in ignored `local/vision/`; only code, configs and small
  reviewed label files are tracked.
- No game files are extracted or decompiled. All imagery comes from video
  frames and screenshots.

## Phases and gates

| Phase | Work | Gate before moving on |
|---|---|---|
| V0 | `vision/` workspace, Burn on the 4090, tiny training smoke test | GPU training runs on Windows; CPU tests pass |
| V1 | Labelled data: building boxes projected from the 14 digitized reference screenshots (grid fits + layouts); a sprite bank cut from them; a synthetic composer that places sprites on the isometric grid under random zoom/pan/occlusion | Overlays of projected labels reviewed by eye on every real screenshot |
| V2 | Building detector + isometric grid fit -> layout JSON (type, tile, TH level; walls) | Leave-one-base-out on real screenshots: >=95% of defenses found within 1 tile; held-out hand-labelled Patman scouting frames |
| V3 | Battlefield unit detector + camera tracking -> deployment tile positions | <=2 tiles median error on hand-labelled deployments |
| V4 | Hero card-state classifier -> hero deploy and ability times | >=90% recall, <=0.3 s on hand-labelled attacks |
| V5 | Export observed-replay JSON per attack; run `clash fidelity observed` | Real vs simulated curves for every processed attack, with quality flags |

Building levels come from per-level sprite matching (ClashKing renders of every
level of every building). The Town Hall is inferred from those levels: the
lowest hall whose caps (`clash dataimport account caps --th N`) allow 90% of the
confident matches. Matching then repeats within that hall's caps.
Hidden traps and Clan Castle contents stay declared assumptions.

## Data rules

Videos are downloaded one session at a time and deleted right after
extraction. Frames used for labels are kept only as small crops or labelled
JSON under ignored `local/`. Hand-labelled validation sets are frozen before
any model is evaluated on them.

## Results (2026-10-26)

Detector (`clash-vision train`): CenterNet-style, 44 classes, trained on
random crops of the 12 training screenshots (rb10 and t18d held out). det-v3
adds copy-paste synthesis: sprites of every level pasted on real crops.

Held-out screenshots, 36 px per tile, threshold 0.3:

| Model | Defenses recall | Defenses precision | Other recall | Walls recall |
|---|---|---|---|---|
| det-v2 (corrected labels) | 0.77 | 0.58 | 0.85 | 0.93 |
| det-v3 (+ sprite synthesis) | 0.79 | 0.59 | 0.89 | 0.92 |

Real video frames (`clash-vision gold-eval`): 115 buildings on 3 keyframes
(Patman2013, two full-base scouting views from other channels), labelled by
sprite-assisted review (`clash-vision assist`). Gold frames are incomplete, so
only recall and class accuracy are exact. Gold candidates were seeded partly by
det-v2, which favours det-v2.

| Model | Threshold | Found within 1 tile | Class correct (of found) |
|---|---|---|---|
| det-v2 | 0.3 | 0.78 | 0.98 |
| det-v3 | 0.3 | 0.85 | 0.99 |
| det-v3 | 0.2 | 0.91 | 0.98 |

Layouts (`clash-vision layout-eval`, det-v3, threshold 0.3): the grid is fitted
from the detections themselves (scale within 0.4%, sub-tile offset mostly
under 0.05 tile), detections snap to tiles, and the result is compared with
the true layout (type and exact tile, best whole-tile shift).

| Screenshots | Buildings recall | Buildings precision | Walls recall | Walls precision |
|---|---|---|---|---|
| all 14 | 0.90 | 0.92 | 0.99 | 0.99 |
| rb10 (held out) | 82/94 | 82/92 | 314/323 | 314/322 |
| t18d (held out) | 60/93 | 60/82 | 265/300 | 265/277 |

The remaining misses are buildings the detector never proposes: lowering the
threshold to 0.15 does not recover them, colliding footprints are duplicate
peaks, and sprite search at the empty grid spots scores the true type low
(occlusion), so it adds nothing. The V2 gate (95% of defenses within 1 tile)
is not met; detector recall is the limit, worst on t18d (zoomed in, TH18 art).

det-v4 (16k steps instead of 8k) overfits: layouts on the training screenshots
improve (buildings 0.94 / 0.95) but held-out ones drop (t18d 55 vs 60
buildings) and real-frame gold recall falls to 0.76 (det-v3: 0.83). det-v3
stays the default.

Town Hall inference from building levels: 14/14 correct on the labelled
screenshots (10 TH16, 4 TH18). Only TH16 and TH18 are tested so far, and the
sprite anchors were calibrated on these screenshots.

Known gaps: overlay masks come from pixels that stay static across a video's
attacks, so panels whose contents change (another army in the bar) are only
partly masked, and about 10 of 49 videos get almost no mask; frames zoomed out
below ~12 px per tile are not handled.

## Deploys and first video replays (2026-10-27)

One Patman session (WRFPgMQfRmI, 1280x576, attacks 1, 6 and 18; the video is
deleted after extraction) now runs end to end: `clash-vision deploys` ->
`clash-vision export-replay` -> `clash fidelity observed`.

- Tap points: the game draws a pale disc where a troop, spell or hero is
  released (from about 0.1 s before the troop count drops, gone 0.45 s
  later). `deploy::locate` finds it by raised whiteness against its
  surroundings, then checks shape (round), colour (pale, unsaturated) and
  life (new against the frame before, gone in the frame after). On the 7
  hand-placed VA2 points it is within 6 px on 4; the misses are two hero
  points whose times are not tap times and a double tap where it picked the
  second balloon. Troops and heroes must land on deployable ground (outside
  buildings plus a 1-tile border, and walls); when no candidate does, the
  strongest is snapped to the nearest deployable tile.
- Heroes: the card reader's hero states flicker, so `heroes` finds each hero
  card in the scrolling bar by portrait and reads the thin health bar a
  deployed card shows. Attack 18: Warden 3179.8 s (tap disc 3178.1 s), Duke
  3234.8 s, Queen 3237 s, King 3261 s.
- Grids: each tap frame's own layout is matched to a base stitched from
  frames every 2 s (buildings decide the whole-tile shift because walls
  repeat; 12+ buildings and a margin of 5 to stitch, three sightings per new
  object). Frames that do not align take the nearest aligned moment plus
  tracked camera motion (tracking alone drifts over a whole attack).
- Replays: armies come from the explicit inventory (no share code), defender
  levels from the layout (TH18 caps), and the real curve from the damage
  counter. Declared assumptions: no traps, empty Clan Castle, four defending
  heroes, fallback hero loadouts; Clan Castle troop releases are not
  extracted.

Simulator against the real attacks (attacks 1 and 6: 3 stars, 100%; attack 18: 2
stars, 87%), curve mean
absolute error in percentage points:

| Stage | Attack 1 | Attack 6 | Attack 18 |
|---|---|---|---|
| troops and spells only | - | - | 37.6 |
| + hero deploys | 28.4 | 16.5 | 29.1 |
| + deployable-ground rule | 28.0 | 17.6 | 22.8 |
| + strongest blocked tap snapped to legal ground | 26.5 | 16.5 | 19.6 |
| + Siege Barracks deploy (card health bar), army's own heroes only, same fallback for heroes and siege | 14.3 | 8.9 | 20.1 |

The simulator still under-predicts every attack (final 42-72% vs 87-100%). Known
gaps, largest first by judgement: about a quarter of base buildings missing
from the stitched layout, about half of late-battle taps unconfirmed by eye,
defender levels/traps/Clan Castle assumed, hero equipment unknown.

### All 18 attacks of the session (2026-10-27)

Every attack of WRFPgMQfRmI through the same chain (`local/scratch-vs/vall.sh`,
replays in `local/vision/replays-all`, `clash fidelity observed --levels
engine`, 6 seeds). Only attacks 1, 6 and 18 have hand-checked VA2 drafts; the
other 15 reuse attack 18's inventory (ASSUMED: the session opens every attack
with the same roster). The real curve and result come from the card reader's
damage counter.

| Attack | Real final % | Sim final % (mean) | Curve MAE | Curve bias |
|---|---|---|---|---|
| 1 | 100 | 52 | 15.6 | -12.7 |
| 2 | 100 | 47 | 19.9 | -18.7 |
| 3 | 100 | 50 | 18.4 | -17.7 |
| 4 | 98 | 35 | 26.9 | -26.9 |
| 5 | 100 | 62 | 11.7 | -11.7 |
| 6 | 100 | 68 | 11.0 | -11.0 |
| 7 | 98 | 56 | 21.1 | -21.1 |
| 8 | 100 | 43 | 19.1 | -18.5 |
| 9 | 100 | 31 | 29.8 | -29.8 |
| 10 | 100 | 32 | 24.6 | -24.6 |
| 11 | 97 | 47 | 22.2 | -21.4 |
| 12 | 100 | 53 | 15.4 | -13.3 |
| 13 | 100 | 71 | 5.6 | -1.7 |
| 14 | 100 | 51 | 16.8 | -15.9 |
| 15 | 98 | 35 | 21.3 | -21.2 |
| 16 | 100 | 53 | 12.3 | -10.6 |
| 17 | 96 | 55 | 16.7 | -16.7 |
| 18 | 87 | 50 | 20.7 | -20.7 |

- Curve MAE mean 18.3 (median 18.8); the three hand-checked attacks 15.8, the 15
  with an assumed army 18.8. Bias is negative on all 18 (mean -17.5). (Table
  from the first run; after the spell-count fix below every attack is within
  1.1 points of it.)
- Final destruction: real mean 98.6%, simulated mean 49.5%. Every simulated run
  ends with the offense exhausted. The curve MAE hides this: both curves are
  low early, so the gap at the end is far larger than the average gap.
- Attacks 1, 6 and 18 scored 15.6 / 11.0 / 20.7 here against 14.3 / 8.9 / 20.1
  the run before, with identical taps. The stitched bases differed by a few
  buildings (attack 1: Town Hall at 32,19 vs 33,20; a Ricochet Cannon vs a
  Builder's Hut at 16,12): where two stitched objects overlapped, the exporter
  kept whichever came first in hash order. Fixed: the most-sighted object now
  comes first. The run-to-run spread above (1-2 points) is that noise.
- Attacks 6 and 12 stitched only 78 and 25 wall tiles (others 250-320): their
  wall detections did not survive stitching, so those bases are wall-light.

A systematic ~50-point shortfall in final destruction across 18 attacks by one
player points at something common to all of them rather than tap noise.
Checks so far, one at a time:

- Spell counts: a tap whose count dropped by 2-3 (quick repeated Earthquakes
  on one spot) was exported as one spell (19 of 37 Earthquake casts lost).
  Fixed in `export.rs`; effect under 1 point on every attack.
- Missing troops: the replays carry about three quarters of the inventory's
  troop housing (typically 2 Rocket Balloons, 1-2 Super Minions, Headhunters
  and some Wall Breakers short). DIAGNOSTIC ONLY (`local/scratch-vs/vaugment.ps1`,
  `local/vision/replays-aug`): adding every missing troop at its type's last
  tap raises the simulated final by 3-5 points and the mean MAE from 18.2 to
  17.1. Real, but not the main gap.
- Where the attack stalls (attack 6, `vmap.ps1`): the simulated attack clears
  the top and right of the base and stops; the bottom-left quarter (X-Bow,
  Monolith, sweepers, Scattershot) stands untouched at the end. The real attack
  took it all.
- Defender Town Hall: sprite inference on each keyframe says TH18 for 16 of 18
  attacks (attacks 1 and 6 read TH17 on weak or borderline evidence). The TH18
  cap assumption is not the gap.
- Hero equipment: the compiler's fallback loadout matches what the card shows
  where checked (Warden: Rage Gem, a blue pet consistent with the Electro Owl;
  ground mode, boot icon).
- Hero lives: the card reader's grey-card times are not deaths (attack 18's
  Warden card went grey 2 s after deploy, ability, and kept its health bar).
  The health bar is the ground truth: new `clash-vision hero-lives` reads it
  every 0.25 s (fill from the slot's left end, red and yellow included). On
  attack 18 the sim's Queen and King outlive the real ones and its Duke and
  Warden die earlier: no one-sided hero error. The real Warden sat near 5%
  for about 25 s and then refilled to full within 4 s (healers or a Revive;
  the engine models Revive, but the replays almost never contain the cast).
  The reader still breaks lives into pieces where the bar blinks (about 1 s
  on, 1 s off); gaps under 3 s need merging before its numbers are used.
- Stitching determinism: two runs on the same video gave different layouts
  (fixed above); attack 1 now gives byte-identical deploys output twice.

### Degradation test on an exactly known attack (2026-10-27)

The user's recorded Maroon Machine defense (`data/source/replays/2026-10-21-maroon-machine.json`:
exact base, account levels, traps, share-code army) simulates within 2-4
points of the real curve. `local/scratch-vs/vdegrade.ps1` damages one input at
a time the way the video pipeline does (`local/degrade/maroon`, `--levels
engine --strength raw`, 6 seeds):

| Variant | Curve MAE | Bias | Final % per seed |
|---|---|---|---|
| exact | 3.2 | +2.7 | 100 95 96 100 100 100 |
| 25% of buildings dropped (3 draws) | 9.6-11.1 | +9.5 to +11.1 | all 100 |
| 30% of walls dropped | 2.6 | +2.0 | 98 95 100 100 100 100 |
| no traps | 5.8 | +5.7 | all 100 |
| TH16 cap levels | 2.3 | +0.7 | 100 100 100 98 100 94 |
| TH18 cap levels (Town Hall set to 18) | 2.7 | -1.7 | 100 88 100 95 98 94 |
| 25% of troop drops removed | 8.1 | -7.9 | 86 76 90 85 88 82 |
| no Clan Castle troops or spells | 4.0 | -3.6 | 93 92 98 93 96 98 |
| no hero abilities | 2.2 | -0.3 | 100 86 96 100 100 100 |
| hero abilities 20 s late | 1.7 | +0.9 | 100 93 100 100 100 97 |
| tap noise 3 tiles (`--jitter 3`) | 2.8 | +1.5 | 100 93 94 88 99 100 |
| all of the above except jitter ("video-like") | 3.8 | +3.6 | all 100 |

No error of the kind the pipeline makes, alone or combined, turns this attack
into a ~50% one; only missing troops cost more than a few points. Caveat:
this is a TH17 attacker with TH18-level troops against a TH16 base, a
lopsided matchup that tolerates damage; Patman's are TH18 against max TH18.
Missing buildings bias the curve UP (fewer buildings, each worth more).

### Revive audit (2026-10-27)

Supercell's 30 Aug 2026 patch notes: Revive "can now be cast directly onto a
fallen Hero's icon" (select the spell, tap the downed hero's pulsing icon) and
revives the hero "exactly where they fell". The army-bar Revive card (winged
bottle, level 3) read at the end of each attack:

| Revive used | Not used | Card off-screen at the end |
|---|---|---|
| 2, 4, 5, 6, 8, 9, 10, 11, 13, 14, 17, 18 | 1, 3, 12, 16 | 7, 15 |

The card reader recorded a Revive count drop only in attacks 7, 8, 11 and 17,
so at least 9 real Revive casts (2, 4, 5, 6, 9, 10, 13, 14, 18) are missing
from the replays. Attack 18's Warden refill (5% to full in 4 s) fits one.
Finding them needs the hero-card lives (knock-out, then the bar returns) plus
the Revive card count; the observed-replay controller can then cast Revive at
the hero's death position.

### Hero lives: the Warden (2026-10-27)

`clash-vision hero-lives` (all 18 attacks, `local/vision/deploys/WRFPgMQfRmI-hero-lives.json`),
with blinking merged (gaps under 3 s) and each life's starting fill:
- The Dragon Duke comes back at 0.66-0.70 fill after a knock-out in 9 attacks
  (2, 4, 5, 6, 7, 9, 10, 11, 17), matching the Revive's 70% heal; where the card
  reader did catch the Revive tap (11, 17) the Duke returns about a second
  later. `export-replay --hero-lives` now adds these as hero-targeted Revive
  casts (6 attacks); results moved under 1 point (the Revives come at
  117-156 s, when the sim is already far behind).
- First-life length, real vs simulated (seed row; `fidelity observed` now
  lists every attacker's spawn, death and end position):

| Hero | Real median | Sim median | Sim shorter by >5 s |
|---|---|---|---|
| Grand Warden | 131 s | 31 s | 15 of 18 |
| Dragon Duke | 39 s | 30 s | 12 of 18 |
| Archer Queen | 34 s | 21 s | 8 of 14 |
| Barbarian King | 18 s | 28 s | 3 of 16 |

The Warden is the outlier: deployed at 2-18 s, he survives almost the whole
real attack (attack 6: 13-152 s, lowest fill 0.11). The new `hero_trace` in
the observed output shows the simulated one (attack 6): with Healers behind
him he stays at full health while walking inward attacking buildings himself
(Gold Mine, Air Defense, Gold Storage, Town Hall, Inferno), then a
Firespitter, Inferno and Super Wizard Tower take him from 95% to 24% within a
second at 44 s; no Warden ability is scheduled in that replay. Open questions
for the engine: the ground Warden's targeting and pathing with only
Healers/air troops to follow, his ability use (Eternal Tome) and the burst
damage he takes in the core.

### Video-extraction research (2026-10-27)

Six web-enabled Codex reports, `local/research/video-extraction/*.md`
(briefs in `prompts/`): building falls, unit tracking, spells/CC/abilities,
base reconstruction, new approaches, ground truth. Common recommendations
(claims are leads; the Revive one is verified above):
- Build hand-checked event ledgers for a few attacks first (hero lives and
  Revives, siege/CC releases, building-fall intervals) and use them to judge
  each extractor before training anything.
- Building falls: register each building, compare with its own scouting crop,
  and assign the counter's steps (equal weight per counted building) to
  candidate buildings; output intervals, not false precision.
- Base: the stitcher's thresholds (3 sightings, 12 shared buildings, 2 s
  sampling) drop briefly seen objects; sprite levels are read per building but
  discarded at export (Town Hall caps used instead). Public Roboflow datasets
  include TH18 classes and level-specific labels (licenses and fit unchecked).
- Analysis-by-synthesis: once observed events exist, let the simulator choose
  among a small set of evidence-supported input hypotheses, validated on
  withheld events, never by curve fit alone.
- Owner-recorded friendly challenges with the in-game village export would
  give exact truth packets for benchmarking.

Not yet checked: Clan Castle troops (never deployed in these replays) and the
engine's balance itself.

### Building falls, real vs simulated (2026-10-27)

`clash-vision falls` (`local/vision/deploys/falls-all.json`): every 1 s frame
is aligned to the stitched base; a building in view (outside the HUD) is
detected or not; its fall time is the midpoint between its last detection and
the first of at least 2 missing views, with at most 1 in 5 re-detections after.
107-166 frames aligned per attack; 1439 buildings, 1250 with a fall time.
Noise check: hero banners (63, not destroyable, the sim never removes them)
"fell" 8 times, so roughly 1 in 8 real falls may be a detection dropout; on
attack 6 the fallen fraction tracked the damage counter within about 5 points
but led it by about 3 in the first 10 s. Compared with the seed row of
`fidelity observed` (`all_falls`), `local/scratch-vs/vfallagg.ps1`:

| Real fall time | Buildings | Sim also destroyed | Median sim delay |
|---|---|---|---|
| 0-30 s | 301 | 64% | 18 s |
| 30-60 s | 199 | 66% | 23 s |
| 60-90 s | 298 | 57% | 8 s |
| 90-120 s | 281 | 36% | 1 s |
| 120-200 s | 171 | 31% | -35 s |

Per type (real fell / sim fell, of n): outer and resource buildings mostly
fall in both (Elixir Collector 101/78, Gold Mine 94/77, Army Camp 52/48,
Pet House 9/9), with the sim 0-4 s behind. Core defenses do not: Inferno
39/7 of 41, Firespitter 32/6, Monolith 17/3, Revenge Tower 14/2, Town Hall
15/3, Scattershot 27/9, Sweeper 30/9, Spell Tower 31/10, Multi-Archer 45/13,
X-Bow 60/26; where both fell the sim is 20-100 s later.

So the simulated attack keeps pace for the first 30 s (two thirds of what
really fell is also down, 18 s late) and then fails to break the core: what
really fell after 90 s is mostly still standing in the sim. That matches the
heroes (the Warden dead at a median 31 s instead of 131 s) and attack 6's map
(untouched bottom-left core). The next engine step is to find why the core
holds: first the Warden's path, targeting and Eternal Tome use against the
real attack-6 frames, then the burst from Firespitter, Inferno and Super
Wizard Tower on the hero group.

### Where the 50 points go (2026-10-27)

Sensitivity runs over all 18 attacks (`local/scratch-vs/vrunset.ps1`,
`vcapvar.ps1`, `vlayvar.ps1`; `--levels engine --strength raw`, 6 seeds;
mean simulated final, real mean 98.6):

| Variant | Mean MAE | Mean final | Median Warden life |
|---|---|---|---|
| pipeline replays | 18.3 | 49.9 | 31 s |
| + heroes use their ability when knocked out (`--auto-abilities`) | 15.0 | 61.3 | 35 s |
| + no defending heroes | 13.2 | 67.5 | 45 s |
| auto abilities, defenses at TH16 caps | 13.6 | 66.7 | 42 s |
| auto abilities, TH15 caps | 12.5 | 70.5 | 35 s |
| auto abilities, TH14 caps | 11.5 | 74.5 | 35 s |

`--auto-abilities` (new flag on `fidelity observed`) lets the engine fire a
hero's ability at knock-out; the default stays off. On the exact Maroon replay
it changes nothing.

**Hand-checked ledger, attack 6.** The army bar is crisp: strips every 2 s
(`local/scratch-vs/vledger.sh`) give every card's count over time, and
`clash-vision locate` (new) turns a frame pixel into a base tile (Town Hall
check: 1 tile off). Against the bar, the pipeline replay missed one Super
Minion at 2 s, two of five Healers (14-18 s), the Ice Block (33.5 s, cast on
the Warden and his Healers, frame-confirmed), one of five Earthquakes, one
Rocket Balloon, two Headhunters, two Wall Breakers and a Super Minion, and had
the Clan Castle Rage at 31.8 s instead of ~59 s and a Super Minion at 91 s
instead of ~99 s. The ledger replay (`local/scratch-vs/vledger6.ps1`,
`local/vision/ledger/`), with `--auto-abilities`:

| Defense levels | Curve MAE | Final % per seed | Sim Warden (seed row) |
|---|---|---|---|
| TH18 caps | 5.4 | 74 82 95 84 99 99 | dies at 57 s |
| TH16 caps | 3.9 | 100 100 100 84 100 100 | dies at 92 s |
| TH15 caps | 4.7 | 100 100 100 81 100 100 | alive |

Pipeline replay on the same attack: MAE 10.6, finals ~69. With complete inputs
and human-like ability use the engine reproduces this attack within ~5 points;
the 50-point gap is mostly missing inputs, not engine physics. Caveats: one
attack; hero equipment is still the fallback loadout; the later Headhunter,
Wall Breaker and Super Minion positions are guesses.

Other frame observations (attack 6):
- Defending units carry level badges: 80 and 80 beside red hero banners, 65,
  and 12 on a red winged unit by the Clan Castle at 11 s (most likely a level-12
  Dragon Duke; a defending hero, not a Clan Castle troop as first read). These
  fit four under-levelled defending heroes, against the layout's TH18 caps
  (110, 110, 85, 55). Hero identities are not yet confirmed. (The 89 beside a
  teal drop icon is probably the October event resource, not a unit; Codex
  report `local/research/parallel/defender-badges.md`, a lead.)
- The falls extractor's earliest times are occlusion errors near fights: the
  Clan Castle "fell" at 7.5 s but its label is visible at 25 s.
- A Siege Barracks card turns teal with a release arrow after deploying; that
  is not an unused card (frame 954 shows it landing at 6.75 s).
- The real Warden was raged and alive at (38, 28) at 59 s, the spot where the
  pipeline-replay sim Warden died at 44 s.

Next: read the army bar automatically for all 18 attacks (counts per card
every 0.5 s → complete deploy and spell times; hero cards → ability times).

### Army-bar reader (2026-10-27)

`clash-vision bar-bank` cuts card templates and count-digit glyphs from a hand
spec (`local/vision/bar/patman-spec.json`: 20 cards and 15 count examples from
attack 6); `clash-vision bar` then reads every card every 0.5 s (about 12 s
per attack):
- cards are found by grayscale portrait correlation at two scales (a selected
  card is drawn about 5.5% larger), one card per place, and every match must
  agree with the frame's single scroll offset (cards keep their order and
  spacing along the bar; positions learned from confident matches);
- counts: white glyphs split into columns (a selected card's white border is
  ignored), digits matched by correlation against glyphs from the examples
  (0-6 and 8 known; 7 and 9 not yet seen); a greyed card reads 0;
- a drop is accepted when the new count is the majority of the next five
  readings, so a brief misread cannot stick.

Against the attack-6 hand ledger it finds every troop and spell drop within
about 2.5 s, and it corrected two of my hand readings (both Furnaces went at
~75 s, not 70 and 76; Super Minions at 0.2, 36, 97 and 147 s). Hero cards
change appearance once deployed, so hero deploys and deaths stay with
`hero-lives`, and ability timing stays with `--auto-abilities`.

`export-replay --bar DIR` rebuilds deployments and spells from the bar's drops:
positions from taps of the same card inside each drop's interval (±2.5 s for
tap-time error), then taps there labelled with another card of the same kind
that no drop of their own claims (the pipeline mislabels: attack 6's "Rage" tap
at 31.8 s was the Ice Block), then the nearest tap in time; taps the bar does
not support are dropped. Each replay lists what was filled, relabelled or
dropped under `source.bar`.

All 18 attacks (`replays-bar`, `--auto-abilities`, TH18 caps): mean MAE 13.7
(pipeline replays with auto abilities 15.0, without 18.3), mean final 65.7
(61.3, 49.9), median simulated Warden life 60 s (real 131 s). Attack 6: MAE
7.5, final 83 (hand ledger 5.4, 89: there I put the Ice Block and Rage on the
Warden by eye; the bar replay has them at tap positions 6 tiles and 20 tiles
off).

**Hero and siege deploy times from the bar.** A hero or siege card matches its
undeployed template until it goes down, then looks different (raised, health
bar). `bar` now reports `deployed_t` per card: the midpoint between the last
good match at its place and the first of two in-view misses. Against
`hero-lives` it agrees within about 1 s, and it exposes tap errors: the King
at 24 s instead of 70 s (attack 14), the Queen at 46-47 s instead of ~80 s
(attacks 1 and 2) and at 202.75 s instead of 90 s (attack 4), the Duke at 38 s
instead of 77 s (attack 5); and missing deploys: King (attacks 1, 15), Queen
(7, 12), Siege Barracks (4). The exporter now times heroes and siege machines
from the bar and places them at their own tap within 6 s, else an unclaimed
tap within 3 s, else the nearest tap within 5 s, then 10 s (ASSUMED).

All 18, bar replays with bar hero times, `--auto-abilities`: mean MAE 13.6,
mean final 68.3 (TH18 caps); 74.4 at TH16 caps, 78.3 at TH15 caps. Hero
positions are now the noisiest input: the simulated Queen dies within 5-8 s of
deploying in four attacks (real median first life 34 s).

**Attack 11 frames.** Defending units carry level badges 110, 110, 95 and 25
at 40 s: maxed TH18 King/Queen, Minion Prince and Dragon Duke, not the assumed
King, Queen, Warden and Royal Champion. The real Warden walks the top edge
(39.7,-1) → (31.5,0.5) at 40 s → (30.4,1) at 50 s; the simulated one turns
inward to (37.9,2) → (36.2,4.2) into X-Bow and Firespitter fire.

Fix along the way: `fidelity observed` recorded unit deaths by index into
`attacker_order`, which the engine reorders (Rocket Backpack dashes, Recall);
deaths are now keyed by unit, with every death listed and `alive_at_end`.
The Warden numbers above were unaffected (he enters before any reorder); some
Queen and pet lives changed.

### Parallel research (Codex, 2026-10-27)

`local/research/parallel/`: two web-enabled read-only reports.
- `engine-stats.md`: the registry matches current game data for Earthquake 5-7,
  Ice Block 1-3, Invisibility 4, Revive 3, Rocket Balloon 11, Super Minion 12,
  Healer 9, Druid 4, Furnace 3, Headhunter 3, Grand Warden 69-70 and Eternal
  Tome / Rage Gem / Fireball / Life Gem / Healing Tome. Its flagged risks
  checked in the engine code: Ice Block 7 s at 86/88/90%, Invisibility 4.25 s,
  bear after 30 s, Earthquake 1/(2n-1) on buildings plus the wall bonus. All
  correct, so the unit stats are not the gap.
- `defender-badges.md` (leads, unverified): up to four defending heroes chosen
  freely at their own levels; TH18 Guardians (Smasher, Longshot, Logger;
  levels 1-5; one defends, starting on the Town Hall); Electro leagues carry no
  difficulty modifiers since April 2026 (Legend III/II/I: defenses and
  defending heroes +10/15/20%, attacking heroes -5/10/20%); the moving teal
  counter is probably October's event resource.

### Input-detail checks that did not close the gap (2026-10-27)

All on the bar replays with bar hero times and `--auto-abilities`, TH18 caps:
- Hand-located hero and siege drops (`local/scratch-vs/vherofix.ps1`, 11 drops
  in 9 attacks, found by level badge 1.5 s after the bar deploy time): the
  fallback placements were often far off (attack 5's Duke on the opposite side
  of the base; attacks 7 and 12's Queen in the opposite corner). Fixing them:
  mean final 68.3 → 68.8, MAE 13.6 → 13.4.
- `fidelity observed` units now name what last hit each attacker
  (`last_hit_by`). In six attacks the simulated Healers died 2-20 s after
  deploying, mostly to Air Defenses: their taps lie 7-15 tiles from the Warden,
  inside the intact base (impossible drops), and attack 14's Warden tap is in
  the middle of the base at 7 s. DIAGNOSTIC (`vhealsnap.ps1`): Healers dropped
  within 10 s after the Warden and over 5 tiles away moved onto him (9
  attacks): mean final 69.1, MAE 13.4, median Warden life 59 s (real 131 s).
- So the remaining ~30 points are not mainly drop positions. Still unmeasured
  or assumed: defending hero lineup and levels (attack 6 under-levelled,
  attack 11 maxed with Minion Prince and Duke instead of Warden and Royal
  Champion), defending Clan Castle (assumed empty), defense levels (TH15 caps
  alone: 78.3), hero ability timing (KO rule only), spell positions (the
  attack-6 hand ledger, with Ice Block and Rage on the Warden, reached 89).
- Impossible drop positions (inside the red zone while the base is intact)
  are a cheap, general check on tap localization worth adding to the exporter.

### V1 checks after the plan reorder (2026-10-27)

[TOOL_PLAN.md](TOOL_PLAN.md) V1: replayed drops must reproduce the real result.
Baseline (`local/vision/replays-hero`, bar hero times, `--auto-abilities`, TH18
caps, `--levels engine --strength raw`, 6 seeds): mean MAE 13.4, mean final
68.8 (real 98.6), median simulated Warden life 44 s (real 131 s).

- Building levels. Sprite levels read on the 18 keyframes (`clash-vision
  layout`, det-v3, sprite bank, TH caps; `local/vision/layouts/WRFPgMQfRmI-attack-NN`):
  TH18 for 16, TH17 for attacks 1 and 6, as before. Read defenses sit mostly at
  the TH18 cap (mean level/cap 0.73-1.00 per attack); X-Bow, Archer Tower,
  Sweeper, Bomb Tower, Air Defense, Multi-Archer and Ricochet read at or
  within one level of cap. The low reads (Inferno and Air Defense at level 1)
  look like misreads. Defense levels are not the gap.
- Spell positions. 89 of 200 casts take an ASSUMED position from another tap
  (Earthquake 51/90, Rage 9/18, Ice Block 6/17, Poison 14/14, Invisibility
  9/52). Upper bound: `fidelity observed` now accepts `hero` on any spell (a
  Revive lands where the hero fell, any other spell on the living hero, with
  the tile as fallback). DIAGNOSTIC set `local/vision/replays-warden` names the
  Grand Warden on every Invisibility, Ice Block and Rage cast after he deploys
  (2-5 per attack). Same binary and flags: mean final 68.8 → 69.9, MAE 13.4 →
  13.2, median Warden life 44 s → 44 s; 6 attacks move by more than 1 point.
  Spell placement is not the gap.
- How the simulated Warden dies (baseline seed row): to core defenses
  (Multi-Archer 4, X-Bow 4, Inferno 4, Monolith, Firespitter, Ricochet,
  Revenge, Builder's Hut, defending King), in 11 of 18 attacks with at most one
  of five Healers dead. He falls with his Healers alive, matching attack 11's
  real Warden walking the edge while the simulated one turns inward.

The binding gap is the Warden's survival and path, which no extractor measures
yet. Next: a hero tracker that follows each attacking hero by its level badge
(this army: King 95, Queen 95, Warden 69, Duke 15) to compare real and
simulated Warden paths and targets.

### Real vs simulated Warden health (2026-10-27, night)

`clash-vision hero-lives` now also writes each hero's health-bar series
(`trace`: seconds from origin, fill or null) next to its lives
(`local/vision/deploys/WRFPgMQfRmI-hero-trace.json`). Engine hypotheses tried
first, through `BASELAB_PARAMS_FILE` on the baseline replays: `warden_spatial`
(spatial grouping) gives mean final 69.1 and `warden_waits_for_group_retargeting:
false` 68.8 (baseline 68.8); Warden grouping is not the gap.

Real Warden fill (highest within 1 s) against the simulated seed-row HP
fraction, seconds after deploying:

| | 10 s | 20 s | 30 s | 40 s | 60 s |
|---|---|---|---|---|---|
| real, fill ≥ 0.95 (of attacks with a reading) | 17/18 | 14/17 | 15/17 | 17/17 | 13/16 |
| simulated, alive (of 18) | 18 | 16 | 13 | 9 | 6 |

The real Warden stays near full health for most of the attack; the simulated
one loses it within seconds of meeting the first defenses. Attack 3, seed row:
dropped at (5, 8.8) at 9.8 s, he stands there 14 s targeting a Bomb Tower,
X-Bow and Spell Tower and falls to 49% by 13 s, with the five Healers landing
7 tiles away at 11.3 s; the three Invisibility casts land 11 tiles from his
recorded drop. Frames at 11 s show the real Warden (badge 69, full green bar)
walking the outside edge.

Open, in order: (1) where the real Warden walks (a badge tracker; this video
shows defending heroes at levels 20, 76, 100 and 110, not the assumed maxed
four); (2) whether the Life Aura applies to the Warden himself (the engine
excludes him, `heroes.rs` moving_auras); (3) Healer and Invisibility placement
relative to him.

Who shoots the simulated Warden (the hero trace's aiming defenses, seed rows,
all 18 attacks): X-Bow 331 Warden-seconds, Firespitter 127, Mortar 94,
Scattershot 87, Ricochet 68, Archer Tower 42, others below 35. The video layouts
carry no building modes, so X-Bows run in the engine's default ground mode
(longest range). All X-Bows on `both` (`local/vision/replays-xbow-both`): mean
final 69.6 (baseline 68.8), MAE 13.2, median Warden life 55 s (44 s). Real
X-Bow modes should be read from the layout, but they are not the main gap
either.

**Badge tracker** (`clash-vision hero-track`, `badges.rs`). Attacking units
show a fixed-size health bar (about 59x6 px at 1280x576) with a level badge
(22x14 px) to its left; `badges::find` finds bars by colour runs and keeps a
greyscale patch of the badge, and `hero-track` matches it against an example
badge of each hero whose level no other hero shares (`--examples
"VIDEO_T:BX,BY=LEVEL"`), aligns the frame to the stitched base as `locate`
does and reports the hero's tile and bar fill. The Warden's own badge scores
0.88-1.00 against the example; other bars score at most 0.31. But the bar is
shown only briefly after a hero is hit: one-second frames with the Warden's
badge were 2 in attack 3 (both too zoomed in to align) and none in attacks 6
and 18. That fits a real Warden who is rarely hit, and it means his path needs
a unit-sprite detector (V3), not badges.
