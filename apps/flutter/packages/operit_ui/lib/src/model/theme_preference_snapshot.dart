import 'package:flutter/material.dart';

import '../render/theme_layout_metrics.dart';
import 'theme_surface_style.dart';

class ThemePreferenceSnapshot {
  /// Creates the complete effective theme state for one UI surface.
  const ThemePreferenceSnapshot({
    required this.themeMode,
    this.themePaletteJson,
    required this.useCustomColors,
    required this.customPrimaryColor,
    required this.customSecondaryColor,
    required this.useBackgroundImage,
    required this.backgroundImageUri,
    required this.backgroundMediaType,
    required this.backgroundImageOpacity,
    required this.videoBackgroundMuted,
    required this.videoBackgroundLoop,
    required this.useBackgroundBlur,
    required this.backgroundBlurRadius,
    required this.transparentSurfaceEnabled,
    this.surfaceStyles = const <ThemeSurfaceRegion, ThemeSurfaceStyle>{},
    this.sidebarBackgroundColor,
    this.useSidebarBackgroundImage = false,
    this.sidebarBackgroundImageUri,
    this.sidebarBackgroundImageOpacity = 1,
    required this.chatInputFloating,
    required this.inputStyle,
    this.inputBackgroundColor,
    this.inputRoundedCornersEnabled = true,
    this.inputUseImage = false,
    this.inputImageUri,
    this.inputImageRenderMode = 'tiled_nine_slice',
    this.inputImageCropLeft = 0,
    this.inputImageCropTop = 0,
    this.inputImageCropRight = 0,
    this.inputImageCropBottom = 0,
    this.inputImageRepeatStart = 0.35,
    this.inputImageRepeatEnd = 0.65,
    this.inputImageRepeatYStart = 0.35,
    this.inputImageRepeatYEnd = 0.65,
    this.inputImageScale = 1,
    this.inputSettingsAsset,
    this.inputSettingsAssetSize = 18,
    this.inputAttachmentAsset,
    this.inputAttachmentAssetSize = 18,
    this.inputMicAsset,
    this.inputMicAssetSize = 26,
    this.inputSendAsset,
    this.inputSendAssetSize = 26,
    this.inputStopAsset,
    this.inputStopAssetSize = 26,
    required this.userChatStyle,
    required this.aiChatStyle,
    required this.bubbleShowAvatar,
    required this.bubbleWideLayoutEnabled,
    required this.cursorUserBubbleColor,
    required this.bubbleUserBubbleColor,
    required this.bubbleAiBubbleColor,
    required this.bubbleUserTextColor,
    required this.bubbleAiTextColor,
    required this.bubbleUserUseImage,
    required this.bubbleAiUseImage,
    required this.bubbleUserImageUri,
    required this.bubbleAiImageUri,
    required this.bubbleUserImageRenderMode,
    required this.bubbleAiImageRenderMode,
    required this.bubbleUserImageCropLeft,
    required this.bubbleUserImageCropTop,
    required this.bubbleUserImageCropRight,
    required this.bubbleUserImageCropBottom,
    required this.bubbleUserImageRepeatStart,
    required this.bubbleUserImageRepeatEnd,
    required this.bubbleUserImageRepeatYStart,
    required this.bubbleUserImageRepeatYEnd,
    required this.bubbleUserImageScale,
    required this.bubbleAiImageCropLeft,
    required this.bubbleAiImageCropTop,
    required this.bubbleAiImageCropRight,
    required this.bubbleAiImageCropBottom,
    required this.bubbleAiImageRepeatStart,
    required this.bubbleAiImageRepeatEnd,
    required this.bubbleAiImageRepeatYStart,
    required this.bubbleAiImageRepeatYEnd,
    required this.bubbleAiImageScale,
    required this.bubbleUserRoundedCornersEnabled,
    required this.bubbleAiRoundedCornersEnabled,
    required this.bubbleUserContentPaddingLeft,
    required this.bubbleUserContentPaddingRight,
    required this.bubbleAiContentPaddingLeft,
    required this.bubbleAiContentPaddingRight,
    this.chatContentHorizontalPadding = 16,
    this.chatSettingsButtonRightMargin = 8,
    this.aiMarkdownLineHeight = 1.6,
    this.aiMarkdownLetterSpacing = 0.35,
    required this.customUserAvatarUri,
    this.userAvatarSize = themeBubbleAvatarSize,
    this.aiAvatarSize = themeBubbleAvatarSize,
    required this.avatarShape,
    required this.avatarCornerRadius,
    required this.useCustomFont,
    required this.fontType,
    required this.systemFontName,
    required this.customFontPath,
    required this.fontScale,
    this.codeFontType = 'system',
    this.codeFontSystemName,
    this.codeFontPath,
    required this.bubbleUserUseCustomFont,
    required this.bubbleUserFontType,
    required this.bubbleUserSystemFontName,
    required this.bubbleUserCustomFontPath,
    required this.bubbleAiUseCustomFont,
    required this.bubbleAiFontType,
    required this.bubbleAiSystemFontName,
    required this.bubbleAiCustomFontPath,
    required this.showThinkingProcess,
    required this.showModelProvider,
    required this.showModelName,
    required this.showRoleName,
    required this.showUserName,
    required this.showMessageTokenStats,
    required this.showMessageTimingStats,
    required this.showMessageTimestamp,
    required this.showInputProcessingStatus,
    this.pluginUiCornerRadius = 8,
    this.pluginUiOutlineWidth = 0,
    this.pluginUiOutlineColor,
    this.pluginUiHardShadow = false,
    this.pluginUiHardShadowOffset = 4,
    this.pluginUiDisplayFont,
    this.pluginUiBodyFont,
    this.pluginUiMonoFont,
    this.pluginUiScreentone = false,
    this.pluginUiScreentoneOpacity = 0.16,
    this.pluginUiSpeedLines = false,
    this.pluginUiSurfaceStyle = 'auto',
    this.pluginUiButtonHeight = 44,
    this.pluginUiSpacingScale = 1,
  });

