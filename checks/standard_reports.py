"""Compare eight XML reports before and after sending a renamed project to Ramus.

Run gradle -p checks gui cp first. With JDK 21 on PATH:
python3 -B checks/standard_reports.py target/debug/tamus
The only Java inputs are verified copies of the three bundled projects.
"""
from collections import Counter
from hashlib import sha256
from html.parser import HTMLParser
from pathlib import Path
import sys
import tempfile
from xml.etree import ElementTree as ET
from zipfile import ZIP_DEFLATED, ZipFile

from model_handoff import SAMPLES, entries, model_xml
from ramus_copies import legacy_input, prepare_java, require, run
from trial_copies import ROOT


class Text(HTMLParser):
    """Retain table boundaries, cell positions, heading text and paragraphs."""
    def __init__(self, path):
        super().__init__(convert_charrefs=True)
        self.paragraphs = []
        self.events = []
        self.pending = None
        self.feed(path.read_text(encoding="utf-8"))
        self.close()
        require(self.pending is None, "Оборван текст")

    def handle_starttag(self, tag, attrs):
        if tag in ("td", "th", "p"):
            require(self.pending is None, "Вложенный элемент")
            self.pending = []
        elif tag in ("table", "tr"):
            self.events.append((tag, ""))
        elif tag == "br" and self.pending is not None:
            self.pending.append(" ")

    def handle_data(self, data):
        if self.pending is not None:
            self.pending.append(data)

    def handle_endtag(self, tag):
        if tag in ("td", "th", "p"):
            require(self.pending is not None, "Неожиданный конец текста")
            text = " ".join("".join(self.pending).split())
            self.pending = None
            self.events.append((tag, text))
            if tag == "p":
                self.paragraphs.append(text)
        elif tag in ("table", "tr"):
            self.events.append(("/" + tag, ""))


def read_rows(project, key):
    # These three RSF inputs are pinned by SHA-256 before any XML parsing.
    root = ET.fromstring(project[f"data/{key}.xml"])
    names = {f.get("id"): f.get("name") for f in root.findall("fields/field")}
    return [{names[f.get("id")]: f.text or "" for f in row}
            for row in root.findall("data/row")]


def model_keys(project):
    """Derive IDEF0 paths and owner names from the two Russian fixtures."""
    elements = {r["ELEMENT_ID"]: r for r in read_rows(project, "elements")}
    owners = {elements[r["OUNER_ID"]]["ELEMENT_NAME"]
              for r in read_rows(project, "IDEF0/attribute_function_ouners")
              if r["OUNER_ID"] in elements}
    # Model #3 uses qualifier 9. Index siblings by their explicit predecessor.
    children = {}
    for r in read_rows(project, "Core/attribute_hierarchicals"):
        node = r["ELEMENT_ID"]
        if elements[node]["QUALIFIER_ID"] == "9":
            key = (r["PARENT_ELEMENT_ID"], r["PREVIOUS_ELEMENT_ID"])
            require(key not in children, "Неоднозначный порядок блоков")
            children[key] = node
    root = children.pop(("-1", "-1"))
    paths = {}
    stack = [(root, "A")]
    while stack:
        parent, prefix = stack.pop()
        prev, pos = "-1", 1
        while (parent, prev) in children:
            prev = children.pop((parent, prev))
            code = prefix + str(pos)
            paths[code] = " ".join(elements[prev]["ELEMENT_NAME"].split())
            stack.append((prev, code))
            pos += 1
    require(not children and len(paths) == 26, "Не удалось восстановить дерево IDEF0")
    return paths, owners


