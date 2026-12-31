// ignore_for_file: file_names

import 'package:operit2/l10n/AppLocalization.dart';
import 'package:flutter/material.dart';

import '../../core/backup/ChatBackupDirectoryStorage.dart';
import '../../core/backup/ChatBackupService.dart';
import '../../core/proxy/generated/CoreProxyModels.g.dart';

import 'package:operit_ui/operit_ui.dart' show showOperitDialog;

/// Browses database backups from a folder chosen for this restore session.
class ChatBackupRestorePanel extends StatefulWidget {
  const ChatBackupRestorePanel({
    super.key,
    this.service,
    this.restored = false,
    this.onRestored,
    this.onBusyChanged,
  }) : _dialog = false;

  const ChatBackupRestorePanel._dialog({required this.service})
    : _dialog = true,
      restored = false,
      onRestored = null,
      onBusyChanged = null;

  final ChatBackupService? service;
  final VoidCallback? onRestored;
  final ValueChanged<bool>? onBusyChanged;
  final bool restored;
  final bool _dialog;

  /// Opens the backup browser without listing files on the settings page.
  static Future<bool?> show(BuildContext context, ChatBackupService service) {
    return showOperitDialog<bool>(
      context: context,
      barrierDismissible: false,
      builder: (context) => ChatBackupRestorePanel._dialog(service: service),
    );
  }

  /// Creates a fresh restore session for the selected entry point.
  @override
  State<ChatBackupRestorePanel> createState() => _ChatBackupRestorePanelState();
}

class _ChatBackupRestorePanelState extends State<ChatBackupRestorePanel> {
  List<ChatBackupSnapshot> _snapshots = [];
  PersistentDirectory? _source;
  ChatBackupSnapshot? _selected;
  bool _busy = false;
  ChatBackupPreview? _result;

  /// Retains completed onboarding state across page recreation.
  bool get _restored => widget.restored || _result != null;
  String? _error;

  /// Resolves the service shared with daily backups.
  ChatBackupService get _service =>
      widget.service ?? ChatBackupService.instance;

