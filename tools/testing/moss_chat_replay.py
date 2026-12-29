"""Drive MOSS's native foreground composer with a scriptable loopback model.

The HTTP fixture chooses tool calls only. The real Core prepares prompts,
checks access, persists messages, executes tools, and records the results.
"""
import argparse
import asyncio
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
from pathlib import Path
import tempfile
import threading
import uuid

from moss_lifecycle_replay import LocalIdentity, compact
from moss_space_replay import Peer

CHAT = "chatRuntimeHolderMain"
MEMORY = "manage_moss_memory"


class Script:
    def __init__(self):
        self.user = None
        self.planned = None
        self.sent = False
        self.request = None
        self.finished = threading.Event()
        self.responses = []
        self.observed = []

    def begin(self, user, planned):
        self.user = user
        self.planned = planned
        self.sent = False
        self.request = None
        self.finished.clear()
        self.responses = []

    def answer(self, request):
        # Other functional models, including the learning pass, cannot
        # accidentally satisfy this scripted chat request.
        if request.get("model") != "test-moss-chat":
            return {"role": "assistant", "content": '{"notes":[]}'}, "stop"
        self.observed.append(request["model"])
        if self.user is None:
            return {"role": "assistant", "content": "idle"}, "stop"
        self.responses.append(request)
        if not self.sent:
            self.sent = True
            self.request = request
            if self.planned is not None:
                name, params = self.planned
                return {"role": "assistant", "tool_calls": [
                    {"type": "function", "id": "call_" + uuid.uuid4().hex[:12],
                     "function": {"name": name, "arguments": compact(params)}}]}, "tool_calls"
        self.finished.set()
        return {"role": "assistant", "content": "MOSS_REPLAY_OK"}, "stop"


def start_server(script):
    class Endpoint(BaseHTTPRequestHandler):
        def log_message(self, *_args):
            pass

        def do_POST(self):
            request = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
            message, reason = script.answer(request)
            meta = {"id": "fixture", "model": request["model"]}
            if request.get("stream"):
                for i, call in enumerate(message.get("tool_calls", [])):
                    call["index"] = i
                chunks = [{**meta, "object": "chat.completion.chunk", "choices": [
                    {"index": 0, "delta": message, "finish_reason": None}]},
                    {**meta, "object": "chat.completion.chunk", "choices": [
                        {"index": 0, "delta": {}, "finish_reason": reason}]}]
                body = ("".join("data: " + json.dumps(part) + "\n\n" for part in chunks)
                        + "data: [DONE]\n\n").encode()
                mime = "text/event-stream"
            else:
                body = json.dumps({**meta, "object": "chat.completion", "choices": [
                    {"index": 0, "message": message, "finish_reason": reason}],
                    "usage": {"prompt_tokens": 20, "completion_tokens": 10, "total_tokens": 30}}).encode()
                mime = "application/json"
            self.send_response(200)
            self.send_header("Content-Type", mime)
            self.send_header("Content-Length", str(len(body)))
            self.end_headers()
            self.wfile.write(body)
            self.wfile.flush()
    server = ThreadingHTTPServer(("127.0.0.1", 0), Endpoint)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    return server


async def start_conversation(peer, script, endpoint):
    async def core(*args):
        return await peer.command("core", *args)

    async def runtime(method, **args):
        return await peer.command("call", CHAT, method, compact(args))

    async def send(user, planned=None):
        script.begin(user, planned)
        await runtime("submitMossMessage", submissionId="moss-" + uuid.uuid4().hex,
                      messageText=user, attachments=[], replyToMessage=None)
        if not await asyncio.to_thread(script.finished.wait, 22):
            raise AssertionError(("no follow-up request", len(script.responses), script.observed))
        await peer.wait_for(("call", CHAT, "activeStreamingChatIds", "{}"),
                            lambda ids: "moss-main" not in ids)
        return {item["function"]["name"]: item["function"] for item in script.request.get("tools", [])}

    await core("approval", "full")
    provider = (await core("model", "provider-create", "MOSS local replay", "OPENAI_GENERIC", endpoint))["providerId"]
    await core("model", "provider-set-key", provider, "local-fixture-only")
    for model in ("test-moss-chat", "test-other-function"):
        await core("model", "provider-model-create", provider, model)
    await core("model", "capabilities-set", provider, "test-moss-chat", "tool-call", "true")
    for binding in (await core("model", "function-list"))["bindings"]:
        kind = binding["functionType"]
        await core("model", "function-set", kind, provider, "test-moss-chat" if kind == "CHAT" else "test-other-function")
    assert await runtime("ensureMossConversation", targetNodeId=peer.node) == "moss-main"
    return send


