// ignore_for_file: file_names

import 'dart:async';
import 'dart:convert';
import 'dart:typed_data';

import 'package:flutter/material.dart';

import '../../../../core/bridge/ProxyCoreRuntimeBridge.dart';
import '../../../../core/host/SelectedFileInput.dart';
import '../../../../core/proxy/generated/CoreProxyClients.g.dart';
import '../../../../core/proxy/generated/CoreProxyModels.g.dart' as core_proxy;
import 'package:operit2/l10n/AppLocalization.dart';
import '../../../common/components/M3LoadingIndicator.dart';
import '../../../common/components/PageActivityMixin.dart';
import '../components/SettingsSatinControls.dart';

part 'LocalModelFileImportDialog.dart';
part 'LocalModelDialogs.dart';

class LocalModelSettingsPanel extends StatefulWidget {
  /// Opens the catalog with an optional category from the runtime wire format.
  const LocalModelSettingsPanel({
    super.key,
    GeneratedCoreProxyClients? clients,
    this.initialKind,
  }) : clients =
           clients ?? const GeneratedCoreProxyClients(ProxyCoreRuntimeBridge());

  final GeneratedCoreProxyClients clients;
  final String? initialKind;

  /// Creates mutable local model settings state.
  @override
  State<LocalModelSettingsPanel> createState() =>
      _LocalModelSettingsPanelState();
}

