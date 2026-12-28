"""Reproduce the two-level report with Ramus on JDK 21 and Tamus.

Run gradle -p checks gui cp first. Point the second argument at a trusted
local installation of Rhino 1.7.15 with the script engine jar. Only the
fixed report written below is executed. No database or project from the
working directory is passed to the JVM.
"""
from html.parser import HTMLParser
import os
from pathlib import Path
import sys
import tempfile

from ramus_copies import CHECKS, require, run


DETAIL = """<html><head></head><body><table><tr><th>Товар</th><th>Масса</th></tr>
<tr><td>Яблоки</td><td>198</td></tr>
<tr><td>Груши</td><td>572</td></tr>
<tr><td colspan="2">Итого 770 кг</td></tr></table></body></html>"""
ORDER = """<html><head></head><body><table><thead>
<tr><th>Партия</th><th>Состав</th><th>Город</th></tr></thead>
<tbody><tr><td rowspan="2">Коралл</td><td>Проверено<%= data.getReport("Продукция") %>Подпись</td>
<td>Самара</td></tr><tr><td colspan="2">Получено</td></tr></tbody></table></body></html>"""


class Layout(HTMLParser):
    """Compare cells, spans and text in order, ignoring generated styles."""
    def __init__(self, path):
        super().__init__()
        self.events = []
        self.inside = 0
        self.feed(path.read_text(encoding="utf-8"))
        self.close()
        require(self.inside == 0, "Не закрыта таблица")

    def handle_starttag(self, name, attrs):
        if name == "table":
            self.inside += 1
        if name in ("table", "tr", "th", "td"):
            span = dict(attrs)
            self.events.append((name, int(span.get("colspan", 1)), int(span.get("rowspan", 1))))

    def handle_endtag(self, name):
        if name in ("table", "tr", "th", "td"):
            self.events.append("/" + name)
        if name == "table":
            self.inside -= 1

    def handle_data(self, text):
        if self.inside and text.strip():
            self.events.append(text.strip())


def verify(executable, rhino, work):
    jars = [(rhino / f"{name}-1.7.15.jar").resolve(strict=True)
            for name in ("rhino", "rhino-engine")]
    (work / "detail.jssp").write_text(DETAIL, encoding="utf-8")
    (work / "order.jssp").write_text(ORDER, encoding="utf-8")
    run(executable, "demo", "base.rsf", cwd=work)
    run(executable, "add-report", "base.rsf", "detail.rsf",
        "--template", "detail.jssp", "--name", "Продукция", cwd=work)
    run(executable, "add-report", "detail.rsf", "order.rsf",
        "--template", "order.jssp", "--name", "Ведомость", cwd=work)
    project = work / "order.rsf"
    before = project.read_bytes()
    run(executable, "report", project, "native.html", "--name", "Ведомость", cwd=work)
    paths = [work]
    for suffix in ("classes/java/main", "resources/main"):
        paths.extend(sorted((CHECKS / "build").glob("*/" + suffix)))
    cp = os.pathsep.join([str(p) for p in paths] + [
        (CHECKS / f).read_text(encoding="utf-8").strip() for f in ("cp", "gui.cp")
    ] + [str(p) for p in jars])
    run("java", "-XX:TieredStopAtLevel=1", "-Djava.awt.headless=true", "-Dfile.encoding=UTF-8",
        f"-Duser.home={work}", "-cp", cp, CHECKS / "NestedReport.java", cwd=work)
    original = Layout(work / "reference.html").events
    native = Layout(work / "native.html").events
    require(original == native, "Ячейки, значения или объединения различаются")
    require(original.count("/table") == 2 and original.count("/tr") == 7
            and original.count("/th") == 5 and original.count("/td") == 9
            and original.count("Итого 770 кг") == 1, "Неожиданный состав отчёта")
    require(project.read_bytes() == before, "Исходный проект изменился")
    print(f"Совпали 2 таблицы, 7 строк, 14 ячеек и итог · событий {len(native)}")


if __name__ == "__main__":
    if len(sys.argv) != 3:
        raise SystemExit("python3 checks/nested_report.py target/debug/tamus PATH_TO_RHINO")
    with tempfile.TemporaryDirectory(prefix="tamus-jssp-") as folder:
        verify(Path(sys.argv[1]).resolve(strict=True), Path(sys.argv[2]).resolve(), Path(folder))
