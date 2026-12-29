"""Audit one named UI scenario per action outside the run 54 assigned-test set.

The 82 assignments were made after examining the run 54 UI profiles, before
the new instrumented build. A match needs the very same path and line in the
ordinary test suite and the specified UI test. A linked test may check just
one outcome, including an explicit cancellation. Keep the earlier maps fixed.
"""
import argparse
import json
from pathlib import Path
import re

from port_status import Evidence, require
from progress import read, summarize
from ui_profiles import index, source_tree

ROOT = Path(__file__).resolve().parent
BASE = "c4e627ab65f7295189d2ab62d98bdcd4610d0743"

SCENARIOS = """@editor_keyboard_pointer_and_navigation
NEW_PROJECT|Пустой проект IDEF0 принимает первый блок с именем «Собрать заказ».
ARROW_TOOL|После соединения на листе появляется стрелка.

@folder_save_tracks_the_opened_tree_and_save_as_detaches
OPEN_PROJECT|После открытия project.ramus заголовок показывает имя рабочей папки.
SAVE_PROJECT|После обычного сохранения статус листа равен 2 при чтении папки с диска.
SAVE_PROJECT_AS|При дальнейшем сохранении статус 1 попадает в новый RSF, в рабочей папке остаётся 2.

@page_setup_updates_preview_dimensions_without_altering_diagram_sheets
PAGE_SETUP|После выбора A3 и книжной ориентации ширина и высота каждой страницы предпросмотра составляют 297 и 420 мм.

@print_preview_survives_queue_failure_and_retries_without_a_physical_device
PRINT|Учебная очередь отклоняет задание. Окно показывает ошибку и даёт повторить отправку.
Action.PreviewGridLayout|Переключение на сетку страниц оставляет выбранными исходные листы и сохраняет предпросмотр.

@about_copies_build_details_only_and_cancelled_exit_keeps_the_unsaved_edit
EXIT|Выход из изменённого проекта требует выбора. Отмена оставляет документ открытым с правками.
About|Скопированы четыре строки со сведениями о сборке, включая версию и масштаб. Имя проекта и путь исключены.

@temporary_browser_copy_requires_an_explicit_start_and_stops_after_reopening_the_menu
OPEN_WEB_SERVER|Локальный сервер чтения стартует только после выбора пользователя. Закрытие окна не останавливает его.

@report_xml_can_be_repaired_before_import_and_exported_without_overwriting_its_source
EXPORT_REPORT_TO_XML|Отмена замены при экспорте оставляет исходный шаблон XML без изменений.
IMPORT_REPORT_FROM_XML|Ошибочный XML отклоняется. После исправления шаблон добавляется только по кнопке.

@settings_templates_streams_and_help_close_without_writing_to_the_model
USER_TEMPLATES|Открытие и закрытие личной библиотеки оставляет RSF без изменений.
PROJECT_OPTIONS|После просмотра настроек проекта его байты и история не изменились.
SHOW_STREAMS|Окно «Потоки проекта» показывает сводку и закрывается без записи в модель.

@catalog_menu_reorders_and_nests_records_by_selection_then_restores_the_original
ADD|Новая запись «Архив» появляется после двух существующих.
ADD_CHILD|Новая дочерняя запись вложена в «Архив».
LEVEL_UP|После переноса из группы восстанавливается порядок корневых записей.
LEVEL_DOWN|После переноса в группу сверяется список дочерних записей.
MOVE_UP|Кнопка «Выше» меняет порядок соседей.
MOVE_DOWN|Кнопка «Ниже» возвращает прежний порядок соседей.

@short_command_enter_commits_the_whole_note_without_an_extra_line
EDIT|Подтверждение многострочного значения меняет ячейку, отмена возвращает пустую строку.

@dfds_role_actions_preserve_its_name_and_undo_the_process_detachment
BRAKE_DFDSROLE_CONNECTION|После разрыва связи остаётся имя «Экспедитор», отмена восстанавливает исходное содержимое проекта.
DFDS_ROLE_TOOL|Для роли показан связанный процесс «Приёмка».

@wrapping_preview_warns_about_a_single_block_on_the_new_sheet_without_editing
CREATE_LEVEL|Предпросмотр предупреждает об одном блоке. Закрытие формы оставляет лист и историю без изменений.

@properties_choose_each_standard_process_kind_and_a_sheet_status_in_the_visible_editor
VISUAL_OPTIONS|Панель показывает выбранный тип процесса и статус листа.
DIAGRAM_PROPETIES|Выбранный статус листа и имя автора модели сохраняются в RSF.

@accessible_catalog_removal_waits_for_confirmation_and_restores_the_original_order
REMOVE|Удаление требует подтверждения. После повторного открытия выбранная запись отсутствует, отмена возвращает её.

@only_a_complete_choice_commits_and_a_single_undo_restores_the_original_rows
JOIN_ROWS|Неполный выбор блокирует объединение. После подтверждения потомок переходит к оставшейся записи.

@report_browser_draws_all_tabs_and_refreshes
GENARATE|После изменения данных версия предпросмотра в окне отчёта совпадает с версией документа.

@dfd_objects_can_be_placed_reloaded_and_undone_after_a_cancelled_move
EXTERNAL_REFERENCE_TOOL|При повторном открытии диаграммы DFD сохранился объект внешней ссылки.
DATA_STORE_TOOL|При повторном открытии диаграммы DFD сохранилось хранилище.

@applying_dfds_role_style_filters_by_shared_member_and_keeps_other_dimensions
DFDS_ROLE_COPY_VISUAL|Оформление получают только роли с общим сотрудником. Размеры остаются прежними.

@new_object_defaults_do_not_repaint_existing_objects_or_require_a_second_undo
TEXT_TOOL|Цвет новой заметки сохраняется, отмена возвращает прежний лист.

@debugger_menu_steps_then_copies_the_actual_result_without_changing_the_project
RUN_JS_SCRIPT|После шага и продолжения выполнения отладчик копирует непустой результат.

@f1_guide_can_be_filtered_and_closed_without_touching_the_project
CONTEXT|F1 открывает справку. Повторное нажатие или Esc закрывает её.

@shift_export_writes_idl_and_web_files_beside_the_project_and_checks_overwrites
EXPORT_REPORT_TO_HTML|В HTML есть название модели. Вложения не добавлены без выбора пользователя.
ExportToIDL|После чтения IDL совпадают название первого процесса и число листов.

@settings_window_previews_shapes_and_both_table_palettes_without_writing_the_document
PROGRAM_OPTIONS|Выбор тёмной темы изменяет состояние окна настроек.

@edit_menu_transfers_the_process_and_child_sheet_only_on_paste
CUT|Начало переноса оставляет исходный лист целым. Esc отменяет перенос.
PASTE|На листе назначения появляются процесс и его дочерний блок. После открытия копии сверяется идентификатор потока.

@paste_without_system_text_works_and_a_real_paste_is_not_doubled_on_key_release
COPY|После копирования блока вставка без системного текста добавляет один блок.

@creating_the_destination_and_moving_a_branch_is_one_reversible_edit
MOVE_ROWS|При переносе в новый список сохраняются родительская связь и значение «0123». Отмена возвращает исходный RSF.

@aligning_a_block_or_sheet_and_switching_the_grid_respects_the_saved_project
IDEF0_NET|Переключение сетки меняет настройку, оставляя модель и её историю прежними.

@library_actions_leave_the_document_clean_and_application_is_one_undo_step
ADD_MODEL_TO_TEMPLATE|Личная библиотека запоминает рисунок «Заявки». Пустой выбор блокирует применение.

@block_menu_copies_only_the_chosen_styles_and_switches_to_the_inner_sheet
SET_LOOK_FOR_CHILDRENS|После передачи всего оформления сверяются шрифт, фон и цвет текста дочерних процессов.
SET_LOOK_FOR_CHILDRENS_FONT|При передаче одного шрифта у дочерних процессов остаются прежние цвета.
SET_LOOK_FOR_CHILDRENS_BACKGROUND|Передача заливки не меняет шрифт и цвет текста.
SET_LOOK_FOR_CHILDRENS_FOREGROUND|Передача цвета текста не меняет шрифт и фон.

@arrow_label_background_switch_in_properties_survives_reopen_and_undo
SET_TRANSPARENT_ARROW_TEXT|Настройка прозрачности подписи сохраняется в RSF. Текст «Счёт» остаётся прежним. Отмена возвращает исходные байты.

@new_sheet_tab_keeps_the_parent_and_its_selection_when_the_child_closes
OPEN_TAB|После открытия дочернего листа видны две вкладки. Закрытие возвращает родительский лист с выделенным блоком.

@block_actions_copy_a_branch_then_preview_and_undo_inserting_it_into_another_model
CREATE_PARALEL|Имя выгруженной ветви совпадает с именем процесса, исходный проект остаётся прежним.
LOAD_FROM_PARALEL|Предпросмотр оставляет проект прежним. После вставки и повторного открытия на дочернем листе есть содержимое.

@export_dialogs_explain_the_result_before_asking_for_a_destination
EXPORT_TO_IMAGES|Окно выбора листов для экспорта в изображения закрывается без изменения документа. Запись изображения проверяется отдельно.

@both_window_modes_are_reachable_in_the_view_menu_and_survive_reopening
WindowsControl.simple|Упрощённое расположение панелей сохраняется в настройках при неизменном проекте.
WindowsControl.classic|Классическое расположение панелей восстанавливается после чтения настроек.

@history_merge_and_relocation_can_be_dismissed_without_moving_the_selection
Action.ShowHistory|После открытия и закрытия истории ячейки остаются прежними выбор строки и порядок записей.

@chart_xml_and_set_edits_keep_the_same_live_source_through_deletion_and_undo
Action.CreateChart|График создаётся из выбранного классификатора. У версии из XML совпадают источник и поле суммы.
Action.CreateChartSet|В размещении нового набора есть два графика.
Action.DeleteChart|После удаления графика в наборе остаётся второй график. Отмена восстанавливает размещение.
Action.DeleteChartSet|После удаления набора его номер исчезает из списка. Отмена восстанавливает размещение.

@chart_preferences_keep_the_live_series_when_the_type_changes_and_undo_cleanly
Action.ChartPreferences|Смена типа со столбчатой на линейчатую сохраняет источник и поля. После отмены восстанавливается исходный RSF.

@chart_and_table_refresh_after_edits
Action.OpenChart|В окне открывается выбранный график. Изменение значения обновляет таблицу и предпросмотр.
Action.OpenChartSet|После выбора набора предпросмотр возвращает результат без ошибки.

@cancelled_source_and_module_removal_leave_the_last_saved_function_available
Action.AddModule|Новый модуль хранит исходный текст. Вызов twice(21) возвращает 42.
Action.OpenModule|После повторного открытия модуля и отмены удаления сохранённый код остаётся прежним.
Action.RemoveModule|После подтверждения удаления исходный текст модуля становится недоступным. Отмена восстанавливает проект.

@report_form_label_is_a_separate_persisted_section_and_an_undo_step
Action.AddLabel|После открытия сохранённого шаблона «Новая надпись» присутствует отдельным разделом. Изменение отменяется за один шаг.

@report_form_inserts_and_removes_one_column_or_a_whole_section
Action.AddTable|Новая таблица добавляется последним разделом. После добавления и удаления столбца сверяется число столбцов в RSF.

@jssp_import_rejects_bad_text_then_checks_the_draft_before_export
Action.ExportReportToJSSP|Текст выгруженного JSSP совпадает с внесённым в проект.
Action.ImportReportFromJSSP|Некорректная кодировка останавливает импорт. Верный черновик проверяется до добавления в проект.

@the_editor_receives_only_a_copy_and_saves_back_to_its_path
HTMLEditor.OpenInEditor|Внешняя программа получает один путь. Из временной копии читается записанный этой программой текст.

@accessible_project_tree_exposes_every_section_and_opens_sheets_separately_from_folding
OpenFunction|Выбор в дереве открывает соответствующий лист, а у вложенного элемента выделяет блок.

@external_text_opens_a_list_preview_and_accepting_is_a_single_undo
Action.CreateFromText|Вставка двух строк даёт два выделенных блока. До подтверждения лист сохраняется без изменений.

@report_overview_exports_a_whole_workbook_and_preserves_a_nested_catalog
Action.ExportToExcel|В двух листах XLSX совпали заголовки и строки. Отмена перезаписи сохраняет исходную книгу.

@workbook_form_opens_a_real_xlsx_selects_both_tabs_and_undoes_in_one_step
Action.ImportFromExcel|Импорт двух листов начинается по подтверждению. После импорта сверяются значения строк и отмена.

@exchange_window_imports_chart_on_request_and_restores_the_original_in_one_step
Action.ImportQualifiers|При явном включении графиков импортированные данные совпадают с источником. Проверены отмена и повтор.

@matrix_menu_creates_a_relation_with_the_chosen_row_source_and_can_undo_it
Action.CreateElementList|В сохранённой матрице «Согласуют» сверяются классификаторы строк и столбцов, а также отсутствие начальных связей.

@formula_editor_applies_one_undoable_change
Action.SetFormula|Применение формулы даёт значение 9. Отмена удаляет формулу и очищает ячейку.

@new_attribute_pastes_rows_and_can_be_undone_in_one_step
CreateAttribute|У нового поля сохранён выбранный порядок вариантов. Отмена возвращает исходный RSF.

@free_definition_can_be_created_edited_shared_detached_and_restored
DeleteAttribute|Используемое поле защищено от удаления. После отвязки его можно удалить и восстановить отменой."""


