"""Rebuild or verify PORTING.md against reference source, method index and Rust code.

The mapping is reviewed manually. This program detects missing or duplicate
reference entries, stale links, deleted handlers and missing test names.
"""
import argparse
from collections import Counter
from pathlib import Path
import re
import subprocess


ROOT = Path(__file__).resolve().parent.parent
RAMUS = ROOT.parent / "ramus"
VERSION = "209dd812c4de75e429e65058ff3479a5eef48c1e"
FRAME = "idef0-common/src/main/java/com/ramussoft/pb/frames/MainFrame.java"
DOC = ROOT / "PORTING.md"
JAVA = f"https://github.com/Vitaliy-Yakovchuk/ramus/blob/{VERSION}/"
COMMANDS = """NEW_PROJECT|+|files|Project::new(&name, kind)|Создать модель с выбором нотации
OPEN_PROJECT|+|files|WorkingCopy::open|Открыть файл или каталог
SAVE_PROJECT|+|files|fn save_current(|Сохранить с проверкой на внешние изменения
SAVE_PROJECT_AS|+|files|WorkingCopy::save_as_tamus(&path, self.project())|Записать проект под новым именем
PAGE_SETUP|+|print|fn controls(|Выбрать бумагу, масштаб, ориентацию и поля
PRINT_PREVIEW|+|print|fn previews(|Предпросмотр страниц
PRINT|+|print|fn start(|Отправка задания Windows или CUPS
EXIT|+|panels|Request::Quit|Выход с проверкой несохранённых правок
OPEN_WEB_SERVER|+|preview|fn preview_dialog(|Запустить временный сервер проекта на этом компьютере, открыть системный браузер и вручную обновить копию без вложений
EXPORT_REPORT_TO_XML|+|reports/mod|db.report_xml(|Сохранить XML шаблона
IMPORT_REPORT_FROM_XML|+|reports/mod|fn import_report(|Открыть XML шаблона
USER_TEMPLATES|+|templates|fn templates_form(|Личная библиотека, поиск, переименование, удаление и вставка при декомпозиции. Без чтения двоичных настроек Java
ADD|+|catalog|fn new_item(|Добавить запись
EDIT|+|catalog|fn edit_cell(|Изменить значение записи
BRAKE_DFDSROLE_CONNECTION|+|hierarchy|p.set_role_process(sheet, id, None)|Снять связь с процессом, сохранить поток и статусы
INSERT|+|catalog|p.insert_item(*q, *parent, *pos, name)|Вставить запись сразу перед или после выбранного соседа на том же уровне
ADD_CHILD|+|catalog|p.add_item(*q, *parent, name)|Добавить дочернюю запись
LEVEL_UP|+|catalog|p.db.change_item_depth(item, deeper)|Поднять ветвь на уровень выше, поставить после родителя
LEVEL_DOWN|+|catalog|p.db.change_item_depth(item, deeper)|Подчинить ветвь предыдущей записи на том же уровне
CREATE_LEVEL|+|hierarchy|fn open_wrap(|Перенести содержимое текущего листа под новый процесс и сохранить связи с другими листами
VISUAL_OPTIONS|+|properties|fn properties(|Панель графических свойств
REMOVE|+|catalog|self.request_removal(item, None);|Удаление записи
JOIN_ROWS|+|catalog|self.start_combine(item);|Объединить записи с разрешением разногласий
JOIN_ARROWS|+|streams/join|fn open_join(|Один маршрут для выбранных стрелок с объединением состава и выбором статусов. Защищены развилки и связи с другими листами
CURSOR_TOOL|+|canvas|let s = hit(|Выбор и перемещение
MOVE_UP|+|catalog|p.db.move_item(item, parent, index)|Сдвиг строки вверх
MOVE_DOWN|+|catalog|p.db.move_item(item, parent, index)|Сдвиг строки вниз
GENARATE|+|reports/mod|.generate_report(self.report.id, &self.report.selection())|Создание формы по источнику
FUNCTION_TOOL|+|canvas|p.add_block_sized(page, at, title, kind, size)?|Блок
EXTERNAL_REFERENCE_TOOL|+|canvas|1001 =>|Внешняя сущность DFD
DFDS_ROLE_TOOL|+|properties|fn role_properties(|Роль DFDS со связанным процессом и составом исполнителей
DFDS_ROLE_COPY_VISUAL|+|style_copy|Копировать оформление роли…|Передать шрифт, цвета и размер ролям с общей записью в составе
ARROW_COPY_VISUAL|+|style_copy|Копировать оформление стрелки…|Передать оформление стрелкам, у которых есть общая запись классификатора
DATA_STORE_TOOL|+|canvas|1002 =>|Хранилище DFD
ARROW_TOOL|+|canvas|self.connect(start, target);|Соединение стрелкой
TILDA_TOOL|+|canvas|self.place_leader(q, threshold, mods.shift);|Создать выноску
TEXT_TOOL|+|canvas|d.notes.push(Note {|Текстовая заметка на листе
GO_TO_PARENT|+|mod|fn up(|Родительский лист
GO_TO_CHILD|+|decompose|fn descend(|Дочерний лист
PROJECT_OPTIONS|+|project_options|fn project_options(|Реквизиты, статус и читатели проекта. Размер по умолчанию, исключения и раздельное масштабирование рисунков и текста
RUN_JS_SCRIPT|+|console|fn open_console(|Выполнить команду на данных проекта. Подмножество JavaScript без среды Java, отладчика Rhino и системных вызовов
RELOAD_SAVE|+|mod|fn reload_sheet(|Обновить активный лист из текущей версии проекта с сохранением правок и масштаба
CONTEXT|+|panels|self.dialog = Some(Dialog::Help(guide::Guide::new(self.view)))|Справка с поиском
EXPORT_REPORT_TO_HTML|+|reports/mod|fn export_report(|Экспорт HTML
PROGRAM_OPTIONS|+|settings/mod|fn settings_dialog(|Оформление новых объектов, таблицы и матрицы, параметры сервера, повторное открытие и поведение редактора
SELECT_CLEAN|+|streams/register|fn select(&mut self, free_only: bool)|Выделить все показанные потоки. Отдельно можно выбрать только свободные
CUT|+|clipboard|fn cut(|Вырезать с возможностью отмены
COPY|+|clipboard|fn copy(|Копирование фрагмента
PASTE|+|clipboard|fn paste(|Вставка фрагмента
MOVE_ROWS|+|catalog/relocate|plan.apply(p, f.confirmed)|Переместить запись с дочерними
IDEF0_UNDO|+|mod|self.doc.undo();|Отмена
IDEF0_REDO|+|mod|self.doc.redo();|Повтор
IDEF0_NET|+|panels|Показать сетку|Сетка
RENAME|+|mod|if pressed(Key::F2)|Переименование выделенного объекта или модели с клавиатуры
CENTER_ALL_SECTORS|+|panels|self.center_connections(None);|Расставить порты на всём листе
ADD_MODEL_TO_TEMPLATE|+|templates|fn save_sheet_dialog(|Сохранить рисунок текущего листа с оформлением и по выбору с составом потоков
SET_LOOK_FOR_CHILDRENS|+|hierarchy|p.apply_process_style(sheet, id, style)|Передать потомкам шрифт, фон и цвет текста
SET_LOOK_FOR_CHILDRENS_FONT|+|hierarchy|Только шрифт|Передать только шрифт дочерним процессам
SET_LOOK_FOR_CHILDRENS_BACKGROUND|+|hierarchy|Только заливка|Передать только фон дочерним процессам
SET_LOOK_FOR_CHILDRENS_FOREGROUND|+|hierarchy|Только цвет текста|Передать только цвет текста дочерним процессам
TUNNEL_ARROW|+|hierarchy|a.tunnel[p.end] = v;|Управлять туннелем
SET_TRANSPARENT_ARROW_TEXT|+|properties|Прозрачный фон|Прозрачность подписи
SET_ARROW_TILDA|+|canvas/arrow_menu|Выноска (тильда)|Показать или убрать выноску
FUNCTION_TYPE|+|properties|ui.selectable_value(&mut b.kind, n, title)|Выбор типа блока
FUNCTION_TYPE_KOMPLEX|+|/model|Комплекс процессов|Комплекс процессов
FUNCTION_TYPE_PROCESS|+|/model|(1, "Процесс")|Процесс
FUNCTION_TYPE_PROCESS_PART|+|/model|Часть процесса|Часть процесса
FUNCTION_TYPE_OPERATION|+|/model|(3, "Операция")|Операция
FUNCTION_TYPE_ACTION|+|/model|(4, "Действие")|Действие
CENTER_ADDED_SECTORS|+|hierarchy|self.center_connections(Some(id));|Центрировать порт у блока
FUNCTION_MOVE|+|panels|self.cut(ui.ctx());|Перенести процесс на другой лист с сохранением дочерних листов и потоков
FUNCTION_ADD_LEVEL|+|/hierarchy|fn insert_level(|Вставить уровень
FUNCTION_REMOVE_LEVEL|+|/hierarchy|fn remove_level(|Убрать промежуточный уровень
OPEN_TAB|+|hierarchy|Открыть в новой вкладке|Новая вкладка
OPEN_IN_INNER_TAB|+|tabs|fn show_destination(|Внутренние вкладки группы с независимым масштабом и выбором листа при декомпозиции
CREATE_PARALEL|+|hierarchy|self.copy_dialog(id);|Копия ветви в RSF
LOAD_FROM_PARALEL|+|hierarchy|self.pick_task(ui, FileTask::Import(Some(id)));|Импорт ветви из RSF
GO_NEXT|+|browser/mod|fn forward(|Следующая страница из памяти
GO_BACK|+|browser/mod|fn back(|К предыдущей странице с прокруткой и фильтром
GO_TO_URL|+|browser/mod|fn go_to_url(|Встроенное чтение HTML и текста по HTTP или HTTPS без скриптов и форм
GO_HOME|+|browser/mod|fn home(|Оглавление проекта без подключения к сети
SHOW_STREAMS|+|streams/register|fn open_register(|Список потоков со связанными объектами, поиском по названию и составу
MODEL_PROPETIES|+|properties|.edit_group("Свойства модели", property_group(ui)|Свойства модели
DIAGRAM_PROPETIES|+|properties|fn page_props(|Свойства листа
EXPORT_TO_IMAGES|+|images|fn images_dialog(|Папка или ZIP с выбранными листами в PNG, JPEG, BMP, SVG или векторном EMF. Шесть размеров Ramus и произвольная ширина"""
MODULES = """chart-common|chart/source|dynamic_table_parent_and_order|Источники и связи графиков
chart-core|chart/mod|chart_set_and_files_roundtrip|Хранение настроек и восстановление графиков
chart-gui|desktop/charts|chart_and_table_refresh_after_edits|Редактор графиков и обновление данных
client|desktop/team|background_updates_and_merge_require_an_explicit_publish|Клиент Tamus, прямого подключения к серверу Ramus нет
common|model|round_trip_and_decompose|Типы и модель проекта, без Java API для подключаемых модулей
core|persist|legacy_edit_preserves_other_pages_and_streams|Запись изменений RSF с сохранением посторонних данных
core-simple-attributes|catalog|catalog_tree_attributes_and_projections|Типизированные значения и связи
data-framework-common|working|archive_detects_identical_mtimes_and_keeps_old_bytes|Открытие, контроль изменений и сохранение
database-storage|h2/mod|h2_import_continues_both_nextval_sequences_across_another_rsf_save|Чтение таблиц и продолжение двух счётчиков nextVal из выгрузки H2. Подключения по JDBC нет
excel-import-export|tabular|roundtrip_nested_xlsx_and_csv|Обмен табличными данными и структурами
gui-framework-common|desktop/navigation|history_retains_zoom_selection_and_independent_undo|Навигация в нативном редакторе
gui-framework-core|desktop/tabs|tab_viewports_do_not_fork_document_history|Окно и вкладки без Swing и JNLP
gui-qualifier|desktop/catalog|block_cells_graph_and_reports_share_undo|Редактирование записей классификатора
idef0-common|desktop/canvas|pointer_motion_reroutes_all_four_sides_before_release_with_one_undo|Редактор и пересчёт геометрии во время движения
idef0-core|hierarchy|synchronize_both_directions_preserve_tunnels_and_repeat|Листы, декомпозиция, туннели, связь уровней
idef0-report-core|report/graph|report_queries_follow_real_process_connections_and_owners|Запросы к потокам, работам и ответственным
light-server|||Нет службы запуска через JNLP
local-client|desktop/files|lost_update_conflict_and_recovery|Рабочая копия, локальный запуск и восстановление
net-common|team/http|simultaneous_publications_do_not_discard_each_other|Собственный HTTP-протокол Tamus без совместимости с вызовами Java
print-to-pdf|printing/output|printing_subtree_in_model_order_without_blank_sheets|Порядок листов и векторный вывод PDF
project-navigator|navigator|legacy_connections_are_reciprocal_and_resolvable|Поиск связей с переходом к объектам
ramus-core-demo|directory/read|schema4_round_trip|Обмен с каталогом проекта версии 4
report-common|desktop/reports/mod|report_browser_draws_all_tabs_and_refreshes|Просмотр и редактирование шаблонов отчётов
report-core|report/mod|template_exchange_selector_and_sorting|Данные отчётов, импорт шаблонов и сортировка
script-framework|script/runtime|manual_example_typed_conversions_and_javascript_control_flow|Ограниченный движок выражений. Нет консоли Ruby и среды Java
server|team/store|permissions_are_checked_on_every_use_and_secrets_stay_out_of_the_model|Сервер Tamus, свои права и история. Миграция через RSF
startup|||Нет загрузчика Java Pack200. У Tamus нативные пакеты"""
STATUS = {"+": "Есть", "~": "Часть", "-": "Нет"}


