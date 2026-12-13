# HarmonyOS Connect API

`huawei_connect.py` uses Python's standard library and a developer-level Huawei
API client. Run it with the repository virtual environment. It does not need
browser login or the separate `connect-api-cli` package.

## Credentials

Keep credentials in `tools/release/secrets/huawei-connect/`, which Git ignores.
`api-client.json` is the downloaded credential containing `client_id` and
`client_secret`. Never copy these values into scripts, command arguments or logs.
`token.json` is generated there when a command obtains an access token.

`config.json` selects the application:

```json
{
  "appId": "YOUR_APP_ID",
  "projectId": "YOUR_PROJECT_ID",
  "domain": "connect-api.cloud.huawei.com",
  "credentials": "api-client.json"
}
```

The API client needs the APP administrator role for uploads and test releases.

## Upload

Pass signed Huawei APP bundles, rather than OpenHarmony HAPs. The outer APP and
its embedded HAP must use the Huawei distribution certificate and profile.
Preserve the HAP's standard ZIP format when repackaging device declarations;
forcing ZIP64 for its ordinary entries causes the platform to reject parsing.

```powershell
.venv/Scripts/python.exe tools/release/huawei_connect.py --output <receipt-directory> upload --file <arm64.app> --file <x64.app> --workers 4
```

Both files upload concurrently, with four concurrent chunks per file. Receipts
contain the package ID returned by registration. Reusing a receipt directory
skips an identical registered file; different file bytes require a new receipt
directory. An upload receipt does not imply package validation or review passed.

## Test release

Use `request` for explicit Connect API calls. `--query` accepts a JSON object;
`--body` reads a JSON file; `--app-header` supplies the configured application ID
in the request header. Responses are saved to `--output`.

The invitation-test sequence is:

1. Query `/api/publish/v3/package/compile/status` with `appId` and `pkgIds`.
   Wait until every selected package has `successStatus: 0`; `1` means processing.
2. Query `/api/publish/v3/version/brief-info/list` and reuse the intended draft.
3. Update `/api/publish/v2/test/app/version` with the draft `versionId`, chosen
   `pkgId`, supported devices, future test interval and existing test groups.
4. Query `/api/publish/v3/app-info` with `releaseType: 6` and `versionId` to check
   the selected version, devices and groups before submitting.
5. POST `/api/publish/v2/test/app/version/submit` with the `versionId`.
6. Read application information again: `releaseState: 12` is pre-review, `4` is
   review, and `0` is testing. Only the last state confirms distribution is live.

The tool never submits a version merely because an upload completed.
