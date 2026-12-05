# VA1: Patman action timelines from saved observations

VA1 produces **partial count-event timelines**, not trustworthy complete attack
scripts. The saved data is insufficient to recover every deployment. The slot
name audit is especially weak, and count-event semantic accuracy has not been
validated against video. This report distinguishes reproducible artifact
measurements (**CONFIRMED**) from interpretations of player behavior
(**SUSPECTED**).

The later [VA2 source-video pilot](ACTION_RECORDS.md) found material naming
corrections in `WRFPgMQfRmI` and re-extracted dense observations for its 18
attacks. It still misses the full-action target and has no successful Patman
simulator comparison. VA1 artifacts and the measurements below were not
rewritten; their crop-label agreement is not a semantic validation of complete
human action records.

## Scope and reproduction

The selection is the 12 IDs in
`local/evidence/web-videos/patman-th16.tsv`: 230 attacks, 4,772 slot crops and
6,236 army-card crops. The TSV dates are upload dates; actual battle dates are
unverified. No source video was acquired or decoded. No backup was modified.
The v29 engine, catalogs, mechanics, source values and goldens were not changed.

```sh
. ~/.cargo/env
export CARGO_TARGET_DIR=/tmp/clash-target-va
cargo build -p clash-cli --bin clash --release --locked --offline
"$CARGO_TARGET_DIR/release/clash" video timelines \
  --in local/web-videos \
  --ids local/evidence/web-videos/patman-th16.tsv \
  --out local/evidence/web-videos/patman-timelines.json
"$CARGO_TARGET_DIR/release/clash" video timeline-summary \
  local/evidence/web-videos/patman-timelines.json
```

The selected attack JSONs have already been renamed using `timeline-icons
update`. The timeline command itself only reads them and their observation
streams. It preserves every selected attack, including timing-ineligible ones.
Existing level, TH and spatial annotations retain their original generation;
VA1 does not recompute them from the new names.
Each row contains the video ID, attack index, date, timing flag, screened final
result, partial named inventory/portrait roster, army family and ordered actions.
An action has elapsed time, card or null, kind, count and confidence, plus its
count values, physical column, source portrait and observation interval.
Confidence values are screening scores, not probabilities.

The JSON also contains aggregates by card, kind, video and observed army family,
input fingerprints, exclusions/diagnostics and known gaps. Empty use groups have
`n: 0` and null distributions/shares; they do not establish that a card was unused.
`inventory_is_complete`, `hero_actions_available` and
`count_events_semantically_validated` remain false.

Review artifacts are in `local/evidence/web-videos/va1/`. In particular:

- `before/`: the pre-VA1 working copies of attack JSONs, separate from the supplied backup.
- `review/clusters.tsv`, `membership.tsv`, `reviewed-*.tsv`: reviewed training labels and memberships.
- `review/training-screen.tsv`: every accepted/rejected representative.
- `review/audit.tsv`, `audit-predictions.tsv`, `audit-score.tsv`: independent sample truths and raw classifier results.
- `review/frozen-templates.sha256`: frozen template byte identities.
- `review/preservation.txt`: all 230 JSONs retain every non-naming field.
- `summary.txt`, `timelines.log`, `verify.log`: generated measurements and validation receipts.

The crate README documents the review/retraining commands. Re-clustering refuses
to overwrite an existing review. Do not retrain on the audit or present a
subsequent tuned score on these same 200 examples as held out.

## Naming method and accuracy

All 11,008 crops were clustered separately by source geometry at RGB distance
0.080, producing 2,424 representative clusters. The contact sheets were viewed
and labeled with card names or `Mixed shifted`, `Blank`, or `Unknown`. Semantic
cross-checks used the existing reviewed local portrait references; video titles
do not provide runtime identities.

