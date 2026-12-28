import 'package:operit2/l10n/AppLocalization.dart';
// ignore_for_file: file_names

import 'package:flutter/material.dart';
import 'package:operit_ui/operit_ui.dart' show OperitFontWeight;

import '../../../../core/proxy/generated/CoreProxyModels.g.dart' as core_proxy;
import '../../settings/components/SettingsControlStyles.dart';
import '../components/ExtensionEntryTiles.dart';
import '../components/StoreDetailKit.dart';
import '../components/StoreVisuals.dart';
import '../model/ExtensionCatalogController.dart';
import '../../../main/navigation/ToolPkgCodeUpdateRegistry.dart';

enum ExtensionGrouping { kind, location, status }

/// "我的扩展": what needs attention first, then every installed extension
/// grouped by kind, location or status.
class ExtensionsPane extends StatefulWidget {
  const ExtensionsPane({
    super.key,
    required this.controller,
    required this.query,
    required this.onAdd,
  });

  final ExtensionCatalogController controller;
  final String query;
  final VoidCallback onAdd;

  @override
  State<ExtensionsPane> createState() => _ExtensionsPaneState();
}

class _Group {
  const _Group({
    required this.id,
    required this.title,
    required this.icon,
    required this.entries,
    this.subtitle,
  });

  final String id;
  final String title;
  final IconData icon;
  final String? subtitle;
  final List<core_proxy.ExtensionCatalogEntry> entries;
}

class _ExtensionsPaneState extends State<ExtensionsPane> {
  ExtensionGrouping _grouping = ExtensionGrouping.kind;
  final Set<String> _revealed = <String>{};
  ToolPkgCodeUpdateRegistry? _codeRegistry;

  ExtensionCatalogController get _controller => widget.controller;

