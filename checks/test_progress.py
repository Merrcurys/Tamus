"""Cross-check all totals without a JDK, cargo, Git or compiled code."""
from contextlib import redirect_stdout
from copy import deepcopy
from io import StringIO
from pathlib import Path
import tempfile
import unittest

from command_hits import action_groups
from progress import display, read, summarize


def fixture():
    groups, tests = action_groups()
    paths = ["rust/project.rs", "rust/desktop/test.rs", "rust/main.rs"]
    by_file = {path: {"covered": n, "total": 1000} for path, n in zip(paths, [900, 600, 0])}
    names = sorted({"example::" + name for name in tests.values() if name})
    flat = [(key, name) for key, name in tests.items() if name]
    single = [k for k, keys in groups.items() if len(keys) == 1 and tests[k]]
    pair = next(keys for keys in groups.values() if len(keys) == 2 and all(tests[k] for k in keys))
    hit = {single[0], pair[1]}
    picked = {single[1], pair[1]}
    rows = []
    sites = []
    for n, (key, name) in enumerate(flat, 1):
        active = None if key == single[2] else key in hit
        linked = None if key == single[2] else key in picked
        sites.append([paths[1], n, active, [[key, name]]])
        rows.append([key, "example", "example::" + name, linked])
    return {
        "revision": "a" * 40, "system": "Linux", "arch": "x86_64",
        "tests": len(names), "test_names": names, "files": by_file,
        "command_lines": sites, "command_tests": rows,
    }


