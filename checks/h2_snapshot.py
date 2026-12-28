"""Check a Ramus H2 snapshot against the Java engine that created it."""
from collections import Counter
import json
import os
from pathlib import Path
import sys
import tempfile
from xml.etree import ElementTree as ET
from zipfile import ZipFile

from ramus_copies import CHECKS, EXAMPLES, FILES, require, run


def rows(table):
    # NULL is omitted by TableToXML. An empty string has a present cell.
    return Counter(tuple(sorted((f.attrib["id"], f.text or "") for f in row))
                   for row in table.findall("./data/row"))


def compare(control, tested):
    stats = {"tables": 0, "records": 0, "files": 0, "file_bytes": 0}
    with ZipFile(control) as a, ZipFile(tested) as b:
        paths = lambda z: [p for p in z.namelist() if not p.endswith("/")]
        expected = set(paths(a))
        require(expected == set(paths(b)) and len(expected) == len(paths(b)),
                "Состав двух файлов RSF различается")
        for path in sorted(expected):
            x, y = a.read(path), b.read(path)
            if not path.startswith("data/"):
                require(x == y, f"{path} · изменилось содержимое")
                stats["files"] += 1
                stats["file_bytes"] += len(x)
                continue
            left, right = ET.fromstring(x), ET.fromstring(y)
            require(left.tag == right.tag and left.attrib == right.attrib,
                    f"{path} · корневой элемент XML различается")
            if left.tag == "properties":
                prop = lambda e: Counter((v.attrib["key"], v.text or "") for v in e.findall("entry"))
                require(prop(left) == prop(right), f"{path} · различаются свойства")
                continue
            require(left.tag == "table", f"{path} · неизвестная служебная запись")
            columns = lambda e: [v.attrib for v in e.findall("./fields/field")]
            require(columns(left) == columns(right), f"{path} · различия схемы")
            previous, actual = rows(left), rows(right)
            require(previous == actual, f"{path} · не совпали записи "
                    f"{sum((previous-actual).values())} из {sum(previous.values())}")
            stats["tables"] += 1
            stats["records"] += sum(previous.values())
    return stats


def verify(executable, work):
    folders = [work]
    for suffix in ("classes/java/main", "resources/main"):
        folders.extend(sorted((CHECKS / "build").glob("*/" + suffix)))
    cp = os.pathsep.join([str(p) for p in folders] + [
        (CHECKS / f).read_text(encoding="utf-8").strip() for f in ("cp", "gui.cp")
    ])
    run("javac", "-encoding", "UTF-8", "-cp", cp, "-d", work,
        CHECKS / "H2Snapshot.java", CHECKS / "Check.java", cwd=work)
    java = ["java", "-XX:TieredStopAtLevel=1", "-Djava.awt.headless=true", "-Dfile.encoding=UTF-8",
            f"-Duser.home={work}", "-Duser.timezone=UTC", "-cp", cp]
    for index, name in enumerate(FILES):
        source = EXAMPLES / name
        before = source.read_bytes()
        copy = work / f"prepared-{index}.rsf"
        folder = work / f"snapshot-{index}"
        # The older Russian tutorial requires Doc.Way. Remove only the
        # empty dependency after verification by the compatibility checker.
        run(executable, "ramus-copy", source, "--output", copy, cwd=work)
        engine = run(*java, "H2Snapshot", copy, folder, cwd=work)
        control = folder / "control.rsf"
        baseline = folder / "baseline.rsf"
        run(*java, "Check", baseline, control, cwd=work)
        for label, inputs in [
            ("zip", [folder / "ramus.sql", "--files", folder / "files.zip"]),
            ("binary", [folder / "embedded.sql"]),
        ]:
            target = folder / f"{label}.rsf"
            resaved = folder / f"{label}-java.rsf"
            command = [executable, "import-h2", *inputs, "--offset", "UTC", "--json"]
            check = json.loads(run(*command, cwd=work))
            require(not target.exists(), "Сводка не должна создавать RSF")
            report = json.loads(run(*command, "--output", target, cwd=work))
            require(check == report, "Результат не соответствует предварительной проверке")
            stats = compare(control, target)
            require(all(report[k] == v for k, v in stats.items()), "Ошибка в статистике")
            run(*java, "Check", resaved, target, cwd=work)
            compare(baseline, resaved)
            print(f"{name} · {label} · H2 {engine} · {stats}", flush=True)
        # Re-read with synthetic server profiles. No server starts, no
        # active key is issued and user preferences stay local.
        dest = folder / "first-server"
        command = [executable, "import-h2", folder / "server.sql",
                   "--offset", "UTC", "--json"]
        preview = json.loads(run(*command, cwd=work))
        require("test-editor" not in json.dumps(preview), "В обычной сводке есть имя участника")
        named = json.loads(run(*command, "--review-access", cwd=work))
        require("IGNORE-USER-VALUE" not in json.dumps(named) and not dest.exists(),
                "Просмотр прав должен скрывать старые пароли и не создавать проект")
        require(any(g["administrator"] and g["target"] is None for g in named["source"]),
                "Старая группа admin должна остаться без прав")
        require(preview["access"]["profiles"] == 3 and not dest.exists(),
                "Ожидаются три образца и отсутствие активных профилей")
        migrated = json.loads(run(*command, "--team-dir", dest, "--title", "Отдел", cwd=work))
        require(preview == migrated, "Изменились сведения о правах")
        index = (dest / "team.json").read_text(encoding="utf-8")
        require("IGNORE-USER-VALUE" not in index, "В журнал попало закрытое поле")
        team = json.loads(index)
        members = {v["member"]["name"]: v["member"] for v in team["users"]}
        require(members == {m["name"]: m for m in named["profiles"]}
                and team.get("groups", []) == named["groups"],
                "Сохранённые профили или области доступа отличаются от показанных")
        require(all(not v["member"]["active"] and not v["digest"] for v in team["users"]),
                "В новом проекте появился действующий ключ")
        require(members["test-editor"]["groups"] == [1]
                and members["test-editor"]["role"] == "editor"
                and members["test-admin"]["role"] == "viewer"
                and members["test-reader"]["role"] == "viewer",
                "Неверно перенесены права")
        with ZipFile(next((dest / "revisions").glob("*.rsf"))) as shared, ZipFile(control) as private:
            paths = set(shared.namelist())
            require(not any(p.startswith("user/") for p in paths),
                    "Личные настройки попали в общий проект")
            need = {p for p in private.namelist() if not p.startswith(("data/", "user/"))}
            require(need == {p for p in paths if not p.startswith("data/")}
                    and all(shared.read(p) == private.read(p) for p in need),
                    "Изменились файлы проекта")
        run(executable, "server", "verify", dest, cwd=work)
        print(f"{name} · перенос прав и проверка первой версии пройдены", flush=True)
        require(source.read_bytes() == before, "Исходник изменился")


if __name__ == "__main__":
    if len(sys.argv) != 2:
        raise SystemExit("python3 checks/h2_snapshot.py target/debug/tamus")
    with tempfile.TemporaryDirectory(prefix="tamus-h2-") as folder:
        verify(Path(sys.argv[1]).resolve(strict=True), Path(folder))
