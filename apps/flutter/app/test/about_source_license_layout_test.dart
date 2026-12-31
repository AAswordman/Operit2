import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:operit2/data/preferences/UserPreferencesManager.dart';
import 'package:operit2/l10n/generated/app_localizations.dart';
import 'package:operit2/ui/features/settings/about/AboutOperitScreen.dart';
import 'package:operit2/ui/theme/OperitTheme.dart';
import 'package:package_info_plus/package_info_plus.dart';

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();
  setUpAll(() async {
    final font = FontLoader('HarmonyOS Sans SC');
    for (final weight in ['Regular', 'Medium', 'Bold']) {
      font.addFont(
        rootBundle.load('assets/fonts/HarmonyOS_Sans_SC_$weight.ttf'),
      );
    }
    await font.load();
  });

  for (final language in ['en', 'ru']) {
    for (final width in [320.0, 920.0]) {
      testWidgets(
        'About source and licenses at $width in $language with large text',
        (tester) async {
          PackageInfo.setMockInitialValues(
            appName: 'Operit2',
            packageName: 'app.operit',
            version: '2.0.0',
            buildNumber: '15',
            buildSignature: '',
          );
          tester.view.physicalSize = Size(width, 1000);
          tester.view.devicePixelRatio = 1;
          addTearDown(tester.view.resetPhysicalSize);
          addTearDown(tester.view.resetDevicePixelRatio);
          final dispatcher = tester.binding.platformDispatcher;
          dispatcher.localesTestValue = [Locale(language)];
          dispatcher.textScaleFactorTestValue = 1.6;
          addTearDown(dispatcher.clearLocalesTestValue);
          addTearDown(dispatcher.clearTextScaleFactorTestValue);
          await tester.pumpWidget(
            OperitTheme(
              initialThemePreferenceSnapshot:
                  UserPreferencesManager.defaultThemePreferenceSnapshot,
              initialThemeIsReady: false,
              unconfiguredChildEnabled: true,
              hostInteractionHostsEnabled: false,
              child: const Scaffold(body: AboutOperitScreen()),
            ),
          );
          await tester.pumpAndSettle();
          final context = tester.element(find.byType(AboutOperitScreen));
          expect(MediaQuery.textScalerOf(context).scale(10), closeTo(16, 0.01));
          expect(tester.takeException(), isNull);
          final l10n = AppLocalizations.of(context)!;
          final source = find.text(l10n.aboutSource);
          final license = find.text(l10n.aboutLicenses);
          expect(source, findsOneWidget);
          expect(license, findsOneWidget);
          final sourceRect = tester.getRect(source);
          final licenseRect = tester.getRect(license);
          expect(sourceRect.left, greaterThanOrEqualTo(0));
          expect(sourceRect.right, lessThanOrEqualTo(width));
          expect(licenseRect.left, greaterThanOrEqualTo(0));
          expect(licenseRect.right, lessThanOrEqualTo(width));
          if (width == 320) {
            expect(licenseRect.top, greaterThan(sourceRect.bottom));
          } else {
            expect(licenseRect.left, greaterThan(sourceRect.right));
            expect(licenseRect.top, lessThan(sourceRect.bottom));
          }
          await tester.ensureVisible(license);
          await tester.tap(license);
          await tester.pumpAndSettle();
          expect(find.byType(AlertDialog), findsOneWidget);
          expect(find.text('AGPL-3.0'), findsWidgets);
          expect(tester.takeException(), isNull);
        },
      );
    }
  }
}
