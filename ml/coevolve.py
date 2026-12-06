"""Clash-Lab v3 RTX 4090 Competitive Co-Evolution & MAP-Elites TH17 War/CWL Designer.

Combines:
  1. Constructive Rust TH17 Base Architect (`clash th17 generate|mutate`):
     Generates 100% hygiene-passing 325-wall 0-hole bases across 5 distinct competitive
     styles (Asymmetric Diamond, Double-Island Channel, Teaser Pro Box, Offset C-Labyrinth,
     Anti-Dip Fortress) with 0 2x2 blobs, 0 1-tile alleys, 3-5 interior tanking storages,
     Queen standoff discipline, and wall-aware non-clumped traps!
  2. RTX 4090 Multi-Army UNet Critic (`Th17DefenseCriticNet`) + Visible-Only 24h-Scout
     Neural Attacker Policy (`VisibleScoutAttackerNet`):
     - Critic predicts per-army 3-star rates, War/CWL minimax score, uncertainty (UCB),
       AND 4x44x44 spatial failure/traffic heatmaps!
     - Neural Attacker sees ONLY visible channels (0..32) and proposes adversarial entry
       angles & tempos to continuously challenge evolving bases!
  3. 16-Core Exact Rust 24h-Scout Red-Team Battles (`clash th17 batch-eval`):
     Evaluates BOTH TH17 War meta AND TH18/TH19 CWL Dips with true War minimax scoring
     and hidden-trap deception ambush measurement!
  4. Persistent Replay Buffer & MAP-Elites CWL Pack Export:
     Resumes seamlessly across multi-hour / multi-day training runs and exports a complete
     5-style CWL War Pack with interactive HTML5 dossiers & clickable battle replays!

Usage:
  .venv\\Scripts\\python.exe -u ml\\coevolve.py --preset smoke --out local\\v3-th17-smoke
  .venv\\Scripts\\python.exe -u ml\\coevolve.py --preset standard --out local\\v3-th17-run
  .venv\\Scripts\\python.exe -u ml\\coevolve.py --rounds 25 --mut-pool 1200 --eval-per-round 20 --out local\\v3-th17-deep
"""

from __future__ import annotations

import argparse
import json
import subprocess
import time
from pathlib import Path

import numpy as np
import torch

from models import (
    FULL_CHANNELS,
    HEATMAP_CHANNELS,
    SCALAR_DIM,
    SIDE,
    SUMMARY_DIM,
    CriticEnsemble,
    load_f32_bin,
    propose_neural_attacks,
    train_visible_attacker,
)


def find_clash_bin(explicit: str | None) -> Path:
    if explicit:
        p = Path(explicit)
        if p.is_file():
            return p
        raise FileNotFoundError(f"--clash-bin not found: {p}")
    for c in [
        Path("target/release/clash.exe"),
        Path("target/release/clash"),
        Path("target-ws/release/clash.exe"),
    ]:
        if c.is_file():
            return c
    raise FileNotFoundError("Build release binary first: `cargo build --release -p clash-cli`")


def run_cmd(cmd: list[str]) -> str:
    proc = subprocess.run(cmd, capture_output=True, text=True, check=False)
    if proc.returncode != 0:
        raise RuntimeError(
            f"Command failed ({proc.returncode}): {' '.join(cmd)}\nSTDOUT:\n{proc.stdout}\nSTDERR:\n{proc.stderr}"
        )
    return proc.stdout.strip()


def read_jsonl(path: Path) -> list[dict]:
    rows = []
    with path.open("r", encoding="utf-8") as f:
        for line in f:
            line = line.strip()
            if line:
                rows.append(json.loads(line))
    return rows


def write_jsonl(path: Path, rows: list[dict]) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    with path.open("w", encoding="utf-8", newline="\n") as f:
        for r in rows:
            f.write(json.dumps(r, separators=(",", ":")) + "\n")


