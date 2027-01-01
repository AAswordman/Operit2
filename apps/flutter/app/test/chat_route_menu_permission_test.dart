import 'dart:async';
import 'dart:typed_data';

import 'dart:ui' as ui;
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:operit2/core/bridge/OperitRuntimeBridge.dart';
import 'package:operit2/core/link/CoreLinkCodec.dart';
import 'package:operit2/core/link/CoreLinkProtocol.dart';
import 'package:operit2/core/proxy/generated/CoreProxyModels.g.dart';
import 'package:operit2/data/preferences/UserPreferencesManager.dart';
import 'package:operit2/l10n/generated/app_localizations.dart';
import 'package:operit2/ui/features/chat/components/ChatToolPermissionPanel.dart';
import 'package:operit2/ui/features/chat/components/style/input/agent/AgentInputMenuPopup.dart';
import 'package:operit2/ui/features/chat/viewmodel/ChatViewModel.dart';

const _settings = ChatInputMenuSettings(
  permissionMode: AiPermissionMode.full,
  disableStreamOutput: true,
  disableUserPreferenceDescription: true,
  pluginChangeVersion: 42,
  pluginToggles: <InputMenuToggleDefinitionSnapshot>[],
);

/// Creates an explicit owning-chat permission request for the real host panel.
RuntimeHostInteractionToolPermissionRequest _request(String id) =>
    RuntimeHostInteractionToolPermissionRequest(
      requestId: id,
      chatId: 'computer-chat',
      tool: const RuntimeHostInteractionToolPermissionTool(
        name: 'write_file',
        parameters: <RuntimeHostInteractionToolPermissionToolParameter>[],
      ),
      description: 'Write a file on the computer',
      requestedAtMillis: 1,
    );

/// Mounts the real generic menu and permission widgets with host localizations.
Widget _app(Widget child, {double textScale = 1}) => MaterialApp(
  builder: (context, child) => MediaQuery(
    data: MediaQuery.of(
      context,
    ).copyWith(textScaler: TextScaler.linear(textScale)),
    child: child!,
  ),
  locale: const Locale('zh'),
  localizationsDelegates: AppLocalizations.localizationsDelegates,
  supportedLocales: AppLocalizations.supportedLocales,
  home: Scaffold(
    body: Align(alignment: Alignment.bottomCenter, child: child),
  ),
);