def require(condition, message):
    if not condition:
        raise ValueError(message)


def read(path):
    return path.read_text(encoding="utf-8")


def code(path, needle, label):
    content = read(ROOT / path).splitlines()
    line = next((i for i, text in enumerate(content, 1) if needle in text), None)
    require(line, f"{needle!r} не найдено в {path}")
    return f"[{label}]({path}#L{line})"


def percent(n, d):
    return f"{100 * n / d:.1f}".replace(".", ",") + "%"


# Tests are behavioral examples of the mapped action, not complete
# specifications of the corresponding Java class. Require exact test IDs.
COMMAND_TESTS = """NEW_PROJECT OPEN_PROJECT SAVE_PROJECT SAVE_PROJECT_AS|new_project_save_as_open_and_save_preserve_all_three_notations
ADD_MODEL_TO_TEMPLATE|save_only_the_active_drawing_and_optionally_include_referenced_names
USER_TEMPLATES|personal_library_persists_renames_and_deletion_without_overwriting_other_windows
EXPORT_TO_IMAGES|export_all_five_ramus_image_formats_with_real_sizes_and_original_sheet_numbers
PAGE_SETUP|marks_start_in_tree_order_and_invalid_margins_block_output
PRINT_PREVIEW|printed_pages_keep_physical_selection_and_cannot_reuse_a_wrong_preview
PRINT|sends_pdf_and_exact_options_to_a_local_test_double_without_submitting_real_jobs
EXIT|native_caption_commands_are_independent_from_save_and_undo
EXPORT_REPORT_TO_XML IMPORT_REPORT_FROM_XML GENARATE EXPORT_REPORT_TO_HTML|exchange_a_report_template_as_xml_then_generate_html_on_the_target
ADD EDIT ADD_CHILD|catalog_tree_attributes_and_projections
BRAKE_DFDSROLE_CONNECTION|dfds_role_detach_is_independent_of_stream_data_and_explicit_owner
INSERT|insert_key_targets_the_selected_record_instead_of_the_filtered_index
LEVEL_UP LEVEL_DOWN MOVE_UP MOVE_DOWN|insert_on_either_side_then_change_depth_without_splitting_a_branch
CREATE_LEVEL|wrap_active_page_preserves_parent_name_and_all_previous_cross_sheet_connections
VISUAL_OPTIONS FUNCTION_TYPE FUNCTION_TYPE_KOMPLEX FUNCTION_TYPE_PROCESS FUNCTION_TYPE_PROCESS_PART FUNCTION_TYPE_OPERATION FUNCTION_TYPE_ACTION|process_types_and_custom_colours_roundtrip_in_native_files
REMOVE|deleting_a_record_may_remove_its_own_formula_but_never_a_foreign_reference_to_its_table
JOIN_ROWS|consolidate_descendants_and_distinct_typed_values_without_reinterpreting_integer_ids
JOIN_ARROWS|union_by_id_keeps_primary_route_order_distinct_namesakes_and_original_keyed_status
CURSOR_TOOL|fast_shift_click_toggles_the_second_block_using_event_modifiers
FUNCTION_TOOL|editor_keyboard_pointer_and_navigation
EXTERNAL_REFERENCE_TOOL DATA_STORE_TOOL TEXT_TOOL SET_TRANSPARENT_ARROW_TEXT|toggling_the_label_background_never_removes_the_note_or_the_callout
DFDS_ROLE_TOOL|role_picker_cancel_and_undo_preserve_link_and_stream_allocation
DFDS_ROLE_COPY_VISUAL|shared_role_records_style_across_models_and_validate_size_before_editing
ARROW_COPY_VISUAL|copy_arrow_appearance_preserves_alternative_text_positions_and_stream_rows
ARROW_TOOL|a_suggested_control_or_output_reaches_the_frame_and_reverses_as_needed
TILDA_TOOL SET_ARROW_TILDA|leader_click_sets_a_point_keeps_text_fixed_and_shift_removes_it
GO_TO_PARENT|ramus_command_click_follows_a_process_and_empty_space_returns_to_parent
GO_TO_CHILD|rapid_double_clicks_enter_two_levels_and_accept_a_relaxed_second_click
RELOAD_SAVE|reload_active_sheet_uses_current_work_keeps_camera_revision_undo_and_redo
CONTEXT|f1_guide_can_be_filtered_and_closed_without_touching_the_project
SELECT_CLEAN|filtered_selection_rechecks_users_and_one_undo_restores_the_register
CUT|relocate_an_entire_branch_retains_ids_descendants_and_streams_across_save_and_undo
COPY PASTE|clipboard_remaps_edges_and_failed_edit_is_atomic
MOVE_ROWS|move_overlapping_branches_in_source_order_and_keep_references
IDEF0_UNDO IDEF0_REDO|a_short_undo_or_redo_chord_uses_the_modifiers_from_its_own_event
IDEF0_NET|ramus_keys_round_trip_without_replacing_shortcuts_or_touching_the_project
RENAME|diagram_names_enter_accepts_a_selected_title_and_shift_enter_wraps_it
CENTER_ALL_SECTORS|center_all_is_one_undo_retains_selection_and_skips_a_repeat
SET_LOOK_FOR_CHILDRENS|style_propagation_and_invalid_removals_do_not_lose_content
SET_LOOK_FOR_CHILDRENS_FONT SET_LOOK_FOR_CHILDRENS_BACKGROUND SET_LOOK_FOR_CHILDRENS_FOREGROUND|selective_process_style_skips_special_nodes_and_keeps_saved_undo_history
TUNNEL_ARROW|explicit_and_missing_tunnels_and_linked_ports_with_different_names
CENTER_ADDED_SECTORS|reconnect_and_center_without_scrambling_order
FUNCTION_MOVE|edit_menu_transfers_the_process_and_child_sheet_only_on_paste
FUNCTION_ADD_LEVEL FUNCTION_REMOVE_LEVEL|insert_between_connected_sheets_and_collapse
GO_BACK|browser_back_restores_filter_scroll_and_page_after_a_failed_visit
GO_NEXT|browser_forward_reuses_the_original_document_and_changes_branch_only_on_success
GO_HOME|browser_home_uses_offline_articles_and_keeps_the_project_untouched
GO_TO_URL|browser_opens_an_explicit_url_handles_relative_links_and_never_fetches_passive_resources
RUN_JS_SCRIPT|explicit_js_command_reads_current_selection_and_keeps_source_project_intact
PROGRAM_OPTIONS|application_settings_apply_atomically_and_survive_restart_without_editing_the_model
PROJECT_OPTIONS|project_options_target_the_base_function_from_a_child_and_undo_every_field_together
OPEN_WEB_SERVER|local_preview_reloads_the_explicit_snapshot_without_exposing_attachments_or_writing_files
OPEN_IN_INNER_TAB|inner_groups_restore_the_last_sheet_and_camera_without_duplicating_the_document
OPEN_TAB|opening_a_match_in_a_tab_records_exactly_one_location
CREATE_PARALEL|branch_is_self_contained_and_keeps_only_reachable_data
LOAD_FROM_PARALEL|imported_hierarchy_and_joint_ids_survive_undo
SHOW_STREAMS|register_tracks_unsaved_names_links_and_roles_and_removes_only_unreferenced_rows
MODEL_PROPETIES DIAGRAM_PROPETIES|round_trip_and_decompose"""


