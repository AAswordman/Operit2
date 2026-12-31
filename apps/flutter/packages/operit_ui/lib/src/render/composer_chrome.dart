import '../fonts/operit_font_weight.dart';
import 'package:flutter/material.dart';
import 'package:flutter/physics.dart';
import 'package:flutter/services.dart';
import 'package:flutter_miuix/miuix.dart';

import '../assets/theme_asset_resolver.dart';
import 'miuix_theme_bridge.dart';

/// Width of the outline around the Classic composer's text field.
const double _classicOutlineWidth = 1;

/// Side of the settings control that precedes the text inside the Classic
/// composer's text field.
const double _classicSettingsExtent = 34;

/// Offset of the first text line inside the Agent composer's content box.
const Offset themeAgentComposerTextOrigin = Offset(16, 10);

/// Offset of the first text line inside the Classic composer's content box,
/// counted past its outline and the settings control before the text.
const Offset themeClassicComposerTextOrigin = Offset(
  _classicOutlineWidth + 14 + _classicSettingsExtent,
  _classicOutlineWidth + 9,
);

class ThemeComposerHorizontalVisibility extends StatelessWidget {
  const ThemeComposerHorizontalVisibility({
    super.key,
    required this.width,
    required this.height,
    required this.visible,
    required this.alignment,
    required this.child,
  });
  final double width;
  final double height;
  final bool visible;
  final AlignmentGeometry alignment;
  final Widget child;
  @override
  Widget build(BuildContext context) => ClipRect(
    child: AnimatedContainer(
      width: visible ? width : 0,
      height: height,
      duration: ThemeUiEngineScope.motionOf(context).detailSwitchDuration,
      curve: ThemeUiEngineScope.motionOf(context).pageCurve,
      alignment: alignment,
      child: OverflowBox(
        alignment: alignment,
        minWidth: width,
        maxWidth: width,
        minHeight: height,
        maxHeight: height,
        child: child,
      ),
    ),
  );
}

/// Builds the standard selection toolbar for a composer editor.
Widget _composerContextMenu(BuildContext context, EditableTextState editor) {
  if (SystemContextMenu.isSupportedByField(editor)) {
    return SystemContextMenu.editableText(editableTextState: editor);
  }
  return AdaptiveTextSelectionToolbar.editableText(editableTextState: editor);
}

/// Shared Classic editor, including outline, inline settings and expansion.
class ThemeClassicComposerTextEditor extends StatelessWidget {
  /// Creates the classic editor with the configured surface transparency.
  const ThemeClassicComposerTextEditor({
    super.key,
    required this.controller,
    required this.focusNode,
    required this.hintText,
    required this.inputExpanded,
    required this.readOnly,
    required this.hasDraftText,
    required this.transparentSurface,
    required this.settings,
    this.settingsRightMargin = 8,
    this.onSubmitted,
    required this.onToggleExpansion,
    required this.expandTooltip,
    required this.collapseTooltip,
    this.contentInsertionConfiguration,
    this.contextMenuBuilder = _composerContextMenu,
  });
  final TextEditingController controller;
  final FocusNode focusNode;
  final String hintText;
  final bool inputExpanded;
  final bool readOnly;
  final bool hasDraftText;
  final bool transparentSurface;
  final Widget settings;
  final double settingsRightMargin;
  // IME submission can mean candidate confirmation; chat composers send
  // through hardware shortcuts or the send button instead of this callback.
  final ValueChanged<String>? onSubmitted;
  final VoidCallback onToggleExpansion;
  final String expandTooltip;
  final String collapseTooltip;
  final ContentInsertionConfiguration? contentInsertionConfiguration;
  final EditableTextContextMenuBuilder contextMenuBuilder;

