// ignore_for_file: file_names

import 'dart:async';
import 'package:flutter/material.dart';
import 'package:operit_ui/operit_ui.dart' show OperitFontWeight;

import '../../../common/components/PageActivityMixin.dart';

import '../../../../core/bridge/PlatformCoreProxy.dart';
import '../../../../core/bridge/ProxyCoreRuntimeBridge.dart';
import '../../../../core/proxy/generated/CoreProxyClients.g.dart';
import '../../../../core/proxy/generated/CoreProxyModels.g.dart' as generated;
import '../../../../core/runtime/RuntimeBootstrapManager.dart';
import 'package:operit2/l10n/AppLocalization.dart';
import '../../../common/DeviceSpaceDiscoveryPanel.dart';
import '../../../common/PeerErrorText.dart';
import '../../../common/device/DeviceSphere.dart';
import '../../../common/SpaceJoinWidgets.dart';
import '../../../common/components/M3LoadingIndicator.dart';
import '../../../theme/OperitGlassSurface.dart';
import '../../../theme/OperitTheme.dart';
import '../components/SettingsControlStyles.dart';
import '../profile/UserProfileSummaryTile.dart';
import 'DeviceSpaceGraph.dart';
import 'DeviceSpaceConnectionLabels.dart';
import 'NetworkControlPanel.dart';
import 'SpaceIdentityLabels.dart';

const _transactionRetentionPolicy = 'sync.transactionRetentionDays';
const _updatePolicyCapability = 'network.policy.update';
const _defaultTransactionRetentionDays = '7';

/// Parses a positive decimal value within the unsigned 32-bit range.
int? _parseTransactionRetentionDays(String value) {
  final decimal = value.trim();
  if (!RegExp(r'^[0-9]+$').hasMatch(decimal)) return null;
  final days = int.tryParse(decimal, radix: 10);
  return days != null && days > 0 && days <= 0xffffffff ? days : null;
}

String _deviceInfoName(generated.LinkDeviceInfo info) {
  if (info.customName != null) return info.customName!;
  final parts = [
    info.platform.trim(),
    info.model.trim(),
  ].where((part) => part.isNotEmpty).toList();
  return parts.isEmpty ? 'Unknown device' : parts.join('-');
}

/// Names one paired device for display.
///
/// The pairing record keeps the name captured at pairing time and never
/// follows the peer's later renames; only the synchronized Space profile
/// does. The record stays the fallback for paired devices outside the Space.
String _pairedDeviceName(
  generated.RuntimePairedDevice device,
  generated.RuntimeDeviceSpaceDevice? projected,
) {
  final name = projected?.deviceName.trim() ?? '';
  return name.isEmpty ? _deviceInfoName(device.deviceInfo) : name;
}

class RuntimeSettingsPanel extends StatefulWidget {
  const RuntimeSettingsPanel({
    super.key,
    this.embedded = false,
    required this.onOpenProfile,
    this.clients,
  });

  final bool embedded;
  final VoidCallback onOpenProfile;

  /// Supplies Core clients for tests; the platform link is used by default.
  final GeneratedCoreProxyClients? clients;

  @override
  State<RuntimeSettingsPanel> createState() => _RuntimeSettingsPanelState();
}

