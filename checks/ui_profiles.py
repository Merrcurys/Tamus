#!/usr/bin/env python3
"""Run every desktop:: test alone and index its exact UI source hits.

This is optional local evidence, separate from the primary application
coverage and the named action tests. A hit is not a semantic assertion.
"""
import argparse
from contextlib import redirect_stdout
from io import StringIO
import json
import os
from pathlib import Path
import re
import sys
import tempfile

from command_hits import action_groups
from command_traces import one_profile
from port_status import Evidence
from progress import read, summarize
from rust_coverage import ROOT, command, command_lines, counters, llvm_tools, require


def source_tree():
    return command("git", "rev-parse", "HEAD:rust").strip()


def clean():
    paths = ["rust", "Cargo.toml", "Cargo.lock", "build.rs",
             "PORTING.md", "ACTIONS.md", "tests"]
    require(not command("git", "status", "--porcelain", "--", *paths),
            "Для замера нужна чистая копия исходников и таблиц команд")


def addresses(sites):
    return {f"{path}#L{no}": (path, no) for path, no, _, _ in sites
            if path.startswith("rust/desktop/")}


def collect():
    clean()
    revision = command("git", "rev-parse", "HEAD").strip()
    prof, cov = llvm_tools()
    with redirect_stdout(StringIO()):
        sites = command_lines({}, sorted(Evidence(None).tests))
    wanted = addresses(sites)
    result = {key: [] for key in wanted}
    with tempfile.TemporaryDirectory(prefix="tamus-ui-") as work:
        env = dict(os.environ, LLVM_PROFILE_FILE=str(Path(work) / "build-%m.profraw"))
        build = command("cargo", "rustc", "--offline", "--locked", "--profile", "test",
                        "--bin", "tamus", "--message-format=json-render-diagnostics", "--",
                        "-C", "instrument-coverage", "-C", "codegen-units=48", env=env)
        rows = [json.loads(line) for line in build.splitlines()]
        files = [Path(row["executable"]) for row in rows if row.get("executable")
                 and row["target"]["name"] == "tamus" and row["profile"]["test"]]
        require(len(files) == 1, "Не найдена тестовая сборка редактора")
        listing = command(files[0], "--list", "desktop::", env=env)
        names = sorted(re.findall(r"^(desktop::\S+): test$", listing, re.M))
        require(len(names) == len(set(names)) > 0, "Проверьте список тестов редактора")
        measured = set()
        for index, name in enumerate(names):
            with tempfile.TemporaryDirectory(dir=work) as directory:
                data = one_profile({"desktop": files[0]}, "desktop", name, Path(directory),
                                   ROOT, prof, cov, counters)
            for key, address in wanted.items():
                if address in data:
                    measured.add(key)
                    if data[address] > 0:
                        result[key].append(index)
            if (index + 1) % 25 == 0 or index + 1 == len(names):
                print(f"Отдельные профили редактора · {index + 1}/{len(names)}",
                      file=sys.stderr, flush=True)
    require(revision == command("git", "rev-parse", "HEAD").strip(), "Версия изменилась во время замера")
    clean()
    return {"revision": revision, "rust_tree": source_tree(),
            "compiler": command("rustc", "--version").strip(),
            "tests": names, "sites": {k: v if k in measured else None for k, v in result.items()}}

def index(data, coverage):
    """Match only exact addresses for the same commit, compiler and desktop tests."""
    summary = summarize(coverage)
    require(coverage["system"] == "Linux" and coverage["arch"] == "x86_64",
            "Для сравнения нужен отчёт Linux x64")
    require(data["revision"] == coverage["revision"] and data["compiler"] == coverage["compiler"],
            "Разные коммиты или версии компилятора")
    require(re.fullmatch(r"[a-f\d]{40}", data["rust_tree"]), "Нет идентификатора дерева Rust")
    names = sorted(n for n in coverage["test_names"] if n.startswith("desktop::"))
    require(names and data["tests"] == names, "Список тестов редактора отличается")
    sites = addresses(coverage["command_lines"])
    rows = data["sites"]
    require(rows.keys() == sites.keys(), "Изменён список проверенных адресов интерфейса")
    for pos, items in rows.items():
        require(items is None or (
            isinstance(items, list)
            and all(type(i) is int and 0 <= i < len(names) for i in items)
            and items == sorted(set(items))
        ), f"Проверьте номера тестов · {pos}")
    normal = {f"{p}#L{n}": seen for p, n, seen, _ in coverage["command_lines"]}
    links = {k: [r for r in v if r in rows] for k, v in summary["references"].items()}
    # A single action may have multiple links. Every counter needs matching
    # evidence for its own line. Never combine a hit on one with a hit on another.
    result = {}
    for key, refs in links.items():
        if refs:
            result[key] = sorted({names[i] for r in refs if normal[r] is True for i in rows[r] or []})
    return {
        "tests": len(names), "test_hits": len({n for group in result.values() for n in group}),
        "intersection": result, "ui_lines": len(rows),
        "lines_in_both": sum(bool(ids) and normal[r] is True for r, ids in rows.items()),
        "no_contact": sorted(r for r, ids in rows.items() if not ids or normal[r] is not True),
        "without_ui": sorted(k for k, v in links.items() if not v),
    }