The additional libraries contain 822 slot and 280 army features. Each retains
the existing 16×20 RGB / 960 decimal-byte format, sampled from x=10–90%,
y=20–80% of the saved crop. They live in `templates/icons/va1-slots/` and
`va1-army/`; the original M2/M3 library remains intact. A positive template needs
a same-source, same-name reviewed neighbor within 0.11 and no conflicting name
within 0.055. Rejection templates are retained. Runtime matching requires
distance ≤0.13 and inter-name margin ≥0.012.

Before training, a deterministic uniform random sample of 200 files was reserved
without replacement, using seed `0x5641315f61756469`. Its features and exact
duplicates excluded 219 files from training. The library was frozen before
viewing and labeling the two audit sheets. The audit was not used to change the
classifier or its templates.

**CONFIRMED: held-out raw crop classification**

| Source | Samples | Identifiable by eye | Named | Correct / named | Precision | Abstention | Correct / identifiable |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| All | 200 | 178 | 103 | 96/103 | 93.2% | 48.5% | 53.9% |
| Army | 107 | 104 | 85 | 81/85 | 95.3% | 20.6% | 77.9% |
| Slots | 93 | 74 | 18 | 15/18 | 83.3% | 80.6% | 20.3% |

The seven errors include dim-card confusions, a mixed crop accepted as Hog Rider,
two unidentifiable crops accepted as Skeleton Spell and an Invisibility crop
accepted as Dragon Duke. The 18 named slot samples are a small denominator.
This is file-level holdout within these videos; related variants and other
crops from the same attack remain in training. It is not an independent-video
generalization estimate. Baseline name precision was not independently audited.

Timeline identity anchors additionally require confidence ≥0.8, following the
existing tempo naming rule. Thus the raw audit above is **not** an accuracy
estimate for the final actions. It remains useful evidence that all raw names
must not be trusted automatically. No per-event precision claim is made.

## Count events, identities and inventory

VA1 reads the original 5 Hz `readings.jsonl`, retaining nulls. A count plateau
requires three equal sightings with no intervening conflicting reading and no
more than one second between adjacent sightings. Stored count confidence must
meet the existing reader floor of 0.47; repeated low-quality OCR is still capable
of producing a false plateau. A decrease consumes the full
integer difference, so several units between observations remain one grouped
action. A sustained rebound rejects the preceding lower plateau; increases
never refill inventory.

The event interval runs from the last old-count sighting to the first confirmed
lower-count sighting. Its reported point time is the upper endpoint. Gaps up to
12 seconds retain an interval-censored decrease; larger gaps update the observed
remaining count without inventing a timed action. An unreadable or vanished card
is never treated as zero. Cuts break continuity.

Nearby overlapping count columns are deduplicated when at least ten paired
readings agree ≥85%. Three simultaneous stable increases in different columns
flag a shift/overlay candidate and break count continuity. These are candidates,
not a verified scroll detector.

Names can be anchored by the original slot portrait or by an independently
named army crop whose right edge aligns with the count window within 13% of
card width, with compatible vertical geometry. Different labels at sparse
snapshots cause abstention between them. After a flagged shift, a saved portrait
must reacquire identity before another named segment can be retained. The
representative crop's own `video_t` is used: **the saved
`level_observation_times` do not retain the card's position or pixels at those
other times** and cannot support remapping there.

Per-segment consumption cannot exceed its observed inventory. Named cards also
share a per-card budget across columns. Kind totals are screened against 370
troop housing (320 plus at most 50 CC), 14 spell space (11 plus 3 CC), and one
siege. Housing values come from the unchanged pinned
`data/source/clashking-static-data.json`, not the engine catalog. Initial counts
require an early repeated plateau; later or unattached counts stay null. These
checks reject impossible candidates but cannot certify a full army census.
Unknown identities cannot be assigned housing. Siege cargo and summoned troops
are not fabricated as separate actions. Heroes never produce count actions.