class _RuntimeSettingsPanelState extends State<RuntimeSettingsPanel>
    with PageActivityMixin<RuntimeSettingsPanel> {
  bool _busy = false;
  int _pageGeneration = 0;
  Map<String, generated.SpaceJoinRequest> _spaceJoins = {};
  Object? _connectionMessage;
  bool _connectionFailed = false;
  generated.CoreSpace? _currentDeviceSpace;
  generated.RuntimeDeviceSpaceTopology? _topology;
  generated.NetworkControlState? _control;
  Map<String, _PairedRemoteProbeState> _pairedRemoteStates =
      <String, _PairedRemoteProbeState>{};
  Map<String, generated.RuntimePairedDevice> _pairedDevices =
      <String, generated.RuntimePairedDevice>{};
  StreamSubscription<Map<String, generated.RuntimePairedDevice>>?
  _pairedDevicesSubscription;
  StreamSubscription<Map<String, generated.RuntimePairedDeviceStatus>>?
  _pairedDeviceStatusesSubscription;
  StreamSubscription<generated.RuntimeDeviceSpaceSnapshot>?
  _snapshotSubscription;
  final _watchRetryTimers = <Timer>{};

  late final GeneratedCoreProxyClients _clients =
      widget.clients ??
      const GeneratedCoreProxyClients(
        ProxyCoreRuntimeBridge(coreProxy: platformCoreProxy),
      );

  /// Watches device presentation state only while this page is active.
  @override
  void onPageActivityChanged(bool active) {
    _pageGeneration += 1;
    for (final timer in _watchRetryTimers) {
      timer.cancel();
    }
    _watchRetryTimers.clear();
    if (!active) {
      _snapshotSubscription?.cancel();
      _snapshotSubscription = null;
      _pairedDevicesSubscription?.cancel();
      _pairedDevicesSubscription = null;
      _pairedDeviceStatusesSubscription?.cancel();
      _pairedDeviceStatusesSubscription = null;
      return;
    }
    unawaited(_refreshCurrentDeviceSpace());
    _startWatches();
  }

  @override
  void dispose() {
    for (final timer in _watchRetryTimers) {
      timer.cancel();
    }
    _watchRetryTimers.clear();
    final snapshotSubscription = _snapshotSubscription;
    if (snapshotSubscription != null) {
      unawaited(snapshotSubscription.cancel());
    }
    final pairedDevicesSubscription = _pairedDevicesSubscription;
    if (pairedDevicesSubscription != null) {
      unawaited(pairedDevicesSubscription.cancel());
    }
    final pairedDeviceStatusesSubscription = _pairedDeviceStatusesSubscription;
    if (pairedDeviceStatusesSubscription != null) {
      unawaited(pairedDeviceStatusesSubscription.cancel());
    }
    super.dispose();
  }

  /// Runs one watch subscription; a failed watch resubscribes itself after a
  /// short delay instead of staying silent until the page is entered again.
  void _subscribeWatch<T>(
    Stream<T> Function() flow,
    void Function(T value) onData,
    void Function(StreamSubscription<T> subscription) install,
  ) {
    Timer? retry;
    late final StreamSubscription<T> subscription;
    void scheduleRetry() {
      if (!mounted || !isPageActive || retry != null) return;
      final generation = _pageGeneration;
      retry = Timer(const Duration(seconds: 2), () async {
        _watchRetryTimers.remove(retry);
        await subscription.cancel();
        if (mounted && isPageActive && generation == _pageGeneration) {
          _subscribeWatch(flow, onData, install);
        }
      });
      _watchRetryTimers.add(retry!);
    }

    subscription = flow().listen(
      onData,
      onError: (Object error) {
        if (!mounted || !isPageActive) return;
        setState(() {
          _connectionMessage = error;
          _connectionFailed = true;
        });
        scheduleRetry();
      },
      onDone: scheduleRetry,
    );
    install(subscription);
  }

  /// Subscribes the synchronized overview, the pairing records and the
  /// direct-link statuses while this page is active.
  void _startWatches() {
    _subscribeWatch(
      _clients.server.runtimeRemoteLinkService.deviceSpaceSnapshotFlow,
      _applyDeviceSpaceSnapshot,
      (subscription) => _snapshotSubscription = subscription,
    );
    _subscribeWatch(
      _clients.server.runtimeRemoteLinkService.pairedDevicesFlow,
      _applyPairedDevices,
      (subscription) => _pairedDevicesSubscription = subscription,
    );
    _subscribeWatch(
      _clients.server.runtimeRemoteLinkService.pairedDeviceStatusesFlow,
      _applyPairedDeviceStatuses,
      (subscription) => _pairedDeviceStatusesSubscription = subscription,
    );
  }

  /// Applies one synchronized space-plus-topology snapshot pushed by the
  /// runtime. This covers every change the paired-status flow cannot see:
  /// synchronized profiles, relay topology edges, identities, membership.
  void _applyDeviceSpaceSnapshot(
    generated.RuntimeDeviceSpaceSnapshot snapshot,
  ) {
    if (!mounted || !isPageActive) {
      return;
    }
    setState(() {
      _currentDeviceSpace = snapshot.space;
      _topology = snapshot.topology;
      _connectionMessage = null;
      _connectionFailed = false;
    });
    unawaited(_pullDeviceSpaceControl());
  }

  /// Reads the identity-control projection, which is not part of the
  /// snapshot flow. A failed read is shown while the next snapshot can retry it.
  Future<void> _pullDeviceSpaceControl() async {
    if (!mounted || !isPageActive) {
      return;
    }
    final generation = _pageGeneration;
    try {
      final control = await _clients.server.runtimeRemoteLinkService
          .deviceSpaceControl();
      if (mounted && isPageActive && generation == _pageGeneration) {
        setState(() => _control = control);
      }
    } catch (error) {
      if (mounted && isPageActive && generation == _pageGeneration) {
        setState(() {
          _connectionMessage = error;
          _connectionFailed = true;
        });
      }
    }
  }

  /// Applies peer-driven online states without changing pairing validity prompts.
  void _applyPairedDeviceStatuses(
    Map<String, generated.RuntimePairedDeviceStatus> statuses,
  ) {
    if (!mounted || !isPageActive) {
      return;
    }
    setState(() {
      final nextStates = Map<String, _PairedRemoteProbeState>.from(
        _pairedRemoteStates,
      )..removeWhere((deviceId, _) => !statuses.containsKey(deviceId));
      for (final entry in statuses.entries) {
        final currentState = nextStates[entry.key];
        if (currentState == _PairedRemoteProbeState.invalid ||
            currentState == _PairedRemoteProbeState.removedFromSpace) {
          continue;
        }
        nextStates[entry.key] = _pairedRemoteStateFromStatus(entry.value);
      }
      _pairedRemoteStates = nextStates;
    });
  }

  /// Reads the synchronized device space projection from the current device.
  Future<void> _refreshCurrentDeviceSpace() async {
    if (!mounted || !isPageActive) return;
    final generation = _pageGeneration;
    final l10n = context.l10n;
    final errors = <String>[];
    Future<void> read<T>(
      String name,
      Future<T> Function() load,
      void Function(T) apply,
    ) async {
      try {
        final value = await load();
        if (mounted && isPageActive && generation == _pageGeneration) {
          setState(() => apply(value));
        }
      } catch (error) {
        errors.add('$name: ${peerErrorText(error, l10n)}');
        if (mounted && isPageActive && generation == _pageGeneration) {
          setState(() {
            _connectionMessage = errors.join('\n');
            _connectionFailed = true;
          });
        }
      }
    }

    final service = _clients.server.runtimeRemoteLinkService;
    await Future.wait([
      read(
        l10n.settingsRuntimeCurrentSpace,
        service.deviceSpace,
        (value) => _currentDeviceSpace = value,
      ),
      read(
        l10n.settingsRuntimeViewSpaceTopology,
        service.deviceSpaceTopology,
        (value) => _topology = value,
      ),
      read(
        l10n.runtimeIdentityManage,
        service.deviceSpaceControl,
        (value) => _control = value,
      ),
    ]);
    if (errors.isEmpty &&
        mounted &&
        isPageActive &&
        generation == _pageGeneration) {
      setState(() {
        _connectionMessage = null;
        _connectionFailed = false;
      });
    }
  }

  /// Disconnects one direct device-space connection and returns the refreshed topology.
  Future<generated.RuntimeDeviceSpaceTopology> _disconnectDeviceSpaceConnection(
    String deviceId,
  ) async {
    await _clients.server.runtimeRemoteLinkService
        .disconnectDeviceSpaceConnection(deviceId: deviceId);
    final refreshedDeviceSpace = await _clients.server.runtimeRemoteLinkService
        .deviceSpace();
    final refreshedTopology = await _clients.server.runtimeRemoteLinkService
        .deviceSpaceTopology();
    if (mounted) {
      setState(() {
        _currentDeviceSpace = refreshedDeviceSpace;
        _topology = refreshedTopology;
      });
    }
    return _clients.server.runtimeRemoteLinkService.deviceSpaceTopology();
  }

  /// Builds the device rows of the device section.
  ///
  /// Membership and direct pairing are independent axes: a relayed member stays
  /// visible here even though this device never paired with it.
  List<Widget> _deviceRows(AppLocalizations l10n) {
    final names = _deviceNames();
    return <Widget>[..._pairedRows(l10n, names), ..._memberRows(l10n, names)];
  }

  /// Renders the device section content, or the empty hint without any device.
  List<Widget> _deviceSectionChildren(AppLocalizations l10n) {
    final rows = _deviceRows(l10n);
    if (rows.isEmpty) {
      return <Widget>[
        Text(
          l10n.settingsRuntimeNoPairedRemote,
          style: Theme.of(context).textTheme.bodySmall?.copyWith(
            color: Theme.of(context).colorScheme.onSurfaceVariant,
          ),
        ),
      ];
    }
    return <Widget>[
      for (var index = 0; index < rows.length; index++) ...<Widget>[
        if (index > 0) const SizedBox(height: 10),
        rows[index],
      ],
    ];
  }

  /// Maps device identifiers to display names for relay-path resolution.
  Map<String, String> _deviceNames() {
    return <String, String>{
      for (final device
          in _topology?.devices ?? const <generated.RuntimeDeviceSpaceDevice>[])
        device.deviceId: device.deviceName,
    };
  }

  /// Returns the synchronized projection of one Space member, when it exists.
  generated.RuntimeDeviceSpaceDevice? _projectedDevice(String deviceId) {
    for (final device
        in _topology?.devices ?? const <generated.RuntimeDeviceSpaceDevice>[]) {
      if (device.deviceId == deviceId) {
        return device;
      }
    }
    return null;
  }

  /// Builds one row per device with a local pairing record.
  List<Widget> _pairedRows(AppLocalizations l10n, Map<String, String> names) {
    return <Widget>[
      for (final device in _pairedDevices.values)
        _pairedRow(l10n, names, device),
    ];
  }

  /// Builds the row of one paired device.
  ///
  /// Pairing is a local trust record, so the row stays readable even when the
  /// device is no longer in the Space: identity and route are simply absent.
  Widget _pairedRow(
    AppLocalizations l10n,
    Map<String, String> names,
    generated.RuntimePairedDevice device,
  ) {
    final deviceId = device.deviceId;
    final probeState =
        _pairedRemoteStates[deviceId] ?? _PairedRemoteProbeState.checking;
    final request = _spaceJoins[deviceId];
    final pendingJoin = request != null && spaceJoinIsActive(request.status);
    final member = _currentDeviceSpace?.members.contains(deviceId) ?? false;
    final projected = _projectedDevice(deviceId);
    final displayState = _pairedDisplayState(probeState, projected);
    final name = _pairedDeviceName(device, projected);
    final incompatible = deviceSpaceVersionMismatch(_topology, projected);
    final status = deviceSpaceConnectionLabel(
      l10n,
      paired: true,
      reachable:
          projected?.online ??
          switch (probeState) {
            _PairedRemoteProbeState.online => true,
            _PairedRemoteProbeState.offline => false,
            _ => null,
          },
      hops: projected?.relayHops,
      connecting: _connectingTo(deviceId),
      issue: incompatible
          ? deviceCompatibilityLabel(context)
          : switch (probeState) {
              _PairedRemoteProbeState.invalid ||
              _PairedRemoteProbeState.removedFromSpace ||
              _PairedRemoteProbeState.error => _remoteProbeLabel(
                probeState,
                l10n,
              ),
              _ => null,
            },
    );
    final path = _relayPathText(l10n, names, projected);
    return _DeviceSpaceRow(
      deviceId: deviceId,
      leading: incompatible
          ? Icon(
              Icons.link_off_outlined,
              color: deviceCompatibilityColor(Theme.of(context).colorScheme),
            )
          : _pairedLeading(displayState),
      title: name,
      identity: _identityLabel(l10n, projected),
      status: status,
      tag: pendingJoin
          ? '${spaceJoinStatusText(request, l10n)}${request.reviewerName == null ? '' : ' · ${request.reviewerName}'}'
          : member
          ? l10n.deviceSpaceMember
          : l10n.deviceSpaceNonMember,
      path: path,
      actions: _pairedActions(
        l10n,
        device,
        request,
        probeState,
        pendingJoin,
        member,
        projected,
      ),
      onTap: () => _showDeviceDetails(
        icon: _remoteProbeIconData(displayState),
        name: name,
        deviceId: deviceId,
        statusText: status,
        pathText: path,
        hardwareText: _hardwareText(projected, device.deviceInfo),
        identityLabel: _identityLabel(l10n, projected),
        capabilityLabels: _capabilityLabels(l10n, projected),
      ),
    );
  }

  /// Builds the paired-device entries: local trust actions for every identity,
  /// plus the managed-device commands while the device is a Space member.
  ///
  /// Joining, reviewing, and unpairing are applicant-side actions, so they are
  /// offered to every identity; a removed-from-space device keeps its recovery
  /// action visible until the local record is dropped.
  List<Widget> _pairedActions(
    AppLocalizations l10n,
    generated.RuntimePairedDevice device,
    generated.SpaceJoinRequest? request,
    _PairedRemoteProbeState probeState,
    bool pendingJoin,
    bool member,
    generated.RuntimeDeviceSpaceDevice? projected,
  ) {
    return <Widget>[
      if (pendingJoin && request != null)
        MenuItemButton(
          onPressed: _busy ? null : () => _showJoinProgress(request),
          child: Text(l10n.deviceSpaceViewRequest),
        ),
      if (!pendingJoin &&
          !member &&
          probeState == _PairedRemoteProbeState.online)
        MenuItemButton(
          onPressed: _busy
              ? null
              : () => _offerJoiningExistingPairedDeviceSpace(device),
          child: Text(l10n.settingsRuntimeJoinSpace),
        ),
      if (projected != null) ..._managedDeviceActions(l10n, projected),
      if (probeState == _PairedRemoteProbeState.removedFromSpace)
        MenuItemButton(
          onPressed: _busy ? null : _handleRemovedFromSpace,
          child: Text(l10n.settingsRuntimeRemovedFromSpaceConfirm),
        ),
      // Only the pairing initiator owns a dial record. Relay reachability does
      // not affect whether that outbound record can be updated.
      if (device.outbound && probeState == _PairedRemoteProbeState.offline)
        MenuItemButton(
          onPressed: _busy
              ? null
              : () => unawaited(_updateDeviceEndpoint(device, l10n)),
          child: Text(l10n.deviceSpaceUpdateEndpoint),
        ),
      MenuItemButton(
        onPressed: _busy ? null : () => _deletePairedDevice(device.deviceId),
        child: Text(l10n.deviceSpaceUnpair),
      ),
    ];
  }

  /// Opens the join-request progress of one paired device.
  Future<void> _showJoinProgress(generated.SpaceJoinRequest request) async {
    final space = await showSpaceJoinProgress(
      context,
      clients: _clients,
      request: request,
    );
    if (mounted && space != null) {
      await _handleJoinedDeviceSpace(space);
    }
  }

  /// Builds one row per Space member without a local pairing record.
  List<Widget> _memberRows(AppLocalizations l10n, Map<String, String> names) {
    final topology = _topology;
    if (topology == null) {
      return const <Widget>[];
    }
    return <Widget>[
      for (final device in topology.devices)
        if (device.deviceId != topology.currentDeviceId &&
            !_pairedDevices.containsKey(device.deviceId))
          _memberRow(l10n, names, device),
    ];
  }

  /// Builds one unpaired member row, including automatic one-hop connections.
  Widget _memberRow(
    AppLocalizations l10n,
    Map<String, String> names,
    generated.RuntimeDeviceSpaceDevice device,
  ) {
    final scheme = Theme.of(context).colorScheme;
    final icon = device.online ? Icons.lan_outlined : Icons.link_off_outlined;
    final incompatible = deviceSpaceVersionMismatch(_topology, device);
    final status = deviceSpaceConnectionLabel(
      l10n,
      paired: false,
      reachable: device.online,
      hops: device.relayHops,
      connecting: _connectingTo(device.deviceId),
      issue: incompatible ? deviceCompatibilityLabel(context) : null,
    );
    final path = _relayPathText(l10n, names, device);
    return _DeviceSpaceRow(
      deviceId: device.deviceId,
      leading: Icon(
        icon,
        color: incompatible
            ? deviceCompatibilityColor(scheme)
            : device.online
            ? scheme.primary
            : scheme.error,
      ),
      title: device.deviceName,
      identity: _identityLabel(l10n, device),
      status: status,
      tag: l10n.deviceSpaceMember,
      path: path,
      actions: _managedDeviceActions(l10n, device, offerPairing: true),
      onTap: () => _showDeviceDetails(
        icon: icon,
        name: device.deviceName,
        deviceId: device.deviceId,
        statusText: status,
        pathText: path,
        hardwareText: _hardwareText(device, null),
        identityLabel: _identityLabel(l10n, device),
        capabilityLabels: _capabilityLabels(l10n, device),
      ),
    );
  }

  /// Builds the managed-device entries the local identity may run.
  ///
  /// Command entries appear only when the synchronized policy grants the
  /// matching capability; an identity without any of them gets no menu unless a
  /// link-layer entry below applies. Pairing is irrelevant here: a paired member
  /// and an unpaired member are managed alike. `offerPairing` adds the
  /// trust action for members without a local pairing record, even when an
  /// automatic link already exists. It needs no Space capability and stays
  /// outside the capability gates below.
  ///
  /// Isolation is a single slot derived from `disconnectedNodeIds`, matching
  /// the TUI device manager: a quarantined device only offers the lift action,
  /// an unrestricted one only the isolate action - never both at once.
  List<Widget> _managedDeviceActions(
    AppLocalizations l10n,
    generated.RuntimeDeviceSpaceDevice device, {
    bool offerPairing = false,
  }) {
    final isolated = _disconnectedDeviceIds.contains(device.deviceId);
    return <Widget>[
      if (offerPairing && !isolated)
        MenuItemButton(
          onPressed: _busy ? null : () => unawaited(_pairMember(device, l10n)),
          child: Text(l10n.deviceSpaceConnectDirect),
        ),
      if (isolated && _localHasCapability('network.members.join'))
        MenuItemButton(
          onPressed: () => _runDeviceCommand(
            () => _clients.server.runtimeRemoteLinkService
                .admitDeviceSpaceMember(deviceId: device.deviceId),
            l10n.settingsRuntimeControlDeviceAdmitted,
          ),
          child: Text(l10n.settingsRuntimeControlAdmitDevice),
        ),
      if (device.currentIdentity != null &&
          _localHasCapability('network.identity.manage'))
        MenuItemButton(
          onPressed: () => _runDeviceCommand(
            () => _clients.server.runtimeRemoteLinkService
                .clearDeviceSpaceIdentity(nodeId: device.deviceId),
            l10n.settingsRuntimeControlIdentityResetDone,
          ),
          child: Text(l10n.settingsRuntimeControlClearIdentity),
        ),
      if (_localHasCapability('network.identity.assign') &&
          _assignableRoles().isNotEmpty)
        MenuItemButton(
          onPressed: () => unawaited(_assignMemberIdentity(device, l10n)),
          child: Text(l10n.settingsRuntimeControlAssignIdentity),
        ),
      if (!isolated && _localHasCapability('network.connections.disconnect'))
        MenuItemButton(
          onPressed: () => _runDeviceCommand(
            () => _clients.server.runtimeRemoteLinkService
                .disconnectDeviceSpaceNode(deviceId: device.deviceId),
            l10n.settingsRuntimeControlDisconnected,
          ),
          child: Text(l10n.settingsRuntimeControlDisconnectDevice),
        ),
      if (_localHasCapability('network.members.remove'))
        MenuItemButton(
          onPressed: () => _runDeviceCommand(
            () => _clients.server.runtimeRemoteLinkService
                .removeDeviceSpaceMember(deviceId: device.deviceId),
            l10n.settingsRuntimeControlRemoved,
          ),
          child: Text(l10n.settingsRuntimeControlRemoveDevice),
        ),
    ];
  }

  /// Device ids the Space policy restricts to no direct connection or transit.
  Set<String> get _disconnectedDeviceIds {
    final raw = _control?.disconnectedNodeIds;
    if (raw is Iterable) {
      return raw.whereType<String>().toSet();
    }
    return const <String>{};
  }

  /// Pairs one member with this device without joining the Space again.
  ///
  /// The shared pairing dialog owns the whole link-level flow - scanning or an
  /// explicit address plus the receiver's token, then its six-digit code - and
  /// completes without a join request because the device is already a member.
  Future<void> _pairMember(
    generated.RuntimeDeviceSpaceDevice device,
    AppLocalizations l10n,
  ) async {
    await showDeviceSpacePairingDialog(
      context,
      clients: _clients,
      title: l10n.deviceSpaceConnectDirect,
      hint: l10n.deviceSpaceConnectDirectHint,
      onlyNodeId: device.deviceId,
    );
    if (mounted) {
      await _refreshCurrentDeviceSpace();
    }
  }

  /// Opens the read-only device details reachable without any capability.
  ///
  /// The Space projection already carries every member's identity and route,
  /// so the information stays visible to identities that cannot manage it.
  Future<void> _showDeviceDetails({
    required IconData icon,
    required String name,
    required String deviceId,
    required String statusText,
    required String? pathText,
    required String? hardwareText,
    required String? identityLabel,
    required List<String> capabilityLabels,
  }) async {
    final l10n = context.l10n;
    await showDialog<void>(
      context: context,
      builder: (dialogContext) {
        final scheme = Theme.of(dialogContext).colorScheme;
        final textTheme = Theme.of(dialogContext).textTheme;
        final lines = <Widget>[
          if (identityLabel != null)
            Text(
              '${l10n.settingsRuntimeControlCurrentIdentity}: $identityLabel',
              style: textTheme.bodyMedium?.copyWith(
                fontWeight: OperitFontWeight.bold,
              ),
            ),
          if (capabilityLabels.isNotEmpty)
            Text(
              '${l10n.settingsRuntimeControlCurrentCapabilities}: ${capabilityLabels.join('、')}',
              style: textTheme.bodySmall?.copyWith(
                color: scheme.onSurfaceVariant,
              ),
            ),
          Text(
            statusText,
            style: textTheme.bodySmall?.copyWith(
              color: scheme.onSurfaceVariant,
            ),
          ),
          if (pathText != null)
            Text(
              pathText,
              style: textTheme.bodySmall?.copyWith(
                color: scheme.onSurfaceVariant,
              ),
            ),
          if (hardwareText != null)
            Text(
              hardwareText,
              style: textTheme.bodySmall?.copyWith(
                color: scheme.onSurfaceVariant,
              ),
            ),
          Text(
            '${l10n.settingsRuntimeControlDeviceId}: $deviceId',
            style: textTheme.bodySmall?.copyWith(
              color: scheme.onSurfaceVariant,
            ),
          ),
        ];
        return AlertDialog(
          title: Row(
            children: <Widget>[
              Icon(icon, color: scheme.primary),
              const SizedBox(width: 10),
              Flexible(
                child: Text(name, maxLines: 2, overflow: TextOverflow.ellipsis),
              ),
            ],
          ),
          content: SizedBox(
            width: 380,
            child: Column(
              mainAxisSize: MainAxisSize.min,
              crossAxisAlignment: CrossAxisAlignment.start,
              children: <Widget>[
                for (final line in lines)
                  Padding(
                    padding: const EdgeInsets.only(bottom: 6),
                    child: line,
                  ),
              ],
            ),
          ),
          actions: <Widget>[
            TextButton(
              onPressed: () => Navigator.of(dialogContext).pop(),
              child: Text(
                MaterialLocalizations.of(dialogContext).closeButtonLabel,
              ),
            ),
          ],
        );
      },
    );
  }

  /// A connection attempt can coexist with an already usable multi-hop route.
  bool _connectingTo(String deviceId) =>
      _topology?.connections.any(
        (edge) =>
            edge.status ==
                generated.RuntimeDeviceSpaceConnectionStatus.connecting &&
            ((edge.firstDeviceId == _topology?.currentDeviceId &&
                    edge.secondDeviceId == deviceId) ||
                (edge.secondDeviceId == _topology?.currentDeviceId &&
                    edge.firstDeviceId == deviceId)),
      ) ??
      false;

  /// Renders the planned relay path from this device through every hop to the member.
  String? _relayPathText(
    AppLocalizations l10n,
    Map<String, String> names,
    generated.RuntimeDeviceSpaceDevice? device,
  ) {
    final path = device?.relayPath ?? const <String>[];
    if (path.isEmpty) {
      return null;
    }
    return '${l10n.deviceSpaceRelayPath}: ${[l10n.deviceSpaceLocalDevice, for (final hop in path) names[hop] ?? hop].join(' → ')}';
  }

  /// Names the Space identity of one member, when the projection carries it.
  String? _identityLabel(
    AppLocalizations l10n,
    generated.RuntimeDeviceSpaceDevice? device,
  ) {
    final identity = device?.currentIdentity;
    return identity == null
        ? null
        : spaceIdentityDisplayName(identity.displayName, l10n);
  }

  /// Lists the readable capabilities of one member's identity.
  List<String> _capabilityLabels(
    AppLocalizations l10n,
    generated.RuntimeDeviceSpaceDevice? device,
  ) {
    final identity = device?.currentIdentity;
    if (identity == null) {
      return const <String>[];
    }
    return spaceCapabilityValues(
      identity.capabilities,
    ).map((value) => spaceCapabilityLabel(value, l10n)).toList(growable: false);
  }

  /// Describes platform and Core version of one device for the details view.
  String? _hardwareText(
    generated.RuntimeDeviceSpaceDevice? device,
    generated.LinkDeviceInfo? fallback,
  ) {
    final values = device != null
        ? <String>[device.platform, device.coreVersion ?? '']
        : <String>[fallback?.platform ?? '', fallback?.model ?? ''];
    final text = values.where((value) => value.trim().isNotEmpty).join(' · ');
    return text.isEmpty ? null : text;
  }

  /// Builds the leading status glyph of one paired device.
  Widget _pairedLeading(_PairedRemoteProbeState state) {
    if (state == _PairedRemoteProbeState.checking) {
      return const SizedBox(
        width: 24,
        height: 24,
        child: Center(child: M3LoadingIndicator(size: 18)),
      );
    }
    return Icon(
      _remoteProbeIconData(state),
      color: _remoteProbeColor(Theme.of(context).colorScheme, state),
    );
  }

  /// Reports whether the current device identity holds one capability.
  bool _localHasCapability(String capability) {
    final topology = _topology;
    if (topology == null) {
      return false;
    }
    for (final device in topology.devices) {
      if (device.deviceId != topology.currentDeviceId) {
        continue;
      }
      final identity = device.currentIdentity;
      if (identity == null) {
        return false;
      }
      return identity.capabilities.contains('*') ||
          identity.capabilities.contains(capability);
    }
    return false;
  }

  /// Lists the identities this device may assign: every capability must already be held.
  List<generated.NetworkControlRole> _assignableRoles() {
    final control = _control;
    if (control == null) {
      return const <generated.NetworkControlRole>[];
    }
    return control.roles.values
        .where(
          (role) =>
              _capabilityValues(role.capabilities).every(_localHasCapability),
        )
        .toList(growable: false);
  }

  /// Executes one device-management command and refreshes the projection.
  Future<void> _runDeviceCommand(
    Future<void> Function() command,
    String feedback,
  ) async {
    try {
      await command();
      await _refreshCurrentDeviceSpace();
      if (mounted) {
        _showDeviceFeedback(feedback);
      }
    } catch (error) {
      if (mounted) {
        _showDeviceFeedback(error);
      }
    }
  }

  /// Assigns one of the locally assignable identities to a Space member.
  Future<void> _assignMemberIdentity(
    generated.RuntimeDeviceSpaceDevice device,
    AppLocalizations l10n,
  ) async {
    final roles = _assignableRoles();
    if (roles.isEmpty) {
      return;
    }
    final roleId = await showDialog<String>(
      context: context,
      builder: (dialogContext) => SimpleDialog(
        title: Text(l10n.settingsRuntimeControlAssignIdentity),
        children: <Widget>[
          for (final role in roles)
            SimpleDialogOption(
              onPressed: () => Navigator.of(dialogContext).pop(role.roleId),
              child: Text(role.displayName),
            ),
        ],
      ),
    );
    if (roleId == null || !mounted) {
      return;
    }
    await _runDeviceCommand(
      () => _clients.server.runtimeRemoteLinkService.setDeviceSpaceIdentity(
        assignment: generated.NetworkControlIdentityAssignment(
          nodeId: device.deviceId,
          roleId: roleId,
        ),
      ),
      l10n.settingsRuntimeControlIdentityAssignment,
    );
  }

  /// Surfaces one device-management outcome without leaving the settings page.
  void _showDeviceFeedback(Object message) {
    ScaffoldMessenger.maybeOf(context)?.showSnackBar(
      SnackBar(content: Text(peerErrorText(message, context.l10n))),
    );
  }

  /// Normalizes the generated identity capability container into plain strings.
  List<String> _capabilityValues(Object? capabilities) {
    if (capabilities is Iterable<Object?>) {
      return capabilities
          .map((capability) => capability.toString())
          .toList(growable: false);
    }
    return const <String>[];
  }

  /// Applies one paired-device snapshot without network probing.
  void _applyPairedDevices(Map<String, generated.RuntimePairedDevice> devices) {
    if (!mounted || !isPageActive) {
      return;
    }
    setState(() {
      _pairedDevices = devices;
      _pairedRemoteStates = <String, _PairedRemoteProbeState>{
        for (final deviceId in devices.keys)
          deviceId:
              _pairedRemoteStates[deviceId] ?? _PairedRemoteProbeState.checking,
      };
    });
  }

  /// Removes every local pairing record associated with one device.
  Future<void> _deletePairedDevice(String deviceId) async {
    setState(() => _busy = true);
    try {
      await _clients.server.runtimeRemoteLinkService.removePairedDevice(
        deviceId: deviceId,
      );
    } finally {
      if (mounted) {
        setState(() => _busy = false);
      }
    }
  }

  /// Confirms leaving the removed Space and creates a standalone local Space.
  Future<void> _handleRemovedFromSpace() async {
    if (!mounted) {
      return;
    }
    final l10n = context.l10n;
    final confirmed = await showDialog<bool>(
      context: context,
      builder: (dialogContext) => AlertDialog(
        title: Text(l10n.settingsRuntimeRemovedFromSpaceTitle),
        content: Text(l10n.settingsRuntimeRemovedFromSpaceMessage),
        actions: <Widget>[
          TextButton(
            onPressed: () => Navigator.of(dialogContext).pop(false),
            child: Text(l10n.cancel),
          ),
          FilledButton(
            onPressed: () => Navigator.of(dialogContext).pop(true),
            child: Text(l10n.settingsRuntimeRemovedFromSpaceConfirm),
          ),
        ],
      ),
    );
    if (confirmed != true || !mounted) {
      return;
    }
    await _leaveCurrentDeviceSpaceNow();
  }

  /// Leaves the current device space without asking for a second confirmation.
  Future<void> _leaveCurrentDeviceSpaceNow() async {
    setState(() => _busy = true);
    try {
      final deviceSpace = await _clients.server.runtimeRemoteLinkService
          .leaveDeviceSpace();
      if (mounted) {
        setState(() {
          _currentDeviceSpace = deviceSpace;
          _connectionMessage = null;
          _connectionFailed = false;
        });
      }
    } catch (error) {
      if (mounted) {
        setState(() {
          _connectionMessage = error;
          _connectionFailed = true;
        });
      }
    } finally {
      if (mounted) {
        setState(() => _busy = false);
      }
    }
  }

  /// Shows the current space's retention policy to all members.
  Widget? _transactionRetentionSetting(AppLocalizations l10n) {
    final control = _control;
    if (control == null || control.spaceId != _currentDeviceSpace?.spaceId) {
      return null;
    }
    final value =
        control.policies[_transactionRetentionPolicy] ??
        _defaultTransactionRetentionDays;
    final days = _parseTransactionRetentionDays(value);
    final canEdit = _localHasCapability(_updatePolicyCapability);
    return ListTile(
      contentPadding: EdgeInsets.zero,
      leading: const Icon(Icons.history_outlined),
      title: Text(l10n.settingsRuntimeTransactionRetention),
      subtitle: Text(
        days == null
            ? l10n.settingsRuntimeTransactionRetentionInvalid
            : l10n.settingsRuntimeTransactionRetentionDays(days),
      ),
      trailing: canEdit ? const Icon(Icons.edit_outlined) : null,
      onTap: canEdit && !_busy
          ? () => _editTransactionRetention(control.spaceId, value)
          : null,
    );
  }

  /// Validates and updates the current space's retention policy.
  Future<void> _editTransactionRetention(String spaceId, String value) async {
    final l10n = context.l10n;
    final form = GlobalKey<FormState>();
    final days = await showDialog<int>(
      context: context,
      builder: (dialogContext) => AlertDialog(
        title: Text(l10n.settingsRuntimeTransactionRetention),
        content: Form(
          key: form,
          child: TextFormField(
            initialValue: value,
            keyboardType: TextInputType.number,
            decoration: const InputDecoration(errorMaxLines: 3),
            validator: (text) => _parseTransactionRetentionDays(text!) == null
                ? l10n.settingsRuntimeTransactionRetentionInvalid
                : null,
            onSaved: (text) => Navigator.of(
              dialogContext,
            ).pop(_parseTransactionRetentionDays(text!)),
          ),
        ),
        actions: <Widget>[
          TextButton(
            onPressed: () => Navigator.of(dialogContext).pop(),
            child: Text(l10n.cancel),
          ),
          FilledButton(
            onPressed: () {
              if (form.currentState!.validate()) form.currentState!.save();
            },
            child: Text(l10n.save),
          ),
        ],
      ),
    );
    if (days == null ||
        !mounted ||
        !isPageActive ||
        _busy ||
        _currentDeviceSpace?.spaceId != spaceId ||
        !_localHasCapability(_updatePolicyCapability)) {
      return;
    }
    setState(() => _busy = true);
    try {
      await _clients.server.runtimeRemoteLinkService.updateDeviceSpacePolicy(
        policyId: _transactionRetentionPolicy,
        value: days.toString(),
      );
      await _pullDeviceSpaceControl();
    } catch (error) {
      if (mounted) _showDeviceFeedback(error);
    } finally {
      if (mounted) setState(() => _busy = false);
    }
  }

  /// Rebuilds synchronization history from this device's current content.
  Future<void> _resetTransactions() async {
    if (_busy) return;
    setState(() => _busy = true);
    try {
      await _clients.application.syncResetTransactions();
      if (mounted) {
        _showDeviceFeedback(context.l10n.settingsRuntimeResetTransactionsDone);
      }
    } catch (error) {
      if (mounted) _showDeviceFeedback(error);
    } finally {
      if (mounted) setState(() => _busy = false);
    }
  }

  /// Stages a fresh node identity and restarts through the platform lifecycle owner.
  Future<void> _replaceNodeIdentity() async {
    if (_busy) return;
    final l10n = context.l10n;
    final confirmed = await showDialog<bool>(
      context: context,
      builder: (dialogContext) => AlertDialog(
        title: Text(l10n.settingsRuntimeReplaceNodeIdentity),
        content: Text(l10n.settingsRuntimeReplaceNodeIdentityDescription),
        actions: <Widget>[
          TextButton(
            onPressed: () => Navigator.of(dialogContext).pop(false),
            child: Text(l10n.cancel),
          ),
          FilledButton(
            onPressed: () => Navigator.of(dialogContext).pop(true),
            child: Text(l10n.settingsRuntimeReplaceNodeIdentityConfirm),
          ),
        ],
      ),
    );
    if (confirmed != true || !mounted || _busy) return;
    setState(() => _busy = true);
    try {
      await _clients.application.prepareNodeIdentityReplacement();
      await platformCoreProxy.restartApplication();
    } catch (error) {
      if (mounted) _showDeviceFeedback(error);
    } finally {
      if (mounted) setState(() => _busy = false);
    }
  }

  /// Edits the local device label or the shared Space name independently.
  Future<void> _rename({required bool device}) async {
    final space = _currentDeviceSpace;
    final local = _projectedDevice(_topology?.currentDeviceId ?? '');
    if (space == null || (device && local == null)) return;
    final name = await _RenameDialog.show(
      context,
      initialName: device ? local!.deviceName : space.spaceName,
      deviceId: device ? local!.deviceId : null,
    );
    if (name == null || !mounted) return;
    setState(() => _busy = true);
    try {
      final service = _clients.server.runtimeRemoteLinkService;
      if (device) {
        await service.renameCurrentDevice(name: name);
      } else {
        final renamed = await service.renameDeviceSpace(spaceName: name);
        if (mounted) setState(() => _currentDeviceSpace = renamed);
      }
      await _refreshTopology();
    } catch (error) {
      if (mounted) {
        setState(() {
          _connectionMessage = error;
          _connectionFailed = true;
        });
      }
    } finally {
      if (mounted) {
        setState(() => _busy = false);
      }
    }
  }

  /// Leaves the shared device space after an explicit user confirmation.
  Future<void> _leaveCurrentDeviceSpace() async {
    final l10n = context.l10n;
    final confirmed = await showDialog<bool>(
      context: context,
      builder: (dialogContext) => AlertDialog(
        title: Text(l10n.settingsRuntimeLeaveSpaceTitle),
        content: Text(l10n.settingsRuntimeLeaveSpaceDescription),
        actions: <Widget>[
          TextButton(
            onPressed: () => Navigator.of(dialogContext).pop(false),
            child: Text(l10n.cancel),
          ),
          FilledButton(
            onPressed: () => Navigator.of(dialogContext).pop(true),
            child: Text(l10n.settingsRuntimeLeaveSpaceConfirm),
          ),
        ],
      ),
    );
    if (confirmed != true || !mounted) {
      return;
    }
    setState(() => _busy = true);
    try {
      final deviceSpace = await _clients.server.runtimeRemoteLinkService
          .leaveDeviceSpace();
      if (mounted) {
        setState(() {
          _currentDeviceSpace = deviceSpace;
          _connectionMessage = null;
          _connectionFailed = false;
        });
      }
      await _refreshTopology();
    } catch (error) {
      if (mounted) {
        setState(() {
          _connectionMessage = error;
          _connectionFailed = true;
        });
      }
    } finally {
      if (mounted) {
        setState(() => _busy = false);
      }
    }
  }

  /// Confirms and joins the device space exposed by an existing paired device.
  Future<void> _offerJoiningExistingPairedDeviceSpace(
    generated.RuntimePairedDevice device,
  ) async {
    final deviceInfo = device.deviceInfo;
    setState(() => _busy = true);
    try {
      final joined = await confirmAndJoinPairedDeviceSpace(
        context: context,
        clients: _clients,
        deviceId: device.deviceId,
        deviceName: _deviceInfoName(deviceInfo),
      );
      if (mounted && joined != null) {
        setState(() {
          _currentDeviceSpace = joined;
          _connectionMessage = null;
          _connectionFailed = false;
        });
      }
    } catch (error) {
      if (mounted) {
        setState(() {
          _connectionMessage = error;
          _connectionFailed = true;
        });
      }
    } finally {
      if (mounted) {
        setState(() => _busy = false);
      }
    }
  }

  /// Collects an operator-supplied address and repoints the paired device's
  /// dial record at it: the runtime validates, saves, and probes the new
  /// address immediately. Offered only while the direct link is failing —
  /// a live link never needs its endpoint rewritten by hand. Requires an
  /// outbound pairing record owned by this device.
  Future<void> _updateDeviceEndpoint(
    generated.RuntimePairedDevice device,
    AppLocalizations l10n,
  ) async {
    final controller = TextEditingController();
    final endpoint = await showDialog<String>(
      context: context,
      builder: (dialogContext) => AlertDialog(
        title: Text(l10n.deviceSpaceUpdateEndpoint),
        content: TextField(
          controller: controller,
          autofocus: true,
          decoration: InputDecoration(
            labelText: l10n.deviceSpaceUpdateEndpointLabel,
            hintText: l10n.deviceSpaceUpdateEndpointHint,
          ),
          onSubmitted: (value) => Navigator.of(dialogContext).pop(value),
        ),
        actions: <Widget>[
          TextButton(
            onPressed: () => Navigator.of(dialogContext).pop(),
            child: Text(
              MaterialLocalizations.of(dialogContext).cancelButtonLabel,
            ),
          ),
          TextButton(
            onPressed: () => Navigator.of(dialogContext).pop(controller.text),
            child: Text(MaterialLocalizations.of(dialogContext).okButtonLabel),
          ),
        ],
      ),
    );
    if (!mounted || endpoint == null) {
      return;
    }
    final address = endpoint.trim();
    if (address.isEmpty) {
      return;
    }
    setState(() => _busy = true);
    try {
      await _clients.server.runtimeRemoteLinkService.updatePairedDeviceEndpoint(
        deviceId: device.deviceId,
        endpoint: address,
        transport: null,
      );
      await _refreshCurrentDeviceSpace();
      if (mounted) {
        _showDeviceFeedback(l10n.deviceSpaceUpdateEndpointSaved);
      }
    } catch (error) {
      if (mounted) {
        _showDeviceFeedback(error);
      }
    } finally {
      if (mounted) {
        setState(() => _busy = false);
      }
    }
  }

  /// Applies a device space returned by the shared discovery workflow.
  Future<void> _handleJoinedDeviceSpace(generated.CoreSpace deviceSpace) async {
    if (!mounted) {
      return;
    }
    final topology = await _clients.server.runtimeRemoteLinkService
        .deviceSpaceTopology();
    setState(() {
      _currentDeviceSpace = deviceSpace;
      _topology = topology;
      _connectionMessage = null;
      _connectionFailed = false;
    });
  }

  /// Refreshes the visible device graph after a space mutation.
  Future<void> _refreshTopology() async {
    final topology = await _clients.server.runtimeRemoteLinkService
        .deviceSpaceTopology();
    if (mounted) {
      setState(() => _topology = topology);
    }
  }

  /// Mirrors discovery activity so the surrounding settings actions stay stable.
  void _handleDiscoveryBusyChanged(bool busy) {
    if (mounted) {
      setState(() => _busy = busy);
    }
  }

  void _applySpaceJoins(List<generated.SpaceJoinRequest> requests) {
    final next = <String, generated.SpaceJoinRequest>{};
    for (final request in requests) {
      final old = next[request.targetDeviceId];
      if (old == null || request.createdAt > old.createdAt) {
        next[request.targetDeviceId] = request;
      }
    }
    if (next.length == _spaceJoins.length &&
        next.entries.every((e) {
          final old = _spaceJoins[e.key];
          return old?.requestId == e.value.requestId &&
              old?.status == e.value.status &&
              old?.assignmentVersion == e.value.assignmentVersion &&
              old?.reviewerName == e.value.reviewerName;
        })) {
      return;
    }
    if (mounted) setState(() => _spaceJoins = next);
  }

  @override
  Widget build(BuildContext context) {
    final l10n = context.l10n;
    final children = <Widget>[
      _DeviceSpaceOverviewCard(
        deviceSpace: _currentDeviceSpace,
        topology: _topology,
        busy: _busy,
        onRename: () => _rename(device: false),
        onRenameDevice: () => _rename(device: true),
        onLeave: _leaveCurrentDeviceSpace,
        onResetTransactions: _resetTransactions,
        transactionRetentionSetting: _transactionRetentionSetting(l10n),
        onReplaceNodeIdentity: _replaceNodeIdentity,
        onOpenProfile: widget.onOpenProfile,
        onDisconnectDevice: _disconnectDeviceSpaceConnection,
        connectionMessage: _connectionMessage == null
            ? null
            : peerErrorText(_connectionMessage!, l10n),
        connectionFailed: _connectionFailed,
      ),
      _SectionCard(
        title: l10n.deviceSpaceDevices,
        headerActions: DeviceSpaceDiscoveryPanel(
          key: ValueKey(_currentDeviceSpace?.spaceId),
          clients: _clients,
          enabled: !_busy,
          onJoined: _handleJoinedDeviceSpace,
          onBusyChanged: _handleDiscoveryBusyChanged,
          onRequestsChanged: _applySpaceJoins,
        ),
        children: <Widget>[..._deviceSectionChildren(l10n)],
      ),
      _SectionCard(
        title: l10n.settingsRuntimeIdentitiesAndPermissions,
        children: <Widget>[
          NetworkControlPanel(
            key: ValueKey(_currentDeviceSpace?.spaceId),
            clients: _clients,
            onChanged: _refreshCurrentDeviceSpace,
          ),
        ],
      ),
    ];
    if (widget.embedded) {
      return Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: children,
      );
    }
    return _DeviceSpaceBackdrop(
      child: ListView(
        padding: const EdgeInsets.fromLTRB(16, 12, 16, 20),
        children: children,
      ),
    );
  }
}

