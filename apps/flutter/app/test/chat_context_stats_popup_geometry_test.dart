import 'dart:async';
import 'dart:typed_data';
import 'dart:ui' as ui;

import 'package:flutter/material.dart';
import 'package:flutter/semantics.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:operit2/core/bridge/OperitRuntimeBridge.dart';
import 'package:operit2/core/link/CoreLinkProtocol.dart';
import 'package:operit2/l10n/generated/app_localizations.dart';
import 'package:operit2/ui/common/components/AdaptiveSidePanel.dart';
import 'package:operit2/ui/common/components/OperitModalOverlay.dart';
import 'package:operit2/ui/features/chat/components/workspace/ChatContextStatsTopBarButton.dart';
import 'package:operit2/ui/features/chat/components/workspace/context_stats/TopBarDynamicCapsule.dart';
import 'package:operit2/ui/features/chat/viewmodel/ChatViewModel.dart';

/// Keeps the real context menu inside the primary pane of a split workspace.
void main() {
  testWidgets('context menu has a stable Chinese name and an accessible modal close', (
    tester,
  ) async {
    await tester.pumpWidget(
      MaterialApp(
        locale: const Locale('zh'),
        localizationsDelegates: AppLocalizations.localizationsDelegates,
        supportedLocales: AppLocalizations.supportedLocales,
        home: Scaffold(
          body: ChatContextStatsTopBarButton(
            viewModel: ChatViewModel(bridge: _PendingStatsBridge()),
            currentChatId: null,
          ),
        ),
      ),
    );
    await tester.pumpAndSettle();
    final button = find.semantics.byLabel('上下文统计与设备');
    expect(button, findsOne);
    final closed = button.evaluate().single.getSemanticsData();
    expect(closed.flagsCollection.isButton, isTrue);
    expect(closed.flagsCollection.isExpanded, ui.Tristate.isFalse);
    expect(closed.value, isNotEmpty);
    tester.semantics.tap(button);
    await tester.pumpAndSettle();
    expect(find.text('上下文占用'), findsOneWidget);
    // The modal must hide its anchor and expose its own accessible Close button.
    expect(button, findsNothing);
    final close = find.semantics.byLabel(MaterialLocalizations.of(
      tester.element(find.byType(OperitModalOverlay)),
    ).closeButtonTooltip);
    expect(close, findsOne);
    tester.semantics.tap(close);
    await tester.pumpAndSettle();
    expect(find.text('上下文占用'), findsNothing);
    expect(button, findsOne);
    await tester.pumpWidget(const SizedBox.shrink());
    await tester.pump(const Duration(seconds: 5));
  });

  for (final direction in TextDirection.values) {
    for (final screenWidth in <double>[400, 900, 1440]) {
      testWidgets(
        'context menu respects pane bounds at $screenWidth / $direction',
        (tester) async {
          final semantics = tester.ensureSemantics();
          tester.view.physicalSize = Size(screenWidth, 800);
          tester.view.devicePixelRatio = 1;
          addTearDown(tester.view.resetPhysicalSize);
          addTearDown(tester.view.resetDevicePixelRatio);
          final open = ValueNotifier<bool>(false);
          final width = ValueNotifier<double>(
            screenWidth >= 1200 ? screenWidth - 280 : screenWidth,
          );
          addTearDown(open.dispose);
          addTearDown(width.dispose);
          const chatKey = ValueKey('chat-pane');
          const panelKey = ValueKey('workspace-pane');
          final content = Column(
            key: chatKey,
            children: <Widget>[
              SizedBox(
                height: 56,
                child: Row(
                  mainAxisAlignment: MainAxisAlignment.end,
                  children: <Widget>[
                    ChatContextStatsTopBarButton(
                      viewModel: ChatViewModel(bridge: _PendingStatsBridge()),
                      currentChatId: null,
                    ),
                  ],
                ),
              ),
              const Expanded(child: Text('Underlying chat')),
            ],
          );
          await tester.pumpWidget(
            MaterialApp(
              locale: const Locale('zh'),
              localizationsDelegates: AppLocalizations.localizationsDelegates,
              supportedLocales: AppLocalizations.supportedLocales,
              home: Directionality(
                textDirection: direction,
                child: Scaffold(
                  body: Align(
                    alignment: AlignmentDirectional.centerEnd,
                    child: ListenableBuilder(
                      listenable: Listenable.merge(<Listenable>[open, width]),
                      child: content,
                      builder: (context, child) => SizedBox(
                        width: width.value,
                        child: AdaptiveSidePanel(
                          open: open.value,
                          onOpenChanged: (value) => open.value = value,
                          animate: false,
                          defaultWidthFraction: 0.45,
                          panel: const SizedBox.expand(key: panelKey),
                          child: child!,
                        ),
                      ),
                    ),
                  ),
                ),
              ),
            ),
          );
          await tester.pumpAndSettle();

          final hostWidths = screenWidth >= 900
              ? <double>[width.value, 640]
              : <double>[width.value];
          for (final hostWidth in hostWidths) {
            width.value = hostWidth;
            for (final expanded in <bool>[false, if (hostWidth >= 600) true]) {
              open.value = expanded;
              await tester.pumpAndSettle();
              expect(find.semantics.byLabel('Underlying chat'), findsOneWidget);
              await tester.tap(find.byType(TopBarDynamicCapsule));
              await tester.pumpAndSettle();
              expect(find.semantics.byLabel('Underlying chat'), findsNothing);
              final closeLabel = MaterialLocalizations.of(
                tester.element(find.byType(OperitModalOverlay)),
              ).closeButtonTooltip;
              expect(find.semantics.byLabel(closeLabel), findsOneWidget);
              expect(find.semantics.byLabel('上下文占用'), findsOneWidget);
              final menu = find
                  .ancestor(
                    of: find.text('上下文占用'),
                    matching: find.byType(SingleChildScrollView),
                  )
                  .first;
              final menuRect = tester.getRect(menu);
              final chatRect = tester.getRect(find.byKey(chatKey));
              expect(menuRect.left, greaterThanOrEqualTo(chatRect.left));
              expect(menuRect.right, lessThanOrEqualTo(chatRect.right));
              expect(menuRect.width, closeTo(276, 0.1));
              expect(find.text('添加设备'), findsNothing);
              final addDevice = find.byTooltip('添加设备');
              expect(addDevice, findsOneWidget);
              expect(
                find.descendant(
                  of: addDevice,
                  matching: find.byIcon(Icons.add_rounded),
                ),
                findsOneWidget,
              );
              expect(
                tester.getCenter(addDevice).dy,
                closeTo(tester.getCenter(find.text('节点与路由')).dy, 0.1),
              );
              expect(
                tester.getCenter(addDevice).dx,
                direction == TextDirection.ltr
                    ? greaterThan(tester.getCenter(find.text('节点与路由')).dx)
                    : lessThan(tester.getCenter(find.text('节点与路由')).dx),
              );
              if (expanded) {
                expect(
                  menuRect.overlaps(tester.getRect(find.byKey(panelKey))),
                  isFalse,
                );
              }
              expect(tester.takeException(), isNull);
              if (expanded) {
                final close = find.semantics
                    .byLabel(closeLabel)
                    .evaluate()
                    .single;
                tester.binding.pipelineOwner.semanticsOwner!.performAction(
                  close.id,
                  SemanticsAction.tap,
                );
              } else {
                await tester.tap(find.byType(TopBarDynamicCapsule));
              }
              await tester.pumpAndSettle();
              expect(find.text('上下文占用'), findsNothing);
              expect(find.semantics.byLabel('Underlying chat'), findsOneWidget);
            }
          }
          await tester.pumpWidget(const SizedBox.shrink());
          // Let the last summary timeout complete after stopping the poll timer.
          await tester.pump(const Duration(seconds: 5));
          semantics.dispose();
        },
      );
    }
  }
}

class _PendingStatsBridge extends OperitRuntimeBridge {
  final _pending = Completer<Uint8List>();

  /// Leaves statistics pending so geometry does not depend on runtime data.
  @override
  Future<Uint8List> callBytes(CoreCallRequest request) => _pending.future;

  /// Rejects pushes unrelated to the context menu.
  @override
  Future<CorePushSink> push(CorePushRequest request) =>
      throw UnimplementedError();

  /// Rejects snapshots unrelated to the context menu.
  @override
  Future<CoreEvent> watchSnapshot(CoreWatchRequest request) =>
      throw UnimplementedError();

  /// Supplies no runtime events during geometry tests.
  @override
  Stream<CoreEvent> watchStream(CoreWatchRequest request) =>
      const Stream<CoreEvent>.empty();
}
