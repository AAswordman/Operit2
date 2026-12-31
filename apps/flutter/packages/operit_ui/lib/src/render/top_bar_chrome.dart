import 'dart:ui' show ImageFilter;

import '../fonts/operit_font_weight.dart';
import 'package:flutter/material.dart';
import 'package:flutter_miuix/miuix.dart';
import 'package:flutter_svg/flutter_svg.dart';

import '../model/theme_surface_style.dart';
import 'miuix_theme_bridge.dart';
import 'theme_glass_surface.dart';

/// The title treatment used by the main app bar and the Studio fixture.
class ThemeTopBarTitle extends StatelessWidget {
  const ThemeTopBarTitle({
    super.key,
    required this.primaryText,
    required this.contentColor,
    this.secondaryText = '',
  });

  final String primaryText;
  final String secondaryText;
  final Color contentColor;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final isMiuix = ThemeUiEngineScope.isMiuixOf(context);
    final miuixStyles = isMiuix ? MiuixTheme.of(context).textStyles : null;
    return Row(
      crossAxisAlignment: CrossAxisAlignment.center,
      children: <Widget>[
        if (primaryText.isNotEmpty)
          Flexible(
            fit: FlexFit.loose,
            child: isMiuix
                ? MiuixText(
                    primaryText,
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                    style: miuixStyles!.subtitle,
                    color: contentColor,
                    fontWeight: OperitFontWeight.bold,
                  )
                : Text(
                    primaryText,
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                    style: theme.textTheme.titleSmall?.copyWith(
                      color: contentColor,
                      fontWeight: OperitFontWeight.bold,
                    ),
                  ),
          ),
        if (primaryText.isNotEmpty && secondaryText.isNotEmpty)
          Padding(
            padding: const EdgeInsets.symmetric(horizontal: 6),
            child: Text(
              '-',
              style: theme.textTheme.bodySmall?.copyWith(
                color: contentColor.withValues(alpha: 0.6),
                fontWeight: OperitFontWeight.regular,
              ),
            ),
          ),
        if (secondaryText.isNotEmpty)
          Flexible(
            child: isMiuix
                ? MiuixText(
                    secondaryText,
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                    style: miuixStyles!.body2,
                    color: contentColor.withValues(alpha: 0.85),
                  )
                : Text(
                    secondaryText,
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                    style: theme.textTheme.bodySmall?.copyWith(
                      color: contentColor.withValues(alpha: 0.85),
                    ),
                  ),
          ),
      ],
    );
  }
}

/// Shared visual frame for the main client bar. Routing and action creation
/// remain with the host; this widget owns only the fixed paint geometry.
class ThemeTopBarChrome extends StatelessWidget {
  const ThemeTopBarChrome({
    super.key,
    required this.title,
    this.navigationIcon,
    this.navigationTooltip,
    this.onNavigationPressed,
    required this.contentColor,
    required this.contentForeground,
    this.surfaceStyle = ThemeSurfaceStyle.normal,
    this.topPadding = 0,
    this.flipNavigationIcon = false,
    this.actions = const <Widget>[],
  });

  /// Shared vertical geometry for the app bar and desktop sidebar headers.
  static const double toolbarHeight = 64;

  /// Keeps adjacent workspace and plugin actions evenly sized.
  static const Size actionSize = Size(36, 48);

  /// Insets the last icon by 4 dp without shrinking its tap target.
  static const trailingIconPadding = EdgeInsetsDirectional.only(end: 8);

  final Widget title;
  final IconData? navigationIcon;
  final String? navigationTooltip;
  final VoidCallback? onNavigationPressed;
  final Color contentColor;
  final Color contentForeground;
  final ThemeSurfaceStyle surfaceStyle;
  final double topPadding;
  final bool flipNavigationIcon;
  final List<Widget> actions;

