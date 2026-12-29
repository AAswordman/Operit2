// ignore_for_file: file_names

import 'package:flutter/material.dart';
import 'package:operit2/core/proxy/generated/CoreProxyModels.g.dart'
    show FileSyncPolicy, WorkspaceSyncUsage;
import 'package:operit2/l10n/AppLocalization.dart';
import '../../../settings/components/SettingsSatinControls.dart';

const _mib = 1024 * 1024;

/// Keeps small remaining capacities visible when the quota is nearly exhausted.
String _size(int bytes) {
  final unit = bytes >= 1024 * _mib
      ? 3
      : bytes >= _mib
      ? 2
      : bytes >= 1024
      ? 1
      : 0;
  final number = bytes / (1 << (10 * unit));
  return '${number.toStringAsFixed(number == number.round() ? 0 : 1)} ${const ['B', 'KiB', 'MiB', 'GiB'][unit]}';
}

/// Shows the workspace sync quota regardless of which folder is open.
class WorkspaceSyncBar extends StatelessWidget {
  /// Uses the policy and counters from a single Core snapshot.
  const WorkspaceSyncBar({
    super.key,
    required this.usage,
    required this.folder,
    required this.onSave,
  });
  final WorkspaceSyncUsage usage;
  final String folder;
  final Future<void> Function(FileSyncPolicy) onSave;

  /// Opens the editable policy without navigating away from the file tree.
  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final colors = theme.colorScheme;
    final satin = SettingsSatinPalette.of(theme);
    return Container(
      margin: const EdgeInsets.fromLTRB(10, 6, 10, 7),
      padding: const EdgeInsets.fromLTRB(10, 8, 8, 8),
      decoration: BoxDecoration(
        color: colors.surfaceContainerHigh.withValues(
          alpha: theme.brightness == Brightness.dark ? .26 : .56,
        ),
        borderRadius: BorderRadius.circular(14),
        border: Border.all(
          color: colors.onSurface.withValues(alpha: .075),
          width: .9,
        ),
      ),
      child: Row(
        children: [
          Container(
            width: 30,
            height: 30,
            decoration: BoxDecoration(
              color: satin.primaryFill,
              borderRadius: BorderRadius.circular(9),
            ),
            child: Icon(
              Icons.cloud_sync_outlined,
              color: colors.primary,
              size: 18,
            ),
          ),
          const SizedBox(width: 10),
          Expanded(
            child: _Meter(usage: usage, limit: usage.policy.maxTotalBytes),
          ),
          const SizedBox(width: 10),
          SatinModalIconButton(
            tooltip: context.l10n.workspaceSyncSettings,
            icon: Icons.settings_outlined,
            size: 36,
            iconSize: 18,
            onPressed: () => showSatinModalDialog<void>(
              context: context,
              useRootNavigator: false,
              builder: (_) => _SyncSettings(bar: this),
            ),
          ),
        ],
      ),
    );
  }
}

class _Meter extends StatelessWidget {
  /// Previews a draft limit against actual local usage.
  const _Meter({
    required this.usage,
    required this.limit,
    this.preview = false,
  });
  final WorkspaceSyncUsage usage;
  final int limit;
  final bool preview;

