import 'package:operit2/l10n/AppLocalization.dart';
// ignore_for_file: file_names

import 'dart:async';

import 'package:flutter/material.dart';

import '../../../../core/proxy/generated/CoreProxyClients.g.dart';
import '../../../../core/proxy/generated/CoreProxyModels.g.dart';
import '../../../main/navigation/ToolPkgCatalogChangeBus.dart';

enum MarketLocalInstallState { notInstalled, installed, updateAvailable }

class _MarketInstallEntryListenable extends ChangeNotifier {
  /// Creates an entry notifier with shared observer lifecycle callbacks.
  _MarketInstallEntryListenable(this._onFirstListener, this._onLastListener);

  final VoidCallback _onFirstListener;
  final VoidCallback _onLastListener;

  /// Starts shared observation when this market entry first becomes visible.
  @override
  void addListener(VoidCallback listener) {
    final startObserving = !hasListeners;
    super.addListener(listener);
    if (startObserving) _onFirstListener();
  }

  /// Releases shared observation after this entry's last visible listener leaves.
  @override
  void removeListener(VoidCallback listener) {
    super.removeListener(listener);
    if (!hasListeners) _onLastListener();
  }
}

/// One shared state per Core connection, not one optimistic flag per screen.
/// Markers live in Core so state survives app restarts and remote clients.
class MarketInstallStateStore extends ChangeNotifier {
  MarketInstallStateStore._(this.clients);

  static final Expando<MarketInstallStateStore> _stores =
      Expando<MarketInstallStateStore>();

  static MarketInstallStateStore of(GeneratedCoreProxyClients clients) =>
      _stores[clients.bridge] ??= MarketInstallStateStore._(clients);

  final GeneratedCoreProxyClients clients;
  Map<String, String> _installedVersions = <String, String>{};
  Map<String, PublishablePackageSource> _localPackages =
      <String, PublishablePackageSource>{};
  final Set<String> _busyEntries = <String>{};
  final Map<String, MarketEntrySummary> _observedEntries =
      <String, MarketEntrySummary>{};
  final Map<String, _MarketInstallEntryListenable> _entryListenables =
      <String, _MarketInstallEntryListenable>{};
  StreamSubscription<void>? _catalogChangeSubscription;
  StreamSubscription<int>? _catalogRevisionSubscription;
  int _refreshGeneration = 0;
  int _activeEntryListeners = 0;
  bool _refreshPending = false;
  Future<void>? _refreshInFlight;

  /// Listens for changes to this entry without rebuilding unrelated market cards.
  Listenable listenableFor(MarketEntrySummary entry) {
    _observedEntries[entry.id] = entry;
    return _entryListenables.putIfAbsent(
      entry.id,
      () => _MarketInstallEntryListenable(
        _onEntryListenerAdded,
        () => _onEntryListenerRemoved(entry.id),
      ),
    );
  }

  /// Starts shared catalog observation for the first visible market entry.
  void _onEntryListenerAdded() {
    _activeEntryListeners += 1;
    if (_activeEntryListeners == 1) _startObserving();
  }

  /// Stops shared observation after the final visible market entry leaves.
  void _onEntryListenerRemoved(String entryId) {
    _activeEntryListeners -= 1;
    if (_activeEntryListeners == 0) _stopObserving();
    _observedEntries.remove(entryId);
    _entryListenables.remove(entryId);
  }

  /// Subscribes to local mutations and reads the current installation snapshot.
  void _startObserving() {
    _catalogChangeSubscription = ToolPkgCatalogChangeBus.listen(() {
      unawaited(refresh());
    });
    _catalogRevisionSubscription = clients.application
        .extensionCatalogRevisionFlow()
        .skip(1)
        .listen(
          (_) => unawaited(refresh()),
          onError: (Object error, StackTrace stackTrace) {
            debugPrint(
              'Failed to observe extension catalog changes: $error\n$stackTrace',
            );
          },
        );
    unawaited(refresh());
  }

  /// Releases both mutation subscriptions after the last status view is removed.
  void _stopObserving() {
    unawaited(_catalogChangeSubscription?.cancel());
    _catalogChangeSubscription = null;
    unawaited(_catalogRevisionSubscription?.cancel());
    _catalogRevisionSubscription = null;
  }

  bool isInstalling(String entryId) => _busyEntries.contains(entryId);

  MarketLocalInstallState stateFor(MarketEntrySummary entry) =>
      _stateFor(entry);

  /// Coalesces overlapping reads and publishes only changed local install state.
  Future<void> refresh() async {
    _refreshPending = true;
    _refreshGeneration += 1;
    return _refreshInFlight ??= _drainRefreshes();
  }

