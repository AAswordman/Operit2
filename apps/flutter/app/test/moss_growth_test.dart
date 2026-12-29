import 'dart:typed_data';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:operit2/core/bridge/OperitRuntimeBridge.dart';
import 'package:operit2/core/link/CoreLinkCodec.dart';
import 'package:operit2/core/link/CoreLinkProtocol.dart';
import 'package:operit2/core/logging/ClientLogger.dart';
import 'package:operit2/core/proxy/generated/CoreProxyClients.g.dart';
import 'package:operit2/ui/features/moss/MossGrowthPage.dart';

const _id = '0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef';

class _GrowthBridge extends Fake implements OperitRuntimeBridge {
  final commands = <Map<String, Object?>>[];
  bool locked = false;
  bool stale = false;
  bool restored = false;
  bool conflict = false;
  bool removed = false;
  final row = {
    'id': _id,
    'path': 'skills/work/report',
    'at': 1700000000000,
    'action': 'update',
    'source': 'moss',
  };

  @override
  Future<Uint8List> callBytes(CoreCallRequest request) async {
    if (request.methodName == 'localNodeId') {
      return encodeCoreLink({'Ok': 'phone'});
    }
    expectSync(request.methodName, 'manageMossMemory');
    final args = request.args as Map;
    expectSync(args['targetNodeId'], 'phone');
    final command = Map<String, Object?>.from(args['command'] as Map);
    commands.add(command);
    switch (command['kind']) {
      case 'growth':
        return encodeCoreLink({
          'Ok': {
            'records': [if (command['category'] != 'persona') row],
            'more': false,
          },
        });
      case 'revision':
        return encodeCoreLink({
          'Ok': {
            ...row,
            'before': 'Write a short report.',
            'after': removed ? null : 'Write a longer report.',
            'locked': locked,
            'conflict': conflict,
            if (!locked) ...{
              'current': removed ? null : restored ? 'Write a short report.' : 'Write a longer report.',
              'version': removed ? 73 : 41,
            },
          },
        });
      case 'restore':
        if (stale) throw StateError('Moss changed since the preview.');
        restored = true;
        return encodeCoreLink({
          'Ok': {'restored': row['path']},
        });
      default:
        throw StateError('Unexpected command');
    }
  }
}

void main() {
  setUpAll(ClientLogger.initialize);

  Future<void> open(WidgetTester tester, _GrowthBridge bridge) async {
    await tester.pumpWidget(
      MaterialApp(
        home: MossGrowthPage(clients: GeneratedCoreProxyClients(bridge)),
      ),
    );
    await tester.pumpAndSettle();
  }

  testWidgets('filter, compare, confirm and restore a single local skill', (
    tester,
  ) async {
    final bridge = _GrowthBridge();
    await open(tester, bridge);
    await tester.tap(find.text('Persona'));
    await tester.pumpAndSettle();
    expect(find.text('work/report'), findsNothing);
    await tester.tap(find.text('Skills'));
    await tester.pumpAndSettle();
    expect(bridge.commands.last['category'], 'skills');
    await tester.tap(find.text('work/report'));
    await tester.pumpAndSettle();
    expect(find.text('Before'), findsOneWidget);
    expect(find.text('After'), findsOneWidget);
    await tester.tap(find.text('Restore this version'));
    await tester.pumpAndSettle();
    expect(bridge.commands.last['kind'], 'revision');
    await tester.tap(find.text('Confirm restore'));
    await tester.pumpAndSettle();
    expect(bridge.commands.singleWhere((item) => item['kind'] == 'restore'), {
      'kind': 'restore',
      'path': 'skills/work/report',
      'id': _id,
      'version': 41,
      'before': true,
    });
    expect(bridge.commands.last['kind'], 'growth');
    expect(tester.takeException(), isNull);
  });

  testWidgets('a now-private skill cannot be overwritten', (tester) async {
    final bridge = _GrowthBridge()..locked = true;
    await open(tester, bridge);
    await tester.tap(find.text('work/report'));
    await tester.pumpAndSettle();
    expect(find.textContaining('private or pending'), findsOneWidget);
    expect(find.text('Restore this version'), findsNothing);
    expect(bridge.commands.last['kind'], 'revision');
  });

  testWidgets('a deleted persona uses the removal revision from this preview', (tester) async {
    final bridge = _GrowthBridge()..removed = true;
    bridge.row.addAll({'path': 'persona', 'action': 'remove'});
    await open(tester, bridge);
    await tester.tap(find.byKey(const ValueKey<String>(_id)));
    await tester.pumpAndSettle();
    expect(find.text('Currently removed'), findsOneWidget);
    final restore = find.text('Restore this version');
    await tester.ensureVisible(restore);
    await tester.pumpAndSettle();
    await tester.tap(restore);
    await tester.pumpAndSettle();
    expect(bridge.commands.last['kind'], 'revision');
    await tester.tap(find.text('Confirm restore'));
    await tester.pumpAndSettle();
    expect(bridge.commands.singleWhere((entry) => entry['kind'] == 'restore'), {
      'kind': 'restore', 'path': 'persona', 'id': _id, 'version': 73, 'before': true,
    });
  });

  testWidgets('a local Git record retains the creator, Space revision and conflict state', (tester) async {
    final bridge = _GrowthBridge()
      ..locked = true
      ..conflict = true;
    bridge.row.addAll({
      'source': 'replica', 'origin': 'approved',
      'memoryVersion': 152, 'authoredAt': 1699999900000,
    });
    await open(tester, bridge);
    expect(find.textContaining('Confirmed by you · Recorded locally'), findsOneWidget);
    await tester.tap(find.text('work/report'));
    await tester.pumpAndSettle();
    expect(find.textContaining('Space version recorded here 152'), findsOneWidget);
    expect(find.textContaining('Compare conflicting versions'), findsOneWidget);
    expect(find.text('Restore this version'), findsNothing);
    expect(bridge.commands.any((command) => command['kind'] == 'restore'), isFalse);
  });

  testWidgets('concurrent changes require another preview', (tester) async {
    final bridge = _GrowthBridge()..stale = true;
    await open(tester, bridge);
    await tester.tap(find.text('work/report'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Restore this version'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Confirm restore'));
    await tester.pumpAndSettle();
    expect(find.textContaining('Moss changed'), findsOneWidget);
    expect(find.text('Restore this version'), findsNothing);
    expect(bridge.restored, isFalse);
  });
}
