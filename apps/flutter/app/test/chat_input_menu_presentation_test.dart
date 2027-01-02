import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'dart:typed_data';

import 'support/compose_session_fixture.dart';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:operit2/core/bridge/OperitRuntimeBridge.dart';
import 'package:operit2/core/link/CoreLinkCodec.dart';
import 'package:operit2/core/link/CoreLinkProtocol.dart';
import 'package:operit2/core/logging/ClientLogger.dart';
import 'package:operit2/core/proxy/generated/CoreProxyClients.g.dart';
import 'package:operit2/core/proxy/generated/CoreProxyModels.g.dart'
    as core_proxy;
import 'package:operit2/l10n/generated/app_localizations.dart';
import 'package:operit2/ui/common/contributions/ContributionPresentationResult.dart';
import 'package:operit2/ui/common/contributions/EmbeddedContributionDialog.dart';
import 'package:operit2/ui/common/contributions/ToolPkgChatUiCatalog.dart';
import 'package:operit2/ui/features/chat/components/style/input/agent/AgentInputMenuPopup.dart';
import 'package:operit2/ui/features/chat/viewmodel/ChatSelectionTransition.dart';
import 'package:operit2/ui/features/chat/viewmodel/ChatViewModel.dart';
import 'package:operit2/ui/features/packages/screens/ToolPkgUiLauncherScreen.dart';
import 'package:operit2/ui/main/navigation/ToolPkgCatalogChangeBus.dart';