class _LocalModelSettingsPanelState extends State<LocalModelSettingsPanel>
    with PageActivityMixin<LocalModelSettingsPanel> {
  Future<_LocalModelSettingsData>? _future;
  final Set<String> _activeOperations = <String>{};
  final Set<String> _pausedOperations = <String>{};
  Timer? _progressTimer;
  String _catalogQuery = '';
  final _searchController = TextEditingController();
  _CatalogScope _scope = _CatalogScope.all;
  late String? _kind = widget.initialKind;
  List<core_proxy.LocalModelInstallStatus>? _installStatuses;
  bool _statusRefreshRunning = false;

  /// Loads local model state when the panel is created.
  @override
  void initState() {
    super.initState();
    _reload();
  }

  /// Polls installation status only while this settings page is active.
  @override
  void onPageActivityChanged(bool active) {
    _progressTimer?.cancel();
    _progressTimer = null;
    if (!active) {
      return;
    }
    unawaited(_refreshInstallStatuses());
    _progressTimer = Timer.periodic(
      const Duration(milliseconds: 500),
      (_) => _refreshInstallStatuses(),
    );
  }

  /// Refreshes installation status snapshots while the settings panel is mounted.
  Future<void> _refreshInstallStatuses() async {
    if (!mounted || !isPageActive || _statusRefreshRunning) {
      return;
    }
    _statusRefreshRunning = true;
    try {
      final statuses = await widget.clients.servicesLocalModelService
          .getInstallStatuses();
      if (!mounted || !isPageActive) {
        return;
      }
      if (jsonEncode(_installStatuses) == jsonEncode(statuses)) return;
      final finished = (_installStatuses ?? [])
          .where(_isInstallRunning)
          .any(
            (previous) => !statuses.any(
              (current) =>
                  current.modelId == previous.modelId &&
                  current.version == previous.version &&
                  _isInstallRunning(current),
            ),
          );
      setState(() => _installStatuses = statuses);
      if (finished) _reload();
    } catch (error) {
      debugPrint('Local model status refresh failed: $error');
    } finally {
      _statusRefreshRunning = false;
    }
  }

  /// Releases the installation status polling timer.
  @override
  void dispose() {
    _progressTimer?.cancel();
    _searchController.dispose();
    super.dispose();
  }

  /// Reloads catalog, registry, and platform state from the runtime provider.
  void _reload() {
    setState(() {
      _future = _loadData();
    });
  }

  /// Reads local model settings data through the generated runtime client.
  Future<_LocalModelSettingsData> _loadData() async {
    final service = widget.clients.servicesLocalModelService;
    final results = await Future.wait<Object>(<Future<Object>>[
      service.getCatalogStatus(),
      service.getRegistry(),
      service.getPlatformTarget(),
      service.getInstallStatuses(),
      service.getFileImportEngines(),
    ]);
    _installStatuses = results[3] as List<core_proxy.LocalModelInstallStatus>;
    return _LocalModelSettingsData(
      catalog: results[0] as List<core_proxy.LocalModelCatalogStatus>,
      registry: results[1] as core_proxy.LocalModelRegistrySnapshot,
      target: results[2] as core_proxy.LocalPlatformTarget,
      installStatuses: results[3] as List<core_proxy.LocalModelInstallStatus>,
      fileImportEngines: results[4] as List<core_proxy.LocalEngineKind>,
    );
  }

  /// Runs one provider operation and refreshes the displayed installation state.
  Future<void> _runOperation(
    String operationKey,
    Future<void> Function() operation,
  ) async {
    if (_activeOperations.contains(operationKey)) {
      return;
    }
    setState(() {
      _activeOperations.add(operationKey);
    });
    try {
      await operation();
      if (!mounted) {
        return;
      }
      _reload();
    } catch (error) {
      if (!mounted) {
        return;
      }
      if (_pausedOperations.remove(operationKey)) {
        _reload();
        return;
      }
      final l10n = context.l10n;
      ScaffoldMessenger.of(context).showSnackBar(
        SnackBar(content: Text(l10n.localModelsOperationFailed('$error'))),
      );
    } finally {
      if (mounted) {
        setState(() {
          _activeOperations.remove(operationKey);
          _pausedOperations.remove(operationKey);
        });
      }
    }
  }

  /// Updates the preferred model download source.
  Future<void> _setPreferredSource(core_proxy.LocalModelSourceKind sourceKind) {
    return _runOperation('source:${sourceKind.value}', () async {
      await widget.clients.servicesLocalModelService.setPreferredSource(
        sourceKind: sourceKind,
      );
    });
  }

  /// Installs one model and its exact platform engine dependency.
  Future<void> _install(core_proxy.LocalModelManifest manifest) {
    return _runOperation(
      'install:${manifest.id}@${manifest.version}',
      () async {
        await widget.clients.servicesLocalModelService.installModel(
          modelId: manifest.id,
          version: manifest.version,
        );
      },
    );
  }

  /// Removes one custom imported model from the catalog and filesystem.
  Future<void> _removeCustomModel(
    core_proxy.LocalModelManifest manifest,
  ) async {
    final l10n = context.l10n;
    final confirmed = await _confirmDelete(
      title: l10n.localModelsRemoveFromCatalog,
      message: l10n.localModelsDeleteModelMessage(manifest.displayName),
    );
    if (!mounted || !confirmed) {
      return;
    }
    await _runOperation('remove:${manifest.id}@${manifest.version}', () async {
      await widget.clients.servicesLocalModelService.removeCustomModel(
        modelId: manifest.id,
        version: manifest.version,
      );
    });
  }

  /// Opens the Hub explore and import dialog for searching or importing repositories.
  Future<void> _openHubExploreDialog(
    BuildContext context,
    core_proxy.LocalModelSourceKind defaultSource,
  ) async {
    await showDialog<void>(
      context: context,
      builder: (context) => _LocalModelHubDialog(
        clients: widget.clients,
        initialSource: defaultSource,
        onImportSuccess: () {
          if (mounted) _reload();
        },
      ),
    );
  }

  /// Imports model files and brings the installed chat models into view.
  Future<void> _openFileImport(List<core_proxy.LocalEngineKind> engines) async {
    final imported = await showDialog<bool>(
      context: context,
      barrierDismissible: false,
      builder: (context) => _LocalModelFileImportDialog(
        clients: widget.clients,
        engines: engines,
      ),
    );
    if (!mounted || imported != true) return;
    _searchController.clear();
    setState(() {
      _catalogQuery = '';
      _scope = _CatalogScope.installed;
      _kind = core_proxy.LocalModelKind.chat.value;
    });
    _reload();
    ScaffoldMessenger.of(context).showSnackBar(
      SnackBar(content: Text(context.l10n.localModelsImportComplete)),
    );
  }

  /// Pauses one active model download through the existing local model service.
  Future<void> _pauseInstall(core_proxy.LocalModelManifest manifest) {
    final release = '${manifest.id}@${manifest.version}';
    return _runOperation('pause:$release', () async {
      final installKey = 'install:$release';
      if (_activeOperations.contains(installKey)) {
        _pausedOperations.add(installKey);
      }
      try {
        await widget.clients.servicesLocalModelService.cancelInstall(
          modelId: manifest.id,
          version: manifest.version,
        );
      } catch (_) {
        _pausedOperations.remove(installKey);
        rethrow;
      }
    });
  }

  /// Verifies one installed model and its exact platform engine dependency.
  Future<void> _verify(core_proxy.LocalModelManifest manifest) {
    return _runOperation('verify:${manifest.id}@${manifest.version}', () async {
      await widget.clients.servicesLocalModelService.verifyModel(
        modelId: manifest.id,
        version: manifest.version,
      );
    });
  }

  /// Confirms and deletes one installed local model.
  Future<void> _deleteModel(core_proxy.LocalModelManifest manifest) async {
    final l10n = context.l10n;
    final confirmed = await _confirmDelete(
      title: l10n.localModelsDeleteModelTitle,
      message: l10n.localModelsDeleteModelMessage(manifest.displayName),
    );
    if (!mounted || !confirmed) {
      return;
    }
    await _runOperation('delete:${manifest.id}@${manifest.version}', () async {
      final service = widget.clients.servicesLocalModelService;
      final status = await service.getInstallStatus(
        modelId: manifest.id,
        version: manifest.version,
      );
      if (status != null && _isInstallRunning(status)) {
        final key = 'install:${manifest.id}@${manifest.version}';
        if (_activeOperations.contains(key)) _pausedOperations.add(key);
        try {
          await service.cancelInstall(
            modelId: manifest.id,
            version: manifest.version,
          );
          await _waitForInstallStop(manifest);
        } catch (_) {
          _pausedOperations.remove(key);
          rethrow;
        }
      }
      await widget.clients.servicesLocalModelService.deleteModel(
        modelId: manifest.id,
        version: manifest.version,
      );
    });
  }

  /// Waits until one cancelled installation no longer owns its host download files.
  Future<void> _waitForInstallStop(
    core_proxy.LocalModelManifest manifest,
  ) async {
    for (;;) {
      final status = await widget.clients.servicesLocalModelService
          .getInstallStatus(modelId: manifest.id, version: manifest.version);
      if (status == null || !_isInstallRunning(status)) {
        return;
      }
      await Future<void>.delayed(const Duration(milliseconds: 100));
    }
  }

  /// Confirms and deletes one installed platform engine.
  Future<void> _deleteEngine(core_proxy.InstalledLocalEngine engine) async {
    final l10n = context.l10n;
    final confirmed = await _confirmDelete(
      title: l10n.localModelsDeleteEngineTitle,
      message: l10n.localModelsDeleteEngineMessage(
        engine.manifest.displayName,
        engine.manifest.version,
      ),
    );
    if (!mounted || !confirmed) {
      return;
    }
    await _runOperation(
      'engine:${engine.manifest.id}@${engine.manifest.version}',
      () async {
        await widget.clients.servicesLocalModelService.deleteEngine(
          engineId: engine.manifest.id,
          version: engine.manifest.version,
        );
      },
    );
  }

  /// Displays a destructive action confirmation dialog.
  Future<bool> _confirmDelete({
    required String title,
    required String message,
  }) async {
    final l10n = context.l10n;
    final result = await showDialog<bool>(
      context: context,
      builder: (context) => _LocalModelDialog(
        title: title,
        width: 420,
        child: Text(message),
        actions: <Widget>[
          SatinModalActionButton(
            onPressed: () => Navigator.of(context).pop(false),
            label: l10n.cancel,
          ),
          SatinModalActionButton(
            onPressed: () => Navigator.of(context).pop(true),
            icon: Icons.delete_outline,
            label: l10n.delete,
            destructive: true,
          ),
        ],
      ),
    );
    return result == true;
  }

  /// Opens the inference controls for an installed chat model.
  Future<void> _openChatInference(
    core_proxy.LocalModelCatalogStatus status,
  ) async {
    await showDialog<void>(
      context: context,
      builder: (context) =>
          _LocalChatInferenceDialog(clients: widget.clients, status: status),
    );
  }

  /// Scrolls catalog controls with lazily built model rows to maximize space.
  @override
  Widget build(BuildContext context) {
    final l10n = context.l10n;
    return FutureBuilder<_LocalModelSettingsData>(
      future: _future,
      builder: (context, snapshot) {
        if (!snapshot.hasData) {
          if (snapshot.hasError) {
            return Center(
              child: Padding(
                padding: const EdgeInsets.all(24),
                child: Column(
                  mainAxisSize: MainAxisSize.min,
                  children: [
                    Text(l10n.localModelsLoadFailed('${snapshot.error}')),
                    const SizedBox(height: 12),
                    SatinModalActionButton(
                      onPressed: _reload,
                      icon: Icons.refresh,
                      label: l10n.retry,
                    ),
                  ],
                ),
              ),
            );
          }
          return const Center(child: M3LoadingIndicator());
        }
        final data = snapshot.requireData;
        final statuses = _installStatuses ?? data.installStatuses;
        final source =
            data.registry.preferredSourceKind ??
            core_proxy.LocalModelSourceKind.huggingFace;
        bool matchesScope(core_proxy.LocalModelCatalogStatus status) {
          return switch (_scope) {
            _CatalogScope.all => true,
            _CatalogScope.installed => status.installedModel != null,
            _CatalogScope.downloads =>
              status.installedModel == null &&
                  statuses.any(
                    (task) =>
                        task.modelId == status.manifest.id &&
                        task.version == status.manifest.version &&
                        task.phase !=
                            core_proxy.LocalModelInstallPhase.completed,
                  ),
          };
        }

        final scoped = data.catalog.where(matchesScope).toList();
        final query = _catalogQuery.trim().toLowerCase();
        final visible = scoped.where((status) {
          final m = status.manifest;
          final searchable = [
            m.displayName,
            m.id,
            m.engine.value,
            _localEngineTitle(m.engine),
            _localModelDescription(l10n, m),
            ...m.languages,
            ...m.tags,
          ].join(' ').toLowerCase();
          return (_kind == null || m.kind.value == _kind) &&
              searchable.contains(query);
        }).toList();
        if (_scope == _CatalogScope.installed) {
          visible.sort(
            (first, second) => second.installedModel!.installedAtMs.compareTo(
              first.installedModel!.installedAtMs,
            ),
          );
        }
        return LayoutBuilder(
          builder: (context, constraints) {
            final horizontalPadding = constraints.maxWidth > 1056
                ? (constraints.maxWidth - 1024) / 2
                : 16.0;
            return CustomScrollView(
              slivers: [
                SliverPadding(
                  padding: EdgeInsets.fromLTRB(
                    horizontalPadding,
                    8,
                    horizontalPadding,
                    8,
                  ),
                  sliver: SliverToBoxAdapter(
                    child: _buildCatalogHeader(
                      context,
                      data,
                      source,
                      visible.length,
                    ),
                  ),
                ),
                SliverPadding(
                  padding: EdgeInsets.fromLTRB(
                    horizontalPadding,
                    0,
                    horizontalPadding,
                    24,
                  ),
                  sliver: SliverMainAxisGroup(
                    slivers: [
                      if (visible.isEmpty)
                        SliverToBoxAdapter(child: _buildEmptyCatalog(context))
                      else
                        SliverList.builder(
                          itemCount: visible.length,
                          itemBuilder: (context, index) {
                            final status = visible[index];
                            return KeyedSubtree(
                              key: ValueKey((
                                status.manifest.id,
                                status.manifest.version,
                              )),
                              child: _buildModelItem(
                                context,
                                status,
                                statuses,
                                data.registry,
                              ),
                            );
                          },
                        ),
                      SliverToBoxAdapter(
                        child: _buildInstalledEngines(context, data),
                      ),
                    ],
                  ),
                ),
              ],
            );
          },
        );
      },
    );
  }

  /// Keeps search, availability, and model purpose in one compact toolbar.
  Widget _buildCatalogHeader(
    BuildContext context,
    _LocalModelSettingsData data,
    core_proxy.LocalModelSourceKind source,
    int visibleCount,
  ) {
    final l10n = context.l10n;
    final satin = SettingsSatinPalette.of(Theme.of(context));
    final kinds = [
      null,
      core_proxy.LocalModelKind.chat,
      ...core_proxy.LocalModelKind.values.where(
        (kind) => kind != core_proxy.LocalModelKind.chat,
      ),
    ];
    final search = TextField(
      controller: _searchController,
      onChanged: (value) => setState(() => _catalogQuery = value),
      decoration:
          satinFieldDecoration(
            context,
            label: l10n.localModelsSearchCatalog,
            satin: satin,
          ).copyWith(
            prefixIcon: const Icon(Icons.search, size: 18),
            suffixIcon: _catalogQuery.isEmpty
                ? null
                : IconButton(
                    tooltip: l10n.clear,
                    icon: const Icon(Icons.close, size: 18),
                    onPressed: () {
                      _searchController.clear();
                      setState(() => _catalogQuery = '');
                    },
                  ),
          ),
    );
    final scopes = SatinSegmentedControl<_CatalogScope>(
      value: _scope,
      items: [
        (
          value: _CatalogScope.all,
          icon: null,
          label: l10n.localModelsFilterAll,
        ),
        (
          value: _CatalogScope.installed,
          icon: null,
          label: l10n.localModelsFilterInstalled,
        ),
        (
          value: _CatalogScope.downloads,
          icon: null,
          label: l10n.localModelsFilterDownloads,
        ),
      ],
      onChanged: (scope) => setState(() => _scope = scope),
    );
    return SatinSectionCard(
      title: l10n.localModelsCatalog,
      icon: Icons.widgets_outlined,
      margin: EdgeInsets.zero,
      action: Row(
        mainAxisSize: MainAxisSize.min,
        children: [
          PopupMenuButton<core_proxy.LocalModelSourceKind>(
            tooltip:
                '${l10n.localModelsDownloadSource}: ${_sourceKindTitle(l10n, source)}',
            icon: const Icon(Icons.cloud_download_outlined, size: 18),
            initialValue: source,
            onSelected: _setPreferredSource,
            itemBuilder: (_) => [
              for (final kind in _hubSources)
                CheckedPopupMenuItem(
                  value: kind,
                  checked: source == kind,
                  child: Text(_sourceKindTitle(l10n, kind)),
                ),
            ],
          ),
          SatinModalIconButton(
            icon: Icons.refresh,
            tooltip: l10n.refresh,
            onPressed: _reload,
          ),
        ],
      ),
      children: [
        LayoutBuilder(
          builder: (context, constraints) => constraints.maxWidth >= 680
              ? Row(
                  children: [
                    Expanded(child: search),
                    const SizedBox(width: 10),
                    SizedBox(width: 330, child: scopes),
                  ],
                )
              : Column(children: [search, const SizedBox(height: 8), scopes]),
        ),
        const SizedBox(height: 6),
        Wrap(
          spacing: 6,
          children: [
            for (final kind in kinds)
              _localModelChoice(
                context,
                label: kind == null
                    ? l10n.localModelsAllTypes
                    : _localModelKindTitle(l10n, kind),
                selected: _kind == kind?.value,
                onSelected: (_) => setState(() => _kind = kind?.value),
              ),
          ],
        ),
        const SizedBox(height: 4),
        Wrap(
          spacing: 8,
          runSpacing: 6,
          children: [
            SatinModalActionButton(
              icon: Icons.travel_explore_outlined,
              label: l10n.localModelsAddModel,
              onPressed: () => _openHubExploreDialog(context, source),
            ),
            if (data.fileImportEngines.isNotEmpty)
              SatinModalActionButton(
                icon: Icons.file_upload_outlined,
                label: l10n.localModelsImportFromDevice,
                onPressed: () => _openFileImport(data.fileImportEngines),
              ),
          ],
        ),
        const SizedBox(height: 8),
        Text(
          l10n.localModelsResultCount(visibleCount, data.catalog.length),
          style: Theme.of(context).textTheme.bodySmall,
        ),
      ],
    );
  }

  /// Keeps empty results actionable with a single filter reset.
  Widget _buildEmptyCatalog(BuildContext context) {
    final l10n = context.l10n;
    return Padding(
      padding: const EdgeInsets.symmetric(vertical: 28),
      child: Column(
        children: [
          const Icon(Icons.search_off_outlined, size: 26),
          const SizedBox(height: 8),
          Text(l10n.localModelsNoMatches, textAlign: TextAlign.center),
          const SizedBox(height: 10),
          SatinModalActionButton(
            label: l10n.localModelsResetFilters,
            onPressed: () {
              _searchController.clear();
              setState(() {
                _catalogQuery = '';
                _scope = _CatalogScope.all;
                _kind = null;
              });
            },
          ),
        ],
      ),
    );
  }

  /// Groups installed engines in a collapsible settings section.
  Widget _buildInstalledEngines(
    BuildContext context,
    _LocalModelSettingsData data,
  ) {
    final l10n = context.l10n;
    return SatinCollapsibleSectionCard(
      title: l10n.localModelsInstalledEngines,
      icon: Icons.developer_board_outlined,
      summaryChip: '${data.registry.installedEngines.length}',
      initiallyExpanded: false,
      margin: EdgeInsets.zero,
      children: [
        Text(
          '${data.target.platform.value} · ${data.target.architecture.value}',
          style: Theme.of(context).textTheme.bodySmall,
        ),
        if (data.registry.installedEngines.isEmpty)
          Text(l10n.localModelsNoInstalledEngines)
        else
          for (final engine in data.registry.installedEngines)
            _buildEngineItem(context, engine),
      ],
    );
  }

  /// Shows secondary metadata without crowding the model list.
  Future<void> _showModelDetails(
    core_proxy.LocalModelCatalogStatus status,
  ) async {
    final l10n = context.l10n;
    final m = status.manifest;
    await showDialog<void>(
      context: context,
      builder: (context) => _LocalModelDialog(
        title: m.displayName,
        icon: _modelKindIcon(m.kind),
        showClose: true,
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          mainAxisSize: MainAxisSize.min,
          children: [
            SelectableText(_localModelDescription(l10n, m)),
            const SizedBox(height: 16),
            SelectableText(
              '${m.id} @ ${m.version}',
              style: Theme.of(context).textTheme.bodySmall,
            ),
            const SizedBox(height: 12),
            Wrap(
              spacing: 8,
              runSpacing: 8,
              children: [
                _buildTagChip(
                  context,
                  icon: Icons.storage_outlined,
                  label: _formatBytes(_modelByteSize(m)),
                ),
                if (m.license.isNotEmpty)
                  _buildTagChip(
                    context,
                    icon: Icons.gavel_outlined,
                    label: m.license,
                  ),
                if (m.languages.isNotEmpty)
                  _buildTagChip(
                    context,
                    icon: Icons.translate_outlined,
                    label: m.languages.join(' / '),
                  ),
                _buildTagChip(
                  context,
                  icon: m.sources.isEmpty
                      ? Icons.description_outlined
                      : Icons.cloud_outlined,
                  label: m.sources.isEmpty
                      ? l10n.localModelsImportedFile
                      : _modelSourcesLabel(l10n, m.sources),
                ),
                if (status.installedEngine != null)
                  _buildTagChip(
                    context,
                    icon: Icons.developer_board_outlined,
                    label: l10n.localModelsEngineInstalled,
                  ),
              ],
            ),
          ],
        ),
      ),
    );
  }

  /// Builds one catalog model with installation and provider actions.
  Widget _buildModelItem(
    BuildContext context,
    core_proxy.LocalModelCatalogStatus status,
    List<core_proxy.LocalModelInstallStatus> installStatuses,
    core_proxy.LocalModelRegistrySnapshot registry,
  ) {
    final l10n = context.l10n;
    final manifest = status.manifest;
    final installed = status.installedModel != null;
    final installStatus = _findInstallStatus(manifest, installStatuses);
    final release = '${manifest.id}@${manifest.version}';
    final installing = _activeOperations.contains('install:$release');
    final deleting = _activeOperations.contains('delete:$release');
    final managing =
        deleting ||
        _activeOperations.contains('pause:$release') ||
        _activeOperations.contains('verify:$release') ||
        _activeOperations.contains('remove:$release');
    final phase = installStatus?.phase;
    final paused = phase == core_proxy.LocalModelInstallPhase.cancelled;
    final failed = phase == core_proxy.LocalModelInstallPhase.failed;
    final cancelling = phase == core_proxy.LocalModelInstallPhase.cancelling;
    final running = installStatus != null && _isInstallRunning(installStatus);
    final hasTask =
        !installed &&
        installStatus != null &&
        phase != core_proxy.LocalModelInstallPhase.completed;
    final busy = running || installing || managing;
    final custom = registry.customModels.any(
      (m) => m.id == manifest.id && m.version == manifest.version,
    );
    final fileImport = manifest.sources.isEmpty;
    final colors = Theme.of(context).colorScheme;
    final stateLabel = !status.platformCompatible
        ? l10n.localModelsPlatformIncompatible
        : installed
        ? l10n.localModelsModelInstalled
        : cancelling
        ? l10n.localModelsCancelling
        : running || installing
        ? l10n.localModelsInstalling
        : failed
        ? l10n.localModelsDownloadFailed
        : paused
        ? l10n.localModelsDownloadPausedLabel
        : l10n.localModelsModelNotInstalled;
    final stateColor = !status.platformCompatible || failed
        ? colors.error
        : installed || running || installing
        ? colors.primary
        : colors.onSurfaceVariant;
    final actions = Wrap(
      spacing: 6,
      runSpacing: 6,
      children: [
        if (running && !installed)
          SatinModalActionButton(
            label: l10n.localModelsPauseDownload,
            icon: Icons.pause,
            onPressed: cancelling || managing
                ? null
                : () => _pauseInstall(manifest),
          )
        else if (!installed && (status.platformCompatible || installing))
          SatinModalActionButton(
            label: installing
                ? l10n.localModelsInstalling
                : paused
                ? l10n.localModelsResumeDownload
                : failed
                ? l10n.retry
                : l10n.localModelsInstall,
            icon: paused ? Icons.play_arrow : Icons.download_outlined,
            tonal: true,
            onPressed: busy ? null : () => _install(manifest),
          ),
        if (installed && manifest.kind == core_proxy.LocalModelKind.chat)
          SatinModalActionButton(
            label: l10n.localModelsRunChat,
            icon: Icons.play_arrow,
            tonal: true,
            onPressed: !busy && status.platformCompatible
                ? () => _openChatInference(status)
                : null,
          ),
        if (installed && manifest.kind == core_proxy.LocalModelKind.redaction)
          SatinModalActionButton(
            label: l10n.localModelsVerifyModel,
            icon: Icons.verified_outlined,
            tonal: true,
            onPressed: busy ? null : () => _verify(manifest),
          ),
      ],
    );
    return SatinSectionCard(
      title: manifest.displayName,
      icon: _modelKindIcon(manifest.kind),
      margin: const EdgeInsets.only(bottom: 8),
      action: PopupMenuButton<_ModelAction>(
        tooltip: l10n.localModelsMoreActions,
        iconSize: 18,
        onSelected: (action) {
          switch (action) {
            case _ModelAction.details:
              unawaited(_showModelDetails(status));
            case _ModelAction.verify:
              unawaited(_verify(manifest));
            case _ModelAction.delete:
              unawaited(_deleteModel(manifest));
            case _ModelAction.remove:
              unawaited(_removeCustomModel(manifest));
          }
        },
        itemBuilder: (_) => [
          PopupMenuItem(
            value: _ModelAction.details,
            child: Text(l10n.localModelsDetails),
          ),
          if (installed && manifest.kind != core_proxy.LocalModelKind.redaction)
            PopupMenuItem(
              value: _ModelAction.verify,
              enabled: !busy,
              child: Text(l10n.localModelsVerifyModelAndEngine),
            ),
          if (installed || hasTask)
            PopupMenuItem(
              value: _ModelAction.delete,
              enabled:
                  !managing && (installed ? !busy : !installing || running),
              child: Text(
                installed
                    ? l10n.localModelsDeleteModel
                    : l10n.localModelsDeleteDownload,
              ),
            ),
          if (custom && !fileImport)
            PopupMenuItem(
              value: _ModelAction.remove,
              enabled: !busy,
              child: Text(l10n.localModelsRemoveFromCatalog),
            ),
        ],
      ),
      children: [
        if (!fileImport) ...[
          Text(
            _localModelDescription(l10n, manifest),
            maxLines: 2,
            overflow: TextOverflow.ellipsis,
            style: Theme.of(
              context,
            ).textTheme.bodySmall?.copyWith(color: colors.onSurfaceVariant),
          ),
          const SizedBox(height: 8),
        ],
        LayoutBuilder(
          builder: (context, constraints) {
            final metadata = Wrap(
              spacing: 6,
              runSpacing: 5,
              children: [
                _buildTagChip(
                  context,
                  icon: installed
                      ? Icons.check_circle_outline
                      : Icons.info_outline,
                  label: stateLabel,
                  color: stateColor,
                ),
                _buildTagChip(
                  context,
                  icon: _modelKindIcon(manifest.kind),
                  label: _localModelKindTitle(l10n, manifest.kind),
                ),
                _buildTagChip(
                  context,
                  icon: Icons.developer_board_outlined,
                  label: _localEngineTitle(manifest.engine),
                ),
                if (_modelByteSize(manifest) > 0)
                  _buildTagChip(
                    context,
                    icon: Icons.storage_outlined,
                    label: _formatBytes(_modelByteSize(manifest)),
                  ),
                if (fileImport)
                  _buildTagChip(
                    context,
                    icon: Icons.description_outlined,
                    label: l10n.localModelsImportedFile,
                  )
                else if (custom)
                  _buildTagChip(
                    context,
                    icon: Icons.person_outline,
                    label: l10n.localModelsCustomBadge,
                  ),
              ],
            );
            if (actions.children.isEmpty) return metadata;
            if (constraints.maxWidth >= 590) {
              return Row(
                children: [
                  Expanded(child: metadata),
                  const SizedBox(width: 12),
                  Flexible(child: actions),
                ],
              );
            }
            return Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [metadata, const SizedBox(height: 8), actions],
            );
          },
        ),
        if (managing && !hasTask) ...[
          const SizedBox(height: 8),
          LinearProgressIndicator(semanticsLabel: l10n.loading),
        ],
        if (hasTask) ...[
          const SizedBox(height: 10),
          _buildDownloadProgress(context, installStatus),
        ],
      ],
    );
  }

  /// Displays the current phase and byte progress of one installation.
  Widget _buildDownloadProgress(
    BuildContext context,
    core_proxy.LocalModelInstallStatus task,
  ) {
    final l10n = context.l10n;
    final theme = Theme.of(context);
    final satin = SettingsSatinPalette.of(theme);
    final read = _formatBytes(task.downloadedBytes);
    final total = _formatBytes(task.totalBytes);
    final ratio = task.totalBytes > 0
        ? (task.downloadedBytes / task.totalBytes).clamp(0.0, 1.0)
        : null;
    final label = switch (task.phase) {
      core_proxy.LocalModelInstallPhase.preparing => l10n.localModelsInstalling,
      core_proxy.LocalModelInstallPhase.cancelling =>
        l10n.localModelsCancelling,
      core_proxy.LocalModelInstallPhase.cancelled =>
        l10n.localModelsDownloadPaused(read, total),
      core_proxy.LocalModelInstallPhase.failed =>
        l10n.localModelsDownloadFailed,
      core_proxy.LocalModelInstallPhase.completed =>
        l10n.localModelsModelInstalled,
      core_proxy.LocalModelInstallPhase.engine ||
      core_proxy.LocalModelInstallPhase.model =>
        ratio == 1
            ? l10n.localModelsDownloadInstalling
            : l10n.localModelsDownloading(read, total),
    };
    return DecoratedBox(
      decoration: BoxDecoration(
        color: satin.trackFill,
        border: Border.all(color: satin.trackBorder),
        borderRadius: BorderRadius.circular(9),
      ),
      child: Padding(
        padding: const EdgeInsets.all(9),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            Row(
              children: [
                Expanded(child: Text(label, style: theme.textTheme.bodySmall)),
                if (ratio != null)
                  Text(
                    '${(ratio * 100).toStringAsFixed(0)}%',
                    style: theme.textTheme.labelSmall,
                  ),
              ],
            ),
            const SizedBox(height: 6),
            LinearProgressIndicator(
              borderRadius: BorderRadius.circular(4),
              minHeight: 4,
              semanticsLabel: label,
              value: _isInstallRunning(task) ? ratio : ratio ?? 0,
            ),
            if (task.currentFile case final file?) ...[
              const SizedBox(height: 5),
              Text(
                file,
                maxLines: 1,
                overflow: TextOverflow.ellipsis,
                style: theme.textTheme.bodySmall,
              ),
            ],
            if (task.error case final error?
                when task.phase ==
                    core_proxy.LocalModelInstallPhase.failed) ...[
              const SizedBox(height: 5),
              SelectableText(
                error,
                style: theme.textTheme.bodySmall?.copyWith(
                  color: theme.colorScheme.error,
                ),
              ),
            ],
          ],
        ),
      ),
    );
  }

  /// Builds one installed engine row with target, size, and deletion controls.
  Widget _buildEngineItem(
    BuildContext context,
    core_proxy.InstalledLocalEngine engine,
  ) {
    final l10n = context.l10n;
    return Padding(
      padding: const EdgeInsets.only(top: 8),
      child: SatinSectionCard(
        margin: EdgeInsets.zero,
        title: '${engine.manifest.displayName} ${engine.manifest.version}',
        action: SatinModalIconButton(
          onPressed: _activeOperations.isEmpty
              ? () => _deleteEngine(engine)
              : null,
          icon: Icons.delete_outline,
          tooltip: l10n.localModelsDeleteEngine,
        ),
        children: [
          Text(
            '${engine.artifact.target.platform.value} · ${engine.artifact.target.architecture.value} · ${_formatBytes(engine.artifact.byteSize)}',
            style: Theme.of(context).textTheme.bodySmall,
          ),
        ],
      ),
    );
  }
}

