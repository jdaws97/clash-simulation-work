# VA2: partial action-record pilot from one Patman video

**VA2 is not complete.** This pilot re-decodes the supplied video and produces
dense observations for all 18 attacks, but does not deliver full human action
records or a Patman simulator comparison. The action-recall target was missed,
hero/siege actions are not admitted, deployment tiles are unresolved, and the
three partial base drafts fail admission. The replay drafts are explicitly
blocked. These artifacts are not real-game calibration.

**CONFIRMED** below means a reproducible artifact measurement or a stated visual
observation. **SUSPECTED** means an interpretation or an unverified assumption.
Neither a classifier score nor a small registration residual is a probability
that an action or coordinate is correct.

The source is the supplied, read-only `WRFPgMQfRmI.mp4`: 1280x576, 60 fps,
3330.067 seconds. Its SHA-256 is in
`local/evidence/web-videos/va2/source-video.sha256`. No video was acquired,
downloaded or copied. Frames, contact sheets and temporary helper binaries use
only `/tmp/vidmine-work`, removed after validation. Evidence and derived data
are ignored under `local/`; the original VA1 attack files and template libraries
are unchanged. No commit is made.

**Manual yardstick and its limits.** Before running the new extractor, the
opening bars of all 18 attacks were screened and attacks 1, 6 and 18 were
reviewed from 1 fps army-bar sheets, selected 10 fps bursts and full-frame
1/2 fps sheets. Their bases and outcomes contrast; three different army
families were not found. All screened opening bars share the same visible
core roster. This does not prove complete initial inventories for all 18.

`local/evidence/web-videos/va2-truth.json` contains the manual count-loss census
and explicit uncertainties. `va2/manual-counts.tsv` retains the original labels;
`va2/truth-v1.json` and `truth-frozen.sha256` preserve the initial yardstick.
Later semantic corrections came from inspecting the explicit army pane at
video 2.5 seconds. Time brackets and counts were not adjusted to predictions.
The opening inventory and read levels are in `va2/inventory.json`.

Most labels have one-second brackets, and scrolling leaves wider intervals.
Several units released within a bracket remain one count group. Only selected
bursts have narrow labels. Ten of the twelve hero deployments are not labeled;
the three Dragon Duke grey transitions remain provisional ability/death cases.
Position labels are a separate seven-point development audit. There is no
independently labeled absolute-tile truth. This is a **partial manual yardstick**,
not the complete frame-exact ground truth requested in step 1.

**CONFIRMED visual inventory correction.** The explicit army pane shows Archer
x3, Headhunter x2, Wall Breaker x6, Healer x5, Furnace x2, Rocket Balloon x10,
Super Minion x5, Ice Golem x1 and Druid x2. Pinned housing sums to 320. Brewed
spells are Invisibility x3, Earthquake x5, Ice Block x1 and Revive x1, totaling
11 spell space. Siege Barracks is selected. Heroes are King 95, Queen 95,
Warden 69 and Dragon Duke 15. Donated Rage 7 and Poison 12 are visible.
Cargo and full hero loadouts remain unresolved.

This corrects material VA1 names for this session: Balloon/Minion need their
super variants; the orange level-4 card is Druid, the selected siege is Siege
Barracks, and the green/brown/blue spells are Invisibility/Earthquake/Ice Block.
The pilot profile contains these explicit reviewed names. It does not rewrite
VA1 templates or historical artifacts. The VA1 held-out crop score does not
measure this pilot's event or semantic accuracy.

**Dense extraction.** `clash video actions` streams native RGB in memory at
10 fps. It detects card geometry from level badges, tracks horizontal bar
translation when dim badges disappear, and classifies portraits every sample.
The default classifier consults the VA1 army/slot and original libraries.
`--profile` supplies a closed set of reviewed source portraits, including
selected and grey variants; ambiguous matches abstain instead of falling back
to conflicting historical names. This is development tuning within the source
session, not a held-out classifier evaluation.

