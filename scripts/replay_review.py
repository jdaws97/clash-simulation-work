"""Report dated, manually read live attacks and separate TH17 probe results."""
import argparse
import json
import re
from datetime import date, timedelta
from pathlib import Path
from statistics import mean, median

PATCH = date(2026, 11, 16)
NAMES = {
    "rc-charge-root-rider-17-1": "Root Rider control",
    "rc-charge-root-rider-17-2": "12 Valkyries",
    "rc-charge-root-rider-17-3": "12 Valkyries, 50s hold",
    "totem-sky-wagon-dragons-17-1": "Wagon + 10 Totems",
    "totem-sky-wagon-dragons-17-2": "Ice Hound Hydra",
    "totem-sky-wagon-dragons-17-3": "Slammer + 10 Totems",
    "totem-sky-wagon-dragons-17-4": "Wagon + Rage and Freeze",
    "totem-sky-wagon-dragons-17-5": "Slammer + Rage and Freeze",
    "rc-charge-dragons-17-1": "RC air control",
    "rc-charge-dragons-17-2": "11 Invisibility, RC first",
}


def classify(hit, cutoff, today):
    published = date.fromisoformat(hit["published"])
    battle = date.fromisoformat(hit["battle_date"]) if hit.get("battle_date") else None
    if published > today or (battle and battle > published):
        raise ValueError("inconsistent source dates")
    if published < cutoff or (battle and battle < cutoff):
        return "expired"
    if hit["defender"] != 17 or hit["mode"] not in {"ranked", "war", "cwl"}:
        return "context only"
    if not battle or not hit.get("date_evidence"):
        return "battle date unverified"
    if hit["attacker"] not in {17, 18, 19} or not hit.get("tiers_verified"):
        return "matchup unverified"
    return "dated example"


def timing(hit):
    """Frames are [video second, live battle seconds left, damage, units held]."""
    if not hit["frames"]:
        if hit["mode"] != "guide":
            raise ValueError("missing live frames")
        return hit["start"], "roster only", "unknown"
    last_video, last_time, last_damage, last_count = -1, 181, 0, hit["count"]
    lower = upper = None
    for video, left, damage, held in hit["frames"]:
        if not (video > last_video and 0 <= left < last_time
                and last_damage <= damage <= 100 and 0 <= held <= last_count):
            raise ValueError(f"bad clock, damage or inventory at {video}s")
        if held == hit["count"]:
            lower = 180 - left
        elif upper is None:
            upper = 180 - left
        last_video, last_time, last_damage, last_count = video, left, damage, held
    stars = hit["stars"]
    if stars not in range(4) or (stars == 3) != (last_damage == 100):
        raise ValueError("inconsistent stars")
    window = f"after {lower}s" if lower is not None else ""
    if upper is not None:
        window += (" and " if window else "") + f"by {upper}s"
    return hit["frames"][0][0], window.strip(), f"{stars} stars, {last_damage}%"


def observations(hits, today, patch):
    if not PATCH <= patch <= today:
        raise ValueError("invalid patch floor")
    floor = max(patch, today - timedelta(days=28))
    lines = ["# TH17 attack review", "",
             f"Reviewed {today}. Earliest accepted date {floor}. Upload and battle dates are checked separately. "
             "Unverified footage can suggest a test. No video contributes a training label or army weight.", ""]
    seen, intervals = set(), {}
    for hit in hits:
        video = hit["video"]
        if not re.fullmatch(r"[a-zA-Z0-9_-]{11}", video):
            raise ValueError("invalid video ID")
        status = classify(hit, floor, today)
        if status == "expired":
            continue
        start, window, outcome = timing(hit)
        end = hit.get("result_at", hit["frames"][-1][0] if hit["frames"] else start)
        if hit["event"] in seen or any(start <= b and a <= end for a, b in intervals.get(video, [])):
            raise ValueError("duplicate event or overlapping segments")
        seen.add(hit["event"])
        intervals.setdefault(video, []).append((start, end))
        link = f"https://www.youtube.com/watch?v={video}&t={start}s"
        lines.extend([f"## [{hit['event']}]({link})", "",
                      f"Uploaded {hit['published']} / {status} / {hit['army']} / {outcome}", ""])
        if hit["frames"]:
            lines.extend([f"First {hit['held']} deployment {window}. "
                          "Times are elapsed on the live game clock, rounded to the displayed second.", "",
                          "| Video | Elapsed | Damage | Still held |", "|---|---:|---:|---:|"])
            for t, left, damage, held in hit["frames"]:
                lines.append(f"| [{t//60}:{t%60:02d}]({link.split('&t=')[0]}&t={t}s) | {180-left}s | {damage}% | {held} |")
            lines.append("")
        lines.extend([hit["note"], ""])
    if not seen:
        lines.extend(["No recent examples.", ""])
    return lines


