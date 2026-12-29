"""Exercise the actual JSON-RPC process against temporary notes only."""
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest


SERVER = Path(__file__).with_name("server.py")
INIT = {
    "jsonrpc": "2.0", "id": 1, "method": "initialize",
    "params": {"protocolVersion": "2024-11-05", "capabilities": {},
               "clientInfo": {"name": "operit-fixture", "version": "1"}},
}
READY = {"jsonrpc": "2.0", "method": "notifications/initialized"}
LIST = {"jsonrpc": "2.0", "id": 2, "method": "tools/list", "params": {}}


def call(query, **extra):
    return {"jsonrpc": "2.0", "id": "call", "method": "tools/call", "params": {
        "name": "moss_recall", "arguments": {"query": query, **extra},
    }}


def process(root, *requests):
    frames = b"".join((json.dumps(req, ensure_ascii=False) + "\n").encode("utf-8") for req in requests)
    return subprocess.run(
        [sys.executable, "-I", "-B", str(SERVER), "--notes", str(root)],
        input=frames, capture_output=True, timeout=20,
    )


def content(reply):
    result = reply["result"]
    assert result["isError"] is False
    assert result["content"][0]["type"] == "text"
    return json.loads(result["content"][0]["text"])


class StdioTests(unittest.TestCase):
    def setUp(self):
        self.sandbox = tempfile.TemporaryDirectory()
        self.addCleanup(self.sandbox.cleanup)
        base = Path(self.sandbox.name).resolve()
        self.root = base / "My 笔记"
        self.root.mkdir()
        self.outside = base / "outside"
        self.outside.mkdir()
        (self.outside / "forbidden.md").write_text("outside_secret", encoding="utf-8")

    def session(self, *requests):
        result = process(self.root, INIT, READY, LIST, *requests)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(result.stderr, b"")
        replies = [json.loads(line) for line in result.stdout.splitlines()]
        self.assertEqual(len(replies), 2 + len(requests))
        self.assertEqual(replies[0]["result"]["protocolVersion"], "2024-11-05")
        self.assertEqual(replies[0]["id"], 1)
        self.assertEqual(replies[1]["id"], 2)
        self.assertEqual([t["name"] for t in replies[1]["result"]["tools"]], ["moss_recall"])
        return replies[2:]

    def test_bilingual_queries_source_lines_and_no_writes(self):
        folder = self.root / "项目"
        folder.mkdir()
        note = folder / "图书.MD"
        text = "# 笔记\n去植物园拍樱花\nUse a Stable Release channel.\n"
        note.write_text(text, encoding="utf-8-sig")
        before = note.read_bytes()
        replies = self.session(call("植物园"), call("stable release"), call("不存在"))
        self.assertEqual(content(replies[0]), {"matches": [
            {"file": "项目/图书.MD", "line": 2, "excerpt": "去植物园拍樱花"}], "truncated": False})
        self.assertEqual(content(replies[1])["matches"][0]["line"], 3)
        self.assertEqual(content(replies[2]), {"matches": [], "truncated": False})
        self.assertEqual(note.read_bytes(), before)
        self.assertEqual(set(self.root.rglob("*")), {folder, note})
        self.assertNotIn(str(self.root), str(replies))

    def test_no_unrequested_paths_or_file_types(self):
        (self.root / "text.txt").write_text("outside_secret")
        (self.root / ".hidden.md").write_text("outside_secret")
        (self.root / ".private").mkdir()
        (self.root / ".private" / "a.md").write_text("outside_secret")
        os.link(self.outside / "forbidden.md", self.root / "linked.md")
        (self.root / "ordinary.md").write_text("visible")
        replies = self.session(call("outside_secret"), call("visible"), call("x", path=str(self.outside)))
        self.assertEqual(content(replies[0])["matches"], [])
        self.assertEqual(content(replies[1])["matches"][0]["file"], "ordinary.md")
        self.assertEqual(replies[2]["error"]["code"], -32602)

    def test_symbolic_links_and_linked_roots_are_not_followed(self):
        try:
            (self.root / "alias.md").symlink_to(self.outside / "forbidden.md")
            (self.root / "alias").symlink_to(self.outside, target_is_directory=True)
        except OSError as exc:
            if os.name == "nt" and exc.winerror == 1314:
                self.skipTest("Windows did not grant symbolic link creation")
            raise
        self.assertEqual(content(self.session(call("outside_secret"))[0])["matches"], [])
        self.assertNotEqual(process(self.root / "alias", INIT).returncode, 0)

    @unittest.skipUnless(os.name == "nt", "NTFS-specific")
    def test_junctions_and_junction_ancestors_are_not_followed(self):
        import _winapi
        (self.outside / "nested").mkdir()
        junction = self.root / "junction"
        _winapi.CreateJunction(str(self.outside), str(junction))
        self.assertEqual(content(self.session(call("outside_secret"))[0])["matches"], [])
        self.assertNotEqual(process(junction, INIT).returncode, 0)
        self.assertNotEqual(process(junction / "nested", INIT).returncode, 0)

    def test_result_and_file_budget(self):
        for i in range(5):
            (self.root / f"{i}.md").write_text("a" * 900 + "查询目标" + "b" * 800, encoding="utf-8")
        (self.root / "large.md").write_bytes(b"outside_secret" + b"x" * (256 * 1024))
        (self.root / "binary.md").write_bytes(b"outside_secret\x00binary")
        (self.root / "invalid.md").write_bytes(b"outside_secret\xff")
        replies = self.session(call("查询目标"), call("outside_secret"))
        result = content(replies[0])
        self.assertTrue(result["truncated"])
        self.assertEqual(len(result["matches"]), 3)
        for match in result["matches"]:
            self.assertLessEqual(len(match["excerpt"]), 132)
            self.assertIn("查询目标", match["excerpt"])
        self.assertEqual(content(replies[1]), {"matches": [], "truncated": True})

    def test_directory_budget(self):
        for i in range(260):
            (self.root / f"{i}.md").write_text("empty")
        self.assertEqual(content(self.session(call("absent"))[0]), {"matches": [], "truncated": True})

    def test_invalid_root_and_session_boundaries(self):
        for root in (self.root.anchor, self.root / ".." / "outside", "relative"):
            self.assertNotEqual(process(root, INIT).returncode, 0)
        early = process(self.root, INIT, call("visible"))
        self.assertEqual(json.loads(early.stdout.splitlines()[1])["error"]["code"], -32002)
        wrong = call("query")
        wrong["params"]["name"] = "save"
        for reply in self.session(call(" "), call("x" * 201), call("x\ny"), wrong):
            self.assertEqual(reply["error"]["code"], -32602)


if __name__ == "__main__":
    unittest.main(verbosity=2)
