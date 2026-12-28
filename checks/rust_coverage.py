#!/usr/bin/env python3
"""Measure covered Rust source lines in the Linux desktop build of Tamus.

A production executable supplies the universe of lines. Test-only functions
and binaries must not inflate that denominator. Use the same llvm toolchain
as rustc. Executable rows are LLVM DA records, not physical file lengths.
"""
import argparse
import json
import os
from pathlib import Path
import platform
import re
import subprocess
import sys
import tempfile


ROOT = Path(__file__).resolve().parent.parent
GROUPS = ("Библиотека", "Интерфейс", "Командная строка")
CLI = {"main.rs", "catalog_cli.rs", "print_cli.rs", "script_cli.rs", "team_cli.rs"}


def require(ok, message):
    if not ok:
        raise ValueError(message)


def command(*args, **kw):
    return subprocess.check_output(args, cwd=ROOT, encoding="utf-8", **kw)


def area(relative):
    name = Path(relative).parts[1]
    return GROUPS[1] if name in {"desktop", "desktop.rs"} else GROUPS[2] if name in CLI else GROUPS[0]


def llvm_tools():
    folder = Path(command("rustc", "--print", "target-libdir").strip()).parent / "bin"
    tools = folder / "llvm-profdata", folder / "llvm-cov"
    require(all(p.is_file() for p in tools), "Нужна команда rustup component add llvm-tools-preview")
    return tools


def decode_lcov(dump, root):
    """Retain one counter per Rust file and source line. Ignore dependencies."""
    base = (root / "rust").resolve()
    data = {}
    source = None
    for line in dump.splitlines():
        if line.startswith("SF:"):
            path = (root / line[3:]).resolve()
            source = path.relative_to(root).as_posix() if path.is_relative_to(base) else None
        elif source and line.startswith("DA:"):
            pos, hits, *_ = line[3:].split(",")
            key = source, int(pos)
            require(key[1] > 0 and int(hits) >= 0, "Повреждён счётчик LLVM")
            data[key] = max(int(hits), data.get(key, 0))
    require(data, "В выгрузке LLVM нет строк приложения")
    return data


def counters(cov, path, profile):
    result = subprocess.run(
        [cov, "export", "--format=lcov", "--skip-functions", "--skip-branches",
         "-instr-profile", profile, "-object", path],
        check=True, stdout=subprocess.PIPE, stderr=subprocess.PIPE, cwd=ROOT, encoding="utf-8"
    )
    require(not result.stderr.strip(), f"Диагностика LLVM при чтении {path.name} · {result.stderr.strip()}")
    return decode_lcov(result.stdout, ROOT)


def roll_up(maps):
    """Same code may have different symbols under cfg(test). Count any hit."""
    visible = set(maps[0])
    hit = visible.intersection(key for obj in maps for key, n in obj.items() if n > 0)
    return {key: key in hit for key in visible}


def combine(raw, objects, output):
    # The test harness for rust/lib.rs and the harness for rust/main.rs are
    # built with cfg(test). Do not merge their counters with the normal build.
    # This also handles functions with the same symbol but different bodies.
    prof, cov = llvm_tools()
    maps = []
    integration = set(objects) - {"tamus", "units", "desktop"}
    require(integration, "Нужны профили интеграционных тестов")
    for key in ("tamus", "units", "desktop"):
        profiles = []
        # The integration executables all call the same instrumented rlib.
        # Their own code in tests/ is not part of the application.
        for label in sorted(integration) if key == "tamus" else [key]:
            batch = sorted((raw / label).glob("*.profraw"))
            require(batch and all(f.stat().st_size for f in batch), f"Нет профиля для {label}")
            profiles.extend(batch)
        profile = output.with_name(key + ".profdata")
        subprocess.run([prof, "merge", "-sparse", *profiles, "-o", profile], check=True, cwd=ROOT)
        maps.append(counters(cov, objects[key], profile))
    return roll_up(maps)


def report(lines):
    print("| Часть кода | Выполнено | Всего строк LLVM | Доля |")
    print("| --- | ---: | ---: | ---: |")
    detail = {}
    for (name, _), covered in lines.items():
        row = detail.setdefault(name, [0, 0])
        row[0] += int(covered)
        row[1] += 1
    for group in (*GROUPS, "Все"):
        pairs = [value for name, value in detail.items() if group == "Все" or area(name) == group]
        total = sum(v[1] for v in pairs)
        passed = sum(v[0] for v in pairs)
        require(total > 0, f"Отсутствуют строки группы {group}")
        share = f"{100 * passed / total:.1f}".replace(".", ",")
        print(f"| {group} | {passed} | {total} | {share}% |")
    print(f"\nФайлов с исполняемыми строками · {len(detail)}")
    return detail


def targets():
    labels = {p.stem for p in (ROOT / "tests").glob("*.rs")}
    need = labels | {"tamus", "units", "desktop"}
    require(len(need) == len(labels) + 3, "Совпадение имён исполняемых файлов")
    return need