def compare(sample, report, reference, output, paths, owners, selected=False):
    a, b = Text(reference), Text(output)
    old = sample == "ru/Пример модели.rsf" and not selected
    english = sample.startswith("en/")
    # In the Russian passport only, the Java engine carries a label over
    # from an empty table to the next printed table. Tamus hides it.
    if report == 767 and not english:
        caption = "Входы процесса и их поставщики"
        require(Counter(a.paragraphs) == Counter(b.paragraphs) + Counter({caption: 2}),
                "Проверьте подписи к пустым таблицам")
        def without_captions(doc):
            return [x for x in doc.events if x != ("p", caption)]
        left, right = without_captions(a), without_captions(b)
    else:
        left, right = a.events, b.events
    count, differing = Counter(), Counter()
    labels, headers, column = [], [], 0
    for (tag, x), (other, y) in zip(left, right, strict=True):
        require(tag == other, f"Нарушена структура отчёта {sample} #{report}")
        count[tag] += 1
        if tag == "tr":
            column = 0
            headers = []
        elif tag == "th":
            headers.append(x)
            labels = headers
        elif tag == "td":
            field = labels[column]
            column += 1
        if x == y:
            continue
        require(tag == "td", f"Различается подпись #{report}")
        if old and report == 767 and field in ("Потребитель", "Поставщик"):
            require(not x and y, "Ожидалась пустая ячейка только в исходном Ramus")
            require(set(y.split("; ")) <= owners, "Неизвестный владелец процесса")
        elif not english and report == 768 and field == "Функция":
            # The query has the same function title. Tamus takes its full
            # IDEF0 code from the diagram tree, including the parent code.
            code, space, title = x.partition(" ")
            full, _, title2 = y.partition(" ")
            require(space and title and title == title2 and code in ("A0", "A3", "A4"),
                    "Изменилось имя процесса или короткий код Ramus")
            require(paths.get(full) == title2, f"Неверный код на схеме · {y}")
        else:
            raise ValueError(f"Различается ячейка {sample} #{report} · {field}")
        differing[field] += 1
    expected = Counter()
    if old and report == 767:
        expected.update({"Поставщик": 18, "Потребитель": 44})
    if not english and report == 768:
        expected["Функция"] = 24
    require(differing == expected, f"Проверьте различия · {differing}")
    count["differences"] = sum(differing.values())
    label = " · выбран классификатор ответственных" if selected else ""
    print(f"{sample} #{report}{label} · ячеек {count['td'] + count['th']} · различий {dict(differing)}")
    return count


def owner_copy(exe, folder, java, source, copy, native, numbers):
    # Compare against a separately prepared Java copy. Change only the
    # list of catalogs used for staff attached to a mechanism.
    key = "properties/idef0.xml"
    raw = entries(copy)
    require(key not in raw, "В исходном примере уже выбраны ответственные")
    review = run(exe, "ramus-copy", source, cwd=folder)
    require("--owner-catalog" in review and "— 22." in review,
            "Ожидается подсказка о 22 назначениях без списка ответственных")
    prepared = folder / "owners.rsf"
    result = run(exe, "ramus-copy", source, "--owner-catalog", "Трудовые ресурсы",
                 "--output", prepared, cwd=folder)
    require("--owner-catalog" not in result and "ответственных для проверки · 1" in result,
            "После настройки должна остаться одна запись без предупреждения")
    actual = entries(prepared)
    props = ET.fromstring(actual.pop(key))
    require([(e.get("key"), e.text.strip()) for e in props.findall("entry")]
            == [("OUNERS_IDS", "15")], "Неверная настройка ответственных")
    # Ramus stores every registered file path once in the streams table.
    table = "data/streams.xml"
    ending = b"</data></table>"
    require(raw[table].endswith(ending), "Проверьте реестр файлов Ramus")
    raw[table] = (raw[table][:-len(ending)]
                  + b'<row><f id="0">/properties/idef0.xml</f></row>' + ending)
    require(actual == raw, "Изменились другие данные после выбора ответственных")
    reference = folder / "owners-control.rsf"
    raw[key] = (b'<?xml version="1.0" encoding="UTF-8"?>\n'
                b'<!DOCTYPE properties SYSTEM "http://java.sun.com/dtd/properties.dtd">\n'
                b'<properties><entry key="OUNERS_IDS">15 </entry></properties>\n')
    with ZipFile(reference, "x", ZIP_DEFLATED) as out:
        for path, data in raw.items():
            out.writestr(path, data)
    test = folder / "owners"
    control = folder / "control"
    for path, rsf in ((test, prepared), (control, reference)):
        path.mkdir()
        run(*java, "StandardReports", rsf, path, *map(str, numbers), cwd=folder)
    for report in numbers:
        html = f"{report}.html"
        require((test / html).read_bytes() == (control / html).read_bytes(),
                f"Результат не совпал с независимой настройкой · {report}")
        run(exe, "report", prepared, test / f"native-{html}", "--name", f"#{report}", cwd=folder)
        require((test / f"native-{html}").read_bytes() == (native / f"native-{html}").read_bytes(),
                f"Изменились результаты Tamus · {report}")
        if report != 767:
            require((test / html).read_bytes() == (native / html).read_bytes(),
                    f"Изменился другой отчёт Ramus · {report}")
    # Reuse the comparison with the same caption exception, allowing no
    # cell differences now that both engines know the owner catalog.
    return compare("ru/Пример модели.rsf", 767, test / "767.html", test / "native-767.html",
                   {}, set(), selected=True)


