#!/usr/bin/env python3
"""Check Tamus at two native Wayland scales without touching the current session.

Run /usr/bin/python3 -B checks/wayland_session.py path/to/tamus. Tested on
Debian 13 with Weston 14 (headless, kiosk), Mesa, python3-gi, dbus and
at-spi2-core. Requires the Wayland debug protocol and software buffers.
"""
import argparse
from contextlib import contextmanager
import os
from pathlib import Path
import re
import signal
import subprocess
import sys
import tempfile
import time


@contextmanager
def process(args, **kwargs):
    with subprocess.Popen(args, start_new_session=True, **kwargs) as child:
        try:
            yield child
        finally:
            if child.poll() is None:
                try:
                    os.killpg(child.pid, signal.SIGTERM)
                except ProcessLookupError:
                    pass
                try:
                    child.wait(5)
                except subprocess.TimeoutExpired:
                    os.killpg(child.pid, signal.SIGKILL)


def verify(trace, scale):
    def require(pattern, reason):
        if not re.search(pattern, trace):
            raise RuntimeError(reason)

    # libwayland uses either @ or # to separate interface name and object id.
    require(rf"wl_output[@#]\d+\.scale\({scale}\)", "Масштаб виртуального экрана отличается")
    require(r'xdg_toplevel[@#]\d+\.set_title\("Tamus', "Не обнаружено окно Tamus")
    require(r"xdg_toplevel[@#]\d+\.configure\(1600, 1080,", "Не получен логический размер окна")
    width, height = 1600 * scale, 1080 * scale
    # Match the actual buffer attached to a surface, not merely a scale
    # advertised by its output. Clients can recycle the same object id.
    sizes, factors = {}, {}
    pool = re.compile(r"wl_shm_pool[@#]\d+\.create_buffer\(new id (wl_buffer[@#]\d+), \d+, (\d+), (\d+),")
    zoom = re.compile(r"(wl_surface[@#]\d+)\.set_buffer_scale\((\d+)\)")
    attach = re.compile(r"(wl_surface[@#]\d+)\.attach\((wl_buffer[@#]\d+),")
    for line in trace.splitlines():
        if match := pool.search(line):
            sizes[match[1]] = (int(match[2]), int(match[3]))
        elif match := zoom.search(line):
            factors[match[1]] = int(match[2])
        elif match := attach.search(line):
            if factors.get(match[1], 1) == scale and sizes.get(match[2]) == (width, height):
                print(f"Wayland · {100 * scale}% · окно 1600 × 1080 · буфер {width} × {height}", flush=True)
                return
    raise RuntimeError(f"Нет переданного буфера {width} × {height} на нужной поверхности")


def check(binary, work, scale):
    env = {k: v for k, v in os.environ.items() if not k.startswith(
        ("TAMUS_", "DBUS_", "WAYLAND_", "AT_SPI_", "XDG_", "DISPLAY", "XAUTHORITY", "PYTHONOPTIMIZE"))}
    env.update(HOME=str(work), XDG_DATA_HOME=str(work / "data"), XDG_CONFIG_HOME=str(work / "config"),
               XDG_RUNTIME_DIR=str(work), XDG_SESSION_TYPE="wayland", WAYLAND_DISPLAY="wayland-tamus",
               LIBGL_ALWAYS_SOFTWARE="1", LP_NUM_THREADS="2")
    weston = [
        "weston", "--no-config", "--socket=wayland-tamus", "--backend=headless",
        "--shell=kiosk-shell.so", "--width=1600", "--height=1080", f"--scale={scale}", "--renderer=pixman",
    ]
    command = [
        "dbus-run-session", "--", sys.executable, "-IBu", "-c",
        "import sys; sys.path.insert(0,sys.argv[1]); "
        "from desktop_access import run_session; run_session(sys.argv[2])",
        str(Path(__file__).resolve().parent), binary,
    ]
    log = work / "wayland.log"
    with process(weston, env=env, cwd=work) as server:
        deadline = time.monotonic() + 12
        while not (work / env["WAYLAND_DISPLAY"]).is_socket():
            if server.poll() is not None or time.monotonic() > deadline:
                raise RuntimeError("Не удалось запустить изолированный экран Weston")
            time.sleep(.05)
        with log.open("wb") as stream, process(
            command, env={**env, "WAYLAND_DEBUG": "client"}, cwd=work, stderr=stream
        ) as client:
            code = client.wait(240)
        trace = log.read_text(encoding="utf-8", errors="replace")
        if code:
            print("\n".join(trace.splitlines()[-25:]), file=sys.stderr)
            raise subprocess.CalledProcessError(code, command)
        verify(trace, scale)


def main():
    parser = argparse.ArgumentParser(description="Сверить редактор на двух виртуальных экранах Wayland")
    parser.add_argument("binary", type=Path, help="Путь к исполняемому файлу Tamus")
    binary = parser.parse_args().binary.resolve(strict=True)
    for scale in (1, 2):
        with tempfile.TemporaryDirectory(prefix="tamus-wl-") as work:
            check(binary, Path(work), scale)


if __name__ == "__main__":
    main()
