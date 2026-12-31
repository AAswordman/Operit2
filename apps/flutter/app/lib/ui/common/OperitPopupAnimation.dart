// ignore_for_file: file_names

import 'dart:async';
import 'dart:math' as math;

import 'package:flutter/material.dart';
import 'package:flutter_miuix/miuix.dart';
import 'package:operit_ui/operit_ui.dart' show ThemeUiEngineScope;
import 'package:operit2/ui/features/chat/components/style/input/agent/AgentInputMenuPopup.dart';

/// A PopupMenuButton that uses the sidebar's anchored spring popup.
///
/// The button keeps Flutter's normal button, tooltip, and PopupMenuEntry API;
/// the popup itself uses the same container morph and surface as the sidebar
/// three-dot menu.
class OperitPopupMenuButton<T> extends PopupMenuButton<T> {
  const OperitPopupMenuButton({
    super.key,
    required super.itemBuilder,
    super.initialValue,
    super.onOpened,
    super.onSelected,
    super.onCanceled,
    super.tooltip,
    super.elevation,
    super.shadowColor,
    super.surfaceTintColor,
    super.padding,
    super.menuPadding,
    super.child,
    super.borderRadius,
    super.splashRadius,
    super.icon,
    super.iconSize,
    super.offset,
    super.enabled,
    super.shape,
    super.color,
    super.iconColor,
    super.enableFeedback,
    super.constraints,
    super.position,
    super.clipBehavior,
    super.useRootNavigator,
    super.routeSettings,
    super.style,
    super.requestFocus,
  });

  @override
  PopupMenuButtonState<T> createState() => _OperitPopupMenuButtonState<T>();
}

class _OperitPopupMenuButtonState<T> extends PopupMenuButtonState<T> {
  bool _menuOpen = false;

  @override
  void showButtonMenu() {
    if (!widget.enabled) return;
    final items = widget.itemBuilder(context);
    if (items.isEmpty) return;

    final navigator = Navigator.of(
      context,
      rootNavigator: widget.useRootNavigator,
    );
    final button = context.findRenderObject();
    final overlay = navigator.overlay?.context.findRenderObject();
    if (button is! RenderBox || overlay is! RenderBox) return;

    // showOperitPopupMenu anchors its panel at the button's lower edge.
    // Shifting the rectangle for PopupMenuPosition.under here would count the
    // button height twice and leave the panel visibly detached from the icon.
    final offset = widget.offset;
    final anchor = Rect.fromPoints(
      button.localToGlobal(offset, ancestor: overlay),
      button.localToGlobal(
        button.size.bottomRight(Offset.zero) + offset,
        ancestor: overlay,
      ),
    );

    widget.onOpened?.call();
    setState(() => _menuOpen = true);
    showOperitPopupMenu<T>(
      context,
      anchor: anchor,
      items: items,
      constraints: widget.constraints,
      useRootNavigator: widget.useRootNavigator,
      routeSettings: widget.routeSettings,
      requestFocus: widget.requestFocus,
    ).then<void>((value) {
      if (!mounted) return;
      setState(() => _menuOpen = false);
      if (value == null) {
        widget.onCanceled?.call();
      } else {
        widget.onSelected?.call(value);
      }
    });
  }

  bool get _canRequestFocus {
    final mode =
        MediaQuery.maybeNavigationModeOf(context) ?? NavigationMode.traditional;
    return switch (mode) {
      NavigationMode.traditional => widget.enabled,
      NavigationMode.directional => true,
    };
  }

