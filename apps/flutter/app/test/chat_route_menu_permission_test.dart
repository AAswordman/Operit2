import 'dart:async';
import 'dart:typed_data';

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
      isTrue,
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
      case 'chatInputMenuSummary':
        value = const ChatInputMenuSummary(
          currentWindowSize: 123,
          inputTokenCount: 456,
          outputTokenCount: 789,
          cachedInputTokenCount: null,
          cacheHitRate: null,
          maxContextTokens: 64_000,
          breakdown: null,
          summaryThresholdRatio: null,
        ).toJson();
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

  /// Rejects stream operations outside the generic menu and permission test scope.
  @override
  Stream<CoreEvent> watchStream(CoreWatchRequest request) =>
      throw UnimplementedError();
}
