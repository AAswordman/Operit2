// ignore_for_file: file_names

import 'dart:async';
import 'dart:math' as math;
import 'dart:ui' as ui;

import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart';
import 'package:operit_ui/operit_ui.dart' show OperitFontWeight;

import '../../../../../../core/proxy/generated/CoreProxyModels.g.dart'
    as core_proxy;
import 'package:operit2/l10n/AppLocalization.dart';
import '../../../../../common/components/M3LoadingIndicator.dart';
import '../../../../../common/device/DeviceSphere.dart';
import 'SpaceSyncRouteDetails.dart';
import 'TopBarCapsuleModels.dart';
import 'TopBarDynamicCapsule.dart' show paintRoutingFiberPulse;
import 'TopologyDisclosureRow.dart';

/// Whether the current turn is using the execution device.
bool isChatExecutionActive(core_proxy.InputProcessingState state) {
  return switch (state.tag) {
    'ExecutingTool' ||
    'ToolProgress' ||
    'ProcessingToolResult' ||
    'Receiving' ||
    'Connecting' ||
    'Retrying' ||
    'Processing' ||
    'ExecutingPlan' ||
    'Summarizing' => true,
    _ => false,
  };
}

/// Unified decentralized node and curved optical-fiber routing topology panel.
///
/// Merges device selection, online connectivity, relay prism state, and live
/// execution / handoff telemetry into a single non-redundant visual canvas.
class DecentralizedFiberTopologyPanel extends StatefulWidget {
  const DecentralizedFiberTopologyPanel({
    super.key,
    required this.topology,
    required this.topologyFailed,
    required this.bindingStatus,
    required this.routeFailed,
    required this.processingState,
    required this.switchingDeviceId,
    required this.switchError,
    required this.ownerDeviceId,
    required this.displayMode,
    required this.onDisplayModeCycle,
    required this.canSelectDevice,
    required this.onSelectDevice,
    required this.onAddDevice,
    this.fileActivity,
    this.localSync = const [],
    this.observedSync = const [],
  });

  final core_proxy.RuntimeDeviceSpaceTopology? topology;
  final bool topologyFailed;
  final core_proxy.BindingRouteStatus? bindingStatus;
  final bool routeFailed;
  final core_proxy.InputProcessingState processingState;
  final String? switchingDeviceId;
  final String? switchError;
  final String? ownerDeviceId;
  final NodeLabelDisplayMode displayMode;
  final VoidCallback onDisplayModeCycle;
  final bool Function(core_proxy.RuntimeDeviceSpaceDevice device)
  canSelectDevice;
  final ValueChanged<core_proxy.RuntimeDeviceSpaceDevice> onSelectDevice;
  final VoidCallback onAddDevice;
  final Stream<core_proxy.WorkspaceSyncActivity?>? fileActivity;
  final List<core_proxy.SpaceSyncProgress> localSync;
  final List<core_proxy.SpaceSyncObservation> observedSync;

  @override
  State<DecentralizedFiberTopologyPanel> createState() =>
      _DecentralizedFiberTopologyPanelState();
}