/// Covers the real shared menu, registered DSL actions and exact chat refresh ownership.
void main() {
  TestWidgetsFlutterBinding.ensureInitialized();
  setUpAll(ClientLogger.initialize);

  test('both actual composer styles mount the shared guarded input menu', () {
    for (final (style, name) in [('agent', 'Agent'), ('classic', 'Classic')]) {
      final source = File(
        'lib/ui/features/chat/components/style/input/$style/'
        '${name}ChatInputSection.dart',
      ).readAsStringSync();
      expect(source, matches(RegExp(r'child: AgentInputMenuPopup\(')));
      expect(
        source,
        matches(RegExp(r'isChatContextCurrent: isChatContextCurrent,')),
      );
      expect(
        source,
        matches(RegExp(r'final generation = \+\+_inputMenuContextGeneration;')),
      );
      expect(source, matches(RegExp(r'widget.currentChatId == chatId')));
    }
  });

  test(
    'catalog forwards null new-session state to every actual owner',
    () async {
      final bridge = _ContextBridge(currentChatId: null, publishIdentity: true);
      addTearDown(bridge.close);
      final catalog = ToolPkgChatUiCatalog(
        clients: GeneratedCoreProxyClients(bridge),
      );
      final context = await catalog.loadContext(chatId: null);
      expect(context.identity?.title, 'Published identity');
      final invocations = bridge.calls.where(
        (call) => call.methodName == 'invokeToolPkgPublicApi',
      );
      for (final call in invocations) {
        expect((call.args as Map)['payload'], {'chatId': null});
      }
    },
  );

  test('application title never binds the avatar preview action', () {
    final source = File(
      'lib/ui/features/chat/screens/AIChatScreen.dart',
    ).readAsStringSync();
    final title = source.substring(
      source.indexOf('void _updateTopBarTitle()'),
      source.indexOf('void _updateTopBarActions()'),
    );
    expect(title, contains('return TopBarTitleText('));
    expect(title, isNot(contains('InkWell(')));
    expect(title, isNot(contains('onTap:')));
    expect(source, contains('data.chatUiContext?.avatarAction == null'));
  });

  for (final field in ['avatarAction', 'action', null]) {
    test(
      'catalog accepts identity with ${field ?? 'no avatar action'} without title interaction',
      () async {
        final bridge =
            _ContextBridge(currentChatId: null, publishIdentity: true)
              ..identityDisplay = {
                'title': 'Operit',
                'avatarUri': null,
                ?field: {
                  'routeId': 'selector-route',
                  'input': _opaqueInput('example.selector'),
                },
              };
        addTearDown(bridge.close);
        final display = await ToolPkgChatUiCatalog(
          clients: GeneratedCoreProxyClients(bridge),
        ).loadContext(chatId: null);
        expect(display.identity!.title, 'Operit');
        if (field == null) {
          expect(display.avatarAction, isNull);
        } else {
          expect(display.avatarAction?.route.routeId, 'selector-route');
          expect(display.avatarAction?.input, _opaqueInput('example.selector'));
        }
      },
    );
  }

  test(
    'chat portraits resolve within the registered owner and participant',
    () async {
      final bridge = _ContextBridge(currentChatId: null, publishIdentity: true)
        ..avatars = {
          'userName': 'Alex',
          'user': null,
          'previewParticipantId': 'a',
          'participants': {
            'a': {
              'uri': null,
              'frame': {
                'uri': 'moon.webp',
                'scale': 110,
                'offsetX': -5,
                'offsetY': 8,
              },
            },
            'b': {'uri': 'bob.png', 'frame': null},
          },
        };
      addTearDown(bridge.close);
      final context = await ToolPkgChatUiCatalog(
        clients: GeneratedCoreProxyClients(bridge),
      ).loadContext(chatId: null);
      final profile = context.avatars;
      expect(
        profile.participant({
          'example.selector': {'participantId': 'a'},
        })?.frame,
        (uri: 'moon.webp', scale: 1.1, offsetX: -0.05, offsetY: 0.08),
      );
      expect(
        profile.participant({
          'example.selector': {'participantId': 'b'},
        })?.uri,
        'bob.png',
      );
      expect(
        profile.participant({
          'example.other': {'participantId': 'a'},
        }),
        isNull,
      );
    },
  );

  test('catalog rejects conflicting avatar preview actions', () async {
    final action = {
      'routeId': 'selector-route',
      'input': _opaqueInput('example.selector'),
    };
    final bridge = _ContextBridge(currentChatId: null, publishIdentity: true)
      ..identityDisplay = {
        'title': 'Operit',
        'avatarUri': null,
        'avatarAction': action,
        'action': action,
      };
    addTearDown(bridge.close);
    await expectLater(
      ToolPkgChatUiCatalog(
        clients: GeneratedCoreProxyClients(bridge),
      ).loadContext(chatId: null),
      throwsStateError,
    );
  });

  test(
    'broken existing namespace is not replaced by active selection',
    () async {
      final bridge = _ContextBridge(
        currentChatId: 'chat-a',
        publishIdentity: false,
      )..contextError = StateError('Invalid persisted namespace association');
      addTearDown(bridge.close);
      await expectLater(
        ToolPkgChatUiCatalog(
          clients: GeneratedCoreProxyClients(bridge),
        ).loadContext(chatId: 'chat-a'),
        throwsA(isA<StateError>()),
      );
      expect(
        bridge.calls.where((call) => call.methodName == 'chatConfiguration'),
        isEmpty,
      );
      expect(
        bridge.calls.where((call) => call.methodName == 'getActivePrompt'),
        isEmpty,
      );
    },
  );

  /// Verifies the actual two-line selector row, placement and registered tap route.
  testWidgets(
    'input menu embeds each registered DSL row without decoding display metadata',
    (tester) async {
      final bridge = _ContextBridge(
        currentChatId: 'chat-a',
        publishIdentity: true,
      );
      addTearDown(bridge.close);
      await tester.pumpWidget(_app(bridge));
      await tester.pumpAndSettle();
      expect(find.text('Choose example.selector'), findsOneWidget);
      expect(find.text('DSL participant'), findsNWidgets(2));
      expect(
        bridge.calls.where(
          (call) => call.methodName == 'invokeToolPkgPublicApi',
        ),
        isEmpty,
      );
      expect(find.text('Published identity'), findsNothing);
      expect(
        tester.getTopLeft(find.text('Choose example.selector')).dy,
        lessThan(tester.getTopLeft(find.text('DSL participant').first).dy),
      );
      expect(
        tester.getTopLeft(find.text('DSL participant').first).dy,
        lessThan(tester.getTopLeft(find.text('控制')).dy),
      );
      await tester.tap(find.text('Choose example.selector'));
      await tester.pumpAndSettle();
      expect(find.byType(Dialog), findsOneWidget);
      expect(find.byType(ToolPkgUiLauncherScreen), findsOneWidget);
      expect(bridge.renderStates.single['chatId'], 'chat-a');
      await _removeHost(tester);
    },
  );

  testWidgets(
    'embedded menu grows and shrinks with DSL content inside the outer scroll',
    (tester) async {
      final bridge = _ContextBridge(
        currentChatId: 'chat-a',
        publishIdentity: true,
      );
      addTearDown(bridge.close);
      await tester.pumpWidget(_app(bridge));
      await tester.pumpAndSettle();
      final launcher = find.byType(ToolPkgUiLauncherScreen).first;
      final initialHeight = tester.getSize(launcher).height;
      final outerScroll = find.ancestor(
        of: launcher,
        matching: find.byType(Scrollable),
      );
      expect(outerScroll, findsOneWidget);
      bridge.menuExtraLines = 30;
      bridge.select('chat-b');
      await tester.pumpWidget(_app(bridge));
      await tester.pumpAndSettle();
      expect(tester.getSize(launcher).height, greaterThan(initialHeight + 300));
      expect(
        tester.state<ScrollableState>(outerScroll).position.maxScrollExtent,
        greaterThan(0),
      );
      bridge.menuExtraLines = 0;
      bridge.select('chat-a');
      await tester.pumpWidget(_app(bridge));
      await tester.pumpAndSettle();
      expect(tester.getSize(launcher).height, initialHeight);
      expect(tester.takeException(), isNull);
      await _removeHost(tester);
    },
  );

  testWidgets(
    'unconfigured existing chat keeps selectors without an identity',
    (tester) async {
      final bridge = _ContextBridge(
        currentChatId: 'chat-a',
        publishIdentity: false,
      );
      addTearDown(bridge.close);
      await tester.pumpWidget(_app(bridge));
      await tester.pumpAndSettle();
      expect(find.text('Choose example.selector'), findsOneWidget);
      expect(find.text('Choose example.other'), findsOneWidget);
      expect(find.text('Published identity'), findsNothing);
      expect(bridge.configurationCalls, isEmpty);
      await _removeHost(tester);
    },
  );

  testWidgets(
    'unconfigured chat selectors do not request token statistics',
    (tester) async {
      final bridge = _ContextBridge(
        currentChatId: 'chat-a',
        publishIdentity: false,
      );
      addTearDown(bridge.close);
      await tester.pumpWidget(_app(bridge));
      await tester.pumpAndSettle();
      expect(find.text('Choose example.selector'), findsOneWidget);
      expect(
        bridge.calls.any((call) => call.methodName == 'chatInputMenuSummary'),
        isFalse,
      );
      expect(tester.takeException(), isNull);
      await _removeHost(tester);
    },
  );

  testWidgets(
    'opaque route input and real chatId reach separate host state fields',
    (tester) async {
      final bridge = _ContextBridge(
        currentChatId: 'chat-a',
        publishIdentity: true,
      );
      addTearDown(bridge.close);
      await _openSelector(tester, bridge);
      expect(bridge.renderStates.single['chatId'], 'chat-a');
      final presentation = bridge.renderStates.single['presentation'] as Map;
      expect(presentation['input'], _opaqueInput('example.selector'));
      expect(presentation['requestId'], isA<String>());
      expect(find.byType(ToolPkgUiLauncherScreen), findsOneWidget);
      await tester.tap(find.text('Cancel choice'));
      await tester.pumpAndSettle();
      expect(bridge.configurationCalls, isEmpty);
      await _removeHost(tester);
    },
  );

  testWidgets(
    'one click waits for durable commit then refreshes exact owning Core before broadcast',
    (tester) async {
      final bridge = _ContextBridge(
        currentChatId: 'chat-a',
        publishIdentity: true,
      )..commitGate = Completer<void>();
      addTearDown(bridge.close);
      final subscription = ToolPkgCatalogChangeBus.listen(
        () => bridge.events.add('catalog'),
      );
      addTearDown(subscription.cancel);
      await _openSelector(tester, bridge);
      expect(find.byType(AgentInputMenuPopup), findsNothing);
      await tester.tap(find.text('Commit choice'));
      await tester.pump();
      expect(bridge.configurationCalls, isEmpty);
      expect(find.byType(ToolPkgUiLauncherScreen), findsOneWidget);
      bridge.commitGate!.complete();
      await tester.pumpAndSettle();
      expect(find.byType(ToolPkgUiLauncherScreen), findsNothing);
      expect(bridge.configurationCalls, hasLength(1));
      final call = bridge.configurationCalls.single;
      expect(call.target, 'core/chatRuntimeHolderMain');
      expect(call.args, {'chatId': 'chat-a'});
      await tester.pump();
      expect(
        bridge.events,
        containsAllInOrder([
          'durable.commit',
          'configuration:chat-a',
          'catalog',
        ]),
      );
      await _removeHost(tester);
    },
  );

  for (final dismissal in ['confirm', 'outside', 'back']) {
    testWidgets('memory status $dismissal closes only its presentation route', (
      tester,
    ) async {
      final bridge = _ContextBridge(
        currentChatId: 'chat-a',
        publishIdentity: true,
      )..alertDialogPresentation = true;
      addTearDown(bridge.close);
      await tester.pumpWidget(
        MaterialApp(
          localizationsDelegates: AppLocalizations.localizationsDelegates,
          supportedLocales: AppLocalizations.supportedLocales,
          home: const Scaffold(body: Text('Home page')),
        ),
      );
      final navigator = tester.state<NavigatorState>(find.byType(Navigator));
      unawaited(
        navigator.push<void>(
          MaterialPageRoute(
            builder: (context) => Scaffold(
              body: Column(
                children: [
                  const Text('Conversation page'),
                  TextButton(
                    onPressed: () async {
                      await showEmbeddedContributionDialog(
                        route: _route('example.selector'),
                        input: _opaqueInput('example.selector'),
                        context: context,
                        clients: GeneratedCoreProxyClients(bridge),
                      );
                    },
                    child: const Text('Memory details'),
                  ),
                ],
              ),
            ),
          ),
        ),
      );
      await tester.pumpAndSettle();
      await tester.tap(find.text('Memory details'));
      await tester.pumpAndSettle();
      expect(find.text('Memory interval details'), findsOneWidget);
      expect(find.byType(ToolPkgUiLauncherScreen), findsOneWidget);
      switch (dismissal) {
        case 'confirm':
          await tester.tap(find.text('Close details'));
        case 'outside':
          await tester.tapAt(const Offset(4, 4));
        case 'back':
          await tester.binding.handlePopRoute();
      }
      await tester.pumpAndSettle();
      expect(find.byType(AlertDialog), findsNothing);
      expect(find.byType(ToolPkgUiLauncherScreen), findsNothing);
      expect(find.text('Conversation page'), findsOneWidget);
      expect(
        navigator.canPop(),
        isTrue,
        reason: 'The conversation must remain above Home',
      );
      expect(bridge.configurationCalls, isEmpty);
      expect(tester.takeException(), isNull);
      await _removeHost(tester);
    });
  }

  testWidgets('explicit cancel does not resolve or publish any configuration', (
    tester,
  ) async {
    final bridge = _ContextBridge(
      currentChatId: 'chat-a',
      publishIdentity: true,
    );
    addTearDown(bridge.close);
    var notifications = 0;
    final subscription = ToolPkgCatalogChangeBus.listen(() => notifications++);
    addTearDown(subscription.cancel);
    await _openSelector(tester, bridge);
    await tester.tap(find.text('Cancel choice'));
    await tester.pumpAndSettle();
    expect(bridge.durableCommitted, isFalse);
    expect(bridge.configurationCalls, isEmpty);
    expect(notifications, 0);
    await _removeHost(tester);
  });

  testWidgets(
    'ordinary results and another request cannot complete this dialog',
    (tester) async {
      final bridge = _ContextBridge(
        currentChatId: 'chat-a',
        publishIdentity: true,
      );
      addTearDown(bridge.close);
      await _openSelector(tester, bridge);
      for (final action in ['Ordinary preview', 'Wrong request']) {
        await tester.tap(find.text(action));
        await tester.pumpAndSettle();
        expect(find.byType(ToolPkgUiLauncherScreen), findsOneWidget);
        expect(bridge.configurationCalls, isEmpty);
      }
      await tester.tap(find.text('Cancel choice'));
      await tester.pumpAndSettle();
      await _removeHost(tester);
    },
  );

  testWidgets(
    'pending selection expires completion even when the committed chat ID stays equal',
    (tester) async {
      final bridge = _ContextBridge(
        currentChatId: 'chat-a',
        publishIdentity: true,
      );
      addTearDown(bridge.close);
      await _openSelector(tester, bridge);
      ChatSelectionTransition.begin('chat-b');
      ChatSelectionTransition.complete('chat-b');
      await tester.tap(find.text('Commit choice'));
      await tester.pumpAndSettle();
      expect(bridge.currentChatId, 'chat-a');
      expect(bridge.configurationCalls, isEmpty);
      await _removeHost(tester);
    },
  );

  testWidgets('committed A to B to A cannot revive a stale presentation', (
    tester,
  ) async {
    final bridge = _ContextBridge(
      currentChatId: 'chat-a',
      publishIdentity: true,
    );
    addTearDown(bridge.close);
    await _openSelector(tester, bridge);
    bridge.select('chat-b');
    bridge.select('chat-a');
    await tester.pump();
    await tester.tap(find.text('Commit choice'));
    await tester.pumpAndSettle();
    expect(bridge.currentChatId, 'chat-a');
    expect(bridge.configurationCalls, isEmpty);
    await _removeHost(tester);
  });

  testWidgets(
    'disposed composer cannot publish after its already dismissed menu completes',
    (tester) async {
      final bridge = _ContextBridge(
        currentChatId: 'chat-a',
        publishIdentity: true,
      );
      addTearDown(bridge.close);
      await _openSelector(tester, bridge);
      await tester.pumpWidget(_app(bridge, mountOwner: false));
      await tester.pumpAndSettle();
      expect(find.byType(ToolPkgUiLauncherScreen), findsOneWidget);
      await tester.tap(find.text('Commit choice'));
      await tester.pumpAndSettle();
      expect(bridge.configurationCalls, isEmpty);
      await _removeHost(tester);
    },
  );

  testWidgets(
    'chat switch during profile refresh never targets the newly selected chat',
    (tester) async {
      final bridge = _ContextBridge(
        currentChatId: 'chat-a',
        publishIdentity: true,
      )..configurationGate = Completer<void>();
      addTearDown(bridge.close);
      var notifications = 0;
      final subscription = ToolPkgCatalogChangeBus.listen(
        () => notifications++,
      );
      addTearDown(subscription.cancel);
      await _openSelector(tester, bridge);
      await tester.tap(find.text('Commit choice'));
      await tester.pumpAndSettle();
      expect(bridge.configurationCalls.single.args, {'chatId': 'chat-a'});
      bridge.select('chat-b');
      bridge.configurationGate!.complete();
      await tester.pumpAndSettle();
      expect(bridge.configurationCalls, hasLength(1));
      expect(notifications, 0);
      await _removeHost(tester);
    },
  );

  testWidgets(
    'configuration failure is explicit and does not broadcast success',
    (tester) async {
      final bridge = _ContextBridge(
        currentChatId: 'chat-a',
        publishIdentity: true,
      )..configurationError = StateError('Saved configuration is invalid');
      addTearDown(bridge.close);
      var notifications = 0;
      final subscription = ToolPkgCatalogChangeBus.listen(
        () => notifications++,
      );
      addTearDown(subscription.cancel);
      await _openSelector(tester, bridge);
      await tester.tap(find.text('Commit choice'));
      await tester.pumpAndSettle();
      expect(find.textContaining('插件操作失败：'), findsOneWidget);
      expect(notifications, 0);
      await _removeHost(tester);
    },
  );

  testWidgets(
    'null new-session completion publishes active change without fabricating a chat profile',
    (tester) async {
      final bridge = _ContextBridge(currentChatId: null, publishIdentity: true);
      addTearDown(bridge.close);
      var notifications = 0;
      final subscription = ToolPkgCatalogChangeBus.listen(
        () => notifications++,
      );
      addTearDown(subscription.cancel);
      await _openSelector(tester, bridge);
      expect(bridge.renderStates.single['chatId'], isNull);
      await tester.tap(find.text('Commit choice'));
      await tester.pumpAndSettle();
      expect(bridge.durableCommitted, isTrue);
      expect(bridge.configurationCalls, isEmpty);
      expect(notifications, 1);
      await _removeHost(tester);
    },
  );

  for (final sourceChatId in <String?>['chat-a', null]) {
    testWidgets(
      'conversation activation from $sourceChatId opens the returned chat after completion',
      (tester) async {
        final bridge =
            _ContextBridge(currentChatId: sourceChatId, publishIdentity: true)
              ..completionValue = {
                'type': 'toolpkg.chat.activate',
                'chatId': 'role-latest',
              }
              ..commitGate = Completer<void>();
        addTearDown(bridge.close);
        await _openSelector(tester, bridge);
        await tester.tap(find.text('Commit choice'));
        await tester.pump();
        expect(
          bridge.calls.where((call) => call.methodName == 'switchChat'),
          isEmpty,
        );
        bridge.commitGate!.complete();
        await tester.pumpAndSettle();
        final switches = bridge.calls.where(
          (call) => call.methodName == 'switchChat',
        );
        expect(switches.single.args, {'chatId': 'role-latest'});
        expect(bridge.currentChatId, 'role-latest');
        expect(bridge.configurationCalls, isEmpty);
        expect(bridge.events, ['durable.commit', 'switch:role-latest']);
        expect(tester.takeException(), isNull);
        await _removeHost(tester);
      },
    );
  }

  testWidgets(
    'activation of the current chat does not switch or refresh its role binding',
    (tester) async {
      final bridge =
          _ContextBridge(currentChatId: 'chat-a', publishIdentity: true)
            ..completionValue = {
              'type': 'toolpkg.chat.activate',
              'chatId': 'chat-a',
            };
      addTearDown(bridge.close);
      await _openSelector(tester, bridge);
      await tester.tap(find.text('Commit choice'));
      await tester.pumpAndSettle();
      expect(
        bridge.calls.where((call) => call.methodName == 'switchChat'),
        isEmpty,
      );
      expect(bridge.configurationCalls, isEmpty);
      await _removeHost(tester);
    },
  );

  testWidgets(
    'a stale selector completion cannot navigate away from a changed chat',
    (tester) async {
      final bridge =
          _ContextBridge(currentChatId: 'chat-a', publishIdentity: true)
            ..completionValue = {
              'type': 'toolpkg.chat.activate',
              'chatId': 'role-latest',
            };
      addTearDown(bridge.close);
      await _openSelector(tester, bridge);
      bridge.select('chat-b');
      bridge.select('chat-a');
      await tester.pumpAndSettle();
      await tester.tap(find.text('Commit choice'));
      await tester.pumpAndSettle();
      expect(
        bridge.calls.where((call) => call.methodName == 'switchChat'),
        isEmpty,
      );
      expect(bridge.configurationCalls, isEmpty);
      await _removeHost(tester);
    },
  );

  testWidgets(
    'failed conversation activation keeps the original chat and reports the error',
    (tester) async {
      final bridge =
          _ContextBridge(currentChatId: 'chat-a', publishIdentity: true)
            ..completionValue = {
              'type': 'toolpkg.chat.activate',
              'chatId': 'role-latest',
            }
            ..switchError = StateError('Conversation unavailable');
      addTearDown(bridge.close);
      await _openSelector(tester, bridge);
      await tester.tap(find.text('Commit choice'));
      await tester.pumpAndSettle();
      expect(bridge.currentChatId, 'chat-a');
      expect(find.textContaining('Conversation unavailable'), findsOneWidget);
      expect(bridge.configurationCalls, isEmpty);
      await _removeHost(tester);
    },
  );

  testWidgets(
    'disabled registered route is rejected before mounting its selector',
    (tester) async {
      final bridge = _ContextBridge(
        currentChatId: 'chat-a',
        publishIdentity: true,
      );
      addTearDown(bridge.close);
      await tester.pumpWidget(_app(bridge));
      await tester.pumpAndSettle();
      bridge.routes.clear();
      await tester.tap(find.text('Choose example.selector'));
      await tester.pumpAndSettle();
      expect(find.byType(Dialog), findsNothing);
      expect(bridge.renderStates, isEmpty);
      expect(find.textContaining('插件操作失败：'), findsOneWidget);
      expect(bridge.configurationCalls, isEmpty);
      await _removeHost(tester);
    },
  );

  testWidgets(
    'plugin menu sections render inside secondary plugins tab instead of controls tab',
    (tester) async {
      final bridge = _ContextBridge(
        currentChatId: 'chat-a',
        publishIdentity: true,
        includeSectionEntry: true,
      );
      addTearDown(bridge.close);
      await tester.pumpWidget(_app(bridge));
      await tester.pumpAndSettle();

      expect(find.text('Choose example.selector'), findsOneWidget);
      expect(find.text('Choose example.section'), findsNothing);

      await tester.tap(find.text('插件'));
      await tester.pumpAndSettle();
      expect(find.text('Choose example.section'), findsOneWidget);
      await _removeHost(tester);
    },
  );
}

