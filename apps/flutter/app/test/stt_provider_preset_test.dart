import 'dart:async';
import 'dart:typed_data';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:operit2/core/bridge/OperitRuntimeBridge.dart';
import 'package:operit2/core/host/AppToastController.dart';
import 'package:operit2/core/link/CoreLinkCodec.dart';
import 'package:operit2/core/link/CoreLinkProtocol.dart';
import 'package:operit2/core/proxy/generated/CoreProxyClients.g.dart';
import 'package:operit2/core/proxy/generated/CoreProxyModels.g.dart' as core;
import 'package:operit2/data/preferences/UserPreferencesManager.dart';
import 'package:operit2/l10n/generated/app_localizations.dart';
import 'package:operit2/ui/features/settings/components/SettingsSatinControls.dart';
import 'package:operit2/ui/features/settings/tts/TtsSettingsPanel.dart';
import 'package:operit2/ui/theme/OperitTheme.dart';

/// Exercises creation of a file-only speech recognition preset through settings.
void main() {
  setUp(AppToastController.instance.reset);
  tearDown(AppToastController.instance.reset);

  testWidgets('DeepSeek saves without a model and keeps selection explicit', (
    tester,
  ) async {
    final bridge = _SttPresetBridge();
    await _pumpSection(tester, bridge);
    final l10n = _sectionLocalizations(tester);
    await _chooseProvider(tester, l10n, 'DeepSeek');
    expect(find.text(l10n.speechModelNotNeeded), findsOneWidget);
    final apiKey = find.byWidgetPredicate(
      (widget) =>
          widget is TextField && widget.decoration?.labelText == 'API Key',
    );
    await tester.enterText(apiKey, 'test-key');
    await tester.tap(find.widgetWithText(FilledButton, l10n.save));
    await tester.pumpAndSettle();

    final config = bridge.saved!;
    expect(config.providerType, 'DEEPSEEK_STT');
    expect(config.model, isEmpty);
    expect(config.modelFieldName, isEmpty);
    expect(config.languageFieldName, isEmpty);
    expect(config.endpoint, 'https://api.deepseek.com/v1/tools/asr');
    expect(config.apiKey, 'test-key');
    expect(bridge.methods, isNot(contains('setCurrentSttConfigId')));
    expect(tester.takeException(), isNull);
  });

  testWidgets('MiMo saves the JSON audio preset from the provider picker', (
    tester,
  ) async {
    final bridge = _SttPresetBridge();
    await _pumpSection(tester, bridge);
    final l10n = _sectionLocalizations(tester);
    await _chooseProvider(tester, l10n, '小米 MiMo');
    await tester.tap(find.widgetWithText(FilledButton, l10n.save));
    await tester.pumpAndSettle();

    final config = bridge.saved!;
    expect(config.providerType, 'MIMO_STT');
    expect(config.model, 'mimo-v2.5-asr');
    expect(config.fileFieldName, isEmpty);
    expect(config.requestBody, contains('{audioDataUrl}'));
    expect(config.responseTextJsonPath, r'$.choices[0].message.content');
    expect(tester.takeException(), isNull);
  });

  testWidgets('global STT selection keeps the expanded list and scroll offset', (
    tester,
  ) async {
    final bridge = _SttPresetBridge();
    await _pumpSection(
      tester,
      bridge,
      padding: const EdgeInsets.only(top: 900, bottom: 280),
    );
    final l10n = _sectionLocalizations(tester);
    await _chooseProvider(tester, l10n, 'DeepSeek');
    await tester.tap(find.widgetWithText(FilledButton, l10n.save));
    await tester.pumpAndSettle();

    final card = find.byType(SatinCollapsibleSectionCard);
    final state = tester.state(card);
    await tester.ensureVisible(find.text('DeepSeek'));
    await tester.pumpAndSettle();
    final offset = Scrollable.of(tester.element(card)).position.pixels;
    expect(offset, greaterThan(0));
    await tester.tap(find.text('DeepSeek'));
    await tester.pumpAndSettle();
    final beforeSelection = bridge.methods.length;
    await tester.tap(find.text(l10n.speechSetGlobal));
    await tester.pumpAndSettle();
    await tester.tap(find.byIcon(Icons.close_rounded));
    await tester.pumpAndSettle();

    expect(bridge.methods.skip(beforeSelection), ['setCurrentSttConfigId']);
    expect(tester.state(card), same(state));
    expect(Scrollable.of(tester.element(card)).position.pixels, offset);
    expect(find.text(l10n.speechGlobalActive), findsOneWidget);
  });

  for (final editing in <bool>[false, true]) {
    testWidgets(
      '${editing ? 'editing' : 'creating'} STT saves after its section is removed',
      (tester) async {
        final bridge = _SttPresetBridge();
        final visible = await _pumpSection(tester, bridge);
        final l10n = _sectionLocalizations(tester);
        await _chooseProvider(tester, l10n, 'DeepSeek');
        if (editing) {
          await tester.tap(find.widgetWithText(FilledButton, l10n.save));
          await tester.pumpAndSettle();
          await tester.tap(find.text('DeepSeek'));
          await tester.pumpAndSettle();
        }
        final sectionState = tester.state(find.byType(SttProviderSection));
        visible.value = false;
        await tester.pumpAndSettle();
        expect(sectionState.mounted, isFalse);
        expect(find.byType(Dialog), findsOneWidget);

        final callsBeforeSave = bridge.methods.length;
        await tester.tap(find.widgetWithText(FilledButton, l10n.save));
        await tester.pumpAndSettle();

        expect(bridge.saved?.providerType, 'DEEPSEEK_STT');
        expect(bridge.methods.skip(callsBeforeSave), <String>[
          editing ? 'updateSttConfig' : 'createSttConfig',
        ]);
        expect(tester.takeException(), isNull);
      },
    );
  }

  for (final fails in <bool>[false, true]) {
    testWidgets(
      'pending STT save ${fails ? 'failure' : 'success'} survives section removal',
      (tester) async {
        final bridge = _SttPresetBridge()
          ..saveCompletion = Completer<void>()
          ..saveError = fails ? StateError('STT save rejected') : null;
        final visible = await _pumpSection(tester, bridge);
        final l10n = _sectionLocalizations(tester);
        await _chooseProvider(tester, l10n, 'DeepSeek');
        await tester.tap(find.widgetWithText(FilledButton, l10n.save));
        await tester.pumpAndSettle();
        expect(bridge.methods.last, 'createSttConfig');
        final callsBeforeCompletion = bridge.methods.length;
        visible.value = false;
        await tester.pumpAndSettle();

        bridge.saveCompletion!.complete();
        await tester.pumpAndSettle();

        expect(bridge.saved, fails ? isNull : isNotNull);
        expect(bridge.methods, hasLength(callsBeforeCompletion));
        expect(tester.takeException(), isNull);
      },
    );
  }

  testWidgets('STT save errors are shown while the section is mounted', (
    tester,
  ) async {
    final bridge = _SttPresetBridge()
      ..saveError = StateError('STT save rejected');
    await _pumpSection(tester, bridge);
    final l10n = _sectionLocalizations(tester);
    await _chooseProvider(tester, l10n, 'DeepSeek');
    await tester.tap(find.widgetWithText(FilledButton, l10n.save));
    await tester.pumpAndSettle();

    expect(find.textContaining('STT save rejected'), findsOneWidget);
    expect(bridge.saved, isNull);
    expect(tester.takeException(), isNull);
    AppToastController.instance.clearSnackBars();
    await tester.pumpAndSettle();
  });
}

