// ignore_for_file: file_names

import 'dart:async';
import 'dart:math' as math;

import 'package:flutter/material.dart';
import 'package:operit_ui/operit_ui.dart' show OperitFontWeight;

import '../../../core/bridge/ProxyCoreRuntimeBridge.dart';
import '../../../core/logging/ClientLogger.dart';
import '../../../core/proxy/generated/CoreProxyClients.g.dart';
import '../../../core/proxy/generated/CoreProxyModels.g.dart' as core;
import '../../../l10n/generated/app_localizations.dart';

/// Global progress for loading extension packages.
class RuntimeActivityOverlay extends StatefulWidget {
  const RuntimeActivityOverlay({
    super.key,
    required this.enabled,
    this.clients = const GeneratedCoreProxyClients(ProxyCoreRuntimeBridge()),
  });

  final bool enabled;
  final GeneratedCoreProxyClients clients;

  @override
  State<RuntimeActivityOverlay> createState() => _RuntimeActivityOverlayState();
}

class _RuntimeActivityOverlayState extends State<RuntimeActivityOverlay> {
  StreamSubscription<core.PluginLoadingProgress>? _packageSubscription;
  core.PluginLoadingProgress? _packages;
  int _subscriptionGeneration = 0;
  Offset _dockTopRight = const Offset(16, 16);
  bool _expanded = false;

  /// Reports whether the package loader is currently visible.
  bool get _loadingPackages =>
      _packages?.visible == true && _packages?.phase == 'loading';

  @override
  void initState() {
    super.initState();
    if (widget.enabled) _subscribe();
  }