  @override
  void initState() {
    super.initState();
    _controller.addListener(_onChanged);
  }

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    final registry = ToolPkgCodeUpdateScope.of(context);
    if (!identical(registry, _codeRegistry)) {
      _codeRegistry?.removeListener(_onChanged);
      _codeRegistry = registry;
      registry.addListener(_onChanged);
    }
  }

  @override
  void dispose() {
    _controller.removeListener(_onChanged);
    _codeRegistry?.removeListener(_onChanged);
    super.dispose();
  }

  void _onChanged() {
    if (mounted) {
      setState(() {});
    }
  }

  void _setGrouping(ExtensionGrouping grouping) {
    if (grouping == _grouping) return;
    setState(() {
      _grouping = grouping;
      // Regrouping deals the rows out again.
      _revealed.clear();
    });
  }

  Future<void> _run(Future<void> Function() action) async {
    try {
      await action();
    } catch (error, stackTrace) {
      debugPrint('Extension action failed: $error\n$stackTrace');
      if (!mounted) return;
      ScaffoldMessenger.of(context).showSnackBar(
        SnackBar(content: Text('$error'), behavior: SnackBarBehavior.floating),
      );
    }
  }

  List<_Group> _groups(List<core_proxy.ExtensionCatalogEntry> entries) {
    List<core_proxy.ExtensionCatalogEntry> where(
      bool Function(core_proxy.ExtensionCatalogEntry entry) test,
    ) => entries.where(test).toList(growable: false);
    final groups = switch (_grouping) {
      ExtensionGrouping.kind => <_Group>[
        for (final kind in StoreKind.values)
          _Group(
            id: kind.id,
            title: kind.label,
            icon: kind.icon,
            subtitle: kind == StoreKind.mcp
                ? _mcpSummary(where((entry) => entry.kind == 'mcp'))
                : null,
            entries: where((entry) => entry.kind == kind.id),
          ),
      ],
      ExtensionGrouping.location => <_Group>[
        _Group(
          id: 'space',
          title: storeScopeLabel('space'),
          icon: storeScopeIcon('space'),
          subtitle: context.l10n.uiExtensionsPaneSubtitle,
          entries: where((entry) => entry.scope == 'space'),
        ),
        _Group(
          id: 'device',
          title: storeScopeLabel('device'),
          icon: storeScopeIcon('device'),
          subtitle: context.l10n.uiExtensionsPaneSubtitle2,
          entries: where((entry) => entry.scope == 'device'),
        ),
        _Group(
          id: 'localOnly',
          title: storeScopeLabel('localOnly'),
          icon: storeScopeIcon('localOnly'),
          subtitle: context.l10n.uiExtensionsPaneSubtitle3,
          entries: where((entry) => entry.scope == 'localOnly'),
        ),
      ],
      ExtensionGrouping.status => <_Group>[
        _Group(
          id: 'problem',
          title: context.l10n.uiExtensionsPaneTitle,
          icon: Icons.error_outline_rounded,
          entries: where(ExtensionCatalogController.hasProblem),
        ),
        _Group(
          id: 'enabled',
          title: context.l10n.uiExtensionEntryTilesLabel9,
          icon: Icons.toggle_on_outlined,
          entries: where(
            (entry) =>
                !ExtensionCatalogController.hasProblem(entry) &&
                ExtensionCatalogController.isEnabled(entry),
          ),
        ),
        _Group(
          id: 'disabled',
          title: context.l10n.uiExtensionEntryTilesLabel8,
          icon: Icons.toggle_off_outlined,
          entries: where(
            (entry) =>
                !ExtensionCatalogController.hasProblem(entry) &&
                !ExtensionCatalogController.isEnabled(entry),
          ),
        ),
      ],
    };
    return groups.where((group) => group.entries.isNotEmpty).toList();
  }

  static String? _mcpSummary(List<core_proxy.ExtensionCatalogEntry> servers) {
    if (servers.isEmpty) return null;
    final running = servers
        .where((entry) => entry.runtimeState == 'running')
        .length;
    final failed = servers
        .where((entry) => entry.runtimeState.startsWith('error:'))
        .length;
    return <String>[
      AppLocalizationContext.current.uiExtensionsPaneMcpSummary(
        (running).toString(),
      ),
      if (servers.length - running - failed > 0)
        AppLocalizationContext.current.uiExtensionsPaneMcpSummary2(
          (servers.length - running - failed).toString(),
        ),
      if (failed > 0)
        AppLocalizationContext.current.uiExtensionsPaneMcpSummary3(
          (failed).toString(),
        ),
    ].join(' · ');
  }

  @override
  Widget build(BuildContext context) {
    final snapshot = _controller.snapshot;
    if (snapshot == null) {
      final error = _controller.error;
      if (error != null) {
        return Center(
          child: Padding(
            padding: const EdgeInsets.all(24),
            child: ConstrainedBox(
              constraints: const BoxConstraints(maxWidth: 560),
              child: StoreNoticeCard(
                icon: Icons.error_outline_rounded,
                tone: StoreNoticeTone.error,
                title: context.l10n.uiExtensionsPaneTitle2,
                message: error,
                action: TextButton(
                  onPressed: _controller.refresh,
                  child: Text(context.l10n.retry),
                ),
              ),
            ),
          ),
        );
      }
      return const _LibrarySkeleton();
    }

    final query = widget.query.trim().toLowerCase();
    final visible = snapshot.installed
        .where(
          (entry) =>
              query.isEmpty ||
              <String>[
                entry.displayName,
                entry.id,
                entry.description,
                ...entry.authors,
              ].any((value) => value.toLowerCase().contains(query)),
        )
        .toList(growable: false);
    final problems = snapshot.installed
        .where(ExtensionCatalogController.hasProblem)
        .toList(growable: false);
    final updates = _controller.updatableEntries();
    final enabledCount = snapshot.installed
        .where(ExtensionCatalogController.isEnabled)
        .length;
    final groups = _groups(visible);
    final codeUpdates =
        _codeRegistry?.pending ?? const <ToolPkgPendingCodeUpdate>[];
    final showAttention =
        query.isEmpty &&
        (problems.isNotEmpty ||
            updates.isNotEmpty ||
            snapshot.diagnostics.isNotEmpty ||
            codeUpdates.isNotEmpty);

    return RefreshIndicator(
      onRefresh: _controller.refresh,
      child: LayoutBuilder(
        builder: (context, constraints) {
          final width = constraints.maxWidth;
          final padding = storeSliverPadding(
            width,
            maxWidth: 1080,
            gutter: width < 600 ? 16 : 24,
          );
          final grid = width >= 1024;
          var order = 0;
          return CustomScrollView(
            physics: const AlwaysScrollableScrollPhysics(),
            slivers: <Widget>[
              SliverPadding(
                padding: padding.copyWith(top: 12),
                sliver: SliverToBoxAdapter(
                  child: _SummaryBar(
                    total: snapshot.installed.length,
                    enabled: enabledCount,
                    checking: _controller.checkingUpdates,
                    lastCheck: _controller.lastUpdateCheck,
                    updates: updates.length,
                    onCheck: () => _run(_controller.checkUpdates),
                  ),
                ),
              ),
              if (showAttention)
                SliverPadding(
                  padding: padding.copyWith(top: 16),
                  sliver: SliverToBoxAdapter(
                    child: _AttentionBlock(
                      controller: _controller,
                      problems: problems,
                      updates: updates,
                      diagnostics: snapshot.diagnostics,
                      codeUpdateCount: codeUpdates.length,
                      onUpdateAll: () => _run(_controller.updateAll),
                      onShowDiagnostics: _showDiagnostics,
                      onShowCodeUpdates: _showCodeUpdates,
                      run: _run,
                    ),
                  ),
                ),
              SliverPadding(
                padding: padding.copyWith(top: 20, bottom: 4),
                sliver: SliverToBoxAdapter(
                  child: Align(
                    alignment: Alignment.centerLeft,
                    child: SettingsSegmentedSelector<ExtensionGrouping>(
                      value: _grouping,
                      onChanged: _setGrouping,
                      segments: <ButtonSegment<ExtensionGrouping>>[
                        ButtonSegment<ExtensionGrouping>(
                          value: ExtensionGrouping.kind,
                          icon: Icon(Icons.category_outlined, size: 16),
                          label: Text(context.l10n.uiExtensionsPaneLabel),
                        ),
                        ButtonSegment<ExtensionGrouping>(
                          value: ExtensionGrouping.location,
                          icon: Icon(Icons.hub_outlined, size: 16),
                          label: Text(context.l10n.uiExtensionsPaneLabel2),
                        ),
                        ButtonSegment<ExtensionGrouping>(
                          value: ExtensionGrouping.status,
                          icon: Icon(Icons.toggle_on_outlined, size: 16),
                          label: Text(context.l10n.uiExtensionsPaneLabel3),
                        ),
                      ],
                    ),
                  ),
                ),
              ),
              if (visible.isEmpty)
                SliverPadding(
                  padding: padding.copyWith(top: 32),
                  sliver: SliverToBoxAdapter(
                    child: _EmptyLibrary(
                      query: widget.query.trim(),
                      onAdd: widget.onAdd,
                    ),
                  ),
                )
              else
                for (final group in groups) ...<Widget>[
                  SliverPadding(
                    padding: padding.copyWith(top: 22),
                    sliver: SliverToBoxAdapter(
                      child: StoreSectionHeader(
                        icon: group.icon,
                        title: group.title,
                        count: group.entries.length,
                        subtitle: group.subtitle,
                      ),
                    ),
                  ),
                  if (grid)
                    SliverPadding(
                      padding: padding,
                      sliver: SliverGrid(
                        gridDelegate: SliverGridDelegateWithMaxCrossAxisExtent(
                          maxCrossAxisExtent: 400,
                          mainAxisExtent: 148 * storeTextScale(context),
                          crossAxisSpacing: 12,
                          mainAxisSpacing: 12,
                        ),
                        delegate: SliverChildListDelegate(<Widget>[
                          for (final entry in group.entries)
                            _entrance(
                              entry,
                              order++,
                              ExtensionCard(
                                controller: _controller,
                                entry: entry,
                                showKind: _grouping != ExtensionGrouping.kind,
                                showScope:
                                    _grouping != ExtensionGrouping.location,
                              ),
                            ),
                        ]),
                      ),
                    )
                  else
                    _groupedSliver(padding, <Widget>[
                      for (final entry in group.entries)
                        _entrance(
                          entry,
                          order++,
                          ExtensionListRow(
                            controller: _controller,
                            entry: entry,
                            showKind: _grouping != ExtensionGrouping.kind,
                            showScope: _grouping != ExtensionGrouping.location,
                            showEnabledState: false,
                            trailing: ExtensionEnableSwitch(
                              controller: _controller,
                              entry: entry,
                            ),
                          ),
                        ),
                    ]),
                ],
              const SliverToBoxAdapter(child: SizedBox(height: 56)),
            ],
          );
        },
      ),
    );
  }

  Widget _entrance(
    core_proxy.ExtensionCatalogEntry entry,
    int order,
    Widget child,
  ) {
    final key = ExtensionCatalogController.entryKey(entry);
    return StoreEntrance(
      key: ValueKey<String>('${_grouping.name}:$key'),
      index: order,
      animate: _revealed.add(key),
      child: child,
    );
  }

  /// A settings-style card around a lazily built list.
  Widget _groupedSliver(EdgeInsets padding, List<Widget> rows) {
    final colorScheme = Theme.of(context).colorScheme;
    return SliverPadding(
      padding: padding,
      sliver: DecoratedSliver(
        decoration: BoxDecoration(
          color: storeCardColor(colorScheme),
          borderRadius: storeCardRadius,
          border: Border.all(color: storeCardBorderColor(colorScheme)),
        ),
        sliver: SliverList.separated(
          itemCount: rows.length,
          itemBuilder: (context, index) =>
              Material(type: MaterialType.transparency, child: rows[index]),
          separatorBuilder: (context, index) => Divider(
            height: 1,
            thickness: 1,
            indent: 66,
            endIndent: 14,
            color: colorScheme.outlineVariant.withValues(alpha: 0.4),
          ),
        ),
      ),
    );
  }

  Future<void> _showDiagnostics() {
    return showModalBottomSheet<void>(
      context: context,
      showDragHandle: true,
      isScrollControlled: true,
      constraints: const BoxConstraints(maxWidth: 720),
      builder: (context) => ListenableBuilder(
        listenable: _controller,
        builder: (context, child) {
          final theme = Theme.of(context);
          final diagnostics =
              _controller.snapshot?.diagnostics ??
              const <core_proxy.ExtensionCatalogDiagnostic>[];
          return SafeArea(
            child: Padding(
              padding: const EdgeInsets.fromLTRB(20, 0, 20, 20),
              child: Column(
                mainAxisSize: MainAxisSize.min,
                crossAxisAlignment: CrossAxisAlignment.start,
                children: <Widget>[
                  Text(
                    context.l10n.uiExtensionsPaneChildren,
                    style: SettingsControlStyles.sectionTitleTextStyle(context),
                  ),
                  const SizedBox(height: 4),
                  Text(
                    context.l10n.uiExtensionsPaneChildren2,
                    style: theme.textTheme.bodySmall?.copyWith(
                      color: theme.colorScheme.onSurfaceVariant,
                    ),
                  ),
                  const SizedBox(height: 14),
                  if (diagnostics.isEmpty)
                    Text(
                      context.l10n.uiExtensionsPaneChildren3,
                      style: theme.textTheme.bodyMedium,
                    )
                  else
                    Flexible(
                      child: SingleChildScrollView(
                        child: StoreGroupedList(
                          children: <Widget>[
                            for (final diagnostic in diagnostics)
                              StoreListRow(
                                leading: StoreRowGlyph(
                                  icon: diagnostic.code == 'duplicate_scope'
                                      ? Icons.warning_amber_rounded
                                      : Icons.error_outline_rounded,
                                  color: diagnostic.code == 'duplicate_scope'
                                      ? theme.colorScheme.tertiary
                                      : theme.colorScheme.error,
                                ),
                                title: diagnostic.displayName,
                                subtitle:
                                    '${diagnostic.message}\n${diagnostic.sourcePath}',
                                trailing: _diagnosticAction(diagnostic),
                              ),
                          ],
                        ),
                      ),
                    ),
                ],
              ),
            ),
          );
        },
      ),
    );
  }

  /// Shows plugins whose installed code changed, with native reload actions.
  Future<void> _showCodeUpdates() {
    final registry = _codeRegistry ?? ToolPkgCodeUpdateScope.of(context);
    final reloadingKeys = <String>{};
    var reloadingAll = false;
    String? reloadError;
    return showModalBottomSheet<void>(
      context: context,
      showDragHandle: true,
      isScrollControlled: true,
      constraints: const BoxConstraints(maxWidth: 720),
      builder: (sheetContext) => StatefulBuilder(
        builder: (context, setSheetState) => ListenableBuilder(
          listenable: registry,
          builder: (context, child) {
            final theme = Theme.of(context);
            final updates = registry.pending;
            // Resolve display names from installed catalog entries when available.
            final installed = _controller.snapshot?.installed;
            String labelOf(ToolPkgPendingCodeUpdate item) {
              if (installed != null) {
                for (final entry in installed) {
                  if (entry.id == item.packageName &&
                      entry.displayName.trim().isNotEmpty) {
                    return entry.displayName;
                  }
                }
              }
              return item.displayName;
            }

            void maybeCloseSheetIfDone() {
              if (!context.mounted ||
                  reloadingAll ||
                  reloadingKeys.isNotEmpty) {
                return;
              }
              if (registry.pending.isNotEmpty) return;
              final route = ModalRoute.of(context);
              if (route != null &&
                  route.isCurrent &&
                  Navigator.of(context).canPop()) {
                Navigator.of(context).pop();
              }
            }

            Future<void> runOne(ToolPkgPendingCodeUpdate item) async {
              if (reloadingAll || reloadingKeys.isNotEmpty) return;
              setSheetState(() {
                reloadingKeys.add(item.packageName);
                reloadError = null;
              });
              try {
                await registry.reload(<String>[item.packageName]);
              } catch (error) {
                if (context.mounted) {
                  setSheetState(() => reloadError = error.toString());
                }
              } finally {
                if (context.mounted) {
                  setSheetState(() => reloadingKeys.remove(item.packageName));
                  maybeCloseSheetIfDone();
                }
              }
            }

            Future<void> runAll() async {
              if (reloadingAll || reloadingKeys.isNotEmpty || updates.isEmpty)
                return;
              setSheetState(() {
                reloadingAll = true;
                reloadError = null;
              });
              try {
                await registry.reloadAll();
              } catch (error) {
                if (context.mounted) {
                  setSheetState(() => reloadError = error.toString());
                }
              } finally {
                if (context.mounted) {
                  setSheetState(() => reloadingAll = false);
                  maybeCloseSheetIfDone();
                }
              }
            }

            return SafeArea(
              child: Padding(
                padding: const EdgeInsets.fromLTRB(20, 0, 20, 20),
                child: Column(
                  mainAxisSize: MainAxisSize.min,
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: <Widget>[
                    Text(
                      context.l10n.toolPkgCodeChangedSheetTitle,
                      style: SettingsControlStyles.sectionTitleTextStyle(
                        context,
                      ),
                    ),
                    const SizedBox(height: 4),
                    Text(
                      context.l10n.toolPkgCodeChangedSheetSubtitle,
                      style: theme.textTheme.bodySmall?.copyWith(
                        color: theme.colorScheme.onSurfaceVariant,
                      ),
                    ),
                    const SizedBox(height: 14),
                    if (reloadError != null) ...<Widget>[
                      Text(
                        reloadError!,
                        style: theme.textTheme.bodySmall?.copyWith(
                          color: theme.colorScheme.error,
                        ),
                      ),
                      const SizedBox(height: 8),
                    ],
                    if (updates.isEmpty)
                      Text(
                        context.l10n.uiExtensionsPaneChildren3,
                        style: theme.textTheme.bodyMedium,
                      )
                    else
                      Flexible(
                        child: SingleChildScrollView(
                          child: StoreGroupedList(
                            children: <Widget>[
                              for (final item in updates)
                                StoreListRow(
                                  leading: StoreRowGlyph(
                                    icon: Icons.extension_rounded,
                                    color: theme.colorScheme.primary,
                                  ),
                                  title: labelOf(item),
                                  subtitle: item.displayName == labelOf(item)
                                      ? null
                                      : item.packageName,
                                  trailing: StoreGetButton(
                                    label: context.l10n.toolPkgCodeReloadAction,
                                    prominent: true,
                                    compact: true,
                                    busy:
                                        reloadingAll ||
                                        reloadingKeys.isNotEmpty,
                                    onPressed: () => runOne(item),
                                  ),
                                ),
                            ],
                          ),
                        ),
                      ),
                    if (updates.length > 1) ...<Widget>[
                      const SizedBox(height: 12),
                      Align(
                        alignment: Alignment.centerRight,
                        child: FilledButton.tonalIcon(
                          onPressed: reloadingAll || reloadingKeys.isNotEmpty
                              ? null
                              : runAll,
                          icon: reloadingAll
                              ? const SizedBox.square(
                                  dimension: 16,
                                  child: CircularProgressIndicator(
                                    strokeWidth: 2,
                                  ),
                                )
                              : const Icon(Icons.refresh_rounded, size: 18),
                          label: Text(context.l10n.toolPkgCodeReloadAllAction),
                        ),
                      ),
                    ],
                  ],
                ),
              ),
            );
          },
        ),
      ),
    );
  }

  /// Offers removal for failed import records and installed failure sources.
  Widget _diagnosticAction(core_proxy.ExtensionCatalogDiagnostic diagnostic) {
    if (!diagnostic.canDelete) {
      return Tooltip(
        message: diagnostic.code == 'duplicate_scope'
            ? context.l10n.uiExtensionsPaneMessage
            : diagnostic.packageKind == 'skill'
            ? context.l10n.uiExtensionsPaneMessage2
            : context.l10n.uiExtensionsPaneMessage3,
        child: const Icon(Icons.info_outline_rounded),
      );
    }
    if (_controller.isBusy('diagnostic:${diagnostic.sourcePath}')) {
      return const SizedBox.square(
        dimension: 20,
        child: CircularProgressIndicator(strokeWidth: 2),
      );
    }
    return IconButton(
      tooltip: switch (diagnostic.code) {
        'import_failed' ||
        'market_import_failed' => context.l10n.uiExtensionsPaneTooltip,
        _ => context.l10n.uiExtensionsPaneTooltip2,
      },
      onPressed: () => _run(() => _controller.deleteDiagnostic(diagnostic)),
      icon: const Icon(Icons.delete_outline_rounded),
    );
  }
}

