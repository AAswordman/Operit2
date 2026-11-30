# Operit2 Debug

Keep the installed Operit2 app and launch **Operit2 Debug** from your checkout.
The Debug app has its own default data, settings and device identity. It can
join a device space as a separate device. The in-app release updater is disabled
in Debug builds.

Run Flutter commands from `apps/flutter/app` with the pinned FVM SDK. In VS
Code, use **Operit2 Debug** with the selected native device, or **Operit2 Debug:
Web (isolated)** for Edge. Profile and Release builds use the production app
identity on Android, iOS, Windows, macOS and Linux.

| Platform | Debug entry point | Identity and storage |
| --- | --- | --- |
| Android | `fvm flutter run -d <device-id>` or `fvm flutter build apk --debug` | `app.operit.debug` with a separate Android sandbox and `app.operit.accessibility.debug` companion |
| iOS | `fvm flutter run -d <device-id>` | `app.operit.debug` by default, with a matching share extension and app group |
| Windows | `fvm flutter run -d windows` | `%APPDATA%\Operit2 Debug`, separate shortcuts, notifications and the `operit2-debug:` protocol |
| macOS | `fvm flutter run -d macos` | `Operit2 Debug.app`, `com.ai.assistance.operit2.debug` and its own Application Support and Keychain entries |
| Linux | `fvm flutter run -d linux` | `com.ai.assistance.operit2.debug`, a separate `operit2-debug` data directory, secrets and D-Bus activation |
| OpenHarmony | `build_flutter_ohos.py --debug-variant` | `app.operit.mobile.debug`, its own app sandbox and private terminal package |
| Web | `fvm flutter run -d edge` or `fvm flutter run -d web-server` | Debug runs on `http://127.0.0.1:4835` by default, with browser storage and install scope isolated by origin |

On Windows and Linux, keep the Debug bundle in its own directory. Flutter runs
the `operit2-cli` executable from its Debug output directory. To connect a local
Plugin SDK client to an already running Debug app on desktop, start the client
with `OPERIT_PLUGIN_SDK_INSTANCE=debug` in its environment.

## iOS developer signing

For a physical device, create the ignored `apps/flutter/app/ios/Flutter/DebugSigning.local.xcconfig`
with your Apple development team and an available base bundle ID.

```xcconfig
OPERIT_DEBUG_DEVELOPMENT_TEAM = YOURTEAMID
OPERIT_DEBUG_BUNDLE_ID = app.example.operit.debug
```

The share extension uses `<bundle-id>.ShareExtension` and both targets use
`group.<bundle-id>.incoming`. Enable that App Group for the two App IDs in your
Apple developer account. The simulator does not require a development team.

## OpenHarmony developer signing

Run the build script from the repository root with the existing OpenHarmony SDK
and native assets. Supply a local signing properties file for an installable HAP.

```powershell
.venv/Scripts/python.exe tools/build_scripts/build_flutter_ohos.py --debug-variant --debug-signing-properties <path>
```

The properties file takes `OHOS_APP_STORE_FILE`, `OHOS_APP_STORE_PASSWORD`,
`OHOS_APP_KEY_ALIAS`, `OHOS_APP_KEY_PASSWORD`, `OHOS_APP_CERT_FILE`, and
`OHOS_PROFILE_FILE`. Use a signed developer provision profile (`.p7b`) for
`app.operit.mobile.debug` and your test device. Relative file paths resolve
against the properties file. Without signing properties the script emits an
unsigned Debug HAP. The signed HAP can be installed with `hdc install` and opened
as **Operit2 Debug**, then attached to with `fvm flutter attach -d <device-id>`.

The Flutter product is `operitDebug`. For a local SDK signing setup that can
build and install this product directly, select `--flavor operitDebug --debug`
and the same architecture used to prepare the native dependencies.

## Web origin

Host any shared development copy on a separate origin and use the same
cross-origin isolation headers as the local server. Browser storage and locks
are scoped to the origin, so a different path on the production host shares
production storage.