class _DecentralizedFiberTopologyPanelState
    extends State<DecentralizedFiberTopologyPanel>
    with SingleTickerProviderStateMixin {
  late final AnimationController _fiberController;
  Timer? _tickerTimer;
  int _tickerPhase = 0;
  String? _hoveredDeviceId;
  bool _offlineExpanded = false;
  (String, String)? _selectedSync;

  /// Keeps the pair selection stable when either endpoint reports progress.
  (String, String) _pair(String first, String second) =>
      first.compareTo(second) < 0 ? (first, second) : (second, first);

  /// Expands or closes details without switching the execution device.
  void _toggleSync((String, String) pair) =>
      setState(() => _selectedSync = _selectedSync == pair ? null : pair);

  bool get _hasActiveFiberMotion {
    if (widget.switchingDeviceId != null || _hoveredDeviceId != null) {
      return true;
    }
    final status = widget.bindingStatus;
    if (status != null &&
        status.activeNodeId.isNotEmpty &&
        status.activeNodeId != status.ownerNodeId) {
      return true;
    }
    return isChatExecutionActive(widget.processingState);
  }

  @override
  void initState() {
    super.initState();
    _fiberController = AnimationController(
      vsync: this,
      duration: const Duration(milliseconds: 1600),
    );
    _syncTickerTimer();
  }

  @override
  void didUpdateWidget(covariant DecentralizedFiberTopologyPanel oldWidget) {
    super.didUpdateWidget(oldWidget);
    _syncAnimation();
    _syncTickerTimer();
  }

  bool _reduceMotion = false;

  /// Use the same animation preference for topology and sync activity.
  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    _reduceMotion = MediaQuery.disableAnimationsOf(context);
    _syncAnimation();
  }

  /// Keep one clock for the visible fibers, including active sync links.
  void _syncAnimation() {
    final syncing = widget.localSync.any(
      (item) => item.status == core_proxy.SpaceSyncStatus.syncing,
    );
    if (!_reduceMotion && (_hasActiveFiberMotion || syncing)) {
      if (!_fiberController.isAnimating) {
        _fiberController.repeat();
      }
    } else {
      _fiberController.stop();
      _fiberController.value = 0;
    }
  }

  void _syncTickerTimer() {
    final shouldCycle =
        widget.displayMode == NodeLabelDisplayMode.auto &&
        widget.ownerDeviceId != null &&
        isChatExecutionActive(widget.processingState);
    if (shouldCycle) {
      _tickerTimer ??= Timer.periodic(const Duration(milliseconds: 2600), (_) {
        if (!mounted) return;
        setState(() => _tickerPhase = 1 - _tickerPhase);
      });
    } else {
      _tickerTimer?.cancel();
      _tickerTimer = null;
      _tickerPhase = 0;
    }
  }

  @override
  void dispose() {
    _tickerTimer?.cancel();
    _fiberController.dispose();
    super.dispose();
  }

  Color _onlineColor(ColorScheme colors) => colors.brightness == Brightness.dark
      ? Colors.green.shade400
      : Colors.green.shade700;

  bool _isDeviceOnline(core_proxy.RuntimeDeviceSpaceDevice device) {
    final isExec = device.deviceId == widget.ownerDeviceId;
    return isExec
        ? (widget.bindingStatus?.ownerReachable ?? device.online)
        : device.online;
  }

  int _comparePrimaryDevices(
    core_proxy.RuntimeDeviceSpaceDevice a,
    core_proxy.RuntimeDeviceSpaceDevice b,
  ) {
    final aExec = a.deviceId == widget.ownerDeviceId;
    final bExec = b.deviceId == widget.ownerDeviceId;
    if (aExec != bExec) return aExec ? -1 : 1;

    final aSwitch = a.deviceId == widget.switchingDeviceId;
    final bSwitch = b.deviceId == widget.switchingDeviceId;
    if (aSwitch != bSwitch) return aSwitch ? -1 : 1;

    final aOnline = _isDeviceOnline(a);
    final bOnline = _isDeviceOnline(b);
    if (aOnline != bOnline) return aOnline ? -1 : 1;

    final aSelectable = widget.canSelectDevice(a);
    final bSelectable = widget.canSelectDevice(b);
    if (aSelectable != bSelectable) return aSelectable ? -1 : 1;

    final aHops = a.relayHops ?? 0;
    final bHops = b.relayHops ?? 0;
    if (aHops != bHops) return aHops.compareTo(bHops);

    return _compareDeviceNames(a, b);
  }

  int _compareDeviceNames(
    core_proxy.RuntimeDeviceSpaceDevice a,
    core_proxy.RuntimeDeviceSpaceDevice b,
  ) {
    final byName = a.deviceName.toLowerCase().compareTo(
      b.deviceName.toLowerCase(),
    );
    return byName != 0 ? byName : a.deviceId.compareTo(b.deviceId);
  }

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final colors = theme.colorScheme;
    final l10n = context.l10n;
    final topology = widget.topology;
    final ownerInList = topology?.devices.any(
      (device) => device.deviceId == widget.ownerDeviceId,
    );
    final onlineColor = _onlineColor(colors);
    final onlineCount = topology?.devices.where(_isDeviceOnline).length ?? 0;

    return Column(
      mainAxisSize: MainAxisSize.min,
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: <Widget>[
        Row(
          children: <Widget>[
            Expanded(
              child: Row(
                children: <Widget>[
                  Flexible(
                    flex: 3,
                    child: Text(
                      context.l10n.uiDecentralizedFiberTopologyPanelChild,
                      maxLines: 1,
                      overflow: TextOverflow.ellipsis,
                      style: theme.textTheme.labelLarge?.copyWith(
                        fontWeight: OperitFontWeight.bold,
                      ),
                    ),
                  ),
                  if (topology != null &&
                      topology.devices.isNotEmpty) ...<Widget>[
                    const SizedBox(width: 6),
                    Flexible(
                      child: FittedBox(
                        fit: BoxFit.scaleDown,
                        alignment: AlignmentDirectional.centerStart,
                        child: _OnlineSummaryPill(
                          onlineCount: onlineCount,
                          totalCount: topology.devices.length,
                          onlineColor: onlineColor,
                        ),
                      ),
                    ),
                  ],
                ],
              ),
            ),
            const SizedBox(width: 6),
            Flexible(
              flex: 0,
              child: Tooltip(
                message: context.l10n.uiDecentralizedFiberTopologyPanelMessage,
                child: InkWell(
                  onTap: widget.onDisplayModeCycle,
                  borderRadius: BorderRadius.circular(999),
                  child: Container(
                    padding: const EdgeInsets.symmetric(
                      horizontal: 6,
                      vertical: 2,
                    ),
                    decoration: BoxDecoration(
                      color: colors.onSurface.withValues(alpha: 0.06),
                      borderRadius: BorderRadius.circular(999),
                    ),
                    child: Text(
                      switch (widget.displayMode) {
                        NodeLabelDisplayMode.auto =>
                          context.l10n.uiDecentralizedFiberTopologyPanelChild2,
                        NodeLabelDisplayMode.nameOnly =>
                          context.l10n.uiDecentralizedFiberTopologyPanelChild3,
                        NodeLabelDisplayMode.taskOnly =>
                          context.l10n.uiDecentralizedFiberTopologyPanelChild4,
                      },
                      maxLines: 1,
                      overflow: TextOverflow.ellipsis,
                      style: theme.textTheme.labelSmall?.copyWith(
                        fontSize: 10.5,
                        color: colors.onSurfaceVariant,
                      ),
                    ),
                  ),
                ),
              ),
            ),
            IconButton(
              tooltip: context.l10n.deviceSpaceAddDevice,
              onPressed: widget.onAddDevice,
              icon: const Icon(Icons.add_rounded, size: 16),
              color: colors.onSurfaceVariant,
              padding: EdgeInsets.zero,
              constraints: const BoxConstraints(minWidth: 26, minHeight: 26),
              visualDensity: VisualDensity.compact,
            ),
          ],
        ),
        const SizedBox(height: 4),
        if (topology == null)
          Text(
            widget.topologyFailed
                ? l10n.contextStatsDevicesLoadFailed
                : l10n.loading,
            style: widget.topologyFailed
                ? theme.textTheme.bodySmall?.copyWith(color: colors.error)
                : theme.textTheme.bodySmall,
          )
        else
          _buildTopologyCanvas(theme, colors, topology),
        if (widget.ownerDeviceId != null && ownerInList == false) ...<Widget>[
          const SizedBox(height: 6),
          Text(
            context.l10n.uiDecentralizedFiberTopologyPanelChildren,
            style: theme.textTheme.bodySmall?.copyWith(color: colors.error),
          ),
        ],
        if (isChatExecutionActive(widget.processingState)) ...<Widget>[
          const SizedBox(height: 6),
          Text(
            context.l10n.chatDeviceSwitchBusy,
            style: theme.textTheme.bodySmall?.copyWith(
              color: colors.onSurfaceVariant,
            ),
          ),
        ] else if (widget.switchError case final error?) ...<Widget>[
          const SizedBox(height: 6),
          Tooltip(
            message: error,
            child: Text(
              error,
              maxLines: 2,
              overflow: TextOverflow.ellipsis,
              style: theme.textTheme.bodySmall?.copyWith(color: colors.error),
            ),
          ),
        ],
        if (widget.routeFailed) ...<Widget>[
          const SizedBox(height: 6),
          Text(
            context.l10n.uiDecentralizedFiberTopologyPanelChildren2,
            style: theme.textTheme.bodySmall?.copyWith(color: colors.error),
          ),
        ],
      ],
    );
  }

  Widget _buildTopologyCanvas(
    ThemeData theme,
    ColorScheme colors,
    core_proxy.RuntimeDeviceSpaceTopology topology,
  ) {
    final localId = topology.currentDeviceId;
    final l10n = context.l10n;
    final byId = {
      for (final device in topology.devices) device.deviceId: device,
    };
    final localSync = {
      for (final item in widget.localSync)
        if (item.status != core_proxy.SpaceSyncStatus.completed ||
            _selectedSync == _pair(localId, item.peerNodeId))
          item.peerNodeId: SyncRouteProgress(item),
    };
    final observedSync = widget.observedSync.where((item) {
      return byId.containsKey(item.deviceId) &&
          byId.containsKey(item.progress.peerNodeId) &&
          (item.progress.status != core_proxy.SpaceSyncStatus.completed ||
              _selectedSync == _pair(item.deviceId, item.progress.peerNodeId));
    }).toList();
    core_proxy.RuntimeDeviceSpaceDevice? localDevice;
    final remoteDevices = <core_proxy.RuntimeDeviceSpaceDevice>[];
    for (final device in topology.devices) {
      if (device.deviceId == topology.currentDeviceId && localDevice == null) {
        localDevice = device;
      } else {
        remoteDevices.add(device);
      }
    }

    final primaryRemoteDevices = <core_proxy.RuntimeDeviceSpaceDevice>[];
    final offlineRemoteDevices = <core_proxy.RuntimeDeviceSpaceDevice>[];
    for (final device in remoteDevices) {
      final isExec = device.deviceId == widget.ownerDeviceId;
      final isSwitching = device.deviceId == widget.switchingDeviceId;
      if (_isDeviceOnline(device) ||
          isExec ||
          isSwitching ||
          localSync.containsKey(device.deviceId)) {
        primaryRemoteDevices.add(device);
      } else {
        offlineRemoteDevices.add(device);
      }
    }
    primaryRemoteDevices.sort(_comparePrimaryDevices);
    offlineRemoteDevices.sort(_compareDeviceNames);

    if (localDevice == null || remoteDevices.isEmpty) {
      return Column(
        mainAxisSize: MainAxisSize.min,
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: <Widget>[
          if (localDevice != null)
            _buildPeerCapsule(
              device: localDevice,
              isLocal: true,
              isExecuting: localDevice.deviceId == widget.ownerDeviceId,
            )
          else if (primaryRemoteDevices.isNotEmpty)
            for (var i = 0; i < primaryRemoteDevices.length; i++) ...<Widget>[
              if (i > 0) const SizedBox(height: 4),
              _buildPeerCapsule(
                device: primaryRemoteDevices[i],
                isLocal: false,
                isExecuting:
                    primaryRemoteDevices[i].deviceId == widget.ownerDeviceId,
              ),
            ],
          if (offlineRemoteDevices.isNotEmpty) ...<Widget>[
            if (localDevice != null || primaryRemoteDevices.isNotEmpty)
              const SizedBox(height: 6),
            _buildOfflineSection(offlineRemoteDevices),
          ],
        ],
      );
    }

    final local = localDevice;
    final onlineColor = _onlineColor(colors);
    final textDirection = Directionality.of(context);
    final fiberLinks = primaryRemoteDevices
        .map(
          (device) =>
              _resolveFiberSpec(device, localSync[device.deviceId], colors),
        )
        .toList(growable: false);
    final syncMarkers = <int, Widget>{};
    for (var index = 0; index < primaryRemoteDevices.length; index++) {
      final device = primaryRemoteDevices[index];
      if (localSync[device.deviceId] case final progress?) {
        final pair = _pair(localId, device.deviceId);
        syncMarkers[index] = SyncRouteMarker(
          progress: progress,
          label: '${l10n.deviceSpaceLocalDevice} · ${device.deviceName}',
          expanded: _selectedSync == pair,
          onPressed: () => _toggleSync(pair),
        );
      }
    }

    Widget buildMainCanvas() {
      if (primaryRemoteDevices.isEmpty) {
        return Row(
          children: <Widget>[
            _buildLocalOrb(colors, local),
            SizedBox(
              width: 22,
              height: 24,
              child: CustomPaint(
                painter: _IdleStubPainter(
                  color: colors.outlineVariant.withValues(alpha: 0.6),
                  textDirection: textDirection,
                ),
              ),
            ),
            Expanded(
              child: Text(
                context.l10n.uiDecentralizedFiberTopologyPanelChild5,
                maxLines: 1,
                overflow: TextOverflow.ellipsis,
                style: theme.textTheme.bodySmall?.copyWith(
                  fontSize: 11.5,
                  color: colors.onSurfaceVariant,
                ),
              ),
            ),
          ],
        );
      }

      final row = IntrinsicHeight(
        child: Row(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: <Widget>[
            Center(child: _buildLocalOrb(colors, local)),
            SizedBox(
              width: syncMarkers.isEmpty ? 34 : 58,
              child: Stack(
                fit: StackFit.expand,
                children: [
                  AnimatedBuilder(
                    animation: _fiberController,
                    builder: (context, _) => CustomPaint(
                      painter: _CurvedFiberBundlePainter(
                        links: fiberLinks,
                        t: _fiberController.value,
                        primary: colors.primary,
                        secondary: colors.tertiary,
                        onlineColor: onlineColor,
                        errorColor: colors.error,
                        idleColor: colors.onSurface.withValues(alpha: 0.24),
                        cardSurface: colors.surfaceContainer,
                        textDirection: textDirection,
                      ),
                    ),
                  ),
                  if (syncMarkers.isNotEmpty)
                    Positioned.fill(
                      child: CustomMultiChildLayout(
                        delegate: _SyncMarkerLayout(
                          fiberLinks.length,
                          textDirection,
                          syncMarkers.keys.toList(),
                        ),
                        children: [
                          for (final entry in syncMarkers.entries)
                            LayoutId(id: entry.key, child: entry.value),
                        ],
                      ),
                    ),
                ],
              ),
            ),
            Expanded(
              child: Column(
                mainAxisSize: MainAxisSize.min,
                children: <Widget>[
                  for (
                    var i = 0;
                    i < primaryRemoteDevices.length;
                    i++
                  ) ...<Widget>[
                    if (i > 0) const SizedBox(height: 4),
                    _buildPeerCapsule(
                      device: primaryRemoteDevices[i],
                      isLocal: false,
                      isExecuting:
                          primaryRemoteDevices[i].deviceId ==
                          widget.ownerDeviceId,
                    ),
                  ],
                ],
              ),
            ),
          ],
        ),
      );

      if (primaryRemoteDevices.length <= 6) {
        return row;
      }
      return ConstrainedBox(
        constraints: const BoxConstraints(maxHeight: 220),
        child: SingleChildScrollView(primary: false, child: row),
      );
    }

    /// Preserve the filename on narrow menus and expose the complete path on hover.
    Widget fileDescription(core_proxy.WorkspaceSyncActivity activity) {
      final label = activity.applying
          ? l10n.deviceSpaceSyncApplyingPath
          : l10n.deviceSpaceSyncScanningPath;
      return Padding(
        padding: const EdgeInsets.only(top: 10),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            Text(
              label,
              style: theme.textTheme.labelSmall?.copyWith(
                color: colors.onSurfaceVariant,
              ),
            ),
            const SizedBox(height: 4),
            Tooltip(
              message: activity.path,
              child: Semantics(
                label: activity.path,
                child: _MiddleEllipsisText(
                  text: activity.path,
                  style: DefaultTextStyle.of(context).style
                      .merge(theme.textTheme.bodySmall)
                      .copyWith(color: colors.onSurface),
                ),
              ),
            ),
          ],
        ),
      );
    }

    final selected = primaryRemoteDevices
        .where(
          (device) =>
              _selectedSync == _pair(localId, device.deviceId) &&
              localSync.containsKey(device.deviceId),
        )
        .firstOrNull;
    return Column(
      mainAxisSize: MainAxisSize.min,
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: <Widget>[
        Container(
          padding: const EdgeInsets.all(6),
          decoration: BoxDecoration(
            color: colors.onSurface.withValues(alpha: 0.035),
            borderRadius: BorderRadius.circular(11),
            border: Border.all(
              color: colors.outlineVariant.withValues(alpha: 0.5),
            ),
          ),
          child: buildMainCanvas(),
        ),
        // Keep the watch mounted when a link is collapsed or reopened.
        StreamBuilder<core_proxy.WorkspaceSyncActivity?>(
          key: ObjectKey(widget.fileActivity),
          stream: widget.fileActivity,
          builder: (context, snapshot) {
            final activity = snapshot.data;
            if (selected != null) {
              return SpaceSyncRouteDetails(
                progress: localSync[selected.deviceId]!,
                label:
                    '${l10n.deviceSpaceLocalDevice} · ${selected.deviceName}',
                fileActivity: activity == null
                    ? null
                    : fileDescription(activity),
              );
            }
            // Discovery can start before a peer session exists.
            if (localSync.isEmpty && activity != null) {
              return Padding(
                padding: const EdgeInsets.symmetric(horizontal: 12),
                child: fileDescription(activity),
              );
            }
            return const SizedBox.shrink();
          },
        ),
        if (observedSync.isNotEmpty) ...[
          const SizedBox(height: 6),
          Text(
            l10n.deviceSpaceSyncOtherLinks,
            style: theme.textTheme.labelSmall?.copyWith(
              color: colors.onSurfaceVariant,
            ),
          ),
          for (final item in observedSync)
            _buildObservedSync(
              item,
              byId[item.deviceId]!,
              byId[item.progress.peerNodeId]!,
            ),
        ],
        if (offlineRemoteDevices.isNotEmpty) ...<Widget>[
          const SizedBox(height: 6),
          _buildOfflineSection(offlineRemoteDevices),
        ],
      ],
    );
  }

  /// Reports other devices' sync on their own connection rather than a local route.
  Widget _buildObservedSync(
    core_proxy.SpaceSyncObservation item,
    core_proxy.RuntimeDeviceSpaceDevice first,
    core_proxy.RuntimeDeviceSpaceDevice second,
  ) {
    final pair = _pair(first.deviceId, second.deviceId);
    final progress = SyncRouteProgress(
      item.progress,
      remoteError: item.hasError,
    );
    final label = '${first.deviceName} · ${second.deviceName}';
    final expanded = _selectedSync == pair;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Padding(
          padding: const EdgeInsets.only(top: 3),
          child: SyncRouteObservationRow(
            first: first.deviceName,
            second: second.deviceName,
            progress: progress,
            marker: SyncRouteMarker(
              progress: progress,
              label: label,
              expanded: expanded,
              onPressed: () => _toggleSync(pair),
            ),
          ),
        ),
        if (expanded) SpaceSyncRouteDetails(progress: progress, label: label),
      ],
    );
  }

  /// Shows offline devices on demand.
  Widget _buildOfflineSection(
    List<core_proxy.RuntimeDeviceSpaceDevice> offlineDevices,
  ) {
    return Column(
      mainAxisSize: MainAxisSize.min,
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: <Widget>[
        TopologyDisclosureRow(
          label: context.l10n.uiDecentralizedFiberTopologyPanelLabel(
            (offlineDevices.length).toString(),
          ),
          expanded: _offlineExpanded,
          onTap: () => setState(() => _offlineExpanded = !_offlineExpanded),
        ),
        AnimatedSize(
          duration: const Duration(milliseconds: 180),
          curve: Curves.easeOutCubic,
          alignment: Alignment.topCenter,
          child: _offlineExpanded
              ? Padding(
                  padding: const EdgeInsets.only(top: 4),
                  child: ConstrainedBox(
                    constraints: const BoxConstraints(maxHeight: 164),
                    child: SingleChildScrollView(
                      primary: false,
                      child: Column(
                        mainAxisSize: MainAxisSize.min,
                        children: <Widget>[
                          for (
                            var i = 0;
                            i < offlineDevices.length;
                            i++
                          ) ...<Widget>[
                            if (i > 0) const SizedBox(height: 3),
                            _buildPeerCapsule(
                              device: offlineDevices[i],
                              isLocal: false,
                              isExecuting: false,
                            ),
                          ],
                        ],
                      ),
                    ),
                  ),
                )
              : const SizedBox.shrink(),
        ),
      ],
    );
  }

  /// Matches execution and synchronization to the same physical route.
  _FiberLinkSpec _resolveFiberSpec(
    core_proxy.RuntimeDeviceSpaceDevice device,
    SyncRouteProgress? progress,
    ColorScheme colors,
  ) {
    final isExec = device.deviceId == widget.ownerDeviceId;
    final online = _isDeviceOnline(device);
    final isSwitchingTo = widget.switchingDeviceId == device.deviceId;
    final isRouteHandoff =
        isExec &&
        widget.bindingStatus != null &&
        widget.bindingStatus!.activeNodeId.isNotEmpty &&
        widget.bindingStatus!.activeNodeId != widget.bindingStatus!.ownerNodeId;
    final isHovered =
        !isExec &&
        _hoveredDeviceId == device.deviceId &&
        widget.canSelectDevice(device);
    final isRelay = device.relayHops != null && device.relayHops! > 0;

    final FiberLinkState state;
    if (!online) {
      state = FiberLinkState.broken;
    } else if (isSwitchingTo || isRouteHandoff) {
      state = FiberLinkState.handoff;
    } else if (isExec && isChatExecutionActive(widget.processingState)) {
      state = FiberLinkState.bidirectional;
    } else if (isHovered) {
      state = FiberLinkState.preview;
    } else if (isExec) {
      state = FiberLinkState.active;
    } else {
      state = FiberLinkState.idle;
    }

    return _FiberLinkSpec(
      state: state,
      hasRelay: isRelay,
      syncColor: progress?.color(colors),
      syncing: progress?.item.status == core_proxy.SpaceSyncStatus.syncing,
    );
  }

  Widget _buildLocalOrb(
    ColorScheme colors,
    core_proxy.RuntimeDeviceSpaceDevice local,
  ) {
    final isExecuting = local.deviceId == widget.ownerDeviceId;
    final isSwitching = widget.switchingDeviceId == local.deviceId;
    final online = _isDeviceOnline(local);
    final canSelect = widget.canSelectDevice(local);
    final connection = _connectionLabel(local, online);
    final status = <String>[
      context.l10n.settingsWebAccessLocalUrl,
      if (isExecuting)
        context.l10n.uiDecentralizedFiberTopologyPanelBuildLocalOrb,
      if (isSwitching)
        context.l10n.uiDecentralizedFiberTopologyPanelBuildLocalOrb2,
      connection,
    ].join('，');
    final onlineColor = _onlineColor(colors);

    return Semantics(
      container: true,
      label: '${local.deviceName}，$status',
      excludeSemantics: true,
      button: true,
      selected: isExecuting,
      enabled: canSelect,
      onTap: canSelect ? () => widget.onSelectDevice(local) : null,
      child: Tooltip(
        message: context.l10n.uiDecentralizedFiberTopologyPanelMessage2(
          (local.deviceName).toString(),
        ),
        child: MouseRegion(
          onEnter: (_) => _setHovered(local.deviceId),
          onExit: (_) => _clearHovered(local.deviceId),
          child: InkWell(
            onTap: canSelect ? () => widget.onSelectDevice(local) : null,
            borderRadius: BorderRadius.circular(10),
            child: AnimatedContainer(
              duration: const Duration(milliseconds: 200),
              width: 34,
              height: 34,
              decoration: BoxDecoration(
                color: isExecuting
                    ? colors.primary.withValues(alpha: 0.16)
                    : colors.surfaceContainer,
                borderRadius: BorderRadius.circular(10),
                border: Border.all(
                  color: !online
                      ? colors.error
                      : isExecuting
                      ? colors.primary
                      : colors.outlineVariant,
                  width: isExecuting ? 1.5 : 1,
                ),
                boxShadow: isExecuting
                    ? <BoxShadow>[
                        BoxShadow(
                          color: colors.primary.withValues(alpha: 0.24),
                          blurRadius: 8,
                        ),
                      ]
                    : null,
              ),
              child: Stack(
                clipBehavior: Clip.none,
                alignment: Alignment.center,
                children: <Widget>[
                  if (isSwitching)
                    const M3LoadingIndicator(size: 14)
                  else
                    Icon(
                      devicePlatformIcon(local.platform),
                      size: 15,
                      color: isExecuting
                          ? colors.primary
                          : colors.onSurfaceVariant,
                    ),
                  Positioned(
                    right: 2.5,
                    bottom: 2.5,
                    child: Container(
                      width: 7,
                      height: 7,
                      decoration: BoxDecoration(
                        shape: BoxShape.circle,
                        color: !online
                            ? colors.error
                            : isExecuting
                            ? colors.primary
                            : onlineColor,
                        border: Border.all(
                          color: colors.surfaceContainer,
                          width: 1.2,
                        ),
                      ),
                    ),
                  ),
                ],
              ),
            ),
          ),
        ),
      ),
    );
  }

  Widget _buildPeerCapsule({
    required core_proxy.RuntimeDeviceSpaceDevice device,
    required bool isLocal,
    required bool isExecuting,
  }) {
    final theme = Theme.of(context);
    final colors = theme.colorScheme;
    final isSwitching = widget.switchingDeviceId == device.deviceId;
    final online = _isDeviceOnline(device);
    final canSelect = widget.canSelectDevice(device);
    final connection = _connectionLabel(device, online);
    final status = <String>[
      if (isLocal) context.l10n.settingsWebAccessLocalUrl,
      if (isExecuting)
        context.l10n.uiDecentralizedFiberTopologyPanelBuildLocalOrb,
      if (isSwitching)
        context.l10n.uiDecentralizedFiberTopologyPanelBuildLocalOrb2,
      connection,
    ].join('，');

    final onlineColor = _onlineColor(colors);
    final isHovered = _hoveredDeviceId == device.deviceId && canSelect;
    final activeCall = isChatExecutionActive(widget.processingState);
    final isOfflineIdle = !online && !isExecuting;
    final isBrokenExec = !online && isExecuting;
    final isActiveExec = online && (isExecuting || isSwitching);
    final isRelay = device.relayHops != null && device.relayHops! > 0;

    final String dynamicLabel;
    final Color labelColor;
    var useMiddleEllipsis = false;
    if (!online) {
      dynamicLabel = device.deviceName;
      labelColor = isExecuting
          ? colors.error
          : colors.onSurfaceVariant.withValues(alpha: 0.72);
      useMiddleEllipsis = true;
    } else if (isSwitching) {
      dynamicLabel = context.l10n
          .uiDecentralizedFiberTopologyPanelBuildPeerCapsule(
            (device.deviceName).toString(),
          );
      labelColor = colors.primary;
    } else if (isHovered) {
      dynamicLabel = context.l10n
          .uiDecentralizedFiberTopologyPanelBuildPeerCapsule2(
            (device.deviceName).toString(),
          );
      labelColor = colors.primary;
    } else if (isExecuting &&
        (widget.displayMode == NodeLabelDisplayMode.taskOnly ||
            (widget.displayMode == NodeLabelDisplayMode.auto &&
                (_tickerPhase == 1 || activeCall)))) {
      dynamicLabel = _activeTaskText(widget.processingState);
      labelColor = colors.primary;
    } else {
      dynamicLabel = device.deviceName;
      labelColor = colors.onSurface;
      useMiddleEllipsis = true;
    }

    final textStyle = DefaultTextStyle.of(context).style
        .merge(theme.textTheme.bodySmall)
        .copyWith(
          fontSize: 12,
          color: labelColor,
          fontWeight: isExecuting
              ? OperitFontWeight.bold
              : isOfflineIdle
              ? OperitFontWeight.regular
              : OperitFontWeight.medium,
        );

    return Semantics(
      container: true,
      label: '${device.deviceName}，$status',
      excludeSemantics: true,
      button: true,
      selected: isExecuting,
      enabled: canSelect,
      onTap: canSelect ? () => widget.onSelectDevice(device) : null,
      child: Tooltip(
        message: '${device.deviceName} · $connection',
        child: MouseRegion(
          onEnter: (_) => _setHovered(device.deviceId),
          onExit: (_) => _clearHovered(device.deviceId),
          child: InkWell(
            onTap: canSelect ? () => widget.onSelectDevice(device) : null,
            borderRadius: BorderRadius.circular(9),
            child: AnimatedContainer(
              duration: const Duration(milliseconds: 180),
              constraints: BoxConstraints(minHeight: isOfflineIdle ? 28 : 30),
              padding: EdgeInsets.symmetric(
                horizontal: 7,
                vertical: isOfflineIdle ? 3.5 : 4,
              ),
              decoration: BoxDecoration(
                color: isBrokenExec
                    ? colors.error.withValues(alpha: 0.10)
                    : isOfflineIdle
                    ? colors.onSurface.withValues(alpha: 0.025)
                    : isActiveExec
                    ? colors.primary.withValues(alpha: 0.13)
                    : isHovered
                    ? Color.alphaBlend(
                        colors.primary.withValues(alpha: 0.06),
                        colors.surfaceContainer,
                      )
                    : colors.surfaceContainer,
                borderRadius: BorderRadius.circular(9),
                border: Border.all(
                  color: isBrokenExec
                      ? colors.error.withValues(alpha: 0.48)
                      : isOfflineIdle
                      ? colors.outlineVariant.withValues(alpha: 0.28)
                      : isActiveExec
                      ? colors.primary.withValues(alpha: 0.65)
                      : isHovered
                      ? colors.primary.withValues(alpha: 0.55)
                      : colors.outlineVariant.withValues(alpha: 0.55),
                ),
              ),
              child: Row(
                children: <Widget>[
                  Container(
                    width: 6,
                    height: 6,
                    decoration: BoxDecoration(
                      shape: BoxShape.circle,
                      color: isOfflineIdle
                          ? Colors.transparent
                          : isBrokenExec
                          ? colors.error
                          : isActiveExec
                          ? colors.primary
                          : onlineColor,
                      border: isOfflineIdle
                          ? Border.all(
                              color: colors.onSurfaceVariant.withValues(
                                alpha: 0.45,
                              ),
                              width: 1.2,
                            )
                          : null,
                    ),
                  ),
                  const SizedBox(width: 5.5),
                  Icon(
                    devicePlatformIcon(device.platform),
                    size: 13.5,
                    color: isBrokenExec
                        ? colors.error
                        : isActiveExec || isHovered
                        ? colors.primary
                        : isOfflineIdle
                        ? colors.onSurfaceVariant.withValues(alpha: 0.52)
                        : colors.onSurfaceVariant,
                  ),
                  const SizedBox(width: 5.5),
                  Expanded(
                    child: AnimatedSwitcher(
                      duration: const Duration(milliseconds: 200),
                      switchInCurve: Curves.easeOutCubic,
                      child: Align(
                        key: ValueKey<String>(
                          '${device.deviceId}-$dynamicLabel',
                        ),
                        alignment: AlignmentDirectional.centerStart,
                        child: useMiddleEllipsis
                            ? _MiddleEllipsisText(
                                text: dynamicLabel,
                                style: textStyle,
                              )
                            : Text(
                                dynamicLabel,
                                maxLines: 1,
                                overflow: TextOverflow.ellipsis,
                                style: textStyle,
                              ),
                      ),
                    ),
                  ),
                  if (isSwitching) ...<Widget>[
                    const SizedBox(width: 5),
                    const M3LoadingIndicator(size: 13),
                  ] else if (isBrokenExec) ...<Widget>[
                    const SizedBox(width: 5),
                    Container(
                      padding: const EdgeInsets.symmetric(
                        horizontal: 5,
                        vertical: 1,
                      ),
                      decoration: BoxDecoration(
                        color: colors.error.withValues(alpha: 0.16),
                        borderRadius: BorderRadius.circular(999),
                      ),
                      child: Text(
                        context.l10n.settingsRuntimePairedOffline,
                        style: theme.textTheme.labelSmall?.copyWith(
                          fontSize: 10,
                          color: colors.error,
                          fontWeight: OperitFontWeight.bold,
                        ),
                      ),
                    ),
                  ] else if (isExecuting) ...<Widget>[
                    const SizedBox(width: 5),
                    Container(
                      padding: const EdgeInsets.symmetric(
                        horizontal: 5,
                        vertical: 1,
                      ),
                      decoration: BoxDecoration(
                        color: colors.primary,
                        borderRadius: BorderRadius.circular(999),
                      ),
                      child: Text(
                        activeCall
                            ? context
                                  .l10n
                                  .uiDecentralizedFiberTopologyPanelChild6
                            : context
                                  .l10n
                                  .uiDecentralizedFiberTopologyPanelChild7,
                        style: theme.textTheme.labelSmall?.copyWith(
                          fontSize: 10.5,
                          color: colors.onPrimary,
                          fontWeight: OperitFontWeight.bold,
                        ),
                      ),
                    ),
                  ] else if (isHovered) ...<Widget>[
                    const SizedBox(width: 5),
                    Text(
                      context.l10n.runtimeIdentityActivate,
                      style: theme.textTheme.labelSmall?.copyWith(
                        fontSize: 10.5,
                        color: colors.primary,
                        fontWeight: OperitFontWeight.bold,
                      ),
                    ),
                  ] else if (online && isRelay) ...<Widget>[
                    const SizedBox(width: 5),
                    Container(
                      padding: const EdgeInsets.symmetric(
                        horizontal: 4.5,
                        vertical: 1,
                      ),
                      decoration: BoxDecoration(
                        color: colors.onSurface.withValues(alpha: 0.06),
                        borderRadius: BorderRadius.circular(999),
                      ),
                      child: Text(
                        context.l10n.uiDecentralizedFiberTopologyPanelChild8(
                          (device.relayHops).toString(),
                        ),
                        style: theme.textTheme.labelSmall?.copyWith(
                          fontSize: 9.5,
                          color: colors.onSurfaceVariant,
                          fontWeight: OperitFontWeight.medium,
                          fontFeatures: const <FontFeature>[
                            FontFeature.tabularFigures(),
                          ],
                        ),
                      ),
                    ),
                  ],
                ],
              ),
            ),
          ),
        ),
      ),
    );
  }

  void _setHovered(String deviceId) {
    if (_hoveredDeviceId == deviceId) return;
    setState(() => _hoveredDeviceId = deviceId);
    _syncAnimation();
  }

  void _clearHovered(String deviceId) {
    if (_hoveredDeviceId != deviceId) return;
    setState(() => _hoveredDeviceId = null);
    _syncAnimation();
  }

  String _connectionLabel(
    core_proxy.RuntimeDeviceSpaceDevice device,
    bool online,
  ) {
    if (!online) return context.l10n.settingsRuntimePairedOffline;
    if (device.relayHops != null && device.relayHops! > 0) {
      return context.l10n.uiDecentralizedFiberTopologyPanelConnectionLabel(
        (device.relayHops).toString(),
      );
    }
    return context.l10n.settingsRuntimePairedOnline;
  }

  String _activeTaskText(core_proxy.InputProcessingState state) {
    return switch (state.tag) {
      'ExecutingTool' || 'ToolProgress' =>
        state.toolName.trim().isNotEmpty
            ? context.l10n.uiDecentralizedFiberTopologyPanelActiveTaskText(
                (state.toolName.trim()).toString(),
              )
            : context.l10n.uiDecentralizedFiberTopologyPanelActiveTaskText2,
      'ProcessingToolResult' =>
        state.toolName.trim().isNotEmpty
            ? context.l10n.uiDecentralizedFiberTopologyPanelActiveTaskText3(
                (state.toolName.trim()).toString(),
              )
            : context.l10n.uiDecentralizedFiberTopologyPanelActiveTaskText4,
      'Summarizing' =>
        context.l10n.uiDecentralizedFiberTopologyPanelActiveTaskText5,
      'Receiving' =>
        context.l10n.uiDecentralizedFiberTopologyPanelActiveTaskText6,
      'Retrying' => context.l10n.chatReplyRetrying(state.attempt),
      'Connecting' =>
        context.l10n.uiDecentralizedFiberTopologyPanelActiveTaskText7,
      'ExecutingPlan' =>
        context.l10n.uiDecentralizedFiberTopologyPanelActiveTaskText8,
      'Processing' =>
        context.l10n.uiDecentralizedFiberTopologyPanelActiveTaskText9,
      _ => context.l10n.uiDecentralizedFiberTopologyPanelActiveTaskText10,
    };
  }
}