/// Counts and the update check on one line.
class _SummaryBar extends StatelessWidget {
  const _SummaryBar({
    required this.total,
    required this.enabled,
    required this.checking,
    required this.lastCheck,
    required this.updates,
    required this.onCheck,
  });

  final int total;
  final int enabled;
  final bool checking;
  final DateTime? lastCheck;
  final int updates;
  final VoidCallback onCheck;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final colorScheme = theme.colorScheme;
    final lastCheck = this.lastCheck;
    return Wrap(
      alignment: WrapAlignment.spaceBetween,
      crossAxisAlignment: WrapCrossAlignment.center,
      spacing: 12,
      runSpacing: 8,
      children: <Widget>[
        Text.rich(
          TextSpan(
            children: <InlineSpan>[
              TextSpan(
                text: '$total',
                style: theme.textTheme.headlineSmall?.copyWith(
                  fontWeight: OperitFontWeight.bold,
                  color: colorScheme.onSurface,
                ),
              ),
              TextSpan(text: context.l10n.uiExtensionsPaneText),
              TextSpan(
                text: '$enabled',
                style: TextStyle(
                  color: colorScheme.primary,
                  fontWeight: OperitFontWeight.bold,
                ),
              ),
              TextSpan(text: context.l10n.uiExtensionsPaneText2),
            ],
          ),
          style: theme.textTheme.bodyMedium?.copyWith(
            color: colorScheme.onSurfaceVariant,
          ),
        ),
        Row(
          mainAxisSize: MainAxisSize.min,
          children: <Widget>[
            if (lastCheck != null && !checking)
              Padding(
                padding: const EdgeInsets.only(right: 8),
                child: Text(
                  updates > 0
                      ? context.l10n.uiExtensionsPaneChild((updates).toString())
                      : context.l10n.uiExtensionsPaneChild2,
                  style: theme.textTheme.labelSmall?.copyWith(
                    color: colorScheme.onSurfaceVariant,
                  ),
                ),
              ),
            StoreGetButton(
              label: context.l10n.extensionsCheckUpdates,
              icon: Icons.refresh_rounded,
              busy: checking,
              onPressed: onCheck,
            ),
          ],
        ),
      ],
    );
  }
}

