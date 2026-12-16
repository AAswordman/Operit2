// ignore_for_file: file_names

import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';

/// Describes the device's interaction model independently of its window size.
enum HostInteractionProfile { touch, desktop }

/// Dispatches device classification through the local Flutter host.
class HostInteraction {
  static const _channel = MethodChannel('operit/runtime');
  static late HostInteractionProfile _ohosProfile;

  @visibleForTesting
  static HostInteractionProfile? debugProfile;

  /// Reads native device metadata before any application window is rendered.
  static Future<void> initialize() async {
    switch (defaultTargetPlatform.name) {
      case 'ohos':
        _ohosProfile = await readOhosProfile();
      case 'android':
      case 'iOS':
      case 'fuchsia':
      case 'linux':
      case 'macOS':
      case 'windows':
        break;
      default:
        throw UnsupportedError('Unknown Flutter host: $defaultTargetPlatform');
    }
  }

  /// Resolves the native host's explicit interaction profile without guessing.
  @visibleForTesting
  static Future<HostInteractionProfile> readOhosProfile() async {
    final mode = await _channel.invokeMethod<String>('hostInteractionMode');
    return switch (mode) {
      'touch' => HostInteractionProfile.touch,
      'desktop' => HostInteractionProfile.desktop,
      _ => throw StateError('Invalid host interaction mode: $mode'),
    };
  }

  /// Exposes one device classification to workspace and input consumers.
  static HostInteractionProfile get profile {
    if (debugProfile case final override?) return override;
    return switch (defaultTargetPlatform.name) {
      'ohos' => _ohosProfile,
      'linux' || 'macOS' || 'windows' => HostInteractionProfile.desktop,
      'android' || 'iOS' || 'fuchsia' => HostInteractionProfile.touch,
      _ => throw UnsupportedError(
        'Unknown Flutter host: $defaultTargetPlatform',
      ),
    };
  }

  /// Indicates whether the device uses desktop workspace and keyboard defaults.
  static bool get usesDesktopInteraction =>
      profile == HostInteractionProfile.desktop;
}
