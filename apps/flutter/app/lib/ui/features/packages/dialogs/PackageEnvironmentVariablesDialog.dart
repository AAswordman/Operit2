// ignore_for_file: file_names

import 'dart:async';

import 'package:flutter/material.dart';
import 'package:operit_ui/operit_ui.dart' show OperitFontWeight;

import '../../../../core/proxy/generated/CoreProxyClients.g.dart';
import '../../../../core/proxy/generated/CoreProxyModels.g.dart' as core_proxy;
import 'package:operit2/l10n/AppLocalization.dart';
import '../../../common/components/M3LoadingIndicator.dart';
import '../components/ExtensionAvatar.dart';
import '../model/ExtensionCatalogController.dart';
import '../utils/PackageDisplayUtils.dart';

/// Couples the editable declarations with their visible name and installation icon.
typedef _PackageSection = ({
  core_proxy.ToolPackage package,
  core_proxy.ExtensionCatalogEntry? entry,
  String label,
});

class PackageEnvironmentVariablesDialog extends StatefulWidget {
  /// Creates an editor backed by the runtime environment preference store.
  const PackageEnvironmentVariablesDialog({
    super.key,
    required this.clients,
    this.package,
    this.packages,
    this.focusVariable,
  });

  final GeneratedCoreProxyClients clients;
  final core_proxy.ToolPackage? package;
  final List<core_proxy.ToolPackage>? packages;
  final String? focusVariable;

  /// Opens the editor for one package, an explicit package list, or enabled packages.
  static Future<void> show({
    required BuildContext context,
    required GeneratedCoreProxyClients clients,
    core_proxy.ToolPackage? package,
    List<core_proxy.ToolPackage>? packages,
    String? focusVariable,
  }) {
    return showDialog<void>(
      context: context,
      barrierDismissible: false,
      builder: (context) => PackageEnvironmentVariablesDialog(
        clients: clients,
        package: package,
        packages: packages,
        focusVariable: focusVariable,
      ),
    );
  }

  /// Creates the state that loads and persists declared environment values.
  @override
  State<PackageEnvironmentVariablesDialog> createState() =>
      _PackageEnvironmentVariablesDialogState();
}