class _DeviceSpaceBackdrop extends StatelessWidget {
  const _DeviceSpaceBackdrop({required this.child});

  final Widget child;

  /// Paints the violet starfield behind the complete device-space workflow.
  @override
  Widget build(BuildContext context) {
    return CustomPaint(
      painter: _DeviceSpaceBackdropPainter(
        base: Theme.of(context).colorScheme.surface,
        glow: Theme.of(context).colorScheme.primary,
        secondary: Theme.of(context).colorScheme.secondary,
      ),
      child: child,
    );
  }
}

class _DeviceSpaceBackdropPainter extends CustomPainter {
  const _DeviceSpaceBackdropPainter({
    required this.base,
    required this.glow,
    required this.secondary,
  });

  final Color base;
  final Color glow;
  final Color secondary;

  /// Draws a subtle diagonal gradient and fixed sparse stars.
  @override
  void paint(Canvas canvas, Size size) {
    final rect = Offset.zero & size;
    canvas.drawRect(
      rect,
      Paint()
        ..shader = LinearGradient(
          begin: Alignment.topRight,
          end: Alignment.bottomLeft,
          colors: <Color>[
            Color.alphaBlend(glow.withValues(alpha: 0.18), base),
            Color.alphaBlend(secondary.withValues(alpha: 0.08), base),
            base,
          ],
          stops: const <double>[0, 0.42, 1],
        ).createShader(rect),
    );
    final starPaint = Paint()..color = glow.withValues(alpha: 0.26);
    final stars = <Offset>[
      Offset(size.width * 0.07, size.height * 0.12),
      Offset(size.width * 0.22, size.height * 0.23),
      Offset(size.width * 0.42, size.height * 0.13),
      Offset(size.width * 0.64, size.height * 0.3),
      Offset(size.width * 0.83, size.height * 0.18),
      Offset(size.width * 0.91, size.height * 0.57),
      Offset(size.width * 0.35, size.height * 0.72),
      Offset(size.width * 0.74, size.height * 0.84),
    ];
    for (final star in stars) {
      canvas.drawCircle(star, 1.8, starPaint);
    }
  }

