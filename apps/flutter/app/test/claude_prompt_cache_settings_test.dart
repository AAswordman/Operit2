import 'dart:async';
import 'dart:typed_data';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:operit2/core/bridge/OperitRuntimeBridge.dart';
import 'package:operit2/core/link/CoreLinkCodec.dart';
import 'package:operit2/core/link/CoreLinkProtocol.dart';
import 'package:operit2/core/proxy/generated/CoreProxyClients.g.dart';
import 'package:operit2/core/proxy/generated/CoreProxyModels.g.dart' as core;
import 'package:operit2/data/preferences/UserPreferencesManager.dart';
import 'package:operit2/l10n/AppLocalization.dart';
import 'package:operit2/ui/features/settings/components/SettingsSatinControls.dart';
import 'package:operit2/ui/features/settings/model/ModelSettingsPanel.dart';
import 'package:operit2/ui/theme/OperitTheme.dart';

void main() {
  test('request settings decode the resolved cache policy', () {
    final settings = core.ModelRequestSpec.fromJson(const {
      'supportsStructuredTools': true,
      'anthropicPromptCachePolicy': 'FiveMinutes',
    });
    expect(
      settings.anthropicPromptCachePolicy,
      core.AnthropicPromptCachePolicy.fiveMinutes,
    );
  });

  for (final providerType in [
    core.ApiProviderType.anthropic,
    core.ApiProviderType.anthropicGeneric,
    core.ApiProviderType.openai,
  ]) {
    testWidgets('Claude cache setting for $providerType persists and reloads', (
      tester,
    ) async {
      tester.view.devicePixelRatio = 1;
      tester.view.physicalSize = const Size(1000, 1600);
      addTearDown(tester.view.resetDevicePixelRatio);
      addTearDown(tester.view.resetPhysicalSize);
      final bridge = _ClaudeSettingsBridge(providerType);
      final panelKey = GlobalKey<ModelSettingsPanelState>();
      await tester.pumpWidget(
        OperitTheme(
          initialThemePreferenceSnapshot:
              UserPreferencesManager.defaultThemePreferenceSnapshot,
          initialThemeIsReady: false,
          unconfiguredChildEnabled: true,
          hostInteractionHostsEnabled: false,
          child: Scaffold(
            body: ModelSettingsPanel(
              key: panelKey,
              clients: GeneratedCoreProxyClients(bridge),
            ),
          ),
        ),
      );
      await tester.pumpAndSettle();
      final l10n = AppLocalizations.of(panelKey.currentContext!)!;
      await tester.tap(find.text('Test Provider'));
      await tester.pumpAndSettle();
      final edit = find.byTooltip(l10n.settingsModelEditProvider);
      await tester.tap(edit);
      await tester.pumpAndSettle();
      final cacheChip = find.text(l10n.settingsModelPromptCaching);
      if (providerType == core.ApiProviderType.openai) {
        expect(cacheChip, findsNothing);
        return;
      }
      expect(cacheChip, findsOneWidget);
      final hour = find.text(l10n.settingsModelCacheTtl1Hour);
      final five = find.text(l10n.settingsModelCacheTtl5Minutes);
      expect(
        tester
            .widget<SatinSegmentedControl<core.AnthropicPromptCachePolicy>>(
              find.byType(
                SatinSegmentedControl<core.AnthropicPromptCachePolicy>,
              ),
            )
            .value,
        core.AnthropicPromptCachePolicy.fiveMinutes,
      );
      await tester.ensureVisible(hour);
      await tester.tap(hour);
      await tester.pumpAndSettle();
      expect(bridge.cachePolicy, core.AnthropicPromptCachePolicy.fiveMinutes);
      await tester.tap(find.text(l10n.save).last);
      await tester.pumpAndSettle();
      expect(bridge.cachePolicy, core.AnthropicPromptCachePolicy.oneHour);
      await tester.tap(edit);
      await tester.pumpAndSettle();
      expect(
        tester
            .widget<SatinSegmentedControl<core.AnthropicPromptCachePolicy>>(
              find.byType(
                SatinSegmentedControl<core.AnthropicPromptCachePolicy>,
              ),
            )
            .value,
        core.AnthropicPromptCachePolicy.oneHour,
      );
      await tester.tap(find.text(l10n.save).last);
      await tester.pumpAndSettle();
      await tester.tap(find.text('Test Model').last);
      await tester.pumpAndSettle();
      // Opening the settings must not save a request update by itself.
      expect(bridge.requestSaves, 0);
      final off = find.text(l10n.settingsModelCacheOff);
      await tester.ensureVisible(off);
      await tester.tap(off);
      await tester.pumpAndSettle();
      expect(bridge.requestSaves, 1);
      expect(
        bridge.requestSettings.anthropicPromptCachePolicy,
        core.AnthropicPromptCachePolicy.disabled,
      );
      expect(bridge.requestSettings.supportsStructuredTools, isFalse);
      final snapshot = await panelKey.currentState!.loadFuture;
      expect(
        snapshot.currentConfig!.request.anthropicPromptCachePolicy,
        core.AnthropicPromptCachePolicy.disabled,
      );

      final closeTooltip = MaterialLocalizations.of(
        panelKey.currentContext!,
      ).closeButtonTooltip;
      await tester.tap(find.byTooltip(closeTooltip).last);
      await tester.pumpAndSettle();
      await tester.tap(find.text('Test Provider'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('Test Model').last);
      await tester.pumpAndSettle();
      expect(
        tester
            .widget<SatinSegmentedControl<core.AnthropicPromptCachePolicy>>(
              find.byType(
                SatinSegmentedControl<core.AnthropicPromptCachePolicy>,
              ),
            )
            .value,
        core.AnthropicPromptCachePolicy.disabled,
      );
      await tester.ensureVisible(five);
      await tester.tap(five);
      await tester.pumpAndSettle();
      expect(bridge.requestSaves, 2);
      expect(
        bridge.requestSettings.anthropicPromptCachePolicy,
        core.AnthropicPromptCachePolicy.fiveMinutes,
      );
      expect(bridge.requestSettings.supportsStructuredTools, isFalse);
      expect(tester.takeException(), isNull);
    });
  }
}

class _ClaudeSettingsBridge extends OperitRuntimeBridge {
  /// Closes the provider update stream after the settings test.
  _ClaudeSettingsBridge(this.providerType) {
    addTearDown(_profileChanges.close);
  }

  final _profileChanges = StreamController<void>.broadcast();

  final core.ApiProviderType providerType;
  var cachePolicy = core.AnthropicPromptCachePolicy.fiveMinutes;
  core.ModelRequestSpec requestSettings = const core.ModelRequestSpec(
    supportsStructuredTools: false,
    anthropicPromptCachePolicy: core.AnthropicPromptCachePolicy.fiveMinutes,
  );
  int requestSaves = 0;

  core.ModelCapabilities capabilities = const core.ModelCapabilities(
    directImage: false,
    directAudio: false,
    directVideo: false,
    toolCall: true,
  );
  static const binding = core.FunctionModelBinding(
    providerId: 'test-provider',
    modelId: 'test-model',
    followsChat: false,
  );
  static const summarySettings = core.ModelSummarySettings(
    enableSummary: true,
    summaryTokenThreshold: 0.7,
  );
  static const localRuntime = core.LocalModelRuntimeSettings(
    inferenceBindingKey: '',
    mnnForwardType: 0,
    mnnThreadCount: 4,
    llamaThreadCount: 4,
    llamaContextSize: 2048,
    llamaBatchSize: 512,
    llamaUBatchSize: 512,
    llamaGpuLayers: 0,
    llamaUseMmap: true,
    llamaFlashAttention: false,
    llamaKvUnified: false,
    llamaOffloadKqv: false,
  );
  static const contextSpec = core.ModelContextSpec(maxContextTokens: 200_000);

  core.ModelProfile get model => core.ModelProfile(
    id: binding.modelId,
    custom: false,
    pricingOverride: null,
    contextOverride: contextSpec,
    capabilitiesOverride: core.ModelCapabilityOverrides(
      directImage: capabilities.directImage,
      directAudio: capabilities.directAudio,
      directVideo: capabilities.directVideo,
      toolCall: capabilities.toolCall,
    ),
    builtinToolsOverride: const [],
    requestOverride: core.ModelRequestOverrides(
      supportsStructuredTools: requestSettings.supportsStructuredTools,
      anthropicPromptCachePolicy: requestSettings.anthropicPromptCachePolicy,
    ),
    listed: null,
    thinkingOverride: null,
    thinkingLevel: null,
    parameters: const [],
    summary: summarySettings,
    localRuntime: localRuntime,
  );

  core.ProviderProfile get provider => core.ProviderProfile(
    anthropicPromptCachePolicy: cachePolicy,
    id: binding.providerId,
    name: 'Test Provider',
    providerTypeId: providerType == core.ApiProviderType.anthropic
        ? 'ANTHROPIC'
        : providerType == core.ApiProviderType.anthropicGeneric
        ? 'ANTHROPIC_GENERIC'
        : 'OPENAI',
    providerType: providerType,
    authMethodId: null,
    endpoint: 'https://example.com/v1',
    apiKey: 'test',
    useMultipleApiKeys: false,
    apiKeyPool: const [],
    currentKeyIndex: 0,
    keyRotationMode: 'ROUND_ROBIN',
    customHeaders: '{}',
    httpOptions: const core.ProviderHttpOptions(
      gzipRequestBody: false,
      connectTimeoutSeconds: 60,
      readTimeoutSeconds: 1000,
    ),
    requestLimitPerMinute: 0,
    maxConcurrentRequests: 1,

    priceRate: null,
    rateWindows: const [],
    models: [model],
  );

  core.ResolvedModelConfig get config => core.ResolvedModelConfig(
    providerId: binding.providerId,
    providerName: provider.name,
    modelId: binding.modelId,
    apiKey: '',
    apiEndpoint: provider.endpoint,
    apiProviderType: provider.providerType,
    apiProviderTypeId: provider.providerTypeId,
    useMultipleApiKeys: false,
    apiKeyPool: const [],
    currentKeyIndex: 0,
    keyRotationMode: provider.keyRotationMode,
    customHeaders: '{}',
    httpOptions: const core.ProviderHttpOptions(
      gzipRequestBody: false,
      connectTimeoutSeconds: 60,
      readTimeoutSeconds: 1000,
    ),
    requestLimitPerMinute: 0,
    maxConcurrentRequests: 1,

    priceRate: null,
    rateWindows: const [],
    pricingFromOverride: false,
    pricing: null,
    context: contextSpec,
    capabilities: capabilities,
    builtinTools: const [],
    request: requestSettings,
    parameters: const [],
    thinking: const core.ModelThinkingSpec(
      supported: false,
      toggle: false,
      efforts: [],
      budget: null,
    ),
    thinkingLevel: null,
    summary: summarySettings,
    localRuntime: localRuntime,
  );

  @override
  Future<Uint8List> callBytes(CoreCallRequest request) async {
    final Object? result;
    switch (request.methodName) {
      case 'getModelBindingForFunction':
        result = binding.toJson();
      case 'getQuotaCenterState':
        result = const core.ProviderQuotaCenterState(
          snapshots: [],
          budgets: [],
          probeConfigs: [],
          checkins: [],
        ).toJson();
      case 'getModelConnectionTestResults':
        result = [];
      case 'getProviderProfiles':
        result = [provider.toJson()];
      case 'getAllModelSummaries':
        result = [
          core.ProviderModelSummary(
            listedName: null,
            providerId: binding.providerId,
            providerName: provider.name,
            providerTypeId: provider.providerTypeId,
            endpoint: provider.endpoint,
            modelId: binding.modelId,
            capabilities: capabilities,
            context: contextSpec,
            pricing: null,
            inheritedPricing: null,
            hasPricingOverride: false,
            providerPriceRate: null,

            thinking: const core.ModelThinkingSpec(
              supported: false,
              toggle: false,
              efforts: [],
              budget: null,
            ),
          ).toJson(),
        ];
      case 'getResolvedModelConfig':
        result = config.toJson();
      case 'getThinkingSettingsForModel':
        result = const core.ModelThinkingSettings(
          spec: core.ModelThinkingSpec(
            supported: false,
            toggle: false,
            efforts: [],
            budget: null,
          ),
          source: core.ThinkingSpecSource.unknown,
          catalog: null,
          levels: [],
          current: null,
          chosen: false,
        ).toJson();
      case 'updateCapabilitiesForModel':
        capabilities = core.ModelCapabilities.fromJson(
          (request.args as Map)['capabilities'] as Map<String, Object?>,
        );
        result = model.toJson();
      case 'updateProviderProfile':
        cachePolicy = core.ProviderProfile.fromJson(
          (request.args as Map)['provider'] as Map<String, Object?>,
        ).anthropicPromptCachePolicy;
        _profileChanges.add(null);
        result = provider.toJson();
      case 'updateRequestForModel':
        requestSettings = core.ModelRequestSpec.fromJson(
          (request.args as Map)['request'] as Map<String, Object?>,
        );
        requestSaves += 1;
        _profileChanges.add(null);
        result = model.toJson();
      case 'updateContextForModel':
      case 'updateSummaryForModel':
      case 'updateBuiltinToolsForModel':
        result = model.toJson();
      case 'getAllTtsConfigs':
      case 'getAllSttConfigs':
        result = <Object?>[];
      case 'getCurrentTtsConfigId':
      case 'getSelectedSttConfigId':
        result = '';
      case 'getProviderCatalogEntries':
        if (request.target == 'core/application') {
          result = [
            core.ProviderCatalogEntry(
              providerTypeId: provider.providerTypeId,
              displayName: provider.providerTypeId,
              category: 'vendor',
              displayNames: const {
                'en': 'Test Provider',
                'zh': 'Test Provider',
                'fr': 'Test Provider',
                'ru': 'Test Provider',
              },
              logoAsset: null,
              logoColored: false,
              pluginPackageName: null,
              authMethods: const [],
              defaultEndpoint: provider.endpoint,
              endpointOptions: [],
              operations: [],
              models: [],
            ).toJson(),
          ];
          break;
        }
        result = request.target.contains('Stt')
            ? [
                const core.SttProviderCatalogEntry(
                  providerTypeId: 'OPENAI_STT',
                  displayName: 'STT',
                  defaultEndpoint: '',
                  defaultModel: '',
                  defaultFileFieldName: 'file',
                  defaultModelFieldName: 'model',
                  defaultLanguageFieldName: 'language',
                  defaultRequestBody: null,
                  defaultResponseTextJsonPath: 'text',
                  defaultHeaders: [],
                ).toJson(),
              ]
            : [
                const core.TtsProviderCatalogEntry(
                  providerTypeId: 'SYSTEM_TTS',
                  displayName: '系统 TTS',
                  defaultEndpoint: '',
                  defaultModel: '',
                  defaultResponseFormat: 'wav',
                  defaultHttpMethod: 'POST',
                  defaultContentType: 'application/json',
                  defaultRequestBody: '',
                  defaultHeaders: [],
                  defaultResponsePipeline: [],
                  operations: [],
                ).toJson(),
              ];
      default:
        throw UnsupportedError('Unexpected Core call: ${request.methodName}');
    }
    return encodeCoreLink({'Ok': result});
  }

  @override
  Stream<CoreEvent> watchStream(CoreWatchRequest request) {
    final Object? value;
    switch (request.propertyName) {
      case 'functionModelBindingFlow':
        value = {
          for (final type in core.FunctionType.values)
            type.toJson(): binding.toJson(),
        };
      case 'maxImageHistoryUserTurnsFlow':
      case 'maxMediaHistoryUserTurnsFlow':
        value = 5;
      case 'getProviderProfilesFlow':
        return _observeProfiles(request);
      default:
        throw UnsupportedError(
          'Unexpected Core watch: ${request.propertyName}',
        );
    }
    return Stream.value(
      CoreEvent.raw(
        requestId: request.requestId,
        target: request.target,
        propertyName: request.propertyName,
        kind: 'Snapshot',
        valueBytes: encodeCoreLink(value),
        decodeValue: (bytes) => decodeCoreLink<Object?>(bytes),
      ),
    );
  }

  /// Publishes the initial profiles and each persisted request change.
  Stream<CoreEvent> _observeProfiles(CoreWatchRequest request) async* {
    /// Encodes the currently persisted provider profiles.
    CoreEvent snapshot() => CoreEvent.raw(
      requestId: request.requestId,
      target: request.target,
      propertyName: request.propertyName,
      kind: 'Snapshot',
      valueBytes: encodeCoreLink([provider.toJson()]),
      decodeValue: (bytes) => decodeCoreLink<Object?>(bytes),
    );
    yield snapshot();
    await for (final _ in _profileChanges.stream) {
      yield snapshot();
    }
  }

  @override
  Future<CoreEvent> watchSnapshot(CoreWatchRequest request) =>
      watchStream(request).first;

  @override
  Future<CorePushSink> push(CorePushRequest request) =>
      throw UnsupportedError('Push streams are not used by this test');
}
