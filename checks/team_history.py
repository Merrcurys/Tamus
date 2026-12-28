"""Exercise an installed Tamus CLI with two writers and an independent reader.

Only loopback and a disposable project. Normal CI does not start this longer
experiment. No existing keys, models, ports or server paths are accepted.
"""
import argparse
from contextlib import contextmanager
from hashlib import sha256
from io import BytesIO
import json
from pathlib import Path
import random
import subprocess
import tempfile
from urllib.parse import urlparse
from zipfile import ZipFile, ZipInfo, ZIP_DEFLATED

if not __debug__:
    raise SystemExit('Запустите проверку без -O и PYTHONOPTIMIZE')


@contextmanager
def serve(binary, work, repo):
    command = [binary, "server", "serve", repo, "--listen", "127.0.0.1:0"]
    with subprocess.Popen(command, cwd=work, stdout=subprocess.PIPE, text=True) as backend:
        try:
            address = backend.stdout.readline().strip().split()[-1]
            parsed = urlparse(address)
            assert parsed.hostname == "127.0.0.1" and parsed.port
            yield address
        finally:
            backend.terminate()
            backend.wait(timeout=15)


def project(base, number, attachment):
    marker = "Принять заказ".encode()
    label = f"Принять заказ {number:04d}".encode()
    replacements = 0
    data = BytesIO()
    with ZipFile(BytesIO(base)) as source, ZipFile(data, "w", ZIP_DEFLATED) as out:
        def entry(name, content):
            # Avoid time-dependent ZIP bytes in consecutive exports.
            out.writestr(ZipInfo(name), content, compress_type=ZIP_DEFLATED)
        for name in sorted(source.namelist()):
            buf = source.read(name)
            if name in {"data/Core/attribute_texts.xml", "data/elements.xml"}:
                replacements += buf.count(marker)
                buf = buf.replace(marker, label)
            entry(name, buf)
        entry("legacy/Материалы.bin", attachment)
    assert replacements == 2, "Контрольная модель изменилась"
    return data.getvalue()


def footprint(path):
    sizes = [f.stat().st_size for f in path.rglob("*") if f.is_file()]
    return len(sizes), sum(sizes)


