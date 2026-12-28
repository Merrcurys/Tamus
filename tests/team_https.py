"""Smoke-test Tamus behind a local HTTPS proxy using a disposable test CA.

Needs Python 3 and OpenSSL. Does not install certificates, write to the system
trust store, contact external hosts or print client keys.
"""
import json
import ssl
import subprocess
import sys
import tempfile
import threading
from http.client import HTTPConnection
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from urllib.parse import urlparse


def run_test(binary: Path, folder: Path) -> None:
    def command(*args, expect_failure=False):
        result = subprocess.run(
            args, cwd=folder, text=True, capture_output=True, timeout=30
        )
        if expect_failure:
            assert result.returncode != 0, "Connection should have failed"
        elif result.returncode:
            raise RuntimeError(result.stderr[:600])
        return result.stdout.strip()

    def cli(*args):
        return command(str(binary), *args)

    def authority(name):
        command(
            "openssl", "req", "-new", "-x509", "-nodes", "-newkey", "rsa:2048",
            "-days", "1", "-subj", f"/CN={name}", "-keyout", f"{name}.key",
            "-out", f"{name}.pem", "-addext", "basicConstraints=critical,CA:TRUE",
        )

    authority("Internal")
    authority("Other")
    command(
        "openssl", "req", "-new", "-newkey", "rsa:2048", "-nodes",
        "-subj", "/CN=localhost", "-keyout", "server.key", "-out", "request.csr",
    )
    (folder / "extensions").write_text(
        "basicConstraints=critical,CA:FALSE\nsubjectAltName=DNS:localhost\n"
        "extendedKeyUsage=serverAuth\n",
        encoding="ascii",
    )
    command(
        "openssl", "x509", "-req", "-in", "request.csr", "-days", "1",
        "-CA", "Internal.pem", "-CAkey", "Internal.key", "-CAcreateserial",
        "-extfile", "extensions", "-out", "server.pem",
    )
    repo = "team.tamus-server"
    key = "test.tamus-key"
    cli("demo", "template.rsf")
    for value, name in [(3, "base.rsf"), (8, "edited.rsf")]:
        (folder / "items.tsv").write_text(f"Название\tЧасы\nМонтаж\t{value}\n", encoding="utf-8")
        cli("import", "items.tsv", name, "--project", "template.rsf", "--name", "Этапы")
    cli("organize", "folder", "edited.rsf", "local.rsf", "--name", "Отдел")
    cli("server", "init", repo, "base.rsf", "--name", "Команда", "--compact")
    cli("server", "grant", repo, "--name", "Лидия", "--role", "editor", "--key", key)
    second_key = "second.tamus-key"
    cli("server", "grant", repo, "--name", "Денис", "--role", "editor", "--key", second_key)
    backend = subprocess.Popen(
        [str(binary), "server", "serve", repo, "--listen", "127.0.0.1:0"],
        cwd=folder, stdout=subprocess.PIPE, text=True,
    )
    try:
        addr = urlparse(backend.stdout.readline().strip().split()[-1])
        assert addr.hostname == "127.0.0.1" and addr.port
        paths = []
        offers = []

        class Proxy(BaseHTTPRequestHandler):
            protocol_version = "HTTP/1.1"

            def handle_expect_100(self):
                offers.append(self.path)
                return super().handle_expect_100()

            def log_message(self, *_):
                pass

            def forward(self):
                assert self.path.startswith("/design/v1/")
                assert "?" not in self.path
                paths.append(self.path)
                request = HTTPConnection("127.0.0.1", addr.port, timeout=15)
                try:
                    data = self.rfile.read(int(self.headers.get("content-length", 0)))
                    headers = {n: v for n, v in self.headers.items()
                               if n.lower() not in ("connection", "host", "expect")}
                    request.request(self.command, self.path[len("/design"):], data, headers)
                    response = request.getresponse()
                    data = response.read()
                    self.send_response(response.status)
                    self.send_header("Content-Type", response.getheader("Content-Type"))
                    self.send_header("Content-Length", str(len(data)))
                    self.send_header("Connection", "close")
                    self.end_headers()
                    self.wfile.write(data)
                finally:
                    request.close()

            do_GET = do_PUT = forward

        tls = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
        tls.load_cert_chain(folder / "server.pem", folder / "server.key")
        with ThreadingHTTPServer(("127.0.0.1", 0), Proxy) as proxy:
            proxy.socket = tls.wrap_socket(proxy.socket, server_side=True)
            server = threading.Thread(target=proxy.serve_forever, daemon=True)
            server.start()
            try:
                url = f"https://localhost:{proxy.server_port}/design"
                team = [str(binary), "team", "--key", key, "--json", "--server"]
                for address, certs in [
                    (url, []),
                    (url, ["--ca", "Other.pem"]),
                    (url.replace("localhost", "127.0.0.1"), ["--ca", "Internal.pem"]),
                    (url, ["--ca", "server.key"]),
                ]:
                    command(*team, address, *certs, "status", expect_failure=True)
                assert not paths, "An unsuccessful TLS check must stop before HTTP"
                team.extend([url, "--ca", "Internal.pem"])
                second = [str(binary), "team", "--key", second_key, "--json",
                          "--server", url, "--ca", "Internal.pem"]
                other = json.loads(command(*second, "status"))
                assert other["member"]["name"] == "Денис"
                assert other["head"]["number"] == 1
                info = json.loads(command(*team, "status"))
                assert info["member"]["name"] == "Лидия"
                assert info["head"]["number"] == 1
                root = cli("server", "models", repo).split()[0].lstrip("#")
                cli("server", "group", repo, "--name", "Диаграммы", "--model", root)
                assert "Диаграммы" in cli("server", "groups", repo)
                cli("server", "assign", repo, "1", "--group", "1")
                info = json.loads(command(*team, "status"))
                assert info["groups"][0]["models"][0]["root"] == int(root)
                # Organizing the project tree is outside a model's scope.
                command(*team, "publish", "local.rsf", "--base", "1", "-m", "Новый отдел",
                        expect_failure=True)
                assert json.loads(command(*team, "status"))["head"]["number"] == 1
                # A catalog-only group can publish revised hours without
                # permission to reorganize models or change the schema.
                catalog = next(line.split()[0].lstrip("#") for line in
                               cli("server", "catalogs", repo).splitlines() if "Этапы" in line)
                cli("server", "group", repo, "--name", "Учёт", "--id", "1", "--catalog", catalog)
                info = json.loads(command(*team, "status"))
                assert info["groups"][0]["catalogs"] == [int(catalog)]
                assert not info["groups"][0]["models"]
                command(*team, "publish", "edited.rsf", "--base", "1", "-m", "Часы")
                # The other participant receives the table update. His old
                # base must not be able to replace it, regardless of role.
                command(*second, "publish", "local.rsf", "--base", "1",
                        "-m", "Устаревшая версия", expect_failure=True)
                command(*second, "download", "catalog.rsf")
                assert (folder / "catalog.rsf").read_bytes() == (folder / "edited.rsf").read_bytes()
                command(*team, "publish", "local.rsf", "--base", "2", "-m", "Новый отдел",
                        expect_failure=True)
                assert json.loads(command(*team, "status"))["head"]["number"] == 2
                cli("server", "assign", repo, "1", "--all-models")
                command(*second, "publish", "local.rsf", "--base", "2", "-m", "Новый отдел")
                command(*team, "download", "copy.rsf")
                assert (folder / "copy.rsf").read_bytes() == (folder / "local.rsf").read_bytes()
                assert json.loads(command(*team, "log"))[0]["number"] == 3
                # A participant replaces only their own key. The server
                # requires no permission to edit models for this operation.
                old = team.copy()
                replacement = "updated.tamus-key"
                unchanged = json.loads(command(*team, "status"))
                assert json.loads(command(*team, "change-key", replacement)) == unchanged
                command(*old, "status", expect_failure=True)
                team[team.index("--key") + 1] = replacement
                assert json.loads(command(*team, "status")) == unchanged
                assert json.loads(command(*second, "status"))["head"]["number"] == 3
                command(*team, "change-key", replacement, expect_failure=True)
                assert json.loads(command(*team, "status")) == unchanged
                assert paths.count("/design/v1/key") == 1
                cli("server", "backup", repo, "backup.tamus-server")
                cli("server", "verify", "backup.tamus-server")
                assert len(list((folder / repo / "revisions").glob("*.tmd"))) == 2
                cli("server", "backup", repo, "standalone", "--full")
                cli("server", "verify", "standalone")
                snapshots = folder / "standalone" / "revisions"
                assert {p.read_bytes() for p in snapshots.glob("*.rsf")} == {
                    (folder / name).read_bytes() for name in ("local.rsf", "edited.rsf", "base.rsf")
                }
                cli("server", "backup", "standalone", "compact", "--compact")
                cli("server", "verify", "compact")
                assert len(list((folder / "compact" / "revisions").glob("*.tmd"))) == 2
                # The reverse proxy must preserve the branch-qualified path.
                child = json.loads(command(*second, "fork", "--base", "3", "-m", "Новый вариант"))
                assert (child["id"], child["origin"], child["head"]) == (1, 3, 1)
                other_branch = [*second, "--branch", "1"]
                comment = json.loads(command(*other_branch, "comment", "--generation", "1",
                                             "-m", "Без отдела"))
                assert comment["generation"] == 2
                command(*team, "--branch", "1", "comment", "--generation", "1",
                        "-m", "Устаревший текст", expect_failure=True)
                assert json.loads(command(*team, "branches"))[1] == comment
                command(*other_branch, "publish", "edited.rsf", "--base", "1", "-m", "Вариант")
                assert json.loads(command(*other_branch, "status"))["head"]["number"] == 2
                assert json.loads(command(*team, "status")) == unchanged
                command(*team, "--branch", "1", "download", "variant.rsf")
                assert (folder / "variant.rsf").read_bytes() == (folder / "edited.rsf").read_bytes()
                assert json.loads(command(*team, "log"))[0]["number"] == 3
                assert "/design/v1/branches/1/rsf" in paths and "/design/v1/branches" in paths
                # The proxy answered 100 locally. A buffered request to the
                # backend carries the bytes without a second expectation.
                assert "/design/v1/rsf" in offers and "/design/v1/branches/1/rsf" in offers
                assert all(p.endswith("/rsf") for p in offers)
                cli("server", "backup", repo, "variants", "--full")
                cli("server", "verify", "variants")
                cli("server", "revoke", repo, "1")
                command(*team, "status", expect_failure=True)
                assert json.loads(command(*second, "status"))["head"]["number"] == 3
                print("HTTPS two clients, branches, key change, stale publication, model and catalog groups, download, compact and full backup, host, trust and revocation checks passed")
            finally:
                proxy.shutdown()
                server.join(timeout=5)
    finally:
        backend.terminate()
        backend.wait(timeout=10)


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as temp_dir:
        run_test(Path(sys.argv[1]).resolve(), Path(temp_dir))