/// Problems, updates and load failures, each with its fix in place.
class _AttentionBlock extends StatelessWidget {
  const _AttentionBlock({
    required this.controller,
    required this.problems,
    required this.updates,
    required this.diagnostics,
    required this.codeUpdateCount,
    required this.onUpdateAll,
    required this.onShowDiagnostics,
    required this.onShowCodeUpdates,
    required this.run,
  });

  final ExtensionCatalogController controller;
  final List<core_proxy.ExtensionCatalogEntry> problems;
  final List<core_proxy.ExtensionCatalogEntry> updates;
  final List<core_proxy.ExtensionCatalogDiagnostic> diagnostics;
  final int codeUpdateCount;
  final VoidCallback onUpdateAll;
  final VoidCallback onShowDiagnostics;
  final VoidCallback onShowCodeUpdates;
  final Future<void> Function(Future<void> Function() action) run;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final count =
        problems.length +
        updates.length +
        diagnostics.length +
        (codeUpdateCount > 0 ? 1 : 0);
    final updating = updates.any(
      (entry) => controller.isBusy(ExtensionCatalogController.entryKey(entry)),
    );
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: <Widget>[
        StoreSectionHeader(
          icon: Icons.notifications_active_outlined,
          title: context.l10n.uiExtensionsPaneTitle,
          count: count,
          trailing: updates.length > 1
              ? TextButton.icon(
                  onPressed: updating ? null : onUpdateAll,
                  style: SettingsControlStyles.sectionTextButton(),
                  icon: const Icon(Icons.system_update_alt_rounded, size: 18),
                  label: Text(context.l10n.uiExtensionsPaneLabel4),
                )
              : null,
        ),
        StoreGroupedList(
          children: <Widget>[
            for (final entry in problems)
              ExtensionListRow(
                controller: controller,
                entry: entry,
                trailing: Icon(
                  Icons.chevron_right_rounded,
                  color: theme.colorScheme.onSurfaceVariant,
                ),
              ),
            for (final entry in updates)
              ExtensionListRow(
                controller: controller,
                entry: entry,
                trailing: StoreGetButton(
                  label: context.l10n.settingsModelCatalogRetry,
                  prominent: true,
                  busy: controller.isBusy(
                    ExtensionCatalogController.entryKey(entry),
                  ),
                  onPressed: () => run(() => controller.update(entry)),
                ),
              ),
            if (codeUpdateCount > 0)
              StoreListRow(
                leading: StoreRowGlyph(
                  icon: Icons.system_update_alt_rounded,
                  color: theme.colorScheme.primary,
                ),
                title: context.l10n.toolPkgCodeChangedAttentionTitle(
                  codeUpdateCount,
                ),
                trailing: const Icon(Icons.chevron_right_rounded),
                onTap: onShowCodeUpdates,
              ),
            if (diagnostics.isNotEmpty)
              StoreListRow(
                leading: StoreRowGlyph(
                  icon: Icons.report_gmailerrorred_rounded,
                  color: theme.colorScheme.tertiary,
                ),
                title: context.l10n.uiExtensionsPaneTitle3(
                  (diagnostics.length).toString(),
                ),
                subtitle: context.l10n.uiExtensionsPaneSubtitle4,
                trailing: const Icon(Icons.chevron_right_rounded),
                onTap: onShowDiagnostics,
              ),
          ],
        ),
      ],
    );
  }
}

