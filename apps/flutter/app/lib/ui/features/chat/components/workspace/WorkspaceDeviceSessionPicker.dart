// ignore_for_file: file_names

import 'package:operit2/l10n/legacy_ru_ui.dart';
import 'package:flutter/material.dart';
import 'package:operit2/core/bridge/ProxyCoreRuntimeBridge.dart';
import 'package:operit2/core/browser/BrowserSessions.dart';
import 'package:operit2/core/proxy/generated/CoreProxyClients.g.dart';
import 'package:operit2/core/proxy/generated/CoreProxyModels.g.dart';

import 'WorkspaceArtifactOwner.dart';
import 'WorkspaceArtifactPicker.dart';
import 'terminal/WorkspaceTerminalSessions.dart';

/// Describes a selection without conflating device ownership with session IDs.
class WorkspaceDeviceSessionSelection {
  /// Creates a selection for attaching, creating, or closing one owned session.
  const WorkspaceDeviceSessionSelection({
    required this.owner,
    this.terminal,
    this.browser,
    this.close = false,
  });

  final WorkspaceArtifactOwner owner;
  final RuntimeTerminalSessionInfo? terminal;
  final RuntimeBrowserSessionInfo? browser;
  final bool close;
}

/// Shows online devices immediately and loads each device's sessions independently.
Future<WorkspaceDeviceSessionSelection?> showWorkspaceDeviceSessionPicker(
  BuildContext context, {
  required bool terminal,
  GeneratedCoreProxyClients clients = const GeneratedCoreProxyClients(
    ProxyCoreRuntimeBridge(),
  ),
}) => showDialog<WorkspaceDeviceSessionSelection>(
  context: context,
  builder: (context) =>
      _DeviceSessionPicker(terminal: terminal, clients: clients),
);

class _DeviceSessionPicker extends StatefulWidget {
  /// Creates a device-space session selector for one artifact kind.
  const _DeviceSessionPicker({required this.terminal, required this.clients});

  final bool terminal;
  final GeneratedCoreProxyClients clients;

  /// Creates independent load state for the picker lifetime.
  @override
  State<_DeviceSessionPicker> createState() => _DeviceSessionPickerState();
}

class _DeviceSessionPickerState extends State<_DeviceSessionPicker> {
  late Future<RuntimeDeviceSpaceTopology> _topology;
  final _sessionQueries = <String, Future<List<Object>>>{};

  /// Reads the current online topology when the dropdown is opened.
  @override
  void initState() {
    super.initState();
    _reload();
  }

  /// Fetches a new authoritative topology and new per-device session lists.
  void _reload() {
    _sessionQueries.clear();
    _topology = widget.clients.server.runtimeRemoteLinkService
        .deviceSpaceTopology();
  }

  /// Starts enumeration for every online owner independently of scroll visibility.
  Future<List<Object>> _sessionsFor(WorkspaceArtifactOwner owner) =>
      _sessionQueries.putIfAbsent(
        owner.nodeId,
        () => widget.terminal
            ? WorkspaceTerminalSessions(
                clients: widget.clients,
                targetNodeId: owner.nodeId,
              ).listSessions()
            : BrowserSessions(
                clients: widget.clients,
                targetNodeId: owner.nodeId,
              ).listSessions(),
      );

