// ignore_for_file: file_names

import 'dart:async';
import 'dart:convert';

import 'package:flutter/material.dart';
import 'package:path/path.dart' as path;

import '../bridge/PlatformCoreProxy.dart';
import '../host/DesktopIdentityWindows.dart';
import '../logging/ClientLogger.dart';
import 'RuntimeBootstrapModels.dart';

export 'RuntimeBootstrapModels.dart';

class LocalRuntimeStorageBridge {
  const LocalRuntimeStorageBridge._();

  /// Resolves the isolated runtime and workspace roots for one identity.
  static Future<RuntimeStoragePaths> pathsForConfig(
    LocalRuntimeStorageConfig config,
  ) {
    config.validate();
    return pathsForRoots(
      path.join(config.runtimeRoot, 'identities', config.activeIdentityId),
      path.join(config.workspaceRoot, 'identities', config.activeIdentityId),
    );
  }

  /// Reads the platform default runtime and workspace roots.
  static Future<RuntimeStoragePaths> defaultPaths() async {
    return RuntimeStoragePaths.fromMap(
      await platformCoreProxy.runtimeStorageDefaults(),
    );
  }

  /// Validates and resolves explicit runtime and workspace roots.
  static Future<RuntimeStoragePaths> pathsForRoots(
    String runtimeRoot,
    String workspaceRoot,
  ) async {
    final normalizedRuntimeRoot = runtimeRoot.trim();
    final normalizedWorkspaceRoot = workspaceRoot.trim();
    if (normalizedRuntimeRoot.isEmpty || normalizedWorkspaceRoot.isEmpty) {
      throw ArgumentError('runtime and workspace roots must not be empty');
    }
    return RuntimeStoragePaths.fromMap(
      await platformCoreProxy.runtimeStoragePaths(
        normalizedRuntimeRoot,
        normalizedWorkspaceRoot,
      ),
    );
  }

  /// Installs local storage roots and permits repeated identical configuration.
  static Future<void> apply(LocalRuntimeStorageConfig config) async {
    if (!config.confirmed) {
      throw StateError('local runtime storage config is not confirmed');
    }
    final resolved = await pathsForConfig(config);
    await platformCoreProxy.setRuntimeStorageRoots(
      resolved.runtimeRoot,
      resolved.workspaceRoot,
    );
  }
}

class RuntimeBootstrapManager extends ChangeNotifier {
  RuntimeBootstrapManager._();

  static final RuntimeBootstrapManager instance = RuntimeBootstrapManager._();
  static const String _logTag = 'RuntimeBootstrap';
  static const String _startupThemeModeKey = 'startupThemeMode';

  LocalRuntimeStorageConfig _config =
      LocalRuntimeStorageConfig.platformDefault();
  ThemeMode _startupThemeMode = ThemeMode.system;
  Future<void>? _bootstrapWriteTail;
  String? _nextIdentityId;
  int? _persistedUpdatedAt;
  DesktopIdentityWindows? _windows;

  /// Releases owner subscriptions before dispatch changes identity.
  Future<void> Function()? prepareIdentitySwitch;
  /// Restores owner subscriptions after admission succeeds or fails.
  Future<void> Function()? finishIdentitySwitch;

  /// Returns the current local bootstrap configuration.
  LocalRuntimeStorageConfig get config => _config;

  /// Returns whether local runtime roots have been confirmed.
  bool get runtimeConfigured => _config.confirmed;

  /// Returns every configured isolated user identity.
  List<RuntimeIdentity> get identities => _config.identities;

  /// Returns the identity selected for this application process.
  RuntimeIdentity get activeIdentity => _config.activeIdentity;

  /// Returns the client-cached theme mode used during startup rendering.
  ThemeMode get startupThemeMode => _startupThemeMode;

  /// Reads or creates the registry while the desktop launcher owns admission.
  Future<LocalRuntimeStorageConfig> _loadConfig() async {
    final encoded = await platformCoreProxy.runtimeBootstrapRead();
    if (encoded == null) {
      _persistedUpdatedAt = null;
      _startupThemeMode = ThemeMode.system;
      final initial = LocalRuntimeStorageConfig.platformDefault();
      await _serializeBootstrapWrite(() => _writeBootstrapConfig(initial));
      return initial;
    }
    final decoded = jsonDecode(encoded) as Map<String, Object?>;
    _startupThemeMode = _decodeStartupThemeMode(decoded[_startupThemeModeKey]);
    return LocalRuntimeStorageConfig.fromJson(decoded);
  }