  final ThemeMode themeMode;
  final String? themePaletteJson;
  final bool useCustomColors;
  final int? customPrimaryColor;
  final int? customSecondaryColor;
  final bool useBackgroundImage;
  final String? backgroundImageUri;
  final String backgroundMediaType;
  final double backgroundImageOpacity;
  final bool videoBackgroundMuted;
  final bool videoBackgroundLoop;
  final bool useBackgroundBlur;
  final double backgroundBlurRadius;
  final bool transparentSurfaceEnabled;
  final Map<ThemeSurfaceRegion, ThemeSurfaceStyle> surfaceStyles;
  final int? sidebarBackgroundColor;
  final bool useSidebarBackgroundImage;
  final String? sidebarBackgroundImageUri;
  final double sidebarBackgroundImageOpacity;

  /// Applies the global normal/custom choice without discarding saved selections.
  ThemeSurfaceStyle surfaceStyleFor(ThemeSurfaceRegion region) {
    if (!transparentSurfaceEnabled) return ThemeSurfaceStyle.normal;
    return configuredSurfaceStyleFor(region);
  }

  /// Returns the declared default for an unset material preference.
  ThemeSurfaceStyle configuredSurfaceStyleFor(ThemeSurfaceRegion region) =>
      surfaceStyles[region] ?? ThemeSurfaceStyle.normal;

