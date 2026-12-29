import 'dart:async';
import 'dart:typed_data';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:operit2/core/bridge/OperitRuntimeBridge.dart';
import 'package:operit2/core/link/CoreLinkCodec.dart';
import 'package:operit2/core/link/CoreLinkProtocol.dart';
import 'package:operit2/core/proxy/generated/CoreProxyClients.g.dart';
import 'package:operit2/l10n/generated/app_localizations.dart';
import 'package:operit2/ui/features/moss/MossExecutionPolicy.dart';

Finder _field(String name) => find.byKey(ValueKey('moss-policy-$name'));

void _expectSummaryOnly() {
  expect(_field('read-only'), findsOneWidget);
  expect(find.text('远端策略只读，修改需要目标设备或直连管理员'), findsOneWidget);
  expect(find.byType(Form), findsNothing);
  expect(find.byType(EditableText), findsNothing);
  expect(find.byType(DropdownButton<int>), findsNothing);
  expect(find.byType(SwitchListTile), findsNothing);
  expect(find.byType(CheckboxListTile), findsNothing);
  expect(_field('save'), findsNothing);
  expect(_field('reload'), findsNothing);
  expect(find.text('保存'), findsNothing);
  expect(find.text('关闭').hitTestable(), findsOneWidget);
}

Map<String, Object?> _summary({
  required bool restricted,
  required int? count,
  Map<String, String>? model,
}) => {
  'readOnly': true,
  'maxConcurrent': 7,
  'maxSteps': 93,
  'running': 2,
  'restricted': restricted,
  'allowedCount': count,
  'model': model,
};

