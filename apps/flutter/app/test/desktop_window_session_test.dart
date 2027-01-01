import 'dart:convert';
import 'dart:io';

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:operit2/core/host/DesktopIdentityWindows.dart';
import 'package:operit2/core/host/DesktopWindowSession.dart';
import 'package:operit2/core/runtime/RuntimeBootstrapModels.dart';
import 'package:operit_keep_alive/operit_keep_alive.dart';
import 'package:path/path.dart' as path;

/// Exercises identity order and the persisted close history shared by launchers.
void main() {
  TestWidgetsFlutterBinding.ensureInitialized();
  const ids = ['a', 'b', 'c', 'd'];

  test(
    'launches cycle from the preferred identity and skip visible owners',
    () {
      final session = DesktopWindowSession();
      for (final id in ['c', 'd', 'a', 'b']) {
        expect(session.next(ids, 'c'), id);
        session.show(id);
      }
      expect(session.next(ids, 'c'), 'c');
      session.close('a', 1000);
      expect(session.next(ids, 'c'), 'a');
      expect(session.restore, isEmpty);
    },
  );

  test(
    'only adjacent closes within five seconds restore, once per identity',
    () {
      var session = DesktopWindowSession()..visible.addAll(ids);
      for (final (id, time) in [
        ('c', 1),
        ('a', 5002),
        ('b', 10002),
        ('d', 14002),
      ]) {
        session.close(id, time);
        session = DesktopWindowSession.fromJson(
          jsonDecode(jsonEncode(session)) as Map<String, dynamic>,
        );
      }
      expect(session.restore, orderedEquals(['a', 'b', 'd']));
      for (final id in ['a', 'b', 'd']) {
        expect(session.next(ids, 'c'), id);
        session.show(id);
      }
      expect(session.restore, isEmpty);
      expect(session.visible, isNot(contains('c')));
    },
  );

  test('single closes, repeated closes and reopenings do not form a group', () {
    final session = DesktopWindowSession()..visible.addAll(ids);
    session.close('a', 0);
    session.close('a', 100);
    session.show('a');
    session.close('b', 300);
    session.close('d', 5301);
    expect(session.restore, isEmpty);
    session.close('a', 5400);
    session.show('d');
    expect(session.next(['c', 'd'], 'd'), 'c');
    expect(session.restore, isEmpty);
  });

  test(
    'window claims, tray commands and writes use the process identity',
    () async {
      final root = await Directory.systemTemp.createTemp('operit-windows-');
      addTearDown(() => root.delete(recursive: true));
      final folder = await Directory(
        path.join(root.path, 'client', 'windows'),
      ).create(recursive: true);
      final file = File(path.join(folder.path, 'session.json'));
      final session = DesktopWindowSession()
        ..restore.addAll(['identity-b', 'identity-c']);
      await file.writeAsString(jsonEncode(session));
      final config = LocalRuntimeStorageConfig.platformDefault().copyWith(
        activeIdentityId: 'identity-a',
        identities: [
          for (final id in ids)
            RuntimeIdentity(id: 'identity-$id', name: id, createdAt: 1),
        ],
      );
      final windows = DesktopIdentityWindows(path.join(root.path, 'runtime'));
      final calls = <String>[];
      const channel = MethodChannel('operit/keep_alive');
      final messenger =
          TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger;
      messenger.setMockMethodCallHandler(channel, (call) async {
        calls.add(call.method);
        return null;
      });
      addTearDown(() {
        messenger.setMockMethodCallHandler(channel, null);
        OperitKeepAlive.instance.onWindowAction = null;
      });
      final admitted = await windows.claim(() async => config);
      expect(admitted!.activeIdentityId, 'identity-b');
      expect(await windows.processIdentity(), 'identity-b');
      await windows.save(admitted, (id) async => expect(id, 'identity-a'));
      windows.bind();
      await windows.ready();
      final action = OperitKeepAlive.instance.onWindowAction!;
      expect(calls, ['launchWindow']);
      await action(DesktopWindowAction.newWindow);
      await action(DesktopWindowAction.hidden);
      await action(DesktopWindowAction.exit);
      expect(calls, ['launchWindow', 'launchWindow', 'quit']);
      final saved = DesktopWindowSession.fromJson(
        jsonDecode(await file.readAsString()) as Map<String, dynamic>,
      );
      expect(saved.restore, ['identity-c']);
      expect(saved.owners, isEmpty);

      await windows.claim(() async => config);
      final withPeer = DesktopWindowSession.fromJson(
        jsonDecode(await file.readAsString()) as Map<String, dynamic>,
      );
      // Keep the peer entry live without starting another Flutter process.
      withPeer.owners['identity-d'] = pid;
      await file.writeAsString(jsonEncode(withPeer));
      var shutdowns = 0;
      await windows.leave(
        onLastWindow: () async {
          shutdowns++;
        },
      );
      expect(shutdowns, 0);
      final withOnlyPeer = DesktopWindowSession.fromJson(
        jsonDecode(await file.readAsString()) as Map<String, dynamic>,
      );
      expect(withOnlyPeer.owners, {'identity-d': pid});

      withOnlyPeer.release('identity-d');
      await file.writeAsString(jsonEncode(withOnlyPeer));
      await windows.claim(() async => config);
      await windows.leave(
        onLastWindow: () async {
          shutdowns++;
        },
      );
      expect(shutdowns, 1);
    },
  );
}
