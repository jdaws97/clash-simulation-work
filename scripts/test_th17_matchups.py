import unittest

from th17_matchups import check, loss, score, towers


def fixture():
    armies = []
    for th in (17, 18, 19):
        for army in ("dragon", "hydra", "thrower", "fireball-thrower", "rc-root-rider"):
            armies.append(dict(army_id=f"{army}-{th}-1", defender_trophies=40 if th == 17 else 0,
                               three_star_rate=float(th != 17), th_kill_rate=float(th != 17)))
    return dict(id="control", mode="ranked", per_army=armies, eval_seeds=2)


class FocusTests(unittest.TestCase):
    def test_all_ordered_pairs_leave_input_alone(self):
        source = dict(id="test", style="test", layout=dict(buildings=[dict(key="st"), dict(key="st")]))
        variants = list(towers([source]))
        self.assertEqual(len({tuple(b["mode"] for b in r["layout"]["buildings"])
                              for r in variants}), 16)
        self.assertNotIn("mode", source["layout"]["buildings"][0])

    def test_ranked_only_dips_and_family_normalized(self):
        r = fixture()
        check(r, False)
        self.assertEqual(score(r)["survival"], 0)
        self.assertEqual(score(r)["trophies"], 0)
        self.assertAlmostEqual(score(r)["triples"], 2 / 3)
        for a in r["per_army"]:
            if "thrower" in a["army_id"]:
                a["defender_trophies"] = 10
        self.assertEqual(score(r)["trophies"], 4)
        self.assertLess(loss(r), loss(fixture()))

    def test_incomplete_and_duplicate_attacks_fail(self):
        r = fixture()
        with self.assertRaises(ValueError):
            check(r, True)
        r["per_army"][1] = r["per_army"][0]
        with self.assertRaises(ValueError):
            check(r, False)

    def test_war_prioritizes_worst_counter(self):
        a, b = fixture(), fixture()
        a["mode"] = b["mode"] = "war_cwl"
        for row in a["per_army"]:
            row["three_star_rate"] = .8
        self.assertLess(loss(a), loss(b))

class VariantTests(unittest.TestCase):
    def test_filtered_edits_preserve_heatmap_order_and_independence(self):
        from unittest.mock import patch
        import th17_matchups as m

        def aim(layout, heat):
            layout["buildings"][0]["mode"] = heat

        def ambush(layout, heat, sizes):
            layout["traps"][0]["x"] = heat + sizes["ad"]

        layout = {"buildings": [{"mode": 0}], "traps": [{"x": 0}]}
        source = [dict(id=k, style="test", layout=layout) for k in ("a", "b", "c")]
        with (patch.object(m, "heatmaps", return_value=iter([5, 7, 9])),
              patch.object(m, "aim", side_effect=aim) as aiming,
              patch.object(m, "ambush", side_effect=ambush) as moving,
              patch.object(m, "building_sizes", return_value={"ad": 3}) as sizes):
            results = list(m.variants(source, None, {"b"}))
        self.assertEqual([r["id"] for r in results], ["b-original", "b-aim", "b-traps", "b-both"])
        self.assertEqual([(r["layout"]["buildings"][0]["mode"], r["layout"]["traps"][0]["x"])
                          for r in results], [(0, 0), (7, 0), (0, 10), (7, 10)])
        sizes.assert_called_once()
        aiming.assert_called_once()
        moving.assert_called_once()
        results[-1]["layout"]["traps"][0]["x"] = -1
        self.assertEqual(results[2]["layout"]["traps"][0]["x"], 10)
        self.assertEqual(layout["traps"][0]["x"], 0)
