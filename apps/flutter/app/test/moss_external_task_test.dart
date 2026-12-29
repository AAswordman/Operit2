import 'dart:async';
import 'dart:typed_data';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:operit2/core/bridge/OperitRuntimeBridge.dart';
import 'package:operit2/core/link/CoreLinkCodec.dart';
import 'package:operit2/core/link/CoreLinkProtocol.dart';
import 'package:operit2/core/logging/ClientLogger.dart';
import 'package:operit2/core/proxy/generated/CoreProxyClients.g.dart';
import 'package:operit2/l10n/generated/app_localizations.dart';
import 'package:operit2/ui/features/moss/MossAskPanel.dart';
import 'package:operit2/ui/features/moss/MossScheduleDialog.dart';

const _agent = {
  'id': 'reviewer',
  'name': '文稿检查',
  'origin': 'https://reviewer-with-a-long-host-name.example.invalid',
  'version': 'abcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789',
};
const _occurrence = {'id': 'task-1', 'dueAt': 42, 'revision': 'r3'};
const _pending = {..._occurrence, 'requestId': 'request-4'};

void main() {
  setUpAll(ClientLogger.initialize);

  testWidgets('320px · choose on the actual node, preview edits, then create', (
    tester,
  ) async {
    final bridge = _Bridge();
    await _open(tester, bridge);
    await _draft(tester);
    expect(find.text('执行器 · MOSS'), findsOneWidget);
    await _remote(tester);
    expect(bridge.kinds, ['overview']);
    await _tap(tester, find.text('选择外部 Agent'));
    expect(bridge.targets.last, 'desk');
    expect(bridge.commands.last, {'kind': 'external_agents'});
    expect(find.text(_agent['origin']!), findsOneWidget);
    await _selectAgent(tester);
    await tester.enterText(find.byType(TextFormField).at(1), '  定稿\n仅检查用词  ');
    await tester.pumpAndSettle();
    expect(find.text('工作站 · linux · desk'), findsOneWidget);
    expect(find.text('外部 Agent · reviewer'), findsOneWidget);
    expect(find.text(_agent['name']!), findsOneWidget);
    expect(find.text(_agent['origin']!), findsOneWidget);
    expect(find.text('定稿\n仅检查用词'), findsOneWidget);
    expect(find.text('只发任务文本，运行前须在任务面板核对授权'), findsOneWidget);
    expect(bridge.kinds, ['overview', 'external_agents']);
    await _tap(tester, find.text('创建任务'));
    expect(bridge.kinds, ['overview', 'external_agents', 'run_now']);
    expect(bridge.targets.last, 'desk');
    final id = bridge.commands.last['id'];
    expect(id, isNotEmpty);
    expect(bridge.commands.last, {
      'kind': 'run_now',
      'id': id,
      'title': '本地标题',
      'instruction': '定稿\n仅检查用词',
      'route': {
        'nodeId': 'desk',
        'externalAgent': {'id': 'reviewer', 'version': _agent['version']},
      },
    });
    expect(tester.takeException(), isNull);
    await tester.pumpWidget(const SizedBox.shrink());
  });

  testWidgets('changing node or mode and opting out each clear the route', (
    tester,
  ) async {
    final bridge = _Bridge();
    await _open(tester, bridge);
    await _draft(tester);
    await _choose(tester);
    expect(bridge.targets.last, 'phone');
    expect(find.text('本机 · phone'), findsOneWidget);
    await _remote(tester);
    expect(find.text(_agent['origin']!), findsNothing);
    await _choose(tester);
    await _tap(tester, find.text('立即在后台执行'));
    expect(find.text('选择外部 Agent'), findsNothing);
    expect(find.text('保存任务'), findsOneWidget);
    await _tap(tester, find.text('立即在后台执行'));
    expect(find.text('执行器 · MOSS'), findsOneWidget);
    await _choose(tester);
    await _tap(tester, find.text('改用 MOSS'));
    await _tap(tester, find.text('开始执行'));
    expect(bridge.targets, ['phone', 'phone', 'desk', 'desk', 'phone']);
    expect(bridge.commands.last['kind'], 'run_now');
    expect(bridge.commands.last.containsKey('route'), isFalse);
    await tester.pumpWidget(const SizedBox.shrink());
  });

  testWidgets('scheduled work omits the route and local work pins the node', (
    tester,
  ) async {
    final bridge = _Bridge();
    await _open(tester, bridge);
    await _draft(tester);
    await _choose(tester);
    await _tap(tester, find.text('立即在后台执行'));
    await _tap(tester, find.text('保存任务'));
    final saved = bridge.commands.last;
    expect(saved['kind'], 'create');
    expect(saved.containsKey('route'), isFalse);
    expect((saved['schedule'] as Map).containsKey('route'), isFalse);

    await _draft(tester);
    expect(find.text('执行器 · MOSS'), findsOneWidget);
    await _choose(tester);
    await _tap(tester, find.text('创建任务'));
    expect(bridge.kinds, [
      'overview',
      'external_agents',
      'create',
      'external_agents',
      'run_now',
    ]);
    expect(bridge.targets, everyElement('phone'));
    expect(bridge.commands.last['route'], {
      'nodeId': 'phone',
      'externalAgent': {'id': 'reviewer', 'version': _agent['version']},
    });
    await tester.pumpWidget(const SizedBox.shrink());
  });

  testWidgets('dismissed, empty and invalid lookups never select or submit', (
    tester,
  ) async {
    final gate = Completer<void>();
    final bridge = _Bridge()..gate = gate;
    await _open(tester, bridge);
    await _draft(tester);
    final choose = find.text('选择外部 Agent');
    await tester.ensureVisible(choose);
    await tester.pumpAndSettle();
    await tester.tap(choose);
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 350));
    expect(bridge.kinds, ['overview', 'external_agents']);
    await tester.tap(find.text('取消').last);
    await tester.pumpAndSettle();
    await _remote(tester);
    gate.complete();
    await tester.pumpAndSettle();
    expect(find.text(_agent['name']!), findsNothing);
    bridge.agents = [];
    await _tap(tester, choose);
    expect(find.textContaining('没有可用的外部 Agent'), findsOneWidget);
    await _tap(tester, find.text('取消').last);
    bridge.agents = [{..._agent, 'version': ' '}];
    await _tap(tester, choose);
    expect(find.textContaining('连接信息无效'), findsOneWidget);
    await _tap(tester, find.text('取消').last);
    expect(find.text('执行器 · MOSS'), findsOneWidget);
    expect(bridge.kinds, [
      'overview',
      'external_agents',
      'external_agents',
      'external_agents',
    ]);
    await tester.pumpWidget(const SizedBox.shrink());
  });

  testWidgets('review shows exact worker data and binds the decision', (
    tester,
  ) async {
    final bridge = _Bridge()..task = _task('waiting_approval');
    await _open(tester, bridge);
    expect(find.textContaining('外部 Agent · reviewer'), findsOneWidget);
    expect(find.text(_agent['origin']!), findsNothing);
    expect(find.text('待审正文\n第二段'), findsNothing);
    await _tap(tester, find.text('查看并审批'));
    expect(bridge.targets.last, 'desk');
    expect(bridge.commands.last, {'kind': 'review', ..._pending});
    expect(find.text('工作站 · linux · desk'), findsOneWidget);
    expect(find.text('外部 Agent · reviewer'), findsOneWidget);
    expect(find.text(_agent['origin']!), findsOneWidget);
    expect(find.text('待审正文\n第二段'), findsOneWidget);
    await _tap(tester, find.text('允许一次'));
    expect(bridge.commands.last, {'kind': 'decide', ..._pending, 'allow': true});
    expect(bridge.targets.last, 'desk');
    expect(bridge.kinds, ['overview', 'list', 'review', 'decide']);
    await tester.pumpWidget(const SizedBox.shrink());
  });

  testWidgets('incomplete or mismatched sends cannot be authorized', (
    tester,
  ) async {
    final bridge = _Bridge()..task = _task('waiting_approval');
    await _open(tester, bridge);
    for (final change in [
      {'origin': null},
      {'origin': _agent['origin'], 'name': 'a2a.other:send_message'},
      {'name': 'a2a.reviewer:send_message', 'parameters': {'message': ' '}},
    ]) {
      bridge.review.addAll(change);
      await _tap(tester, find.text('查看并审批'));
      expect(find.textContaining('无法读取待确认操作'), findsOneWidget);
      expect(find.text('允许一次'), findsNothing);
    }
    expect(bridge.kinds, ['overview', 'list', 'review', 'review', 'review']);
    await tester.pumpWidget(const SizedBox.shrink());
  });

  testWidgets('waiting_external permits only cancel, including after refresh', (
    tester,
  ) async {
    final bridge = _Bridge()..task = _task('waiting_external');
    await _open(tester, bridge);
    await tester.pump(const Duration(seconds: 2));
    await tester.pumpAndSettle();
    expect(bridge.kinds, ['overview', 'list', 'overview', 'list']);
    expect(find.text('等待外部回复'), findsOneWidget);
    _noRestart();
    expect(find.text('复查状态'), findsNothing);
    await _tap(tester, find.text('取消本次'));
    expect(bridge.targets.last, 'desk');
    expect(bridge.commands.last, {
      'kind': 'cancel',
      'id': 'task-1',
      'dueAt': 42,
    });
    await tester.pumpWidget(const SizedBox.shrink());
  });

  testWidgets('interruption requires explicit permission and manual check', (
    tester,
  ) async {
    final bridge = _Bridge()..task = _task('interrupted');
    await _open(tester, bridge);
    _noRestart();
    expect(find.text('取消本次'), findsNothing);
    expect(find.text('复查状态'), findsNothing);
    expect(find.textContaining('不要自动重发'), findsOneWidget);
    bridge.task!['canCheckExternal'] = true;
    await _tap(tester, find.byIcon(Icons.refresh));
    _noRestart();
    expect(find.text('取消本次'), findsNothing);
    expect(bridge.kinds, ['overview', 'list', 'overview', 'list']);
    await _tap(tester, find.text('复查状态'));
    expect(bridge.commands.last, {'kind': 'check_external', ..._occurrence});
    expect(bridge.targets.last, 'desk');
    await tester.pumpWidget(const SizedBox.shrink());
  });

  testWidgets('offline snapshots are read-only and blank IDs stay ordinary', (
    tester,
  ) async {
    final bridge = _Bridge()
      ..online = false
      ..task = {..._task('interrupted'), 'canCheckExternal': true};
    await _open(tester, bridge);
    expect(find.textContaining('同步快照'), findsOneWidget);
    expect(find.textContaining('外部 Agent · reviewer'), findsOneWidget);
    expect(find.text('复查状态'), findsNothing);
    _noRestart();
    bridge.online = true;
    bridge.task!['externalAgent'] = '  ';
    await _tap(tester, find.byIcon(Icons.refresh));
    expect(find.textContaining('外部 Agent'), findsNothing);
    expect(find.text('复查状态'), findsNothing);
    expect(find.text('回复并继续'), findsOneWidget);
    expect(find.text('取消本次'), findsOneWidget);
    await tester.pumpWidget(const SizedBox.shrink());
  });

  for (final login in [false, true]) {
    testWidgets('external reply stays scoped to the request (login=$login)', (
      tester,
    ) async {
      final bridge = _Bridge()
        ..task = _task(login ? 'waiting_login' : 'waiting_user');
      await _open(tester, bridge);
      expect(find.text('追加要求'), findsNothing);
      expect(find.text('回复并继续'), findsNothing);
      await _tap(tester, find.text('测试任务'));
      expect(find.byType(MossAskPanel), findsOneWidget);
      expect(find.byType(Dialog), findsNothing);
      if (login) {
        expect(find.byType(TextField), findsNothing);
        await _tap(tester, find.text('我已登录，继续'));
      } else {
        await tester.enterText(find.byType(EditableText), '  仅校对  ');
        await _tap(tester, find.text('确认并继续'));
      }
      expect(bridge.targets.last, 'desk');
      expect(bridge.commands.last, {
        'kind': 'reply',
        ..._pending,
        'text': login
            ? 'Sign-in completed by the user. Verify the current page.'
            : '仅校对',
      });
      expect(bridge.kinds.where((kind) => kind == 'reply'), hasLength(1));
      expect(find.byType(MossAskPanel), findsNothing);
      expect(tester.takeException(), isNull);
      await tester.pumpWidget(const SizedBox.shrink());
    });
  }
}

