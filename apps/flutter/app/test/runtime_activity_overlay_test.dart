import 'dart:async';
import 'dart:typed_data';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:operit2/core/bridge/OperitRuntimeBridge.dart';
import 'package:operit2/core/link/CoreLinkCodec.dart';
import 'package:operit2/core/link/CoreLinkProtocol.dart';
import 'package:operit2/core/logging/ClientLogger.dart';
import 'package:operit2/core/proxy/generated/CoreProxyClients.g.dart';
import 'package:operit2/core/proxy/generated/CoreProxyModels.g.dart' as core;
import 'package:operit2/data/preferences/UserPreferencesManager.dart';
import 'package:operit2/ui/features/startup/RuntimeActivityOverlay.dart';
import 'package:operit2/ui/theme/OperitTheme.dart';

class _Bridge extends OperitRuntimeBridge {
  final events = StreamController<CoreEvent>.broadcast();
  final calls = <String>[];
  final watches = <String>[];

  void emit(String property, Object? value) => events.add(
    CoreEvent.raw(
      requestId: property,
      target: property == 'pluginLoadingProgressFlow'
          ? 'core/application'
          : 'core/server.runtimeRemoteLinkService',
      propertyName: property,
      kind: 'Snapshot',
      valueBytes: encodeCoreLink(value),
      decodeValue: decodeCoreLink<Object?>,
    ),
  );

  @override
  Stream<CoreEvent> watchStream(CoreWatchRequest request) {
    watches.add(request.propertyName);
    return events.stream.where((e) => e.propertyName == request.propertyName);
  }

  @override
  Future<Uint8List> callBytes(CoreCallRequest request) async {
    calls.add(request.methodName);
    return encodeCoreLink({'Ok': null});
  }

  @override
  Future<CoreEvent> watchSnapshot(CoreWatchRequest request) =>
      throw UnimplementedError();
  @override
  Future<CorePushSink> push(CorePushRequest request) =>
      throw UnimplementedError();
}

void main() {
  setUpAll(ClientLogger.initialize);
  late _Bridge bridge;
  Future<void> mount(WidgetTester tester) async {
    bridge = _Bridge();
    addTearDown(() async {
      await tester.pumpWidget(const SizedBox.shrink());
      await bridge.events.close();
    });
    tester.binding.platformDispatcher.localesTestValue = const [Locale('zh')];
    addTearDown(tester.binding.platformDispatcher.clearLocalesTestValue);
    await tester.pumpWidget(
      OperitTheme(
        initialThemePreferenceSnapshot:
            UserPreferencesManager.defaultThemePreferenceSnapshot,
        initialThemeIsReady: false,
        unconfiguredChildEnabled: true,
        hostInteractionHostsEnabled: false,
        child: Stack(
          children: [
            const Scaffold(body: Center(child: Text('任意页面'))),
            RuntimeActivityOverlay(
              enabled: true,
              clients: GeneratedCoreProxyClients(bridge),
            ),
          ],
        ),
      ),
    );
    await tester.pump();
    await tester.pump();
  }

  Future<void> emitPackages(
    WidgetTester tester, {
    bool forceExpanded = false,
  }) async {
    bridge.emit(
      'pluginLoadingProgressFlow',
      core.PluginLoadingProgress(
        visible: true,
        forceExpanded: forceExpanded,
        progress: 0.4,
        phase: 'loading',
        currentTask: '工具包',
        pluginsStarted: 2,
        pluginsTotal: 5,
        plugins: [],
      ).toJson(),
    );
    await tester.pump();
    await tester.pump();
  }

  testWidgets('global activity subscribes only to extension loading', (
    tester,
  ) async {
    await mount(tester);
    bridge.emit('spaceSyncProgressFlow', []);
    await tester.pump();
    expect(find.byType(LinearProgressIndicator), findsNothing);
    expect(bridge.watches, ['pluginLoadingProgressFlow']);
  });

  testWidgets('extension progress expands; skip calls the package loader', (
    tester,
  ) async {
    await mount(tester);
    await emitPackages(tester, forceExpanded: true);
    expect(find.text('加载扩展'), findsOneWidget);
    expect(find.text('后台任务'), findsNothing);
    expect(
      tester.getSize(find.byType(LinearProgressIndicator)).width,
      lessThan(156),
    );
    await tester.tap(find.text('加载扩展'));
    await tester.pumpAndSettle();
    expect(find.text('后台任务'), findsOneWidget);
    expect(find.byType(LinearProgressIndicator), findsOneWidget);
    await tester.tap(find.text('跳过'));
    await tester.pumpAndSettle();
    expect(bridge.calls, contains('skipPluginLoading'));
    bridge.emit(
      'pluginLoadingProgressFlow',
      const core.PluginLoadingProgress(
        visible: false,
        forceExpanded: false,
        progress: 1,
        phase: 'completed',
        currentTask: '',
        pluginsStarted: 5,
        pluginsTotal: 5,
        plugins: [],
      ).toJson(),
    );
    await tester.pumpAndSettle();
    expect(find.byType(LinearProgressIndicator), findsNothing);
    expect(find.text('后台任务'), findsNothing);
  });

  testWidgets(
    'compact surface fits narrow screens and enlarged text; can drag and expand',
    (tester) async {
      tester.view.physicalSize = const Size(320, 640);
      tester.view.devicePixelRatio = 1;
      addTearDown(tester.view.resetPhysicalSize);
      addTearDown(tester.view.resetDevicePixelRatio);
      tester.platformDispatcher.textScaleFactorTestValue = 1.6;
      addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
      await mount(tester);
      await emitPackages(tester);
      await tester.drag(find.text('加载扩展'), const Offset(-80, 120));
      await tester.pump();
      await tester.pump();
      expect(tester.takeException(), isNull);
      await tester.tap(find.text('加载扩展'));
      await tester.pump();
      await tester.pump();
      expect(find.text('后台任务'), findsOneWidget);
      expect(tester.takeException(), isNull);
    },
  );
}
