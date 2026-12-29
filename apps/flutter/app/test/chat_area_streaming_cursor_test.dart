import 'support/markdown_event_fixture.dart';

import 'dart:async';
import 'dart:convert';

import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter/scheduler.dart' show Ticker, TickerProvider;
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:operit2/core/bridge/OperitRuntimeBridge.dart';
import 'package:operit2/core/link/CoreLinkCodec.dart';
import 'package:operit2/core/link/CoreLinkProtocol.dart';
import 'package:operit2/core/logging/ClientLogger.dart';
import 'package:operit2/core/proxy/generated/CoreProxyClients.g.dart';
import 'package:operit2/core/proxy/generated/CoreProxyModels.g.dart'
    hide ChatMessageLocatorPreview;
import 'package:operit2/data/preferences/UserPreferencesManager.dart';
import 'package:operit2/l10n/generated/app_localizations.dart';
import 'package:operit2/ui/common/markdown/MarkdownRemoteImage.dart';
import 'package:operit2/ui/common/markdown/EnhancedCodeBlock.dart';
import 'package:operit2/ui/common/markdown/MarkdownNodeGrouper.dart';
import 'support/semantic_markdown_fixture.dart';
import 'package:operit2/ui/common/markdown/StreamMarkdownRenderer.dart';
import 'package:operit2/ui/common/markdown/StreamMarkdownRendererState.dart';
import 'package:operit2/ui/features/chat/components/ChatArea.dart';
import 'package:operit2/ui/features/chat/components/ChatMessageExtent.dart';
import 'package:operit2/ui/features/chat/components/ChatScrollNavigator.dart';
import 'package:operit2/ui/features/chat/components/ChatScrollRailGeometry.dart';
import 'package:operit2/ui/features/chat/components/MessageContextMenu.dart';
import 'package:operit2/ui/features/chat/components/TransformedChatMessage.dart'
    show chatMessageProjectionEnabled;
import 'package:operit2/ui/features/chat/components/part/StructuredMessagePartRenderer.dart';
import 'package:operit2/ui/features/chat/components/part/ToolDisplayComponents.dart';
import 'package:operit2/ui/features/chat/components/part/ThinkToolsXmlNodeGrouper.dart';
import 'package:operit2/ui/features/chat/components/style/cursor/CursorStyleChatMessage.dart';
import 'package:operit2/ui/features/chat/components/style/common/ChatTimelineMarker.dart';
import 'package:operit2/ui/features/chat/components/style/bubble/BubbleAiMessageComposable.dart';
import 'package:operit2/ui/features/chat/viewmodel/ChatViewModel.dart';
import 'package:operit2/ui/features/moss/MossConversation.dart'
    show mossConversationId;
import 'package:operit2/ui/features/moss/MossReplyActivity.dart' show MossReplica;
import 'package:operit2/ui/theme/OperitTheme.dart';

/// Counts how many positions the owner controller holds at once.
class _PositionPeakController extends ScrollController {
  var peak = 0;

  /// Records the high-water mark after each viewport registration.
  @override
  void attach(ScrollPosition position) {
    super.attach(position);
    if (positions.length > peak) {
      peak = positions.length;
    }
  }
}