/// Opens the provider picker and selects the visible provider tile.
Future<void> _chooseProvider(
  WidgetTester tester,
  AppLocalizations l10n,
  String name,
) async {
  await tester.tap(find.byTooltip(l10n.speechAddSttProvider));
  await tester.pumpAndSettle();
  await tester.tap(find.text(name));
  await tester.pumpAndSettle();
}

/// Reads the active locale before the settings section is removed.
AppLocalizations _sectionLocalizations(WidgetTester tester) {
  return AppLocalizations.of(tester.element(find.byType(SttProviderSection)))!;
}

/// Keeps the dialog navigator alive while its settings section can be removed.
Future<ValueNotifier<bool>> _pumpSection(
  WidgetTester tester,
  _SttPresetBridge bridge, {
  EdgeInsets? padding,
}) async {
  tester.view.devicePixelRatio = 1;
  tester.view.physicalSize = const Size(800, 1200);
  addTearDown(tester.view.resetDevicePixelRatio);
  addTearDown(tester.view.resetPhysicalSize);
  final visible = ValueNotifier<bool>(true);
  addTearDown(visible.dispose);
  await tester.pumpWidget(
    OperitTheme(
      initialThemePreferenceSnapshot:
          UserPreferencesManager.defaultThemePreferenceSnapshot,
      initialThemeIsReady: false,
      unconfiguredChildEnabled: true,
      hostInteractionHostsEnabled: false,
      child: Scaffold(
        body: ValueListenableBuilder<bool>(
          valueListenable: visible,
          builder: (context, showSection, child) => showSection
              ? SingleChildScrollView(
                  padding: padding,
                  child: SttProviderSection(
                    clients: GeneratedCoreProxyClients(bridge),
                  ),
                )
              : const SizedBox.shrink(),
        ),
      ),
    ),
  );
  await tester.pumpAndSettle();
  return visible;
}