  @override
  Widget build(BuildContext context) {
    final iconTheme = IconTheme.of(context);
    final popupTheme = PopupMenuTheme.of(context);
    final enableFeedback =
        widget.enableFeedback ?? popupTheme.enableFeedback ?? true;
    if (ThemeUiEngineScope.isMiuixOf(context)) {
      final tooltip =
          widget.tooltip ?? MaterialLocalizations.of(context).showMenuTooltip;
      final onPressed = widget.enabled ? showButtonMenu : null;
      return Semantics(
        expanded: _menuOpen,
        child: widget.child == null
            ? MiuixGlassIconButton(
                onPressed: onPressed,
                inheritTopBarMaterial: false,
                size: 36,
                tooltip: tooltip,
                child: IconTheme.merge(
                  data: IconThemeData(
                    size:
                        widget.iconSize ??
                        popupTheme.iconSize ??
                        iconTheme.size,
                    color:
                        widget.iconColor ??
                        popupTheme.iconColor ??
                        iconTheme.color,
                  ),
                  child:
                      widget.icon ??
                      MiuixIcon(vector: MiuixIcons.os4.more, size: 20),
                ),
              )
            : Tooltip(
                message: tooltip,
                child: MiuixPressable(
                  onPressed: onPressed,
                  feedbackType: MiuixPressFeedbackType.sink,
                  heldDown: _menuOpen,
                  borderRadius:
                      widget.borderRadius ?? BorderRadius.circular(16),
                  child: widget.child!,
                ),
              ),
      );
    }

    if (widget.child != null) {
      final child = Tooltip(
        message:
            widget.tooltip ?? MaterialLocalizations.of(context).showMenuTooltip,
        child: InkWell(
          borderRadius: widget.borderRadius,
          onTap: widget.enabled ? showButtonMenu : null,
          canRequestFocus: _canRequestFocus,
          radius: widget.splashRadius,
          enableFeedback: enableFeedback,
          child: widget.child,
        ),
      );
      if (widget.style?.tapTargetSize == MaterialTapTargetSize.padded) {
        return ConstrainedBox(
          constraints: const BoxConstraints(
            minWidth: kMinInteractiveDimension,
            minHeight: kMinInteractiveDimension,
          ),
          child: Semantics(expanded: _menuOpen, child: child),
        );
      }
      return Semantics(expanded: _menuOpen, child: child);
    }

    return Semantics(
      child: IconButton(
        icon: Semantics(
          expanded: _menuOpen,
          child: widget.icon ?? Icon(Icons.adaptive.more),
        ),
        padding: widget.padding,
        splashRadius: widget.splashRadius,
        iconSize: widget.iconSize ?? popupTheme.iconSize ?? iconTheme.size,
        color: widget.iconColor ?? popupTheme.iconColor ?? iconTheme.color,
        tooltip:
            widget.tooltip ?? MaterialLocalizations.of(context).showMenuTooltip,
        onPressed: widget.enabled ? showButtonMenu : null,
        enableFeedback: enableFeedback,
        style: widget.style,
      ),
    );
  }
}

