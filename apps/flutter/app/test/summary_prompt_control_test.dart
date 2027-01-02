import 'dart:typed_data';

import 'package:flutter/material.dart';
import 'package:operit2/ui/theme/OperitTheme.dart' show OperitTheme;
import 'package:flutter_test/flutter_test.dart';
import 'package:operit2/core/bridge/OperitRuntimeBridge.dart';
import 'package:operit2/core/link/CoreLinkCodec.dart';
import 'package:operit2/core/link/CoreLinkProtocol.dart';
import 'package:operit2/core/proxy/generated/CoreProxyClients.g.dart';
import 'package:operit2/core/proxy/generated/CoreProxyModels.g.dart'
    show
        CardSummaryPromptSettings,
        SummaryPromptConfig,
        SummaryPromptSection,
        SummaryPromptSettings;
import 'package:operit2/data/preferences/UserPreferencesManager.dart';
import 'package:operit2/l10n/generated/app_localizations.dart';
import 'package:operit2/ui/features/settings/components/SettingsSatinControls.dart';
import 'package:operit2/ui/features/settings/global_behavior/SummaryPromptControl.dart';

class _Preferences extends UserPreferencesManager {
  static const defaults = SummaryPromptConfig(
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
  final Map<String, SummaryPromptConfig> cardPrompts = {};
  String? lastClearedCardId;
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

  /// Returns the stored card override, or the effective global draft.
  @override
  Future<CardSummaryPromptSettings> loadSummaryPromptForCard(
    String cardId,
  ) async => CardSummaryPromptSettings(
    defaults: defaults,
    current: cardPrompts[cardId] ?? current,
    custom: cardPrompts.containsKey(cardId),
  );

  /// Persists one card's custom summary prompt.
  @override
  Future<void> saveSummaryPromptForCard(
    String cardId,
    SummaryPromptConfig config,
  ) async {
    if (fail) throw StateError('write failed');
    cardPrompts[cardId] = config;
  }

  /// Removes one card's custom binding.
  @override
  Future<void> clearSummaryPromptForCard(String cardId) async {
    if (fail) throw StateError('write failed');
    cardPrompts.remove(cardId);
    lastClearedCardId = cardId;
  }
}

/// Serves the character plugin's public card list for the target selector.
class _SummaryBridge extends OperitRuntimeBridge {
  @override
  Future<Uint8List> callBytes(CoreCallRequest request) async {
    final Object value = switch (request.methodName) {
      'getToolPkgPublicApiOwners' => <Object?>[
        <String, Object?>{
          'containerPackageName': 'com.operit.character_cards',
          'apiName': 'character.list',
        },
      ],
      'invokeToolPkgPublicApi' => <Object?>[
        <String, Object?>{'id': 'card-a', 'name': '角色甲'},
        <String, Object?>{'id': 'card-b', 'name': '角色乙'},
      ],
      _ => throw StateError('Unexpected Core call: ${request.methodName}'),
    };
    return encodeCoreLink(<String, Object?>{'Ok': value});
  }

  @override
  Stream<CoreEvent> watchStream(CoreWatchRequest request) =>
      const Stream<CoreEvent>.empty();

  @override
  Future<CoreEvent> watchSnapshot(CoreWatchRequest request) =>
      throw UnimplementedError();

  @override
  Future<CorePushSink> push(CorePushRequest request) =>
      throw UnimplementedError();
}

Widget _app(_Preferences prefs, GeneratedCoreProxyClients clients) => MaterialApp(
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
  home: Scaffold(
    body: SummaryPromptControl(preferences: prefs, clients: clients),
  ),
);

/// Waits for route and section animations to complete after tapping.
Future<void> _tap(WidgetTester tester, Finder target) async {
  await tester.ensureVisible(target);
  await tester.tap(target);
  await tester.pumpAndSettle();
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
        _app(prefs, GeneratedCoreProxyClients(_SummaryBridge())),
      );