def assignments(text=SCENARIOS):
    result = {}
    test = None
    for line in text.splitlines():
        if line.startswith("@"):
            test = line[1:]
            require(re.fullmatch(r"[a-z0-9_]+", test), f"Проверьте имя теста · {test}")
        elif line:
            key, _, statement = line.partition("|")
            require(test and key and statement and "|" not in statement,
                    f"Нужны имя команды, тест и ожидаемый результат · {line}")
            require(key not in result, f"Две проверки одного действия · {key}")
            result[key] = (test, statement)
    return result


def baseline():
    old = read(ROOT / "coverage_54.json")
    require(old["revision"] == BASE, "Другой коммит в исходном замере")
    expected = summarize(old)["matched_actions"]["missing"]
    named = assignments()
    require(set(expected) == named.keys(), "Перечень должен совпадать с пропусками №54")
    return {key: named[key] for key in expected}


def find_matches(named, info, data, ordinary):
    names = {}
    for i, full in enumerate(data["tests"]):
        names.setdefault(full.rsplit("::", 1)[-1], []).append(i)
    result = {}
    for key, (test, expected) in named.items():
        ids = names.get(test, [])
        require(len(ids) == 1, f"Тест отсутствует или неоднозначен · {test}")
        sites = info["references"].get(key, [])
        matched = sorted(ref for ref in sites if ordinary.get(ref) is True
                         and ids[0] in (data["sites"].get(ref) or []))
        result[key] = {
            "test": data["tests"][ids[0]], "expected": expected,
            "matched": matched,
        }
    return result


