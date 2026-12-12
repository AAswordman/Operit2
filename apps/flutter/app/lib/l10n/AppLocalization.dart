import 'package:flutter/widgets.dart';

import '../data/preferences/UserPreferencesManager.dart';
import 'generated/app_localizations.dart';

export 'generated/app_localizations.dart';

/// Subscribes widget copy to Flutter's locale changes.
extension AppLocalizationContext on BuildContext {
  /// Reads the same catalog used by the configured application root.
  AppLocalizations get l10n => lookupAppLocalizations(
    AppLanguage.system.resolveLocale([Localizations.localeOf(this)]),
  );

  /// Resolves non-widget copy using the committed application language.
  static AppLocalizations get current =>
      lookupAppLocalizations(UserPreferencesManager.resolvedAppLocale);
}
