import 'package:operit2/l10n/AppLocalization.dart';
// ignore_for_file: file_names

import 'package:flutter/material.dart';
import 'package:http/http.dart' as http;
import 'package:operit_ui/operit_ui.dart'
    show OperitFontWeight, showOperitDialog;

import 'WorkspaceUserscriptMetadataParser.dart';
import 'WorkspaceUserscriptModels.dart';
import 'WorkspaceUserscriptStore.dart';
import '../../../../../../common/components/M3LoadingIndicator.dart';

class WorkspaceUserscriptSheet extends StatefulWidget {
  const WorkspaceUserscriptSheet({
    super.key,
    required this.store,
    required this.onChanged,
    required this.onReadWorkspaceTextFile,
    required this.onLoadMenuCommands,
    required this.onRunMenuCommand,
  });

  final WorkspaceUserscriptStore store;
  final VoidCallback onChanged;
  final Future<String> Function(String path) onReadWorkspaceTextFile;
  final Future<List<WorkspaceUserscriptMenuCommand>> Function()
  onLoadMenuCommands;
  final Future<void> Function(int index) onRunMenuCommand;

  @override
  State<WorkspaceUserscriptSheet> createState() =>
      _WorkspaceUserscriptSheetState();
}

class _WorkspaceUserscriptSheetState extends State<WorkspaceUserscriptSheet> {
  final TextEditingController _sourceController = TextEditingController();
  final TextEditingController _urlController = TextEditingController();
  final TextEditingController _workspacePathController =
      TextEditingController();
  bool _showInstall = false;
  bool _installingFromUrl = false;
  bool _installingFromWorkspace = false;
  final Set<String> _checkingUpdateIds = <String>{};
  late Future<List<WorkspaceUserscriptMenuCommand>> _menuCommandsFuture;

  /// Starts the menu query for the asynchronous menu section.
  @override
  void initState() {
    super.initState();
    _menuCommandsFuture = widget.onLoadMenuCommands();
  }

  @override
  void dispose() {
    _sourceController.dispose();
    _urlController.dispose();
    _workspacePathController.dispose();
    super.dispose();
  }

