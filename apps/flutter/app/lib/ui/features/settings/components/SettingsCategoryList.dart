// ignore_for_file: file_names

import 'package:flutter/material.dart';
import 'package:flutter_miuix/miuix.dart';
import 'package:operit_ui/operit_ui.dart';

import 'package:operit2/l10n/AppLocalization.dart';
import '../../../theme/OperitGlassSurface.dart';
import '../models/SettingsModels.dart';

class SettingsCategoryList extends StatelessWidget {
  const SettingsCategoryList({
    super.key,
    required this.selectedCategory,
    required this.onCategorySelected,
  });

  final SettingsCategory? selectedCategory;
  final ValueChanged<SettingsCategory> onCategorySelected;

  /// Shares one control blur across the non-overlapping category tiles.
  @override
  Widget build(BuildContext context) {
    final l10n = context.l10n;
    final groups = <_SettingsCategoryGroup>[
      _SettingsCategoryGroup(
        title: l10n.settingsCategoryGroupAssistant,
        categories: const <SettingsCategory>[
          SettingsCategory.model,
          SettingsCategory.localModels,
          SettingsCategory.usage,
        ],
      ),
      _SettingsCategoryGroup(
        title: l10n.settingsCategoryGroupWorkspace,
        categories: const <SettingsCategory>[
          SettingsCategory.tools,
          SettingsCategory.workspace,
        ],
      ),
      _SettingsCategoryGroup(
        title: l10n.settingsCategoryGroupExperience,
        categories: const <SettingsCategory>[
          SettingsCategory.globalBehavior,
          SettingsCategory.appearance,
        ],
      ),
      _SettingsCategoryGroup(
        title: l10n.settingsCategoryGroupSystem,
        categories: const <SettingsCategory>[
          SettingsCategory.data,
          SettingsCategory.performance,
          SettingsCategory.about,
        ],
      ),
    ];
    final theme = Theme.of(context);
    if (ThemeUiEngineScope.isMiuixOf(context)) {
      Widget tile(SettingsCategory category) => SettingsCategoryTile(
        spec: SettingsCategorySpec.of(category, l10n),
        selected: selectedCategory == category,
        prominent: category == SettingsCategory.accessLinks,
        onTap: () => onCategorySelected(category),
      );
      final colors = MiuixTheme.of(context).colors;
      return ListView(
        padding: const EdgeInsets.fromLTRB(14, 12, 14, 24),
        children: [
          tile(SettingsCategory.accessLinks),
          for (final group in groups) ...[
            Padding(
              padding: const EdgeInsets.fromLTRB(14, 18, 14, 8),
              child: MiuixText(
                group.title,
                style: MiuixTheme.of(context).textStyles.footnote1,
                color: colors.onSurfaceSecondary,
              ),
            ),
            MiuixSurface(
              color: colors.surfaceContainer,
              cornerRadius: 24,
              child: Column(
                children: [
                  for (final category in group.categories) tile(category),
                ],
              ),
            ),
          ],
        ],
      );
    }
    return ThemeGlassSurfaceGroup(
      child: ListView(
        padding: const EdgeInsets.fromLTRB(10, 10, 10, 16),
        children: <Widget>[
          SettingsCategoryTile(
            spec: SettingsCategorySpec.of(SettingsCategory.accessLinks, l10n),
            selected: selectedCategory == SettingsCategory.accessLinks,
            onTap: () => onCategorySelected(SettingsCategory.accessLinks),
            prominent: true,
          ),
          for (final groupEntry in groups.asMap().entries) ...<Widget>[
            Padding(
              padding: EdgeInsets.fromLTRB(
                8,
                groupEntry.key == 0 ? 2 : 12,
                8,
                6,
              ),
              child: Text(
                groupEntry.value.title,
                style: theme.textTheme.labelSmall?.copyWith(
                  color: theme.colorScheme.onSurfaceVariant,
                  fontWeight: OperitFontWeight.bold,
                  letterSpacing: 0.6,
                ),
              ),
            ),
            for (final category in groupEntry.value.categories)
              SettingsCategoryTile(
                spec: SettingsCategorySpec.of(category, l10n),
                selected: selectedCategory == category,
                onTap: () => onCategorySelected(category),
              ),
          ],
        ],
      ),
    );
  }
}

class _SettingsCategoryGroup {
  const _SettingsCategoryGroup({required this.title, required this.categories});

  final String title;
  final List<SettingsCategory> categories;
}

