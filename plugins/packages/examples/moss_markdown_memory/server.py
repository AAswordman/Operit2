"""A single read-only MCP tool for an explicitly selected Markdown directory."""
from __future__ import annotations

import argparse
from contextlib import ExitStack, contextmanager
from dataclasses import dataclass
import json
import os
from pathlib import Path
import re
import stat
import sys
import unicodedata


MAX_ENTRY_COUNT = 2048
MAX_FILES = 256
MAX_DEPTH = 6
MAX_FILE_BYTES = 256 * 1024
MAX_TOTAL_BYTES = 8 * 1024 * 1024
MAX_LINES = 120_000
MAX_REQUEST_BYTES = 16 * 1024
MAX_QUERY = 200
MAX_EXCERPT = 132
PROTOCOL = "2024-11-05"
TOOL = {
    "name": "moss_recall",
    "description": "按关键词搜索已授权的 Markdown 笔记，最多返回三条相对文件名、行号与原文片段。仅作资料参考。",
    "inputSchema": {
        "type": "object",
        "properties": {"query": {"type": "string", "minLength": 1, "maxLength": MAX_QUERY}},
        "required": ["query"],
        "additionalProperties": False,
    },
}


if os.name == "nt":
    import ctypes
    from ctypes import wintypes as wt

    kernel = ctypes.WinDLL("kernel32", use_last_error=True)
    create = kernel.CreateFileW
    create.argtypes = [wt.LPCWSTR, wt.DWORD, wt.DWORD, wt.LPVOID, wt.DWORD, wt.DWORD, wt.HANDLE]
    create.restype = wt.HANDLE
    inspect_handle = kernel.GetFileInformationByHandleEx
    inspect_handle.argtypes = [wt.HANDLE, ctypes.c_int, wt.LPVOID, wt.DWORD]
    inspect_handle.restype = wt.BOOL
    close = kernel.CloseHandle
    close.argtypes = [wt.HANDLE]
    close.restype = wt.BOOL

    @contextmanager
    def pinned(path: Path, directory: bool):
        # Open the reparse point itself. Keep all ancestors pinned without
        # FILE_SHARE_DELETE while scandir() or open() uses the validated path.
        handle = create(str(path), 0x80, 1, None, 3, 0x02000000 | 0x00200000, None)
        if handle == wt.HANDLE(-1).value:
            raise OSError("Cannot open a notes entry")
        try:
            attrs = (wt.DWORD * 2)()  # FileAttributeTagInfo
            if not inspect_handle(handle, 9, attrs, ctypes.sizeof(attrs)):
                raise OSError("Cannot identify a notes entry")
            if attrs[0] & stat.FILE_ATTRIBUTE_REPARSE_POINT:
                raise OSError("Reparse points are excluded")
            if bool(attrs[0] & stat.FILE_ATTRIBUTE_DIRECTORY) != directory:
                raise OSError("Unexpected notes entry type")
            yield path
        finally:
            close(handle)


def open_directory(stack: ExitStack, parent, name: str):
    if os.name == "nt":
        return stack.enter_context(pinned(parent / name, True))
    flag = os.O_DIRECTORY | os.O_RDONLY | os.O_NOFOLLOW
    fd = os.open(name, flag, dir_fd=parent)
    stack.callback(os.close, fd)
    return fd


@contextmanager
def notes_root(path: Path):
    if not path.is_absolute() or len(path.parts) < 2 or ".." in path.parts:
        raise ValueError("Choose an absolute notes directory below a filesystem root")
    if os.name == "nt" and (
        not re.fullmatch("[A-Za-z]:", path.drive)
        or any(":" in part or part.endswith((" ", ".")) for part in path.parts[1:])
    ):
        raise ValueError("Choose a native drive directory without special path components")
    with ExitStack() as stack:
        if os.name == "nt":
            parent = stack.enter_context(pinned(Path(path.anchor), True))
        else:
            parent = open_directory(stack, None, path.anchor)
        for part in path.parts[1:]:
            parent = open_directory(stack, parent, part)
        yield parent