Battle elapsed time and trustworthy final results reuse the tempo reducer:
unit-speed clock anchoring, clock inlier/span checks, sustained triples,
settled result screens, and consistent timeouts. The original timing usability
flag must also pass. Only eligible rows contribute to timing aggregates.
See [VIDEO_TEMPO.md](VIDEO_TEMPO.md) for the exact rules. Countdown quantization
and count sampling prevent subsecond ground-truth timing claims.

**CONFIRMED: coverage in the resulting artifacts**

| Measurement | Before | VA1 |
| --- | ---: | ---: |
| Attacks | 230 | 230 |
| Count-event candidates | 1,754 | 2,011 (+14.7%) |
| Mean events / attack | 7.63 | 8.74 |
| Median events / attack; quartiles | 8; 5–10 | 9; 5.25–12 |
| Named events | 201/1,754 (11.5%) | 396/2,011 (19.7%) |
| Named saved slots | 359/4,772 (7.5%) | 657/4,772 (13.8%) |
| Named army crops | 1,320/6,236 (21.2%) | 4,836/6,236 (77.5%) |
| Median attached/observed count inventory accounted for | 40.0% (n=205) | 50.0% (n=213) |

The legacy event list is preserved. Renaming alone names 229 of those 1,754
events; the 396 VA1 named actions also use the new detection and crop anchors.
The inventory fractions use only columns with attached/early counts, not all
troops in the real army. Their cohorts/column definitions differ; the increase
is not a measured ten-point gain in real deployment recall. VA1 quartiles are
20.0%–71.4%; 17 attacks have no early count denominator.

There are 148 timing-eligible attacks and 102 screened trustworthy finals.
All 230 observed inventory totals pass the loose TH16 capacity ceilings; none
is certified complete. The reduction removes 60 duplicate columns, encounters
876 unresolved count gaps and 5,781 rebound states, and rejects 224 other drops
plus 11 named inventory/capacity violations. Of the retained actions, 478 have
multi-unit drops and 679 have observation brackets longer than two seconds.
There are 56 multi-column shift/overlay candidates, 87 tracks with changed
confident portrait labels, and eight actions retained after post-shift
reacquisition. These figures do not measure true scroll recall or event precision.

## Timing aggregates and the 30–100 second interval

All measurements here condition on the 148 eligible attacks and the **observed**
events. First/last distributions use one pair per attack with a detected use of
that kind/card. Late-use shares divide by that detected-user count. Missing
actions can bias both timing and shares; a first observed use need not be the
first real use, and the last observed use need not be the last real use.

| Kind | Detected-user attacks | First use median [Q1, Q3], s | Last use median [Q1, Q3], s | Attacks with use after 60 / 90 / 120 s |
| --- | ---: | --- | --- | --- |
| Troop | 58 | 23.5 [13.6, 56.4] | 73.5 [36.0, 100.0] | 34 / 19 / 10 |
| Spell | 55 | 48.6 [16.2, 72.4] | 74.0 [48.7, 93.2] | 33 / 18 / 7 |
| Siege | 5 | 60.6 [34.6, 89.6] | 60.6 [34.6, 89.6] | 3 / 1 / 0 |
| Unknown | 133 | 15.0 [7.2, 35.4] | 91.0 [61.0, 114.0] | 101 / 68 / 27 |
| Hero | 0 | unavailable | unavailable | unavailable |

There are **54/130 = 41.5%** named spell casts with upper-endpoint times after
60 seconds. Using the observation brackets, 53–54/130 (40.8%–41.5%) fall after
60 seconds. This narrow bracket range excludes semantic/OCR error and missed
casts; it is not a population confidence interval. Among the 55 attacks with
named spell actions, 60.0% have a detected cast after 60 seconds and 32.7% after
90 seconds.

Across all 148 eligible attacks, 109 (73.6%) have any detected action after 60
seconds, 77 (52.0%) after 90, and 32 (21.6%) after 120. The median number of
detected events between 30 and 100 seconds is five, with quartiles two/seven.
Observed inter-event gaps of at least ten seconds have median 18.6 seconds,
quartiles 12.8/28.5 (312 gaps). These are **gaps in detections**, not evidence of
human idle time or independently identified attack phases.

