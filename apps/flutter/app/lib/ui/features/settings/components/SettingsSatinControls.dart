// ignore_for_file: file_names

import 'dart:math' as math;
import 'dart:ui' show ImageFilter, lerpDouble;

import 'package:flutter/material.dart';
import 'package:flutter_miuix/miuix.dart';
import 'package:operit_ui/operit_ui.dart'
    show
        OperitFontWeight,
        ThemeUiEngineScope,
        miuixOs4VectorForIcon,
        showOperitDialog;

import '../../../theme/OperitGlassSurface.dart';
import 'SettingsControlStyles.dart';

/// Shared color and surface tokens for the satin settings control system.
class SettingsSatinPalette {
  const SettingsSatinPalette({
    required this.trackFill,
    required this.trackBorder,
    required this.primaryFill,
    required this.primaryBorder,
    required this.primaryLabelColor,
    required this.secondaryFill,
    required this.secondaryBorder,
  });

  /// Resolves satin tokens from the current [ThemeData].
  factory SettingsSatinPalette.of(ThemeData theme) {
    final scheme = theme.colorScheme;
    final isDark = theme.brightness == Brightness.dark;
    return SettingsSatinPalette(
      trackFill: isDark
          ? Color.alphaBlend(
              Colors.black.withValues(alpha: 0.30),
              scheme.surfaceContainerLowest,
            )
          : scheme.surfaceContainerHighest.withValues(alpha: 0.52),
      trackBorder: scheme.outlineVariant.withValues(
        alpha: isDark ? 0.34 : 0.52,
      ),
      primaryFill: Color.alphaBlend(
        scheme.primary.withValues(alpha: isDark ? 0.20 : 0.11),
        isDark ? scheme.surfaceContainerHigh : scheme.surface,
      ),
      primaryBorder: scheme.primary.withValues(alpha: isDark ? 0.48 : 0.38),
      primaryLabelColor: isDark ? scheme.onSurface : scheme.primary,
      secondaryFill: isDark
          ? scheme.surfaceContainerHigh.withValues(alpha: 0.88)
          : scheme.surface,
      secondaryBorder: isDark
          ? Colors.white.withValues(alpha: 0.08)
          : scheme.outlineVariant.withValues(alpha: 0.44),
    );
  }

  final Color trackFill;
  final Color trackBorder;
  final Color primaryFill;
  final Color primaryBorder;
  final Color primaryLabelColor;
  final Color secondaryFill;
  final Color secondaryBorder;
}

typedef ThemeSatinPalette = SettingsSatinPalette;

/// Applies the compact field treatment used in settings editors.
InputDecoration satinFieldDecoration(
  BuildContext context, {
  required String label,
  required SettingsSatinPalette satin,
  String? hint,
}) {
  final theme = Theme.of(context);
  final scheme = theme.colorScheme;
  final radius = BorderRadius.circular(11);
  return InputDecoration(
    labelText: label,
    hintText: hint,
    isDense: true,
    filled: true,
    fillColor: satin.trackFill,
    contentPadding: const EdgeInsets.symmetric(horizontal: 12, vertical: 10),
    border: OutlineInputBorder(
      borderRadius: radius,
      borderSide: BorderSide(color: satin.trackBorder, width: 0.85),
    ),
    enabledBorder: OutlineInputBorder(
      borderRadius: radius,
      borderSide: BorderSide(color: satin.trackBorder, width: 0.85),
    ),
    focusedBorder: OutlineInputBorder(
      borderRadius: radius,
      borderSide: BorderSide(
        color: scheme.primary.withValues(alpha: 0.72),
        width: 1.15,
      ),
    ),
  );
}

/// Unified glass card with a tinted icon badge and section header.
class SatinSectionCard extends StatelessWidget {
  const SatinSectionCard({
    super.key,
    this.cardKey,
    this.highlighted = false,
    required this.title,
    this.icon,
    this.action,
    this.margin = const EdgeInsets.only(bottom: 10),
    required this.children,
  });

  final Key? cardKey;
  final bool highlighted;
  final String title;
  final IconData? icon;
  final Widget? action;
  final EdgeInsetsGeometry margin;
  final List<Widget> children;

  @override
  Widget build(BuildContext context) {
    final colorScheme = Theme.of(context).colorScheme;
    final isDark = Theme.of(context).brightness == Brightness.dark;
    if (ThemeUiEngineScope.isMiuixOf(context)) {
      final colors = MiuixTheme.of(context).colors;
      return Padding(
        key: cardKey,
        padding: margin,
        child: MiuixSurface(
          cornerRadius: 24,
          color: colors.surfaceContainer,
          border: Border.all(
            color: highlighted
                ? colors.primary.withValues(alpha: 0.7)
                : colors.dividerLine,
            width: highlighted ? 1.3 : 0.8,
          ),
          shadowElevation: highlighted ? 8 : 0,
          child: Padding(
            padding: const EdgeInsets.fromLTRB(16, 14, 16, 16),
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              mainAxisSize: MainAxisSize.min,
              children: <Widget>[
                Row(
                  children: <Widget>[
                    if (icon != null) ...<Widget>[
                      MiuixSurface(
                        cornerRadius: 8,
                        color: colors.primaryContainer,
                        child: SizedBox(
                          width: 24,
                          height: 24,
                          child: Center(
                            child: MiuixIcon(
                              icon: icon,
                              size: 14,
                              tint: colors.primary,
                            ),
                          ),
                        ),
                      ),
                      const SizedBox(width: 8),
                    ],
                    Expanded(
                      child: MiuixText(
                        title,
                        color: colors.onSurface,
                        fontSize: 14,
                        fontWeight: OperitFontWeight.bold,
                        maxLines: 1,
                        overflow: TextOverflow.ellipsis,
                      ),
                    ),
                    if (action != null) ...<Widget>[
                      action!,
                      const SizedBox(width: 2),
                    ],
                  ],
                ),
                const SizedBox(height: 12),
                ...children,
              ],
            ),
          ),
        ),
      );
    }
    final radius = BorderRadius.circular(14);
    return Padding(
      key: cardKey,
      padding: margin,
      child: AnimatedContainer(
        duration: const Duration(milliseconds: 220),
        curve: Curves.easeOutCubic,
        decoration: BoxDecoration(
          borderRadius: radius,
          boxShadow: highlighted
              ? <BoxShadow>[
                  BoxShadow(
                    color: colorScheme.primary.withValues(alpha: 0.22),
                    blurRadius: 14,
                  ),
                ]
              : const <BoxShadow>[],
        ),
        child: OperitGlassSurface(
          color: colorScheme.surfaceContainerHigh.withValues(
            alpha: isDark ? 0.26 : 0.56,
          ),
          borderRadius: radius,
          border: Border.all(
            color: highlighted
                ? colorScheme.primary
                : colorScheme.onSurface.withValues(
                    alpha: isDark ? 0.065 : 0.08,
                  ),
            width: highlighted ? 1.35 : 0.9,
          ),
          material: true,
          child: Padding(
            padding: const EdgeInsets.fromLTRB(13, 11, 13, 13),
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              mainAxisSize: MainAxisSize.min,
              children: <Widget>[
                Row(
                  children: <Widget>[
                    if (icon != null) ...<Widget>[
                      Container(
                        width: 22,
                        height: 22,
                        decoration: BoxDecoration(
                          color: colorScheme.primary.withValues(
                            alpha: isDark ? 0.14 : 0.11,
                          ),
                          borderRadius: BorderRadius.circular(6.5),
                        ),
                        child: Icon(
                          icon,
                          size: 13.5,
                          color: colorScheme.primary,
                        ),
                      ),
                      const SizedBox(width: 8),
                    ],
                    Expanded(
                      child: Text(
                        title,
                        style: SettingsControlStyles.sectionTitleTextStyle(
                          context,
                        ).copyWith(fontSize: 13.5, letterSpacing: 0.15),
                      ),
                    ),
                    if (action != null) ...<Widget>[
                      action!,
                      const SizedBox(width: 2),
                    ],
                  ],
                ),
                const SizedBox(height: 10),
                ...children,
              ],
            ),
          ),
        ),
      ),
    );
  }
}

/// Satin segmented control with a continuous sliding active pill.
class SatinSegmentedControl<T> extends StatelessWidget {
  const SatinSegmentedControl({
    super.key,
    required this.value,
    required this.items,
    required this.onChanged,
    this.compact = false,
    this.leadingBuilder,
  });