The new phone count reader uses full-height numerals rather than the legacy
12-pixel window that clipped this rendering. Reviewed count words supply local
font variants. The legacy reader remains unchanged. Counts require repeated
readings; brief rebounds are rejected and missing/grey cards do not imply zero.
Count tracks follow identity rather than physical columns. Conflicting same-name
observations abstain, but a robust separate-origin track for same-name brewed
and donated cards remains unfinished.

Short decrease brackets are decoded again at 60 fps. Refinement is retained
only when its total consumption agrees with the coarse decrease. Longer gaps
keep their full censoring interval. Countdown transitions anchor elapsed time;
the nominal `fps` sample times have an additional half-cell uncertainty
(0.05 s at 10 fps, about 0.0083 s at 60 fps). A 60 fps refinement flag alone
does not certify a narrow bracket or identify a real deployment.

Action `t` is a nominal video offset from the early unit-speed clock anchor.
Actions after cuts or playback-speed changes have not been remapped to a
validated battle clock. Their raw video intervals remain available. The curve
command's direct countdown bins are a separate time representation.

Hero colour and health-strip changes are saved as unverified transitions.
Portrait expansion, grass behind the bar, scrolling, ability use and death
remain confounded. No such transition is promoted to an executed hero action.
The siege release-button lifecycle is also not an admitted action track.

**CONFIRMED partial-yardstick agreement.** `actions-score` expands grouped counts
and uses maximum-cardinality, one-to-one matching by card and kind, with
interval overlap allowing 0.3 seconds. Wide overlapping brackets measure count
coverage, not accurate action times. Unconfirmed truth labels are excluded.

| Component | Labeled units/casts | Predicted | Matched | Label-agreement precision | Recall against partial labels |
| --- | ---: | ---: | ---: | ---: | ---: |
| Troops | 106 | 95 | 81 | 85.3% | 76.4% |
| Spells | 27 | 26 | 20 | 76.9% | 74.1% |
| Siege | 3 | 0 | 0 | unavailable | 0% |
| Hero deployment | 2 | 0 | 0 | unavailable | 0% |
| Hero ability | 9 | 0 | 0 | unavailable | 0% |
| Total | 147 | 121 | 101 | 83.5% | 68.7% |

Attack-level matching is 39/51 for attack 1, 29/46 for attack 6 and 33/50 for
attack 18. The incomplete truth can miss genuine predictions, while incorrect
labels or broad intervals can also inflate agreement. These are development
agreement figures, not certified real-action precision/recall.

Only 46 of the 101 matches have prediction brackets at most 0.3 seconds wide.
Only **two** matches have both narrow truth and prediction brackets; their
median absolute point-time error is **0.10 s**. Three other narrow truth releases
match wide prediction brackets. The two-sample median cannot establish the
requested attack-wide timing target. Unknown final zeroes, dim/shifted crops,
rapid multi-unit releases, false OCR plateaus and long identity gaps remain
material. Increasing sampling density alone did not reach 90% action recall.

The 18-attack output contains 488 count groups, representing 661 inferred unit
releases/casts; 326 groups have a retained 60 fps refinement, and 140 brackets
exceed 0.3 seconds. These are detections, not a verified army census. The first
full extraction took 621.4 seconds, including profile loading and refinement;
the sum of per-attack times was 615.3 seconds. The final run took 675.6 seconds
(669.8 summed attack seconds) while workspace verification was also running.
See `va2/measurements-final.txt`. An additional attack-1 run reproduced all
semantic outputs exactly; runtime fields are excluded from that comparison.

**Destruction curve.** `actions-curves` reads the new 10 fps HUD observations.
It selects repeated readable percentages in displayed two-second countdown
bins, rejects decreases, and retains nulls. It does not interpolate missing
percentages. The live timer's reset to zero on an early triple is rejected;
the first sustained 100% video timestamp is stored separately. A result-screen
zero is not a battle-elapsed 180-second observation.