  /// Repaints the backdrop when the active theme colors change.
  @override
  bool shouldRepaint(covariant _DeviceSpaceBackdropPainter oldDelegate) {
    return oldDelegate.base != base ||
        oldDelegate.glow != glow ||
        oldDelegate.secondary != secondary;
  }
}

enum _PairedRemoteProbeState {
  checking,
  online,
  offline,
  invalid,
  error,
  removedFromSpace,
}

/// Converts the generated paired-device status into the UI probe state.
_PairedRemoteProbeState _pairedRemoteStateFromStatus(
  generated.RuntimePairedDeviceStatus status,
) {
  return switch (status) {
    generated.RuntimePairedDeviceStatus.online =>
      _PairedRemoteProbeState.online,
    generated.RuntimePairedDeviceStatus.offline =>
      _PairedRemoteProbeState.offline,
    generated.RuntimePairedDeviceStatus.invalid =>
      _PairedRemoteProbeState.invalid,
    generated.RuntimePairedDeviceStatus.removedFromSpace =>
      _PairedRemoteProbeState.removedFromSpace,
  };
}

/// Resolves the connectivity a paired-device row displays.
///
/// The status flow only knows whether this device's own direct Peer Link is
/// up; a member that moved networks stays reachable through a relay, and
/// showing it offline contradicts the member rows and the routed node list.
/// Once the synchronized topology projects the member, its route-based state
/// wins for plain connectivity states; pairing lifecycle states (invalid,
/// removed from space) keep precedence, and without a projection the direct
/// probe stays the only source.
_PairedRemoteProbeState _pairedDisplayState(
  _PairedRemoteProbeState probeState,
  generated.RuntimeDeviceSpaceDevice? projected,
) {
  if (projected == null ||
      probeState == _PairedRemoteProbeState.invalid ||
      probeState == _PairedRemoteProbeState.removedFromSpace) {
    return probeState;
  }
  return projected.online
      ? _PairedRemoteProbeState.online
      : _PairedRemoteProbeState.offline;
}