@contextmanager
def open_note(parent, name: str):
    if os.name == "nt":
        with pinned(parent / name, False) as path, path.open("rb") as stream:
            yield stream
    else:
        fd = os.open(name, os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK, dir_fd=parent)
        with os.fdopen(fd, "rb") as stream:
            yield stream


@dataclass
class Budget:
    entries: int = 0
    files: int = 0
    size: int = 0
    lines: int = 0
    truncated: bool = False

    def full(self) -> bool:
        return (self.entries >= MAX_ENTRY_COUNT or self.files >= MAX_FILES
                or self.size >= MAX_TOTAL_BYTES or self.lines >= MAX_LINES)


def documents(parent, budget: Budget, device: int, prefix: str = "", depth: int = 0):
    with os.scandir(parent) as children:
        for entry in children:
            if budget.full():
                budget.truncated = True
                return
            budget.entries += 1
            name = entry.name
            relative = prefix + name
            if name.startswith(".") or not name.isprintable() or len(relative) > 160:
                continue
            if os.name == "nt" and (":" in name or name.endswith((" ", "."))):
                continue
            try:
                info = entry.stat(follow_symlinks=False)
                if stat.S_ISLNK(info.st_mode) or getattr(info, "st_file_attributes", 0) & stat.FILE_ATTRIBUTE_REPARSE_POINT:
                    continue
                if os.name != "nt" and info.st_dev != device:
                    continue
                if stat.S_ISDIR(info.st_mode):
                    if depth >= MAX_DEPTH:
                        budget.truncated = True
                        continue
                    with ExitStack() as stack:
                        folder = open_directory(stack, parent, name)
                        if os.name != "nt" and not os.path.samestat(info, os.fstat(folder)):
                            raise OSError("Directory changed")
                        yield from documents(folder, budget, device, relative + "/", depth + 1)
                elif stat.S_ISREG(info.st_mode) and name.lower().endswith(".md"):
                    budget.files += 1
                    with open_note(parent, name) as stream:
                        current = os.fstat(stream.fileno())
                        if not stat.S_ISREG(current.st_mode) or current.st_nlink != 1:
                            continue
                        if os.name != "nt" and not os.path.samestat(info, current):
                            raise OSError("File changed")
                        if current.st_size > min(MAX_FILE_BYTES, MAX_TOTAL_BYTES - budget.size):
                            budget.truncated = True
                            continue
                        raw = stream.read(current.st_size)
                        budget.size += len(raw)
                    if len(raw) != current.st_size or b"\0" in raw:
                        budget.truncated = True
                        continue
                    yield relative, raw.decode("utf-8-sig")
            except (OSError, UnicodeError):
                budget.truncated = True


def normalize(text: str) -> str:
    return unicodedata.normalize("NFKC", text).casefold()


def keywords(query: str) -> set[str]:
    result = set()
    for word in re.findall(r"[\u3400-\u9fff]+|[a-z0-9_]+", query):
        if word.isascii() or len(word) == 1:
            result.add(word)
        else:
            result.update(word[i:i + 2] for i in range(len(word) - 1))
    return result


def excerpt(line: str, hit: int) -> str:
    start = max(0, hit - 40)
    end = min(len(line), start + MAX_EXCERPT - 2)
    return ("…" if start else "") + line[start:end] + ("…" if end < len(line) else "")


