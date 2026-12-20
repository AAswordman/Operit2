import 'dart:async';

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:operit2/core/application/WorkActivityPresentationService.dart';
import 'package:operit2/core/proxy/generated/CoreProxyClients.g.dart';
import 'package:operit2/data/preferences/UserPreferencesManager.dart';
import 'package:operit_keep_alive/operit_keep_alive.dart';

import 'support/preferences_bridge.dart';

/// Builds a complete revision with concurrent work in explicit execution states.
WorkActivitySnapshot snapshot(List<WorkStatus> states) => WorkActivitySnapshot(
  revision: 1,
  works: [
    for (final (id, status) in states.indexed)
      WorkActivity(
        workId: '$id',
        activation: const {},
        runId: id,
        title: 'Test',
        status: status,
        phase: 'processing',
        detail: '',
        startedAtMillis: 1,
        endedAtMillis:
            status == WorkStatus.running || status == WorkStatus.waiting
            ? null
            : 2,
        progress: null,
        permissionRequestIds: const [],
        canStop: false,
      ),
  ],
);

/// Verifies persisted settings and the exact screen requests sent to the host.
void main() {
  TestWidgetsFlutterBinding.ensureInitialized();
  test('new settings default on and preserve an explicit opt-out', () async {
    final bridge = PreferenceBridge();
    final preferences = UserPreferencesManager(
      clients: GeneratedCoreProxyClients(bridge),
    );
    addTearDown(
      () => UserPreferencesManager.keepScreenOnDuringWork.value = true,
    );
    expect(await preferences.keepScreenOnDuringWorkFlow().first, isTrue);
    await preferences.saveKeepScreenOnDuringWork(false);
    expect(await preferences.keepScreenOnDuringWorkFlow().first, isFalse);
    await preferences.saveKeepScreenOnDuringWork(true);
    expect(await preferences.keepScreenOnDuringWorkFlow().first, isTrue);
  });
  test(
    'only running work keeps the screen on across concurrent tasks',
    () async {
      const channel = MethodChannel('test/screen');
      final messenger =
          TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger;
      final requests = <bool>[];
      messenger.setMockMethodCallHandler(channel, (call) async {
        expect(call.method, 'setKeepScreenOn');
        requests.add(call.arguments['enabled'] as bool);
        return null;
      });
      addTearDown(() => messenger.setMockMethodCallHandler(channel, null));
      final screen = WorkScreenAwake(
        OperitKeepAlive(channel: channel).setKeepScreenOn,
      );
      await screen.update(snapshot([WorkStatus.running]));
      expect(requests, isEmpty);
      await screen.configure(true);
      await screen.update(snapshot([WorkStatus.running, WorkStatus.running]));
      await screen.update(snapshot([WorkStatus.completed, WorkStatus.running]));
      expect(requests, [true]);
      await screen.update(snapshot([WorkStatus.waiting, WorkStatus.failed]));
      await screen.update(snapshot([WorkStatus.cancelled]));
      expect(requests, [true, false]);
      await screen.update(snapshot([WorkStatus.running]));
      await screen.configure(false);
      await screen.configure(true);
      await screen.reset();
      await screen.update(snapshot([WorkStatus.running]));
      expect(requests, [true, false, true, false, true, false]);
    },
  );
  test('release cannot overtake an in-flight screen request', () async {
    final granted = Completer<void>();
    final requests = <bool>[];
    final screen = WorkScreenAwake((enabled) async {
      requests.add(enabled);
      if (enabled) await granted.future;
    });
    await screen.configure(true);
    final start = screen.update(snapshot([WorkStatus.running]));
    final end = screen.update(snapshot([]));
    await Future<void>.delayed(Duration.zero);
    expect(requests, [true]);
    granted.complete();
    await Future.wait([start, end]);
    expect(requests, [true, false]);
  });
}
