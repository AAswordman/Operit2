# Operit2 Plugins

This directory contains the Operit2 plugin workspace.

New packages declare `"api_version": "2.0.1"` in `manifest.json` for ToolPkg
and in the `METADATA` root object for standalone scripts. Packages
that omit the field use the `1.0.0` compatibility contract. ToolPkg subpackages
inherit the contract from their container manifest.

The marketplace and local script details display the same API contract for
scripts and ToolPkg. API `2.0.0` and `2.0.1` releases carry an API v2 marker. Publishing
reads the version from the package metadata; unversioned historical releases
are displayed as API `1.0.0`.

Use host APIs such as `Tools.Files` and `Tools.Net` for runtime work. Keep
shell commands and local compilers in the build process unless the plugin
specifically needs an external executable. Document that dependency.

Set `"supported_platforms": ["android", "web"]` at the root of a ToolPkg
`manifest.json` or standalone script `METADATA` to preselect tested platforms
in the publication form. Valid IDs are `android`, `ios`, `ohos` (OpenHarmony),
`windows`, `macos`, `linux` and `web`. Authors may adjust the list for each
release. Selecting **All platforms** checks all seven IDs. Clearing one also
clears the all-platforms selection. The form sends `version.supportedPlatforms` and omits it for
undeclared releases. The latest approved version earns a proportional
recommendation boost of up to 50% across the seven platforms.

- `types/`: TypeScript declarations indexed by the ToolPkg API version, with a README for each version.
- `sdk/`: language clients, native carrier, and runnable SDK examples under `sdk/examples/`.
- `packages/buildin/`: ToolPkg sources that are packaged as built-in plugins.
- `packages/external/`: official bundled ToolPkg sources that are packaged with the app and loaded by the user from "more plugins".
- `packages/examples/`: sample ToolPkg sources for development and manual testing.
- `skills/buildin/`: built-in Skills installed automatically. Skills with `default_visible: true` start visible to AI. Users can change visibility after installation.
- `skills/external/`: official bundled Skill sources that are packaged with the app and imported by runtime features when needed.
- `docs/`: plugin authoring notes.
- `tools/`: development and sync tools.

Import `ComposeDslContext` from the directory matching the plugin's `api_version`.
For `2.0.0` the controller's mutation methods return `void` and `getState()` reads
the latest published snapshot synchronously. In `2.0.1` those commands return promises.

`packages/external/ai_chat_presentation/` provides optional AI Segmented Chat. Users install it from the marketplace's official extensions shelf, enable the package, and turn it on for individual chats. AI chooses message content and segments while the complete conversation remains in a child chat. It is not installed automatically.

`packages/external/proactive_messages/` provides optional AI proactive messages after user inactivity or at regular intervals, with per-chat follow-up limits, random delays and trigger probability. It uses the uniform typed `Tools.Chat.scheduleMessage`, `cancelScheduledMessage` and `listScheduledMessages` APIs; persistence, delivery, notifications and iOS resume reconciliation are owned by the host.

`packages/external/image_workbench/` provides the optional official Image Workbench, available from "more plugins" and disabled by default. It owns the unified image-generation tools and six internal provider adapters.

`packages/buildin/docs_editor/` provides the built-in Office documents editor for DOCX, PPTX and PDF. It is disabled by default and can be enabled in the current space.

`packages/external/permission_overlay/` provides the optional classic tool approval overlay alongside inline chat approvals. Import it from "more plugins", enable it, and use its toolbox page to grant system overlay access where required. See [tool permission presentation](docs/TOOL_PERMISSIONS.md).

`packages/buildin/`, `packages/external/`, and `packages/examples/` use the same source layout. The difference is packaging: `buildin` is loaded as current built-in plugins, `external` is bundled as optional official plugins, while `examples` is kept for development samples.

