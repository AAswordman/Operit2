import 'dart:convert';
import 'dart:typed_data';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:operit2/core/bridge/OperitRuntimeBridge.dart';
import 'package:operit2/core/host/AppToastController.dart';
import 'package:operit2/core/link/CoreLinkCodec.dart';
import 'package:operit2/core/link/CoreLinkProtocol.dart';
import 'package:operit2/core/logging/ClientLogger.dart';
import 'package:operit2/core/proxy/generated/CoreProxyClients.g.dart';
import 'package:operit2/core/runtime/RuntimeBootstrapManager.dart';
import 'package:operit2/data/preferences/UserPreferencesManager.dart';
import 'package:operit2/l10n/generated/app_localizations.dart';
import 'package:operit2/ui/features/settings/data/DataSettingsPanel.dart';
import 'package:operit2/ui/theme/OperitTheme.dart';
import 'package:path/path.dart' as path;

/// Verifies that copying and configuration persistence precede application restart.
void main() {
  TestWidgetsFlutterBinding.ensureInitialized();
  const channel = MethodChannel('operit/runtime');
  final messenger =
      TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger;
  final manager = RuntimeBootstrapManager.instance;
  late Map<String, Object?> persisted;
  late List<String> events;
  late bool rejectWrite;

  setUp(() async {
    events = [];
    rejectWrite = false;
    persisted = {
      'confirmed': true,
      'runtimeRoot': '/private/runtime',
      'workspaceRoot': '/private/workspaces',
      'activeIdentityId': 'identity-test',
      'identities': [
        {'id': 'identity-test', 'name': 'Test', 'createdAt': 1},
      ],
      'updatedAt': 1,
    };
    messenger.setMockMethodCallHandler(channel, (call) async {
      switch (call.method) {
        case 'runtimeBootstrapRead':
          return jsonEncode({'ok': true, 'value': jsonEncode(persisted)});
        case 'runtimeBootstrapWrite':
          events.add('persist');
          if (rejectWrite) throw PlatformException(code: 'WRITE_DENIED');
          persisted = Map<String, Object?>.from(
            jsonDecode(call.arguments as String) as Map,
          );
          return jsonEncode({'ok': true});
        case 'localRuntimeStoragePaths':
          return call.arguments;
        case 'setLocalRuntimeStorage':
          return null;
        case 'restartApplication':
          expect(persisted['runtimeRoot'], '/external/runtime');
          expect(persisted['workspaceRoot'], '/external/workspaces');
          events.add('restart');
          return null;
        default:
          throw StateError('Unexpected host method ${call.method}');
      }
    });
    await ClientLogger.initialize();
    await manager.initialize();
    events.clear();
  });

  tearDown(() {
    AppToastController.instance.clearSnackBars();
    messenger.setMockMethodCallHandler(channel, null);
  });

  for (final failure in ['none', 'copy', 'persist']) {
    testWidgets(
      'storage migration restarts only after successful persistence: $failure',
      (tester) async {
        tester.view.physicalSize = const Size(1000, 1400);
        tester.view.devicePixelRatio = 1;
        addTearDown(tester.view.resetPhysicalSize);
        addTearDown(tester.view.resetDevicePixelRatio);
        rejectWrite = failure == 'persist';
        final bridge = _MigrationBridge(events, failCopy: failure == 'copy');
        await tester.pumpWidget(
          OperitTheme(
            initialThemePreferenceSnapshot:
                UserPreferencesManager.defaultThemePreferenceSnapshot,
            initialThemeIsReady: false,
            unconfiguredChildEnabled: true,
            hostInteractionHostsEnabled: false,
            child: Scaffold(
              body: DataSettingsPanel(
                clients: GeneratedCoreProxyClients(bridge),
              ),
            ),
          ),
        );
        await tester.pumpAndSettle();
        final l10n = AppLocalizations.of(
          tester.element(find.byType(DataSettingsPanel)),
        )!;
        final edit = find.text(l10n.settingsDataChooseStorageRoots);
        await tester.ensureVisible(edit);
        await tester.tap(edit);
        await tester.pumpAndSettle();
        final fields = find.descendant(
          of: find.byType(AlertDialog),
          matching: find.byType(TextField),
        );
        await tester.enterText(fields.at(0), '/external/runtime');
        await tester.enterText(fields.at(1), '/external/workspaces');
        await tester.tap(find.widgetWithText(FilledButton, l10n.ok));
        await tester.pumpAndSettle();
        await tester.tap(
          find.widgetWithText(
            FilledButton,
            l10n.settingsDataStorageConfirmAction,
          ),
        );
        await tester.pumpAndSettle();

        expect(bridge.migrationArgs, [
          'storage',
          'migrate',
          '--runtime',
          path.join('/external/runtime', 'identities', 'identity-test'),
          '--workspace',
          path.join('/external/workspaces', 'identities', 'identity-test'),
        ]);
        switch (failure) {
          case 'none':
            expect(events, ['copy', 'persist', 'restart']);
            expect(manager.config.runtimeRoot, '/external/runtime');
          case 'copy':
            expect(events, ['copy']);
            expect(persisted['runtimeRoot'], '/private/runtime');
          case 'persist':
            expect(events, ['copy', 'persist']);
            expect(persisted['runtimeRoot'], '/private/runtime');
        }
        expect(tester.takeException(), isNull);
      },
    );
  }
}

class _MigrationBridge extends OperitRuntimeBridge {
  _MigrationBridge(this.events, {required this.failCopy});

  final List<String> events;
  final bool failCopy;
  Object? migrationArgs;

  /// Returns overview data and observes the real storage migration command.
  @override
  Future<Uint8List> callBytes(CoreCallRequest request) async {
    if (request.methodName == 'coreVersion')
      return encodeCoreLink({'Ok': 'test'});
    expect(request.methodName, 'runCoreCommand');
    migrationArgs = (request.args as Map)['args'];
    events.add('copy');
    return encodeCoreLink({
      'Ok': {'stdout': '', 'stderr': failCopy ? 'Copy file denied' : ''},
    });
  }

  /// Rejects unrelated transport activity in this settings test.
  @override
  Future<CorePushSink> push(CorePushRequest request) =>
      throw UnimplementedError();

  /// Rejects unrelated subscriptions in this settings test.
  @override
  Future<CoreEvent> watchSnapshot(CoreWatchRequest request) =>
      throw UnimplementedError();

  /// Rejects unrelated streams in this settings test.
  @override
  Stream<CoreEvent> watchStream(CoreWatchRequest request) =>
      throw UnimplementedError();
}
