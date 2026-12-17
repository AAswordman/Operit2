import 'dart:async';
import 'dart:typed_data';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:operit2/core/bridge/OperitRuntimeBridge.dart';
import 'package:operit2/core/link/CoreLinkCodec.dart';
import 'package:operit2/core/link/CoreLinkProtocol.dart';
import 'package:operit2/core/proxy/generated/CoreProxyClients.g.dart';
import 'package:operit2/core/proxy/generated/CoreProxyModels.g.dart';
import 'package:operit2/ui/features/chat/components/workspace/device/WorkspaceDeviceSurfacePicker.dart';
import 'package:operit2/l10n/generated/app_localizations.dart';
import 'package:operit2/data/preferences/UserPreferencesManager.dart';
import 'package:operit2/data/preferences/AppLanguage.dart';

/// Checks responsive layout and owner-scoped selection through both picker routes.
void main() {
  setUp(() => UserPreferencesManager.appLanguage.value = AppLanguage.chinese);
  tearDown(() => UserPreferencesManager.appLanguage.value = AppLanguage.system);
  testWidgets('window discovery starts only when its device is expanded', (
    tester,
  ) async {
    await tester.binding.setSurfaceSize(const Size(340, 490));
    addTearDown(() => tester.binding.setSurfaceSize(null));
    final bridge = _SurfaceBridge();
    WorkspaceDeviceSurfaceSelection? selection;
    await _open(tester, (context) async {
      selection = await showWorkspaceDeviceSurfacePicker(
        context,
        clients: GeneratedCoreProxyClients(bridge),
      );
    });

    expect(_panelSize(tester).width, lessThan(340));
    expect(find.text('主屏幕'), findsNWidgets(2));
    expect(bridge.queries, isEmpty);
    final desktop = _tileFor('主屏幕').last;
    final remoteWindows = _tileFor('选择窗口').last;
    final target = tester.getRect(remoteWindows);
    final desktopBounds = tester.getRect(desktop);
    expect(desktopBounds.left, target.left);
    expect(desktopBounds.right, target.right);
    expect(desktopBounds.height, target.height);
    for (final (desktopIcon, windowIcon) in [
      (Icons.desktop_windows_outlined, Icons.layers_outlined),
      (Icons.arrow_outward_rounded, Icons.expand_more),
    ]) {
      final desktopGlyph = tester.getRect(
        find.descendant(of: desktop, matching: find.byIcon(desktopIcon)),
      );
      final windowGlyph = tester.getRect(
        find.descendant(of: remoteWindows, matching: find.byIcon(windowIcon)),
      );
      expect(desktopGlyph.center.dx, windowGlyph.center.dx);
      expect(desktopGlyph.size, windowGlyph.size);
    }
    expect(target.height, greaterThanOrEqualTo(kMinInteractiveDimension));
    await tester.tapAt(target.centerRight - const Offset(4, 0));
    await tester.pumpAndSettle();
    expect(bridge.queries.keys, orderedEquals(['remote']));
    expect(find.text('正在读取窗口…'), findsOneWidget);

    bridge.respond('remote', windows: 12);
    await tester.pumpAndSettle();
    expect(find.text('remote window 0'), findsOneWidget);
    expect(_panelSize(tester).height, lessThan(490));
    expect(find.byTooltip('关闭').hitTestable(), findsOneWidget);
    expect(tester.takeException(), isNull);

    await tester.ensureVisible(_tileFor('remote window 0'));
    await tester.tap(_tileFor('remote window 0'));
    await tester.pumpAndSettle();
    expect(selection?.owner.nodeId, 'remote');
    expect(selection?.surface.windowId, 'window-0');
  });

  testWidgets('the primary screen row stays clickable while windows load', (
    tester,
  ) async {
    final bridge = _SurfaceBridge();
    WorkspaceDeviceSurfaceSelection? selection;
    await _open(tester, (context) async {
      selection = await showWorkspaceDeviceSurfacePicker(
        context,
        clients: GeneratedCoreProxyClients(bridge),
      );
    });
    await tester.tap(find.text('选择窗口').first);
    await tester.pumpAndSettle();
    expect(find.text('正在读取窗口…'), findsOneWidget);

    final desktop = tester.getRect(_tileFor('主屏幕').first);
    expect(desktop.height, greaterThanOrEqualTo(kMinInteractiveDimension));
    final closeButton = tester.getSize(find.byTooltip('关闭'));
    expect(
      closeButton.shortestSide,
      greaterThanOrEqualTo(kMinInteractiveDimension),
    );
    await tester.tapAt(desktop.centerRight - const Offset(4, 0));
    await tester.pumpAndSettle();
    expect(selection?.owner.nodeId, 'local');
    expect(selection?.surface.windowId, isNull);
    bridge.respond('local');
  });

  testWidgets('window lock only lists native windows on its current owner', (
    tester,
  ) async {
    final bridge = _SurfaceBridge();
    RuntimeDeviceSurface? selection;
    await _open(tester, (context) async {
      selection = await showWorkspaceDeviceWindowPicker(
        context,
        nodeId: 'remote',
        windowId: 'window-1',
        clients: GeneratedCoreProxyClients(bridge),
      );
    });
    expect(bridge.queries.keys, ['remote']);
    bridge.respond('remote', windows: 2);
    await tester.pumpAndSettle();
    expect(find.text('主屏幕'), findsNothing);
    final current = tester.widget<ListTile>(
      find.ancestor(
        of: find.text('remote window 1'),
        matching: find.byType(ListTile),
      ),
    );
    expect(current.selected, isTrue);

    await tester.tap(find.text('remote window 0'));
    await tester.pumpAndSettle();
    expect(selection?.windowId, 'window-0');
  });
}