Bundled Skill sources may include `skill.include.json`. The runtime build script resolves each declared source into the final bundled Skill tree, so shared resources such as `types/` and docs can stay in their canonical locations. PackageBuilder provides VFS entry paths for browsing installed plugins on demand instead of bundling package examples or indexing their archive members.

`skills/buildin/PackageBuilder/` contains the built-in plugin development suite, displayed as “Operit 插件开发套件”. `PackageBuilder` remains its stable skill identity and directory name. It starts hidden from AI; quick plugin creation explicitly enables it. `packages/external/12306.ts` is an optional bundled external plugin, while the built-in `operit_editor` package is enabled by default.

`skills/buildin/pdf/` provides “PDF 阅读与解析” and starts visible to AI. It uses page markers from `read_file` to locate passages and guides visual checks of tables, scans and complex layouts. The workflow draws on [OpenAI's PDF skill](https://github.com/openai/skills/blob/main/skills/.curated/pdf/SKILL.md). Rendering and OCR use local tools available in the workspace.

`skills/buildin/server-connect/` provides “服务器部署与连接”. It is installed with the application and starts visible to AI through its `default_visible: true` metadata. It guides SSH installation, verified downloads of the matching official CLI, persistent gateway startup, pairing and admission of the server into the current device space. Updates preserve the user's visibility switch. Its Python downloader only stages a verified binary; the Skill uses existing terminal tools and shared `link` Core commands for installation and network management.
# Plugin development hot reload

Plugin builds use Corepack 0.34.7 pinned in `tools/package.json`, which supports
the pnpm 12 entry point. The synchronizer installs these build tools through
`npm ci` before starting package jobs. Its child processes use the repository's
Corepack and a versioned cache under `.ci-tools/corepack/`. Build-tool downloads
use the npm registry, including pnpm's signed native executable; globally installed
Corepack and pnpm versions do not select the build toolchain. To provision the
tools explicitly, run `npm ci --prefix plugins/tools` from the repository root.

### Install one development ToolPkg

On Windows, double-click [deploy_ui_automation.cmd](tools/deploy_ui_automation.cmd)
to update UI automation on a USB-connected phone. The script uses the repository
Python environment and adb. Install a Debug host with verified ToolPkg import
once and complete initial setup. Subsequent plugin edits need no APK rebuild.
From the repository root, the equivalent command is

```powershell
.\.venv\Scripts\python.exe plugins/tools/sync_plugin_packages.py --package automatic_ui_base --android
```

Use a package folder name, optionally qualified with `--source buildin`,
`--source external` or `--source examples`. Use `--android SERIAL` for a
specific adb device. The script brings Operit Debug to the foreground and
removes its temporary port forward on exit. If the VM startup log has expired,
restart Debug. For a desktop process, omit `--android` to use Flutter service
discovery or pass `--vm-service` with its private authenticated URL.

Single-package builds use the existing SDK declarations and write to
`plugins/.out/debug/<source>/<package>/`. Core imports the archive through
the normal package installer. Success requires a matching active source path
and exact archive bytes. The override persists across restarts and app updates.
Use the package manager to restore the bundled version. Use `--dry-run` to
inspect the build plan without connecting to a device.

### Synchronize the full catalog

Run `.venv/Scripts/python.exe plugins/tools/sync_plugin_packages.py` for the
full SDK generation, build and package validation workflow. The bulk hot reload
writes the outputs and rescans the catalog. This alone does not establish
ownership for a new override of a bundled plugin. Use `--package` to install
and verify it. Use `--no-hot-reload` to skip remote delivery. Reloading can
discard unsaved plugin UI state.

## Edge hardware integration

See [硬件 ToolPkg 接入](docs/edge-plugin-guide.md) for generic Call / Watch / Push,
`Tools.device(nodeId).Edge` / `Io`, payload limits and device-local interaction.
[Edge responsibilities](../edge/docs/architecture.md) defines Space membership,
device configuration and the boundary between firmware and host processing.
