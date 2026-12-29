import 'dart:async';
import 'dart:typed_data';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:operit2/core/bridge/OperitRuntimeBridge.dart';
import 'package:operit2/core/link/CoreLinkCodec.dart';
import 'package:operit2/core/link/CoreLinkProtocol.dart';
import 'package:operit2/core/logging/ClientLogger.dart';
import 'package:operit2/core/proxy/generated/CoreProxyClients.g.dart';
import 'package:operit2/ui/features/moss/MossCodex.dart';
import 'package:operit2/ui/features/moss/MossCodexData.dart';

class _Bridge extends Fake implements OperitRuntimeBridge {
  final events = <String>[];
  Completer<void>? wait;
  bool changed = false;
  @override
  Future<Uint8List> callBytes(CoreCallRequest request) async {
    if (request.methodName == 'localNodeId') {
      return encodeCoreLink({'Ok': 'phone'});
    }
    if (request.methodName == 'pairedDevicesSnapshot') {
      return encodeCoreLink({
        'Ok': {
          'pc': {
            'deviceId': 'pc',
            'deviceInfo': {'platform': '', 'model': 'Studio'},
            'inbound': false,
            'outbound': true,
          },
          'restricted': {
            'deviceId': 'restricted',
            'deviceInfo': {'platform': '', 'model': 'Restricted'},
            'inbound': true,
            'outbound': false,
          },
        },
      });
    }
    expect(request.methodName, 'manageMossNodeSettings');
    final q = (request.args as Map)['command'] as Map;
    if (q['kind'] == 'deployment') {
      return encodeCoreLink({
        'Ok': {
          'kind': 'deployment',
          'nodeId': 'phone',
          'revision': 'local',
          'configured': true,
          'devices': [
            {
              'nodeId': 'pc',
              'name': 'Studio',
              'platform': 'windows',
              'selected': false,
              'canExecute': true,
              'online': false,
            },
            {
              'nodeId': 'other',
              'name': 'Other',
              'platform': 'linux',
              'selected': false,
              'canExecute': false,
              'online': true,
            },
            {
              'nodeId': 'restricted',
              'name': 'Restricted',
              'platform': 'windows',
              'selected': false,
              'canExecute': false,
              'online': true,
            },
          ],
        },
      });
    }
    expect(q['kind'], 'codex_history');
    final action = q['action'] as String;
    events.add(action);
    if (action == 'desktop') {
      expect(q['thread'], 'one');
      expect(q['account'], 'a' * 64);
      expect(q.containsKey('peer'), isFalse);
    }
    if (action == 'turns') {
      await wait?.future;
    }
    return encodeCoreLink({
      'Ok': {
        'kind': 'codex_history',
        'action': action,
        'nodeId': q['nodeId'],
        'caller': 'phone',
        'archived': q['archived'] ?? false,
        'thread': q['thread'],
        'account': (changed ? 'b' : 'a') * 64,
        if (action == 'desktop') 'opened': true,
        'page': {
          'items': [
            if (action == 'list')
              {
                'title': 'Report',
                'id': 'one',
                'project': 'operit',
                'updatedAt': 1700000000000,
              },
            if (action == 'turns')
              {
                'id': 'turn-1',
                'status': 'completed',
                'compacted': false,
                'lines': [
                  {'role': 'user', 'text': 'Request', 'tokens': 2},
                  {'role': 'assistant', 'text': 'Response', 'tokens': 3},
                ],
              },
          ],
          'next': null,
        },
      },
    });
  }
}

