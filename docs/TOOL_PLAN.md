# Tool plan: one integrated base designer with a human attacker

Goal (user, 2026-10-27): the tool is the tool. Every step from generating a
base to the build guide runs inside `clash`, from a config, reproducibly; no
hand-written variant files, one-off scripts or hand-assembled pages. The
attacker attacks like a human: it reads the base, weighs its options and
makes the compromises a real player makes.

## Revision (2026-10-27): video first, then an attacker that finds weaknesses

Why the order changed ([BASE_PROOF.md](BASE_PROOF.md),
[FIDELITY_RESULTS.md](FIDELITY_RESULTS.md)):

- Search optimises against the playbook attacker and finds its blind spots.
  Short searches fail, seeded search does not improve on public bases, rb02 is
  a local optimum, and a public human base (rb06, +3.02) still beats the best
  generated one (Design-116, +2.41), which looks robotic and keeps a weak side
  the attacker never punishes. A more human-paced attacker does not fix this;
  only an attacker that adapts to each base does.
- Whether the simulator ranks bases correctly is barely measured: the user's
  22 defenses cover few bases, and the 18 top-player bases give AUC 0.66 under
  attacker-favourable assumptions. Candidate gaps (+1.5 to +3) are about the
  width of their intervals.
- The old order put validation (B5) after the most expensive work (B2-B4).

Top-player video is the main data source. Each reconstructed attack gives a
base layout, an army, the attacker's decisions and the real result, so one
pipeline feeds human decisions (B0/B1), base-ranking validation (V3) and
mechanics (replayed drops vs the real curve). Videos come from better
attackers than the user, at volume, with a fast loop. Generated bases never
appear in videos, so live play is only a final check on finalists (L1).

## Track V — video data