  /// Builds the editor without covering the transparent composer surface.
  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    final miuix = ThemeUiEngineScope.isMiuixOf(context);
    final inputBorder = miuix
        ? OutlineInputBorder(
            borderRadius: BorderRadius.circular(22),
            borderSide: BorderSide.none,
          )
        : OutlineInputBorder(
            borderRadius: BorderRadius.circular(14),
            borderSide: BorderSide(
              color: scheme.outline.withValues(
                alpha: hasDraftText ? 0.68 : 0.42,
              ),
            ),
          );
    return Stack(
      children: <Widget>[
        TextField(
          key: const ValueKey<String>('chat.input'),
          controller: controller,
          focusNode: focusNode,
          minLines: inputExpanded ? 10 : 1,
          maxLines: inputExpanded ? 16 : 5,
          readOnly: readOnly,
          textInputAction: TextInputAction.newline,
          contentInsertionConfiguration: contentInsertionConfiguration,
          contextMenuBuilder: contextMenuBuilder,
          style: theme.textTheme.bodyMedium?.copyWith(height: 20 / 14),
          decoration: InputDecoration(
            hintText: hintText,
            hintStyle: theme.textTheme.bodyMedium?.copyWith(
              color: scheme.onSurfaceVariant,
            ),
            filled: !transparentSurface,
            fillColor: transparentSurface
                ? Colors.transparent
                : miuix
                ? MiuixTheme.of(context).colors.surfaceContainerHigh
                : scheme.surface.withValues(alpha: 0.84),
            border: inputBorder,
            enabledBorder: inputBorder,
            focusedBorder: inputBorder.copyWith(
              borderSide: BorderSide(color: scheme.primary, width: 1.2),
            ),
            contentPadding: EdgeInsets.fromLTRB(
              themeClassicComposerTextOrigin.dx -
                  _classicOutlineWidth -
                  _classicSettingsExtent +
                  (inputExpanded ? 0 : settingsRightMargin - 8),
              themeClassicComposerTextOrigin.dy - _classicOutlineWidth,
              44,
              9,
            ),
            prefixIconConstraints: const BoxConstraints(
              minWidth: 0,
              minHeight: _classicSettingsExtent,
            ),
            prefixIcon: ThemeComposerHorizontalVisibility(
              width: _classicSettingsExtent,
              height: _classicSettingsExtent,
              visible: !inputExpanded,
              alignment: AlignmentDirectional.centerStart,
              child: settings,
            ),
          ),
          onSubmitted: onSubmitted,
        ),
        PositionedDirectional(
          top: 0,
          end: 4,
          child: ThemeComposerIconTarget(
            icon: inputExpanded ? Icons.fullscreen_exit : Icons.fullscreen,
            color: scheme.onSurfaceVariant,
            onTap: onToggleExpansion,
            size: 18,
            targetSize: 34,
            tooltip: inputExpanded ? collapseTooltip : expandTooltip,
          ),
        ),
      ],
    );
  }
}

/// Shared Classic editor/action-row geometry. Runtime wrappers stay in slots.
class ThemeClassicComposerBody extends StatelessWidget {
  const ThemeClassicComposerBody({
    super.key,
    required this.inputExpanded,
    required this.editor,
    required this.attachment,
    required this.action,
    this.actionWidth = 36,
  });
  final bool inputExpanded;
  final Widget editor;
  final Widget attachment;
  final Widget action;
  final double actionWidth;
  @override
  Widget build(BuildContext context) => AnimatedSize(
    duration: ThemeUiEngineScope.motionOf(context).composerResizeDuration,
    reverseDuration: ThemeUiEngineScope.motionOf(
      context,
    ).composerCollapseDuration,
    curve: ThemeUiEngineScope.motionOf(context).composerCurve,
    alignment: Alignment.bottomCenter,
    child: Row(
      crossAxisAlignment: CrossAxisAlignment.end,
      children: <Widget>[
        Expanded(child: editor),
        ThemeComposerHorizontalVisibility(
          width: 50 + actionWidth,
          height: 36,
          visible: !inputExpanded,
          alignment: AlignmentDirectional.centerEnd,
          child: Row(
            mainAxisSize: MainAxisSize.min,
            children: <Widget>[
              const SizedBox(width: 8),
              attachment,
              const SizedBox(width: 8),
              action,
            ],
          ),
        ),
      ],
    ),
  );
}

/// Shared model identity using the active font's actual x-height and cap height.
class ThemeComposerModelIdentity extends StatelessWidget {
  const ThemeComposerModelIdentity({
    super.key,
    required this.label,
    required this.style,
    required this.chevronColor,
    required this.expanded,
    this.logoBuilder,
    this.badge,
    this.badgeColor,
  }) : assert(badge == null || badgeColor != null, 'a badge needs a color');
  final String label;
  final TextStyle style;
  final Color chevronColor;
  final bool expanded;
  final Widget Function(double size)? logoBuilder;

  /// A short note after the label, such as the model's thinking level; `null`
  /// shows none.
  final String? badge;
  final Color? badgeColor;

