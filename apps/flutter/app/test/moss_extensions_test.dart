import 'dart:async';
import 'dart:typed_data';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:operit2/core/bridge/OperitRuntimeBridge.dart';
import 'package:operit2/core/link/CoreLinkCodec.dart';
import 'package:operit2/core/link/CoreLinkProtocol.dart';
import 'package:operit2/core/logging/ClientLogger.dart';
import 'package:operit2/core/proxy/generated/CoreProxyClients.g.dart';
import 'package:operit2/ui/features/moss/MossExtensions.dart';
import 'package:operit2/ui/features/moss/MossPress.dart';

class _Bridge extends Fake implements OperitRuntimeBridge {
  final commands = <Map<String, Object?>>[];
  String revision = 'first';
  bool avatar = true;
  bool enabled = false;
  bool mismatchedWrite = false;
  String target = 'auto';
  String server = '';
  bool remoteProbes = true;
  String answerNode = 'desk';
  String argument = 'query';
  String identity = 'phone';
  String memorySource = 'https://modelcontextprotocol.io/specification/2025-06-18/server/tools';
  Completer<void>? delay;

  @override
  Future<Uint8List> callBytes(CoreCallRequest request) async {
    if (request.methodName == 'localNodeId') return encodeCoreLink({'Ok': identity});
    expect(request.methodName, 'manageMossNodeSettings');
    final command = Map<String, Object?>.from((request.args as Map)['command'] as Map);
    expect(command['kind'], 'extensions');
    expect(command['nodeId'], 'phone');
    commands.add(command);
    if (command['action'] != 'inspect') expect(command['expectedRevision'], revision);
    if (command['action'] == 'set_module') {
      avatar = command['enabled'] as bool;
      revision = 'updated';
    }
    if (command['action'] == 'set_connector') {
      if (!mismatchedWrite) enabled = command['enabled'] as bool;
      target = command['target'] as String;
      server = command['server'] as String;
      revision = 'updated';
    }
    const id = 'machine-studio';
    if (command['action'] == 'probe') {
      return encodeCoreLink({
        'Ok': {
          'id': id,
          'devices': [
            if (target == 'auto' || target == 'phone')
              {'nodeId': 'phone', 'name': 'Phone', 'available': false, 'error': 'Local service unavailable'},
            if (remoteProbes && (target == 'auto' || target == 'desk'))
              {'nodeId': 'desk', 'name': 'Library', 'available': true, 'error': null},
            if (remoteProbes && (target == 'auto' || target == 'pc'))
              {'nodeId': 'pc', 'name': 'Office', 'available': false, 'error': 'Device is offline'},
          ],
        },
      });
    }
    if (command['action'] == 'run') {
      if (delay != null) await delay!.future;
      return encodeCoreLink({
        'Ok': {
          'id': id, 'nodeId': answerNode, 'name': 'Library',
          'method': 'search', 'text': '<not-html>Last week</not-html>',
        },
      });
    }
    return encodeCoreLink({
      'Ok': {
        'nodeId': 'phone', 'revision': revision, 'servers': ['studio-1'],
        'modules': [
          {
            'id': 'avatar', 'enabled': avatar,
            'title': '形象与动作', 'titleEn': 'Avatar and motion',
            'description': '本机形象', 'descriptionEn': 'Show artwork',
          },
        ],
        'connectors': [
          {
            'id': 'moss-memory', 'enabled': false, 'server': '', 'target': 'auto',
            'title': '自定义记忆库', 'titleEn': 'Custom memory', 'defaultServer': 'moss-memory',
            'description': '查询 Markdown 笔记', 'descriptionEn': 'Recall notes.',
            'source': memorySource, 'method': 'moss_recall', 'argument': 'query',
          },
          {
            'id': id, 'enabled': enabled, 'server': server, 'target': target,
            'title': '工作笔记', 'titleEn': 'Project notes', 'defaultServer': id,
            'description': '查找历史决策', 'descriptionEn': 'Search project decisions.',
            'source': 'https://github.com/Maymay05072/Machine-studio',
            'method': 'search', 'argument': argument,
          },
        ],
        'devices': [
          for (final node in ['phone', 'desk', 'pc'])
            {
              'nodeId': node, 'name': node == 'phone' ? 'Phone' : 'Computer',
              'local': node == 'phone', 'online': node != 'pc', 'platform': 'Example',
            },
        ],
      },
    });
  }
}