  final T value;
  final List<({T value, IconData? icon, String label})> items;
  final ValueChanged<T> onChanged;
  final bool compact;
  final Widget Function(T value, bool selected, Color color)? leadingBuilder;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    final isDark = theme.brightness == Brightness.dark;
    final satin = SettingsSatinPalette.of(theme);
    final pad = compact ? 2.0 : 3.0;
    final gap = compact ? 2.0 : 3.0;
    final selectedIndex = items.indexWhere((item) => item.value == value);

    if (ThemeUiEngineScope.isMiuixOf(context) &&
        items.isNotEmpty &&
        selectedIndex >= 0) {
      return MiuixGlassSegmentedTabRow(
        tabs: <String>[for (final item in items) item.label],
        selectedIndex: selectedIndex,
        onSelect: (index) => onChanged(items[index].value),
        height: compact ? 34 : 40,
        contentColor: scheme.onSurfaceVariant,
        selectedContentColor: scheme.onSurface,
      );
    }

    return DecoratedBox(
      decoration: BoxDecoration(
        color: satin.trackFill,
        borderRadius: BorderRadius.circular(compact ? 8.5 : 10.5),
        border: Border.all(color: satin.trackBorder, width: 0.8),
      ),
      child: Padding(
        padding: EdgeInsets.all(pad),
        child: LayoutBuilder(
          builder: (context, constraints) {
            final count = items.length;
            final innerWidth = constraints.maxWidth;
            final slotWidth = count > 0
                ? ((innerWidth - gap * (count - 1)) / count).clamp(
                    0.0,
                    innerWidth,
                  )
                : 0.0;
            final pillLeft = selectedIndex >= 0
                ? selectedIndex * (slotWidth + gap)
                : 0.0;

            return Stack(
              children: <Widget>[
                if (selectedIndex >= 0 && slotWidth > 0)
                  AnimatedPositioned(
                    duration: const Duration(milliseconds: 210),
                    curve: Curves.easeOutCubic,
                    left: pillLeft,
                    top: 0,
                    bottom: 0,
                    width: slotWidth,
                    child: DecoratedBox(
                      decoration: BoxDecoration(
                        color: satin.primaryFill,
                        borderRadius: BorderRadius.circular(
                          compact ? 6.5 : 7.8,
                        ),
                        border: Border.all(
                          color: satin.primaryBorder,
                          width: 0.85,
                        ),
                        boxShadow: <BoxShadow>[
                          BoxShadow(
                            color: scheme.primary.withValues(
                              alpha: isDark ? 0.14 : 0.08,
                            ),
                            blurRadius: 8,
                            offset: const Offset(0, 1),
                          ),
                        ],
                      ),
                    ),
                  ),
                Row(
                  children: <Widget>[
                    for (var i = 0; i < count; i++) ...[
                      if (i > 0) SizedBox(width: gap),
                      Expanded(
                        child: _SatinSegmentItem(
                          selected: items[i].value == value,
                          compact: compact,
                          icon: items[i].icon,
                          leading: leadingBuilder?.call(
                            items[i].value,
                            items[i].value == value,
                            items[i].value == value
                                ? scheme.primary
                                : scheme.onSurfaceVariant,
                          ),
                          label: items[i].label,
                          satin: satin,
                          scheme: scheme,
                          isDark: isDark,
                          onTap: () => onChanged(items[i].value),
                        ),
                      ),
                    ],
                  ],
                ),
              ],
            );
          },
        ),
      ),
    );
  }
}

class _SatinSegmentItem extends StatelessWidget {
  const _SatinSegmentItem({
    required this.selected,
    required this.compact,
    required this.icon,
    this.leading,
    required this.label,
    required this.satin,
    required this.scheme,
    required this.isDark,
    required this.onTap,
  });

  final bool selected;
  final bool compact;
  final IconData? icon;
  final Widget? leading;
  final String label;
  final SettingsSatinPalette satin;
  final ColorScheme scheme;
  final bool isDark;
  final VoidCallback onTap;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final labelColor = selected
        ? satin.primaryLabelColor
        : (isDark
              ? scheme.onSurfaceVariant
              : scheme.onSurface.withValues(alpha: 0.78));

    return Material(
      color: Colors.transparent,
      borderRadius: BorderRadius.circular(compact ? 6.5 : 7.8),
      clipBehavior: Clip.antiAlias,
      child: InkWell(
        onTap: onTap,
        child: Padding(
          padding: EdgeInsets.symmetric(
            horizontal: compact ? 4 : 8,
            vertical: compact ? 5.5 : 7.5,
          ),
          child: Row(
            mainAxisAlignment: MainAxisAlignment.center,
            children: <Widget>[
              if (leading != null) ...<Widget>[
                leading!,
                const SizedBox(width: 5),
              ] else if (icon != null) ...<Widget>[
                Icon(
                  icon,
                  size: compact ? 13 : 14.5,
                  color: selected ? scheme.primary : scheme.onSurfaceVariant,
                ),
                const SizedBox(width: 4),
              ],
              Flexible(
                child: AnimatedDefaultTextStyle(
                  duration: const Duration(milliseconds: 180),
                  curve: Curves.easeOutCubic,
                  style:
                      theme.textTheme.labelSmall?.copyWith(
                        fontSize: compact ? 11.2 : 12,
                        fontWeight: selected
                            ? OperitFontWeight.bold
                            : OperitFontWeight.medium,
                        color: labelColor,
                      ) ??
                      TextStyle(color: labelColor),
                  child: Text(
                    label,
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                    textAlign: TextAlign.center,
                  ),
                ),
              ),
            ],
          ),
        ),
      ),
    );
  }
}

/// Custom compact pill switch with animated thumb and subtle primary glow.
class SatinMiniSwitch extends StatelessWidget {
  const SatinMiniSwitch({
    super.key,
    required this.value,
    required this.onChanged,
  });

  final bool value;
  final ValueChanged<bool> onChanged;

  @override
  Widget build(BuildContext context) {
    if (ThemeUiEngineScope.isMiuixOf(context)) {
      return MiuixSwitch(value: value, onChanged: onChanged);
    }
    final scheme = Theme.of(context).colorScheme;
    final isDark = Theme.of(context).brightness == Brightness.dark;
    return MouseRegion(
      cursor: SystemMouseCursors.click,
      child: GestureDetector(
        behavior: HitTestBehavior.opaque,
        onTap: () => onChanged(!value),
        child: AnimatedContainer(
          duration: const Duration(milliseconds: 200),
          curve: Curves.easeOutCubic,
          width: 34,
          height: 19,
          padding: const EdgeInsets.all(2.2),
          decoration: BoxDecoration(
            color: value
                ? scheme.primary
                : (isDark
                      ? scheme.surfaceContainerHighest.withValues(alpha: 0.85)
                      : scheme.outlineVariant.withValues(alpha: 0.55)),
            borderRadius: BorderRadius.circular(999),
            border: Border.all(
              color: value
                  ? scheme.primary.withValues(alpha: 0.65)
                  : scheme.onSurface.withValues(alpha: 0.12),
              width: 0.8,
            ),
            boxShadow: value
                ? <BoxShadow>[
                    BoxShadow(
                      color: scheme.primary.withValues(alpha: 0.25),
                      blurRadius: 8,
                    ),
                  ]
                : const <BoxShadow>[],
          ),
          child: AnimatedAlign(
            duration: const Duration(milliseconds: 200),
            curve: Curves.easeOutBack,
            alignment: value ? Alignment.centerRight : Alignment.centerLeft,
            child: Container(
              width: 13.5,
              height: 13.5,
              decoration: BoxDecoration(
                color: value ? scheme.onPrimary : scheme.surface,
                shape: BoxShape.circle,
              ),
            ),
          ),
        ),
      ),
    );
  }
}

/// Interactive satin switch card with optional custom leading graphic and subtitle.
class SatinSwitchTile extends StatelessWidget {
  const SatinSwitchTile({
    super.key,
    this.tileKey,
    this.icon,
    this.leading,
    required this.title,
    this.subtitle,
    required this.value,
    required this.onChanged,
    this.minHeight,
  }) : assert(
         icon != null || leading != null,
         'SatinSwitchTile requires either icon or leading.',
       );

  final Key? tileKey;
  final IconData? icon;
  final Widget? leading;
  final String title;
  final String? subtitle;
  final bool value;
  final ValueChanged<bool> onChanged;
  final double? minHeight;

  /// Uses the same row layout and interaction states as navigation actions.
  @override
  Widget build(BuildContext context) => SatinActionTile(
    tileKey: tileKey,
    icon: icon,
    leading: leading,
    title: title,
    subtitle: subtitle,
    minHeight: minHeight,
    selected: value,
    trailing: SatinMiniSwitch(value: value, onChanged: onChanged),
    onTap: () => onChanged(!value),
  );
}