  @override
  Widget build(BuildContext context) {
    TextPainter probe(String glyph) => TextPainter(
      text: TextSpan(text: glyph, style: style),
      textDirection: Directionality.of(context),
      maxLines: 1,
      strutStyle: StrutStyle.fromTextStyle(
        style,
        forceStrutHeight: true,
        height: 1,
      ),
    )..layout();
    final line = probe('Hg');
    final xProbe = probe('x');
    final capProbe = probe('H');
    late final double lineHeight;
    late final double xCenter;
    late final double markSize;
    try {
      final xBoxes = xProbe.getBoxesForSelection(
        const TextSelection(baseOffset: 0, extentOffset: 1),
      );
      final capBoxes = capProbe.getBoxesForSelection(
        const TextSelection(baseOffset: 0, extentOffset: 1),
      );
      lineHeight = line.height;
      if (!lineHeight.isFinite ||
          lineHeight < 1 ||
          xBoxes.isEmpty ||
          capBoxes.isEmpty) {
        throw StateError('Composer font has no measurable H/x glyph metrics');
      }
      xCenter = (xBoxes.first.top + xBoxes.first.bottom) / 2;
      markSize = (capBoxes.first.bottom - capBoxes.first.top)
          .clamp(1.0, lineHeight)
          .toDouble();
      if (!xCenter.isFinite || !markSize.isFinite) {
        throw StateError('Composer font metrics are not finite');
      }
    } finally {
      line.dispose();
      xProbe.dispose();
      capProbe.dispose();
    }
    final extra = lineHeight - markSize;
    final markAlignment = extra.abs() < 0.001
        ? Alignment.center
        : Alignment(0, 2 * (xCenter - markSize / 2) / extra - 1);
    Widget mark(Widget child) => SizedBox(
      width: markSize,
      height: lineHeight,
      child: Align(
        alignment: markAlignment,
        child: SizedBox(width: markSize, height: markSize, child: child),
      ),
    );
    final badgeText = badge;
    final badgeStyle = style.copyWith(
      color: badgeColor,
      fontWeight: OperitFontWeight.bold,
    );
    var badgeWidth = 0.0;
    if (badgeText != null) {
      final badgeProbe = TextPainter(
        text: TextSpan(text: badgeText, style: badgeStyle),
        textDirection: Directionality.of(context),
        maxLines: 1,
      )..layout();
      badgeWidth = badgeProbe.width + 5;
      badgeProbe.dispose();
    }
    return LayoutBuilder(
      builder: (context, constraints) {
        final reserved =
            (logoBuilder != null ? markSize + 4 : 0) +
            4 +
            markSize +
            badgeWidth;
        if (!constraints.maxWidth.isFinite) {
          throw StateError('Composer model selector requires bounded width');
        }
        final textMax = (constraints.maxWidth - reserved)
            .clamp(24.0, 220.0)
            .toDouble();
        return Row(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.start,
          children: <Widget>[
            if (logoBuilder != null) ...<Widget>[
              ExcludeSemantics(child: mark(logoBuilder!(markSize))),
              const SizedBox(width: 4),
            ],
            ConstrainedBox(
              constraints: BoxConstraints(maxWidth: textMax),
              child: Text(
                label,
                maxLines: 1,
                overflow: TextOverflow.ellipsis,
                style: style,
                strutStyle: StrutStyle.fromTextStyle(
                  style,
                  forceStrutHeight: true,
                  height: 1,
                ),
              ),
            ),
            if (badgeText != null) ...<Widget>[
              const SizedBox(width: 5),
              Text(
                badgeText,
                maxLines: 1,
                style: badgeStyle,
                strutStyle: StrutStyle.fromTextStyle(
                  badgeStyle,
                  forceStrutHeight: true,
                  height: 1,
                ),
              ),
            ],
            const SizedBox(width: 4),
            mark(
              AnimatedRotation(
                turns: expanded ? 0.5 : 0,
                duration: const Duration(milliseconds: 280),
                curve: Curves.easeOutBack,
                child: Icon(
                  Icons.keyboard_arrow_down,
                  size: markSize,
                  color: chevronColor,
                ),
              ),
            ),
          ],
        );
      },
    );
  }
}

/// Shared paint for a provider's explicit initial.
class ThemeComposerProviderInitial extends StatelessWidget {
  const ThemeComposerProviderInitial({
    super.key,
    required this.initial,
    required this.size,
  });
  final String initial;
  final double size;
  @override
  Widget build(BuildContext context) => Text(
    initial,
    textAlign: TextAlign.center,
    style: Theme.of(context).textTheme.titleSmall?.copyWith(
      fontWeight: OperitFontWeight.bold,
      fontSize: size * 0.78,
      height: 1,
      color: Theme.of(context).colorScheme.onSurfaceVariant,
    ),
  );
}

/// Shared tappable model selector shell. The caller supplies provider data.
class ThemeComposerModelSelector extends StatefulWidget {
  const ThemeComposerModelSelector({
    super.key,
    required this.identity,
    required this.expanded,
    required this.onTap,
    this.customChrome = false,
  });
  final Widget identity;
  final bool expanded;
  final VoidCallback? onTap;

  /// Lets the identity supply the surface while sharing the press animation.
  final bool customChrome;

  @override
  State<ThemeComposerModelSelector> createState() =>
      _ThemeComposerModelSelectorState();
}

