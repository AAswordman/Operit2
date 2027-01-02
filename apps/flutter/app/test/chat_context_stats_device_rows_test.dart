import 'package:operit2/core/logging/ClientLogger.dart';
import 'dart:async';
import 'dart:io';
import 'dart:math' as math;
import 'dart:ui' as ui;

import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:operit2/core/bridge/OperitRuntimeBridge.dart';
import 'package:operit2/core/link/CoreLinkCodec.dart';
import 'package:operit2/core/link/CoreLinkProtocol.dart';
import 'package:operit2/core/proxy/generated/CoreProxyModels.g.dart';
import 'package:operit2/data/preferences/UserPreferencesManager.dart';
import 'package:operit2/l10n/generated/app_localizations.dart';
import 'package:operit2/ui/common/components/M3LoadingIndicator.dart';
import 'package:operit2/ui/features/chat/components/workspace/ChatContextStatsTopBarButton.dart';
import 'package:operit2/ui/features/chat/components/workspace/context_stats/TopBarDynamicCapsule.dart';
import 'package:operit2/ui/features/chat/components/workspace/context_stats/SpaceSyncRouteDetails.dart';
import 'package:operit2/ui/features/chat/viewmodel/ChatViewModel.dart';
import 'package:operit2/ui/theme/OperitTheme.dart';

