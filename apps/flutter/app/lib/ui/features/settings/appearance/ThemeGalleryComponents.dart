// ignore_for_file: file_names

import 'dart:math' as math;
import 'dart:ui' as ui;

import 'package:flutter/material.dart';
import 'package:flutter_svg/flutter_svg.dart';
import 'package:operit_ui/operit_ui.dart' show OperitFontWeight, ThemePreferenceSnapshot;
import 'package:url_launcher/url_launcher.dart';

import '../../../../core/proxy/generated/CoreProxyModels.g.dart' as core;
import '../../../../l10n/generated/app_localizations.dart';
import '../../../theme/OperitThemeAssets.dart';
import '../../../theme/ThemeTemplateService.dart';
import '../components/SettingsSatinControls.dart';
import 'ThemeAppearancePreview.dart';

export '../components/SettingsSatinControls.dart'
    show SettingsSatinPalette, ThemeSatinPalette;

/// Public web authoring studio URL for building `.toolpkg` theme packs.
final Uri operitThemeStudioUri = Uri.https('web.operit.app', '/theme/');

/// Launches the online theme studio and falls back to copying/showing the URL if blocked.
Future<void> openWebThemeStudio(BuildContext context) async {
  try {
    if (await launchUrl(
      operitThemeStudioUri,
      mode: LaunchMode.externalApplication,
    )) {
      return;
    }
  } catch (_) {
    // Surface the URL directly below when no browser handler is available.
  }
  if (!context.mounted) return;
  ScaffoldMessenger.of(context).showSnackBar(
    SnackBar(content: SelectableText(operitThemeStudioUri.toString())),
  );
}

/// Showcases the active theme on a prominent 16:10 stage with visual day/night chips.
class ThemeActiveHeroStage extends StatelessWidget {
  const ThemeActiveHeroStage({
    super.key,
    required this.config,
    required this.snapshot,
    required this.assets,
    required this.busy,
    required this.onModeChanged,
    required this.onEdit,
    required this.onPreview,
    required this.onRename,
    required this.onDuplicate,
  });

  final core.CoreDataPreferencesThemeConfigManagerThemeConfig config;
  final ThemePreferenceSnapshot snapshot;
  final ThemeAssetStore assets;
  final bool busy;
  final ValueChanged<ThemeMode> onModeChanged;
  final VoidCallback onEdit;
  final VoidCallback onPreview;
  final VoidCallback onRename;
  final VoidCallback onDuplicate;

  @override
  Widget build(BuildContext context) {
    final l10n = AppLocalizations.of(context)!;
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    final isDark = theme.brightness == Brightness.dark;
    final isEnglish = Localizations.localeOf(context).languageCode == 'en';
    final cardSurface = Color.alphaBlend(
      scheme.primary.withValues(alpha: isDark ? 0.06 : 0.035),
      scheme.surfaceContainerLow,
    );
    final borderColor = scheme.outlineVariant.withValues(
      alpha: isDark ? 0.42 : 0.62,
    );

    return Semantics(
      selected: true,
      container: true,
      child: Material(
        color: cardSurface,
        shape: RoundedRectangleBorder(
          borderRadius: BorderRadius.circular(18),
          side: BorderSide(color: borderColor, width: 1),
        ),
        clipBehavior: Clip.antiAlias,
        child: LayoutBuilder(
          builder: (context, constraints) {
            final wide = constraints.maxWidth >= 560;
            final artwork = _HeroArtworkPane(
              configId: config.id,
              snapshot: snapshot,
              assets: assets,
              activeLabel: l10n.settingsAppearanceThemeActive,
              previewTooltip: l10n.settingsAppearanceLivePreviewTitle,
              busy: busy,
              onPreview: onPreview,
            );
            final controls = _HeroControlsPane(
              config: config,
              snapshot: snapshot,
              busy: busy,
              isEnglish: isEnglish,
              onModeChanged: onModeChanged,
              onEdit: onEdit,
              onRename: onRename,
              onDuplicate: onDuplicate,
            );
            if (wide) {
              return IntrinsicHeight(
                child: Row(
                  crossAxisAlignment: CrossAxisAlignment.stretch,
                  children: [
                    Expanded(
                      flex: 7,
                      child: Container(
                        constraints: const BoxConstraints(minHeight: 224),
                        decoration: BoxDecoration(
                          border: Border(
                            right: BorderSide(color: borderColor, width: 1),
                          ),
                        ),
                        child: artwork,
                      ),
                    ),
                    Expanded(flex: 5, child: controls),
                  ],
                ),
              );
            }
            return Column(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: [
                AspectRatio(
                  aspectRatio: 16 / 10,
                  child: DecoratedBox(
                    decoration: BoxDecoration(
                      border: Border(
                        bottom: BorderSide(color: borderColor, width: 1),
                      ),
                    ),
                    child: artwork,
                  ),
                ),
                controls,
              ],
            );
          },
        ),
      ),
    );
  }
}

class _HeroArtworkPane extends StatelessWidget {
  const _HeroArtworkPane({
    required this.configId,
    required this.snapshot,
    required this.assets,
    required this.activeLabel,
    required this.previewTooltip,
    required this.busy,
    required this.onPreview,
  });

  final String configId;
  final ThemePreferenceSnapshot snapshot;
  final ThemeAssetStore assets;
  final String activeLabel;
  final String previewTooltip;
  final bool busy;
  final VoidCallback onPreview;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    final isDark = theme.brightness == Brightness.dark;
    final pillBg = (isDark ? const Color(0xFF0F1219) : Colors.white).withValues(
      alpha: 0.78,
    );
    final pillBorder = scheme.outlineVariant.withValues(
      alpha: isDark ? 0.35 : 0.45,
    );

