#!/usr/bin/env python3
"""Check whether the four XML fixtures reach any lines missed in the patch.

This is separate from the main test run. CLI and window counters are never
merged. Both must describe the same lines as the original application binary.
"""
import argparse
import os
from pathlib import Path
import platform
import re
import subprocess
import tempfile

from line_gaps import changed, parse
from progress import read
from rust_coverage import ROOT, command, counters, llvm_tools, require
from ui_profiles import clean, source_tree


def positions(data, groups):
    result = set()
    for path, entry in data.items():
        require(re.fullmatch(r"rust/(?:[\w-]+/)*[\w-]+\.rs", path), "Неверный путь к файлу")
        last = len((ROOT / path).read_text(encoding="utf-8").splitlines())
        for key in groups:
            points = {(path, line) for line in parse(entry[key], last)}
            require(not result & points, f"Строки подсчитаны дважды · {path}")
            result.update(points)
    return result


def build(work):
    wrapper = work / "cov-compiler"
    wrapper.write_text('#!/bin/sh\nexec "$@" -C instrument-coverage\n', encoding="utf-8")
    wrapper.chmod(0o700)
    env = dict(os.environ, RUSTC_WORKSPACE_WRAPPER=str(wrapper), CARGO_INCREMENTAL="0",
               LLVM_PROFILE_FILE=str(work / "compile-%m.profraw"), CARGO_PROFILE_DEV_DEBUG="0",
               CARGO_PROFILE_DEV_CODEGEN_UNITS="48")
    command("cargo", "build", "--locked", "--bin", "tamus", "--target-dir", work / "build", env=env)
    binary = work / "build/debug/tamus"
    # desktop_access invokes only report-links and the four GUI editors here.
    # Record one file per process and keep the two kinds of profiles apart.
    launch = work / "launch"
    launch.write_text(
        '#!/bin/sh\nset -eu\n'
        'role=ui\n[ "$1" != "report-links" ] || role=cli\n'
        'export LLVM_PROFILE_FILE="$PROFILE_DIR/$role-%p-%m.profraw"\n'
        'exec "$PROGRAM" "$@"\n', encoding="utf-8")
    launch.chmod(0o700)
    subprocess.run(["/usr/bin/python3", "-B", "checks/desktop_access.py", "--templates", launch],
                   cwd=ROOT, timeout=240, check=True,
                   env=dict(os.environ, PROFILE_DIR=str(work), PROGRAM=str(binary)))
    return binary


def summary(data, gaps, full):
    require(set(data) == full, "Список измеримых строк отличается от основного замера")
    require(gaps <= full, "Есть пропуски вне исходного замера")
    return sorted(key for key in gaps if data[key] > 0)


def verify(lines, base):
    clean()
    prof, cov = llvm_tools()
    require(source_tree() == lines["rust_tree"] and lines["system"] == platform.system()
            and lines["arch"] == platform.machine()
            and lines["compiler"] == command("rustc", "--version").strip(),
            "Для сравнения нужны те же исходники, платформа и компилятор")
    patch = changed(lines, base)
    full = positions(lines["files"], ("hit", "miss"))
    gaps = positions(patch, ("miss",))
    covered = sum(r["covered"] for r in patch.values())
    total = sum(r["total"] for r in patch.values())
    require(total == covered + len(gaps), "Разошлось число изменённых строк")
    print(f"Основной замер · выполнено {covered} из {total} изменённых строк", flush=True)
    with tempfile.TemporaryDirectory(prefix="tamus-xml-") as directory:
        work = Path(directory).resolve()
        binary = build(work)
        for group, label in (("ui", "Окно"), ("cli", "Команда report-links")):
            raw = sorted(work.glob(f"{group}-*.profraw"))
            require(len(raw) == 4 and all(p.stat().st_size for p in raw), f"Нужны четыре профиля · {label}")
            dest = work / f"{group}.profdata"
            subprocess.run([prof, "merge", "-sparse", *raw, "-o", dest], check=True)
            data = counters(cov, binary, dest)
            hits = summary(data, gaps, full)
            print(f"{label} · дополнительно выполнено {len(hits)} из {len(gaps)}")
            for path, line in hits:
                print(f"  {path} · {line}")
    clean()
    require(source_tree() == lines["rust_tree"], "Изменились исходники при проверке")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description="Сверить пропуски в изменениях по XML на четырёх копиях")
    parser.add_argument("lines", type=Path, help="Счётчики строк исходного прогона")
    parser.add_argument("--since", required=True, help="Полный идентификатор предыдущего коммита")
    args = parser.parse_args()
    verify(read(args.lines), args.since)
