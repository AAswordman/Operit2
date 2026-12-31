import 'package:flutter/material.dart';
import 'package:flutter_miuix/miuix.dart';

import '../model/theme_preference_snapshot.dart';
import 'theme_data.dart' show operitSystemUiOverlayStyle;
import 'ui_engine.dart';

export 'ui_engine.dart'
    show OperitUiEngine, OperitUiMotionSpec, ThemeUiEngineScope;

/// Wraps content with a Miuix theme derived directly from the resolved engine
/// colors instead of projecting the Material [Theme] widget.
class OperitMiuixTheme extends StatelessWidget {
  /// Creates the standalone Miuix theme boundary.
  const OperitMiuixTheme({
    super.key,
    required this.colorScheme,
    required this.themePreferenceSnapshot,
    required this.fontFamily,
    required this.fontFamilyFallback,
    required this.child,
  });

  /// Resolved application palette for the active brightness.
  final ColorScheme colorScheme;

  /// Appearance snapshot that carries scale and engine preferences.
  final ThemePreferenceSnapshot themePreferenceSnapshot;

  /// Bundled or custom cursor font family.
  final String? fontFamily;

  /// Fallback font stack from the active theme snapshot.
  final List<String> fontFamilyFallback;

  /// Content that reads [MiuixTheme] or renders Miuix widgets.
  final Widget child;

  @override
  Widget build(BuildContext context) {
    return MiuixTheme(
      data: buildOperitMiuixThemeData(
        colorScheme,
        themePreferenceSnapshot,
        fontFamily: fontFamily,
        fontFamilyFallback: fontFamilyFallback,
        boldText: MediaQuery.maybeBoldTextOf(context) ?? false,
      ),
      child: child,
    );
  }
}

/// Builds independent Miuix design tokens from the resolved application
/// ColorScheme, typography configuration and font snapshot.
MiuixThemeData buildOperitMiuixThemeData(
  ColorScheme colorScheme,
  ThemePreferenceSnapshot themePreferenceSnapshot, {
  required String? fontFamily,
  required List<String> fontFamilyFallback,
  bool boldText = false,
}) {
  final scheme = colorScheme;
  final base = scheme.brightness == Brightness.dark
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
    disabledPrimary: scheme.primary.withValues(alpha: 0.38),
    disabledOnPrimary: scheme.onPrimary.withValues(alpha: 0.62),
    disabledPrimaryButton: scheme.primary.withValues(alpha: 0.32),
    disabledOnPrimaryButton: scheme.onPrimary.withValues(alpha: 0.68),
    disabledPrimarySlider: scheme.primary.withValues(alpha: 0.36),
    secondary: scheme.secondary,
    onSecondary: scheme.onSecondary,
    secondaryVariant: scheme.secondaryContainer,
    onSecondaryVariant: scheme.onSecondaryContainer,
    disabledSecondary: scheme.onSurface.withValues(alpha: 0.14),
    disabledOnSecondary: scheme.onSurface.withValues(alpha: 0.38),
    disabledSecondaryVariant: scheme.onSurface.withValues(alpha: 0.08),
    disabledOnSecondaryVariant: scheme.onSurface.withValues(alpha: 0.30),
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
    sliderKeyPoint: scheme.primary,
    sliderKeyPointForeground: scheme.onPrimary,
    sliderBackground: scheme.secondaryContainer,
  );
  final baseTextStyles = defaultTextStyles();
  final fontScale = themePreferenceSnapshot.fontScale;
  TextStyle scaled(TextStyle style) =>
      _withMiuixFont(style, fontFamily, fontFamilyFallback, fontScale);
  final textStyles = baseTextStyles.copy(
    main: scaled(baseTextStyles.main),
    paragraph: scaled(baseTextStyles.paragraph),
    body1: scaled(baseTextStyles.body1),
    body2: scaled(baseTextStyles.body2),
    button: scaled(baseTextStyles.button),
    footnote1: scaled(baseTextStyles.footnote1),
    footnote2: scaled(baseTextStyles.footnote2),
    headline1: scaled(baseTextStyles.headline1),
    headline2: scaled(baseTextStyles.headline2),
    subtitle: scaled(baseTextStyles.subtitle),
    title1: scaled(baseTextStyles.title1),
    title2: scaled(baseTextStyles.title2),
    title3: scaled(baseTextStyles.title3),
    title4: scaled(baseTextStyles.title4),
  );
  return MiuixThemeData(
    colors: colors,
    textStyles: textStyles,
    brightness: scheme.brightness,
    fontWeightAdjustment: boldText ? 100 : 0,
  );
}