class _DeviceSpaceOverviewCard extends StatelessWidget {
  const _DeviceSpaceOverviewCard({
    required this.deviceSpace,
    required this.topology,
    required this.busy,
    required this.onRename,
    required this.onRenameDevice,
    required this.onLeave,
    required this.onResetTransactions,
    required this.transactionRetentionSetting,
    required this.onReplaceNodeIdentity,
    required this.onOpenProfile,
    required this.onDisconnectDevice,
    required this.connectionMessage,
    required this.connectionFailed,
  });

  final generated.CoreSpace? deviceSpace;
  final generated.RuntimeDeviceSpaceTopology? topology;
  final bool busy;
  final VoidCallback onRename;
  final VoidCallback onRenameDevice;
  final VoidCallback onLeave;
  final VoidCallback onResetTransactions;
  final Widget? transactionRetentionSetting;
  final VoidCallback onReplaceNodeIdentity;
  final VoidCallback onOpenProfile;
  final Future<generated.RuntimeDeviceSpaceTopology> Function(String deviceId)
  onDisconnectDevice;
  final String? connectionMessage;
  final bool connectionFailed;

  /// Builds the visual device-space overview shown at the top of settings.
  @override
  Widget build(BuildContext context) {
    final l10n = context.l10n;
    final scheme = Theme.of(context).colorScheme;
    final space = deviceSpace;
    final graph = topology;
    if (space == null || graph == null) {
      return _SectionCard(
        title: l10n.settingsRuntimeCurrentSpace,
        children: <Widget>[
          if (connectionMessage != null)
            _InlineStatus(message: connectionMessage!, failed: connectionFailed)
          else
            const SizedBox(
              height: 120,
              child: Center(child: M3LoadingIndicator(size: 24)),
            ),
          Align(
            alignment: AlignmentDirectional.centerEnd,
            child: Wrap(
              children: <Widget>[
                TextButton.icon(
                  onPressed: busy ? null : onResetTransactions,
                  icon: const Icon(Icons.restart_alt_rounded),
                  label: Text(l10n.settingsRuntimeResetTransactions),
                ),
                TextButton.icon(
                  onPressed: busy ? null : onReplaceNodeIdentity,
                  icon: const Icon(Icons.fingerprint_rounded),
                  label: Text(l10n.settingsRuntimeReplaceNodeIdentity),
                ),
                TextButton.icon(
                  onPressed: busy ? null : onLeave,
                  icon: const Icon(Icons.logout_outlined),
                  label: Text(l10n.settingsRuntimeLeaveSpace),
                ),
              ],
            ),
          ),
        ],
      );
    }
    return Padding(
      padding: const EdgeInsets.only(bottom: 10),
      child: OperitGlassSurface(
        color: scheme.surface.withValues(alpha: 0.88),
        borderRadius: BorderRadius.circular(24),
        border: Border.all(
          color: scheme.outlineVariant.withValues(alpha: 0.24),
        ),
        material: true,
        child: LayoutBuilder(
          builder: (context, constraints) {
            final compact = constraints.maxWidth < 568;
            return Padding(
              padding: compact
                  ? const EdgeInsets.all(10)
                  : const EdgeInsets.fromLTRB(14, 14, 14, 12),
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.stretch,
                children: <Widget>[
                  Row(
                    crossAxisAlignment: CrossAxisAlignment.center,
                    children: <Widget>[
                      Expanded(
                        child: _DeviceSpaceIdentityChip(onTap: onOpenProfile),
                      ),
                      const SizedBox(width: 8),
                      PopupMenuButton<_DeviceSpaceMenuAction>(
                        tooltip: context.l10n.uiRuntimeSettingsPanelTooltip,
                        onSelected: (action) {
                          switch (action) {
                            case _DeviceSpaceMenuAction.renameDevice:
                              onRenameDevice();
                            case _DeviceSpaceMenuAction.rename:
                              onRename();
                            case _DeviceSpaceMenuAction.resetTransactions:
                              onResetTransactions();
                            case _DeviceSpaceMenuAction.replaceNodeIdentity:
                              onReplaceNodeIdentity();
                            case _DeviceSpaceMenuAction.leave:
                              onLeave();
                          }
                        },
                        itemBuilder: (context) =>
                            <PopupMenuEntry<_DeviceSpaceMenuAction>>[
                              PopupMenuItem<_DeviceSpaceMenuAction>(
                                value: _DeviceSpaceMenuAction.renameDevice,
                                enabled: !busy,
                                child: ListTile(
                                  contentPadding: EdgeInsets.zero,
                                  leading: const Icon(Icons.devices_outlined),
                                  title: Text(l10n.settingsRuntimeRenameDevice),
                                ),
                              ),
                              PopupMenuItem<_DeviceSpaceMenuAction>(
                                value: _DeviceSpaceMenuAction.rename,
                                enabled: !busy,
                                child: ListTile(
                                  contentPadding: EdgeInsets.zero,
                                  leading: const Icon(Icons.edit_outlined),
                                  title: Text(l10n.settingsRuntimeRenameSpace),
                                ),
                              ),
                              PopupMenuItem<_DeviceSpaceMenuAction>(
                                value: _DeviceSpaceMenuAction.resetTransactions,
                                enabled: !busy,
                                child: ListTile(
                                  contentPadding: EdgeInsets.zero,
                                  leading: const Icon(
                                    Icons.restart_alt_rounded,
                                  ),
                                  title: Text(
                                    l10n.settingsRuntimeResetTransactions,
                                  ),
                                ),
                              ),
                              PopupMenuItem<_DeviceSpaceMenuAction>(
                                value:
                                    _DeviceSpaceMenuAction.replaceNodeIdentity,
                                enabled: !busy,
                                child: ListTile(
                                  contentPadding: EdgeInsets.zero,
                                  leading: const Icon(
                                    Icons.fingerprint_rounded,
                                  ),
                                  title: Text(
                                    l10n.settingsRuntimeReplaceNodeIdentity,
                                  ),
                                ),
                              ),
                              PopupMenuItem<_DeviceSpaceMenuAction>(
                                value: _DeviceSpaceMenuAction.leave,
                                enabled: !busy,
                                child: ListTile(
                                  contentPadding: EdgeInsets.zero,
                                  leading: const Icon(Icons.logout_outlined),
                                  title: Text(l10n.settingsRuntimeLeaveSpace),
                                ),
                              ),
                            ],
                        child: const Icon(Icons.more_horiz_rounded),
                      ),
                    ],
                  ),
                  SizedBox(height: compact ? 8 : 12),
                  DeviceSpaceGraph(
                    topology: graph,
                    onDisconnectDevice: onDisconnectDevice,
                    busy: busy,
                  ),
                  ?transactionRetentionSetting,
                  if (connectionMessage != null) ...<Widget>[
                    const SizedBox(height: 8),
                    _InlineStatus(
                      message: connectionMessage!,
                      failed: connectionFailed,
                    ),
                  ],
                ],
              ),
            );
          },
        ),
      ),
    );
  }
}

