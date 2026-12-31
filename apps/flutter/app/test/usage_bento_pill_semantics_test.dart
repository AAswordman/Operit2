import 'dart:ui' as ui;

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:operit2/ui/features/settings/data/UsageBentoComponents.dart';

void main() {
  testWidgets('action pills expose a button without changing passive pills', (
    tester,
  ) async {
    var taps = 0;
    String? chosen;
    await tester.pumpWidget(
      MaterialApp(
        home: Scaffold(
          body: Column(
            children: [
              BentoInteractivePill(
                label: 'Date range',
                icon: Icons.date_range_outlined,
                selected: true,
                onTap: () => taps++,
              ),
              const BentoInteractivePill(label: 'Source status'),
              PopupMenuButton<String>(
                onSelected: (value) => chosen = value,
                itemBuilder: (_) => const [
                  PopupMenuItem(value: 'all', child: Text('All devices')),
                ],
                child: const BentoInteractivePill(label: 'Device scope'),
              ),
            ],
          ),
        ),
      ),
    );
    await tester.pumpAndSettle();

    final action = find.semantics.byLabel('Date range');
    expect(action.evaluate(), hasLength(1));
    final data = action.evaluate().single.getSemanticsData();
    expect(data.flagsCollection.isButton, isTrue);
    expect(data.hasAction(ui.SemanticsAction.tap), isTrue);
    tester.semantics.tap(action);
    await tester.pumpAndSettle();
    expect(taps, 1);
    await tester.tap(find.text('Date range'));
    await tester.pumpAndSettle();
    expect(taps, 2);

    final passive = find.semantics.byLabel('Source status');
    expect(passive.evaluate(), hasLength(1));
    final passiveData = passive.evaluate().single.getSemanticsData();
    expect(passiveData.flagsCollection.isButton, isFalse);
    expect(passiveData.hasAction(ui.SemanticsAction.tap), isFalse);

    final menu = find.semantics.byLabel('Device scope');
    expect(menu.evaluate(), hasLength(1));
    expect(
      menu.evaluate().single.getSemanticsData().hasAction(
        ui.SemanticsAction.tap,
      ),
      isTrue,
    );
    tester.semantics.tap(menu);
    await tester.pumpAndSettle();
    await tester.tap(find.text('All devices'));
    await tester.pumpAndSettle();
    expect(chosen, 'all');
  });
}
