// ignore_for_file: file_names

import 'package:operit2/l10n/AppLocalization.dart';
import 'dart:convert';

import 'package:flutter/material.dart';
import 'package:operit_ui/operit_ui.dart' show OperitFontWeight;

import '../../../../core/bridge/ProxyCoreRuntimeBridge.dart';
import '../../../../core/link/CoreLinkProtocol.dart';
import '../../../../core/logging/ClientLogger.dart';
import '../../../../core/proxy/generated/CoreProxyClients.g.dart';
import '../../../../core/proxy/generated/CoreProxyModels.g.dart' as core_proxy;
import '../../../common/components/M3LoadingIndicator.dart';
import '../../../theme/OperitFormStyles.dart';
import '../../chat/tts/TtsPlaybackController.dart';
import '../components/ApiKeyTextField.dart';
import '../components/SettingsControlStyles.dart';
import '../components/SettingsSatinControls.dart';
import '../model/ProviderLogo.dart';
import '../model/ProviderTypePicker.dart';

part 'SpeechWorkspaceComponents.dart';
part 'TtsCleanerDialog.dart';
part 'TtsProviderWidgets.dart';
part 'TtsProviderWorkspace.dart';
part 'TtsSettingsModels.dart';
part 'SttProviderWidgets.dart';
part 'SttProviderWorkspace.dart';

/// A failed selection read must leave the provider list available for repair.
Future<String?> _readTtsSelection(
  GeneratedPreferencesTtsConfigManagerCoreProxy manager,
) async {
  try {
    return await manager.getCurrentTtsConfigId();
  } on CoreLinkError catch (error) {
    if (ClientLogger.isInitialized) {
      ClientLogger.w(
        'Cannot read the global TTS selection',
        tag: 'TtsSettings',
        error: error,
      );
    }
    return null;
  }
}

/// Section widget that manages TTS providers and voices.
class TtsProviderSection extends StatefulWidget {
  const TtsProviderSection({
    super.key,
    GeneratedCoreProxyClients? clients,
    this.initiallyExpanded = true,
  }) : clients =
           clients ?? const GeneratedCoreProxyClients(ProxyCoreRuntimeBridge());

  final GeneratedCoreProxyClients clients;
  final bool initiallyExpanded;

  @override
  State<TtsProviderSection> createState() => _TtsProviderSectionState();
}

class _TtsProviderSectionState extends State<TtsProviderSection> {
  Future<_TtsSectionData>? _future;
  String? _currentTtsConfigId;

  @override
  void initState() {
    super.initState();
    _reload();
  }

  void _reload() {
    if (!mounted) return;
    setState(() {
      _future = _loadData();
    });
  }

  /// Loads provider data and initializes the independently updated selection.
  Future<_TtsSectionData> _loadData() async {
    final ttsManager = widget.clients.preferencesTtsConfigManager;
    final host = await widget.clients.servicesRuntimeHostInfoService
        .runtimeHostDescriptor();
    final ttsConfigs = await ttsManager.getAllTtsConfigs();
    final currentTtsConfigId = await _readTtsSelection(ttsManager);
    final catalog = await ttsManager.getProviderCatalogEntries();
    final ttsProviderCatalogEntries = [
      for (final entry in catalog)
        if (host.systemTtsPlaybackHost || !_isSystemProviderType(entry.providerTypeId))
          entry,
    ];
    if (ttsProviderCatalogEntries.isEmpty) {
      throw StateError('TTS provider catalog is empty');
    }
    _currentTtsConfigId = currentTtsConfigId;
    return _TtsSectionData(
      configs: [
        for (final config in ttsConfigs)
          if (host.systemTtsPlaybackHost || !_isSystemProviderType(config.providerType))
            config,
      ],
      providerCatalogEntries: ttsProviderCatalogEntries,
    );
  }

  Future<void> _createProviderConfig(
    List<core_proxy.TtsProviderCatalogEntry> providerCatalogEntries,
  ) async {
    final created = await _TtsCreateWorkspace.open(
      context: context,
      providerCatalogEntries: providerCatalogEntries,
    );
    if (created == null) {
      return;
    }
    final manager = widget.clients.preferencesTtsConfigManager;
    try {
      await manager.createTtsConfig(config: created);
      _reload();
    } on CoreLinkError catch (error) {
      if (!mounted) return;
      ScaffoldMessenger.of(
        context,
      ).showSnackBar(SnackBar(content: Text(error.message)));
    }
  }