| Step | Work | Done when |
|---|---|---|
| V1 Reconstruction fidelity | Automatic reconstruction good enough that replayed drops reproduce the real result without hand edits. Known gaps ([VISION_PLAN.md](VISION_PLAN.md)): about a quarter of buildings missing from stitched layouts; spell positions and hero ability timing (the attack-6 hand ledger with spell positions reached 89%); per-attack army inventory (15 of 18 attacks reuse attack 18's roster); defending hero lineup and levels from badges; Clan Castle and traps recorded as seen when they trigger, otherwise unknown (never defaulted to empty); impossible-drop check in the exporter | on the 18 WRFPgMQfRmI attacks, mean final destruction within 10 points of real (now about 69% vs 98.6%) and curve MAE under 10, with quality flags per attack (thresholds to confirm with the user) |
| V2 Scale | Full sessions only (every ranked attack shown, not highlight reels, to avoid upload bias) from several top players, covering the armies the user faces (Root Rider, Thrower, E-Drag, Dragon, Super Bowler) and the current meta; external video paths, outputs in `local/vision/` | a few hundred attacks on 150+ distinct bases pass V1 quality flags; sessions and players recorded per attack |
| V3 Ranking gate | Run the playbook planner (later the red team, B2) on each video base with that attack's army, scouting visible only; compare with the real outcome | AUC for three-stars and rank correlation for destruction reported with intervals on held-out sessions; pass threshold agreed with the user. If it fails, diagnose mechanics before any base search |

## Track B — the human attacker

Human decisions the attacker must make (user, 2026-10-27, plus the cited move
library); each becomes a base-reading feature and a decision in the plan:

- Scout the base: where the key defenses, CC, TH, Monolith, Infernos,
  Scattershots, Air Defenses and splash sit; which sides are weak.
- Charge value: is there a Royal Champion / Warden / Queen charge with real
  value (defenses on the path, what it opens)? If none, accept a worse entry
  or send the charge into a dangerous zone with more support.
- Spell value: Warden Fireball, Earthquake + Giant Arrow + Rocket Backpack on
  compartments, freezes for the defenses the army will meet.
- Siege placement: can the Flame Flinger / Log Launcher be placed safely, or
  must X-Bows / Mortars be removed first?
- Snipes: exposed Air Defenses, outside defenses removable by small packets.
- Funnel: which outside buildings to clear so the main army goes where intended.
- Commitment and reaction: when to drop the main army, react to CC and heroes,
  rescue a failing charge, clean up.

| Step | Work | Gate |
|---|---|---|
| B0 Decision labels | Label the decisions in every V1-quality video attack (base layout + drops): entry side, charge path and target, Fireball / Earthquake / freeze targets, siege drop, what was cleared first. The user reviews the decision list; their own attacks are not the main source | every labelled attack has its base and choices in the tool's data |
| B1 Base reading | Visible-base features: threat map (DPS by tile, air/ground), defense value, charge-path value, Fireball value, safe siege tiles, snipe targets, funnel edges | on held-out labelled attacks the features rank the human's chosen side and targets near the top |
| B2 Red-team search (M4-M5, pulled forward) | Per-base search over entry side, charge path and target, spell targets and siege drop, built from the move library and B1 features, limited to plans a human could carry out, on the visible base (no traps/Teslas known); a base scores by its worst plausible attacks weighted by the attacker population | on held-out video bases its chosen side and targets match the top player's near the top, and it predicts V3 outcomes better than the playbook attacker without exceeding real three-star rates |
| B3 Controller and vocabulary (M2-M3) | Built as B2 needs them: input pacing (the sim finishes deploying about 42 s earlier than humans), reaction delay, rescues, conditional steps ("if no charge value, then …"), funnel predicates | existing M2/M3 gates; V1/V3 errors do not get worse |
| B4 Validation (M7) | User's 22 real defenses (`fidelity check-a`) and the V2 video set (`fidelity planner`, `fidelity observed`) | Brier and destruction error better than the playbook attacker; three-star rate not above real |
| B5 Scoring (M6) | Red team as an attacker kind in the A1 spec; red-team stage in A4 | base rankings stable across seeds; no final-seed leakage |

## Track P — better bases

From-scratch generation stays paused; it is where the search exploits the
attacker most.

| Step | Work | Done when |
|---|---|---|
| P1 Patch strong human bases | Start from strong human bases (rb06, the public set, the user's base): the red team finds the exploit, targeted edits close it, then attack again | a patched base beats its parent on fresh seeds under the red team and does not lose under the real-army population |
| L1 Live finalists | One or two finalists played in ranked; about 90 defenses per base resolve a 15-point three-star gap (destruction needs fewer) | live result agrees with the simulated ranking, or the disagreement is diagnosed |

## Track A — integrate the base pipeline

Ad-hoc work to replace (2026-10-27): CC and mode variants written by
PowerShell, mutation merging by script, structure/clump/depth/inside metrics
in `local/scratch-vs/*.ps1`, the build page assembled by hand.

| Step | In the tool | Done when |
|---|---|---|
| A1 Attackers | Done (e52d4ac): one attacker spec (`attackers.rs`) for score, traps, survival and search; the red team (B2) is added as an attacker kind | every command takes the same attacker spec; no per-command population code |
| A2 Setup layer | Built-in setup optimisation: CC packages (meta list in data, not code), Spell Tower / Inferno / X-Bow / Sweeper modes, hero-banner assignment, traps and Hidden Teslas (`trapplan`) as one stage | `clash base setup LAYOUT` returns the best setup with paired evidence; same code is a search stage |
| A3 Metrics | Structure metrics in Rust (compartments, clumping, wall depth, inside shares, holes, novelty, TH survival, star split) in reports | no `.ps1` metric scripts needed |
| A4 Pipeline | `clash base design --config` : seed bases → red-team → patch → setup → fresh-seed confirmation → report; resumable, budgeted | one command reproduces a recommended base from a config and seed |
| A5 Build guide | `clash base guide LAYOUT --out DIR`: generated page with the in-game diamond view, full tile grid with edge numbers, zoom, per-building ledger (type, level, position, mode), hero-to-banner, CC contents, Spell Tower / Inferno / X-Bow modes, traps and Teslas with positions, step order | the page comes from the tool; no hand edits |

## Order

1. V1 reconstruction fidelity (A2-A3 continue alongside).
2. V2 scale to full sessions; B0 labels and B1 features on the same data.
3. V3 ranking gate. Base search waits on it.
4. B2 red-team search, with B3 pieces as it needs them; B4 validation.
5. P1 patch strong human bases; B5 scoring.
6. A4-A5 once the red team passes B4; L1 live finalists last.
