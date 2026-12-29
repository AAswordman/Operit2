"""Two isolated CLI CoreNodes on ephemeral loopback TCP listeners, no LAN discovery."""
from argparse import ArgumentParser
import asyncio
import json
from pathlib import Path
import socket
import sys
import tempfile

from moss_lifecycle_replay import LocalIdentity, compact
from moss_libraries_replay import __file__ as SERVER_RUNNER


class Peer:
    def __init__(self, identity, name):
        self.profile = identity
        self.name = name
        self.process = None
        self.node = None
        self.calls = 0
        self.address = None
        self.stderr = asyncio.subprocess.DEVNULL

    async def start(self):
        if self.address is None:
            with socket.socket() as reservation:
                reservation.bind(("127.0.0.1", 0))
                self.address = "127.0.0.1:" + str(reservation.getsockname()[1])
        profile = self.profile
        self.process = await asyncio.create_subprocess_exec(
            str(profile.cli), "cli", "--json", "link", "session", "tcp", "--bind",
            self.address, "--fixed-port", "--no-discovery",
            env=profile.env, cwd=profile.root, stdin=asyncio.subprocess.PIPE,
            stdout=asyncio.subprocess.PIPE, stderr=self.stderr, limit=4 * 1024 * 1024)
        ready = await self.read()
        if not ready.get("listening"):
            raise AssertionError((self.name, "session startup", ready.get("error")))
        assert ready["bindAddress"] == self.address and self.address.startswith("127.0.0.1:")
        assert self.node is None or self.node == ready["nodeId"]
        self.node = ready["nodeId"]
        assert (await self.moss("inspect"))["nodeId"] == self.node

    async def stop(self):
        if self.process is None or self.process.returncode is not None:
            return
        self.process.stdin.write(b'["quit"]\n')
        await self.process.stdin.drain()
        try:
            await asyncio.wait_for(self.process.wait(), 25)
        except asyncio.TimeoutError:
            self.process.kill()
            await self.process.wait()
            raise AssertionError((self.name, "shutdown timeout"))
        assert self.process.returncode == 0

    async def read(self):
        async def response():
            while True:
                line = await self.process.stdout.readline()
                if not line:
                    status = await asyncio.wait_for(self.process.wait(), 5)
                    raise AssertionError((self.name, "session exited", status))
                try:
                    return json.loads(line)
                except json.JSONDecodeError:
                    continue
        return await asyncio.wait_for(response(), 90)

    async def command(self, *args, reject=False):
        self.calls += 1
        self.process.stdin.write((json.dumps(args) + "\n").encode("ascii"))
        await self.process.stdin.drain()
        value = await self.read()
        error = isinstance(value, dict) and "error" in value
        if error != reject:
            # Pairing material never goes to output.
            raise AssertionError((self.name, args[:3], value.get("error") if error else "expected refusal"))
        return value

    async def wait_for(self, args, predicate):
        deadline = asyncio.get_running_loop().time() + 75
        while asyncio.get_running_loop().time() < deadline:
            value = await self.command(*args)
            if predicate(value):
                return value
            await asyncio.sleep(.25)
        raise AssertionError((self.name, "did not converge", args[:3]))

    async def link(self, method, **params):
        return await self.command("call", "server.runtimeRemoteLinkService", method, compact(params))

    async def moss(self, *args, reject=False):
        return await self.command("core", "extension", "moss", *args, reject=reject)

    async def route(self, other, online):
        await self.wait_for(("control", "device", "list"),
                            lambda rows: any(r["deviceId"] == other.node and r["online"] == online for r in rows))


async def join(owner, other):
    # Loopback is deliberately excluded from QR discovery. Use the same
    # generated pairing actions as apps/cli/tests/space_stress_session.py.
    pending = await other.link("startPairing", nodeId=owner.node, address=owner.address, transport="tcp")
    prompts = await owner.command("prompts")
    match = next(e for e in prompts if e["pairingId"] == pending["pairingId"])
    await other.link("finishPairing", pairingId=pending["pairingId"], confirmationCode=match["confirmationCode"])
    assert owner.node not in {row["nodeId"] for row in (await other.moss("devices"))["devices"]}
    await other.moss("configure", "open-watch-cinema", "on", owner.node, "-", "--yes", reject=True)
    print("PASS a paired peer outside the Space cannot be targeted", flush=True)
    request = await other.link("requestDeviceSpaceJoin", deviceId=owner.node)
    assert request["status"] == "pending"
    request_id = request["requestId"]
    incoming = await owner.wait_for(("space", "requests", "incoming"),
                                    lambda rows: any(r["requestId"] == request_id and r["canApprove"] for r in rows))
    row = next(r for r in incoming if r["requestId"] == request_id)
    await owner.link("decideDeviceSpaceJoin", requestId=request_id, assignmentVersion=int(row["assignmentVersion"]),
                     approve=True)
    await other.wait_for(("call", "server.runtimeRemoteLinkService", "refreshDeviceSpaceJoin",
                          compact({"requestId": request_id})), lambda v: v["status"] == "joined")
    for peer in (owner, other):
        await peer.wait_for(("control", "show"), lambda v: set(v["memberNodeIds"]) == {owner.node, other.node})
    # The ordinary Space admission above is the only trust decision.
    await asyncio.gather(owner.route(other, True), other.route(owner, True))


