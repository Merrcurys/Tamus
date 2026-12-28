#!/usr/bin/env python3
"""Check 'tamus print' plus a real lp client and a stopped, temporary CUPS 2.4 queue.

Linux only. Pass the root of unpacked cups-daemon, cups-client and cups-common
packages, never a server address or an existing queue. Use --window on Debian or Ubuntu
with bubblewrap, Xvfb, xauth, AT-SPI, D-Bus and python3-gi to compare a
second job from the print dialog and verify its response to a rejection.
"""
import argparse
import grp
import os
from pathlib import Path
import pwd
import re
import subprocess
import tempfile
import time


def attributes(path):
    # The job file is a binary IPP message. Only single-value attributes
    # used by this test are needed. Skip group delimiters and extra values.
    data = path.read_bytes()
    pos = 8
    values = {}

    def field():
        nonlocal pos
        size = int.from_bytes(data[pos:pos + 2], "big")
        pos += 2
        value = data[pos:pos + size]
        assert len(value) == size
        pos += size
        return value

    while pos < len(data):
        tag = data[pos]
        pos += 1
        if tag == 3:
            return values
        if tag >= 16:
            name, value = field().decode("ascii"), field()
            if name:
                values[name] = int.from_bytes(value, "big") if tag in (33, 35) else value
    raise ValueError("Нет конца атрибутов IPP")


def window_test(binary, root, work, reject, x_tools):
    # No host devices, network or /run/cups. Use a private display and bus.
    # Provide an optional unpacked Xvfb tree when Xvfb is not installed.
    import sysconfig

    xbind = []
    if x_tools:
        xbind = ["--ro-bind", x_tools.resolve(strict=True), "/x"]
    args = [
        "bwrap", "--unshare-all", "--die-with-parent", "--new-session",
        "--ro-bind", "/usr", "/usr", "--ro-bind", "/etc", "/etc",
        "--symlink", "usr/bin", "/bin", "--symlink", "usr/lib", "/lib",
        "--symlink", "usr/lib64", "/lib64", "--symlink", "usr/sbin", "/sbin",
        "--dev", "/dev", "--proc", "/proc", "--tmpfs", "/tmp", "--tmpfs", "/run",
        "--dir", "/home/tamus", "--dir", "/run/user", "--dir", "/var/tmp",
        "--ro-bind", root / "usr/bin", "/usr/local/bin",
        "--ro-bind", binary, "/opt/tamus",
        "--ro-bind", work / "socket", "/job/socket",
        "--ro-bind", work / "sample.rsf", "/job/sample.rsf",
        "--ro-bind", Path(__file__).with_name("desktop_access.py").resolve(), "/opt/desktop_access.py",
        *xbind, "--chdir", "/home/tamus", "--clearenv",
        "--setenv", "HOME", "/home/tamus", "--setenv", "XDG_RUNTIME_DIR", "/run/user",
        "--setenv", "XDG_SESSION_TYPE", "x11", "--setenv", "LIBGL_ALWAYS_SOFTWARE", "1",
        "--setenv", "PATH", "/x/bin:/usr/local/bin:/usr/bin",
        "--setenv", "LD_LIBRARY_PATH", "/x/lib/" + sysconfig.get_config_var("MULTIARCH"),
        "--setenv", "CUPS_SERVER", "/job/socket",
        "--setenv", "LPDEST", "TamusHeld", "--setenv", "PRINTER", "TamusHeld",
        "--setenv", "LC_ALL", "C.UTF-8",
        "xvfb-run", "-a", "-s", "-screen 0 1600x1080x24 -nolisten tcp",
        "dbus-run-session", "--", "/usr/bin/python3", "-B", "-c",
        "import sys; sys.path.insert(0,'/opt');from desktop_access import run_session; "
        "run_session('/opt/tamus', spool=sys.argv[1])",
        "reject" if reject else "accept"
    ]
    subprocess.run(args, check=True, timeout=90)


