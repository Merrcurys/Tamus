"""Audit hits on distinct Ramus actions in a saved Tamus LLVM report.

A source marker is neither an assertion nor proof of a specific UI interaction.
Only count an address when that exact file and line are present in the report.
"""
import argparse
import json
from pathlib import Path

from action_status import MAPPING, OVERLAP
from port_status import COMMANDS, COMMAND_TESTS, STATUS, require


def action_groups(revision=None):
    main = {}
    for pair in COMMAND_TESTS.splitlines():
        keys, test = pair.split("|")
        for key in keys.split():
            require(key not in main, f"Две проверки команды {key}")
            main[key] = test
    frame = {}
    for row in COMMANDS.splitlines():
        key, state, *_ = row.split("|")
        require(key not in frame, f"Два описания {key}")
        frame[key] = main[key] if state == "+" else None
    plugins = {}
    for row in MAPPING.splitlines():
        if "|" not in row:
            continue
        keys, _, _, test, _ = row.split("|")
        for key in keys.split():
            require(key not in plugins and key not in frame, f"Повтор команды {key}")
            plugins[key] = test if test not in STATUS else None
    pairs = [row.split(" ", 2) for row in OVERLAP.splitlines()]
    left = {key: alias for key, alias, _ in pairs}
    right = set(left.values())
    require(len(left) == len(right) == len(pairs) and left.keys() <= frame.keys()
            and right <= plugins.keys(), "Неизвестная или повторная пара команд")
    groups = {k: (k, left[k]) if k in left else (k,) for k in frame}
    groups.update({k: (k,) for k in plugins if k not in right})
    # Reproduce the original two ledgers. Their FUNCTION_MOVE row pointed
    # at a drag on one sheet. Current runs check a change of parent instead.
    if revision in {
        "6ca698d44b65f56e257379c95295e7d94c363311",
        "6103f89da82f223c4f3e5160e84b2dcb4874f542",
    }:
        frame["FUNCTION_MOVE"] = "pointer_motion_reroutes_all_four_sides_before_release_with_one_undo"
    return groups, {**frame, **plugins}


def analyze(sites, test_names, *, revision=None):
    groups, expected = action_groups(revision)
    passed = {test.split("::")[-1] for test in test_names}
    seen = set()
    points = {}
    for path, number, hit, pairs in sites:
        location = f"{path}#L{number}"
        require(type(number) is int and number > 0 and location not in seen,
                f"Повторная или неверная строка {location}")
        seen.add(location)
        require(pairs and (hit is None or type(hit) is bool), f"Неверный счётчик {location}")
        for key, test in pairs:
            require(key not in points and test in passed and expected.get(key) == test,
                    f"Проверьте соответствие теста и команды {key}")
            points[key] = (location, hit)
    require(points.keys() == {k for k, test in expected.items() if test},
            "Список команд в замере отличается от таблиц этой версии")
    result = {"hit": [], "miss": [], "na": [], "excluded": []}
    for key, aliases in groups.items():
        if any(name not in points for name in aliases):
            label = "excluded"
        else:
            hits = {points[name][1] for name in aliases}
            label = "hit" if True in hits else "miss" if False in hits else "na"
        result[label].append(key)
    return result


def display(sites, names, show_missing=False, *, revision=None):
    data = analyze(sites, names, revision=revision)
    hit, miss = len(data["hit"]), len(data["miss"])
    print(f"Действий без повторов · {sum(map(len, data.values()))}. "
          f"С попаданием · {hit}. Без попаданий · {miss}. "
          f"Без счётчика · {len(data['na'])}. Вне замера · {len(data['excluded'])}.")
    if hit + miss:
        print(f"Есть попадание по ссылке · {hit} из {hit + miss} · {100 * hit / (hit + miss):.2f}%")
    if show_missing:
        for key in ("miss", "na", "excluded"):
            for name in data[key]:
                print(key, name)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description="Сверить попадания по командам без повторов")
    parser.add_argument("report", type=Path, help="файл JSON с результатом checks/rust_coverage.py")
    parser.add_argument("--missing", action="store_true", help="показать команды без попаданий")
    args = parser.parse_args()
    saved = json.loads(args.report.read_text(encoding="utf-8"))
    require(saved.get("command_lines"), "В этом файле нет замера по ссылкам")
    display(saved["command_lines"], saved["test_names"], args.missing, revision=saved["revision"])
    if "command_tests" in saved:
        from command_traces import linked_results

        by_test = linked_results(saved["command_lines"], saved["test_names"],
                                 saved["command_tests"], revision=saved["revision"])
        if args.missing:
            for status in ("other", "neither", "isolated"):
                for name in by_test[status]:
                    print(status, name)
