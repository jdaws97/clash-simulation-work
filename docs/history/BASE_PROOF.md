# Base-scoring proof (prove before search)

Short, cheap checks that must pass before any long base search
(user rule, 2026-10-21): the scorer ranks known-good above known-bad layouts
beyond noise; a short search finds layouts that beat the user's base on fresh
battles; its outputs are structurally new.

## 2026-10-27 — scorer sensitivity (`clash basesearch score`, 1902a32)

`basesearch score --config C --layouts A,B,...` scores fixed layouts on one
shared manifest (same armies, sides, skills, scouting seeds) and gives each
layout's paired utility difference from the first (95% normal interval).
Synthetic fully researched TH16 account, ranked objective, visible scouting.
Variants of the user's base (`local/scratch-vs/vbroken.ps1`) swap same-size
buildings, so walls and footprints stay unchanged.

**Attacker population matters.** The default population is the first two
cited army seeds: two mass-Dragon variants. `population_per_family: true`
(new) takes one seed per cited family: 10 armies, equally weighted.

| Layout (135 groups, per-family) | Sim 3★ | Objective vs user base |
|---|---:|---|
| user base (your-base-2026-10-21) | 37.8% | — |
| Town Hall swapped to the edge | 45.3% | −2.84 [−4.56, −1.12] |
| random same-size shuffles 1/2/3 | 40.8/46.9/42.4% | −3.19 / −5.13 / −3.19 (all significant) |
| 22 core defenses swapped outward | 32.0% | +0.33 [−1.77, +2.44] |
| 4 Air Defenses swapped outward | 29.6% | +0.93 [−0.77, +2.63] |
| ten public ranked TH16 bases | 25-45% | 8 within noise, rb06 and rb09 better (+2.4) |

With the two-Dragon default (100 groups), the gutted variants also scored
the same as the original, and the public bases mostly scored much better.

Per family, moving defenses or Air Defenses outward helps the defense against
mass Dragons (+6.5 / +6.0 utility) and Electro Dragons (+1.7 / +5.6), and hurts
it against Super Minion air (−7.9 / −5.7) and Super Bowlers (−5.1 / −2.6).

**Unresolved: are edge defenses really no worse?** Codex research
(`local/research/parallel/edge-defenses.md`) found no public comparative data:
exposed Air Defenses are recognised targets (Queen-ability snipes before
Dragons; Giant Arrow does double damage to Air Defenses since May 2026), but
deliberate ring designs are used in high Legend. Treat the sim's preference as
unconfirmed; check any search winner for exposed Air Defenses and core
defenses before recommending it.

## 2026-10-27 — short search from generated layouts: fails

`clash basesearch run` (config `local/proof/search-th16.json`: synthetic TH16
account, ranked, per-family population, 6 waves of 12, 80,000-battle budget,
16 workers) used its whole budget in wave 6 after 58 min, before the finalist
gate, so it wrote no report. Its archive held 14 cells. The top five by the
search's own objective, re-scored with `basesearch score` on a fresh manifest
(battle seed 777, 150 groups, per-family population):

| Layout | Sim 3★ | Objective vs user base |
|---|---:|---|
| user base | 34.7% | — |
| search cells 1-5 | 61-75% | −6.7 to −9.6 (all significant) |
| public rb06 / rb09 | 28.0% / 24.7% | +1.8 / +1.8 (borderline) |

Every search candidate is far weaker than the user's and the public human
bases. The candidates come from the preset generator (Grid/Wide/Scatter):
compact rectangles (outermost building ~21 tiles from the centre against
27-28 for human bases), straight wall rows, defenses packed in long rows (one
has three Air Defenses in a line, against principle 2.3). Local operators do
not turn these into human-quality designs within a short run; two earlier
multi-hour searches found the same. **The starting-layout generator is the
bottleneck.** Next: (a) a short search seeded with public human bases, to test
whether search improves a good base at all; (b) a generator that builds
human-like structure (full-map use, compartment rings, spread and
non-collinear Air Defenses).

### Structure: human bases vs generated (`local/scratch-vs/vstructure.ps1`)

| | Enclosed compartments | Outer radius | Buildings outside walls | Min AD spacing |
|---|---|---|---|---|
| user base + 10 public TH16 + 4 TH18 human bases | 8-17 (one TH18: 0) | 25.5-29 | 24-94 (typically 50-75) | 6-25 (typically 11-19) |
| generated search candidates (cells 1-5) | 0-2 | 20.8-27 | 60-95 | 3-12 |

Compartments are 4-connected non-wall regions (buildings count as non-wall)
not reachable from the border, area at least 4. No base of either kind has
three Air Defenses on one line. A `Compartment` generator style with these
targets is being built on branch `gen-compartment` (Codex, to be reviewed).

### Compartment generator (branch gen-compartment, Codex, reviewed)