class _ThemeComposerModelSelectorState extends State<ThemeComposerModelSelector>
    with SingleTickerProviderStateMixin {
  static const SpringDescription _releaseSpring = SpringDescription(
    mass: 1.0,
    stiffness: 520.0,
    damping: 20.0,
  );

  late final AnimationController _scaleController;
  bool _pressed = false;

  @override
  void initState() {
    super.initState();
    _scaleController = AnimationController.unbounded(vsync: this, value: 1.0);
  }

  @override
  void didUpdateWidget(covariant ThemeComposerModelSelector oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.expanded != widget.expanded &&
        !_pressed &&
        !MediaQuery.disableAnimationsOf(context)) {
      _scaleController.animateWith(
        SpringSimulation(
          _releaseSpring,
          _scaleController.value,
          1.0,
          widget.expanded ? 1.8 : -1.4,
          tolerance: const Tolerance(distance: 0.001, velocity: 0.01),
        ),
      );
    }
  }

  @override
  void dispose() {
    _scaleController.dispose();
    super.dispose();
  }

  void _handleTapDown() {
    if (_pressed) return;
    setState(() => _pressed = true);
    HapticFeedback.selectionClick();
    if (MediaQuery.disableAnimationsOf(context)) {
      _scaleController.value = 0.92;
      return;
    }
    _scaleController.animateTo(
      0.92,
      duration: const Duration(milliseconds: 80),
      curve: Curves.easeOutQuad,
    );
  }

  void _handleRelease() {
    if (!_pressed) return;
    setState(() => _pressed = false);
    if (MediaQuery.disableAnimationsOf(context)) {
      _scaleController.value = 1.0;
      return;
    }
    _scaleController.animateWith(
      SpringSimulation(
        _releaseSpring,
        _scaleController.value,
        1.0,
        1.4,
        tolerance: const Tolerance(distance: 0.001, velocity: 0.01),
      ),
    );
  }

  @override
  Widget build(BuildContext context) {
    final scheme = Theme.of(context).colorScheme;
    const radius = BorderRadius.all(Radius.circular(12));
    final enabled = widget.onTap != null;
    if (ThemeUiEngineScope.isMiuixOf(context)) {
      final colors = MiuixTheme.of(context).colors;
      return MiuixPressable(
        onPressed: widget.onTap,
        feedbackType: MiuixPressFeedbackType.sink,
        borderRadius: BorderRadius.circular(18),
        heldDown: widget.expanded,
        child: AnimatedContainer(
          duration: ThemeUiEngineScope.motionOf(context).resizeHandleDuration,
          curve: MiuixMotion.standardDecelerate,
          constraints: const BoxConstraints(maxWidth: 220),
          padding: widget.customChrome
              ? EdgeInsets.zero
              : const EdgeInsets.symmetric(horizontal: 10, vertical: 6),
          decoration: BoxDecoration(
            borderRadius: BorderRadius.circular(18),
            color: widget.expanded && !widget.customChrome
                ? colors.primaryContainer
                : Colors.transparent,
          ),
          child: widget.identity,
        ),
      );
    }
    final shape = widget.customChrome
        ? const StadiumBorder()
        : const RoundedRectangleBorder(borderRadius: radius);
    return AnimatedBuilder(
      animation: _scaleController,
      builder: (context, child) {
        return Transform.scale(scale: _scaleController.value, child: child);
      },
      child: AnimatedContainer(
        duration: const Duration(milliseconds: 240),
        curve: Curves.easeOutCubic,
        decoration: widget.customChrome
            ? null
            : BoxDecoration(
                color: widget.expanded
                    ? scheme.primary.withValues(alpha: 0.14)
                    : _pressed
                    ? scheme.onSurface.withValues(alpha: 0.09)
                    : Colors.transparent,
                borderRadius: radius,
                border: Border.all(
                  color: widget.expanded
                      ? scheme.primary.withValues(alpha: 0.50)
                      : Colors.transparent,
                  width: 1,
                ),
                boxShadow: widget.expanded
                    ? <BoxShadow>[
                        BoxShadow(
                          color: scheme.primary.withValues(alpha: 0.16),
                          blurRadius: 10,
                          spreadRadius: 0,
                        ),
                      ]
                    : null,
              ),
        child: Material(
          type: MaterialType.transparency,
          shape: shape,
          clipBehavior: Clip.antiAlias,
          child: InkWell(
            customBorder: shape,
            splashFactory: NoSplash.splashFactory,
            overlayColor: WidgetStateProperty.resolveWith((states) {
              if (states.contains(WidgetState.pressed)) {
                return scheme.onSurface.withValues(alpha: 0.10);
              }
              if (states.contains(WidgetState.hovered) ||
                  states.contains(WidgetState.focused)) {
                return scheme.onSurface.withValues(alpha: 0.07);
              }
              return Colors.transparent;
            }),
            onTapDown: enabled ? (_) => _handleTapDown() : null,
            onTapUp: enabled ? (_) => _handleRelease() : null,
            onTapCancel: enabled ? _handleRelease : null,
            onTap: widget.onTap,
            child: ConstrainedBox(
              constraints: const BoxConstraints(maxWidth: 220),
              child: Padding(
                padding: widget.customChrome
                    ? EdgeInsets.zero
                    : const EdgeInsets.symmetric(horizontal: 10, vertical: 6),
                child: widget.identity,
              ),
            ),
          ),
        ),
      ),
    );
  }
}

/// Shared Agent composer layout with runtime behavior supplied through slots.
class ThemeAgentComposerBody extends StatelessWidget {
  const ThemeAgentComposerBody({
    super.key,
    required this.editor,
    required this.modelSelector,
    required this.settings,
    required this.attachment,
    required this.action,
    this.settingsRightMargin = 8,
    this.attachments = const <Widget>[],
  });
  final Widget editor;
  final Widget modelSelector;
  final Widget settings;
  final double settingsRightMargin;
  final Widget attachment;
  final Widget action;
  final List<Widget> attachments;
  @override
  Widget build(BuildContext context) => Column(
    mainAxisSize: MainAxisSize.min,
    children: <Widget>[
      ...attachments,
      editor,
      const SizedBox(height: 8),
      Row(
        children: <Widget>[
          Expanded(
            child: Align(alignment: Alignment.centerLeft, child: modelSelector),
          ),
          const SizedBox(width: 6),
          settings,
          SizedBox(width: settingsRightMargin),
          attachment,
          const SizedBox(width: 6),
          action,
        ],
      ),
    ],
  );
}

