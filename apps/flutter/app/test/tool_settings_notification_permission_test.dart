import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:operit2/core/bridge/OperitRuntimeBridge.dart';
import 'package:operit2/core/host/AppToastController.dart';
import 'package:operit2/core/link/CoreLinkCodec.dart';
import 'package:operit2/core/link/CoreLinkProtocol.dart';
import 'package:operit2/core/logging/ClientLogger.dart';
import 'package:operit2/core/proxy/generated/CoreProxyClients.g.dart';
import 'package:operit2/data/preferences/UserPreferencesManager.dart';
import 'package:operit2/ui/features/settings/components/SettingsSatinControls.dart';
import 'package:operit2/ui/features/settings/tools/ToolSettingsPanel.dart';
import 'package:operit2/ui/theme/OperitTheme.dart';

void main() {
  const channel = MethodChannel('operit/runtime');
  var status = 'Missing';
  var failRequest = false;
  Completer<void>? pendingRequest;
  var requirementAction = 'RuntimePermission';
  late List<MethodCall> requests;
  late AppLanguage previousLanguage;

  setUpAll(ClientLogger.initialize);
  setUp(() {
    previousLanguage = UserPreferencesManager.appLanguage.value;
    UserPreferencesManager.appLanguage.value = AppLanguage.chinese;
    status = 'Missing';
    failRequest = false;
    pendingRequest = null;
    requirementAction = 'RuntimePermission';
    requests = [];
    TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger
        .setMockMethodCallHandler(channel, (call) async {
          switch (call.method) {
            case 'hostOnboardingPermissionSnapshot':
              expectSync(call.arguments, {'hostId': 'macos'});
              return {
                'macos.notifications': {
                  'id': 'macos.notifications',
                  'status': status,
                },
              };
            case 'hostOnboardingRequestPermission':
              requests.add(call);
              await pendingRequest?.future;
              if (failRequest) {
                throw PlatformException(
                  code: 'MACOS_NOTIFICATION_PERMISSION_ERROR',
                  message: 'Cannot request notifications',
                );
              }
              status = 'Satisfied';
              return null;
            default:
              return null;
          }
        });
  });
  tearDown(() {
    UserPreferencesManager.appLanguage.value = previousLanguage;
    TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger
        .setMockMethodCallHandler(channel, null);
  });

  /// Mounts the real panel with controllable permission responses.
  Future<void> pumpSettings(
    WidgetTester tester, {
    _SettingsBridge? bridge,
  }) async {
    await tester.pumpWidget(
      OperitTheme(
        initialThemePreferenceSnapshot:
            UserPreferencesManager.defaultThemePreferenceSnapshot,
        initialThemeIsReady: false,
        unconfiguredChildEnabled: true,
        hostInteractionHostsEnabled: false,
        child: Scaffold(
          body: ToolSettingsPanel(
            clients: GeneratedCoreProxyClients(
              bridge ?? _SettingsBridge(requirementAction),
            ),
          ),
        ),
      ),
    );
    await tester.pumpAndSettle();
  }

  /// Checks the selected segment independently of its animated decoration.
  void expectMode(WidgetTester tester, IconData icon) {
    final selector = tester.widget<SatinSegmentedControl>(
      find.byWidgetPredicate((widget) => widget is SatinSegmentedControl),
    );
    expect(
      selector.value,
      selector.items.singleWhere((item) => item.icon == icon).value,
    );
  }

  testWidgets(
    'permission selection stays visible while its refresh is pending',
    (tester) async {
      final bridge = _SettingsBridge(requirementAction);
      final refresh = Completer<void>();
      await pumpSettings(tester, bridge: bridge);
      bridge.beforePermissionRead = () => refresh.future;

      await tester.tap(find.byIcon(Icons.verified_user_outlined));
      for (var frame = 0; frame < 4; frame++) {
        await tester.pump(const Duration(milliseconds: 20));
        expectMode(tester, Icons.verified_user_outlined);
      }
      refresh.complete();
      await tester.pumpAndSettle();
      expectMode(tester, Icons.verified_user_outlined);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets('notification permission uses the app language', (tester) async {
    UserPreferencesManager.appLanguage.value = AppLanguage.french;
    await pumpSettings(tester);
    expect(
      find.text(
        'Autorise Operit à vous avertir lorsqu’une réponse de l’IA '
        'est prête ou qu’un outil demande votre accord.',
      ),
      findsOneWidget,
    );
  });

  testWidgets('disabled mode is selectable and persisted', (tester) async {
    final bridge = _SettingsBridge(requirementAction);
    await pumpSettings(tester, bridge: bridge);

    await tester.tap(find.byIcon(Icons.block_outlined));
    await tester.pumpAndSettle();

    expectMode(tester, Icons.block_outlined);
    expect(bridge.permissionMode, 'Disabled');
    expect(find.text('AI 不能使用工具，提示词中也不会包含工作区信息。'), findsOneWidget);
    expect(tester.takeException(), isNull);
  });

  testWidgets(
    'an earlier save acknowledgement cannot replace the latest choice',
    (tester) async {
      final bridge = _SettingsBridge(requirementAction);
      final firstSave = Completer<void>();
      final lastSave = Completer<void>();
      final refresh = Completer<void>();
      await pumpSettings(tester, bridge: bridge);
      bridge.beforePermissionRead = () => refresh.future;
      bridge.afterPermissionSave = (mode) =>
          mode == 'Full' ? firstSave.future : lastSave.future;

      await tester.tap(find.byIcon(Icons.verified_user_outlined));
      await tester.pump();
      await tester.tap(find.byIcon(Icons.edit_note_rounded));
      await tester.pump();
      firstSave.complete();
      await tester.pump(const Duration(milliseconds: 20));
      expectMode(tester, Icons.edit_note_rounded);
      lastSave.complete();
      await tester.pump(const Duration(milliseconds: 20));
      expectMode(tester, Icons.edit_note_rounded);
      refresh.complete();
      await tester.pumpAndSettle();
      expectMode(tester, Icons.edit_note_rounded);
      expect(bridge.permissionMode, 'WorkspaceWrite');
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'stale lifecycle reads are ignored and later external changes refresh',
    (tester) async {
      final bridge = _SettingsBridge(requirementAction);
      final oldRead = Completer<void>();
      final newRead = Completer<void>();
      var reads = 0;
      await pumpSettings(tester, bridge: bridge);
      bridge.beforePermissionRead = () =>
          ++reads == 1 ? oldRead.future : newRead.future;
      tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.paused);
      tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.resumed);
      await tester.pump();
      expect(reads, 1);

      await tester.tap(find.byIcon(Icons.verified_user_outlined));
      await tester.pump();
      expect(reads, 2);
      newRead.complete();
      await tester.pumpAndSettle();
      oldRead.complete();
      await tester.pumpAndSettle();
      expectMode(tester, Icons.verified_user_outlined);

      bridge.beforePermissionRead = null;
      bridge.permissionMode = 'WorkspaceWrite';
      tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.paused);
      tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.resumed);
      await tester.pumpAndSettle();
      expectMode(tester, Icons.edit_note_rounded);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets('the latest permission choice is saved after leaving the page', (
    tester,
  ) async {
    final bridge = _SettingsBridge(requirementAction);
    final firstSave = Completer<void>();
    await pumpSettings(tester, bridge: bridge);
    bridge.afterPermissionSave = (mode) async {
      if (mode == 'Full') await firstSave.future;
    };
    await tester.tap(find.byIcon(Icons.verified_user_outlined));
    await tester.pump();
    await tester.tap(find.byIcon(Icons.edit_note_rounded));
    await tester.pump();
    await tester.pumpWidget(const SizedBox.shrink());
    firstSave.complete();
    await tester.pumpAndSettle();
    expect(bridge.permissionMode, 'WorkspaceWrite');
    expect(tester.takeException(), isNull);
  });

  /// Verifies tool review switches persist through the permission preferences.
  testWidgets('tool review switches persist and re-enable through the page', (
    tester,
  ) async {
    final bridge = _SettingsBridge(requirementAction);
    await pumpSettings(tester, bridge: bridge);
    expect(find.text('AI 工具调用审查'), findsOneWidget);

    await tester.ensureVisible(find.text('审查高危工具'));
    await tester.tap(find.text('审查高危工具'));
    await tester.pumpAndSettle();
    expect(bridge.toolReview, <String, Object?>{
      'insideWorkspace': false,
      'outsideWorkspace': false,
      'highRiskTools': true,
    });
    expect(tester.takeException(), isNull);
    await tester.pumpWidget(const SizedBox.shrink());
  });

  testWidgets('notifications use the shared system authorization UI', (
    tester,
  ) async {
    await pumpSettings(tester);
    expect(find.text('系统授权'), findsOneWidget);
    expect(find.text('通知'), findsOneWidget);
    expect(find.text('未授予'), findsOneWidget);

    await tester.tap(find.widgetWithText(FilledButton, '去授权'));
    await tester.pumpAndSettle();

    expect(requests.single.arguments, {
      'hostId': 'macos',
      'requirementId': 'macos.notifications',
    });
    expect(find.text('未授予'), findsNothing);
    expect(find.widgetWithText(FilledButton, '已授权'), findsOneWidget);
    expect(tester.takeException(), isNull);
    await tester.pumpWidget(const SizedBox.shrink());
  });

  testWidgets(
    'rapid permission changes can return to a mode and leave settings',
    (tester) async {
      await pumpSettings(tester);
      for (final icon in [
        Icons.verified_user_outlined,
        Icons.edit_note_rounded,
        Icons.visibility_outlined,
        Icons.verified_user_outlined,
        Icons.edit_note_rounded,
        Icons.visibility_outlined,
      ]) {
        await tester.tap(find.byIcon(icon));
        await tester.pump(const Duration(milliseconds: 20));
        expect(tester.takeException(), isNull);
      }
      await tester.pumpWidget(const SizedBox.shrink());
      await tester.pumpAndSettle();
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets('returning from system settings refreshes the authorization', (
    tester,
  ) async {
    await pumpSettings(tester);
    expect(find.text('未授予'), findsOneWidget);

    tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.paused);
    status = 'Satisfied';
    tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.resumed);
    await tester.pumpAndSettle();

    expect(find.text('未授予'), findsNothing);
    expect(find.widgetWithText(FilledButton, '已授权'), findsOneWidget);
    expect(requests, isEmpty);
    expect(tester.takeException(), isNull);
    await tester.pumpWidget(const SizedBox.shrink());
  });

  testWidgets(
    'pending authorization disables repeated requests across refreshes',
    (tester) async {
      pendingRequest = Completer<void>();
      await pumpSettings(tester);
      final button = find.widgetWithText(FilledButton, '去授权');
      await tester.tap(button);
      await tester.pump();
      expect(requests, hasLength(1));
      expect(tester.widget<FilledButton>(button).onPressed, isNull);

      tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.paused);
      tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.resumed);
      await tester.pumpAndSettle();
      expect(tester.widget<FilledButton>(button).onPressed, isNull);
      expect(requests, hasLength(1));

      pendingRequest!.complete();
      await tester.pumpAndSettle();
      expect(find.widgetWithText(FilledButton, '已授权'), findsOneWidget);
      expect(requests, hasLength(1));
      expect(tester.takeException(), isNull);
      await tester.pumpWidget(const SizedBox.shrink());
    },
  );

  for (final state in ['Missing', 'Satisfied', 'Unavailable']) {
    testWidgets('system settings remain manageable when status is $state', (
      tester,
    ) async {
      status = state;
      requirementAction = 'OpenSystemSettings';
      await pumpSettings(tester);

      final button = find.widgetWithText(
        FilledButton,
        state == 'Satisfied' ? '已授权' : '打开设置',
      );
      expect(tester.widget<FilledButton>(button).onPressed, isNotNull);
      await tester.tap(button);
      await tester.pumpAndSettle();

      expect(requests, hasLength(1));
      expect(requests.single.arguments, {
        'hostId': 'macos',
        'requirementId': 'macos.notifications',
      });
      expect(find.widgetWithText(FilledButton, '已授权'), findsOneWidget);
      expect(tester.takeException(), isNull);
      await tester.pumpWidget(const SizedBox.shrink());
    });
  }

  testWidgets('system request errors stay in the authorization page', (
    tester,
  ) async {
    failRequest = true;
    await pumpSettings(tester);
    await tester.tap(find.widgetWithText(FilledButton, '去授权'));
    await tester.pumpAndSettle();

    expect(find.text('未授予'), findsOneWidget);
    expect(find.textContaining('授权失败：'), findsOneWidget);
    expect(find.textContaining('PlatformException('), findsNothing);
    expect(find.textContaining('Cannot request notifications'), findsOneWidget);
    AppToastController.instance.clearSnackBars();
    expect(tester.takeException(), isNull);
    await tester.pumpWidget(const SizedBox.shrink());
  });
}

