// ignore_for_file: file_names

import 'package:flutter/material.dart';

import 'package:operit_ui/operit_ui.dart' show ThemePreferenceSnapshot;

/// Serializes the Material palette, the transparent hosted-page background,
/// and the plugin-owned UI style contract.
/// Hosted pages reveal the shared application background through this role.
Map<String, Object?> pluginThemeSnapshot(
  ColorScheme scheme, {
  ThemePreferenceSnapshot? preference,
}) {
  final colors = <String, Color>{
    'background': Colors.transparent,
    'primary': scheme.primary,
    'onPrimary': scheme.onPrimary,
    'primaryContainer': scheme.primaryContainer,
    'onPrimaryContainer': scheme.onPrimaryContainer,
    'secondary': scheme.secondary,
    'onSecondary': scheme.onSecondary,
    'secondaryContainer': scheme.secondaryContainer,
    'onSecondaryContainer': scheme.onSecondaryContainer,
    'tertiary': scheme.tertiary,
    'onTertiary': scheme.onTertiary,
    'tertiaryContainer': scheme.tertiaryContainer,
    'onTertiaryContainer': scheme.onTertiaryContainer,
    'surface': scheme.surface,
    'onSurface': scheme.onSurface,
    'surfaceDim': scheme.surfaceDim,
    'surfaceBright': scheme.surfaceBright,
    'surfaceContainerLowest': scheme.surfaceContainerLowest,
    'surfaceContainerLow': scheme.surfaceContainerLow,
    'surfaceContainer': scheme.surfaceContainer,
    'surfaceContainerHigh': scheme.surfaceContainerHigh,
    'surfaceContainerHighest': scheme.surfaceContainerHighest,
    'onSurfaceVariant': scheme.onSurfaceVariant,
    'outline': scheme.outline,
    'outlineVariant': scheme.outlineVariant,
    'error': scheme.error,
    'onError': scheme.onError,
    'errorContainer': scheme.errorContainer,
    'onErrorContainer': scheme.onErrorContainer,
    'inverseSurface': scheme.inverseSurface,
    'onInverseSurface': scheme.onInverseSurface,
    'inversePrimary': scheme.inversePrimary,
    'surfaceTint': scheme.surfaceTint,
    'shadow': scheme.shadow,
    'scrim': scheme.scrim,
    'primaryFixed': scheme.primaryFixed,
    'primaryFixedDim': scheme.primaryFixedDim,
    'onPrimaryFixed': scheme.onPrimaryFixed,
    'onPrimaryFixedVariant': scheme.onPrimaryFixedVariant,
    'secondaryFixed': scheme.secondaryFixed,
    'secondaryFixedDim': scheme.secondaryFixedDim,
    'onSecondaryFixed': scheme.onSecondaryFixed,
    'onSecondaryFixedVariant': scheme.onSecondaryFixedVariant,
    'tertiaryFixed': scheme.tertiaryFixed,
    'tertiaryFixedDim': scheme.tertiaryFixedDim,
    'onTertiaryFixed': scheme.onTertiaryFixed,
    'onTertiaryFixedVariant': scheme.onTertiaryFixedVariant,
  };
  return {
    'brightness': scheme.brightness.name,
    'colors': colors.map((name, color) => MapEntry(name, _cssColor(color))),
    'style': <String, Object?>{
      'cornerRadius': preference?.pluginUiCornerRadius ?? 8,
      'outlineWidth': preference?.pluginUiOutlineWidth ?? 0,
      'outlineColor': preference?.pluginUiOutlineColor == null
          ? null
          : _cssColor(Color(preference!.pluginUiOutlineColor!)),
      'hardShadow': preference?.pluginUiHardShadow ?? false,
      'hardShadowOffset': preference?.pluginUiHardShadowOffset ?? 4,
      'displayFont': preference?.pluginUiDisplayFont,
      'bodyFont': preference?.pluginUiBodyFont,
      'monoFont': preference?.pluginUiMonoFont,
      'screentone': preference?.pluginUiScreentone ?? false,
      'screentoneOpacity': preference?.pluginUiScreentoneOpacity ?? 0.16,
      'speedLines': preference?.pluginUiSpeedLines ?? false,
      'surfaceStyle': preference?.pluginUiSurfaceStyle ?? 'auto',
      'buttonHeight': preference?.pluginUiButtonHeight ?? 44,
      'spacingScale': preference?.pluginUiSpacingScale ?? 1,
    },
  };
}

/// Converts a Flutter ARGB color to CSS RRGGBBAA without losing alpha.
String _cssColor(Color color) {
  final argb = color.toARGB32();
  final rgba = ((argb & 0x00ffffff) << 8) | ((argb >> 24) & 0xff);
  return '#${rgba.toRadixString(16).padLeft(8, '0')}';
}