  /// Records the desktop exit and allows shutdown once the last window leaves.
  Future<void> leaveDesktopWindow({
    required Future<void> Function() onLastWindow,
  }) async => _windows?.leave(onLastWindow: onLastWindow);

  /// Returns false when this launch was delivered to an existing desktop owner.
  Future<bool> initialize({DesktopIdentityWindows? windows}) async {
    final stopwatch = Stopwatch()..start();
    try {
      final readStopwatch = Stopwatch()..start();
      final storedConfig = windows == null
          ? await _loadConfig()
          : await windows.claim(_loadConfig);
      if (storedConfig == null) return false;
      _windows = windows;
      ClientLogger.v(
        'config read done localConfirmed=${storedConfig.confirmed} elapsedMs=${readStopwatch.elapsedMilliseconds}',
        tag: _logTag,
        verboseLevel: VerboseLevel.level1,
      );
      _config = storedConfig;
      if (storedConfig.confirmed) {
        final storageStopwatch = Stopwatch()..start();
        ClientLogger.v(
          'local storage apply start runtimeRoot=${storedConfig.runtimeRoot} workspaceRoot=${storedConfig.workspaceRoot}',
          tag: _logTag,
          verboseLevel: VerboseLevel.level1,
        );
        await LocalRuntimeStorageBridge.apply(storedConfig);
        ClientLogger.v(
          'local storage apply done elapsedMs=${storageStopwatch.elapsedMilliseconds}',
          tag: _logTag,
          verboseLevel: VerboseLevel.level1,
        );
      }
      await _apply(storedConfig, persist: false);
      ClientLogger.v(
        'initialize done elapsedMs=${stopwatch.elapsedMilliseconds}',
        tag: _logTag,
        verboseLevel: VerboseLevel.level1,
      );
      return true;
    } catch (error, stackTrace) {
      ClientLogger.e(
        'initialize failed elapsedMs=${stopwatch.elapsedMilliseconds}',
        tag: _logTag,
        error: error,
        stackTrace: stackTrace,
      );
      rethrow;
    }
  }

  /// Loads persisted bootstrap state for a secondary Flutter engine.
  ///
  /// Detached windows share the native Rust runtime with the main engine, so
  /// they must not apply storage roots or start the process-owned runtime a
  /// second time. They still need the persisted configuration in order to
  /// render the normal themed UI instead of the unconfigured bootstrap view.
  Future<void> initializeForDetachedWindow({
    DesktopIdentityWindows? windows,
  }) async {
    final encoded = await platformCoreProxy.runtimeBootstrapRead();
    if (encoded == null) {
      await _apply(LocalRuntimeStorageConfig.platformDefault(), persist: false);
      return;
    }
    final decoded = jsonDecode(encoded) as Map<String, Object?>;
    _startupThemeMode = _decodeStartupThemeMode(decoded[_startupThemeModeKey]);
    final config = LocalRuntimeStorageConfig.fromJson(decoded);
    await _apply(
      windows == null
          ? config
          : config.copyWith(activeIdentityId: await windows.processIdentity()),
      persist: false,
    );
  }

  /// Returns native storage paths for the stored local runtime config.
  Future<RuntimeStoragePaths> localRuntimeStoragePaths() {
    if (!_config.confirmed) {
      throw StateError('local runtime storage config is not confirmed');
    }
    return LocalRuntimeStorageBridge.pathsForConfig(_config);
  }

  /// Returns normalized base roots shared by every configured identity.
  Future<RuntimeStoragePaths> localRuntimeStorageBasePaths() {
    if (!_config.confirmed) {
      throw StateError('local runtime storage config is not confirmed');
    }
    return LocalRuntimeStorageBridge.pathsForRoots(
      _config.runtimeRoot,
      _config.workspaceRoot,
    );
  }

