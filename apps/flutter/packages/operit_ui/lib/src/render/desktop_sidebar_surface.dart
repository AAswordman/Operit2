import 'package:flutter/material.dart';

import '../assets/theme_asset_resolver.dart';
import '../model/theme_preference_snapshot.dart';
import 'theme_glass_surface.dart';
import '../model/theme_surface_style.dart';
import 'liquid_glass.dart';

/// Sidebar background shared by the client and Studio.
/// Navigation data and interactions remain owned by the caller.
class ThemeDesktopSidebarSurface extends StatelessWidget {
  /// Creates a sidebar with independently configured background and material.
  const ThemeDesktopSidebarSurface({
    super.key,
    required this.child,
    required this.color,
    required this.snapshot,
    this.showGlobalBackground = false,
    this.borderRadius = BorderRadius.zero,
    this.shadows = const <BoxShadow>[],
  });

  final Widget child;
  final Color color;
  final ThemePreferenceSnapshot snapshot;

  /// Lets the desktop surround show through a normal sidebar with no custom background.
  final bool showGlobalBackground;
  final BorderRadius borderRadius;
  final List<BoxShadow> shadows;

  /// Composes a private sidebar background and its independently selected material.
  @override
  Widget build(BuildContext context) {
    final style = snapshot.surfaceStyleFor(ThemeSurfaceRegion.sidebar);
    final hasImage = snapshot.useSidebarBackgroundImage;
    final customColor = snapshot.sidebarBackgroundColor;
    final base = customColor == null ? color : Color(customColor);
    final clearFill =
        hasImage ||
        (showGlobalBackground &&
            customColor == null &&
            snapshot.useBackgroundImage);
    final surface = ThemeGlassSurface(
      color: clearFill && style == ThemeSurfaceStyle.normal
          ? Colors.transparent
          : base,
      surfaceStyle: style,
      layer: ThemeGlassSurfaceLayer.panel,
      transparentAlpha: 0.24,
      borderRadius: borderRadius,
      shadows: shadows,
      child: child,
    );
    if (!hasImage) return surface;
    final reference = snapshot.sidebarBackgroundImageUri;
    if (reference == null || reference.isEmpty) {
      throw StateError(
        'Sidebar background image is enabled without an image reference',
      );
    }
    return ClipRRect(
      borderRadius: borderRadius,
      child: LiquidGlassBackdrop(
        fit: StackFit.passthrough,
        background: Stack(
          fit: StackFit.expand,
          children: [
            ColoredBox(color: base),
            Opacity(
              opacity: snapshot.sidebarBackgroundImageOpacity,
              child: ResolvedThemeImage(
                resolver: ThemeAssetScope.of(context),
                reference: reference,
                fit: BoxFit.cover,
              ),
            ),
          ],
        ),
        child: ThemeGlassSurfaceGroup(child: surface),
      ),
    );
  }
}

/// Uses the opaque theme surface for the normal sidebar material.
Color themeSidebarContainerColor(
  ColorScheme scheme, {
  required bool transparentSurface,
}) => transparentSurface
    ? scheme.surface.withValues(alpha: 0.04)
    : scheme.surface;
