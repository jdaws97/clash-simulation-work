"""Unit tests for the offline single-file HTML Lab Viewer (`scripts/lab_viewer.py`)."""

from __future__ import annotations

import json
import tempfile
import unittest
from pathlib import Path

from lab_viewer import render_lab_html, safe_embed_json


class LabViewerTests(unittest.TestCase):
    def test_safe_embed_json_escapes_closing_script_tags(self):
        encoded = safe_embed_json({"note": "</script><img src=x>"})
        self.assertNotIn("</script>", encoded)
        self.assertIn("<\\/script>", encoded)

    def test_render_lab_html_bundles_all_four_tabs_and_run_artifacts(self):
        with tempfile.TemporaryDirectory() as tmp:
            run_dir = Path(tmp) / "smoke-run"
            run_dir.mkdir(parents=True)
            (run_dir / "payoff_matrix.json").write_text(
                json.dumps(
                    {
                        "bases": [{"id": "diag-0001", "family": "diagonal", "defense_score": 78.5}],
                        "armies": [{"id": "evo-1", "niche_key": "air|Dragon|direct", "is_anchor": False, "offense_score": 81.0}],
                        "cells": [[{"stars": 2.0, "destruction": 76.0, "time_s": 142.0, "trap_damage": 3200.0, "chosen_plan_label": "direct@NW"}]],
                    }
                ),
                encoding="utf-8",
            )
            (run_dir / "bases_archive.jsonl").write_text(
                json.dumps(
                    {
                        "id": "diag-0001",
                        "family": "diagonal",
                        "psro_score": 78.5,
                        "descriptor": {"cell_label": "center|dense|wide"},
                        "layout": {"buildings": [{"key": "th", "x": 20, "y": 20}], "walls": [[18, 18]], "traps": []},
                    }
                )
                + "\n",
                encoding="utf-8",
            )
            (run_dir / "armies_archive.jsonl").write_text(
                json.dumps(
                    {
                        "id": "evo-1",
                        "is_anchor": False,
                        "niche_key": "air|Dragon|direct",
                        "psro_score": 81.0,
                        "genome": {"th": 17, "troops": [["Dragon", 12]], "spells": [["Rage Spell", 3]], "heroes": []},
                    }
                )
                + "\n",
                encoding="utf-8",
            )
            (run_dir / "replays.json").write_text(
                json.dumps(
                    [
                        {
                            "base_id": "diag-0001",
                            "army_id": "evo-1",
                            "reason": "Champion Base vs Top Army",
                            "stars": 2,
                            "destruction": 76.0,
                            "trace": {"version": 1, "duration_s": 1.0, "buildings": [], "walls": [], "traps": [], "unit_defs": [], "frames": [{"t": 0.0, "destruction": 0.0, "stars": 0}]},
                        }
                    ]
                ),
                encoding="utf-8",
            )
            (run_dir / "history.json").write_text(
                json.dumps([{"round": 0, "best_base_score": 78.5, "best_anchor_breaker": 0.42}]),
                encoding="utf-8",
            )

            out = render_lab_html(run_dir)
            self.assertEqual(out, run_dir / "lab.html")
            html = out.read_text(encoding="utf-8")
            self.assertIn("pane-bases", html)
            self.assertIn("pane-armies", html)
            self.assertIn("pane-matrix", html)
            self.assertIn("pane-replays", html)
            self.assertIn("diag-0001", html)
            self.assertIn("Champion Base vs Top Army", html)
            self.assertIn("const x0 = b.x * cell, y0 = b.y * cell;", html)
            self.assertIn("return {...def, id: u[0],", html)
            self.assertIn("escHtml(", html)
            self.assertNotIn("/*LAB_DATA*/{}", html)


if __name__ == "__main__":
    unittest.main()
