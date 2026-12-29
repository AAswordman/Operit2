import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:operit2/l10n/generated/app_localizations.dart';
import 'package:operit2/ui/features/moss/MossChrome.dart';
import 'package:operit2/ui/features/moss/MossSidebar.dart';

void main() {
  testWidgets('MOSS sizes the editor and voice controls to their pane', (
    tester,
  ) async {
    final focus = FocusNode();
    addTearDown(focus.dispose);
    const surface = ValueKey('chat.input.surface');
    Future<void> mount(double width, double bottom) async {
      await tester.pumpWidget(
        MaterialApp(
          home: Scaffold(
            body: Center(
              child: SizedBox(
                width: width,
                child: MossComposerFrame(
                  focus: focus,
                  builder: (insets) => Text('voice inset: ${insets.bottom}'),
                ),
              ),
            ),
          ),
        ),
      );
      expect(find.text('voice inset: $bottom'), findsOneWidget);
      expect(tester.takeException(), isNull);
    }

    await mount(390, 9);
    expect(tester.getSize(find.byKey(surface)).width, 366);
    await mount(800, 10);
    expect(tester.getSize(find.byKey(surface)).width, 700);
    expect(tester.getCenter(find.byKey(surface)).dx, 400);
  });

  testWidgets('the narrow sidebar keeps both modes and collapse reachable', (
    tester,
  ) async {
    final taps = <String>[];
    await tester.pumpWidget(
      MaterialApp(
        locale: const Locale('zh'),
        localizationsDelegates: AppLocalizations.localizationsDelegates,
        supportedLocales: AppLocalizations.supportedLocales,
        home: Scaffold(
          body: SizedBox(
            width: 200,
            child: MossDrawerHeader(
              workspaceLabel: '工作区',
              onWorkspace: () => taps.add('workspace'),
              onMoss: () => taps.add('moss'),
              onCollapse: () => taps.add('collapse'),
              collapseLabel: '收起侧栏',
            ),
          ),
        ),
      ),
    );
    expect(tester.takeException(), isNull);
    for (final key in [
      'chat-sidebar-workspace-tab',
      'chat-sidebar-tab:native.moss',
    ]) {
      final tab = find.byKey(ValueKey(key));
      expect(tester.getSize(tab).shortestSide, greaterThanOrEqualTo(44));
      await tester.tap(tab);
    }
    await tester.tap(find.byTooltip('收起侧栏'));
    await tester.pumpAndSettle();
    expect(taps, ['workspace', 'moss', 'collapse']);
    expect(tester.takeException(), isNull);
  });
}