def display(report):
    checks = report["intersection"]
    print(f"Отдельных тестов интерфейса · {report['tests']}. "
          f"С попаданием хотя бы по одной ссылке из обоих прогонов · {report['test_hits']}.")
    print(f"Адреса интерфейса, выполненные в обоих прогонах · "
          f"{report['lines_in_both']} из {report['ui_lines']}")
    print(f"Действия с такими адресами · {sum(bool(v) for v in checks.values())} из {len(checks)}")
    print(f"Из них с попаданием только у одного теста · {sum(len(v) == 1 for v in checks.values())}")
    print("Ссылки без совпадений ·", ", ".join(report["no_contact"]) or "нет")
    print("Вне этой проверки ·", ", ".join(report["without_ui"]) or "нет")

def details(data, coverage):
    """Match records for exactly the same line. Keep every alternate handler."""
    report = index(data, coverage)
    info = summarize(coverage)
    source = Evidence(None)
    links = {}
    for location, tests in data["sites"].items():
        if not tests:
            continue
        for i in tests:
            name = data["tests"][i]
            if name not in links:
                leaf = name.split("::")[-1]
                links[name] = source.link(leaf).split("](", 1)[1][:-1]
    direct = {key: name for key, _, name, _ in coverage.get("command_tests", [])}
    extra = {key: name for key, _, name, _ in coverage.get("control_tests", [])}
    aliases, _ = action_groups(coverage["revision"])
    command_key = {item: key for key, items in aliases.items() for item in items}
    result = {}
    for file, num, measured, pairs in coverage["command_lines"]:
        ref = f"{file}#L{num}"
        if ref not in data["sites"]:
            continue
        seen = data["sites"][ref]
        hits = [data["tests"][i] for i in seen or []] if measured is True else []
        for key in {command_key[k] for k, _ in pairs}:
            attached = {direct.get(k) for k, _ in pairs if command_key[k] == key}
            controls = {extra.get(k) for k, _ in pairs if command_key[k] == key}
            result[key, ref] = [
                (n, "основной" if n in attached else "дополнительный" if n in controls else "другой")
                for n in hits
            ]
    return report, info, links, result


