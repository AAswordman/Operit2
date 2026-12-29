"""Replay the rooms connector against a real Open Watch Cinema server.

Run with a local checkout of the supported upstream release, Node 24, and
a short silent clip created for this test. The server receives only a private
copy of that fixture. Both CoreNodes and the cinema listen on loopback only.
"""
import argparse
import asyncio
import http.client
import json
import os
from pathlib import Path
import re
import tempfile
from urllib.parse import quote

from moss_lifecycle_replay import LocalIdentity, compact
from moss_space_replay import Peer, join

ID = "open-watch-cinema"
NAME = "MOSS 纸桥放映验证"
ADAPTER = Path(__file__).resolve().parents[2] / "plugins/packages/examples/moss_cinema_rooms/server.mjs"


def request(port, path, body=None):
    connection = http.client.HTTPConnection("127.0.0.1", port, timeout=10)
    try:
        if isinstance(body, bytes):
            connection.request("POST", path, body, {"Content-Type": "video/mp4"})
        else:
            connection.request("GET" if body is None else "POST", path,
                               None if body is None else compact(body).encode("utf8"),
                               {"Content-Type": "application/json"})
        response = connection.getresponse()
        assert response.getheader("x-open-watch-cinema") == ID
        data = json.loads(response.read())
        assert 200 <= response.status < 300, (path, response.status, data.get("error"))
        return data
    finally:
        connection.close()


async def test_rooms(cli, node, upstream, port, root, clip):
    a, b = (LocalIdentity(cli, root / label) for label in ("cinema-host", "reader"))
    adapter = {"command": str(node), "args": [str(ADAPTER), "--cinema", str(upstream),
                "--port", str(port)], "disabled": False}
    assert a.command(["mcp", "import", compact({"mcpServers": {ID: adapter}})])["imported"] == 1
    assert a.command(["approval", "full"])["mode"] == "Full"
    host, viewer = Peer(a, "host"), Peer(b, "viewer")
    try:
        await host.start()
        await viewer.start()
        await join(host, viewer)
        await host.moss("configure", ID, "on", "auto", ID, "--yes")
        await viewer.moss("configure", ID, "on", host.node, "-", "--yes")

        async def query():
            probe = await viewer.moss("probe", ID)
            assert [row["nodeId"] for row in probe["devices"] if row["available"]] == [host.node], probe
            result = await viewer.moss("query", ID)
            assert result["nodeId"] == host.node and result["method"] == "cinema_manage"
            return result["text"]

        assert "目前没有放映室" in await query()
        print("PASS a real empty library is available, without an AI profile", flush=True)
        request(port, "/api/library/import?name=" + quote(NAME + ".mp4"), clip.read_bytes())
        items = request(port, "/api/media")["items"]
        assert len(items) == 1 and items[0]["title"] == NAME, len(items)
        media = items[0]["id"]
        room = request(port, "/api/rooms/open", {"mediaId": media})["room"]["id"]
        for target in (host.node, "auto"):
            await viewer.moss("configure", ID, "on", target, "-", "--yes")
            text = await query()
            assert "当前放映" in text and text.count(NAME) == 1
            assert all(token not in text for token in (media, room, str(root)))
        print("PASS active room once on pinned and automatic routes, no media or session ID", flush=True)

        request(port, "/api/rooms/" + room + "/end", {"mediaTimeMs": 2000})
        text = await query()
        assert "最近结束" in text and text.count(NAME) == 1 and "00:00:02" in text
        assert "当前放映" not in text
        print("PASS closed screening and last playback position", flush=True)
        await host.moss("configure", ID, "off", "auto", "-", "--yes")
        await viewer.moss("query", ID, reject=True)
        print("PASS disabling the provider stops access", flush=True)
    finally:
        await asyncio.gather(host.stop(), viewer.stop())


async def exercise(cli, node, upstream, clip, root):
    assert ADAPTER.is_file()
    env = dict(os.environ, LOCAL_DATA_ROOT=str(root / "cinema"), PORT="0", OPEN_BROWSER="0")
    process = await asyncio.create_subprocess_exec(
        str(node), str(upstream / "server.mjs"), env=env, cwd=root,
        stdout=asyncio.subprocess.PIPE, stderr=asyncio.subprocess.STDOUT)
    try:
        while True:
            data = await asyncio.wait_for(process.stdout.readline(), 25)
            if not data:
                raise AssertionError("Open Watch Cinema did not start")
            url = re.fullmatch(rb"Open: http://127\.0\.0\.1:(\d+)", data.strip())
            if url:
                port = int(url.group(1))
                break
        assert request(port, "/api/health")["mediaCount"] == 0
        await test_rooms(cli, node, upstream, port, root, clip)
    finally:
        if process.returncode is None:
            process.terminate()
            await asyncio.wait_for(process.wait(), 12)


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    for item in ("cli", "node", "cinema", "clip"):
        parser.add_argument(item, type=lambda name: Path(name).resolve(strict=True))
    args = parser.parse_args()
    with tempfile.TemporaryDirectory(prefix="moss-cinema-") as folder:
        asyncio.run(exercise(args.cli, args.node, args.cinema, args.clip, Path(folder).resolve()))