class Evidence:
    def __init__(self, log):
        self.tests = {}
        self.used = set()
        pattern = r"^\s*#\[test\](?:\s*#\[[^\n]*\])*\s*fn (\w+)\(\)"
        for folder in ("rust", "tests"):
            for f in (ROOT / folder).rglob("*.rs"):
                for test in re.findall(pattern, read(f), re.M):
                    self.tests.setdefault(test, []).append(f.relative_to(ROOT).as_posix())
        self.passed = None
        if log is not None:
            require(not re.search(r"^test result: FAILED|^test .* \.\.\. FAILED", log, re.M),
                    "Есть неудачные тесты. Проверьте полный журнал.")
            self.passed = set(re.findall(r"^test (?:\w+::)*(\w+) \.\.\. ok\s*$", log, re.M))

    def link(self, test, title=None):
        files = self.tests.get(test, [])
        require(len(files) == 1, f"Проверьте имя теста {test}")
        if self.passed is not None:
            require(test in self.passed, f"В журнале нет результата {test}")
        self.used.add(test)
        return code(files[0], f"fn {test}(", title or Path(files[0]).name)


def commands(evidence):
    main = read(RAMUS / FRAME)
    java = {}
    pattern = r"^\s*(?:public|private|protected) static final String (\w+)\s*="
    for i, line in enumerate(main.splitlines(), 1):
        m = re.match(pattern, line)
        if m:
            require(m[1] not in java, f"Дубликат {m[1]}")
            java[m[1]] = i
    entries = [r.split("|") for r in COMMANDS.splitlines()]
    require(list(java) == [r[0] for r in entries], "Проверьте перечень команд MainFrame")
    checks = {}
    for pair in COMMAND_TESTS.splitlines():
        keys, test = pair.split("|")
        for key in keys.split():
            require(key in java and key not in checks, f"Проверьте тест для {key}")
            checks[key] = test
    counts = Counter(r[1] for r in entries)
    mapped = {checks[key] for key, state, *_ in entries if state == "+" and key in checks}
    n = len(entries)
    yield f"## Команды главного окна · {counts['+']} из {n} · {percent(counts['+'], n)}"
    yield ""
    yield (f"Проверены все {n} строковых идентификаторов команд из [MainFrame.java]({JAVA}{FRAME}). "
           f"Для {counts['+']} доступен тот же результат действия. У {counts['~']} есть только часть возможностей. "
           f"Для {counts['-']} прямого аналога в редакторе нет. Каждая команда весит одинаково. "
           "Одно действие может вызываться по-разному. Например, смена уровня записи в Tamus доступна через выбор родителя.")
    yield ""
    yield ("Отметка «Есть» относится к действию. Она не доказывает тождество интерфейсов, форматов, "
           "горячих клавиш и всех пограничных случаев. «Часть» даёт ноль в числителе. "
           "В перечне есть и старые команды встроенного браузера, и отдельные варианты типа блока. "
           "При добавлении новой функции Tamus знаменатель остаётся прежним.")
    yield ""
    yield (f"Для всех зачтённых команд приведены примеры проверок на Rust. Всего разных тестов в этой таблице — {len(mapped)}. "
           "Один тест может проверять несколько связанных действий. Часть тестов вызывает операции напрямую, "
           "включая запись и чтение RSF. Диалоги ОС и печать на физическом принтере требуют отдельных испытаний.")
    yield ""
    yield ("В коде Ramus для некоторых имён есть пункт меню, но отсутствует обработчик в исходном окне. "
           "Для `RUN_JS_SCRIPT` проверяется явное выполнение команды на данных проекта. Поддержано подмножество "
           "JavaScript. Полного аналога отладчика Rhino из отдельного плагина нет. Встроенный просмотрщик "
           "читает HTML и текст, без активного содержимого сайтов.")
    yield ""
    yield "| Команда Ramus | Статус | Действие или ограничение | Код Tamus | Пример проверки |"
    yield "| --- | --- | --- | --- | --- |"
    for key, state, path, text, label in entries:
        require((state == "-") == (not path and not text), f"Проверьте обоснование {key}")
        link = "—"
        if path:
            rel = (path[1:] if path.startswith("/") else "desktop/" + path) + ".rs"
            link = code(f"rust/{rel}", text, Path(rel).name)
        proof = "—"
        if state == "+":
            require(key in checks, f"Нет теста для {key}")
            proof = evidence.link(checks[key])
        yield f"| [{key}]({JAVA}{FRAME}#L{java[key]}) | {STATUS[state]} | {label} | {link} | {proof} |"