enum _DeviceSpaceMenuAction {
  renameDevice,
  rename,
  resetTransactions,
  replaceNodeIdentity,
  leave,
}

class _DeviceSpaceIdentityChip extends StatefulWidget {
  const _DeviceSpaceIdentityChip({required this.onTap});

  final VoidCallback onTap;

  @override
  State<_DeviceSpaceIdentityChip> createState() =>
      _DeviceSpaceIdentityChipState();
}

class _DeviceSpaceIdentityChipState extends State<_DeviceSpaceIdentityChip> {
  static const GeneratedCoreProxyClients _clients = GeneratedCoreProxyClients(
    ProxyCoreRuntimeBridge(coreProxy: platformCoreProxy),
  );

  String? _githubAvatarUrl;
  String? _avatarLookupKey;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    _resolveFallbackAvatar();
  }

  void _resolveFallbackAvatar() {
    final customAvatarUri = OperitTheme.of(
      context,
    ).themePreferenceSnapshot.customUserAvatarUri?.trim();
    final identityId = RuntimeBootstrapManager.instance.activeIdentity.id;
    final lookupKey = '$identityId|${customAvatarUri ?? ''}';
    if (_avatarLookupKey == lookupKey) {
      return;
    }
    _avatarLookupKey = lookupKey;
    if (customAvatarUri != null && customAvatarUri.isNotEmpty) {
      if (_githubAvatarUrl != null && mounted) {
        setState(() => _githubAvatarUrl = null);
      }
      return;
    }
    unawaited(_loadGithubAvatar());
  }

  Future<void> _loadGithubAvatar() async {
    try {
      final user = await _clients.preferencesGitHubAuthPreferences
          .getCurrentUserInfo();
      final avatarUrl = user?.avatarUrl.trim();
      if (!mounted) {
        return;
      }
      setState(() {
        _githubAvatarUrl = avatarUrl == null || avatarUrl.isEmpty
            ? null
            : avatarUrl;
      });
    } catch (_) {
      if (mounted) {
        setState(() => _githubAvatarUrl = null);
      }
    }
  }

  /// Builds the identity selector shown above the current-space title.
  @override
  Widget build(BuildContext context) {
    final l10n = context.l10n;
    final identity = RuntimeBootstrapManager.instance.activeIdentity;
    final name = runtimeIdentityDisplayName(identity, l10n);
    final scheme = Theme.of(context).colorScheme;
    final customAvatarUri = OperitTheme.of(
      context,
    ).themePreferenceSnapshot.customUserAvatarUri;
    final suffix = context.l10n.uiRuntimeSettingsPanelBuild;
    return LayoutBuilder(
      builder: (context, constraints) {
        return InkWell(
          onTap: widget.onTap,
          mouseCursor: SystemMouseCursors.click,
          borderRadius: BorderRadius.circular(20),
          child: ConstrainedBox(
            constraints: BoxConstraints(
              maxWidth: constraints.hasBoundedWidth
                  ? constraints.maxWidth
                  : double.infinity,
            ),
            child: DecoratedBox(
              decoration: BoxDecoration(
                color: scheme.surfaceContainerHighest.withValues(alpha: 0.5),
                borderRadius: BorderRadius.circular(20),
                border: Border.all(
                  color: scheme.outlineVariant.withValues(alpha: 0.4),
                ),
              ),
              child: Padding(
                padding: const EdgeInsets.fromLTRB(7, 4, 9, 4),
                child: Row(
                  children: <Widget>[
                    _IdentityChipAvatar(
                      customAvatarUri: customAvatarUri,
                      githubAvatarUrl: _githubAvatarUrl,
                    ),
                    const SizedBox(width: 10),
                    Flexible(
                      flex: 2,
                      child: Text(
                        name,
                        maxLines: 1,
                        overflow: TextOverflow.ellipsis,
                        style: Theme.of(context).textTheme.titleSmall?.copyWith(
                          color: scheme.primary,
                          fontWeight: OperitFontWeight.bold,
                        ),
                      ),
                    ),
                    const SizedBox(width: 8),
                    Flexible(
                      flex: 3,
                      child: Text(
                        suffix,
                        maxLines: 1,
                        overflow: TextOverflow.ellipsis,
                        style: Theme.of(context).textTheme.titleSmall?.copyWith(
                          color: scheme.onSurface,
                          fontWeight: OperitFontWeight.bold,
                        ),
                      ),
                    ),
                    const SizedBox(width: 6),
                    Icon(
                      Icons.chevron_right_rounded,
                      size: 17,
                      color: scheme.onSurfaceVariant,
                      semanticLabel: l10n.runtimeIdentityManage,
                    ),
                  ],
                ),
              ),
            ),
          ),
        );
      },
    );
  }
}

