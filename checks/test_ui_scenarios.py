"""Cross-check selected action names against the frozen baseline."""
import unittest

from progress import read, summarize
from ui_scenarios import assignments, baseline, find_matches, ROOT


class TestUiScenarios(unittest.TestCase):
    def test_require_the_named_test_on_the_same_measured_line(self):
        names = {"open": ("selected", "Карточка открыта")}
        info = {"references": {"open": ["x", "y"]}}
        data = {"tests": ["desktop::selected", "desktop::other"],
                "sites": {"x": [1], "y": [0]}}
        ordinary = {"x": True, "y": False}

        def seen():
            return find_matches(names, info, data, ordinary)["open"]["matched"]

        self.assertEqual(seen(), [])
        ordinary["y"] = None
        self.assertEqual(seen(), [])
        ordinary["y"] = True
        self.assertEqual(seen(), ["y"])
        data["sites"]["x"] = [0, 1]
        self.assertEqual(seen(), ["x", "y"])
        data["sites"]["x"] = None
        self.assertEqual(seen(), ["y"])
        data["tests"].append("desktop::dialog::selected")
        with self.assertRaises(ValueError):
            seen()
        data["tests"] = ["desktop::other"]
        with self.assertRaises(ValueError):
            seen()

    def test_do_not_silently_replace_a_test_or_omit_an_expectation(self):
        for value in ("@test\nopen|первый\nopen|второй", "@test\nopen|", "open|текст",
                      "@\nopen|текст", "@bad name\nopen|текст", "@test\nopen|a|b"):
            with self.subTest(value=value), self.assertRaises(ValueError):
                assignments(value)

    def test_frozen_selection_before_the_new_measurement(self):
        old = read(ROOT / "coverage_54.json")
        data = read(ROOT / "ui_profiles_54.json")
        all_names = baseline()
        self.assertEqual(len(all_names), 82)
        existing = {s.rsplit("::", 1)[-1] for s in data["tests"]}
        reused = {k: v for k, v in all_names.items() if v[0] in existing}
        self.assertEqual(sorted(all_names.keys() - reused.keys()), sorted([
            "PAGE_SETUP", "DFDS_ROLE_COPY_VISUAL", "OPEN_TAB", "SET_TRANSPARENT_ARROW_TEXT",
            "Action.AddLabel", "Action.ChartPreferences", "Action.CreateElementList",
        ]))
        ordinary = {f"{p}#L{n}": hit for p, n, hit, _ in old["command_lines"]}
        checked = find_matches(reused, summarize(old), data, ordinary)
        self.assertEqual([k for k, v in checked.items() if not v["matched"]], [])


if __name__ == "__main__":
    unittest.main()
