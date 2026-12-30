#!/usr/bin/env python3
"""Check all fixed ACTION_COMMAND_KEY values in the reference build."""
import argparse
from collections import Counter, defaultdict
from copy import copy
from pathlib import Path
import re
import subprocess

from port_status import (
    COMMANDS, Evidence, FRAME, JAVA, RAMUS, ROOT, STATUS, VERSION, code, commands as frame_commands,
    percent, read, require,
)

DOC = ROOT / "ACTIONS.md"
SOURCE = Path(__file__).with_name("RamusActions.java")
STANDARD = "gui-qualifier/src/main/java/com/ramussoft/gui/StandardFilePlugin.java"
# Fixed keys are resolved against the same source revision as the registrations.
CONSTANTS = {
    "MainFrame.OPEN_WEB_SERVER": FRAME,
    **{f"ACTION_{key}": STANDARD for key in ("PAGE_SETUP", "PRINT", "PRINT_PREVIEW")},
}
DYNAMIC = {
    "info.getName()": "Название темы Swing",
    "factory.findPluginForViewId(view.getId()).getString(view.getId())": "Окно плагина",
    "factory.getPluginForWorkspace(workspace).getString(workspace)": "Рабочее пространство",
    "name": "Команды главного окна",
    "action": "Редактирование потоков",
}

