import 'dart:convert';
import 'package:crypto/crypto.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:operit2/l10n/generated/app_localizations.dart';
import 'package:operit2/ui/features/onboarding/OnboardingAgreement.dart';
import 'package:operit2/ui/features/onboarding/OnboardingStartupRoute.dart';

/// Protects the existing consent version and legal text while adding French.
void main() {
  test('preserves terms and covers every app language', () {
    expect(OnboardingAgreement.version, '2026-07-15');
    expect(
      OnboardingAgreement.paragraphs.keys.toSet(),
      AppLocalizations.supportedLocales
          .map((locale) => locale.languageCode)
          .toSet(),
    );
    for (final paragraphs in OnboardingAgreement.paragraphs.values) {
      expect(paragraphs, hasLength(14));
      expect(paragraphs.every((text) => text.trim().isNotEmpty), isTrue);
    }
    for (final entry in <String, String>{
      'zh': 'c3e811cb80541a1996bf35aae9d32a64cfffddb0971d2f326cc65181fe872033',
      'en': 'be5f987e7ee4a16958102d2dc61ccfbe6e24f7d503b2f921c06eaed07723e98b',
    }.entries) {
      final text = OnboardingAgreement.paragraphs[entry.key]!.join('\n');
      expect(sha256.convert(utf8.encode(text)).toString(), entry.value);
    }
  });
  for (final (locale, language) in [
    (const Locale('zh', 'CN'), 'zh'),
    (const Locale('en', 'US'), 'en'),
    (const Locale('fr', 'FR'), 'fr'),
    (const Locale('de', 'DE'), 'en'),
  ]) {
    for (final width in [340.0, 920.0]) {
      testWidgets('agreement follows resolved $locale at width $width', (
        tester,
      ) async {
        tester.view.physicalSize = Size(width, 900);
        tester.view.devicePixelRatio = 1;
        addTearDown(tester.view.resetPhysicalSize);
        addTearDown(tester.view.resetDevicePixelRatio);
        await tester.pumpWidget(
          MaterialApp(
            locale: locale,
            supportedLocales: AppLocalizations.supportedLocales,
            localizationsDelegates: AppLocalizations.localizationsDelegates,
            home: const Scaffold(body: OnboardingAgreementPage(waitSeconds: 3)),
          ),
        );
        await tester.pumpAndSettle();
        final paragraphs = OnboardingAgreement.paragraphs[language]!;
        for (final text in paragraphs) {
          expect(find.text(text), findsOneWidget);
        }
        final heading = tester.widget<Text>(find.text(paragraphs[0]));
        final bold = tester.widget<Text>(find.text(paragraphs[2]));
        expect(bold.style!.fontWeight, heading.style!.fontWeight);
        expect(find.byType(Divider), findsOneWidget);
        final l10n = AppLocalizations.of(
          tester.element(find.byType(OnboardingAgreementPage)),
        )!;
        expect(
          find.text(
            l10n.onboardingAgreementVersion(OnboardingAgreement.version),
          ),
          findsOneWidget,
        );
        expect(find.text(l10n.onboardingAgreementWait(3)), findsOneWidget);
        expect(tester.takeException(), isNull);
      });
    }
  }
}
