#!/usr/bin/env python3
"""Check the three distributed examples without Java or third-party modules.

Use a separate reader for both source and output. A clean project may acquire
derived names or tree rows when opened. Record source and prepared counts
separately, then require the prepared copy to survive another save.
"""
import hashlib
import io
import json
import os
import subprocess
import sys
import tempfile
import zipfile
from pathlib import Path
from xml.etree import ElementTree as ET

ROOT = Path(__file__).resolve().parents[1] / "tests" / "data" / "models"
SAMPLES = {
    "ru/Model example.rsf": (38, 4641, 32, 43306),
    "ru/Пример модели.rsf": (36, 4584, 8, 16880),
    "en/Enterprise activity.rsf": (38, 4524, 25, 27598),
}
PROPERTIES = {"data/application_metadata.xml", "data/sequences.xml"}


def require(ok, message):
    if not ok:
        raise ValueError(message)


def inspect(data):
    tables, files, properties = {}, {}, {}
    with zipfile.ZipFile(io.BytesIO(data)) as archive:
        require(archive.testzip() is None, "Ошибка CRC в RSF")
        seen = set()
        for item in archive.infolist():
            if item.is_dir():
                continue
            key = item.filename
            require(key not in seen, "Повторяется путь в RSF")
            seen.add(key)
            raw = archive.read(item)
            if not key.startswith("data/") or not key.endswith(".xml"):
                files[key] = raw
                continue
            doc = ET.fromstring(raw)
            if key in PROPERTIES:
                entries = [(e.get("key"), e.text or "") for e in doc.findall("entry")]
                properties[key] = sorted(entries)
                continue
            if doc.tag != "table":
                files[key] = raw
                continue
            fields = sorted((int(f.attrib["id"]), f.attrib["name"], f.get("type"))
                            for f in doc.findall("./fields/field"))
            rows = []
            for row in doc.findall("./data/row"):
                # Distinguish an absent field from a present empty one.
                rows.append(sorted((int(f.attrib["id"]), f.text or "") for f in row.findall("f")))
            tables[key] = (fields, rows)
    require(set(properties) == PROPERTIES, "Не найдены свойства модели")
    return tables, files, properties


def count(snapshot):
    tables, files, _ = snapshot
    return (len(tables), sum(len(rows) for _, rows in tables.values()),
            len(files), sum(map(len, files.values())))


def compare(original, prepared):
    tables, files, _ = original
    ready, copied, _ = prepared
    require(files == copied, "Файлы отличаются от исходной модели")
    require(tables.keys() <= ready.keys(), "Потеряна таблица исходной модели")
    matching, changed, added = 0, 0, 0
    for name, (fields, rows) in ready.items():
        if name not in tables:
            added += len(rows)
            continue
        before, source = tables[name]
        require(before == fields, "Изменились описания полей")
        require(len(rows) >= len(source), "Потеряны исходные записи")
        same = sum(x == y for x, y in zip(source, rows))
        matching += same
        changed += len(source) - same
        added += len(rows) - len(source)
    return dict(same=matching, changed=changed, added=added)


def test_one(binary, name):
    input_path = ROOT / name
    original = input_path.read_bytes()
    source = inspect(original)
    require(count(source) == SAMPLES[name], "Неизвестный образец")
    with tempfile.TemporaryDirectory() as folder:
        folder = Path(folder)
        file = folder / "исходный проект.rsf"
        file.write_bytes(original)

        def run(*args):
            return subprocess.check_output([binary, *args], cwd=folder, timeout=120)

        reply = run("check-copy", file, "--json")
        require(file.read_bytes() == original and list(folder.iterdir()) == [file],
                "Проверка оставила файлы или изменила оригинал")
        report = json.loads(reply)
        data = report["details"]
        if os.environ.get("GITHUB_ACTIONS") == "true":
            require(data["build"] == {
                "number": os.environ["GITHUB_RUN_NUMBER"],
                "revision": os.environ["GITHUB_SHA"][:8],
            }, "Другая сборка в сводке пробной копии")
        require(report["intact"] and data["metadata"] and data["sequences"]
                and data["changes"] == 0, "После чтения модели есть отличия")
        require(data["portable"] == "verified", "Копия для Java не проверена")
        require(data["unknown_types"] == int(name.startswith("en/"))
                and data["unused_doc_way"] is (name == "ru/Пример модели.rsf"),
                "Предупреждения Java не совпадают с образцом")
        require("Season" not in str(report) and "PlanField" not in str(report),
                "В анонимную сводку попало имя расширения")
        require(str(file) not in str(report) and file.name not in str(report),
                "В сводке найдено имя исходной модели")
        copy = folder / "сохранённый.rsf"
        again = folder / "повтор.rsf"
        run("convert", file, copy)
        saved = inspect(copy.read_bytes())
        run("convert", copy, again)
        require(saved == inspect(again.read_bytes()), "Повторное сохранение изменило данные")
        native = folder / "рабочий проект.tamus"
        native_again = folder / "повтор.tamus"
        exported = folder / "для обмена.rsf"
        run("convert", file, native)
        blob = native.read_bytes()
        snapshot = blob[48:]
        require(blob[:8] == b"TAMUS\r\n\x1a" and int.from_bytes(blob[8:12], "little") == 2,
                "Неверная сигнатура или версия рабочего проекта")
        require(int.from_bytes(blob[12:16], "little") == len(snapshot)
                and blob[16:48] == hashlib.sha256(snapshot).digest(), "Неверная контрольная сумма")
        require(inspect(snapshot) == saved, "При переходе на .tamus изменились данные")
        run("convert", native, native_again)
        require(inspect(native_again.read_bytes()[48:]) == saved, "При записи .tamus изменились данные")
        run("convert", native_again, exported)
        require(inspect(exported.read_bytes()) == saved, "При экспорте из .tamus изменились данные")
        require(native.read_bytes() == blob, "Экспорт изменил исходный .tamus")
        require(file.read_bytes() == original, "Утрачена исходная копия")
        result = compare(source, saved)
        # All three distributed fixtures round trip without adding derived
        # tables or records. Keep the very first write under the same test.
        require(count(saved) == count(source) and result["changed"] == result["added"] == 0,
                "При первом сохранении изменились исходные записи или состав таблиц")
        for key, n in zip(("tables", "rows", "streams"), count(saved)):
            require(data[key] == {"matched": n, "total": n}, "Различаются счётчики " + key)
    require(input_path.read_bytes() == original, "Изменился исходный образец")
    return dict(sample=name, raw=count(source), saved=count(saved),
                rows=result, second=True, native=True, portable=data["portable"])


def main():
    binary = Path(sys.argv[1]).resolve(strict=True)
    for name in SAMPLES:
        print("TAMUS_COPY_TRIAL", json.dumps(test_one(binary, name)), flush=True)


if __name__ == "__main__":
    main()