/// Mounts a real shared menu under a root navigator without loading a plugin WebView.
Widget _app(_ContextBridge bridge, {bool mountOwner = true}) => MaterialApp(
  locale: const Locale('zh'),
  localizationsDelegates: AppLocalizations.localizationsDelegates,
  supportedLocales: AppLocalizations.supportedLocales,
  home: Scaffold(
    body: mountOwner ? _MenuOwner(bridge: bridge) : const SizedBox.shrink(),
  ),
);

/// Removes the host and its menu timers without running native assets bootstrap.
Future<void> _removeHost(WidgetTester tester) async {
  await tester.pumpWidget(const SizedBox.shrink());
  await tester.pumpAndSettle();
}

/// Opens an actual catalog selector through the production shared menu renderer.
Future<void> _openSelector(WidgetTester tester, _ContextBridge bridge) async {
  await tester.pumpWidget(_app(bridge));
  await tester.pumpAndSettle();
  await tester.tap(find.text('Choose example.selector'));
  await tester.pumpAndSettle();
  expect(find.byType(ToolPkgUiLauncherScreen), findsOneWidget);
  expect(find.byType(Dialog), findsOneWidget);
  expect(find.byType(AlertDialog), findsNothing);
}

/// Keeps the dialog owner alive after removal of the menu overlay.
class _MenuOwner extends StatefulWidget {
  /// Captures the same owning runtime used by both production composers.
  const _MenuOwner({required this.bridge});