void main() {
  setUpAll(ClientLogger.initialize);
  const captureDir = String.fromEnvironment('SYNC_ROUTE_SCREENSHOT_DIR');
  setUpAll(() async {
    if (captureDir.isEmpty) return;
    await _loadScreenshotFont('HarmonyOS Sans SC', [
      for (final weight in ['Thin', 'Light', 'Regular', 'Medium', 'Bold'])
        'assets/fonts/HarmonyOS_Sans_SC_$weight.ttf',
    ]);
    await _loadScreenshotFont('MaterialIcons', [
      'build/unit_test_assets/fonts/MaterialIcons-Regular.otf',
    ]);
  });

  testWidgets(
    'local route progress opens details and errors without switching nodes',
    (tester) async {
      tester.view.physicalSize = const Size(440, 780);
      tester.view.devicePixelRatio = 1;
      addTearDown(tester.view.resetPhysicalSize);
      addTearDown(tester.view.resetDevicePixelRatio);
      final bridge = _syncBridge();
      addTearDown(bridge.syncEvents.close);
      addTearDown(bridge.fileEvents.close);
      final disableShadows = debugDisableShadows;
      if (captureDir.isNotEmpty) debugDisableShadows = false;
      try {
        final boundary = GlobalKey();
        await tester.pumpWidget(_syncScreenshotApp(tester, bridge, boundary));
        bridge.syncEvents.add([_syncProgress('relay')]);
        await tester.pumpAndSettle();
        expect(find.byIcon(Icons.sync_rounded), findsOneWidget);
        await tester.tap(find.byType(TopBarDynamicCapsule));
        await tester.pump();
        await tester.pump(const Duration(milliseconds: 400));
        expect(find.text('64%'), findsOneWidget);
        expect(find.byIcon(Icons.sync_rounded), findsOneWidget);
        await _captureSyncScreen(
          tester,
          boundary,
          captureDir,
          'sync-quiet.png',
        );
        await tester.tap(find.byType(SyncRouteMarker));
        await tester.pump();
        await tester.pump(const Duration(milliseconds: 400));
        expect(find.text('64%'), findsNWidgets(2));
        expect(find.text('正在应用数据记录'), findsOneWidget);
        expect(find.text('128 / 200 条'), findsNothing);
        expect(find.text('正在核对设备空间和同步权限'), findsNothing);
        expect(find.text('正在传输文件'), findsNothing);
        expect(find.text('待应用 2 条'), findsNothing);
        const document = 'workspaces/Operit2/docs/同步设计.md';
        bridge.fileEvents.add(
          WorkspaceSyncActivity(path: document, applying: true),
        );
        await tester.pump();
        await tester.pump();
        expect(find.text('本机正在应用文件事务'), findsOneWidget);
        expect(
          find.descendant(
            of: find.byType(SpaceSyncRouteDetails),
            matching: find.byTooltip(document),
          ),
          findsOneWidget,
        );
        expect(find.text('回执 · 记录'), findsNothing);
        expect(bridge.switchCalls, isEmpty);
        await _captureSyncScreen(
          tester,
          boundary,
          captureDir,
          'sync-in-progress.png',
        );

        bridge.fileEvents.add(null);
        await tester.pump();
        await tester.pump(const Duration(milliseconds: 500));
        expect(find.byTooltip(document), findsOneWidget);

        const mb = 1024 * 1024;
        final transfer = _syncProgress('relay').toJson()
          ..addAll({
            'stage': SpaceSyncStage.baselineFiles.value,
            'completedChecks': [
              SpaceSyncStage.checking,
              SpaceSyncStage.receipts,
              SpaceSyncStage.inventory,
              SpaceSyncStage.fileList,
              SpaceSyncStage.chatHistory,
            ].map((stage) => stage.value).toList(),
            'fileBytes': 512 * mb,
            'fileSize': 1024 * mb,
            'verifiedFileCount': 64,
            'batchFileCount': 1,
            'verifiedFileBytes': 64 * mb,
            'batchReusedBytes': 256 * mb,
            'transferredBytes': 320 * mb,
            'bytesPerSecond': 8 * mb,
            'pendingRecords': 0,
          });
        const scan = 'workspaces/Operit2/lib/main.dart';
        bridge.fileEvents.add(
          WorkspaceSyncActivity(path: scan, applying: false),
        );
        bridge.syncEvents.add([SpaceSyncProgress.fromJson(transfer)]);
        await tester.pump();
        await tester.pump(const Duration(milliseconds: 400));
        expect(find.text('58%'), findsNWidgets(2));
        expect(find.text('本机正在扫描差异'), findsOneWidget);
        expect(
          find.descendant(
            of: find.byType(SpaceSyncRouteDetails),
            matching: find.byTooltip(scan),
          ),
          findsOneWidget,
        );
        expect(find.byTooltip(document), findsNothing);
        expect(find.text('本批预计剩余 01:04'), findsOneWidget);
        expect(find.text('同步明细'), findsNothing);
        expect(find.text('已检查'), findsNothing);
        expect(find.text('64 / 65'), findsNothing);
        await _captureSyncScreen(
          tester,
          boundary,
          captureDir,
          'sync-transfer.png',
        );
        bridge.fileEvents.add(null);
        await tester.pump();
        await tester.pump(const Duration(milliseconds: 800));
        transfer['status'] = SpaceSyncStatus.waiting.value;
        transfer['retryAt'] = 300;
        bridge.syncEvents.add([SpaceSyncProgress.fromJson(transfer)]);
        await tester.pumpAndSettle();
        expect(find.text('8.0 MB/s'), findsNothing);
        expect(find.textContaining('本批预计剩余'), findsNothing);
        expect(find.byTooltip(scan), findsNothing);
        await _captureSyncScreen(
          tester,
          boundary,
          captureDir,
          'sync-paused.png',
        );

        const error =
            '传输文件时，等待 Mac mini 响应超时。\nfile transfer: peer response timed out';
        await tester.tapAt(const Offset(8, 28));
        await tester.pumpAndSettle();
        bridge.syncEvents.add([
          _syncProgress('relay', error: error, retry: true),
        ]);
        await tester.pumpAndSettle();
        expect(find.text('节点与路由'), findsNothing);
        expect(find.byIcon(Icons.pause_circle_outline_rounded), findsNothing);
        expect(find.byType(Dialog), findsNothing);
        expect(find.byType(SnackBar), findsNothing);

        await tester.tap(find.byType(TopBarDynamicCapsule));
        await tester.pumpAndSettle();
        expect(find.byIcon(Icons.pause_rounded), findsOneWidget);
        expect(find.text('62%'), findsNothing);
        expect(find.byType(SpaceSyncRouteDetails), findsNothing);
        bridge.syncEvents.add([_syncProgress('relay', error: error)]);
        await tester.pumpAndSettle();
        expect(find.byIcon(Icons.error_outline_rounded), findsOneWidget);
        expect(find.byType(SpaceSyncRouteDetails), findsNothing);
        expect(find.textContaining('响应超时'), findsNothing);

        await tester.tap(find.byIcon(Icons.error_outline_rounded));
        await tester.pumpAndSettle();
        expect(find.text('同步失败'), findsOneWidget);
        expect(find.text('传输文件时，等待 Mac mini 响应超时。'), findsOneWidget);
        expect(find.text('中断步骤 · 文件传输'), findsOneWidget);
        expect(find.text('18.0 MB / 40.0 MB'), findsNothing);
        expect(find.text('62%'), findsOneWidget);
        expect(find.text('正在应用数据记录'), findsNothing);
        expect(find.textContaining('下次重试'), findsNothing);
        await _captureSyncScreen(
          tester,
          boundary,
          captureDir,
          'sync-error-details.png',
        );
        final showError = find.text('查看原始错误');
        expect(find.text(error), findsNothing);
        await tester.ensureVisible(showError);
        await tester.tap(showError);
        await tester.pumpAndSettle();
        expect(find.text(error), findsOneWidget);
        expect(showError, findsOneWidget);
        final collapseError = find
            .ancestor(of: showError, matching: find.byType(InkWell))
            .first;
        await tester.ensureVisible(collapseError);
        await _captureSyncScreen(
          tester,
          boundary,
          captureDir,
          'sync-error-expanded.png',
        );
        await tester.tap(collapseError);
        await tester.pumpAndSettle();
        expect(find.text(error), findsNothing);
        expect(tester.takeException(), isNull);
        await tester.pumpWidget(const SizedBox.shrink());
      } finally {
        debugDisableShadows = disableShadows;
      }
    },
  );

  testWidgets(
    'observed sync stays inside the menu and connects its own endpoints',
    (tester) async {
      final bridge = _syncBridge();
      addTearDown(bridge.syncEvents.close);
      addTearDown(bridge.fileEvents.close);
      bridge.observations = [
        SpaceSyncObservation(
          deviceId: 'relay',
          progress: _syncProgress('studio'),
          hasError: false,
        ),
      ];
      await tester.pumpWidget(_syncScreenshotApp(tester, bridge, GlobalKey()));
      await tester.pumpAndSettle();
      expect(bridge.observationCalls, 0);
      expect(find.byIcon(Icons.sync_rounded), findsNothing);
      await tester.tap(find.byType(TopBarDynamicCapsule));
      await tester.pumpAndSettle();
      expect(bridge.observationCalls, 1);
      expect(find.text('其他设备的同步'), findsOneWidget);
      await tester.tap(find.byType(SyncRouteMarker));
      await tester.pumpAndSettle();
      expect(find.text('Mac mini · Studio PC'), findsOneWidget);
      expect(find.byType(SpaceSyncRouteDetails), findsOneWidget);
      expect(bridge.switchCalls, isEmpty);
      await tester.pumpWidget(const SizedBox.shrink());
    },
  );

  for (final direction in TextDirection.values) {
    for (final textScale in <double>[1, 2]) {
      for (final owner in <String>['local', 'offline']) {
        testWidgets(
          'decentralized fiber nodes stay compact at $textScale / $direction / owner=$owner',
          (tester) async {
            tester.view.physicalSize = const Size(320, 800);
            tester.view.devicePixelRatio = 1;
            addTearDown(tester.view.resetPhysicalSize);
            addTearDown(tester.view.resetDevicePixelRatio);
            await tester.pumpWidget(
              _app(
                _DeviceStatsBridge(owner),
                direction: direction,
                textScale: textScale,
              ),
            );
            await tester.pumpAndSettle();
            await tester.tap(find.byType(TopBarDynamicCapsule));
            await tester.pumpAndSettle();

            final menu = tester.getRect(
              find
                  .ancestor(
                    of: find.text('节点与路由'),
                    matching: find.byType(SingleChildScrollView),
                  )
                  .first,
            );
            if (owner == 'local') {
              expect(find.text('离线设备 (1)'), findsOneWidget);
              expect(find.byTooltip('windows-剑 · 离线'), findsNothing);
              await tester.ensureVisible(find.text('离线设备 (1)'));
              await tester.tap(find.text('离线设备 (1)'));
              await tester.pumpAndSettle();
            } else {
              expect(find.textContaining('离线设备'), findsNothing);
            }
            for (final device in _devices) {
              final executing = device.deviceId == owner;
              final status = <String>[
                if (device.deviceId == 'local') '本机',
                if (executing) '当前执行设备',
                if (!device.online)
                  '离线'
                else if (device.relayHops == 2)
                  '在线 · 2 跳中继'
                else
                  '在线',
              ].join('，');
              final row = find.bySemanticsLabel('${device.deviceName}，$status');
              expect(row, findsOneWidget);
              final rect = tester.getRect(row);
              expect(
                rect.height,
                lessThanOrEqualTo(math.max(44.0, 24 * textScale + 16)),
              );
              expect(rect.left, greaterThanOrEqualTo(menu.left));
              expect(rect.right, lessThanOrEqualTo(menu.right));
            }

            // Local device uses minimal orb without text label inside the canvas.
            expect(find.text('macos-arm64'), findsNothing);
            expect(find.byTooltip('本机 · macos-arm64'), findsOneWidget);
            expect(find.byTooltip('windows-剑 · 离线'), findsOneWidget);
            expect(
              find.byTooltip('一个名字特别长的远程设备-with-a-long-name · 在线 · 2 跳中继'),
              findsOneWidget,
            );
            expect(tester.takeException(), isNull);
            await tester.pumpWidget(const SizedBox.shrink());
          },
        );
      }
    }
  }

  testWidgets(
    'context counts keep refreshing while device discovery is pending',
    (tester) async {
      final bridge = _DeviceStatsBridge('local')
        ..topologyGate = Completer<void>();
      await tester.pumpWidget(_app(bridge));
      await tester.pumpAndSettle();
      expect(find.textContaining('1%'), findsOneWidget);
      await tester.tap(find.byType(TopBarDynamicCapsule));
      await tester.pumpAndSettle();
      expect(find.byTooltip('5826 / 1000000'), findsOneWidget);

      bridge.currentWindowSize = 129774;
      bridge.revisions.add(1);
      await tester.pumpAndSettle();
      expect(find.byTooltip('129774 / 1000000'), findsOneWidget);
      expect(find.textContaining('13%'), findsOneWidget);
      expect(bridge.topologyCalls, 1);

      bridge.topologyGate!.complete();
      await tester.pumpAndSettle();
      expect(find.byTooltip('本机 · macos-arm64'), findsOneWidget);
      await tester.pumpWidget(const SizedBox.shrink());
    },
  );

  testWidgets(
    'device discovery failure preserves and refreshes context counts',
    (tester) async {
      final bridge = _DeviceStatsBridge('local')
        ..topologyError = StateError('Device lookup failed');
      await tester.pumpWidget(_app(bridge));
      await tester.pumpAndSettle();
      await tester.tap(find.byType(TopBarDynamicCapsule));
      await tester.pumpAndSettle();
      expect(find.byTooltip('5826 / 1000000'), findsOneWidget);
      expect(find.text('无法加载设备信息'), findsOneWidget);

      bridge.currentWindowSize = 129774;
      bridge.revisions.add(1);
      await tester.pumpAndSettle();
      expect(find.byTooltip('129774 / 1000000'), findsOneWidget);
      expect(find.textContaining('13%'), findsOneWidget);
      await tester.pumpWidget(const SizedBox.shrink());
    },
  );

  testWidgets('context lookup failure leaves the device list available', (
    tester,
  ) async {
    final bridge = _DeviceStatsBridge('local')
      ..summaryError = StateError('Context lookup failed');
    await tester.pumpWidget(_app(bridge));
    await tester.pumpAndSettle();
    await tester.tap(find.byType(TopBarDynamicCapsule));
    await tester.pumpAndSettle();
    expect(find.text('无法加载上下文信息'), findsOneWidget);
    expect(find.byTooltip('本机 · macos-arm64'), findsOneWidget);

    bridge.summaryError = null;
    bridge.revisions.add(1);
    await tester.pumpAndSettle();
    expect(find.byTooltip('5826 / 1000000'), findsOneWidget);
    expect(find.text('无法加载上下文信息'), findsNothing);
    await tester.pumpWidget(const SizedBox.shrink());
  });

  testWidgets(
    'clicking an online device changes the confirmed execution route',
    (tester) async {
      final bridge = _DeviceStatsBridge('local')
        ..switchGate = Completer<void>();
      await tester.pumpWidget(_app(bridge));
      await tester.pumpAndSettle();
      await tester.tap(find.byType(TopBarDynamicCapsule));
      await tester.pumpAndSettle();

      await tester.tap(find.text('离线设备 (1)'));
      await tester.pumpAndSettle();
      await tester.tap(_deviceSemantics('windows-剑', '离线'));
      await tester.tap(_deviceSemantics('macos-arm64', '本机，当前执行设备，在线'));
      expect(bridge.switchCalls, isEmpty);

      await tester.tap(_deviceSemantics(_devices[2].deviceName, '在线 · 2 跳中继'));
      await tester.pump();
      expect(bridge.switchCalls, hasLength(1));
      final request = bridge.switchCalls.single;
      expect(request.target, 'core/server.runtimeRemoteLinkService');
      expect(request.args, {'chatId': 'chat', 'targetNodeId': 'relay'});
      expect(find.byType(M3LoadingIndicator), findsOneWidget);
      expect(_selectedRow(_devices[1].deviceName), findsOneWidget);
      expect(_selectedRow(_devices[2].deviceName), findsNothing);
      await tester.tap(
        _deviceSemantics(_devices[2].deviceName, '正在切换，在线 · 2 跳中继'),
      );
      expect(bridge.switchCalls, hasLength(1));
      bridge.switchGate!.complete();
      await tester.pumpAndSettle();
      expect(find.byType(M3LoadingIndicator), findsNothing);
      expect(_selectedRow(_devices[1].deviceName), findsNothing);
      expect(_selectedRow(_devices[2].deviceName), findsOneWidget);

      await tester.tap(_deviceSemantics('macos-arm64', '本机，在线'));
      await tester.pumpAndSettle();
      expect(bridge.switchCalls, hasLength(2));
      expect(bridge.switchCalls.last.args, {
        'chatId': 'chat',
        'targetNodeId': 'local',
      });
      expect(_selectedRow(_devices[1].deviceName), findsOneWidget);
      await tester.pumpWidget(const SizedBox.shrink());
    },
  );

  testWidgets(
    'an offline execution owner can be replaced by an online device',
    (tester) async {
      final bridge = _DeviceStatsBridge('offline');
      await tester.pumpWidget(_app(bridge));
      await tester.pumpAndSettle();
      await tester.tap(find.byType(TopBarDynamicCapsule));
      await tester.pumpAndSettle();
      expect(_selectedRow('windows-剑'), findsOneWidget);

      await tester.tap(_deviceSemantics('macos-arm64', '本机，在线'));
      await tester.pumpAndSettle();
      expect(bridge.switchCalls.single.args, {
        'chatId': 'chat',
        'targetNodeId': 'local',
      });
      expect(_selectedRow('macos-arm64'), findsOneWidget);
      expect(_selectedRow('windows-剑'), findsNothing);
      expect(find.textContaining('切换失败：'), findsNothing);
      await tester.pumpWidget(const SizedBox.shrink());
    },
  );

  testWidgets('device switching resumes when the running turn ends', (
    tester,
  ) async {
    final bridge = _DeviceStatsBridge('local');
    final state = ValueNotifier(InputProcessingState.idle());
    addTearDown(state.dispose);
    await tester.pumpWidget(_app(bridge, processingState: state));
    await tester.pumpAndSettle();
    await tester.tap(find.byType(TopBarDynamicCapsule));
    await tester.pumpAndSettle();

    state.value = InputProcessingState.executingTool(toolName: 'run_command');
    await tester.pump();
    await tester.pump();
    final hint = find.text('任务正在运行，结束后即可切换设备。');
    expect(hint, findsOneWidget);
    final target = _deviceSemantics(_devices[2].deviceName, '在线 · 2 跳中继');
    await tester.tap(target);
    expect(bridge.switchCalls, isEmpty);

    state.value = InputProcessingState.idle();
    await tester.pumpAndSettle();
    expect(hint, findsNothing);
    await tester.tap(target);
    await tester.pumpAndSettle();
    expect(bridge.switchCalls, hasLength(1));
    await tester.pumpWidget(const SizedBox.shrink());
  });

  testWidgets('a failed switch preserves selection and allows retry', (
    tester,
  ) async {
    final bridge = _DeviceStatsBridge('local')
      ..switchError = StateError('device unavailable');
    await tester.pumpWidget(_app(bridge));
    await tester.pumpAndSettle();
    await tester.tap(find.byType(TopBarDynamicCapsule));
    await tester.pumpAndSettle();
    await tester.tap(_deviceSemantics(_devices[2].deviceName, '在线 · 2 跳中继'));
    await tester.pumpAndSettle();
    expect(_selectedRow(_devices[1].deviceName), findsOneWidget);
    expect(find.text('切换失败：请稍后重试。'), findsOneWidget);
    expect(find.byType(M3LoadingIndicator), findsNothing);
    bridge.switchError = null;
    await tester.tap(_deviceSemantics(_devices[2].deviceName, '在线 · 2 跳中继'));
    await tester.pumpAndSettle();
    expect(_selectedRow(_devices[2].deviceName), findsOneWidget);
    expect(find.textContaining('切换失败：'), findsNothing);
    await tester.pumpWidget(const SizedBox.shrink());
  });

  testWidgets('file activity resumes after switching to a remote chat', (
    tester,
  ) async {
    final bridge = _DeviceStatsBridge('local');
    addTearDown(bridge.fileEvents.close);
    await tester.pumpWidget(_app(bridge));
    await tester.pumpAndSettle();
    await tester.tap(find.byType(TopBarDynamicCapsule));
    await tester.pumpAndSettle();
    expect(bridge.fileEvents.hasListener, isTrue);

    bridge.owner = 'relay';
    bridge.topologyGate = Completer<void>();
    await tester.pumpWidget(_app(bridge, chatId: 'remote-chat'));
    await tester.pumpAndSettle();
    expect(bridge.fileEvents.hasListener, isFalse);

    bridge.topologyGate!.complete();
    await tester.pumpAndSettle();
    expect(_selectedRow(_devices[2].deviceName), findsOneWidget);
    const path = 'workspaces/remote/notes.md';
    bridge.fileEvents.add(WorkspaceSyncActivity(path: path, applying: true));
    await tester.pumpAndSettle();
    expect(find.byTooltip(path), findsOneWidget);
    await tester.pumpWidget(const SizedBox.shrink());
    expect(bridge.fileEvents.hasListener, isFalse);
  });

  testWidgets('a completed switch cannot update a different chat', (
    tester,
  ) async {
    final bridge = _DeviceStatsBridge('local')..switchGate = Completer<void>();
    await tester.pumpWidget(_app(bridge));
    await tester.pumpAndSettle();
    await tester.tap(find.byType(TopBarDynamicCapsule));
    await tester.pumpAndSettle();
    await tester.tap(_deviceSemantics(_devices[2].deviceName, '在线 · 2 跳中继'));
    await tester.pump();
    await tester.pumpWidget(_app(bridge, chatId: 'other-chat'));
    await tester.pumpAndSettle();
    bridge.switchGate!.complete();
    await tester.pumpAndSettle();
    expect(_selectedRow(_devices[1].deviceName), findsOneWidget);
    expect(_selectedRow(_devices[2].deviceName), findsNothing);
    expect(find.byType(M3LoadingIndicator), findsNothing);
    await tester.pumpWidget(const SizedBox.shrink());
  });

  testWidgets(
    'segmented/telemetry toggle, compaction, and live processing states update capsule',
    (tester) async {
      final bridge = _DeviceStatsBridge('local')..currentWindowSize = 200000;
      final processingState = ValueNotifier<InputProcessingState>(
        InputProcessingState.idle(),
      );
      addTearDown(processingState.dispose);

      await tester.pumpWidget(_app(bridge, processingState: processingState));
      await tester.pumpAndSettle();
      expect(find.text('20% · 本机'), findsOneWidget);

      processingState.value = InputProcessingState.executingTool(
        toolName: 'run_command',
      );
      await tester.pump();
      expect(find.text('本机 · run_command'), findsOneWidget);

      processingState.value = InputProcessingState.summarizing(
        message: 'summary_key_files',
      );
      await tester.pump();
      expect(find.textContaining('文件'), findsOneWidget);

      processingState.value = InputProcessingState.idle();
      await tester.pumpAndSettle();

      await tester.tap(find.byType(TopBarDynamicCapsule));
      await tester.pumpAndSettle();

      // Switch between Scheme A segmented view and Scheme B telemetry view.
      await tester.tap(find.text('仪表'));
      await tester.pumpAndSettle();
      expect(find.text('可用余量'), findsOneWidget);

      await tester.tap(find.text('分段'));
      await tester.pumpAndSettle();

      // Trigger manual compaction.
      await tester.tap(find.text('压缩'));
      await tester.pumpAndSettle();
      expect(bridge.compactCalls, 1);
      expect(find.textContaining('压缩完毕'), findsOneWidget);
      await tester.pumpWidget(const SizedBox.shrink());
    },
  );

  testWidgets('context updates during compaction and never polls while idle', (
    tester,
  ) async {
    final bridge = _DeviceStatsBridge('local');
    final processingState = ValueNotifier<InputProcessingState>(
      InputProcessingState.summarizing(message: 'chat_compressing_history'),
    );
    addTearDown(processingState.dispose);

    await tester.pumpWidget(_app(bridge, processingState: processingState));
    await tester.pump();
    expect(bridge.summaryCalls, 1);
    await tester.pump(const Duration(seconds: 12));
    expect(bridge.summaryCalls, 1);
    bridge.revisions.add(1);
    await tester.pump();
    expect(bridge.summaryCalls, 2);
    processingState.value = InputProcessingState.idle();
    await tester.pump();
    expect(bridge.summaryCalls, 3);
    await tester.pumpWidget(const SizedBox.shrink());
  });

  testWidgets(
    'a summary read already in flight stays quiet during compaction',
    (tester) async {
      final gate = Completer<void>();
      final bridge = _DeviceStatsBridge('local')..summaryGate = gate;
      final processingState = ValueNotifier<InputProcessingState>(
        InputProcessingState.idle(),
      );
      addTearDown(processingState.dispose);

      await tester.pumpWidget(_app(bridge, processingState: processingState));
      await tester.pump();
      expect(bridge.summaryCalls, 1);
      processingState.value = InputProcessingState.summarizing(
        message: 'chat_compressing_history',
      );
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 1));
      await tester.tap(find.byType(TopBarDynamicCapsule));
      await tester.pump();
      await tester.pump(const Duration(seconds: 5));
      await tester.pump();

      expect(find.text('无法加载上下文信息'), findsNothing);
      gate.complete();
      await tester.pumpWidget(const SizedBox.shrink());
    },
  );

  testWidgets(
    'top bar capsule keeps its bounds across short and long statuses on phones',
    (tester) async {
      tester.view.physicalSize = const Size(320, 800);
      tester.view.devicePixelRatio = 1;
      addTearDown(tester.view.resetPhysicalSize);
      addTearDown(tester.view.resetDevicePixelRatio);
      final emptyBridge = _DeviceStatsBridge('')..maxContextTokens = 0;
      final processingState = ValueNotifier<InputProcessingState>(
        InputProcessingState.idle(),
      );
      addTearDown(processingState.dispose);
      final capsule = find.byType(TopBarDynamicCapsule);

      await tester.pumpWidget(
        _app(emptyBridge, processingState: processingState),
      );
      await tester.pumpAndSettle();
      final initialBounds = tester.getRect(capsule);
      expect(initialBounds.width, lessThan(120));

      final activeBridge = _DeviceStatsBridge('local')
        ..currentWindowSize = 200000;
      await tester.pumpWidget(
        _app(activeBridge, processingState: processingState),
      );
      await tester.pumpAndSettle();
      expect(tester.getRect(capsule), initialBounds);

      for (final status in <InputProcessingState>[
        InputProcessingState.receiving(message: ''),
        InputProcessingState.executingTool(
          toolName: 'very_long_remote_tool_name_for_overflow_cap_verification',
        ),
      ]) {
        processingState.value = status;
        await tester.pump();
        expect(tester.getRect(capsule), initialBounds);
        await tester.pump(const Duration(milliseconds: 300));
        expect(tester.getRect(capsule), initialBounds);
        expect(tester.takeException(), isNull);
      }
      processingState.value = InputProcessingState.idle();
      await tester.pumpAndSettle();
      expect(tester.getRect(capsule), initialBounds);
      await tester.pumpWidget(const SizedBox.shrink());
    },
  );

  testWidgets(
    'segmented and telemetry views render core context breakdown categories',
    (tester) async {
      final bridge = _DeviceStatsBridge('local')
        ..currentWindowSize = 6151
        ..breakdown = const ContextWindowBreakdown(
          systemPromptTokens: 1400,
          systemPromptPluginTokens: {'tools_helper': 120, 'coding_suite': 800},
          toolTokens: 3800,
          fileTokens: 53,
          toolResultTokens: 531,
          conversationTokens: 367,
        );
      await tester.pumpWidget(_app(bridge));
      await tester.pumpAndSettle();

      await tester.tap(find.byType(TopBarDynamicCapsule));
      await tester.pumpAndSettle();

      expect(find.text('系统提示词 1.4k'), findsOneWidget);
      expect(find.text('工具 3.8k'), findsOneWidget);
      expect(find.text('文件 53'), findsOneWidget);
      expect(find.text('工具结果 531'), findsOneWidget);
      expect(find.text('会话内容 367'), findsOneWidget);
      expect(find.text('coding_suite'), findsNothing);
      await tester.tap(find.text('系统提示词 1.4k'));
      await tester.pumpAndSettle();
      expect(find.text('800'), findsOneWidget);
      expect(find.text('120'), findsOneWidget);
      expect(find.text('基础提示词及其他'), findsOneWidget);
      expect(find.text('480'), findsOneWidget);
      expect(
        tester.getTopLeft(find.text('coding_suite')).dy,
        lessThan(tester.getTopLeft(find.text('tools_helper')).dy),
      );
      await tester.tap(find.text('系统提示词 1.4k'));
      await tester.pumpAndSettle();
      expect(find.text('coding_suite'), findsNothing);

      await tester.tap(find.text('仪表'));
      await tester.pumpAndSettle();
      expect(find.text('可用余量'), findsOneWidget);
      expect(find.text('系统提示词 1.4k'), findsOneWidget);
      expect(find.text('工具 3.8k'), findsOneWidget);
      expect(find.text('文件 53'), findsOneWidget);
      await tester.tap(find.text('系统提示词 1.4k'));
      await tester.pumpAndSettle();
      expect(find.text('coding_suite'), findsOneWidget);
      expect(find.text('480'), findsOneWidget);
      expect(tester.takeException(), isNull);
      await tester.pumpWidget(const SizedBox.shrink());
    },
  );

  testWidgets(
    'a failed read keeps the snapshot visible with an error and allows retry',
    (tester) async {
      final bridge = _DeviceStatsBridge('local');
      await tester.pumpWidget(_app(bridge));
      await tester.pumpAndSettle();
      await tester.tap(find.byType(TopBarDynamicCapsule));
      await tester.pumpAndSettle();
      expect(find.byTooltip('5826 / 1000000'), findsOneWidget);

      bridge.summaryError = StateError('Context lookup failed');
      bridge.revisions.add(1);
      await tester.pumpAndSettle();
      expect(find.byTooltip('5826 / 1000000'), findsOneWidget);
      expect(find.text('无法加载上下文信息'), findsOneWidget);
      expect(_refreshButton(tester).onPressed, isNotNull);

      bridge.summaryError = null;
      bridge.currentWindowSize = 129774;
      await tester.tap(find.byIcon(Icons.refresh_rounded));
      await tester.pumpAndSettle();
      expect(find.byTooltip('129774 / 1000000'), findsOneWidget);
      expect(find.text('无法加载上下文信息'), findsNothing);
      await tester.pumpWidget(const SizedBox.shrink());
    },
  );

  testWidgets('a hung summary times out and a later revision recovers', (
    tester,
  ) async {
    final gate = Completer<void>();
    final bridge = _DeviceStatsBridge('local')..summaryGate = gate;
    await tester.pumpWidget(_app(bridge));
    await tester.pumpAndSettle();
    await tester.tap(find.byType(TopBarDynamicCapsule));
    await tester.pumpAndSettle();
    expect(find.byTooltip('5826 / 1000000'), findsNothing);
    expect(_refreshButton(tester).onPressed, isNull);
    expect(bridge.summaryCalls, 1);

    await tester.pump(const Duration(seconds: 4));
    expect(bridge.summaryCalls, 1);

    await tester.pump(const Duration(seconds: 1));
    await tester.pumpAndSettle();
    expect(find.text('无法加载上下文信息'), findsOneWidget);
    expect(_refreshButton(tester).onPressed, isNotNull);

    bridge.summaryGate = null;
    bridge.currentWindowSize = 129774;
    bridge.revisions.add(1);
    await tester.pumpAndSettle();
    expect(find.byTooltip('129774 / 1000000'), findsOneWidget);
    expect(find.text('无法加载上下文信息'), findsNothing);
    bridge.currentWindowSize = 999;
    gate.complete();
    await tester.pumpAndSettle();
    expect(find.byTooltip('129774 / 1000000'), findsOneWidget);
    expect(bridge.summaryCalls, 2);
    await tester.pumpWidget(const SizedBox.shrink());
  });

  testWidgets('a pending summary cannot update another chat', (tester) async {
    final gate = Completer<void>();
    final bridge = _DeviceStatsBridge('local')..summaryGate = gate;
    await tester.pumpWidget(_app(bridge));
    await tester.pumpAndSettle();

    bridge.summaryGate = null;
    bridge.currentWindowSize = 129774;
    await tester.pumpWidget(_app(bridge, chatId: 'other-chat'));
    await tester.pumpAndSettle();
    await tester.tap(find.byType(TopBarDynamicCapsule));
    await tester.pumpAndSettle();
    expect(find.byTooltip('129774 / 1000000'), findsOneWidget);

    bridge.currentWindowSize = 999;
    gate.complete();
    await tester.pumpAndSettle();
    expect(find.byTooltip('129774 / 1000000'), findsOneWidget);
    expect(_refreshButton(tester).onPressed, isNotNull);
    await tester.pumpWidget(const SizedBox.shrink());
  });

  testWidgets(
    'cache readout keeps the topology in place on hover and refresh',
    (tester) async {
      final bridge = _DeviceStatsBridge('local')..cacheHitRate = 1;
      await tester.pumpWidget(_app(bridge));
      await tester.pumpAndSettle();
      await tester.tap(find.byType(TopBarDynamicCapsule));
      await tester.pumpAndSettle();

      final topology = find.text('节点与路由');
      final initialTop = tester.getTopLeft(topology).dy;
      final cache = find.text('缓存命中 100%');
      final mouse = await tester.createGesture(
        kind: ui.PointerDeviceKind.mouse,
      );
      await mouse.addPointer(location: const Offset(1, 1));
      await mouse.moveTo(tester.getCenter(find.text('压缩')));
      await tester.pump();
      expect(find.text('压缩后保留关键上下文'), findsOneWidget);
      expect(cache, findsOneWidget);
      expect(tester.getTopLeft(topology).dy, initialTop);

      final legend = find.text('窗口 5.8k');
      await mouse.moveTo(tester.getCenter(legend));
      await tester.pump();
      expect(legend, findsNWidgets(2));
      expect(cache, findsOneWidget);
      expect(tester.getTopLeft(topology).dy, initialTop);
      await mouse.removePointer();

      bridge.cacheHitRate = null;
      await tester.tap(find.byIcon(Icons.refresh_rounded));
      await tester.pumpAndSettle();
      expect(find.text('缓存命中 —'), findsOneWidget);
      expect(tester.getTopLeft(topology).dy, initialTop);

      await tester.tap(find.text('仪表'));
      await tester.pumpAndSettle();
      final gaugeTop = tester.getTopLeft(topology).dy;
      expect(find.text('—'), findsOneWidget);
      bridge.cacheHitRate = 0;
      await tester.tap(find.byIcon(Icons.refresh_rounded));
      await tester.pumpAndSettle();
      expect(find.text('0%'), findsOneWidget);
      expect(tester.getTopLeft(topology).dy, gaugeTop);
      await tester.pumpWidget(const SizedBox.shrink());
    },
  );

  testWidgets(
    'displays compressed context threshold as limit with full max as supplement',
    (tester) async {
      final bridge = _DeviceStatsBridge('local')
        ..currentWindowSize = 97_700
        ..maxContextTokens = 1_000_000
        ..summaryThresholdRatio = 0.85
        ..cachedInputTokenCount = 1_706_040
        ..cacheHitRate = 0.8124;
      await tester.pumpWidget(_app(bridge));
      await tester.pumpAndSettle();

      expect(find.textContaining('11%'), findsOneWidget);
      expect(
        find.byTooltip('上下文占用 11%（压缩阈值 850k / 最大 1M） · 缓存命中 81.2% · 本机'),
        findsOneWidget,
      );

      await tester.tap(find.byType(TopBarDynamicCapsule));
      await tester.pumpAndSettle();

      expect(
        find.byTooltip('97700 / 850000（压缩阈值 · 最大 1000000）'),
        findsOneWidget,
      );
      expect(find.textContaining('97.7k / 850k (最大 1M)'), findsOneWidget);
      expect(find.text('缓存命中 81.2%'), findsOneWidget);
      expect(find.text('剩余 752k'), findsOneWidget);

      await tester.tap(find.text('仪表'));
      await tester.pumpAndSettle();

      expect(find.text('97.7k / 850k (最大 1M)'), findsOneWidget);
      expect(find.text('752k'), findsOneWidget);
      expect(find.text('81.2% (1.7M)'), findsOneWidget);
      expect(find.text('11%'), findsOneWidget);
      await tester.pumpWidget(const SizedBox.shrink());
    },
  );
}