/// Verifies transcript rendering and scroll ownership across asynchronous updates.
void main() {
  setUpAll(ClientLogger.initialize);

  for (final style in ['bubble', 'cursor']) {
    testWidgets('$style switch marker edits and deletes its own instruction', (
      tester,
    ) async {
      final scroll = ScrollController();
      final autoScroll = ValueNotifier(false);
      final bridge = _testChatBridge();
      addTearDown(scroll.dispose);
      addTearDown(autoScroll.dispose);
      final part = _heightTestMessage(0, lines: 1).parts.single.toJson();
      final marker = ChatMessage.fromJson({
        ..._aiMessage(parts: [], timestamp: 42).toJson(),
        'sender': 'switch',
        'parts': [
          {...part, 'partId': 'from', 'content': 'Windows'},
          {...part, 'partId': 'direction', 'sequence': 1, 'content': ' → '},
          {...part, 'partId': 'to', 'sequence': 2, 'content': 'Android'},
        ],
        'pluginExtensions': {
          'host.chat.switch': {'prompt': 'private snapshot'},
          'host.chat.environment': {'prompt': 'phone snapshot'},
        },
      });
      await tester.pumpWidget(
        _chatArea(
          bridge: bridge,
          message: marker,
          isLoading: false,
          scrollController: scroll,
          autoScrollToBottom: autoScroll,
          themeSnapshot: ThemePreferenceSnapshot.fromJson({
            ...UserPreferencesManager.defaultThemePreferenceSnapshot.toJson(),
            'aiChatStyle': style,
          }),
        ),
      );
      await tester.pumpAndSettle();
      final markerWidth = tester
          .getSize(find.byType(SwitchMessageMarker))
          .width;
      expect(markerWidth, greaterThan(420));
      expect(
        tester.getSize(find.byKey(const ValueKey('switch-toggle'))).width,
        markerWidth,
      );
      final label = find.text('Windows');
      final l10n = AppLocalizations.of(tester.element(label))!;
      await tester.tap(label);
      await tester.pumpAndSettle();
      expect(find.text(bridge.instruction), findsOneWidget);
      expect(
        tester.getSize(find.byKey(const ValueKey('switch-content'))).width,
        markerWidth - 20,
      );
      expect(find.textContaining('private snapshot'), findsNothing);
      await tester.tap(find.text(l10n.chatDeviceSwitchPrompts));
      await tester.pumpAndSettle();
      expect(find.byType(Dialog), findsNothing);
      expect(find.text('private snapshot'), findsOneWidget);
      expect(find.text('phone snapshot'), findsOneWidget);
      await tester.enterText(find.byType(TextField).first, 'new source');
      await tester.enterText(find.byType(TextField).last, 'new target');
      await tester.tap(find.text(l10n.save));
      await tester.pumpAndSettle();
      expect(bridge.switchEdit, {
        'sourcePrompt': 'new source',
        'targetPrompt': 'new target',
      });
      expect(find.byType(Dialog), findsNothing);
      await tester.tap(find.byTooltip(l10n.edit));
      await tester.pumpAndSettle();
      const edited = 'New <tool>raw</tool>\n\ninstruction';
      final fields = find.byType(TextField);
      expect(fields, findsNWidgets(3));
      await tester.enterText(fields.first, '');
      await tester.pump();
      final save = find.widgetWithText(FilledButton, l10n.save);
      expect(tester.widget<FilledButton>(save).onPressed, isNull);
      await tester.enterText(fields.first, 'PC → A');
      await tester.enterText(fields.at(1), 'Phone');
      await tester.enterText(fields.last, edited);
      await tester.pumpAndSettle();
      await tester.tap(find.text(l10n.save));
      await tester.pumpAndSettle();
      expect(bridge.instruction, edited);
      expect(bridge.switchEdit, {
        'from': 'PC → A',
        'to': 'Phone',
        'instruction': edited,
      });
      expect(find.text(edited), findsOneWidget);
      await tester.tap(label);
      await tester.pumpAndSettle();
      expect(find.text(edited), findsNothing);
      await tester.tap(find.text('Android'));
      await tester.pumpAndSettle();
      expect(find.text(edited), findsOneWidget);
      await tester.tap(find.byTooltip(l10n.delete));
      await tester.pumpAndSettle();
      expect(find.byType(Dialog), findsNothing);
      await tester.tap(find.text(l10n.cancel));
      await tester.pumpAndSettle();
      expect(bridge.deletedSwitch, isFalse);
      await tester.tap(find.byTooltip(l10n.delete));
      await tester.pumpAndSettle();
      await tester.tap(find.widgetWithText(FilledButton, l10n.delete));
      await tester.pumpAndSettle();
      expect(bridge.deletedSwitch, isTrue);
      expect(find.byType(Dialog), findsNothing);
      expect(tester.takeException(), isNull);
    });

    testWidgets('$style user text separates selection and message gestures', (
      tester,
    ) async {
      final dispatcher = tester.binding.platformDispatcher;
      dispatcher.localesTestValue = const [Locale('zh')];
      addTearDown(dispatcher.clearLocalesTestValue);
      final scroll = ScrollController();
      final autoScroll = ValueNotifier(false);
      addTearDown(scroll.dispose);
      addTearDown(autoScroll.dispose);
      const text = 'Alpha bravo charlie delta';
      final message = ChatMessage.fromJson({
        ..._heightTestMessageWithContent(0, text).toJson(),
        'sender': 'user',
      });
      await tester.pumpWidget(
        _chatArea(
          messages: [message, _heightTestMessage(1, lines: 80)],
          isLoading: false,
          scrollController: scroll,
          autoScrollToBottom: autoScroll,
          themeSnapshot: ThemePreferenceSnapshot.fromJson({
            ...UserPreferencesManager.defaultThemePreferenceSnapshot.toJson(),
            'userChatStyle': style,
          }),
        ),
      );
      await tester.pumpAndSettle();
      final body = find.text(text);
      final l10n = AppLocalizations.of(tester.element(body))!;
      final menuItem = find.text(l10n.chatEditResend);
      scroll.jumpTo(tester.getTopLeft(body).dy - 2);
      await tester.pumpAndSettle();
      final offset = scroll.offset;
      final editable = tester.state<EditableTextState>(body);
      final bounds = tester.getRect(body);
      final firstWord = bounds.centerLeft + const Offset(8, 0);
      String? copied;
      tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
        SystemChannels.platform,
        (call) async {
          if (call.method == 'Clipboard.setData') {
            copied = (call.arguments as Map)['text'] as String;
          }
          return null;
        },
      );

      await tester.longPressAt(firstWord);
      await tester.pumpAndSettle();
      expect(menuItem, findsOneWidget);
      expect(editable.widget.focusNode.hasFocus, isFalse);
      expect(scroll.offset, offset);
      Navigator.of(tester.element(menuItem)).pop();
      await tester.pumpAndSettle();

      await tester.tapAt(
        firstWord,
        kind: PointerDeviceKind.mouse,
        buttons: kSecondaryMouseButton,
      );
      await tester.pumpAndSettle();
      expect(menuItem, findsOneWidget);
      expect(scroll.offset, offset);
      Navigator.of(tester.element(menuItem)).pop();
      await tester.pumpAndSettle();

      await tester.dragFrom(
        firstWord,
        const Offset(90, 0),
        kind: PointerDeviceKind.mouse,
      );
      await tester.pumpAndSettle();
      expect(editable.textEditingValue.selection.isCollapsed, isFalse);
      expect(menuItem, findsNothing);
      expect(scroll.offset, offset);
      await tester.sendKeyDownEvent(LogicalKeyboardKey.controlLeft);
      await tester.sendKeyEvent(LogicalKeyboardKey.keyC);
      await tester.sendKeyUpEvent(LogicalKeyboardKey.controlLeft);
      expect(copied, editable.textEditingValue.selection.textInside(text));

      await tester.tapAt(firstWord);
      await tester.pump(const Duration(milliseconds: 75));
      await tester.tapAt(firstWord);
      await tester.pumpAndSettle();
      expect(editable.textEditingValue.selection.textInside(text), 'Alpha');
      expect(find.byType(AdaptiveTextSelectionToolbar), findsOneWidget);
      expect(editable.widget.showSelectionHandles, isTrue);
      expect(menuItem, findsNothing);
      expect(scroll.offset, offset);

      final copyLabel = MaterialLocalizations.of(
        editable.context,
      ).copyButtonLabel;
      await tester.tap(find.text(copyLabel));
      await tester.pumpAndSettle();
      expect(copied, 'Alpha');

      await tester.tapAt(firstWord);
      await tester.pump(const Duration(milliseconds: 75));
      await tester.longPressAt(firstWord);
      await tester.pumpAndSettle();
      expect(menuItem, findsOneWidget);
      expect(editable.widget.focusNode.hasFocus, isFalse);
      expect(find.byType(AdaptiveTextSelectionToolbar), findsNothing);
      expect(scroll.offset, offset);
      Navigator.of(tester.element(menuItem)).pop();
      await tester.pumpAndSettle();

      await tester.dragFrom(firstWord, const Offset(0, -90));
      await tester.pumpAndSettle();
      expect(scroll.offset, greaterThan(offset));
      expect(menuItem, findsNothing);
    });
  }

  for (final tailOrigin in [false, true]) {
    testWidgets(
      'prepares bubbles before scrolling them into view, tail origin=$tailOrigin',
      (tester) async {
        final scroll = ScrollController();
        final autoScroll = ValueNotifier(tailOrigin);
        final bridge = _ScriptedGeneratedChatBridge()
          ..messageProjectionDelay = const Duration(milliseconds: 80);
        addTearDown(scroll.dispose);
        addTearDown(autoScroll.dispose);
        addTearDown(bridge.dispose);
        final parsed = <String>[];
        final messages = List.generate(
          80,
          (index) => _heightTestMessageWithContent(
            index,
            'Prefetch $tailOrigin row $index\n${List.filled(8, 'Body line').join('\n')}',
          ),
        );
        await tester.pumpWidget(
          _chatArea(
            bridge: bridge,
            messages: messages,
            isLoading: false,
            scrollController: scroll,
            autoScrollToBottom: autoScroll,
            themeSnapshot: ThemePreferenceSnapshot.fromJson({
              ...UserPreferencesManager.defaultThemePreferenceSnapshot.toJson(),
              'aiChatStyle': UserPreferencesManager.CHAT_STYLE_BUBBLE,
            }),
            splitMarkdownContent: (content) async {
              parsed.add(content);
              await Future<void>.delayed(const Duration(milliseconds: 80));
              return _splitMarkdownContent(content);
            },
          ),
        );
        await tester.pump(const Duration(milliseconds: 160));
        await tester.pump(const Duration(milliseconds: 160));
        await tester.pumpAndSettle();
        final viewport = tester.getRect(find.byType(CustomScrollView));
        // Select a completed bubble beyond Flutter's default 250px cache.
        final candidates = find
            .byType(BubbleAiMessageComposable, skipOffstage: false)
            .evaluate()
            .where((element) {
              final rect = tester.getRect(
                find.byWidget(element.widget, skipOffstage: false),
              );
              return tailOrigin
                  ? rect.bottom < viewport.top - 300 &&
                        rect.bottom > viewport.top - viewport.height
                  : rect.top > viewport.bottom + 300 &&
                        rect.top < viewport.bottom + viewport.height;
            })
            .toList();
        expect(candidates, isNotEmpty);
        final bubble = candidates.first.widget as BubbleAiMessageComposable;
        final content = bubble.message.parts.single.content;
        final surface = find.descendant(
          of: find.byWidget(bubble, skipOffstage: false),
          matching: find.byType(StreamMarkdownRenderer, skipOffstage: false),
          skipOffstage: false,
        );
        expect(parsed.where((text) => text == content), hasLength(1));
        final rect = tester.getRect(find.byWidget(bubble, skipOffstage: false));
        final distance = tailOrigin
            ? rect.bottom - viewport.top - 100
            : rect.top - viewport.bottom + 100;
        autoScroll.value = false;
        scroll.jumpTo(scroll.offset + distance);
        // Inspect the first scroll frame, before either delayed operation could finish.
        await tester.pump();
        expect(
          tester.getRect(find.byWidget(bubble)).overlaps(viewport),
          isTrue,
        );
        expect(
          tester.widget<StreamMarkdownRenderer>(surface).state!.renderNodes,
          isNotEmpty,
        );
        expect(parsed.where((text) => text == content), hasLength(1));
        expect(parsed.length, lessThan(40));
        expect(tester.takeException(), isNull);
        await tester.pumpWidget(const SizedBox());
        await tester.pump(const Duration(milliseconds: 200));
      },
    );
  }

  testWidgets(
    'mounts the viewport without preparing its complete history window',
    (tester) async {
      final scroll = ScrollController();
      final autoScroll = ValueNotifier(true);
      final bridge = _ScriptedGeneratedChatBridge()
        ..deferMessageProjections = chatMessageProjectionEnabled;
      final ready = {
        for (final id in ['first', 'second', 'third']) id: Completer<void>(),
      };
      final requested = <String>[];
      addTearDown(scroll.dispose);
      addTearDown(autoScroll.dispose);
      addTearDown(bridge.dispose);
      Widget render(String chatId) => _chatArea(
        currentChatId: chatId,
        bridge: bridge,
        messages: [
          for (var index = 1; index <= 80; index++)
            _heightTestMessageWithContent(index, '$chatId row $index'),
        ],
        splitMarkdownContent: (content) async {
          requested.add(content);
          await ready[chatId]!.future;
          return _splitMarkdownContent(content);
        },
        isLoading: false,
        scrollController: scroll,
        autoScrollToBottom: autoScroll,
      );
      await tester.pumpWidget(render('first'));
      expect(find.byType(CustomScrollView), findsOneWidget);
      // Projection is optional. In both modes keep the actual Markdown
      // requests pending while switching between equal-timestamp histories.
      if (chatMessageProjectionEnabled) {
        expect(bridge.delayedProjections, isNotEmpty);
        expect(
          (bridge.delayedProjections.first.message as List).length,
          lessThan(40),
        );
      } else {
        expect(requested, contains('first row 80'));
      }
      await tester.pumpWidget(render('second'));
      final oldRequests = bridge.delayedProjections.length;
      await tester.pumpWidget(render('third'));
      bridge.deferMessageProjections = false;
      for (var index = 0; index < oldRequests; index++) {
        bridge.completeMessageProjection(index);
      }
      ready['first']!.complete();
      ready['second']!.complete();
      await tester.pumpAndSettle();
      expect(find.byType(CustomScrollView), findsOneWidget);
      expect(find.text('first row 80'), findsNothing);
      expect(find.text('second row 80'), findsNothing);
      expect(find.text('third row 80'), findsNothing);
      for (var i = oldRequests; i < bridge.delayedProjections.length; i++) {
        bridge.completeMessageProjection(i);
      }
      ready['third']!.complete();
      await tester.pumpAndSettle();
      expect(find.text('third row 80'), findsOneWidget);
      expect(requested, contains('third row 80'));
      for (final id in ready.keys) {
        expect(requested, isNot(contains('$id row 1')));
      }
      final projected = bridge.delayedProjections.expand(
        (request) => request.message as List,
      );
      expect(
        projected.any((message) => (message as Map)['timestamp'] == 80001),
        isFalse,
      );
      expect(tester.takeException(), isNull);
      await tester.pumpWidget(const SizedBox());
    },
  );

  const imageSource =
      '图在这里：\n\n![](operit_art.jpg)\n\n绝对路径：\n\n'
      '![](/operitapp/outputs/2026-11-05_12-34-10-303/operit_art.jpg)\n\n'
      '![图片说明](./operit_art.png)\n\n后续正文';
  MessagePart imagePart([String? base]) => MessagePart(
    partId: 'images',
    sequence: 0,
    kind: MessagePartKind.markdown,
    content: imageSource,
    toolCallId: null,
    toolName: null,
    attributes: {
      'file_base_path': ?base,
      if (base != null) 'file_node_id': 'origin',
    },
  );
  Future<void> settleImages(WidgetTester tester, {int decoded = 3}) async {
    await tester.pumpAndSettle();
    for (final element
        in find
            .descendant(
              of: find.byType(MarkdownRemoteImage),
              matching: find.byType(Image),
            )
            .evaluate()) {
      await tester.runAsync(
        () => precacheImage((element.widget as Image).image, element),
      );
    }
    await tester.pumpAndSettle();
    final pixels = tester.widgetList<RawImage>(
      find.descendant(
        of: find.byType(MarkdownRemoteImage),
        matching: find.byType(RawImage),
      ),
    );
    expect(pixels.where((image) => image.image != null), hasLength(decoded));
  }

  void expectImageReads(
    _ScriptedGeneratedChatBridge bridge,
    String directory, {
    String? sourceNode,
  }) {
    expect(bridge.imageReads.toSet(), {
      for (final path in [
        'operit_art.jpg',
        '/operitapp/outputs/2026-11-05_12-34-10-303/operit_art.jpg',
        'operit_art.png',
      ])
        (path: path, directory: directory, sourceNode: sourceNode),
    });
    expect(bridge.remoteImageUrls, isEmpty);
  }

  for (final live in [false, true]) {
    testWidgets('chat image context resolves unannotated parts, live=$live', (
      tester,
    ) async {
      final scroll = ScrollController();
      final autoScroll = ValueNotifier(false);
      final bridge = _ScriptedGeneratedChatBridge();
      final stream = StreamController<MarkdownStreamEvent>.broadcast();
      addTearDown(scroll.dispose);
      addTearDown(autoScroll.dispose);
      addTearDown(bridge.dispose);
      const base = '/operitapp/outputs/2026-11-05_12-34-10-303';
      await tester.pumpWidget(
        _chatArea(
          bridge: bridge,
          fileDirectory: base,
          message: _aiMessage(
            parts: [imagePart()],
            stream: live ? stream.stream : null,
          ),
          isLoading: false,
          scrollController: scroll,
          autoScrollToBottom: autoScroll,
          splitMarkdownContent: splitSemanticMarkdownFixture,
        ),
      );
      if (live) {
        _emitMarkdownPart(
          stream.add,
          imagePart(),
          semanticMarkdownEvents(imageSource),
        );
        await _pumpRenderBoundary(tester);
      }
      await stream.close();
      await settleImages(tester);
      expect(find.byIcon(Icons.broken_image_outlined), findsNothing);
      expect(find.byType(MarkdownRemoteImage), findsNWidgets(3));
      expectImageReads(bridge, base);
      expect(tester.takeException(), isNull);
      await tester.pumpWidget(const SizedBox());
    });
  }
  testWidgets('chat image context updates for a retained live stream', (
    tester,
  ) async {
    final scroll = ScrollController();
    final autoScroll = ValueNotifier(false);
    final bridge = _ScriptedGeneratedChatBridge();
    final stream = StreamController<MarkdownStreamEvent>.broadcast();
    final contentStream = stream.stream;
    addTearDown(scroll.dispose);
    addTearDown(autoScroll.dispose);
    addTearDown(bridge.dispose);
    Future<void> render(String directory, [String? savedBase]) =>
        tester.pumpWidget(
          _chatArea(
            bridge: bridge,
            fileDirectory: directory,
            message: _aiMessage(
              parts: [imagePart(savedBase)],
              stream: contentStream,
            ),
            isLoading: false,
            scrollController: scroll,
            autoScrollToBottom: autoScroll,
            splitMarkdownContent: splitSemanticMarkdownFixture,
          ),
        );
    await render('/operitapp/outputs/current');
    _emitMarkdownPart(
      stream.add,
      imagePart(),
      semanticMarkdownEvents(imageSource),
    );
    await _pumpRenderBoundary(tester);
    await settleImages(tester);
    expectImageReads(bridge, '/operitapp/outputs/current');
    bridge.imageReads.clear();
    final state = tester.state(find.byType(StreamMarkdownRenderer).first);
    await render('/operitapp/outputs/current', '/operitapp/outputs/saved');
    await settleImages(tester);
    expectImageReads(bridge, '/operitapp/outputs/saved', sourceNode: 'origin');
    expect(
      tester.state(find.byType(StreamMarkdownRenderer).first),
      same(state),
    );
    final count = bridge.imageReads.length;
    await render('/operitapp/workspaces/another', '/operitapp/outputs/saved');
    await settleImages(tester);
    expect(bridge.imageReads, hasLength(count));
    expect(find.byIcon(Icons.broken_image_outlined), findsNothing);
    expect(tester.takeException(), isNull);
    await stream.close();
    await tester.pumpWidget(const SizedBox());
  });
  testWidgets(
    'chat image context refreshes when its fallback directory arrives',
    (tester) async {
      final scroll = ScrollController();
      final autoScroll = ValueNotifier(false);
      final bridge = _ScriptedGeneratedChatBridge();
      addTearDown(scroll.dispose);
      addTearDown(autoScroll.dispose);
      addTearDown(bridge.dispose);
      Future<void> render(String? directory) => tester.pumpWidget(
        _chatArea(
          bridge: bridge,
          fileDirectory: directory,
          message: _aiMessage(parts: [imagePart()]),
          isLoading: false,
          scrollController: scroll,
          autoScrollToBottom: autoScroll,
          splitMarkdownContent: splitSemanticMarkdownFixture,
        ),
      );
      await render(null);
      await settleImages(tester, decoded: 1);
      expect(find.byIcon(Icons.broken_image_outlined), findsNWidgets(2));
      expect(bridge.remoteImageUrls.toSet(), {
        'operit_art.jpg',
        './operit_art.png',
      });
      expect(bridge.imageReads.single.directory, isNull);
      bridge.remoteImageUrls.clear();
      bridge.imageReads.clear();
      await render('/operitapp/outputs/resolved');
      await settleImages(tester);
      expectImageReads(bridge, '/operitapp/outputs/resolved');
      expect(find.byIcon(Icons.broken_image_outlined), findsNothing);
      expect(tester.takeException(), isNull);
      await tester.pumpWidget(const SizedBox());
    },
  );

  testWidgets('refreshes cached message actions when chat busy state changes', (
    tester,
  ) async {
    final scrollController = ScrollController();
    final autoScrollToBottom = ValueNotifier<bool>(false);
    addTearDown(scrollController.dispose);
    addTearDown(autoScrollToBottom.dispose);
    final message = _heightTestMessage(0);
    for (final busy in [false, true, false]) {
      await tester.pumpWidget(
        _chatArea(
          message: message,
          isLoading: busy,
          scrollController: scrollController,
          autoScrollToBottom: autoScrollToBottom,
        ),
      );
      await tester.pump();
      expect(
        tester
            .widget<MessageContextMenu>(find.byType(MessageContextMenu))
            .isChatBusy,
        busy,
      );
    }
    expect(tester.takeException(), isNull);
    await tester.pumpWidget(const SizedBox());
  });

  testWidgets(
    'replacing the chat viewport keeps one origin on the owner controller',
    (tester) async {
      final scrollController = _PositionPeakController();
      final autoScrollToBottom = ValueNotifier<bool>(true);
      addTearDown(scrollController.dispose);
      addTearDown(autoScrollToBottom.dispose);
      final messages = List.generate(4, (index) => _heightTestMessage(index));
      await tester.pumpWidget(
        _chatArea(
          messages: messages,
          isLoading: false,
          scrollController: scrollController,
          autoScrollToBottom: autoScrollToBottom,
        ),
      );
      await tester.pump();

      await tester.pumpWidget(
        _chatArea(
          currentChatId: 'chat-next',
          messages: messages,
          isLoading: false,
          scrollController: scrollController,
          autoScrollToBottom: autoScrollToBottom,
        ),
      );
      await tester.pump();

      expect(tester.takeException(), isNull);
      expect(scrollController.peak, 1);
      expect(scrollController.positions, hasLength(1));
      expect(scrollController.offset, isA<double>());
      await tester.pumpWidget(const SizedBox());
    },
  );

  testWidgets(
    'keeps measured scroll extent stable during a manual upward drag',
    (tester) async {
      final scrollController = ScrollController();
      final autoScrollToBottom = ValueNotifier<bool>(false);
      addTearDown(scrollController.dispose);
      addTearDown(autoScrollToBottom.dispose);
      final messages = List.generate(
        18,
        (index) => _heightTestMessage(index, lines: index % 4 == 0 ? 20 : 1),
      );
      await tester.pumpWidget(
        _chatArea(
          messages: messages,
          isLoading: false,
          scrollController: scrollController,
          autoScrollToBottom: autoScrollToBottom,
        ),
      );
      await tester.pumpAndSettle();
      for (var step = 0; step < 100; step++) {
        final position = scrollController.position;
        if (position.extentAfter < 1) {
          break;
        }
        scrollController.jumpTo(
          (position.pixels + 120).clamp(0, position.maxScrollExtent),
        );
        await tester.pumpAndSettle();
      }
      expect(scrollController.position.extentAfter, lessThan(1));
      final measuredBottom = scrollController.position.maxScrollExtent;
      final gesture = await tester.startGesture(
        tester.getCenter(find.byType(CustomScrollView)),
      );
      for (var step = 0; step < 18; step++) {
        await gesture.moveBy(const Offset(0, 60));
        await tester.pump();
        expect(
          scrollController.position.maxScrollExtent,
          closeTo(measuredBottom, 1),
          reason: 'Measured rows must not be replaced by a visible-row average',
        );
      }
      await gesture.up();
      await tester.pump(const Duration(milliseconds: 1600));
      expect(autoScrollToBottom.value, isFalse);
      await tester.pumpWidget(const SizedBox());
    },
  );

  testWidgets(
    'keeps the manual viewport fixed while an earlier row changes height',
    (tester) async {
      final scrollController = ScrollController();
      final autoScrollToBottom = ValueNotifier<bool>(false);
      final changedContent = Completer<List<MarkdownStreamEvent>>();
      addTearDown(scrollController.dispose);
      addTearDown(autoScrollToBottom.dispose);
      final messages = List.generate(
        12,
        (index) => _heightTestMessage(100 + index, lines: 5),
      );

      /// Hosts the same transcript while delaying the edited first row's parsing.
      Widget transcript(List<ChatUiMessage> rows) => _chatArea(
        messages: rows,
        isLoading: false,
        scrollController: scrollController,
        autoScrollToBottom: autoScrollToBottom,
        splitMarkdownContent: (content) => content == 'height-test-edited'
            ? changedContent.future
            : _splitMarkdownContent(content),
      );

      await tester.pumpWidget(transcript(messages));
      await tester.pumpAndSettle();
      final target = find.byWidgetPredicate(
        (widget) =>
            widget is CursorStyleChatMessage &&
            widget.message.timestamp == messages[1].timestamp,
      );
      final viewportTop = tester.getTopLeft(find.byType(CustomScrollView)).dy;
      scrollController.jumpTo(tester.getTopLeft(target).dy - viewportTop - 40);
      await tester.pumpAndSettle();
      final targetTop = tester.getTopLeft(target).dy;
      final previousOffset = scrollController.offset;
      final gesture = await tester.startGesture(
        tester.getCenter(find.byType(CustomScrollView)),
      );
      final edited = _heightTestMessageWithContent(100, 'height-test-edited');
      await tester.pumpWidget(transcript([edited, ...messages.skip(1)]));
      await tester.pump();
      expect(tester.getTopLeft(target).dy, closeTo(targetTop, 1));
      expect(scrollController.offset, closeTo(previousOffset, 1));
      changedContent.complete([
        _markdownBlockStart(),
        _markdownBlockChunk(List.filled(24, 'Expanded earlier row').join('\n')),
        _markdownCompleted(),
      ]);
      await tester.pump();
      await tester.pump();
      expect(tester.getTopLeft(target).dy, closeTo(targetTop, 1));
      expect(scrollController.offset, greaterThan(previousOffset));
      await gesture.moveBy(const Offset(0, 60));
      await tester.pump();
      final dragOffset = scrollController.offset;
      await gesture.moveBy(const Offset(0, 60));
      await tester.pump();
      expect(scrollController.offset, closeTo(dragOffset - 60, 1));
      await gesture.up();
      await tester.pump(const Duration(milliseconds: 1600));
      expect(autoScrollToBottom.value, isFalse);
      expect(tester.takeException(), isNull);
      await tester.pumpWidget(const SizedBox());
    },
  );

  testWidgets('retains row distance across display-window changes', (
    tester,
  ) async {
    final scrollController = ScrollController();
    final autoScrollToBottom = ValueNotifier<bool>(false);
    final pending = Completer<List<MarkdownStreamEvent>>();
    addTearDown(scrollController.dispose);
    addTearDown(autoScrollToBottom.dispose);

    /// Renders one window without changing the chat's stable identity.
    Widget window(ChatUiMessage message) => _chatArea(
      message: message,
      isLoading: false,
      scrollController: scrollController,
      autoScrollToBottom: autoScrollToBottom,
      splitMarkdownContent: (content) => content == 'window-height-delayed'
          ? pending.future
          : _splitMarkdownContent(content),
    );

    await tester.pumpWidget(window(_heightTestMessage(200, lines: 15)));
    await tester.pumpAndSettle();
    final originalExtent = tester
        .widget<ChatMessageExtentBox>(find.byType(ChatMessageExtentBox))
        .extent;
    final originalHeight = tester
        .getSize(find.byType(ChatMessageExtentBox))
        .height;
    await tester.pumpWidget(window(_heightTestMessage(201)));
    await tester.pumpAndSettle();
    await tester.pumpWidget(
      window(_heightTestMessageWithContent(200, 'window-height-delayed')),
    );
    expect(
      tester
          .widget<ChatMessageExtentBox>(find.byType(ChatMessageExtentBox))
          .extent,
      same(originalExtent),
    );
    expect(
      tester.getSize(find.byType(ChatMessageExtentBox)).height,
      originalHeight,
    );
    pending.complete([
      _markdownBlockStart(),
      _markdownBlockChunk('Shortened window message'),
      _markdownCompleted(),
    ]);
    await tester.pumpAndSettle();
    expect(
      tester.getSize(find.byType(ChatMessageExtentBox)).height,
      lessThan(originalHeight),
    );
    await tester.pumpWidget(const SizedBox());
  });

  testWidgets('keeps following disabled when scrolling away from the bottom', (
    tester,
  ) async {
    final scrollController = ScrollController();
    final autoScrollToBottom = ValueNotifier<bool>(true);
    addTearDown(scrollController.dispose);
    addTearDown(autoScrollToBottom.dispose);
    await tester.pumpWidget(
      _chatArea(
        message: _aiMessage(parts: const []),
        isLoading: false,
        bottomContentInset: 1600,
        scrollController: scrollController,
        autoScrollToBottom: autoScrollToBottom,
        onAutoScrollToBottomChanged: (value) =>
            autoScrollToBottom.value = value,
      ),
    );
    await tester.pumpAndSettle();
    final scrollableContext = tester.element(find.byType(Scrollable).first);
    final metrics = scrollController.position.copyWith(
      pixels: scrollController.position.maxScrollExtent - 1,
    );
    UserScrollNotification(
      metrics: metrics,
      context: scrollableContext,
      direction: ScrollDirection.forward,
    ).dispatch(scrollableContext);
    ScrollUpdateNotification(
      metrics: metrics,
      context: scrollableContext,
      scrollDelta: -1,
    ).dispatch(scrollableContext);
    expect(autoScrollToBottom.value, isFalse);
    UserScrollNotification(
      metrics: metrics,
      context: scrollableContext,
      direction: ScrollDirection.idle,
    ).dispatch(scrollableContext);
    expect(autoScrollToBottom.value, isFalse);
    await tester.pumpWidget(const SizedBox());
  });

  testWidgets(
    'does not allow the chat transcript to overscroll at the bottom',
    (tester) async {
      final scrollController = ScrollController();
      final autoScrollToBottom = ValueNotifier<bool>(false);
      addTearDown(scrollController.dispose);
      addTearDown(autoScrollToBottom.dispose);
      await tester.pumpWidget(
        _chatArea(
          message: _aiMessage(parts: const []),
          isLoading: false,
          bottomContentInset: 1600,
          scrollController: scrollController,
          autoScrollToBottom: autoScrollToBottom,
        ),
      );
      await tester.pumpAndSettle();

      expect(scrollController.position.physics, isA<ClampingScrollPhysics>());
      final bottomOffset = scrollController.position.maxScrollExtent;
      scrollController.jumpTo(bottomOffset);
      await tester.drag(find.byType(CustomScrollView), const Offset(0, -200));

      expect(scrollController.offset, bottomOffset);
      await tester.pumpWidget(const SizedBox());
    },
  );

  testWidgets('ignores nested scroll updates at their own bottom', (
    tester,
  ) async {
    final scrollController = ScrollController();
    final autoScrollToBottom = ValueNotifier<bool>(false);
    addTearDown(scrollController.dispose);
    addTearDown(autoScrollToBottom.dispose);
    await tester.pumpWidget(
      _chatArea(
        message: _aiMessage(parts: const []),
        isLoading: false,
        bottomContentInset: 1600,
        scrollController: scrollController,
        autoScrollToBottom: autoScrollToBottom,
        onAutoScrollToBottomChanged: (value) =>
            autoScrollToBottom.value = value,
      ),
    );
    await tester.pumpAndSettle();
    final scrollableContext = tester.element(find.byType(Scrollable).first);
    ScrollUpdateNotification(
      metrics: FixedScrollMetrics(
        minScrollExtent: 0,
        maxScrollExtent: 100,
        pixels: 100,
        viewportDimension: 100,
        axisDirection: AxisDirection.down,
        devicePixelRatio: 1,
      ),
      context: scrollableContext,
      depth: 1,
      scrollDelta: 10,
    ).dispatch(scrollableContext);
    expect(autoScrollToBottom.value, isFalse);
    await tester.pumpWidget(const SizedBox());
  });

  testWidgets('does not enable following after a programmatic scroll', (
    tester,
  ) async {
    final scrollController = ScrollController();
    final autoScrollToBottom = ValueNotifier<bool>(false);
    addTearDown(scrollController.dispose);
    addTearDown(autoScrollToBottom.dispose);
    await tester.pumpWidget(
      _chatArea(
        message: _aiMessage(parts: const []),
        isLoading: false,
        bottomContentInset: 1600,
        scrollController: scrollController,
        autoScrollToBottom: autoScrollToBottom,
        onAutoScrollToBottomChanged: (value) =>
            autoScrollToBottom.value = value,
      ),
    );
    await tester.pumpAndSettle();
    scrollController.jumpTo(scrollController.position.maxScrollExtent);
    await tester.pumpAndSettle();
    expect(autoScrollToBottom.value, isFalse);
    await tester.pumpWidget(const SizedBox());
  });

  for (final window in [
    (hasNewer: false, loading: false, follows: true),
    (hasNewer: true, loading: false, follows: false),
    (hasNewer: false, loading: true, follows: false),
  ]) {
    testWidgets('follows user scrolling to the bottom only for $window', (
      tester,
    ) async {
      final scrollController = ScrollController();
      final autoScrollToBottom = ValueNotifier<bool>(false);
      addTearDown(scrollController.dispose);
      addTearDown(autoScrollToBottom.dispose);
      await tester.pumpWidget(
        _chatArea(
          message: _aiMessage(parts: const []),
          isLoading: false,
          hasNewerDisplayHistory: window.hasNewer,
          isLoadingDisplayWindow: window.loading,
          bottomContentInset: 1600,
          scrollController: scrollController,
          autoScrollToBottom: autoScrollToBottom,
          onAutoScrollToBottomChanged: (value) =>
              autoScrollToBottom.value = value,
        ),
      );
      await tester.pumpAndSettle();
      scrollController.jumpTo(scrollController.position.maxScrollExtent - 60);
      await tester.pump();
      await tester.drag(find.byType(CustomScrollView), const Offset(0, -200));
      await tester.pumpAndSettle();
      expect(autoScrollToBottom.value, window.follows);
      await tester.pumpWidget(const SizedBox());
    });
  }

  testWidgets('floating MOSS header clears the transcript start and locator', (
    tester,
  ) async {
    final scroll = ScrollController();
    final follow = ValueNotifier(false);
    addTearDown(scroll.dispose);
    addTearDown(follow.dispose);
    await tester.pumpWidget(
      _chatArea(
        currentChatId: mossConversationId,
        bodyBuilder: (child) =>
            MossReplica(nodeId: 'phone', headerHeight: 64, child: child),
        messages: List.generate(
          60,
          (index) => _aiMessage(parts: const [], timestamp: 30000 + index),
        ),
        isLoading: false,
        bottomContentInset: 1600,
        scrollController: scroll,
        autoScrollToBottom: follow,
      ),
    );
    await tester.pumpAndSettle();
    final top = tester.getTopLeft(find.byType(CustomScrollView)).dy;
    expect(
      tester.getTopLeft(find.byKey(const ValueKey(30000))).dy,
      greaterThanOrEqualTo(top + 64),
    );
    tester
        .widget<ChatScrollNavigator>(find.byType(ChatScrollNavigator))
        .onJumpToMessage(40);
    await tester.pumpAndSettle();
    expect(
      tester.getTopLeft(find.byKey(const ValueKey(30040))).dy,
      closeTo(top + 64, 1),
    );
    expect(tester.takeException(), isNull);
    await tester.pumpWidget(const SizedBox());
  });

  testWidgets('cancels locator correction when the user takes over scrolling', (
    tester,
  ) async {
    final scrollController = ScrollController();
    final autoScrollToBottom = ValueNotifier<bool>(false);
    addTearDown(scrollController.dispose);
    addTearDown(autoScrollToBottom.dispose);
    await tester.pumpWidget(
      _chatArea(
        messages: [
          _aiMessage(parts: const [], timestamp: 10001),
          _aiMessage(parts: const [], timestamp: 10002),
        ],
        isLoading: false,
        bottomContentInset: 1600,
        scrollController: scrollController,
        autoScrollToBottom: autoScrollToBottom,
        onAutoScrollToBottomChanged: (value) =>
            autoScrollToBottom.value = value,
      ),
    );
    await tester.pumpAndSettle();
    tester
        .widget<ChatScrollNavigator>(find.byType(ChatScrollNavigator))
        .onJumpToMessage(0);
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 270));
    await tester.pump();
    await tester.drag(find.byType(CustomScrollView), const Offset(0, -200));
    await tester.pumpAndSettle();
    expect(scrollController.offset, greaterThan(100));
    await tester.pumpWidget(const SizedBox());
  });

  for (final entry in ['switch', 'bottom button', 'latest locator']) {
    for (final messageCount in [1, 2]) {
      testWidgets('$entry keeps $messageCount short rows at the natural top', (
        tester,
      ) async {
        final scroll = ScrollController();
        final autoScroll = ValueNotifier(entry == 'switch');
        addTearDown(scroll.dispose);
        addTearDown(autoScroll.dispose);
        var messages = List.generate(
          messageCount,
          (index) => _heightTestMessage(index),
        );

        /// Renders the same short history with a fresh or navigated origin.
        Widget transcript(String chatId) => _chatArea(
          currentChatId: chatId,
          messages: messages,
          isLoading: false,
          scrollController: scroll,
          autoScrollToBottom: autoScroll,
          onAutoScrollToBottomChanged: (value) => autoScroll.value = value,
        );

        await tester.pumpWidget(transcript('previous'));
        await tester.pumpAndSettle();
        if (entry == 'switch') {
          await tester.pumpWidget(transcript('switched'));
        } else if (entry == 'bottom button') {
          await _settleNavigationViewport(tester);
          await _tapScrollToBottom(tester);
        } else {
          tester
              .widget<ChatScrollNavigator>(find.byType(ChatScrollNavigator))
              .onJumpToMessage(messages.length - 1);
        }
        await tester.pumpAndSettle();
        final firstRow = find.byWidgetPredicate(
          (widget) =>
              widget is CursorStyleChatMessage &&
              widget.message.timestamp == messages.first.timestamp,
        );
        expect(
          tester.getTopLeft(firstRow).dy -
              tester.getTopLeft(find.byType(CustomScrollView)).dy,
          closeTo(16, 0.01),
        );
        expect(
          scroll.position.minScrollExtent,
          scroll.position.maxScrollExtent,
        );
        await tester.drag(find.byType(CustomScrollView), const Offset(0, 200));
        await tester.pumpAndSettle();
        expect(
          tester.getTopLeft(firstRow).dy -
              tester.getTopLeft(find.byType(CustomScrollView)).dy,
          closeTo(16, 0.01),
        );

        // A short prefix and an overflowing tail have a positive top offset.
        autoScroll.value = true;
        messages = [
          ...messages.take(messageCount - 1),
          _heightTestMessage(messageCount - 1, lines: 40),
        ];
        await tester.pumpWidget(
          transcript(entry == 'switch' ? 'switched' : 'previous'),
        );
        await tester.pumpAndSettle();
        final tail = find.byWidgetPredicate(
          (widget) =>
              widget is CursorStyleChatMessage &&
              widget.message.timestamp == messages.last.timestamp,
        );
        final tailRow = find.ancestor(
          of: tail,
          matching: find.byType(ChatMessageExtentBox),
        );
        expect(
          tester.getBottomLeft(find.byType(CustomScrollView)).dy -
              tester.getBottomLeft(tailRow).dy,
          closeTo(16, 0.01),
        );
        autoScroll.value = false;
        scroll.jumpTo(scroll.position.minScrollExtent);
        await tester.pumpAndSettle();
        expect(
          tester.getTopLeft(firstRow).dy -
              tester.getTopLeft(find.byType(CustomScrollView)).dy,
          closeTo(16, 0.01),
        );
        expect(tester.takeException(), isNull);
        await tester.pumpWidget(const SizedBox());
      });
    }

    for (final lines in [1, 8, 40]) {
      testWidgets('$entry keeps the bottom gap fixed with $lines tail lines', (
        tester,
      ) async {
        final scroll = ScrollController();
        final autoScroll = ValueNotifier(entry == 'switch');
        addTearDown(scroll.dispose);
        addTearDown(autoScroll.dispose);
        var messages = List.generate(
          80,
          (index) => _heightTestMessage(index, lines: index == 79 ? lines : 1),
        );

        /// Reuses the transcript owner while its chat and bottom inset change.
        Widget transcript(String chatId, {double inset = 0}) => _chatArea(
          currentChatId: chatId,
          messages: messages,
          isLoading: false,
          bottomContentInset: inset,
          scrollController: scroll,
          autoScrollToBottom: autoScroll,
          onAutoScrollToBottomChanged: (value) => autoScroll.value = value,
        );

        /// Measures the actual last row instead of trusting scroll metrics.
        void expectBottomGap(double inset) {
          final tail = find.byWidgetPredicate(
            (widget) =>
                widget is CursorStyleChatMessage &&
                widget.message.timestamp == messages.last.timestamp,
          );
          final row = find.ancestor(
            of: tail,
            matching: find.byType(ChatMessageExtentBox),
          );
          final viewportBottom = tester
              .getBottomLeft(find.byType(CustomScrollView))
              .dy;
          expect(
            viewportBottom - tester.getBottomLeft(row).dy,
            closeTo(16 + inset, 0.01),
          );
          expect(scroll.position.extentAfter, lessThanOrEqualTo(1));
        }

        await tester.pumpWidget(transcript('previous'));
        await tester.pumpAndSettle();
        if (entry == 'switch') {
          await tester.pumpWidget(transcript('switched'));
        } else if (entry == 'bottom button') {
          await _settleNavigationViewport(tester);
          await _tapScrollToBottom(tester);
        } else {
          tester
              .widget<ChatScrollNavigator>(find.byType(ChatScrollNavigator))
              .onJumpToMessage(messages.length - 1);
        }
        await tester.pumpAndSettle();
        expectBottomGap(0);

        // Returning by manual scrolling must reach the same physical endpoint.
        await tester.drag(find.byType(CustomScrollView), const Offset(0, 200));
        await tester.pumpAndSettle();
        scroll.jumpTo(scroll.position.maxScrollExtent);
        await tester.pumpAndSettle();
        expectBottomGap(0);

        autoScroll.value = true;
        final chatId = entry == 'switch' ? 'switched' : 'previous';
        await tester.pumpWidget(transcript(chatId, inset: 56));
        await tester.pumpAndSettle();
        expectBottomGap(56);

        // Appending a row must retain the origin's viewport alignment.
        messages = [...messages, _heightTestMessage(80)];
        await tester.pumpWidget(transcript(chatId, inset: 56));
        await tester.pumpAndSettle();
        expectBottomGap(56);
        expect(tester.takeException(), isNull);
        await tester.pumpWidget(const SizedBox());
      });
    }
  }

  for (final messageCount in [1, 80, 500]) {
    testWidgets(
      'paints the switched chat at its bottom with $messageCount rows',
      (tester) async {
        final scrollController = ScrollController();
        final autoScrollToBottom = ValueNotifier<bool>(true);
        final paints = <(double, double)>[];

        /// Observes the active viewport even while an old keyed viewport unmounts.
        Widget observePaint(Widget child) => CustomPaint(
          foregroundPainter: _ScrollPositionPaintProbe(() {
            final position = tester
                .state<ScrollableState>(find.byType(Scrollable).first)
                .position;
            paints.add((position.pixels, position.maxScrollExtent));
          }),
          child: child,
        );
        addTearDown(scrollController.dispose);
        addTearDown(autoScrollToBottom.dispose);
        await tester.pumpWidget(
          _chatArea(
            messages: List.generate(
              40,
              (index) => _aiMessage(parts: const [], timestamp: 41000 + index),
            ),
            isLoading: false,
            bottomContentInset: 1600,
            bodyBuilder: observePaint,
            scrollController: scrollController,
            autoScrollToBottom: autoScrollToBottom,
            onAutoScrollToBottomChanged: (value) =>
                autoScrollToBottom.value = value,
          ),
        );
        await tester.pumpAndSettle();
        // Switch from a locator's coordinate system, not just a fresh viewport.
        tester
            .widget<ChatScrollNavigator>(find.byType(ChatScrollNavigator))
            .onJumpToMessage(20);
        await tester.pumpAndSettle();
        expect(autoScrollToBottom.value, isFalse);
        autoScrollToBottom.value = true;
        paints.clear();
        final loaded = Completer<List<MarkdownStreamEvent>>();
        final messages = List.generate(
          messageCount,
          (index) => _aiMessage(
            timestamp: 42000 + index,
            completedAt: 1,
            parts: [
              MessagePart(
                partId: 'switch-$index',
                sequence: 0,
                kind: MessagePartKind.markdown,
                content: 'switch-$messageCount-$index',
                toolCallId: null,
                toolName: null,
                attributes: const {},
              ),
            ],
          ),
        );
        await tester.pumpWidget(
          _chatArea(
            currentChatId: 'switched-chat',
            messages: messages,
            isLoading: false,
            bottomContentInset: 80,
            scrollController: scrollController,
            autoScrollToBottom: autoScrollToBottom,
            splitMarkdownContent: (_) => loaded.future,
            bodyBuilder: observePaint,
          ),
        );
        expect(paints, isNotEmpty);
        await tester.pump();
        expect(paints, isNotEmpty);
        for (final (pixels, bottom) in paints) {
          expect(
            pixels,
            closeTo(bottom, 0.01),
            reason: 'The first painted frame',
          );
        }
        paints.clear();
        loaded.complete([
          _markdownBlockStart(),
          _markdownBlockChunk(
            List.filled(40, 'Delayed switched content').join('\n'),
          ),
          _markdownCompleted(),
        ]);
        for (var frame = 0; frame < 40; frame++) {
          await tester.pump(const Duration(milliseconds: 16));
        }
        expect(paints, isNotEmpty);
        for (final (pixels, bottom) in paints) {
          expect(
            pixels,
            closeTo(bottom, 0.01),
            reason: 'Async content must align before paint',
          );
        }
        expect(tester.takeException(), isNull);
        await tester.pumpWidget(const SizedBox());
        expect(scrollController.hasClients, isFalse);
      },
    );
  }

  testWidgets(
    'initially aligns a switched live chat without snapping later growth',
    (tester) async {
      final scrollController = ScrollController();
      final autoScrollToBottom = ValueNotifier<bool>(true);
      final streamController = StreamController<MarkdownStreamEvent>();
      final paints = <(double, double)>[];
      addTearDown(scrollController.dispose);
      addTearDown(autoScrollToBottom.dispose);
      addTearDown(streamController.close);

      /// Observes the active viewport before post-frame callbacks can move it.
      Widget observePaint(Widget child) => CustomPaint(
        foregroundPainter: _ScrollPositionPaintProbe(() {
          final position = tester
              .state<ScrollableState>(find.byType(Scrollable).first)
              .position;
          paints.add((position.pixels, position.maxScrollExtent));
        }),
        child: child,
      );
      await tester.pumpWidget(
        _chatArea(
          message: _aiMessage(parts: const [], timestamp: 43000),
          isLoading: false,
          bottomContentInset: 80,
          scrollController: scrollController,
          autoScrollToBottom: autoScrollToBottom,
          bodyBuilder: observePaint,
        ),
      );
      await tester.pumpAndSettle();
      paints.clear();
      await tester.pumpWidget(
        _chatArea(
          currentChatId: 'live-switched-chat',
          messages: [
            ...List.generate(
              80,
              (index) => _aiMessage(parts: const [], timestamp: 44000 + index),
            ),
            _aiMessage(
              parts: const [],
              timestamp: 44080,
              stream: streamController.stream,
            ),
          ],
          isLoading: false,
          bottomContentInset: 80,
          scrollController: scrollController,
          autoScrollToBottom: autoScrollToBottom,
          bodyBuilder: observePaint,
        ),
      );
      expect(paints, isNotEmpty);
      for (final (pixels, bottom) in paints) {
        expect(pixels, closeTo(bottom, 0.01));
      }
      await tester.pump();
      final placeholderOffset = scrollController.offset;
      paints.clear();

      /// Sends the semantic text and the Markdown events routed to the same part.
      void emitText(String text, {bool start = false}) {
        streamController.add(
          MarkdownStreamEvent(
            chatId: 'response',
            eventType: 'messageEvent',
            value: jsonEncode({
              'type': 'text_delta',
              'data': {'partId': 'chat', 'kind': 'markdown', 'text': text},
            }),
          ),
        );
        if (start) streamController.add(_markdownBlockStart());
        streamController.add(_markdownBlockChunk(text));
      }

      streamController.add(
        const MarkdownStreamEvent(
          chatId: 'response',
          eventType: 'messageSnapshotStart',
        ),
      );
      emitText(List.filled(40, 'Already generated').join('\n'), start: true);
      await tester.pump();
      streamController.add(
        const MarkdownStreamEvent(
          chatId: 'response',
          eventType: 'messageSnapshotEnd',
        ),
      );
      // The part and its buffered Markdown are mounted in separate frames.
      for (var frame = 0; frame < 4; frame++) {
        await tester.pump(const Duration(milliseconds: 16));
        expect(scrollController.position.extentAfter, 0);
      }
      for (final (pixels, bottom) in paints) {
        expect(pixels, closeTo(bottom, 0.01));
      }
      final initialOffset = scrollController.offset;
      expect(initialOffset, greaterThan(placeholderOffset));
      emitText(List.filled(80, 'Continued live output').join('\n'));
      await tester.pump();
      // Start measuring at the first render of the appended content.
      await tester.pump(markdownStreamRenderInterval);
      await tester.pump();
      expect(
        scrollController.position.maxScrollExtent,
        greaterThan(initialOffset),
      );
      // Growth must be visible before the follower catches up, then settle
      // promptly rather than driving frames for several seconds.
      final follower = _stateTickers(tester.state(find.byType(ChatArea))).single;
      expect(scrollController.position.extentAfter, greaterThan(1));
      await tester.pump(const Duration(milliseconds: 120));
      expect(follower.isTicking, isTrue);
      expect(scrollController.offset, greaterThan(initialOffset));
      expect(scrollController.position.extentAfter, greaterThan(1));
      await tester.pump(const Duration(milliseconds: 140));
      await tester.pump();
      expect(scrollController.position.extentAfter, lessThanOrEqualTo(1));
      // The transcript must release its own ticker by the first frame past
      // 240 ms, independently of any animations still painting its children.
      final pending = {
        for (final state in tester.allStates)
          if (state is TickerProvider)
            for (final ticker in _stateTickers(state))
              if (ticker.isTicking) ticker,
      };
      expect(follower.isActive, isFalse);
      expect(pending, isEmpty);
      final settledOffset = scrollController.offset;
      var moves = 0;
      scrollController.addListener(() => moves++);
      // Scroll metrics arrive after layout. Publishing the anchors post-frame
      // defers the enclosing LayoutBuilder's rebuild to the next frame.
      // Flush that frame without giving the follower any extra animation time.
      final settledTime = tester.binding.clock.now();
      await tester.pump();
      expect(tester.binding.clock.now(), settledTime);
      expect(follower.isActive, isFalse);
      tester.binding.debugAssertNoTransientCallbacks(
        'The follower and navigator must be idle after anchor layout',
      );
      expect(tester.binding.transientCallbackCount, 0);
      expect(tester.binding.hasScheduledFrame, isFalse);
      for (final delay in [16, 300, 600]) {
        await tester.pump(Duration(milliseconds: delay));
        expect(tester.binding.transientCallbackCount, 0);
        expect(tester.binding.hasScheduledFrame, isFalse);
      }
      expect(scrollController.offset, settledOffset);
      expect(moves, 0);
      expect(tester.takeException(), isNull);
      await tester.pumpWidget(const SizedBox());
    },
  );

  testWidgets(
    'transfers the layout position when its external controller changes',
    (tester) async {
      final oldController = ScrollController();
      final newController = ScrollController();
      final autoScrollToBottom = ValueNotifier<bool>(true);
      addTearDown(oldController.dispose);
      addTearDown(newController.dispose);
      addTearDown(autoScrollToBottom.dispose);
      final message = _aiMessage(parts: const [], timestamp: 45000);
      Widget transcript(ScrollController controller) => _chatArea(
        wrapInApp: false,
        message: message,
        isLoading: false,
        bottomContentInset: 1600,
        scrollController: controller,
        autoScrollToBottom: autoScrollToBottom,
      );
      final mounted = await _mountTranscript(tester, transcript(oldController));
      await tester.pumpAndSettle();
      final position = oldController.position;
      mounted.value = transcript(newController);
      await tester.pumpAndSettle();
      expect(oldController.hasClients, isFalse);
      expect(newController.position, same(position));
      autoScrollToBottom.value = false;
      newController.jumpTo(120);
      await tester.pumpAndSettle();
      expect(newController.offset, 120);
      await tester.pumpWidget(const SizedBox());
      expect(newController.hasClients, isFalse);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets('keeps the locator target fixed while older Markdown loads', (
    tester,
  ) async {
    final scrollController = ScrollController();
    final autoScrollToBottom = ValueNotifier<bool>(false);
    final pending = <String, Completer<List<MarkdownStreamEvent>>>{};
    addTearDown(scrollController.dispose);
    addTearDown(autoScrollToBottom.dispose);
    final messages = List.generate(
      24,
      (index) => _aiMessage(
        timestamp: 20000 + index,
        completedAt: 1,
        parts: [
          MessagePart(
            partId: 'delayed-$index',
            sequence: 0,
            kind: MessagePartKind.markdown,
            content: 'locator-delayed-$index',
            toolCallId: null,
            toolName: null,
            attributes: const {},
          ),
        ],
      ),
    );
    await tester.pumpWidget(
      _chatArea(
        messages: messages,
        isLoading: false,
        bottomContentInset: 1600,
        scrollController: scrollController,
        autoScrollToBottom: autoScrollToBottom,
        onAutoScrollToBottomChanged: (value) =>
            autoScrollToBottom.value = value,
        splitMarkdownContent: (content) => pending
            .putIfAbsent(content, () => Completer<List<MarkdownStreamEvent>>())
            .future,
      ),
    );
    await tester.pumpAndSettle();
    await _settleNavigationViewport(tester);
    final rail = tester.getRect(
      find.byKey(const ValueKey('chat-scroll-rail-hit-target')),
    );
    final geometry = ChatScrollRailGeometry(
      entryCount: messages.length,
      viewportHeight: rail.height,
    );
    expect(geometry.maxScrollOffset, 0);
    await tester.tapAt(
      Offset(rail.center.dx, rail.top + geometry.entryCenter(12)),
    );
    await tester.pumpAndSettle();
    final target = find.byWidgetPredicate(
      (widget) =>
          widget is CursorStyleChatMessage && widget.message.timestamp == 20012,
    );
    final targetTop = tester.getTopLeft(target).dy;
    final viewportTop = tester.getTopLeft(find.byType(CustomScrollView)).dy;
    expect(targetTop, closeTo(viewportTop, 1));
    expect(pending['locator-delayed-11'], isNotNull);
    var scrollUpdates = 0;
    scrollController.addListener(() => scrollUpdates++);
    for (final index in [11, 10, 9]) {
      // Resolve independent loads well beyond the old locator settle interval.
      await tester.pump(const Duration(seconds: 1));
      pending['locator-delayed-$index']!.complete([
        _markdownBlockStart(),
        _markdownBlockChunk(
          List.filled(60, 'Expanded older message').join('\n'),
        ),
        _markdownCompleted(),
      ]);
      for (var frame = 0; frame < 24; frame++) {
        await tester.pump(const Duration(milliseconds: 16));
        expect(tester.getTopLeft(target).dy, closeTo(targetTop, 1));
      }
    }
    expect(scrollUpdates, 0);
    expect(autoScrollToBottom.value, isFalse);
    expect(tester.takeException(), isNull);
    await tester.pumpWidget(const SizedBox());
  });

  testWidgets('locates an unbuilt message without walking intermediate rows', (
    tester,
  ) async {
    final scrollController = ScrollController();
    final autoScrollToBottom = ValueNotifier<bool>(false);
    addTearDown(scrollController.dispose);
    addTearDown(autoScrollToBottom.dispose);
    await tester.pumpWidget(
      _chatArea(
        messages: List.generate(
          500,
          (index) => _aiMessage(parts: const [], timestamp: 30000 + index),
        ),
        isLoading: false,
        bottomContentInset: 1600,
        scrollController: scrollController,
        autoScrollToBottom: autoScrollToBottom,
        onAutoScrollToBottomChanged: (value) =>
            autoScrollToBottom.value = value,
      ),
    );
    await tester.pumpAndSettle();
    final target = find.byWidgetPredicate(
      (widget) =>
          widget is CursorStyleChatMessage && widget.message.timestamp == 30400,
    );
    expect(target, findsNothing);
    tester
        .widget<ChatScrollNavigator>(find.byType(ChatScrollNavigator))
        .onJumpToMessage(400);
    await tester.pumpAndSettle();
    expect(target, findsOneWidget);
    expect(
      tester.getTopLeft(target).dy,
      closeTo(tester.getTopLeft(find.byType(CustomScrollView)).dy, 1),
    );
    expect(find.byType(CursorStyleChatMessage).evaluate().length, lessThan(50));
    await tester.drag(find.byType(CustomScrollView), const Offset(0, 180));
    await tester.pumpAndSettle();
    final userOffset = scrollController.offset;
    expect(userOffset, lessThan(0));
    await tester.pump(const Duration(seconds: 2));
    expect(scrollController.offset, userOffset);
    expect(tester.takeException(), isNull);
    await tester.pumpWidget(const SizedBox());
  });

  testWidgets(
    'rebuilds Markdown nodes when a routed stream starts a snapshot',
    (tester) async {
      final streamController = StreamController<MarkdownStreamEvent>();
      final rendererState = StreamMarkdownRendererState();
      addTearDown(() async {
        await streamController.close();
      });

      await tester.pumpWidget(
        MaterialApp(
          home: Scaffold(
            body: StreamMarkdownRenderer(
              content: '',
              isStreaming: true,
              textColor: Colors.black,
              backgroundColor: Colors.white,
              contentStream: streamController.stream,
              state: rendererState,
              splitMarkdownContent: _splitMarkdownContent,
            ),
          ),
        ),
      );

      streamController
        ..add(_markdownBlockStart())
        ..add(_markdownBlockChunk('old segment'));
      await tester.pump(const Duration(milliseconds: 250));

      streamController
        ..add(_markdownReset())
        ..add(_markdownBlockStart(blockId: 7))
        ..add(_markdownInlineStart(blockId: 7, inlineId: 1))
        ..add(
          _markdownInlineChunk(blockId: 7, inlineId: 1, value: 'new segment'),
        );
      await tester.pump(const Duration(milliseconds: 250));

      expect(tester.takeException(), isNull);
      expect(rendererState.nodes, hasLength(1));
      expect(rendererState.nodes.single.children, hasLength(1));
      expect(
        rendererState.nodes.single.children.single.content.toString(),
        'new segment',
      );
    },
  );

  testWidgets('does not add a standalone cursor after the AI stream attaches', (
    tester,
  ) async {
    final streamController = StreamController<MarkdownStreamEvent>();
    final scrollController = ScrollController();
    final autoScrollToBottom = ValueNotifier<bool>(true);
    addTearDown(() async {
      await streamController.close();
      scrollController.dispose();
      autoScrollToBottom.dispose();
    });

    await tester.pumpWidget(
      _chatArea(
        message: _aiMessage(
          parts: const <MessagePart>[],
          stream: streamController.stream,
        ),
        scrollController: scrollController,
        autoScrollToBottom: autoScrollToBottom,
      ),
    );

    _emitLiveText(streamController.add, 'hello');
    await _pumpRenderBoundary(tester);

    expect(find.byType(StreamingCursor), findsOneWidget);
    expect(
      find.descendant(of: _answerSurface, matching: find.byType(StreamingCursor)),
      findsOneWidget,
    );
    await tester.pumpWidget(const SizedBox());
  });

  testWidgets('keeps live AI row mounted when persisted parts update', (
    tester,
  ) async {
    final streamController = StreamController<MarkdownStreamEvent>();
    final contentStream = streamController.stream;
    final scrollController = ScrollController();
    final autoScrollToBottom = ValueNotifier<bool>(true);
    addTearDown(() async {
      await streamController.close();
      scrollController.dispose();
      autoScrollToBottom.dispose();
    });

    await tester.pumpWidget(
      _chatArea(
        message: _aiMessage(
          parts: const <MessagePart>[],
          stream: contentStream,
        ),
        scrollController: scrollController,
        autoScrollToBottom: autoScrollToBottom,
      ),
    );
    _emitLiveText(streamController.add, 'before snapshot');
    await _pumpRenderBoundary(tester);
    final previousMessageWidget = tester.widget<CursorStyleChatMessage>(
      find.byType(CursorStyleChatMessage),
    );

    await tester.pumpWidget(
      _chatArea(
        message: _aiMessage(
          parts: const <MessagePart>[
            MessagePart(
              partId: 'part-0',
              sequence: 0,
              kind: MessagePartKind.markdown,
              content: 'persisted partial',
              toolCallId: null,
              toolName: null,
              attributes: <String, String>{},
            ),
          ],
          stream: contentStream,
        ),
        scrollController: scrollController,
        autoScrollToBottom: autoScrollToBottom,
      ),
    );
    await tester.pump();
    final currentMessageWidget = tester.widget<CursorStyleChatMessage>(
      find.byType(CursorStyleChatMessage),
    );

    expect(tester.takeException(), isNull);
    expect(identical(currentMessageWidget, previousMessageWidget), isTrue);

    _emitLiveText(streamController.add, ' after snapshot', append: true);
    await _pumpRenderBoundary(tester);

    expect(find.textContaining('before snapshot after snapshot'), findsWidgets);
  });

  testWidgets('retains the list delegate and live stream during width changes', (
    tester,
  ) async {
    final size = ValueNotifier<Size>(const Size(744, 500));
    final scrollController = ScrollController();
    final autoScrollToBottom = ValueNotifier<bool>(false);
    var listens = 0;
    var cancels = 0;
    final stream = StreamController<MarkdownStreamEvent>.broadcast(
      onListen: () => listens++,
      onCancel: () => cancels++,
    );
    addTearDown(() async {
      await stream.close();
      size.dispose();
      scrollController.dispose();
      autoScrollToBottom.dispose();
    });
    await tester.pumpWidget(
      _chatArea(
        message: _aiMessage(parts: const [], stream: stream.stream),
        scrollController: scrollController,
        autoScrollToBottom: autoScrollToBottom,
        bodyBuilder: (child) => Align(
          alignment: Alignment.topLeft,
          child: ValueListenableBuilder<Size>(
            valueListenable: size,
            child: child,
            builder: (context, value, child) => SizedBox(
              width: value.width,
              height: value.height,
              child: child,
            ),
          ),
        ),
      ),
    );
    await tester.pump(const Duration(milliseconds: 250));
    _emitLiveText(stream.add, 'before sidebar');
    await _pumpRenderBoundary(tester);
    expect(find.textContaining('before sidebar'), findsWidgets);
    final list = tester.widget<CustomScrollView>(find.byType(CustomScrollView));
    final position = scrollController.position;
    final rendererState = tester.state(find.byType(StreamMarkdownRenderer));
    final baselineListens = listens;
    expect(baselineListens, greaterThan(0));
    for (var cycle = 0; cycle < 3; cycle++) {
      for (final width in <double>[
        700,
        640,
        600,
        580,
        520,
        580,
        600,
        640,
        744,
      ]) {
        size.value = Size(width, 500);
        await tester.pump(const Duration(milliseconds: 16));
        expect(
          tester.widget<CustomScrollView>(find.byType(CustomScrollView)),
          same(list),
        );
        expect(scrollController.position, same(position));
        expect(
          tester.state(find.byType(StreamMarkdownRenderer)),
          same(rendererState),
        );
        expect(listens, baselineListens);
        expect(cancels, 0);
      }
    }
    // Height changes must still update the navigator without replacing the list.
    size.value = const Size(744, 400);
    await tester.pump(const Duration(milliseconds: 200));
    await tester.pump(const Duration(milliseconds: 200));
    expect(
      tester.widget<CustomScrollView>(find.byType(CustomScrollView)),
      same(list),
    );
    expect(
      tester
          .widget<ChatScrollNavigator>(find.byType(ChatScrollNavigator))
          .viewportHeight,
      400,
    );
    _emitLiveText(stream.add, ' after sidebar', append: true);
    await _pumpRenderBoundary(tester);
    expect(find.textContaining('before sidebar after sidebar'), findsWidgets);
    expect(tester.takeException(), isNull);
    await tester.pumpWidget(const SizedBox.shrink());
  });

  testWidgets('interpolates the cursor position across a stream line break', (
    tester,
  ) async {
    final streamController = StreamController<MarkdownStreamEvent>();
    addTearDown(() async {
      await streamController.close();
    });

    await tester.pumpWidget(
      MaterialApp(
        home: Scaffold(
          body: SizedBox(
            width: 80,
            child: StreamMarkdownRenderer(
              content: '',
              isStreaming: true,
              textColor: Colors.black,
              backgroundColor: Colors.white,
              contentStream: streamController.stream,
              splitMarkdownContent: _splitMarkdownContent,
            ),
          ),
        ),
      ),
    );
    streamController
      ..add(_markdownBlockStart())
      ..add(_markdownBlockChunk('ab\ncd'));
    await tester.pump(const Duration(milliseconds: 200));

    final cursorFinder = find.byType(StreamingCursor);
    final initialPosition = tester.getTopLeft(cursorFinder);
    await tester.pump(const Duration(milliseconds: 100));
    final intermediatePosition = tester.getTopLeft(cursorFinder);
    await tester.pump(const Duration(milliseconds: 100));
    final finalPosition = tester.getTopLeft(cursorFinder);

    expect(intermediatePosition.dy, greaterThan(initialPosition.dy));
    expect(intermediatePosition.dy, lessThanOrEqualTo(finalPosition.dy));
  });

  testWidgets('builds only the visible portion of a long transcript', (
    tester,
  ) async {
    final scrollController = ScrollController();
    final autoScrollToBottom = ValueNotifier<bool>(true);
    final messages = List<ChatUiMessage>.generate(
      80,
      (index) => _aiMessage(
        parts: <MessagePart>[
          MessagePart(
            partId: 'part-$index',
            sequence: 0,
            kind: MessagePartKind.markdown,
            content: 'Response $index',
            toolCallId: null,
            toolName: null,
            attributes: const <String, String>{},
          ),
        ],
        timestamp: index + 1,
        completedAt: 1,
      ),
    );
    addTearDown(() {
      scrollController.dispose();
      autoScrollToBottom.dispose();
    });

    await tester.pumpWidget(
      _chatArea(
        messages: messages,
        isLoading: false,
        scrollController: scrollController,
        autoScrollToBottom: autoScrollToBottom,
      ),
    );
    await tester.pump();

    expect(
      find.byType(CursorStyleChatMessage).evaluate().length,
      lessThan(messages.length),
    );
  });

  for (final scenario in [
    (older: true, tailOrigin: false),
    (older: true, tailOrigin: true),
    (older: false, tailOrigin: false),
  ]) {
    final older = scenario.older;
    testWidgets(
      'scrolling automatically loads ${older ? 'older' : 'newer'} history without moving visible messages, tail origin=${scenario.tailOrigin}',
      (tester) async {
        final scroll = ScrollController();
        final autoScroll = ValueNotifier(scenario.tailOrigin);
        final loaded = Completer<void>();
        addTearDown(scroll.dispose);
        addTearDown(autoScroll.dispose);
        var requests = 0;
        var messages = [
          for (var index = 20; index < 60; index++)
            _heightTestMessage(index, lines: 8),
        ];

        /// Holds the body request open while the user keeps scrolling.
        Future<void> load() {
          requests++;
          return loaded.future;
        }

        /// Publishes the expanded body window through the normal widget update.
        Widget transcript({bool hasMore = true}) => _chatArea(
          wrapInApp: false,
          messages: messages,
          isLoading: false,
          hasOlderDisplayHistory: older && hasMore,
          hasNewerDisplayHistory: !older && hasMore,
          scrollController: scroll,
          autoScrollToBottom: autoScroll,
          onAutoScrollToBottomChanged: (value) => autoScroll.value = value,
          onLoadOlderDisplayWindow: load,
          onLoadNewerDisplayWindow: load,
        );

        final mounted = await _mountTranscript(tester, transcript());
        await tester.pumpAndSettle();
        expect(requests, 0);
        expect(find.textContaining('Load more history'), findsNothing);
        expect(find.textContaining('Load newer history'), findsNothing);
        expect(find.byKey(const ValueKey('row-load-older')), findsNothing);
        expect(find.byKey(const ValueKey('row-load-newer')), findsNothing);

        autoScroll.value = false;
        if (!older) {
          scroll.jumpTo(scroll.position.maxScrollExtent);
          await tester.pumpAndSettle();
        }
        scroll.jumpTo(
          older
              ? scroll.position.minScrollExtent + 450
              : scroll.position.maxScrollExtent - 450,
        );
        await tester.pumpAndSettle();
        expect(
          requests,
          0,
          reason: 'A programmatic position change is not a scroll request',
        );
        // Scroll through newly measured rows until the real boundary enters the prefetch range.
        for (var step = 0; step < messages.length && requests == 0; step++) {
          await tester.drag(
            find.byType(CustomScrollView),
            Offset(0, older ? 120 : -120),
          );
          await tester.pumpAndSettle();
        }
        expect(
          requests,
          1,
          reason:
              'older=$older before=${scroll.position.extentBefore} after=${scroll.position.extentAfter} viewport=${scroll.position.viewportDimension}',
        );
        await tester.drag(
          find.byType(CustomScrollView),
          Offset(0, older ? 40 : -40),
        );
        await tester.pumpAndSettle();
        expect(
          requests,
          1,
          reason: 'A pending boundary request must not be duplicated',
        );

        final viewport = tester.getRect(find.byType(CustomScrollView));
        final visible = find
            .byType(CursorStyleChatMessage)
            .evaluate()
            .firstWhere((element) {
              final rect = tester.getRect(find.byWidget(element.widget));
              return rect.top >= viewport.top && rect.top < viewport.bottom;
            });
        final timestamp =
            (visible.widget as CursorStyleChatMessage).message.timestamp;
        final anchor = find.byWidgetPredicate(
          (widget) =>
              widget is CursorStyleChatMessage &&
              widget.message.timestamp == timestamp,
        );
        final before = tester.getTopLeft(anchor).dy;
        final position = scroll.position;
        messages = older
            ? [
                for (var index = 0; index < 20; index++)
                  _heightTestMessage(index, lines: 8),
                ...messages.take(20),
              ]
            : [
                ...messages.skip(20),
                for (var index = 60; index < 80; index++)
                  _heightTestMessage(index, lines: 8),
              ];
        mounted.value = transcript();
        await tester.pump();
        loaded.complete();
        await tester.pumpAndSettle();
        expect(scroll.position, same(position));
        expect(tester.getTopLeft(anchor).dy, closeTo(before, 0.1));
        expect(autoScroll.value, isFalse);
        expect(requests, 1);
        scroll.jumpTo(
          older
              ? scroll.position.minScrollExtent
              : scroll.position.maxScrollExtent,
        );
        await tester.pumpAndSettle();
        await tester.drag(
          find.byType(CustomScrollView),
          Offset(0, older ? 100 : -100),
        );
        await tester.pumpAndSettle();
        expect(
          requests,
          2,
          reason: 'The next boundary must allow another body batch',
        );
        mounted.value = transcript(hasMore: false);
        await tester.pump();
        await tester.drag(
          find.byType(CustomScrollView),
          Offset(0, older ? 100 : -100),
        );
        await tester.pumpAndSettle();
        expect(
          requests,
          2,
          reason: 'Exhausted history must stop requesting more bodies',
        );
        expect(tester.takeException(), isNull);
        await tester.pumpWidget(const SizedBox());
      },
    );
  }

  testWidgets('dragging through 200 messages reaches the oldest row', (
    tester,
  ) async {
    final scroll = ScrollController();
    final autoScroll = ValueNotifier(true);
    addTearDown(scroll.dispose);
    addTearDown(autoScroll.dispose);
    final history = List.generate(200, (index) => _heightTestMessage(index));
    var first = 180;
    var requested = false;

    /// Publishes the same 20-row batches and 40-row window as the chat history.
    Future<void> render() => tester.pumpWidget(
      _chatArea(
        messages: history.skip(first).take(40).toList(),
        isLoading: false,
        hasOlderDisplayHistory: first > 0,
        hasNewerDisplayHistory: first + 40 < history.length,
        scrollController: scroll,
        autoScrollToBottom: autoScroll,
        onAutoScrollToBottomChanged: (value) => autoScroll.value = value,
        onLoadOlderDisplayWindow: () async => requested = true,
      ),
    );

    await render();
    await tester.pumpAndSettle();
    final viewport = find.byType(CustomScrollView);
    final drag = await tester.startGesture(tester.getCenter(viewport));
    for (var step = 0; step < history.length; step++) {
      await drag.moveBy(const Offset(0, 200));
      await tester.pump(const Duration(milliseconds: 16));
      if (requested) {
        requested = false;
        first -= 20;
        await render();
      }
      if (first == 0 && scroll.position.extentBefore == 0) break;
    }
    await drag.up();
    await tester.pumpAndSettle();
    expect(first, 0);
    expect(scroll.position.extentBefore, 0);
    expect(find.textContaining('Height row 0 line 0'), findsOneWidget);
    // Let the touch highlights from the original row expire after release.
    await tester.pump(const Duration(milliseconds: 1600));
    await tester.pumpWidget(const SizedBox());
  });

  for (final mouseWheel in [false, true]) {
    testWidgets(
      'short history loads on ${mouseWheel ? 'mouse wheel' : 'touch overscroll'} without a load row',
      (tester) async {
        final scroll = ScrollController();
        final autoScroll = ValueNotifier(false);
        final loaded = Completer<void>();
        addTearDown(scroll.dispose);
        addTearDown(autoScroll.dispose);
        var requests = 0;
        await tester.pumpWidget(
          _chatArea(
            messages: [_heightTestMessage(20)],
            isLoading: false,
            hasOlderDisplayHistory: true,
            scrollController: scroll,
            autoScrollToBottom: autoScroll,
            onLoadOlderDisplayWindow: () {
              requests++;
              return loaded.future;
            },
          ),
        );
        await tester.pumpAndSettle();
        expect(requests, 0);
        if (mouseWheel) {
          await tester.sendEventToBinding(
            PointerScrollEvent(
              position: tester.getCenter(find.byType(CustomScrollView)),
              scrollDelta: const Offset(0, -120),
            ),
          );
        } else {
          await tester.drag(
            find.byType(CustomScrollView),
            const Offset(0, 120),
          );
        }
        await tester.pumpAndSettle();
        expect(requests, 1);
        expect(find.textContaining('Loading...'), findsNothing);
        loaded.complete();
        await tester.pumpAndSettle();
        expect(requests, 1);
        expect(tester.takeException(), isNull);
        await tester.pumpWidget(const SizedBox());
      },
    );
  }

  testWidgets('history requests remain isolated when switching chats', (
    tester,
  ) async {
    final scroll = ScrollController();
    final autoScroll = ValueNotifier(false);
    final completions = <Completer<void>>[];
    addTearDown(scroll.dispose);
    addTearDown(autoScroll.dispose);

    /// Mounts each chat with the same boundary identity to exercise request ownership.
    Future<void> render(String chatId) => tester.pumpWidget(
      _chatArea(
        currentChatId: chatId,
        messages: [_heightTestMessage(20)],
        isLoading: false,
        hasOlderDisplayHistory: true,
        scrollController: scroll,
        autoScrollToBottom: autoScroll,
        onLoadOlderDisplayWindow: () {
          final completion = Completer<void>();
          completions.add(completion);
          return completion.future;
        },
      ),
    );

    /// Sends the same upward wheel input to the active viewport.
    Future<void> scrollOlder() => tester.sendEventToBinding(
      PointerScrollEvent(
        position: tester.getCenter(find.byType(CustomScrollView)),
        scrollDelta: const Offset(0, -120),
      ),
    );

    await render('first');
    await tester.pumpAndSettle();
    await scrollOlder();
    await tester.pumpAndSettle();
    expect(completions, hasLength(1));
    await render('second');
    await tester.pumpAndSettle();
    completions.first.complete();
    await tester.pumpAndSettle();
    expect(completions, hasLength(1));
    await scrollOlder();
    await tester.pumpAndSettle();
    expect(completions, hasLength(2));
    completions.last.complete();
    await tester.pumpAndSettle();
    expect(completions, hasLength(2));
    expect(tester.takeException(), isNull);
    await tester.pumpWidget(const SizedBox());
  });

  for (final (live, tailOrigin) in [
    (false, false),
    (false, true),
    (true, false),
    (true, true),
  ]) {
    testWidgets(
      'bottom return retains rows, live=$live, tail origin=$tailOrigin',
      (tester) async {
        final scroll = ScrollController();
        final autoScroll = ValueNotifier(tailOrigin);
        final stream = StreamController<MarkdownStreamEvent>.broadcast();
        addTearDown(scroll.dispose);
        addTearDown(autoScroll.dispose);
        addTearDown(stream.close);
        final parsed = <String>[];
        final messages = [
          _heightTestMessage(0, lines: 60),
          _heightTestMessage(1, lines: 60),
          if (live)
            _aiMessage(timestamp: 80002, parts: const [], stream: stream.stream)
          else
            _heightTestMessage(2, lines: 8),
        ];
        await tester.pumpWidget(
          _chatArea(
            messages: messages,
            isLoading: false,
            scrollController: scroll,
            autoScrollToBottom: autoScroll,
            onAutoScrollToBottomChanged: (value) => autoScroll.value = value,
            splitMarkdownContent: (content) async {
              parsed.add(content);
              await Future<void>.delayed(const Duration(milliseconds: 80));
              return _splitMarkdownContent(content);
            },
          ),
        );
        await tester.pumpAndSettle();
        scroll.jumpTo(scroll.position.maxScrollExtent);
        await tester.pumpAndSettle();
        final position = scroll.position;
        final viewport = tester.element(find.byType(CustomScrollView));
        for (var attempt = 0; attempt < 3; attempt++) {
          await tester.drag(
            find.byType(CustomScrollView),
            const Offset(0, 240),
          );
          await tester.pumpAndSettle();
          final parseCount = parsed.length;
          expect(autoScroll.value, isFalse);
          if (attempt == 1) {
            tester
                .widget<ChatScrollNavigator>(find.byType(ChatScrollNavigator))
                .onJumpToMessage(messages.length - 1);
          } else {
            await _tapScrollToBottom(tester);
          }
          await tester.pump();
          expect(scroll.position, same(position));
          expect(tester.element(find.byType(CustomScrollView)), same(viewport));
          expect(scroll.position.extentAfter, lessThanOrEqualTo(1));
          expect(parsed.length, parseCount);
          expect(find.textContaining('Height row 1 line 59'), findsOneWidget);
          await tester.pumpAndSettle();
        }
        expect(tester.takeException(), isNull);
        await tester.pumpWidget(const SizedBox());
      },
    );
  }

  testWidgets('bottom return follows delayed rows above an idle live tail', (
    tester,
  ) async {
    final scroll = ScrollController();
    final autoScroll = ValueNotifier(false);
    final stream = StreamController<MarkdownStreamEvent>.broadcast();
    addTearDown(scroll.dispose);
    addTearDown(autoScroll.dispose);
    addTearDown(stream.close);
    await tester.pumpWidget(
      _chatArea(
        messages: [
          for (var index = 0; index < 79; index++)
            _heightTestMessage(index, lines: index == 78 ? 60 : 1),
          _aiMessage(timestamp: 80079, parts: const [], stream: stream.stream),
        ],
        isLoading: false,
        scrollController: scroll,
        autoScrollToBottom: autoScroll,
        onAutoScrollToBottomChanged: (value) => autoScroll.value = value,
        splitMarkdownContent: (content) async {
          await Future<void>.delayed(const Duration(milliseconds: 500));
          return _splitMarkdownContent(content);
        },
      ),
    );
    await tester.pump(const Duration(seconds: 1));
    await tester.pumpAndSettle();
    final position = scroll.position;
    await _tapScrollToBottom(tester);
    await tester.pumpAndSettle();
    // No live chunks arrive to wake the follower while the preceding row grows.
    await tester.pump(const Duration(seconds: 1));
    await tester.pumpAndSettle();
    expect(scroll.position, same(position));
    expect(autoScroll.value, isTrue);
    expect(scroll.position.extentAfter, lessThanOrEqualTo(1));
    final tail = find.byWidgetPredicate(
      (widget) =>
          widget is CursorStyleChatMessage && widget.message.timestamp == 80079,
    );
    final row = find.ancestor(
      of: tail,
      matching: find.byType(ChatMessageExtentBox),
    );
    expect(
      tester.getBottomLeft(find.byType(CustomScrollView)).dy -
          tester.getBottomLeft(row).dy,
      closeTo(16, 0.01),
    );
    expect(tester.takeException(), isNull);
    await tester.pumpWidget(const SizedBox());
  });

  testWidgets('bottom button aligns only after the latest window is ready', (
    tester,
  ) async {
    final scroll = ScrollController();
    final autoScroll = ValueNotifier(false);
    final loaded = Completer<void>();
    addTearDown(scroll.dispose);
    addTearDown(autoScroll.dispose);
    var latestRequests = 0;
    final parsed = <String>[];
    final older = List.generate(80, (index) => _heightTestMessage(index));
    final latest = List.generate(
      80,
      (index) => _heightTestMessage(index + 100),
    );
    Future<void> render({
      required bool newer,
      required bool loading,
      required List<ChatUiMessage> messages,
    }) => tester.pumpWidget(
      _chatArea(
        messages: messages,
        isLoading: false,
        hasNewerDisplayHistory: newer,
        isLoadingDisplayWindow: loading,
        scrollController: scroll,
        autoScrollToBottom: autoScroll,
        onAutoScrollToBottomChanged: (value) => autoScroll.value = value,
        onShowLatestDisplayWindow: () {
          latestRequests++;
          return loaded.future;
        },
        splitMarkdownContent: (content) {
          parsed.add(content);
          return _splitMarkdownContent(content);
        },
      ),
    );
    await render(newer: true, loading: false, messages: older);
    await tester.pumpAndSettle();
    await _tapScrollToBottom(tester);
    await tester.pump();
    expect(latestRequests, 1);
    await render(newer: false, loading: true, messages: latest);
    final capacity = _pendingTailCapacity(tester);
    await tester.pumpAndSettle();
    expect(find.text('Height row 100 line 0'), findsOneWidget);
    parsed.clear();
    await render(newer: false, loading: false, messages: latest);
    await tester.pumpAndSettle();
    expect(find.text('Height row 179 line 0'), findsOneWidget);
    expect(scroll.position.extentAfter, lessThanOrEqualTo(1));
    final position = scroll.position;
    loaded.complete();
    await tester.pumpAndSettle();
    expect(scroll.position, same(position));
    _expectOnlyTailParsed(parsed, latest, capacity, limit: 39);
    expect(tester.takeException(), isNull);
    await tester.pumpWidget(const SizedBox());
  });

  testWidgets(
    'bottom button ignores a latest-window completion after switching chats',
    (tester) async {
      final scroll = ScrollController();
      final autoScroll = ValueNotifier(false);
      final loaded = Completer<void>();
      addTearDown(scroll.dispose);
      addTearDown(autoScroll.dispose);
      await tester.pumpWidget(
        _chatArea(
          messages: List.generate(80, (index) => _heightTestMessage(index)),
          isLoading: false,
          hasNewerDisplayHistory: true,
          scrollController: scroll,
          autoScrollToBottom: autoScroll,
          onAutoScrollToBottomChanged: (value) => autoScroll.value = value,
          onShowLatestDisplayWindow: () => loaded.future,
        ),
      );
      await tester.pumpAndSettle();
      await _tapScrollToBottom(tester);
      await tester.pump();
      autoScroll.value = false;
      await tester.pumpWidget(
        _chatArea(
          currentChatId: 'other-chat',
          messages: List.generate(
            80,
            (index) => _heightTestMessage(index + 200),
          ),
          isLoading: false,
          scrollController: scroll,
          autoScrollToBottom: autoScroll,
          onAutoScrollToBottomChanged: (value) => autoScroll.value = value,
        ),
      );
      await tester.pumpAndSettle();
      final position = scroll.position;
      loaded.complete();
      await tester.pumpAndSettle();
      expect(autoScroll.value, isFalse);
      expect(scroll.position, same(position));
      expect(find.text('Height row 200 line 0'), findsOneWidget);
      expect(tester.takeException(), isNull);
      await tester.pumpWidget(const SizedBox());
    },
  );

  for (final (live, size, limit) in const [
    (false, Size(390, 844), 51),
    (true, Size(390, 844), 50),
    (false, Size(800, 600), 39),
    (true, Size(800, 600), 39),
  ]) {
    testWidgets('bottom button skips intermediate history, live=$live, $size', (
      tester,
    ) async {
      tester.view.physicalSize = size;
      tester.view.devicePixelRatio = 1;
      addTearDown(tester.view.resetPhysicalSize);
      addTearDown(tester.view.resetDevicePixelRatio);
      final scroll = ScrollController();
      final autoScroll = ValueNotifier(false);
      final stream = StreamController<MarkdownStreamEvent>.broadcast();
      addTearDown(scroll.dispose);
      addTearDown(autoScroll.dispose);
      addTearDown(stream.close);
      final parsed = <String>[];
      // Keep the static Markdown cache independent across viewport fixtures.
      String rowText(int index) =>
          'Bottom row $index (${size.height.toInt()}${live ? 'L' : 'S'})';
      final messages = List.generate(
        500,
        (index) => _aiMessage(
          timestamp: index + 1,
          completedAt: live && index == 499 ? 0 : 1,
          stream: live && index == 499 ? stream.stream : null,
          parts: [
            MessagePart(
              partId: 'bottom-$index',
              sequence: 0,
              kind: MessagePartKind.markdown,
              content: rowText(index),
              toolCallId: null,
              toolName: null,
              attributes: const {},
            ),
          ],
        ),
      );
      await tester.pumpWidget(
        _chatArea(
          messages: messages,
          isLoading: false,
          scrollController: scroll,
          autoScrollToBottom: autoScroll,
          onAutoScrollToBottomChanged: (value) => autoScroll.value = value,
          splitMarkdownContent: (content) {
            parsed.add(content);
            return _splitMarkdownContent(content);
          },
        ),
      );
      final capacity = _pendingTailCapacity(tester);
      await tester.pumpAndSettle();
      expect(find.text(rowText(0)), findsOneWidget);
      parsed.clear();
      await _tapScrollToBottom(tester);
      for (var frame = 0; frame < 20; frame++) {
        await tester.pump(const Duration(milliseconds: 16));
      }
      await tester.pumpAndSettle();
      expect(autoScroll.value, isTrue);
      expect(scroll.position.extentAfter, lessThanOrEqualTo(1));
      if (live) {
        final part = messages.last.parts.single;
        _emitMarkdownPart(
          stream.add,
          part,
          await _splitMarkdownContent(part.content),
        );
        await _pumpRenderBoundary(tester);
        await tester.pumpAndSettle();
      }
      expect(find.text(rowText(499)), findsOneWidget);
      expect(scroll.position.extentAfter, lessThanOrEqualTo(1));
      debugPrint(
        'Bottom button live=$live: ${parsed.length}/500 Markdown requests',
      );
      _expectOnlyTailParsed(parsed, messages, capacity, limit: limit);
      expect(parsed, isNot(contains(rowText(250))));
      expect(tester.takeException(), isNull);
      await tester.pumpWidget(const SizedBox());
    });
  }

  for (final entry in [
    'initial',
    'switch',
    'empty snapshot',
    'live switch',
    'code switch',
  ]) {
    testWidgets('$entry long chat only parses messages near the bottom', (
      tester,
    ) async {
      tester.view.physicalSize = const Size(390, 844);
      tester.view.devicePixelRatio = 1;
      addTearDown(tester.view.resetPhysicalSize);
      addTearDown(tester.view.resetDevicePixelRatio);
      final scroll = ScrollController();
      final autoScroll = ValueNotifier(true);
      final code =
          '```dart\n${List.generate(5000, (index) => 'final value$index = $index;').join('\n')}\n```';
      final parsed = <String>[];
      final live = StreamController<MarkdownStreamEvent>.broadcast();
      addTearDown(live.close);
      final messages = List<ChatUiMessage>.generate(
        80,
        (index) => _aiMessage(
          parts: [
            MessagePart(
              partId: 'cold-open-$entry-$index',
              sequence: 0,
              kind: MessagePartKind.markdown,
              content: entry == 'code switch' && index == 79
                  ? code
                  : '$entry conversation response $index',
              toolCallId: null,
              toolName: null,
              attributes: const {},
            ),
          ],
          timestamp: index + 1,
          stream: entry == 'live switch' && index == 79 ? live.stream : null,
          completedAt: entry == 'live switch' && index == 79 ? 0 : 1,
        ),
      );
      addTearDown(() {
        scroll.dispose();
        autoScroll.dispose();
      });
      if (entry != 'initial') {
        await tester.pumpWidget(
          _chatArea(
            currentChatId: entry.endsWith('switch')
                ? 'previous-chat'
                : 'long-chat',
            message: entry.endsWith('switch')
                ? _aiMessage(parts: const [], timestamp: 1000)
                : null,
            isLoading: false,
            scrollController: scroll,
            autoScrollToBottom: autoScroll,
          ),
        );
        await tester.pumpAndSettle();
      }
      await tester.pumpWidget(
        _chatArea(
          currentChatId: 'long-chat',
          messages: messages,
          isLoading: false,
          scrollController: scroll,
          autoScrollToBottom: autoScroll,
          splitMarkdownContent: (content) async {
            parsed.add(content);
            final events = await _splitMarkdownContent(content);
            return content == code
                ? [
                    for (final event in events)
                      MarkdownStreamEvent.fromJson({
                        ...event.toJson(),
                        'nodeType': 'CodeBlock',
                      }),
                  ]
                : events;
          },
        ),
      );
      final capacity = _pendingTailCapacity(tester);
      await tester.pumpAndSettle();
      if (entry == 'live switch') {
        final part = messages.last.parts.single;
        _emitMarkdownPart(
          live.add,
          part,
          await _splitMarkdownContent(part.content),
        );
        await _pumpRenderBoundary(tester);
        await tester.pumpAndSettle();
        expect(find.text(part.content), findsOneWidget);
      }
      // Count all requests, including work from rows that were already unmounted.
      if (entry != 'live switch') {
        expect(
          parsed,
          contains(
            entry == 'code switch' ? code : '$entry conversation response 79',
          ),
        );
      }
      if (entry == 'code switch') {
        expect(find.byType(EnhancedCodeBlock), findsOneWidget);
        expect(
          find
              .descendant(
                of: find.byType(EnhancedCodeBlock),
                matching: find.byType(Text),
              )
              .evaluate()
              .length,
          lessThan(150),
        );
      }
      _expectOnlyTailParsed(
        parsed,
        messages,
        capacity,
        limit: entry == 'live switch' ? 50 : 51,
      );
      expect(parsed, isNot(contains('$entry conversation response 0')));
      expect(scroll.offset, scroll.position.maxScrollExtent);
      final tail = find.byWidgetPredicate(
        (widget) =>
            widget is CursorStyleChatMessage &&
            widget.message.timestamp == messages.last.timestamp,
      );
      final tailRow = find.ancestor(
        of: tail,
        matching: find.byType(ChatMessageExtentBox),
      );
      expect(
        tester.getBottomLeft(find.byType(CustomScrollView)).dy -
            tester.getBottomLeft(tailRow).dy,
        closeTo(16, 0.01),
      );
      debugPrint('$entry long chat: ${parsed.length}/80 Markdown requests');

      // Older history must remain reachable above the new layout origin.
      autoScroll.value = false;
      for (var page = 0; page < 30; page++) {
        if (find.text('$entry conversation response 0').evaluate().isNotEmpty) {
          break;
        }
        scroll.jumpTo(scroll.position.minScrollExtent);
        await tester.pumpAndSettle();
      }
      expect(find.text('$entry conversation response 0'), findsOneWidget);
      expect(tester.takeException(), isNull);
    });
  }

  testWidgets('keeps standard transcript padding above the composer', (
    tester,
  ) async {
    final scrollController = ScrollController();
    final autoScrollToBottom = ValueNotifier<bool>(true);
    addTearDown(() {
      scrollController.dispose();
      autoScrollToBottom.dispose();
    });

    await tester.pumpWidget(
      _chatArea(
        message: _aiMessage(
          parts: <MessagePart>[
            MessagePart(
              partId: 'part',
              sequence: 0,
              kind: MessagePartKind.markdown,
              content: 'Response',
              toolCallId: null,
              toolName: null,
              attributes: const <String, String>{},
            ),
          ],
          completedAt: 1,
        ),
        isLoading: false,
        scrollController: scrollController,
        autoScrollToBottom: autoScrollToBottom,
      ),
    );
    await tester.pump();

    final listView = tester.widget<CustomScrollView>(
      find.byType(CustomScrollView),
    );
    expect(
      (listView.slivers.last as SliverPadding).padding,
      const EdgeInsets.all(16),
    );
  });

  testWidgets('does not render a trailing stream newline as a paragraph gap', (
    tester,
  ) async {
    final streamController = StreamController<MarkdownStreamEvent>();
    addTearDown(() async {
      await streamController.close();
    });

    await tester.pumpWidget(
      _streamingStructuredRendererHarness(
        parts: const <MessagePart>[],
        contentStream: streamController.stream,
        streamState: StreamMarkdownRendererState(),
      ),
    );
    _emitLiveText(streamController.add, 'final line');
    await _pumpRenderBoundary(tester);
    expect(find.text('final line'), findsOneWidget);
    final height = tester.getSize(_answerSurface).height;
    expect(height, greaterThan(0));

    _emitLiveText(streamController.add, '\n', append: true);
    await _pumpRenderBoundary(tester);
    expect(_renderedMarkdownText(tester), endsWith('\n'));
    expect(find.text('final line'), findsOneWidget);
    expect(tester.getSize(_answerSurface).height, closeTo(height, 0.01));
  });

  /// Verifies that separated Markdown paragraphs do not create duplicate keys.
  testWidgets('renders multiple Markdown paragraph gaps without key errors', (
    tester,
  ) async {
    final streamController = StreamController<MarkdownStreamEvent>();
    addTearDown(() async {
      await streamController.close();
    });

    await tester.pumpWidget(
      _streamingStructuredRendererHarness(
        parts: const <MessagePart>[],
        contentStream: streamController.stream,
        streamState: StreamMarkdownRendererState(),
      ),
    );
    _emitLiveText(
      streamController.add,
      'first paragraph\n\nsecond paragraph\n\nthird paragraph',
    );
    await _pumpRenderBoundary(tester);

    expect(tester.takeException(), isNull);
    expect(find.textContaining('first paragraph'), findsWidgets);
    expect(find.textContaining('second paragraph'), findsWidgets);
    expect(find.textContaining('third paragraph'), findsWidgets);
  });

  testWidgets('keeps live output when Flow rebuilds the stream wrapper', (
    tester,
  ) async {
    final streamController = StreamController<MarkdownStreamEvent>();
    final scrollController = ScrollController();
    final autoScrollToBottom = ValueNotifier<bool>(true);
    addTearDown(() async {
      await streamController.close();
      scrollController.dispose();
      autoScrollToBottom.dispose();
    });

    await tester.pumpWidget(
      _chatArea(
        message: _aiMessage(
          parts: const <MessagePart>[],
          stream: streamController.stream,
        ),
        scrollController: scrollController,
        autoScrollToBottom: autoScrollToBottom,
      ),
    );
    _emitLiveText(streamController.add, 'before flow rebuild');
    streamController.add(_markdownCompleted());
    await _pumpRenderBoundary(tester);
    expect(find.textContaining('before flow rebuild'), findsWidgets);

    await tester.pumpWidget(
      _chatArea(
        message: _aiMessage(
          parts: const <MessagePart>[],
          stream: streamController.stream.map((event) => event),
        ),
        scrollController: scrollController,
        autoScrollToBottom: autoScrollToBottom,
      ),
    );
    await tester.pump();

    expect(find.textContaining('before flow rebuild'), findsWidgets);
  });

  testWidgets(
    'renders generated chat flow stream through route snapshot churn',
    (tester) async {
      final bridge = _ScriptedGeneratedChatBridge();
      final rendererState = StreamMarkdownRendererState();

      await tester.pumpWidget(
        _GeneratedFlowRendererHarness(
          bridge: bridge,
          rendererState: rendererState,
        ),
      );
      await tester.pump();

      bridge.emitChatSnapshot(<Object?>[
        _chatMessageLinkValue(contentStream: null),
      ]);
      await tester.pump();

      bridge.emitChatDelta(<String, Object?>{
        r'$coreDelta': <Object?>[
          <String, Object?>{
            'op': 'set',
            'path': <Object?>[0, 'contentStream'],
            'value': _streamDescriptorLinkValue('stream-ai'),
          },
        ],
      });
      await tester.pump();

      expect(bridge.openedStreamIds, <String>['stream-ai']);

      void send(MarkdownStreamEvent event) =>
          bridge.emitMarkdownEvent('stream-ai', event);
      _emitLiveText(send, 'before switch ');
      await _pumpRenderBoundary(tester);

      expect(_renderedMarkdownText(tester), contains('before switch'));

      bridge.emitChatSnapshot(<Object?>[
        _chatMessageLinkValue(
          contentStream: _streamDescriptorLinkValue('stream-ai'),
        ),
      ]);
      await tester.pump();

      expect(_renderedMarkdownText(tester), contains('before switch'));

      _emitLiveText(send, 'after switch', append: true);
      await _pumpRenderBoundary(tester);

      expect(
        _renderedMarkdownText(tester),
        contains('before switch after switch'),
      );

      bridge.completeMarkdownStream('stream-ai');
      await tester.pump();

      bridge.emitChatSnapshot(<Object?>[
        _chatMessageLinkValue(
          contentStream: null,
          parts: <Object?>[_messagePartLinkValue('before switch after switch')],
          completedAt: 1,
        ),
      ]);
      await _pumpRenderBoundary(tester);

      expect(
        _renderedMarkdownText(tester),
        contains('before switch after switch'),
      );
      expect(bridge.openedStreamIds, <String>['stream-ai']);
    },
  );

  testWidgets('does not treat a tool-only AI message as empty', (tester) async {
    final scrollController = ScrollController();
    final autoScrollToBottom = ValueNotifier<bool>(true);
    addTearDown(() {
      scrollController.dispose();
      autoScrollToBottom.dispose();
    });

    await tester.pumpWidget(
      _chatArea(
        message: _aiMessage(
          parts: const <MessagePart>[
            MessagePart(
              partId: 'tool-1',
              sequence: 0,
              kind: MessagePartKind.toolCall,
              content: '',
              toolCallId: 'call-1',
              toolName: 'read_file',
              attributes: <String, String>{'path': 'README.md'},
            ),
          ],
        ),
        scrollController: scrollController,
        autoScrollToBottom: autoScrollToBottom,
      ),
    );

    expect(find.byType(StreamingCursor), findsNothing);
  });

  testWidgets('does not rebuild a completed AI row when loading changes', (
    tester,
  ) async {
    final scrollController = ScrollController();
    final autoScrollToBottom = ValueNotifier<bool>(true);
    final message = _aiMessage(
      parts: const <MessagePart>[
        MessagePart(
          partId: 'part-0',
          sequence: 0,
          kind: MessagePartKind.markdown,
          content: 'previous answer',
          toolCallId: null,
          toolName: null,
          attributes: <String, String>{},
        ),
      ],
      completedAt: 1,
    );
    addTearDown(() {
      scrollController.dispose();
      autoScrollToBottom.dispose();
    });

    await tester.pumpWidget(
      _chatArea(
        message: message,
        isLoading: false,
        scrollController: scrollController,
        autoScrollToBottom: autoScrollToBottom,
      ),
    );
    // Static display projections complete through the generated asynchronous client.
    await tester.pumpAndSettle();
    final previousMessageWidget = tester.widget<CursorStyleChatMessage>(
      find.byType(CursorStyleChatMessage),
    );

    await tester.pumpWidget(
      _chatArea(
        message: message,
        isLoading: true,
        scrollController: scrollController,
        autoScrollToBottom: autoScrollToBottom,
      ),
    );
    final currentMessageWidget = tester.widget<CursorStyleChatMessage>(
      find.byType(CursorStyleChatMessage),
    );

    expect(identical(currentMessageWidget, previousMessageWidget), isTrue);

    await tester.pumpWidget(
      _chatArea(
        message: message,
        isLoading: false,
        scrollController: scrollController,
        autoScrollToBottom: autoScrollToBottom,
      ),
    );
    final settledMessageWidget = tester.widget<CursorStyleChatMessage>(
      find.byType(CursorStyleChatMessage),
    );

    expect(identical(settledMessageWidget, previousMessageWidget), isTrue);
  });

  testWidgets('retains live output until final message parts are ready', (
    tester,
  ) async {
    final streamController = StreamController<MarkdownStreamEvent>();
    final scrollController = ScrollController();
    final autoScrollToBottom = ValueNotifier<bool>(true);
    addTearDown(() async {
      await streamController.close();
      scrollController.dispose();
      autoScrollToBottom.dispose();
    });

    await tester.pumpWidget(
      _chatArea(
        message: _aiMessage(
          parts: const <MessagePart>[],
          stream: streamController.stream,
        ),
        scrollController: scrollController,
        autoScrollToBottom: autoScrollToBottom,
      ),
    );
    _emitLiveText(streamController.add, 'final answer');
    streamController.add(_markdownCompleted());
    await _pumpRenderBoundary(tester);
    expect(find.text('final answer'), findsOneWidget);
    final liveRenderer = tester.element(
      find.byType(StreamingStructuredMessageRenderer),
    );

    await tester.pumpWidget(
      _chatArea(
        message: _aiMessage(
          parts: <MessagePart>[
            MessagePart(
              partId: 'part-0',
              sequence: 0,
              kind: MessagePartKind.toolCall,
              content: '',
              toolCallId: 'call-1',
              toolName: 'read_file',
              attributes: const {},
              arguments: ToolCallArguments(
                values: {'path': ToolArgumentValue.string(text: 'README.md')},
              ),
            ),
          ],
          completedAt: 1,
        ),
        scrollController: scrollController,
        autoScrollToBottom: autoScrollToBottom,
      ),
    );

    expect(
      identical(
        tester.element(find.byType(StreamingStructuredMessageRenderer)),
        liveRenderer,
      ),
      isTrue,
    );
    await tester.pumpAndSettle();
    final l10n = AppLocalizations.of(liveRenderer)!;
    await tester.tap(find.textContaining(l10n.toolGroupCallCount(1)));
    await tester.pumpAndSettle();
    final call = tester.widget<ToolCallRow>(find.byType(ToolCallRow));
    expect(call.presentation.toolName, 'read_file');
    expect(call.presentation.parameters!.values['path']!.text, 'README.md');
    expect(call.isStreaming, isFalse);
    expect(find.text('final answer'), findsNothing);
    expect(find.byType(StreamingCursor), findsNothing);
  });

  for (final style in ['cursor', 'bubble']) {
    testWidgets('$style keeps one subscription across missing descriptors', (
      tester,
    ) async {
      final scroll = ScrollController();
      final follow = ValueNotifier(true);
      var listens = 0;
      var cancels = 0;
      final source = StreamController<MarkdownStreamEvent>.broadcast(
        onListen: () => listens++,
        onCancel: () => cancels++,
      );
      addTearDown(scroll.dispose);
      addTearDown(follow.dispose);
      addTearDown(source.close);
      final theme = ThemePreferenceSnapshot.fromJson({
        ...UserPreferencesManager.defaultThemePreferenceSnapshot.toJson(),
        'aiChatStyle': style,
      });
      Widget transcript({bool attached = false, String? snapshot}) => _chatArea(
        wrapInApp: false,
        message: _aiMessage(
          parts: [
            if (snapshot != null)
              MessagePart.fromJson(_messagePartLinkValue(snapshot)),
          ],
          stream: attached ? source.stream : null,
        ),
        scrollController: scroll,
        autoScrollToBottom: follow,
      );

      final body = await _mountTranscript(
        tester,
        transcript(attached: true),
        themeSnapshot: theme,
      );
      _emitLiveText(source.add, 'before');
      await _pumpRenderBoundary(tester);
      final surface = tester.element(_answerSurface);
      var expected = 'before';
      for (final snapshot in <String?>[
        null,
        'older partial',
        if (style == 'bubble') '![](older.png)',
      ]) {
        body.value = transcript(snapshot: snapshot);
        await _pumpRenderBoundary(tester);
        final renderer = tester.widget<StreamingStructuredMessageRenderer>(
          find.byType(StreamingStructuredMessageRenderer),
        );
        expect(renderer.contentStream, isNull);
        expect(renderer.isComplete, isFalse);
        expect(tester.element(_answerSurface), same(surface));
        expect(source.hasListener, isTrue);
        expect(find.byType(StreamingCursor), findsOneWidget);
        _emitLiveText(source.add, ' during', append: true);
        expected += ' during';
        await _pumpRenderBoundary(tester);
        expect(find.text(expected), findsOneWidget);
      }

      body.value = transcript(attached: true);
      await tester.pump();
      _emitLiveText(source.add, ' after', append: true);
      await _pumpRenderBoundary(tester);
      expect(find.text('$expected after'), findsOneWidget);
      expect(tester.element(_answerSurface), same(surface));
      expect(listens, 1);
      expect(cancels, 0);
      await tester.pumpWidget(const SizedBox());
      expect(cancels, 1);
      expect(tester.takeException(), isNull);
    });
  }

  for (final boundary in [
    'cancel',
    'saved final',
    'stream completed',
    'stream closed',
    'stream error',
    'switch chat',
    'replace message',
    'switch variant',
    'MOSS handoff',
  ]) {
    testWidgets('missing descriptor releases the old stream on $boundary', (
      tester,
    ) async {
      final scroll = ScrollController();
      final follow = ValueNotifier(true);
      final source = StreamController<MarkdownStreamEvent>.broadcast();
      addTearDown(scroll.dispose);
      addTearDown(follow.dispose);
      addTearDown(() async {
        if (!source.isClosed) await source.close();
      });
      final chatId = boundary == 'MOSS handoff' ? mossConversationId : 'chat';
      Widget transcript({bool attached = false, bool ended = false}) {
        final changedVariant = ended && boundary == 'switch variant';
        return _chatArea(
          wrapInApp: false,
          currentChatId: ended && boundary == 'switch chat' ? 'other' : chatId,
          isLoading: !ended || boundary != 'cancel',
          scrollController: scroll,
          autoScrollToBottom: follow,
          message: _aiMessage(
            timestamp: ended && boundary == 'replace message' ? 2 : 1,
            selectedVariantIndex: changedVariant ? 1 : 0,
            completedAt: ended &&
                    (boundary == 'saved final' || boundary.startsWith('stream '))
                ? 1
                : 0,
            stream: attached ? source.stream : null,
            parts: [
              if (ended || (!attached && boundary == 'cancel'))
                MessagePart.fromJson(_messagePartLinkValue('saved $boundary')),
            ],
          ),
        );
      }

      final body = await _mountTranscript(tester, transcript(attached: true));
      _emitLiveText(source.add, 'previous output');
      await _pumpRenderBoundary(tester);
      expect(source.hasListener, isTrue);
      body.value = transcript();
      await _pumpRenderBoundary(tester);
      if (boundary == 'MOSS handoff') {
        expect(source.hasListener, isFalse);
      } else {
        expect(source.hasListener, isTrue);
      }
      if (boundary.startsWith('stream ')) {
        if (boundary == 'stream completed') {
          source.add(_markdownCompleted());
        } else if (boundary == 'stream closed') {
          // Deliver onDone inside the widget clock. Do not await the same
          // fake-async future again from the outer test tear-down.
          var closeCompleted = false;
          unawaited(source.close().then<void>((_) => closeCompleted = true));
          await tester.pump();
          expect(closeCompleted, isTrue);
          expect(source.isClosed, isTrue);
          expect(source.hasListener, isFalse);
        } else {
          source.addError(StateError('disconnected during snapshot'));
        }
        await _pumpRenderBoundary(tester);
        expect(find.text('previous output'), findsOneWidget);
        expect(find.byType(StreamingCursor), findsNothing);
        expect(source.hasListener, isFalse);
      }
      body.value = transcript(ended: true);
      await _pumpRenderBoundary(tester);
      expect(find.text('saved $boundary'), findsOneWidget);
      expect(find.text('previous output'), findsNothing);
      expect(find.textContaining('disconnected during snapshot'), findsNothing);
      expect(source.hasListener, isFalse);
      if (!source.isClosed) {
        _emitLiveText(source.add, ' stale', append: true);
        await _pumpRenderBoundary(tester);
        expect(find.textContaining(' stale'), findsNothing);
      }
      await tester.pumpWidget(const SizedBox());
      expect(tester.takeException(), isNull);
    });
  }

  testWidgets(
    'keeps receiving live chunks when message parts arrive before stream end',
    (tester) async {
      final streamController = StreamController<MarkdownStreamEvent>();
      final rendererState = StreamMarkdownRendererState();
      addTearDown(() async {
        await streamController.close();
      });

      await tester.pumpWidget(
        _streamingStructuredRendererHarness(
          parts: const <MessagePart>[],
          contentStream: streamController.stream,
          streamState: rendererState,
        ),
      );
      _emitLiveText(streamController.add, 'before switch ');
      await _pumpRenderBoundary(tester);
      final surface = tester.element(_answerSurface);

      await tester.pumpWidget(
        _streamingStructuredRendererHarness(
          parts: const <MessagePart>[
            MessagePart(
              partId: 'part-0',
              sequence: 0,
              kind: MessagePartKind.markdown,
              content: 'persisted partial',
              toolCallId: null,
              toolName: null,
              attributes: <String, String>{},
            ),
          ],
          contentStream: streamController.stream,
          streamState: rendererState,
        ),
      );
      await _pumpRenderBoundary(tester);

      expect(tester.element(_answerSurface), same(surface));
      expect(_renderedMarkdownText(tester), contains('before switch'));

      _emitLiveText(streamController.add, 'after switch', append: true);
      await _pumpRenderBoundary(tester);

      expect(
        _renderedMarkdownText(tester),
        contains('before switch after switch'),
      );

      streamController.add(_markdownCompleted());
      await tester.pump(const Duration(milliseconds: 250));

      await tester.pumpWidget(
        _streamingStructuredRendererHarness(
          parts: const <MessagePart>[
            MessagePart(
              partId: 'part-0',
              sequence: 0,
              kind: MessagePartKind.markdown,
              content: 'before switch after switch',
              toolCallId: null,
              toolName: null,
              attributes: <String, String>{},
            ),
          ],
          contentStream: null,
          isComplete: true,
          streamState: rendererState,
        ),
      );
      await _pumpRenderBoundary(tester);

      expect(_answerSurface, findsOneWidget);
      expect(
        tester.widget<StreamMarkdownRenderer>(_answerSurface).isStreaming,
        isFalse,
      );
      expect(find.textContaining('before switch after switch'), findsOneWidget);
    },
  );

  testWidgets('does not release retained live output to empty message parts', (
    tester,
  ) async {
    final streamController = StreamController<MarkdownStreamEvent>();
    final rendererState = StreamMarkdownRendererState();
    addTearDown(() async {
      await streamController.close();
    });

    await tester.pumpWidget(
      _streamingStructuredRendererHarness(
        parts: const <MessagePart>[],
        contentStream: streamController.stream,
        streamState: rendererState,
      ),
    );
    _emitLiveText(streamController.add, 'before switch ');
    await _pumpRenderBoundary(tester);
    final surface = tester.element(_answerSurface);

    await tester.pumpWidget(
      _streamingStructuredRendererHarness(
        parts: const <MessagePart>[],
        contentStream: streamController.stream,
        streamState: rendererState,
      ),
    );
    await _pumpRenderBoundary(tester);

    expect(tester.element(_answerSurface), same(surface));
    expect(_renderedMarkdownText(tester), contains('before switch'));

    streamController.add(_markdownCompleted());
    await tester.pump(const Duration(milliseconds: 250));

    expect(tester.element(_answerSurface), same(surface));
    expect(_renderedMarkdownText(tester), contains('before switch'));

    await tester.pumpWidget(
      _streamingStructuredRendererHarness(
        parts: const <MessagePart>[
          MessagePart(
            partId: 'part-0',
            sequence: 0,
            kind: MessagePartKind.markdown,
            content: 'before switch',
            toolCallId: null,
            toolName: null,
            attributes: <String, String>{},
          ),
        ],
        contentStream: null,
        isComplete: true,
        streamState: rendererState,
      ),
    );
    await _pumpRenderBoundary(tester);

    expect(_answerSurface, findsOneWidget);
    expect(
      tester.widget<StreamMarkdownRenderer>(_answerSurface).isStreaming,
      isFalse,
    );
    expect(find.textContaining('before switch'), findsOneWidget);
  });

  testWidgets('hands off a completed live stream to final Markdown parts', (
    tester,
  ) async {
    final streamController = StreamController<MarkdownStreamEvent>();
    final scrollController = ScrollController();
    final autoScrollToBottom = ValueNotifier<bool>(true);
    addTearDown(() async {
      await streamController.close();
      scrollController.dispose();
      autoScrollToBottom.dispose();
    });

    await tester.pumpWidget(
      _chatArea(
        message: _aiMessage(
          parts: const <MessagePart>[],
          stream: streamController.stream,
        ),
        scrollController: scrollController,
        autoScrollToBottom: autoScrollToBottom,
      ),
    );
    _emitLiveText(streamController.add, 'live answer');
    streamController.add(_markdownCompleted());
    await _pumpRenderBoundary(tester);
    expect(find.text('live answer'), findsOneWidget);
    final surface = tester.element(_answerSurface);
    final persisted = Completer<List<MarkdownStreamEvent>>();

    await tester.pumpWidget(
      _chatArea(
        message: _aiMessage(
          parts: const <MessagePart>[
            MessagePart(
              partId: 'part-0',
              sequence: 0,
              kind: MessagePartKind.markdown,
              content: 'final persisted answer',
              toolCallId: null,
              toolName: null,
              attributes: <String, String>{},
            ),
          ],
          completedAt: 1,
        ),
        scrollController: scrollController,
        autoScrollToBottom: autoScrollToBottom,
        splitMarkdownContent: (content) {
          expect(content, 'final persisted answer');
          return persisted.future;
        },
      ),
    );

    expect(tester.element(_answerSurface), same(surface));
    expect(find.text('live answer'), findsOneWidget);
    expect(find.text('final persisted answer'), findsNothing);

    persisted.complete(await _splitMarkdownContent('final persisted answer'));
    await tester.pumpAndSettle();
    expect(tester.element(_answerSurface), same(surface));
    expect(find.text('live answer'), findsNothing);
    expect(find.text('final persisted answer'), findsOneWidget);
    expect(find.byType(StreamingCursor), findsNothing);
  });

  testWidgets('hides the scroll navigator after the scroll view detaches', (
    tester,
  ) async {
    final scrollController = ScrollController();
    final autoScrollToBottom = ValueNotifier<bool>(true);
    addTearDown(() {
      scrollController.dispose();
      autoScrollToBottom.dispose();
    });

    await tester.pumpWidget(
      _chatArea(
        message: _aiMessage(
          parts: const <MessagePart>[
            MessagePart(
              partId: 'part-0',
              sequence: 0,
              kind: MessagePartKind.markdown,
              content: 'response',
              toolCallId: null,
              toolName: null,
              attributes: <String, String>{},
            ),
          ],
          completedAt: 1,
        ),
        isLoading: false,
        scrollController: scrollController,
        autoScrollToBottom: autoScrollToBottom,
      ),
    );

    await tester.pumpAndSettle();
    final scrollableContext = tester.element(find.byType(Scrollable).first);
    final metrics = FixedScrollMetrics(
      minScrollExtent: 0,
      maxScrollExtent: 100,
      pixels: 20,
      viewportDimension: 100,
      axisDirection: AxisDirection.down,
      devicePixelRatio: 1,
    );
    UserScrollNotification(
      metrics: metrics,
      context: scrollableContext,
      direction: ScrollDirection.forward,
    ).dispatch(scrollableContext);
    UserScrollNotification(
      metrics: metrics,
      context: scrollableContext,
      direction: ScrollDirection.idle,
    ).dispatch(scrollableContext);

    await tester.pumpWidget(
      _chatArea(
        isLoading: false,
        scrollController: scrollController,
        autoScrollToBottom: autoScrollToBottom,
      ),
    );
    expect(scrollController.hasClients, isFalse);

    await tester.pump(const Duration(milliseconds: 1201));

    expect(tester.takeException(), isNull);
  });

  for (final kind in [PointerDeviceKind.touch, PointerDeviceKind.trackpad]) {
    testWidgets('pauses live bottom follow while a $kind drag is active', (
      tester,
    ) async {
      final scrollController = ScrollController();
      final autoScrollToBottom = ValueNotifier<bool>(true);
      addTearDown(() {
        scrollController.dispose();
        autoScrollToBottom.dispose();
      });

      Widget chatArea(String content, {double bottomContentInset = 0}) {
        return _chatArea(
          message: _aiMessage(
            parts: <MessagePart>[
              MessagePart(
                partId: 'part-0',
                sequence: 0,
                kind: MessagePartKind.markdown,
                content: content,
                toolCallId: null,
                toolName: null,
                attributes: <String, String>{},
              ),
            ],
            stream: const Stream.empty(),
          ),
          isLoading: false,
          scrollController: scrollController,
          autoScrollToBottom: autoScrollToBottom,
          onAutoScrollToBottomChanged: (value) =>
              autoScrollToBottom.value = value,
          bottomContentInset: bottomContentInset,
        );
      }

      await tester.pumpWidget(chatArea('start', bottomContentInset: 800));
      await tester.pump();

      final gesture = await tester.startGesture(
        tester.getCenter(find.byType(Scrollable).first),
        kind: kind,
      );
      await tester.pumpWidget(chatArea('updated', bottomContentInset: 1600));
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 120));

      final maxScrollExtent = scrollController.position.maxScrollExtent;
      final pausedOffset = scrollController.offset;
      expect(maxScrollExtent - pausedOffset, greaterThan(80));
      await tester.pump(const Duration(milliseconds: 120));
      expect(scrollController.offset, pausedOffset);

      // Contact alone must not turn off following, but the same gesture must
      // take over immediately once the user pans, without lifting and retrying.
      expect(autoScrollToBottom.value, isTrue);
      await gesture.moveBy(const Offset(0, -120));
      await tester.pump();
      await gesture.moveBy(const Offset(0, -120));
      await tester.pump();
      expect(scrollController.offset, greaterThan(pausedOffset));
      expect(autoScrollToBottom.value, isFalse);
      await gesture.up();
      await tester.pumpWidget(const SizedBox());
    });
  }
}