Per-card medians and detected late-use counts follow. Counts in the last column
divide by the row's n to obtain the conditional shares. The JSON additionally
contains both quartiles for every first/last distribution, including zero-use
groups with null measurements.

| Card | n | First median, s | Last median, s | After 60 / 90 / 120 s |
| --- | ---: | ---: | ---: | --- |
| Apprentice Warden | 1 | 58.4 | 58.4 | 0 / 0 / 0 |
| Baby Dragon | 6 | 52.4 | 86.4 | 5 / 3 / 2 |
| Balloon | 6 | 12.5 | 25.3 | 1 / 1 / 0 |
| Clone Spell | 2 | 29.1 | 29.1 | 0 / 0 / 0 |
| Dragon Rider | 8 | 62.4 | 70.9 | 6 / 1 / 0 |
| Freeze Spell | 13 | 68.8 | 70.8 | 8 / 5 / 0 |
| Furnace | 8 | 74.7 | 88.7 | 6 / 4 / 1 |
| Headhunter | 17 | 78.0 | 84.8 | 11 / 5 / 3 |
| Healer | 21 | 23.2 | 27.2 | 3 / 2 / 1 |
| Hog Rider | 11 | 27.0 | 48.6 | 5 / 2 / 1 |
| Ice Golem | 26 | 61.0 | 61.0 | 13 / 6 / 0 |
| Ice Hound | 5 | 89.8 | 89.8 | 4 / 2 / 1 |
| Invisibility Spell | 25 | 74.0 | 79.8 | 16 / 9 / 5 |
| Jump Spell | 4 | 76.7 | 76.7 | 3 / 1 / 1 |
| Log Launcher | 2 | 47.6 | 47.6 | 1 / 0 / 0 |
| Minion | 2 | 83.1 | 83.1 | 1 / 1 / 1 |
| Overgrowth Spell | 8 | 61.2 | 61.2 | 5 / 0 / 0 |
| Poison Spell | 2 | 35.4 | 35.4 | 0 / 0 / 0 |
| Rage Spell | 7 | 62.6 | 67.8 | 5 / 2 / 0 |
| Revive Spell | 8 | 97.8 | 97.8 | 7 / 5 / 2 |
| Siege Barracks | 3 | 89.6 | 89.6 | 2 / 1 / 0 |
| Skeleton Spell | 17 | 15.6 | 16.8 | 2 / 0 / 0 |
| Valkyrie | 10 | 54.0 | 54.0 | 4 / 1 / 1 |
| Wizard | 3 | 72.4 | 72.4 | 3 / 1 / 1 |

**CONFIRMED in the retained observations:** named support/spell actions extend
well into the middle and late battle. **SUSPECTED human behavior:** players are
still reinforcing and supporting ongoing fights between 30 and 100 seconds,
rather than having finished all interaction with the initial troop release.
Late Invisibility/Freeze/Revive observations are consistent with that reading.
The data cannot establish the relative contribution of further troop waves,
hero deployment/abilities, spell placement, or player waiting. Small-n late
siege/hound/furnace results are particularly unsuitable as strategic conclusions.

## Housing curve, families and limits

The JSON supplies cumulative **named observed troop housing** every five seconds
for all 148 eligible attacks, with median and quartiles. Unknown cards contribute
no housing; spells, heroes, siege machines, cargo and spawned troops contribute
no troop-deployment housing. Values continue accumulating only observed actions.
The intended lower-bound interpretation is conditional on correct names and
counts; classification/OCR errors mean it is not a certified mathematical bound.

| Elapsed, s | Q1 | Median | Q3 |
| --- | ---: | ---: | ---: |
| 15 | 0 | 0 | 0 |
| 30 | 0 | 0 | 0 |
| 45 | 0 | 0 | 10 |
| 60 | 0 | 0 | 10.5 |
| 90 | 0 | 0 | 15 |
| 100 | 0 | 0 | 15 |
| 120 | 0 | 0 | 15 |
| 150 | 0 | 0 | 20 |
| 180 | 0 | 0 | 20 |