Finder _deviceSemantics(String name, String status) =>
    find.bySemanticsLabel('$name，$status');

/// Reads the refresh action exposed by the context panel.
IconButton _refreshButton(WidgetTester tester) => tester.widget<IconButton>(
  find.ancestor(
    of: find.byIcon(Icons.refresh_rounded),
    matching: find.byType(IconButton),
  ),
);

Finder _selectedRow(String name) => find.byWidgetPredicate(
  (widget) =>
      widget is Semantics &&
      widget.properties.selected == true &&
      widget.properties.label?.startsWith('$name，') == true,
);

Widget _app(
  _DeviceStatsBridge bridge, {
  TextDirection direction = TextDirection.ltr,
  double textScale = 1,
  String? chatId = 'chat',
  ValueNotifier<InputProcessingState>? processingState,
}) => MaterialApp(
  theme: ThemeData.dark(useMaterial3: true),
  locale: const Locale('zh'),
  localizationsDelegates: AppLocalizations.localizationsDelegates,
  supportedLocales: AppLocalizations.supportedLocales,
  builder: (context, child) => MediaQuery(
    data: MediaQuery.of(
      context,
    ).copyWith(textScaler: TextScaler.linear(textScale)),
    child: Directionality(textDirection: direction, child: child!),
  ),
  home: Scaffold(
    body: Align(
      alignment: Alignment.topRight,
      child: ChatContextStatsTopBarButton(
        viewModel: ChatViewModel(bridge: bridge),
        currentChatId: chatId,
        processingStateListenable: processingState,
      ),
    ),
  ),
);

