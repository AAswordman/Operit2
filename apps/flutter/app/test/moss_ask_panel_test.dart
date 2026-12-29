import 'dart:async';
import 'dart:convert';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:operit2/l10n/generated/app_localizations.dart';
import 'package:operit2/ui/features/moss/MossAskPanel.dart';

void main() {
  for (final width in [320.0, 1280.0]) {
    testWidgets('ASK at $width keeps custom drafts and submits exactly once', (tester) async {
      tester.view.devicePixelRatio = 1;
      tester.view.physicalSize = Size(width, 680);
      addTearDown(tester.view.resetDevicePixelRatio);
      addTearDown(tester.view.resetPhysicalSize);
      final sent = <String>[];
      final gate = Completer<void>();
      bool folded = false;
      await tester.pumpWidget(MaterialApp(
        locale: const Locale('zh'),
        localizationsDelegates: AppLocalizations.localizationsDelegates,
        supportedLocales: AppLocalizations.supportedLocales,
        home: Center(child: StatefulBuilder(builder: (_, update) => MossAskPanel(
          task: const {
            'title': '填写开源申请',
            'question': '请核对申请人信息。登录请在浏览器中完成。',
            'status': 'waiting_user',
            'fields': [
              {'label': '姓名'},
              {'label': '项目身份', 'options': ['Owner', 'Contributor']},
            ],
          },
          folded: folded,
          onCollapse: () => update(() => folded = !folded),
          onAnswer: (text) async { sent.add(text); await gate.future; },
        ))),
      ));
      await tester.pumpAndSettle();
      Future<void> tap(Finder f) async {
        await tester.ensureVisible(f);
        await tester.pumpAndSettle();
        await tester.tap(f);
        await tester.pumpAndSettle();
      }
      expect(find.byType(TextField), findsNothing);
      expect(find.byType(AlertDialog), findsNothing);
      await tap(find.text('下一题'));
      expect(find.text('姓名'), findsOneWidget);
      await tester.enterText(find.byType(EditableText), 'Kai');
      await tester.pump();
      await tap(find.text('下一题'));
      await tap(find.text('确认并继续'));
      expect(sent, isEmpty);
      await tap(find.text('Owner'));
      await tap(find.text('改为自定义填写'));
      await tester.enterText(find.byType(EditableText), 'Maintainer');
      await tester.pump();
      await tap(find.bySemanticsLabel('收起问题'));
      await tap(find.textContaining('ASK  ·'));
      await tap(find.text('上一题'));
      expect(tester.widget<EditableText>(find.byType(EditableText)).controller.text, 'Kai');
      await tap(find.text('下一题'));
      await tap(find.text('确认并继续'));
      await tap(find.text('正在发送…'));
      expect(jsonDecode(sent.single), ['Kai', 'Maintainer']);
      gate.complete();
      await tester.pumpWidget(const SizedBox.shrink());
      expect(tester.takeException(), isNull);
    });
  }
}
