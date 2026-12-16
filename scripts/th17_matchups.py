"""Design and score paired TH17 defenses from visible-only scouting trials."""
from array import array
from copy import deepcopy
from itertools import product
from math import cos, radians, hypot, pi
from pathlib import Path
from statistics import mean
import math
import json
import argparse
import subprocess

from th17_search import rows, write

SPELLS = ("rage", "invis", "poison", "eq")
DIRECTIONS = ("E", "SE", "S", "SW", "W", "NW", "N", "NE")
WEIGHTS = {"dragons": .45, "throwers": .40, "roots": .15}


def by_group(report):
    groups = {}
    for a in report["per_army"]:
        family, tier, _ = a["army_id"].rsplit("-", 2)
        if "thrower" in family:
            kind = "throwers"
        elif "root-rider" in family:
            kind = "roots"
        elif "dragon" in family or "hydra" in family:
            kind = "dragons"
        else:
            raise ValueError(f"Unexpected focus army {family}")
        groups.setdefault((int(tier), kind), []).append(a)
    return groups


def score(report, weights=WEIGHTS):
    groups = by_group(report)
    def average(tiers, field, reduce=mean):
        return mean(sum(w * reduce(a[field] for a in groups[t, k])
                        for k, w in weights.items()) for t in tiers)

    dips = (18, 19)
    all_th = (17, 18, 19)
    return dict(trophies=average(dips, "defender_trophies"),
                worst_trophies=min(average([t], "defender_trophies") for t in dips),
                survival=1-average(dips, "th_kill_rate"),
                triples=average(all_th, "three_star_rate"),
                counters=average(all_th, "three_star_rate", max),
                worst=max(a["three_star_rate"] for a in report["per_army"]))


def loss(report):
    r = score(report)
    if report['mode'] == 'ranked':
        return (-r["trophies"], -r["worst_trophies"], -r["survival"])
    return (r["worst"], .5*r["counters"] + .5*r["triples"], r["triples"])


def towers(inputs):
    for row in inputs:
        for modes in product(SPELLS, repeat=2):
            candidate = deepcopy(row["layout"])
            sites = [b for b in candidate["buildings"] if b["key"] == "st"]
            if len(sites) != 2:
                raise ValueError("Expected two Spell Towers")
            for b, m in zip(sites, modes):
                b["mode"] = m
            yield dict(id="-".join((row["id"], *modes)), style=row["style"], layout=candidate)


def pos(b, size):
    return b['x']+size/2, b['y']+size/2


def heatmaps(path, count):
    data = array("f")
    with path.open('rb') as f:
        data.fromfile(f, count*4*44*44)
        if f.read(1):
            raise ValueError("Heatmap count mismatch")
    for start in range(0, len(data), 4*1936):
        yield [data[i:i+1936] for i in range(start, start+4*1936, 1936)]


def aim(layout, heat):
    """Score all 4x4x8x8 bearings on observed approach paths, then rescout."""
    ground, air, failure, expiry = heat
    guns = [b for k in ("firespitter", "sweeper") for b in layout["buildings"] if b["key"] == k]
    th = pos(next(b for b in layout["buildings"] if b["key"] == "th"), 4)
    # Sixteen sectors around the Town Hall. A Sweeper facing out towards
    # incoming units scores more than one pushing them towards the core.
    sectors = 16
    choices = []
    for b in guns:
        sweep = b['key'] == 'sweeper'
        x, y = pos(b, 2 if sweep else 3)
        table = {}
        for j in range(0, 8, 1 if sweep else 2):
            u, v = cos(j*pi/4), cos((j-2)*pi/4)
            cover = [0.] * sectors
            for i in range(1936):
                px, py = i % 44 + .5, i // 44 + .5
                dx, dy = px-x, py-y
                d = hypot(dx,dy)
                if d < (1 if sweep else .01) or d > (15 if sweep else 16):
                    continue
                if (dx*u + dy*v)/d < cos(radians(52.5 if sweep else 75)):
                    continue
                tx, ty = px-th[0], py-th[1]
                bearing = int(round(math.atan2(ty, tx)*sectors/(2*pi))) % sectors
                if sweep:
                    headwind = max(0., (dx*tx+dy*ty)/(d*max(.01,hypot(tx,ty))))
                    gain = air[i]*headwind
                else:
                    gain = ground[i]+air[i]
                cover[bearing] += gain * (1+failure[i]+expiry[i])
            table[DIRECTIONS[j]] = cover
        choices.append(table)
    # Diminishing returns on covering a sector twice.
    def value(combo):
        return sum(sum(v)**.5 for v in zip(*(t[d] for t,d in zip(choices,combo))))
    for b, direction in zip(guns, max(product(*choices), key=value)):
        b['mode'] = direction