def xml_variants(exe, folder, original):
    """Keep 768 intact as a valid control while varying only report 767."""
    first, second = [f"elements/{n}/17/report.1.xml" for n in (767, 768)]
    xml = original[first]
    require(xml.count(b".Qualifiers") == 7 and original[second].count(b".Qualifiers") == 2,
            "Неожиданные пути в английских шаблонах")
    for name, body in [
        ("encoded", xml.replace(b".Qualifiers", b".Qu&#x61;lifiers")),
        ("unknown", xml.replace(b"Enterprise activity.Inputs.Qualifiers",
                                b"Absent source.Inputs.Qualifiers", 1)),
        ("broken", xml[:-21]),
        ("missing", None),
    ]:
        before = original.copy()
        if body is None:
            del before[first]
        else:
            require(body != xml, f"Не изменилась тестовая форма {name}")
            before[first] = body
        source, copy = folder / f"{name}.rsf", folder / f"{name}-safe.rsf"
        with ZipFile(source, "x", ZIP_DEFLATED) as out:
            for path, data in before.items():
                out.writestr(path, data)
        digest = sha256(source.read_bytes()).digest()
        review = run(exe, "report-links", source, "--xml-catalogs", "--output", copy, cwd=folder)
        require(sha256(source.read_bytes()).digest() == digest, f"Изменён источник {name}")
        expected = before.copy()
        expected[second] = original[second].replace(b".Qualifiers", b".Catalogs")
        if name == "encoded":
            expected[first] = xml.replace(b".Qualifiers", b".Catalogs")
        else:
            message = "нет файла" if name == "missing" else "вручную"
            require(any("(#767)" in line and message in line for line in review.splitlines()),
                    f"Отсутствует предупреждение для шаблона {name}")
        require(entries(copy) == expected, f"Неверное изменение архива для {name}")
    print("XML · код символа, неизвестный путь, оборванный документ и отсутствие файла проверены")