class _EmptyLibrary extends StatelessWidget {
  const _EmptyLibrary({required this.query, required this.onAdd});

  final String query;
  final VoidCallback onAdd;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    return Center(
      child: Column(
        mainAxisSize: MainAxisSize.min,
        children: <Widget>[
          Icon(
            query.isEmpty ? Icons.extension_outlined : Icons.search_off_rounded,
            size: 40,
            color: theme.colorScheme.onSurfaceVariant,
          ),
          const SizedBox(height: 12),
          Text(
            query.isEmpty
                ? context.l10n.uiExtensionsPaneChildren4
                : context.l10n.uiExtensionsPaneChildren5((query).toString()),
            style: theme.textTheme.titleMedium?.copyWith(
              fontWeight: OperitFontWeight.bold,
            ),
          ),
          const SizedBox(height: 4),
          Text(
            query.isEmpty
                ? context.l10n.uiExtensionsPaneChildren6
                : context.l10n.uiExtensionsPaneChildren7,
            style: theme.textTheme.bodySmall?.copyWith(
              color: theme.colorScheme.onSurfaceVariant,
            ),
          ),
          if (query.isEmpty) ...<Widget>[
            const SizedBox(height: 14),
            FilledButton.tonalIcon(
              onPressed: onAdd,
              style: SettingsControlStyles.sectionFilledButton(),
              icon: const Icon(Icons.add_rounded, size: 18),
              label: Text(context.l10n.extensionsAdd),
            ),
          ],
        ],
      ),
    );
  }
}