  final _ContextBridge bridge;

  /// Creates a lifetime distinct from the dismissed input popup.
  @override
  State<_MenuOwner> createState() => _MenuOwnerState();
}

class _MenuOwnerState extends State<_MenuOwner> {
  late final ChatViewModel _viewModel;
  bool _menuVisible = true;

  /// Binds the actual generated chat proxy for this menu instance.
  @override
  void initState() {
    super.initState();
    _viewModel = ChatViewModel(bridge: widget.bridge);
  }

  /// Preserves the composer owner while dismissing its actual popup widget.
  @override
  Widget build(BuildContext context) => Align(
    alignment: Alignment.bottomCenter,
    child: _menuVisible
        ? AgentInputMenuPopup(
            viewModel: _viewModel,
            currentChatId: widget.bridge.currentChatId,
            isChatContextCurrent: () => mounted,
            onDismiss: () => setState(() => _menuVisible = false),
          )
        : const SizedBox.shrink(),
  );
}

/// Preserves deliberately opaque plugin input without host selection fields.
Map<String, Object?> _opaqueInput(String owner) => {
  'plugin-note': owner,
  'nested': [
    null,
    {'unchanged': 'plugin-owned'},
  ],
};

/// Describes a registered pure DSL route owned by an arbitrary test package.
core_proxy.ToolPkgUiRoute _route(String owner) => core_proxy.ToolPkgUiRoute(
  containerPackageName: owner,
  toolPkgId: owner,
  routeId: 'selector-route',
  uiModuleId: 'selector-route',
  runtime: 'compose_dsl',
  screen: 'ui/selector.js',
  title: 'Selector for $owner',
  description: '',
  moduleSpec: const {},
  keepAlive: false,
);