def signatures(evidence):
    pdf = RAMUS / "dest/doc/ru/Технология JSSP.pdf"
    manual = subprocess.check_output(
        ["pdftotext", "-layout", "-enc", "UTF-8", str(pdf), "-"], encoding="utf-8"
    )
    section = manual.split("Пример построения отч", 1)[0]
    types = {
        "Data": ("report/jssp", "data"),
        "Row": ("report/jssp", "item"),
        "Rows": ("report/jssp", "rows"),
        "Table": ("report/jssp/table", "table"),
        "List": ("script/methods", "member"),
    }
    methods = {name: [] for name in types}
    receiver = None
    for line in section.splitlines():
        obj = re.search(r"Класс (\w+)", line)
        if obj:
            receiver = obj[1]
        m = re.search(r"(\w+)\(([^)]*)\)", line)
        if m and receiver in types:
            methods[receiver].append((m[1], m[2]))
    total = sum(map(len, methods.values()))
    require(total == 34 and all(methods.values()), "Обновите контрольный шаблон JSSP")
    test = "guide_contract_for_all_34_jssp_signatures"
    test_link = evidence.link(test, "Контрольный шаблон")
    template = read(ROOT / "tests/jssp.rs").split("fn " + test + "(", 1)[1].split("\n}", 1)[0]
    require("TAMUS_TEST_JAVA_JSSP" in template and "checks/JsspContract.java" in template,
            "Проверьте запуск примера на JDK")
    yield f"## Методы JSSP из руководства · проверено сигнатур {total}"
    yield ""
    yield (f"{test_link} вызывает методы из оглавления «Технология JSSP.pdf» для пяти классов. "
           "Проверяются значения строк, вложенного отчёта, связей, таблиц и списков. "
           "Два варианта getRow и два варианта sort считаются отдельно. "
           "Совместимость других скриптов и неоднозначных запросов требует отдельных проверок.")
    yield ""
    yield ("[Сверка с Ramus](checks/JsspContract.java) использует JDK 21 и Rhino 1.7.15. "
           "При прямом вызове из Java `getRow(int)` выбирает строку по позиции, как и `get(int)`. "
           "В исходном шаблоне совпадают **3 из 5 абзацев**. В двух местах Rhino трактует ноль "
           "как идентификатор, и вместо значения остаётся пустое место. "
           "После двух замен `getRow(0)` на `get(0)` совпадают **5 из 5**. "
           "В дополнительном примере с `getId()`, `getElementId()` и `getElement().getId()` совпадают **2 из 2 абзацев**. "
           "Эти замеры относятся к тексту контрольных отчётов.")
    yield ""
    yield "| Класс | Сигнатур | Проверяемые вызовы | Реализация |"
    yield "| --- | ---: | --- | --- |"
    for obj, (source, fn) in types.items():
        path = f"rust/{source}.rs"
        start = "fn " + fn + "("
        code_block = read(ROOT / path).split(start, 1)[1]
        names = []
        for method, params in methods[obj]:
            require(f'"{method}"' in code_block, f"Нет обработчика {obj}.{method}")
            require(f".{method}(" in template, f"Нет вызова {obj}.{method}")
            names.append(f"`{method}({params})`")
        link = code(path, start, Path(path).name)
        yield f"| {obj} | {len(names)} | {', '.join(names)} | {link} |"


