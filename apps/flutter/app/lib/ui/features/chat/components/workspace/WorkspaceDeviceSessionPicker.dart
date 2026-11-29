// ignore_for_file: file_names

import 'package:flutter/material.dart';
import 'package:operit2/core/bridge/ProxyCoreRuntimeBridge.dart';
import 'package:operit2/core/browser/BrowserSessions.dart';
import 'package:operit2/core/proxy/generated/CoreProxyClients.g.dart';
import 'package:operit2/core/proxy/generated/CoreProxyModels.g.dart';

import 'WorkspaceArtifactOwner.dart';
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
  Widget build(BuildContext context) => AlertDialog(
    title: Text(widget.terminal ? '设备空间终端' : '设备空间浏览器'),
    content: SizedBox(
      width: 560,
      height: 440,
      child: FutureBuilder<RuntimeDeviceSpaceTopology>(
        future: _topology,
        builder: (context, snapshot) {
          if (snapshot.hasError) return SelectableText('${snapshot.error}');
          final topology = snapshot.data;
          if (topology == null) {
            return const Center(child: CircularProgressIndicator());
          }
          final devices = topology.devices
              .where(
                (device) =>
                    device.online ||
                    device.deviceId == topology.currentDeviceId,
              )
              .toList();
          devices.sort((a, b) {
            if (a.deviceId == topology.currentDeviceId) return -1;
            if (b.deviceId == topology.currentDeviceId) return 1;
            return a.deviceName.compareTo(b.deviceName);
          });
          return SingleChildScrollView(
            child: Column(
              children: [
                for (final device in devices)
                  _DeviceSessions(
                    key: ValueKey((_topology, device.deviceId)),
                    owner: WorkspaceArtifactOwner.fromDevice(
                      device,
                      topology.currentDeviceId,
                    ),
                    terminal: widget.terminal,
                    sessions: _sessionsFor(
                      WorkspaceArtifactOwner.fromDevice(
                        device,
                        topology.currentDeviceId,
                      ),
                    ),
                  ),
              ],
            ),
          );
        },
      ),
    ),
    actions: [
      TextButton(onPressed: () => setState(_reload), child: const Text('刷新')),
      TextButton(
        onPressed: () => Navigator.pop(context),
        child: const Text('关闭'),
      ),
    ],
  );
}

class _DeviceSessions extends StatefulWidget {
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

  /// Creates one independent device query.
  @override
  State<_DeviceSessions> createState() => _DeviceSessionsState();
}

class _DeviceSessionsState extends State<_DeviceSessions> {
  /// Returns an action retaining the device identity alongside its session metadata.
  void _select({Object? session, bool close = false}) => Navigator.pop(
    context,
    WorkspaceDeviceSessionSelection(
      owner: widget.owner,
      terminal: session is RuntimeTerminalSessionInfo ? session : null,
      browser: session is RuntimeBrowserSessionInfo ? session : null,
      close: close,
    ),
  );

  /// Keeps failures visible for their originating device while other devices load.
  @override
  Widget build(BuildContext context) => Column(
    crossAxisAlignment: CrossAxisAlignment.start,
    children: [
      ListTile(
        contentPadding: EdgeInsets.zero,
        title: Text(widget.owner.label),
        trailing: TextButton.icon(
          onPressed: _select,
          icon: const Icon(Icons.add, size: 18),
          label: Text(widget.terminal ? '新建终端' : '新建页面'),
        ),
      ),
      FutureBuilder<List<Object>>(
        future: widget.sessions,
        builder: (context, snapshot) {
          if (snapshot.hasError) return SelectableText('${snapshot.error}');
          final sessions = snapshot.data;
          if (sessions == null) return const LinearProgressIndicator();
          if (sessions.isEmpty) {
            return const Padding(
              padding: EdgeInsets.only(bottom: 12),
              child: Text('暂无会话'),
            );
          }
          return Column(
            children: [
              for (final session in sessions)
                ListTile(
                  leading: Icon(
                    widget.terminal ? Icons.terminal : Icons.public,
                  ),
                  title: Text(switch (session) {
                    RuntimeTerminalSessionInfo s => s.sessionName,
                    RuntimeBrowserSessionInfo s =>
                      s.title.isEmpty ? s.currentUrl : s.title,
                    _ => throw StateError('Unknown session type'),
                  }),
                  subtitle: Text(
                    switch (session) {
                      RuntimeTerminalSessionInfo s =>
                        '${s.terminalType} · ${s.workingDir}',
                      RuntimeBrowserSessionInfo s => s.currentUrl,
                      _ => throw StateError('Unknown session type'),
                    },
                    maxLines: 2,
                    overflow: TextOverflow.ellipsis,
                  ),
                  onTap: () => _select(session: session),
                  trailing: IconButton(
                    tooltip: widget.terminal ? '结束进程' : '关闭会话',
                    icon: Icon(
                      widget.terminal
                          ? Icons.stop_circle_outlined
                          : Icons.close,
                    ),
                    onPressed: () => _select(session: session, close: true),
                  ),
                ),
            ],
          );
        },
      ),
      const Divider(),
    ],
  );
}
