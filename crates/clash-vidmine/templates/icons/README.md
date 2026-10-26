# M2 icon library

## VA1 source-specific libraries

`va1-slots/` and `va1-army/` contain additional `Name--va1-ID.txt` features in
the same 960-byte, 16×20 RGB text format. They are loaded explicitly by
`timeline-icons`; the original M2/M3 root library is preserved.
`reviewed-va1-clusters.tsv` records the manually viewed representatives and
their reviewed labels, including `Mixed shifted`, `Blank` and `Unknown`.
Those three labels are rejection classes and never become card names.

All 11,008 saved Patman crops were partitioned by source geometry and clustered
at mean RGB distance 0.080. A deterministic random 200-file audit was selected
first; its features and exact duplicates (219 files total) were excluded from
training. Positive training labels require another same-source, same-name
representative within 0.11, and no different label within 0.055. Rejection
examples are retained. `local/evidence/web-videos/va1/review/training-screen.tsv`
records every inclusion and rejection. No thresholds were selected using the
held-out audit. Runtime matching retains distance ≤0.13 and inter-name margin
≥0.012. Timeline identity anchors additionally require the existing tempo
name-confidence threshold 0.8 (a similarity score, not a probability).

Held-out raw classification: 96/103 named predictions correct (93.2%), with
97/200 abstentions (48.5%). Army crops: 81/85 correct, 22/107 abstentions.
Slot crops: 15/18 correct, 75/93 abstentions. These measurements expose a weak
slot classifier; they do not certify timeline actions. See
[ACTION_TIMELINES.md](../../../../docs/ACTION_TIMELINES.md) for denominators,
the independent truth manifest, conservative timeline screening and gaps.

Each `Name--variant.txt` contains 960 decimal RGB bytes: a 16×20 portrait
feature, sampled from x=10–90%, y=20–80% of its saved card crop. Counts, level
badges and most borders lie outside this region. Files are about 3–4 KiB each;
no full replay frames or source images are stored here. Several variants cover
skins, dimmed cards and scales. Matching uses mean absolute RGB distance per
channel, grouped by semantic name. Distance must be at most 0.13 and the next
name must be at least 0.012 worse. Confidence is a similarity score, not a
probability. Mixed, occluded, shifted and absent portraits can remain unknown.

`reviewed-clusters.tsv` records manually viewed original contact-sheet clusters;
`reviewed-extra.tsv` records separately viewed M2 phone crops. The full cluster
membership, representative manifest and development audit are in
`local/web-videos/icon-*.tsv`. Original wf fragment media was replaced during
its M2 extraction, so old wf cluster IDs 330–359 were excluded from training;
new phone crops were viewed separately. The classifier does not read metadata
titles at runtime. Titles helped cross-check semantic labels during development.

Important distinctions in this source batch include Super Bowler versus
Thrower, Apprentice Warden versus Electro Titan, Ruin Witch, Super Wall Breaker,
Super Barbarian, Minion Prince versus Dragon Duke, and Revive/Overgrowth spells.
The 40-icon audit is a development review used to correct labels, not a held-out
accuracy estimate. Five sampled crops cannot identify one complete portrait.
The remaining two abstentions are retained rather than guessed.

To rebuild with unchanged source crops, run `icon-learn local/web-videos`.
Re-clustering overwrites cluster IDs and the blank label manifest, so do it in a
separate output snapshot or preserve the reviewed manifest first. If videos are
re-extracted and overwrite numbered icon files, view and relabel those new
crops before relearning. `icons DIR` only classifies and does not retrain.

No web artwork was downloaded into this library. Semantic cross-checks used
Supercell's [Apprentice Warden announcement](https://supercell.com/en/games/clashofclans/blog/news/new-troop-1/),
[Super Bowler announcement](https://supercell.com/en/games/clashofclans/blog/news/superbowler-qols/),
and [June 2026 release notes](https://supercell.com/en/games/clashofclans/blog/release-notes/the-anime-fury-update-is-here/),
plus the supplied video pixels and queued-video titles.

## M3 additions

The active library has 341 feature files after M3. The added small RGB variants
come from manually inspected full-card geometry in the three M3 dev videos and
frozen review crops. `local/evidence/web-videos/m3-icon-labels.tsv` records native-source
rectangles; `m3-reviewed-icon-templates.tsv` records frozen source crops and
literal names. Native bootstrap frames are at 30s for each video and 48.2s for
n5-W8hHrRYs, stored temporarily under `/tmp/vidmine-work/m3` during learning.

Card matching also compares the old right-anchored geometry against complete
cards and abstains for gray portraits, weak similarity or conflicting alignment
results. The M3 name audit was used to add these variants, so its 55/55 named
identifiable crops is a development result, not held-out accuracy. Five sampled
portraits were left unidentifiable. The original M2 templates remain present.
