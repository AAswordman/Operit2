"""Offline CLI acceptance for MOSS. Every command has a fresh process.
Run with the project Python and an absolute path to a local operit2 binary.
Never uses a developer's live identity, a cloud account or a remote listener.
"""
import argparse
import json
import os
from pathlib import Path
import subprocess
import tempfile
import time
import uuid


def compact(obj):
    return json.dumps(obj, ensure_ascii=False, separators=(",", ":"))


class LocalIdentity:
    def __init__(self, cli: Path, root: Path):
        self.cli = cli
        self.root = root
        self.identity = str(uuid.uuid4())
        self.env = dict(os.environ)
        self.calls = 0
        for name in ("APPDATA", "LOCALAPPDATA", "USERPROFILE", "HOME", "XDG_CONFIG_HOME",
                     "XDG_DATA_HOME", "XDG_STATE_HOME", "XDG_CACHE_HOME"):
            directory = root / name
            directory.mkdir(parents=True)
            self.env[name] = str(directory)
        self.env["OPERIT_GATEWAY_PROFILE"] = compact({
            "runtimeRoot": str(root / "runtime"), "workspaceRoot": str(root / "workspaces"),
            "activeIdentityId": self.identity,
            "identities": [{"id": self.identity, "name": "Moss replay", "createdAt": now_ms()}],
        })
        paths = self.command(["storage", "paths"])
        locations = [Path(v["displayPath"]).resolve() for v in paths["locations"]]
        assert locations and all(p.is_relative_to(root) for p in locations), "Unexpected storage roots"
        assert any(self.identity in p.parts for p in locations), "Unexpected identity"

    def command(self, args, reject=False):
        self.calls += 1
        result = subprocess.run([self.cli, "cli", "--json", *map(str, args)], env=self.env,
                                cwd=self.root, check=False, timeout=90, capture_output=True,
                                stdin=subprocess.DEVNULL,
                                text=True, encoding="utf-8", errors="replace")
        if reject:
            assert result.returncode != 0, (args, result.stdout[-400:])
            assert "panicked" not in result.stderr and result.returncode == 1, (args, result.stderr[-400:])
            error = json.loads(result.stdout)
            assert isinstance(error.get("error"), str) and error["error"].strip(), (args, error)
            return error["error"]
        if result.returncode:
            raise AssertionError((args, result.returncode, result.stderr[-600:], result.stdout[-300:]))
        return json.loads(result.stdout)

    def moss(self, *args, reject=False):
        return self.command(["extension", "moss", *args], reject)

    def interest(self, *args, reject=False):
        return self.moss("interest", *args, reject=reject)


def now_ms():
    return time.time_ns() // 1_000_000


def rules(budget):
    return compact([{"key": "totalCNY", "op": "lt", "value": budget},
                    {"key": "offline", "op": "eq", "value": True}])