def extract_targets(score_rows: list[dict], army_ids: list[str]) -> tuple[np.ndarray, np.ndarray, np.ndarray]:
    n = len(score_rows)
    a = len(army_ids)
    y_sum = np.zeros((n, SUMMARY_DIM), dtype=np.float32)
    y_army = np.zeros((n, a), dtype=np.float32)
    y_ang = np.zeros((n, a), dtype=np.float32)
    id_to_idx = {aid: i for i, aid in enumerate(army_ids)}

    for i, r in enumerate(score_rows):
        y_sum[i, 0] = float(r["composite_score"]) / 300.0
        y_sum[i, 1] = float(r["th17_worst_3star"])
        y_sum[i, 2] = float(r["th17_top3_3star"])
        y_sum[i, 3] = float(r["th17_mean_3star"])
        y_sum[i, 4] = float(r["dip_mean_3star"])
        y_sum[i, 5] = float(r["dip_avg_stars"]) / 3.0
        for row in r.get("per_army", []):
            idx = id_to_idx.get(row["army_id"])
            if idx is not None:
                y_army[i, idx] = float(row["three_star_rate"])
                y_ang[i, idx] = float(row.get("chosen_angle", 0.0))
    return y_sum, y_army, y_ang


def select_diverse_ucb(
    mean_sum: np.ndarray,
    std_comp: np.ndarray,
    cands: list[dict],
    k: int,
    beta: float = 0.35,
    seen_hashes: set[str] | None = None,
) -> list[int]:
    """Select top-k novel candidates by UCB while guaranteeing coverage across all 5 TH17 styles."""
    acq = mean_sum[:, 0] + beta * std_comp
    order = np.argsort(-acq)
    chosen: list[int] = []
    chosen_set: set[int] = set()
    used_hashes: set[str] = set(seen_hashes) if seen_hashes else set()

    def is_novel(idx: int) -> bool:
        lh = cands[idx].get("layout_hash")
        return not (lh and lh in used_hashes)

    def pick(idx: int) -> None:
        chosen.append(idx)
        chosen_set.add(idx)
        lh = cands[idx].get("layout_hash")
        if lh:
            used_hashes.add(lh)

    # Reserve at least 1 elite per architectural style (MAP-Elites diversity!)
    style_best: dict[str, int] = {}
    for idx_np in order:
        idx = int(idx_np)
        if not is_novel(idx):
            continue
        st = cands[idx].get("style", "unknown")
        if st not in style_best:
            style_best[st] = idx
    for idx in sorted(style_best.values(), key=lambda i: -acq[i]):
        if len(chosen) < k and is_novel(idx):
            pick(idx)

    for idx_np in order:
        idx = int(idx_np)
        if idx not in chosen_set and is_novel(idx):
            pick(idx)
            if len(chosen) >= k:
                break
    return chosen[:k]


