// ignore_for_file: file_names

import 'dart:async';
import 'dart:ui' as ui;

import 'package:flutter/material.dart';
import 'package:operit_ui/operit_ui.dart' show OperitFontWeight;
import 'package:flutter/services.dart';

import '../../../../core/bridge/ProxyCoreRuntimeBridge.dart';
import '../../../../core/proxy/generated/CoreProxyClients.g.dart';
import '../../../../l10n/generated/app_localizations.dart';
import '../../../common/components/M3LoadingIndicator.dart';
import '../components/SettingsSatinControls.dart';
import 'TerminalProfilesSettings.dart';
import 'WorkspaceSettingsSection.dart';

class WorkspaceSettingsPanel extends StatefulWidget {
  const WorkspaceSettingsPanel({super.key, GeneratedCoreProxyClients? clients})
    : clients =
          clients ?? const GeneratedCoreProxyClients(ProxyCoreRuntimeBridge());

  final GeneratedCoreProxyClients clients;

  @override
  State<WorkspaceSettingsPanel> createState() => _WorkspaceSettingsPanelState();
}

class _WorkspaceSettingsPanelState extends State<WorkspaceSettingsPanel> {
  Future<_WorkspaceSettingsData>? _future;
  final Set<String> _selectedWorkspaceNames = <String>{};
  bool _deleteInProgress = false;

  @override
  void initState() {
    super.initState();
    _future = _load();
  }

  Future<_WorkspaceSettingsData> _load() async {
    final summary = await widget.clients.application
        .workspaceService()
        .workspaceManagementSummary();

    return _WorkspaceSettingsData(
      chatHistoryCount: summary.chatHistoryCount,
      boundChatCount: summary.boundChatCount,
      workspaceRoot: summary.workspaceRoot,
      unboundWorkspaces: summary.unboundWorkspaces
          .map(
            (workspace) => _UnboundWorkspaceInfo(
              name: workspace.name,
              fullPath: workspace.fullPath,
            ),
          )
          .toList(growable: false),
    );
  }

  Future<void> _confirmDeleteSelected() async {
    final confirmed = await showDialog<bool>(
      context: context,
      builder: (context) {
        final l10n = AppLocalizations.of(context)!;
        return AlertDialog(
          title: Text(l10n.settingsWorkspaceConfirmDeleteTitle),
          content: Text(
            l10n.settingsWorkspaceDeleteConfirmation(
              _selectedWorkspaceNames.length,
            ),
          ),
          actions: <Widget>[
            TextButton(
              onPressed: _deleteInProgress
                  ? null
                  : () => Navigator.of(context).pop(false),
              child: Text(l10n.cancel),
            ),
            TextButton(
              onPressed: _deleteInProgress
                  ? null
                  : () => Navigator.of(context).pop(true),
              style: TextButton.styleFrom(
                foregroundColor: Theme.of(context).colorScheme.error,
              ),
              child: Text(l10n.delete),
            ),
          ],
        );
      },
    );
    if (confirmed != true) {
      return;
    }
    await _deleteSelectedWorkspaces();
  }

  Future<void> _deleteSelectedWorkspaces() async {
    final l10n = AppLocalizations.of(context)!;
    final targets = Set<String>.from(_selectedWorkspaceNames);
    setState(() => _deleteInProgress = true);
    try {
      await widget.clients.application
          .workspaceService()
          .deleteUnboundWorkspaces(workspaceNames: targets.toList());
      if (!mounted) {
        return;
      }
      setState(() {
        _selectedWorkspaceNames.clear();
        _future = _load();
      });
    } catch (error) {
      if (!mounted) {
        return;
      }
      ScaffoldMessenger.of(context).showSnackBar(
        SnackBar(content: Text(l10n.settingsWorkspaceDeleteFailed('$error'))),
      );
    } finally {
      if (mounted) {
        setState(() => _deleteInProgress = false);
      }
    }
  }

  void _selectAll(List<_UnboundWorkspaceInfo> workspaces) {
    setState(() {
      _selectedWorkspaceNames
        ..clear()
        ..addAll(workspaces.map((workspace) => workspace.name));
    });
  }

  void _clearSelected() {
    setState(() => _selectedWorkspaceNames.clear());
  }

  void _setWorkspaceSelected(String workspaceName, bool selected) {
    if (_deleteInProgress) {
      return;
    }
    setState(() {
      if (selected) {
        _selectedWorkspaceNames.add(workspaceName);
      } else {
        _selectedWorkspaceNames.remove(workspaceName);
      }
    });
  }