/// Verifies chat-owned menu controls, routing, and tool permissions.
void main() {
  late AppLanguage previousLanguage;
  setUp(() {
    previousLanguage = UserPreferencesManager.appLanguage.value;
    UserPreferencesManager.appLanguage.value = AppLanguage.chinese;
  });
  tearDown(() {
    UserPreferencesManager.appLanguage.value = previousLanguage;
  });

  testWidgets(
    'menu tabs expose one selection and hide outgoing controls during transitions',
    (tester) async {
      final bridge = _MenuBridge()
        ..customPluginToggles = const [
          InputMenuToggleDefinitionSnapshot(
            id: 'plan',
            title: '计划模式',
            description: '先梳理步骤再执行',
            icon: null,
            isChecked: true,
            isEnabled: true,
            slot: null,
          ),
          InputMenuToggleDefinitionSnapshot(
            id: 'paused',
            title: '暂停的插件',
            description: null,
            icon: null,
            isChecked: false,
            isEnabled: false,
            slot: null,
          ),
        ];
      await tester.pumpWidget(
        _app(
          AgentInputMenuPopup(
            viewModel: ChatViewModel(bridge: bridge),
            currentChatId: 'computer-chat',
            onDismiss: () {},
            isChatContextCurrent: () => true,
          ),
        ),
      );
      await tester.pumpAndSettle();
      final control = find.semantics.byLabel('控制');
      final plugins = find.semantics.byLabel('插件');
      final tabId = plugins.evaluate().single.id;
      void checkTabs() {
        for (final label in ['控制', '插件']) {
          final node = find.semantics.byLabel(label).evaluate().single;
          final data = node.getSemanticsData();
          expect(node.parent?.role, ui.SemanticsRole.tabBar);
          expect(data.role, ui.SemanticsRole.tab);
          expect(data.label, label);
          expect(data.value, isEmpty);
          expect(data.hint, isEmpty);
          expect(data.tooltip, isEmpty);
          expect(data.flagsCollection.isButton, isFalse);
          expect(data.flagsCollection.isChecked, ui.CheckedState.none);
          expect(data.flagsCollection.isToggled, ui.Tristate.none);
          expect(data.hasAction(ui.SemanticsAction.tap), isTrue);
          expect(node.childrenCount, 0);
        }
      }

      checkTabs();
      expect(find.text('1/2'), findsOneWidget);
      expect(find.semantics.byLabel('1/2'), findsNothing);
      expect(
        control.evaluate().single.flagsCollection.isSelected,
        ui.Tristate.isTrue,
      );
      expect(
        plugins.evaluate().single.flagsCollection.isSelected,
        ui.Tristate.isFalse,
      );
      tester.semantics.tap(plugins);
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 65));
      expect(find.semantics.byLabel('只读'), findsNothing);
      await tester.pumpAndSettle();
      expect(plugins.evaluate().single.id, tabId);
      checkTabs();
      expect(
        plugins.evaluate().single.flagsCollection.isSelected,
        ui.Tristate.isTrue,
      );
      expect(
        control.evaluate().single.flagsCollection.isSelected,
        ui.Tristate.isFalse,
      );
      final plan = find.semantics.byLabel('计划模式');
      expect(plan.evaluate().single.value, isEmpty);
      expect(plan.evaluate().single.hint, isEmpty);
      expect(find.text('先梳理步骤再执行'), findsOneWidget);
      expect(
        plan.evaluate().single.flagsCollection.isToggled,
        ui.Tristate.isTrue,
      );
      expect(
        find.semantics
            .byLabel('暂停的插件')
            .evaluate()
            .single
            .getSemanticsData()
            .hasAction(ui.SemanticsAction.tap),
        isFalse,
      );
      tester.semantics.tap(plan);
      await tester.pumpAndSettle();
      checkTabs();
      expect(find.text('0/2'), findsOneWidget);
      expect(
        plan.evaluate().single.flagsCollection.isToggled,
        ui.Tristate.isFalse,
      );
      expect(
        bridge.calls.where((c) => c.methodName == 'triggerChatInputMenuToggle'),
        hasLength(1),
      );
      tester.semantics.tap(control);
      await tester.pumpAndSettle();
      expect(
        control.evaluate().single.flagsCollection.isSelected,
        ui.Tristate.isTrue,
      );
      expect(plan, findsNothing);
      await tester.pumpWidget(const SizedBox.shrink());
    },
  );

  testWidgets(
    'the four tool modes report the checked selection and save once per change',
    (tester) async {
      final bridge = _MenuBridge();
      await tester.pumpWidget(
        _app(
          AgentInputMenuPopup(
            viewModel: ChatViewModel(bridge: bridge),
            currentChatId: 'computer-chat',
            onDismiss: () {},
            isChatContextCurrent: () => true,
          ),
        ),
      );
      await tester.pumpAndSettle();
      void verify(String choice) {
        for (final name in ['禁用', '只读', '读写', '完整']) {
          final node = find.semantics.byLabel(name).evaluate().single;
          final flags = node.flagsCollection;
          expect(flags.isInMutuallyExclusiveGroup, isTrue);
          expect(node.parent?.role, ui.SemanticsRole.radioGroup);
          expect(node.label, name);
          expect(node.value, isEmpty);
          expect(node.hint, isEmpty);
          expect(flags.isSelected, ui.Tristate.none);
          expect(flags.isToggled, ui.Tristate.none);
          expect(flags.isButton, isFalse);
          expect(
            flags.isChecked,
            name == choice ? ui.CheckedState.isTrue : ui.CheckedState.isFalse,
          );
        }
      }

      verify('完整');
      for (final name in ['只读', '只读', '禁用', '读写', '完整']) {
        tester.semantics.tap(find.semantics.byLabel(name));
        await tester.pumpAndSettle();
        verify(name);
      }
      final saved = bridge.calls.where(
        (c) => c.methodName == 'saveChatInputMenuSettings',
      );
      expect(saved, hasLength(4));
      expect(
        (saved.first.args as Map)['permissionMode'],
        AiPermissionMode.readOnly.toJson(),
      );
      final stream = find.semantics.byLabel('流式输出');
      expect(stream.evaluate().single.value, isEmpty);
      expect(stream.evaluate().single.hint, isEmpty);
      expect(
        stream.evaluate().single.flagsCollection.isToggled,
        ui.Tristate.isFalse,
      );
      tester.semantics.tap(stream);
      await tester.pumpAndSettle();
      expect(stream.evaluate().single.hint, isEmpty);
      expect(stream.evaluate().single.value, isEmpty);
      expect(
        stream.evaluate().single.flagsCollection.isToggled,
        ui.Tristate.isTrue,
      );
      expect(saved, hasLength(5));
      await tester.pumpWidget(const SizedBox.shrink());
    },
  );

  testWidgets('menu settings and edits use the explicit owning chat', (
    tester,
  ) async {
    final bridge = _MenuBridge();
    final viewModel = ChatViewModel(bridge: bridge);
    await tester.pumpWidget(
      _app(
        AgentInputMenuPopup(
          viewModel: viewModel,
          currentChatId: 'computer-chat',
          onDismiss: () {},
          isChatContextCurrent: () => true,
        ),
      ),
    );
    await tester.pumpAndSettle();
    expect(find.text('控制'), findsOneWidget);
    expect(
      bridge.calls.any((c) => c.methodName == 'chatInputMenuSettings'),
      isTrue,
    );
    expect(
      bridge.calls.any((c) => c.methodName == 'chatInputMenuSummary'),
      isFalse,
    );
    expect(
      bridge.calls.any((c) => c.methodName == 'chatMemoryAutoSaveStatus'),
      isFalse,
    );
    await tester.tap(find.text('工具'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('只读'));
    await tester.pumpAndSettle();
    final save = bridge.calls.singleWhere(
      (c) => c.methodName == 'saveChatInputMenuSettings',
    );
    final args = save.args as Map<String, Object?>;
    expect(args['chatId'], 'computer-chat');
    expect(args['permissionMode'], AiPermissionMode.readOnly.toJson());
    expect(args.containsKey('enableMemoryAutoUpdate'), isFalse);
    expect(args['disableStreamOutput'], isNull);
    for (final call in bridge.calls.where(
      (call) => call.target == 'core/chatRuntimeHolderMain',
    )) {
      expect((call.args as Map<String, Object?>)['chatId'], 'computer-chat');
      expect(call.target, 'core/chatRuntimeHolderMain');
    }
    await tester.pumpWidget(const SizedBox.shrink());
  });

  testWidgets(
    'refactored scheme switches permission levels, renders plugin descriptions, and shows empty state',
    (tester) async {
      final bridge = _MenuBridge()
        ..customPluginToggles = const <InputMenuToggleDefinitionSnapshot>[
          InputMenuToggleDefinitionSnapshot(
            id: 'plan-mode',
            title: '计划模式',
            description: '先梳理步骤再执行',
            icon: 'Assignment',
            isChecked: true,
            isEnabled: true,
            slot: null,
          ),
        ];
      await tester.pumpWidget(
        _app(
          AgentInputMenuPopup(
            viewModel: ChatViewModel(bridge: bridge),
            currentChatId: 'computer-chat',
            onDismiss: () {},
            isChatContextCurrent: () => true,
          ),
        ),
      );
      await tester.pumpAndSettle();

      expect(find.text('开放全部工具与终端'), findsOneWidget);
      expect(find.text('计划模式'), findsNothing);

      await tester.tap(find.text('禁用'));
      await tester.pumpAndSettle();
      final savedMode = bridge.calls.lastWhere(
        (call) => call.methodName == 'saveChatInputMenuSettings',
      );
      expect(
        (savedMode.args as Map<String, Object?>)['permissionMode'],
        AiPermissionMode.disabled.toJson(),
      );

      await tester.tap(find.text('读写'));
      await tester.pumpAndSettle();
      expect(find.text('仅限当前工作区读写'), findsOneWidget);

      await tester.tap(find.text('插件'));
      await tester.pumpAndSettle();
      expect(find.text('计划模式'), findsOneWidget);
      expect(find.text('先梳理步骤再执行'), findsOneWidget);

      bridge.customPluginToggles = const <InputMenuToggleDefinitionSnapshot>[];
      await tester.pump(const Duration(seconds: 1));
      await tester.pumpAndSettle();
      expect(find.text('暂无可用插件开关'), findsOneWidget);
      await tester.pumpWidget(const SizedBox.shrink());
    },
  );

  testWidgets(
    'popup transition animates entrance, dismiss, and cancelDismiss cleanly',
    (tester) async {
      final transitionKey = GlobalKey<InputMenuPopupTransitionState>();
      await tester.pumpWidget(
        _app(
          InputMenuPopupTransition(
            key: transitionKey,
            alignment: Alignment.bottomRight,
            child: const SizedBox(width: 200, height: 120, child: Text('Menu')),
          ),
        ),
      );
      final transitionFadeFinder = find.descendant(
        of: find.byType(InputMenuPopupTransition),
        matching: find.byType(FadeTransition),
      );
      expect(
        tester.widget<FadeTransition>(transitionFadeFinder).opacity.value,
        0.0,
      );

      await tester.pumpAndSettle();
      expect(
        tester.widget<FadeTransition>(transitionFadeFinder).opacity.value,
        1.0,
      );

      final dismissFuture = transitionKey.currentState!.dismiss();
      await tester.pump(const Duration(milliseconds: 60));
      transitionKey.currentState!.cancelDismiss();
      await dismissFuture;
      await tester.pumpAndSettle();
      expect(
        tester.widget<FadeTransition>(transitionFadeFinder).opacity.value,
        closeTo(1.0, 0.001),
      );

      final finalDismiss = transitionKey.currentState!.dismiss();
      await tester.pumpAndSettle();
      await finalDismiss;
      expect(
        tester.widget<FadeTransition>(transitionFadeFinder).opacity.value,
        closeTo(0.0, 0.001),
      );
    },
  );

  for (final action in <({String section, String control, String method})>[
    (section: '工具', control: '只读', method: 'saveChatInputMenuSettings'),
    (section: '行为', control: '流式输出', method: 'saveChatInputMenuSettings'),
    (section: '插件', control: '测试插件', method: 'triggerChatInputMenuToggle'),
  ]) {
    testWidgets(
      '${action.control} completion after popup disposal is ignored',
      (tester) async {
        final bridge = _MenuBridge()..pendingMutation = Completer<void>();
        await tester.pumpWidget(
          _app(
            AgentInputMenuPopup(
              viewModel: ChatViewModel(bridge: bridge),
              currentChatId: 'computer-chat',
              onDismiss: () {},
              isChatContextCurrent: () => true,
            ),
          ),
        );
        await tester.pumpAndSettle();
        await tester.tap(find.text(action.section));
        await tester.pumpAndSettle();
        await tester.ensureVisible(find.text(action.control));
        await tester.tap(find.text(action.control));
        await tester.pump();
        expect(
          bridge.calls.where((call) => call.methodName == action.method),
          hasLength(1),
        );
        final settingsReads = bridge.calls
            .where((call) => call.methodName == 'chatInputMenuSettings')
            .length;

        await tester.pumpWidget(const SizedBox.shrink());
        bridge.pendingMutation!.complete();
        await tester.pump();

        expect(tester.takeException(), isNull);
        expect(
          bridge.calls.where(
            (call) => call.methodName == 'chatInputMenuSettings',
          ),
          hasLength(settingsReads),
        );
      },
    );
  }

  testWidgets('menu polls changes from owner and rebinds on chat switch', (
    tester,
  ) async {
    final bridge = _MenuBridge();
    final viewModel = ChatViewModel(bridge: bridge);

    /// Rebuilds the actual menu for the supplied chat without plugin-domain fields.
    Widget menu(String chatId) => _app(
      AgentInputMenuPopup(
        viewModel: viewModel,
        currentChatId: chatId,
        onDismiss: () {},
        isChatContextCurrent: () => true,
      ),
    );
    await tester.pumpWidget(menu('computer-chat'));
    await tester.pumpAndSettle();
    bridge.disableStream = false;
    await tester.pump(const Duration(seconds: 1));
    await tester.pumpAndSettle();
    expect(find.text('逐字实时输出响应'), findsOneWidget);
    bridge.calls.clear();
    await tester.pumpWidget(menu('other-computer-chat'));
    await tester.pumpAndSettle();
    expect(bridge.calls, isNotEmpty);
    for (final call in bridge.calls.where(
      (call) => call.target == 'core/chatRuntimeHolderMain',
    )) {
      expect(
        (call.args as Map<String, Object?>)['chatId'],
        'other-computer-chat',
      );
    }
    await tester.pumpWidget(const SizedBox.shrink());
  });

  test(
    'permission view model forwards explicit chat and request ids',
    () async {
      final bridge = _MenuBridge();
      final viewModel = ChatViewModel(bridge: bridge);
      await viewModel.respondToolPermissionRequest(
        chatId: 'computer-chat',
        requestId: 'computer-request',
        result: ChatToolPermissionResult.allowSession,
      );
      expect(bridge.calls.single.methodName, 'respondChatToolPermission');
      expect(bridge.calls.single.args, <String, Object?>{
        'chatId': 'computer-chat',
        'requestId': 'computer-request',
        'result': 'allow_session',
      });
    },
  );

  testWidgets('phone approval sends request owner and unlocks next request', (
    tester,
  ) async {
    tester.view.physicalSize = const Size(360, 700);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.resetPhysicalSize);
    addTearDown(tester.view.resetDevicePixelRatio);
    final decisions = <String>[];
    Future<void> respond(
      String chatId,
      String requestId,
      ChatToolPermissionResult result,
    ) async {
      expect(chatId, 'computer-chat');
      decisions.add('$requestId:${result.wireName}');
    }

    await tester.pumpWidget(
      _app(
        ChatToolPermissionPanel(request: _request('first'), onRespond: respond),
      ),
    );
    await tester.pumpAndSettle();
    await tester.tap(find.text('允许本次'));
    await tester.pump();
    expect(decisions, <String>['first:allow']);
    expect(find.byType(CircularProgressIndicator), findsOneWidget);
    // Replace without an empty frame, as when two requests are queued.
    await tester.pumpWidget(
      _app(
        ChatToolPermissionPanel(
          request: _request('second'),
          onRespond: respond,
        ),
      ),
    );
    await tester.pump();
    await tester.tap(find.text('允许本次'));
    await tester.pump();
    expect(decisions, <String>['first:allow', 'second:allow']);
    await tester.pumpWidget(const SizedBox.shrink());
  });

  testWidgets('phone approval icon actions expose localized semantic labels', (
    tester,
  ) async {
    tester.view.physicalSize = const Size(360, 700);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.resetPhysicalSize);
    addTearDown(tester.view.resetDevicePixelRatio);

    final decisions = <String>[];

    Future<void> respond(
      String chatId,
      String requestId,
      ChatToolPermissionResult result,
    ) async {
      expect(chatId, 'computer-chat');
      decisions.add('$requestId:${result.wireName}');
    }

    Future<void> mountRequest(String id) => tester.pumpWidget(
      _app(ChatToolPermissionPanel(request: _request(id), onRespond: respond)),
    );

    void expectActions({required bool enabled}) {
      for (final label in ['拒绝', '本次会话中始终允许']) {
        final node = find.semantics.byLabel(label).evaluate().single;
        final data = node.getSemanticsData();
        expect(data.label, label);
        expect(data.flagsCollection.isButton, isTrue);
        expect(data.tooltip, isEmpty);
        expect(data.hasAction(ui.SemanticsAction.tap), enabled);
      }
    }

    await mountRequest('deny');
    await tester.pumpAndSettle();
    expectActions(enabled: true);
    tester.semantics.tap(find.semantics.byLabel('拒绝'));
    await tester.pump();
    expect(decisions, ['deny:deny']);
    expectActions(enabled: false);

    await mountRequest('session');
    await tester.pump();
    expectActions(enabled: true);
    tester.semantics.tap(find.semantics.byLabel('本次会话中始终允许'));
    await tester.pump();
    expect(decisions, ['deny:deny', 'session:allow_session']);
    expectActions(enabled: false);

    await mountRequest('pointer');
    await tester.pump();
    await tester.tap(find.byTooltip('拒绝'));
    await tester.pump();
    expect(decisions, ['deny:deny', 'session:allow_session', 'pointer:deny']);
    await tester.pumpWidget(const SizedBox.shrink());
  });

  testWidgets('failed approval displays error and permits retry', (
    tester,
  ) async {
    var attempts = 0;
    await tester.pumpWidget(
      _app(
        ChatToolPermissionPanel(
          request: _request('retry'),
          onRespond: (_, _, _) async {
            attempts++;
            throw StateError('Computer disconnected');
          },
        ),
      ),
    );
    await tester.pumpAndSettle();
    await tester.tap(find.text('允许本次'));
    await tester.pump();
    expect(tester.takeException(), isA<StateError>());
    expect(find.textContaining('Computer disconnected'), findsOneWidget);
    await tester.tap(find.text('允许本次'));
    await tester.pump();
    expect(tester.takeException(), isA<StateError>());
    expect(attempts, 2);
    await tester.pumpWidget(const SizedBox.shrink());
  });

  testWidgets(
    'sliding tracks support horizontal drag and ignore stale polling during rapid mode clicks',
    (tester) async {
      final pending = Completer<void>();
      final bridge = _MenuBridge()..pendingMutation = pending;
      await tester.pumpWidget(
        _app(
          AgentInputMenuPopup(
            viewModel: ChatViewModel(bridge: bridge),
            currentChatId: 'computer-chat',
            onDismiss: () {},
            isChatContextCurrent: () => true,
          ),
        ),
      );
      await tester.pumpAndSettle();

      await tester.tap(find.text('读写'));
      await tester.pump(const Duration(milliseconds: 30));
      await tester.tap(find.text('完整'));
      await tester.pump();
      expect(find.text('开放全部工具与终端'), findsAtLeastNWidgets(1));

      await tester.pump(const Duration(seconds: 1));
      expect(find.text('开放全部工具与终端'), findsAtLeastNWidgets(1));

      pending.complete();
      await tester.pumpAndSettle();

      await tester.drag(find.text('完整'), const Offset(-140, 0));
      await tester.pumpAndSettle();
      expect(find.text('开放全部工具与终端'), findsNothing);

      await tester.drag(find.text('控制'), const Offset(110, 0));
      await tester.pumpAndSettle();
      expect(find.text('测试插件'), findsOneWidget);

      expect(tester.takeException(), isNull);
      await tester.pumpWidget(const SizedBox.shrink());
    },
  );
}