  /// Builds the userscript manager and its asynchronous page menu.
  @override
  Widget build(BuildContext context) {
    final scripts = widget.store.items;
    final logs = widget.store.logs;
    final pageRuns = widget.store.pageRuns;
    return SafeArea(
      child: Padding(
        padding: const EdgeInsets.all(12),
        child: Column(
          mainAxisSize: MainAxisSize.min,
          children: <Widget>[
            Row(
              children: <Widget>[
                Text(
                  context.l10n.scripts,
                  style: Theme.of(context).textTheme.titleMedium,
                ),
                const Spacer(),
                TextButton.icon(
                  onPressed: () => setState(() => _showInstall = !_showInstall),
                  icon: const Icon(Icons.add),
                  label: Text(context.l10n.localModelsInstall),
                ),
              ],
            ),
            if (_showInstall) ...<Widget>[
              const SizedBox(height: 8),
              TextField(
                controller: _urlController,
                decoration: InputDecoration(
                  hintText: 'https://example.com/script.user.js',
                  border: const OutlineInputBorder(),
                  suffixIcon: IconButton(
                    tooltip: context.l10n.uiWorkspaceUserscriptSheetTooltip,
                    onPressed: _installingFromUrl ? null : _installFromUrl,
                    icon: _installingFromUrl
                        ? const SizedBox(
                            width: 18,
                            height: 18,
                            child: M3LoadingIndicator(strokeWidth: 2),
                          )
                        : const Icon(Icons.download_outlined),
                  ),
                ),
              ),
              const SizedBox(height: 8),
              TextField(
                controller: _workspacePathController,
                decoration: InputDecoration(
                  hintText: 'scripts/example.user.js',
                  border: const OutlineInputBorder(),
                  suffixIcon: IconButton(
                    tooltip: context.l10n.uiWorkspaceUserscriptSheetTooltip2,
                    onPressed: _installingFromWorkspace
                        ? null
                        : _installFromWorkspaceFile,
                    icon: _installingFromWorkspace
                        ? const SizedBox(
                            width: 18,
                            height: 18,
                            child: M3LoadingIndicator(strokeWidth: 2),
                          )
                        : const Icon(Icons.file_open_outlined),
                  ),
                ),
              ),
              const SizedBox(height: 8),
              TextField(
                controller: _sourceController,
                minLines: 4,
                maxLines: 8,
                decoration: InputDecoration(
                  hintText: context.l10n.uiWorkspaceUserscriptSheetHintText,
                  border: OutlineInputBorder(),
                ),
              ),
              const SizedBox(height: 8),
              Align(
                alignment: Alignment.centerRight,
                child: FilledButton(
                  onPressed: _installFromSource,
                  child: Text(context.l10n.uiWorkspaceUserscriptSheetChild),
                ),
              ),
            ],
            const SizedBox(height: 8),
            Flexible(
              child: ListView(
                shrinkWrap: true,
                children: <Widget>[
                  _UserscriptMenuCommandSection(
                    commandsFuture: _menuCommandsFuture,
                    onRefresh: _loadMenuCommands,
                    onRun: (command) async {
                      await widget.onRunMenuCommand(command.index);
                      _loadMenuCommands();
                    },
                  ),
                  _UserscriptPageRunSection(pageRuns: pageRuns),
                  if (scripts.isEmpty)
                    Padding(
                      padding: EdgeInsets.all(18),
                      child: Text(
                        context.l10n.uiWorkspaceUserscriptSheetChild2,
                      ),
                    )
                  else
                    for (final script in scripts)
                      SwitchListTile(
                        value: script.enabled,
                        onChanged: (value) {
                          widget.store.setEnabled(script.id, value);
                          widget.onChanged();
                          setState(() {});
                        },
                        title: Text(
                          workspaceUserscriptDisplayName(
                            script.metadata,
                            script.source,
                            context.l10n,
                          ),
                        ),
                        subtitle: Text(
                          [
                            if (script.metadata.version.isNotEmpty)
                              script.metadata.version,
                            if (script.metadata.matches.isNotEmpty)
                              script.metadata.matches.join(', '),
                            if (script.knownGrants.isNotEmpty)
                              script.knownGrants.join(', '),
                            if (script.unknownGrants.isNotEmpty)
                              context.l10n.uiWorkspaceUserscriptSheetSubtitle(
                                (script.unknownGrants.join(', ')).toString(),
                              ),
                          ].join(' | '),
                        ),
                        secondary: _UserscriptItemActions(
                          checkingUpdate: _checkingUpdateIds.contains(
                            script.id,
                          ),
                          canCheckUpdate: widget.store.hasUpdateSource(script),
                          onCheckUpdate: () => _checkUpdate(script.id),
                          onRemove: () {
                            widget.store.remove(script.id);
                            widget.onChanged();
                            setState(() {});
                          },
                        ),
                      ),
                  if (logs.isNotEmpty) ...<Widget>[
                    const Divider(),
                    Padding(
                      padding: const EdgeInsets.symmetric(horizontal: 16),
                      child: Text(
                        context.l10n.uiWorkspaceUserscriptSheetChild3,
                        style: Theme.of(context).textTheme.labelLarge,
                      ),
                    ),
                    for (final log in logs.take(20))
                      ListTile(
                        dense: true,
                        leading: const Icon(Icons.notes, size: 18),
                        title: Text(log.scriptName),
                        subtitle: Text(log.message),
                      ),
                  ],
                ],
              ),
            ),
          ],
        ),
      ),
    );
  }

  Future<void> _installFromUrl() async {
    final url = _urlController.text.trim();
    if (url.isEmpty) {
      return;
    }
    setState(() => _installingFromUrl = true);
    final response = await http.get(Uri.parse(url));
    await _previewAndConfirmSource(response.body, sourceUrl: url);
    if (!mounted) {
      return;
    }
    setState(() {
      _installingFromUrl = false;
    });
  }

  Future<void> _installFromSource() async {
    final source = _sourceController.text;
    if (source.trim().isEmpty) {
      return;
    }
    await _previewAndConfirmSource(source);
  }

  Future<void> _installFromWorkspaceFile() async {
    final path = _workspacePathController.text.trim();
    if (path.isEmpty) {
      return;
    }
    setState(() => _installingFromWorkspace = true);
    final source = await widget.onReadWorkspaceTextFile(path);
    await _previewAndConfirmSource(source, sourceUrl: path);
    if (!mounted) {
      return;
    }
    setState(() => _installingFromWorkspace = false);
  }