def java_cp():
    import os
    path = ROOT / "checks"
    classes = []
    for suffix in ("classes/java/main", "resources/main"):
        classes.extend(sorted((path / "build").glob("*/" + suffix)))
    return os.pathsep.join([str(p) for p in classes] + [
        read(path / f).strip() for f in ("cp", "gui.cp")
    ])


def project_contract(test, variable, jars=()):
    """Run the JDK on a fresh Rust fixture only. No user files are input."""
    import os
    subprocess.run(
        ["cargo", "test", "--locked", "--test", test, "--", "--nocapture"],
        cwd=ROOT, check=True,
        env={**os.environ, variable: "1", "CLASSPATH": os.pathsep.join([java_cp(), *map(str, jars)])},
    )


def fields(evidence):
    source = "common/src/main/java/com/ramussoft/common/attribute/AttributePlugin.java"
    require("boolean isSystem()" in read(RAMUS / source), "Проверьте разделение типов полей")
    reference = [s.split("\t") for s in read(ROOT / "checks/ramus_fields.tsv").splitlines()]
    names = {name for _, name in reference}
    require(len(names) == len(reference) == 34, "Проверьте реестр типов полей")
    user = sorted(name for flag, name in reference if flag == "user")
    system = sorted(name for flag, name in reference if flag == "system")
    require(len(user) == 15 and len(system) == 19, "Изменился состав полей")
    rust = read(ROOT / "rust/compatibility.rs")
    require(names == set(re.findall(r'"Attribute\.([\w.]+)"', rust.split("const REGISTERED:")[1].split("];")[0])),
            "Не совпадают реестр полей и список модулей")
    java = "checks/FieldContract.java"
    require(set(user) == set(re.findall(r'case "([\w.]+)" ->', read(ROOT / java))),
            "Пример должен проверять каждое пользовательское поле ровно по назначению")
    check = evidence.link("registered_user_fields_exchange_values_with_ramus", "Образец и проверка значений в Rust")
    preview = evidence.link("one_template_renders_each_invoice_and_links_keep_their_own_source", "Два заказа и шаблон графика")
    yield f"## Поля · {len(user)} пользовательских типов с проверкой"
    yield ""
    yield (f"[Признак isSystem()]({JAVA}{source}) взят из реестра пустой базы Ramus. "
           f"[Список](checks/ramus_fields.tsv) содержит {len(reference)} типов. "
           "При обычном запуске тест проверяет образец в Rust. При отдельном запуске с Java "
           "Ramus читает значения, переносит ссылку на график, меняет общий график и текст. "
           "Затем Tamus проверяет новую копию. Сторонние расширения и все комбинации значений в выборку не входят.")
    yield ""
    yield f"{check} · {preview}"
    yield ""
    yield "| Тип | Проверка Java | Работа с полем в Rust |"
    yield "| --- | --- | --- |"
    custom = {
        "Chart.Link": ("chart/fields", "write_chart_link"),
        "Chart.TableChart": ("chart/fields", "set_table_chart"),
        "IDEF0.DFDSName": ("dfds", "put_long_name"),
        "Core.File": ("catalog/attachments", "attach_file"),
        "Core.Price": ("catalog/prices", "set_price"),
        "Core.Table": ("catalog", "add_table_row"),
    }
    for name in user:
        module, symbol = custom.get(name, ("catalog", "set_cell_raw"))
        check_java = code(java, f'case "{name}"', "FieldContract")
        handler = code(f"rust/{module}.rs", f"fn {symbol}(", symbol)
        yield f"| `{name}` | {check_java} | {handler} |"
    yield ""
    java = "checks/SystemContract.java"
    checks = re.findall(r'case "([\w.]+)" ->', read(ROOT / java))
    require(sorted(checks) == system, "Нужна проверка каждого системного поля")
    handlers = {
        "Core.ElementList": ("catalog/links", "fn set_matrix_cells("),
        "Core.Hierarchical": ("storage", "fn put_element("),
        "Core.Icon": ("catalog/icons", "fn add_icon("),
        "Eval.Function": ("formula/calc", "fn put_formula("),
        "IDEF0.AnyToAny": ("catalog/streams", "fn write_stream_items("),
        "IDEF0.Color": ("persist", 'self.put_value("colors"'),
        "IDEF0.DecompositionType": ("persist", 'self.attr("F_DECOMPOSITION_TYPE")'),
        "IDEF0.FRectangle": ("persist", 'self.attr("F_BOUNDS")'),
        "IDEF0.Font": ("persist", 'self.attr("F_FONT")'),
        "IDEF0.OunerId": ("persist", 'self.attr("F_OUNER_ID")'),
        "IDEF0.ProjectPreferences": ("persist", "fn store_model("),
        "IDEF0.Sector": ("persist", 'self.put_value("sectors"'),
        "IDEF0.SectorBorder": ("persist", '"sector_borders",'),
        "IDEF0.SectorPoint": ("persist", 'self.push("sector_points"'),
        "IDEF0.SectorProperties": ("persist", 'self.put_value("sector_properties"'),
        "IDEF0.Status": ("persist", 'self.attr("F_STATUS")'),
        "IDEF0.TextLabel": ("persist", 'self.push("text_labels"'),
        "IDEF0.Type": ("persist", 'self.attr("F_TYPE")'),
        "IDEF0.VisualData": ("persist", 'self.attr("F_VISUAL_DATA")'),
    }
    require(sorted(handlers) == system, "Проверьте таблицу системных полей")
    test = evidence.link("registered_system_fields_exchange_values_with_ramus", "Образец и обратная сверка")
    first = evidence.link("first_project_reader_in_a_legacy_file_gets_non_null_project_options_in_ramus",
                          "Первый читатель старой модели")
    frame = evidence.link("child_frame_edits_shared_readers_or_a_deliberate_copy_without_changing_sheet",
                          "Общий и отдельный списки")
    yield f"## Системные поля · {len(system)} типов в 21 таблице"
    yield ""
    yield ("Tamus создаёт проект с блоками, стрелками, читателями, формулой, значком и текстовой пометкой. "
           "При запуске с Java движок Ramus читает каждое значение через `Engine.getAttribute`. "
           "Затем он меняет пометку и сохраняет новую копию. Rust сверяет все записи в обе стороны "
           "без зависимости от их порядка. Числа с плавающей точкой сравниваются как `f64`. "
           "Учитываются два служебных значения, которые Java добавляет при сохранении, "
           "`REMOVED_BRANCH_ID=2147483647` у связей и `VALUE_BRANCH_ID=0` у элементов потока. "
           "Проверка охватывает значения образца и одну правку, включая результат повторного чтения. "
           "Сложные сочетания данных в рабочих проектах требуют отдельной проверки.")
    yield ""
    yield f"{test} · {first} · {frame}"
    yield ""
    yield "| Тип | Чтение в Ramus | Запись в Tamus |"
    yield "| --- | --- | --- |"
    for name in system:
        module, needle = handlers[name]
        check = code(java, f'case "{name}"', "SystemContract")
        write = code(f"rust/{module}.rs", needle, module.replace("/", " / "))
        yield f"| `{name}` | {check} | {write} |"


