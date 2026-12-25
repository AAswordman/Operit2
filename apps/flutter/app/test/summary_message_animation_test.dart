import 'dart:async';
import 'dart:convert';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:operit2/core/proxy/generated/CoreProxyModels.g.dart';
import 'package:operit2/l10n/generated/app_localizations.dart';
import 'package:operit2/ui/features/chat/components/style/SummaryMessageComposable.dart';
import 'package:operit2/ui/features/chat/viewmodel/ChatViewModel.dart';

import 'support/markdown_event_fixture.dart';

void main() {
  testWidgets('live summary shows deltas and folds once after persistence', (
    tester,
  ) async {
    final output = StreamController<MarkdownStreamEvent>.broadcast();
    addTearDown(output.close);
    Widget conversation(ChatMessage message) => MaterialApp(
      locale: const Locale('en'),
      localizationsDelegates: AppLocalizations.localizationsDelegates,
      supportedLocales: AppLocalizations.supportedLocales,
      home: Scaffold(
        body: Column(
          children: [
            SummaryMessageComposable(
              message: message,
              onEdit: (_) {},
              splitMarkdownContent: splitMarkdownEventFixture,
            ),
          ],
        ),
      ),
    );
    final body = find.byKey(const ValueKey('summary-content'));
    await tester.pumpWidget(
      conversation(_summaryMessage(content: '', stream: output.stream)),
    );
    await tester.pump(const Duration(milliseconds: 240));
    expect(output.hasListener, isTrue);
    expect(find.byIcon(Icons.edit_outlined), findsNothing);
    final blocks = await splitMarkdownEventFixture('First');

    /// Simulate the semantic delta and its incremental Markdown projection.
    void emit(String text, {required bool first}) {
      output.add(
        MarkdownStreamEvent(
          chatId: 'summary-stream',
          eventType: 'messageEvent',
          value: jsonEncode(
            AiResponseEvent.textDelta(
              partId: 'part-0',
              kind: MessagePartKind.markdown,
              text: text,
            ).toJson(),
          ),
        ),
      );
      if (first) {
        output.add(
          const MarkdownStreamEvent(chatId: 'part-0', eventType: 'reset'),
        );
        output.add(
          MarkdownStreamEvent.fromJson({
            ...blocks.first.toJson(),
            'chatId': 'part-0',
          }),
        );
      }
      output.add(
        MarkdownStreamEvent.fromJson({
          ...blocks[1].toJson(),
          'chatId': 'part-0',
          'value': text,
        }),
      );
    }

    emit('First', first: true);
    await tester.pump();
    for (var i = 0; i < 10; i++) {
      await tester.pump(const Duration(milliseconds: 50));
    }
    expect(find.textContaining('First', findRichText: true), findsWidgets);
    emit(' line', first: false);
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 200));
    await tester.pump(const Duration(seconds: 1));
    expect(find.textContaining('First line', findRichText: true), findsWidgets);
    await tester.pumpWidget(
      conversation(_summaryMessage(content: 'First line')),
    );
    await tester.pump(const Duration(milliseconds: 600));
    expect(tester.getSize(body).height, greaterThan(0));
    await tester.pump(const Duration(milliseconds: 110));
    await tester.pump(const Duration(milliseconds: 180));
    expect(tester.getSize(body).height, 0);
    await tester.tap(find.byKey(const ValueKey('summary-toggle')));
    await tester.pumpAndSettle();
    await tester.pump(const Duration(seconds: 2));
    expect(find.text('First line', findRichText: true), findsOneWidget);
    expect(find.byIcon(Icons.edit_outlined), findsOneWidget);
  });

  for (final mountDelay in [Duration.zero, const Duration(seconds: 12)]) {
    testWidgets(
      'completed summary stays settled when mounted after $mountDelay',
      (tester) async {
        final message = _summaryMessage(
          content: List.filled(100, 'Saved summary content.').join(' '),
          timestamp: DateTime.now().subtract(mountDelay).millisecondsSinceEpoch,
        );
        Widget conversation({required bool showSummary}) => MaterialApp(
          locale: const Locale('en'),
          localizationsDelegates: AppLocalizations.localizationsDelegates,
          supportedLocales: AppLocalizations.supportedLocales,
          home: Scaffold(
            body: Column(
              children: [
                if (showSummary)
                  SummaryMessageComposable(
                    message: message,
                    splitMarkdownContent: splitMarkdownEventFixture,
                  ),
                const Text('Conversation has already continued.'),
              ],
            ),
          ),
        );
        await tester.pumpWidget(conversation(showSummary: false));
        await tester.pumpWidget(conversation(showSummary: true));
        final body = find.byKey(const ValueKey('summary-content'));
        final collapsedSize = tester.getSize(body);
        await tester.pump(const Duration(milliseconds: 250));
        expect(tester.getSize(body), collapsedSize);
        await tester.pump(const Duration(seconds: 3));
        expect(tester.getSize(body), collapsedSize);
        // A newly saved summary still opens on demand with its full content.
        await tester.tap(find.byKey(const ValueKey('summary-toggle')));
        await tester.pumpAndSettle();
        expect(tester.getSize(body).height, greaterThan(collapsedSize.height));
        expect(
          find.text(message.displayText, findRichText: true),
          findsOneWidget,
        );
        expect(tester.takeException(), isNull);
      },
    );
  }

  for (final fresh in [false, true]) {
    for (final content in ['', ' \n\t']) {
      testWidgets(
        'empty summary remains editable and deletable ($fresh, "$content")',
        (tester) async {
          var edited = false;
          var deleted = false;
          var message = _summaryMessage(
            content: content,
            timestamp: fresh ? DateTime.now().millisecondsSinceEpoch : 1,
          );
          await tester.pumpWidget(
            MaterialApp(
              locale: const Locale('en'),
              localizationsDelegates: AppLocalizations.localizationsDelegates,
              supportedLocales: AppLocalizations.supportedLocales,
              home: Scaffold(
                body: StatefulBuilder(
                  builder: (context, setState) => SummaryMessageComposable(
                    message: message,
                    onEdit: (value) {
                      expect(value, same(message));
                      edited = true;
                      setState(() {
                        message = _summaryMessage(
                          content: 'Manually edited summary.',
                          timestamp: message.timestamp,
                        );
                      });
                    },
                    onDelete: () => deleted = true,
                    splitMarkdownContent: splitMarkdownEventFixture,
                  ),
                ),
              ),
            ),
          );
          await tester.pumpAndSettle();
          await tester.tap(find.byKey(const ValueKey('summary-toggle')));
          await tester.pumpAndSettle();
          await tester.tap(find.byIcon(Icons.edit_outlined));
          await tester.pumpAndSettle();
          expect(edited, isTrue);
          expect(
            find.text('Manually edited summary.', findRichText: true),
            findsOneWidget,
          );
          await tester.pump(const Duration(seconds: 2));
          expect(
            find.byIcon(Icons.delete_outline).hitTestable(),
            findsOneWidget,
          );

          await tester.tap(find.byIcon(Icons.delete_outline));
          await tester.pumpAndSettle();
          expect(find.byType(AlertDialog), findsOneWidget);
          expect(deleted, isFalse);
          await tester.tap(find.widgetWithText(FilledButton, 'Delete'));
          await tester.pumpAndSettle();
          expect(deleted, isTrue);
          expect(tester.takeException(), isNull);
        },
      );
    }
  }

  for (final brightness in Brightness.values) {
    for (final width in [280.0, 640.0]) {
      for (final locale in [const Locale('zh'), const Locale('en')]) {
        testWidgets(
          'summary contracts without fading ($brightness, $width, $locale)',
          (tester) async {
            await tester.pumpWidget(
              MaterialApp(
                locale: locale,
                localizationsDelegates: AppLocalizations.localizationsDelegates,
                supportedLocales: AppLocalizations.supportedLocales,
                theme: ThemeData(brightness: brightness),
                home: Scaffold(
                  body: Align(
                    alignment: Alignment.topCenter,
                    child: ConstrainedBox(
                      constraints: BoxConstraints(maxWidth: width),
                      child: Column(
                        mainAxisSize: MainAxisSize.min,
                        crossAxisAlignment: CrossAxisAlignment.start,
                        children: [
                          SummaryMessageComposable(
                            message: _message,
                            onEdit: (_) {},
                            onDelete: () {},
                            splitMarkdownContent: splitMarkdownEventFixture,
                          ),
                          const SizedBox(
                            key: ValueKey('following-message'),
                            width: 100,
                            height: 40,
                          ),
                        ],
                      ),
                    ),
                  ),
                ),
              ),
            );
            await tester.pumpAndSettle();

            final summary = find.byType(SummaryMessageComposable);
            final body = find.byKey(const ValueKey('summary-content'));
            final toggle = find.byKey(const ValueKey('summary-toggle'));
            final collapsedSize = tester.getSize(body);
            final collapsedTop = tester.getTopLeft(summary).dy;
            final originalBody = tester.element(body);

            void expectOpaque() {
              expect(
                find.descendant(of: summary, matching: find.byType(Opacity)),
                findsNothing,
              );
              expect(
                find.descendant(
                  of: summary,
                  matching: find.byType(FadeTransition),
                ),
                findsNothing,
              );
              expect(tester.element(body), same(originalBody));
              expect(tester.getTopLeft(summary).dy, collapsedTop);
              expect(tester.getSize(summary).width, width);
              expect(
                tester
                    .getTopLeft(find.byKey(const ValueKey('following-message')))
                    .dy,
                closeTo(tester.getBottomLeft(summary).dy, 0.01),
              );
              expect(
                tester.getCenter(body).dx,
                closeTo(tester.getCenter(summary).dx, 0.01),
              );
              final rules = find.descendant(
                of: summary,
                matching: find.byType(Divider),
              );
              expect(rules, findsNWidgets(2));
              expect(
                tester.getTopLeft(rules.first).dx,
                tester.getTopLeft(summary).dx,
              );
              expect(
                tester.getTopRight(rules.last).dx,
                tester.getTopRight(summary).dx,
              );
              expect(
                tester.getSize(rules.first).width,
                tester.getSize(rules.last).width,
              );
              expect(tester.takeException(), isNull);
            }

            await tester.tap(toggle);
            await tester.pump();
            expect(tester.getSize(body), collapsedSize);
            await tester.pump(const Duration(milliseconds: 64));
            final openingSize = tester.getSize(body);
            expect(openingSize.height, greaterThan(collapsedSize.height));
            expect(
              openingSize.width,
              greaterThanOrEqualTo(collapsedSize.width),
            );
            expectOpaque();
            await tester.pump(const Duration(milliseconds: 136));
            await tester.pumpAndSettle();
            final expandedSize = tester.getSize(body);
            expect(openingSize.height, lessThan(expandedSize.height));
            expect(expandedSize.width, closeTo(width - 20, 0.01));
            expectOpaque();

            expect(find.byIcon(Icons.keyboard_arrow_up), findsNothing);
            expect(find.byIcon(Icons.schedule_rounded), findsOneWidget);
            final actionIcons = [
              Icons.content_copy_rounded,
              Icons.edit_outlined,
              Icons.delete_outline,
            ].map(find.byIcon).toList();
            expect(
              tester.getTopRight(body).dx -
                  tester.getTopRight(actionIcons.last).dx,
              closeTo(9.5, 0.01),
            );
            expect(
              tester.getCenter(actionIcons.first).dy,
              greaterThan(
                tester
                    .getBottomLeft(
                      find.text(_message.displayText, findRichText: true),
                    )
                    .dy,
              ),
            );
            for (var i = 1; i < actionIcons.length; i++) {
              expect(
                tester.getCenter(actionIcons[i]).dx -
                    tester.getCenter(actionIcons[i - 1]).dx,
                closeTo(36, 0.01),
              );
              expect(
                tester.getCenter(actionIcons[i]).dy,
                closeTo(tester.getCenter(actionIcons.first).dy, 0.01),
              );
            }

            await tester.tap(toggle);
            await tester.pump();
            expect(tester.getSize(body), expandedSize);
            await tester.pump(const Duration(milliseconds: 48));
            final closingSize = tester.getSize(body);
            expect(
              closingSize.height,
              inExclusiveRange(collapsedSize.height, expandedSize.height),
            );
            // The contraction should be fast immediately, then ease into the label.
            expect(
              expandedSize.height - closingSize.height,
              greaterThan((expandedSize.height - collapsedSize.height) / 2),
            );
            if (collapsedSize.width < expandedSize.width) {
              expect(
                closingSize.width,
                inExclusiveRange(collapsedSize.width, expandedSize.width),
              );
            }
            expectOpaque();
            await tester.pump(const Duration(milliseconds: 96));
            final beforeEnd = tester.getSize(body);
            await tester.pump(const Duration(milliseconds: 16));
            final afterEnd = tester.getSize(body);
            expect(afterEnd.width, closeTo(collapsedSize.width, 0.01));
            expect(afterEnd.height, closeTo(collapsedSize.height, 0.01));
            expect(beforeEnd.height, closeTo(afterEnd.height, 1));
            expect(beforeEnd.width, closeTo(afterEnd.width, 1));
            expectOpaque();
            await tester.pumpAndSettle();
          },
        );
      }
    }
  }
}

final _message = _summaryMessage();

/// Creates saved summaries with explicit content and identity for interaction tests.
ChatMessage _summaryMessage({
  Stream<MarkdownStreamEvent>? stream,
  String content = 'Summary content.',
  int timestamp = 1,
}) => ChatMessage(
  pluginExtensions: const {},
  sender: 'summary',
  parts: [
    MessagePart(
      partId: 'summary',
      sequence: 0,
      kind: MessagePartKind.markdown,
      content: content,
      toolCallId: null,
      toolName: null,
      attributes: {},
    ),
  ],
  timestamp: timestamp,
  roleName: 'assistant',
  selectedVariantIndex: 0,
  variantCount: 1,
  provider: 'test',
  modelName: 'test',
  inputTokens: 8300,
  outputTokens: 2800,
  cachedInputTokens: 0,
  sentAt: 0,
  outputDurationMs: 0,
  waitDurationMs: 7000,
  completedAt: stream == null ? 1 : 0,
  displayMode: ChatMessageDisplayMode.normal,
  isFavorite: false,
  contentStream: stream,
);
