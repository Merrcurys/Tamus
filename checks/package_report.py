#!/usr/bin/env python3
"""Check one distribution using generated files in a private temporary directory."""
import argparse
import hashlib
from html.parser import HTMLParser
import json
from pathlib import Path
import subprocess
import tempfile
import zipfile
from xml.etree import ElementTree as ET


class Text(HTMLParser):
    def __init__(self):
        super().__init__()
        self.body = False
        self.content = []

    def handle_starttag(self, name, attrs):
        if name == "body":
            self.body = True

    def handle_endtag(self, name):
        if name == "body":
            self.body = False

    def handle_data(self, data):
        if self.body and data.strip():
            self.content.append(data.strip())


def check(test, reason):
    if not test:
        raise ValueError(reason)


def digest(raw):
    return hashlib.sha256(raw).hexdigest()


def office(path, ext, expected):
    def lines(xml):
        return [v.text for v in ET.fromstring(archive.read(xml)).findall(".//{*}t")]

    with zipfile.ZipFile(path) as archive:
        check(archive.testzip() is None, "Ошибка архива")
        check(len(archive.namelist()) == len(set(archive.namelist())), "Повтор файла в архиве")
        if ext == "docx":
            check(lines("word/document.xml") == expected, "Содержимое DOCX")
        else:
            strings = lines("xl/sharedStrings.xml")
            sheet = ET.fromstring(archive.read("xl/worksheets/sheet1.xml"))
            values = [strings[int(v.text)] for v in sheet.findall(".//{*}v")]
            check(values == ["Маршрут", *expected], "Содержимое XLSX")
        parts = {}
        for name in sorted(archive.namelist()):
            payload = archive.read(name)
            if name == "docProps/core.xml" and ext == "xlsx":
                # Creation and modification time differ for consecutive exports.
                core = ET.fromstring(payload)
                for key in ("created", "modified"):
                    node = core.find("{http://purl.org/dc/terms/}" + key)
                    check(node is not None and node.text, f"Нужна дата {key}")
                    node.text = ""
                payload = ET.tostring(core)
            parts[name] = digest(payload)
        return digest(json.dumps(parts, sort_keys=True).encode())


def page(path, expected):
    # Identical pages need not have identical font object numbers.
    text = subprocess.check_output(
        ["pdftotext", "-layout", "-enc", "UTF-8", path, "-"], timeout=45
    ).decode("utf-8").replace("\r\n", "\n")
    lines = [s.strip() for s in text.splitlines() if s.strip()]
    check(lines and lines[0].split() == ["Маршрут", "Tamus"], "Заголовок PDF")
    check(lines[1:] == [*expected, "Страница 1"], "Текст PDF")
    pixels = subprocess.check_output(["pdftoppm", "-r", "120", path], timeout=45)
    check(pixels.startswith(b"P6"), "Нужна страница PDF")
    return {"pdf_text": digest(text.encode()), "pdf_120dpi": digest(pixels)}


def run(binary, where, pdf=False):
    def command(*args, json_output=False):
        result = subprocess.run([*binary, *args], cwd=where, capture_output=True, timeout=90)
        if result.returncode:
            raise RuntimeError(f"{args[0]} · {result.stderr.decode('utf-8', 'replace')[:240]}")
        return json.loads(result.stdout) if json_output else result.stdout

    def path(name):
        return where / name

    path("sales.tsv").write_bytes(
        "Название\tКоличество\nМонтаж\t4\nДоставка\t4\nСборка\t2\n".encode()
    )
    command("import", "sales.tsv", "sales.rsf", "--name", "Продажи")
    original = path("sales.rsf").read_bytes()
    source = """<% var rs=data.getRows("Продажи"); var row=rs.get(1); %>
<p>Первая · <%=rs.getRow(0)%></p>
<p>Номер · <%=row.getId()%></p>
<p>Поиск · <%=rs.getRow(row.getElementId())%></p>
<p>Элемент · <%=row.getElement().getId() == row.getElementId()%></p>"""
    expected = ["Первая · Монтаж", "Номер · 2", "Поиск · Доставка", "Элемент · true"]
    documents = {}
    for case, body in (("initial", source), ("portable", source.replace("getRow(0)", "get(0)"))):
        path("input.jssp").write_bytes(body.encode())
        name = f"{case}.rsf"
        command("add-report", "sales.rsf", name, "--template", "input.jssp", "--name", "Маршрут")
        before = path(name).read_bytes()
        trial = command("check-copy", name, "--json", json_output=True)
        checks = trial["details"]["report_checks"]
        check(trial["intact"] and trial["details"]["portable"] == "verified", "Повторное открытие RSF")
        check(checks == {"numeric_links": 0, "warnings": 1 + (case == "initial")}, checks)
        copy = f"{case}-copy.rsf"
        command("ramus-copy", name, "--output", copy)
        outputs = {}
        for ext in ["jssp", "html", "pdf", "docx", "xlsx"]:
            file = f"{case}.{ext}"
            command("report", copy, file, "--name", "Маршрут")
            raw = path(file).read_bytes()
            if ext == "jssp":
                check(raw == body.encode(), "Изменился исходный шаблон")
                continue
            if ext == "html":
                text = Text()
                text.feed(raw.decode("utf-8"))
                check(text.content[-4:] == expected, text.content)
                outputs["html"] = digest(raw)
            if ext in ("docx", "xlsx"):
                outputs[ext] = office(path(file), ext, expected)
            if ext == "pdf":
                check(raw.startswith(b"%PDF-"), "Нужен PDF")
                if pdf:
                    outputs.update(page(path(file), expected))
        if documents:
            check(outputs == documents, "Различия между двумя вариантами шаблона")
        else:
            documents = outputs
        check(before == path(name).read_bytes(), "Изменён входной проект")
    check(original == path("sales.rsf").read_bytes(), "Изменена таблица")
    return {"build": trial["details"]["build"], "rows": expected, "files": documents}


def main():
    parser = argparse.ArgumentParser(description="Сверить два варианта шаблона и экспорт из пакета Tamus")
    parser.add_argument("binary", type=Path, help="tamus или tamus-cli.exe")
    parser.add_argument("--pdf", action="store_true", help="сверить через pdftotext и pdftoppm")
    args = parser.parse_args()
    binary = args.binary.resolve(strict=True)
    with tempfile.TemporaryDirectory() as work:
        result = run([binary], Path(work), args.pdf)
    print(json.dumps(result, indent=2, ensure_ascii=False))


if __name__ == "__main__":
    main()
