import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:operit2/core/host/AppToastController.dart';
import 'package:operit2/data/preferences/UserPreferencesManager.dart';
import 'package:operit2/l10n/generated/app_localizations.dart';
import 'package:operit2/ui/features/settings/components/SettingsSatinControls.dart';
import 'package:operit2/ui/features/settings/global_behavior/GlobalBehaviorSettingsPanel.dart';
import 'package:operit2/ui/theme/OperitTheme.dart';
import 'support/preferences_bridge.dart';
import 'package:operit2/core/proxy/generated/CoreProxyClients.g.dart';
import 'package:operit2/data/preferences/VoiceInputPreferences.dart';

const _secondsKey = ValueKey('settings.voiceInputSilenceSeconds');

/// Mounts the real responsive settings panel with observable persisted preferences.
Widget _app(PreferenceBridge bridge) => MaterialApp(
  locale: const Locale('en'),
  localizationsDelegates: AppLocalizations.localizationsDelegates,
  supportedLocales: AppLocalizations.supportedLocales,
  home: OperitTheme(
    initialThemePreferenceSnapshot:
        UserPreferencesManager.defaultThemePreferenceSnapshot,
    initialThemeIsReady: false,
    unconfiguredChildEnabled: true,
    hostInteractionHostsEnabled: false,
    child: Scaffold(
      body: GlobalBehaviorSettingsPanel(
        voiceInputPreferences: VoiceInputPreferences(
          clients: GeneratedCoreProxyClients(bridge),
        ),
      ),
    ),
  ),
);

/// Exercises manual, timed and failed writes on the new Satin surface at both layout widths.
void main() {
  tearDown(AppToastController.instance.reset);
  testWidgets('tool display previews four steps without committing a drag', (
    tester,
  ) async {
    await tester.pumpWidget(_app(PreferenceBridge()));
    await tester.pumpAndSettle();
    final slider = find.byKey(const ValueKey('settings.toolDisplayMode'));
    await tester.ensureVisible(slider);

    /// Reads the snapped value from the mounted settings panel.
    SatinScrubCapsule control() => tester.widget<SatinScrubCapsule>(slider);
    expect(control().valueText, 'Standard');
    expect(control().max, 3);
    expect(control().semanticStep, 1);
    const labels = ['Detailed', 'Expand while running', 'Standard', 'Minimal'];
    for (final (step, label) in labels.indexed) {
      expect(control().semanticValueFormatter(step.toDouble()), label);
      control().onChanged(step.toDouble());
      await tester.pump();
      expect(control().valueText, label);
    }
    expect(
      UserPreferencesManager.toolDisplayMode.value,
      ToolDisplayMode.standard,
    );
    await tester.pumpWidget(const SizedBox.shrink());
  });

  for (final width in [390.0, 920.0]) {
    testWidgets('Satin voice pause control at $width', (tester) async {
      tester.view.physicalSize = Size(width, 900);
      tester.view.devicePixelRatio = 1;
      addTearDown(tester.view.resetPhysicalSize);
      addTearDown(tester.view.resetDevicePixelRatio);
      final bridge = PreferenceBridge();
      final preferences = VoiceInputPreferences(
        clients: GeneratedCoreProxyClients(bridge),
      );
      await tester.pumpWidget(_app(bridge));
      await tester.pumpAndSettle();
      final finder = find.byKey(_secondsKey);
      await tester.ensureVisible(finder);
      await tester.pumpAndSettle();

      /// Reads the current control after each committed or preview update.
      SatinScrubCapsule control() => tester.widget<SatinScrubCapsule>(finder);
      expect(control().value, 0);
      expect(control().valueText, 'Manual');
      expect(find.byType(Slider), findsNothing);
      control().onChanged(7);
      await tester.pump();
      expect(control().valueText, '7 s');
      expect(bridge.preferenceWrites, 0);
      control().onChangeEnd(7);
      await tester.pumpAndSettle();
      expect(await preferences.load(), 7);
      bridge.writeError = StateError('disk full');
      control().onChanged(9);
      control().onChangeEnd(9);
      await tester.pumpAndSettle();
      expect(control().value, 7);
      expect(find.textContaining('disk full'), findsWidgets);
      bridge.writeError = null;
      control().onChangeEnd(0);
      await tester.pumpAndSettle();
      expect(await preferences.load(), 0);
      expect(control().valueText, 'Manual');
      expect(tester.takeException(), isNull);
      AppToastController.instance.reset();
      await tester.pumpWidget(const SizedBox.shrink());
      await tester.pumpAndSettle();
      expect(bridge.activeWatches, 0);
    });
  }
}
