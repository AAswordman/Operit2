// ignore_for_file: file_names

import 'dart:async';
import 'dart:convert';

import 'package:flutter/foundation.dart';
import 'ChatBackupDirectoryStorage.dart';
import '../host/MountedChatBackupDirectoryStorage.dart';

import '../bridge/ProxyCoreRuntimeBridge.dart';
import '../logging/ClientLogger.dart';
import '../proxy/generated/CoreProxyClients.g.dart';
import '../proxy/generated/CoreProxyModels.g.dart';
import '../runtime/RuntimeBootstrapManager.dart';

/// Copies the database daily through the registered persistent directory Host.
class ChatBackupService extends ChangeNotifier {
  /// Creates a process owner; injectable clients and storage keep checks independent of UI.
  ChatBackupService({
    GeneratedCoreProxyClients clients = const GeneratedCoreProxyClients(
      ProxyCoreRuntimeBridge(),
    ),
    PersistentDirectoryStorage? storage,
    DateTime Function()? now,
  }) : _storage = storage ?? MountedChatBackupDirectoryStorage(clients),
       _now = now ?? DateTime.now;

  static final ChatBackupService instance = ChatBackupService();
  final PersistentDirectoryStorage _storage;
  final DateTime Function() _now;
  Future<void>? _active;
  bool _paused = false;
  bool needsDirectory = false;
  bool promptDeferred = false;
  bool directorySelectionFailed = false;
  String? error;
  DateTime? lastSuccess;
  PersistentDirectory? _directory;

  /// Exposes the last validated descriptor without throwing during widget rendering.
  PersistentDirectory? get directory => _directory;

  /// Indicates that a scheduled or manual backup check is running.
  bool get backingUp => _active != null;

  /// Decodes the machine-local directory record independently of synced preferences.
  PersistentDirectory? get configuredDirectory {
    final value = RuntimeBootstrapManager.instance.config.chatBackupDirectory;
    if (value == null) return null;
    final record = jsonDecode(value) as Map<String, Object?>;
    return PersistentDirectory(
      path: record['path'] as String,
      label: record['label'] as String,
    );
  }

  /// Checks the daily backup without creating another copy for the same date.
  Future<void> checkAndBackup() => _runBackup(manual: false);

  /// Creates a fresh copy even when the selected folder already has today's backup.
  Future<void> backupNow() => _runBackup(manual: true);

  /// Serializes daily checks and preserves explicit requests during an active check.
  Future<void> _runBackup({required bool manual}) {
    if (_paused) return Future<void>.value();
    final current = _active;
    if (current != null) {
      return manual ? current.then((_) => _runBackup(manual: true)) : current;
    }
    final future = Future<void>.microtask(() => _checkAndBackup(manual: manual))
        .whenComplete(() {
          _active = null;
          notifyListeners();
        });
    _active = future;
    notifyListeners();
    return future;
  }

  /// Checks a saved destination without creating or pruning backups during setup.
  Future<PersistentDirectory?> validateDirectory() async {
    PersistentDirectory? selected;
    try {
      selected = configuredDirectory;
      if (_directory?.path != selected?.path) lastSuccess = null;
      if (selected == null) {
        _directory = null;
        needsDirectory = true;
        notifyListeners();
        return null;
      }
      await _storage.check(selected);
      _useDirectory(selected);
      return selected;
    } catch (failure, stack) {
      _directory = selected;
      _report(failure, stack, invalidDirectory: true);
      return null;
    }
  }

  /// Publishes the validated destination after either setup or a scheduled check.
  void _useDirectory(PersistentDirectory selected) {
    _directory = selected;
    needsDirectory = false;
    promptDeferred = false;
    error = null;
    directorySelectionFailed = false;
    notifyListeners();
  }

