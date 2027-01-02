import 'package:flutter/material.dart';
import 'package:operit2/ui/theme/OperitTheme.dart' show OperitTheme;
import 'package:flutter_test/flutter_test.dart';
import 'package:operit2/core/proxy/generated/CoreProxyModels.g.dart'
    show SummaryPromptConfig, SummaryPromptSection, SummaryPromptSettings;
import 'package:operit2/data/preferences/UserPreferencesManager.dart';
import 'package:operit2/l10n/generated/app_localizations.dart';
import 'package:operit2/ui/features/settings/components/SettingsSatinControls.dart';
import 'package:operit2/ui/features/settings/global_behavior/SummaryPromptControl.dart';

class _Preferences extends UserPreferencesManager {
  static const defaults = SummaryPromptConfig(
    conversationReviewEnabled: true,
    globalRules: '',
    sections: [
      SummaryPromptSection(
        id: 'core_task',
        enabled: true,
        title: '任务',
        instruction: '说明进展',
      ),
      SummaryPromptSection(
        id: 'interaction',
        enabled: true,
        title: '互动',
        instruction: '交代场景',
      ),
    ],
  );
  SummaryPromptConfig current = defaults;
  SummaryPromptConfig? preview;
  bool fail = false;

  /// Supplies a fresh persisted value on each open.
  @override
  Future<SummaryPromptSettings> loadSummaryPrompt() async =>
      SummaryPromptSettings(defaults: defaults, current: current);

  /// Records the unsaved draft passed to the production preview endpoint.
  @override
  Future<String> previewSummaryPrompt(SummaryPromptConfig config) async {
    preview = config;
    return '完整指令';
  }

  /// Simulates a failed save without overwriting the previous state.
  @override
  Future<void> saveSummaryPrompt(SummaryPromptConfig config) async {
    if (fail) throw StateError('write failed');
    current = config;
  }
}

/// Checks draft isolation and validation at phone and desktop widths.
void main() {
  for (final width in [360.0, 960.0]) {
    testWidgets('summary prompt draft at $width', (tester) async {
      tester.view.physicalSize = Size(width, 780);
      tester.view.devicePixelRatio = 1;
      addTearDown(tester.view.resetPhysicalSize);
      addTearDown(tester.view.resetDevicePixelRatio);
      tester.platformDispatcher.localesTestValue = const [Locale('zh', 'CN')];
      addTearDown(tester.platformDispatcher.clearLocalesTestValue);
      final prefs = _Preferences();
      await tester.pumpWidget(
        MaterialApp(
          locale: const Locale('zh'),
          builder: (_, child) => OperitTheme(
            initialThemePreferenceSnapshot:
                UserPreferencesManager.defaultThemePreferenceSnapshot,
            initialThemeIsReady: false,
            unconfiguredChildEnabled: true,
            hostInteractionHostsEnabled: false,
            child: child!,
          ),
          localizationsDelegates: AppLocalizations.localizationsDelegates,
          supportedLocales: AppLocalizations.supportedLocales,
          home: Scaffold(body: SummaryPromptControl(preferences: prefs)),
        ),
      );

      /// Waits for route and section animations to complete after tapping.
      Future<void> tap(Finder target) async {
        await tester.ensureVisible(target);
        await tester.tap(target);
        await tester.pumpAndSettle();
      }

      final entry = find.byKey(const ValueKey('settings.summaryPrompt'));
      final review = find.byType(SatinSwitchTile);
      final switches = find.descendant(
        of: find.byType(SatinCollapsibleSectionCard),
        matching: find.byType(SatinMiniSwitch),
      );
      final fields = find.byType(TextFormField);
      final save = find.text('保存');
      final close = find.byIcon(Icons.close_rounded);
      expect(find.byType(SatinActionTile), findsOneWidget);
      await tap(entry);
      expect(find.byType(SatinModalShell), findsOneWidget);
      expect(find.byType(SatinCollapsibleSectionCard), findsNWidgets(2));
      expect(find.text('对话回顾'), findsOneWidget);
      expect(tester.widget<SatinSwitchTile>(review).value, isTrue);
      await tap(switches.first);
      await tap(switches.last);
      await tap(save);
      expect(find.text('至少启用一个分区。'), findsOneWidget);
      await tap(switches.first);
      await tap(review);
      await tester.enterText(fields.first, '全局规则');
      await tap(find.text('任务'));
      await tester.enterText(fields.at(1), '当前任务');
      await tester.enterText(fields.at(2), '写出进度');
      await tap(find.text('预览完整提示词'));
      expect(find.text('完整指令'), findsOneWidget);
      expect(prefs.preview!.conversationReviewEnabled, isFalse);
      expect(prefs.preview!.sections.first.title, '当前任务');
      expect(prefs.preview!.sections.first.instruction, '写出进度');
      expect(prefs.preview!.sections.last.enabled, isFalse);
      expect(prefs.current, _Preferences.defaults);
      await tap(close.last);
      prefs.fail = true;
      await tap(save);
      expect(find.textContaining('write failed'), findsOneWidget);
      prefs.fail = false;
      await tap(save);
      expect(prefs.current.globalRules, '全局规则');
      await tap(entry);
      expect(tester.widget<SatinSwitchTile>(review).value, isFalse);
      expect(find.text('当前任务'), findsOneWidget);
      await tap(find.byTooltip('恢复默认'));
      expect(tester.widget<SatinSwitchTile>(review).value, isTrue);
      expect(find.text('任务'), findsOneWidget);
      await tap(close);
      expect(prefs.current.conversationReviewEnabled, isFalse);
      expect(prefs.current.globalRules, '全局规则');
      await tap(entry);
      await tap(find.byTooltip('恢复默认'));
      await tap(save);
      expect(prefs.current.toJson(), _Preferences.defaults.toJson());
      expect(tester.takeException(), isNull);
    });
  }
}
