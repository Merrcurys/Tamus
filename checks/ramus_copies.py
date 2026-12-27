"""Verify the plugin list and the three original samples using the actual Java engine.

Run gradle gui cp in checks first. Test files and JVM state stay in a private
temporary folder. Only the documented reference samples are passed to Java.
"""
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile
from zipfile import ZipFile


CHECKS = Path(__file__).resolve().parent
PROJECT = CHECKS.parent
EXAMPLES = PROJECT.parent / "ramus" / "dest" / "doc"
FILES = (
    "ru/Пример модели.rsf",
    "ru/Model example.rsf",
    "en/Enterprise activity.rsf",
)


def require(condition, message):
    if not condition:
        raise RuntimeError(message)


def run(*args, cwd):
    result = subprocess.run(
        args, cwd=cwd, check=True, stdout=subprocess.PIPE,
        encoding="utf-8", timeout=180
    )
    return result.stdout.strip()


def verify(executable, work):
    folders = [work]
    for suffix in ("classes/java/main", "resources/main"):
        folders.extend(sorted((CHECKS / "build").glob("*/" + suffix)))
    cp = os.pathsep.join([str(p) for p in folders] + [
        (CHECKS / f).read_text(encoding="utf-8").strip() for f in ("cp", "gui.cp")
    ])
    run("javac", "-encoding", "UTF-8", "-cp", cp, "-d", work,
        CHECKS / "Check.java", CHECKS / "Registered.java", cwd=work)
    java = ["java", "-Djava.awt.headless=true", "-Dfile.encoding=UTF-8",
            f"-Duser.home={work}", "-cp", cp]
    registry = sorted(run(*java, "Registered", cwd=work).splitlines())
    code = (PROJECT / "rust" / "compatibility.rs").read_text(encoding="utf-8")
    block = code.split("const REGISTERED:", 1)[1].split("];", 1)[0]
    names = re.findall(r'"([^"]+)"', block)
    require(registry and registry == names, "Список модулей не совпадает с Java Ramus")
    print(f"Модулей Java Ramus проверено {len(names)}", flush=True)

    for index, name in enumerate(FILES):
        source = EXAMPLES / name
        before = source.read_bytes()
        copy = work / f"prepared-{index}.rsf"
        saved = work / f"resaved-{index}.rsf"
        review = json.loads(run(executable, "ramus-copy", source, "--json",
                                "--output", copy, cwd=work))
        require(not review["missing"], f"{name} · недоступные модули")
        with ZipFile(source) as a, ZipFile(copy) as b:
            paths = [p for p in a.namelist() if not p.endswith("/")]
            require(set(paths) == set(b.namelist()), f"{name} · изменён состав RSF")
            changed = [p for p in paths if a.read(p) != b.read(p)]
            expected = ["data/application_metadata.xml"] if index == 0 else []
            require(changed == expected, f"{name} · изменились записи {changed}")
        run(*java, "Check", saved, copy, cwd=work)
        # A Java save may reorder rows. Compare with an independent Java-only
        # save to isolate any change introduced by the Rust exporter. The old
        # Russian file cannot be opened in Java without the Doc.Way fix, so
        # require a zero-difference comparison against that original directly.
        direct = work / f"control-{index}.rsf"
        baseline = source
        if index != 0:
            run(*java, "Check", direct, source, cwd=work)
            baseline = direct
        def differences(a, b):
            return json.loads(run(executable, "compare", a, b, "--json", cwd=work))["changes"]

        from_original = differences(source, saved)
        control = differences(source, baseline)
        require(from_original == control, f"{name} · различия не совпадают с контролем Java")
        require(not differences(baseline, saved), f"{name} · копия отличается от контроля")
        require(before == source.read_bytes(), f"{name} · исходник изменён")
        print(f"{name} · записей RSF {len(paths)}, после Java отличий от оригинала "
              f"{len(from_original)}, от контрольного сохранения 0", flush=True)


if __name__ == "__main__":
    if len(sys.argv) != 2:
        raise SystemExit("python3 checks/ramus_copies.py target/debug/tamus")
    with tempfile.TemporaryDirectory(prefix="tamus-ramus-") as folder:
        verify(Path(sys.argv[1]).resolve(strict=True), Path(folder))
