import 'package:flutter/cupertino.dart';
import 'package:flutter/material.dart';
import 'package:flutter_miuix/miuix.dart';

import '../model/theme_preference_snapshot.dart';
import 'miuix_theme_bridge.dart';
import 'theme_data.dart';

/// Orders independent application roots before their own localized traversal groups.
class ThemeRenderStack extends StatelessWidget {
  /// Creates the retained application and startup-status rendering boundary.
  const ThemeRenderStack({super.key, required this.children});

  final List<Widget> children;

  /// Keeps sibling MaterialApp groups out of reading-order sorting above their localizations.
  @override
  Widget build(BuildContext context) {
    return FocusTraversalGroup(
      policy: WidgetOrderTraversalPolicy(),
      child: Stack(
        alignment: Alignment.topLeft,
        fit: StackFit.expand,
        children: children,
      ),
    );
  }
}

/// Same engine-aware rendering entry for the application and the standalone
/// preview. The caller owns lifecycle, localization, environment, and the
/// prepared fonts.
///
/// Material keeps the upstream [MaterialApp] path untouched. Miuix owns a
/// separate [WidgetsApp] root with its own [MiuixTheme], compatibility
/// [ThemeData], route transitions and motion tokens, so neither engine wraps
/// or leaks into the other.
class ThemeRenderRoot extends StatelessWidget {
  const ThemeRenderRoot({
    super.key,
    required this.themePreferenceSnapshot,
    required this.lightColorScheme,
    required this.darkColorScheme,
    required this.fontFamily,
    required this.fontFamilyFallback,
    required this.themeMode,
    required this.builder,
    required this.home,
    this.title = 'Operit2',
    this.themeAnimationDuration = kThemeAnimationDuration,
    this.localizationsDelegates,
    this.locale,
    this.supportedLocales = const <Locale>[Locale('en', 'US')],
  });

  final ThemePreferenceSnapshot themePreferenceSnapshot;
  final ColorScheme lightColorScheme;
  final ColorScheme darkColorScheme;
  final String? fontFamily;
  final List<String> fontFamilyFallback;
  final ThemeMode themeMode;
  final TransitionBuilder builder;
  final Widget home;
  final String title;
  final Duration themeAnimationDuration;
  final Iterable<LocalizationsDelegate<dynamic>>? localizationsDelegates;
  final Iterable<Locale> supportedLocales;
  final Locale? locale;

  /// Dispatches to the independent root owned by the selected UI engine.
  @override
  Widget build(BuildContext context) {
    if (themePreferenceSnapshot.usesMiuixEngine) {
      return _MiuixThemeRenderRoot(
        themePreferenceSnapshot: themePreferenceSnapshot,
        lightColorScheme: lightColorScheme,
        darkColorScheme: darkColorScheme,
        fontFamily: fontFamily,
        fontFamilyFallback: fontFamilyFallback,
        themeMode: themeMode,
        builder: builder,
        home: home,
        title: title,
        themeAnimationDuration: themeAnimationDuration,
        localizationsDelegates: localizationsDelegates,
        locale: locale,
        supportedLocales: supportedLocales,
      );
    }
    return MaterialApp(
      title: title,
      debugShowCheckedModeBanner: false,
      theme: buildOperitThemeData(
        lightColorScheme,
        themePreferenceSnapshot,
        fontFamily: fontFamily,
        fontFamilyFallback: fontFamilyFallback,
      ),
      darkTheme: buildOperitThemeData(
        darkColorScheme,
        themePreferenceSnapshot,
        fontFamily: fontFamily,
        fontFamilyFallback: fontFamilyFallback,
      ),
      themeMode: themeMode,
      themeAnimationDuration: themeAnimationDuration,
      localizationsDelegates: localizationsDelegates,
      locale: locale,
      supportedLocales: supportedLocales,
      builder: (context, child) {
        final content = DefaultTextStyle(
          style: Theme.of(context).textTheme.bodyMedium!,
          child: Builder(builder: (context) => builder(context, child)),
        );
        return ThemeUiEngineScope(
          engine: OperitUiEngine.material,
          child: content,
        );
      },
      home: home,
    );
  }
}

/// Independent Miuix root. It intentionally does not build a [MaterialApp];
/// legacy Material widgets still receive a ripple-free compatibility theme.
class _MiuixThemeRenderRoot extends StatelessWidget {
  const _MiuixThemeRenderRoot({
    required this.themePreferenceSnapshot,
    required this.lightColorScheme,
    required this.darkColorScheme,
    required this.fontFamily,
    required this.fontFamilyFallback,
    required this.themeMode,
    required this.builder,
    required this.home,
    required this.title,
    required this.themeAnimationDuration,
    required this.localizationsDelegates,
    required this.locale,
    required this.supportedLocales,
  });

