"""Resumable PSRO + MAP-Elites Base & Army Co-Evolution Orchestrator.

Runs a closed co-evolution loop using the Rust `clash lab` CLI:
  1. Generate diverse TH17 bases across Procedural, Freeform, and Diagonal families.
  2. Evolve universal TH17 ArmyGenomes alongside frozen TH17/18/19 meta anchors.
  3. Evaluate the full Bases x Armies payoff matrix under visible-only scouting.
  4. Update a MAP-Elites Base Archive (keyed by geometric cell_label) and a
     Diverse Army Archive (keyed by niche_key with anchor-breaker regret bonus)
     using approximate Nash/minimax weights.
  5. Save resumable checkpoints and viewer-ready JSON/JSONL outputs under `local/`.
"""

from __future__ import annotations

import argparse
import json
import math
import subprocess
import sys
import time
from dataclasses import dataclass
from pathlib import Path
from typing import Any


@dataclass(frozen=True)
class ModePreset:
    name: str
    rounds: int
    bases_per_round: int
    armies_per_round: int
    max_anchors: int
    active_base_cap: int
    active_evolved_army_cap: int
    tactical_k: int
    scout_samples: int
    eval_seeds: int
    max_replays: int
    gate: str
    th19_dips: bool


PRESETS: dict[str, ModePreset] = {
    "smoke": ModePreset(
        name="smoke",
        rounds=2,
        bases_per_round=6,
        armies_per_round=4,
        max_anchors=3,
        active_base_cap=6,
        active_evolved_army_cap=4,
        tactical_k=2,
        scout_samples=1,
        eval_seeds=1,
        max_replays=4,
        gate="legal",
        th19_dips=False,
    ),
    "fast": ModePreset(
        name="fast",
        rounds=3,
        bases_per_round=15,
        armies_per_round=8,
        max_anchors=6,
        active_base_cap=15,
        active_evolved_army_cap=8,
        tactical_k=3,
        scout_samples=1,
        eval_seeds=1,
        max_replays=6,
        gate="legal",
        th19_dips=False,
    ),
    "campaign": ModePreset(
        name="campaign",
        rounds=12,
        bases_per_round=36,
        armies_per_round=16,
        max_anchors=10,
        active_base_cap=28,
        active_evolved_army_cap=16,
        tactical_k=4,
        scout_samples=2,
        eval_seeds=2,
        max_replays=10,
        gate="legal",
        th19_dips=True,
    ),
}


def find_clash_bin(explicit: str | None) -> Path:
    if explicit:
        p = Path(explicit)
        if p.is_file():
            return p
        raise FileNotFoundError(f"--clash-bin not found: {p}")
    for candidate in (
        Path("target/release/clash.exe"),
        Path("target/release/clash"),
        Path("target/debug/clash.exe"),
        Path("target/debug/clash"),
    ):
        if candidate.is_file():
            return candidate
    raise FileNotFoundError(
        "clash binary not found; build first with `cargo build --release --offline -p clash-cli`"
    )


def run_cmd(cmd: list[str]) -> str:
    proc = subprocess.run(cmd, capture_output=True, text=True, check=False)
    if proc.returncode != 0:
        raise RuntimeError(
            f"Command failed ({proc.returncode}): {' '.join(cmd)}\n"
            f"STDOUT:\n{proc.stdout}\nSTDERR:\n{proc.stderr}"
        )
    return proc.stdout.strip()


def read_jsonl(path: Path) -> list[dict[str, Any]]:
    rows: list[dict[str, Any]] = []
    with path.open("r", encoding="utf-8") as f:
        for line in f:
            line = line.strip()
            if line:
                rows.append(json.loads(line))
    return rows


def write_jsonl(path: Path, rows: list[dict[str, Any]]) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    with path.open("w", encoding="utf-8", newline="\n") as f:
        for row in rows:
            f.write(json.dumps(row, separators=(",", ":")) + "\n")