/// Shared settings row for actions and toggle controls.
class SatinActionTile extends StatefulWidget {
  /// Creates a compact action with an optional custom trailing control.
  const SatinActionTile({
    super.key,
    this.tileKey,
    this.icon,
    this.leading,
    required this.title,
    this.subtitle,
    this.minHeight,
    this.selected = false,
    this.trailing = const Icon(Icons.chevron_right_rounded, size: 18),
    required this.onTap,
  }) : assert(icon != null || leading != null);

  final Key? tileKey;
  final IconData? icon;
  final Widget? leading;
  final String title;
  final String? subtitle;
  final double? minHeight;
  final bool selected;
  final Widget trailing;
  final VoidCallback onTap;

  /// Tracks pointer hover without changing the persisted selection.
  @override
  State<SatinActionTile> createState() => _SatinActionTileState();
}

class _SatinActionTileState extends State<SatinActionTile> {
  bool _hovered = false;

  /// Aligns icons, labels and trailing controls across the settings panel.
  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    final satin = SettingsSatinPalette.of(theme);

    Widget content = Padding(
      padding: EdgeInsets.symmetric(
        horizontal: 11,
        vertical: widget.subtitle != null ? 10 : 8,
      ),
      child: Row(
        children: <Widget>[
          if (widget.leading != null)
            widget.leading!
          else
            Icon(
              widget.icon,
              size: 14.5,
              color: widget.selected ? scheme.primary : scheme.onSurfaceVariant,
            ),
          SizedBox(width: widget.leading != null ? 10 : 8),
          Expanded(
            child: Column(
              mainAxisSize: MainAxisSize.min,
              crossAxisAlignment: CrossAxisAlignment.start,
              children: <Widget>[
                Text(
                  widget.title,
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                  style: theme.textTheme.labelMedium?.copyWith(
                    color: widget.selected
                        ? satin.primaryLabelColor
                        : scheme.onSurface,
                    fontWeight: OperitFontWeight.medium,
                    fontSize: 12.2,
                  ),
                ),
                if (widget.subtitle != null) ...<Widget>[
                  const SizedBox(height: 2),
                  Text(
                    widget.subtitle!,
                    maxLines: 2,
                    overflow: TextOverflow.ellipsis,
                    style: theme.textTheme.bodySmall?.copyWith(
                      fontSize: 11,
                      height: 1.32,
                      color: scheme.onSurfaceVariant.withValues(alpha: 0.86),
                    ),
                  ),
                ],
              ],
            ),
          ),
          const SizedBox(width: 10),
          widget.trailing,
        ],
      ),
    );

    if (widget.minHeight != null) {
      content = ConstrainedBox(
        constraints: BoxConstraints(minHeight: widget.minHeight!),
        child: Align(alignment: Alignment.centerLeft, child: content),
      );
    }

    if (ThemeUiEngineScope.isMiuixOf(context)) {
      final colors = MiuixTheme.of(context).colors;
      final shape = BorderRadius.circular(20);
      return MouseRegion(
        onEnter: (_) => setState(() => _hovered = true),
        onExit: (_) => setState(() => _hovered = false),
        child: MiuixPressable(
          key: widget.tileKey,
          onPressed: widget.onTap,
          feedbackType: MiuixPressFeedbackType.sink,
          borderRadius: shape,
          child: AnimatedContainer(
            duration: const Duration(milliseconds: 200),
            curve: Curves.easeOutCubic,
            decoration: BoxDecoration(
              color: widget.selected
                  ? colors.primaryContainer
                  : (_hovered
                        ? colors.surfaceContainerHigh
                        : colors.surfaceContainer),
              borderRadius: shape,
              border: Border.all(
                color: widget.selected
                    ? colors.primary.withValues(alpha: 0.55)
                    : colors.dividerLine,
                width: 0.9,
              ),
            ),
            child: content,
          ),
        ),
      );
    }
    return MouseRegion(
      onEnter: (_) => setState(() => _hovered = true),
      onExit: (_) => setState(() => _hovered = false),
      child: AnimatedContainer(
        duration: const Duration(milliseconds: 180),
        curve: Curves.easeOutCubic,
        decoration: BoxDecoration(
          color: widget.selected
              ? satin.primaryFill.withValues(alpha: 0.68)
              : (_hovered
                    ? satin.secondaryFill.withValues(alpha: 0.88)
                    : satin.trackFill),
          borderRadius: BorderRadius.circular(10.5),
          border: Border.all(
            color: widget.selected
                ? satin.primaryBorder
                : (_hovered
                      ? scheme.primary.withValues(alpha: 0.30)
                      : satin.trackBorder),
            width: 0.85,
          ),
        ),
        child: Material(
          color: Colors.transparent,
          borderRadius: BorderRadius.circular(10.5),
          clipBehavior: Clip.antiAlias,
          child: InkWell(
            key: widget.tileKey,
            onTap: widget.onTap,
            child: content,
          ),
        ),
      ),
    );
  }
}

/// Interactive drag-scrubbing slider capsule with custom hairline tick marks.
class SatinScrubCapsule extends StatefulWidget {
  const SatinScrubCapsule({
    super.key,
    required this.icon,
    required this.label,
    required this.valueText,
    required this.value,
    required this.min,
    required this.max,
    required this.isActiveValue,
    required this.onChanged,
    required this.onChangeEnd,
    this.tickCount = 0,
    this.enabled = true,
  });

  final IconData icon;
  final String label;
  final String valueText;
  final double value;
  final double min;
  final double max;
  final bool isActiveValue;
  final ValueChanged<double> onChanged;
  final ValueChanged<double> onChangeEnd;
  final int tickCount;
  final bool enabled;

  @override
  State<SatinScrubCapsule> createState() => _SatinScrubCapsuleState();
}

class _SatinScrubCapsuleState extends State<SatinScrubCapsule> {
  bool _hovered = false;
  bool _dragging = false;
  double? _lastValue;

  double _valueFromDx(double dx, double width) {
    if (width <= 0) return widget.value.clamp(widget.min, widget.max);
    final fraction = (dx / width).clamp(0.0, 1.0);
    return (widget.min + (widget.max - widget.min) * fraction).clamp(
      widget.min,
      widget.max,
    );
  }

  void _commitDragEnd() {
    final committed = _lastValue;
    _lastValue = null;
    if (_dragging) {
      setState(() => _dragging = false);
    }
    if (committed != null) {
      widget.onChangeEnd(committed);
    }
  }

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    final satin = SettingsSatinPalette.of(theme);
    final span = (widget.max - widget.min).abs();
    if (ThemeUiEngineScope.isMiuixOf(context) && widget.max > widget.min) {
      return Stack(
        alignment: Alignment.center,
        children: [
          Positioned.fill(
            child: MiuixSlider(
              value: widget.value.clamp(widget.min, widget.max),
              min: widget.min,
              max: widget.max,
              enabled: widget.enabled,
              onValueChanged: (value) {
                _lastValue = value;
                widget.onChanged(value);
              },
              onValueChangeFinished: _commitDragEnd,
            ),
          ),
          IgnorePointer(
            child: Padding(
              padding: const EdgeInsets.symmetric(horizontal: 12, vertical: 8),
              child: Row(
                children: [
                  Expanded(
                    child: Text(
                      widget.label,
                      style: theme.textTheme.labelMedium,
                      maxLines: 1,
                      overflow: TextOverflow.ellipsis,
                    ),
                  ),
                  const SizedBox(width: 6),
                  Text(widget.valueText, style: theme.textTheme.labelMedium),
                ],
              ),
            ),
          ),
        ],
      );
    }
    final fraction = span > 0
        ? ((widget.value - widget.min) / span).clamp(0.0, 1.0)
        : 0.0;