/// Read the tickers reported by Flutter's single and multi ticker providers.
Iterable<Ticker> _stateTickers(State<StatefulWidget> state) sync* {
  for (final property in state.toDiagnosticsNode().getProperties()) {
    final value = property.value;
    if (value is Ticker) yield value;
    if (value is Set<Ticker>) yield* value;
  }
}

/// Measure before the asynchronous splitter returns. The regular rows share
/// one placeholder height, while the last row omits its trailing spacing.
int _pendingTailCapacity(WidgetTester tester) {
  final viewport = tester.getSize(find.byType(CustomScrollView)).height;
  final heights = tester
      .renderObjectList<RenderChatMessageExtentBox>(
        find.byType(ChatMessageExtentBox, skipOffstage: false),
      )
      .map((row) => row.size.height)
      .toList()
    ..sort();
  final regularHeight = heights[heights.length ~/ 2];
  expect(regularHeight, greaterThan(0));
  // One visible screen, one prefetched screen and the separate tail row.
  return (2 * viewport / regularHeight).ceil() + 1;
}

void _expectOnlyTailParsed(
  List<String> parsed,
  List<ChatUiMessage> messages,
  int capacity, {
  required int limit,
}) {
  expect(capacity, lessThan(messages.length));
  final tail = messages
      .skip(messages.length - capacity)
      .where((row) => row.contentStream == null)
      .map((row) => row.parts.single.content)
      .toSet();
  // Bound the measured window independently of placeholder layout changes.
  // Count all work, including rows discarded before paint and duplicate reads.
  expect(parsed, isNotEmpty);
  expect(parsed.length, lessThanOrEqualTo(limit));
  expect(parsed.length, lessThanOrEqualTo(tail.length));
  expect(parsed.toSet(), hasLength(parsed.length));
  expect(parsed, everyElement(isIn(tail)));
}

