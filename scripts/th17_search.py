"""Compare procedural and legacy TH17 layouts on equal budgets. Standard library only."""
import argparse
from collections import Counter
import json
from pathlib import Path
from statistics import mean
import subprocess


def rows(path):
    with path.open(encoding="utf-8") as f:
        return [json.loads(line) for line in f if line.strip()]


def write(path, records):
    with path.open("w", encoding="utf-8") as f:
        for record in records:
            print(json.dumps(record, separators=(",", ":")), file=f)


def wall_key(row):
    """Collapse rotations and reflections without relying on wall array order."""
    walls = row["layout"]["walls"]
    return min(tuple(sorted((x if a else 43-x, y if b else 43-y)
                            for u, v in walls for x, y in [(u,v) if c else (v,u)]))
               for a in range(2) for b in range(2) for c in range(2))


def shortlist(pool, n):
    # The builder knows the full layout. Attack planning uses a separate visible view.
    # Avoid spending the search budget on small variations of one wall plan.
    def prior(row):
        audit, genes = row["audit"], row["genome"]
        return (audit["hygiene_score"] + 3 * genes["xbow_air_count"]
                - 2 * audit["max_flame_flinger_value"]
                - 2 * audit["max_fireball_0invis_value"]
                - 0.3 * (325 - row["structural_walls"]))

    seen, selected = set(), []
    for row in sorted(pool, key=prior, reverse=True):
        walls = wall_key(row)
        if walls in seen or not row["audit"]["passed"]:
            continue
        seen.add(walls)
        selected.append(row)
        if len(selected) == n:
            return selected
    raise ValueError(f"Only {len(selected)} different qualifying layouts")


def read_trials(out):
    picks = json.loads((out / "picks.json").read_text())
    bases = {r["id"]: r for r in rows(out / "finalists.jsonl")}
    for mode in ("war", "ranked"):
        for trial in ("test", "repeat"):
            reports = rows(out / f"{trial}-{mode}.jsonl")
            if [r["id"] for r in reports] != list(bases):
                raise ValueError("Finalist order mismatch")
            for r in reports:
                bases[r["id"]].setdefault(mode, []).append(r)
    return picks, bases


def guide(out, challengers=False, *, start="cwl", diagnostics=None, labels=None, ranked_check=None,
          war_check=None, comments=None):
    picks, bases = read_trials(out)
    if challengers:
        extra, contenders = read_trials(out / "challengers")
        picks.update(extra)
        bases.update(contenders)
    if diagnostics:
        for key, reports in diagnostics.items():
            bases[key]["probes"] = reports
    for mode, check in [("war", war_check), ("ranked", ranked_check)]:
        if not check:
            continue
        reports = {r["id"]: r for r in rows(check)}
        for key, base in bases.items():
            extra = reports[key]
            if (extra["mode"] != base[mode][0]["mode"] or extra["eval_seeds"] != 9
                    or {a["army_id"] for a in extra["per_army"]} !=
                    {a["army_id"] for a in base[mode][0]["per_army"]}):
                raise ValueError("Incompatible additional run")
            base[mode].append(extra)
    payload = json.dumps({"picks": picks, "bases": bases, "start": start, "labels": labels, "comments": comments},
                         separators=(",", ":"))
    template = Path(__file__).with_name("th17_guide.html").read_text(encoding="utf8")
    (out / "TH17.html").write_text(template.replace("__DATA__", payload.replace("<", r"\u003c")), encoding="utf8")


def pick_layouts(war, ranked, stress):
    """Minimax across variants within each same-level attack family.

    A family gets one vote in the mean, regardless of how many variants we
    tried. A saturation tie falls through to stars and destruction.
    """
    if not war or war.keys() != ranked.keys() or war.keys() != stress.keys():
        raise ValueError("Incomplete paired screens")

    def losses(key):
        w, r = war[key], ranked[key]
        worst = {}
        for a in w["per_army"] + stress[key]["per_army"]:
            if a["tier"] != "th17_war":
                continue
            outcome = (a["three_star_rate"], a["avg_stars"], a["avg_destruction"])
            # The Ice Hound Hydra is independent of the Totem factorial.
            family = ("ice-hound-hydra" if a["army_id"] == "totem-sky-wagon-dragons-17-2"
                      else a["army_id"].rsplit("-", 2)[0])
            worst[family] = max(outcome, worst.get(family, outcome))
        triples, stars, damage = zip(*sorted(worst.values(), reverse=True))
        return {
            "war": (triples[0], mean(triples[:3]), mean(triples), mean(stars),
                    mean(damage), w["dip_mean_3star"]),
            "cwl": (w["dip_worst_3star"], w["dip_avg_stars"], w["dip_mean_3star"],
                    mean(triples[:3]), mean(triples), w["dip_avg_destruction"]),
            "ranked": (-r["defender_trophies"], -r["th17_th_surv"], -r["dip_th_surv"],
                       -w["composite_score"])
        }

    metrics = {k: losses(k) for k in war}
    return {mode: min(war, key=lambda k: metrics[k][mode]) for mode in ("war", "cwl", "ranked")}


