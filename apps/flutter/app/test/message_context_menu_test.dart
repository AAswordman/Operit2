import 'dart:async';
import 'dart:typed_data';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:operit2/core/bridge/OperitRuntimeBridge.dart';
import 'package:operit2/core/link/CoreLinkCodec.dart';
import 'package:operit2/core/link/CoreLinkProtocol.dart';
import 'package:operit2/core/logging/ClientLogger.dart';
import 'package:operit2/core/proxy/generated/CoreProxyClients.g.dart';
import 'package:operit2/core/proxy/generated/CoreProxyModels.g.dart';
import 'package:operit2/data/preferences/UserPreferencesManager.dart';
import 'package:operit2/l10n/generated/app_localizations.dart';
import 'package:operit2/ui/common/ChatResponsePresentation.dart';
import 'package:operit2/ui/theme/OperitTheme.dart';
import 'package:operit2/ui/features/chat/components/MessageContextMenu.dart';
import 'package:operit2/ui/features/chat/components/style/common/HiddenUserMessagePlaceholder.dart';
import 'package:operit2/ui/common/components/RetainedPage.dart';

/// Verifies message editing, selected-revision deletion and generic plugin menu dispatch.
void main() {
  setUpAll(ClientLogger.initialize);

  for (final showThinking in [false, true]) {
    testWidgets(
      'long press opens the original reply and tools (thinking $showThinking)',
      (tester) async {
        await _openMenu(
          tester,
          selectedVariantIndex: 0,
          variantCount: 1,
          showThinking: showThinking,
        );
        await tester.tap(find.text('查看原始回复'));
        await tester.pumpAndSettle();
        final source = tester
            .widget<SelectableText>(find.byType(SelectableText))
            .data!;
        expect(source, contains('original answer'));
        expect(source, contains('<tool name="lookup"/>'));
        expect(source, contains('lookup result'));
        expect(source.contains('private thinking'), showThinking);
        expect(source, isNot(contains('Assistant reply')));
      },
    );
  }

  for (final favorite in [false, true]) {
    testWidgets('toggles favorite $favorite before refreshing', (tester) async {
      final actions = <String>[];
      await _openMenu(
        tester,
        selectedVariantIndex: 0,
        variantCount: 1,
        isFavorite: favorite,
        onToggleFavorite: (timestamp, value) async =>
            actions.add('$timestamp:$value'),
        onRefresh: () async => actions.add('refresh'),
      );
      await tester.tap(find.text(favorite ? '取消收藏' : '收藏消息'));
      await tester.pumpAndSettle();
      expect(actions, ['123:${!favorite}', 'refresh']);
      expect(tester.takeException(), isNull);
    });
  }

  testWidgets('disables regeneration while the chat is busy', (tester) async {
    final actions = <int>[];
    await _openMenu(
      tester,
      selectedVariantIndex: 0,
      variantCount: 1,
      isChatBusy: true,
      onRegenerateMessage: (timestamp) async => actions.add(timestamp),
    );
    final entry = tester.widget<PopupMenuItem<dynamic>>(
      find
          .ancestor(
            of: find.text('重新生成'),
            matching: find.byWidgetPredicate(
              (widget) => widget is PopupMenuItem,
            ),
          )
          .first,
    );
    expect(entry.enabled, isFalse);
    await tester.tap(find.text('重新生成'));
    await tester.pumpAndSettle();
    expect(actions, isEmpty);
    expect(tester.takeException(), isNull);
  });

  testWidgets('regenerates without reloading the live preview', (tester) async {
    final actions = <String>[];
    await _openMenu(
      tester,
      selectedVariantIndex: 0,
      variantCount: 1,
      onRegenerateMessage: (timestamp) async =>
          actions.add('regenerate:$timestamp'),
      onRefresh: () async => actions.add('refresh'),
    );
    await tester.tap(find.text('重新生成'));
    await tester.pumpAndSettle();
    expect(actions, ['regenerate:123']);
    expect(tester.takeException(), isNull);
  });

  testWidgets('shows a rejected regeneration without an unhandled error', (
    tester,
  ) async {
    var refreshed = false;
    await _openMenu(
      tester,
      selectedVariantIndex: 0,
      variantCount: 1,
      onRegenerateMessage: (_) async => throw StateError('Chat is busy'),
      onRefresh: () async => refreshed = true,
    );
    await tester.tap(find.text('重新生成'));
    await tester.pumpAndSettle();
    expect(find.text('Bad state: Chat is busy'), findsOneWidget);
    expect(refreshed, isFalse);
    expect(tester.takeException(), isNull);
  });

  test(
    'copy preserves plugin-owned markup without interpreting its business',
    () {
      const text = '<memory>Plugin-owned payload</memory>\nVisible message';
      expect(cleanMessageContent(text), text);
    },
  );

  testWidgets('hidden user menu omits source actions and plugin lookup', (
    tester,
  ) async {
    final bridge = _MessageMenuBridge(withPluginAction: true);
    await _openMenu(
      tester,
      bridge: bridge,
      sender: 'user',
      displayMode: ChatMessageDisplayMode.hiddenPlaceholder,
      selectedVariantIndex: 0,
      variantCount: 1,
    );
    expect(find.text('复制消息'), findsNothing);
    expect(find.text('编辑并重发'), findsNothing);
    expect(find.text('Opaque plugin action'), findsNothing);
    expect(bridge.menuRequests, 0);
    expect(find.byType(AlertDialog), findsNothing);
    for (final action in ['收藏消息', '回滚到此处', '删除', '消息信息', '多选']) {
      expect(find.text(action), findsOneWidget);
    }
    expect(tester.takeException(), isNull);
  });

  for (final sender in ['user', 'ai']) {
    testWidgets('native $sender menu preserves its editing action', (
      tester,
    ) async {
      await _openMenu(
        tester,
        sender: sender,
        selectedVariantIndex: 0,
        variantCount: 1,
      );
      expect(find.text('查看原始回复'), findsNothing);
      expect(find.text('加入记忆队列'), findsNothing);
      expect(find.text('修改记忆'), sender == 'ai' ? findsOneWidget : findsNothing);
    });
  }

  for (final selectedVariantIndex in <int>[0, 1, 2]) {
    testWidgets(
      'AI memory edit forwards selected revision $selectedVariantIndex to the message editor',
      (tester) async {
        final selected = <ChatMessage>[];
        await _openMenu(
          tester,
          selectedVariantIndex: selectedVariantIndex,
          variantCount: 3,
          onSelectMessageToEdit: selected.add,
        );
        await tester.tap(find.text('修改记忆'));
        await tester.pumpAndSettle();
        expect(selected, hasLength(1));
        expect(selected.single.timestamp, 123);
        expect(selected.single.sender, 'ai');
        expect(selected.single.selectedVariantIndex, selectedVariantIndex);
        expect(selected.single.pluginExtensions, {
          'arbitrary.plugin': {'opaque': 'unchanged'},
        });
        expect(tester.takeException(), isNull);
      },
    );
  }

  testWidgets(
    'forwards arbitrary registered action and opaque message namespace',
    (tester) async {
      final bridge = _MessageMenuBridge(withPluginAction: true);
      await _openMenu(
        tester,
        bridge: bridge,
        selectedVariantIndex: 2,
        variantCount: 3,
      );
      await tester.tap(find.text('Opaque plugin action'));
      await tester.pumpAndSettle();
      expect(bridge.invocations, hasLength(1));
      final args = bridge.invocations.single;
      expect(args['containerPackageName'], 'arbitrary.plugin');
      expect(args['itemId'], 'opaque_action');
      expect(args['chatId'], 'chat');
      final message = args['message'] as Map;
      expect(message['timestamp'], 123);
      expect(message['selectedVariantIndex'], 2);
      expect(message['pluginExtensions'], {
        'arbitrary.plugin': {'opaque': 'unchanged'},
      });
      expect(tester.takeException(), isNull);
    },
  );

  for (final bubblesOnly in [false, true]) {
    testWidgets(
      'plugin menu snapshots a live reply without exporting its stream ($bubblesOnly)',
      (tester) async {
        var listens = 0;
        final live = StreamController<MarkdownStreamEvent>.broadcast(
          onListen: () => listens++,
        );
        addTearDown(live.close);
        final bridge = _MessageMenuBridge(withPluginAction: true);
        await _openMenu(
          tester,
          bridge: bridge,
          selectedVariantIndex: 2,
          variantCount: 3,
          contentStream: live.stream,
          showThinking: bubblesOnly ? true : null,
          isChatBusy: true,
        );
        await tester.tap(find.text('Opaque plugin action'));
        await tester.pumpAndSettle();
        expect(tester.takeException(), isNull);
        expect(bridge.invocations, hasLength(1));
        final args = bridge.invocations.single;
        final message = args['message'] as Map;
        expect(message['contentStream'], isNull);
        expect(
          message['content'],
          bubblesOnly ? 'Assistant reply' : 'partial answer',
        );
        expect(
          (message['parts'] as List).single['content'],
          message['content'],
        );
        expect(message['sender'], 'ai');
        expect(message['timestamp'], 123);
        expect(message['selectedVariantIndex'], 2);
        expect(message['variantCount'], 3);
        expect(message['provider'], 'test');
        expect(message['completedAt'], 0);
        expect((message['pluginExtensions'] as Map)['arbitrary.plugin'], {
          'opaque': 'unchanged',
        });
        if (bubblesOnly) {
          expect(
            (message['pluginExtensions'] as Map)[responsePresentationExtension],
            isNotNull,
          );
        }
        expect(listens, 0);
        expect(live.isClosed, isFalse);
      },
    );
  }

  testWidgets(
    'does not offer variant deletion for a reply without alternates',
    (tester) async {
      await _openMenu(tester, selectedVariantIndex: 0, variantCount: 1);

      expect(find.text('删除当前变体'), findsNothing);
      expect(find.text('删除'), findsOneWidget);
    },
  );

  for (final selectedVariantIndex in <int>[0, 1, 2]) {
    testWidgets(
      'deletes selected revision $selectedVariantIndex before refreshing',
      (tester) async {
        final actions = <String>[];
        await _openMenu(
          tester,
          selectedVariantIndex: selectedVariantIndex,
          variantCount: 3,
          onDeleteMessageVariant: (timestamp, variantIndex) async {
            actions.add('delete:$timestamp:$variantIndex');
          },
          onRefresh: () async {
            actions.add('refresh');
          },
        );

        expect(find.text('删除当前变体'), findsOneWidget);
        await tester.tap(find.text('删除当前变体'));
        await tester.pumpAndSettle();

        expect(actions, <String>[
          'delete:123:$selectedVariantIndex',
          'refresh',
        ]);
        expect(tester.takeException(), isNull);
      },
    );
  }
}

