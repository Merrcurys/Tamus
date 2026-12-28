"""Simultaneous uploads from three installed Tamus clients to an ephemeral local server."""
import argparse
from concurrent.futures import ThreadPoolExecutor
from hashlib import sha256
import json
from pathlib import Path
import random
import socket
import subprocess
import tempfile
from threading import Barrier
from urllib.parse import urlparse

from team_history import footprint, project, serve


def check(condition, message):
    if not condition:
        raise ValueError(message)


def digest(content):
    return sha256(content).hexdigest()


def headers(stream):
    result = bytearray()
    while len(result) < 16384:
        line = stream.readline(16384)
        if line == b"\r\n":
            return bytes(result) + line
        check(line.endswith(b"\r\n"), "Ответ прерван")
        result.extend(line)
    raise ValueError("Слишком длинный заголовок")


def length(head, limit):
    values = [line.partition(b":")[2].strip() for line in head.lower().splitlines()
              if line.startswith(b"content-length:")]
    check(len(values) == 1 and values[0].isdigit(), "Не указан размер")
    n = int(values[0])
    check(0 < n <= limit, "Размер вне диапазона")
    return n


def exchange(listener, port, barrier, mode, digests):
    # Only for the local test fixture. Never print HTTP headers or saved keys.
    incoming, _ = listener.accept()
    with incoming, socket.create_connection(("127.0.0.1", port), timeout=30) as backend:
        incoming.settimeout(30)
        with incoming.makefile("rb") as client, backend.makefile("rb") as server:
            head = headers(client)
            check(head.startswith(b"PUT /v1/rsf HTTP/1.1\r\n"), "Ожидается публикация")
            size = length(head, 2 * 1024 * 1024)
            backend.sendall(head)
            interim = headers(server)
            check(interim.startswith(b"HTTP/1.1 100 "), "Сервер не подтвердил готовность")
            incoming.sendall(interim)
            content = client.read(size)
            check(len(content) == size and digest(content) in digests, "Изменён тестовый RSF")
            # All writers must pass preflight on the same base before a
            # single one of them can finish transmitting a project.
            cut = size // 2
            backend.sendall(content[:cut])
            barrier.wait(timeout=30)
            if mode == "interrupted":
                return None
            backend.sendall(content[cut:])
            final = headers(server)
            code = int(final.split(b" ", 2)[1])
            size = length(final, 65536)
            result = server.read(size)
            check(len(result) == size, "Неполный ответ сервера")
            if mode != "lost":
                incoming.sendall(final + result)
            return code


