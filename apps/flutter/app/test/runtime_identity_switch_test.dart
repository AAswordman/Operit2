import 'dart:convert';

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:operit2/core/runtime/RuntimeBootstrapManager.dart';
import 'package:operit2/core/logging/ClientLogger.dart';
import 'package:path/path.dart' as path;

/// Verifies admission failure, serialized switching and in-process native lifecycle behavior.
void main() {
  TestWidgetsFlutterBinding.ensureInitialized();
  const channel = MethodChannel('operit/runtime');
  final messenger =
      TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger;
  final manager = RuntimeBootstrapManager.instance;
  const first = 'identity-first';
  const second = 'identity-second';
  late Map<String, Object?> persisted;
  late String activeRuntime;
  late String behavior;
  late int exits;
  late bool rejectWrite;

  setUp(() async {
    persisted = <String, Object?>{
      'confirmed': true,
      'runtimeRoot': '/runtime',
      'workspaceRoot': '/workspace',
      'activeIdentityId': first,
      'updatedAt': 1,
      'identities': [
        {'id': first, 'name': 'First', 'createdAt': 1},
        {'id': second, 'name': 'Second', 'createdAt': 2},
      ],
    };
    activeRuntime = first;
    behavior = 'live';
    exits = 0;
    rejectWrite = false;
    messenger.setMockMethodCallHandler(channel, (call) async {
      switch (call.method) {
        case 'runtimeBootstrapRead':
          return jsonEncode({'ok': true, 'value': jsonEncode(persisted)});
        case 'runtimeBootstrapWrite':
          if (rejectWrite) throw PlatformException(code: 'WRITE_FAILED');
          persisted = Map<String, Object?>.from(
            jsonDecode(call.arguments as String) as Map,
          );
          return jsonEncode({'ok': true});
        case 'localRuntimeStoragePaths':
          return call.arguments;
        case 'setLocalRuntimeStorage':
          return null;
        case 'switchRuntimeIdentity':
          if (behavior == 'fail')
            throw PlatformException(code: 'ADMISSION_FAILED');
          if (behavior == 'restart')
            return jsonEncode({'ok': true, 'restartRequired': true});
          final args = Map<String, Object?>.from(call.arguments as Map);
          activeRuntime = path.basename(args['runtimeRoot'] as String);
          return jsonEncode({'ok': true, 'identityId': activeRuntime});
        case 'restartApplication':
          exits++;
          return null;
        case 'connectCoreFfi':
          throw PlatformException(code: 'TEST_CONNECTION_BOUNDARY');
        default:
          throw StateError('Unexpected host method ${call.method}');
      }
    });
    await ClientLogger.initialize();
    await manager.initialize();
  });

  tearDown(() => messenger.setMockMethodCallHandler(channel, null));

  test(
    'failed admission preserves running and persisted identity without exiting',
    () async {
      behavior = 'fail';
      await expectLater(
        manager.switchIdentity(second),
        throwsA(isA<PlatformException>()),
      );
      expect(manager.activeIdentity.id, first);
      expect(persisted['activeIdentityId'], first);
      expect(activeRuntime, first);
      expect(exits, 0);
    },
  );

  test(
    'successful switches serialize and publish the final admitted identity',
    () async {
      await Future.wait([
        manager.switchIdentity(second),
        manager.switchIdentity(first),
      ]);
      expect(manager.activeIdentity.id, first);
      expect(persisted['activeIdentityId'], first);
      expect(activeRuntime, first);
      expect(exits, 0);
    },
  );

  test(
    'failed persistence rolls runtime selection back to the original identity',
    () async {
      rejectWrite = true;
      await expectLater(
        manager.switchIdentity(second),
        throwsA(isA<PlatformException>()),
      );
      expect(manager.activeIdentity.id, first);
      expect(persisted['activeIdentityId'], first);
      expect(activeRuntime, first);
      expect(exits, 0);
    },
  );

  test(
    'native hosts must activate the selected identity without exiting',
    () async {
      await manager.switchIdentity(second);
      expect(manager.activeIdentity.id, second);
      expect(persisted['activeIdentityId'], second);
      expect(activeRuntime, second);
      expect(exits, 0);
    },
  );

  test(
    'a restart-only native reply cannot persist a switch or exit the app',
    () async {
      behavior = 'restart';
      await expectLater(manager.switchIdentity(second), throwsStateError);
      expect(manager.activeIdentity.id, first);
      expect(persisted['activeIdentityId'], first);
      expect(activeRuntime, first);
      expect(exits, 0);
    },
  );
}
