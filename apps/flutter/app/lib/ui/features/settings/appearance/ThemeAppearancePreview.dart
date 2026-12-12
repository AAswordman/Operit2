// ignore_for_file: file_names

import 'package:flutter/material.dart';
import 'package:flutter_svg/flutter_svg.dart';
import 'package:operit_ui/operit_ui.dart';

import '../../../theme/OperitTheme.dart';
import 'ChatAppearancePreview.dart';

/// Shows the overall palette and real background in thumbnails; opens the
/// production chat widgets when a detailed preview is requested.
class ThemeAppearancePreview extends StatelessWidget {
  const ThemeAppearancePreview({
    super.key,
    required this.snapshot,
    this.visual,
    this.assets,
    this.thumbnail = true,
  });

  final ThemePreferenceSnapshot snapshot;
  final PreparedThemeVisual? visual;
  final ThemeAssetResolver? assets;
  final bool thumbnail;

  @override
  Widget build(BuildContext context) {
    return ClipRRect(
      borderRadius: BorderRadius.circular(10),
      child: ExcludeSemantics(
        child: OperitThemePreview(
          snapshot: snapshot,
          visual: visual,
          assets: assets,
          child: thumbnail
              ? const SizedBox(height: 240, child: _ThemeMoodPreview())
              : const SingleChildScrollView(
                  child: ChatAppearancePreview(showInputPreview: true),
                ),
        ),
      ),
    );
  }
}

/// Renders either the real media backdrop or a Linear-style vector preview
/// tinted with the theme's resolved palette and bubble styling.
class _ThemeMoodPreview extends StatelessWidget {
  const _ThemeMoodPreview();

  @override
  Widget build(BuildContext context) {
    final snapshot = OperitTheme.of(context).themePreferenceSnapshot;
    final scheme = Theme.of(context).colorScheme;
    final hasMedia =
        snapshot.useBackgroundImage &&
        snapshot.backgroundImageUri != null &&
        snapshot.backgroundImageUri!.isNotEmpty;
    return OperitThemeBackground(
      themePreferenceSnapshot: snapshot,
      muteVideo: true,
      autoplayVideo: false,
      child: LayoutBuilder(
        builder: (context, constraints) {
          if (!hasMedia) {
            return _LinearWorkspaceSvgPreview(
              snapshot: snapshot,
              scheme: scheme,
              compact: constraints.maxWidth < 115,
            );
          }
          return _MediaMoodOverlay(
            snapshot: snapshot,
            scheme: scheme,
            width: constraints.maxWidth,
            height: constraints.maxHeight,
          );
        },
      ),
    );
  }
}

/// Sparse foreground hints keep custom background media clearly visible.
class _MediaMoodOverlay extends StatelessWidget {
  const _MediaMoodOverlay({
    required this.snapshot,
    required this.scheme,
    required this.width,
    required this.height,
  });

  final ThemePreferenceSnapshot snapshot;
  final ColorScheme scheme;
  final double width;
  final double height;

  @override
  Widget build(BuildContext context) {
    final userColor = snapshot.userChatStyle == 'bubble'
        ? snapshot.bubbleUserBubbleColor
        : snapshot.cursorUserBubbleColor;
    final aiColor = snapshot.bubbleAiBubbleColor;
    final padding = (width * .08).clamp(0.0, height * .14).clamp(0.0, 20.0);
    final contentWidth = (width - padding * 2).clamp(0.0, width);
    final dotSize = (contentWidth / 6)
        .clamp(0.0, height * .10)
        .clamp(0.0, 10.0);
    return Stack(
      children: [
        Positioned(
          top: padding,
          right: padding,
          width: contentWidth * .46,
          height: (height * .15).clamp(0.0, 14.0),
          child: DecoratedBox(
            decoration: BoxDecoration(
              color: userColor == null
                  ? scheme.primaryContainer
                  : Color(userColor),
              borderRadius: BorderRadius.circular(5),
            ),
          ),
        ),
        Positioned(
          top: height * .38,
          left: padding,
          width: contentWidth * .64,
          height: (height * .22).clamp(0.0, 22.0),
          child: DecoratedBox(
            decoration: BoxDecoration(
              color:
                  (aiColor == null
                          ? scheme.surfaceContainerHighest
                          : Color(aiColor))
                      .withValues(alpha: .88),
              borderRadius: BorderRadius.circular(5),
            ),
          ),
        ),
        Positioned(
          bottom: padding,
          left: padding,
          child: Row(
            children: [
              for (final color in [
                scheme.primary,
                scheme.secondary,
                scheme.surface,
              ])
                Padding(
                  padding: EdgeInsets.only(right: dotSize * .5),
                  child: Container(
                    width: dotSize,
                    height: dotSize,
                    decoration: BoxDecoration(
                      color: color,
                      shape: BoxShape.circle,
                      border: Border.all(
                        color: scheme.outlineVariant.withValues(alpha: .5),
                      ),
                    ),
                  ),
                ),
            ],
          ),
        ),
      ],
    );
  }
}

