import 'package:flutter/material.dart';
import 'package:flutter_miuix/miuix.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:operit2/l10n/AppLocalization.dart';
import 'package:operit2/ui/common/OperitPopupAnimation.dart';
import 'package:operit2/ui/common/components/M3LoadingIndicator.dart';
import 'package:operit2/ui/features/settings/components/SettingsCategoryList.dart';
import 'package:operit2/ui/features/settings/components/SettingsSatinControls.dart';
import 'package:operit2/ui/main/components/CollapsedDrawerContent.dart';
import 'package:operit2/ui/main/components/NavigationDrawerAppearance.dart';
import 'package:operit_ui/operit_ui.dart';

Widget _app(Widget child) => ThemeRenderRoot(
  themePreferenceSnapshot: ThemePreferenceSnapshot.fromJson({
    ...ThemePreferenceDefaults.snapshot.toJson(),
    'uiEngine': 'miuix',
  }),
  lightColorScheme: const ColorScheme.light(),
  darkColorScheme: const ColorScheme.dark(),
  fontFamily: 'Ahem',
  fontFamilyFallback: const [],
  themeMode: ThemeMode.light,
  locale: const Locale('zh'),
  localizationsDelegates: AppLocalizations.localizationsDelegates,
  supportedLocales: AppLocalizations.supportedLocales,
  builder: (_, child) => child!,
  home: MiuixScaffold(
    content: (_) => Center(child: SizedBox(width: 340, child: child)),
  ),
);

void main() {
  testWidgets(
    'Miuix settings group opens a category from a phone width panel',
    (tester) async {
      var opened = false;
      await tester.pumpWidget(
        _app(
          SettingsCategoryList(
            selectedCategory: null,
            onCategorySelected: (_) => opened = true,
          ),
        ),
      );
      await tester.pumpAndSettle();
      expect(find.byType(MaterialApp), findsNothing);
      await tester.tap(find.byType(SettingsCategoryTile).first);
      await tester.pumpAndSettle();
      expect(opened, isTrue);
    },
  );

  testWidgets(
    'settings toggle and slider callbacks reach the owner exactly once',
    (tester) async {
      var changes = 0;
      var commits = 0;
      double? latest;
      await tester.pumpWidget(
        _app(
          SatinSectionCard(
            title: 'test',
            children: [
              SatinSwitchTile(
                icon: Icons.home,
                title: 'switch',
                value: false,
                onChanged: (value) {
                  expect(value, isTrue);
                  changes++;
                },
              ),
              SizedBox(
                height: 40,
                child: SatinScrubCapsule(
                  icon: Icons.tune,
                  label: 'Size',
                  valueText: '50%',
                  value: .5,
                  min: 0,
                  max: 1,
                  isActiveValue: false,
                  onChanged: (v) => latest = v,
                  onChangeEnd: (v) {
                    expect(v, latest);
                    commits++;
                  },
                ),
              ),
            ],
          ),
        ),
      );
      await tester.tap(find.byType(MiuixSwitch));
      await tester.pumpAndSettle();
      expect(changes, 1);
      await tester.drag(find.byType(MiuixSlider), const Offset(58, 0));
      await tester.pumpAndSettle();
      expect(latest, greaterThan(.5));
      expect(commits, 1);
    },
  );

  testWidgets('drawer input and busy indicator use the Miuix implementations', (
    tester,
  ) async {
    final controller = TextEditingController();
    addTearDown(controller.dispose);
    await tester.pumpWidget(
      _app(
        Column(
          children: [
            ConversationSearchField(
              controller: controller,
              appearance: const NavigationDrawerAppearance(
                containerColor: Colors.white,
                titleColor: Colors.black,
                statusAvailableColor: Colors.blue,
                itemColor: Colors.black,
                buttonContainerColor: Colors.grey,
                selectedContainerColor: Colors.blue,
                selectedContentColor: Colors.white,
                dividerColor: Colors.grey,
                transparentSurfaceEnabled: false,
              ),
            ),
            const M3LoadingIndicator(size: 20),
          ],
        ),
      ),
    );
    expect(find.byType(MiuixTextField), findsOneWidget);
    expect(find.byType(MiuixCircularProgressIndicator), findsOneWidget);
    await tester.enterText(find.byType(EditableText), 'query');
    expect(controller.text, 'query');
    await tester.pumpWidget(const SizedBox.shrink());
  });

  testWidgets(
    'Miuix popup selects an entry and settings modal avoids keyboard',
    (tester) async {
      int? result;
      await tester.pumpWidget(
        _app(
          OperitPopupMenuButton<int>(
            onSelected: (v) => result = v,
            itemBuilder: (_) => const [
              PopupMenuItem(value: 1, child: Text('item')),
            ],
            child: const Text('menu'),
          ),
        ),
      );
      await tester.tap(find.text('menu'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('item'));
      await tester.pumpAndSettle();
      expect(result, 1);
      showSatinModalDialog<void>(
        context: tester.element(find.text('menu')),
        builder: (context) => SatinModalShell(
          width: 280,
          height: 160,
          child: Center(
            child: SatinModalActionButton(
              label: 'done',
              primary: true,
              onPressed: () => Navigator.pop(context),
            ),
          ),
        ),
      );
      await tester.pumpAndSettle();
      final initial = tester.getCenter(find.byType(MiuixButton));
      tester.view.viewInsets = const FakeViewPadding(bottom: 200);
      addTearDown(tester.view.resetViewInsets);
      await tester.pumpAndSettle();
      expect(
        tester.getCenter(find.byType(MiuixButton)).dy,
        lessThan(initial.dy),
      );
      await tester.tap(find.byType(MiuixButton));
      await tester.pumpAndSettle();
      expect(find.byType(SatinModalShell), findsNothing);
    },
  );
}