  /// Returns the platform default runtime and workspace roots.
  Future<RuntimeStoragePaths> localRuntimeStorageDefaultPaths() {
    return LocalRuntimeStorageBridge.defaultPaths();
  }

  /// Returns native storage paths for candidate runtime and workspace roots.
  Future<RuntimeStoragePaths> localRuntimeStoragePathsForRoots(
    String runtimeRoot,
    String workspaceRoot,
  ) async {
    final roots = await LocalRuntimeStorageBridge.pathsForRoots(
      runtimeRoot,
      workspaceRoot,
    );
    if (roots.sameDirectory ||
        path.equals(roots.runtimeRoot, roots.workspaceRoot)) {
      throw const SameStorageDirectoryException();
    }
    return roots;
  }

  /// Resolves candidate base roots into the active identity's isolated roots.
  Future<RuntimeStoragePaths> localRuntimeStoragePathsForIdentityRoots(
    String runtimeRoot,
    String workspaceRoot,
  ) {
    final candidate = _config.copyWith(
      runtimeRoot: runtimeRoot.trim(),
      workspaceRoot: workspaceRoot.trim(),
    );
    return LocalRuntimeStorageBridge.pathsForConfig(candidate);
  }

  /// Creates a new isolated identity without changing the running runtime.
  Future<RuntimeIdentity> createIdentity([String name = '']) async {
    final identity = RuntimeIdentity.create(name);
    await _updateBootstrapConfig(
      () => _config.copyWith(
        identities: <RuntimeIdentity>[...identities, identity],
        updatedAt: DateTime.now().millisecondsSinceEpoch,
      ),
    );
    return identity;
  }

  /// Renames one isolated identity without changing its storage roots.
  Future<void> renameIdentity(String identityId, String name) {
    return _updateBootstrapConfig(() {
      _requireIdentity(identityId);
      return _config.copyWith(
        identities: <RuntimeIdentity>[
          for (final identity in identities)
            identity.id == identityId ? identity.rename(name) : identity,
        ],
        updatedAt: DateTime.now().millisecondsSinceEpoch,
      );
    });
  }

  /// Removes an inactive identity from the local registry while retaining its files.
  Future<void> deleteIdentity(String identityId) {
    return _updateBootstrapConfig(() {
      _requireIdentity(identityId);
      if (identityId == activeIdentity.id || identityId == _nextIdentityId) {
        throw StateError(
          'cannot delete a running or selected runtime identity',
        );
      }
      return _config.copyWith(
        chatBackupDirectories: Map.unmodifiable(
          {..._config.chatBackupDirectories}..remove(identityId),
        ),
        chatBackupRetentionCounts: Map.unmodifiable(
          {..._config.chatBackupRetentionCounts}..remove(identityId),
        ),
        identities: identities
            .where((identity) => identity.id != identityId)
            .toList(growable: false),
        updatedAt: DateTime.now().millisecondsSinceEpoch,
      );
    });
  }

  /// Rejects operations targeting an identity outside the local registry.
  void _requireIdentity(String identityId) {
    if (!identities.any((identity) => identity.id == identityId)) {
      throw StateError('runtime identity does not exist: $identityId');
    }
  }

  /// Serializes identity changes and publishes selection only after successful admission.
  Future<void> switchIdentity(String identityId) =>
      _serializeBootstrapWrite(() async {
        _requireIdentity(identityId);
        if (identityId == activeIdentity.id) return;
        final previous = _config;
        final candidate = previous.copyWith(
          activeIdentityId: identityId,
          updatedAt: DateTime.now().millisecondsSinceEpoch,
        );
        final roots = await LocalRuntimeStorageBridge.pathsForConfig(candidate);
        var applied = false;
        try {
          await prepareIdentitySwitch?.call();
          final switched = await platformCoreProxy.switchRuntimeIdentity(
            roots.runtimeRoot,
            roots.workspaceRoot,
          );
          if (switched == null) {
            await _writeBootstrapConfig(candidate);
            // Later writes must retain the saved selection until the new process starts.
            _nextIdentityId = identityId;
            await platformCoreProxy.restartApplication();
            return;
          }
          if (switched != identityId) {
            throw StateError(
              'Runtime switched to an unexpected identity: $switched',
            );
          }
          try {
            await _writeBootstrapConfig(candidate);
          } catch (_) {
            // Restore the admitted runtime if persisting the selection failed.
            final oldRoots = await LocalRuntimeStorageBridge.pathsForConfig(
              previous,
            );
            await platformCoreProxy.switchRuntimeIdentity(
              oldRoots.runtimeRoot,
              oldRoots.workspaceRoot,
            );
            rethrow;
          }
          _config = candidate;
          _nextIdentityId = null;
          applied = true;
        } finally {
          try {
            await finishIdentitySwitch?.call();
          } finally {
            if (applied) notifyListeners();
          }
        }
      });