def building_sizes():
    catalog = json.loads(Path("data/generated/catalog.json").read_text(encoding="utf-8"))
    return {key: int(bt["size"]) for key, bt in catalog["building_types"].items()}


def ambush(layout, heat, sizes=None):
    """Move hidden traps only. Leave the visible Giga Bomb as a possible decoy."""
    ground, air, failure, expiry = heat
    if sizes is None:
        sizes = building_sizes()
    occupied = {tuple(p) for p in layout["walls"]}
    guns, ad = [], []
    for b in layout["buildings"] + layout["traps"]:
        k = b["key"]
        size = sizes.get(k, 2 if k in ('giant','giga') else 3 if k == 'squad' else 1)
        occupied.update((b['x']+i,b['y']+j) for i in range(size) for j in range(size))
        if k in ('mono','th','inferno','ad','xbow','scatter','mat'):
            guns.append(pos(b,size))
        if k == 'ad':
            ad.append(pos(b,size))
    free = [(x,y) for x in range(5,39) for y in range(5,39) if (x,y) not in occupied]
    def support(x,y):
        return sum(1 for u,v in guns if hypot(x+.5-u,y+.5-v) <= 8)
    weights = {(x,y): 1+.12*support(x,y) for x,y in free}
    taken = set()
    for kind in ('tornado','seeking','airbomb','skeleton','spring','giant'):
        group = [b for b in layout['traps'] if b['key']==kind]
        large = kind == 'giant'
        # Preserve the other side of the village and keep separate trap triggers.
        for b in group[:{'tornado':1,'seeking':4,'airbomb':3,'skeleton':4,'spring':3,'giant':3}[kind]]:
            def weight(xy):
                x,y = xy
                i = y*44+x
                if kind == 'tornado':
                    volume = (air[i]+ground[i])*(1+3*expiry[i])
                elif kind in ('airbomb','seeking') or b.get("mode")=='air':
                    volume = air[i]*(1+expiry[i])
                else:
                    volume = ground[i]*(1+expiry[i])
                return weights[xy]*volume*(1+failure[i])
            for x,y in sorted(free,key=weight,reverse=True):
                tiles = {(x+i,y+j) for i in range(1+large) for j in range(1+large)}
                if occupied & tiles or not weight((x,y)):
                    continue
                if kind=='airbomb' and any(hypot(x+.5-u,y+.5-v)<4 for u,v in ad):
                    continue
                if any(t!=b and hypot(x-t['x'],y-t['y']) <= 4.25 for t in group):
                    continue
                if any(hypot(x-u,y-v)<2.5 for u,v in taken):
                    continue
                if kind=='spring' and not any((x+u,y+v) in occupied for u,v in ((0,1),(0,-1),(1,0),(-1,0))):
                    continue
                b['x'],b['y']=x,y
                taken.add((x,y))
                occupied.update(tiles)
                break


def variants(source, maps, ids=None):
    """Keep each parent paired with its heatmap, including after filtering."""
    sizes = building_sizes()
    for row, heat in zip(source, heatmaps(maps, len(source)), strict=True):
        if ids is not None and row["id"] not in ids:
            continue
        original = deepcopy(row["layout"])
        aimed = deepcopy(original)
        aim(aimed, heat)
        traps = deepcopy(original)
        ambush(traps, heat, sizes)
        # Aim edits only defense bearings. Trap placement only reads building
        # positions and types, so the two edits can be combined exactly.
        both = deepcopy(aimed)
        both["traps"] = deepcopy(traps["traps"])
        for suffix, layout in (("original", original), ("aim", aimed),
                               ("traps", traps), ("both", both)):
            yield dict(id=row["id"] + "-" + suffix, style=row["style"], layout=layout)


