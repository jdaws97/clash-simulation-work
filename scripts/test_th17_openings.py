import unittest

from th17_openings import compare_repairs, report


class OpeningTests(unittest.TestCase):
    def test_each_seed_compares_to_its_own_control(self):
        def run(totem, hydra):
            return dict(eval_seeds=9, per_army=[
                dict(army_id=f"{army}-{tier}-1", three_star_rate=n/9)
                for tier in (17, 18, 19)
                for army, n in [("totem", totem), ("clone-blimp-hydra", hydra)]
            ])

        old = dict(id="original", dip_runs=[7, 8, 9], war=[run(6, 1)] * 3)
        new = dict(dip_runs=[10, 8, 8], war=[run(1, 2), run(4, 3), run(6, 4)])
        result = compare_repairs(new, old)
        self.assertEqual(result["ranked_wins"], 1)
        self.assertEqual(result["war_wins"], 1)
        self.assertAlmostEqual(result["trophy_delta"], 2/3)
        self.assertEqual(result["war_delta"], -3)
        self.assertEqual(result["by_army"], [["totem", 54, 33], ["clone blimp hydra", 9, 27]])
        new["war"].pop()
        with self.assertRaises(ValueError):
            compare_repairs(new, old)

    def test_duplicate_seeds_do_not_count_as_confirmation(self):
        with self.assertRaisesRegex(ValueError, "distinct"):
            report(None, [], [], [42, 42])