/// Builds a compact Satin metadata label with a matching icon.
Widget _buildTagChip(
  BuildContext context, {
  required IconData icon,
  required String label,
  Color? color,
}) {
  final theme = Theme.of(context);
  final satin = SettingsSatinPalette.of(theme);
  final foreground = color ?? theme.colorScheme.onSurfaceVariant;
  return DecoratedBox(
    decoration: BoxDecoration(
      color: satin.trackFill,
      borderRadius: BorderRadius.circular(6),
    ),
    child: Padding(
      padding: const EdgeInsets.symmetric(horizontal: 6, vertical: 3),
      child: Row(
        mainAxisSize: MainAxisSize.min,
        children: [
          Icon(icon, size: 12, color: foreground),
          const SizedBox(width: 4),
          Flexible(
            child: Text(
              label,
              style: theme.textTheme.labelSmall?.copyWith(color: foreground),
            ),
          ),
        ],
      ),
    ),
  );
}

/// Builds a keyboard-accessible filter pill with shared Satin colors.
Widget _localModelChoice(
  BuildContext context, {
  required String label,
  required bool selected,
  required ValueChanged<bool>? onSelected,
}) {
  final satin = SettingsSatinPalette.of(Theme.of(context));
  return ChoiceChip(
    label: Text(label),
    labelStyle: Theme.of(context).textTheme.labelSmall,
    selected: selected,
    showCheckmark: false,
    onSelected: onSelected,
    backgroundColor: satin.trackFill,
    selectedColor: satin.primaryFill,
    side: BorderSide(color: selected ? satin.primaryBorder : satin.trackBorder),
    shape: RoundedRectangleBorder(borderRadius: BorderRadius.circular(9)),
    visualDensity: VisualDensity.compact,
  );
}

