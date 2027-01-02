// ignore_for_file: file_names

import 'dart:async';

import 'package:flutter/material.dart';

import 'ChatHistoryTree.dart';

/// Coordinates viewport scrolling and delayed directory expansion during a drag.
class ConversationDragController {
  EdgeDraggingAutoScroller? _scroll;
  Timer? _expand;
  String? _hovered;

  /// Tracks the viewport that owns the drag handle.
  void start(BuildContext context) {
    _scroll = EdgeDraggingAutoScroller(
      Scrollable.of(context),
      velocityScalar: 16,
    );
  }

  /// Scrolls when the pointer approaches a viewport edge.
  void update(DragUpdateDetails details) {
    final scroll = _scroll;
    if (scroll == null) return;
    final box = scroll.scrollable.context.findRenderObject()! as RenderBox;
    final point = details.globalPosition;
    final local = box.globalToLocal(point);
    if (box.size.contains(local) && box.size.height > 56) {
      scroll.startAutoScrollIfNecessary(
        Rect.fromCenter(center: point, width: 1, height: 56),
      );
    } else {
      scroll.stopAutoScroll();
    }
  }

  /// Expands a directory after the pointer rests on its heading.
  void hover(String id, VoidCallback expand) {
    if (_hovered == id) return;
    _expand?.cancel();
    _hovered = id;
    _expand = Timer(const Duration(milliseconds: 600), expand);
  }

  /// Cancels expansion when the pointer leaves a heading.
  void leave(String id) {
    if (_hovered != id) return;
    _expand?.cancel();
    _hovered = null;
  }

  /// Ends both accepted and cancelled drags.
  void stop() {
    _scroll?.stopAutoScroll();
    _scroll = null;
    _expand?.cancel();
    _hovered = null;
  }
}

/// Marks the insertion edge or the active part of the target row.
class ConversationDropMarker extends StatelessWidget {
  /// Draws the action at the current pointer location.
  const ConversationDropMarker({
    super.key,
    required this.placement,
    required this.blocked,
  });

  final ChatHistoryPlacement placement;
  final bool blocked;

  /// Preserves row height and keeps the target title visible during the drag.
  @override
  Widget build(BuildContext context) {
    final colors = Theme.of(context).colorScheme;
    final color = blocked ? colors.error : colors.primary;
    final edge =
        placement == ChatHistoryPlacement.before ||
        placement == ChatHistoryPlacement.after;
    final child = placement == ChatHistoryPlacement.child && !blocked;
    final icon = blocked
        ? Icons.block
        : switch (placement) {
            ChatHistoryPlacement.before => Icons.vertical_align_top,
            ChatHistoryPlacement.after => Icons.vertical_align_bottom,
            ChatHistoryPlacement.child => Icons.subdirectory_arrow_right,
            ChatHistoryPlacement.swap => Icons.swap_vert,
          };
    return IgnorePointer(
      child: Stack(
        fit: StackFit.expand,
        children: [
          if (edge && !blocked)
            Align(
              alignment: placement == ChatHistoryPlacement.before
                  ? Alignment.topCenter
                  : Alignment.bottomCenter,
              child: Container(
                height: 3,
                margin: const EdgeInsets.symmetric(horizontal: 10),
                color: color,
              ),
            )
          else
            FractionallySizedBox(
              alignment: child ? Alignment.centerRight : Alignment.centerLeft,
              widthFactor: blocked
                  ? 1
                  : child
                  ? 1 / 3
                  : 2 / 3,
              child: DecoratedBox(
                decoration: BoxDecoration(
                  borderRadius: BorderRadius.circular(7),
                  color: color.withValues(alpha: 0.15),
                  border: Border.all(color: color, width: 1.5),
                ),
              ),
            ),
          Align(
            alignment: child || edge || blocked
                ? const Alignment(0.9, 0)
                : const Alignment(0.23, 0),
            child: DecoratedBox(
              decoration: BoxDecoration(color: color, shape: BoxShape.circle),
              child: Padding(
                padding: const EdgeInsets.all(3),
                child: Icon(
                  icon,
                  size: 15,
                  color: blocked ? colors.onError : colors.onPrimary,
                ),
              ),
            ),
          ),
        ],
      ),
    );
  }
}
