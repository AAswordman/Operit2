// ignore_for_file: file_names
import 'package:flutter/material.dart';

import 'package:operit2/core/proxy/generated/CoreProxyModels.g.dart'
    show ShadowedExtension;
import 'package:operit2/l10n/AppLocalization.dart';

import 'package:operit_ui/operit_ui.dart' show showOperitDialog;

/// Asks where a new extension should live and explains shared configuration.
Future<String?> chooseExtensionScope(BuildContext context) =>
    showOperitDialog<String>(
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

/// Lets users choose inactive installations and review the exact removal scope.
Future<List<ShadowedExtension>?> confirmLocalCopyRemoval(
  BuildContext context,
  List<ShadowedExtension> copies,
) async {
  final l10n = context.l10n;
  final selected = <ShadowedExtension>{};
  if (copies.length == 1) {
    selected.add(copies.single);
  } else {
    final proceed = await showOperitDialog<bool>(
      context: context,
      builder: (context) => StatefulBuilder(
        builder: (context, update) => AlertDialog(
          scrollable: true,
          title: Text(l10n.extensionsManageCopies),
          content: SizedBox(
            width: 400,
            child: Column(
              mainAxisSize: MainAxisSize.min,
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                Text(l10n.extensionInactiveCopy),
                CheckboxListTile(
                  contentPadding: EdgeInsets.zero,
                  title: Text(l10n.chatSelectionAll),
                  value: selected.length == copies.length,
                  onChanged: (all) => update(() {
                    selected.clear();
                    if (all == true) selected.addAll(copies);
                  }),
                ),
                for (final copy in copies)
                  CheckboxListTile(
                    contentPadding: EdgeInsets.zero,
                    title: Text(copy.id),
                    subtitle: Text(copy.kind),
                    value: selected.contains(copy),
                    onChanged: (value) => update(() {
                      if (value == true) {
                        selected.add(copy);
                      } else {
                        selected.remove(copy);
                      }
                    }),
                  ),
              ],
            ),
          ),
          actions: [
            TextButton(
              onPressed: () => Navigator.pop(context),
              child: Text(l10n.cancel),
            ),
            TextButton(
              onPressed: selected.isEmpty
                  ? null
                  : () => Navigator.pop(context, true),
              child: Text(l10n.chatSelectionDelete),
            ),
          ],
        ),
      ),
    );
    if (proceed != true || !context.mounted) return null;
  }
  return showOperitDialog<List<ShadowedExtension>>(
    context: context,
    builder: (context) => AlertDialog(
      scrollable: true,
      title: Text(l10n.extensionDeleteLocalCopies),
      content: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        mainAxisSize: MainAxisSize.min,
        children: [
          Text(l10n.extensionDeleteLocalCopiesMessage),
          const SizedBox(height: 12),
          for (final copy in selected) Text('${copy.id} (${copy.kind})'),
        ],
      ),
      actions: [
        TextButton(
          onPressed: () => Navigator.pop(context),
          child: Text(l10n.cancel),
        ),
        TextButton(
          style: TextButton.styleFrom(
            foregroundColor: Theme.of(context).colorScheme.error,
          ),
          onPressed: () => Navigator.pop(context, selected.toList()),
          child: Text(l10n.delete),
        ),
      ],
    ),
  );
}
