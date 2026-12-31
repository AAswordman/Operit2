import 'package:operit2/ui/features/settings/components/SettingsSatinControls.dart';
import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:operit_ui/operit_ui.dart';
import 'package:operit2/core/bridge/OperitRuntimeBridge.dart';
import 'package:operit2/core/link/CoreLinkCodec.dart';
import 'package:operit2/core/link/CoreLinkProtocol.dart';
import 'package:operit2/core/logging/ClientLogger.dart';
import 'package:operit2/core/proxy/generated/CoreProxyClients.g.dart';
import 'package:operit2/core/proxy/generated/CoreProxyModels.g.dart' as core;
import 'package:operit2/data/preferences/UserPreferencesManager.dart';
import 'package:operit2/l10n/generated/app_localizations.dart';
import 'package:operit2/ui/common/ApiErrorText.dart';
import 'package:operit2/ui/common/components/M3LoadingIndicator.dart';
import 'package:operit2/ui/common/contributions/ToolPkgChatUiCatalog.dart';
import 'package:operit2/ui/features/settings/model/ModelSettingsPanel.dart';
import 'package:operit2/ui/features/chat/components/style/input/agent/AgentChatInputSection.dart';
import 'package:operit2/ui/features/chat/components/style/input/agent/AgentModelSelectorPopup.dart';
import 'package:operit2/ui/features/chat/viewmodel/ChatViewModel.dart';
import 'package:operit2/ui/features/settings/model/ProviderLogo.dart';
import 'package:operit2/ui/main/MainLayoutController.dart';
import 'package:operit2/ui/theme/OperitTheme.dart';
import 'support/chat_voice_input_session.dart';
import 'package:operit2/data/preferences/AppLanguage.dart';

/// Describes one authenticated model participant for the Core bridge fixture.
Map<String, Object?> _participantModel({required bool followsGlobal}) => {
  'id': 'role',
  'name': 'Fixed role',
  'followsGlobal': followsGlobal,
  'binding': {'providerId': 'test-provider', 'modelId': 'test-model'},
};