class SettingsCategoryTile extends StatelessWidget {
  const SettingsCategoryTile({
    super.key,
    required this.spec,
    required this.selected,
    required this.onTap,
    this.prominent = false,
  });

  final SettingsCategorySpec spec;
  final bool selected;
  final VoidCallback onTap;
  final bool prominent;

  /// Builds a selectable tile for one settings category.
  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final colorScheme = theme.colorScheme;
    if (ThemeUiEngineScope.isMiuixOf(context)) {
      final colors = MiuixTheme.of(context).colors;
      return Semantics(
        selected: selected,
        child: MiuixPressable(
          onPressed: onTap,
          feedbackType: MiuixPressFeedbackType.sink,
          sinkAmount: 0.975,
          borderRadius: BorderRadius.circular(22),
          child: MiuixSurface(
            cornerRadius: 22,
            color: selected
                ? colors.primaryContainer
                : prominent
                ? colors.surfaceContainerHigh
                : Colors.transparent,
            child: Padding(
              padding: const EdgeInsets.symmetric(horizontal: 14, vertical: 13),
              child: Row(
                children: [
                  MiuixIcon(icon: spec.icon, size: 22, tint: colors.primary),
                  const SizedBox(width: 12),
                  Expanded(
                    child: Column(
                      crossAxisAlignment: CrossAxisAlignment.start,
                      children: [
                        MiuixText(
                          spec.title,
                          color: selected
                              ? colors.onPrimaryContainer
                              : colors.onSurface,
                          maxLines: 1,
                          overflow: TextOverflow.ellipsis,
                        ),
                        MiuixText(
                          spec.subtitle,
                          style: MiuixTheme.of(context).textStyles.footnote1,
                          color: colors.onSurfaceSecondary,
                          maxLines: 2,
                          overflow: TextOverflow.ellipsis,
                        ),
                      ],
                    ),
                  ),
                  MiuixIcon(
                    vector: MiuixIcons.os4.chevronForward,
                    size: 16,
                    tint: colors.onSurfaceSecondary,
                  ),
                ],
              ),
            ),
          ),
        ),
      );
    }
    final background = selected
        ? colorScheme.secondaryContainer
        : colorScheme.surfaceContainerHighest.withValues(alpha: 0.34);
    final foreground = selected
        ? colorScheme.onSecondaryContainer
        : colorScheme.onSurface;
    return Padding(
      padding: const EdgeInsets.only(bottom: 6),
      child: OperitGlassSurface(
        color: background,
        layer: OperitGlassSurfaceLayer.control,
        borderRadius: BorderRadius.circular(12),
        border: Border.all(
          color: selected
              ? colorScheme.secondary.withValues(alpha: 0.24)
              : colorScheme.outlineVariant.withValues(alpha: 0.18),
        ),
        material: true,
        child: InkWell(
          borderRadius: BorderRadius.circular(12),
          onTap: onTap,
          child: Padding(
            padding: EdgeInsets.fromLTRB(
              12,
              prominent ? 13 : 9,
              10,
              prominent ? 13 : 9,
            ),
            child: Row(
              children: <Widget>[
                CircleAvatar(
                  radius: prominent ? 20 : 16,
                  backgroundColor: selected
                      ? colorScheme.secondary.withValues(alpha: 0.16)
                      : colorScheme.surface,
                  child: Icon(
                    spec.icon,
                    size: prominent ? 22 : 18,
                    color: foreground,
                  ),
                ),
                const SizedBox(width: 10),
                Expanded(
                  child: Column(
                    crossAxisAlignment: CrossAxisAlignment.start,
                    children: <Widget>[
                      Text(
                        spec.title,
                        maxLines: 1,
                        overflow: TextOverflow.ellipsis,
                        style: theme.textTheme.bodyMedium?.copyWith(
                          color: foreground,
                          fontWeight: OperitFontWeight.bold,
                        ),
                      ),
                      const SizedBox(height: 3),
                      Text(
                        spec.subtitle,
                        maxLines: 1,
                        overflow: TextOverflow.ellipsis,
                        style: theme.textTheme.bodySmall?.copyWith(
                          color: selected
                              ? foreground
                              : foreground.withValues(alpha: 0.70),
                        ),
                      ),
                    ],
                  ),
                ),
                if (prominent)
                  Icon(
                    Icons.chevron_right_rounded,
                    size: 22,
                    color: foreground,
                  ),
              ],
            ),
          ),
        ),
      ),
    );
  }
}
