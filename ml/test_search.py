"""Small checks for label integrity and visibility. Run with unittest discovery."""
import unittest

import numpy as np
import torch

from coevolve import extract_targets
from models import FULL_CHANNELS, SIDE, VisibleScoutAttackerNet, propose_neural_attacks, scout_input, spearman_rho


class SearchTests(unittest.TestCase):
    def test_army_labels_fail_closed(self):
        for roster in (["a"], ["a", "a"], ["a", "unknown"]):
            row = {"mode": "war_cwl", "per_army": [{"army_id": name} for name in roster]}
            with self.assertRaises(ValueError):
                extract_targets([row], ["a", "b"])

    def test_scout_cannot_use_hidden_channels_or_random_tempo(self):
        torch.manual_seed(4)
        net = VisibleScoutAttackerNet(num_armies=1)
        layouts = np.zeros((2, FULL_CHANNELS, SIDE, SIDE), dtype=np.float32)
        layouts[1, 32:] = 1.0
        layouts[1, 33] = 0.0
        np.testing.assert_array_equal(*scout_input(layouts))
        hints = propose_neural_attacks(net, layouts, ["sample"], torch.device("cpu"))
        self.assertAlmostEqual(hints[0][0]["entry_angle_rad"], hints[1][0]["entry_angle_rad"], places=5)
        self.assertEqual(hints[0][0]["tempo_scale"], 1.0)

    def test_scout_sees_giga_but_no_tesla(self):
        layouts = np.zeros((1, FULL_CHANNELS, SIDE, SIDE), dtype=np.float32)
        layouts[0, 32, 1, 1] = 1
        layouts[0, 33, 2:4, 3:5] = 1
        public = scout_input(layouts)
        self.assertEqual(public.sum(), 4)
        np.testing.assert_array_equal(public[0, -1], layouts[0, 33])

    def test_average_ranks_for_ties(self):
        x = np.array([1, 1, 2, 2])
        self.assertAlmostEqual(spearman_rho(x, x[::-1]), -1.0)