/// Builds a canonical part for inspecting a split reply from the menu.
MessagePart _part(MessagePartKind kind, String content) => MessagePart(
  partId: kind.name,
  sequence: kind.index,
  kind: kind,
  content: content,
  toolCallId: null,
  toolName: null,
  attributes: const {},
);

/// Opens the real long-press menu for a message with explicit variant metadata.
Future<void> _openMenu(
  WidgetTester tester, {
  required int selectedVariantIndex,
  required int variantCount,
  String sender = 'ai',
  ChatMessageDisplayMode displayMode = ChatMessageDisplayMode.normal,
  bool isFavorite = false,
  bool? showThinking,
  MessageFavoriteAction? onToggleFavorite,
  _MessageMenuBridge? bridge,
  MessageVariantAction? onDeleteMessageVariant,
  MessageSelectionAction? onSelectMessageToEdit,
  MessageTimestampAction? onRegenerateMessage,
  bool isChatBusy = false,
  Stream<MarkdownStreamEvent>? contentStream,
  Future<void> Function()? onRefresh,
}) async {
  await tester.binding.setSurfaceSize(const Size(800, 1200));
  addTearDown(() => tester.binding.setSurfaceSize(null));
  final clients = GeneratedCoreProxyClients(bridge ?? _MessageMenuBridge());
  final message = ChatMessage(
    pluginExtensions: {
      'arbitrary.plugin': {'opaque': 'unchanged'},
      if (showThinking != null)
        responsePresentationExtension: {
          'bubblesOnly': true,
          'pending': false,
          'bubbles': [
            [_part(MessagePartKind.markdown, 'Assistant reply').toJson()],
          ],
        },
    },
    sender: sender,
    parts: [
      if (contentStream != null && showThinking == null)
        _part(MessagePartKind.markdown, 'partial answer'),
      if (showThinking != null) ...[
        _part(MessagePartKind.thinking, 'private thinking'),
        _part(MessagePartKind.toolCall, '<tool name="lookup"/>'),
        _part(MessagePartKind.toolResult, 'lookup result'),
        _part(MessagePartKind.markdown, 'original answer'),
      ],
    ],
    timestamp: 123,
    roleName: 'assistant',
    selectedVariantIndex: selectedVariantIndex,
    variantCount: variantCount,
    provider: 'test',
    modelName: 'test',
    inputTokens: 0,
    outputTokens: 0,
    cachedInputTokens: 0,
    sentAt: 0,
    outputDurationMs: 0,
    waitDurationMs: 0,
    completedAt: contentStream == null ? 1 : 0,
    displayMode: displayMode,
    isFavorite: isFavorite,
    contentStream: contentStream,
  );

  /// Keeps the test locale inside the application theme's own MaterialApp.
  Future<void> pumpMenu(Widget app) {
    if (showThinking == null) return tester.pumpWidget(app);
    return tester.pumpWidget(
      OperitTheme(
        initialThemePreferenceSnapshot: ThemePreferenceSnapshot.fromJson({
          ...UserPreferencesManager.defaultThemePreferenceSnapshot.toJson(),
          'showThinkingProcess': showThinking,
        }),
        initialThemeIsReady: false,
        unconfiguredChildEnabled: true,
        hostInteractionHostsEnabled: false,
        child: app,
      ),
    );
  }

  await pumpMenu(
    MaterialApp(
      locale: const Locale('zh'),
      localizationsDelegates: AppLocalizations.localizationsDelegates,
      supportedLocales: AppLocalizations.supportedLocales,
      home: Scaffold(
        body: Padding(
          padding: const EdgeInsets.only(left: 80, top: 100),
          child: RetainedPage(
            active: true,
            child: Center(
              child: MessageContextMenu(
                message: message,
                chatId: 'chat',
                messageIndex: 0,
                clients: clients,
                packageManager: clients.application.packageManager(),
                onToggleFavoriteMessage:
                    onToggleFavorite ?? (timestamp, isFavorite) async {},
                onDeleteMessageVariant: onDeleteMessageVariant,
                onSelectMessageToEdit: onSelectMessageToEdit,
                onRegenerateMessage: onRegenerateMessage,
                isChatBusy: isChatBusy,
                onRefresh: onRefresh,
                child: SizedBox(
                  width: 200,
                  height: 60,
                  child: displayMode == ChatMessageDisplayMode.hiddenPlaceholder
                      ? HiddenUserMessagePlaceholder(
                          message: message,
                          textColor: Colors.black,
                          enableDialogs: true,
                        )
                      : const Text('Assistant reply'),
                ),
              ),
            ),
          ),
        ),
      ),
    ),
  );
  final content = find.text(
    displayMode == ChatMessageDisplayMode.hiddenPlaceholder
        ? '自动触发'
        : 'Assistant reply',
  );
  final anchor = tester.getCenter(content);
  await tester.longPress(content);
  await tester.pumpAndSettle();
  expect(
    find.text(
      sender == 'ai'
          ? '重新生成'
          : displayMode == ChatMessageDisplayMode.hiddenPlaceholder
          ? '回滚到此处'
          : '编辑并重发',
    ),
    findsOneWidget,
  );
  // The themed desktop surface scales its overlay. Check the action there
  // and keep the pixel-position assertions on the unscaled menu fixture.
  if (showThinking != null) {
    expect(find.text('查看原始回复'), findsOneWidget);
    return;
  }
  final firstItem = tester.getRect(
    find.byWidgetPredicate((widget) => widget is PopupMenuItem).first,
  );
  if (anchor.dx < 400) {
    expect(firstItem.left, closeTo(anchor.dx, 0.1));
  } else {
    expect(firstItem.right, closeTo(anchor.dx + 1, 0.1));
  }
  expect(firstItem.top, closeTo(anchor.dy + 8, 0.1));
}

