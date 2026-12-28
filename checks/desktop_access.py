#!/usr/bin/env python3
"""Exercise the actual Linux accessibility bus on disposable projects.

Run with /usr/bin/python3 -B checks/desktop_access.py path/to/tamus. Needs
python3-gi, at-spi2-core, dbus, Xvfb and xauth. Use --forms with xdotool
for additional catalog and matrix checks. Use --types to select all five
IDEF0 process types and check their saved codes. Add --java after building
the Ramus reference in checks/. Use --templates to compare the XML dialog
with the four CLI fixtures. No desktop session is reused.
"""
import argparse
from collections import deque
from contextlib import contextmanager
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile
import time

if not __debug__:
    raise SystemExit("Запустите проверку без -O и PYTHONOPTIMIZE")


@contextmanager
def editor(binary, path, *, modified=False):
    before = path.read_bytes()
    with subprocess.Popen([binary, path]) as app:
        try:
            yield app
            assert app.wait(20) == 0, "Окно должно завершиться без запроса сохранения"
        finally:
            if app.poll() is None:
                app.terminate()
                app.wait(15)
    assert (path.read_bytes() != before) == modified, "Неверное состояние сохранённого файла"


BLOCK_TYPES = ("Комплекс процессов", "Процесс", "Часть процесса", "Операция", "Действие")


def block_values(path):
    # Read the example archive independently of the export code. Attribute
    # F_TYPE has id 34, A1 has id 17. Verify both before checking the edit.
    from xml.etree import ElementTree as ET
    from zipfile import ZipFile

    def rows(name):
        table = ET.fromstring(archive.read("data/" + name + ".xml"))
        return [{int(f.attrib["id"]): f.text for f in row.findall("f")}
                for row in table.findall("data/row")]

    with ZipFile(path) as archive:
        assert archive.testzip() is None
        assert [r[0] for r in rows("attributes") if r[1] == "F_TYPE"] == ["34"]
        assert [r[0] for r in rows("elements") if r[1] == "Принять заказ"] == ["17"]
        types = rows("IDEF0/attribute_function_types")
        assert all(r[0] == "34" for r in types)
        result = {int(r[1]): int(r[2]) for r in types}
        assert len(result) == len(types)
        return result


def check_block_types_in_java(work):
    from ramus_copies import CHECKS, prepare_java, run

    java = prepare_java(work)
    run("javac", "-encoding", "UTF-8", "-cp", java[-1], "-d", work,
        CHECKS / "BlockTypes.java", cwd=work)
    print(run(*java, "BlockTypes", cwd=work).strip())


