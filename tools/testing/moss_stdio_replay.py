"""Exercise simultaneous stdio readers through one isolated native CLI gateway.

Run with the repository Python and a built CLI. Each mock speaks the existing
cinema protocol, but receives its own journal and independent process lifetime.
"""
from argparse import ArgumentParser
import asyncio
import json
from pathlib import Path
import sys
from tempfile import TemporaryDirectory

from moss_lifecycle_replay import LocalIdentity, compact
from moss_space_replay import Peer


async def check(cli, root, count):
    profile = LocalIdentity(cli, root / "client")
    fixture = Path(__file__).resolve().with_name("moss_cinema_fixture.py")
    ids = [f"qa-cinema-{n:02}" for n in range(count)]
    journals = {key: root / (key + ".log") for key in ids}
    servers = {
        key: {"command": sys.executable, "args": ["-I", "-B", str(fixture), str(journals[key])],
              "disabled": False}
        for key in ids
    }
    result = profile.command(["mcp", "import", compact({"mcpServers": servers})])
    assert result["imported"] == count, result
    assert profile.command(["approval", "full"])["mode"] == "Full"
    peer = Peer(profile, "concurrent-services")

    async def ready(key):
        def check_status(view):
            status = view["runtime"]
            if status.get("lastError"):
                raise AssertionError((key, status["lastError"]))
            return status["ready"]
        await peer.wait_for(("core", "mcp", "show", key), check_status)

    async def query(key):
        await peer.moss("configure", "open-watch-cinema", "on", peer.node, key, "--yes")
        reply = await peer.moss("query", "open-watch-cinema")
        assert reply["nodeId"] == peer.node and "MOSS_TEST_ROOM" in reply["text"]

    try:
        await peer.start()
        for key in ids:
            await ready(key)
        assert all(not log.exists() for log in journals.values())
        print(f"PASS {count} concurrent MCP processes ready with zero business calls", flush=True)
        first, last = ids[0], ids[-1]
        await query(first)
        await peer.command("core", "mcp", "kill", first)
        await peer.wait_for(("core", "mcp", "show", first), lambda r: not r["runtime"]["ready"])
        await query(last)
        await peer.command("core", "mcp", "start", first)
        await ready(first)
        await query(first)
        for key, file in journals.items():
            events = [json.loads(row) for row in file.read_text("utf-8").splitlines()] if file.exists() else []
            expected = 2 if key == first else 1 if key == last else 0
            assert events == [["cinema_manage", {"action": "list_rooms"}]] * expected, (key, events)
        print("PASS stopping and reopening one pipe pair leaves all other services independent", flush=True)
    finally:
        await peer.stop()


if __name__ == "__main__":
    parser = ArgumentParser()
    parser.add_argument("cli", type=Path)
    parser.add_argument("--count", type=int, default=18)
    args = parser.parse_args()
    if args.count < 2:
        parser.error("Use at least two services to test isolation.")
    with TemporaryDirectory(prefix="operit-moss-pipes-") as temp:
        asyncio.run(check(args.cli.resolve(strict=True), Path(temp).resolve(), args.count))