def exercise(binary, work, rounds, kib, writers=None):
    def cli(*args, program=binary):
        return subprocess.run([program, *map(str, args)], cwd=work, text=True,
                              capture_output=True, timeout=100, encoding="utf-8")

    def read(result):
        check(result.returncode == 0, f"Клиент завершился с кодом {result.returncode}")
        return result.stdout.strip()

    def team(user, address, *args):
        return cli("team", "--json", "--key", f"{user}.tamus-key",
                   "--server", address, *args, program=editors.get(user, binary))

    def verify(user, address, number):
        output = work / "Проверка.rsf"
        entry = json.loads(read(team(user, address, "download", output.name, "--revision", number)))
        actual = digest(output.read_bytes())
        check(actual == entry["sha256"] == journal[number - 1], "Скачана другая версия")
        check(entry["number"] == number, "Ошибочный номер версии")
        output.unlink()
        return entry

    def publish_batch(address, mode, payloads):
        base = len(journal)
        parsed = urlparse(address)
        check(parsed.hostname == "127.0.0.1" and parsed.port, "Ожидается локальный сервер")
        barrier = Barrier(len(payloads))
        hashes = set(map(digest, payloads.values()))
        with socket.socket() as listener:
            listener.bind(("127.0.0.1", 0))
            listener.listen(len(payloads))
            listener.settimeout(30)
            url = f"http://127.0.0.1:{listener.getsockname()[1]}"
            replies = [pool.submit(exchange, listener, parsed.port, barrier, mode, hashes)
                       for _ in payloads]
            clients = {}
            for user, data in payloads.items():
                sample = work / f"{user}.rsf"
                sample.write_bytes(data)
                clients[user] = pool.submit(team, user, url, "publish", sample.name, "--base", base,
                                            "-m", f"Правка {base} · {user}")
            previous = pool.submit(verify, observer, address, base)
            codes = [item.result() for item in replies]
            previous.result()
            results = {name: job.result() for name, job in clients.items()}
        for name, data in payloads.items():
            check((work / f"{name}.rsf").read_bytes() == data, "Изменён исходный файл")
        head = json.loads(read(team(observer, address, "status")))["head"]
        if mode == "race":
            check(sorted(codes) == [200, 412, 412], f"Ответы при конкуренции · {codes}")
            winners = [name for name, r in results.items() if not r.returncode]
            check(len(winners) == 1, "Нужна одна принятая версия")
            for name, result in results.items():
                if name in winners:
                    check(json.loads(result.stdout) == head, "Не совпала запись журнала")
                else:
                    check(result.returncode == 1 and "Вышла новая версия" in result.stderr,
                          "Ожидается сообщение о конфликте")
            winner = winners[0]
        else:
            winner, = payloads
            result = results[winner]
            check(result.returncode == 1 and "Не удалось подтвердить публикацию" in result.stderr,
                  "Нужна подсказка о проверке журнала")
            if mode == "interrupted":
                check(codes == [None] and head["number"] == base and head["sha256"] == journal[-1],
                      "Незавершённое вложение изменило журнал")
                return
            check(codes == [200], "Сервер не подтвердил запись")
        check(head["author"] == winner and head["message"] == f"Правка {base} · {winner}",
              "Ошибочный автор или сообщение")
        check(head["number"] == base + 1 and head["sha256"] == digest(payloads[winner]),
              "Сохранён неверный снимок")
        journal.append(head["sha256"])
        check(verify(observer, address, base + 1) == head, "Читатель открыл другую запись")
        wins[winner] += int(mode == "race")

    authors = ("Анна", "Борис", "Вера")
    editors = dict(zip(authors, writers or [binary] * 3, strict=True))
    observer = "Читатель"
    repo = work / "Команда.tamus-server"
    read(cli("demo", "Пример.rsf"))
    original = (work / "Пример.rsf").read_bytes()
    example = work / "Начало.rsf"
    static = random.Random(705).randbytes(1024 * kib)
    example.write_bytes(project(original, 1, static))
    journal = [digest(example.read_bytes())]
    wins = dict.fromkeys(authors, 0)
    read(cli("server", "init", repo, example, "--name", "Заказы", "--compact"))
    for user in (*authors, observer):
        role = "viewer" if user == observer else "editor"
        read(cli("server", "grant", repo, "--role", role, "--name", user, "--key", f"{user}.tamus-key"))
    with ThreadPoolExecutor(max_workers=7) as pool, serve(binary, work, repo) as address:
        # Fail before waiting on a barrier if a different client cannot use
        # the generated key, find the sample or speak to this version.
        for user in authors:
            verify(user, address, 1)
        publish_batch(address, "interrupted", {authors[0]: project(original, 2, static)})
        for index in range(rounds):
            if index and index % 20 == 0:
                static = random.Random(705 + index).randbytes(1024 * kib)
            values = {user: project(original, index * 3 + n + 3, static)
                      for n, user in enumerate(authors)}
            publish_batch(address, "race", values)
        publish_batch(address, "lost", {authors[2]: project(original, rounds * 3 + 3, static)})

    read(cli("server", "verify", repo))
    with serve(binary, work, repo) as address:
        history = []
        while True:
            args = ("--before", history[-1]["number"]) if history else ()
            page = json.loads(read(team(observer, address, "log", *args)))
            if not page:
                break
            history.extend(page)
            check(len(history) <= len(journal), "Лишняя версия")
        check([v["sha256"] for v in history] == journal[::-1], "Не совпал журнал при открытии")
        for number in range(1, len(journal) + 1):
            check(verify(observer, address, number) == history[-number], "Запрос по номеру не совпал")
        checkpoints = sorted({1, (len(journal) + 1) // 2, len(journal)})
        for user in authors:
            for number in checkpoints:
                check(verify(user, address, number) == history[-number],
                      "У редактора другая запись после перезапуска")
    print(json.dumps({"writers_verified": len(authors), "checkpoints": checkpoints,
                      "rounds": rounds, "wins": wins, "conflicts": 2 * rounds,
                      "interrupted": 1, "lost_ack": 1, "verified_after_restart": len(journal),
                      "attachment_kib": kib, "repository_bytes": footprint(repo)[1]},
                     ensure_ascii=False, indent=2))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description="Сверить одновременную публикацию в трёх клиентах")
    parser.add_argument("binary", type=Path, help="tamus или tamus-cli.exe")
    parser.add_argument("--writers", type=Path, nargs=3, metavar=("ANNA", "BORIS", "VERA"),
                        help="Отдельные пути к клиентам трёх редакторов в порядке Анна, Борис, Вера")
    parser.add_argument("--rounds", type=int, default=105)
    parser.add_argument("--kib", type=int, default=128)
    args = parser.parse_args()
    if not 1 <= args.rounds <= 500 or not 64 <= args.kib <= 1024:
        parser.error("Допустимо 1–500 раундов с вложениями по 64–1024 КиБ")
    with tempfile.TemporaryDirectory() as tmp:
        writers = [w.resolve(strict=True) for w in args.writers] if args.writers else None
        exercise(args.binary.resolve(strict=True), Path(tmp), args.rounds, args.kib, writers)
