import 'package:flutter_test/flutter_test.dart';
import 'package:operit2/l10n/generated/app_localizations_en.dart';
import 'package:operit2/l10n/generated/app_localizations_fr.dart';
import 'package:operit2/l10n/generated/app_localizations_ru.dart';
import 'package:operit2/l10n/generated/app_localizations_zh.dart';
import 'package:operit2/ui/common/PackageErrorText.dart';

/// Verifies package errors use stable codes instead of guessing English sentences.
void main() {
  test('duplicate package codes are explained in each supported language', () {
    for (final l10n in [
      AppLocalizationsZh(),
      AppLocalizationsEn(),
      AppLocalizationsFr(),
      AppLocalizationsRu(),
    ]) {
      for (final prefix in ['', 'COMMAND_ERROR: ']) {
        expect(
          packageErrorExplanation(
            '${prefix}PACKAGE_ALREADY_EXISTS: com.bluefish.prompt_bubbles',
            l10n,
          ),
          l10n.packageAlreadyExistsMessage,
        );
      }
    }
  });

  test('unrelated errors and incomplete codes are not reclassified', () {
    final l10n = AppLocalizationsZh();
    for (final original in [
      'COMMAND_ERROR: unrelated failure',
      'NOT_PACKAGE_ALREADY_EXISTS: example',
      'PACKAGE_ALREADY_EXISTS:',
    ]) {
      expect(packageErrorExplanation(original, l10n), isNull);
    }
  });
}
