import 'support/markdown_event_fixture.dart';
import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:operit2/core/proxy/generated/CoreProxyModels.g.dart';
import 'package:operit2/data/preferences/UserPreferencesManager.dart';
import 'package:operit2/l10n/generated/app_localizations.dart';
import 'package:operit2/ui/common/ChatAvatarImage.dart';
import 'package:operit2/ui/common/ChatAvatarScope.dart';
import 'package:operit2/ui/features/chat/components/style/bubble/BubbleAvatar.dart';
import 'package:operit2/ui/common/ChatResponsePresentation.dart';
import 'package:operit2/ui/features/chat/components/part/StructuredMessagePartRenderer.dart';
import 'package:operit2/ui/features/chat/components/ChatMessageSlotHost.dart';
import 'package:operit2/ui/features/chat/viewmodel/ChatViewModel.dart';
import 'package:operit2/ui/features/chat/components/style/ThemedChatMessage.dart';
import 'package:operit2/ui/features/chat/components/style/bubble/BubbleAiMessageComposable.dart';
import 'package:operit2/ui/theme/OperitTheme.dart';

/// Exercises generic native response delivery through the actual production message renderer.
void main() {
  for (final style in ['cursor', 'bubble']) {
    testWidgets('$style exposes only delivered bubbles in the chat', (
      tester,
    ) async {
      final original = message(
        ['First', 'Second'],
        bubblesOnly: true,
        structural: [
          part('reasoning', kind: MessagePartKind.thinking),
          part('call', kind: MessagePartKind.toolCall),
          part('result', kind: MessagePartKind.toolResult),
          part('progress', kind: MessagePartKind.status),
        ],
      );
      await pumpMessage(tester, original, style);
      await tester.pumpAndSettle();
      expect(find.byKey(const ValueKey('response-structure')), findsNothing);
      expect(find.text('First', findRichText: true), findsOneWidget);
      expect(find.text('Second', findRichText: true), findsOneWidget);
      expect(
        find.textContaining('canonical', findRichText: true),
        findsNothing,
      );
      expect(original.copySourceText, 'First\nSecond');
      expect(pluginMessageState(original)['parts'], [
        part('First').toJson(),
        part('Second').toJson(),
      ]);
      expect(original.parts, hasLength(5));
      expect(original.editableText, contains('<think>reasoning</think>'));
      expect(original.editableText, contains('canonical'));
      await tester.pumpWidget(const SizedBox.shrink());
    });
  }
  testWidgets('empty delivery exposes its source only after completion', (
    tester,
  ) async {
    await pumpMessage(
      tester,
      message([], pending: true, bubblesOnly: true),
      'bubble',
    );
    expect(find.text('查看原始回复'), findsNothing);
    await pumpMessage(tester, message([], bubblesOnly: true), 'bubble');
    expect(find.textContaining('canonical', findRichText: true), findsNothing);
    await tester.tap(find.text('查看原始回复'));
    await tester.pumpAndSettle();
    expect(
      tester.widget<SelectableText>(find.byType(SelectableText)).data,
      contains('canonical'),
    );
  });
  test('bubblesOnly defaults to false and rejects non-boolean values', () {
    final original = message(['First']);
    expect(readChatResponsePresentation(original)!.bubblesOnly, isFalse);
    final extension =
        original.pluginExtensions[responsePresentationExtension] as Map;
    extension['bubblesOnly'] = false;
    expect(readChatResponsePresentation(original)!.bubblesOnly, isFalse);
    extension['bubblesOnly'] = 'true';
    expect(() => readChatResponsePresentation(original), throwsFormatException);
  });
  testWidgets('current frames follow the author across saved and split replies', (
    tester,
  ) async {
    const photo =
        'data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVQIHWP4z8DwHwAFgAI/ScLbtAAAAABJRU5ErkJggg==';
    const frame = (
      uri:
          'data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII=',
      scale: 1.0,
      offsetX: 0.0,
      offsetY: 0.0,
    );
    const profile = ChatAvatarProfile(
      owner: 'example',
      userName: 'Alex',
      user: (uri: photo, frame: frame),
      participants: {
        'a': (uri: photo, frame: frame),
        'b': (uri: photo, frame: null),
      },
    );
    final reply = message(['First', 'Second']);
    final saved = {
      'example': {'participantId': 'a'},
      'host.chat.identity': {
        'title': 'Alice',
        'avatarUri': 'old-composite.image',
      },
    };
    final history = ChatMessage.fromJson({
      ...reply.toJson(),
      'pluginExtensions': saved,
    });
    final images = find.byType(ChatAvatarImage);
    await pumpMessage(tester, history, 'bubble', profile: profile);
    expect(
      tester
          .widgetList<ChatAvatarImage>(images)
          .map((image) => image.avatarUri),
      [photo, frame.uri],
    );
    final slot = tester.getRect(find.byType(BubbleAvatar));
    expect(tester.getRect(images.first), slot);
    expect(tester.getRect(images.last).center, slot.center);
    expect(tester.getSize(images.last).width, slot.width * 1.25);
    final split = ChatMessage.fromJson({
      ...reply.toJson(),
      'pluginExtensions': {...reply.pluginExtensions, ...saved},
    });
    await pumpMessage(tester, split, 'bubble', profile: profile);
    expect(
      tester
          .widgetList<ChatAvatarImage>(images)
          .map((image) => image.avatarUri),
      [photo, frame.uri, photo, frame.uri],
    );
    await pumpMessage(
      tester,
      history,
      'bubble',
      profile: const ChatAvatarProfile(
        owner: 'example',
        participants: {'a': (uri: photo, frame: null)},
      ),
    );
    expect(tester.getRect(find.byType(BubbleAvatar)), slot);
    expect(tester.widget<ChatAvatarImage>(images).avatarUri, photo);
    final user = ChatMessage.fromJson({...history.toJson(), 'sender': 'user'});
    await pumpMessage(tester, user, 'bubble', profile: profile);
    expect(images, findsNWidgets(2));
    expect(
      find.descendant(
        of: find.byType(BubbleAvatar),
        matching: find.byType(ColoredBox),
      ),
      findsNothing,
    );
    expect(history.pluginExtensions, saved);
    await tester.pumpWidget(const SizedBox.shrink());
  });

  testWidgets('split bubbles show the card image instead of the default avatar', (
    tester,
  ) async {
    const current =
        'data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVQIHWP4z8DwHwAFgAI/ScLbtAAAAABJRU5ErkJggg==';
    final reply = message(['First', 'Second']);
    await pumpMessage(tester, reply, 'bubble', chatAvatarUri: current);
    await tester.pumpAndSettle();
    final avatars = find.byType(ChatAvatarImage);
    expect(
      tester
          .widgetList<ChatAvatarImage>(avatars)
          .map((image) => image.avatarUri),
      [current, current],
    );
    expect(
      find.image(const AssetImage('assets/images/operit_avatar.png')),
      findsNothing,
    );
    const saved =
        'data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII=';
    final other = ChatMessage.fromJson({
      ...reply.toJson(),
      'roleName': 'Bob',
      'pluginExtensions': {
        ...reply.pluginExtensions,
        'host.chat.identity': {'title': 'Bob', 'avatarUri': saved},
      },
    });
    await pumpMessage(tester, other, 'bubble', chatAvatarUri: current);
    expect(
      tester
          .widgetList<ChatAvatarImage>(avatars)
          .map((image) => image.avatarUri),
      [saved, saved],
    );
    await tester.pumpWidget(const SizedBox.shrink());
  });
  for (final style in ['cursor', 'bubble']) {
    testWidgets('$style renders switch labels without prompt snapshots', (
      tester,
    ) async {
      tester.view.physicalSize = const Size(520, 900);
      tester.view.devicePixelRatio = 2;
      addTearDown(tester.view.resetPhysicalSize);
      addTearDown(tester.view.resetDevicePixelRatio);
      final marker = ChatMessage.fromJson({
        ...message([]).toJson(),
        'sender': 'switch',
        'parts': [
          {...part('办公室电脑 · Windows').toJson(), 'partId': 'from'},
          {...part(' → ').toJson(), 'partId': 'direction', 'sequence': 1},
          {...part('随身手机 · Android').toJson(), 'partId': 'to', 'sequence': 2},
        ],
        'pluginExtensions': {
          'host.chat.switch': {'prompt': 'private source'},
          'host.chat.environment': {'prompt': 'private target'},
        },
      });
      await pumpMessage(tester, marker, style);
      expect(find.text('办公室电脑 · Windows'), findsOneWidget);
      expect(find.text('随身手机 · Android'), findsOneWidget);
      expect(find.byIcon(Icons.arrow_forward_rounded), findsOneWidget);
      expect(find.byType(Divider), findsNWidgets(2));
      expect(find.textContaining('private'), findsNothing);
      expect(tester.takeException(), isNull);
    });
    testWidgets(
      '$style renders independent bubbles without duplicating canonical output',
      (tester) async {
        await pumpMessage(
          tester,
          message(['第一句。', '   ', '第二句。']),
          style,
        );
        await tester.pumpAndSettle();
        expect(find.text('第一句。', findRichText: true), findsOneWidget);
        expect(find.text('第二句。', findRichText: true), findsOneWidget);
        expect(find.textContaining('canonical'), findsNothing);
        expect(
          find.byType(StreamingStructuredMessageRenderer),
          findsNWidgets(2),
        );
        if (style == 'bubble') {
          expect(find.byType(BubbleAiMessageComposable), findsNWidgets(2));
        }
        expect(tester.takeException(), isNull);
        await tester.pumpWidget(const SizedBox.shrink());
      },
    );
  }
  for (final style in ['cursor', 'bubble']) {
    testWidgets('$style treats empty assistant output as no output', (
      tester,
    ) async {
      for (final emptyMessage in [
        message([]),
        message([], includePresentation: false, canonicalContent: '   '),
      ]) {
        await pumpMessage(tester, emptyMessage, style);
        await tester.pumpAndSettle();
        expect(find.byType(StreamingStructuredMessageRenderer), findsNothing);
        expect(find.byType(BubbleAiMessageComposable), findsNothing);
        expect(tester.takeException(), isNull);
      }
      await tester.pumpWidget(const SizedBox.shrink());
    });
  }
  for (final style in ['cursor', 'bubble']) {
    for (final showThinking in [false, true]) {
      testWidgets(
        '$style only creates a thinking bubble when thinking is visible ($showThinking)',
        (tester) async {
          final thinking = part(
            'private reasoning',
            kind: MessagePartKind.thinking,
          );
          final original = message(['第一句。', '第二句。'], structural: [thinking]);
          await pumpMessage(
            tester,
            original,
            style,
            showThinking: showThinking,
          );
          await tester.pumpAndSettle();
          expect(
            find.byKey(const ValueKey('response-structure')),
            showThinking ? findsOneWidget : findsNothing,
          );
          expect(find.text('第一句。', findRichText: true), findsOneWidget);
          expect(find.text('第二句。', findRichText: true), findsOneWidget);
          if (style == 'bubble') {
            expect(
              find.byType(BubbleAiMessageComposable),
              findsNWidgets(showThinking ? 3 : 2),
            );
          }
          expect(original.parts.first, same(thinking));
          expect(tester.takeException(), isNull);
          await tester.pumpWidget(const SizedBox.shrink());
        },
      );
    }
  }
  testWidgets(
    'hidden thinking does not create a bubble before the first sentence',
    (tester) async {
      await pumpMessage(
        tester,
        message(
          [],
          pending: true,
          structural: [
            part('private reasoning', kind: MessagePartKind.thinking),
          ],
        ),
        'bubble',
        showThinking: false,
      );
      await tester.pumpAndSettle();
      expect(find.byKey(const ValueKey('response-structure')), findsNothing);
      expect(find.byType(BubbleAiMessageComposable), findsNothing);
      expect(tester.takeException(), isNull);
      await tester.pumpWidget(const SizedBox.shrink());
    },
  );
  testWidgets('hiding thinking preserves visible status content', (
    tester,
  ) async {
    await pumpMessage(
      tester,
      message(
        ['第一句。'],
        structural: [
          part('private reasoning', kind: MessagePartKind.thinking),
          part('visible status', kind: MessagePartKind.status),
        ],
      ),
      'bubble',
      showThinking: false,
    );
    await tester.pumpAndSettle();
    expect(find.byKey(const ValueKey('response-structure')), findsOneWidget);
    expect(find.text('visible status', findRichText: true), findsOneWidget);
    expect(find.byType(BubbleAiMessageComposable), findsNWidgets(2));
    final structure = tester.widget<BubbleAiMessageComposable>(
      find.byType(BubbleAiMessageComposable).first,
    );
    expect(structure.message.parts.map((part) => part.kind), [
      MessagePartKind.status,
    ]);
    expect(tester.takeException(), isNull);
    await tester.pumpWidget(const SizedBox.shrink());
  });
  testWidgets(
    'streamed delivery retains the first bubble and does not attach the original full-response stream',
    (tester) async {
      final source = StreamController<MarkdownStreamEvent>.broadcast();
      final thinking = part(
        'private reasoning',
        kind: MessagePartKind.thinking,
      );
      await pumpMessage(
        tester,
        message(
          ['第一句。'],
          pending: true,
          stream: source.stream,
          structural: [thinking],
        ),
        'bubble',
        showThinking: false,
      );
      await tester.pumpAndSettle();
      final first = tester.state(find.byType(BubbleAiMessageComposable).first);
      expect(source.hasListener, false);
      await pumpMessage(
        tester,
        message(['第一句。', '第二句。'], structural: [thinking]),
        'bubble',
        showThinking: false,
      );
      await tester.pumpAndSettle();
      expect(
        identical(
          first,
          tester.state(find.byType(BubbleAiMessageComposable).first),
        ),
        true,
      );
      expect(find.byType(BubbleAiMessageComposable), findsNWidgets(2));
      expect(tester.takeException(), isNull);
      await tester.pumpWidget(const SizedBox.shrink());
      await source.close();
    },
  );
  test(
    'saved native bubbles preserve original response history and account metrics once',
    () {
      final original = message(['第一句。', '第二句。']);
      final presentation = readChatResponsePresentation(original)!;
      final first = responseBubbleMessage(
        original,
        presentation.bubbles.first,
        includeMetrics: false,
      );
      final last = responseBubbleMessage(
        original,
        presentation.bubbles.last,
        includeMetrics: true,
      );
      expect(
        original.parts.single.content,
        'canonical model response with <emotion>happy</emotion>',
      );
      expect(first.outputTokens, 0);
      expect(last.outputTokens, original.outputTokens);
      expect(first.timestamp, original.timestamp);
      expect(
        first.pluginExtensions.containsKey(responsePresentationExtension),
        false,
      );
    },
  );
}

