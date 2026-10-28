# Tool plan: one integrated base designer with a human attacker

Goal (user, 2026-10-27): the tool is the tool. Every step from generating a
base to the build guide runs inside `clash`, from a config, reproducibly; no
hand-written variant files, one-off scripts or hand-assembled pages. The
attacker attacks like a human: it reads the base, weighs its options and
makes the compromises a real player makes.

Two tracks. Track A integrates what exists; track B is the human attacker
(the M2-M7 milestones of [MOVE_LIBRARY_DESIGN.md](MOVE_LIBRARY_DESIGN.md),
plus a base-reading layer that document does not cover). Track B gates any
claim that a generated base is strong: the playbook attacker does not exploit
a base's weak side (Design-116, see [BASE_PROOF.md](BASE_PROOF.md)).

## Track A — integrate the base pipeline

Ad-hoc work to replace (2026-10-27): CC and mode variants written by
PowerShell, mutation merging by script, structure/clump/depth/inside metrics
in `local/scratch-vs/*.ps1`, the build page assembled by hand.

| Step | In the tool | Done when |
|---|---|---|
| A1 Attackers | `attackers` config block: real logged armies (`population_battlelog`, TH mix, weights), side policy, the human attacker once it exists; one manifest builder for score, search, traps, survival | every command takes the same attacker spec; no per-command population code |
| A2 Setup layer | Built-in setup optimisation: CC packages (meta list in data, not code), Spell Tower / Inferno / X-Bow / Sweeper modes, hero-banner assignment, traps and Hidden Teslas (`trapplan`) as one stage | `clash base setup LAYOUT` returns the best setup with paired evidence; same code is a search stage |
| A3 Metrics | Structure metrics in Rust (compartments, clumping, wall depth, inside shares, holes, novelty, TH survival, star split) in reports | no `.ps1` metric scripts needed |
| A4 Pipeline | `clash base design --config` : generate / search → screen → setup → red-team check → fresh-seed confirmation → report; resumable, budgeted | one command reproduces a recommended base from a config and seed |
| A5 Build guide | `clash base guide LAYOUT --out DIR`: generated page with the in-game diamond view, full tile grid with edge numbers, zoom, per-building ledger (type, level, position, mode), hero-to-banner, CC contents, Spell Tower / Inferno / X-Bow modes, traps and Teslas with positions, step order | the page comes from the tool; no hand edits |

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
| B0 Elicit | Record the user's attack decisions per army (what they look for, what forces a compromise); label the decisions in the 18 reconstructed top-player (Patman) attacks (`local/vision/replays-*`: base layout + his drops): entry side, charge path and target, Fireball / Earthquake / freeze targets, siege drop, what he cleared first; add more videos of the armies the user faces (Root Rider, Thrower, E-Drag, Dragon, Super Bowler) | decision list reviewed by the user; every labelled attack has its base and choices recorded in the tool's data |
| B1 Base reading | Visible-base features: threat map (DPS by tile, air/ground), defense value, charge-path value, Fireball value, safe siege tiles, snipe targets, funnel edges | on the labelled attacks the features rank the human's chosen side and targets near the top (held-out attacks, not fitted on) |
| B2 Human controller (M2) | attention, input pacing, reaction delay, placement error, one controller for plans and rescues | existing M2 gate |
| B3 Vocabulary (M3) | objectives, cohorts, funnel predicates, payloads, conditional steps ("if no charge value, then …") | compiled-plan agreement, golden traces |
| B4 Plan choice (M4-M5) | candidate plans built from moves by the base-reading features; chosen by human-limited evaluation on the visible base (no traps/Teslas known) | beats playbook recipes on held-out bases at equal budgets, without exceeding human outcomes |
| B5 Validation (M7) | user's 22 real defenses (`fidelity check-a`), the 18 top-player TH18 attacks (`fidelity planner`), new recorded defenses | Brier and destruction error better than the playbook attacker; 3-star rate not above real |
| B6 Scoring (M6) | `attackers: human` in A1; red-team stage in A4 | base rankings stable across seeds; no final-seed leakage |

Order: A1-A3 and B0-B1 first (A2 already has working parts: CC, modes, traps,
Teslas); then B2-B5; A4-A5 and B6 when the attacker passes B5.
