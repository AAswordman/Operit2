import 'package:operit2/l10n/AppLocalization.dart';
// ignore_for_file: file_names

import 'package:flutter/material.dart';
import 'package:operit2/core/bridge/ProxyCoreRuntimeBridge.dart';
import 'package:operit2/core/proxy/generated/CoreProxyClients.g.dart';
import 'package:operit2/core/proxy/generated/CoreProxyModels.g.dart';
import '../WorkspaceArtifactOwner.dart';
import '../WorkspaceArtifactPicker.dart';

const _coreClients = GeneratedCoreProxyClients(ProxyCoreRuntimeBridge());

/// Distinguishes display targets from native windows in the shared surface inventory.
bool isDeviceDisplaySurface(RuntimeDeviceSurface surface) =>
    surface.windowId == null || surface.windowId!.startsWith('display:');

/// Matches browser process names on Windows and X11 window classes on Linux.
bool isChromiumWindow(RuntimeDeviceSurface surface) =>
    !isDeviceDisplaySurface(surface) &&
    const {
      'chrome',
      'google-chrome',
      'google-chrome-stable',
      'chromium',
      'chromium-browser',
      'chrome for testing',
    }.contains(surface.packageName.trim().toLowerCase());

/// Both the workspace picker and the MOSS sidebar use the same reachable owners.
List<WorkspaceArtifactOwner> deviceSurfaceOwners(
  RuntimeDeviceSpaceTopology topology, {
  required bool browserWindowsOnly,
}) {
  final currentId = topology.currentDeviceId;
  final owners = <WorkspaceArtifactOwner>[
    for (final device in topology.devices)
      if ((device.online || device.deviceId == currentId) &&
          (!browserWindowsOnly ||
              const {'windows', 'linux'}.contains(device.platform.toLowerCase())))
        WorkspaceArtifactOwner.fromDevice(device, currentId),
  ];
  owners.sort((a, b) {
    if (a.isLocal != b.isLocal) return a.isLocal ? -1 : 1;
    return a.deviceName.compareTo(b.deviceName);
  });
  return owners;
}

/// Retains both owner and native target when opening a device interface artifact.
class WorkspaceDeviceSurfaceSelection {
  /// Describes an existing desktop/window without taking ownership of its lifetime.
  const WorkspaceDeviceSurfaceSelection(this.owner, this.surface);

  /// Selects the device's primary screen independently of native window discovery.
  WorkspaceDeviceSurfaceSelection.desktop(this.owner)
    : surface = RuntimeDeviceSurface(
        windowId: null,
        title: AppLocalizationContext
            .current
            .uiWorkspaceDeviceSurfaceContentSelectAction,
        packageName: '',
        active: false,
      );

  final WorkspaceArtifactOwner owner;
  final RuntimeDeviceSurface surface;
}

/// Discovers the desktops and native windows of online device-space members.
Future<WorkspaceDeviceSurfaceSelection?> showWorkspaceDeviceSurfacePicker(
  BuildContext context, {
  GeneratedCoreProxyClients clients = _coreClients,
  bool browserWindowsOnly = false,
}) => showDialog<WorkspaceDeviceSurfaceSelection>(
  context: context,
  builder: (_) => _DeviceSurfacePicker(
    clients: clients,
    browserWindowsOnly: browserWindowsOnly,
  ),
);

/// Lists only explicit windows on the current artifact owner.
Future<RuntimeDeviceSurface?> showWorkspaceDeviceWindowPicker(
  BuildContext context, {
  required String? nodeId,
  required String? windowId,
  GeneratedCoreProxyClients clients = _coreClients,
  bool browserWindowsOnly = false,
}) => showDialog<RuntimeDeviceSurface>(
  context: context,
  builder: (_) => _DeviceWindowPicker(
    clients: clients,
    nodeId: nodeId,
    windowId: windowId,
    browserWindowsOnly: browserWindowsOnly,
  ),
);

/// Lists each attached screen independently on the current artifact owner.
Future<RuntimeDeviceSurface?> showWorkspaceDeviceScreenPicker(
  BuildContext context, {
  required String? nodeId,
  required String? windowId,
  GeneratedCoreProxyClients clients = _coreClients,
}) => showDialog<RuntimeDeviceSurface>(
  context: context,
  builder: (_) => _DeviceWindowPicker(
    clients: clients,
    nodeId: nodeId,
    windowId: windowId,
    screens: true,
  ),
);

class _DeviceSurfacePicker extends StatefulWidget {
  /// Creates an independent device-space discovery lifetime.
  const _DeviceSurfacePicker({
    required this.clients,
    required this.browserWindowsOnly,
  });

  final GeneratedCoreProxyClients clients;
  final bool browserWindowsOnly;

  /// Retains the routed discovery requests until refresh.
  @override
  State<_DeviceSurfacePicker> createState() => _DeviceSurfacePickerState();
}

class _DeviceSurfacePickerState extends State<_DeviceSurfacePicker> {
  late Future<RuntimeDeviceSpaceTopology> _topology;

  /// Starts discovery as soon as the picker opens.
  @override
  void initState() {
    super.initState();
    _reload();
  }

