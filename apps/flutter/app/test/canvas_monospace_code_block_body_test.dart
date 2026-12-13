import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:operit2/ui/common/markdown/CanvasMonospaceCodeBlockBody.dart';

void main() {
  testWidgets('removing all code rows during selection drag is safe', (
    tester,
  ) async {
    await tester.pumpWidget(
      const MaterialApp(
        home: Scaffold(
          body: SizedBox(
            width: 320,
            height: 160,
            child: CanvasMonospaceCodeBlockBody(
              lines: ['first selectable line', 'second selectable line'],
              autoWrapEnabled: true,
            ),
          ),
        ),
      ),
    );
    await tester.pumpAndSettle();

    final firstLine = find.text('first selectable line');
    final gesture = await tester.startGesture(tester.getCenter(firstLine));
    await gesture.moveBy(const Offset(0, 24));
    await tester.pump();

    await tester.pumpWidget(
      const MaterialApp(
        home: Scaffold(
          body: SizedBox(
            width: 320,
            height: 160,
            child: CanvasMonospaceCodeBlockBody(
              lines: [],
              autoWrapEnabled: true,
            ),
          ),
        ),
      ),
    );

    expect(tester.takeException(), isNull);
    await gesture.up();
    await tester.pump();
    expect(tester.takeException(), isNull);
  });
}