    final body = MouseRegion(
      cursor: widget.enabled
          ? SystemMouseCursors.resizeLeftRight
          : SystemMouseCursors.basic,
      onEnter: (_) => setState(() => _hovered = true),
      onExit: (_) => setState(() => _hovered = false),
      child: LayoutBuilder(
        builder: (context, constraints) {
          final width = constraints.maxWidth;
          final height = constraints.maxHeight;
          final fillWidth = (width * fraction).clamp(0.0, width);
          final needleLeft = (fillWidth - 1.5).clamp(
            0.0,
            (width - 2.5).clamp(0.0, width),
          );
          final fillDuration = _dragging
              ? Duration.zero
              : const Duration(milliseconds: 220);

          return GestureDetector(
            behavior: HitTestBehavior.opaque,
            onTapUp: widget.enabled
                ? (details) {
                    final next = _valueFromDx(details.localPosition.dx, width);
                    widget.onChanged(next);
                    widget.onChangeEnd(next);
                  }
                : null,
            onHorizontalDragStart: widget.enabled
                ? (details) {
                    final next = _valueFromDx(details.localPosition.dx, width);
                    _lastValue = next;
                    setState(() => _dragging = true);
                    widget.onChanged(next);
                  }
                : null,
            onHorizontalDragUpdate: widget.enabled
                ? (details) {
                    final next = _valueFromDx(details.localPosition.dx, width);
                    _lastValue = next;
                    widget.onChanged(next);
                  }
                : null,
            onHorizontalDragEnd: widget.enabled
                ? (_) => _commitDragEnd()
                : null,
            onHorizontalDragCancel: widget.enabled ? _commitDragEnd : null,
            child: Stack(
              fit: StackFit.expand,
              children: <Widget>[
                AnimatedContainer(
                  duration: const Duration(milliseconds: 160),
                  color: _dragging
                      ? satin.secondaryFill.withValues(alpha: 0.36)
                      : (_hovered && widget.enabled)
                      ? satin.secondaryFill.withValues(alpha: 0.18)
                      : Colors.transparent,
                ),
                AnimatedPositioned(
                  duration: fillDuration,
                  curve: Curves.easeOutCubic,
                  left: 0,
                  top: 0,
                  bottom: 0,
                  width: fillWidth,
                  child: DecoratedBox(
                    decoration: BoxDecoration(
                      gradient: LinearGradient(
                        begin: Alignment.centerLeft,
                        end: Alignment.centerRight,
                        colors: <Color>[
                          scheme.primary.withValues(
                            alpha: _dragging ? 0.24 : (_hovered ? 0.16 : 0.11),
                          ),
                          scheme.primary.withValues(
                            alpha: _dragging ? 0.36 : (_hovered ? 0.26 : 0.19),
                          ),
                        ],
                      ),
                    ),
                  ),
                ),
                if (widget.tickCount >= 2)
                  Positioned(
                    left: 0,
                    right: 0,
                    bottom: 0,
                    height: 5,
                    child: IgnorePointer(
                      child: CustomPaint(
                        painter: _ScrubTickMarksPainter(
                          tickCount: widget.tickCount,
                          fraction: fraction,
                          activeColor: scheme.primary.withValues(alpha: 0.42),
                          inactiveColor: scheme.onSurface.withValues(
                            alpha: 0.14,
                          ),
                        ),
                      ),
                    ),
                  ),
                AnimatedPositioned(
                  duration: fillDuration,
                  curve: Curves.easeOutCubic,
                  left: needleLeft,
                  top: 0,
                  bottom: 0,
                  child: Center(
                    child: AnimatedOpacity(
                      duration: const Duration(milliseconds: 150),
                      opacity: fraction > 0.015 ? 1.0 : 0.0,
                      child: AnimatedContainer(
                        duration: const Duration(milliseconds: 150),
                        curve: Curves.easeOutCubic,
                        width: _dragging ? 2.5 : 1.8,
                        height: _dragging
                            ? (height - 14).clamp(14.0, 22.0)
                            : (_hovered ? 17.0 : 13.0),
                        decoration: BoxDecoration(
                          color: scheme.primary.withValues(
                            alpha: _dragging ? 0.96 : (_hovered ? 0.8 : 0.48),
                          ),
                          borderRadius: BorderRadius.circular(999),
                          boxShadow: _dragging
                              ? <BoxShadow>[
                                  BoxShadow(
                                    color: scheme.primary.withValues(
                                      alpha: 0.45,
                                    ),
                                    blurRadius: 6,
                                  ),
                                ]
                              : const <BoxShadow>[],
                        ),
                      ),
                    ),
                  ),
                ),
                Padding(
                  padding: const EdgeInsets.symmetric(horizontal: 9),
                  child: Row(
                    children: <Widget>[
                      AnimatedScale(
                        scale: _dragging ? 1.14 : 1.0,
                        duration: const Duration(milliseconds: 150),
                        curve: Curves.easeOutBack,
                        child: Icon(
                          widget.icon,
                          size: 13.5,
                          color: _dragging || _hovered
                              ? scheme.primary
                              : scheme.onSurfaceVariant,
                        ),
                      ),
                      const SizedBox(width: 5),
                      Expanded(
                        child: Text(
                          widget.label,
                          maxLines: 1,
                          overflow: TextOverflow.ellipsis,
                          style: theme.textTheme.labelSmall?.copyWith(
                            fontSize: 11.5,
                            fontWeight: _dragging
                                ? OperitFontWeight.bold
                                : OperitFontWeight.medium,
                            color: _dragging
                                ? scheme.onSurface
                                : scheme.onSurface.withValues(alpha: 0.88),
                          ),
                        ),
                      ),
                      const SizedBox(width: 4),
                      AnimatedScale(
                        scale: _dragging ? 1.06 : 1.0,
                        duration: const Duration(milliseconds: 150),
                        curve: Curves.easeOutBack,
                        child: AnimatedContainer(
                          duration: const Duration(milliseconds: 150),
                          padding: const EdgeInsets.symmetric(
                            horizontal: 6,
                            vertical: 2,
                          ),
                          decoration: BoxDecoration(
                            color: _dragging
                                ? satin.primaryFill
                                : widget.isActiveValue
                                ? satin.secondaryFill.withValues(alpha: 0.72)
                                : Colors.transparent,
                            borderRadius: BorderRadius.circular(5),
                            border: Border.all(
                              color: _dragging
                                  ? satin.primaryBorder
                                  : widget.isActiveValue
                                  ? satin.secondaryBorder
                                  : Colors.transparent,
                              width: 0.7,
                            ),
                          ),
                          child: Text(
                            widget.valueText,
                            style: theme.textTheme.labelSmall?.copyWith(
                              fontSize: 10.5,
                              fontWeight: OperitFontWeight.medium,
                              color: _dragging
                                  ? satin.primaryLabelColor
                                  : widget.isActiveValue
                                  ? scheme.onSurface
                                  : scheme.onSurfaceVariant,
                              fontFeatures: const <FontFeature>[
                                FontFeature.tabularFigures(),
                              ],
                            ),
                          ),
                        ),
                      ),
                    ],
                  ),
                ),
              ],
            ),
          );
        },
      ),
    );

    return AnimatedOpacity(
      duration: const Duration(milliseconds: 180),
      opacity: widget.enabled ? 1.0 : 0.46,
      child: body,
    );
  }
}

class _ScrubTickMarksPainter extends CustomPainter {
  const _ScrubTickMarksPainter({
    required this.tickCount,
    required this.fraction,
    required this.activeColor,
    required this.inactiveColor,
  });

  final int tickCount;
  final double fraction;
  final Color activeColor;
  final Color inactiveColor;

  @override
  void paint(Canvas canvas, Size size) {
    if (tickCount < 2 || size.width <= 0) return;
    final activePaint = Paint()
      ..color = activeColor
      ..strokeWidth = 1.0
      ..strokeCap = StrokeCap.round;
    final inactivePaint = Paint()
      ..color = inactiveColor
      ..strokeWidth = 1.0
      ..strokeCap = StrokeCap.round;
    for (var i = 1; i < tickCount; i++) {
      final t = i / tickCount;
      final x = size.width * t;
      canvas.drawLine(
        Offset(x, size.height - 3.5),
        Offset(x, size.height),
        t <= fraction ? activePaint : inactivePaint,
      );
    }
  }

  @override
  bool shouldRepaint(covariant _ScrubTickMarksPainter oldDelegate) {
    return oldDelegate.tickCount != tickCount ||
        oldDelegate.fraction != fraction ||
        oldDelegate.activeColor != activeColor ||
        oldDelegate.inactiveColor != inactiveColor;
  }
}

/// Unified collapsible satin glass card with animated header glyph and chevron.
class SatinCollapsibleSectionCard extends StatefulWidget {
  const SatinCollapsibleSectionCard({
    super.key,
    this.cardKey,
    required this.title,
    this.icon,
    this.leadingBuilder,
    this.summaryChip,
    this.action,
    this.margin = const EdgeInsets.only(bottom: 10),
    this.initiallyExpanded = true,
    required this.children,
  });

  final Key? cardKey;
  final String title;
  final IconData? icon;
  final Widget Function(BuildContext context, bool expanded, bool hovered)?
  leadingBuilder;
  final String? summaryChip;
  final Widget? action;
  final EdgeInsetsGeometry margin;
  final bool initiallyExpanded;
  final List<Widget> children;

  @override
  State<SatinCollapsibleSectionCard> createState() =>
      _SatinCollapsibleSectionCardState();
}