This curve diagnoses poor identity/count coverage. It does **not** imply that
real armies deploy zero housing, and it cannot estimate the fraction of the
320-space army committed by any time. No missing housing is imputed or scaled
up to 320. The initial-count fraction above is a different, count-weighted
quantity and must not be substituted for housing recall.

Family labels use observed named portraits, not titles: Root Rider plus Furnace,
Root Rider alone, Balloon plus Lava/Ice Hound, Hog Rider plus Healer, or Hog Rider.
They are coarse roster descriptions, not certified attack strategies.

| Observed family | All attacks | Timing eligible | Fraction named spell casts after 60 s |
| --- | ---: | ---: | ---: |
| Healer + Hog | 31 | 23 | 33.3% |
| Hog | 76 | 53 | 41.5% |
| Lavaloon | 5 | 3 | 71.4% |
| Root Rider | 3 | 0 | unavailable |
| Root Rider + Furnace | 3 | 2 | unavailable |
| Unidentified | 112 | 67 | 40.0% |

The family JSON contains the full timing/housing aggregates with their own
denominators. These small, incomplete and selected cohorts cannot support an
army-family causal comparison.

Remaining gaps are material:

- Heroes and abilities have no saved count streams. Portrait identity does not
  locate deployment, ability use or death. Their timelines require source video.
- Sparse deduplicated crops cannot reconstruct continuous scrolling. Some original
  count windows overlap cards or miss their edges; no saved pixels exist between
  the retained portrait observations to resolve every remapping.
- Count OCR errors, dim cards, missing final zero, occlusion and left-censored
  inventory limit recall. For example, the first reviewed Archer slot visibly
  shows x3 while its stored initial count is one. Count conservation alone cannot
  repair such a misread.
- Slot-name precision is insufficient for blanket acceptance. Crop accuracy is
  not event semantic accuracy. A name can be correct while its count window reads
  a neighboring card. No saved-data review proves each inferred deployment real.
- Positions, targets, unseen defenders, CC contents, traps, hero equipment and
  actual battle dates remain unknown or incomplete.
- Edited/non-unit/poor-clock segments are excluded from timing aggregates, but
  clock-preserving edits can escape the existing screens.
- One creator's selected videos are not representative human play or real-game
  calibration. Typical phase gaps and complete housing schedules remain unresolved.

## Validation

The implementation is std-only Rust within `clash-vidmine`. Declared synthetic
tests cover grouped consumption, OCR rebounds/nulls, long-gap abstention,
identity changes/reacquisition and one-siege conservation. Report validation
checks ordered positive deltas, attached inventory, and absence of hero actions.
Real crop accuracy is reported separately above; no synthetic result is labeled
real-game accuracy. The naming-preservation check compares every non-naming JSON
field against the pre-VA1 working copies for all 230 attacks.

The final locked offline workspace gate ended with **`ALL CHECKS PASSED`**:
`local/evidence/web-videos/va1/verify.log`. Vidmine's **30 tests passed**, as did
strict package/workspace Clippy and `cargo fmt --all -- --check`. The separate
receipts are `vidmine-tests.log`, `clippy.log` and `format.log` in that directory.
All three golden SHA-256 files match the initial hashes (`goldens-before.sha256`
and `goldens-after.sha256`). The frozen template checksum check passed too.

Two runs of the requested CLI command produced byte-identical JSON, SHA-256
`cbdb7c416c9fa56f5e0a4c9a606321b34d80a499d7cd772d46c678deb217a854`;
the two receipts are `timeline-first.sha256` and `timeline-repeat.sha256`.
The report fingerprints the IDs, pinned housing source, readings and attack JSONs.
No commit is made; the lead reviews the changes.