  /// Refreshes reachability and discards the old device window lists.
  void _reload() {
    _topology = widget.clients.server.runtimeRemoteLinkService
        .deviceSpaceTopology();
  }

  /// Keeps each device visible while its own targets are loading.
  @override
  Widget build(BuildContext context) => WorkspaceArtifactPicker(
    title: widget.browserWindowsOnly ? '选择浏览器窗口' : context.l10n.uiWorkspaceDeviceSurfacePickerTitle,
    closeLabel: context.l10n.close,
    onRefresh: () => setState(_reload),
    child: FutureBuilder<RuntimeDeviceSpaceTopology>(
      key: ObjectKey(_topology),
      future: _topology,
      builder: (context, snapshot) {
        if (snapshot.hasError) {
          return WorkspaceArtifactPickerStatus(
            context.l10n.uiWorkspaceDeviceSurfacePickerBuilder,
            error: snapshot.error,
          );
        }
        final topology = snapshot.data;
        if (topology == null) {
          return WorkspaceArtifactPickerStatus(
            context.l10n.uiWorkspaceDeviceSurfacePickerBuilder2,
          );
        }

        final owners = deviceSurfaceOwners(
          topology,
          browserWindowsOnly: widget.browserWindowsOnly,
        );
        if (owners.isEmpty) {
          return WorkspaceArtifactPickerStatus(
            widget.browserWindowsOnly ? '没有在线的 Windows 或 Linux 设备' : context.l10n.uiWorkspaceDeviceSurfacePickerBuilder3,
          );
        }

        return Column(
          spacing: 6,
          children: [
            for (final owner in owners)
              _DeviceGroup(
                key: ValueKey(owner.nodeId),
                owner: owner,
                browserWindowsOnly: widget.browserWindowsOnly,
                loadSurfaces: () => widget
                    .clients
                    .servicesRuntimeDeviceSurfaceService
                    .listDeviceSurfaces(targetNodeId: owner.nodeId),
              ),
          ],
        );
      },
    ),
  );
}

class _DeviceGroup extends StatelessWidget {
  /// Groups a device's primary screen, screen inventory and windows under its identity.
  const _DeviceGroup({
    super.key,
    required this.owner,
    required this.loadSurfaces,
    required this.browserWindowsOnly,
  });

  final WorkspaceArtifactOwner owner;
  final Future<List<RuntimeDeviceSurface>> Function() loadSurfaces;
  final bool browserWindowsOnly;

  /// Returns the exact target and its owner to the workspace.
  void _select(BuildContext context, RuntimeDeviceSurface surface) =>
      Navigator.pop(context, WorkspaceDeviceSurfaceSelection(owner, surface));

  /// Keeps the primary shortcut visible while screen and window inventories load on demand.
  @override
  Widget build(BuildContext context) {
    if (browserWindowsOnly) {
      return WorkspaceArtifactDeviceGroup(
        owner: owner,
        children: [
          _WindowList(
            loadSurfaces: loadSurfaces,
            browserWindowsOnly: true,
            onSelect: (window) => _select(context, window),
          ),
        ],
      );
    }
    final desktop = WorkspaceDeviceSurfaceSelection.desktop(owner);
    return WorkspaceArtifactDeviceGroup(
      owner: owner,
      children: [
        WorkspaceArtifactPrimaryAction(
          icon: Icons.desktop_windows_outlined,
          label: desktop.surface.title,
          onTap: () => Navigator.pop(context, desktop),
        ),
        ExpansionTile(
          shape: const Border(),
          collapsedShape: const Border(),
          leading: const Icon(Icons.monitor_outlined),
          title: Text(context.l10n.uiWorkspaceDeviceSurfacePickerTitle2),
          childrenPadding: const EdgeInsetsDirectional.only(
            start: 12,
            bottom: 4,
          ),
          children: [
            _WindowList(
              loadSurfaces: loadSurfaces,
              screens: true,
              onSelect: (screen) => _select(context, screen),
            ),
          ],
        ),
        ExpansionTile(
          shape: const Border(),
          collapsedShape: const Border(),
          controlAffinity: ListTileControlAffinity.trailing,
          leading: const Icon(Icons.layers_outlined),
          title: Text(context.l10n.uiWorkspaceDeviceSurfacePickerTitle3),
          childrenPadding: const EdgeInsetsDirectional.only(
            start: 12,
            bottom: 4,
          ),
          children: [
            _WindowList(
              loadSurfaces: loadSurfaces,
              onSelect: (window) => _select(context, window),
            ),
          ],
        ),
      ],
    );
  }
}

class _DeviceWindowPicker extends StatefulWidget {
  /// Opens a picker for the current artifact's owner and marks its locked window.
  const _DeviceWindowPicker({
    required this.clients,
    required this.nodeId,
    required this.windowId,
    this.screens = false,
    this.browserWindowsOnly = false,
  });

  final GeneratedCoreProxyClients clients;
  final String? nodeId;
  final String? windowId;
  final bool screens;
  final bool browserWindowsOnly;