def prepare(work):
    """Instrument the local workspace. Build dependencies normally."""
    build = work / "build"
    wrapper = work / "cov-compiler"
    wrapper.write_text('#!/bin/sh\nexec "$@" -C instrument-coverage\n', encoding="utf-8")
    wrapper.chmod(0o700)
    env = dict(os.environ, RUSTC_WORKSPACE_WRAPPER=str(wrapper), CARGO_INCREMENTAL="0",
               LLVM_PROFILE_FILE=str(work / "compile-%m.profraw"), CARGO_PROFILE_DEV_DEBUG="0",
               CARGO_PROFILE_TEST_DEBUG="0", CARGO_PROFILE_TEST_CODEGEN_UNITS="48")
    output = command("cargo", "test", "--locked", "-p", "tamus", "--no-run",
                     "--target-dir", build, "--message-format=json-render-diagnostics", env=env)
    files = {}
    for line in output.splitlines():
        msg = json.loads(line)
        if msg["reason"] != "compiler-artifact" or not msg.get("executable"):
            continue
        target = msg["target"]
        if "test" in target["kind"]:
            name = target["name"]
        elif "lib" in target["kind"] and msg["profile"]["test"]:
            name = "units"
        elif "bin" in target["kind"] and target["name"] == "tamus":
            name = "desktop" if msg["profile"]["test"] else "tamus"
        else:
            continue
        require(name not in files, f"Две сборки {name}")
        files[name] = Path(msg["executable"])
    require(set(files) == targets(), f"Проверьте набор программ · {sorted(set(files) ^ targets())}")
    return files


def run_tests(objects, raw, inventory):
    names = []
    for name in sorted(set(objects) - {"tamus"}):
        print(f"Проверяется {name}", file=sys.stderr, flush=True)
        dest = raw / name
        dest.mkdir(parents=True)
        env = dict(os.environ, LLVM_PROFILE_FILE=str(dest / "%m.profraw"))
        # Preserve Python/Rust error output and stop immediately after failure.
        result = subprocess.run([objects[name], "--include-ignored", "--test-threads=2"],
                                cwd=ROOT, env=env, stdout=subprocess.PIPE,
                                encoding="utf-8", errors="replace")
        done = re.search(r"^test result: ok\. (\d+) passed; 0 failed; 0 ignored;", result.stdout, re.M)
        if result.returncode or not done:
            print(result.stdout, file=sys.stderr)
            raise RuntimeError(f"Не все тесты прошли · {name}")
        passed = re.findall(r"^test (\S+) \.\.\. ok$", result.stdout, re.M)
        require(len(passed) == int(done[1]), f"Неполный список тестов · {name}")
        inventory[name] = passed
        names.extend(passed)
    print(f"Тестов Tamus · {len(names)}")
    return sorted(names)


def logged_tests(paths, expected):
    names = []
    summaries = []
    for path in paths:
        data = path.read_text(encoding="utf-8")
        require("FAILED" not in data and "LLVM Profile Error" not in data,
                f"В журнале есть ошибки · {path}")
        names.extend(re.findall(r"^test (\S+) \.\.\. ok$", data, re.M))
        summaries.extend(map(int, re.findall(
            r"^test result: ok\. (\d+) passed; 0 failed; 0 ignored; 0 measured; 0 filtered out;",
            data, re.M
        )))
    require(len(summaries) == expected and sum(summaries) == len(names) and names,
            "Неполный журнал тестов")
    return sorted(names)


def command_lines(lines, names):
    """Match the exact Rust link in each command table against the LLVM rows.

    A test can call an operation below its menu handler. Conversely another
    test may hit the linked line. Preserve null for an uninstrumented line.
    """
    from action_status import MAPPING
    from command_hits import display
    from port_status import COMMANDS, COMMAND_TESTS, STATUS, code

    passed = {name.split("::")[-1] for name in names}
    documents = {}
    sources = {}
    sites = {}
    references = set()

    def add(document, key, path, needle, test):
        require((document, key) not in references, f"Две записи для {key}")
        references.add((document, key))
        require(test in passed, f"В прогоне LLVM нет теста {test}")
        if document not in documents:
            documents[document] = (ROOT / document).read_text(encoding="utf-8").splitlines()
        prefix = f"| [{key}](" if document == "PORTING.md" else f"| `{key}` | "
        rows = [r for r in documents[document] if r.startswith(prefix)]
        source = "rust/" + (path[1:] if path.startswith("/") else "desktop/" + path) + ".rs"
        if source not in sources:
            sources[source] = (ROOT / source).read_text(encoding="utf-8").splitlines()
        count = sum(needle in line for line in sources[source])
        require(count == 1, f"Нужна однозначная ссылка {source} · {needle!r} встречается {count} раз")
        link = code(source, needle, Path(source).name)
        require(len(rows) == 1 and link in rows[0], f"Проверьте ссылку {document} · {key}")
        number = int(link.rsplit("#L", 1)[1][:-1])
        sites.setdefault((source, number), []).append([key, test])

    main_tests = {}
    for pair in COMMAND_TESTS.splitlines():
        keys, test = pair.split("|")
        for key in keys.split():
            require(key not in main_tests, f"Две проверки команды {key}")
            main_tests[key] = test
    for row in COMMANDS.splitlines():
        key, status, path, needle, _ = row.split("|")
        if status == "+":
            add("PORTING.md", key, path, needle, main_tests[key])
    for row in MAPPING.splitlines():
        if "|" in row:
            keys, path, needle, test, _ = row.split("|")
            if test not in STATUS:
                for key in keys.split():
                    add("ACTIONS.md", key, path, needle, test)

    require(sites, "В таблицах нет мест вызова")
    result = []
    for (path, number), keys in sorted(sites.items()):
        result.append([path, number, lines.get((path, number)), keys])
    hit = sum(row[2] is True for row in result)
    miss = sum(row[2] is False for row in result)
    print(f"\nСсылок на реализацию · {len(references)}. Разных строк · {len(result)}. "
          f"С попаданием · {hit}. Без попаданий · {miss}. Без счётчика · {len(result)-hit-miss}.")
    display(result, names)
    return result


