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
