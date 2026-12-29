"""Isolated stdio MCP for testing the Open Watch Cinema connector without a live account."""
import json
from pathlib import Path
import sys

TOOLS = [
    {"name": "open_watch_cinema_tick", "description": "Discovery marker",
     "inputSchema": {"type": "object", "properties": {}}},
    {"name": "cinema_manage", "description": "List test rooms",
     "inputSchema": {"type": "object", "properties": {
         "action": {"type": "string", "enum": ["list_rooms"]}}, "required": ["action"]}},
]


def serve(log):
    for line in sys.stdin.buffer:
        request = json.loads(line)
        if "id" not in request:
            continue
        method = request["method"]
        if method == "initialize":
            result = {"protocolVersion": request["params"]["protocolVersion"],
                      "serverInfo": {"name": "test-cinema", "version": "1"}, "capabilities": {"tools": {}}}
        elif method == "ping":
            result = {}
        elif method == "tools/list":
            result = {"tools": TOOLS}
        elif method == "tools/call":
            params = request["params"]
            with log.open("a", encoding="utf-8") as f:
                print(json.dumps([params["name"], params.get("arguments")]), file=f)
            assert params["name"] == "cinema_manage" and params["arguments"] == {"action": "list_rooms"}
            result = {"content": [{"type": "text", "text": "MOSS_TEST_ROOM"}]}
        else:
            raise AssertionError(method)
        print(json.dumps({"jsonrpc": "2.0", "id": request["id"], "result": result}), flush=True)


if __name__ == "__main__":
    serve(Path(sys.argv[1]))
