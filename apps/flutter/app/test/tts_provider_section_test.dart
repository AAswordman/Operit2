import 'dart:async';

import 'package:operit2/ui/features/chat/tts/TtsFloatingPanel.dart';
import 'dart:typed_data';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:operit2/core/bridge/OperitRuntimeBridge.dart';
import 'package:operit2/core/link/CoreLinkCodec.dart';
import 'package:operit2/core/link/CoreLinkProtocol.dart';
import 'package:operit2/core/proxy/generated/CoreProxyClients.g.dart';
import 'package:operit2/core/proxy/generated/CoreProxyModels.g.dart' as core;
import 'package:operit2/data/preferences/UserPreferencesManager.dart';
import 'package:operit2/l10n/generated/app_localizations.dart';
import 'package:operit2/ui/features/settings/components/SettingsSatinControls.dart';
import 'package:operit2/ui/features/settings/tts/TtsSettingsPanel.dart';
import 'package:operit2/ui/theme/OperitTheme.dart';

import 'tts_message_playback_test.dart' show testSpeechHost;

/// Verifies global voice selection preserves the existing provider widget tree.
void main() {
  testWidgets('shared TTS cleanup rules are editable in Satin', (tester) async {
    final bridge = _TtsSettingsBridge();
    await _pumpSection(tester, bridge);
    await tester.tap(find.text('TTS 供应商'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('清理正则'));
    await tester.pumpAndSettle();
    expect(find.byType(SatinModalShell), findsOneWidget);
    expect(find.text('old'), findsOneWidget);
    await tester.tap(find.text('恢复默认值'));
    await tester.pumpAndSettle();
    expect(find.text('default'), findsOneWidget);
    expect(bridge.rules, 'old');
    await tester.enterText(find.byType(TextField), 'a\nb');
    await tester.tap(find.text('保存'));
    await tester.pumpAndSettle();
    expect(bridge.rules, 'a\nb');
    expect(find.byType(SatinModalShell), findsNothing);
  });

  testWidgets('a deleted global voice can be replaced from TTS settings', (
    tester,
  ) async {
    final bridge = _TtsSettingsBridge()..currentConfigId = 'deleted';
    await _pumpSection(tester, bridge);
    await tester.tap(find.text('TTS 供应商'));
    await tester.pumpAndSettle();
    expect(find.byTooltip('添加 TTS 供应商'), findsOneWidget);
    expect(find.text('系统 TTS'), findsOneWidget);
    expect(find.text('全局当前'), findsNothing);
    expect(bridge.currentConfigId, 'deleted');
    expect(
      bridge.calls.where((c) => c.methodName == 'setCurrentTtsConfigId'),
      isEmpty,
    );

    await tester.tap(find.text('SiliconFlow'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('设为全局'));
    bridge.completeSelection();
    await tester.pumpAndSettle();
    expect(bridge.currentConfigId, 'remote');
    await tester.binding.handlePopRoute();
    await tester.pumpAndSettle();
    expect(find.text('全局当前'), findsOneWidget);
    expect(find.text('remote-model · remote-voice'), findsOneWidget);
    expect(tester.takeException(), isNull);
  });

  testWidgets('deleting a voice still refreshes a group with a stale selection', (
    tester,
  ) async {
    final bridge = _TtsSettingsBridge()..currentConfigId = 'deleted';
    await _pumpSection(tester, bridge);
    await tester.tap(find.text('TTS 供应商'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('SiliconFlow'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('remote-model · remote-voice'));
    await tester.pumpAndSettle();
    await tester.tap(find.widgetWithText(TextButton, '删除'));
    await tester.pumpAndSettle();
    expect(find.byType(Dialog), findsNothing);
    expect(find.text('TTS 供应商'), findsOneWidget);
    expect(find.text('SiliconFlow'), findsNothing);
    expect(bridge.currentConfigId, 'deleted');
    expect(tester.takeException(), isNull);
  });

  testWidgets('unsupported system voices stay saved but hidden', (tester) async {
    final bridge = _TtsSettingsBridge()..systemSpeech = false;
    await _pumpSection(tester, bridge);
    await tester.tap(find.text('TTS 供应商'));
    await tester.pumpAndSettle();
    expect(find.text('SiliconFlow'), findsOneWidget);
    expect(find.text('系统 TTS'), findsNothing);
    await tester.tap(find.byTooltip('添加 TTS 供应商'));
    await tester.pumpAndSettle();
    expect(find.text('HTTP TTS'), findsOneWidget);
    expect(find.text('系统 TTS'), findsNothing);
    expect(bridge.currentConfigId, 'system');
  });

  testWidgets('local TTS groups isolate model IDs and versions', (tester) async {
    final bridge = _TtsSettingsBridge();
    for (final model in ['one@v1', 'one@v2', 'two@v1', 'one@v1']) {
      bridge.configs.add(_config(id: 'local-${bridge.configs.length}',
        name: '本地语音', providerType: 'LOCAL_MODEL', model: model, voice: '${bridge.configs.length}'));
    }
    await _pumpSection(tester, bridge);
    await tester.tap(find.text('TTS 供应商'));
    await tester.pumpAndSettle();
    expect(find.text('本地语音'), findsNWidgets(3));
    await tester.tap(find.text('本地语音').first);
    await tester.pumpAndSettle();
    expect(find.text('one@v1 · 2'), findsOneWidget);
    expect(find.text('one@v1 · 5'), findsOneWidget);
    expect(find.textContaining('one@v2 ·'), findsNothing);
    expect(find.textContaining('two@v1 ·'), findsNothing);
    expect(tester.takeException(), isNull);
  });

  testWidgets('HTTP TTS reports missing JSON fields before saving', (tester,
  ) async {
    final bridge = _TtsSettingsBridge();
    await _pumpSection(tester, bridge);
    await tester.tap(find.byTooltip('添加 TTS 供应商'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('HTTP TTS'));
    await tester.pumpAndSettle();

    final endpoint = find.widgetWithText(TextFormField, 'Endpoint');
    final headers = find.widgetWithText(TextFormField, 'Headers JSON');
    final pipeline = find.widgetWithText(TextFormField, '响应管道 JSON');
    final save = find.widgetWithText(FilledButton, '保存');
    await tester.enterText(endpoint, 'http://localhost/tts');
    await tester.enterText(headers, '[{"key":"X-Test","value":"1"}]');
    await tester.enterText(pipeline, '[{"type":"pick","expression":"audio"}]');
    await tester.tap(save);
    await tester.pumpAndSettle();
    expect(find.textContaining('Headers JSON.name'), findsOneWidget);
    expect(bridge.calls.where((call) => call.methodName == 'createTtsConfig'), isEmpty,
    );

    await tester.enterText(headers, '[{"name":"X-Test","value":"1"}]');
    await tester.tap(save);
    await tester.pumpAndSettle();
    expect(find.textContaining('响应管道 JSON[1].path'), findsOneWidget);
    await tester.enterText(pipeline, r'[{"stepType":"parse_json","path":""},{"stepType":"pick","path":"$.audio_files[0].url"},{"stepType":"http_get","path":""}]',
    );
    await tester.tap(save);
    await tester.pumpAndSettle();
    final saved = bridge.configs.last;
    expect(saved.providerType, 'HTTP_TTS');
    expect(saved.apiKey, isEmpty);
    expect(saved.model, isEmpty);
    expect(saved.responsePipeline[1].path, r'$.audio_files[0].url');
    expect(tester.takeException(), isNull);
  });

  testWidgets(
    'single-layer cards open workspace and update global selection',
    (tester,
  ) async {
      final bridge = _TtsSettingsBridge();
      await _pumpSection(tester, bridge);
      await tester.tap(find.text('TTS 供应商'));
      await tester.pumpAndSettle();

      final sectionState = tester.state(
        find.byType(SatinCollapsibleSectionCard),
      );
      final sectionSize = tester.getSize(find.byType(TtsProviderSection));
      expect(find.text('系统 TTS'), findsOneWidget);
      expect(find.text('系统默认音色'), findsOneWidget);
      expect(find.text('SiliconFlow'), findsOneWidget);
      expect(find.text('remote-model · remote-voice'), findsNothing);
      expect(find.text('全局当前'), findsOneWidget);

      await tester.tap(find.text('SiliconFlow'));
      await tester.pumpAndSettle();
      expect(find.byType(Dialog), findsOneWidget);
      expect(find.text('remote-model · remote-voice'), findsOneWidget);

      final initialReads = bridge.calls.length;
      await tester.tap(find.text('设为全局'));
      await tester.pump();
      expect(bridge.calls, hasLength(initialReads + 1));
      expect(bridge.calls.last.methodName, 'setCurrentTtsConfigId');
      expect(bridge.calls.last.args, <String, Object?>{'id': 'remote'});

      bridge.completeSelection();
      await tester.pumpAndSettle();
      expect(find.text('全局当前'), findsWidgets);
      expect(
        tester.state(find.byType(SatinCollapsibleSectionCard)),
        same(sectionState),
      );
      expect(tester.getSize(find.byType(TtsProviderSection)), sectionSize);
      expect(tester.takeException(), isNull);
    });

  testWidgets(
    'inactive TTS deletion uses only the independent configuration manager',
    (tester) async {
      final bridge = _TtsSettingsBridge();
      await _pumpSection(tester, bridge);
      await tester.tap(find.text('TTS 供应商'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('SiliconFlow'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('remote-model · remote-voice'));
      await tester.pumpAndSettle();

      expect(find.widgetWithText(TextButton, '删除'), findsOneWidget);
      await tester.tap(find.widgetWithText(TextButton, '删除'));
      await tester.pumpAndSettle();

      final deletions = bridge.calls.where(
        (call) => call.methodName == 'deleteTtsConfig',
      );
      expect(deletions, hasLength(1));
      expect(deletions.single.args, <String, Object?>{'id': 'remote'});
      expect(bridge.configs.map((config) => config.id), <String>['system']);
      expect(bridge.currentConfigId, 'system');
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'the independent current TTS configuration still cannot be deleted',
    (tester) async {
      final bridge = _TtsSettingsBridge();
      await _pumpSection(tester, bridge);
      await tester.tap(find.text('TTS 供应商'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('系统 TTS'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('系统默认音色').last);
      await tester.pumpAndSettle();

      final l10n = AppLocalizations.of(
        tester.element(find.byType(TtsProviderSection)),
      )!;
      expect(
        find.text(l10n.settingsTtsCurrentConfigCannotDelete),
        findsOneWidget,
      );
      expect(find.widgetWithText(TextButton, '删除'), findsNothing);
      expect(
        bridge.calls.where((call) => call.methodName == 'deleteTtsConfig'),
        isEmpty,
      );
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets('a pending selection can complete after the section is removed', (
    tester,
  ) async {
    final bridge = _TtsSettingsBridge();
    await _pumpSection(tester, bridge);
    await tester.tap(find.text('TTS 供应商'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('SiliconFlow'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('设为全局'));

    await tester.pumpWidget(const SizedBox.shrink());
    bridge.completeSelection();
    await tester.pump();
    expect(tester.takeException(), isNull);
  });

  testWidgets('closing a preview dismisses it during pending host playback', (
    tester,
  ) async {
    final bridge = _TtsSettingsBridge();
    await _pumpSection(tester, bridge);
    await tester.tap(find.text('TTS 供应商'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('SiliconFlow'));
    await tester.pumpAndSettle();

    final preview = find.byTooltip('试听');
    final close = find.descendant(
      of: find.byType(TtsFloatingPanel),
      matching: find.byTooltip('关闭'),
    );
    await tester.tap(preview);
    await tester.pump();
    expect(bridge.calls.last.methodName, 'playAudio');
    expect(close, findsOneWidget);

    await tester.tap(close);
    await tester.pump();
    expect(bridge.calls.last.methodName, 'stopSpeech');
    expect(close, findsNothing);
    expect(preview, findsOneWidget);

    bridge.playbackGate.complete();
    bridge.stopGate.complete();
    await tester.pumpAndSettle();
    expect(close, findsNothing);
    expect(find.byType(SnackBar), findsNothing);
    expect(
      bridge.calls.where((call) => call.methodName == 'stopSpeech'),
      hasLength(2),
    );

    bridge.playbackGate = Completer<void>();
    await tester.tap(preview);
    await tester.pump();
    expect(close, findsOneWidget);
    await tester.tap(close);
    bridge.playbackGate.complete();
    await tester.pumpAndSettle();
    expect(close, findsNothing);
    expect(find.byType(SnackBar), findsNothing);
  });
}

/// Mounts the same initially collapsed TTS section used by model settings.
Future<void> _pumpSection(
  WidgetTester tester,
  _TtsSettingsBridge bridge,
) async {
  tester.view.devicePixelRatio = 1;
  tester.view.physicalSize = const Size(600, 1200);
  tester.platformDispatcher.localesTestValue = const [Locale('zh')];
  addTearDown(tester.view.resetDevicePixelRatio);
  addTearDown(tester.view.resetPhysicalSize);
  addTearDown(tester.platformDispatcher.clearLocalesTestValue);
  await tester.pumpWidget(
    OperitTheme(
      initialThemePreferenceSnapshot:
          UserPreferencesManager.defaultThemePreferenceSnapshot,
      initialThemeIsReady: false,
      unconfiguredChildEnabled: true,
      hostInteractionHostsEnabled: false,
      child: Scaffold(
        body: SingleChildScrollView(
          child: TtsProviderSection(
            clients: GeneratedCoreProxyClients(bridge),
            initiallyExpanded: false,
          ),
        ),
      ),
    ),
  );
  await tester.pumpAndSettle();
}

/// Creates a complete voice configuration for the generated Core protocol.
core.CoreOperitModelTtsConfigTtsConfig _config({
  required String id,
  required String name,
  required String providerType,
  String model = '',
  String voice = '',
}) {
  return core.CoreOperitModelTtsConfigTtsConfig(
    id: id,
    name: name,
    providerType: providerType,
    endpoint: '',
    apiKey: '',
    model: model,
    voice: voice,
    responseFormat: 'wav',
    speed: 1,
    httpMethod: 'POST',
    requestBody: '',
    contentType: 'application/json',
    headers: const [],
    responsePipeline: const [],
    createdAt: 0,
    updatedAt: 0,
  );
}

/// Implements only independent TTS configuration calls and rejects domain lookups.
class _TtsSettingsBridge extends OperitRuntimeBridge {
  bool systemSpeech = true;
  final List<CoreCallRequest> calls = <CoreCallRequest>[];
  final List<core.CoreOperitModelTtsConfigTtsConfig> configs =
      <core.CoreOperitModelTtsConfigTtsConfig>[
        _config(id: 'system', name: '系统 TTS', providerType: 'SYSTEM_TTS'),
        _config(
          id: 'remote',
          name: 'SiliconFlow',
          providerType: 'SILICONFLOW_TTS',
          model: 'remote-model',
          voice: 'remote-voice',
        ),
      ];
  String rules = 'old';
  String currentConfigId = 'system';
  late Completer<Uint8List> selection;
  late String requestedConfigId;
  Completer<void> playbackGate = Completer<void>();
  final stopGate = Completer<void>();

  /// Completes persistence separately from the button tap to expose loading frames.
  void completeSelection() {
    currentConfigId = requestedConfigId;
    selection.complete(encodeCoreLink({'Ok': currentConfigId}));
  }

  /// Records exact method calls and returns encoded Core response values.
  @override
  Future<Uint8List> callBytes(CoreCallRequest request) async {
    calls.add(request);
    final Object? result;
    switch (request.methodName) {
      case 'runtimeHostDescriptor':
        result = testSpeechHost(systemSpeech: systemSpeech).toJson();
      case 'getTtsConfig':
        final id = (request.args as Map)['id'] as String;
        result = configs.singleWhere((config) => config.id == id).toJson();
      case 'synthesizeWithConfig':
        result = const core.TtsSynthesisResult(
          audioPaths: ['runtime:audio/preview.wav'],
          audioStoragePaths: ['audio/preview.wav'],
        ).toJson();
      case 'playAudio':
        await playbackGate.future;
        result = const core.TtsPlaybackResult(
          path: 'runtime:audio/preview.wav',
          started: true,
          details: 'Started',
        ).toJson();
      case 'stopSpeech':
        await stopGate.future;
        result = const core.TtsHostPlaybackResult(
          path: '',
          active: false,
          paused: false,
          details: 'Stopped',
        ).toJson();
      case 'getAllTtsConfigs':
        result = configs.map((config) => config.toJson()).toList();
      case 'getTtsCleanerRules':
        result = rules;
      case 'getDefaultTtsCleanerRules':
        result = 'default';
      case 'setTtsCleanerRules':
        rules = (request.args as Map)['rules'] as String;
        result = null;
      case 'getCurrentTtsConfigId':
        if (!configs.any((config) => config.id == currentConfigId)) {
          return encodeCoreLink({
            'Err': {
              'code': 'COMMAND_ERROR',
              'message': 'current tts config not found: $currentConfigId',
            },
          });
        }
        result = currentConfigId;
      case 'getProviderCatalogEntries':
        result = <Object?>[
          const core.TtsProviderCatalogEntry(
            providerTypeId: 'HTTP_TTS',
            displayName: 'HTTP TTS',
            defaultEndpoint: '',
            defaultModel: '',
            defaultResponseFormat: 'wav',
            defaultHttpMethod: 'POST',
            defaultContentType: 'application/x-www-form-urlencoded',
            defaultRequestBody: 'text={text}',
            defaultHeaders: [],
            defaultResponsePipeline: [],
            operations: [],
          ).toJson(),
          const core.TtsProviderCatalogEntry(
            providerTypeId: 'SYSTEM_TTS',
            displayName: '系统 TTS',
            defaultEndpoint: '',
            defaultModel: '',
            defaultResponseFormat: 'wav',
            defaultHttpMethod: 'POST',
            defaultContentType: 'application/json',
            defaultRequestBody: '',
            defaultHeaders: [],
            defaultResponsePipeline: [],
            operations: [],
          ).toJson(),
        ];
      case 'deleteTtsConfig':
        final id = (request.args as Map)['id'] as String;
        if (id == currentConfigId) {
          throw StateError('The current TTS configuration cannot be deleted');
        }
        final count = configs.length;
        configs.removeWhere((config) => config.id == id);
        result = configs.length != count;
      case 'createTtsConfig':
        final args = request.args as Map<String, Object?>;
        final saved = <String, Object?>{
          ...args['config'] as Map<String, Object?>,
          'id': 'custom',
        };
        configs.add(core.CoreOperitModelTtsConfigTtsConfig.fromJson(saved));
        result = saved;
      case 'setCurrentTtsConfigId':
        requestedConfigId = (request.args as Map)['id'] as String;
        selection = Completer<Uint8List>();
        return selection.future;
      default:
        throw UnsupportedError('Unexpected Core call: ${request.methodName}');
    }
    return encodeCoreLink({'Ok': result});
  }

  /// Rejects push streams because voice selection only issues direct calls.
  @override
  Future<CorePushSink> push(CorePushRequest request) {
    throw UnsupportedError('Push streams are not used by this test');
  }

  /// Rejects watch snapshots because this section loads data through direct calls.
  @override
  Future<CoreEvent> watchSnapshot(CoreWatchRequest request) {
    throw UnsupportedError('Watch snapshots are not used by this test');
  }

  /// Rejects watch streams because this section loads data through direct calls.
  @override
  Stream<CoreEvent> watchStream(CoreWatchRequest request) {
    throw UnsupportedError('Watch streams are not used by this test');
  }
}