  Future<void> _previewAndConfirmSource(
    String source, {
    String? sourceUrl,
  }) async {
    final preview = widget.store.createInstallPreview(
      source,
      sourceUrl: sourceUrl,
    );
    if (!mounted) {
      return;
    }
    final confirmed = await showOperitDialog<bool>(
      context: context,
      builder: (context) {
        return _UserscriptInstallPreviewDialog(preview: preview);
      },
    );
    if (confirmed != true) {
      return;
    }
    final item = widget.store.installFromPreview(preview);
    await widget.store.refreshDependencies(item.id);
    _sourceController.clear();
    _urlController.clear();
    _workspacePathController.clear();
    widget.onChanged();
    if (!mounted) {
      return;
    }
    setState(() => _showInstall = false);
  }

  /// Starts an explicit menu refresh observed by the menu section.
  void _loadMenuCommands() {
    if (!mounted) {
      return;
    }
    setState(() {
      _menuCommandsFuture = widget.onLoadMenuCommands();
    });
  }

  Future<void> _checkUpdate(String id) async {
    setState(() {
      _checkingUpdateIds.add(id);
    });
    await widget.store.checkAndInstallUpdate(id);
    widget.onChanged();
    if (!mounted) {
      return;
    }
    setState(() {
      _checkingUpdateIds.remove(id);
    });
  }
}

class _UserscriptItemActions extends StatelessWidget {
  const _UserscriptItemActions({
    required this.checkingUpdate,
    required this.canCheckUpdate,
    required this.onCheckUpdate,
    required this.onRemove,
  });

  final bool checkingUpdate;
  final bool canCheckUpdate;
  final VoidCallback onCheckUpdate;
  final VoidCallback onRemove;

  @override
  Widget build(BuildContext context) {
    return SizedBox(
      width: 74,
      child: Row(
        children: <Widget>[
          IconButton(
            tooltip: context.l10n.extensionsCheckUpdates,
            onPressed: canCheckUpdate && !checkingUpdate ? onCheckUpdate : null,
            icon: checkingUpdate
                ? const SizedBox(
                    width: 16,
                    height: 16,
                    child: M3LoadingIndicator(strokeWidth: 2),
                  )
                : const Icon(Icons.system_update_alt, size: 18),
            visualDensity: VisualDensity.compact,
            constraints: const BoxConstraints.tightFor(width: 34, height: 34),
            padding: EdgeInsets.zero,
          ),
          IconButton(
            tooltip: context.l10n.delete,
            onPressed: onRemove,
            icon: const Icon(Icons.delete_outline, size: 18),
            visualDensity: VisualDensity.compact,
            constraints: const BoxConstraints.tightFor(width: 34, height: 34),
            padding: EdgeInsets.zero,
          ),
        ],
      ),
    );
  }
}

class _UserscriptPageRunSection extends StatelessWidget {
  const _UserscriptPageRunSection({required this.pageRuns});

  final List<WorkspaceUserscriptPageRun> pageRuns;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    return Padding(
      padding: const EdgeInsets.only(bottom: 8),
      child: DecoratedBox(
        decoration: BoxDecoration(
          border: Border.all(color: theme.colorScheme.outlineVariant),
          borderRadius: BorderRadius.circular(8),
        ),
        child: Padding(
          padding: const EdgeInsets.all(12),
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: <Widget>[
              Text(
                context.l10n.uiWorkspaceUserscriptSheetChildren,
                style: theme.textTheme.labelLarge,
              ),
              const SizedBox(height: 6),
              if (pageRuns.isEmpty)
                Text(
                  context.l10n.uiWorkspaceUserscriptSheetChildren2,
                  style: theme.textTheme.bodySmall?.copyWith(
                    color: theme.colorScheme.onSurfaceVariant,
                  ),
                )
              else
                for (final run in pageRuns.take(8))
                  ListTile(
                    dense: true,
                    contentPadding: EdgeInsets.zero,
                    leading: Icon(
                      run.status == 'error'
                          ? Icons.error_outline
                          : Icons.check_circle_outline,
                      size: 20,
                      color: run.status == 'error'
                          ? theme.colorScheme.error
                          : theme.colorScheme.primary,
                    ),
                    title: Text(run.scriptName),
                    subtitle: Text(run.message),
                  ),
            ],
          ),
        ),
      ),
    );
  }
}