class _LinearWorkspaceSvgPreview extends StatelessWidget {
  const _LinearWorkspaceSvgPreview({
    required this.snapshot,
    required this.scheme,
    required this.compact,
  });

  final ThemePreferenceSnapshot snapshot;
  final ColorScheme scheme;
  final bool compact;

  @override
  Widget build(BuildContext context) {
    final svg = _buildSvg();
    return SvgPicture.string(
      svg,
      key: const ValueKey('theme-linear-svg-preview'),
      fit: BoxFit.cover,
      width: double.infinity,
      height: double.infinity,
    );
  }

  String _buildSvg() {
    final isDark = scheme.brightness == Brightness.dark;
    final bgA = _hex(
      isDark
          ? Color.alphaBlend(
              const Color(0xFF000000).withValues(alpha: 0.28),
              scheme.surface,
            )
          : Color.alphaBlend(
              scheme.primary.withValues(alpha: 0.06),
              scheme.surface,
            ),
    );
    final bgB = _hex(
      isDark
          ? Color.alphaBlend(
              scheme.primary.withValues(alpha: 0.08),
              scheme.surfaceContainerLow,
            )
          : scheme.surfaceContainerLowest,
    );
    final glassFill = _hex(
      isDark ? scheme.surfaceContainerHigh : scheme.surfaceContainerLowest,
    );
    final glassStroke = _hex(isDark ? const Color(0xFFFFFFFF) : scheme.onSurface);
    final accent = _hex(scheme.primary);
    final secondary = _hex(scheme.secondary);
    final tertiary = _hex(scheme.tertiary);
    final textTone = _hex(scheme.onSurface);

    final isBubbleUser = snapshot.userChatStyle == 'bubble';
    final rawUserColor = isBubbleUser
        ? snapshot.bubbleUserBubbleColor
        : snapshot.cursorUserBubbleColor;
    final resolvedUserColor = rawUserColor != null
        ? Color(rawUserColor)
        : scheme.primary;
    final userBubble = _hex(resolvedUserColor);
    final userText = _hex(
      ThemeData.estimateBrightnessForColor(resolvedUserColor) == Brightness.dark
          ? const Color(0xFFF8FAFC)
          : const Color(0xFF0F172A),
    );
    final aiBubble = _hex(
      snapshot.bubbleAiBubbleColor != null
          ? Color(snapshot.bubbleAiBubbleColor!)
          : (isDark ? scheme.surfaceContainerHigh : scheme.surfaceContainerLowest),
    );

    final g1Opacity = isDark ? '0.44' : '0.32';
    final g2Opacity = isDark ? '0.30' : '0.20';
    final prismOpacity = isDark ? '0.09' : '0.07';
    final ring1Opacity = isDark ? '0.28' : '0.26';
    final ring2Opacity = isDark ? '0.18' : '0.16';
    final ribbonOpacity = isDark ? '0.36' : '0.30';
    final glassOpacity = isDark ? '0.86' : '0.93';
    final glassBorderOpacity = isDark ? '0.16' : '0.10';
    final lineStrong = isDark ? '0.80' : '0.72';
    final lineMid = isDark ? '0.38' : '0.30';
    final lineSoft = isDark ? '0.22' : '0.18';

    final userSnippet = isBubbleUser
        ? '''
    <rect x="148" y="38" width="144" height="32" rx="14" fill="url(#userGrad)" fill-opacity="0.95"/>
    <rect x="164" y="51" width="84" height="5" rx="2.5" fill="$userText" fill-opacity="0.92"/>
    <circle cx="276" cy="54" r="6" fill="$userText" fill-opacity="0.22"/>'''
        : '''
    <rect x="144" y="38" width="148" height="32" rx="10" fill="$userBubble" fill-opacity="${isDark ? '0.24' : '0.14'}" stroke="$accent" stroke-opacity="0.46" stroke-width="1"/>
    <rect x="150" y="44" width="3.5" height="20" rx="1.75" fill="$accent"/>
    <rect x="161" y="51.5" width="94" height="5" rx="2.5" fill="$textTone" fill-opacity="$lineStrong"/>''';

    final paletteBadge = compact
        ? ''
        : '''
    <rect x="242" y="132" width="52" height="20" rx="10" fill="$glassFill" fill-opacity="${isDark ? '0.78' : '0.88'}" stroke="$glassStroke" stroke-opacity="$glassBorderOpacity" stroke-width="0.8"/>
    <circle cx="255" cy="142" r="4" fill="$accent"/>
    <circle cx="268" cy="142" r="4" fill="$secondary"/>
    <circle cx="281" cy="142" r="4" fill="$tertiary"/>''';

    return '''
<svg viewBox="0 0 320 200" xmlns="http://www.w3.org/2000/svg">
  <defs>
    <linearGradient id="base" x1="0" y1="0" x2="1" y2="1">
      <stop offset="0%" stop-color="$bgA"/>
      <stop offset="100%" stop-color="$bgB"/>
    </linearGradient>
    <radialGradient id="g1" cx="78%" cy="18%" r="65%">
      <stop offset="0%" stop-color="$accent" stop-opacity="$g1Opacity"/>
      <stop offset="100%" stop-color="$accent" stop-opacity="0"/>
    </radialGradient>
    <radialGradient id="g2" cx="14%" cy="86%" r="62%">
      <stop offset="0%" stop-color="$secondary" stop-opacity="$g2Opacity"/>
      <stop offset="100%" stop-color="$secondary" stop-opacity="0"/>
    </radialGradient>
    <linearGradient id="userGrad" x1="0" y1="0" x2="1" y2="1">
      <stop offset="0%" stop-color="$userBubble"/>
      <stop offset="100%" stop-color="$secondary"/>
    </linearGradient>
  </defs>
  <rect width="320" height="200" fill="url(#base)"/>
  <rect width="320" height="200" fill="url(#g1)"/>
  <rect width="320" height="200" fill="url(#g2)"/>
  <polygon points="180,0 320,0 245,200 125,200" fill="$accent" fill-opacity="$prismOpacity"/>
  <circle cx="256" cy="40" r="58" fill="none" stroke="$accent" stroke-opacity="$ring1Opacity" stroke-width="1"/>
  <circle cx="256" cy="40" r="92" fill="none" stroke="$secondary" stroke-opacity="$ring2Opacity" stroke-width="0.9" stroke-dasharray="4 5"/>
  <path d="M22 162 C 92 128, 178 178, 304 92" fill="none" stroke="$accent" stroke-opacity="$ribbonOpacity" stroke-width="1.2"/>
  <path d="M242 32 L244.5 38 L250.5 40.5 L244.5 43 L242 49 L239.5 43 L233.5 40.5 L239.5 38 Z" fill="$accent" fill-opacity="0.92"/>
  <g>
    $userSnippet
    <rect x="26" y="84" width="204" height="64" rx="14" fill="$aiBubble" fill-opacity="$glassOpacity" stroke="$glassStroke" stroke-opacity="$glassBorderOpacity" stroke-width="1"/>
    <circle cx="46" cy="104" r="8" fill="$accent" fill-opacity="${isDark ? '0.24' : '0.15'}"/>
    <circle cx="46" cy="104" r="3.5" fill="$accent"/>
    <rect x="62" y="99" width="118" height="5.5" rx="2.75" fill="$textTone" fill-opacity="$lineStrong"/>
    <rect x="62" y="111" width="144" height="4.5" rx="2.25" fill="$textTone" fill-opacity="$lineMid"/>
    <rect x="62" y="122" width="92" height="4.5" rx="2.25" fill="$textTone" fill-opacity="$lineSoft"/>
    $paletteBadge
  </g>
</svg>''';
  }

  String _hex(Color color) {
    final rgb = color.toARGB32() & 0x00FFFFFF;
    return '#${rgb.toRadixString(16).padLeft(6, '0').toUpperCase()}';
  }
}
