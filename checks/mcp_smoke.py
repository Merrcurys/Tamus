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

TOOLS = {"preview_diagram": None, "propose_diagram": ".json", "create_diagram": ".tamus"}
EDITING = {
    "inspect_diagram", "update_sheet", "update_block", "update_arrow",
    "connect_blocks", "decompose_block", "add_block", "propose_changes",
    "save_project", "reset_session",
}


def require(condition, message):
    if not condition:
        raise AssertionError(message)


async def call(session, tool, **args):
    result = await session.call_tool(tool, args)
    require(not result.isError, f"{tool} · {result.content}")
    return result.structuredContent


async def edit(binary, root, source, out):
    original = source.read_bytes()
    server = StdioServerParameters(
        command=str(binary),
        args=["mcp", "--project", str(source), "--output-dir", str(out)], cwd=root,
    )
    async with stdio_client(server) as (reader, writer):
        async with ClientSession(reader, writer, read_timeout_seconds=timedelta(seconds=30)) as session:
            await session.initialize()
            sheet = (await call(session, "inspect_diagram"))["sheet"]
            page = sheet["page"]
            block = sheet["objects"][0]["block"]
            arrow = sheet["objects"][1]["arrow"]
            await call(session, "update_sheet", page=page, size="A3", author="Иван Петров",
                       status="recommended", readers=[{"name": "А. Иванов", "date": "16.03.2026"}])
            await call(session, "update_block", page=page, block=block, width=190, height=101,
                       fill="#A2D1EE", font={"name": "Arial", "size": 20, "bold": True})
            await call(session, "update_arrow", page=page, arrow=arrow, color="#112233",
                       width=2.5, line="dashed", font={"name": "Arial", "size": 14, "italic": True})
            child = (await call(session, "decompose_block", page=page, block=block,
                                names=["Получить заявку", "Проверить данные", "Выдать решение"],
                                transitions=["Заявка", "Проверенная заявка"]))["sheet"]
            require(child["page"] == block and len(child["objects"]) == 9, f"Декомпозиция · {child}")
            journal = await call(session, "propose_changes")
            require(journal["changes"] == 4 and (out / journal["file"]).is_file(), "Нет черновика")
            for ext in ("tamus", "rsf"):
                saved = await call(session, "save_project", **({} if ext == "tamus" else {"format": ext}))
                copy = out / saved["file"]
                require(copy.is_file() and copy.suffix == "." + ext, "Не записана копия")
                entries = json.loads(subprocess.check_output(
                    [binary, "find", "--json", copy, "Выдать решение"], cwd=root, timeout=30
                ))
                require(any(e["kind"] == "block" for e in entries), f"Потерян дочерний лист · {copy}")
            inspected = (await call(session, "inspect_diagram", page=page))["sheet"]
            b, a = inspected["objects"][:2]
            require(inspected["readers"][0]["name"] == "А. Иванов"
                    and inspected["status"] == "recommended" and inspected["size"] == "A3"
                    and inspected["author"] == "Иван Петров" and b["fill"] == "#A2D1EE"
                    and b["width"] == 190 and b["height"] == 101 and b["font"]["bold"]
                    and a["color"] == "#112233" and a["font"]["italic"] and a["width"] == 2.5,
                    "Потеряны свойства объектов")
            await call(session, "reset_session")
            require((await call(session, "inspect_diagram"))["sheet"] == sheet, "Сброс изменил проект")
    require(original == source.read_bytes(), "Исходный файл изменился")
    print("MCP · рамка, стили, декомпозиция, черновик, копии Tamus и RSF проверены")


async def chat(binary, root):
    channel = root / "Специальный канал чата"
    channel.mkdir()
    request_id = "af" * 16
    request = {"id": request_id, "message": "Создай диаграмму", "page": None, "attached": False}
    (channel / "request.json").write_text(json.dumps(request), encoding="utf-8")
    server = StdioServerParameters(command=str(binary), args=["mcp", "--channel", str(channel)], cwd=root)
    async with stdio_client(server) as (reader, writer):
        async with ClientSession(reader, writer, read_timeout_seconds=timedelta(seconds=30)) as session:
            await session.initialize()
            names = {tool.name for tool in (await session.list_tools()).tools}
            require({"get_chat_request", "reply_chat"} <= names and "save_project" not in names,
                    "Неправильные разрешения чата")
            req = await call(session, "get_chat_request")
            require(req["message"] == request["message"], "Пропало сообщение")
            await call(session, "create_diagram", **IDEF0)
            await call(session, "reply_chat", request_id=req["request_id"], message="Готово")
            reply = json.loads((channel / f"reply-{request_id}.json").read_bytes())
            require(reply["changes"]["commands"][0]["arguments"] == IDEF0, "Не получена схема")
    print("MCP · сообщение и ответ с редактируемым черновиком получены")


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
            require(names == TOOLS.keys() | EDITING, f"Неожиданный список инструментов · {names}")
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
                report = await call(session, "create_diagram", **plan, format="rsf")
                path = out / report["file"]
                require(path.parent == out and path.suffix == ".rsf" and path.is_file()
                        and not path.is_symlink() and path not in files, f"Неверный файл RSF · {path}")
                files.add(path)
                projects[path] = (plan, report)
                require(set(out.iterdir()) == files, "При создании RSF изменился набор файлов")

    for path, (plan, report) in projects.items():
        data = subprocess.check_output([binary, "check", "--json", path], cwd=root, timeout=30)
        issues = json.loads(data)
        require(issues == report["issues"], f"{report['notation']} · после открытия Tamus · {issues}")
        # A blank search returns every object. A clean but empty model must not pass.
        entries = json.loads(subprocess.check_output(
            [binary, "find", "--json", path, ""], cwd=root, timeout=30
        ))
        for kind, key in (("block", "blocks"), ("arrow", "flows")):
            names = sorted(e["title"] for e in entries if e["kind"] == kind)
            require(names == sorted(obj["name"] for obj in plan[key]), f"{kind} · {names}")
        print(f"{report['notation'].upper()} · план и имена в Tamus совпали · замечаний {len(issues)}")

    await edit(binary, root, next(iter(projects)), out)
    await chat(binary, root)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description="Проверить MCP и открытие созданных проектов Tamus")
    parser.add_argument("binary", type=Path, help="Путь к исполняемому файлу tamus")
    args = parser.parse_args()
    with tempfile.TemporaryDirectory(prefix="tamus-mcp-") as temp:
        asyncio.run(smoke(args.binary.resolve(strict=True), Path(temp).resolve()))
