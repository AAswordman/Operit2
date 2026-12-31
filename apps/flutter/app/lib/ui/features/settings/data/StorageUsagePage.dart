// ignore_for_file: file_names

import 'dart:math' as math;

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:operit2/l10n/AppLocalization.dart';

import '../../../../core/proxy/generated/CoreProxyClients.g.dart';
import '../../../../core/proxy/generated/CoreProxyModels.g.dart';
import '../components/SettingsSatinControls.dart';

import 'package:operit_ui/operit_ui.dart' show showOperitDialog;

/// Shows usage only after the user opens the storage page.
class StorageUsagePage extends StatefulWidget {
  /// Uses the same local Core client as the data settings page.
  const StorageUsagePage({super.key, required this.clients});

  final GeneratedCoreProxyClients clients;

  /// Owns the report for this route.
  @override
  State<StorageUsagePage> createState() => _StorageUsagePageState();
}

class _StorageUsagePageState extends State<StorageUsagePage> {
  late Future<StorageUsage> _usage;

  /// Starts exactly one initial scan.
  @override
  void initState() {
    super.initState();
    _usage = widget.clients.application.storageUsage();
  }

  /// Replaces the report with a fresh scan after any change.
  void _refresh() {
    setState(() {
      _usage = widget.clients.application.storageUsage();
    });
  }

  /// Confirms removal of temporary files only.
  Future<void> _clear() async {
    final l = context.l10n;
    final ok = await showOperitDialog<bool>(
      context: context,
      builder: (context) => AlertDialog(
        title: Text(l.storageCacheClear),
        content: Text(l.storageCacheConfirm),
        actions: [
          TextButton(
            onPressed: () => Navigator.pop(context),
            child: Text(l.cancel),
          ),
          FilledButton(
            onPressed: () => Navigator.pop(context, true),
            child: Text(l.storageCacheClear),
          ),
        ],
      ),
    );
    if (ok == true && mounted) {
      setState(() {
        _usage = widget.clients.application.clearFileCache();
      });
    }
  }

  /// Lets users choose a common size or enter an exact budget.
  Future<void> _editLimit(int current) async {
    final value = await showOperitDialog<int>(
      context: context,
      builder: (_) => _LimitDialog(current),
    );
    if (mounted && value != null && value != current) {
      setState(() {
        _usage = widget.clients.application.setFileCacheLimit(limitMiB: value);
      });
    }
  }

  /// Shows progress, retry or the completed report.
  @override
  Widget build(BuildContext context) {
    final l = context.l10n;
    return FutureBuilder<StorageUsage>(
      future: _usage,
      builder: (context, snapshot) {
        final busy = snapshot.connectionState != ConnectionState.done;
        return Scaffold(
          appBar: AppBar(
            title: Text(l.storageUsageTitle),
            actions: [
              IconButton(
                onPressed: busy ? null : _refresh,
                icon: const Icon(Icons.refresh_rounded),
                tooltip: MaterialLocalizations.of(
                  context,
                ).refreshIndicatorSemanticLabel,
              ),
            ],
          ),
          body: SafeArea(
            child: AnimatedSwitcher(
              duration: const Duration(milliseconds: 180),
              child: busy
                  ? _ScanView(widget.clients)
                  : snapshot.hasError
                  ? Center(
                      child: SingleChildScrollView(
                        padding: const EdgeInsets.all(24),
                        child: Column(
                          children: [
                            Text('${snapshot.error}'),
                            const SizedBox(height: 12),
                            FilledButton(
                              onPressed: _refresh,
                              child: Text(l.retry),
                            ),
                          ],
                        ),
                      ),
                    )
                  : _report(context, snapshot.requireData),
            ),
          ),
        );
      },
    );
  }

