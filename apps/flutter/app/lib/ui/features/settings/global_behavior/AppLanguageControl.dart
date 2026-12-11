// ignore_for_file: file_names

import 'package:flutter/material.dart';
import 'package:operit_ui/operit_ui.dart' show OperitFontWeight;

import '../../../../data/preferences/UserPreferencesManager.dart';
import '../../../../l10n/generated/app_localizations.dart';
import '../../../common/components/OperitDialog.dart';
import '../components/SettingsSatinControls.dart';

/// Offers application language choices using their recognizable native names.
class AppLanguageControl extends StatefulWidget {
  /// Creates a language selector backed by the ordinary preference store.
  const AppLanguageControl({
    super.key,
    this.preferences = const UserPreferencesManager(),
    this.minHeight,
  });

  final UserPreferencesManager preferences;
  final double? minHeight;

  /// Creates state that prevents overlapping preference writes.
  @override
  State<AppLanguageControl> createState() => _AppLanguageControlState();
}

class _AppLanguageControlState extends State<AppLanguageControl> {
  bool _saving = false;
  bool _hovered = false;

  /// Presents the full language list and applies a committed selection immediately.
  Future<void> _chooseLanguage() async {
    final l10n = AppLocalizations.of(context)!;
    final current = UserPreferencesManager.appLanguage.value;
    final selected = await showDialog<AppLanguage>(
      context: context,
      builder: (dialogContext) => OperitDialogScaffold(
        title: l10n.settingsAppLanguageTitle,
        icon: _SatinBadgeIcon(icon: Icons.translate_rounded),
        maxWidth: 360,
        expandContent: false,
        showCloseButton: true,
        contentPadding: const EdgeInsets.fromLTRB(16, 10, 16, 16),
        child: Column(
          mainAxisSize: MainAxisSize.min,
          children: <Widget>[
            for (var i = 0; i < AppLanguage.values.length; i++) ...[
              if (i > 0) const SizedBox(height: 6),
              _LanguageChoiceTile(
                tileKey: ValueKey(
                  'settings.appLanguage.${AppLanguage.values[i].name}',
                ),
                language: AppLanguage.values[i],
                label:
                    AppLanguage.values[i].nativeName ??
                    l10n.settingsAppLanguageSystem,
                selected: AppLanguage.values[i] == current,
                onTap: () => Navigator.of(dialogContext).pop(AppLanguage.values[i]),
              ),
            ],
          ],
        ),
      ),
    );
    if (!mounted ||
        selected == null ||
        selected == UserPreferencesManager.appLanguage.value) {
      return;
    }
    setState(() => _saving = true);
    try {
      await widget.preferences.saveAppLanguage(selected);
    } catch (error) {
      if (!mounted) return;
      ScaffoldMessenger.of(context).showSnackBar(
        SnackBar(
          content: Text(
            AppLocalizations.of(
              context,
            )!.settingsAppLanguageSaveError(error.toString()),
          ),
        ),
      );
    } finally {
      if (mounted) setState(() => _saving = false);
    }
  }