TextStyle _withMiuixFont(
  TextStyle style,
  String? fontFamily,
  List<String> fontFamilyFallback,
  double fontScale,
) {
  var resolved = style;
  if (fontFamily != null || fontFamilyFallback.isNotEmpty) {
    resolved = resolved.copyWith(
      fontFamily: fontFamily,
      fontFamilyFallback: fontFamilyFallback.isEmpty
          ? null
          : fontFamilyFallback,
    );
  }
  return resolved.apply(fontSizeFactor: fontScale);
}

/// Compatibility Material theme for legacy page widgets rendered inside the
/// Miuix engine. It deliberately removes Material ripples, replaces Material
/// transitions and restyles legacy controls so the two engines stay visually
/// and behaviorally distinct.
ThemeData buildOperitMiuixCompatibilityThemeData(
  ColorScheme colorScheme,
  ThemePreferenceSnapshot themePreferenceSnapshot, {
  required String? fontFamily,
  required List<String> fontFamilyFallback,
  MiuixThemeData? resolvedTheme,
}) {
  final scheme = colorScheme;
  final miuix =
      resolvedTheme ??
      buildOperitMiuixThemeData(
        scheme,
        themePreferenceSnapshot,
        fontFamily: fontFamily,
        fontFamilyFallback: fontFamilyFallback,
      );
  final colors = miuix.colors;
  // Derive legacy control defaults from this engine's own typography.
  final styles = miuix.textStyles;
  final base = ThemeData(
    colorScheme: scheme,
    fontFamily: fontFamily,
    fontFamilyFallback: fontFamilyFallback,
    textTheme: TextTheme(
      headlineLarge: styles.headline1,
      headlineMedium: styles.headline2,
      headlineSmall: styles.title1,
      titleLarge: styles.title2,
      titleMedium: styles.title3,
      titleSmall: styles.subtitle,
      bodyLarge: styles.main,
      bodyMedium: styles.body1,
      bodySmall: styles.body2,
      labelLarge: styles.button,
      labelMedium: styles.footnote1,
      labelSmall: styles.footnote2,
    ),
  );
  final textTheme = base.textTheme;
  final onSurface = colors.onSurface;
  final onSurfaceVariant = colors.onBackgroundVariant;
  final radius16 = BorderRadius.circular(16);
  final radius20 = BorderRadius.circular(20);
  final radius28 = BorderRadius.circular(28);

  final buttonStyle = ButtonStyle(
    animationDuration: const Duration(milliseconds: 180),
    shape: WidgetStatePropertyAll<RoundedRectangleBorder>(
      RoundedRectangleBorder(borderRadius: radius16),
    ),
    elevation: const WidgetStatePropertyAll(0),
    shadowColor: const WidgetStatePropertyAll(Colors.transparent),
    surfaceTintColor: const WidgetStatePropertyAll(Colors.transparent),
    overlayColor: WidgetStateProperty.resolveWith((states) {
      if (states.contains(WidgetState.pressed)) {
        return onSurface.withValues(alpha: 0.08);
      }
      if (states.contains(WidgetState.hovered) ||
          states.contains(WidgetState.focused)) {
        return onSurface.withValues(alpha: 0.05);
      }
      return Colors.transparent;
    }),
    padding: const WidgetStatePropertyAll(
      EdgeInsets.symmetric(horizontal: 16, vertical: 10),
    ),
    minimumSize: const WidgetStatePropertyAll(Size(58, 40)),
    textStyle: WidgetStatePropertyAll(
      textTheme.labelLarge?.copyWith(fontWeight: FontWeight.w600),
    ),
  );

  final outlinedStyle = buttonStyle.copyWith(
    backgroundColor: const WidgetStatePropertyAll(Colors.transparent),
    foregroundColor: WidgetStateProperty.resolveWith((states) {
      if (states.contains(WidgetState.disabled)) {
        return colors.disabledOnSurface;
      }
      return onSurface;
    }),
    side: WidgetStatePropertyAll(
      BorderSide(color: colors.outline.withValues(alpha: 0.8), width: 1),
    ),
  );

  final textButtonStyle = buttonStyle.copyWith(
    backgroundColor: const WidgetStatePropertyAll(Colors.transparent),
    foregroundColor: WidgetStateProperty.resolveWith((states) {
      if (states.contains(WidgetState.disabled)) {
        return colors.disabledOnSurface;
      }
      return colors.primary;
    }),
    minimumSize: const WidgetStatePropertyAll(Size(0, 40)),
    padding: const WidgetStatePropertyAll(
      EdgeInsets.symmetric(horizontal: 14, vertical: 8),
    ),
  );

  return base.copyWith(
    splashFactory: NoSplash.splashFactory,
    splashColor: Colors.transparent,
    highlightColor: Colors.transparent,
    hoverColor: onSurface.withValues(alpha: 0.05),
    focusColor: colors.primary.withValues(alpha: 0.16),
    disabledColor: colors.disabledOnSurface,
    dividerColor: colors.dividerLine,
    scaffoldBackgroundColor: Colors.transparent,
    canvasColor: colors.surface,
    cardColor: colors.surfaceContainer,
    primaryColor: colors.primary,
    pageTransitionsTheme: PageTransitionsTheme(
      builders: <TargetPlatform, PageTransitionsBuilder>{
        for (final platform in TargetPlatform.values)
          platform: const _OperitMiuixPageTransitionsBuilder(),
      },
    ),
    filledButtonTheme: FilledButtonThemeData(
      style: buttonStyle.copyWith(
        backgroundColor: WidgetStateProperty.resolveWith((states) {
          if (states.contains(WidgetState.disabled)) {
            return colors.disabledPrimaryButton;
          }
          return colors.primary;
        }),
        foregroundColor: WidgetStateProperty.resolveWith((states) {
          if (states.contains(WidgetState.disabled)) {
            return colors.disabledOnPrimaryButton;
          }
          return colors.onPrimary;
        }),
      ),
    ),
    elevatedButtonTheme: ElevatedButtonThemeData(
      style: buttonStyle.copyWith(
        backgroundColor: WidgetStatePropertyAll(colors.surfaceContainerHigh),
        foregroundColor: WidgetStatePropertyAll(onSurface),
      ),
    ),
    outlinedButtonTheme: OutlinedButtonThemeData(style: outlinedStyle),
    textButtonTheme: TextButtonThemeData(style: textButtonStyle),
    iconButtonTheme: IconButtonThemeData(
      style: ButtonStyle(
        animationDuration: const Duration(milliseconds: 180),
        shape: const WidgetStatePropertyAll(CircleBorder()),
        overlayColor: WidgetStateProperty.resolveWith((states) {
          if (states.contains(WidgetState.pressed)) {
            return onSurface.withValues(alpha: 0.10);
          }
          if (states.contains(WidgetState.hovered) ||
              states.contains(WidgetState.focused)) {
            return onSurface.withValues(alpha: 0.06);
          }
          return Colors.transparent;
        }),
        foregroundColor: WidgetStateProperty.resolveWith((states) {
          if (states.contains(WidgetState.disabled)) {
            return colors.disabledOnSurface;
          }
          return onSurface;
        }),
      ),
    ),
    switchTheme: SwitchThemeData(
      thumbColor: WidgetStateProperty.resolveWith((states) {
        if (states.contains(WidgetState.disabled)) {
          return states.contains(WidgetState.selected)
              ? colors.disabledOnPrimary
              : colors.disabledOnSecondary;
        }
        return states.contains(WidgetState.selected)
            ? colors.onPrimary
            : colors.onSurface;
      }),
      trackColor: WidgetStateProperty.resolveWith((states) {
        if (states.contains(WidgetState.disabled)) {
          return states.contains(WidgetState.selected)
              ? colors.disabledPrimary
              : colors.disabledSecondary;
        }
        return states.contains(WidgetState.selected)
            ? colors.primary
            : colors.secondary.withValues(alpha: 0.55);
      }),
      trackOutlineColor: const WidgetStatePropertyAll(Colors.transparent),
      materialTapTargetSize: MaterialTapTargetSize.shrinkWrap,
    ),
    checkboxTheme: CheckboxThemeData(
      fillColor: WidgetStateProperty.resolveWith((states) {
        if (states.contains(WidgetState.disabled)) {
          return colors.disabledPrimary;
        }
        return states.contains(WidgetState.selected)
            ? colors.primary
            : Colors.transparent;
      }),
      checkColor: WidgetStatePropertyAll(colors.onPrimary),
      side: BorderSide(color: colors.outline, width: 1.8),
      shape: RoundedRectangleBorder(borderRadius: BorderRadius.circular(6)),
      overlayColor: const WidgetStatePropertyAll(Colors.transparent),
      materialTapTargetSize: MaterialTapTargetSize.shrinkWrap,
    ),
    radioTheme: RadioThemeData(
      fillColor: WidgetStateProperty.resolveWith((states) {
        if (states.contains(WidgetState.disabled)) {
          return colors.disabledOnSurface;
        }
        return states.contains(WidgetState.selected)
            ? colors.primary
            : colors.outline;
      }),
      overlayColor: const WidgetStatePropertyAll(Colors.transparent),
      materialTapTargetSize: MaterialTapTargetSize.shrinkWrap,
    ),
    // ignore: deprecated_member_use
    sliderTheme: SliderThemeData(
      // ignore: deprecated_member_use
      year2023: false,
      trackHeight: 6,
      activeTrackColor: colors.primary,
      inactiveTrackColor: colors.secondaryContainer,
      disabledActiveTrackColor: colors.disabledPrimarySlider,
      disabledInactiveTrackColor: colors.disabledSecondary,
      thumbColor: colors.primary,
      disabledThumbColor: colors.disabledPrimarySlider,
      overlayColor: colors.primary.withValues(alpha: 0.12),
      thumbShape: const RoundSliderThumbShape(enabledThumbRadius: 8),
      overlayShape: const RoundSliderOverlayShape(overlayRadius: 16),
      trackShape: const RoundedRectSliderTrackShape(),
    ),
    progressIndicatorTheme: ProgressIndicatorThemeData(
      color: colors.primary,
      linearTrackColor: colors.secondaryContainer,
      circularTrackColor: colors.secondaryContainer,
      linearMinHeight: 6,
      refreshBackgroundColor: colors.surfaceContainerHigh,
    ),
    inputDecorationTheme: InputDecorationTheme(
      filled: true,
      fillColor: colors.secondaryContainer.withValues(alpha: 0.78),
      isDense: false,
      contentPadding: const EdgeInsets.symmetric(horizontal: 16, vertical: 14),
      border: OutlineInputBorder(
        borderRadius: radius16,
        borderSide: BorderSide.none,
      ),
      enabledBorder: OutlineInputBorder(
        borderRadius: radius16,
        borderSide: BorderSide.none,
      ),
      disabledBorder: OutlineInputBorder(
        borderRadius: radius16,
        borderSide: BorderSide.none,
      ),
      focusedBorder: OutlineInputBorder(
        borderRadius: radius16,
        borderSide: BorderSide(color: colors.primary, width: 2),
      ),
      errorBorder: OutlineInputBorder(
        borderRadius: radius16,
        borderSide: BorderSide(color: colors.error, width: 1.5),
      ),
      focusedErrorBorder: OutlineInputBorder(
        borderRadius: radius16,
        borderSide: BorderSide(color: colors.error, width: 2),
      ),
      labelStyle: textTheme.bodyMedium?.copyWith(
        color: colors.onSecondaryContainer.withValues(alpha: 0.72),
      ),
      floatingLabelStyle: textTheme.bodyMedium?.copyWith(
        color: colors.primary,
        fontWeight: FontWeight.w600,
      ),
      hintStyle: textTheme.bodyMedium?.copyWith(
        color: colors.onSecondaryContainer.withValues(alpha: 0.56),
      ),
      helperStyle: textTheme.bodySmall?.copyWith(color: onSurfaceVariant),
      errorStyle: textTheme.bodySmall?.copyWith(color: colors.error),
      prefixIconColor: colors.onSecondaryContainer,
      suffixIconColor: colors.onSecondaryContainer,
    ),
    dialogTheme: DialogThemeData(
      backgroundColor: colors.background,
      surfaceTintColor: Colors.transparent,
      shadowColor: scheme.shadow.withValues(alpha: 0.24),
      elevation: 0,
      shape: RoundedRectangleBorder(borderRadius: radius28),
      clipBehavior: Clip.antiAlias,
      insetPadding: const EdgeInsets.symmetric(horizontal: 20, vertical: 24),
      titleTextStyle: textTheme.titleLarge?.copyWith(
        color: colors.onBackground,
        fontWeight: FontWeight.w600,
        fontSize: 20,
      ),
      contentTextStyle: textTheme.bodyMedium?.copyWith(
        color: colors.onSurfaceSecondary,
        height: 1.45,
      ),
      actionsPadding: const EdgeInsets.fromLTRB(24, 0, 24, 20),
      iconColor: colors.primary,
      barrierColor: colors.windowDimming,
    ),
    bottomSheetTheme: BottomSheetThemeData(
      backgroundColor: colors.background,
      modalBackgroundColor: colors.background,
      surfaceTintColor: Colors.transparent,
      elevation: 0,
      modalElevation: 0,
      modalBarrierColor: colors.windowDimming,
      dragHandleColor: colors.onSurfaceSecondary.withValues(alpha: 0.36),
      dragHandleSize: const Size(32, 4),
      clipBehavior: Clip.antiAlias,
      shape: RoundedRectangleBorder(
        borderRadius: const BorderRadius.vertical(top: Radius.circular(28)),
      ),
    ),
    popupMenuTheme: PopupMenuThemeData(
      color: colors.surfaceContainerHigh,
      shape: RoundedRectangleBorder(borderRadius: radius20),
      menuPadding: const EdgeInsets.symmetric(vertical: 6, horizontal: 4),
      elevation: 4,
      shadowColor: scheme.shadow.withValues(alpha: 0.16),
      surfaceTintColor: Colors.transparent,
      textStyle: textTheme.bodyMedium?.copyWith(color: onSurface),
    ),
    menuTheme: MenuThemeData(
      style: MenuStyle(
        backgroundColor: WidgetStatePropertyAll(colors.surfaceContainerHigh),
        shadowColor: WidgetStatePropertyAll(
          scheme.shadow.withValues(alpha: 0.16),
        ),
        surfaceTintColor: const WidgetStatePropertyAll(Colors.transparent),
        elevation: const WidgetStatePropertyAll(4),
        padding: const WidgetStatePropertyAll(
          EdgeInsets.symmetric(vertical: 6, horizontal: 4),
        ),
        shape: WidgetStatePropertyAll(
          RoundedRectangleBorder(borderRadius: radius20),
        ),
      ),
    ),
    menuButtonTheme: MenuButtonThemeData(
      style: ButtonStyle(
        foregroundColor: WidgetStatePropertyAll(onSurface),
        textStyle: WidgetStatePropertyAll(textTheme.bodyMedium),
        padding: const WidgetStatePropertyAll(
          EdgeInsets.symmetric(horizontal: 12, vertical: 8),
        ),
        minimumSize: const WidgetStatePropertyAll(Size(0, 44)),
        shape: WidgetStatePropertyAll(
          RoundedRectangleBorder(borderRadius: BorderRadius.circular(14)),
        ),
        overlayColor: WidgetStatePropertyAll(onSurface.withValues(alpha: 0.06)),
      ),
    ),
    dropdownMenuTheme: DropdownMenuThemeData(
      textStyle: textTheme.bodyMedium?.copyWith(color: onSurface),
      menuStyle: MenuStyle(
        backgroundColor: WidgetStatePropertyAll(colors.surfaceContainerHigh),
        shadowColor: WidgetStatePropertyAll(
          scheme.shadow.withValues(alpha: 0.16),
        ),
        surfaceTintColor: const WidgetStatePropertyAll(Colors.transparent),
        elevation: const WidgetStatePropertyAll(4),
        padding: const WidgetStatePropertyAll(
          EdgeInsets.symmetric(vertical: 6),
        ),
        shape: WidgetStatePropertyAll(
          RoundedRectangleBorder(borderRadius: radius20),
        ),
      ),
    ),
    appBarTheme: AppBarTheme(
      backgroundColor: colors.background,
      foregroundColor: onSurface,
      surfaceTintColor: Colors.transparent,
      elevation: 0,
      scrolledUnderElevation: 0,
      centerTitle: true,
      toolbarHeight: 56,
      systemOverlayStyle: operitSystemUiOverlayStyle(scheme),
      iconTheme: IconThemeData(color: onSurface, size: 22),
      actionsIconTheme: IconThemeData(color: onSurface, size: 22),
      titleTextStyle: textTheme.titleMedium?.copyWith(
        color: onSurface,
        fontWeight: FontWeight.w600,
        fontFamily: fontFamily,
        fontFamilyFallback: fontFamilyFallback,
      ),
    ),
    cardTheme: CardThemeData(
      color: colors.surfaceContainer,
      surfaceTintColor: Colors.transparent,
      shadowColor: Colors.transparent,
      elevation: 0,
      margin: EdgeInsets.zero,
      clipBehavior: Clip.antiAlias,
      shape: RoundedRectangleBorder(borderRadius: radius20),
    ),
    dividerTheme: DividerThemeData(
      color: colors.dividerLine,
      thickness: 1,
      space: 1,
    ),
    listTileTheme: ListTileThemeData(
      textColor: onSurface,
      iconColor: onSurfaceVariant,
      selectedColor: colors.primary,
      selectedTileColor: colors.primary.withValues(alpha: 0.10),
      tileColor: Colors.transparent,
      shape: RoundedRectangleBorder(borderRadius: radius16),
      contentPadding: const EdgeInsets.symmetric(horizontal: 12),
      horizontalTitleGap: 12,
      minVerticalPadding: 6,
      enableFeedback: false,
      titleTextStyle: textTheme.bodyMedium?.copyWith(color: onSurface),
      subtitleTextStyle: textTheme.bodySmall?.copyWith(color: onSurfaceVariant),
      leadingAndTrailingTextStyle: textTheme.labelSmall?.copyWith(
        color: onSurfaceVariant,
      ),
    ),
    chipTheme: ChipThemeData(
      backgroundColor: colors.secondaryContainer.withValues(alpha: 0.55),
      disabledColor: colors.disabledSecondary,
      selectedColor: colors.primaryContainer,
      secondarySelectedColor: colors.primaryContainer,
      shadowColor: Colors.transparent,
      selectedShadowColor: Colors.transparent,
      surfaceTintColor: Colors.transparent,
      checkmarkColor: colors.onPrimaryContainer,
      elevation: 0,
      pressElevation: 0,
      showCheckmark: false,
      labelStyle: textTheme.bodyMedium?.copyWith(color: onSurface),
      padding: const EdgeInsets.symmetric(horizontal: 10, vertical: 6),
      shape: RoundedRectangleBorder(borderRadius: BorderRadius.circular(12)),
      side: BorderSide(color: colors.outline.withValues(alpha: 0.5)),
    ),
    tooltipTheme: TooltipThemeData(
      decoration: BoxDecoration(
        color: onSurface.withValues(alpha: 0.92),
        borderRadius: BorderRadius.circular(12),
      ),
      textStyle: textTheme.bodySmall?.copyWith(
        color: colors.background,
        fontWeight: FontWeight.w500,
      ),
      padding: const EdgeInsets.symmetric(horizontal: 10, vertical: 6),
      waitDuration: const Duration(milliseconds: 350),
    ),
    textSelectionTheme: TextSelectionThemeData(
      cursorColor: colors.primary,
      selectionColor: colors.primary.withValues(alpha: 0.28),
      selectionHandleColor: colors.primary,
    ),
    scrollbarTheme: ScrollbarThemeData(
      thumbColor: WidgetStatePropertyAll(onSurface.withValues(alpha: 0.28)),
      thickness: const WidgetStatePropertyAll(4),
      radius: const Radius.circular(4),
      crossAxisMargin: 2,
      mainAxisMargin: 2,
    ),
    iconTheme: IconThemeData(color: onSurface, size: 22),
    primaryIconTheme: IconThemeData(color: colors.onPrimary, size: 22),
    drawerTheme: DrawerThemeData(
      backgroundColor: colors.background,
      surfaceTintColor: Colors.transparent,
      elevation: 0,
      shape: RoundedRectangleBorder(
        borderRadius: const BorderRadius.horizontal(right: Radius.circular(28)),
      ),
    ),
    floatingActionButtonTheme: FloatingActionButtonThemeData(
      backgroundColor: colors.primary,
      foregroundColor: colors.onPrimary,
      elevation: 0,
      focusElevation: 0,
      hoverElevation: 0,
      highlightElevation: 0,
      disabledElevation: 0,
      shape: RoundedRectangleBorder(borderRadius: radius16),
    ),
    snackBarTheme: SnackBarThemeData(
      backgroundColor: scheme.inverseSurface,
      contentTextStyle: textTheme.bodyMedium?.copyWith(
        color: scheme.onInverseSurface,
      ),
      actionTextColor: scheme.inversePrimary,
      elevation: 0,
      behavior: SnackBarBehavior.floating,
      shape: RoundedRectangleBorder(borderRadius: radius16),
    ),
    navigationBarTheme: NavigationBarThemeData(
      backgroundColor: colors.surfaceContainerHigh,
      surfaceTintColor: Colors.transparent,
      elevation: 0,
      height: 68,
      indicatorColor: colors.primary.withValues(alpha: 0.16),
      indicatorShape: RoundedRectangleBorder(borderRadius: radius16),
      labelTextStyle: WidgetStatePropertyAll(
        textTheme.labelSmall?.copyWith(color: onSurface),
      ),
      iconTheme: WidgetStatePropertyAll(
        IconThemeData(color: onSurface, size: 22),
      ),
    ),
  );
}