    return Stack(
      fit: StackFit.expand,
      children: [
        ThemeAppearancePreview(
          key: ValueKey('theme-thumbnail:$configId'),
          snapshot: snapshot,
          assets: assets,
        ),
        Positioned(
          top: 12,
          left: 12,
          child: ClipRRect(
            borderRadius: BorderRadius.circular(999),
            child: BackdropFilter(
              filter: ui.ImageFilter.blur(sigmaX: 10, sigmaY: 10),
              child: Container(
                padding: const EdgeInsets.symmetric(
                  horizontal: 10,
                  vertical: 5,
                ),
                decoration: ShapeDecoration(
                  color: pillBg,
                  shape: StadiumBorder(
                    side: BorderSide(color: pillBorder, width: 0.8),
                  ),
                ),
                child: Row(
                  mainAxisSize: MainAxisSize.min,
                  children: [
                    Container(
                      width: 7,
                      height: 7,
                      decoration: BoxDecoration(
                        color: scheme.primary,
                        shape: BoxShape.circle,
                      ),
                    ),
                    const SizedBox(width: 6),
                    Text(
                      activeLabel,
                      style: theme.textTheme.labelSmall?.copyWith(
                        color: scheme.onSurface,
                        fontWeight: OperitFontWeight.bold,
                      ),
                    ),
                  ],
                ),
              ),
            ),
          ),
        ),
        Positioned(
          bottom: 10,
          right: 10,
          child: ClipRRect(
            borderRadius: BorderRadius.circular(999),
            child: BackdropFilter(
              filter: ui.ImageFilter.blur(sigmaX: 10, sigmaY: 10),
              child: Material(
                color: pillBg,
                shape: StadiumBorder(
                  side: BorderSide(color: pillBorder, width: 0.8),
                ),
                clipBehavior: Clip.antiAlias,
                child: InkWell(
                  key: ValueKey('theme-preview:$configId'),
                  onTap: busy ? null : onPreview,
                  child: Padding(
                    padding: const EdgeInsets.symmetric(
                      horizontal: 10,
                      vertical: 6,
                    ),
                    child: Row(
                      mainAxisSize: MainAxisSize.min,
                      children: [
                        Icon(
                          Icons.open_in_full_rounded,
                          size: 13,
                          color: scheme.onSurface,
                        ),
                        const SizedBox(width: 5),
                        Text(
                          previewTooltip,
                          style: theme.textTheme.labelSmall?.copyWith(
                            color: scheme.onSurface,
                            fontWeight: OperitFontWeight.medium,
                          ),
                        ),
                      ],
                    ),
                  ),
                ),
              ),
            ),
          ),
        ),
      ],
    );
  }
}

class _HeroControlsPane extends StatelessWidget {
  const _HeroControlsPane({
    required this.config,
    required this.snapshot,
    required this.busy,
    required this.isEnglish,
    required this.onModeChanged,
    required this.onEdit,
    required this.onRename,
    required this.onDuplicate,
  });

  final core.CoreDataPreferencesThemeConfigManagerThemeConfig config;
  final ThemePreferenceSnapshot snapshot;
  final bool busy;
  final bool isEnglish;
  final ValueChanged<ThemeMode> onModeChanged;
  final VoidCallback onEdit;
  final VoidCallback onRename;
  final VoidCallback onDuplicate;

  @override
  Widget build(BuildContext context) {
    final l10n = AppLocalizations.of(context)!;
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    final isDark = theme.brightness == Brightness.dark;
    final styleTag = snapshot.userChatStyle == 'bubble'
        ? (isEnglish ? 'Bubble' : '气泡风格')
        : (isEnglish ? 'Cursor' : '极简光标');

    return Padding(
      padding: const EdgeInsets.all(16),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        mainAxisAlignment: MainAxisAlignment.spaceBetween,
        children: [
          Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              Row(
                children: [
                  Expanded(
                    child: Text(
                      config.name,
                      maxLines: 1,
                      overflow: TextOverflow.ellipsis,
                      style: theme.textTheme.titleMedium?.copyWith(
                        fontWeight: OperitFontWeight.bold,
                      ),
                    ),
                  ),
                  const SizedBox(width: 8),
                  Container(
                    padding: const EdgeInsets.symmetric(
                      horizontal: 8,
                      vertical: 3,
                    ),
                    decoration: BoxDecoration(
                      color: scheme.surfaceContainerHighest.withValues(
                        alpha: isDark ? 0.55 : 0.72,
                      ),
                      borderRadius: BorderRadius.circular(7),
                    ),
                    child: Text(
                      styleTag,
                      style: theme.textTheme.labelSmall?.copyWith(
                        color: scheme.onSurfaceVariant,
                        fontWeight: OperitFontWeight.medium,
                      ),
                    ),
                  ),
                ],
              ),
              const SizedBox(height: 6),
              Text(
                l10n.settingsAppearanceThemeConfigEditingHint,
                style: theme.textTheme.bodySmall?.copyWith(
                  color: scheme.onSurfaceVariant,
                ),
              ),
            ],
          ),
          const SizedBox(height: 14),
          _ThemeModeVisualGrid(
            value: snapshot.themeMode,
            busy: busy,
            onChanged: onModeChanged,
          ),
          const SizedBox(height: 14),
          _HeroUnifiedActionBar(
            configId: config.id,
            busy: busy,
            isEnglish: isEnglish,
            onEdit: onEdit,
            onRename: onRename,
            onDuplicate: onDuplicate,
          ),
        ],
      ),
    );
  }
}

/// Unified morphing action bar combining primary Edit with secondary actions.
class _HeroUnifiedActionBar extends StatefulWidget {
  const _HeroUnifiedActionBar({
    required this.configId,
    required this.busy,
    required this.isEnglish,
    required this.onEdit,
    required this.onRename,
    required this.onDuplicate,
  });

  final String configId;
  final bool busy;
  final bool isEnglish;
  final VoidCallback onEdit;
  final VoidCallback onRename;
  final VoidCallback onDuplicate;

  @override
  State<_HeroUnifiedActionBar> createState() => _HeroUnifiedActionBarState();
}