# Section headers alternate with key(s) | Rust file | source marker |
# exact Rust test (or ~ for partial coverage, - for no counterpart) | result.
MAPPING = """Окно и справка
About|about|fn show(|only_a_build_number_and_abbreviated_revision_are_shown|Версия, платформа, лицензия и сборка
Help.Content|guide|fn show(|every_view_resolves_to_existing_content_and_the_manual_contains_no_empty_topics|Справка по разделам редактора и командам
WindowsControl.simple WindowsControl.classic|panels/docking|fn window_modes(|simple_and_classic_modes_preserve_the_chosen_layout_without_changing_the_project|Простое или классическое управление панелями, вкладки, перемещение и плавающие панели
RegisterApplication|||-|Регистрация демоверсии Ramus по серийному номеру. В выбранной редакции Ramus она отключена. В Tamus такой регистрации нет
OpenInNewWindows|companion|fn open_table_window(|second_table_window_shares_live_data_and_undo_but_keeps_its_own_selection|Новое окно классификаторов и матриц с общим документом и отменой
Совместная работа и версии
Action.ChangePassword|team/personal|fn personal_form(|changing_my_key_reconnects_without_losing_local_changes_or_authority|Самостоятельная смена секрета для входа. У Tamus это персональный ключ, смены пароля старого сервера Java нет
Action.EditUsers|admin/mod|fn open_admin(|administrator_changes_permissions_only_after_review_and_waits_for_the_host|Пользователи, роли, группы и права на компьютере сервера Tamus. Отзыв и замена личных ключей. Подключение к базе Java не поддерживается
Action.AddBranchChild|team/branches|active.create_branch(|child_uses_the_selected_server_version_and_switches_only_this_window|Создать ветку проекта Tamus от выбранной опубликованной версии и открыть её с отдельным журналом
Action.ActivateBranch|team/branches|fn choose(|switch_previews_an_unchanged_head_and_uses_the_shared_save_prompt|Открыть выбранную ветку Tamus в текущем подключении с подтверждением перед заменой документа. Переключение других рабочих мест и базы Java не выполняется
Action.EditBranchComment|team/branches|fn branch_annotated(|comment_updates_the_selected_row_without_leaving_the_active_draft|Править описание ветки Tamus с проверкой одновременных изменений и без замены локальной копии
Action.ShowHistory|catalog/history|fn cell_history_dialog(|history_picker_finds_earlier_values_and_restores_as_a_new_undoable_change|Посмотреть журнал ячейки из RSF. Включить запись простых полей и восстановить сохранённое значение. В части старых событий нет значений
Refresh|team/refresh|fn reload_shared(|refresh_downloads_a_verified_version_once_and_keeps_edits_for_review|Обновить общий проект Tamus с сервера, пересчитать представления и сохранить свои правки до выбора версии
Графики
Action.CreateChart|charts|fn new_chart(|chart_set_and_files_roundtrip|Новый график по данным
Action.CreateChartSet|charts|p.add_chart_set(name, entries);|chart_set_and_files_roundtrip|Набор с расположением нескольких графиков
Action.ChartPreferences|charts|fn edit_chart(|values_are_live_missing_categories_and_negative_axes|Редактирование типа и полей графика
Action.OpenChart Action.OpenChartSet|charts|fn chart_view(|chart_set_and_files_roundtrip|Отображение графика или набора
Action.DeleteChart Action.DeleteChartSet|charts|p.delete_chart(|chart_set_and_files_roundtrip|Удаление с обновлением состава набора
Отчёты и скрипты
Action.AddModule Action.OpenModule|scripts|fn open_module(|module_and_report_drafts_only_touch_the_document_on_apply|Создать или открыть модуль проекта
Action.RemoveModule|scripts|p.remove_module(|unsupported_modules_have_no_effect_and_round_trip_unchanged|Удалить модуль с проверкой зависимостей
Action.AddLabel|reports/form|"+ Надпись"|report_component_editing_survives_save_undo_and_template_exchange|Надпись в шаблоне
Action.AddTable|reports/form|"+ Таблица"|new_linked_table_preserves_earlier_sections_and_round_trips_in_one_undo|Добавить раздел с таблицей
Action.AddTableColumn|reports/form|"+ Столбец"|report_component_editing_survives_save_undo_and_template_exchange|Добавить столбец отчёта
Action.RemoveReportSelectedComponents|reports/form|items.remove(i)|report_component_editing_survives_save_undo_and_template_exchange|Удалить выбранный раздел или столбец
Action.OpenReport|reports/mod|fn reports(|report_browser_draws_all_tabs_and_refreshes|Просмотр и редактирование отчёта
Action.SaveScript|scripts|fn apply(|module_and_report_drafts_only_touch_the_document_on_apply|Записать скрипт в проект
Action.ExportReportToJSSP|reports/mod|db.jssp(id)|report_source_exchange_preserves_unicode_and_escaped_values|Экспорт текста JSSP
Action.ImportReportFromJSSP|scripts|fn import(|report_source_exchange_preserves_unicode_and_escaped_values|Загрузка JSSP для проверки и применения
Action.ExportReportToXML|reports/mod|.report_xml_output(id, &self.report.selection())|exchange_a_report_template_as_xml_then_generate_html_on_the_target|Экспорт шаблона XML
Action.ImportReportFromXML|reports/mod|fn import_report(|exchange_a_report_template_as_xml_then_generate_html_on_the_target|Импорт шаблона XML
Action.ExportReportToFile|/report/jssp/docbook|pub fn report_xml_output(|export_docbook_writes_evaluated_xml_for_selected_rows_and_keeps_source|Выполнить DocBook с отбором и сохранить готовый XML. Вложение стандартного табличного шаблона требует адаптации
Format.HTML|scripts|fn format_markup(|formatting_a_template_can_be_undone_without_changing_the_project_or_formulas|Расставить отступы в черновике JSSP и вернуть исходник, показать форматированный HTML
JavaScriptConsole|console/debugger|fn show(|debugger_stops_at_a_function_shows_data_and_preserves_the_unsaved_draft|Отладчик команды JavaScript в Tamus, пошаговое выполнение, точки остановки, стек вызовов, значения и вывод. Ограничен поддерживаемым языком Tamus без Rhino, Java и внешних вызовов
HTMLEditor.OpenInEditor|catalog/description/external|fn start(|copy_does_not_replace_a_draft_until_review_and_an_explicit_save|Открыть копию исходного текста в выбранном редакторе и проверить изменения до сохранения
HTMLEditor.Options|catalog/description/external|fn remember(|external_editor_is_an_explicit_local_option_with_a_single_literal_path|Выбрать или забыть внешнюю программу. Имя хранится только в настройках пользователя
Файлы, настройка и основные команды
NewProject|files|Project::new(&name, kind)|new_project_save_as_open_and_save_preserve_all_three_notations|Создать модель с выбором нотации
FileOpen|files|WorkingCopy::open|new_project_save_as_open_and_save_preserve_all_three_notations|Открыть файл или каталог
FileSave|files|fn save_current(|new_project_save_as_open_and_save_preserve_all_three_notations|Сохранить с проверкой на внешние изменения
FileSaveAs|files|WorkingCopy::save_as_tamus(&path, self.project())|new_project_save_as_open_and_save_preserve_all_three_notations|Записать проект под новым именем
Action.Exit|panels|Request::Quit|native_caption_commands_are_independent_from_save_and_undo|Выход с проверкой несохранённых правок
Undo|mod|self.doc.undo();|a_short_undo_or_redo_chord_uses_the_modifiers_from_its_own_event|Отмена
Redo|mod|self.doc.redo();|a_short_undo_or_redo_chord_uses_the_modifiers_from_its_own_event|Повтор
ProjectPreferences|project_options|fn project_options(|project_options_target_the_base_function_from_a_child_and_undo_every_field_together|Реквизиты, статус и читатели проекта. Размер по умолчанию, исключения и раздельное масштабирование рисунков и текста
ApplicationPreferences|settings/mod|fn settings_dialog(|application_settings_apply_atomically_and_survive_restart_without_editing_the_model|Оформление новых объектов, таблицы и матрицы, параметры сервера, повторное открытие и поведение редактора
ModelProperties|properties|.edit_group("Свойства модели", property_group(ui)|round_trip_and_decompose|Свойства модели
streams|streams/register|fn open_register(|register_tracks_unsaved_names_links_and_roles_and_removes_only_unreferenced_rows|Список потоков со связанными объектами, поиском по названию и составу
open_web_server|preview|fn preview_dialog(|local_preview_reloads_the_explicit_snapshot_without_exposing_attachments_or_writing_files|Запустить временный сервер проекта на этом компьютере, открыть системный браузер и вручную обновить копию без вложений
Action.PageSetup|print|fn controls(|marks_start_in_tree_order_and_invalid_margins_block_output|Выбрать бумагу, масштаб, ориентацию и поля
Action.PrintPreview|print|fn previews(|printed_pages_keep_physical_selection_and_cannot_reuse_a_wrong_preview|Предпросмотр страниц
Action.Print|print|fn start(|sends_pdf_and_exact_options_to_a_local_test_double_without_submitting_real_jobs|Отправка задания Windows или CUPS
Модели и обмен данными
CreateFunction|files|p.add_model(name,*notation)?|nested_model_tree_survives_rsf_and_directory|Модель в текущем проекте
OpenFunction|mod|fn go(|switch_models_and_edit_both_without_losing_their_original_diagrams|Открыть диаграмму из дерева
DeleteModel|organize|p.delete_model_entry(*key)|transient_model_removal_and_undo|Удалить с проверкой и отменой
Action.CreateFromText|processes|fn open_processes(|avoid_existing_blocks_labels_notes_and_forks_and_undo_the_whole_list_once|Блоки из строк текста
Action.HandCopy|canvas/brush|fn brush_click(|paintbrush_samples_once_across_tabs_and_shift_keeps_target_dimensions|Взять образец оформления и нанести щелчком на другие объекты, в том числе на другом листе. Shift сохраняет размер
loadModelsFromFile|transfer|fn accept_transfer(|imported_hierarchy_and_joint_ids_survive_undo|Перенос выбранной модели или поддерева
ImportFromIDL|/idl/mod|fn from_idl(|editable_idef0_across_encodings_and_archives|Чтение IDL
ExportToIDL|files|m.idl(encoding)|editable_idef0_across_encodings_and_archives|Вывод активной модели в IDL
Action.ExportToExcel|catalog|fn export_workbook(|workbook_preserves_tree_codes_typed_dates_and_literal_formulas|Книга с выбранными классификаторами
Action.ImportFromExcel|catalog/workbook/mod|fn open_workbook_import(|multi_sheet_import_preserves_nested_rows_and_rolls_back_the_whole_group_on_error|Импорт листов книги
Action.ImportQualifiers|exchange|fn commit_exchange(|catalog_import_matches_full_paths_and_updates_only_explicit_records_once|Добавить выбранные классификаторы из RSF. Создать отдельно, сохранить совпадения или обновить заполненные значения
Action.ExportQualifiers|/transfer/catalogs|fn copy_catalogs(|classifier_only_rsf_has_selected_records_and_required_links_but_no_diagrams_or_unrelated_files|Выгрузить RSF без диаграмм. Переносятся выбранные записи с предками, ссылками и формулами, вложения по желанию
Action.PreviewGridLayout|print/overview|fn overview(|printed_pages_keep_physical_selection_and_cannot_reuse_a_wrong_preview|Сетка выбранных физических страниц, включая части многолистовой диаграммы
Action.PreviewColumnLayout|print/overview|fn new(|grid_and_column_preserve_sheet_parts_and_limit_rendering_to_visible_rows|Непрерывный вертикальный просмотр выбранных страниц в одну колонку
Навигация по проекту
GoBack|browser/mod|fn back(|browser_back_restores_filter_scroll_and_page_after_a_failed_visit|Вернуться к предыдущему документу
GoForward|browser/mod|fn forward(|browser_forward_reuses_the_original_document_and_changes_branch_only_on_success|Перейти вперёд
toStart|browser/mod|fn home(|browser_home_uses_offline_articles_and_keeps_the_project_untouched|Оглавление открытого проекта
refresh_current_page|browser/controls|Button::new("Обновить")|browser_refresh_replaces_the_page_without_extending_navigation_history|Обновить открытую страницу
Action.ExportToHTML|panels|Проект для браузера|offline_project_links_are_complete_and_downloads_are_optional|Страницы проекта и отчёты в формате HTML
Матрицы
Action.CreateElementList|catalog|"+  Матрица"|catalog_tree_attributes_and_projections|Новая матрица между двумя списками
Action.EListProperties|catalog/matrix/labels|fn open_matrix_labels(|titles_and_available_roles_survive_a_round_trip_and_do_not_change_cell_values|Название и метки связи
Action.OpenElementList|catalog/matrix/manage|fn matrix_mode(|opening_a_matrix_in_two_modes_does_not_change_its_links|Два списка
Action.OpenElementListInTable|catalog/matrix/manage|fn matrix_mode(|opening_a_matrix_in_two_modes_does_not_change_its_links|Табличный вид
Action.DeleteElementList|catalog/matrix/manage|fn open_matrices(|deletion_is_one_undo_step_and_requires_review|Удаление матрицы с подтверждением
Action.ElementList.Revert|catalog/matrix/axes|fn flip(|swapping_axes_preserves_the_selection_and_writes_only_the_displayed_link|Поменять оси в таблице и двух списках без изменения направления связей
Классификаторы, атрибуты и записи
Action.OpenQualifier|catalog|fn catalogue(|keyboard_explores_catalog_tree_and_opens_the_visible_name_without_an_edit|Открыть таблицу классификатора
QualifierPreferencies|catalog/options/mod|fn open_catalog_options(|catalog_preferences_share_the_field_order_naming_icons_formula_and_history_editors|Свойства классификатора, набор и порядок полей, имя, значки, формулы и запись истории
TableViewPreferencies|catalog/tree|let hidden = self.tree.columns.entry(q).or_default();|saved_view_undo_redo_and_reordering_after_an_edit|Колонки и иерархии представления
Action.QualifiersQualifierAttributes|catalog/options/list|fn show(|the_catalog_list_owns_distinct_fields_on_its_nodes_with_undo_and_roundtrip|Настройка столбцов списка классификаторов и отдельных значений его записей
Action.CheckAll Action.UncheckAll|exchange|fn mark_all(|bulk_checks_include_filtered_out_records_and_preserve_other_lists|Отметить все записи выбранного списка, включая скрытые фильтром, или снять отметки. При создании таблицы можно выбрать сразу все поля
Action.ConvertQualifierToElements|catalog/transform|fn open_catalog_transform(|nested_tables_become_a_single_hierarchy_with_the_union_of_fields|Собрать группу в таблицу
Action.ElementsToQualifier|catalog/transform|fn open_catalog_transform(|promotion_reuses_shortcuts_keeps_stream_status_and_combines_back_to_the_same_content|Разделить записи первого уровня на классификаторы
Action.CopyTableElementToOtherElement|catalog/table_rows|fn table_rows_dialog(|copying_selected_table_rows_preserves_attachments_and_uses_the_new_rate|Копирование строк к другому владельцу с отдельными файлами
Action.MoveTableElementToOtherElement|/catalog/table_rows|fn transfer_table_rows(|moving_table_rows_keeps_their_ids_and_recomputes_dependent_cells_in_one_step|Перенос выбранных строк без замены номера с пересчётом автоматических формул
Action.JoinElements|catalog/combine|fn start_combine(|consolidate_descendants_and_distinct_typed_values_without_reinterpreting_integer_ids|Объединить записи с разрешением конфликтов
Action.Recalculate|catalog|Project::recalculate|formulas_persist_and_follow_ids|Пересчёт формул
Action.SelectUnconnected|catalog/unlinked|fn select_unlinked(|select_unconnected_marks_only_visible_unlinked_leaves_and_rechecks_before_removing|Выбрать несвязанные листовые строки из текущего показа, скопировать список или удалить одним шагом с подтверждением
Action.SetElementQualifier|catalog/relocate|fn start_relocate(|move_overlapping_branches_in_source_order_and_keep_references|Изменить классификатор элемента
Action.SetFormula|formulas|fn start_formula(|nested_and_cross_catalog|Формула для ячейки или столбца
Action.SortByName|catalog/tree|fn sort_fields(|sorting_fields_keeps_titles_first_and_does_not_change_other_tables|Упорядочить записи по уровням или столбцы по названию с учётом начального числа. Отличия возможны в системной сортировке Java
AttributePreferencies|catalog|Настройка атрибута|free_definition_can_be_created_edited_shared_detached_and_restored|Параметры поля
CollapseAll ExpandAll|organize|fn fold_models(|folding_all_models_includes_nested_folders_and_locating_only_reopens_the_active_path|Свернуть и развернуть все папки и листы в дереве моделей или записи в классификаторе
CreateAttribute|catalog|fn new_column(|independent_definitions_are_shared_by_number_and_keep_selection_order|Создание поля
CreateChildElement|catalog|fn new_item(|catalog_tree_attributes_and_projections|Новая запись под родительской
CreateElement|catalog|fn new_item(|catalog_tree_attributes_and_projections|Новая запись или вложенная строка
DeleteAttribute|catalog/library/mod|fn remove(|detach_empty_column_preserves_shared_values_then_only_unbound_fields_can_be_retired|Отвязка и удаление свободных определений
DeleteElement|catalog/review|fn request_removal(|catalog_tree_attributes_and_projections|Удаление записи, вложенной строки или свободного потока
MoveAttributeUp MoveAttributeDown|catalog|p.db.set_column_order(*q, &order)?;|reordering_fields_changes_only_the_chosen_classifier_and_survives_reload|Порядок столбцов в классификаторе
SetElementIcon|catalog/icons/mod|fn start_icons(|preset_for_multiple_records_is_one_reversible_edit_and_filter_never_changes_selection|Значок одной или нескольких записей"""