  /// Displays the selected mode and an immediate-application hint.
  @override
  Widget build(BuildContext context) {
    final l10n = AppLocalizations.of(context)!;
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    return ValueListenableBuilder<AppLanguage>(
      valueListenable: UserPreferencesManager.appLanguage,
      builder: (context, language, _) {
        final displayName = language.nativeName ?? l10n.settingsAppLanguageSystem;

        Widget row = Padding(
          padding: const EdgeInsets.symmetric(
            horizontal: 8,
            vertical: 7,
          ),
          child: Row(
            children: <Widget>[
              _LanguageScriptGlyph(
                language: language,
                active: _hovered || language != AppLanguage.system,
              ),
              const SizedBox(width: 12),
              Expanded(
                child: Column(
                  mainAxisSize: MainAxisSize.min,
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: <Widget>[
                    Text(
                      displayName,
                      maxLines: 1,
                      overflow: TextOverflow.ellipsis,
                      style: theme.textTheme.labelMedium?.copyWith(
                        fontSize: 12.6,
                        fontWeight: OperitFontWeight.medium,
                        color: scheme.onSurface,
                      ),
                    ),
                    const SizedBox(height: 2),
                    Text(
                      l10n.settingsAppLanguageDescription,
                      maxLines: 2,
                      overflow: TextOverflow.ellipsis,
                      style: theme.textTheme.bodySmall?.copyWith(
                        fontSize: 11.2,
                        height: 1.32,
                        color: scheme.onSurfaceVariant.withValues(
                          alpha: 0.84,
                        ),
                      ),
                    ),
                  ],
                ),
              ),
              const SizedBox(width: 10),
              if (_saving)
                const SizedBox.square(
                  dimension: 15,
                  child: CircularProgressIndicator(strokeWidth: 1.8),
                )
              else
                AnimatedSlide(
                  duration: const Duration(milliseconds: 180),
                  curve: Curves.easeOutCubic,
                  offset: Offset(_hovered ? 0.14 : 0.0, 0),
                  child: Icon(
                    Icons.chevron_right_rounded,
                    size: 18,
                    color: _hovered
                        ? scheme.primary
                        : scheme.onSurfaceVariant.withValues(
                            alpha: 0.7,
                          ),
                  ),
                ),
            ],
          ),
        );

        if (widget.minHeight != null) {
          row = ConstrainedBox(
            constraints: BoxConstraints(minHeight: widget.minHeight!),
            child: Align(alignment: Alignment.centerLeft, child: row),
          );
        }

        return MouseRegion(
          cursor: _saving
              ? SystemMouseCursors.basic
              : SystemMouseCursors.click,
          onEnter: (_) => setState(() => _hovered = true),
          onExit: (_) => setState(() => _hovered = false),
          child: AnimatedContainer(
            duration: const Duration(milliseconds: 160),
            curve: Curves.easeOutCubic,
            decoration: BoxDecoration(
              color: _hovered
                  ? scheme.onSurface.withValues(alpha: 0.045)
                  : Colors.transparent,
              borderRadius: BorderRadius.circular(10),
            ),
            child: Material(
              color: Colors.transparent,
              borderRadius: BorderRadius.circular(10),
              clipBehavior: Clip.antiAlias,
              child: InkWell(
                key: const ValueKey('settings.appLanguage'),
                onTap: _saving ? null : _chooseLanguage,
                child: row,
              ),
            ),
          ),
        );
      },
    );
  }
}

class _LanguageChoiceTile extends StatefulWidget {
  const _LanguageChoiceTile({
    required this.tileKey,
    required this.language,
    required this.label,
    required this.selected,
    required this.onTap,
  });

  final Key tileKey;
  final AppLanguage language;
  final String label;
  final bool selected;
  final VoidCallback onTap;

  @override
  State<_LanguageChoiceTile> createState() => _LanguageChoiceTileState();
}

class _LanguageChoiceTileState extends State<_LanguageChoiceTile> {
  bool _hovered = false;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    final satin = SettingsSatinPalette.of(theme);
    final codeTag = widget.language.code?.toUpperCase() ?? 'SYSTEM';

    return MouseRegion(
      cursor: SystemMouseCursors.click,
      onEnter: (_) => setState(() => _hovered = true),
      onExit: (_) => setState(() => _hovered = false),
      child: AnimatedContainer(
        duration: const Duration(milliseconds: 170),
        curve: Curves.easeOutCubic,
        decoration: BoxDecoration(
          color: widget.selected
              ? satin.primaryFill.withValues(alpha: 0.72)
              : (_hovered
                    ? satin.secondaryFill.withValues(alpha: 0.88)
                    : satin.trackFill),
          borderRadius: BorderRadius.circular(10.5),
          border: Border.all(
            color: widget.selected
                ? satin.primaryBorder
                : (_hovered
                      ? scheme.primary.withValues(alpha: 0.30)
                      : satin.trackBorder),
            width: 0.85,
          ),
        ),
        child: Material(
          color: Colors.transparent,
          borderRadius: BorderRadius.circular(10.5),
          clipBehavior: Clip.antiAlias,
          child: InkWell(
            key: widget.tileKey,
            onTap: widget.onTap,
            child: Padding(
              padding: const EdgeInsets.symmetric(horizontal: 11, vertical: 9),
              child: Row(
                children: <Widget>[
                  _LanguageScriptGlyph(
                    language: widget.language,
                    active: widget.selected || _hovered,
                  ),
                  const SizedBox(width: 10),
                  Expanded(
                    child: Column(
                      crossAxisAlignment: CrossAxisAlignment.start,
                      mainAxisSize: MainAxisSize.min,
                      children: <Widget>[
                        Text(
                          widget.label,
                          style: theme.textTheme.labelMedium?.copyWith(
                            fontSize: 12.5,
                            fontWeight: widget.selected
                                ? OperitFontWeight.bold
                                : OperitFontWeight.medium,
                            color: widget.selected
                                ? satin.primaryLabelColor
                                : scheme.onSurface,
                          ),
                        ),
                      ],
                    ),
                  ),
                  Text(
                    codeTag,
                    style: theme.textTheme.labelSmall?.copyWith(
                      fontSize: 10,
                      fontWeight: OperitFontWeight.medium,
                      letterSpacing: 0.4,
                      color: scheme.onSurfaceVariant.withValues(alpha: 0.78),
                    ),
                  ),
                  const SizedBox(width: 8),
                  SizedBox.square(
                    dimension: 16,
                    child: CustomPaint(
                      painter: _SelectionDotPainter(
                        selected: widget.selected,
                        primaryColor: scheme.primary,
                        ringColor: scheme.onSurfaceVariant.withValues(
                          alpha: 0.36,
                        ),
                        checkColor: scheme.onPrimary,
                      ),
                    ),
                  ),
                ],
              ),
            ),
          ),
        ),
      ),
    );
  }
}

