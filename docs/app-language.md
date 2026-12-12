# Application language

Open **Settings → Global Behavior Settings → App language**. The choices are
**Follow system**, **中文**, **English**, **Français**, and **Русский**, matching the app's
existing Chinese, English, French, and Russian translations. Native language names stay
recognizable when the surrounding interface uses a different language.

The initial choice is Follow system. Selection takes effect after saving, without
restarting or replacing the current navigation stack. Follow system uses Flutter's
locale resolution against `AppLocalizations.supportedLocales` and responds to
device language changes. An explicit choice stays active across system language
changes and application restarts.

`UserPreferencesManager` stores `app_language` (`system`, `zh`, `en`, `fr`, or `ru`) in
`app_language.preferences.json`, using CoreNode-owned local storage. Each device
chooses its own language; Space synchronization and Space merges do not change it.
Each configured app engine on the same device loads the choice before showing its
main UI and observes committed local changes. This setting is independent of theme
snapshots and saved theme configurations. Regional tags such as `zh-CN`, `en-US`,
`fr-CA`, and `ru-RU` resolve to the supported base language. Unknown persisted values use
Follow system, matching the parsing behavior introduced in PR #511.
The former `app_language` entry in synchronized `user_preferences.preferences.json`
no longer controls the app language. Devices without a local language choice
start in Follow system mode.

The main and detached chat windows, plugin floating windows, desktop widget
windows, application notification suffixes, and background work presentation
use the selected application language. Plugin UI receives the resolved language
through its existing localized session contracts. A plugin's own translations
determine which of its text is available in each language.

When adding a translated app language, update the ARB resources and `AppLanguage`
choices together. Regenerate localization sources with `fvm flutter gen-l10n`
from `apps/flutter/app`. The language tests verify that the selectable languages
match the generated supported locales.

UI copy lives in the ARB catalogs. Widgets read it through `context.l10n` from
`AppLocalization.dart`; non-widget surfaces use `AppLocalizationContext.current`.
Callers do not select between language-specific strings. Authored content and
stable application identities stay separate from translated display copy.

`lib/l10n/generated/` is ignored by Git. The existing asset build hook runs
`gen-l10n` with the selected FVM SDK before tests and builds. It tracks the ARB
catalogs, configuration and generated files so missing output is regenerated
even with a warm build cache. Only source catalogs are maintained. After changing
catalogs, run `fvm flutter gen-l10n` before a standalone Dart analysis command.