  /// Matches each segment to its row and expands only the requested large files.
  Widget _report(BuildContext context, StorageUsage report) {
    final l = context.l10n;
    final theme = Theme.of(context);
    final colors = theme.colorScheme;
    final groups = report.categories.where((g) => g.bytes > 0).toList();
    final total = groups.fold<int>(0, (bytes, g) => bytes + g.bytes);
    final cached =
        groups.where((g) => g.kind == 'cache').firstOrNull?.bytes ?? 0;
    final palette = [
      colors.primary,
      const Color(0xff229786),
      const Color(0xffd99237),
      const Color(0xff9470c8),
      const Color(0xffde7076),
      const Color(0xff6297ce),
      colors.outline,
      colors.tertiary,
      colors.secondary,
      colors.outlineVariant,
    ];

    return Align(
      alignment: Alignment.topCenter,
      child: ConstrainedBox(
        constraints: const BoxConstraints(maxWidth: 740),
        child: ListView(
          padding: const EdgeInsets.fromLTRB(16, 12, 16, 24),
          children: [
            SatinSectionCard(
              title: l.storageTotal,
              icon: Icons.pie_chart_outline_rounded,
              children: [
                Text(_size(total), style: theme.textTheme.headlineMedium),
                const SizedBox(height: 12),
                ClipRRect(
                  borderRadius: BorderRadius.circular(8),
                  child: SizedBox(
                    height: 12,
                    child: Row(
                      children: [
                        for (final (i, g) in groups.indexed)
                          Expanded(
                            flex: g.bytes,
                            child: ColoredBox(
                              color: palette[i % palette.length],
                              child: const SizedBox.expand(),
                            ),
                          ),
                      ],
                    ),
                  ),
                ),
              ],
            ),
            SatinSectionCard(
              title: l.storageCache,
              icon: Icons.cleaning_services_outlined,
              children: [
                Row(
                  children: [
                    Expanded(
                      child: Text(
                        _size(cached),
                        style: theme.textTheme.titleLarge,
                      ),
                    ),
                    FilledButton.tonal(
                      onPressed: cached == 0 ? null : _clear,
                      child: Text(l.storageCacheClear),
                    ),
                  ],
                ),
                const Divider(),
                ListTile(
                  contentPadding: EdgeInsets.zero,
                  dense: true,
                  onTap: () => _editLimit(report.limitMiB),
                  title: Text(l.storageCacheLimit),
                  trailing: Row(
                    mainAxisSize: MainAxisSize.min,
                    children: [
                      Text(
                        _size(report.limitMiB * 1048576),
                        style: TextStyle(color: colors.primary),
                      ),
                      const Icon(Icons.chevron_right_rounded),
                    ],
                  ),
                ),
                Text(
                  l.storageCacheHint,
                  style: theme.textTheme.bodySmall?.copyWith(
                    color: colors.onSurfaceVariant,
                  ),
                ),
              ],
            ),
            if (groups.isNotEmpty)
              SatinSectionCard(
                title: l.storageCategories,
                icon: Icons.sort_rounded,
                children: [
                  for (final (i, group) in groups.indexed)
                    ExpansionTile(
                      key: ValueKey(group.kind),
                      tilePadding: EdgeInsets.zero,
                      shape: const Border(),
                      minTileHeight: 48,
                      title: Row(
                        children: [
                          CircleAvatar(
                            backgroundColor: palette[i % palette.length],
                            radius: 5,
                          ),
                          const SizedBox(width: 12),
                          Expanded(
                            child: Text(
                              _label(l, group.kind),
                              style: theme.textTheme.bodyMedium,
                            ),
                          ),
                          Text(
                            _size(group.bytes),
                            style: theme.textTheme.labelLarge,
                          ),
                        ],
                      ),
                      expandedCrossAxisAlignment: CrossAxisAlignment.start,
                      children: [
                        Text(
                          l.storageLargest,
                          style: theme.textTheme.labelSmall,
                        ),
                        for (final item in group.largest)
                          ListTile(
                            contentPadding: EdgeInsets.zero,
                            dense: true,
                            title: Text(
                              item.path.split('/').last,
                              overflow: TextOverflow.ellipsis,
                            ),
                            subtitle: SelectableText(
                              item.path,
                              style: theme.textTheme.bodySmall,
                            ),
                            trailing: Text(_size(item.bytes)),
                          ),
                      ],
                    ),
                ],
              ),
          ],
        ),
      ),
    );
  }
}

