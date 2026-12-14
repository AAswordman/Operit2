import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:operit2/ui/common/components/AdaptiveSidePanel.dart';
import 'package:operit2/ui/features/chat/components/workspace/WorkspaceLayoutMetrics.dart';

void main() {
  for (final layout in [SidePanelLayout.overlay, SidePanelLayout.split]) {
    testWidgets('$layout exposes only the visible content to screen readers', (
      tester,
    ) async {
      final semantics = tester.ensureSemantics();
      final open = ValueNotifier(true);
      await tester.pumpWidget(
        MaterialApp(
          home: Scaffold(
            body: ValueListenableBuilder<bool>(
              valueListenable: open,
              builder: (context, value, _) => AdaptiveSidePanel(
                open: value,
                layout: layout,
                animate: false,
                onOpenChanged: (value) => open.value = value,
                panel: const Text('Workspace panel'),
                child: const Text('Underlying chat'),
              ),
            ),
          ),
        ),
      );
      await tester.pumpAndSettle();
      expect(find.semantics.byLabel('Workspace panel'), findsOneWidget);
      expect(
        find.semantics.byLabel('Underlying chat'),
        layout == SidePanelLayout.overlay ? findsNothing : findsOneWidget,
      );
      open.value = false;
      await tester.pumpAndSettle();
      expect(find.semantics.byLabel('Underlying chat'), findsOneWidget);
      expect(find.semantics.byLabel('Workspace panel'), findsNothing);
      await tester.pumpWidget(const SizedBox());
      open.dispose();
      semantics.dispose();
    });
  }

  for (final layout in [SidePanelLayout.overlay, SidePanelLayout.split]) {
    testWidgets('closed $layout accepts drops at the visible edge', (
      tester,
    ) async {
      const source = ValueKey('drag-source');
      var taps = 0;
      int? accepted;
      await tester.pumpWidget(
        MaterialApp(
          home: Scaffold(
            body: AdaptiveSidePanel(
              layout: layout,
              open: false,
              onOpenChanged: (_) {},
              panel: const SizedBox.expand(),
              closedDropTarget: DragTarget<int>(
                onAcceptWithDetails: (details) => accepted = details.data,
                builder: (_, _, _) => const SizedBox.expand(),
              ),
              child: GestureDetector(
                onTap: () => taps++,
                behavior: HitTestBehavior.opaque,
                child: Align(
                  alignment: Alignment.centerLeft,
                  child: Draggable<int>(
                    data: 42,
                    feedback: const SizedBox(width: 32, height: 32),
                    child: const ColoredBox(
                      key: source,
                      color: Colors.blue,
                      child: SizedBox(width: 32, height: 32),
                    ),
                  ),
                ),
              ),
            ),
          ),
        ),
      );
      final panelBounds = tester.getRect(find.byType(AdaptiveSidePanel));
      final edge = Offset(panelBounds.right - 16, panelBounds.center.dy);
      await tester.tapAt(edge);
      expect(taps, 1);

      final drag = await tester.startGesture(
        tester.getCenter(find.byKey(source)),
      );
      await drag.moveBy(const Offset(30, 0));
      await drag.moveTo(edge);
      await tester.pump();
      await drag.up();
      expect(accepted, 42);
    });
  }

  for (final width in <double>[402, 900]) {
    for (final open in <bool>[false, true]) {
      testWidgets('fills available height at width $width, open: $open', (
        tester,
      ) async {
        tester.view.physicalSize = Size(width, 874);
        tester.view.devicePixelRatio = 1;
        addTearDown(tester.view.resetPhysicalSize);
        addTearDown(tester.view.resetDevicePixelRatio);
        const contentKey = ValueKey('content');
        const inputKey = ValueKey('input');
        // Match the chat's positioned body plus a small non-positioned toast.
        await tester.pumpWidget(
          MaterialApp(
            home: Scaffold(
              body: AdaptiveSidePanel(
                open: open,
                onOpenChanged: (_) {},
                animate: false,
                panel: const ColoredBox(color: Colors.blue),
                child: Stack(
                  key: contentKey,
                  children: [
                    Positioned.fill(
                      child: Column(
                        children: [
                          const Expanded(child: SizedBox()),
                          Container(key: inputKey, height: 112),
                        ],
                      ),
                    ),
                    const SizedBox(height: 172),
                  ],
                ),
              ),
            ),
          ),
        );
        await tester.pumpAndSettle();
        final host = tester.getRect(find.byType(AdaptiveSidePanel));
        final content = tester.getRect(find.byKey(contentKey));
        expect(content.top, host.top);
        expect(content.height, host.height);
        expect(tester.getRect(find.byKey(inputKey)).bottom, host.bottom);
        expect(tester.takeException(), isNull);
      });
    }
  }

  for (final (platform, overlay) in <(TargetPlatform, bool)>[
    (TargetPlatform.android, true),
    (TargetPlatform.iOS, true),
    (TargetPlatform.fuchsia, true),
    (TargetPlatform.windows, false),
    (TargetPlatform.macOS, false),
    (TargetPlatform.linux, false),
  ]) {
    for (final width in <double>[402, 600, 768, 900, 1023, 1024, 1440]) {
      testWidgets(
        '${platform.name} workspace keeps its layout at width $width',
        (tester) async {
          tester.view.physicalSize = const Size(1600, 1200);
          tester.view.devicePixelRatio = 1;
          addTearDown(tester.view.resetPhysicalSize);
          addTearDown(tester.view.resetDevicePixelRatio);
          final open = ValueNotifier<bool>(true);
          addTearDown(open.dispose);
          const contentKey = ValueKey('chat');
          const panelKey = ValueKey('workspace');
          const toolbarKey = ValueKey('original-toolbar');
          const toggleKey = ValueKey('original-workspace-toggle');
          const closeKey = ValueKey('workspace-close');
          const toolbarHeight = 64.0;
          expect(
            workspaceSidePanelLayout,
            overlay ? SidePanelLayout.overlay : SidePanelLayout.split,
          );
          await tester.pumpWidget(
            MaterialApp(
              home: Scaffold(
                body: Align(
                  alignment: Alignment.topLeft,
                  child: SizedBox(
                    width: width,
                    child: ValueListenableBuilder<bool>(
                      valueListenable: open,
                      builder: (context, value, _) => AdaptiveSidePanel(
                        open: value,
                        onOpenChanged: (value) => open.value = value,
                        animate: false,
                        layout: workspaceSidePanelLayout,
                        defaultWidth: workspaceDefaultWidth,
                        defaultWidthFraction: workspaceDefaultWidthFraction,
                        minWidth: workspaceMinWidth,
                        minContentWidth: workspaceMinChatWidth,
                        widePanelPadding: EdgeInsets.zero,
                        panel: ColoredBox(
                          key: panelKey,
                          color: Colors.blue,
                          child: Align(
                            alignment: Alignment.topRight,
                            child: IconButton(
                              key: closeKey,
                              onPressed: () => open.value = false,
                              icon: const Icon(Icons.close),
                            ),
                          ),
                        ),
                        child: Column(
                          key: contentKey,
                          children: [
                            SizedBox(
                              key: toolbarKey,
                              height: toolbarHeight,
                              child: Row(
                                children: [
                                  const Expanded(
                                    child: Text('Conversation title'),
                                  ),
                                  IconButton(
                                    key: toggleKey,
                                    onPressed: () => open.value = !open.value,
                                    icon: const Icon(
                                      Icons.view_sidebar_outlined,
                                    ),
                                  ),
                                ],
                              ),
                            ),
                            const Expanded(child: SizedBox.expand()),
                          ],
                        ),
                      ),
                    ),
                  ),
                ),
              ),
            ),
          );
          await tester.pumpAndSettle();
          final host = tester.getRect(find.byType(AdaptiveSidePanel));
          final content = tester.getRect(find.byKey(contentKey));
          final panel = tester.getRect(find.byKey(panelKey));
          expect(host.width, width);
          expect(panel.right, host.right);
          expect(panel.bottom, host.bottom);
          expect(content.width, overlay ? width : width - panel.width);
          if (overlay) {
            expect(
              find.byKey(const ValueKey('sidePanelDismissBarrier')),
              findsOneWidget,
            );
            expect(panel.width, width);
            expect(panel.top, host.top);
            expect(find.byKey(toolbarKey), findsOneWidget);
            expect(find.byKey(toggleKey).hitTestable(), findsNothing);
            await tester.tap(find.byKey(closeKey));
            await tester.pumpAndSettle();
            expect(open.value, isFalse);
            expect(tester.getRect(find.byKey(contentKey)).width, width);
            await tester.tap(find.byKey(toggleKey));
            await tester.pumpAndSettle();
            expect(open.value, isTrue);
            expect(tester.getRect(find.byKey(panelKey)).top, host.top);
          } else {
            expect(
              find.byKey(const ValueKey('sidePanelDismissBarrier')),
              findsNothing,
            );
            expect(panel.left, content.right);
            expect(panel.width, greaterThan(0));
            expect(content.width, greaterThanOrEqualTo(workspaceMinChatWidth));
            if (width == 1440) expect(panel.width, closeTo(648, 0.001));
            expect(panel.top, host.top);
            expect(find.byKey(toolbarKey), findsOneWidget);
            // The desktop divider remains draggable within its size limits.
            if (width > 600) {
              final gesture = await tester.startGesture(
                Offset(panel.left, panel.center.dy),
              );
              await gesture.moveBy(const Offset(-80, 0));
              await tester.pump();
              await gesture.up();
              await tester.pumpAndSettle();
              expect(
                tester.getRect(find.byKey(panelKey)).width,
                greaterThan(panel.width),
              );
            }
          }
          expect(tester.takeException(), isNull);
          await tester.pumpWidget(const SizedBox.shrink());
        },
        variant: TargetPlatformVariant.only(platform),
      );
    }
  }

  testWidgets(
    'desktop retains dragged workspace width while the host changes size',
    (tester) async {
      tester.view.physicalSize = const Size(1600, 1000);
      tester.view.devicePixelRatio = 1;
      addTearDown(tester.view.resetPhysicalSize);
      addTearDown(tester.view.resetDevicePixelRatio);
      final width = ValueNotifier<double>(900);
      addTearDown(width.dispose);
      const contentKey = ValueKey('chat');
      const panelKey = ValueKey('workspace');
      await tester.pumpWidget(
        MaterialApp(
          home: Scaffold(
            body: Align(
              alignment: Alignment.topLeft,
              child: ValueListenableBuilder<double>(
                valueListenable: width,
                builder: (context, value, _) => SizedBox(
                  width: value,
                  child: AdaptiveSidePanel(
                    open: true,
                    onOpenChanged: (_) {},
                    animate: false,
                    layout: workspaceSidePanelLayout,
                    defaultWidth: workspaceDefaultWidth,
                    defaultWidthFraction: workspaceDefaultWidthFraction,
                    minWidth: workspaceMinWidth,
                    minContentWidth: workspaceMinChatWidth,
                    widePanelPadding: EdgeInsets.zero,
                    panel: const ColoredBox(key: panelKey, color: Colors.blue),
                    child: const SizedBox.expand(key: contentKey),
                  ),
                ),
              ),
            ),
          ),
        ),
      );
      await tester.pumpAndSettle();
      final panel = tester.getRect(find.byKey(panelKey));
      expect(panel.width, closeTo(405, 0.001));
      final gesture = await tester.startGesture(
        Offset(panel.left, panel.center.dy),
      );
      await gesture.moveBy(const Offset(-24, 0));
      await tester.pump();
      await gesture.moveBy(const Offset(-80, 0));
      await tester.pump();
      await gesture.up();
      await tester.pumpAndSettle();
      final draggedWidth = tester.getRect(find.byKey(panelKey)).width;
      expect(draggedWidth, greaterThan(448));

      // Models both a resized window and a conversation sidebar taking space.
      for (final (hostWidth, panelWidth) in <(double, double)>[
        (1440, draggedWidth),
        (1024, draggedWidth),
        (1023, draggedWidth),
        (768, 448),
        (600, 280),
        (402, 82),
        (900, draggedWidth),
        (1440, draggedWidth),
      ]) {
        width.value = hostWidth;
        await tester.pumpAndSettle();
        final content = tester.getRect(find.byKey(contentKey));
        final panel = tester.getRect(find.byKey(panelKey));
        expect(panel.width, closeTo(panelWidth, 0.001));
        expect(panel.left, content.right);
        expect(
          find.byKey(const ValueKey('sidePanelDismissBarrier')),
          findsNothing,
        );
        expect(tester.takeException(), isNull);
      }
    },
    variant: TargetPlatformVariant({
      TargetPlatform.windows,
      TargetPlatform.macOS,
      TargetPlatform.linux,
    }),
  );

  testWidgets('flush panel uses its full width fraction without an inset', (
    tester,
  ) async {
    const double screenWidth = 1000;
    tester.view.physicalSize = const Size(screenWidth, 800);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.resetPhysicalSize);
    addTearDown(tester.view.resetDevicePixelRatio);

    const panelKey = ValueKey('panel');
    await tester.pumpWidget(
      MaterialApp(
        home: Scaffold(
          body: AdaptiveSidePanel(
            open: true,
            onOpenChanged: (_) {},
            animate: false,
            defaultWidth: 360,
            defaultWidthFraction: 0.45,
            widePanelPadding: EdgeInsets.zero,
            panel: const SizedBox(key: panelKey),
            child: const SizedBox.expand(),
          ),
        ),
      ),
    );
    await tester.pumpAndSettle();

    final panelRect = tester.getRect(find.byKey(panelKey));
    expect(panelRect.width, closeTo(screenWidth * 0.45, 0.001));
    expect(panelRect.top, 0);
    expect(panelRect.bottom, 800);
    expect(panelRect.right, screenWidth);
  });
}