/// Shared text editor geometry for the Agent composer and the Studio fixture.
class ThemeComposerTextEditor extends StatelessWidget {
  const ThemeComposerTextEditor({
    super.key,
    required this.controller,
    required this.focusNode,
    required this.hintText,
    required this.inputExpanded,
    required this.readOnly,
    this.onSubmitted,
    required this.onToggleExpansion,
    required this.expandTooltip,
    required this.collapseTooltip,
    this.contentInsertionConfiguration,
    this.contextMenuBuilder = _composerContextMenu,
  });

  final TextEditingController controller;
  final FocusNode focusNode;
  final String hintText;
  final bool inputExpanded;
  final bool readOnly;
  // IME submission can mean candidate confirmation; chat composers send
  // through hardware shortcuts or the send button instead of this callback.
  final ValueChanged<String>? onSubmitted;
  final VoidCallback onToggleExpansion;
  final String expandTooltip;
  final String collapseTooltip;
  final ContentInsertionConfiguration? contentInsertionConfiguration;
  final EditableTextContextMenuBuilder contextMenuBuilder;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    return AnimatedSize(
      duration: ThemeUiEngineScope.motionOf(context).composerResizeDuration,
      reverseDuration: ThemeUiEngineScope.motionOf(
        context,
      ).composerCollapseDuration,
      curve: ThemeUiEngineScope.motionOf(context).composerCurve,
      alignment: Alignment.bottomCenter,
      child: Stack(
        children: <Widget>[
          TextField(
            key: const ValueKey<String>('chat.input'),
            controller: controller,
            focusNode: focusNode,
            minLines: inputExpanded ? 10 : 1,
            maxLines: inputExpanded ? 16 : 6,
            enabled: true,
            readOnly: readOnly,
            textInputAction: TextInputAction.newline,
            contentInsertionConfiguration: contentInsertionConfiguration,
            contextMenuBuilder: contextMenuBuilder,
            style: ThemeUiEngineScope.isMiuixOf(context)
                ? MiuixTheme.of(context).textStyles.body1.copyWith(
                    color: scheme.onSurface,
                    height: 1.35,
                  )
                : theme.textTheme.bodyMedium?.copyWith(height: 20 / 14),
            decoration: InputDecoration(
              hintText: hintText,
              hintStyle: theme.textTheme.bodyMedium?.copyWith(
                color: scheme.onSurfaceVariant,
              ),
              filled: false,
              fillColor: Colors.transparent,
              border: InputBorder.none,
              enabledBorder: InputBorder.none,
              focusedBorder: InputBorder.none,
              contentPadding: EdgeInsets.fromLTRB(
                themeAgentComposerTextOrigin.dx,
                themeAgentComposerTextOrigin.dy,
                48,
                8,
              ),
            ),
            onSubmitted: onSubmitted,
          ),
          PositionedDirectional(
            top: 0,
            end: 4,
            child: ThemeComposerIconTarget(
              icon: inputExpanded ? Icons.fullscreen_exit : Icons.fullscreen,
              color: scheme.onSurfaceVariant,
              onTap: onToggleExpansion,
              tooltip: inputExpanded ? collapseTooltip : expandTooltip,
            ),
          ),
        ],
      ),
    );
  }
}

/// Shared hit target for small composer controls with unified spring micro-interactions.
class ThemeComposerIconTarget extends StatefulWidget {
  const ThemeComposerIconTarget({
    super.key,
    required this.icon,
    required this.color,
    required this.onTap,
    required this.tooltip,
    this.iconWidget,
    this.imageAsset,
    this.imageSize,
    this.size = 20,
    this.targetSize = 36,
    this.active = false,
    this.activeTurns = 0.0,
  });

  final IconData icon;
  final Color color;
  final VoidCallback? onTap;
  final String tooltip;
  final Widget? iconWidget;
  final String? imageAsset;
  final double? imageSize;
  final double size;
  final double targetSize;
  final bool active;
  final double activeTurns;

  @override
  State<ThemeComposerIconTarget> createState() =>
      _ThemeComposerIconTargetState();
}