final _devices = <RuntimeDeviceSpaceDevice>[
  _device('offline', 'windows-剑', online: false),
  _device('local', 'macos-arm64'),
  _device('relay', '一个名字特别长的远程设备-with-a-long-name', relayHops: 2),
];

RuntimeDeviceSpaceDevice _device(
  String id,
  String name, {
  bool online = true,
  int? relayHops,
}) => RuntimeDeviceSpaceDevice(
  deviceId: id,
  userName: '',
  deviceName: name,
  platform: 'desktop',
  model: '',
  coreVersion: 'test-core',
  protocolVersion: 1,
  online: online,
  relayHops: relayHops,
  relayPath: const [],
  currentIdentity: null,
);

class _DeviceStatsBridge extends OperitRuntimeBridge {
  _DeviceStatsBridge(this.owner);

  String owner;
  final switchCalls = <CoreCallRequest>[];
  Completer<void>? switchGate;
  Object? switchError;
  Completer<void>? topologyGate;
  Object? topologyError;
  Completer<void>? summaryGate;
  Object? summaryError;
  final revisions = StreamController<int>.broadcast();
  int summaryCalls = 0;
  int topologyCalls = 0;
  int compactCalls = 0;
  int currentWindowSize = 5826;
  int maxContextTokens = 1_000_000;
  int? cachedInputTokenCount;
  double? cacheHitRate;
  double? summaryThresholdRatio;
  ContextWindowBreakdown? breakdown;
  List<RuntimeDeviceSpaceDevice> devices = _devices;
  final syncEvents = StreamController<List<SpaceSyncProgress>>.broadcast();
  final fileEvents = StreamController<WorkspaceSyncActivity?>.broadcast();
  List<SpaceSyncObservation> observations = const [];
  int observationCalls = 0;

