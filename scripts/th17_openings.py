"""Compare a legal TH17 control and its opening repairs on the same scouting seeds."""
import argparse
import json
from pathlib import Path
from statistics import mean
import subprocess

from th17_matchups import check, evaluate, rows, write


def compare_repairs(candidate, control):
    """Only compare matched runs. A negative triple difference favors the edit."""
    def triple_counts(row):
        counts = {}
        for army in row["per_army"]:
            family = army["army_id"].rsplit("-", 2)[0]
            counts[family] = counts.get(family, 0) + round(row["eval_seeds"] * army["three_star_rate"])
        return counts

    war = [triple_counts(r) for r in candidate["war"]]
    old = [triple_counts(r) for r in control["war"]]
    trophy_delta = [a-b for a, b in zip(candidate["dip_runs"], control["dip_runs"], strict=True)]
    triples = [sum(a.values()) - sum(b.values()) for a, b in zip(war, old, strict=True)]
    details = [[name.replace("-", " "), sum(r[name] for r in old), sum(r[name] for r in war)]
               for name in war[0]]
    return dict(control=control["id"], trophy_delta=mean(trophy_delta),
                ranked_wins=sum(d > 0 for d in trophy_delta), war_wins=sum(d < 0 for d in triples),
                war_delta=sum(triples), by_army=details)


def report(out, layouts, controls, seeds, *, labels=None, comments=None):
    if not seeds or len(set(seeds)) != len(seeds):
        raise ValueError("Use distinct scouting seeds")
    keys = [base["id"] for base in layouts + controls]
    if not layouts or not controls or len(set(keys)) != len(keys):
        raise ValueError("Supply repairs and controls with unique IDs")
    bases = {b["id"]: dict(b, ranked=[], war=[]) for b in layouts + controls}
    roster = None
    notes = dict(comments or {})
    for mode in ("ranked", "war"):
        for seed in seeds:
            for group, entries in (("challenge", layouts), ("parent", controls)):
                runs = rows(out / f"{group}-{mode}-{seed}.jsonl")
                if [r["id"] for r in runs] != [b["id"] for b in entries]:
                    raise ValueError("Missing or reordered layout results")
                for run in runs:
                    check(run, True)
                    ids = sorted(a["army_id"] for a in run["per_army"])
                    if roster is None:
                        roster = ids
                    if ids != roster or run["mode"] != ("ranked" if mode == "ranked" else "war_cwl"):
                        raise ValueError("Mismatched roster or mode")
                    key = run["id"]
                    base = bases[key]
                    if group == "parent":
                        base["audit"] = run["baseline_audit"]
                        notes.setdefault(key, "Original layout. " + " ".join(base["audit"]["failures"]))
                    elif not base["audit"]["passed"]:
                        raise ValueError("A repair failed design checks")
                    else:
                        notes.setdefault(key, "Test the new opening from both sides in a friendly challenge.")
                    base[mode].append(run)
    for base in bases.values():
        def dip_values(run, field):
            return mean(a[field] for a in run["per_army"] if a["tier"] in ("th18_dip", "th19_dip"))

        base["dip_runs"] = [dip_values(run, "defender_trophies") for run in base["ranked"]]
        base["dip_survival"] = 1 - mean(dip_values(run, "th_kill_rate") for run in base["ranked"])
        triples = sum(round(9 * a["three_star_rate"]) for run in base["war"] for a in run["per_army"])
        print(base["id"], f'{mean(base["dip_runs"]):.3f} defender trophies, '
              f'{triples}/{len(seeds)*len(roster)*9} war triples')
    for edit in layouts:
        key = edit.get("control", controls[0]["id"] if len(controls) == 1 else None)
        if key not in {r["id"] for r in controls}:
            raise ValueError("Identify the original layout for each repair")
        candidate = bases[edit["id"]]
        candidate["comparison"] = compare_repairs(candidate, bases[key])
    data = dict(bases=bases, picks={key: key for key in keys}, start=keys[0],
                labels=labels or {key: "Repair " + str(i+1) if i < len(layouts) else key
                                  for i, key in enumerate(keys)}, comments=notes)
    template = Path(__file__).with_name("th17_guide.html").read_text(encoding="utf8")
    payload = json.dumps(data, separators=(",", ":")).replace("<", r"\u003c")
    (out / "TH17.html").write_text(template.replace("__DATA__", payload), encoding="utf8")


def run(args):
    out = args.out.resolve()
    if Path("local").resolve() not in out.parents or out.exists():
        raise ValueError("Use a fresh directory under local/")
    if args.limit < 1 or len(set(args.seeds)) != len(args.seeds) or min(args.seeds) < 0:
        raise ValueError("Use a positive limit and distinct nonnegative seeds")
    parent = json.loads(args.layout.read_text(encoding="utf8"))
    out.mkdir(parents=True)
    controls = [dict(id="Original", style="control", layout=parent.get("layout", parent))]
    path = out / "challenge.jsonl"
    subprocess.run([args.binary, "th17", "audit", args.layout,
                    "--opening-repairs", path, "--limit", str(args.limit)], check=True)
    layouts = rows(path)
    if not layouts:
        raise ValueError("No qualifying swaps found for this layout")
    controls[0]["opening"] = layouts[0]["source_opening"]
    write(out / "parents.jsonl", controls)
    for seed in args.seeds:
        for mode in ("ranked", "war"):
            for group, source in (("parent", out / "parents.jsonl"), ("challenge", path)):
                evaluate(args.binary, out, source, f"{group}-{mode}-{seed}", seed,
                         mode == "ranked", confirm=True, baseline=group == "parent")
    report(out, layouts, controls, args.seeds)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("layout", type=Path)
    parser.add_argument("--out", type=Path, required=True)
    parser.add_argument("--binary", default="target/release/clash")
    parser.add_argument("--limit", type=int, default=4)
    parser.add_argument("--seeds", type=int, nargs="+", required=True)
    run(parser.parse_args())
