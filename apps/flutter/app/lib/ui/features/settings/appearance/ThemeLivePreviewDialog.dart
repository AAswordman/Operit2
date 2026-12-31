// ignore_for_file: file_names

import 'package:flutter/material.dart';
import 'package:operit_ui/operit_ui.dart';

import 'package:operit2/l10n/AppLocalization.dart';
import '../../../common/components/OperitDialog.dart';
import '../../../common/OperitLogoMark.dart';
import '../../../main/components/TopBarTitleText.dart';
import '../../../theme/OperitTheme.dart';
import 'ChatAppearancePreview.dart';

/// Interactive live window showcase for inspecting a saved theme or template
/// across light/dark modes and desktop/phone viewports before applying it.
class ThemeLivePreviewDialog extends StatefulWidget {
  const ThemeLivePreviewDialog({
    super.key,
    required this.title,
    required this.snapshot,
    this.assets,
    this.visual,
    this.isActive = false,
    this.applyLabel,
  });

  final String title;
  final ThemePreferenceSnapshot snapshot;
  final ThemeAssetResolver? assets;
  final PreparedThemeVisual? visual;
  final bool isActive;
  final String? applyLabel;

  static Future<bool?> show(
    BuildContext context, {
    required String title,
    required ThemePreferenceSnapshot snapshot,
    ThemeAssetResolver? assets,
    PreparedThemeVisual? visual,
    bool isActive = false,
    String? applyLabel,
  }) {
    return showOperitDialog<bool>(
      context: context,
      builder: (context) => ThemeLivePreviewDialog(
        title: title,
        snapshot: snapshot,
        assets: assets,
        visual: visual,
        isActive: isActive,
        applyLabel: applyLabel,
      ),
    );
  }

  @override
  State<ThemeLivePreviewDialog> createState() => _ThemeLivePreviewDialogState();
}

class _ThemeLivePreviewDialogState extends State<ThemeLivePreviewDialog> {
  ThemeMode? _overrideThemeMode;
  bool _phoneViewport = false;

  ThemePreferenceSnapshot get _effectiveSnapshot {
    final override = _overrideThemeMode;
    if (override == null || override == widget.snapshot.themeMode) {
      return widget.snapshot;
    }
    return ThemePreferenceSnapshot.fromJson(<String, Object?>{
      ...widget.snapshot.toJson(),
      'themeMode': override.name,
    });
  }

  @override
  Widget build(BuildContext context) {
    final l10n = context.l10n;

    final effectiveMode = _overrideThemeMode ?? widget.snapshot.themeMode;

    return OperitDialogScaffold(
      title: widget.title,
      maxWidth: 860,
      maxHeight: 620,
      contentPadding: const EdgeInsets.fromLTRB(20, 4, 20, 20),
      showCloseButton: true,
      titleActions: widget.isActive
          ? const <Widget>[]
          : <Widget>[
              FilledButton(
                key: const ValueKey('theme-preview-dialog-apply'),
                style: FilledButton.styleFrom(
                  padding: const EdgeInsets.symmetric(
                    horizontal: 14,
                    vertical: 8,
                  ),
                  minimumSize: const Size(0, 34),
                ),
                onPressed: () => Navigator.pop(context, true),
                child: Text(
                  widget.applyLabel ?? l10n.settingsAppearanceThemeApply,
                ),
              ),
              const SizedBox(width: 4),
            ],
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          _ShowcaseControlStrip(
            savedMode: widget.snapshot.themeMode,
            effectiveMode: effectiveMode,
            phoneViewport: _phoneViewport,
            isActive: widget.isActive,

            onModeSelected: (mode) => setState(() {
              _overrideThemeMode = mode == widget.snapshot.themeMode
                  ? null
                  : mode;
            }),
            onViewportChanged: (phone) =>
                setState(() => _phoneViewport = phone),
          ),
          const SizedBox(height: 12),
          Expanded(
            child: OperitThemePreview(
              snapshot: _effectiveSnapshot,
              visual: widget.visual,
              assets: widget.assets,
              child: ThemePreviewWindowFrame(
                phoneViewport: _phoneViewport,
                title: widget.title,
              ),
            ),
          ),
        ],
      ),
    );
  }
}