/// Supplies only generic display fields from a registered public API owner.
Map<String, Object?> _contextActions(
  String owner, {
  required bool publishIdentity,
  Map<String, Object?>? identityDisplay,
}) => {
  'identity': publishIdentity && owner == 'example.selector'
      ? identityDisplay ??
            {
              'title': 'Published identity',
              'avatarUri': null,
              'avatarAction': {
                'routeId': 'selector-route',
                'input': _opaqueInput(owner),
              },
            }
      : null,
  'backgroundUri': null,
};

/// Implements real proxy codecs and catalog/DSL events, never alternate production providers.
class _ContextBridge extends OperitRuntimeBridge {
  /// Requires explicit independent chat selection and plugin display state.
  _ContextBridge({
    required this.currentChatId,
    required this.publishIdentity,
    this.includeSectionEntry = false,
  }) : routes = [
         _route('example.selector'),
         _route('example.other'),
         if (includeSectionEntry) _route('example.section'),
       ];

  final bool includeSectionEntry;

  late final compose = ComposeSessionFixture(
    render: (state) {
      if (state.containsKey('presentation')) {
        renderStates.add(Map<String, Object?>.from(state));
      }
      final tree = Map<String, Object?>.from(
        (jsonDecode(_render(state)) as Map)['tree'] as Map,
      );
      if (alertDialogPresentation && state.containsKey('presentation')) {
        return <String, Object?>{
          'type': 'AlertDialog',
          'props': {
            'title': 'Memory status',
            'text': 'Memory interval details',
            'confirmText': 'Close details',
            'onConfirm': {'__actionId': 'cancel'},
            'onDismissRequest': {'__actionId': 'cancel'},
          },
          'children': <Object?>[],
          'slots': <String, Object?>{},
        };
      }
      if (!state.containsKey('presentation')) {
        final column = (tree['children'] as List).single as Map;
        for (var index = 0; index < menuExtraLines; index++) {
          (column['children'] as List).add({
            'type': 'Text',
            'props': {'text': 'Menu line $index'},
            'children': <Object?>[],
            'slots': <String, Object?>{},
          });
        }
      }
      return tree;
    },
    action: _action,
  );

