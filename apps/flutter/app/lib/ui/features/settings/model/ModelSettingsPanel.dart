// ignore_for_file: file_names

import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:operit2/ui/common/OperitPopupAnimation.dart';
import 'package:flutter_svg/flutter_svg.dart';
import 'package:operit_ui/operit_ui.dart'
    show OperitFontWeight, ThemeComposerPopupSurface, showOperitDialog;

import '../../../../core/bridge/ProxyCoreRuntimeBridge.dart';
import '../../../../core/link/CoreLinkProtocol.dart';
import '../../../../core/proxy/generated/CoreProxyClients.g.dart';
import '../../../../core/proxy/generated/CoreProxyModels.g.dart' as core_proxy;
import 'package:operit2/l10n/AppLocalization.dart';
import '../../../common/components/CommonNetworkErrorView.dart';
import '../../../common/components/OperitModalOverlay.dart';
import '../../../common/ApiErrorText.dart';
import '../../../common/ThinkingLevelText.dart';
import '../../../common/ModelDisplayName.dart';
import '../../../common/components/M3LoadingIndicator.dart';
import '../../../common/layout/OverlayGeometry.dart';
import '../../../main/MainLayoutController.dart';
import '../../../main/components/SidebarMoreMenu.dart';
import '../../chat/components/style/input/agent/AgentInputMenuPopup.dart'
    show InputMenuPopupTransition, InputMenuPopupTransitionState;
import '../components/ApiKeyTextField.dart';
import '../components/SettingsControlStyles.dart';
import '../components/SettingsSatinControls.dart';
import 'CodexLoginDialog.dart';
import 'ApiKeyPoolEditor.dart';
import 'ModelConnectionTestCapabilities.dart';
import 'ProviderBalanceBanner.dart';
import 'ProviderBillingEditor.dart';
import 'ProviderLogo.dart';
import 'ProviderPluginAuthDialog.dart';
import 'ProviderTypePicker.dart';
import '../tts/TtsSettingsPanel.dart';

part 'ModelRequestParameters.dart';

class ModelSettingsPanel extends StatefulWidget {
  const ModelSettingsPanel({super.key, GeneratedCoreProxyClients? clients})
    : clients =
          clients ?? const GeneratedCoreProxyClients(ProxyCoreRuntimeBridge());

  final GeneratedCoreProxyClients clients;

  /// Creates the state object that owns model settings loading.
  @override
  ModelSettingsPanelState createState() => ModelSettingsPanelState();
}

class ModelSettingsPanelState extends State<ModelSettingsPanel>
    with _ModelSettingsActions<ModelSettingsPanel> {
  /// Uses the runtime clients configured for this settings panel.
  @override
  GeneratedCoreProxyClients get clients => widget.clients;
  Future<ModelSettingsData>? _future;
  final _settingsSubscriptions = <StreamSubscription<Object?>>[];
  bool _visible = false;
  int _visit = 0;
  Map<String, core_proxy.ProviderQuotaSnapshot> _quotaSnapshots =
      const <String, core_proxy.ProviderQuotaSnapshot>{};

  /// Loads settings and observes edits made by independently mounted dialogs.
  @override
  void initState() {
    super.initState();
    _future = load();
    _settingsSubscriptions.addAll([
      clients.preferencesFunctionalConfigManager
          .functionModelBindingFlow()
          .skip(1)
          .listen((_) => _reload()),
      clients.preferencesModelConfigManager
          .getProviderProfilesFlow()
          .skip(1)
          .listen((_) => _reload()),
    ]);
  }

  /// The navigation stack retains settings when another main screen opens.
  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    final visible = MainScreenActivityScope.isCurrentScreenOf(context);
    if (visible == _visible) return;
    _visible = visible;
    _visit++;
    if (visible) {
      unawaited(_loadQuotaSnapshots(refresh: true));
    }
  }

  Future<void> _loadQuotaSnapshots({bool refresh = false}) async {
    final visit = _visit;
    try {
      final state = await clients.servicesProviderQuotaService
          .getQuotaCenterState();
      if (!mounted || visit != _visit) {
        return;
      }
      setState(() {
        _quotaSnapshots = <String, core_proxy.ProviderQuotaSnapshot>{
          for (final s in state.snapshots) s.providerId: s,
        };
      });
      if (refresh) await _refreshVisibleProviderQuotas(state, visit);
    } on CoreLinkError {
      // Surface stays usable even if quota state fails to load.
    }
  }

  /// Core resolves the billing protocol for each profile, including custom endpoints.
  Future<void> _refreshVisibleProviderQuotas(
    core_proxy.ProviderQuotaCenterState state,
    int visit,
  ) async {
    final configs = {for (final c in state.probeConfigs) c.providerId: c};
    Future<bool>? codexSignedIn;
    await Future.wait(
      _quotaSnapshots.values.map((provider) async {
        final id = provider.providerId;
        final config = configs[id];
        if (config?.protocol ==
                core_proxy.ProviderBalanceProtocol.unsupported ||
            provider.protocol ==
                core_proxy.ProviderBalanceProtocol.unsupported ||
            provider.protocol ==
                core_proxy.ProviderBalanceProtocol.localCompute) {
          return;
        }
        try {
          if (provider.protocol ==
              core_proxy.ProviderBalanceProtocol.codexWhamUsage) {
            codexSignedIn ??= clients.servicesCodexOAuthService
                .sessionStatus()
                .then((status) => status.signedIn);
            if (!await codexSignedIn! || !mounted || visit != _visit) return;
          }
          final snapshot = await clients.servicesProviderQuotaService
              .refreshProviderQuota(
                providerId: id,
                targetNodeId: config?.preferredProbeNodeId,
              );
          if (!mounted || visit != _visit || !_quotaSnapshots.containsKey(id)) {
            return;
          }
          setState(() => _quotaSnapshots = {..._quotaSnapshots, id: snapshot});
        } on CoreLinkError {
          // Keep this provider's cached balance while the others finish.
        }
      }),
    );
  }

  /// Stops observing settings when this responsive panel is removed.
  @override
  void dispose() {
    for (final subscription in _settingsSubscriptions) {
      unawaited(subscription.cancel());
    }
    super.dispose();
  }

  /// Returns the load operation started when the panel was initialized.
  Future<ModelSettingsData> get loadFuture => _future!;

  /// Starts a fresh snapshot while this panel is mounted.
  @override
  Future<void> _reload() async {
    if (!mounted) {
      return;
    }
    final future = load();
    setState(() {
      _future = future;
    });
    await future;
    unawaited(_loadQuotaSnapshots());
  }

  Future<void> _selectFunctionModel(
    core_proxy.FunctionType functionType,
    ModelSettingsData data,
  ) async {
    final l10n = context.l10n;
    final selected = await _FunctionModelSelectorDialog.show(
      context: context,
      clients: widget.clients,
      functionType: functionType,
      summaries: data.summaries,
      currentBinding: _resolveFunctionBinding(data, functionType),
      chatBinding: data.chatBinding,
      followsChat: data.functionBindings[functionType]!.followsChat,
    );
    if (selected == null) {
      return;
    }
    if (selected is _FunctionModelFollowChat) {
      await widget.clients.preferencesFunctionalConfigManager
          .setFunctionFollowChat(functionType: functionType);
      await _reload();
      return;
    }
    final modelSelection = selected as _FunctionModelSelection;
    if (functionType == core_proxy.FunctionType.chat &&
        modelSelection.modelId.toLowerCase().contains('autoglm')) {
      if (!mounted) {
        return;
      }
      ScaffoldMessenger.of(context).showSnackBar(
        SnackBar(content: Text(l10n.settingsModelChatAutoGlmWarning)),
      );
      return;
    }
    await widget.clients.preferencesFunctionalConfigManager.setModelForFunction(
      functionType: functionType,
      providerId: modelSelection.providerId,
      modelId: modelSelection.modelId,
    );
    await _reload();
  }

  /// Assigns every non-chat function to follow the current chat model binding.
  Future<void> _setAllFunctionsFollowChat() async {
    await widget.clients.preferencesFunctionalConfigManager
        .setAllFunctionsFollowChat();
    await _reload();
  }

  /// Creates a provider after rejecting names already used by other profiles.
  Future<void> _createProvider() async {
    try {
      final providers = (await _future!).providers;
      final catalogEntries = await widget.clients.application
          .getProviderCatalogEntries();
      if (!mounted) {
        return;
      }
      final result = await _ProviderEditorDialog.show(
        context: context,
        catalogEntries: catalogEntries,
        occupiedProviderNames: _occupiedProviderNames(providers, null),
        configuredProviderTypeIds: providers
            .map((provider) => provider.providerTypeId)
            .toSet(),
        clients: widget.clients,
      );
      if (!mounted || result is! _ProviderEditSaveResult) {
        return;
      }
      final provider = await widget.clients.application.createProviderProfile(
        provider: core_proxy.ProviderProfile(
          id: '',
          name: result.name,
          providerTypeId: result.providerTypeId,
          anthropicPromptCachePolicy: result.cachePolicy,
          providerType: _apiProviderTypeForId(result.providerTypeId),
          authMethodId: result.authMethodId,
          endpoint: result.endpoint,
          apiKey: result.apiKey,
          useMultipleApiKeys: result.useMultipleApiKeys,
          apiKeyPool: result.apiKeyPool,
          currentKeyIndex: 0,
          keyRotationMode: 'STICKY_FAILOVER',
          customHeaders: result.customHeaders,
          httpOptions: result.httpOptions,
          requestLimitPerMinute: result.requestLimitPerMinute,
          maxConcurrentRequests: result.maxConcurrentRequests,
          priceRate: result.priceRate,
          rateWindows: result.rateWindows,
          models: const <core_proxy.ModelProfile>[],
        ),
      );
      await _persistProviderProbeConfig(provider.id, result);
      await _reload();
      await _authorizeProviderAfterSave(provider.id, result);
      if (mounted) {
        await _openProviderDetail(provider);
      }
    } on CoreLinkError catch (error) {
      if (!mounted) {
        return;
      }
      await _showProviderConfigError(
        title: context.l10n.settingsModelCreateProvider,
        error: error,
      );
    }
  }

  /// Opens one provider detail page using the latest loaded snapshot.
  Future<void> _openProviderDetail(core_proxy.ProviderProfile provider) async {
    final data = await _future!;
    if (!mounted) {
      return;
    }
    await _ProviderDetailScreen.open(
      context: context,
      providerId: provider.id,
      initialData: data,
      clients: clients,
    );
    if (mounted) {
      await _reload();
    }
  }

  @override
  Widget build(BuildContext context) {
    final l10n = context.l10n;
    return FutureBuilder<ModelSettingsData>(
      future: _future,
      builder: (context, snapshot) {
        if (snapshot.hasError) {
          Error.throwWithStackTrace(snapshot.error!, snapshot.stackTrace!);
        }
        final data = snapshot.data;
        if (data == null) {
          return const M3LoadingPane();
        }
        return ListView(
          padding: const EdgeInsets.fromLTRB(16, 12, 16, 20),
          children: <Widget>[
            if (data.currentConfig == null) ...<Widget>[
              CommonNetworkErrorView(
                errorText: switch (data.unavailableProviderTypeId) {
                  final providerTypeId? =>
                    l10n.settingsModelProviderUnavailable(providerTypeId),
                  null when data.providerAuthMethodUnavailable =>
                    l10n.settingsModelProviderAuthMethodUnavailable,
                  null => l10n.settingsModelFunctionMappingsMissing(
                    data.chatBinding.providerId,
                    data.chatBinding.modelId,
                  ),
                },
              ),
              const SizedBox(height: 12),
            ],
            SatinCollapsibleSectionCard(
              title: l10n.settingsModelProvidersSection,
              initiallyExpanded: true,
              leadingBuilder: (context, expanded, hovered) => SatinAiGlyph(
                kind: SatinAiGlyphKind.llmCore,
                active: expanded,
                hovered: hovered,
              ),
              action: SettingsSectionAddButton(
                tooltip: l10n.settingsModelAddProvider,
                onPressed: _createProvider,
              ),
              children: <Widget>[
                _ProviderCardList(
                  providers: data.providers,
                  summaries: data.summaries,
                  chatBinding: data.chatBinding,
                  clients: widget.clients,
                  quotaSnapshots: _quotaSnapshots,
                  onOpenProvider: _openProviderDetail,
                ),
              ],
            ),
            TtsProviderSection(
              clients: widget.clients,
              initiallyExpanded: false,
            ),
            SttProviderSection(
              clients: widget.clients,
              initiallyExpanded: false,
            ),
            SatinCollapsibleSectionCard(
              title: l10n.settingsModelFunctionMappingsSection,
              initiallyExpanded: false,
              leadingBuilder: (context, expanded, hovered) => SatinAiGlyph(
                kind: SatinAiGlyphKind.modelRouting,
                active: expanded,
                hovered: hovered,
              ),
              children: <Widget>[
                _FunctionMappingGroups(
                  data: data,
                  clients: widget.clients,
                  onSelectFunction: _selectFunctionModel,
                  onFollowAll: _setAllFunctionsFollowChat,
                ),
              ],
            ),
          ],
        );
      },
    );
  }
}

/// Runs settings operations in the lifetime of the surface that exposes them.
mixin _ModelSettingsActions<T extends StatefulWidget> on State<T> {
  /// Supplies the runtime clients owned by the active settings surface.
  GeneratedCoreProxyClients get clients;

  /// Refreshes the settings surface after a persisted change.
  Future<void> _reload();

  /// Loads the complete model settings snapshot from the runtime.
  Future<ModelSettingsData> load() async {
    final modelManager = clients.preferencesModelConfigManager;
    final functionManager = clients.preferencesFunctionalConfigManager;
    final apiPreferences = clients.preferencesApiPreferences;
    final chatBinding = await functionManager.getModelBindingForFunction(
      functionType: core_proxy.FunctionType.chat,
    );
    final providers = await modelManager.getProviderProfiles();
    final summaries = await modelManager.getAllModelSummaries();
    core_proxy.ResolvedModelConfig? currentConfig;
    String? unavailableProviderTypeId;
    var providerAuthMethodUnavailable = false;
    if (summaries.any(
      (model) =>
          model.providerId == chatBinding.providerId &&
          model.modelId == chatBinding.modelId,
    )) {
      try {
        currentConfig = await modelManager.getResolvedModelConfig(
          providerId: chatBinding.providerId,
          modelId: chatBinding.modelId,
        );
      } on CoreLinkError catch (error) {
        // A missing binding or changed ToolPkg definition should still let
        // users reach settings to repair the profile or switch models.
        if (error.code != 'COMMAND_ERROR') {
          rethrow;
        }
        const unavailablePrefix = 'dynamic provider is unavailable: ';
        if (error.message.startsWith(unavailablePrefix)) {
          unavailableProviderTypeId = error.message.substring(
            unavailablePrefix.length,
          );
        } else if (error.message.startsWith(
          'invalid provider auth method for ',
        )) {
          providerAuthMethodUnavailable = true;
        } else if (!error.message.startsWith('model not found: ') &&
            !error.message.startsWith('provider not found: ')) {
          rethrow;
        }
      }
    }
    final data = ModelSettingsData(
      providers: providers,
      summaries: summaries,
      chatBinding: chatBinding,
      currentConfig: currentConfig,
      unavailableProviderTypeId: unavailableProviderTypeId,
      providerAuthMethodUnavailable: providerAuthMethodUnavailable,
      functionBindings: await functionManager.functionModelBindingFlow().first,
      maxImageHistoryUserTurns: await apiPreferences
          .maxImageHistoryUserTurnsFlow()
          .first,
      maxMediaHistoryUserTurns: await apiPreferences
          .maxMediaHistoryUserTurnsFlow()
          .first,
    );
    return data;
  }

  /// Selects the global chat model from the active settings surface.
  Future<void> _selectChatModel(String providerId, String modelId) async {
    final l10n = context.l10n;
    if (modelId.toLowerCase().contains('autoglm')) {
      ScaffoldMessenger.of(context).showSnackBar(
        SnackBar(content: Text(l10n.settingsModelChatAutoGlmWarning)),
      );
      return;
    }
    await clients.preferencesFunctionalConfigManager.setModelForFunction(
      functionType: core_proxy.FunctionType.chat,
      providerId: providerId,
      modelId: modelId,
    );
    await _reload();
  }

  /// Saves provider edits while preserving its identity and configured models.
  Future<void> _editProvider(
    core_proxy.ProviderProfile provider,
    List<core_proxy.ProviderProfile> providers,
  ) async {
    try {
      final catalogEntries = await clients.application
          .getProviderCatalogEntries();
      if (!mounted) {
        return;
      }
      if (_findProviderCatalogEntry(catalogEntries, provider.providerTypeId) ==
          null) {
        final l10n = context.l10n;
        ScaffoldMessenger.of(context).showSnackBar(
          SnackBar(
            content: Text(
              l10n.settingsModelProviderUnavailable(provider.providerTypeId),
            ),
          ),
        );
        await _deleteProvider(provider);
        return;
      }
      final result = await _ProviderEditorDialog.show(
        context: context,
        catalogEntries: catalogEntries,
        occupiedProviderNames: _occupiedProviderNames(providers, provider.id),
        configuredProviderTypeIds: providers
            .map((provider) => provider.providerTypeId)
            .toSet(),
        clients: clients,
        provider: provider,
      );
      if (!mounted || result == null) {
        return;
      }
      if (result is _ProviderEditDeleteResult) {
        await _deleteProvider(provider);
        return;
      }
      final saveResult = result as _ProviderEditSaveResult;
      await clients.preferencesModelConfigManager.updateProviderProfile(
        provider: core_proxy.ProviderProfile(
          id: provider.id,
          name: saveResult.name,
          providerTypeId: saveResult.providerTypeId,
          anthropicPromptCachePolicy: saveResult.cachePolicy,
          providerType: _apiProviderTypeForId(saveResult.providerTypeId),
          authMethodId: saveResult.authMethodId,
          endpoint: saveResult.endpoint,
          apiKey: saveResult.apiKey,
          useMultipleApiKeys: saveResult.useMultipleApiKeys,
          apiKeyPool: saveResult.apiKeyPool,
          currentKeyIndex: provider.currentKeyIndex,
          keyRotationMode: provider.keyRotationMode,
          customHeaders: saveResult.customHeaders,
          httpOptions: saveResult.httpOptions,
          requestLimitPerMinute: saveResult.requestLimitPerMinute,
          maxConcurrentRequests: saveResult.maxConcurrentRequests,
          priceRate: saveResult.priceRate,
          rateWindows: saveResult.rateWindows,
          models: provider.models,
        ),
      );
      await _persistProviderProbeConfig(provider.id, saveResult);
      await _reload();
      await _authorizeProviderAfterSave(provider.id, saveResult);
    } on CoreLinkError catch (error) {
      if (!mounted) {
        return;
      }
      await _showProviderConfigError(
        title: context.l10n.settingsModelEditProvider,
        error: error,
      );
    }
  }

  Future<void> _persistProviderProbeConfig(
    String providerId,
    _ProviderEditSaveResult saveResult,
  ) async {
    final config = saveResult.probeConfig;
    if (config != null) {
      await clients.servicesProviderQuotaService.saveProviderProbeConfig(
        config: core_proxy.ProviderQuotaProbeConfig(
          providerId: providerId,
          protocol: config.protocol,
          customPath: config.customPath,
          customAmountJsonPath: config.customAmountJsonPath,
          customCurrencyJsonPath: config.customCurrencyJsonPath,
          customCurrency: config.customCurrency,
          preferredProbeNodeId: config.preferredProbeNodeId,
        ),
      );
    }
    if (saveResult.shouldRefreshQuotaAfterSave &&
        config?.protocol != core_proxy.ProviderBalanceProtocol.unsupported) {
      unawaited(
        clients.servicesProviderQuotaService
            .refreshProviderQuota(providerId: providerId, targetNodeId: null)
            .then((_) => _reload(), onError: (_) {}),
      );
    }
  }

  /// Starts the requested authorization flow on the active settings surface.
  Future<void> _authorizeProviderAfterSave(
    String providerId,
    _ProviderEditSaveResult result,
  ) async {
    final kind = result.signInAfterSave;
    if (kind == null || !mounted) {
      return;
    }
    await showProviderPluginAuthDialog(
      context: context,
      clients: clients,
      providerId: providerId,
      providerName: result.name,
      deviceCode: kind == 'device_code',
    );
  }

  /// Collects trimmed provider names already taken by other profiles.
  Set<String> _occupiedProviderNames(
    List<core_proxy.ProviderProfile> providers,
    String? currentProviderId,
  ) {
    return <String>{
      for (final provider in providers)
        if (provider.id != currentProviderId) provider.name.trim(),
    };
  }

  /// Shows a provider catalog or profile error.
  Future<void> _showProviderConfigError({
    required String title,
    required CoreLinkError error,
  }) async {
    if (!mounted) {
      return;
    }
    await _ProviderConfigErrorDialog.show(
      context: context,
      title: title,
      message: error.message,
    );
  }

  /// Confirms deletion after checking every function binding.
  Future<void> _deleteProvider(core_proxy.ProviderProfile provider) async {
    final bindings = await clients.preferencesFunctionalConfigManager
        .functionModelBindingFlow()
        .first;
    final boundFunctions = _boundFunctionTypesForProvider(
      bindings,
      provider.id,
    );
    if (boundFunctions.isNotEmpty) {
      if (!mounted) {
        return;
      }
      await _showDeleteBlocked(
        context,
        boundFunctions,
        context.l10n.settingsModelDeleteProviderBlocked,
      );
      return;
    }
    if (!mounted) {
      return;
    }
    final confirmed = await _DeleteProviderConfirmDialog.show(
      context: context,
      providerName: provider.name,
      modelCount: provider.models.length,
    );
    if (confirmed != true) {
      return;
    }
    await clients.preferencesModelConfigManager.deleteProvider(
      providerId: provider.id,
    );
    await _reload();
  }

  /// Adds a provider model from the remote catalog or a user-entered model ID.
  Future<void> _addProviderModel(core_proxy.ProviderProfile provider) async {
    final existingModelIds = provider.models.map((model) => model.id).toSet();
    final manager = clients.preferencesModelConfigManager;

    /// Loads inventory through the application, including ToolPkg providers.
    Future<_AvailableModelsReload> loadModels({
      bool refreshCatalog = false,
    }) async {
      final status = refreshCatalog
          ? await manager.refreshModelCatalog()
          : await manager.getModelCatalogStatus();
      final models = await clients.application.getAvailableProviderModels(
        providerId: provider.id,
      );
      return _AvailableModelsReload(
        models: models
            .where((model) => !existingModelIds.contains(model.modelId))
            .toList(growable: false),
        catalogStatus: status,
      );
    }

    final selection = await _AvailableModelDialog.show(
      context: context,
      initialLoad: loadModels(),
      providerName: provider.name,
      onRetryCatalog: () => loadModels(refreshCatalog: true),
    );
    if (selection == null || !mounted) {
      return;
    }
    try {
      switch (selection) {
        case _AvailableModelsPicked(:final models):
          for (final model in models) {
            await clients.preferencesModelConfigManager
                .addProviderModelFromAvailable(
                  providerId: provider.id,
                  model: model,
                );
          }
        case _AvailableModelCustom():
          await _createCustomProviderModel(provider);
      }
    } on CoreLinkError catch (error) {
      if (!mounted) {
        return;
      }
      await _AddProviderModelErrorDialog.show(
        context: context,
        errorDetails: core_proxy.CoreProxyErrorDetails.fromCoreLinkError(error),
        providerName: provider.name,
      );
    }
  }

  /// Syncs a provider's model list with its live listing, removing obsolete non-custom models.
  Future<core_proxy.ProviderModelSyncResult?> _syncProviderModels(
    core_proxy.ProviderProfile provider,
  ) async {
    try {
      final result = await clients.application.syncProviderModels(
        providerId: provider.id,
      );
      return result;
    } on CoreLinkError catch (error) {
      if (!mounted) {
        return null;
      }
      final l10n = context.l10n;
      final action = await _AddProviderModelErrorDialog.show(
        context: context,
        title: l10n.settingsModelSyncModels,
        errorDetails: core_proxy.CoreProxyErrorDetails.fromCoreLinkError(error),
        providerName: provider.name,
        showCustomAction: _providerSupportsCustomModel(provider),
      );
      if (action == _AddProviderModelErrorAction.custom && mounted) {
        await _createCustomProviderModel(provider);
      }
      return null;
    }
  }

  /// Prompts for and creates a custom provider model with a user-entered model ID.
  Future<void> _createCustomProviderModel(
    core_proxy.ProviderProfile provider,
  ) async {
    final l10n = context.l10n;
    final modelId = await _TextInputDialog.show(
      context: context,
      title: l10n.settingsModelAddManual,
      label: l10n.settingsModelModelId,
      validator: (value) {
        final normalizedModelId = value!.trim();
        final isDuplicate = provider.models.any(
          (model) => model.id == normalizedModelId,
        );
        return isDuplicate ? l10n.settingsModelDuplicateModelId : null;
      },
    );
    if (modelId == null) {
      return;
    }
    try {
      await clients.preferencesModelConfigManager.createProviderModel(
        providerId: provider.id,
        modelId: modelId,
      );
    } on CoreLinkError catch (error) {
      if (!mounted) {
        return;
      }
      await _AddProviderModelErrorDialog.show(
        context: context,
        title: l10n.settingsModelAddManual,
        errorDetails: core_proxy.CoreProxyErrorDetails.fromCoreLinkError(error),
        providerName: provider.name,
      );
    }
  }
}

class ModelSettingsData {
  /// Creates an immutable model settings snapshot.
  const ModelSettingsData({
    required this.providers,
    required this.summaries,
    required this.chatBinding,
    required this.currentConfig,
    this.unavailableProviderTypeId,
    this.providerAuthMethodUnavailable = false,
    required this.functionBindings,
    required this.maxImageHistoryUserTurns,
    required this.maxMediaHistoryUserTurns,
  });

  final List<core_proxy.ProviderProfile> providers;
  final List<core_proxy.ProviderModelSummary> summaries;
  final core_proxy.FunctionModelBinding chatBinding;
  final core_proxy.ResolvedModelConfig? currentConfig;
  final String? unavailableProviderTypeId;
  final bool providerAuthMethodUnavailable;
  final Map<core_proxy.FunctionType, core_proxy.FunctionModelBinding>
  functionBindings;
  final int maxImageHistoryUserTurns;
  final int maxMediaHistoryUserTurns;

  /// Finds the model summary assigned to the provided function binding.
  core_proxy.ProviderModelSummary? summaryForBinding(
    core_proxy.FunctionModelBinding binding,
  ) {
    for (final summary in summaries) {
      if (summary.providerId == binding.providerId &&
          summary.modelId == binding.modelId) {
        return summary;
      }
    }
    return null;
  }
}

String _providerCatalogKey(String id) => id.trim().toLowerCase();

core_proxy.ProviderCatalogEntry? _findProviderCatalogEntry(
  List<core_proxy.ProviderCatalogEntry> entries,
  String providerTypeId,
) {
  final key = _providerCatalogKey(providerTypeId);
  return entries
      .where((entry) => _providerCatalogKey(entry.providerTypeId) == key)
      .firstOrNull;
}

core_proxy.ApiProviderType _apiProviderTypeForId(String id) =>
    id.toLowerCase().startsWith('toolpkg:')
    ? core_proxy.ApiProviderType.other
    : core_proxy.ApiProviderType.fromJson(id);

class _RequestCompressionSelector extends StatelessWidget {
  const _RequestCompressionSelector({
    required this.gzip,
    required this.onChanged,
  });

  final bool gzip;
  final ValueChanged<bool> onChanged;

  /// Matches the label column and choice chips of the provider rate editor.
  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final color = theme.colorScheme.onSurfaceVariant;
    final l10n = context.l10n;
    return Row(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        SizedBox(
          width: 84,
          child: Padding(
            padding: const EdgeInsets.only(top: 5),
            child: Text(
              l10n.settingsModelRequestCompression,
              style: theme.textTheme.bodySmall?.copyWith(
                fontSize: 12,
                fontWeight: FontWeight.w600,
                color: color,
              ),
            ),
          ),
        ),
        Expanded(
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              Wrap(
                spacing: 5,
                runSpacing: 5,
                children: [
                  ProviderChoiceChip(
                    label: l10n.settingsModelUncompressed,
                    selected: !gzip,
                    onTap: () => onChanged(false),
                  ),
                  ProviderChoiceChip(
                    label: 'gzip',
                    selected: gzip,
                    onTap: () => onChanged(true),
                  ),
                ],
              ),
              const SizedBox(height: 5),
              Text(
                l10n.settingsModelGzipHint,
                style: theme.textTheme.bodySmall?.copyWith(
                  fontSize: 11.2,
                  height: 1.38,
                  color: color.withValues(alpha: 0.82),
                ),
              ),
            ],
          ),
        ),
      ],
    );
  }
}

class _PromptCacheSelector extends StatelessWidget {
  const _PromptCacheSelector({required this.value, required this.onChanged});

  final core_proxy.AnthropicPromptCachePolicy value;
  final ValueChanged<core_proxy.AnthropicPromptCachePolicy> onChanged;

  /// Presents the shared cache policy with the settings page controls.
  @override
  Widget build(BuildContext context) {
    final l10n = context.l10n;
    final labels = {
      core_proxy.AnthropicPromptCachePolicy.disabled:
          l10n.settingsModelCacheOff,
      core_proxy.AnthropicPromptCachePolicy.fiveMinutes:
          l10n.settingsModelCacheTtl5Minutes,
      core_proxy.AnthropicPromptCachePolicy.oneHour:
          l10n.settingsModelCacheTtl1Hour,
    };
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      mainAxisSize: MainAxisSize.min,
      children: [
        Text(l10n.settingsModelPromptCaching),
        SatinSegmentedControl<core_proxy.AnthropicPromptCachePolicy>(
          value: value,
          items: [
            for (final entry in labels.entries)
              (value: entry.key, icon: null, label: entry.value),
          ],
          onChanged: onChanged,
          compact: true,
        ),
      ],
    );
  }
}

sealed class _ProviderEditResult {
  const _ProviderEditResult();
}

class _ProviderEditSaveResult extends _ProviderEditResult {
  const _ProviderEditSaveResult({
    required this.cachePolicy,
    required this.name,
    required this.providerTypeId,
    required this.authMethodId,
    required this.signInAfterSave,
    required this.endpoint,
    required this.apiKey,
    required this.useMultipleApiKeys,
    required this.apiKeyPool,
    required this.customHeaders,
    required this.httpOptions,
    required this.requestLimitPerMinute,
    required this.maxConcurrentRequests,
    required this.priceRate,
    required this.rateWindows,
    this.probeConfig,
    this.shouldRefreshQuotaAfterSave = false,
  });

  final String name;
  final String providerTypeId;
  final String? authMethodId;
  final String? signInAfterSave;
  final core_proxy.AnthropicPromptCachePolicy cachePolicy;
  final String endpoint;
  final String apiKey;
  final bool useMultipleApiKeys;
  final List<core_proxy.ApiKeyInfo> apiKeyPool;
  final String customHeaders;
  final core_proxy.ProviderHttpOptions httpOptions;
  final int requestLimitPerMinute;
  final int maxConcurrentRequests;
  final double? priceRate;
  final List<core_proxy.ProviderRateWindow> rateWindows;
  final core_proxy.ProviderQuotaProbeConfig? probeConfig;
  final bool shouldRefreshQuotaAfterSave;
}

class _ProviderEditDeleteResult extends _ProviderEditResult {
  const _ProviderEditDeleteResult();
}

class _ProviderEditorDialog extends StatefulWidget {
  const _ProviderEditorDialog({
    required this.catalogEntries,
    required this.occupiedProviderNames,
    required this.configuredProviderTypeIds,
    required this.clients,
    this.provider,
    this.initialProviderTypeId,
  });

  final List<core_proxy.ProviderCatalogEntry> catalogEntries;
  final Set<String> occupiedProviderNames;
  final Set<String> configuredProviderTypeIds;

  final GeneratedCoreProxyClients clients;
  final core_proxy.ProviderProfile? provider;
  final String? initialProviderTypeId;

  static Future<_ProviderEditResult?> show({
    required BuildContext context,
    required List<core_proxy.ProviderCatalogEntry> catalogEntries,
    required Set<String> occupiedProviderNames,
    required Set<String> configuredProviderTypeIds,
    required GeneratedCoreProxyClients clients,
    core_proxy.ProviderProfile? provider,
    String? initialProviderTypeId,
  }) {
    return showSatinModalDialog<_ProviderEditResult>(
      context: context,
      builder: (context) => _ProviderEditorDialog(
        catalogEntries: catalogEntries,
        occupiedProviderNames: occupiedProviderNames,
        configuredProviderTypeIds: configuredProviderTypeIds,
        clients: clients,
        provider: provider,
        initialProviderTypeId: initialProviderTypeId,
      ),
    );
  }

  @override
  State<_ProviderEditorDialog> createState() => _ProviderEditorDialogState();
}

class _ProviderEditorDialogState extends State<_ProviderEditorDialog> {
  final _formKey = GlobalKey<FormState>();
  final _advancedSectionKey = GlobalKey();
  late core_proxy.AnthropicPromptCachePolicy _providerCache;
  late final TextEditingController _nameController;
  late final TextEditingController _endpointController;
  late final TextEditingController _apiKeyController;
  late final TextEditingController _customHeadersController;
  late final TextEditingController _connectTimeout;
  late final TextEditingController _readTimeout;
  late final TextEditingController _firstOutputTimeout;
  late bool _gzipRequestBody;
  late final TextEditingController _requestLimitController;
  late final TextEditingController _maxConcurrentController;
  late final TextEditingController _priceRateController;
  late final TextEditingController _customBalancePathController;
  late final TextEditingController _customBalanceAmountPathController;
  late final TextEditingController _customBalanceCurrencyPathController;
  late final TextEditingController _customBalanceCurrencyController;
  String? _selectedProviderTypeId;
  String? _authMethodId;
  int _pluginAuthStatusGeneration = 0;
  core_proxy.ToolPkgProviderAuthStatus? _pluginAuthStatus;
  String? _pluginAuthError;
  bool _pluginAuthBusy = false;
  bool _providerNameEdited = false;
  bool _initialNameLocalized = false;
  bool _advancedExpanded = false;
  bool _transitionForward = true;
  late bool _selectingProvider;
  core_proxy.CodexSessionStatus? _codexStatus;
  core_proxy.ProviderQuotaSnapshot? _quotaSnapshot;
  bool _quotaProbing = false;
  bool _codexAutoQuotaProbeStarted = false;
  bool _probeConfigDirty = false;
  core_proxy.ProviderBalanceProtocol _balanceProtocol =
      core_proxy.ProviderBalanceProtocol.auto;
  String? _preferredProbeNodeId;
  late List<core_proxy.ProviderRateWindow> _rateWindows;

  /// Every account of the draft provider, one key each; the first is the primary key.
  late List<core_proxy.ApiKeyInfo> _keyPool;
  bool _keyTesting = false;

