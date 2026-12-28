#!/usr/bin/env python3
"""Read one saved LLVM run. Requires only Python and the matching command tables."""
import argparse
import json
from pathlib import Path
import re

from action_status import MAPPING
from command_hits import action_groups, analyze
from port_status import COMMANDS
from command_traces import linked_results
from rust_coverage import GROUPS, area, require


def read(path):
    def checked(pairs):
        values = dict(pairs)
        require(len(values) == len(pairs), "В отчёте повторяется ключ")
        return values

    return json.loads(path.read_text(encoding="utf-8"), object_pairs_hook=checked)


def fraction(hit, total):
    require(0 <= hit <= total, "Некорректное число попаданий")
    return {"hit": hit, "total": total, "remaining": total - hit,
            "percent": round(100 * hit / total, 2) if total else None}


# Fixed regression set. Look for each complete Rust test path, not a substring
# or a UI label. Names must come from the same successful run as the counters.
WINDOW_CHANGES = {
    "Кнопки и рамка окна": (
        "desktop::window::tests::caption_double_click_drag_theme_and_edge_resize",
        "desktop::window::tests::slow_caption_click_works_once_and_preserves_a_dirty_project",
        "desktop::window::tests::slow_caption_click_cancels_on_drag_exit_or_focus_loss",
        "desktop::window::tests::accessible_caption_buttons_invoke_the_same_commands_and_keep_unsaved_changes_safe",
    ),
    "Тёмная тема": (
        "desktop::files::tests::theme_switch_preserves_user_settings_files_and_original_diagram",
        "night_display_keeps_paths_custom_hues_and_the_entire_original_export",
    ),
    "Стрелки при движении блока": (
        "desktop::canvas::tests::pointer_motion_reroutes_all_four_sides_before_release_with_one_undo",
        "temporary_page_moves_actual_arrow_ports_and_matches_the_saved_edit",
        "live_layers_invalidate_on_drag_resize_content_theme_and_resolution_change",
    ),
    "Число блоков декомпозиции": (
        "count_preview_and_created_blocks_match_without_overlapping_or_hiding_ports",
        "desktop::tests::paste_into_decomposition_expands_the_preview_and_enter_stays_in_the_form",
    ),
    "Строки читателей и дат": (
        "readers_have_three_complete_rows_including_on_wide_sheets",
        "same_day_readers_keep_their_order_across_ramus_and_tamus",
        "desktop::readers::tests::drafts_validate_dates_and_keep_older_and_same_day_reviews_through_save_and_undo",
        "desktop::readers::tests::child_frame_edits_shared_readers_or_a_deliberate_copy_without_changing_sheet",
        "desktop::test_window::workflows::separate_reader_checkbox_copies_the_visible_list_only_after_apply",
        "first_project_reader_in_a_legacy_file_gets_non_null_project_options_in_ramus",
    ),
    "Ошибки внизу редактора": (
        "desktop::tests::bottom_check_badge_stays_visible_during_notifications_and_follows_objects",
        "desktop::checks::tests::updates_after_edit_undo_page_change_and_reopen",
    ),
}


def window_checks(names):
    passed = set(names)
    missing = {title: [test for test in tests if test not in passed]
               for title, tests in WINDOW_CHANGES.items()}
    total = sum(map(len, WINDOW_CHANGES.values()))
    failed = sum(map(len, missing.values()))
    return {
        "changes": fraction(sum(not tests for tests in missing.values()), len(missing)),
        "tested": fraction(total - failed, total),
        "missing": {title: tests for title, tests in missing.items() if tests},
    }


def matched_actions(groups, measurable, sites, records, supplementary):
    """Match the same Java key and Rust marker before collapsing aliases."""
    reached = {key for _, _, hit, pairs in sites if hit is True for key, _ in pairs}
    primary = {key for key, _, _, hit in records if hit is True}
    controls = set(supplementary)
    matched = {"primary": [], "additional": [], "missing": []}
    for action, aliases in groups.items():
        if action not in measurable:
            continue
        hits = reached.intersection(aliases)
        if hits & primary:
            matched["primary"].append(action)
        elif hits & controls:
            matched["additional"].append(action)
        else:
            matched["missing"].append(action)
    require(sum(map(len, matched.values())) == len(measurable),
            "Не все действия сверены с отдельными тестами")
    return matched