class _LanguageScriptGlyph extends StatelessWidget {
  const _LanguageScriptGlyph({
    required this.language,
    required this.active,
  });

  final AppLanguage language;
  final bool active;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    final satin = SettingsSatinPalette.of(theme);
    final script = switch (language) {
      AppLanguage.system => 'A/文',
      AppLanguage.chinese => '中文',
      AppLanguage.english => 'En',
      AppLanguage.french => 'Fr',
      AppLanguage.russian => 'Ру',
    };

    return AnimatedContainer(
      duration: const Duration(milliseconds: 180),
      curve: Curves.easeOutCubic,
      width: 32,
      height: 32,
      decoration: BoxDecoration(
        color: active
            ? scheme.primary.withValues(alpha: 0.14)
            : scheme.onSurface.withValues(alpha: 0.055),
        borderRadius: BorderRadius.circular(8),
      ),
      child: Center(
        child: Text(
          script,
          style: theme.textTheme.labelSmall?.copyWith(
            fontSize: language == AppLanguage.system ? 9.5 : 10.5,
            fontWeight: OperitFontWeight.bold,
            letterSpacing: -0.2,
            color: active ? satin.primaryLabelColor : scheme.onSurfaceVariant,
          ),
        ),
      ),
    );
  }
}

class _SelectionDotPainter extends CustomPainter {
  const _SelectionDotPainter({
    required this.selected,
    required this.primaryColor,
    required this.ringColor,
    required this.checkColor,
  });

  final bool selected;
  final Color primaryColor;
  final Color ringColor;
  final Color checkColor;

  @override
  void paint(Canvas canvas, Size size) {
    final center = Offset(size.width / 2, size.height / 2);
    final radius = (size.shortestSide / 2) - 1.2;
    if (!selected) {
      canvas.drawCircle(
        center,
        radius,
        Paint()
          ..color = ringColor
          ..style = PaintingStyle.stroke
          ..strokeWidth = 1.2,
      );
      return;
    }

    canvas.drawCircle(center, radius, Paint()..color = primaryColor);
    final path = Path()
      ..moveTo(center.dx - radius * 0.42, center.dy + radius * 0.04)
      ..lineTo(center.dx - radius * 0.10, center.dy + radius * 0.36)
      ..lineTo(center.dx + radius * 0.44, center.dy - radius * 0.30);
    canvas.drawPath(
      path,
      Paint()
        ..color = checkColor
        ..style = PaintingStyle.stroke
        ..strokeWidth = 1.5
        ..strokeCap = StrokeCap.round
        ..strokeJoin = StrokeJoin.round,
    );
  }

  @override
  bool shouldRepaint(covariant _SelectionDotPainter oldDelegate) {
    return oldDelegate.selected != selected ||
        oldDelegate.primaryColor != primaryColor ||
        oldDelegate.ringColor != ringColor ||
        oldDelegate.checkColor != checkColor;
  }
}

class _SatinBadgeIcon extends StatelessWidget {
  const _SatinBadgeIcon({required this.icon});

  final IconData icon;

  @override
  Widget build(BuildContext context) {
    final scheme = Theme.of(context).colorScheme;
    final isDark = Theme.of(context).brightness == Brightness.dark;
    return Container(
      width: 26,
      height: 26,
      decoration: BoxDecoration(
        color: scheme.primary.withValues(alpha: isDark ? 0.16 : 0.11),
        borderRadius: BorderRadius.circular(7),
      ),
      child: Icon(icon, size: 15, color: scheme.primary),
    );
  }
}
