import 'package:flutter/material.dart';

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

/// Same Material rendering entry for the application and the standalone preview.
/// The caller owns lifecycle, localization, environment, and the prepared fonts.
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

  /// Sets ambient text typography as well as Material component typography.
  @override
  Widget build(BuildContext context) {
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
          child: builder(context, child),
        );
        return ThemeUiEngineScope(
          uiEngine: themePreferenceSnapshot.uiEngine,
          child: themePreferenceSnapshot.usesMiuixEngine
              ? OperitMiuixTheme(child: content)
              : content,
        );
      },
      home: home,
    );
  }
}