void _noRestart() {
  for (final action in ['追加要求', '暂停本次', '修订结果', '继续执行', '回复并继续']) {
    expect(find.text(action), findsNothing);
  }
}

Map<String, Object?> _task(String status) => {
  ..._pending,
  'title': '测试任务',
  'status': status,
  'background': true,
  'externalAgent': 'reviewer',
  if (status == 'waiting_user' || status == 'waiting_login') 'question': '请继续',
  'canRevise': true,
};

Future<void> _open(WidgetTester tester, _Bridge bridge) async {
  tester.view.devicePixelRatio = 1;
  tester.view.physicalSize = const Size(320, 640);
  addTearDown(tester.view.resetDevicePixelRatio);
  addTearDown(tester.view.resetPhysicalSize);
  await tester.pumpWidget(
    MaterialApp(
      locale: const Locale('zh'),
      localizationsDelegates: AppLocalizations.localizationsDelegates,
      supportedLocales: AppLocalizations.supportedLocales,
      builder: (context, child) => MediaQuery(
        data: MediaQuery.of(
          context,
        ).copyWith(textScaler: const TextScaler.linear(1.3)),
        child: child!,
      ),
      home: Scaffold(
        body: MossScheduleDialog(clients: GeneratedCoreProxyClients(bridge)),
      ),
    ),
  );
  await tester.pumpAndSettle();
}