class _LibrarySkeleton extends StatelessWidget {
  const _LibrarySkeleton();

  @override
  Widget build(BuildContext context) {
    // Scrollable so a large font scale cannot overflow the fixed layout.
    return ListView(
      physics: const NeverScrollableScrollPhysics(),
      padding: const EdgeInsets.fromLTRB(16, 16, 16, 0),
      children: <Widget>[
        StoreShimmer(
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: <Widget>[
              const StoreSkeletonBox(width: 200, height: 26),
              const SizedBox(height: 24),
              const StoreSkeletonBox(width: 240, height: 32, radius: 10),
              const SizedBox(height: 24),
              for (var index = 0; index < 5; index += 1)
                const Padding(
                  padding: EdgeInsets.symmetric(vertical: 10),
                  child: Row(
                    children: <Widget>[
                      StoreSkeletonBox(width: 40, height: 40, radius: 12),
                      SizedBox(width: 12),
                      Expanded(
                        child: Column(
                          crossAxisAlignment: CrossAxisAlignment.start,
                          children: <Widget>[
                            StoreSkeletonBox(width: 150, height: 14),
                            SizedBox(height: 8),
                            StoreSkeletonBox(width: 210, height: 11),
                          ],
                        ),
                      ),
                      SizedBox(width: 12),
                      StoreSkeletonBox(width: 44, height: 26, radius: 13),
                    ],
                  ),
                ),
            ],
          ),
        ),
      ],
    );
  }
}
