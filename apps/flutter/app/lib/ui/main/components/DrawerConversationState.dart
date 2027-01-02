// ignore_for_file: file_names

import 'dart:async';

import 'package:flutter/foundation.dart';

import '../../../core/proxy/generated/CoreProxyModels.g.dart' as core_proxy;

enum DrawerAttention { approval, failed }

class DrawerConversationState {
  /// Carries only authoritative generic conversation state for sidebar surfaces.
  const DrawerConversationState({
    this.histories = const <core_proxy.ChatHistoryListItem>[],
    this.activeStreamingChatIds = const <String>{},
    this.attention = const {},
    this.currentChatId,
    this.errorMessage,
    this.loading = true,
  });

  final List<core_proxy.ChatHistoryListItem> histories;
  final Set<String> activeStreamingChatIds;
  final Map<String, DrawerAttention> attention;
  final String? currentChatId;
  final String? errorMessage;
  final bool loading;
}

/// Keeps independent live snapshots so one device cannot clear another's turns.
class DrawerChatActivity {
  DrawerChatActivity(this.watchPeer, this.onChanged);

  final Stream<Map<String, String>> Function(String) watchPeer;
  final void Function(Set<String>, Map<String, DrawerAttention>) onChanged;
  final _subscriptions = <String, StreamSubscription<Map<String, String>>>{};
  final _peers = <String, Map<String, String>>{};
  Map<String, String> _local = const {};

  /// Replaces the local snapshot without disturbing remote watches.
  void updateLocal(Map<String, String> ids) {
    _local = ids;
    _publish();
  }

  /// Watches only reachable peers authorized to expose chat activity.
  void updatePeerDevices(
    Iterable<core_proxy.RuntimeDeviceSpaceDevice> devices,
  ) {
    updatePeers({
      for (final device in devices)
        if (_canWatchPeer(device)) device.deviceId,
    });
  }

  // Match the target-side runtime.execute requirement of nodeChatActivityFlow.
  bool _canWatchPeer(core_proxy.RuntimeDeviceSpaceDevice device) {
    final capabilities = device.currentIdentity?.capabilities;
    return device.online &&
        capabilities != null &&
        (capabilities.contains('*') ||
            capabilities.contains('runtime.execute'));
  }

  /// Watches each reachable peer once and drops its snapshot on disconnect.
  void updatePeers(Set<String> online) {
    var changed = false;
    for (final id in _subscriptions.keys.toSet().difference(online)) {
      unawaited(_subscriptions.remove(id)!.cancel());
      if (_peers.remove(id) != null) changed = true;
    }
    if (changed) _publish();
    for (final id in online) {
      if (_subscriptions.containsKey(id)) continue;
      _subscriptions[id] = watchPeer(id).listen(
        (ids) {
          _peers[id] = ids;
          _publish();
        },
        onError: (Object error) {
          debugPrint('Drawer activity watch failed for $id: $error');
          if (_peers.remove(id) != null) _publish();
        },
        onDone: () {
          _subscriptions.remove(id);
          if (_peers.remove(id) != null) _publish();
        },
      );
    }
  }

  /// Pending decisions stop the spinner; a live retry supersedes a peer's old error.
  void _publish() {
    final active = <String>{};
    final attention = <String, DrawerAttention>{};
    for (final snapshot in [_local, ..._peers.values]) {
      for (final MapEntry(key: id, value: status) in snapshot.entries) {
        switch (status) {
          case 'approval':
            active.add(id);
            attention[id] = DrawerAttention.approval;
          case 'running':
            active.add(id);
            if (attention[id] == DrawerAttention.failed) attention.remove(id);
          case 'failed':
            if (!active.contains(id)) attention[id] = DrawerAttention.failed;
          default:
            throw StateError('Unknown chat activity: $status');
        }
      }
    }
    onChanged(Set.unmodifiable(active), Map.unmodifiable(attention));
  }

  /// Releases all peer watches when the drawer owner goes away.
  void dispose() {
    for (final subscription in _subscriptions.values) {
      unawaited(subscription.cancel());
    }
    _subscriptions.clear();
  }
}