class _FiberLinkSpec {
  const _FiberLinkSpec({
    required this.state,
    required this.hasRelay,
    this.syncColor,
    this.syncing = false,
  });

  final FiberLinkState state;
  final bool hasRelay;
  final Color? syncColor;
  final bool syncing;

  @override
  bool operator ==(Object other) =>
      identical(this, other) ||
      other is _FiberLinkSpec &&
          state == other.state &&
          hasRelay == other.hasRelay &&
          syncColor == other.syncColor &&
          syncing == other.syncing;

  @override
  int get hashCode => Object.hash(state, hasRelay, syncColor, syncing);
}

/// Computes the same route for the painter and its interactive marker.
(Offset, Offset, Offset, Offset) _fiberCurve(
  Size size,
  int index,
  int count,
  TextDirection direction,
) {
  final startX = direction == TextDirection.rtl ? size.width : 0.0;
  final endX = size.width - startX;
  const gap = 4.0;
  final rowHeight = (size.height - gap * (count - 1)) / count;
  final span = math.min(12.0, (count - 1) * 2.5);
  final port = count == 1 ? 0.0 : (index / (count - 1) - 0.5) * span;
  final start = Offset(startX, size.height / 2 + port);
  final end = Offset(endX, index * (rowHeight + gap) + rowHeight / 2);
  return (
    start,
    Offset(startX + (endX - startX) * 0.45, start.dy),
    Offset(startX + (endX - startX) * 0.55, end.dy),
    end,
  );
}

