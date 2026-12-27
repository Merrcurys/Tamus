#!/usr/bin/env python3
"""Exercise the actual Linux accessibility bus on disposable projects.

Run with /usr/bin/python3 -B checks/desktop_access.py path/to/tamus. Needs
python3-gi, at-spi2-core, dbus, Xvfb and xauth. No desktop session is reused.
"""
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


def run_session(binary):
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

    order, sales = Path("order.rsf"), Path("sales.rsf")
    subprocess.run([binary, "demo", order, "--example", "order"], check=True, timeout=30)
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
        activate("Файл", "Сохранить Ctrl+S")
        wait("Сохранить Ctrl+S", click=True)
        original = report.read_bytes()
        stop = time.monotonic() + 24
        while copy.read_bytes() == original:
            assert time.monotonic() < stop, "Не появилась изменённая копия"
            time.sleep(.10)
        finish()
    saved = Path("saved.jssp")
    subprocess.run([binary, "report", copy, saved, "--name", "Точки"], check=True, timeout=30)
    assert saved.read_bytes() == template.read_bytes().replace(b"getRow(0)", b"get(0)")
    print("Три исходных файла остались без изменений. В копии заменился только вызов getRow(0)")


def main():
    if len(sys.argv) != 2:
        raise SystemExit("Укажите файл приложения Tamus")
    binary = Path(sys.argv[1]).resolve(strict=True)
    with tempfile.TemporaryDirectory() as work:
        env = {k: v for k, v in os.environ.items()
               if not k.startswith(("TAMUS_", "DBUS_", "WAYLAND_", "AT_SPI_", "XDG_"))}
        env.update(HOME=work, XDG_DATA_HOME=f"{work}/data", XDG_CONFIG_HOME=f"{work}/config",
                   XDG_RUNTIME_DIR=work, XDG_SESSION_TYPE="x11", LIBGL_ALWAYS_SOFTWARE="1")
        subprocess.run(["xvfb-run", "-a", "-s", "-screen 0 1600x1080x24 -nolisten tcp",
                        "dbus-run-session", "--", sys.executable, "-B", "-c",
                        "import sys; sys.path.insert(0,sys.argv[1]); "
                        "from desktop_access import run_session; run_session(sys.argv[2])",
                        str(Path(__file__).resolve().parent), binary],
                       check=True, cwd=work, env=env, timeout=180)


if __name__ == "__main__":
    main()
