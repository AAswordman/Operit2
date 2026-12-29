"""End-to-end standard-I/O MCP checks on temporary, synthetic notebooks.

The recorder wraps the repository's actual Markdown MCP example. It logs only
business invocations from these fixtures, so probes and extra queries are
distinguishable. Never supply an existing profile or a real notebook directory.
"""
import argparse
import importlib.util
import json
from pathlib import Path
import sys
import tempfile
import time

SERVER = Path(__file__).resolve().parents[2] / "plugins/packages/examples/moss_markdown_memory/server.py"


def serve(notes, journal):
    spec = importlib.util.spec_from_file_location("notebook_example", SERVER)
    module = importlib.util.module_from_spec(spec)
    sys.modules[spec.name] = module
    spec.loader.exec_module(module)
    query = module.recall

    def recorded(root, text):
        with journal.open("a", encoding="utf-8") as f:
            f.write(json.dumps(text) + "\n")
        # Only the isolated revocation fixture creates this gate. Block one
        # in-flight query after dispatch until the test retracts its grant.
        gate = journal.with_suffix(".gate")
        if gate.is_file():
            journal.with_suffix(".started").write_text("received", encoding="ascii")
            deadline = time.monotonic() + 30
            while gate.is_file():
                if time.monotonic() > deadline:
                    raise ValueError("The controlled replay did not release the query.")
                time.sleep(.04)
        return query(root, text)

    module.recall = recorded
    with module.notes_root(notes) as folder:
        module.serve(folder)


def run(cli, root, single):
    from moss_lifecycle_replay import LocalIdentity, compact
    client = LocalIdentity(cli, root / "test")
    servers = {}
    journals = {}
    for name, note in [
        ("books", "纸桥实验 A 方案可以支撑三枚硬币"),
        ("lab", "纸桥实验 B 方案可以支撑六枚硬币"),
        ("diary", "纸桥实验 PRIVATE_DIARY_NEVER_QUERY"),
    ]:
        notes = root / name
        notes.mkdir()
        (notes / "sample.md").write_text(note, encoding="utf-8")
        journals[name] = root / f"{name}.calls"
        servers["test-" + name] = {
            "command": sys.executable,
            "args": ["-I", "-B", str(Path(__file__).resolve()), "--serve", str(notes),
                     str(journals[name])],
            "disabled": False,
        }

    def calls(name):
        journal = journals[name]
        return [json.loads(line) for line in journal.read_text("utf-8").splitlines()] if journal.exists() else []

    assert client.command(["mcp", "import", compact({"mcpServers": servers})])["imported"] == 3
    moss = client.moss
    inspection = moss("inspect")
    assert set(servers).issubset(inspection["servers"]), inspection["servers"]
    local = inspection["nodeId"]
    moss("configure", "moss-memory", "on", "auto", "test-books", "--yes")
    probe = moss("probe", "moss-memory")
    assert any(item["available"] for item in probe["devices"]), probe
    assert not any(calls(k) for k in journals)
    # A fresh WorkspaceWrite test identity has no interactive approver.
    # Probe success must not authorize a business call. The positive test
    # uses a dedicated ephemeral profile, never the developer's policy.
    assert client.command(["approval", "status"])["mode"] == "WorkspaceWrite"
    refusal = moss("query", "moss-memory", "纸桥", reject=True)
    assert "批准" in refusal or "审批" in refusal, refusal
    assert not any(calls(k) for k in journals)
    assert client.command(["approval", "full"])["mode"] == "Full"
    result = moss("query", "moss-memory", "纸桥")
    assert "三枚" in result["text"] and "六枚" not in result["text"], result
    assert calls("books") == ["纸桥"] and not calls("lab") and not calls("diary")
    print("PASS one target for the original connector, zero business calls in probes", flush=True)
    if single:
        return
    for name in journals:
        moss("library", name, "on", local, "test-" + name, "--yes")
    status = moss("explain", "library:books")
    assert "test-books" not in compact(status) and status["foreground"]["querySent"] is False
    assert not calls("lab") and not calls("diary")
    moss("group", "paper", "books,lab", "--yes")
    assert moss("explain", "group:paper")["enabled"] is True
    moss("search", "books,unknown", "纸桥", reject=True)
    moss("search", "books,books", "纸桥", reject=True)
    moss("search", "books,lab", "password: synthetic", reject=True)
    assert calls("books") == ["纸桥"] and not calls("lab") and not calls("diary")
    report = moss("query", "group:paper", "纸桥")
    assert report["complete"] is True and len(report["coverage"]) == 2, report
    assert {x["library"] for x in report["coverage"]} == {"books", "lab"}
    assert all(x["status"] == "answered" for x in report["coverage"]), report
    assert len(report["results"]) == 2 and "六枚" in compact(report) and "三枚" in compact(report)
    assert "PRIVATE_DIARY" not in compact(report)
    assert calls("books") == ["纸桥", "纸桥"] and calls("lab") == ["纸桥"] and not calls("diary")
    print("PASS explicit concurrent search covers exactly two authorized notebooks", flush=True)
    empty = moss("search", "books,lab", "蓝鲸")
    assert empty["complete"] and not empty["results"], empty
    assert all(x["status"] == "empty" for x in empty["coverage"])
    single_report = moss("search", "books", "纸桥")
    assert len(single_report["coverage"]) == 1 and "六枚" not in compact(single_report)
    assert calls("lab") == ["纸桥", "蓝鲸"] and not calls("diary")
    moss("library", "lab", "off", "--yes")
    assert not moss("explain", "group:paper")["enabled"]
    moss("query", "group:paper", "纸桥", reject=True)
    moss("library", "lab", "on", local, "test-diary", "--yes")
    moss("query", "group:paper", "纸桥", reject=True)
    assert not calls("diary")
    moss("group", "paper", "-", "--yes")
    assert not moss("inspect")["libraries"]["groups"]
    print("PASS explicit empty, single source, ineligible rebind, no private notebook queries", flush=True)
    print(f"PASS {client.calls} isolated CLI processes, business calls = "
          f"{ {key:len(calls(key)) for key in journals} }")


def main():
    p = argparse.ArgumentParser()
    p.add_argument("cli", type=Path, nargs="?")
    p.add_argument("--single", action="store_true")
    p.add_argument("--serve", type=Path, nargs=2)
    args = p.parse_args()
    if args.serve:
        serve(*args.serve)
    else:
        if args.cli is None:
            p.error("Supply a local operit2 executable.")
        with tempfile.TemporaryDirectory(prefix="operit-moss-libraries-") as d:
            run(args.cli.resolve(strict=True), Path(d).resolve(), args.single)


if __name__ == "__main__":
    main()
