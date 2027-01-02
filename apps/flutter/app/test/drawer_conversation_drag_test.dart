import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:operit2/core/proxy/generated/CoreProxyModels.g.dart';
import 'package:operit2/ui/main/components/ChatHistoryTree.dart';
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
  void Function(ChatHistoryListItem, ChatHistoryPlacement) onMoveTo, {
  VoidCallback? onLongPress,
  bool nested = false,
}) => ConversationDrawerItem(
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
  onLongPress: onLongPress ?? () {},
  onMoveTo: onMoveTo,
  nested: nested,
  canAcceptDrop: (_) => true,
  canDetach: false,
  onDetach: () {},
);

/// Drags the first conversation onto the second using the given pointer kind.
Future<void> _dragWithKind(WidgetTester tester, PointerDeviceKind kind) async {
  String? moved;
  var menuCount = 0;
  ChatHistoryPlacement? placement;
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
              _item(first, (_, _) {}, onLongPress: () => menuCount++),
              _item(second, (item, drop) {
                moved = item.id;
                placement = drop;
              }),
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
  final target = tester.getRect(find.byType(ConversationDrawerItem).at(1));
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
  await gesture.moveTo(
    Offset(target.left + target.width * 0.25, target.bottom - 2),
  );
  await tester.pump(const Duration(milliseconds: 50));
  await gesture.up();
  await tester.pumpAndSettle();
  expect(moved, 'a');
  expect(placement, ChatHistoryPlacement.after);
}

void main() {
  test('full-width edges insert and the middle splits swap from nesting', () {
    const size = Size(100, 40);
    expect(
      resolveChatHistoryDrop(const Offset(20, 5), size),
      ChatHistoryPlacement.before,
    );
    expect(
      resolveChatHistoryDrop(const Offset(20, 35), size),
      ChatHistoryPlacement.after,
    );
    expect(
      resolveChatHistoryDrop(const Offset(95, 35), size),
      ChatHistoryPlacement.after,
    );
    expect(
      resolveChatHistoryDrop(const Offset(50, 20), size),
      ChatHistoryPlacement.swap,
    );
    expect(
      resolveChatHistoryDrop(const Offset(85, 20), size),
      ChatHistoryPlacement.child,
    );
  });

  testWidgets('nested row drops into the middle right as a child', (
    tester,
  ) async {
    ChatHistoryPlacement? placement;
    final child = _chat('child', 'Child');
    final target = _chat('parent', 'Parent');
    await tester.pumpWidget(
      MaterialApp(
        home: Scaffold(
          body: Column(
            children: [
              _item(child, (_, _) {}, nested: true),
              _item(target, (_, drop) => placement = drop),
            ],
          ),
        ),
      ),
    );
    final handle = find.byType(Draggable<ChatHistoryListItem>).first;
    final start = tester.getCenter(handle);
    final rect = tester.getRect(find.byType(ConversationDrawerItem).at(1));
    final gesture = await tester.startGesture(
      start,
      kind: PointerDeviceKind.touch,
    );
    await tester.pump(const Duration(milliseconds: 50));
    await gesture.moveTo(Offset(rect.left + rect.width * 0.85, rect.center.dy));
    await tester.pump(const Duration(milliseconds: 50));
    await gesture.up();
    await tester.pumpAndSettle();
    expect(placement, ChatHistoryPlacement.child);
  });

  testWidgets('long press only opens actions outside the drag handle', (
    tester,
  ) async {
    var actions = 0;
    await tester.pumpWidget(
      MaterialApp(
        theme: ThemeData(splashFactory: NoSplash.splashFactory),
        home: Scaffold(
          body: _item(
            _chat('a', 'First'),
            (_, _) {},
            onLongPress: () => actions++,
          ),
        ),
      ),
    );
    final handle = find.byType(Draggable<ChatHistoryListItem>);
    var gesture = await tester.startGesture(tester.getCenter(handle));
    await tester.pump(kLongPressTimeout + const Duration(milliseconds: 50));
    await gesture.up();
    await tester.pumpAndSettle();
    expect(actions, 0);
    gesture = await tester.startGesture(tester.getCenter(find.text('First')));
    await tester.pump(kLongPressTimeout + const Duration(milliseconds: 50));
    await gesture.up();
    await tester.pumpAndSettle();
    expect(actions, 1);
  });

  testWidgets('mouse drag reorders', (tester) async {
    await _dragWithKind(tester, PointerDeviceKind.mouse);
  });

  testWidgets('touch drag reorders', (tester) async {
    await _dragWithKind(tester, PointerDeviceKind.touch);
  });
}