  final ThemePreferenceSnapshot themePreferenceSnapshot;
  final ColorScheme lightColorScheme;
  final ColorScheme darkColorScheme;
  final String? fontFamily;
  final List<String> fontFamilyFallback;
  final ThemeMode themeMode;
  final TransitionBuilder builder;
  final Widget home;
  final String title;
  final Duration themeAnimationDuration;
  final Iterable<LocalizationsDelegate<dynamic>>? localizationsDelegates;
  final Locale? locale;
  final Iterable<Locale> supportedLocales;

  Iterable<LocalizationsDelegate<dynamic>> get _localizationsDelegates {
    return <LocalizationsDelegate<dynamic>>[
      ...?localizationsDelegates,
      DefaultMaterialLocalizations.delegate,
      DefaultCupertinoLocalizations.delegate,
    ];
  }

  ColorScheme _resolveScheme(BuildContext context) {
    final platformBrightness = MediaQuery.platformBrightnessOf(context);
    final isDark =
        themeMode == ThemeMode.dark ||
        (themeMode == ThemeMode.system &&
            platformBrightness == Brightness.dark);
    return isDark ? darkColorScheme : lightColorScheme;
  }

  Widget _buildMiuixSubtree(BuildContext context, Widget? child) {
    final scheme = _resolveScheme(context);
    final miuixData = buildOperitMiuixThemeData(
      scheme,
      themePreferenceSnapshot,
      fontFamily: fontFamily,
      fontFamilyFallback: fontFamilyFallback,
      boldText: MediaQuery.maybeBoldTextOf(context) ?? false,
    );
    final compatibilityTheme = buildOperitMiuixCompatibilityThemeData(
      scheme,
      themePreferenceSnapshot,
      fontFamily: fontFamily,
      fontFamilyFallback: fontFamilyFallback,
      resolvedTheme: miuixData,
    );
    final effectiveSelectionColor =
        compatibilityTheme.textSelectionTheme.selectionColor ??
        scheme.primary.withValues(alpha: 0.40);
    final effectiveCursorColor =
        compatibilityTheme.textSelectionTheme.cursorColor ?? scheme.primary;
    final content = DefaultTextStyle(
      style: compatibilityTheme.textTheme.bodyMedium!,
      child: Builder(builder: (context) => builder(context, child)),
    );
    return ThemeUiEngineScope(
      engine: OperitUiEngine.miuix,
      child: MiuixTheme(
        data: miuixData,
        child: AnimatedTheme(
          data: compatibilityTheme,
          duration: themeAnimationDuration,
          child: Material(
            type: MaterialType.transparency,
            child: ScaffoldMessenger(
              child: DefaultSelectionStyle(
                selectionColor: effectiveSelectionColor,
                cursorColor: effectiveCursorColor,
                child: ScrollConfiguration(
                  behavior: const _MiuixScrollBehavior(),
                  child: content,
                ),
              ),
            ),
          ),
        ),
      ),
    );
  }

  @override
  Widget build(BuildContext context) {
    return WidgetsApp(
      title: title,
      debugShowCheckedModeBanner: false,
      color: lightColorScheme.primary,
      localizationsDelegates: _localizationsDelegates,
      locale: locale,
      supportedLocales: supportedLocales,
      pageRouteBuilder: <T>(RouteSettings settings, WidgetBuilder builder) {
        final spec = OperitUiMotionSpec.miuix;
        return PageRouteBuilder<T>(
          settings: settings,
          transitionDuration: spec.routeTransitionDuration,
          reverseTransitionDuration: spec.routeReverseTransitionDuration,
          pageBuilder: (context, animation, secondaryAnimation) =>
              builder(context),
          transitionsBuilder: (context, animation, secondaryAnimation, child) =>
              buildOperitMiuixPageTransition(animation, child),
        );
      },
      home: home,
      builder: _buildMiuixSubtree,
    );
  }
}

class _MiuixScrollBehavior extends ScrollBehavior {
  const _MiuixScrollBehavior();

  @override
  ScrollPhysics getScrollPhysics(BuildContext context) => switch (getPlatform(
    context,
  )) {
    TargetPlatform.windows ||
    TargetPlatform.linux ||
    TargetPlatform.macOS => super.getScrollPhysics(context),
    _ => const BouncingScrollPhysics(parent: AlwaysScrollableScrollPhysics()),
  };

  @override
  Widget buildOverscrollIndicator(
    BuildContext context,
    Widget child,
    ScrollableDetails details,
  ) => child;
}