  @override
  void didUpdateWidget(RuntimeActivityOverlay oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.enabled != widget.enabled ||
        oldWidget.clients != widget.clients) {
      _cancel();
      _packages = null;
      _expanded = false;
      if (widget.enabled) _subscribe();
    }
  }

  void _cancel() {
    _subscriptionGeneration++;
    unawaited(_packageSubscription?.cancel());
    _packageSubscription = null;
  }

  @override
  void dispose() {
    _cancel();
    super.dispose();
  }

  bool _isCurrentSubscription(int generation) =>
      mounted && widget.enabled && generation == _subscriptionGeneration;

  void _reportSubscriptionError(Object error, StackTrace stackTrace) {
    ClientLogger.e(
      'Runtime activity subscription failed',
      tag: 'RuntimeActivity',
      error: error,
      stackTrace: stackTrace,
    );
  }

  void _subscribe() {
    final generation = _subscriptionGeneration;
    _packageSubscription = widget.clients.application
        .pluginLoadingProgressFlow()
        .listen((progress) {
          if (!_isCurrentSubscription(generation)) return;
          if (_packages?.phase != progress.phase ||
              _packages?.visible != progress.visible) {
            ClientLogger.v(
              'event=plugin_loading_snapshot visible=${progress.visible} '
              'phase=${progress.phase} started=${progress.pluginsStarted} '
              'total=${progress.pluginsTotal}',
              tag: 'RuntimeActivity',
              verboseLevel: VerboseLevel.level4,
            );
          }
          setState(() {
            _packages = progress;
            if (!_loadingPackages) _expanded = false;
          });
        }, onError: _reportSubscriptionError);
  }

  /// Shows background package loading in its draggable surface.
  @override
  Widget build(BuildContext context) {
    if (!widget.enabled || !_loadingPackages) {
      return const SizedBox.shrink();
    }
    final l10n = AppLocalizations.of(context)!;
    final packages = _packages!;
    final primary = _Activity(
      icon: Icons.inventory_2_outlined,
      title: l10n.runtimeActivityLoadingPackages,
      compactDetail: '${packages.pluginsStarted}/${packages.pluginsTotal}',
      detail:
          '${packages.pluginsStarted}/${packages.pluginsTotal} · ${packages.currentTask.isEmpty ? l10n.pluginLoadingWaiting : packages.currentTask}',
      value: packages.progress.clamp(0.0, 1.0),
    );
    return Positioned.fill(
      child: SafeArea(
        child: LayoutBuilder(
          builder: (context, constraints) {
            final width = math.min(
              _expanded ? 360.0 : 156.0,
              math.max(0.0, constraints.maxWidth - 24),
            );
            final height = _expanded
                ? math.min(440.0, constraints.maxHeight)
                : 36.0;
            final maxRight = math.max(0.0, constraints.maxWidth - width);
            final maxTop = math.max(0.0, constraints.maxHeight - height);
            void drag(DragUpdateDetails details) => setState(() {
              _dockTopRight = Offset(
                (_dockTopRight.dx - details.delta.dx).clamp(0.0, maxRight),
                (_dockTopRight.dy + details.delta.dy).clamp(0.0, maxTop),
              );
            });
            return Stack(
              children: [
                Positioned(
                  right: _dockTopRight.dx.clamp(0.0, maxRight),
                  top: _dockTopRight.dy.clamp(0.0, maxTop),
                  child: _ActivitySurface(
                    child: ConstrainedBox(
                      constraints: BoxConstraints(maxWidth: width),
                      child: _expanded
                          ? ConstrainedBox(
                              constraints: BoxConstraints(maxHeight: height),
                              child: Column(
                                mainAxisSize: MainAxisSize.min,
                                children: [
                                  GestureDetector(
                                    onPanUpdate: drag,
                                    behavior: HitTestBehavior.opaque,
                                    child: Padding(
                                      padding: const EdgeInsets.only(
                                        left: 16,
                                        right: 4,
                                        top: 4,
                                      ),
                                      child: Row(
                                        children: [
                                          Expanded(
                                            child: Text(
                                              l10n.runtimeActivityTitle,
                                              style: Theme.of(
                                                context,
                                              ).textTheme.titleSmall,
                                            ),
                                          ),
                                          IconButton(
                                            tooltip: l10n.pluginLoadingCollapse,
                                            onPressed: () => setState(
                                              () => _expanded = false,
                                            ),
                                            icon: const Icon(
                                              Icons.keyboard_arrow_up_rounded,
                                              size: 20,
                                            ),
                                          ),
                                        ],
                                      ),
                                    ),
                                  ),
                                  Flexible(
                                    child: SingleChildScrollView(
                                      padding: const EdgeInsets.fromLTRB(
                                        16,
                                        0,
                                        16,
                                        12,
                                      ),
                                      child: Column(
                                        crossAxisAlignment:
                                            CrossAxisAlignment.stretch,
                                        children: [
                                          _ActivityProgress(
                                            activity: primary,
                                            trailing: TextButton(
                                              onPressed: () => unawaited(
                                                widget.clients.application
                                                    .skipPluginLoading(),
                                              ),
                                              child: Text(
                                                l10n.pluginLoadingSkip,
                                              ),
                                            ),
                                          ),
                                          for (final item in packages.plugins)
                                            _PluginLoadingRow(item: item),
                                        ],
                                      ),
                                    ),
                                  ),
                                ],
                              ),
                            )
                          : IntrinsicWidth(
                              child: Tooltip(
                                message: l10n.runtimeActivityExpand,
                                child: GestureDetector(
                                  onPanUpdate: drag,
                                  onTap: () => setState(() => _expanded = true),
                                  child: Semantics(
                                    button: true,
                                    label: l10n.runtimeActivityExpand,
                                    child: SizedBox(
                                      height: height,
                                      child: Column(
                                        crossAxisAlignment:
                                            CrossAxisAlignment.stretch,
                                        children: [
                                          Expanded(
                                            child: Padding(
                                              padding:
                                                  const EdgeInsets.symmetric(
                                                    horizontal: 8,
                                                  ),
                                              child: Row(
                                                mainAxisSize: MainAxisSize.min,
                                                children: [
                                                  Icon(
                                                    primary.icon,
                                                    size: 14,
                                                    color: Theme.of(
                                                      context,
                                                    ).colorScheme.primary,
                                                  ),
                                                  const SizedBox(width: 4),
                                                  Flexible(
                                                    child: Text(
                                                      primary.title,
                                                      maxLines: 1,
                                                      overflow:
                                                          TextOverflow.ellipsis,
                                                      style: Theme.of(
                                                        context,
                                                      ).textTheme.labelMedium,
                                                    ),
                                                  ),
                                                  if (primary.compactDetail !=
                                                      null)
                                                    Flexible(
                                                      child: Text(
                                                        ' ${primary.compactDetail!}',
                                                        maxLines: 1,
                                                        overflow: TextOverflow
                                                            .ellipsis,
                                                        style: Theme.of(context)
                                                            .textTheme
                                                            .labelSmall
                                                            ?.copyWith(
                                                              color: Theme.of(context)
                                                                  .colorScheme
                                                                  .onSurfaceVariant,
                                                            ),
                                                      ),
                                                    ),
                                                  const SizedBox(width: 4),
                                                  Icon(
                                                    Icons
                                                        .keyboard_arrow_down_rounded,
                                                    size: 14,
                                                    color: Theme.of(context)
                                                        .colorScheme
                                                        .onSurfaceVariant,
                                                  ),
                                                ],
                                              ),
                                            ),
                                          ),
                                          _SmoothProgress(
                                            value: primary.value,
                                            minHeight: 2,
                                          ),
                                        ],
                                      ),
                                    ),
                                  ),
                                ),
                              ),
                            ),
                    ),
                  ),
                ),
              ],
            );
          },
        ),
      ),
    );
  }
}

class _Activity {
  const _Activity({
    required this.icon,
    required this.title,
    required this.detail,
    this.compactDetail,
    this.value,
  });
  final IconData icon;
  final String title;
  final String detail;
  final String? compactDetail;
  final double? value;
}

class _ActivitySurface extends StatelessWidget {
  const _ActivitySurface({required this.child});
  final Widget child;
  @override
  Widget build(BuildContext context) => Material(
    elevation: 3,
    shadowColor: Theme.of(context).colorScheme.shadow.withValues(alpha: 0.18),
    color: Theme.of(context).colorScheme.surfaceContainerHigh,
    shape: RoundedRectangleBorder(
      borderRadius: BorderRadius.circular(12),
      side: BorderSide(
        color: Theme.of(
          context,
        ).colorScheme.outlineVariant.withValues(alpha: 0.6),
      ),
    ),
    clipBehavior: Clip.antiAlias,
    child: child,
  );
}