class _HeroUnifiedActionBarState extends State<_HeroUnifiedActionBar>
    with SingleTickerProviderStateMixin {
  late final AnimationController _controller = AnimationController(
    vsync: this,
    duration: const Duration(milliseconds: 280),
    reverseDuration: const Duration(milliseconds: 220),
  );
  late final Animation<double> _progress = CurvedAnimation(
    parent: _controller,
    curve: Curves.easeOutCubic,
    reverseCurve: Curves.easeInCubic,
  );
  bool _expanded = false;

  @override
  void didUpdateWidget(covariant _HeroUnifiedActionBar oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.configId != widget.configId) {
      _expanded = false;
      _controller.value = 0;
    }
  }

  @override
  void dispose() {
    _controller.dispose();
    super.dispose();
  }

  void _toggle() {
    setState(() {
      _expanded = !_expanded;
      if (_expanded) {
        _controller.forward();
      } else {
        _controller.reverse();
      }
    });
  }

  void _collapse() {
    if (!_expanded) return;
    setState(() {
      _expanded = false;
      _controller.reverse();
    });
  }

  @override
  Widget build(BuildContext context) {
    final l10n = AppLocalizations.of(context)!;
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    final satin = ThemeSatinPalette.of(theme);
    final renameLabel = l10n.workspaceFileRename;
    final duplicateLabel = widget.isEnglish ? 'Copy' : '副本';

    return DecoratedBox(
      decoration: BoxDecoration(
        color: satin.trackFill,
        borderRadius: BorderRadius.circular(13),
        border: Border.all(color: satin.trackBorder, width: 0.9),
      ),
      child: Padding(
        padding: const EdgeInsets.all(4),
        child: SizedBox(
          height: 34,
          child: LayoutBuilder(
            builder: (context, constraints) {
              final showSecondaryLabels =
                  constraints.maxWidth >= 265 &&
                  MediaQuery.textScalerOf(context).scale(12) <= 16;
              return AnimatedBuilder(
                animation: _progress,
                builder: (context, _) {
                  final t = _progress.value;
                  return Row(
                    children: [
                      Expanded(
                        child: Material(
                          color: satin.primaryFill,
                          shape: RoundedRectangleBorder(
                            borderRadius: BorderRadius.circular(9),
                            side: BorderSide(
                              color: satin.primaryBorder,
                              width: 0.9,
                            ),
                          ),
                          clipBehavior: Clip.antiAlias,
                          child: InkWell(
                            key: ValueKey('theme-edit:${widget.configId}'),
                            onTap: widget.busy ? null : widget.onEdit,
                            child: SizedBox(
                              height: 34,
                              child: Padding(
                                padding: const EdgeInsets.symmetric(
                                  horizontal: 12,
                                ),
                                child: Row(
                                  mainAxisAlignment: MainAxisAlignment.center,
                                  children: [
                                    Icon(
                                      Icons.tune_rounded,
                                      size: 15,
                                      color: scheme.primary,
                                    ),
                                    const SizedBox(width: 6),
                                    Flexible(
                                      child: Text(
                                        l10n.edit,
                                        maxLines: 1,
                                        overflow: TextOverflow.ellipsis,
                                        style: theme.textTheme.labelLarge
                                            ?.copyWith(
                                              color: satin.primaryLabelColor,
                                              fontWeight: OperitFontWeight.medium,
                                              fontSize: 12.5,
                                            ),
                                      ),
                                    ),
                                  ],
                                ),
                              ),
                            ),
                          ),
                        ),
                      ),
                      if (t > 0.001)
                        ClipRect(
                          child: Align(
                            alignment: AlignmentDirectional.centerStart,
                            widthFactor: t,
                            child: Opacity(
                              opacity: t.clamp(0.0, 1.0),
                              child: Transform.translate(
                                offset: Offset((1 - t) * 10, 0),
                                child: Row(
                                  mainAxisSize: MainAxisSize.min,
                                  children: [
                                    const SizedBox(width: 4),
                                    _UnifiedSecondaryAction(
                                      key: ValueKey(
                                        'theme-rename:${widget.configId}',
                                      ),
                                      icon: Icons
                                          .drive_file_rename_outline_rounded,
                                      label: showSecondaryLabels
                                          ? renameLabel
                                          : null,
                                      tooltip: l10n
                                          .settingsAppearanceThemeConfigRename,
                                      fillColor: satin.secondaryFill,
                                      borderColor: satin.secondaryBorder,
                                      onTap: widget.busy
                                          ? null
                                          : () {
                                              _collapse();
                                              widget.onRename();
                                            },
                                    ),
                                    const SizedBox(width: 4),
                                    _UnifiedSecondaryAction(
                                      key: ValueKey(
                                        'theme-duplicate:${widget.configId}',
                                      ),
                                      icon: Icons.copy_all_rounded,
                                      label: showSecondaryLabels
                                          ? duplicateLabel
                                          : null,
                                      tooltip: l10n
                                          .settingsAppearanceThemeDuplicate,
                                      fillColor: satin.secondaryFill,
                                      borderColor: satin.secondaryBorder,
                                      onTap: widget.busy
                                          ? null
                                          : () {
                                              _collapse();
                                              widget.onDuplicate();
                                            },
                                    ),
                                  ],
                                ),
                              ),
                            ),
                          ),
                        ),
                      const SizedBox(width: 4),
                      Tooltip(
                        message: _expanded
                            ? l10n.close
                            : l10n.settingsAppearanceThemeMore,
                        child: Material(
                          color: satin.secondaryFill,
                          shape: RoundedRectangleBorder(
                            borderRadius: BorderRadius.circular(9),
                            side: BorderSide(
                              color: t > 0.5
                                  ? satin.primaryBorder
                                  : satin.secondaryBorder,
                              width: 0.8,
                            ),
                          ),
                          clipBehavior: Clip.antiAlias,
                          child: InkWell(
                            key: ValueKey('theme-menu:${widget.configId}'),
                            onTap: widget.busy ? null : _toggle,
                            child: SizedBox(
                              width: 34,
                              height: 34,
                              child: Center(
                                child: Transform.rotate(
                                  angle: t * math.pi * 0.5,
                                  child: Icon(
                                    t > 0.5
                                        ? Icons.close_rounded
                                        : Icons.more_horiz_rounded,
                                    size: 17,
                                    color: t > 0.5
                                        ? scheme.primary
                                        : scheme.onSurfaceVariant,
                                  ),
                                ),
                              ),
                            ),
                          ),
                        ),
                      ),
                    ],
                  );
                },
              );
            },
          ),
        ),
      ),
    );
  }
}

