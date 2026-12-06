// ignore_for_file: file_names

import 'package:flutter/services.dart';

import '../../l10n/generated/app_localizations.dart';

/// Explains why the Android local runtime could not finish preparing its resources.
///
/// Mirrors `StorageDirectorySelectionError`: the host raises a `PlatformException` whose
/// `message` is the raw failure, and the bootstrap screen used to print that object
/// directly. A stale Root-owned rootfs surfaced as a multi-line `tar` dump wrapped in
/// `PlatformException(RUNTIME_BRIDGE_ERROR, ...)`, which names no actionable step.
String runtimeStartupErrorMessage(AppLocalizations l10n, Object? error) {
  if (error == null) {
    return '';
  }
  final raw = error is PlatformException
      ? error.message ?? error.code
      : '$error';
  if (raw.contains('cannot be replaced')) {
    return l10n.runtimeStartupRootfsStale(raw);
  }
  if (raw.contains('is owned by another user')) {
    return l10n.runtimeStartupRootfsForeignOwner(raw);
  }
  return l10n.runtimeStartupFailed(raw);
}
