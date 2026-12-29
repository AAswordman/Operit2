import 'dart:async';
import 'dart:typed_data';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:operit2/core/bridge/OperitRuntimeBridge.dart';
import 'package:operit2/core/link/CoreLinkCodec.dart';
import 'package:operit2/core/link/CoreLinkProtocol.dart';
import 'package:operit2/core/logging/ClientLogger.dart';
import 'package:operit2/core/proxy/generated/CoreProxyClients.g.dart';
import 'package:operit2/ui/features/moss/MossNodeSettings.dart';

const _revision = '0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef';

class _SettingsBridge extends Fake implements OperitRuntimeBridge {
  final commands = <Map<String, Object?>>[];
  bool writable = true;
  bool enabled = true;
  bool wrongTarget = false;
  Completer<void>? delay;

  Map<String, Object?> plugin(String id, String scope) => {
    'id': id,
    'names': {'en': id == 'slate' ? 'Slate' : 'Shared'},
    'version': '1.2.3',
    'revision': _revision,
    'enabled': enabled,
    'configured': enabled,
    'scope': scope,
    'blocked': scope == 'space' ? 'space_owned' : null,
  };

  @override
  Future<Uint8List> callBytes(CoreCallRequest request) async {
    if (request.methodName == 'localNodeId') {
      return encodeCoreLink({'Ok': 'phone'});
    }
    expect(request.methodName, 'manageMossNodeSettings');
    final args = request.args as Map;
    expect(args.containsKey('targetNodeId'), isFalse);
    final command = Map<String, Object?>.from(args['command'] as Map);
    expect(command['kind'], 'node_settings');
    commands.add(command);
    final node = command['nodeId'];
    if (delay != null && node == 'worker') await delay!.future;
    final change = command['action'] == 'set_plugin';
    final before = enabled;
    if (change) {
      expect(writable, isTrue);
      expect(command['plugin'], 'slate');
      enabled = command['enabled'] as bool;
    }
    return encodeCoreLink({
      'Ok': {
        'kind': 'node_settings',
        'action': command['action'],
        'nodeId': change && wrongTarget ? 'unknown' : node,
        'name': 'Device $node',
        'platform': 'linux',
        'observedAt': 1700000000000,
        'permissions': {
          'callerNodeId': 'phone',
          'callerRole': 'admin',
          'targetRole': 'user',
          'canSetPlugin': writable,
          'aiMode': writable ? 'Full' : 'ReadOnly',
          'remote': true,
          'runtimeExecute': true,
        },
        if (change) ...{
          'before': before,
          'beforeConfigured': before,
          'after': enabled,
          'changed': before != enabled,
          'status': before != enabled ? 'updated' : 'already_set',
          'verified': true,
          'plugin': plugin('slate', 'device'),
        } else ...{
          'plugins': [plugin('slate', 'device'), plugin('shared', 'space')],
          'capabilities': {'files': true, 'terminal': true, 'browser': false, 'ui': false},
          'models': {
            'chat': {'providerId': 'local', 'modelId': 'my-model', 'followsChat': false},
            'memory': {'followsChat': true},
          },
        },
      },
    });
  }
}

void main() {
  setUpAll(ClientLogger.initialize);

  Widget panel(GeneratedCoreProxyClients clients, String node) => MaterialApp(
    home: MossNodeSettings(clients: clients, targetNodeId: node),
  );

  Future<void> open(WidgetTester tester, _SettingsBridge bridge) async {
    await tester.pumpWidget(panel(GeneratedCoreProxyClients(bridge), 'worker'));
    await tester.pumpAndSettle();
  }

  Future<void> toggle(WidgetTester tester) async {
    final tile = find.byKey(const ValueKey('slate'));
    await tester.ensureVisible(tile);
    await tester.pumpAndSettle();
    await tester.tap(tile);
    await tester.pumpAndSettle();
  }

  testWidgets('switching one plugin needs confirmation and a verified device receipt', (tester) async {
    final bridge = _SettingsBridge();
    await open(tester, bridge);
    expect(bridge.commands.single, {
      'kind': 'node_settings', 'action': 'inspect', 'nodeId': 'worker',
    });
    expect(find.textContaining('Device worker'), findsOneWidget);
    await toggle(tester);
    expect(bridge.commands, hasLength(1));
    await tester.tap(find.text('Confirm change'));
    await tester.pumpAndSettle();
    expect(bridge.commands.where((c) => c['action'] == 'set_plugin').single, {
      'kind': 'node_settings', 'nodeId': 'worker', 'action': 'set_plugin',
      'plugin': 'slate', 'enabled': false, 'expectedRevision': _revision,
    });
    expect(bridge.commands.last['action'], 'inspect');
    expect(bridge.enabled, isFalse);
    expect(tester.takeException(), isNull);
  });

  testWidgets('read-only roles see models without an enabled switch', (tester) async {
    final bridge = _SettingsBridge()..writable = false;
    await open(tester, bridge);
    expect(find.textContaining('Read only.'), findsOneWidget);
    final model = find.text('Model bindings · read only');
    await tester.ensureVisible(model);
    await tester.tap(model);
    await tester.pumpAndSettle();
    expect(find.text('local · my-model'), findsOneWidget);
    await tester.tap(model);
    await tester.pumpAndSettle();
    for (final id in ['slate', 'shared']) {
      final tile = find.byKey(ValueKey(id));
      await tester.ensureVisible(tile);
      expect(tester.widget<SwitchListTile>(tile).onChanged, isNull);
    }
    expect(bridge.commands, hasLength(1));
  });

  testWidgets('wrong-device reply cannot replace the panel or trigger another write', (tester) async {
    final bridge = _SettingsBridge()..wrongTarget = true;
    await open(tester, bridge);
    await toggle(tester);
    await tester.tap(find.text('Confirm change'));
    await tester.pumpAndSettle();
    expect(find.textContaining('Current state unverified'), findsOneWidget);
    expect(find.byType(SwitchListTile), findsNothing);
    expect(bridge.commands, hasLength(2));
  });

  testWidgets('late snapshot cannot replace a different selected device', (tester) async {
    final bridge = _SettingsBridge()..delay = Completer<void>();
    final clients = GeneratedCoreProxyClients(bridge);
    await tester.pumpWidget(panel(clients, 'worker'));
    await tester.pump();
    await tester.pumpWidget(panel(clients, 'desktop'));
    await tester.pumpAndSettle();
    bridge.delay!.complete();
    await tester.pumpAndSettle();
    expect(find.textContaining('Device desktop'), findsOneWidget);
    expect(find.textContaining('Device worker'), findsNothing);
  });
}