class _SyncMarkerLayout extends MultiChildLayoutDelegate {
  /// Aligns each marker with its own curve and keeps it within the canvas.
  _SyncMarkerLayout(this.count, this.direction, this.indices);

  final int count;
  final TextDirection direction;
  final List<int> indices;

  /// Shares route geometry with the painter to avoid drifting click targets.
  @override
  void performLayout(Size size) {
    for (final index in indices) {
      final child = layoutChild(index, BoxConstraints.loose(size));
      final (start, _, _, end) = _fiberCurve(size, index, count, direction);
      final row = (size.height - 4 * (count - 1)) / count;
      final below = end.dy >= start.dy;
      final centerY = end.dy + (below ? row * 0.22 : -row * 0.22);
      positionChild(
        index,
        Offset(
          (size.width - child.width) / 2,
          (centerY - child.height / 2).clamp(0.0, size.height - child.height),
        ),
      );
    }
  }

  /// Repositions only when route geometry or its markers change.
  @override
  bool shouldRelayout(_SyncMarkerLayout oldDelegate) =>
      count != oldDelegate.count ||
      direction != oldDelegate.direction ||
      !listEquals(indices, oldDelegate.indices);
}

class _CurvedFiberBundlePainter extends CustomPainter {
  const _CurvedFiberBundlePainter({
    required this.links,
    required this.t,
    required this.primary,
    required this.secondary,
    required this.onlineColor,
    required this.errorColor,
    required this.idleColor,
    required this.cardSurface,
    required this.textDirection,
  });

