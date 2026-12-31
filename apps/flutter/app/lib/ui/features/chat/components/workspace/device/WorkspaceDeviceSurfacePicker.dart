import 'package:operit2/l10n/AppLocalization.dart';
// ignore_for_file: file_names

import 'package:flutter/material.dart';
import 'package:operit2/core/bridge/ProxyCoreRuntimeBridge.dart';
import 'package:operit2/core/proxy/generated/CoreProxyClients.g.dart';
import 'package:operit2/core/proxy/generated/CoreProxyModels.g.dart';
import '../WorkspaceArtifactOwner.dart';
import '../WorkspaceArtifactPicker.dart';

import 'package:operit_ui/operit_ui.dart' show showOperitDialog;

const _coreClients = GeneratedCoreProxyClients(ProxyCoreRuntimeBridge());

/// Distinguishes display targets from native windows in the shared surface inventory.
bool isDeviceDisplaySurface(RuntimeDeviceSurface surface) =>
    surface.windowId == null || surface.windowId!.startsWith('display:');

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
}) => showOperitDialog<WorkspaceDeviceSurfaceSelection>(
  context: context,
  builder: (_) => _DeviceSurfacePicker(clients: clients),
);

/// Lists only explicit windows on the current artifact owner.
Future<RuntimeDeviceSurface?> showWorkspaceDeviceWindowPicker(
  BuildContext context, {
  required String? nodeId,
  required String? windowId,
  GeneratedCoreProxyClients clients = _coreClients,
}) => showOperitDialog<RuntimeDeviceSurface>(
  context: context,
  builder: (_) =>
      _DeviceWindowPicker(clients: clients, nodeId: nodeId, windowId: windowId),
);

/// Lists each attached screen independently on the current artifact owner.
Future<RuntimeDeviceSurface?> showWorkspaceDeviceScreenPicker(
  BuildContext context, {
  required String? nodeId,
  required String? windowId,
  GeneratedCoreProxyClients clients = _coreClients,
}) => showOperitDialog<RuntimeDeviceSurface>(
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
  const _DeviceSurfacePicker({required this.clients});

  final GeneratedCoreProxyClients clients;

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
    title: context.l10n.uiWorkspaceDeviceSurfacePickerTitle,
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

        final currentId = topology.currentDeviceId;
        final devices =
            topology.devices
                .where(
                  (device) => device.online || device.deviceId == currentId,
                )
                .toList()
              ..sort((a, b) {
                final localOrder = (b.deviceId == currentId ? 1 : 0).compareTo(
                  a.deviceId == currentId ? 1 : 0,
                );
                return localOrder == 0
                    ? a.deviceName.compareTo(b.deviceName)
                    : localOrder;
              });
        if (devices.isEmpty) {
          return WorkspaceArtifactPickerStatus(
            context.l10n.uiWorkspaceDeviceSurfacePickerBuilder3,
          );
        }

        return Column(
          spacing: 6,
          children: [
            for (final device in devices)
              _DeviceGroup(
                key: ValueKey(device.deviceId),
                owner: WorkspaceArtifactOwner.fromDevice(device, currentId),
                loadSurfaces: () => widget
                    .clients
                    .servicesRuntimeDeviceSurfaceService
                    .listDeviceSurfaces(targetNodeId: device.deviceId),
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
  });

  final WorkspaceArtifactOwner owner;
  final Future<List<RuntimeDeviceSurface>> Function() loadSurfaces;

  /// Returns the exact target and its owner to the workspace.
  void _select(BuildContext context, RuntimeDeviceSurface surface) =>
      Navigator.pop(context, WorkspaceDeviceSurfaceSelection(owner, surface));

  /// Keeps the primary shortcut visible while screen and window inventories load on demand.
  @override
  Widget build(BuildContext context) {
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
  });

  final GeneratedCoreProxyClients clients;
  final String? nodeId;
  final String? windowId;
  final bool screens;

  /// Retains one window query per refresh.
  @override
  State<_DeviceWindowPicker> createState() => _DeviceWindowPickerState();
}

class _DeviceWindowPickerState extends State<_DeviceWindowPicker> {
  int _refreshRevision = 0;

  /// Offers exact native window targets for locking.
  @override
  Widget build(BuildContext context) => WorkspaceArtifactPicker(
    title: widget.screens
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
  });

  final Future<List<RuntimeDeviceSurface>> Function() loadSurfaces;
  final ValueChanged<RuntimeDeviceSurface> onSelect;
  final String? selectedId;
  final bool screens;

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
          final windows = targets.where(
            (surface) => isDeviceDisplaySurface(surface) == widget.screens,
          );
          if (windows.isEmpty) {
            return WorkspaceArtifactPickerStatus(
              widget.screens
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