class _IdentityChipAvatar extends StatelessWidget {
  const _IdentityChipAvatar({
    required this.customAvatarUri,
    required this.githubAvatarUrl,
  });

  final String? customAvatarUri;
  final String? githubAvatarUrl;

  @override
  Widget build(BuildContext context) {
    final customPath = customAvatarUri?.trim();
    if (customPath != null && customPath.isNotEmpty) {
      return UserProfileAvatar(storagePath: customPath, size: 40);
    }
    final githubUrl = githubAvatarUrl?.trim();
    final colorScheme = Theme.of(context).colorScheme;
    return Container(
      width: 40,
      height: 40,
      clipBehavior: Clip.antiAlias,
      decoration: BoxDecoration(
        shape: BoxShape.circle,
        color: colorScheme.surfaceContainerHighest,
        border: Border.all(
          color: colorScheme.outlineVariant.withValues(alpha: 0.45),
        ),
      ),
      child: githubUrl == null || githubUrl.isEmpty
          ? Icon(Icons.person_outline, size: 24, color: colorScheme.primary)
          : Image.network(
              githubUrl,
              fit: BoxFit.cover,
              errorBuilder: (context, error, stackTrace) => Icon(
                Icons.person_outline,
                size: 24,
                color: colorScheme.primary,
              ),
            ),
    );
  }
}

class _SectionCard extends StatelessWidget {
  const _SectionCard({
    required this.title,
    required this.children,
    this.headerActions,
  });

  final String title;
  final List<Widget> children;
  final Widget? headerActions;

  @override
  Widget build(BuildContext context) {
    final colorScheme = Theme.of(context).colorScheme;
    return Padding(
      padding: const EdgeInsets.only(bottom: 10),
      child: OperitGlassSurface(
        color: colorScheme.surfaceContainerHighest.withValues(alpha: 0.36),
        borderRadius: BorderRadius.circular(12),
        border: Border.all(
          color: colorScheme.outlineVariant.withValues(alpha: 0.18),
        ),
        material: true,
        child: Padding(
          padding: const EdgeInsets.fromLTRB(14, 12, 14, 10),
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: <Widget>[
              Row(
                children: [
                  Expanded(
                    child: Text(
                      title,
                      style: SettingsControlStyles.sectionTitleTextStyle(
                        context,
                      ),
                    ),
                  ),
                  ?headerActions,
                ],
              ),
              const SizedBox(height: 8),
              ...children,
            ],
          ),
        ),
      ),
    );
  }
}

/// Collects the replacement name while owning the text controller lifecycle.
class _RenameDialog extends StatefulWidget {
  /// Creates a dialog initialized with the current device space name.
  const _RenameDialog({required this.initialName, required this.deviceId});

  final String? deviceId;

  final String initialName;

  /// Displays the dialog and returns the submitted space name.
  static Future<String?> show(
    BuildContext context, {
    required String initialName,
    required String? deviceId,
  }) {
    return showDialog<String>(
      context: context,
      builder: (_) =>
          _RenameDialog(initialName: initialName, deviceId: deviceId),
    );
  }

  /// Creates the state that owns the name input controller.
  @override
  State<_RenameDialog> createState() => _RenameDialogState();
}

/// Owns the name input controller until the dialog route is removed.
class _RenameDialogState extends State<_RenameDialog> {
  late final TextEditingController _controller;

  /// Initializes the controller from the displayed space name.
  @override
  void initState() {
    super.initState();
    _controller = TextEditingController(text: widget.initialName);
  }

  /// Releases the controller after the dialog route finishes its exit transition.
  @override
  void dispose() {
    _controller.dispose();
    super.dispose();
  }