  final List<_FiberLinkSpec> links;
  final double t;
  final Color primary;
  final Color secondary;
  final Color onlineColor;
  final Color errorColor;
  final Color idleColor;
  final Color cardSurface;
  final TextDirection textDirection;

  @override
  void paint(Canvas canvas, Size size) {
    if (links.isEmpty || size.isEmpty) return;

    for (var i = 0; i < links.length; i++) {
      final link = links[i];
      final (start, c1, c2, end) = _fiberCurve(
        size,
        i,
        links.length,
        textDirection,
      );

      final path = Path()
        ..moveTo(start.dx, start.dy)
        ..cubicTo(c1.dx, c1.dy, c2.dx, c2.dy, end.dx, end.dy);

      switch (link.state) {
        case FiberLinkState.broken:
          _paintBrokenCurve(canvas, path);
        case FiberLinkState.handoff:
          _paintHandoffCurve(canvas, path, start, c1, c2, end);
        case FiberLinkState.bidirectional:
          _paintBidirectionalCurves(canvas, start, end);
        case FiberLinkState.preview:
          _paintLitCurve(canvas, path, glowAlpha: 0.28, animated: true);
        case FiberLinkState.active:
          _paintLitCurve(canvas, path, glowAlpha: 0.20, animated: false);
        case FiberLinkState.idle:
          canvas.drawPath(
            path,
            Paint()
              ..color = Color.lerp(
                idleColor,
                onlineColor,
                0.55,
              )!.withValues(alpha: 0.44)
              ..style = PaintingStyle.stroke
              ..strokeWidth = 1.45
              ..strokeCap = StrokeCap.round,
          );
      }

      if (link.syncColor case final color?) {
        if (link.state == FiberLinkState.idle) {
          canvas.drawPath(
            path,
            Paint()
              ..color = color.withValues(alpha: 0.56)
              ..style = PaintingStyle.stroke
              ..strokeWidth = 1.5
              ..strokeCap = StrokeCap.round,
          );
        }
        if (link.syncing &&
            (link.state == FiberLinkState.idle ||
                link.state == FiberLinkState.active)) {
          _paintSyncPulse(canvas, path, color);
        }
      } else if (link.hasRelay && link.state != FiberLinkState.broken) {
        final metrics = path.computeMetrics().toList(growable: false);
        if (metrics.isNotEmpty) {
          final metric = metrics.first;
          final tangent = metric.getTangentForOffset(metric.length * 0.5);
          if (tangent != null) {
            _paintRelayDiamond(
              canvas,
              tangent.position,
              lit: link.state != FiberLinkState.idle,
            );
          }
        }
      }
    }
  }