  @override
  Widget build(BuildContext context) {
    final navIcon = navigationIcon;
    final useMiuix = ThemeUiEngineScope.isMiuixOf(context);
    final miuixNavigation = useMiuix && navIcon != null
        ? _miuixNavigationVector(navIcon)
        : null;
    final Widget? navigationButton;
    if (navIcon == null) {
      navigationButton = null;
    } else if (useMiuix) {
      final vector = miuixNavigation;
      final child = vector != null
          ? MiuixIcon(vector: vector, size: 22, tint: contentForeground)
          : Icon(navIcon, color: contentForeground);
      navigationButton = MiuixGlassIconButton(
        onPressed: onNavigationPressed,
        inheritTopBarMaterial: false,
        size: 40,
        tooltip: navigationTooltip,
        semanticLabel: navigationTooltip,
        child: flipNavigationIcon
            ? Transform.flip(flipX: true, child: child)
            : child,
      );
    } else {
      final navigationIconWidget = Icon(navIcon, color: contentForeground);
      navigationButton = IconButton(
        onPressed: onNavigationPressed,
        icon: flipNavigationIcon
            ? Transform(
                alignment: Alignment.center,
                transform: Matrix4.identity()
                  ..scaleByDouble(-1.0, 1.0, 1.0, 1.0),
                child: navigationIconWidget,
              )
            : navigationIconWidget,
        tooltip: navigationTooltip,
      );
    }
    final bar = SizedBox(
      height: topPadding + toolbarHeight,
      child: Padding(
        padding: EdgeInsets.only(top: topPadding),
        child: Row(
          children: <Widget>[
            if (navigationButton != null) ...<Widget>[
              const SizedBox(width: 4),
              SizedBox(
                width: 48,
                height: 48,
                child: Center(child: navigationButton),
              ),
            ] else ...<Widget>[const SizedBox(width: 16)],
            Expanded(child: title),
            ...actions,
            if (navIcon == null && actions.isNotEmpty) const SizedBox(width: 8),
          ],
        ),
      ),
    );
    if (useMiuix) {
      final colors = MiuixTheme.of(context).colors;
      final resolvedBackground = contentColor == Colors.transparent
          ? colors.background.withValues(alpha: 0.80)
          : contentColor.withValues(alpha: 0.90);
      return ClipRect(
        child: BackdropFilter(
          filter: ImageFilter.blur(sigmaX: 18, sigmaY: 18),
          child: MiuixSurface(
            color: resolvedBackground,
            cornerRadius: 0,
            squircleEnabled: false,
            border: Border(
              bottom: BorderSide(
                color: colors.dividerLine.withValues(alpha: 0.5),
                width: 0.6,
              ),
            ),
            child: bar,
          ),
        ),
      );
    }
    return ThemeGlassSurface(
      color: contentColor,
      surfaceStyle: surfaceStyle,
      layer: ThemeGlassSurfaceLayer.panel,
      child: bar,
    );
  }
}

MiuixVectorIcon? _miuixNavigationVector(IconData icon) {
  if (icon == Icons.arrow_back ||
      icon == Icons.arrow_back_rounded ||
      icon == Icons.arrow_back_ios) {
    return MiuixIcons.os4.chevronBackward;
  }
  if (icon == Icons.segment ||
      icon == Icons.menu ||
      icon == Icons.menu_open ||
      icon == Icons.menu_rounded) {
    return MiuixIcons.os4.menu;
  }
  if (icon == Icons.close || icon == Icons.close_rounded) {
    return MiuixIcons.os4.close;
  }
  return null;
}

/// Shared workspace toggle used as a top-bar action.
class ThemeWorkspaceTopBarButton extends StatelessWidget {
  const ThemeWorkspaceTopBarButton({
    super.key,
    required this.open,
    required this.hasBoundWorkspace,
    required this.onPressed,
    required this.tooltip,
    this.iconPadding = EdgeInsets.zero,
  });

  final EdgeInsetsGeometry iconPadding;
  final bool open;
  final bool hasBoundWorkspace;
  final VoidCallback onPressed;
  final String tooltip;

  static const String _workspaceClosedSvg = '''
<svg xmlns="http://www.w3.org/2000/svg" width="20" height="20" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round">
  <rect width="18" height="18" x="3" y="3" rx="3"/>
  <path d="M15 3v18"/>
</svg>''';

  static const String _workspaceOpenSvg = '''
<svg xmlns="http://www.w3.org/2000/svg" width="20" height="20" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round">
  <rect width="18" height="18" x="3" y="3" rx="3"/>
  <path d="M15 3v18"/>
  <path d="M15 3h3a3 3 0 0 1 3 3v12a3 3 0 0 1-3 3h-3V3z" fill="currentColor"/>
</svg>''';

  /// Keeps the full button tappable when the trailing icon is inset.
  @override
  Widget build(BuildContext context) {
    final scheme = Theme.of(context).colorScheme;
    final iconColor = open ? scheme.primary : scheme.onSurface;
    if (ThemeUiEngineScope.isMiuixOf(context)) {
      return SizedBox.fromSize(
        size: ThemeTopBarChrome.actionSize,
        child: Center(
          child: MiuixGlassIconButton(
            onPressed: onPressed,
            inheritTopBarMaterial: false,
            size: 36,
            tooltip: tooltip,
            semanticLabel: tooltip,
            child: MiuixIcon(
              vector: MiuixIcons.os4.sidebar,
              size: 20,
              tint: iconColor,
            ),
          ),
        ),
      );
    }
    return SizedBox.fromSize(
      size: ThemeTopBarChrome.actionSize,
      child: IconButton(
        padding: iconPadding,
        onPressed: onPressed,
        // A label on the SVG itself creates a separate image node.
        icon: Semantics(
          label: tooltip,
          excludeSemantics: true,
          child: SvgPicture.string(
            open ? _workspaceOpenSvg : _workspaceClosedSvg,
            width: 20,
            height: 20,
            colorFilter: ColorFilter.mode(iconColor, BlendMode.srcIn),
          ),
        ),
        tooltip: tooltip,
      ),
    );
  }
}