`Style::Compartment`: a 4x4 grid of walled cells whose seam positions vary by
1-2 tiles, an outer wall ring, core defenses and Air Defenses placed inside
cells (Air Defenses 16-17 tiles apart, none collinear), economy and army in an
outer ring. On 15 TH16 presets: 16-17 compartments, outer radius 26.9, 55-62
buildings outside walls; it meets every structural target, but its wall net is
nearly fixed (low diversity), and Edge-zone Town Halls sit in a box attached
below the grid. Scored on the fresh manifest (150 groups, per-family):

| Layout | Sim 3★ | Holes | Objective vs user base |
|---|---:|---:|---|
| user base | 34.7% | 8 | — |
| Compartment presets (5) | 60-63% | 34-71 | −7.7 to −7.9 |
| old Grid preset | 74.0% | 64 | −9.5 |

Better than the old generator, still far below the human base before any
search: large empty cells ("holes", penalised by the ranked objective) and no
local tuning. Kept on its branch until the seeded-search result.

## 2026-10-27 — search seeded with the ten public bases: no improvement

`basesearch run` with `seed_layouts` (new: human layouts replace generated
immigrants; missing walls completed on free border tiles; config
`local/proof/search-th16-seeded.json`, 4 waves of 12, per-family population)
finished within 37,086 battles. Only 5 archive cells; the winner is rb02 with
all 95 buildings in place, border walls completed and one trap moved. On the
fresh manifest (150 groups, per-family):

| Layout | Sim 3★ | Objective vs user base |
|---|---:|---|
| user base | 34.7% | — |
| search winner (rb02 + trap) | 22.0% | +1.63 [−0.22, +3.49] |
| rb02 as transcribed | 23.3% | +1.65 [−0.20, +3.50] |
| rb06 / rb09 | 28.0% / 24.7% | +1.77 / +1.81 (borderline) |
| rb05 / rb07 / rb08 | 30.7-34.7% | within noise |
| rb01 / rb03 / rb04 / rb10 | 35-44% | −2.0 to −2.4 (worse) |

**Verdict so far:** the scorer separates layouts (shuffles, an exposed Town
Hall, several public bases), but neither a generated-start nor a human-seeded
short search improves on the best starting layout: the winner equals its seed.
Per-candidate noise (about ±2 objective at 50 screen groups) is larger than
what one local move changes in a good base. A long search is not justified on
this evidence (prove-before-search rule).

**Real-world check available now:** the sim ranks public base rb02 above the
user's base (3★ 23% vs 35%, borderline). If the user tried rb02 in ranked for
a stretch, the real three-star rate against it versus the user's base (68%
over 22 defenses) would test the scorer's cross-base ranking directly.

## 2026-10-27 — is rb02 a local optimum for the search's moves? Yes

`basesearch mutate` (new) wrote three single-operator mutations of rb02 for
each of the 12 operators; all 36 were scored against rb02 on the fresh
manifest (150 paired groups, per-family population).

| Operator | Objective change vs rb02 |
|---|---|
| StrongestInward (3 identical) | −3.77 [−5.52, −2.03] |
| AirDefenseSpread (3 identical) | −3.06 [−4.61, −1.51] |
| CoreRotation | −2.76, −2.76, −1.48 |
| CcPackage | −1.80, −2.88, −1.80 |
| OuterScreen (3 identical) | −2.39 |
| Nudge | −1.08, −1.20, −2.00 |
| HeroPermutation | −0.69, −1.45, −0.88 |
| Swap | −0.59, −0.93, −0.99 |
| WallRunShift | −0.68, −0.27, −0.55 |
| SkeletonMode | −0.55, −0.53, −0.55 |
| TrapRelocate | −0.27, +0.12, −0.54 |
| BuildingMode | +0.05, −0.55, 0.00 |

No mutation improves rb02 (best +0.12, not significant); the design-knowledge
operators (StrongestInward, AirDefenseSpread, CoreRotation, OuterScreen) make
it clearly worse, and four operators are deterministic (same mutation every
seed). A good human base is a local optimum for every single move the search
has, which explains why the seeded search returned rb02 unchanged. Improving
on human bases needs multi-move or structural proposals and more battles per
comparison, not longer runs of the current loop.

## 2026-10-27 — attacker Town Hall bug; first real calibration match

`synthetic_account` wrote the Town Hall level under `gm` (the Gold Mine key),
so every synthetic attacker account defaulted to TH16; TH16 results above are
unaffected, but no TH17/TH18 synthetic attacker ever existed. Fixed (`th`), and
`attacker_town_hall` (default `town_hall`) now sets the attacker separately:
ranked matches the user's TH16 base against TH17/TH18 attackers.

The user's ranked defenses in the battle log (23): TH17 attackers 3-starred
10 of 17, TH16 5 of 5, TH15 1 of 1 — 70% overall. Against TH16 attackers the
sim gave 35%; against max TH18 attackers (150 groups, per-family population):

