# Operit2 Flutter app

All platforms use [AAswordman/flutter-ohos](https://github.com/AAswordman/flutter-ohos)
release **3.41.10-ohos-0.0.2-beta.operit.25.10**, pinned in [`.fvmrc`](.fvmrc). The release source and its Windows
engine archives share this version. FVM installs the fork at `.fvm/flutter_sdk`.

Run Flutter and Dart commands through FVM from `apps/flutter/app`:

```powershell
fvm install --skip-pub-get
fvm flutter precache --web --ohos
fvm flutter pub get
fvm flutter analyze
fvm flutter run
```

Configure the IDE Flutter SDK path to `.fvm/flutter_sdk`.
The build scripts use this same SDK for every platform, including OpenHarmony.

## Minimal mode

Enable **Settings → Global Behavior Settings → Chat layout → Minimal mode** to keep
thinking, searches and tool calls in one collapsed row per assistant reply.
Tap the row to reveal the steps in their original positions. New steps respect
that choice while the reply streams. Failed calls are counted on the row.
The separate thinking visibility setting still applies. Switching modes
changes how existing and live messages are displayed without editing history.

## Web debugging

`web_dev_config.yaml` configures Flutter's native Web development server with
cross-origin isolation headers for local threaded STT/TTS. Run
`fvm flutter run -d edge` or `fvm flutter run -d chrome` directly, or select
`Operit2: Web (isolated)` in VS Code. The development origin is
`http://127.0.0.1:4835`; no separate proxy process is needed.
See `web/README.md` for deployment requirements.

## MOSS

On each device, the welcome page starts with **This device only**. Pick
**Multiple devices** to select individual paired devices. Tap a feature for
details and **Next** to continue. Reopen **Devices for MOSS** in the sidebar
to edit the selection. The devices around the edges are decorative.
The list below shows the actual devices in your Space. Your selection limits
new tasks and ordinary tool calls originating on this device. It does not
turn off Space synchronization or move existing tasks.

Choose a name, a personality and a greeting, or skip this step to keep the
existing profile. The sample chat runs locally. Review the chat model, tool
access, optional background device and memory settings before selecting
**Start using MOSS**. Back keeps your edits. Selecting a model affects only
MOSS. The provider manager edits app-wide settings separately.

Reopen **Working together** to edit the profile. The persona appears in Growth.
Names, greetings and collaboration notes are private to MOSS. The greeting
appears only in an empty conversation and does not become a chat message.

The sidebar keeps one conversation, search, tasks, results and the browser.
The sidebar initially shows up to four runs, with requests for your input
first. Select **+N** to expand the list. Select a
run to inspect the exact occurrence. The composer also shows a compact task
shortcut while work is active. Growth history is available inside Memory.
Select the portrait or name to open the dashboard. Review each generated
motion before applying it. Generating motion from a picture sends the
picture to both the vision model and the selected media provider.
The top-right menu includes
search, favorites, device management and **Review setup**.

MOSS has its own message bubbles and composer. Switching back to the workspace
preserves its appearance settings. Time labels mark the first visible history
entry, a new day or a gap of at least 30 minutes. Long-press or right-click a
reply and open **Message Details** to see model, token, cache and timing details.
Select a file name to open it, or expand the arrow for download and sharing.
Expanding the card does not fetch file contents.

**Results** pages through file references on selected MOSS replies. Open a
file to retrieve it from its source. Saving and sharing use the same version
and access checks as chat cards. A file path mentioned in prose is excluded.

The default memory list shows active notes. A direct preference can take
effect immediately. Automatic learning requires two successful multi-step
runs for a reusable experience and three across at least two UTC dates for
a skill, within 30 days. Unconfirmed observations stay out of prompts and
growth history. Search or open a category to inspect them.

The browser strip opens a live preview while its device is online. Saved
screenshots and reports have separate actions to open and share the file.
Use the [Chrome extension](../../chrome/moss/README.md) to share a specific
existing tab by clicking its Chrome toolbar icon. The extension shows page
status and activity, and the shared conversation lives in the Operit app.
MOSS message details show usage accumulated across all model calls in a turn.

### Query a service on another device

For example, bind the [read-only Markdown service](../../../plugins/packages/examples/moss_markdown_memory/)
on the computer that holds your notes. On your phone, enable the same
extension, choose that computer and leave **Do not host here** selected.
Save the selection. **Check devices** inspects the service's tools. **Query**
sends a search to one device. Check the source on the result before using
it in a conversation. A chat request may send the returned excerpts to the model.

Both devices need compatible Core protocol versions and an authorized
Space connection. No reciprocal MOSS device selection is required. If a
specific device is offline, the query stays bound to it.