def prepare(cli, root, name, note):
    profile = LocalIdentity(cli, root / name)
    notes = profile.root / "notes"
    notes.mkdir()
    (notes / "session.md").write_text(note, encoding="utf-8")
    server = {"command": sys.executable, "disabled": False, "args": [
        "-I", "-B", str(Path(SERVER_RUNNER).resolve()), "--serve", str(notes), str(profile.root / "journal")]}
    servers = {"paper": server}
    if name == "reader":
        cinema = Path(__file__).resolve().with_name("moss_cinema_fixture.py")
        servers["cinema"] = {"command": sys.executable, "disabled": False, "args": [
            "-I", "-B", str(cinema), str(profile.root / "cinema.log")]}
    assert profile.command(["mcp", "import", compact({"mcpServers": servers})])["imported"] == len(servers)
    assert profile.command(["approval", "full"])["mode"] == "Full"
    return Peer(profile, name)


def queries(peer):
    path = peer.profile.root / "journal"
    return [json.loads(line) for line in path.read_text("utf-8").splitlines()] if path.is_file() else []


async def cinema_trial(phone, server):
    connector = "open-watch-cinema"
    log = server.profile.root / "cinema.log"
    await phone.moss("configure", connector, "on", "not-a-member", "-", "--yes", reject=True)
    await phone.moss("configure", connector, "on", server.node, "-", "--yes")
    await phone.moss("query", connector, reject=True)
    assert not log.exists()
    await server.moss("configure", connector, "on", "auto", "cinema", "--yes")
    for target in (server.node, "auto"):
        await phone.moss("configure", connector, "on", target, "-", "--yes")
        probe = await phone.moss("probe", connector)
        assert [d["nodeId"] for d in probe["devices"] if d["available"]] == [server.node], probe
        reply = await phone.moss("query", connector)
        assert reply["nodeId"] == server.node and reply["method"] == "cinema_manage", reply
        assert "MOSS_TEST_ROOM" in reply["text"]
    # Exercise the real model-tool dispatch path too. It has its own task route filter.
    from moss_chat_replay import Script, start_conversation, start_server
    script = Script()
    model = start_server(script)
    try:
        endpoint = f"http://127.0.0.1:{model.server_port}/v1/chat/completions"
        send = await start_conversation(phone, script, endpoint)
        available = await send("用一起看电影查询当前房间。", ("query_moss_extension", {"id": connector, "input": ""}))
        assert "query_moss_extension" in available
        assert "MOSS_TEST_ROOM" in compact(script.responses[-1]["messages"]), "No room in model tool reply"
        print("PASS foreground MOSS tool sees the same Space service as the device panel", flush=True)
    finally:
        model.shutdown()
        model.server_close()
    await server.moss("configure", connector, "off", "auto", "-", "--yes")
    await phone.moss("query", connector, reject=True)
    assert [json.loads(row) for row in log.read_text("utf-8").splitlines()] == [
        ["cinema_manage", {"action": "list_rooms"}]] * 3
    print("PASS cinema fixed and automatic targets, no peer selection, unbound and disabled denied", flush=True)