/// Finds the full hit area for an action identified by its label.
Finder _tileFor(String label) =>
    find.ancestor(of: find.text(label), matching: find.byType(ListTile));

/// Measures the visible dialog content, excluding the surrounding modal area.
Size _panelSize(WidgetTester tester) => tester.getSize(
  find.byWidget(tester.widget<Dialog>(find.byType(Dialog)).child!),
);

/// Opens the production dialog from a normal widget context.
Future<void> _open(
  WidgetTester tester,
  Future<void> Function(BuildContext) onOpen,
) async {
  await tester.pumpWidget(
    MaterialApp(
      locale: const Locale('zh'),
      localizationsDelegates: AppLocalizations.localizationsDelegates,
      supportedLocales: AppLocalizations.supportedLocales,
      home: Scaffold(
        body: Builder(
          builder: (context) => TextButton(
            onPressed: () => onOpen(context),
            child: const Text('Open'),
          ),
        ),
      ),
    ),
  );
  await tester.tap(find.text('Open'));
  await tester.pumpAndSettle();
}

class _SurfaceBridge extends Fake implements OperitRuntimeBridge {
  final queries = <String, Completer<Uint8List>>{};

  /// Defers each owner's discovery so a slow route can be tested independently.
  @override
  Future<Uint8List> callBytes(CoreCallRequest request) async {
    switch (request.methodName) {
      case 'deviceSpaceTopology':
        return encodeCoreLink({'Ok': {
            'currentDeviceId': 'local',
            'connections': <Object?>[],
            'devices': [
              for (final id in ['remote', 'local', 'offline'])
                {
                  'deviceId': id,
                  'deviceName': id,
                  'platform': 'windows',
                  'online': id != 'offline',
                  'userName': '',
                  'model': '',
                  'coreVersion': null,
                  'currentIdentity': null,
                },
            ],
          }});
      case 'listDeviceSurfaces':
        final node = (request.args as Map)['targetNodeId'] as String;
        return (queries[node] = Completer<Uint8List>()).future;
      default:
        throw StateError('Unexpected request: ${request.methodName}');
    }
  }

  /// Returns the desktop and an optionally long list of native windows.
  void respond(String node, {int windows = 0}) => queries[node]!.complete(
    encodeCoreLink({'Ok': [
        {
          'windowId': null,
          'title': 'Desktop',
          'packageName': '',
          'active': false,
        },
        for (var i = 0; i < windows; i++)
          {
            'windowId': 'window-$i',
            'title': '$node window $i',
            'packageName': '',
            'active': i == 0,
          },
      ]}),
  );
}