  @override
  Widget build(BuildContext context) {
    final l10n = AppLocalizations.of(context)!;
    return FutureBuilder<_WorkspaceSettingsData>(
      future: _future,
      builder: (context, snapshot) {
        if (snapshot.hasError) {
          Error.throwWithStackTrace(snapshot.error!, snapshot.stackTrace!);
        }
        final data = snapshot.data;
        if (data == null) {
          return const M3LoadingPane();
        }
        return LayoutBuilder(
          builder: (context, constraints) {
            final isWide = constraints.maxWidth >= 760;

            final overviewCard = WorkspaceSettingsSection(
              icon: Icons.account_tree_outlined,
              title: l10n.settingsWorkspaceBoundOverview,
              description: l10n.settingsWorkspaceBoundOverviewDescription,
              margin: isWide
                  ? EdgeInsets.zero
                  : const EdgeInsets.only(bottom: 10),
              children: <Widget>[
                _BoundChatsMetricTile(
                  label: l10n.settingsWorkspaceBoundChats,
                  boundCount: data.boundChatCount,
                  totalCount: data.chatHistoryCount,
                ),
                const SizedBox(height: 8),
                _WorkspaceRootPathTile(
                  label: l10n.settingsWorkspaceInternalRoot,
                  path: data.workspaceRoot,
                  copyTooltip: l10n.workspaceFileCopy,
                ),
              ],
            );

            final unboundCard = _UnboundWorkspaceCard(
              workspaces: data.unboundWorkspaces,
              selectedWorkspaceNames: _selectedWorkspaceNames,
              deleteInProgress: _deleteInProgress,
              margin: EdgeInsets.zero,
              onSelectAll: () => _selectAll(data.unboundWorkspaces),
              onClearSelected: _clearSelected,
              onSelectionChange: _setWorkspaceSelected,
              onDeleteSelected: _confirmDeleteSelected,
            );

            return ListView(
              padding: const EdgeInsets.fromLTRB(16, 12, 16, 20),
              children: <Widget>[
                TerminalProfilesSettings(clients: widget.clients),
                if (isWide)
                  Row(
                    crossAxisAlignment: CrossAxisAlignment.start,
                    children: <Widget>[
                      Expanded(flex: 5, child: overviewCard),
                      const SizedBox(width: 10),
                      Expanded(flex: 6, child: unboundCard),
                    ],
                  )
                else ...<Widget>[overviewCard, unboundCard],
              ],
            );
          },
        );
      },
    );
  }
}

class _WorkspaceSettingsData {
  const _WorkspaceSettingsData({
    required this.chatHistoryCount,
    required this.boundChatCount,
    required this.workspaceRoot,
    required this.unboundWorkspaces,
  });

  final int chatHistoryCount;
  final int boundChatCount;
  final String workspaceRoot;
  final List<_UnboundWorkspaceInfo> unboundWorkspaces;
}

class _UnboundWorkspaceInfo {
  const _UnboundWorkspaceInfo({required this.name, required this.fullPath});

  final String name;
  final String fullPath;
}

class _BoundChatsMetricTile extends StatelessWidget {
  const _BoundChatsMetricTile({
    required this.label,
    required this.boundCount,
    required this.totalCount,
  });

  final String label;
  final int boundCount;
  final int totalCount;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    final isDark = theme.brightness == Brightness.dark;
    final satin = SettingsSatinPalette.of(theme);
    final ratio = totalCount > 0
        ? (boundCount / totalCount).clamp(0.0, 1.0)
        : 0.0;