  /// Keeps the background visible only when an active material needs it.
  bool get hasCustomSurfaces =>
      transparentSurfaceEnabled &&
      surfaceStyles.values.any((style) => style != ThemeSurfaceStyle.normal);
  final bool chatInputFloating;
  final String inputStyle;
  final int? inputBackgroundColor;
  final bool inputRoundedCornersEnabled;
  final bool inputUseImage;
  final String? inputImageUri;
  final String inputImageRenderMode;
  final double inputImageCropLeft;
  final double inputImageCropTop;
  final double inputImageCropRight;
  final double inputImageCropBottom;
  final double inputImageRepeatStart;
  final double inputImageRepeatEnd;
  final double inputImageRepeatYStart;
  final double inputImageRepeatYEnd;
  final double inputImageScale;
  final String? inputSettingsAsset;
  final double inputSettingsAssetSize;
  final String? inputAttachmentAsset;
  final double inputAttachmentAssetSize;
  final String? inputMicAsset;
  final double inputMicAssetSize;
  final String? inputSendAsset;
  final double inputSendAssetSize;
  final String? inputStopAsset;
  final double inputStopAssetSize;
  final String userChatStyle;
  final String aiChatStyle;
  final bool bubbleShowAvatar;
  final bool bubbleWideLayoutEnabled;
  final int? cursorUserBubbleColor;
  final int? bubbleUserBubbleColor;
  final int? bubbleAiBubbleColor;
  final int? bubbleUserTextColor;
  final int? bubbleAiTextColor;
  final bool bubbleUserUseImage;
  final bool bubbleAiUseImage;
  final String? bubbleUserImageUri;
  final String? bubbleAiImageUri;
  final String bubbleUserImageRenderMode;
  final String bubbleAiImageRenderMode;
  final double bubbleUserImageCropLeft;
  final double bubbleUserImageCropTop;
  final double bubbleUserImageCropRight;
  final double bubbleUserImageCropBottom;
  final double bubbleUserImageRepeatStart;
  final double bubbleUserImageRepeatEnd;
  final double bubbleUserImageRepeatYStart;
  final double bubbleUserImageRepeatYEnd;
  final double bubbleUserImageScale;
  final double bubbleAiImageCropLeft;
  final double bubbleAiImageCropTop;
  final double bubbleAiImageCropRight;
  final double bubbleAiImageCropBottom;
  final double bubbleAiImageRepeatStart;
  final double bubbleAiImageRepeatEnd;
  final double bubbleAiImageRepeatYStart;
  final double bubbleAiImageRepeatYEnd;
  final double bubbleAiImageScale;
  final bool bubbleUserRoundedCornersEnabled;
  final bool bubbleAiRoundedCornersEnabled;
  final double bubbleUserContentPaddingLeft;
  final double bubbleUserContentPaddingRight;
  final double bubbleAiContentPaddingLeft;
  final double bubbleAiContentPaddingRight;

  /// 聊天正文两侧留白；0 让正文贴边，气泡内留白不受影响。
  final double chatContentHorizontalPadding;
  final double chatSettingsButtonRightMargin;
  final double aiMarkdownLineHeight;
  final double aiMarkdownLetterSpacing;
  final String? customUserAvatarUri;
  final double userAvatarSize;
  final double aiAvatarSize;
  final String avatarShape;
  final double avatarCornerRadius;
  final bool useCustomFont;
  final String fontType;
  final String? systemFontName;
  final String? customFontPath;
  final double fontScale;

  /// Font slot shared by code blocks, inline code, diffs, previews and editors.
  ///
  /// Uses the same type values as [fontType]: `system` selects the bundled
  /// Cascadia Mono face with bundled OperitCodeMono for CJK; `file` and
  /// `device` select a runtime-registered asset referenced by [codeFontPath].
  final String codeFontType;
  final String? codeFontSystemName;
  final String? codeFontPath;
  final bool bubbleUserUseCustomFont;
  final String bubbleUserFontType;
  final String? bubbleUserSystemFontName;
  final String? bubbleUserCustomFontPath;
  final bool bubbleAiUseCustomFont;
  final String bubbleAiFontType;
  final String? bubbleAiSystemFontName;
  final String? bubbleAiCustomFontPath;
  final bool showThinkingProcess;
  final bool showModelProvider;
  final bool showModelName;
  final bool showRoleName;
  final bool showUserName;
  final bool showMessageTokenStats;
  final bool showMessageTimingStats;
  final bool showMessageTimestamp;
  final bool showInputProcessingStatus;

  /// Plugin-owned UI style surface: corner radius in logical pixels.
  final double pluginUiCornerRadius;
  /// Plugin-owned UI style surface: ink outline width in logical pixels.
  final double pluginUiOutlineWidth;
  /// Plugin-owned UI style surface: optional ink outline color (ARGB int).
  final int? pluginUiOutlineColor;
  /// Plugin-owned UI style surface: paints offset hard shadows instead of blur.
  final bool pluginUiHardShadow;
  /// Plugin-owned UI style surface: hard shadow offset in logical pixels.
  final double pluginUiHardShadowOffset;
  /// Plugin-owned UI style surface: optional display font family or asset path.
  final String? pluginUiDisplayFont;
  /// Plugin-owned UI style surface: optional body font family or asset path.
  final String? pluginUiBodyFont;
  /// Plugin-owned UI style surface: optional monospace font family or asset path.
  final String? pluginUiMonoFont;
  /// Plugin-owned UI style surface: halftone screentone overlay.
  final bool pluginUiScreentone;
  /// Plugin-owned UI style surface: halftone opacity.
  final double pluginUiScreentoneOpacity;
  /// Plugin-owned UI style surface: diagonal speed-line overlay.
  final bool pluginUiSpeedLines;
  /// Plugin-owned UI style surface: auto, rounded or inked.
  final String pluginUiSurfaceStyle;
  /// Plugin-owned UI style surface: preferred button height in logical pixels.
  final double pluginUiButtonHeight;
  /// Plugin-owned UI style surface: spacing multiplier.
  final double pluginUiSpacingScale;

