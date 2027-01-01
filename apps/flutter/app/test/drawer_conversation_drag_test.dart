import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:operit2/core/proxy/generated/CoreProxyModels.g.dart';
import 'package:operit2/ui/main/components/CollapsedDrawerContent.dart';
import 'package:operit2/ui/main/components/NavigationDrawerAppearance.dart';

const _appearance = NavigationDrawerAppearance(
  containerColor: Colors.white,
  titleColor: Colors.black,
  statusAvailableColor: Colors.blue,
  itemColor: Colors.black87,
  buttonContainerColor: Colors.white70,
  selectedContainerColor: Colors.blue,
  selectedContentColor: Colors.white,
  dividerColor: Colors.black12,
  transparentSurfaceEnabled: false,
);

/// Creates a minimal conversation row model for drag tests.
ChatHistoryListItem _chat(String id, String title) => ChatHistoryListItem(
  parentChatId: null,
  group: null,
  id: id,
  title: title,
  updatedAt: '2026-09-02T00:00:00Z',
  displayOrder: 0,
  messageCount: 0,
  workspaceId: null,
  workspaceName: null,
  locked: false,
  pinned: false,
);

/// Wraps one conversation row with a drop callback for drag tests.
Widget _item(
  ChatHistoryListItem history,
  ValueChanged<ChatHistoryListItem> onMoveTo,
  VoidCallback onLongPress,
) => ConversationDrawerItem(
      history: history,
      title: history.title,
      selected: false,
      isRunning: false,
      appearance: _appearance,
      onClick: () {},
      onRename: () {},
      onBindWorkspace: () {},
      onTogglePinned: () {},
      onToggleLocked: () {},
      onDelete: () {},
      onSwipeDelete: () {},
      onLongPress: onLongPress,
      onMoveTo: onMoveTo,
      canAcceptDrop: (_) => true,
      canDetach: false,
      onDetach: () {},
    );

/// Drags the first conversation onto the second using the given pointer kind.
Future<void> _dragWithKind(
  WidgetTester tester,
  PointerDeviceKind kind,
) async {
  String? moved;
  var menuCount = 0;
  final first = _chat('a', 'First');
  final second = _chat('b', 'Second');
  await tester.pumpWidget(
    MaterialApp(
      theme: ThemeData(platform: TargetPlatform.windows),
      home: Scaffold(
        body: SizedBox(
          width: 320,
          child: ListView(
            children: [
              _item(first, (item) => moved = item.id, () => menuCount++),
              _item(second, (item) => moved = item.id, () => menuCount++),
              const SizedBox(height: 600),
            ],
          ),
        ),
      ),
    ),
  );
  final handle = find.byType(Draggable<ChatHistoryListItem>).first;
  final handleRect = tester.getRect(handle);
  final start = Offset(handleRect.right - 2, handleRect.center.dy);
  final target = tester.getCenter(find.text('Second'));
  expect(
    tester
        .widget<AnimatedOpacity>(
          find.descendant(of: handle, matching: find.byType(AnimatedOpacity)),
        )
        .opacity,
    greaterThan(0),
  );
  await tester.longPress(find.text('First'));
  expect(menuCount, 1);
  final gesture = await tester.startGesture(start, kind: kind);
  if (kind == PointerDeviceKind.touch) {
    await tester.pump(kLongPressTimeout);
    expect(menuCount, 1);
  }
  await tester.pump(const Duration(milliseconds: 50));
  await gesture.moveTo(Offset(start.dx, target.dy));
  await tester.pump(const Duration(milliseconds: 50));
  await gesture.up();
  await tester.pumpAndSettle();
  expect(moved, 'a');
}

void main() {
  testWidgets('mouse drag reorders', (tester) async {
    await _dragWithKind(tester, PointerDeviceKind.mouse);
  });

  testWidgets('touch drag reorders', (tester) async {
    await _dragWithKind(tester, PointerDeviceKind.touch);
  });
}