Future<void> _tap(WidgetTester tester, Finder target) async {
  await tester.ensureVisible(target);
  await tester.pumpAndSettle();
  await tester.tap(target);
  await tester.pumpAndSettle();
}

Future<void> _draft(WidgetTester tester) async {
  await _tap(tester, find.text('新建任务'));
  await tester.enterText(find.byType(TextFormField).first, '本地标题');
  await tester.enterText(find.byType(TextFormField).at(1), '草稿');
  await tester.pumpAndSettle();
  expect(find.byType(DropdownButtonFormField<String>), findsNothing);
  await _tap(tester, find.text('委派给外部 Agent…'));
}

Future<void> _remote(WidgetTester tester) async {
  await _tap(tester, find.byType(DropdownButtonFormField<String>));
  await _tap(tester, find.text('工作站 · linux').last);
}

Future<void> _choose(WidgetTester tester) async {
  await _tap(tester, find.text('选择外部 Agent'));
  await _selectAgent(tester);
}

Future<void> _selectAgent(WidgetTester tester) async {
  final button = find.ancestor(
    of: find.text(_agent['name']!),
    matching: find.byType(TextButton),
  );
  await _tap(tester, button);
}

class _Bridge extends Fake implements OperitRuntimeBridge {
  final commands = <Map<String, Object?>>[];
  final targets = <String>[];
  Iterable<Object?> get kinds => commands.map((c) => c['kind']);
  Map<String, Object?>? task;
  Completer<void>? gate;
  bool online = true;
  final review = <String, Object?>{
    'name': 'a2a.reviewer:send_message',
    'origin': _agent['origin'],
    'parameters': {'message': '待审正文\n第二段'},
  };
  List<Map<String, String>> agents = [_agent];