  @override
  void initState() {
    super.initState();
    final provider = widget.provider;
    final initialType = widget.initialProviderTypeId;
    _selectingProvider = provider == null && initialType == null;
    _providerCache =
        provider?.anthropicPromptCachePolicy ??
        core_proxy.AnthropicPromptCachePolicy.fiveMinutes;
    _keyPool = _accountsOf(provider);
    _priceRateController = TextEditingController(
      text: provider?.priceRate?.toString() ?? '',
    );
    _rateWindows = List<core_proxy.ProviderRateWindow>.of(
      provider?.rateWindows ?? const <core_proxy.ProviderRateWindow>[],
    );
    _nameController = TextEditingController(text: provider?.name ?? '');
    _endpointController = TextEditingController(text: provider?.endpoint ?? '');
    _apiKeyController = TextEditingController(text: provider?.apiKey ?? '');
    final http = provider?.httpOptions;
    _gzipRequestBody = http?.gzipRequestBody ?? false;
    _connectTimeout = TextEditingController(
      text: (http?.connectTimeoutSeconds ?? 60).toString(),
    );
    _readTimeout = TextEditingController(
      text: (http?.readTimeoutSeconds ?? 1000).toString(),
    );
    _firstOutputTimeout = TextEditingController(
      text: http?.firstOutputTimeoutSeconds?.toString(),
    );
    _customHeadersController = TextEditingController(
      text: provider?.customHeaders ?? '{}',
    );
    _requestLimitController = TextEditingController(
      text: (provider?.requestLimitPerMinute ?? 0).toString(),
    );
    _maxConcurrentController = TextEditingController(
      text: (provider?.maxConcurrentRequests ?? 0).toString(),
    );
    _customBalancePathController = TextEditingController()
      ..addListener(_markProbeConfigDirty);
    _customBalanceAmountPathController = TextEditingController(
      text: 'data.balance',
    )..addListener(_markProbeConfigDirty);
    _customBalanceCurrencyPathController = TextEditingController()
      ..addListener(_markProbeConfigDirty);
    _customBalanceCurrencyController = TextEditingController(text: 'USD')
      ..addListener(_markProbeConfigDirty);
    if (provider != null) {
      final catalog = _findProviderCatalogEntry(
        widget.catalogEntries,
        provider.providerTypeId,
      )!;
      _selectedProviderTypeId = catalog.providerTypeId;
      _authMethodId = catalog.authMethods
          .where((method) => method.id == provider.authMethodId)
          .firstOrNull
          ?.id;
      if (_matchesSavedPluginAuth) {
        unawaited(_refreshPluginAuthStatus());
      }
      if (_isCodexProvider) {
        _endpointController.text =
            'https://chatgpt.com/backend-api/codex/responses';
        unawaited(_refreshCodexStatus());
      }
      unawaited(_loadInitialQuotaState(provider.id));
    } else if (initialType != null) {
      final catalog = _findProviderCatalogEntry(
        widget.catalogEntries,
        initialType,
      );
      if (catalog != null) {
        _selectedProviderTypeId = catalog.providerTypeId;
        _endpointController.text = catalog.defaultEndpoint;
        _authMethodId = catalog.authMethods.firstOrNull?.id;
        _nameController.text = _availableProviderName(catalog.displayName);
      } else {
        _selectingProvider = true;
      }
    }
  }

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    if (!_initialNameLocalized &&
        widget.provider == null &&
        widget.initialProviderTypeId != null &&
        !_providerNameEdited) {
      _initialNameLocalized = true;
      final catalog = _selectedCatalog();
      if (catalog != null) {
        _nameController.text = _availableProviderName(
          providerCatalogDisplayName(context, catalog),
        );
      }
    }
  }

  @override
  void dispose() {
    _nameController.dispose();
    _endpointController.dispose();
    _apiKeyController.dispose();
    _customHeadersController.dispose();
    _connectTimeout.dispose();
    _readTimeout.dispose();
    _firstOutputTimeout.dispose();
    _requestLimitController.dispose();
    _maxConcurrentController.dispose();
    _priceRateController.dispose();
    _customBalancePathController.dispose();
    _customBalanceAmountPathController.dispose();
    _customBalanceCurrencyPathController.dispose();
    _customBalanceCurrencyController.dispose();
    super.dispose();
  }

  void _markProbeConfigDirty() {
    _probeConfigDirty = true;
  }

  /// Finds the provider catalog entry for a provider type identifier.
  core_proxy.ProviderCatalogEntry? _catalogByProviderTypeId(
    String? providerTypeId,
  ) {
    if (providerTypeId == null) {
      return null;
    }
    return _findProviderCatalogEntry(widget.catalogEntries, providerTypeId);
  }

  /// Returns the catalog entry for the selected provider type.
  core_proxy.ProviderCatalogEntry? _selectedCatalog() {
    return _catalogByProviderTypeId(_selectedProviderTypeId);
  }

  /// Returns selectable endpoints declared for the selected provider type.
  List<core_proxy.ProviderEndpointOption> get _selectedEndpointOptions {
    final catalog = _selectedCatalog();
    if (catalog == null) {
      return const <core_proxy.ProviderEndpointOption>[];
    }
    return catalog.endpointOptions;
  }

  /// Reads a saved profile as an account list: a single key is the first account.
  List<core_proxy.ApiKeyInfo> _accountsOf(
    core_proxy.ProviderProfile? provider,
  ) {
    if (provider == null) {
      return <core_proxy.ApiKeyInfo>[];
    }
    final accounts = List.of(provider.apiKeyPool);
    final primary = provider.apiKey.trim();
    if (primary.isNotEmpty &&
        !accounts.any((entry) => entry.key.trim() == primary)) {
      accounts.insert(
        0,
        core_proxy.ApiKeyInfo(
          id: 'primary',
          key: primary,
          name: '',
          isEnabled: true,
          availabilityStatus: core_proxy.ApiKeyAvailabilityStatus.untested,
          usageCount: 0,
          lastUsed: 0,
          errorCount: 0,
        ),
      );
    }
    return accounts;
  }

  /// Keeps the single-key field aligned with the first account.
  String get _primaryKey => _keyPool.firstOrNull?.key.trim() ?? '';

  /// Chooses an unused profile name for the selected provider.
  String _availableProviderName(String baseName) {
    var name = baseName;
    var suffix = 2;
    while (widget.occupiedProviderNames.contains(name)) {
      name = '$baseName $suffix';
      suffix += 1;
    }
    return name;
  }

  /// Opens a configuration draft for the selected provider type.
  void _onProviderTypeChanged(core_proxy.ProviderCatalogEntry entry) {
    final typeChanged = _selectedProviderTypeId != entry.providerTypeId;
    setState(() {
      if (typeChanged) {
        _resetCredentialDraft();
        _endpointController.text = entry.defaultEndpoint;
        _authMethodId = entry.authMethods.firstOrNull?.id;
      }
      _selectedProviderTypeId = entry.providerTypeId;
      _transitionForward = true;
      _selectingProvider = false;
      if (widget.provider == null && !_providerNameEdited) {
        _nameController.text = _availableProviderName(
          providerCatalogDisplayName(context, entry),
        );
      }
    });
    if (typeChanged) {
      unawaited(_refreshPluginAuthStatus());
    }
    if (_isCodexProvider) {
      unawaited(_refreshCodexStatus());
    }
  }

  void _onAuthMethodChanged(String? methodId) {
    if (methodId == null || methodId == _authMethodId) {
      return;
    }
    setState(() {
      _authMethodId = methodId;
      _resetCredentialDraft();
    });
    unawaited(_refreshPluginAuthStatus());
  }

  bool get _isCodexProvider => _selectedProviderTypeId == 'OPENAI_CODEX';

  bool get _isLocalProvider => _selectedProviderTypeId == 'LOCAL_MODEL';

  String _authMethodLabel(core_proxy.ProviderAuthMethod method) {
    final language = Localizations.localeOf(context).languageCode;
    return method.labels[language] ?? method.label;
  }

  core_proxy.ProviderAuthMethod? get _selectedAuthMethod {
    final entry = _selectedCatalog();
    if (entry != null) {
      for (final method in entry.authMethods) {
        if (method.id == _authMethodId) {
          return method;
        }
      }
    }
    return null;
  }

  bool get _usesApiKey {
    final catalog = _selectedCatalog();
    if (catalog == null || _isCodexProvider) {
      return false;
    }
    return catalog.pluginPackageName == null ||
        _selectedAuthMethod?.kind == 'api_key';
  }

  String? get _interactiveAuthKind {
    if (_selectedCatalog()?.pluginPackageName == null) {
      return null;
    }
    final kind = _selectedAuthMethod?.kind;
    return kind == 'oauth' || kind == 'device_code' ? kind : null;
  }

  String get _draftEndpoint => _endpointController.text.trim();

  // Catalog lookup is normalized, but Core binds auth to the exact saved tuple.
  bool get _matchesSavedPluginAuth {
    final provider = widget.provider;
    return provider != null &&
        _interactiveAuthKind != null &&
        provider.providerTypeId == _selectedProviderTypeId &&
        provider.authMethodId == _authMethodId &&
        provider.endpoint == _draftEndpoint;
  }

  bool _isCurrentPluginAuthStatus(int generation) =>
      mounted &&
      generation == _pluginAuthStatusGeneration &&
      _matchesSavedPluginAuth;

  void _resetCredentialDraft() {
    _apiKeyController.clear();
    _keyPool = <core_proxy.ApiKeyInfo>[];
    _quotaSnapshot = null;
    _balanceProtocol = core_proxy.ProviderBalanceProtocol.auto;
    _codexAutoQuotaProbeStarted = false;
    _probeConfigDirty = false;
    _customHeadersController.text = '{}';
  }

  bool get _hasCredentialsForBalance {
    if (_isCodexProvider) {
      return _codexStatus?.signedIn == true;
    }
    if (_interactiveAuthKind != null) {
      return _pluginAuthStatus?.signedIn == true;
    }
    if (!_usesApiKey) {
      return true;
    }
    if (_isLocalProvider) {
      return _apiKeyController.text.trim().isNotEmpty;
    }
    return _keyPool.any(
      (entry) => entry.isEnabled && entry.key.trim().isNotEmpty,
    );
  }

  core_proxy.ProviderQuotaProbeConfig _buildDraftProbeConfig(
    String providerId,
  ) {
    final path = _customBalancePathController.text.trim();
    final amountPath = _customBalanceAmountPathController.text.trim();
    final currencyPath = _customBalanceCurrencyPathController.text.trim();
    final currency = _customBalanceCurrencyController.text.trim();
    return core_proxy.ProviderQuotaProbeConfig(
      providerId: providerId,
      protocol: _balanceProtocol,
      customPath: path.isEmpty ? null : path,
      customAmountJsonPath: amountPath.isEmpty ? null : amountPath,
      customCurrencyJsonPath: currencyPath.isEmpty ? null : currencyPath,
      customCurrency: currency.isEmpty ? null : currency,
      preferredProbeNodeId: _preferredProbeNodeId,
    );
  }

  bool _matchesSavedProfileForQuota(core_proxy.ProviderProfile saved) {
    if (saved.providerTypeId != _selectedProviderTypeId ||
        saved.endpoint.trim() != _draftEndpoint ||
        saved.customHeaders.trim() != _customHeadersController.text.trim() ||
        saved.apiKey !=
            (_isLocalProvider ? _apiKeyController.text : _primaryKey) ||
        saved.apiKeyPool.length != _keyPool.length) {
      return false;
    }
    for (var i = 0; i < saved.apiKeyPool.length; i++) {
      final a = saved.apiKeyPool[i];
      final b = _keyPool[i];
      if (a.id != b.id || a.key != b.key || a.isEnabled != b.isEnabled) {
        return false;
      }
    }
    return true;
  }

  Future<void> _loadInitialQuotaState(String providerId) async {
    try {
      final state = await widget.clients.servicesProviderQuotaService
          .getQuotaCenterState();
      if (!mounted) {
        return;
      }
      final snapshot = state.snapshots
          .where((s) => s.providerId == providerId)
          .firstOrNull;
      final config = state.probeConfigs
          .where((c) => c.providerId == providerId)
          .firstOrNull;
      setState(() {
        if (snapshot != null) {
          _quotaSnapshot = snapshot;
        }
        if (config != null) {
          _balanceProtocol = config.protocol;
          _preferredProbeNodeId = config.preferredProbeNodeId;
          _customBalancePathController.text = config.customPath ?? '';
          if (config.customAmountJsonPath != null &&
              config.customAmountJsonPath!.trim().isNotEmpty) {
            _customBalanceAmountPathController.text =
                config.customAmountJsonPath!;
          }
          _customBalanceCurrencyPathController.text =
              config.customCurrencyJsonPath ?? '';
          if (config.customCurrency != null &&
              config.customCurrency!.trim().isNotEmpty) {
            _customBalanceCurrencyController.text = config.customCurrency!;
          }
          _probeConfigDirty = false;
        }
      });
      unawaited(_maybeProbeCodexQuota());
    } on CoreLinkError {
      // Balance readout stays optional when quota service is unreachable.
    }
  }

  Future<void> _probeBalance() async {
    if (_quotaProbing ||
        _balanceProtocol == core_proxy.ProviderBalanceProtocol.unsupported ||
        _selectedProviderTypeId == null) {
      return;
    }
    setState(() => _quotaProbing = true);
    try {
      final saved = widget.provider;
      final usePersistedRefresh =
          saved != null &&
          !_probeConfigDirty &&
          _matchesSavedProfileForQuota(saved);
      final core_proxy.ProviderQuotaSnapshot snapshot;
      if (usePersistedRefresh) {
        snapshot = await widget.clients.servicesProviderQuotaService
            .refreshProviderQuota(providerId: saved.id, targetNodeId: null);
      } else {
        if (_validateTimeout(_connectTimeout.text) != null ||
            _validateTimeout(_readTimeout.text) != null ||
            _validateFirstOutputTimeout(_firstOutputTimeout.text) != null) {
          _validateProviderForm();
          return;
        }
        final draft = _buildDraftProfile(
          id: saved?.id ?? '',
          models: saved?.models ?? const <core_proxy.ModelProfile>[],
          keyRotationMode: saved?.keyRotationMode ?? 'STICKY_FAILOVER',
        );
        snapshot = await widget.clients.servicesProviderQuotaService
            .probeDraftProviderQuota(
              profile: draft,
              probeConfig: _buildDraftProbeConfig(draft.id),
            );
      }
      if (!mounted) {
        return;
      }
      if (_balanceProtocol != core_proxy.ProviderBalanceProtocol.unsupported) {
        setState(() => _quotaSnapshot = snapshot);
      }
    } catch (error) {
      if (!mounted) {
        return;
      }
      ScaffoldMessenger.of(
        context,
      ).showSnackBar(SnackBar(content: Text(error.toString())));
    } finally {
      if (mounted) {
        setState(() => _quotaProbing = false);
      }
    }
  }

  Future<void> _refreshPluginAuthStatus() async {
    final provider = widget.provider;
    if (provider == null) {
      return;
    }
    // Invalidate in-flight replies even when the draft leaves the saved tuple.
    final generation = ++_pluginAuthStatusGeneration;
    setState(() {
      _pluginAuthStatus = null;
      _pluginAuthError = null;
    });
    if (!_matchesSavedPluginAuth) {
      return;
    }
    try {
      final status = await widget.clients.application
          .getToolPkgProviderAuthStatus(providerId: provider.id);
      if (_isCurrentPluginAuthStatus(generation)) {
        setState(() => _pluginAuthStatus = status);
      }
    } on CoreLinkError catch (error) {
      if (_isCurrentPluginAuthStatus(generation)) {
        setState(() => _pluginAuthError = error.message);
      }
    }
  }

  Future<void> _openPluginAuth() async {
    final provider = widget.provider;
    if (provider == null || !_matchesSavedPluginAuth || _pluginAuthBusy) {
      return;
    }
    setState(() => _pluginAuthBusy = true);
    try {
      await showProviderPluginAuthDialog(
        context: context,
        clients: widget.clients,
        providerId: provider.id,
        providerName: _nameController.text.trim(),
        deviceCode: _interactiveAuthKind == 'device_code',
      );
      if (mounted && _matchesSavedPluginAuth) {
        await _refreshPluginAuthStatus();
      }
    } finally {
      if (mounted) {
        setState(() => _pluginAuthBusy = false);
      }
    }
  }

  Future<void> _signOutPluginAuth() async {
    final provider = widget.provider;
    if (provider == null || !_matchesSavedPluginAuth || _pluginAuthBusy) {
      return;
    }
    setState(() => _pluginAuthBusy = true);
    try {
      await widget.clients.application.clearToolPkgProviderAuth(
        providerId: provider.id,
      );
      if (mounted && _matchesSavedPluginAuth) {
        await _refreshPluginAuthStatus();
      }
    } on CoreLinkError catch (error) {
      if (mounted && _matchesSavedPluginAuth) {
        setState(() => _pluginAuthError = error.message);
      }
    } finally {
      if (mounted) {
        setState(() => _pluginAuthBusy = false);
      }
    }
  }

  Future<void> _refreshCodexStatus() async {
    try {
      final status = await widget.clients.servicesCodexOAuthService
          .sessionStatus();
      if (!mounted) {
        return;
      }
      setState(() {
        _codexStatus = status;
      });
      unawaited(_maybeProbeCodexQuota());
    } catch (_) {
      if (!mounted) {
        return;
      }
      setState(() {
        _codexStatus = null;
      });
    }
  }

  Future<void> _maybeProbeCodexQuota() async {
    if (!_isCodexProvider ||
        _codexStatus?.signedIn != true ||
        _codexAutoQuotaProbeStarted ||
        _quotaProbing ||
        _balanceProtocol == core_proxy.ProviderBalanceProtocol.unsupported) {
      return;
    }
    _codexAutoQuotaProbeStarted = true;
    final cached = _quotaSnapshot;
    if (cached != null &&
        cached.status == core_proxy.QuotaProbeStatus.ok &&
        DateTime.now().millisecondsSinceEpoch - cached.asOfMs <
            const Duration(minutes: 5).inMilliseconds) {
      return;
    }
    await _probeBalance();
  }

  Future<void> _openCodexLogin() async {
    await showCodexLoginDialog(context: context, clients: widget.clients);
    if (!mounted) {
      return;
    }
    await _refreshCodexStatus();
  }

  /// Opens the endpoint selector for providers with declared options.
  Future<void> _showEndpointOptionsDialog() async {
    final options = _selectedEndpointOptions;
    if (options.isEmpty) {
      return;
    }
    final selectedEndpoint = _draftEndpoint;
    await showSatinModalDialog<void>(
      context: context,
      builder: (dialogContext) {
        final l10n = dialogContext.l10n;
        final theme = Theme.of(dialogContext);
        final scheme = theme.colorScheme;
        final isDark = theme.brightness == Brightness.dark;
        final satin = SettingsSatinPalette.of(theme);
        final viewport = MediaQuery.sizeOf(dialogContext);
        final width = (viewport.width - 48).clamp(300.0, 500.0).toDouble();
        final listHeight = (options.length * 56.0).clamp(64.0, 320.0);
        return SatinModalShell(
          width: width,
          animateDimensions: false,
          child: Column(
            mainAxisSize: MainAxisSize.min,
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: <Widget>[
              Padding(
                padding: const EdgeInsets.fromLTRB(18, 12, 14, 10),
                child: Row(
                  children: <Widget>[
                    Container(
                      width: 28,
                      height: 28,
                      decoration: BoxDecoration(
                        color: scheme.primary.withValues(
                          alpha: isDark ? 0.16 : 0.10,
                        ),
                        borderRadius: BorderRadius.circular(8),
                      ),
                      child: Icon(
                        Icons.dns_outlined,
                        size: 15,
                        color: scheme.primary,
                      ),
                    ),
                    const SizedBox(width: 10),
                    Expanded(
                      child: Text(
                        l10n.settingsModelApiEndpoint,
                        style: theme.textTheme.titleSmall?.copyWith(
                          fontSize: 14.5,
                          fontWeight: FontWeight.w700,
                        ),
                      ),
                    ),
                    SatinModalIconButton(
                      icon: Icons.close_rounded,
                      tooltip: MaterialLocalizations.of(
                        dialogContext,
                      ).closeButtonTooltip,
                      onPressed: () => Navigator.of(dialogContext).pop(),
                    ),
                  ],
                ),
              ),
              Container(
                height: 0.8,
                color: scheme.outlineVariant.withValues(alpha: 0.24),
              ),
              SizedBox(
                height: listHeight,
                child: ListView.separated(
                  padding: const EdgeInsets.fromLTRB(14, 10, 14, 10),
                  itemCount: options.length,
                  separatorBuilder: (_, _) => const SizedBox(height: 6),
                  itemBuilder: (context, index) {
                    final option = options[index];
                    final selected = option.endpoint == selectedEndpoint;
                    return InkWell(
                      borderRadius: BorderRadius.circular(10),
                      onTap: () {
                        if (_draftEndpoint != option.endpoint) {
                          _endpointController.text = option.endpoint;
                          unawaited(_refreshPluginAuthStatus());
                        }
                        Navigator.of(dialogContext).pop();
                      },
                      child: Container(
                        padding: const EdgeInsets.symmetric(
                          horizontal: 12,
                          vertical: 9,
                        ),
                        decoration: BoxDecoration(
                          color: selected
                              ? satin.primaryFill
                              : satin.trackFill.withValues(alpha: 0.55),
                          borderRadius: BorderRadius.circular(10),
                          border: Border.all(
                            color: selected
                                ? satin.primaryBorder
                                : satin.trackBorder.withValues(alpha: 0.5),
                            width: selected ? 1.0 : 0.8,
                          ),
                        ),
                        child: Row(
                          children: <Widget>[
                            Expanded(
                              child: Column(
                                crossAxisAlignment: CrossAxisAlignment.start,
                                children: <Widget>[
                                  Text(
                                    option.endpoint,
                                    maxLines: 1,
                                    overflow: TextOverflow.ellipsis,
                                    style: theme.textTheme.bodyMedium?.copyWith(
                                      fontSize: 13,
                                      fontWeight: selected
                                          ? FontWeight.w600
                                          : FontWeight.w500,
                                    ),
                                  ),
                                  if (option.label !=
                                      option.endpoint) ...<Widget>[
                                    const SizedBox(height: 2),
                                    Text(
                                      option.label,
                                      maxLines: 1,
                                      overflow: TextOverflow.ellipsis,
                                      style: theme.textTheme.bodySmall
                                          ?.copyWith(
                                            fontSize: 11.5,
                                            color: scheme.onSurfaceVariant,
                                          ),
                                    ),
                                  ],
                                ],
                              ),
                            ),
                            if (selected) ...<Widget>[
                              const SizedBox(width: 8),
                              Icon(
                                Icons.check_circle_rounded,
                                size: 17,
                                color: scheme.primary,
                              ),
                            ],
                          ],
                        ),
                      ),
                    );
                  },
                ),
              ),
              Container(
                height: 0.8,
                color: scheme.outlineVariant.withValues(alpha: 0.24),
              ),
              Padding(
                padding: const EdgeInsets.fromLTRB(14, 10, 14, 12),
                child: Row(
                  mainAxisAlignment: MainAxisAlignment.end,
                  children: <Widget>[
                    SatinModalActionButton(
                      label: l10n.cancel,
                      onPressed: () => Navigator.of(dialogContext).pop(),
                    ),
                  ],
                ),
              ),
            ],
          ),
        );
      },
    );
  }

  /// Validates positive seconds within the Core unsigned integer range.
  String? _validateTimeout(String? text) {
    final seconds = int.tryParse(text ?? '', radix: 10);
    return seconds != null && seconds > 0 && seconds <= 0xffffffff
        ? null
        : context.l10n.settingsModelProviderInvalidNumber;
  }

  /// Accepts the provider default or a positive delay supported by the Host timer.
  String? _validateFirstOutputTimeout(String? text) {
    if (text == null || text.trim().isEmpty) return null;
    final seconds = int.tryParse(text, radix: 10);
    return seconds != null && seconds > 0 && seconds <= 0x7fffffff ~/ 1000
        ? null
        : context.l10n.settingsModelProviderInvalidNumber;
  }

  /// Collects the same settings for credential tests and saved profiles.
  core_proxy.ProviderHttpOptions get _httpOptions =>
      core_proxy.ProviderHttpOptions(
        gzipRequestBody: _gzipRequestBody,
        connectTimeoutSeconds: int.parse(_connectTimeout.text, radix: 10),
        readTimeoutSeconds: int.parse(_readTimeout.text, radix: 10),
        firstOutputTimeoutSeconds: int.tryParse(
          _firstOutputTimeout.text,
          radix: 10,
        ),
      );

  core_proxy.ProviderProfile _buildDraftProfile({
    required String id,
    required List<core_proxy.ModelProfile> models,
    required String keyRotationMode,
    int? requestLimitOverride,
    int? maxConcurrentOverride,
  }) {
    final reqLimit =
        requestLimitOverride ??
        int.tryParse(_requestLimitController.text, radix: 10) ??
        0;
    final maxConc =
        maxConcurrentOverride ??
        int.tryParse(_maxConcurrentController.text, radix: 10) ??
        1;
    return core_proxy.ProviderProfile(
      id: id,
      name: _nameController.text.trim(),
      providerTypeId: _selectedProviderTypeId!,
      providerType: _apiProviderTypeForId(_selectedProviderTypeId!),
      anthropicPromptCachePolicy: _providerCache,
      authMethodId: _authMethodId,
      endpoint: _isCodexProvider
          ? 'https://chatgpt.com/backend-api/codex/responses'
          : _draftEndpoint,
      apiKey: !_usesApiKey
          ? ''
          : _isLocalProvider
          ? _apiKeyController.text
          : _primaryKey,
      useMultipleApiKeys:
          _usesApiKey && !_isLocalProvider && _keyPool.length > 1,
      apiKeyPool: _usesApiKey && !_isLocalProvider
          ? _keyPool
          : const <core_proxy.ApiKeyInfo>[],
      currentKeyIndex: 0,
      keyRotationMode: keyRotationMode,
      customHeaders: _customHeadersController.text,
      httpOptions: _httpOptions,
      requestLimitPerMinute: reqLimit,
      maxConcurrentRequests: maxConc,
      priceRate: parseProviderPriceRate(_priceRateController.text),
      rateWindows: _rateWindows,
      models: models,
    );
  }

  /// Probes a draft credential using the current endpoint, headers, and first model.
  Future<core_proxy.ApiKeyInfo> _testPoolEntry(core_proxy.ApiKeyInfo entry) {
    if (!_validateProviderForm()) {
      return Future.error(FormatException(context.l10n.settingsAdvanced));
    }
    final provider = widget.provider!;
    final requestLimit = int.tryParse(_requestLimitController.text, radix: 10);
    final maxConcurrent = int.tryParse(
      _maxConcurrentController.text,
      radix: 10,
    );
    if (requestLimit == null || maxConcurrent == null) {
      throw FormatException(context.l10n.settingsModelProviderInvalidNumber);
    }
    return widget.clients.application.testProviderApiKey(
      provider: _buildDraftProfile(
        id: provider.id,
        models: provider.models,
        keyRotationMode: provider.keyRotationMode,
        requestLimitOverride: requestLimit,
        maxConcurrentOverride: maxConcurrent,
      ),
      keyId: entry.id,
    );
  }

  /// Validates provider fields and reveals invalid advanced settings.
  bool _validateProviderForm() {
    final invalidFields = _formKey.currentState!.validateGranularly();
    final advancedContext = _advancedSectionKey.currentContext;
    if (advancedContext != null &&
        invalidFields.any((field) {
          var insideAdvanced = false;
          field.context.visitAncestorElements((ancestor) {
            if (ancestor == advancedContext) {
              insideAdvanced = true;
              return false;
            }
            return true;
          });
          return insideAdvanced;
        })) {
      setState(() => _advancedExpanded = true);
    }
    return invalidFields.isEmpty && _selectedCatalog() != null;
  }

  /// Saves provider settings from the dialog form.
  void _save({bool authorize = false}) {
    if (!_validateProviderForm()) {
      return;
    }
    final catalog = _selectedCatalog()!;
    if (catalog.pluginPackageName != null && _selectedAuthMethod == null) {
      return;
    }
    Navigator.of(context).pop(
      _ProviderEditSaveResult(
        cachePolicy: _providerCache,
        name: _nameController.text.trim(),
        providerTypeId: catalog.providerTypeId,
        authMethodId: _authMethodId,
        signInAfterSave: authorize ? _interactiveAuthKind : null,
        endpoint: _isCodexProvider
            ? 'https://chatgpt.com/backend-api/codex/responses'
            : _draftEndpoint,
        apiKey: !_usesApiKey
            ? ''
            : _isLocalProvider
            ? _apiKeyController.text
            : _primaryKey,
        useMultipleApiKeys:
            _usesApiKey && !_isLocalProvider && _keyPool.length > 1,
        apiKeyPool: _usesApiKey && !_isLocalProvider
            ? _keyPool
            : const <core_proxy.ApiKeyInfo>[],
        customHeaders: _customHeadersController.text,
        httpOptions: _httpOptions,
        requestLimitPerMinute: int.parse(
          _requestLimitController.text,
          radix: 10,
        ),
        maxConcurrentRequests: int.parse(
          _maxConcurrentController.text,
          radix: 10,
        ),
        priceRate: parseProviderPriceRate(_priceRateController.text),
        rateWindows: _rateWindows,
        probeConfig:
            _probeConfigDirty ||
                _balanceProtocol != core_proxy.ProviderBalanceProtocol.auto
            ? _buildDraftProbeConfig(widget.provider?.id ?? '')
            : null,
        shouldRefreshQuotaAfterSave:
            _probeConfigDirty ||
            _quotaSnapshot != null &&
                _quotaSnapshot!.status == core_proxy.QuotaProbeStatus.ok,
      ),
    );
  }

  void _openProviderPickerStep() {
    setState(() {
      _transitionForward = false;
      _selectingProvider = true;
    });
  }

  /// Builds editable provider settings with seamless morphing between catalog
  /// selection and profile configuration.
  @override
  Widget build(BuildContext context) {
    final l10n = context.l10n;
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    final isDark = theme.brightness == Brightness.dark;
    final satin = SettingsSatinPalette.of(theme);
    final editing = widget.provider != null;
    final viewport = MediaQuery.sizeOf(context);
    final isPicker = _selectingProvider;

    final modalWidth = isPicker
        ? (viewport.width - 40).clamp(300.0, 900.0).toDouble()
        : (viewport.width - 40).clamp(300.0, 660.0).toDouble();
    final modalHeight = isPicker
        ? (viewport.height - 48).clamp(340.0, 620.0).toDouble()
        : (viewport.height - 48).clamp(340.0, 660.0).toDouble();

    final visibleCatalogCount = widget.catalogEntries
        .where(
          (e) => e.providerTypeId != core_proxy.ApiProviderType.other.value,
        )
        .length;
    final selectedCatalog = isPicker ? null : _selectedCatalog();

    final Widget headerContent;
    if (isPicker) {
      headerContent = Row(
        key: const ValueKey<String>('header-picker'),
        children: <Widget>[
          Container(
            width: 30,
            height: 30,
            decoration: BoxDecoration(
              gradient: LinearGradient(
                begin: Alignment.topLeft,
                end: Alignment.bottomRight,
                colors: <Color>[
                  scheme.primary.withValues(alpha: isDark ? 0.24 : 0.16),
                  scheme.primary.withValues(alpha: isDark ? 0.10 : 0.06),
                ],
              ),
              borderRadius: BorderRadius.circular(9),
              border: Border.all(
                color: scheme.primary.withValues(alpha: isDark ? 0.36 : 0.26),
                width: 0.85,
              ),
            ),
            child: Icon(
              Icons.grid_view_rounded,
              size: 16,
              color: scheme.primary,
            ),
          ),
          const SizedBox(width: 11),
          Expanded(
            child: Row(
              children: <Widget>[
                Flexible(
                  child: Text(
                    editing
                        ? l10n.settingsModelProviderType
                        : l10n.settingsModelCreateProvider,
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                    style: theme.textTheme.titleMedium?.copyWith(
                      fontSize: 15.5,
                      fontWeight: FontWeight.w700,
                      letterSpacing: 0.1,
                    ),
                  ),
                ),
                const SizedBox(width: 8),
                Container(
                  padding: const EdgeInsets.symmetric(
                    horizontal: 7,
                    vertical: 2,
                  ),
                  decoration: BoxDecoration(
                    color: satin.trackFill,
                    borderRadius: BorderRadius.circular(99),
                    border: Border.all(color: satin.trackBorder, width: 0.75),
                  ),
                  child: Text(
                    '$visibleCatalogCount',
                    style: theme.textTheme.labelSmall?.copyWith(
                      fontSize: 10.5,
                      fontWeight: FontWeight.w700,
                      color: scheme.onSurfaceVariant,
                    ),
                  ),
                ),
              ],
            ),
          ),
        ],
      );
    } else {
      final catalog = selectedCatalog!;
      final catalogDisplayName = providerCatalogDisplayName(context, catalog);
      headerContent = Row(
        key: ValueKey<String>('header-config-${catalog.providerTypeId}'),
        children: <Widget>[
          if (!editing) ...<Widget>[
            SatinModalIconButton(
              icon: Icons.arrow_back_rounded,
              tooltip: l10n.back,
              onPressed: _keyTesting || _pluginAuthBusy
                  ? null
                  : _openProviderPickerStep,
            ),
            const SizedBox(width: 8),
          ],
          Container(
            width: 30,
            height: 30,
            decoration: BoxDecoration(
              color: scheme.primary.withValues(alpha: isDark ? 0.15 : 0.09),
              borderRadius: BorderRadius.circular(9),
              border: Border.all(
                color: scheme.primary.withValues(alpha: isDark ? 0.30 : 0.22),
                width: 0.85,
              ),
            ),
            alignment: Alignment.center,
            child: catalog.pluginPackageName != null
                ? ProviderLogo(
                    providerTypeId: catalog.providerTypeId,
                    fallbackName: catalogDisplayName,
                    size: 18,
                    showBackdrop: false,
                    clients: widget.clients,
                    pluginPackageName: catalog.pluginPackageName,
                  )
                : ProviderBrandLogo(
                    asset: catalog.logoAsset,
                    colored: catalog.logoColored,
                    name: catalogDisplayName,
                    size: 18,
                  ),
          ),
          const SizedBox(width: 10),
          Expanded(
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              mainAxisSize: MainAxisSize.min,
              children: <Widget>[
                Text(
                  editing
                      ? l10n.settingsModelEditProvider
                      : l10n.settingsModelCreateProvider,
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                  style: theme.textTheme.titleMedium?.copyWith(
                    fontSize: 15,
                    fontWeight: FontWeight.w700,
                    height: 1.15,
                  ),
                ),
                Text(
                  catalogDisplayName,
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                  style: theme.textTheme.bodySmall?.copyWith(
                    fontSize: 11.5,
                    color: scheme.onSurfaceVariant,
                    height: 1.2,
                  ),
                ),
              ],
            ),
          ),
        ],
      );
    }

    final Widget bodyContent = isPicker
        ? _buildPickerStepBody(context)
        : _buildConfigStepBody(context, selectedCatalog!);

    final Widget footerContent = isPicker
        ? _buildPickerFooter(context, editing: editing)
        : _buildConfigFooter(context, editing: editing);

    return SatinModalShell(
      width: modalWidth,
      height: modalHeight,
      animateDimensions: true,
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: <Widget>[
          Padding(
            padding: const EdgeInsets.fromLTRB(18, 12, 14, 11),
            child: Row(
              children: <Widget>[
                Expanded(
                  child: AnimatedSwitcher(
                    duration: const Duration(milliseconds: 240),
                    switchInCurve: Curves.easeOutCubic,
                    switchOutCurve: Curves.easeInCubic,
                    transitionBuilder: (child, animation) => FadeTransition(
                      opacity: animation,
                      child: SlideTransition(
                        position: Tween<Offset>(
                          begin: Offset(_transitionForward ? 0.04 : -0.04, 0),
                          end: Offset.zero,
                        ).animate(animation),
                        child: child,
                      ),
                    ),
                    child: headerContent,
                  ),
                ),
                const SizedBox(width: 8),
                SatinModalIconButton(
                  icon: Icons.close_rounded,
                  tooltip: MaterialLocalizations.of(context).closeButtonTooltip,
                  onPressed: () => Navigator.of(context).pop(),
                ),
              ],
            ),
          ),
          Container(
            height: 0.85,
            color: scheme.outlineVariant.withValues(
              alpha: isDark ? 0.24 : 0.34,
            ),
          ),
          Expanded(child: bodyContent),
          Container(
            height: 0.85,
            color: scheme.outlineVariant.withValues(
              alpha: isDark ? 0.24 : 0.34,
            ),
          ),
          AnimatedSwitcher(
            duration: const Duration(milliseconds: 200),
            child: footerContent,
          ),
        ],
      ),
    );
  }

  Widget _buildPickerStepBody(BuildContext context) {
    final configuredKeys = widget.configuredProviderTypeIds
        .map(_providerCatalogKey)
        .toSet();
    return Padding(
      key: const ValueKey<String>('step-picker'),
      padding: const EdgeInsets.fromLTRB(18, 12, 18, 8),
      child: ProviderTypePicker(
        entries: widget.catalogEntries,
        configuredProviderTypeIds: <String>{
          for (final entry in widget.catalogEntries)
            if (configuredKeys.contains(
              _providerCatalogKey(entry.providerTypeId),
            ))
              entry.providerTypeId,
        },
        selectedProviderTypeId: _selectedProviderTypeId,
        onSelected: _onProviderTypeChanged,
        clients: widget.clients,
      ),
    );
  }

  Widget _buildPickerFooter(BuildContext context, {required bool editing}) {
    final l10n = context.l10n;
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;

    return Padding(
      key: const ValueKey<String>('footer-picker'),
      padding: const EdgeInsets.fromLTRB(18, 9, 16, 11),
      child: Row(
        children: <Widget>[
          Expanded(
            child: widget.configuredProviderTypeIds.isNotEmpty
                ? Row(
                    mainAxisSize: MainAxisSize.min,
                    children: <Widget>[
                      Container(
                        width: 6,
                        height: 6,
                        decoration: const BoxDecoration(
                          color: Color(0xFF65CE98),
                          shape: BoxShape.circle,
                          boxShadow: <BoxShadow>[
                            BoxShadow(color: Color(0x6665CE98), blurRadius: 5),
                          ],
                        ),
                      ),
                      const SizedBox(width: 6),
                      Flexible(
                        child: Text(
                          l10n.settingsModelProviderAlreadyAdded,
                          maxLines: 1,
                          overflow: TextOverflow.ellipsis,
                          style: theme.textTheme.bodySmall?.copyWith(
                            fontSize: 11.5,
                            color: scheme.onSurfaceVariant,
                          ),
                        ),
                      ),
                    ],
                  )
                : const SizedBox.shrink(),
          ),
          const SizedBox(width: 12),
          SatinModalActionButton(
            label: l10n.cancel,
            onPressed: () {
              if (_selectedProviderTypeId == null) {
                Navigator.of(context).pop();
              } else {
                setState(() {
                  _transitionForward = true;
                  _selectingProvider = false;
                });
              }
            },
          ),
        ],
      ),
    );
  }

  Widget _buildConfigStepBody(
    BuildContext context,
    core_proxy.ProviderCatalogEntry selectedCatalog,
  ) {
    final l10n = context.l10n;
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    final isDark = theme.brightness == Brightness.dark;
    final satin = SettingsSatinPalette.of(theme);
    final endpointOptions = _selectedEndpointOptions;
    final requiresAuthSelection =
        selectedCatalog.pluginPackageName != null && _authMethodId == null;
    final selectedName = providerCatalogDisplayName(context, selectedCatalog);

    return KeyedSubtree(
      key: ValueKey<String>('step-config-${selectedCatalog.providerTypeId}'),
      child: Theme(
        data: theme.copyWith(
          inputDecorationTheme: theme.inputDecorationTheme.copyWith(
            isDense: true,
            filled: true,
            fillColor: satin.trackFill.withValues(alpha: isDark ? 0.80 : 0.65),
            contentPadding: const EdgeInsets.symmetric(
              horizontal: 12,
              vertical: 11,
            ),
            border: OutlineInputBorder(
              borderRadius: BorderRadius.circular(11),
              borderSide: BorderSide(color: satin.trackBorder, width: 0.85),
            ),
            enabledBorder: OutlineInputBorder(
              borderRadius: BorderRadius.circular(11),
              borderSide: BorderSide(color: satin.trackBorder, width: 0.85),
            ),
            focusedBorder: OutlineInputBorder(
              borderRadius: BorderRadius.circular(11),
              borderSide: BorderSide(
                color: scheme.primary.withValues(alpha: 0.72),
                width: 1.2,
              ),
            ),
          ),
        ),
        child: Form(
          key: _formKey,
          child: SingleChildScrollView(
            padding: const EdgeInsets.fromLTRB(18, 14, 18, 14),
            child: Column(
              mainAxisSize: MainAxisSize.min,
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: <Widget>[
                _DialogTextField(
                  controller: _nameController,
                  label: l10n.settingsModelProfileName,
                  requiredField: true,
                  onChanged: (_) => _providerNameEdited = true,
                  validator: (value) {
                    final isDuplicate = widget.occupiedProviderNames.contains(
                      value!.trim(),
                    );
                    return isDuplicate
                        ? l10n.settingsModelDuplicateProviderName
                        : null;
                  },
                ),
                Padding(
                  padding: const EdgeInsets.only(bottom: 12),
                  child: Semantics(
                    button: true,
                    child: InkWell(
                      borderRadius: BorderRadius.circular(11),
                      onTap: _keyTesting || _pluginAuthBusy
                          ? null
                          : _openProviderPickerStep,
                      child: InputDecorator(
                        decoration: _satinFieldDecoration(
                          context,
                          label: l10n.settingsModelProviderType,
                        ),
                        child: Row(
                          children: <Widget>[
                            if (selectedCatalog.pluginPackageName
                                case final packageName?)
                              ProviderLogo(
                                providerTypeId: selectedCatalog.providerTypeId,
                                fallbackName: selectedName,
                                size: 20,
                                showBackdrop: false,
                                clients: widget.clients,
                                pluginPackageName: packageName,
                              )
                            else
                              ProviderBrandLogo(
                                asset: selectedCatalog.logoAsset,
                                colored: selectedCatalog.logoColored,
                                name: selectedName,
                                size: 20,
                              ),
                            const SizedBox(width: 10),
                            Expanded(
                              child: Text(
                                selectedName,
                                maxLines: 1,
                                overflow: TextOverflow.ellipsis,
                                style: theme.textTheme.bodyMedium?.copyWith(
                                  fontSize: 13.5,
                                  fontWeight: FontWeight.w500,
                                ),
                              ),
                            ),
                            Icon(
                              Icons.unfold_more_rounded,
                              size: 18,
                              color: scheme.onSurfaceVariant,
                            ),
                          ],
                        ),
                      ),
                    ),
                  ),
                ),
                _DialogTextField(
                  controller: _endpointController,
                  label: l10n.settingsModelApiEndpoint,
                  requiredField: !_isLocalProvider,
                  readOnly: _isCodexProvider || _pluginAuthBusy,
                  keyboardType: TextInputType.url,
                  onChanged: (_) => unawaited(_refreshPluginAuthStatus()),
                  inputFormatters: <TextInputFormatter>[
                    FilteringTextInputFormatter.deny(RegExp(r'\s')),
                  ],
                  suffixIcon: _isCodexProvider
                      ? const Icon(Icons.lock_outline, size: 18)
                      : (endpointOptions.isEmpty
                            ? null
                            : IconButton(
                                tooltip: l10n.settingsModelApiEndpoint,
                                icon: const Icon(Icons.arrow_drop_down_rounded),
                                onPressed: _pluginAuthBusy
                                    ? null
                                    : _showEndpointOptionsDialog,
                              )),
                ),
                if (_selectedProviderTypeId == 'LOCAL_GATEWAY')
                  Padding(
                    padding: const EdgeInsets.only(bottom: 12),
                    child: Text(l10n.settingsModelLocalGatewayHint),
                  ),
                if (_selectedProviderTypeId == 'ANTHROPIC' ||
                    _selectedProviderTypeId == 'ANTHROPIC_GENERIC')
                  Padding(
                    padding: const EdgeInsets.only(bottom: 12),
                    child: _PromptCacheSelector(
                      value: _providerCache,
                      onChanged: (value) =>
                          setState(() => _providerCache = value),
                    ),
                  ),
                if (selectedCatalog.pluginPackageName != null &&
                    (selectedCatalog.authMethods.length > 1 ||
                        requiresAuthSelection))
                  Padding(
                    padding: const EdgeInsets.only(bottom: 12),
                    child: DropdownButtonFormField<String>(
                      key: ValueKey(selectedCatalog.providerTypeId),
                      initialValue: _authMethodId,
                      isExpanded: true,
                      decoration: _satinFieldDecoration(
                        context,
                        label: l10n.settingsModelProviderAuthMethod,
                        helperText: requiresAuthSelection
                            ? l10n.settingsModelProviderAuthMethodUnavailable
                            : null,
                        helperMaxLines: 4,
                        errorMaxLines: 4,
                      ),
                      validator: (value) => value == null
                          ? l10n.settingsModelProviderAuthMethodUnavailable
                          : null,
                      items: <DropdownMenuItem<String>>[
                        for (final method in selectedCatalog.authMethods)
                          DropdownMenuItem<String>(
                            value: method.id,
                            child: Text(_authMethodLabel(method)),
                          ),
                      ],
                      onChanged: _pluginAuthBusy ? null : _onAuthMethodChanged,
                    ),
                  ),
                if (_isCodexProvider)
                  _CodexLoginField(
                    status: _codexStatus,
                    onLogin: _openCodexLogin,
                  )
                else if (_interactiveAuthKind != null)
                  _ProviderPluginAuthField(
                    method: _selectedAuthMethod!,
                    status: _pluginAuthStatus,
                    error: _pluginAuthError,
                    busy: _pluginAuthBusy,
                    canAuthenticate: _matchesSavedPluginAuth,
                    onLogin: _openPluginAuth,
                    onLogout: _signOutPluginAuth,
                  )
                else if (selectedCatalog.pluginPackageName != null &&
                    _selectedAuthMethod?.kind == 'none')
                  Padding(
                    padding: const EdgeInsets.only(bottom: 12),
                    child: Row(
                      children: <Widget>[
                        Icon(
                          Icons.lock_open_outlined,
                          size: 17,
                          color: scheme.onSurfaceVariant,
                        ),
                        const SizedBox(width: 8),
                        Text(_authMethodLabel(_selectedAuthMethod!)),
                      ],
                    ),
                  ),
                ProviderBalanceCard(
                  providerTypeId: selectedCatalog.providerTypeId,
                  isLocalProvider: _isLocalProvider,
                  hasCredentials: _hasCredentialsForBalance,
                  snapshot: _quotaSnapshot,
                  probing: _quotaProbing,
                  protocol: _balanceProtocol,
                  onProtocolChanged: (next) => setState(() {
                    _balanceProtocol = next;
                    _probeConfigDirty = true;
                    if (next ==
                        core_proxy.ProviderBalanceProtocol.unsupported) {
                      _quotaSnapshot = null;
                    }
                  }),
                  customPathController: _customBalancePathController,
                  customAmountPathController:
                      _customBalanceAmountPathController,
                  customCurrencyPathController:
                      _customBalanceCurrencyPathController,
                  customCurrencyController: _customBalanceCurrencyController,
                  onProbe: _probeBalance,
                ),
                if (_usesApiKey && _isLocalProvider)
                  Padding(
                    padding: const EdgeInsets.only(bottom: 12),
                    child: ApiKeyTextField(
                      key: ValueKey<String?>(_selectedProviderTypeId),
                      controller: _apiKeyController,
                      labelText: selectedCatalog.pluginPackageName == null
                          ? l10n.settingsModelApiKey
                          : _authMethodLabel(_selectedAuthMethod!),
                    ),
                  )
                else if (_usesApiKey)
                  ApiKeyPoolEditor(
                    key: ValueKey((_selectedProviderTypeId, _authMethodId)),
                    onResetHealth: widget.provider == null
                        ? null
                        : () => widget.clients.preferencesModelConfigManager
                              .clearProviderApiKeyFailures(
                                providerId: widget.provider!.id,
                              ),
                    entries: _keyPool,
                    allowEmpty: _selectedProviderTypeId == 'LOCAL_GATEWAY',
                    keySnapshots: <String, core_proxy.KeyQuotaSnapshot>{
                      for (final ks
                          in _quotaSnapshot?.keySnapshots ??
                              const <core_proxy.KeyQuotaSnapshot>[])
                        ks.keyId: ks,
                    },
                    onChanged: (entries) => setState(() {
                      _keyPool = entries;
                    }),
                    onTestingChanged: (value) =>
                        setState(() => _keyTesting = value),
                    onTestEntry: widget.provider?.models.isNotEmpty == true
                        ? _testPoolEntry
                        : null,
                  ),
                Container(
                  key: _advancedSectionKey,
                  decoration: BoxDecoration(
                    color: satin.trackFill.withValues(
                      alpha: isDark ? 0.55 : 0.45,
                    ),
                    borderRadius: BorderRadius.circular(12),
                    border: Border.all(
                      color: _advancedExpanded
                          ? scheme.primary.withValues(
                              alpha: isDark ? 0.28 : 0.22,
                            )
                          : satin.trackBorder.withValues(alpha: 0.65),
                      width: 0.85,
                    ),
                  ),
                  child: Column(
                    crossAxisAlignment: CrossAxisAlignment.stretch,
                    mainAxisSize: MainAxisSize.min,
                    children: <Widget>[
                      InkWell(
                        borderRadius: _advancedExpanded
                            ? const BorderRadius.vertical(
                                top: Radius.circular(12),
                              )
                            : BorderRadius.circular(12),
                        onTap: () => setState(
                          () => _advancedExpanded = !_advancedExpanded,
                        ),
                        child: Padding(
                          padding: const EdgeInsets.symmetric(
                            horizontal: 12,
                            vertical: 10,
                          ),
                          child: Row(
                            children: <Widget>[
                              Icon(
                                Icons.tune_rounded,
                                size: 16,
                                color: _advancedExpanded
                                    ? scheme.primary
                                    : scheme.onSurfaceVariant,
                              ),
                              const SizedBox(width: 8),
                              Expanded(
                                child: Row(
                                  children: <Widget>[
                                    Flexible(
                                      child: Text(
                                        l10n.settingsAdvanced,
                                        maxLines: 1,
                                        overflow: TextOverflow.ellipsis,
                                        style: theme.textTheme.titleSmall
                                            ?.copyWith(
                                              fontSize: 13.5,
                                              fontWeight: FontWeight.w700,
                                            ),
                                      ),
                                    ),
                                    if (parseProviderPriceRate(
                                          _priceRateController.text,
                                        )
                                        case final r?
                                        when (r - 1.0).abs() >
                                            0.0001) ...<Widget>[
                                      const SizedBox(width: 8),
                                      _ProviderInfoBadge(
                                        label: '${formatCompactMultiplier(r)}×',
                                      ),
                                    ],
                                    if (_rateWindows.isNotEmpty) ...<Widget>[
                                      const SizedBox(width: 6),
                                      _ProviderInfoBadge(
                                        label:
                                            '${l10n.settingsModelRateWindows} (${_rateWindows.length})',
                                      ),
                                    ],
                                  ],
                                ),
                              ),
                              AnimatedRotation(
                                turns: _advancedExpanded ? 0.5 : 0.0,
                                duration: const Duration(milliseconds: 210),
                                curve: Curves.easeOutCubic,
                                child: Icon(
                                  Icons.keyboard_arrow_down_rounded,
                                  size: 18,
                                  color: scheme.onSurfaceVariant,
                                ),
                              ),
                            ],
                          ),
                        ),
                      ),
                      AnimatedSize(
                        duration: const Duration(milliseconds: 220),
                        curve: Curves.easeOutCubic,
                        alignment: Alignment.topCenter,
                        child: Offstage(
                          offstage: !_advancedExpanded,
                          child: Column(
                            crossAxisAlignment: CrossAxisAlignment.stretch,
                            mainAxisSize: MainAxisSize.min,
                            children: <Widget>[
                              Container(
                                height: 0.75,
                                color: scheme.outlineVariant.withValues(
                                  alpha: isDark ? 0.22 : 0.30,
                                ),
                              ),
                              Padding(
                                padding: const EdgeInsets.fromLTRB(
                                  12,
                                  12,
                                  12,
                                  12,
                                ),
                                child: Column(
                                  crossAxisAlignment:
                                      CrossAxisAlignment.stretch,
                                  children: <Widget>[
                                    ValueListenableBuilder<TextEditingValue>(
                                      valueListenable: _endpointController,
                                      builder: (context, value, _) {
                                        final schedule = selectedCatalog
                                            .officialPricingSchedule;
                                        final uri = Uri.tryParse(
                                          value.text.trim(),
                                        );
                                        final isOfficial =
                                            uri != null &&
                                            uri.scheme == 'https' &&
                                            uri.host ==
                                                schedule?.endpointHost &&
                                            uri.port == 443 &&
                                            uri.userInfo.isEmpty;
                                        return ProviderBillingEditor(
                                          priceRateController:
                                              _priceRateController,
                                          rateWindows: _rateWindows,
                                          officialSchedule: isOfficial
                                              ? schedule
                                              : null,
                                          onRateWindowsChanged: (windows) =>
                                              setState(
                                                () => _rateWindows = windows,
                                              ),
                                        );
                                      },
                                    ),
                                    const SizedBox(height: 14),
                                    Divider(
                                      height: 1,
                                      thickness: 0.75,
                                      color: scheme.outlineVariant.withValues(
                                        alpha: isDark ? 0.2 : 0.28,
                                      ),
                                    ),
                                    const SizedBox(height: 12),
                                    if (!_isLocalProvider &&
                                        selectedCatalog.pluginPackageName ==
                                            null) ...[
                                      _RequestCompressionSelector(
                                        gzip: _gzipRequestBody,
                                        onChanged: (value) => setState(
                                          () => _gzipRequestBody = value,
                                        ),
                                      ),
                                      const SizedBox(height: 12),
                                      Row(
                                        children: [
                                          Expanded(
                                            child: _DialogTextField(
                                              controller: _connectTimeout,
                                              label: l10n
                                                  .settingsModelConnectTimeout,
                                              numberOnly: true,
                                              validator: _validateTimeout,
                                            ),
                                          ),
                                          const SizedBox(width: 10),
                                          Expanded(
                                            child: _DialogTextField(
                                              controller: _readTimeout,
                                              label:
                                                  l10n.settingsModelReadTimeout,
                                              numberOnly: true,
                                              validator: _validateTimeout,
                                            ),
                                          ),
                                        ],
                                      ),
                                      const SizedBox(height: 12),
                                      _DialogTextField(
                                        controller: _firstOutputTimeout,
                                        label: l10n
                                            .settingsModelFirstOutputTimeout,
                                        helperText: l10n
                                            .settingsModelFirstOutputTimeoutDefault,
                                        keyboardType: TextInputType.number,
                                        validator: _validateFirstOutputTimeout,
                                      ),
                                    ],
                                    ProviderCustomHeadersEditor(
                                      controller: _customHeadersController,
                                    ),
                                    const SizedBox(height: 12),
                                    Row(
                                      children: <Widget>[
                                        Expanded(
                                          child: _DialogTextField(
                                            controller: _requestLimitController,
                                            label:
                                                l10n.settingsModelRequestLimit,
                                            numberOnly: true,
                                          ),
                                        ),
                                        const SizedBox(width: 10),
                                        Expanded(
                                          child: _DialogTextField(
                                            controller:
                                                _maxConcurrentController,
                                            label:
                                                l10n.settingsModelMaxConcurrent,
                                            numberOnly: true,
                                          ),
                                        ),
                                      ],
                                    ),
                                  ],
                                ),
                              ),
                            ],
                          ),
                        ),
                      ),
                    ],
                  ),
                ),
              ],
            ),
          ),
        ),
      ),
    );
  }

  Widget _buildConfigFooter(BuildContext context, {required bool editing}) {
    final l10n = context.l10n;
    return Padding(
      key: const ValueKey<String>('footer-config'),
      padding: const EdgeInsets.fromLTRB(18, 10, 16, 12),
      child: Row(
        children: <Widget>[
          if (editing)
            SatinModalActionButton(
              label: l10n.delete,
              icon: Icons.delete_outline_rounded,
              destructive: true,
              onPressed: () =>
                  Navigator.of(context).pop(const _ProviderEditDeleteResult()),
            ),
          const Spacer(),
          Wrap(
            spacing: 8,
            runSpacing: 8,
            children: <Widget>[
              SatinModalActionButton(
                label: l10n.cancel,
                onPressed: () => Navigator.of(context).pop(),
              ),
              if (_interactiveAuthKind != null)
                SatinModalActionButton(
                  label: l10n.settingsModelProviderSaveAndSignIn,
                  tonal: true,
                  onPressed: _keyTesting || _pluginAuthBusy
                      ? null
                      : () => _save(authorize: true),
                ),
              SatinModalActionButton(
                label: l10n.save,
                primary: true,
                onPressed: _keyTesting || _pluginAuthBusy ? null : _save,
              ),
            ],
          ),
        ],
      ),
    );
  }
}

