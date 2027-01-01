import 'dart:convert';
import 'dart:typed_data';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:operit2/core/bridge/OperitRuntimeBridge.dart';
import 'package:operit2/core/link/CoreLinkCodec.dart';
import 'package:operit2/core/link/CoreLinkProtocol.dart';
import 'package:operit2/core/proxy/generated/CoreProxyClients.g.dart';
import 'package:operit2/data/preferences/UserPreferencesManager.dart';
import 'package:operit2/l10n/AppLocalization.dart';
import 'package:operit2/ui/features/settings/performance/PerformanceCapture.dart';
import 'package:operit2/ui/features/settings/performance/PerformancePanel.dart';
import 'package:operit2/ui/theme/OperitTheme.dart';

/// Exercises the public command boundary, drill-down controls and trace timestamps.
void main() {
  testWidgets('record, freeze, inspect a plugin stack and stop', (
    tester,
  ) async {
    tester.view.physicalSize = const Size(390, 1050);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.resetPhysicalSize);
    addTearDown(tester.view.resetDevicePixelRatio);
    final bridge = _Bridge();
    await tester.pumpWidget(
      OperitTheme(
        initialThemePreferenceSnapshot:
            UserPreferencesManager.defaultThemePreferenceSnapshot,
        initialThemeIsReady: false,
        unconfiguredChildEnabled: true,
        hostInteractionHostsEnabled: false,
        child: Scaffold(
          body: PerformancePanel(clients: GeneratedCoreProxyClients(bridge)),
        ),
      ),
    );
    await tester.pumpAndSettle();
    final l = tester.element(find.byType(PerformancePanel)).l10n;

    /// Taps a visible control and waits for the Satin transition to finish.
    Future<void> tap(String text) async {
      await tester.tap(find.text(text).first);
      await tester.pumpAndSettle();
    }

    await tap(l.perfStart);
    await tap(l.perfDump);
    expect(find.text(l.perfFrozen), findsOneWidget);
    await tap(l.perfCalls);
    await tap('sampleFunction');
    expect(find.text(l.perfStack), findsOneWidget);
    await tap(l.perfThreads);
    expect(find.text('worker'), findsOneWidget);
    await tap(l.stop);
    expect(bridge.actions, ['status', 'start', 'dump', 'stop']);
    expect(find.text('JSON'), findsWidgets);
    await tap(l.clear);
    expect(find.text(l.perfStart), findsOneWidget);
  });
  test(
    'trace pairs async calls with precise durations and excludes unknown counters',
    () {
      final report = _report('stopped')..['clientFrames'] = <String, dynamic>{};
      final trace = performanceTrace(report);
      final events = profileRows(trace, 'traceEvents');
      expect(events.map((e) => e['ph']), ['C', 'b', 'e']);
      expect(events.last['ts'] - events[1]['ts'], 4200);
      expect(events.first['args'], {'rssBytes': 1048576});
    },
  );
}

/// Returns only public fields found in the profiler protocol.
ProfileRow _report(String state) => {
  'version': 1,
  'state': state,
  'coreStartedMs': 10,
  'nowMs': 2000,
  'elapsedUs': 1000000,
  if (state != 'idle') 'startedMs': 1000,
  'completed': 1,
  'active': 0,
  'sampleCount': 1,
  'dropped': 0,
  'marks': <int>[],
  'threadsAtMs': 1000,
  'samples': <ProfileRow>[
    {'atMs': 1000, 'rssBytes': 1048576},
  ],
  'threads': <ProfileRow>[
    {'tid': 7, 'name': 'worker', 'state': 'sleeping'},
  ],
  'calls': <ProfileRow>[
    {
      'id': 1,
      'parent': 0,
      'name': 'sampleFunction',
      'kind': 'plugin',
      'package': 'sample',
      'durationUs': 4200,
      'startUs': 20,
      'tid': 7,
      'state': 'ok',
      'stack': 'sample stack',
      'site': 'test.rs:4',
      'busyUs': 40,
      'polls': 2,
      'maxPollUs': 30,
    },
  ],
};

class _Bridge extends OperitRuntimeBridge {
  final actions = <String>[];
  String state = 'idle';

  /// Drives a real generated proxy without starting a second runtime in widget tests.
  @override
  Future<Uint8List> callBytes(CoreCallRequest request) async {
    expect(request.methodName, 'runCoreCommand');
    final args = (request.args as Map)['args'] as List;
    expect(args.first, 'perf');
    final action = args[1] as String;
    actions.add(action);
    if (action == 'start') state = 'recording';
    if (action == 'stop') state = 'stopped';
    if (action == 'clear') state = 'idle';
    return encodeCoreLink({
      'Ok': {'stdout': jsonEncode(_report(state)), 'stderr': ''},
    });
  }

  /// No stream is needed for a command response.
  @override
  Stream<CoreEvent> watchStream(CoreWatchRequest request) =>
      throw UnimplementedError();

  /// No properties are read through the watch protocol.
  @override
  Future<CoreEvent> watchSnapshot(CoreWatchRequest request) =>
      throw UnimplementedError();

  /// The profiler sends no push payloads.
  @override
  Future<CorePushSink> push(CorePushRequest request) =>
      throw UnimplementedError();
}