class _SttPresetBridge extends OperitRuntimeBridge {
  final methods = <String>[];
  core.SttConfig? saved;
  Completer<void>? saveCompletion;
  Object? saveError;

  /// Serves a file-only catalog and captures the configuration submitted by settings.
  @override
  Future<Uint8List> callBytes(CoreCallRequest request) async {
    methods.add(request.methodName);
    final Object? result;
    switch (request.methodName) {
      case 'getAllSttConfigs':
        result = saved == null ? <Object?>[] : <Object?>[saved!.toJson()];
      case 'getSelectedSttConfigId':
        result = null;
      case 'setCurrentSttConfigId':
        result = (request.args as Map)['id'];
      case 'getProviderCatalogEntries':
        result = <Object?>[
          const core.SttProviderCatalogEntry(
            providerTypeId: 'DEEPSEEK_STT',
            displayName: 'DeepSeek',
            defaultEndpoint: 'https://api.deepseek.com/v1/tools/asr',
            defaultModel: '',
            defaultFileFieldName: 'file',
            defaultModelFieldName: '',
            defaultLanguageFieldName: '',
            defaultRequestBody: null,
            defaultResponseTextJsonPath: r'$.text',
            defaultHeaders: [],
          ).toJson(),
          const core.SttProviderCatalogEntry(
            providerTypeId: 'MIMO_STT',
            displayName: '小米 MiMo',
            defaultEndpoint: 'https://api.xiaomimimo.com/v1/chat/completions',
            defaultModel: 'mimo-v2.5-asr',
            defaultFileFieldName: '',
            defaultModelFieldName: '',
            defaultLanguageFieldName: '',
            defaultRequestBody: '{"audio":"{audioDataUrl}"}',
            defaultResponseTextJsonPath: r'$.choices[0].message.content',
            defaultHeaders: [],
          ).toJson(),
        ];
      case 'getAvailableSttModels':
        result = <Object?>[];
      case 'createSttConfig':
      case 'updateSttConfig':
        await saveCompletion?.future;
        if (saveError case final error?) {
          throw error;
        }
        final json = Map<String, Object?>.from(
          (request.args as Map)['config'] as Map,
        );
        json['id'] = 'saved-stt';
        saved = core.SttConfig.fromJson(json);
        result = saved!.toJson();
      default:
        throw UnsupportedError('Unexpected Core call: ${request.methodName}');
    }
    return encodeCoreLink({'Ok': result});
  }

  /// Rejects push streams because this settings workflow only uses direct calls.
  @override
  Future<CorePushSink> push(CorePushRequest request) {
    throw UnsupportedError('Push streams are not used by this test');
  }

  /// Rejects watch snapshots because this settings workflow only uses direct calls.
  @override
  Future<CoreEvent> watchSnapshot(CoreWatchRequest request) {
    throw UnsupportedError('Watch snapshots are not used by this test');
  }

  /// Rejects watch streams because this settings workflow only uses direct calls.
  @override
  Stream<CoreEvent> watchStream(CoreWatchRequest request) {
    throw UnsupportedError('Watch streams are not used by this test');
  }
}