def recall(root, query: str) -> dict:
    phrase = normalize(query.strip())
    terms = keywords(phrase)
    if not terms or len(phrase) > MAX_QUERY:
        raise ValueError("Provide Chinese or English keywords")
    budget = Budget()
    hits = []
    device = os.fstat(root).st_dev if os.name != "nt" else 0
    for name, body in documents(root, budget, device):
        best = None
        for number, line in enumerate(body.splitlines(), 1):
            if budget.lines >= MAX_LINES:
                budget.truncated = True
                break
            budget.lines += 1
            original = line.strip()
            folded = normalize(original)
            positions = [pos for word in terms if (pos := folded.find(word)) >= 0]
            if not positions:
                continue
            exact = folded.find(phrase)
            score = len(positions) + (len(terms) if exact >= 0 else 0)
            if best is None or score > best[0]:
                snippet = excerpt(original, exact if exact >= 0 else min(positions))
                best = score, {"file": name, "line": number, "excerpt": snippet}
        if best:
            hits.append(best)
    hits.sort(key=lambda hit: (-hit[0], hit[1]["file"]))
    return {"matches": [hit for _, hit in hits[:3]], "truncated": budget.truncated or len(hits) > 3}


def serve(root) -> None:
    initialized = ready = False
    inp = sys.stdin.buffer
    while frame := inp.readline(MAX_REQUEST_BYTES + 1):
        if len(frame) > MAX_REQUEST_BYTES:
            while frame and not frame.endswith(b"\n"):
                frame = inp.readline(MAX_REQUEST_BYTES + 1)
            reply(None, error=(-32600, "Request too large"))
            continue
        try:
            request = json.loads(frame.decode("utf-8"))
        except (ValueError, RecursionError):
            reply(None, error=(-32700, "Invalid JSON"))
            continue
        if (not isinstance(request, dict) or request.get("jsonrpc") != "2.0"
                or not isinstance(request.get("method"), str)):
            reply(None, error=(-32600, "Invalid request"))
            continue
        method = request["method"]
        if "id" not in request:
            if initialized and method == "notifications/initialized":
                ready = True
            continue
        key = request["id"]
        params = request.get("params", {})
        if type(key) not in (int, str):
            reply(None, error=(-32600, "Invalid request ID"))
        elif not isinstance(params, dict):
            reply(key, error=(-32602, "Invalid params"))
        elif method == "ping":
            reply(key, {})
        elif method == "initialize" and not initialized:
            initialized = True
            reply(key, {"protocolVersion": PROTOCOL, "capabilities": {"tools": {}},
                        "serverInfo": {"name": "moss-markdown-memory", "version": "1.0.0"}})
        elif not ready:
            reply(key, error=(-32002, "Session not initialized"))
        elif method == "tools/list":
            reply(key, {"tools": [TOOL]})
        elif method == "tools/call":
            args = params.get("arguments")
            if (params.get("name") != TOOL["name"] or not isinstance(args, dict)
                    or set(args) != {"query"} or not isinstance(args["query"], str)
                    or not args["query"].isprintable() or len(args["query"]) > MAX_QUERY):
                reply(key, error=(-32602, "Expected moss_recall with one string query"))
                continue
            try:
                result = recall(root, args["query"])
            except ValueError:
                reply(key, error=(-32602, "Provide 1 to 200 Chinese or English search characters"))
            except OSError:
                reply(key, {"isError": True, "content": [{"type": "text", "text": "Cannot read notes"}]})
            else:
                output = json.dumps(result, ensure_ascii=False, separators=(",", ":"))
                reply(key, {"isError": False, "content": [{"type": "text", "text": output}]})
        else:
            reply(key, error=(-32601, "Method not found"))


def reply(key, result=None, error=None):
    message = {"jsonrpc": "2.0", "id": key}
    if error is not None:
        message["error"] = {"code": error[0], "message": error[1]}
    else:
        message["result"] = result
    sys.stdout.buffer.write(json.dumps(message, separators=(",", ":")).encode("ascii") + b"\n")
    sys.stdout.buffer.flush()


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--notes", required=True, type=Path, help="absolute path of the authorized directory")
    args = parser.parse_args()
    try:
        with notes_root(args.notes) as directory:
            serve(directory)
    except (OSError, ValueError):
        parser.exit(2, "Cannot open authorized notes directory. Use an absolute path without links.\n")
