"""Attack-first TH17 search. Only freshly simulated layouts can win."""
import argparse
from collections import defaultdict
from dataclasses import asdict
import json
from math import hypot
from pathlib import Path
from random import Random
from statistics import mean
import subprocess
import sys
from time import perf_counter

from th17_search import guide, pick_layouts, rows, shortlist, wall_key, write


def save(path, data):
    path.write_text(json.dumps(data, indent=2, default=str, allow_nan=False), encoding="utf8")


def validate(batch, results, stage, ranked=False):
    ids = [r["id"] for r in batch]
    if not ids or len(ids) != len(set(ids)) or ids != [r["id"] for r in results]:
        raise ValueError("Missing, duplicate or misaligned results")
    tiers = ("th17_war", "th18_dip", "th19_dip")
    expected = {"confirm": (13, 8, 8), "probes": (10, 0, 0)}.get(stage, (8, 4, 4))
    roster = None
    for report in results:
        group = report["per_army"]
        signature = [(a["army_id"], a["tier"]) for a in group]
        if roster is None:
            roster = signature
        counts = tuple(sum(a["tier"] == t for a in group) for t in tiers)
        if (report["mode"] != ("ranked" if ranked else "war_cwl")
                or report["eval_seeds"] != (9 if stage == "confirm" else 2)
                or counts != expected or len(group) != sum(expected)
                or len({a["army_id"] for a in group}) != len(group)
                or signature != roster
                or any(key.rsplit("-", 2)[-2] != tier[2:4] for key, tier in signature)
                or any(not 0 <= a["three_star_rate"] <= 1 or not 0 <= a["clear_margin"] <= 180
                       or not 0 <= a["avg_stars"] <= 3 or not 0 <= a["avg_destruction"] <= 100
                       for a in group)):
            raise ValueError("Invalid evaluation for " + report["id"])
    return dict(zip(ids, results))


def risk(reports, mode):
    """Average repeated scouts per build. Give each family its strongest variant."""
    builds = defaultdict(list)
    for report in reports:
        for a in report["per_army"]:
            builds[a["army_id"]].append(a)
    worst = {}
    for key, group in builds.items():
        family, tier, _ = key.rsplit("-", 2)
        if key == "totem-sky-wagon-dragons-17-2":
            family = "ice-hound-hydra"
        triples = mean(a["three_star_rate"] for a in group)
        # A failed push that timed out never earns a speed bonus.
        margin = mean(a["three_star_rate"] * a["clear_margin"] for a in group)
        val = (triples, mean(a["avg_stars"] for a in group),
               mean(a["avg_destruction"] for a in group), margin)
        worst[tier, family] = max(val, worst.get((tier, family), val))

    def loss(tier):
        values = sorted((v for (t, _), v in worst.items() if t == tier), reverse=True)
        if not values:
            raise ValueError("Missing tier " + tier)
        triples, stars, damage, margin = zip(*values)
        return (triples[0], mean(triples[:3]), mean(triples), mean(stars),
                mean(damage), mean(margin))

    war, d18, d19 = map(loss, ("17", "18", "19"))
    dips = (max(d18[0], d19[0]), max(d18[1], d19[1]), max(d18[2], d19[2]),
            *(mean(v) for v in list(zip(d18, d19))[2:]))
    return war + dips if mode == "war" else dips + war


