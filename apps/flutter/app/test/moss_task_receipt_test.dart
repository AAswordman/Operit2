import 'dart:async';
import 'dart:typed_data';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:operit2/core/bridge/OperitRuntimeBridge.dart';
import 'package:operit2/core/link/CoreLinkCodec.dart';
import 'package:operit2/core/link/CoreLinkProtocol.dart';
import 'package:operit2/core/proxy/generated/CoreProxyClients.g.dart';
import 'package:operit2/core/proxy/generated/CoreProxyModels.g.dart';
import 'package:operit2/l10n/generated/app_localizations.dart';
import 'package:operit2/ui/features/moss/MossArtifacts.dart';
import 'package:operit2/ui/features/moss/MossAskPanel.dart';
import 'package:operit2/ui/features/moss/MossConversation.dart';
import 'package:operit2/ui/features/moss/MossReceiptLink.dart';
import 'package:operit2/ui/features/moss/MossReplyActivity.dart';
import 'package:operit2/ui/features/moss/MossScheduleDialog.dart';
import 'package:operit2/ui/features/moss/MossSidebar.dart';
import 'package:operit2/ui/features/moss/MossTaskGlyph.dart';
import 'package:operit2/ui/features/moss/MossTaskReceipt.dart';

void main() {
  testWidgets('ASK belongs to its reply and clears only after confirmation', (tester) async {
    final bridge = _ReceiptBridge();
    addTearDown(bridge.events.close);
    final first = {
      ..._row('waiting_user', worker: 'local'),
      'title': '第一项', 'revision': 'r1', 'requestId': 'ask-1',
      'question': '填写项目名称',
    };
    final second = {
      ..._row('waiting_login', worker: 'local', dueAt: 234),
      'title': '第二项', 'revision': 'r2', 'requestId': 'ask-2',
      'question': '请完成登录',
    };
    bridge.live = [first, second];
    final original = _message(parts: [_text('原始提问')], extra: {
      'host.moss.receipt': first,
    });
    final oldNotice = _message(timestamp: 109, receipt: false, parts: [_text('已失效的通知')], extra: {
      'host.moss.intervention': {
        ...second, 'taskId': 'report', 'requestId': 'ask-old',
      },
    });
    final notice = _message(timestamp: 110, receipt: false, parts: [_text('后台追问')], extra: {
      'host.moss.intervention': {...second, 'taskId': 'report'},
    });
    await tester.pumpWidget(_transcript(bridge, [original, oldNotice, notice]));
    bridge.events.add([first, second]);
    await tester.pumpAndSettle();
    final forms = find.byType(MossAskPanel);
    expect(forms, findsNWidgets(2));
    expect(find.byType(Dialog), findsNothing);
    expect(tester.getTopLeft(forms.first).dy, greaterThan(tester.getTopLeft(find.text('原始提问')).dy));
    expect(tester.getTopLeft(forms.last).dy, greaterThan(tester.getTopLeft(find.text('后台追问')).dy));
    expect(bridge.watches, 1);
    expect(bridge.calls, ['ask_view', 'ask_view']);

    await tester.enterText(find.byType(EditableText), 'Operit2');
    await tester.pumpAndSettle();
    final confirm = find.text('确认并继续');
    await tester.ensureVisible(confirm);
    await tester.tap(confirm);
    await tester.pumpAndSettle();
    expect(find.text('未确认送达，请核对任务状态。'), findsOneWidget);
    expect(tester.widget<EditableText>(find.byType(EditableText)).controller.text, 'Operit2');

    bridge.askReply = [
      {...first, 'snapshot': false, 'revision': 'r3', 'requestId': null, 'status': 'resuming'},
    ];
    await tester.ensureVisible(confirm);
    await tester.tap(confirm);
    await tester.pumpAndSettle();
    expect(forms, findsOneWidget);
    expect(find.text('请完成登录'), findsOneWidget);
    expect(find.byType(EditableText), findsNothing);
    expect(find.text('原始提问'), findsOneWidget);
    expect(bridge.lastAskReply, containsPair('text', 'Operit2'));
    expect(bridge.lastAskReply, containsPair('requestId', 'ask-1'));
    bridge.events.add([
      {...first, 'revision': 'r3', 'requestId': null, 'status': 'resuming'},
      {...second, 'revision': 'r4', 'requestId': null, 'status': 'cancelled'},
    ]);
    await tester.pumpAndSettle();
    expect(forms, findsNothing);
    await tester.pumpWidget(const SizedBox.shrink());
  });

  test('activity is scoped to live occurrences and prioritizes human decisions', () {
    final rows = mossActivities([
      {..._row('running'), 'updatedAt': 91, 'title': 'Compile'},
      {..._row('waiting_login', worker: 'desk'), 'title': 'Sign in', 'updatedAt': 80},
      {..._row('completed', dueAt: 135), 'title': 'Finished'},
      {..._row('waiting_approval', dueAt: 136), 'snapshot': false},
      {..._row('running', dueAt: 137), 'title': 'Duplicate'},
      _row('running', dueAt: 137),
      {..._row('waiting_user', dueAt: 138), 'title': 'server'},
    ]);
    expect(rows.map((i) => i.title), ['Sign in', '', 'Compile']);
    expect(rows.first.run.worker, 'desk');
    expect(rows.last.needsUser, isFalse);
    expect(rows.toString(), isNot(contains('内部结果')));
  });

  test('aggregate the plan until a specific step needs a person', () {
    final plan = {..._row('running'), 'plan': true};
    final step = {
      ..._row('running', worker: 'desk'), 'id': 'step',
      'group': {'coordinator': 'server', 'planId': 'report'}
    };
    expect(mossActivities([plan, step]).single.run.id, 'report');
    expect(mossActivities([plan, {...step, 'status': 'waiting_approval'}]).single.run.id, 'step');
  });

  testWidgets('compact activities expose decisions, progress and same-minute runs', (tester) async {
    final bridge = _ReceiptBridge();
    addTearDown(bridge.events.close);
    await tester.pumpWidget(
      MaterialApp(
        theme: ThemeData(materialTapTargetSize: MaterialTapTargetSize.shrinkWrap),
        locale: const Locale('zh'),
        localizationsDelegates: AppLocalizations.localizationsDelegates,
        supportedLocales: AppLocalizations.supportedLocales,
        home: Scaffold(
          body: SizedBox(
            width: 200,
            child: MossSidebarContent(
              clients: GeneratedCoreProxyClients(bridge),
              onOpenMainConversation: () {},
            ),
          ),
        ),
      ),
    );
    await tester.pumpAndSettle();
    final rows = [
      {..._row('waiting_approval', dueAt: 100), 'title': '共享文件'},
      {..._row('running', dueAt: 200, steps: 6), 'title': '对话续办'},
      {..._row('running', dueAt: 300, steps: 8), 'title': '对话续办'},
      {
        ..._row('running', dueAt: 400, steps: 1),
        'plan': true,
        'steps': [{}, {}, {}],
        'title': '整理行程',
      },
      {..._row('queued', dueAt: 50), 'title': '明日天气'},
    ];
    bridge.events.add(rows);
    await tester.pumpAndSettle();
    expect(bridge.watches, 1);
    expect(bridge.calls, isEmpty);
    expect(find.byType(MossTaskGlyph), findsNWidgets(4));
    expect(find.text('待审批'), findsOneWidget);
    expect(find.text('1/3'), findsOneWidget);
    expect(find.text('6 步'), findsOneWidget);
    expect(find.textContaining('· 1  对话续办'), findsOneWidget);
    expect(find.textContaining('· 2  对话续办'), findsOneWidget);
    expect(find.text('明日天气'), findsNothing);
    expect(find.textContaining('内部结果'), findsNothing);
    final first = tester.getCenter(find.text('共享文件'));
    final next = tester.getCenter(find.text('整理行程'));
    expect(next.dy - first.dy, closeTo(32, .1));
    await tester.tap(find.text('+1'));
    await tester.pumpAndSettle();
    expect(find.text('明日天气'), findsOneWidget);
    bridge.events.add([
      ...rows.take(1),
      {...rows[1], 'completedSteps': 7},
      ...rows.skip(2),
    ]);
    await tester.pumpAndSettle();
    expect(find.text('7 步'), findsOneWidget);
    expect(find.text('6 步'), findsNothing);
    expect(find.text('明日天气'), findsOneWidget);
    expect(tester.takeException(), isNull);
    await tester.pumpWidget(const SizedBox.shrink());
  });

  testWidgets('a handoff opens a bounded panel with the request above progress', (tester) async {
    const request = '调研 GitHub 上的记忆系统';
    final task = {
      ..._row('running', worker: 'local', steps: 22),
      'id': 'turn-100',
      'title': '对话续办',
      'elapsedMs': 317000,
    };
    final bridge = _ReceiptBridge()
      ..overview = [
        {...task, 'snapshot': false, 'instruction': request, 'revision': 'r1'},
      ];
    addTearDown(bridge.events.close);
    await tester.pumpWidget(
      MaterialApp(
        locale: const Locale('zh'),
        localizationsDelegates: AppLocalizations.localizationsDelegates,
        supportedLocales: AppLocalizations.supportedLocales,
        home: Scaffold(
          body: MossSidebarContent(
            clients: GeneratedCoreProxyClients(bridge),
            onOpenMainConversation: () {},
          ),
        ),
      ),
    );
    await tester.pumpAndSettle();
    bridge.events.add([task]);
    await tester.pumpAndSettle();
    expect(find.text(request), findsNothing);
    await tester.tap(find.text('对话续办'));
    await tester.pumpAndSettle();
    final panel = find.byKey(const ValueKey('moss-task-detail-panel'));
    expect(tester.getSize(panel).width, 448);
    expect(tester.getSize(panel).height, lessThan(400));
    final status = find.text('执行中 · 5:17 · 已执行 22 步');
    expect(tester.getTopLeft(find.text(request)).dy, lessThan(tester.getTopLeft(status).dy));
    expect(find.text('追加要求').hitTestable(), findsOneWidget);
    tester.view.devicePixelRatio = 1;
    tester.view.physicalSize = const Size(320, 520);
    addTearDown(tester.view.resetDevicePixelRatio);
    addTearDown(tester.view.resetPhysicalSize);
    await tester.pumpAndSettle();
    expect(MediaQuery.sizeOf(tester.element(panel)), const Size(320, 520));
    expect(tester.getSize(panel).width, 304);
    expect(tester.getBottomLeft(panel).dy, closeTo(512, .1));
    expect(find.text('取消本次').hitTestable(), findsOneWidget);
    await tester.tap(find.byIcon(Icons.close_rounded));
    await tester.pumpAndSettle();
    expect(panel, findsNothing);
    expect(find.text('22 步'), findsOneWidget);
    expect(tester.takeException(), isNull);
    await tester.pumpWidget(const SizedBox.shrink());
  });

  testWidgets('navigation shares one receipt watch and clears stale status', (tester) async {
    final bridge = _ReceiptBridge();
    addTearDown(bridge.events.close);
    final feed = MossActivityFeed.of(GeneratedCoreProxyClients(bridge));
    var updates = 0;
    void observe() => updates++;
    feed.addListener(observe);
    await tester.pumpWidget(_transcript(bridge, [_native()]));
    bridge.events.add([_row('waiting_user')]);
    await tester.pump();
    expect(bridge.watches, 1);
    expect(feed.pending, 1);
    bridge.events.add([{..._row('waiting_user'), 'result': 'new text'}]);
    await tester.pump();
    expect(updates, 1);
    await tester.pumpWidget(const SizedBox.shrink());
    expect(bridge.events.hasListener, isTrue);
    bridge.events.addError(StateError('offline'));
    await tester.pump();
    expect(feed.items, isEmpty);
    expect(feed.failed, isTrue);
    feed.removeListener(observe);
    expect(bridge.events.hasListener, isFalse);
    expect(bridge.calls, isEmpty);
  });

  testWidgets('native receipt follows a later delivery across local sends', (
    tester,
  ) async {
    final bridge = _ReceiptBridge();
    addTearDown(bridge.events.close);
    final jumps = <int>[];
    final initial = _native();
    final later = _message(
      sender: 'user',
      timestamp: 150,
      parts: [_text('独立话题')],
    );
    final answer = _message(
      timestamp: 180,
      receipt: false,
      parts: [_text('D18-OK')],
    );
    await tester.pumpWidget(
      _transcript(bridge, [initial, later, answer], onView: jumps.add),
    );
    expect(find.textContaining('已安排'), findsOneWidget);
    expect(find.text('查看结果'), findsNothing);
    final delivery = _result();
    await tester.pumpWidget(
      _transcript(bridge, [
        initial,
        later,
        answer,
        delivery,
      ], onView: jumps.add),
    );
    await tester.pumpAndSettle();
    expect(find.text('Linux 后台任务 · 已完成'), findsOneWidget);
    expect(find.textContaining('已安排'), findsNothing);
    expect(find.textContaining('排队中'), findsNothing);
    expect(find.text('独立话题'), findsOneWidget);
    expect(find.text('D18-OK'), findsOneWidget);
    expect(find.text('真实结果'), findsOneWidget);
    expect(find.text('查看结果'), findsOneWidget);
    expect(find.text('打开完整答复'), findsNothing);
    await tester.tap(find.text('查看结果'));
    await tester.pumpAndSettle();
    expect(jumps, [delivery.timestamp]);
    expect(bridge.calls, isEmpty);
    expect(bridge.watches, 1);
    expect(initial.parts.single.content, contains('已安排'));
    expect(
      (initial.pluginExtensions['host.moss.receipt'] as Map)['status'],
      'queued',
    );
    await tester.pumpWidget(const SizedBox.shrink());
  });

  testWidgets('a handoff replaces only the system part and retains evidence', (
    tester,
  ) async {
    final bridge = _ReceiptBridge();
    addTearDown(bridge.events.close);
    const path = '/operitapp/outputs/moss-main/report.md';
    const usage = {'requestIndex': 1, 'reason': 'tool_calls'};
    final original = _message(
      title: '对话续办',
      id: 'turn-100',
      input: 14038,
      parts: [
        _text('模型原文说已转入后台'),
        _text('已转入后台继续处理，可以在任务中查看进度。', index: 4, marker: true),
      ],
      extra: const {
        'host.moss.turn': {
          'status': 'background',
          'worker': 'server',
          'userTimestamp': 123,
        },
        'host.moss.usage': usage,
      },
    );
    final result = _result(
      body: 'G17 Linux',
      change: const {'taskId': 'turn-100'},
      extra: {
        mossArtifactsKey: {
          'items': [
            {
              'worker': 'server',
              'artifactId': mossArtifactId('server', path),
              'version': List.filled(64, 'a').join(),
              'name': 'report.md',
              'path': path,
              'mime': 'text/markdown',
              'bytes': 23,
            },
          ],
        },
      },
    );
    final rendered = <int, ChatMessage>{};
    await tester.pumpWidget(
      _transcript(bridge, [
        original,
        result,
      ], onRender: (m) => rendered[m.timestamp] = m),
    );
    expect(find.textContaining('模型原文说已转入后台'), findsOneWidget);
    expect(find.textContaining('已转入后台继续处理'), findsNothing);
    expect(find.textContaining('对话续办 · 已完成'), findsOneWidget);
    expect(find.text('G17 Linux'), findsOneWidget);
    expect(find.text('查看结果'), findsOneWidget);
    final shown = rendered[100]!;
    expect(shown.inputTokens, 14038);
    expect(shown.pluginExtensions['host.moss.usage'], usage);
    expect(shown.parts.first, same(original.parts.first));
    expect(shown.parts.last.attributes, original.parts.last.attributes);
    expect(original.parts.last.content, contains('已转入后台继续处理'));
    expect(mossArtifactsForMessage(rendered[300]!).items.single.path, path);
    await tester.pumpWidget(const SizedBox.shrink());
  });

  testWidgets('a tool acknowledgement needs a matching dispatch, not prose', (
    tester,
  ) async {
    final bridge = _ReceiptBridge();
    addTearDown(bridge.events.close);
    const text = 'I will post the result here.';
    ChatMessage dispatch(String reason, String callId) => _message(
      parts: [
        const MessagePart(
          partId: 'call',
          sequence: 0,
          kind: MessagePartKind.toolCall,
          content: '',
          toolName: 'manage_moss_schedules',
          toolCallId: 'c',
          attributes: {},
        ),
        MessagePart(
          partId: 'result',
          sequence: 1,
          kind: MessagePartKind.toolResult,
          content: 'private tool output',
          toolName: 'manage_moss_schedules',
          toolCallId: callId,
          attributes: const {'status': 'success'},
        ),
        _text(text, index: 2),
      ],
      extra: {
        'host.moss.turn': {
          'id': 't',
          'userTimestamp': 99,
          'status': 'completed',
        },
        'host.moss.usage': {
          'reason': reason,
          'status': 'COMPLETED',
          'turnId': 't',
          'userTimestamp': 99,
          'unattended': false,
          'firstBodyMs': null,
        },
      },
    );
    await tester.pumpWidget(
      _transcript(bridge, [dispatch('tool_calls', 'c'), _result()]),
    );
    expect(find.text(text), findsNothing);
    expect(find.text('整理报告 · 已完成'), findsOneWidget);
    for (final real in [dispatch('answer', 'c'), dispatch('tool_calls', 'x')]) {
      await tester.pumpWidget(_transcript(bridge, [real, _result()]));
      expect(find.text(text), findsOneWidget);
      expect(find.text('private tool output'), findsNothing);
      expect(find.text('真实结果'), findsOneWidget);
    }
    await tester.pumpWidget(const SizedBox.shrink());
  });

  test(
    'the result index rejects incomplete, unrelated and ambiguous evidence',
    () {
      MossReceiptLink link(List<ChatMessage> results) {
        final rows =
            mossVisibleMessages([_native(), ...results]) as MossReceiptWindow;
        return rows.receiptAt(0)!;
      }

      final before = link([]);
      for (final invalid in [
        {'worker': 'other'},
        {'taskId': 'other'},
        {'dueAt': 124},
        {'dueAt': '123'},
        {'revision': ''},
        {'revision': '  '},
        {'revision': null},
        {'succeeded': 'true'},
        {'failure': 'refused'},
      ]) {
        expect(link([_result(change: invalid)]).resultFor(null), isNull);
      }
      final one = link([_result()]);
      expect(one.sameAs(before), isFalse);
      expect(one.sameAs(link([_result()])), isTrue);
      expect(one.resultFor('r1')?.timestamp, 300);
      expect(one.resultFor('r2'), isNull);
      final conflict = link([_result(), _result(timestamp: 400)]);
      expect(conflict.resultFor('r1'), isNull);
      final revisions = link([
        _result(),
        _result(timestamp: 400, change: const {'revision': 'r2'}),
      ]);
      expect(revisions.resultFor(null), isNull);
      expect(revisions.resultFor('r2')?.timestamp, 400);
      expect(revisions.sameAs(one), isFalse);
    },
  );

  testWidgets('fresh progress, failure and cancellation outrank old delivery', (
    tester,
  ) async {
    final bridge = _ReceiptBridge();
    addTearDown(bridge.events.close);
    final jumps = <int>[];
    await tester.pumpWidget(
      _transcript(bridge, [_native(), _result()], onView: jumps.add),
    );
    for (final state in ['running', 'failed', 'cancelled']) {
      bridge.events.add([
        {..._row(state), 'revision': 'r2'},
      ]);
      await tester.pumpAndSettle();
      expect(find.text('查看结果'), findsNothing);
      expect(find.textContaining('已完成'), findsNothing);
      expect(find.text('真实结果'), findsOneWidget);
      if (state == 'failed') expect(find.textContaining('未完成'), findsOneWidget);
      if (state == 'cancelled') {
        expect(find.textContaining('已取消'), findsOneWidget);
      }
    }
    bridge.events.add([
      {..._row('completed'), 'revision': 'r2'},
    ]);
    await tester.pumpAndSettle();
    expect(find.text('Linux 后台任务 · 已完成'), findsOneWidget);
    await tester.tap(find.text('查看结果'));
    await tester.pumpAndSettle();
    expect(jumps, isEmpty);
    expect(find.byType(MossScheduleDialog), findsOneWidget);
    await tester.pumpWidget(const SizedBox.shrink());
  });

  testWidgets(
    'terminal snapshots can update a receipt outside its result page',
    (tester) async {
      final bridge = _ReceiptBridge();
      addTearDown(bridge.events.close);
      final message = _native(body: 'Old system acknowledgement');
      await tester.pumpWidget(_transcript(bridge, [message]));
      bridge.events.add([
        {..._row('completed'), 'revision': 'r1'},
      ]);
      await tester.pumpAndSettle();
      expect(find.text('Old system acknowledgement'), findsNothing);
      expect(find.text('Linux 后台任务 · 已完成'), findsOneWidget);
      expect(find.text('查看结果'), findsOneWidget);
      expect(find.text('打开完整答复'), findsNothing);
      expect(bridge.calls, isEmpty);
      await tester.pumpWidget(const SizedBox.shrink());
    },
  );

  testWidgets(
    'user, model, failure and cancellation text are not status markers',
    (tester) async {
      final bridge = _ReceiptBridge();
      addTearDown(bridge.events.close);
      const words = '已转入后台继续处理，可以在任务中查看进度。';
      final user = _message(
        sender: 'user',
        timestamp: 75,
        parts: [_text(words)],
      );
      for (final status in ['completed', 'failed', 'cancelled']) {
        final model = _message(
          id: 'turn-100',
          input: 42,
          parts: [_text(words, marker: status != 'completed')],
          extra: {
            'host.moss.turn': {
              'status': status,
              'worker': 'server',
              'userTimestamp': 123,
            },
          },
        );
        await tester.pumpWidget(
          _transcript(bridge, [
            user,
            model,
            _result(change: const {'taskId': 'turn-100'}),
          ]),
        );
        expect(find.text(words), findsNWidgets(2));
        expect(find.text('真实结果'), findsOneWidget);
      }
      await tester.pumpWidget(const SizedBox.shrink());
    },
  );

  testWidgets('a result revision change revalidates the destination', (
    tester,
  ) async {
    final bridge = _ReceiptBridge();
    addTearDown(bridge.events.close);
    final jumps = <int>[];
    await tester.pumpWidget(
      _transcript(bridge, [
        _native(),
        _result(),
        _result(timestamp: 500, change: const {'revision': 'r2'}),
      ], onView: jumps.add),
    );
    expect(find.text('查看结果'), findsNothing);
    for (final revision in ['r1', 'r2']) {
      bridge.events.add([
        {..._row('completed'), 'revision': revision},
      ]);
      await tester.pumpAndSettle();
      await tester.tap(find.text('查看结果'));
    }
    expect(jumps, [300, 500]);
    expect(bridge.calls, isEmpty);
    expect(bridge.watches, 1);
    await tester.pumpWidget(const SizedBox.shrink());
  });

  testWidgets(
    '320px · same-name tasks use trigger times and distinct targets',
    (tester) async {
      tester.view.devicePixelRatio = 1;
      tester.view.physicalSize = const Size(320, 760);
      addTearDown(tester.view.resetDevicePixelRatio);
      addTearDown(tester.view.resetPhysicalSize);
      final bridge = _ReceiptBridge();
      addTearDown(bridge.events.close);
      final jumps = <int>[];
      await tester.pumpWidget(
        _transcript(
          bridge,
          [
            _native(id: 'private-one', body: 'hidden instruction'),
            _native(
              id: 'private-two',
              timestamp: 101,
              body: 'hidden instruction',
            ),
            _result(timestamp: 400, change: const {'taskId': 'private-two'}),
            _result(change: const {'taskId': 'private-one'}),
          ],
          scale: 1.5,
          onView: jumps.add,
        ),
      );
      expect(find.textContaining('Linux 后台任务'), findsNWidgets(2));
      expect(find.textContaining('#1 · 已完成'), findsOneWidget);
      expect(find.textContaining('#2 · 已完成'), findsOneWidget);
      expect(find.textContaining('private-'), findsNothing);
      expect(find.textContaining('hidden instruction'), findsNothing);
      expect(find.textContaining('server'), findsNothing);
      final view = find.text('查看结果');
      expect(view, findsNWidgets(2));
      await tester.tap(view.first);
      await tester.tap(view.last);
      expect(jumps, [300, 400]);
      expect(bridge.watches, 1);
      expect(bridge.calls, isEmpty);
      expect(tester.takeException(), isNull);
      await tester.pumpWidget(const SizedBox.shrink());
    },
  );

  testWidgets(
    'one local watch updates only the matching worker and occurrence',
    (tester) async {
      final bridge = _ReceiptBridge();
      addTearDown(bridge.events.close);
      await tester.pumpWidget(
        _app(bridge, [_message(), _message(worker: 'desk', title: '另一台设备')]),
      );
      expect(bridge.watches, 1);
      expect(find.textContaining('接单时'), findsNWidgets(2));
      bridge.events.add([
        _row('running', steps: 3),
        _row('completed', dueAt: 999),
        _row('failed', worker: 'desk'),
        {..._row('completed'), 'id': 'other'},
        {..._row('cancelled'), 'snapshot': false},
      ]);
      await tester.pumpAndSettle();
      expect(find.textContaining('执行中 · 3 步 · 整理报告'), findsOneWidget);
      expect(find.textContaining('未完成 · 另一台设备'), findsOneWidget);
      expect(find.text('查看结果'), findsNothing);
      bridge.events.add([_row('waiting_approval')]);
      await tester.pumpAndSettle();
      expect(find.textContaining('等你审批'), findsOneWidget);
      expect(find.textContaining('接单时 · 排队中 · 另一台设备'), findsOneWidget);
      expect(bridge.calls, isEmpty);
      await tester.pumpWidget(const SizedBox.shrink());
      expect(bridge.events.hasListener, isFalse);
    },
  );

  testWidgets('completion is a single entry to the existing task panel', (
    tester,
  ) async {
    final bridge = _ReceiptBridge();
    addTearDown(bridge.events.close);
    await tester.pumpWidget(_app(bridge, [_message()]));
    bridge.events.add([_row('completed')]);
    await tester.pumpAndSettle();
    expect(find.text('查看结果'), findsOneWidget);
    expect(find.text('整理报告 · 已完成'), findsOneWidget);
    expect(find.textContaining('排队中'), findsNothing);
    expect(find.textContaining('已有摘要'), findsNothing);
    expect(find.textContaining('内部结果'), findsNothing);
    expect(bridge.calls, isEmpty);
    await tester.tap(find.text('查看结果'));
    await tester.pumpAndSettle();
    expect(find.byType(MossScheduleDialog), findsOneWidget);
    expect(bridge.calls, contains('overview'));
    expect(tester.takeException(), isNull);
    await tester.pumpWidget(const SizedBox.shrink());
  });

  testWidgets(
    'result follows worker, task and due time across refresh and removal',
    (tester) async {
      final bridge = _ReceiptBridge()
        ..devices = [_device('server', '工作站', 'linux')]
        ..overview = [
          {
            ..._row('completed', worker: 'local'),
            'title': '旧定时任务',
            'snapshot': false,
          },
        ]
        ..live = [
          {..._row('running'), 'title': '本次报告', 'summary': '正在处理'},
          {..._row('completed', dueAt: 122), 'title': '上次报告'},
          {..._row('completed'), 'id': 'other', 'title': '另一份报告'},
        ];
      addTearDown(bridge.events.close);
      await tester.pumpWidget(_app(bridge, [_message()]));
      bridge.events.add([_row('completed')]);
      await tester.pumpAndSettle();
      await tester.tap(find.text('查看结果'));
      await tester.pumpAndSettle();
      expect(bridge.listTargets, ['server']);
      expect(find.text('本次报告').hitTestable(), findsOneWidget);
      expect(find.text('正在处理'), findsOneWidget);
      expect(find.text('旧定时任务'), findsNothing);
      expect(find.text('上次报告'), findsNothing);
      expect(find.text('另一份报告'), findsNothing);

      bridge.live[0] = {
        ..._row('completed'),
        'title': '本次报告',
        'summary': '本次结果',
        'revision': 'r2',
      };
      await tester.pump(const Duration(seconds: 2));
      await tester.pumpAndSettle();
      expect(find.text('本次结果'), findsOneWidget);
      expect(find.text('正在处理'), findsNothing);
      expect(find.text('已有摘要'), findsNothing);
      bridge.live.removeAt(0);
      await tester.tap(find.byIcon(Icons.refresh));
      await tester.pumpAndSettle();
      expect(find.textContaining('暂未找到本次执行记录'), findsOneWidget);
      expect(find.text('上次报告'), findsNothing);
      await tester.tap(find.text('查看全部任务'));
      await tester.pumpAndSettle();
      expect(find.text('旧定时任务'), findsOneWidget);
      final timeline = find
          .descendant(
            of: find.byKey(const PageStorageKey('moss-task-timeline')),
            matching: find.byType(Scrollable),
          )
          .first;
      for (final title in ['另一份报告', '上次报告']) {
        await tester.scrollUntilVisible(
          find.text(title),
          180,
          scrollable: timeline,
          maxScrolls: 15,
        );
        await tester.pumpAndSettle();
        expect(find.text(title).hitTestable(), findsOneWidget);
      }
      expect(find.text('本次报告'), findsNothing);
      await tester.pumpWidget(const SizedBox.shrink());
    },
  );

  testWidgets('only duplicate device names get distinguishing ID suffixes', (
    tester,
  ) async {
    final bridge = _ReceiptBridge()
      ..devices = [
        _device('phone-a1234', 'Android', 'android'),
        _device('phone-b1234', 'Android', 'android'),
        _device('desk-1234', '工作站', 'linux'),
      ];
    addTearDown(bridge.events.close);
    await tester.pumpWidget(_app(bridge, [_message()]));
    bridge.events.add([_row('completed')]);
    await tester.pumpAndSettle();
    await tester.tap(find.text('查看结果'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('查看全部任务'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('设备与执行设置'));
    await tester.pumpAndSettle();
    for (final tail in ['a1234', 'b1234']) {
      expect(find.text('Android · android · $tail'), findsOneWidget);
      expect(
        find.byKey(ValueKey(('moss-policy', 'phone-$tail'))),
        findsOneWidget,
      );
    }
    expect(find.text('工作站 · linux'), findsOneWidget);
    expect(find.text('本机'), findsOneWidget);
    expect(tester.takeException(), isNull);
    await tester.pumpWidget(const SizedBox.shrink());
  });

  testWidgets(
    'only a matching completed snapshot authorizes a full answer read',
    (tester) async {
      final bridge = _ReceiptBridge();
      addTearDown(bridge.events.close);
      await tester.pumpWidget(
        _app(bridge, [
          _message(
            extra: {
              'host.moss.receipt': {..._answerRow(), 'title': '整理报告'},
            },
          ),
        ]),
      );
      final open = find.text('打开完整答复');
      expect(open, findsNothing);
      for (final invalid in [
        {'worker': 'other'},
        {'id': 'unrelated'},
        {'dueAt': 124},
        {'status': 'running'},
        {'status': 'failed'},
        {'snapshot': false},
        {'hasFullAnswer': false},
        {'hasFullAnswer': 'true'},
        {'revision': '  '},
        {'revision': null},
      ]) {
        bridge.events.add([
          {..._answerRow(), ...invalid},
        ]);
        await tester.pumpAndSettle();
        expect(open, findsNothing);
      }
      bridge.events.add([_answerRow()]);
      await tester.pumpAndSettle();
      expect(open, findsOneWidget);
      expect(find.text('查看结果'), findsOneWidget);
      expect(bridge.calls, isEmpty);
      await tester.tap(open);
      await tester.pumpAndSettle();
      expect(bridge.calls, ['full_answer']);
      expect(bridge.fullAnswerArgs, {
        'targetNodeId': 'server',
        'command': {
          'kind': 'full_answer',
          'id': 'report',
          'dueAt': 123,
          'revision': 'r1',
        },
      });
      expect(find.byType(SelectableText), findsOneWidget);
      expect(
        tester.widget<SelectableText>(find.byType(SelectableText)).data,
        _fullText,
      );
      expect(find.textContaining('已有摘要'), findsNothing);
      expect(bridge.watches, 1);
      await tester.pumpWidget(const SizedBox.shrink());
      expect(bridge.events.hasListener, isFalse);
    },
  );

  testWidgets(
    'a changed revision invalidates a delayed read without retrying',
    (tester) async {
      final gate = Completer<void>();
      final bridge = _ReceiptBridge()..gate = gate;
      addTearDown(bridge.events.close);
      await tester.pumpWidget(_app(bridge, [_message()]));
      bridge.events.add([_answerRow()]);
      await tester.pumpAndSettle();
      await tester.tap(find.text('打开完整答复'));
      await tester.pump();
      expect(bridge.calls, ['full_answer']);
      bridge.events.add([
        {..._answerRow(), 'revision': 'r2'},
      ]);
      await tester.pump();
      gate.complete();
      await tester.pumpAndSettle();
      expect(find.textContaining('任务快照已变化'), findsOneWidget);
      expect(find.byType(SelectableText), findsNothing);
      expect(bridge.calls, ['full_answer']);
      await tester.pumpWidget(const SizedBox.shrink());
    },
  );

  testWidgets('an invalid reply cannot be displayed as a full answer', (
    tester,
  ) async {
    final bridge = _ReceiptBridge()..answer = {'summary': '不可替代答复'};
    addTearDown(bridge.events.close);
    await tester.pumpWidget(_app(bridge, [_message()]));
    bridge.events.add([_answerRow()]);
    await tester.pumpAndSettle();
    await tester.tap(find.text('打开完整答复'));
    await tester.pumpAndSettle();
    expect(find.textContaining('未返回有效的完整答复'), findsOneWidget);
    expect(find.textContaining('不可替代答复'), findsNothing);
    expect(bridge.calls, ['full_answer']);
    await tester.pumpWidget(const SizedBox.shrink());
  });

  testWidgets(
    'summaries, intervention prompts and invalid receipts do not subscribe',
    (tester) async {
      final bridge = _ReceiptBridge();
      addTearDown(bridge.events.close);
      await tester.pumpWidget(
        _app(bridge, [
          _message(
            extra: const {
              'host.moss.schedule': {'taskId': 'report'},
            },
          ),
          _message(
            extra: const {
              'host.moss.intervention': {'taskId': 'report'},
            },
          ),
          _message(
            extra: const {
              'host.moss.receipt': {'id': 'report'},
            },
          ),
          _message(sender: 'user'),
        ]),
      );
      expect(bridge.watches, 0);
      expect(find.byType(TextButton), findsNothing);
    },
  );

  testWidgets('a stream error clears live progress and never polls a worker', (
    tester,
  ) async {
    final bridge = _ReceiptBridge();
    addTearDown(bridge.events.close);
    await tester.pumpWidget(_app(bridge, [_message()]));
    bridge.events.add([_row('running')]);
    await tester.pumpAndSettle();
    bridge.events.addError(StateError('private transport error'));
    await tester.pumpAndSettle();
    expect(find.textContaining('任务状态不可用'), findsOneWidget);
    expect(find.textContaining('private transport error'), findsNothing);
    expect(find.textContaining('执行中'), findsNothing);
    bridge.events.add([_row('cancelled')]);
    await tester.pumpAndSettle();
    expect(find.textContaining('已取消'), findsOneWidget);
    expect(bridge.watches, 1);
    expect(bridge.calls, isEmpty);
    await tester.pumpWidget(const SizedBox.shrink());
  });

  testWidgets(
    '320px · another worker cannot rebuild a stable receipt or its actions',
    (tester) async {
      tester.view.devicePixelRatio = 1;
      tester.view.physicalSize = const Size(320, 640);
      addTearDown(tester.view.resetDevicePixelRatio);
      addTearDown(tester.view.resetPhysicalSize);
      final bridge = _ReceiptBridge();
      addTearDown(bridge.events.close);
      await tester.pumpWidget(
        _app(bridge, [
          _message(),
          _message(worker: 'desk', title: '在工作站核实多份跨设备报告与同步结果'),
        ], scale: 1.5),
      );
      bridge.events.add([_answerRow(), _row('running', worker: 'desk')]);
      await tester.pumpAndSettle();
      final open = find.text('打开完整答复');
      final result = find.text('查看结果');
      final button = tester.widget<Text>(open);
      expect(result.hitTestable(), findsOneWidget);
      expect(open.hitTestable(), findsOneWidget);
      bridge.events.add([
        _answerRow(),
        _row('running', worker: 'desk', steps: 6),
      ]);
      await tester.pumpAndSettle();
      expect(find.textContaining('6 步'), findsOneWidget);
      expect(tester.widget<Text>(open), same(button));
      await tester.tap(open);
      await tester.pumpAndSettle();
      expect(
        tester.widget<SelectableText>(find.byType(SelectableText)).data,
        _fullText,
      );
      expect(bridge.calls, ['full_answer']);
      expect(bridge.watches, 1);
      expect(tester.takeException(), isNull);
      await tester.pumpWidget(const SizedBox.shrink());
      expect(bridge.events.hasListener, isFalse);
    },
  );
}

MessagePart _text(String content, {int index = 0, bool marker = false}) =>
    MessagePart(
      partId: marker ? 'moss-status-$index' : 'part-$index',
      sequence: index,
      kind: MessagePartKind.markdown,
      content: content,
      toolCallId: null,
      toolName: null,
      attributes: const {'file_node_id': 'server'},
    );

ChatMessage _native({
  int timestamp = 100,
  String id = 'report',
  int dueAt = 123,
  String title = 'Linux 后台任务',
  String body = '已安排「Linux 后台任务」，完成后发到这里。',
}) => _message(
  timestamp: timestamp,
  id: id,
  title: title,
  dueAt: dueAt,
  native: true,
  parts: [_text(body)],
  extra: const {
    'host.moss.turn': {'status': 'completed'},
  },
);

ChatMessage _result({
  int timestamp = 300,
  String body = '真实结果',
  Map<String, Object?> change = const {},
  Map<String, Object?> extra = const {},
}) => _message(
  receipt: false,
  timestamp: timestamp,
  parts: [_text(body)],
  extra: {
    'host.moss.schedule': {
      'taskId': 'report',
      'worker': 'server',
      'dueAt': 123,
      'succeeded': true,
      'revision': 'r1',
      ...change,
    },
    ...extra,
  },
);

Widget _transcript(
  _ReceiptBridge bridge,
  List<ChatMessage> messages, {
  ValueChanged<int>? onView,
  ValueChanged<ChatMessage>? onRender,
  double scale = 1,
}) {
  final rows = mossVisibleMessages(messages);
  final clients = GeneratedCoreProxyClients(bridge);
  Widget body(ChatMessage message) {
    onRender?.call(message);
    return Text(message.parts.map((p) => p.content).join('\n'));
  }

  Widget row(int index) {
    final link = rows is MossReceiptWindow ? rows.receiptAt(index) : null;
    final ask = rows is MossReceiptWindow ? rows.askAt(index) : null;
    Widget reply(ChatMessage message) => ask == null ? body(message) : Column(
      children: [body(message), MossInlineAsk(clients: clients, anchor: ask)],
    );
    if (link == null) return reply(rows[index]);
    return MossTaskReceipt(
      message: rows[index],
      clients: clients,
      link: link,
      onViewResult: onView,
      messageBuilder: reply,
    );
  }

  return MaterialApp(
    locale: const Locale('zh'),
    localizationsDelegates: AppLocalizations.localizationsDelegates,
    supportedLocales: AppLocalizations.supportedLocales,
    builder: (context, child) => MediaQuery(
      data: MediaQuery.of(
        context,
      ).copyWith(textScaler: TextScaler.linear(scale)),
      child: child!,
    ),
    home: Scaffold(
      body: MossReplica(
        nodeId: 'local',
        headerHeight: 0,
        child: SingleChildScrollView(
          child: Column(children: [for (var i = 0; i < rows.length; i++) row(i)]),
        ),
      ),
    ),
  );
}

Widget _app(
  _ReceiptBridge bridge,
  List<ChatMessage> messages, {
  double scale = 1,
}) => MaterialApp(
  locale: const Locale('zh'),
  localizationsDelegates: AppLocalizations.localizationsDelegates,
  supportedLocales: AppLocalizations.supportedLocales,
  builder: (context, child) => MediaQuery(
    data: MediaQuery.of(context).copyWith(textScaler: TextScaler.linear(scale)),
    child: child!,
  ),
  home: Scaffold(
    body: Column(
      children: [
        for (final message in messages)
          MossTaskReceipt(
            clients: GeneratedCoreProxyClients(bridge),
            message: message,
          ),
      ],
    ),
  ),
);

Map<String, Object?> _row(
  String status, {
  int dueAt = 123,
  String worker = 'server',
  int steps = 0,
}) => {
  'worker': worker,
  'id': 'report',
  'dueAt': dueAt,
  'snapshot': true,
  'status': status,
  'completedSteps': steps,
  'summary': '已有摘要',
  'result': '内部结果',
};

final _fullText = List.filled(300, '完整正文，保留换行。').join('\n');

Map<String, Object?> _answerRow() => {
  ..._row('completed'),
  'hasFullAnswer': true,
  'revision': 'r1',
};

ChatMessage _message({
  String worker = 'server',
  String title = '整理报告',
  String sender = 'ai',
  int timestamp = 100,
  int dueAt = 123,
  String id = 'report',
  bool receipt = true,
  bool native = false,
  int input = 0,
  List<MessagePart> parts = const [],
  Map<String, Object?> extra = const {},
}) => ChatMessage(
  sender: sender,
  parts: parts,
  timestamp: timestamp,
  roleName: 'MOSS',
  pluginExtensions: {
    if (receipt)
      'host.moss.receipt': {
        'id': id,
        'worker': worker,
        'dueAt': dueAt,
        'title': title,
        'status': 'queued',
      },
    ...extra,
  },
  selectedVariantIndex: 0,
  variantCount: 1,
  provider: native ? 'Operit' : '',
  modelName: native ? 'MOSS' : '',
  inputTokens: input,
  outputTokens: 0,
  cachedInputTokens: 0,
  sentAt: 0,
  outputDurationMs: 0,
  waitDurationMs: 0,
  completedAt: 200,
  displayMode: ChatMessageDisplayMode.normal,
  isFavorite: false,
  contentStream: null,
);

Map<String, Object?> _device(String id, String name, String platform) => {
  'nodeId': id,
  'name': name,
  'platform': platform,
  'online': true,
  'canExecute': true,
};

class _ReceiptBridge extends OperitRuntimeBridge {
  final events = StreamController<Object?>.broadcast();
  final calls = <String>[];
  final listTargets = <String>[];
  List<Map<String, Object?>> devices = [];
  List<Map<String, Object?>> overview = [];
  List<Map<String, Object?>> live = [];
  Object? fullAnswerArgs;
  Completer<void>? gate;
  Object? answer = {'text': _fullText};
  Object? askReply = const [];
  Map? lastAskReply;
  int watches = 0;

  @override
  Stream<CoreEvent> watchStream(CoreWatchRequest request) {
    expectSync(request.target, 'core/chatRuntimeHolderMain');
    expectSync(request.propertyName, 'mossTasksFlow');
    watches++;
    return events.stream.map(
      (data) => CoreEvent.raw(
        requestId: request.requestId,
        target: request.target,
        propertyName: request.propertyName,
        kind: 'Snapshot',
        valueBytes: encodeCoreLink(data),
        decodeValue: decodeCoreLink<Object?>,
      ),
    );
  }

  @override
  Future<Uint8List> callBytes(CoreCallRequest request) async {
    if (request.methodName == 'bindingRouteStatus') {
      calls.add(request.methodName);
      return encodeCoreLink({
        'Ok': const BindingRouteStatus(
          ownerNodeId: 'local',
          ownerPlatform: 'android',
          ownerIsLocal: true,
          ownerReachable: true,
          activeNodeId: 'local',
          activeIsLocal: true,
          generation: 1,
        ).toJson(),
      });
    }
    expectSync(request.methodName, 'manageMossSchedules');
    final args = request.args as Map;
    final command = args['command'] as Map;
    calls.add(command['kind'] as String);
    if (command['kind'] == 'full_answer') {
      fullAnswerArgs = args;
      await gate?.future;
      return encodeCoreLink({'Ok': answer});
    }
    if (command['kind'] == 'ask_view') {
      final row = live.singleWhere((row) => row['requestId'] == command['requestId']);
      return encodeCoreLink({'Ok': row});
    }
    if (command['kind'] == 'reply') {
      lastAskReply = command;
      return encodeCoreLink({'Ok': askReply});
    }
    if (command['kind'] == 'list') {
      listTargets.add(args['targetNodeId'] as String);
      return encodeCoreLink({
        'Ok': [
          for (final row in live) {...row, 'snapshot': false},
        ],
      });
    }
    expectSync(command['kind'], 'overview');
    return encodeCoreLink({
      'Ok': {
        'devices': [
          {..._device('local', 'Phone', 'android'), 'local': true},
          ...devices,
        ],
        'tasks': overview,
      },
    });
  }

  @override
  Future<CorePushSink> push(CorePushRequest request) =>
      throw UnimplementedError();

  @override
  Future<CoreEvent> watchSnapshot(CoreWatchRequest request) =>
      throw UnimplementedError();
}
