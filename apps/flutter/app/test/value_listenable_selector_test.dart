import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:operit2/ui/common/components/ValueListenableSelector.dart';

/// Verifies that local subscriptions follow only selected changes and release sources.
void main() {
  testWidgets('selection stays local and follows replaced sources', (tester) async {
    final first = ValueNotifier((1, 'before'));
    final second = ValueNotifier((3, 'replacement'));
    addTearDown(first.dispose);
    addTearDown(second.dispose);
    var builds = 0;

    /// Mounts the same region with the requested source.
    Widget region(ValueNotifier<(int, String)> source) => Directionality(
      textDirection: TextDirection.ltr,
      child: ValueListenableSelector<(int, String), int>(
        valueListenable: source,
        select: (value) => value.$1,
        builder: (context, value) {
          builds++;
          return Text('$value');
        },
      ),
    );

    await tester.pumpWidget(region(first));
    expect(builds, 1);
    first.value = (1, 'unrelated update');
    await tester.pump();
    expect(builds, 1);
    first.value = (2, 'selected update');
    await tester.pump();
    expect(builds, 2);
    expect(find.text('2'), findsOneWidget);

    await tester.pumpWidget(region(second));
    expect(first.hasListeners, isFalse);
    expect(find.text('3'), findsOneWidget);
    first.value = (99, 'old source');
    await tester.pump();
    expect(builds, 3);
    second.value = (4, 'new source');
    await tester.pump();
    expect(find.text('4'), findsOneWidget);
    expect(builds, 4);
    await tester.pumpWidget(const SizedBox.shrink());
    expect(second.hasListeners, isFalse);
  });
}