def check(binary, root, work, window, x_tools):
    sock = work / "socket"
    queue = "TamusHeld"
    for folder in ("run", "config", "cache", "tmp", "spool", "logs", "home"):
        (work / folder).mkdir()
    etc = work / "config"
    files, conf = etc / "cups-files.conf", etc / "cupsd.conf"
    user = pwd.getpwuid(os.getuid()).pw_name
    group = grp.getgrgid(os.getgid()).gr_name
    assert not any(c.isspace() for c in f"{work}{root}{user}{group}"), "Путь не должен содержать пробелы"
    files.write_text(f"""ServerRoot {etc}
ServerBin {root}/usr/lib/cups
DataDir {root}/usr/share/cups
DocumentRoot {work}/home
SystemGroup root
User {user}
Group {group}
LogFileGroup {group}
StateDir {work}/run
RequestRoot {work}/spool
CacheDir {work}/cache
TempDir {work}/tmp
AccessLog {work}/logs/access
ErrorLog {work}/logs/error
PageLog {work}/logs/pages
FileDevice Yes
""")
    conf.write_text(f"""Listen {sock}
ServerName localhost
Browsing Off
WebInterface No
PreserveJobFiles Yes
DefaultPolicy default
<Location />
  Order allow,deny
  Allow from localhost
</Location>
<Policy default>
  <Limit All>
    Order allow,deny
    Allow from localhost
  </Limit>
</Policy>
""")
    (etc / "printers.conf").write_text(f"""<Printer {queue}>
PrinterId 1
Info Tamus isolated print check
DeviceURI file:/dev/null
State Stopped
Accepting Yes
Shared No
</Printer>
""")
    env = dict(os.environ, HOME=str(work / "home"), TMPDIR=str(work / "tmp"),
               CUPS_SERVER=str(sock), CUPS_SERVERROOT=str(etc), CUPS_DATADIR=str(root / "usr/share/cups"),
               CUPS_STATEDIR=str(work / "run"), CUPS_CACHEDIR=str(work / "cache"),
               LPDEST=queue, PRINTER=queue, LC_ALL="C")

    def run(*args, data=None, fail=False):
        result = subprocess.run(args, input=data, env=env, cwd=work, capture_output=True, timeout=30)
        if bool(result.returncode) != fail:
            raise RuntimeError(f"{Path(args[0]).name} · {result.returncode} · {result.stderr[:300]}")
        return result.stdout.strip()

    def client(name, *args, **kw):
        assert sock.is_socket() and server.poll() is None
        command = root / "usr" / ("sbin" if name == "cupsreject" else "bin") / name
        return run(command, "-h", str(sock), *args, **kw)

    run(binary, "demo", "sample.rsf", "--example", "order")
    run(binary, "print", "sample.rsf", "print.pdf", "--paper", "a3",
        "--left", "21", "--right", "10", "--top", "17", "--bottom", "12")
    data = (work / "print.pdf").read_bytes()
    assert data.startswith(b"%PDF-")
    for page in ("1", "2"):
        info = run("pdfinfo", "-f", page, "-l", page, "print.pdf")
        assert re.search(rb"Pages:\s+2\b", info) and b"1190.55 x 841.89 pts (A3)" in info
    args = [root / "usr/sbin/cupsd", "-c", conf, "-s", files]
    run(*args, "-t")
    with subprocess.Popen([*args, "-f"], env=env, cwd=work) as server:
        try:
            for _ in range(120):
                if sock.is_socket() or server.poll() is not None:
                    break
                time.sleep(.025)
            assert b"disabled" in client("lpstat", "-p", queue)
            assert client("lpstat", "-e") == queue.encode()
            job = ("-n", "3", "-t", "Tamus", "-d", queue, "-o", "media=A3")
            assert b"TamusHeld-1" in client("lp", *job, data=data)
            assert b"TamusHeld-1" in client("lpstat", "-o", queue)
            assert (work / "spool/d00001-001").read_bytes() == data
            if window:
                window_test(binary, root, work, False, x_tools)
                assert b"TamusHeld-2" in client("lpstat", "-o", queue)
                assert (work / "spool/d00002-001").read_bytes() == data
            client("cupsreject", queue)
            if window:
                window_test(binary, root, work, True, x_tools)
            client("lp", *job, data=data, fail=True)
            assert len(list((work / "spool").glob("d*"))) == 1 + int(window)
        finally:
            server.terminate()
            server.wait(timeout=15)
    for job_id in range(1, 2 + int(window)):
        record = attributes(work / f"spool/c{job_id:05}")
        assert record["job-state"] == 3 and record["copies"] == 3
        assert record["job-name"] == b"Tamus" and record["media"] == b"A3"
        assert record["document-format"] == b"application/pdf"
    print(f"Две страницы A3 · {len(data)} байт · три копии · PDF совпал · отказ очереди подтверждён")


if __name__ == "__main__":
    if not __debug__ or os.getuid() == 0:
        raise SystemExit("Запустите от обычного пользователя без -O и PYTHONOPTIMIZE")
    parser = argparse.ArgumentParser(description="Сверить PDF с остановленной локальной очередью")
    parser.add_argument("binary", type=Path, help="Путь к tamus")
    parser.add_argument("root", type=Path, help="Каталог с распакованными пакетами CUPS")
    parser.add_argument("--window", action="store_true", help="Проверить также диалог печати Tamus")
    parser.add_argument("--x-tools", type=Path, help="Дерево usr с Xvfb, если он не установлен")
    options = parser.parse_args()
    if options.x_tools and not options.window:
        parser.error("Параметр --x-tools используется только вместе с --window")
    with tempfile.TemporaryDirectory(prefix="tamus-cups-", dir="/tmp") as work:
        check(options.binary.resolve(strict=True), options.root.resolve(strict=True), Path(work),
              options.window, options.x_tools)