  /// Shares quota warnings between the browser strip and the settings card.
  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final colors = theme.colorScheme;
    final l10n = context.l10n;
    final used = usage.usedBytes;
    final blocked =
        limit == usage.policy.maxTotalBytes && usage.blockedFiles > 0;
    final full = used >= limit;
    final accent = blocked || full ? colors.error : colors.primary;
    final fraction = full ? 1.0 : used / limit;
    final style = theme.textTheme.labelMedium?.copyWith(
      fontWeight: FontWeight.w600,
    );
    final sizes = '${_size(used)} / ${_size(limit)}';
    final meter = Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        SizedBox(
          width: double.infinity,
          child: Wrap(
            alignment: WrapAlignment.spaceBetween,
            crossAxisAlignment: WrapCrossAlignment.center,
            spacing: 8,
            children: [
              if (preview)
                Text(sizes, style: style)
              else
                Tooltip(
                  message:
                      '${l10n.workspaceSyncProtectionHint}\n${l10n.workspaceMountStorageHint}',
                  triggerMode: TooltipTriggerMode.tap,
                  showDuration: const Duration(seconds: 8),
                  child: Row(
                    mainAxisSize: MainAxisSize.min,
                    children: [
                      Flexible(
                        child: Text(l10n.workspaceSyncUsage, style: style),
                      ),
                      const SizedBox(width: 4),
                      Icon(
                        Icons.info_outline_rounded,
                        size: 14,
                        color: colors.onSurfaceVariant,
                      ),
                    ],
                  ),
                ),
              if (!preview)
                Text(sizes, style: style?.copyWith(color: accent))
              else if (!full)
                Text(
                  l10n.workspaceSyncAvailable(_size(limit - used)),
                  style: theme.textTheme.bodySmall?.copyWith(
                    color: colors.onSurfaceVariant,
                  ),
                ),
            ],
          ),
        ),
        const SizedBox(height: 6),
        LinearProgressIndicator(
          value: fraction,
          color: accent,
          backgroundColor: accent.withValues(alpha: .13),
          minHeight: preview ? 7 : 5,
          borderRadius: BorderRadius.circular(5),
        ),
        if (blocked || full) ...[
          const SizedBox(height: 6),
          Text(
            blocked
                ? l10n.workspaceSyncBlocked(usage.blockedFiles)
                : l10n.workspaceSyncFull,
            style: theme.textTheme.bodySmall?.copyWith(color: colors.error),
          ),
        ],
      ],
    );
    if (!preview) return meter;
    final hintStyle = theme.textTheme.bodySmall?.copyWith(
      fontSize: 11.5,
      height: 1.45,
      color: colors.onSurfaceVariant,
    );
    return SatinSectionCard(
      title: l10n.workspaceSyncUsage,
      icon: Icons.pie_chart_outline_rounded,
      action: Text(
        '${(fraction * 100).round()}%',
        style: theme.textTheme.titleSmall?.copyWith(
          color: accent,
          fontWeight: FontWeight.bold,
        ),
      ),
      children: [
        meter,
        const SizedBox(height: 10),
        Text(l10n.workspaceSyncProtectionHint, style: hintStyle),
        const SizedBox(height: 4),
        Text(l10n.workspaceMountStorageHint, style: hintStyle),
      ],
    );
  }
}

class _SyncSettings extends StatefulWidget {
  /// Edits a private draft until Core accepts the save.
  const _SyncSettings({required this.bar});
  final WorkspaceSyncBar bar;

  /// Creates an editor for this folder only.
  @override
  State<_SyncSettings> createState() => _SyncSettingsState();
}

class _SyncSettingsState extends State<_SyncSettings> {
  late final _policy = widget.bar.usage.policy;
  late final _total = _limitController(_policy.maxTotalBytes);
  late final _single = _limitController(_policy.maxFileBytes);
  late final _exclude = TextEditingController(text: _policy.exclude.join('\n'));
  late final _ignore = TextEditingController(
    text: _policy.ignoreFiles.join('\n'),
  );
  bool _saving = false;
  String? _error;

  /// Preserves fractional MiB values from hand-edited configuration files.
  TextEditingController _limitController(int bytes) => TextEditingController(
    text: bytes % _mib == 0 ? '${bytes ~/ _mib}' : '${bytes / _mib}',
  );

  /// Converts decimal MiB input back into whole bytes.
  int? _bytes(String value) {
    final mib = double.tryParse(value.trim().replaceAll(',', '.'));
    if (mib == null ||
        !mib.isFinite ||
        mib < 0 ||
        mib * _mib > 9007199254740991) {
      return null;
    }
    return (mib * _mib).round();
  }

  /// Keeps pattern order and significant whitespace intact.
  List<String> _lines(TextEditingController field) =>
      field.text.split('\n').where((line) => line.isNotEmpty).toList();

  /// Releases the draft without writing on cancellation.
  @override
  void dispose() {
    for (final controller in [_total, _single, _exclude, _ignore]) {
      controller.dispose();
    }
    super.dispose();
  }