/// A resize is debounced by a timer, even when no frames are scheduled.
Future<void> _settleNavigationViewport(WidgetTester tester) async {
  await tester.pump(const Duration(milliseconds: 120));
  await tester.pumpAndSettle();
}

Future<void> _tapScrollToBottom(WidgetTester tester) async {
  final navigator = find.byType(ChatScrollNavigator);
  final l10n = AppLocalizations.of(tester.element(navigator))!;
  final button = find.descendant(
    of: navigator,
    matching: find.byTooltip(l10n.chatScrollToBottom),
  );
  expect(button, findsOneWidget);
  await tester.tap(button);
}

/// Pumps the renderer through stream delivery, throttled flush, and readiness frames.
Future<void> _pumpRenderBoundary(WidgetTester tester) async {
  for (var index = 0; index < 3; index += 1) {
    await tester.pump();
    await tester.pump(markdownStreamRenderInterval);
  }
  await tester.pump();
}

/// Hosts a generated chat flow subscription and renders the latest AI message.
class _GeneratedFlowRendererHarness extends StatefulWidget {
  const _GeneratedFlowRendererHarness({
    required this.bridge,
    required this.rendererState,
  });

  final _ScriptedGeneratedChatBridge bridge;
  final StreamMarkdownRendererState rendererState;