  /// Returns the same topology through the polling and snapshot paths.
  RuntimeDeviceSpaceTopology get topology => RuntimeDeviceSpaceTopology(
    currentDeviceId: 'local',
    devices: devices,
    connections: const [],
  );

  BindingRouteStatus get status => BindingRouteStatus(
    ownerNodeId: owner,
    ownerPlatform: 'desktop',
    ownerIsLocal: owner == 'local',
    ownerReachable: owner != 'offline',
    activeNodeId: owner,
    activeIsLocal: owner == 'local',
    generation: 1,
  );

  @override
  Future<Uint8List> callBytes(CoreCallRequest request) async {
    if (request.methodName == 'observeSpaceSyncProgress') {
      observationCalls++;
      return encodeCoreLink({
        'Ok': observations.map((item) => item.toJson()).toList(),
      });
    }
    if (request.methodName == 'changeChatExecutionDevice') {
      switchCalls.add(request);
      await switchGate?.future;
      if (switchError case final error?) throw error;
      owner = (request.args as Map)['targetNodeId'] as String;
      return encodeCoreLink({'Ok': status.toJson()});
    }
    if (request.methodName == 'compactChat') {
      compactCalls++;
      currentWindowSize = math.max(1000, currentWindowSize ~/ 4);
      return encodeCoreLink({'Ok': true});
    }
    if (request.methodName == 'deviceSpaceTopology') {
      topologyCalls++;
      await topologyGate?.future;
      if (topologyError case final error?) throw error;
    }
    if (request.methodName == 'chatInputMenuSummary') {
      summaryCalls++;
      await summaryGate?.future;
      if (summaryError case final error?) throw error;
    }
    final value = switch (request.methodName) {
      'chatInputMenuSummary' => ChatInputMenuSummary(
        currentWindowSize: currentWindowSize,
        inputTokenCount: 8972,
        outputTokenCount: 96,
        cachedInputTokenCount: cachedInputTokenCount,
        cacheHitRate: cacheHitRate,
        maxContextTokens: maxContextTokens,
        breakdown: breakdown,
        summaryThresholdRatio: summaryThresholdRatio,
      ).toJson(),
      'deviceSpaceTopology' => topology.toJson(),
      _ => throw StateError('Unexpected method: ${request.methodName}'),
    };
    return encodeCoreLink({'Ok': value});
  }