  /// Applies the core's Unicode scalar limit even for multi-codepoint emoji.
  bool get _valid {
    final value = _controller.text.trim();
    return value.isNotEmpty &&
        (widget.deviceId == null || value.runes.length <= 64);
  }

  /// Closes the dialog with the trimmed input value.
  void _submit() {
    if (!_valid) return;
    final value = _controller.text.trim();
    Navigator.of(context).pop(value);
  }

  /// Builds the editable device space name dialog.
  @override
  Widget build(BuildContext context) {
    final l10n = context.l10n;
    return AlertDialog(
      title: Text(
        widget.deviceId != null
            ? l10n.settingsRuntimeRenameDevice
            : l10n.settingsRuntimeRenameSpace,
      ),
      content: TextField(
        controller: _controller,
        autofocus: true,
        maxLength: widget.deviceId != null ? 64 : 80,
        onChanged: (_) => setState(() {}),
        decoration: InputDecoration(
          prefixIcon: widget.deviceId == null
              ? null
              : Padding(
                  padding: const EdgeInsets.all(6),
                  child: _DeviceAvatar(
                    deviceId: widget.deviceId!,
                    name: _controller.text.trim(),
                  ),
                ),
          labelText: widget.deviceId != null
              ? l10n.settingsRuntimeDeviceName
              : l10n.settingsRuntimeSpaceName,
          border: const OutlineInputBorder(),
        ),
        onSubmitted: (_) => _submit(),
      ),
      actions: <Widget>[
        TextButton(
          onPressed: () => Navigator.of(context).pop(),
          child: Text(l10n.cancel),
        ),
        FilledButton(
          onPressed: _valid ? _submit : null,
          child: Text(l10n.save),
        ),
      ],
    );
  }
}

/// Gives each device a stable hue and a monogram that follows its name.
class _DeviceAvatar extends StatelessWidget {
  const _DeviceAvatar({required this.deviceId, required this.name});

  final String deviceId;
  final String name;

  /// Derives the same color on native and web hosts without a platform hash.
  @override
  Widget build(BuildContext context) {
    final seed = deviceId.codeUnits.fold<int>(
      0,
      (h, c) => (h * 31 + c) % 65521,
    );
    return ExcludeSemantics(
      child: CircleAvatar(
        radius: 20,
        backgroundColor: HSLColor.fromAHSL(
          1,
          (seed % 360).toDouble(),
          .54,
          .32,
        ).toColor(),
        foregroundColor: Colors.white,
        child: Text(name.characters.take(1).toString().toUpperCase()),
      ),
    );
  }
}

/// Presents one device identically whether or not it has a local pairing.
///
/// The row body always carries the readable information; only the trailing
/// overflow menu depends on the local identity's device capabilities.
class _DeviceSpaceRow extends StatelessWidget {
  const _DeviceSpaceRow({
    required this.deviceId,
    required this.leading,
    required this.title,
    required this.identity,
    required this.status,
    required this.tag,
    required this.path,
    required this.actions,
    required this.onTap,
  });

  final String deviceId;
  final Widget leading;
  final String title;
  final String? identity;
  final String status;
  final String? tag;
  final String? path;
  final List<Widget> actions;
  final VoidCallback onTap;

  /// Builds the row and its tap target for the read-only details.
  @override
  Widget build(BuildContext context) {
    final colorScheme = Theme.of(context).colorScheme;
    final textTheme = Theme.of(context).textTheme;
    return Material(
      color: colorScheme.surfaceContainerHighest.withValues(alpha: 0.22),
      shape: RoundedRectangleBorder(
        borderRadius: BorderRadius.circular(12),
        side: BorderSide(
          color: colorScheme.outlineVariant.withValues(alpha: 0.45),
        ),
      ),
      clipBehavior: Clip.antiAlias,
      child: InkWell(
        onTap: onTap,
        child: Padding(
          padding: const EdgeInsets.fromLTRB(12, 8, 6, 8),
          child: Row(
            children: <Widget>[
              Stack(
                alignment: AlignmentDirectional.bottomEnd,
                children: [
                  _DeviceAvatar(deviceId: deviceId, name: title),
                  CircleAvatar(
                    backgroundColor: colorScheme.surface,
                    radius: 9,
                    child: FittedBox(
                      child: SizedBox.square(dimension: 24, child: leading),
                    ),
                  ),
                ],
              ),
              const SizedBox(width: 12),
              Expanded(
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: <Widget>[
                    Row(
                      children: <Widget>[
                        Flexible(
                          child: Text(
                            title,
                            maxLines: 1,
                            overflow: TextOverflow.ellipsis,
                            style: textTheme.labelLarge?.copyWith(
                              fontWeight: OperitFontWeight.bold,
                            ),
                          ),
                        ),
                        if (identity != null) ...<Widget>[
                          const SizedBox(width: 6),
                          _IdentityBadge(label: identity!),
                        ],
                      ],
                    ),
                    const SizedBox(height: 2),
                    Text(
                      '$status${tag == null ? '' : ' · $tag'}',
                      maxLines: 1,
                      overflow: TextOverflow.ellipsis,
                      style: textTheme.labelSmall?.copyWith(
                        color: colorScheme.onSurfaceVariant,
                      ),
                    ),
                    if (path != null) ...<Widget>[
                      const SizedBox(height: 2),
                      Text(
                        path!,
                        maxLines: 2,
                        overflow: TextOverflow.ellipsis,
                        style: textTheme.labelSmall?.copyWith(
                          color: colorScheme.onSurfaceVariant,
                        ),
                      ),
                    ],
                  ],
                ),
              ),
              const SizedBox(width: 6),
              _DeviceRowMenu(actions: actions),
            ],
          ),
        ),
      ),
    );
  }
}

/// Keeps the trailing action slot stable whether or not a menu is available.
class _DeviceRowMenu extends StatelessWidget {
  const _DeviceRowMenu({required this.actions});

  final List<Widget> actions;

  /// Builds the overflow menu, or the empty slot that holds its place.
  @override
  Widget build(BuildContext context) {
    if (actions.isEmpty) {
      return const SizedBox(width: 40, height: 40);
    }
    return MenuAnchor(
      builder: (context, controller, _) => IconButton(
        tooltip: context.l10n.deviceSpaceManageDevice,
        onPressed: controller.open,
        visualDensity: VisualDensity.compact,
        icon: const Icon(Icons.more_vert_outlined),
      ),
      menuChildren: actions,
    );
  }
}

/// Shows one device's Space identity beside its name.
class _IdentityBadge extends StatelessWidget {
  const _IdentityBadge({required this.label});

  final String label;

  /// Builds the compact identity badge.
  @override
  Widget build(BuildContext context) {
    final scheme = Theme.of(context).colorScheme;
    return ConstrainedBox(
      constraints: const BoxConstraints(maxWidth: 120),
      child: DecoratedBox(
        decoration: BoxDecoration(
          color: scheme.secondaryContainer.withValues(alpha: 0.6),
          borderRadius: BorderRadius.circular(6),
        ),
        child: Padding(
          padding: const EdgeInsets.symmetric(horizontal: 6, vertical: 1),
          child: Text(
            label,
            maxLines: 1,
            overflow: TextOverflow.ellipsis,
            style: Theme.of(context).textTheme.labelSmall?.copyWith(
              color: scheme.onSecondaryContainer,
              fontWeight: OperitFontWeight.bold,
            ),
          ),
        ),
      ),
    );
  }
}

class _InlineStatus extends StatelessWidget {
  const _InlineStatus({required this.message, required this.failed});

  final String message;
  final bool failed;

  @override
  Widget build(BuildContext context) {
    final colorScheme = Theme.of(context).colorScheme;
    return Text(
      message,
      style: Theme.of(context).textTheme.bodySmall?.copyWith(
        color: failed ? colorScheme.error : colorScheme.primary,
        fontWeight: OperitFontWeight.bold,
      ),
    );
  }
}

/// Returns the status glyph of one paired-device probe state.
IconData _remoteProbeIconData(_PairedRemoteProbeState state) {
  return switch (state) {
    _PairedRemoteProbeState.checking => Icons.cloud_queue_outlined,
    _PairedRemoteProbeState.online => Icons.cloud_done_outlined,
    _PairedRemoteProbeState.offline => Icons.cloud_off_outlined,
    _PairedRemoteProbeState.invalid => Icons.link_off_outlined,
    _PairedRemoteProbeState.error => Icons.error_outline,
    _PairedRemoteProbeState.removedFromSpace => Icons.person_remove_outlined,
  };
}

/// Returns the status color of one paired-device probe state.
Color _remoteProbeColor(ColorScheme scheme, _PairedRemoteProbeState state) {
  return switch (state) {
    _PairedRemoteProbeState.checking => scheme.onSurfaceVariant,
    _PairedRemoteProbeState.online => scheme.primary,
    _PairedRemoteProbeState.offline => scheme.error,
    _PairedRemoteProbeState.invalid => scheme.error,
    _PairedRemoteProbeState.error => scheme.error,
    _PairedRemoteProbeState.removedFromSpace => scheme.error,
  };
}

/// Names one paired-device probe state.
String _remoteProbeLabel(_PairedRemoteProbeState state, AppLocalizations l10n) {
  return switch (state) {
    _PairedRemoteProbeState.checking => l10n.settingsRuntimePairedChecking,
    _PairedRemoteProbeState.online => l10n.settingsRuntimePairedOnline,
    _PairedRemoteProbeState.offline => l10n.settingsRuntimePairedOffline,
    _PairedRemoteProbeState.invalid => l10n.settingsRuntimePairedInvalid,
    _PairedRemoteProbeState.error => l10n.settingsRuntimePairedError,
    _PairedRemoteProbeState.removedFromSpace =>
      l10n.settingsRuntimePairedRemovedFromSpace,
  };
}