  /// Applies each queued refresh in order so the last snapshot remains current.
  Future<void> _drainRefreshes() async {
    try {
      while (_refreshPending) {
        _refreshPending = false;
        final generation = _refreshGeneration;
        try {
          final versions = await clients.application
              .getInstalledMarketVersions();
          final packages = await clients.application
              .packageManager()
              .getPublishablePackageSources();
          if (generation != _refreshGeneration) continue;
          final previousStates = <String, MarketLocalInstallState>{
            for (final entry in _observedEntries.values)
              entry.id: _stateFor(entry),
          };
          final localPackages = <String, PublishablePackageSource>{
            for (final package in packages) package.packageName: package,
          };
          _installedVersions = versions;
          _localPackages = localPackages;
          _notifyChangedEntries(previousStates);
        } catch (error, stackTrace) {
          // Do not turn a background status check into a mysterious bottom popup.
          debugPrint(
            'Failed to load market installation state: $error\n$stackTrace',
          );
        }
      }
    } finally {
      _refreshInFlight = null;
    }
  }

  /// Resolves an entry from the latest marker and package snapshots.
  MarketLocalInstallState _stateFor(MarketEntrySummary entry) =>
      resolveMarketLocalInstallState(
        entry,
        installedVersionId: _installedVersions[entry.id],
        localPackage:
            _localPackages[entry.latestVersion?.runtimePackageId ??
                entry.artifact?.runtimePackageId],
      );

  /// Rebuilds only visible entries whose installed or update state changed.
  void _notifyChangedEntries(Map<String, MarketLocalInstallState> previous) {
    for (final entry in _observedEntries.values) {
      if (previous[entry.id] != _stateFor(entry)) {
        _entryListenables[entry.id]?.notifyListeners();
      }
    }
  }

  /// Installs a market version and refreshes the canonical Core status.
  Future<void> install(MarketEntrySummary entry, {String? versionId}) async {
    if (!_busyEntries.add(entry.id)) return;
    _entryListenables[entry.id]?.notifyListeners();
    try {
      final installedVersion = await clients.application.installMarketEntry(
        entryId: entry.id,
        versionId: versionId,
      );
      // A refresh started before installation must not overwrite its new marker.
      _refreshGeneration += 1;
      final previous = <String, MarketLocalInstallState>{
        if (_observedEntries[entry.id] case final observed?)
          entry.id: _stateFor(observed),
      };
      _installedVersions[entry.id] = installedVersion;
      _notifyChangedEntries(previous);
      ToolPkgCatalogChangeBus.notifyCatalogChanged();
    } finally {
      _busyEntries.remove(entry.id);
      _entryListenables[entry.id]?.notifyListeners();
    }
  }
}

/// Match Kotlin's entryId/versionId markers. Legacy artifact installations without
/// markers are identified by their real runtime package, not by marketplace title.
MarketLocalInstallState resolveMarketLocalInstallState(
  MarketEntrySummary entry, {
  String? installedVersionId,
  PublishablePackageSource? localPackage,
}) {
  if (installedVersionId != null && installedVersionId.trim().isNotEmpty) {
    final latestId = entry.latestVersion?.id.trim() ?? '';
    return latestId.isEmpty || latestId == installedVersionId
        ? MarketLocalInstallState.installed
        : MarketLocalInstallState.updateAvailable;
  }
  if ((entry.type == 'script' || entry.type == 'package') &&
      localPackage != null) {
    final installedVersion = _normalizeVersion(localPackage.inferredVersion);
    final latestVersion = _normalizeVersion(entry.latestVersion?.version);
    return installedVersion.isNotEmpty &&
            latestVersion.isNotEmpty &&
            installedVersion != latestVersion
        ? MarketLocalInstallState.updateAvailable
        : MarketLocalInstallState.installed;
  }
  return MarketLocalInstallState.notInstalled;
}

String _normalizeVersion(String? value) =>
    (value ?? '').trim().replaceFirst(RegExp(r'^[vV]'), '');

extension MarketLocalInstallStatePresentation on MarketLocalInstallState {
  String actionLabel(MarketEntrySummary entry) => switch (this) {
    MarketLocalInstallState.installed =>
      AppLocalizationContext.current.localModelsFilterInstalled,
    MarketLocalInstallState.updateAvailable =>
      AppLocalizationContext.current.settingsModelCatalogRetry,
    MarketLocalInstallState.notInstalled =>
      entry.type == 'script' || entry.type == 'package'
          ? AppLocalizationContext.current.downloads
          : AppLocalizationContext.current.localModelsInstall,
  };

  String? get badgeLabel => switch (this) {
    MarketLocalInstallState.installed =>
      AppLocalizationContext.current.localModelsFilterInstalled,
    MarketLocalInstallState.updateAvailable =>
      AppLocalizationContext.current.uiMarketInstallStateStoreBadgeLabel,
    MarketLocalInstallState.notInstalled => null,
  };

  IconData get actionIcon => switch (this) {
    MarketLocalInstallState.installed => Icons.check,
    MarketLocalInstallState.updateAvailable => Icons.system_update_alt,
    MarketLocalInstallState.notInstalled => Icons.download_outlined,
  };
}
