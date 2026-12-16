import unittest

from th17_search import pick_layouts


def attack(family, version, triples):
    return {"army_id": f"{family}-17-{version}", "archetype": "shared",
            "tier": "th17_war", "three_star_rate": triples,
            "avg_stars": 2 + triples, "avg_destruction": 90 + triples * 10}


class LayoutSelectionTests(unittest.TestCase):
    def test_family_minimax_and_separate_ranked_objective(self):
        shared = {"dip_worst_3star": 1, "dip_mean_3star": 0.75, "dip_avg_stars": 2.75,
                  "dip_avg_destruction": 95, "composite_score": 0}
        war = {
            "a": dict(shared, per_army=[attack("air", 1, 0), attack("ground", 1, 0)]),
            "b": dict(shared, per_army=[attack("air", 1, 0.5), attack("ground", 1, 0.5)]),
        }
        ranked = {k: {"defender_trophies": t, "th17_th_surv": 0, "dip_th_surv": 0}
                  for k, t in [("a", 9), ("b", 7)]}
        stress = {
            "a": {"per_army": [attack("air", 2, 1)]},
            "b": {"per_army": [attack("air", 2, 0)]},
        }
        picks = pick_layouts(war, ranked, stress)
        self.assertEqual(picks, {"war": "b", "ranked": "a", "cwl": "a"})
        stress["a"]["per_army"].extend(attack("air", i, 1) for i in range(3, 8))
        self.assertEqual(picks, pick_layouts(war, ranked, stress))
        with self.assertRaises(ValueError):
            pick_layouts(war, ranked, {"a": stress["a"]})
