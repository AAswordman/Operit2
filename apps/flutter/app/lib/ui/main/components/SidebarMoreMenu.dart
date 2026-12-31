import 'package:operit2/ui/features/chat/components/style/input/agent/AgentInputMenuPopup.dart';
import 'package:operit2/l10n/AppLocalization.dart';

// ignore_for_file: file_names

import 'package:flutter/material.dart';
import 'package:operit2/ui/common/OperitPopupAnimation.dart';
import 'package:operit_ui/operit_ui.dart';

@immutable
class SidebarMenuAction<T> {
  const SidebarMenuAction({
    required this.value,
    required this.icon,
    required this.label,
    this.tooltip,
    this.dividerBefore = false,
    this.danger = false,
    this.enabled = true,
  });

  final T value;
  final IconData icon;
  final String label;
  final String? tooltip;
  final bool dividerBefore;
  final bool danger;
  final bool enabled;
}

/// Shares the conversation row's menu presentation with sidebar directory rows.
class SidebarMoreMenuButton<T> extends StatelessWidget {
  const SidebarMoreMenuButton({
    super.key,
    required this.actions,
    required this.onSelected,
    required this.color,
    this.tooltip,
    this.onMenuOpenChanged,
    this.compact = false,
    this.child,
  });

  final List<SidebarMenuAction<T>> actions;
  final ValueChanged<T> onSelected;
  final Color color;
  final String? tooltip;
  final ValueChanged<bool>? onMenuOpenChanged;
  final bool compact;
  final Widget? child;

  @override
  Widget build(BuildContext context) {
    final side = compact ? 20.0 : 24.0;
    return Tooltip(
      message: tooltip ?? context.l10n.localModelsMoreActions,
      child: SizedBox.square(
        dimension: side,
        child: InkWell(
          borderRadius: BorderRadius.circular(6),
          onTap: () async {
            final box = context.findRenderObject()! as RenderBox;
            final anchor = box.localToGlobal(Offset.zero) & box.size;
            onMenuOpenChanged?.call(true);
            T? result;
            try {
              result = await _openMoreMenu(context, anchor, actions);
            } finally {
              if (context.mounted) onMenuOpenChanged?.call(false);
            }
            if (context.mounted && result != null) onSelected(result);
          },
          child:
              child ??
              ThemeHistoryMoreGlyph(color: color, side: side, compact: compact),
        ),
      ),
    );
  }
}

Future<T?> _openMoreMenu<T>(
  BuildContext context,
  Rect anchor,
  List<SidebarMenuAction<T>> actions,
) {
  if (ThemeUiEngineScope.isMiuixOf(context)) {
    return showOperitPopupMenu<T>(
      context,
      anchor: anchor,
      useRootNavigator: true,
      constraints: const BoxConstraints(minWidth: 192, maxWidth: 280),
      items: buildSidebarMenuItems(context, actions),
    );
  }
  final key = GlobalKey<InputMenuPopupTransitionState>();
  var closing = false;
  return showGeneralDialog<T>(
    context: context,
    barrierColor: Colors.transparent,
    transitionDuration: Duration.zero,
    pageBuilder: (ctx, animation, secondary) {
      Future<void> close([T? value]) async {
        if (closing) return;
        closing = true;
        await key.currentState?.dismiss();
        if (ctx.mounted && ModalRoute.of(ctx)?.isCurrent == true)
          Navigator.pop(ctx, value);
      }

      final media = MediaQuery.of(ctx);
      final colors = Theme.of(ctx).colorScheme;
      final below = anchor.center.dy < media.size.height / 2;
      final left = (anchor.right - 156)
          .clamp(4.0, (media.size.width - 160).clamp(4.0, double.infinity))
          .toDouble();
      final top = below ? anchor.bottom : media.padding.top + 4;
      final bottom = below
          ? media.padding.bottom + 4
          : media.size.height - anchor.top;
      return Stack(
        children: [
          Positioned.fill(
            child: GestureDetector(
              behavior: HitTestBehavior.opaque,
              onTap: () => close(),
            ),
          ),
          Positioned(
            left: left,
            width: 156,
            top: top,
            bottom: bottom,
            child: Align(
              alignment: below ? Alignment.topRight : Alignment.bottomRight,
              child: InputMenuPopupTransition(
                key: key,
                targetRect: anchor,
                popupLeft: left,
                popupWidth: 156,
                opensBelowAnchor: below,
                alignment: below ? Alignment.topRight : Alignment.bottomRight,
                child: Material(
                  color: Color.alphaBlend(
                    colors.surfaceContainerHighest.withValues(alpha: 0.75),
                    colors.surface,
                  ),
                  elevation: 6,
                  borderRadius: BorderRadius.circular(10),
                  clipBehavior: Clip.antiAlias,
                  child: SingleChildScrollView(
                    padding: const EdgeInsets.all(4),
                    child: Column(
                      mainAxisSize: MainAxisSize.min,
                      children: [
                        for (final item in buildSidebarMenuItems(ctx, actions))
                          if (item is PopupMenuItem<T>)
                            InkWell(
                              onTap: item.enabled
                                  ? () => close(item.value)
                                  : null,
                              child: Container(
                                alignment: Alignment.centerLeft,
                                height: 32,
                                padding: const EdgeInsets.symmetric(
                                  horizontal: 10,
                                ),
                                child: item.child,
                              ),
                            )
                          else
                            const Divider(height: 8),
                      ],
                    ),
                  ),
                ),
              ),
            ),
          ),
        ],
      );
    },
  );
}