sealed class _AvailableModelSelection {
  const _AvailableModelSelection();
}

class _AvailableModelsPicked extends _AvailableModelSelection {
  const _AvailableModelsPicked(this.models);

  final List<core_proxy.AvailableProviderModel> models;
}

class _AvailableModelCustom extends _AvailableModelSelection {
  const _AvailableModelCustom();
}

/// Selectable models and catalog freshness after the model catalog was downloaded again.
class _AvailableModelsReload {
  const _AvailableModelsReload({
    required this.models,
    required this.catalogStatus,
  });

  final List<core_proxy.AvailableProviderModel> models;
  final core_proxy.ModelCatalogStatus catalogStatus;
}

class _AvailableModelDialog extends StatefulWidget {
  const _AvailableModelDialog({
    required this.models,
    required this.catalogStatus,
    required this.onRetryCatalog,
  });

  final List<core_proxy.AvailableProviderModel> models;
  final core_proxy.ModelCatalogStatus catalogStatus;
  final Future<_AvailableModelsReload> Function() onRetryCatalog;

  /// Opens immediately while the available models and catalog status load.
  static Future<_AvailableModelSelection?> show({
    required BuildContext context,
    required Future<_AvailableModelsReload> initialLoad,
    required String providerName,
    required Future<_AvailableModelsReload> Function() onRetryCatalog,
  }) {
    return showOperitDialog<_AvailableModelSelection>(
      context: context,
      builder: (context) => FutureBuilder<_AvailableModelsReload>(
        future: initialLoad,
        builder: (context, snapshot) {
          if (snapshot.connectionState != ConnectionState.done) {
            return const Dialog(
              child: SizedBox(width: 320, height: 240, child: M3LoadingPane()),
            );
          }
          if (snapshot.hasError) {
            final error = snapshot.error!;
            if (error is! CoreLinkError) {
              Error.throwWithStackTrace(error, snapshot.stackTrace!);
            }
            return _AddProviderModelErrorDialog(
              errorDetails: core_proxy.CoreProxyErrorDetails.fromCoreLinkError(
                error,
              ),
              providerName: providerName,
              showCustomAction: true,
              onCustom: () =>
                  Navigator.of(context).pop(const _AvailableModelCustom()),
              onDismiss: () => Navigator.of(context).pop(),
            );
          }
          final loaded = snapshot.requireData;
          return _AvailableModelDialog(
            models: loaded.models,
            catalogStatus: loaded.catalogStatus,
            onRetryCatalog: onRetryCatalog,
          );
        },
      ),
    );
  }

  @override
  State<_AvailableModelDialog> createState() => _AvailableModelDialogState();
}

enum _AvailableModelListScope { fetched, all }

// Lucide SVG Icons (MIT License)
const String _kSvgClose =
    '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M18 6 6 18"/><path d="m6 6 12 12"/></svg>';
const String _kSvgCheck =
    '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.5" stroke-linecap="round" stroke-linejoin="round"><path d="M20 6 9 17l-5-5"/></svg>';
const String _kSvgChevronDown =
    '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m6 9 6 6 6-6"/></svg>';

const String _kSvgSearch =
    '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="11" cy="11" r="8"/><path d="m21 21-4.3-4.3"/></svg>';

const String _kSvgLayers =
    '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m12.83 2.18a2 2 0 0 0-1.66 0L2.6 6.08a1 1 0 0 0 0 1.83l8.58 3.91a2 2 0 0 0 1.66 0l8.58-3.9a1 1 0 0 0 0-1.83Z"/><path d="m22 12.5-8.58 3.91a2 2 0 0 1-1.66 0L2 12.5"/><path d="m22 17.5-8.58 3.91a2 2 0 0 1-1.66 0L2 17.5"/></svg>';

const String _kSvgSparkles =
    '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M9.937 15.5A2 2 0 0 0 8.5 14.063l-6.135-1.582a.5.5 0 0 1 0-.962L8.5 9.936A2 2 0 0 0 9.937 8.5l1.582-6.135a.5.5 0 0 1 .963 0L14.063 8.5A2 2 0 0 0 15.5 9.937l6.135 1.581a.5.5 0 0 1 0 .964L15.5 14.063a2 2 0 0 0-1.437 1.437l-1.582 6.135a.5.5 0 0 1-.963 0z"/><path d="M20 3v4"/><path d="M22 5h-4"/><path d="M4 17v2"/><path d="M5 18H3"/></svg>';

const String _kSvgHistory =
    '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M3 12a9 9 0 1 0 9-9 9.75 9.75 0 0 0-6.74 2.74L3 8"/><path d="M3 3v5h5"/><path d="M12 7v5l4 2"/></svg>';

const String _kSvgCheckSquare =
    '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><rect width="18" height="18" x="3" y="3" rx="2"/><path d="m9 12 2 2 4-4"/></svg>';

const String _kSvgCloudOff =
    '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m2 2 20 20"/><path d="M5.782 5.782A7 7 0 0 0 9 19h8.5a4.5 4.5 0 0 0 1.307-.193"/><path d="M21.532 16.5A4.5 4.5 0 0 0 17.5 10h-1.79A7.008 7.008 0 0 0 10 5.07"/></svg>';

const String _kSvgSearchX =
    '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m13.5 8.5-5 5"/><path d="m8.5 8.5 5 5"/><circle cx="11" cy="11" r="8"/><path d="m21 21-4.3-4.3"/></svg>';

class _LucideIcon extends StatelessWidget {
  const _LucideIcon(this.svg, {this.size = 18, this.color});

  final String svg;
  final double size;
  final Color? color;

  @override
  Widget build(BuildContext context) {
    final effectiveColor = color ?? Theme.of(context).colorScheme.onSurface;
    return SvgPicture.string(
      svg,
      width: size,
      height: size,
      colorFilter: ColorFilter.mode(effectiveColor, BlendMode.srcIn),
    );
  }
}

class _ModernCheckbox extends StatelessWidget {
  const _ModernCheckbox({
    required this.checked,
    required this.onTap,
    this.partial = false,
  });

  final bool checked;

  /// Whether only some of what the box stands for is checked; the box shows a dash.
  final bool partial;
  final VoidCallback? onTap;

  @override
  Widget build(BuildContext context) {
    final colorScheme = Theme.of(context).colorScheme;
    final filled = checked || partial;
    return InkWell(
      onTap: onTap,
      borderRadius: BorderRadius.circular(6),
      child: Container(
        width: 18,
        height: 18,
        decoration: BoxDecoration(
          color: filled ? colorScheme.primary : Colors.transparent,
          borderRadius: BorderRadius.circular(5),
          border: Border.all(
            color: filled
                ? colorScheme.primary
                : colorScheme.outlineVariant.withValues(alpha: 0.5),
            width: 1.4,
          ),
        ),
        child: checked
            ? Center(
                child: _LucideIcon(
                  _kSvgCheck,
                  size: 13,
                  color: colorScheme.onPrimary,
                ),
              )
            : (partial
                  ? Center(
                      child: Icon(
                        Icons.remove_rounded,
                        size: 14,
                        color: colorScheme.onPrimary,
                      ),
                    )
                  : null),
      ),
    );
  }
}

class _TransformerScopeSlider extends StatelessWidget {
  const _TransformerScopeSlider({
    required this.scope,
    required this.fetchedLabel,
    required this.allLabel,
    required this.onChanged,
  });

  final _AvailableModelListScope scope;
  final String fetchedLabel;
  final String allLabel;
  final ValueChanged<_AvailableModelListScope> onChanged;

  /// Builds the model selection controls with the current dialog state.
  @override
  Widget build(BuildContext context) {
    final colorScheme = Theme.of(context).colorScheme;
    final isAll = scope == _AvailableModelListScope.all;

    return Container(
      height: 38,
      padding: const EdgeInsets.all(3),
      decoration: BoxDecoration(
        color: colorScheme.surfaceContainerHighest.withValues(alpha: 0.35),
        borderRadius: BorderRadius.circular(10),
        border: Border.all(
          color: colorScheme.outlineVariant.withValues(alpha: 0.18),
        ),
      ),
      child: LayoutBuilder(
        builder: (context, constraints) {
          final itemWidth = (constraints.maxWidth - 2) / 2;
          return Stack(
            children: <Widget>[
              // Fluid Transformer sliding thumb
              AnimatedAlign(
                duration: const Duration(milliseconds: 260),
                curve: Curves.fastOutSlowIn,
                alignment: isAll ? Alignment.centerRight : Alignment.centerLeft,
                child: Container(
                  width: itemWidth,
                  height: double.infinity,
                  decoration: BoxDecoration(
                    color: colorScheme.primaryContainer.withValues(alpha: 0.65),
                    borderRadius: BorderRadius.circular(8),
                    border: Border.all(
                      color: colorScheme.primary.withValues(alpha: 0.35),
                      width: 1,
                    ),
                    boxShadow: <BoxShadow>[
                      BoxShadow(
                        color: colorScheme.shadow.withValues(alpha: 0.12),
                        blurRadius: 4,
                        offset: const Offset(0, 1),
                      ),
                    ],
                  ),
                ),
              ),
              // Option labels with smooth morph animation
              Row(
                children: <Widget>[
                  Expanded(
                    child: _SliderOptionItem(
                      icon: _kSvgSparkles,
                      label: fetchedLabel,
                      selected: !isAll,
                      onTap: () => onChanged(_AvailableModelListScope.fetched),
                    ),
                  ),
                  Expanded(
                    child: _SliderOptionItem(
                      icon: _kSvgHistory,
                      label: allLabel,
                      selected: isAll,
                      onTap: () => onChanged(_AvailableModelListScope.all),
                    ),
                  ),
                ],
              ),
            ],
          );
        },
      ),
    );
  }
}

class _SliderOptionItem extends StatelessWidget {
  const _SliderOptionItem({
    required this.icon,
    required this.label,
    required this.selected,
    required this.onTap,
  });

  final String icon;
  final String label;
  final bool selected;
  final VoidCallback onTap;

  /// Builds the model selection controls with the current dialog state.
  @override
  Widget build(BuildContext context) {
    final colorScheme = Theme.of(context).colorScheme;
    final textTheme = Theme.of(context).textTheme;

    return Material(
      color: Colors.transparent,
      child: InkWell(
        onTap: onTap,
        borderRadius: BorderRadius.circular(8),
        child: Center(
          child: AnimatedDefaultTextStyle(
            duration: const Duration(milliseconds: 220),
            curve: Curves.easeInOut,
            style: textTheme.labelMedium!.copyWith(
              fontWeight: selected
                  ? OperitFontWeight.bold
                  : OperitFontWeight.medium,
              color: selected
                  ? colorScheme.onPrimaryContainer
                  : colorScheme.onSurfaceVariant,
            ),
            child: Row(
              mainAxisSize: MainAxisSize.min,
              mainAxisAlignment: MainAxisAlignment.center,
              children: <Widget>[
                AnimatedScale(
                  scale: selected ? 1.06 : 0.94,
                  duration: const Duration(milliseconds: 220),
                  curve: Curves.easeOutBack,
                  child: _LucideIcon(
                    icon,
                    size: 14,
                    color: selected
                        ? colorScheme.primary
                        : colorScheme.onSurfaceVariant,
                  ),
                ),
                const SizedBox(width: 6),
                Flexible(
                  child: Text(
                    label,
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                  ),
                ),
              ],
            ),
          ),
        ),
      ),
    );
  }
}

class _AvailableModelDialogState extends State<_AvailableModelDialog> {
  final _searchController = TextEditingController();
  final Set<String> _selectedModelIds = <String>{};
  late _AvailableModelListScope _scope;
  late List<core_proxy.AvailableProviderModel> _models;
  late core_proxy.ModelCatalogStatus _catalogStatus;
  bool _retryingCatalog = false;
  String? _retryError;

  /// Initializes the live model listing and catalog selection state.
  @override
  void initState() {
    super.initState();
    _models = widget.models;
    _catalogStatus = widget.catalogStatus;
    final hasFetched = _models.any(_availableProviderModelIsFetched);
    _scope = hasFetched
        ? _AvailableModelListScope.fetched
        : _AvailableModelListScope.all;
  }

  /// Downloads the model catalog again and describes the provider's models with it.
  Future<void> _retryCatalog() async {
    setState(() {
      _retryingCatalog = true;
      _retryError = null;
    });
    try {
      final reload = await widget.onRetryCatalog();
      if (!mounted) {
        return;
      }
      setState(() {
        _models = reload.models;
        _catalogStatus = reload.catalogStatus;
        final modelIds = _models.map((model) => model.modelId).toSet();
        _selectedModelIds.retainWhere(modelIds.contains);
      });
    } on CoreLinkError catch (error) {
      if (!mounted) {
        return;
      }
      setState(() {
        _retryError = core_proxy.CoreProxyErrorDetails.fromCoreLinkError(
          error,
        ).message;
      });
    } finally {
      if (mounted) {
        setState(() => _retryingCatalog = false);
      }
    }
  }

  /// Releases the model search controller.
  @override
  void dispose() {
    _searchController.dispose();
    super.dispose();
  }

  /// Returns models in the current fetched-or-history scope.
  List<core_proxy.AvailableProviderModel> _scopedModels() {
    if (_scope == _AvailableModelListScope.all) {
      return _models;
    }
    return _models
        .where(_availableProviderModelIsFetched)
        .toList(growable: false);
  }

  /// Filters scoped models according to the current search query.
  List<core_proxy.AvailableProviderModel> _filteredModels(
    AppLocalizations l10n,
  ) {
    final query = _searchController.text.trim().toLowerCase();
    final scopedModels = _scopedModels();
    if (query.isEmpty) {
      return scopedModels;
    }
    return scopedModels
        .where((model) {
          final text =
              '${model.modelId} ${_availableModelSubtitle(l10n, model, includeSource: _scope == _AvailableModelListScope.all)}'
                  .toLowerCase();
          return text.contains(query);
        })
        .toList(growable: false);
  }

  /// Switches between fetched-only and catalog-history listings.
  void _setScope(_AvailableModelListScope scope) {
    setState(() {
      _scope = scope;
      if (scope == _AvailableModelListScope.fetched) {
        _selectedModelIds.removeWhere((modelId) {
          return _models.any(
            (model) =>
                model.modelId == modelId &&
                !_availableProviderModelIsFetched(model),
          );
        });
      }
    });
  }

  /// Toggles the selected state of one catalog model.
  void _toggleModel(core_proxy.AvailableProviderModel model) {
    setState(() {
      if (_selectedModelIds.contains(model.modelId)) {
        _selectedModelIds.remove(model.modelId);
      } else {
        _selectedModelIds.add(model.modelId);
      }
    });
  }

  /// Returns the selected catalog models in their displayed catalog order.
  List<core_proxy.AvailableProviderModel> _selectedModels() {
    return _models
        .where((model) => _selectedModelIds.contains(model.modelId))
        .toList(growable: false);
  }

  /// Returns whether all currently filtered models are selected.
  bool _areAllFilteredSelected(
    List<core_proxy.AvailableProviderModel> filtered,
  ) {
    if (filtered.isEmpty) {
      return false;
    }
    return filtered.every((model) => _selectedModelIds.contains(model.modelId));
  }

  /// Selects or clears all currently filtered models.
  void _toggleSelectAll(List<core_proxy.AvailableProviderModel> filtered) {
    setState(() {
      if (_areAllFilteredSelected(filtered)) {
        for (final model in filtered) {
          _selectedModelIds.remove(model.modelId);
        }
      } else {
        for (final model in filtered) {
          _selectedModelIds.add(model.modelId);
        }
      }
    });
  }

  /// Builds the model selection controls with the current dialog state.
  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final colorScheme = theme.colorScheme;
    final textTheme = theme.textTheme;
    final l10n = context.l10n;
    final query = _searchController.text.trim();
    final filteredModels = _filteredModels(l10n);
    final includeSource = _scope == _AvailableModelListScope.all;
    final fetchedCount = _models.where(_availableProviderModelIsFetched).length;
    final allCount = _models.length;
    final allFilteredSelected = _areAllFilteredSelected(filteredModels);
    final emptyFetched =
        query.isEmpty && _scope == _AvailableModelListScope.fetched;

    final viewport = MediaQuery.sizeOf(context);
    final dialogWidth = (viewport.width - 32).clamp(320.0, 560.0).toDouble();
    final dialogHeight = (viewport.height - 48).clamp(320.0, 600.0).toDouble();

    return Dialog(
      insetPadding: const EdgeInsets.all(16),
      clipBehavior: Clip.antiAlias,
      shape: RoundedRectangleBorder(borderRadius: BorderRadius.circular(16)),
      child: SizedBox(
        width: dialogWidth,
        height: dialogHeight,
        child: Column(
          children: <Widget>[
            Padding(
              padding: const EdgeInsets.fromLTRB(18, 12, 12, 12),
              child: Row(
                children: <Widget>[
                  Container(
                    width: 32,
                    height: 32,
                    decoration: BoxDecoration(
                      color: colorScheme.primary.withValues(alpha: 0.12),
                      borderRadius: BorderRadius.circular(9),
                    ),
                    child: Center(
                      child: _LucideIcon(
                        _kSvgLayers,
                        size: 18,
                        color: colorScheme.primary,
                      ),
                    ),
                  ),
                  const SizedBox(width: 12),
                  Expanded(
                    child: Text(
                      l10n.settingsModelAddModel,
                      maxLines: 1,
                      overflow: TextOverflow.ellipsis,
                      style: textTheme.titleMedium?.copyWith(
                        fontWeight: OperitFontWeight.bold,
                      ),
                    ),
                  ),
                  TextButton(
                    style: SettingsControlStyles.sectionTextButton(),
                    onPressed: () => Navigator.of(
                      context,
                    ).pop(const _AvailableModelCustom()),
                    child: Text(l10n.settingsModelAddManual),
                  ),
                  IconButton(
                    tooltip: MaterialLocalizations.of(
                      context,
                    ).closeButtonTooltip,
                    icon: _LucideIcon(
                      _kSvgClose,
                      size: 16,
                      color: colorScheme.onSurfaceVariant,
                    ),
                    visualDensity: VisualDensity.compact,
                    onPressed: () => Navigator.of(context).pop(),
                  ),
                ],
              ),
            ),
            const Divider(height: 1),
            Padding(
              padding: const EdgeInsets.fromLTRB(16, 12, 16, 8),
              child: Column(
                children: <Widget>[
                  Container(
                    height: 38,
                    decoration: BoxDecoration(
                      color: colorScheme.surfaceContainerHighest.withValues(
                        alpha: 0.35,
                      ),
                      borderRadius: BorderRadius.circular(10),
                      border: Border.all(
                        color: colorScheme.outlineVariant.withValues(
                          alpha: 0.25,
                        ),
                      ),
                    ),
                    child: TextField(
                      controller: _searchController,
                      style: textTheme.bodyMedium,
                      textAlignVertical: TextAlignVertical.center,
                      decoration: InputDecoration(
                        isDense: true,
                        contentPadding: const EdgeInsets.symmetric(
                          horizontal: 12,
                        ),
                        border: InputBorder.none,
                        prefixIcon: Padding(
                          padding: const EdgeInsets.all(10),
                          child: _LucideIcon(
                            _kSvgSearch,
                            size: 16,
                            color: colorScheme.onSurfaceVariant.withValues(
                              alpha: 0.7,
                            ),
                          ),
                        ),
                        prefixIconConstraints: const BoxConstraints(
                          minWidth: 36,
                          minHeight: 36,
                        ),
                        hintText: l10n.search,
                        hintStyle: textTheme.bodyMedium?.copyWith(
                          color: colorScheme.onSurfaceVariant.withValues(
                            alpha: 0.6,
                          ),
                        ),
                        suffixIcon: _searchController.text.isNotEmpty
                            ? IconButton(
                                tooltip: l10n.clearSearch,
                                icon: _LucideIcon(
                                  _kSvgClose,
                                  size: 14,
                                  color: colorScheme.onSurfaceVariant,
                                ),
                                visualDensity: VisualDensity.compact,
                                padding: EdgeInsets.zero,
                                onPressed: () {
                                  _searchController.clear();
                                  setState(() {});
                                },
                              )
                            : null,
                        suffixIconConstraints: const BoxConstraints(
                          minWidth: 32,
                          minHeight: 32,
                        ),
                      ),
                      onChanged: (_) => setState(() {}),
                    ),
                  ),
                  const SizedBox(height: 10),
                  Row(
                    children: <Widget>[
                      Expanded(
                        child: _TransformerScopeSlider(
                          scope: _scope,
                          fetchedLabel:
                              '${l10n.settingsModelAvailableFetchedOnly} ($fetchedCount)',
                          allLabel:
                              '${l10n.settingsModelAvailableIncludeHistory} ($allCount)',
                          onChanged: _setScope,
                        ),
                      ),
                      if (filteredModels.isNotEmpty) ...<Widget>[
                        const SizedBox(width: 10),
                        Material(
                          color: colorScheme.surfaceContainerHighest.withValues(
                            alpha: 0.35,
                          ),
                          shape: RoundedRectangleBorder(
                            borderRadius: BorderRadius.circular(10),
                            side: BorderSide(
                              color: colorScheme.outlineVariant.withValues(
                                alpha: 0.15,
                              ),
                            ),
                          ),
                          child: InkWell(
                            onTap: () => _toggleSelectAll(filteredModels),
                            borderRadius: BorderRadius.circular(10),
                            child: Padding(
                              padding: const EdgeInsets.symmetric(
                                horizontal: 10,
                                vertical: 7,
                              ),
                              child: Row(
                                mainAxisSize: MainAxisSize.min,
                                children: <Widget>[
                                  _LucideIcon(
                                    allFilteredSelected
                                        ? _kSvgClose
                                        : _kSvgCheckSquare,
                                    size: 14,
                                    color: allFilteredSelected
                                        ? colorScheme.error
                                        : colorScheme.primary,
                                  ),
                                  const SizedBox(width: 5),
                                  Text(
                                    allFilteredSelected
                                        ? l10n.clear
                                        : l10n.settingsWorkspaceSelectAllCurrentList,
                                    style: textTheme.labelMedium?.copyWith(
                                      color: allFilteredSelected
                                          ? colorScheme.error
                                          : colorScheme.primary,
                                      fontWeight: OperitFontWeight.bold,
                                    ),
                                  ),
                                ],
                              ),
                            ),
                          ),
                        ),
                      ],
                    ],
                  ),
                  const SizedBox(height: 8),
                  _CatalogStatusLine(
                    status: _catalogStatus,
                    retryError: _retryError,
                    retrying: _retryingCatalog,
                    onRetry: _retryCatalog,
                  ),
                ],
              ),
            ),
            Expanded(
              child: filteredModels.isEmpty
                  ? ListView(
                      padding: const EdgeInsets.symmetric(
                        vertical: 36,
                        horizontal: 16,
                      ),
                      children: <Widget>[
                        Center(
                          child: _LucideIcon(
                            emptyFetched ? _kSvgCloudOff : _kSvgSearchX,
                            size: 36,
                            color: colorScheme.onSurfaceVariant.withValues(
                              alpha: 0.5,
                            ),
                          ),
                        ),
                        const SizedBox(height: 10),
                        Text(
                          emptyFetched
                              ? l10n.settingsModelAvailableEmptyFetched
                              : l10n.noData,
                          textAlign: TextAlign.center,
                          style: textTheme.bodyMedium?.copyWith(
                            color: colorScheme.onSurfaceVariant,
                          ),
                        ),
                      ],
                    )
                  : ListView.builder(
                      padding: const EdgeInsets.fromLTRB(16, 4, 16, 12),
                      itemCount: filteredModels.length,
                      itemBuilder: (context, index) {
                        final model = filteredModels[index];
                        return _AvailableModelItemCard(
                          model: model,
                          selected: _selectedModelIds.contains(model.modelId),
                          includeSource: includeSource,
                          onTap: () => _toggleModel(model),
                        );
                      },
                    ),
            ),
            const Divider(height: 1),
            Padding(
              padding: const EdgeInsets.fromLTRB(18, 12, 16, 12),
              child: Row(
                children: <Widget>[
                  Expanded(
                    child: Text(
                      _selectedModelIds.isEmpty
                          ? ''
                          : l10n.settingsModelCheckedCount(
                              _selectedModelIds.length,
                            ),
                      maxLines: 1,
                      overflow: TextOverflow.ellipsis,
                      style: textTheme.bodySmall?.copyWith(
                        color: colorScheme.onSurfaceVariant,
                        fontWeight: OperitFontWeight.medium,
                      ),
                    ),
                  ),
                  TextButton(
                    onPressed: () => Navigator.of(context).pop(),
                    style: TextButton.styleFrom(
                      visualDensity: VisualDensity.compact,
                      padding: const EdgeInsets.symmetric(
                        horizontal: 16,
                        vertical: 8,
                      ),
                      shape: RoundedRectangleBorder(
                        borderRadius: BorderRadius.circular(10),
                      ),
                    ),
                    child: Text(l10n.cancel),
                  ),
                  const SizedBox(width: 10),
                  FilledButton(
                    onPressed: _selectedModelIds.isEmpty
                        ? null
                        : () => Navigator.of(
                            context,
                          ).pop(_AvailableModelsPicked(_selectedModels())),
                    style: FilledButton.styleFrom(
                      visualDensity: VisualDensity.compact,
                      padding: const EdgeInsets.symmetric(
                        horizontal: 18,
                        vertical: 8,
                      ),
                      shape: RoundedRectangleBorder(
                        borderRadius: BorderRadius.circular(10),
                      ),
                    ),
                    child: Text(
                      '${l10n.settingsModelAddModelShort} (${_selectedModelIds.length})',
                    ),
                  ),
                ],
              ),
            ),
          ],
        ),
      ),
    );
  }
}

class _AvailableModelItemCard extends StatelessWidget {
  const _AvailableModelItemCard({
    required this.model,
    required this.selected,
    required this.includeSource,
    required this.onTap,
  });

  final core_proxy.AvailableProviderModel model;
  final bool selected;
  final bool includeSource;
  final VoidCallback onTap;

  /// Builds the model selection controls with the current dialog state.
  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final colorScheme = theme.colorScheme;
    final textTheme = theme.textTheme;
    final l10n = context.l10n;
    final contextLengthText = _formatContextLength(
      model.context?.maxContextTokens,
    );

