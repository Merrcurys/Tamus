"""Exercise trace validation with synthetic rows, independent of the LLVM run."""
from contextlib import redirect_stdout
from io import StringIO
import unittest

from command_hits import action_groups
from command_traces import find_tests, linked_results, targets_for


class TestProbes(unittest.TestCase):
    def setUp(self):
        groups, tests = action_groups()
        self.sites = []
        self.rows = []
        self.names = {name for name in tests.values() if name}
        keys = [key for key, aliases in groups.items() if len(aliases) == 1 and tests[key]]
        self.first, self.second, self.third, self.fourth, self.fifth = keys[:5]
        self.pair, alias = next(names for names in groups.values()
                                if len(names) == 2 and all(tests[n] for n in names))
        for n, (key, test) in enumerate(tests.items(), 1):
            if test:
                seen = None if key == self.fifth else key in {self.first, self.second, alias}
                isolated = None if key == self.fifth else key in {self.first, self.third, alias}
                self.sites.append(["fixture.rs", n, seen, [[key, test]]])
                self.rows.append([key, "example", test, isolated])

    def analyze(self, rows):
        with redirect_stdout(StringIO()):
            return linked_results(self.sites, self.names, rows)

    def test_only_executable_links_and_one_per_pair(self):
        by_group = self.analyze(self.rows)
        self.assertEqual(set(by_group["both"]), {self.first, self.pair})
        self.assertEqual(by_group["other"], [self.second])
        self.assertEqual(by_group["isolated"], [self.third])
        self.assertIn(self.fourth, by_group["neither"])
        self.assertNotIn(self.fifth, sum(by_group.values(), []))
        measured = targets_for(self.sites)
        observed = {location for locations in measured.values() for location in locations}
        self.assertEqual(len(observed), len(self.sites) - 1)
        found = find_tests(self.sites, {"example": self.names})
        self.assertEqual(set(found), self.names)

    def test_rejects_missing_ambiguous_and_substituted_results(self):
        with self.assertRaises(ValueError):
            find_tests(self.sites, {})
        with self.assertRaises(ValueError):
            find_tests(self.sites, {"one": self.names, "two": self.names})
        with self.assertRaises(ValueError):
            self.analyze(self.rows[:-1])
        with self.assertRaises(ValueError):
            self.analyze(self.rows + [self.rows[0]])
        for key in (self.first, self.fifth):
            changed = [record.copy() for record in self.rows]
            row = next(r for r in changed if r[0] == key)
            if key == self.first:
                row[2] = "unknown"
            else:
                row[3] = True
            with self.assertRaises(ValueError):
                self.analyze(changed)


if __name__ == "__main__":
    unittest.main()
