"""Optional offline MCP integration test with the official Python SDK.

    python -m pip install mcp==1.29.0
    python -B checks/mcp_smoke.py target/debug/tamus

Only a local stdio process is started. Drafts and projects live in a
temporary directory, never in the editor's inbox.
"""
import argparse
import asyncio
import json
import subprocess
import tempfile
from datetime import timedelta
from importlib.metadata import version
from pathlib import Path

from mcp import ClientSession, StdioServerParameters
from mcp.client.stdio import stdio_client


IDEF0 = {
    "notation": "idef0",
    "title": "Проверить заявку",
    "blocks": [{"id": "p", "kind": "process", "name": "Проверить заявку"}],
    "flows": [
        {"from": "@input", "to": "p", "name": "Заявка"},
        {"from": "@control", "to": "p", "name": "Регламент"},
        {"from": "@mechanism", "to": "p", "name": "Специалист"},
        {"from": "p", "to": "@output", "name": "Решение"},
    ],
}

DFD = {
    "notation": "dfd",
    "title": "Заявки",
    "blocks": [
        {"id": "client", "kind": "external", "name": "Клиент"},
        {"id": "p", "kind": "process", "name": "Принять заявку"},
        {"id": "db", "kind": "store", "name": "Реестр заявок"},
    ],
    "flows": [
        {"from": "client", "to": "p", "name": "Заявка"},
        {"from": "p", "to": "db", "name": "Запись реестра"},
    ],
}

TOOLS = {"preview_diagram": None, "propose_diagram": ".json", "create_diagram": ".rsf"}


def require(condition, message):
    if not condition:
        raise AssertionError(message)


async def smoke(binary, root):
    out = root / "Проекты MCP"
    out.mkdir()
    server = StdioServerParameters(
        command=str(binary), args=["mcp", "--output-dir", str(out)], cwd=root
    )
    files = set()
    projects = {}
    async with stdio_client(server) as (reader, writer):
        async with ClientSession(reader, writer, read_timeout_seconds=timedelta(seconds=30)) as session:
            init = await session.initialize()
            require(init.serverInfo.name == "tamus" and init.capabilities.tools is not None,
                    f"Сервер не объявил инструменты Tamus · {init}")
            names = {tool.name for tool in (await session.list_tools()).tools}
            require(names == TOOLS.keys(), f"Неожиданный список инструментов · {names}")
            print(f"SDK {version('mcp')} · MCP {init.protocolVersion} · {', '.join(sorted(names))}")

            # An incomplete process must be rejected without closing the session.
            invalid = await session.call_tool("create_diagram", {**IDEF0, "flows": []})
            require(invalid.isError and not any(out.iterdir()), "Сохранена схема с ошибками")
            for plan in (IDEF0, DFD):
                for name, suffix in TOOLS.items():
                    result = await session.call_tool(name, plan)
                    require(not result.isError, f"{name} · {result.content}")
                    report = result.structuredContent
                    require(report and json.loads(result.content[0].text) == report,
                            f"{name} · разные ответы в content и structuredContent")
                    require(report["title"] == plan["title"] and report["notation"] == plan["notation"]
                            and report["errors"] == 0 and len(report["pages"]) == 1,
                            f"{name} · {report}")
                    page = report["pages"][0]
                    require(all(page[k] == len(plan[k]) for k in ("blocks", "flows")),
                            f"{name} · неверное число объектов · {page}")
                    if suffix:
                        path = out / report["file"]
                        require(path.parent == out and path.suffix == suffix and path.is_file()
                                and not path.is_symlink() and path not in files, f"{name} · {path}")
                        files.add(path)
                        if suffix == ".json":
                            require(json.loads(path.read_bytes()) == plan, f"Изменился план · {path}")
                        else:
                            projects[path] = (plan, report)
                    else:
                        require("file" not in report, "Предпросмотр вернул имя файла")
                    require(set(out.iterdir()) == files, f"{name} · неверный набор файлов")

    for path, (plan, report) in projects.items():
        data = subprocess.check_output([binary, "check", "--json", path], cwd=root, timeout=30)
        issues = json.loads(data)
        require(issues == report["issues"], f"{report['notation']} · после открытия RSF · {issues}")
        # A blank search returns every object. A clean but empty model must not pass.
        entries = json.loads(subprocess.check_output(
            [binary, "find", "--json", path, ""], cwd=root, timeout=30
        ))
        for kind, key in (("block", "blocks"), ("arrow", "flows")):
            names = sorted(e["title"] for e in entries if e["kind"] == kind)
            require(names == sorted(obj["name"] for obj in plan[key]), f"{kind} · {names}")
        print(f"{report['notation'].upper()} · план и имена в RSF совпали · замечаний {len(issues)}")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description="Проверить MCP и открытие созданных проектов Tamus")
    parser.add_argument("binary", type=Path, help="Путь к исполняемому файлу tamus")
    args = parser.parse_args()
    with tempfile.TemporaryDirectory(prefix="tamus-mcp-") as temp:
        asyncio.run(smoke(args.binary.resolve(strict=True), Path(temp).resolve()))
