#!/usr/bin/env python3
"""Verify explicit AI publishing and silent internal execution using a real isolated Core."""
import argparse
import json
from pathlib import Path
import queue
import re
import tempfile
import threading
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

from subagents_goal_cli_smoke import CliSession


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, required=True)
    parser.add_argument("--package", type=Path, required=True)
    args = parser.parse_args()
    root = Path(tempfile.mkdtemp(prefix="operit-ai-publish-"))
    print("Diagnostics:", root, flush=True)
    requests, failures = [], queue.Queue()
    phase = {"value": "silent", "tool_sent": False, "activated": False}

    class Handler(BaseHTTPRequestHandler):
        def log_message(self, *_args):
            pass

        def do_POST(self):
            request = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
            requests.append(request)
            (root / "model-requests.json").write_text(json.dumps(requests, ensure_ascii=False, indent=2), encoding="utf-8")
            message = {"role": "assistant"}
            finish = "stop"
            try:
                if phase["value"] == "tool" and not phase["tool_sent"]:
                    match = re.search(r"session_id 固定为 ([^；]+)", json.dumps(request, ensure_ascii=False))
                    assert match, "Internal execution prompt must provide an explicit publication session"
                    if not phase["activated"]:
                        name = "use_package"
                        args = {"package_name": "ai_chat_presentation"}
                        phase["activated"] = True
                    else:
                        name = "package_proxy"
                        args = {"tool_name": "ai_chat_presentation:show_messages", "params": {
                            "session_id": match[1], "message_id": "native-batch",
                            "segments_json": json.dumps([{"text": "NATIVE_FIRST", "delayMs": 0},
                                                         {"text": "NATIVE_SECOND", "delayMs": 0}])}}
                        phase["tool_sent"] = True
                    assert name in [item["function"]["name"] for item in request["tools"]], name
                    message["tool_calls"] = [{"id": "call_" + name, "type": "function",
                        "function": {"name": name, "arguments": json.dumps(args)}}]
                    if request.get("stream"):
                        message["tool_calls"][0]["index"] = 0
                    finish = "tool_calls"
                elif phase["value"] == "tool":
                    message["content"] = "INTERNAL_FINAL_MUST_NOT_LEAK"
                else:
                    message["content"] = "INTERNAL_SILENT_REASONING_MUST_NOT_LEAK"
            except Exception as error:
                failures.put(error)
                self.send_error(500)
                return
            if request.get("stream"):
                chunks = [{"id": "test", "object": "chat.completion.chunk", "model": request["model"], "choices": [
                    {"index": 0, "delta": message, "finish_reason": None}]},
                    {"id": "test", "object": "chat.completion.chunk", "model": request["model"], "choices": [
                        {"index": 0, "delta": {}, "finish_reason": finish}]}]
                body = ("".join("data: " + json.dumps(chunk) + "\n\n" for chunk in chunks) + "data: [DONE]\n\n").encode()
                content_type = "text/event-stream"
            else:
                body = json.dumps({"id": "test", "object": "chat.completion", "model": request["model"], "choices": [
                    {"index": 0, "message": message, "finish_reason": finish}],
                    "usage": {"prompt_tokens": 20, "completion_tokens": 10, "total_tokens": 30}}).encode()
                content_type = "application/json"
            self.send_response(200)
            self.send_header("Content-Type", content_type)
            self.send_header("Content-Length", str(len(body)))
            self.end_headers()
            self.wfile.write(body)
            self.wfile.flush()

    server = ThreadingHTTPServer(("127.0.0.1", 0), Handler)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    cli = None
    try:
        cli = CliSession(args.binary.resolve(), root, failures)
        cli.core("plugin", "import", str(args.package.resolve()))
        cli.core("plugin", "enable", "com.operit.ai_chat_presentation")
        cli.core("approval", "full")
        endpoint = f"http://127.0.0.1:{server.server_port}/v1/chat/completions"
        provider = cli.core("model", "provider-create", "Loopback segments", "OPENAI_GENERIC", endpoint)["providerId"]
        cli.core("model", "provider-set-key", provider, "fixture-not-a-real-key")
        cli.core("model", "provider-model-create", provider, "fixture-chat")
        for binding in cli.core("model", "function-list")["bindings"]:
            cli.core("model", "function-set", binding["functionType"], provider, "fixture-chat")
        chat_id = cli.core("chat", "new")["chatId"]

        def toggles():
            return cli.command("call", "chatRuntimeHolderMain", "chatInputMenuSettings", json.dumps({"chatId": chat_id}))["pluginToggles"]

        for _attempt in range(60):
            if any(item["id"] == "ai_chat_presentation.enabled" for item in toggles()):
                break
            time.sleep(0.1)
        assert cli.command("call", "chatRuntimeHolderMain", "triggerChatInputMenuToggle",
                           json.dumps({"chatId": chat_id, "toggleId": "ai_chat_presentation.enabled"})) is True
        for _attempt in range(60):
            if any(item["id"] == "ai_chat_presentation.enabled" and item["isChecked"] for item in toggles()):
                break
            time.sleep(0.1)
        else:
            raise AssertionError("Native input menu did not enable the plugin")

        chats = cli.core("chat", "list")
        children = [chat for chat in chats if chat["parentChatId"] == chat_id]
        assert len(children) == 1, chats
        original_id = children[0]["id"]
        state_file = next((root / "runtime").rglob("ai-chat-presentation.preferences.json"))
        for label, expected in [("silent", []), ("tool", ["NATIVE_FIRST", "NATIVE_SECOND"])]:
            phase["value"] = label
            # Flutter consumes the preflight decision before invoking ordinary sendUserMessage.
            message = "CLI_PUBLISH_" + label
            decision = cli.command("call", "chatRuntimeHolderMain", "dispatchChatInputSubmitRequested", json.dumps({
                "chatIdOverride": chat_id, "messageText": message, "selectionStart": len(message),
                "selectionEnd": len(message), "attachments": [], "replyToMessageTimestamp": None,
            }))
            assert decision["action"] == "Consume" and decision["clearInput"], decision
            for _attempt in range(300):
                state = json.loads(state_file.read_text(encoding="utf-8"))["state"]
                tasks = state["tasks"]
                if tasks and tasks[-1]["input"]["text"] == "CLI_PUBLISH_" + label and tasks[-1]["status"] not in ("running", "queued"):
                    break
                if not failures.empty():
                    raise AssertionError("Model fixture failed") from failures.get_nowait()
                time.sleep(0.1)
            else:
                raise AssertionError("Background execution did not settle: " + str(state))
            assert tasks[-1]["status"] == "completed", tasks[-1]
            history = cli.core("chat", "show", chat_id)
            internal = cli.core("chat", "show", original_id)
            work = json.loads(cli.command("call", "services.workActivityService", "workSnapshot", "{}"))
            generation = next(item for item in work["works"] if item["chatId"] == original_id)
            assert generation["activation"] == {"type": "open_chat", "chatId": chat_id}, generation
            assert "CLI_PUBLISH_" + label in generation["title"], generation
            assert any(message["sender"] == "user" and any(
                part.get("content") == "CLI_PUBLISH_" + label for part in message["parts"]
            ) for message in history["messages"]), history
            (root / (label + "-display.json")).write_text(json.dumps(history, ensure_ascii=False, indent=2), encoding="utf-8")
            (root / (label + "-internal.json")).write_text(json.dumps(internal, ensure_ascii=False, indent=2), encoding="utf-8")
            actual = ["".join(part["content"] for part in message["parts"] if part["kind"] == "markdown")
                      for message in history["messages"] if message["sender"] == "ai"]
            assert actual == expected, (label, actual)
            internal_text = json.dumps(internal, ensure_ascii=False)
            assert "INTERNAL_SILENT_REASONING_MUST_NOT_LEAK" in internal_text, internal
            if label == "tool":
                assert "INTERNAL_FINAL_MUST_NOT_LEAK" in internal_text, internal
            print("PASS", label, "only explicitly published messages reach display; internal transcript retained", flush=True)
        chats = cli.core("chat", "list")
        assert len(chats) == 2, chats
        assert next(chat for chat in chats if chat["id"] == original_id)["parentChatId"] == chat_id
        (root / "chats.json").write_text(json.dumps(chats, indent=2), encoding="utf-8")
        print("PASS actual archive, persisted parent/child route, silent turn and real publication tool", flush=True)
    finally:
        if cli is not None:
            cli.close()
        server.shutdown()
        server.server_close()


if __name__ == "__main__":
    main()
