import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../model/theme_preference_snapshot.dart';
import '../model/theme_surface_style.dart';
import '../fonts/operit_font_weight.dart';

/// Shared Material 3 Expressive defaults for the app and standalone windows.
/// StadiumBorder interpolates to the pressed shape at any text scale.
ThemeData applyOperitMaterial3(ThemeData theme) {
  final colors = theme.colorScheme;
  final action = ButtonStyle(
    animationDuration: const Duration(milliseconds: 150),
    shape: WidgetStateProperty.resolveWith<OutlinedBorder>((states) {
      if (!states.contains(WidgetState.pressed)) return const StadiumBorder();
      return const RoundedRectangleBorder(
        borderRadius: BorderRadius.all(Radius.circular(8)),
      );
    }),
  );
  return theme.copyWith(
    filledButtonTheme: FilledButtonThemeData(style: action),
    elevatedButtonTheme: ElevatedButtonThemeData(style: action),
    outlinedButtonTheme: OutlinedButtonThemeData(style: action),
    textButtonTheme: TextButtonThemeData(style: action),
    iconButtonTheme: IconButtonThemeData(style: action),
    // ignore: deprecated_member_use
    sliderTheme: const SliderThemeData(year2023: false),
    // ignore: deprecated_member_use
    progressIndicatorTheme: const ProgressIndicatorThemeData(year2023: false),
    cardTheme: CardThemeData(
      color: colors.surfaceContainerLow,
      surfaceTintColor: Colors.transparent,
      shape: const RoundedRectangleBorder(
        borderRadius: BorderRadius.all(Radius.circular(16)),
      ),
    ),
    bottomSheetTheme: BottomSheetThemeData(
      backgroundColor: colors.surfaceContainerLow,
      surfaceTintColor: Colors.transparent,
      dragHandleColor: colors.onSurfaceVariant,
      shape: const RoundedRectangleBorder(
        borderRadius: BorderRadius.vertical(top: Radius.circular(28)),
      ),
    ),
    navigationBarTheme: NavigationBarThemeData(
      backgroundColor: colors.surfaceContainer,
      indicatorColor: colors.secondaryContainer,
      indicatorShape: const StadiumBorder(),
    ),
  );
}

/// Builds Material theme data for the effective user theme state.
ThemeData buildOperitThemeData(
  ColorScheme colorScheme,
  ThemePreferenceSnapshot themePreferenceSnapshot, {
  required String? fontFamily,
  required List<String> fontFamilyFallback,
}) {
  final typography = Typography.material2021(colorScheme: colorScheme);
  final backgroundVisible =
      themePreferenceSnapshot.useBackgroundImage &&
      themePreferenceSnapshot.backgroundImageUri != null &&
      themePreferenceSnapshot.backgroundImageUri!.isNotEmpty;
  final appBarBackgroundColor =
      backgroundVisible ||
          themePreferenceSnapshot.surfaceStyleFor(ThemeSurfaceRegion.topBar) !=
              ThemeSurfaceStyle.normal
      ? Colors.transparent
      : colorScheme.surface;
  final baseTextTheme = typography.englishLike.merge(
    colorScheme.brightness == Brightness.dark
        ? typography.white
        : typography.black,
  );
  final textTheme = OperitFontWeight.applyTo(baseTextTheme).apply(
    fontFamily: fontFamily,
    fontFamilyFallback: fontFamilyFallback,
    fontSizeFactor: themePreferenceSnapshot.fontScale,
  );
  final theme = ThemeData(
    colorScheme: colorScheme,
    scaffoldBackgroundColor: Colors.transparent,
    // The scene background lives above the Navigator. A solid transition fill
    // would cover it until the editor route finishes entering or leaving.
    pageTransitionsTheme: PageTransitionsTheme(
      builders: {
        ...const PageTransitionsTheme().builders,
        TargetPlatform.android:
            const _ThemePredictiveBackPageTransitionsBuilder(),
        TargetPlatform.windows: const ZoomPageTransitionsBuilder(
          backgroundColor: Colors.transparent,
        ),
        TargetPlatform.linux: const ZoomPageTransitionsBuilder(
          backgroundColor: Colors.transparent,
        ),
        TargetPlatform.fuchsia: const ZoomPageTransitionsBuilder(
          backgroundColor: Colors.transparent,
        ),
      },
    ),
    canvasColor: colorScheme.surface,
    textTheme: textTheme,
    inputDecorationTheme: _inputDecorationTheme(colorScheme, textTheme),
    dropdownMenuTheme: _dropdownMenuTheme(colorScheme, textTheme),
    menuTheme: _menuTheme(colorScheme, textTheme),
    menuButtonTheme: _menuButtonTheme(colorScheme, textTheme),
    popupMenuTheme: _popupMenuTheme(colorScheme, textTheme),
    buttonTheme: _buttonTheme(colorScheme),
    dialogTheme: _dialogTheme(colorScheme, textTheme),
    appBarTheme: AppBarTheme(
      backgroundColor: appBarBackgroundColor,
      foregroundColor: colorScheme.onSurface,
      surfaceTintColor: Colors.transparent,
      systemOverlayStyle: operitSystemUiOverlayStyle(colorScheme),
      elevation: 0,
      scrolledUnderElevation: 0,
      centerTitle: false,
      toolbarHeight: 64,
      titleTextStyle: textTheme.titleLarge?.copyWith(
        color: colorScheme.onSurface,
        fontFamily: fontFamily,
        fontFamilyFallback: fontFamilyFallback,
        fontWeight: OperitFontWeight.bold,
      ),
    ),
    fontFamily: fontFamily,
    fontFamilyFallback: fontFamilyFallback,
    useMaterial3: true,
  );
  return applyOperitMaterial3(
    theme.copyWith(
      primaryTextTheme: OperitFontWeight.applyTo(theme.primaryTextTheme),
    ),
  );
}