  Future<void> _openProviderWorkspace(
    _TtsProviderGroup group,
    List<core_proxy.TtsProviderCatalogEntry> providerCatalogEntries,
    String? currentConfigId,
  ) async {
    await _TtsProviderWorkspace.open(
      context: context,
      clients: widget.clients,
      initialGroup: group,
      initialCurrentConfigId: currentConfigId,
      providerCatalogEntries: providerCatalogEntries,
      onChanged: _reload,
      onCurrentChanged: (id) {
        if (mounted) setState(() => _currentTtsConfigId = id);
      },
    );
  }

  /// Builds the single-layer TTS provider card list.
  @override
  Widget build(BuildContext context) {
    final l10n = context.l10n;
    return FutureBuilder<_TtsSectionData>(
      future: _future,
      builder: (context, snapshot) {
        if (snapshot.connectionState != ConnectionState.done) {
          return const Center(child: M3LoadingIndicator());
        }
        if (snapshot.hasError) {
          return Center(
            child: Text(l10n.speechLoadConfigFailed(snapshot.error.toString())),
          );
        }
        final data = snapshot.data!;
        final currentConfigId = _currentTtsConfigId;
        final groups = _ttsProviderGroups(data.configs);
        return SatinCollapsibleSectionCard(
          title: l10n.speechTtsProviders,
          initiallyExpanded: widget.initiallyExpanded,
          leadingBuilder: (context, expanded, hovered) => SatinAiGlyph(
            kind: SatinAiGlyphKind.ttsWave,
            active: expanded,
            hovered: hovered,
          ),
          action: SettingsSectionAddButton(
            tooltip: l10n.speechAddTtsProvider,
            onPressed: () => _createProviderConfig(data.providerCatalogEntries),
          ),
          children: <Widget>[
            _TtsProviderManager(
              groups: groups,
              providerCatalogEntries: data.providerCatalogEntries,
              currentConfigId: currentConfigId,
              onOpenProvider: (group) => _openProviderWorkspace(
                group,
                data.providerCatalogEntries,
                currentConfigId,
              ),
            ),
            if (groups.isNotEmpty) const Divider(height: 16),
            SatinActionTile(
              icon: Icons.cleaning_services_outlined,
              title: l10n.speechCleanerTitle,
              subtitle: l10n.speechCleanerSubtitle,
              onTap: () => showDialog<void>(
                context: context,
                builder: (_) => _TtsCleanerDialog(
                  manager: widget.clients.preferencesTtsConfigManager,
                ),
              ),
            ),
          ],
        );
      },
    );
  }
}

/// Section widget that manages STT providers.
class SttProviderSection extends StatefulWidget {
  const SttProviderSection({
    super.key,
    GeneratedCoreProxyClients? clients,
    this.initiallyExpanded = true,
  }) : clients =
           clients ?? const GeneratedCoreProxyClients(ProxyCoreRuntimeBridge());

  final GeneratedCoreProxyClients clients;
  final bool initiallyExpanded;

  @override
  State<SttProviderSection> createState() => _SttProviderSectionState();
}

class _SttProviderSectionState extends State<SttProviderSection> {
  Future<_SttSectionData>? _future;
  String? _currentSttConfigId;

  @override
  void initState() {
    super.initState();
    _reload();
  }

  /// Refreshes provider data only while this settings section is mounted.
  void _reload() {
    if (!mounted) {
      return;
    }
    setState(() {
      _future = _loadData();
    });
  }

  Future<_SttSectionData> _loadData() async {
    final sttManager = widget.clients.preferencesSttConfigManager;
    final sttConfigs = await sttManager.getAllSttConfigs();
    final currentSttConfigId = await sttManager.getSelectedSttConfigId();
    final sttProviderCatalogEntries = await sttManager
        .getProviderCatalogEntries();
    if (sttProviderCatalogEntries.isEmpty) {
      throw StateError('STT provider catalog is empty');
    }
    final modelsByProviderType = <String, List<core_proxy.AvailableSttModel>>{};
    for (final providerType
        in sttConfigs.map((config) => config.providerType.trim()).toSet()) {
      if (providerType.isEmpty) {
        continue;
      }
      modelsByProviderType[providerType] = await sttManager
          .getAvailableSttModels(providerTypeId: providerType);
    }
    _currentSttConfigId = currentSttConfigId;
    return _SttSectionData(
      sttConfigs: sttConfigs,
      sttProviderCatalogEntries: sttProviderCatalogEntries,
      modelsByProviderType: modelsByProviderType,
    );
  }

  /// Updates the selection without reloading providers or their models.
  Future<void> _setCurrentSttConfigId(String id) async {
    final currentId = await widget.clients.preferencesSttConfigManager
        .setCurrentSttConfigId(id: id);
    if (!mounted) return;
    setState(() => _currentSttConfigId = currentId);
  }