    return Padding(
      padding: const EdgeInsets.only(bottom: 6),
      child: Material(
        color: selected
            ? colorScheme.primaryContainer.withValues(alpha: 0.22)
            : colorScheme.surfaceContainerHighest.withValues(alpha: 0.2),
        shape: RoundedRectangleBorder(
          borderRadius: BorderRadius.circular(10),
          side: BorderSide(
            color: selected
                ? colorScheme.primary.withValues(alpha: 0.45)
                : colorScheme.outlineVariant.withValues(alpha: 0.18),
          ),
        ),
        clipBehavior: Clip.antiAlias,
        child: InkWell(
          onTap: onTap,
          child: Padding(
            padding: const EdgeInsets.symmetric(horizontal: 12, vertical: 9),
            child: Row(
              children: <Widget>[
                _ModernCheckbox(checked: selected, onTap: onTap),
                const SizedBox(width: 12),
                Expanded(
                  child: Column(
                    crossAxisAlignment: CrossAxisAlignment.start,
                    mainAxisSize: MainAxisSize.min,
                    children: <Widget>[
                      Text(
                        modelDisplayName(
                          model.modelId,
                          listedName: model.listed?.name,
                        ),
                        style: textTheme.bodyMedium?.copyWith(
                          fontWeight: OperitFontWeight.bold,
                          color: selected
                              ? colorScheme.primary
                              : colorScheme.onSurface,
                        ),
                        maxLines: 1,
                        overflow: TextOverflow.ellipsis,
                      ),
                      const SizedBox(height: 4),
                      Wrap(
                        spacing: 6,
                        runSpacing: 4,
                        crossAxisAlignment: WrapCrossAlignment.center,
                        children: <Widget>[
                          _ModelCapabilityCapsules(
                            modelId: model.modelId,
                            listedName: model.listed?.name,
                            contextLengthLabel: contextLengthText,
                            capabilities: model.capabilities,
                          ),
                          if (includeSource)
                            Container(
                              padding: const EdgeInsets.symmetric(
                                horizontal: 6,
                                vertical: 1.5,
                              ),
                              decoration: BoxDecoration(
                                color: colorScheme.surfaceContainerHighest,
                                borderRadius: BorderRadius.circular(6),
                              ),
                              child: Text(
                                _availableProviderModelIsFetched(model)
                                    ? l10n.settingsModelAvailableSourceFetched
                                    : l10n.settingsModelAvailableSourceHistory,
                                style: textTheme.labelSmall?.copyWith(
                                  color: colorScheme.onSurfaceVariant,
                                  fontSize: 11,
                                ),
                              ),
                            ),
                          if (model.catalogModelId == null &&
                              model.capabilities == null)
                            Container(
                              padding: const EdgeInsets.symmetric(
                                horizontal: 6,
                                vertical: 1.5,
                              ),
                              decoration: BoxDecoration(
                                color: colorScheme.errorContainer.withValues(
                                  alpha: 0.45,
                                ),
                                borderRadius: BorderRadius.circular(6),
                              ),
                              child: Text(
                                l10n.settingsModelUnrecognized,
                                style: textTheme.labelSmall?.copyWith(
                                  color: colorScheme.onErrorContainer,
                                  fontSize: 11,
                                ),
                              ),
                            ),
                          if (model.builtinTools.isNotEmpty)
                            Container(
                              padding: const EdgeInsets.symmetric(
                                horizontal: 5,
                                vertical: 1.5,
                              ),
                              decoration: BoxDecoration(
                                color: colorScheme.tertiaryContainer.withValues(
                                  alpha: 0.35,
                                ),
                                borderRadius: BorderRadius.circular(6),
                              ),
                              child: Text(
                                l10n.settingsModelBuiltinTools,
                                style: textTheme.labelSmall?.copyWith(
                                  color: colorScheme.tertiary,
                                  fontSize: 10,
                                ),
                              ),
                            ),
                        ],
                      ),
                    ],
                  ),
                ),
              ],
            ),
          ),
        ),
      ),
    );
  }
}

/// Describes the active catalog without surfacing background download failures.
class _CatalogStatusLine extends StatelessWidget {
  const _CatalogStatusLine({
    required this.status,
    required this.retryError,
    required this.retrying,
    required this.onRetry,
  });

  final core_proxy.ModelCatalogStatus status;
  final String? retryError;
  final bool retrying;
  final VoidCallback onRetry;

  /// Builds the model selection controls with the current dialog state.
  @override
  Widget build(BuildContext context) {
    final l10n = context.l10n;
    final theme = Theme.of(context);
    final colorScheme = theme.colorScheme;
    final error = retryError;
    final updatedAt = status.updatedAt;
    final String message;
    if (error != null) {
      message = l10n.settingsModelCatalogUpdateFailed(error);
    } else if (updatedAt == null) {
      message = l10n.settingsModelCatalogBundled;
    } else {
      message = l10n.settingsModelCatalogUpdatedAt(
        _formatCatalogTime(updatedAt),
      );
    }
    final failed = error != null;
    final color = failed ? colorScheme.error : colorScheme.onSurfaceVariant;
    return Row(
      children: <Widget>[
        Icon(
          failed ? Icons.error_outline : Icons.info_outline,
          size: 14,
          color: color,
        ),
        const SizedBox(width: 6),
        Expanded(
          child: Text(
            message,
            maxLines: 2,
            overflow: TextOverflow.ellipsis,
            style: theme.textTheme.labelSmall?.copyWith(
              color: color,
              fontSize: 11,
            ),
          ),
        ),
        if (retrying)
          const Padding(
            padding: EdgeInsets.symmetric(horizontal: 8),
            child: M3LoadingIndicator(size: 14),
          )
        else
          TextButton(
            onPressed: onRetry,
            style: TextButton.styleFrom(
              visualDensity: VisualDensity.compact,
              padding: const EdgeInsets.symmetric(horizontal: 8),
            ),
            child: Text(l10n.settingsModelCatalogRetry),
          ),
      ],
    );
  }
}

/// Formats a catalog download time as local month, day and time.
String _formatCatalogTime(int updatedAt) {
  final time = DateTime.fromMillisecondsSinceEpoch(updatedAt).toLocal();
  String twoDigits(int value) => value.toString().padLeft(2, '0');
  return '${twoDigits(time.month)}-${twoDigits(time.day)} '
      '${twoDigits(time.hour)}:${twoDigits(time.minute)}';
}

class _TextInputDialog extends StatefulWidget {
  const _TextInputDialog({
    required this.title,
    required this.label,
    this.validator,
  });

  final String title;
  final String label;
  final String? Function(String? value)? validator;

  /// Shows a validated dialog for entering a single text value.
  static Future<String?> show({
    required BuildContext context,
    required String title,
    required String label,
    String? Function(String? value)? validator,
  }) {
    return showOperitDialog<String>(
      context: context,
      builder: (context) =>
          _TextInputDialog(title: title, label: label, validator: validator),
    );
  }

  @override
  State<_TextInputDialog> createState() => _TextInputDialogState();
}

class _TextInputDialogState extends State<_TextInputDialog> {
  final _formKey = GlobalKey<FormState>();
  final _controller = TextEditingController();

  @override
  void dispose() {
    _controller.dispose();
    super.dispose();
  }

  /// Validates and returns the entered value while preserving invalid input.
  void _save() {
    if (!_formKey.currentState!.validate()) {
      return;
    }
    Navigator.of(context).pop(_controller.text.trim());
  }

  @override
  Widget build(BuildContext context) {
    final l10n = context.l10n;
    return AlertDialog(
      title: Text(widget.title),
      content: Form(
        key: _formKey,
        autovalidateMode: AutovalidateMode.onUserInteraction,
        child: _DialogTextField(
          controller: _controller,
          label: widget.label,
          requiredField: true,
          validator: widget.validator,
        ),
      ),
      actions: <Widget>[
        TextButton(
          onPressed: () => Navigator.of(context).pop(),
          child: Text(l10n.cancel),
        ),
        FilledButton(onPressed: _save, child: Text(l10n.save)),
      ],
    );
  }
}

class _ProviderCardList extends StatelessWidget {
  const _ProviderCardList({
    required this.providers,
    required this.summaries,
    required this.chatBinding,
    required this.clients,
    this.quotaSnapshots = const <String, core_proxy.ProviderQuotaSnapshot>{},
    required this.onOpenProvider,
  });

  final List<core_proxy.ProviderProfile> providers;
  final List<core_proxy.ProviderModelSummary> summaries;
  final core_proxy.FunctionModelBinding chatBinding;
  final GeneratedCoreProxyClients clients;
  final Map<String, core_proxy.ProviderQuotaSnapshot> quotaSnapshots;
  final void Function(core_proxy.ProviderProfile provider) onOpenProvider;

  @override
  Widget build(BuildContext context) {
    if (providers.isEmpty) {
      return const SizedBox.shrink();
    }
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: <Widget>[
        for (var index = 0; index < providers.length; index++) ...<Widget>[
          if (index > 0) const SizedBox(height: 8),
          _ProviderCard(
            provider: providers[index],
            summaries: summaries,
            chatBinding: chatBinding,
            clients: clients,
            pluginPackageName: ProviderLogo.pluginPackageOf(
              providers[index].providerTypeId,
            ),
            quotaSnapshot: quotaSnapshots[providers[index].id],
            onOpen: () => onOpenProvider(providers[index]),
          ),
        ],
      ],
    );
  }
}

class _ProviderCard extends StatelessWidget {
  const _ProviderCard({
    required this.provider,
    required this.summaries,
    required this.chatBinding,
    required this.clients,
    required this.pluginPackageName,
    this.quotaSnapshot,
    required this.onOpen,
  });

  final core_proxy.ProviderProfile provider;
  final List<core_proxy.ProviderModelSummary> summaries;
  final core_proxy.FunctionModelBinding chatBinding;
  final GeneratedCoreProxyClients clients;
  final String? pluginPackageName;
  final core_proxy.ProviderQuotaSnapshot? quotaSnapshot;
  final VoidCallback onOpen;

  @override
  Widget build(BuildContext context) {
    final l10n = context.l10n;
    final colorScheme = Theme.of(context).colorScheme;
    final chatProvider = provider.id == chatBinding.providerId;
    final displayedModel = _displayedModelForProvider(provider, chatBinding);
    final displayedSummary = displayedModel == null
        ? null
        : _summaryForModelOrNull(summaries, provider.id, displayedModel.id);
    final contextLabel = _formatContextLength(
      displayedSummary?.context.maxContextTokens,
    );
    final multimodal = _isMultimodalCapabilities(
      displayedSummary?.capabilities,
    );
    final radius = BorderRadius.circular(12);
    return Material(
      color: chatProvider
          ? colorScheme.primaryContainer.withValues(alpha: 0.16)
          : colorScheme.surfaceContainerHighest.withValues(alpha: 0.28),
      shape: RoundedRectangleBorder(
        borderRadius: radius,
        side: BorderSide(
          color: chatProvider
              ? colorScheme.primary.withValues(alpha: 0.45)
              : colorScheme.outlineVariant.withValues(alpha: 0.28),
        ),
      ),
      clipBehavior: Clip.antiAlias,
      child: InkWell(
        borderRadius: radius,
        onTap: onOpen,
        child: Padding(
          padding: const EdgeInsets.symmetric(horizontal: 12, vertical: 10),
          child: Row(
            children: <Widget>[
              ProviderLogo(
                providerTypeId: provider.providerTypeId,
                fallbackName: provider.name,
                size: 30,
                clients: clients,
                pluginPackageName: pluginPackageName,
              ),
              const SizedBox(width: 12),
              Expanded(
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  mainAxisSize: MainAxisSize.min,
                  children: <Widget>[
                    Row(
                      children: <Widget>[
                        Expanded(
                          child: Text(
                            provider.name,
                            maxLines: 1,
                            overflow: TextOverflow.ellipsis,
                            style: Theme.of(context).textTheme.titleSmall
                                ?.copyWith(fontWeight: OperitFontWeight.bold),
                          ),
                        ),
                        const SizedBox(width: 8),
                        if (chatProvider)
                          SettingsActivePill(
                            label: l10n.settingsModelCurrentMain,
                          )
                        else
                          Icon(
                            Icons.chevron_right,
                            size: 20,
                            color: colorScheme.onSurfaceVariant,
                          ),
                      ],
                    ),
                    const SizedBox(height: 2),
                    Wrap(
                      spacing: 8,
                      runSpacing: 4,
                      crossAxisAlignment: WrapCrossAlignment.center,
                      children: <Widget>[
                        Text(
                          displayedModel == null
                              ? l10n.settingsModelNoModels
                              : modelDisplayName(
                                  displayedModel.id,
                                  listedName: displayedModel.listed?.name,
                                ),
                          maxLines: 1,
                          overflow: TextOverflow.ellipsis,
                          style: Theme.of(context).textTheme.bodySmall!
                              .copyWith(color: colorScheme.onSurfaceVariant),
                        ),
                        Wrap(
                          spacing: 6,
                          runSpacing: 4,
                          crossAxisAlignment: WrapCrossAlignment.center,
                          children: <Widget>[
                            if (multimodal)
                              _ProviderInfoBadge(
                                label: l10n.settingsModelMultimodalBadge,
                              ),
                            if (contextLabel != null)
                              _ProviderInfoBadge(label: contextLabel),
                            if (quotaSnapshot case final snapshot?
                                when snapshot.status ==
                                    core_proxy.QuotaProbeStatus.ok)
                              ProviderBalancePill(snapshot: snapshot),
                          ],
                        ),
                      ],
                    ),
                  ],
                ),
              ),
            ],
          ),
        ),
      ),
    );
  }
}

class _ProviderInfoBadge extends StatelessWidget {
  const _ProviderInfoBadge({required this.label});

  final String label;

  @override
  Widget build(BuildContext context) {
    final colorScheme = Theme.of(context).colorScheme;
    return Container(
      padding: const EdgeInsets.symmetric(horizontal: 7, vertical: 2),
      decoration: ShapeDecoration(
        color: colorScheme.surfaceContainerHighest.withValues(alpha: 0.6),
        shape: const StadiumBorder(),
      ),
      child: Text(
        label,
        style: Theme.of(context).textTheme.labelSmall?.copyWith(
          color: colorScheme.onSurfaceVariant,
          fontWeight: OperitFontWeight.bold,
        ),
      ),
    );
  }
}

class _ProviderHeaderCapsule extends StatelessWidget {
  const _ProviderHeaderCapsule({
    required this.provider,
    required this.modelCountLabel,
    required this.clients,
    required this.pluginPackageName,
  });

  final core_proxy.ProviderProfile provider;
  final String modelCountLabel;
  final GeneratedCoreProxyClients clients;
  final String? pluginPackageName;

  @override
  Widget build(BuildContext context) {
    final colorScheme = Theme.of(context).colorScheme;
    final label = '${provider.name} · $modelCountLabel';

    return Container(
      padding: const EdgeInsets.fromLTRB(4, 4, 11, 4),
      decoration: ShapeDecoration(
        color: colorScheme.surfaceContainerHighest.withValues(alpha: 0.45),
        shape: StadiumBorder(
          side: BorderSide(
            color: colorScheme.outlineVariant.withValues(alpha: 0.35),
          ),
        ),
      ),
      child: Row(
        mainAxisSize: MainAxisSize.min,
        children: <Widget>[
          ProviderLogo(
            providerTypeId: provider.providerTypeId,
            fallbackName: provider.name,
            size: 22,
            contentScale: 0.66,
            clients: clients,
            pluginPackageName: pluginPackageName,
          ),
          const SizedBox(width: 8),
          Flexible(
            child: Text(
              label,
              maxLines: 1,
              overflow: TextOverflow.ellipsis,
              style: Theme.of(context).textTheme.labelMedium?.copyWith(
                color: colorScheme.onSurface,
                fontWeight: OperitFontWeight.bold,
              ),
            ),
          ),
        ],
      ),
    );
  }
}

class _CapsuleActionButton extends StatelessWidget {
  const _CapsuleActionButton({
    required this.label,
    required this.onTap,
    this.tooltip,
    this.icon,
    this.trailingIcon,
    this.loading = false,
    this.primary = false,
    this.destructive = false,
  });

  final String label;
  final VoidCallback? onTap;
  final String? tooltip;
  final IconData? icon;
  final IconData? trailingIcon;
  final bool loading;
  final bool primary;

  /// Marks an action that removes something, in the error color.
  final bool destructive;

  /// Draws a compact provider management action with its enabled state.
  @override
  Widget build(BuildContext context) {
    final colorScheme = Theme.of(context).colorScheme;
    final Color backgroundColor;
    final Color foregroundColor;
    final Color borderColor;
    if (onTap == null) {
      backgroundColor = colorScheme.surfaceContainerHighest.withValues(
        alpha: 0.2,
      );
      foregroundColor = colorScheme.onSurface.withValues(alpha: 0.38);
      borderColor = colorScheme.outlineVariant.withValues(alpha: 0.15);
    } else if (primary) {
      backgroundColor = colorScheme.primaryContainer.withValues(alpha: 0.7);
      foregroundColor = colorScheme.onPrimaryContainer;
      borderColor = colorScheme.primary.withValues(alpha: 0.25);
    } else if (destructive) {
      backgroundColor = colorScheme.error.withValues(alpha: 0.08);
      foregroundColor = colorScheme.error;
      borderColor = colorScheme.error.withValues(alpha: 0.35);
    } else {
      backgroundColor = colorScheme.surfaceContainerHighest.withValues(
        alpha: 0.45,
      );
      foregroundColor = colorScheme.onSurface;
      borderColor = colorScheme.outlineVariant.withValues(alpha: 0.35);
    }

    Widget button = Material(
      color: backgroundColor,
      shape: StadiumBorder(side: BorderSide(color: borderColor)),
      clipBehavior: Clip.antiAlias,
      child: InkWell(
        onTap: onTap,
        customBorder: const StadiumBorder(),
        child: Padding(
          padding: EdgeInsetsDirectional.fromSTEB(
            icon != null || loading ? 8 : 10,
            5,
            10,
            5,
          ),
          child: Row(
            mainAxisSize: MainAxisSize.min,
            children: <Widget>[
              if (loading) ...<Widget>[
                const SizedBox.square(
                  dimension: 14,
                  child: Center(child: M3LoadingIndicator(size: 13)),
                ),
                const SizedBox(width: 4),
              ] else if (icon != null) ...<Widget>[
                Icon(icon, size: 14, color: foregroundColor),
                const SizedBox(width: 4),
              ],
              Flexible(
                child: Text(
                  label,
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                  style: Theme.of(context).textTheme.labelMedium?.copyWith(
                    color: foregroundColor,
                    fontWeight: OperitFontWeight.bold,
                  ),
                ),
              ),
              if (trailingIcon != null) ...<Widget>[
                const SizedBox(width: 3),
                Icon(trailingIcon, size: 14, color: foregroundColor),
              ],
            ],
          ),
        ),
      ),
    );

    if (tooltip != null) {
      button = Tooltip(message: tooltip!, child: button);
    }
    return button;
  }
}

enum _ModelAddAction { fromList, manual, sync }

/// Reports whether the provider exposes a model inventory for discovery or sync.
bool _providerSupportsSync(core_proxy.ProviderProfile provider) {
  return provider.providerType != core_proxy.ApiProviderType.localModel &&
      provider.providerType != core_proxy.ApiProviderType.baidu &&
      provider.providerType != core_proxy.ApiProviderType.xunfei;
}

/// Reports whether the provider accepts user-entered model IDs.
bool _providerSupportsCustomModel(core_proxy.ProviderProfile provider) {
  return provider.providerType != core_proxy.ApiProviderType.localModel;
}

class _ProviderDetailScreen extends StatefulWidget {
  const _ProviderDetailScreen({
    required this.providerId,
    required this.initialData,
    required this.clients,
  });

  final String providerId;
  final ModelSettingsData initialData;
  final GeneratedCoreProxyClients clients;

  /// Opens a detail route whose operations use its own mounted state.
  static Future<void> open({
    required BuildContext context,
    required String providerId,
    required ModelSettingsData initialData,
    required GeneratedCoreProxyClients clients,
  }) {
    return showSatinModalDialog<void>(
      context: context,
      builder: (context) => _ProviderDetailScreen(
        providerId: providerId,
        initialData: initialData,
        clients: clients,
      ),
    );
  }

  /// Creates the state that owns the detail route's actions and snapshots.
  @override
  State<_ProviderDetailScreen> createState() => _ProviderDetailScreenState();
}

/// How far one model's connection test has got.
enum _ModelTestPhase { queued, testing, passed, failed, restricted }

/// The latest connection test of one model in the list.
class _ModelTestResult {
  const _ModelTestResult._(this.phase, {this.report, this.error, this.note});

  /// A test a batch has not reached yet.
  const _ModelTestResult.queued() : this._(_ModelTestPhase.queued);

  const _ModelTestResult.testing() : this._(_ModelTestPhase.testing);

  /// A test that ran; it passed when every check did.
  factory _ModelTestResult.finished(
    core_proxy.ModelConnectionTestReport report, {
    String? note,
  }) {
    final restricted =
        connectionTestHasRestrictions(report) &&
        !connectionTestHasFailures(report);
    return _ModelTestResult._(
      report.success
          ? _ModelTestPhase.passed
          : restricted
          ? _ModelTestPhase.restricted
          : _ModelTestPhase.failed,
      report: report,
      note: note,
    );
  }

  /// A test that could not run at all.
  factory _ModelTestResult.crashed(String error) {
    return _ModelTestResult._(
      connectionTestRestriction(error) == null
          ? _ModelTestPhase.failed
          : _ModelTestPhase.restricted,
      error: error,
    );
  }

  factory _ModelTestResult.saved(core_proxy.ModelConnectionTestResult result) {
    final report = result.report;
    if (report != null) {
      return _ModelTestResult.finished(report);
    }
    return _ModelTestResult.crashed(result.error!);
  }

  final _ModelTestPhase phase;
  final core_proxy.ModelConnectionTestReport? report;

  /// Whether the test has an outcome to show, rather than still being waited on or run.
  bool get isFinished =>
      phase == _ModelTestPhase.passed ||
      phase == _ModelTestPhase.failed ||
      phase == _ModelTestPhase.restricted;

  /// Why the test could not run, when it could not.
  final String? error;

  /// What the test changed on the model, such as the capabilities it switched.
  final String? note;
}

enum _ModelDeletion { preparing, deleting }

class _ProviderDetailScreenState extends State<_ProviderDetailScreen>
    with _ModelSettingsActions<_ProviderDetailScreen> {
  /// Uses the runtime clients retained by the detail route.
  @override
  GeneratedCoreProxyClients get clients => widget.clients;

  /// Reloads provider data after an operation on this detail route.
  @override
  Future<void> _reload() => _refresh();

  /// Edits the provider against the detail route's current snapshot.
  Future<void> _editOpenedProvider(core_proxy.ProviderProfile provider) =>
      _editProvider(provider, _data.providers);

  /// Maximum number of models tested concurrently in one batch.
  static const int _batchConcurrency = 32;

  late String _activeProviderId = widget.providerId;
  late ModelSettingsData _data = widget.initialData;
  String? _expandedModelId;

  /// The latest test of each model, keyed by [_modelTestKey].
  final Map<String, _ModelTestResult> _tests = <String, _ModelTestResult>{};

  /// Bumped when a model's result should show itself, keyed like [_tests].
  final Map<String, int> _reveals = <String, int>{};
  final Set<String> _checkedModelIds = <String>{};
  bool _selecting = false;
  bool _addingModels = false;
  bool _syncingModels = false;
  _ModelDeletion? _modelDeletion;
  bool _batchRunning = false;
  bool _batchStopping = false;
  int _batchDone = 0;
  int _batchTotal = 0;
  core_proxy.ProviderQuotaSnapshot? _quotaSnapshot;
  bool _quotaProbing = false;
  final GlobalKey<_DialogToastState> _toastKey = GlobalKey<_DialogToastState>();
  final GlobalKey<InputMenuPopupTransitionState> _modelAddMenuTransitionKey =
      GlobalKey<InputMenuPopupTransitionState>();
  OverlayEntry? _modelAddMenuEntry;
  Completer<_ModelAddAction?>? _modelAddMenuCompleter;
  int _modelAddMenuGeneration = 0;
  bool _modelAddMenuClosing = false;
  late final Future<void> _testsLoaded;

  @override
  void initState() {
    super.initState();
    _testsLoaded = _restoreTests();
    unawaited(_loadQuotaSnapshot());
  }

  @override
  void dispose() {
    _modelAddMenuGeneration++;
    final entry = _modelAddMenuEntry;
    _modelAddMenuEntry = null;
    if (entry != null) {
      entry.remove();
      entry.dispose();
    }
    final completer = _modelAddMenuCompleter;
    _modelAddMenuCompleter = null;
    if (completer != null && !completer.isCompleted) {
      completer.complete(null);
    }
    super.dispose();
  }

  Future<void> _loadQuotaSnapshot() async {
    try {
      final state = await widget.clients.servicesProviderQuotaService
          .getQuotaCenterState();
      if (!mounted) {
        return;
      }
      final snap = state.snapshots
          .where((s) => s.providerId == _activeProviderId)
          .firstOrNull;
      setState(() {
        _quotaSnapshot = snap;
      });
    } on CoreLinkError {
      // Optional balance readout.
    }
  }

  Future<void> _refreshDetailQuota() async {
    if (_quotaProbing) {
      return;
    }
    setState(() => _quotaProbing = true);
    try {
      final snap = await widget.clients.servicesProviderQuotaService
          .refreshProviderQuota(
            providerId: _activeProviderId,
            targetNodeId: null,
          );
      if (!mounted) {
        return;
      }
      setState(() {
        _quotaSnapshot = snap;
      });
    } catch (error) {
      if (mounted) {
        _notify(_errorMessage(error), error: true);
      }
    } finally {
      if (mounted) {
        setState(() => _quotaProbing = false);
      }
    }
  }

  Future<Map<String, _ModelTestResult>> _loadSavedTests() async {
    final results = await widget.clients.preferencesModelConfigManager
        .getModelConnectionTestResults(providerId: _activeProviderId);
    return <String, _ModelTestResult>{
      for (final result in results)
        _modelTestKey(result.providerId, result.modelId):
            _ModelTestResult.saved(result),
    };
  }

  Future<void> _restoreTests() async {
    try {
      final tests = await _loadSavedTests();
      if (!mounted) {
        return;
      }
      setState(() {
        _tests.addAll(tests);
      });
    } catch (error) {
      if (mounted) {
        _notify(_errorMessage(error), error: true);
      }
    }
  }

  void _toggleModelSettings(String modelId) {
    setState(() {
      _expandedModelId = _expandedModelId == modelId ? null : modelId;
    });
  }

  core_proxy.ProviderProfile? get _provider {
    for (final provider in _data.providers) {
      if (provider.id == _activeProviderId) {
        return provider;
      }
    }
    return null;
  }

  Future<void> _refresh() async {
    try {
      await _testsLoaded;
      final data = await load();
      if (!mounted) {
        return;
      }
      core_proxy.ProviderProfile? provider;
      for (final candidate in data.providers) {
        if (candidate.id == _activeProviderId) {
          provider = candidate;
        }
      }
      if (provider == null) {
        Navigator.of(context).pop();
        return;
      }
      final modelIds = provider.models.map((model) => model.id).toSet();
      final testKeys = modelIds
          .map((modelId) => _modelTestKey(_activeProviderId, modelId))
          .toSet();
      final savedTests = await _loadSavedTests();
      if (!mounted) {
        return;
      }
      setState(() {
        _data = data;
        // Checks and results of models deleted meanwhile go with them.
        _checkedModelIds.retainWhere(modelIds.contains);
        _tests.removeWhere(
          (key, result) =>
              !testKeys.contains(key) ||
              (result.isFinished && !savedTests.containsKey(key)),
        );
        for (final entry in savedTests.entries) {
          _tests.putIfAbsent(entry.key, () => entry.value);
        }
      });
      unawaited(_loadQuotaSnapshot());
    } catch (error) {
      if (mounted) {
        _notify(_errorMessage(error), error: true);
      }
    }
  }

  Future<void> _addDuplicateProvider(core_proxy.ProviderProfile source) async {
    try {
      final catalogEntries = await widget.clients.application
          .getProviderCatalogEntries();
      if (!mounted) {
        return;
      }
      final result = await _ProviderEditorDialog.show(
        context: context,
        catalogEntries: catalogEntries,
        occupiedProviderNames: _occupiedProviderNames(_data.providers, null),
        configuredProviderTypeIds: _data.providers
            .map((p) => p.providerTypeId)
            .toSet(),
        clients: widget.clients,
        initialProviderTypeId: source.providerTypeId,
      );
      if (!mounted || result is! _ProviderEditSaveResult) {
        return;
      }
      final created = await widget.clients.application.createProviderProfile(
        provider: core_proxy.ProviderProfile(
          id: '',
          name: result.name,
          providerTypeId: result.providerTypeId,
          anthropicPromptCachePolicy: result.cachePolicy,
          providerType: _apiProviderTypeForId(result.providerTypeId),
          authMethodId: result.authMethodId,
          endpoint: result.endpoint,
          apiKey: result.apiKey,
          useMultipleApiKeys: result.useMultipleApiKeys,
          apiKeyPool: result.apiKeyPool,
          currentKeyIndex: 0,
          keyRotationMode: 'STICKY_FAILOVER',
          customHeaders: result.customHeaders,
          httpOptions: result.httpOptions,
          requestLimitPerMinute: result.requestLimitPerMinute,
          maxConcurrentRequests: result.maxConcurrentRequests,
          priceRate: result.priceRate,
          rateWindows: result.rateWindows,
          models: const <core_proxy.ModelProfile>[],
        ),
      );
      await _persistProviderProbeConfig(created.id, result);
      await _authorizeProviderAfterSave(created.id, result);
      if (!mounted) {
        return;
      }
      setState(() {
        _activeProviderId = created.id;
        _expandedModelId = null;
        _checkedModelIds.clear();
        _tests.clear();
      });
      await _refresh();
    } on CoreLinkError catch (error) {
      if (mounted) {
        _notify(_errorMessage(error), error: true);
      }
    }
  }

  /// Shows a short message over the bottom of the list.
  void _notify(String message, {bool error = false}) {
    _toastKey.currentState?.show(message, error: error);
  }

  void _notifySaveFailure(Object error) {
    if (!mounted) {
      return;
    }
    final l10n = context.l10n;
    _notify(l10n.settingsModelSaveFailed(_errorMessage(error)), error: true);
  }

  /// Keeps model list actions disabled until the current operation is reflected in the list.
  bool get _modelActionsBusy => _providerActionsBusy || _batchRunning;

  /// Keeps provider edits out of pending model list mutations.
  bool get _providerActionsBusy =>
      _addingModels || _syncingModels || _modelDeletion != null;

  /// Adds selected or manually entered models and refreshes the provider's list.
  Future<void> _addModels(
    core_proxy.ProviderProfile provider, {
    required bool manual,
  }) async {
    if (_modelActionsBusy) {
      return;
    }
    setState(() => _addingModels = true);
    try {
      if (manual) {
        await _createCustomProviderModel(provider);
      } else {
        await _addProviderModel(provider);
      }
      if (mounted) {
        await _refresh();
      }
    } finally {
      if (mounted) {
        setState(() => _addingModels = false);
      }
    }
  }

  /// Syncs the full inventory and reports model and binding changes.
  Future<void> _syncModels(core_proxy.ProviderProfile provider) async {
    if (_modelActionsBusy) {
      return;
    }
    setState(() {
      _syncingModels = true;
    });
    core_proxy.ProviderModelSyncResult? result;
    try {
      result = await _syncProviderModels(provider);
      if (mounted) {
        await _refresh();
      }
    } finally {
      if (mounted) {
        setState(() {
          _syncingModels = false;
        });
      }
    }
    if (!mounted || result == null) {
      return;
    }
    final updated = _provider;
    if (updated != null &&
        _expandedModelId != null &&
        !updated.models.any((model) => model.id == _expandedModelId)) {
      setState(() {
        _expandedModelId = null;
      });
    }
    _notifySyncResult(result);
  }

  void _notifySyncResult(core_proxy.ProviderModelSyncResult result) {
    final l10n = context.l10n;
    for (final adjustment in result.bindingAdjustments) {
      if (adjustment.newModelId == null) {
        _notify(
          l10n.settingsModelSyncMissingBinding(result.removedCount),
          error: true,
        );
        return;
      }
    }
    core_proxy.ModelBindingAdjustment? switched;
    for (final adjustment in result.bindingAdjustments) {
      if (adjustment.newModelId != null) {
        switched = adjustment;
        if (adjustment.functionType == core_proxy.FunctionType.chat) {
          break;
        }
      }
    }
    if (switched != null) {
      _notify(
        l10n.settingsModelSyncSwitchedBinding(
          result.addedCount,
          result.removedCount,
          switched.newModelId!,
        ),
      );
      return;
    }
    if (result.addedCount == 0 && result.removedCount == 0) {
      _notify(l10n.settingsModelSyncUpToDate(result.totalCount));
      return;
    }
    _notify(
      l10n.settingsModelSyncSummary(
        result.addedCount,
        result.removedCount,
        result.keptCustomCount,
      ),
    );
  }

  /// Enters selection mode when the model list is idle.
  void _startSelecting([String? modelId]) {
    if (_modelActionsBusy) {
      return;
    }
    setState(() {
      _selecting = true;
      _expandedModelId = null;
      _checkedModelIds.clear();
      if (modelId != null) {
        _checkedModelIds.add(modelId);
      }
    });
  }

  void _stopSelecting() {
    setState(() {
      _selecting = false;
      _checkedModelIds.clear();
    });
  }

  /// Toggles a model while the selection is editable.
  void _toggleChecked(String modelId) {
    if (_modelDeletion != null) {
      return;
    }
    setState(() {
      if (!_checkedModelIds.remove(modelId)) {
        _checkedModelIds.add(modelId);
      }
    });
  }

  void _toggleCheckAll(core_proxy.ProviderProfile provider) {
    setState(() {
      if (_checkedModelIds.length == provider.models.length) {
        _checkedModelIds.clear();
      } else {
        _checkedModelIds.addAll(provider.models.map((model) => model.id));
      }
    });
  }

  List<core_proxy.ModelProfile> _checkedModels(
    core_proxy.ProviderProfile provider,
  ) {
    return provider.models
        .where((model) => _checkedModelIds.contains(model.id))
        .toList(growable: false);
  }

  /// Tests one model with the capabilities its settings show. When chat works, the
  /// capabilities switch to what the checks found. Returns the capabilities the model is
  /// left with, `null` when the test did not get that far.
  Future<core_proxy.ModelCapabilities?> _testFromSettings(
    core_proxy.ProviderProfile provider,
    core_proxy.ModelProfile model,
    core_proxy.ModelCapabilities capabilities,
  ) async {
    await _testsLoaded;
    if (!mounted) {
      return null;
    }
    final key = _modelTestKey(provider.id, model.id);
    final current = _tests[key];
    if (current != null && !current.isFinished) {
      // A test of this model is already running, or a batch has it queued.
      return null;
    }
    final appliedNote = context.l10n.settingsModelCapabilitiesApplied;
    final manager = widget.clients.preferencesModelConfigManager;
    setState(() {
      _tests[key] = const _ModelTestResult.testing();
    });
    core_proxy.ModelCapabilities? found;
    _ModelTestResult result;
    try {
      await manager.updateCapabilitiesForModel(
        providerId: provider.id,
        modelId: model.id,
        capabilities: capabilities,
      );
      final report = await widget.clients.application.testModelConnection(
        providerId: provider.id,
        modelId: model.id,
      );
      if (connectionTestSucceeded(
        report,
        core_proxy.ModelConnectionTestType.chat,
      )) {
        final tested = capabilitiesFromConnectionTest(report, capabilities);
        await manager.updateCapabilitiesForModel(
          providerId: provider.id,
          modelId: model.id,
          capabilities: tested,
        );
        found = tested;
      }
      result = _ModelTestResult.finished(
        report,
        note: found == null || _sameCapabilities(found, capabilities)
            ? null
            : appliedNote,
      );
    } catch (error) {
      result = _ModelTestResult.crashed(_errorMessage(error));
      if (mounted) {
        _notify(_errorMessage(error), error: true);
      }
    }
    if (!mounted) {
      return found;
    }
    setState(() {
      _tests[key] = result;
      _reveals[key] = (_reveals[key] ?? 0) + 1;
    });
    await _refresh();
    return found;
  }

  /// Runs one model's connection test as its settings stand.
  Future<_ModelTestResult> _testOnce(
    core_proxy.ProviderProfile provider,
    core_proxy.ModelProfile model,
  ) async {
    try {
      final report = await widget.clients.application.testModelConnection(
        providerId: provider.id,
        modelId: model.id,
      );
      return _ModelTestResult.finished(report);
    } catch (error) {
      if (mounted) {
        _notify(_errorMessage(error), error: true);
      }
      return _ModelTestResult.crashed(_errorMessage(error));
    }
  }

  /// Tests [models] a few at a time and shows each result on its model as it comes in.
  /// The models' settings are left as they are.
  Future<void> _testModels(
    core_proxy.ProviderProfile provider,
    List<core_proxy.ModelProfile> models,
  ) async {
    await _testsLoaded;
    if (!mounted || _batchRunning || models.isEmpty) {
      return;
    }
    final l10n = context.l10n;
    setState(() {
      _batchRunning = true;
      _batchStopping = false;
      _batchDone = 0;
      _batchTotal = models.length;
      for (final model in models) {
        _tests[_modelTestKey(provider.id, model.id)] =
            const _ModelTestResult.queued();
      }
    });
    var next = 0;
    var passed = 0;
    var failed = 0;
    var restricted = 0;
    Future<void> worker() async {
      while (next < models.length && !_batchStopping && mounted) {
        final model = models[next];
        next += 1;
        // Only the models being run spin; those still waiting show a quiet ring.
        setState(() {
          _tests[_modelTestKey(provider.id, model.id)] =
              const _ModelTestResult.testing();
        });
        final result = await _testOnce(provider, model);
        if (!mounted) {
          return;
        }
        if (result.phase == _ModelTestPhase.passed) {
          passed += 1;
        } else if (result.phase == _ModelTestPhase.restricted) {
          restricted += 1;
        } else {
          failed += 1;
        }
        setState(() {
          _tests[_modelTestKey(provider.id, model.id)] = result;
          _batchDone += 1;
        });
      }
    }

    final workers = models.length < _batchConcurrency
        ? models.length
        : _batchConcurrency;
    await Future.wait(<Future<void>>[
      for (var index = 0; index < workers; index++) worker(),
    ]);
    if (!mounted) {
      return;
    }
    setState(() {
      // Discard queued markers; refresh restores their last completed checks.
      for (final model in models.skip(next)) {
        _tests.remove(_modelTestKey(provider.id, model.id));
      }
      _batchRunning = false;
      _batchStopping = false;
    });
    await _refresh();
    if (!mounted) {
      return;
    }
    if (passed + failed + restricted == 0) {
      return;
    }
    _notify(
      restricted > 0
          ? l10n.settingsModelTestSummaryWithRestricted(
              passed,
              failed,
              restricted,
            )
          : failed == 0
          ? l10n.settingsModelTestAllPassed(passed)
          : l10n.settingsModelTestSummary(passed, failed),
      error: failed > 0,
    );
  }

  void _stopTests() {
    setState(() {
      _batchStopping = true;
    });
  }

  void _testChecked(core_proxy.ProviderProfile provider) {
    final models = _checkedModels(provider);
    _stopSelecting();
    unawaited(_testModels(provider, models));
  }

  /// Deletes an individual model or confirms and deletes the checked models in one request.
  Future<void> _deleteModels(
    core_proxy.ProviderProfile provider, {
    String? modelId,
  }) async {
    final selected = modelId == null ? _checkedModelIds.toSet() : {modelId};
    if (selected.isEmpty || _providerActionsBusy) {
      return;
    }
    final l10n = context.l10n;
    setState(() {
      _modelDeletion = _ModelDeletion.preparing;
      _expandedModelId = null;
    });
    try {
      final bindings = await clients.preferencesFunctionalConfigManager
          .functionModelBindingFlow()
          .first;
      if (!mounted) {
        return;
      }
      final bound = bindings.entries.where(
        (entry) =>
            entry.value.providerId == provider.id &&
            selected.contains(entry.value.modelId),
      );
      final kept = bound.map((entry) => entry.value.modelId).toSet();
      final deletable = selected.difference(kept).toList();
      if (deletable.isEmpty) {
        await _showDeleteBlocked(
          context,
          bound.map((entry) => entry.key),
          modelId == null
              ? l10n.settingsModelDeleteModelsBlocked
              : l10n.settingsModelDeleteBlocked,
        );
        return;
      }
      if (modelId == null &&
          await _confirmDeleteModels(context, deletable.length, kept) != true) {
        return;
      }
      if (!mounted) {
        return;
      }
      setState(() => _modelDeletion = _ModelDeletion.deleting);
      final deleted = await clients.preferencesModelConfigManager.deleteModels(
        providerId: provider.id,
        modelIds: deletable,
      );
      await _refresh();
      if (mounted && modelId == null) {
        _stopSelecting();
        _notify(l10n.settingsModelDeletedCount(deleted));
      }
    } catch (error) {
      await _refresh();
      _notifySaveFailure(error);
    } finally {
      if (mounted) {
        setState(() => _modelDeletion = null);
      }
    }
  }

  /// Opens the Add Model menu with the chat model selector's container morph.
  Future<_ModelAddAction?> _showModelAddMenuPopup(
    BuildContext buttonContext,
    List<SidebarMenuAction<_ModelAddAction>> actions,
  ) {
    if (_modelAddMenuEntry != null) {
      return _modelAddMenuCompleter?.future ?? Future.value(null);
    }
    final targetObject = buttonContext.findRenderObject();
    if (targetObject is! RenderBox || !targetObject.hasSize) {
      return Future.value(null);
    }
    final overlay = Overlay.of(buttonContext);
    final overlaySize = overlaySizeOf(buttonContext);
    final targetRect = overlayTargetRectOf(buttonContext, targetObject);
    final mediaQuery = MediaQuery.of(buttonContext);
    final direction = Directionality.of(buttonContext);
    final desiredHeight =
        8.0 +
        actions.length * 32.0 +
        actions.where((action) => action.dividerBefore).length * 8.0;
    final aboveSpace = targetRect.top - mediaQuery.padding.top - 8;
    final belowSpace =
        overlaySize.height - mediaQuery.padding.bottom - targetRect.bottom - 8;
    final opensBelow = belowSpace >= desiredHeight || belowSpace >= aboveSpace;
    final availableHeight = (opensBelow ? belowSpace : aboveSpace)
        .clamp(80.0, double.infinity)
        .toDouble();
    final popupHeight = desiredHeight < availableHeight
        ? desiredHeight
        : availableHeight;
    final popupWidth =
        (overlaySize.width -
                mediaQuery.padding.left -
                mediaQuery.padding.right -
                24)
            .clamp(138.0, 210.0)
            .toDouble();
    final horizontalStart = 12.0 + mediaQuery.padding.left;
    final horizontalEnd = 12.0 + mediaQuery.padding.right;
    final desiredLeft = direction == TextDirection.ltr
        ? targetRect.left
        : targetRect.right - popupWidth;
    final maxLeft = overlaySize.width - horizontalEnd - popupWidth;
    final left = maxLeft < horizontalStart
        ? horizontalStart
        : desiredLeft.clamp(horizontalStart, maxLeft).toDouble();
    final top = opensBelow
        ? targetRect.bottom + 4
        : targetRect.top - popupHeight - 4;
    final alignment = AlignmentDirectional(
      direction == TextDirection.ltr ? -1 : 1,
      opensBelow ? -1 : 1,
    ).resolve(direction);
    _modelAddMenuGeneration++;
    final completer = Completer<_ModelAddAction?>();
    _modelAddMenuCompleter = completer;

    Widget buildMenu(BuildContext context, Animation<double> animation) {
      final colorScheme = Theme.of(context).colorScheme;
      return ThemeComposerPopupSurface(
        transitionAnimation: animation,
        child: Padding(
          padding: const EdgeInsets.all(4),
          child: Column(
            mainAxisSize: MainAxisSize.min,
            children: <Widget>[
              for (final action in actions) ...<Widget>[
                if (action.dividerBefore)
                  Divider(
                    height: 8,
                    thickness: 0.8,
                    color: colorScheme.outlineVariant.withValues(alpha: 0.55),
                  ),
                SizedBox(
                  height: 32,
                  child: Material(
                    color: Colors.transparent,
                    child: InkWell(
                      autofocus: action == actions.first,
                      borderRadius: BorderRadius.circular(7),
                      onTap: action.enabled
                          ? () => unawaited(_closeModelAddMenu(action.value))
                          : null,
                      child: Tooltip(
                        message: action.tooltip ?? '',
                        child: Padding(
                          padding: const EdgeInsets.symmetric(horizontal: 10),
                          child: Row(
                            children: <Widget>[
                              Icon(
                                action.icon,
                                size: 14.5,
                                color: !action.enabled
                                    ? colorScheme.onSurface.withValues(
                                        alpha: 0.38,
                                      )
                                    : action.danger
                                    ? colorScheme.error.withValues(alpha: 0.90)
                                    : colorScheme.onSurfaceVariant.withValues(
                                        alpha: 0.85,
                                      ),
                              ),
                              const SizedBox(width: 9),
                              Expanded(
                                child: Text(
                                  action.label,
                                  maxLines: 1,
                                  overflow: TextOverflow.ellipsis,
                                  style: Theme.of(context).textTheme.labelMedium
                                      ?.copyWith(
                                        color: !action.enabled
                                            ? colorScheme.onSurface.withValues(
                                                alpha: 0.38,
                                              )
                                            : action.danger
                                            ? colorScheme.error.withValues(
                                                alpha: 0.90,
                                              )
                                            : colorScheme.onSurface.withValues(
                                                alpha: 0.92,
                                              ),
                                        fontWeight: OperitFontWeight.medium,
                                      ),
                                ),
                              ),
                            ],
                          ),
                        ),
                      ),
                    ),
                  ),
                ),
              ],
            ],
          ),
        ),
      );
    }

    late final OverlayEntry entry;
    entry = OverlayEntry(
      builder: (context) => OperitModalOverlay(
        onDismiss: () => unawaited(_closeModelAddMenu()),
        children: <Widget>[
          Positioned(
            left: left,
            top: top,
            width: popupWidth,
            child: IgnorePointer(
              ignoring: _modelAddMenuClosing,
              child: InputMenuPopupTransition(
                key: _modelAddMenuTransitionKey,
                alignment: alignment,
                targetRect: targetRect,
                popupLeft: left,
                popupWidth: popupWidth,
                opensBelowAnchor: opensBelow,
                builder: (context, animation) => ConstrainedBox(
                  constraints: BoxConstraints(maxHeight: popupHeight),
                  child: buildMenu(context, animation),
                ),
              ),
            ),
          ),
        ],
      ),
    );
    _modelAddMenuEntry = entry;
    _modelAddMenuClosing = false;
    overlay.insert(entry);
    return completer.future;
  }

  /// Reverses the popup morph before returning the selected menu action.
  Future<void> _closeModelAddMenu([_ModelAddAction? action]) async {
    final entry = _modelAddMenuEntry;
    final completer = _modelAddMenuCompleter;
    if (entry == null || completer == null || _modelAddMenuClosing) return;
    final generation = _modelAddMenuGeneration;
    _modelAddMenuClosing = true;
    entry.markNeedsBuild();
    try {
      await _modelAddMenuTransitionKey.currentState?.dismiss();
    } finally {
      if (generation == _modelAddMenuGeneration) {
        _modelAddMenuEntry = null;
        _modelAddMenuCompleter = null;
        _modelAddMenuClosing = false;
        entry.remove();
        entry.dispose();
        if (!completer.isCompleted) completer.complete(action);
      }
    }
  }

  /// Opens the same compact popup used by the sidebar's new conversation action.
  Future<void> _showModelAddMenu(
    BuildContext buttonContext,
    core_proxy.ProviderProfile provider,
  ) async {
    final l10n = buttonContext.l10n;
    final action = await _showModelAddMenuPopup(
      buttonContext,
      <SidebarMenuAction<_ModelAddAction>>[
        SidebarMenuAction(
          value: _ModelAddAction.fromList,
          icon: Icons.playlist_add_rounded,
          label: l10n.settingsModelAddFromList,
        ),
        if (_providerSupportsCustomModel(provider))
          SidebarMenuAction(
            value: _ModelAddAction.manual,
            icon: Icons.edit_outlined,
            label: l10n.settingsModelAddManual,
          ),
        SidebarMenuAction(
          value: _ModelAddAction.sync,
          icon: Icons.sync_rounded,
          label: l10n.settingsModelSyncModels,
          tooltip: l10n.settingsModelSyncModelsTooltip,
          dividerBefore: true,
        ),
      ],
    );
    if (!mounted) {
      return;
    }
    switch (action) {
      case _ModelAddAction.fromList:
        await _addModels(provider, manual: false);
      case _ModelAddAction.manual:
        await _addModels(provider, manual: true);
      case _ModelAddAction.sync:
        await _syncModels(provider);
      case null:
        break;
    }
  }

  /// Builds the provider details and the actions that populate its model list.
  @override
  Widget build(BuildContext context) {
    final l10n = context.l10n;
    final colorScheme = Theme.of(context).colorScheme;
    final provider = _provider;
    if (provider == null) {
      return const SatinModalShell(
        width: 420,
        height: 220,
        animateDimensions: false,
        child: Center(child: M3LoadingIndicator(size: 32)),
      );
    }
    final viewport = MediaQuery.sizeOf(context);
    final dialogWidth = (viewport.width - 40).clamp(320.0, 760.0).toDouble();
    final dialogHeight = (viewport.height - 48).clamp(320.0, 700.0).toDouble();
    final supportsInventory = _providerSupportsSync(provider);
    final supportsManual = _providerSupportsCustomModel(provider);
    final Widget? addAction;
    if (supportsInventory) {
      addAction = Builder(
        builder: (buttonContext) => _CapsuleActionButton(
          label: _syncingModels
              ? l10n.settingsModelSyncingModels
              : l10n.settingsModelAddModel,
          primary: true,
          loading: _syncingModels,
          icon: Icons.add_rounded,
          trailingIcon: _syncingModels ? null : Icons.expand_more_rounded,
          onTap: _modelActionsBusy
              ? null
              : () => _showModelAddMenu(buttonContext, provider),
        ),
      );
    } else if (supportsManual) {
      addAction = _CapsuleActionButton(
        label: l10n.settingsModelAddModel,
        icon: Icons.add_rounded,
        primary: true,
        onTap: _modelActionsBusy
            ? null
            : () => _addModels(provider, manual: true),
      );
    } else {
      addAction = null;
    }
    return SatinModalShell(
      width: dialogWidth,
      height: dialogHeight,
      animateDimensions: false,
      child: Stack(
        children: <Widget>[
          Column(
            children: <Widget>[
              Padding(
                padding: const EdgeInsets.fromLTRB(16, 11, 14, 10),
                child: Row(
                  children: <Widget>[
                    Expanded(
                      child: Align(
                        alignment: Alignment.centerLeft,
                        child: Row(
                          mainAxisSize: MainAxisSize.min,
                          children: <Widget>[
                            Flexible(
                              child: _ProviderHeaderCapsule(
                                provider: provider,
                                modelCountLabel: l10n
                                    .settingsModelProviderModelCount(
                                      provider.models.length,
                                    ),
                                clients: widget.clients,
                                pluginPackageName: ProviderLogo.pluginPackageOf(
                                  provider.providerTypeId,
                                ),
                              ),
                            ),
                            if (_quotaSnapshot != null &&
                                _quotaSnapshot!.status ==
                                    core_proxy.QuotaProbeStatus.ok) ...<Widget>[
                              const SizedBox(width: 6),
                              ProviderBalancePill(
                                snapshot: _quotaSnapshot,
                                probing: _quotaProbing,
                                onTap: _refreshDetailQuota,
                              ),
                            ],
                          ],
                        ),
                      ),
                    ),
                    const SizedBox(width: 8),
                    _CapsuleActionButton(
                      label: l10n.edit,
                      tooltip: l10n.settingsModelEditProvider,
                      onTap: _providerActionsBusy
                          ? null
                          : () => _editOpenedProvider(provider),
                    ),
                    const SizedBox(width: 8),
                    _CapsuleActionButton(
                      label: l10n.delete,
                      tooltip: l10n.settingsModelDeleteProviderConfirmAction,
                      onTap: _providerActionsBusy
                          ? null
                          : () => _deleteProvider(provider),
                    ),
                    const SizedBox(width: 8),
                    SatinModalIconButton(
                      icon: Icons.close_rounded,
                      tooltip: MaterialLocalizations.of(
                        context,
                      ).closeButtonTooltip,
                      onPressed: () => Navigator.of(context).pop(),
                    ),
                  ],
                ),
              ),
              Container(
                height: 0.85,
                color: colorScheme.outlineVariant.withValues(alpha: 0.24),
              ),
              if (supportsInventory ||
                  supportsManual ||
                  provider.models.isNotEmpty)
                _ModelListToolbar(
                  addAction: addAction,
                  actionsEnabled: !_modelActionsBusy,
                  deleting: _modelDeletion == _ModelDeletion.deleting,
                  selecting: _selecting,
                  checkedCount: _checkedModelIds.length,
                  modelCount: provider.models.length,
                  batchRunning: _batchRunning,
                  batchStopping: _batchStopping,
                  batchDone: _batchDone,
                  batchTotal: _batchTotal,
                  onTestAll: () =>
                      unawaited(_testModels(provider, provider.models)),
                  onStopTests: _stopTests,
                  onStartSelecting: _startSelecting,
                  onToggleCheckAll: () => _toggleCheckAll(provider),
                  onTestChecked: () => _testChecked(provider),
                  onDeleteChecked: () => unawaited(_deleteModels(provider)),
                  onStopSelecting: _stopSelecting,
                ),
              Expanded(
                child: ListView(
                  padding: const EdgeInsets.fromLTRB(16, 4, 16, 20),
                  children: <Widget>[
                    if (provider.models.isEmpty)
                      Padding(
                        padding: const EdgeInsets.symmetric(vertical: 28),
                        child: Text(
                          l10n.settingsModelNoModels,
                          textAlign: TextAlign.center,
                          style: TextStyle(color: colorScheme.onSurfaceVariant),
                        ),
                      )
                    else
                      _ProviderModelList(
                        provider: provider,
                        summaries: _data.summaries,
                        chatBinding: _data.chatBinding,
                        onSelectModel: _selectChatModel,
                        expandedModelId: _expandedModelId,
                        onToggleSettings: _toggleModelSettings,
                        clients: widget.clients,
                        tests: _tests,
                        reveals: _reveals,
                        selecting: _selecting,
                        checkedModelIds: _checkedModelIds,
                        onToggleChecked: _toggleChecked,
                        onStartSelecting: _startSelecting,
                        onDeleteModel: (p, m) =>
                            _deleteModels(p, modelId: m.id),
                        onTestModel: _testFromSettings,
                        onModelSettingsSaved: _refresh,
                        onModelSettingsFailed: _notifySaveFailure,
                      ),
                  ],
                ),
              ),
              Container(
                height: 0.85,
                color: colorScheme.outlineVariant.withValues(alpha: 0.24),
              ),
              Padding(
                padding: const EdgeInsets.fromLTRB(16, 9, 16, 11),
                child: Row(
                  children: <Widget>[
                    Expanded(
                      child: Align(
                        alignment: AlignmentDirectional.centerStart,
                        child: SatinModalActionButton(
                          label: l10n.settingsModelAddDuplicateProvider(
                            provider.name,
                          ),
                          icon: Icons.add_circle_outline_rounded,
                          onPressed: _modelActionsBusy
                              ? null
                              : () =>
                                    unawaited(_addDuplicateProvider(provider)),
                        ),
                      ),
                    ),
                    const SizedBox(width: 8),
                    SatinModalActionButton(
                      label: l10n.close,
                      onPressed: () => Navigator.of(context).pop(),
                    ),
                  ],
                ),
              ),
            ],
          ),
          Positioned(
            left: 16,
            right: 16,
            bottom: 16,
            child: _DialogToast(key: _toastKey),
          ),
        ],
      ),
    );
  }
}

