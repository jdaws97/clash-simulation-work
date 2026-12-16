"""Unit tests for PSRO + MAP-Elites co-evolution orchestrator (`ml/lab_coevolve.py`)."""

from __future__ import annotations

import tempfile
import unittest
from pathlib import Path

from lab_coevolve import (
    compute_nash_defense_scores,
    load_checkpoint,
    regularize_nash_weights,
    save_checkpoint,
    select_active_armies,
    select_active_bases,
    solve_zero_sum_nash,
    update_diverse_armies,
    update_map_elites_bases,
)


class LabCoevolveTests(unittest.TestCase):
    def test_zero_sum_nash_rock_paper_scissors_is_balanced(self):
        # Symmetric RPS payoff matrix -> Nash mixture should stay near [1/3, 1/3, 1/3].
        rps = [
            [0.0, -1.0, 1.0],
            [1.0, 0.0, -1.0],
            [-1.0, 1.0, 0.0],
        ]
        wb, wa = solve_zero_sum_nash(rps, iters=300)
        self.assertAlmostEqual(sum(wb), 1.0, places=5)
        self.assertAlmostEqual(sum(wa), 1.0, places=5)
        for p in wb + wa:
            self.assertGreater(p, 0.25)
            self.assertLess(p, 0.42)

    def test_zero_sum_nash_focuses_on_dominant_defender_and_attacker(self):
        # Base 0 holds every army (0.5 / 2.0 stars), Base 1 gets tripled (3.0 stars).
        # Army 1 dominates Army 0 on Base 0 (2.0 vs 0.5).
        payoff = [
            [0.5, 2.0],
            [3.0, 3.0],
        ]
        wb, wa = solve_zero_sum_nash(payoff)
        self.assertGreater(wb[0], 0.90)
        self.assertGreater(wa[1], 0.90)

    def test_regularize_nash_weights_prevents_single_army_collapse(self):
        collapsed = [1.0, 0.0, 0.0, 0.0, 0.0, 0.0]
        reg = regularize_nash_weights(collapsed, max_share=0.35, floor_mix=0.20)
        self.assertAlmostEqual(sum(reg), 1.0, places=6)
        self.assertLessEqual(max(reg), 0.35 + 1e-6)
        self.assertTrue(all(x > 0.05 for x in reg))

    def test_map_elites_and_diverse_armies_replace_only_on_improvement(self):
        matrix_r0 = {
            "bases": [
                {"id": "b1", "cell_label": "center|dense|compact", "defense_score": 60.0},
                {"id": "b2", "cell_label": "offset|open|wide", "defense_score": 72.0},
            ],
            "armies": [
                {"id": "anchor-1", "niche_key": "air|Dragon|direct", "is_anchor": True, "offense_score": 80.0},
                {"id": "evo-1", "niche_key": "ground|Root Rider|rc-charge", "is_anchor": False, "offense_score": 75.0},
            ],
            "cells": [
                [{"stars": 2.0, "destruction": 75.0}, {"stars": 1.0, "destruction": 55.0}],
                [{"stars": 1.0, "destruction": 50.0}, {"stars": 2.0, "destruction": 80.0}],
            ],
        }
        bases_eval = [
            {"id": "b1", "family": "procedural", "descriptor": {"cell_label": "center|dense|compact"}},
            {"id": "b2", "family": "freeform", "descriptor": {"cell_label": "offset|open|wide"}},
        ]
        armies_eval = [
            {"id": "anchor-1", "is_anchor": True, "niche_key": "air|Dragon|direct"},
            {"id": "evo-1", "is_anchor": False, "niche_key": "ground|Root Rider|rc-charge"},
        ]
        nb, na, _, _ = compute_nash_defense_scores(matrix_r0)
        base_archive: dict = {}
        army_archive: dict = {}

        anchors = [{"id": "anchor-1", "is_anchor": True, "niche_key": "air|Dragon|direct"}]
        self.assertEqual(update_map_elites_bases(base_archive, bases_eval, matrix_r0, nb, 0), 2)
        self.assertEqual(
            update_diverse_armies(army_archive, armies_eval, matrix_r0, na, 0, anchors=anchors),
            1,
        )
        self.assertNotIn("air|Dragon|direct", army_archive)  # anchors are never stored in evolved archive
        self.assertIn("metrics", anchors[0])  # frozen anchors receive live metrics for viewer
        self.assertGreater(anchors[0]["psro_score"], 0.0)

        # Incumbent b1 re-evaluated in Round 1 drops from its stale Round-0 score to 50.0,
        # so a stronger Round-1 challenger (68.0) in the same cell MUST replace it!
        self.assertEqual(
            update_map_elites_bases(
                base_archive,
                [
                    {"id": "b1", "family": "procedural", "descriptor": {"cell_label": "center|dense|compact"}},
                    {"id": "b1_new", "family": "diagonal", "descriptor": {"cell_label": "center|dense|compact"}},
                ],
                {
                    "bases": [
                        {"id": "b1", "cell_label": "center|dense|compact", "defense_score": 50.0},
                        {"id": "b1_new", "cell_label": "center|dense|compact", "defense_score": 68.0},
                    ]
                },
                [50.0, 68.0],
                1,
            ),
            1,
        )
        self.assertEqual(base_archive["center|dense|compact"]["id"], "b1_new")
        self.assertEqual(base_archive["center|dense|compact"]["psro_score"], 68.0)

    def test_active_selection_and_checkpoint_roundtrip(self):
        base_archive = {
            "c1": {"id": "b1", "psro_score": 90.0},
            "c2": {"id": "b2", "psro_score": 70.0},
        }
        fresh_bases = [{"id": "b2"}, {"id": "b3"}, {"id": "b4"}]
        active_b = select_active_bases(base_archive, fresh_bases, cap=3)
        self.assertEqual([b["id"] for b in active_b], ["b1", "b2", "b3"])

        anchors = [{"id": "anc-1", "is_anchor": True}]
        army_archive = {"n1": {"id": "evo-1", "is_anchor": False, "psro_score": 88.0}}
        active_a = select_active_armies(anchors, army_archive, [{"id": "evo-2", "is_anchor": False}], evolved_cap=2)
        self.assertEqual([a["id"] for a in active_a], ["anc-1", "evo-1", "evo-2"])

        with tempfile.TemporaryDirectory() as tmp:
            out = Path(tmp) / "run"
            save_checkpoint(
                out,
                {"mode": "smoke", "seed": 7, "completed_rounds": 1},
                base_archive,
                army_archive,
                anchors,
                [{"round": 0, "base_cells": 2}],
            )
            loaded = load_checkpoint(out)
            self.assertIsNotNone(loaded)
            assert loaded is not None
            self.assertEqual(loaded["state"]["completed_rounds"], 1)
            self.assertTrue((out / "bases_archive.jsonl").is_file())
            self.assertTrue((out / "armies_archive.jsonl").is_file())
            self.assertTrue((out / "history.json").is_file())


if __name__ == "__main__":
    unittest.main()