def commands():
    sites = subprocess.check_output(
        ["java", "-Dfile.encoding=UTF-8", "-Dstdout.encoding=UTF-8",
         "-XX:TieredStopAtLevel=1", SOURCE, RAMUS], text=True, encoding="utf-8"
    )
    keys = defaultdict(list)
    dynamic = []
    resolved = set()
    for entry in sites.splitlines():
        file, line, key = entry.split("\t")
        where = f"[{Path(file).stem} {line}]({JAVA}{file}#L{line})"
        if key.startswith(":"):
            name = key[1:]
            if name in DYNAMIC:
                dynamic.append((name, where))
                continue
            require(name in CONSTANTS, f"Непроверенный аргумент {entry}")
            field = name.rsplit(".", 1)[-1]
            pattern = rf'public static final String {field}\s*=\s*"([^"]+)"'
            found = re.findall(pattern, read(RAMUS / CONSTANTS[name]))
            require(len(found) == 1, f"Проверьте константу {name}")
            key = found[0]
            resolved.add(name)
        keys[key].append(where)
    require(resolved == CONSTANTS.keys(), "Изменился набор констант")
    require(Counter(k for k, _ in dynamic) == Counter(DYNAMIC.keys()),
            "Проверьте список динамических имён")
    return keys, dynamic


