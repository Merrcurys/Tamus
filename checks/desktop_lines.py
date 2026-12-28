#!/usr/bin/env python3
"""Which missed UI lines does the separate X11/AT-SPI session reach?"""
import argparse
import json
import os
from pathlib import Path
import platform
import re
import subprocess
import tempfile

from line_gaps import longest, parse, ranges
from progress import read
from rust_coverage import ROOT, command, counters, llvm_tools, require
from ui_profiles import clean, source_tree


def profile(binary, raw, dest):
    prof, cov = llvm_tools()
    inputs = sorted(raw.glob("*.profraw"))
    require(inputs and all(p.stat().st_size for p in inputs), "Не собраны профили окна")
    subprocess.run([prof, "merge", "-sparse", *inputs, "-o", dest], check=True)
    by_file = {}
    for (name, line), hits in counters(cov, binary, dest).items():
        if hits and name.startswith("rust/desktop/"):
            by_file.setdefault(name, []).append(line)
    require(by_file, "Не найдены строки интерфейса")
    return {
        "rust_tree": source_tree(), "system": platform.system(), "arch": platform.machine(),
        "compiler": command("rustc", "--version").strip(),
        "files": {name: ranges(numbers) for name, numbers in sorted(by_file.items())},
    }


def collect(path):
    clean()
    before = source_tree()
    require(not path.exists(), "Укажите новый путь для счётчиков окна")
    with tempfile.TemporaryDirectory(prefix="tamus-forms-") as work:
        folder = Path(work).resolve()
        target, raw = folder / "target", folder / "raw"
        raw.mkdir()
        env = dict(os.environ, CARGO_PROFILE_DEV_DEBUG="0", CARGO_INCREMENTAL="0",
                   LLVM_PROFILE_FILE=str(folder / "compile-%m.profraw"))
        # Instrument the application only. Count paths inside rust/desktop/.
        command("cargo", "rustc", "--locked", "--bin", "tamus", "--target-dir", target,
                "--", "-C", "instrument-coverage", "-C", "codegen-units=48", env=env)
        binary = target / "debug/tamus"
        env["LLVM_PROFILE_FILE"] = str(raw / "%p-%m.profraw")
        subprocess.run(["/usr/bin/python3", "-B", "checks/desktop_access.py", binary, "--forms"],
                       check=True, env=env, cwd=ROOT, timeout=240)
        result = profile(binary, raw, folder / "forms.profdata")
    clean()
    require(before == result["rust_tree"], "Изменился исходный код")
    with path.open("x", encoding="utf-8") as file:
        json.dump(result, file, ensure_ascii=False, indent=2)
        file.write("\n")


def overlap(primary, extra):
    for key in ("rust_tree", "system", "arch", "compiler"):
        require(primary[key] == extra[key], f"Разные условия замера · {key}")
    files = {p: d for p, d in primary["files"].items() if p.startswith("rust/desktop/")}
    require(extra["files"] and extra["files"].keys() <= files.keys(), "Неверный список файлов")
    new, total = {}, 0
    for name, body in files.items():
        require(re.fullmatch(r"rust/desktop/(?:[\w-]+/)*[\w-]+\.rs", name),
                "Недопустимый путь к исходному файлу")
        last = len((ROOT / name).read_text(encoding="utf-8").splitlines())
        hit, miss = parse(body["hit"], last), parse(body["miss"], last)
        now = parse(extra["files"].get(name, ""), last)
        require(not hit & miss and now <= (hit | miss), f"Строки разошлись · {name}")
        total += len(now)
        new[name] = now & miss
    return files, total, new


def main():
    parser = argparse.ArgumentParser(description="Сверить пропуски тестов с отдельным прогоном окна")
    parser.add_argument("path", type=Path, help="Счётчики окна")
    mode = parser.add_mutually_exclusive_group(required=True)
    mode.add_argument("--collect", action="store_true", help="Собрать приложение и запустить проверку")
    mode.add_argument("--compare", type=Path, help="Основной замер по строкам")
    args = parser.parse_args()
    if args.collect:
        collect(args.path)
        return
    files, total, new = overlap(read(args.compare), read(args.path))
    print(f"Строк в окне · {total}. Из них пропущено основными тестами · {sum(map(len, new.values()))}")
    for size, name, first, last in sorted(longest(files), key=lambda r: (-r[0], r[1], r[2]))[:5]:
        count = len(new[name].intersection(range(first, last + 1)))
        print(f"{count} из {size} · {name}#L{first}-L{last}")


if __name__ == "__main__":
    main()