    return DecoratedBox(
      decoration: BoxDecoration(
        color: satin.trackFill.withValues(alpha: isDark ? 0.62 : 0.78),
        borderRadius: BorderRadius.circular(11),
        border: Border.all(
          color: satin.trackBorder.withValues(alpha: 0.48),
          width: 0.8,
        ),
      ),
      child: Padding(
        padding: const EdgeInsets.fromLTRB(12, 10, 12, 10),
        child: Row(
          children: <Widget>[
            _WorkspaceGlyphBadge(
              painter: _WorkspaceBoundGlyphPainter(
                color: boundCount > 0
                    ? scheme.primary
                    : scheme.onSurfaceVariant.withValues(alpha: 0.82),
              ),
              highlighted: boundCount > 0,
            ),
            const SizedBox(width: 11),
            Expanded(
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.start,
                mainAxisSize: MainAxisSize.min,
                children: <Widget>[
                  Text(
                    label,
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                    style: TextStyle(
                      fontSize: 13,
                      fontWeight: OperitFontWeight.medium,
                      color: scheme.onSurface,
                    ),
                  ),
                  const SizedBox(height: 6),
                  ClipRRect(
                    borderRadius: BorderRadius.circular(3),
                    child: SizedBox(
                      height: 3.5,
                      child: Stack(
                        fit: StackFit.expand,
                        children: <Widget>[
                          ColoredBox(
                            color: scheme.onSurface.withValues(
                              alpha: isDark ? 0.08 : 0.09,
                            ),
                          ),
                          FractionallySizedBox(
                            alignment: AlignmentDirectional.centerStart,
                            widthFactor: ratio,
                            child: ColoredBox(
                              color: scheme.primary.withValues(alpha: 0.85),
                            ),
                          ),
                        ],
                      ),
                    ),
                  ),
                ],
              ),
            ),
            const SizedBox(width: 14),
            DecoratedBox(
              decoration: BoxDecoration(
                color: scheme.surface.withValues(alpha: isDark ? 0.50 : 0.78),
                borderRadius: BorderRadius.circular(8),
                border: Border.all(
                  color: satin.trackBorder.withValues(alpha: 0.45),
                  width: 0.75,
                ),
              ),
              child: Padding(
                padding: const EdgeInsets.symmetric(horizontal: 9, vertical: 5),
                child: Text(
                  '$boundCount / $totalCount',
                  style: TextStyle(
                    fontSize: 12.5,
                    fontWeight: OperitFontWeight.medium,
                    fontFeatures: const <ui.FontFeature>[
                      ui.FontFeature.tabularFigures(),
                    ],
                    color: boundCount > 0
                        ? scheme.primary
                        : scheme.onSurface.withValues(alpha: 0.86),
                  ),
                ),
              ),
            ),
          ],
        ),
      ),
    );
  }
}

class _WorkspaceRootPathTile extends StatelessWidget {
  const _WorkspaceRootPathTile({
    required this.label,
    required this.path,
    required this.copyTooltip,
  });

  final String label;
  final String path;
  final String copyTooltip;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    final isDark = theme.brightness == Brightness.dark;
    final satin = SettingsSatinPalette.of(theme);

    return DecoratedBox(
      decoration: BoxDecoration(
        color: satin.trackFill.withValues(alpha: isDark ? 0.56 : 0.72),
        borderRadius: BorderRadius.circular(11),
        border: Border.all(
          color: satin.trackBorder.withValues(alpha: 0.44),
          width: 0.8,
        ),
      ),
      child: Padding(
        padding: const EdgeInsets.fromLTRB(12, 9, 8, 9),
        child: Row(
          children: <Widget>[
            Expanded(
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.start,
                mainAxisSize: MainAxisSize.min,
                children: <Widget>[
                  Text(
                    label,
                    style: TextStyle(
                      fontSize: 11.5,
                      fontWeight: OperitFontWeight.medium,
                      color: scheme.onSurfaceVariant.withValues(alpha: 0.80),
                    ),
                  ),
                  const SizedBox(height: 3),
                  SelectableText(
                    path,
                    style: TextStyle(
                      fontSize: 12.5,
                      fontFamily: 'monospace',
                      color: scheme.onSurface.withValues(alpha: 0.90),
                    ),
                  ),
                ],
              ),
            ),
            const SizedBox(width: 6),
            _CopyPathButton(text: path, tooltip: copyTooltip),
          ],
        ),
      ),
    );
  }
}

class _CopyPathButton extends StatefulWidget {
  const _CopyPathButton({required this.text, required this.tooltip});

  final String text;
  final String tooltip;

  @override
  State<_CopyPathButton> createState() => _CopyPathButtonState();
}

class _CopyPathButtonState extends State<_CopyPathButton> {
  bool _copied = false;
  Timer? _resetTimer;

  @override
  void dispose() {
    _resetTimer?.cancel();
    super.dispose();
  }

  Future<void> _copy() async {
    await Clipboard.setData(ClipboardData(text: widget.text));
    if (!mounted) {
      return;
    }
    _resetTimer?.cancel();
    setState(() => _copied = true);
    _resetTimer = Timer(const Duration(milliseconds: 1500), () {
      if (mounted) {
        setState(() => _copied = false);
      }
    });
  }

