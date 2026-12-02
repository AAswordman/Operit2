// ignore_for_file: file_names
import 'package:flutter/material.dart';

import '../../../../l10n/generated/app_localizations.dart';

/// Asks where a new extension should live and explains shared configuration.
Future<String?> chooseExtensionScope(BuildContext context) =>
    showDialog<String>(
      context: context,
      builder: (context) => SimpleDialog(
        title: Text(AppLocalizations.of(context)!.extensionScopeChoose),
        children: [
          SimpleDialogOption(
            onPressed: () => Navigator.pop(context, 'device'),
            child: ListTile(
              leading: const Icon(Icons.devices),
              title: Text(AppLocalizations.of(context)!.extensionScopeDevice),
              subtitle: Text(
                AppLocalizations.of(context)!.extensionScopeDeviceDescription,
              ),
            ),
          ),
          SimpleDialogOption(
            onPressed: () => Navigator.pop(context, 'space'),
            child: ListTile(
              leading: const Icon(Icons.cloud_outlined),
              title: Text(AppLocalizations.of(context)!.extensionScopeSpace),
              subtitle: Text(
                AppLocalizations.of(context)!.extensionScopeSpaceDescription,
              ),
            ),
          ),
        ],
      ),
    );