class _UserscriptMenuCommandSection extends StatelessWidget {
  /// Creates a page menu section that renders query failures explicitly.
  const _UserscriptMenuCommandSection({
    required this.commandsFuture,
    required this.onRefresh,
    required this.onRun,
  });

  final Future<List<WorkspaceUserscriptMenuCommand>> commandsFuture;
  final VoidCallback onRefresh;
  final Future<void> Function(WorkspaceUserscriptMenuCommand command) onRun;

  /// Renders loading, error, and successful menu query states separately.
  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    return Padding(
      padding: const EdgeInsets.only(bottom: 8),
      child: DecoratedBox(
        decoration: BoxDecoration(
          border: Border.all(color: theme.colorScheme.outlineVariant),
          borderRadius: BorderRadius.circular(8),
        ),
        child: Padding(
          padding: const EdgeInsets.fromLTRB(12, 8, 8, 8),
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: <Widget>[
              Row(
                children: <Widget>[
                  Text(
                    context.l10n.uiWorkspaceUserscriptSheetChildren3,
                    style: theme.textTheme.labelLarge,
                  ),
                  const Spacer(),
                  IconButton(
                    tooltip: context.l10n.uiWorkspaceUserscriptSheetTooltip3,
                    onPressed: onRefresh,
                    icon: const Icon(Icons.refresh, size: 18),
                    visualDensity: VisualDensity.compact,
                    constraints: const BoxConstraints.tightFor(
                      width: 32,
                      height: 32,
                    ),
                  ),
                ],
              ),
              FutureBuilder<List<WorkspaceUserscriptMenuCommand>>(
                future: commandsFuture,
                builder: (context, snapshot) {
                  if (snapshot.connectionState != ConnectionState.done) {
                    return const Padding(
                      padding: EdgeInsets.only(bottom: 6),
                      child: LinearProgressIndicator(),
                    );
                  }
                  if (snapshot.hasError) {
                    return Padding(
                      padding: const EdgeInsets.only(bottom: 6),
                      child: Text(
                        context.l10n.uiWorkspaceUserscriptSheetChild4(
                          (snapshot.error).toString(),
                        ),
                        style: theme.textTheme.bodySmall?.copyWith(
                          color: theme.colorScheme.error,
                        ),
                      ),
                    );
                  }
                  final commands = snapshot.requireData;
                  if (commands.isEmpty) {
                    return Padding(
                      padding: const EdgeInsets.only(bottom: 6),
                      child: Text(
                        context.l10n.uiWorkspaceUserscriptSheetChild5,
                        style: theme.textTheme.bodySmall?.copyWith(
                          color: theme.colorScheme.onSurfaceVariant,
                        ),
                      ),
                    );
                  }
                  return Column(
                    children: <Widget>[
                      for (final command in commands)
                        ListTile(
                          dense: true,
                          contentPadding: EdgeInsets.zero,
                          leading: const Icon(
                            Icons.play_arrow_outlined,
                            size: 20,
                          ),
                          title: Text(command.caption),
                          subtitle: Text(command.scriptName),
                          onTap: () => onRun(command),
                        ),
                    ],
                  );
                },
              ),
            ],
          ),
        ),
      ),
    );
  }
}

class _UserscriptInstallPreviewDialog extends StatelessWidget {
  const _UserscriptInstallPreviewDialog({required this.preview});