/// Whether two capability sets switch the same things on.
bool _sameCapabilities(
  core_proxy.ModelCapabilities left,
  core_proxy.ModelCapabilities right,
) {
  return left.toolCall == right.toolCall &&
      left.directImage == right.directImage &&
      left.directAudio == right.directAudio &&
      left.directVideo == right.directVideo;
}

/// The message of a Core error, or the error as written.
String _errorMessage(Object error) {
  return error is CoreLinkError ? error.message : '$error';
}

/// The green that marks a passed check, legible on the panel's surfaces.
Color _testPassedColor(bool isDark) {
  return isDark ? const Color(0xFF5CC98A) : const Color(0xFF1E8F52);
}

/// Marks a check blocked by credit or upstream limits, separately from failure.
Color _testRestrictedColor(bool isDark) {
  return isDark ? const Color(0xFFE9BB62) : const Color(0xFF986600);
}

/// Displays the model actions, selection controls, or connection test progress.
class _ModelListToolbar extends StatelessWidget {
  const _ModelListToolbar({
    required this.addAction,
    required this.actionsEnabled,
    required this.deleting,
    required this.selecting,
    required this.checkedCount,
    required this.modelCount,
    required this.batchRunning,
    required this.batchStopping,
    required this.batchDone,
    required this.batchTotal,
    required this.onTestAll,
    required this.onStopTests,
    required this.onStartSelecting,
    required this.onToggleCheckAll,
    required this.onTestChecked,
    required this.onDeleteChecked,
    required this.onStopSelecting,
  });

  final Widget? addAction;
  final bool actionsEnabled;
  final bool deleting;
  final bool selecting;
  final int checkedCount;
  final int modelCount;
  final bool batchRunning;
  final bool batchStopping;
  final int batchDone;
  final int batchTotal;
  final VoidCallback onTestAll;
  final VoidCallback onStopTests;
  final VoidCallback onStartSelecting;
  final VoidCallback onToggleCheckAll;
  final VoidCallback onTestChecked;
  final VoidCallback onDeleteChecked;
  final VoidCallback onStopSelecting;

  /// Builds the controls for the current toolbar mode.
  @override
  Widget build(BuildContext context) {
    final l10n = context.l10n;
    final theme = Theme.of(context);
    final colorScheme = theme.colorScheme;
    final labelStyle = theme.textTheme.labelLarge?.copyWith(
      fontWeight: OperitFontWeight.bold,
      fontSize: 12.5,
      color: colorScheme.onSurfaceVariant,
    );
    final Widget content;
    if (selecting) {
      final anyChecked = checkedCount > 0;
      content = Row(
        key: const ValueKey<String>('selecting'),
        children: <Widget>[
          _ModernCheckbox(
            checked: checkedCount == modelCount,
            partial: anyChecked && checkedCount < modelCount,
            onTap: actionsEnabled ? onToggleCheckAll : null,
          ),
          const SizedBox(width: 10),
          Expanded(
            child: Text(
              anyChecked
                  ? l10n.settingsModelCheckedCount(checkedCount)
                  : l10n.settingsModelCheckAll,
              maxLines: 1,
              overflow: TextOverflow.ellipsis,
              style: labelStyle?.copyWith(color: colorScheme.onSurface),
            ),
          ),
          Flexible(
            child: _CapsuleActionButton(
              label: l10n.settingsModelTestModel,
              icon: Icons.speed_rounded,
              onTap: anyChecked && actionsEnabled ? onTestChecked : null,
            ),
          ),
          const SizedBox(width: 6),
          Flexible(
            child: _CapsuleActionButton(
              label: l10n.delete,
              icon: Icons.delete_outline_rounded,
              destructive: true,
              loading: deleting,
              onTap: anyChecked && actionsEnabled ? onDeleteChecked : null,
            ),
          ),
          const SizedBox(width: 6),
          Flexible(
            child: _CapsuleActionButton(
              label: l10n.cancel,
              onTap: actionsEnabled ? onStopSelecting : null,
            ),
          ),
        ],
      );
    } else if (batchRunning) {
      content = Row(
        key: const ValueKey<String>('testing'),
        children: <Widget>[
          const SizedBox.square(
            dimension: 14,
            child: Center(child: M3LoadingIndicator(size: 14)),
          ),
          const SizedBox(width: 8),
          Expanded(
            child: Text(
              l10n.settingsModelTestProgress(batchDone, batchTotal),
              maxLines: 1,
              overflow: TextOverflow.ellipsis,
              style: labelStyle,
            ),
          ),
          const SizedBox(width: 6),
          _CapsuleActionButton(
            label: l10n.stop,
            icon: Icons.stop_rounded,
            onTap: batchStopping ? null : onStopTests,
          ),
        ],
      );
    } else {
      content = SizedBox(
        key: const ValueKey<String>('browsing'),
        width: double.infinity,
        child: Wrap(
          alignment: addAction == null
              ? WrapAlignment.end
              : WrapAlignment.spaceBetween,
          spacing: 8,
          runSpacing: 6,
          children: <Widget>[
            if (addAction case final action?) action,
            if (modelCount > 0)
              Wrap(
                spacing: 6,
                runSpacing: 6,
                children: <Widget>[
                  _CapsuleActionButton(
                    label: l10n.settingsModelTestAll,
                    icon: Icons.speed_rounded,
                    onTap: actionsEnabled ? onTestAll : null,
                  ),
                  _CapsuleActionButton(
                    label: l10n.settingsModelSelect,
                    icon: Icons.checklist_rounded,
                    onTap: actionsEnabled ? onStartSelecting : null,
                  ),
                ],
              ),
          ],
        ),
      );
    }
    return Padding(
      padding: const EdgeInsets.fromLTRB(16, 8, 16, 6),
      child: ConstrainedBox(
        constraints: const BoxConstraints(minHeight: 32),
        child: AnimatedSwitcher(
          duration: const Duration(milliseconds: 220),
          switchInCurve: Curves.easeOutCubic,
          switchOutCurve: Curves.easeInCubic,
          transitionBuilder: (child, animation) => FadeTransition(
            opacity: animation,
            child: SlideTransition(
              position: Tween<Offset>(
                begin: const Offset(0, 0.25),
                end: Offset.zero,
              ).animate(animation),
              child: child,
            ),
          ),
          child: content,
        ),
      ),
    );
  }
}

/// A short message that rises over the bottom of the list and leaves by itself.
class _DialogToast extends StatefulWidget {
  const _DialogToast({super.key});

  @override
  State<_DialogToast> createState() => _DialogToastState();
}

class _DialogToastState extends State<_DialogToast> {
  String? _message;
  bool _error = false;
  bool _visible = false;
  Timer? _timer;

  /// Shows [message] for a moment, replacing any message still showing.
  void show(String message, {bool error = false}) {
    _timer?.cancel();
    setState(() {
      _message = message;
      _error = error;
      _visible = true;
    });
    _timer = Timer(Duration(milliseconds: error ? 4200 : 2600), _dismiss);
  }

  void _dismiss() {
    _timer?.cancel();
    if (mounted) {
      setState(() {
        _visible = false;
      });
    }
  }

  @override
  void dispose() {
    _timer?.cancel();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final message = _message;
    if (message == null) {
      return const SizedBox.shrink();
    }
    final theme = Theme.of(context);
    final colorScheme = theme.colorScheme;
    final isDark = theme.brightness == Brightness.dark;
    // The toast sits on the inverse surface, so its accents come from the other theme.
    final accent = _error
        ? (isDark ? const Color(0xFFB3261E) : const Color(0xFFFFB4AB))
        : colorScheme.inversePrimary;
    return IgnorePointer(
      ignoring: !_visible,
      child: AnimatedOpacity(
        opacity: _visible ? 1 : 0,
        duration: const Duration(milliseconds: 200),
        curve: Curves.easeOutCubic,
        child: AnimatedSlide(
          offset: _visible ? Offset.zero : const Offset(0, 0.4),
          duration: const Duration(milliseconds: 280),
          curve: Curves.easeOutCubic,
          child: Center(
            child: DecoratedBox(
              decoration: ShapeDecoration(
                color: colorScheme.inverseSurface,
                shape: const StadiumBorder(),
                shadows: <BoxShadow>[
                  BoxShadow(
                    color: Colors.black.withValues(alpha: isDark ? 0.45 : 0.22),
                    blurRadius: 18,
                    offset: const Offset(0, 6),
                  ),
                ],
              ),
              child: Material(
                type: MaterialType.transparency,
                child: InkWell(
                  customBorder: const StadiumBorder(),
                  onTap: _dismiss,
                  child: Padding(
                    padding: const EdgeInsets.fromLTRB(14, 9, 16, 9),
                    child: Row(
                      mainAxisSize: MainAxisSize.min,
                      children: <Widget>[
                        Icon(
                          _error
                              ? Icons.error_outline_rounded
                              : Icons.check_circle_outline_rounded,
                          size: 16,
                          color: accent,
                        ),
                        const SizedBox(width: 8),
                        Flexible(
                          child: Text(
                            message,
                            maxLines: 2,
                            overflow: TextOverflow.ellipsis,
                            style: theme.textTheme.bodyMedium?.copyWith(
                              color: colorScheme.onInverseSurface,
                              fontSize: 12.5,
                              fontWeight: OperitFontWeight.medium,
                            ),
                          ),
                        ),
                      ],
                    ),
                  ),
                ),
              ),
            ),
          ),
        ),
      ),
    );
  }
}

/// Confirms bulk deletion and lists the models still used by functions.
Future<bool?> _confirmDeleteModels(
  BuildContext context,
  int count,
  Set<String> kept,
) {
  return showOperitDialog<bool>(
    context: context,
    builder: (context) {
      final l10n = context.l10n;
      final theme = Theme.of(context);
      return AlertDialog(
        title: Text(l10n.settingsModelDeleteModelsTitle(count)),
        content: Column(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            Text(l10n.settingsModelDeleteModelsMessage),
            if (kept.isNotEmpty) ...[
              const SizedBox(height: 10),
              Text(
                l10n.settingsModelDeleteModelsKept(
                  kept.length,
                  kept.join(' · '),
                ),
                style: theme.textTheme.bodySmall?.copyWith(
                  color: theme.colorScheme.onSurfaceVariant,
                ),
              ),
            ],
          ],
        ),
        actions: [
          TextButton(
            onPressed: () => Navigator.of(context).pop(false),
            child: Text(l10n.cancel),
          ),
          FilledButton(
            onPressed: () => Navigator.of(context).pop(true),
            child: Text(l10n.delete),
          ),
        ],
      );
    },
  );
}

core_proxy.ModelProfile? _displayedModelForProvider(
  core_proxy.ProviderProfile provider,
  core_proxy.FunctionModelBinding chatBinding,
) {
  if (provider.id == chatBinding.providerId) {
    for (final model in provider.models) {
      if (model.id == chatBinding.modelId) {
        return model;
      }
    }
  }
  return provider.models.isEmpty ? null : provider.models.first;
}

bool _isMultimodalCapabilities(core_proxy.ModelCapabilities? capabilities) {
  if (capabilities == null) {
    return false;
  }
  return capabilities.directImage ||
      capabilities.directAudio ||
      capabilities.directVideo;
}

String? _formatContextLength(int? maxContextTokens) {
  if (maxContextTokens == null || maxContextTokens <= 0) {
    return null;
  }
  if (maxContextTokens >= 950000) {
    final millions = maxContextTokens / 1000000.0;
    final millionsRounded = millions.round();
    if ((millions - millionsRounded).abs() < 0.08) {
      return '${millionsRounded}M';
    }
    return '${millions.toStringAsFixed(1)}M';
  }
  return '${(maxContextTokens / 1000).round()}K';
}

class _ProviderModelList extends StatelessWidget {
  const _ProviderModelList({
    required this.provider,
    required this.summaries,
    required this.chatBinding,
    required this.onSelectModel,
    required this.expandedModelId,
    required this.onToggleSettings,
    required this.clients,
    required this.tests,
    required this.reveals,
    required this.selecting,
    required this.checkedModelIds,
    required this.onToggleChecked,
    required this.onStartSelecting,
    required this.onDeleteModel,
    required this.onTestModel,
    required this.onModelSettingsSaved,
    required this.onModelSettingsFailed,
  });

  final core_proxy.ProviderProfile provider;
  final List<core_proxy.ProviderModelSummary> summaries;
  final core_proxy.FunctionModelBinding chatBinding;
  final void Function(String providerId, String modelId) onSelectModel;
  final String? expandedModelId;
  final void Function(String modelId) onToggleSettings;
  final GeneratedCoreProxyClients clients;
  final Map<String, _ModelTestResult> tests;
  final Map<String, int> reveals;
  final bool selecting;
  final Set<String> checkedModelIds;
  final void Function(String modelId) onToggleChecked;
  final void Function(String modelId) onStartSelecting;
  final Future<void> Function(
    core_proxy.ProviderProfile provider,
    core_proxy.ModelProfile model,
  )
  onDeleteModel;
  final Future<core_proxy.ModelCapabilities?> Function(
    core_proxy.ProviderProfile provider,
    core_proxy.ModelProfile model,
    core_proxy.ModelCapabilities capabilities,
  )
  onTestModel;
  final VoidCallback onModelSettingsSaved;
  final ValueChanged<Object> onModelSettingsFailed;

  @override
  Widget build(BuildContext context) {
    final items = <Widget>[
      for (final model in provider.models)
        if (_summaryForModelOrNull(summaries, provider.id, model.id)
            case final summary?)
          _ProviderModelItem(
            key: ValueKey('${provider.id}_${model.id}'),
            provider: provider,
            model: model,
            summary: summary,
            active:
                provider.id == chatBinding.providerId &&
                model.id == chatBinding.modelId,
            onSelect: onSelectModel,
            isExpanded: !selecting && expandedModelId == model.id,
            onToggleSettings: () => onToggleSettings(model.id),
            clients: clients,
            test: tests[_modelTestKey(provider.id, model.id)],
            revealToken: reveals[_modelTestKey(provider.id, model.id)] ?? 0,
            showTestStatus: tests.isNotEmpty,
            selecting: selecting,
            checked: checkedModelIds.contains(model.id),
            onToggleChecked: () => onToggleChecked(model.id),
            onStartSelecting: () => onStartSelecting(model.id),
            onDeleteModel: onDeleteModel,
            onTestModel: onTestModel,
            onModelSettingsSaved: onModelSettingsSaved,
            onModelSettingsFailed: onModelSettingsFailed,
          ),
    ];
    if (items.isEmpty) {
      return const SizedBox.shrink();
    }
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: <Widget>[
        for (var index = 0; index < items.length; index++) ...<Widget>[
          if (index > 0) const SizedBox(height: 8),
          items[index],
        ],
      ],
    );
  }
}

class _ProviderModelItem extends StatelessWidget {
  const _ProviderModelItem({
    super.key,
    required this.provider,
    required this.model,
    required this.summary,
    required this.active,
    required this.onSelect,
    required this.isExpanded,
    required this.onToggleSettings,
    required this.clients,
    required this.test,
    required this.revealToken,
    required this.showTestStatus,
    required this.selecting,
    required this.checked,
    required this.onToggleChecked,
    required this.onStartSelecting,
    required this.onDeleteModel,
    required this.onTestModel,
    required this.onModelSettingsSaved,
    required this.onModelSettingsFailed,
  });

  final core_proxy.ProviderProfile provider;
  final core_proxy.ModelProfile model;
  final core_proxy.ProviderModelSummary summary;

  /// Whether chats use this model.
  final bool active;
  final void Function(String providerId, String modelId) onSelect;
  final bool isExpanded;
  final VoidCallback onToggleSettings;
  final GeneratedCoreProxyClients clients;
  final _ModelTestResult? test;
  final int revealToken;
  final bool showTestStatus;
  final bool selecting;
  final bool checked;
  final VoidCallback onToggleChecked;
  final VoidCallback onStartSelecting;
  final Future<void> Function(
    core_proxy.ProviderProfile provider,
    core_proxy.ModelProfile model,
  )
  onDeleteModel;
  final Future<core_proxy.ModelCapabilities?> Function(
    core_proxy.ProviderProfile provider,
    core_proxy.ModelProfile model,
    core_proxy.ModelCapabilities capabilities,
  )
  onTestModel;
  final VoidCallback onModelSettingsSaved;
  final ValueChanged<Object> onModelSettingsFailed;

  @override
  Widget build(BuildContext context) {
    final colorScheme = Theme.of(context).colorScheme;
    final isDark = Theme.of(context).brightness == Brightness.dark;
    // While picking models, the checked ones stand out instead of the active one.
    final highlighted = selecting ? checked : active;

    final cardBgColor = highlighted
        ? (isDark
              ? Color.alphaBlend(
                  colorScheme.primary.withValues(alpha: 0.10),
                  colorScheme.surfaceContainerLow,
                )
              : Color.alphaBlend(
                  colorScheme.primary.withValues(alpha: 0.06),
                  colorScheme.surfaceContainerLow,
                ))
        : colorScheme.surfaceContainerLow;

    final borderColor = highlighted
        ? colorScheme.primary.withValues(alpha: isDark ? 0.58 : 0.48)
        : colorScheme.outlineVariant.withValues(alpha: isDark ? 0.35 : 0.55);

    return AnimatedContainer(
      duration: const Duration(milliseconds: 200),
      curve: Curves.easeOutCubic,
      decoration: BoxDecoration(
        color: cardBgColor,
        borderRadius: BorderRadius.circular(10),
      ),
      foregroundDecoration: BoxDecoration(
        borderRadius: BorderRadius.circular(10),
        border: Border.all(color: borderColor, width: highlighted ? 1.0 : 0.8),
      ),
      clipBehavior: Clip.antiAlias,
      child: Column(
        mainAxisSize: MainAxisSize.min,
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: <Widget>[
          _ProviderModelTile(
            provider: provider,
            model: model,
            summary: summary,
            active: active,
            highlighted: highlighted,
            onSelect: onSelect,
            isExpanded: isExpanded,
            onToggleSettings: onToggleSettings,
            test: test,
            revealToken: revealToken,
            showTestStatus: showTestStatus,
            selecting: selecting,
            checked: checked,
            onToggleChecked: onToggleChecked,
            onStartSelecting: onStartSelecting,
          ),
          AnimatedSize(
            duration: const Duration(milliseconds: 240),
            curve: Curves.easeInOutCubic,
            alignment: Alignment.topCenter,
            child: isExpanded
                ? Column(
                    mainAxisSize: MainAxisSize.min,
                    children: <Widget>[
                      Divider(
                        height: 1,
                        thickness: 0.8,
                        color: colorScheme.outlineVariant.withValues(
                          alpha: isDark ? 0.18 : 0.25,
                        ),
                      ),
                      _ModelInlineSettingsView(
                        provider: provider,
                        model: model,
                        summary: summary,
                        clients: clients,
                        testing: !(test?.isFinished ?? true),
                        onTest: (capabilities) =>
                            onTestModel(provider, model, capabilities),
                        onDeleted: () => onDeleteModel(provider, model),
                        onSaved: onModelSettingsSaved,
                        onFailed: onModelSettingsFailed,
                      ),
                    ],
                  )
                : const SizedBox.shrink(),
          ),
        ],
      ),
    );
  }
}

class _ProviderModelTile extends StatelessWidget {
  const _ProviderModelTile({
    required this.provider,
    required this.model,
    required this.summary,
    required this.active,
    required this.highlighted,
    required this.onSelect,
    required this.isExpanded,
    required this.onToggleSettings,
    required this.test,
    required this.revealToken,
    required this.showTestStatus,
    required this.selecting,
    required this.checked,
    required this.onToggleChecked,
    required this.onStartSelecting,
  });

  final core_proxy.ProviderProfile provider;
  final core_proxy.ModelProfile model;
  final core_proxy.ProviderModelSummary summary;
  final bool active;
  final bool highlighted;
  final void Function(String providerId, String modelId) onSelect;
  final bool isExpanded;
  final VoidCallback onToggleSettings;
  final _ModelTestResult? test;
  final int revealToken;

  /// Whether the row keeps room for a test dot, so names stay aligned while any model has one.
  final bool showTestStatus;
  final bool selecting;
  final bool checked;
  final VoidCallback onToggleChecked;
  final VoidCallback onStartSelecting;

  @override
  Widget build(BuildContext context) {
    final l10n = context.l10n;
    final theme = Theme.of(context);
    final colorScheme = theme.colorScheme;
    final isDark = theme.brightness == Brightness.dark;
    final contextLabel = _formatContextLength(summary.context.maxContextTokens);

    return Material(
      color: highlighted
          ? colorScheme.primary.withValues(alpha: isDark ? 0.08 : 0.05)
          : Colors.transparent,
      child: InkWell(
        onTap: selecting ? onToggleChecked : onToggleSettings,
        onLongPress: selecting ? null : onStartSelecting,
        child: Padding(
          padding: const EdgeInsets.symmetric(horizontal: 12, vertical: 9),
          child: Row(
            children: <Widget>[
              AnimatedSize(
                duration: const Duration(milliseconds: 200),
                curve: Curves.easeOutCubic,
                alignment: AlignmentDirectional.centerStart,
                child: selecting
                    ? Padding(
                        padding: const EdgeInsetsDirectional.only(end: 12),
                        child: _ModernCheckbox(
                          checked: checked,
                          onTap: onToggleChecked,
                        ),
                      )
                    : const SizedBox.shrink(),
              ),
              Expanded(
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: <Widget>[
                    Row(
                      children: <Widget>[
                        if (showTestStatus) ...<Widget>[
                          _TestStatusDot(
                            result: test,
                            revealToken: revealToken,
                          ),
                          const SizedBox(width: 6),
                        ],
                        Flexible(
                          child: Tooltip(
                            message: model.id,
                            child: Text(
                              modelDisplayName(
                                model.id,
                                listedName: model.listed?.name,
                              ),
                              maxLines: 1,
                              overflow: TextOverflow.ellipsis,
                              style: theme.textTheme.bodyMedium?.copyWith(
                                fontWeight: OperitFontWeight.bold,
                                color: colorScheme.onSurface,
                              ),
                            ),
                          ),
                        ),
                      ],
                    ),
                    _ModelCapabilityCapsules(
                      capabilities: summary.capabilities,
                      contextLengthLabel: contextLabel,
                      model: model,
                      modelId: model.id,
                      listedName: model.listed?.name,
                    ),
                  ],
                ),
              ),
              const SizedBox(width: 8),
              if (active)
                SettingsActivePill(label: l10n.settingsModelCurrentActive)
              else if (!selecting)
                SettingsSetActiveButton(
                  label: l10n.settingsModelSetCurrentActive,
                  onPressed: () => onSelect(provider.id, model.id),
                ),
              if (!selecting) ...<Widget>[
                const SizedBox(width: 6),
                IconButton(
                  tooltip: isExpanded ? l10n.commonCollapse : l10n.commonExpand,
                  style: IconButton.styleFrom(
                    hoverColor: colorScheme.surfaceContainerHighest.withValues(
                      alpha: isDark ? 0.35 : 0.5,
                    ),
                    shape: RoundedRectangleBorder(
                      borderRadius: BorderRadius.circular(6),
                    ),
                  ),
                  icon: AnimatedRotation(
                    turns: isExpanded ? 0.5 : 0.0,
                    duration: const Duration(milliseconds: 200),
                    curve: Curves.easeInOut,
                    child: _LucideIcon(
                      _kSvgChevronDown,
                      size: 16,
                      color: isExpanded
                          ? colorScheme.primary
                          : colorScheme.onSurfaceVariant,
                    ),
                  ),
                  visualDensity: VisualDensity.compact,
                  padding: EdgeInsets.zero,
                  constraints: const BoxConstraints(
                    minWidth: 28,
                    minHeight: 28,
                  ),
                  onPressed: onToggleSettings,
                ),
              ],
            ],
          ),
        ),
      ),
    );
  }
}

