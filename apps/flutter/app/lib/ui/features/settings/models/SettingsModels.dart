// ignore_for_file: file_names

import 'package:flutter/material.dart';

import 'package:operit2/l10n/AppLocalization.dart';

/// Defines host-owned settings; plugin editors register their own navigation.
enum SettingsCategory {
  profile,
  model,
  localModels,
  redaction,
  usage,
  tts,
  tools,
  workspace,
  globalBehavior,
  appearance,
  data,
  accessLinks,
  performance,
  about,
}

class SettingsCategorySpec {
  const SettingsCategorySpec({
    required this.title,
    required this.subtitle,
    required this.description,
    required this.icon,
  });

  final String title;
  final String subtitle;
  final String description;
  final IconData icon;

  /// Resolves the localized presentation specification for a category.
  static SettingsCategorySpec of(
    SettingsCategory category,
    AppLocalizations l10n,
  ) {
    return switch (category) {
      SettingsCategory.profile => SettingsCategorySpec(
        title: l10n.settingsUserProfileTitle,
        subtitle: l10n.settingsUserProfileSubtitle,
        description: l10n.settingsUserProfileDescription,
        icon: Icons.account_circle_outlined,
      ),
      SettingsCategory.model => SettingsCategorySpec(
        title: l10n.settingsCategoryModelTitle,
        subtitle: l10n.settingsCategoryModelSubtitle,
        description: l10n.settingsCategoryModelDescription,
        icon: Icons.smart_toy_outlined,
      ),
      SettingsCategory.localModels => SettingsCategorySpec(
        title: l10n.settingsCategoryLocalModelsTitle,
        subtitle: l10n.settingsCategoryLocalModelsSubtitle,
        description: l10n.settingsCategoryLocalModelsDescription,
        icon: Icons.memory_outlined,
      ),
      SettingsCategory.redaction => SettingsCategorySpec(
        title: l10n.settingsCategoryRedactionTitle,
        subtitle: l10n.settingsCategoryRedactionSubtitle,
        description: l10n.settingsCategoryRedactionDescription,
        icon: Icons.shield_outlined,
      ),
      SettingsCategory.usage => SettingsCategorySpec(
        title: l10n.settingsUsageReportTitle,
        subtitle: l10n.settingsUsageReportSubtitle,
        description: l10n.settingsDataDetailedStatsDescription,
        icon: Icons.query_stats_outlined,
      ),
      SettingsCategory.tts => SettingsCategorySpec(
        title: l10n.settingsCategorySpeechTitle,
        subtitle: l10n.settingsCategorySpeechSubtitle,
        description: l10n.settingsCategorySpeechDescription,
        icon: Icons.record_voice_over_outlined,
      ),
      SettingsCategory.tools => SettingsCategorySpec(
        title: l10n.settingsCategoryToolsTitle,
        subtitle: l10n.settingsCategoryToolsSubtitle,
        description: l10n.settingsCategoryToolsDescription,
        icon: Icons.admin_panel_settings_outlined,
      ),
      SettingsCategory.workspace => SettingsCategorySpec(
        title: l10n.settingsCategoryWorkspaceTitle,
        subtitle: l10n.settingsCategoryWorkspaceSubtitle,
        description: l10n.settingsCategoryWorkspaceDescription,
        icon: Icons.folder_outlined,
      ),
      SettingsCategory.globalBehavior => SettingsCategorySpec(
        title: l10n.settingsCategoryGlobalBehaviorTitle,
        subtitle: l10n.settingsCategoryGlobalBehaviorSubtitle,
        description: l10n.settingsCategoryGlobalBehaviorDescription,
        icon: Icons.tune_outlined,
      ),
      SettingsCategory.appearance => SettingsCategorySpec(
        title: l10n.settingsCategoryAppearanceTitle,
        subtitle: l10n.settingsCategoryAppearanceSubtitle,
        description: l10n.settingsCategoryAppearanceDescription,
        icon: Icons.palette_outlined,
      ),
      SettingsCategory.data => SettingsCategorySpec(
        title: l10n.settingsCategoryDataTitle,
        subtitle: l10n.settingsCategoryDataSubtitle,
        description: l10n.settingsCategoryDataDescription,
        icon: Icons.backup_outlined,
      ),
      SettingsCategory.accessLinks => SettingsCategorySpec(
        title: l10n.settingsCategoryAccessLinksTitle,
        subtitle: l10n.settingsCategoryAccessLinksSubtitle,
        description: l10n.settingsCategoryAccessLinksDescription,
        icon: Icons.devices_outlined,
      ),
      SettingsCategory.performance => SettingsCategorySpec(
        title: l10n.perfTitle,
        subtitle: l10n.perfSubtitle,
        description: l10n.perfIntro,
        icon: Icons.monitor_heart_outlined,
      ),
      SettingsCategory.about => SettingsCategorySpec(
        title: l10n.settingsCategoryAboutTitle,
        subtitle: l10n.settingsCategoryAboutSubtitle,
        description: l10n.settingsCategoryAboutDescription,
        icon: Icons.info_outline,
      ),
    };
  }
}