/// Returns whether one installation status still owns Host download resources.
bool _isInstallRunning(core_proxy.LocalModelInstallStatus status) {
  return switch (status.phase) {
    core_proxy.LocalModelInstallPhase.preparing ||
    core_proxy.LocalModelInstallPhase.engine ||
    core_proxy.LocalModelInstallPhase.model ||
    core_proxy.LocalModelInstallPhase.cancelling => true,
    core_proxy.LocalModelInstallPhase.cancelled ||
    core_proxy.LocalModelInstallPhase.completed ||
    core_proxy.LocalModelInstallPhase.failed => false,
  };
}

/// Returns a compact label listing all download sources declared by one manifest.
String _modelSourcesLabel(
  AppLocalizations l10n,
  List<core_proxy.LocalModelSource> sources,
) {
  final labels = <String>{};
  for (final source in sources) {
    labels.add(_sourceKindTitle(l10n, source.kind));
  }
  return labels.join(' / ');
}

const _hubSources = [
  core_proxy.LocalModelSourceKind.huggingFace,
  core_proxy.LocalModelSourceKind.modelScope,
  core_proxy.LocalModelSourceKind.hfMirror,
];

/// Returns the localized title for one model download source kind.
String _sourceKindTitle(
  AppLocalizations l10n,
  core_proxy.LocalModelSourceKind kind,
) {
  return switch (kind) {
    core_proxy.LocalModelSourceKind.huggingFace =>
      l10n.localModelsSourceHuggingFace,
    core_proxy.LocalModelSourceKind.modelScope =>
      l10n.localModelsSourceModelScope,
    core_proxy.LocalModelSourceKind.hfMirror => l10n.localModelsSourceHfMirror,
    core_proxy.LocalModelSourceKind.directHttp =>
      l10n.localModelsSourceDirectHttp,
  };
}