class _SatinCollapsibleSectionCardState
    extends State<SatinCollapsibleSectionCard> {
  late bool _expanded = widget.initiallyExpanded;
  bool _hovered = false;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final colorScheme = theme.colorScheme;
    final isDark = theme.brightness == Brightness.dark;
    final satin = SettingsSatinPalette.of(theme);
    final radius = BorderRadius.circular(14);
    final baseBorderColor = colorScheme.onSurface.withValues(
      alpha: isDark ? 0.065 : 0.08,
    );
    final activeBorderColor = colorScheme.primary.withValues(
      alpha: _hovered ? (isDark ? 0.30 : 0.24) : (isDark ? 0.14 : 0.12),
    );

    return Padding(
      key: widget.cardKey,
      padding: widget.margin,
      child: OperitGlassSurface(
        color: colorScheme.surfaceContainerHigh.withValues(
          alpha: isDark ? 0.26 : 0.56,
        ),
        borderRadius: radius,
        border: Border.all(
          color: (_hovered || _expanded) ? activeBorderColor : baseBorderColor,
          width: 0.9,
        ),
        material: true,
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          mainAxisSize: MainAxisSize.min,
          children: <Widget>[
            MouseRegion(
              cursor: SystemMouseCursors.click,
              onEnter: (_) {
                if (!_hovered) setState(() => _hovered = true);
              },
              onExit: (_) {
                if (_hovered) setState(() => _hovered = false);
              },
              child: InkWell(
                borderRadius: _expanded
                    ? const BorderRadius.vertical(top: Radius.circular(14))
                    : radius,
                onTap: () => setState(() => _expanded = !_expanded),
                child: Padding(
                  padding: const EdgeInsets.fromLTRB(13, 11, 13, 11),
                  child: Row(
                    children: <Widget>[
                      if (widget.leadingBuilder != null) ...<Widget>[
                        widget.leadingBuilder!(context, _expanded, _hovered),
                        const SizedBox(width: 10),
                      ] else if (widget.icon != null) ...<Widget>[
                        Container(
                          width: 22,
                          height: 22,
                          decoration: BoxDecoration(
                            color: colorScheme.primary.withValues(
                              alpha: isDark ? 0.14 : 0.11,
                            ),
                            borderRadius: BorderRadius.circular(6.5),
                          ),
                          child: Icon(
                            widget.icon,
                            size: 13.5,
                            color: colorScheme.primary,
                          ),
                        ),
                        const SizedBox(width: 8),
                      ],
                      Expanded(
                        child: Text(
                          widget.title,
                          style: SettingsControlStyles.sectionTitleTextStyle(
                            context,
                          ).copyWith(fontSize: 13.5, letterSpacing: 0.15),
                        ),
                      ),
                      if (widget.summaryChip != null) ...<Widget>[
                        DecoratedBox(
                          decoration: BoxDecoration(
                            color: satin.trackFill.withValues(alpha: 0.72),
                            borderRadius: BorderRadius.circular(8),
                            border: Border.all(
                              color: satin.trackBorder.withValues(alpha: 0.45),
                              width: 0.75,
                            ),
                          ),
                          child: Padding(
                            padding: const EdgeInsets.symmetric(
                              horizontal: 8,
                              vertical: 3,
                            ),
                            child: Text(
                              widget.summaryChip!,
                              style: TextStyle(
                                fontSize: 11,
                                fontWeight: FontWeight.w500,
                                color: colorScheme.onSurfaceVariant,
                              ),
                            ),
                          ),
                        ),
                        const SizedBox(width: 8),
                      ],
                      if (widget.action != null) ...<Widget>[
                        widget.action!,
                        const SizedBox(width: 8),
                      ],
                      AnimatedContainer(
                        duration: const Duration(milliseconds: 160),
                        width: 24,
                        height: 24,
                        decoration: BoxDecoration(
                          borderRadius: BorderRadius.circular(7),
                          color: _hovered
                              ? colorScheme.primary.withValues(
                                  alpha: isDark ? 0.14 : 0.10,
                                )
                              : colorScheme.onSurface.withValues(alpha: 0.05),
                        ),
                        child: AnimatedRotation(
                          turns: _expanded ? 0.5 : 0.0,
                          duration: const Duration(milliseconds: 220),
                          curve: Curves.easeOutCubic,
                          child: Icon(
                            Icons.keyboard_arrow_down_rounded,
                            size: 17,
                            color: _hovered
                                ? colorScheme.primary
                                : colorScheme.onSurfaceVariant,
                          ),
                        ),
                      ),
                    ],
                  ),
                ),
              ),
            ),
            AnimatedSize(
              duration: const Duration(milliseconds: 220),
              curve: Curves.easeOutCubic,
              alignment: Alignment.topCenter,
              child: _expanded
                  ? Padding(
                      padding: const EdgeInsets.fromLTRB(13, 0, 13, 13),
                      child: Column(
                        crossAxisAlignment: CrossAxisAlignment.stretch,
                        mainAxisSize: MainAxisSize.min,
                        children: widget.children,
                      ),
                    )
                  : const SizedBox.shrink(),
            ),
          ],
        ),
      ),
    );
  }
}

/// Visual motifs for custom-drawn AI capability section emblems.
enum SatinAiGlyphKind { llmCore, ttsWave, sttMic, modelRouting }

/// Custom-drawn satin vector emblem with finite expand and hover micro-motion.
class SatinAiGlyph extends StatelessWidget {
  const SatinAiGlyph({
    super.key,
    required this.kind,
    this.active = false,
    this.hovered = false,
    this.size = 28,
  });

  final SatinAiGlyphKind kind;
  final bool active;
  final bool hovered;
  final double size;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    final isDark = theme.brightness == Brightness.dark;
    final target = hovered ? 1.0 : (active ? 0.72 : 0.0);

    return TweenAnimationBuilder<double>(
      tween: Tween<double>(end: target),
      duration: const Duration(milliseconds: 240),
      curve: Curves.easeOutCubic,
      builder: (context, t, _) {
        final tintTop = Color.alphaBlend(
          scheme.primary.withValues(
            alpha: lerpDouble(isDark ? 0.13 : 0.09, isDark ? 0.25 : 0.18, t)!,
          ),
          isDark ? scheme.surfaceContainerHigh : scheme.surface,
        );
        final tintBottom = Color.alphaBlend(
          scheme.primary.withValues(
            alpha: lerpDouble(isDark ? 0.04 : 0.03, isDark ? 0.11 : 0.08, t)!,
          ),
          isDark ? scheme.surfaceContainerLow : scheme.surfaceContainerHigh,
        );
        final borderAlpha = lerpDouble(
          isDark ? 0.20 : 0.17,
          isDark ? 0.48 : 0.38,
          t,
        )!;
        return Container(
          width: size,
          height: size,
          decoration: BoxDecoration(
            borderRadius: BorderRadius.circular(size * 0.30),
            gradient: LinearGradient(
              begin: Alignment.topLeft,
              end: Alignment.bottomRight,
              colors: <Color>[tintTop, tintBottom],
            ),
            border: Border.all(
              color: scheme.primary.withValues(alpha: borderAlpha),
              width: 0.85,
            ),
            boxShadow: t > 0.01
                ? <BoxShadow>[
                    BoxShadow(
                      color: scheme.primary.withValues(
                        alpha: (isDark ? 0.16 : 0.09) * t,
                      ),
                      blurRadius: 8 * t,
                      offset: const Offset(0, 1),
                    ),
                  ]
                : const <BoxShadow>[],
          ),
          alignment: Alignment.center,
          child: CustomPaint(
            size: Size.square(size * 0.68),
            painter: _SatinAiGlyphPainter(
              kind: kind,
              progress: t,
              accent: scheme.primary,
            ),
          ),
        );
      },
    );
  }
}

class _SatinAiGlyphPainter extends CustomPainter {
  const _SatinAiGlyphPainter({
    required this.kind,
    required this.progress,
    required this.accent,
  });

  final SatinAiGlyphKind kind;
  final double progress;
  final Color accent;

  @override
  void paint(Canvas canvas, Size size) {
    canvas.save();
    canvas.scale(size.width / 20.0, size.height / 20.0);
    switch (kind) {
      case SatinAiGlyphKind.llmCore:
        _paintLlmCore(canvas);
      case SatinAiGlyphKind.ttsWave:
        _paintTtsWave(canvas);
      case SatinAiGlyphKind.sttMic:
        _paintSttMic(canvas);
      case SatinAiGlyphKind.modelRouting:
        _paintModelRouting(canvas);
    }
    canvas.restore();
  }