/// Shows the latest measured totals while the directory walk runs off the UI thread.
class _ScanView extends StatefulWidget {
  /// Connects to the application behind the current settings page.
  const _ScanView(this.clients);

  final GeneratedCoreProxyClients clients;

  /// Keeps the watch stable across changes in the surrounding layout.
  @override
  State<_ScanView> createState() => _ScanViewState();
}

class _ScanViewState extends State<_ScanView>
    with SingleTickerProviderStateMixin {
  late final _progress = widget.clients.application.storageScanProgressFlow();
  late final _motion = AnimationController(
    vsync: this,
    duration: const Duration(milliseconds: 2200),
  );

  /// Respects reduced motion and avoids layout work on animation frames.
  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    if (MediaQuery.disableAnimationsOf(context)) {
      _motion.value = 0.25;
    } else if (!_motion.isAnimating) {
      _motion.repeat();
    }
  }

  /// Stops the illustration when the report replaces this view.
  @override
  void dispose() {
    _motion.dispose();
    super.dispose();
  }

  /// Presents measured bytes, file count and current category without estimating a percentage.
  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final colors = theme.colorScheme;
    final l = context.l10n;
    return Center(
      child: SingleChildScrollView(
        padding: const EdgeInsets.all(24),
        child: Column(
          mainAxisSize: MainAxisSize.min,
          children: [
            RepaintBoundary(
              child: CustomPaint(
                size: const Size(236, 170),
                painter: _FolderScanPainter(_motion, colors),
              ),
            ),
            const SizedBox(height: 18),
            StreamBuilder<StorageScanProgress>(
              stream: _progress,
              builder: (context, snapshot) {
                final value = snapshot.data;
                final measured = value != null && value.count > 0;
                return Column(
                  mainAxisSize: MainAxisSize.min,
                  children: [
                    Text(
                      measured
                          ? l.storageScanningKind(_label(l, value.kind))
                          : l.storageScanning,
                      style: theme.textTheme.titleMedium,
                      textAlign: TextAlign.center,
                    ),
                    const SizedBox(height: 14),
                    ConstrainedBox(
                      constraints: const BoxConstraints(minHeight: 78),
                      child: !measured
                          ? null
                          : TweenAnimationBuilder<double>(
                              tween: Tween(end: value.bytes.toDouble()),
                              duration: const Duration(milliseconds: 100),
                              builder: (context, bytes, _) => Column(
                                mainAxisSize: MainAxisSize.min,
                                children: [
                                  Text(
                                    _size(bytes.round()),
                                    style: theme.textTheme.headlineMedium
                                        ?.copyWith(
                                          color: colors.primary,
                                          fontFeatures: const [
                                            FontFeature.tabularFigures(),
                                          ],
                                        ),
                                  ),
                                  const SizedBox(height: 4),
                                  Text(
                                    l.storageScannedFiles(value.count),
                                    style: theme.textTheme.bodyMedium?.copyWith(
                                      color: colors.onSurfaceVariant,
                                    ),
                                  ),
                                ],
                              ),
                            ),
                    ),
                  ],
                );
              },
            ),
          ],
        ),
      ),
    );
  }
}

/// Draws loose sheets moving through a scan line inside an open folder.
class _FolderScanPainter extends CustomPainter {
  /// Repaints only the vector drawing as the controller advances.
  _FolderScanPainter(this.motion, this.colors) : super(repaint: motion);

  final Animation<double> motion;
  final ColorScheme colors;