class _ThemeComposerIconTargetState extends State<ThemeComposerIconTarget>
    with SingleTickerProviderStateMixin {
  static const SpringDescription _releaseSpring = SpringDescription(
    mass: 1.0,
    stiffness: 520.0,
    damping: 20.0,
  );

  late final AnimationController _scaleController;
  bool _pressed = false;

  @override
  void initState() {
    super.initState();
    _scaleController = AnimationController.unbounded(vsync: this, value: 1.0);
  }

  @override
  void didUpdateWidget(covariant ThemeComposerIconTarget oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.active != widget.active &&
        !_pressed &&
        !MediaQuery.disableAnimationsOf(context)) {
      _scaleController.animateWith(
        SpringSimulation(
          _releaseSpring,
          _scaleController.value,
          1.0,
          widget.active ? 1.8 : -1.4,
          tolerance: const Tolerance(distance: 0.001, velocity: 0.01),
        ),
      );
    }
  }

  @override
  void dispose() {
    _scaleController.dispose();
    super.dispose();
  }

  void _handleTapDown() {
    if (_pressed) return;
    setState(() => _pressed = true);
    HapticFeedback.selectionClick();
    if (MediaQuery.disableAnimationsOf(context)) {
      _scaleController.value = 0.88;
      return;
    }
    _scaleController.animateTo(
      0.88,
      duration: const Duration(milliseconds: 75),
      curve: Curves.easeOutQuad,
    );
  }

  void _handleRelease() {
    if (!_pressed) return;
    setState(() => _pressed = false);
    if (MediaQuery.disableAnimationsOf(context)) {
      _scaleController.value = 1.0;
      return;
    }
    _scaleController.animateWith(
      SpringSimulation(
        _releaseSpring,
        _scaleController.value,
        1.0,
        1.5,
        tolerance: const Tolerance(distance: 0.001, velocity: 0.01),
      ),
    );
  }

  @override
  Widget build(BuildContext context) {
    final scheme = Theme.of(context).colorScheme;
    final hasImage = widget.imageAsset != null && widget.imageAsset!.isNotEmpty;
    final visualSize = hasImage
        ? (widget.imageSize ?? widget.size)
        : widget.size;
    final effectiveTargetSize = visualSize > widget.targetSize
        ? visualSize
        : widget.targetSize;
    final enabled = widget.onTap != null;
    final useMiuix = ThemeUiEngineScope.isMiuixOf(context);

    Widget visual = hasImage
        ? SizedBox(
            width: visualSize,
            height: visualSize,
            child: ResolvedThemeImage(
              resolver: ThemeAssetScope.of(context),
              reference: widget.imageAsset!,
              fit: BoxFit.contain,
            ),
          )
        : (widget.iconWidget ??
              Icon(widget.icon, size: widget.size, color: widget.color));

    if (widget.activeTurns != 0.0) {
      visual = AnimatedRotation(
        turns: widget.active ? widget.activeTurns : 0.0,
        duration: const Duration(milliseconds: 280),
        curve: Curves.easeOutBack,
        child: visual,
      );
    }

    if (useMiuix && !hasImage) {
      Widget content;
      if (widget.iconWidget != null) {
        content = widget.iconWidget!;
        if (widget.activeTurns != 0.0) {
          content = AnimatedRotation(
            turns: widget.active ? widget.activeTurns : 0.0,
            duration: const Duration(milliseconds: 280),
            curve: Curves.easeOutBack,
            child: content,
          );
        }
      } else {
        final vector = miuixOs4VectorForIcon(widget.icon);
        final iconWidget = vector != null
            ? MiuixIcon(vector: vector, size: widget.size, tint: widget.color)
            : MiuixIcon(
                icon: widget.icon,
                size: widget.size,
                tint: widget.color,
              );
        content = widget.activeTurns != 0.0
            ? AnimatedRotation(
                turns: widget.active ? widget.activeTurns : 0.0,
                duration: const Duration(milliseconds: 280),
                curve: Curves.easeOutBack,
                child: iconWidget,
              )
            : iconWidget;
      }
      return SizedBox(
        width: effectiveTargetSize,
        height: effectiveTargetSize,
        child: Center(
          child: MiuixGlassIconButton(
            onPressed: widget.onTap,
            inheritTopBarMaterial: false,
            size: effectiveTargetSize,
            fill: widget.active ? scheme.primary.withValues(alpha: 0.14) : null,
            tooltip: widget.tooltip.isEmpty ? null : widget.tooltip,
            semanticLabel: widget.tooltip.isEmpty ? null : widget.tooltip,
            child: content,
          ),
        ),
      );
    }

    return Tooltip(
      message: widget.tooltip,
      child: AnimatedBuilder(
        animation: _scaleController,
        builder: (context, child) =>
            Transform.scale(scale: _scaleController.value, child: child),
        child: AnimatedContainer(
          duration: const Duration(milliseconds: 220),
          curve: Curves.easeOutCubic,
          width: effectiveTargetSize,
          height: effectiveTargetSize,
          decoration: BoxDecoration(
            shape: BoxShape.circle,
            color: widget.active
                ? scheme.primary.withValues(alpha: 0.14)
                : _pressed
                ? scheme.onSurface.withValues(alpha: 0.09)
                : Colors.transparent,
            border: Border.all(
              color: widget.active
                  ? scheme.primary.withValues(alpha: 0.50)
                  : Colors.transparent,
              width: 1,
            ),
            boxShadow: widget.active
                ? <BoxShadow>[
                    BoxShadow(
                      color: scheme.primary.withValues(alpha: 0.16),
                      blurRadius: 10,
                      spreadRadius: 0,
                    ),
                  ]
                : null,
          ),
          child: Material(
            type: MaterialType.transparency,
            shape: const CircleBorder(),
            clipBehavior: Clip.antiAlias,
            child: InkWell(
              customBorder: const CircleBorder(),
              splashFactory: NoSplash.splashFactory,
              overlayColor: WidgetStateProperty.resolveWith((states) {
                if (states.contains(WidgetState.pressed)) {
                  return scheme.onSurface.withValues(alpha: 0.10);
                }
                if (states.contains(WidgetState.hovered) ||
                    states.contains(WidgetState.focused)) {
                  return scheme.onSurface.withValues(alpha: 0.07);
                }
                return Colors.transparent;
              }),
              onTapDown: enabled ? (_) => _handleTapDown() : null,
              onTapUp: enabled ? (_) => _handleRelease() : null,
              onTapCancel: enabled ? _handleRelease : null,
              onTap: widget.onTap,
              child: Center(child: visual),
            ),
          ),
        ),
      ),
    );
  }
}

