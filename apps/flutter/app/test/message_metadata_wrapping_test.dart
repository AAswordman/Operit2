import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:operit2/core/proxy/generated/CoreProxyModels.g.dart';
import 'package:operit2/data/preferences/UserPreferencesManager.dart';
import 'package:operit2/l10n/generated/app_localizations.dart';
import 'package:operit2/ui/features/chat/components/style/MessageHeaderMetadata.dart';
import 'package:operit2/ui/features/chat/components/style/ThemedChatMessage.dart';
import 'package:operit2/ui/features/chat/components/style/bubble/BubbleAiMessageComposable.dart';
import 'package:operit2/ui/features/chat/components/style/bubble/BubbleStyleChatMessage.dart';
import 'package:operit2/ui/features/chat/components/style/cursor/CursorStyleChatMessage.dart';
import 'package:operit2/ui/features/moss/MossReplyActivity.dart';
import 'package:operit2/ui/features/moss/MossRequestEvidence.dart';
import 'package:operit2/ui/theme/OperitTheme.dart';

/// Keeps complete response metadata visible on narrow screens and at large fonts.
void main() {
  test(
    'MOSS bubbles keep details available independently of workspace style',
    () {
      final snapshot = ThemePreferenceSnapshot.fromJson({
        ...UserPreferencesManager.defaultThemePreferenceSnapshot.toJson(),
        'aiChatStyle': 'cursor',
        'showMessageTokenStats': false,
        'showMessageTimingStats': false,
        'showMessageTimestamp': false,
      });
      final message = metadataMessage(
        input: 35842,
        cached: 22912,
        output: 300,
        outputMs: 2000,
      );
      Widget row(bool moss) => buildThemedChatMessage(
        moss: moss,
        snapshot: snapshot,
        colorScheme: const ColorScheme.light(),
        message: message,
      );
      expect((row(true) as BubbleAiMessageComposable).moss, isTrue);
      expect(row(false), isA<CursorStyleChatMessage>());
      final details = formatMessageMetadataTooltip(
        message,
        snapshot,
        l10n: lookupAppLocalizations(const Locale('zh')),
        compactMoss: true,
        showDetails: true,
      );
      expect(details, contains('35842'));
      expect(details, contains('22912'));
      expect(details, contains('2.00s'));
      expect(formatMessageMetadataTooltip(message, snapshot), isEmpty);
    },
  );

  test('prepared text does not invent token, timing or speed measurements', () {
    final message = metadataMessage();
    final snapshot = ThemePreferenceSnapshot.fromJson({
      ...UserPreferencesManager.defaultThemePreferenceSnapshot.toJson(),
      'showMessageTokenStats': true,
      'showMessageTimingStats': true,
      'showMessageTimestamp': false,
    });
    expect(formatCompactTokenStats(message), isEmpty);
    expect(formatCompactTimingStats(message), isEmpty);
    expect(formatTokenSpeed(message), isEmpty);
    expect(formatMessageStatsText(message, snapshot), isEmpty);
    expect(formatMessageMetadataTooltip(message, snapshot), isEmpty);
    expect(
      formatMessageStatsText(message, snapshot, compactMoss: true),
      isEmpty,
    );
    expect(
      formatMessageMetadataTooltip(message, snapshot, compactMoss: true),
      isEmpty,
    );
  });
  test(
    'scheduled replies display delivery time while retaining preparation measurements',
    () {
      final due = DateTime(2026, 11, 20, 12).millisecondsSinceEpoch;
      final message = metadataMessage(timestamp: due, scheduled: true);
      expect(
        formatSmartMessageTimestamp(message, now: DateTime(2026, 11, 20, 13)),
        '12:00',
      );
      final snapshot = ThemePreferenceSnapshot.fromJson({
        ...UserPreferencesManager.defaultThemePreferenceSnapshot.toJson(),
        'showMessageTimestamp': true,
      });
      expect(
        formatMessageMetadataTooltip(message, snapshot),
        contains('2026-11-20 12:00:00'),
      );
    },
  );
  test('G17 handoff timing is not a model generation speed', () {
    final strings = lookupAppLocalizations(const Locale('zh'));
    final theme = ThemePreferenceSnapshot.fromJson({
      ...UserPreferencesManager.defaultThemePreferenceSnapshot.toJson(),
      'showMessageTokenStats': true,
      'showMessageTimingStats': true,
      'showMessageTimestamp': false,
    });
    final handoff = metadataMessage(
      input: 14038,
      cached: 4096,
      output: 249,
      waitMs: 8971,
      outputMs: 34693,
      turn: const {'status': 'background'},
      usage: const {
        'requestIndex': 1,
        'reason': 'tool_calls',
        'unattended': false,
        'durationMs': 10364,
        'firstBodyMs': null,
        'reportedUsage': {'totalInputTokens': 14038},
      },
    );
    final label = formatMessageStatsText(
      handoff,
      theme,
      l10n: strings,
      compactMoss: true,
    );
    expect(label, contains('本轮累计 ↑14k ↓249'));
    expect(label, contains('◷ 9.0s+34.7s'));
    expect(label, isNot(contains('后台累计')));
    expect(label, isNot(contains('t/s')));
    expect(formatTokenSpeed(handoff), isEmpty);
    final tooltip = formatMessageMetadataTooltip(
      handoff,
      theme,
      l10n: strings,
      compactMoss: true,
    );
    expect(tooltip, contains('首响应等待 8.97s'));
    expect(tooltip, contains('后续耗时 34.69s'));
    expect(tooltip, isNot(contains('t/s')));
    final old = metadataMessage(input: 14038, output: 249, outputMs: 34693);
    expect(
      formatMessageStatsText(old, theme, l10n: strings, compactMoss: true),
      isNot(contains('t/s')),
    );
    expect(formatTokenSpeed(old), '7.2 t/s');
    expect(
      formatMessageStatsText(old, theme, l10n: strings),
      contains('7.2 t/s'),
    );
  });

  test(
    'background counts do not borrow a missing report, worker or timing',
    () {
      final theme = ThemePreferenceSnapshot.fromJson({
        ...UserPreferencesManager.defaultThemePreferenceSnapshot.toJson(),
        'showMessageTokenStats': true,
        'showMessageTimingStats': false,
        'showMessageTimestamp': false,
      });
      String text(Map<String, Object?>? evidence) => formatMessageStatsText(
        metadataMessage(
          input: 777,
          output: 88,
          outputMs: 900,
          schedule: const {'taskId': 'private-task'},
          usage: evidence,
        ),
        theme,
        l10n: lookupAppLocalizations(const Locale('zh')),
        compactMoss: true,
      );
      final partial = text({
        'turn': {'input': 1500},
        'requestIndex': 2,
        'request': {'input': 555},
        'windowEstimate': 456,
        'nodeId': 'private-worker',
      });
      expect(partial, contains('后台累计 ↑1.5k ↓—'));
      expect(partial, contains('末次请求 #2 —'));
      expect(partial, contains('执行设备未知'));
      for (final invalid in ['777', '555', '456', 't/s', '本轮累计', 'private-']) {
        expect(partial, isNot(contains(invalid)));
      }
      final report = text({
        'requestIndex': 1,
        'reportedUsage': {'totalInputTokens': 0, 'outputTokens': 8},
      });
      expect(report, contains('后台累计 —'));
      expect(report, contains('末次请求 #1 ↑0 ↓8'));
      expect(text(null), contains('后台用量未知'));
      expect(text({..._background, 'unattended': false}), contains('来源不一致'));
    },
  );

  for (final style in ['cursor', 'bubble', 'bubble-wide']) {
    for (final enabled in [true, false]) {
      testWidgets('MOSS $style respects token stats=$enabled', (tester) async {
        final snapshot = ThemePreferenceSnapshot.fromJson({
          ...UserPreferencesManager.defaultThemePreferenceSnapshot.toJson(),
          'aiChatStyle': style == 'cursor' ? 'cursor' : 'bubble',
          'bubbleWideLayoutEnabled': style == 'bubble-wide',
          'showMessageTokenStats': enabled,
          'showMessageTimingStats': true,
          'showMessageTimestamp': false,
        });
        final message = metadataMessage(
          input: 35842,
          cached: 22912,
          output: 300,
          outputMs: 2000,
          usage: const {
            'requestIndex': 3,
            'reportedUsage': {'totalInputTokens': 14199},
            'request': {'input': 14700},
            'turn': {'input': 35842},
          },
        );
        await _mountMoss(tester, snapshot, message);
        final stats = find.textContaining('◷');
        expect(stats, findsOneWidget);
        final label = tester.widget<Text>(stats).data!;
        expect(label.contains('本轮累计 ↑35.8k ↓300'), enabled);
        expect(label.contains('末次请求 #3 ↑14.2k'), enabled);
        expect(label.contains('14.7k'), isFalse);
        expect(label.contains('缓存 22.9k 64%'), enabled);
        expect(label, isNot(contains('t/s')));
        expect(label, contains('◷ 0.0s+2.0s'));
        expect(
          tester.renderObject<RenderParagraph>(stats).didExceedMaxLines,
          isFalse,
        );
        final tooltip = formatMessageMetadataTooltip(
          message,
          snapshot,
          l10n: AppLocalizations.of(tester.element(stats))!,
          compactMoss: true,
        );
        expect(tooltip.contains('35842'), enabled);
        expect(tooltip.contains('未命中 12930'), enabled);
        expect(tooltip.contains('末次请求 #3 ↑14199'), enabled);
        expect(tooltip, isNot(contains('t/s')));
        expect(tooltip, contains('后续耗时'));
        expect(tester.takeException(), isNull);
        await tester.pumpWidget(const SizedBox.shrink());
      });
      testWidgets('320px · $style background result respects stats=$enabled', (
        tester,
      ) async {
        tester.view.devicePixelRatio = 1;
        tester.view.physicalSize = const Size(320, 720);
        addTearDown(tester.view.resetPhysicalSize);
        addTearDown(tester.view.resetDevicePixelRatio);
        final snapshot = ThemePreferenceSnapshot.fromJson({
          ...UserPreferencesManager.defaultThemePreferenceSnapshot.toJson(),
          'aiChatStyle': style == 'cursor' ? 'cursor' : 'bubble',
          'bubbleWideLayoutEnabled': style == 'bubble-wide',
          'showMessageTokenStats': enabled,
          'showMessageTimingStats': false,
          'showMessageTimestamp': false,
        });
        final message = metadataMessage(
          schedule: _schedule,
          usage: _background,
        );
        await _mountMoss(tester, snapshot, message);
        final metadata = find.textContaining('后台累计');
        expect(metadata, enabled ? findsOneWidget : findsNothing);
        expect(find.textContaining('本轮累计'), findsNothing);
        expect(find.textContaining('t/s'), findsNothing);
        expect(find.textContaining('private-'), findsNothing);
        final alias = mossUsageAlias('node', 'private-worker')!.substring(0, 8);
        if (enabled) {
          final text = tester.widget<Text>(metadata).data!;
          expect(text, contains('后台累计 ↑17.6k ↓178'));
          expect(text, contains('缓存 9.7k 55%'));
          expect(text, contains('末次请求 #2 ↑9k ↓90'));
          expect(text, contains('执行设备 $alias'));
          expect(
            tester.renderObject<RenderParagraph>(metadata).didExceedMaxLines,
            isFalse,
          );
        }
        final tooltip = formatMessageMetadataTooltip(
          message,
          snapshot,
          l10n: lookupAppLocalizations(const Locale('zh')),
          compactMoss: true,
        );
        expect(tooltip.contains('后台累计 ↑17611 ↓178'), enabled);
        expect(tooltip.contains('末次请求 #2 ↑8966 ↓90'), enabled);
        expect(tooltip.contains('未命中 7883'), enabled);
        expect(tooltip.contains('缓存 8576'), enabled);
        expect(tooltip.contains('执行设备 $alias'), enabled);
        expect(tooltip, isNot(contains('private-')));
        expect(tooltip, isNot(contains('t/s')));
        expect(tester.takeException(), isNull);
        await tester.pumpWidget(const SizedBox.shrink());
      });
    }
    for (final width in [280.0, 380.0]) {
      for (final textScale in [1.0, 1.6]) {
        testWidgets('$style wraps metadata at $width, scale=$textScale', (
          tester,
        ) async {
          final snapshot = ThemePreferenceSnapshot.fromJson({
            ...UserPreferencesManager.defaultThemePreferenceSnapshot.toJson(),
            'aiChatStyle': style == 'cursor' ? 'cursor' : 'bubble',
            'bubbleWideLayoutEnabled': style == 'bubble-wide',
            'showRoleName': true,
            'showModelName': true,
            'showModelProvider': true,
            'showMessageTokenStats': true,
            'showMessageTimingStats': true,
            'showMessageTimestamp': true,
          });
          final timestamp = DateTime(
            2026,
            10,
            7,
            14,
            20,
          ).millisecondsSinceEpoch;
          final message = ChatMessage(
            pluginExtensions: const {},
            sender: 'ai',
            parts: const [],
            timestamp: timestamp,
            roleName: '回复',
            selectedVariantIndex: 0,
            variantCount: 1,
            provider: 'OpenAI',
            modelName: 'gpt-6.1-sol',
            inputTokens: 29200,
            outputTokens: 251,
            cachedInputTokens: 14100,
            sentAt: timestamp,
            waitDurationMs: 8000,
            outputDurationMs: 10800,
            completedAt: timestamp + 18800,
            displayMode: ChatMessageDisplayMode.normal,
            isFavorite: false,
            contentStream: null,
          );
          expect(
            formatMessageStatsText(message, snapshot, compactMoss: true),
            contains('↑29.2k'),
          );
          await tester.pumpWidget(
            OperitTheme(
              initialThemePreferenceSnapshot: snapshot,
              initialThemeIsReady: false,
              unconfiguredChildEnabled: true,
              hostInteractionHostsEnabled: false,
              child: Builder(
                builder: (context) => MaterialApp(
                  locale: const Locale('zh'),
                  localizationsDelegates:
                      AppLocalizations.localizationsDelegates,
                  supportedLocales: AppLocalizations.supportedLocales,
                  home: Scaffold(
                    body: SingleChildScrollView(
                      child: Center(
                        child: SizedBox(
                          width: width,
                          child: Builder(
                            builder: (context) => MediaQuery(
                              data: MediaQuery.of(context).copyWith(
                                textScaler: TextScaler.linear(textScale),
                              ),
                              child: buildThemedChatMessage(
                                snapshot: snapshot,
                                colorScheme: Theme.of(context).colorScheme,
                                message: message,
                                enableDialogs: false,
                                splitMarkdownContent: (_) async => const [],
                              ),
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
          await tester.pumpAndSettle();

          final modelLabel = find.textContaining('Gpt 6.1 Sol · OpenAI');
          expect(modelLabel, findsOneWidget);
          final modelText = tester.widget<Text>(modelLabel);
          expect(modelText.maxLines, isNull);
          expect(modelText.overflow, isNot(TextOverflow.ellipsis));
          expect(modelText.softWrap, isTrue);
          expect(
            tester.renderObject<RenderParagraph>(modelLabel).didExceedMaxLines,
            isFalse,
          );

          final metadata = find.byWidgetPredicate(
            (widget) =>
                widget is Text && (widget.data?.contains('↑29.2k') ?? false),
          );
          expect(metadata, findsOneWidget);
          final text = tester.widget<Text>(metadata);
          final l10n = AppLocalizations.of(tester.element(metadata))!;
          expect(
            text.data,
            contains(formatMessageStatsText(message, snapshot, l10n: l10n)),
          );
          expect(text.data, contains('缓存 14.1k 48%'));
          expect(text.data, contains('23.2 t/s'));
          expect(text.data, contains('◷ 8.0s+10.8s'));
          expect(text.maxLines, isNull);
          expect(text.overflow, isNot(TextOverflow.ellipsis));
          expect(text.softWrap, isTrue);
          final paragraph = tester.renderObject<RenderParagraph>(metadata);
          expect(paragraph.didExceedMaxLines, isFalse);
          final boxes = paragraph.getBoxesForSelection(
            TextSelection(baseOffset: 0, extentOffset: text.data!.length),
          );
          expect(boxes.map((box) => box.top).toSet().length, greaterThan(1));
          expect(tester.takeException(), isNull);
          await tester.pumpWidget(const SizedBox.shrink());
        });
      }
    }
  }
}

const _schedule = <String, Object?>{
  'taskId': 'private-task',
  'worker': 'private-worker',
  'dueAt': 1000,
  'succeeded': true,
};

const _background = <String, Object?>{
  'taskId': 'private-task',
  'nodeId': 'private-worker',
  'dueAt': 1000,
  'unattended': true,
  'requestIndex': 2,
  'turn': {
    'input': 17611,
    'cachedInput': 9728,
    'uncachedInput': 7883,
    'output': 178,
  },
  'reportedUsage': {
    'totalInputTokens': 8966,
    'cachedInputTokens': 8576,
    'uncachedInputTokens': 390,
    'outputTokens': 90,
  },
};

Future<void> _mountMoss(
  WidgetTester tester,
  ThemePreferenceSnapshot snapshot,
  ChatMessage message,
) async {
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
          body: SingleChildScrollView(
            child: SizedBox(
              width: 280,
              child: Builder(
                builder: (context) => MediaQuery(
                  data: MediaQuery.of(
                    context,
                  ).copyWith(textScaler: const TextScaler.linear(1.6)),
                  child: MossReplyActivity(
                    label: '处理中',
                    child: Builder(
                      builder: (context) => buildThemedChatMessage(
                        snapshot: snapshot,
                        colorScheme: Theme.of(context).colorScheme,
                        message: message,
                        enableDialogs: false,
                        splitMarkdownContent: (_) async => const [],
                      ),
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
  await tester.pump();
  final bubble =
      snapshot.aiChatStyle == UserPreferencesManager.CHAT_STYLE_BUBBLE;
  expect(
    find.byType(bubble ? BubbleStyleChatMessage : CursorStyleChatMessage),
    findsOneWidget,
  );
  if (bubble) {
    final actual = OperitTheme.of(
      tester.element(find.byType(BubbleStyleChatMessage)),
    ).themePreferenceSnapshot;
    expect(actual.bubbleWideLayoutEnabled, snapshot.bubbleWideLayoutEnabled);
  }
}

/// Creates a completed text-only message with optional turn counters.
ChatMessage metadataMessage({
  int timestamp = 2000,
  bool scheduled = false,
  int input = 0,
  int cached = 0,
  int output = 0,
  int outputMs = 0,
  int waitMs = 0,
  Map<String, Object?>? usage,
  Map<String, Object?>? schedule,
  Map<String, Object?>? turn,
}) {
  return ChatMessage(
    sender: 'ai',
    parts: const [],
    timestamp: timestamp,
    roleName: '',
    pluginExtensions: {
      if (scheduled) 'host.chat.scheduled': {'preparedAt': 1000},
      'host.moss.usage': ?usage,
      'host.moss.schedule': ?schedule,
      'host.moss.turn': ?turn,
    },
    selectedVariantIndex: 0,
    variantCount: 1,
    provider: '',
    modelName: '',
    inputTokens: input,
    outputTokens: output,
    cachedInputTokens: cached,
    sentAt: 0,
    outputDurationMs: outputMs,
    waitDurationMs: waitMs,
    completedAt: 1000,
    displayMode: ChatMessageDisplayMode.normal,
    isFavorite: false,
    contentStream: null,
  );
}