  /// Opens the configured folder when the restore flow starts.
  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted && !_restored) {
        _load(() async => _service.configuredDirectory);
      }
    });
  }

  /// Keeps navigation and error reporting consistent for listing, picking and restoring.
  Future<void> _run(Future<void> Function() action) async {
    if (_busy || _restored) return;
    setState(() {
      _busy = true;
      _error = null;
    });
    widget.onBusyChanged?.call(true);
    try {
      await action();
    } catch (error) {
      if (mounted) _error = '$error';
    } finally {
      if (mounted) {
        setState(() => _busy = false);
        widget.onBusyChanged?.call(false);
      }
    }
  }

  /// Keeps the previous source when the picker is cancelled.
  Future<void> _load(Future<PersistentDirectory?> Function() choose) =>
      _run(() async {
        final source = await choose();
        if (!mounted || source == null) return;
        setState(() {
          _source = source;
          _selected = null;
          _snapshots = [];
        });
        _snapshots = await _service.listSnapshots(source);
      });

  /// Summarizes the inspected SQLite copy using the same values before and after restore.
  String _summary(ChatBackupPreview preview) => context.l10n.chatRestoreSummary(
    preview.chats,
    preview.messages,
    (preview.bytes / 1000000).toStringAsFixed(2),
  );

  /// Requires explicit confirmation even when a newly created backup has no chats.
  Future<bool> _confirm(String name, ChatBackupPreview preview) async {
    if (!mounted) return false;
    final l10n = context.l10n;
    final empty = preview.chats == 0;
    final theme = Theme.of(context);
    final confirmed = await showOperitDialog<bool>(
      context: context,
      builder: (context) => AlertDialog(
        title: Text(l10n.chatRestoreConfirmTitle),
        content: Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          mainAxisSize: MainAxisSize.min,
          children: [
            Text(_summary(preview), style: theme.textTheme.titleSmall),
            if (empty)
              Text(
                l10n.chatRestoreNoChats,
                style: TextStyle(color: theme.colorScheme.error),
              ),
            const SizedBox(height: 12),
            Text(l10n.chatRestoreConfirmDescription(name)),
          ],
        ),
        scrollable: true,
        actions: [
          TextButton(
            onPressed: () => Navigator.pop(context, false),
            child: Text(l10n.cancel),
          ),
          FilledButton(
            onPressed: () => Navigator.pop(context, true),
            style: empty
                ? FilledButton.styleFrom(
                    backgroundColor: theme.colorScheme.error,
                    foregroundColor: theme.colorScheme.onError,
                  )
                : null,
            child: Text(
              empty ? l10n.chatRestoreReplaceEmpty : l10n.chatRestoreAction,
            ),
          ),
        ],
      ),
    );
    return mounted && confirmed == true;
  }

  /// Runs the same inspection and confirmation for listed and individually picked files.
  Future<void> _restore([
    ({PersistentDirectory source, String name})? backup,
  ]) => _run(() async {
    final result = await _service.restoreSnapshot(
      backup: backup,
      confirm: _confirm,
    );
    if (!mounted || result == null) return;
    _result = result;
    widget.onRestored?.call();
  });

  /// Lists folder and file choices until the database has been replaced.
  List<Widget> _choices(Widget restoreButton) {
    final l10n = context.l10n;
    final theme = Theme.of(context);
    final material = MaterialLocalizations.of(context);
    final source = _source;
    return [
      Text(l10n.chatRestoreDescription),
      if (source != null) ...[
        const SizedBox(height: 12),
        SelectableText(source.label, style: theme.textTheme.titleSmall),
      ],
      const SizedBox(height: 8),
      Wrap(
        spacing: 8,
        runSpacing: 4,
        children: [
          OutlinedButton.icon(
            onPressed: _busy ? null : _restore,
            icon: const Icon(Icons.file_open_outlined),
            label: Text(l10n.chatRestoreChooseFile),
          ),
          OutlinedButton.icon(
            onPressed: _busy
                ? null
                : () => _load(_service.selectRestoreDirectory),
            icon: const Icon(Icons.folder_open_outlined),
            label: Text(l10n.chatRestoreChooseFolder),
          ),
          if (source != null)
            TextButton.icon(
              onPressed: _busy ? null : () => _load(() async => source),
              icon: const Icon(Icons.refresh),
              label: Text(l10n.chatRestoreRefresh),
            ),
        ],
      ),
      const SizedBox(height: 12),
      if (_busy && (ModalRoute.of(context)?.isCurrent ?? true))
        const LinearProgressIndicator(),
      if (_error != null)
        SelectableText(
          _error!,
          style: TextStyle(color: theme.colorScheme.error),
        ),
      if (!_busy && source != null && _error == null && _snapshots.isEmpty)
        Text(l10n.chatRestoreEmpty),
      for (final snapshot in _snapshots)
        ListTile(
          contentPadding: const EdgeInsets.symmetric(horizontal: 8),
          shape: RoundedRectangleBorder(borderRadius: BorderRadius.circular(8)),
          selectedTileColor: theme.colorScheme.secondaryContainer,
          selected: _selected == snapshot,
          enabled: !_busy,
          onTap: () => setState(() => _selected = snapshot),
          leading: Icon(
            _selected == snapshot
                ? Icons.radio_button_checked
                : Icons.radio_button_unchecked,
          ),
          title: Text(
            '${material.formatMediumDate(DateTime.fromMillisecondsSinceEpoch(snapshot.createdAt))} · '
            '${material.formatTimeOfDay(TimeOfDay.fromDateTime(DateTime.fromMillisecondsSinceEpoch(snapshot.createdAt)))}',
          ),
          subtitle: Text(snapshot.name),
        ),
      if (!widget._dialog && _snapshots.isNotEmpty) ...[
        const SizedBox(height: 8),
        restoreButton,
      ],
    ];
  }

  /// Shares the same recovery actions between onboarding and the settings dialog.
  @override
  Widget build(BuildContext context) {
    final l10n = context.l10n;
    final source = _source;
    final selected = _selected;
    final restoreButton = FilledButton.icon(
      onPressed: _busy || selected == null || source == null
          ? null
          : () => _restore((source: source, name: selected.name)),
      icon: const Icon(Icons.restore),
      label: Text(l10n.chatRestoreSelected),
    );
    final browser = Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      mainAxisSize: MainAxisSize.min,
      children: _restored
          ? [
              Text(l10n.chatRestoreSuccess),
              if (_result case final result?) Text(_summary(result)),
            ]
          : _choices(restoreButton),
    );
    if (!widget._dialog) return browser;
    return PopScope(
      canPop: !_busy,
      child: AlertDialog(
        insetPadding: const EdgeInsets.symmetric(horizontal: 16, vertical: 24),
        scrollable: true,
        title: Text(l10n.chatRestoreTitle),
        content: SizedBox(width: 520, child: browser),
        actions: [
          TextButton(
            onPressed: _busy ? null : () => Navigator.pop(context, _restored),
            child: Text(_restored ? l10n.ok : l10n.cancel),
          ),
          if (!_restored && _snapshots.isNotEmpty) restoreButton,
        ],
      ),
    );
  }
}