def summarize(data):
    sha = data["revision"]
    require(isinstance(sha, str) and re.fullmatch(r"[a-f\d]{40}", sha, re.ASCII),
            "Нужен полный идентификатор коммита")
    names = data["test_names"]
    require(isinstance(names, list) and all(isinstance(n, str) and n.strip() for n in names)
            and type(data["tests"]) is int and data["tests"] == len(names) == len(set(names)) > 0,
            "Имена тестов и счётчик расходятся")
    files = data["files"]
    require(isinstance(files, dict) and files, "Нет данных по исходным файлам")
    counts = {name: [0, 0] for name in GROUPS}
    missing = {}
    for path, stats in files.items():
        require(re.fullmatch(r"rust/(?:[\w-]+/)*[\w-]+\.rs", path), "Недопустимый путь Rust")
        hit, lines = stats["covered"], stats["total"]
        require(type(lines) is int and type(hit) is int and 0 <= hit <= lines and lines > 0,
                f"Некорректный счётчик строк · {path}")
        value = counts[area(path)]
        value[0] += hit
        value[1] += lines
        if hit != lines:
            missing[path] = lines - hit
    require(all(n > 0 for _, n in counts.values()), "Отсутствует часть приложения")
    run, total = map(sum, zip(*counts.values()))
    sites = data["command_lines"]
    require(sites and all(p in files or hit is None for p, _, hit, _ in sites),
            "В таблице есть строка без исходного файла")
    actions = analyze(sites, names, revision=sha)
    # A linked line is a subset of the counters in its file. Alias rows
    # already share a single location in the exported table.
    linked = {}
    for path, _, hit, _ in sites:
        if hit is None:
            continue
        hits = linked.setdefault(path, [0, 0])
        hits[int(hit)] += 1
        require(hits[1] <= files[path]["covered"] and hits[0] <= missing.get(path, 0),
                f"Расходятся строки файла и ссылки команд · {path}")
    groups, expected = action_groups(sha)
    measured = len(actions["hit"]) + len(actions["miss"])
    unique_tests = {test for test in expected.values() if test}
    addresses = {key: f"{path}#L{n}"
                 for path, n, _, pairs in sites for key, _ in pairs}
    references = {
        command: sorted({addresses[key] for key in aliases if key in addresses})
        for command, aliases in groups.items()
    }
    descriptions = {}
    for row in COMMANDS.splitlines() + MAPPING.splitlines():
        if "|" not in row:
            continue
        keys, *_, label = row.split("|")
        for key in keys.split():
            if key in groups:
                descriptions[key] = label
    require(descriptions.keys() == groups.keys(), "Для части действий отсутствует описание")
    summary = {
        "revision": sha, "system": data["system"], "arch": data["arch"],
        "tests": len(names), "files": len(files), "lines": fraction(run, total),
        "areas": {group: fraction(h, n) for group, (h, n) in counts.items()},
        "actions": fraction(len(groups) - len(actions["excluded"]), len(groups)),
        "action_tests": len(unique_tests),
        "command_lines": fraction(len(actions["hit"]), measured),
        "window_checks": window_checks(names),
        "without_counter": actions["na"], "without_action": actions["excluded"],
        "without_hit": actions["miss"], "references": references, "descriptions": descriptions,
        "remaining_by_file": dict(sorted(missing.items(), key=lambda p: (-p[1], p[0]))),
    }
    if "command_tests" in data:
        rows = data["command_tests"]
        result = linked_results(sites, names, rows, emit=None, revision=sha)
        summary["isolated"] = fraction(len(result["both"]) + len(result["isolated"]), measured)
        summary["groups"] = result
    if "control_tests" in data:
        from control_paths import results

        require("command_tests" in data, "Нет основного прогона по отдельным тестам")
        controls = results(sites, names, data["control_tests"])
        summary["controls"] = fraction(len(controls["confirmed"]), len(data["control_tests"]))
        summary["control_results"] = controls
        matched = matched_actions(
            groups, set(actions["hit"] + actions["miss"]), sites,
            data["command_tests"], controls["confirmed"],
        )
        summary["matched_actions"] = matched
        summary["matched"] = fraction(measured - len(matched["missing"]), measured)
    return summary


def show(part):
    def count(value):
        return f"{value:,}".replace(",", " ")

    percent = part["percent"]
    if percent is None:
        return "нет измеримых строк"
    percent = f"{percent:.2f}".replace(".", ",")
    return f"{count(part['hit'])} из {count(part['total'])} · {percent}%"


def with_profiles(data, profiles):
    """Keep the original assignments comparable. Count the union only once."""
    from ui_scenarios import audit
    result = summarize(data)
    require("matched_actions" in result, "Для проверки сценариев нужен замер с отдельными тестами команд")
    extra = audit(profiles, data)
    result["scenarios"] = {
        "combined": fraction(extra["combined"], extra["total"]),
        "rechecked": fraction(extra["confirmed"], extra["count"]),
        "additional": extra["additional"],
        "missing": extra["without_match"],
    }
    return result