def audit(data, coverage):
    index(data, coverage)  # validates revision, compiler, complete test list and per-line indexes
    info = summarize(coverage)
    ordinary = {f"{p}#L{n}": hit for p, n, hit, _ in coverage["command_lines"]}
    rows = find_matches(baseline(), info, data, ordinary)
    by_kind = info["matched_actions"]
    first = set(by_kind["primary"]) | set(by_kind["additional"])
    checked = {key for key, row in rows.items() if row["matched"]}
    all_keys = first | set(by_kind["missing"])
    require(checked <= all_keys, "За пределами списка измеряемых команд")
    return {
        "revision": coverage["revision"], "base": BASE, "rows": rows,
        "distinct_tests": len({r["test"] for r in rows.values()}),
        "confirmed": len(checked), "count": len(rows),
        "original": len(first), "additional": len(checked - first),
        "combined": len(first | checked), "total": len(all_keys),
        "without_match": sorted(all_keys - first - checked),
    }


def markdown(data, result, version):
    require(source_tree() == data["rust_tree"], "Для ссылок нужна та же версия исходников Rust")
    evidence = Evidence(None)
    base = f"https://github.com/Merrcurys/Tamus/blob/{result['revision']}/"
    lines = [
        f"# Проверка команд редактора · сборка №{version}", "",
        "В таблице для каждой команды указан ожидаемый результат и тест, который его проверяет. "
        "Для поиска других тестов того же обработчика откройте [список тестов](UI_TESTS.md).", "",
        f"Из **{result['count']}** действий, для которых в [замере №54](checks/coverage_54.json) "
        "назначенный тест не дошёл до указанной строки, в новом прогоне совпадение найдено "
        f"для **{result['confirmed']}**. Число разных тестов в дополнительном списке — {result['distinct_tests']}. "
        "Один тест может проверять несколько действий.", "",
        f"В №{version} по прежним спискам совпадений **{result['original']} из {result['total']}**. "
        f"Новых совпадений по этой таблице — **{result['additional']}**. Без повторов получилось "
        f"**{result['combined']} из {result['total']}**. Строка засчитывается, только если она "
        "выполнилась и в общем прогоне, и при отдельном запуске выбранного теста. "
        "Для действий с несколькими ссылками достаточно одной общей строки.", "",
        "Тесты для этой таблицы выбраны по коду и профилям №54 до повторного замера. "
        "Указан конкретный проверяемый результат. Например, проверка открытия диалога экспорта "
        "и его отмены ничего не говорит о записи файлов. Перечень ожидаемых результатов составлен вручную. "
        "По профилям LLVM можно воспроизвести факт исполнения строки. Правильность поведения "
        "оценивается по утверждениям в исходнике теста.", "",
        f"[Таблица действий]({base}ACTIONS.md) · [Все тесты редактора](UI_TESTS.md) · "
        f"[Исходные назначения]({base}checks/ui_scenarios.py) · [Покрытие кода](COVERAGE.md)", "",
        "| Действие Ramus | Что проверяет тест | Тест | Строка в обоих прогонах |",
        "| --- | --- | --- | --- |",
    ]
    for key, row in result["rows"].items():
        name = row["test"].rsplit("::", 1)[-1]
        link = evidence.link(name).split("](", 1)[1][:-1]
        locations = " · ".join(f"[{r.split('/')[-1]}]({base}{r})" for r in row["matched"])
        lines.append(f"| `{key}` | {row['expected']} | [Код]({base}{link}) | {locations or '—'} |")
    lines.extend(["", "## Как пересчитать", "",
                  "Используйте Python 3.10 или новее. Для вывода Markdown дерево `rust/` должно совпадать с ревизией замера. "
                  "Понадобятся два профиля этой сборки и исходный список №54. См. [подготовку исходников](AGENTS.md#отчёты-из-скриптов).",
                  "", "```sh",
                  f"python3 -B checks/ui_scenarios.py {version}",
                  f"python3 -B checks/ui_scenarios.py {version} --json",
                  f"python3 -B checks/ui_scenarios.py {version} --markdown",
                  "```", ""])
    return "\n".join(lines)


if __name__ == "__main__":
    cli = argparse.ArgumentParser(description="Сверка дополнительных проверок команд в окне редактора")
    cli.add_argument("version", type=int)
    mode = cli.add_mutually_exclusive_group()
    mode.add_argument("--markdown", action="store_true")
    mode.add_argument("--json", action="store_true")
    args = cli.parse_args()
    version = args.version
    data = read(ROOT / f"ui_profiles_{version}.json")
    result = audit(data, read(ROOT / f"coverage_{version}.json"))
    if args.markdown:
        print(markdown(data, result, version), end="")
    elif args.json:
        print(json.dumps(result, indent=2, ensure_ascii=False))
    else:
        print(f"Дополнительно сверено · {result['confirmed']} из {result['count']}")
        print(f"Ранее назначенные тесты · {result['original']} из {result['total']}")
        print(f"Оба списка без повторов · {result['combined']} из {result['total']}")
        print("Без совпадений ·", ", ".join(result["without_match"]) or "нет")
