// ignore_for_file: file_names

import 'package:file_selector_platform_interface/file_selector_platform_interface.dart';
import 'package:flutter/material.dart';
import 'package:operit2/l10n/AppLocalization.dart';

import 'package:operit_ui/operit_ui.dart' show showOperitDialog;

const XTypeGroup rawSnapshotFileTypeGroup = XTypeGroup(
  label: 'Operit snapshot',
  extensions: <String>['opsnapshot', 'zip'],
  // Android providers may report the custom extension as generic binary data.
  mimeTypes: <String>['application/zip', 'application/octet-stream'],
);

/// Reviews the same snapshot metadata in Settings and offline identity maintenance.
Future<bool?> confirmRawSnapshotRestore({
  required BuildContext context,
  required int version,
  required int fileCount,
  required int createdAt,
  required int byteCount,
  String? identity,
}) {
  final l = context.l10n;
  return showOperitDialog<bool>(
    context: context,
    builder: (context) => AlertDialog(
      title: Text(l.settingsDataSnapshotRestoreConfirmTitle),
      scrollable: true,
      content: Column(
        mainAxisSize: MainAxisSize.min,
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          if (identity != null) ...[
            Text(identity, style: Theme.of(context).textTheme.titleSmall),
            const SizedBox(height: 12),
          ],
          Text(
            l.settingsDataSnapshotRestoreConfirmMessage(
              version,
              fileCount,
              _formatSnapshotCreatedAt(createdAt),
              byteCount,
            ),
          ),
        ],
      ),
      actions: [
        TextButton(
          onPressed: () => Navigator.pop(context, false),
          child: Text(l.cancel),
        ),
        FilledButton(
          onPressed: () => Navigator.pop(context, true),
          child: Text(l.settingsDataSnapshotRestoreConfirmAction),
        ),
      ],
    ),
  );
}

/// Names exports consistently across online and offline flows.
String rawSnapshotSuggestedName() {
  final now = DateTime.now();
  return 'operit-snapshot-${now.year}${_twoDigits(now.month)}'
      '${_twoDigits(now.day)}-${_twoDigits(now.hour)}'
      '${_twoDigits(now.minute)}${_twoDigits(now.second)}.opsnapshot';
}

/// Formats the creation time in the local time zone.
String _formatSnapshotCreatedAt(int millisecondsSinceEpoch) {
  final createdAt = DateTime.fromMillisecondsSinceEpoch(
    millisecondsSinceEpoch,
  ).toLocal();
  return '${createdAt.year}-${_twoDigits(createdAt.month)}'
      '-${_twoDigits(createdAt.day)} ${_twoDigits(createdAt.hour)}'
      ':${_twoDigits(createdAt.minute)}';
}

/// Pads a date component to two digits.
String _twoDigits(int value) => value.toString().padLeft(2, '0');