/// A model's latest test as a small dot: a spinner while it runs, green when every check
/// passed, red when one failed. Hovering or tapping a finished dot shows what the test found.
class _TestStatusDot extends StatefulWidget {
  const _TestStatusDot({required this.result, required this.revealToken});

  final _ModelTestResult? result;

  /// Changes when the result should show what it found without being asked.
  final int revealToken;

  @override
  State<_TestStatusDot> createState() => _TestStatusDotState();
}

class _TestStatusDotState extends State<_TestStatusDot>
    with SingleTickerProviderStateMixin {
  final OverlayPortalController _portal = OverlayPortalController();
  final Object _tapGroup = Object();
  late final AnimationController _motion;
  late final CurvedAnimation _curve;
  Timer? _hideTimer;
  bool _pinned = false;
  bool _hovered = false;

  bool get _finished => widget.result?.isFinished ?? false;

  @override
  void initState() {
    super.initState();
    // Built here rather than on first use: a dot that never opened its bubble would
    // otherwise build the controller inside dispose(), where its ticker cannot look up
    // the ticker mode of an element that is already deactivated.
    _motion = AnimationController(
      vsync: this,
      duration: const Duration(milliseconds: 200),
      reverseDuration: const Duration(milliseconds: 130),
    );
    _curve = CurvedAnimation(
      parent: _motion,
      curve: Curves.easeOutCubic,
      reverseCurve: Curves.easeInCubic,
    );
  }

  @override
  void didUpdateWidget(covariant _TestStatusDot oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (!_finished) {
      // A new test replaces the result whose bubble is open, so the bubble goes with it.
      if (_portal.isShowing || _pinned) {
        WidgetsBinding.instance.addPostFrameCallback((_) {
          if (mounted && !_finished) {
            _hideNow();
          }
        });
      }
    } else if (widget.revealToken != oldWidget.revealToken) {
      WidgetsBinding.instance.addPostFrameCallback((_) {
        if (mounted && _finished) {
          _show(linger: true);
        }
      });
    }
  }

  @override
  void dispose() {
    _hideTimer?.cancel();
    _curve.dispose();
    _motion.dispose();
    super.dispose();
  }

  void _show({bool linger = false}) {
    _hideTimer?.cancel();
    if (!_portal.isShowing) {
      _portal.show();
    }
    _motion.forward();
    if (linger) {
      // A result that shows itself leaves on its own; a failure stays longer to be read.
      _hideTimer = Timer(
        widget.result?.phase == _ModelTestPhase.passed
            ? const Duration(milliseconds: 2400)
            : const Duration(milliseconds: 5200),
        _hideUnlessHeld,
      );
    }
  }

  void _hideUnlessHeld() {
    if (!_pinned && !_hovered) {
      _hide();
    }
  }

  void _hideSoon() {
    _hideTimer?.cancel();
    _hideTimer = Timer(const Duration(milliseconds: 180), _hideUnlessHeld);
  }

  void _hide() {
    _hideTimer?.cancel();
    _pinned = false;
    _motion.reverse().whenComplete(() {
      if (mounted && _motion.isDismissed && _portal.isShowing) {
        _portal.hide();
      }
    });
  }

  void _hideNow() {
    _hideTimer?.cancel();
    _pinned = false;
    _motion.value = 0;
    if (_portal.isShowing) {
      _portal.hide();
    }
  }

  void _toggle() {
    if (_pinned) {
      _hide();
    } else {
      _pinned = true;
      _show();
    }
  }

  @override
  Widget build(BuildContext context) {
    final l10n = context.l10n;
    final theme = Theme.of(context);
    final colorScheme = theme.colorScheme;
    final result = widget.result;
    final Widget mark;
    final String? label;
    switch (result?.phase) {
      case null:
        mark = const SizedBox.shrink();
        label = null;
      case _ModelTestPhase.queued:
        // Waiting for its turn in a batch: a quiet ring, not a spinner.
        mark = Container(
          width: 8,
          height: 8,
          decoration: BoxDecoration(
            shape: BoxShape.circle,
            border: Border.all(
              color: colorScheme.outline.withValues(alpha: 0.7),
              width: 1.2,
            ),
          ),
        );
        label = null;
      case _ModelTestPhase.testing:
        mark = SizedBox.square(
          dimension: 10,
          child: M3LoadingIndicator(
            strokeWidth: 1.6,
            color: colorScheme.primary,
          ),
        );
        label = l10n.settingsModelTestingConnection;
      case _ModelTestPhase.passed:
        mark = _dot(_testPassedColor(theme.brightness == Brightness.dark));
        label = l10n.settingsModelConnectionTestPassed;
      case _ModelTestPhase.failed:
        mark = _dot(colorScheme.error);
        label = l10n.settingsModelConnectionTestFailed;
      case _ModelTestPhase.restricted:
        mark = _dot(_testRestrictedColor(theme.brightness == Brightness.dark));
        label = l10n.settingsModelConnectionTestRestricted;
    }
    return Semantics(
      label: label,
      button: _finished,
      // The copy button's Tooltip also lays out an overlay. Its ancestors must
      // establish their transforms during layout, before either overlay paints.
      child: OverlayPortal.overlayChildLayoutBuilder(
        controller: _portal,
        overlayChildBuilder: _buildBubble,
        child: TapRegion(
          groupId: _tapGroup,
          onTapOutside: (_) {
            if (_portal.isShowing) {
              _hide();
            }
          },
          child: CallbackShortcuts(
            bindings: <ShortcutActivator, VoidCallback>{
              const SingleActivator(LogicalKeyboardKey.escape): () {
                if (_portal.isShowing) {
                  _hide();
                }
              },
            },
            child: MouseRegion(
              cursor: _finished ? SystemMouseCursors.click : MouseCursor.defer,
              onEnter: (_) {
                _hovered = true;
                if (_finished) {
                  _show();
                }
              },
              onExit: (_) {
                _hovered = false;
                _hideSoon();
              },
              child: InkResponse(
                onTap: _finished ? _toggle : null,
                radius: 14,
                child: SizedBox.square(
                  dimension: 18,
                  child: Center(
                    child: AnimatedSwitcher(
                      duration: const Duration(milliseconds: 220),
                      switchInCurve: Curves.easeOutBack,
                      switchOutCurve: Curves.easeInCubic,
                      transitionBuilder: (child, animation) => ScaleTransition(
                        scale: animation,
                        child: FadeTransition(opacity: animation, child: child),
                      ),
                      child: KeyedSubtree(
                        key: ValueKey<_ModelTestPhase?>(result?.phase),
                        child: mark,
                      ),
                    ),
                  ),
                ),
              ),
            ),
          ),
        ),
      ),
    );
  }

  Widget _dot(Color color) {
    return Container(
      width: 8,
      height: 8,
      decoration: BoxDecoration(color: color, shape: BoxShape.circle),
    );
  }

  Widget _buildBubble(BuildContext context, OverlayChildLayoutInfo info) {
    final result = widget.result;
    if (result == null || !result.isFinished) {
      return const SizedBox.shrink();
    }
    final target = MatrixUtils.transformRect(
      info.childPaintTransform,
      Offset.zero & info.childSize,
    );
    final direction = Directionality.of(context);
    final below = target.top + 240 < info.overlaySize.height;
    return Positioned(
      left: direction == TextDirection.ltr ? target.left - 6 : null,
      right: direction == TextDirection.rtl
          ? info.overlaySize.width - target.right + 6
          : null,
      top: below ? target.bottom + 6 : null,
      bottom: below ? null : info.overlaySize.height - target.top + 6,
      child: TapRegion(
        groupId: _tapGroup,
        child: MouseRegion(
          onEnter: (_) {
            _hovered = true;
            _hideTimer?.cancel();
          },
          onExit: (_) {
            _hovered = false;
            _hideSoon();
          },
          child: FadeTransition(
            opacity: _curve,
            child: ScaleTransition(
              scale: Tween<double>(begin: 0.9, end: 1).animate(_curve),
              alignment: below
                  ? AlignmentDirectional.topStart.resolve(
                      Directionality.of(context),
                    )
                  : AlignmentDirectional.bottomStart.resolve(
                      Directionality.of(context),
                    ),
              child: _TestResultBubble(result: result),
            ),
          ),
        ),
      ),
    );
  }
}

/// What a model's test found: each check, why one failed, and what the test changed.
class _TestResultBubble extends StatefulWidget {
  const _TestResultBubble({required this.result});

  final _ModelTestResult result;

  @override
  State<_TestResultBubble> createState() => _TestResultBubbleState();
}

class _TestResultBubbleState extends State<_TestResultBubble> {
  bool _copied = false;
  Timer? _copiedTimer;

  @override
  void dispose() {
    _copiedTimer?.cancel();
    super.dispose();
  }

  Future<void> _copy(String text) async {
    await Clipboard.setData(ClipboardData(text: text));
    if (!mounted) {
      return;
    }
    setState(() {
      _copied = true;
    });
    _copiedTimer?.cancel();
    _copiedTimer = Timer(const Duration(milliseconds: 1400), () {
      if (mounted) {
        setState(() {
          _copied = false;
        });
      }
    });
  }

  @override
  Widget build(BuildContext context) {
    final l10n = context.l10n;
    final theme = Theme.of(context);
    final colorScheme = theme.colorScheme;
    final isDark = theme.brightness == Brightness.dark;
    final result = widget.result;
    final report = result.report;
    final passed = result.phase == _ModelTestPhase.passed;
    final restricted = result.phase == _ModelTestPhase.restricted;
    final statusColor = passed
        ? _testPassedColor(isDark)
        : restricted
        ? _testRestrictedColor(isDark)
        : colorScheme.error;
    final failures = <String>[
      if (result.error != null) apiErrorText(result.error!, l10n),
      if (report != null)
        for (final item in report.items)
          if (!item.success && item.error != null)
            '${_connectionTestTypeLabel(l10n, item.type)}: ${apiErrorText(item.error!, l10n)}',
    ];
    final title = passed
        ? l10n.settingsModelConnectionTestPassed
        : restricted
        ? l10n.settingsModelConnectionTestRestricted
        : (report == null
              ? l10n.settingsModelTestCouldNotRun
              : l10n.settingsModelConnectionTestFailed);
    final detailStyle = theme.textTheme.bodySmall?.copyWith(
      fontSize: 11,
      height: 1.35,
      color: colorScheme.onSurfaceVariant,
    );
    return Material(
      type: MaterialType.transparency,
      child: Container(
        constraints: const BoxConstraints(minWidth: 180, maxWidth: 300),
        padding: const EdgeInsetsDirectional.fromSTEB(12, 9, 6, 10),
        decoration: BoxDecoration(
          color: isDark
              ? colorScheme.surfaceContainerHigh
              : colorScheme.surface,
          borderRadius: BorderRadius.circular(10),
          border: Border.all(
            color: colorScheme.outlineVariant.withValues(
              alpha: isDark ? 0.5 : 0.7,
            ),
            width: 0.8,
          ),
          boxShadow: <BoxShadow>[
            BoxShadow(
              color: Colors.black.withValues(alpha: isDark ? 0.42 : 0.14),
              blurRadius: 18,
              offset: const Offset(0, 6),
            ),
          ],
        ),
        child: ConstrainedBox(
          constraints: const BoxConstraints(maxHeight: 420),
          child: SingleChildScrollView(
            child: Column(
              mainAxisSize: MainAxisSize.min,
              crossAxisAlignment: CrossAxisAlignment.start,
              children: <Widget>[
                Row(
                  children: <Widget>[
                    Icon(
                      passed
                          ? Icons.check_circle_rounded
                          : restricted
                          ? Icons.pause_circle_outline_rounded
                          : Icons.error_rounded,
                      size: 15,
                      color: statusColor,
                    ),
                    const SizedBox(width: 6),
                    Expanded(
                      child: Text(
                        title,
                        style: theme.textTheme.labelLarge?.copyWith(
                          fontSize: 12.5,
                          fontWeight: OperitFontWeight.bold,
                          color: colorScheme.onSurface,
                        ),
                      ),
                    ),
                    if (failures.isNotEmpty)
                      IconButton(
                        tooltip: l10n.settingsModelCopyError,
                        onPressed: () => unawaited(_copy(failures.join('\n'))),
                        icon: AnimatedSwitcher(
                          duration: const Duration(milliseconds: 160),
                          child: Icon(
                            _copied ? Icons.check_rounded : Icons.copy_rounded,
                            key: ValueKey<bool>(_copied),
                            size: 14,
                            color: _copied
                                ? _testPassedColor(isDark)
                                : colorScheme.onSurfaceVariant,
                          ),
                        ),
                        visualDensity: VisualDensity.compact,
                        padding: EdgeInsets.zero,
                        constraints: const BoxConstraints(
                          minWidth: 26,
                          minHeight: 26,
                        ),
                      )
                    else
                      const SizedBox(width: 6),
                  ],
                ),
                if (report != null)
                  for (final item in report.items)
                    Padding(
                      padding: const EdgeInsetsDirectional.only(top: 6, end: 6),
                      child: Row(
                        crossAxisAlignment: CrossAxisAlignment.start,
                        children: <Widget>[
                          Padding(
                            padding: const EdgeInsets.only(top: 1),
                            child: Icon(
                              item.success
                                  ? Icons.check_rounded
                                  : connectionTestRestriction(item.error) !=
                                        null
                                  ? Icons.pause_rounded
                                  : Icons.close_rounded,
                              size: 13,
                              color: item.success
                                  ? _testPassedColor(isDark)
                                  : connectionTestRestriction(item.error) !=
                                        null
                                  ? _testRestrictedColor(isDark)
                                  : colorScheme.error,
                            ),
                          ),
                          const SizedBox(width: 6),
                          Expanded(
                            child: Column(
                              crossAxisAlignment: CrossAxisAlignment.start,
                              children: <Widget>[
                                Text(
                                  _connectionTestItemLabel(
                                    l10n,
                                    item.type,
                                    item.success ? null : item.error,
                                  ),
                                  style: theme.textTheme.bodySmall?.copyWith(
                                    fontSize: 11.5,
                                    color: colorScheme.onSurface,
                                  ),
                                ),
                                if (!item.success && item.error != null)
                                  SelectableText(
                                    apiErrorText(item.error!, l10n),
                                    style: detailStyle,
                                  ),
                              ],
                            ),
                          ),
                        ],
                      ),
                    ),
                if (result.error != null)
                  Padding(
                    padding: const EdgeInsetsDirectional.only(top: 6, end: 6),
                    child: SelectableText(
                      apiErrorText(result.error!, l10n),
                      style: detailStyle,
                    ),
                  ),
                if (result.note != null)
                  Padding(
                    padding: const EdgeInsetsDirectional.only(top: 8, end: 6),
                    child: Text(result.note!, style: detailStyle),
                  ),
              ],
            ),
          ),
        ),
      ),
    );
  }
}

class _ModelInlineSettingsView extends StatefulWidget {
  const _ModelInlineSettingsView({
    required this.provider,
    required this.model,
    this.summary,
    required this.clients,
    required this.testing,
    required this.onTest,
    required this.onDeleted,
    required this.onSaved,
    required this.onFailed,
  });

  final core_proxy.ProviderProfile provider;
  final core_proxy.ModelProfile model;
  final core_proxy.ProviderModelSummary? summary;
  final GeneratedCoreProxyClients clients;

  /// Whether the model's connection test is running.
  final bool testing;
  final Future<core_proxy.ModelCapabilities?> Function(
    core_proxy.ModelCapabilities capabilities,
  )
  onTest;
  final VoidCallback onDeleted;
  final VoidCallback onSaved;
  final ValueChanged<Object> onFailed;

  @override
  State<_ModelInlineSettingsView> createState() =>
      _ModelInlineSettingsViewState();
}

/// A configured model's resolved settings and its thinking levels.
class _ModelInlineSettingsData {
  const _ModelInlineSettingsData({
    required this.config,
    required this.thinking,
  });

  final core_proxy.ResolvedModelConfig config;
  final core_proxy.ModelThinkingSettings thinking;
}

class _ModelInlineSettingsViewState extends State<_ModelInlineSettingsView> {
  Future<_ModelInlineSettingsData>? _dataFuture;
  int _loadGeneration = 0;

  @override
  void initState() {
    super.initState();
    _load();
  }

  void _load() {
    _loadGeneration += 1;
    _dataFuture = _fetch();
  }

  Future<_ModelInlineSettingsData> _fetch() async {
    final manager = widget.clients.preferencesModelConfigManager;
    final config = await manager.getResolvedModelConfig(
      providerId: widget.provider.id,
      modelId: widget.model.id,
    );
    final thinking = await manager.getThinkingSettingsForModel(
      providerId: widget.provider.id,
      modelId: widget.model.id,
    );
    return _ModelInlineSettingsData(config: config, thinking: thinking);
  }

  /// Gives back the catalog's values for everything the user set on this model.
  Future<void> _restoreDefaults() async {
    try {
      await widget.clients.preferencesModelConfigManager
          .clearModelSpecOverrides(
            providerId: widget.provider.id,
            modelId: widget.model.id,
          );
    } catch (error) {
      widget.onFailed(error);
      return;
    }
    if (!mounted) {
      return;
    }
    // The catalog's values arrive in a fresh form.
    setState(_load);
    widget.onSaved();
  }

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final colorScheme = theme.colorScheme;
    final isDark = theme.brightness == Brightness.dark;
    final l10n = context.l10n;
    return Container(
      padding: const EdgeInsets.fromLTRB(12, 12, 12, 12),
      decoration: BoxDecoration(
        color: isDark
            ? Colors.black.withValues(alpha: 0.15)
            : colorScheme.surfaceContainerLow,
      ),
      child: FutureBuilder<_ModelInlineSettingsData>(
        future: _dataFuture,
        builder: (context, snapshot) {
          if (snapshot.connectionState != ConnectionState.done) {
            return const Center(
              child: Padding(
                padding: EdgeInsets.symmetric(vertical: 16),
                child: M3LoadingIndicator(size: 20),
              ),
            );
          }
          if (snapshot.hasError) {
            return Center(
              child: Text(
                '${l10n.failed}: ${snapshot.error}',
                style: TextStyle(color: colorScheme.error),
              ),
            );
          }
          final data = snapshot.data!;
          return _ModelInlineSettingsForm(
            key: ValueKey<int>(_loadGeneration),
            provider: widget.provider,
            model: widget.model,
            summary: widget.summary,
            clients: widget.clients,
            initialConfig: data.config,
            initialThinking: data.thinking,
            testing: widget.testing,
            onTest: widget.onTest,
            onRestoreDefaults: () => unawaited(_restoreDefaults()),
            onDeleted: widget.onDeleted,
            onSaved: widget.onSaved,
            onFailed: widget.onFailed,
          );
        },
      ),
    );
  }
}

/// What the more-actions menu of a model's settings can do.
enum _ModelCardAction {
  describeThinking,
  useCatalogThinking,
  restoreDefaults,
  delete,
}

/// A model's settings, each saved as soon as it changes.
class _ModelInlineSettingsForm extends StatefulWidget {
  const _ModelInlineSettingsForm({
    super.key,
    required this.provider,
    required this.model,
    this.summary,
    required this.clients,
    required this.initialConfig,
    required this.initialThinking,
    required this.testing,
    required this.onTest,
    required this.onRestoreDefaults,
    required this.onDeleted,
    required this.onSaved,
    required this.onFailed,
  });

  final core_proxy.ProviderProfile provider;
  final core_proxy.ModelProfile model;
  final core_proxy.ProviderModelSummary? summary;
  final GeneratedCoreProxyClients clients;
  final core_proxy.ResolvedModelConfig initialConfig;
  final core_proxy.ModelThinkingSettings initialThinking;
  final bool testing;
  final Future<core_proxy.ModelCapabilities?> Function(
    core_proxy.ModelCapabilities capabilities,
  )
  onTest;
  final VoidCallback onRestoreDefaults;
  final VoidCallback onDeleted;
  final VoidCallback onSaved;
  final ValueChanged<Object> onFailed;

  @override
  State<_ModelInlineSettingsForm> createState() =>
      _ModelInlineSettingsFormState();
}

class _ModelInlineSettingsFormState extends State<_ModelInlineSettingsForm> {
  /// Below this width the labels sit above their controls.
  static const double _wideLayoutWidth = 520;

  late bool _toolCall;
  late bool _directImage;
  late bool _directAudio;
  late bool _directVideo;
  late core_proxy.AnthropicPromptCachePolicy _cachePolicy;
  late List<core_proxy.ModelBuiltinTool> _builtinTools;
  late core_proxy.ModelThinkingSettings _thinking;

  /// The level just picked, shown while it saves.
  core_proxy.ThinkingLevel? _pendingLevel;
  int _thinkingChanges = 0;
  late final TextEditingController _contextController;
  late final TextEditingController _summaryController;
  final FocusNode _contextFocus = FocusNode();
  final FocusNode _summaryFocus = FocusNode();
  late List<Object?> _parameters;
  late String _savedContext;
  late String _savedSummary;
  late double _summaryRatio;
  bool _contextInvalid = false;
  bool _summaryInvalid = false;

  /// Saves run one after another, so a later change never lands before an earlier one.
  Future<void> _writes = Future<void>.value();

  @override
  void initState() {
    super.initState();
    final config = widget.initialConfig;
    _parameters = config.parameters;
    _applyCapabilities(config.capabilities);
    _cachePolicy = config.request.anthropicPromptCachePolicy;
    _builtinTools = config.builtinTools;
    _thinking = widget.initialThinking;
    _savedContext = _contextLengthInputText(config.context.maxContextTokens);
    _contextController = TextEditingController(text: _savedContext);
    final summary = config.summary;
    final rawRatio = summary.summaryTokenThreshold;
    _summaryRatio = rawRatio <= 0
        ? 0.7
        : (rawRatio <= 1.0 ? rawRatio : (rawRatio / 100).clamp(0.01, 1.0));
    // A summary that is off reads 0, which is how it is turned off.
    _savedSummary = summary.enableSummary
        ? (_summaryRatio * 100).round().toString()
        : '0';
    _summaryController = TextEditingController(text: _savedSummary);
    _contextFocus.addListener(_commitContextOnBlur);
    _summaryFocus.addListener(_commitSummaryOnBlur);
  }

  /// Saves the context window when the user leaves its field.
  void _commitContextOnBlur() {
    if (!_contextFocus.hasFocus) {
      _commitContext();
    }
  }

  /// Saves the summary threshold when the user leaves its field.
  void _commitSummaryOnBlur() {
    if (!_summaryFocus.hasFocus) {
      _commitSummary();
    }
  }

  @override
  void dispose() {
    // Releasing a focused field must not call back into a state that is going away.
    _contextFocus.removeListener(_commitContextOnBlur);
    _summaryFocus.removeListener(_commitSummaryOnBlur);
    // Typing without leaving the field still counts when the settings close.
    _commitContext(disposing: true);
    _commitSummary(disposing: true);
    _contextFocus.dispose();
    _summaryFocus.dispose();
    _contextController.dispose();
    _summaryController.dispose();
    super.dispose();
  }

  bool get _supportsClaudePromptCache => <String>{
    'ANTHROPIC',
    'ANTHROPIC_GENERIC',
  }.contains(widget.provider.providerTypeId.trim().toUpperCase());

  core_proxy.ModelCapabilities _currentCapabilities() {
    return core_proxy.ModelCapabilities(
      directImage: _directImage,
      directAudio: _directAudio,
      directVideo: _directVideo,
      toolCall: _toolCall,
    );
  }

  void _applyCapabilities(core_proxy.ModelCapabilities capabilities) {
    _toolCall = capabilities.toolCall;
    _directImage = capabilities.directImage;
    _directAudio = capabilities.directAudio;
    _directVideo = capabilities.directVideo;
  }

  /// Saves one change after those before it; when saving fails, [undo] puts it back.
  void _persist(Future<Object?> Function() write, {VoidCallback? undo}) {
    final onSaved = widget.onSaved;
    final onFailed = widget.onFailed;
    _writes = _writes.then((_) async {
      try {
        await write();
        onSaved();
      } catch (error) {
        if (mounted && undo != null) {
          setState(undo);
        }
        onFailed(error);
      }
    });
  }

  void _changeCapabilities(VoidCallback change) {
    final before = _currentCapabilities();
    setState(change);
    final after = _currentCapabilities();
    _persist(
      () => widget.clients.preferencesModelConfigManager
          .updateCapabilitiesForModel(
            providerId: widget.provider.id,
            modelId: widget.model.id,
            capabilities: after,
          ),
      undo: () => _applyCapabilities(before),
    );
  }

  /// Saves the model cache override through the shared preference owner.
  void _setClaudeCache(core_proxy.AnthropicPromptCachePolicy policy) {
    final previous = _cachePolicy;
    setState(() => _cachePolicy = policy);
    _persist(
      () => widget.clients.preferencesModelConfigManager.updateRequestForModel(
        providerId: widget.provider.id,
        modelId: widget.model.id,
        request: core_proxy.ModelRequestSpec(
          supportsStructuredTools:
              widget.initialConfig.request.supportsStructuredTools,
          anthropicPromptCachePolicy: policy,
        ),
      ),
      undo: () {
        _cachePolicy = previous;
      },
    );
  }

  void _setBuiltinToolEnabled(int index, bool enabled) {
    final before = _builtinTools;
    setState(() {
      _builtinTools = <core_proxy.ModelBuiltinTool>[
        for (var i = 0; i < before.length; i++)
          if (i == index)
            core_proxy.ModelBuiltinTool(
              toolType: before[i].toolType,
              displayName: before[i].displayName,
              enabled: enabled,
              requestFormat: before[i].requestFormat,
              exclusivity: before[i].exclusivity,
              config: before[i].config,
            )
          else
            before[i],
      ];
    });
    final after = _builtinTools;
    _persist(
      () => widget.clients.preferencesModelConfigManager
          .updateBuiltinToolsForModel(
            providerId: widget.provider.id,
            modelId: widget.model.id,
            builtinTools: after,
          ),
      undo: () {
        _builtinTools = before;
      },
    );
  }

  /// Merge each edit with the last successful write, including custom parameters.
  void _saveParameter(_RequestParameter spec, num? value) {
    final manager = widget.clients.preferencesModelConfigManager;
    final providerId = widget.provider.id;
    final modelId = widget.model.id;
    _persist(() async {
      final next = spec.update(_parameters, value);
      await manager.updateParametersForModel(
        providerId: providerId,
        modelId: modelId,
        parameters: next,
      );
      _parameters = next;
    }, undo: () => _parameterRevision++);
  }

  int _parameterRevision = 0;

  /// Saves a normalized context window and shows the effective kilo-token value.
  void _commitContext({bool disposing = false}) {
    final parsed = double.tryParse(_contextController.text.trim());
    if (parsed == null || !parsed.isFinite) {
      if (!disposing && !_contextInvalid) {
        setState(() {
          _contextInvalid = true;
        });
      }
      return;
    }
    final kilo = parsed.round().clamp(1, _maxContextKiloTokens).toInt();
    final value = kilo * 1000;
    final text = kilo.toString();
    _contextController.text = text;
    if (!disposing && _contextInvalid) {
      setState(() {
        _contextInvalid = false;
      });
    }
    if (text == _savedContext) {
      return;
    }
    final previous = _savedContext;
    _savedContext = text;
    _persist(
      () => widget.clients.preferencesModelConfigManager.updateContextForModel(
        providerId: widget.provider.id,
        modelId: widget.model.id,
        context: core_proxy.ModelContextSpec(maxContextTokens: value),
      ),
      undo: () {
        _savedContext = previous;
        _contextController.text = previous;
      },
    );
  }

  /// Saves the share of the context that starts a summary once the user leaves the field;
  /// 0 turns summaries off. An entry outside 0 to 100 is marked and left unsaved.
  void _commitSummary({bool disposing = false}) {
    final text = _summaryController.text.trim();
    final value = double.tryParse(text);
    if (value == null || value < 0 || value > 100) {
      if (!disposing && !_summaryInvalid) {
        setState(() {
          _summaryInvalid = true;
        });
      }
      return;
    }
    if (!disposing && _summaryInvalid) {
      setState(() {
        _summaryInvalid = false;
      });
    }
    if (text == _savedSummary) {
      return;
    }
    final previousText = _savedSummary;
    final previousRatio = _summaryRatio;
    final enabled = value > 0;
    if (enabled) {
      // Values up to 1 are read as a share, larger ones as a percentage.
      _summaryRatio = (value > 1 ? value / 100 : value).clamp(0.01, 1.0);
    }
    _savedSummary = text;
    final ratio = _summaryRatio;
    _persist(
      () => widget.clients.preferencesModelConfigManager.updateSummaryForModel(
        providerId: widget.provider.id,
        modelId: widget.model.id,
        summary: core_proxy.ModelSummarySettings(
          enableSummary: enabled,
          summaryTokenThreshold: ratio,
        ),
      ),
      undo: () {
        _savedSummary = previousText;
        _summaryRatio = previousRatio;
        _summaryController.text = previousText;
      },
    );
  }

  /// Applies a thinking change; the newest one decides what the control shows.
  void _changeThinking(
    Future<core_proxy.ModelThinkingSettings> Function() change,
  ) {
    final ticket = ++_thinkingChanges;
    final onSaved = widget.onSaved;
    final onFailed = widget.onFailed;
    _writes = _writes.then((_) async {
      try {
        final settings = await change();
        if (mounted) {
          setState(() {
            _thinking = settings;
            if (ticket == _thinkingChanges) {
              _pendingLevel = null;
            }
          });
        }
        onSaved();
      } catch (error) {
        if (mounted && ticket == _thinkingChanges) {
          setState(() {
            _pendingLevel = null;
          });
        }
        onFailed(error);
      }
    });
  }

  void _setThinkingLevel(core_proxy.ThinkingLevel level) {
    setState(() {
      _pendingLevel = level;
    });
    _changeThinking(
      () =>
          widget.clients.preferencesModelConfigManager.setThinkingLevelForModel(
            providerId: widget.provider.id,
            modelId: widget.model.id,
            level: level,
          ),
    );
  }

  Future<void> _describeThinking() async {
    final spec = await _ThinkingDescribeDialog.show(
      context: context,
      initial: _thinking.spec,
    );
    if (spec == null || !mounted) {
      return;
    }
    _changeThinking(
      () => widget.clients.preferencesModelConfigManager
          .setThinkingOverrideForModel(
            providerId: widget.provider.id,
            modelId: widget.model.id,
            spec: spec,
          ),
    );
  }

  void _useCatalogThinking() {
    _changeThinking(
      () => widget.clients.preferencesModelConfigManager
          .setThinkingOverrideForModel(
            providerId: widget.provider.id,
            modelId: widget.model.id,
            spec: null,
          ),
    );
  }

  /// Tests the model as saved and shows the capabilities the test leaves it with.
  Future<void> _test() async {
    await _writes;
    if (!mounted) {
      return;
    }
    final found = await widget.onTest(_currentCapabilities());
    if (found == null || !mounted) {
      return;
    }
    setState(() {
      _applyCapabilities(found);
    });
  }

  void _onAction(_ModelCardAction action) {
    switch (action) {
      case _ModelCardAction.describeThinking:
        unawaited(_describeThinking());
      case _ModelCardAction.useCatalogThinking:
        _useCatalogThinking();
      case _ModelCardAction.restoreDefaults:
        // Changes still saving would otherwise land on top of the restored values.
        unawaited(
          _writes.then((_) {
            if (mounted) {
              widget.onRestoreDefaults();
            }
          }),
        );
      case _ModelCardAction.delete:
        widget.onDeleted();
    }
  }

  @override
  Widget build(BuildContext context) {
    final l10n = context.l10n;
    return LayoutBuilder(
      builder: (context, constraints) {
        final wide = constraints.maxWidth >= _wideLayoutWidth;
        final rows = <(String, Widget)>[
          (l10n.settingsModelCapabilities, _capabilityChips(l10n)),
          if (_builtinTools.isNotEmpty)
            (l10n.settingsModelBuiltinTools, _builtinToolChips(l10n)),
          (
            l10n.settingsModelThinking,
            _ModelThinkingControl(
              settings: _thinking,
              selected: _pendingLevel ?? _thinking.current,
              expand: !wide,
              onSelect: _setThinkingLevel,
              onDescribe: () => unawaited(_describeThinking()),
            ),
          ),
        ];
        final actions = _actions(l10n);
        final formLayout = wide
            ? _wideLayout(context, l10n, rows, actions)
            : _narrowLayout(l10n, rows, actions);
        return Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          mainAxisSize: MainAxisSize.min,
          children: <Widget>[
            formLayout,
            const SizedBox(height: 12),
            _RequestParameters(
              key: ValueKey(_parameterRevision),
              parameters: _parameters,
              onSave: _saveParameter,
            ),
            const SizedBox(height: 10),
            ModelCustomPricingSection(
              provider: widget.provider,
              model: widget.model,
              summary: widget.summary,
              clients: widget.clients,
              initialPricing: widget.initialConfig.pricing,
              pricingFromOverride: widget.initialConfig.pricingFromOverride,
              onSaved: widget.onSaved,
              onFailed: widget.onFailed,
            ),
          ],
        );
      },
    );
  }

  /// Labels in a column beside their controls, the actions closing the last row.
  Widget _wideLayout(
    BuildContext context,
    AppLocalizations l10n,
    List<(String, Widget)> rows,
    Widget actions,
  ) {
    final labelTop = (_settingsControlHeight(context) - 16) / 2;
    TableRow row(String label, Widget control, {bool last = false}) {
      final bottom = last ? 0.0 : 10.0;
      return TableRow(
        children: <Widget>[
          Padding(
            padding: EdgeInsetsDirectional.only(
              top: labelTop,
              end: 16,
              bottom: bottom,
            ),
            child: _SettingsRowLabel(label),
          ),
          Padding(
            padding: EdgeInsets.only(bottom: bottom),
            child: control,
          ),
        ],
      );
    }

    return Table(
      columnWidths: const <int, TableColumnWidth>{
        0: IntrinsicColumnWidth(),
        1: FlexColumnWidth(),
      },
      children: <TableRow>[
        for (final (label, control) in rows) row(label, control),
        row(
          l10n.settingsModelContext,
          Row(
            children: <Widget>[
              ..._contextFields(l10n, labelContext: false, expand: false),
              const Spacer(),
              actions,
            ],
          ),
          last: true,
        ),
      ],
    );
  }

  /// Each label above its control, the actions on a line of their own.
  Widget _narrowLayout(
    AppLocalizations l10n,
    List<(String, Widget)> rows,
    Widget actions,
  ) {
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      mainAxisSize: MainAxisSize.min,
      children: <Widget>[
        for (final (label, control) in rows) ...<Widget>[
          _SettingsRowLabel(label),
          const SizedBox(height: 6),
          control,
          const SizedBox(height: 12),
        ],
        Row(children: _contextFields(l10n, labelContext: true, expand: true)),
        const SizedBox(height: 10),
        Align(alignment: AlignmentDirectional.centerEnd, child: actions),
      ],
    );
  }

  List<Widget> _contextFields(
    AppLocalizations l10n, {
    required bool labelContext,
    required bool expand,
  }) {
    Widget field({
      required TextEditingController controller,
      required FocusNode focusNode,
      required String suffix,
      required bool invalid,
      required VoidCallback commit,
      required double width,
    }) {
      final input = _ModernNumberField(
        controller: controller,
        focusNode: focusNode,
        suffix: suffix,
        invalid: invalid,
        onSubmitted: (_) => commit(),
      );
      return expand
          ? Expanded(child: input)
          : SizedBox(width: width, child: input);
    }

    return <Widget>[
      if (labelContext) ...<Widget>[
        _SettingsRowLabel(l10n.settingsModelContext),
        const SizedBox(width: 8),
      ],
      field(
        controller: _contextController,
        focusNode: _contextFocus,
        suffix: 'K',
        invalid: _contextInvalid,
        commit: _commitContext,
        width: 96,
      ),
      const SizedBox(width: 16),
      Tooltip(
        message: l10n.settingsModelSummaryThresholdDescription,
        child: _SettingsRowLabel(l10n.settingsModelSummaryThreshold),
      ),
      const SizedBox(width: 8),
      field(
        controller: _summaryController,
        focusNode: _summaryFocus,
        suffix: '%',
        invalid: _summaryInvalid,
        commit: _commitSummary,
        width: 76,
      ),
    ];
  }

  Widget _capabilityChips(AppLocalizations l10n) {
    return Wrap(
      spacing: 6,
      runSpacing: 6,
      children: <Widget>[
        _CapabilityToggleChip(
          title: l10n.settingsModelCapabilityToolCall,
          tooltip: l10n.settingsModelToolCallDescription,
          icon: Icons.build_outlined,
          checked: _toolCall,
          onChanged: (value) => _changeCapabilities(() {
            _toolCall = value;
          }),
        ),
        _CapabilityToggleChip(
          title: l10n.settingsModelCapabilityImage,
          tooltip: l10n.settingsModelDirectImageDescription,
          icon: Icons.image_outlined,
          checked: _directImage,
          onChanged: (value) => _changeCapabilities(() {
            _directImage = value;
          }),
        ),
        _CapabilityToggleChip(
          title: l10n.settingsModelCapabilityAudio,
          tooltip: l10n.settingsModelDirectAudioDescription,
          icon: Icons.graphic_eq,
          checked: _directAudio,
          onChanged: (value) => _changeCapabilities(() {
            _directAudio = value;
          }),
        ),
        _CapabilityToggleChip(
          title: l10n.settingsModelCapabilityVideo,
          tooltip: l10n.settingsModelDirectVideoDescription,
          icon: Icons.videocam_outlined,
          checked: _directVideo,
          onChanged: (value) => _changeCapabilities(() {
            _directVideo = value;
          }),
        ),
        if (_supportsClaudePromptCache)
          SizedBox(
            width: 320,
            child: _PromptCacheSelector(
              value: _cachePolicy,
              onChanged: _setClaudeCache,
            ),
          ),
      ],
    );
  }

  Widget _builtinToolChips(AppLocalizations l10n) {
    return Wrap(
      spacing: 6,
      runSpacing: 6,
      children: <Widget>[
        for (var index = 0; index < _builtinTools.length; index++)
          _CapabilityToggleChip(
            title: _builtinTools[index].displayName,
            tooltip: _builtinToolSubtitle(l10n, _builtinTools[index]),
            icon: Icons.extension_outlined,
            checked: _builtinTools[index].enabled,
            onChanged: (value) => _setBuiltinToolEnabled(index, value),
          ),
      ],
    );
  }

  Widget _actions(AppLocalizations l10n) {
    final describedThinking =
        _thinking.source == core_proxy.ThinkingSpecSource.declared;
    return Row(
      mainAxisSize: MainAxisSize.min,
      children: <Widget>[
        _TestModelPillButton(
          testing: widget.testing,
          onPressed: widget.testing ? null : () => unawaited(_test()),
          label: l10n.settingsModelTestModel,
        ),
        const SizedBox(width: 2),
        _ModelCardMenu(
          canUseCatalogThinking: describedThinking,
          canRestoreDefaults:
              describedThinking || _modelHasSpecOverrides(widget.model),
          onSelected: _onAction,
        ),
      ],
    );
  }
}

