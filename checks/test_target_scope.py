"""Cross-check rustc file lists without cross-compiling the application."""
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

from target_scope import ROOT, HOST, TARGETS, compare, sources


class TargetScope(unittest.TestCase):
    def test_dep_info_is_for_the_binary_not_its_tests_or_data(self):
        with tempfile.TemporaryDirectory() as folder:
            def message(name, root, inputs):
                file = Path(folder) / name / (name + "-id.rmeta")
                file.parent.mkdir()
                dep = file.with_name(name.removeprefix("lib") + "-id.d")
                dep.write_text(f"{dep}: {root} {inputs} rust/base.rsf\n\n# env-dep:VALUE=test.rs\n",
                               encoding="utf-8")
                return dict(reason="compiler-artifact", target={"src_path": str(ROOT / root)},
                            filenames=[str(file)], profile={"test": False})
            lib = message("libtamus", "rust/lib.rs", "rust/core.rs")
            app = message("tamus", "rust/main.rs", "rust/ui.rs")
            inputs = [lib, app, {"reason": "build-finished"}]
            self.assertEqual(sources(inputs, HOST),
                             {"rust/lib.rs", "rust/core.rs", "rust/main.rs", "rust/ui.rs"})
            with self.assertRaisesRegex(ValueError, "Нет данных компилятора"):
                sources(inputs, "x86_64-pc-windows-msvc")
            with self.assertRaisesRegex(ValueError, "повторный модуль"):
                sources(inputs + [app], HOST)
            app["profile"]["test"] = True
            with self.assertRaisesRegex(ValueError, "без тестов"):
                sources(inputs, HOST)

    @patch("target_scope.command", return_value="b" * 40)
    @patch("target_scope.tracked", return_value={"rust/main.rs", "rust/lib.rs", "rust/print.rs", "rust/test.rs"})
    def test_other_platform_is_distinct_from_a_missing_counter(self, _files, _git):
        windows = [name for name in TARGETS if "windows" in name]
        groups = [{"targets": TARGETS, "files": ["rust/main.rs", "rust/lib.rs"]},
                  {"targets": windows, "files": ["rust/print.rs"]},
                  {"targets": [], "files": ["rust/test.rs"]}]
        data = dict(revision="a" * 40, compiler="rustc", rust_tree="b" * 40, groups=groups)
        coverage = dict(revision=data["revision"], compiler="rustc", files={"rust/main.rs": {}})
        actual = compare(data, coverage)
        self.assertEqual(actual["shared"], 2)
        self.assertEqual(actual["host_without_counters"], ["rust/lib.rs"])
        self.assertEqual(actual["other_targets_only"], ["rust/print.rs"])
        self.assertEqual(actual["outside"], ["rust/test.rs"])
        with self.assertRaisesRegex(ValueError, "посторонние"):
            compare(data, dict(coverage, files={"rust/print.rs": {}}))
        with self.assertRaisesRegex(ValueError, "Разные коммиты"):
            compare(data, dict(coverage, revision="c" * 40))
        groups[-1]["files"].append("rust/lib.rs")
        with self.assertRaisesRegex(ValueError, "Повтор"):
            compare(data, coverage)


if __name__ == "__main__":
    unittest.main()