/// Preserves Android's predictive back gesture and keeps ordinary navigation
/// transparent to the background shared by all routes.
class _ThemePredictiveBackPageTransitionsBuilder
    extends PredictiveBackPageTransitionsBuilder {
  const _ThemePredictiveBackPageTransitionsBuilder();

  @override
  Widget buildTransitions<T>(
    PageRoute<T> route,
    BuildContext context,
    Animation<double> animation,
    Animation<double> secondaryAnimation,
    Widget child,
  ) {
    final theme = Theme.of(context);
    // Keep the framework's gesture observer mounted. Only its transition sees
    // a transparent surface; the page retains the original Material colors.
    return Theme(
      data: theme.copyWith(
        colorScheme: theme.colorScheme.copyWith(surface: Colors.transparent),
      ),
      child: Builder(
        builder: (context) => super.buildTransitions(
          route,
          context,
          animation,
          secondaryAnimation,
          Theme(data: theme, child: child),
        ),
      ),
    );
  }
}

/// Builds the shared theme for Material 3 DropdownMenu widgets.
DropdownMenuThemeData _dropdownMenuTheme(
  ColorScheme colorScheme,
  TextTheme textTheme,
) {
  final menuShape = RoundedRectangleBorder(
    borderRadius: BorderRadius.circular(16),
  );
  return DropdownMenuThemeData(
    textStyle: textTheme.bodyMedium?.copyWith(color: colorScheme.onSurface),
    menuStyle: MenuStyle(
      backgroundColor: WidgetStatePropertyAll(colorScheme.surfaceContainerHigh),
      shadowColor: WidgetStatePropertyAll(
        colorScheme.shadow.withValues(alpha: 0.18),
      ),
      surfaceTintColor: const WidgetStatePropertyAll(Colors.transparent),
      elevation: const WidgetStatePropertyAll(3),
      padding: const WidgetStatePropertyAll(EdgeInsets.symmetric(vertical: 4)),
      shape: WidgetStatePropertyAll(menuShape),
    ),
  );
}

/// Builds the shared menu theme used by MenuAnchor and MenuItemButton.
MenuThemeData _menuTheme(ColorScheme colorScheme, TextTheme textTheme) {
  final menuShape = RoundedRectangleBorder(
    borderRadius: BorderRadius.circular(16),
  );
  return MenuThemeData(
    style: MenuStyle(
      backgroundColor: WidgetStatePropertyAll(colorScheme.surfaceContainerHigh),
      shadowColor: WidgetStatePropertyAll(
        colorScheme.shadow.withValues(alpha: 0.18),
      ),
      surfaceTintColor: const WidgetStatePropertyAll(Colors.transparent),
      elevation: const WidgetStatePropertyAll(3),
      padding: const WidgetStatePropertyAll(EdgeInsets.symmetric(vertical: 4)),
      shape: WidgetStatePropertyAll(menuShape),
    ),
  );
}

/// Builds the shared item style used inside MenuAnchor menus.
MenuButtonThemeData _menuButtonTheme(
  ColorScheme colorScheme,
  TextTheme textTheme,
) {
  return MenuButtonThemeData(
    style: ButtonStyle(
      foregroundColor: WidgetStatePropertyAll(colorScheme.onSurface),
      textStyle: WidgetStatePropertyAll(textTheme.bodyMedium),
      padding: const WidgetStatePropertyAll(
        EdgeInsets.symmetric(horizontal: 12, vertical: 8),
      ),
      minimumSize: const WidgetStatePropertyAll(Size(0, 48)),
      shape: WidgetStatePropertyAll(
        RoundedRectangleBorder(borderRadius: BorderRadius.circular(12)),
      ),
    ),
  );
}