class _UnifiedSecondaryAction extends StatelessWidget {
  const _UnifiedSecondaryAction({
    super.key,
    required this.icon,
    required this.label,
    required this.tooltip,
    required this.fillColor,
    required this.borderColor,
    required this.onTap,
    this.height = 34,
    this.radius = 9,
    this.iconColor,
    this.labelColor,
  });

  final IconData icon;
  final String? label;
  final String tooltip;
  final Color fillColor;
  final Color borderColor;
  final VoidCallback? onTap;
  final double height;
  final double radius;
  final Color? iconColor;
  final Color? labelColor;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    final enabled = onTap != null;

    return Tooltip(
      message: tooltip,
      child: Opacity(
        opacity: enabled ? 1.0 : 0.55,
        child: Material(
          color: fillColor,
          shape: RoundedRectangleBorder(
            borderRadius: BorderRadius.circular(radius),
            side: BorderSide(color: borderColor, width: 0.8),
          ),
          clipBehavior: Clip.antiAlias,
          child: InkWell(
            onTap: onTap,
            child: SizedBox(
              height: height,
              child: Padding(
                padding: EdgeInsets.symmetric(
                  horizontal: label != null ? 10.5 : 9,
                ),
                child: Row(
                  mainAxisSize: MainAxisSize.min,
                  children: [
                    Icon(
                      icon,
                      size: 14.5,
                      color: iconColor ?? scheme.onSurfaceVariant,
                    ),
                    if (label != null) ...[
                      const SizedBox(width: 5),
                      Flexible(
                        child: Text(
                          label!,
                          maxLines: 1,
                          overflow: TextOverflow.ellipsis,
                          style: theme.textTheme.labelMedium?.copyWith(
                            color:
                                labelColor ??
                                scheme.onSurface.withValues(alpha: 0.90),
                            fontWeight: OperitFontWeight.medium,
                            fontSize: 12,
                          ),
                        ),
                      ),
                    ],
                  ],
                ),
              ),
            ),
          ),
        ),
      ),
    );
  }
}

/// Visual day/night/split-auto chips replacing plain text toggles.
class _ThemeModeVisualGrid extends StatelessWidget {
  const _ThemeModeVisualGrid({
    required this.value,
    required this.busy,
    required this.onChanged,
  });

  final ThemeMode value;
  final bool busy;
  final ValueChanged<ThemeMode> onChanged;

  @override
  Widget build(BuildContext context) {
    final l10n = AppLocalizations.of(context)!;
    final items = <(ThemeMode, String)>[
      (ThemeMode.system, l10n.settingsAppearanceThemeSystem),
      (ThemeMode.light, l10n.settingsAppearanceThemeLight),
      (ThemeMode.dark, l10n.settingsAppearanceThemeDark),
    ];

    return Row(
      children: [
        for (var i = 0; i < items.length; i++) ...[
          if (i > 0) const SizedBox(width: 8),
          Expanded(
            child: _ModeVisualChip(
              mode: items[i].$1,
              label: items[i].$2,
              selected: value == items[i].$1,
              onTap: busy ? null : () => onChanged(items[i].$1),
            ),
          ),
        ],
      ],
    );
  }
}

class _ModeVisualChip extends StatelessWidget {
  const _ModeVisualChip({
    required this.mode,
    required this.label,
    required this.selected,
    required this.onTap,
  });

  final ThemeMode mode;
  final String label;
  final bool selected;
  final VoidCallback? onTap;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    final isDark = theme.brightness == Brightness.dark;
    final bg = selected
        ? Color.alphaBlend(
            scheme.primary.withValues(alpha: isDark ? 0.14 : 0.08),
            scheme.surfaceContainerHigh,
          )
        : scheme.surfaceContainerHighest.withValues(
            alpha: isDark ? 0.36 : 0.55,
          );
    final border = selected
        ? scheme.primary
        : scheme.outlineVariant.withValues(alpha: isDark ? 0.34 : 0.52);

