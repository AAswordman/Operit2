import 'dart:ui' as ui;

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:operit_ui/operit_ui.dart';

void main() {
  for (final flip in <bool>[false, true]) {
    for (final label in <String>['返回', '打开导航菜单']) {
      testWidgets('navigation $label (mirrored: $flip) has one named action', (
        tester,
      ) async {
        var taps = 0;
        await tester.pumpWidget(
          MaterialApp(
            home: Scaffold(
              body: ThemeTopBarChrome(
                title: const Text('Operit'),
                navigationIcon: label == '返回' ? Icons.arrow_back : Icons.menu,
                navigationTooltip: label,
                onNavigationPressed: () => taps++,
                contentColor: Colors.white,
                contentForeground: Colors.black,
                flipNavigationIcon: flip,
              ),
            ),
          ),
        );
        final button = find.byType(IconButton);
        final node = tester.getSemantics(button);
        final data = node.getSemanticsData();
        expect(data.label, label);
        expect(data.flagsCollection.isButton, isTrue);
        expect(data.hasAction(ui.SemanticsAction.tap), isTrue);
        expect(find.bySemanticsLabel(label), findsOneWidget);
        expect(find.byTooltip(label), findsOneWidget);
        expect(tester.getSize(button), const Size(48, 48));
        tester.semantics.tap(find.semantics.byLabel(label));
        await tester.pump();
        expect(taps, 1);
        await tester.tap(button);
        await tester.pump();
        expect(taps, 2);
      });
    }
  }

  testWidgets('disabled navigation remains named and noninteractive', (
    tester,
  ) async {
    await tester.pumpWidget(
      const MaterialApp(
        home: Scaffold(
          body: ThemeTopBarChrome(
            title: Text('Operit'),
            navigationIcon: Icons.menu,
            navigationTooltip: 'Open navigation menu',
            contentColor: Colors.white,
            contentForeground: Colors.black,
          ),
        ),
      ),
    );
    final data = tester
        .getSemantics(find.byType(IconButton))
        .getSemanticsData();
    expect(data.label, 'Open navigation menu');
    expect(data.hasAction(ui.SemanticsAction.tap), isFalse);
  });

  testWidgets('optional navigation tooltip stays optional', (tester) async {
    var taps = 0;
    await tester.pumpWidget(
      MaterialApp(
        home: Scaffold(
          body: ThemeTopBarChrome(
            title: const Text('Operit'),
            navigationIcon: Icons.menu,
            onNavigationPressed: () => taps++,
            contentColor: Colors.white,
            contentForeground: Colors.black,
          ),
        ),
      ),
    );
    final button = find.byType(IconButton);
    final data = tester.getSemantics(button).getSemanticsData();
    expect(data.label, isEmpty);
    expect(data.tooltip, isEmpty);
    expect(data.hasAction(ui.SemanticsAction.tap), isTrue);
    await tester.tap(button);
    expect(taps, 1);
  });
}
