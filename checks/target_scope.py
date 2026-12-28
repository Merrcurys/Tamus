#!/usr/bin/env python3
"""Compare Rust sources named by rustc with the Linux LLVM measurement.

Use --collect on a Linux x64 host with all six Rust targets installed.
Cargo check builds the default Tamus binary and its dependencies without
linking it. Only dep-info for the application crates is used. A file can
contain code gated by cfg, so membership never implies line coverage.
"""
import argparse
from collections import defaultdict
import json
from pathlib import Path
import shlex
import subprocess

from progress import read
from rust_coverage import ROOT, command, require
from ui_profiles import clean, source_tree

HOST = "x86_64-unknown-linux-gnu"
TARGETS = [f"{arch}-{system}" for system in
           ("unknown-linux-gnu", "pc-windows-msvc", "apple-darwin")
           for arch in ("x86_64", "aarch64")]


def tracked(revision):
    return {path for path in command(
        "git", "ls-tree", "-r", "--name-only", revision, "--", "rust"
    ).splitlines() if path.endswith(".rs")}


def sources(messages, target):
    expected = {"rust/lib.rs", "rust/main.rs"}
    if "windows" in target:
        expected.add("rust/winprint/lib.rs")
    found, files = set(), set()
    for message in messages:
        if message["reason"] != "compiler-artifact":
            continue
        entry = Path(message["target"]["src_path"]).resolve()
        if not entry.is_relative_to(ROOT):
            continue
        name = entry.relative_to(ROOT).as_posix()
        if not name.startswith("rust/"):
            continue
        require(name in expected and name not in found, f"Неизвестный или повторный модуль · {name}")
        require(not message["profile"]["test"], "Нужна обычная сборка без тестов")
        metadata, = [Path(p) for p in message["filenames"] if p.endswith(".rmeta")]
        dep = metadata.with_name(metadata.stem.removeprefix("lib") + ".d")
        # First Makefile rule lists this crate's inputs. Rustc may also
        # list included data files and environment variables separately.
        rule = dep.read_text(encoding="utf-8").splitlines()[0]
        _, sep, inputs = rule.partition(": ")
        require(sep, f"Нет списка входных файлов · {dep.name}")
        paths = {i for i in shlex.split(inputs) if i.endswith(".rs")}
        require(name in paths, f"Нет корня модуля · {name}")
        found.add(name)
        files.update(paths)
    require(expected == found, f"Нет данных компилятора · {sorted(expected - found)}")
    return files


def collect():
    clean()
    revision = command("git", "rev-parse", "HEAD").strip()
    require(f"host: {HOST}" in command("rustc", "-vV"), "Замер подготовлен для Linux x64")
    files = tracked(revision)
    target_files = {}
    for target in TARGETS:
        args = ["cargo", "check", "--locked", "--bin", "tamus", "--message-format=json-render-diagnostics"]
        if target != HOST:
            args.extend(["--target", target])
        result = subprocess.run(args, cwd=ROOT, check=True, stdout=subprocess.PIPE, encoding="utf-8")
        used = sources(map(json.loads, result.stdout.splitlines()), target)
        require(used and used <= files, f"Неизвестные исходники · {sorted(used - files)}")
        print(target, len(used), flush=True)
        target_files[target] = used
    groups = defaultdict(list)
    for path in sorted(files):
        groups[tuple(t for t in TARGETS if path in target_files[t])].append(path)
    clean()
    require(command("git", "rev-parse", "HEAD").strip() == revision, "Изменился исходный коммит")
    return {"revision": revision, "rust_tree": source_tree(),
            "compiler": command("rustc", "--version").strip(),
            "groups": [{"targets": list(group), "files": paths} for group, paths in sorted(groups.items())]}


def compare(data, coverage):
    require(data["revision"] == coverage["revision"] and data["compiler"] == coverage["compiler"],
            "Разные коммиты или компиляторы")
    revision = data["revision"]
    require(len(revision) == 40 and all(c in "0123456789abcdef" for c in revision),
            "Нужен полный идентификатор коммита")
    tree = command("git", "rev-parse", revision + ":rust").strip()
    require(tree == data["rust_tree"], "Другое дерево исходников Rust")
    seen = set()
    active = {t: set() for t in TARGETS}
    for group in data["groups"]:
        targets = group["targets"]
        files = set(group["files"])
        require(targets == [t for t in TARGETS if t in targets], "Неверная платформа или повтор")
        require(files and len(files) == len(group["files"]) and not (files & seen),
                "Повтор или пустой список исходников")
        seen.update(files)
        for t in targets:
            active[t].update(files)
    require(seen == tracked(revision), "Состав файлов отличается от коммита")
    require(all({"rust/main.rs", "rust/lib.rs"} <= paths for paths in active.values()), "Нет программы")
    measured = set(coverage["files"])
    require(measured and measured <= active[HOST], "В LLVM есть посторонние файлы")
    used = set.union(*active.values())
    return {
        "tracked": len(seen), "used": len(used), "shared": len(set.intersection(*active.values())),
        "files_by_target": {t: len(paths) for t, paths in active.items()},
        "measured": len(measured), "host_without_counters": sorted(active[HOST] - measured),
        "other_targets_only": sorted(used - active[HOST]), "outside": sorted(seen - used),
    }


def main():
    parser = argparse.ArgumentParser(description="Сверка файлов приложения по данным компилятора")
    parser.add_argument("scope", type=Path, help="Списки файлов по платформам")
    mode = parser.add_mutually_exclusive_group(required=True)
    mode.add_argument("--collect", action="store_true", help="Собрать сведения rustc по шести платформам")
    mode.add_argument("--compare", type=Path, help="Сверить со счётчиками LLVM того же коммита")
    args = parser.parse_args()
    if args.collect:
        require(not args.scope.exists(), "Укажите новый путь для записи")
        data = collect()
        with args.scope.open("x", encoding="utf-8") as file:
            json.dump(data, file, indent=2, ensure_ascii=False)
            file.write("\n")
    else:
        print(json.dumps(compare(read(args.scope), read(args.compare)), ensure_ascii=False, indent=2))


if __name__ == "__main__":
    main()