/// Opens the sidebar's compact menu at a pointer or button position.
Future<T?> showSidebarContextMenu<T>(
  BuildContext context, {
  required Offset position,
  required List<SidebarMenuAction<T>> actions,
  BoxConstraints constraints = const BoxConstraints(
    minWidth: 118,
    maxWidth: 156,
  ),
}) {
  final overlay =
      Navigator.of(context).overlay!.context.findRenderObject()! as RenderBox;
  final localPosition = overlay.globalToLocal(position);
  return showOperitPopupMenu<T>(
    context,
    anchor: Rect.fromLTWH(localPosition.dx, localPosition.dy, 24, 24),
    constraints: constraints,
    items: buildSidebarMenuItems(context, actions),
  );
}

List<PopupMenuEntry<T>> buildSidebarMenuItems<T>(
  BuildContext context,
  List<SidebarMenuAction<T>> actions,
) {
  final colorScheme = Theme.of(context).colorScheme;
  return [
    for (final action in actions) ...<PopupMenuEntry<T>>[
      if (action.dividerBefore) const PopupMenuDivider(height: 8),
      PopupMenuItem<T>(
        value: action.value,
        enabled: action.enabled,
        height: ThemeUiEngineScope.isMiuixOf(context) ? 44 : 32,
        padding: const EdgeInsets.symmetric(horizontal: 10),
        child: Tooltip(
          message: action.tooltip ?? '',
          child: Row(
            mainAxisSize: MainAxisSize.min,
            children: <Widget>[
              Icon(
                action.icon,
                size: 14.5,
                color: !action.enabled
                    ? colorScheme.onSurface.withValues(alpha: 0.38)
                    : action.danger
                    ? colorScheme.error.withValues(alpha: 0.90)
                    : colorScheme.onSurfaceVariant.withValues(alpha: 0.85),
              ),
              const SizedBox(width: 9),
              Flexible(
                child: Text(
                  action.label,
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                  style: TextStyle(
                    fontSize: 12.5,
                    fontWeight: OperitFontWeight.medium,
                    color: !action.enabled
                        ? colorScheme.onSurface.withValues(alpha: 0.38)
                        : action.danger
                        ? colorScheme.error.withValues(alpha: 0.90)
                        : colorScheme.onSurface.withValues(alpha: 0.92),
                    letterSpacing: -0.1,
                  ),
                ),
              ),
            ],
          ),
        ),
      ),
    ],
  ];
}