  /// Confirms and persists the local runtime and workspace roots.
  Future<void> confirmLocalRuntimeStorage(
    String runtimeRoot,
    String workspaceRoot,
  ) async {
    final normalizedRuntimeRoot = runtimeRoot.trim();
    final normalizedWorkspaceRoot = workspaceRoot.trim();
    // Identity switches keep these base roots and only remount
    // identities/<id> during startup. Confirming them again is not a change.
    if (_config.confirmed &&
        _config.runtimeRoot == normalizedRuntimeRoot &&
        _config.workspaceRoot == normalizedWorkspaceRoot) {
      ClientLogger.i(
        'confirm local runtime storage skipped unchanged roots',
        tag: _logTag,
      );
      return;
    }
    final stopwatch = Stopwatch()..start();
    ClientLogger.v(
      'confirm local runtime storage start runtimeRoot=$normalizedRuntimeRoot workspaceRoot=$normalizedWorkspaceRoot',
      tag: _logTag,
      verboseLevel: VerboseLevel.level1,
    );
    final localStorage = _config.copyWith(
      confirmed: true,
      runtimeRoot: normalizedRuntimeRoot,
      workspaceRoot: normalizedWorkspaceRoot,
      updatedAt: DateTime.now().millisecondsSinceEpoch,
    );
    await LocalRuntimeStorageBridge.apply(localStorage);
    await _apply(localStorage, persist: true);
    // Startup logs were kept in memory while onboarding was unconfigured.
    // Attach only after the native bridge has accepted the confirmed roots so
    // the queued entries can be flushed safely.
    ClientLogger.attachPersistentStorage();
    ClientLogger.i(
      'confirm local runtime storage done elapsedMs=${stopwatch.elapsedMilliseconds}',
      tag: _logTag,
    );
  }

  /// Persists migrated local runtime and workspace roots.
  Future<void> persistMigratedLocalRuntimeStorage(
    String runtimeRoot,
    String workspaceRoot,
  ) async {
    final stopwatch = Stopwatch()..start();
    ClientLogger.v(
      'persist migrated local runtime storage start runtimeRoot=$runtimeRoot workspaceRoot=$workspaceRoot',
      tag: _logTag,
      verboseLevel: VerboseLevel.level1,
    );
    final localStorage = _config.copyWith(
      confirmed: true,
      runtimeRoot: runtimeRoot.trim(),
      workspaceRoot: workspaceRoot.trim(),
      updatedAt: DateTime.now().millisecondsSinceEpoch,
    );
    await _apply(localStorage, persist: true);
    ClientLogger.attachPersistentStorage();
    ClientLogger.i(
      'persist migrated local runtime storage done elapsedMs=${stopwatch.elapsedMilliseconds}',
      tag: _logTag,
    );
  }

  /// Saves a mount for its original owner, even when another bootstrap write is queued.
  Future<void> saveChatBackupDirectory(String directory) {
    final owner = activeIdentity.id;
    return _updateBootstrapConfig(() {
      _requireIdentity(owner);
      return _config.copyWith(
        chatBackupDirectories: Map.unmodifiable({
          ..._config.chatBackupDirectories,
          owner: directory,
        }),
        clearLegacyChatBackupDirectory:
            directory == _config.legacyChatBackupDirectory,
      );
    });
  }

