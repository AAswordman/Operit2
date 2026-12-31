// ignore_for_file: file_names

import 'package:flutter/material.dart';

import 'package:operit2/l10n/AppLocalization.dart';

import 'package:operit_ui/operit_ui.dart' show showOperitDialog;

/// Keeps application targets readable and confirmation reachable on narrow screens.
Future<bool> showWorkspaceBrowserExternalNavigationDialog(
  BuildContext context,
  String url,
) async {
  final confirmed = await showOperitDialog<bool>(
    context: context,
    builder: (context) {
      final l10n = context.l10n;
      return AlertDialog(
        title: Text(l10n.openExternalApplication),
        content: SingleChildScrollView(child: SelectableText(url)),
        actions: <Widget>[
          TextButton(
            onPressed: () => Navigator.of(context).pop(false),
            child: Text(l10n.cancel),
          ),
          FilledButton(
            onPressed: () => Navigator.of(context).pop(true),
            child: Text(l10n.open),
          ),
        ],
      );
    },
  );
  return confirmed == true;
}