    return Semantics(
      selected: selected,
      button: true,
      child: Material(
        color: bg,
        shape: RoundedRectangleBorder(
          borderRadius: BorderRadius.circular(12),
          side: BorderSide(color: border, width: selected ? 1.4 : 0.8),
        ),
        clipBehavior: Clip.antiAlias,
        child: InkWell(
          onTap: onTap,
          child: Padding(
            padding: const EdgeInsets.fromLTRB(6, 6, 6, 7),
            child: Column(
              mainAxisSize: MainAxisSize.min,
              children: [
                ClipRRect(
                  borderRadius: BorderRadius.circular(7),
                  child: AspectRatio(
                    aspectRatio: 16 / 10,
                    child: SvgPicture.string(
                      _chipSvg(mode, _hex(scheme.primary)),
                      fit: BoxFit.cover,
                    ),
                  ),
                ),
                const SizedBox(height: 5),
                Text(
                  label,
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                  style: theme.textTheme.labelSmall?.copyWith(
                    color: selected ? scheme.primary : scheme.onSurfaceVariant,
                    fontWeight: selected ? OperitFontWeight.bold : OperitFontWeight.medium,
                  ),
                ),
              ],
            ),
          ),
        ),
      ),
    );
  }

  String _chipSvg(ThemeMode mode, String accent) {
    if (mode == ThemeMode.light) {
      return '''
<svg viewBox="0 0 64 40" xmlns="http://www.w3.org/2000/svg">
  <rect width="64" height="40" fill="#F3F7FF"/>
  <circle cx="49" cy="11" r="8" fill="#F59E0B" fill-opacity="0.22"/>
  <circle cx="49" cy="11" r="4.5" fill="#F59E0B"/>
  <rect x="8" y="16" width="28" height="16" rx="4" fill="#FFFFFF" stroke="#CBD5E1" stroke-width="0.9"/>
  <rect x="12" y="21" width="16" height="2.6" rx="1.3" fill="$accent"/>
  <rect x="12" y="26" width="11" height="2.2" rx="1.1" fill="#94A3B8" fill-opacity="0.6"/>
</svg>''';
    }
    if (mode == ThemeMode.dark) {
      return '''
<svg viewBox="0 0 64 40" xmlns="http://www.w3.org/2000/svg">
  <rect width="64" height="40" fill="#0E1320"/>
  <circle cx="49" cy="11" r="5" fill="#93C5FD"/>
  <circle cx="51.2" cy="9.2" r="4.5" fill="#0E1320"/>
  <circle cx="38" cy="9" r="1" fill="#E2E8F0" fill-opacity="0.75"/>
  <rect x="8" y="16" width="28" height="16" rx="4" fill="#1C2436" stroke="#334155" stroke-width="0.9"/>
  <rect x="12" y="21" width="16" height="2.6" rx="1.3" fill="$accent"/>
  <rect x="12" y="26" width="11" height="2.2" rx="1.1" fill="#64748B"/>
</svg>''';
    }
    return '''
<svg viewBox="0 0 64 40" xmlns="http://www.w3.org/2000/svg">
  <defs>
    <clipPath id="half-dark"><polygon points="64,0 64,40 18,40 46,0"/></clipPath>
  </defs>
  <rect width="64" height="40" fill="#F3F7FF"/>
  <circle cx="15" cy="11" r="4.5" fill="#F59E0B"/>
  <rect x="8" y="20" width="18" height="12" rx="3" fill="#FFFFFF" stroke="#CBD5E1" stroke-width="0.8"/>
  <g clip-path="url(#half-dark)">
    <rect width="64" height="40" fill="#0E1320"/>
    <circle cx="50" cy="11" r="4.5" fill="#93C5FD"/>
    <circle cx="52" cy="9.5" r="4" fill="#0E1320"/>
    <rect x="34" y="20" width="22" height="12" rx="3" fill="#1E293B" stroke="#475569" stroke-width="0.8"/>
  </g>
  <line x1="46" y1="0" x2="18" y2="40" stroke="$accent" stroke-width="1.2" stroke-opacity="0.75"/>
</svg>''';
  }

  String _hex(Color color) {
    final rgb = color.toARGB32() & 0x00FFFFFF;
    return '#${rgb.toRadixString(16).padLeft(6, '0').toUpperCase()}';
  }
}

/// Poster-style gallery card for saved themes that are ready to apply with one tap.
class ThemeGalleryPosterCard extends StatelessWidget {
  const ThemeGalleryPosterCard({
    super.key,
    required this.config,
    required this.assets,
    required this.busy,
    required this.onApply,
    required this.onEdit,
    required this.onPreview,
    required this.onRename,
    required this.onDuplicate,
    required this.onDelete,
  });

  final core.CoreDataPreferencesThemeConfigManagerThemeConfig config;
  final ThemeAssetStore assets;
  final bool busy;
  final VoidCallback onApply;
  final VoidCallback onEdit;
  final VoidCallback onPreview;
  final VoidCallback onRename;
  final VoidCallback onDuplicate;
  final VoidCallback? onDelete;

