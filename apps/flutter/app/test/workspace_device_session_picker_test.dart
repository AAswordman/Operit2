import 'dart:typed_data';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:operit2/core/bridge/OperitRuntimeBridge.dart';
import 'package:operit2/core/link/CoreLinkCodec.dart';
import 'package:operit2/core/link/CoreLinkProtocol.dart';
import 'package:operit2/core/proxy/generated/CoreProxyClients.g.dart';
import 'package:operit2/ui/features/chat/components/workspace/WorkspaceDeviceSessionPicker.dart';
import 'package:operit2/l10n/generated/app_localizations.dart';

/// Checks device discovery and owner-preserving selections for both session kinds.
void main() {
  for (final terminal in [true, false]) {
    testWidgets(
      '${terminal ? 'terminal' : 'browser'} picker preserves device identity for duplicate ids',
      (tester) async {
        final bridge = _SessionBridge();
        WorkspaceDeviceSessionSelection? selected;
        await tester.pumpWidget(
          MaterialApp(
            locale: const Locale('zh'),
            localizationsDelegates: AppLocalizations.localizationsDelegates,
            supportedLocales: AppLocalizations.supportedLocales,
            home: Scaffold(
              body: Builder(
                builder: (context) => TextButton(
                  onPressed: () async {
                    selected = await showWorkspaceDeviceSessionPicker(
                      context,
                      terminal: terminal,
                      clients: GeneratedCoreProxyClients(bridge),
                    );
                  },
                  child: const Text('Open'),
                ),
              ),
            ),
          ),
        );
        await tester.tap(find.text('Open'));
        await tester.pumpAndSettle();

        expect(bridge.queries, [
          (terminal ? 'listTerminalSessions' : 'listBrowserSessions', 'local'),
          (terminal ? 'listTerminalSessions' : 'listBrowserSessions', 'remote'),
        ]);
        expect(find.text('Local'), findsOneWidget);
        expect(find.text('windows · 本设备'), findsOneWidget);
        expect(find.text('Remote'), findsOneWidget);
        expect(find.text('linux'), findsOneWidget);
        expect(find.textContaining('Offline'), findsNothing);
        await tester.tap(find.text('remote-session'));
        await tester.pumpAndSettle();
        expect(selected!.owner.nodeId, 'remote');
        expect(selected!.owner.platform, 'linux');
        expect(selected!.owner.isLocal, isFalse);
        expect(
          terminal
              ? selected!.terminal!.sessionId
              : selected!.browser!.sessionId,
          'same-id',
        );
        expect(selected!.close, isFalse);

        await tester.tap(find.text('Open'));
        await tester.pumpAndSettle();
        final newLabel = terminal ? '新建终端' : '新建页面';
        final remoteNewRow = find.ancestor(
          of: find.text(newLabel).last,
          matching: find.byType(ListTile),
        );
        final row = tester.getRect(remoteNewRow);
        expect(row.height, greaterThanOrEqualTo(kMinInteractiveDimension));
        final createArrow = find.descendant(
          of: remoteNewRow,
          matching: find.byIcon(Icons.arrow_outward_rounded),
        );
        final sessionMenu = find.byIcon(Icons.more_horiz).last;
        expect(
          tester.getCenter(createArrow).dx,
          tester.getCenter(sessionMenu).dx,
        );
        await tester.tapAt(row.centerRight - const Offset(4, 0));
        await tester.pumpAndSettle();
        expect(selected!.owner.nodeId, 'remote');
        expect(selected!.terminal, isNull);
        expect(selected!.browser, isNull);
        expect(selected!.close, isFalse);

        await tester.tap(find.text('Open'));
        await tester.pumpAndSettle();
        await tester.tap(find.byTooltip('会话操作').last);
        await tester.pumpAndSettle();
        await tester.tap(find.text(terminal ? '结束进程' : '关闭页面'));
        await tester.pumpAndSettle();
        expect(selected!.owner.nodeId, 'remote');
        expect(selected!.close, isTrue);
      },
    );
  }
}

/// Supplies authoritative topology and two devices with the same host session id.
class _SessionBridge extends Fake implements OperitRuntimeBridge {
  final queries = <(String, String)>[];

  /// Responds only to topology and routed session enumeration.
  @override
  Future<Uint8List> callBytes(CoreCallRequest request) async {
    if (request.methodName == 'deviceSpaceTopology') {
      return encodeCoreLink({'Ok': {
          'currentDeviceId': 'local',
          'connections': <Object?>[],
          'devices': [
            for (final (id, name, platform, online) in [
              ('remote', 'Remote', 'linux', true),
              ('offline', 'Offline', 'android', false),
              ('local', 'Local', 'windows', true),
            ])
              {
                'deviceId': id,
                'deviceName': name,
                'platform': platform,
                'online': online,
                'userName': '',
                'model': '',
                'coreVersion': null,
                'currentIdentity': null,
              },
          ],
        }});
    }
    final node = (request.args as Map)['targetNodeId'] as String;
    queries.add((request.methodName, node));
    final session = switch (request.methodName) {
      'listTerminalSessions' => <String, Object?>{
        'sessionId': 'same-id',
        'sessionName': '$node-session',
        'platform': 'linux',
        'terminal': 'shell',
        'terminalType': 'bash',
        'sessionKind': 'pty',
        'workingDir': '/operitapp/workspaces',
        'commandRunning': false,
      },
      'listBrowserSessions' => <String, Object?>{
        'sessionId': 'same-id',
        'title': '$node-session',
        'currentUrl': 'https://$node.example',
        'userAgent': null,
        'active': false,
        'canGoBack': false,
        'canGoForward': false,
        'isLoading': false,
        'progress': 100,
      },
      _ => throw StateError('Unexpected picker query ${request.methodName}'),
    };
    return encodeCoreLink({'Ok': [session]});
  }
}
