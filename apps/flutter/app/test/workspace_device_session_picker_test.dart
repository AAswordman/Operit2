import 'dart:typed_data';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:operit2/core/bridge/OperitRuntimeBridge.dart';
import 'package:operit2/core/link/CoreLinkCodec.dart';
import 'package:operit2/core/link/CoreLinkProtocol.dart';
import 'package:operit2/core/proxy/generated/CoreProxyClients.g.dart';
import 'package:operit2/ui/features/chat/components/workspace/WorkspaceDeviceSessionPicker.dart';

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
        expect(find.text('Local · windows · 本设备'), findsOneWidget);
        expect(find.text('Remote · linux'), findsOneWidget);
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
      return encodeCoreLink([
        0,
        {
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
        },
      ]);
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
    return encodeCoreLink([
      0,
      [session],
    ]);
  }
}