  @override
  State<_GeneratedFlowRendererHarness> createState() =>
      _GeneratedFlowRendererHarnessState();
}

/// Drives the structured renderer from generated chat flow snapshots.
class _GeneratedFlowRendererHarnessState
    extends State<_GeneratedFlowRendererHarness> {
  StreamSubscription<List<ChatUiMessage>>? _messagesSubscription;
  List<ChatUiMessage> _messages = const <ChatUiMessage>[];

  @override
  void initState() {
    super.initState();
    final chat = GeneratedCoreProxyClients(widget.bridge).chatRuntimeHolderMain;
    _messagesSubscription = chat.chatMessagesFlow(chatId: 'chat').listen((
      messages,
    ) {
      setState(() {
        _messages = messages;
      });
    });
  }

  @override
  void dispose() {
    unawaited(_messagesSubscription?.cancel());
    widget.bridge.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final message = _messages.isEmpty ? null : _messages.last;
    return MaterialApp(
      localizationsDelegates: AppLocalizations.localizationsDelegates,
      supportedLocales: AppLocalizations.supportedLocales,
      home: Scaffold(
        body: message == null
            ? const SizedBox.shrink()
            : StreamingStructuredMessageRenderer(
                parts: message.parts,
                contentStream: message.contentStream,
                isComplete: message.completedAt > 0,
                textColor: Colors.black,
                backgroundColor: Colors.white,
                showThinkingProcess: true,
                nodeGrouper: const ThinkToolsXmlNodeGrouper(
                  showThinkingProcess: true,
                ),
                streamState: widget.rendererState,
                rendererId: 'generated-flow-${message.timestamp}',
                splitMarkdownContent: _splitMarkdownContent,
              ),
      ),
    );
  }
}