  int menuExtraLines = 0;
  String? currentChatId;
  final bool publishIdentity;
  Map<String, Object?>? identityDisplay;
  Map<String, Object?>? avatars;
  final List<core_proxy.ToolPkgUiRoute> routes;
  final List<CoreCallRequest> calls = [];
  final List<Map<String, Object?>> renderStates = [];
  final List<String> events = [];
  final StreamController<String?> _selections =
      StreamController<String?>.broadcast();
  Completer<void>? commitGate;
  Completer<void>? configurationGate;
  Object? contextError;
  Object? configurationError;
  Object? switchError;
  Object? completionValue = true;
  bool durableCommitted = false;
  bool alertDialogPresentation = false;

  /// Retains exact authoritative profile-refresh requests for ownership assertions.
  List<CoreCallRequest> get configurationCalls =>
      calls.where((call) => call.methodName == 'chatConfiguration').toList();

  /// Emits real committed selection changes, including round trips to the same ID.
  void select(String? chatId) {
    currentChatId = chatId;
    _selections.add(chatId);
  }

  /// Releases the fixture's long-lived selected-chat stream after host disposal.
  Future<void> close() async {
    await _selections.close();
    await compose.close();
  }

  /// Handles only actual catalog, native menu, render and configuration methods.
  @override
  Future<Uint8List> callBytes(CoreCallRequest request) async {
    calls.add(request);
    final args = request.args as Map<String, Object?>;
    Object? value;
    switch (request.methodName) {
      case 'chatInputMenuSettings':
        value = const core_proxy.ChatInputMenuSettings(
          permissionMode: core_proxy.AiPermissionMode.full,
          disableStreamOutput: false,
          disableUserPreferenceDescription: false,
          pluginChangeVersion: 0,
          pluginToggles: [],
        ).toJson();
      case 'getToolReviewSettings':
        value = const <String, Object?>{
          'insideWorkspace': false,
          'outsideWorkspace': false,
          'highRiskTools': false,
        };
      case 'saveToolReviewSettings':
        value = null;
      case 'getToolPkgPublicApiOwners':
        if (args['apiName'] != 'chat.context.actions') {
          throw StateError('Unexpected API discovery');
        }
        value = [
          for (final owner in ['example.selector', 'example.other'])
            core_proxy.ToolPkgPublicApiOwner(
              containerPackageName: owner,
              apiName: 'chat.context.actions',
            ).toJson(),
        ];
      case 'invokeToolPkgPublicApi':
        if (args['methodName'] != 'chat.context.actions') {
          throw StateError('Unexpected API invocation');
        }
        if (contextError case final Object error) throw error;
        value = {
          ..._contextActions(
            args['packageName'] as String,
            publishIdentity: publishIdentity,
            identityDisplay: identityDisplay,
          ),
          if (args['packageName'] == 'example.selector') 'avatars': ?avatars,
        };
      case 'getToolPkgNavigationEntries':
        value = [
          for (final owner in ['example.selector', 'example.other'])
            core_proxy.ToolPkgNavigationEntry(
              containerPackageName: owner,
              toolPkgId: owner,
              entryId: 'input-menu',
              routeId: 'selector-route',
              params: _opaqueInput(owner),
              surface: 'chat_input_menu',
              title: 'Registration title',
              description: '',
              action: null,
              icon: null,
              order: 0,
            ).toJson(),
          if (includeSectionEntry)
            core_proxy.ToolPkgNavigationEntry(
              containerPackageName: 'example.section',
              toolPkgId: 'example.section',
              entryId: 'section-menu',
              routeId: 'selector-route',
              params: _opaqueInput('example.section'),
              surface: 'chat_input_menu_sections',
              title: 'Section title',
              description: '',
              action: null,
              icon: null,
              order: 0,
            ).toJson(),
        ];
      case 'getToolPkgUiRoutes':
        value = routes.map((route) => route.toJson()).toList();
      case 'getToolPkgContainerRuntime':
        value = _runtime(args['containerPackageName'] as String).toJson();
      case 'acquireToolPkgExecutionEngine':
      case 'releaseToolPkgExecutionEngine':
        value = null;
      case 'readToolPkgTextResource':
        value = 'export default function render() {}';
      case 'openComposeDslSession':
        value = compose.open();
      case 'switchChat':
        if (!durableCommitted) throw StateError('Switch before completion');
        if (switchError case final Object error) throw error;
        events.add('switch:${args['chatId']}');
        select(args['chatId'] as String);
        value = null;
      case 'chatConfiguration':
        if (!durableCommitted) {
          throw StateError('Configuration read before durable commit');
        }
        if (configurationError case final Object error) throw error;
        events.add('configuration:${args['chatId']}');
        await configurationGate?.future;
        value = const core_proxy.ChatConfigurationDisplayResult(
          contextKey: 'opaque-runtime-context',
          identity: core_proxy.ChatDisplayIdentity(
            title: 'Persisted participant',
            avatarUri: null,
          ),
          participants: [],
          initialMessages: [],
        ).toJson();
      default:
        throw StateError('Unexpected method: ${request.methodName}');
    }
    return encodeCoreLink({'Ok': value});
  }

