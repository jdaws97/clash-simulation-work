import json
import tempfile
import unittest
from pathlib import Path

from air_review import load_reports, render, siege_summary


class AirReviewTests(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.path = Path(directory.name) / "run.json"
        self.battles = [
            {"variant": variant, "arrow_ad_kills": 1, "direct_copies": {},
             "trace": {"index": index, "damage": 100, "seconds": 80, "stars": stars}}
            for index, scores in enumerate(((3, 2), (2, 3)))
            for variant, stars in zip(("full", "no_clone"), scores)
        ]

    def save(self):
        row = {"army_id": "clone-blimp-hydra-17-1", "battles": self.battles}
        data = {"layout": "one", "mode": "war_cwl", "seed": "1", "probes": [row]}
        self.path.write_text(json.dumps(data), encoding="utf-8")

    def test_equal_totals_can_hide_flips(self):
        self.save()
        output = render(load_reports([self.path]))
        self.assertIn("| no_clone | 1/2 | 1/2 | 1 | 1 | 1/2 | - | - |", output)
        with self.assertRaisesRegex(ValueError, "duplicate layout"):
            load_reports([self.path, self.path])

    def test_missing_counterfactual(self):
        self.battles.pop()
        self.save()
        with self.assertRaisesRegex(ValueError, "incomplete pairs"):
            load_reports([self.path])

    def test_siege_coverage_uses_attacks_as_denominator(self):
        trial = {"peak_rage_housing": 260, "rage_over_cap_seconds": 0,
                 "wagon_launches": [2, 10, 18, 26, 34],
                 "air_siege": {"ad_lock_s": 0, "ad_range_s": 2, "live_s": 35,
                               "tome_s": 7, "damage_taken": 800, "trap_damage": 400}}
        second = dict(trial, peak_rage_housing=280, rage_over_cap_seconds=1,
                      air_siege=dict(trial["air_siege"], ad_lock_s=2))
        output = "\n".join(siege_summary("Sky Wagon", [trial, second]))
        self.assertIn("1/2 full attacks exceeded 260", output)
        self.assertIn("locked on in 1/2", output)
        self.assertIn("| 5 | 2 |", output)
        self.assertEqual(siege_summary("Hydra", [trial, {}]), [])