| Layout | 3★ | Destruction | Objective vs user's base |
|---|---|---|---|
| user's base | 71.5% | 94.7% | — |
| rb02 | 60.6% | 92.2% | +1.39 [−0.27, +3.04] |
| rb06 | 62.3% | 92.1% | +1.95 [+0.44, +3.45] |
| rb10 | 70.7% | 94.8% | −0.21 [−1.55, +1.12] |

With the right attacker TH the sim reproduces the user's real three-star rate
on their own base (one base, n=23 real defenses: a single calibration point,
not a validation of cross-base ranking). The ranking matches the TH16-attacker
one. Ranked base scoring should use `attacker_town_hall: 18` (or 17).

## 2026-10-27 — novelty measure

Goal (user): a TH16 base nobody has seen that scores as well as the best human
bases. `basesearch novelty --layouts ... --refs ...` reports, for each layout,
its nearest reference: mean building displacement (greedy per-type matching
of centres, best of the board's 8 symmetries) and the fraction of walls not
shared. Traps are ignored (invisible to attackers).

- Distinct human TH16 bases (user's + rb01-rb10): nearest neighbour
  11.4-15.2 tiles, 72-85% of walls differ.
- rb02 single-operator mutations: 0-3.8 tiles, 0% walls; the seeded search
  winner: 0.0 / 0%.
- Crossovers of public bases (seeds sorted by key so IDs align; the user's
  base does not cross with them because its levels differ): 0.4-9.2 tiles,
  5-49% walls — between parents, not yet new.

## 2026-10-27 — from scratch only; the Design generator

The user wants bases nobody else has: from scratch, not remixes of supplied
bases (those stay references). Crossovers were screened first anyway (TH18
attackers, 110 groups, vs rb06): all 22 children were worse, 15 of them
significantly (−1.9 to −5.2); seams open 10-49 hole tiles.

Old from-scratch layouts against TH18 attackers (110 groups, paired with the
user's base: 72.7% 3★): search1 cells 1-2 −3.1 / −1.8, Compartment presets
−2.0 to −2.3 (holes 34-40), Cram −3.2, Freeform −2.5 (208 holes). The gap is
about 2 points, not the 8 measured against TH16 attackers.

Which buildings human TH16 bases wall in (user's base + rb01-rb10,
`local/scratch-vs/vinside.ps1`): always crafting, Spell Towers, TH; mostly
Teslas, Sweepers, Infernos, Eagle, Scattershots, builder huts, banners,
Monolith; about 60% of Air Defenses; half the X-Bows; mostly outside Wizard
Towers, Mortars, Archer Towers, Bomb Towers; never army/lab/camp buildings.

`Style::Design` (`design.rs`) uses those shares: walled-in buildings are dealt
into rooms (one or two key defenses plus fillers), each room packed tight and
laid snug around the TH so rooms share walls; spare walls wall in outer
defenses two to a room; the rest forms an outer ring packed layer by layer,
defenses spread by angle. All randomness comes from the seed.

8 Design bases: holes 6-40; novelty 14.4-15.6 tiles / 74-82% walls from the
nearest known base (as far as two different human bases). Paired vs the
user's base (TH18 attackers, 110 groups): −2.0 to +0.3, six of eight not
significantly different (3★ 69-81%); rb06 +2.6 on the same manifest.
400 Design seeds: holes min 0, median 16; 197 with ≤15.

## 2026-10-27 — trap planning from traffic (`basesearch traps`)

Mechanics research with sources: `local/research/mechanics/base-mechanics.md`
(RC retaliates on skeletons/CC troops; invisible units trigger traps and
reveal Teslas; Seeking Air Mines need flying units of 5+ housing and one max
mine kills a max Healer; Tornado 3 tiles, 5-7 s, catches heroes and invisible
units; Tesla reveal 6 / range 7; decoy walls are ignored by Wall Breakers;
Spring Trap rework of Oct 2025 is already in the engine). Engine trap trigger
radius, damage radius and damage match ClashKing at TH16 max (Giant Bomb
damage radius unlisted there). Open: Supercell's "trigger delay on traps has
been removed" (6 Oct 2025, under the Spring Trap rework) — the wiki still
documents a 1.5 s Bomb fuse; the engine keeps its fuses
(`local/research/mechanics/trap-delay.md`).

`trapplan.rs`: traffic from the diagnostics replay of each manifest group
(heroes on foot / in air, Healers, ground / air armies, weighted toward
successful attacks), each trap placed where its targets' traffic within its
trigger radius is greatest, covered traffic then halved; Skeleton traps pick
air or ground. Planned on battle_seed 777, scored on 9001 (110 groups, TH18
attackers), paired against the same base with its original traps:

| Base | First version | Restricted to the no-deploy zone |
|---|---|---|
| user's base (real trap positions) | +2.10 [+0.75, +3.45] | +1.18 [+0.03, +2.34] |
| Design-3 / 4 / 6 | −0.05 / +0.03 / +0.33 | −0.12 / +0.14 / +0.72 |

The first version put Spring Traps and an Air Bomb on open deploy ground at
the sim's fixed drop points (8 approach angles reused by every manifest) — a
sim artifact; traps are now limited to tiles within one tile of a building or
wall (Hidden Teslas excluded, they do not block deployment).

## 2026-10-27 — screening 120 Design bases

Screen (55 groups, seed 777): best +2.0 vs the user's base. The top 12
re-scored on seed 9001 (110 groups): −2.1 to +0.6, none significantly better
than the user's base; rb06 +1.8 on the same manifest. Design bases differ from
each other by less than the scoring noise, so more seeds will not beat rb06;
the generator itself has to improve.

## 2026-10-27 — real attack mix, heroes/CC, and single moves on new bases

**Real attack mix.** The battle log's defenses carry each attacker's army code
(`clash dataimport battlelog decode --root . CODE`). 23 ranked defenses on the
same layout: Dragon/Dragon Rider 5 (5 three-starred), E-Drag incl.
Balloon+E-Drag 7 (4), Thrower 5 (4), Root Rider 3 (2), other 3 (1). Sim on that
base (TH18 attackers): Dragon 100%, E-Drag 90% (overrated, p≈0.03), Thrower
55%, Root Rider 30% (small n). `family_weights` now weights scoring to the
mix the user faces (Dragon .25, E-Drag .25, Thrower .22, Root Rider .15, Super
Bowler .10; other families dropped); the paired comparison is weighted the
same way.

**Generated bases had no defending heroes or CC.** The synthetic template has
empty heroes/CC and max levels. `template_layout` now lends an account's
inventory, levels, heroes and CC (the user's base); every position is
re-placed. Under the mix (110 groups, seed 9001), vs the user's base: Design
original −1.56 mean (best −0.85); off-centre TH + fewer walled-in (`u3`)
−1.02 mean, best −0.14 and −0.25 (69-71% 3★ vs 73%). Spacing variants (pad,
gap) were worse (−3.4 to −4.3 without heroes). Design-2 is clumpy (4.1
buildings within one tile per defense vs 1.9-2.1 on human bases): Super
Bowler 86% (user's base 82%, rb06 50%), Thrower 50% (59%, 68%).

**Single moves on u3 Design-1/2** (2 per operator, 110 groups): none
significant; several +0.3 to +0.8 (rb02's best was +0.12). The two best
(+0.77, +0.72) re-scored on fresh seed 4242 with 220 groups: −0.17 and −0.13.
Selection noise; the current operators cannot improve these bases by steps the
scorer can detect at this sample size.

## 2026-10-27 — Design-2 traps, real-army E-Drag check, corrected short search

**Design-2 with planned traps** (traffic from seed 9001, scored on seed 4242,
220 groups, user's mix): −0.08 [−1.22, +1.06] vs the user's base (65% vs 72%
3★); with the generator's traps −0.92. Planned traps ≈ +0.8. Design-1:
−0.99 → −0.29. User's base with planned traps +0.30 (n.s. on this manifest).

**E-Drag is not an engine problem.** `clash fidelity check-a --attacker
playbook --scout-policy visible` replays the 22 real defenses with the real
armies at their levels: E-Drag sim 66% vs real 4/7, Thrower 65% vs 3/4, Root
Rider 70% vs 3/4, Dragon **32% vs 4/5** (underrated), overall 53% vs 68%. The
90% E-Drag rate in base scoring comes from the population's max TH18 E-Drag
army, not the engine.

**Short search with the corrected setup** (`local/proof/search3.json`:
template_layout = user's base so immigrants carry heroes/CC/levels,
immigrant_styles Design, TH18 attackers, user's mix; 4 waves, 34k battles):
winner new (15.2 tiles from the nearest known base) but −1.77 [−3.01, −0.52]
vs the user's base on seed 4242/220 (80% 3★), worse than Design-2. 50-group
screens select noise; no long run on this evidence.

**Declump operator** (`operators/declump.rs`, crowded defense to a less
crowded free spot): inapplicable on Design bases — the room lattice leaves no
free less-crowded footprint inside the walls. Spacing is being tested at the
generator level instead (pad/gap with the user's inventory).

## 2026-10-27 — does a stronger attacker change base rankings? No

`check-a` on the 22 real defenses: visible side choice 52.7% 3★ (Brier
0.275, destruction MAE 7.5) vs real 68.2%; oracle side choice (best of the
completed candidates) 68.2% (Brier 0.218, MAE 6.1). Real attackers perform at
about our attacker's best-of-tries: the gap is plan quality, not knowledge.

`basesearch score` now takes `scout_policy` (visible | oracle). Six bases on
seed 4242, 220 groups, user's mix, paired vs the user's base:

| Base | Visible | Oracle |
|---|---|---|
| rb02 | +0.01 | +0.18 |
| Design-2 (planned traps) | −0.08 | −0.26 |
| Design-1 (planned traps) | −0.29 | −0.61 |
| rb06 | −0.35 | −0.13 |
| search3 winner | −1.77 | −0.96 |

Same order within noise; 3★ rates rise 6-10 points under oracle. A stronger
(free-form move search) attacker would not change design decisions now; not
built.

**TH survival drives the ranked score** (defender keeps 25 for a 95% 1★, 9 for
a 95% 2★). Star split 0/1/2/3 and TH survival (visible): user's base
0/13/18/69, TH 13% (real ≈2/23); rb02 11%; rb06 10%; Design-2 0/3/33/64, TH
3%; Design-1 3%; search winner 5%. Design bases stop 3-stars as well as human
bases but lose the TH on almost every failed attack. Spacing (pad/gap with the
user's inventory) made bases worse (−1.2 to −3.6), including vs Super Bowlers
(75-95%) — contrary to the user's real-play experience; unresolved (wall
coverage confound or a bounce-fidelity gap).

## 2026-10-27 — scoring against the real attacking armies

`basesearch survival` (per-building survival, TH survival by army) showed the
user's base's TH saves came mostly from the population's Root Rider army
failing at the core (20/44), yet with the real logged Root Rider armies the
sim 3-stars that base ~70% (real 3/4). The idealized max-TH18 playbook
population behaves unlike the armies that attack the user (Root Rider 30% vs
70%, Dragon 100% vs 32%).

`population_battlelog` now scores against the logged ranked armies (decoded
share codes, own Town Hall levels, compiled as logged rosters like the
fidelity replay, `oracle::group_for_build`). The user's 17 TH17 attackers
(7 E-Drag, 3 Root Rider, 3 Dragon, 2 Thrower, Witch, PEKKA), 170 groups, seed
4242. Visible side choice: user's base 38% 3★ (real 10/17 = 59%); oracle
(best of two sides, the calibrated choice per check-a):

| Base | vs user's base | 3★ | Stars 0/1/2/3 | TH survives |
|---|---|---|---|---|
| user's base | — | 46% | 0/18/36/46 | 18% |
| Design-2 (planned traps) | **+1.58 [+0.13, +3.03]** | 36% | 0/15/49/36 | 15% |
| Design-1 (planned traps) | +0.31 | 35% | 0/6/59/35 | 6% |
| rb02 | +1.08 | 37% | 0/12/51/37 | 11% |
| rb06 | **+2.04 [+0.37, +3.72]** | 38% | 2/15/45/38 | 16% |

This (real armies + oracle) is now the ranked scoring standard
(`local/proof/real17-oracle.json`). Caveats: 17 armies, TH17 only; sim still
below the real 3★ rate.

**Real-army screen and confirmation.** 18 new Design bases (`u3` params:
inside_scale 0.7, th_offset 12; seeds 100-117; user's inventory) on the
real17-oracle manifest (seed 4242): best Design-116 +1.73 [+0.16, +3.30],
holes 0. Confirmation on fresh seed 7777 (170 groups):

| Base | vs user's base | 3★ | TH survives |
|---|---|---|---|
| user's base | — | 45% | 14% |
| Design-2, traps from 2026-10-27 mix plan (traps3) | +1.55 [+0.18, +2.92] | 36% | 15% |
| Design-2, traps re-planned on real armies (traps4) | +0.65 | 40% | 10% |
| Design-116, generator traps | +1.79 [+0.35, +3.23] | 39% | 18% |
| **Design-116, traps planned on real armies** | **+2.41 [+0.87, +3.95]** | 34% | 19% |
| rb06 | +3.02 [+1.51, +4.53] | 39% | 22% |

Design-116 (`local/proof/traps4/Design-116-traps.json`) is the best new base:
16.2 tiles / 78% walls from the nearest known base (rb06), all 325 walls.
Its lead over Design-2 is within noise.

## 2026-10-27 — setup layer: CC packages and building modes (real armies)

The CC in the user's base file (2 Dragon, Headhunter, 4 Archer) was never
verified and the user has never used it. Design-116 (planned traps) with the
CC packages of the public TH16 bases, real17-oracle seed 7777, paired vs the
file's CC: E 2 Ice Golem + Furnace + 2 Archer +1.30 [+0.17, +2.43] (3★ 28%, TH
22%); A Inferno Dragon + Furnace + Ice Golem +0.94; B 2 Headhunter + Rocket
Balloon + 2 Ice Golem +0.90; C +0.57; D +0.45; F 3 Headhunter + 2 Archer + 2
Ice Golem +0.25. All beat the file's CC.

Modes on Design-116 + CC E, seed 5151, paired vs both Spell Towers on
Invisibility and all Infernos single: Spell Towers Rage + Poison **+2.73
[+1.75, +3.71]** (3★ 21%, TH 23%); Rage + Rage +1.57; Poison + Poison +1.65;
Rage + Invisibility +1.52; Poison + Invisibility +0.77; Infernos 1/2/3 multi
+0.75/+0.79/+0.85. Spell Tower effect fidelity not yet verified.

`trapplan.rs` now also places Hidden Teslas (2x2, inside the base, by hero /
Healer / army traffic within 7 tiles, coverage halved after each).

**Design critique (user):** Design-116 looks robotic and clumped; rows of
same-type defenses (an artifact of dealing sorted defenses around the ring);
a skilled attacker would RC-charge the Monolith side, then Root Riders, or
snipe ADs / Earthquake + Giant Arrow + Rocket Backpack through compartments.
The playbook attacker does not exploit a base's weak side, so generated
layouts are not penalised for having one. Generation is paused pending an
adaptive (red-team) attacker.

## 2026-10-28 — red-team side sweep and the first pipeline bases

**Side sweep** (`attackers.sides: "sweep"`, ad84733): every army instance plays
all four opposite-side pairs (same armies, seeds, skills) and the attacker keeps
the pair worst for the defender, so a weak side is punished as a scouting human
would punish it. Real TH17 armies, oracle, seed 7777, 170 groups: user's base
74% 3★, rb06 61%, Design-116 58% (its 3-7 pair concedes twice the 0-4 pair:
44% vs 22%), Design-116 + CC E + Rage/Poison 45%. Generation resumes under it.

**Candidates.** 640 Design layouts from the user's 2026-10-21 base (8 families
x 80 seeds: `u3` inside 0.7 / TH offset 12, default, `keep` 2, `pillars` 20,
`wide`, and `mix` variants that deal the outer ring round-robin by type);
307 with at most 15 hole tiles. Ranked screen (real TH17 armies, oracle, drawn
sides, seed 4242, 85 groups): `u3` and `u3mix` take 26 of the top 30.

**Ranked pipeline** (`clash basesearch design`, `local/night/final/ranked.json`):
top 24 re-screened on 170 groups (seed 4243), 8 finalists swept (170 groups,
seed 7777), setup of the best 2 (119 groups, seed 5151), confirmation of
everything on a fresh seed with the sweep (255 groups, seed 9001):

| Layout | vs user's base | 3★ (worst pair) | Stars | Destruction |
|---|---|---|---|---|
| user's base | — | 74% | 2.71 | 97.0 |
| rb06 | +2.59 [+1.74, +3.44] | 61% | 2.56 | 92.0 |
| Design-226 (u3mix) | +2.20 [+1.48, +2.91] | 57% | 2.57 | 93.2 |
| Design-259 (u3mix) | +1.54 [+0.70, +2.37] | 64% | 2.63 | 94.0 |
| **Design-226 + setup** | **+3.73 [+2.98, +4.48]** | **50%** | 2.49 | 90.6 |
| Design-259 + setup | +2.61 [+1.78, +3.44] | 58% | 2.55 | 92.8 |

Design-226's sweep pairs were even (36-39% 3★ each), no weak side. Its setup
kept CC E (2 Ice Golem, Furnace, 2 Archer) and Spell Towers Rage +
Invisibility; Infernos stay single, and planned traps lost (-1.11
[-2.17, -0.05]), so the generator's trap positions stay. Build guide:
`local/night/final/ranked/guides/Design-226-setup/guide.html`. Caveats: one
engine whose attacks undershoot real top-player attacks (VISION_PLAN), 17
logged armies, TH17 only; TH survival stays near 0-3% for every base.

**War pipeline** (`local/night/final/war.json`, war objective, real TH16
armies): top 24 war candidates re-screened (220 groups, seed 4243), 8
finalists swept (220 groups, seed 7777), setup of the best 2 (150 groups,
seed 5151), confirmation with the sweep on a fresh seed (300 groups, seed 9001):

| Layout | vs user's base | 3★ (worst pair) | Stars | Destruction |
|---|---|---|---|---|
| user's base | — | 68% | 2.66 | 94.9 |
| rb06 | +15.86 [+10.03, +21.69] | 54% | 2.53 | 90.5 |
| Design-248 (defmix) | +14.27 [+8.85, +19.69] | 55% | 2.55 | 92.2 |
| Design-206 (u3mix) | +12.72 [+6.70, +18.73] | 56% | 2.56 | 93.3 |
| Design-248 + setup | +23.94 [+18.19, +29.69] | 46% | 2.46 | 88.8 |
| **Design-206 + setup** | **+28.34 [+22.66, +34.02]** | **42%** | 2.42 | 89.5 |

Design-206 + setup's four pairs are even (23-28% three-star rate per pair);
Design-248 + setup keeps a weaker 0-4 pair (33% vs 19%). Design-206's setup kept
CC A (Inferno Dragon, Furnace, Ice Golem), Spell Towers Rage + Poison (+10.7,
the biggest single gain), single Infernos, and planned traps (+2.07, not
significant on its own). Build guide:
`local/night/final/war/guides/Design-206-setup/guide.html`. The same caveats
apply; war values are on the war objective (units of 3★ rate, stars and
destruction), not trophies.

## 2026-10-28 — walls matter; freeform walls and wall search

**Do walls matter in the engine?** Ranked, real TH17 armies, side sweep, seed
3131, 85 groups (`local/night/walltest/`): Design-226 + setup 49% 3★ with its
325 walls, 74% with every second wall removed, 71% with none; the user's base
76%, 82%, 81%. A broken wall net is as bad as none, and the engine separates
wall layouts strongly, so searching walls has signal. Most logged armies are
air (Dragons, Electro Dragons), so wall changes act mainly through the ground
armies (Root Riders, Witches, P.E.K.K.A, Throwers).

**Freeform generator** (`freewall.rs`): irregular rooms (stepped joins give
diagonal walls) in eight orientations, arranged snug, in radial arms, as a
split core, a spiral or a ring; spare walls wall in outer defenses, then go to
single walls on enclosed drop spots (holes fell from a median of about 30 to
0; 84 of 96 candidates pass `max_holes` 15 against 19 before). Irregular rooms
cost walls: freewall layouts wall in 30-39 of the 46 defenses in 21-25
compartments, Design 43-46 in 25-28.

**Wall search** (`wallsearch.rs`, buildings fixed; remove a segment, add a run,
open or close a gap, relocate): on the ranked finalists most moves lost
(removing segments or opening gaps cost 0.2-0.7); 3 of 60 were kept, in-sample
+0.46 and +0.81, which held at -0.2 and +0.3 on the confirmation seed.

**Ranked run** (`local/free/ranked.json`): 119 freewall candidates of ten
families, drawn screen (85 groups, seed 4244), 8 finalists at most 50% wall
overlap swept (170, seed 7778), wall search on the top 2 (30 moves, 85 swept
groups, seed 6161), setup incl. Air Sweeper facings (85, seed 5152),
confirmation with the sweep (255 groups, seed 9002):

| Layout | vs user's base | 3★ (worst pair) |
|---|---|---|
| user's base | — | 74% |
| rb06 | +2.47 [+1.55, +3.38] | 64% |
| Design-226 + setup (2026-10-28 ranked) | +3.60 [+2.85, +4.36] | 51% |
| snug-111 (freewall) | +1.49 [+0.84, +2.14] | 63% |
| snug-111 + walls | +1.28 [+0.63, +1.93] | 64% |
| **snug-111 + walls + setup** | **+3.23 [+2.50, +3.96]** | **52%** |
| u3free-113 + walls + setup | +2.85 [+2.09, +3.61] | 54% |

The freeform base ties Design-226 (within each other's intervals) with a
different structure: 30 of 46 defenses walled, 21 compartments, an open outer
band. Its setup kept CC E, Spell Towers Rage + Rage, Sweeper 1 turned NE and
planned traps. Guide: `local/free/ranked/guides/snug-111-walls-setup/`.

## 2026-10-28 — attack styles the battle log lacks

The ranked runs above score only the 17 logged TH17 attackers (7 E-Drag,
3 Root Rider, 3 Dragon, 2 Thrower, Witch, PEKKA). Scored per playbook family
(`local/free/smash/`, 60 groups each, oracle sides, visible star rates):

| 3★ | user's base | rb06 | Design-226 + setup | snug-111 + walls + setup |
|---|---|---|---|---|
| Super Bowler smash (Queen charge, Recall) | 70% | 50% | 78% | 73% |
| Super Yeti (Duke funnel) | 65% | 17% | 7% | 25% |
| Root Rider (RC charge, Recall) | 90% | 93% | 80% | 78% |
| E-Drag | 100% | 92% | 93% | 88% |

The compartment bases stop Yeti core pushes but lose to the bowler smash
(rb06 holds best); the bowler-bounce fidelity question above still applies.
`attackers.playbooks` (`{family: weight}`, with `battlelog`) now adds one
playbook genome per family to the logged armies; `local/free/ranked-mix.json`
reruns the ranked pipeline with Super Bowler, Yeti and Root Rider at weight 2
each (about 26% of the mix). `basesearch score --jobs DIR` writes every battle
as an engine job for `clash trace-job`.

**Meteor Golem is excluded from base scoring: known engine bug.** Traced on
the user's base (`clash trace-job`, playbook meteor-golem): each golem splits
on its first throw as the game data says (SpawnOnAttack, Meteormite), but most
Meteormites then stand still at near-full HP for 100+ s, pairs under a tile
apart never re-merging, and the attack times out at about 72% with about 12
Meteormites alive (0-7% 3★ on every base vs 41% real). Likely cause:
`try_merge_meteor` (`crates/clash-engine/src/units.rs`) consumes the unit's
turn whenever an idle partner is within MergeSearchRadius, while
`move_towards` treats the pair as already at goal and does not move it, and
merging needs identical positions. Not fixed: 5 golden cases include Meteor
Golems and engine behaviour is preserved; any Meteor Golem result from this
engine is unreliable.

## 2026-10-28 — current pro bases as seeds and a compartment generator

The user asked to design from current pro ranked bases (crafted-defense
season, not old Legend League bases): digitize them, improve them as search
seeds, and generate new layouts on their measured pattern. Inputs are local
only: 6 Clashloot bases (`local/pro-bases/clashloot/`) and 25 distinct bases
digitized from frames of 34 recent YouTube showcase videos (frames on the
TrueNAS share; `local/th16-bases/{frames,detect_frames,dedupe,digitize_one}.sh/pl`,
`local/pro-bases/frames/`). Frames were grouped into 170 distinct bases (60%
of buildings matching within a 2-tile shift); the 26 seen most often or in
several videos were digitized and 25 admitted. They are approximations: every
trap, hidden Tesla and building level is imputed, about 1 wall in 30 is
missed by the detector, and class swaps were relabelled by footprint.

Measured traits (`local/th16-bases/traits.pl`), pro bases vs our generators:

| trait | 31 pro bases | 12 freewall candidates and Design-226 |
|---|---|---|
| sealed compartments of 4+ tiles | 3-15, largest 70-460 tiles | 17-28, largest 22-42 tiles |
| defenses in the largest compartment | 3-24 | 1-4 |
| mirror symmetry of the walls | 0.95-1.00 for 24 of 31 (best mirror: 17 about a screen axis, 14 about a screen diagonal) | 0.31-0.54 |
| single wall pillars | 0-34, median 12 | 0-19 |

The share of buildings reachable without breaking a wall is similar (34-84%
vs 53-61%): pros leave doors into big compartments where ours leave an outer
ring outside sealed small rooms.

`crates/clash-basesearch/src/pattern.rs` (family block `pattern` in a
`basesearch design` pipeline) generates that pattern: one outline inset 2-4
tiles, cut into 6-12 compartments by mirrored cuts (screen or diagonal
symmetry), 1-2 tile doors in about a third of the straight wall runs, the
Town Hall on the axis in a one- or two-ring keep, paired buildings in mirrored
spots, single walls inside compartments, then the outer ring, pillars and
traps as in `design.rs`. Knobs: `symmetry`, `inset`, `rooms`, `doors`,
`keep_rings`, `others_inside`, `inner_pillars`, `pillars`, `mix`.
Runs: `local/pro-bases/seeds.json` (all 31 pro bases as pipeline candidates)
and `local/pattern/ranked.json` (7 pattern families, 95 admitted candidates),
both on the ranked-mix attacker set without Meteor Golem.

### Results (ranked-mix attackers, Meteor Golem excluded)

Screen (100 groups, untuned, placeholder traps): the best pro bases already
matched our best design: Clashloot c4f63ad0 +4.06 and video base f04 +3.58 vs
the user's base, against Design-226 +2.51 and rb06 +2.76. Several pro bases
scored below the user's base (f11, f22 about -2.1), plausibly digitizing errors.

Confirm (300 groups, oracle sweep, `local/pro-bases/seeds/report.json`):

| layout | vs user's base | 3★ |
|---|---|---|
| f04 + walls + setup | +4.75 [+3.98, +5.53] | 47% |
| f05 + walls + setup | +4.22 [+3.46, +4.97] | 53% |
| Design-226 + setup | +3.91 [+3.19, +4.62] | 55% |
| rb06 | +2.68 [+1.89, +3.46] | 66% |
| f31 + walls + setup (late videos) | +2.46 | 63% |
| f23 + walls + setup | +2.24 | 66% |

Head to head on a fresh seed (8888, 300 groups, sweep): f04 +0.51
[-0.18, +1.20] and f05 +0.58 [-0.11, +1.27] vs Design-226, so the confirm
lead is partly selection; a tuned pro base ties or slightly beats our best
design. Setup on f04 kept CC E, three multi Infernos and a Sweeper N.

Per playbook family (60 groups, 3★ rate, `local/pro-bases/families/`):

| family | Design-226 | f04 tuned | f05 tuned | pattern allin-10 |
|---|---|---|---|---|
| Super Bowler smash | 78% | 35% | 50% | 82% |
| Super Yeti | 7% | 23% | 10% | 17% |
| Root Rider charge | 80% | 73% | 73% | 100% |
| E-Drag | 93% | 63% | 80% | 93% |

f04 stops bowler smashes and E-Drags (+6.2 and +4.6 trophies vs Design-226)
and gives up Yeti (-5.0); Design-226 is the reverse. Root Rider charges
3-star every base. The compartment generator reproduces the pro look but not
the strength: its best of 95 screened at +1.05 vs the user's base and its
two tuned finalists confirmed at +1.02 (closed-2, 74% 3★) and +0.96
(allin-10, 76%), and its
doors line up into Root Rider lanes (100% 3★). Next: hybrids of f04's outer
structure with Design-226's Yeti-proof core, and doors that do not open a
straight lane to the core.

Yeti-weighted retune of f04 (`local/pro-bases/f04-yeti.json`, Yeti playbook
weight 5, 60 wall moves then setup): one wall move (a gap at (14, 12)) was
kept and changed nothing on confirm; setup's CC A and Sweeper SW lost
(+4.66 vs +4.88 for f04 as tuned, under that mix). f04's Yeti weakness is
structural, not a wall or setup detail; f04 + walls + setup stays the pick.