def run(args):
    out = args.out.resolve()
    if Path("local").resolve() not in out.parents:
        raise ValueError("Use a directory under local/")
    if args.screen < 1 or args.pool < args.screen or args.threads < 1:
        raise ValueError("Need pool >= screen >= 1 and at least one worker")
    if (out / "screen.jsonl").exists():
        raise ValueError("Choose a fresh output directory to keep the prior search intact")
    out.mkdir(parents=True, exist_ok=True)
    (out / "campaign.json").write_text(json.dumps(vars(args), default=str, indent=2))

    def clash(*params):
        subprocess.run([args.bin, "th17", *map(str, params)], check=True)

    selection = []
    groups = ["open", "fixed"] + (["air"] if args.air_defense else [])
    for group in groups:
        folder = out / group
        clash("generate", "--out", folder, "--count", args.pool, "--seed", args.seed,
              "--threads", args.threads,
              *(["--templates"] if group == "fixed" else ["--air-defense"] if group == "air" else []))
        for row in shortlist(rows(folder / "candidates.jsonl"), args.screen):
            row["id"] = group + "-" + row["id"]
            selection.append(row)
    write(out / "screen.jsonl", selection)
    layouts = {r["id"]: r for r in selection}

    def evaluate(name, source, seed, ranked=False, confirm=False):
        scores = out / (name + ".jsonl")
        clash("batch-eval", "--layouts", source, "--out", scores,
              *(["--heatmaps-out", out / "war.f32"] if name == "war" else []),
              "--seed", seed, "--threads", args.threads, "--th19-dips",
              "--confirm" if confirm else "--fast", *(["--ranked"] if ranked else []))
        result = {r["id"]: r for r in rows(scores)}
        if list(result) != [r["id"] for r in rows(source)]:
            raise ValueError(f"Incomplete evaluation in {name}")
        for report in result.values():
            tier_counts = Counter(r["tier"] for r in report["per_army"])
            expected = (13, 8, 8) if confirm else (8, 4, 4)
            if tuple(tier_counts[k] for k in ("th17_war", "th18_dip", "th19_dip")) != expected:
                raise ValueError(f"Missing attackers in {name}")
        return result

    clash("batch-eval", "--layouts", out / "screen.jsonl", "--out", out / "stress.jsonl",
          "--fast", "--probes", "--seed", args.seed + 10000, "--threads", args.threads)
    stress = {r["id"]: r for r in rows(out / "stress.jsonl")}
    if any(len({a["army_id"] for a in r["per_army"]}) != 10 for r in stress.values()):
        raise ValueError("Incomplete stress roster")
    war = evaluate("war", out / "screen.jsonl", args.seed + 10000)
    ranked = evaluate("ranked", out / "screen.jsonl", args.seed + 10000, ranked=True)
    chosen = pick_layouts(war, ranked, stress)
    # Freeze the picks before opening the test set. No reranking on test results.
    ids = list(dict.fromkeys(chosen.values()))
    (out / "picks.json").write_text(json.dumps(chosen, indent=2), encoding="utf-8")
    for mode, key in chosen.items():
        write(out / f"{mode}.json", [layouts[key]["layout"]])
        clash("audit", out / f"{mode}.json")
    write(out / "finalists.jsonl", [layouts[k] for k in ids])
    evaluate("test-war", out / "finalists.jsonl", args.seed + 30000, confirm=True)
    evaluate("test-ranked", out / "finalists.jsonl", args.seed + 30000,
                           ranked=True, confirm=True)
    evaluate("repeat-war", out / "finalists.jsonl", args.seed + 80000, confirm=True)
    evaluate("repeat-ranked", out / "finalists.jsonl", args.seed + 80000, ranked=True, confirm=True)
    guide(out)
    _, trials = read_trials(out)
    for group in groups:
        keys = [k for k in layouts if k.startswith(group)]
        print(group, "screen", mean(war[k]["th17_mean_3star"] for k in keys),
              mean(war[k]["dip_mean_3star"] for k in keys),
              mean(ranked[k]["defender_trophies"] for k in keys))
    for mode, key in chosen.items():
        print(mode, key, mean(r["th17_mean_3star"] for r in trials[key]["war"]),
              mean(r["dip_mean_3star"] for r in trials[key]["war"]),
              mean(r["defender_trophies"] for r in trials[key]["ranked"]))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--bin", type=Path, default=Path("target/release/clash"))
    parser.add_argument("--out", type=Path, required=True)
    parser.add_argument("--pool", type=int, default=175)
    parser.add_argument("--air-defense", action="store_true", help="Also screen a procedural anti-air population")
    parser.add_argument("--screen", type=int, default=16)
    parser.add_argument("--seed", type=int, default=441201)
    parser.add_argument("--threads", type=int, default=14)
    args = parser.parse_args()
    if not args.bin.is_file() and args.bin.with_suffix(".exe").is_file():
        args.bin = args.bin.with_suffix(".exe")
    run(args)