def locale_examples(evidence):
    source = "checks/LocaleContract.java"
    rows = re.findall(r'new Sample\("([^"]+)", ([\d.]+), ([\d.]+), "([^"]+)", "([^"]+)"\)', read(ROOT / source))
    require(len(rows) == len({row[0] for row in rows}) == 8, "Изменился перечень локалей")
    test = evidence.link("java_locale_roundtrip_preserves_formulas_values_and_date", "Проверка проекта")
    export = code("rust/formula/parser.rs", "fn protect_decimals(", "Запись дробей в копии")
    yield f"## Формулы и даты · {len(rows)} региональных настроек Java"
    yield ""
    yield (f"{test} · {export} · [Чтение RSF в Java]({source})")
    yield ""
    yield ("В таблице приведены ожидаемые результаты оригинального Ramus на JDK 21 в UTC. "
           "При запуске с параметром `--java-locales` проверяются оба исходных способа записи числа, "
           "формат даты и группировка разрядов. В копии заказа с явным разделителем Java "
           "считает сумму `3.75` и итог `9.375` во всех восьми случаях. "
           "Подпись с подстановкой получает разделитель выбранного языка. "
           "После сохранения Ramus проверяется повторное открытие и пересчёт в Tamus.")
    yield ""
    yield "| Язык | Число `1.25` | Число `1,25` | Строка `S(1234567/100)` | Дата 29 февраля 2024 года |"
    yield "| --- | ---: | ---: | ---: | --- |"
    for tag, dot, comma, group, date in rows:
        group = group.replace(r"\u202f", "\u202f").replace(r"\u00a0", "\u00a0")
        yield f"| {tag} | {dot} | {comma} | `{group}` | `{date}` |"
    yield ""
    yield ("Меняется запись числовых констант в выбранной копии. "
           "Обычные текстовые строки и скрипты остаются как есть. "
           "Формат показа даты в самом Tamus независим от региональных настроек Java. "
           "Отдельно проверены даты до и после полуночи в шести часовых поясах. "
           "Другие версии JDK и сторонние функции в выборку не входят.")


