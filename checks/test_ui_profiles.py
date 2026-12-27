"""An isolated UI hit must agree with the ordinary run, line for line."""
from copy import deepcopy
from pathlib import Path
import unittest

from ui_profiles import addresses, index
from progress import read


class TestUiProfiles(unittest.TestCase):
    def setUp(self):
        # The fixed older run includes both unexercised handlers and aliases.
        self.full = read(Path(__file__).with_name("coverage_48.json"))
        self.local = {
            "rust_tree": "c" * 40,
            "revision": self.full["revision"],
            "compiler": self.full["compiler"],
            "tests": sorted(n for n in self.full["test_names"] if n.startswith("desktop::")),
            "sites": {p: [] for p in addresses(self.full["command_lines"])},
        }

    def test_exact_lines_only(self):
        local = self.local
        self.assertEqual(index(local, self.full)["lines_in_both"], 0)
        for key in local["sites"]:
            local["sites"][key] = [1]
        result = index(local, self.full)
        self.assertEqual(result["lines_in_both"], 122)
        self.assertEqual(len(result["no_contact"]), 24)
        self.assertEqual(result["test_hits"], 1)
        self.assertEqual(len(result["intersection"]), 150)
        self.assertIn("RegisterApplication", result["without_ui"])
        self.assertEqual(result["intersection"]["JOIN_ARROWS"], [])

    def test_different_sources_and_profiles_are_rejected(self):
        for key, value in [("revision", "b" * 40), ("compiler", "different"),
                           ("tests", self.local["tests"][1:]), ("sites", {})]:
            with self.subTest(key=key), self.assertRaises(ValueError):
                index({**self.local, key: value}, self.full)
        first = next(iter(self.local["sites"]))
        for broken in ([True], [0, 0], [1, 0], [-1], [len(self.local["tests"])], "0"):
            local = deepcopy(self.local)
            local["sites"][first] = broken
            with self.subTest(broken=broken), self.assertRaises(ValueError):
                index(local, self.full)


if __name__ == "__main__":
    unittest.main()