def comparison(paths):
    docs = [json.loads(p.read_text(encoding="utf8")) for p in paths]
    if not docs:
        return []
    if len({(d["seed"], d["mode"]) for d in docs}) != 1:
        raise ValueError("separate seeds and modes")
    groups = {key: [] for key in NAMES}
    n = len(docs[0]["probes"][0]["battles"])
    for doc in docs:
        keys = [a["army_id"] for a in doc["probes"]]
        if len(keys) != len(groups) or set(keys) != set(groups):
            raise ValueError("incomplete or duplicate probe roster")
        for a in doc["probes"]:
            key = a["army_id"]
            battles = a["battles"]
            if not n or [b["index"] for b in battles] != list(range(n)):
                raise ValueError("unpaired probe results")
            if key in ("rc-charge-root-rider-17-2", "rc-charge-root-rider-17-3", "rc-charge-dragons-17-2"):
                if any(b["deployments"][0]["unit"] != "Royal Champion" for b in battles):
                    raise ValueError("wrong opener")
            groups[key].extend(battles)
    mode = {"war_cwl": "War and CWL", "ranked": "Ranked"}[docs[0]["mode"]]
    lines = [f"## {mode} simulations", "",
             f"{len(docs)} layouts, seed {docs[0]['seed']}, {n} battles per layout and army. "
             "Each group shares one independently scouted plan. These are synthetic max-level adaptations on our layouts. "
             "The launch column measures first Root Rider or Dragon deployment.", "",
             "| Army | Triples | Mean damage | Median launch | Median finish |",
             "|---|---:|---:|---:|---:|"]
    for key, battles in groups.items():
        unit = "Root Rider" if "root-rider" in key else "Dragon"
        launches = [next(s["seconds"] for s in b["deployments"] if s["unit"] == unit) for b in battles]
        if key == "rc-charge-root-rider-17-3" and min(launches) < 50:
            raise ValueError("paced probe launched early")
        triples = sum(b["stars"] == 3 for b in battles)
        lines.append(f"| {NAMES[key]} | {triples}/{len(battles)} | {mean(b['damage'] for b in battles):.1f}% "
                     f"| {median(launches):.1f}s | {median(b['seconds'] for b in battles):.1f}s |")
    ground = groups["rc-charge-root-rider-17-2"]
    recalls = [cast["seconds"] for b in ground for cast in b["casts"] if cast["spell"] == "recall"]
    if recalls:
        lines.extend(["", f"The 12-Valkyrie variant used Recall in {len(recalls)}/{len(ground)} battles "
                      f"at a median {median(recalls):.1f}s. The separate 50s experiment delays the main group. "
                      "It does not reproduce the full hero path or extend the charge."])
    lines.extend(["", f"### {mode} by layout", "",
                  f"Triples conceded out of {n} per army. The total includes all ten probes, including three controls omitted from this table. "
                  "Air armies are overrepresented by design. The totals measure sensitivity to these tests and cannot estimate real defense rates. "
                  "Names match the input files.", "",
                  "| Pick | All probes | 12 Valkyries | 50s hold | Wagon + Totems | Ice Hound Hydra | Slammer + Totems | Wagon + Rage | Slammer + Rage |",
                  "|---|---:|---:|---:|---:|---:|---:|---:|---:|"])
    for path, doc in zip(paths, docs):
        rates = {a["army_id"]: str(sum(b["stars"] == 3 for b in a["battles"])) for a in doc["probes"]}
        cols = [rates[k] for k in list(NAMES)[1:8]]
        total = sum(map(int, rates.values()))
        lines.append(f"| {path.stem.split('-', 1)[-1]} | {total}/{len(groups)*n} | " + " | ".join(cols) + " |")
    lines.append("")
    return lines


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("observations", type=Path)
    parser.add_argument("--as-of", type=date.fromisoformat, default=date.today())
    parser.add_argument("--patch", type=date.fromisoformat, default=PATCH)
    parser.add_argument("--probes", type=Path, nargs="+", default=[])
    parser.add_argument("--out", type=Path, required=True)
    args = parser.parse_args()
    records = json.loads(args.observations.read_text(encoding="utf8"))
    report = observations(records, args.as_of, args.patch)
    modes = {}
    for path in args.probes:
        mode = json.loads(path.read_text(encoding="utf8"))["mode"]
        modes.setdefault(mode, []).append(path)
    for paths in modes.values():
        if len(set(p.resolve() for p in paths)) != len(paths):
            parser.error("duplicate probe file")
        report += comparison(paths)
    args.out.write_text("\n".join(report) + "\n", encoding="utf8")
