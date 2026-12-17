import 'package:operit2/l10n/AppLocalization.dart';

/// Localizes the app's Android authorization cards by their host requirement ID.
/// Hosts without a recognized requirement keep their supplied display text.
({String title, String description}) hostPermissionCopy(
  AppLocalizations l10n,
  String requirementId, {
  required String fallbackTitle,
  required String fallbackDescription,
}) => switch (requirementId) {
  'android.fileManagement' => (
    title: l10n.hostPermissionFileManagementTitle,
    description: l10n.hostPermissionFileManagementDescription,
  ),
  'android.notifications' => (
    title: l10n.hostPermissionNotificationsTitle,
    description: l10n.hostPermissionNotificationsDescription,
  ),
  'android.appList' => (
    title: l10n.hostPermissionAppListTitle,
    description: l10n.hostPermissionAppListDescription,
  ),
  'android.usageStats' => (
    title: l10n.hostPermissionUsageStatsTitle,
    description: l10n.hostPermissionUsageStatsDescription,
  ),
  'android.writeSettings' => (
    title: l10n.hostPermissionWriteSettingsTitle,
    description: l10n.hostPermissionWriteSettingsDescription,
  ),
  'android.location' => (
    title: l10n.hostPermissionLocationTitle,
    description: l10n.hostPermissionLocationDescription,
  ),
  'android.bluetooth' => (
    title: l10n.hostPermissionBluetoothTitle,
    description: l10n.hostPermissionBluetoothDescription,
  ),
  'android.overlay' => (
    title: l10n.hostPermissionOverlayTitle,
    description: l10n.hostPermissionOverlayDescription,
  ),
  'android.batteryOptimization' => (
    title: l10n.hostPermissionBatteryOptimizationTitle,
    description: l10n.hostPermissionBatteryOptimizationDescription,
  ),
  'android.accessibility' => (
    title: l10n.hostPermissionAccessibilityTitle,
    description: l10n.hostPermissionAccessibilityDescription,
  ),
  'android.shizuku' => (
    title: l10n.hostPermissionShizukuTitle,
    description: l10n.hostPermissionShizukuDescription,
  ),
  'android.root' => (
    title: l10n.hostPermissionRootTitle,
    description: l10n.hostPermissionRootDescription,
  ),
  _ => (title: fallbackTitle, description: fallbackDescription),
};
