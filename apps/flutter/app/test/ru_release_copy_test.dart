import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:operit2/data/preferences/UserPreferencesManager.dart';
import 'package:operit2/l10n/AppLocalization.dart';
import 'package:operit2/ui/features/chat/components/part/ThinkingPreviewBuffer.dart';

/// Checks one catalog across widgets, non-widget surfaces, and retained previews.
void main() {
  TestWidgetsFlutterBinding.ensureInitialized();
  tearDown(() => UserPreferencesManager.appLanguage.value = AppLanguage.system);
  test(
    'Russian copy uses editor actions, not unrelated dictionary senses',
    () async {
      final ru = await AppLocalizations.delegate.load(const Locale('ru'));
      expect(ru.workspaceUndo, 'Отменить');
      expect(ru.workspaceRedo, 'Повторить');
      expect(ru.settingsUsageColShare, 'Доля');
      expect(ru.deviceSpaceRelayHops(3), 'Переходов: 3');
    },
  );
  test(
    'composer tabs follow the selected locale without touching arbitrary content',
    () {
      UserPreferencesManager.appLanguage.value = AppLanguage.russian;
      expect(
        AppLocalizationContext.current.uiAgentInputMenuPopupLabel,
        'Управление',
      );
      expect(AppLocalizationContext.current.settingsToolsPlugins, 'Плагины');
      UserPreferencesManager.appLanguage.value = AppLanguage.chinese;
      expect(AppLocalizationContext.current.uiAgentInputMenuPopupLabel, '控制');
    },
  );

  test('changing language rebuilds the same retained thinking preview', () {
    final buffer = ThinkingPreviewBuffer();
    const source = 'before ```code``` after';
    for (final language in [
      AppLanguage.chinese,
      AppLanguage.russian,
      AppLanguage.chinese,
    ]) {
      UserPreferencesManager.appLanguage.value = language;
      final placeholder =
          AppLocalizationContext.current.uiCustomXmlRendererCodePlaceholder;
      expect(
        buffer.update(source, codePlaceholder: placeholder),
        'before${placeholder}after',
      );
      expect(
        buffer.update('$source tail', codePlaceholder: placeholder),
        'before${placeholder}after tail',
      );
    }
  });

  testWidgets('the context catalog updates without rewriting authored text', (
    tester,
  ) async {
    final locale = ValueNotifier(const Locale('zh'));
    addTearDown(locale.dispose);
    await tester.pumpWidget(
      ValueListenableBuilder<Locale>(
        valueListenable: locale,
        builder: (context, value, child) => MaterialApp(
          locale: value,
          supportedLocales: AppLocalizations.supportedLocales,
          localizationsDelegates: AppLocalizations.localizationsDelegates,
          home: const _LocaleProbe(),
        ),
      ),
    );
    expect(find.text('控制'), findsNWidgets(2));
    locale.value = const Locale('ru');
    await tester.pumpAndSettle();
    expect(find.text('Управление'), findsOneWidget);
    expect(find.text('控制'), findsOneWidget);
  });
}

class _LocaleProbe extends StatelessWidget {
  /// Keeps a constant child mounted while the inherited locale changes.
  const _LocaleProbe();

  @override
  Widget build(BuildContext context) => Column(
    children: [Text(context.l10n.uiAgentInputMenuPopupLabel), const Text('控制')],
  );
}