  /// Presents one device group with its own progress and route errors.
  @override
  Widget build(BuildContext context) => WorkspaceArtifactPicker(
    title: widget.terminal ? ruUiText('添加终端') : ruUiText('添加浏览器页面'),
    closeLabel: ruUiText('关闭'),
    onRefresh: () => setState(_reload),
    child: FutureBuilder<RuntimeDeviceSpaceTopology>(
      key: ObjectKey(_topology),
      future: _topology,
      builder: (context, snapshot) {
        if (snapshot.hasError) {
          return WorkspaceArtifactPickerStatus(
            ruUiText('无法读取设备列表'),
            error: snapshot.error,
          );
        }
        final topology = snapshot.data;
        if (topology == null) {
          return  WorkspaceArtifactPickerStatus(ruUiText('正在查找在线设备…'));
        }
        final devices = topology.devices
            .where(
              (device) =>
                  device.online || device.deviceId == topology.currentDeviceId,
            )
            .toList();
        devices.sort((a, b) {
          final currentId = topology.currentDeviceId;
          final localOrder = (b.deviceId == currentId ? 1 : 0).compareTo(
            a.deviceId == currentId ? 1 : 0,
          );
          return localOrder == 0
              ? a.deviceName.compareTo(b.deviceName)
              : localOrder;
        });
        if (devices.isEmpty) {
          return  WorkspaceArtifactPickerStatus(ruUiText('设备空间暂无在线设备'));
        }
        final owners = devices.map(
          (device) => WorkspaceArtifactOwner.fromDevice(
            device,
            topology.currentDeviceId,
          ),
        );
        return Column(
          spacing: 6,
          children: [
            for (final owner in owners)
              _DeviceSessions(
                key: ValueKey(owner.nodeId),
                owner: owner,
                terminal: widget.terminal,
                sessions: _sessionsFor(owner),
              ),
          ],
        );
      },
    ),
  );
}

class _DeviceSessions extends StatelessWidget {
  /// Associates one device group with its generated routed session client.
  const _DeviceSessions({
    super.key,
    required this.owner,
    required this.terminal,
    required this.sessions,
  });

  final WorkspaceArtifactOwner owner;
  final bool terminal;
  final Future<List<Object>> sessions;

  /// Returns an action retaining the device identity alongside its session metadata.
  void _select(BuildContext context, {Object? session, bool close = false}) =>
      Navigator.pop(
        context,
        WorkspaceDeviceSessionSelection(
          owner: owner,
          terminal: session is RuntimeTerminalSessionInfo ? session : null,
          browser: session is RuntimeBrowserSessionInfo ? session : null,
          close: close,
        ),
      );

  /// Keeps failures visible for their originating device while other devices load.
  @override
  Widget build(BuildContext context) => WorkspaceArtifactDeviceGroup(
    owner: owner,
    children: [
      WorkspaceArtifactPrimaryAction(
        icon: Icons.add,
        label: terminal ? ruUiText('新建终端') : ruUiText('新建页面'),
        onTap: () => _select(context),
      ),
      FutureBuilder<List<Object>>(
        future: sessions,
        builder: (context, snapshot) {
          if (snapshot.hasError) {
            return WorkspaceArtifactPickerStatus(
              ruUiText('无法读取已有会话'),
              error: snapshot.error,
            );
          }
          final available = snapshot.data;
          if (available == null) {
            return  WorkspaceArtifactPickerStatus(ruUiText('正在读取已有会话…'));
          }
          return Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              if (available.isNotEmpty)
                const Divider(height: 1, indent: 12, endIndent: 12),
              for (final session in available)
                ListTile(
                  leading: Icon(terminal ? Icons.terminal : Icons.public),
                  title: Text(
                    switch (session) {
                      RuntimeTerminalSessionInfo s => s.sessionName,
                      RuntimeBrowserSessionInfo s =>
                        s.title.isEmpty ? s.currentUrl : s.title,
                      _ => throw StateError('Unknown session type'),
                    },
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                  ),
                  subtitle: Text(
                    switch (session) {
                      RuntimeTerminalSessionInfo s =>
                        '${s.terminalType} · ${s.workingDir}',
                      RuntimeBrowserSessionInfo s => s.currentUrl,
                      _ => throw StateError('Unknown session type'),
                    },
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                  ),
                  onTap: () => _select(context, session: session),
                  trailing: PopupMenuButton<bool>(
                    tooltip: ruUiText('会话操作'),
                    child: const SizedBox.square(
                      dimension: kMinInteractiveDimension,
                      child: Align(
                        alignment: AlignmentDirectional.centerEnd,
                        child: Icon(Icons.more_horiz),
                      ),
                    ),
                    onSelected: (close) =>
                        _select(context, session: session, close: close),
                    itemBuilder: (context) => [
                      PopupMenuItem(
                        value: true,
                        child: Text(terminal ? ruUiText('结束进程') : ruUiText('关闭页面')),
                      ),
                    ],
                  ),
                ),
            ],
          );
        },
      ),
    ],
  );
}
