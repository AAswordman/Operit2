import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:operit2/core/bridge/OperitRuntimeBridge.dart';
import 'package:operit2/core/link/CoreLinkCodec.dart';
import 'package:operit2/core/link/CoreLinkProtocol.dart';
import 'package:operit2/core/proxy/generated/CoreProxyClients.g.dart';
import 'package:operit2/core/proxy/generated/CoreProxyModels.g.dart' as core;
import 'package:operit2/core/logging/ClientLogger.dart';
import 'package:operit2/data/preferences/UserPreferencesManager.dart';
import 'package:operit2/l10n/AppLocalization.dart';
import 'package:operit2/ui/common/host_permission_copy.dart';
import 'package:operit2/ui/theme/OperitTheme.dart';
import 'package:operit2/ui/features/onboarding/OnboardingStartupRoute.dart';
import 'package:operit2/ui/features/settings/tools/ToolSettingsPanel.dart';

const _storage = core.HostOnboardingRequirement(
  id: 'android.fileManagement',
  title: '文件管理',
  description: 'Host 需要文件管理授权来读取和写入用户选择的 Android 共享存储目录。',
  capabilityIds: ['fs.read', 'fs.write', 'fs.search', 'fs.archive'],
  isRequired: true,
  status: core.HostRequirementStatus.missing,
  action: core.HostRequirementAction.openSystemSettings,
);

const _custom = core.HostOnboardingRequirement(
  id: 'android.vendorPermission',
  title: 'Autorisation personnalisée du fabricant',
  description: 'Le texte provient du système hôte.',
  capabilityIds: [],
  isRequired: true,
  status: core.HostRequirementStatus.unavailable,
  action: core.HostRequirementAction.none,
);

const _requirements = [_storage, _custom];
const _titleFr = 'Gestion des fichiers';
const _descriptionFr =
    'Autorisez la lecture et l’écriture dans les dossiers de stockage partagé Android que vous sélectionnez.';

Widget _app(Widget page, String locale) => MaterialApp(
  locale: Locale(locale),
  localizationsDelegates: AppLocalizations.localizationsDelegates,
  supportedLocales: AppLocalizations.supportedLocales,
  home: Scaffold(body: page),
);