/// Returns the localized category title for one local model kind.
String _localModelKindTitle(
  AppLocalizations l10n,
  core_proxy.LocalModelKind kind,
) {
  return switch (kind) {
    core_proxy.LocalModelKind.speechToText =>
      l10n.localModelsCategorySpeechToText,
    core_proxy.LocalModelKind.textToSpeech =>
      l10n.localModelsCategoryTextToSpeech,
    core_proxy.LocalModelKind.chat => l10n.localModelsCategoryChat,
    core_proxy.LocalModelKind.embedding => l10n.localModelsCategoryEmbedding,
    core_proxy.LocalModelKind.redaction => l10n.localModelsCategoryRedaction,
  };
}

/// Returns the localized description for one exact built-in local model or custom description.
String _localModelDescription(
  AppLocalizations l10n,
  core_proxy.LocalModelManifest manifest,
) {
  return switch (manifest.id) {
    'operit-privacy-tinybert' => l10n.localModelDescriptionPrivacyTinyBert,
    'sherpa-onnx-streaming-zipformer-bilingual-zh-en-2023-02-20' =>
      l10n.localModelDescriptionSherpaOnnxStreamingStt,
    'vits-zh-aishell3-int8' => l10n.localModelDescriptionSherpaOnnxVitsAishell3,
    'sherpa-onnx-vits-zh-ll' => l10n.localModelDescriptionSherpaOnnxVitsZhLl,
    'matcha-icefall-zh-baker' =>
      l10n.localModelDescriptionSherpaOnnxMatchaBaker,
    'kitten-nano-en-v0_8-int8' =>
      l10n.localModelDescriptionSherpaOnnxKittenNano,
    'sherpa-onnx-web-paraformer-small-zh-en' =>
      l10n.localModelDescriptionSherpaOnnxWebParaformer,
    'sherpa-onnx-web-vits-piper-en-us-libritts-r-medium' =>
      l10n.localModelDescriptionSherpaOnnxWebVitsPiper,
    _ =>
      manifest.description.isNotEmpty
          ? manifest.description
          : manifest.displayName,
  };
}