def main() -> None:
    ap = argparse.ArgumentParser(description="Clash-Lab v3 RTX 4090 TH17 War/CWL Co-Evolution Designer")
    ap.add_argument("--preset", choices=["smoke", "standard", "deep"], default=None)
    ap.add_argument("--rounds", type=int, default=4)
    ap.add_argument("--init-pool", type=int, default=60)
    ap.add_argument("--init-eval", type=int, default=15)
    ap.add_argument("--mut-pool", type=int, default=200)
    ap.add_argument("--eval-per-round", type=int, default=10)
    ap.add_argument("--confirm-top", type=int, default=5)
    ap.add_argument("--epochs", type=int, default=50)
    ap.add_argument("--threads", type=int, default=14)
    ap.add_argument("--seed", type=int, default=20261205)
    ap.add_argument("--th19-dips", action="store_true", default=True)
    ap.add_argument("--no-crafting", action="store_true", default=False)
    ap.add_argument("--no-eq-tower", action="store_true", default=False)
    ap.add_argument("--resume", action="store_true", default=False, help="Resume & append to an existing --out campaign replay buffer")
    ap.add_argument("--clash-bin", default=None)
    ap.add_argument("--out", default="local/v3-th17-campaign")
    args = ap.parse_args()

    if args.preset == "smoke":
        args.rounds = 2
        args.init_pool = 30
        args.init_eval = 10
        args.mut_pool = 60
        args.eval_per_round = 8
        args.confirm_top = 3
        args.epochs = 35
    elif args.preset == "standard":
        args.rounds = 6
        args.init_pool = 120
        args.init_eval = 25
        args.mut_pool = 400
        args.eval_per_round = 15
        args.confirm_top = 5
        args.epochs = 55
    elif args.preset == "deep":
        args.rounds = 20
        args.init_pool = 250
        args.init_eval = 40
        args.mut_pool = 1000
        args.eval_per_round = 20
        args.confirm_top = 5
        args.epochs = 70

    t0 = time.time()
    clash_bin = find_clash_bin(args.clash_bin)
    out_dir = Path(args.out)
    work_dir = out_dir / "work"
    work_dir.mkdir(parents=True, exist_ok=True)
    replay_path = out_dir / "replay_buffer.npz"
    archive_path = out_dir / "archive.jsonl"

    device = torch.device("cuda" if torch.cuda.is_available() else "cpu")
    gpu_name = torch.cuda.get_device_name(0) if device.type == "cuda" else "CPU"
    print(
        f"[v3-CoEv] Device: {gpu_name} | Rounds: {args.rounds} | Resume={args.resume} | "
        f"Init: {args.init_pool}->{args.init_eval} | Mut: {args.mut_pool}->{args.eval_per_round} | "
        f"TH19-dips={args.th19_dips} | Threads={args.threads}"
    )

    # Persistent archive of all evaluated bases (for MAP-Elites & replay buffer)
    archive_rows: list[dict] = []  # merged candidate + score dicts
    seen_layout_hashes: set[str] = set()
    buf_x: list[np.ndarray] = []
    buf_s: list[np.ndarray] = []
    buf_ys: list[np.ndarray] = []
    buf_ya: list[np.ndarray] = []
    buf_yang: list[np.ndarray] = []
    buf_yh: list[np.ndarray] = []
    army_ids: list[str] = []
    history: list[dict] = []
    start_round = 1

    def eval_batch(
        cands: list[dict],
        x_arr: np.ndarray,
        s_arr: np.ndarray,
        indices: list[int],
        tag: str,
        wave_seed: int,
        hints_rows: list[dict] | None = None,
        confirm: bool = False,
    ) -> tuple[list[dict], np.ndarray]:
        sub_cands = [cands[i] for i in indices]
        lay_file = work_dir / f"{tag}-layouts.jsonl"
        sc_file = work_dir / f"{tag}-scores.jsonl"
        hm_file = work_dir / f"{tag}-heatmaps.f32"
        write_jsonl(lay_file, sub_cands)

        cmd = [
            str(clash_bin),
            "th17",
            "batch-eval",
            "--layouts",
            str(lay_file),
            "--out",
            str(sc_file),
            "--heatmaps-out",
            str(hm_file),
            "--seed",
            str(wave_seed),
            "--threads",
            str(args.threads),
        ]
        if confirm:
            cmd.append("--confirm")
        else:
            cmd.append("--fast")
        if args.th19_dips:
            cmd.append("--th19-dips")
        if hints_rows is not None:
            hint_file = work_dir / f"{tag}-hints.jsonl"
            write_jsonl(hint_file, hints_rows)
            cmd += ["--hints", str(hint_file)]

        out_txt = run_cmd(cmd)
        if out_txt:
            for line in out_txt.splitlines()[-4:]:
                print(f"  [sim] {line}")
        scores = read_jsonl(sc_file)
        heatmaps = load_f32_bin(str(hm_file), (len(scores), HEATMAP_CHANNELS, SIDE, SIDE))
        return scores, heatmaps

    # -------------------------------------------------------------------------
    # ROUND 0 (or RESUME from existing replay_buffer.npz + archive.jsonl!)
    # -------------------------------------------------------------------------
    prior_champions: list[dict] = []

    def save_checkpoint(champions_list: list[dict] | None = None) -> tuple[np.ndarray, np.ndarray, np.ndarray, np.ndarray, np.ndarray, np.ndarray]:
        x_cat = np.concatenate(buf_x, axis=0)
        s_cat = np.concatenate(buf_s, axis=0)
        ys_cat = np.concatenate(buf_ys, axis=0)
        ya_cat = np.concatenate(buf_ya, axis=0)
        yang_cat = np.concatenate(buf_yang, axis=0)
        yh_cat = np.concatenate(buf_yh, axis=0)
        assert len(archive_rows) == int(x_cat.shape[0]), (
            f"archive_rows ({len(archive_rows)}) != replay_buffer ({x_cat.shape[0]})"
        )
        np.savez_compressed(
            replay_path,
            x=x_cat,
            s=s_cat,
            y_sum=ys_cat,
            y_army=ya_cat,
            y_ang=yang_cat,
            y_heat=yh_cat,
            army_ids=np.array(army_ids),
        )
        write_jsonl(archive_path, archive_rows)
        ckpt_summary = {
            "elapsed_s": round(time.time() - t0, 1),
            "device": gpu_name,
            "seed": args.seed,
            "total_evaluated": len(archive_rows),
            "history": history,
            "champions": champions_list if champions_list is not None else prior_champions,
        }
        (out_dir / "summary.json").write_text(json.dumps(ckpt_summary, indent=2), encoding="utf-8")
        return x_cat, s_cat, ys_cat, ya_cat, yang_cat, yh_cat

    resumed = False
    if args.resume and replay_path.is_file():
        npz = np.load(replay_path, allow_pickle=False)
        loaded_armies = [str(a) for a in npz["army_ids"].tolist()]
        if archive_path.is_file():
            loaded_archive = read_jsonl(archive_path)
        else:
            # Backward-compatible reconstruction from work/r{k}-layouts.jsonl + work/r{k}-scores.jsonl
            loaded_archive = []
            k_rnd = 0
            while True:
                lf = work_dir / f"r{k_rnd}-layouts.jsonl"
                sf = work_dir / f"r{k_rnd}-scores.jsonl"
                if not lf.is_file() or not sf.is_file():
                    break
                l_rows = read_jsonl(lf)
                s_rows = read_jsonl(sf)
                for lr, sr in zip(l_rows, s_rows):
                    m = dict(lr)
                    m["eval"] = sr
                    m["th17_worst_army"] = sr["th17_worst_army"]
                    m["heat_idx"] = len(loaded_archive)
                    loaded_archive.append(m)
                k_rnd += 1
        n_npz = int(npz["x"].shape[0])
        if len(loaded_archive) >= n_npz and n_npz > 0:
            loaded_archive = loaded_archive[:n_npz]
            buf_x.append(npz["x"].astype(np.float32))
            buf_s.append(npz["s"].astype(np.float32))
            buf_ys.append(npz["y_sum"].astype(np.float32))
            buf_ya.append(npz["y_army"].astype(np.float32))
            buf_yang.append(npz["y_ang"].astype(np.float32))
            buf_yh.append(npz["y_heat"].astype(np.float32))
            army_ids = loaded_armies
            for idx_a, m in enumerate(loaded_archive):
                m["heat_idx"] = idx_a
                if m.get("layout_hash"):
                    seen_layout_hashes.add(m["layout_hash"])
                archive_rows.append(m)
            sum_path = out_dir / "summary.json"
            if sum_path.is_file():
                prev_sum = json.loads(sum_path.read_text(encoding="utf-8"))
                history = list(prev_sum.get("history", []))
                prior_champions = list(prev_sum.get("champions", []))
                prev_seed = prev_sum.get("seed")
                if prev_seed is not None and int(prev_seed) != int(args.seed):
                    print(
                        f"[Resume][WARN] Prior campaign seed={prev_seed} != --seed {args.seed}; "
                        f"use --seed {prev_seed} for strict CRN label consistency!"
                    )
                if history:
                    start_round = int(history[-1]["round"]) + 1
            else:
                start_round = max(1, len(list(work_dir.glob("r*-scores.jsonl"))))
            resumed = True
            write_jsonl(archive_path, archive_rows)
            best_prev = max(archive_rows, key=lambda r: float(r["eval"]["composite_score"]))
            print(
                f"[Resume] Loaded {len(archive_rows)} prior bases ({len(seen_layout_hashes)} unique hashes) "
                f"from {out_dir} | Continuing from Round {start_round}..{start_round + args.rounds - 1} | "
                f"Prior best={best_prev['eval']['composite_score']:.1f} ({best_prev['id']} {best_prev['style']})"
            )

    if not resumed:
        r0_dir = work_dir / "r0-gen"
        gen_cmd = [
            str(clash_bin),
            "th17",
            "generate",
            "--count",
            str(args.init_pool),
            "--seed",
            str(args.seed),
            "--out",
            str(r0_dir),
        ]
        if args.no_crafting:
            gen_cmd.append("--no-crafting")
        if args.no_eq_tower:
            gen_cmd.append("--no-eq-tower")
        print(f"[Round 0] Generating {args.init_pool} hygiene-passing TH17 bases...")
        print(" ", run_cmd(gen_cmd))

        r0_cands = read_jsonl(r0_dir / "candidates.jsonl")
        r0_x = load_f32_bin(str(r0_dir / "tensors.f32"), (len(r0_cands), FULL_CHANNELS, SIDE, SIDE))
        r0_s = load_f32_bin(str(r0_dir / "scalars.f32"), (len(r0_cands), SCALAR_DIM))

        # Pick balanced initial evaluation batch spanning all 5 styles by highest structural hygiene
        by_style: dict[str, list[int]] = {}
        for i, c in enumerate(r0_cands):
            by_style.setdefault(c["style"], []).append(i)
        for st in by_style:
            by_style[st].sort(key=lambda i: -float(r0_cands[i]["audit"]["hygiene_score"]))
        init_indices: list[int] = []
        ptr = 0
        styles_sorted = sorted(by_style.keys())
        while len(init_indices) < min(args.init_eval, len(r0_cands)):
            added = False
            for st in styles_sorted:
                if ptr < len(by_style[st]) and len(init_indices) < args.init_eval:
                    init_indices.append(by_style[st][ptr])
                    added = True
            if not added:
                break
            ptr += 1

        print(f"[Round 0] Running exact 24h-scout Red-Team on {len(init_indices)} initial bases...")
        r0_scores, r0_heats = eval_batch(
            r0_cands, r0_x, r0_s, init_indices, "r0", args.seed + 100
        )
        army_ids = [row["army_id"] for row in r0_scores[0]["per_army"]]
        ys0, ya0, yang0 = extract_targets(r0_scores, army_ids)

        buf_x.append(r0_x[init_indices])
        buf_s.append(r0_s[init_indices])
        buf_ys.append(ys0)
        buf_ya.append(ya0)
        buf_yang.append(yang0)
        buf_yh.append(r0_heats)

        for k_i, idx in enumerate(init_indices):
            merged = dict(r0_cands[idx])
            merged["eval"] = r0_scores[k_i]
            merged["th17_worst_army"] = r0_scores[k_i]["th17_worst_army"]
            merged["heat_idx"] = len(archive_rows)
            if merged.get("layout_hash"):
                seen_layout_hashes.add(merged["layout_hash"])
            archive_rows.append(merged)
        save_checkpoint()

    critic = CriticEnsemble(num_armies=len(army_ids), n_folds=4, device=device)

    # -------------------------------------------------------------------------
    # ROUNDS start_round..end_round: RTX 4090 Co-Evolution Loop
    # -------------------------------------------------------------------------
    end_round = start_round + args.rounds - 1
    for rnd in range(start_round, end_round + 1):
        X_all = np.concatenate(buf_x, axis=0)
        S_all = np.concatenate(buf_s, axis=0)
        YS_all = np.concatenate(buf_ys, axis=0)
        YA_all = np.concatenate(buf_ya, axis=0)
        YANG_all = np.concatenate(buf_yang, axis=0)
        YH_all = np.concatenate(buf_yh, axis=0)

        # 1. Train RTX 4090 Multi-Army UNet Defense Critic
        tc = time.time()
        c_metrics = critic.fit(
            X_all, S_all, YS_all, YA_all, YH_all, epochs=args.epochs, seed=args.seed + rnd * 31
        )
        # 2. Train strict Visible-Only 24h-Scout Neural Attacker Policy
        attacker, atk_loss = train_visible_attacker(
            X_all, YA_all, YANG_all, device=device, epochs=args.epochs, seed=args.seed + rnd * 59
        )
        print(
            f"[Round {rnd}/{end_round}] RTX 4090 Trained on n={len(X_all)} bases ({time.time()-tc:.1f}s) | "
            f"Critic OOF rho={c_metrics.oof_spearman:+.3f} MAE={c_metrics.oof_score_mae:.1f} "
            f"army_MAE={c_metrics.oof_army_mae:.3f} heat_MSE={c_metrics.oof_heat_mse:.4f} | "
            f"Attacker loss={atk_loss:.3f}"
        )

        # 3. Select MAP-Elites parent pool (best per style + overall elites) with real heatmaps!
        ranked = sorted(
            range(len(archive_rows)),
            key=lambda i: -float(archive_rows[i]["eval"]["composite_score"]),
        )
        parent_ids: list[int] = []
        seen_styles: set[str] = set()
        for idx in ranked:
            st = archive_rows[idx]["style"]
            if st not in seen_styles:
                parent_ids.append(idx)
                seen_styles.add(st)
        for idx in ranked:
            if len(parent_ids) >= min(12, len(archive_rows)):
                break
            if idx not in parent_ids:
                parent_ids.append(idx)

        parents_file = work_dir / f"r{rnd}-parents.jsonl"
        parents_hm_file = work_dir / f"r{rnd}-parents-heatmaps.f32"
        write_jsonl(parents_file, [archive_rows[i] for i in parent_ids])
        parent_hm = np.stack([YH_all[archive_rows[i]["heat_idx"]] for i in parent_ids], axis=0)
        parent_hm.astype("<f4").tofile(str(parents_hm_file))

        # 4. Mutate parents with counter-archetype + real heatmap trap surgery in Rust
        mut_dir = work_dir / f"r{rnd}-mut"
        mut_cmd = [
            str(clash_bin),
            "th17",
            "mutate",
            "--parents",
            str(parents_file),
            "--heatmaps",
            str(parents_hm_file),
            "--count",
            str(args.mut_pool),
            "--seed",
            str(args.seed + rnd * 1009),
            "--out",
            str(mut_dir),
        ]
        if args.no_eq_tower:
            mut_cmd.append("--no-eq-tower")
        print(f"[Round {rnd}/{end_round}] Mutating {args.mut_pool} hygiene-passing children...")
        print(" ", run_cmd(mut_cmd))

        m_cands = read_jsonl(mut_dir / "candidates.jsonl")
        for c in m_cands:
            c["id"] = f"r{rnd}-{c['id']}"
        m_x = load_f32_bin(str(mut_dir / "tensors.f32"), (len(m_cands), FULL_CHANNELS, SIDE, SIDE))
        m_s = load_f32_bin(str(mut_dir / "scalars.f32"), (len(m_cands), SCALAR_DIM))

        # 5. Score entire mutation pool on RTX 4090 & select diverse top novel UCB batch!
        mean_sum, std_comp, _ = critic.predict(m_x, m_s)
        beta = max(0.15, 0.55 - 0.06 * rnd)
        chosen_idx = select_diverse_ucb(
            mean_sum, std_comp, m_cands, args.eval_per_round, beta=beta, seen_hashes=seen_layout_hashes
        )

        # 6. Run Visible-Only Neural Attacker Policy to generate adversarial entry hints!
        chosen_x = m_x[chosen_idx]
        neural_proposals = propose_neural_attacks(attacker, chosen_x, army_ids, device)
        hints_rows = [
            {"id": m_cands[ci]["id"], "hints": neural_proposals[j]}
            for j, ci in enumerate(chosen_idx)
        ]

        # 7. Exact Rust 24h-Scout Red-Team evaluation using Common Random Numbers (CRN)
        #    so every round's labels are apples-to-apples for the RTX 4090 Critic!
        #    (Final champions are independently verified on held-out 9-seed confirmation.)
        wave_seed = args.seed + 100
        m_scores, m_heats = eval_batch(
            m_cands, m_x, m_s, chosen_idx, f"r{rnd}", wave_seed, hints_rows=hints_rows
        )
        ys_m, ya_m, yang_m = extract_targets(m_scores, army_ids)

        buf_x.append(chosen_x)
        buf_s.append(m_s[chosen_idx])
        buf_ys.append(ys_m)
        buf_ya.append(ya_m)
        buf_yang.append(yang_m)
        buf_yh.append(m_heats)

        for k_i, idx in enumerate(chosen_idx):
            merged = dict(m_cands[idx])
            merged["eval"] = m_scores[k_i]
            merged["th17_worst_army"] = m_scores[k_i]["th17_worst_army"]
            merged["heat_idx"] = len(archive_rows)
            if merged.get("layout_hash"):
                seen_layout_hashes.add(merged["layout_hash"])
            archive_rows.append(merged)

        best_row = max(archive_rows, key=lambda r: float(r["eval"]["composite_score"]))
        be = best_row["eval"]
        print(
            f"[Round {rnd}/{end_round}] Best Archive: {best_row['id']} ({best_row['style']}) | "
            f"score={be['composite_score']:.1f} | TH17 worst={be['th17_worst_3star']*100:.0f}% "
            f"mean={be['th17_mean_3star']*100:.0f}% stars={be['th17_avg_stars']:.2f} | "
            f"Dip 3*={be['dip_mean_3star']*100:.0f}% stars={be['dip_avg_stars']:.2f}"
        )
        history.append(
            {
                "round": rnd,
                "n_samples": len(archive_rows),
                "oof_spearman": c_metrics.oof_spearman,
                "oof_score_mae": c_metrics.oof_score_mae,
                "oof_army_mae": c_metrics.oof_army_mae,
                "oof_heat_mse": c_metrics.oof_heat_mse,
                "attacker_loss": atk_loss,
                "best_score": float(be["composite_score"]),
                "best_id": best_row["id"],
                "best_style": best_row["style"],
            }
        )
        # Persist replay buffer + archive + summary at END of every round so zero bases are ever lost!
        save_checkpoint()

    # Final refit on the complete n_total replay buffer before saving checkpoint weights
    X_fin, S_fin, YS_fin, YA_fin, _, YH_fin = save_checkpoint()
    tc_fin = time.time()
    fin_metrics = critic.fit(
        X_fin, S_fin, YS_fin, YA_fin, YH_fin, epochs=args.epochs, seed=args.seed + (end_round + 1) * 31
    )
    print(
        f"[Final Critic] RTX 4090 Trained on full n={len(X_fin)} bases ({time.time()-tc_fin:.1f}s) | "
        f"Critic OOF rho={fin_metrics.oof_spearman:+.3f} MAE={fin_metrics.oof_score_mae:.1f} "
        f"army_MAE={fin_metrics.oof_army_mae:.3f} heat_MSE={fin_metrics.oof_heat_mse:.4f}"
    )
    # Save trained models
    torch.save([m.state_dict() for m in critic.models], out_dir / "critic_ensemble.pt")

    # -------------------------------------------------------------------------
    # HELD-OUT 9-SEED CONFIRMATION (Top 2 Candidates Per Style -> Crown True Held-Out Winner!)
    # -------------------------------------------------------------------------
    print("\n=== Held-Out 9-Seed Confirmation (117 Battles/Base + 95% CI + Deception Audit) ===")
    by_style_top2: dict[str, list[dict]] = {}
    for row in sorted(archive_rows, key=lambda r: -float(r["eval"]["composite_score"])):
        st = row["style"]
        bucket = by_style_top2.setdefault(st, [])
        if len(bucket) < 2:
            bucket.append(row)
    styles_ordered = sorted(
        by_style_top2.keys(),
        key=lambda st: -float(by_style_top2[st][0]["eval"]["composite_score"]),
    )[: args.confirm_top]

    confirmed_results: list[dict] = []
    for si, st in enumerate(styles_ordered):
        best_for_style = None
        for rank_i, cand in enumerate(by_style_top2[st]):
            tmp_lay = work_dir / f"confirm_{st}_{rank_i}.json"
            tmp_rep = work_dir / f"confirm_{st}_{rank_i}_rep.json"
            tmp_lay.write_text(json.dumps(cand["layout"], indent=2), encoding="utf-8")
            eval_cmd = [
                str(clash_bin),
                "th17",
                "eval",
                str(tmp_lay),
                "--confirm",
                "--seed",
                str(args.seed + 999_983 + si * 131),
                "--threads",
                str(args.threads),
                "--out",
                str(tmp_rep),
            ]
            if args.th19_dips:
                eval_cmd.append("--th19-dips")
            print(f"\n--- Confirming {st} candidate #{rank_i+1} ({cand['id']}, fast={cand['eval']['composite_score']:.1f}) ---")
            print(run_cmd(eval_cmd))
            rep = json.loads(tmp_rep.read_text(encoding="utf-8"))
            if best_for_style is None or float(rep["composite_score"]) > float(best_for_style[1]["composite_score"]):
                best_for_style = (cand, rep)

        assert best_for_style is not None
        win_cand, win_rep = best_for_style
        lay_out = out_dir / f"winner_{st}.json"
        rep_out = out_dir / f"report_{st}.json"
        dos_out = out_dir / f"dossier_{st}.html"
        lay_out.write_text(json.dumps(win_cand["layout"], indent=2), encoding="utf-8")
        rep_out.write_text(json.dumps(win_rep, indent=2), encoding="utf-8")
        # Render interactive HTML5 dossier + replays for the true 9-seed held-out winner!
        dos_cmd = [
            str(clash_bin),
            "th17",
            "dossier",
            str(lay_out),
            "--seed",
            str(args.seed + 999_983 + si * 131),
            "--threads",
            str(args.threads),
            "--out",
            str(dos_out),
        ]
        if args.th19_dips:
            dos_cmd.append("--th19-dips")
        run_cmd(dos_cmd)
        print(f"  => Crowned {st} Champion: {win_cand['id']} | 9-seed held-out score={win_rep['composite_score']:.1f} -> {dos_out}")
        confirmed_results.append(
            {
                "style": st,
                "id": win_cand["id"],
                "layout_file": str(lay_out),
                "dossier_file": str(dos_out),
                "audit": win_cand["audit"],
                "confirmed": win_rep,
            }
        )

    confirmed_results.sort(key=lambda r: -float(r["confirmed"]["composite_score"]))
    summary = {
        "elapsed_s": round(time.time() - t0, 1),
        "device": gpu_name,
        "seed": args.seed,
        "total_evaluated": len(archive_rows),
        "final_critic": {
            "n_samples": len(archive_rows),
            "oof_spearman": fin_metrics.oof_spearman,
            "oof_score_mae": fin_metrics.oof_score_mae,
            "oof_army_mae": fin_metrics.oof_army_mae,
            "oof_heat_mse": fin_metrics.oof_heat_mse,
        },
        "history": history,
        "champions": confirmed_results,
    }
    (out_dir / "summary.json").write_text(json.dumps(summary, indent=2), encoding="utf-8")
    print(f"\n[DONE] Saved verified TH17 War/CWL CWL Pack ({len(confirmed_results)} styles) -> {out_dir}")


if __name__ == "__main__":
    main()
