// ignore_for_file: file_names

import 'package:flutter/material.dart';
import 'package:operit_ui/operit_ui.dart';

import '../../../../common/interactions/DrawerGestureExclusion.dart';

/// Owns the workspace surface and keeps its gestures out of the phone drawer.
class WorkspacePanelSurface extends StatelessWidget {
  const WorkspacePanelSurface({
    super.key,
    this.surfaceStyle = ThemeSurfaceStyle.normal,
    required this.child,
  });

  final ThemeSurfaceStyle surfaceStyle;
  final Widget child;

  /// Excludes every tab, pane, and blank area before drawer gestures compete.
  @override
  Widget build(BuildContext context) {
    final colors = Theme.of(context).colorScheme;
    return DrawerGestureExclusion(
      child: DecoratedBox(
        position: DecorationPosition.foreground,
        // A one-sided border must be painted without a borderRadius, including
        // BorderRadius.zero. Keep it outside the glass surface's decoration.
        decoration: BoxDecoration(
          border: BorderDirectional(
            start: BorderSide(color: colors.onSurface.withValues(alpha: 0.12)),
          ),
        ),
        child: ThemeGlassSurface(
          color: colors.surface,
          surfaceStyle: surfaceStyle,
          layer: ThemeGlassSurfaceLayer.panel,
          child: child,
        ),
      ),
    );
  }
}