class _ShowcaseControlStrip extends StatelessWidget {
  const _ShowcaseControlStrip({
    required this.savedMode,
    required this.effectiveMode,
    required this.phoneViewport,
    required this.isActive,

    required this.onModeSelected,
    required this.onViewportChanged,
  });

  final ThemeMode savedMode;
  final ThemeMode effectiveMode;
  final bool phoneViewport;
  final bool isActive;

  final ValueChanged<ThemeMode> onModeSelected;
  final ValueChanged<bool> onViewportChanged;

  @override
  Widget build(BuildContext context) {
    final l10n = context.l10n;
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    final isDark = theme.brightness == Brightness.dark;
    final desktopLabel = context.l10n.uiThemeLivePreviewDialogBuild;
    final phoneLabel = context.l10n.uiThemeLivePreviewDialogBuild2;

    return Wrap(
      spacing: 10,
      runSpacing: 8,
      alignment: WrapAlignment.spaceBetween,
      crossAxisAlignment: WrapCrossAlignment.center,
      children: [
        Wrap(
          spacing: 8,
          runSpacing: 6,
          crossAxisAlignment: WrapCrossAlignment.center,
          children: [
            if (isActive)
              Container(
                padding: const EdgeInsets.symmetric(horizontal: 8, vertical: 4),
                decoration: ShapeDecoration(
                  color: scheme.primary.withValues(alpha: isDark ? 0.16 : 0.11),
                  shape: StadiumBorder(
                    side: BorderSide(
                      color: scheme.primary.withValues(alpha: 0.30),
                      width: 0.8,
                    ),
                  ),
                ),
                child: Row(
                  mainAxisSize: MainAxisSize.min,
                  children: [
                    Container(
                      width: 6,
                      height: 6,
                      decoration: BoxDecoration(
                        color: scheme.primary,
                        shape: BoxShape.circle,
                      ),
                    ),
                    const SizedBox(width: 5),
                    Text(
                      l10n.settingsAppearanceThemeActive,
                      style: theme.textTheme.labelSmall?.copyWith(
                        color: scheme.primary,
                        fontWeight: OperitFontWeight.medium,
                      ),
                    ),
                  ],
                ),
              ),
            ThemeShowcaseSegmentedGroup<ThemeMode>(
              value: effectiveMode,
              onChanged: onModeSelected,
              items: [
                if (savedMode == ThemeMode.system)
                  (
                    value: ThemeMode.system,
                    icon: Icons.brightness_auto_outlined,
                    label: l10n.settingsAppearanceThemeSystem,
                  ),
                (
                  value: ThemeMode.light,
                  icon: Icons.light_mode_outlined,
                  label: l10n.settingsAppearanceThemeLight,
                ),
                (
                  value: ThemeMode.dark,
                  icon: Icons.dark_mode_outlined,
                  label: l10n.settingsAppearanceThemeDark,
                ),
              ],
            ),
          ],
        ),
        LayoutBuilder(
          builder: (context, constraints) {
            if (constraints.maxWidth < 460) {
              return const SizedBox.shrink();
            }
            return ThemeShowcaseSegmentedGroup<bool>(
              value: phoneViewport,
              onChanged: onViewportChanged,
              items: [
                (
                  value: false,
                  icon: Icons.desktop_windows_outlined,
                  label: desktopLabel,
                ),
                (
                  value: true,
                  icon: Icons.smartphone_outlined,
                  label: phoneLabel,
                ),
              ],
            );
          },
        ),
      ],
    );
  }
}

class ThemeShowcaseSegmentedGroup<T> extends StatelessWidget {
  const ThemeShowcaseSegmentedGroup({
    super.key,
    required this.value,
    required this.items,
    required this.onChanged,
  });

  final T value;
  final List<({T value, IconData icon, String label})> items;
  final ValueChanged<T> onChanged;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    final isDark = theme.brightness == Brightness.dark;
    final trackColor = isDark
        ? scheme.surfaceContainerLowest
        : scheme.surfaceContainerHighest.withValues(alpha: 0.55);
    final borderColor = scheme.outlineVariant.withValues(
      alpha: isDark ? 0.34 : 0.50,
    );