  /// Computes a smooth loop with a rising sheet and a reversing scan beam.
  @override
  void paint(Canvas canvas, Size size) {
    final t = motion.value * math.pi * 2;
    final lift = (1 - math.cos(t)) / 2;
    final primary = colors.primary;
    final surface = colors.surface;
    final paint = Paint();
    canvas.translate(size.width / 2, size.height / 2);
    final halo = Rect.fromCenter(center: Offset.zero, width: 230, height: 170);
    canvas.drawOval(
      halo,
      Paint()
        ..shader = RadialGradient(
          colors: [
            primary.withValues(alpha: .15),
            primary.withValues(alpha: 0),
          ],
        ).createShader(halo),
    );
    canvas.drawOval(
      Rect.fromCenter(
        center: const Offset(0, 63),
        width: 136 - 10 * lift,
        height: 10,
      ),
      paint..color = primary.withValues(alpha: .1),
    );
    canvas.translate(0, -3 * lift);
    final folder = Path()
      ..moveTo(-66, 42)
      ..lineTo(-66, -23)
      ..quadraticBezierTo(-66, -34, -55, -34)
      ..lineTo(-25, -34)
      ..cubicTo(-17, -34, -16, -24, -8, -24)
      ..lineTo(55, -24)
      ..quadraticBezierTo(66, -24, 66, -13)
      ..lineTo(66, 42)
      ..close();
    canvas.drawPath(
      folder,
      paint..color = Color.lerp(primary, colors.onSurface, .22)!,
    );
    for (final side in [-1, 1]) {
      canvas.save();
      canvas.translate(side * 17.0, -8 - lift * 6);
      canvas.rotate(side * (.15 + .05 * math.sin(t)));
      canvas.drawRRect(
        RRect.fromRectAndRadius(
          const Rect.fromLTRB(-35, -34, 35, 40),
          const Radius.circular(6),
        ),
        paint..color = Color.lerp(primary, surface, side < 0 ? .65 : .48)!,
      );
      canvas.restore();
    }
    canvas.save();
    canvas.translate(0, -14 - 15 * lift);
    final sheet = RRect.fromRectAndRadius(
      const Rect.fromLTRB(-39, -37, 39, 48),
      const Radius.circular(7),
    );
    canvas.drawRRect(
      sheet,
      paint..color = Color.lerp(surface, Colors.white, .92)!,
    );
    canvas.drawRRect(
      RRect.fromRectAndRadius(
        const Rect.fromLTWH(-27, -25, 18, 15),
        const Radius.circular(3),
      ),
      paint..color = const Color(0xff50b9aa),
    );
    for (final row in const [
      Rect.fromLTWH(-2, -24, 28, 4),
      Rect.fromLTWH(-2, -16, 20, 4),
      Rect.fromLTWH(-27, -3, 54, 4),
      Rect.fromLTWH(-27, 6, 40, 4),
    ]) {
      canvas.drawRRect(
        RRect.fromRectAndRadius(row, const Radius.circular(2)),
        paint..color = const Color(0xffbdcde3),
      );
    }
    canvas.restore();
    final face = Path()
      ..moveTo(-70, 2)
      ..quadraticBezierTo(-72, -8, -60, -8)
      ..lineTo(60, -8)
      ..quadraticBezierTo(72, -8, 70, 2)
      ..lineTo(64, 44)
      ..quadraticBezierTo(63, 54, 51, 54)
      ..lineTo(-51, 54)
      ..quadraticBezierTo(-63, 54, -64, 44)
      ..close();
    canvas.drawPath(
      face,
      Paint()
        ..shader = LinearGradient(
          begin: Alignment.topLeft,
          end: Alignment.bottomRight,
          colors: [Color.lerp(primary, colors.primaryContainer, .47)!, primary],
        ).createShader(face.getBounds()),
    );
    final label = RRect.fromRectAndRadius(
      const Rect.fromLTWH(-13, 19, 26, 5),
      const Radius.circular(3),
    );
    canvas.drawRRect(
      label,
      paint..color = colors.onPrimary.withValues(alpha: .75),
    );
    final y = -10 + 41 * math.cos(t + .9);
    const teal = Color(0xff35c5b5);
    final trail = Rect.fromLTRB(-85, y - 14, 85, y + 14);
    canvas.drawRect(
      trail,
      Paint()
        ..shader = LinearGradient(
          begin: Alignment.topCenter,
          end: Alignment.bottomCenter,
          colors: [
            teal.withValues(alpha: 0),
            teal.withValues(alpha: .23),
            teal.withValues(alpha: 0),
          ],
        ).createShader(trail),
    );
    canvas.drawLine(
      Offset(-87, y),
      Offset(87, y),
      Paint()
        ..color = teal
        ..strokeWidth = 2
        ..strokeCap = StrokeCap.round,
    );
    for (final side in [-1, 1]) {
      canvas.drawCircle(Offset(side * 87.0, y), 3.5, paint..color = teal);
      for (final bottom in [false, true]) {
        final x = side * 93.0;
        final edge = bottom ? 55.0 : -59.0;
        canvas.drawPath(
          Path()
            ..moveTo(x - side * 10, edge)
            ..lineTo(x, edge)
            ..lineTo(x, edge + (bottom ? -10 : 10)),
          Paint()
            ..style = PaintingStyle.stroke
            ..strokeWidth = 2
            ..strokeCap = StrokeCap.round
            ..strokeJoin = StrokeJoin.round
            ..color = primary.withValues(alpha: .42),
        );
      }
    }
  }