def exercise(binary, work, total, kib, replace):
    def cli(*args, rejected=None):
        result = subprocess.run([binary, *map(str, args)], cwd=work, text=True,
                                capture_output=True, timeout=180, encoding="utf-8")
        if rejected:
            assert result.returncode == 1 and rejected in result.stderr, (
                'Ожидался отказ', rejected, result.returncode, result.stderr[:250]
            )
            return None
        if result.returncode:
            raise RuntimeError(result.stderr[:500])
        return result.stdout.strip()

    def team(user, *args, rejected=None):
        text = cli("team", "--json", "--key", f"{user}.tamus-key",
                   "--server", server, *args, rejected=rejected)
        return None if rejected else json.loads(text)

    def verify_log(user):
        page = team(user, "log")
        assert len(page) == min(total, 100)
        items = []
        while page:
            items.extend(page)
            assert len(items) <= total
            page = team(user, "log", "--before", page[-1]["number"])
        assert [x["number"] for x in items] == list(range(total, 0, -1))
        assert [x["sha256"] for x in items] == list(reversed(digests))
        for item in items[:-1]:
            number = item["number"]
            assert item["author"] == ("Первый" if number % 2 == 0 else "Второй")
            assert item["message"] == f"Согласование {number}"
        return items

    def download(user, number):
        tmp = work / "Получено.rsf"
        entry = team(user, "download", tmp.name, "--revision", number)
        digest = sha256(tmp.read_bytes()).hexdigest()
        assert entry["number"] == number and entry["sha256"] == digest == digests[number - 1]
        tmp.unlink()

    cli("demo", "Пример.rsf")
    base = (work / "Пример.rsf").read_bytes()
    sample = work / "Заказ.rsf"
    static = random.Random(297).randbytes(1024 * kib)
    sample.write_bytes(project(base, 1, static))
    digests = [sha256(sample.read_bytes()).hexdigest()]
    cli("check", sample.name)
    repo = "Команда.tamus-server"
    cli("server", "init", repo, sample.name, "--name", "Заказы", "--compact")
    for user in ("Первый", "Второй", "Читатель"):
        role = "viewer" if user == "Читатель" else "editor"
        cli("server", "grant", repo, "--role", role, "--name", user, "--key", f"{user}.tamus-key")
    previous = 1
    print("versions files bytes", flush=True)
    print(previous, *footprint(work / repo), flush=True)
    stale = denied = 0
    for end in sorted({max(2, total // 3), max(3, 2 * total // 3), total}):
        with serve(binary, work, repo) as server:
            assert team("Читатель", "status")["head"]["number"] == previous
            for number in range(previous + 1, end + 1):
                author = "Первый" if number % 2 == 0 else "Второй"
                if replace and (number - 1) % replace == 0:
                    static = random.Random(297 + number).randbytes(1024 * kib)
                data = project(base, number, static)
                sample.write_bytes(data)
                options = ("--base", number - 1, "-m", f"Согласование {number}")
                if number % 10 == 0:
                    team("Читатель", "publish", sample.name, *options,
                         rejected="Доступно только чтение проекта")
                    denied += 1
                    team(author, "publish", sample.name, "--base", number-2,
                         "-m", "Устаревшая версия", rejected="Вышла новая версия")
                    stale += 1
                    assert team(author, "status")["head"]["number"] == number - 1
                entry = team(author, "publish", sample.name, *options)
                digests.append(sha256(data).hexdigest())
                assert entry["number"] == number and entry["sha256"] == digests[-1]
                assert entry["bytes"] == len(data)
                assert entry["author"] == author
                download("Читатель", number)
                if number % 20 == 0 or number == end:
                    print(number, *footprint(work / repo), flush=True)
            previous = end
        cli("server", "verify", repo)

    with serve(binary, work, repo) as server:
        log = verify_log("Читатель")
        team("Второй", "download", sample.name, "--revision", 1,
             rejected="Укажите новый путь для загрузки")
        assert sha256(sample.read_bytes()).hexdigest() == digests[-1]
        full = "Восстановление.tamus-server"
        cli("server", "backup", repo, full, "--full")
        assert team("Второй", "status")["head"]["number"] == total
    cli("server", "verify", full)
    _, packed = footprint(work / repo)
    _, normal = footprint(work / full)
    if not replace:
        assert packed < normal
    # The journal includes member records, which are disabled in the backup.
    # Compare object bytes as well as total regular file sizes.
    total_bytes = sum(item["bytes"] for item in log)
    records = json.loads((work / repo / "team.json").read_text(encoding="utf-8"))
    deltas = records.get('packed', {})
    used = sum(deltas.get(item["sha256"], item)["bytes"] for item in log)
    assert total_bytes >= used
    if replace == 1 and kib >= 512:
        assert not deltas
    print(f"stored {used} original {total_bytes} deltas {len(deltas)} full {total-len(deltas)}", flush=True)
    print(f"compact {packed} full {normal} saved {(1-packed/normal)*100:.2f}%", flush=True)
    cli("server", "grant", full, "--name", "Контроль", "--key", "Контроль.tamus-key")
    with serve(binary, work, full) as server:
        for user in ("Первый", "Второй", "Читатель"):
            team(user, "status", rejected="Ключ недействителен или доступ отозван")
        assert log == verify_log("Контроль")
        for number in range(total, 0, -1):
            download("Контроль", number)
    print(f"OK {total} revisions, {stale} conflicts, {denied} denied, "
          "reopened for backup, full recovery, old keys disabled", flush=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("--versions", type=int, default=105)
    parser.add_argument("--kib", type=int, default=512)
    parser.add_argument("--replace", type=int, default=0,
                        help="через сколько версий целиком менять вложение, 0 для постоянного")
    args = parser.parse_args()
    if args.replace < 0:
        parser.error("Период замены вложения не может быть отрицательным")
    if not 3 <= args.versions <= 500 or not 64 <= args.kib <= 4096 or args.kib * args.versions > 512 * 1024:
        parser.error("Допустимо 3–500 версий с вложением 64–4096 КиБ и общим размером до 512 МиБ")
    with tempfile.TemporaryDirectory() as tmp:
        exercise(args.binary.resolve(strict=True), Path(tmp), args.versions, args.kib, args.replace)
