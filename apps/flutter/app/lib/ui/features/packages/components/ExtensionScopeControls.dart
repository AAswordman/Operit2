// ignore_for_file: file_names
import 'package:flutter/material.dart';

import 'package:operit2/l10n/AppLocalization.dart';

/// Asks where a new extension should live and explains shared configuration.
Future<String?> chooseExtensionScope(BuildContext context) =>
    showDialog<String>(
      context: context,
      builder: (context) => SimpleDialog(
        title: Text(context.l10n.extensionScopeChoose),
        children: [
          SimpleDialogOption(
            onPressed: () => Navigator.pop(context, 'device'),
            child: ListTile(
              leading: const Icon(Icons.devices),
              title: Text(context.l10n.extensionScopeDevice),
              subtitle: Text(context.l10n.extensionScopeDeviceDescription),
            ),
          ),
          SimpleDialogOption(
            onPressed: () => Navigator.pop(context, 'space'),
            child: ListTile(
              leading: const Icon(Icons.cloud_outlined),
              title: Text(context.l10n.extensionScopeSpace),
              subtitle: Text(context.l10n.extensionScopeSpaceDescription),
            ),
          ),
        ],
      ),
    );