  @override
  Widget build(BuildContext context) {
    final scheme = Theme.of(context).colorScheme;
    return IconButton(
      style: IconButton.styleFrom(
        minimumSize: const Size(30, 30),
        fixedSize: const Size(30, 30),
        padding: EdgeInsets.zero,
        iconSize: 15.5,
        foregroundColor: _copied
            ? scheme.primary
            : scheme.onSurfaceVariant.withValues(alpha: 0.76),
      ),
      tooltip: widget.tooltip,
      onPressed: _copy,
      icon: AnimatedSwitcher(
        duration: const Duration(milliseconds: 160),
        transitionBuilder: (child, animation) =>
            FadeTransition(opacity: animation, child: child),
        child: Icon(
          _copied ? Icons.check_rounded : Icons.copy_rounded,
          key: ValueKey<bool>(_copied),
        ),
      ),
    );
  }
}

class _UnboundWorkspaceCard extends StatelessWidget {
  const _UnboundWorkspaceCard({
    required this.workspaces,
    required this.selectedWorkspaceNames,
    required this.deleteInProgress,
    required this.margin,
    required this.onSelectAll,
    required this.onClearSelected,
    required this.onSelectionChange,
    required this.onDeleteSelected,
  });

  final List<_UnboundWorkspaceInfo> workspaces;
  final Set<String> selectedWorkspaceNames;
  final bool deleteInProgress;
  final EdgeInsetsGeometry margin;
  final VoidCallback onSelectAll;
  final VoidCallback onClearSelected;
  final void Function(String workspaceName, bool selected) onSelectionChange;
  final VoidCallback onDeleteSelected;