def eval_contract(check_java=False):
    """Compare the saved sample with a fresh JDK 21 run when requested."""
    path = ROOT / "checks"
    reference = read(path / "ramus_eval.tsv").splitlines()
    if check_java:
        # Same class path as the Ramus round-trip checks. No project,
        # expression or script supplied by a user is loaded by the JVM.
        import tempfile
        cp = java_cp()
        with tempfile.TemporaryDirectory(prefix="tamus-eval-") as work:
            fresh = subprocess.check_output(
                ["java", "-Dfile.encoding=UTF-8", "-Dstdout.encoding=UTF-8",
                 "-Djava.awt.headless=true", f"-Duser.home={work}", "-cp", cp,
                 str(path / "EvalContract.java")], encoding="utf-8", cwd=work
            ).splitlines()
        require(fresh == reference, "Реестр или результаты формул Java изменились. Сверьте JDK и файл ramus_eval.tsv")
    return reference


def formula_functions(evidence):
    base = "core/src/main/java/com/ramussoft/eval/"
    factory = read(RAMUS / base / "FunctionFactory.java")
    require("addFunctionClass(StandardFunctions.class)" in factory and "addNativeClass(Math.class)" in factory,
            "Изменился реестр функций Ramus")
    custom = read(RAMUS / base / "StandardFunctions.java")
    builtin = set(re.findall(r"public static EObject ([A-Z]+)\(", custom))
    values = "rust/formula/value.rs"
    evaluator = read(ROOT / values)
    examples = eval_contract()
    names = Counter()
    seen = set()
    for row in examples:
        name, expr, kind, expected = row.split("\t")
        require(expr.startswith(name+"(") and expr not in seen and expected and
                kind in {"number", "text", "random", "date"}, row)
        require(f'"{name}"' in evaluator, f"Нет обработчика {name}")
        seen.add(expr)
        names[name] += 1
    require(len(examples) == 60 and len(names) == 46 and len(builtin) == 9 and builtin <= names.keys(),
            "Уточните состав функций на JDK 21")
    check = evidence.link("java_eval_contract_covers_every_standard_and_native_function", "Тест вычислений")
    menu = evidence.link("menu_examples_and_names_cover_the_java_formula_registry", "Тест выбора функций")
    handler = code(values, "fn call(", "Вычисление в Rust")
    yield f"## Формулы · {len(names)} имён в реестре · {len(examples)} контрольных выражений"
    yield ""
    yield (f"[FunctionFactory]({JAVA}{base}FunctionFactory.java) регистрирует функции из "
           f"[StandardFunctions]({JAVA}{base}StandardFunctions.java) и подходящие методы Math. "
           "При совпадении имени приоритет имеет StandardFunctions. "
           "[Стенд на JDK 21](checks/EvalContract.java) повторяет отбор и вычисляет "
           "[контрольные выражения](checks/ramus_eval.tsv) через Eval самого Ramus.")
    yield ""
    yield f"{handler} · {check} · {menu}"
    yield ""
    yield ("Результаты сравниваются до вывода в ячейку. Для части математических операций "
           "допустима разница до четырёх единиц последнего двоичного разряда. Для NOW "
           "проверяется интервал времени вызова, для RANDOM — диапазон от нуля включительно "
           "до единицы без неё. Проверка не охватывает все аргументы, региональные настройки "
           "вывода чисел, внешние модули и функции отдельных проектов.")
    yield ""
    yield "| Источник | Имён | Выражений | Функции |"
    yield "| --- | ---: | ---: | --- |"
    for label, group in [("StandardFunctions", builtin), ("Math", names.keys() - builtin)]:
        count = sum(names[n] for n in group)
        items = ", ".join(f"`{n}`" for n in sorted(group))
        yield f"| {label} | {len(group)} | {count} | {items} |"


def modules(evidence):
    names = set(re.findall(r"^include ':(.*?)'", read(RAMUS / "settings.gradle"), re.M))
    runtime = sorted(m for m in names if any((RAMUS/m/"src/main/java").rglob("*.java")))
    entries = [line.split("|") for line in MODULES.splitlines()]
    require(names - set(runtime) == {"storage-test"}, "Изменился состав модулей")
    require(runtime == [m for m, *_ in entries], "Обновите связи между модулями")
    n = sum(bool(t) for _, _, t, _ in entries)
    yield f"## Модули Gradle · в {n} из {len(entries)} находится хотя бы один проверяемый сценарий"
    yield ""
    yield (f"В [settings.gradle]({JAVA}settings.gradle) исключены повторное включение script-framework "
           "и тестовый storage-test. Исходники web-service отдельно лежат вне этого перечня. "
           "Для каждой области приведён один пример кода и один связанный тест. "
           "Это показывает охват областей, не полноту переноса модуля.")
    yield ""
    yield "| Модуль | Какую задачу решает Tamus | Реализация | Пример проверки |"
    yield "| --- | --- | --- | --- |"
    for name, path, test, scope in entries:
        link = check = "—"
        if path:
            require((ROOT / "rust" / (path + ".rs")).is_file(), path)
            link = f"[{Path(path).name}.rs](rust/{path}.rs)"
            check = evidence.link(test)
        yield f"| {name} | {scope} | {link} | {check} |"
    yield ""
    yield ("Данные старого сервера можно перенести через RSF или [выгрузку H2](RUST.md#перенос-проекта-из-h2). Для установки вместо JNLP "
           "и Pack200 служат пакеты конкретной операционной системы. "
           "Клиент и сервер Tamus используют собственный протокол.")


