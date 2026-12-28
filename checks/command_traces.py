"""Trace table references with one named Rust test per profile.

The ordinary coverage total comes from the complete, independent run.
No isolated test may add lines to that result. A test may exercise core
logic without executing the UI entry point listed in the migration table.
"""
from collections import defaultdict
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile


def find_tests(sites, inventory):
    wanted = {test for _, _, _, pairs in sites for _, test in pairs}
    found = defaultdict(list)
    for target, tests in inventory.items():
        for name in tests:
            leaf = name.split("::")[-1]
            if leaf in wanted:
                found[leaf].append((target, name))
    issues = sorted(test for test in wanted if len(found[test]) != 1)
    if issues or not wanted:
        raise ValueError(f"В таблице есть отсутствующие или неоднозначные тесты · {issues}")
    return {test: found[test][0] for test in sorted(wanted)}


def targets_for(sites):
    result = defaultdict(set)
    for path, number, measurable, pairs in sites:
        if measurable is not None:
            for _, test in pairs:
                result[test].add((path, number))
    return result


def one_profile(objects, target, name, directory, root, prof, cov, counters):
    raw = str(directory / "%m.profraw")
    env = dict(os.environ, LLVM_PROFILE_FILE=raw)
    result = subprocess.run(
        [objects[target], "--exact", name, "--test-threads=1", "--include-ignored"],
        cwd=root, env=env, stdout=subprocess.PIPE, stderr=subprocess.PIPE,
        encoding="utf-8", errors="replace", timeout=120
    )
    summaries = re.findall(r"^test (\S+) \.\.\. ok$", result.stdout, re.M)
    if (result.returncode or summaries != [name] or
            "test result: ok. 1 passed; 0 failed; 0 ignored;" not in result.stdout or
            "LLVM Profile Error" in result.stderr):
        print(result.stdout, result.stderr, file=sys.stderr)
        raise RuntimeError(f"Ошибка при проверке одного теста · {target} · {name}")
    profiles = sorted(directory.glob("*.profraw"))
    if not profiles or any(p.stat().st_size == 0 for p in profiles):
        raise ValueError(f"Нет отдельных счётчиков · {target} · {name}")
    merged = directory / "single.profdata"
    subprocess.run([prof, "merge", "-sparse", *profiles, "-o", merged], check=True, cwd=root)
    # Mirror the grouping in rust_coverage.combine. The unit test harnesses
    # differ from the production binary. Integration tests reuse its rlib.
    obj = objects[target] if target in {"desktop", "units"} else objects["tamus"]
    return counters(cov, obj, merged)


def trace(work, root, tools, counters, objects, sites, inventory):
    tests = find_tests(sites, inventory)
    targets = targets_for(sites)
    prof, cov = tools
    results = {}
    executed = 0
    for test, (target, full) in tests.items():
        if not targets[test]:
            continue
        with tempfile.TemporaryDirectory(dir=work, prefix="probe-") as directory:
            data = one_profile(objects, target, full, Path(directory), root, prof, cov, counters)
            for path, number in targets[test]:
                key = (path, number)
                results[test, path, number] = data[key] > 0 if key in data else None
        executed += 1
        if executed % 20 == 0:
            print(f"Отдельно проверено тестов · {executed}", file=sys.stderr, flush=True)
    records = []
    for path, number, measurable, pairs in sites:
        for key, test in pairs:
            target, full = tests[test]
            linked = results[test, path, number] if measurable is not None else None
            records.append([key, target, full, linked])
    return records


def linked_results(sites, test_names, records, *, emit=print, revision=None):
    """Keep normal and isolated evidence separate. Never replace a null."""
    from command_hits import action_groups, analyze
    from port_status import require

    ordinary = analyze(sites, test_names, revision=revision)
    expected = {key: (test, seen) for _, _, seen, pairs in sites for key, test in pairs}
    names = set(test_names)
    probes = {}
    locations = {}
    for key, target, full, linked in records:
        require(key in expected and key not in probes and full in names,
                f"Нет точного соответствия в таблицах · {key}")
        test, seen = expected[key]
        require(full.split("::")[-1] == test and isinstance(target, str) and target,
                f"Изменилось имя теста · {key}")
        require(linked is None or (type(linked) is bool and seen is not None),
                f"Нет исходного счётчика для этого результата · {key}")
        require(locations.setdefault(test, (target, full)) == (target, full),
                f"Тест из разных исполняемых файлов · {full}")
        probes[key] = linked
    require(probes.keys() == expected.keys(), "Неполный список отдельных профилей")
    groups, _ = action_groups(revision)
    seen = set(ordinary["hit"])
    categories = {"both": [], "isolated": [], "other": [], "neither": []}
    measurable = seen | set(ordinary["miss"])
    for key, aliases in groups.items():
        if key not in measurable:
            continue
        direct = any(probes[name] is True for name in aliases)
        if key in seen:
            bucket = "both" if direct else "other"
        else:
            bucket = "isolated" if direct else "neither"
        categories[bucket].append(key)
    counts = {name: len(keys) for name, keys in categories.items()}
    require(sum(counts.values()) == len(measurable), "Не все действия сверены")
    if emit is None:
        return categories
    independent = counts["both"] + counts["isolated"]
    active = {test for test, seen in expected.values() if seen is not None}
    emit(f"Тестов с отдельным профилем · {len(active)} из {len(locations)}")
    if measurable:
        emit(f"Указанный тест дошёл до ссылки · {independent} из {len(measurable)} · "
              f"{100 * independent / len(measurable):.2f}%")
    emit(f"Оба прогона · {counts['both']}. Только отдельный · {counts['isolated']}. "
          f"Только общий · {counts['other']}. Ни один · {counts['neither']}.")
    return categories
