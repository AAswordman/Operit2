import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:operit2/l10n/AppLocalization.dart';
import 'package:operit2/l10n/host_requirement.dart';

void main() {
  test('host labels follow the active locale and retain unknown entries', () {
    for (final (language, title) in [
      ('ru', 'Уведомления'),
      ('fr', 'Notifications'),
      ('en', 'Notifications'),
      ('zh', '通知'),
    ]) {
      final strings = lookupAppLocalizations(Locale(language));
      final (label, explanation) = strings.hostRequirement(
        'android.notifications',
        'x',
        'y',
      );
      expect(label, title);
      expect(explanation, isNot('y'));
      expect(strings.hostRequirement('custom', 'x', 'y'), ('x', 'y'));
    }
  });
}