/// Applies springy tactile press compression without stealing ink/scroll gestures.
class ThemeComposerTactilePress extends StatefulWidget {
  const ThemeComposerTactilePress({
    super.key,
    required this.child,
    this.pressScale = 0.96,
    this.enabled = true,
  });

  final Widget child;
  final double pressScale;
  final bool enabled;

  @override
  State<ThemeComposerTactilePress> createState() =>
      _ThemeComposerTactilePressState();
}

class _ThemeComposerTactilePressState extends State<ThemeComposerTactilePress>
    with SingleTickerProviderStateMixin {
  static const SpringDescription _releaseSpring = SpringDescription(
    mass: 1.0,
    stiffness: 560.0,
    damping: 20.0,
  );

  late final AnimationController _scaleController;
  bool _pressed = false;

  @override
  void initState() {
    super.initState();
    _scaleController = AnimationController.unbounded(vsync: this, value: 1.0);
  }

  @override
  void dispose() {
    _scaleController.dispose();
    super.dispose();
  }

  void _setPressed(bool value) {
    if (!widget.enabled && value) return;
    if (_pressed == value) return;
    _pressed = value;
    if (MediaQuery.disableAnimationsOf(context)) {
      _scaleController.value = value ? widget.pressScale : 1.0;
      return;
    }
    if (value) {
      _scaleController.animateTo(
        widget.pressScale,
        duration: const Duration(milliseconds: 75),
        curve: Curves.easeOutQuad,
      );
    } else {
      _scaleController.animateWith(
        SpringSimulation(
          _releaseSpring,
          _scaleController.value,
          1.0,
          1.3,
          tolerance: const Tolerance(distance: 0.001, velocity: 0.01),
        ),
      );
    }
  }

  @override
  Widget build(BuildContext context) {
    return Listener(
      behavior: HitTestBehavior.translucent,
      onPointerDown: widget.enabled ? (_) => _setPressed(true) : null,
      onPointerUp: (_) => _setPressed(false),
      onPointerCancel: (_) => _setPressed(false),
      child: AnimatedBuilder(
        animation: _scaleController,
        child: widget.child,
        builder: (context, child) {
          return Transform.scale(scale: _scaleController.value, child: child);
        },
      ),
    );
  }
}

/// Shared composer popup surface matching surface color, border glow, radius, and layered shadow.
class ThemeComposerPopupSurface extends StatelessWidget {
  const ThemeComposerPopupSurface({
    super.key,
    required this.child,
    this.transitionAnimation,
  });

  final Widget child;
  final Animation<double>? transitionAnimation;

  /// Resolves the shared popup surface color for the active [theme].
  static Color surfaceColorOf(ThemeData theme) =>
      theme.brightness == Brightness.dark
      ? theme.colorScheme.surfaceContainerHigh
      : theme.colorScheme.surface;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final colorScheme = theme.colorScheme;
    final isDark = theme.brightness == Brightness.dark;
    final surfaceColor = surfaceColorOf(theme);
    final restBorderColor = colorScheme.outlineVariant.withValues(
      alpha: isDark ? 0.68 : 0.80,
    );
    final launchBorderColor = colorScheme.primary.withValues(alpha: 0.68);
    final shadows = <BoxShadow>[
      BoxShadow(
        color: Colors.black.withValues(alpha: isDark ? 0.42 : 0.11),
        blurRadius: 18,
        offset: const Offset(0, 6),
      ),
      BoxShadow(
        color: Colors.black.withValues(alpha: isDark ? 0.20 : 0.04),
        blurRadius: 5,
        offset: const Offset(0, 2),
      ),
    ];

    final transition = transitionAnimation;
    if (ThemeUiEngineScope.isMiuixOf(context)) {
      final colors = MiuixTheme.of(context).colors;
      return MiuixSurface(
        cornerRadius: 24,
        color: colors.surfaceContainerHigh,
        shadowElevation: 16,
        child: Material(
          type: MaterialType.transparency,
          shape: const MiuixSquircleBorder(cornerRadius: 24),
          clipBehavior: Clip.antiAlias,
          child: child,
        ),
      );
    }
    if (transition == null) {
      return Material(
        color: Colors.transparent,
        child: DecoratedBox(
          decoration: BoxDecoration(
            color: surfaceColor,
            borderRadius: BorderRadius.circular(12),
            border: Border.all(color: restBorderColor, width: 1),
            boxShadow: shadows,
          ),
          child: ClipRRect(
            borderRadius: BorderRadius.circular(11),
            child: child,
          ),
        ),
      );
    }

