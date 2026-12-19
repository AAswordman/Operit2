"""Opt-in real Mac test. Pass a running, idle debug CLI executable and output directory.
Uses the caller's OPERIT_GATEWAY_PROFILE, never opens or clicks a user application.
Do not run concurrent UI automation against the same gateway during the test.
"""
import argparse
import json
import math
import os
import plistlib
import re
import select
import statistics
import subprocess
import tempfile
import time
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path


def require(condition, reason):
    if not condition:
        raise RuntimeError(reason)


def line(child):
    require(select.select([child.stdout], [], [], 5)[0], "target acknowledgement timeout")
    return child.stdout.readline().strip()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("cli", type=Path)
    parser.add_argument("out", type=Path)
    parser.add_argument("--rounds", type=int, default=150)
    parser.add_argument("--switch-every", type=int, default=5, help="rounds per window before switching")
    parser.add_argument("--cold-read", action="store_true", help="read a frame immediately after selection")
    parser.add_argument("--web", action="store_true", help="exercise a DOM button inside WKWebView")
    parser.add_argument("--idle-pointer", action="store_true",
                        help="require an unattended desktop with no pointer events or movement")
    args = parser.parse_args()
    args.out.mkdir(parents=True, exist_ok=False)
    require(args.rounds > 0 and args.switch_every > 0, "rounds and switch interval must be positive")
    interval = args.switch_every
    children = []
    times = {}
    selected = False

    def run(*command):
        call = subprocess.run([args.cli, *command], capture_output=True, text=True, timeout=20)
        if call.returncode:
            raise RuntimeError(f"CLI {call.returncode} {command[:4]} {(call.stderr or call.stdout)[-550:]}")
        return json.JSONDecoder().raw_decode(call.stdout.lstrip())[0]

    def tool(name, **params):
        start = time.monotonic()
        response = run("cli", "--json", "tool", "exec", name, json.dumps(params))
        ms = round((time.monotonic() - start) * 1000, 2)
        label = "release" if name == "focus_window" and not params else name
        if name == "capture_ui_frame":
            label = "full" if params["include_image"] else "sample"
        times.setdefault(label, []).append(ms)
        require(response.get("success"), (name, response.get("error")))
        result = response.get("result") or {}
        return result.get("value", result)

    def launch(folder, width):
        # Launch Services controls activation. Connect two private pipes so the
        # host cannot manufacture the app's receipt and EOF closes the fixture.
        stdin, stdout = folder / f"in-{width}", folder / f"out-{width}"
        for pipe in [stdin, stdout]:
            os.mkfifo(pipe, 0o600)
        writer = os.open(stdin, os.O_RDWR)
        reader = os.open(stdout, os.O_RDWR)
        proc = subprocess.Popen(["/usr/bin/open", "-g", "-n", "-W", "-i", stdin, "-o", stdout,
                                 "-a", folder / "Fixture.app", "--args", "--stress", str(width)])
        proc.stdin = os.fdopen(writer, "w")
        proc.stdout = os.fdopen(reader, "r")
        children.append(proc)
        ready = line(proc)
        require(ready.startswith("ready "), ready)
        proc.target = int(ready.split()[1])
        return proc

    def child(*command):
        proc = subprocess.Popen(command, stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True)
        children.append(proc)
        require(line(proc) == "ready", "fixture failed to start")
        return proc

    def gateway():
        status = run("gateway", "status", "--json")["status"]
        require(status["state"] == "ready" and not status["commands"], "gateway not idle")
        return status["pid"]

    pid = gateway()
    with tempfile.TemporaryDirectory() as directory, (args.out / "rounds.jsonl").open("w") as log:
        folder = Path(directory)
        contents = folder / "Fixture.app" / "Contents"
        (contents / "MacOS").mkdir(parents=True)
        info = contents / "Info.plist"
        info.write_bytes(plistlib.dumps({
            "CFBundleIdentifier": "test.operit.background", "LSUIElement": True,
            "CFBundleExecutable": "fixture", "CFBundlePackageType": "APPL", "CFBundleVersion": "1"
        }))
        for source, binary in [("window", "fixture"), ("observer", "watch")]:
            swift = Path(__file__).parent / "fixtures" / ("macos_ui_" + source + ".swift")
            subprocess.run(["xcrun", "swiftc", *(["-parse-as-library"] if source == "window" else []),
                            *(["-D", "WEB_FIXTURE"] if args.web else []), swift, "-o",
                            (contents / "MacOS" if source == "window" else folder) / binary], check=True)
        subprocess.run(["codesign", "-s", "-", "-f", folder / "Fixture.app"], check=True)
        observer = None
        try:
            widths = [420, 480, 540]
            windows = [launch(folder, w) for w in widths]
            time.sleep(1.5 if args.web else 0.6)
            observer = child(folder / "watch", *(str(w.target) for w in windows))
            inventory = tool("list_windows")["windows"]
            print("fixture inventory", [(w["windowId"], w["isActive"]) for w in inventory
                                        if w.get("title") == "Operit UI test"], flush=True)
            ids = [next(w["windowId"] for w in inventory if w.get("title") == "Operit UI test"
                        and w["windowId"].startswith(str(p.target) + ":") and not w["isActive"]) for p in windows]
            counts = [0] * len(ids)
            previews = set()
            with ThreadPoolExecutor(3) as pool:
                for i in range(args.rounds):
                    j = (i // interval) % len(ids)
                    wid = ids[j]
                    row = dict(round=i+1, window=wid, width=widths[j], time=time.time())
                    try:
                        if i % interval == 0:
                            selected = True
                            tool("focus_window", window_id=wid)
                            if args.cold_read:
                                first = tool("capture_ui_frame", window_id=wid, include_image=False)
                                row["coldMs"] = times["sample"].pop()
                                times.setdefault("first", []).append(row["coldMs"])
                                require(first["sourceWidth"] == widths[j], "wrong initial frame")
                        before = tool("get_page_info")
                        require(before["windowId"] == wid, "unexpected selection")
                        if i % interval == 0:
                            tool("set_input_text", text="check-"+str(i), resource_id="test.input")
                        tool("tap", x=90, y=164)
                        counts[j] += 1
                        row["event"] = line(windows[j])
                        require(row["event"] == f"count {counts[j]} active false", row)
                        full = i % 2 == 0
                        screen = pool.submit(tool, "capture_ui_frame", window_id=wid, include_image=full)
                        page = pool.submit(tool, "get_page_info")
                        current = tool("list_windows")["windows"]
                        entry = next(w for w in current if w["windowId"] == wid)
                        require(not entry["isActive"], "not background")
                        left, top, right, bottom = map(int, re.findall(r"-?\d+", entry["bounds"]))
                        row["displayBounds"] = entry["bounds"]
                        if 0 < right - left <= 280 and 0 < bottom - top <= 216:
                            previews.add(i // interval)
                        frame, info = screen.result(), page.result()
                        require(info["windowId"] == wid, "wrong tree")
                        body = json.dumps(info)
                        row["text"] = "check-" + str(i - i % interval)
                        row.update(countRead=json.dumps("Count " + str(counts[j])) in body,
                                   textRead=json.dumps(row["text"]) in body, truncated=info.get("truncated"),
                                   treeMs=times["get_page_info"][-1])
                        require(frame["sourceWidth"] == widths[j] and bool(frame.get("imageLink")) == full, "wrong image")
                        patch = statistics.median(frame["luma"][y*32+x] for x in range(20,27) for y in range(18,22))
                        row.update(luma=patch, sourceWidth=frame["sourceWidth"], full=full,
                                   imageMs=times["full" if full else "sample"][-1], tapMs=times["tap"][-1])
                        require(patch > 210 if counts[j] % 2 else patch < 45, "stale or blank frame")
                        require(row["countRead"], "wrong count in accessibility tree")
                        require(row["textRead"], "wrong text in accessibility tree")
                        row["ok"] = True
                        if i % 25 == 24:
                            print(i+1, counts, flush=True)
                    except Exception as exc:
                        row["error"] = str(exc)[:300]
                        row["failureTime"] = time.time()
                        try:
                            os.kill(windows[j].target, 0)
                            row["fixtureAlive"] = True
                        except ProcessLookupError:
                            row["fixtureAlive"] = False
                        raise
                    finally:
                        print(json.dumps(row), file=log, flush=True)
        finally:
            try:
                if selected:
                    tool("focus_window")
            finally:
                for p in reversed(children):
                    p.stdin.close()
                    try:
                        p.wait(5)
                    except subprocess.TimeoutExpired:
                        p.kill()
                        p.wait()
                    if p == observer:
                        (args.out / "desktop.log").write_text(p.stdout.read())
                (args.out / "timings.json").write_text(json.dumps(times))
        final_pid = gateway()
        (args.out / "gateway.json").write_text(json.dumps(dict(start=pid, end=final_pid, web=args.web, interval=interval, cold=args.cold_read)))
        require(final_pid == pid, "gateway restarted")
        monitor = (args.out / "desktop.log").read_text()
        print("gateway", pid, "unchanged", monitor)
        require("active 0 aboveFront 0" in monitor and "target true" not in monitor, "target raised")
        print("preview groups", len(previews), "of", math.ceil(args.rounds / interval))
        for name, values in times.items():
            print(name, len(values), "median", statistics.median(values),
                  "p95", sorted(values)[math.ceil(len(values)*.95)-1], "max", max(values))
        require("monitor true" in monitor, "mouse event monitor unavailable")
        if args.idle_pointer:
            require("pointerChanges 0 monitor true zeroPIDEvents 0 nonzeroPIDEvents 0" in monitor,
                    "desktop mouse activity detected, check desktop.log for senders")
        missing = set(range(args.rounds // interval)) - previews
        require(not missing, f"no preview observed for complete groups {sorted(missing)}")


if __name__ == "__main__":
    main()
