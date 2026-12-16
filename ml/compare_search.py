"""Compare a neural shortlist to the geometry prior on previously unscored walls."""
import argparse
import json
from pathlib import Path
from statistics import mean
import subprocess
import sys

import numpy as np

from coevolve import extract_targets, find_clash_bin
from models import CriticEnsemble, FULL_CHANNELS, HEATMAP_CHANNELS, SCALAR_DIM, SIDE

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "scripts"))
from th17_search import rows, shortlist, wall_key, write


def compare(folder, binary, count, seed, epochs):
    if not folder.resolve().is_relative_to(Path("local").resolve()):
        raise ValueError("Use a search directory under local/")
    if count < 1 or epochs < 1:
        raise ValueError("Count and epochs must be positive")
    layouts, features, scalars = [], [], []
    for name in ("open", "fixed"):
        group = folder / name
        pool = rows(group / "candidates.jsonl")
        for row in pool:
            row["id"] = name + "-" + row["id"]
        layouts.extend(pool)
        features.append(np.fromfile(group / "tensors.f32", "<f4").reshape(len(pool), FULL_CHANNELS, SIDE, SIDE))
        scalars.append(np.fromfile(group / "scalars.f32", "<f4").reshape(len(pool), SCALAR_DIM))
    x, s = np.concatenate(features), np.concatenate(scalars)
    scores = rows(folder / "war.jsonl")
    index = {r["id"]: i for i, r in enumerate(layouts)}
    train = [index[r["id"]] for r in scores]
    if [r["id"] for r in scores] != [r["id"] for r in rows(folder / "screen.jsonl")]:
        raise ValueError("Unaligned training labels")
    armies = [a["army_id"] for a in scores[0]["per_army"]]
    ys, ya, _ = extract_targets(scores, armies)
    heat = np.fromfile(folder / "war.f32", "<f4").reshape(len(train), HEATMAP_CHANNELS, SIDE, SIDE)
    critic = CriticEnsemble(len(armies))
    print(critic.device, critic.fit(x[train], s[train], ys, ya, heat, epochs=epochs, seed=seed))
    used = {wall_key(layouts[i]) for i in train}
    pool = []
    for row in layouts:
        key = wall_key(row)
        if key not in used and row["audit"]["passed"]:
            used.add(key)
            pool.append(row)
    pending = [index[r["id"]] for r in pool]
    predicted = critic.predict(x[pending], s[pending])[0][:, 0]
    if not np.isfinite(predicted).all():
        raise ValueError("Nonfinite critic predictions")
    choices = {"prior": [], "critic": []}
    for name in ("open", "fixed"):
        subset = [i for i, row in enumerate(pool) if row["id"].startswith(name + "-")]
        choices["prior"].extend(r["id"] for r in shortlist([pool[i] for i in subset], count))
        best = sorted(subset, key=lambda i: -predicted[i])[:count]
        choices["critic"].extend(pool[i]["id"] for i in best)
    (folder / "comparison.json").write_text(json.dumps(choices, indent=2))
    selected = list(dict.fromkeys(choices["prior"] + choices["critic"]))
    source, dest = folder / "comparison-layouts.jsonl", folder / "comparison-scores.jsonl"
    write(source, [layouts[index[key]] for key in selected])
    subprocess.run([binary, "th17", "batch-eval", "--layouts", source, "--out", dest,
                    "--fast", "--threads", "14", "--th19-dips", "--seed", str(seed)], check=True)
    results = {r["id"]: r for r in rows(dest)}
    if list(results) != selected:
        raise ValueError("Incomplete comparison")
    extract_targets(list(results.values()), armies)
    for method, keys in choices.items():
        print(method, len(keys), {metric: mean(results[k][metric] for k in keys)
              for metric in ("composite_score", "th17_mean_3star", "dip_mean_3star")})


def confirm(folder, binary, base_seed):
    # Freeze two candidates per method. Use the same two trial seeds as the
    # initial finalists so that comparisons share battle conditions.
    choices = json.loads((folder / "comparison.json").read_text())
    results = {r["id"]: r for r in rows(folder / "comparison-scores.jsonl")}
    layouts = {r["id"]: r for r in rows(folder / "comparison-layouts.jsonl")}
    picks = {}
    for method, keys in choices.items():
        for i, key in enumerate(sorted(keys, key=lambda k: -results[k]["composite_score"])[:2]):
            picks[method + str(i + 1)] = key
    dest = folder / "challengers"
    dest.mkdir(exist_ok=True)
    (dest / "picks.json").write_text(json.dumps(picks, indent=2))
    source = dest / "finalists.jsonl"
    write(source, [layouts[k] for k in dict.fromkeys(picks.values())])
    for name, key in picks.items():
        write(dest / (name + ".json"), [layouts[key]["layout"]])
    for trial, offset in (("test", 30000), ("repeat", 80000)):
        for mode in ("war", "ranked"):
            subprocess.run([binary, "th17", "batch-eval", "--layouts", source,
                            "--out", dest / f"{trial}-{mode}.jsonl", "--confirm", "--threads", "14",
                            "--th19-dips", "--seed", str(base_seed + offset),
                            *(["--ranked"] if mode == "ranked" else [])], check=True)
    from th17_search import guide
    guide(folder, challengers=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("folder", type=Path)
    parser.add_argument("--bin")
    parser.add_argument("--count", type=int, default=8, help="Candidates per method per generator")
    parser.add_argument("--seed", type=int, default=491201)
    parser.add_argument("--epochs", type=int, default=35)
    parser.add_argument("--confirm", action="store_true")
    args = parser.parse_args()
    binary = find_clash_bin(args.bin)
    compare(args.folder, binary, args.count, args.seed, args.epochs)
    if args.confirm:
        config = json.loads((args.folder / "campaign.json").read_text())
        confirm(args.folder, binary, config["seed"])
