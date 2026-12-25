import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:operit2/data/preferences/UserPreferencesManager.dart';
import 'package:operit2/l10n/AppLocalization.dart';
import 'package:operit2/ui/features/packages/components/storedetailkit.dart';
import 'package:operit2/ui/theme/OperitTheme.dart';

void main() {
  testWidgets('expanded description keeps the detail page scrollable', (
    tester,
  ) async {
    tester.view.physicalSize = const Size(390, 700);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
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
            body: StoreDetailScaffold(
              header: const SizedBox(height: 300),
              children: <Widget>[
                StoreExpandableText(
                  text: List.filled(80, '很长的插件简介').join(),
                ),
                const SizedBox(height: 1200),
              ],
            ),
          ),
        ),
      ),
    );
    await tester.pumpAndSettle();
    final scrollable = find.descendant(
      of: find.byType(CustomScrollView),
      matching: find.byType(Scrollable),
    );
    final position = tester.state<ScrollableState>(scrollable.first).position;
    await tester.tap(find.text('展开全文'));
    await tester.pumpAndSettle();
    expect(find.text('收起'), findsOneWidget);
    await tester.drag(scrollable.first, const Offset(0, -150));
    await tester.pumpAndSettle();
    expect(position.pixels, greaterThan(0));
  });
}