  @override
  Widget build(BuildContext context) {
    final l10n = AppLocalizations.of(context)!;
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    final isDark = theme.brightness == Brightness.dark;
    final snapshot = ThemePreferenceSnapshot.fromJson(config.snapshot);
    final modeLabel = switch (snapshot.themeMode) {
      ThemeMode.light => l10n.settingsAppearanceThemeLight,
      ThemeMode.dark => l10n.settingsAppearanceThemeDark,
      ThemeMode.system => l10n.settingsAppearanceThemeSystem,
    };
    final borderColor = scheme.outlineVariant.withValues(
      alpha: isDark ? 0.38 : 0.60,
    );

    return Semantics(
      selected: false,
      container: true,
      child: Material(
        color: scheme.surfaceContainerLow,
        shape: RoundedRectangleBorder(
          borderRadius: BorderRadius.circular(16),
          side: BorderSide(color: borderColor, width: 1),
        ),
        clipBehavior: Clip.antiAlias,
        child: InkWell(
          key: ValueKey('theme-apply:${config.id}'),
          onTap: busy ? null : onApply,
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              AspectRatio(
                aspectRatio: 16 / 10,
                child: DecoratedBox(
                  decoration: BoxDecoration(
                    border: Border(
                      bottom: BorderSide(color: borderColor, width: 0.8),
                    ),
                  ),
                  child: Stack(
                    fit: StackFit.expand,
                    children: [
                      ThemeAppearancePreview(
                        key: ValueKey('theme-thumbnail:${config.id}'),
                        snapshot: snapshot,
                        assets: assets,
                      ),
                      Positioned(
                        top: 8,
                        right: 8,
                        child: Tooltip(
                          message: l10n.settingsAppearanceLivePreviewTitle,
                          child: Material(
                            color:
                                (isDark
                                        ? const Color(0xFF0F1219)
                                        : Colors.white)
                                    .withValues(alpha: 0.72),
                            shape: RoundedRectangleBorder(
                              borderRadius: BorderRadius.circular(8),
                              side: BorderSide(color: borderColor, width: 0.7),
                            ),
                            clipBehavior: Clip.antiAlias,
                            child: InkWell(
                              key: ValueKey('theme-preview:${config.id}'),
                              onTap: busy ? null : onPreview,
                              child: Padding(
                                padding: const EdgeInsets.all(6),
                                child: Icon(
                                  Icons.open_in_full_rounded,
                                  size: 14,
                                  color: scheme.onSurface,
                                ),
                              ),
                            ),
                          ),
                        ),
                      ),
                    ],
                  ),
                ),
              ),
              Padding(
                padding: const EdgeInsets.fromLTRB(12, 10, 6, 10),
                child: Row(
                  children: [
                    Expanded(
                      child: Column(
                        crossAxisAlignment: CrossAxisAlignment.start,
                        children: [
                          Text(
                            config.name,
                            maxLines: 1,
                            overflow: TextOverflow.ellipsis,
                            style: theme.textTheme.titleSmall?.copyWith(
                              fontWeight: OperitFontWeight.bold,
                            ),
                          ),
                          const SizedBox(height: 2),
                          Text(
                            modeLabel,
                            maxLines: 1,
                            overflow: TextOverflow.ellipsis,
                            style: theme.textTheme.bodySmall?.copyWith(
                              color: scheme.onSurfaceVariant,
                            ),
                          ),
                        ],
                      ),
                    ),
                    IconButton(
                      key: ValueKey('theme-edit:${config.id}'),
                      tooltip: l10n.edit,
                      visualDensity: VisualDensity.compact,
                      onPressed: busy ? null : onEdit,
                      icon: Icon(
                        Icons.edit_outlined,
                        size: 18,
                        color: scheme.onSurfaceVariant,
                      ),
                    ),
                    PopupMenuButton<String>(
                      key: ValueKey('theme-menu:${config.id}'),
                      enabled: !busy,
                      tooltip: l10n.settingsAppearanceThemeMore,
                      icon: Icon(
                        Icons.more_vert,
                        size: 18,
                        color: scheme.onSurfaceVariant,
                      ),
                      itemBuilder: (_) => [
                        PopupMenuItem(
                          value: 'preview',
                          child: Text(l10n.settingsAppearanceLivePreviewTitle),
                        ),
                        PopupMenuItem(
                          value: 'rename',
                          child: Text(l10n.settingsAppearanceThemeConfigRename),
                        ),
                        PopupMenuItem(
                          value: 'duplicate',
                          child: Text(l10n.settingsAppearanceThemeDuplicate),
                        ),
                        PopupMenuItem(
                          value: 'delete',
                          enabled: onDelete != null,
                          child: Text(
                            l10n.delete,
                            style: TextStyle(
                              color: onDelete == null
                                  ? scheme.onSurface.withValues(alpha: 0.38)
                                  : scheme.error,
                            ),
                          ),
                        ),
                      ],
                      onSelected: (action) {
                        switch (action) {
                          case 'preview':
                            onPreview();
                          case 'rename':
                            onRename();
                          case 'duplicate':
                            onDuplicate();
                          case 'delete':
                            onDelete?.call();
                        }
                      },
                    ),
                  ],
                ),
              ),
            ],
          ),
        ),
      ),
    );
  }
}

/// Dashed gallery frame inviting users to create a new theme from presets or templates.
class ThemeCreateCanvasCard extends StatelessWidget {
  const ThemeCreateCanvasCard({
    super.key,
    required this.title,
    required this.subtitle,
    required this.busy,
    required this.onTap,
  });

  final String title;
  final String subtitle;
  final bool busy;
  final VoidCallback onTap;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    final isDark = theme.brightness == Brightness.dark;
    final fillColor = scheme.surfaceContainerLow.withValues(
      alpha: isDark ? 0.52 : 0.72,
    );
    final dashColor = scheme.outlineVariant.withValues(
      alpha: isDark ? 0.65 : 0.85,
    );

    return CustomPaint(
      painter: _DashedRoundedRectPainter(
        color: dashColor,
        radius: 16,
        strokeWidth: 1.3,
      ),
      child: Material(
        color: fillColor,
        borderRadius: BorderRadius.circular(16),
        clipBehavior: Clip.antiAlias,
        child: InkWell(
          onTap: busy ? null : onTap,
          child: Padding(
            padding: const EdgeInsets.symmetric(horizontal: 16, vertical: 20),
            child: Column(
              mainAxisAlignment: MainAxisAlignment.center,
              children: [
                Container(
                  width: 40,
                  height: 40,
                  decoration: BoxDecoration(
                    color: scheme.primary.withValues(
                      alpha: isDark ? 0.16 : 0.11,
                    ),
                    shape: BoxShape.circle,
                  ),
                  child: Icon(
                    Icons.add_rounded,
                    size: 22,
                    color: scheme.primary,
                  ),
                ),
                const SizedBox(height: 10),
                Text(
                  title,
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                  style: theme.textTheme.titleSmall?.copyWith(
                    fontWeight: OperitFontWeight.bold,
                  ),
                ),
                const SizedBox(height: 4),
                Text(
                  subtitle,
                  maxLines: 2,
                  overflow: TextOverflow.ellipsis,
                  textAlign: TextAlign.center,
                  style: theme.textTheme.bodySmall?.copyWith(
                    color: scheme.onSurfaceVariant,
                  ),
                ),
              ],
            ),
          ),
        ),
      ),
    );
  }
}

/// First-class shelf surfacing installed ToolPkg theme packs and direct .toolpkg import.
class ThemePluginShelfSection extends StatelessWidget {
  const ThemePluginShelfSection({
    super.key,
    required this.templates,
    required this.thumbnails,
    required this.busy,
    required this.onImportToolPkg,
    required this.onOpenMarket,
    this.onOpenStudio,
    required this.onApplyTemplate,
    required this.onPreviewTemplate,
  });

  final List<ThemeTemplateSource> templates;
  final Map<String, ThemeTemplateThumbnail> thumbnails;
  final bool busy;
  final VoidCallback onImportToolPkg;
  final VoidCallback? onOpenMarket;
  final VoidCallback? onOpenStudio;
  final ValueChanged<ThemeTemplateSource> onApplyTemplate;
  final ValueChanged<ThemeTemplateSource> onPreviewTemplate;