  /// Submits only production Compose session commands.
  @override
  Future<CorePushSink> push(CorePushRequest request) => compose.submit(request);

  /// Rejects snapshot-based alternate bindings explicitly.
  @override
  Future<CoreEvent> watchSnapshot(CoreWatchRequest request) =>
      throw StateError('Unexpected snapshot');

  /// Replays selected-chat state and routes real registered DSL action events.
  @override
  Stream<CoreEvent> watchStream(CoreWatchRequest request) {
    if (request.propertyName == 'chatContextRevisionFlow') {
      return Stream.value(_event(request, 0));
    }
    if (request.propertyName == 'currentChatIdFlow') {
      return Stream<CoreEvent>.multi((controller) {
        final subscription = _selections.stream.listen(
          (chatId) => controller.add(_event(request, chatId)),
          onError: controller.addError,
          onDone: controller.close,
        );
        controller.onCancel = () {
          unawaited(subscription.cancel());
        };
        controller.add(_event(request, currentChatId));
      });
    }
    if (request.propertyName == 'updates') {
      return compose.updates(request);
    }
    throw StateError('Unexpected watch: ${request.propertyName}');
  }

  /// Resolves plugin actions after the simulated durable commit has finished.
  Future<Object?> _action(Map<String, Object?> state, String actionId) async {
    if (actionId == 'present') {
      return {
        'type': 'toolpkg.ui.present',
        'routeId': 'selector-route',
        'input': state['input'],
      };
    }
    final requestId = (state['presentation'] as Map)['requestId'];
    switch (actionId) {
      case 'commit':
        await commitGate?.future;
        durableCommitted = true;
        events.add('durable.commit');
        return {
          'type': ContributionPresentationResult.completeType,
          'requestId': requestId,
          'value': completionValue,
        };
      case 'cancel':
        return {
          'type': ContributionPresentationResult.cancelType,
          'requestId': requestId,
        };
      case 'wrong':
        return {
          'type': ContributionPresentationResult.completeType,
          'requestId': 'unowned-request',
          'value': true,
        };
      case 'ordinary':
        return {'preview': true};
      default:
        throw StateError('Unexpected action: $actionId');
    }
  }
}

