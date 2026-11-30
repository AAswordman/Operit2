// ignore_for_file: file_names
import 'package:flutter/material.dart';
import 'package:operit2/core/bridge/ProxyCoreRuntimeBridge.dart';
import 'package:operit2/core/proxy/generated/CoreProxyClients.g.dart';
import 'package:operit2/core/proxy/generated/CoreProxyModels.g.dart';
import '../WorkspaceArtifactOwner.dart';
import '../WorkspaceArtifactPicker.dart';

const _coreClients = GeneratedCoreProxyClients(ProxyCoreRuntimeBridge());

/// Retains both owner and native target when opening a device interface artifact.
class WorkspaceDeviceSurfaceSelection {
  /// Describes an existing desktop/window without taking ownership of its lifetime.
  const WorkspaceDeviceSurfaceSelection(this.owner, this.surface);

  /// Selects the device's primary screen independently of native window discovery.
  const WorkspaceDeviceSurfaceSelection.desktop(this.owner)
    : surface = const RuntimeDeviceSurface(
        windowId: null,
        title: '主屏幕',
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
}) => showDialog<WorkspaceDeviceSurfaceSelection>(
  context: context,
  builder: (_) => _DeviceSurfacePicker(clients: clients),
);

/// Lists only explicit windows on the current artifact owner.
Future<RuntimeDeviceSurface?> showWorkspaceDeviceWindowPicker(
  BuildContext context, {
  required String? nodeId,
  required String? windowId,
  GeneratedCoreProxyClients clients = _coreClients,
}) => showDialog<RuntimeDeviceSurface>(
  context: context,
  builder: (_) =>
      _DeviceWindowPicker(clients: clients, nodeId: nodeId, windowId: windowId),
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
    title: '选择设备界面',
    closeLabel: '关闭',
    onRefresh: () => setState(_reload),
    child: FutureBuilder<RuntimeDeviceSpaceTopology>(
      key: ObjectKey(_topology),
      future: _topology,
      builder: (context, snapshot) {
        if (snapshot.hasError) {
          return WorkspaceArtifactPickerStatus(
            '无法读取设备列表',
            error: snapshot.error,
          );
        }
        final topology = snapshot.data;
        if (topology == null) {
          return const WorkspaceArtifactPickerStatus('正在查找在线设备…');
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
          return const WorkspaceArtifactPickerStatus('设备空间暂无在线设备');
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
  /// Groups a device's desktop and optional window list under its identity.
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

  /// Shows the desktop first and expands native windows only when requested.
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
          controlAffinity: ListTileControlAffinity.trailing,
          leading: const Icon(Icons.layers_outlined),
          title: const Text('选择窗口'),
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
  });

  final GeneratedCoreProxyClients clients;
  final String? nodeId;
  final String? windowId;

  /// Retains one window query per refresh.
  @override
  State<_DeviceWindowPicker> createState() => _DeviceWindowPickerState();
}

class _DeviceWindowPickerState extends State<_DeviceWindowPicker> {
  int _refreshRevision = 0;

  /// Offers exact native window targets for locking.
  @override
  Widget build(BuildContext context) => WorkspaceArtifactPicker(
    title: '锁定窗口',
    closeLabel: '关闭',
    onRefresh: () => setState(() => _refreshRevision++),
    child: _WindowList(
      key: ValueKey(_refreshRevision),
      loadSurfaces: () => widget.clients.servicesRuntimeDeviceSurfaceService
          .listDeviceSurfaces(targetNodeId: widget.nodeId),
      selectedId: widget.windowId,
      onSelect: (window) => Navigator.pop(context, window),
    ),
  );
}

class _WindowList extends StatefulWidget {
  /// Displays native windows and their discovery state in either picker.
  const _WindowList({
    super.key,
    required this.loadSurfaces,
    required this.onSelect,
    this.selectedId,
  });

  final Future<List<RuntimeDeviceSurface>> Function() loadSurfaces;
  final ValueChanged<RuntimeDeviceSurface> onSelect;
  final String? selectedId;

  /// Starts discovery when the user first opens the window list.
  @override
  State<_WindowList> createState() => _WindowListState();
}

class _WindowListState extends State<_WindowList> {
  late final Future<List<RuntimeDeviceSurface>> _surfaces = widget
      .loadSurfaces();

  /// Reports window discovery without affecting the independent desktop action.
  @override
  Widget build(BuildContext context) =>
      FutureBuilder<List<RuntimeDeviceSurface>>(
        future: _surfaces,
        builder: (context, snapshot) {
          if (snapshot.hasError) {
            return WorkspaceArtifactPickerStatus(
              '无法读取窗口列表',
              error: snapshot.error,
            );
          }
          final targets = snapshot.data;
          if (targets == null) {
            return const WorkspaceArtifactPickerStatus('正在读取窗口…');
          }
          final windows = targets.where((surface) => surface.windowId != null);
          if (windows.isEmpty) {
            return const WorkspaceArtifactPickerStatus('这台设备没有可用的窗口');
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
        : '未命名窗口';
    final subtitle = [
      if (title.isNotEmpty && app.isNotEmpty && app != title) app,
      if (surface.active && !selected) '当前窗口',
    ].join(' · ');
    return ListTile(
      leading: const Icon(Icons.web_asset_outlined),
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