/// Returns the display name of a local inference engine.
String _localEngineTitle(core_proxy.LocalEngineKind engine) => switch (engine) {
  core_proxy.LocalEngineKind.llamaCpp => 'llama.cpp',
  core_proxy.LocalEngineKind.mnn => 'MNN',
  core_proxy.LocalEngineKind.sherpaOnnx => 'sherpa-onnx',
  core_proxy.LocalEngineKind.sherpaNcnn => 'sherpa-ncnn',
  core_proxy.LocalEngineKind.piper => 'Piper',
  core_proxy.LocalEngineKind.onnxRuntime => 'ONNX Runtime',
};

enum _CatalogScope { all, installed, downloads }

enum _ModelAction { details, verify, delete, remove }

class _LocalModelSettingsData {
  const _LocalModelSettingsData({
    required this.catalog,
    required this.registry,
    required this.target,
    required this.installStatuses,
    required this.fileImportEngines,
  });

  final List<core_proxy.LocalModelCatalogStatus> catalog;
  final core_proxy.LocalModelRegistrySnapshot registry;
  final core_proxy.LocalPlatformTarget target;
  final List<core_proxy.LocalModelInstallStatus> installStatuses;
  final List<core_proxy.LocalEngineKind> fileImportEngines;
}

/// Finds the active or persisted installation status for one exact model release.
core_proxy.LocalModelInstallStatus? _findInstallStatus(
  core_proxy.LocalModelManifest manifest,
  List<core_proxy.LocalModelInstallStatus> statuses,
) {
  for (final status in statuses) {
    if (status.modelId == manifest.id && status.version == manifest.version) {
      return status;
    }
  }
  return null;
}

