"""An extra hit may explain an uncovered change. It cannot change the denominator."""
import unittest

from xml_paths import positions, summary


class XmlPaths(unittest.TestCase):
    def test_only_new_hits_in_previously_missed_changes(self):
        points = {("rust/main.rs", 1): 2, ("rust/main.rs", 2): 0, ("rust/main.rs", 3): 5}
        gaps = {("rust/main.rs", 2), ("rust/main.rs", 3)}
        self.assertEqual(summary(points, gaps, set(points)), [("rust/main.rs", 3)])
        self.assertEqual(summary(points, set(), set(points)), [])
        self.assertEqual(len(gaps), 2)

    def test_same_size_but_different_executable_lines(self):
        original = {("rust/main.rs", 1), ("rust/main.rs", 2)}
        changed = {("rust/main.rs", 1): 1, ("rust/main.rs", 3): 1}
        with self.assertRaisesRegex(ValueError, "Список измеримых"):
            summary(changed, set(), original)
        with self.assertRaisesRegex(ValueError, "вне исходного"):
            summary(changed, original, set(changed))

    def test_expands_lines_in_each_file_independently(self):
        data = {"rust/lib.rs": {"hit": "1", "miss": "2"},
                "rust/main.rs": {"hit": "1-3", "miss": ""}}
        self.assertEqual(len(positions(data, ("hit", "miss"))), 5)
        self.assertEqual(positions(data, ("miss",)), {("rust/lib.rs", 2)})

    def test_duplicate_or_unknown_positions(self):
        with self.assertRaisesRegex(ValueError, "дважды"):
            positions({"rust/main.rs": {"hit": "1-3", "miss": "2"}}, ("hit", "miss"))
        with self.assertRaisesRegex(ValueError, "путь"):
            positions({"rust/../Cargo.toml": {"miss": "1"}}, ("miss",))
        with self.assertRaisesRegex(ValueError, "диапазон|Диапазон"):
            positions({"rust/lib.rs": {"miss": "9999999"}}, ("miss",))


if __name__ == "__main__":
    unittest.main()