  /// Copies on manual requests or missing daily backups, then updates status and retention.
  Future<void> _checkAndBackup({required bool manual}) async {
    final selected = await validateDirectory();
    if (selected == null) return;
    try {
      final now = _now().toLocal();
      final identity = RuntimeBootstrapManager.instance.activeIdentity.id;
      final prefix = 'operit-chats-$identity-';
      final day =
          '${now.year.toString().padLeft(4, '0')}-${now.month.toString().padLeft(2, '0')}-${now.day.toString().padLeft(2, '0')}';
      final backups = <({String name, String day, int timestamp})>[];
      final pattern = RegExp(
        '^${RegExp.escape(prefix)}(?:manual-)?(\\d{4}-\\d{2}-\\d{2})-(\\d+)\\.sqlite(?:\\.gz)?\$',
      );
      for (final name in await _storage.list(selected)) {
        final match = pattern.firstMatch(name);
        if (match == null) continue;
        backups.add((
          name: name,
          day: match.group(1)!,
          timestamp: int.parse(match.group(2)!),
        ));
      }
      if (manual || !backups.any((backup) => backup.day == day)) {
        final name = '$prefix$day-${now.millisecondsSinceEpoch}.sqlite.gz';
        final snapshot = await _storage.create(selected, name);
        backups.add((name: name, day: day, timestamp: snapshot.createdAt));
      }
      backups.sort((a, b) {
        final dateOrder = a.day.compareTo(b.day);
        if (dateOrder != 0) return dateOrder;
        final timeOrder = a.timestamp.compareTo(b.timestamp);
        return timeOrder != 0 ? timeOrder : a.name.compareTo(b.name);
      });
      lastSuccess = DateTime.fromMillisecondsSinceEpoch(backups.last.timestamp);
      for (final old in backups.take(
        (backups.length - 10).clamp(0, backups.length),
      )) {
        await _storage.remove(selected, old.name);
      }
      notifyListeners();
    } catch (failure, stack) {
      _report(failure, stack, invalidDirectory: false);
      // A revoked grant or removed folder must also reopen the directory page.
      try {
        await _storage.check(selected);
      } catch (failure, stack) {
        _report(failure, stack, invalidDirectory: true);
      }
    }
  }

  /// Keeps lifecycle backups paused while a picker or restore owns the selection.
  Future<T?> _withBackupPaused<T>(Future<T?> Function() action) async {
    if (_paused) return null;
    _paused = true;
    try {
      await _active;
      return await action();
    } finally {
      _paused = false;
    }
  }

  /// Preserves the current destination when selection fails or is cancelled.
  Future<bool> selectDirectory() async =>
      await _withBackupPaused(_selectDirectory) ?? false;

  /// Saves only a destination verified through the Host.
  Future<bool> _selectDirectory() async {
    var validatingDirectory = true;
    try {
      final selected = await _storage.select();
      if (selected == null) return false;
      await _storage.check(selected);
      validatingDirectory = false;
      await RuntimeBootstrapManager.instance.saveChatBackupDirectory(
        jsonEncode({'path': selected.path, 'label': selected.label}),
      );
      lastSuccess = null;
      _useDirectory(selected);
      return true;
    } catch (failure, stack) {
      directorySelectionFailed = validatingDirectory;
      _report(
        failure,
        stack,
        invalidDirectory: directory == null || needsDirectory,
      );
      return false;
    }
  }

  /// Opens a folder for this recovery session without changing the backup destination.
  Future<PersistentDirectory?> selectRestoreDirectory() =>
      _withBackupPaused(_storage.select);

  /// Lists backups in the chosen source by filename without reading their contents.
  Future<List<ChatBackupSnapshot>> listSnapshots(
    PersistentDirectory source,
  ) async {
    await _active;
    final snapshots = <ChatBackupSnapshot>[];
    final pattern = RegExp(r'^operit-chats-.+-(\d+)\.sqlite(?:\.gz)?$');
    for (final name in await _storage.list(source)) {
      final match = pattern.firstMatch(name);
      if (match == null) continue;
      snapshots.add(
        ChatBackupSnapshot(name: name, createdAt: int.parse(match.group(1)!)),
      );
    }
    snapshots.sort((a, b) => b.createdAt.compareTo(a.createdAt));
    return snapshots;
  }

  /// Prevents resume checks and retention throughout the picker and confirmation.
  Future<ChatBackupPreview?> restoreSnapshot({
    required Future<bool> Function(String name, ChatBackupPreview preview)
    confirm,
    ({PersistentDirectory source, String name})? backup,
  }) => _withBackupPaused(() async {
    final path = backup == null
        ? await _storage.pickBackup()
        : await _storage.stage(backup.source, backup.name);
    if (path == null) return null;
    var installed = false;
    try {
      final preview = await _storage.inspect(path);
      if (!await confirm(path.split('/').last, preview)) return null;
      await _storage.restore(path, preview);
      installed = true;
      return preview;
    } finally {
      // A successful restore moves the staged file into place.
      if (!installed) await _storage.discard(path);
    }
  });

  /// Defers setup for this process only, while keeping the unprotected status visible in settings.
  void deferDirectoryPrompt() {
    promptDeferred = true;
    notifyListeners();
  }

  /// Retains actionable failures while keeping the lifecycle observer free of uncaught errors.
  void _report(
    Object failure,
    StackTrace stack, {
    required bool invalidDirectory,
  }) {
    error = '$failure';
    needsDirectory = invalidDirectory;
    ClientLogger.e(
      'Chat backup failed',
      tag: 'ChatBackup',
      error: failure,
      stackTrace: stack,
    );
    notifyListeners();
  }
}