  final WorkspaceUserscriptInstallPreview preview;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final metadata = preview.metadata;
    return AlertDialog(
      title: Text(context.l10n.uiWorkspaceUserscriptSheetChild),
      content: SizedBox(
        width: 420,
        child: SingleChildScrollView(
          child: Column(
            mainAxisSize: MainAxisSize.min,
            crossAxisAlignment: CrossAxisAlignment.start,
            children: <Widget>[
              Text(
                workspaceUserscriptDisplayName(
                  metadata,
                  preview.source,
                  context.l10n,
                ),
                style: theme.textTheme.titleMedium?.copyWith(
                  fontWeight: OperitFontWeight.bold,
                ),
              ),
              if (metadata.description.isNotEmpty) ...<Widget>[
                const SizedBox(height: 6),
                Text(metadata.description),
              ],
              const SizedBox(height: 12),
              _PreviewLine(
                label: context.l10n.version,
                value: metadata.version,
              ),
              _PreviewLine(
                label: context.l10n.uiWorkspaceUserscriptSheetLabel,
                value: metadata.namespace,
              ),
              if (metadata.author.isNotEmpty)
                _PreviewLine(
                  label: context.l10n.author,
                  value: metadata.author,
                ),
              if (preview.sourceUrl != null)
                _PreviewLine(
                  label: context.l10n.source,
                  value: preview.sourceUrl!,
                ),
              const SizedBox(height: 12),
              _PreviewChips(
                label: context.l10n.uiWorkspaceUserscriptSheetLabel2,
                values: metadata.matches,
              ),
              _PreviewChips(
                label: context.l10n.uiWorkspaceUserscriptSheetLabel3,
                values: metadata.includes,
              ),
              _PreviewChips(
                label: context.l10n.uiWorkspaceUserscriptSheetLabel4,
                values: metadata.excludes,
              ),
              _PreviewChips(
                label: context.l10n.settingsRuntimeConnect,
                values: metadata.connects,
              ),
              _PreviewChips(
                label: context.l10n.settingsModelCapabilities,
                values: preview.knownGrants,
              ),
              _PreviewChips(
                label: context.l10n.uiWorkspaceUserscriptSheetLabel5,
                values: preview.unknownGrants,
              ),
              if (preview.blockedReasons.isNotEmpty) ...<Widget>[
                const SizedBox(height: 10),
                DecoratedBox(
                  decoration: BoxDecoration(
                    color: theme.colorScheme.errorContainer,
                    borderRadius: BorderRadius.circular(8),
                  ),
                  child: Padding(
                    padding: const EdgeInsets.all(10),
                    child: Column(
                      crossAxisAlignment: CrossAxisAlignment.start,
                      children: <Widget>[
                        Text(
                          context.l10n.uiWorkspaceUserscriptSheetChildren4,
                          style: theme.textTheme.labelLarge?.copyWith(
                            color: theme.colorScheme.onErrorContainer,
                          ),
                        ),
                        const SizedBox(height: 6),
                        for (final reason in preview.blockedReasons)
                          Text(
                            reason,
                            style: theme.textTheme.bodySmall?.copyWith(
                              color: theme.colorScheme.onErrorContainer,
                            ),
                          ),
                      ],
                    ),
                  ),
                ),
              ],
            ],
          ),
        ),
      ),
      actions: <Widget>[
        TextButton(
          onPressed: () => Navigator.of(context).pop(false),
          child: Text(context.l10n.cancel),
        ),
        FilledButton(
          onPressed: () => Navigator.of(context).pop(true),
          child: Text(context.l10n.localModelsInstall),
        ),
      ],
    );
  }
}

class _PreviewLine extends StatelessWidget {
  const _PreviewLine({required this.label, required this.value});

  final String label;
  final String value;

  @override
  Widget build(BuildContext context) {
    if (value.isEmpty) {
      return const SizedBox.shrink();
    }
    final theme = Theme.of(context);
    return Padding(
      padding: const EdgeInsets.only(bottom: 4),
      child: Text('$label：$value', style: theme.textTheme.bodySmall),
    );
  }
}

class _PreviewChips extends StatelessWidget {
  const _PreviewChips({required this.label, required this.values});

  final String label;
  final List<String> values;

  @override
  Widget build(BuildContext context) {
    if (values.isEmpty) {
      return const SizedBox.shrink();
    }
    final theme = Theme.of(context);
    return Padding(
      padding: const EdgeInsets.only(bottom: 8),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: <Widget>[
          Text(label, style: theme.textTheme.labelMedium),
          const SizedBox(height: 4),
          Wrap(
            spacing: 6,
            runSpacing: 6,
            children: <Widget>[
              for (final value in values)
                Chip(label: Text(value), visualDensity: VisualDensity.compact),
            ],
          ),
        ],
      ),
    );
  }
}