void main() {
  setUpAll(ClientLogger.initialize);

  test(
    'every built-in Android permission resolves copy in all app locales',
    () {
      const ids = [
        'android.fileManagement',
        'android.notifications',
        'android.appList',
        'android.usageStats',
        'android.writeSettings',
        'android.location',
        'android.bluetooth',
        'android.overlay',
        'android.batteryOptimization',
        'android.accessibility',
        'android.shizuku',
        'android.root',
      ];
      for (final locale in AppLocalizations.supportedLocales) {
        final l10n = lookupAppLocalizations(locale);
        for (final id in ids) {
          final copy = hostPermissionCopy(
            l10n,
            id,
            fallbackTitle: 'Host title',
            fallbackDescription: 'Host description',
          );
          expect(
            copy.title,
            isNot(anyOf(isEmpty, 'Host title')),
            reason: '$locale:$id',
          );
          expect(
            copy.description,
            isNot(anyOf(isEmpty, 'Host description')),
            reason: '$locale:$id',
          );
        }
      }
    },
  );

  testWidgets(
    'onboarding strings follow the app locale without changing permission actions',
    (tester) async {
      final requested = <String>[];
      var refreshes = 0;
      final page = buildOnboardingPermissionPageForTest(
        requirements: _requirements,
        onRefresh: () => refreshes++,
        onRequest: requested.add,
      );
      await tester.pumpWidget(_app(page, 'fr'));
      await tester.pumpAndSettle();

      expect(find.text('Autorisations système'), findsOneWidget);
      expect(find.text(_titleFr), findsOneWidget);
      expect(find.text(_descriptionFr), findsOneWidget);
      expect(find.text(_storage.title), findsNothing);
      expect(find.text(_custom.title), findsOneWidget);
      expect(find.text(_custom.description), findsOneWidget);
      final open = find.widgetWithText(TextButton, 'Ouvrir les paramètres');
      final noAction = find.widgetWithText(
        TextButton,
        'Aucune action nécessaire',
      );
      expect(tester.widget<TextButton>(noAction).onPressed, isNull);
      await tester.tap(open);
      expect(requested, ['android.fileManagement']);
      final refresh = find.byIcon(Icons.refresh_rounded);
      await tester.ensureVisible(refresh);
      await tester.tap(refresh);
      expect(refreshes, 1);

      await tester.pumpWidget(_app(page, 'en'));
      await tester.pumpAndSettle();
      expect(find.text('File management'), findsOneWidget);
      expect(find.text(_titleFr), findsNothing);
      expect(find.text(_custom.title), findsOneWidget);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'settings localizes the same card and sends the original host requirement ID',
    (tester) async {
      tester.view.physicalSize = const Size(1200, 1000);
      tester.view.devicePixelRatio = 1;
      addTearDown(tester.view.resetPhysicalSize);
      addTearDown(tester.view.resetDevicePixelRatio);

      const channel = MethodChannel('operit/runtime');
      final messenger =
          TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger;
      final requests = <Object?>[];
      var status = 'Missing';
      messenger.setMockMethodCallHandler(channel, (call) async {
        switch (call.method) {
          case 'hostOnboardingPermissionSnapshot':
            expect(call.arguments, {'hostId': 'android'});
            return {
              _storage.id: {'status': status},
              _custom.id: {'status': 'Unavailable'},
            };
          case 'hostOnboardingRequestPermission':
            requests.add(call.arguments);
            status = 'Satisfied';
            return null;
          default:
            throw StateError('Unexpected platform call: ${call.method}');
        }
      });
      addTearDown(() => messenger.setMockMethodCallHandler(channel, null));

      final previous = UserPreferencesManager.appLanguage.value;
      UserPreferencesManager.appLanguage.value = AppLanguage.french;
      addTearDown(() => UserPreferencesManager.appLanguage.value = previous);
      await tester.pumpWidget(
        OperitTheme(
          initialThemePreferenceSnapshot:
              UserPreferencesManager.defaultThemePreferenceSnapshot,
          initialThemeIsReady: false,
          unconfiguredChildEnabled: true,
          hostInteractionHostsEnabled: false,
          child: Scaffold(
            body: ToolSettingsPanel(
              clients: GeneratedCoreProxyClients(_PermissionBridge()),
            ),
          ),
        ),
      );
      await tester.pumpAndSettle();

      expect(find.text(_titleFr), findsOneWidget);
      expect(find.text(_descriptionFr), findsOneWidget);
      expect(find.text(_storage.description), findsNothing);
      expect(find.text(_custom.title), findsOneWidget);
      expect(find.text(_custom.description), findsOneWidget);
      final open = find.widgetWithText(FilledButton, 'Ouvrir les paramètres');
      await tester.ensureVisible(open);
      await tester.tap(open);
      await tester.pumpAndSettle();

      expect(requests, [
        {'hostId': 'android', 'requirementId': 'android.fileManagement'},
      ]);
      expect(find.widgetWithText(FilledButton, 'Accordée'), findsOneWidget);
      expect(tester.takeException(), isNull);
    },
  );
}

/// Supplies real wire shapes while keeping native permissions out of widget tests.
class _PermissionBridge extends OperitRuntimeBridge {
  @override
  Future<Uint8List> callBytes(CoreCallRequest request) async {
    final Object result = switch (request.methodName) {
      'runtimeHostDescriptor' => {
        'id': 'android',
        'displayName': 'Android',
        'platform': 'Android',
        'privilege': 'Normal',
        'isolation': 'None',
        'pathStyleDescriptionEn': '',
        'pathStyleDescriptionCn': '',
        'examplePaths': [],
        'usesEnvironmentParameter': false,
        'environmentParameterDescriptionEn': '',
        'environmentParameterDescriptionCn': '',
        'capabilities': _storage.capabilityIds,
        'structuredCapabilities': [],
        'onboardingRequirements': _requirements
            .map((value) => value.toJson())
            .toList(),
        'workspaceRoots': [],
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
      },
      'getAiPermissionMode' => 'ReadOnly',
      'getMcpStartupTimeoutSeconds' || 'getToolPkgPreHookTimeoutSeconds' => 30,
      _ => throw StateError('Unexpected Core call: ${request.methodName}'),
    };
    return encodeCoreLink({'Ok': result});
  }

  @override
  Stream<CoreEvent> watchStream(CoreWatchRequest request) =>
      const Stream.empty();

  @override
  Future<CoreEvent> watchSnapshot(CoreWatchRequest request) =>
      throw UnimplementedError();

  @override
  Future<CorePushSink> push(CorePushRequest request) =>
      throw UnimplementedError();
}
