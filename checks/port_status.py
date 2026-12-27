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
COMMANDS = """NEW_PROJECT|+|files|Request::New(|Создать модель с выбором нотации
OPEN_PROJECT|+|files|WorkingCopy::open|Открыть файл или каталог
SAVE_PROJECT|+|files|fn save_current(|Сохранить с проверкой на внешние изменения
SAVE_PROJECT_AS|+|files|WorkingCopy::save_as_rsf|Записать проект под новым именем
PAGE_SETUP|+|print|fn controls(|Выбрать бумагу, масштаб, ориентацию и поля
PRINT_PREVIEW|+|print|fn previews(|Предпросмотр страниц
PRINT|+|print|fn start(|Отправка задания Windows или CUPS
EXIT|+|panels|Request::Quit|Выход с проверкой несохранённых правок
OPEN_WEB_SERVER|~|panels|Проект для браузера|Есть автономный HTML. Нет встроенной публикации через Java-сервер
EXPORT_REPORT_TO_XML|+|reports/mod|db.report_xml(|Сохранить XML шаблона
IMPORT_REPORT_FROM_XML|+|reports/mod|fn import_report(|Открыть XML шаблона
USER_TEMPLATES|~|panels|Request::Example(|Встроенные примеры без библиотеки своих шаблонов диаграмм
ADD|+|catalog|fn new_item(|Добавить запись
EDIT|+|catalog|fn edit_cell(|Изменить значение записи
BRAKE_DFDSROLE_CONNECTION|+|hierarchy|Отвязать роль от процесса|Снять связь с процессом, сохранить поток и статусы
INSERT|~|catalog|fn new_item(|Запись можно добавить и переместить. Нет вставки строк в произвольное место одной командой
ADD_CHILD|+|catalog|+  Дочерний|Добавить дочернюю запись
LEVEL_UP|+|catalog|Другой родитель|Поднять запись с выбором нового родителя
LEVEL_DOWN|+|catalog|Другой родитель|Подчинить запись выбранному родителю
CREATE_LEVEL|~|hierarchy|Добавить уровень…|Есть уровень под выбранным блоком. Нет обёртывания всего активного листа с его содержимым
VISUAL_OPTIONS|+|properties|fn properties(|Панель графических свойств
REMOVE|+|catalog|Удалить выбранный элемент|Удаление записи
JOIN_ROWS|+|catalog|Объединить…|Объединить записи с разрешением разногласий
JOIN_ARROWS|-|||Объединить выбранные стрелки в один поток
CURSOR_TOOL|+|canvas|Tool::Select|Выбор и перемещение
MOVE_UP|+|catalog|Выше|Сдвиг строки вверх
MOVE_DOWN|+|catalog|Ниже|Сдвиг строки вниз
GENARATE|+|reports/mod|По классификатору или модели|Создание формы по источнику
FUNCTION_TOOL|+|canvas|Tool::Block|Блок
EXTERNAL_REFERENCE_TOOL|+|canvas|1001 =>|Внешняя сущность DFD
DFDS_ROLE_TOOL|+|properties|fn role_properties(|Роль DFDS со связанным процессом и составом исполнителей
DFDS_ROLE_COPY_VISUAL|+|style_copy|Копировать оформление роли…|Передать шрифт, цвета и размер ролям с общей записью в составе
ARROW_COPY_VISUAL|+|style_copy|Копировать оформление стрелки…|Передать оформление стрелкам, у которых есть общая запись классификатора
DATA_STORE_TOOL|+|canvas|1002 =>|Хранилище DFD
ARROW_TOOL|+|canvas|Tool::Arrow|Соединение стрелкой
TILDA_TOOL|+|canvas|Tool::Leader|Создать выноску
TEXT_TOOL|+|canvas|Tool::Note|Текстовая заметка на листе
GO_TO_PARENT|+|mod|fn up(|Родительский лист
GO_TO_CHILD|+|decompose|fn descend(|Дочерний лист
PROJECT_OPTIONS|~|properties|Свойства модели|Есть свойства моделей, полного набора параметров проекта нет
RUN_JS_SCRIPT|~|scripts|fn open_module(|Ограниченные функции формул и JSSP. Нет произвольного выполнения системного кода
RELOAD_SAVE|~|versions|fn open_versions(|Есть сравнение и восстановление версий. Нет объединённой команды сохранения с перезагрузкой
CONTEXT|+|panels|Справка|Справка с поиском
EXPORT_REPORT_TO_HTML|+|reports/mod|fn export_report(|Экспорт HTML
PROGRAM_OPTIONS|~|files|struct Preferences|Есть настройки интерфейса и файлов, часть настроек Java не перенесена
SELECT_CLEAN|+|streams/register|Выделить все|Выделить все показанные потоки. Отдельно можно выбрать только свободные
CUT|+|clipboard|fn cut(|Вырезать с возможностью отмены
COPY|+|clipboard|fn copy(|Копирование фрагмента
PASTE|+|clipboard|fn paste(|Вставка фрагмента
MOVE_ROWS|+|catalog|Переместить элемент|Переместить запись с дочерними
IDEF0_UNDO|+|panels|self.doc.can_undo()|Отмена
IDEF0_REDO|+|panels|self.doc.can_redo()|Повтор
IDEF0_NET|+|panels|Показать сетку|Сетка
RENAME|+|organize|Переименовать|Переименовать модель или папку
CENTER_ALL_SECTORS|+|panels|Центрировать все стрелки|Расставить порты на всём листе
ADD_MODEL_TO_TEMPLATE|-|||Сохранить модель в личную библиотеку шаблонов
SET_LOOK_FOR_CHILDRENS|+|hierarchy|Применить стиль к потомкам|Передать потомкам шрифт, фон и цвет текста
SET_LOOK_FOR_CHILDRENS_FONT|+|hierarchy|Только шрифт|Передать только шрифт дочерним процессам
SET_LOOK_FOR_CHILDRENS_BACKGROUND|+|hierarchy|Только заливка|Передать только фон дочерним процессам
SET_LOOK_FOR_CHILDRENS_FOREGROUND|+|hierarchy|Только цвет текста|Передать только цвет текста дочерним процессам
TUNNEL_ARROW|+|hierarchy|Туннель|Управлять туннелем
SET_TRANSPARENT_ARROW_TEXT|+|properties|Прозрачный фон|Прозрачность подписи
SET_ARROW_TILDA|+|canvas/arrow_menu|Выноска (тильда)|Показать или убрать выноску
FUNCTION_TYPE|+|properties|Тип блока|Выбор типа блока
FUNCTION_TYPE_KOMPLEX|+|/model|Комплекс процессов|Комплекс процессов
FUNCTION_TYPE_PROCESS|+|/model|(1, "Процесс")|Процесс
FUNCTION_TYPE_PROCESS_PART|+|/model|Часть процесса|Часть процесса
FUNCTION_TYPE_OPERATION|+|/model|(3, "Операция")|Операция
FUNCTION_TYPE_ACTION|+|/model|(4, "Действие")|Действие
CENTER_ADDED_SECTORS|+|hierarchy|Центрировать стрелки|Центрировать порт у блока
FUNCTION_MOVE|+|panels|Перенести на другой лист|Переместить блок
FUNCTION_ADD_LEVEL|+|/hierarchy|fn insert_level(|Вставить уровень
FUNCTION_REMOVE_LEVEL|+|/hierarchy|fn remove_level(|Убрать промежуточный уровень
OPEN_TAB|+|hierarchy|Открыть в новой вкладке|Новая вкладка
OPEN_IN_INNER_TAB|~|tabs|fn open_child_tab(|Вкладки одной области без второго ряда вложенных вкладок
CREATE_PARALEL|+|hierarchy|Копировать в файл|Копия ветви в RSF
LOAD_FROM_PARALEL|+|hierarchy|Вставить из файла|Импорт ветви из RSF
GO_NEXT|~|navigation|fn navigate_history(|История переходов внутри редактора. Нет встроенного браузера
GO_BACK|~|navigation|fn navigate_history(|История переходов внутри редактора. Нет встроенного браузера
GO_TO_URL|-|||Открыть URL во встроенном браузере
GO_HOME|-|||Стартовая страница встроенного браузера
SHOW_STREAMS|+|streams/register|fn open_register(|Список потоков со связанными объектами, поиском по названию и составу
MODEL_PROPETIES|+|properties|Свойства модели|Свойства модели
DIAGRAM_PROPETIES|+|properties|fn page_props(|Свойства листа
EXPORT_TO_IMAGES|~|panels|Изображение · PNG|Экспорт текущего листа. Пакетный экспорт всех листов в изображения не представлен в меню"""
MODULES = """chart-common|chart/source|dynamic_table_parent_and_order|Источники и связи графиков
chart-core|chart/mod|chart_set_and_files_roundtrip|Хранение настроек и восстановление графиков
chart-gui|desktop/charts|chart_and_table_refresh_after_edits|Редактор графиков и обновление данных
client|desktop/team|background_updates_and_merge_require_an_explicit_publish|Клиент Tamus, прямого подключения к серверу Ramus нет
common|model|round_trip_and_decompose|Типы и модель проекта, без Java API для подключаемых модулей
core|persist|legacy_edit_preserves_other_pages_and_streams|Запись изменений RSF с сохранением посторонних данных
core-simple-attributes|catalog|catalog_tree_attributes_and_projections|Типизированные значения и связи
data-framework-common|working|archive_detects_identical_mtimes_and_keeps_old_bytes|Открытие, контроль изменений и сохранение
database-storage|||Адаптер JDBC и H2 отсутствует. Импорт через экспортированный RSF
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


def commands():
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
    counts = Counter(r[1] for r in entries)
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
    yield "| Команда Ramus | Статус | Действие или ограничение | Код Tamus |"
    yield "| --- | --- | --- | --- |"
    for key, state, path, text, label in entries:
        require((state == "-") == (not path and not text), f"Проверьте обоснование {key}")
        link = "—"
        if path:
            rel = (path[1:] if path.startswith("/") else "desktop/" + path) + ".rs"
            link = code(f"rust/{rel}", text, Path(rel).name)
        yield f"| [{key}]({JAVA}{FRAME}#L{java[key]}) | {STATUS[state]} | {label} | {link} |"


def signatures():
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
    test_link = code("tests/jssp.rs", "fn " + test + "(", "Контрольный шаблон")
    template = read(ROOT / "tests/jssp.rs").split("fn " + test + "(", 1)[1]
    yield f"## Методы JSSP из руководства · проверено сигнатур {total}"
    yield ""
    yield (f"{test_link} вызывает методы из оглавления «Технология JSSP.pdf» для пяти классов. "
           "Проверяются значения строк, вложенного отчёта, связей, таблиц и списков. "
           "Два варианта getRow и два варианта sort считаются отдельно. "
           "Совместимость других скриптов и неоднозначных запросов требует отдельных проверок.")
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


def modules(log):
    names = set(re.findall(r"^include ':(.*?)'", read(RAMUS / "settings.gradle"), re.M))
    runtime = sorted(m for m in names if any((RAMUS/m/"src/main/java").rglob("*.java")))
    entries = [line.split("|") for line in MODULES.splitlines()]
    require(names - set(runtime) == {"storage-test"}, "Изменился состав модулей")
    require(runtime == [m for m, *_ in entries], "Обновите связи между модулями")
    tests = {}
    for folder in ("rust", "tests"):
        for f in (ROOT / folder).rglob("*.rs"):
            for name in re.findall(r"^\s*fn (\w+)\(\)", read(f), re.M):
                tests.setdefault(name, []).append(f.relative_to(ROOT).as_posix())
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
            files = tests.get(test, [])
            require(len(files) == 1, f"Проверьте имя теста {test}")
            check = code(files[0], f"fn {test}(", Path(files[0]).name)
            if log is not None:
                require(f"{test} ... ok" in log, f"В журнале нет результата {test}")
        yield f"| {name} | {scope} | {link} | {check} |"
    yield ""
    yield ("Для данных старого сервера нужен экспорт в RSF. Для установки вместо JNLP "
           "и Pack200 служат пакеты конкретной операционной системы. "
           "Клиент и сервер Tamus используют собственный протокол.")


def report(log):
    yield "# Что перенесено из Ramus"
    yield ""
    yield ("Основание — [Ramus 209dd81](https://github.com/Vitaliy-Yakovchuk/ramus/tree/"
           f"{VERSION}). В таблицах три независимых показателя. Их нельзя складывать или усреднять. "
           "Объём Java и Rust в строках, доля успешных тестов и готовность установщиков измеряют разные вещи.")
    yield ""
    yield from commands()
    yield ""
    yield from signatures()
    yield ""
    yield from modules(log)
    yield ""
    yield "## Как повторить"
    yield ""
    yield ("Расположите эталонный репозиторий в соседнем каталоге `../ramus`. Нужны Python 3 и утилита "
           "`pdftotext` из Poppler. Команда `python3 checks/port_status.py` проверяет списки, "
           "ссылки и наличие реализаций. Сопоставление действий сделано вручную. После проверки новых "
           "возможностей обновите его и выполните `python3 checks/port_status.py --write`.")
    yield ""
    yield ("Запустите `cargo test --locked --workspace -- --include-ignored`. Для проверки примеров из таблицы "
           "модулей укажите `--log` с путём к текстовому журналу успешного запуска. "
           "Контрольный шаблон отдельно запускается командой "
           "`cargo test --locked --test jssp guide_contract_for_all_34_jssp_signatures`. "
           "Сценарии ручной проверки платформ и ограничения описаны в [STATUS.md](STATUS.md).")


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--write", action="store_true", help="перезаписать PORTING.md")
    parser.add_argument("--log", type=Path, help="текстовый журнал cargo test")
    args = parser.parse_args()
    version = subprocess.check_output(["git", "-C", RAMUS, "rev-parse", "HEAD"], text=True).strip()
    require(version == VERSION, "Проверьте версию соседнего репозитория Ramus")
    lines = list(report(read(args.log) if args.log else None))
    content = "\n".join(lines) + "\n"
    if args.write:
        DOC.write_text(content, encoding="utf-8")
    require(content == read(DOC), "Ссылки или статусы устарели. Проверьте PORTING.md")
    print("\n".join(s for s in lines if s.startswith("## ") and " · " in s))