def rows(sites, evidence):
    seen = set()
    groups = defaultdict(list)
    section = None
    for line in MAPPING.splitlines():
        if "|" not in line:
            require(line and line not in groups, f"Проверьте раздел {line}")
            section = line
            continue
        keys, path, needle, test, title = line.split("|")
        require(section and title and test, f"Проверьте аннотацию {keys}")
        state = test if test in STATUS else "+"
        require((state == "-") == (not path and not needle), f"Нет ссылки для {keys}")
        link = "—"
        if path:
            rel = (path[1:] if path.startswith("/") else "desktop/" + path) + ".rs"
            link = code(f"rust/{rel}", needle, Path(rel).name)
        proof = evidence.link(test) if state == "+" else "—"
        for key in keys.split():
            require(key in sites and key not in seen, f"Нет или повторяется {key}")
            seen.add(key)
            groups[section].append((key, state, title, link, proof))
    require(seen == sites.keys(), f"Без статуса остались {sites.keys() - seen}")
    return groups


# Cross-window actions are counted once. Do not equate every shared test,
# source file, spelling, or keyboard shortcut with a duplicate operation.
OVERLAP = """NEW_PROJECT NewProject Создание проекта
OPEN_PROJECT FileOpen Открытие проекта
SAVE_PROJECT FileSave Сохранение
SAVE_PROJECT_AS FileSaveAs Сохранение под другим именем
EXIT Action.Exit Выход
PAGE_SETUP Action.PageSetup Параметры страницы
PRINT_PREVIEW Action.PrintPreview Просмотр перед печатью
PRINT Action.Print Отправка на печать
OPEN_WEB_SERVER open_web_server Локальная публикация проекта
EXPORT_REPORT_TO_XML Action.ExportReportToXML Выгрузка шаблона XML
IMPORT_REPORT_FROM_XML Action.ImportReportFromXML Загрузка шаблона XML
EXPORT_REPORT_TO_HTML Action.ExportToHTML Вывод HTML
ADD CreateElement Создание записи
ADD_CHILD CreateChildElement Дочерняя запись
REMOVE DeleteElement Удаление записи
JOIN_ROWS Action.JoinElements Объединение записей
MOVE_ROWS Action.SetElementQualifier Перенос записей между классификаторами
IDEF0_UNDO Undo Отмена
IDEF0_REDO Redo Повтор
MODEL_PROPETIES ModelProperties Свойства модели
PROJECT_OPTIONS ProjectPreferences Параметры проекта
PROGRAM_OPTIONS ApplicationPreferences Настройки приложения
LOAD_FROM_PARALEL loadModelsFromFile Перенос модели из файла
GO_NEXT GoForward Следующая страница
GO_BACK GoBack Предыдущая страница
GO_HOME toStart Начальная страница
SHOW_STREAMS streams Список потоков
CONTEXT Help.Content Справка"""