/// Creates a semantic part for canonical or presented response content.
MessagePart part(
  String content, {
  MessagePartKind kind = MessagePartKind.markdown,
}) => MessagePart(
  partId: content,
  sequence: 0,
  kind: kind,
  content: content,
  toolCallId: null,
  toolName: null,
  attributes: const {},
);

/// Supplies real canonical content separately from already delivered presentation bubbles.
ChatMessage message(
  List<String> bubbles, {
  bool pending = false,
  bool includePresentation = true,
  String canonicalContent =
      'canonical model response with <emotion>happy</emotion>',
  bool? bubblesOnly,
  List<MessagePart> structural = const [],
  Stream<MarkdownStreamEvent>? stream,
}) => ChatMessage(
  sender: 'ai',
  parts: [...structural, part(canonicalContent)],
  timestamp: 10,
  roleName: 'Alice',
  pluginExtensions: includePresentation
      ? {
          responsePresentationExtension: {
            'bubbles': bubbles.map((text) => [part(text).toJson()]).toList(),
            'pending': pending,
            if (bubblesOnly != null) 'bubblesOnly': bubblesOnly,
          },
        }
      : const <String, Object?>{},
  selectedVariantIndex: 0,
  variantCount: 1,
  provider: 'Provider',
  modelName: 'Model',
  inputTokens: 5,
  outputTokens: 10,
  cachedInputTokens: 0,
  sentAt: 0,
  outputDurationMs: 0,
  waitDurationMs: 0,
  completedAt: pending ? 0 : 100,
  displayMode: ChatMessageDisplayMode.normal,
  isFavorite: false,
  contentStream: stream,
);