/// Emits generated proxy events in the same order as routed chat streaming.
class _ScriptedGeneratedChatBridge extends OperitRuntimeBridge {
  String instruction = 'Switch instruction';
  Map<String, dynamic>? switchEdit;
  bool deletedSwitch = false;
  bool deferMessageProjections = false;
  Duration messageProjectionDelay = Duration.zero;
  final delayedProjections =
      <({Object? message, Completer<Uint8List> result})>[];

  /// Completes a selected history projection independently of response order.
  void completeMessageProjection(int index) {
    final request = delayedProjections[index];
    request.result.complete(encodeCoreLink({'Ok': request.message}));
  }

  final StreamController<CoreEvent> _chatEvents =
      StreamController<CoreEvent>.broadcast(sync: true);
  final Map<String, StreamController<CoreEvent>> _streamEventsById =
      <String, StreamController<CoreEvent>>{};
  final Map<String, CoreWatchRequest> _streamRequestsById =
      <String, CoreWatchRequest>{};
  final List<String> openedStreamIds = <String>[];
  final imageReads =
      <({String path, String? directory, String? sourceNode})>[];
  final remoteImageUrls = <String>[];
  CoreWatchRequest? _chatWatchRequest;

  /// Releases all test-owned stream controllers.
  void dispose() {
    unawaited(_chatEvents.close());
    for (final controller in _streamEventsById.values) {
      unawaited(controller.close());
    }
  }

