import 'dart:convert';

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:operit2/core/logging/ClientLogger.dart';
import 'package:operit2/core/runtime/RuntimeBootstrapManager.dart';
import 'package:path/path.dart' as path;

/// Verifies that storage copying and configuration persistence precede application restart.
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
        case 'restartApplication':
          expect(persisted['runtimeRoot'], '/external/runtime');
          expect(persisted['workspaceRoot'], '/external/workspaces');
          events.add('restart');
          return null;
        case 'connectCoreFfi':
          throw PlatformException(code: 'TEST_CONNECTION_BOUNDARY');
        default:
          throw StateError('Unexpected host method ${call.method}');
      }
    });
    await ClientLogger.initialize();
    await manager.initializeForDetachedWindow();
    await ClientLogger.readText();
    events.clear();
  });

  tearDown(() async {
    await ClientLogger.readText();
    messenger.setMockMethodCallHandler(channel, null);
  });

  for (final failure in ['none', 'copy', 'persist']) {
    test(
      'storage migration restarts only after successful persistence: $failure',
      () async {
        rejectWrite = failure == 'persist';
        final migration = manager.migrateLocalRuntimeStorage(
          '/external/runtime',
          '/external/workspaces',
          migrate: (paths) async {
            expect(
              paths.runtimeRoot,
              path.join('/external/runtime', 'identities', 'identity-test'),
            );
            expect(
              paths.workspaceRoot,
              path.join('/external/workspaces', 'identities', 'identity-test'),
            );
            events.add('copy');
            if (failure == 'copy') throw StateError('Copy denied');
          },
        );
        switch (failure) {
          case 'none':
            await migration;
            expect(events, ['copy', 'persist', 'restart']);
            expect(manager.config.runtimeRoot, '/external/runtime');
          case 'copy':
            await expectLater(migration, throwsStateError);
            expect(events, ['copy']);
            expect(manager.config.runtimeRoot, '/private/runtime');
            expect(persisted['runtimeRoot'], '/private/runtime');
          case 'persist':
            await expectLater(migration, throwsA(isA<PlatformException>()));
            expect(events, ['copy', 'persist']);
            expect(manager.config.runtimeRoot, '/private/runtime');
            expect(persisted['runtimeRoot'], '/private/runtime');
        }
      },
    );
  }
}
