import 'package:flutter/material.dart';
import 'package:flutter_miuix/miuix.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:operit_ui/operit_ui.dart';

Widget _root(
  OperitUiEngine engine, {
  ThemeMode mode = ThemeMode.light,
  Widget? home,
}) {
  return ThemeRenderRoot(
    themePreferenceSnapshot: ThemePreferenceSnapshot.fromJson({
      ...ThemePreferenceDefaults.snapshot.toJson(),
      'uiEngine': engine.id,
    }),
    lightColorScheme: const ColorScheme.light(),
    darkColorScheme: const ColorScheme.dark(),
    fontFamily: 'Ahem',
    fontFamilyFallback: const [],
    themeMode: mode,
    themeAnimationDuration: Duration.zero,
    builder: (context, child) {
      expect(ThemeUiEngineScope.maybeOf(context)?.engine, engine);
      return child!;
    },
    home: home ?? const Scaffold(body: Text('home')),
  );
}

void main() {
  testWidgets(
    'switching engines replaces routes, theme, scrolling and motion together',
    (tester) async {
      for (final engine in [
        OperitUiEngine.material,
        OperitUiEngine.miuix,
        OperitUiEngine.material,
      ]) {
        await tester.pumpWidget(_root(engine));
        await tester.pumpAndSettle();
        final context = tester.element(find.text('home'));
        expect(
          find.byType(MaterialApp),
          engine.isMiuix ? findsNothing : findsOneWidget,
        );
        expect(
          find.byType(MiuixTheme),
          engine.isMiuix ? findsOneWidget : findsNothing,
        );
        expect(
          ThemeUiEngineScope.motionOf(context),
          same(OperitUiMotionSpec.of(engine)),
        );
        expect(
          Theme.of(context).splashFactory == NoSplash.splashFactory,
          engine.isMiuix,
        );
        expect(
          ScrollConfiguration.of(context).getScrollPhysics(context)
              is BouncingScrollPhysics,
          engine.isMiuix,
        );
        expect(find.text('old dialog'), findsNothing);
        if (engine.isMiuix) {
          showOperitDialog<void>(
            context: context,
            builder: (_) => const Dialog(child: Text('old dialog')),
          );
          await tester.pumpAndSettle();
          expect(find.text('old dialog'), findsOneWidget);
        }
      }
    },
  );

  for (final engine in OperitUiEngine.values) {
    testWidgets(
      '${engine.id} modal routes preserve isolation, barrier and result',
      (tester) async {
        await tester.pumpWidget(_root(engine, mode: ThemeMode.dark));
        final origin = tester.element(find.text('home'));
        final motion = ThemeUiEngineScope.motionOf(origin);
        expect(Theme.of(origin).brightness, Brightness.dark);
        final result = showOperitDialog<int>(
          context: origin,
          barrierDismissible: false,
          routeSettings: const RouteSettings(name: 'confirm'),
          builder: (_) => const Dialog(
            child: SizedBox(width: 240, height: 120, child: Text('confirm')),
          ),
        );
        await tester.pump();
        final context = tester.element(find.text('confirm'));
        final route = ModalRoute.of<int>(context)!;
        expect(route.settings.name, 'confirm');
        expect(route.barrierDismissible, isFalse);
        expect(route is DialogRoute<int>, !engine.isMiuix);
        if (engine.isMiuix) {
          expect(route.transitionDuration, motion.dialogEnterDuration);
          expect(route.reverseTransitionDuration, motion.dialogExitDuration);
          expect(
            route.barrierColor,
            MiuixTheme.of(context).colors.windowDimming,
          );
          final start = tester.getTopLeft(find.text('confirm'));
          await tester.pump(motion.dialogEnterDuration ~/ 2);
          expect(
            tester.getTopLeft(find.text('confirm')).dy,
            lessThan(start.dy),
          );
        }
        await tester.pumpAndSettle();
        await tester.tapAt(const Offset(2, 2));
        await tester.pumpAndSettle();
        expect(route.isActive, isTrue);
        Navigator.of(context).pop(42);
        await tester.pumpAndSettle();
        expect(await result, 42);
        final sheet = showOperitModalBottomSheet<int>(
          context: origin,
          constraints: const BoxConstraints(maxWidth: 460),
          useSafeArea: true,
          builder: (_) => const SizedBox(
            width: double.infinity,
            height: 140,
            child: Text('sheet'),
          ),
        );
        await tester.pump();
        final sheetContext = tester.element(find.text('sheet'));
        final sheetRoute = ModalRoute.of<int>(sheetContext)!;
        expect(sheetRoute is ModalBottomSheetRoute<int>, !engine.isMiuix);
        if (engine.isMiuix) {
          expect(sheetRoute.transitionDuration, motion.sheetEnterDuration);
          expect(
            sheetRoute.reverseTransitionDuration,
            motion.sheetExitDuration,
          );
          await tester.pump(motion.sheetEnterDuration ~/ 3);
          expect(tester.getBottomLeft(find.text('sheet')).dy, greaterThan(600));
        }
        await tester.pumpAndSettle();
        expect(tester.getSize(find.text('sheet')).width, 460);
        Navigator.of(sheetContext).pop(7);
        await tester.pumpAndSettle();
        expect(await sheet, 7);
      },
    );
  }

  testWidgets(
    'Miuix sheet drags from the panel and enforces height under a width-only constraint',
    (tester) async {
      await tester.pumpWidget(_root(OperitUiEngine.miuix));
      final origin = tester.element(find.text('home'));
      const body = Key('sheet-body');
      showOperitModalBottomSheet<void>(
        context: origin,
        isDismissible: false,
        constraints: const BoxConstraints(maxWidth: 500),
        builder: (_) => const ColoredBox(
          color: Colors.white,
          child: SizedBox.expand(key: body),
        ),
      );
      await tester.pumpAndSettle();
      expect(
        tester.getSize(find.byKey(body)).height,
        lessThanOrEqualTo(600 * 9 / 16),
      );
      await tester.dragFrom(
        tester.getCenter(find.byKey(body)),
        const Offset(0, 210),
      );
      await tester.pumpAndSettle();
      expect(find.byKey(body), findsNothing);
      expect(find.text('home'), findsOneWidget);
    },
  );

  testWidgets(
    'Miuix agent editor retains native editing and focus on expansion',
    (tester) async {
      final controller = TextEditingController();
      final focus = FocusNode();
      addTearDown(controller.dispose);
      addTearDown(focus.dispose);
      Widget editor(bool expanded) => _root(
        OperitUiEngine.miuix,
        home: Align(
          child: ThemeComposerTextEditor(
            controller: controller,
            focusNode: focus,
            hintText: 'type',
            inputExpanded: expanded,
            readOnly: false,
            onToggleExpansion: () {},
            expandTooltip: 'expand',
            collapseTooltip: 'collapse',
          ),
        ),
      );
      await tester.pumpWidget(editor(false));
      await tester.enterText(find.byKey(const ValueKey('chat.input')), 'draft');
      await tester.pumpWidget(editor(true));
      await tester.pump(const Duration(milliseconds: 350));
      expect(controller.text, 'draft');
      expect(focus.hasFocus, isTrue);
      expect(find.byType(MiuixGlassIconButton), findsOneWidget);
    },
  );
}