Finder _key(String id) => find.byKey(ValueKey(id));

Future<void> _tap(WidgetTester tester, String id) async {
  await tester.ensureVisible(_key(id));
  await tester.pumpAndSettle();
  await tester.tap(_key(id));
  await tester.pumpAndSettle();
}

Future<void> _mount(WidgetTester tester, _Bridge bridge, {bool connector = true}) async {
  await tester.pumpWidget(MaterialApp(
    home: MossExtensions(clients: GeneratedCoreProxyClients(bridge)),
  ));
  await tester.pumpAndSettle();
  if (connector) {
    await _tap(tester, 'extensions-connectors');
    await _tap(tester, 'connector-machine-studio');
  }
}

void main() {
  setUpAll(ClientLogger.initialize);

  testWidgets('a Space member can query a remote service without editing task devices', (tester) async {
    final bridge = _Bridge()..argument = 'none';
    await _mount(tester, bridge, connector: false);
    await _tap(tester, 'extensions-connectors');
    expect(_key('extensions-devices'), findsNothing);
    expect(find.textContaining('same Space'), findsOneWidget);
    await _tap(tester, 'connector-machine-studio');
    expect(find.textContaining('select each other'), findsNothing);
    await _tap(tester, 'connector-enabled');
    await _tap(tester, 'target-desk');
    await _tap(tester, 'connector-save');
    expect(bridge.commands.last['server'], '');
    expect(bridge.commands.last['target'], 'desk');
    await _tap(tester, 'connector-probe');
    await _tap(tester, 'connector-run');
    expect(bridge.commands.map((c) => c['action']), ['inspect', 'set_connector', 'probe', 'run']);
    expect(_key('connector-result'), findsOneWidget);
    expect(tester.takeException(), isNull);
  });

  testWidgets('auto discovery skips deliberate non-hosting but keeps remote failures', (tester) async {
    final bridge = _Bridge()..enabled = true;
    await _mount(tester, bridge);
    await _tap(tester, 'connector-probe');
    expect(find.text('Local service unavailable'), findsNothing);
    expect(find.text('Library · desk'), findsOneWidget);
    expect(find.text('Device is offline'), findsOneWidget);
    bridge.remoteProbes = false;
    await _tap(tester, 'connector-probe');
    expect(find.textContaining('Hosting is off here.'), findsOneWidget);
    expect(find.text('Device is offline'), findsNothing);
    expect(tester.takeException(), isNull);
  });

  testWidgets('MCP specification and GitHub projects load in the same catalog', (tester) async {
    await _mount(tester, _Bridge(), connector: false);
    await _tap(tester, 'extensions-connectors');
    expect(_key('connector-machine-studio'), findsOneWidget);
    await _tap(tester, 'connector-moss-memory');
    expect(_key('connector-source'), findsOneWidget);
    expect(tester.takeException(), isNull);
  });

  testWidgets('the custom memory link must still use the official HTTPS origin', (tester) async {
    for (final url in ['http://modelcontextprotocol.io/specification',
        'https://modelcontextprotocol.io.invalid/', 'https://modelcontextprotocol.io:8080/']) {
      await _mount(tester, _Bridge()..memorySource = url, connector: false);
      expect(find.textContaining('Unsupported MOSS connector'), findsOneWidget);
      expect(_key('connector-source'), findsNothing);
    }
  });

  testWidgets('module write is local, revision-checked and reflects the reply', (tester) async {
    final bridge = _Bridge();
    await _mount(tester, bridge, connector: false);
    expect(_key('motion-pack'), findsOneWidget);
    await _tap(tester, 'module-avatar');
    expect(bridge.commands.last, {
      'kind': 'extensions', 'nodeId': 'phone', 'action': 'set_module',
      'expectedRevision': 'first', 'id': 'avatar', 'enabled': false,
    });
    expect(tester.widget<MossPress>(_key('module-avatar')).checked, isFalse);
  });

  testWidgets('small screen edits local hosting independently from the target, then probes and reads', (tester) async {
    tester.view.devicePixelRatio = 1;
    tester.view.physicalSize = const Size(320, 600);
    addTearDown(tester.view.resetDevicePixelRatio);
    addTearDown(tester.view.resetPhysicalSize);
    final bridge = _Bridge();
    await _mount(tester, bridge);
    expect(_key('connector-import'), findsOneWidget);
    expect(find.textContaining('pc · Example · Offline'), findsOneWidget);
    await _tap(tester, 'connector-enabled');
    await _tap(tester, 'server-studio-1');
    expect(bridge.commands, hasLength(1));
    expect(_key('connector-run'), findsNothing);
    await _tap(tester, 'connector-save');
    expect(bridge.commands.last, {
      'kind': 'extensions', 'nodeId': 'phone', 'action': 'set_connector',
      'id': 'machine-studio', 'target': 'auto', 'server': 'studio-1',
      'enabled': true, 'expectedRevision': 'first',
    });
    await _tap(tester, 'connector-probe');
    expect(bridge.commands.last.containsKey('input'), isFalse);
    expect(find.text('Local service unavailable'), findsOneWidget);
    expect(find.text('Device is offline'), findsOneWidget);
    expect(tester.widget<MossPress>(_key('connector-run')).onTap, isNull);
    await tester.enterText(_key('connector-input'), '  rollout  ');
    await _tap(tester, 'connector-run');
    expect(bridge.commands.last, {
      'kind': 'extensions', 'nodeId': 'phone', 'action': 'run',
      'id': 'machine-studio', 'input': 'rollout', 'expectedRevision': 'updated',
    });
    expect(find.text('Device is offline'), findsNothing);
    expect(find.text('Library · desk · search'), findsOneWidget);
    expect(find.text('<not-html>Last week</not-html>'), findsOneWidget);
    expect(tester.takeException(), isNull);
  });

  testWidgets('revoked target stays visible until explicitly changed; wrong replies are rejected', (tester) async {
    final bridge = _Bridge()..enabled = true..target = 'retired'..answerNode = 'phone'..argument = 'none';
    await _mount(tester, bridge);
    expect(find.textContaining('retired'), findsWidgets);
    expect(_key('connector-run'), findsNothing);
    await _tap(tester, 'target-desk');
    await _tap(tester, 'connector-save');
    expect(bridge.commands.last['target'], 'desk');
    expect(bridge.commands.last['server'], '');
    await _tap(tester, 'connector-run');
    expect(bridge.commands.last['input'], '');
    expect(find.textContaining('Unexpected MOSS connector response'), findsOneWidget);
    expect(_key('connector-result'), findsNothing);
  });

  testWidgets('unverified save cannot be replayed by a retry or used for a query', (tester) async {
    final bridge = _Bridge()..mismatchedWrite = true;
    await _mount(tester, bridge);
    await _tap(tester, 'connector-enabled');
    await _tap(tester, 'connector-save');
    expect(find.textContaining('Unconfirmed MOSS connector change'), findsOneWidget);
    expect(_key('connector-run'), findsNothing);
    await _tap(tester, 'extensions-refresh');
    expect(bridge.commands.map((row) => row['action']), ['inspect', 'set_connector', 'inspect']);
  });

  testWidgets('late response cannot render for a different identity', (tester) async {
    final bridge = _Bridge()..enabled = true..argument = 'none'..delay = Completer<void>();
    await _mount(tester, bridge);
    await tester.ensureVisible(_key('connector-run'));
    await tester.pumpAndSettle();
    await tester.tap(_key('connector-run'));
    await tester.pump();
    expect(bridge.commands.last['action'], 'run');
    bridge.identity = 'other';
    bridge.delay!.complete();
    await tester.pumpAndSettle();
    expect(_key('connector-result'), findsNothing);
    expect(find.textContaining('identity changed'), findsOneWidget);
  });
}
