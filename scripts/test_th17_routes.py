import unittest

from th17_routes import diversify, elites, risk, validate


def army(th, p, margin=0, name="a", variant=1):
    return dict(army_id=f"{name}-{th}-{variant}", three_star_rate=p, clear_margin=margin,
                tier=f"th{th}_dip" if th > 17 else "th17_war", avg_stars=2+p, avg_destruction=90+10*p)


def report(war, d18, d19, margin=0):
    return dict(per_army=[army(17, war, margin), army(18, d18), army(19, d19)])


def base(x):
    buildings = [dict(key="th", x=x, y=20), dict(key="mono", x=20, y=20)]
    return dict(layout=dict(buildings=buildings), audit=dict(closed_compartments=12))


class RouteTests(unittest.TestCase):
    def test_repeats_then_family_maxima(self):
        a = report(0, 0, 0)
        b = report(1, 0, 0)
        b["per_army"] += [army(17, 0.75, variant=2), army(17, 0, name="b")]
        self.assertEqual(risk([a, b], "war")[:3], (0.75, 0.375, 0.375))

    def test_tie_break_only_rewards_successful_clears(self):
        def score(p, margin):
            return risk([report(p, 0, 0, margin)], "war")
        self.assertLess(score(1, 5), score(1, 60))
        self.assertEqual(score(0, 5), score(0, 60))

    def test_worst_dip_cannot_hide_in_mean(self):
        one = [report(0, 0, 1)]
        both = [report(1, 0.75, 0.75)]
        self.assertLess(risk(both, "cwl"), risk(one, "cwl"))
        self.assertLess(risk(one, "war"), risk(both, "war"))

    def test_preserve_niches_and_both_specialists(self):
        pool = dict(a=base(10), b=base(10), c=base(19))
        self.assertEqual(diversify(list(pool), 2, pool), ["a", "c"])
        archive = dict(a=[report(0, 1, 1)], b=[report(0.25, 1, 1)], c=[report(1, 0, 0)])
        self.assertEqual(elites(pool, archive, 2), ["a", "c"])

    def test_alignment_budget_roster_and_mode_are_enforced(self):
        row = dict(id="a", mode="war_cwl", eval_seeds=2,
                   per_army=[army(t, 0, name=str(i)) for t, n in [(17, 8), (18, 4), (19, 4)]
                             for i in range(n)])
        batch = [dict(id="a")]
        self.assertEqual(validate(batch, [row], "pilot"), {"a": row})
        with self.assertRaises(ValueError):
            validate(batch * 2, [row, row], "pilot")
        with self.assertRaises(ValueError):
            validate(batch, [row], "confirm")
        for change in [dict(id="b"), dict(mode="ranked"), dict(eval_seeds=9),
                       dict(per_army=row["per_army"][:-1] + [row["per_army"][-2]])]:
            with self.assertRaises(ValueError):
                validate(batch, [dict(row, **change)], "pilot")
