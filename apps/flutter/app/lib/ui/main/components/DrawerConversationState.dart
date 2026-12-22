// ignore_for_file: file_names

import 'dart:async';

import 'package:flutter/foundation.dart';

import '../../../core/proxy/generated/CoreProxyModels.g.dart' as core_proxy;

class DrawerConversationState {
  /// Carries only authoritative generic conversation state for sidebar surfaces.
  const DrawerConversationState({
    this.histories = const <core_proxy.ChatHistoryListItem>[],
    this.activeStreamingChatIds = const <String>{},
    this.currentChatId,
    this.errorMessage,
    this.loading = true,
  });

  final List<core_proxy.ChatHistoryListItem> histories;
  final Set<String> activeStreamingChatIds;
  final String? currentChatId;
  final String? errorMessage;
  final bool loading;
}

/// Keeps independent live snapshots so one device cannot clear another's turns.
class DrawerChatActivity {
  DrawerChatActivity(this.watchPeer, this.onChanged);

  final Stream<List<String>> Function(String) watchPeer;
  final ValueChanged<Set<String>> onChanged;
  final _subscriptions = <String, StreamSubscription<List<String>>>{};
  final _peerIds = <String, List<String>>{};
  List<String> _localIds = const [];

  /// Replaces the local snapshot without disturbing remote watches.
  void updateLocal(List<String> ids) {
    _localIds = ids;
    _publish();
  }

  /// Watches each reachable peer once and drops its snapshot on disconnect.
  void updatePeers(Set<String> online) {
    var changed = false;
    for (final id in _subscriptions.keys.toSet().difference(online)) {
      unawaited(_subscriptions.remove(id)!.cancel());
      if (_peerIds.remove(id) != null) changed = true;
    }
    if (changed) _publish();
    for (final id in online) {
      if (_subscriptions.containsKey(id)) continue;
      _subscriptions[id] = watchPeer(id).listen(
        (ids) {
          _peerIds[id] = ids;
          _publish();
        },
        onError: (Object error) {
          debugPrint('Drawer activity watch failed for $id: $error');
          if (_peerIds.remove(id) != null) _publish();
        },
        onDone: () {
          _subscriptions.remove(id);
          if (_peerIds.remove(id) != null) _publish();
        },
      );
    }
  }

  /// Publishes the union consumed by native and plugin sidebars.
  void _publish() {
    onChanged(
      Set.unmodifiable({
        ..._localIds,
        for (final ids in _peerIds.values) ...ids,
      }),
    );
  }

  /// Releases all peer watches when the drawer owner goes away.
  void dispose() {
    for (final subscription in _subscriptions.values) {
      unawaited(subscription.cancel());
    }
    _subscriptions.clear();
  }
}