/// Mounts the production renderer with actual theme and localization dependencies.
Future<void> pumpMessage(
  WidgetTester tester,
  ChatMessage message,
  String style, {
  bool showThinking = true,
  String? chatAvatarUri,
  ChatAvatarProfile profile = const ChatAvatarProfile(),
}) async {
  final snapshot = ThemePreferenceSnapshot.fromJson({
    ...UserPreferencesManager.defaultThemePreferenceSnapshot.toJson(),
    'userChatStyle': style,
    'aiChatStyle': style,
    'showThinkingProcess': showThinking,
    'bubbleShowAvatar': true,
    'showRoleName': false,
    'showModelName': false,
    'showModelProvider': false,
    'showMessageTokenStats': false,
    'showMessageTimingStats': false,
    'showMessageTimestamp': false,
  });
  await tester.pumpWidget(
    OperitTheme(
      initialThemePreferenceSnapshot: snapshot,
      initialThemeIsReady: false,
      unconfiguredChildEnabled: true,
      hostInteractionHostsEnabled: false,
      child: MaterialApp(
        locale: const Locale('zh'),
        localizationsDelegates: AppLocalizations.localizationsDelegates,
        supportedLocales: AppLocalizations.supportedLocales,
        home: Scaffold(
          body: ChatAvatarScope(
            profile: profile,
            child: Builder(
              builder: (context) => buildThemedChatMessage(
                snapshot: snapshot,
                colorScheme: Theme.of(context).colorScheme,
                message: message,
                chatAvatarUri: chatAvatarUri,
                enableDialogs: true,
                splitMarkdownContent: splitMarkdownEventFixture,
              ),
            ),
          ),
        ),
      ),
    ),
  );
}