  @override
  Future<Uint8List> callBytes(CoreCallRequest request) async {
    if (request.methodName == 'localNodeId') {
      return encodeCoreLink({'Ok': 'phone'});
    }
    if (request.methodName == 'bindingRouteStatus') {
      return encodeCoreLink({
        'Ok': {
          'ownerNodeId': 'phone',
          'ownerPlatform': 'android',
          'ownerIsLocal': true,
          'ownerReachable': true,
          'activeNodeId': 'phone',
          'activeIsLocal': true,
          'generation': 1,
        },
      });
    }
    if (request.methodName == 'manageMossNodeSettings') {
      expectSync((request.args as Map)['command'], {
        'kind': 'deployment', 'action': 'inspect', 'nodeId': 'phone',
      });
      return encodeCoreLink({'Ok': {
        'kind': 'deployment', 'nodeId': 'phone', 'revision': 'saved',
        'configured': true,
        'devices': [
          {'nodeId': 'desk', 'name': '工作站', 'platform': 'linux',
           'online': true, 'canExecute': true, 'selected': true},
        ],
      }});
    }
    expectSync(request.methodName, 'manageMossSchedules');
    final args = request.args as Map;
    final command = Map<String, Object?>.from(args['command'] as Map);
    commands.add(command);
    targets.add(args['targetNodeId'] as String);
    switch (command['kind']) {
      case 'overview':
        return encodeCoreLink({
          'Ok': {
            'devices': [
              for (final node in ['phone', 'desk'])
                {
                  'nodeId': node,
                  'name': node == 'desk' ? '工作站' : '手机',
                  'platform': node == 'desk' ? 'linux' : 'android',
                  'local': node == 'phone',
                  'online': node == 'phone' || online,
                  'canExecute': true,
                },
            ],
            'tasks': [
              if (task case final row?)
                {...row, 'worker': 'desk', 'snapshot': true, 'online': online},
            ],
          },
        });
      case 'list':
        return encodeCoreLink({
          'Ok': [?task],
        });
      case 'external_agents':
        await gate?.future;
        return encodeCoreLink({
          'Ok': {'agents': agents},
        });
      case 'review':
        return encodeCoreLink({'Ok': review});
      case 'reply':
        task = {
          ...task!,
          'worker': 'desk',
          'snapshot': false,
          'status': 'resuming',
          'revision': 'r4',
          'requestId': null,
        }..remove('question');
        return encodeCoreLink({'Ok': [task!]});
      case 'create':
      case 'run_now':
      case 'cancel':
      case 'decide':
      case 'check_external':
        return encodeCoreLink({'Ok': []});
      default:
        throw StateError('Unexpected task command');
    }
  }
}