  @override
  Widget build(BuildContext context) {
    final l10n = AppLocalizations.of(context)!;
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    final isDark = theme.brightness == Brightness.dark;
    final isEnglish = Localizations.localeOf(context).languageCode == 'en';
    final sectionTitle = isEnglish ? 'Plugin Theme Packs' : '插件主题包';
    final importLabel = isEnglish ? 'Import .toolpkg' : '导入 .toolpkg';
    final marketLabel = isEnglish ? 'Explore Market' : '发现更多主题';
    final studioLabel = isEnglish ? 'Theme Studio ↗' : '主题工坊 ↗';
    final satin = ThemeSatinPalette.of(theme);

    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Wrap(
          spacing: 10,
          runSpacing: 8,
          alignment: WrapAlignment.spaceBetween,
          crossAxisAlignment: WrapCrossAlignment.center,
          children: [
            Row(
              children: [
                Expanded(
                  child: Text(
                    sectionTitle,
                    style: theme.textTheme.titleSmall?.copyWith(
                      color: scheme.onSurfaceVariant,
                      fontWeight: OperitFontWeight.bold,
                    ),
                  ),
                ),
                if (templates.isNotEmpty) ...[
                  const SizedBox(width: 8),
                  Container(
                    padding: const EdgeInsets.symmetric(
                      horizontal: 7,
                      vertical: 2,
                    ),
                    decoration: BoxDecoration(
                      color: scheme.surfaceContainerHighest.withValues(
                        alpha: 0.65,
                      ),
                      borderRadius: BorderRadius.circular(999),
                    ),
                    child: Text(
                      '${templates.length}',
                      style: theme.textTheme.labelSmall?.copyWith(
                        color: scheme.onSurfaceVariant,
                        fontWeight: OperitFontWeight.medium,
                      ),
                    ),
                  ),
                ],
              ],
            ),
            DecoratedBox(
              decoration: BoxDecoration(
                color: satin.trackFill,
                borderRadius: BorderRadius.circular(12),
                border: Border.all(color: satin.trackBorder, width: 0.9),
              ),
              child: Padding(
                padding: const EdgeInsets.all(3.5),
                child: Wrap(
                  spacing: 4,
                  runSpacing: 4,
                  children: [
                    _UnifiedSecondaryAction(
                      key: const ValueKey('theme-import-toolpkg'),
                      icon: Icons.file_open_outlined,
                      label: importLabel,
                      tooltip: importLabel,
                      fillColor: satin.secondaryFill,
                      borderColor: satin.secondaryBorder,
                      height: 31,
                      radius: 8.5,
                      onTap: busy ? null : onImportToolPkg,
                    ),
                    if (onOpenMarket != null)
                      _UnifiedSecondaryAction(
                        key: const ValueKey('theme-open-market'),
                        icon: Icons.storefront_outlined,
                        label: marketLabel,
                        tooltip: marketLabel,
                        fillColor: satin.primaryFill,
                        borderColor: satin.primaryBorder,
                        iconColor: scheme.primary,
                        labelColor: satin.primaryLabelColor,
                        height: 31,
                        radius: 8.5,
                        onTap: busy ? null : onOpenMarket,
                      ),
                    if (onOpenStudio != null)
                      _UnifiedSecondaryAction(
                        key: const ValueKey('theme-open-web-studio'),
                        icon: Icons.auto_awesome_outlined,
                        label: studioLabel,
                        tooltip: operitThemeStudioUri.toString(),
                        fillColor: satin.secondaryFill,
                        borderColor: scheme.primary.withValues(alpha: 0.28),
                        iconColor: scheme.primary,
                        labelColor: scheme.onSurface,
                        height: 31,
                        radius: 8.5,
                        onTap: busy ? null : onOpenStudio,
                      ),
                  ],
                ),
              ),
            ),
          ],
        ),
        const SizedBox(height: 12),
        if (templates.isEmpty)
          Material(
            color: scheme.surfaceContainerLow.withValues(
              alpha: isDark ? 0.55 : 0.78,
            ),
            shape: RoundedRectangleBorder(
              borderRadius: BorderRadius.circular(14),
              side: BorderSide(
                color: scheme.outlineVariant.withValues(
                  alpha: isDark ? 0.35 : 0.55,
                ),
              ),
            ),
            child: Padding(
              padding: const EdgeInsets.all(14),
              child: Row(
                children: [
                  Container(
                    width: 36,
                    height: 36,
                    decoration: BoxDecoration(
                      color: scheme.primary.withValues(
                        alpha: isDark ? 0.14 : 0.10,
                      ),
                      borderRadius: BorderRadius.circular(10),
                    ),
                    child: Icon(
                      Icons.extension_outlined,
                      size: 19,
                      color: scheme.primary,
                    ),
                  ),
                  const SizedBox(width: 12),
                  Expanded(
                    child: Column(
                      crossAxisAlignment: CrossAxisAlignment.start,
                      children: [
                        Text(
                          isEnglish
                              ? 'No plugin theme packs installed'
                              : '暂未安装插件主题包',
                          style: theme.textTheme.bodyMedium?.copyWith(
                            fontWeight: OperitFontWeight.medium,
                          ),
                        ),
                        const SizedBox(height: 2),
                        Text(
                          l10n.settingsAppearanceThemeConfigSourceHint,
                          style: theme.textTheme.bodySmall?.copyWith(
                            color: scheme.onSurfaceVariant,
                          ),
                        ),
                      ],
                    ),
                  ),
                ],
              ),
            ),
          )
        else
          LayoutBuilder(
            builder: (context, constraints) {
              final columns = constraints.maxWidth >= 680 ? 2 : 1;
              final spacing = 12.0;
              final cardWidth =
                  (constraints.maxWidth - spacing * (columns - 1)) / columns;
              return Wrap(
                spacing: spacing,
                runSpacing: spacing,
                children: [
                  for (final template in templates)
                    SizedBox(
                      width: cardWidth,
                      child: _PluginTemplateCard(
                        key: ValueKey(
                          'theme-plugin-template:${template.packageName}:${template.templateId}',
                        ),
                        template: template,
                        thumbnail:
                            thumbnails['${template.packageName}:${template.templateId}'],
                        busy: busy,
                        isEnglish: isEnglish,
                        onApply: () => onApplyTemplate(template),
                        onPreview: () => onPreviewTemplate(template),
                      ),
                    ),
                ],
              );
            },
          ),
      ],
    );
  }
}

