import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:operit_ui/operit_ui.dart';

void main() {
  Future<void> pumpEditor(
    WidgetTester tester, {
    required bool inputExpanded,
  }) async {
    tester.view.physicalSize = const Size(800, 600);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.resetPhysicalSize);
    addTearDown(tester.view.resetDevicePixelRatio);
    final controller = TextEditingController();
    final focusNode = FocusNode();
    addTearDown(controller.dispose);
    addTearDown(focusNode.dispose);
    await tester.pumpWidget(
      MaterialApp(
        home: Scaffold(
          body: Align(
            alignment: Alignment.bottomCenter,
            child: SizedBox(
              width: 360,
              child: ThemeClassicComposerTextEditor(
                controller: controller,
                focusNode: focusNode,
                hintText: 'Ask',
                inputExpanded: inputExpanded,
                readOnly: false,
                hasDraftText: false,
                transparentSurface: false,
                settings: const SizedBox(width: 34, height: 34),
                onSubmitted: (_) {},
                onToggleExpansion: () {},
                expandTooltip: 'Expand input',
                collapseTooltip: 'Collapse input',
              ),
            ),
          ),
        ),
      ),
    );
  }

  testWidgets('collapsed expand icon is vertically centered inside input box', (
    tester,
  ) async {
    await pumpEditor(tester, inputExpanded: false);
    final fieldRect = tester.getRect(
      find.byKey(const ValueKey<String>('chat.input')),
    );
    final targetRect = tester.getRect(find.byType(ThemeComposerIconTarget));
    debugPrint(
      'COLLAPSED field=$fieldRect target=$targetRect '
      'dyOffset=${targetRect.center.dy - fieldRect.center.dy}',
    );
    expect(fieldRect.right - targetRect.right, closeTo(4, 0.01));
    expect(targetRect.center.dy, closeTo(fieldRect.center.dy, 0.01));
  });

  testWidgets('expanded expand icon stays at top-end of input box', (
    tester,
  ) async {
    await pumpEditor(tester, inputExpanded: true);
    final fieldRect = tester.getRect(
      find.byKey(const ValueKey<String>('chat.input')),
    );
    final targetRect = tester.getRect(find.byType(ThemeComposerIconTarget));
    debugPrint(
      'EXPANDED field=$fieldRect target=$targetRect '
      'topOffset=${targetRect.top - fieldRect.top}',
    );
    expect(targetRect.top, closeTo(fieldRect.top, 0.01));
    expect(fieldRect.right - targetRect.right, closeTo(4, 0.01));
  });
}
