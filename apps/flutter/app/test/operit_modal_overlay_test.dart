import 'package:flutter/material.dart';
import 'package:flutter/semantics.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:operit2/ui/common/components/OperitModalOverlay.dart';

/// Verifies stacked popup semantics follow the topmost visible modal layer.
void main() {
  testWidgets(
    'nested overlays hide and restore underlying nodes on dismissal',
    (tester) async {
      final semantics = tester.ensureSemantics();
      final entries = <OverlayEntry>[];

      /// Inserts the same modal shell used by composer and context menus.
      void open(BuildContext context, String label) {
        late final OverlayEntry entry;
        entry = OverlayEntry(
          builder: (context) => OperitModalOverlay(
            semanticLabel: "$label window",
            onDismiss: () {
              entries.remove(entry);
              entry.remove();
              entry.dispose();
            },
            children: [
              Positioned(
                left: 20,
                top: 20,
                width: 200,
                height: 100,
                child: Material(child: Text(label)),
              ),
            ],
          ),
        );
        entries.add(entry);
        Overlay.of(context).insert(entry);
      }

      late BuildContext hostContext;
      await tester.pumpWidget(
        MaterialApp(
          home: Scaffold(
            body: Builder(
              builder: (context) {
                hostContext = context;
                return const Text('Underlying chat');
              },
            ),
          ),
        ),
      );
      expect(find.semantics.byLabel('Underlying chat'), findsOneWidget);
      open(hostContext, 'First popup');
      await tester.pump();
      expect(find.semantics.byLabel('Underlying chat'), findsNothing);
      expect(find.semantics.byLabel('First popup'), findsOneWidget);
      final route = find.semantics
          .byLabel('First popup window')
          .evaluate()
          .single;
      final data = route.getSemanticsData();
      expect(data.flagsCollection.scopesRoute, isTrue);
      expect(data.flagsCollection.namesRoute, isTrue);
      expect(data.role, SemanticsRole.dialog);
      // Rebuilding live popup data must not create a new route identity.
      entries.single.markNeedsBuild();
      await tester.pump();
      expect(
        find.semantics.byLabel('First popup window').evaluate().single.id,
        route.id,
      );
      open(hostContext, 'Second popup');
      await tester.pump();
      expect(find.semantics.byLabel('First popup'), findsNothing);
      expect(find.semantics.byLabel('Second popup'), findsOneWidget);
      expect(find.semantics.byLabel('First popup window'), findsNothing);
      expect(find.semantics.byLabel('Second popup window'), findsOneWidget);

      for (final remainingLabel in ['First popup', 'Underlying chat']) {
        final close = find.semantics.byLabel('Close').evaluate().single;
        expect(
          close.getSemanticsData().hasFlag(SemanticsFlag.isButton),
          isTrue,
        );
        tester.binding.pipelineOwner.semanticsOwner!.performAction(
          close.id,
          SemanticsAction.tap,
        );
        await tester.pump();
        expect(find.semantics.byLabel(remainingLabel), findsOneWidget);
      }
      expect(entries, isEmpty);
      expect(tester.takeException(), isNull);
      semantics.dispose();
    },
  );
}
