#!/usr/bin/env python3
"""Record LLVM line ranges from the main run or a repeat. Check against file totals."""
import argparse
from hashlib import sha256
import json
from pathlib import Path
import platform
import re
import tempfile

from progress import read, summarize
from rust_coverage import ROOT, combine, command, llvm_tools, prepare, require, run_tests
from ui_profiles import clean, source_tree


def ranges(numbers):
    spans = []
    for number in sorted(numbers):
        if spans and spans[-1][1] == number - 1:
            spans[-1][1] = number
        else:
            spans.append([number, number])
    return ",".join(f"{a}-{b}" if b != a else str(a) for a, b in spans)


def tests_checksum(names):
    return sha256("\n".join(sorted(names)).encode()).hexdigest()


def measure():
    clean()
    llvm_tools()
    revision = command("git", "rev-parse", "HEAD").strip()
    with tempfile.TemporaryDirectory(prefix="tamus-lines-") as directory:
        work = Path(directory).resolve()
        binaries = prepare(work)
        names = run_tests(binaries, work / "raw", {})
        lines = combine(work / "raw", binaries, work / "tamus.profdata")
    clean()
    require(revision == command("git", "rev-parse", "HEAD").strip(), "Изменился коммит")
    return snapshot(lines, names, revision)


def snapshot(lines, names, revision):
    files = {}
    for (name, line), covered in lines.items():
        row = files.setdefault(name, {"hit": [], "miss": []})
        row["hit" if covered else "miss"].append(line)
    return {
        "revision": revision, "rust_tree": source_tree(),
        "system": platform.system(), "arch": platform.machine(),
        "compiler": command("rustc", "--version").strip(),
        "tests": len(names), "test_names_sha256": tests_checksum(names),
        "files": {name: {key: ranges(items) for key, items in data.items()}
                  for name, data in sorted(files.items())},
    }


def collect(path):
    require(not path.exists(), "Укажите новый путь для счётчиков")
    save(path, measure())


def save(path, result):
    with path.open("x", encoding="utf-8") as file:
        json.dump(result, file, indent=2, ensure_ascii=False)
        file.write("\n")
    print(f"Файлов в замере · {len(result['files'])}")


def parse(text, last):
    require(isinstance(text, str), "Нужна строка с диапазонами")
    result = set()
    previous = 0
    for part in text.split(",") if text else ():
        match = re.fullmatch(r"([1-9][0-9]{0,7})(?:-([1-9][0-9]{0,7}))?", part)
        require(match, "Ошибка в записи диапазона")
        a, b = int(match[1]), int(match[2] or match[1])
        require(1 <= a <= b <= last, "Диапазон вне исходного файла")
        require(not result or a > previous + 1, "Нарушен порядок диапазонов")
        previous = b
        result.update(range(a, b + 1))
    require(text == ranges(result), "Нужна краткая запись диапазонов")
    return result


def compare(data, coverage):
    report = summarize(coverage)
    for field in ("revision", "system", "arch", "compiler", "tests"):
        require(data[field] == coverage[field], f"Замеры различаются · {field}")
    require(data["test_names_sha256"] == tests_checksum(coverage["test_names"]),
            "Наборы тестов различаются")
    require(data["files"].keys() == coverage["files"].keys(), "Списки файлов различаются")
    hits, misses, differences = set(), set(), []
    for path, stats in coverage["files"].items():
        last = len((ROOT / path).read_text(encoding="utf-8").splitlines())
        entries = data["files"][path]
        executed = parse(entries["hit"], last)
        gaps = parse(entries["miss"], last)
        require(not executed & gaps, f"Наложение диапазонов · {path}")
        require(len(executed) + len(gaps) == stats["total"], f"Разное число строк · {path}")
        hits.update((path, n) for n in executed)
        misses.update((path, n) for n in gaps)
        if len(executed) != stats["covered"]:
            differences.append((path, stats["covered"], len(executed)))
    for path, line, covered, _ in coverage["command_lines"]:
        key = (path, line)
        mark = True if key in hits else False if key in misses else None
        require(mark is covered, f"Строка команды расходится · {path}#{line}")
    total = report["lines"]["total"]
    require(total == len(hits) + len(misses), "Разошлось общее число строк")
    return len(hits), len(misses), differences


def longest(files):
    for name, info in files.items():
        for span in filter(None, info["miss"].split(",")):
            start, _, end = span.partition("-")
            first, last = int(start), int(end or start)
            yield (last + 1 - first, name, first, last)


