import 'dart:async';
import 'dart:ui' as ui;
import 'package:flutter_test/flutter_test.dart';
import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';
import 'package:flutter/gestures.dart';
import 'package:flutter/services.dart';
import 'package:fvp/fvp.dart';
import 'package:operit2/core/bridge/OperitRuntimeBridge.dart';
import 'package:operit2/core/device/DeviceSurfaceController.dart';
import 'package:operit2/core/link/CoreLinkCodec.dart';
import 'package:operit2/core/link/CoreLinkProtocol.dart';
import 'package:operit2/core/logging/ClientLogger.dart';
import 'package:operit2/l10n/AppLocalization.dart';
import 'package:operit2/core/proxy/generated/CoreProxyClients.g.dart';
import 'package:operit2/core/proxy/generated/CoreProxyModels.g.dart';
import 'package:operit2/ui/common/components/RetainedPage.dart';
import 'package:operit2/ui/features/settings/components/SettingsSatinControls.dart';
import 'package:operit2/ui/features/chat/components/workspace/device/DeviceSurfaceGeometry.dart';
import 'package:operit2/ui/features/chat/components/workspace/device/WorkspaceDeviceSurfaceContent.dart';

/// Verifies the coordinate and connection invariants that prevent cross-window input mistakes.
void main() {
  setUpAll(ClientLogger.initialize);
  for (final platform in [TargetPlatform.android, TargetPlatform.windows]) {
    testWidgets(
      '$platform defaults pinning and forwards pinned touch without gesture delay',
      (tester) async {
        final bridge = _VideoBridge();
        late DeviceSurfaceController controller;
        late _Presenter presenter;
        await tester.pumpWidget(
          MaterialApp(
            locale: const Locale('zh'),
            supportedLocales: AppLocalizations.supportedLocales,
            localizationsDelegates: AppLocalizations.localizationsDelegates,
            home: Scaffold(
              body: WorkspaceDeviceSurfaceContent(
                owner: null,
                windowId: 'window-7',
                title: 'Test window',
                createController: (nodeId, windowId) =>
                    controller = DeviceSurfaceController(
                      nodeId: nodeId,
                      windowId: windowId,
                      clients: GeneratedCoreProxyClients(bridge),
                      createPresenter: () => presenter = _Presenter(),
                    ),
              ),
            ),
          ),
        );
        await tester.pumpAndSettle();
        final mobile = platform == TargetPlatform.android;
        await tester.tap(find.byIcon(Icons.tune_rounded));
        await tester.pumpAndSettle();
        expect(tester.widget<SatinSwitchTile>(_fixedMenuItem).value, mobile);
        await tester.tapAt(const Offset(8, 8));
        await tester.pumpAndSettle();

        final video = find.byKey(const ValueKey('device-video'));
        final fitted = tester.getRect(video);
        await tester.dragFrom(fitted.center, const Offset(40, 20));
        await tester.pumpAndSettle();
        expect(
          tester.getRect(video).topLeft - fitted.topLeft,
          mobile ? Offset.zero : const Offset(40, 20),
        );
        expect(bridge.pushRequest, isNull);
        final first = await tester.startGesture(
          fitted.center - const Offset(50, 0),
        );
        final second = await tester.startGesture(
          fitted.center + const Offset(50, 0),
          pointer: 2,
        );
        await first.moveBy(const Offset(-30, 0));
        await second.moveBy(const Offset(30, 0));
        await tester.pump();
        if (mobile) {
          expect(tester.getRect(video), fitted);
        } else {
          expect(tester.getRect(video).width, greaterThan(fitted.width));
        }
        await first.up();
        await second.up();
        await tester.pumpAndSettle();
        if (!mobile) {
          await tester.tap(find.byIcon(Icons.tune_rounded));
          await tester.pumpAndSettle();
          await tester.tap(_fixedMenuItem);
          await tester.pumpAndSettle();
          await tester.tapAt(const Offset(8, 8));
          await tester.pumpAndSettle();
        }
        expect(tester.getRect(video), fitted);
        controller.startControl();
        await tester.pumpAndSettle();
        bridge.sink.items.clear();
        final builds = presenter.builds;

        final finger = await tester.startGesture(fitted.center);
        await tester.pump(const Duration(milliseconds: 10));
        final down = _pointerEvents(bridge).single;
        expect(down['phase'], 'down');
        expect(down['x'], closeTo(960, .001));
        expect(down['y'], closeTo(540, .001));
        await finger.moveBy(const Offset(1, 2));
        await tester.pump(const Duration(milliseconds: 10));
        final move = _pointerEvents(bridge).last;
        expect(move['phase'], 'move');
        expect(move['x'], closeTo(960 + 1920 / fitted.width, .001));
        expect(move['y'], closeTo(540 + 2160 / fitted.height, .001));
        await finger.moveTo(fitted.bottomRight + const Offset(50, 50));
        await finger.up();
        await tester.pump(const Duration(milliseconds: 10));
        final up = _pointerEvents(bridge).last;
        expect(up['phase'], 'up');
        expect(up['x'], 1919);
        expect(up['y'], 1079);
        expect(tester.getRect(video), fitted);
        expect(presenter.builds, builds);

        bridge.sink.items.clear();
        await tester.tapAt(const Offset(240, 10));
        await tester.pump(const Duration(milliseconds: 10));
        expect(_pointerEvents(bridge), isEmpty);
        final cancelled = await tester.startGesture(fitted.center);
        await cancelled.cancel();
        await tester.pump(const Duration(milliseconds: 10));
        expect(_pointerEvents(bridge).single['phase'], 'down');
        final events = bridge.sink.items.expand(
          (item) => decodeCoreLink(item as Uint8List) as List,
        );
        expect(events.last['type'], 'release');

        await tester.tap(find.byIcon(Icons.tune_rounded));
        await tester.pumpAndSettle();
        await tester.tap(_fixedMenuItem);
        await tester.pumpAndSettle();
        await tester.tapAt(const Offset(8, 8));
        await tester.pumpAndSettle();
        bridge.sink.items.clear();
        await tester.dragFrom(fitted.center, const Offset(40, 20));
        await tester.pumpAndSettle();
        expect(
          tester.getRect(video).topLeft - fitted.topLeft,
          const Offset(40, 20),
        );
        expect(_pointerEvents(bridge), isEmpty);

        // Keep the manual choice when the viewer is re-created on another page.
        await tester.tap(find.byIcon(Icons.tune_rounded));
        await tester.pumpAndSettle();
        await tester.tap(find.text('在独立页面打开'));
        await tester.pumpAndSettle();
        await tester.tap(find.byIcon(Icons.tune_rounded));
        await tester.pumpAndSettle();
        expect(tester.widget<SatinSwitchTile>(_fixedMenuItem).value, isFalse);
        await tester.tap(_fixedMenuItem);
        await tester.pumpAndSettle();
        await tester.tapAt(const Offset(8, 8));
        await tester.pumpAndSettle();
        await tester.tap(find.byType(BackButton));
        await tester.pumpAndSettle();
        await tester.tap(find.byIcon(Icons.tune_rounded));
        await tester.pumpAndSettle();
        expect(tester.widget<SatinSwitchTile>(_fixedMenuItem).value, isTrue);
        await tester.tapAt(const Offset(8, 8));
        await tester.pumpAndSettle();
        await tester.pumpWidget(const SizedBox());
        await tester.pumpAndSettle();
        expect(tester.takeException(), isNull);
      },
      variant: TargetPlatformVariant.only(platform),
    );
  }
  testWidgets(
    'nested retained viewers suspend capture and control without build errors',
    (tester) async {
      final active = ValueNotifier(true);
      addTearDown(active.dispose);
      final bridge = _VideoBridge();
      final controller = DeviceSurfaceController(
        nodeId: null,
        windowId: 'window-7',
        clients: GeneratedCoreProxyClients(bridge),
        createPresenter: _Presenter.new,
      );
      var creations = 0;
      await tester.pumpWidget(
        MaterialApp(
          locale: const Locale('zh'),
          supportedLocales: AppLocalizations.supportedLocales,
          localizationsDelegates: AppLocalizations.localizationsDelegates,
          home: Scaffold(
            body: Column(
              children: [
                ListenableBuilder(
                  listenable: controller,
                  builder: (context, child) =>
                      Text(controller.controlling ? 'Controlling' : 'Viewing'),
                ),
                Expanded(
                  child: ValueListenableBuilder<bool>(
                    valueListenable: active,
                    builder: (context, visible, child) =>
                        RetainedPage(active: visible, child: child!),
                    child: RetainedPage(
                      active: true,
                      child: WorkspaceDeviceSurfaceContent(
                        owner: null,
                        windowId: 'window-7',
                        title: 'Retained window',
                        createController: (nodeId, windowId) {
                          creations++;
                          return controller;
                        },
                      ),
                    ),
                  ),
                ),
              ],
            ),
          ),
        ),
      );
      await tester.pumpAndSettle();
      expect(bridge.watches, hasLength(1));
      for (var cycle = 0; cycle < 3; cycle++) {
        controller.startControl();
        await tester.pumpAndSettle();
        expect(controller.controlling, isTrue);

        active.value = false;
        await tester.pumpAndSettle();
        expect(tester.takeException(), isNull);
        expect(bridge.cancelledVideo, cycle + 1);
        expect(bridge.sink.closed, isTrue);
        expect(controller.controlling, isFalse);
        expect(bridge.watches, hasLength(cycle + 1));

        active.value = true;
        await tester.pumpAndSettle();
        expect(tester.takeException(), isNull);
        expect(bridge.watches, hasLength(cycle + 2));
        expect(controller.controlling, isFalse);
        expect(creations, 1);
      }
      await tester.pumpWidget(const SizedBox());
      await tester.pumpAndSettle();
      expect(tester.takeException(), isNull);
    },
  );
  test('owner video codec preserves binary data without text expansion', () {
    final bytes = Uint8List.fromList([0, 0, 0, 1, 10, 13, 255, 26]);
    final response = RuntimeHostInteractionSystemVideoReadResponse(data: bytes);
    final encoded = encodeCoreLink(response.toJson());
    final decoded = decodeCoreLink(
      encoded,
      decode: RuntimeHostInteractionSystemVideoReadResponse.fromMessagePack,
    );
    expect(decoded.data, bytes);
    expect((decodeCoreLink(encoded) as Map)['data'], isA<Uint8List>());
  });

  testWidgets(
    'capture and live feedback honor device FPS limits without reopening',
    (tester) async {
      final bridge = _VideoBridge();
      final controller = DeviceSurfaceController(
        nodeId: 'device-b',
        windowId: null,
        clients: GeneratedCoreProxyClients(bridge),
        createPresenter: _Presenter.new,
      );
      expect(controller.maxFps, 60);
      controller.maxFps = 120;
      controller.setActive(true);
      await tester.pump();
      expect((bridge.watches.single.args as Map)['fps'], 120);
      expect((bridge.watches.single.args as Map)['maxWidth'], 2560);
      expect((bridge.watches.single.args as Map)['bitrateKbps'], 12000);
      expect((bridge.feedbackSinks.single.items.last as Map)['fps'], 120);
      expect(
        (bridge.feedbackSinks.single.items.last as Map)['bitrateKbps'],
        12000,
      );
      controller.maxFps = 15;
      controller.applyVideoSettings(previousWidth: controller.maxWidth);
      await tester.pump();
      expect((bridge.feedbackSinks.single.items.last as Map)['fps'], 15);
      controller.maxFps = 120;
      controller.applyVideoSettings(previousWidth: controller.maxWidth);
      await tester.pump();
      expect((bridge.feedbackSinks.single.items.last as Map)['fps'], 120);
      expect(bridge.watches, hasLength(1));
      controller.setActive(false);
      await tester.pump();
      controller.dispose();
    },
  );

  testWidgets(
    'a slower device clamps opening and subsequent feedback budgets',
    (tester) async {
      final bridge = _VideoBridge()..maxFps = 24;
      final controller = DeviceSurfaceController(
        nodeId: 'device-b',
        windowId: null,
        clients: GeneratedCoreProxyClients(bridge),
        createPresenter: _Presenter.new,
      )..maxFps = 120;
      controller.setActive(true);
      await tester.pump();
      expect(controller.frameRateLimit, 24);
      expect(controller.maxFps, 24);
      expect((bridge.watches.single.args as Map)['fps'], 24);
      controller.maxFps = 120;
      controller.applyVideoSettings(previousWidth: controller.maxWidth);
      await tester.pump();
      expect((bridge.feedbackSinks.single.items.last as Map)['fps'], 24);
      expect(bridge.watches, hasLength(1));
      controller.setActive(false);
      await tester.pump();
      controller.dispose();
    },
  );

  testWidgets(
    'source cursor updates without taking control or rebuilding video',
    (tester) async {
      final bridge = _VideoBridge();
      final renderer = _Presenter();
      final controller = DeviceSurfaceController(
        nodeId: 'device-b',
        windowId: null,
        clients: GeneratedCoreProxyClients(bridge),
        createPresenter: () => renderer,
      );
      controller.setActive(true);
      await tester.pump();
      var rebuilds = 0;
      controller.addListener(() => rebuilds++);
      final shape = <String, Object?>{
        'revision': 1,
        'x': 10,
        'y': 20,
        'width': 1,
        'height': 1,
        'hotspotX': 0,
        'hotspotY': 0,
        'visible': true,
        'rgba': Uint8List.fromList([255, 0, 0, 255]),
        'invert': Uint8List(4),
      };
      bridge.streams.last.add(
        videoEvent(bridge.watches.last, 'cursor', cursor: shape),
      );
      await tester.pump();
      for (var i = 0; i < 100 && controller.cursor.value?.image == null; i++) {
        await tester.runAsync(
          () => Future<void>.delayed(const Duration(milliseconds: 5)),
        );
        await tester.pump();
      }
      expect(controller.error, isNull);
      expect(controller.cursor.value?.image?.width, 1);
      final image = controller.cursor.value!.image;
      bridge.streams.last.add(
        videoEvent(
          bridge.watches.last,
          'cursor',
          cursor: {
            ...shape,
            'x': 30,
            'visible': false,
            'rgba': Uint8List(0),
            'invert': Uint8List(0),
          },
        ),
      );
      await tester.pump();
      expect(controller.cursor.value!.state.x, 30);
      expect(controller.cursor.value!.state.visible, isFalse);
      expect(controller.cursor.value!.image, same(image));
      expect(rebuilds, 0);
      expect(bridge.pushRequest, isNull);
      expect(renderer.timestamps, isEmpty);
      controller.setActive(false);
      await tester.pump();
      expect(controller.cursor.value, isNull);
      controller.dispose();
    },
  );
  for (final (trackpad, fixed, vertical) in [
    (false, false, false),
    (false, false, true),
    (false, true, true),
    (true, false, true),
    (true, true, true),
  ]) {
    testWidgets(
      'parallel fingers ${vertical ? 'scroll remotely' : 'pan locally'} with trackpad=$trackpad fixed=$fixed without rebuilding video',
      (tester) async {
        if (fixed) {
          tester.view.devicePixelRatio = 1;
          tester.view.physicalSize = const Size(384, 780);
          addTearDown(tester.view.resetPhysicalSize);
          addTearDown(tester.view.resetDevicePixelRatio);
        }
        final bridge = _VideoBridge()..physicalKeyboard = true;
        late DeviceSurfaceController controller;
        late _Presenter presenter;
        await tester.pumpWidget(
          MaterialApp(
            locale: const Locale('zh'),
            supportedLocales: AppLocalizations.supportedLocales,
            localizationsDelegates: AppLocalizations.localizationsDelegates,
            home: Scaffold(
              body: WorkspaceDeviceSurfaceContent(
                owner: null,
                windowId: 'window-7',
                title: 'Test window',
                createController: (nodeId, windowId) =>
                    controller = DeviceSurfaceController(
                      nodeId: nodeId,
                      windowId: windowId,
                      clients: GeneratedCoreProxyClients(bridge),
                      createPresenter: () => presenter = _Presenter(),
                    ),
              ),
            ),
          ),
        );
        await tester.pump();
        bridge.complete(epoch: 1, key: true, sequence: 1);
        await tester.pumpAndSettle();
        controller.cursorMode = 'separate';
        controller.startControl();
        await tester.pumpAndSettle();
        if (trackpad) {
          await tester.tap(find.byTooltip('远控操作（控制中）'));
          await tester.pumpAndSettle();
          await tester.tap(find.text('触控板'));
          await tester.pumpAndSettle();
          await tester.tapAt(const Offset(8, 8));
          await tester.pumpAndSettle();
        }
        final video = find.byKey(const ValueKey('device-video'));
        final before = tester.getRect(video);
        final layout = tester.getSize(video);
        final builds = presenter.builds;
        bridge.sink.items.clear();
        if (vertical) {
          // Both fingers lift before the next vsync on a short, fast scroll.
          final a = await tester.startGesture(
            before.center - const Offset(0, 50),
          );
          final b = await tester.startGesture(
            before.center + const Offset(0, 50),
          );
          await a.moveBy(const Offset(0, 14));
          await b.moveBy(const Offset(0, 14));
          await a.up();
          await b.up();
          await tester.pump(const Duration(milliseconds: 16));
          final scroll = bridge.sink.items
              .expand((item) => decodeCoreLink(item as Uint8List) as List)
              .single;
          expect(scroll['type'], 'scroll');
          expect(scroll['dy'], fixed ? -70 : -34);
          expect(scroll['dx'], 0);
          bridge.sink.items.clear();
        }
        // The first vertical packet alone looks like a pinch.
        final first = await tester.startGesture(
          before.center - const Offset(0, 50),
        );
        final second = await tester.startGesture(
          before.center + const Offset(0, 50),
        );
        final step = vertical ? const Offset(0, 24) : const Offset(24, 0);
        for (var sample = 0; sample < 4; sample++) {
          await first.moveBy(step);
          if (fixed && sample == 0) {
            // The first finger can arrive a frame before its partner.
            await tester.pump(const Duration(milliseconds: 16));
          }
          await second.moveBy(step);
          await tester.pump(const Duration(milliseconds: 16));
        }
        expect(
          tester.getRect(video),
          vertical ? before : before.shift(step * 4),
        );
        // Changing the distance between fingers must not steal an active scroll.
        await first.moveBy(const Offset(0, -10));
        await second.moveBy(const Offset(0, -30));
        await tester.pump(const Duration(milliseconds: 16));
        final transformed = tester.getRect(video);
        await first.up();
        await second.up();
        await tester.pump(const Duration(milliseconds: 16));
        final events = bridge.sink.items
            .expand((item) => decodeCoreLink(item as Uint8List) as List)
            .toList();
        if (vertical) {
          expect(events, isNotEmpty);
          expect(events.every((event) => event['type'] == 'scroll'), isTrue);
          expect(events.first['dy'], fixed ? -120 : -58);
          expect(events.last['dy'], fixed ? 100 : 48);
          expect(
            events.fold<num>(0, (sum, e) => sum + (e['dy'] as num)),
            fixed ? -380 : -182,
          );
          expect(tester.getRect(video), before);
        } else {
          expect(events, isEmpty);
          expect(
            transformed.center - before.center,
            offsetMoreOrLessEquals(const Offset(96, -20)),
          );
          expect(transformed.width, lessThan(before.width));
        }
        expect(tester.getSize(video), layout);
        expect(presenter.builds, builds);
        if (fixed) {
          bridge.sink.items.clear();
          for (var tap = 0; tap < 2; tap++) {
            final left = await tester.startGesture(
              before.center - const Offset(30, 0),
            );
            final right = await tester.startGesture(
              before.center + const Offset(30, 0),
            );
            await left.up();
            await right.up();
            await tester.pump(const Duration(milliseconds: 80));
            if (tap == 0) expect(_pointerEvents(bridge), isEmpty);
          }
          expect(_pointerEvents(bridge).map((e) => (e['phase'], e['button'])), [
            ('down', 1),
            ('up', 1),
          ]);
          bridge.sink.items.clear();
          final hold = await tester.startGesture(before.center);
          await tester.pump(const Duration(milliseconds: 600));
          await hold.moveBy(const Offset(2, 1));
          await hold.up();
          await tester.pumpAndSettle();
          expect(_pointerEvents(bridge).map((e) => (e['phase'], e['button'])), [
            ('down', 1),
            ('up', 1),
          ]);
        }
        if (fixed && !trackpad) {
          bridge.sink.items.clear();
          await tester.tapAt(before.center);
          await tester.dragFrom(before.center, const Offset(36, 0));
          await tester.pumpAndSettle();
          final phases = _pointerEvents(bridge).map((e) => e['phase']).toList();
          expect(phases.take(3), ['down', 'up', 'down']);
          expect(phases, contains('move'));
          expect(phases.last, 'up');
          expect(tester.getRect(video), before);
        }
        if (!vertical) {
          await tester.pumpAndSettle();
          final drag = await tester.startGesture(before.center);
          for (var sample = 0; sample < 8; sample++) {
            await drag.moveBy(const Offset(4, 2));
            await tester.pump(const Duration(milliseconds: 8));
          }
          await drag.up();
          await tester.pump();
          expect(tester.getRect(video).topLeft, isNot(before.topLeft));
          expect(tester.getSize(video), layout);
          expect(presenter.builds, builds);
        }
        await tester.pumpWidget(const SizedBox());
        bridge.complete(epoch: 1);
        await tester.pumpAndSettle();
        expect(tester.takeException(), isNull);
      },
      variant: TargetPlatformVariant.only(
        fixed ? TargetPlatform.android : TargetPlatform.windows,
      ),
    );
  }
  testWidgets(
    'zoomed trackpad follows the cursor and held drag without shifting input',
    (tester) async {
      final bridge = _VideoBridge();
      final presenter = _Presenter();
      await tester.pumpWidget(
        MaterialApp(
          locale: const Locale('zh'),
          supportedLocales: AppLocalizations.supportedLocales,
          localizationsDelegates: AppLocalizations.localizationsDelegates,
          home: Scaffold(
            body: WorkspaceDeviceSurfaceContent(
              owner: null,
              windowId: null,
              title: 'Desktop',
              createController: (nodeId, windowId) => DeviceSurfaceController(
                nodeId: nodeId,
                windowId: windowId,
                clients: GeneratedCoreProxyClients(bridge),
                createPresenter: () => presenter,
              ),
            ),
          ),
        ),
      );
      await tester.pumpAndSettle();
      await tester.tap(find.text('接管'));
      await tester.pumpAndSettle();
      await tester.tap(find.byTooltip('远控操作（控制中）'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('触控板'));
      await tester.pumpAndSettle();
      await tester.tapAt(const Offset(8, 8));
      await tester.pumpAndSettle();

      final video = find.byKey(const ValueKey('device-video'));
      final viewport = tester.getRect(
        find.byKey(const ValueKey('device-pointer-overlay')),
      );
      final center = viewport.center;
      final left = await tester.startGesture(center - const Offset(50, 0));
      final right = await tester.startGesture(
        center + const Offset(50, 0),
        pointer: 2,
      );
      await left.moveBy(const Offset(-50, 0));
      await right.moveBy(const Offset(50, 0));
      await tester.pump();
      await left.up();
      await right.up();
      await tester.pumpAndSettle();
      final zoomed = tester.getRect(video);
      expect(zoomed.width, viewport.width * 2);
      final builds = presenter.builds;
      bridge.sink.items.clear();

      final finger = await tester.startGesture(center);
      await finger.moveBy(const Offset(40, 0));
      await tester.pump(const Duration(milliseconds: 16));
      expect(tester.getRect(video), zoomed);
      final nearEdge = viewport.bottomRight - const Offset(12, 12);
      await finger.moveTo(nearEdge);
      await finger.up();
      await tester.pump(const Duration(milliseconds: 16));
      final shifted = tester.getRect(video);
      expect(shifted, zoomed.shift(const Offset(-36, -36)));
      final move = _pointerEvents(bridge).last;
      expect(
        move['x'],
        closeTo((nearEdge.dx - zoomed.left) * 1920 / zoomed.width, .001),
      );
      expect(
        move['y'],
        closeTo((nearEdge.dy - zoomed.top) * 1080 / zoomed.height, .001),
      );

      final drag = await tester.startGesture(center);
      await tester.pump(const Duration(milliseconds: 600));
      await drag.moveBy(const Offset(500, 300));
      await drag.up();
      await tester.pumpAndSettle();
      expect(tester.getRect(video).bottomRight, viewport.bottomRight);
      final up = _pointerEvents(bridge).last;
      expect(up['phase'], 'up');
      expect(up['x'], 1919);
      expect(up['y'], 1079);
      expect(presenter.builds, builds);
      await tester.pumpWidget(const SizedBox());
      await tester.pumpAndSettle();
    },
    variant: TargetPlatformVariant.only(TargetPlatform.windows),
  );
  testWidgets(
    'locked-window trackpad moves before drag recognition and repaints hover',
    (tester) async {
      final bridge = _VideoBridge();
      late DeviceSurfaceController controller;
      await tester.pumpWidget(
        MaterialApp(
          locale: const Locale('zh'),
          supportedLocales: AppLocalizations.supportedLocales,
          localizationsDelegates: AppLocalizations.localizationsDelegates,
          home: Scaffold(
            body: WorkspaceDeviceSurfaceContent(
              owner: null,
              windowId: 'window-7',
              title: 'Test window',
              createController: (nodeId, windowId) =>
                  controller = DeviceSurfaceController(
                    nodeId: nodeId,
                    windowId: windowId,
                    clients: GeneratedCoreProxyClients(bridge),
                    createPresenter: _Presenter.new,
                  ),
            ),
          ),
        ),
      );
      await tester.pump();
      bridge.complete(epoch: 1, key: true, sequence: 1);
      await tester.pumpAndSettle();
      controller.cursorMode = 'separate';
      controller.startControl();
      await tester.pumpAndSettle();
      await tester.tap(find.byTooltip('远控操作（控制中）'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('触控板'));
      await tester.pumpAndSettle();
      await tester.tapAt(const Offset(8, 8));
      await tester.pumpAndSettle();
      bridge.sink.items.clear();
      final rect = tester.getRect(find.byKey(const ValueKey('device-video')));
      final finger = await tester.startGesture(rect.center);
      await finger.moveBy(const Offset(1, 0));
      // An idle input stream delivers the first movement on the current turn.
      await tester.pump(Duration.zero);
      final move =
          (decodeCoreLink(bridge.sink.items.single as Uint8List) as List).single
              as Map;
      final dynamic painter = tester
          .widget<CustomPaint>(
            find.byKey(const ValueKey('device-pointer-overlay')),
          )
          .painter;
      expect(painter.cursor, Offset(move['x'], move['y']));
      expect(move['phase'], 'move');
      expect(move['x'], closeTo(960 + 1920 / rect.width, .001));
      expect((bridge.pushRequest!.args as Map)['windowId'], 'window-7');
      final second = await tester.startGesture(
        rect.center + const Offset(50, 0),
        pointer: 2,
      );
      await second.up();
      await finger.moveBy(const Offset(1, 0));
      await tester.pump(const Duration(milliseconds: 10));
      final resumed =
          (decodeCoreLink(bridge.sink.items.last as Uint8List) as List).single
              as Map;
      expect(resumed['x'], closeTo(960 + 3840 / rect.width, .001));
      await finger.up();
      await tester.pumpAndSettle();
      bridge.sink.items.clear();
      final nudge = await tester.startGesture(rect.center);
      await nudge.moveBy(const Offset(9, 0));
      await nudge.up();
      await tester.pump(const Duration(milliseconds: 10));
      expect(_pointerEvents(bridge).map((event) => event['phase']), ['move']);
      await tester.tapAt(rect.center);
      await tester.pumpAndSettle();
      expect(_pointerEvents(bridge).map((event) => event['phase']), [
        'move',
        'down',
        'up',
      ]);
      final mouse = await tester.createGesture(kind: PointerDeviceKind.mouse);
      await mouse.addPointer(location: rect.center);
      await mouse.moveTo(rect.center + const Offset(20, 10));
      await tester.pump(const Duration(milliseconds: 10));
      expect(
        painter.cursor,
        Offset(960 + 20 * 1920 / rect.width, 540 + 10 * 1080 / rect.height),
      );
      await mouse.removePointer();
      bridge.sink.items.clear();
      final pad = await tester.createGesture(kind: PointerDeviceKind.trackpad);
      await pad.panZoomStart(rect.center);
      await pad.panZoomUpdate(rect.center, pan: const Offset(4, -12));
      await pad.panZoomEnd();
      await tester.pump();
      final scroll =
          (decodeCoreLink(bridge.sink.items.single as Uint8List) as List)
              .single;
      expect(scroll['type'], 'scroll');
      expect(scroll['dx'], -4);
      expect(scroll['dy'], 12);
      await tester.pumpWidget(const SizedBox());
      bridge.complete(epoch: 1);
      await tester.pumpAndSettle();
      expect(tester.takeException(), isNull);
    },
  );
  testWidgets(
    'bottom controls map IME composition and deletion without a local editor',
    (tester) async {
      final bridge = _VideoBridge()..physicalKeyboard = true;
      addTearDown(tester.view.resetViewInsets);
      await tester.pumpWidget(
        MaterialApp(
          locale: const Locale('zh'),
          supportedLocales: AppLocalizations.supportedLocales,
          localizationsDelegates: AppLocalizations.localizationsDelegates,
          home: Scaffold(
            body: WorkspaceDeviceSurfaceContent(
              owner: null,
              windowId: 'window-7',
              title: 'Test window',
              createController: (nodeId, windowId) => DeviceSurfaceController(
                nodeId: nodeId,
                windowId: windowId,
                clients: GeneratedCoreProxyClients(bridge),
                createPresenter: _Presenter.new,
              ),
            ),
          ),
        ),
      );
      await tester.pump();
      bridge.complete(epoch: 1, key: true, sequence: 1);
      await tester.pumpAndSettle();
      expect(tester.getRect(find.text('接管')).top, greaterThan(500));
      final picture = find
          .ancestor(
            of: find.byKey(const ValueKey('device-pointer-overlay')),
            matching: find.byType(GestureDetector),
          )
          .first;
      expect(
        tester.getRect(picture).bottom,
        lessThanOrEqualTo(tester.getRect(find.text('接管')).top),
      );
      await tester.tap(find.text('接管'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('输入'));
      await tester.pumpAndSettle();
      expect(tester.testTextInput.isVisible, isTrue);
      expect(find.byType(TextField), findsNothing);
      expect(find.byType(AlertDialog), findsNothing);
      bridge.sink.items.clear();
      tester.testTextInput.updateEditingValue(
        const TextEditingValue(
          text: '\u200bzhong',
          selection: TextSelection.collapsed(offset: 6),
          composing: TextRange(start: 1, end: 6),
        ),
      );
      await tester.pump(const Duration(milliseconds: 10));
      expect(bridge.sink.items, isEmpty);
      tester.testTextInput.updateEditingValue(
        const TextEditingValue(
          text: '\u200b中文',
          selection: TextSelection.collapsed(offset: 3),
        ),
      );
      await tester.pump(const Duration(milliseconds: 10));
      tester.testTextInput.updateEditingValue(
        const TextEditingValue(
          text: '',
          selection: TextSelection.collapsed(offset: 0),
        ),
      );
      tester.testTextInput.updateEditingValue(
        const TextEditingValue(
          text: '\u200b\n',
          selection: TextSelection.collapsed(offset: 2),
        ),
      );
      await tester.testTextInput.receiveAction(TextInputAction.newline);
      await tester.pump(const Duration(milliseconds: 10));
      final events = bridge.sink.items
          .expand((item) => decodeCoreLink(item as Uint8List) as List)
          .toList();
      expect(
        events.where((event) => event['type'] == 'text').single['text'],
        '中文',
      );
      expect(
        events
            .where((event) => event['type'] == 'key')
            .map((event) => [event['usage'], event['down']]),
        [
          [42, true],
          [42, false],
          [40, true],
          [40, false],
        ],
      );
      bridge.sink.items.clear();
      // Android soft keyboards send scan-code-zero keys outside the USB HID page.
      for (final type in [
        ui.KeyEventType.down,
        ui.KeyEventType.repeat,
        ui.KeyEventType.up,
      ]) {
        // Exercise native key delivery through Focus with a synthetic physical code.
        // ignore: deprecated_member_use
        tester.binding.keyEventManager.handleKeyData(
          ui.KeyData(
            type: type,
            logical: LogicalKeyboardKey.backspace.keyId,
            physical: 0x1100000043,
            timeStamp: Duration.zero,
            character: null,
            synthesized: true,
          ),
        );
      }
      await tester.pump(const Duration(milliseconds: 10));
      final deletes = bridge.sink.items.expand(
        (item) => decodeCoreLink(item as Uint8List) as List,
      );
      expect(deletes.map((event) => [event['usage'], event['down']]), [
        [42, true],
        [42, true],
        [42, false],
      ]);
      tester.view.viewInsets = const FakeViewPadding(bottom: 180);
      await tester.pump();
      expect(
        tester.getRect(picture).bottom,
        lessThanOrEqualTo(tester.getRect(find.text('收起')).top),
      );
      tester.testTextInput.hide();
      tester.view.resetViewInsets();
      await tester.pumpAndSettle();
      await tester.tap(find.text('输入'));
      await tester.pumpAndSettle();
      expect(tester.testTextInput.isVisible, isTrue);
      tester.view.viewInsets = const FakeViewPadding(bottom: 180);
      await tester.pump();
      await tester.tap(find.text('收起'));
      await tester.pumpAndSettle();
      tester.view.resetViewInsets();
      await tester.pumpAndSettle();
      expect(tester.testTextInput.hasAnyClients, isFalse);
      await tester.tap(find.text('输入'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('快捷键'));
      await tester.pumpAndSettle();
      expect(tester.testTextInput.hasAnyClients, isFalse);
      expect(find.byType(BottomSheet), findsOneWidget);
      await tester.tap(find.text('返回'));
      await tester.tap(find.text('返回'));
      await tester.pump(const Duration(milliseconds: 10));
      final actions = bridge.sink.items
          .expand((item) => decodeCoreLink(item as Uint8List) as List)
          .where((event) => event['type'] == 'action')
          .toList();
      expect(actions, hasLength(2));
      expect(actions.first['action']['parameters']['key_code'], 'BACK');
      await tester.tap(find.byTooltip('关闭'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('输入'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('释放控制'));
      await tester.pumpAndSettle();
      expect(tester.testTextInput.hasAnyClients, isFalse);
      expect(tester.takeException(), isNull);
      await tester.pumpWidget(const SizedBox());
      bridge.complete(epoch: 1);
      await tester.pumpAndSettle();
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'swipes pan locally, pinch anchors at fingers and held drags control',
    (tester) async {
      final bridge = _VideoBridge();
      final opening = Completer<void>();
      bridge.openingInput = opening.future;
      await tester.pumpWidget(
        MaterialApp(
          locale: const Locale('zh'),
          supportedLocales: AppLocalizations.supportedLocales,
          localizationsDelegates: AppLocalizations.localizationsDelegates,
          home: Scaffold(
            body: WorkspaceDeviceSurfaceContent(
              owner: null,
              windowId: 'window-7',
              title: 'Test window',
              createController: (nodeId, windowId) => DeviceSurfaceController(
                nodeId: nodeId,
                windowId: windowId,
                clients: GeneratedCoreProxyClients(bridge),
                createPresenter: _Presenter.new,
              ),
            ),
          ),
        ),
      );
      await tester.pump();
      bridge.complete(epoch: 1, key: true, sequence: 1);
      await tester.pumpAndSettle();
      const start = Offset(240, 260);
      final video = find.byKey(const ValueKey('device-video'));
      final initialRect = tester.getRect(video);
      final pan = await tester.startGesture(start);
      await pan.moveBy(const Offset(50, 30));
      await pan.up();
      await tester.pump();
      expect(
        tester.getRect(video).topLeft - initialRect.topLeft,
        const Offset(50, 30),
      );
      await tester.tapAt(start);
      expect(bridge.pushRequest, isNull);

      await tester.tap(find.text('接管'));
      await tester.pumpAndSettle();
      expect(find.text('正在接管…'), findsOneWidget);
      await tester.tapAt(start);
      opening.complete();
      await tester.pumpAndSettle();
      expect(bridge.sink.items, isEmpty);
      expect(find.text('释放控制'), findsOneWidget);

      await tester.tapAt(const Offset(240, 50));
      await tester.tapAt(start);
      await tester.pump(const Duration(milliseconds: 10));
      final tap = bridge.sink.items
          .expand((item) => decodeCoreLink(item as Uint8List) as List)
          .toList();
      expect(tap.map((event) => event['phase']), ['down', 'up']);
      final drag = await tester.startGesture(start);
      await tester.pump(const Duration(milliseconds: 600));
      await drag.moveBy(const Offset(50, 0));
      await drag.moveBy(const Offset(20, 0));
      await tester.pump(const Duration(milliseconds: 10));
      final moves = decodeCoreLink(bridge.sink.items.last as Uint8List) as List;
      expect(moves.map((event) => event['phase']), ['move']);
      final down =
          (decodeCoreLink(bridge.sink.items[2] as Uint8List) as List).single;
      expect(down['phase'], 'down');
      expect(down['x'], tap.first['x']);
      expect(moves.last['x'], greaterThan(down['x'] as num));

      await drag.up();
      await tester.pump(const Duration(milliseconds: 10));
      final released =
          decodeCoreLink(bridge.sink.items.last as Uint8List) as List;
      expect(released.map((event) => event['phase']), ['up']);
      final dragPhases = bridge.sink.items
          .expand((item) => decodeCoreLink(item as Uint8List) as List)
          .map((event) => event['phase'])
          .toList();
      expect(dragPhases.take(3), ['down', 'up', 'down']);
      expect(
        dragPhases.sublist(3, dragPhases.length - 1),
        everyElement('move'),
      );
      expect(dragPhases.last, 'up');
      final beforeLocalGestures = bridge.sink.items.length;

      final beforePinch = tester.getRect(video);
      const focal = Offset(300, 300);
      final normalized = Offset(
        (focal.dx - beforePinch.left) / beforePinch.width,
        (focal.dy - beforePinch.top) / beforePinch.height,
      );
      final left = await tester.startGesture(focal - const Offset(50, 0));
      final right = await tester.startGesture(
        focal + const Offset(50, 0),
        pointer: 2,
      );
      await left.moveBy(const Offset(-30, 20));
      await right.moveBy(const Offset(70, 20));
      await tester.pump();
      final afterPinch = tester.getRect(video);
      expect(afterPinch.width, greaterThan(beforePinch.width));
      expect(
        afterPinch.left + normalized.dx * afterPinch.width,
        closeTo(focal.dx + 20, .01),
      );
      expect(
        afterPinch.top + normalized.dy * afterPinch.height,
        closeTo(focal.dy + 20, .01),
      );
      await right.up();
      final beforePan = tester.getRect(video);
      await left.moveBy(const Offset(40, 20));
      await tester.pump();
      final afterPan = tester.getRect(video);
      expect(afterPan.topLeft - beforePan.topLeft, const Offset(40, 20));
      await left.up();
      await tester.pump(const Duration(milliseconds: 10));
      expect(bridge.sink.items, hasLength(beforeLocalGestures));

      await tester.tap(find.byTooltip('远控操作（控制中）'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('重置缩放'));
      await tester.pumpAndSettle();
      final fitted = tester.getRect(video);
      final inwardLeft = await tester.startGesture(const Offset(250, 300));
      final inwardRight = await tester.startGesture(
        const Offset(350, 300),
        pointer: 2,
      );
      await inwardLeft.moveBy(const Offset(35, 0));
      await inwardRight.moveBy(const Offset(-35, 0));
      await tester.pump();
      final elastic = tester.getRect(video);
      expect(elastic.width, lessThan(fitted.width));
      expect(elastic.width, greaterThanOrEqualTo(fitted.width * .7));
      await inwardRight.up();
      await inwardLeft.up();
      await tester.pump(const Duration(milliseconds: 80));
      expect(tester.getRect(video).width, lessThan(fitted.width));
      await tester.pumpAndSettle();
      expect(tester.getRect(video), fitted);

      await tester.pumpWidget(const SizedBox());
      bridge.complete(epoch: 1);
      await tester.pumpAndSettle();
      expect(tester.takeException(), isNull);
    },
    variant: TargetPlatformVariant.only(TargetPlatform.windows),
  );

  testWidgets(
    'missing packets retain the picture until the next independent frame',
    (tester) async {
      final bridge = _VideoBridge();
      final renderers = <_Presenter>[];
      final controller = DeviceSurfaceController(
        nodeId: 'device-b',
        windowId: 'window-7',
        clients: GeneratedCoreProxyClients(bridge),
        createPresenter: () {
          final presenter = _Presenter();
          renderers.add(presenter);
          return presenter;
        },
      );
      controller.setActive(true);
      await tester.pump();
      expect(bridge.watches, hasLength(1));
      bridge.complete(epoch: 1, key: true, sequence: 1, pts: 123000);
      await tester.pump();
      expect(renderers, hasLength(1));
      expect(renderers.single.timestamps, [123000]);
      expect(controller.presenter, renderers.single);
      var changes = 0;
      controller.addListener(() => changes++);
      bridge.complete(epoch: 1);
      await tester.pump();
      expect(controller.presenter, renderers.single);
      expect(changes, 0);
      bridge.complete(epoch: 2, key: false, sequence: 3, pts: 156000);
      await tester.pump();
      expect(controller.presenter, renderers.single);
      expect(renderers.single.timestamps, [123000]);
      expect(changes, 0);
      expect(renderers.single.resets, 1);
      await tester.pump(const Duration(milliseconds: 33));
      expect(
        (bridge.feedbackSinks.last.items.last as Map)['requestKeyFrame'],
        isTrue,
      );
      bridge.complete(epoch: 2, key: true, sequence: 4, pts: 189000);
      await tester.pump();
      expect(renderers.single.timestamps, [123000, 189000]);
      expect(changes, 0);
      controller.setActive(false);
      bridge.complete(epoch: 2, key: false, sequence: 5, pts: 222000);
      await tester.pump();
      expect(renderers.single.timestamps, [123000, 189000]);
      expect(renderers.last.closed, isTrue);
      expect(bridge.cancelledVideo, 1);
      expect((bridge.watches.last.args as Map)['targetNodeId'], 'device-b');
      controller.dispose();
    },
  );

  testWidgets(
    'receiver overload requests a key frame without replacing the presenter',
    (tester) async {
      final bridge = _VideoBridge();
      final renderer = _Presenter();
      final controller = DeviceSurfaceController(
        nodeId: 'device-b',
        windowId: null,
        clients: GeneratedCoreProxyClients(bridge),
        createPresenter: () => renderer,
      );
      controller.setActive(true);
      await tester.pump();
      bridge.complete(epoch: 1, key: true, sequence: 1, pts: 1000000);
      await tester.pump();
      renderer.requireKey = true;
      bridge.complete(epoch: 1);
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 33));
      expect(
        (bridge.feedbackSinks.last.items.last as Map)['requestKeyFrame'],
        isTrue,
      );
      expect(controller.presenter, same(renderer));
      renderer.requireKey = false;
      bridge.complete(epoch: 1, key: true, sequence: 2, pts: 1100000);
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 33));
      expect(
        (bridge.feedbackSinks.last.items.last as Map)['requestKeyFrame'],
        isFalse,
      );
      controller.setActive(false);
      bridge.complete(epoch: 1);
      await tester.pump();
      expect(renderer.closed, isTrue);
      controller.dispose();
    },
  );

  testWidgets(
    'feedback retires native input and coalesces while the writer is paused',
    (tester) async {
      final bridge = _VideoBridge()..feedbackHold = Completer<void>();
      final renderer = _Presenter()..consumed = 0;
      final controller = DeviceSurfaceController(
        nodeId: 'device-b',
        windowId: null,
        clients: GeneratedCoreProxyClients(bridge),
        createPresenter: () => renderer,
      );
      controller.setActive(true);
      await tester.pump();
      expect(controller.presenter, same(renderer));
      expect(renderer.timestamps, isEmpty);
      bridge.complete(epoch: 1, key: true, sequence: 1, pts: 1000);
      await tester.pump(const Duration(milliseconds: 33));
      final sink = bridge.feedbackSinks.single;
      expect(sink.items, hasLength(1));
      expect((sink.items.single as Map)['ready'], isTrue);
      expect((sink.items.single as Map)['retiredSequence'], 0);
      renderer.consumed = 1;
      await tester.pump(const Duration(seconds: 1));
      expect(sink.items, hasLength(1));
      bridge.feedbackHold!.complete();
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 33));
      expect((sink.items.last as Map)['retiredSequence'], 1);
      controller.setActive(false);
      await tester.pump();
      expect(bridge.cancelledVideo, 1);
      expect(renderer.closed, isTrue);
      expect(sink.closed, isTrue);
      controller.dispose();
    },
  );

  testWidgets('asynchronous decoder failures close the video subscription', (
    tester,
  ) async {
    final bridge = _VideoBridge();
    final renderer = _Presenter();
    final controller = DeviceSurfaceController(
      nodeId: 'device-b',
      windowId: null,
      clients: GeneratedCoreProxyClients(bridge),
      createPresenter: () => renderer,
    );
    controller.setActive(true);
    await tester.pump();
    renderer.failed = true;
    await tester.pump(const Duration(milliseconds: 33));
    await tester.pump();
    expect(controller.error, contains('test hardware failure'));
    expect(renderer.closed, isTrue);
    expect(bridge.cancelledVideo, 1);
    controller.dispose();
  });

  test('losing manual control leaves continuous video running', () async {
    final bridge = _VideoBridge();
    final presenter = _Presenter();
    final controller = DeviceSurfaceController(
      nodeId: 'device-b',
      windowId: 'window-7',
      clients: GeneratedCoreProxyClients(bridge),
      createPresenter: () => presenter,
    );
    controller.setActive(true);
    await Future<void>.delayed(Duration.zero);
    bridge.complete(epoch: 1, key: true, sequence: 1, pts: 120000);
    await Future<void>.delayed(Duration.zero);
    controller.startControl();
    bridge.sink.failAdd = StateError('Input target unavailable');
    await Future<void>.delayed(Duration.zero);
    expect(controller.controlling, isTrue);
    final lostControl = Completer<void>();
    controller.addListener(() {
      if (controller.controlError != null && !lostControl.isCompleted) {
        lostControl.complete();
      }
    });
    controller.send({'type': 'key', 'usage': 5, 'down': true});
    await lostControl.future;
    expect(bridge.sink.items, hasLength(1));
    expect(bridge.sink.closed, isTrue);
    expect(controller.controlError, contains('Input target unavailable'));
    expect(controller.controlling, isFalse);
    expect(controller.error, isNull);

    bridge.complete(epoch: 1, sequence: 2, pts: 150000);
    await Future<void>.delayed(Duration.zero);
    expect(controller.presenter, same(presenter));
    expect(presenter.timestamps, [120000, 150000]);
    controller.startControl();
    await Future<void>.delayed(Duration.zero);
    expect(controller.controlError, isNull);
    expect(controller.controlling, isTrue);
    controller.dispose();
    bridge.complete(epoch: 1);
    await Future<void>.delayed(Duration.zero);
  });

  testWidgets('blur releases input while leaving the video session open', (
    tester,
  ) async {
    final bridge = _VideoBridge();
    final controller = DeviceSurfaceController(
      nodeId: 'device-b',
      windowId: 'window-7',
      clients: GeneratedCoreProxyClients(bridge),
      createPresenter: _Presenter.new,
    );
    controller.setActive(true);
    await tester.pump();
    bridge.complete(epoch: 1, key: true, sequence: 1, pts: 120000);
    await tester.pump();
    controller.startControl();
    await tester.pump();
    controller.setInteractive(false);
    controller.send({'type': 'key', 'usage': 5, 'down': true});
    await tester.pump(const Duration(milliseconds: 10));
    expect(decodeCoreLink(bridge.sink.items.single as Uint8List), [
      {'type': 'release'},
    ]);
    expect(controller.presenter, isNotNull);
    expect(
      bridge.watches.where((call) => call.propertyName == 'watchDeviceVideo'),
      hasLength(1),
    );
    expect(bridge.cancelledVideo, 0);
    controller.setInteractive(true);
    controller.setActive(false);
    bridge.complete(epoch: 1);
    await tester.pump();
    expect(bridge.sink.closed, isTrue);
    expect(bridge.cancelledVideo, 1);
    controller.dispose();
  });

  testWidgets(
    'locking another window waits for the old target to release control',
    (tester) async {
      final bridge = _VideoBridge();
      final controller = DeviceSurfaceController(
        nodeId: 'device-b',
        windowId: null,
        clients: GeneratedCoreProxyClients(bridge),
        createPresenter: _Presenter.new,
      );
      controller.setActive(true);
      await tester.pump();
      bridge.complete(epoch: 1, key: true, sequence: 1, pts: 120000);
      await tester.pump();
      controller.startControl();
      await tester.pump();
      expect((bridge.pushRequest!.args as Map)['windowId'], isNull);
      bridge.sink.holdClose = Completer<void>();
      final switched = controller.switchWindow('window-7');
      expect(controller.presenter, isNull);
      expect(controller.controlling, isFalse);
      bridge.complete(epoch: 1);
      await tester.pump();
      expect(bridge.cancelledVideo, 1);
      controller.startControl();
      expect(controller.controlling, isFalse);
      bridge.sink.holdClose!.complete();
      await tester.pump();
      expect(await switched, isTrue);
      final capture = bridge.watches.last;
      expect((capture.args as Map)['windowId'], 'window-7');
      controller.startControl();
      await tester.pump();
      expect((bridge.pushRequest!.args as Map)['windowId'], 'window-7');
      controller.dispose();
      bridge.complete(epoch: 1);
      await tester.pump();
    },
  );
  test('letterbox and zoom retain native source coordinates', () {
    final geometry = DeviceSurfaceGeometry(
      viewport: const Size(1000, 1000),
      source: const Size(1920, 1080),
    );
    expect(
      geometry.toSource(const Offset(500, 500))!.dx,
      closeTo(960, 0.00001),
    );
    expect(
      geometry.toSource(const Offset(500, 500))!.dy,
      closeTo(540, 0.00001),
    );
    expect(geometry.toSource(const Offset(500, 100)), isNull);
    final zoom = DeviceSurfaceGeometry(
      viewport: const Size(1000, 1000),
      source: const Size(1920, 1080),
      zoom: 2,
      pan: const Offset(100, -50),
    );
    final point = zoom.toSource(zoom.toViewer(const Offset(320, 240)))!;
    expect(point.dx, closeTo(320, 0.00001));
    expect(point.dy, closeTo(240, 0.00001));
    expect(geometry.toSource(const Offset(-50, 100), clamp: true), Offset.zero);
  });

  testWidgets(
    'a pending native open stays bound to its device and closes when hidden',
    (tester) async {
      final bridge = _DeviceBridge();
      final controller = DeviceSurfaceController(
        nodeId: 'device-b',
        windowId: 'window-7',
        clients: GeneratedCoreProxyClients(bridge),
      );
      controller.setActive(true);
      await tester.pump();
      expect(bridge.calls.map((r) => r.methodName), [
        'deviceSurfaceCapabilities',
      ]);
      expect(controller.maxFps, 60);
      await tester.pump(const Duration(seconds: 10));
      expect(
        bridge.watches.where((r) => r.propertyName == 'watchDeviceVideo'),
        hasLength(1),
      );
      for (final request in bridge.calls) {
        expect((request.args as Map)['targetNodeId'], 'device-b');
      }
      expect((bridge.watches.last.args as Map)['windowId'], 'window-7');
      controller.setActive(false);
      bridge.frame.complete(
        encodeCoreLink({
          'Ok': {
            'sessionId': 'video-1',
            'codec': 'h264',
            'encoder': 'test-hardware',
            'cursorMode': 'embedded',
            'width': 1280,
            'height': 720,
            'sourceWidth': 1920,
            'sourceHeight': 1080,
          },
        }),
      );
      await tester.pump(const Duration(seconds: 2));
      expect(controller.presenter, isNull);
      expect(bridge.cancelledVideo, 1);
      expect(bridge.feedbackSinks, isEmpty);
      expect(
        bridge.watches.where((r) => r.propertyName == 'watchDeviceVideo'),
        hasLength(1),
      );
      controller.dispose();
    },
  );

  testWidgets(
    'release waits for closure and a new control session can flush input',
    (tester) async {
      final bridge = _DeviceBridge();
      final controller = DeviceSurfaceController(
        nodeId: 'device-b',
        windowId: null,
        clients: GeneratedCoreProxyClients(bridge),
      );
      controller.setActive(true);
      await tester.pump();
      controller.startControl();
      await tester.pump();
      controller.send({'type': 'key', 'usage': 4, 'down': true});
      bridge.sink.holdClose = Completer<void>();
      final stopped = controller.stopControl();
      await tester.pump();
      expect(controller.releasingControl, isTrue);
      controller.startControl();
      expect(controller.controlling, isFalse);
      bridge.sink.holdClose!.complete();
      await tester.pump();
      await stopped;
      expect(controller.releasingControl, isFalse);
      controller.startControl();
      await tester.pump();
      controller.send({'type': 'key', 'usage': 5, 'down': true});
      await tester.pump(const Duration(milliseconds: 10));
      final events =
          decodeCoreLink(bridge.sink.items.single as Uint8List) as List;
      expect(events.single['usage'], 5);
      controller.setActive(false);
      await tester.pump();
      bridge.frame.completeError(StateError('closed capture'));
      await tester.pump();
      controller.dispose();
    },
  );

  testWidgets(
    'motion coalesces while transitions retain order and stream closure',
    (tester) async {
      final bridge = _DeviceBridge();
      final controller = DeviceSurfaceController(
        nodeId: 'device-b',
        windowId: 'window-7',
        clients: GeneratedCoreProxyClients(bridge),
      );
      controller.setActive(true);
      await tester.pump();
      controller.startControl();
      await tester.pump();
      for (var x = 1; x <= 50; x++) {
        controller.send({
          'type': 'pointer',
          'phase': 'move',
          'x': x,
          'y': 2,
          'button': 0,
        });
      }
      controller.send({
        'type': 'pointer',
        'phase': 'down',
        'x': 50,
        'y': 2,
        'button': 0,
      });
      controller.send({'type': 'key', 'usage': 224, 'down': true});
      controller.send({'type': 'key', 'usage': 224, 'down': false});
      await tester.pump(const Duration(milliseconds: 10));
      final batch = bridge.sink.items
          .expand((item) => decodeCoreLink(item as Uint8List) as List)
          .toList();
      expect(bridge.sink.items, hasLength(3));
      expect(batch.map((e) => e['type']), ['pointer', 'pointer', 'key', 'key']);
      expect(batch.first['x'], 50);
      expect((bridge.pushRequest!.args as Map)['targetNodeId'], 'device-b');
      expect((bridge.pushRequest!.args as Map)['windowId'], 'window-7');
      final stopped = controller.stopControl();
      await tester.pump();
      await stopped;
      expect(bridge.sink.closed, isTrue);
      expect(controller.controlling, isFalse);
      controller.setActive(false);
      bridge.frame.completeError(StateError('late interrupted capture'));
      await tester.pump();
      controller.dispose();
    },
  );
}

/// Finds the picture pin switch independently of the localized title.
Finder get _fixedMenuItem => find.byType(SatinSwitchTile);

/// Reads native pointer transitions from the actual encoded input batches.
List<Map> _pointerEvents(_VideoBridge bridge) => bridge.sink.items
    .expand((item) => decodeCoreLink(item as Uint8List) as List)
    .where((event) => event['type'] == 'pointer')
    .cast<Map>()
    .toList();

class _Presenter extends FvpLiveVideo {
  /// Tracks hardware presenter ownership without allocating a real test texture.
  _Presenter() : super.platform();
  final timestamps = <int>[];
  bool closed = false;
  int resets = 0;
  int builds = 0;
  bool _requireKey = false;
  bool get requireKey => _requireKey;

  /// Publishes key-frame recovery changes through the production progress contract.
  set requireKey(bool value) {
    _requireKey = value;
    onProgress?.call();
  }

  bool _failed = false;
  bool get failed => _failed;

  /// Signals native failure through the progress event instead of a polling timer.
  set failed(bool value) {
    _failed = value;
    onProgress?.call();
  }

  @override
  String? get decoder => 'test-hardware';
  @override
  String? get error => null;
  @override
  int? get textureId => 1;
  @override
  int get queuedMilliseconds => 0;
  int? _consumed;
  int? get consumed => _consumed;

  /// Publishes asynchronous decoder retirement without waiting for the lease heartbeat.
  set consumed(int? value) {
    _consumed = value;
    onProgress?.call();
  }

  @override
  int get retiredPackets {
    if (failed) throw StateError('test hardware failure');
    return consumed ?? timestamps.length;
  }

  @override
  bool get needsKeyFrame => requireKey;

  /// Records native prediction resets without removing the displayed picture.
  @override
  void reset() => resets++;

  /// Completes negotiated receiver initialization.
  @override
  Future<void> open({
    required String codec,
    required int width,
    required int height,
  }) async {}

  /// Records the original capture PTS delivered to the video backend.
  @override
  void append(Uint8List bytes, {required int ptsUs, required bool keyFrame}) =>
      timestamps.add(ptsUs);

  /// Supplies a test-only presentation surface.
  @override
  Widget buildView() {
    builds++;
    return const SizedBox(key: ValueKey('device-video'));
  }

  /// Confirms release when a viewer hides or changes target.
  @override
  Future<void> close() async {
    closed = true;
  }
}

class _VideoBridge extends _DeviceBridge {
  /// Opens metadata independently of the first access unit, as production Watch does.
  @override
  Stream<CoreEvent> watchStream(CoreWatchRequest request) {
    final stream = super.watchStream(request);
    scheduleMicrotask(() {
      if (!streams.last.isClosed)
        streams.last.add(videoEvent(request, 'opened'));
    });
    return stream;
  }

  /// Pushes arbitrary source notifications without requiring a matching read call.
  void complete({
    required int epoch,
    bool key = false,
    int? sequence,
    int pts = 0,
  }) {
    if (sequence == null || streams.last.isClosed) return;
    streams.last.add(
      videoEvent(
        watches.last,
        'packet',
        packet: {
          'data': Uint8List.fromList([0, 0, 0, 1]),
          'ptsUs': pts,
          'sequence': sequence,
          'keyFrame': key,
        },
        epoch: epoch,
      ),
    );
  }
}

/// Encodes the same typed stream envelope consumed by the generated Watch client.
CoreEvent videoEvent(
  CoreWatchRequest request,
  String kind, {
  Map<String, Object?>? packet,
  int epoch = 0,
  Map<String, Object?>? session,
  Map<String, Object?>? cursor,
}) => CoreEvent.raw(
  requestId: request.requestId,
  target: request.target,
  propertyName: request.propertyName,
  kind: 'Changed',
  valueBytes: encodeCoreLink({
    'kind': kind,
    'session': kind == 'opened'
        ? session ??
              {
                'sessionId': 'video-1',
                'codec': 'h264',
                'encoder': 'test-hardware',
                'cursorMode': 'embedded',
                'width': 1280,
                'height': 720,
                'sourceWidth': 1920,
                'sourceHeight': 1080,
              }
        : null,
    'feedbackToken': kind == 'opened' ? 'viewer-token' : null,
    'packet': packet,
    'cursor': cursor,
    'sourceWidth': 1920,
    'sourceHeight': 1080,
    'epoch': epoch,
    'thermalStatus': 0,
    'error': null,
  }),
  decodeValue: (bytes) => decodeCoreLink(bytes),
);

class _DeviceBridge extends OperitRuntimeBridge {
  bool physicalKeyboard = false;
  int maxFps = 120;
  final calls = <CoreCallRequest>[];
  final watches = <CoreWatchRequest>[];
  final streams = <StreamController<CoreEvent>>[];
  final feedbackSinks = <_InputSink>[];
  Completer<void>? feedbackHold;
  int cancelledVideo = 0;
  final frame = Completer<Uint8List>();
  var sink = _InputSink();
  CorePushRequest? pushRequest;
  Future<void>? openingInput;

  /// Leaves capture pending to verify bounded in-flight work and hidden-page behavior.
  @override
  Future<Uint8List> callBytes(CoreCallRequest request) {
    calls.add(request);
    if (request.methodName == 'deviceSurfaceCapabilities') {
      return Future.value(
        encodeCoreLink({
          'Ok': {
            'maxFps': maxFps,
            'physicalKeyboard': physicalKeyboard,
            'systemKeys': ['BACK'],
            'textMode': 'replace',
          },
        }),
      );
    }
    if (request.methodName == 'closeDeviceVideo') {
      return Future.value(encodeCoreLink({'Ok': null}));
    }
    return frame.future;
  }

  /// Records the generated target route and the lifetime of its reverse input stream.
  @override
  Future<CorePushSink> push(CorePushRequest request) async {
    if (request.methodName == 'submitDeviceVideoFeedback') {
      final feedback = _InputSink()..holdAdd = feedbackHold;
      feedbackSinks.add(feedback);
      return feedback;
    }
    pushRequest = request;
    await openingInput;
    if (sink.closed) sink = _InputSink();
    return sink;
  }

  /// Rejects unsupported snapshots for the cold video event stream.
  @override
  Future<CoreEvent> watchSnapshot(CoreWatchRequest request) =>
      throw UnimplementedError();

  /// Records immediate cancellation even when native opening or the next frame is still pending.
  @override
  Stream<CoreEvent> watchStream(CoreWatchRequest request) {
    watches.add(request);
    late final StreamController<CoreEvent> stream;
    stream = StreamController<CoreEvent>(
      onCancel: () {
        cancelledVideo++;
      },
    );
    streams.add(stream);
    frame.future.then(
      (bytes) {
        if (!stream.isClosed && stream.hasListener) {
          final result = decodeCoreLink(bytes) as List;
          stream.add(
            videoEvent(
              request,
              'opened',
              session: Map<String, Object?>.from(result[1] as Map),
            ),
          );
        }
      },
      onError: (Object error, StackTrace stack) {
        if (!stream.isClosed && stream.hasListener)
          stream.addError(error, stack);
      },
    );
    return stream.stream;
  }
}

class _InputSink implements CorePushSink {
  final items = <Object?>[];
  bool closed = false;
  Completer<void>? holdClose;
  Object? failAdd;
  Completer<void>? holdAdd;

  /// Records ordered batches accepted by the generated reverse-stream transport.
  @override
  Future<void> add(Object? item) async {
    items.add(item);
    final error = failAdd;
    if (error != null) throw error;
    await holdAdd?.future;
  }

  /// Confirms that detaching a controller closes its owning input stream.
  @override
  Future<void> close() async {
    closed = true;
    await holdClose?.future;
  }
}