/// Renders an actual embedded DSL dialog with explicit V1 cancellation and actions.
String _render(Map<String, Object?> state, {Object? result}) {
  if (!state.containsKey('presentation')) {
    return jsonEncode({
      'success': true,
      'tree': {
        'type': 'Row',
        'props': {
          'fillMaxWidth': true,
          'onClick': {'__actionId': 'present'},
        },
        'children': [
          {
            'type': 'Column',
            'props': {},
            'children': [
              {
                'type': 'Text',
                'props': {
                  'text': 'Choose ${(state['input'] as Map)['plugin-note']}',
                },
                'children': [],
                'slots': {},
              },
              {
                'type': 'Text',
                'props': {'text': 'DSL participant'},
                'children': [],
                'slots': {},
              },
            ],
            'slots': {},
          },
        ],
        'slots': {},
      },
      'state': state,
      'memo': {},
      'actionResult': result,
    });
  }
  return jsonEncode({
    'success': true,
    'tree': {
      'type': 'Dialog',
      'props': {
        'closeOnDismissRequest': false,
        'properties': {
          'dismissOnBackPress': true,
          'dismissOnClickOutside': true,
        },
        'onDismissRequest': {'__actionId': 'cancel'},
      },
      'children': [
        {
          'type': 'Column',
          'props': {'width': 360, 'height': 320},
          'children': [
            for (final entry in <String, String>{
              'commit': 'Commit choice',
              'cancel': 'Cancel choice',
              'wrong': 'Wrong request',
              'ordinary': 'Ordinary preview',
            }.entries)
              {
                'type': 'Button',
                'props': {
                  'text': entry.value,
                  'onClick': {'__actionId': entry.key},
                },
                'children': <Object?>[],
                'slots': <String, Object?>{},
              },
          ],
          'slots': <String, Object?>{},
        },
      ],
      'slots': <String, Object?>{},
    },
    'state': state,
    'memo': <String, Object?>{},
    'actionResult': result,
  });
}

/// Encodes an authoritative selected-chat watch value.
CoreEvent _event(CoreWatchRequest request, Object? value) => CoreEvent.raw(
  requestId: request.requestId,
  target: request.target,
  propertyName: request.propertyName,
  kind: 'Changed',
  decodeValue: decodeCoreLink<Object?>,
  valueBytes: encodeCoreLink(value),
);

/// Creates complete registered container metadata for the existing embedded launcher.
core_proxy.ToolPkgContainerRuntime _runtime(String owner) =>
    core_proxy.ToolPkgContainerRuntime(
      networkTlsProfiles: false,
      toolPermissionHooks: const [],
      suspends: const [],
      chatLifecycleHooks: const [],
      packageName: owner,
      displayName: const core_proxy.LocalizedText(
        values: {'default': 'Generic test package'},
      ),
      description: const core_proxy.LocalizedText(
        values: {'default': 'Registry fixture'},
      ),
      version: '1.0.0',
      apiVersion: '2.0.0',
      publicApi: null,
      publicApis: const [],
      requires: const [],
      optionalRequires: const [],
      dependencyIssues: const [],
      manifestExtensions: const {},
      author: const ['Operit'],
      mainEntry: 'dist/main.js',
      themes: const [],
      license: null,
      sourceType: core_proxy.ToolPkgSourceType.externalValue,
      sourcePath: 'test',
      subpackages: const [],
      resources: const [],
      wasmModules: const [],
      workflowTemplates: const [],
      workspaceTemplates: const [],
      uiModules: const [],
      uiRoutes: const [
        core_proxy.ToolPkgUiRouteRuntime(
          id: 'selector-route',
          routeId: 'selector-route',
          runtime: 'compose_dsl',
          screenExport: null,
          screen: 'ui/selector.js',
          title: core_proxy.LocalizedText(values: {'default': 'Selection'}),
          keepAlive: false,
        ),
      ],
      chatComposerSlots: const [],
      navigationEntries: const [],
      desktopWidgets: const [],
      appLifecycleHooks: const [],
      messageProcessingPlugins: const [],
      xmlRenderPlugins: const [],
      inputMenuTogglePlugins: const [],
      chatInputHooks: const [],
      chatViewHooks: const [],
      chatMessageHooks: const [],
      messageTransformHooks: const [],
      messageStreamTransforms: const [],
      chatResponseHooks: const [],
      chatMessageMenuItems: const [],
      chatRuntimeHooks: const [],
      hostEventHooks: const [],
      toolLifecycleHooks: const [],
      promptInputHooks: const [],
      promptHistoryHooks: const [],
      promptEstimateHistoryHooks: const [],
      systemPromptComposeHooks: const [],
      toolPromptComposeHooks: const [],
      promptFinalizeHooks: const [],
      promptEstimateFinalizeHooks: const [],
      summaryGenerateHooks: const [],
      coreCommands: const [],
      aiProviders: const [],
      manifestExtensionHandlers: const [],
      logoResource: null,
      marketOrigin: null,
    );
