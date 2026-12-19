import 'dart:ui' show SemanticsAction, SemanticsActionEvent;

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:operit2/ui/features/settings/components/SettingsSatinControls.dart';

Widget _app(Widget child) => MaterialApp(
  home: Scaffold(
    body: Center(child: SizedBox(width: 360, child: child)),
  ),
);

void _perform(WidgetTester tester, Finder finder, SemanticsAction action) {
  tester.binding.performSemanticsAction(
    SemanticsActionEvent(
      type: action,
      viewId: tester.view.viewId,
      nodeId: tester.getSemantics(finder).id,
    ),
  );
}

void main() {
  testWidgets('standalone switch exposes its name, state and one action', (
    tester,
  ) async {
    final semantics = tester.ensureSemantics();
    var value = false;
    var writes = 0;
    await tester.pumpWidget(
      _app(
        StatefulBuilder(
          builder: (context, setState) {
            return SatinMiniSwitch(
              label: 'Background',
              value: value,
              onChanged: (next) => setState(() {
                value = next;
                writes++;
              }),
            );
          },
        ),
      ),
    );
    final target = find.bySemanticsLabel('Background');
    expect(target, findsOneWidget);
    expect(
      tester.getSemantics(target),
      matchesSemantics(
        label: 'Background',
        hasToggledState: true,
        isToggled: false,
        hasEnabledState: true,
        isEnabled: true,
        hasTapAction: true,
      ),
    );
    _perform(tester, target, SemanticsAction.tap);
    await tester.pumpAndSettle();
    expect(value, isTrue);
    expect(writes, 1);
    expect(tester.getSemantics(target), isSemantics(isToggled: true));
    await tester.pumpWidget(const SizedBox.shrink());
    semantics.dispose();
  });

  testWidgets('switch tile merges title and inner switch into one target', (
    tester,
  ) async {
    final semantics = tester.ensureSemantics();
    var value = true;
    var writes = 0;
    await tester.pumpWidget(
      _app(
        StatefulBuilder(
          builder: (context, setState) {
            return SatinSwitchTile(
              icon: Icons.notifications,
              title: 'Notifications',
              subtitle: 'Allow completion notices',
              value: value,
              onChanged: (next) => setState(() {
                value = next;
                writes++;
              }),
            );
          },
        ),
      ),
    );
    final target = find.bySemanticsLabel('Notifications');
    expect(target, findsOneWidget);
    final node = tester.getSemantics(target);
    expect(
      node,
      isSemantics(
        label: 'Notifications',
        hint: 'Allow completion notices',
        hasToggledState: true,
        isToggled: true,
        hasTapAction: true,
      ),
    );
    expect(node.childrenCount, 0);
    _perform(tester, target, SemanticsAction.tap);
    await tester.pumpAndSettle();
    expect(value, isFalse);
    expect(writes, 1);
    expect(tester.getSemantics(target), isSemantics(isToggled: false));
    await tester.tap(find.byType(SatinMiniSwitch));
    await tester.pumpAndSettle();
    expect(value, isTrue);
    expect(writes, 2);
    await tester.pumpWidget(const SizedBox.shrink());
    semantics.dispose();
  });

  testWidgets('segmented choices expose one mutually exclusive selection', (
    tester,
  ) async {
    final semantics = tester.ensureSemantics();
    var value = 'ask';
    var writes = 0;
    await tester.pumpWidget(
      _app(
        StatefulBuilder(
          builder: (context, setState) {
            return SatinSegmentedControl<String>(
              value: value,
              items: const [
                (value: 'ask', icon: Icons.help, label: 'Ask'),
                (value: 'allow', icon: Icons.check, label: 'Allow'),
              ],
              onChanged: (next) => setState(() {
                value = next;
                writes++;
              }),
            );
          },
        ),
      ),
    );
    final ask = find.bySemanticsLabel('Ask');
    final allow = find.bySemanticsLabel('Allow');
    expect(ask, findsOneWidget);
    expect(allow, findsOneWidget);
    expect(
      tester.getSemantics(ask),
      isSemantics(
        label: 'Ask',
        hasCheckedState: true,
        isChecked: true,
        isInMutuallyExclusiveGroup: true,
        hasTapAction: true,
      ),
    );
    expect(
      tester.getSemantics(allow),
      isSemantics(isChecked: false, isInMutuallyExclusiveGroup: true),
    );
    _perform(tester, allow, SemanticsAction.tap);
    await tester.pumpAndSettle();
    expect(value, 'allow');
    expect(writes, 1);
    expect(tester.getSemantics(ask), isSemantics(isChecked: false));
    expect(tester.getSemantics(allow), isSemantics(isChecked: true));
    await tester.pumpWidget(const SizedBox.shrink());
    semantics.dispose();
  });

  for (final step in [0.05, 1.0, 2.0, 100.0]) {
    testWidgets(
      'scrub semantic adjustment commits step $step and respects bounds',
      (tester) async {
        final semantics = tester.ensureSemantics();
        var value = step;
        final previews = <double>[];
        final commits = <double>[];
        String format(double value) => value.toStringAsFixed(2);
        await tester.pumpWidget(
          _app(
            StatefulBuilder(
              builder: (context, setState) {
                return SizedBox(
                  height: 40,
                  child: SatinScrubCapsule(
                    icon: Icons.format_size,
                    label: 'Scale',
                    valueText: format(value),
                    value: value,
                    min: 0,
                    max: step * 2,
                    semanticStep: step,
                    semanticValueFormatter: format,
                    isActiveValue: true,
                    onChanged: (next) => setState(() {
                      value = next;
                      previews.add(next);
                    }),
                    onChangeEnd: commits.add,
                  ),
                );
              },
            ),
          ),
        );
        final target = find.bySemanticsLabel('Scale');
        expect(target, findsOneWidget);
        expect(
          tester.getSemantics(target),
          matchesSemantics(
            label: 'Scale',
            value: format(step),
            increasedValue: format(step * 2),
            decreasedValue: format(0),
            isSlider: true,
            hasEnabledState: true,
            isEnabled: true,
            hasIncreaseAction: true,
            hasDecreaseAction: true,
          ),
        );
        expect(tester.getSemantics(target).childrenCount, 0);
        _perform(tester, target, SemanticsAction.increase);
        await tester.pumpAndSettle();
        expect(value, closeTo(step * 2, 0.000001));
        expect(previews, [step * 2]);
        expect(commits, [step * 2]);
        expect(
          tester.getSemantics(target),
          isSemantics(hasIncreaseAction: false),
        );
        _perform(tester, target, SemanticsAction.decrease);
        await tester.pumpAndSettle();
        _perform(tester, target, SemanticsAction.decrease);
        await tester.pumpAndSettle();
        expect(value, 0);
        expect(commits, [step * 2, step, 0]);
        expect(
          tester.getSemantics(target),
          isSemantics(hasDecreaseAction: false),
        );
        await tester.pumpWidget(const SizedBox.shrink());
        semantics.dispose();
      },
    );
  }

  testWidgets('disabled scrub has a value but no adjustment or touch actions', (
    tester,
  ) async {
    final semantics = tester.ensureSemantics();
    final writes = <double>[];
    await tester.pumpWidget(
      _app(
        SizedBox(
          height: 40,
          child: SatinScrubCapsule(
            icon: Icons.timer,
            label: 'Pause',
            valueText: 'Manual',
            value: 0,
            min: 0,
            max: 10,
            semanticStep: 1,
            semanticValueFormatter: (value) => '${value.round()} s',
            isActiveValue: false,
            enabled: false,
            onChanged: writes.add,
            onChangeEnd: writes.add,
          ),
        ),
      ),
    );
    final target = find.bySemanticsLabel('Pause');
    expect(
      tester.getSemantics(target),
      matchesSemantics(
        label: 'Pause',
        value: 'Manual',
        isSlider: true,
        hasEnabledState: true,
        isEnabled: false,
      ),
    );
    _perform(tester, target, SemanticsAction.increase);
    await tester.tap(find.byType(SatinScrubCapsule));
    await tester.pumpAndSettle();
    expect(writes, isEmpty);
    await tester.pumpWidget(const SizedBox.shrink());
    semantics.dispose();
  });
}