class _ActivityProgress extends StatelessWidget {
  const _ActivityProgress({required this.activity, this.trailing});
  final _Activity activity;
  final Widget? trailing;
  @override
  Widget build(BuildContext context) => Padding(
    padding: const EdgeInsets.symmetric(vertical: 6),
    child: Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Row(
          children: [
            Expanded(
              child: Text(
                activity.title,
                style: Theme.of(context).textTheme.labelLarge,
              ),
            ),
            ?trailing,
          ],
        ),
        const SizedBox(height: 6),
        Text(activity.detail, style: Theme.of(context).textTheme.bodySmall),
        const SizedBox(height: 8),
        _SmoothProgress(value: activity.value, minHeight: 3),
      ],
    ),
  );
}

/// Animate only confirmed progress; a new phase starts from its own real value.
class _SmoothProgress extends StatelessWidget {
  const _SmoothProgress({required this.value, required this.minHeight});
  final double? value;
  final double minHeight;

  @override
  Widget build(BuildContext context) {
    if (value == null) return LinearProgressIndicator(minHeight: minHeight);
    return TweenAnimationBuilder<double>(
      tween: Tween(begin: value, end: value),
      duration: MediaQuery.disableAnimationsOf(context)
          ? Duration.zero
          : const Duration(milliseconds: 300),
      curve: Curves.easeOutCubic,
      builder: (context, value, child) =>
          LinearProgressIndicator(value: value, minHeight: minHeight),
    );
  }
}

class _PluginLoadingRow extends StatelessWidget {
  const _PluginLoadingRow({required this.item});

  final core.PluginLoadingItem item;

  /// Builds one package or plugin row in the expanded task list.
  @override
  Widget build(BuildContext context) {
    final l10n = AppLocalizations.of(context)!;
    final colorScheme = Theme.of(context).colorScheme;
    final failed = item.status == 'failed';
    return InkWell(
      onTap: failed ? () => _showLogs(context) : null,
      child: Padding(
        padding: const EdgeInsets.symmetric(horizontal: 8, vertical: 6),
        child: Row(
          children: <Widget>[
            _statusIcon(context),
            const SizedBox(width: 8),
            Expanded(
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.start,
                children: <Widget>[
                  Text(
                    item.displayName,
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                    style: Theme.of(context).textTheme.bodyMedium?.copyWith(
                      fontWeight: OperitFontWeight.bold,
                    ),
                  ),
                  Text(
                    _subtitle(l10n),
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                    style: Theme.of(context).textTheme.bodySmall?.copyWith(
                      color: failed
                          ? colorScheme.error
                          : colorScheme.onSurfaceVariant,
                    ),
                  ),
                ],
              ),
            ),
          ],
        ),
      ),
    );
  }

  Widget _statusIcon(BuildContext context) {
    final colorScheme = Theme.of(context).colorScheme;
    return switch (item.status) {
      'loading' => SizedBox(
        width: 22,
        height: 22,
        child: CircularProgressIndicator(
          strokeWidth: 2,
          color: colorScheme.primary,
        ),
      ),
      'success' => Icon(
        Icons.check_circle,
        size: 22,
        color: colorScheme.primary,
      ),
      'failed' => Icon(Icons.error, size: 22, color: colorScheme.error),
      _ => Container(
        width: 10,
        height: 10,
        margin: const EdgeInsets.all(6),
        decoration: BoxDecoration(
          color: colorScheme.surfaceContainerHighest,
          shape: BoxShape.circle,
        ),
      ),
    };
  }

  String _subtitle(AppLocalizations l10n) {
    final kind = switch (item.kind) {
      'mcp' => l10n.pluginLoadingKindMcp,
      'plugin' => l10n.pluginLoadingKindPlugin,
      _ => l10n.pluginLoadingKindPackage,
    };
    final status = switch (item.status) {
      'loading' => l10n.pluginLoadingTitle,
      'success' => l10n.pluginLoadingSuccess,
      'failed' =>
        item.message.isEmpty ? l10n.pluginLoadingFailed : item.message,
      _ => l10n.pluginLoadingWaiting,
    };
    return '$kind · $status';
  }

  void _showLogs(BuildContext context) {
    final l10n = AppLocalizations.of(context)!;
    unawaited(
      showDialog<void>(
        context: context,
        builder: (dialogContext) {
          return AlertDialog(
            title: Text(item.displayName),
            content: SingleChildScrollView(
              child: SelectableText(
                item.logText.trim().isEmpty
                    ? l10n.pluginLoadingNoLogs
                    : item.logText,
              ),
            ),
            actions: <Widget>[
              TextButton(
                onPressed: () => Navigator.of(dialogContext).pop(),
                child: Text(l10n.cancel),
              ),
            ],
          );
        },
      ),
    );
  }
}
