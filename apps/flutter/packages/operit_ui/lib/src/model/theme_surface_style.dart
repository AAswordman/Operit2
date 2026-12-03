/// Material treatment selected independently for each theme region.
enum ThemeSurfaceStyle { normal, liquidGlass, frosted }

/// Stable appearance keys shared by saved themes and all rendering clients.
enum ThemeSurfaceRegion {
  sidebar('sidebarSurfaceStyle', 'sidebar_surface_style'),
  sidebarButton('sidebarButtonSurfaceStyle', 'sidebar_button_surface_style'),
  topBar('topBarSurfaceStyle', 'top_bar_surface_style'),
  input('inputSurfaceStyle', 'input_surface_style'),
  cursorUserBubble(
    'cursorUserBubbleSurfaceStyle',
    'cursor_user_bubble_surface_style',
  ),
  userBubble('userBubbleSurfaceStyle', 'user_bubble_surface_style'),
  aiBubble('aiBubbleSurfaceStyle', 'ai_bubble_surface_style'),
  panel('panelSurfaceStyle', 'panel_surface_style'),
  card('cardSurfaceStyle', 'card_surface_style'),
  control('controlSurfaceStyle', 'control_surface_style');

  /// Declares the serialized snapshot and synchronized preference keys.
  const ThemeSurfaceRegion(this.jsonKey, this.preferenceKey);

  final String jsonKey;
  final String preferenceKey;
}