void main() {
  setUp(() => UserPreferencesManager.appLanguage.value = AppLanguage.chinese);
  tearDown(() => UserPreferencesManager.appLanguage.value = AppLanguage.system);

  testWidgets(
    'request parameters save numeric overrides and clear independently',
    (tester) async {
      tester.view.devicePixelRatio = 1;
      tester.view.physicalSize = const Size(850, 940);
      addTearDown(tester.view.reset);
      final bridge = _ModelSettingsBridge();
      final key = GlobalKey<ModelSettingsPanelState>();
      await _pumpModelSettings(tester, bridge, key);
      final l = AppLocalizations.of(key.currentContext!)!;
      await tester.tap(find.text('Test Provider'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('Test Model').last);
      await tester.pumpAndSettle();
      await tester.tap(find.text(l.settingsModelRequestParameters));
      await tester.pumpAndSettle();
      Future<void> enter(String label, String text) async {
        final row = find
            .ancestor(of: find.text(label), matching: find.byType(Column))
            .first;
        final field = find
            .descendant(of: row, matching: find.byType(TextField))
            .first;
        await tester.enterText(field, text);
        await tester.testTextInput.receiveAction(TextInputAction.done);
        await tester.pumpAndSettle();
      }

      await enter(l.settingsModelMaxTokens, '0');
      expect(bridge.parameters, isEmpty);
      await enter(l.settingsModelMaxTokens, '65536');
      await enter(l.settingsModelTemperature, '0.7');
      expect((bridge.parameters.first as Map)['apiName'], 'max_tokens');
      expect((bridge.parameters.first as Map)['currentValue'], isA<int>());
      expect((bridge.parameters.first as Map)['currentValue'], 65536);
      await enter(l.settingsModelMaxTokens, '');
      expect((bridge.parameters.first as Map)['isEnabled'], false);
      expect((bridge.parameters.last as Map)['currentValue'], 0.7);
      await tester.pumpWidget(const SizedBox.shrink());
    },
  );

  testWidgets('same-name models show and retain their full namespace', (
    tester,
  ) async {
    const id = 'Pro/deepseek-ai/DeepSeek-R1';
    final bridge = _ModelSettingsBridge();
    bridge.overrideModels = [
      bridge.buildModel('deepseek-ai/DeepSeek-R1'),
      bridge.buildModel(id),
    ];
    await _pumpModelSettings(tester, bridge, GlobalKey<ModelSettingsPanelState>());
    await tester.tap(find.text('Test Provider'));
    await tester.pumpAndSettle();
    expect(find.text('deepseek-ai'), findsOneWidget);
    expect(find.text('Pro/deepseek-ai'), findsOneWidget);
    await tester.pumpWidget(const SizedBox.shrink());
    await tester.pumpWidget(
      _themed(
        Center(
          child: AgentModelSelectorPopup(
            viewModel: ChatViewModel(bridge: bridge),
            currentChatId: 'chat',
            onDismiss: () {},
            onModelChanged: (modelId, {providerTypeId, providerName}) {},
          ),
        ),
      ),
    );
    await tester.pumpAndSettle();
    await tester.tap(find.text('Test Provider').first);
    await tester.pumpAndSettle();
    expect(find.text('DeepSeek R1'), findsNWidgets(2));
    await tester.tap(find.textContaining('Pro/deepseek-ai'));
    await tester.pumpAndSettle();
    expect(bridge.chatBindings['chat']?.modelId, id);
    await tester.pumpWidget(const SizedBox.shrink());
  });

  testWidgets('current provider wraps model badges and balance', (
    tester,
  ) async {
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.resetDevicePixelRatio);
    addTearDown(tester.view.resetPhysicalSize);
    final bridge = _ModelSettingsBridge()
      ..capabilities = const core.ModelCapabilities(
        directImage: true,
        directAudio: false,
        directVideo: false,
        toolCall: true,
      )
      ..quotaSnapshots = const [
        core.ProviderQuotaSnapshot(
          providerId: 'test-provider',
          providerName: 'Test Provider',
          providerType: core.ApiProviderType.deepseek,
          providerTypeId: 'DEEPSEEK',
          accountKind: core.QuotaAccountKind.balance,
          protocol: core.ProviderBalanceProtocol.deepseekBalance,
          status: core.QuotaProbeStatus.ok,
          balance: core.QuotaBalanceBreakdown(
            currency: 'CNY',
            totalBalance: 12.01,
            isAvailable: true,
          ),
        ),
      ];
    final key = GlobalKey<ModelSettingsPanelState>();
    for (final width in [360.0, 320.0, 960.0]) {
      tester.view.physicalSize = Size(width, 900);
      await _pumpModelSettings(tester, bridge, key);
      final l10n = AppLocalizations.of(key.currentContext!)!;
      expect(tester.takeException(), isNull, reason: 'width $width');
      expect(find.text(l10n.settingsModelCurrentMain), findsOneWidget);
      expect(find.text(l10n.settingsModelMultimodalBadge), findsOneWidget);
      expect(find.text('200K'), findsOneWidget);
      expect(find.textContaining('12.01'), findsOneWidget);
      expect(tester.getSize(find.text('Test Model')).width, greaterThan(0));
    }
  });

  testWidgets(
    'balances refresh once per visit, independently of settings edits',
    (tester) async {
      final bridge = _ModelSettingsBridge();
      core.ProviderQuotaSnapshot quota(
        String id,
        core.ProviderBalanceProtocol protocol,
      ) => core.ProviderQuotaSnapshot(
        providerId: id,
        providerName: id,
        providerType: core.ApiProviderType.siliconflow,
        providerTypeId: 'SILICONFLOW',
        accountKind: core.QuotaAccountKind.balance,
        protocol: protocol,
        status: core.QuotaProbeStatus.stale,
      );
      bridge.quotaSnapshots = [
        quota(
          'test-provider',
          core.ProviderBalanceProtocol.siliconflowUserInfo,
        ),
        quota('relay', core.ProviderBalanceProtocol.auto),
        quota('off', core.ProviderBalanceProtocol.unsupported),
        quota('local', core.ProviderBalanceProtocol.localCompute),
      ];
      final panel = ModelSettingsPanel(
        clients: GeneratedCoreProxyClients(bridge),
      );
      Future<void> show(bool active) async {
        await tester.pumpWidget(
          _themed(
            MainScreenActivityScope(isCurrentScreen: active, child: panel),
          ),
        );
        await tester.pumpAndSettle();
      }

      await show(false);
      expect(bridge.quotaRequests, isEmpty);
      for (var visit = 1; visit <= 2; visit++) {
        await show(true);
        expect(find.textContaining('34.56'), findsOneWidget);
        bridge.emitProfiles();
        await tester.pumpAndSettle();
        await show(false);
        expect(bridge.quotaRequests, ['test-provider', 'relay']);
        bridge.quotaRequests.clear();
      }
      await tester.pumpWidget(const SizedBox.shrink());
    },
  );

  testWidgets('function model mappings expand without decoding errors', (
    tester,
  ) async {
    tester.view.devicePixelRatio = 1;
    tester.view.physicalSize = const Size(1600, 1000);
    addTearDown(tester.view.resetDevicePixelRatio);
    addTearDown(tester.view.resetPhysicalSize);
    final key = GlobalKey<ModelSettingsPanelState>();
    await _pumpModelSettings(tester, _ModelSettingsBridge(), key);
    final l10n = AppLocalizations.of(key.currentContext!)!;
    final section = find.text(l10n.settingsModelFunctionMappingsSection);
    await tester.ensureVisible(section);
    await tester.tap(section);
    await tester.pumpAndSettle();
    expect(tester.takeException(), isNull);
    final advanced = find.text(l10n.settingsModelAdvancedConfigurations(6));
    await tester.ensureVisible(advanced);
    await tester.tap(advanced);
    await tester.pumpAndSettle();
    expect(tester.takeException(), isNull);
  });

  for (final transferredSnapshots in [false, true]) {
    test(
      'function binding keys support iteration and lookup with transferred snapshots=$transferredSnapshots',
      () async {
        final bridge = _ModelSettingsBridge()
          ..transferredSnapshots = transferredSnapshots;
        final bindings = StreamIterator(
          GeneratedCoreProxyClients(
            bridge,
          ).preferencesFunctionalConfigManager.functionModelBindingFlow(),
        );
        addTearDown(bindings.cancel);
        expect(await bindings.moveNext(), isTrue);
        expect(
          bindings.current.keys,
          unorderedEquals(core.FunctionType.values),
        );
        for (final function in core.FunctionType.values) {
          expect(bindings.current.containsKey(function), isTrue);
          expect(
            bindings.current[function]!.toJson(),
            _ModelSettingsBridge.binding.toJson(),
          );
        }
        expect(
          bindings.current.entries,
          hasLength(core.FunctionType.values.length),
        );

        const summary = core.FunctionModelBinding(
          providerId: 'summary-provider',
          modelId: 'summary-model',
          followsChat: false,
        );
        final next = bindings.moveNext();
        await pumpEventQueue();
        bridge.emitBindings({
          for (final type in core.FunctionType.values)
            type: type == core.FunctionType.summary
                ? summary
                : _ModelSettingsBridge.binding,
        });
        expect(await next, isTrue);
        expect(
          bindings.current[core.FunctionType.summary]!.toJson(),
          summary.toJson(),
        );
        expect(
          bindings.current[core.FunctionType.chat]!.toJson(),
          _ModelSettingsBridge.binding.toJson(),
        );
      },
    );
  }

  for (final initialSize in [const Size(600, 900), const Size(900, 600)]) {
    testWidgets('provider actions survive rotation from $initialSize', (
      tester,
    ) async {
      tester.view.devicePixelRatio = 1;
      tester.view.physicalSize = initialSize;
      addTearDown(tester.view.resetDevicePixelRatio);
      addTearDown(tester.view.resetPhysicalSize);
      final bridge = _ObservableModelSettingsBridge();
      addTearDown(bridge.close);
      bridge.overrideModels = [
        bridge.buildModel('test-model'),
        bridge.buildModel('second-model'),
      ];
      await tester.pumpWidget(
        _themed(
          LayoutBuilder(
            builder: (context, constraints) {
              final panel = ModelSettingsPanel(
                clients: GeneratedCoreProxyClients(bridge),
              );
              // SettingsScreen reparents its detail pane at this breakpoint.
              return constraints.maxWidth >= 760
                  ? Row(children: [Expanded(child: panel)])
                  : panel;
            },
          ),
        ),
      );
      await tester.pumpAndSettle();
      final original = tester.state<ModelSettingsPanelState>(
        find.byType(ModelSettingsPanel),
      );
      final l10n = AppLocalizations.of(original.context)!;
      final closeTooltip = MaterialLocalizations.of(
        original.context,
      ).closeButtonTooltip;
      await tester.tap(find.text('Test Provider'));
      await tester.pumpAndSettle();

      tester.view.physicalSize = Size(initialSize.height, initialSize.width);
      await tester.pumpAndSettle();
      expect(original.mounted, isFalse);
      await tester.tap(find.text(l10n.settingsModelSetCurrentActive));
      await tester.pumpAndSettle();
      expect(bridge.chatBinding.modelId, 'second-model');
      expect(bridge.modelSelectionWrites, 1);
      expect(tester.takeException(), isNull);
      expect(find.byType(SatinModalShell), findsOneWidget);
      final replacement = tester.state<ModelSettingsPanelState>(
        find.byType(ModelSettingsPanel, skipOffstage: false),
      );
      expect(
        (await replacement.loadFuture).chatBinding.modelId,
        'second-model',
      );

      // Exercise another context-dependent action on the same surviving route.
      await _chooseModelAddAction(tester, l10n, l10n.settingsModelAddManual);
      await tester.pumpAndSettle();
      await tester.enterText(find.byType(TextFormField), 'rotated-model');
      await tester.tap(find.text(l10n.save));
      await tester.pumpAndSettle();
      expect(bridge.createdCustomModels, [('test-provider', 'rotated-model')]);
      expect(find.text('Rotated Model'), findsOneWidget);
      expect(
        (await replacement.loadFuture).providers.single.models.map(
          (model) => model.id,
        ),
        contains('rotated-model'),
      );
      expect(tester.takeException(), isNull);

      await tester.tap(find.byTooltip(closeTooltip).last);
      await tester.pumpAndSettle();
      await tester.tap(find.text('Test Provider'));
      await tester.pumpAndSettle();
      expect(find.text('Rotated Model'), findsOneWidget);
      expect(tester.takeException(), isNull);
    });
  }

  testWidgets(
    'local gateway can be selected and saved with its device routing hint',
    (tester) async {
      UserPreferencesManager.appLanguage.value = AppLanguage.english;
      final bridge = _ModelSettingsBridge();
      final key = GlobalKey<ModelSettingsPanelState>();
      await _pumpModelSettings(tester, bridge, key);
      final l10n = AppLocalizations.of(key.currentContext!)!;
      await tester.tap(find.text('Test Provider'));
      await tester.pumpAndSettle();
      await tester.tap(find.byTooltip(l10n.settingsModelEditProvider));
      await tester.pumpAndSettle();
      await tester.tap(
        find
            .descendant(
              of: find.byType(SatinModalShell).last,
              matching: find.text('OpenAI'),
            )
            .last,
      );
      await tester.pumpAndSettle();
      await tester.tap(find.text('Local Gateway').last);
      await tester.pumpAndSettle();
      expect(find.text(l10n.settingsModelLocalGatewayHint), findsOneWidget);
      expect(find.text('http://127.0.0.1:8000/v1/responses'), findsOneWidget);
      await tester.tap(find.text(l10n.save).last);
      await tester.pumpAndSettle();
      expect(bridge.savedProvider?.providerTypeId, 'LOCAL_GATEWAY');
      expect(
        bridge.savedProvider?.endpoint,
        'http://127.0.0.1:8000/v1/responses',
      );
      expect(bridge.savedProvider?.models.single.id, 'test-model');
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'thinking changes refresh the open composer model popup without dismissing it',
    (tester) async {
      final bridge = _ObservableModelSettingsBridge();
      addTearDown(bridge.close);
      final controller = TextEditingController();
      final focus = FocusNode();
      addTearDown(controller.dispose);
      addTearDown(focus.dispose);
      await tester.pumpWidget(
        _themed(
          Align(
            alignment: Alignment.bottomCenter,
            child: AgentChatInputSection(
              controller: controller,
              focusNode: focus,
              isLoading: false,
              inputState: AlwaysStoppedAnimation(core.InputProcessingState.idle()),
              viewModel: ChatViewModel(bridge: bridge),
              currentChatId: 'thinking-chat',
              onSendMessage: () {},
              onQueueMessage: () {},
              onCancelMessage: () {},
              voiceInput: createIdleVoiceInputSession(),
            ),
          ),
        ),
      );
      await tester.pumpAndSettle();
      final selector = find.byType(ThemeComposerModelSelector);
      final popup = find.byType(AgentModelSelectorPopup);
      await tester.tap(selector);
      await tester.pumpAndSettle();
      final popupState = tester.state(popup);
      final slider = find.byType(AgentThinkingSliderRow);
      final sliderState = tester.state(slider);
      final track = tester.getRect(find.byKey(AgentThinkingSliderRow.trackKey));

      await tester.tapAt(track.center);
      await tester.pumpAndSettle();
      expect(bridge.thinkingLevel, core.ThinkingLevel.medium);
      expect(popup, findsOneWidget);
      expect(tester.state(popup), same(popupState));
      expect(tester.state(slider), same(sliderState));
      expect(tester.widget<AgentThinkingSliderRow>(slider).stop, 1);

      await tester.tapAt(Offset(track.right - 12.5, track.center.dy));
      await tester.pumpAndSettle();
      expect(bridge.thinkingLevel, core.ThinkingLevel.high);
      expect(tester.state(slider), same(sliderState));
      expect(tester.widget<AgentThinkingSliderRow>(slider).stop, 2);

      bridge.thinkingLevel = core.ThinkingLevel.low;
      bridge.emitProfiles();
      await tester.pumpAndSettle();
      expect(tester.state(popup), same(popupState));
      expect(tester.widget<AgentThinkingSliderRow>(slider).stop, 0);

      await tester.tapAt(const Offset(20, 20));
      await tester.pumpAndSettle();
      expect(popup, findsNothing);
      await tester.tap(selector);
      await tester.pumpAndSettle();
      await tester.tap(find.byType(AgentModelProviderRow));
      await tester.pumpAndSettle();
      expect(popup, findsNothing);
      expect(bridge.modelSelectionWrites, 1);
      expect(tester.takeException(), isNull);
      await tester.pumpWidget(const SizedBox.shrink());
    },
  );

  for (final missingProvider in [true, false]) {
    testWidgets(
      'composer selection isolates an ${missingProvider ? 'initial' : 'existing'} chat from global settings',
      (tester) async {
        final bridge = _ModelSettingsBridge()
          ..chatBinding = core.FunctionModelBinding(
            providerId: missingProvider ? 'removed-provider' : 'test-provider',
            modelId: 'removed-model',
            followsChat: false,
          );
        var dismissed = false;
        String? selectedModel;
        await tester.pumpWidget(
          _themed(
            Center(
              child: AgentModelSelectorPopup(
                viewModel: ChatViewModel(bridge: bridge),
                currentChatId: missingProvider ? null : 'existing-chat',
                onDismiss: () => dismissed = true,
                onModelChanged: (modelId, {providerTypeId, providerName}) =>
                    selectedModel = modelId,
              ),
            ),
          ),
        );
        await tester.pumpAndSettle();
        expect(bridge.thinkingCalls, 0);
        expect(find.byType(AgentThinkingLevelRow), findsNothing);
        expect(tester.takeException(), isNull);
        await tester.tap(find.byType(AgentModelProviderRow));
        await tester.pumpAndSettle();
        expect(selectedModel, 'test-model');
        final chatId = missingProvider ? 'created-chat' : 'existing-chat';
        expect(bridge.chatBindings[chatId]?.providerId, 'test-provider');
        expect(bridge.chatBindings[chatId]?.modelId, 'test-model');
        expect(
          bridge.chatBinding.providerId,
          missingProvider ? 'removed-provider' : 'test-provider',
        );
        expect(bridge.chatBinding.modelId, 'removed-model');
        final selection = await ToolPkgChatUiCatalog(
          clients: GeneratedCoreProxyClients(bridge),
        ).loadModelSelection(chatId: 'another-chat');
        expect(selection.singleBinding?.modelId, 'removed-model');
        expect(find.textContaining('跟随全局'), findsNothing);
        expect(dismissed, isTrue);
        expect(tester.takeException(), isNull);
        await tester.pumpWidget(const SizedBox.shrink());
      },
    );
  }
  testWidgets('embedded model menu changes only its originating chat', (
    tester,
  ) async {
    final bridge = _ModelSettingsBridge()
      ..chatBinding = const core.FunctionModelBinding(
        providerId: 'global-provider',
        modelId: 'global-model',
        followsChat: false,
      );
    var dismissed = false;
    await tester.pumpWidget(
      _themed(
        Center(
          child: AgentModelMenuSection(
            viewModel: ChatViewModel(bridge: bridge),
            currentChatId: 'embedded-chat',
            onDismiss: () => dismissed = true,
          ),
        ),
      ),
    );
    await tester.pumpAndSettle();
    await tester.tap(find.text('模型'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('选择模型'));
    await tester.pumpAndSettle();
    await tester.tap(find.byType(AgentModelProviderRow));
    await tester.pumpAndSettle();
    expect(bridge.chatBindings['embedded-chat']?.modelId, 'test-model');
    expect(bridge.chatBinding.modelId, 'global-model');
    expect(dismissed, isTrue);
    expect(tester.takeException(), isNull);
  });

  testWidgets(
    'fixed conversation shows its actual model and prevents a global switch',
    (tester) async {
      final bridge = _ModelSettingsBridge()
        ..chatBinding = const core.FunctionModelBinding(
          providerId: 'other-provider',
          modelId: 'expensive-global-model',
          followsChat: false,
        )
        ..participantModels = [_participantModel(followsGlobal: false)];
      await tester.pumpWidget(
        _themed(
          Center(
            child: AgentModelSelectorPopup(
              viewModel: ChatViewModel(bridge: bridge),
              currentChatId: 'fixed-chat',
              onDismiss: () {},
              onModelChanged: (id, {providerTypeId, providerName}) {},
            ),
          ),
        ),
      );
      await tester.pumpAndSettle();
      expect(bridge.requestedModelChatId, 'fixed-chat');
      expect(find.text('Test Model'), findsOneWidget);
      expect(find.text('Expensive Global Model'), findsNothing);
      expect(find.textContaining('固定模型'), findsWidgets);
      expect(bridge.thinkingCalls, 1);
      expect(bridge.modelSelectionWrites, 0);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'model selection rechecks fixed binding before applying a stale global picker choice',
    (tester) async {
      final bridge = _ModelSettingsBridge()
        ..participantModels = [_participantModel(followsGlobal: true)];
      await tester.pumpWidget(
        _themed(
          Center(
            child: AgentModelSelectorPopup(
              viewModel: ChatViewModel(bridge: bridge),
              currentChatId: 'changed-chat',
              onDismiss: () {},
              onModelChanged: (id, {providerTypeId, providerName}) {},
            ),
          ),
        ),
      );
      await tester.pumpAndSettle();
      expect(find.byType(AgentModelProviderRow), findsOneWidget);
      bridge.participantModels = [_participantModel(followsGlobal: false)];
      await tester.tap(find.byType(AgentModelProviderRow));
      await tester.pumpAndSettle();
      expect(bridge.modelSelectionWrites, 0);
      expect(find.textContaining('当前会话包含固定模型'), findsOneWidget);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'mixed group lists all sender models without choosing one or editing global thinking',
    (tester) async {
      final bridge = _ModelSettingsBridge()
        ..participantModels = [
          _participantModel(followsGlobal: true),
          {
            'id': 'second',
            'name': 'Second role',
            'followsGlobal': false,
            'binding': {
              'providerId': 'second-provider',
              'modelId': 'second-model',
            },
          },
        ];
      await tester.pumpWidget(
        _themed(
          Center(
            child: AgentModelMenuSection(
              viewModel: ChatViewModel(bridge: bridge),
              currentChatId: 'group-chat',
              onDismiss: () {},
            ),
          ),
        ),
      );
      await tester.pumpAndSettle();
      expect(find.text('Test Model'), findsOneWidget);
      expect(find.text('Second Model'), findsOneWidget);
      expect(bridge.thinkingCalls, 0);
      expect(bridge.modelSelectionWrites, 0);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'composer changes actual models when switching between fixed and global chats',
    (tester) async {
      final bridge = _ObservableModelSettingsBridge()
        ..chatBinding = const core.FunctionModelBinding(
          providerId: 'global-provider',
          modelId: 'global-model',
          followsChat: false,
        )
        ..participantModels = [_participantModel(followsGlobal: false)];
      addTearDown(bridge.close);
      final controller = TextEditingController();
      final focus = FocusNode();
      addTearDown(controller.dispose);
      addTearDown(focus.dispose);
      final viewModel = ChatViewModel(bridge: bridge);
      var chatId = 'fixed-chat';
      late StateSetter update;
      await tester.pumpWidget(
        _themed(
          StatefulBuilder(
            builder: (context, setState) {
              update = setState;
              return AgentChatInputSection(
                controller: controller,
                focusNode: focus,
                isLoading: false,
                inputState: AlwaysStoppedAnimation(core.InputProcessingState.idle()),
                viewModel: viewModel,
                currentChatId: chatId,
                onSendMessage: () {},
                onQueueMessage: () {},
                onCancelMessage: () {},
                voiceInput: createIdleVoiceInputSession(),
              );
            },
          ),
        ),
      );
      await tester.pumpAndSettle();
      expect(find.text('固定 · Test Model'), findsOneWidget);
      expect(find.text('Global Model'), findsNothing);
      bridge.participantModels = [
        {
          'id': 'model:chat',
          'name': 'Only model',
          'followsGlobal': true,
          'binding': {
            'providerId': 'global-provider',
            'modelId': 'global-model',
          },
        },
      ];
      update(() => chatId = 'global-chat');
      await tester.pumpAndSettle();
      expect(find.text('Global Model'), findsOneWidget);
      expect(find.text('固定 · Test Model'), findsNothing);
      expect(bridge.requestedModelChatId, 'global-chat');
      expect(tester.takeException(), isNull);
      await tester.pumpWidget(const SizedBox.shrink());
    },
  );

  setUp(ClientLogger.initialize);

  testWidgets(
    'provider editor validates and persists accounts in the main form',
    (tester) async {
      final bridge = _ModelSettingsBridge();
      final panelKey = GlobalKey<ModelSettingsPanelState>();
      await _pumpModelSettings(tester, bridge, panelKey);
      final l10n = AppLocalizations.of(panelKey.currentContext!)!;
      await tester.tap(find.text('Test Provider'));
      await tester.pumpAndSettle();
      await tester.tap(find.byTooltip(l10n.settingsModelEditProvider));
      await tester.pumpAndSettle();
      expect(find.text(l10n.settingsAdvanced).last, findsOneWidget);
      await tester.tap(find.text(l10n.save).last);
      await tester.pumpAndSettle();
      expect(bridge.savedProvider, isNull);
      expect(find.text(l10n.settingsModelPoolNoEligible), findsWidgets);
      await tester.tap(find.byTooltip(l10n.settingsModelAddApiKey).last);
      await tester.pumpAndSettle();
      await tester.enterText(
        find.byKey(const ValueKey('pool-key-input')).last,
        'first-key\nsecond-key',
      );
      await tester.pump();
      await tester.tap(find.text(l10n.settingsSectionAdd).last);
      await tester.pumpAndSettle();
      expect(bridge.savedProvider, isNull);
      await tester.tap(find.text(l10n.save).last);
      await tester.pumpAndSettle();
      final saved = bridge.savedProvider!;
      expect(saved.id, bridge.provider.id);
      expect(saved.models.single.id, 'test-model');
      expect(saved.useMultipleApiKeys, isTrue);
      expect(saved.apiKey, 'first-key');
      expect(saved.apiKeyPool.map((entry) => entry.key), [
        'first-key',
        'second-key',
      ]);
      expect(saved.apiKeyPool.map((entry) => entry.id).toSet(), hasLength(2));
      expect(tester.takeException(), isNull);
    },
  );
  for (final fromWorkspace in [false, true]) {
    testWidgets(
      'creating another provider of the same type is independent (workspace=$fromWorkspace)',
      (tester) async {
        final bridge = _ModelSettingsBridge();
        final panelKey = GlobalKey<ModelSettingsPanelState>();
        await _pumpModelSettings(tester, bridge, panelKey);
        final l10n = AppLocalizations.of(panelKey.currentContext!)!;
        if (fromWorkspace) {
          await tester.tap(find.text('Test Provider'));
          await tester.pumpAndSettle();
          await tester.tap(
            find.text(l10n.settingsModelAddDuplicateProvider('Test Provider')),
          );
        } else {
          await tester.tap(find.byTooltip(l10n.settingsModelAddProvider));
          await tester.pumpAndSettle();
          await tester.tap(find.text('OpenAI'));
        }
        await tester.pumpAndSettle();
        final endpoint = find.widgetWithText(
          TextFormField,
          l10n.settingsModelApiEndpoint,
        );
        await tester.enterText(endpoint, 'https://another.example/v1');
        await tester.tap(find.byTooltip(l10n.settingsModelAddApiKey).last);
        await tester.pumpAndSettle();
        await tester.enterText(
          find.byKey(const ValueKey('pool-key-input')).last,
          'another-account',
        );
        await tester.pump();
        await tester.tap(find.text(l10n.settingsSectionAdd).last);
        await tester.pumpAndSettle();
        await tester.tap(find.text(l10n.save).last);
        await tester.pump();
        await tester.pump(const Duration(milliseconds: 400));
        expect(bridge.provider.endpoint, 'https://example.com/v1');
        expect(bridge.addedAccount, isNull);
        expect(bridge.savedProvider, isNull);
        expect(bridge.createdProvider?.id, isNot(bridge.provider.id));
        expect(bridge.createdProvider?.endpoint, 'https://another.example/v1');
        expect(bridge.createdProvider?.apiKey, 'another-account');
        expect(bridge.createdProvider?.name, 'OpenAI');
        expect(bridge.createdProvider?.maxConcurrentRequests, 0);
        expect(tester.takeException(), isNull);
      },
    );
  }
  testWidgets('model picker opens with a loading indicator immediately', (
    tester,
  ) async {
    final gate = Completer<void>();
    final bridge = _ModelSettingsBridge()..availableModelsGate = gate;
    final panelKey = GlobalKey<ModelSettingsPanelState>();
    await _pumpModelSettings(tester, bridge, panelKey);
    final l10n = AppLocalizations.of(panelKey.currentContext!)!;
    await tester.tap(find.text('Test Provider'));
    await tester.pumpAndSettle();
    await _chooseModelAddAction(tester, l10n, l10n.settingsModelAddFromList);
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 400));
    expect(find.byType(Dialog), findsWidgets);
    expect(find.byType(M3LoadingIndicator), findsOneWidget);
    expect(find.text('New Model'), findsNothing);
    gate.complete();
    await tester.pumpAndSettle();
    expect(find.byType(M3LoadingIndicator), findsNothing);
    expect(find.text('New Model'), findsOneWidget);
    expect(tester.takeException(), isNull);
  });
  for (final downloadedAt in <int?>[null, 1794000000000]) {
    testWidgets(
      'catalog update failure keeps model picker usable at $downloadedAt',
      (tester) async {
        final bridge = _ModelSettingsBridge()..catalogUpdatedAt = downloadedAt;
        final panelKey = GlobalKey<ModelSettingsPanelState>();
        await _pumpModelSettings(tester, bridge, panelKey);
        final l10n = AppLocalizations.of(panelKey.currentContext!)!;
        await tester.tap(find.text('Test Provider'));
        await tester.pumpAndSettle();
        await _chooseModelAddAction(
          tester,
          l10n,
          l10n.settingsModelAddFromList,
        );
        await tester.pumpAndSettle();
        expect(find.text('New Model'), findsOneWidget);
        expect(find.textContaining('fixture catalog offline'), findsNothing);
        if (downloadedAt == null) {
          expect(find.text(l10n.settingsModelCatalogBundled), findsOneWidget);
        }
        await tester.tap(find.text(l10n.settingsModelCatalogRetry));
        await tester.pumpAndSettle();
        expect(bridge.catalogRefreshCalls, 1);
        expect(find.text('New Model'), findsOneWidget);
        expect(find.textContaining('fixture catalog offline'), findsNothing);
        expect(tester.takeException(), isNull);
      },
    );
  }
  testWidgets(
    'empty provider can add one selected model and one manual model',
    (tester) async {
      tester.view.devicePixelRatio = 1;
      tester.view.physicalSize = const Size(390, 780);
      addTearDown(tester.view.resetDevicePixelRatio);
      addTearDown(tester.view.resetPhysicalSize);
      final bridge = _ModelSettingsBridge()
        ..overrideModels = []
        ..availableModelIds = ['new-model', 'another-model'];
      final panelKey = GlobalKey<ModelSettingsPanelState>();
      await _pumpModelSettings(tester, bridge, panelKey);
      final l10n = AppLocalizations.of(panelKey.currentContext!)!;
      await tester.tap(find.text('Test Provider'));
      await tester.pumpAndSettle();
      expect(
        find.descendant(
          of: find.byType(SatinModalShell),
          matching: find.text(l10n.settingsModelNoModels),
        ),
        findsOneWidget,
      );
      expect(find.text(l10n.settingsModelSyncModels), findsNothing);
      await tester.tap(find.text(l10n.settingsModelAddModel));
      await tester.pumpAndSettle();
      expect(find.text(l10n.settingsModelSyncModels), findsOneWidget);
      await tester.sendKeyEvent(LogicalKeyboardKey.escape);
      await tester.pumpAndSettle();

      await _chooseModelAddAction(tester, l10n, l10n.settingsModelAddManual);
      await tester.pumpAndSettle();
      await tester.enterText(find.byType(TextFormField), ' manual-model ');
      await tester.tap(find.text(l10n.save));
      await tester.pumpAndSettle();
      expect(bridge.createdCustomModels, [('test-provider', 'manual-model')]);
      expect(bridge.availableModelsCalls, 0);

      await _chooseModelAddAction(tester, l10n, l10n.settingsModelAddFromList);
      await tester.pumpAndSettle();
      expect(bridge.availableModelsCalls, 1);
      expect(find.text('Another Model'), findsOneWidget);
      await tester.enterText(find.byType(TextField), 'new-');
      await tester.pumpAndSettle();
      expect(find.text('Another Model'), findsNothing);
      await tester.tap(find.text('New Model'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('${l10n.settingsModelAddModelShort} (1)'));
      await tester.pumpAndSettle();

      expect(bridge.addedAvailableModels, [('test-provider', 'new-model')]);
      expect(bridge.syncModelsCalls, 0);
      expect(bridge.provider.models.map((model) => model.id), [
        'manual-model',
        'new-model',
      ]);
      expect(find.text('New Model'), findsOneWidget);
      expect(find.text(l10n.settingsModelAddModel), findsOneWidget);
      expect(find.text(l10n.settingsModelTestAll), findsOneWidget);
      await tester.tap(find.text(l10n.settingsModelSelect));
      await tester.pumpAndSettle();
      expect(find.text(l10n.settingsModelCheckAll), findsOneWidget);
      expect(find.text(l10n.settingsModelAddModel), findsNothing);
      expect(tester.takeException(), isNull);
    },
  );
  testWidgets('deleting a full model selection sends one request', (
    tester,
  ) async {
    final bridge = _ModelSettingsBridge();
    final extras = List.generate(
      373,
      (index) => bridge.buildModel('extra-$index'),
    );
    bridge.overrideModels = [bridge.model, ...extras];
    final key = GlobalKey<ModelSettingsPanelState>();
    await _pumpModelSettings(tester, bridge, key);
    final l10n = AppLocalizations.of(key.currentContext!)!;
    await tester.tap(find.text('Test Provider'));
    await tester.pumpAndSettle();
    await tester.tap(find.text(l10n.settingsModelSelect));
    await tester.pumpAndSettle();
    final toolbar = find
        .ancestor(
          of: find.text(l10n.settingsModelCheckAll),
          matching: find.byType(Row),
        )
        .first;
    await tester.tap(
      find.descendant(of: toolbar, matching: find.byType(InkWell)).first,
    );
    await tester.pumpAndSettle();
    await tester.tap(find.text(l10n.delete).last);
    await tester.pumpAndSettle();
    expect(find.text(l10n.settingsModelDeleteModelsTitle(373)), findsOneWidget);
    expect(
      find.text(l10n.settingsModelDeleteModelsKept(1, bridge.model.id)),
      findsOneWidget,
    );
    await tester.tap(find.widgetWithText(FilledButton, l10n.delete));
    await tester.pumpAndSettle();
    expect(bridge.deletedModelBatches, [
      extras.map((model) => model.id).toList(),
    ]);
    expect(bridge.provider.models.single.id, bridge.model.id);
    expect(find.text(l10n.settingsModelDeletedCount(373)), findsOneWidget);
  });
  testWidgets(
    'sync provider models replaces stale non-custom models and preserves custom models',
    (tester) async {
      final bridge = _ModelSettingsBridge();
      bridge.overrideModels = [
        bridge.buildModel('stale-model'),
        bridge.buildModel('custom-model', custom: true),
      ];
      bridge.syncHandler = (_) {
        bridge.overrideModels = [
          bridge.buildModel('custom-model', custom: true),
          bridge.buildModel('fresh-model'),
        ];
        return const core.ProviderModelSyncResult(
          addedCount: 1,
          removedCount: 1,
          keptCustomCount: 1,
          totalCount: 2,
          bindingAdjustments: [],
        );
      };
      final panelKey = GlobalKey<ModelSettingsPanelState>();
      await _pumpModelSettings(tester, bridge, panelKey);
      final l10n = AppLocalizations.of(panelKey.currentContext!)!;
      await tester.tap(find.text('Test Provider'));
      await tester.pumpAndSettle();
      final dialog = find.byType(SatinModalShell);
      expect(
        find.descendant(of: dialog, matching: find.text('Stale Model')),
        findsOneWidget,
      );
      expect(
        find.descendant(of: dialog, matching: find.text('Custom Model')),
        findsOneWidget,
      );
      expect(find.text(l10n.settingsModelCustomBadge), findsOneWidget);

      await _chooseModelAddAction(tester, l10n, l10n.settingsModelSyncModels);
      await tester.pumpAndSettle();

      expect(bridge.syncModelsCalls, 1);
      expect(
        find.descendant(of: dialog, matching: find.text('Stale Model')),
        findsNothing,
      );
      expect(
        find.descendant(of: dialog, matching: find.text('Fresh Model')),
        findsOneWidget,
      );
      expect(
        find.descendant(of: dialog, matching: find.text('Custom Model')),
        findsOneWidget,
      );
      expect(find.text(l10n.settingsModelCustomBadge), findsOneWidget);
      expect(find.text(l10n.settingsModelSyncSummary(1, 1, 1)), findsOneWidget);
      expect(tester.takeException(), isNull);
    },
  );
  testWidgets(
    'sync provider models notifies binding switches and missing replacements',
    (tester) async {
      final bridge = _ModelSettingsBridge();
      bridge.syncHandler = (_) {
        bridge.overrideModels = [bridge.buildModel('fresh-model')];
        bridge.chatBinding = const core.FunctionModelBinding(
          providerId: 'test-provider',
          modelId: 'fresh-model',
          followsChat: false,
        );
        return const core.ProviderModelSyncResult(
          addedCount: 1,
          removedCount: 1,
          keptCustomCount: 0,
          totalCount: 1,
          bindingAdjustments: [
            core.ModelBindingAdjustment(
              functionType: core.FunctionType.chat,
              previousModelId: 'test-model',
              newModelId: 'fresh-model',
            ),
          ],
        );
      };
      final panelKey = GlobalKey<ModelSettingsPanelState>();
      await _pumpModelSettings(tester, bridge, panelKey);
      final l10n = AppLocalizations.of(panelKey.currentContext!)!;
      await tester.tap(find.text('Test Provider'));
      await tester.pumpAndSettle();

      await _chooseModelAddAction(tester, l10n, l10n.settingsModelSyncModels);
      await tester.pumpAndSettle();
      expect(
        find.text(l10n.settingsModelSyncSwitchedBinding(1, 1, 'fresh-model')),
        findsOneWidget,
      );

      bridge.syncHandler = (_) {
        bridge.overrideModels = const [];
        return const core.ProviderModelSyncResult(
          addedCount: 0,
          removedCount: 1,
          keptCustomCount: 0,
          totalCount: 0,
          bindingAdjustments: [
            core.ModelBindingAdjustment(
              functionType: core.FunctionType.chat,
              previousModelId: 'fresh-model',
              newModelId: null,
            ),
          ],
        );
      };
      await _chooseModelAddAction(tester, l10n, l10n.settingsModelSyncModels);
      await tester.pumpAndSettle();
      expect(
        find.text(l10n.settingsModelSyncMissingBinding(1)),
        findsOneWidget,
      );
      expect(tester.takeException(), isNull);
    },
  );
  testWidgets(
    'sync failure dialog offers custom model input and shows created model',
    (tester) async {
      final bridge = _ModelSettingsBridge()
        ..syncModelsError = 'HTTP 502 bad gateway';
      final panelKey = GlobalKey<ModelSettingsPanelState>();
      await _pumpModelSettings(tester, bridge, panelKey);
      final l10n = AppLocalizations.of(panelKey.currentContext!)!;
      await tester.tap(find.text('Test Provider'));
      await tester.pumpAndSettle();

      await _chooseModelAddAction(tester, l10n, l10n.settingsModelSyncModels);
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 400));
      expect(find.byType(AlertDialog), findsOneWidget);

      await tester.tap(
        find.descendant(
          of: find.byType(AlertDialog),
          matching: find.text(l10n.settingsModelCustomModel),
        ),
      );
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 400));

      await tester.enterText(find.byType(TextFormField), 'manual-model');
      await tester.tap(find.text(l10n.save));
      await tester.pumpAndSettle();

      expect(bridge.createdCustomModels, [('test-provider', 'manual-model')]);
      expect(find.text('Manual Model'), findsOneWidget);
      expect(find.text(l10n.settingsModelCustomBadge), findsOneWidget);
      expect(tester.takeException(), isNull);
    },
  );
  for (final success in [true, false]) {
    testWidgets(
      'completed ${success ? 'passed' : 'failed'} connection checks restore after reopening settings',
      (tester) async {
        final bridge = _ModelSettingsBridge()..connectionTestSucceeds = success;
        var panelKey = GlobalKey<ModelSettingsPanelState>();
        await _pumpModelSettings(tester, bridge, panelKey);
        final l10n = AppLocalizations.of(panelKey.currentContext!)!;
        final closeTooltip = MaterialLocalizations.of(
          panelKey.currentContext!,
        ).closeButtonTooltip;
        final statusLabel = success
            ? l10n.settingsModelConnectionTestPassed
            : l10n.settingsModelConnectionTestFailed;
        final status = find.byWidgetPredicate(
          (widget) =>
              widget is Semantics && widget.properties.label == statusLabel,
        );

        await tester.tap(find.text('Test Provider'));
        await tester.pumpAndSettle();
        expect(status, findsNothing);
        await tester.tap(find.text(l10n.settingsModelTestAll));
        await tester.pumpAndSettle();
        expect(status, findsOneWidget);
        expect(bridge.connectionTestCalls, 1);
        await tester.tap(find.byTooltip(closeTooltip).last);
        await tester.pumpAndSettle();

        panelKey = GlobalKey<ModelSettingsPanelState>();
        await _pumpModelSettings(tester, bridge, panelKey);
        await tester.tap(find.text('Test Provider'));
        await tester.pumpAndSettle();
        expect(status, findsOneWidget);
        expect(bridge.connectionTestCalls, 1);
        if (!success) {
          await tester.tap(status);
          await tester.pumpAndSettle();
          expect(
            find.text(apiErrorText(bridge.connectionTestError, l10n)),
            findsOneWidget,
          );
          // A tooltip inside the result bubble must be able to resolve its
          // anchor during layout, before the bubble is painted.
          await tester.longPress(find.byTooltip(l10n.settingsModelCopyError));
          await tester.pumpAndSettle();
          expect(find.text(l10n.settingsModelCopyError), findsOneWidget);
        }
        expect(tester.takeException(), isNull);
      },
    );
  }

  for (final statusCode in [402, 429]) {
    testWidgets(
      'restricted $statusCode results persist without counting as failures',
      (tester) async {
        final bridge = _ModelSettingsBridge()
          ..connectionTestSucceeds = false
          ..connectionTestError =
              'request failed: $statusCode: upstream restriction';
        final panelKey = GlobalKey<ModelSettingsPanelState>();
        await _pumpModelSettings(tester, bridge, panelKey);
        final l10n = AppLocalizations.of(panelKey.currentContext!)!;
        final closeTooltip = MaterialLocalizations.of(
          panelKey.currentContext!,
        ).closeButtonTooltip;
        final restricted = find.byWidgetPredicate(
          (widget) =>
              widget is Semantics &&
              widget.properties.label ==
                  l10n.settingsModelConnectionTestRestricted,
        );
        await tester.tap(find.text('Test Provider'));
        await tester.pumpAndSettle();
        await tester.tap(find.text(l10n.settingsModelTestAll));
        await tester.pumpAndSettle();
        expect(restricted, findsOneWidget);
        expect(
          find.text(l10n.settingsModelTestSummaryWithRestricted(0, 0, 1)),
          findsOneWidget,
        );
        expect(bridge.connectionTestCalls, 1);
        await tester.tap(find.byTooltip(closeTooltip).last);
        await tester.pumpAndSettle();
        await tester.tap(find.text('Test Provider'));
        await tester.pumpAndSettle();
        expect(restricted, findsOneWidget);
        expect(bridge.connectionTestCalls, 1);
        await tester.tap(restricted);
        await tester.pumpAndSettle();
        final reason = statusCode == 402
            ? l10n.settingsModelTestCreditRestricted
            : l10n.settingsModelTestRateRestricted;
        expect(
          find.text('${l10n.settingsModelTestItemChat} · $reason'),
          findsOneWidget,
        );
        expect(tester.takeException(), isNull);
      },
    );
  }

  testWidgets('checks completed after closing the dialog restore on reopen', (
    tester,
  ) async {
    final gate = Completer<void>();
    final bridge = _ModelSettingsBridge()..connectionTestGate = gate;
    final panelKey = GlobalKey<ModelSettingsPanelState>();
    await _pumpModelSettings(tester, bridge, panelKey);
    final l10n = AppLocalizations.of(panelKey.currentContext!)!;
    final closeTooltip = MaterialLocalizations.of(
      panelKey.currentContext!,
    ).closeButtonTooltip;
    await tester.tap(find.text('Test Provider'));
    await tester.pumpAndSettle();
    await tester.tap(find.text(l10n.settingsModelTestAll));
    await tester.pump();
    expect(bridge.connectionTestCalls, 1);
    await tester.tap(find.byTooltip(closeTooltip).last);
    await tester.pumpAndSettle();
    gate.complete();
    await tester.pumpAndSettle();
    await tester.tap(find.text('Test Provider'));
    await tester.pumpAndSettle();
    expect(
      find.byWidgetPredicate(
        (widget) =>
            widget is Semantics &&
            widget.properties.label == l10n.settingsModelConnectionTestPassed,
      ),
      findsOneWidget,
    );
    expect(bridge.connectionTestCalls, 1);
    expect(tester.takeException(), isNull);
  });

  testWidgets(
    'inline capability saves refresh the outer function model snapshot',
    (tester) async {
      tester.view.devicePixelRatio = 1;
      tester.view.physicalSize = const Size(1000, 1600);
      addTearDown(tester.view.resetDevicePixelRatio);
      addTearDown(tester.view.resetPhysicalSize);
      final bridge = _ModelSettingsBridge();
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
      final closeTooltip = MaterialLocalizations.of(
        panelKey.currentContext!,
      ).closeButtonTooltip;
      final originalSnapshot = await panelKey.currentState!.loadFuture;
      expect(
        originalSnapshot.summaries.single.capabilities.directImage,
        isFalse,
      );

      await tester.tap(find.text('Test Provider'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('Test Model').last);
      await tester.pumpAndSettle();
      // A capability saves as soon as it is switched.
      await tester.tap(find.text(l10n.settingsModelCapabilityImage).last);
      await tester.pumpAndSettle();
      expect(bridge.capabilities.directImage, isTrue);
      final updatedSnapshot = await panelKey.currentState!.loadFuture;
      expect(updatedSnapshot.summaries.single.capabilities.directImage, isTrue);
      expect(updatedSnapshot.currentConfig!.capabilities.directImage, isTrue);

      await tester.tap(find.byTooltip(closeTooltip).last);
      await tester.pumpAndSettle();
      await tester.ensureVisible(
        find.text(l10n.settingsModelFunctionMappingsSection),
      );
      await tester.tap(find.text(l10n.settingsModelFunctionMappingsSection));
      await tester.pumpAndSettle();
      final advanced = find.text(l10n.settingsModelAdvancedConfigurations(6));
      await tester.ensureVisible(advanced);
      await tester.tap(advanced);
      await tester.pumpAndSettle();
      expect(
        find.text(l10n.settingsModelFunctionImageUnsupported),
        findsNothing,
      );
      expect(tester.takeException(), isNull);
    },
  );

  for (final missingProvider in [false, true]) {
    testWidgets(
      'model settings keeps an orphaned ${missingProvider ? 'provider' : 'model'} binding repairable',
      (tester) async {
        final bridge = _ModelSettingsBridge()
          ..chatBinding = core.FunctionModelBinding(
            providerId: missingProvider
                ? 'removed-provider'
                : _ModelSettingsBridge.binding.providerId,
            modelId: 'deepseek-flash',
            followsChat: false,
          );
        final panelKey = GlobalKey<ModelSettingsPanelState>();
        await _pumpModelSettings(tester, bridge, panelKey);
        final snapshot = await panelKey.currentState!.loadFuture;
        expect(snapshot.currentConfig, isNull);
        expect(snapshot.chatBinding.toJson(), bridge.chatBinding.toJson());
        expect(snapshot.providers, isNotEmpty);
        expect(bridge.resolutionCalls, 0);
        final l10n = AppLocalizations.of(panelKey.currentContext!)!;
        expect(
          find.text(
            '原始错误：\n${l10n.settingsModelFunctionMappingsMissing(bridge.chatBinding.providerId, bridge.chatBinding.modelId)}',
          ),
          findsWidgets,
        );
        expect(find.text('Test Provider'), findsOneWidget);
        expect(tester.takeException(), isNull);
      },
    );
  }

  testWidgets(
    'model settings tolerates a model disappearing between snapshot calls',
    (tester) async {
      final bridge = _ModelSettingsBridge()
        ..resolutionError = 'model not found: test-provider:test-model';
      final panelKey = GlobalKey<ModelSettingsPanelState>();
      await _pumpModelSettings(tester, bridge, panelKey);
      expect((await panelKey.currentState!.loadFuture).currentConfig, isNull);
      expect(bridge.resolutionCalls, 1);
      expect(find.text('Test Provider'), findsOneWidget);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'model settings does not suppress unrelated configuration errors',
    (tester) async {
      final bridge = _ModelSettingsBridge();
      final key = GlobalKey<ModelSettingsPanelState>();
      await _pumpModelSettings(tester, bridge, key);
      bridge.resolutionError = 'missing model context: test-model';
      await expectLater(
        key.currentState!.load(),
        throwsA(isA<CoreLinkError>()),
      );
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'composer derives its label and recovers when model profiles arrive later',
    (tester) async {
      final bridge = _ObservableModelSettingsBridge()
        ..chatBinding = const core.FunctionModelBinding(
          providerId: 'test-provider',
          modelId: 'deepseek-flash',
          followsChat: false,
        );
      addTearDown(bridge.close);
      final controller = TextEditingController();
      final focus = FocusNode();
      final viewModel = ChatViewModel(bridge: bridge);
      addTearDown(controller.dispose);
      addTearDown(focus.dispose);
      await tester.pumpWidget(
        _themed(
          AgentChatInputSection(
            controller: controller,
            focusNode: focus,
            isLoading: false,
            inputState: AlwaysStoppedAnimation(core.InputProcessingState.idle()),
            viewModel: viewModel,
            currentChatId: 'model-sync-chat',

            onSendMessage: () {},
            onQueueMessage: () {},
            onCancelMessage: () {},
            voiceInput: createIdleVoiceInputSession(),
          ),
        ),
      );
      await tester.pumpAndSettle();
      expect(find.text('Deepseek Flash'), findsOneWidget);
      ProviderLogo logo() =>
          tester.widget<ProviderLogo>(find.byType(ProviderLogo).first);
      expect(logo().providerTypeId, isEmpty);
      expect(bridge.resolutionCalls, 0);
      expect(tester.takeException(), isNull);

      bridge.modelId = bridge.chatBinding.modelId;
      bridge.emitProfiles();
      await tester.pumpAndSettle();
      expect(find.text('Deepseek Flash'), findsOneWidget);
      expect(logo().providerTypeId, 'OPENAI');
      expect(logo().fallbackName, 'Test Provider');
      expect(bridge.resolutionCalls, 0);

      bridge.emitBindings(const {});
      await tester.pumpAndSettle();
      expect(find.text('Deepseek Flash'), findsNothing);
      expect(find.text('模型配置不可用'), findsOneWidget);
      expect(logo().providerTypeId, isEmpty);
      expect(tester.takeException(), isNull);
      await tester.pumpWidget(const SizedBox.shrink());
      await tester.pumpAndSettle();
      expect(bridge.hasListeners, isFalse);
    },
  );
}

Widget _themed(Widget child) => OperitTheme(
  initialThemePreferenceSnapshot:
      UserPreferencesManager.defaultThemePreferenceSnapshot,
  initialThemeIsReady: false,
  unconfiguredChildEnabled: true,
  hostInteractionHostsEnabled: false,
  child: Scaffold(body: child),
);

/// Opens the provider's add menu and selects an action from it.
Future<void> _chooseModelAddAction(
  WidgetTester tester,
  AppLocalizations l10n,
  String action,
) async {
  await tester.tap(find.text(l10n.settingsModelAddModel));
  await tester.pumpAndSettle();
  await tester.tap(find.text(action));
}

Future<void> _pumpModelSettings(
  WidgetTester tester,
  _ModelSettingsBridge bridge,
  GlobalKey<ModelSettingsPanelState> key,
) async {
  await tester.pumpWidget(
    _themed(
      ModelSettingsPanel(key: key, clients: GeneratedCoreProxyClients(bridge)),
    ),
  );
  await tester.pumpAndSettle();
}

class _ModelSettingsBridge extends OperitRuntimeBridge {
  /// Releases fixture streams after each test that creates this bridge.
  _ModelSettingsBridge() {
    addTearDown(close);
  }

  final _bindings = StreamController<Object?>.broadcast();
  final _profiles = StreamController<Object?>.broadcast();
  List<Object?> parameters = const [];
  bool transferredSnapshots = false;
  List<core.ProviderQuotaSnapshot> quotaSnapshots = const [];
  final quotaRequests = <String>[];

  /// Reports whether a mounted consumer still observes model settings.
  bool get hasListeners => _bindings.hasListener || _profiles.hasListener;

  /// Publishes a binding update with the runtime's initial snapshot shape.
  void emitBindings(
    Map<core.FunctionType, core.FunctionModelBinding> bindings,
  ) {
    missingChatBinding = !bindings.containsKey(core.FunctionType.chat);
    if (!missingChatBinding) chatBinding = bindings[core.FunctionType.chat]!;
    _bindings.add({
      for (final entry in bindings.entries)
        entry.key.toJson(): entry.value.toJson(),
    });
  }

  /// Publishes the latest provider models after a settings write.
  void emitProfiles() => _profiles.add([provider.toJson()]);

  /// Closes the fixture's persisted-settings update streams.
  Future<void> close() async {
    await _bindings.close();
    await _profiles.close();
  }

  /// Gives each subscriber its own cancellable snapshot and subsequent updates.
  Stream<CoreEvent> _observe(
    CoreWatchRequest request,
    Object? initial,
    Stream<Object?> changes,
  ) async* {
    /// Encodes one settings snapshot using the watched property identity.
    CoreEvent snapshot(Object? value) => CoreEvent.raw(
      requestId: request.requestId,
      target: request.target,
      propertyName: request.propertyName,
      kind: 'Snapshot',
      valueBytes: transferredSnapshots
          ? restoreCoreLinkFrame([
              for (final part in coreLinkFrameParts(encodeCoreLink(value)))
                Uint8List.fromList(part),
            ])
          : encodeCoreLink(value),
      decodeValue: (bytes) => decodeCoreLink<Object?>(bytes),
    );
    yield snapshot(initial);
    yield* changes.map(snapshot);
  }

  final Map<String, core.FunctionModelBinding> chatBindings = {};
  core.ProviderProfile? savedProvider;
  core.ProviderProfile? createdProvider;
  core.ApiProviderType providerType = core.ApiProviderType.openai;
  (String providerId, String apiKey)? addedAccount;
  int? catalogUpdatedAt;
  int catalogRefreshCalls = 0;
  core.FunctionModelBinding chatBinding = binding;
  String modelId = binding.modelId;
  String? resolutionError;
  int resolutionCalls = 0;
  int thinkingCalls = 0;
  int modelSelectionWrites = 0;
  bool missingChatBinding = false;
  List<Map<String, Object?>>? participantModels;
  String? requestedModelChatId;
  List<core.ModelProfile>? overrideModels;
  core.ProviderModelSyncResult Function(String providerId)? syncHandler;
  final deletedModelBatches = <List<String>>[];
  String? syncModelsError;
  int syncModelsCalls = 0;
  final List<(String, String)> createdCustomModels = [];
  final List<(String, String)> addedAvailableModels = [];
  List<String> availableModelIds = ['new-model'];
  int availableModelsCalls = 0;
  bool connectionTestSucceeds = true;
  String connectionTestError = 'HTTP 503';
  int connectionTestCalls = 0;
  Completer<void>? connectionTestGate;
  Completer<void>? availableModelsGate;
  List<Map<String, Object?>> savedConnectionTests = [];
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

  core.ModelProfile buildModel(String id, {bool custom = false}) =>
      core.ModelProfile(
        id: id,
        custom: custom,
        pricingOverride: null,
        contextOverride: contextSpec,
        capabilitiesOverride: core.ModelCapabilityOverrides(
          directImage: capabilities.directImage,
          directAudio: capabilities.directAudio,
          directVideo: capabilities.directVideo,
          toolCall: capabilities.toolCall,
        ),
        builtinToolsOverride: const [],
        requestOverride: const core.ModelRequestOverrides(
          supportsStructuredTools: null,
          anthropicPromptCachePolicy: null,
        ),
        listed: null,
        thinkingOverride: null,
        thinkingLevel: null,
        parameters: parameters,
        summary: summarySettings,
        localRuntime: localRuntime,
      );

  core.ModelProfile get model => buildModel(modelId);

  core.ProviderProfile get provider =>
      savedProvider ??
      core.ProviderProfile(
        anthropicPromptCachePolicy: core.AnthropicPromptCachePolicy.fiveMinutes,
        id: binding.providerId,
        name: 'Test Provider',
        providerTypeId: providerType.value,
        providerType: providerType,
        authMethodId: null,
        endpoint: 'https://example.com/v1',
        apiKey: '',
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
        models: overrideModels ?? [model],
      );

  core.ResolvedModelConfig get config => core.ResolvedModelConfig(
    providerId: binding.providerId,
    providerName: provider.name,
    modelId: modelId,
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
    request: core.ModelRequestSpec.fromJson(const {
      'supportsStructuredTools': true,
      'anthropicPromptCachePolicy': 'FiveMinutes',
    }),
    parameters: parameters,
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
      case 'createSlotDefinitions':
        result = <Object?>[];
      case 'getToolPkgPublicApiOwners':
        result = participantModels == null
            ? []
            : [
                core.ToolPkgPublicApiOwner(
                  containerPackageName: 'model-owner',
                  apiName: 'chat.configuration.resolve',
                ).toJson(),
              ];
      case 'getToolPkgPublicApis':
        result = ['chat.model.selection'];
      case 'invokeToolPkgPublicApi':
        final payload = (request.args as Map)['payload'] as Map;
        requestedModelChatId = payload['chatId'] as String?;
        result = {'participants': participantModels};
      case 'getAvailableProviderModels':
        expect(request.target, 'core/application');
        availableModelsCalls++;
        await availableModelsGate?.future;
        result = [
          for (final id in availableModelIds)
            core.AvailableProviderModel(
              modelId: id,
              source: core.AvailableProviderModelSource.remote,
              catalogModelId: id,
              pricing: null,
              context: contextSpec,
              capabilities: capabilities,
              builtinTools: const [],
              request: config.request,
              listed: null,
            ).toJson(),
        ];
      case 'addProviderModelFromAvailable':
        final args = request.args as Map;
        final providerId = args['providerId'] as String;
        final addedModelId = (args['model'] as Map)['modelId'] as String;
        addedAvailableModels.add((providerId, addedModelId));
        overrideModels = [...provider.models, buildModel(addedModelId)];
        result = addedModelId;
      case 'refreshModelCatalog':
      case 'getModelCatalogStatus':
        if (request.methodName == 'refreshModelCatalog') {
          catalogRefreshCalls++;
          result = const core.ModelCatalogStatus(
            updatedAt: null,
            lastError: null,
          ).toJson();
        } else {
          result = core.ModelCatalogStatus(
            updatedAt: catalogUpdatedAt,
            lastError: 'fixture catalog offline',
          ).toJson();
        }
      case 'syncProviderModels':
        syncModelsCalls++;
        if (syncModelsError != null) {
          return encodeCoreLink({
            'Err': {
              'code': 'COMMAND_ERROR',
              'message': syncModelsError,
              'details': null,
              'location': null,
              'backtrace': null,
            },
          });
        }
        final args = request.args as Map;
        final providerId = args['providerId'] as String;
        final handler = syncHandler;
        result =
            (handler != null
                    ? handler(providerId)
                    : core.ProviderModelSyncResult(
                        addedCount: 0,
                        removedCount: 0,
                        keptCustomCount: 0,
                        totalCount: provider.models.length,
                        bindingAdjustments: const [],
                      ))
                .toJson();
      case 'createProviderModel':
        final args = request.args as Map;
        final providerId = args['providerId'] as String;
        final addedModelId = args['modelId'] as String;
        createdCustomModels.add((providerId, addedModelId));
        overrideModels = [
          ...provider.models,
          buildModel(addedModelId, custom: true),
        ];
        result = addedModelId;
      case 'deleteModels':
        final args = request.args as Map;
        expect(args['providerId'], provider.id);
        final ids = (args['modelIds'] as List).cast<String>();
        deletedModelBatches.add(ids);
        final before = provider.models.length;
        overrideModels = provider.models
            .where((model) => !ids.contains(model.id))
            .toList();
        result = before - overrideModels!.length;
      case 'getModelBindingForFunction':
        if (missingChatBinding) throw StateError('No chat model binding');
        result = chatBinding.toJson();
      case 'chatModelBinding':
        if (missingChatBinding) throw StateError('No chat model binding');
        result = (chatBindings[(request.args as Map)['chatId']] ?? chatBinding)
            .toJson();
      case 'createNewChat':
        result = 'created-chat';
      case 'setChatModelBinding':
        modelSelectionWrites++;
        final args = request.args as Map;
        chatBindings[args['chatId']
            as String] = core.FunctionModelBinding.fromJson(
          Map<String, Object?>.from(args['binding'] as Map),
        );
        result = null;
      case 'setModelForFunction':
        modelSelectionWrites++;
        final args = request.args as Map;
        chatBinding = core.FunctionModelBinding(
          providerId: args['providerId'] as String,
          modelId: args['modelId'] as String,
          followsChat: false,
        );
        result = null;
      case 'getQuotaCenterState':
        result = core.ProviderQuotaCenterState(
          snapshots: quotaSnapshots,
        ).toJson();
      case 'refreshProviderQuota':
        final id = (request.args as Map)['providerId'] as String;
        quotaRequests.add(id);
        final previous = quotaSnapshots.singleWhere((s) => s.providerId == id);
        result = {
          ...previous.toJson(),
          'status': core.QuotaProbeStatus.ok.toJson(),
          'balance': (previous.balance ??
                  const core.QuotaBalanceBreakdown(
                    currency: 'CNY',
                    totalBalance: 34.56,
                    isAvailable: true,
                  ))
              .toJson(),
        };
      case 'getProviderProfiles':
        result = [
          provider.toJson(),
          if (createdProvider case final newProfile?) newProfile.toJson(),
        ];
      case 'getAllModelSummaries':
        result = [
          for (final item in provider.models)
            core.ProviderModelSummary(
              listedName: null,
              providerId: binding.providerId,
              providerName: provider.name,
              providerTypeId: provider.providerTypeId,
              endpoint: provider.endpoint,
              modelId: item.id,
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
      case 'getThinkingSettingsForModel':
        thinkingCalls++;
        final args = request.args as Map;
        if (args['providerId'] != provider.id || args['modelId'] != modelId) {
          return encodeCoreLink({
            'Err': {
              'code': 'COMMAND_ERROR',
              'message': 'model not found',
              'details': null,
              'location': null,
              'backtrace': null,
            },
          });
        }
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
      case 'getResolvedModelConfig':
        resolutionCalls++;
        if (resolutionError != null) {
          return encodeCoreLink({
            'Err': {
              'code': 'COMMAND_ERROR',
              'message': resolutionError,
              'details': null,
              'location': null,
              'backtrace': null,
            },
          });
        }
        result = config.toJson();
      case 'updateCapabilitiesForModel':
        capabilities = core.ModelCapabilities.fromJson(
          (request.args as Map)['capabilities'] as Map<String, Object?>,
        );
        result = model.toJson();
      case 'updateParametersForModel':
        parameters = (request.args as Map)['parameters'] as List<Object?>;
        result = null;
      case 'updateContextForModel':
      case 'updateSummaryForModel':
      case 'updateBuiltinToolsForModel':
        result = model.toJson();
      case 'getModelConnectionTestResults':
        result = savedConnectionTests;
      case 'test_model_connection':
        connectionTestCalls++;
        await connectionTestGate?.future;
        final report = <String, Object?>{
          'providerId': provider.id,
          'modelId': modelId,
          'providerName': provider.name,
          'providerType': provider.providerTypeId,
          'success': connectionTestSucceeds,
          'items': [
            {
              'type': 'CHAT',
              'success': connectionTestSucceeds,
              'error': connectionTestSucceeds ? null : connectionTestError,
            },
          ],
        };
        savedConnectionTests = [
          {
            'providerId': provider.id,
            'modelId': modelId,
            'report': report,
            'error': null,
          },
        ];
        result = report;
      case 'getAllTtsConfigs':
      case 'getAllSttConfigs':
        result = <Object?>[];
      case 'getCurrentTtsConfigId':
      case 'getSelectedSttConfigId':
        result = '';
      case 'updateProviderProfile':
        savedProvider = core.ProviderProfile.fromJson(
          (request.args as Map)['provider'] as Map<String, Object?>,
        );
        result = savedProvider!.toJson();
      case 'createProviderProfile':
        createdProvider = core.ProviderProfile.fromJson({
          ...(request.args as Map)['provider'] as Map<String, Object?>,
          'id': 'another-provider',
        });
        result = createdProvider!.toJson();
      case 'addProviderAccount':
        addedAccount = (
          (request.args as Map)['providerId']! as String,
          (request.args as Map)['apiKey']! as String,
        );
        result = provider.toJson();
      case 'getProviderCatalogEntries':
        result =
            request.target == 'core/preferences.modelConfigManager' ||
                request.target == 'core/application'
            ? [
                core.ProviderCatalogEntry(
                  providerTypeId: providerType.value,
                  displayName: 'OpenAI',
                  category: 'vendor',
                  displayNames: {
                    'en': 'OpenAI',
                    'zh': 'OpenAI',
                    'fr': 'OpenAI',
                    'ru': 'OpenAI',
                  },
                  logoAsset: 'assets/model_logos/OPENAI.svg',
                  logoColored: false,
                  pluginPackageName: null,
                  authMethods: const [],
                  defaultEndpoint: 'https://example.com/v1',
                  endpointOptions: [],
                  operations: [],
                  models: [],
                ).toJson(),
                const core.ProviderCatalogEntry(
                  providerTypeId: 'OPENAI_GENERIC',
                  displayName: 'OpenAI Compatible',
                  category: 'custom',
                  displayNames: {
                    'en': 'OpenAI Compatible',
                    'zh': 'OpenAI 兼容',
                    'fr': 'Compatible OpenAI',
                  },
                  logoAsset: null,
                  logoColored: false,
                  pluginPackageName: null,
                  authMethods: const [],
                  defaultEndpoint: 'https://api.openai.com/v1/chat/completions',
                  endpointOptions: [],
                  operations: [],
                  models: [],
                ).toJson(),
                const core.ProviderCatalogEntry(
                  providerTypeId: 'LOCAL_GATEWAY',
                  displayName: 'Local Gateway',
                  category: 'local',
                  displayNames: {
                    'en': 'Local Gateway',
                    'zh': '本地网关',
                    'ru': 'Локальный шлюз',
                  },
                  logoAsset: null,
                  logoColored: false,
                  pluginPackageName: null,
                  authMethods: const [],
                  defaultEndpoint: 'http://127.0.0.1:8000/v1/responses',
                  endpointOptions: [],
                  operations: [],
                  models: [],
                ).toJson(),
              ]
            : request.target == 'core/preferences.sttConfigManager'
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
    switch (request.methodName) {
      case 'setModelForFunction':
        emitBindings({
          for (final type in core.FunctionType.values) type: chatBinding,
        });
      case 'createProviderModel':
      case 'deleteModels':
      case 'addProviderModelFromAvailable':
      case 'updateProviderProfile':
      case 'updateCapabilitiesForModel':
      case 'updateContextForModel':
      case 'updateSummaryForModel':
      case 'updateParametersForModel':
      case 'updateBuiltinToolsForModel':
        emitProfiles();
    }
    return encodeCoreLink({'Ok': result});
  }

  @override
  Stream<CoreEvent> watchStream(CoreWatchRequest request) {
    final Object? value;
    switch (request.propertyName) {
      case 'deviceSpaceSnapshotFlow':
      case 'spaceSyncProgressFlow':
        // Keep the composer's device watches open without remote devices.
        return Stream<CoreEvent>.multi((_) {});
      case 'chatHistoriesFlow':
        value = <Object?>[];
      case 'functionModelBindingFlow':
        return _observe(request, {
          for (final type in core.FunctionType.values)
            type.toJson(): chatBinding.toJson(),
        }, _bindings.stream);
      case 'getProviderProfilesFlow':
        return _observe(request, [provider.toJson()], _profiles.stream);
      case 'maxImageHistoryUserTurnsFlow':
      case 'maxMediaHistoryUserTurnsFlow':
        value = 5;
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

  @override
  Future<CoreEvent> watchSnapshot(CoreWatchRequest request) =>
      watchStream(request).first;

  @override
  Future<CorePushSink> push(CorePushRequest request) =>
      throw UnsupportedError('Push streams are not used by this test');
}

class _ObservableModelSettingsBridge extends _ModelSettingsBridge {
  core.ThinkingLevel thinkingLevel = core.ThinkingLevel.low;

  /// Describes the model's editable levels and its latest persisted selection.
  core.ModelThinkingSettings get thinkingSettings => core.ModelThinkingSettings(
    spec: const core.ModelThinkingSpec(
      supported: true,
      toggle: false,
      efforts: [
        core.ThinkingLevel.low,
        core.ThinkingLevel.medium,
        core.ThinkingLevel.high,
      ],
      budget: null,
    ),
    source: core.ThinkingSpecSource.unknown,
    catalog: null,
    levels: [
      for (final level in [
        core.ThinkingLevel.low,
        core.ThinkingLevel.medium,
        core.ThinkingLevel.high,
      ])
        core.ThinkingLevelOption(level: level, budgetTokens: null),
    ],
    current: thinkingLevel,
    chosen: true,
  );

  /// Emits the same profile update as a real thinking-level persistence write.
  @override
  Future<Uint8List> callBytes(CoreCallRequest request) async {
    switch (request.methodName) {
      case 'getThinkingSettingsForModel':
        return encodeCoreLink({'Ok': thinkingSettings.toJson()});
      case 'setThinkingLevelForModel':
        thinkingLevel = core.ThinkingLevel.fromJson(
          (request.args as Map)['level'],
        );
        emitProfiles();
        return encodeCoreLink({'Ok': thinkingSettings.toJson()});
      default:
        return super.callBytes(request);
    }
  }
}