/// Supplies an empty extension menu through the actual Core bridge codec.
class _MessageMenuBridge extends OperitRuntimeBridge {
  _MessageMenuBridge({this.withPluginAction = false});
  final bool withPluginAction;
  final invocations = <Map<String, Object?>>[];
  int menuRequests = 0;

  /// Returns only the extension-menu response expected by this fixture.
  @override
  Future<Uint8List> callBytes(CoreCallRequest request) async {
    expect(request.target, 'core/application.packageManager');
    switch (request.methodName) {
      case 'getToolPkgChatMessageMenuItems':
        menuRequests++;
        return encodeCoreLink({'Ok': [
            if (withPluginAction)
              const ToolPkgChatMessageMenuItem(
                containerPackageName: 'arbitrary.plugin',
                itemId: 'opaque_action',
                title: 'Opaque plugin action',
                icon: null,
                order: 1,
                dialog: null,
              ).toJson(),
          ]});
      case 'invokeToolPkgChatMessageMenuItem':
        invocations.add(Map<String, Object?>.from(request.args as Map));
        return encodeCoreLink({'Ok': null});
      default:
        throw StateError(
          'Unexpected host menu operation: ${request.methodName}',
        );
    }
  }

  /// Rejects push operations outside this menu fixture.
  @override
  Future<CorePushSink> push(CorePushRequest request) =>
      throw UnimplementedError();

  /// Rejects snapshot operations outside this menu fixture.
  @override
  Future<CoreEvent> watchSnapshot(CoreWatchRequest request) =>
      throw UnimplementedError();

  /// Rejects stream operations outside this menu fixture.
  @override
  Stream<CoreEvent> watchStream(CoreWatchRequest request) =>
      throw UnimplementedError();
}
