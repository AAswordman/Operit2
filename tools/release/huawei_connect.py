#!/usr/bin/env python3
"""Upload HarmonyOS bundles and call Connect APIs with local client credentials."""
from __future__ import annotations

import argparse
from concurrent.futures import ThreadPoolExecutor, as_completed
import hashlib
import json
from pathlib import Path
import time
import urllib.error
import urllib.parse
import urllib.request

ROOT = Path(__file__).resolve().parents[2]


# Reads one local JSON configuration document.
def read_json(path: Path) -> dict:
    return json.loads(path.read_text(encoding="utf-8-sig"))


# Stores one JSON receipt without logging credentials or signed URLs.
def write_json(path: Path, value: dict) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(json.dumps(value, ensure_ascii=False, indent=2), encoding="utf-8")


# Sends an HTTPS request and checks HTTP and Connect business results.
def exchange(request: urllib.request.Request) -> dict:
    try:
        with urllib.request.urlopen(request, timeout=180) as response:
            result = json.load(response)
    except urllib.error.HTTPError as error:
        detail = error.read().decode("utf-8", errors="replace")
        raise RuntimeError(f"HTTP {error.code}: {detail[:1500]}") from None
    ret = result.get("ret", {})
    code = ret.get("code", result.get("rtnCode", 0))
    if str(code) != "0":
        raise RuntimeError(f"Connect API rejected request: {json.dumps(result, ensure_ascii=False)}")
    return result