def run_session(binary, forms=False, *, spool=None, types=False, templates=False):
    from gi.repository import Gio, GLib

    def call(bus, node, interface, method, signature=None, *args):
        data = GLib.Variant(signature, args) if signature else None
        return bus.call_sync(*node, interface, method, data, None, Gio.DBusCallFlags.NONE, 4000).unpack()

    bus = Gio.bus_get_sync(Gio.BusType.SESSION)
    root = ("org.a11y.Bus", "/org/a11y/bus")
    props = "org.freedesktop.DBus.Properties"
    call(bus, root, props, "Set", "(ssv)", "org.a11y.Status", "IsEnabled", GLib.Variant("b", True))
    address, = call(bus, root, "org.a11y.Bus", "GetAddress")
    connection = Gio.DBusConnection.new_for_address_sync(
        address, Gio.DBusConnectionFlags.AUTHENTICATION_CLIENT | Gio.DBusConnectionFlags.MESSAGE_BUS_CONNECTION,
        None, None
    )
    base = "org.a11y.atspi."
    acc = base + "Accessible"
    registry = base + "Registry", "/org/a11y/atspi/accessible/root"

    def snapshot():
        queue = deque([registry])
        items = {}
        while queue and len(items) < 400:
            key = queue.popleft()
            if key in items:
                continue
            try:
                label = call(connection, key, props, "Get", "(ss)", acc, "Name")[0]
                items[key] = label.strip()
                queue.extend(call(connection, key, acc, "GetChildren")[0])
            except GLib.Error:
                # A popup may already have disappeared.
                continue
        return items

    def wait(label, click=False, absent=False):
        stop = time.monotonic() + 24
        while time.monotonic() < stop:
            assert app.poll() is None, "Окно закрылось раньше времени"
            items = snapshot()
            matches = [key for key, name in items.items() if name == label]
            if absent:
                if not matches and "Файл" in items.values():
                    return
            elif matches and not click:
                return
            elif matches:
                buttons = []
                for key in matches:
                    try:
                        # ATSPI_ROLE_PUSH_BUTTON and ATSPI_ROLE_TOGGLE_BUTTON.
                        if call(connection, key, acc, "GetRole")[0] in (43, 62):
                            buttons.append(key)
                    except GLib.Error:
                        continue
                if len(buttons) == 1:
                    ok, = call(connection, buttons[0], base + "Action", "DoAction", "(i)", 0)
                    assert ok, f"Действие отклонено · {label}"
                    return
            time.sleep(.10)
        raise RuntimeError(f"Проверьте доступное имя или состояние · {label}")

    def activate(name, expected):
        wait(name, click=True)
        wait(expected)
        print(f"{name} → {expected}", flush=True)

    def finish():
        activate("Файл", "Выход")
        wait("Выход", click=True)

    # Only the private machine and queue created by cups_queue.py --window.
    # No command-line option in this script can send to a desktop printer.
    if spool in ("accept", "reject"):
        assert binary == "/opt/tamus" and Path("/job/sample.rsf").is_file()
        assert os.getenv("CUPS_SERVER") == "/job/socket" and Path("/job/socket").is_socket()
        assert os.getenv("LPDEST") == "TamusHeld"
        assert subprocess.check_output(["lpstat", "-e"], timeout=8).strip() == b"TamusHeld"

        def beside(name, role):
            def rect(key):
                return call(connection, key, base + "Component", "GetExtents", "(u)", 0)[0]

            wait(name)
            items = snapshot()
            anchor, = [k for k, label in items.items() if label == name]
            x, y, w, h = rect(anchor)
            targets = []
            for key in items:
                try:
                    if call(connection, key, acc, "GetRole")[0] == role:
                        left, top, width, height = rect(key)
                        if left >= x + w and top <= y + h // 2 < top + height and width > 0:
                            targets.append((left, key))
                except GLib.Error:
                    pass
            assert targets, name
            return min(targets)[1]

        def toggle(key):
            assert call(connection, key, base + "Action", "DoAction", "(i)", 0)[0]
            time.sleep(.28)

        def choice(name, item):
            toggle(beside(name, 11))  # ATSPI_ROLE_COMBO_BOX
            wait(item, click=True)
            # The accessibility action can select a value without closing the list.
            time.sleep(.28)
            if item in snapshot().values():
                toggle(beside(name, 11))
            wait(item, absent=True)

        def number(name, value):
            key = beside(name, 52)  # ATSPI_ROLE_SPIN_BUTTON
            call(connection, key, props, "Set", "(ssv)", base + "Value", "CurrentValue",
                 GLib.Variant("d", float(value)))
            for _ in range(50):
                if call(connection, key, props, "Get", "(ss)", base + "Value", "CurrentValue")[0] == value:
                    return
                time.sleep(.04)
            raise RuntimeError(f"Значение поля не изменилось · {name}")

        with editor(binary, Path("/job/sample.rsf")) as app:
            activate("Файл", "Предпросмотр и печать… Ctrl+P")
            activate("Предпросмотр и печать… Ctrl+P", "На принтер…")
            wait("Выбрано 2 из 2")
            choice("Бумага", "A3")
            checkbox, = [key for key, name in snapshot().items() if name == "По сторонам"]
            toggle(checkbox)
            for name, mm in (("Слева", 21), ("Справа", 10), ("Сверху", 17), ("Снизу", 12)):
                number(name, mm)
            activate("На принтер…", "Печатать")
            wait("Копий")
            choice("Принтер", "TamusHeld")
            number("Копий", 3)
            wait("Печатать", click=True)
            if spool == "reject":
                for _ in range(80):
                    errors = [n for n in snapshot().values() if n.startswith("Ошибка печати · ")]
                    if errors:
                        break
                    time.sleep(.07)
                assert len(errors) == 1 and "TamusHeld" in errors[0]
                wait("Печатать")
                print("Окно показало отказ очереди. Повторная печать доступна.", flush=True)
                wait("Закрыть", click=True)
            else:
                wait("Задание принято · TamusHeld · экземпляров 3")
                print("Окно подтвердило отправку трёх экземпляров в TamusHeld.", flush=True)
            wait("Печать диаграмм", absent=True)
            finish()
        return

    def save_and_close(path):
        original = path.read_bytes()
        activate("Файл", "Сохранить Ctrl+S")
        wait("Сохранить Ctrl+S", click=True)
        stop = time.monotonic() + 24
        while path.read_bytes() == original:
            assert time.monotonic() < stop, "Не появилась изменённая копия"
            time.sleep(.10)
        finish()

    if templates:
        from hashlib import sha256
        from model_handoff import SAMPLES, entries
        from standard_reports import xml_variants
        from trial_copies import ROOT

        sample = "en/Enterprise activity.rsf"
        source = ROOT / sample
        digest = SAMPLES[sample][0]
        assert sha256(source.read_bytes()).hexdigest() == digest
        xml_variants(binary, Path.cwd(), entries(source))
        for test in ("unknown", "broken", "missing", "encoded"):
            origin = Path(f"{test}.rsf")
            safe = Path(f"{test}-safe.rsf")
            edited = Path(f"{test}-gui.rsf")
            edited.write_bytes(origin.read_bytes())
            with editor(binary, edited, modified=True) as app:
                activate("Отчёты", "Дерево")
                activate("Дерево", "Ссылки для Ramus…")
                n = 9 if test == "encoded" else 2
                button = f"Qualifiers → Catalogs · {n}"
                activate("Ссылки для Ramus…", button)
                shown = [v for v in snapshot().values() if "#767" in v or "#768" in v]
                name, = [v for v in shown if "  ·  #767" in v]
                other, = [v for v in shown if "  ·  #768" in v]
                assert "Catalogs" in other and "×2" in other
                if test == "missing":
                    assert "нет файла" in name
                    activate(name, "В архиве RSF отсутствует elements/767/17/report.1.xml. "
                                   "Проверьте резервную копию проекта.")
                elif test == "encoded":
                    assert "Catalogs" in name and "×7" in name
                else:
                    assert "Проверьте шаблон XML и пути к классификаторам вручную" in name
                wait(button, click=True)
                wait(button, absent=True)
                save_and_close(edited)
            expected, actual = entries(safe), entries(edited)
            assert expected == actual, [k for k in set(expected) | set(actual)
                                        if expected.get(k) != actual.get(k)]
            print(f"XML · {test} · совпало {len(actual)} записей", flush=True)
        assert sha256(source.read_bytes()).hexdigest() == digest
        return

    order, sales = Path("order.rsf"), Path("sales.rsf")
    subprocess.run([binary, "demo", order, "--example", "order"], check=True, timeout=30)
    if types:
        def open_types():
            def rect(key):
                return call(connection, key, base + "Component", "GetExtents", "(u)", 0)[0]

            activate("Диаграммы", "A-0 · Выполнить заказ")
            activate("A0 · Выполнить заказ", "IDEF0  ·  A0")
            activate("A1 · Принять заказ", "Тип блока")
            items = snapshot()
            anchor, = [k for k, label in items.items() if label == "Тип блока"]
            x, y, w, h = rect(anchor)
            # The first combo box directly under the label, in the same column.
            choices = []
            for key in items:
                try:
                    if call(connection, key, acc, "GetRole")[0] == 11:
                        left, top, width, height = rect(key)
                        if left <= x + w // 2 < left + width and top >= y + h and height > 0:
                            choices.append((top, key))
                except GLib.Error:
                    pass
            assert choices, "Не нашёл список типов блока"
            _, box = min(choices)
            assert call(connection, box, base + "Action", "DoAction", "(i)", 0)[0]
            wait(BLOCK_TYPES[-1])
            labels = list(snapshot().values())
            assert all(labels.count(name) == 1 for name in BLOCK_TYPES)
            return box

        start = order.read_bytes()
        original = block_values(order)
        assert original[17] == 3
        previous = start
        # Each copy is opened from the preceding save, including the default
        # type 3 after a different value. Re-selecting it would not test a write.
        for value, name in enumerate(BLOCK_TYPES):
            saved = Path(f"type-{value}.rsf")
            saved.write_bytes(previous)
            with editor(binary, saved, modified=True) as app:
                combo = open_types()
                wait(name, click=True)
                time.sleep(.28)
                if name in snapshot().values():
                    assert call(connection, combo, base + "Action", "DoAction", "(i)", 0)[0]
                wait(name, absent=True)
                save_and_close(saved)
            assert block_values(saved) == {**original, 17: value}, name
            previous = saved.read_bytes()
            print(f"A1 · {name} → F_TYPE = {value}", flush=True)
        assert order.read_bytes() == start
        return

    Path("items.tsv").write_text(
        "Название\tКоличество\nМонтаж\t4\nДоставка\t4\nСборка\t2\n", encoding="utf-8"
    )
    subprocess.run([binary, "import", "items.tsv", sales, "--name", "Продажи"], check=True, timeout=30)
    with editor(binary, order) as app:
        for name, result in [
            ("Классификаторы", "+  Классификатор"),
            ("Матрицы", "Матричные проекции"),
            ("Отчёты", "Развернуть все отчёты"),
            ("Графики", "+  График"),
            ("Навигатор", "Найти путь"),
            ("Диаграммы", "A-0 · Выполнить заказ"),
            ("A0 · Выполнить заказ", "IDEF0  ·  A0"),
            ("A1 · Принять заказ", "Тип блока"),
        ]:
            activate(name, result)
        finish()

    with editor(binary, sales) as app:
        for name in ("Количество · строка 2 · 4", "Доставка"):
            activate(name, "Отмена")
            wait("Отмена", click=True)
            wait("Отмена", absent=True)
        activate("Удалить выбранный элемент", "Удалить элемент?")
        wait("Отмена", click=True)
        wait("Удалить элемент?", absent=True)
        wait("Доставка")
        finish()

    # Synthetic JSSP only. The draft must be reversible without dirtying the file.
    template = Path("rows.jssp")
    template.write_text('<p><%= data.getRows("Продажи").getRow(0) %></p>', encoding="utf-8")
    report = Path("reports.rsf")
    subprocess.run([binary, "add-report", sales, report, "--template", template, "--name", "Точки"],
                   check=True, timeout=30)
    review = subprocess.check_output([binary, "report-links", report], encoding="utf-8", timeout=30)
    match = re.search(r"Точки \(#(\d+)\)\s+·\s+(.*?)\s+×1", review)
    assert match and "Индексы для Ramus" in match[2], review

    def open_warning():
        activate("Отчёты", "Дерево")
        activate("Дерево", "Ссылки для Ramus…")
        activate("Ссылки для Ramus…", "Проверить · 1")
        activate(f"Точки  ·  #{match[1]} · {match[2]}", "Индексы для Ramus")
        activate("Индексы для Ramus", "Отменить замену")

    with editor(binary, report) as app:
        open_warning()
        activate("Отменить замену", "Индексы для Ramus")
        wait("Закрыть", click=True)
        wait("Индексы для Ramus", absent=True)
        finish()

    copy = Path("edited.rsf")
    copy.write_bytes(report.read_bytes())
    with editor(binary, copy, modified=True) as app:
        open_warning()
        wait("Применить", click=True)
        wait("Отменить замену", absent=True)
        save_and_close(copy)
    saved = Path("saved.jssp")
    subprocess.run([binary, "report", copy, saved, "--name", "Точки"], check=True, timeout=30)
    assert saved.read_bytes() == template.read_bytes().replace(b"getRow(0)", b"get(0)")
    print("Три исходных файла остались без изменений. В копии заменился только вызов getRow(0)")

    # The bulk action applies to executable calls only. A matching string in
    # visible text must survive, as must the referenced template.
    numeric = f'data.getReport("#{match[1]}")'
    parent = Path("parent.jssp")
    parent.write_text(f"<p>{numeric}</p><%= {numeric} %>", encoding="utf-8")
    linked = Path("linked.rsf")
    subprocess.run([binary, "add-report", copy, linked, "--template", parent, "--name", "Договор"],
                   check=True, timeout=30)
    with editor(binary, linked, modified=True) as app:
        activate("Отчёты", "Дерево")
        activate("Дерево", "Ссылки для Ramus…")
        activate("Ссылки для Ramus…", "Можно заменить · 1")
        wait("Заменить номера на имена", click=True)
        wait("Заменить номера на имена", absent=True)
        save_and_close(linked)
    for name, expected in [
        ("Точки", saved.read_bytes()),
        ("Договор", f'<p>{numeric}</p><%= data.getReport("Точки") %>'.encode()),
    ]:
        extracted = Path(name + ".jssp")
        subprocess.run([binary, "report", linked, extracted, "--name", name], check=True, timeout=30)
        assert extracted.read_bytes() == expected, f"Неверный шаблон после замены · {name}"
    print("Ссылка заменена по имени. Подпись и вложенный отчёт сохранились побайтно.")

    if not forms:
        return

    # Only the disposable Xvfb session started below. The type and name
    # inputs are currently unnamed in AT-SPI. Locate them by role and
    # their position either side of the visible "Тип данных" label.
    def keypress(seq):
        subprocess.run(["xdotool", "key", seq], check=True, timeout=10)
        time.sleep(.35)

    def click_input(role, above):
        def rect(key):
            return call(connection, key, base + "Component", "GetExtents", "(u)", 0)[0]

        items = snapshot()
        anchor = next(k for k, label in items.items() if label == "Тип данных")
        x, y, _, _ = rect(anchor)
        choices = []
        for key in items:
            try:
                if call(connection, key, acc, "GetRole")[0] == role:
                    left, top, width, height = rect(key)
                    if (top < y) == above and abs(left - x) < 5 and width > 0 and height > 0:
                        choices.append((abs(top - y), left + width // 2, top + height // 2))
            except GLib.Error:
                pass
        assert choices, "Не найдены поля формы атрибута"
        _, x, y = min(choices)
        windows = subprocess.check_output(
            ["xdotool", "search", "--onlyvisible", "--pid", str(app.pid)], text=True, timeout=10
        ).splitlines()
        assert len(windows) == 1, "Нужно одно окно тестовой программы"
        win, = windows
        subprocess.run(["xdotool", "windowfocus", win, "sleep", "0.20",
                        "mousemove", "--window", win, str(x), str(y), "sleep", "0.20",
                        "click", "1"], timeout=10, check=True)
        time.sleep(.45)

    def choose_field(kind):
        activate("+  Атрибут", "Тип данных")
        click_input(11, above=False)  # ATSPI_ROLE_COMBO_BOX
        wait(kind, click=True)
        time.sleep(.50)
        if "График по таблице" in snapshot().values():
            keypress("Escape")
        wait("График по таблице", absent=True)
        wait("Тип данных")

    with editor(binary, sales) as app:
        choose_field("Набор вариантов")
        activate("+  Пункт", "Варианты  ·  1")
        subprocess.run(["xdotool", "type", "--delay", "55", "One"], check=True, timeout=10)
        keypress("Return")
        wait("Варианты  ·  2")
        activate("Отмена", "Закрыть без сохранения")
        wait("Закрыть без сохранения", click=True)
        wait("Тип данных", absent=True)
        choose_field("Таблица")
        activate("Выбрать все", "Выбранные · 2")
        activate("Отмена", "Закрыть без сохранения")
        activate("Продолжить выбор", "Выбранные · 2")
        activate("Отмена", "Закрыть без сохранения")
        wait("Закрыть без сохранения", click=True)
        wait("Тип данных", absent=True)
        choose_field("Ссылка")
        wait("Связанный классификатор")
        click_input(79, above=True)  # ATSPI_ROLE_ENTRY
        subprocess.run(["xdotool", "type", "--delay", "55", "Item"], check=True, timeout=10)
        activate("Применить", "Item · строка 1 · Пусто")
        activate("Item · строка 1 · Пусто", "Нет связи")
        keypress("Down")
        keypress("Down")
        keypress("Return")
        wait("Item · строка 1 · Доставка")
        keypress("ctrl+z")
        wait("Item · строка 1 · Пусто")
        keypress("ctrl+z")
        wait("Item", absent=True)
        finish()

    team = Path("team.rsf")
    subprocess.run([binary, "demo", team, "--example", "team"], check=True, timeout=30)
    with editor(binary, team) as app:
        activate("Классификаторы", "+  Классификатор")
        activate("Вид таблицы", "Иерархия по полям…")
        activate("Иерархия по полям…", "Иерархия по полям")
        activate("+   Название   ·   Текст", "Групп 4    ·    Записей 4    ·    Вхождений 4")
        activate("Отмена", "Закрыть без сохранения")
        activate("Продолжить правку", "Порядок уровней")
        activate("Отмена", "Закрыть без сохранения")
        wait("Закрыть без сохранения", click=True)
        wait("Иерархия по полям", absent=True)
        activate("Матрицы", "Матричные проекции")
        activate("Проверка RACI…", "Проверка RACI")
        wait("Строк · 4     С замечаниями · 0")
        wait("Закрыть", click=True)
        wait("Проверка RACI", absent=True)
        finish()
    print("Ссылка, варианты, таблица, группировка и RACI проверены. Оба исходных файла сохранены без изменений.")


def main():
    parser = argparse.ArgumentParser(description="Сверить окно приложения в отдельном сеансе Linux")
    parser.add_argument("binary", type=Path, help="Путь к исполняемому файлу Tamus")
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--templates", dest="mode", action="store_const", const="templates",
                      help="Проверить предупреждения XML и изменения четырёх копий RSF")
    mode.add_argument("--types", dest="mode", action="store_const", const="types",
                      help="Проверить пять типов блоков IDEF0 и их коды в RSF")
    parser.add_argument("--java", action="store_true", help="Открыть все пять копий в Ramus после --types")
    mode.add_argument("--forms", dest="mode", action="store_const", const="forms",
                      help="Дополнительно проверить формы через xdotool")
    args = parser.parse_args()
    if args.java and args.mode != "types":
        parser.error("--java применяется только с --types")
    binary = args.binary.resolve(strict=True)
    with tempfile.TemporaryDirectory() as work:
        env = {k: v for k, v in os.environ.items()
               if not k.startswith(("TAMUS_", "DBUS_", "WAYLAND_", "AT_SPI_", "XDG_"))}
        env.update(HOME=work, XDG_DATA_HOME=f"{work}/data", XDG_CONFIG_HOME=f"{work}/config",
                   XDG_RUNTIME_DIR=work, XDG_SESSION_TYPE="x11", LIBGL_ALWAYS_SOFTWARE="1")
        subprocess.run(["xvfb-run", "-a", "-s", "-screen 0 1600x1080x24 -nolisten tcp",
                        "dbus-run-session", "--", sys.executable, "-B", "-c",
                        "import sys; sys.path.insert(0,sys.argv[1]); "
                        "from desktop_access import run_session; "
                        "mode = sys.argv[3]; run_session(sys.argv[2], mode == 'forms', "
                        "types=mode == 'types', templates=mode == 'templates')",
                        str(Path(__file__).resolve().parent), binary, args.mode or "basic"],
                       check=True, cwd=work, env=env, timeout=180)
        if args.java:
            check_block_types_in_java(Path(work))


if __name__ == "__main__":
    main()
