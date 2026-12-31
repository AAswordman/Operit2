import 'package:flutter/material.dart';
import 'package:flutter_miuix/miuix.dart';

import '../model/theme_preference_defaults.dart';

/// Exposes the selected shared UI engine to widgets below the application root.
class ThemeUiEngineScope extends InheritedWidget {
  /// Creates the engine scope for one theme snapshot.
  const ThemeUiEngineScope({
    super.key,
    required this.uiEngine,
    required super.child,
  });

  /// Stable engine identifier stored in the appearance snapshot.
  final String uiEngine;

  /// Whether Miuix OS4 components should replace Material chrome.
  bool get isMiuix => uiEngine == ThemePreferenceDefaults.UI_ENGINE_MIUIX;

  /// Looks up the engine scope without failing outside the application root.
  static ThemeUiEngineScope? maybeOf(BuildContext context) {
    return context.dependOnInheritedWidgetOfExactType<ThemeUiEngineScope>();
  }

  /// Reports whether the nearest scope selected the Miuix engine.
  static bool isMiuixOf(BuildContext context) =>
      maybeOf(context)?.isMiuix ?? false;

  @override
  bool updateShouldNotify(covariant ThemeUiEngineScope oldWidget) {
    return uiEngine != oldWidget.uiEngine;
  }
}

/// Wraps content with a Miuix theme derived from the active Material scheme.
class OperitMiuixTheme extends StatelessWidget {
  /// Creates the Miuix theme bridge.
  const OperitMiuixTheme({super.key, required this.child});

  /// Content that reads [MiuixTheme] || renders Miuix widgets.
  final Widget child;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    return MiuixTheme(data: operitMiuixThemeData(theme, context), child: child);
  }
}

/// Projects the active Material scheme and typography into Miuix design tokens.
MiuixThemeData operitMiuixThemeData(ThemeData theme, BuildContext context) {
  final scheme = theme.colorScheme;
  final base = theme.brightness == Brightness.dark
      ? darkColorScheme()
      : lightColorScheme();
  final colors = base.copy(
    primary: scheme.primary,
    onPrimary: scheme.onPrimary,
    primaryVariant: scheme.primaryContainer,
    onPrimaryVariant: scheme.onPrimaryContainer,
    primaryContainer: scheme.primaryContainer,
    onPrimaryContainer: scheme.onPrimaryContainer,
    error: scheme.error,
    onError: scheme.onError,
    errorContainer: scheme.errorContainer,
    onErrorContainer: scheme.onErrorContainer,
    secondary: scheme.secondaryContainer,
    onSecondary: scheme.onSecondaryContainer,
    secondaryVariant: scheme.secondary,
    onSecondaryVariant: scheme.onSecondary,
    secondaryContainer: scheme.secondaryContainer,
    onSecondaryContainer: scheme.onSecondaryContainer,
    secondaryContainerVariant: scheme.secondaryContainer,
    onSecondaryContainerVariant: scheme.onSecondaryContainer,
    tertiaryContainer: scheme.tertiaryContainer,
    onTertiaryContainer: scheme.onTertiaryContainer,
    tertiaryContainerVariant: scheme.tertiaryContainer,
    background: scheme.surface,
    onBackground: scheme.onSurface,
    onBackgroundVariant: scheme.onSurfaceVariant,
    surface: scheme.surfaceContainerLow,
    onSurface: scheme.onSurface,
    surfaceVariant: scheme.surfaceContainerHigh,
    onSurfaceSecondary: scheme.onSurfaceVariant,
    onSurfaceVariantSummary: scheme.onSurfaceVariant,
    onSurfaceVariantActions: scheme.onSurfaceVariant,
    disabledOnSurface: scheme.onSurface.withValues(alpha: 0.38),
    surfaceContainer: scheme.surfaceContainer,
    onSurfaceContainer: scheme.onSurface,
    onSurfaceContainerVariant: scheme.onSurfaceVariant,
    surfaceContainerHigh: scheme.surfaceContainerHigh,
    onSurfaceContainerHigh: scheme.onSurfaceVariant,
    surfaceContainerHighest: scheme.surfaceContainerHighest,
    onSurfaceContainerHighest: scheme.onSurface,
    outline: scheme.outlineVariant,
    dividerLine: scheme.outlineVariant.withValues(alpha: 0.62),
    windowDimming: scheme.scrim.withValues(alpha: 0.32),
  );
  final baseTextStyles = defaultTextStyles();
  final body = theme.textTheme.bodyMedium;
  final textStyles = baseTextStyles.copy(
    main: _withFont(baseTextStyles.main, body),
    paragraph: _withFont(baseTextStyles.paragraph, body),
    body1: _withFont(baseTextStyles.body1, body),
    body2: _withFont(baseTextStyles.body2, body),
    button: _withFont(baseTextStyles.button, body),
    footnote1: _withFont(baseTextStyles.footnote1, body),
    footnote2: _withFont(baseTextStyles.footnote2, body),
    headline1: _withFont(baseTextStyles.headline1, body),
    headline2: _withFont(baseTextStyles.headline2, body),
    subtitle: _withFont(baseTextStyles.subtitle, body),
    title1: _withFont(baseTextStyles.title1, body),
    title2: _withFont(baseTextStyles.title2, body),
    title3: _withFont(baseTextStyles.title3, body),
    title4: _withFont(baseTextStyles.title4, body),
  );
  final boldText = MediaQuery.maybeBoldTextOf(context) ?? false;
  return MiuixThemeData(
    colors: colors,
    textStyles: textStyles,
    brightness: theme.brightness,
    fontWeightAdjustment: boldText ? 100 : 0,
  );
}

TextStyle _withFont(TextStyle style, TextStyle? source) => style.copyWith(
  fontFamily: source?.fontFamily,
  fontFamilyFallback: source?.fontFamilyFallback,
);

/// Maps shared Material icon semantics to the closest HyperOS 4 vector.
MiuixVectorIcon? miuixOs4VectorForIcon(IconData icon) {
  return switch (icon) {
    Icons.add || Icons.add_rounded => MiuixIcons.os4.add,
    Icons.arrow_back ||
    Icons.arrow_back_rounded ||
    Icons.arrow_back_ios => MiuixIcons.os4.chevronBackward,
    Icons.arrow_forward ||
    Icons.arrow_forward_rounded => MiuixIcons.os4.chevronForward,
    Icons.arrow_upward ||
    Icons.arrow_upward_rounded ||
    Icons.send => MiuixIcons.os4.send,
    Icons.attach_file || Icons.attach_file_rounded => MiuixIcons.os4.addCircle,
    Icons.brightness_auto_outlined ||
    Icons.brightness_auto => MiuixIcons.os4.theme,
    Icons.brightness_6_outlined ||
    Icons.dark_mode_outlined => MiuixIcons.os4.theme,
    Icons.check || Icons.check_rounded => MiuixIcons.os4.ok,
    Icons.close || Icons.close_rounded => MiuixIcons.os4.close,
    Icons.description || Icons.description_outlined => MiuixIcons.os4.file,
    Icons.image || Icons.image_outlined => MiuixIcons.os4.image,
    Icons.menu || Icons.menu_open || Icons.segment => MiuixIcons.os4.menu,
    Icons.mic || Icons.mic_none || Icons.mic_outlined => MiuixIcons.os4.mic,
    Icons.more_horiz => MiuixIcons.os4.more,
    Icons.search => MiuixIcons.os4.search,
    Icons.settings || Icons.settings_outlined => MiuixIcons.os4.settings,
    Icons.tune || Icons.tune_outlined => MiuixIcons.os4.tune,
    _ => null,
  };
}