  @override
  Stream<CoreEvent> watchStream(CoreWatchRequest request) =>
      switch (request.propertyName) {
        'chatContextRevisionFlow' => _revisions(request),
        'workspaceSyncActivityFlow' => _fileActivity(request),
        'spaceSyncProgressFlow' => syncEvents.stream.map(
          (items) =>
              _event(request, items.map((item) => item.toJson()).toList()),
        ),
        'deviceSpaceSnapshotFlow' => _spaceSnapshots(request),
        _ => Stream.value(_event(request, status.toJson())),
      };

  /// Matches the single-subscription stream returned by each Core watch.
  Stream<CoreEvent> _fileActivity(CoreWatchRequest request) async* {
    yield* fileEvents.stream.map((item) => _event(request, item?.toJson()));
  }

  /// Replays the current revision and forwards live changes.
  Stream<CoreEvent> _revisions(CoreWatchRequest request) async* {
    yield _event(request, 0);
    yield* revisions.stream.map((value) => _event(request, value));
  }

  /// Keeps the current Space subscribed until the widget releases the watch.
  Stream<CoreEvent> _spaceSnapshots(CoreWatchRequest request) async* {
    yield _event(
      request,
      RuntimeDeviceSpaceSnapshot(
        space: CoreSpace(
          spaceId: 'space',
          spaceName: 'Device Space',
          spaceRevision: 1,
          members: devices.map((device) => device.deviceId).toList(),
        ),
        topology: topology,
      ).toJson(),
    );
    yield* syncEvents.stream
        .where((_) => false)
        .map((_) => throw StateError('No snapshot update'));
  }