def solve_zero_sum_nash(
    payoff_attacker: list[list[float]], iters: int = 1600
) -> tuple[list[float], list[float]]:
    """Approximate Nash mixed strategies for a zero-sum Bases x Armies matrix.

    `payoff_attacker[b][a]` is the attacker's payoff (higher = better for army `a`,
    worse for base `b`). Uses Hedge multiplicative-weights updates with per-player
    optimal learning rates and tail-half iterate averaging for tight convergence.
    """
    n_bases = len(payoff_attacker)
    if n_bases == 0:
        return ([], [])
    n_armies = len(payoff_attacker[0])
    if n_armies == 0:
        return ([1.0 / n_bases] * n_bases, [])

    flat = [v for row in payoff_attacker for v in row]
    lo, hi = min(flat), max(flat)
    span = max(hi - lo, 1e-6)
    norm = [[(v - lo) / span for v in row] for row in payoff_attacker]

    w_b = [1.0 / n_bases] * n_bases
    w_a = [1.0 / n_armies] * n_armies
    avg_b = [0.0] * n_bases
    avg_a = [0.0] * n_armies
    eta_b = math.sqrt(2.0 * math.log(max(n_bases, 2)) / max(iters, 1)) * 2.5
    eta_a = math.sqrt(2.0 * math.log(max(n_armies, 2)) / max(iters, 1)) * 2.5
    warmup = iters // 2
    samples = 0

    for step in range(iters):
        exp_b = [
            sum(norm[b][a] * w_a[a] for a in range(n_armies)) for b in range(n_bases)
        ]
        exp_a = [
            sum(norm[b][a] * w_b[b] for b in range(n_bases)) for a in range(n_armies)
        ]

        b_logits = [-eta_b * v for v in exp_b]
        b_max = max(b_logits)
        w_b = [w_b[i] * math.exp(b_logits[i] - b_max) for i in range(n_bases)]
        sb = sum(w_b) or 1.0
        w_b = [x / sb for x in w_b]

        a_logits = [eta_a * v for v in exp_a]
        a_max = max(a_logits)
        w_a = [w_a[j] * math.exp(a_logits[j] - a_max) for j in range(n_armies)]
        sa = sum(w_a) or 1.0
        w_a = [x / sa for x in w_a]

        if step >= warmup:
            samples += 1
            for i in range(n_bases):
                avg_b[i] += w_b[i]
            for j in range(n_armies):
                avg_a[j] += w_a[j]

    inv = 1.0 / max(samples, 1)
    return ([x * inv for x in avg_b], [x * inv for x in avg_a])


def regularize_nash_weights(weights: list[float], max_share: float = 0.40, floor_mix: float = 0.18) -> list[float]:
    """Prevent single-strategy Nash collapse when one anchor dominates all bases.

    Blends in a small uniform floor and iteratively caps any single strategy weight
    at `max_share` (when `len(weights) >= 4`) so the top 3-5 hard counters always
    exert simultaneous evolutionary pressure.
    """
    n = len(weights)
    if n == 0:
        return []
    if n < 4:
        s = sum(weights) or 1.0
        return [w / s for w in weights]
    u = 1.0 / n
    w = [(1.0 - floor_mix) * x + floor_mix * u for x in weights]
    cap = max(max_share, u)
    for _ in range(8):
        excess = 0.0
        uncapped = []
        for i, val in enumerate(w):
            if val > cap:
                excess += val - cap
                w[i] = cap
            else:
                uncapped.append(i)
        if excess <= 1e-9 or not uncapped:
            break
        u_sum = sum(w[i] for i in uncapped)
        if u_sum <= 1e-12:
            share = excess / len(uncapped)
            for i in uncapped:
                w[i] += share
        else:
            for i in uncapped:
                w[i] += excess * (w[i] / u_sum)
    total = sum(w) or 1.0
    return [x / total for x in w]


