import 'package:operit2/core/compose/compose_program_buffer.dart'
    as compose_buffer;
import 'support/compose_program_fixture.dart';
import 'support/compose_buffer_writer.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:operit2/core/proxy/generated/CoreProxyModels.g.dart' as core;
import 'package:operit2/ui/features/packages/screens/ToolPkgComposeDslWebView.dart';
import 'package:operit2/ui/features/packages/screens/ToolPkgUiLauncherScreen.dart';

compose_buffer.ToolPkgComposeDslInstance record(
  String id,
  String type,
  Map<String, Object?> props, [
  List<String> children = const [],
]) => composeTestInstance(
  id: id,
  nodeType: type,
  props: props,
  children: children,
  slots: const {},
);

/// Runs native layout and lifetime regressions against program transactions.
void main() {
  for (final source in ['constant', 'parameter', 'patch']) {
    testWidgets('program decodes undefined widget properties from $source', (
      tester,
    ) async {
      const props = {
        'text': 'Optional font',
        'fontFamily': {'__composeUndefined': true},
      };
      late VoidCallback dispose;
      final child = buildComposeProgramLayoutForTest(
        update: composeBufferTransaction(
          reset: true,
          revision: 1,
          root: const compose_buffer.ToolPkgComposeDslReference(
            instanceId: 'root',
            node: 0,
          ),
          programs: [
            compose_buffer.ToolPkgComposeDslProgram(
              id: 'optional',
              root: 0,
              nodes: [
                compose_buffer.ToolPkgComposeDslInstruction(
                  nodeType: 'Text',
                  props: source == 'constant' ? [0, props] : [1, 0],
                  children: const [0, null],
                  explicitChildren: true,
                ),
              ],
            ),
          ],
          instances: [
            compose_buffer.ToolPkgComposeDslInstance(
              id: 'root',
              programId: 'optional',
              values: [source == 'patch' ? {} : props],
              patches: source == 'patch'
                  ? [
                      const compose_buffer.ToolPkgComposeDslPatch(
                        node: 0,
                        field: 'props',
                        value: props,
                      ),
                    ]
                  : [],
            ),
          ],
          removed: [],
        ),
        hostContext: ComposeDslWebViewHostContext(
          packageName: 'layout-test',
          routeInstanceId: 'page',
          executionContextKey: 'page',
          dispatchAction: (id, [payload]) async => null,
          runtimeOptionsProvider: () => {},
        ),
        registerDispose: (callback) => dispose = callback,
      );
      await tester.pumpWidget(MaterialApp(home: Scaffold(body: child)));
      expect(
        tester.widget<Text>(find.text('Optional font')).style?.fontFamily,
        Theme.of(
          tester.element(find.text('Optional font')),
        ).textTheme.bodyMedium?.fontFamily,
      );
      expect(tester.takeException(), isNull);
      await tester.pumpWidget(const SizedBox.shrink());
      dispose();
    });
  }

  testWidgets('undefined explicit children still select the content property', (
    tester,
  ) async {
    late VoidCallback dispose;
    final child = buildComposeProgramLayoutForTest(
      update: composeBufferTransaction(
        reset: true,
        revision: 1,
        root: const compose_buffer.ToolPkgComposeDslReference(
          instanceId: 'root',
          node: 0,
        ),
        programs: [
          const compose_buffer.ToolPkgComposeDslProgram(
            id: 'content',
            root: 0,
            nodes: [
              compose_buffer.ToolPkgComposeDslInstruction(
                nodeType: 'Column',
                props: [
                  2,
                  ['content'],
                  [
                    [4, 1],
                  ],
                ],
                children: [
                  0,
                  {'__composeUndefined': true},
                ],
                explicitChildren: true,
              ),
              compose_buffer.ToolPkgComposeDslInstruction(
                nodeType: 'Text',
                props: [
                  0,
                  {'text': 'Content child'},
                ],
                children: [0, null],
                explicitChildren: true,
              ),
            ],
          ),
        ],
        instances: [
          const compose_buffer.ToolPkgComposeDslInstance(
            id: 'root',
            programId: 'content',
            values: [],
            patches: [],
          ),
        ],
        removed: [],
      ),
      hostContext: ComposeDslWebViewHostContext(
        packageName: 'layout-test',
        routeInstanceId: 'page',
        executionContextKey: 'page',
        dispatchAction: (id, [payload]) async => null,
        runtimeOptionsProvider: () => {},
      ),
      registerDispose: (callback) => dispose = callback,
    );
    await tester.pumpWidget(MaterialApp(home: Scaffold(body: child)));
    expect(find.text('Content child'), findsOneWidget);
    expect(tester.takeException(), isNull);
    await tester.pumpWidget(const SizedBox.shrink());
    dispose();
  });

  testWidgets('flex keeps keyed text and alignment across child replacement', (
    tester,
  ) async {
    late void Function(core.ToolPkgComposeDslTransaction) apply;
    late VoidCallback dispose;
    final child = buildComposeProgramLayoutForTest(
      update: composeTestTransaction(
        reset: true,
        revision: 1,
        rootInstanceId: 'root',
        instances: [
          record('root', 'Row', {}, ['a', 'b', 'tall']),
          record('a', 'Text', {'key': 'a', 'text': 'A', 'align': 'bottom'}),
          record('b', 'Text', {'key': 'b', 'text': 'B'}),
          record('tall', 'Box', {'key': 'tall', 'width': 20, 'height': 80}),
        ],
      ),
      hostContext: ComposeDslWebViewHostContext(
        packageName: 'layout-test',
        routeInstanceId: 'page',
        executionContextKey: 'page',
        dispatchAction: (id, [payload]) async => null,
        runtimeOptionsProvider: () => {},
      ),
      registerApply: (callback) => apply = callback,
      registerDispose: (callback) => dispose = callback,
    );
    await tester.pumpWidget(MaterialApp(home: Scaffold(body: child)));
    final a = find.text('A');
    final original = tester.element(a);
    final tall = find.byKey(const ValueKey<Object?>('tall'));
    expect(tester.getBottomLeft(a).dy, tester.getBottomLeft(tall).dy);
    apply(
      composeTestTransaction(
        reset: false,
        revision: 2,
        rootInstanceId: 'root',
        instances: [
          record('root', 'Row', {}, ['tall', 'c', 'a']),
          record('c', 'Text', {'key': 'c', 'text': 'C'}),
        ],
        removed: ['b'],
      ),
    );
    await tester.pump();
    expect(tester.element(a), same(original));
    expect(find.text('B'), findsNothing);
    expect(
      tester.getTopLeft(a).dx,
      greaterThan(tester.getTopLeft(find.text('C')).dx),
    );
    expect(tester.getBottomLeft(a).dy, tester.getBottomLeft(tall).dy);
    apply(
      composeTestTransaction(
        reset: false,
        revision: 3,
        rootInstanceId: 'root',
        instances: [
          record('a', 'Text', {'key': 'a', 'text': 'A', 'align': 'top'}),
        ],
      ),
    );
    await tester.pump();
    expect(tester.getTopLeft(a).dy, tester.getTopLeft(tall).dy);
    expect(tester.takeException(), isNull);
    await tester.pumpWidget(const SizedBox.shrink());
    dispose();
  });

  testWidgets('program Box updates cached hit order and child alignment', (
    tester,
  ) async {
    final actions = <String>[];
    late void Function(core.ToolPkgComposeDslTransaction) apply;
    late VoidCallback dispose;
    var revision = 1;
    compose_buffer.ToolPkgComposeDslInstance tile(
      String id,
      int z, [
      String? align,
    ]) => record(
      id,
      'Box',
      {
        'width': 80,
        'height': 80,
        'zIndex': z,
        'align': ?align,
        'background': '#dddddd',
        'modifier': {
          '__modifierOps': [
            {
              'name': 'clickable',
              'args': [
                {'__actionId': id},
              ],
            },
          ],
        },
      },
      ['$id-label'],
    );
    final root = record(
      'root',
      'Box',
      {'width': 200, 'height': 200},
      ['a', 'b'],
    );
    final child = buildComposeProgramLayoutForTest(
      update: composeTestTransaction(
        reset: true,
        revision: revision,
        rootInstanceId: 'root',
        instances: [
          root,
          tile('a', 0),
          tile('b', 1),
          record('a-label', 'Text', {'text': 'A'}),
          record('b-label', 'Text', {'text': 'B'}),
        ],
        removed: const [],
      ),
      hostContext: ComposeDslWebViewHostContext(
        packageName: 'layout-test',
        routeInstanceId: 'page',
        executionContextKey: 'page',
        dispatchAction: (id, [payload]) async {
          actions.add(id);
          return null;
        },
        runtimeOptionsProvider: () => {},
      ),
      registerApply: (callback) => apply = callback,
      registerDispose: (callback) => dispose = callback,
    );
    await tester.pumpWidget(
      MaterialApp(
        home: Scaffold(
          body: Align(alignment: Alignment.topLeft, child: child),
        ),
      ),
    );
    final origin = tester.getTopLeft(find.text('A'));
    final overlapping = origin + const Offset(30, 30);
    await tester.tapAt(overlapping);
    expect(actions, ['b']);
    for (final z in [2, -1, 3]) {
      apply(
        composeTestTransaction(
          reset: false,
          revision: ++revision,
          rootInstanceId: 'root',
          instances: [tile('a', z)],
          removed: const [],
        ),
      );
      await tester.pump();
      await tester.tapAt(overlapping);
      expect(actions.last, z > 1 ? 'a' : 'b');
    }
    apply(
      composeTestTransaction(
        reset: false,
        revision: ++revision,
        rootInstanceId: 'root',
        instances: [tile('a', 3, 'bottomEnd')],
        removed: const [],
      ),
    );
    await tester.pump();
    expect(tester.getTopLeft(find.text('A')) - origin, const Offset(120, 120));
    await tester.tapAt(overlapping);
    expect(actions.last, 'b');
    await tester.tapAt(origin + const Offset(150, 150));
    expect(actions.last, 'a');
    apply(
      composeTestTransaction(
        reset: false,
        revision: ++revision,
        rootInstanceId: 'root',
        instances: [
          record(
            'root',
            'Box',
            (root.values[0] as Map).cast<String, Object?>(),
            ['a'],
          ),
        ],
        removed: const ['b', 'b-label'],
      ),
    );
    await tester.pump();
    expect(find.text('B'), findsNothing);
    await tester.tapAt(origin + const Offset(150, 150));
    expect(actions.last, 'a');
    expect(tester.takeException(), isNull);
    await tester.pumpWidget(const SizedBox.shrink());
    dispose();
  });
}