def verify(exe, folder, java, sample):
    digest, _, size = SAMPLES[sample]
    source = ROOT / sample
    require(sha256(source.read_bytes()).hexdigest() == digest, "Неизвестный образец")
    folder.mkdir()
    original = entries(source)
    paths, owners = model_keys(original) if sample.startswith("ru/") else ({}, set())
    numbers = list(range(767, 767 + size))
    name = "Цех & сборка <2026> — 東京"
    first = "Enterprise activity" if sample.startswith("en/") else "Деятельность предприятия"
    expected, _ = model_xml(original, first, name, size)
    renamed = folder / "renamed.rsf"
    run(exe, "organize", "rename", source, renamed, "--name", "#3", "--to", name, cwd=folder)
    require(entries(renamed) == expected, "При изменении названия менялись другие записи")
    control = legacy_input(source, folder / "independent.rsf") if "Пример" in sample else source
    if sample.startswith("en/"):
        xml_variants(exe, folder, original)
        # The checked Java version spells the connector Catalogs. Prepare
        # its reference independently, without using the Rust path parser.
        control = folder / "reference.rsf"
        with ZipFile(control, "x", ZIP_DEFLATED) as out:
            for path, data in original.items():
                if path in ("elements/767/17/report.1.xml", "elements/768/17/report.1.xml"):
                    require(data.count(b".Qualifiers") == (7 if "/767/" in path else 2),
                            "Неизвестный путь шаблона")
                    data = data.replace(b".Qualifiers", b".Catalogs")
                    expected[path] = expected[path].replace(b".Qualifiers", b".Catalogs")
                out.writestr(path, data)
        updated = folder / "names.rsf"
        run(exe, "report-links", renamed, "--xml-catalogs", "--output", updated, cwd=folder)
        require(entries(updated) == expected, "Изменён текст за пределами путей XML")
        renamed = updated
    copy = folder / "ramus.rsf"
    run(exe, "ramus-copy", renamed, "--output", copy, cwd=folder)
    final = entries(copy)
    for path in expected:
        if path.endswith("report.1.xml"):
            require(final[path] == expected[path], f"Изменено содержимое {path}")
    for label, src, model in (("before", control, source), ("after", copy, renamed)):
        out = folder / label
        out.mkdir()
        run(*java, "StandardReports", src, out, *map(str, numbers), cwd=folder)
        for report in numbers:
            run(exe, "report", model, out / f"native-{report}.html", "--name", f"#{report}", cwd=folder)
    total = Counter()
    for report in numbers:
        for path in (f"{report}.html", f"native-{report}.html"):
            require((folder / "before" / path).read_bytes() == (folder / "after" / path).read_bytes(),
                    f"Отчёт изменился после переименования · {sample} · {path}")
        compared = compare(sample, report, folder / "before" / f"{report}.html",
                           folder / "before" / f"native-{report}.html", paths, owners)
        if sample == "ru/Пример модели.rsf" and report == 767:
            total["matched_after_setup"] = compared["differences"]
        total += compared
    if sample == "ru/Пример модели.rsf":
        changed = owner_copy(exe, folder, java, renamed, copy, folder / "after", numbers)
        require(changed["td"] + changed["th"] == 411 and not changed["differences"],
                "Проверьте данные паспорта с классификатором ответственных")
        total["matched_after_setup"] -= changed["differences"]
    require(sha256(source.read_bytes()).hexdigest() == digest, "Изменён исходный проект")
    return total


if __name__ == "__main__":
    if len(sys.argv) != 2:
        raise SystemExit("Укажите исполняемый файл Tamus")
    with tempfile.TemporaryDirectory(prefix="tamus-xml-") as directory:
        root = Path(directory)
        binary = Path(sys.argv[1]).resolve(strict=True)
        java = prepare_java(root)
        run("javac", "-encoding", "UTF-8", "-cp", java[-1], "-d", root,
            Path(__file__).resolve().with_name("StandardReports.java"), cwd=root)
        counts = Counter()
        for i, sample in enumerate(SAMPLES):
            counts += verify(binary, root / str(i), java, sample)
        for key, n in {"table": 245, "tr": 706, "th": 476, "td": 1063, "differences": 110}.items():
            require(counts[key] == n, f"Проверьте число {key} · {counts[key]}")
        cells = counts["th"] + counts["td"]
        same = cells - counts["differences"]
        print(f"Совпали {same} из {cells} ячеек, включая заголовки")
        print(f"После выбора ответственных · {same + counts['matched_after_setup']} из {cells}")
