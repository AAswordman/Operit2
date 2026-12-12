import 'package:operit2/l10n/AppLocalization.dart';
// ignore_for_file: file_names

import 'package:operit2/core/proxy/generated/CoreProxyModels.g.dart';

/// Identifies the device that executes a workspace artifact.
class WorkspaceArtifactOwner {
  /// Retains a stable device identity independently of its online presence.
  const WorkspaceArtifactOwner({
    required this.nodeId,
    required this.deviceName,
    required this.platform,
    required this.isLocal,
  });

  /// Creates ownership metadata from the authoritative device-space topology.
  factory WorkspaceArtifactOwner.fromDevice(
    RuntimeDeviceSpaceDevice device,
    String currentDeviceId,
  ) => WorkspaceArtifactOwner(
    nodeId: device.deviceId,
    deviceName: device.deviceName,
    platform: device.platform,
    isLocal: device.deviceId == currentDeviceId,
  );

  final String nodeId;
  final String deviceName;
  final String platform;
  final bool isLocal;

  /// Treats legacy local tabs and explicit local metadata as the same device.
  static bool sameDevice(WorkspaceArtifactOwner? a, WorkspaceArtifactOwner? b) {
    if ((a == null || a.isLocal) && (b == null || b.isLocal)) return true;
    return a?.nodeId == b?.nodeId;
  }

  /// Describes the execution location in artifact chrome.
  String get label =>
      AppLocalizationContext.current.uiWorkspaceArtifactOwnerLabel(
        (deviceName).toString(),
        (platform).toString(),
        (isLocal).toString(),
      );
}