  @override
  Widget build(BuildContext context) {
    final l10n = AppLocalizations.of(context)!;
    final theme = Theme.of(context);
    final colorScheme = theme.colorScheme;
    final isDark = theme.brightness == Brightness.dark;
    final satin = SettingsSatinPalette.of(theme);

    return WorkspaceSettingsSection(
      icon: Icons.folder_delete_outlined,
      title: l10n.settingsWorkspaceUnboundTitle,
      description: l10n.settingsWorkspaceUnboundSubtitle,
      margin: margin,
      action: workspaces.isEmpty
          ? null
          : DecoratedBox(
              decoration: BoxDecoration(
                color: satin.trackFill.withValues(alpha: 0.72),
                borderRadius: BorderRadius.circular(8),
                border: Border.all(
                  color: satin.trackBorder.withValues(alpha: 0.48),
                  width: 0.8,
                ),
              ),
              child: Padding(
                padding: const EdgeInsets.symmetric(horizontal: 8, vertical: 3.5),
                child: Text(
                  '${selectedWorkspaceNames.length} / ${workspaces.length}',
                  style: TextStyle(
                    fontSize: 11.5,
                    fontWeight: OperitFontWeight.medium,
                    fontFeatures: const <ui.FontFeature>[
                      ui.FontFeature.tabularFigures(),
                    ],
                    color: selectedWorkspaceNames.isNotEmpty
                        ? colorScheme.primary
                        : colorScheme.onSurfaceVariant,
                  ),
                ),
              ),
            ),
      children: <Widget>[
        if (workspaces.isEmpty)
          DecoratedBox(
            decoration: BoxDecoration(
              color: satin.trackFill.withValues(alpha: isDark ? 0.56 : 0.74),
              borderRadius: BorderRadius.circular(11),
              border: Border.all(
                color: satin.trackBorder.withValues(alpha: 0.44),
                width: 0.8,
              ),
            ),
            child: Padding(
              padding: const EdgeInsets.fromLTRB(12, 11, 12, 11),
              child: Row(
                children: <Widget>[
                  _WorkspaceGlyphBadge(
                    painter: _WorkspaceCleanGlyphPainter(
                      color: colorScheme.primary.withValues(alpha: 0.85),
                    ),
                    highlighted: false,
                  ),
                  const SizedBox(width: 11),
                  Expanded(
                    child: Text(
                      l10n.settingsWorkspaceNoUnbound,
                      style: TextStyle(
                        fontSize: 12.5,
                        color: colorScheme.onSurfaceVariant.withValues(
                          alpha: 0.88,
                        ),
                      ),
                    ),
                  ),
                ],
              ),
            ),
          )
        else ...<Widget>[
          Row(
            children: <Widget>[
              Expanded(
                child: Text(
                  l10n.settingsWorkspaceSelectedCount(
                    selectedWorkspaceNames.length,
                    workspaces.length,
                  ),
                  style: TextStyle(
                    fontSize: 12.5,
                    fontWeight: OperitFontWeight.medium,
                    color: colorScheme.onSurface,
                  ),
                ),
              ),
              TextButton(
                style: TextButton.styleFrom(
                  minimumSize: const Size(0, 30),
                  padding: const EdgeInsets.symmetric(
                    horizontal: 10,
                    vertical: 4,
                  ),
                  textStyle: const TextStyle(
                    fontSize: 12,
                    fontWeight: OperitFontWeight.medium,
                  ),
                ),
                onPressed: deleteInProgress ? null : onSelectAll,
                child: Text(l10n.settingsWorkspaceSelectAllCurrentList),
              ),
              TextButton(
                style: TextButton.styleFrom(
                  minimumSize: const Size(0, 30),
                  padding: const EdgeInsets.symmetric(
                    horizontal: 10,
                    vertical: 4,
                  ),
                  textStyle: const TextStyle(
                    fontSize: 12,
                    fontWeight: OperitFontWeight.medium,
                  ),
                ),
                onPressed: selectedWorkspaceNames.isEmpty || deleteInProgress
                    ? null
                    : onClearSelected,
                child: Text(l10n.settingsWorkspaceClearAll),
              ),
            ],
          ),
          const SizedBox(height: 8),
          DecoratedBox(
            decoration: BoxDecoration(
              color: satin.trackFill.withValues(alpha: isDark ? 0.68 : 0.82),
              borderRadius: BorderRadius.circular(11),
              border: Border.all(
                color: satin.trackBorder.withValues(alpha: 0.52),
                width: 0.8,
              ),
            ),
            child: ClipRRect(
              borderRadius: BorderRadius.circular(11),
              child: ConstrainedBox(
                constraints: const BoxConstraints(maxHeight: 300),
                child: ListView.separated(
                  shrinkWrap: true,
                  itemCount: workspaces.length,
                  separatorBuilder: (context, index) => Divider(
                    height: 0.8,
                    thickness: 0.8,
                    color: colorScheme.outlineVariant.withValues(alpha: 0.14),
                  ),
                  itemBuilder: (context, index) {
                    final workspace = workspaces[index];
                    return _UnboundWorkspaceRow(
                      workspaceInfo: workspace,
                      selected: selectedWorkspaceNames.contains(workspace.name),
                      deleteInProgress: deleteInProgress,
                      onSelectionChange: (selected) =>
                          onSelectionChange(workspace.name, selected),
                    );
                  },
                ),
              ),
            ),
          ),
          const SizedBox(height: 12),
          Align(
            alignment: AlignmentDirectional.centerEnd,
            child: FilledButton.icon(
              onPressed: selectedWorkspaceNames.isEmpty || deleteInProgress
                  ? null
                  : onDeleteSelected,
              style: FilledButton.styleFrom(
                backgroundColor: colorScheme.error.withValues(
                  alpha: isDark ? 0.88 : 0.94,
                ),
                foregroundColor: colorScheme.onError,
                shape: RoundedRectangleBorder(
                  borderRadius: BorderRadius.circular(10),
                ),
                padding: const EdgeInsets.symmetric(
                  horizontal: 14,
                  vertical: 10,
                ),
              ),
              icon: deleteInProgress
                  ? SizedBox(
                      width: 16,
                      height: 16,
                      child: CircularProgressIndicator(
                        strokeWidth: 2,
                        color: colorScheme.onError,
                      ),
                    )
                  : const Icon(Icons.delete_outline, size: 17),
              label: Text(
                l10n.settingsWorkspaceDeleteSelected(
                  selectedWorkspaceNames.length,
                ),
              ),
            ),
          ),
        ],
      ],
    );
  }
}

class _UnboundWorkspaceRow extends StatelessWidget {
  const _UnboundWorkspaceRow({
    required this.workspaceInfo,
    required this.selected,
    required this.deleteInProgress,
    required this.onSelectionChange,
  });

  final _UnboundWorkspaceInfo workspaceInfo;
  final bool selected;
  final bool deleteInProgress;
  final ValueChanged<bool> onSelectionChange;

