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
const _automaticKey = ValueKey('settings.voiceInputAutomaticStop');
const _secondsKey = ValueKey('settings.voiceInputSilenceSeconds');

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

Future<void> _tapVisible(WidgetTester tester, Finder finder) async {
  await tester.ensureVisible(finder);
  await tester.pumpAndSettle();
  await tester.tap(finder);
  await tester.pumpAndSettle();
}

Finder _slider() => find.descendant(
  of: find.byKey(_secondsKey),
  matching: find.byType(Slider),
);

void main() {
  testWidgets('native switch and slider persist, manual keeps slider disabled without losing time', (
    tester,
  ) async {
    final bridge = VoiceInputPreferenceBridge();
    await tester.pumpWidget(_app(bridge));
    await tester.pumpAndSettle();
    await tester.ensureVisible(find.byKey(_automaticKey));
    await tester.pumpAndSettle();
    expect(
      find.descendant(
        of: find.byKey(_chatInputCardKey),
        matching: find.byKey(_automaticKey),
      ),
      findsOneWidget,
    );
    final toggle = tester.widget<SwitchListTile>(find.byKey(_automaticKey));
    expect(toggle.value, isFalse);
    expect(toggle.contentPadding, EdgeInsets.zero);
    expect(toggle.dense, isTrue);
    expect(toggle.visualDensity, VisualDensity.compact);
    final sliderInManualMode = tester.widget<Slider>(_slider());
    expect(sliderInManualMode.value, 3);
    expect(sliderInManualMode.onChanged, isNull);
    expect(sliderInManualMode.onChangeEnd, isNull);
    expect(
      tester.getTopLeft(_slider()).dy,
      greaterThan(tester.getTopLeft(find.byKey(_automaticKey)).dy),
    );
    expect(find.byKey(_secondsKey), findsOneWidget);
    expect(find.text('Silence duration · 3 s'), findsOneWidget);
    final sharedModeDescription = find.text(
      'When you stop speaking, recording ends automatically after the selected time. You can also stop it anytime.',
    );
    expect(sharedModeDescription, findsOneWidget);
    expect(find.byType(DropdownButtonFormField<VoiceInputStopMode>), findsNothing);
    final chatInputTitle = tester.getTopLeft(find.text('Chat input'));
    final automaticTitle = tester.getTopLeft(
      find.text('Automatically stop voice input'),
    );
    expect(automaticTitle.dy, greaterThan(chatInputTitle.dy));

    await _tapVisible(tester, find.byKey(_automaticKey));
    var slider = tester.widget<Slider>(_slider());
    expect(slider.onChanged, isNotNull);
    expect(slider.value, 3);
    expect(slider.min, 1);
    expect(slider.max, 10);
    expect(slider.divisions, 9);
    final writesBeforeDrag = bridge.writes.length;
    slider.onChanged!(7);
    await tester.pump();
    expect(tester.widget<Slider>(_slider()).value, 7);
    expect(bridge.writes.length, writesBeforeDrag);
    slider.onChangeEnd!(7);
    await tester.pumpAndSettle();
    expect((await bridge.preferences.load()).silenceSeconds, 7);

    await _tapVisible(tester, find.byKey(_automaticKey));
    slider = tester.widget<Slider>(_slider());
    expect(slider.onChanged, isNull);
    expect(slider.onChangeEnd, isNull);
    expect(slider.value, 7);
    expect(sharedModeDescription, findsOneWidget);
    expect((await bridge.preferences.load()).silenceSeconds, 7);
    await tester.pumpWidget(const SizedBox.shrink());
    await tester.pumpAndSettle();
    expect(bridge.activeWatches, 0);
    await tester.pumpWidget(_app(bridge));
    await tester.pumpAndSettle();
    await _tapVisible(tester, find.byKey(_automaticKey));
    slider = tester.widget<Slider>(_slider());
    expect(slider.onChanged, isNotNull);
    expect(slider.onChangeEnd, isNotNull);
    expect(slider.value, 7);
    expect(sharedModeDescription, findsOneWidget);
    expect(tester.takeException(), isNull);
  });

  testWidgets('failed mode saves retain the committed switch and show the error', (
    tester,
  ) async {
    final bridge = VoiceInputPreferenceBridge()
      ..writeError = StateError('disk full');
    await tester.pumpWidget(_app(bridge));
    await tester.pumpAndSettle();
    await _tapVisible(tester, find.byKey(_automaticKey));
    await tester.pumpAndSettle();
    expect(find.textContaining('disk full'), findsOneWidget);
    expect(tester.widget<SwitchListTile>(find.byKey(_automaticKey)).value, isFalse);
    final slider = tester.widget<Slider>(_slider());
    expect(slider.onChanged, isNull);
    expect(slider.onChangeEnd, isNull);
    expect(bridge.writes, isEmpty);
  });

  testWidgets('failed duration save restores committed time after drag preview', (
    tester,
  ) async {
    final bridge = VoiceInputPreferenceBridge();
    bridge.publish({
      'voice_input_stop_mode': 'automatic',
      'voice_input_silence_seconds': 3,
    });
    bridge.writeError = StateError('disk full');
    await tester.pumpWidget(_app(bridge));
    await tester.pumpAndSettle();
    await tester.ensureVisible(_slider());
    await tester.pumpAndSettle();
    expect(
      find.descendant(
        of: find.byKey(_chatInputCardKey),
        matching: find.byKey(_secondsKey),
      ),
      findsOneWidget,
    );
    final slider = tester.widget<Slider>(_slider());
    slider.onChanged!(8);
    await tester.pump();
    expect(tester.widget<Slider>(_slider()).value, 8);
    slider.onChangeEnd!(8);
    await tester.pumpAndSettle();
    expect(tester.widget<Slider>(_slider()).value, 3);
    expect((await bridge.preferences.load()).silenceSeconds, 3);
    expect(find.textContaining('disk full'), findsOneWidget);
    expect(bridge.writes, isEmpty);
  });

  testWidgets('pending save disables controls and may finish after disposal', (
    tester,
  ) async {
    final pending = Completer<void>();
    final bridge = VoiceInputPreferenceBridge()..pendingWrite = pending.future;
    await tester.pumpWidget(_app(bridge));
    await tester.pumpAndSettle();
    await _tapVisible(tester, find.byKey(_automaticKey));
    await tester.pump();
    final slider = tester.widget<Slider>(_slider());
    expect(slider.onChanged, isNull);
    expect(slider.onChangeEnd, isNull);
    await tester.pumpWidget(const SizedBox.shrink());
    pending.complete();
    await tester.pumpAndSettle();
    expect((await bridge.preferences.load()).stopMode, VoiceInputStopMode.automatic);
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
    expect(tester.widget<SwitchListTile>(find.byKey(_automaticKey)).value, isFalse);
    expect(bridge.writes, isEmpty);
  });
}