class _SettingsBridge extends OperitRuntimeBridge {
  _SettingsBridge(this.requirementAction);

  final String requirementAction;
  String permissionMode = 'ReadOnly';
  Map<String, Object?> toolReview = <String, Object?>{
    'insideWorkspace': false,
    'outsideWorkspace': false,
    'highRiskTools': false,
  };
  Future<void> Function()? beforePermissionRead;
  Future<void> Function(String)? afterPermissionSave;

  /// Models committed writes separately from delayed transport acknowledgements.
  @override
  Future<Uint8List> callBytes(CoreCallRequest request) async {
    if (request.methodName == 'saveToolReviewSettings') {
      toolReview = Map<String, Object?>.from(
        (request.args as Map)['settings'] as Map,
      );
      return encodeCoreLink({'Ok': null});
    }
    if (request.methodName == 'getToolReviewSettings') {
      return encodeCoreLink({'Ok': toolReview});
    }
    if (request.methodName == 'saveAiPermissionMode') {
      permissionMode = (request.args as Map)['mode'] as String;
      await afterPermissionSave?.call(permissionMode);
      return encodeCoreLink({'Ok': null});
    }
    if (request.methodName == 'getAiPermissionMode') {
      final value = permissionMode;
      await beforePermissionRead?.call();
      return encodeCoreLink({'Ok': value});
    }
    final Object value = switch (request.methodName) {
      'runtimeHostDescriptor' => {
        'id': 'macos',
        'displayName': 'macOS',
        'platform': 'Macos',
        'privilege': 'Normal',
        'isolation': 'None',
        'pathStyleDescriptionEn': '',
        'pathStyleDescriptionCn': '',
        'examplePaths': <Object?>[],
        'usesEnvironmentParameter': false,
        'environmentParameterDescriptionEn': '',
        'environmentParameterDescriptionCn': '',
        'capabilities': ['system.notifications.send'],
        'structuredCapabilities': <Object?>[],
        'workspaceRoots': <Object?>[],
        for (final field in [
          'fileSystemHost',
          'webVisitHost',
          'systemOperationHost',
          'audioPlaybackHost',
          'ttsSynthesisHost',
          'ttsPlaybackHost',
          'systemTtsPlaybackHost',
          'managedRuntimeHost',
          'runtimeStorageHost',
          'runtimeSqliteHost',
          'browserAutomationHost',
          'composeDslWebViewHost',
          'terminalHost',
          'hostRuntimeEventHost',
        ])
          field: true,
        'onboardingRequirements': [
          {
            'id': 'macos.notifications',
            'title': '通知',
            'description': '允许 Operit 发送回复完成和工具批准通知。',
            'capabilityIds': ['system.notifications.send'],
            'isRequired': true,
            'status': 'Missing',
            'action': requirementAction,
          },
        ],
      },
      'getMcpStartupTimeoutSeconds' => 30,
      'getToolPkgPreHookTimeoutSeconds' => 30,
      _ => throw StateError('Unexpected Core call: ${request.methodName}'),
    };
    return encodeCoreLink({'Ok': value});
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