  @override
  Widget build(BuildContext context) {
    final l10n = AppLocalizations.of(context)!;
    final colorScheme = Theme.of(context).colorScheme;
    final isDark = Theme.of(context).brightness == Brightness.dark;

    return Material(
      color: selected
          ? colorScheme.primary.withValues(alpha: isDark ? 0.08 : 0.06)
          : Colors.transparent,
      child: InkWell(
        onTap: deleteInProgress ? null : () => onSelectionChange(!selected),
        child: Padding(
          padding: const EdgeInsets.symmetric(horizontal: 10, vertical: 9),
          child: Row(
            children: <Widget>[
              Checkbox(
                value: selected,
                onChanged: deleteInProgress
                    ? null
                    : (value) => onSelectionChange(value == true),
              ),
              const SizedBox(width: 8),
              Expanded(
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: <Widget>[
                    Text(
                      workspaceInfo.name,
                      maxLines: 1,
                      overflow: TextOverflow.ellipsis,
                      style: TextStyle(
                        fontSize: 13,
                        fontWeight: OperitFontWeight.medium,
                        color: colorScheme.onSurface,
                      ),
                    ),
                    const SizedBox(height: 2),
                    Text(
                      l10n.settingsWorkspaceNotUsedByAnyChat,
                      style: TextStyle(
                        fontSize: 11.5,
                        color: colorScheme.onSurfaceVariant.withValues(
                          alpha: 0.78,
                        ),
                      ),
                    ),
                    const SizedBox(height: 2),
                    Text(
                      workspaceInfo.fullPath,
                      softWrap: true,
                      style: TextStyle(
                        fontSize: 11.5,
                        fontFamily: 'monospace',
                        color: colorScheme.onSurfaceVariant.withValues(
                          alpha: 0.74,
                        ),
                      ),
                    ),
                  ],
                ),
              ),
              const SizedBox(width: 10),
              Icon(
                Icons.folder_outlined,
                size: 18,
                color: selected
                    ? colorScheme.primary
                    : colorScheme.onSurfaceVariant.withValues(alpha: 0.7),
              ),
            ],
          ),
        ),
      ),
    );
  }
}

class _WorkspaceGlyphBadge extends StatelessWidget {
  const _WorkspaceGlyphBadge({
    required this.painter,
    required this.highlighted,
  });

  final CustomPainter painter;
  final bool highlighted;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    final isDark = theme.brightness == Brightness.dark;
    return Container(
      width: 32,
      height: 32,
      decoration: BoxDecoration(
        borderRadius: BorderRadius.circular(9),
        color: highlighted
            ? scheme.primary.withValues(alpha: isDark ? 0.16 : 0.12)
            : scheme.onSurface.withValues(alpha: isDark ? 0.055 : 0.05),
      ),
      child: CustomPaint(painter: painter),
    );
  }
}

class _WorkspaceBoundGlyphPainter extends CustomPainter {
  const _WorkspaceBoundGlyphPainter({required this.color});

  final Color color;

  @override
  void paint(Canvas canvas, Size size) {
    final stroke = Paint()
      ..color = color
      ..style = PaintingStyle.stroke
      ..strokeWidth = 1.45
      ..strokeCap = StrokeCap.round
      ..strokeJoin = StrokeJoin.round;

    final folder = Path()
      ..moveTo(size.width * 0.25, size.height * 0.34)
      ..lineTo(size.width * 0.42, size.height * 0.34)
      ..lineTo(size.width * 0.48, size.height * 0.41)
      ..lineTo(size.width * 0.74, size.height * 0.41)
      ..lineTo(size.width * 0.74, size.height * 0.68)
      ..lineTo(size.width * 0.25, size.height * 0.68)
      ..close();
    canvas.drawPath(folder, stroke);

    // Subtle chat/link node dot inside folder
    canvas.drawCircle(
      Offset(size.width * 0.495, size.height * 0.545),
      2.1,
      Paint()..color = color,
    );
  }

  @override
  bool shouldRepaint(_WorkspaceBoundGlyphPainter oldDelegate) =>
      oldDelegate.color != color;
}

class _WorkspaceCleanGlyphPainter extends CustomPainter {
  const _WorkspaceCleanGlyphPainter({required this.color});

  final Color color;

  @override
  void paint(Canvas canvas, Size size) {
    final stroke = Paint()
      ..color = color
      ..style = PaintingStyle.stroke
      ..strokeWidth = 1.45
      ..strokeCap = StrokeCap.round
      ..strokeJoin = StrokeJoin.round;

    final check = Path()
      ..moveTo(size.width * 0.30, size.height * 0.51)
      ..lineTo(size.width * 0.44, size.height * 0.65)
      ..lineTo(size.width * 0.70, size.height * 0.36);
    canvas.drawPath(check, stroke);
  }

  @override
  bool shouldRepaint(_WorkspaceCleanGlyphPainter oldDelegate) =>
      oldDelegate.color != color;
}