      final entry = find.byKey(const ValueKey('settings.summaryPrompt'));
      final switches = find.byType(SatinMiniSwitch);
      final fields = find.byType(TextFormField);
      final save = find.text('保存');
      final close = find.byIcon(Icons.close_rounded);
      expect(find.byType(SatinActionTile), findsOneWidget);
      await _tap(tester, entry);
      expect(find.byType(SatinModalShell), findsOneWidget);
      expect(find.byType(SatinCollapsibleSectionCard), findsNWidgets(3));
      await tester.enterText(fields.first, '全局规则');
      await _tap(tester, find.text('任务'));
      await tester.enterText(fields.at(1), '');
      await _tap(tester, find.text('预览完整提示词'));
      expect(find.text('请填写分区标题和写作要求。'), findsOneWidget);
      await tester.enterText(fields.at(1), '当前任务');
      await tester.enterText(fields.at(2), '写出进度');
      await _tap(tester, switches.last);
      await _tap(tester, find.text('预览完整提示词'));
      expect(find.text('完整指令'), findsOneWidget);
      expect(prefs.preview!.sections.first.title, '当前任务');
      expect(prefs.preview!.sections.first.instruction, '写出进度');
      expect(prefs.preview!.sections.last.enabled, isFalse);
      expect(prefs.current, _Preferences.defaults);
      await _tap(tester, close.last);
      prefs.fail = true;
      await _tap(tester, save);
      expect(find.textContaining('write failed'), findsOneWidget);
      prefs.fail = false;
      await _tap(tester, save);
      expect(prefs.current.globalRules, '全局规则');
      await _tap(tester, entry);
      expect(find.text('当前任务'), findsOneWidget);
      await _tap(tester, find.byTooltip('恢复默认'));
      expect(find.text('任务'), findsOneWidget);
      await _tap(tester, close);
      expect(prefs.current.globalRules, '全局规则');
      await _tap(tester, entry);
      await _tap(tester, find.byTooltip('恢复默认'));
      await _tap(tester, save);
      expect(prefs.current.toJson(), _Preferences.defaults.toJson());
      expect(tester.takeException(), isNull);
    });
  }

  testWidgets('character card summary prompt follows global until enabled', (
    tester,
  ) async {
    tester.view.physicalSize = const Size(460, 900);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.resetPhysicalSize);
    addTearDown(tester.view.resetDevicePixelRatio);
    tester.platformDispatcher.localesTestValue = const [Locale('zh', 'CN')];
    addTearDown(tester.platformDispatcher.clearLocalesTestValue);
    final prefs = _Preferences();
    await tester.pumpWidget(
      _app(prefs, GeneratedCoreProxyClients(_SummaryBridge())),
    );

    await _tap(tester, find.byKey(const ValueKey('settings.summaryPrompt')));
    await _tap(tester, find.text('配置目标'));
    expect(find.text('角色甲'), findsOneWidget);
    await _tap(tester, find.text('角色甲'));
    expect(find.text('使用专属总结提示词'), findsOneWidget);
    expect(find.byType(TextFormField), findsNothing);

    await _tap(tester, find.text('使用专属总结提示词'));
    expect(find.byType(TextFormField), findsOneWidget);
    await tester.enterText(find.byType(TextFormField).first, '卡片规则');
    await _tap(tester, find.text('任务'));
    await tester.enterText(find.byType(TextFormField).at(1), '卡片任务');
    await _tap(tester, find.text('保存'));
    expect(prefs.cardPrompts['card-a']!.globalRules, '卡片规则');
    expect(prefs.cardPrompts['card-a']!.sections.first.title, '卡片任务');
    expect(prefs.current, _Preferences.defaults);

    await _tap(tester, find.byKey(const ValueKey('settings.summaryPrompt')));
    await _tap(tester, find.text('配置目标'));
    await _tap(tester, find.text('角色甲'));
    expect(find.byType(TextFormField), findsOneWidget);
    await _tap(tester, find.text('使用专属总结提示词'));
    expect(prefs.lastClearedCardId, 'card-a');
    expect(prefs.cardPrompts.containsKey('card-a'), isFalse);
    expect(find.byType(TextFormField), findsNothing);
    expect(tester.takeException(), isNull);
  });
}