/// Serves real generic menu and permission contracts and rejects retired owner APIs.
class _MenuBridge extends OperitRuntimeBridge {
  final calls = <CoreCallRequest>[];
  bool disableStream = true;
  Completer<void>? pendingMutation;
  List<InputMenuToggleDefinitionSnapshot>? customPluginToggles;

  /// Records exact owning-chat calls and the actual empty plugin registry.
  @override
  Future<Uint8List> callBytes(CoreCallRequest request) async {
    calls.add(request);
    final Object? value;
    switch (request.methodName) {
      case 'chatInputMenuSettings':
        value = <String, Object?>{
          ..._settings.toJson(),
          'disableStreamOutput': disableStream,
          if (customPluginToggles != null)
            'pluginToggles': customPluginToggles!
                .map((toggle) => toggle.toJson())
                .toList(growable: false)
          else if (pendingMutation != null)
            'pluginToggles': <Object?>[
              const InputMenuToggleDefinitionSnapshot(
                id: 'test-plugin',
                title: '测试插件',
                description: null,
                icon: null,
                isChecked: false,
                isEnabled: true,
                slot: null,
              ).toJson(),
            ],
        };
      case 'getToolPkgPublicApiOwners':
        expect((request.args as Map)['apiName'], 'chat.context.actions');
        value = const <Object?>[];
      case 'getToolPkgUiRoutes':
      case 'getToolPkgNavigationEntries':
        value = const <Object?>[];
      case 'saveChatInputMenuSettings':
        await pendingMutation?.future;
        value = null;
      case 'triggerChatInputMenuToggle':
        await pendingMutation?.future;
        value = true;
      case 'respondChatToolPermission':
        value = null;
      default:
        throw StateError(
          'Unexpected local API: ${request.target}.${request.methodName}',
        );
    }
    return encodeCoreLink({'Ok': value});
  }

  /// Rejects push operations outside the generic menu and permission test scope.
  @override
  Future<CorePushSink> push(CorePushRequest request) =>
      throw UnimplementedError();

  /// Rejects snapshot operations outside the generic menu and permission test scope.
  @override
  Future<CoreEvent> watchSnapshot(CoreWatchRequest request) =>
      throw UnimplementedError();

  /// Emits the initial context revision for native menu statistics.
  @override
  Stream<CoreEvent> watchStream(CoreWatchRequest request) {
    if (request.propertyName != 'chatContextRevisionFlow') throw UnimplementedError();
    return Stream.value(CoreEvent.raw(
      requestId: request.requestId,
      target: request.target,
      propertyName: request.propertyName,
      kind: 'Snapshot',
      decodeValue: decodeCoreLink<Object?>,
      valueBytes: encodeCoreLink(0),
    ));
  }
}
