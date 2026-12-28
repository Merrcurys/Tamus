"""Rename each pinned Ramus sample three times using one CLI or every order of three.

No input paths besides executable programs. With --java use the Ramus engine on
copies of the same fixtures, once per distinct sample and title.
"""
import argparse
from hashlib import sha256
from itertools import permutations
import json
from pathlib import Path
import tempfile
from xml.sax.saxutils import escape
from zipfile import ZipFile

from ramus_copies import prepare_java, require, run
from trial_copies import ROOT

QUALIFIERS = "data/qualifiers.xml"
SAMPLES = {
    # SHA-256, entries in the RSF, reports with literal model references.
    "ru/Model example.rsf": ("851ba3b602061e6ee849ef4a89551bb9b9961a380f27b7bba5303a91013561e1", 72, 3),
    "ru/Пример модели.rsf": ("5dec3925622a3b0a06aed75af811418b55d0736d3c411eaadff6ab520a91bf1a", 46, 3),
    "en/Enterprise activity.rsf": ("de41a20a2b235f80ead16d659b38b2ff63ac70a3d831502966ce0f2a209a5a17", 65, 2),
}


def entries(path):
    with ZipFile(path) as archive:
        files = [item for item in archive.infolist() if not item.is_dir()]
        data = {item.filename: archive.read(item) for item in files}
        require(len(files) == len(data), "Повторяется имя записи в RSF")
        return data


def model_xml(source, old, title, count):
    # These three specific samples have one affected field in qualifiers
    # and only literal references (not prose) in the XML reports below.
    expected = source.copy()
    new = escape(title).encode()
    original = old.encode()
    require(source[QUALIFIERS].count(original) == 1, "Неверное число названий")
    expected[QUALIFIERS] = source[QUALIFIERS].replace(original, new)
    reports = {}
    for key, buf in source.items():
        if key.endswith("/report.1.xml") and original in buf:
            reports[key] = expected[key] = buf.replace(original, new)
    require(len(reports) == count, "Изменился набор отчётов")
    return expected, reports


def check_java(java, cli, folder, model, title, reports):
    ready = model.with_suffix(".portable.rsf")
    saved = model.with_suffix(".java.rsf")
    reply = json.loads(run(cli, "ramus-copy", model.name, "--json",
                           "--output", ready.name, cwd=folder))
    require(not reply["missing"], "Не удалось подготовить копию для Java")
    wanted = folder / "title.txt"
    wanted.write_text(title, encoding="utf-8")
    run(*java, "Check", saved, ready, wanted, cwd=folder)
    reread = entries(saved)
    for name, payload in reports.items():
        require(reread.get(name) == payload, f"Ramus изменил шаблон {name}")


def exercise(programs, root, java):
    routes = list(permutations(programs)) if len(programs) == 3 else [programs * 3]
    for index, (name, (digest, size, count)) in enumerate(SAMPLES.items()):
        source = ROOT / name
        raw = source.read_bytes()
        require(sha256(raw).hexdigest() == digest, f"Изменён учебный пример {name}")
        initial = entries(source)
        require(len(initial) == size, "Изменился состав исходного файла")
        old = "Деятельность предприятия" if name.startswith("ru/") else "Enterprise activity"
        titles = ["Цех А & Точка <1>", "Экспорт — 東京", old]
        for route, clients in enumerate(routes):
            folder = root / f"model-{index}-{route}"
            folder.mkdir()
            first = previous = folder / "Исходный файл.rsf"
            first.write_bytes(raw)
            for num, (cli, title) in enumerate(zip(clients, titles, strict=True), 1):
                output = folder / f"Шаг {num}.rsf"
                before = previous.read_bytes()
                run(cli, "organize", "rename", previous.name, output.name,
                    "--name", "#3", "--to", title, cwd=folder)
                require(previous.read_bytes() == before, "Изменён входной файл")
                expected, reports = model_xml(initial, old, title, count)
                actual = entries(output)
                diff = sorted(k for k in actual.keys() | expected.keys() if actual.get(k) != expected.get(k))
                require(not diff, f"{name}, маршрут {route + 1}, шаг {num} · отличия {diff[:5]}")
                if java and route == 0:
                    check_java(java, cli, folder, output, title, reports)
                previous = output
            report = json.loads(run(clients[0], "compare", first.name, previous.name, "--json", cwd=folder))
            require(report["changes"] == [], "Появились посторонние изменения")
        require(source.read_bytes() == raw, "Изменён исходный пример")
        print(f"{name} · маршрутов {len(routes)}, записей {size}, шаблонов {count}, отличий 0", flush=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description="Сравнить RSF на каждом шаге переименования модели")
    parser.add_argument("programs", nargs="+", type=Path, help="Один или три пути к приложению или CLI")
    parser.add_argument("--java", action="store_true", help="Проверить название и шаблоны через Ramus")
    args = parser.parse_args()
    if len(args.programs) not in (1, 3):
        parser.error("Укажите один или три пути к программам")
    with tempfile.TemporaryDirectory(prefix="tamus-names-") as work:
        root = Path(work)
        exercise([p.resolve(strict=True) for p in args.programs], root, prepare_java(root) if args.java else None)