void main() {
  setUpAll(ClientLogger.initialize);
  test(
    'excerpts keep the oldest instruction, recent errors, unicode and their sources',
    () {
      final turns = <CodexTurn>[
        for (var i = 9; i >= 0; i--)
          (
            id: '$i',
            status: 'completed',
            compacted: false,
            lines: [
              (role: 'user', text: 'question $i', tokens: 3),
              (
                role: 'assistant',
                text: '${'🌙' * 150}仍需验证${'好' * 150}',
                tokens: 450,
              ),
            ],
          ),
      ];
      final result = codexDigest(turns);
      expect(result.first.id, '0');
      expect(result.last.id, '9');
      expect(result.last.text, contains('仍需验证'));
      expect(result.last.text.runes.length, lessThanOrEqualTo(220));
      expect(result.length, 11);
      expect(turns.first.lines.last.text.runes.length, 304);
    },
  );

  Future<void> open(WidgetTester t, _Bridge bridge) async {
    await t.pumpWidget(
      MaterialApp(
        home: MossCodexPage(clients: GeneratedCoreProxyClients(bridge)),
      ),
    );
    await t.pumpAndSettle();
    expect(bridge.events, isEmpty);
    expect(find.byKey(const ValueKey('codex-source-other')), findsOneWidget);
    await t.tap(find.byKey(const ValueKey('codex-source-pc')));
    await t.pumpAndSettle();
    expect(bridge.events, ['list']);
    await t.tap(find.byKey(const ValueKey('codex-thread-one')));
  }

  testWidgets('show unpaired and restricted members without reading Codex', (
    t,
  ) async {
    final bridge = _Bridge();
    await t.pumpWidget(
      MaterialApp(
        home: MossCodexPage(clients: GeneratedCoreProxyClients(bridge)),
      ),
    );
    await t.pumpAndSettle();
    expect(find.text('Pair device'), findsOneWidget);
    expect(find.text('Execution restricted'), findsOneWidget);
    expect(find.text('Offline · Reconnect'), findsOneWidget);
    await t.tap(find.byKey(const ValueKey('codex-source-restricted')));
    await t.pumpAndSettle();
    expect(bridge.events, isEmpty);
    await t.tap(find.byKey(const ValueKey('codex-source-other')));
    await t.pumpAndSettle();
    expect(find.text('Scan code'), findsOneWidget);
    expect(bridge.events, isEmpty);
  });

  for (final width in [360.0, 1150.0]) {
    testWidgets(
      'read, condense, and inspect excerpts at $width without starting a turn',
      (t) async {
        await t.binding.setSurfaceSize(Size(width, 780));
        addTearDown(() => t.binding.setSurfaceSize(null));
        final bridge = _Bridge();
        await open(t, bridge);
        await t.pumpAndSettle();
        expect(find.text('Response'), findsOneWidget);
        await t.tap(find.byKey(const ValueKey('codex-compress')));
        await t.pumpAndSettle();
        await t.tap(find.byKey(const ValueKey('codex-excerpt-1')));
        await t.pumpAndSettle();
        expect(find.text('Original turn'), findsOneWidget);
        expect(bridge.events, ['list', 'turns']);
        expect(t.takeException(), isNull);
      },
    );
  }

  testWidgets('never accept a missing remote window as a desktop', (t) async {
    final bridge = _Bridge();
    await open(t, bridge);
    await t.pumpAndSettle();
    await t.tap(find.byKey(const ValueKey('codex-desktop')));
    await t.pumpAndSettle();
    expect(bridge.events, ['list', 'turns', 'desktop']);
    expect(find.text('Response'), findsNothing);
    expect(t.takeException(), isNull);
  });

  testWidgets('ignore a late reply after leaving the conversation', (t) async {
    final bridge = _Bridge()..wait = Completer<void>();
    await open(t, bridge);
    await t.pump();
    await t.binding.handlePopRoute();
    await t.pump();
    bridge.wait!.complete();
    await t.pumpAndSettle();
    expect(find.text('Response'), findsNothing);
    expect(find.byKey(const ValueKey('codex-thread-one')), findsOneWidget);
  });

  testWidgets('account switch clears previous titles and blocks body', (
    t,
  ) async {
    final bridge = _Bridge()..wait = Completer<void>();
    await open(t, bridge);
    await t.pump();
    bridge.changed = true;
    bridge.wait!.complete();
    await t.pumpAndSettle();
    expect(find.text('Response'), findsNothing);
    expect(find.text('Report'), findsNothing);
  });
}
