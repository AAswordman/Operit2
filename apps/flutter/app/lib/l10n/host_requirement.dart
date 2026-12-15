import 'AppLocalization.dart';

/// Resolve on every build so a language change also updates existing rows.
/// Keep the host text for extensions and newer, unknown requirements.
extension HostRequirementLabels on AppLocalizations {
  (String, String) hostRequirement(
    String id,
    String title,
    String description,
  ) => switch (id) {
    'android.fileManagement' => (
      hostAndroidFileManagementTitle,
      hostAndroidFileManagementDescription,
    ),
    'android.notifications' => (
      hostAndroidNotificationsTitle,
      hostAndroidNotificationsDescription,
    ),
    'android.appList' => (
      hostAndroidAppListTitle,
      hostAndroidAppListDescription,
    ),
    'android.usageStats' => (
      hostAndroidUsageStatsTitle,
      hostAndroidUsageStatsDescription,
    ),
    'android.writeSettings' => (
      hostAndroidWriteSettingsTitle,
      hostAndroidWriteSettingsDescription,
    ),
    'android.location' => (
      hostAndroidLocationTitle,
      hostAndroidLocationDescription,
    ),
    'android.bluetooth' => (
      hostAndroidBluetoothTitle,
      hostAndroidBluetoothDescription,
    ),
    'android.overlay' => (
      hostAndroidOverlayTitle,
      hostAndroidOverlayDescription,
    ),
    'android.batteryOptimization' => (
      hostAndroidBatteryOptimizationTitle,
      hostAndroidBatteryOptimizationDescription,
    ),
    'android.accessibility' => (
      hostAndroidAccessibilityTitle,
      hostAndroidAccessibilityDescription,
    ),
    'android.shizuku' => (
      hostAndroidShizukuTitle,
      hostAndroidShizukuDescription,
    ),
    'android.root' => (hostAndroidRootTitle, hostAndroidRootDescription),
    'windows.admin' => (hostWindowsAdminTitle, hostWindowsAdminDescription),
    'ohos.location' => (hostOhosLocationTitle, hostOhosLocationDescription),
    'ohos.bluetooth' => (hostOhosBluetoothTitle, hostOhosBluetoothDescription),
    _ => (title, description),
  };
}
