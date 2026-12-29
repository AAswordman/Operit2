import 'dart:async';
import 'dart:typed_data';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:operit2/core/bridge/OperitRuntimeBridge.dart';
import 'package:operit2/core/link/CoreLinkCodec.dart';
import 'package:operit2/core/link/CoreLinkProtocol.dart';
import 'package:operit2/core/logging/ClientLogger.dart';
import 'package:operit2/core/proxy/generated/CoreProxyClients.g.dart';
import 'package:operit2/core/proxy/generated/CoreProxyModels.g.dart';
import 'package:operit2/l10n/AppLocalization.dart';
import 'package:operit2/ui/features/chat/components/workspace/device/WorkspaceDeviceSurfacePicker.dart';
import 'package:operit2/ui/features/moss/MossBrowser.dart';
import 'package:operit2/ui/features/moss/MossSidebar.dart';
import 'package:operit2/l10n/generated/app_localizations.dart';
import 'package:operit2/data/preferences/UserPreferencesManager.dart';
import 'package:operit2/data/preferences/AppLanguage.dart';

/// Checks responsive layout and owner-scoped selection through both picker routes.
void main() {
  setUpAll(ClientLogger.initialize);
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

  testWidgets('browser selection preserves the selected Chrome window owner', (
    tester,
  ) async {
    final bridge = _SurfaceBridge();
    WorkspaceDeviceSurfaceSelection? selection;
    await _open(tester, (context) async {
      selection = await showWorkspaceDeviceSurfacePicker(
        context,
        clients: GeneratedCoreProxyClients(bridge),
        browserWindowsOnly: true,
      );
    });
    expect(bridge.queries.keys.toSet(), {'local', 'remote'});
    bridge.respond('local', windows: 1);
    bridge.respond('remote', windows: 2, chromeIndex: 0);
    await tester.pumpAndSettle();
    expect(find.text('主屏幕'), findsNothing);
    expect(find.text('local window 0'), findsNothing);
    expect(find.text('remote window 1'), findsNothing);
    await tester.tap(find.text('remote window 0'));
    await tester.pumpAndSettle();
    expect(selection?.owner.nodeId, 'remote');
    expect(selection?.surface.windowId, 'window-0');
  });

  testWidgets('MOSS discovers and opens browser windows in a narrow sidebar', (
    tester,
  ) async {
    final bridge = _SurfaceBridge();
    final browser = MossBrowserController();
    addTearDown(browser.dispose);
    await tester.pumpWidget(
      MaterialApp(
        theme: ThemeData(materialTapTargetSize: MaterialTapTargetSize.shrinkWrap),
        locale: const Locale('zh'),
        localizationsDelegates: AppLocalizations.localizationsDelegates,
        supportedLocales: AppLocalizations.supportedLocales,
        home: Scaffold(
          body: Row(
            children: [
              SizedBox(
                width: 200,
                child: MossSidebarContent(
                  clients: GeneratedCoreProxyClients(bridge),
                  browserController: browser,
                  onOpenMainConversation: () {},
                ),
              ),
              const Text('Main chat'),
            ],
          ),
        ),
      ),
    );
    await tester.pumpAndSettle();
    final header = find.byKey(const ValueKey('moss-sidebar-browser'));
    expect(bridge.queries, isEmpty);
    await tester.tap(header);
    await tester.pumpAndSettle();
    expect(find.byType(Dialog), findsNothing);
    expect(find.text('Main chat').hitTestable(), findsOneWidget);
    expect(bridge.queries.keys, orderedEquals(['local', 'remote']));
    bridge.respond('local', windows: 2, chromeIndex: 0);
    await tester.pumpAndSettle();
    expect(find.text('local window 0').hitTestable(), findsOneWidget);
    expect(find.text('local window 1'), findsNothing);
    expect(find.text('正在读取窗口…'), findsOneWidget);
    expect(bridge.captures, isEmpty);

    final refresh = find.byKey(const ValueKey('moss-sidebar-browser-refresh'));
    final stale = bridge.queries['remote']!;
    await tester.tap(refresh);
    await tester.pumpAndSettle();
    stale.complete(encodeCoreLink({'Ok': []}));
    bridge.respond(
      'local',
      windows: 1,
      chromeIndex: 0,
      title: 'Codex雷达站 - Google Chrome',
    );
    bridge.respond('remote');
    await tester.pumpAndSettle();
    final title = find.text('Codex雷达站');
    expect(tester.widget<Text>(title).maxLines, 1);
    expect(find.text('本机'), findsNothing);
    expect(find.text('remote'), findsNothing);
    expect(find.text('暂无打开的窗口'), findsNothing);
    final row = find.byKey(
      const ValueKey<(String, String?)>(('local', 'window-0')),
    );
    final icon = find.byKey(const ValueKey('moss-browser-chrome-icon'));
    expect(tester.getSize(icon), const Size.square(16));
    expect(tester.getRect(icon).right, lessThan(tester.getRect(title).left));
    expect(tester.getSize(row).height, 32);
    expect(bridge.captures, isEmpty);

    await tester.tap(refresh);
    await tester.pumpAndSettle();
    bridge.respond('local');
    bridge.respond('remote');
    await tester.pumpAndSettle();
    expect(find.text('暂无打开的窗口'), findsOneWidget);

    await tester.tap(refresh);
    await tester.pumpAndSettle();
    bridge.respond('local', windows: 1, chromeIndex: 0);
    bridge.respond('remote', windows: 1, chromeIndex: 0);
    await tester.pumpAndSettle();
    expect(find.text('本机'), findsOneWidget);
    expect(find.text('remote'), findsOneWidget);
    expect(find.text('remote window 0'), findsOneWidget);
    await tester.tap(find.text('remote window 0'));
    await tester.pumpAndSettle();
    expect(bridge.captures, [('remote', 'window-0')]);
    await tester.tap(find.byType(BackButton));
    await tester.pumpAndSettle();
    expect(find.byIcon(Icons.check_rounded), findsOneWidget);
    await tester.tap(header);
    await tester.pumpAndSettle();
    expect(find.text('local window 0'), findsNothing);
    expect(find.text('remote window 0'), findsOneWidget);
    expect(tester.takeException(), isNull);
  });

  testWidgets('Moss reselects a closed window on its original device', (
    tester,
  ) async {
    final bridge = _SurfaceBridge();
    final browser = MossBrowserController();
    addTearDown(browser.dispose);
    await _open(tester, (context) {
      return browser.choose(context, clients: GeneratedCoreProxyClients(bridge));
    });
    bridge.respond('local', windows: 1, chromeIndex: 0);
    bridge.respond('remote', windows: 1, chromeIndex: 0);
    await tester.pumpAndSettle();
    await tester.tap(find.text('remote window 0'));
    await tester.pumpAndSettle();
    expect(bridge.captures, [('remote', 'window-0')]);
    expect(find.text('Window closed'), findsOneWidget);
    expect(find.byTooltip('截图'), findsOneWidget);
    expect(find.byTooltip('画面模式'), findsNothing);

    bridge.queries.clear();
    await tester.tap(find.text('重新选择窗口'));
    await tester.pumpAndSettle();
    expect(bridge.queries.keys, ['remote']);
    bridge.respond('remote', windows: 3, chromeIndex: 1);
    await tester.pumpAndSettle();
    expect(find.text('remote window 2'), findsNothing);
    await tester.tap(find.text('remote window 1'));
    await tester.pumpAndSettle();
    expect(bridge.captures, [('remote', 'window-0'), ('remote', 'window-1')]);
    expect(browser.selection?.owner.nodeId, 'remote');
    expect(browser.selection?.surface.windowId, 'window-1');
    expect(browser.title, 'remote window 1');
    await tester.tap(find.byType(BackButton));
    await tester.pumpAndSettle();
    expect(find.text('Open'), findsOneWidget);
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
  await tester.pumpAndSettle();
  await tester.tap(find.text('Open'));
  await tester.pumpAndSettle();
}

class _SurfaceBridge extends Fake implements OperitRuntimeBridge {
  final queries = <String, Completer<Uint8List>>{};
  final captures = <(String, String)>[];

  @override
  Stream<CoreEvent> watchStream(CoreWatchRequest request) {
    expect(request.propertyName, 'mossTasksFlow');
    return const Stream.empty();
  }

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
      case 'deviceSurfaceCapabilities':
        return encodeCoreLink({
          'Ok': {
            'maxFps': 120,
            'physicalKeyboard': true,
            'systemKeys': <String>[],
            'textMode': 'insert',
          },
        });
      case 'captureDeviceFrame':
        final args = request.args as Map;
        captures.add((args['targetNodeId'] as String, args['windowId'] as String));
        throw const CoreLinkError(code: 'INTERNAL_ERROR', message: 'Window closed');
      default:
        throw StateError('Unexpected request: ${request.methodName}');
    }
  }

  /// Returns the desktop and an optionally long list of native windows.
  void respond(String node, {int windows = 0, int? chromeIndex, String? title}) =>
      queries[node]!.complete(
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
            'title': title ?? '$node window $i',
            'packageName': i == chromeIndex ? 'chrome' : '',
            'active': i == 0,
          },
      ]}),
  );
}