  /// Retains one window query per refresh.
  @override
  State<_DeviceWindowPicker> createState() => _DeviceWindowPickerState();
}

class _DeviceWindowPickerState extends State<_DeviceWindowPicker> {
  int _refreshRevision = 0;

  /// Offers exact native window targets for locking.
  @override
  Widget build(BuildContext context) => WorkspaceArtifactPicker(
    title: widget.browserWindowsOnly
        ? '重新选择浏览器窗口'
        : widget.screens
        ? context.l10n.uiWorkspaceDeviceSurfaceContentChild3
        : context.l10n.uiWorkspaceDeviceSurfaceContentChild4,
    closeLabel: context.l10n.close,
    onRefresh: () => setState(() => _refreshRevision++),
    child: _WindowList(
      key: ValueKey(_refreshRevision),
      loadSurfaces: () => widget.clients.servicesRuntimeDeviceSurfaceService
          .listDeviceSurfaces(targetNodeId: widget.nodeId),
      selectedId: widget.windowId,
      screens: widget.screens,
      browserWindowsOnly: widget.browserWindowsOnly,
      onSelect: (window) => Navigator.pop(context, window),
    ),
  );
}

class _WindowList extends StatefulWidget {
  /// Displays the requested screen or window inventory and its discovery state.
  const _WindowList({
    super.key,
    required this.loadSurfaces,
    required this.onSelect,
    this.selectedId,
    this.screens = false,
    this.browserWindowsOnly = false,
  });

  final Future<List<RuntimeDeviceSurface>> Function() loadSurfaces;
  final ValueChanged<RuntimeDeviceSurface> onSelect;
  final String? selectedId;
  final bool screens;
  final bool browserWindowsOnly;

  /// Starts discovery when the user first opens the window list.
  @override
  State<_WindowList> createState() => _WindowListState();
}

class _WindowListState extends State<_WindowList> {
  late final Future<List<RuntimeDeviceSurface>> _surfaces = widget
      .loadSurfaces();

  /// Reports target discovery without affecting the independent primary-screen action.
  @override
  Widget build(BuildContext context) =>
      FutureBuilder<List<RuntimeDeviceSurface>>(
        future: _surfaces,
        builder: (context, snapshot) {
          if (snapshot.hasError) {
            return WorkspaceArtifactPickerStatus(
              widget.screens
                  ? context.l10n.uiWorkspaceDeviceSurfacePickerBuilder4
                  : context.l10n.uiWorkspaceDeviceSurfacePickerBuilder5,
              error: snapshot.error,
            );
          }
          final targets = snapshot.data;
          if (targets == null) {
            return WorkspaceArtifactPickerStatus(
              widget.screens
                  ? context.l10n.uiWorkspaceDeviceSurfacePickerBuilder6
                  : context.l10n.uiWorkspaceDeviceSurfacePickerBuilder7,
            );
          }
          final windows = widget.browserWindowsOnly
              ? targets.where(isChromiumWindow)
              : targets.where(
                  (surface) => isDeviceDisplaySurface(surface) == widget.screens,
                );
          if (windows.isEmpty) {
            return WorkspaceArtifactPickerStatus(
              widget.browserWindowsOnly
                  ? '这台设备没有可用的 Chrome 或 Chromium 窗口'
                  : widget.screens
                  ? context.l10n.uiWorkspaceDeviceSurfacePickerBuilder8
                  : context.l10n.uiWorkspaceDeviceSurfacePickerBuilder9,
            );
          }
          return Column(
            children: [
              for (final window in windows)
                _SurfaceTile(
                  surface: window,
                  selected: window.windowId == widget.selectedId,
                  onTap: () => widget.onSelect(window),
                ),
            ],
          );
        },
      );
}

class _SurfaceTile extends StatelessWidget {
  /// Displays one native target as a single full-row action.
  const _SurfaceTile({
    required this.surface,
    required this.onTap,
    this.selected = false,
  });

  final RuntimeDeviceSurface surface;
  final VoidCallback onTap;
  final bool selected;

  /// Shows an application name when the native window has no title.
  @override
  Widget build(BuildContext context) {
    final title = surface.title.trim();
    final app = surface.packageName.trim();
    final label = title.isNotEmpty
        ? title
        : app.isNotEmpty
        ? app
        : context.l10n.uiWorkspaceDeviceSurfacePickerBuild;
    final subtitle = [
      if (title.isNotEmpty && app.isNotEmpty && app != title) app,
      if (surface.active && !selected)
        context.l10n.uiWorkspaceDeviceSurfacePickerBuild2,
    ].join(' · ');
    return ListTile(
      leading: Icon(
        isDeviceDisplaySurface(surface)
            ? Icons.monitor_outlined
            : Icons.web_asset_outlined,
      ),
      title: Text(label, maxLines: 1, overflow: TextOverflow.ellipsis),
      subtitle: subtitle.isEmpty
          ? null
          : Text(subtitle, maxLines: 1, overflow: TextOverflow.ellipsis),
      selected: selected,
      trailing: selected ? const Icon(Icons.check) : null,
      onTap: onTap,
    );
  }
}
