import unittest
from datetime import date

from replay_review import PATCH, classify, observations, timing


class ReplayReviewTests(unittest.TestCase):
    today = date(2026, 12, 11)

    def setUp(self):
        self.hit = dict(video="abcdefghijk", published="2026-12-10", event="example",
                        attacker=18, defender=17, mode="cwl", count=5, held="Root Rider",
                        army="ground", note="", stars=3,
                        frames=[[23, 138, 13, 5], [33, 108, 38, 0], [81, 45, 100, 0]])

    def test_recent_upload_cannot_refresh_an_old_battle(self):
        self.assertEqual(classify(self.hit, PATCH, self.today), "battle date unverified")
        self.hit.update(battle_date="2026-11-15", date_evidence="war log", tiers_verified=True)
        self.assertEqual(classify(self.hit, PATCH, self.today), "expired")
        self.hit.update(battle_date="2026-12-08")
        self.assertEqual(classify(self.hit, PATCH, self.today), "dated example")
        self.hit.update(defender=19)
        self.assertEqual(classify(self.hit, PATCH, self.today), "context only")

    def test_rolling_window(self):
        report = observations([self.hit], date(2027, 1, 10), PATCH)
        self.assertIn("No recent examples.", report)

    def test_live_clock_survives_video_edits(self):
        self.assertEqual(timing(self.hit)[1], "after 42s and by 72s")
        self.hit["frames"][1][1] = 150
        with self.assertRaises(ValueError):
            timing(self.hit)

    def test_duplicate_segments_are_rejected(self):
        with self.assertRaises(ValueError):
            observations([self.hit, dict(self.hit, event="other")], self.today, PATCH)