def evaluate(binary, folder, source, name, seed, ranked, confirm=False, heat=None, *, baseline=False):
    target = folder / (name + ".jsonl")
    command = [binary, "th17", "batch-eval", "--focus", "--th19-dips",
               "--layouts", source, "--out", target, "--seed", str(seed),
               "--confirm" if confirm else "--fast"]
    if ranked:
        command.append("--ranked")
    if baseline:
        command.append("--baseline")
    if heat:
        command.extend(["--heatmaps-out", heat])
    subprocess.run(command, check=True)
    results = rows(target)
    if [r["id"] for r in results] != [r["id"] for r in rows(source)]:
        raise ValueError("Unpaired layout reports")
    for r in results:
        check(r, confirm)
    return results


def check(report, confirm):
    counts = {"roots": 1, "throwers": 3 if confirm else 2, "dragons": 4 if confirm else 2}
    groups = by_group(report)
    expected = {(t,k): n for t in (17,18,19) for k,n in counts.items()}
    if ({g: len(a) for g,a in groups.items()} != expected or
            len(set(a["army_id"] for a in report["per_army"])) != sum(expected.values()) or
            report["eval_seeds"] != (9 if confirm else 2)):
        raise ValueError("Incomplete or duplicate attacks in " + report["id"])


def run(args):
    dest = args.out.resolve()
    if Path("local").resolve() not in dest.parents or dest.exists():
        raise ValueError("Use a fresh directory under local/")
    dest.mkdir(parents=True)
    inputs = rows(args.layouts)
    if not inputs or len({r["id"] for r in inputs}) != len(inputs):
        raise ValueError("Supply uniquely named layouts")
    pool = list(towers(inputs)) if args.matrix else inputs
    source = dest / "pool.jsonl"
    heat = dest / "traffic.f32"
    write(source, pool)
    results = {}
    for ranked, mode in enumerate(("war","ranked")):
        results[mode] = evaluate(args.bin, dest, source, mode, args.seed, ranked, heat=None if ranked else heat)
    # Compare a mode winner and its exact parent, always rescoring after a visible edit.
    ids = {min(reports,key=loss)["id"] for reports in results.values()}
    candidates = list(variants(pool, heat, ids))
    # A matrix replaces modes. Retain the user's exact starting layouts as controls.
    if args.matrix:
        candidates.extend(dict(row, id=row["id"]+"-control") for row in inputs)
    source = dest / "variants.jsonl"
    write(source, candidates)
    winners = {}
    for ranked,mode in enumerate(("war","ranked")):
        reports = evaluate(args.bin,dest,source,"screen-"+mode,args.seed+1,ranked)
        winners[mode] = min(reports,key=loss)["id"]
    selected = set(winners.values()) | {k+"-original" for k in ids}
    selected.update(r["id"] for r in candidates if r["id"].endswith("-control"))
    source = dest / "finalists.jsonl"
    finalists = {r["id"]: r for r in candidates if r["id"] in selected}
    write(source, finalists.values())
    for ranked, mode in enumerate(("war","ranked")):
        reports = evaluate(args.bin,dest,source,"test-"+mode,args.seed+10000,ranked,confirm=True)
        winners[mode] = min(reports, key=loss)["id"]
        write(dest / (mode+".json"), [finalists[winners[mode]]["layout"]])
        for r in reports:
            print(mode, r["id"], score(r))
    (dest/"picks.json").write_text(json.dumps(winners,indent=2))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--layouts", type=Path, required=True)
    parser.add_argument("--out", type=Path, required=True)
    parser.add_argument("--bin", type=Path, default=Path("target/release/clash"))
    parser.add_argument("--seed", type=int, default=681719)
    parser.add_argument("--matrix", action="store_true", help="Test all 16 ordered spell pairs at fixed sites")
    run(parser.parse_args())