def across_windows(sites, groups, evidence):
    # Recheck the frame in the same process, with the same passing test log.
    main = copy(evidence)
    main.used = set()
    frame_report = "\n".join(frame_commands(main))
    require(frame_report in read(ROOT / "PORTING.md"), "Обновите PORTING.md")
    frame = {key: state for key, state, *_ in (r.split("|") for r in COMMANDS.splitlines())}
    actions = {key: state for entries in groups.values() for key, state, *_ in entries}
    lines = {}
    pattern = r'^\s*(?:public|private|protected) static final String (\w+)\s*=\s*"([^"]+)"'
    for i, line in enumerate(read(RAMUS / FRAME).splitlines(), 1):
        m = re.match(pattern, line)
        if m:
            lines[m[1]] = (i, m[2])
    require(lines.keys() == frame.keys(), "Перепроверьте строковые константы главного окна")
    pairs = [row.split(" ", 2) for row in OVERLAP.splitlines()]
    left = {key for key, _, _ in pairs}
    right = {key for _, key, _ in pairs}
    require(len(left) == len(right) == len(pairs) and left <= frame.keys() and right <= actions.keys(),
            "Неизвестная или повторная пара команд")
    same = {(key, word) for key, (_, word) in lines.items() if word in sites}
    require(same <= {(a, b) for a, b, _ in pairs}, "Не разобраны совпадающие имена")
    states = Counter(v for k, v in frame.items() if k not in left)
    states.update(v for k, v in actions.items() if k not in right)
    for a, b, _ in pairs:
        states[frame[a] if frame[a] == actions[b] else "~"] += 1
    n = sum(states.values())
    require(n == len(frame) + len(actions) - len(pairs), "Ошибка при объединении перечней")
    yield f"## Действия без повторов · {states['+']} из {n} · {percent(states['+'], n)}"
    yield ""
    yield ("Одинаковые команды главного окна и плагинов учтены один раз. "
           "Процент показывает, для какой доли команд найден проверяемый аналог в Tamus. "
           f"Осталось {n - states['+']}. Частичный аналог есть у {states['~']}, прямого аналога нет у {states['-']}.")
    yield ""
    yield "| Источник | Всего | Есть | Часть | Нет |"
    yield "| --- | ---: | ---: | ---: | ---: |"
    for title, subset in [("[Главное окно](PORTING.md)", frame.values()),
                          ("Окна и плагины", actions.values())]:
        counts = Counter(subset)
        yield f"| {title} | {sum(counts.values())} | {counts['+']} | {counts['~']} | {counts['-']} |"
    yield f"| **Без повторов** | **{n}** | **{states['+']}** | **{states['~']}** | **{states['-']}** |"
    yield ""
    yield (f"Из {len(frame)} констант главного окна и {len(actions)} фиксированных имён в окнах и плагинах "
           f"получилось {len(frame)} + {len(actions)} − {len(pairs)} = {n} действий. "
           f"Объединены {len(pairs)} пар по назначению. В {len(same)} из них совпадает и строковое значение. "
           "Сами перечни извлечены из исходников. Соответствия и границы действий проверены вручную. "
           "Каждое действие имеет один голос. Пара зачтена только при наличии аналога с тестом для каждого имени. "
           f"Число разных тестов Rust для двух перечней — {len(main.used | evidence.used)}.")
    yield ""
    yield ("Полные таблицы содержат ссылки на Java, Rust и тесты. Например, открытие страницы встроенного браузера "
           "и локальная публикация проекта считаются разными действиями. Выгрузка отчёта и выгрузка страниц в HTML "
           "объединены консервативно. Выбор записей в списке потоков и выбор несвязанных строк классификатора "
           "различаются и по объекту, и по обработчику.")
    yield ""
    # Use exactly the scored entries. Any change to a previously completed
    # pair or main-window action must also appear in this short checklist.
    remaining = []
    overlap = {b: a for a, b, _ in pairs}
    for section, entries in groups.items():
        for key, state, title, _, _ in entries:
            if key in overlap and frame[overlap[key]] != state:
                state = "~"
                title = f"У пары с {overlap[key]} расходится статус. Проверьте оба варианта."
            if state != "+":
                origin = sorted(sites[key])[0].split("](", 1)[1][:-1]
                remaining.append((state, section, key, title, origin))
    for row in COMMANDS.splitlines():
        key, state, _, _, title = row.split("|", 4)
        if key not in left and state != "+":
            remaining.append((state, "Главное окно", key, title, f"{JAVA}{FRAME}#L{lines[key][0]}"))
    require(Counter(item[0] for item in remaining) == Counter({k: v for k, v in states.items() if k != "+"}),
            "Список остатка не сходится со сводкой")
    if remaining:
        yield "## Что осталось"
        yield ""
        yield ("Ссылки на команды ведут к коду Ramus. Специфичные для прежнего продукта функции "
               "включены в общий знаменатель. Вопрос о необходимости их переноса решается отдельно.")
        meta = "common/src/main/java/com/ramussoft/common/Metadata.java"
        plugin = "idef0-common/src/main/java/com/ramussoft/idef0/IDEF0ViewPlugin.java"
        require("boolean CORPORATE = true;" in read(RAMUS / meta)
                and "boolean DEMO = !EDUCATIONAL && !CORPORATE;" in read(RAMUS / meta)
                and "if ((Metadata.DEMO)" in read(RAMUS / plugin), "Перепроверьте редакцию Ramus")
        yield ""
        yield (f"Например, [регистрация]({JAVA}{plugin}#L480-L520) появляется только в демоверсии. "
               f"В [этой ревизии]({JAVA}{meta}#L15-L20) `CORPORATE = true`, поэтому `DEMO = false`. "
               "Счётчик всё равно учитывает это имя, чтобы сохранить один и тот же перечень.")
        yield ""
        yield "| Статус | Команда Ramus | Что требуется проверить или добавить |"
        yield "| --- | --- | --- |"
        for state, _, key, title, origin in sorted(remaining, key=lambda x: x[0] == "-"):
            yield f"| {STATUS[state]} | [{key}]({origin}) | {title} |"
        yield ""
    yield ("Отдельно проверяются [совместимость данных, печать, установка и совместная работа](STATUS.md). "
           "Работающий аналог команды не гарантирует совпадения всех форматов и вариантов поведения.")
    yield ""
    yield "### Пересечения перечней"
    yield ""
    yield "<details><summary>Посмотреть все пары с переходом к исходникам Ramus</summary>"
    yield ""
    yield "| Действие | Главное окно | Окно или плагин |"
    yield "| --- | --- | --- |"
    for a, b, label in pairs:
        origin = sorted(sites[b])[0].split("](", 1)[1][:-1]
        yield f"| {label} | [{a}]({JAVA}{FRAME}#L{lines[a][0]}) | [{b}]({origin}) |"
    yield ""
    yield "</details>"
    yield ""


