import 'package:operit2/l10n/AppLocalization.dart';
// ignore_for_file: file_names

import 'package:flutter/material.dart';
import 'package:operit_ui/operit_ui.dart' show OperitFontWeight;

import '../../../../core/proxy/generated/CoreProxyClients.g.dart';
import '../../../../core/proxy/generated/CoreProxyModels.g.dart' as core_proxy;
import '../components/StoreVisuals.dart';
import '../utils/PackageDisplayUtils.dart';
import 'PackageEnvironmentVariablesDialog.dart';

/// Shows one ToolPkg subpackage's full metadata and executable tools.
class ToolPkgSubpackageDialog extends StatefulWidget {
  const ToolPkgSubpackageDialog({
    super.key,
    required this.clients,
    required this.subpackage,
  });

  final GeneratedCoreProxyClients clients;
  final core_proxy.ToolPkgSubpackageInfo subpackage;

  @override
  State<ToolPkgSubpackageDialog> createState() =>
      _ToolPkgSubpackageDialogState();
}

class _ToolPkgSubpackageDialogState extends State<ToolPkgSubpackageDialog> {
  late final Future<core_proxy.ToolPackage?> _package;

  @override
  void initState() {
    super.initState();
    _package = widget.clients.application.packageManager().getPackageTools(
      packageName: widget.subpackage.packageName,
    );
  }

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final colorScheme = theme.colorScheme;
    final subpackage = widget.subpackage;
    final description = subpackage.description.trim();
    return AlertDialog(
      icon: const Icon(Icons.inventory_2_outlined),
      title: Text(subpackage.displayName),
      content: ConstrainedBox(
        constraints: const BoxConstraints(maxWidth: 520, maxHeight: 620),
        child: SingleChildScrollView(
          child: Column(
            mainAxisSize: MainAxisSize.min,
            crossAxisAlignment: CrossAxisAlignment.start,
            children: <Widget>[
              Text(
                context.l10n.uiExtensionDetailScreenSubtitle(
                  subpackage.packageName,
                  subpackage.toolCount.toString(),
                ),
                style: theme.textTheme.bodySmall?.copyWith(
                  color: colorScheme.onSurfaceVariant,
                ),
              ),
              const SizedBox(height: 4),
              Text(
                '${context.l10n.defaultStatus}: '
                '${subpackage.enabledByDefault ? context.l10n.enabledByDefault : context.l10n.disabledByDefault}',
                style: theme.textTheme.bodySmall?.copyWith(
                  color: colorScheme.onSurfaceVariant,
                ),
              ),
              if (description.isNotEmpty) ...[
                const SizedBox(height: 12),
                Text(description, style: theme.textTheme.bodyMedium),
              ],
              FutureBuilder<core_proxy.ToolPackage?>(
                future: _package,
                builder: (context, snapshot) {
                  if (snapshot.connectionState != ConnectionState.done) {
                    return const Padding(
                      padding: EdgeInsets.only(top: 16),
                      child: SizedBox.square(
                        dimension: 18,
                        child: CircularProgressIndicator(strokeWidth: 2),
                      ),
                    );
                  }
                  if (snapshot.hasError) {
                    return Padding(
                      padding: const EdgeInsets.only(top: 16),
                      child: Text(
                        snapshot.error.toString(),
                        style: theme.textTheme.bodySmall?.copyWith(
                          color: colorScheme.error,
                        ),
                      ),
                    );
                  }
                  final package = snapshot.data;
                  if (package == null) {
                    return const SizedBox.shrink();
                  }
                  final tools = package.tools;
                  return Column(
                    crossAxisAlignment: CrossAxisAlignment.stretch,
                    children: <Widget>[
                      if (package.env.isNotEmpty)
                        OutlinedButton.icon(
                          icon: const Icon(Icons.key_outlined),
                          label: Text(
                            context.l10n.packageConfigureEnvironmentVariables,
                          ),
                          onPressed: () =>
                              PackageEnvironmentVariablesDialog.show(
                                context: context,
                                clients: widget.clients,
                                package: package,
                              ),
                        ),
                      if (tools.isNotEmpty) ...[
                        const SizedBox(height: 16),
                        Text(
                          '${context.l10n.toolApprovalToolLabel} · ${tools.length}',
                          style: theme.textTheme.titleSmall?.copyWith(
                            fontWeight: OperitFontWeight.bold,
                          ),
                        ),
                      ],
                      for (final tool in tools)
                        Padding(
                          padding: const EdgeInsets.only(top: 10),
                          child: _SubpackageToolRow(tool: tool),
                        ),
                    ],
                  );
                },
              ),
            ],
          ),
        ),
      ),
      actions: <Widget>[
        TextButton(
          onPressed: () => Navigator.of(context).pop(),
          child: Text(context.l10n.close),
        ),
      ],
    );
  }
}

/// Renders one subpackage tool with its description and parameter names.
class _SubpackageToolRow extends StatelessWidget {
  const _SubpackageToolRow({required this.tool});

  final core_proxy.PackageTool tool;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final description = localizedText(tool.description).trim();
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: <Widget>[
        Text(
          tool.name,
          style: theme.textTheme.bodyMedium?.copyWith(
            fontWeight: OperitFontWeight.bold,
          ),
        ),
        if (description.isNotEmpty) ...[
          const SizedBox(height: 2),
          Text(
            description,
            style: theme.textTheme.bodySmall?.copyWith(
              color: theme.colorScheme.onSurfaceVariant,
            ),
          ),
        ],
        if (tool.parameters.isNotEmpty) ...[
          const SizedBox(height: 4),
          Wrap(
            spacing: 6,
            runSpacing: 6,
            children: <Widget>[
              for (final parameter in tool.parameters)
                StoreBadge(
                  label:
                      '${parameter.name}${parameter.requiredValue ? ' *' : ''}',
                ),
            ],
          ),
        ],
      ],
    );
  }
}