def new_positions(diff, amount):
    """Read only the new side of zero-context Git hunks. Check against --numstat."""
    numbers = set()
    for line in diff.split("\n"):
        if not line.startswith("@@"):
            continue
        header = re.match(r"^@@ -[0-9]+(?:,[0-9]+)? \+([0-9]+)(?:,([0-9]+))? @@", line)
        require(header, "Непонятный заголовок изменения Git")
        start = int(header[1])
        size = int(header[2] or 1)
        require((start > 0 or size == 0) and size <= amount, "Некорректный диапазон Git")
        numbers.update(range(start, start + size))
    require(len(numbers) == amount, "Строки разницы Git расходятся с --numstat")
    return numbers


def changed(data, base):
    """Coverage of added and replaced Rust lines. A rename counts as a new file."""
    target = data["revision"]
    for sha in (base, target):
        require(re.fullmatch(r"[a-f0-9]{40}", sha), "Укажите полный SHA коммита")
    tree = command("git", "rev-parse", target + ":rust").strip()
    require(tree == data["rust_tree"] == source_tree(), "Выберите исходники измеренной версии")
    args = ("git", "diff", "--no-ext-diff", "--no-textconv", "--no-renames", "--no-color",
            "--diff-algorithm=myers", "--no-indent-heuristic", "--inter-hunk-context=0")
    diff = command(*args, "--numstat", "-z", base, target, "--", "rust/")
    subset = {}
    for entry in filter(None, diff.split("\0")):
        amount, _, path = entry.split("\t", 2)
        if not path.endswith(".rs") or amount == "0":
            continue
        require(amount.isdecimal(), f"Ожидался текстовый файл · {path}")
        patch = command(*args, "--unified=0", base, target, "--", ":(literal)" + path)
        numbers = new_positions(patch, int(amount))
        counts = data["files"].get(path, {"hit": "", "miss": ""})
        length = len(command("git", "show", target + ":" + path).splitlines())
        require(max(numbers) <= length, f"Строка вне исходного файла · {path}")
        hit = parse(counts["hit"], length) & numbers
        miss = parse(counts["miss"], length) & numbers
        subset[path] = dict(miss=ranges(miss), added=len(numbers),
                            covered=len(hit), total=len(hit) + len(miss))
    return subset


def show_changes(files):
    added = hit = measured = 0
    for path, row in sorted(files.items()):
        n, m = row["covered"], row["total"]
        hit += n
        measured += m
        added += row["added"]
        print(f"  {path} · {n} из {m} со счётчиком, изменено строк {row['added']}")
    share = f"{100 * hit / measured:.2f}%".replace(".", ",") if measured else "нет счётчиков"
    print(f"Новые и заменённые строки Rust · {added}, без счётчика {added - measured}")
    print(f"Покрытие изменений · {hit} из {measured} со счётчиком · {share}")


def main():
    parser = argparse.ArgumentParser(description="Сверить исполненные строки с отчётом по файлам")
    parser.add_argument("path", type=Path, help="Построчный замер")
    mode = parser.add_mutually_exclusive_group(required=True)
    mode.add_argument("--collect", action="store_true", help="Собрать и выполнить тесты")
    mode.add_argument("--compare", type=Path, help="Сверить с общим отчётом LLVM")
    parser.add_argument("--since", metavar="SHA", help="Только правки строк Rust относительно коммита")
    parser.add_argument("--file", help="Показать все пропуски в выбранном файле Rust")
    parser.add_argument("--top", type=int, default=10, help="Число непрерывных участков")
    args = parser.parse_args()
    if args.collect:
        if args.file or args.since is not None:
            parser.error("Для выбора строк укажите --compare")
        collect(args.path)
        return
    if args.top < 0:
        parser.error("Число участков не может быть отрицательным")
    data = read(args.path)
    coverage = read(args.compare)
    executed, missed, differences = compare(data, coverage)
    files = data["files"]
    total = len(files)
    print(f"Построчный замер · выполнено {executed}, без попаданий {missed}")
    print(f"Совпали счётчики файлов · {total - len(differences)} из {total}")
    for path, expected, actual in differences:
        print(f"  {path} · в сводке {expected}, в диапазонах {actual}")
    if args.since is not None:
        require(not differences, "Перед оценкой изменений проверьте счётчики файлов")
        files = changed(data, args.since)
    if args.file:
        if args.file not in files:
            parser.error("Файл не найден в выбранных строках")
        print(f"{args.file} · {files[args.file]['miss'] or 'пропусков нет'}")
        files = {args.file: files[args.file]}
    if args.since is not None:
        show_changes(files)
    root = f"https://github.com/Merrcurys/Tamus/blob/{data['revision']}/"
    spans = sorted(longest(files), key=lambda row: (-row[0], row[1], row[2]))
    for size, name, start, end in spans[:args.top]:
        link = f"{root}{name}#L{start}" + (f"-L{end}" if start != end else "")
        print(f"{size:5} · {link}")
    if differences:
        raise SystemExit(1)


if __name__ == "__main__":
    main()