def report(evidence):
    yield "# Что перенесено из Ramus"
    yield ""
    yield ("Сравнение с [Ramus 209dd81](https://github.com/Vitaliy-Yakovchuk/ramus/tree/"
           f"{VERSION}). Каждая таблица отвечает на отдельный вопрос. "
           "Для проверки конкретной функции откройте ссылку на код и связанный тест.")
    yield ""
    yield ("В [сводке команд](ACTIONS.md) учтены регистрации действий в Java. "
           "Этот список пересекается с командами главного окна и охватывает дополнительные действия, "
           "например, операции с матрицами и вложенными таблицами.")
    yield ""
    yield "Таблицы создаёт [port_status.py](checks/port_status.py). [Порядок обновления](AGENTS.md#отчёты-из-скриптов)."
    yield ""
    yield from commands(evidence)
    yield ""
    yield from signatures(evidence)
    yield ""
    yield from formula_functions(evidence)
    yield ""
    yield from locale_examples(evidence)
    yield ""
    yield from fields(evidence)
    yield ""
    yield from modules(evidence)
    yield ""
    yield "## Как повторить"
    yield ""
    yield ("Расположите эталонный репозиторий в соседнем каталоге `../ramus`. Нужны Python 3 и утилита "
           "`pdftotext` из Poppler. Команда `python3 checks/port_status.py` проверяет списки, "
           "ссылки и наличие реализаций. Сопоставление действий сделано вручную. После проверки новых "
           "возможностей обновите его и выполните `python3 checks/port_status.py --write`.")
    yield ""
    yield ("Чтобы получить значения формул заново, соберите эталон командой `gradle -p checks gui cp` на JDK 21, "
           "затем выполните `python3 checks/port_status.py --java-eval`. Обычная проверка читает готовый TSV. "
           "Для запуска теста вычислений достаточно `cargo test --locked --test eval_contract`.")
    yield ""
    yield ("Для сверки полей в обеих программах после той же подготовки выполните "
           "`python3 checks/port_status.py --java-fields`. Тесты работают во временной папке на двух образцах "
           "и копии учебной модели. Для проверки в Rust без Java достаточно "
           "`cargo test --locked --test field_contract --test system_contract`.")
    yield ""
    yield ("Чтобы сверить шаблон в Ramus, положите `rhino-1.7.15.jar` и `rhino-engine-1.7.15.jar` "
           "в отдельную папку, например `../rhino`. После подготовки эталона запустите "
           "`python3 checks/port_status.py --java-jssp ../rhino`. Скрипт проверяет контрольные суммы файлов. "
           "Java получает только созданный тестом проект. Приложению эти библиотеки не нужны.")
    yield ""
    yield ("Для сверки дробей и дат на одной версии JDK 21 выполните "
           "`python3 checks/port_status.py --java-locales` после подготовки эталона. "
           "Для проверки в Rust без Java достаточно `cargo test --locked --test decimal_copy`.")
    yield ""
    yield ("Запустите `cargo test --locked --workspace`. Для проверки всех тестов из семи "
           "таблиц укажите `--log` с путём к текстовому журналу успешного запуска. "
           "Контрольный шаблон отдельно запускается командой "
           "`cargo test --locked --test jssp guide_contract_for_all_34_jssp_signatures`. "
           "Сценарии ручной проверки платформ и ограничения описаны в [STATUS.md](STATUS.md).")


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--write", action="store_true", help="перезаписать PORTING.md")
    parser.add_argument("--log", type=Path, help="текстовый журнал cargo test")
    parser.add_argument("--java-eval", action="store_true", help="сверить выражения с Eval на JDK 21")
    parser.add_argument("--java-fields", action="store_true", help="сверить значения полей с Ramus на JDK 21")
    parser.add_argument("--java-jssp", type=Path, help="каталог с rhino и rhino-engine версии 1.7.15")
    parser.add_argument("--java-locales", action="store_true", help="сверить дробные числа и дату в Ramus на JDK 21")
    args = parser.parse_args()
    version = subprocess.check_output(["git", "-C", RAMUS, "rev-parse", "HEAD"], text=True).strip()
    require(version == VERSION, "Проверьте версию соседнего репозитория Ramus")
    for name in ("ru/Model example.rsf", "ru/Пример модели.rsf", "en/Enterprise activity.rsf"):
        sample = ROOT / "tests/data/models" / name
        require(sample.read_bytes() == (RAMUS / "dest/doc" / name).read_bytes(),
                f"Учебная модель отличается от Ramus {VERSION[:7]} · {name}")
    if args.java_fields:
        project_contract("field_contract", "TAMUS_TEST_JAVA_FIELDS")
        project_contract("system_contract", "TAMUS_TEST_JAVA_SYSTEM")
    if args.java_jssp:
        import hashlib
        jars = []
        for name, sha in (
            ("rhino", "2427fdcbc149ca0a25ccfbb7c71b01f39ad42708773a47816cd2342861766b63"),
            ("rhino-engine", "b7bbb6724812a8ba6c650cf4a1e655a24af4d73a321add5a64a54c2d5963ce00"),
        ):
            path = (args.java_jssp / f"{name}-1.7.15.jar").resolve(strict=True)
            require(hashlib.sha256(path.read_bytes()).hexdigest() == sha, f"Проверьте версию {name}")
            jars.append(path)
        project_contract("jssp", "TAMUS_TEST_JAVA_JSSP", jars)
    if args.java_locales:
        project_contract("decimal_copy", "TAMUS_TEST_JAVA_LOCALES")
    if args.java_eval:
        print(f"Выражений сверено с Eval Ramus · {len(eval_contract(True))}")
    evidence = Evidence(read(args.log) if args.log else None)
    lines = list(report(evidence))
    if args.log:
        print(f"Тестов из таблиц найдено в журнале · {len(evidence.used)}")
    content = "\n".join(lines) + "\n"
    if args.write:
        DOC.write_text(content, encoding="utf-8")
    require(content == read(DOC), "Ссылки или статусы устарели. Проверьте PORTING.md")
    print("\n".join(s for s in lines if s.startswith("## ") and " · " in s))