  /// Creates or updates one STT provider configuration.
  Future<void> _saveSttConfig(core_proxy.SttConfig config) async {
    await _runSttOperation(() async {
      final manager = widget.clients.preferencesSttConfigManager;
      if (config.id.isEmpty) {
        await manager.createSttConfig(config: config);
      } else {
        await manager.updateSttConfig(config: config);
      }
      _reload();
    });
  }

  /// Opens the unified STT provider workspace for creation or editing.
  Future<void> _openSttProviderWorkspace(
    _SttSectionData data,
    core_proxy.SttConfig? config,
  ) async {
    final result = await _SttProviderWorkspace.open(
      context: context,
      config: config,
      isCurrent: config != null && config.id == _currentSttConfigId,
      configuredProviderTypeIds: data.sttConfigs
          .map((item) => item.providerType)
          .toSet(),
      providerCatalogEntries: data.sttProviderCatalogEntries,
      loadModels: (providerTypeId) => widget.clients.preferencesSttConfigManager
          .getAvailableSttModels(providerTypeId: providerTypeId),
      onSetCurrent: _setCurrentSttConfigId,
    );
    switch (result) {
      case null:
        return;
      case _SttWorkspaceSaved(:final config):
        await _saveSttConfig(config);
      case _SttWorkspaceDeleted(:final config):
        await _deleteSttProviderConfig(config);
    }
  }

  /// Deletes one inactive STT provider configuration confirmed in the workspace.
  Future<void> _deleteSttProviderConfig(core_proxy.SttConfig config) async {
    final l10n = context.l10n;
    if (config.id == _currentSttConfigId) {
      ScaffoldMessenger.of(context).showSnackBar(
        SnackBar(content: Text(l10n.speechSttCurrentCannotDelete)),
      );
      return;
    }
    await _runSttOperation(() async {
      await widget.clients.preferencesSttConfigManager.deleteSttConfig(
        id: config.id,
      );
      _reload();
    });
  }

  /// Persists STT changes independently of the section's UI lifecycle.
  Future<void> _runSttOperation(Future<void> Function() operation) async {
    try {
      await operation();
    } catch (error) {
      if (!mounted) {
        return;
      }
      final l10n = context.l10n;
      ScaffoldMessenger.of(context).showSnackBar(
        SnackBar(content: Text(l10n.speechSttFailed(error.toString()))),
      );
    }
  }

  @override
  Widget build(BuildContext context) {
    final l10n = context.l10n;
    return FutureBuilder<_SttSectionData>(
      future: _future,
      builder: (context, snapshot) {
        if (snapshot.connectionState != ConnectionState.done) {
          return const Center(child: M3LoadingIndicator());
        }
        if (snapshot.hasError) {
          return Center(
            child: Text(l10n.speechLoadConfigFailed(snapshot.error.toString())),
          );
        }
        final data = snapshot.data!;
        return SatinCollapsibleSectionCard(
          title: l10n.speechSttProviders,
          initiallyExpanded: widget.initiallyExpanded,
          leadingBuilder: (context, expanded, hovered) => SatinAiGlyph(
            kind: SatinAiGlyphKind.sttMic,
            active: expanded,
            hovered: hovered,
          ),
          action: SettingsSectionAddButton(
            tooltip: l10n.speechAddSttProvider,
            onPressed: () => _openSttProviderWorkspace(data, null),
          ),
          children: <Widget>[
            _SttProviderManager(
              configs: data.sttConfigs,
              currentConfigId: _currentSttConfigId,
              providerCatalogEntries: data.sttProviderCatalogEntries,
              modelsByProviderType: data.modelsByProviderType,
              onOpenProvider: (config) =>
                  _openSttProviderWorkspace(data, config),
            ),
          ],
        );
      },
    );
  }
}

/// Standalone panel displaying both TTS and STT settings.
class TtsSettingsPanel extends StatelessWidget {
  const TtsSettingsPanel({super.key, GeneratedCoreProxyClients? clients})
    : clients =
          clients ?? const GeneratedCoreProxyClients(ProxyCoreRuntimeBridge());

  final GeneratedCoreProxyClients clients;

  @override
  Widget build(BuildContext context) {
    return ListView(
      padding: const EdgeInsets.fromLTRB(16, 12, 16, 20),
      children: <Widget>[
        TtsProviderSection(clients: clients, initiallyExpanded: true),
        SttProviderSection(clients: clients, initiallyExpanded: true),
      ],
    );
  }
}