async def exercise(a, b):
    await asyncio.gather(a.start(), b.start())
    assert a.node != b.node
    await join(a, b)
    print("PASS two real CoreNodes paired with loopback-only TCP and isolated storage", flush=True)
    for peer, remote in ((a, b), (b, a)):
        listing = await peer.moss("devices")
        assert listing["nodeId"] == peer.node
        assert any(d["nodeId"] == remote.node and d["online"] for d in listing["devices"]), listing
        assert all("selected" not in d for d in listing["devices"])
        assert "moss select" not in compact(await peer.moss("help"))
    # A freshly admitted member queries the host. The library test below goes the other way.
    await cinema_trial(b, a)
    await a.moss("library", "books", "on", a.node, "paper", "--yes")
    await a.moss("library", "lab", "on", b.node, "-", "--yes")
    await a.moss("query", "library:lab", "纸桥", reject=True)
    assert queries(a) == queries(b) == []
    await b.moss("library", "lab", "on", b.node, "paper", "--yes")
    probe = await a.moss("probe", "library:lab")
    assert len(probe["devices"]) == 1 and probe["devices"][0]["available"], probe
    assert queries(a) == queries(b) == []
    await a.moss("group", "experiment", "books,lab", "--yes")
    result = await a.moss("query", "group:experiment", "纸桥")
    assert result["complete"] and len(result["results"]) == 2, result
    assert "三枚" in compact(result) and "六枚" in compact(result)
    assert queries(a) == queries(b) == ["纸桥"]
    assert {row["nodeId"] for row in result["coverage"]} == {a.node, b.node}
    print("PASS Space membership alone, metadata-only probes and one query per bound node", flush=True)
    await b.stop()
    await a.route(b, False)
    missing = await a.moss("search", "books,lab", "纸桥")
    assert not missing["complete"] and missing["coverage"][1]["status"] == "offline", missing
    assert "三枚" in compact(missing) and "六枚" not in compact(missing)
    await a.moss("query", "library:lab", "纸桥", reject=True)
    assert queries(a) == ["纸桥", "纸桥"] and queries(b) == ["纸桥"]
    print("PASS offline source excluded with partial coverage, no repinning", flush=True)
    await b.start()
    await a.route(b, True)
    await b.route(a, True)
    assert queries(b) == ["纸桥"]
    only_lab = await a.moss("query", "library:lab", "纸桥")
    assert only_lab["nodeId"] == b.node and "六枚" in only_lab["text"], only_lab
    assert queries(a) == queries(b) == ["纸桥", "纸桥"]
    print("PASS restart retained identity, no automatic replay", flush=True)
    gate = b.profile.root / "journal.gate"
    started = b.profile.root / "journal.started"
    gate.write_text("hold", encoding="ascii")
    pending = asyncio.create_task(a.moss("search", "books,lab", "纸桥复验"))
    try:
        deadline = asyncio.get_running_loop().time() + 15
        while not started.exists():
            if pending.done():
                raise AssertionError(("query ended before revocation", await pending))
            if asyncio.get_running_loop().time() >= deadline:
                raise AssertionError("provider did not receive the in-flight request.")
            await asyncio.sleep(.05)
        await asyncio.wait_for(b.moss("library", "lab", "off", "--yes"), 12)
    finally:
        gate.unlink()
    withdrawn = await pending
    assert not withdrawn["complete"] and "六枚" not in compact(withdrawn), withdrawn
    assert "三枚" in compact(withdrawn) and withdrawn["coverage"][1]["status"] in ("grant_changed", "unavailable")
    await a.moss("query", "library:lab", "纸桥", reject=True)
    assert queries(a) == queries(b) == ["纸桥", "纸桥", "纸桥复验"]
    print("PASS revoked in-flight provider result discarded, no reissue", flush=True)

    # An explicitly restricted Space role remains authoritative, even for a saved pin.
    await b.moss("library", "lab", "on", b.node, "paper", "--yes")
    await a.command("control", "identity", "set", b.node, "relay")
    await a.wait_for(("control", "show"), lambda v: v["deviceIdentityIds"].get(b.node) == "relay")
    assert b.node not in {d["nodeId"] for d in (await a.moss("devices"))["devices"]}
    await a.moss("query", "library:lab", "纸桥", reject=True)
    assert queries(b) == ["纸桥", "纸桥", "纸桥复验"]
    print("PASS explicit Space role restriction blocks existing pin", flush=True)


async def main():
    p = ArgumentParser()
    p.add_argument("cli", type=Path)
    cli = p.parse_args().cli.resolve(strict=True)
    with tempfile.TemporaryDirectory(prefix="operit-moss-loopback-") as d:
        root = Path(d).resolve()
        a = prepare(cli, root, "reader", "纸桥 A 方案承重三枚硬币")
        b = prepare(cli, root, "manual", "纸桥 B 方案承重六枚硬币")
        try:
            await exercise(a, b)
        finally:
            await asyncio.gather(a.stop(), b.stop())


if __name__ == "__main__":
    asyncio.run(main())