def exercise(first: LocalIdentity, second: LocalIdentity):
    run = first.interest
    current = first.moss("inspect")
    assert current["learning"]["master"]
    assert first.moss("explain", "coread")["reason"] == "unbound"
    native = first.moss("explain", "interests")
    assert native["enabled"] and native["localCollection"] and not native["background"]
    assert not first.moss("explain", "toolpkg:non.existing.fixture")["installed"]
    assert first.moss("recall", "窗台剧院")["items"] == []
    first.moss("module", "episodes", "off", "--yes")
    first.moss("recall", "窗台剧院", reject=True)
    first.moss("module", "episodes", "on", "--yes")
    first.moss("learning", "personal", "off", reject=True)
    stopped = first.moss("learning", "personal", "off", "--yes")["learning"]
    assert not stopped["personal"]["enabled"] and stopped["projects"]["enabled"]
    first.moss("learning", "projects", "on", "--yes")
    projects = first.moss("module", "native_memory", "off", "--yes")["learning"]
    assert projects["projects"]["enabled"] and not projects["personal"]["enabled"]
    first.moss("learning", "personal", "on", "--yes")
    resumed = first.moss("module", "native_memory", "on", "--yes")["learning"]
    assert resumed["personal"]["enabled"] and resumed["personal"]["since"] > 0
    assert resumed["projects"]["since"] == projects["projects"]["since"]
    assert second.moss("inspect")["learning"]["personal"]["since"] == 0
    print("PASS permission explanations, disabled recall, independent learning sessions", flush=True)
    assert run("list")["total"] == 0
    create = ["create", "desk", "桌面装置", "等待离线和全套价格", rules(800)]
    run(*create, reject=True)
    one = run(*create, "--yes")
    assert one["scope"] == "local" and one["state"] == "unknown"
    assert second.interest("list")["total"] == 0
    assert run("read", "desk")["version"] == one["version"]
    run("create", "desk", "同名", "同名冲突", rules(500), "--yes", reject=True)
    two = run("revise", "desk", one["version"], "预算收紧", rules(600), "--yes")
    run("pause", "desk", one["version"], "--yes", reject=True)
    run("observe", "desk", two["version"], "F2", "test", '{"offline":1}', "--yes", reject=True)
    run("observe", "desk", two["version"], "F2", "test", '{"partCNY":500}', "--yes", reject=True)
    print("PASS local identities, process restart, versions, typed conditions", flush=True)

    def observe(last, variant, label, facts, *times, reject=False):
        return run("observe", "desk", last["version"], variant, label, compact(facts),
                   *times, "--yes", reject=reject)

    three = observe(two, "F2", "test", {"offline": True})
    four = observe(three, "F1", "shop", {"totalCNY": 540})
    assert four["state"] == "partial"
    five = observe(four, "F2", "shop", {"totalCNY": 600})
    assert five["variants"][1]["state"] == "blocked"
    history = run("review", "desk", "--at", one["decision"]["at"])
    assert history["decision"]["conditions"][0]["value"] == 800
    temporary = run("compare", "desk", compact([{"key": "totalCNY", "op": "lt", "value": 900}]))
    assert temporary["state"] == "met" and not temporary["persisted"]
    assert temporary["standingDecision"]["conditions"][0]["value"] == 600
    assert run("review", "desk")["version"] == five["version"]
    t = now_ms()
    six = observe(five, "F2", "shop", {"totalCNY": 579}, "--at", t)
    assert six["state"] == "met" and six["variants"][1]["checks"][0]["targetMinusValue"] == 21
    late = observe(six, "F2", "shop", {"totalCNY": 990}, "--at", t - 15_000)
    assert late["state"] == "met"
    expired = observe(late, "F2", "archive", {"totalCNY": 700}, "--at", t - 5000, "--expires", t)
    assert expired["state"] == "met"
    conflict = observe(expired, "F2", "receipt", {"totalCNY": 650})
    assert conflict["state"] == "conflict"
    clear = run("withdraw", "desk", conflict["version"], conflict["version"], "--yes")
    removed = run("read", "desk")["history"][0]
    assert clear["state"] == "met" and "withdrawnAt" in removed and "facts" not in removed
    print("PASS timelines, matching variants, strict budget, expiry, withdrawal, conflicts", flush=True)
    first.moss("module", "initiative", "off", "--yes")
    run("offer", "desk", clear["version"], "--yes", reject=True)
    first.moss("module", "initiative", "on", "--yes")
    offer = run("offer", "desk", clear["version"], "--yes")
    run("offer", "desk", offer["version"], "--yes", reject=True)
    duplicate = observe(offer, "F2", "shop", {"totalCNY": 579})
    assert not duplicate["offerable"]
    paused = run("pause", "desk", duplicate["version"], "--yes")
    observe(paused, "F2", "shop", {"totalCNY": 550}, reject=True)
    resumed = run("resume", "desk", paused["version"], "--yes")
    assert resumed["status"] == "active" and not resumed["offerable"]
    first.moss("module", "interests", "off", "--yes")
    run("review", "desk", reject=True)
    assert run("read", "desk")["version"] == resumed["version"]
    canceled = run("cancel", "desk", resumed["version"], "--yes")
    first.moss("module", "interests", "on", "--yes")
    observe(canceled, "F2", "shop", {"totalCNY": 520}, reject=True)
    run("forget", "desk", canceled["version"], "--yes")
    assert run("list")["items"] == []
    recreated = run(*create, "--yes")
    assert recreated["version"] > canceled["version"]
    run("cancel", "desk", one["version"], "--yes", reject=True)
    print("PASS repeat suppression, controls, disabled access, cancellation, permanent erasure", flush=True)


def main():
    p = argparse.ArgumentParser()
    p.add_argument("cli", type=Path)
    args = p.parse_args()
    cli = args.cli.resolve(strict=True)
    with tempfile.TemporaryDirectory(prefix="operit-moss-replay-") as tmp:
        root = Path(tmp).resolve()
        first = LocalIdentity(cli, root / "one")
        second = LocalIdentity(cli, root / "two")
        exercise(first, second)
        print(f"PASS {first.calls + second.calls} CLI processes in two isolated test profiles")


if __name__ == "__main__":
    main()
