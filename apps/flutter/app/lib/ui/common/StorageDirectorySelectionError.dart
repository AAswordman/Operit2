// ignore_for_file: file_names

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:operit_folder_access/operit_folder_access.dart';

import '../../core/runtime/RuntimeBootstrapManager.dart';
import '../../l10n/generated/app_localizations.dart';

/// Picks one storage root and keeps the previous value when it conflicts.
Future<void> pickStorageRoot({
  required BuildContext context,
  required TextEditingController runtime,
  required TextEditingController workspace,
  required bool selectingRuntime,
  required ValueChanged<String?> showError,
}) async {
  try {
    final selected = (await OperitFolderAccess.pickDirectory())?.trim();
    if (!context.mounted || selected == null || selected.isEmpty) return;

    final runtimeRoot = selectingRuntime ? selected : runtime.text.trim();
    final workspaceRoot = selectingRuntime ? workspace.text.trim() : selected;
    if (runtimeRoot.isNotEmpty && workspaceRoot.isNotEmpty) {
      await RuntimeBootstrapManager.instance.localRuntimeStoragePathsForRoots(
        runtimeRoot,
        workspaceRoot,
      );
    }
    if (!context.mounted) return;

    (selectingRuntime ? runtime : workspace).text = selected;
    showError(null);
  } catch (error) {
    if (!context.mounted) return;
    showError(
      storageDirectorySelectionErrorMessage(AppLocalizations.of(context)!, error),
    );
  }
}

/// Explains rejected storage paths and directory picker failures.
String storageDirectorySelectionErrorMessage(
  AppLocalizations l10n,
  Object error,
) {
  if (error is SameStorageDirectoryException) {
    return l10n.storageDirectoriesMustDiffer;
  }
  if (error is PlatformException &&
      error.code == 'UnsupportedOperationException') {
    if (error.message?.contains('com.termux.documents') ?? false) {
      return l10n.storageDirectoryTermuxUnsupported;
    }
    return l10n.storageDirectoryProviderUnsupported;
  }
  return l10n.storageDirectorySelectionFailed(
    error is PlatformException ? error.message ?? error.code : '$error',
  );
}