def compute_nash_defense_scores(matrix_report: dict[str, Any]) -> tuple[list[float], list[float], list[float], list[float]]:
    """Compute regularized Nash-weighted defense & offense scores from a Rust PayoffMatrixReport."""
    cells = matrix_report.get("cells", [])
    bases = matrix_report.get("bases", [])
    armies = matrix_report.get("armies", [])
    n_b, n_a = len(bases), len(armies)
    if n_b == 0 or n_a == 0:
        return ([], [], [], [])

    payoff = [
        [float(cells[b][a]["stars"]) + 0.01 * float(cells[b][a]["destruction"]) for a in range(n_a)]
        for b in range(n_b)
    ]
    raw_wb, raw_wa = solve_zero_sum_nash(payoff)
    w_b = regularize_nash_weights(raw_wb, max_share=0.40, floor_mix=0.15)
    w_a = regularize_nash_weights(raw_wa, max_share=0.35, floor_mix=0.20)

    # Blend raw defense_score with Nash-weighted expected hold so PSRO prioritizes unbreakable bases.
    base_scores: list[float] = []
    for b in range(n_b):
        nash_stars = sum(w_a[a] * float(cells[b][a]["stars"]) for a in range(n_a))
        nash_dest = sum(w_a[a] * float(cells[b][a]["destruction"]) for a in range(n_a))
        nash_def = max(0.0, min(100.0, 100.0 - 22.0 * nash_stars - 0.34 * nash_dest))
        raw_def = float(bases[b]["defense_score"])
        base_scores.append(round(0.55 * raw_def + 0.45 * nash_def, 3))

    # Blend raw offense_score (which includes anchor-breaker bonus) with Nash-weighted base performance.
    army_scores: list[float] = []
    for a in range(n_a):
        nash_stars = sum(w_b[b] * float(cells[b][a]["stars"]) for b in range(n_b))
        nash_dest = sum(w_b[b] * float(cells[b][a]["destruction"]) for b in range(n_b))
        nash_off = 25.0 * nash_stars + 0.15 * nash_dest
        raw_off = float(armies[a]["offense_score"])
        army_scores.append(round(0.60 * raw_off + 0.40 * nash_off, 3))

    return (base_scores, army_scores, w_b, w_a)


def update_map_elites_bases(
    archive: dict[str, dict[str, Any]],
    evaluated_bases: list[dict[str, Any]],
    matrix_report: dict[str, Any],
    nash_base_scores: list[float],
    round_idx: int,
) -> int:
    """Refresh re-evaluated incumbents, then insert or replace MAP-Elites cells."""
    by_id = {b["id"]: b for b in evaluated_bases}
    summaries = matrix_report.get("bases", [])

    # Pass 1: Unconditionally refresh incumbents that were re-evaluated in this round
    # so weak early-round elites never retain stale high-water marks against stronger pools.
    eval_by_id: dict[str, tuple[float, dict[str, Any]]] = {}
    for idx, summary in enumerate(summaries):
        score = float(nash_base_scores[idx]) if idx < len(nash_base_scores) else float(summary["defense_score"])
        eval_by_id[summary["id"]] = (score, summary)
    for cell, entry in list(archive.items()):
        eid = entry.get("id")
        if eid in eval_by_id:
            new_score, new_summary = eval_by_id[eid]
            entry["psro_score"] = new_score
            entry["metrics"] = new_summary
            if new_summary.get("cell_label"):
                entry.setdefault("descriptor", {})["cell_label"] = new_summary["cell_label"]

    # Pass 2: Insert new cells or replace incumbents when a challenger scores strictly higher.
    improved = 0
    for idx, summary in enumerate(summaries):
        bid = summary["id"]
        rec = by_id.get(bid)
        if rec is None:
            continue
        cell = str(summary.get("cell_label") or rec.get("descriptor", {}).get("cell_label") or "unknown")
        score = float(nash_base_scores[idx]) if idx < len(nash_base_scores) else float(summary["defense_score"])
        prev = archive.get(cell)
        if prev is None or (prev.get("id") != bid and score > float(prev.get("psro_score", -1.0))):
            entry = dict(rec)
            entry["psro_score"] = score
            entry["round_found"] = round_idx
            entry["metrics"] = summary
            entry.setdefault("descriptor", {})["cell_label"] = cell
            archive[cell] = entry
            improved += 1
    return improved


