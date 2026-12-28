"""Reconstruct line counts and reject impossible or mismatched profiles."""
from copy import deepcopy
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

from line_gaps import compare, longest, parse, ranges, tests_checksum
from test_progress import fixture


class TestRanges(unittest.TestCase):
    def test_roundtrip(self):
        for mask in range(256):
            numbers = {p + 1 for p in range(8) if mask & (1 << p)}
            self.assertEqual(parse(ranges(numbers), 8), numbers)
        for text in ("0", "01", "9", "2-1", "5-5", "1-9", "2,2", "1,2", "2-4,4",
                     "5,2", "5,", "1--2", "x", "1, 5", True):
            with self.subTest(text=text), self.assertRaises(ValueError):
                parse(text, 8)
        files = {"sample": {"miss": "1,4-7,10"}, "other": {"miss": ""}}
        self.assertEqual(list(longest(files)),
                         [(1, "sample", 1, 1), (4, "sample", 4, 7), (1, "sample", 10, 10)])

    def test_desktop_overlay_uses_only_distinct_previous_gaps(self):
        from desktop_lines import overlap

        base = dict(rust_tree="a" * 40, system="Linux", arch="x86_64", compiler="rustc")
        path = "rust/desktop/catalog.rs"
        primary = dict(base, files={path: {"hit": "3,5-7", "miss": "2,8-10"}})
        extra = dict(base, files={path: "2-3,6,9-10"})
        files, total, new = overlap(primary, extra)
        self.assertEqual((files, total, new), (primary["files"], 5, {path: {2, 9, 10}}))
        for bad in (dict(extra, rust_tree="b" * 40), dict(base, files={"rust/main.rs": "2"}),
                    dict(base, files={path: "2-10"}), dict(base, files={})):
            with self.subTest(data=bad), self.assertRaises(ValueError):
                overlap(primary, bad)

    def test_main_pass_saves_exact_lines_and_will_not_overwrite_results(self):
        import json
        from line_gaps import save, snapshot

        values = {("rust/main.rs", 12): True, ("rust/main.rs", 11): True,
                  ("rust/main.rs", 9): False, ("rust/second.rs", 3): False}
        with patch("line_gaps.source_tree", return_value="b" * 40), \
                patch("line_gaps.command", return_value="rustc test\n"):
            data = snapshot(values, ["two", "one"], "a" * 40)
        self.assertEqual(data["test_names_sha256"], tests_checksum(["one", "two"]))
        self.assertEqual(data["files"], {
            "rust/main.rs": {"hit": "11-12", "miss": "9"},
            "rust/second.rs": {"hit": "", "miss": "3"},
        })
        with tempfile.TemporaryDirectory() as work:
            output = Path(work) / "lines.json"
            save(output, data)
            with self.assertRaises(FileExistsError):
                save(output, {})
            self.assertEqual(json.loads(output.read_text(encoding="utf-8")), data)

    def test_cross_check(self):
        ref = dict(fixture(), compiler="rustc")
        raw = {k: ref[k] for k in ("revision", "system", "arch", "compiler", "tests")}
        raw["test_names_sha256"] = tests_checksum(ref["test_names"])
        raw["files"] = {}
        with tempfile.TemporaryDirectory() as work, patch("line_gaps.ROOT", Path(work)):
            for name, stats in ref["files"].items():
                path = Path(work) / name
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_bytes(b"\n" * 2100)
                hit = {n for p, n, active, _ in ref["command_lines"] if name == p and active}
                miss = {n for p, n, active, _ in ref["command_lines"] if name == p and active is False}
                hit.update(range(200, 200 + stats["covered"] - len(hit)))
                miss.update(range(1100, 1100 + stats["total"] - stats["covered"] - len(miss)))
                raw["files"][name] = {"hit": ranges(hit), "miss": ranges(miss)}
            self.assertEqual(compare(raw, ref), (1500, 1500, []))
            for field in ("revision", "test_names_sha256", "compiler"):
                with self.subTest(field=field), self.assertRaises(ValueError):
                    compare({**raw, field: "another"}, ref)
            changed = deepcopy(raw)
            changed["files"]["rust/main.rs"].update(hit="1100", miss="1101-2099")
            self.assertEqual(compare(changed, ref), (1501, 1499, [("rust/main.rs", 0, 1)]))
            changed["files"]["rust/main.rs"]["miss"] = "1100-2098"
            with self.assertRaises(ValueError):
                compare(changed, ref)
            changed = deepcopy(raw)
            del changed["files"]["rust/main.rs"]
            with self.assertRaises(ValueError):
                compare(changed, ref)
            changed = deepcopy(ref)
            entry = next(row for row in changed["command_lines"] if row[2] is True)
            entry[2] = False
            with self.assertRaisesRegex(ValueError, "Строка команды"):
                compare(raw, changed)


if __name__ == "__main__":
    unittest.main()