def niche(row):
    """Group by observable geometry and modes, independent of rotation and parent ID."""
    buildings = row["layout"]["buildings"]

    def center(key, size):
        b = next(b for b in buildings if b["key"] == key)
        return (b["x"] + size / 2, b["y"] + size / 2)

    x, y = center("th", 4)
    u, v = center("mono", 3)
    return (int(hypot(x - 22, y - 22) // 3), int(hypot(x - u, y - v) // 5),
            int(row["audit"]["closed_compartments"] // 4),
            tuple(sorted(b["mode"] for b in buildings if b["key"] == "st")))


def diversify(order, count, pool):
    chosen, rest, seen = [], [], set()
    for key in order:
        cell = niche(pool[key])
        if cell in seen:
            rest.append(key)
        else:
            chosen.append(key)
            seen.add(cell)
        if len(chosen) == count:
            break
    return (chosen + rest)[:count]


def elites(pool, histories, count):
    # One incumbent per cell and objective. Alternate the two objectives
    # so that the hardest dip never displaces every same-tier specialist.
    by_mode = {}
    for mode in ("war", "cwl"):
        order = sorted(histories, key=lambda k: (risk(histories[k], mode), k))
        by_mode[mode] = diversify(order, len(order), pool)
    return list(dict.fromkeys(k for pair in zip(*by_mode.values()) for k in pair))[:count]


def acquisition(folder, pool, trained, reports, pending, args):
    """The critic allocates scouting slots. No inferred value enters the archive."""
    import numpy as np
    sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "ml"))
    from coevolve import extract_targets
    from models import CriticEnsemble, FULL_CHANNELS, HEATMAP_CHANNELS, SCALAR_DIM, SIDE

    x = np.fromfile(folder / "routes/tensors.f32", "<f4").reshape(len(pool), FULL_CHANNELS, SIDE, SIDE)
    s = np.fromfile(folder / "routes/scalars.f32", "<f4").reshape(len(pool), SCALAR_DIM)
    heat = np.fromfile(folder / "train.f32", "<f4").reshape(len(trained), HEATMAP_CHANNELS, SIDE, SIDE)
    index = {k: i for i, k in enumerate(pool)}
    train, test = ([index[k] for k in group] for group in (trained, pending))
    armies = [a["army_id"] for a in reports[trained[0]]["per_army"]]
    ys, ya, _ = extract_targets([reports[k] for k in trained], armies)
    critic = CriticEnsemble(len(armies))
    metrics = critic.fit(x[train], s[train], ys, ya, heat, seed=args.seed, epochs=args.epochs)
    pred, spread, _ = critic.predict(x[test], s[test])
    scores = pred[:, 0] + 0.35 * spread
    if not np.isfinite(scores).all():
        raise ValueError("Nonfinite acquisition")
    # A small validation fold can give a misleading rank correlation. Even
    # with a positive value, reserve half the slots for independent exploration.
    data = asdict(metrics)
    data.update(device=str(critic.device), predictions=dict(zip(pending, map(float, scores))))
    save(folder / "critic.json", data)
    if metrics.oof_spearman <= 0:
        return []
    return [pending[i] for i in np.argsort(-scores, kind="stable")]


