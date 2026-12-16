import json
import tempfile
import unittest
from pathlib import Path

from air_routes import bundle


class AirRouteTests(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.layout = Path(temp.name) / "layout.json"
        self.report = Path(temp.name) / "probe.json"
        self.layout.write_text('{"name":"test","walls":[],"buildings":[]}', encoding="utf-8")

    def load(self, battle):
        data = {"layout": "test", "probes": [{"battles": [battle]}]}
        self.report.write_text(json.dumps(data), encoding="utf-8")
        return bundle(self.layout, [self.report], {})

    def test_site_totals_are_independent_when_rings_overlap(self):
        sites = [{"seconds": {"outside": 1, "Dragon": 2}},
                 {"seconds": {"siege": 1, "destroyed": 2}}]
        battle = {"air_siege": {"live_s": 3}, "route": {"defenses": sites}}
        self.assertEqual(self.load(battle)["name"], "test")
        sites[0]["seconds"]["outside"] = 2
        with self.assertRaisesRegex(ValueError, "Flight coverage"):
            self.load(battle)

    def test_damage_subsets_overlap_and_milestones_are_ordered(self):
        c = dict(building_hp={"Dragon": 500}, ad_hp={"Dragon": 400},
                 opening_hp={"Dragon": 300}, missed_direct=40, direct_resolved_raw=200)
        route = dict(combat=c, defenses=[], milestones=[dict(t=9, pct=25)])
        self.load({"route": route})
        c["ad_hp"]["Dragon"] = 501
        with self.assertRaisesRegex(ValueError, "ad_hp"):
            self.load({"route": route})
        c["ad_hp"]["Dragon"] = 400
        route["milestones"].append(dict(t=8, pct=50))
        with self.assertRaisesRegex(ValueError, "milestones"):
            self.load({"route": route})

    def test_refuse_missing_flight_capture(self):
        with self.assertRaisesRegex(ValueError, "air-routes"):
            self.load({"variant": "full"})