/// Returns an icon for one local model capability.
IconData _modelKindIcon(core_proxy.LocalModelKind kind) {
  return switch (kind) {
    core_proxy.LocalModelKind.speechToText => Icons.mic_outlined,
    core_proxy.LocalModelKind.textToSpeech => Icons.record_voice_over_outlined,
    core_proxy.LocalModelKind.chat => Icons.chat_bubble_outline,
    core_proxy.LocalModelKind.embedding => Icons.data_array_outlined,
    core_proxy.LocalModelKind.redaction => Icons.shield_outlined,
  };
}

/// Calculates the declared byte size of one model manifest.
int _modelByteSize(core_proxy.LocalModelManifest manifest) {
  var total = 0;
  for (final file in manifest.files) {
    total += file.byteSize;
  }
  return total;
}

/// Formats a byte count using a compact binary unit.
String _formatBytes(int bytes) {
  const kib = 1024;
  const mib = 1024 * kib;
  const gib = 1024 * mib;
  if (bytes >= gib) {
    return '${(bytes / gib).toStringAsFixed(2)} GiB';
  }
  if (bytes >= mib) {
    return '${(bytes / mib).toStringAsFixed(1)} MiB';
  }
  if (bytes >= kib) {
    return '${(bytes / kib).toStringAsFixed(1)} KiB';
  }
  return '$bytes B';
}