def display(result, missing=False):
    print(f"Tamus · {result['revision']} · {result['system']} {result['arch']}")
    print(f"Тестов приложения · {result['tests']}. Файлов с измерениями · {result['files']}.")
    lines = result["lines"]
    print(f"Выполненные строки · {show(lines)}. Без попаданий · {lines['remaining']}.")
    for group, part in result["areas"].items():
        print(f"  {group} · {show(part)}. Без попаданий · {part['remaining']}.")
    print(f"Команды с аналогом и тестом · {show(result['actions'])}")
    print(f"Разных тестов в перечнях · {result['action_tests']}")
    print(f"Хотя бы один тест дошёл до ссылки · {show(result['command_lines'])}")
    if "isolated" in result:
        print(f"Указанный в перечне тест дошёл до ссылки · {show(result['isolated'])}")
    if "controls" in result:
        print(f"Из пропусков №48 проверено в редакторе и общем прогоне · {show(result['controls'])}")
        matched = result["matched_actions"]
        print(f"Совпадения по двум исходным перечням тестов · {show(result['matched'])}")
        print(f"  По основной таблице · {len(matched['primary'])}. "
              f"Дополнительно · {len(matched['additional'])}. "
              f"Вне этих перечней · {len(matched['missing'])}.")
    if "scenarios" in result:
        extra = result["scenarios"]
        print(f"Отдельная сверка сценариев редактора · {show(extra['rechecked'])}")
        print(f"Общая строка кода с выбранным тестом, без повторов · {show(extra['combined'])}")
    print(f"Без счётчика · {len(result['without_counter'])}. "
          f"Без аналога · {len(result['without_action'])}.")
    windows = result["window_checks"]
    print(f"Правки Windows с полным набором тестов в этом прогоне · {show(windows['changes'])}")
    print(f"Тесты этих правок · {show(windows['tested'])}")
    print("Показатели относятся к разным множествам. Общую готовность они не измеряют.")
    if not missing:
        return
    for title, tests in windows["missing"].items():
        print(f"\nПравка Windows · {title} · вне прогона {len(tests)}")
        for test in tests:
            print(f"  {test}")
    sections = [
        ("Без аналога", result["without_action"]),
        ("Без счётчика", result["without_counter"]),
        ("Без попаданий в общем прогоне", result["without_hit"]),
    ]
    if "scenarios" in result:
        sections.append(("Нет совпадения после проверки сценариев", result["scenarios"]["missing"]))
    elif "matched_actions" in result:
        sections.append(("Нет совпадения с основным или дополнительным тестом",
                         result["matched_actions"]["missing"]))
    elif "groups" in result:
        sections.append(("Есть попадание только в общем прогоне", result["groups"]["other"]))
        sections.append(("Есть попадание только в отдельном прогоне", result["groups"]["isolated"]))
    if "controls" in result:
        sections.append(("Сценарий интерфейса не подтверждён", result["control_results"]["missing"]))
    for label, keys in sections:
        if keys:
            print(f"\n{label} · {len(keys)}")
            for key in keys:
                print(f"  {key} · {result['descriptions'][key]}")
                for target in result["references"][key]:
                    print(f"    {target}")
    print("\nЧисло строк без попаданий по файлам")
    for path, number in result["remaining_by_file"].items():
        print(f"  {number:>5}  {path}")


def main():
    parser = argparse.ArgumentParser(description="Сверка сохранённых результатов LLVM по коду Tamus")
    parser.add_argument("report", type=Path, help="Сохранённый JSON со строками и командами")
    parser.add_argument("--profiles", type=Path, help="Учитывать отдельные сценарии редактора того же коммита")
    output = parser.add_mutually_exclusive_group()
    output.add_argument("--json", action="store_true", help="Выдать сводку в JSON")
    output.add_argument("--missing", action="store_true", help="Показать имена команд и файлы")
    args = parser.parse_args()
    try:
        data = read(args.report)
        result = with_profiles(data, read(args.profiles)) if args.profiles else summarize(data)
    except (OSError, KeyError, TypeError, ValueError, AttributeError) as error:
        parser.error(f"Нельзя подтвердить замер · {error}")
    if args.json:
        print(json.dumps(result, indent=2, ensure_ascii=False))
    else:
        display(result, args.missing)


if __name__ == "__main__":
    try:
        main()
    except BrokenPipeError:
        # A reader such as head closed a long --missing listing early.
        import os
        import sys
        with open(os.devnull, "w") as sink:
            os.dup2(sink.fileno(), sys.stdout.fileno())