async def exercise(peer, script, endpoint):
    submit = await start_conversation(peer, script, endpoint)

    async def send(user, change=None):
        planned = (MEMORY, {"command": compact({"kind": "interest", **change})}) if change else None
        return await submit(user, planned)

    async def list_items():
        return (await peer.moss("interest", "list"))["items"]

    user = "帮我留意桌面伙伴，整套低于600元而且支持离线再告诉我。"
    create = {"action": "create", "id": "desk", "title": "桌面伙伴", "reason": "等待价格和离线",
              "conditions": [{"key": "totalCNY", "op": "lt", "value": 600},
                             {"key": "offline", "op": "eq", "value": True}], "quote": user}
    available = await send(user, create)
    assert MEMORY in available, list(available)
    assert "interestOffer" in compact(available[MEMORY])
    assert "query_moss_extension" not in available
    items = await list_items()
    assert len(items) == 1, ("native interest write missing", compact(script.responses[-1]["messages"][-1])[:500])
    record = await peer.moss("interest", "read", "desk")
    assert record["decision"]["origin"]["kind"] == "user"
    v = items[0]["version"]
    print("PASS submitMossMessage -> registered structured tool -> authenticated user decision", flush=True)
    await send("我现在只想聊聊这个项目。", {**create, "id": "forged", "quote": "帮我留意桌面伙伴"})
    assert len(await list_items()) == 1

    evidence = "F2 离线实测通过，整套579元。"
    await send(evidence, {"action": "observe", "id": "desk", "version": v, "variant": "F2",
                          "source": "实测", "facts": {"totalCNY": 579, "offline": True}, "quote": evidence})
    latest = await peer.moss("interest", "review", "desk")
    assert latest["state"] == "met" and not latest["offerable"], latest
    print("PASS earlier quote rejected and current evidence verified by native storage", flush=True)
    await peer.moss("module", "initiative", "on", "--yes")
    invite = "周末想折腾点什么？"
    await send("只回答版本号。")
    assert '"interestOffer":' not in compact(script.request["messages"]).replace('\\"', '"')
    assert (await peer.moss("interest", "review", "desk"))["offerable"]
    await send(invite, {"action": "offer", "id": "desk", "version": latest["version"]})
    assert '"interestOffer":' in compact(script.request["messages"]).replace('\\"', '"')
    assert not (await peer.moss("interest", "review", "desk"))["offerable"]
    print("PASS quiet on a specific task and one claim on an open invitation", flush=True)
    await peer.moss("module", "interests", "off", "--yes")
    available = await send("我们谈谈其他事情。")
    assert "interestOffer" not in compact(available[MEMORY])
    print("PASS disabled feature removed from the live model tool schema", flush=True)


async def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("cli", type=Path)
    args = parser.parse_args()
    script = Script()
    server = start_server(script)
    with tempfile.TemporaryDirectory(prefix="operit-moss-chat-") as root:
        peer = Peer(LocalIdentity(args.cli.resolve(strict=True), Path(root).resolve()), "composer")
        try:
            await peer.start()
            await exercise(peer, script, f"http://127.0.0.1:{server.server_port}/v1/chat/completions")
        finally:
            await peer.stop()
            server.shutdown()
            server.server_close()


if __name__ == "__main__":
    asyncio.run(main())