**CONFIRMED HUD audit:** 19/21 native-frame labels are readable (90.5% coverage),
and all 19 readable predictions equal the manual percentage; mean readable
absolute error is zero percentage points. Two abstentions remain failures of
coverage. This small screen audit does not validate every curve sample, clock
phase, star or scene boundary. Countdown bins retain up to one second of
quantization. Attack 18's sped-up tail is indexed by displayed countdown,
not elapsed video duration.

| Attack | Video-observed final | First sustained 100% video time | End elapsed if unit speed | Patman simulated curve/stars/end |
| --- | --- | ---: | ---: | --- |
| 1 | 3 stars, 100% | 155.4 s | about 125.1 s | unavailable; blocked |
| 6 | 3 stars, 100% | 1098.7 s | about 151.7 s | unavailable; blocked |
| 18 | 2 stars, 87% | none | timeout at displayed 0 s; 180 s battle clock | unavailable; blocked |

**Positions and bases.** `actions-positions` uses the existing camera pair
registration and appearance detector around sufficiently short count changes.
All positions remain unaccepted proposals. Across seven manually marked screen
birth/input-marker locations, four have a first ranked proposal and three are
missing. Median first-proposal error is **75.3 pixels** among the four available
proposals. The manual markers themselves have 15-30 pixel uncertainty. This
small development audit does not establish tile accuracy. Absolute tile error
is **unavailable**, and no deployment tile is exported as accepted.

Scouting-to-battle absolute-grid registration and pan/zoom tracking were not
completed. Three tentative scouting transcriptions were passed through the
existing Rust digitizer's `fit`, `convert`, `build --draft yes` and `inspect`.
Their screen annotations, assumed relative wall correspondences, grids, layouts
and receipts are in `va2/bases/attack-{01,06,18}/`. The assumed grid origin is
not independent evidence; a small fit residual does not validate it.

| Attack | Tentative building annotations | Admission issues | Accepted defending layout |
| --- | ---: | ---: | --- |
| 1 | 22 | 18 | no |
| 6 | 17 | 8 | no |
| 18 | 24 | 15 | no |

The drafts have overlaps; attack 18 also has inventory conflicts. Building
identities, bottom tips and grid phase require further visual correction.
**SUSPECTED:** the defending Town Halls are TH18 from their appearance; this
has not been independently verified. No building-level census was completed.
Walls, traps, hidden Teslas, offscreen structures and defending CC are not
transcribed or imputed. These are failed partial drafts, not the requested
three-to-five usable defending bases.

**Replay export and simulator check.**
`local/evidence/web-videos/va2-replays/attack-*.blocked.json` holds explicit
inventory, partial deployment/spell/ability arrays, read levels, destruction
bins, draft base references and blocking reasons. Coordinates remain null.
`va2/patman-account-assumed.json` starts from the public synthetic TH16 caps and
overrides read card badges, including Warden 69; unseen levels/loadouts are
assumptions. Cargo is unknown, not confirmed empty. No share code with guessed
cargo/equipment was substituted.

The requested `CLASH_PRIVATE=none clash fidelity observed` invocations were
attempted on all three drafts. All reject with **`empty army share code`**:
the current reader in `clash-fidelity/src/observed.rs` consumes `armyShareCode`
and does not consume explicit inventory. Even an inventory adapter would leave
the failed base admission, absent tiles and incomplete human schedule unresolved.
The reader also defaults missing numeric coordinates to zero, so these drafts
must remain blocked rather than be treated as executable schedules.

Consequently there are **no Patman real-versus-simulator curve errors, simulated
stars or simulated end times to report**. Step 5 did not succeed.

A separate positive control ran the unchanged committed Maroon replay with one
seed, raw strength, observed levels and no jitter. It produced 3 stars/100% at
107.0 s versus observed 3 stars/100% at 83.2 s; curve MAE was 2.905 percentage
points. This only checks the available replay command and is **not** a Patman
result, a fitted model or a replacement for step 5.

**Reproduction.** All commands are local, locked and offline. Keep the source
video at its supplied path while extracting; the lead deletes it afterwards.
The reviewed profile is specific to this source, including its reference times.