    return DecoratedBox(
      decoration: BoxDecoration(
        color: trackColor,
        borderRadius: BorderRadius.circular(10),
        border: Border.all(color: borderColor, width: 0.8),
      ),
      child: Padding(
        padding: const EdgeInsets.all(2.5),
        child: Row(
          mainAxisSize: MainAxisSize.min,
          children: [
            for (final item in items) ...[
              _ShowcaseSegmentPill(
                icon: item.icon,
                label: item.label,
                selected: item.value == value,
                onTap: () => onChanged(item.value),
              ),
            ],
          ],
        ),
      ),
    );
  }
}

class _ShowcaseSegmentPill extends StatelessWidget {
  const _ShowcaseSegmentPill({
    required this.icon,
    required this.label,
    required this.selected,
    required this.onTap,
  });

  final IconData icon;
  final String label;
  final bool selected;
  final VoidCallback onTap;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    final isDark = theme.brightness == Brightness.dark;
    final fill = selected
        ? (isDark ? scheme.surfaceContainerHigh : scheme.surface)
        : Colors.transparent;
    final border = selected
        ? scheme.outlineVariant.withValues(alpha: isDark ? 0.35 : 0.45)
        : Colors.transparent;

    return Material(
      color: fill,
      shape: RoundedRectangleBorder(
        borderRadius: BorderRadius.circular(7.5),
        side: BorderSide(color: border, width: 0.8),
      ),
      clipBehavior: Clip.antiAlias,
      child: InkWell(
        onTap: onTap,
        child: Padding(
          padding: const EdgeInsets.symmetric(horizontal: 9, vertical: 5),
          child: Row(
            mainAxisSize: MainAxisSize.min,
            children: [
              Icon(
                icon,
                size: 14,
                color: selected ? scheme.primary : scheme.onSurfaceVariant,
              ),
              const SizedBox(width: 4),
              Text(
                label,
                style: theme.textTheme.labelSmall?.copyWith(
                  color: selected ? scheme.onSurface : scheme.onSurfaceVariant,
                  fontWeight: OperitFontWeight.medium,
                ),
              ),
            ],
          ),
        ),
      ),
    );
  }
}

class ThemePreviewWindowFrame extends StatelessWidget {
  const ThemePreviewWindowFrame({
    super.key,
    required this.phoneViewport,
    required this.title,
    this.desktopBreakpoint = 520,
    this.desktopSidebarWidth = 158,
    this.brightnessOverride,
    this.showRichSamples = false,
    this.showSidebarDrawerOverlay = false,
    this.onTapSidebar,
    this.onTapTopBar,
    this.onTapBackground,
    this.onTapUserMessage,
    this.onTapAiMessage,
    this.onTapInput,
  });

  final bool phoneViewport;
  final String title;
  final double desktopBreakpoint;
  final double desktopSidebarWidth;
  final Brightness? brightnessOverride;
  final bool showRichSamples;
  final bool showSidebarDrawerOverlay;
  final VoidCallback? onTapSidebar;
  final VoidCallback? onTapTopBar;
  final VoidCallback? onTapBackground;
  final VoidCallback? onTapUserMessage;
  final VoidCallback? onTapAiMessage;
  final VoidCallback? onTapInput;

  Widget _wrapClickable(VoidCallback? onTap, Widget child) {
    if (onTap == null) return child;
    return MouseRegion(
      cursor: SystemMouseCursors.click,
      child: GestureDetector(
        behavior: HitTestBehavior.opaque,
        onTap: onTap,
        child: child,
      ),
    );
  }

  @override
  Widget build(BuildContext context) {
    final snapshot = OperitTheme.of(context).themePreferenceSnapshot;
    if (brightnessOverride == null) {
      return _buildScoped(context, snapshot);
    }
    if (snapshot.usesMiuixEngine) {
      final scheme = operitColorScheme(brightnessOverride!, snapshot);
      final font = operitThemeFontFamily(snapshot);
      final fallback = operitThemeFontFamilyFallback(snapshot);
      return OperitMiuixTheme(
        colorScheme: scheme,
        themePreferenceSnapshot: snapshot,
        fontFamily: font,
        fontFamilyFallback: fallback,
        child: Theme(
          data: buildOperitMiuixCompatibilityThemeData(
            scheme,
            snapshot,
            fontFamily: font,
            fontFamilyFallback: fallback,
          ),
          child: Builder(builder: (context) => _buildScoped(context, snapshot)),
        ),
      );
    }
    final overrideTheme = buildOperitThemeData(
      operitColorScheme(brightnessOverride!, snapshot),
      snapshot,
      fontFamily: operitThemeFontFamily(snapshot),
      fontFamilyFallback: operitThemeFontFamilyFallback(snapshot),
    );
    return Theme(
      data: overrideTheme,
      child: Builder(
        builder: (themedContext) => _buildScoped(themedContext, snapshot),
      ),
    );
  }