class _PluginTemplateCard extends StatelessWidget {
  const _PluginTemplateCard({
    super.key,
    required this.template,
    required this.thumbnail,
    required this.busy,
    required this.isEnglish,
    required this.onApply,
    required this.onPreview,
  });

  final ThemeTemplateSource template;
  final ThemeTemplateThumbnail? thumbnail;
  final bool busy;
  final bool isEnglish;
  final VoidCallback onApply;
  final VoidCallback onPreview;

  @override
  Widget build(BuildContext context) {
    final l10n = AppLocalizations.of(context)!;
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    final isDark = theme.brightness == Brightness.dark;
    final borderColor = scheme.outlineVariant.withValues(
      alpha: isDark ? 0.38 : 0.60,
    );
    final displayTitle = template.templateName.isNotEmpty
        ? template.templateName
        : template.label;
    final sourcePackage = template.packageDisplayName.isNotEmpty
        ? template.packageDisplayName
        : template.packageName;
    final applyLabel = isEnglish ? 'Create & Use' : '创建并启用';
    final previewBytes = thumbnail?.previewPng;
    final previewSnapshot = thumbnail?.snapshot;
    final satin = ThemeSatinPalette.of(theme);

    return Material(
      color: scheme.surfaceContainerLow,
      shape: RoundedRectangleBorder(
        borderRadius: BorderRadius.circular(14),
        side: BorderSide(color: borderColor),
      ),
      clipBehavior: Clip.antiAlias,
      child: Padding(
        padding: const EdgeInsets.all(10),
        child: LayoutBuilder(
          builder: (context, constraints) {
            final compact = constraints.maxWidth < 260;
            final cover = ClipRRect(
              borderRadius: BorderRadius.circular(9),
              child: Container(
                width: compact ? double.infinity : 124,
                decoration: BoxDecoration(
                  color: scheme.surfaceContainerHighest.withValues(alpha: 0.5),
                  border: Border.all(color: borderColor, width: 0.7),
                  borderRadius: BorderRadius.circular(9),
                ),
                child: AspectRatio(
                  aspectRatio: 16 / 10,
                  child: previewBytes != null
                      ? Image.memory(previewBytes, fit: BoxFit.cover)
                      : previewSnapshot != null
                      ? ThemeAppearancePreview(snapshot: previewSnapshot)
                      : Center(
                          child: Icon(
                            Icons.extension_outlined,
                            size: 22,
                            color: scheme.primary,
                          ),
                        ),
                ),
              ),
            );
            final details = Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                Text(
                  displayTitle,
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                  style: theme.textTheme.titleSmall?.copyWith(
                    fontWeight: OperitFontWeight.bold,
                  ),
                ),
                const SizedBox(height: 2),
                Text(
                  sourcePackage,
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                  style: theme.textTheme.bodySmall?.copyWith(
                    color: scheme.onSurfaceVariant,
                  ),
                ),
                const SizedBox(height: 8),
                Wrap(
                  spacing: 6,
                  runSpacing: 6,
                  children: [
                    _UnifiedSecondaryAction(
                      key: ValueKey(
                        'theme-plugin-apply:${template.packageName}:${template.templateId}',
                      ),
                      icon: Icons.add_task_rounded,
                      label: applyLabel,
                      tooltip: applyLabel,
                      fillColor: satin.primaryFill,
                      borderColor: satin.primaryBorder,
                      iconColor: scheme.primary,
                      labelColor: satin.primaryLabelColor,
                      height: 30,
                      radius: 8.5,
                      onTap: busy ? null : onApply,
                    ),
                    _UnifiedSecondaryAction(
                      key: ValueKey(
                        'theme-plugin-preview:${template.packageName}:${template.templateId}',
                      ),
                      icon: Icons.open_in_full_rounded,
                      label: l10n.settingsAppearanceLivePreviewTitle,
                      tooltip: l10n.settingsAppearanceLivePreviewTitle,
                      fillColor: satin.secondaryFill,
                      borderColor: satin.secondaryBorder,
                      height: 30,
                      radius: 8.5,
                      onTap: busy ? null : onPreview,
                    ),
                  ],
                ),
              ],
            );
            if (compact) {
              return Column(
                crossAxisAlignment: CrossAxisAlignment.stretch,
                children: [cover, const SizedBox(height: 10), details],
              );
            }
            return Row(
              children: [
                cover,
                const SizedBox(width: 12),
                Expanded(child: details),
              ],
            );
          },
        ),
      ),
    );
  }
}

class _DashedRoundedRectPainter extends CustomPainter {
  const _DashedRoundedRectPainter({
    required this.color,
    required this.radius,
    required this.strokeWidth,
  });

  final Color color;
  final double radius;
  final double strokeWidth;

  @override
  void paint(Canvas canvas, Size size) {
    final rect = Offset.zero & size;
    final rrect = RRect.fromRectAndRadius(
      rect.deflate(strokeWidth / 2),
      Radius.circular(radius),
    );
    final path = Path()..addRRect(rrect);
    final paint = Paint()
      ..color = color
      ..style = PaintingStyle.stroke
      ..strokeWidth = strokeWidth;
    const dashLength = 6.0;
    const gapLength = 4.0;
    for (final metric in path.computeMetrics()) {
      var distance = 0.0;
      while (distance < metric.length) {
        final next = (distance + dashLength).clamp(0.0, metric.length);
        canvas.drawPath(metric.extractPath(distance, next), paint);
        distance += dashLength + gapLength;
      }
    }
  }

  @override
  bool shouldRepaint(covariant _DashedRoundedRectPainter oldDelegate) {
    return color != oldDelegate.color ||
        radius != oldDelegate.radius ||
        strokeWidth != oldDelegate.strokeWidth;
  }
}