class _OperitMiuixPageTransitionsBuilder extends PageTransitionsBuilder {
  const _OperitMiuixPageTransitionsBuilder();

  @override
  Duration get transitionDuration =>
      OperitUiMotionSpec.miuix.routeTransitionDuration;

  @override
  Duration get reverseTransitionDuration =>
      OperitUiMotionSpec.miuix.routeReverseTransitionDuration;

  @override
  Widget buildTransitions<T>(
    PageRoute<T> route,
    BuildContext context,
    Animation<double> animation,
    Animation<double> secondaryAnimation,
    Widget child,
  ) {
    return buildOperitMiuixPageTransition(animation, child);
  }
}

/// Builds the shared Miuix page-route transition: decelerating slide, scale
/// and fade driven only by the Miuix motion spec.
Widget buildOperitMiuixPageTransition(
  Animation<double> animation,
  Widget child,
) {
  final spec = OperitUiMotionSpec.miuix;
  return AnimatedBuilder(
    animation: animation,
    child: child,
    builder: (context, child) {
      final isReversing = animation.status == AnimationStatus.reverse;
      final curve = isReversing ? spec.routeExitCurve : spec.routeEnterCurve;
      final t = curve.transform(animation.value.clamp(0.0, 1.0));
      return Opacity(
        opacity: t.clamp(0.0, 1.0),
        child: FractionalTranslation(
          translation: Offset(
            (Directionality.of(context) == TextDirection.rtl ? -1 : 1) *
                spec.routeSlideFraction *
                (1.0 - t),
            0,
          ),
          child: Transform.scale(
            scale: spec.routeScaleFrom + (1.0 - spec.routeScaleFrom) * t,
            child: child,
          ),
        ),
      );
    },
  );
}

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
