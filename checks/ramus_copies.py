"""Verify the plugin list and the three original samples using the actual Java engine.

Run gradle gui cp in checks first. Test files and JVM state stay in a private
temporary folder. Only the documented reference samples are passed to Java.
"""
import hashlib
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile
from xml.etree import ElementTree as ET
from zipfile import ZipFile


CHECKS = Path(__file__).resolve().parent
PROJECT = CHECKS.parent
EXAMPLES = PROJECT.parent / "ramus" / "dest" / "doc"
FILES = (
    "ru/Пример модели.rsf",
    "ru/Model example.rsf",
    "en/Enterprise activity.rsf",
)
DOC_TABLES = {"data/Doc/attribute_document_ways.xml", "data/Doc/attribute_doc_preferences.xml"}
MANIFEST = "data/application_metadata.xml"


def require(condition, message):
    if not condition:
        raise RuntimeError(message)


def run(*args, cwd):
    result = subprocess.run(
        args, cwd=cwd, check=True, stdout=subprocess.PIPE,
        encoding="utf-8", timeout=180
    )
    return result.stdout.strip()


def legacy_input(source, dest):
    """Make an independent Java input for exactly the 2009 tutorial.

    The reference JVM can't open this particular file with its last,
    unused plugin listed. Never apply this fixture edit to user projects.
    """
    require(hashlib.sha256(source.read_bytes()).hexdigest() ==
            "5dec3925622a3b0a06aed75af811418b55d0736d3c411eaadff6ab520a91bf1a",
            "Неизвестная версия старой учебной модели")
    with ZipFile(source) as src:
        for key in DOC_TABLES:
            parts = ET.fromstring(src.read(key)).findall("data")
            require(len(parts) == 1 and not len(parts[0]) and not (parts[0].text or "").strip(),
                    f"В таблице есть данные · {key}")
        listing = src.read(MANIFEST)
        changes = [
            (b'<entry key="Plugin_28">Attribute.Doc.Way</entry>', b''),
            (b'<entry key="PluginCount">29</entry>', b'<entry key="PluginCount">28</entry>'),
        ]
        for old, new in changes:
            require(listing.count(old) == 1, "Неожиданный список модулей")
            listing = listing.replace(old, new)
        with ZipFile(dest, "x") as out:
            for key in src.namelist():
                if not key.endswith("/"):
                    out.writestr(key, listing if key == MANIFEST else src.read(key))
    return dest


def season_fields(path):
    """Track the original type declaration and its qualifier binding.

    Branch columns absent from the source can acquire defaults in Java.
    No values from a third-party plugin are inferred from the declaration.
    """
    def select(archive, table, keys):
        root = ET.fromstring(archive.read("data/" + table + ".xml"))
        columns = {f.get("id"): f.get("name") for f in root.findall("./fields/field")}
        found = []
        for row in root.findall("./data/row"):
            record = {columns[c.get("id")]: c.text for c in row}
            if record.get("ATTRIBUTE_ID") == "51":
                found.append(tuple(record[k] for k in keys))
        return found

    with ZipFile(path) as archive:
        definition = select(archive, "attributes", [
            "ATTRIBUTE_NAME", "ATTRIBUTE_TYPE_PLUGIN_NAME", "ATTRIBUTE_TYPE_NAME",
            "ATTRIBUTE_TYPE_COMPARABLE", "ATTRIBUTE_SYSTEM",
        ])
        binding = select(archive, "qualifiers_attributes", [
            "QUALIFIER_ID", "ATTRIBUTE_SYSTEM", "ATTRIBUTE_POSITION",
        ])
        require(definition == [("PLAN_FIELDS", "Season", "PlanField", "TRUE", "TRUE")]
                and binding == [("23", "TRUE", "5")],
                "Изменились описание поля #51 или связь с классификатором #23")