  /// Handles the generated projection, file service and plugin catalog calls.
  @override
  Future<Uint8List> callBytes(CoreCallRequest request) async {
    switch (request.methodName) {
      case 'chatSwitchInstruction':
        expect(((request.args as Map)['message'] as Map)['timestamp'], 42);
        return encodeCoreLink({'Ok': instruction});
      case 'updateMessage':
      case 'deleteMessage':
        final args = request.args as Map;
        expect(args['chatId'], 'chat');
        expect(args['messageTimestamp'], 42);
        if (request.methodName == 'updateMessage') {
          switchEdit =
              jsonDecode(args['editedContent'] as String)
                  as Map<String, dynamic>;
          if (switchEdit!['instruction'] case final String text) {
            instruction = text;
          }
          return encodeCoreLink({'Ok': true});
        }
        deletedSwitch = true;
        return encodeCoreLink({'Ok': null});
      case 'projectMessagesForDisplay':
        if (deferMessageProjections) {
          final result = Completer<Uint8List>();
          delayedProjections.add((
            message: (request.args as Map)['messages'],
            result: result,
          ));
          return result.future;
        }
        if (messageProjectionDelay != Duration.zero) {
          await Future<void>.delayed(messageProjectionDelay);
        }
        return encodeCoreLink({'Ok': (request.args as Map)['messages']});
      case 'readFileBytes':
        final args = request.args as Map;
        expect(args['localOnly'], isTrue);
        expect(args['preferLocal'], isTrue);
        imageReads.add((
          path: args['path'] as String,
          directory: args['directory'] as String?,
          sourceNode: args['sourceNode'] as String?,
        ));
        const png =
            'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAAAXNSR0IArs4c6QAAAARnQU1BAACxjwv8YQUAAAAJcEhZcwAADsMAAA7DAcdvqGQAAAANSURBVBhXY2Bg+P8fAAMCAf/Jsq3uAAAAAElFTkSuQmCC';
        return encodeCoreLink({'Ok': base64Decode(png)});
      case 'getToolPkgNavigationEntries':
      case 'getToolPkgUiRoutes':
      case 'getToolPkgChatMessageMenuItems':
        return encodeCoreLink({'Ok': const <Object?>[]});
      default:
        throw UnimplementedError();
    }
  }

  /// Rejects client-owned streams because this harness only exercises watches.
  @override
  Future<CorePushSink> push(CorePushRequest request) {
    throw UnimplementedError();
  }