def main():
    parser = argparse.ArgumentParser(description="Сравнить строки настольной сборки с профилями тестов Tamus")
    parser.add_argument("--json", type=Path, help="сохранить список файлов и количество строк в новый JSON")
    parser.add_argument("--lines", type=Path, help="вместе с --json сохранить диапазоны строк того же прогона")
    parser.add_argument("--profiles", type=Path, help="обработать уже собранные локально профили этого дерева")
    parser.add_argument("--log", type=Path, action="append", help="журнал тестов для --profiles, можно повторять")
    parser.add_argument("--trace-actions", action="store_true",
                        help="повторить тесты по одному и сверить точные строки команд")
    args = parser.parse_args()
    if args.lines:
        require(args.json and args.json.resolve() != args.lines.resolve(),
                "Для --lines нужен отдельный файл --json")
        require(not args.profiles, "Для выгрузки строк нужен новый прогон")
        require(not args.lines.exists() and not args.json.exists(), "Укажите два новых файла")
        from ui_profiles import clean
        clean()
        revision = command("git", "rev-parse", "HEAD").strip()
    require(not (args.profiles and args.trace_actions), "Для --trace-actions нужен новый прогон")
    require(bool(args.log) == bool(args.profiles), "Используйте --profiles вместе с --log")
    require(sys.platform.startswith("linux"), "Сценарий измерения проверен на Linux")
    require((ROOT / "tests/data/models/ru/Пример модели.rsf").is_file(), "Не найдены учебные модели")
    llvm_tools()
    with tempfile.TemporaryDirectory(prefix="tamus-coverage-") as directory:
        work = Path(directory).resolve()
        print(command("rustc", "--version").strip(), platform.machine())
        if args.profiles:
            base = args.profiles.resolve()
            files = {name: base / name for name in targets()}
            raw = base / "raw"
            names = logged_tests(args.log, len(files) - 1)
            print(f"Тестов Tamus по журналу · {len(names)}")
        else:
            files = prepare(work)
            raw = work / "raw"
            inventory = {}
            names = run_tests(files, raw, inventory)
        lines = combine(raw, files, work / "tamus.profdata")
        stats = report(lines)
        sites = command_lines(lines, names)
        records = None
        if args.trace_actions:
            from command_traces import linked_results, trace
            from control_paths import controls, results

            records = trace(work, ROOT, llvm_tools(), counters, files, sites, inventory)
            linked_results(sites, names, records)
            extra = trace(work, ROOT, llvm_tools(), counters, files, controls(sites), inventory)
            ui = results(sites, names, extra)
            print(f"Действия без попаданий в №48 · подтверждено общим прогоном и "
                  f"отдельным сценарием в редакторе {len(ui['confirmed'])} из {len(extra)}")
        if args.json:
            result = {
                "revision": command("git", "rev-parse", "HEAD").strip(),
                "system": platform.system(),
                "arch": platform.machine(),
                "tests": len(names),
                "test_names": names,
                "command_lines": sites,
                "compiler": command("rustc", "--version").strip(),
                "files": {
                    name: {"covered": n, "total": total} for name, (n, total) in sorted(stats.items())
                },
            }
            if records is not None:
                result["command_tests"] = records
                result["control_tests"] = extra
            if args.lines:
                from line_gaps import compare, save, snapshot
                clean()
                require(revision == result["revision"], "Во время замера изменился коммит")
                ranges = snapshot(lines, names, revision)
                _, _, differences = compare(ranges, result)
                require(not differences, "Числа по файлам и диапазонам строк не совпадают")
                save(args.lines, ranges)
            with args.json.open("x", encoding="utf-8") as file:
                json.dump(result, file, indent=2, ensure_ascii=False)
                file.write("\n")


if __name__ == "__main__":
    main()