# Authenticates through the API client stored in the ignored secrets directory.
class Connect:
    # Loads the configured app and obtains a server token without browser login.
    def __init__(self, secrets: Path):
        config = read_json(secrets / "config.json")
        credentials = read_json(secrets / config["credentials"])
        self.app_id = config["appId"]
        self.base = f"https://{config['domain']}"
        body = {name: credentials[name] for name in ("client_id", "client_secret")}
        body["grant_type"] = "client_credentials"
        token = exchange(urllib.request.Request(
            self.base + "/api/oauth2/v1/token", json.dumps(body).encode(),
            {"Content-Type": "application/json"}, method="POST",
        ))
        token["expires_at"] = int(time.time()) + int(token["expires_in"])
        write_json(secrets / "token.json", token)
        self.headers = {
            "Authorization": "Bearer " + token["access_token"],
            "client_id": credentials["client_id"],
            "Content-Type": "application/json",
        }

    # Calls a documented Connect endpoint with explicit query and body fields.
    def call(self, method: str, path: str, query: dict | None = None, body: dict | None = None, app_header: bool = False) -> dict:
        if not path.startswith("/api/"):
            raise ValueError("The request path must start with /api/")
        url = self.base + path
        if query:
            url += "?" + urllib.parse.urlencode(query)
        headers = dict(self.headers)
        if app_header:
            headers["appId"] = self.app_id
        return exchange(urllib.request.Request(
            url, json.dumps(body).encode() if body is not None else None, headers, method=method,
        ))

    # Uploads one signed APP in parallel chunks and registers it for testing.
    def upload(self, file: Path, output: Path, workers: int) -> dict:
        file = file.resolve(strict=True)
        if file.suffix != ".app":
            raise ValueError("HarmonyOS distribution uploads require an APP bundle")
        with file.open("rb") as stream:
            checksum = hashlib.file_digest(stream, "sha256").hexdigest()
        receipt_path = output / (file.name + ".upload.json")
        if receipt_path.exists():
            receipt = read_json(receipt_path)
            if receipt["sha256"] != checksum:
                raise RuntimeError("Existing upload receipt belongs to different file bytes")
            print(f"Already registered: {file.name}", flush=True)
            return receipt
        init = self.call("POST", "/api/publish/v2/upload/multipart/init", {
            "appId": self.app_id, "fileName": file.name, "fileType": 1,
            "releaseType": 6, "chineseMainlandFlag": 1,
        })
        object_id, upload_id = init["objectId"], init["nspUploadId"]
        size = file.stat().st_size
        part_size = max(16 * 1024 * 1024, int(init["nspPartMinSize"]))
        if part_size > int(init["nspPartMaxSize"]):
            raise RuntimeError("Configured chunk size exceeds the server limit")
        parts = {f"additionalProp{i + 1}": {"length": min(part_size, size - start)}
                 for i, start in enumerate(range(0, size, part_size))}
        urls = self.call("POST", "/api/publish/v2/upload/multipart/parts",
                         {"objectId": object_id, "nspUploadId": upload_id}, parts)["uploadInfoMap"]

        # Uploads an authenticated byte range without exposing its temporary URL.
        def put_part(index: int, key: str) -> tuple[str, dict]:
            info = urls[key]
            length = parts[key]["length"]
            with file.open("rb") as stream:
                stream.seek(index * part_size)
                data = stream.read(length)
            headers = {k: v for k, v in info["headers"].items() if k.lower() != "host"}
            headers["Content-Length"] = str(length)
            request = urllib.request.Request(info["url"], data, headers, method="PUT")
            try:
                with urllib.request.urlopen(request, timeout=180) as response:
                    response.read()
                    etag = response.headers["ETag"]
            except urllib.error.HTTPError as error:
                raise RuntimeError(f"OBS chunk {index + 1} failed: HTTP {error.code}") from None
            if not etag:
                raise RuntimeError(f"OBS chunk {index + 1} returned no ETag")
            return key, {"partObjectId": info["partObjectId"], "etag": etag}

        completed = {}
        with ThreadPoolExecutor(max_workers=workers) as executor:
            futures = [executor.submit(put_part, index, key) for index, key in enumerate(parts)]
            for future in as_completed(futures):
                key, result = future.result()
                completed[key] = result
                if len(completed) % 4 == 0 or len(completed) == len(parts):
                    print(f"{file.name}: {len(completed)}/{len(parts)} chunks", flush=True)
        self.call("POST", "/api/publish/v2/upload/multipart/compose",
                  {"objectId": object_id, "nspUploadId": upload_id},
                  {key: completed[key] for key in parts})
        write_json(output / (file.name + ".object.json"),
                   {"fileName": file.name, "objectId": object_id, "sha256": checksum})
        registered = self.call("POST", "/api/publish/v2/test/version/pkg", {"appId": self.app_id},
                               {"file": {"fileName": file.name, "objectId": object_id}, "distributeMode": 2})
        receipt = {"file": str(file), "sha256": checksum, "size": size,
                   "objectId": object_id, "registration": registered}
        write_json(receipt_path, receipt)
        print(f"Registered: {file.name}", flush=True)
        return receipt


# Dispatches explicit API requests or concurrent HarmonyOS bundle uploads.
def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--secrets", type=Path, default=ROOT / "tools/release/secrets/huawei-connect")
    parser.add_argument("--output", type=Path, required=True)
    commands = parser.add_subparsers(dest="command", required=True)
    request = commands.add_parser("request")
    request.add_argument("--method", choices=["GET", "POST", "PUT"], default="GET")
    request.add_argument("--path", required=True)
    request.add_argument("--query", default="{}")
    request.add_argument("--body", type=Path)
    request.add_argument("--app-header", action="store_true")
    upload = commands.add_parser("upload")
    upload.add_argument("--file", type=Path, action="append", required=True)
    upload.add_argument("--workers", type=int, choices=range(1, 9), default=4)
    args = parser.parse_args()
    client = Connect(args.secrets.resolve(strict=True))
    if args.command == "request":
        result = client.call(args.method, args.path, json.loads(args.query),
                             read_json(args.body) if args.body else None, args.app_header)
        write_json(args.output, result)
        print("Response saved:", args.output)
    else:
        with ThreadPoolExecutor(max_workers=min(2, len(args.file))) as executor:
            list(executor.map(lambda file: client.upload(file, args.output, args.workers), args.file))


if __name__ == "__main__":
    main()