/// Opens a PopupMenuEntry list with the exact shell and spring transition used
/// by the sidebar's three-dot menu.
Future<T?> showOperitPopupMenu<T>(
  BuildContext context, {
  required Rect anchor,
  required List<PopupMenuEntry<T>> items,
  BoxConstraints? constraints,
  bool useRootNavigator = false,
  RouteSettings? routeSettings,
  bool? requestFocus,
}) {
  assert(items.isNotEmpty);
  final transitionKey = GlobalKey<InputMenuPopupTransitionState>();
  var closing = false;

  return showGeneralDialog<T>(
    context: context,
    useRootNavigator: useRootNavigator,
    routeSettings: routeSettings,
    barrierDismissible: false,
    barrierColor: Colors.transparent,
    transitionDuration: Duration.zero,
    requestFocus: requestFocus,
    pageBuilder: (popupContext, animation, secondaryAnimation) {
      Future<void> close({T? value, VoidCallback? afterPop}) async {
        if (closing) return;
        closing = true;
        await transitionKey.currentState?.dismiss();
        if (popupContext.mounted &&
            ModalRoute.of(popupContext)?.isCurrent == true) {
          Navigator.of(popupContext).pop<T>(value);
        }
        afterPop?.call();
      }

      final media = MediaQuery.of(popupContext);
      final colors = Theme.of(popupContext).colorScheme;
      final isMiuix = ThemeUiEngineScope.isMiuixOf(popupContext);
      final miuixColors = isMiuix ? MiuixTheme.of(popupContext).colors : null;
      final below = anchor.center.dy < media.size.height / 2;
      final double maxWidth = math
          .min(
            constraints?.maxWidth ?? 280.0,
            math.max(0.0, media.size.width - 8),
          )
          .toDouble();
      final double minWidth = math
          .min(constraints?.minWidth ?? 0.0, maxWidth)
          .toDouble();
      final double width = math
          .max(minWidth, math.min(156.0, maxWidth))
          .toDouble();
      final left = (anchor.right - width)
          .clamp(4.0, math.max(4.0, media.size.width - width - 4))
          .toDouble();
      final top = below ? anchor.bottom : media.padding.top + 4;
      final bottom = below
          ? media.padding.bottom + 4
          : media.size.height - anchor.top;

      Widget buildEntry(PopupMenuEntry<T> entry) {
        if (entry is PopupMenuDivider) {
          return Divider(
            height: entry.height,
            thickness: entry.thickness,
            indent: entry.indent,
            endIndent: entry.endIndent,
            radius: entry.radius,
            color: entry.color,
          );
        }
        if (entry is! PopupMenuItem<T>) {
          return SizedBox(height: entry.height, child: entry);
        }

        final item = entry;
        final checked = item is CheckedPopupMenuItem<T> && item.checked;
        Widget child = item.child ?? const SizedBox.shrink();
        if (item is CheckedPopupMenuItem<T>) {
          child = Row(
            children: <Widget>[
              SizedBox(
                width: 16,
                child: checked ? const Icon(Icons.done, size: 16) : null,
              ),
              const SizedBox(width: 8),
              Expanded(child: child),
            ],
          );
        }
        final onTap = item.enabled
            ? () => close(value: item.value, afterPop: item.onTap)
            : null;
        final itemBody = Container(
          alignment: AlignmentDirectional.centerStart,
          constraints: BoxConstraints(minHeight: item.height),
          padding: item.padding ?? const EdgeInsets.symmetric(horizontal: 10),
          child: IconTheme.merge(
            data: IconThemeData(
              color: item.enabled
                  ? colors.onSurfaceVariant.withValues(alpha: 0.85)
                  : colors.onSurface.withValues(alpha: 0.38),
            ),
            child: DefaultTextStyle(
              style: TextStyle(
                color: item.enabled
                    ? colors.onSurface.withValues(alpha: 0.92)
                    : colors.onSurface.withValues(alpha: 0.38),
                fontSize: 12.5,
                fontWeight: FontWeight.w500,
                letterSpacing: -0.1,
              ),
              child: child,
            ),
          ),
        );
        return Semantics(
          button: true,
          enabled: item.enabled,
          child: isMiuix
              ? MiuixPressable(
                  onPressed: onTap,
                  feedbackType: MiuixPressFeedbackType.sink,
                  borderRadius: BorderRadius.circular(14),
                  child: itemBody,
                )
              : InkWell(onTap: onTap, child: itemBody),
        );
      }

      return PopScope<T>(
        canPop: false,
        onPopInvokedWithResult: (didPop, _) {
          if (!didPop) unawaited(close());
        },
        child: Stack(
          children: <Widget>[
            Positioned.fill(
              child: GestureDetector(
                behavior: HitTestBehavior.opaque,
                onTap: () => close(),
              ),
            ),
            Positioned(
              left: left,
              width: width,
              top: top,
              bottom: bottom,
              child: Align(
                alignment: below ? Alignment.topRight : Alignment.bottomRight,
                child: InputMenuPopupTransition(
                  key: transitionKey,
                  targetRect: anchor,
                  popupLeft: left,
                  popupWidth: width,
                  opensBelowAnchor: below,
                  alignment: below ? Alignment.topRight : Alignment.bottomRight,
                  child: isMiuix
                      ? MiuixSurface(
                          color: miuixColors!.surfaceContainerHigh,
                          cornerRadius: 20,
                          border: Border.all(
                            color: miuixColors.dividerLine.withValues(
                              alpha: 0.6,
                            ),
                          ),
                          shadowElevation: 16,
                          child: ClipRRect(
                            borderRadius: BorderRadius.circular(20),
                            child: SingleChildScrollView(
                              padding: const EdgeInsets.symmetric(
                                horizontal: 6,
                                vertical: 8,
                              ),
                              child: Column(
                                mainAxisSize: MainAxisSize.min,
                                children: items.map(buildEntry).toList(),
                              ),
                            ),
                          ),
                        )
                      : Material(
                          color: Color.alphaBlend(
                            colors.surfaceContainerHighest.withValues(
                              alpha: 0.75,
                            ),
                            colors.surface,
                          ),
                          elevation: 6,
                          borderRadius: BorderRadius.circular(10),
                          clipBehavior: Clip.antiAlias,
                          child: SingleChildScrollView(
                            padding: const EdgeInsets.all(4),
                            child: Column(
                              mainAxisSize: MainAxisSize.min,
                              children: items.map(buildEntry).toList(),
                            ),
                          ),
                        ),
                ),
              ),
            ),
          ],
        ),
      );
    },
  );
}