def update_diverse_armies(
    archive: dict[str, dict[str, Any]],
    evaluated_armies: list[dict[str, Any]],
    matrix_report: dict[str, Any],
    nash_army_scores: list[float],
    round_idx: int,
    anchors: list[dict[str, Any]] | None = None,
) -> int:
    """Refresh re-evaluated incumbents + frozen anchors, then update evolved army niches."""
    by_id = {a["id"]: a for a in evaluated_armies}
    summaries = matrix_report.get("armies", [])
    eval_by_id: dict[str, tuple[float, dict[str, Any]]] = {}
    for idx, summary in enumerate(summaries):
        score = float(nash_army_scores[idx]) if idx < len(nash_army_scores) else float(summary["offense_score"])
        eval_by_id[summary["id"]] = (score, summary)

    # Refresh frozen meta anchors so viewer cards show live stars/destruction/offense stats.
    if anchors is not None:
        for anc in anchors:
            aid = anc.get("id")
            if aid in eval_by_id:
                anc_score, anc_summary = eval_by_id[aid]
                anc["psro_score"] = anc_score
                anc["metrics"] = anc_summary

    # Pass 1: Unconditionally refresh incumbents present in this round's matrix.
    for entry in archive.values():
        eid = entry.get("id")
        if eid in eval_by_id:
            new_score, new_summary = eval_by_id[eid]
            entry["psro_score"] = new_score
            entry["metrics"] = new_summary

    # Pass 2: Insert new niches or replace incumbents beaten in the current round.
    improved = 0
    for idx, summary in enumerate(summaries):
        if summary.get("is_anchor", False):
            continue
        aid = summary["id"]
        rec = by_id.get(aid)
        if rec is None:
            continue
        niche = str(summary.get("niche_key") or rec.get("niche_key") or "unknown")
        score = float(nash_army_scores[idx]) if idx < len(nash_army_scores) else float(summary["offense_score"])
        prev = archive.get(niche)
        if prev is None or (prev.get("id") != aid and score > float(prev.get("psro_score", -1.0))):
            entry = dict(rec)
            entry["psro_score"] = score
            entry["round_found"] = round_idx
            entry["metrics"] = summary
            archive[niche] = entry
            improved += 1
    return improved