/// The largest whole-thousand token value that still fits the signed token budget.
const int _maxContextKiloTokens = 2147483;

/// Displays an exact token window as the whole-thousand token value the field edits.
String _contextLengthInputText(int maxContextTokens) {
  return (maxContextTokens / 1000.0)
      .round()
      .clamp(1, _maxContextKiloTokens)
      .toString();
}

/// Height of the compact controls in a model's settings, roomier where people tap.
double _settingsControlHeight(BuildContext context) {
  return 36 + Theme.of(context).visualDensity.vertical * 4;
}

/// The name of one row of a model's settings.
class _SettingsRowLabel extends StatelessWidget {
  const _SettingsRowLabel(this.text);

  final String text;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    return Text(
      text,
      maxLines: 1,
      style: theme.textTheme.labelMedium?.copyWith(
        fontSize: 12,
        height: 16 / 12,
        fontWeight: OperitFontWeight.bold,
        color: theme.colorScheme.onSurfaceVariant,
      ),
    );
  }
}

/// The more-actions button of a model's settings.
class _ModelCardMenu extends StatelessWidget {
  const _ModelCardMenu({
    required this.canUseCatalogThinking,
    required this.canRestoreDefaults,
    required this.onSelected,
  });

  final bool canUseCatalogThinking;
  final bool canRestoreDefaults;
  final ValueChanged<_ModelCardAction> onSelected;

  @override
  Widget build(BuildContext context) {
    final l10n = context.l10n;
    final theme = Theme.of(context);
    final colorScheme = theme.colorScheme;
    PopupMenuItem<_ModelCardAction> item(
      _ModelCardAction action,
      IconData icon,
      String label, {
      bool destructive = false,
    }) {
      final color = destructive ? colorScheme.error : colorScheme.onSurface;
      return PopupMenuItem<_ModelCardAction>(
        value: action,
        height: 40,
        child: Row(
          children: <Widget>[
            Icon(
              icon,
              size: 17,
              color: destructive ? color : colorScheme.onSurfaceVariant,
            ),
            const SizedBox(width: 10),
            Text(
              label,
              style: theme.textTheme.bodyMedium?.copyWith(
                fontSize: 13,
                color: color,
              ),
            ),
          ],
        ),
      );
    }

    return OperitPopupMenuButton<_ModelCardAction>(
      tooltip: l10n.settingsModelMoreActions,
      position: PopupMenuPosition.under,
      padding: EdgeInsets.zero,
      // As small as the test button beside it, so the row keeps its height.
      style: IconButton.styleFrom(
        minimumSize: const Size(30, 30),
        padding: EdgeInsets.zero,
        tapTargetSize: MaterialTapTargetSize.shrinkWrap,
        visualDensity: VisualDensity.compact,
        shape: RoundedRectangleBorder(borderRadius: BorderRadius.circular(8)),
      ),
      icon: Icon(
        Icons.more_horiz_rounded,
        size: 18,
        color: colorScheme.onSurfaceVariant,
      ),
      onSelected: onSelected,
      itemBuilder: (context) => <PopupMenuEntry<_ModelCardAction>>[
        item(
          _ModelCardAction.describeThinking,
          Icons.psychology_outlined,
          l10n.settingsModelDescribeThinking,
        ),
        if (canUseCatalogThinking)
          item(
            _ModelCardAction.useCatalogThinking,
            Icons.undo_rounded,
            l10n.settingsModelThinkingUseCatalog,
          ),
        if (canRestoreDefaults)
          item(
            _ModelCardAction.restoreDefaults,
            Icons.restart_alt_rounded,
            l10n.settingsModelRestoreDefaults,
          ),
        const PopupMenuDivider(),
        item(
          _ModelCardAction.delete,
          Icons.delete_outline_rounded,
          l10n.settingsModelDeleteModel,
          destructive: true,
        ),
      ],
    );
  }
}

/// Returns whether the user set any pricing, context, capability, tool-format or thinking
/// value.
bool _modelHasSpecOverrides(core_proxy.ModelProfile model) {
  final capabilities = model.capabilitiesOverride;
  return model.pricingOverride != null ||
      model.contextOverride != null ||
      capabilities.directImage != null ||
      capabilities.directAudio != null ||
      capabilities.directVideo != null ||
      capabilities.toolCall != null ||
      model.requestOverride.supportsStructuredTools != null ||
      model.thinkingOverride != null;
}

/// A model's thinking: the levels it offers as one segmented control, or why it has none.
class _ModelThinkingControl extends StatelessWidget {
  const _ModelThinkingControl({
    required this.settings,
    required this.selected,
    required this.expand,
    required this.onSelect,
    required this.onDescribe,
  });

  final core_proxy.ModelThinkingSettings settings;

  /// The level shown as chosen, which runs ahead of [settings] while a change saves.
  final core_proxy.ThinkingLevel? selected;

  /// Whether the levels share the whole width rather than keep a compact size.
  final bool expand;
  final ValueChanged<core_proxy.ThinkingLevel> onSelect;
  final VoidCallback onDescribe;

  /// Explains the levels where that helps: who described them, or that the level carries
  /// over from the one set last.
  String? _hint(AppLocalizations l10n) {
    final lines = <String>[
      if (settings.source == core_proxy.ThinkingSpecSource.declared)
        l10n.settingsModelThinkingSourceDeclared,
      if (settings.source == core_proxy.ThinkingSpecSource.localRuntime)
        l10n.settingsModelThinkingSourceLocalRuntime,
      if (!settings.chosen) l10n.settingsModelThinkingCarried,
    ];
    return lines.isEmpty ? null : lines.join('\n');
  }

  /// Says why a model offers no levels.
  String _statusText(AppLocalizations l10n) {
    if (!settings.spec.supported) {
      return settings.source == core_proxy.ThinkingSpecSource.unknown
          ? l10n.settingsModelThinkingUnknown
          : l10n.settingsModelThinkingNotSupported;
    }
    if (thinkingAlwaysOn(settings.spec)) {
      return l10n.thinkingAlwaysOn;
    }
    return l10n.settingsModelThinkingNotAdjustable;
  }

  @override
  Widget build(BuildContext context) {
    final l10n = context.l10n;
    final theme = Theme.of(context);
    if (settings.levels.isEmpty) {
      return ConstrainedBox(
        constraints: BoxConstraints(minHeight: _settingsControlHeight(context)),
        child: Row(
          children: <Widget>[
            Flexible(
              child: Text(
                _statusText(l10n),
                style: theme.textTheme.bodySmall?.copyWith(
                  fontSize: 11.5,
                  color: theme.colorScheme.onSurfaceVariant,
                ),
              ),
            ),
            if (settings.source ==
                core_proxy.ThinkingSpecSource.unknown) ...<Widget>[
              const SizedBox(width: 4),
              TextButton(
                onPressed: onDescribe,
                style: TextButton.styleFrom(
                  visualDensity: VisualDensity.compact,
                  padding: const EdgeInsets.symmetric(horizontal: 8),
                  minimumSize: const Size(0, 28),
                  tapTargetSize: MaterialTapTargetSize.shrinkWrap,
                  textStyle: theme.textTheme.labelSmall?.copyWith(
                    fontWeight: OperitFontWeight.bold,
                  ),
                ),
                child: Text(l10n.settingsModelThinkingDescribe),
              ),
            ],
          ],
        ),
      );
    }
    final segments = _ThinkingSegments(
      levels: settings.levels,
      selected: selected,
      expand: expand,
      onSelect: onSelect,
    );
    final hint = _hint(l10n);
    return Align(
      alignment: AlignmentDirectional.centerStart,
      child: hint == null ? segments : Tooltip(message: hint, child: segments),
    );
  }
}

/// A model's thinking levels as one segmented control, the chosen one under a sliding thumb.
class _ThinkingSegments extends StatelessWidget {
  const _ThinkingSegments({
    required this.levels,
    required this.selected,
    required this.expand,
    required this.onSelect,
  });

  /// Widest a segment grows when the levels keep a compact size.
  static const double _compactSegmentWidth = 62;

  final List<core_proxy.ThinkingLevelOption> levels;
  final core_proxy.ThinkingLevel? selected;
  final bool expand;
  final ValueChanged<core_proxy.ThinkingLevel> onSelect;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final colorScheme = theme.colorScheme;
    final isDark = theme.brightness == Brightness.dark;
    final hasBudget = levels.any((option) => option.budgetTokens != null);
    final height = _settingsControlHeight(context) + (hasBudget ? 10 : 0);
    final index = levels.indexWhere((option) => option.level == selected);
    return LayoutBuilder(
      builder: (context, constraints) {
        final fitted = constraints.maxWidth / levels.length;
        final segmentWidth = expand || fitted < _compactSegmentWidth
            ? fitted
            : _compactSegmentWidth;
        return Container(
          width: segmentWidth * levels.length,
          height: height,
          decoration: BoxDecoration(
            color: isDark
                ? colorScheme.surfaceContainer.withValues(alpha: 0.6)
                : colorScheme.surfaceContainerHigh.withValues(alpha: 0.7),
            borderRadius: BorderRadius.circular(8),
          ),
          foregroundDecoration: BoxDecoration(
            borderRadius: BorderRadius.circular(8),
            border: Border.all(
              color: colorScheme.outlineVariant.withValues(
                alpha: isDark ? 0.35 : 0.55,
              ),
              width: 0.8,
            ),
          ),
          child: Stack(
            children: <Widget>[
              if (index >= 0)
                AnimatedPositioned(
                  duration: const Duration(milliseconds: 260),
                  curve: Curves.easeOutCubic,
                  left: index * segmentWidth + 2,
                  top: 2,
                  bottom: 2,
                  width: segmentWidth - 4,
                  child: DecoratedBox(
                    decoration: BoxDecoration(
                      color: Color.alphaBlend(
                        colorScheme.primary.withValues(
                          alpha: isDark ? 0.24 : 0.14,
                        ),
                        colorScheme.surface,
                      ),
                      borderRadius: BorderRadius.circular(6),
                      border: Border.all(
                        color: colorScheme.primary.withValues(
                          alpha: isDark ? 0.55 : 0.4,
                        ),
                        width: 0.8,
                      ),
                    ),
                  ),
                ),
              Row(
                children: <Widget>[
                  for (var i = 0; i < levels.length; i++)
                    _ThinkingSegment(
                      option: levels[i],
                      width: segmentWidth,
                      selected: i == index,
                      onTap: i == index
                          ? null
                          : () => onSelect(levels[i].level),
                    ),
                ],
              ),
            ],
          ),
        );
      },
    );
  }
}

/// One level of the segmented thinking control.
class _ThinkingSegment extends StatelessWidget {
  const _ThinkingSegment({
    required this.option,
    required this.width,
    required this.selected,
    required this.onTap,
  });

  final core_proxy.ThinkingLevelOption option;
  final double width;
  final bool selected;
  final VoidCallback? onTap;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final colorScheme = theme.colorScheme;
    final color = selected ? colorScheme.primary : colorScheme.onSurfaceVariant;
    final budget = option.budgetTokens;
    Widget segment = Semantics(
      button: true,
      selected: selected,
      child: SizedBox(
        width: width,
        child: Material(
          type: MaterialType.transparency,
          child: InkWell(
            onTap: onTap,
            borderRadius: BorderRadius.circular(6),
            child: Center(
              child: Column(
                mainAxisSize: MainAxisSize.min,
                children: <Widget>[
                  Text(
                    thinkingLevelName(option.level),
                    maxLines: 1,
                    softWrap: false,
                    overflow: TextOverflow.fade,
                    style: theme.textTheme.labelMedium?.copyWith(
                      fontSize: 11.5,
                      fontWeight: selected
                          ? OperitFontWeight.bold
                          : OperitFontWeight.medium,
                      color: color,
                    ),
                  ),
                  if (budget != null)
                    Text(
                      thinkingBudgetText(budget),
                      maxLines: 1,
                      style: theme.textTheme.labelSmall?.copyWith(
                        fontSize: 9.5,
                        color: color.withValues(alpha: 0.75),
                      ),
                    ),
                ],
              ),
            ),
          ),
        ),
      ),
    );
    if (budget != null) {
      segment = Tooltip(message: '$budget tokens', child: segment);
    }
    return segment;
  }
}

/// One thinking level to pick, styled like the capability chips beside it.
class _ThinkingLevelPill extends StatelessWidget {
  const _ThinkingLevelPill({
    required this.label,
    required this.detail,
    required this.tooltip,
    required this.selected,
    required this.onTap,
  });

  final String label;

  /// Secondary text after the label, such as a budget's token count.
  final String? detail;
  final String? tooltip;
  final bool selected;
  final VoidCallback? onTap;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final colorScheme = theme.colorScheme;
    final isDark = theme.brightness == Brightness.dark;
    final background = selected
        ? Color.alphaBlend(
            colorScheme.primary.withValues(alpha: isDark ? 0.22 : 0.12),
            colorScheme.surface,
          )
        : (isDark
              ? colorScheme.surfaceContainer.withValues(alpha: 0.25)
              : colorScheme.surfaceContainerLow);
    final border = selected
        ? colorScheme.primary.withValues(alpha: isDark ? 0.6 : 0.45)
        : colorScheme.outlineVariant.withValues(alpha: isDark ? 0.35 : 0.5);
    final textColor = selected
        ? colorScheme.primary
        : colorScheme.onSurfaceVariant;
    final pill = Material(
      color: background,
      shape: RoundedRectangleBorder(
        borderRadius: BorderRadius.circular(6),
        side: BorderSide(color: border, width: selected ? 1.0 : 0.6),
      ),
      clipBehavior: Clip.antiAlias,
      child: InkWell(
        onTap: onTap,
        child: AnimatedContainer(
          duration: const Duration(milliseconds: 180),
          curve: Curves.easeOutCubic,
          padding: const EdgeInsets.symmetric(horizontal: 10, vertical: 5),
          child: Row(
            mainAxisSize: MainAxisSize.min,
            children: <Widget>[
              Text(
                label,
                style: theme.textTheme.bodyMedium?.copyWith(
                  fontSize: 11.5,
                  fontWeight: selected
                      ? OperitFontWeight.bold
                      : OperitFontWeight.medium,
                  color: textColor,
                ),
              ),
              if (detail != null) ...<Widget>[
                const SizedBox(width: 4),
                Text(
                  detail!,
                  style: theme.textTheme.bodySmall?.copyWith(
                    fontSize: 10,
                    color: textColor.withValues(alpha: 0.7),
                  ),
                ),
              ],
            ],
          ),
        ),
      ),
    );
    return tooltip == null ? pill : Tooltip(message: tooltip!, child: pill);
  }
}

/// The kinds of thinking control a user can describe a model with.
enum _ThinkingKind { none, always, toggle, levels, budget }

/// Lets the user describe how a model thinks; returns `null` when cancelled.
class _ThinkingDescribeDialog extends StatefulWidget {
  const _ThinkingDescribeDialog({required this.initial});

  final core_proxy.ModelThinkingSpec initial;

  static Future<core_proxy.ModelThinkingSpec?> show({
    required BuildContext context,
    required core_proxy.ModelThinkingSpec initial,
  }) {
    return showOperitDialog<core_proxy.ModelThinkingSpec>(
      context: context,
      builder: (context) => _ThinkingDescribeDialog(initial: initial),
    );
  }

  @override
  State<_ThinkingDescribeDialog> createState() =>
      _ThinkingDescribeDialogState();
}

class _ThinkingDescribeDialogState extends State<_ThinkingDescribeDialog> {
  /// The graded levels a user can pick, weakest first.
  static const List<core_proxy.ThinkingLevel> _gradedLevels =
      <core_proxy.ThinkingLevel>[
        core_proxy.ThinkingLevel.minimal,
        core_proxy.ThinkingLevel.low,
        core_proxy.ThinkingLevel.medium,
        core_proxy.ThinkingLevel.high,
        core_proxy.ThinkingLevel.xhigh,
        core_proxy.ThinkingLevel.max,
      ];

  late _ThinkingKind _kind;
  late Set<core_proxy.ThinkingLevel> _levels;
  late bool _canTurnOff;
  late final TextEditingController _budgetMin;
  late final TextEditingController _budgetMax;
  bool _showLevelsRequired = false;

  @override
  void initState() {
    super.initState();
    final spec = widget.initial;
    final graded = spec.efforts
        .where((level) => level != core_proxy.ThinkingLevel.off)
        .toSet();
    _kind = !spec.supported
        ? _ThinkingKind.none
        : graded.isNotEmpty
        ? _ThinkingKind.levels
        : spec.budget != null
        ? _ThinkingKind.budget
        : spec.toggle
        ? _ThinkingKind.toggle
        : _ThinkingKind.always;
    _levels = graded;
    _canTurnOff =
        spec.toggle || spec.efforts.contains(core_proxy.ThinkingLevel.off);
    _budgetMin = TextEditingController(
      text: spec.budget?.min?.toString() ?? '',
    );
    _budgetMax = TextEditingController(
      text: spec.budget?.max?.toString() ?? '',
    );
  }

  @override
  void dispose() {
    _budgetMin.dispose();
    _budgetMax.dispose();
    super.dispose();
  }

  void _save() {
    final spec = switch (_kind) {
      _ThinkingKind.none => const core_proxy.ModelThinkingSpec(
        supported: false,
        toggle: false,
        efforts: <core_proxy.ThinkingLevel>[],
        budget: null,
      ),
      _ThinkingKind.always => const core_proxy.ModelThinkingSpec(
        supported: true,
        toggle: false,
        efforts: <core_proxy.ThinkingLevel>[],
        budget: null,
      ),
      _ThinkingKind.toggle => const core_proxy.ModelThinkingSpec(
        supported: true,
        toggle: true,
        efforts: <core_proxy.ThinkingLevel>[],
        budget: null,
      ),
      // "Can be turned off" is both a switch and effort `none`, so every API can
      // spell it in the field it reads.
      _ThinkingKind.levels => core_proxy.ModelThinkingSpec(
        supported: true,
        toggle: _canTurnOff,
        efforts: <core_proxy.ThinkingLevel>[
          if (_canTurnOff) core_proxy.ThinkingLevel.off,
          ..._gradedLevels.where(_levels.contains),
        ],
        budget: null,
      ),
      _ThinkingKind.budget => core_proxy.ModelThinkingSpec(
        supported: true,
        toggle: _canTurnOff,
        efforts: const <core_proxy.ThinkingLevel>[],
        budget: core_proxy.ThinkingBudgetRange(
          min: int.tryParse(_budgetMin.text.trim()),
          max: int.tryParse(_budgetMax.text.trim()),
        ),
      ),
    };
    if (_kind == _ThinkingKind.levels && _levels.isEmpty) {
      setState(() => _showLevelsRequired = true);
      return;
    }
    Navigator.of(context).pop(spec);
  }

  String _kindLabel(AppLocalizations l10n, _ThinkingKind kind) {
    return switch (kind) {
      _ThinkingKind.none => l10n.settingsModelThinkingKindNone,
      _ThinkingKind.always => l10n.settingsModelThinkingKindAlways,
      _ThinkingKind.toggle => l10n.settingsModelThinkingKindSwitch,
      _ThinkingKind.levels => l10n.settingsModelThinkingKindLevels,
      _ThinkingKind.budget => l10n.settingsModelThinkingKindBudget,
    };
  }

  @override
  Widget build(BuildContext context) {
    final l10n = context.l10n;
    final theme = Theme.of(context);
    final colorScheme = theme.colorScheme;
    return AlertDialog(
      title: Text(l10n.settingsModelThinkingDescribeTitle),
      content: SizedBox(
        width: 420,
        child: SingleChildScrollView(
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            mainAxisSize: MainAxisSize.min,
            children: <Widget>[
              for (final kind in _ThinkingKind.values)
                _ThinkingKindOption(
                  label: _kindLabel(l10n, kind),
                  selected: _kind == kind,
                  onTap: () => setState(() {
                    _kind = kind;
                    _showLevelsRequired = false;
                  }),
                ),
              AnimatedSize(
                duration: const Duration(milliseconds: 200),
                curve: Curves.easeOutCubic,
                alignment: Alignment.topCenter,
                child: switch (_kind) {
                  _ThinkingKind.levels => Padding(
                    padding: const EdgeInsets.fromLTRB(32, 6, 0, 0),
                    child: Column(
                      crossAxisAlignment: CrossAxisAlignment.start,
                      mainAxisSize: MainAxisSize.min,
                      children: <Widget>[
                        Wrap(
                          spacing: 6,
                          runSpacing: 6,
                          children: <Widget>[
                            for (final level in _gradedLevels)
                              _ThinkingLevelPill(
                                label: thinkingLevelName(level),
                                detail: null,
                                tooltip: null,
                                selected: _levels.contains(level),
                                onTap: () => setState(() {
                                  _showLevelsRequired = false;
                                  if (!_levels.remove(level)) {
                                    _levels.add(level);
                                  }
                                }),
                              ),
                          ],
                        ),
                        if (_showLevelsRequired) ...<Widget>[
                          const SizedBox(height: 6),
                          Text(
                            l10n.settingsModelThinkingLevelsRequired,
                            style: theme.textTheme.bodySmall?.copyWith(
                              color: colorScheme.error,
                            ),
                          ),
                        ],
                        _ThinkingTurnOffSwitch(
                          label: l10n.settingsModelThinkingCanTurnOff,
                          value: _canTurnOff,
                          onChanged: (value) =>
                              setState(() => _canTurnOff = value),
                        ),
                      ],
                    ),
                  ),
                  _ThinkingKind.budget => Padding(
                    padding: const EdgeInsets.fromLTRB(32, 6, 0, 0),
                    child: Column(
                      crossAxisAlignment: CrossAxisAlignment.stretch,
                      mainAxisSize: MainAxisSize.min,
                      children: <Widget>[
                        Row(
                          children: <Widget>[
                            Expanded(
                              child: _ThinkingBudgetField(
                                controller: _budgetMin,
                                label: l10n.settingsModelThinkingBudgetMin,
                              ),
                            ),
                            const SizedBox(width: 10),
                            Expanded(
                              child: _ThinkingBudgetField(
                                controller: _budgetMax,
                                label: l10n.settingsModelThinkingBudgetMax,
                              ),
                            ),
                          ],
                        ),
                        _ThinkingTurnOffSwitch(
                          label: l10n.settingsModelThinkingCanTurnOff,
                          value: _canTurnOff,
                          onChanged: (value) =>
                              setState(() => _canTurnOff = value),
                        ),
                      ],
                    ),
                  ),
                  _ => const SizedBox(width: double.infinity),
                },
              ),
            ],
          ),
        ),
      ),
      actions: <Widget>[
        TextButton(
          onPressed: () => Navigator.of(context).pop(),
          child: Text(l10n.cancel),
        ),
        FilledButton(onPressed: _save, child: Text(l10n.save)),
      ],
    );
  }
}

/// One kind of thinking control in the describe dialog, picked like a radio button.
class _ThinkingKindOption extends StatelessWidget {
  const _ThinkingKindOption({
    required this.label,
    required this.selected,
    required this.onTap,
  });

  final String label;
  final bool selected;
  final VoidCallback onTap;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final colorScheme = theme.colorScheme;
    return InkWell(
      borderRadius: BorderRadius.circular(8),
      onTap: onTap,
      child: Padding(
        padding: const EdgeInsets.symmetric(horizontal: 4, vertical: 8),
        child: Row(
          children: <Widget>[
            AnimatedSwitcher(
              duration: const Duration(milliseconds: 160),
              child: Icon(
                selected
                    ? Icons.radio_button_checked
                    : Icons.radio_button_unchecked,
                key: ValueKey<bool>(selected),
                size: 20,
                color: selected
                    ? colorScheme.primary
                    : colorScheme.onSurfaceVariant,
              ),
            ),
            const SizedBox(width: 10),
            Expanded(
              child: Text(
                label,
                style: theme.textTheme.bodyMedium?.copyWith(
                  fontWeight: selected
                      ? OperitFontWeight.bold
                      : OperitFontWeight.regular,
                ),
              ),
            ),
          ],
        ),
      ),
    );
  }
}

/// The "can be turned off" switch under a graded or budget description.
class _ThinkingTurnOffSwitch extends StatelessWidget {
  const _ThinkingTurnOffSwitch({
    required this.label,
    required this.value,
    required this.onChanged,
  });

  final String label;
  final bool value;
  final ValueChanged<bool> onChanged;

  @override
  Widget build(BuildContext context) {
    return Padding(
      padding: const EdgeInsets.only(top: 6),
      child: Row(
        children: <Widget>[
          Expanded(
            child: Text(label, style: Theme.of(context).textTheme.bodySmall),
          ),
          Switch(value: value, onChanged: onChanged),
        ],
      ),
    );
  }
}

/// A token count field of a budget description; empty leaves the bound unknown.
class _ThinkingBudgetField extends StatelessWidget {
  const _ThinkingBudgetField({required this.controller, required this.label});

  final TextEditingController controller;
  final String label;

  @override
  Widget build(BuildContext context) {
    return TextField(
      controller: controller,
      keyboardType: TextInputType.number,
      inputFormatters: <TextInputFormatter>[
        FilteringTextInputFormatter.digitsOnly,
      ],
      decoration: InputDecoration(
        labelText: label,
        isDense: true,
        border: const OutlineInputBorder(),
      ),
    );
  }
}

/// A switch shaped as a chip: filled and tinted when on, quiet when off.
class _CapabilityToggleChip extends StatelessWidget {
  const _CapabilityToggleChip({
    required this.title,
    required this.tooltip,
    required this.checked,
    required this.onChanged,
    required this.icon,
  });

  final String title;
  final String tooltip;
  final bool checked;
  final ValueChanged<bool> onChanged;
  final IconData icon;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final colorScheme = theme.colorScheme;
    final isDark = theme.brightness == Brightness.dark;
    final background = checked
        ? Color.alphaBlend(
            colorScheme.primary.withValues(alpha: isDark ? 0.18 : 0.10),
            colorScheme.surface,
          )
        : (isDark
              ? colorScheme.surfaceContainer.withValues(alpha: 0.25)
              : colorScheme.surfaceContainerLow);
    final border = checked
        ? colorScheme.primary.withValues(alpha: isDark ? 0.5 : 0.38)
        : colorScheme.outlineVariant.withValues(alpha: isDark ? 0.35 : 0.5);
    final foreground = checked
        ? colorScheme.primary
        : colorScheme.onSurfaceVariant;
    return Tooltip(
      message: tooltip,
      child: Semantics(
        toggled: checked,
        child: AnimatedContainer(
          duration: const Duration(milliseconds: 180),
          curve: Curves.easeOutCubic,
          height: _settingsControlHeight(context),
          decoration: ShapeDecoration(
            color: background,
            shape: RoundedRectangleBorder(
              borderRadius: BorderRadius.circular(7),
              side: BorderSide(color: border, width: checked ? 0.9 : 0.6),
            ),
          ),
          child: Material(
            type: MaterialType.transparency,
            child: InkWell(
              onTap: () => onChanged(!checked),
              borderRadius: BorderRadius.circular(7),
              child: Padding(
                padding: const EdgeInsets.symmetric(horizontal: 10),
                child: Row(
                  mainAxisSize: MainAxisSize.min,
                  children: <Widget>[
                    Icon(icon, size: 14, color: foreground),
                    const SizedBox(width: 6),
                    Text(
                      title,
                      style: theme.textTheme.bodyMedium?.copyWith(
                        fontSize: 12,
                        fontWeight: checked
                            ? OperitFontWeight.bold
                            : OperitFontWeight.medium,
                        color: checked
                            ? colorScheme.onSurface
                            : colorScheme.onSurfaceVariant,
                      ),
                    ),
                  ],
                ),
              ),
            ),
          ),
        ),
      ),
    );
  }
}

class _ModernNumberField extends StatelessWidget {
  const _ModernNumberField({
    required this.controller,
    required this.suffix,
    this.focusNode,
    this.hint,
    this.keyboardType = TextInputType.number,
    this.invalid = false,
    this.onSubmitted,
  });

  final TextEditingController controller;
  final String suffix;
  final String? hint;
  final TextInputType keyboardType;
  final FocusNode? focusNode;

  /// Whether the entry is not a value the field takes; the border turns red.
  final bool invalid;
  final ValueChanged<String>? onSubmitted;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final colorScheme = theme.colorScheme;
    final isDark = theme.brightness == Brightness.dark;
    OutlineInputBorder border(Color color, double width) {
      return OutlineInputBorder(
        borderRadius: BorderRadius.circular(6),
        borderSide: BorderSide(color: color, width: width),
      );
    }

    final idle = border(
      invalid
          ? colorScheme.error
          : colorScheme.outline.withValues(alpha: isDark ? 0.4 : 0.55),
      1.0,
    );
    final focused = border(
      invalid ? colorScheme.error : colorScheme.primary,
      1.3,
    );
    // Even padding centers the digits in the same height as the chips beside them.
    final verticalPadding = (_settingsControlHeight(context) - 18) / 2;
    return TextField(
      controller: controller,
      focusNode: focusNode,
      style: theme.textTheme.bodyMedium?.copyWith(
        fontWeight: OperitFontWeight.bold,
        fontSize: 12.5,
        height: 18 / 12.5,
        color: colorScheme.onSurface,
      ),
      keyboardType: keyboardType,
      textInputAction: TextInputAction.done,
      onSubmitted: onSubmitted,
      decoration: InputDecoration(
        isDense: true,
        filled: true,
        fillColor: isDark
            ? colorScheme.surfaceContainer
            : colorScheme.surfaceContainerLow,
        contentPadding: EdgeInsets.symmetric(
          horizontal: 10,
          vertical: verticalPadding,
        ),
        hintText: hint,
        suffixText: suffix,
        suffixStyle: theme.textTheme.labelSmall?.copyWith(
          color: colorScheme.onSurfaceVariant,
          fontWeight: OperitFontWeight.bold,
          fontSize: 10.5,
        ),
        enabledBorder: idle,
        focusedBorder: focused,
        disabledBorder: border(
          colorScheme.outlineVariant.withValues(alpha: isDark ? 0.2 : 0.35),
          0.8,
        ),
      ),
    );
  }
}

class _TestModelPillButton extends StatelessWidget {
  const _TestModelPillButton({
    required this.testing,
    required this.onPressed,
    required this.label,
  });

  final bool testing;
  final VoidCallback? onPressed;
  final String label;

  @override
  Widget build(BuildContext context) {
    final colorScheme = Theme.of(context).colorScheme;
    final isDark = Theme.of(context).brightness == Brightness.dark;

    return Material(
      color: colorScheme.primary.withValues(alpha: isDark ? 0.12 : 0.06),
      shape: StadiumBorder(
        side: BorderSide(
          color: colorScheme.primary.withValues(alpha: isDark ? 0.28 : 0.32),
          width: 0.8,
        ),
      ),
      clipBehavior: Clip.antiAlias,
      child: InkWell(
        onTap: onPressed,
        child: Padding(
          padding: const EdgeInsets.symmetric(horizontal: 9, vertical: 4.5),
          child: Row(
            mainAxisSize: MainAxisSize.min,
            children: <Widget>[
              if (testing)
                const SizedBox.square(
                  dimension: 12,
                  child: Center(child: M3LoadingIndicator(size: 12)),
                )
              else
                Icon(
                  Icons.speed_rounded,
                  size: 13.5,
                  color: colorScheme.primary,
                ),
              const SizedBox(width: 4.5),
              Text(
                label,
                style: Theme.of(context).textTheme.labelSmall?.copyWith(
                  fontWeight: OperitFontWeight.bold,
                  color: colorScheme.primary,
                  fontSize: 11,
                ),
              ),
            ],
          ),
        ),
      ),
    );
  }
}

enum _CapsuleTint { neutral, primary, free }

/// The multiple of the plan's credits a listed model costs, `null` when the list says none.
double? _creditRateOf(core_proxy.ModelProfile? model) =>
    model?.listed?.creditRate;

/// Whether the provider's list says the plan serves this model free (a 0× credit rate).
bool _isFreeModel(core_proxy.ModelProfile? model) => _creditRateOf(model) == 0;

String _rateLabel(double rate) =>
    rate < 0.01 ? '<0.01×' : '${rate.toStringAsFixed(2)}×';

class _ModelCapabilityCapsules extends StatelessWidget {
  const _ModelCapabilityCapsules({
    required this.capabilities,
    this.contextLengthLabel,
    required this.modelId,
    required this.listedName,
    this.model,
  });

  final core_proxy.ModelCapabilities? capabilities;
  final String? contextLengthLabel;
  final String modelId;
  final String? listedName;

  /// The configured model, whose listed facts say whether the plan serves it free and at what rate.
  final core_proxy.ModelProfile? model;

  /// Shows model identity and capabilities in a single wrapping row.
  @override
  Widget build(BuildContext context) {
    final l10n = context.l10n;

    final creditRate = _creditRateOf(model);
    final capsules = <Widget>[
      if (modelIdPrefix(modelId, listedName: listedName) case final prefix?)
        _CapabilityCapsule(label: prefix, tooltip: modelId),
      if (_isFreeModel(model))
        _CapabilityCapsule(
          label: l10n.settingsModelFreeBadge,
          tooltip: l10n.settingsModelFreePlan,
          tint: _CapsuleTint.free,
        )
      else if (creditRate != null)
        _CapabilityCapsule(
          key: ValueKey('model-rate-${model?.id}'),
          label: _rateLabel(creditRate),
          tooltip: l10n.settingsModelCreditRate(creditRate.toStringAsFixed(2)),
          tint: _CapsuleTint.neutral,
        ),
      if (model?.custom == true)
        _CapabilityCapsule(
          label: l10n.settingsModelCustomBadge,
          tooltip: l10n.settingsModelCustomModel,
          tint: _CapsuleTint.neutral,
        ),
      if (contextLengthLabel != null)
        _CapabilityCapsule(
          label: contextLengthLabel!,
          tooltip: l10n.settingsModelContextLengthValue(contextLengthLabel!),
          tint: _CapsuleTint.neutral,
        ),
      if (capabilities?.toolCall == true)
        _CapabilityCapsule(
          label: l10n.settingsModelCapabilityToolCall,
          tooltip: l10n.settingsModelToolCall,
          tint: _CapsuleTint.primary,
        ),
      if (capabilities?.directImage == true)
        _CapabilityCapsule(
          label: l10n.settingsModelCapabilityImage,
          tooltip: l10n.settingsModelDirectImage,
          tint: _CapsuleTint.primary,
        ),
      if (capabilities?.directAudio == true)
        _CapabilityCapsule(
          label: l10n.settingsModelCapabilityAudio,
          tooltip: l10n.settingsModelDirectAudio,
          tint: _CapsuleTint.primary,
        ),
      if (capabilities?.directVideo == true)
        _CapabilityCapsule(
          label: l10n.settingsModelCapabilityVideo,
          tooltip: l10n.settingsModelDirectVideo,
          tint: _CapsuleTint.primary,
        ),
    ];

    if (capsules.isEmpty) {
      return const SizedBox.shrink();
    }

    return Padding(
      padding: EdgeInsets.only(top: model == null ? 2 : 6),
      child: Wrap(spacing: 5, runSpacing: 3, children: capsules),
    );
  }
}

class _CapabilityCapsule extends StatelessWidget {
  const _CapabilityCapsule({
    super.key,
    required this.label,
    required this.tooltip,
    this.tint = _CapsuleTint.neutral,
  });

  final String label;
  final String tooltip;
  final _CapsuleTint tint;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final colorScheme = theme.colorScheme;
    final isDark = theme.brightness == Brightness.dark;

    final (Color bgColor, Color textColor, Color borderColor) = switch (tint) {
      _CapsuleTint.primary => (
        Color.alphaBlend(
          colorScheme.primary.withValues(alpha: isDark ? 0.20 : 0.10),
          colorScheme.surfaceContainerHigh,
        ),
        colorScheme.onSurfaceVariant,
        colorScheme.primary.withValues(alpha: isDark ? 0.48 : 0.38),
      ),
      _CapsuleTint.neutral => (
        isDark
            ? colorScheme.surfaceContainerHigh
            : colorScheme.surfaceContainerHighest,
        colorScheme.onSurfaceVariant,
        colorScheme.outlineVariant.withValues(alpha: isDark ? 0.6 : 0.8),
      ),
      _CapsuleTint.free => (
        const Color(0xFF10B981).withValues(alpha: isDark ? 0.26 : 0.16),
        isDark ? const Color(0xFF6EE7B7) : const Color(0xFF047857),
        const Color(0xFF10B981).withValues(alpha: isDark ? 0.6 : 0.45),
      ),
    };

    return Tooltip(
      message: tooltip,
      child: Container(
        padding: const EdgeInsets.symmetric(horizontal: 6, vertical: 1.5),
        decoration: ShapeDecoration(
          color: bgColor,
          shape: StadiumBorder(
            side: BorderSide(color: borderColor, width: 0.6),
          ),
        ),
        child: Text(
          label,
          style: theme.textTheme.labelSmall?.copyWith(
            fontSize: 10,
            fontWeight: OperitFontWeight.bold,
            color: textColor,
            height: 1.2,
          ),
        ),
      ),
    );
  }
}

class _FunctionMappingGroups extends StatefulWidget {
  const _FunctionMappingGroups({
    required this.data,
    required this.clients,
    required this.onSelectFunction,
    required this.onFollowAll,
  });

  final ModelSettingsData data;
  final GeneratedCoreProxyClients clients;
  final Future<void> Function(
    core_proxy.FunctionType functionType,
    ModelSettingsData data,
  )
  onSelectFunction;
  final Future<void> Function() onFollowAll;

  @override
  State<_FunctionMappingGroups> createState() => _FunctionMappingGroupsState();
}

class _FunctionMappingGroupsState extends State<_FunctionMappingGroups> {
  bool _showAdvanced = false;

  static const List<core_proxy.FunctionType> _coreTypes =
      <core_proxy.FunctionType>[
        core_proxy.FunctionType.chat,
        core_proxy.FunctionType.titleGeneration,
        core_proxy.FunctionType.summary,
        core_proxy.FunctionType.memory,
        core_proxy.FunctionType.roleResponsePlanner,
      ];

  static const List<core_proxy.FunctionType> _advancedTypes =
      <core_proxy.FunctionType>[
        core_proxy.FunctionType.uiController,
        core_proxy.FunctionType.translation,
        core_proxy.FunctionType.grep,
        core_proxy.FunctionType.imageRecognition,
        core_proxy.FunctionType.audioRecognition,
        core_proxy.FunctionType.videoRecognition,
      ];