    return Material(
      color: Colors.transparent,
      child: AnimatedBuilder(
        animation: transition,
        child: child,
        builder: (context, builtChild) {
          final raw = transition.value;
          final clamped = raw.clamp(0.0, 1.0);
          final reveal = Curves.easeOutCubic.transform(
            ((raw - 0.08) / 0.44).clamp(0.0, 1.0),
          );
          final borderGlow = 1.0 - ((clamped - 0.12) / 0.88).clamp(0.0, 1.0);
          final radius = 16.0 - 4.0 * clamped;
          final borderColor = Color.lerp(
            restBorderColor,
            launchBorderColor,
            borderGlow,
          )!;
          return DecoratedBox(
            decoration: BoxDecoration(
              color: surfaceColor,
              borderRadius: BorderRadius.circular(radius),
              border: Border.all(
                color: borderColor,
                width: 1.0 + 0.35 * borderGlow,
              ),
              boxShadow: shadows,
            ),
            child: ClipRRect(
              borderRadius: BorderRadius.circular(
                (radius - 1).clamp(0.0, 20.0),
              ),
              child: Opacity(
                opacity: reveal,
                child: Transform.translate(
                  offset: Offset(0, (1.0 - reveal) * 8.0),
                  child: builtChild,
                ),
              ),
            ),
          );
        },
      ),
    );
  }
}

/// Shared circular action control for the Agent composer.
class ThemeComposerActionButton extends StatelessWidget {
  const ThemeComposerActionButton({
    super.key,
    required this.processing,
    required this.progress,
    required this.background,
    required this.foreground,
    required this.icon,
    required this.tooltip,
    required this.onPressed,
    this.imageAsset,
    this.imageSize,
    this.buttonSize = 40,
    this.contentSize = 36,
    this.iconSize = 18,
  });

  final bool processing;
  final double? progress;
  final Color background;
  final Color foreground;
  final IconData icon;
  final String tooltip;
  final VoidCallback? onPressed;
  final String? imageAsset;
  final double? imageSize;
  final double buttonSize;
  final double contentSize;
  final double iconSize;

  @override
  Widget build(BuildContext context) {
    final hasImage = imageAsset != null && imageAsset!.isNotEmpty;
    final visualSize = hasImage ? (imageSize ?? contentSize) : contentSize;
    final outerSize = hasImage
        ? (visualSize > buttonSize ? visualSize : buttonSize)
        : buttonSize;
    final useMiuix = ThemeUiEngineScope.isMiuixOf(context);
    final button = SizedBox(
      width: outerSize,
      height: outerSize,
      child: Stack(
        alignment: Alignment.center,
        children: <Widget>[
          if (hasImage)
            Material(
              color: Colors.transparent,
              child: InkResponse(
                onTap: onPressed,
                radius: outerSize / 2,
                child: SizedBox(
                  width: outerSize,
                  height: outerSize,
                  child: Center(
                    child: SizedBox(
                      width: visualSize,
                      height: visualSize,
                      child: ResolvedThemeImage(
                        resolver: ThemeAssetScope.of(context),
                        reference: imageAsset!,
                        fit: BoxFit.contain,
                      ),
                    ),
                  ),
                ),
              ),
            )
          else if (useMiuix)
            SizedBox(
              width: contentSize,
              height: contentSize,
              child: MiuixGlassIconButton(
                onPressed: onPressed,
                inheritTopBarMaterial: false,
                size: contentSize,
                fill: background,
                showStroke: false,
                child: () {
                  final vector = miuixOs4VectorForIcon(icon);
                  return vector != null
                      ? MiuixIcon(
                          vector: vector,
                          size: iconSize,
                          tint: foreground,
                        )
                      : MiuixIcon(icon: icon, size: iconSize, tint: foreground);
                }(),
              ),
            )
          else
            Material(
              color: background,
              shape: const CircleBorder(),
              child: InkWell(
                customBorder: const CircleBorder(),
                onTap: onPressed,
                child: SizedBox(
                  width: contentSize,
                  height: contentSize,
                  child: Icon(icon, size: iconSize, color: foreground),
                ),
              ),
            ),
          if (processing)
            Positioned.fill(
              child: IgnorePointer(
                child: useMiuix
                    ? MiuixCircularProgressIndicator(
                        progress: progress,
                        size: outerSize,
                        strokeWidth: 2.4,
                        colors: MiuixProgressIndicatorColors(
                          foregroundColor: foreground,
                          disabledForegroundColor: foreground.withValues(
                            alpha: 0.38,
                          ),
                          backgroundColor: foreground.withValues(alpha: 0.24),
                        ),
                      )
                    : CircularProgressIndicator(
                        value: progress,
                        strokeWidth: 2.4,
                        color: foreground.withValues(alpha: 0.9),
                        backgroundColor: foreground.withValues(alpha: 0.24),
                      ),
              ),
            ),
        ],
      ),
    );
    return tooltip.isEmpty ? button : Tooltip(message: tooltip, child: button);
  }
}