class _PackageEnvironmentVariablesDialogState
    extends State<PackageEnvironmentVariablesDialog> {
  final Map<(String, String), TextEditingController> _controllers = {};
  final Map<(String, String), String> _initialValues = {};
  final Map<String, String> _owners = {};
  final List<_PackageSection> _packages = [];
  bool _loading = true;
  bool _loaded = false;
  bool _saving = false;
  Object? _error;

  /// Starts loading package declarations and their effective runtime values.
  @override
  void initState() {
    super.initState();
    unawaited(_load());
  }

  /// Releases each controller owned by an installation and variable name.
  @override
  void dispose() {
    for (final controller in _controllers.values) {
      controller.dispose();
    }
    super.dispose();
  }

  /// Collects enabled packages with environment declarations.
  Future<List<core_proxy.ToolPackage>> _enabledPackages() async {
    final manager = widget.clients.application.packageManager();
    final available = await manager.getAvailablePackages();
    final enabled = (await manager.getEnabledPackageNames()).toSet();
    return available.values
        .where(
          (package) => enabled.contains(package.name) && package.env.isNotEmpty,
        )
        .toList();
  }

  /// Resolves target packages by explicit list, single package, then enabled list.
  Future<List<core_proxy.ToolPackage>> _targetPackages() async {
    final explicit = widget.packages;
    if (explicit != null) {
      final seen = <String>{};
      return [
        for (final package in explicit)
          if (package.env.isNotEmpty && seen.add(package.name)) package,
      ];
    }
    final package = widget.package;
    if (package != null) {
      return package.env.isEmpty ? const [] : [package];
    }
    return _enabledPackages();
  }

  /// Reads only the environments shown by this editor.
  Future<void> _load() async {
    try {
      final packages = await _targetPackages();
      if (packages.isEmpty) {
        if (!mounted) {
          return;
        }
        setState(() {
          _loading = false;
          _loaded = true;
        });
        return;
      }
      final preferences = widget.clients.preferences.envPreferences;
      final environments = await Future.wait(
        packages.map(
          (package) =>
              preferences.getPackageEnvironment(packageName: package.name),
        ),
      );
      if (!mounted) {
        return;
      }
      final language = Localizations.localeOf(context).languageCode;
      final catalog = ExtensionCatalogController.of(widget.clients).snapshot;
      final entries = {
        if (catalog != null)
          for (final entry in catalog.installed)
            if (entry.kind == 'script' || entry.kind == 'toolpkg')
              entry.id: entry,
      };
      setState(() {
        for (var index = 0; index < packages.length; index++) {
          final package = packages[index];
          final environment = environments[index];
          final entry = entries[environment.ownerId];
          final label = package.displayName.values.isEmpty && entry != null
              ? entry.displayName
              : toolPackageDisplayName(package, languageCode: language);
          _packages.add((package: package, entry: entry, label: label));
          _owners[package.name] = environment.ownerId;
          for (final variable in package.env) {
            final key = (environment.ownerId, variable.name);
            final controller = _controllers.putIfAbsent(
              key,
              () => TextEditingController(
                text: environment.variables[variable.name],
              ),
            );
            _initialValues[key] = controller.text;
          }
        }
        _packages.sort(
          (a, b) => a.label.toLowerCase().compareTo(b.label.toLowerCase()),
        );
        _loading = false;
        _loaded = true;
      });
    } catch (error) {
      if (!mounted) {
        return;
      }
      setState(() {
        _loading = false;
        _error = error;
      });
    }
  }

  /// Saves changed keys in their owning installation without replacing unrelated values.
  Future<void> _save() async {
    setState(() {
      _saving = true;
      _error = null;
    });
    try {
      final preferences = widget.clients.preferences.envPreferences;
      final changes = <String, Map<String, String?>>{};
      for (final entry in _controllers.entries) {
        final value = entry.value.text;
        if (value == _initialValues[entry.key]) {
          continue;
        }
        final ownerChanges = changes.putIfAbsent(entry.key.$1, () => {});
        ownerChanges[entry.key.$2] = value.trim().isEmpty ? null : value;
      }
      for (final entry in changes.entries) {
        await preferences.editPackageEnvironment(
          packageName: entry.key,
          changes: entry.value,
        );
      }
      if (!mounted) {
        return;
      }
      Navigator.of(context).pop();
    } catch (error) {
      if (!mounted) {
        return;
      }
      setState(() {
        _saving = false;
        _error = error;
      });
    }
  }

  /// Builds the grouped editor with explicit loading and persistence errors.
  @override
  Widget build(BuildContext context) {
    final l10n = context.l10n;
    final theme = Theme.of(context);
    return PopScope(
      canPop: !_saving,
      child: AlertDialog(
        backgroundColor: theme.colorScheme.surface,
        title: Text(
          l10n.packageConfigureEnvironmentVariables,
          style: theme.textTheme.titleLarge?.copyWith(
            fontWeight: OperitFontWeight.bold,
          ),
        ),
        contentPadding: const EdgeInsets.fromLTRB(20, 12, 20, 12),
        content: SizedBox(
          width: 560,
          child: Column(
            mainAxisSize: MainAxisSize.min,
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: <Widget>[
              if (_loading)
                const Padding(
                  padding: EdgeInsets.all(24),
                  child: Center(child: M3LoadingIndicator()),
                ),
              if (_loaded && _packages.isEmpty)
                Text(l10n.packageNoEnvironmentVariables),
              if (_loaded && _packages.isNotEmpty)
                Flexible(
                  child: ConstrainedBox(
                    constraints: const BoxConstraints(maxHeight: 400),
                    child: SingleChildScrollView(
                      child: Column(
                        crossAxisAlignment: CrossAxisAlignment.stretch,
                        children: <Widget>[
                          for (final package in _packages) ...[
                            if (package != _packages.first)
                              Divider(
                                height: 1,
                                indent: 52,
                                color: theme.colorScheme.outlineVariant,
                              ),
                            _buildPackage(context, package),
                          ],
                        ],
                      ),
                    ),
                  ),
                ),
              if (_error != null) ...<Widget>[
                const SizedBox(height: 12),
                Text(
                  _error.toString(),
                  style: TextStyle(color: theme.colorScheme.error),
                ),
              ],
            ],
          ),
        ),
        actions: <Widget>[
          TextButton(
            onPressed: _saving ? null : () => Navigator.of(context).pop(),
            child: Text(l10n.cancel),
          ),
          FilledButton(
            onPressed: _loaded && !_saving ? _save : null,
            child: Text(l10n.save),
          ),
        ],
      ),
    );
  }

  /// Keeps the package index compact while opening a single package directly.
  Widget _buildPackage(BuildContext context, _PackageSection section) {
    final theme = Theme.of(context);
    final (:package, :entry, :label) = section;
    final name = package.name;
    final title = Row(
      children: [
        if (entry != null) ...[
          CatalogEntryAvatar(clients: widget.clients, entry: entry, size: 36),
          const SizedBox(width: 12),
        ],
        Expanded(
          child: Text(
            label,
            style: theme.textTheme.titleSmall?.copyWith(
              fontWeight: OperitFontWeight.bold,
              color: theme.colorScheme.onSurface,
            ),
          ),
        ),
      ],
    );
    final fields = [
      for (final env in package.env) _buildVariable(context, name, env),
    ];
    if (_packages.length == 1) {
      return Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [title, const SizedBox(height: 12), ...fields],
      );
    }
    return ExpansionTile(
      tilePadding: const EdgeInsets.symmetric(horizontal: 4),
      shape: const Border(),
      collapsedShape: const Border(),
      childrenPadding: const EdgeInsets.all(4),
      title: title,
      expandedCrossAxisAlignment: CrossAxisAlignment.stretch,
      children: fields,
    );
  }

  /// Shows declaration metadata without applying the declared default value.
  Widget _buildVariable(
    BuildContext context,
    String packageName,
    core_proxy.EnvVar env,
  ) {
    final l10n = context.l10n;
    final theme = Theme.of(context);
    final description = localizedText(env.description);
    return Padding(
      padding: const EdgeInsets.only(bottom: 12),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: <Widget>[
          Wrap(
            spacing: 8,
            crossAxisAlignment: WrapCrossAlignment.center,
            children: <Widget>[
              Text(env.name, style: theme.textTheme.labelLarge),
              Text(
                env.requiredValue
                    ? l10n.required
                    : l10n.packageEnvironmentOptional,
                style: theme.textTheme.labelSmall?.copyWith(
                  color: env.requiredValue
                      ? theme.colorScheme.error
                      : theme.colorScheme.onSurfaceVariant,
                ),
              ),
              if (env.defaultValue != null)
                Text(
                  l10n.packageEnvironmentDefault(env.defaultValue!),
                  style: theme.textTheme.bodySmall?.copyWith(
                    color: theme.colorScheme.primary,
                  ),
                ),
            ],
          ),
          if (description.trim().isNotEmpty)
            Text(
              description,
              maxLines: 2,
              overflow: TextOverflow.ellipsis,
              style: theme.textTheme.bodySmall,
            ),
          const SizedBox(height: 4),
          TextField(
            key: ValueKey<String>('package-env:$packageName:${env.name}'),
            controller: _controllers[(_owners[packageName]!, env.name)]!,
            enabled: !_saving,
            autofocus: widget.focusVariable == env.name,
            maxLines: 1,
            autocorrect: false,
            enableSuggestions: false,
            decoration: InputDecoration(
              isDense: true,
              border: const OutlineInputBorder(),
              hintText: env.requiredValue
                  ? l10n.packageEnvironmentInputRequired
                  : l10n.packageEnvironmentInputOptional,
            ),
          ),
        ],
      ),
    );
  }
}