  @override
  Widget build(BuildContext context) {
    final l10n = context.l10n;
    final colorScheme = Theme.of(context).colorScheme;
    final followingCount = widget.data.functionBindings.entries
        .where(
          (entry) =>
              entry.key != core_proxy.FunctionType.chat &&
              entry.value.followsChat,
        )
        .length;
    final totalNonChat = _coreTypes.length - 1 + _advancedTypes.length;
    final customAdvancedCount = _advancedTypes
        .where((t) => !(widget.data.functionBindings[t]?.followsChat ?? true))
        .length;

    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: <Widget>[
        Padding(
          padding: const EdgeInsets.only(bottom: 4),
          child: Row(
            children: <Widget>[
              Container(
                padding: const EdgeInsets.symmetric(horizontal: 8, vertical: 3),
                decoration: ShapeDecoration(
                  color: colorScheme.surfaceContainerHighest.withValues(
                    alpha: 0.5,
                  ),
                  shape: const StadiumBorder(),
                ),
                child: Text(
                  l10n.settingsModelFollowingMainCount(
                    followingCount,
                    totalNonChat,
                  ),
                  style: Theme.of(context).textTheme.labelSmall?.copyWith(
                    color: colorScheme.onSurfaceVariant,
                    fontWeight: OperitFontWeight.bold,
                  ),
                ),
              ),
              const Spacer(),
              TextButton.icon(
                onPressed: widget.onFollowAll,
                style: SettingsControlStyles.sectionTextButton(),
                icon: const Icon(Icons.link, size: 16),
                label: Text(l10n.settingsModelFunctionFollowChatAll),
              ),
            ],
          ),
        ),
        for (final functionType in _coreTypes)
          _FunctionMappingRow(
            functionType: functionType,
            clients: widget.clients,
            pluginPackageName: ProviderLogo.pluginPackageOf(
              widget.data
                  .summaryForBinding(
                    _resolveFunctionBinding(widget.data, functionType),
                  )
                  ?.providerTypeId,
            ),
            displayBinding: _resolveFunctionBinding(widget.data, functionType),
            followsChat:
                functionType != core_proxy.FunctionType.chat &&
                (widget.data.functionBindings[functionType]?.followsChat ??
                    false),
            summary: widget.data.summaryForBinding(
              _resolveFunctionBinding(widget.data, functionType),
            ),
            onSelect: () => widget.onSelectFunction(functionType, widget.data),
          ),
        const SizedBox(height: 4),
        Material(
          color: colorScheme.surfaceContainerHighest.withValues(alpha: 0.22),
          borderRadius: BorderRadius.circular(8),
          child: InkWell(
            borderRadius: BorderRadius.circular(8),
            onTap: () => setState(() => _showAdvanced = !_showAdvanced),
            child: Padding(
              padding: const EdgeInsets.symmetric(horizontal: 10, vertical: 7),
              child: Row(
                children: <Widget>[
                  Icon(
                    _showAdvanced
                        ? Icons.keyboard_arrow_up
                        : Icons.keyboard_arrow_down,
                    size: 18,
                    color: colorScheme.onSurfaceVariant,
                  ),
                  const SizedBox(width: 6),
                  Text(
                    l10n.settingsModelAdvancedConfigurations(
                      _advancedTypes.length,
                    ),
                    style: Theme.of(context).textTheme.bodySmall?.copyWith(
                      color: colorScheme.onSurfaceVariant,
                      fontWeight: OperitFontWeight.bold,
                    ),
                  ),
                  if (customAdvancedCount > 0) ...<Widget>[
                    const SizedBox(width: 8),
                    Container(
                      padding: const EdgeInsets.symmetric(
                        horizontal: 6,
                        vertical: 1,
                      ),
                      decoration: ShapeDecoration(
                        color: colorScheme.primaryContainer.withValues(
                          alpha: 0.6,
                        ),
                        shape: const StadiumBorder(),
                      ),
                      child: Text(
                        l10n.settingsModelIndependentConfigurations(
                          customAdvancedCount,
                        ),
                        style: Theme.of(context).textTheme.labelSmall?.copyWith(
                          color: colorScheme.primary,
                          fontSize: 10,
                          fontWeight: OperitFontWeight.bold,
                        ),
                      ),
                    ),
                  ],
                  const Spacer(),
                ],
              ),
            ),
          ),
        ),
        if (_showAdvanced) ...<Widget>[
          const SizedBox(height: 2),
          for (final functionType in _advancedTypes)
            _FunctionMappingRow(
              functionType: functionType,
              clients: widget.clients,
              pluginPackageName: ProviderLogo.pluginPackageOf(
                widget.data
                    .summaryForBinding(
                      _resolveFunctionBinding(widget.data, functionType),
                    )
                    ?.providerTypeId,
              ),
              displayBinding: _resolveFunctionBinding(
                widget.data,
                functionType,
              ),
              followsChat:
                  widget.data.functionBindings[functionType]?.followsChat ??
                  false,
              summary: widget.data.summaryForBinding(
                _resolveFunctionBinding(widget.data, functionType),
              ),
              onSelect: () =>
                  widget.onSelectFunction(functionType, widget.data),
            ),
        ],
      ],
    );
  }
}

class _FunctionMappingRow extends StatelessWidget {
  const _FunctionMappingRow({
    required this.functionType,
    required this.clients,
    required this.pluginPackageName,
    required this.displayBinding,
    required this.followsChat,
    required this.summary,
    required this.onSelect,
  });

  final core_proxy.FunctionType functionType;
  final GeneratedCoreProxyClients clients;
  final String? pluginPackageName;
  final core_proxy.FunctionModelBinding displayBinding;
  final bool followsChat;
  final core_proxy.ProviderModelSummary? summary;
  final VoidCallback onSelect;

  @override
  Widget build(BuildContext context) {
    final l10n = context.l10n;
    final colorScheme = Theme.of(context).colorScheme;
    final warning = summary == null
        ? l10n.settingsModelFunctionMappingsMissing(
            displayBinding.providerId,
            displayBinding.modelId,
          )
        : _functionMappingWarning(l10n, functionType, summary!);
    final bindingText = l10n.settingsModelFunctionMappingsCurrent(
      summary?.providerName ?? displayBinding.providerId,
      modelDisplayName(displayBinding.modelId, listedName: summary?.listedName),
    );
    final description = _functionTypeDescription(l10n, functionType);

    return Tooltip(
      message: description,
      waitDuration: const Duration(milliseconds: 500),
      child: Material(
        type: MaterialType.transparency,
        child: InkWell(
          onTap: onSelect,
          borderRadius: BorderRadius.circular(8),
          child: Padding(
            padding: const EdgeInsets.symmetric(horizontal: 8, vertical: 6),
            child: Row(
              children: <Widget>[
                Expanded(
                  child: Column(
                    crossAxisAlignment: CrossAxisAlignment.start,
                    mainAxisSize: MainAxisSize.min,
                    children: <Widget>[
                      Row(
                        children: <Widget>[
                          Flexible(
                            child: Text(
                              _functionTypeTitle(l10n, functionType),
                              maxLines: 1,
                              overflow: TextOverflow.ellipsis,
                              style: Theme.of(context).textTheme.bodyMedium
                                  ?.copyWith(fontWeight: OperitFontWeight.bold),
                            ),
                          ),
                          if (followsChat) ...<Widget>[
                            const SizedBox(width: 6),
                            const _FollowChatBadge(),
                          ],
                        ],
                      ),
                      const SizedBox(height: 2),
                      Row(
                        children: <Widget>[
                          ProviderLogo(
                            providerTypeId: summary?.providerTypeId ?? '',
                            fallbackName:
                                summary?.providerName ??
                                displayBinding.providerId,
                            size: 16,
                            contentScale: 0.72,
                            clients: clients,
                            pluginPackageName: pluginPackageName,
                          ),
                          const SizedBox(width: 6),
                          Flexible(
                            child: Text(
                              bindingText,
                              maxLines: 1,
                              overflow: TextOverflow.ellipsis,
                              style: Theme.of(context).textTheme.bodySmall
                                  ?.copyWith(
                                    color: summary == null
                                        ? colorScheme.error
                                        : colorScheme.onSurfaceVariant,
                                  ),
                            ),
                          ),
                          if (warning != null) ...<Widget>[
                            const SizedBox(width: 6),
                            Icon(
                              Icons.warning_amber_outlined,
                              size: 13,
                              color: colorScheme.error,
                            ),
                            const SizedBox(width: 3),
                            Flexible(
                              child: Text(
                                warning,
                                maxLines: 1,
                                overflow: TextOverflow.ellipsis,
                                style: Theme.of(context).textTheme.labelSmall
                                    ?.copyWith(color: colorScheme.error),
                              ),
                            ),
                          ],
                        ],
                      ),
                    ],
                  ),
                ),
                const SizedBox(width: 6),
                Icon(
                  Icons.chevron_right,
                  size: 18,
                  color: colorScheme.onSurfaceVariant.withValues(alpha: 0.5),
                ),
              ],
            ),
          ),
        ),
      ),
    );
  }
}

class _FollowChatBadge extends StatelessWidget {
  const _FollowChatBadge();

  @override
  Widget build(BuildContext context) {
    final l10n = context.l10n;
    final colorScheme = Theme.of(context).colorScheme;
    return Container(
      padding: const EdgeInsets.symmetric(horizontal: 6, vertical: 1),
      decoration: ShapeDecoration(
        color: colorScheme.primaryContainer.withValues(alpha: 0.45),
        shape: const StadiumBorder(),
      ),
      child: Row(
        mainAxisSize: MainAxisSize.min,
        children: <Widget>[
          Icon(Icons.link, size: 10, color: colorScheme.primary),
          const SizedBox(width: 3),
          Text(
            l10n.settingsModelFunctionFollowChat,
            style: Theme.of(context).textTheme.labelSmall?.copyWith(
              color: colorScheme.primary,
              fontSize: 10,
              fontWeight: OperitFontWeight.bold,
            ),
          ),
        ],
      ),
    );
  }
}

core_proxy.FunctionModelBinding _resolveFunctionBinding(
  ModelSettingsData data,
  core_proxy.FunctionType functionType,
) {
  final binding = data.functionBindings[functionType]!;
  if (binding.followsChat && functionType != core_proxy.FunctionType.chat) {
    return data.chatBinding;
  }
  return binding;
}

sealed class _FunctionModelSelectionResult {
  const _FunctionModelSelectionResult();
}

class _FunctionModelSelection extends _FunctionModelSelectionResult {
  const _FunctionModelSelection({
    required this.providerId,
    required this.modelId,
  });

  final String providerId;
  final String modelId;
}

class _FunctionModelFollowChat extends _FunctionModelSelectionResult {
  const _FunctionModelFollowChat();
}

class _ProviderModelGroupEntry {
  const _ProviderModelGroupEntry({
    required this.providerId,
    required this.providerName,
    required this.providerTypeId,
    required this.models,
  });

  final String providerId;
  final String providerName;
  final String providerTypeId;
  final List<core_proxy.ProviderModelSummary> models;
}

class _FunctionModelSelectorDialog extends StatefulWidget {
  const _FunctionModelSelectorDialog({
    required this.clients,
    required this.functionType,
    required this.summaries,
    required this.currentBinding,
    required this.chatBinding,
    required this.followsChat,
  });

  final GeneratedCoreProxyClients clients;
  final core_proxy.FunctionType functionType;
  final List<core_proxy.ProviderModelSummary> summaries;
  final core_proxy.FunctionModelBinding currentBinding;
  final core_proxy.FunctionModelBinding chatBinding;
  final bool followsChat;

  static Future<_FunctionModelSelectionResult?> show({
    required BuildContext context,
    required GeneratedCoreProxyClients clients,
    required core_proxy.FunctionType functionType,
    required List<core_proxy.ProviderModelSummary> summaries,
    required core_proxy.FunctionModelBinding currentBinding,
    required core_proxy.FunctionModelBinding chatBinding,
    required bool followsChat,
  }) {
    return showOperitDialog<_FunctionModelSelectionResult>(
      context: context,
      builder: (context) => _FunctionModelSelectorDialog(
        clients: clients,
        functionType: functionType,
        summaries: summaries,
        currentBinding: currentBinding,
        chatBinding: chatBinding,
        followsChat: followsChat,
      ),
    );
  }

  @override
  State<_FunctionModelSelectorDialog> createState() =>
      _FunctionModelSelectorDialogState();
}

class _FunctionModelSelectorDialogState
    extends State<_FunctionModelSelectorDialog> {
  final _searchController = TextEditingController();

  @override
  void dispose() {
    _searchController.dispose();
    super.dispose();
  }

  void _selectModel(core_proxy.ProviderModelSummary summary) {
    Navigator.of(context).pop(
      _FunctionModelSelection(
        providerId: summary.providerId,
        modelId: summary.modelId,
      ),
    );
  }

  List<_ProviderModelGroupEntry> _filteredGroups() {
    final query = _searchController.text.trim().toLowerCase();
    final groups = <String, _ProviderModelGroupEntry>{};
    for (final summary in widget.summaries) {
      if (query.isNotEmpty &&
          !'${summary.modelId} ${formatModelDisplayName(summary.modelId)} ${summary.listedName ?? ''} ${summary.providerName} ${summary.providerTypeId}'
              .toLowerCase()
              .contains(query)) {
        continue;
      }
      final group = groups.putIfAbsent(
        summary.providerId,
        () => _ProviderModelGroupEntry(
          providerId: summary.providerId,
          providerName: summary.providerName,
          providerTypeId: summary.providerTypeId,
          models: <core_proxy.ProviderModelSummary>[],
        ),
      );
      group.models.add(summary);
    }
    return groups.values.toList(growable: false);
  }

  @override
  Widget build(BuildContext context) {
    final l10n = context.l10n;
    if (widget.summaries.isEmpty) {
      return AlertDialog(
        title: Text(
          l10n.settingsModelFunctionMappingsSelect(
            _functionTypeTitle(l10n, widget.functionType),
          ),
        ),
        content: SizedBox(width: 420, child: Text(l10n.noData)),
        actions: <Widget>[
          TextButton(
            onPressed: () => Navigator.of(context).pop(),
            child: Text(l10n.cancel),
          ),
        ],
      );
    }
    final groups = _filteredGroups();
    return AlertDialog(
      title: Text(
        l10n.settingsModelFunctionMappingsSelect(
          _functionTypeTitle(l10n, widget.functionType),
        ),
      ),
      content: SizedBox(
        width: 560,
        height: 520,
        child: Column(
          children: <Widget>[
            TextField(
              controller: _searchController,
              decoration: InputDecoration(
                prefixIcon: const Icon(Icons.search),
                labelText: l10n.search,
              ),
              onChanged: (_) => setState(() {}),
            ),
            const SizedBox(height: 8),
            Expanded(
              child: groups.isEmpty
                  ? Center(child: Text(l10n.noData))
                  : ListView(
                      children: <Widget>[
                        if (widget.functionType != core_proxy.FunctionType.chat)
                          _FollowChatQuickOption(
                            selected: widget.followsChat,
                            onTap: () => Navigator.of(
                              context,
                            ).pop(const _FunctionModelFollowChat()),
                          ),
                        for (final group in groups) ...<Widget>[
                          _FunctionModelGroupHeader(
                            providerName: group.providerName,
                            providerTypeId: group.providerTypeId,
                            pluginPackageName: ProviderLogo.pluginPackageOf(
                              group.providerTypeId,
                            ),
                            clients: widget.clients,
                            count: group.models.length,
                          ),
                          for (final summary in group.models)
                            _FunctionModelOptionTile(
                              summary: summary,
                              enabled: _functionModelSupported(
                                widget.functionType,
                                summary,
                              ),
                              unsupportedReason: _functionMappingWarning(
                                l10n,
                                widget.functionType,
                                summary,
                              ),
                              selected:
                                  summary.providerId ==
                                      widget.currentBinding.providerId &&
                                  summary.modelId ==
                                      widget.currentBinding.modelId,
                              onTap: () => _selectModel(summary),
                            ),
                        ],
                      ],
                    ),
            ),
          ],
        ),
      ),
      actions: <Widget>[
        TextButton(
          onPressed: () => Navigator.of(context).pop(),
          child: Text(l10n.cancel),
        ),
      ],
    );
  }
}

class _FollowChatQuickOption extends StatelessWidget {
  const _FollowChatQuickOption({required this.selected, required this.onTap});

  final bool selected;
  final VoidCallback onTap;

  @override
  Widget build(BuildContext context) {
    final l10n = context.l10n;
    final colorScheme = Theme.of(context).colorScheme;
    return Material(
      color: selected
          ? colorScheme.primaryContainer.withValues(alpha: 0.24)
          : colorScheme.surfaceContainerHighest.withValues(alpha: 0.28),
      borderRadius: BorderRadius.circular(10),
      child: InkWell(
        onTap: onTap,
        borderRadius: BorderRadius.circular(10),
        child: Padding(
          padding: const EdgeInsets.symmetric(horizontal: 10, vertical: 9),
          child: Row(
            children: <Widget>[
              Icon(Icons.link, size: 20, color: colorScheme.primary),
              const SizedBox(width: 10),
              Expanded(
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: <Widget>[
                    Text(
                      l10n.settingsModelFunctionFollowChat,
                      style: Theme.of(context).textTheme.titleSmall?.copyWith(
                        fontWeight: OperitFontWeight.bold,
                      ),
                    ),
                    const SizedBox(height: 2),
                    Text(
                      l10n.settingsModelFunctionFollowChatHint,
                      style: Theme.of(context).textTheme.bodySmall?.copyWith(
                        color: colorScheme.onSurfaceVariant,
                      ),
                    ),
                  ],
                ),
              ),
              if (selected)
                Icon(Icons.check_circle, size: 20, color: colorScheme.primary),
            ],
          ),
        ),
      ),
    );
  }
}

class _FunctionModelGroupHeader extends StatelessWidget {
  const _FunctionModelGroupHeader({
    required this.providerName,
    required this.providerTypeId,
    required this.pluginPackageName,
    required this.clients,
    required this.count,
  });

  final String providerName;
  final String providerTypeId;
  final String? pluginPackageName;
  final GeneratedCoreProxyClients clients;
  final int count;

  @override
  Widget build(BuildContext context) {
    final colorScheme = Theme.of(context).colorScheme;
    return Padding(
      padding: const EdgeInsets.fromLTRB(6, 10, 6, 4),
      child: Row(
        children: <Widget>[
          ProviderLogo(
            providerTypeId: providerTypeId,
            fallbackName: providerName,
            size: 20,
            contentScale: 0.72,
            clients: clients,
            pluginPackageName: pluginPackageName,
          ),
          const SizedBox(width: 7),
          Expanded(
            child: Text(
              providerName,
              maxLines: 1,
              overflow: TextOverflow.ellipsis,
              style: Theme.of(context).textTheme.labelMedium?.copyWith(
                fontWeight: OperitFontWeight.bold,
              ),
            ),
          ),
          Text(
            '$count',
            style: Theme.of(context).textTheme.labelSmall?.copyWith(
              color: colorScheme.onSurfaceVariant,
            ),
          ),
        ],
      ),
    );
  }
}

class _FunctionModelOptionTile extends StatelessWidget {
  const _FunctionModelOptionTile({
    required this.summary,
    required this.enabled,
    required this.unsupportedReason,
    required this.selected,
    required this.onTap,
  });

  final core_proxy.ProviderModelSummary summary;
  final bool enabled;
  final String? unsupportedReason;
  final bool selected;
  final VoidCallback onTap;

  @override
  Widget build(BuildContext context) {
    final colorScheme = Theme.of(context).colorScheme;
    return Opacity(
      opacity: enabled ? 1 : 0.45,
      child: Material(
        type: MaterialType.transparency,
        child: InkWell(
          onTap: enabled ? onTap : null,
          borderRadius: BorderRadius.circular(8),
          child: Padding(
            padding: const EdgeInsets.symmetric(horizontal: 8, vertical: 8),
            child: Row(
              children: <Widget>[
                SizedBox(
                  width: 24,
                  child: Icon(
                    selected ? Icons.check_circle : Icons.circle_outlined,
                    size: 20,
                    color: selected
                        ? colorScheme.primary
                        : colorScheme.onSurfaceVariant,
                  ),
                ),
                const SizedBox(width: 10),
                Expanded(
                  child: Column(
                    crossAxisAlignment: CrossAxisAlignment.start,
                    children: <Widget>[
                      Tooltip(
                        message: summary.modelId,
                        child: Text(
                          modelDisplayName(
                            summary.modelId,
                            listedName: summary.listedName,
                          ),
                          maxLines: 1,
                          overflow: TextOverflow.ellipsis,
                        ),
                      ),
                      const SizedBox(height: 2),
                      Row(
                        children: <Widget>[
                          Flexible(
                            child: _ModelCapabilityCapsules(
                              capabilities: summary.capabilities,
                              modelId: summary.modelId,
                              listedName: summary.listedName,
                            ),
                          ),
                          if (!enabled &&
                              unsupportedReason != null) ...<Widget>[
                            const SizedBox(width: 6),
                            Icon(
                              Icons.warning_amber_outlined,
                              size: 13,
                              color: colorScheme.error,
                            ),
                            const SizedBox(width: 4),
                            Flexible(
                              child: Text(
                                unsupportedReason!,
                                maxLines: 1,
                                overflow: TextOverflow.ellipsis,
                                style: Theme.of(context).textTheme.labelSmall
                                    ?.copyWith(color: colorScheme.error),
                              ),
                            ),
                          ],
                        ],
                      ),
                    ],
                  ),
                ),
              ],
            ),
          ),
        ),
      ),
    );
  }
}

class _ProviderConfigErrorDialog extends StatelessWidget {
  const _ProviderConfigErrorDialog({
    required this.title,
    required this.message,
  });

  final String title;
  final String message;

  /// Shows the provider create/update runtime error dialog.
  static Future<void> show({
    required BuildContext context,
    required String title,
    required String message,
  }) {
    return showOperitDialog<void>(
      context: context,
      builder: (context) =>
          _ProviderConfigErrorDialog(title: title, message: message),
    );
  }

  @override
  Widget build(BuildContext context) {
    final l10n = context.l10n;
    return AlertDialog(
      title: Text(title),
      content: Text(message),
      actions: <Widget>[
        FilledButton(
          onPressed: () => Navigator.of(context).pop(),
          child: Text(l10n.ok),
        ),
      ],
    );
  }
}

enum _AddProviderModelErrorAction { custom, dismiss }

class _AddProviderModelErrorDialog extends StatelessWidget {
  const _AddProviderModelErrorDialog({
    required this.errorDetails,
    required this.providerName,
    required this.showCustomAction,
    this.onCustom,
    this.onDismiss,
    this.title,
  });

  final VoidCallback? onCustom;
  final VoidCallback? onDismiss;
  final core_proxy.CoreProxyErrorDetails errorDetails;
  final String providerName;
  final String? title;

  /// Shows the model import error dialog.
  static Future<_AddProviderModelErrorAction?> show({
    required BuildContext context,
    required core_proxy.CoreProxyErrorDetails errorDetails,
    required String providerName,
    bool showCustomAction = false,
    String? title,
  }) {
    return showOperitDialog<_AddProviderModelErrorAction>(
      context: context,
      builder: (context) => _AddProviderModelErrorDialog(
        errorDetails: errorDetails,
        providerName: providerName,
        showCustomAction: showCustomAction,
        title: title,
      ),
    );
  }

  final bool showCustomAction;

  /// Adds the known provider display name to structured error details.
  core_proxy.CoreProxyErrorDetails _errorDetailsWithProviderName() {
    return core_proxy.CoreProxyErrorDetails(
      errorType: errorDetails.errorType,
      message: errorDetails.message,
      variant: errorDetails.variant,
      kind: errorDetails.kind,
      httpStatus: errorDetails.httpStatus,
      remoteMessage: errorDetails.remoteMessage,
      fields: <String, Object?>{
        ...errorDetails.fields,
        'providerName': providerName,
      },
    );
  }

  /// Builds the model import error dialog.
  @override
  Widget build(BuildContext context) {
    final l10n = context.l10n;
    return AlertDialog(
      title: Text(title ?? l10n.settingsModelAddModel),
      content: SizedBox(
        width: 520,
        child: CommonNetworkErrorView(
          errorDetails: _errorDetailsWithProviderName(),
        ),
      ),
      actions: <Widget>[
        if (showCustomAction)
          TextButton(
            onPressed:
                onCustom ??
                () => Navigator.of(
                  context,
                ).pop(_AddProviderModelErrorAction.custom),
            child: Text(l10n.settingsModelCustomModel),
          ),
        FilledButton(
          onPressed:
              onDismiss ??
              () => Navigator.of(
                context,
              ).pop(_AddProviderModelErrorAction.dismiss),
          child: Text(l10n.ok),
        ),
      ],
    );
  }
}

/// Explains which function bindings prevent a deletion.
Future<void> _showDeleteBlocked(
  BuildContext context,
  Iterable<core_proxy.FunctionType> functions,
  String Function(String) message,
) {
  final l10n = context.l10n;
  final names = functions
      .map((type) => _functionTypeTitle(l10n, type))
      .join(' · ');
  return showOperitDialog<void>(
    context: context,
    builder: (context) => AlertDialog(
      title: Text(l10n.delete),
      content: Text(message(names)),
      actions: [
        FilledButton(
          onPressed: () => Navigator.of(context).pop(),
          child: Text(l10n.ok),
        ),
      ],
    ),
  );
}

class _DeleteProviderConfirmDialog extends StatelessWidget {
  const _DeleteProviderConfirmDialog({
    required this.providerName,
    required this.modelCount,
  });

  final String providerName;
  final int modelCount;

  static Future<bool?> show({
    required BuildContext context,
    required String providerName,
    required int modelCount,
  }) {
    return showOperitDialog<bool>(
      context: context,
      builder: (context) => _DeleteProviderConfirmDialog(
        providerName: providerName,
        modelCount: modelCount,
      ),
    );
  }

  @override
  Widget build(BuildContext context) {
    final l10n = context.l10n;
    return AlertDialog(
      title: Text(l10n.delete),
      content: Text(
        l10n.settingsModelDeleteProviderConfirm(providerName, modelCount),
      ),
      actions: <Widget>[
        TextButton(
          onPressed: () => Navigator.of(context).pop(false),
          child: Text(l10n.cancel),
        ),
        FilledButton(
          onPressed: () => Navigator.of(context).pop(true),
          child: Text(l10n.settingsModelDeleteProviderConfirmAction),
        ),
      ],
    );
  }
}

class _ProviderPluginAuthField extends StatelessWidget {
  const _ProviderPluginAuthField({
    required this.method,
    required this.status,
    required this.error,
    required this.busy,
    required this.canAuthenticate,
    required this.onLogin,
    required this.onLogout,
  });

  final core_proxy.ProviderAuthMethod method;
  final core_proxy.ToolPkgProviderAuthStatus? status;
  final String? error;
  final bool busy;
  final bool canAuthenticate;
  final VoidCallback onLogin;
  final VoidCallback onLogout;

  @override
  Widget build(BuildContext context) {
    final l10n = context.l10n;
    final language = Localizations.localeOf(context).languageCode;
    final label = method.labels[language] ?? method.label;
    final signedIn = status?.signedIn == true;
    final account = status?.accountLabel?.trim() ?? '';
    return Padding(
      padding: const EdgeInsets.only(bottom: 12),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: <Widget>[
          Text(label, style: Theme.of(context).textTheme.titleSmall),
          if (canAuthenticate) ...<Widget>[
            const SizedBox(height: 6),
            Wrap(
              spacing: 8,
              crossAxisAlignment: WrapCrossAlignment.center,
              children: <Widget>[
                if (status != null)
                  Text(
                    signedIn
                        ? (account.isEmpty
                              ? l10n.settingsModelProviderAuthSignedIn
                              : l10n.settingsModelProviderAuthSignedInAs(
                                  account,
                                ))
                        : l10n.settingsModelProviderAuthSignedOut,
                  )
                else if (error == null)
                  Text(l10n.loading),
                FilledButton.tonal(
                  onPressed: busy ? null : onLogin,
                  child: Text(
                    signedIn
                        ? l10n.settingsModelProviderAuthSignInAgain
                        : l10n.settingsModelProviderAuthSignIn,
                  ),
                ),
                if (signedIn)
                  IconButton(
                    tooltip: l10n.settingsModelProviderAuthSignOut,
                    onPressed: busy ? null : onLogout,
                    icon: const Icon(Icons.logout_rounded),
                  ),
              ],
            ),
            if (error case final message?)
              Text(
                apiErrorText(message, l10n),
                style: TextStyle(color: Theme.of(context).colorScheme.error),
              ),
          ],
        ],
      ),
    );
  }
}

class _CodexLoginField extends StatelessWidget {
  const _CodexLoginField({required this.status, required this.onLogin});

  final core_proxy.CodexSessionStatus? status;
  final VoidCallback onLogin;

  @override
  Widget build(BuildContext context) {
    final l10n = context.l10n;
    final signedIn = status?.signedIn == true;
    final account = status == null
        ? ''
        : (status!.email.trim().isEmpty ? status!.accountId : status!.email);
    return Padding(
      padding: const EdgeInsets.only(bottom: 12),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: <Widget>[
          Text(l10n.settingsModelCodexLoginDescription),
          const SizedBox(height: 8),
          Row(
            children: <Widget>[
              Expanded(
                child: Text(
                  signedIn
                      ? l10n.settingsModelCodexSignedIn(account)
                      : l10n.settingsModelCodexSignedOut,
                ),
              ),
              FilledButton.tonal(
                onPressed: onLogin,
                child: Text(l10n.settingsModelCodexLogin),
              ),
            ],
          ),
        ],
      ),
    );
  }
}

InputDecoration _satinFieldDecoration(
  BuildContext context, {
  required String label,
  Widget? suffixIcon,
  String? helperText,
  int? helperMaxLines,
  int? errorMaxLines,
}) {
  final theme = Theme.of(context);
  final scheme = theme.colorScheme;
  final isDark = theme.brightness == Brightness.dark;
  final satin = SettingsSatinPalette.of(theme);
  final radius = BorderRadius.circular(11);
  return InputDecoration(
    labelText: label,
    labelStyle: theme.textTheme.bodySmall?.copyWith(
      fontSize: 12.5,
      color: scheme.onSurfaceVariant,
    ),
    isDense: true,
    filled: true,
    fillColor: satin.trackFill.withValues(alpha: isDark ? 0.80 : 0.65),
    contentPadding: const EdgeInsets.symmetric(horizontal: 12, vertical: 11),
    suffixIcon: suffixIcon,
    helperText: helperText,
    helperMaxLines: helperMaxLines,
    errorMaxLines: errorMaxLines,
    border: OutlineInputBorder(
      borderRadius: radius,
      borderSide: BorderSide(color: satin.trackBorder, width: 0.85),
    ),
    enabledBorder: OutlineInputBorder(
      borderRadius: radius,
      borderSide: BorderSide(color: satin.trackBorder, width: 0.85),
    ),
    focusedBorder: OutlineInputBorder(
      borderRadius: radius,
      borderSide: BorderSide(
        color: scheme.primary.withValues(alpha: 0.72),
        width: 1.2,
      ),
    ),
    errorBorder: OutlineInputBorder(
      borderRadius: radius,
      borderSide: BorderSide(
        color: scheme.error.withValues(alpha: 0.75),
        width: 1.0,
      ),
    ),
    focusedErrorBorder: OutlineInputBorder(
      borderRadius: radius,
      borderSide: BorderSide(color: scheme.error, width: 1.2),
    ),
  );
}

class _DialogTextField extends StatelessWidget {
  const _DialogTextField({
    required this.controller,
    required this.label,
    this.requiredField = false,
    this.numberOnly = false,
    this.readOnly = false,
    this.keyboardType,
    this.helperText,
    this.inputFormatters,
    this.suffixIcon,
    this.validator,
    this.onChanged,
  });

  final TextEditingController controller;
  final String label;
  final bool requiredField;
  final bool numberOnly;
  final bool readOnly;
  final TextInputType? keyboardType;
  final String? helperText;
  final List<TextInputFormatter>? inputFormatters;
  final Widget? suffixIcon;
  final String? Function(String? value)? validator;
  final ValueChanged<String>? onChanged;

  /// Builds a text field with the dialog's standard validation rules.
  @override
  Widget build(BuildContext context) {
    final textStyle = Theme.of(
      context,
    ).textTheme.bodyMedium?.copyWith(fontSize: 13.5);
    return Padding(
      padding: const EdgeInsets.only(bottom: 11),
      child: TextFormField(
        controller: controller,
        style: textStyle,
        onChanged: onChanged,
        readOnly: readOnly,
        maxLines: 1,
        keyboardType:
            keyboardType ??
            (numberOnly ? TextInputType.number : TextInputType.text),
        inputFormatters: [...?inputFormatters],
        decoration: _satinFieldDecoration(
          context,
          label: label,
          suffixIcon: suffixIcon,
          helperText: helperText,
          helperMaxLines: 2,
        ),
        validator: (value) {
          final text = value?.trim() ?? '';
          if (requiredField && text.isEmpty) {
            return label;
          }
          if (numberOnly && int.tryParse(text, radix: 10) == null) {
            return context.l10n.settingsModelProviderInvalidNumber;
          }
          return validator?.call(value);
        },
      ),
    );
  }
}

List<core_proxy.FunctionType> _boundFunctionTypesForProvider(
  Map<core_proxy.FunctionType, core_proxy.FunctionModelBinding> bindings,
  String providerId,
) {
  final result = <core_proxy.FunctionType>[];
  for (final entry in bindings.entries) {
    final binding = entry.value;
    if (binding.providerId == providerId) {
      result.add(entry.key);
    }
  }
  return result;
}

String _functionTypeTitle(
  AppLocalizations l10n,
  core_proxy.FunctionType functionType,
) {
  return switch (functionType) {
    core_proxy.FunctionType.chat => l10n.settingsModelFunctionChat,
    core_proxy.FunctionType.summary => l10n.settingsModelFunctionSummary,
    core_proxy.FunctionType.titleGeneration =>
      l10n.settingsModelFunctionTitleGeneration,
    core_proxy.FunctionType.memory => l10n.settingsModelFunctionMemory,
    core_proxy.FunctionType.uiController =>
      l10n.settingsModelFunctionUiController,
    core_proxy.FunctionType.translation =>
      l10n.settingsModelFunctionTranslation,
    core_proxy.FunctionType.grep => l10n.settingsModelFunctionGrep,
    core_proxy.FunctionType.roleResponsePlanner =>
      l10n.settingsModelFunctionRoleResponsePlanner,
    core_proxy.FunctionType.imageRecognition =>
      l10n.settingsModelFunctionImageRecognition,
    core_proxy.FunctionType.audioRecognition =>
      l10n.settingsModelFunctionAudioRecognition,
    core_proxy.FunctionType.videoRecognition =>
      l10n.settingsModelFunctionVideoRecognition,
  };
}

String _functionTypeDescription(
  AppLocalizations l10n,
  core_proxy.FunctionType functionType,
) {
  return switch (functionType) {
    core_proxy.FunctionType.chat => l10n.settingsModelFunctionChatDescription,
    core_proxy.FunctionType.summary =>
      l10n.settingsModelFunctionSummaryDescription,
    core_proxy.FunctionType.titleGeneration =>
      l10n.settingsModelFunctionTitleGenerationDescription,
    core_proxy.FunctionType.memory =>
      l10n.settingsModelFunctionMemoryDescription,
    core_proxy.FunctionType.uiController =>
      l10n.settingsModelFunctionUiControllerDescription,
    core_proxy.FunctionType.translation =>
      l10n.settingsModelFunctionTranslationDescription,
    core_proxy.FunctionType.grep => l10n.settingsModelFunctionGrepDescription,
    core_proxy.FunctionType.roleResponsePlanner =>
      l10n.settingsModelFunctionRoleResponsePlannerDescription,
    core_proxy.FunctionType.imageRecognition =>
      l10n.settingsModelFunctionImageRecognitionDescription,
    core_proxy.FunctionType.audioRecognition =>
      l10n.settingsModelFunctionAudioRecognitionDescription,
    core_proxy.FunctionType.videoRecognition =>
      l10n.settingsModelFunctionVideoRecognitionDescription,
  };
}

String? _functionMappingWarning(
  AppLocalizations l10n,
  core_proxy.FunctionType functionType,
  core_proxy.ProviderModelSummary summary,
) {
  return switch (functionType) {
    core_proxy.FunctionType.imageRecognition
        when !summary.capabilities.directImage =>
      l10n.settingsModelFunctionImageUnsupported,
    core_proxy.FunctionType.audioRecognition
        when !summary.capabilities.directAudio =>
      l10n.settingsModelFunctionAudioUnsupported,
    core_proxy.FunctionType.videoRecognition
        when !summary.capabilities.directVideo =>
      l10n.settingsModelFunctionVideoUnsupported,
    _ => null,
  };
}

bool _functionModelSupported(
  core_proxy.FunctionType functionType,
  core_proxy.ProviderModelSummary summary,
) {
  return switch (functionType) {
    core_proxy.FunctionType.imageRecognition =>
      summary.capabilities.directImage,
    core_proxy.FunctionType.audioRecognition =>
      summary.capabilities.directAudio,
    core_proxy.FunctionType.videoRecognition =>
      summary.capabilities.directVideo,
    _ => true,
  };
}

String _builtinToolSubtitle(
  AppLocalizations l10n,
  core_proxy.ModelBuiltinTool tool,
) {
  final labels = <String>[];
  labels.add('${tool.requestFormat}');
  if (tool.exclusivity ==
      core_proxy.BuiltinToolExclusivity.exclusiveWithExternalTools) {
    labels.add(l10n.settingsModelBuiltinToolExclusive);
  }
  return labels.join(' · ');
}

core_proxy.ProviderModelSummary? _summaryForModelOrNull(
  List<core_proxy.ProviderModelSummary> summaries,
  String providerId,
  String modelId,
) {
  for (final summary in summaries) {
    if (summary.providerId == providerId && summary.modelId == modelId) {
      return summary;
    }
  }
  return null;
}

String _connectionTestItemLabel(
  AppLocalizations l10n,
  core_proxy.ModelConnectionTestType type,
  String? error,
) {
  final label = _connectionTestTypeLabel(l10n, type);
  return switch (connectionTestRestriction(error)) {
    ModelConnectionTestRestriction.credits =>
      '$label · ${l10n.settingsModelTestCreditRestricted}',
    ModelConnectionTestRestriction.rateLimit =>
      '$label · ${l10n.settingsModelTestRateRestricted}',
    null => label,
  };
}

String _connectionTestTypeLabel(
  AppLocalizations l10n,
  core_proxy.ModelConnectionTestType type,
) {
  return switch (type) {
    core_proxy.ModelConnectionTestType.chat => l10n.settingsModelTestItemChat,
    core_proxy.ModelConnectionTestType.toolCall =>
      l10n.settingsModelTestItemToolCall,
    core_proxy.ModelConnectionTestType.image => l10n.settingsModelTestItemImage,
    core_proxy.ModelConnectionTestType.audio => l10n.settingsModelTestItemAudio,
    core_proxy.ModelConnectionTestType.video => l10n.settingsModelTestItemVideo,
  };
}

String _modelTestKey(String providerId, String modelId) {
  return '$providerId:$modelId';
}

/// Returns whether this option came from a live provider listing.
bool _availableProviderModelIsFetched(core_proxy.AvailableProviderModel model) {
  return model.source != core_proxy.AvailableProviderModelSource.catalog;
}

/// Builds the add-model row subtitle from source, capabilities, and context.
String _availableModelSubtitle(
  AppLocalizations l10n,
  core_proxy.AvailableProviderModel model, {
  bool includeSource = false,
}) {
  final labels = <String>[];
  if (includeSource) {
    labels.add(
      _availableProviderModelIsFetched(model)
          ? l10n.settingsModelAvailableSourceFetched
          : l10n.settingsModelAvailableSourceHistory,
    );
  }
  final capabilities = model.capabilities;
  if (capabilities != null) {
    if (capabilities.directImage) {
      labels.add(l10n.settingsModelDirectImage);
    }
    if (capabilities.directAudio) {
      labels.add(l10n.settingsModelDirectAudio);
    }
    if (capabilities.directVideo) {
      labels.add(l10n.settingsModelDirectVideo);
    }
    if (capabilities.toolCall) {
      labels.add(l10n.settingsModelToolCall);
    }
  }
  if (model.builtinTools.isNotEmpty) {
    labels.add(l10n.settingsModelBuiltinTools);
  }
  final context = model.context;
  if (context != null) {
    final formatted = _formatContextLength(context.maxContextTokens);
    if (formatted != null) {
      labels.add(formatted);
    }
  }
  return labels.isEmpty ? '-' : labels.join(' · ');
}
