// ignore_for_file: file_names

import 'package:desktop_multi_window/desktop_multi_window.dart';
import 'package:flutter/foundation.dart';

import '../../core/host/HostInteractionProfile.dart';
import 'OperitWindowArguments.dart';

/// Identifies desktop interaction independently of window size, also on Web.
bool get operitUsesDesktopLayout => HostInteraction.usesDesktopInteraction;

/// Indicates whether the host implements the desktop multi-window plugin.
bool get operitSupportsDesktopMultiWindow {
  final platform = defaultTargetPlatform;
  return !kIsWeb &&
      (platform == TargetPlatform.linux ||
          platform == TargetPlatform.macOS ||
          platform == TargetPlatform.windows);
}

/// Reads the arguments associated with the current desktop window.
Future<OperitWindowArguments> readOperitWindowArguments() async {
  if (!operitSupportsDesktopMultiWindow) {
    return const MainWindowArguments();
  }
  final windowController = await WindowController.fromCurrentEngine();
  return OperitWindowArguments.parse(windowController.arguments);
}
