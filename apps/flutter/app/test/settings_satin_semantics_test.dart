import 'dart:ui'
    show SemanticsAction, SemanticsActionEvent, SemanticsRole, Tristate;

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:operit2/ui/features/settings/components/SettingsSatinControls.dart';
import 'package:operit2/data/preferences/UserPreferencesManager.dart';
import 'package:operit2/ui/theme/OperitTheme.dart';

Widget _app(Widget child) => MaterialApp(
  home: Scaffold(
    body: Center(child: SizedBox(width: 360, child: child)),
  ),
);

// Glass surfaces need the same theme scope as the production settings route.
Widget _glassApp(Widget child) => OperitTheme(
  initialThemePreferenceSnapshot:
      UserPreferencesManager.defaultThemePreferenceSnapshot,
  initialThemeIsReady: false,
  unconfiguredChildEnabled: true,
  hostInteractionHostsEnabled: false,
  child: Scaffold(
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
  testWidgets('section headings keep actions separate and expose expansion', (
    tester,
  ) async {
    final semantics = tester.ensureSemantics();
    await tester.pumpWidget(
      _glassApp(
        Column(
          mainAxisSize: MainAxisSize.min,
          children: [
            SatinSectionCard(
              title: 'Basics',
              action: TextButton(onPressed: () {}, child: const Text('Reset')),
              children: [
                TextButton(
                  onPressed: () {},
                  child: const Text('Basic setting'),
                ),
              ],
            ),
            SatinCollapsibleSectionCard(
              title: 'Advanced',
              summaryChip: '2 options',
              action: TextButton(onPressed: () {}, child: const Text('Help')),
              children: [
                TextButton(
                  onPressed: () {},
                  child: const Text('Advanced setting'),
                ),
              ],
            ),
          ],
        ),
      ),
    );
    final basics = find.semantics.byLabel('Basics').evaluate().single;
    expect(basics.getSemanticsData().flagsCollection.isHeader, isTrue);
    final advanced = find.semantics.byPredicate(
      (node) =>
          node.getSemanticsData().flagsCollection.isHeader &&
          node.label.contains('Advanced'),
    );
    final heading = advanced.evaluate().single;
    final data = heading.getSemanticsData();
    expect(data.flagsCollection.isButton, isTrue);
    expect(data.flagsCollection.isExpanded, Tristate.isTrue);
    expect(data.hasAction(SemanticsAction.tap), isTrue);
    for (final label in [
      'Reset',
      'Help',
      'Basic setting',
      'Advanced setting',
    ]) {
      final node = find.semantics.byLabel(label).evaluate().single;
      expect(node.getSemanticsData().flagsCollection.isHeader, isFalse);
    }
    tester.binding.performSemanticsAction(
      SemanticsActionEvent(
        type: SemanticsAction.tap,
        viewId: tester.view.viewId,
        nodeId: heading.id,
      ),
    );
    await tester.pumpAndSettle();
    final collapsed = advanced.evaluate().single;
    expect(collapsed.id, heading.id);
    expect(
      collapsed.getSemanticsData().flagsCollection.isExpanded,
      Tristate.isFalse,
    );
    expect(find.semantics.byLabel('Advanced setting'), findsNothing);
    expect(find.semantics.byLabel('Help'), findsOneWidget);
    await tester.pumpWidget(const SizedBox.shrink());
    semantics.dispose();
  });

  testWidgets('satin modal names the existing route without adding a scope', (
    tester,
  ) async {
    final semantics = tester.ensureSemantics();
    late BuildContext host;
    await tester.pumpWidget(
      _glassApp(
        Builder(
          builder: (context) {
            host = context;
            return const Text('Settings page');
          },
        ),
      ),
    );
    final routes = find.semantics.byPredicate(
      (node) => node.getSemanticsData().flagsCollection.scopesRoute,
    );
    final initialRouteCount = routes.evaluate().length;
    final initialRouteId = routes.evaluate().single.id;
    final closed = showSatinModalDialog<void>(
      context: host,
      builder: (context) => SatinModalShell(
        semanticLabel: 'API key editor',
        width: 320,
        child: Column(
          mainAxisSize: MainAxisSize.min,
          children: [
            const Text('API key'),
            TextButton(
              onPressed: () => Navigator.of(context).pop(),
              child: const Text('Save key'),
            ),
          ],
        ),
      ),
    );
    await tester.pumpAndSettle();
    final dialog = find.semantics.byLabel('API key editor').evaluate().single;
    final data = dialog.getSemanticsData();
    expect(data.role, SemanticsRole.dialog);
    expect(data.flagsCollection.namesRoute, isTrue);
    expect(data.flagsCollection.scopesRoute, isFalse);
    expect(routes.evaluate(), hasLength(1));
    expect(routes.evaluate().single.id, isNot(initialRouteId));
    expect(find.semantics.byLabel('Save key'), findsOneWidget);
    expect(find.semantics.byLabel('Settings page'), findsNothing);
    _perform(tester, find.bySemanticsLabel('Save key'), SemanticsAction.tap);
    await tester.pumpAndSettle();
    await closed;
    expect(routes.evaluate().length, initialRouteCount);
    expect(find.semantics.byLabel('API key editor'), findsNothing);
    expect(find.semantics.byLabel('Settings page'), findsOneWidget);
    await tester.pumpWidget(const SizedBox.shrink());
    semantics.dispose();
  });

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
