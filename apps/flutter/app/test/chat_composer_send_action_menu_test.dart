import 'dart:ui' as ui;
import 'package:operit2/ui/features/chat/components/style/bubble/BubbleSurface.dart';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:operit2/data/preferences/UserPreferencesManager.dart';
import 'package:operit2/core/proxy/generated/CoreProxyModels.g.dart'
    as core_proxy;
import 'package:operit2/l10n/generated/app_localizations.dart';
import 'package:operit2/ui/features/chat/components/style/input/common/ChatComposerSendActionMenu.dart';
import 'package:operit2/ui/features/chat/components/style/input/common/ChatPendingMessageQueuePanel.dart';
import 'package:operit2/ui/features/chat/components/style/input/common/PendingQueueMessageItem.dart';
import 'package:operit2/ui/features/chat/components/style/input/common/ChatWaitingMessages.dart';
import 'package:operit2/ui/theme/OperitTheme.dart';

void main() {
  testWidgets('faded user bubbles withdraw only the long-pressed item', (
    tester,
  ) async {
    final withdrawn = <int>[];
    await tester.pumpWidget(
      OperitTheme(
        initialThemePreferenceSnapshot:
            UserPreferencesManager.defaultThemePreferenceSnapshot,
        initialThemeIsReady: false,
        unconfiguredChildEnabled: true,
        hostInteractionHostsEnabled: false,
        child: MaterialApp(
          locale: const Locale('zh'),
          localizationsDelegates: AppLocalizations.localizationsDelegates,
          supportedLocales: AppLocalizations.supportedLocales,
          home: Scaffold(
            body: ChatWaitingMessages(
              messages: const [
                PendingQueueMessageItem(id: 7, text: 'first'),
                PendingQueueMessageItem(id: 9, text: 'second'),
              ],
              onWithdraw: withdrawn.add,
            ),
          ),
        ),
      ),
    );
    expect(find.textContaining('长按撤回'), findsNothing);
    final surface = find.ancestor(
      of: find.text('second', findRichText: true),
      matching: find.byType(BubbleSurface),
    );
    final scheme = Theme.of(tester.element(surface)).colorScheme;
    expect(
      tester.widget<BubbleSurface>(surface).color,
      scheme.primaryContainer,
    );
    expect(
      tester
          .widget<Opacity>(
            find.ancestor(of: surface, matching: find.byType(Opacity)).first,
          )
          .opacity,
      .65,
    );
    await tester.tap(find.byKey(const ValueKey('chat.waiting.9')));
    expect(withdrawn, isEmpty);
    await tester.longPress(find.byKey(const ValueKey('chat.waiting.7')));
    expect(withdrawn, [7]);
  });

  testWidgets('busy send highlights are exclusive and browsing sends nothing', (
    tester,
  ) async {
    final actions = <ChatComposerSendAction>[];
    await tester.pumpWidget(
      MaterialApp(
        locale: const Locale('zh'),
        localizationsDelegates: AppLocalizations.localizationsDelegates,
        supportedLocales: AppLocalizations.supportedLocales,
        home: Scaffold(
          body: Center(
            child: ChatComposerSendActionMenu(onAction: actions.add),
          ),
        ),
      ),
    );
    final trigger = find.byKey(const ValueKey('chat.send-options'));
    final labels = ['加入队列', '引导当前对话', '等待发送'];
    final alternatives = [
      for (final title in labels) find.semantics.byLabel(title),
    ];
    void check(int? current) {
      for (final (i, option) in alternatives.indexed) {
        expect(option, findsOne);
        final data = option.evaluate().single.getSemanticsData();
        expect(data.role, ui.SemanticsRole.menuItem);
        expect(data.label, labels[i]);
        expect(data.value, isEmpty);
        expect(data.tooltip, isEmpty);
        expect(data.hint, isEmpty);
        expect(data.hasAction(ui.SemanticsAction.tap), isTrue);
        expect(data.hasAction(ui.SemanticsAction.customAction), isFalse);
        expect(
          data.flagsCollection.isSelected,
          current == i ? ui.Tristate.isTrue : ui.Tristate.isFalse,
        );
      }
    }

    await tester.tap(trigger);
    await tester.pumpAndSettle();
    check(null);
    expect(find.textContaining('不打断当前任务'), findsOneWidget);
    expect(find.textContaining('工具执行完毕'), findsOneWidget);
    final id = alternatives[1].evaluate().single.id;
    tester.semantics.performAction(
      alternatives[1],
      ui.SemanticsAction.didGainAccessibilityFocus,
    );
    await tester.pumpAndSettle();
    check(1);
    expect(alternatives[1].evaluate().single.id, id);
    tester.semantics.performAction(
      alternatives[2],
      ui.SemanticsAction.didGainAccessibilityFocus,
    );
    tester.semantics.performAction(
      alternatives[1],
      ui.SemanticsAction.didLoseAccessibilityFocus,
    );
    await tester.pumpAndSettle();
    check(2);
    expect(actions, isEmpty);
    tester.semantics.performAction(
      alternatives[2],
      ui.SemanticsAction.didLoseAccessibilityFocus,
    );
    await tester.pumpAndSettle();
    check(null);
    expect(actions, isEmpty);
    await tester.tapAt(const Offset(2, 2));
    await tester.pumpAndSettle();
    expect(actions, isEmpty);
    for (final (i, action) in ChatComposerSendAction.values.indexed) {
      await tester.tap(trigger);
      await tester.pumpAndSettle();
      check(null);
      tester.semantics.performAction(
        alternatives[i],
        ui.SemanticsAction.didGainAccessibilityFocus,
      );
      await tester.pumpAndSettle();
      check(i);
      expect(actions, isEmpty);
      tester.semantics.tap(alternatives[i]);
      await tester.pumpAndSettle();
      expect(actions, [action]);
      actions.clear();
    }
    expect(tester.takeException(), isNull);
  });

  testWidgets('busy draft menu exposes all three explicit delivery choices', (
    tester,
  ) async {
    final actions = <ChatComposerSendAction>[];
    await tester.pumpWidget(
      MaterialApp(
        locale: const Locale('en'),
        localizationsDelegates: AppLocalizations.localizationsDelegates,
        supportedLocales: AppLocalizations.supportedLocales,
        home: Scaffold(
          body: Center(
            child: ChatComposerSendActionMenu(onAction: actions.add),
          ),
        ),
      ),
    );

    for (final action in ChatComposerSendAction.values) {
      await tester.tap(find.byKey(const ValueKey('chat.send-options')));
      await tester.pumpAndSettle();
      expect(find.text('Queue message'), findsOneWidget);
      expect(find.text('Guide current conversation'), findsOneWidget);
      expect(find.text('Send after tools'), findsOneWidget);
      await tester.tap(
        find.byKey(ValueKey('chat.send-option.${_actionKey(action)}')),
      );
      await tester.pumpAndSettle();
      expect(actions.single, action);
      actions.clear();
    }
    expect(tester.takeException(), isNull);
  });

  testWidgets('queued message keeps edit, send and delete without fork', (
    tester,
  ) async {
    final actions = <String>[];
    await tester.pumpWidget(
      OperitTheme(
        initialThemePreferenceSnapshot:
            UserPreferencesManager.defaultThemePreferenceSnapshot,
        initialThemeIsReady: false,
        unconfiguredChildEnabled: true,
        hostInteractionHostsEnabled: false,
        child: Scaffold(
          body: ChatPendingMessageQueuePanel(
            queuedMessages: const <PendingQueueMessageItem>[
              PendingQueueMessageItem(
                id: 7,
                text: 'Adjust the current plan',
                attachments: [],
              ),
            ],
            expanded: true,
            onExpandedChange: (_) {},
            onDeleteMessage: (id) => actions.add('delete:$id'),
            onEditMessage: (id) => actions.add('edit:$id'),
            onSendMessage: (id) => actions.add('send:$id'),
          ),
        ),
      ),
    );

    await tester.tap(find.byIcon(Icons.edit_note_rounded));
    expect(find.byIcon(Icons.call_split_rounded), findsNothing);
    final send = find.byIcon(Icons.arrow_upward_rounded);
    final close = find.byIcon(Icons.close_rounded);
    expect(tester.getCenter(close).dx - tester.getCenter(send).dx, 46);
    await tester.tap(find.byIcon(Icons.arrow_upward_rounded));
    await tester.tap(find.byIcon(Icons.close_rounded));
    expect(actions, <String>['edit:7', 'send:7', 'delete:7']);
    expect(tester.takeException(), isNull);
  });

  testWidgets(
    'queued item shows an attachment count only when attachments exist',
    (tester) async {
      Widget panel(List<PendingQueueMessageItem> items) => OperitTheme(
        initialThemePreferenceSnapshot:
            UserPreferencesManager.defaultThemePreferenceSnapshot,
        initialThemeIsReady: false,
        unconfiguredChildEnabled: true,
        hostInteractionHostsEnabled: false,
        child: Scaffold(
          body: ChatPendingMessageQueuePanel(
            queuedMessages: items,
            expanded: true,
            onExpandedChange: (_) {},
            onDeleteMessage: (_) {},
            onEditMessage: (_) {},
            onSendMessage: (_) {},
          ),
        ),
      );

      await tester.pumpWidget(
        panel(const <PendingQueueMessageItem>[
          PendingQueueMessageItem(id: 1, text: 'text only', attachments: []),
        ]),
      );
      expect(find.byIcon(Icons.attach_file_rounded), findsNothing);

      await tester.pumpWidget(
        panel(<PendingQueueMessageItem>[
          PendingQueueMessageItem(
            id: 2,
            text: 'with images',
            attachments: <core_proxy.AttachmentInfo>[
              core_proxy.AttachmentInfo(
                filePath: '/tmp/a.png',
                vfsPath: null,
                nodeId: null,
                fileName: 'a.png',
                mimeType: 'image/png',
                fileSize: 3,
                content: '',
              ),
              core_proxy.AttachmentInfo(
                filePath: '/tmp/b.png',
                vfsPath: null,
                nodeId: null,
                fileName: 'b.png',
                mimeType: 'image/png',
                fileSize: 4,
                content: '',
              ),
            ],
          ),
        ]),
      );
      expect(find.byIcon(Icons.attach_file_rounded), findsOneWidget);
      expect(find.text('2'), findsOneWidget);
      expect(tester.takeException(), isNull);
    },
  );
}

String _actionKey(ChatComposerSendAction action) {
  return switch (action) {
    ChatComposerSendAction.queue => 'queue',
    ChatComposerSendAction.guide => 'guide',
    ChatComposerSendAction.waitForTool => 'wait-for-tool',
  };
}