  /// Encodes a real Core watch event for the generated client.
  CoreEvent _event(CoreWatchRequest request, Object? value) => CoreEvent.raw(
    requestId: request.requestId,
    target: request.target,
    propertyName: request.propertyName,
    kind: 'Snapshot',
    decodeValue: decodeCoreLink<Object?>,
    valueBytes: encodeCoreLink(value),
  );

  @override
  Future<CorePushSink> push(CorePushRequest request) =>
      throw UnimplementedError();

  @override
  Future<CoreEvent> watchSnapshot(CoreWatchRequest request) =>
      throw UnimplementedError();
}

/// Creates a deterministic participant and two additional Space members.
_DeviceStatsBridge _syncBridge() => _DeviceStatsBridge('studio')
  ..devices = [
    _device('local', 'Windows 笔记本'),
    _device('studio', 'Studio PC'),
    _device('relay', 'Mac mini', relayHops: 1),
    _device('offline', '备用手机', online: false),
  ]
  ..currentWindowSize = 384000
  ..cachedInputTokenCount = 36000
  ..cacheHitRate = 0.82;

/// Exercises record and file stages through the Core progress decoder.
SpaceSyncProgress _syncProgress(
  String peer, {
  String? error,
  bool retry = false,
}) => SpaceSyncProgress(
  completedChecks: const [SpaceSyncStage.receipts, SpaceSyncStage.inventory],
  verifiedFileBytes: 0,
  verifiedFileCount: 0,
  batchFileCount: error == null ? 0 : 1,
  batchReusedBytes: 0,
  bytesPerSecond: 0,
  spaceId: 'space',
  peerNodeId: peer,
  startedAt: 100,
  updatedAt: 200,
  status: error == null ? SpaceSyncStatus.syncing : SpaceSyncStatus.waiting,
  stage: error == null ? SpaceSyncStage.records : SpaceSyncStage.files,
  exchangedRecords: 200,
  completedRecords: error == null ? 128 : 200,
  totalRecords: 200,
  pendingRecords: error == null ? 2 : 0,
  transferredBytes: 18 * 1024 * 1024,
  fileBytes: error == null ? 0 : 18 * 1024 * 1024,
  fileSize: error == null ? 0 : 40 * 1024 * 1024,
  retryAt: retry ? DateTime(2026, 12, 2, 21, 24).millisecondsSinceEpoch : null,
  error: error,
  errorDetails: null,
);