  /// Ease a single highlight along the fiber, fading at both device ports.
  void _paintSyncPulse(Canvas canvas, Path path, Color color) {
    if (t <= 0 || t >= 1) return;
    final metric = path.computeMetrics().first;
    final phase = t - 0.03 * math.sin(2 * math.pi * t);
    final head = metric.length * phase;
    final tail = math.max(0.0, head - metric.length * 0.36);
    final point = metric.getTangentForOffset(head)!.position;
    final start = metric.getTangentForOffset(tail)!.position;
    if (start == point) return;
    final opacity = Curves.easeInOut.transform(
      (math.min(phase, 1 - phase) / 0.16).clamp(0.0, 1.0),
    );
    final ink = color.withValues(alpha: color.a * opacity);
    final clear = color.withValues(alpha: 0);
    canvas.drawPath(
      metric.extractPath(tail, head),
      Paint()
        ..shader = ui.Gradient.linear(start, point, [clear, ink])
        ..style = PaintingStyle.stroke
        ..strokeWidth = 2.2
        ..strokeCap = StrokeCap.round,
    );
    const radius = 5.0;
    canvas.drawCircle(
      point,
      radius,
      Paint()..shader = ui.Gradient.radial(point, radius, [ink, clear]),
    );
    canvas.drawCircle(point, 2.2, Paint()..color = ink);
    canvas.drawCircle(
      point,
      1.1,
      Paint()..color = Colors.white.withValues(alpha: 0.92 * opacity),
    );
  }