  /// Persists the scheduled backup limit for the identity that owns the backups.
  Future<void> saveChatBackupRetentionCount(int count) {
    final owner = activeIdentity.id;
    return _updateBootstrapConfig(() {
      _requireIdentity(owner);
      return _config.copyWith(
        chatBackupRetentionCounts: Map.unmodifiable({
          ..._config.chatBackupRetentionCounts,
          owner: count,
        }),
      );
    });
  }

  /// Persists the theme mode needed before Core preferences become available.
  Future<void> saveStartupThemeMode(ThemeMode themeMode) {
    return _serializeBootstrapWrite(() async {
      if (_startupThemeMode == themeMode) {
        return;
      }
      await _writeBootstrapConfig(
        _config.copyWith(activeIdentityId: _nextIdentityId),
        startupThemeMode: themeMode,
      );
      _startupThemeMode = themeMode;
    });
  }

  /// Applies one local runtime storage configuration.
  Future<void> _apply(
    LocalRuntimeStorageConfig config, {
    required bool persist,
  }) async {
    final stopwatch = Stopwatch()..start();
    ClientLogger.v(
      'apply start persist=$persist',
      tag: _logTag,
      verboseLevel: VerboseLevel.level1,
    );
    if (persist) {
      await _updateBootstrapConfig(
        () => _config.copyWith(
          confirmed: config.confirmed,
          runtimeRoot: config.runtimeRoot,
          workspaceRoot: config.workspaceRoot,
          updatedAt: config.updatedAt,
        ),
      );
    } else {
      _config = config;
      _persistedUpdatedAt = config.updatedAt;
      _nextIdentityId = null;
      notifyListeners();
    }
    if (config.confirmed) {
      ClientLogger.attachPersistentStorage();
    }
    ClientLogger.v(
      'apply done persist=$persist elapsedMs=${stopwatch.elapsedMilliseconds}',
      tag: _logTag,
      verboseLevel: VerboseLevel.level1,
    );
  }

  /// Publishes a configuration only after the Host has persisted it.
  Future<void> _updateBootstrapConfig(
    LocalRuntimeStorageConfig Function() update,
  ) {
    return _serializeBootstrapWrite(() async {
      final next = update();
      await _writeBootstrapConfig(
        next.copyWith(activeIdentityId: _nextIdentityId),
      );
      _config = next;
      notifyListeners();
    });
  }

  /// Queues each bootstrap mutation against the latest persisted state.
  Future<void> _serializeBootstrapWrite(Future<void> Function() operation) {
    final pending = _bootstrapWriteTail;
    final write = pending == null
        ? operation()
        : pending.then((_) => operation());
    final tail = write.then<void>((_) {}, onError: (Object _, StackTrace _) {});
    _bootstrapWriteTail = tail;
    return write.whenComplete(() {
      if (identical(_bootstrapWriteTail, tail)) {
        _bootstrapWriteTail = null;
      }
    });
  }

  /// Writes one validated bootstrap configuration through the platform Host.
  Future<void> _writeBootstrapConfig(
    LocalRuntimeStorageConfig config, {
    ThemeMode? startupThemeMode,
  }) async {
    config.validate();
    final encodedConfig = <String, Object?>{
      ...config.toJson(),
      // The Host checks this against the saved registry before replacing it.
      'expectedUpdatedAt': _persistedUpdatedAt,
      _startupThemeModeKey: (startupThemeMode ?? _startupThemeMode).name,
    };

    /// Writes the GUI default separately from the identity of this window.
    Future<void> write(String preferred) {
      encodedConfig['activeIdentityId'] = preferred;
      return platformCoreProxy.runtimeBootstrapWrite(jsonEncode(encodedConfig));
    }

    final windows = _windows;
    if (windows == null) {
      await write(config.activeIdentityId);
    } else {
      await windows.save(config, write);
    }
    _persistedUpdatedAt = config.updatedAt;
  }
}

/// Decodes the persisted client startup theme mode.
ThemeMode _decodeStartupThemeMode(Object? value) {
  if (value == null) {
    return ThemeMode.system;
  }
  if (value is! String) {
    throw const FormatException('startup theme mode must be a string');
  }
  return switch (value) {
    'system' => ThemeMode.system,
    'light' => ThemeMode.light,
    'dark' => ThemeMode.dark,
    _ => throw FormatException('invalid startup theme mode: $value'),
  };
}