  /// Rejects one-shot snapshots because this harness only exercises streams.
  @override
  Future<CoreEvent> watchSnapshot(CoreWatchRequest request) {
    throw UnimplementedError();
  }

  /// Opens the generated chat flow or one embedded Markdown stream.
  @override
  Stream<CoreEvent> watchStream(CoreWatchRequest request) {
    switch (request.propertyName) {
      case 'messageTransformRevisionFlow':
        return Stream.value(_rawGeneratedEvent(request, 'Snapshot', 0));
      case 'imageBytes':
        // An unresolved relative source fails until the chat directory arrives.
        remoteImageUrls.add((request.args as Map)['url'] as String);
        return Stream.value(
          _rawGeneratedEvent(request, 'Changed', {
            'bytes': Uint8List(0),
            'displayUrl': null,
            'error': 'Relative image has no directory context',
          }),
        );
      case 'chatMessagesFlow':
        _chatWatchRequest = request;
        return _chatEvents.stream;
      case 'openCoreStream':
        final streamId = _streamIdFromRequest(request);
        final controller = StreamController<CoreEvent>.broadcast(sync: true);
        _streamEventsById[streamId] = controller;
        _streamRequestsById[streamId] = request;
        openedStreamIds.add(streamId);
        return controller.stream;
      default:
        throw StateError('Unexpected watch property ${request.propertyName}');
    }
  }

  /// Emits a complete chatMessagesFlow snapshot through the generated decoder.
  void emitChatSnapshot(List<Object?> messages) {
    _chatEvents.add(_chatEvent('Snapshot', messages));
  }

  /// Emits one chatMessagesFlow delta through the generated decoder.
  void emitChatDelta(Object? delta) {
    _chatEvents.add(_chatEvent('Delta', delta));
  }

  /// Emits one Markdown stream event through an opened embedded stream.
  void emitMarkdownEvent(String streamId, MarkdownStreamEvent event) {
    final controller = _requiredStreamController(streamId);
    controller.add(_streamEvent(streamId, 'Changed', event.toJson()));
  }

  /// Completes one opened embedded Markdown stream.
  void completeMarkdownStream(String streamId) {
    final controller = _requiredStreamController(streamId);
    controller.add(_streamEvent(streamId, 'Completed', null));
    unawaited(controller.close());
  }

  /// Returns the generated chat flow event for the active subscription.
  CoreEvent _chatEvent(String kind, Object? value) {
    final request = _chatWatchRequest;
    if (request == null) {
      throw StateError('chatMessagesFlow was not opened');
    }
    return _rawGeneratedEvent(request, kind, value);
  }

  /// Returns the generated embedded stream event for one opened stream.
  CoreEvent _streamEvent(String streamId, String kind, Object? value) {
    final request = _streamRequestsById[streamId];
    if (request == null) {
      throw StateError('Embedded stream was not opened: $streamId');
    }
    return _rawGeneratedEvent(request, kind, value);
  }

  /// Returns the controller backing one opened embedded stream.
  StreamController<CoreEvent> _requiredStreamController(String streamId) {
    final controller = _streamEventsById[streamId];
    if (controller == null) {
      throw StateError('Embedded stream controller missing: $streamId');
    }
    return controller;
  }
}

/// Builds a direct structured renderer harness with a caller-owned stream state.
Widget _streamingStructuredRendererHarness({
  required List<MessagePart> parts,
  required Stream<Object>? contentStream,
  required StreamMarkdownRendererState streamState,
  bool isComplete = false,
}) {
  return MaterialApp(
    localizationsDelegates: AppLocalizations.localizationsDelegates,
    supportedLocales: AppLocalizations.supportedLocales,
    home: Scaffold(
      body: StreamingStructuredMessageRenderer(
        parts: parts,
        contentStream: contentStream,
        isComplete: isComplete,
        textColor: Colors.black,
        backgroundColor: Colors.white,
        showThinkingProcess: true,
        nodeGrouper: const ThinkToolsXmlNodeGrouper(showThinkingProcess: true),
        streamState: streamState,
        rendererId: 'direct-generated-flow',
        splitMarkdownContent: _splitMarkdownContent,
      ),
    ),
  );
}

_ScriptedGeneratedChatBridge? _defaultChatBridge;

/// Reuses one runtime transport during each test, matching a mounted application's client ownership.
_ScriptedGeneratedChatBridge _testChatBridge() {
  if (_defaultChatBridge == null) {
    final bridge = _ScriptedGeneratedChatBridge();
    _defaultChatBridge = bridge;
    addTearDown(() {
      bridge.dispose();
      _defaultChatBridge = null;
    });
  }
  return _defaultChatBridge!;
}

/// Builds a minimal themed transcript around one active AI message.
Widget _chatArea({
  String currentChatId = 'chat',
  String? fileDirectory,
  _ScriptedGeneratedChatBridge? bridge,
  ChatUiMessage? message,
  List<ChatUiMessage>? messages,
  required ScrollController scrollController,
  required ValueNotifier<bool> autoScrollToBottom,
  bool isLoading = true,
  bool hasOlderDisplayHistory = false,
  bool hasNewerDisplayHistory = false,
  bool isLoadingDisplayWindow = false,
  double bottomContentInset = 0,
  ValueChanged<bool>? onAutoScrollToBottomChanged,
  Widget Function(Widget)? bodyBuilder,
  bool wrapInApp = true,
  ThemePreferenceSnapshot? themeSnapshot,
  MarkdownContentSplitter splitMarkdownContent = _splitMarkdownContent,
  RevealMessageForLocator? onRevealMessageForLocator,
  LoadMessageLocatorEntries? loadLocatorEntries,
  Future<void> Function()? onShowLatestDisplayWindow,
  Future<void> Function()? onLoadOlderDisplayWindow,
  Future<void> Function()? onLoadNewerDisplayWindow,
}) {
  final owner = bridge ?? _testChatBridge();
  final clients = GeneratedCoreProxyClients(owner);
  final chatArea = ChatArea(
    messages:
        messages ??
        (message == null ? const <ChatUiMessage>[] : <ChatUiMessage>[message]),
    isLoading: isLoading,
    errorMessage: null,
    scrollController: scrollController,
    currentChatId: currentChatId,
    fileDirectory: fileDirectory,
    identityAvatarUri: null,
    clients: clients,
    packageManager: clients.application.packageManager(),
    autoScrollToBottomListenable: autoScrollToBottom,
    hasOlderDisplayHistory: hasOlderDisplayHistory,
    hasNewerDisplayHistory: hasNewerDisplayHistory,
    isLoadingDisplayWindow: isLoadingDisplayWindow,
    loadLocatorEntries:
        loadLocatorEntries ??
        (_, _) async => [
          for (final row
              in messages ?? (message == null ? <ChatUiMessage>[] : [message]))
            ChatMessageLocatorPreview(
              messageIndex: row.timestamp,
              timestamp: row.timestamp,
              sender: row.sender,
              displayName: '',
              previewContent: '',
              contentLength: 0,
              displayMode: 'NORMAL',
              isFavorite: row.isFavorite,
            ),
        ],
    onRevealMessageForLocator:
        onRevealMessageForLocator ?? (timestamp) async => false,
    onAutoScrollToBottomChanged: onAutoScrollToBottomChanged ?? (_) {},
    onLoadOlderDisplayWindow: onLoadOlderDisplayWindow ?? () async {},
    onLoadNewerDisplayWindow: onLoadNewerDisplayWindow ?? () async {},
    onShowLatestDisplayWindow: onShowLatestDisplayWindow ?? () async {},
    onToggleFavoriteMessage: (timestamp, isFavorite) async {},
    onDeleteMessage: (timestamp) async {},
    onDeleteMessagesFrom: (timestamp) async => true,
    onDeleteMessageVariant: (timestamp, variantIndex) async {},
    onSelectMessageVariant: (timestamp, selectedVariantIndex) async {},
    onRollbackToMessage: (_) {},
    onSelectMessageToEdit: (message) {},
    onRegenerateMessage: (timestamp) async {},
    onInsertSummary: (_) {},
    onCreateBranch: (timestamp) async {},
    onReplyToMessage: (_) {},
    onPlayVoice: (message) async {},
    onToggleMultiSelectMode: (_) {},
    onToggleMessageSelection: (_) {},
    onRefreshRequested: () async {},
    bottomContentInset: bottomContentInset,
    splitMarkdownContent: splitMarkdownContent,
  );
  final body = bodyBuilder?.call(chatArea) ?? chatArea;
  return wrapInApp ? _chatTestApp(body, themeSnapshot: themeSnapshot) : body;
}

Widget _chatTestApp(Widget body, {ThemePreferenceSnapshot? themeSnapshot}) {
  return OperitTheme(
    initialThemePreferenceSnapshot:
        themeSnapshot ?? UserPreferencesManager.defaultThemePreferenceSnapshot,
    initialThemeIsReady: false,
    unconfiguredChildEnabled: true,
    hostInteractionHostsEnabled: false,
    child: Scaffold(body: body),
  );
}

/// Rebuilds only the transcript so the inherited scroll configuration stays
/// mounted when the owner publishes a new controller or history window.
Future<ValueNotifier<Widget>> _mountTranscript(
  WidgetTester tester,
  Widget initial, {
  ThemePreferenceSnapshot? themeSnapshot,
}) async {
  final transcript = ValueNotifier(initial);
  addTearDown(transcript.dispose);
  await tester.pumpWidget(
    _chatTestApp(
      ValueListenableBuilder<Widget>(
        valueListenable: transcript,
        builder: (context, body, _) => body,
      ),
      themeSnapshot: themeSnapshot,
    ),
  );
  return transcript;
}

/// Reads the stream id from one generated openCoreStream request.
String _streamIdFromRequest(CoreWatchRequest request) {
  final args = request.args;
  if (args is! Map) {
    throw StateError('openCoreStream args must be a map');
  }
  final streamId = args['streamId'];
  if (streamId is! String || streamId.isEmpty) {
    throw StateError('openCoreStream args must include streamId');
  }
  return streamId;
}

/// Creates one raw generated watch event with encoded Link payload bytes.
CoreEvent _rawGeneratedEvent(
  CoreWatchRequest request,
  String kind,
  Object? value,
) {
  return CoreEvent.raw(
    requestId: request.requestId,
    target: request.target,
    propertyName: request.propertyName,
    kind: kind,
    valueBytes: encodeCoreLink(value),
    decodeValue: (bytes) => decodeCoreLink<Object?>(bytes),
  );
}

/// Builds a complete ChatMessage Link map for generated proxy decoding.
Map<String, Object?> _chatMessageLinkValue({
  required Object? contentStream,
  List<Object?> parts = const <Object?>[],
  int completedAt = 0,
}) {
  return <String, Object?>{
    'sender': 'ai',
    'parts': parts,
    'timestamp': 1,
    'roleName': 'assistant',
    'selectedVariantIndex': 0,
    'variantCount': 1,
    'provider': 'test',
    'modelName': 'test',
    'inputTokens': 0,
    'outputTokens': 0,
    'cachedInputTokens': 0,
    'sentAt': 0,
    'outputDurationMs': 0,
    'waitDurationMs': 0,
    'completedAt': completedAt,
    'displayMode': 'NORMAL',
    'isFavorite': false,
    'contentStream': contentStream,
    'pluginExtensions': <String, Object?>{},
  };
}

/// Builds a Markdown MessagePart Link map for generated proxy decoding.
Map<String, Object?> _messagePartLinkValue(String content) {
  return <String, Object?>{
    'partId': 'part-0',
    'sequence': 0,
    'kind': 'markdown',
    'content': content,
    'toolCallId': null,
    'toolName': null,
    'attributes': <String, Object?>{},
  };
}

/// Builds one embedded stream descriptor in the standard Link wire shape.
Map<String, Object?> _streamDescriptorLinkValue(String streamId) {
  return <String, Object?>{
    r'$coreStream': <String, Object?>{
      'streamId': streamId,
      'target': r'$core.stream.open',
      'propertyName': 'openCoreStream',
      'args': <String, Object?>{'streamId': streamId},
    },
  };
}

/// Routes Core's semantic delta and its Markdown events to the same part.
void _emitLiveText(
  void Function(MarkdownStreamEvent) send,
  String text, {
  bool append = false,
}) {
  const partId = 'part-0';
  send(
    _messageEvent(
      AiResponseEvent.textDelta(
        partId: partId,
        kind: MessagePartKind.markdown,
        text: text,
      ),
    ),
  );
  _emitPartEvents(send, partId, [
    if (!append) ...[_markdownReset(), _markdownBlockStart()],
    MarkdownStreamEvent(chatId: partId, eventType: 'chunk', value: text),
    _markdownBlockChunk(text),
  ]);
}

MarkdownStreamEvent _messageEvent(AiResponseEvent event) => MarkdownStreamEvent(
  chatId: 'chat',
  eventType: 'messageEvent',
  value: jsonEncode(event.toJson()),
);

/// A part-local completion ends its parser without ending the whole response.
void _emitMarkdownPart(
  void Function(MarkdownStreamEvent) send,
  MessagePart part,
  Iterable<MarkdownStreamEvent> events,
) {
  send(_messageEvent(AiResponseEvent.partValue(value: part)));
  _emitPartEvents(send, part.partId, events);
}

void _emitPartEvents(
  void Function(MarkdownStreamEvent) send,
  String partId,
  Iterable<MarkdownStreamEvent> events,
) {
  for (final event in events) {
    send(
      MarkdownStreamEvent.fromJson({...event.toJson(), 'chatId': partId}),
    );
  }
}

Finder get _answerSurface => find.byKey(const ValueKey<String>('part-0'));

/// Reads the renderer that owns the part, including text replayed after a rebuild.
String _renderedMarkdownText(WidgetTester tester) {
  final state = tester.widget<StreamMarkdownRenderer>(_answerSurface).state!;
  final buffer = StringBuffer();
  for (final node in state.renderNodes) {
    _appendRenderedMarkdownNodeText(buffer, node);
  }
  return buffer.toString();
}

/// Appends one Markdown node and its children to a plain text buffer.
void _appendRenderedMarkdownNodeText(
  StringBuffer buffer,
  MarkdownNodeStable node,
) {
  buffer.write(node.content);
  for (final child in node.children) {
    _appendRenderedMarkdownNodeText(buffer, child);
  }
}

/// Produces the same event boundary used by Core for one static Markdown block.
Future<List<MarkdownStreamEvent>> _splitMarkdownContent(String content) =>
    splitMarkdownEventFixture(content);

/// Creates a completed row with distinct content for height-cache regressions.
ChatUiMessage _heightTestMessage(int index, {int lines = 1}) {
  return _heightTestMessageWithContent(
    index,
    List.generate(lines, (line) => 'Height row $index line $line').join('\n'),
  );
}

/// Creates a completed height-test row with an explicit Markdown payload.
ChatUiMessage _heightTestMessageWithContent(int index, String content) {
  return _aiMessage(
    timestamp: 80000 + index,
    completedAt: 1,
    parts: [
      MessagePart(
        partId: 'height-part-$index',
        sequence: 0,
        kind: MessagePartKind.markdown,
        content: content,
        toolCallId: null,
        toolName: null,
        attributes: const {},
      ),
    ],
  );
}

/// Creates the active AI message used to verify transcript cursor ownership.
ChatUiMessage _aiMessage({
  required List<MessagePart> parts,
  Stream<MarkdownStreamEvent>? stream,
  int timestamp = 1,
  int completedAt = 0,
  int selectedVariantIndex = 0,
}) {
  return ChatMessage(
    pluginExtensions: const {},
    sender: 'ai',
    parts: parts,
    timestamp: timestamp,
    roleName: 'assistant',
    selectedVariantIndex: selectedVariantIndex,
    variantCount: selectedVariantIndex + 1,
    provider: 'test',
    modelName: 'test',
    inputTokens: 0,
    outputTokens: 0,
    cachedInputTokens: 0,
    sentAt: 0,
    outputDurationMs: 0,
    waitDurationMs: 0,
    completedAt: completedAt,
    displayMode: ChatMessageDisplayMode.normal,
    isFavorite: false,
    contentStream: stream,
  );
}

/// Creates a plain-text Markdown block start event for the live renderer.
MarkdownStreamEvent _markdownBlockStart({int blockId = 1}) {
  return MarkdownStreamEvent(
    chatId: 'chat',
    eventType: 'markdownBlockStart',
    value: null,
    id: null,
    blockId: blockId,
    inlineId: null,
    parentBlockId: null,
    nodeType: null,
    headerLevel: null,
    xml: null,
  );
}

/// Creates the boundary event for one complete Markdown stream snapshot.
MarkdownStreamEvent _markdownReset() {
  return const MarkdownStreamEvent(
    chatId: 'chat',
    eventType: 'reset',
    value: null,
    id: null,
    blockId: null,
    inlineId: null,
    parentBlockId: null,
    nodeType: null,
    headerLevel: null,
    xml: null,
  );
}

/// Creates a plain-text Markdown inline start event for the live renderer.
MarkdownStreamEvent _markdownInlineStart({
  required int blockId,
  required int inlineId,
}) {
  return MarkdownStreamEvent(
    chatId: 'chat',
    eventType: 'markdownInlineStart',
    value: null,
    id: null,
    blockId: blockId,
    inlineId: inlineId,
    parentBlockId: null,
    nodeType: null,
    headerLevel: null,
    xml: null,
  );
}

/// Creates a plain-text Markdown inline content event for the live renderer.
MarkdownStreamEvent _markdownInlineChunk({
  required int blockId,
  required int inlineId,
  required String value,
}) {
  return MarkdownStreamEvent(
    chatId: 'chat',
    eventType: 'markdownInlineChunk',
    value: value,
    id: null,
    blockId: blockId,
    inlineId: inlineId,
    parentBlockId: null,
    nodeType: null,
    headerLevel: null,
    xml: null,
  );
}

/// Creates a plain-text Markdown block content event for the live renderer.
MarkdownStreamEvent _markdownBlockChunk(String value) {
  return MarkdownStreamEvent(
    chatId: 'chat',
    eventType: 'markdownBlockChunk',
    value: value,
    id: null,
    blockId: 1,
    inlineId: null,
    parentBlockId: null,
    nodeType: null,
    headerLevel: null,
    xml: null,
  );
}

/// Creates the root completion event that closes one live Markdown response.
MarkdownStreamEvent _markdownCompleted() {
  return const MarkdownStreamEvent(
    chatId: 'chat',
    eventType: 'completed',
    value: null,
    id: null,
    blockId: null,
    inlineId: null,
    parentBlockId: null,
    nodeType: null,
    headerLevel: null,
    xml: null,
  );
}

/// Samples the real paint phase rather than post-frame controller corrections.
class _ScrollPositionPaintProbe extends CustomPainter {
  /// Records the observed position whenever the transcript is painted.
  _ScrollPositionPaintProbe(this.onPaint);

  final VoidCallback onPaint;

  /// Observes the frame after layout has finalized the viewport position.
  @override
  void paint(Canvas canvas, Size size) => onPaint();

  /// Samples every replacement of the probe.
  @override
  bool shouldRepaint(_ScrollPositionPaintProbe oldDelegate) => true;
}