  void _paintLitCurve(
    Canvas canvas,
    Path path, {
    required double glowAlpha,
    required bool animated,
  }) {
    canvas.drawPath(
      path,
      Paint()
        ..color = primary.withValues(alpha: glowAlpha)
        ..style = PaintingStyle.stroke
        ..strokeWidth = 4.0
        ..strokeCap = StrokeCap.round,
    );
    canvas.drawPath(
      path,
      Paint()
        ..color = primary.withValues(alpha: 0.88)
        ..style = PaintingStyle.stroke
        ..strokeWidth = 1.6
        ..strokeCap = StrokeCap.round,
    );
    if (animated) {
      paintRoutingFiberPulse(
        canvas,
        path,
        phase: t,
        color: primary,
        photonRadius: 2.3,
      );
    }
  }

  void _paintHandoffCurve(
    Canvas canvas,
    Path mainPath,
    Offset start,
    Offset c1,
    Offset c2,
    Offset end,
  ) {
    final altC1x = start.dx + (c1.dx - start.dx) * 0.85;
    final altPath = Path()
      ..moveTo(start.dx, start.dy)
      ..cubicTo(altC1x, start.dy + 10, c2.dx, end.dy - 10, end.dx, end.dy);

    canvas.drawPath(
      mainPath,
      Paint()
        ..color = primary.withValues(alpha: 0.26)
        ..style = PaintingStyle.stroke
        ..strokeWidth = 5
        ..strokeCap = StrokeCap.round,
    );
    canvas.drawPath(
      mainPath,
      Paint()
        ..color = primary.withValues(alpha: 0.45)
        ..style = PaintingStyle.stroke
        ..strokeWidth = 1.4,
    );
    canvas.drawPath(
      altPath,
      Paint()
        ..color = secondary.withValues(alpha: 0.30)
        ..style = PaintingStyle.stroke
        ..strokeWidth = 1.2,
    );

    paintRoutingFiberPulse(
      canvas,
      mainPath,
      phase: t,
      color: primary,
      strokeWidth: 2.3,
      photonRadius: 2.6,
    );
    paintRoutingFiberPulse(
      canvas,
      altPath,
      phase: (t + 0.32) % 1.0,
      color: secondary,
      strokeWidth: 1.5,
    );
  }

  void _paintBidirectionalCurves(Canvas canvas, Offset start, Offset end) {
    final x1 = start.dx + (end.dx - start.dx) * 0.40;
    final x2 = start.dx + (end.dx - start.dx) * 0.60;
    final upper = Path()
      ..moveTo(start.dx, start.dy - 2)
      ..cubicTo(x1, start.dy - 12, x2, end.dy - 12, end.dx, end.dy - 2);
    final lower = Path()
      ..moveTo(end.dx, end.dy + 2)
      ..cubicTo(x2, end.dy + 12, x1, start.dy + 12, start.dx, start.dy + 2);

    for (final entry in <(Path, Color, double)>[
      (upper, primary, t),
      (lower, secondary, (t + 0.35) % 1.0),
    ]) {
      canvas.drawPath(
        entry.$1,
        Paint()
          ..color = entry.$2.withValues(alpha: 0.24)
          ..style = PaintingStyle.stroke
          ..strokeWidth = 3.6
          ..strokeCap = StrokeCap.round,
      );
      paintRoutingFiberPulse(
        canvas,
        entry.$1,
        phase: entry.$3,
        color: entry.$2,
        strokeWidth: 1.7,
        photonRadius: 2.1,
      );
    }
  }

  void _paintBrokenCurve(Canvas canvas, Path path) {
    final metrics = path.computeMetrics().toList(growable: false);
    if (metrics.isEmpty || metrics.first.length <= 0) return;
    final metric = metrics.first;
    final total = metric.length;
    final errPaint = Paint()
      ..color = errorColor.withValues(alpha: 0.72)
      ..style = PaintingStyle.stroke
      ..strokeWidth = 1.4
      ..strokeCap = StrokeCap.round;

    final breakStart = total * 0.40;
    final breakEnd = total * 0.60;
    const dashLen = 4.0;
    const dashGap = 3.2;

    void drawDashedRange(double from, double to) {
      for (var d = from; d < to; d += dashLen + dashGap) {
        final segEnd = math.min(d + dashLen, to);
        if (segEnd > d) {
          canvas.drawPath(metric.extractPath(d, segEnd), errPaint);
        }
      }
    }

    drawDashedRange(0, breakStart);
    drawDashedRange(breakEnd, total);

    final tangent = metric.getTangentForOffset(total * 0.5);
    if (tangent != null && tangent.vector.distance > 0) {
      final unit = tangent.vector / tangent.vector.distance;
      final normal = Offset(-unit.dy, unit.dx);
      final tickPaint = Paint()
        ..color = errorColor.withValues(alpha: 0.85)
        ..style = PaintingStyle.stroke
        ..strokeWidth = 1.4
        ..strokeCap = StrokeCap.round;
      for (final sign in const <double>[-1.0, 1.0]) {
        final anchor = tangent.position + unit * (sign * 1.9);
        canvas.drawLine(
          anchor - normal * 2.8,
          anchor + normal * 2.8,
          tickPaint,
        );
      }
    }
  }

  void _paintRelayDiamond(Canvas canvas, Offset center, {required bool lit}) {
    const r = 4.0;
    final diamond = Path()
      ..moveTo(center.dx, center.dy - r)
      ..lineTo(center.dx + r, center.dy)
      ..lineTo(center.dx, center.dy + r)
      ..lineTo(center.dx - r, center.dy)
      ..close();
    canvas.drawPath(diamond, Paint()..color = cardSurface);
    final strokeColor = lit
        ? primary
        : Color.lerp(idleColor, onlineColor, 0.55)!.withValues(alpha: 0.75);
    canvas.drawPath(
      diamond,
      Paint()
        ..color = strokeColor
        ..style = PaintingStyle.stroke
        ..strokeWidth = 1.3,
    );
    canvas.drawCircle(center, 1.3, Paint()..color = strokeColor);
  }

  @override
  bool shouldRepaint(covariant _CurvedFiberBundlePainter oldDelegate) =>
      oldDelegate.t != t ||
      !listEquals(oldDelegate.links, links) ||
      oldDelegate.primary != primary ||
      oldDelegate.secondary != secondary ||
      oldDelegate.onlineColor != onlineColor ||
      oldDelegate.errorColor != errorColor ||
      oldDelegate.idleColor != idleColor ||
      oldDelegate.cardSurface != cardSurface ||
      oldDelegate.textDirection != textDirection;
}

class _OnlineSummaryPill extends StatelessWidget {
  const _OnlineSummaryPill({
    required this.onlineCount,
    required this.totalCount,
    required this.onlineColor,
  });