class TestReport(unittest.TestCase):
    def test_new_controls_match_the_previous_misses_and_have_real_unique_tests(self):
        from control_paths import controls, mapping, results
        from port_status import Evidence, ROOT
        from rust_coverage import command_lines

        old = summarize(read(ROOT / "checks/coverage_48.json"))
        tests = mapping()
        self.assertEqual(set(old["without_hit"]), set(tests))
        evidence = Evidence(None)
        with redirect_stdout(StringIO()):
            sites = command_lines({}, sorted(evidence.tests))
        for test in set(tests.values()):
            self.assertEqual(len(evidence.tests[test]), 1)
            self.assertTrue(evidence.tests[test][0].startswith("rust/desktop/"))
        chosen = controls(sites)
        self.assertEqual(sum(len(pairs) for _, _, _, pairs in chosen), len(tests))
        names = {f"desktop::test::{name}" for name in tests.values()}
        records = [[k, "desktop", "desktop::test::" + name, True] for k, name in tests.items()]
        with self.assertRaises(ValueError):
            results(sites, names, records)
        for site in sites:
            site[2] = True
        self.assertEqual(set(results(sites, names, records)["confirmed"]), set(tests))
        for invalid in [records[:-1], records + records[:1], [["unknown", *records[0][1:]]] + records[1:]]:
            with self.assertRaises(ValueError):
                results(sites, names, invalid)
        # A miss in either profile is enough. An uninstrumented location
        # must not be dropped from this fixed set of actions.
        use = [site for site in sites if any(pair[0] in tests for pair in site[3])]
        use[0][2] = False
        records[0][3] = None
        records[-1][3] = False
        result = results(sites, names, records)
        self.assertEqual(result["unmeasured"], [records[0][0]])
        for key in [records[0][0], records[-1][0], *(k for k, _ in use[0][3] if k in tests)]:
            self.assertIn(key, result["missing"])
        self.assertEqual(len(result["confirmed"]) + len(result["missing"]), len(tests))

    def test_current_commands_have_unambiguous_links_to_handlers_and_tests(self):
        from port_status import Evidence, ROOT
        from rust_coverage import command_lines

        _, tests = action_groups()
        evidence = Evidence(None)
        documents = {}
        # Check both implementation and test links on disk. A synthetic
        # empty counter set lets this run on hosts without llvm-tools.
        with redirect_stdout(StringIO()):
            sites = command_lines({}, sorted(evidence.tests))
        bound = {key: name for _, _, _, pairs in sites for key, name in pairs}
        self.assertEqual(bound, {k: t for k, t in tests.items() if t})
        for path, prefix in [("PORTING.md", "| ["), ("ACTIONS.md", "| `")]:
            for line in (ROOT / path).read_text(encoding="utf-8").splitlines():
                if not line.startswith(prefix):
                    continue
                key = line[len(prefix):].split("]" if prefix.endswith("[") else "`", 1)[0]
                if key in bound:
                    self.assertNotIn(key, documents)
                    documents[key] = line
        self.assertEqual(set(documents), set(bound))
        for key, test in bound.items():
            self.assertTrue(documents[key].endswith(" | " + evidence.link(test) + " |"), key)

    def test_six_changes_require_every_distinct_named_test_in_the_same_run(self):
        from port_status import Evidence, ROOT
        from progress import WINDOW_CHANGES, window_checks

        names = [name for cases in WINDOW_CHANGES.values() for name in cases]
        self.assertEqual((len(WINDOW_CHANGES), len(names), len(set(names))), (6, 19, 19))
        evidence = Evidence(None)
        for test in names:
            evidence.link(test.split("::")[-1])
        snapshot = read(ROOT / "checks/coverage_51.json")
        results = summarize(snapshot)["window_checks"]
        self.assertEqual(results["changes"]["hit"], 6)
        self.assertEqual(results["tested"]["hit"], 19)
        self.assertEqual(results["missing"], {})
        first, second = names[:2]
        smaller = window_checks(names[2:] + ["another::" + first, second + "_short"])
        self.assertEqual(smaller["changes"]["hit"], 5)
        self.assertEqual(smaller["tested"]["hit"], 17)
        self.assertEqual(list(smaller["missing"].values()), [[first, second]])

    def test_matched_profiles_respect_exact_markers_and_never_count_two_aliases_twice(self):
        from progress import matched_actions

        groups = {"A": ("A", "B"), "C": ("C",), "D": ("D", "E"), "F": ("F",)}
        rows = [["A", "example", "a", False], ["B", "example", "b", True],
                ["C", "example", "c", False], ["D", "example", "d", True],
                ["E", "example", "e", False], ["F", "example", "f", None]]
        # Only the second alias for D is reached by the full suite. The first
        # alias is reached in isolation. That is not the same source address.
        sites = [["src.rs", i, hit, [[name, name.lower()]]]
                 for i, (name, hit) in enumerate(zip("ABCDEF", [True, True, True, False, True, None]), 1)]
        measured = set("ACD")
        self.assertEqual(matched_actions(groups, measured, sites, rows, ["A", "B", "C", "D"]), {
            "primary": ["A"], "additional": ["C"], "missing": ["D"],
        })
        self.assertEqual(matched_actions(groups, measured, sites, rows, ["E"])["additional"], ["D"])
        with self.assertRaises(ValueError):
            matched_actions(groups, measured | {"unknown"}, sites, rows, [])

    def test_explicit_control_tests_are_not_reported_as_missing_in_the_same_run(self):
        from port_status import ROOT

        result = summarize(read(ROOT / "checks/coverage_52.json"))
        matched = result["matched_actions"]
        self.assertEqual(result["matched"], {
            "hit": 74, "total": 156, "percent": 47.44, "remaining": 82,
        })
        self.assertEqual(len(matched["primary"]), 49)
        self.assertEqual(set(matched["additional"]), set(result["control_results"]["confirmed"]))
        self.assertFalse(set(matched["additional"]) & set(matched["missing"]))
        self.assertEqual(set(matched["missing"]) | set(matched["additional"]), set(result["groups"]["other"]))
        output = StringIO()
        with redirect_stdout(output):
            display(result, True)
        for key in matched["missing"]:
            self.assertIn(f"  {key} · ", output.getvalue())
        for key in matched["additional"]:
            self.assertNotIn(f"  {key} · ", output.getvalue())

    def test_denominators_and_aliases_remain_separate(self):
        data = fixture()
        groups, tests = action_groups()
        defined = sum(all(tests[k] for k in keys) for keys in groups.values())
        output = StringIO()
        with redirect_stdout(output):
            report = summarize(data)
        self.assertEqual(output.getvalue(), "")
        self.assertEqual(report["lines"], {
            "hit": 1500, "total": 3000, "percent": 50, "remaining": 1500,
        })
        self.assertEqual(sum(report["remaining_by_file"].values()), 1500)
        self.assertEqual(report["actions"]["total"], len(groups))
        self.assertEqual(report["actions"]["hit"], defined)
        self.assertEqual(report["command_lines"]["total"], defined - 1)
        self.assertEqual(report["command_lines"]["hit"], 2)
        self.assertEqual(report["isolated"]["hit"], 2)
        counts = {k: len(v) for k, v in report["groups"].items()}
        self.assertEqual(counts, {"both": 1, "other": 1, "isolated": 1, "neither": defined - 4})
        with redirect_stdout(output):
            display(report, True)
        self.assertIn("rust/desktop/test.rs#L", output.getvalue())
        self.assertIn("Регистрация демоверсии", output.getvalue())
        self.assertEqual(set(report["descriptions"]), set(groups))
        del data["command_tests"]
        self.assertNotIn("isolated", summarize(data))

    def test_different_revisions_preserve_the_original_test_binding(self):
        _, old = action_groups("6103f89da82f223c4f3e5160e84b2dcb4874f542")
        _, now = action_groups()
        self.assertIn("pointer_motion", old["FUNCTION_MOVE"])
        self.assertIn("transfers_the_process", now["FUNCTION_MOVE"])
        old_data = fixture()
        old_data["revision"] = "6103f89da82f223c4f3e5160e84b2dcb4874f542"
        with self.assertRaises(ValueError):
            summarize(old_data)

    def test_rejects_bad_totals_and_incomplete_proof(self):
        source = fixture()
        for change in (
            lambda d: d.update(revision="truncated"),
            lambda d: d.update(tests=True),
            lambda d: d["files"]["rust/main.rs"].update(covered=1001),
            lambda d: d["files"]["rust/desktop/test.rs"].update(covered=0),
            lambda d: d["files"]["rust/main.rs"].update(total=-1),
            lambda d: d["files"].pop("rust/main.rs"),
            lambda d: d["test_names"].pop(),
            lambda d: d["command_lines"].pop(),
            lambda d: d["command_tests"].pop(),
            lambda d: d["command_lines"][0].__setitem__(0, "rust/absent.rs"),
        ):
            edited = deepcopy(source)
            change(edited)
            with self.assertRaises(ValueError):
                summarize(edited)
        with tempfile.TemporaryDirectory() as folder:
            path = Path(folder) / "counts.json"
            path.write_text('{"files": {}, "files": {}}', encoding="utf-8")
            with self.assertRaises(ValueError):
                read(path)


if __name__ == "__main__":
    unittest.main()