  /// Displays validation or storage errors without discarding unsaved edits.
  Future<void> _save() async {
    FocusScope.of(context).unfocus();
    setState(() {
      _saving = true;
      _error = null;
    });
    try {
      await widget.bar.onSave(
        FileSyncPolicy(
          version: _policy.version,
          maxTotalBytes: _bytes(_total.text)!,
          maxFileBytes: _bytes(_single.text)!,
          exclude: _lines(_exclude),
          ignoreFiles: _lines(_ignore),
        ),
      );
      if (mounted) Navigator.of(context).pop();
    } catch (error) {
      if (!mounted) return;
      setState(() {
        _error = error.toString();
        _saving = false;
      });
    }
  }

  /// Couples a Satin slider with an exact MiB editor, without restricting typed limits.
  Widget _limit(
    IconData icon,
    String label,
    TextEditingController controller,
    int step,
  ) {
    final theme = Theme.of(context);
    final satin = SettingsSatinPalette.of(theme);
    final bytes = _bytes(controller.text);
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        Container(
          height: 40,
          clipBehavior: Clip.antiAlias,
          decoration: BoxDecoration(
            color: satin.trackFill,
            borderRadius: BorderRadius.circular(10),
            border: Border.all(
              color: bytes == null
                  ? theme.colorScheme.error
                  : satin.trackBorder,
              width: .8,
            ),
          ),
          child: Row(
            children: [
              Expanded(
                child: SatinScrubCapsule(
                  icon: icon,
                  label: label,
                  valueText: '',
                  isActiveValue: false,
                  value: (bytes ?? 0) / _mib / step,
                  min: 0,
                  max: 16,
                  tickCount: 16,
                  enabled: !_saving,
                  onChanged: (value) => setState(
                    () => controller.text = '${value.round() * step}',
                  ),
                  onChangeEnd: (_) => FocusScope.of(context).unfocus(),
                ),
              ),
              Container(
                width: 90,
                height: 28,
                margin: const EdgeInsets.only(right: 6),
                decoration: BoxDecoration(
                  color: satin.secondaryFill,
                  borderRadius: BorderRadius.circular(7),
                  border: Border.all(color: satin.secondaryBorder, width: .7),
                ),
                child: Center(
                  child: TextField(
                    controller: controller,
                    enabled: !_saving,
                    keyboardType: const TextInputType.numberWithOptions(
                      decimal: true,
                    ),
                    style: theme.textTheme.labelMedium,
                    textAlign: TextAlign.center,
                    decoration: InputDecoration(
                      isCollapsed: true,
                      filled: false,
                      border: InputBorder.none,
                      hintText: label,
                      suffixText: 'MiB',
                      suffixStyle: theme.textTheme.labelSmall?.copyWith(
                        color: theme.colorScheme.onSurfaceVariant,
                      ),
                      contentPadding: const EdgeInsets.symmetric(horizontal: 7),
                    ),
                    onChanged: (_) => setState(() {}),
                  ),
                ),
              ),
            ],
          ),
        ),
        if (bytes == null)
          Text(
            context.l10n.workspaceSyncInvalidLimit,
            style: theme.textTheme.bodySmall?.copyWith(
              color: theme.colorScheme.error,
            ),
          ),
      ],
    );
  }

  /// Leaves rule order and uncommitted edits intact across expand and collapse.
  Widget _rules(IconData icon, String title, TextEditingController controller) {
    final theme = Theme.of(context);
    return SatinCollapsibleSectionCard(
      icon: icon,
      title: title,
      initiallyExpanded: false,
      summaryChip: '${_lines(controller).length}',
      children: [
        TextField(
          controller: controller,
          minLines: 1,
          maxLines: 5,
          style: theme.textTheme.bodySmall?.copyWith(height: 1.6),
          autocorrect: false,
          keyboardType: TextInputType.multiline,
          decoration: satinFieldDecoration(
            context,
            label: context.l10n.workspaceSyncLines,
            satin: SettingsSatinPalette.of(theme),
          ).copyWith(floatingLabelBehavior: FloatingLabelBehavior.always),
          onChanged: (_) => setState(() {}),
        ),
      ],
    );
  }

  /// Keeps title and actions outside the scrolling settings cards.
  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final l10n = context.l10n;
    final colors = theme.colorScheme;
    final total = _bytes(_total.text);
    final note = theme.textTheme.bodySmall?.copyWith(
      fontSize: 11.5,
      color: colors.onSurfaceVariant,
      height: 1.45,
    );
    return SatinModalShell(
      width: 460,
      child: Padding(
        padding: const EdgeInsets.all(14),
        child: Column(
          mainAxisSize: MainAxisSize.min,
          children: [
            Padding(
              padding: const EdgeInsets.fromLTRB(4, 2, 2, 14),
              child: Row(
                children: [
                  Icon(
                    Icons.cloud_sync_outlined,
                    size: 24,
                    color: colors.primary,
                  ),
                  const SizedBox(width: 10),
                  Expanded(
                    child: Column(
                      crossAxisAlignment: CrossAxisAlignment.start,
                      children: [
                        Text(
                          l10n.workspaceSyncSettings,
                          style: theme.textTheme.titleMedium?.copyWith(
                            fontWeight: FontWeight.bold,
                          ),
                        ),
                        Text(
                          widget.bar.folder,
                          maxLines: 1,
                          overflow: TextOverflow.ellipsis,
                          style: note,
                        ),
                      ],
                    ),
                  ),
                  SatinModalIconButton(
                    icon: Icons.close_rounded,
                    tooltip: l10n.close,
                    onPressed: _saving ? null : () => Navigator.pop(context),
                  ),
                ],
              ),
            ),
            Flexible(
              child: SingleChildScrollView(
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.stretch,
                  children: [
                    _Meter(
                      usage: widget.bar.usage,
                      limit: total ?? _policy.maxTotalBytes,
                      preview: true,
                    ),
                    SatinSectionCard(
                      title: l10n.workspaceSyncLimits,
                      icon: Icons.tune_rounded,
                      children: [
                        _limit(
                          Icons.storage_rounded,
                          l10n.workspaceSyncTotal,
                          _total,
                          128,
                        ),
                        const SizedBox(height: 7),
                        SatinSegmentedControl<int>(
                          compact: true,
                          value: total ?? -1,
                          items: [
                            for (final mib in [256, 512, 1024, 2048])
                              (
                                value: mib * _mib,
                                icon: null,
                                label: _size(mib * _mib),
                              ),
                          ],
                          onChanged: (bytes) =>
                              setState(() => _total.text = '${bytes ~/ _mib}'),
                        ),
                        const SizedBox(height: 12),
                        _limit(
                          Icons.insert_drive_file_outlined,
                          l10n.workspaceSyncSingle,
                          _single,
                          4,
                        ),
                        const SizedBox(height: 8),
                        Text(l10n.workspaceSyncRuleHelp, style: note),
                      ],
                    ),
                    _rules(
                      Icons.filter_alt_outlined,
                      l10n.workspaceSyncExclude,
                      _exclude,
                    ),
                    _rules(
                      Icons.description_outlined,
                      l10n.workspaceSyncIgnore,
                      _ignore,
                    ),
                    Padding(
                      padding: const EdgeInsets.symmetric(horizontal: 3),
                      child: Text(l10n.workspaceSyncPolicyPath, style: note),
                    ),
                  ],
                ),
              ),
            ),
            if (_error != null)
              Text(
                _error!,
                maxLines: 3,
                overflow: TextOverflow.ellipsis,
                style: note?.copyWith(color: colors.error),
              ),
            const SizedBox(height: 14),
            Row(
              children: [
                Expanded(
                  child: SatinModalActionButton(
                    label: l10n.cancel,
                    onPressed: _saving ? null : () => Navigator.pop(context),
                  ),
                ),
                const SizedBox(width: 10),
                Expanded(
                  child: SatinModalActionButton(
                    primary: true,
                    icon: Icons.check_rounded,
                    label: l10n.save,
                    onPressed:
                        _saving || total == null || _bytes(_single.text) == null
                        ? null
                        : _save,
                  ),
                ),
              ],
            ),
          ],
        ),
      ),
    );
  }
}