  /// Encodes the complete effective theme state for another Flutter engine.
  Map<String, Object?> toJson() {
    return <String, Object?>{
      'themeMode': themeMode.name,
      'themePaletteJson': themePaletteJson,
      'useCustomColors': useCustomColors,
      'customPrimaryColor': customPrimaryColor,
      'customSecondaryColor': customSecondaryColor,
      'useBackgroundImage': useBackgroundImage,
      'backgroundImageUri': backgroundImageUri,
      'backgroundMediaType': backgroundMediaType,
      'backgroundImageOpacity': backgroundImageOpacity,
      'videoBackgroundMuted': videoBackgroundMuted,
      'videoBackgroundLoop': videoBackgroundLoop,
      'useBackgroundBlur': useBackgroundBlur,
      'backgroundBlurRadius': backgroundBlurRadius,
      'transparentSurfaceEnabled': transparentSurfaceEnabled,
      'sidebarBackgroundColor': sidebarBackgroundColor,
      'useSidebarBackgroundImage': useSidebarBackgroundImage,
      'sidebarBackgroundImageUri': sidebarBackgroundImageUri,
      'sidebarBackgroundImageOpacity': sidebarBackgroundImageOpacity,
      for (final region in ThemeSurfaceRegion.values)
        region.jsonKey: configuredSurfaceStyleFor(region).name,
      'chatInputFloating': chatInputFloating,
      'inputStyle': inputStyle,
      'inputBackgroundColor': inputBackgroundColor,
      'inputRoundedCornersEnabled': inputRoundedCornersEnabled,
      'inputUseImage': inputUseImage,
      'inputImageUri': inputImageUri,
      'inputImageRenderMode': inputImageRenderMode,
      'inputImageCropLeft': inputImageCropLeft,
      'inputImageCropTop': inputImageCropTop,
      'inputImageCropRight': inputImageCropRight,
      'inputImageCropBottom': inputImageCropBottom,
      'inputImageRepeatStart': inputImageRepeatStart,
      'inputImageRepeatEnd': inputImageRepeatEnd,
      'inputImageRepeatYStart': inputImageRepeatYStart,
      'inputImageRepeatYEnd': inputImageRepeatYEnd,
      'inputImageScale': inputImageScale,
      'inputSettingsAsset': inputSettingsAsset,
      'inputSettingsAssetSize': inputSettingsAssetSize,
      'inputAttachmentAsset': inputAttachmentAsset,
      'inputAttachmentAssetSize': inputAttachmentAssetSize,
      'inputMicAsset': inputMicAsset,
      'inputMicAssetSize': inputMicAssetSize,
      'inputSendAsset': inputSendAsset,
      'inputSendAssetSize': inputSendAssetSize,
      'inputStopAsset': inputStopAsset,
      'inputStopAssetSize': inputStopAssetSize,
      'userChatStyle': userChatStyle,
      'aiChatStyle': aiChatStyle,
      'bubbleShowAvatar': bubbleShowAvatar,
      'bubbleWideLayoutEnabled': bubbleWideLayoutEnabled,
      'cursorUserBubbleColor': cursorUserBubbleColor,
      'bubbleUserBubbleColor': bubbleUserBubbleColor,
      'bubbleAiBubbleColor': bubbleAiBubbleColor,
      'bubbleUserTextColor': bubbleUserTextColor,
      'bubbleAiTextColor': bubbleAiTextColor,
      'bubbleUserUseImage': bubbleUserUseImage,
      'bubbleAiUseImage': bubbleAiUseImage,
      'bubbleUserImageUri': bubbleUserImageUri,
      'bubbleAiImageUri': bubbleAiImageUri,
      'bubbleUserImageRenderMode': bubbleUserImageRenderMode,
      'bubbleAiImageRenderMode': bubbleAiImageRenderMode,
      'bubbleUserImageCropLeft': bubbleUserImageCropLeft,
      'bubbleUserImageCropTop': bubbleUserImageCropTop,
      'bubbleUserImageCropRight': bubbleUserImageCropRight,
      'bubbleUserImageCropBottom': bubbleUserImageCropBottom,
      'bubbleUserImageRepeatStart': bubbleUserImageRepeatStart,
      'bubbleUserImageRepeatEnd': bubbleUserImageRepeatEnd,
      'bubbleUserImageRepeatYStart': bubbleUserImageRepeatYStart,
      'bubbleUserImageRepeatYEnd': bubbleUserImageRepeatYEnd,
      'bubbleUserImageScale': bubbleUserImageScale,
      'bubbleAiImageCropLeft': bubbleAiImageCropLeft,
      'bubbleAiImageCropTop': bubbleAiImageCropTop,
      'bubbleAiImageCropRight': bubbleAiImageCropRight,
      'bubbleAiImageCropBottom': bubbleAiImageCropBottom,
      'bubbleAiImageRepeatStart': bubbleAiImageRepeatStart,
      'bubbleAiImageRepeatEnd': bubbleAiImageRepeatEnd,
      'bubbleAiImageRepeatYStart': bubbleAiImageRepeatYStart,
      'bubbleAiImageRepeatYEnd': bubbleAiImageRepeatYEnd,
      'bubbleAiImageScale': bubbleAiImageScale,
      'bubbleUserRoundedCornersEnabled': bubbleUserRoundedCornersEnabled,
      'bubbleAiRoundedCornersEnabled': bubbleAiRoundedCornersEnabled,
      'bubbleUserContentPaddingLeft': bubbleUserContentPaddingLeft,
      'bubbleUserContentPaddingRight': bubbleUserContentPaddingRight,
      'bubbleAiContentPaddingLeft': bubbleAiContentPaddingLeft,
      'bubbleAiContentPaddingRight': bubbleAiContentPaddingRight,
      'chatContentHorizontalPadding': chatContentHorizontalPadding,
      'chatSettingsButtonRightMargin': chatSettingsButtonRightMargin,
      'aiMarkdownLineHeight': aiMarkdownLineHeight,
      'aiMarkdownLetterSpacing': aiMarkdownLetterSpacing,
      'customUserAvatarUri': customUserAvatarUri,
      'userAvatarSize': userAvatarSize,
      'aiAvatarSize': aiAvatarSize,
      'avatarShape': avatarShape,
      'avatarCornerRadius': avatarCornerRadius,
      'useCustomFont': useCustomFont,
      'fontType': fontType,
      'systemFontName': systemFontName,
      'customFontPath': customFontPath,
      'fontScale': fontScale,
      'codeFontType': codeFontType,
      'codeFontSystemName': codeFontSystemName,
      'codeFontPath': codeFontPath,
      'bubbleUserUseCustomFont': bubbleUserUseCustomFont,
      'bubbleUserFontType': bubbleUserFontType,
      'bubbleUserSystemFontName': bubbleUserSystemFontName,
      'bubbleUserCustomFontPath': bubbleUserCustomFontPath,
      'bubbleAiUseCustomFont': bubbleAiUseCustomFont,
      'bubbleAiFontType': bubbleAiFontType,
      'bubbleAiSystemFontName': bubbleAiSystemFontName,
      'bubbleAiCustomFontPath': bubbleAiCustomFontPath,
      'showThinkingProcess': showThinkingProcess,
      'showModelProvider': showModelProvider,
      'showModelName': showModelName,
      'showRoleName': showRoleName,
      'showUserName': showUserName,
      'showMessageTokenStats': showMessageTokenStats,
      'showMessageTimingStats': showMessageTimingStats,
      'showMessageTimestamp': showMessageTimestamp,
      'showInputProcessingStatus': showInputProcessingStatus,
      'pluginUiCornerRadius': pluginUiCornerRadius,
      'pluginUiOutlineWidth': pluginUiOutlineWidth,
      'pluginUiOutlineColor': pluginUiOutlineColor,
      'pluginUiHardShadow': pluginUiHardShadow,
      'pluginUiHardShadowOffset': pluginUiHardShadowOffset,
      'pluginUiDisplayFont': pluginUiDisplayFont,
      'pluginUiBodyFont': pluginUiBodyFont,
      'pluginUiMonoFont': pluginUiMonoFont,
      'pluginUiScreentone': pluginUiScreentone,
      'pluginUiScreentoneOpacity': pluginUiScreentoneOpacity,
      'pluginUiSpeedLines': pluginUiSpeedLines,
      'pluginUiSurfaceStyle': pluginUiSurfaceStyle,
      'pluginUiButtonHeight': pluginUiButtonHeight,
      'pluginUiSpacingScale': pluginUiSpacingScale,
    };
  }