/// Use the application theme, typography and zoom for the menu preview.
Widget _syncScreenshotApp(
  WidgetTester tester,
  _DeviceStatsBridge bridge,
  GlobalKey boundary,
) {
  final dispatcher = tester.binding.platformDispatcher;
  dispatcher.localesTestValue = const [Locale('zh')];
  addTearDown(dispatcher.clearLocalesTestValue);
  return RepaintBoundary(
    key: boundary,
    child: OperitTheme(
      initialThemePreferenceSnapshot:
          UserPreferencesManager.defaultThemePreferenceSnapshot,
      initialThemeIsReady: false,
      unconfiguredChildEnabled: true,
      hostInteractionHostsEnabled: false,
      child: Scaffold(
        appBar: AppBar(
          leading: const Icon(Icons.menu_rounded),
          title: const Text('新对话'),
          actions: [
            ChatContextStatsTopBarButton(
              viewModel: ChatViewModel(bridge: bridge),
              currentChatId: 'chat',
            ),
            const SizedBox(width: 8),
            const Padding(
              padding: EdgeInsets.symmetric(horizontal: 14),
              child: Icon(Icons.space_dashboard_outlined),
            ),
          ],
        ),
      ),
    ),
  );
}

/// Load bundled faces into the Flutter test engine.
Future<void> _loadScreenshotFont(String family, List<String> paths) async {
  final loader = FontLoader(family);
  for (final path in paths) {
    loader.addFont(File(path).readAsBytes().then(ByteData.sublistView));
  }
  await loader.load();
}

/// Captures an image directly from the Flutter render surface.
Future<void> _captureSyncScreen(
  WidgetTester tester,
  GlobalKey key,
  String folder,
  String filename,
) async {
  if (folder.isEmpty) return;
  await tester.runAsync(() async {
    final surface =
        key.currentContext!.findRenderObject()! as RenderRepaintBoundary;
    final image = await surface.toImage(pixelRatio: 2);
    try {
      final bytes = (await image.toByteData(format: ui.ImageByteFormat.png))!;
      await File('$folder/$filename').writeAsBytes(bytes.buffer.asUint8List());
    } finally {
      image.dispose();
    }
  });
}
