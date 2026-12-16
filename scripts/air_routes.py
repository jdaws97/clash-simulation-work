"""Build a self-contained air-route viewer from one or more --air-routes reports."""
import argparse
import json
from pathlib import Path


def check_combat(route, path):
    """Check subset accounting and keep old flight-only reports readable."""
    if "combat" not in route:
        return
    c = route["combat"]
    for field in ("ad_hp", "opening_hp"):
        for source, value in c[field].items():
            if not 0 <= value <= c["building_hp"].get(source, 0) + 1e-6:
                raise ValueError(f"Inconsistent {field} for {source} in {path}")
    if not 0 <= c["missed_direct"] <= c["direct_resolved_raw"] + 1e-6:
        raise ValueError(f"Inconsistent projectile totals in {path}")
    previous = 0
    for i, m in enumerate(route["milestones"], 1):
        if i > 4 or m["pct"] != 25 * i or m["t"] < previous:
            raise ValueError(f"Inconsistent destruction milestones in {path}")
        previous = m["t"]


def bundle(layout, runs, sizes):
    base = json.loads(layout.read_text(encoding="utf-8"))
    reports = []
    for path in runs:
        report = json.loads(path.read_text(encoding="utf-8"))
        if report["layout"] != base["name"]:
            raise ValueError(f"Wrong layout for {path}")
        for row in report["probes"]:
            if not all("route" in b for b in row["battles"]):
                raise ValueError(f"Use probe --air-routes to create {path}")
            for b in row["battles"]:
                check_combat(b["route"], path)
                for site in b["route"]["defenses"]:
                    if abs(sum(site["seconds"].values()) - b["air_siege"]["live_s"]) > 1e-5:
                        raise ValueError(f"Flight coverage mismatch in {path}")
        reports.append(report)
    buildings = [[b["key"], b["x"], b["y"], sizes[b["key"]]["size"]] for b in base["buildings"]]
    return dict(name=base["name"], walls=base["walls"], buildings=buildings, runs=reports)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--case", nargs="+", action="append", required=True,
                        help="Layout JSON followed by its route reports")
    parser.add_argument("--out", required=True, type=Path)
    args = parser.parse_args()
    root = Path(__file__).resolve().parents[1]
    target = args.out.resolve()
    if not any(target.is_relative_to(root / sub) for sub in ("local", "private")):
        parser.error("Save personal layout reports under local/ or private/")
    if any(len(case) < 2 for case in args.case):
        parser.error("Each case needs a layout and at least one report")
    catalog = json.loads((root / "data/generated/catalog.json").read_text(encoding="utf-8"))
    sizes = catalog["building_types"]
    # Match the Squad Center overlay in clash-data.
    sizes.setdefault("squad", sizes["dbarracks"])
    cases = [bundle(Path(case[0]), list(map(Path, case[1:])), sizes)
             for case in args.case]
    template = Path(__file__).with_suffix(".html").read_text(encoding="utf-8")
    payload = json.dumps(cases, separators=(",", ":")).replace("<", "\\u003c")
    target.parent.mkdir(parents=True, exist_ok=True)
    target.write_text(template.replace("/*CASES*/[]", payload), encoding="utf-8")
