import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

/// Reproduces device accessibility reconnects against the maintained Flutter SDK.
void main() {
  testWidgets(
    'table survives repeated accessibility teardown and re-enable',
    (tester) async {
      var label = 'Before';
      late StateSetter rebuild;
      await tester.pumpWidget(
        Directionality(
          textDirection: TextDirection.ltr,
          child: StatefulBuilder(
            builder: (context, update) {
              rebuild = update;
              return Table(
                children: [
                  TableRow(children: [Text(label), const Text('Second cell')]),
                ],
              );
            },
          ),
        ),
      );
      for (var pass = 0; pass < 3; pass++) {
        final semantics = tester.ensureSemantics();
        await tester.pump();
        rebuild(() => label = 'Updated $pass');
        await tester.pump();
        expect(tester.takeException(), isNull);
        semantics.dispose();
        await tester.pump();
      }
    },
    semanticsEnabled: false,
  );
}