class Campaign:
    def __init__(self, args):
        self.args = args
        self.folder = args.out.resolve()
        if Path("local").resolve() not in self.folder.parents:
            raise ValueError("Use a fresh output folder under local/")
        if not (args.pool >= args.train + args.explore and args.train >= 8 and args.explore >= 2
                and 2 <= args.screen <= args.train and 1 <= args.parents <= args.screen
                and args.threads > 0 and args.epochs >= 0 and 0 < args.rounds <= 3000
                and 0 <= args.seed < 2**32 and 0 <= args.control <= args.pool):
            raise ValueError("Invalid search budget")
        self.folder.mkdir(parents=True, exist_ok=False)
        self.timings = {}
        self.archive = defaultdict(list)
        self.rosters = {}
        save(self.folder / "campaign.json", vars(args))

    def clash(self, name, *cmd):
        start = perf_counter()
        with (self.folder / (name + ".log")).open("w", encoding="utf8") as f:
            subprocess.run([self.args.bin, "th17", *map(str, cmd),
                            "--threads", str(self.args.threads)], check=True, stdout=f)
        self.timings[name] = perf_counter() - start
        save(self.folder / "timings.json", self.timings)
        print(name, round(self.timings[name], 2), flush=True)

    def generate(self, group, flag):
        dest = self.folder / group
        self.clash(group, "generate", "--count", self.args.pool, "--seed", self.args.seed,
                   "--out", dest, flag)
        batch = rows(dest / "candidates.jsonl")
        if len(batch) != self.args.pool or any(not r["audit"]["passed"] for r in batch):
            raise ValueError("Incomplete or rejected generator output")
        if flag == "--routes" and any(r["audit"]["max_backpack_ad_hits"] > 1 for r in batch):
            raise ValueError("Exposed route candidate")
        return [dict(r, id=group + "-" + r["id"]) for r in batch]

    def evaluate(self, name, batch, stage, offset, *, ranked=False, edits=False):
        source, dest = (self.folder / (name + suffix) for suffix in ("-layouts.jsonl", ".jsonl"))
        write(source, batch)
        flags = ["--fast", "--probes"] if stage == "probes" else ["--" + stage, "--th19-dips"]
        if ranked:
            flags.append("--ranked")
        if edits:
            flags += ["--neighbors-out", self.folder / (name + "-edits.jsonl")]
        if name == "train":
            flags += ["--heatmaps-out", self.folder / "train.f32"]
        self.clash(name, "batch-eval", "--layouts", source, "--out", dest, "--strict",
                   "--seed", self.args.seed + offset, *flags)
        result = validate(batch, rows(dest), stage, ranked)
        armies = tuple(a["army_id"] for a in next(iter(result.values()))["per_army"])
        key = "fast" if stage == "pilot" else stage
        if self.rosters.setdefault(key, armies) != armies:
            raise ValueError("Inconsistent attack roster across batches")
        return result

    def search(self):
        args, folder = self.args, self.folder
        rng = Random(args.seed)
        pool = {r["id"]: r for r in self.generate("routes", "--routes")}
        order = list(pool)
        rng.shuffle(order)
        unique = {}
        for k in order:
            unique.setdefault(wall_key(pool[k]), k)
        order = list(unique.values())
        train = diversify(order, args.train, pool)
        used = set(train)
        pending = [k for k in order if k not in used]
        if len(train) != args.train or len(pending) < args.explore:
            raise ValueError("Too few unique wall plans. Increase --pool.")
        labels = self.evaluate("train", [pool[k] for k in train], "pilot", 6000)
        learned = []
        if args.epochs:
            start = perf_counter()
            learned = acquisition(folder, pool, train, labels, pending, args)
            self.timings["critic"] = perf_counter() - start
        picks = diversify(learned, args.explore // 2, pool)
        extra = [k for k in pending if k not in picks]
        chosen = picks + diversify(extra, args.explore - len(picks), pool)
        save(folder / "acquisition.json", dict(learned=picks, exploration=chosen[len(picks):]))
        labels.update(self.evaluate("explore", [pool[k] for k in chosen], "pilot", 6000))
        for k, v in labels.items():
            self.archive[k].append(v)
        hashes = {r["layout_hash"] for r in pool.values()}
        for i in range(args.rounds):
            selected = elites(pool, self.archive, args.parents)
            tag = "round" + str(i)
            # This second scout is independent from the pilot. Compare every
            # child to its exact parent on the same seed and equal budgets.
            parents = self.evaluate(tag, [pool[k] for k in selected], "pilot", 7000 + i, edits=True)
            for k, report in parents.items():
                self.archive[k].append(report)
            children = []
            for row in rows(folder / (tag + "-edits.jsonl")):
                if row["parent"] not in parents or not row["audit"]["passed"]:
                    raise ValueError("Invalid edit")
                # An opening swap can improve total HP while lining up
                # two Air Defenses for a single center-directed dash.
                if row["audit"]["max_backpack_ad_hits"] > 1:
                    continue
                if row["layout_hash"] in hashes:
                    continue
                hashes.add(row["layout_hash"])
                # Local edit numbers repeat whenever an incumbent returns.
                # Include the round so different proposals never share labels.
                row = dict(row, id=f"{tag}-{row['id']}")
                if row["id"] in pool:
                    raise ValueError("Duplicate child ID")
                pool[row["id"]] = row
                children.append(row)
            if not children:
                continue
            results = self.evaluate(tag + "-children", children, "pilot", 7000 + i)
            for row in children:
                k, parent = row["id"], parents[row["parent"]]
                if any(risk([results[k]], mode) < risk([parent], mode) for mode in ("war", "cwl")):
                    self.archive[k].append(results[k])
            save(folder / (tag + "-archive.json"), [
                dict(id=k, cell=niche(pool[k]), trials=len(self.archive[k]))
                for k in elites(pool, self.archive, len(self.archive))])
        best = elites(pool, self.archive, args.screen)
        batch = [pool[k] for k in best]
        war = self.evaluate("screen", batch, "fast", 10000)
        stress = self.evaluate("stress", batch, "probes", 10000)
        repeat = self.evaluate("rescout", batch, "fast", 20000)
        # The probes include independently scheduled versions of three
        # ordinary armies. Merge identical build IDs before family maxima.
        winners = {mode: min(best, key=lambda k: risk([war[k], repeat[k], stress[k]], mode))
                   for mode in ("war", "cwl")}
        if args.control:
            baseline = []
            for group, flag in [("old", "--legacy"), ("fixed", "--templates")]:
                baseline += shortlist(self.generate(group, flag), args.control)
            pool.update({r["id"]: r for r in baseline})
            old = self.evaluate("control", baseline, "fast", 10000)
            probes = self.evaluate("control-stress", baseline, "probes", 10000)
            # The ranked argument affects only the unused ranked winner.
            old_picks = pick_layouts(old, old, probes)
            winners.update({"old-" + mode: old_picks[mode] for mode in ("war", "cwl")})
        save(folder / "picks.json", winners)
        finalists = [pool[k] for k in dict.fromkeys(winners.values())]
        write(folder / "finalists.jsonl", finalists)
        for mode, k in winners.items():
            write(folder / (mode + ".json"), [pool[k]["layout"]])
            self.clash("audit-" + mode, "audit", folder / (mode + ".json"))
        self.confirm(finalists, winners)

    def confirm(self, finalists, winners):
        trials = []
        for tag, offset in [("test", 30000), ("repeat", 80000)]:
            trials.append(self.evaluate(tag + "-war", finalists, "confirm", offset))
            self.evaluate(tag + "-ranked", finalists, "confirm", offset, ranked=True)
        labels = {"war": "Route War", "cwl": "Route CWL", "old-war": "Control War", "old-cwl": "Control CWL"}
        comments = {}
        for mode, k in winners.items():
            row = next(r for r in finalists if r["id"] == k)
            origin = "Original search" if mode.startswith("old") else "Route search"
            comments[mode] = f"{origin}. Frozen before confirmation. " + row.get("edit", "")
        guide(self.folder, labels={mode: labels[mode] for mode in winners}, comments=comments)
        save(self.folder / "confirmation.json", {
            mode: {field: mean(t[k][field] for t in trials)
                   for field in ("th17_mean_3star", "dip_mean_3star", "th17_avg_stars",
                                 "dip_avg_stars", "th17_worst_3star", "dip_worst_3star")}
            for mode, k in winners.items()})


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--bin", type=Path, default=Path("target/release/clash"))
    parser.add_argument("--out", type=Path, required=True)
    for name, default in dict(pool=128, train=32, explore=16, epochs=0, parents=4, rounds=2,
                              screen=8, control=0, seed=441201, threads=14).items():
        parser.add_argument("--" + name, type=int, default=default)
    config = parser.parse_args()
    if not config.bin.is_file() and config.bin.with_suffix(".exe").is_file():
        config.bin = config.bin.with_suffix(".exe")
    Campaign(config).search()