  void _paintLlmCore(Canvas canvas) {
    const center = Offset(10.0, 10.1);
    final nodes = <Offset>[
      Offset(4.2, 6.2 - 0.55 * progress),
      Offset(15.8, 6.2 - 0.55 * progress),
      Offset(10.0, 16.3 + 0.55 * progress),
    ];

    final webPaint = Paint()
      ..color = accent.withValues(alpha: 0.24 + 0.30 * progress)
      ..strokeWidth = 1.0
      ..style = PaintingStyle.stroke;
    final webPath = Path()
      ..moveTo(nodes[0].dx, nodes[0].dy)
      ..lineTo(nodes[1].dx, nodes[1].dy)
      ..lineTo(nodes[2].dx, nodes[2].dy)
      ..close();
    canvas.drawPath(webPath, webPaint);

    final spokePaint = Paint()
      ..color = accent.withValues(alpha: 0.42 + 0.36 * progress)
      ..strokeWidth = 1.15
      ..strokeCap = StrokeCap.round;
    for (final node in nodes) {
      canvas.drawLine(node, center, spokePaint);
    }

    // Center 4-point AI reasoning prism.
    final outerR = 3.5 + 0.55 * progress;
    const innerR = 1.18;
    final star = Path()
      ..moveTo(0, -outerR)
      ..quadraticBezierTo(innerR * 0.45, -innerR * 0.45, outerR, 0)
      ..quadraticBezierTo(innerR * 0.45, innerR * 0.45, 0, outerR)
      ..quadraticBezierTo(-innerR * 0.45, innerR * 0.45, -outerR, 0)
      ..quadraticBezierTo(-innerR * 0.45, -innerR * 0.45, 0, -outerR)
      ..close();

    canvas.save();
    canvas.translate(center.dx, center.dy);
    canvas.rotate(progress * 0.22);
    canvas.drawPath(star, Paint()..color = accent);
    canvas.restore();

    final ringPaint = Paint()
      ..color = accent.withValues(alpha: 0.72 + 0.28 * progress)
      ..strokeWidth = 1.2
      ..style = PaintingStyle.stroke;
    final dotPaint = Paint()..color = accent.withValues(alpha: 0.85);
    for (final node in nodes) {
      canvas.drawCircle(node, 1.45, ringPaint);
      canvas.drawCircle(node, 0.55, dotPaint);
    }
  }

  void _paintTtsWave(Canvas canvas) {
    final bars = <(double x, double halfH, double alpha)>[
      (4.9, lerpDouble(2.3, 3.8, progress)!, 0.62 + 0.26 * progress),
      (8.3, lerpDouble(5.1, 3.5, progress)!, 1.0),
      (11.7, lerpDouble(3.5, 5.5, progress)!, 1.0),
      (15.1, lerpDouble(1.9, 3.6, progress)!, 0.62 + 0.26 * progress),
    ];

    for (final (x, halfH, alpha) in bars) {
      canvas.drawLine(
        Offset(x, 10.2 - halfH),
        Offset(x, 10.2 + halfH),
        Paint()
          ..color = accent.withValues(alpha: alpha)
          ..strokeWidth = 2.05
          ..strokeCap = StrokeCap.round,
      );
    }

    canvas.drawCircle(
      const Offset(16.5, 4.1),
      0.85,
      Paint()..color = accent.withValues(alpha: 0.15 + 0.75 * progress),
    );
  }

  void _paintSttMic(Canvas canvas) {
    final capsule = RRect.fromRectAndRadius(
      Rect.fromCenter(center: const Offset(10.0, 8.1), width: 4.5, height: 7.5),
      const Radius.circular(2.25),
    );
    canvas.drawRRect(
      capsule,
      Paint()..color = accent.withValues(alpha: 0.14 + 0.16 * progress),
    );
    canvas.drawRRect(
      capsule,
      Paint()
        ..color = accent
        ..strokeWidth = 1.4
        ..style = PaintingStyle.stroke,
    );
    canvas.drawLine(
      const Offset(8.9, 7.4),
      const Offset(11.1, 7.4),
      Paint()
        ..color = accent.withValues(alpha: 0.45 + 0.35 * progress)
        ..strokeWidth = 1.0
        ..strokeCap = StrokeCap.round,
    );

    final cradlePaint = Paint()
      ..color = accent.withValues(alpha: 0.80 + 0.20 * progress)
      ..strokeWidth = 1.35
      ..strokeCap = StrokeCap.round
      ..style = PaintingStyle.stroke;
    canvas.drawArc(
      Rect.fromCircle(center: const Offset(10.0, 8.7), radius: 4.35),
      0.14 * math.pi,
      0.72 * math.pi,
      false,
      cradlePaint,
    );
    canvas.drawLine(
      const Offset(10.0, 13.05),
      const Offset(10.0, 15.8),
      cradlePaint,
    );
    canvas.drawLine(
      const Offset(7.2, 15.8),
      const Offset(12.8, 15.8),
      cradlePaint,
    );

    final pulseRect = Rect.fromCircle(
      center: const Offset(10.0, 7.8),
      radius: 5.2 + 0.7 * progress,
    );
    final pulsePaint = Paint()
      ..color = accent.withValues(alpha: 0.30 + 0.50 * progress)
      ..strokeWidth = 1.15
      ..strokeCap = StrokeCap.round
      ..style = PaintingStyle.stroke;
    canvas.drawArc(
      pulseRect,
      -0.18 * math.pi,
      0.36 * math.pi,
      false,
      pulsePaint,
    );
    canvas.drawArc(
      pulseRect,
      0.82 * math.pi,
      0.36 * math.pi,
      false,
      pulsePaint,
    );
  }

  void _paintModelRouting(Canvas canvas) {
    const source = Offset(4.4, 10.0);
    canvas.drawCircle(source, 1.9, Paint()..color = accent);
    canvas.drawCircle(
      source,
      3.1 + 0.45 * progress,
      Paint()
        ..color = accent.withValues(alpha: 0.24 + 0.32 * progress)
        ..strokeWidth = 1.0
        ..style = PaintingStyle.stroke,
    );

    const targets = <(double y, double fillWeight, double phaseOffset)>[
      (4.9, 0.82, 0.30),
      (10.0, 1.00, 0.48),
      (15.1, 0.55, 0.18),
    ];

    for (final (targetY, fillWeight, phaseOffset) in targets) {
      const p0 = Offset(6.3, 10.0);
      const p1 = Offset(10.0, 10.0);
      final p2 = Offset(10.4, targetY);
      final p3 = Offset(13.8, targetY);

      final wire = Path()
        ..moveTo(p0.dx, p0.dy)
        ..cubicTo(p1.dx, p1.dy, p2.dx, p2.dy, p3.dx, p3.dy);
      canvas.drawPath(
        wire,
        Paint()
          ..color = accent.withValues(alpha: 0.42 + 0.36 * progress)
          ..strokeWidth = 1.2
          ..strokeCap = StrokeCap.round
          ..style = PaintingStyle.stroke,
      );

      final u = (phaseOffset + 0.44 * progress).clamp(0.0, 1.0);
      final bead = _cubicBezierPoint(p0, p1, p2, p3, u);
      canvas.drawCircle(
        bead,
        0.85,
        Paint()..color = accent.withValues(alpha: 0.72 + 0.28 * progress),
      );

      final targetRect = RRect.fromRectAndRadius(
        Rect.fromCenter(center: Offset(15.6, targetY), width: 3.1, height: 2.5),
        const Radius.circular(0.85),
      );
      canvas.drawRRect(
        targetRect,
        Paint()
          ..color = accent.withValues(
            alpha: (0.20 + 0.65 * progress) * fillWeight,
          ),
      );
      canvas.drawRRect(
        targetRect,
        Paint()
          ..color = accent.withValues(alpha: 0.72 + 0.28 * progress)
          ..strokeWidth = 1.05
          ..style = PaintingStyle.stroke,
      );
    }
  }

  static Offset _cubicBezierPoint(
    Offset p0,
    Offset p1,
    Offset p2,
    Offset p3,
    double t,
  ) {
    final mt = 1.0 - t;
    final mt2 = mt * mt;
    final t2 = t * t;
    return p0 * (mt2 * mt) +
        p1 * (3.0 * mt2 * t) +
        p2 * (3.0 * mt * t2) +
        p3 * (t2 * t);
  }

  @override
  bool shouldRepaint(covariant _SatinAiGlyphPainter oldDelegate) {
    return oldDelegate.kind != kind ||
        oldDelegate.progress != progress ||
        oldDelegate.accent != accent;
  }
}