def report(sites, dynamic, groups, evidence):
    counts = Counter(state for group in groups.values() for _, state, *_ in group)
    covered, total = counts["+"], len(sites)
    fixed = sum(map(len, sites.values()))
    yield "# Команды окон и плагинов Ramus"
    yield ""
    yield ("[Сравнение с Ramus](PORTING.md) · [Ограничения](STATUS.md) · "
           "[Обновление таблиц](AGENTS.md#отчёты-из-скриптов)")
    yield ""
    yield from across_windows(sites, groups, evidence)
    yield f"## Фиксированные имена команд · {covered} из {total} · {percent(covered, total)}"
    yield ""
    yield (f"Для {covered} имён найдено действие в Tamus и приведён проверяющий его пример на Rust. "
           f"Частично перенесены {counts['~']}, без прямого аналога остались {counts['-']}. "
           f"Разных тестов в таблице — {len(evidence.used)}. Несколько команд могут проверяться одним сценарием. "
           "За неполный перенос балл не начисляется.")
    yield ""
    yield (f"В [Ramus {VERSION[:7]}](https://github.com/Vitaliy-Yakovchuk/ramus/tree/{VERSION}) "
           f"найдено {fixed + len(dynamic)} вызовов `putValue(…ACTION_COMMAND_KEY, …)` в исходниках Java "
           "из рабочих модулей settings.gradle. Учтены только вызовы в синтаксическом дереве. "
           f"У {fixed} задано фиксированное имя прямо или через константу. "
           f"После исключения {fixed - total} повторов осталось {total} имён. "
           "Ссылки на все места регистрации сохранены. Повторные регистрации не добавляют баллов.")
    yield ""
    yield ("Этот срез включает пересечения с [командами главного окна](PORTING.md). "
           "Пересечения учтены в сводке в начале файла. Здесь учитываются и действия, оставшиеся "
           "в исходном коде, но недоступные в части сборок. Например, регистрация продукта. "
           "Прямые обработчики без такой регистрации, сторонние расширения, старые серверные "
           "протоколы и полная совместимость форматов этим показателем не измеряются.")
    yield ""
    yield ("Наличие сопоставимого действия определено вручную по исходникам, включая отличие в назначении "
           "одноимённых команд. Пример проверки показывает один из сценариев и может проверять ядро без интерфейса. "
           "Он не доказывает совпадение всех условий запуска, режимов диалога и поведения устройств.")
    for name, items in groups.items():
        yield ""
        yield f"## {name}"
        yield ""
        yield "| Имя | Где зарегистрировано в Ramus | Статус | Результат или ограничение | Код Tamus | Проверка |"
        yield "| --- | --- | --- | --- | --- | --- |"
        for key, state, title, link, proof in items:
            sources = ", ".join(sorted(sites[key]))
            yield f"| `{key}` | {sources} | {STATUS[state]} | {title} | {link} | {proof} |"
    yield ""
    yield "## Имена, которые определяются при запуске"
    yield ""
    yield (f"Эти {len(dynamic)} мест регистрации не входят в знаменатель. Одно место может дать "
           "десятки разных команд. Список для главного окна разобран [отдельно](PORTING.md).")
    yield ""
    for key, location in sorted(dynamic):
        yield f"- {DYNAMIC[key]} · {location} · `{key}`"
    yield ""
    yield "## Как повторить"
    yield ""
    yield ("Нужны JDK 17 или 21, Python 3 и чистая копия эталона в `../ramus`. "
           "Сохраните вывод `cargo test --locked --workspace` в файл "
           "и запустите `python3 -B checks/action_status.py --log /путь/к/журналу`. "
           "Для обновления ссылок после проверки кода добавьте `--write`. Без журнала проверяются "
           "только исходники, имена тестов и совпадение с этим файлом.")
    yield ""
    yield ("[Сканер Java](checks/RamusActions.java) использует javac без загрузки классов приложения. "
           "[Проверка](checks/action_status.py) сверяет идентификаторы команд, константы и динамические места, "
           "ищет функции и точные имена тестов. Параметр `--log` требует успешной записи для каждого из них.")


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--write", action="store_true", help="перезаписать ACTIONS.md")
    parser.add_argument("--log", type=Path, help="текстовый журнал cargo test")
    args = parser.parse_args()
    version = subprocess.check_output(["git", "-C", RAMUS, "rev-parse", "HEAD"], text=True).strip()
    require(version == VERSION, "Проверьте версию соседнего репозитория Ramus")
    evidence = Evidence(read(args.log) if args.log else None)
    keys, excluded = commands()
    data = rows(keys, evidence)
    lines = list(report(keys, excluded, data, evidence))
    result = "\n".join(lines) + "\n"
    if args.write:
        DOC.write_text(result, encoding="utf-8")
    require(result == read(DOC), "Ссылки или статусы устарели. Проверьте ACTIONS.md")
    print(next(line for line in lines if line.startswith("## Действия без повторов")))
    print(next(line for line in lines if line.startswith("## Фиксированные имена")))
    if args.log:
        print(f"Тестов из таблицы найдено в журнале · {len(evidence.used)}")
