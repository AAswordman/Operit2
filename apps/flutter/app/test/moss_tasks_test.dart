import 'dart:async';
import 'dart:typed_data';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:operit2/core/bridge/OperitRuntimeBridge.dart';
import 'package:operit2/core/link/CoreLinkCodec.dart';
import 'package:operit2/core/link/CoreLinkProtocol.dart';
import 'package:operit2/core/logging/ClientLogger.dart';
import 'package:operit2/core/proxy/generated/CoreProxyClients.g.dart';
import 'package:operit2/core/proxy/generated/CoreProxyModels.g.dart' as core;
import 'package:operit2/l10n/generated/app_localizations.dart';
import 'package:operit2/ui/features/moss/MossReplyActivity.dart';
import 'package:operit2/ui/features/moss/MossScheduleDialog.dart';

void main() {
  setUpAll(ClientLogger.initialize);

  test('remote pending feedback belongs to the last exact user and turn', () {
    core.ChatMessage row(
      String sender,
      String status, {
      String id = 'turn-1',
      String worker = 'phone',
      String text = '',
      int completed = 0,
    }) => core.ChatMessage(
      sender: sender,
      timestamp: sender == 'user' ? 10 : 11,
      roleName: sender,
      selectedVariantIndex: 0,
      variantCount: 1,
      provider: 'test',
      modelName: 'test',
      inputTokens: 0,
      outputTokens: 0,
      cachedInputTokens: 0,
      sentAt: 0,
      outputDurationMs: 0,
      waitDurationMs: 0,
      completedAt: completed,
      displayMode: core.ChatMessageDisplayMode.normal,
      isFavorite: false,
      contentStream: null,
      parts: [
        core.MessagePart(
          partId: 'part-0',
          sequence: 0,
          kind: core.MessagePartKind.markdown,
          content: text,
          toolCallId: null,
          toolName: null,
          attributes: const {},
        ),
      ],
      pluginExtensions: {
        'host.moss.turn': {
          'id': id,
          'status': status,
          'userTimestamp': 10,
          'worker': worker,
        },
      },
    );
    final user = row('user', 'accepted', text: 'Hello');
    final pending = row('ai', 'streaming');
    expect(mossAwaitingRemoteReply([user, pending], 'desktop'), isTrue);
    expect(mossAwaitingRemoteReply([user, pending], 'phone'), isFalse);
    expect(mossAwaitingRemoteReply([user, pending], null), isFalse);
    expect(mossAwaitingRemoteReply([pending], 'desktop'), isFalse);
    for (final changed in [
      row('ai', 'streaming', id: 'turn-2'),
      row('ai', 'streaming', worker: 'linux'),
      row('ai', 'streaming', text: 'Ready'),
      row('ai', 'streaming', completed: 12),
      row('ai', 'cancelled'),
      row('ai', 'interrupted'),
      row('ai', 'completed'),
      row('ai', 'silent'),
      row('user', 'accepted'),
    ]) {
      expect(mossAwaitingRemoteReply([user, changed], 'desktop'), isFalse);
    }
  });

  testWidgets('Moss feedback changes without revealing tool details', (
    tester,
  ) async {
    Future<void> show(core.InputProcessingState state) => tester.pumpWidget(
      MaterialApp(
        locale: const Locale('zh'),
        localizationsDelegates: AppLocalizations.localizationsDelegates,
        supportedLocales: AppLocalizations.supportedLocales,
        home: Scaffold(
          body: Builder(
            builder: (context) => MossReplyActivity(
              label: mossActivityLabel(context, state),
              child: Builder(
                builder: (context) =>
                    MossReplyActivity.placeholder(context, Colors.white)!,
              ),
            ),
          ),
        ),
      ),
    );
    await show(
      core.InputProcessingState.processing(message: 'moss_submitting'),
    );
    expect(find.text('正在发送…'), findsOneWidget);
    await show(
      core.InputProcessingState.executingTool(
        toolName: 'manage_moss_schedules',
      ),
    );
    expect(find.text('正在确认任务状态…'), findsOneWidget);
    expect(find.textContaining('manage_moss_schedules'), findsNothing);
    await show(
      core.InputProcessingState.executingTool(toolName: 'private_tool'),
    );
    expect(find.text('正在执行，等待结果…'), findsOneWidget);
    expect(find.textContaining('private_tool'), findsNothing);
    await show(
      core.InputProcessingState.processingToolResult(toolName: 'private_tool'),
    );
    expect(find.text('正在整理结果…'), findsOneWidget);
    expect(find.textContaining('private_tool'), findsNothing);
    await tester.pumpWidget(const SizedBox.shrink());
  });

  testWidgets('offline work stays on its worker without blocking local chat', (
    tester,
  ) async {
    final bridge = _TaskBridge()..online = false;
    await tester.pumpWidget(
      MaterialApp(
        locale: const Locale('zh'),
        localizationsDelegates: AppLocalizations.localizationsDelegates,
        supportedLocales: AppLocalizations.supportedLocales,
        home: Scaffold(
          body: MossScheduleDialog(clients: GeneratedCoreProxyClients(bridge)),
        ),
      ),
    );
    await tester.pumpAndSettle();
    expect(find.textContaining('定时设备离线'), findsOneWidget);
    expect(bridge.commands.single['kind'], 'overview');
    expect(find.text('已同步的阶段结果'), findsOneWidget);
    expect(find.text('继续执行'), findsNothing);
    bridge.online = true;
    await tester.tap(find.byIcon(Icons.refresh));
    await tester.pumpAndSettle();
    expect(bridge.commands.last['kind'], 'list');
    expect(find.textContaining('定时设备离线'), findsNothing);
    await tester.pumpWidget(const SizedBox.shrink());
  });

  testWidgets(
    'a revision goes to the original task device and carries the observed version',
    (tester) async {
      final bridge = _TaskBridge()
        ..owner = 'desk'
        ..online = false
        ..id = 'report'
        ..status = 'completed';
      await tester.pumpWidget(
        MaterialApp(
          locale: const Locale('zh'),
          localizationsDelegates: AppLocalizations.localizationsDelegates,
          supportedLocales: AppLocalizations.supportedLocales,
          home: Scaffold(
            body: MossScheduleDialog(
              clients: GeneratedCoreProxyClients(bridge),
            ),
          ),
        ),
      );
      await tester.pumpAndSettle();
      await tester.ensureVisible(find.text('修订结果'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('修订结果'));
      await tester.pumpAndSettle();
      await tester.enterText(find.byType(EditableText), '补充比较依据');
      await tester.pump();
      await tester.tap(find.text('确认并继续'));
      await tester.pumpAndSettle();
      expect(bridge.targets.last, 'desk');
      expect(bridge.commands.last, {
        'kind': 'revise',
        'id': 'report',
        'chatModel': {'providerId': 'current', 'modelId': 'test'},
        'dueAt': 123456,
        'revision': 'v1',
        'text': '补充比较依据',
      });
      expect(find.text('修订结果'), findsNothing);
      await tester.pumpWidget(const SizedBox.shrink());
    },
  );

  testWidgets(
    'approval is bound to the operation and version actually reviewed',
    (tester) async {
      final bridge = _TaskBridge()
        ..owner = 'desk'
        ..online = false
        ..id = 'report'
        ..status = 'waiting_approval';
      await tester.pumpWidget(
        MaterialApp(
          locale: const Locale('zh'),
          localizationsDelegates: AppLocalizations.localizationsDelegates,
          supportedLocales: AppLocalizations.supportedLocales,
          home: Scaffold(
            body: MossScheduleDialog(
              clients: GeneratedCoreProxyClients(bridge),
            ),
          ),
        ),
      );
      await tester.pumpAndSettle();
      expect(find.textContaining('report.md'), findsNothing);
      await tester.ensureVisible(find.text('查看并审批'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('查看并审批'));
      await tester.pumpAndSettle();
      expect(find.textContaining('report.md'), findsOneWidget);
      await tester.tap(find.text('允许一次'));
      await tester.pumpAndSettle();
      expect(bridge.commands.last, {
        'kind': 'decide',
        'id': 'report',
        'dueAt': 123456,
        'revision': 'v1',
        'requestId': 'request-1',
        'allow': true,
      });
      expect(bridge.targets.last, 'desk');
      expect(find.text('查看并审批'), findsNothing);
      await tester.pumpWidget(const SizedBox.shrink());
    },
  );

  testWidgets(
    'Moss starts and cancels local work while the schedule device is offline',
    (tester) async {
      final bridge = _TaskBridge()..online = false;
      await tester.pumpWidget(
        MaterialApp(
          locale: const Locale('zh'),
          localizationsDelegates: AppLocalizations.localizationsDelegates,
          supportedLocales: AppLocalizations.supportedLocales,
          home: Scaffold(
            body: MossScheduleDialog(
              clients: GeneratedCoreProxyClients(bridge),
            ),
          ),
        ),
      );
      await tester.pumpAndSettle();
      await tester.tap(find.text('新建任务'));
      await tester.pumpAndSettle();
      await tester.enterText(find.byType(TextFormField).first, '整理报告');
      await tester.enterText(find.byType(TextFormField).at(1), '整理昨天的报告');
      expect(find.byType(DropdownButtonFormField<String>), findsNothing);
      expect(find.text('委派给外部 Agent…'), findsOneWidget);
      expect(find.byType(TextFormField), findsNWidgets(2));
      await tester.tap(find.text('开始执行'));
      await tester.pumpAndSettle();
      expect(bridge.targets.last, 'phone');
      expect(bridge.commands.last, {
        'kind': 'run_now',
        'id': bridge.id,
        'title': '整理报告',
        'instruction': '整理昨天的报告',
      });
      expect(find.text('排队中'), findsOneWidget);
      await tester.pump(const Duration(seconds: 2));
      await tester.pumpAndSettle();
      expect(find.textContaining('执行中 · 1:05 · 已执行 2 步'), findsOneWidget);
      await tester.ensureVisible(find.text('取消本次'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('取消本次'));
      await tester.pumpAndSettle();
      expect(bridge.targets.last, 'phone');
      expect(bridge.commands.last, {
        'kind': 'cancel',
        'id': bridge.id,
        'dueAt': 123456,
      });
      expect(find.textContaining('正在取消'), findsOneWidget);
      await tester.pump(const Duration(seconds: 2));
      await tester.pumpAndSettle();
      expect(find.textContaining('已取消'), findsOneWidget);
      expect(find.text('取消本次'), findsNothing);
      final count = bridge.commands.length;
      await tester.pump(const Duration(seconds: 3));
      expect(bridge.commands, hasLength(count));
      expect(tester.takeException(), isNull);
      await tester.pumpWidget(const SizedBox.shrink());
    },
  );

  testWidgets(
    '320px · device actions fit and a failed cancel preserves the occurrence',
    (tester) async {
      final bridge = _TaskBridge()
        ..owner = 'phone'
        ..online = false
        ..id = 'local-run'
        ..status = 'running'
        ..rejectCancel = true
        ..deskName = '客厅的 Windows 工作站 · A-very-long-display-name';
      await _narrowTasks(tester, bridge);
      await tester.tap(find.text('设备与执行设置'));
      await tester.pumpAndSettle();
      final settings = find.byKey(const ValueKey(('moss-policy', 'desk')));
      await tester.ensureVisible(settings);
      await tester.pumpAndSettle();
      expect(settings.hitTestable(), findsOneWidget);
      expect(tester.takeException(), isNull);
      final cancel = find.text('取消本次');
      await tester.ensureVisible(cancel);
      await tester.pumpAndSettle();
      await tester.tap(cancel);
      await tester.pumpAndSettle();
      expect(bridge.commands.last, {
        'kind': 'cancel',
        'id': 'local-run',
        'dueAt': 123456,
      });
      expect(bridge.targets.last, 'phone');
      await tester.pump(const Duration(seconds: 2));
      await tester.pumpAndSettle();
      expect(find.textContaining('取消未确认'), findsOneWidget);
      expect(
        bridge.commands.where((row) => row['kind'] == 'cancel'),
        hasLength(1),
      );
      bridge.rejectCancel = false;
      await tester.ensureVisible(cancel);
      await tester.pumpAndSettle();
      await tester.tap(cancel);
      await tester.pumpAndSettle();
      expect(find.textContaining('正在取消'), findsOneWidget);
      expect(find.textContaining('取消未确认'), findsNothing);
      expect(cancel, findsNothing);
      await tester.pump(const Duration(seconds: 2));
      await tester.pumpAndSettle();
      expect(find.textContaining('已取消'), findsOneWidget);
      expect(tester.takeException(), isNull);
      await tester.pumpWidget(const SizedBox.shrink());
    },
  );

  testWidgets(
    '320px · completed and cancelled runs never present an old wait as current',
    (tester) async {
      final bridge = _TaskBridge()..online = false;
      final old = {
        'stage': '等待用户补充地点',
        'result': '地点尚未确定',
        'question': '活动在哪里？',
        'snapshot': true,
        'online': false,
      };
      bridge.overview = [
        {
          ..._panelTask('server', 'venue', 'completed'),
          ...old,
          'summary': '青石展厅',
          'milestones': ['历史记录：曾询问地点'],
        },
        {..._panelTask('server', 'cancelled', 'cancelled'), ...old},
      ];
      await _narrowTasks(tester, bridge);
      await tester.drag(find.byType(ListView), const Offset(0, -405));
      await tester.pumpAndSettle();
      expect(find.text('青石展厅'), findsOneWidget);
      expect(find.text('等待用户补充地点'), findsNothing);
      expect(find.text('地点尚未确定'), findsNothing);
      expect(find.text('活动在哪里？'), findsNothing);
      expect(find.text('阶段记录'), findsOneWidget);
      await tester.ensureVisible(find.text('阶段记录'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('阶段记录'));
      await tester.pumpAndSettle();
      expect(find.text('历史记录：曾询问地点'), findsOneWidget);
      expect(tester.takeException(), isNull);
      await tester.pumpWidget(const SizedBox.shrink());
    },
  );

  testWidgets(
    'a completed occurrence and its paused schedule have separate state labels',
    (tester) async {
      final bridge = _TaskBridge()
        ..online = false
        ..overview = [
          {
            ..._panelTask('phone', 'Daily', 'completed'),
            'background': false,
            'nextRunAt': 991122,
            'enabled': false,
          },
        ];
      await _narrowTasks(tester, bridge);
      expect(find.text('已完成'), findsOneWidget);
      expect(find.text('定时已暂停'), findsOneWidget);
      expect(find.textContaining('下次执行'), findsNothing);
      expect(tester.takeException(), isNull);
      await tester.pumpWidget(const SizedBox.shrink());
    },
  );

  testWidgets(
    'timeline orders runs by execution time and filters attention without edits',
    (tester) async {
      final bridge = _TaskBridge()
        ..online = false
        ..overview = [
          _panelTask('phone', 'Earlier', 'completed'),
          _panelTask('phone', 'Later', 'waiting_user')..['dueAt'] = 987654,
        ];
      await _narrowTasks(tester, bridge);
      await tester.drag(find.byType(ListView), const Offset(0, -360));
      await tester.pumpAndSettle();
      expect(tester.getTopLeft(find.text('Later')).dy,
          lessThan(tester.getTopLeft(find.text('Earlier')).dy));
      await tester.drag(find.byType(ListView), const Offset(0, 510));
      await tester.pumpAndSettle();
      await tester.tap(find.byKey(const ValueKey('moss-task-filter-2')));
      await tester.pumpAndSettle();
      expect(find.text('Earlier'), findsNothing);
      expect(find.text('Later'), findsOneWidget);
      expect(bridge.commands.every((c) => c['kind'] == 'overview'), isTrue);
      expect(tester.takeException(), isNull);
      await tester.pumpWidget(const SizedBox.shrink());
    },
  );

  testWidgets(
    '320px · deduplicate exact runs and rebuild only the changed task',
    (tester) async {
      final bridge = _TaskBridge()..online = false;
      final active = _panelTask('phone', 'active', 'running');
      final stable = _panelTask('phone', 'stable', 'completed');
      final remote = _panelTask('server', 'stable', 'completed')
        ..['title'] = '同名远端'
        ..['snapshot'] = true
        ..['online'] = false;
      bridge.overview = [
        active,
        {...active},
        stable,
        remote,
        {...remote},
        {...stable, 'title': '过期快照', 'snapshot': true},
      ];
      await _narrowTasks(tester, bridge);
      expect(find.text('active'), findsOneWidget);
      expect(find.text('stable', skipOffstage: false), findsOneWidget);
      expect(find.text('同名远端', skipOffstage: false), findsOneWidget);
      expect(find.text('过期快照', skipOffstage: false), findsNothing);
      final header = tester.widget<Text>(find.text('后台与定时任务'));
      final stableText = tester.widget<Text>(find.text('stable', skipOffstage: false));
      final activeText = tester.widget<Text>(find.text('active'));
      await tester.pump(const Duration(seconds: 2));
      await tester.pumpAndSettle();
      expect(tester.widget<Text>(find.text('active')), same(activeText));
      bridge.overview = [
        {...active, 'completedSteps': 5},
        stable,
        remote,
      ];
      await tester.pump(const Duration(seconds: 2));
      await tester.pumpAndSettle();
      expect(find.textContaining('已执行 5 步'), findsOneWidget);
      expect(tester.widget<Text>(find.text('stable', skipOffstage: false)), same(stableText));
      expect(tester.widget<Text>(find.text('后台与定时任务')), same(header));
      expect(tester.takeException(), isNull);
      await tester.pumpWidget(const SizedBox.shrink());
    },
  );

  testWidgets('320px · slow worker refresh cannot hide or undo cancellation', (
    tester,
  ) async {
    final bridge = _TaskBridge()
      ..owner = 'desk'
      ..online = false
      ..id = 'remote-run'
      ..status = 'running';
    await _narrowTasks(tester, bridge);
    final gate = Completer<void>();
    bridge.listGate = gate;
    await tester.pump(const Duration(seconds: 2));
    await tester.pump();
    expect(bridge.commands.last['kind'], 'list');
    expect(find.textContaining('同步快照'), findsNothing);
    final cancel = find.text('取消本次');
    await tester.ensureVisible(cancel);
    await tester.pumpAndSettle();
    await tester.tap(cancel);
    await tester.pump();
    await tester.pump();
    expect(bridge.targets.last, 'desk');
    expect(bridge.commands.last, {
      'kind': 'cancel',
      'id': 'remote-run',
      'dueAt': 123456,
    });
    gate.complete();
    await tester.pumpAndSettle();
    expect(find.textContaining('正在取消'), findsOneWidget);
    expect(cancel, findsNothing);
    expect(tester.takeException(), isNull);
    await tester.pumpWidget(const SizedBox.shrink());
  });

  testWidgets(
    '320px · full answer is read once from its worker and is selectable',
    (tester) async {
      final bridge = _TaskBridge()
        ..owner = 'desk'
        ..online = false
        ..id = 'report'
        ..status = 'completed'
        ..longAnswer = true;
      await _narrowTasks(tester, bridge);
      final open = find.text('打开完整答复');
      await tester.ensureVisible(open);
      await tester.pumpAndSettle();
      await tester.tap(open);
      await tester.pumpAndSettle();
      expect(bridge.targets.last, 'desk');
      expect(bridge.commands.last, {
        'kind': 'full_answer',
        'id': 'report',
        'dueAt': 123456,
        'revision': 'v1',
      });
      expect(find.text(_answerText), findsOneWidget);
      expect(
        bridge.commands.where((row) => row['kind'] == 'full_answer'),
        hasLength(1),
      );
      expect(tester.takeException(), isNull);
      await tester.pumpWidget(const SizedBox.shrink());
    },
  );

  testWidgets('320px · stale answer is discarded while another task advances', (
    tester,
  ) async {
    final bridge = _TaskBridge()..online = false;
    final finished = _panelTask('phone', 'report', 'completed')
      ..['hasFullAnswer'] = true;
    final pending = _panelTask('phone', 'other', 'running');
    final gate = Completer<void>();
    bridge
      ..answerGate = gate
      ..overview = [finished, pending];
    await _narrowTasks(tester, bridge);
    await tester.drag(find.byType(ListView), const Offset(0, -410));
    await tester.pumpAndSettle();
    final open = find.text('打开完整答复');
    await tester.ensureVisible(open);
    await tester.pumpAndSettle();
    await tester.tap(open);
    await tester.pump();
    expect(bridge.commands.last['kind'], 'full_answer');
    bridge.overview = [
      {...finished, 'revision': 'v2'},
      pending,
    ];
    await tester.pump(const Duration(seconds: 2));
    gate.complete();
    await tester.pumpAndSettle();
    expect(find.textContaining('任务快照已变化'), findsOneWidget);
    expect(find.text(_answerText), findsNothing);
    expect(tester.takeException(), isNull);
    await tester.pumpWidget(const SizedBox.shrink());
  });

  testWidgets(
    '320px · full answer errors show the worker message without diagnostics',
    (tester) async {
      final bridge = _TaskBridge()
        ..online = false
        ..failAnswer = true
        ..overview = [
          {
            ..._panelTask('phone', 'report', 'completed'),
            'hasFullAnswer': true,
          },
        ];
      await _narrowTasks(tester, bridge);
      final open = find.text('打开完整答复');
      await tester.ensureVisible(open);
      await tester.pumpAndSettle();
      await tester.tap(open);
      await tester.pumpAndSettle();
      expect(find.text('任务版本已经变化'), findsOneWidget);
      expect(find.textContaining('private-path'), findsNothing);
      expect(find.text(_answerText), findsNothing);
      expect(tester.takeException(), isNull);
      await tester.pumpWidget(const SizedBox.shrink());
    },
  );

  testWidgets(
    '320px · failed tasks retain one reason and never offer stale answers',
    (tester) async {
      final bridge = _TaskBridge()
        ..online = false
        ..overview = [
          {
            ..._panelTask('phone', '失败任务', 'failed'),
            'hasFullAnswer': true,
            'summary': '没有目标设备的执行权限',
            'failure': {'reason': '没有目标设备的执行权限', 'retryable': false},
          },
          {
            ..._panelTask('phone', '缺少版本', 'completed'),
            'hasFullAnswer': true,
            'revision': ' ',
          },
        ];
      await _narrowTasks(tester, bridge);
      expect(find.textContaining('没有目标设备的执行权限'), findsOneWidget);
      expect(find.text('请先修正问题'), findsOneWidget);
      expect(find.text('打开完整答复'), findsNothing);
      expect(find.text('取消本次'), findsNothing);
      expect(tester.takeException(), isNull);
      await tester.pumpWidget(const SizedBox.shrink());
    },
  );
}

final _answerText = List.filled(80, '完整答复保留所有段落').join('\n');

Map<String, Object?> _panelTask(String worker, String name, String status) => {
  'worker': worker,
  'id': name,
  'title': name,
  'status': status,
  'background': true,
  'dueAt': 123456,
  'revision': 'v1',
};

Future<void> _narrowTasks(WidgetTester tester, _TaskBridge bridge) async {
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

class _TaskBridge extends Fake implements OperitRuntimeBridge {
  bool online = true;
  bool rejectCancel = false;
  bool longAnswer = false;
  bool failAnswer = false;
  String deskName = 'Desktop';
  Completer<void>? answerGate;
  Completer<void>? listGate;
  List<Map<String, Object?>>? overview;
  final commands = <Map<String, Object?>>[];
  final targets = <String>[];
  String owner = 'server';
  String? id;
  String? status;

  @override
  Future<Uint8List> callBytes(CoreCallRequest request) async {
    if (request.methodName == 'chatModelBinding') {
      return encodeCoreLink({'Ok': {'providerId': 'current', 'modelId': 'test'}});
    }
    if (request.methodName == 'localNodeId') {
      return encodeCoreLink({'Ok': 'phone'});
    }
    final args = request.args as Map;
    if (request.methodName == 'bindingRouteStatus') {
      expect(args['key'], 'moss-main');
      return encodeCoreLink({
        'Ok': {
          'ownerNodeId': 'server',
          'ownerPlatform': 'linux',
          'ownerIsLocal': false,
          'ownerReachable': online,
          'activeNodeId': 'phone',
          'activeIsLocal': true,
          'generation': 2,
        },
      });
    }
    expect(request.target, 'core/chatRuntimeHolderMain');
    expect(request.methodName, 'manageMossSchedules');
    final command = Map<String, Object?>.from(args['command'] as Map);
    commands.add(command);
    targets.add(args['targetNodeId'] as String);
    switch (command['kind']) {
      case 'overview':
        expect(targets.last, 'phone');
        if (owner == 'phone') _advance();
        return encodeCoreLink({
          'Ok': {
            'devices': [
              {
                'nodeId': 'phone',
                'name': 'Phone',
                'platform': 'android',
                'online': true,
                'canExecute': true,
                'local': true,
              },
              {
                'nodeId': 'server',
                'name': 'Server',
                'platform': 'linux',
                'online': online,
                'canExecute': true,
                'local': false,
              },
              {
                'nodeId': 'desk',
                'name': deskName,
                'platform': 'windows',
                'online': true,
                'canExecute': true,
                'local': false,
              },
            ],
            'tasks':
                overview ??
                [
                  if (owner != 'phone')
                    {
                      'id': id ?? 'report',
                      'worker': owner,
                      'title': '服务器报告',
                      'background': true,
                      'status': status ?? 'paused',
                      'dueAt': 123456,
                      'online': owner == 'desk' || online,
                      'revision': 'v1',
                      'snapshot': true,
                      'result': '已同步的阶段结果',
                    }
                  else
                    _task(),
                ],
          },
        });
      case 'revise':
      case 'decide':
        expect(targets.last, owner);
        status = 'resuming';
      case 'full_answer':
        if (failAnswer) {
          return encodeCoreLink({
            'Err': {
              'code': 'STALE_REVISION',
              'message': '任务版本已经变化',
              'location': {'file': 'private-path', 'line': 1, 'column': 1},
            },
          });
        }
        await answerGate?.future;
        return encodeCoreLink({
          'Ok': {'text': _answerText},
        });
      case 'review':
        expect(targets.last, owner);
        expect(command['requestId'], 'request-1');
        expect(command['revision'], 'v1');
        return encodeCoreLink({
          'Ok': {
            'name': 'write_file',
            'parameters': {'path': 'report.md'},
          },
        });
      case 'run_now':
        owner = targets.last;
        id = command['id'] as String;
        status = 'queued';
      case 'cancel':
        if (rejectCancel) {
          return encodeCoreLink({
            'Err': {'code': 'CANCEL_FAILED', 'message': '取消未确认'},
          });
        }
        status = 'cancelling';
      case 'list':
        expect(targets.last, owner);
        _advance();
        if (listGate case final gate?) {
          final beforeCancel = _task();
          await gate.future;
          return encodeCoreLink({
            'Ok': [beforeCancel],
          });
        }
      default:
        throw StateError('Unexpected task command');
    }
    return encodeCoreLink({
      'Ok': [if (id != null) _task()],
    });
  }

  void _advance() {
    if (status == 'queued') status = 'running';
    if (status == 'cancelling') status = 'cancelled';
  }

  Map<String, Object?> _task() => {
    'id': id,
    'worker': owner,
    'title': '整理报告',
    'background': true,
    'status': status,
    'canRevise': status == 'completed',
    'hasFullAnswer': longAnswer,
    'revision': 'v1',
    if (status == 'waiting_approval') 'requestId': 'request-1',
    'dueAt': 123456,
    'elapsedMs': status == 'queued' ? null : 65000,
    'completedSteps': status == 'queued' ? 0 : 2,
  };
}
