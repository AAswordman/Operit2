// ignore_for_file: file_names

import 'dart:convert';

import 'package:flutter/material.dart';

import '../../../../core/bridge/ProxyCoreRuntimeBridge.dart';
import '../../../../core/link/CoreLinkProtocol.dart';
import '../../../../core/proxy/generated/CoreProxyClients.g.dart';
import '../../../../core/proxy/generated/CoreProxyModels.g.dart' as core_proxy;
import '../../../../l10n/generated/app_localizations.dart';
import '../../../common/components/M3LoadingIndicator.dart';
import '../../../theme/OperitFormStyles.dart';
import '../../../theme/OperitGlassSurface.dart';
import '../../chat/tts/TtsPlaybackController.dart';
import '../components/ApiKeyTextField.dart';
import '../components/SettingsControlStyles.dart';

part 'TtsProviderWidgets.dart';
part 'TtsProviderDialogs.dart';
part 'TtsSettingsModels.dart';
part 'SttProviderWidgets.dart';
part 'SttProviderDialogs.dart';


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
  late String _currentTtsConfigId;
  String? _testingTtsConfigId;
  final Set<String> _expandedProviderKeys = <String>{};
  bool _providerExpansionInitialized = false;

  @override
  void initState() {
    super.initState();
    _reload();
  }

  void _reload() {
    setState(() {
      _future = _loadData();
    });
  }

  /// Loads provider data and initializes the independently updated selection.
  Future<_TtsSectionData> _loadData() async {
    final ttsManager = widget.clients.preferencesTtsConfigManager;
    final ttsConfigs = await ttsManager.getAllTtsConfigs();
    final currentTtsConfigId = await ttsManager.getCurrentTtsConfigId();
    final ttsProviderCatalogEntries = await ttsManager
        .getProviderCatalogEntries();
    if (ttsProviderCatalogEntries.isEmpty) {
      throw StateError('TTS provider catalog is empty');
    }
    _currentTtsConfigId = currentTtsConfigId;
    return _TtsSectionData(
      configs: ttsConfigs,
      providerCatalogEntries: ttsProviderCatalogEntries,
    );
  }

  /// Updates the persisted selection without replacing the expanded provider tree.
  Future<void> _setCurrentTtsConfigId(String id) async {
    final currentConfigId = await widget.clients.preferencesTtsConfigManager
        .setCurrentTtsConfigId(id: id);
    if (!mounted) {
      return;
    }
    setState(() {
      _currentTtsConfigId = currentConfigId;
    });
  }

  Future<void> _testTtsConfig(core_proxy.CoreOperitModelTtsConfigTtsConfig config) async {
    final l10n = AppLocalizations.of(context)!;
    final configId = config.id.trim();
    if (configId.isEmpty) {
      ScaffoldMessenger.of(
        context,
      ).showSnackBar(SnackBar(content: Text(l10n.speechTtsMissingId)));
      return;
    }
    setState(() {
      _testingTtsConfigId = configId;
    });
    try {
      await TtsPlaybackController.instance.speakWithConfig(
        bridge: widget.clients.bridge,
        ttsConfigId: configId,
        text: l10n.speechTestText,
        title: l10n.speechPreviewTitle(_ttsConfigModelVoiceText(config)),
        interrupt: true,
      );
      if (!mounted) {
        return;
      }
      ScaffoldMessenger.of(
        context,
      ).showSnackBar(SnackBar(content: Text(l10n.speechTtsPreviewPlaying)));
    } catch (error) {
      if (!mounted) {
        return;
      }
      ScaffoldMessenger.of(
        context,
      ).showSnackBar(SnackBar(content: Text(l10n.speechPreviewFailed(error.toString()))));
    } finally {
      if (mounted && _testingTtsConfigId == configId) {
        setState(() {
          _testingTtsConfigId = null;
        });
      }
    }
  }

  /// Persists a voice configuration and reports validation errors from Core.
  Future<void> _save(core_proxy.CoreOperitModelTtsConfigTtsConfig config) async {
    final manager = widget.clients.preferencesTtsConfigManager;
    try {
      if (config.id.isEmpty) {
        await manager.createTtsConfig(config: config);
      } else {
        await manager.updateTtsConfig(config: config);
      }
      if (mounted) _reload();
    } on CoreLinkError catch (error) {
      if (!mounted) return;
      ScaffoldMessenger.of(context).showSnackBar(
        SnackBar(content: Text(error.message)),
      );
    }
  }

  /// Deletes an independent voice configuration while protecting the current one.
  Future<void> _delete(
    core_proxy.CoreOperitModelTtsConfigTtsConfig config,
    String currentConfigId,
  ) async {
    final l10n = AppLocalizations.of(context)!;
    if (_ttsConfigDeleteBlockedReason(config, currentConfigId, l10n)
        case final reason?) {
      if (!mounted) {
        return;
      }
      ScaffoldMessenger.of(
        context,
      ).showSnackBar(SnackBar(content: Text(reason)));
      return;
    }
    try {
      await widget.clients.preferencesTtsConfigManager.deleteTtsConfig(
        id: config.id,
      );
      _reload();
    } catch (error) {
      if (!mounted) {
        return;
      }
      ScaffoldMessenger.of(
        context,
      ).showSnackBar(SnackBar(content: Text(l10n.speechDeleteTtsConfigFailed(error.toString()))));
    }
  }

  Future<void> _createProviderConfig(
    List<core_proxy.TtsProviderCatalogEntry> providerCatalogEntries,
  ) async {
    final edited = await _TtsConfigDialog.show(
      context: context,
      providerCatalogEntries: providerCatalogEntries,
    );
    if (edited == null) {
      return;
    }
    await _save(edited);
  }

  /// Opens the independent voice editor with current-selection deletion protection.
  Future<void> _openVoiceEditor(
    core_proxy.CoreOperitModelTtsConfigTtsConfig config,
    String currentConfigId,
  ) async {
    final l10n = AppLocalizations.of(context)!;
    final result = await _TtsVoiceConfigDialog.show(
      context: context,
      config: config,
      deleteBlockedReason: _ttsConfigDeleteBlockedReason(
        config,
        currentConfigId,
        l10n,
      ),
      onTest: () => _testTtsConfig(config),
    );
    if (result == null) {
      return;
    }
    switch (result) {
      case _TtsVoiceEditSaved(:final config):
        await _save(config);
      case _TtsVoiceEditDeleted():
        await _delete(config, currentConfigId);
    }
  }

  Future<void> _addProviderVoice(_TtsProviderGroup group) async {
    final messenger = ScaffoldMessenger.of(context);
    final providerConfig = group.configs.first;
    try {
      final voices = await widget.clients.preferencesTtsConfigManager
          .getAvailableTtsVoices(providerConfigId: providerConfig.id);
      final existingVoiceKeys = group.configs
          .map((config) => _ttsVoiceKey(config.model, config.voice))
          .toSet();
      final selectableVoices = voices
          .where(
            (voice) => !existingVoiceKeys.contains(
              _ttsVoiceKey(voice.model, voice.voice),
            ),
          )
          .toList(growable: false);
      if (!mounted) {
        return;
      }
      final selection = await _AvailableTtsVoiceDialog.show(
        context: context,
        voices: selectableVoices,
      );
      if (selection == null) {
        return;
      }
      switch (selection) {
        case _AvailableTtsVoicePicked(:final voice):
          await widget.clients.preferencesTtsConfigManager
              .addTtsVoiceFromAvailable(
                providerConfigId: providerConfig.id,
                model: voice.model,
                voice: voice.voice,
              );
          _reload();
        case _AvailableTtsVoiceCustom():
          if (!mounted) {
            return;
          }
          await _createCustomTtsVoice(providerConfig);
      }
    } catch (error) {
      messenger.showSnackBar(SnackBar(content: Text('$error')));
    }
  }

  String _ttsVoiceKey(String model, String voice) {
    return '${model.trim()}\u0000${voice.trim()}';
  }

  Future<void> _createCustomTtsVoice(
    core_proxy.CoreOperitModelTtsConfigTtsConfig providerConfig,
  ) async {
    final result = await _CustomTtsVoiceDialog.show(
      context: context,
      requireModel: _ttsConfigUsesPlaceholder(providerConfig, 'model'),
      requireVoice: _ttsConfigUsesPlaceholder(providerConfig, 'voice'),
    );
    if (result == null) {
      return;
    }
    if (!mounted) {
      return;
    }
    await widget.clients.preferencesTtsConfigManager.createCustomTtsVoice(
      providerConfigId: providerConfig.id,
      model: result.model,
      voice: result.voice,
    );
    _reload();
  }

  /// Edits or deletes all voice configurations owned by one TTS provider.
  Future<void> _editProvider(
    _TtsProviderGroup group,
    List<core_proxy.TtsProviderCatalogEntry> providerCatalogEntries,
    String currentConfigId,
  ) async {
    final l10n = AppLocalizations.of(context)!;
    final result = await _TtsProviderDialog.show(
      context: context,
      config: group.configs.first,
      providerCatalogEntries: providerCatalogEntries,
      deleteBlockedReason: _ttsProviderGroupDeleteBlockedReason(
        group,
        currentConfigId,
        l10n,
      ),
    );
    if (result == null) {
      return;
    }
    switch (result) {
      case _TtsProviderEditSaved(:final values):
        final manager = widget.clients.preferencesTtsConfigManager;
        final now = DateTime.now().millisecondsSinceEpoch;
        for (final config in group.configs) {
          await manager.updateTtsConfig(
            config: core_proxy.CoreOperitModelTtsConfigTtsConfig(
              id: config.id,
              name: values.name,
              providerType: values.providerType,
              endpoint: values.endpoint,
              apiKey: values.apiKey,
              model: config.model,
              voice: config.voice,
              responseFormat: config.responseFormat,
              speed: config.speed,
              httpMethod: values.httpMethod,
              requestBody: values.requestBody,
              contentType: values.contentType,
              headers: values.headers,
              responsePipeline: values.responsePipeline,
              createdAt: config.createdAt,
              updatedAt: now,
            ),
          );
        }
        _providerExpansionInitialized = false;
        _expandedProviderKeys.clear();
        _reload();
      case _TtsProviderEditDeleted():
        await _confirmDeleteTtsProvider(group, currentConfigId);
    }
  }

  /// Confirms deletion of every voice configuration that belongs to one provider.
  Future<void> _confirmDeleteTtsProvider(
    _TtsProviderGroup group,
    String currentConfigId,
  ) async {
    final l10n = AppLocalizations.of(context)!;
    final confirmed = await showDialog<bool>(
      context: context,
      builder: (context) => AlertDialog(
        title: Text(l10n.settingsTtsDeleteProvider),
        content: Text(
          l10n.settingsTtsDeleteProviderConfirm(
            group.title,
            group.configs.length,
          ),
        ),
        actions: <Widget>[
          TextButton(
            onPressed: () => Navigator.of(context).pop(false),
            child: Text(l10n.cancel),
          ),
          FilledButton.tonalIcon(
            onPressed: () => Navigator.of(context).pop(true),
            icon: const Icon(Icons.delete_outline),
            label: Text(l10n.delete),
          ),
        ],
      ),
    );
    if (confirmed != true) {
      return;
    }
    await _deleteTtsProvider(group, currentConfigId);
  }

  /// Deletes one independent provider while protecting its current TTS configuration.
  Future<void> _deleteTtsProvider(
    _TtsProviderGroup group,
    String currentConfigId,
  ) async {
    final l10n = AppLocalizations.of(context)!;
    final blockedReason = _ttsProviderGroupDeleteBlockedReason(
      group,
      currentConfigId,
      l10n,
    );
    if (blockedReason != null) {
      if (!mounted) {
        return;
      }
      ScaffoldMessenger.of(
        context,
      ).showSnackBar(SnackBar(content: Text(blockedReason)));
      return;
    }
    try {
      final manager = widget.clients.preferencesTtsConfigManager;
      for (final config in group.configs) {
        await manager.deleteTtsConfig(id: config.id);
      }
      _providerExpansionInitialized = false;
      _expandedProviderKeys.clear();
      _reload();
    } catch (error) {
      if (!mounted) {
        return;
      }
      ScaffoldMessenger.of(context).showSnackBar(
        SnackBar(content: Text(l10n.settingsTtsDeleteProviderFailed('$error'))),
      );
    }
  }

  void _initializeProviderExpansion(
    List<_TtsProviderGroup> groups,
    String currentConfigId,
  ) {
    if (_providerExpansionInitialized) {
      return;
    }
    _providerExpansionInitialized = true;
    for (final group in groups) {
      for (final config in group.configs) {
        if (config.id == currentConfigId) {
          _expandedProviderKeys.add(group.key);
        }
      }
    }
  }

  void _toggleProviderExpanded(String key) {
    setState(() {
      if (_expandedProviderKeys.contains(key)) {
        _expandedProviderKeys.remove(key);
      } else {
        _expandedProviderKeys.add(key);
      }
    });
  }

  /// Builds the provider tree while keeping selection changes out of loading state.
  @override
  Widget build(BuildContext context) {
    final l10n = AppLocalizations.of(context)!;
    return FutureBuilder<_TtsSectionData>(
      future: _future,
      builder: (context, snapshot) {
        if (snapshot.connectionState != ConnectionState.done) {
          return const Center(child: M3LoadingIndicator());
        }
        if (snapshot.hasError) {
          return Center(child: Text(l10n.speechLoadConfigFailed(snapshot.error.toString())));
        }
        final data = snapshot.data!;
        final currentConfigId = _currentTtsConfigId;
        final groups = _ttsProviderGroups(data.configs);
        _initializeProviderExpansion(groups, currentConfigId);
        return _SectionCard(
          title: l10n.speechTtsProviders,
          icon: Icons.record_voice_over_outlined,
          initiallyExpanded: widget.initiallyExpanded,
          action: SettingsSectionAddButton(
            tooltip: l10n.speechAddTtsProvider,
            onPressed: () => _createProviderConfig(data.providerCatalogEntries),
          ),
          children: <Widget>[
            _TtsProviderManager(
              groups: groups,
              currentConfigId: currentConfigId,
              testingConfigId: _testingTtsConfigId,
              expandedProviderKeys: _expandedProviderKeys,
              onToggleProviderExpanded: _toggleProviderExpanded,
              onAddVoice: _addProviderVoice,
              onEditProvider: (group) => _editProvider(
                group,
                data.providerCatalogEntries,
                currentConfigId,
              ),
              onEditConfig: (config) =>
                  _openVoiceEditor(config, currentConfigId),
              onTestConfig: _testTtsConfig,
              onSetCurrent: _setCurrentTtsConfigId,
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
    return _SttSectionData(
      sttConfigs: sttConfigs,
      currentSttConfigId: currentSttConfigId,
      sttProviderCatalogEntries: sttProviderCatalogEntries,
    );
  }

  /// Selects the global STT provider configuration.
  Future<void> _setCurrentSttConfigId(String id) async {
    await _runSttOperation(() async {
      await widget.clients.preferencesSttConfigManager.setCurrentSttConfigId(
        id: id,
      );
      _reload();
    });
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

  /// Opens the STT provider creation dialog.
  Future<void> _createSttProviderConfig(
    List<core_proxy.SttProviderCatalogEntry> providerCatalogEntries,
  ) async {
    final config = await _SttConfigDialog.show(
      context: context,
      config: null,
      providerCatalogEntries: providerCatalogEntries,
      loadModels: (providerTypeId) => widget.clients.preferencesSttConfigManager
          .getAvailableSttModels(providerTypeId: providerTypeId),
    );
    if (config == null) {
      return;
    }
    await _saveSttConfig(config);
  }

  /// Opens the STT provider editor for one persisted configuration.
  Future<void> _editSttProviderConfig(
    core_proxy.SttConfig config,
    List<core_proxy.SttProviderCatalogEntry> providerCatalogEntries,
  ) async {
    final edited = await _SttConfigDialog.show(
      context: context,
      config: config,
      providerCatalogEntries: providerCatalogEntries,
      loadModels: (providerTypeId) => widget.clients.preferencesSttConfigManager
          .getAvailableSttModels(providerTypeId: providerTypeId),
    );
    if (edited == null) {
      return;
    }
    await _saveSttConfig(edited);
  }

  /// Confirms and deletes one inactive STT provider configuration.
  Future<void> _deleteSttProviderConfig(
    core_proxy.SttConfig config,
    String? currentConfigId,
  ) async {
    final l10n = AppLocalizations.of(context)!;
    if (config.id == currentConfigId) {
      ScaffoldMessenger.of(
        context,
      ).showSnackBar(SnackBar(content: Text(l10n.speechSttCurrentCannotDelete)));
      return;
    }
    final confirmed = await showDialog<bool>(
      context: context,
      builder: (context) => AlertDialog(
        title: Text(l10n.speechDeleteSttProvider),
        content: Text(l10n.speechDeleteSttConfirm(config.name)),
        actions: <Widget>[
          TextButton(
            onPressed: () => Navigator.of(context).pop(false),
            child: Text(l10n.cancel),
          ),
          FilledButton.tonalIcon(
            onPressed: () => Navigator.of(context).pop(true),
            icon: const Icon(Icons.delete_outline),
            label: Text(l10n.delete),
          ),
        ],
      ),
    );
    if (confirmed != true) {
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
      final l10n = AppLocalizations.of(context)!;
      ScaffoldMessenger.of(
        context,
      ).showSnackBar(SnackBar(content: Text(l10n.speechSttFailed(error.toString()))));
    }
  }

  @override
  Widget build(BuildContext context) {
    final l10n = AppLocalizations.of(context)!;
    return FutureBuilder<_SttSectionData>(
      future: _future,
      builder: (context, snapshot) {
        if (snapshot.connectionState != ConnectionState.done) {
          return const Center(child: M3LoadingIndicator());
        }
        if (snapshot.hasError) {
          return Center(child: Text(l10n.speechLoadConfigFailed(snapshot.error.toString())));
        }
        final data = snapshot.data!;
        return _SectionCard(
          title: l10n.speechSttProviders,
          icon: Icons.mic_outlined,
          initiallyExpanded: widget.initiallyExpanded,
          action: SettingsSectionAddButton(
            tooltip: l10n.speechAddSttProvider,
            onPressed: () =>
                _createSttProviderConfig(data.sttProviderCatalogEntries),
          ),
          children: <Widget>[
            _SttProviderManager(
              configs: data.sttConfigs,
              currentConfigId: data.currentSttConfigId,
              onEdit: (config) => _editSttProviderConfig(
                config,
                data.sttProviderCatalogEntries,
              ),
              onDelete: (config) =>
                  _deleteSttProviderConfig(config, data.currentSttConfigId),
              onSetCurrent: _setCurrentSttConfigId,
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
