import 'package:flutter/material.dart';

/// The only three font weights used by Operit's application UI.
abstract final class OperitFontWeight {
  static const regular = FontWeight.w400;
  static const medium = FontWeight.w500;
  static const bold = FontWeight.w700;

  /// Applies the shared weight scale to every inherited Material text role.
  static TextTheme applyTo(TextTheme source) => source.copyWith(
    displayLarge: source.displayLarge?.copyWith(fontWeight: regular),
    displayMedium: source.displayMedium?.copyWith(fontWeight: regular),
    displaySmall: source.displaySmall?.copyWith(fontWeight: regular),
    headlineLarge: source.headlineLarge?.copyWith(fontWeight: regular),
    headlineMedium: source.headlineMedium?.copyWith(fontWeight: regular),
    headlineSmall: source.headlineSmall?.copyWith(fontWeight: regular),
    titleLarge: source.titleLarge?.copyWith(fontWeight: regular),
    titleMedium: source.titleMedium?.copyWith(fontWeight: medium),
    titleSmall: source.titleSmall?.copyWith(fontWeight: medium),
    bodyLarge: source.bodyLarge?.copyWith(fontWeight: regular),
    bodyMedium: source.bodyMedium?.copyWith(fontWeight: regular),
    bodySmall: source.bodySmall?.copyWith(fontWeight: regular),
    labelLarge: source.labelLarge?.copyWith(fontWeight: medium),
    labelMedium: source.labelMedium?.copyWith(fontWeight: medium),
    labelSmall: source.labelSmall?.copyWith(fontWeight: medium),
  );
}
