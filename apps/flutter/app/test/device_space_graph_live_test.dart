import 'dart:ui' as ui;

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:operit2/core/proxy/generated/CoreProxyModels.g.dart' as models;
import 'package:operit2/l10n/generated/app_localizations.dart';
import 'package:operit2/ui/features/settings/runtime/DeviceSpaceGraph.dart';

/// Builds a real topology DTO without conflating membership with a live channel.
models.RuntimeDeviceSpaceTopology topology(
  models.RuntimeDeviceSpaceConnectionStatus status,
) {
  return models.RuntimeDeviceSpaceTopology(
    currentDeviceId: 'local',
    devices: [
      for (final id in ['local', 'remote'])
        models.RuntimeDeviceSpaceDevice(
          deviceId: id,
          userName: '',
          deviceName: id == 'local' ? '本机' : '服务器',
          platform: 'linux',
          model: '',
          coreVersion: '1',
          protocolVersion: 41,
          online:
              id == 'local' ||
              status == models.RuntimeDeviceSpaceConnectionStatus.online,
          relayHops: null,
          relayPath: const [],
          currentIdentity: null,
        ),
    ],
    connections: [
      models.RuntimeDeviceSpaceConnection(
        firstDeviceId: 'local',
        secondDeviceId: 'remote',
        status: status,
        reason: '',
        reasonDetails: null,
        paired: false,
        automatic: true,
        roundTripMs: status == models.RuntimeDeviceSpaceConnectionStatus.online
            ? 23
            : null,
      ),
    ],
  );
}

/// Verifies the existing graph reflects live negotiation-to-connected changes in place.
void main() {
  for (final width in [320.0, 1000.0]) {
    testWidgets(
      'topology opens immediately and updates automatic connection state at $width',
      (tester) async {
        tester.view.physicalSize = Size(width, 1400);
        tester.view.devicePixelRatio = 1;
        addTearDown(tester.view.resetPhysicalSize);
        addTearDown(tester.view.resetDevicePixelRatio);
        final value = ValueNotifier(
          topology(models.RuntimeDeviceSpaceConnectionStatus.connecting),
        );
        addTearDown(value.dispose);
        await tester.pumpWidget(
          MaterialApp(
            locale: const Locale('zh'),
            localizationsDelegates: AppLocalizations.localizationsDelegates,
            supportedLocales: AppLocalizations.supportedLocales,
            home: Scaffold(
              body: MediaQuery(
                data: MediaQueryData(
                  size: Size(width, 1400),
                  disableAnimations: true,
                ),
                child:
                    ValueListenableBuilder<models.RuntimeDeviceSpaceTopology>(
                      valueListenable: value,
                      builder: (context, graph, child) => DeviceSpaceGraph(
                        topology: graph,
                        busy: false,
                        onDisconnectDevice: (_) async => graph,
                      ),
                    ),
              ),
            ),
          ),
        );
        await tester.pump();
        expect(find.text('连接拓扑'), findsOneWidget);
        await tester.tap(find.bySemanticsLabel(RegExp(r'^服务器,')));
        await tester.pump();
        expect(
          find.textContaining('正在建立本机连接', findRichText: true),
          findsWidgets,
        );
        value.value = topology(
          models.RuntimeDeviceSpaceConnectionStatus.online,
        );
        await tester.pump();
        expect(
          find.textContaining('正在建立本机连接', findRichText: true),
          findsNothing,
        );
        expect(
          find.textContaining('空间自动连接', findRichText: true),
          findsOneWidget,
        );
        expect(
          find.textContaining('23 ms', findRichText: true),
          findsOneWidget,
        );
        expect(tester.takeException(), isNull);
        await tester.pumpWidget(const SizedBox.shrink());
      },
    );

    testWidgets(
      'graph has named device and close actions without a background focus at $width',
      (tester) async {
        tester.view.physicalSize = Size(width, 1400);
        tester.view.devicePixelRatio = 1;
        addTearDown(tester.view.resetPhysicalSize);
        addTearDown(tester.view.resetDevicePixelRatio);

        final graph = topology(
          models.RuntimeDeviceSpaceConnectionStatus.online,
        );
        await tester.pumpWidget(
          MaterialApp(
            locale: const Locale('zh'),
            localizationsDelegates: AppLocalizations.localizationsDelegates,
            supportedLocales: AppLocalizations.supportedLocales,
            home: Scaffold(
              body: MediaQuery(
                data: MediaQueryData(
                  size: Size(width, 1400),
                  disableAnimations: true,
                ),
                child: DeviceSpaceGraph(
                  topology: graph,
                  busy: false,
                  onDisconnectDevice: (_) async => graph,
                ),
              ),
            ),
          ),
        );
        await tester.pump();

        final remote = find.semantics.byPredicate(
          (node) => node.label.startsWith('服务器,'),
        );
        final current = find.semantics.byPredicate(
          (node) => node.label.startsWith('当前设备 · 本机,'),
        );
        final closeLabel = MaterialLocalizations.of(
          tester.element(find.byType(DeviceSpaceGraph)),
        ).closeButtonTooltip;
        final close = find.semantics.byLabel(closeLabel);

        void expectDeviceActionsOnly() {
          final actions = find.semantics
              .byPredicate(
                (node) =>
                    node.getSemanticsData().hasAction(ui.SemanticsAction.tap),
              )
              .evaluate()
              .toList();
          expect(
            actions.map((node) => node.id),
            unorderedEquals([
              current.evaluate().single.id,
              remote.evaluate().single.id,
            ]),
          );
        }

        Future<void> closeDetails() async {
          final data = close.evaluate().single.getSemanticsData();
          expect(data.label, closeLabel);
          expect(data.flagsCollection.isButton, isTrue);
          expect(data.hasAction(ui.SemanticsAction.tap), isTrue);
          expect(data.tooltip, isEmpty);
          tester.semantics.tap(close);
          await tester.pump();
          expect(close.evaluate(), isEmpty);
          expectDeviceActionsOnly();
        }

        expectDeviceActionsOnly();
        expect(current.evaluate().single.hint, '点击回到关系');
        tester.semantics.tap(remote);
        await tester.pump();
        await closeDetails();

        tester.semantics.tap(current);
        await tester.pump();
        expect(current.evaluate().single.hint, '点击展开拓扑');
        await closeDetails();

        tester.semantics.tap(remote);
        await tester.pump();
        expect(close.evaluate().length, 1);
        final background = find.byWidgetPredicate(
          (widget) =>
              widget is CustomPaint &&
              widget.painter.runtimeType.toString() == '_GraphPainter',
        );
        await tester.tapAt(
          tester.getRect(background).topLeft + const Offset(8, 8),
        );
        await tester.pump();
        expect(close.evaluate(), isEmpty);
        expectDeviceActionsOnly();
        expect(tester.takeException(), isNull);
        await tester.pumpWidget(const SizedBox.shrink());
      },
    );
  }
}
