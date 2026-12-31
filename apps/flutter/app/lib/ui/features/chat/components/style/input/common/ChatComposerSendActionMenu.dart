// ignore_for_file: file_names

import 'package:flutter/material.dart';
import 'package:operit_ui/operit_ui.dart' show OperitFontWeight;

import 'package:operit2/l10n/AppLocalization.dart';

/// Delivery choices for a draft submitted while the current turn is still busy.
enum ChatComposerSendAction { queue, guide, waitForTool }

/// Keeps one-tap queueing on the primary action and exposes explicit alternatives.
class ChatComposerSendActionMenu extends StatelessWidget {
  const ChatComposerSendActionMenu({
    super.key,
    required this.onAction,
    this.targetSize = 30,
    this.iconSize = 20,
  });

  final ValueChanged<ChatComposerSendAction> onAction;
  final double targetSize;
  final double iconSize;

  @override
  Widget build(BuildContext context) {
    final l10n = context.l10n;
    final colorScheme = Theme.of(context).colorScheme;
    // Preserve each custom entry's selection semantics and keyboard focus.
    return PopupMenuButton<ChatComposerSendAction>(
      key: const ValueKey<String>('chat.send-options'),
      tooltip: l10n.chatSendOptions,
      padding: EdgeInsets.zero,
      constraints: const BoxConstraints(minWidth: 280, maxWidth: 340),
      onSelected: onAction,
      itemBuilder: (context) {
        // This menu dispatches a one-shot action. Keep a highlight only for
        // this opening, shared by the three rows while the popup is visible.
        final highlight = ValueNotifier<ChatComposerSendAction?>(null);
        return <PopupMenuEntry<ChatComposerSendAction>>[
          _SendActionMenuItem(
            highlight: highlight,
            value: ChatComposerSendAction.queue,
            itemKey: const ValueKey<String>('chat.send-option.queue'),
            icon: Icons.schedule,
            title: l10n.chatQueueAddMessage,
            description: l10n.chatQueueAddMessageDescription,
            color: colorScheme.onSurfaceVariant,
          ),
          _SendActionMenuItem(
            highlight: highlight,
            value: ChatComposerSendAction.guide,
            itemKey: const ValueKey<String>('chat.send-option.guide'),
            icon: Icons.alt_route,
            title: l10n.chatGuideCurrentTurn,
            description: l10n.chatGuideCurrentTurnDescription,
            color: colorScheme.primary,
          ),
          _SendActionMenuItem(
            highlight: highlight,
            value: ChatComposerSendAction.waitForTool,
            itemKey: const ValueKey<String>('chat.send-option.wait-for-tool'),
            icon: Icons.schedule_send_outlined,
            title: l10n.chatWaitForTool,
            description: l10n.chatWaitForToolDescription,
            color: colorScheme.primary,
          ),
        ];
      },
      child: SizedBox(
        width: targetSize,
        height: targetSize,
        child: Icon(
          Icons.expand_more,
          size: iconSize,
          color: colorScheme.onSurfaceVariant,
        ),
      ),
    );
  }
}

class _SendActionMenuItem extends PopupMenuItem<ChatComposerSendAction> {
  _SendActionMenuItem({
    required super.value,
    required this.highlight,
    required Key itemKey,
    required IconData icon,
    required String title,
    required String description,
    required Color color,
  }) : super(
         key: itemKey,
         height: 68,
         child: Row(
           crossAxisAlignment: CrossAxisAlignment.start,
           children: <Widget>[
             Padding(
               padding: const EdgeInsets.only(top: 2),
               child: Icon(icon, size: 20, color: color),
             ),
             const SizedBox(width: 12),
             Expanded(
               child: Column(
                 mainAxisSize: MainAxisSize.min,
                 crossAxisAlignment: CrossAxisAlignment.start,
                 children: <Widget>[
                   Text(
                     title,
                     maxLines: 1,
                     overflow: TextOverflow.ellipsis,
                     style: TextStyle(
                       color: color,
                       fontWeight: OperitFontWeight.medium,
                     ),
                   ),
                   const SizedBox(height: 3),
                   ExcludeSemantics(
                     child: Text(
                       description,
                       maxLines: 2,
                       overflow: TextOverflow.ellipsis,
                       style: TextStyle(
                         color: color.withValues(alpha: 0.78),
                         fontSize: 12,
                         height: 1.25,
                       ),
                     ),
                   ),
                 ],
               ),
             ),
           ],
         ),
       );

  final ValueNotifier<ChatComposerSendAction?> highlight;

  @override
  PopupMenuItemState<ChatComposerSendAction, _SendActionMenuItem>
  createState() => _SendActionMenuItemState();
}

class _SendActionMenuItemState
    extends PopupMenuItemState<ChatComposerSendAction, _SendActionMenuItem> {
  void _highlight(bool active) {
    final highlight = widget.highlight;
    if (active) {
      highlight.value = widget.value;
    } else if (highlight.value == widget.value) {
      highlight.value = null;
    }
  }

  /// Keep Material's menu role and activation separate from the highlight.
  @override
  Widget buildSemantics({required Widget child}) {
    return ValueListenableBuilder<ChatComposerSendAction?>(
      valueListenable: widget.highlight,
      child: super.buildSemantics(child: child),
      builder: (context, highlight, item) {
        final selected = highlight == widget.value;
        return Semantics(
          selected: selected,
          onDidGainAccessibilityFocus: () => _highlight(true),
          onDidLoseAccessibilityFocus: () => _highlight(false),
          child: Focus(
            canRequestFocus: false,
            includeSemantics: false,
            onFocusChange: _highlight,
            child: MouseRegion(
              onEnter: (_) => _highlight(true),
              onExit: (_) => _highlight(false),
              child: Listener(
                onPointerDown: (_) => _highlight(true),
                onPointerCancel: (_) => _highlight(false),
                onPointerUp: (_) => _highlight(false),
                child: Ink(
                  color: selected
                      ? Theme.of(context).focusColor
                      : Colors.transparent,
                  child: item,
                ),
              ),
            ),
          ),
        );
      },
    );
  }
}
