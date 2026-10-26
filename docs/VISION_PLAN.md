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
- Rust only, using [Burn](https://burn.dev): the `wgpu` backend trains on the
  local RTX 4090 natively on Windows (DirectX 12 / Vulkan, no CUDA install);
  the `ndarray` backend runs tests and inference on CPU.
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

Building levels: Town Hall level is detected; other levels default to the TH
cap, with per-type level classes added only where the data supports them.
Hidden traps and Clan Castle contents stay declared assumptions.

## Data rules

Videos are downloaded one session at a time and deleted right after
extraction. Frames used for labels are kept only as small crops or labelled
JSON under ignored `local/`. Hand-labelled validation sets are frozen before
any model is evaluated on them.
