import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:operit2/data/preferences/UserPreferencesManager.dart';
import 'package:operit2/data/preferences/VoiceInputPreferences.dart';
import 'package:operit2/l10n/generated/app_localizations.dart';
import 'package:operit2/ui/features/settings/global_behavior/GlobalBehaviorSettingsPanel.dart';
import 'package:operit2/ui/theme/OperitTheme.dart';

import 'support/voice_input_preferences.dart';

const _chatInputCardKey = ValueKey('settings.globalBehavior.chatInput');
const _secondsKey = ValueKey('settings.voiceInputSilenceSeconds');

// Only the chat-input card owns the voice slider; other cards keep their own.
final _voiceCard = find.byKey(_chatInputCardKey);

Widget _app(VoiceInputPreferenceBridge bridge) => MaterialApp(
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
        voiceInputPreferences: bridge.preferences,
      ),
    ),
  ),
);

Finder _slider() => find.descendant(
  of: find.byKey(_secondsKey),
  matching: find.byType(Slider),
);

Future<void> _showSlider(WidgetTester tester) async {
  await tester.ensureVisible(_slider());
  await tester.pumpAndSettle();
}

void main() {
  testWidgets('single slider covers manual and automatic without a switch', (
    tester,
  ) async {
    final bridge = VoiceInputPreferenceBridge();
    await tester.pumpWidget(_app(bridge));
    await tester.pumpAndSettle();
    await _showSlider(tester);
    expect(
      find.descendant(
        of: find.byKey(_chatInputCardKey),
        matching: find.byKey(_secondsKey),
      ),
      findsOneWidget,
    );
    expect(find.text('Voice input pause allowance'), findsOneWidget);
    expect(
      find.text(
        'Recording ends after a pause longer than this; the leftmost notch keeps stopping manual.',
      ),
      findsOneWidget,
    );
    expect(find.text('Pause allowance · Manual'), findsOneWidget);
    expect(
      find.descendant(of: _voiceCard, matching: find.byType(SwitchListTile)),
      findsNWidgets(2), // Enter-send and long-paste switches remain, voice has none.
    );
    expect(find.text('Automatically stop voice input'), findsNothing);

    var slider = tester.widget<Slider>(_slider());
    expect(slider.value, 0);
    expect(slider.min, 0);
    expect(slider.max, 10);
    expect(slider.divisions, 10);
    expect(slider.onChanged, isNotNull);

    // Drag to 7: preview updates without a write, release commits automatic.
    final writesBeforeDrag = bridge.writes.length;
    slider.onChanged!(7);
    await tester.pump();
    expect(tester.widget<Slider>(_slider()).value, 7);
    expect(find.text('Pause allowance · 7 s'), findsOneWidget);
    expect(bridge.writes.length, writesBeforeDrag);
    slider.onChangeEnd!(7);
    await tester.pumpAndSettle();
    final auto = await bridge.preferences.load();
    expect(auto.stopMode, VoiceInputStopMode.automatic);
    expect(auto.silenceSeconds, 7);

    // Back to the leftmost notch: manual; no hidden seconds are kept.
    slider = tester.widget<Slider>(_slider());
    slider.onChangeEnd!(0);
    await tester.pumpAndSettle();
    final manual = await bridge.preferences.load();
    expect(manual.stopMode, VoiceInputStopMode.manual);
    expect(manual.silenceSeconds, VoiceInputSettings.defaultSilenceSeconds);
    expect(find.text('Pause allowance · Manual'), findsOneWidget);

    // Remount restores the committed manual notch.
    await tester.pumpWidget(const SizedBox.shrink());
    await tester.pumpAndSettle();
    expect(bridge.activeWatches, 0);
    await tester.pumpWidget(_app(bridge));
    await tester.pumpAndSettle();
    await _showSlider(tester);
    slider = tester.widget<Slider>(_slider());
    expect(slider.value, 0);
    slider.onChangeEnd!(7);
    await tester.pumpAndSettle();
    expect(tester.widget<Slider>(_slider()).value, 7);
    expect((await bridge.preferences.load()).silenceSeconds, 7);
    expect(tester.takeException(), isNull);
  });

  testWidgets('committed automatic seconds open on their own notch', (
    tester,
  ) async {
    final bridge = VoiceInputPreferenceBridge();
    bridge.publish({
      'voice_input_stop_mode': 'automatic',
      'voice_input_silence_seconds': 5,
    });
    await tester.pumpWidget(_app(bridge));
    await tester.pumpAndSettle();
    await _showSlider(tester);
    expect(tester.widget<Slider>(_slider()).value, 5);
    expect(find.text('Pause allowance · 5 s'), findsOneWidget);
  });

  testWidgets('failed save restores the committed notch and shows the error', (
    tester,
  ) async {
    final bridge = VoiceInputPreferenceBridge()
      ..writeError = StateError('disk full');
    await tester.pumpWidget(_app(bridge));
    await tester.pumpAndSettle();
    await _showSlider(tester);
    final slider = tester.widget<Slider>(_slider());
    slider.onChanged!(8);
    await tester.pump();
    expect(tester.widget<Slider>(_slider()).value, 8);
    slider.onChangeEnd!(8);
    await tester.pumpAndSettle();
    expect(tester.widget<Slider>(_slider()).value, 0);
    expect(find.text('Pause allowance · Manual'), findsOneWidget);
    expect(find.textContaining('disk full'), findsOneWidget);
    expect((await bridge.preferences.load()).stopMode, VoiceInputStopMode.manual);
    expect(bridge.writes, isEmpty);
  });

  testWidgets('pending save disables the slider and may finish after disposal', (
    tester,
  ) async {
    final pending = Completer<void>();
    final bridge = VoiceInputPreferenceBridge()..pendingWrite = pending.future;
    await tester.pumpWidget(_app(bridge));
    await tester.pumpAndSettle();
    await _showSlider(tester);
    tester.widget<Slider>(_slider()).onChangeEnd!(3);
    await tester.pump();
    final slider = tester.widget<Slider>(_slider());
    expect(slider.onChanged, isNull);
    expect(slider.onChangeEnd, isNull);
    await tester.pumpWidget(const SizedBox.shrink());
    pending.complete();
    await tester.pumpAndSettle();
    final saved = await bridge.preferences.load();
    expect(saved.stopMode, VoiceInputStopMode.automatic);
    expect(saved.silenceSeconds, 3);
    expect(bridge.activeWatches, 0);
    expect(tester.takeException(), isNull);
  });

  testWidgets('read failure is visible and retry loads a committed snapshot', (
    tester,
  ) async {
    final bridge = VoiceInputPreferenceBridge()..readError = StateError('offline');
    await tester.pumpWidget(_app(bridge));
    await tester.pumpAndSettle();
    await tester.ensureVisible(find.text('Retry'));
    await tester.pumpAndSettle();
    expect(find.textContaining('offline'), findsOneWidget);
    bridge.readError = null;
    await tester.tap(find.text('Retry'));
    await tester.pumpAndSettle();
    await _showSlider(tester);
    expect(tester.widget<Slider>(_slider()).value, 0);
    expect(bridge.writes, isEmpty);
  });
}