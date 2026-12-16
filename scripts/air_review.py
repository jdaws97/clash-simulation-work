"""Render one or more paired th17 probe --air runs as Markdown."""
import argparse
import json
from collections import Counter, defaultdict
from pathlib import Path
from statistics import mean


def load_reports(paths):
    groups = defaultdict(list)
    seen = set()
    for path in paths:
        data = json.loads(path.read_text(encoding="utf-8"))
        key = data["layout"], data["mode"], data["seed"]
        if key in seen:
            raise ValueError(f"duplicate layout, mode and seed in {path}")
        seen.add(key)
        for row in data["probes"]:
            army, tier, _ = row["army_id"].rsplit("-", 2)
            label = {"totem-sky-wagon-dragons": "Sky Wagon",
                     "clone-blimp-hydra": "Hydra"}[army]
            pairs = defaultdict(dict)
            for battle in row["battles"]:
                pair = pairs[battle["trace"]["index"]]
                variant = battle["variant"]
                if variant in pair:
                    raise ValueError(f"duplicate {variant} trial in {path}")
                pair[variant] = battle
            if (set(pairs) != set(range(len(pairs))) or not pairs
                    or any("full" not in pair or pair.keys() != pairs[0].keys()
                           for pair in pairs.values())):
                raise ValueError(f"incomplete pairs for {army} in {path}")
            groups[key[:2], label, int(tier)].extend(pairs.values())
    return groups


def triple(battle):
    return battle["trace"]["stars"] == 3


def siege_summary(army, full):
    """Keep older captures readable without treating missing observations as zero."""
    if not all("air_siege" in b and "peak_rage_housing" in b for b in full):
        return []
    observations = [b["air_siege"] for b in full]
    total = len(full)
    peak = int(max(b["peak_rage_housing"] for b in full))
    over = sum(b["rage_over_cap_seconds"] > 0 for b in full)
    locks = sum(s["ad_lock_s"] > 0 for s in observations)
    protected = sum(s["tome_s"] > 0 for s in observations)
    lines = [
        f"Peak live Rage Gem coverage was {peak} housing. "
        f"{over}/{total} full attacks exceeded 260.",
        "",
        f"The siege spent an average of {mean(s['ad_range_s'] for s in observations):.1f}s "
        f"in active Air Defense range during {mean(s['live_s'] for s in observations):.1f}s "
        f"of flight. Air Defenses locked on in {locks}/{total} attacks. "
        f"Tome covered the siege in {protected}/{total}. "
        f"Mean damage taken was {mean(s['damage_taken'] for s in observations):,.0f}, "
        f"including {mean(s['trap_damage'] for s in observations):,.0f} from traps.",
        "",
    ]
    if army == "Sky Wagon":
        launches = Counter(len(b["wagon_launches"]) for b in full)
        lines.extend(["Barrel launches per attack grouped by count", "",
                      "| Barrels launched | Attacks |", "|---:|---:|"])
        lines.extend(f"| {n} | {c} |" for n, c in sorted(launches.items()))
        lines.append("")
    return lines


def render(groups):
    lines = ["# Air attack diagnostics", "",
             "Each trial reuses its scout-selected plan and battle seed. Removing an item can "
             "change subsequent targeting, timing and reactive casts. Counts describe these "
             "simulations only. Trials sharing a plan are correlated.", "",
             "## Full attacks", "",
             "| Layout and mode | Army | Attacker | Triples | Mean damage | Mean time |",
             "|---|---|---|---:|---:|---:|"]
    armies = defaultdict(list)
    for ((layout, mode), army, th), pairs in sorted(groups.items()):
        armies[army].extend(pairs)
        full = [p["full"] for p in pairs]
        lines.append(f"| {layout} ({mode}) | {army} | TH{th} | "
                     f"{sum(map(triple, full))}/{len(full)} | "
                     f"{mean(b['trace']['damage'] for b in full):.1f}% | "
                     f"{mean(b['trace']['seconds'] for b in full):.1f}s |")
    if any("no_arrow_building_damage" in p for pairs in armies.values() for p in pairs):
        lines.extend(["", "## Opening equipment controls", "",
                      "Rows ending in _building_damage suppress building damage from Giant Arrow, "
                      "Rocket Backpack or both. Passive boosts, dash movement and hits on defending "
                      "troops remain enabled. TH17 Hydra carries no Backpack. A different first hit "
                      "can change later targeting. These controls are diagnostic scenarios.", ""])
    for army, pairs in armies.items():
        lines.extend(["", f"## {army}", ""])
        lines.extend(siege_summary(army, [p["full"] for p in pairs]))
        lines.extend(["Lost and gained count paired flips out of and into a triple. "
                      "The control column covers only the matching trials.", "",
                      "| Change | Control | Triples | Lost | Gained | TH17 | TH18 | TH19 |",
                      "|---|---:|---:|---:|---:|---:|---:|---:|"])
        for variant in dict.fromkeys(k for p in pairs for k in p):
            subset = [p for p in pairs if variant in p]
            flips = Counter((triple(p["full"]), triple(p[variant])) for p in subset)
            tiers = []
            for tier in (17, 18, 19):
                results = [triple(p[variant]) for (_, a, t), rows in groups.items()
                           if a == army and t == tier for p in rows if variant in p]
                tiers.append(f"{sum(results)}/{len(results)}" if results else "-")
            lines.append(f"| {variant} | {sum(triple(p['full']) for p in subset)}/{len(subset)} "
                         f"| {sum(triple(p[variant]) for p in subset)}/{len(subset)} "
                         f"| {flips[True, False]} | {flips[False, True]} | "
                         + " | ".join(tiers) + " |")
        lines.append("")
        for variant in ("full", "queen_adjacent", "yeti_only", "no_siege_cc"):
            trials = [p[variant] for p in pairs if variant in p]
            if not trials:
                continue
            kills = Counter(int(b["arrow_ad_kills"]) for b in trials)
            copies = Counter(k for b in trials for k in b["direct_copies"])
            lines.append(f"- {variant} ({len(trials)} attacks) grouped by Air Defenses destroyed by Giant Arrow. "
                         + ", ".join(f"{n} destroyed in {c} attacks" for n, c in sorted(kills.items()))
                         + ".")
            if copies:
                lines.append("  Direct Clone targets by number of attacks were "
                             + ", ".join(f"{k} ({c})" for k, c in copies.most_common()) + ".")
    return "\n".join(lines) + "\n"


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("reports", type=Path, nargs="+")
    print(render(load_reports(parser.parse_args().reports)), end="")