  final int onlineCount;
  final int totalCount;
  final Color onlineColor;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final colors = theme.colorScheme;
    final hasOnline = onlineCount > 0;
    return Tooltip(
      message: context.l10n.uiDecentralizedFiberTopologyPanelMessage3(
        (onlineCount).toString(),
        (totalCount).toString(),
      ),
      child: Container(
        padding: const EdgeInsets.symmetric(horizontal: 6, vertical: 1.5),
        decoration: BoxDecoration(
          color: hasOnline
              ? onlineColor.withValues(alpha: 0.12)
              : colors.onSurface.withValues(alpha: 0.06),
          borderRadius: BorderRadius.circular(999),
        ),
        child: Row(
          mainAxisSize: MainAxisSize.min,
          children: <Widget>[
            Container(
              width: 5,
              height: 5,
              decoration: BoxDecoration(
                shape: BoxShape.circle,
                color: hasOnline
                    ? onlineColor
                    : colors.onSurfaceVariant.withValues(alpha: 0.55),
              ),
            ),
            const SizedBox(width: 4),
            Text(
              '$onlineCount/$totalCount',
              style: theme.textTheme.labelSmall?.copyWith(
                fontSize: 10,
                fontWeight: OperitFontWeight.bold,
                color: hasOnline ? onlineColor : colors.onSurfaceVariant,
                fontFeatures: const <FontFeature>[FontFeature.tabularFigures()],
              ),
            ),
          ],
        ),
      ),
    );
  }
}

class _IdleStubPainter extends CustomPainter {
  const _IdleStubPainter({required this.color, required this.textDirection});

  final Color color;
  final TextDirection textDirection;

  @override
  void paint(Canvas canvas, Size size) {
    if (size.isEmpty) return;
    final y = size.height * 0.5;
    final isRtl = textDirection == TextDirection.rtl;
    final startX = isRtl ? size.width : 0.0;
    final endX = isRtl ? 0.0 : size.width;
    final dir = isRtl ? -1.0 : 1.0;
    final paint = Paint()
      ..color = color
      ..style = PaintingStyle.stroke
      ..strokeWidth = 1.4
      ..strokeCap = StrokeCap.round;
    var x = startX;
    while ((isRtl && x > endX) || (!isRtl && x < endX)) {
      final next = x + dir * 3.5;
      final clamped = isRtl ? math.max(next, endX) : math.min(next, endX);
      canvas.drawLine(Offset(x, y), Offset(clamped, y), paint);
      x += dir * 6.5;
    }
  }

  @override
  bool shouldRepaint(covariant _IdleStubPainter oldDelegate) =>
      oldDelegate.color != color || oldDelegate.textDirection != textDirection;
}

/// Renders single-line text using middle ellipsis when it overflows its width,
/// keeping both identifying prefixes and distinguishing suffixes visible.
class _MiddleEllipsisText extends LeafRenderObjectWidget {
  const _MiddleEllipsisText({required this.text, required this.style});

  final String text;
  final TextStyle style;

  @override
  RenderObject createRenderObject(BuildContext context) {
    return _RenderMiddleEllipsisText(
      text: text,
      style: style,
      textDirection: Directionality.of(context),
      textScaler: MediaQuery.textScalerOf(context),
    );
  }

  @override
  void updateRenderObject(
    BuildContext context,
    covariant _RenderMiddleEllipsisText renderObject,
  ) {
    renderObject
      ..text = text
      ..style = style
      ..textDirection = Directionality.of(context)
      ..textScaler = MediaQuery.textScalerOf(context);
  }
}

class _RenderMiddleEllipsisText extends RenderBox {
  _RenderMiddleEllipsisText({
    required String text,
    required TextStyle style,
    required TextDirection textDirection,
    required TextScaler textScaler,
  }) : _text = text,
       _style = style,
       _textDirection = textDirection,
       _textScaler = textScaler,
       _painter = TextPainter(
         textDirection: textDirection,
         textScaler: textScaler,
         maxLines: 1,
       );

  String _text;
  TextStyle _style;
  TextDirection _textDirection;
  TextScaler _textScaler;
  final TextPainter _painter;

  set text(String value) {
    if (_text == value) return;
    _text = value;
    markNeedsLayout();
    markNeedsPaint();
    markNeedsSemanticsUpdate();
  }

  set style(TextStyle value) {
    if (_style == value) return;
    _style = value;
    markNeedsLayout();
    markNeedsPaint();
  }

  set textDirection(TextDirection value) {
    if (_textDirection == value) return;
    _textDirection = value;
    _painter.textDirection = value;
    markNeedsLayout();
    markNeedsPaint();
    markNeedsSemanticsUpdate();
  }

  set textScaler(TextScaler value) {
    if (_textScaler == value) return;
    _textScaler = value;
    _painter.textScaler = value;
    markNeedsLayout();
    markNeedsPaint();
  }

  @override
  void dispose() {
    _painter.dispose();
    super.dispose();
  }

  void _layoutFullText() {
    _painter
      ..text = TextSpan(text: _text, style: _style)
      ..ellipsis = null
      ..layout();
  }

  @override
  double computeMinIntrinsicWidth(double height) => 0;

  @override
  double computeMaxIntrinsicWidth(double height) {
    _layoutFullText();
    return _painter.width;
  }

  @override
  double computeMinIntrinsicHeight(double width) {
    _layoutFullText();
    return _painter.height;
  }

  @override
  double computeMaxIntrinsicHeight(double width) =>
      computeMinIntrinsicHeight(width);

  @override
  Size computeDryLayout(BoxConstraints constraints) {
    _layoutFullText();
    final width = constraints.hasBoundedWidth
        ? math.min(_painter.width, constraints.maxWidth)
        : _painter.width;
    return constraints.constrain(Size(width, _painter.height));
  }

  @override
  void performLayout() {
    _layoutFullText();
    final maxWidth = constraints.maxWidth;
    if (!maxWidth.isFinite || _painter.width <= maxWidth) {
      size = constraints.constrain(Size(_painter.width, _painter.height));
      return;
    }

    if (maxWidth <= 0) {
      size = constraints.constrain(Size(0, _painter.height));
      return;
    }

    final runes = _text.runes.toList(growable: false);
    if (runes.length <= 4) {
      _painter
        ..text = TextSpan(text: _text, style: _style)
        ..ellipsis = '…'
        ..layout(maxWidth: maxWidth);
      size = constraints.constrain(Size(_painter.width, _painter.height));
      return;
    }

    var low = 2;
    var high = runes.length - 1;
    String? bestText;
    while (low <= high) {
      final mid = (low + high) >> 1;
      var prefixCount = math.max(1, (mid * 0.56).ceil());
      var suffixCount = mid - prefixCount;
      if (suffixCount <= 0 && prefixCount > 1) {
        prefixCount -= 1;
        suffixCount = 1;
      }
      final candidate =
          '${String.fromCharCodes(runes.sublist(0, prefixCount))}…'
          '${String.fromCharCodes(runes.sublist(runes.length - suffixCount))}';
      _painter
        ..text = TextSpan(text: candidate, style: _style)
        ..ellipsis = null
        ..layout();
      if (_painter.width <= maxWidth) {
        bestText = candidate;
        low = mid + 1;
      } else {
        high = mid - 1;
      }
    }

    if (bestText != null) {
      _painter
        ..text = TextSpan(text: bestText, style: _style)
        ..ellipsis = null
        ..layout(maxWidth: maxWidth);
    } else {
      _painter
        ..text = TextSpan(text: _text, style: _style)
        ..ellipsis = '…'
        ..layout(maxWidth: maxWidth);
    }
    size = constraints.constrain(Size(_painter.width, _painter.height));
  }

  @override
  void paint(PaintingContext context, Offset offset) {
    if (_text.isEmpty || size.isEmpty) return;
    _painter.paint(context.canvas, offset);
  }

  @override
  void describeSemanticsConfiguration(SemanticsConfiguration config) {
    super.describeSemanticsConfiguration(config);
    config
      ..label = _text
      ..textDirection = _textDirection;
  }
}