```sh
. ~/.cargo/env
export CARGO_TARGET_DIR=/tmp/clash-target-va
export CLASH_PRIVATE=none
cargo build -p clash-cli --bin clash --release --locked --offline

"$CARGO_TARGET_DIR/release/clash" video actions \
  local/scratch-vs/video/WRFPgMQfRmI.mp4 \
  --out local/evidence/web-videos/va2/final-session \
  --profile local/evidence/web-videos/va2/portraits.json

"$CARGO_TARGET_DIR/release/clash" video actions-score \
  local/evidence/web-videos/va2/final-session/actions.json \
  --truth local/evidence/web-videos/va2-truth.json \
  --out local/evidence/web-videos/va2/action-score.json

"$CARGO_TARGET_DIR/release/clash" video actions-curves \
  --in local/evidence/web-videos/va2/final-session \
  --truth local/evidence/web-videos/va2/hud-truth.json \
  --out local/evidence/web-videos/va2/curves.json

"$CARGO_TARGET_DIR/release/clash" video actions-positions \
  local/scratch-vs/video/WRFPgMQfRmI.mp4 \
  --in local/evidence/web-videos/va2/selected-actions.json \
  --truth local/evidence/web-videos/va2/position-truth.json \
  --out local/evidence/web-videos/va2/positions.json
```

The ignored Rust helpers retain manual-label assembly, semantic correction,
the three-attack subset, summary calculation and blocked replay assembly.
They use the crate's std-only JSON reader. Dense sample JSONL and refinement
JSONL retain nulls, raw OCR, geometry, identities and confidence for inspection.
`source-video.sha256`, truth revision hashes, golden hashes and the final
artifact manifest preserve the available provenance after scratch cleanup.

**Processing the remaining eleven sessions.** The measured decode/refinement
cost is about 10.4 minutes for this 55.5-minute source on this machine. At equal
size and complexity, eleven more sessions would require roughly two hours of
machine time; that is an extrapolation, not a measured batch benchmark. Profile
creation, different rosters/skins, editing and scrolling can change that cost.

Manual completion time is not yet measured because this pilot remains partial.
A planning allowance of 6-10 hours per comparable session (66-110 hours for
eleven) is **SUSPECTED**, not a throughput claim. The remaining work is concrete:
complete the three independent 10/60 fps truth schedules and hero lifecycles;
audit semantic names and all inventory origins; make empty/shifted card tracking
reliable; register independently labeled scouting grids through camera motion;
correct and finish the defending layouts and readable levels; label placements
to measure tile error; transcribe cargo/loadouts or declare controlled
assumptions; add explicit-inventory replay admission; then run Patman observed
replays and evaluate curve/stars/end-time differences. Those gates should pass
before treating the other sessions as complete human records.

**Validation.** Final receipts are in `local/evidence/web-videos/va2/`.
All **36 vidmine tests passed**, as did package and workspace strict Clippy
(`-D warnings`) and `cargo fmt --all -- --check`. The final locked offline
`scripts/verify.sh /tmp/clash-target-va` run exited zero and ended with
**`ALL CHECKS PASSED`**: `verify-final.log`. An earlier overlapping gate run
recorded a missing-file error after the M2 proof; no check was skipped in the
successful final full run.

`artifact-validation.json` checks 488 positive, ordered count groups, 28,200
strictly ordered coarse samples across 18 attacks, preservation of the 93
manual records' time/count/kind/confirmation fields across semantic corrections,
and the attack-1 semantic repeat. It does not establish event accuracy.
All three golden SHA-256 files match `goldens-before.sha256` and
`goldens-after.sha256`; no expectations were re-recorded. Source/code and
artifact SHA-256 manifests retain provenance. `scratch-cleanup.txt` records
removal of `/tmp/vidmine-work`; the source video remains for the lead to delete.

Synthetic tests exercise identity-following count tracks, null/rebound
handling, bar translation, one-to-one matching, missing HUD bins and completion
timer resets. They are not real-video accuracy measurements.