def prepare_java(work):
    folders = [work]
    for suffix in ("classes/java/main", "resources/main"):
        folders.extend(sorted((CHECKS / "build").glob("*/" + suffix)))
    cp = os.pathsep.join([str(p) for p in folders] + [
        (CHECKS / f).read_text(encoding="utf-8").strip() for f in ("cp", "gui.cp")
    ])
    run("javac", "-encoding", "UTF-8", "-cp", cp, "-d", work,
        CHECKS / "Check.java", CHECKS / "Registered.java", cwd=work)
    return ["java", "-Djava.awt.headless=true", "-Dfile.encoding=UTF-8",
            f"-Duser.home={work}", "-cp", cp]


def verify(executable, work):
    java = prepare_java(work)
    registry = sorted(run(*java, "Registered", cwd=work).splitlines())
    code = (PROJECT / "rust" / "compatibility.rs").read_text(encoding="utf-8")
    block = code.split("const REGISTERED:", 1)[1].split("];", 1)[0]
    names = re.findall(r'"([^"]+)"', block)
    require(registry and registry == names, "Список модулей не совпадает с Java Ramus")
    print(f"Модулей Java Ramus проверено {len(names)}", flush=True)

    for index, name in enumerate(FILES):
        source = EXAMPLES / name
        before = source.read_bytes()
        reference = legacy_input(source, work / "independent.rsf") if index == 0 else source
        copy = work / f"prepared-{index}.rsf"
        saved = work / f"resaved-{index}.rsf"
        review = json.loads(run(executable, "ramus-copy", source, "--json",
                                "--output", copy, cwd=work))
        require(not review["missing"], f"{name} · недоступные модули")
        season = [{"plugin": "Season", "kind": "PlanField", "fields": 1}]
        require(review["unknown_types"] == (season if index == 2 else []),
                f"{name} · не совпал перечень неизвестных типов")
        with ZipFile(source) as a, ZipFile(copy) as b, ZipFile(reference) as expected:
            paths = [p for p in a.namelist() if not p.endswith("/")]
            require(sorted(paths) == sorted(b.namelist()), f"{name} · изменён состав RSF")
            changed = [p for p in paths if a.read(p) != b.read(p)]
            require(changed == ([MANIFEST] if index == 0 else []), f"{name} · изменились записи {changed}")
            require(all(b.read(p) == expected.read(p) for p in paths),
                    f"{name} · содержимое копии отличается от независимого образца")
        run(*java, "Check", saved, copy, cwd=work)
        # A Java save may reorder rows. Compare with an independent Java-only
        # save to isolate any change introduced by the Rust exporter.
        baseline = work / f"control-{index}.rsf"
        run(*java, "Check", baseline, reference, cwd=work)

        def differences(a, b):
            return json.loads(run(executable, "compare", a, b, "--json", cwd=work))["changes"]

        from_original = differences(source, saved)
        control = differences(source, baseline)
        require(from_original == control, f"{name} · различия не совпадают с контролем Java")
        require(not differences(baseline, saved), f"{name} · копия отличается от контроля")
        if index == 0:
            for archive in (saved, baseline):
                with ZipFile(archive) as check:
                    require(set(paths) - set(check.namelist()) == DOC_TABLES,
                            "Изменился состав удалённых Java таблиц")
            require(len(control) == 2 and
                    {(x["kind"], x["state"], x["context"]) for x in control} ==
                    {("extension", "removed", p) for p in DOC_TABLES},
                    "Java должна исключить ровно две пустые таблицы Doc.Way")
            print("В обеих записях Java отсутствуют две пустые таблицы Doc.Way", flush=True)
        if index == 2:
            for archive in (source, copy, saved, baseline):
                season_fields(archive)
            print("Season.PlanField · описание #51 и связь с #23 сохранились в четырёх файлах", flush=True)
        require(before == source.read_bytes(), f"{name} · исходник изменён")
        print(f"{name} · записей RSF {len(paths)}, после Java отличий от оригинала "
              f"{len(from_original)}, от контрольного сохранения 0", flush=True)


if __name__ == "__main__":
    if len(sys.argv) != 2:
        raise SystemExit("python3 checks/ramus_copies.py target/debug/tamus")
    with tempfile.TemporaryDirectory(prefix="tamus-ramus-") as folder:
        verify(Path(sys.argv[1]).resolve(strict=True), Path(folder))
