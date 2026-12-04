// ignore_for_file: file_names

import 'package:flutter/foundation.dart';

import '../../../../../core/proxy/generated/CoreProxyModels.g.dart'
    as core_proxy;
import '../../../../common/contributions/ToolPkgChatUiCatalog.dart';
import 'WorkspaceOverviewModels.dart';

/// Owns the request lifetime for the mounted workspace overview catalog.
class WorkspaceOverviewContributionCatalog extends ChangeNotifier {
  /// Starts with no successful catalog result until actual histories are available.
  WorkspaceOverviewContributionCatalog();

  WorkspaceContributionsState _state = const WorkspaceContributionsLoading();
  Object? _contextKey;
  int _generation = 0;
  bool _disposed = false;

  /// Retains the visible result during refreshes within the same workspace context.
  WorkspaceContributionsState get state => _state;

  /// Invalidates pending requests while the authoritative history stream is pending.
  void awaitHistories() {
    _ensureActive();
    ++_generation;
    _state = const WorkspaceContributionsLoading();
    notifyListeners();
  }

  /// Exposes history or scope errors and invalidates all older catalog requests.
  void reportError(Object error, StackTrace stackTrace) {
    _ensureActive();
    ++_generation;
    _state = WorkspaceContributionsFailed(error, stackTrace);
    notifyListeners();
  }

  /// Loads current summaries, showing loading only without a result for this context.
  Future<void> refresh({
    required ToolPkgChatUiCatalog catalog,
    required List<core_proxy.ChatHistoryListItem> chats,
    Object? contextKey,
  }) async {
    _ensureActive();
    final generation = ++_generation;
    final summaries = List<core_proxy.ChatHistoryListItem>.unmodifiable(chats);
    if (_contextKey != contextKey || _state is! WorkspaceContributionsReady) {
      _state = const WorkspaceContributionsLoading();
      notifyListeners();
    }
    _contextKey = contextKey;
    try {
      final sections = await catalog.loadWorkspaceUsages(chats: summaries);
      if (_disposed || generation != _generation) {
        return;
      }
      _state = WorkspaceContributionsReady(
        workspaceContributionUsages(sections),
      );
    } catch (error, stackTrace) {
      if (_disposed || generation != _generation) {
        return;
      }
      _state = WorkspaceContributionsFailed(error, stackTrace);
    }
    notifyListeners();
  }

  /// Rejects new work after the owning panel has released this catalog state.
  void _ensureActive() {
    if (_disposed) {
      throw StateError('The workspace overview catalog is disposed.');
    }
  }

  /// Prevents every in-flight success or failure from notifying a disposed panel.
  @override
  void dispose() {
    _disposed = true;
    ++_generation;
    super.dispose();
  }
}
