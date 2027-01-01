// ignore_for_file: file_names

import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:operit_keep_alive/operit_keep_alive.dart';
import 'package:path/path.dart' as path;

import '../runtime/RuntimeBootstrapModels.dart';
import 'DesktopWindowSession.dart';

/// Coordinates GUI processes independently of the shared Core and CLI selection.
class DesktopIdentityWindows {
  /// Uses the installation's client directory even when identity roots are custom.
  DesktopIdentityWindows(String defaultRuntime)
    : _directory = Directory(
        path.join(path.dirname(defaultRuntime), 'client', 'windows'),
      );

  final Directory _directory;
  final _tray = OperitKeepAlive.instance;
  Future<void> _tail = Future.value();
  late RandomAccessFile _lease;
  late String _identity;
  late String _preferred;
  bool _continueRestore = false;
  StreamSubscription<void>? _activations;

  /// Keeps session files separate from the backed-up registry.
  File _file(String name) => File(path.join(_directory.path, name));

  /// Reads only complete snapshots published by the previous launcher.
  Future<DesktopWindowSession> _read() async {
    final file = _file('session.json');
    if (!await file.exists()) return DesktopWindowSession();
    return DesktopWindowSession.fromJson(
      jsonDecode(await file.readAsString()) as Map<String, dynamic>,
    );
  }

  /// Uses an OS-held lease so crashed processes cannot keep an identity reserved.
  Future<bool> _alive(int owner) async {
    final file = _file('$owner.lock');
    final handle = await file.open(mode: FileMode.append);
    try {
      await handle.lock(FileLock.exclusive);
    } on FileSystemException catch (error) {
      // Nonblocking lock contention: EAGAIN, EACCES or ERROR_LOCK_VIOLATION.
      if (!const {11, 13, 33, 35}.contains(error.osError?.errorCode)) rethrow;
      return true;
    } finally {
      await handle.close();
    }
    await file.delete();
    return false;
  }

  /// Serializes local callbacks and cross-process read-modify-write operations.
  Future<T> _update<T>(FutureOr<T> Function(DesktopWindowSession) change) {
    final result = _tail.then((_) async {
      final lock = await _file('session.lock').open(mode: FileMode.append);
      try {
        await lock.lock(FileLock.blockingExclusive);
        final session = await _read();
        for (final entry in session.owners.entries.toList()) {
          if (entry.value != pid && !await _alive(entry.value)) {
            session.release(entry.key);
          }
        }
        final value = await change(session);
        final staged = _file('session.tmp');
        await staged.writeAsString(jsonEncode(session), flush: true);
        await staged.rename(_file('session.json').path);
        return value;
      } finally {
        await lock.close();
      }
    });
    _tail = result.then<void>((_) {}, onError: (Object _, StackTrace _) {});
    return result;
  }

  /// Admits one identity, or signals its retained window before starting any Core.
  Future<LocalRuntimeStorageConfig?> claim(
    Future<LocalRuntimeStorageConfig> Function() load,
  ) async {
    await _directory.create(recursive: true);
    final config = await _update((session) async {
      final stored = await load();
      _preferred = stored.activeIdentityId;
      final ids = stored.identities.map((item) => item.id).toList();
      session.owners.removeWhere((id, owner) {
        if (owner != pid) return false;
        session.visible.remove(id);
        return true;
      });
      // Wake retained windows directly. Only missing owners require a new process.
      String? selected;
      do {
        final id = session.next(ids, _preferred);
        final owner = session.owners[id];
        if (owner == null) {
          if (selected != null) break;
          selected = id;
        } else {
          await _file('$owner.show').create();
        }
        session.show(id);
      } while (session.restore.isNotEmpty);
      if (selected == null) return null;
      _continueRestore = session.restore.isNotEmpty;
      _lease = await _file('$pid.lock').open(mode: FileMode.append);
      await _lease.lock(FileLock.exclusive);
      session.owners[selected] = pid;
      _identity = selected;
      return stored.copyWith(activeIdentityId: selected);
    });
    if (config == null) await _tray.quit();
    return config;
  }

  /// Shares the parent's identity with its detached Flutter engines.
  Future<String> processIdentity() async => (await _read()).owners.entries
      .singleWhere((entry) => entry.value == pid)
      .key;

  /// Installs the main-window handler before its tray becomes interactive.
  void bind() {
    _tray.onWindowAction = _handle;
  }

  /// Observes durable activation requests, including ones received during startup.
  Future<void> ready() async {
    final request = _file('$pid.show');
    final changes = _directory
        .watch(events: FileSystemEvent.create)
        .where((event) => path.basename(event.path) == '$pid.show');
    _activations = changes.asyncMap((_) => _present(request)).listen(null);
    await _present(request);
    if (_continueRestore) await _tray.launchWindow();
  }

  /// Consumes a single show request without starting another runtime.
  Future<void> _present(File request) async {
    try {
      await request.delete();
    } on PathNotFoundException {
      // The startup snapshot and the watcher can observe the same request.
      return;
    }
    await _tray.showWindow();
  }

  /// Handles deliberate user actions separately from focus and minimize events.
  Future<void> _handle(DesktopWindowAction action) async {
    final now = DateTime.now().millisecondsSinceEpoch;
    switch (action) {
      case DesktopWindowAction.newWindow:
        await _tray.launchWindow();
      case DesktopWindowAction.shown:
        await _update((session) {
          if (!session.visible.contains(_identity)) session.show(_identity);
        });
      case DesktopWindowAction.hidden:
        await _update((session) => session.close(_identity, now));
      case DesktopWindowAction.closing:
        await leave();
      case DesktopWindowAction.exit:
        await leave();
        await _tray.quit();
    }
  }

  /// Records the exit and runs the optional shutdown while admission is locked.
  Future<void> leave({Future<void> Function()? onLastWindow}) async {
    final now = DateTime.now().millisecondsSinceEpoch;
    await _update((session) async {
      session.close(_identity, now);
      session.release(_identity);
      if (session.owners.isEmpty && onLastWindow != null) {
        await onLastWindow();
      }
    });
    await _activations?.cancel();
    await _lease.close();
    await _file('$pid.lock').delete();
  }

  /// Keeps the saved default independent of which window edits its preferences.
  Future<void> save(
    LocalRuntimeStorageConfig config,
    Future<void> Function(String) write,
  ) => _update((session) async {
    final next = config.activeIdentityId;
    final switching = next != _identity;
    final ids = config.identities.map((entry) => entry.id).toSet();
    if (!ids.containsAll(session.owners.keys) ||
        (switching && session.owners.containsKey(next))) {
      throw StateError('This identity already has a desktop window');
    }
    final preferred = switching || !ids.contains(_preferred)
        ? next
        : _preferred;
    await write(preferred);
    _preferred = preferred;
    if (switching) {
      session.release(_identity);
      session.owners[next] = pid;
      session.show(next);
      _identity = next;
    }
  });
}