def select_active_bases(
    archive: dict[str, dict[str, Any]],
    fresh_candidates: list[dict[str, Any]],
    cap: int,
) -> list[dict[str, Any]]:
    """Combine top MAP-Elites elites + fresh candidates up to `cap`, deduplicated by id."""
    elites = sorted(archive.values(), key=lambda r: float(r.get("psro_score", 0.0)), reverse=True)
    n_elites = min(len(elites), max(cap // 2, 1)) if fresh_candidates else min(len(elites), cap)
    chosen: list[dict[str, Any]] = []
    seen: set[str] = set()
    for row in elites[:n_elites] + fresh_candidates:
        rid = str(row["id"])
        if rid not in seen:
            seen.add(rid)
            chosen.append(row)
        if len(chosen) >= cap:
            break
    return chosen


def select_active_armies(
    anchors: list[dict[str, Any]],
    archive: dict[str, dict[str, Any]],
    fresh_evolved: list[dict[str, Any]],
    evolved_cap: int,
) -> list[dict[str, Any]]:
    """Keep all frozen meta anchors + top niche evolved elites + fresh evolved offspring."""
    elites = sorted(archive.values(), key=lambda r: float(r.get("psro_score", 0.0)), reverse=True)
    n_elites = min(len(elites), max(evolved_cap // 2, 1)) if fresh_evolved else min(len(elites), evolved_cap)
    chosen: list[dict[str, Any]] = []
    seen: set[str] = set()
    for row in anchors:
        rid = str(row["id"])
        if rid not in seen:
            seen.add(rid)
            chosen.append(row)
    evo_count = 0
    for row in elites[:n_elites] + fresh_evolved:
        if row.get("is_anchor", False):
            continue
        rid = str(row["id"])
        if rid not in seen:
            seen.add(rid)
            chosen.append(row)
            evo_count += 1
        if evo_count >= evolved_cap:
            break
    return chosen


def load_anchor_base_record(path: Path) -> dict[str, Any] | None:
    if not path.is_file():
        return None
    layout = json.loads(path.read_text(encoding="utf-8"))
    # Omit synthetic descriptor.cell_label so Rust `clash lab matrix` computes its real
    # MAP-Elites cell from geometry (`BaseDescriptor::compute`).
    return {
        "id": "anchor-target17",
        "family": "anchor",
        "layout_hash": "anchor-target17",
        "layout": layout,
    }


def prescreen_candidates(
    candidates: list[dict[str, Any]],
    target_count: int,
    archive: dict[str, dict[str, Any]],
) -> list[dict[str, Any]]:
    """Prioritize unseen MAP-Elites cells, then rank by structural hygiene score.

    Never replaces real Rust simulation scores; only trims oversampled candidate batches.
    """
    if len(candidates) <= target_count:
        return candidates
    unseen = [c for c in candidates if str(c.get("descriptor", {}).get("cell_label", "")) not in archive]
    seen = [c for c in candidates if str(c.get("descriptor", {}).get("cell_label", "")) in archive]
    unseen.sort(key=lambda c: float(c.get("audit", {}).get("hygiene_score", 0.0)), reverse=True)
    seen.sort(key=lambda c: float(c.get("audit", {}).get("hygiene_score", 0.0)), reverse=True)
    return (unseen + seen)[:target_count]


def save_checkpoint(
    out_dir: Path,
    state: dict[str, Any],
    base_archive: dict[str, dict[str, Any]],
    army_archive: dict[str, dict[str, Any]],
    anchors: list[dict[str, Any]],
    history: list[dict[str, Any]],
) -> None:
    out_dir.mkdir(parents=True, exist_ok=True)
    ckpt = {
        "version": 1,
        "state": state,
        "base_archive": base_archive,
        "army_archive": army_archive,
        "anchors": anchors,
        "history": history,
    }
    ckpt_tmp = out_dir / "checkpoint.json.tmp"
    ckpt_tmp.write_text(json.dumps(ckpt, indent=2), encoding="utf-8")
    ckpt_tmp.replace(out_dir / "checkpoint.json")
    (out_dir / "history.json").write_text(json.dumps(history, indent=2), encoding="utf-8")

    sorted_bases = sorted(base_archive.values(), key=lambda r: float(r.get("psro_score", 0.0)), reverse=True)
    write_jsonl(out_dir / "bases_archive.jsonl", sorted_bases)

    sorted_armies = anchors + sorted(
        army_archive.values(), key=lambda r: float(r.get("psro_score", 0.0)), reverse=True
    )
    write_jsonl(out_dir / "armies_archive.jsonl", sorted_armies)


def load_checkpoint(out_dir: Path) -> dict[str, Any] | None:
    p = out_dir / "checkpoint.json"
    if not p.is_file():
        return None
    return json.loads(p.read_text(encoding="utf-8"))


def run_coevolution(args: argparse.Namespace) -> Path:
    out_dir = Path(args.out)
    out_dir.mkdir(parents=True, exist_ok=True)
    clash = find_clash_bin(args.clash_bin)

    base_archive: dict[str, dict[str, Any]] = {}
    army_archive: dict[str, dict[str, Any]] = {}
    anchors: list[dict[str, Any]] = []
    history: list[dict[str, Any]] = []
    start_round = 0
    mode_name = args.mode
    base_seed = args.seed

    if args.resume:
        ckpt = load_checkpoint(out_dir)
        if ckpt is not None:
            saved_state = ckpt.get("state", {})
            if args.mode is None and saved_state.get("mode") in PRESETS:
                mode_name = str(saved_state["mode"])
            if args.seed is None and saved_state.get("seed") is not None:
                base_seed = int(saved_state["seed"])
            base_archive = ckpt.get("base_archive", {})
            army_archive = ckpt.get("army_archive", {})
            anchors = ckpt.get("anchors", [])
            history = ckpt.get("history", [])
            start_round = int(saved_state.get("completed_rounds", 0))

    mode_name = mode_name or "fast"
    base_seed = 20261215 if base_seed is None else base_seed
    preset = PRESETS[mode_name]
    rounds = args.rounds if args.rounds is not None else preset.rounds
    if args.resume and start_round > 0:
        print(
            f"Resuming {out_dir} (mode={mode_name}, seed={base_seed}) from round {start_round}/{rounds} "
            f"({len(base_archive)} base cells, {len(army_archive)} army niches)"
        )

    anchor_base = load_anchor_base_record(Path("data/generated/target17.json"))
    prev_air_crisis = True
    prev_ground_crisis = False

    for r in range(start_round, rounds):
        t0 = time.perf_counter()
        rdir = out_dir / f"round_{r:02d}"
        rdir.mkdir(parents=True, exist_ok=True)
        rseed = base_seed + r * 1009

        # 1. Generate + surgically mutate candidate bases across all 3 families.
        # Round 0: 100% fresh exploration + pinned anchor-target17.
        # Rounds >= 1: 60% surgical mutations of top MAP-Elites parents + 40% fresh exploration!
        cand_bases_dir = rdir / "cand_bases"
        fresh_bases: list[dict[str, Any]] = []
        if r > 0 and base_archive:
            mut_count = max(int(round(preset.bases_per_round * 0.60)), 2)
            gen_count = max(preset.bases_per_round - mut_count, 2) * (2 if args.oversample else 1)
            parents_bases_path = rdir / "parent_bases.jsonl"
            top_base_parents = sorted(
                base_archive.values(),
                key=lambda x: float(x.get("psro_score", 0.0)),
                reverse=True,
            )[: max(preset.active_base_cap // 2, 6)]
            write_jsonl(parents_bases_path, top_base_parents)
            mut_dir = rdir / "mut_bases"
            mut_cmd = [
                str(clash),
                "lab",
                "mutate-bases",
                "--parents",
                str(parents_bases_path),
                "--count",
                str(mut_count),
                "--gate",
                preset.gate,
                "--seed",
                str(rseed + 13),
                "--out",
                str(mut_dir),
                "--threads",
                str(args.threads),
            ]
            if prev_air_crisis:
                mut_cmd.append("--air-crisis")
            if prev_ground_crisis:
                mut_cmd.append("--ground-crisis")
            run_cmd(mut_cmd)
            fresh_bases.extend(read_jsonl(mut_dir / "bases.jsonl"))
        else:
            gen_count = preset.bases_per_round * (2 if args.oversample else 1)

        run_cmd(
            [
                str(clash),
                "lab",
                "generate-bases",
                "--family",
                "all",
                "--count",
                str(gen_count),
                "--gate",
                preset.gate,
                "--seed",
                str(rseed),
                "--out",
                str(cand_bases_dir),
                "--threads",
                str(args.threads),
            ]
        )
        fresh_bases.extend(read_jsonl(cand_bases_dir / "bases.jsonl"))
        if r == 0 and anchor_base is not None:
            # Keep anchor-target17 pinned outside prescreen truncation so it is always benchmarked.
            fresh_bases = [anchor_base] + prescreen_candidates(
                fresh_bases, max(preset.bases_per_round - 1, 1), base_archive
            )
        else:
            fresh_bases = prescreen_candidates(
                fresh_bases, preset.bases_per_round, base_archive
            )

        # 2. Sample or evolve universal ArmyGenomes (+ frozen anchors on round 0).
        # On rounds >= 1, seed parents with top evolved elites PLUS top meta anchors so
        # crossover/mutation can push past meta archetypes instead of reinventing basics.
        cand_armies_path = rdir / "cand_armies.jsonl"
        evo_cmd = [
            str(clash),
            "lab",
            "evolve-armies",
            "--count",
            str(preset.armies_per_round),
            "--seed",
            str(rseed + 37),
            "--out",
            str(cand_armies_path),
        ]
        if not anchors:
            evo_cmd.extend(["--anchors", "--max-anchors", str(preset.max_anchors)])
            if preset.th19_dips:
                evo_cmd.append("--th19-dips")
        if army_archive or anchors:
            parents_path = rdir / "parent_armies.jsonl"
            top_evo_parents = sorted(
                army_archive.values(),
                key=lambda x: float(x.get("psro_score", 0.0)),
                reverse=True,
            )[: max(preset.armies_per_round, 6)]
            top_anchor_parents = sorted(
                [a for a in anchors if int(a.get("genome", {}).get("th", 17)) == 17],
                key=lambda x: float(x.get("psro_score", 0.0)),
                reverse=True,
            )[:3]
            combined_parents = top_evo_parents + top_anchor_parents
            if combined_parents:
                write_jsonl(parents_path, combined_parents)
                evo_cmd.extend(["--parents", str(parents_path)])
        run_cmd(evo_cmd)
        cand_armies = read_jsonl(cand_armies_path)
        if not anchors:
            anchors = [a for a in cand_armies if a.get("is_anchor", False)]
        fresh_evolved = [a for a in cand_armies if not a.get("is_anchor", False)]

        # 3. Assemble active pools & evaluate full Bases x Armies payoff matrix.
        active_bases = select_active_bases(base_archive, fresh_bases, preset.active_base_cap)
        active_armies = select_active_armies(
            anchors, army_archive, fresh_evolved, preset.active_evolved_army_cap
        )
        active_bases_path = rdir / "active_bases.jsonl"
        active_armies_path = rdir / "active_armies.jsonl"
        write_jsonl(active_bases_path, active_bases)
        write_jsonl(active_armies_path, active_armies)

        matrix_path = rdir / "matrix.json"
        replays_path = rdir / "replays.json"
        heatmaps_path = rdir / "heatmaps.f32"
        run_cmd(
            [
                str(clash),
                "lab",
                "matrix",
                "--bases",
                str(active_bases_path),
                "--armies",
                str(active_armies_path),
                "--out",
                str(matrix_path),
                "--replays-out",
                str(replays_path),
                "--heatmaps-out",
                str(heatmaps_path),
                "--tactical-k",
                str(preset.tactical_k),
                "--scout-samples",
                str(preset.scout_samples),
                "--eval-seeds",
                str(preset.eval_seeds),
                "--max-replays",
                str(preset.max_replays),
                "--seed",
                str(rseed + 91),
                "--threads",
                str(args.threads),
            ]
        )
        matrix_report = json.loads(matrix_path.read_text(encoding="utf-8"))

        # 4. Nash/PSRO weighting + MAP-Elites & Diverse Army archive updates.
        nash_b, nash_a, w_b, w_a = compute_nash_defense_scores(matrix_report)
        matrix_report["nash_base_weights"] = [round(x, 4) for x in w_b]
        matrix_report["nash_army_weights"] = [round(x, 4) for x in w_a]
        matrix_report["nash_base_scores"] = nash_b
        matrix_report["nash_army_scores"] = nash_a
        (out_dir / "payoff_matrix.json").write_text(
            json.dumps(matrix_report, indent=2), encoding="utf-8"
        )
        if replays_path.is_file():
            (out_dir / "replays.json").write_text(
                replays_path.read_text(encoding="utf-8"), encoding="utf-8"
            )

        base_imps = update_map_elites_bases(base_archive, active_bases, matrix_report, nash_b, r)
        army_imps = update_diverse_armies(
            army_archive, active_armies, matrix_report, nash_a, r, anchors=anchors
        )
        # Update next-round surgical crisis flags from the strongest active air vs ground armies.
        air_stars = [
            float(a["mean_stars"])
            for a in matrix_report.get("armies", [])
            if str(a.get("niche_key", "")).startswith("air|")
        ]
        ground_stars = [
            float(a["mean_stars"])
            for a in matrix_report.get("armies", [])
            if str(a.get("niche_key", "")).startswith("ground|")
        ]
        prev_air_crisis = bool(air_stars) and max(air_stars) >= 2.25
        prev_ground_crisis = bool(ground_stars) and max(ground_stars) >= 2.15

        fam_counts: dict[str, int] = {}
        for entry in base_archive.values():
            fam = str(entry.get("family", "unknown"))
            fam_counts[fam] = fam_counts.get(fam, 0) + 1

        best_base = max(base_archive.values(), key=lambda x: float(x.get("psro_score", 0.0)))
        best_evo = (
            max(army_archive.values(), key=lambda x: float(x.get("psro_score", 0.0)))
            if army_archive
            else None
        )
        elapsed = round(time.perf_counter() - t0, 2)
        round_stat = {
            "round": r,
            "elapsed_s": elapsed,
            "base_cells": len(base_archive),
            "base_improvements": base_imps,
            "army_niches": len(army_archive),
            "army_improvements": army_imps,
            "family_counts": fam_counts,
            "best_base_id": best_base["id"],
            "best_base_family": best_base.get("family", "unknown"),
            "best_base_score": best_base.get("psro_score", 0.0),
            "best_base_mean_stars": best_base.get("metrics", {}).get("mean_stars", 0.0),
            "best_evolved_army_id": best_evo["id"] if best_evo else None,
            "best_evolved_army_score": best_evo.get("psro_score", 0.0) if best_evo else 0.0,
            "best_anchor_breaker": max(
                (float(x.get("metrics", {}).get("anchor_breaker_bonus", 0.0)) for x in army_archive.values()),
                default=0.0,
            ),
        }
        history.append(round_stat)
        save_checkpoint(
            out_dir,
            {"mode": mode_name, "seed": base_seed, "completed_rounds": r + 1},
            base_archive,
            army_archive,
            anchors,
            history,
        )
        print(
            f"[Round {r + 1}/{rounds}] {elapsed:.1f}s | "
            f"cells={len(base_archive)} (+{base_imps}) | niches={len(army_archive)} (+{army_imps}) | "
            f"top base={round_stat['best_base_id']} ({round_stat['best_base_score']:.1f}, "
            f"{round_stat['best_base_mean_stars']:.2f}*) | "
            f"top breaker=+{round_stat['best_anchor_breaker']:.2f}"
        )
        viewer_script = Path("scripts/lab_viewer.py")
        if not args.no_viewer and viewer_script.is_file():
            run_cmd([sys.executable, str(viewer_script), str(out_dir)])

    if not args.no_viewer and (out_dir / "lab.html").is_file():
        print(f"Lab Viewer ready -> {out_dir / 'lab.html'}")

    return out_dir


def parse_args(argv: list[str] | None = None) -> argparse.Namespace:
    ap = argparse.ArgumentParser(
        description="Clash Lab PSRO + MAP-Elites Base & Army Co-Evolution"
    )
    ap.add_argument(
        "--mode",
        choices=sorted(PRESETS.keys()),
        default=None,
        help="Execution preset: smoke (CI), fast (~5-min lab), campaign (overnight). Defaults to checkpoint mode on --resume or 'fast'.",
    )
    ap.add_argument("--rounds", type=int, default=None, help="Override round count")
    ap.add_argument(
        "--seed",
        type=int,
        default=None,
        help="Base deterministic seed (defaults to checkpoint seed on --resume or 20261215)",
    )
    ap.add_argument("--threads", type=int, default=14, help="Rust rayon worker threads")
    ap.add_argument("--out", default="local/fast-lab", help="Output run directory (ignored local/)")
    ap.add_argument("--clash-bin", default=None, help="Explicit path to clash binary")
    ap.add_argument("--resume", action="store_true", help="Resume from out/checkpoint.json")
    ap.add_argument(
        "--oversample",
        "--gpu-guide",
        dest="oversample",
        action="store_true",
        help="Oversample 2x candidate bases and pre-screen by unseen MAP-Elites cells + hygiene",
    )
    ap.add_argument("--no-viewer", action="store_true", help="Skip generating lab.html at end")
    return ap.parse_args(argv)


def main(argv: list[str] | None = None) -> None:
    args = parse_args(argv)
    run_coevolution(args)


if __name__ == "__main__":
    main()