void main() {
  testWidgets(
    '320px · a read-only worker shows its effective policy without catalogues',
    (tester) async {
      final bridge = _PolicyBridge();
      const provider = 'linux-inference-provider';
      final model = List.filled(5, 'remote-model').join('-');
      bridge.state
        ..clear()
        ..addAll(
          _summary(
            restricted: true,
            count: 14,
            model: {'providerId': provider, 'modelId': model},
          ),
        );
      await _open(tester, bridge, width: 320, height: 640, scale: 1.5);
      _expectSummaryOnly();
      expect(find.text('工作站 · Linux · worker-2'), findsOneWidget);
      expect(find.text('未绑定任务的模型'), findsOneWidget);
      final label = find.text('$provider / $model');
      expect(tester.widget<Text>(label).maxLines, isNull);
      expect(tester.widget<Text>(label).softWrap, isTrue);
      expect(find.text('并发任务上限'), findsOneWidget);
      expect(find.text('7 · 正在执行 2 个任务'), findsOneWidget);
      expect(find.text('每个任务的步数上限'), findsOneWidget);
      expect(find.text('93'), findsOneWidget);
      expect(find.text('允许的工具数量'), findsOneWidget);
      await tester.ensureVisible(find.text('14 个'));
      await tester.pumpAndSettle();
      expect(find.text('14 个').hitTestable(), findsOneWidget);
      expect(find.textContaining('工具仍受设备权限控制'), findsOneWidget);
      await tester.tap(find.text('关闭'));
      await tester.pumpAndSettle();
      expect(bridge.targets, ['worker-2']);
      expect(bridge.commands.single, {'kind': 'execution_policy'});
      expect(find.byType(Dialog), findsNothing);
      expect(tester.takeException(), isNull);
    },
  );

  for (final (limited, count, label) in const [
    (false, null, '未额外限制'),
    (true, 0, '0 个'),
    (true, null, '已限制，数量未提供'),
  ]) {
    testWidgets('320px · read-only tools · $label', (tester) async {
      final bridge = _PolicyBridge();
      bridge.state
        ..clear()
        ..addAll(_summary(restricted: limited, count: count));
      await _open(tester, bridge, width: 320, height: 560);
      _expectSummaryOnly();
      expect(find.text('目标设备未提供具体模型'), findsOneWidget);
      expect(find.text('跟随对话模型'), findsNothing);
      expect(find.text(label), findsOneWidget);
      if (count == null) expect(find.text('0 个'), findsNothing);
      await tester.tap(find.text('关闭'));
      await tester.pumpAndSettle();
      expect(bridge.commands.single, {'kind': 'execution_policy'});
      expect(tester.takeException(), isNull);
    });
  }

  testWidgets(
    'explicit read-only access cannot expose an editor on a partial response',
    (tester) async {
      final bridge = _PolicyBridge();
      bridge.state['readOnly'] = true;
      await _open(tester, bridge, width: 320);
      expect(find.textContaining('策略格式无效'), findsOneWidget);
      expect(find.byType(Form), findsNothing);
      expect(_field('save'), findsNothing);
      expect(bridge.commands.single, {'kind': 'execution_policy'});
    },
  );

  testWidgets(
    'reload after losing admin access removes the previous editable policy',
    (tester) async {
      final bridge = _PolicyBridge()..reject = true;
      bridge.state['readOnly'] = false;
      await _open(tester, bridge);
      expect(_field('save'), findsOneWidget);
      await tester.enterText(_field('steps'), '56');
      await tester.tap(_field('save'));
      await tester.pumpAndSettle();
      bridge.state
        ..clear()
        ..addAll(_summary(restricted: true, count: 4));
      await tester.tap(_field('reload'));
      await tester.pumpAndSettle();
      _expectSummaryOnly();
      expect(find.text('93'), findsOneWidget);
      expect(find.text('56'), findsNothing);
      expect(find.text('4 个'), findsOneWidget);
      await tester.tap(find.text('关闭'));
      await tester.pumpAndSettle();
      expect(bridge.commands.map((command) => command['kind']), [
        'execution_policy',
        'set_execution_policy',
        'execution_policy',
      ]);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets('limits are validated before writing to the selected node', (
    tester,
  ) async {
    final bridge = _PolicyBridge();
    await _open(tester, bridge);
    expect(bridge.commands.single, {'kind': 'execution_policy'});
    expect(find.textContaining('工作站 · Linux · worker-2'), findsOneWidget);
    expect(find.textContaining('正在执行 2 个任务'), findsOneWidget);
    expect(find.textContaining('工具仍受设备权限控制'), findsOneWidget);
    for (final pair in [('0', '129'), ('11', '0'), ('2.5', '')]) {
      await tester.enterText(_field('concurrent'), pair.$1);
      await tester.enterText(_field('steps'), pair.$2);
      await tester.tap(_field('save'));
      await tester.pump();
      expect(find.text('请输入 1–10 的整数'), findsOneWidget);
      expect(find.text('请输入 1–128 的整数'), findsOneWidget);
      expect(bridge.commands, hasLength(1));
    }
    await tester.enterText(_field('concurrent'), '10');
    await tester.enterText(_field('steps'), '128');
    await tester.tap(_field('model'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('推理 · beta / shared').last);
    await tester.pumpAndSettle();
    await tester.tap(_field('restrict'));
    await tester.pumpAndSettle();
    await tester.enterText(_field('filter'), 'read');
    await tester.pump();
    expect(_field('tool-shell'), findsNothing);
    await tester.tap(_field('tool-read_file'));
    await tester.pump();
    await tester.tap(_field('save'));
    await tester.pumpAndSettle();
    expect(bridge.targets, ['worker-2', 'worker-2']);
    expect(bridge.commands.last, {
      'kind': 'set_execution_policy',
      'policy': {
        'revision': 'v1',
        'maxConcurrent': 10,
        'maxSteps': 128,
        'model': {'providerId': 'beta', 'modelId': 'shared'},
        'allowedTools': ['read_file'],
      },
    });
    expect(find.byType(Dialog), findsNothing);
    expect(tester.takeException(), isNull);
  });

  for (final restricted in [true, false]) {
    testWidgets('empty allowlist and unrestricted differ · $restricted', (
      tester,
    ) async {
      final bridge = _PolicyBridge();
      if (!restricted) bridge.state['allowedTools'] = <String>[];
      await _open(tester, bridge);
      await tester.enterText(_field('concurrent'), '1');
      await tester.enterText(_field('steps'), '1');
      await tester.tap(_field('restrict'));
      await tester.pumpAndSettle();
      await tester.tap(_field('save'));
      await tester.pumpAndSettle();
      final policy = bridge.commands.last['policy'] as Map;
      expect(policy['model'], isNull);
      expect(policy.containsKey('allowedTools'), isTrue);
      expect(policy['allowedTools'], restricted ? isEmpty : isNull);
      expect(policy['maxConcurrent'], 1);
      expect(policy['maxSteps'], 1);
    });
  }

  testWidgets('a stale revision keeps edits and requires explicit reload', (
    tester,
  ) async {
    final bridge = _PolicyBridge()..reject = true;
    await _open(tester, bridge);
    await tester.enterText(_field('steps'), '56');
    await tester.tap(_field('save'));
    await tester.pumpAndSettle();
    expect(find.textContaining('policy conflict'), findsOneWidget);
    expect(
      tester.widget<TextFormField>(_field('steps')).controller!.text,
      '56',
    );
    expect(bridge.commands, hasLength(2));
    bridge
      ..reject = false
      ..state['revision'] = 'v4'
      ..state['maxSteps'] = 70;
    await tester.tap(_field('reload'));
    await tester.pumpAndSettle();
    expect(
      tester.widget<TextFormField>(_field('steps')).controller!.text,
      '70',
    );
    await tester.tap(_field('save'));
    await tester.pumpAndSettle();
    expect((bridge.commands.last['policy'] as Map)['revision'], 'v4');
  });

  testWidgets('a missing model or tool cannot be silently replaced', (
    tester,
  ) async {
    final bridge = _PolicyBridge();
    bridge.state['model'] = {'providerId': 'gone', 'modelId': 'shared'};
    bridge.state['allowedTools'] = ['retired'];
    await _open(tester, bridge);
    expect(tester.widget<FilledButton>(_field('save')).onPressed, isNull);
    expect(find.textContaining('模型已不可用'), findsOneWidget);
    await tester.tap(_field('model'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('跟随对话模型').last);
    await tester.pumpAndSettle();
    expect(find.text('请移除已不可用的工具'), findsOneWidget);
    expect(tester.widget<FilledButton>(_field('save')).onPressed, isNull);
    await tester.tap(_field('tool-retired'));
    await tester.pumpAndSettle();
    await tester.tap(_field('save'));
    await tester.pumpAndSettle();
    final saved = bridge.commands.last['policy'] as Map;
    expect(saved['allowedTools'], isEmpty);
    expect(saved['model'], isNull);
  });

  testWidgets('prevent duplicate saves and inspect the returned policy', (
    tester,
  ) async {
    final gate = Completer<void>();
    final bridge = _PolicyBridge()..gate = gate;
    await _open(tester, bridge);
    await tester.enterText(_field('concurrent'), '7');
    await tester.tap(_field('save'));
    await tester.pump();
    expect(tester.widget<FilledButton>(_field('save')).onPressed, isNull);
    expect(bridge.commands, hasLength(2));
    gate.complete();
    await tester.pumpAndSettle();
    expect(find.textContaining('设备确认值与提交值不同'), findsOneWidget);
    expect(find.byType(Dialog), findsOneWidget);
    await tester.tap(find.text('取消'));
    await tester.pumpAndSettle();
    expect(bridge.commands, hasLength(2));
  });

  testWidgets('a partial response cannot open an editable policy', (
    tester,
  ) async {
    final bridge = _PolicyBridge();
    bridge.state.remove('allowedTools');
    await _open(tester, bridge, width: 320);
    expect(find.textContaining('策略格式无效'), findsOneWidget);
    expect(_field('save'), findsNothing);
    expect(bridge.commands, hasLength(1));
    expect(tester.takeException(), isNull);
  });

  testWidgets(
    '320px · edit long model and tool names without rebuilding the picker on search',
    (tester) async {
      final bridge = _PolicyBridge();
      final longTool = List.filled(5, 'read_tool_on_target_node').join('_');
      bridge.state
        ..['tools'] = [longTool, 'shell']
        ..['allowedTools'] = ['shell']
        ..['models'] = [
          {
            'providerId': 'remote-provider',
            'modelId': 'test',
            'name': List.filled(9, '工作站模型').join(),
          },
        ]
        ..['model'] = {'providerId': 'remote-provider', 'modelId': 'test'};
      await _open(tester, bridge, width: 320, height: 640, scale: 1.35);
      await tester.ensureVisible(_field('model'));
      await tester.tap(_field('model'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('跟随对话模型').last);
      await tester.pumpAndSettle();
      await tester.ensureVisible(_field('filter'));
      final model = tester.widget<DropdownButton<int>>(_field('model'));
      await tester.enterText(_field('filter'), 'read_tool');
      await tester.pump();
      expect(tester.widget<DropdownButton<int>>(_field('model')), same(model));
      expect(_field('tool-shell'), findsNothing);
      final item = _field('tool-$longTool');
      await tester.ensureVisible(item);
      await tester.pumpAndSettle();
      expect(item.hitTestable(), findsOneWidget);
      expect(find.byTooltip(longTool), findsOneWidget);
      await tester.tap(item);
      await tester.pumpAndSettle();
      expect(tester.widget<CheckboxListTile>(item).value, isTrue);
      expect(_field('save').hitTestable(), findsOneWidget);
      await tester.tap(_field('save'));
      await tester.pumpAndSettle();
      expect(bridge.targets, ['worker-2', 'worker-2']);
      expect(
        (bridge.commands.last['policy'] as Map)['allowedTools'],
        unorderedEquals(['shell', longTool]),
      );
      expect(find.byType(Dialog), findsNothing);
      expect(tester.takeException(), isNull);
    },
  );
}

Future<void> _open(
  WidgetTester tester,
  _PolicyBridge bridge, {
  double width = 560,
  double height = 1050,
  double scale = 1,
}) async {
  tester.view.devicePixelRatio = 1;
  tester.view.physicalSize = Size(width, height);
  addTearDown(tester.view.resetPhysicalSize);
  addTearDown(tester.view.resetDevicePixelRatio);
  await tester.pumpWidget(
    MaterialApp(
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
        body: Builder(
          builder: (context) => TextButton(
            onPressed: () => showMossExecutionPolicy(
              context,
              GeneratedCoreProxyClients(bridge),
              const {'nodeId': 'worker-2', 'name': '工作站', 'platform': 'Linux'},
            ),
            child: const Text('open'),
          ),
        ),
      ),
    ),
  );
  await tester.tap(find.text('open'));
  await tester.pumpAndSettle();
}

class _PolicyBridge extends Fake implements OperitRuntimeBridge {
  final commands = <Map<String, Object?>>[];
  final targets = <String>[];
  bool reject = false;
  Completer<void>? gate;
  final state = <String, Object?>{
    'revision': 'v1',
    'maxConcurrent': 3,
    'maxSteps': 40,
    'running': 2,
    'model': null,
    'models': [
      {'providerId': 'alpha', 'modelId': 'shared', 'name': '推理'},
      {'providerId': 'beta', 'modelId': 'shared', 'name': '推理'},
    ],
    'allowedTools': null,
    'tools': ['shell', 'read_file'],
  };

  @override
  Future<Uint8List> callBytes(CoreCallRequest request) async {
    expect(request.target, 'core/chatRuntimeHolderMain');
    expect(request.methodName, 'manageMossSchedules');
    final args = request.args as Map;
    targets.add(args['targetNodeId'] as String);
    final command = Map<String, Object?>.from(args['command'] as Map);
    commands.add(command);
    if (command['kind'] == 'execution_policy') {
      return encodeCoreLink({'Ok': state});
    }
    expect(command['kind'], 'set_execution_policy');
    if (reject) {
      return encodeCoreLink({
        'Err': {
          'code': 'REVISION_CONFLICT',
          'message': 'policy conflict',
          'details': null,
          'location': null,
          'backtrace': null,
        },
      });
    }
    if (gate != null) {
      await gate!.future;
      return encodeCoreLink({'Ok': state});
    }
    final policy = Map<String, Object?>.from(command['policy'] as Map);
    return encodeCoreLink({
      'Ok': {...state, ...policy, 'revision': 'v2'},
    });
  }
}