/// Shows a bespoke Satin Glass modal dialog with frosted backdrop blur and
/// silky levitation physics instead of native Material [AlertDialog] popups.
Future<T?> showSatinModalDialog<T>({
  required BuildContext context,
  required WidgetBuilder builder,
  bool barrierDismissible = true,
  bool useRootNavigator = true,
}) {
  if (ThemeUiEngineScope.isMiuixOf(context)) {
    return showOperitDialog<T>(
      context: context,
      barrierDismissible: barrierDismissible,
      useRootNavigator: useRootNavigator,
      useSafeArea: false,
      builder: (context) => AnimatedPadding(
        duration: ThemeUiEngineScope.motionOf(context).resizeHandleDuration,
        curve: MiuixMotion.standardDecelerate,
        padding: EdgeInsets.only(
          bottom: MediaQuery.viewInsetsOf(context).bottom,
        ),
        child: Center(child: Builder(builder: builder)),
      ),
    );
  }
  final capturedThemes = InheritedTheme.capture(
    from: context,
    to: Navigator.of(context, rootNavigator: useRootNavigator).context,
  );
  final barrierLabel = MaterialLocalizations.of(
    context,
  ).modalBarrierDismissLabel;
  return showGeneralDialog<T>(
    context: context,
    barrierDismissible: barrierDismissible,
    barrierLabel: barrierLabel,
    barrierColor: Colors.transparent,
    useRootNavigator: useRootNavigator,
    transitionDuration: const Duration(milliseconds: 260),
    pageBuilder: (dialogContext, animation, secondaryAnimation) {
      return capturedThemes.wrap(Builder(builder: builder));
    },
    transitionBuilder: (dialogContext, animation, secondaryAnimation, child) {
      final isReversing = animation.status == AnimationStatus.reverse;
      final curve = isReversing
          ? const Cubic(0.4, 0.0, 1.0, 1.0)
          : const Cubic(0.16, 1.0, 0.3, 1.0);
      final t = curve.transform(animation.value).clamp(0.0, 1.0);
      final opacity = isReversing
          ? animation.value.clamp(0.0, 1.0)
          : const Interval(
              0.0,
              0.72,
              curve: Curves.easeOut,
            ).transform(animation.value);
      final isDark = Theme.of(dialogContext).brightness == Brightness.dark;
      final blurSigma = (8.0 * t).clamp(0.0, 8.0);
      final viewInsets = MediaQuery.viewInsetsOf(dialogContext);

      return Stack(
        fit: StackFit.expand,
        children: <Widget>[
          if (t > 0.01)
            IgnorePointer(
              child: BackdropFilter(
                filter: ImageFilter.blur(sigmaX: blurSigma, sigmaY: blurSigma),
                child: ColoredBox(
                  color: Colors.black.withValues(
                    alpha: (isDark ? 0.56 : 0.32) * t,
                  ),
                ),
              ),
            ),
          AnimatedPadding(
            duration: const Duration(milliseconds: 160),
            curve: Curves.easeOutCubic,
            padding: EdgeInsets.only(bottom: viewInsets.bottom),
            child: Center(
              child: Transform.translate(
                offset: Offset(0, 14 * (1.0 - t)),
                child: Transform.scale(
                  scale: 0.94 + 0.06 * t,
                  alignment: Alignment.center,
                  child: Opacity(opacity: opacity, child: child),
                ),
              ),
            ),
          ),
        ],
      );
    },
  );
}

/// Custom Satin Glass modal surface supporting smooth dimension morphing,
/// specular rim highlights, and unified header/body/footer rhythm.
class SatinModalShell extends StatelessWidget {
  const SatinModalShell({
    super.key,
    required this.width,
    this.height,
    this.maxHeight,
    required this.child,
    this.margin = const EdgeInsets.symmetric(horizontal: 16, vertical: 20),
    this.borderRadius = 20,
    this.animateDimensions = true,
  });

  final double width;
  final double? height;
  final double? maxHeight;
  final Widget child;
  final EdgeInsetsGeometry margin;
  final double borderRadius;
  final bool animateDimensions;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    final isDark = theme.brightness == Brightness.dark;
    final radius = BorderRadius.circular(borderRadius);
    if (ThemeUiEngineScope.isMiuixOf(context)) {
      final motion = ThemeUiEngineScope.motionOf(context);
      return SafeArea(
        minimum: margin.resolve(Directionality.of(context)),
        child: AnimatedContainer(
          duration: animateDimensions
              ? motion.detailSwitchDuration
              : Duration.zero,
          curve: motion.pageCurve,
          width: width,
          height: height,
          constraints: maxHeight == null
              ? null
              : BoxConstraints(maxHeight: maxHeight!),
          child: MiuixSurface(
            color: MiuixTheme.of(context).colors.background,
            cornerRadius: 28,
            shadowElevation: 18,
            child: Material(
              type: MaterialType.transparency,
              shape: const MiuixSquircleBorder(cornerRadius: 28),
              clipBehavior: Clip.antiAlias,
              child: child,
            ),
          ),
        ),
      );
    }
    final surfaceBase = Color.alphaBlend(
      scheme.primary.withValues(alpha: isDark ? 0.04 : 0.02),
      isDark ? scheme.surfaceContainerLow : scheme.surface,
    );
    final borderColor = isDark
        ? Colors.white.withValues(alpha: 0.11)
        : scheme.outlineVariant.withValues(alpha: 0.50);

    final Widget surfaceChild = OperitGlassSurface(
      layer: OperitGlassSurfaceLayer.panel,
      color: surfaceBase.withValues(alpha: isDark ? 0.92 : 0.96),
      borderRadius: radius,
      border: Border.all(color: borderColor, width: 1.0),
      material: true,
      child: Stack(
        children: <Widget>[
          Positioned(
            left: -36,
            top: -48,
            width: 240,
            height: 150,
            child: IgnorePointer(
              child: DecoratedBox(
                decoration: BoxDecoration(
                  gradient: RadialGradient(
                    colors: <Color>[
                      scheme.primary.withValues(alpha: isDark ? 0.11 : 0.07),
                      scheme.primary.withValues(alpha: 0),
                    ],
                  ),
                ),
              ),
            ),
          ),
          child,
        ],
      ),
    );

    final boxConstraints = maxHeight != null
        ? BoxConstraints(maxHeight: maxHeight!)
        : null;
    final boxDecoration = BoxDecoration(
      borderRadius: radius,
      boxShadow: <BoxShadow>[
        BoxShadow(
          color: Colors.black.withValues(alpha: isDark ? 0.50 : 0.16),
          blurRadius: 36,
          spreadRadius: -4,
          offset: const Offset(0, 18),
        ),
        BoxShadow(
          color: scheme.primary.withValues(alpha: isDark ? 0.08 : 0.05),
          blurRadius: 20,
          spreadRadius: -6,
          offset: const Offset(0, 4),
        ),
      ],
    );

    return SafeArea(
      minimum: margin is EdgeInsets ? margin as EdgeInsets : EdgeInsets.zero,
      child: Padding(
        padding: margin is EdgeInsets ? EdgeInsets.zero : margin,
        child: Material(
          type: MaterialType.transparency,
          child: animateDimensions
              ? AnimatedContainer(
                  duration: const Duration(milliseconds: 300),
                  curve: const Cubic(0.22, 1.0, 0.36, 1.0),
                  width: width,
                  height: height,
                  constraints: boxConstraints,
                  decoration: boxDecoration,
                  child: surfaceChild,
                )
              : Container(
                  width: width,
                  height: height,
                  constraints: boxConstraints,
                  decoration: boxDecoration,
                  child: surfaceChild,
                ),
        ),
      ),
    );
  }
}

/// Circular 30px interactive icon capsule used inside Satin modal headers.
class SatinModalIconButton extends StatefulWidget {
  const SatinModalIconButton({
    super.key,
    required this.icon,
    required this.onPressed,
    this.tooltip,
    this.size = 30,
    this.iconSize = 16,
  });

  final IconData icon;
  final VoidCallback? onPressed;
  final String? tooltip;
  final double size;
  final double iconSize;

  @override
  State<SatinModalIconButton> createState() => _SatinModalIconButtonState();
}

class _SatinModalIconButtonState extends State<SatinModalIconButton> {
  bool _hovered = false;
  bool _pressed = false;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    final isDark = theme.brightness == Brightness.dark;
    final enabled = widget.onPressed != null;