  Widget _buildScoped(BuildContext context, ThemePreferenceSnapshot snapshot) {
    final scheme = Theme.of(context).colorScheme;
    final isDark = Theme.of(context).brightness == Brightness.dark;
    final backgroundVisible =
        snapshot.useBackgroundImage &&
        snapshot.backgroundImageUri != null &&
        snapshot.backgroundImageUri!.isNotEmpty;
    final topBarColor =
        snapshot.surfaceStyleFor(ThemeSurfaceRegion.topBar) ==
                ThemeSurfaceStyle.normal &&
            backgroundVisible
        ? Colors.transparent
        : scheme.surface;
    final frameBorder = scheme.outlineVariant.withValues(
      alpha: isDark ? 0.42 : 0.62,
    );

    return LayoutBuilder(
      builder: (context, constraints) {
        final usePhone =
            phoneViewport || constraints.maxWidth < desktopBreakpoint;
        final topBar = _wrapClickable(
          onTapTopBar,
          ThemeTopBarChrome(
            title: TopBarTitleText(
              primaryText: title,
              contentColor: scheme.onSurface,
            ),
            navigationIcon: usePhone ? Icons.segment : null,
            flipNavigationIcon: usePhone,
            onNavigationPressed: usePhone ? onTapSidebar : null,
            contentColor: topBarColor,
            surfaceStyle: snapshot.surfaceStyleFor(ThemeSurfaceRegion.topBar),
            contentForeground: scheme.onSurface,
            actions: [
              ThemeWorkspaceTopBarButton(
                tooltip: context.l10n.workspaceOpenPanel,
                open: false,
                hasBoundWorkspace: false,
                onPressed: () {},
              ),
            ],
          ),
        );
        final chatArea = Column(
          children: [
            topBar,
            Expanded(
              child: ChatAppearancePreview(
                showInputPreview: true,
                fillHeight: true,
                showRichSamples: showRichSamples,
                onTapBackground: onTapBackground,
                onTapUserMessage: onTapUserMessage,
                onTapAiMessage: onTapAiMessage,
                onTapInput: onTapInput,
              ),
            ),
          ],
        );

        final framed = usePhone
            ? Center(
                child: ConstrainedBox(
                  constraints: const BoxConstraints(maxWidth: 360),
                  child: Container(
                    decoration: BoxDecoration(
                      color: scheme.surface,
                      borderRadius: BorderRadius.circular(20),
                      border: Border.all(color: frameBorder, width: 1.2),
                      boxShadow: [
                        BoxShadow(
                          color: Colors.black.withValues(
                            alpha: isDark ? 0.36 : 0.10,
                          ),
                          blurRadius: 18,
                          offset: const Offset(0, 8),
                        ),
                      ],
                    ),
                    clipBehavior: Clip.antiAlias,
                    child: Stack(
                      children: [
                        chatArea,
                        if (showSidebarDrawerOverlay) ...[
                          Positioned.fill(
                            child: GestureDetector(
                              onTap: onTapBackground ?? onTapSidebar,
                              child: ColoredBox(
                                color: Colors.black.withValues(alpha: 0.34),
                              ),
                            ),
                          ),
                          Positioned(
                            left: 0,
                            top: 0,
                            bottom: 0,
                            child: _wrapClickable(
                              onTapSidebar,
                              _MiniDesktopSidebar(
                                snapshot: snapshot,
                                title: title,
                                width: desktopSidebarWidth,
                              ),
                            ),
                          ),
                        ],
                      ],
                    ),
                  ),
                ),
              )
            : Container(
                decoration: BoxDecoration(
                  color: scheme.surface,
                  borderRadius: BorderRadius.circular(16),
                  border: Border.all(color: frameBorder, width: 1),
                  boxShadow: [
                    BoxShadow(
                      color: Colors.black.withValues(
                        alpha: isDark ? 0.28 : 0.08,
                      ),
                      blurRadius: 14,
                      offset: const Offset(0, 6),
                    ),
                  ],
                ),
                clipBehavior: Clip.antiAlias,
                child: Row(
                  children: [
                    _wrapClickable(
                      onTapSidebar,
                      _MiniDesktopSidebar(
                        snapshot: snapshot,
                        title: title,
                        width: desktopSidebarWidth,
                      ),
                    ),
                    Expanded(child: chatArea),
                  ],
                ),
              );

        return framed;
      },
    );
  }
}