  /// A theme or controller change invalidates the drawing independently of ticks.
  @override
  bool shouldRepaint(_FolderScanPainter oldDelegate) =>
      colors != oldDelegate.colors || motion != oldDelegate.motion;
}

/// Maps stable Core categories to the current language.
String _label(AppLocalizations l, String kind) => switch (kind) {
  'cache' => l.storageCache,
  'chats' => l.storageChats,
  'workspaces' => l.storageWorkspaces,
  'attachments' => l.storageAttachments,
  'plugins' => l.storagePlugins,
  'models' => l.storageModels,
  'terminal' => l.storageTerminal,
  'downloads' => l.storageDownloads,
  'logs' => l.settingsDataLogsSection,
  _ => l.storageOther,
};

/// Uses the same binary units as the cache preference.
String _size(int bytes) {
  const units = ['B', 'KiB', 'MiB', 'GiB', 'TiB'];
  var value = bytes.toDouble();
  var unit = 0;
  while (value >= 1024 && unit < units.length - 1) {
    value /= 1024;
    unit++;
  }
  return '${value.toStringAsFixed(value == value.round() ? 0 : 1)} ${units[unit]}';
}

class _LimitDialog extends StatefulWidget {
  /// Initializes the editor with the current budget in MiB.
  const _LimitDialog(this.current);
  final int current;

  /// Keeps input private until the user confirms.
  @override
  State<_LimitDialog> createState() => _LimitDialogState();
}

class _LimitDialogState extends State<_LimitDialog> {
  late final _field = TextEditingController(text: widget.current.toString());

  /// Releases the input controller with the dialog.
  @override
  void dispose() {
    _field.dispose();
    super.dispose();
  }

  /// Synchronizes the preset selection and numeric field.
  @override
  Widget build(BuildContext context) {
    final l = context.l10n;
    return ValueListenableBuilder(
      valueListenable: _field,
      builder: (context, editing, _) {
        final size = int.tryParse(editing.text) ?? 0;
        return AlertDialog(
          scrollable: true,
          title: Text(l.storageCacheLimit),
          content: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              Wrap(
                spacing: 6,
                children: [
                  for (final option in [512, 1024, 2048, 4096])
                    ChoiceChip(
                      labelPadding: const EdgeInsets.symmetric(horizontal: 4),
                      label: Text(_size(option * 1048576)),
                      showCheckmark: false,
                      selected: size == option,
                      onSelected: (_) => _field.text = option.toString(),
                    ),
                ],
              ),
              const SizedBox(height: 12),
              TextField(
                controller: _field,
                keyboardType: TextInputType.number,
                inputFormatters: [
                  FilteringTextInputFormatter.digitsOnly,
                  LengthLimitingTextInputFormatter(7),
                ],
                decoration: const InputDecoration(
                  suffixText: 'MiB',
                  border: OutlineInputBorder(),
                ),
              ),
              const SizedBox(height: 12),
              Text(
                l.storageCacheHint,
                style: Theme.of(context).textTheme.bodySmall,
              ),
            ],
          ),
          actions: [
            TextButton(
              onPressed: () => Navigator.pop(context),
              child: Text(l.cancel),
            ),
            FilledButton(
              onPressed: size > 0 ? () => Navigator.pop(context, size) : null,
              child: Text(l.save),
            ),
          ],
        );
      },
    );
  }
}
