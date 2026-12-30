import 'package:operit2/l10n/AppLocalization.dart';

/// Keep settings accessible even when the service must be started there.
bool canRequestHostPermission(String action, String status) =>
    action == 'OpenSystemSettings' ||
    (status != 'Satisfied' &&
        status != 'Unavailable' &&
        (action == 'RuntimePermission' || action == 'HostManaged'));

/// Localizes built-in authorization cards by their stable host requirement ID.
/// Hosts without a recognized requirement keep their supplied display text.
({String title, String description}) hostPermissionCopy(
  AppLocalizations l10n,
  String requirementId, {
  required String hostTitle,
  required String hostDescription,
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
  'android.defaultAssistant' => (
    title: l10n.hostPermissionDefaultAssistantTitle,
    description: l10n.hostPermissionDefaultAssistantDescription,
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
  'windows.admin' => (
    title: l10n.hostPermissionWindowsAdminTitle,
    description: l10n.hostPermissionWindowsAdminDescription,
  ),
  'ios.notifications' || 'macos.notifications' => (
    title: l10n.hostPermissionAppleNotificationsTitle,
    description: l10n.hostPermissionAppleNotificationsDescription,
  ),
  'macos.screenRecording' => (
    title: l10n.hostPermissionMacScreenRecordingTitle,
    description: l10n.hostPermissionMacScreenRecordingDescription,
  ),
  'macos.accessibility' => (
    title: l10n.hostPermissionMacAccessibilityTitle,
    description: l10n.hostPermissionMacAccessibilityDescription,
  ),
  'macos.automation' => (
    title: l10n.hostPermissionMacAutomationTitle,
    description: l10n.hostPermissionMacAutomationDescription,
  ),
  'linux.root' => (
    title: l10n.hostPermissionLinuxRootTitle,
    description: l10n.hostPermissionLinuxRootDescription,
  ),
  'ohos.location' => (
    title: l10n.hostPermissionOhosLocationTitle,
    description: l10n.hostPermissionOhosLocationDescription,
  ),
  'ohos.bluetooth' => (
    title: l10n.hostPermissionOhosBluetoothTitle,
    description: l10n.hostPermissionOhosBluetoothDescription,
  ),
  _ => (title: hostTitle, description: hostDescription),
};