  /// Decodes a serialized effective theme state from another Flutter engine.
  factory ThemePreferenceSnapshot.fromJson(Map<String, Object?> json) {
    /// Converts an optional JSON number into a nullable integer.
    int? optionalInt(String key) {
      final value = json[key];
      return value == null ? null : (value as num).toInt();
    }

    /// Converts a required JSON number into a double.
    double requiredDouble(String key) => (json[key] as num).toDouble();

    /// Reads one required string from the serialized snapshot.
    String requiredString(String key) => json[key] as String;

    /// Reads one optional string from the serialized snapshot.
    String? optionalString(String key) => json[key] as String?;

    /// Reads one required boolean from the serialized snapshot.
    bool requiredBool(String key) => json[key] as bool;

    return ThemePreferenceSnapshot(
      themeMode: ThemeMode.values.byName(requiredString('themeMode')),
      themePaletteJson: optionalString('themePaletteJson'),
      useCustomColors: requiredBool('useCustomColors'),
      customPrimaryColor: optionalInt('customPrimaryColor'),
      customSecondaryColor: optionalInt('customSecondaryColor'),
      useBackgroundImage: requiredBool('useBackgroundImage'),
      backgroundImageUri: optionalString('backgroundImageUri'),
      backgroundMediaType: requiredString('backgroundMediaType'),
      backgroundImageOpacity: requiredDouble('backgroundImageOpacity'),
      videoBackgroundMuted: requiredBool('videoBackgroundMuted'),
      videoBackgroundLoop: requiredBool('videoBackgroundLoop'),
      useBackgroundBlur: requiredBool('useBackgroundBlur'),
      backgroundBlurRadius: requiredDouble('backgroundBlurRadius'),
      transparentSurfaceEnabled: requiredBool('transparentSurfaceEnabled'),
      sidebarBackgroundColor: optionalInt('sidebarBackgroundColor'),
      useSidebarBackgroundImage:
          (json['useSidebarBackgroundImage'] as bool?) ?? false,
      sidebarBackgroundImageUri: optionalString('sidebarBackgroundImageUri'),
      sidebarBackgroundImageOpacity:
          (json['sidebarBackgroundImageOpacity'] as num?)?.toDouble() ?? 1,
      surfaceStyles: Map<ThemeSurfaceRegion, ThemeSurfaceStyle>.unmodifiable({
        for (final region in ThemeSurfaceRegion.values)
          region: ThemeSurfaceStyle.values.byName(
            (json[region.jsonKey] as String?) ?? 'normal',
          ),
      }),
      chatInputFloating: requiredBool('chatInputFloating'),
      inputStyle: requiredString('inputStyle'),
      inputBackgroundColor: optionalInt('inputBackgroundColor'),
      inputRoundedCornersEnabled:
          (json['inputRoundedCornersEnabled'] as bool?) ?? true,
      inputUseImage: (json['inputUseImage'] as bool?) ?? false,
      inputImageUri: optionalString('inputImageUri'),
      inputImageRenderMode:
          (json['inputImageRenderMode'] as String?) ?? 'tiled_nine_slice',
      inputImageCropLeft: (json['inputImageCropLeft'] as num?)?.toDouble() ?? 0,
      inputImageCropTop: (json['inputImageCropTop'] as num?)?.toDouble() ?? 0,
      inputImageCropRight:
          (json['inputImageCropRight'] as num?)?.toDouble() ?? 0,
      inputImageCropBottom:
          (json['inputImageCropBottom'] as num?)?.toDouble() ?? 0,
      inputImageRepeatStart:
          (json['inputImageRepeatStart'] as num?)?.toDouble() ?? 0.35,
      inputImageRepeatEnd:
          (json['inputImageRepeatEnd'] as num?)?.toDouble() ?? 0.65,
      inputImageRepeatYStart:
          (json['inputImageRepeatYStart'] as num?)?.toDouble() ?? 0.35,
      inputImageRepeatYEnd:
          (json['inputImageRepeatYEnd'] as num?)?.toDouble() ?? 0.65,
      inputImageScale: (json['inputImageScale'] as num?)?.toDouble() ?? 1,
      inputSettingsAsset: optionalString('inputSettingsAsset'),
      inputSettingsAssetSize:
          (json['inputSettingsAssetSize'] as num?)?.toDouble() ?? 18,
      inputAttachmentAsset: optionalString('inputAttachmentAsset'),
      inputAttachmentAssetSize:
          (json['inputAttachmentAssetSize'] as num?)?.toDouble() ?? 18,
      inputMicAsset: optionalString('inputMicAsset'),
      inputMicAssetSize: (json['inputMicAssetSize'] as num?)?.toDouble() ?? 26,
      inputSendAsset: optionalString('inputSendAsset'),
      inputSendAssetSize:
          (json['inputSendAssetSize'] as num?)?.toDouble() ?? 26,
      inputStopAsset: optionalString('inputStopAsset'),
      inputStopAssetSize:
          (json['inputStopAssetSize'] as num?)?.toDouble() ?? 26,
      userChatStyle: (json['userChatStyle'] as String?) ?? 'bubble',
      aiChatStyle: (json['aiChatStyle'] as String?) ?? 'cursor',
      bubbleShowAvatar: requiredBool('bubbleShowAvatar'),
      bubbleWideLayoutEnabled: requiredBool('bubbleWideLayoutEnabled'),
      cursorUserBubbleColor: optionalInt('cursorUserBubbleColor'),
      bubbleUserBubbleColor: optionalInt('bubbleUserBubbleColor'),
      bubbleAiBubbleColor: optionalInt('bubbleAiBubbleColor'),
      bubbleUserTextColor: optionalInt('bubbleUserTextColor'),
      bubbleAiTextColor: optionalInt('bubbleAiTextColor'),
      bubbleUserUseImage: requiredBool('bubbleUserUseImage'),
      bubbleAiUseImage: requiredBool('bubbleAiUseImage'),
      bubbleUserImageUri: optionalString('bubbleUserImageUri'),
      bubbleAiImageUri: optionalString('bubbleAiImageUri'),
      bubbleUserImageRenderMode: requiredString('bubbleUserImageRenderMode'),
      bubbleAiImageRenderMode: requiredString('bubbleAiImageRenderMode'),
      bubbleUserImageCropLeft: requiredDouble('bubbleUserImageCropLeft'),
      bubbleUserImageCropTop: requiredDouble('bubbleUserImageCropTop'),
      bubbleUserImageCropRight: requiredDouble('bubbleUserImageCropRight'),
      bubbleUserImageCropBottom: requiredDouble('bubbleUserImageCropBottom'),
      bubbleUserImageRepeatStart: requiredDouble('bubbleUserImageRepeatStart'),
      bubbleUserImageRepeatEnd: requiredDouble('bubbleUserImageRepeatEnd'),
      bubbleUserImageRepeatYStart: requiredDouble(
        'bubbleUserImageRepeatYStart',
      ),
      bubbleUserImageRepeatYEnd: requiredDouble('bubbleUserImageRepeatYEnd'),
      bubbleUserImageScale: requiredDouble('bubbleUserImageScale'),
      bubbleAiImageCropLeft: requiredDouble('bubbleAiImageCropLeft'),
      bubbleAiImageCropTop: requiredDouble('bubbleAiImageCropTop'),
      bubbleAiImageCropRight: requiredDouble('bubbleAiImageCropRight'),
      bubbleAiImageCropBottom: requiredDouble('bubbleAiImageCropBottom'),
      bubbleAiImageRepeatStart: requiredDouble('bubbleAiImageRepeatStart'),
      bubbleAiImageRepeatEnd: requiredDouble('bubbleAiImageRepeatEnd'),
      bubbleAiImageRepeatYStart: requiredDouble('bubbleAiImageRepeatYStart'),
      bubbleAiImageRepeatYEnd: requiredDouble('bubbleAiImageRepeatYEnd'),
      bubbleAiImageScale: requiredDouble('bubbleAiImageScale'),
      bubbleUserRoundedCornersEnabled: requiredBool(
        'bubbleUserRoundedCornersEnabled',
      ),
      bubbleAiRoundedCornersEnabled: requiredBool(
        'bubbleAiRoundedCornersEnabled',
      ),
      bubbleUserContentPaddingLeft: requiredDouble(
        'bubbleUserContentPaddingLeft',
      ),
      bubbleUserContentPaddingRight: requiredDouble(
        'bubbleUserContentPaddingRight',
      ),
      bubbleAiContentPaddingLeft: requiredDouble('bubbleAiContentPaddingLeft'),
      bubbleAiContentPaddingRight: requiredDouble(
        'bubbleAiContentPaddingRight',
      ),
      chatContentHorizontalPadding:
          (json['chatContentHorizontalPadding'] as num?)?.toDouble() ?? 16,
      chatSettingsButtonRightMargin:
          (json['chatSettingsButtonRightMargin'] as num?)?.toDouble() ?? 8,
      aiMarkdownLineHeight:
          (json['aiMarkdownLineHeight'] as num?)?.toDouble() ?? 1.6,
      aiMarkdownLetterSpacing:
          (json['aiMarkdownLetterSpacing'] as num?)?.toDouble() ?? 0.35,
      customUserAvatarUri: optionalString('customUserAvatarUri'),
      userAvatarSize: json.containsKey('userAvatarSize')
          ? requiredDouble('userAvatarSize')
          : themeBubbleAvatarSize,
      aiAvatarSize: json.containsKey('aiAvatarSize')
          ? requiredDouble('aiAvatarSize')
          : themeBubbleAvatarSize,
      avatarShape: requiredString('avatarShape'),
      avatarCornerRadius: requiredDouble('avatarCornerRadius'),
      useCustomFont: requiredBool('useCustomFont'),
      fontType: requiredString('fontType'),
      systemFontName: optionalString('systemFontName'),
      customFontPath: optionalString('customFontPath'),
      fontScale: requiredDouble('fontScale'),
      codeFontType: (json['codeFontType'] as String?) ?? 'system',
      codeFontSystemName: optionalString('codeFontSystemName'),
      codeFontPath: optionalString('codeFontPath'),
      bubbleUserUseCustomFont: requiredBool('bubbleUserUseCustomFont'),
      bubbleUserFontType: requiredString('bubbleUserFontType'),
      bubbleUserSystemFontName: optionalString('bubbleUserSystemFontName'),
      bubbleUserCustomFontPath: optionalString('bubbleUserCustomFontPath'),
      bubbleAiUseCustomFont: requiredBool('bubbleAiUseCustomFont'),
      bubbleAiFontType: requiredString('bubbleAiFontType'),
      bubbleAiSystemFontName: optionalString('bubbleAiSystemFontName'),
      bubbleAiCustomFontPath: optionalString('bubbleAiCustomFontPath'),
      showThinkingProcess: requiredBool('showThinkingProcess'),
      showModelProvider: requiredBool('showModelProvider'),
      showModelName: requiredBool('showModelName'),
      showRoleName: requiredBool('showRoleName'),
      showUserName: requiredBool('showUserName'),
      showMessageTokenStats: requiredBool('showMessageTokenStats'),
      showMessageTimingStats: requiredBool('showMessageTimingStats'),
      showMessageTimestamp: requiredBool('showMessageTimestamp'),
      showInputProcessingStatus: requiredBool('showInputProcessingStatus'),
      pluginUiCornerRadius:
          (json['pluginUiCornerRadius'] as num?)?.toDouble() ?? 8,
      pluginUiOutlineWidth:
          (json['pluginUiOutlineWidth'] as num?)?.toDouble() ?? 0,
      pluginUiOutlineColor: optionalInt('pluginUiOutlineColor'),
      pluginUiHardShadow: (json['pluginUiHardShadow'] as bool?) ?? false,
      pluginUiHardShadowOffset:
          (json['pluginUiHardShadowOffset'] as num?)?.toDouble() ?? 4,
      pluginUiDisplayFont: optionalString('pluginUiDisplayFont'),
      pluginUiBodyFont: optionalString('pluginUiBodyFont'),
      pluginUiMonoFont: optionalString('pluginUiMonoFont'),
      pluginUiScreentone: (json['pluginUiScreentone'] as bool?) ?? false,
      pluginUiScreentoneOpacity:
          (json['pluginUiScreentoneOpacity'] as num?)?.toDouble() ?? 0.16,
      pluginUiSpeedLines: (json['pluginUiSpeedLines'] as bool?) ?? false,
      pluginUiSurfaceStyle: (json['pluginUiSurfaceStyle'] as String?) ?? 'auto',
      pluginUiButtonHeight:
          (json['pluginUiButtonHeight'] as num?)?.toDouble() ?? 44,
      pluginUiSpacingScale:
          (json['pluginUiSpacingScale'] as num?)?.toDouble() ?? 1,
    );
  }
}