def markdown(data, coverage, label):
    require(label.isdecimal(), "Номер сборки должен быть целым")
    require(source_tree() == data["rust_tree"], "Для ссылок нужна та же версия исходников Rust")
    report, info, links, records = details(data, coverage)
    names = report["intersection"]
    base = f"https://github.com/Merrcurys/Tamus/blob/{data['revision']}/"
    first = sorted(names, key=lambda k: (len(names[k]), k))
    one = sum(len(v) == 1 for v in names.values())
    test_totals = {}
    for group in names.values():
        for test in group:
            test_totals[test] = 1 + test_totals.get(test, 0)
    lines = [
        f"# Тесты обработчиков команд · сборка №{label}",
        "",
        "Найдите команду по имени и откройте связанный тест. Совпадение строки означает, "
        "что тест выполнил код обработчика. Для части команд ожидаемый результат описан в [сценариях](UI_SCENARIOS.md).",
        "",
        f"В [этой версии]({base}ACTIONS.md) для {len(names)} из {len(info['references'])} действий есть "
        "хотя бы одна ссылка в папке интерфейса `rust/desktop/`. Одна команда бывает доступна "
        "в двух местах, две команды могут пользоваться одним обработчиком.",
        "",
        f"Тесты `desktop::` запускали по одному в отдельном процессе. Всего проверили тестов — {report['tests']}. "
        f"Из них {report['test_hits']} выполнили хотя бы одну из тех же строк, что и полный прогон. "
        f"Совпали **{report['lines_in_both']} из {report['ui_lines']} строк**. "
        f"По действиям совпадение есть у {sum(bool(v) for v in names.values())} из {len(names)}. "
        f"У **{one}** до строки дошёл всего один тест. Эти строки легче пропустить при изменении сценариев.",
        "",
        "Попадание в строку подтверждает только её выполнение. Например, проверку нажатия F2 "
        "можно выполнить, не нажав клавишу. Для проверки результата действия откройте сам тест. "
        "Указаны один пример и число всех отдельных тестов для действия. Сначала выбирается тест "
        "из основной таблицы, затем дополнительный сценарий пропусков №48, затем другой тест "
        "с наименьшим числом затронутых действий.",
        "",
        f"[Данные отдельных прогонов](checks/ui_profiles_{label}.json) · "
        f"[Полный замер](checks/coverage_{label}.json) · [Методика](COVERAGE.md)",
        "",
        "## По возрастанию числа тестов",
        "",
        "| Действие Ramus | Реализация | Тестов | Пример теста |",
        "| --- | --- | ---: | --- |",
    ]
    rank = {"основной": 0, "дополнительный": 1, "другой": 2}
    for key in first:
        refs = [r for r in info["references"][key] if (key, r) in records]
        choices = [(rank[kind], test_totals[n], n, r, kind)
                   for r in refs for n, kind in records[key, r]]
        chosen = "—"
        if choices:
            _, _, name, ref, why = min(choices)
            refs = [ref] + [r for r in refs if r != ref]
            chosen = f"[{why}]({base}{links[name]})"
        urls = " · ".join(f"[{r.split('/')[-1]}]({base}{r})" for r in refs)
        lines.append(f"| `{key}` {info['descriptions'][key]} | {urls} | {len(names[key])} | {chosen} |")
    lines.extend([
        "", "## За пределами замера интерфейса", "",
        "Другие действия ведут в библиотеку, к константам типов или не имеют аналога в Tamus.",
        "", ", ".join(f"`{key}`" for key in report["without_ui"]) + ".", "",
        "## Повторить", "",
        f"Для пересчёта по готовым числам нужен Python 3.10 или новее. Для нового замера используйте "
        f"[исходники №{label}]({base}Cargo.toml) и [скрипт](checks/ui_profiles.py) из этой версии отчёта. "
        "В чистой копии на Linux x64 установите компонент `llvm-tools-preview` и получите зависимости "
        "через `cargo fetch --locked`. Нужен доступ к локальным портам тестовых серверов.",
        "", "```sh",
        f"python3 -B checks/ui_profiles.py checks/ui_profiles_{label}.json --compare checks/coverage_{label}.json",
        "python3 -B checks/ui_profiles.py local-ui.json --collect",
        "python3 -B checks/rust_coverage.py --trace-actions --json local-full.json",
        "python3 -B checks/ui_profiles.py local-ui.json --compare local-full.json",
        "```", "",
        "Имена тестов и номера строк относятся к одному коммиту. В поле `sites` для каждой строки "
        "записаны номера тестов в массиве `tests` начиная с нуля. Пустой список означает отсутствие "
        "попаданий, `null` означает отсутствие счётчика во всех отдельных профилях. "
        "Сводка использует пересечение по точному адресу и совпадению версий компилятора.",
    ])
    return "\n".join(lines) + "\n"

def main():
    parser = argparse.ArgumentParser(description="Сверить попадания отдельных тестов редактора")
    parser.add_argument("profiles", type=Path, help="Список выполненных строк по тестам редактора")
    opt = parser.add_mutually_exclusive_group(required=True)
    opt.add_argument("--collect", action="store_true", help="Собрать новый файл на Linux x64")
    opt.add_argument("--compare", type=Path, help="Сопоставить с полным отчётом Rust той же версии")
    parser.add_argument("--markdown", metavar="N", help="Вывести таблицу сборки N в Markdown")
    args = parser.parse_args()
    if args.markdown and args.collect:
        parser.error("--markdown используется только с --compare")
    if args.collect:
        require(not args.profiles.exists(), "Выберите новое имя JSON")
        data = collect()
        with args.profiles.open("x", encoding="utf-8") as file:
            json.dump(data, file, ensure_ascii=False, indent=2)
            file.write("\n")
    else:
        profiles, full = read(args.profiles), read(args.compare)
        if args.markdown:
            sys.stdout.write(markdown(profiles, full, args.markdown))
        else:
            display(index(profiles, full))


if __name__ == "__main__":
    main()
