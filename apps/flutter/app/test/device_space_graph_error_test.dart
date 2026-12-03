import 'dart:io';
import 'dart:ui' as ui;

import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:operit_ui/operit_ui.dart';
import 'package:operit2/core/proxy/generated/CoreProxyModels.g.dart' as core;
import 'package:operit2/l10n/generated/app_localizations.dart';
import 'package:operit2/ui/features/settings/runtime/DeviceSpaceGraph.dart';

void main() {
  final output = Platform.environment['PEER_ERROR_SCREENSHOTS'];
  setUpAll(() async {
    if (output == null) return;
    for (final (family, path) in [
      ('PreviewSans', '/System/Library/Fonts/Supplemental/Arial.ttf'),
      ('PreviewCJK', '/System/Library/Fonts/STHeiti Light.ttc'),
      (
        'MaterialIcons',
        '${Platform.environment['FLUTTER_ROOT']!}/bin/cache/artifacts/material_fonts/MaterialIcons-Regular.otf',
      ),
    ]) {
      final loader = FontLoader(family);
      loader.addFont(
        Future.value(ByteData.sublistView(await File(path).readAsBytes())),
      );
      await loader.load();
    }
  });

  for (final (name, width, reverse, missing, reason, expected) in [
    (
      'mobile',
      390.0,
      false,
      false,
      'PEER_PROTOCOL_MISMATCH',
      '本机电脑：v37 · 办公手机：v36',
    ),
    (
      'desktop',
      900.0,
      true,
      false,
      'PEER_PROTOCOL_MISMATCH',
      '本机电脑：v37 · 办公手机：v36',
    ),
    (
      'missing-version',
      390.0,
      true,
      true,
      'PEER_PROTOCOL_UPGRADE_REQUIRED',
      '本机电脑：v37 · 办公手机：未提供',
    ),
    ('revoked', 390.0, false, false, 'PEER_REVOKED', '此设备的连接授权已被撤销'),
  ]) {
    testWidgets('$name shows negotiated diagnostics over stale profiles', (
      tester,
    ) async {
      tester.view.physicalSize = Size(width, 844);
      tester.view.devicePixelRatio = 1;
      addTearDown(tester.view.resetPhysicalSize);
      addTearDown(tester.view.resetDevicePixelRatio);
      final topology = core.RuntimeDeviceSpaceTopology.fromJson({
        'currentDeviceId': 'self',
        'devices': [
          for (final (id, deviceName, platform) in [
            ('self', '本机电脑', 'macos'),
            ('phone', '办公手机', 'android'),
          ])
            {
              'deviceId': id,
              'userName': '',
              'deviceName': deviceName,
              'platform': platform,
              'model': '',
              'online': false,
              'protocolVersion': 35,
            },
        ],
        'connections': [
          {
            'firstDeviceId': reverse ? 'phone' : 'self',
            'secondDeviceId': reverse ? 'self' : 'phone',
            'status': reason == 'PEER_REVOKED' ? 'Offline' : 'VersionMismatch',
            'reason': reason,
            'paired': true,
            'automatic': false,
            'reasonDetails': {
              'localProtocol': 37,
              'remoteProtocol': missing ? null : 36,
            },
          },
        ],
      });
      final boundaryKey = GlobalKey();
      final scheme = ColorScheme.fromSeed(seedColor: const Color(0xFF3B82F6));
      await tester.pumpWidget(
        RepaintBoundary(
          key: boundaryKey,
          child: MaterialApp(
            debugShowCheckedModeBanner: false,
            locale: const Locale('zh'),
            localizationsDelegates: AppLocalizations.localizationsDelegates,
            supportedLocales: AppLocalizations.supportedLocales,
            theme: buildOperitThemeData(
              scheme,
              ThemePreferenceDefaults.snapshot,
              fontFamily: output == null ? 'Ahem' : 'PreviewSans',
              fontFamilyFallback: output == null
                  ? const []
                  : const ['PreviewCJK'],
            ),
            builder: (context, child) => MediaQuery(
              data: MediaQuery.of(context).copyWith(disableAnimations: true),
              child: child!,
            ),
            home: Scaffold(
              backgroundColor: scheme.surface,
              appBar: AppBar(title: const Text('设备与连接')),
              body: SingleChildScrollView(
                padding: const EdgeInsets.all(16),
                child: DeviceSpaceGraph(
                  topology: topology,
                  onDisconnectDevice: (_) async => topology,
                  busy: false,
                ),
              ),
            ),
          ),
        ),
      );
      await tester.pump();
      await tester.tap(
        find.byWidgetPredicate(
          (widget) =>
              widget is Semantics &&
              (widget.properties.label?.startsWith('办公手机,') ?? false),
        ),
      );
      await tester.pumpAndSettle();
      expect(find.textContaining(expected), findsOneWidget);
      if (reason != 'PEER_REVOKED') {
        expect(find.textContaining('协议 v35'), findsNothing);
      }
      expect(tester.takeException(), isNull);
      if (output != null) {
        await tester.runAsync(() async {
          final boundary =
              boundaryKey.currentContext!.findRenderObject()!
                  as RenderRepaintBoundary;
          final image = await boundary.toImage(pixelRatio: 2);
          final bytes = await image.toByteData(format: ui.ImageByteFormat.png);
          await Directory(output).create(recursive: true);
          await File(
            '$output/$name.png',
          ).writeAsBytes(bytes!.buffer.asUint8List());
          image.dispose();
        });
      }
    });
  }
}