/// Builds the shared popup menu theme used by PopupMenuButton.
PopupMenuThemeData _popupMenuTheme(
  ColorScheme colorScheme,
  TextTheme textTheme,
) {
  return PopupMenuThemeData(
    color: colorScheme.surfaceContainerHigh,
    shape: RoundedRectangleBorder(borderRadius: BorderRadius.circular(16)),
    menuPadding: const EdgeInsets.symmetric(vertical: 4),
    elevation: 3,
    shadowColor: colorScheme.shadow.withValues(alpha: 0.18),
    surfaceTintColor: Colors.transparent,
    textStyle: textTheme.bodyMedium?.copyWith(color: colorScheme.onSurface),
  );
}

/// Builds the legacy button theme values still used by DropdownButton.
ButtonThemeData _buttonTheme(ColorScheme colorScheme) {
  return ButtonThemeData(alignedDropdown: true, colorScheme: colorScheme);
}

DialogThemeData _dialogTheme(ColorScheme colorScheme, TextTheme textTheme) {
  return DialogThemeData(
    backgroundColor: colorScheme.surfaceContainerHigh,
    surfaceTintColor: Colors.transparent,
    elevation: 6,
    shadowColor: colorScheme.shadow.withValues(alpha: 0.18),
    shape: RoundedRectangleBorder(borderRadius: BorderRadius.circular(28)),
    constraints: const BoxConstraints(minWidth: 280, maxWidth: 560),
    clipBehavior: Clip.antiAlias,
    insetPadding: const EdgeInsets.symmetric(horizontal: 24, vertical: 24),
    actionsPadding: const EdgeInsets.fromLTRB(24, 0, 24, 24),
    titleTextStyle: textTheme.titleLarge?.copyWith(
      color: colorScheme.onSurface,
      fontWeight: OperitFontWeight.bold,
    ),
    contentTextStyle: textTheme.bodyMedium?.copyWith(
      color: colorScheme.onSurfaceVariant,
      height: 1.5,
    ),
    iconColor: colorScheme.primary,
    barrierColor: colorScheme.scrim.withValues(alpha: 0.32),
  );
}

InputDecorationTheme _inputDecorationTheme(
  ColorScheme colorScheme,
  TextTheme textTheme,
) {
  final radius = BorderRadius.circular(12);
  final baseBorder = OutlineInputBorder(
    borderRadius: radius,
    borderSide: BorderSide(
      color: colorScheme.outline,
      width: 1,
    ),
  );
  final disabledBorder = OutlineInputBorder(
    borderRadius: radius,
    borderSide: BorderSide(
      color: colorScheme.outlineVariant.withValues(alpha: 0.36),
      width: 1,
    ),
  );
  final focusedBorder = OutlineInputBorder(
    borderRadius: radius,
    borderSide: BorderSide(color: colorScheme.primary, width: 2),
  );
  final errorBorder = OutlineInputBorder(
    borderRadius: radius,
    borderSide: BorderSide(color: colorScheme.error, width: 1.2),
  );

  return InputDecorationTheme(
    filled: true,
    fillColor: colorScheme.surfaceContainerHighest.withValues(alpha: 0.34),
    isDense: true,
    contentPadding: const EdgeInsets.symmetric(horizontal: 12, vertical: 14),
    border: baseBorder,
    enabledBorder: baseBorder,
    disabledBorder: disabledBorder,
    focusedBorder: focusedBorder,
    errorBorder: errorBorder,
    focusedErrorBorder: errorBorder.copyWith(
      borderSide: BorderSide(color: colorScheme.error, width: 2),
    ),
    labelStyle: textTheme.labelMedium?.copyWith(
      color: colorScheme.onSurfaceVariant,
      fontWeight: OperitFontWeight.regular,
    ),
    floatingLabelStyle: textTheme.labelMedium?.copyWith(
      color: colorScheme.primary,
      fontWeight: OperitFontWeight.medium,
    ),
    hintStyle: textTheme.bodyMedium?.copyWith(
      color: colorScheme.onSurfaceVariant.withValues(alpha: 0.76),
    ),
    helperStyle: textTheme.bodySmall?.copyWith(
      color: colorScheme.onSurfaceVariant,
    ),
    errorStyle: textTheme.bodySmall?.copyWith(color: colorScheme.error),
    prefixIconColor: colorScheme.onSurfaceVariant,
    suffixIconColor: colorScheme.onSurfaceVariant,
  );
}

/// Keeps system bars transparent so application inset surfaces remain visible.
SystemUiOverlayStyle operitSystemUiOverlayStyle(ColorScheme colorScheme) {
  final iconBrightness = colorScheme.brightness == Brightness.dark
      ? Brightness.light
      : Brightness.dark;
  return SystemUiOverlayStyle(
    statusBarColor: Colors.transparent,
    statusBarIconBrightness: iconBrightness,
    statusBarBrightness: colorScheme.brightness,
    systemStatusBarContrastEnforced: false,
    systemNavigationBarColor: Colors.transparent,
    systemNavigationBarDividerColor: Colors.transparent,
    systemNavigationBarIconBrightness: iconBrightness,
    systemNavigationBarContrastEnforced: false,
  );
}