class _MiniDesktopSidebar extends StatelessWidget {
  const _MiniDesktopSidebar({
    required this.snapshot,
    required this.title,
    required this.width,
  });

  final ThemePreferenceSnapshot snapshot;
  final String title;
  final double width;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    final isDark = theme.brightness == Brightness.dark;
    final dividerColor = scheme.outlineVariant.withValues(
      alpha: isDark ? 0.26 : 0.42,
    );
    final sidebarColor = snapshot.sidebarBackgroundColor != null
        ? Color(snapshot.sidebarBackgroundColor!)
        : scheme.surfaceContainerLow;

    return SizedBox(
      width: width,
      height: double.infinity,
      child: ThemeDesktopSidebarSurface(
        color: sidebarColor,
        snapshot: snapshot,
        child: DecoratedBox(
          decoration: BoxDecoration(
            border: Border(right: BorderSide(color: dividerColor)),
          ),
          child: Padding(
            padding: const EdgeInsets.fromLTRB(12, 14, 12, 12),
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: [
                Row(
                  children: [
                    OperitLogoMark(size: 20, color: scheme.primary),
                    const SizedBox(width: 8),
                    Expanded(
                      child: Text(
                        'Operit',
                        maxLines: 1,
                        overflow: TextOverflow.ellipsis,
                        style: theme.textTheme.titleSmall?.copyWith(
                          fontWeight: OperitFontWeight.bold,
                        ),
                      ),
                    ),
                  ],
                ),
                const SizedBox(height: 16),
                _MiniSidebarRow(
                  label: title,
                  selected: true,
                  scheme: scheme,
                  theme: theme,
                ),
                const SizedBox(height: 6),
                _MiniSidebarRow(
                  label: 'Workspace',
                  selected: false,
                  scheme: scheme,
                  theme: theme,
                ),
                const SizedBox(height: 6),
                _MiniSidebarRow(
                  label: 'Notes',
                  selected: false,
                  scheme: scheme,
                  theme: theme,
                ),
                const Spacer(),
                Row(
                  children: [
                    Icon(
                      Icons.settings_outlined,
                      size: 16,
                      color: scheme.onSurfaceVariant,
                    ),
                    const SizedBox(width: 8),
                    Expanded(
                      child: Container(
                        height: 6,
                        decoration: BoxDecoration(
                          color: scheme.onSurfaceVariant.withValues(
                            alpha: 0.22,
                          ),
                          borderRadius: BorderRadius.circular(3),
                        ),
                      ),
                    ),
                  ],
                ),
              ],
            ),
          ),
        ),
      ),
    );
  }
}

class _MiniSidebarRow extends StatelessWidget {
  const _MiniSidebarRow({
    required this.label,
    required this.selected,
    required this.scheme,
    required this.theme,
  });

  final String label;
  final bool selected;
  final ColorScheme scheme;
  final ThemeData theme;

  @override
  Widget build(BuildContext context) {
    return Container(
      padding: const EdgeInsets.symmetric(horizontal: 10, vertical: 8),
      decoration: BoxDecoration(
        color: selected ? scheme.secondaryContainer : Colors.transparent,
        borderRadius: BorderRadius.circular(9),
      ),
      child: Text(
        label,
        maxLines: 1,
        overflow: TextOverflow.ellipsis,
        style: theme.textTheme.labelMedium?.copyWith(
          color: selected
              ? scheme.onSecondaryContainer
              : scheme.onSurfaceVariant,
          fontWeight: OperitFontWeight.medium,
        ),
      ),
    );
  }
}