    if (ThemeUiEngineScope.isMiuixOf(context)) {
      final vector = miuixOs4VectorForIcon(widget.icon);
      return MiuixGlassIconButton(
        size: widget.size,
        tooltip: widget.tooltip,
        semanticLabel: widget.tooltip,
        inheritTopBarMaterial: false,
        onPressed: widget.onPressed,
        child: MiuixIcon(
          vector: vector,
          icon: vector == null ? widget.icon : null,
          size: widget.iconSize,
        ),
      );
    }
    Widget button = MouseRegion(
      cursor: enabled ? SystemMouseCursors.click : SystemMouseCursors.basic,
      onEnter: (_) {
        if (!_hovered) setState(() => _hovered = true);
      },
      onExit: (_) {
        if (_hovered || _pressed) {
          setState(() {
            _hovered = false;
            _pressed = false;
          });
        }
      },
      child: GestureDetector(
        behavior: HitTestBehavior.opaque,
        onTapDown: enabled ? (_) => setState(() => _pressed = true) : null,
        onTapUp: enabled ? (_) => setState(() => _pressed = false) : null,
        onTapCancel: () {
          if (_pressed) setState(() => _pressed = false);
        },
        onTap: widget.onPressed,
        child: AnimatedScale(
          scale: _pressed ? 0.90 : (_hovered && enabled ? 1.04 : 1.0),
          duration: Duration(milliseconds: _pressed ? 80 : 150),
          curve: Curves.easeOutCubic,
          child: AnimatedContainer(
            duration: const Duration(milliseconds: 160),
            curve: Curves.easeOutCubic,
            width: widget.size,
            height: widget.size,
            decoration: BoxDecoration(
              shape: BoxShape.circle,
              color: _hovered && enabled
                  ? scheme.onSurface.withValues(alpha: isDark ? 0.10 : 0.08)
                  : scheme.onSurface.withValues(alpha: isDark ? 0.045 : 0.04),
              border: Border.all(
                color: _hovered && enabled
                    ? scheme.outlineVariant.withValues(alpha: 0.45)
                    : scheme.outlineVariant.withValues(alpha: 0.18),
                width: 0.85,
              ),
            ),
            alignment: Alignment.center,
            child: Icon(
              widget.icon,
              size: widget.iconSize,
              color: enabled
                  ? (_hovered ? scheme.onSurface : scheme.onSurfaceVariant)
                  : scheme.onSurface.withValues(alpha: 0.34),
            ),
          ),
        ),
      ),
    );

    if (widget.tooltip != null) {
      button = Tooltip(message: widget.tooltip!, child: button);
    }
    return Semantics(
      button: true,
      enabled: enabled,
      label: widget.tooltip,
      child: button,
    );
  }
}

/// Tactile pill/rounded action button for Satin modal footers and toolbars.
class SatinModalActionButton extends StatefulWidget {
  const SatinModalActionButton({
    super.key,
    required this.label,
    required this.onPressed,
    this.icon,
    this.primary = false,
    this.tonal = false,
    this.destructive = false,
  });

  final String label;
  final VoidCallback? onPressed;
  final IconData? icon;
  final bool primary;
  final bool tonal;
  final bool destructive;

  @override
  State<SatinModalActionButton> createState() => _SatinModalActionButtonState();
}

class _SatinModalActionButtonState extends State<SatinModalActionButton> {
  bool _hovered = false;
  bool _pressed = false;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    final isDark = theme.brightness == Brightness.dark;
    final enabled = widget.onPressed != null;

    if (ThemeUiEngineScope.isMiuixOf(context)) {
      final palette = MiuixTheme.of(context).colors;
      final colors = widget.destructive || widget.tonal
          ? MiuixButtonColors(
              color: widget.destructive
                  ? palette.errorContainer
                  : palette.primaryContainer,
              contentColor: widget.destructive
                  ? palette.onErrorContainer
                  : palette.onPrimaryContainer,
              disabledColor: palette.disabledSecondary,
              disabledContentColor: palette.disabledOnSecondary,
            )
          : widget.primary
          ? MiuixButtonDefaults.buttonColorsPrimary(context)
          : MiuixButtonDefaults.buttonColors(context);
      return MiuixButton(
        onPressed: widget.onPressed,
        colors: colors,
        minHeight: 34,
        insideMargin: const EdgeInsets.symmetric(horizontal: 12, vertical: 7),
        child: Row(
          mainAxisSize: MainAxisSize.min,
          children: [
            if (widget.icon != null) ...[
              MiuixIcon(icon: widget.icon, size: 15),
              const SizedBox(width: 6),
            ],
            Flexible(
              child: Text(
                widget.label,
                maxLines: 1,
                overflow: TextOverflow.ellipsis,
              ),
            ),
          ],
        ),
      );
    }
    final Color bg;
    final Color fg;
    final Color border;
    if (!enabled) {
      bg = scheme.onSurface.withValues(alpha: isDark ? 0.05 : 0.04);
      fg = scheme.onSurface.withValues(alpha: 0.38);
      border = scheme.outlineVariant.withValues(alpha: 0.16);
    } else if (widget.primary) {
      bg = _hovered
          ? Color.alphaBlend(
              Colors.white.withValues(alpha: isDark ? 0.10 : 0.08),
              scheme.primary,
            )
          : scheme.primary;
      fg = scheme.onPrimary;
      border = scheme.primary.withValues(alpha: 0.85);
    } else if (widget.tonal) {
      bg = scheme.primary.withValues(
        alpha: _hovered ? (isDark ? 0.24 : 0.16) : (isDark ? 0.16 : 0.11),
      );
      fg = isDark ? scheme.onSurface : scheme.primary;
      border = scheme.primary.withValues(alpha: _hovered ? 0.55 : 0.34);
    } else if (widget.destructive) {
      bg = scheme.error.withValues(
        alpha: _hovered ? (isDark ? 0.18 : 0.13) : (isDark ? 0.11 : 0.07),
      );
      fg = scheme.error;
      border = scheme.error.withValues(alpha: _hovered ? 0.52 : 0.32);
    } else {
      bg = scheme.onSurface.withValues(
        alpha: _hovered ? (isDark ? 0.10 : 0.08) : (isDark ? 0.055 : 0.045),
      );
      fg = _hovered ? scheme.onSurface : scheme.onSurfaceVariant;
      border = scheme.outlineVariant.withValues(alpha: _hovered ? 0.45 : 0.26);
    }

    return Semantics(
      button: true,
      enabled: enabled,
      label: widget.label,
      child: MouseRegion(
        cursor: enabled ? SystemMouseCursors.click : SystemMouseCursors.basic,
        onEnter: (_) {
          if (!_hovered) setState(() => _hovered = true);
        },
        onExit: (_) {
          if (_hovered || _pressed) {
            setState(() {
              _hovered = false;
              _pressed = false;
            });
          }
        },
        child: GestureDetector(
          behavior: HitTestBehavior.opaque,
          onTapDown: enabled ? (_) => setState(() => _pressed = true) : null,
          onTapUp: enabled ? (_) => setState(() => _pressed = false) : null,
          onTapCancel: () {
            if (_pressed) setState(() => _pressed = false);
          },
          onTap: widget.onPressed,
          child: AnimatedScale(
            scale: _pressed ? 0.96 : (_hovered && enabled ? 1.015 : 1.0),
            duration: Duration(milliseconds: _pressed ? 80 : 150),
            curve: Curves.easeOutCubic,
            child: AnimatedContainer(
              duration: const Duration(milliseconds: 160),
              curve: Curves.easeOutCubic,
              height: 34,
              padding: EdgeInsets.symmetric(
                horizontal: widget.icon != null ? 12 : 15,
              ),
              decoration: BoxDecoration(
                color: bg,
                borderRadius: BorderRadius.circular(10),
                border: Border.all(color: border, width: 0.9),
                boxShadow: widget.primary && enabled
                    ? <BoxShadow>[
                        BoxShadow(
                          color: scheme.primary.withValues(
                            alpha: _hovered ? 0.30 : 0.18,
                          ),
                          blurRadius: _hovered ? 12 : 8,
                          offset: const Offset(0, 2),
                        ),
                      ]
                    : const <BoxShadow>[],
              ),
              child: Row(
                mainAxisSize: MainAxisSize.min,
                mainAxisAlignment: MainAxisAlignment.center,
                children: <Widget>[
                  if (widget.icon != null) ...<Widget>[
                    Icon(widget.icon, size: 15, color: fg),
                    const SizedBox(width: 6),
                  ],
                  Flexible(
                    child: Text(
                      widget.label,
                      maxLines: 1,
                      overflow: TextOverflow.ellipsis,
                      style: theme.textTheme.labelMedium?.copyWith(
                        color: fg,
                        fontWeight: FontWeight.w600,
                        letterSpacing: 0.1,
                      ),
                    ),
                  ),
                ],
              ),
            ),
          ),
        ),
      ),
    );
  }
}
