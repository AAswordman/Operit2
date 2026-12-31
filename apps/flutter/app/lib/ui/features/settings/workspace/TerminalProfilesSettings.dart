// ignore_for_file: file_names

import 'dart:async';
import 'dart:convert';

import 'package:flutter/material.dart';
import 'package:operit_ui/operit_ui.dart'
    show OperitFontWeight, showOperitDialog;
import 'package:flutter/services.dart';

import '../../../../core/proxy/generated/CoreProxyClients.g.dart';
import '../../../../core/proxy/generated/CoreProxyModels.g.dart';
import 'package:operit2/l10n/AppLocalization.dart';
import '../../../common/TerminalLabels.dart';
import '../../../common/components/M3LoadingIndicator.dart';
import '../components/SettingsControlStyles.dart';
import '../components/SettingsSatinControls.dart';
import 'WorkspaceSettingsSection.dart';

const _wslDistributionField = 'wslDistribution';

/// Edits device-owned profiles using fields registered by the active Core host.
class TerminalProfilesSettings extends StatefulWidget {
  /// Creates a terminal settings section backed by the selected Core connection.
  const TerminalProfilesSettings({super.key, required this.clients});

  final GeneratedCoreProxyClients clients;

  /// Creates the profile editor state.
  @override
  State<TerminalProfilesSettings> createState() =>
      _TerminalProfilesSettingsState();
}

class _TerminalProfilesSettingsState extends State<TerminalProfilesSettings>
    with WidgetsBindingObserver {
  static const _loadTimeout = Duration(seconds: 20);

  TerminalProfileSettings? _settings;
  List<TerminalProfileSupport> _support = [];
  List<TerminalDistribution> _distributions = [];
  final Map<String, RuntimeTerminalInstall> _installs = {};
  final Map<String, String> _installNames = {};
  final Map<String, Object> _installErrors = {};
  final Set<String> _startingInstalls = {};
  final Set<String> _cancellingInstalls = {};
  Timer? _pollTimer;
  bool _polling = false;
  Object? _progressError;
  Object? _error;
  Object? _distributionError;
  bool _profilesLoading = true;
  bool _distributionsLoading = true;
  int _loadGeneration = 0;
  int _storageLoadGeneration = 0;
  bool _saving = false;
  bool _openingEditor = false;
  TerminalDistributionStorage? _storage;
  Object? _storageError;
  bool _storageLoading = false;
  bool _storageBusy = false;

  /// Disables conflicting profile and storage edits while a mutation is pending.
  bool get _busy => _saving || _storageBusy;

  /// Disables storage controls while a refresh or mutation is pending.
  bool get _storageControlsBusy => _busy || _storageLoading;

  /// Loads the saved profiles and host-registered editing capabilities together.
  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addObserver(this);
    unawaited(_load());
    unawaited(_loadStorage());
  }

  /// Retries transient Core reads when Android restores the foreground app.
  @override
  void didChangeAppLifecycleState(AppLifecycleState state) {
    if (state != AppLifecycleState.resumed) return;
    unawaited(_load());
    unawaited(_loadStorage(force: true));
  }

  /// Reloads the page when its Core connection owner changes.
  @override
  void didUpdateWidget(covariant TerminalProfilesSettings oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (!identical(oldWidget.clients, widget.clients)) {
      unawaited(_load());
      unawaited(_loadStorage(force: true));
    }
  }

  /// Refreshes disk usage separately so a filesystem error never hides the profile editor.
  Future<void> _loadStorage({bool force = false}) async {
    if (!mounted || (_storageLoading && !force)) return;
    final generation = ++_storageLoadGeneration;
    setState(() => _storageLoading = true);
    try {
      final storage = await widget.clients.servicesRuntimeTerminalService
          .terminalDistributionStorage()
          .timeout(_loadTimeout);
      if (mounted && generation == _storageLoadGeneration) {
        setState(() {
          _storage = storage;
          _storageError = null;
        });
      }
    } catch (error) {
      if (mounted && generation == _storageLoadGeneration) {
        setState(() => _storageError = error);
      }
    } finally {
      if (mounted && generation == _storageLoadGeneration) {
        setState(() => _storageLoading = false);
      }
    }
  }

  /// Runs one host-owned action and reloads both references and remaining files even after partial failure.
  Future<void> _manageStorage(Future<void> Function() action) async {
    if (_busy) return;
    setState(() => _storageBusy = true);
    Object? failure;
    try {
      await action();
    } catch (error) {
      failure = error;
    }
    await _load();
    await _loadStorage();
    if (mounted) {
      setState(() {
        _storageBusy = false;
        if (failure != null) _storageError = failure;
      });
    }
  }

  /// Names every saved launch profile referencing the same installed filesystem.
  List<TerminalProfile> _instanceProfiles(
    TerminalDistributionInstance instance,
  ) =>
      _settings?.profiles
          .where((profile) => instance.profileIds.contains(profile.id))
          .toList() ??
      [];

  /// Explains permanent file removal and requires another default before uninstalling its filesystem.
  Future<void> _uninstall(TerminalDistributionInstance instance) async {
    final l10n = context.l10n;
    final profiles = _instanceProfiles(instance);
    final isDefault = instance.profileIds.contains(_settings?.defaultProfileId);
    final confirmed = await showOperitDialog<bool>(
      context: context,
      builder: (context) => AlertDialog(
        title: Text(l10n.terminalDistributionUninstall),
        scrollable: true,
        content: Column(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            Text(l10n.terminalDistributionUninstallDescription),
            const SizedBox(height: 12),
            SelectableText(instance.rootfsPath),
            if (profiles.isNotEmpty) ...[
              const SizedBox(height: 12),
              Text(
                l10n.terminalDistributionLinkedProfiles(
                  profiles
                      .map(
                        (profile) => TerminalLabels.profileName(l10n, profile),
                      )
                      .join(', '),
                ),
              ),
            ],
            if (isDefault) ...[
              const SizedBox(height: 12),
              Text(l10n.terminalDistributionChangeDefault),
            ],
          ],
        ),
        actions: [
          TextButton(
            onPressed: () => Navigator.pop(context, false),
            child: Text(l10n.cancel),
          ),
          TextButton(
            onPressed: isDefault ? null : () => Navigator.pop(context, true),
            style: TextButton.styleFrom(
              foregroundColor: Theme.of(context).colorScheme.error,
            ),
            child: Text(l10n.terminalDistributionUninstall),
          ),
        ],
      ),
    );
    if (!mounted || confirmed != true) return;
    await _manageStorage(
      () => widget.clients.servicesRuntimeTerminalService
          .removeTerminalDistribution(instanceId: instance.instanceId),
    );
  }

  /// Clears resumable download files only after explaining that future downloads start again.
  Future<void> _clearCache() async {
    final l10n = context.l10n;
    final confirmed = await showOperitDialog<bool>(
      context: context,
      builder: (context) => AlertDialog(
        title: Text(l10n.terminalDistributionClearCache),
        content: Text(l10n.terminalDistributionClearCacheDescription),
        actions: [
          TextButton(
            onPressed: () => Navigator.pop(context, false),
            child: Text(l10n.cancel),
          ),
          TextButton(
            onPressed: () => Navigator.pop(context, true),
            child: Text(l10n.terminalDistributionClearCache),
          ),
        ],
      ),
    );
    if (!mounted || confirmed != true) return;
    await _manageStorage(
      widget
          .clients
          .servicesRuntimeTerminalService
          .clearTerminalDistributionCache,
    );
  }

  /// Opens a directory through the Core host and retains launch errors in the storage section.
  Future<void> _openInstance(TerminalDistributionInstance instance) async {
    try {
      await widget.clients.servicesRuntimeTerminalService
          .openTerminalDistributionDirectory(instanceId: instance.instanceId);
    } catch (error) {
      if (mounted) setState(() => _storageError = error);
    }
  }

  /// Loads profile and distribution groups independently so one slow group cannot hide the other.
  Future<void> _load() async {
    final generation = ++_loadGeneration;
    if (mounted) {
      setState(() {
        _profilesLoading = true;
        _distributionsLoading = true;
        _error = null;
        _distributionError = null;
      });
    }
    final api = widget.clients.servicesRuntimeTerminalService;
    final profileLoad = () async {
      try {
        final (settings, support) = await (
          api.terminalProfileSettings().timeout(_loadTimeout),
          api.terminalProfileSupport().timeout(_loadTimeout),
        ).wait.timeout(_loadTimeout);
        if (!mounted || generation != _loadGeneration) return;
        setState(() {
          _settings = settings;
          _support = support;
          _error = null;
        });
      } catch (error) {
        if (mounted && generation == _loadGeneration) {
          setState(() => _error = error);
        }
      } finally {
        if (mounted && generation == _loadGeneration) {
          setState(() => _profilesLoading = false);
        }
      }
    }();
    final distributionLoad = () async {
      try {
        final (distributions, installs) = await (
          api.terminalDistributions().timeout(_loadTimeout),
          api.terminalDistributionInstalls().timeout(_loadTimeout),
        ).wait.timeout(_loadTimeout);
        if (!mounted || generation != _loadGeneration) return;
        setState(() {
          _distributions = distributions;
          for (final install in installs) {
            _installs[install.distributionId] = install;
          }
          _distributionError = null;
        });
        _schedulePoll();
      } catch (error) {
        if (mounted && generation == _loadGeneration) {
          setState(() => _distributionError = error);
        }
      } finally {
        if (mounted && generation == _loadGeneration) {
          setState(() => _distributionsLoading = false);
        }
      }
    }();
    await Future.wait([profileLoad, distributionLoad]);
  }

  /// Stops UI observation while Core-owned installation workers retain their lifetime.
  @override
  void dispose() {
    WidgetsBinding.instance.removeObserver(this);
    _pollTimer?.cancel();
    super.dispose();
  }

  /// Recognizes terminal job states from the shared installation protocol.
  bool _finished(RuntimeTerminalInstall job) =>
      const {'completed', 'failed', 'cancelled'}.contains(job.state);

  /// Polls only while a Core-owned job is active, including jobs started before reconnecting.
  void _schedulePoll() {
    if (_installs.values.any((job) => !_finished(job))) {
      _pollTimer ??= Timer.periodic(
        const Duration(milliseconds: 500),
        (_) => unawaited(_pollInstalls()),
      );
    } else {
      _pollTimer?.cancel();
      _pollTimer = null;
    }
  }

  /// Refreshes completed profiles without issuing overlapping polling requests.
  Future<void> _pollInstalls() async {
    if (_polling) return;
    _polling = true;
    final observed = Map.of(_installs);
    try {
      final api = widget.clients.servicesRuntimeTerminalService;
      final installs = await api.terminalDistributionInstalls();
      final latest = {for (final job in installs) job.distributionId: job};
      final completed = latest.entries.any((entry) {
        final previous = observed[entry.key];
        return entry.value.state == 'completed' &&
            (previous?.installId != entry.value.installId ||
                previous?.state != 'completed');
      });
      final settled = latest.entries.any((entry) {
        final previous = observed[entry.key];
        return _finished(entry.value) &&
            (previous?.installId != entry.value.installId ||
                previous == null ||
                !_finished(previous));
      });
      final settings = completed ? await api.terminalProfileSettings() : null;
      if (!mounted) return;
      setState(() {
        for (final entry in latest.entries) {
          if (_installs[entry.key]?.installId ==
                  observed[entry.key]?.installId ||
              _installs[entry.key]?.installId == entry.value.installId) {
            _installs[entry.key] = entry.value;
            if (_finished(entry.value)) {
              _cancellingInstalls.remove(entry.value.installId);
            }
          }
        }
        if (settings != null && settings.revision >= _settings!.revision) {
          _settings = settings;
        }
        _progressError = null;
      });
      _schedulePoll();
      if (settled) unawaited(_loadStorage());
    } catch (error) {
      if (mounted) setState(() => _progressError = error);
    } finally {
      _polling = false;
    }
  }

  /// Names a fresh instance so the same distribution can be installed more than once.
  Future<void> _download(TerminalDistribution distribution) async {
    final l10n = context.l10n;
    final form = GlobalKey<FormState>();
    var instanceName = distribution.name;
    final name = await showOperitDialog<String>(
      context: context,
      builder: (context) => AlertDialog(
        title: Text(distribution.name),
        scrollable: true,
        content: SizedBox(
          width: 420,
          child: Form(
            key: form,
            child: Column(
              mainAxisSize: MainAxisSize.min,
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                Text(_distributionDetails(distribution)),
                if (distribution.notice.isNotEmpty) ...[
                  const SizedBox(height: 12),
                  Text(distribution.notice),
                ],
                const SizedBox(height: 16),
                TextFormField(
                  initialValue: distribution.name,
                  onChanged: (value) => instanceName = value,
                  decoration: InputDecoration(
                    labelText: l10n.terminalProfileName,
                  ),
                  validator: (value) => value == null || value.trim().isEmpty
                      ? l10n.terminalProfileNameRequired
                      : null,
                ),
              ],
            ),
          ),
        ),
        actions: [
          TextButton(
            onPressed: () => Navigator.pop(context),
            child: Text(l10n.cancel),
          ),
          FilledButton(
            onPressed: () {
              if (form.currentState!.validate()) {
                Navigator.pop(context, instanceName.trim());
              }
            },
            child: Text(l10n.terminalDistributionDownload),
          ),
        ],
      ),
    );
    if (!mounted || name == null) return;
    await _startInstall(distribution.id, name);
  }

  /// Starts an attempt and retains its name so retry needs no dialog.
  Future<void> _startInstall(String distributionId, String name) async {
    if (_busy || _startingInstalls.contains(distributionId)) return;
    setState(() {
      _installNames[distributionId] = name;
      _installErrors.remove(distributionId);
      _startingInstalls.add(distributionId);
    });
    try {
      final job = await widget.clients.servicesRuntimeTerminalService
          .startTerminalDistributionInstall(
            distributionId: distributionId,
            name: name,
          );
      if (!mounted) return;
      setState(() => _installs[distributionId] = job);
      _schedulePoll();
      unawaited(_pollInstalls());
    } catch (error) {
      if (mounted) setState(() => _installErrors[distributionId] = error);
    } finally {
      if (mounted) setState(() => _startingInstalls.remove(distributionId));
    }
  }

  /// Displays the architecture and download size on both the row and dialog.
  String _distributionDetails(TerminalDistribution distribution) =>
      '${distribution.architecture} · '
      '${_formatMiB(distribution.downloadBytes)} MiB';

  /// Formats byte counts consistently for the catalog and in-flight progress.
  String _formatMiB(int bytes) => (bytes / 1048576).toStringAsFixed(1);

  /// Requests cancellation and lets Core finish cleaning its private staging files.
  Future<void> _cancelInstall(RuntimeTerminalInstall job) async {
    setState(() => _cancellingInstalls.add(job.installId));
    try {
      await widget.clients.servicesRuntimeTerminalService
          .cancelTerminalDistributionInstall(installId: job.installId);
      await _pollInstalls();
    } catch (error) {
      if (mounted) {
        setState(() {
          _cancellingInstalls.remove(job.installId);
          _progressError = error;
        });
      }
    }
  }

  /// Translates installation protocol phases into localized user-facing text.
  String _installState(AppLocalizations l10n, String state) => switch (state) {
    'queued' => l10n.terminalInstallQueued,
    'connecting' => l10n.terminalInstallConnecting,
    'downloading' => l10n.terminalInstallDownloading,
    'verifying' => l10n.terminalInstallVerifying,
    'extracting' => l10n.terminalInstallExtracting,
    'completed' => l10n.terminalInstallCompleted,
    'cancelled' => l10n.terminalInstallCancelled,
    'failed' => l10n.terminalInstallFailed,
    _ => state,
  };

  /// Publishes a complete validated registry and retains the last saved UI state on failure.
  Future<void> _save(TerminalProfileSettings settings) async {
    setState(() => _saving = true);
    try {
      final saved = await widget.clients.servicesRuntimeTerminalService
          .saveTerminalProfileSettings(settings: settings);
      if (mounted) {
        setState(() {
          _settings = saved;
          _error = null;
        });
      }
      unawaited(_loadStorage());
    } catch (error) {
      if (mounted) setState(() => _error = error);
    } finally {
      if (mounted) setState(() => _saving = false);
    }
  }

  /// Opens one editable profile without changing the current default implicitly.
  Future<void> _edit([TerminalProfile? existing]) async {
    if (_openingEditor) return;
    _openingEditor = true;
    try {
      final support = await widget.clients.servicesRuntimeTerminalService
          .terminalProfileSupport();
      if (!mounted) return;
      final profile = await showOperitDialog<TerminalProfile>(
        context: context,
        builder: (context) =>
            _TerminalProfileDialog(profile: existing, support: support),
      );
      if (!mounted || profile == null) return;
      final settings = _settings!;
      final profiles = [...settings.profiles];
      final index = profiles.indexWhere((entry) => entry.id == profile.id);
      if (index == -1) {
        profiles.add(profile);
      } else {
        profiles[index] = profile;
      }
      await _save(
        TerminalProfileSettings(
          schemaVersion: settings.schemaVersion,
          revision: settings.revision,
          defaultProfileId: settings.defaultProfileId,
          profiles: profiles,
        ),
      );
    } catch (error) {
      if (mounted) setState(() => _error = error);
    } finally {
      _openingEditor = false;
    }
  }

  /// Deletes a non-default profile after explaining that its running sessions stay open.
  Future<void> _delete(TerminalProfile profile) async {
    final l10n = context.l10n;
    final confirmed = await showOperitDialog<bool>(
      context: context,
      builder: (context) => AlertDialog(
        title: Text(l10n.terminalProfileDelete),
        content: Text(l10n.terminalProfileDeleteDescription),
        actions: [
          TextButton(
            onPressed: () => Navigator.pop(context, false),
            child: Text(l10n.cancel),
          ),
          TextButton(
            onPressed: () => Navigator.pop(context, true),
            child: Text(l10n.delete),
          ),
        ],
      ),
    );
    if (!mounted || confirmed != true) return;
    final settings = _settings!;
    await _save(
      TerminalProfileSettings(
        schemaVersion: settings.schemaVersion,
        revision: settings.revision,
        defaultProfileId: settings.defaultProfileId,
        profiles: settings.profiles
            .where((entry) => entry.id != profile.id)
            .toList(),
      ),
    );
  }

  /// Saves a different default without modifying any launch profiles.
  void _selectDefault(TerminalProfileSettings settings, String? id) {
    if (id == null || id == settings.defaultProfileId || _busy) return;
    unawaited(
      _save(
        TerminalProfileSettings(
          schemaVersion: settings.schemaVersion,
          revision: settings.revision,
          defaultProfileId: id,
          profiles: settings.profiles,
        ),
      ),
    );
  }

  /// Distinguishes a WSL distribution from a native Bash profile in the list.
  String _profileDescription(AppLocalizations l10n, TerminalProfile profile) {
    if (profile.options['mtExtension'] == 'on') {
      return '${l10n.terminalAndroidBash} · MTermEx';
    }
    final distribution = profile.options[_wslDistributionField];
    return distribution == null
        ? TerminalLabels.implementation(
            l10n,
            profile.terminal,
            profile.terminalType,
          )
        : 'WSL · $distribution';
  }

  /// Shows saved profiles with satin selection cards, header add action, and inline edit/delete.
  @override
  Widget build(BuildContext context) {
    final l10n = context.l10n;
    final settings = _settings;
    final colors = Theme.of(context).colorScheme;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        WorkspaceSettingsSection(
          icon: Icons.terminal_rounded,
          title: l10n.terminalProfilesTitle,
          description: l10n.terminalProfilesDescription,
          action: _SatinAddProfileButton(
            label: l10n.terminalProfileAdd,
            enabled: settings != null && !_busy && _support.isNotEmpty,
            onPressed: _edit,
          ),
          children: [
            if (_error != null) ...[
              SelectableText('$_error', style: TextStyle(color: colors.error)),
              Align(
                alignment: AlignmentDirectional.centerStart,
                child: TextButton(onPressed: _load, child: Text(l10n.retry)),
              ),
            ],
            if (settings == null && _profilesLoading && _error == null)
              const Padding(
                padding: EdgeInsets.symmetric(vertical: 12),
                child: Center(child: M3LoadingIndicator()),
              ),
            if (settings != null) ...[
              _TerminalProfileGrid(
                profiles: settings.profiles,
                defaultProfileId: settings.defaultProfileId,
                busy: _busy,
                labelBuilder: (profile) =>
                    TerminalLabels.profileName(l10n, profile),
                descriptionBuilder: (profile) =>
                    _profileDescription(l10n, profile),
                onSelect: (profile) => _selectDefault(settings, profile.id),
                onEdit: _edit,
                onDelete: _delete,
                editTooltip: l10n.edit,
                deleteTooltip: l10n.delete,
              ),
              if (_saving) ...[
                const SizedBox(height: 10),
                ClipRRect(
                  borderRadius: BorderRadius.circular(4),
                  child: const LinearProgressIndicator(minHeight: 2.5),
                ),
              ],
            ],
          ],
        ),
        if (_storage != null || _storageError != null || _storageLoading)
          _storageSection(l10n),
        if (_distributions.isNotEmpty ||
            _distributionsLoading ||
            _distributionError != null)
          WorkspaceSettingsSection(
            icon: Icons.downloading_rounded,
            title: l10n.terminalDistributionsTitle,
            children: [
              if (_distributionsLoading && _distributions.isEmpty)
                const Padding(
                  padding: EdgeInsets.symmetric(vertical: 12),
                  child: Center(child: M3LoadingIndicator()),
                ),
              if (_distributionError != null) ...[
                Padding(
                  padding: const EdgeInsets.only(bottom: 8),
                  child: SelectableText(
                    '$_distributionError',
                    style: TextStyle(color: colors.error),
                  ),
                ),
                Align(
                  alignment: AlignmentDirectional.centerStart,
                  child: TextButton(onPressed: _load, child: Text(l10n.retry)),
                ),
              ],
              if (_progressError != null)
                Padding(
                  padding: const EdgeInsets.only(bottom: 8),
                  child: SelectableText(
                    '$_progressError',
                    style: TextStyle(color: colors.error),
                  ),
                ),
              if (_distributions.isNotEmpty)
                _TerminalSettingsRows(
                  rows: [
                    for (final distribution in _distributions)
                      _distributionRow(l10n, distribution),
                  ],
                ),
            ],
          ),
      ],
    );
  }

  /// Uses the existing workspace section, inset rows, and settings controls for filesystem management.
  Widget _storageSection(AppLocalizations l10n) {
    final storage = _storage;
    final theme = Theme.of(context);
    return WorkspaceSettingsSection(
      icon: Icons.inventory_2_outlined,
      title: l10n.terminalDistributionStorageTitle,
      description: l10n.terminalDistributionStorageDescription,
      action: _SatinRefreshIconButton(
        tooltip: l10n.settingsWorkspaceRefresh,
        label: l10n.settingsWorkspaceRefresh,
        enabled: !_storageControlsBusy,
        onPressed: _loadStorage,
      ),
      children: [
        if (_storageError != null)
          Padding(
            padding: const EdgeInsets.only(bottom: 8),
            child: SelectableText(
              '$_storageError',
              style: TextStyle(color: theme.colorScheme.error),
            ),
          ),
        if (storage != null) ...[
          SelectableText(
            storage.directory,
            style: theme.textTheme.bodySmall?.copyWith(
              color: theme.colorScheme.onSurfaceVariant.withValues(alpha: 0.8),
              fontFamily: 'monospace',
              fontSize: 11.5,
            ),
          ),
          const SizedBox(height: 10),
          _TerminalSettingsRows(
            rows: [
              for (final instance in storage.instances)
                _installedRow(l10n, storage, instance),
              if (storage.instances.isEmpty)
                ListTile(title: Text(l10n.terminalDistributionStorageEmpty)),
              _distributionSettingsRow(
                icon: Icons.downloading_outlined,
                title: l10n.terminalDistributionDownloadCache,
                subtitle: '${_formatMiB(storage.cacheBytes)} MiB',
                actions: [
                  _distributionTextAction(
                    l10n.terminalDistributionClearCache,
                    _storageControlsBusy || storage.cacheBytes == 0
                        ? null
                        : _clearCache,
                  ),
                ],
              ),
            ],
          ),
        ],
        if (_storageBusy || _storageLoading) ...[
          const SizedBox(height: 8),
          ClipRRect(
            borderRadius: BorderRadius.circular(4),
            child: const LinearProgressIndicator(minHeight: 2.5),
          ),
        ],
      ],
    );
  }

  /// Shows installed and orphaned instances with the same compact row treatment as terminal profiles.
  Widget _installedRow(
    AppLocalizations l10n,
    TerminalDistributionStorage storage,
    TerminalDistributionInstance instance,
  ) {
    final theme = Theme.of(context);
    final profiles = _instanceProfiles(instance);
    final name = profiles.isEmpty
        ? l10n.terminalDistributionOrphan
        : profiles
              .map((profile) => TerminalLabels.profileName(l10n, profile))
              .join(', ');
    return _distributionSettingsRow(
      key: ValueKey('terminal-instance-${instance.instanceId}'),
      title: name,
      subtitle: '${_formatMiB(instance.sizeBytes)} MiB',
      actions: [
        IconButton(
          style: SettingsControlStyles.entityIconButton(),
          tooltip: storage.canOpenDirectory
              ? l10n.terminalDistributionOpenDirectory
              : l10n.workspaceFileCopy,
          onPressed: _storageControlsBusy
              ? null
              : storage.canOpenDirectory
              ? () => _openInstance(instance)
              : () =>
                    Clipboard.setData(ClipboardData(text: instance.rootfsPath)),
          icon: Icon(
            storage.canOpenDirectory
                ? Icons.folder_open_outlined
                : Icons.copy_outlined,
          ),
        ),
        IconButton(
          style: SettingsControlStyles.entityIconButton(),
          tooltip: l10n.terminalDistributionUninstall,
          onPressed: _storageControlsBusy || _settings == null
              ? null
              : () => _uninstall(instance),
          icon: const Icon(Icons.delete_outline),
        ),
      ],
      details: [
        const SizedBox(height: 6),
        SelectableText(
          instance.rootfsPath,
          style: theme.textTheme.bodySmall?.copyWith(
            color: theme.colorScheme.onSurfaceVariant,
          ),
        ),
      ],
    );
  }

  /// Keeps download progress and actions on the existing distribution row.
  Widget _distributionRow(
    AppLocalizations l10n,
    TerminalDistribution distribution,
  ) {
    final id = distribution.id;
    final job = _installs[id];
    final starting = _startingInstalls.contains(id);
    final active = job != null && !_finished(job);
    final cancelling = active && _cancellingInstalls.contains(job.installId);
    final requestError = _installErrors[id];
    final canRetry =
        requestError != null ||
        job?.state == 'failed' ||
        job?.state == 'cancelled';
    final error =
        requestError?.toString() ??
        (job?.state == 'failed' ? job?.error : null);
    final fraction =
        !starting &&
            !cancelling &&
            job != null &&
            job.state == 'downloading' &&
            job.totalBytes > 0
        ? (job.downloadedBytes / job.totalBytes).clamp(0.0, 1.0)
        : null;
    final theme = Theme.of(context);
    final status = starting
        ? l10n.terminalInstallQueued
        : cancelling
        ? l10n.terminalInstallCancelling
        : requestError != null
        ? l10n.terminalInstallFailed
        : job == null
        ? null
        : _installState(l10n, job.state);
    final instanceName = _installNames[id] ?? job?.name;
    return _distributionSettingsRow(
      key: ValueKey('terminal-distribution-$id'),
      title: distribution.name,
      subtitle: _distributionDetails(distribution),
      actions: [
        if (starting || active)
          TextButton(
            style: SettingsControlStyles.sectionTextButton(),
            onPressed: active && !starting && !cancelling
                ? () => _cancelInstall(job)
                : null,
            child: Text(l10n.cancel),
          )
        else if (canRetry && instanceName != null)
          FilledButton.tonal(
            style: SettingsControlStyles.sectionFilledButton(),
            onPressed: _busy ? null : () => _startInstall(id, instanceName),
            child: Text(l10n.retry),
          )
        else
          _distributionTextAction(
            job?.state == 'completed'
                ? l10n.terminalDistributionInstallAnother
                : l10n.terminalDistributionDownload,
            _busy ? null : () => _download(distribution),
          ),
      ],
      details: [
        if (starting || active) ...[
          const SizedBox(height: 10),
          LinearProgressIndicator(
            value: fraction,
            semanticsLabel: status,
            borderRadius: BorderRadius.circular(4),
          ),
        ],
        if (status != null) ...[
          const SizedBox(height: 8),
          Wrap(
            spacing: 10,
            runSpacing: 2,
            crossAxisAlignment: WrapCrossAlignment.center,
            children: [
              Text(
                status,
                style: theme.textTheme.bodySmall?.copyWith(
                  color: error == null
                      ? theme.colorScheme.onSurfaceVariant
                      : theme.colorScheme.error,
                ),
              ),
              if (fraction != null)
                Text(
                  '${(fraction * 100).floor()}% · ${_formatMiB(job!.downloadedBytes)} / ${_formatMiB(job.totalBytes)} MiB',
                  style: theme.textTheme.bodySmall,
                ),
            ],
          ),
        ],
        if (error != null) ...[
          const SizedBox(height: 4),
          TextButton(
            style: SettingsControlStyles.sectionTextButton(),
            onPressed: () => showOperitDialog<void>(
              context: context,
              builder: (context) => AlertDialog(
                title: Text(l10n.terminalInstallFailed),
                scrollable: true,
                content: SelectableText(error),
                actions: [
                  TextButton(
                    onPressed: () => Navigator.pop(context),
                    child: Text(l10n.close),
                  ),
                ],
              ),
            ),
            child: Text(l10n.terminalInstallErrorDetails),
          ),
        ],
      ],
    );
  }

  /// Aligns long distribution actions at the row's trailing edge.
  Widget _distributionTextAction(String label, VoidCallback? onPressed) =>
      Expanded(
        flex: 2,
        child: Align(
          alignment: AlignmentDirectional.centerEnd,
          child: TextButton(
            style: SettingsControlStyles.sectionTextButton(),
            onPressed: onPressed,
            child: Text(label, textAlign: TextAlign.center),
          ),
        ),
      );

  /// Shares typography, icon alignment, and insets across distribution settings rows.
  Widget _distributionSettingsRow({
    Key? key,
    IconData icon = Icons.terminal_rounded,
    required String title,
    required String subtitle,
    required List<Widget> actions,
    List<Widget> details = const [],
  }) {
    final theme = Theme.of(context);
    return Padding(
      key: key,
      padding: const EdgeInsets.fromLTRB(14, 12, 12, 12),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Row(
            children: [
              Icon(icon, color: theme.colorScheme.onSurfaceVariant),
              const SizedBox(width: 12),
              Expanded(
                flex: 3,
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    Text(title, style: theme.textTheme.titleSmall),
                    Text(subtitle, style: theme.textTheme.bodySmall),
                  ],
                ),
              ),
              const SizedBox(width: 8),
              ...actions,
            ],
          ),
          ...details,
        ],
      ),
    );
  }
}

/// Compact satin header action to add a new terminal profile without a heavy bottom pill.
class _SatinAddProfileButton extends StatefulWidget {
  const _SatinAddProfileButton({
    required this.label,
    required this.enabled,
    required this.onPressed,
  });

  final String label;
  final bool enabled;
  final VoidCallback onPressed;

  @override
  State<_SatinAddProfileButton> createState() => _SatinAddProfileButtonState();
}

class _SatinAddProfileButtonState extends State<_SatinAddProfileButton> {
  bool _hovered = false;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    final isDark = theme.brightness == Brightness.dark;
    final satin = SettingsSatinPalette.of(theme);

    return MouseRegion(
      cursor: widget.enabled
          ? SystemMouseCursors.click
          : SystemMouseCursors.basic,
      onEnter: (_) {
        if (!_hovered) setState(() => _hovered = true);
      },
      onExit: (_) {
        if (_hovered) setState(() => _hovered = false);
      },
      child: Opacity(
        opacity: widget.enabled ? 1.0 : 0.45,
        child: AnimatedContainer(
          duration: const Duration(milliseconds: 160),
          curve: Curves.easeOutCubic,
          decoration: BoxDecoration(
            color: _hovered && widget.enabled
                ? scheme.primary.withValues(alpha: isDark ? 0.14 : 0.10)
                : satin.trackFill.withValues(alpha: isDark ? 0.78 : 0.90),
            borderRadius: BorderRadius.circular(9),
            border: Border.all(
              color: _hovered && widget.enabled
                  ? scheme.primary.withValues(alpha: isDark ? 0.46 : 0.36)
                  : satin.trackBorder.withValues(alpha: 0.72),
              width: 0.85,
            ),
          ),
          child: Material(
            color: Colors.transparent,
            child: InkWell(
              borderRadius: BorderRadius.circular(9),
              onTap: widget.enabled ? widget.onPressed : null,
              child: Padding(
                padding: const EdgeInsets.symmetric(
                  horizontal: 10,
                  vertical: 5,
                ),
                child: Row(
                  mainAxisSize: MainAxisSize.min,
                  children: [
                    Icon(Icons.add_rounded, size: 14.5, color: scheme.primary),
                    const SizedBox(width: 5),
                    Text(
                      widget.label,
                      style: TextStyle(
                        fontSize: 12,
                        fontWeight: OperitFontWeight.medium,
                        color: _hovered && widget.enabled
                            ? scheme.onSurface
                            : scheme.onSurface.withValues(alpha: 0.9),
                      ),
                    ),
                  ],
                ),
              ),
            ),
          ),
        ),
      ),
    );
  }
}

/// Compact satin header refresh action for installed filesystem storage.
class _SatinRefreshIconButton extends StatelessWidget {
  const _SatinRefreshIconButton({
    required this.tooltip,
    required this.label,
    required this.enabled,
    required this.onPressed,
  });

  final String tooltip;
  final String label;
  final bool enabled;
  final VoidCallback onPressed;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    final satin = SettingsSatinPalette.of(theme);
    return Tooltip(
      message: tooltip,
      child: Opacity(
        opacity: enabled ? 1.0 : 0.45,
        child: DecoratedBox(
          decoration: BoxDecoration(
            color: satin.trackFill.withValues(alpha: 0.72),
            borderRadius: BorderRadius.circular(9),
            border: Border.all(
              color: satin.trackBorder.withValues(alpha: 0.65),
              width: 0.8,
            ),
          ),
          child: Material(
            color: Colors.transparent,
            child: InkWell(
              borderRadius: BorderRadius.circular(9),
              onTap: enabled ? onPressed : null,
              child: Padding(
                padding: const EdgeInsets.symmetric(horizontal: 9, vertical: 5),
                child: Row(
                  mainAxisSize: MainAxisSize.min,
                  children: [
                    Icon(
                      Icons.refresh_rounded,
                      size: 14,
                      color: scheme.onSurfaceVariant,
                    ),
                    const SizedBox(width: 4),
                    Text(
                      label,
                      style: TextStyle(
                        fontSize: 12,
                        fontWeight: OperitFontWeight.medium,
                        color: scheme.onSurfaceVariant,
                      ),
                    ),
                  ],
                ),
              ),
            ),
          ),
        ),
      ),
    );
  }
}

/// Arranges saved terminal profiles as a balanced 2-column Bento grid on desktop and 1-column on mobile.
class _TerminalProfileGrid extends StatelessWidget {
  const _TerminalProfileGrid({
    required this.profiles,
    required this.defaultProfileId,
    required this.busy,
    required this.labelBuilder,
    required this.descriptionBuilder,
    required this.onSelect,
    required this.onEdit,
    required this.onDelete,
    required this.editTooltip,
    required this.deleteTooltip,
  });

  final List<TerminalProfile> profiles;
  final String defaultProfileId;
  final bool busy;
  final String Function(TerminalProfile profile) labelBuilder;
  final String Function(TerminalProfile profile) descriptionBuilder;
  final ValueChanged<TerminalProfile> onSelect;
  final ValueChanged<TerminalProfile> onEdit;
  final ValueChanged<TerminalProfile> onDelete;
  final String editTooltip;
  final String deleteTooltip;

  @override
  Widget build(BuildContext context) {
    return LayoutBuilder(
      builder: (context, constraints) {
        final twoColumns = constraints.maxWidth >= 560 && profiles.length >= 2;
        final itemWidth = twoColumns
            ? (constraints.maxWidth - 10) / 2
            : constraints.maxWidth;
        return Wrap(
          spacing: 10,
          runSpacing: 8,
          children: [
            for (final profile in profiles)
              SizedBox(
                width: itemWidth,
                child: _TerminalProfileTile(
                  key: ValueKey('terminal-profile-${profile.id}'),
                  profile: profile,
                  label: labelBuilder(profile),
                  description: descriptionBuilder(profile),
                  isDefault: defaultProfileId == profile.id,
                  busy: busy,
                  onTap: () => onSelect(profile),
                  onEdit: () => onEdit(profile),
                  onDelete: () => onDelete(profile),
                  editTooltip: editTooltip,
                  deleteTooltip: deleteTooltip,
                ),
              ),
          ],
        );
      },
    );
  }
}

/// Interactive satin tile representing one selectable terminal launch profile.
class _TerminalProfileTile extends StatefulWidget {
  const _TerminalProfileTile({
    super.key,
    required this.profile,
    required this.label,
    required this.description,
    required this.isDefault,
    required this.busy,
    required this.onTap,
    required this.onEdit,
    required this.onDelete,
    required this.editTooltip,
    required this.deleteTooltip,
  });

  final TerminalProfile profile;
  final String label;
  final String description;
  final bool isDefault;
  final bool busy;
  final VoidCallback onTap;
  final VoidCallback onEdit;
  final VoidCallback onDelete;
  final String editTooltip;
  final String deleteTooltip;

  @override
  State<_TerminalProfileTile> createState() => _TerminalProfileTileState();
}

class _TerminalProfileTileState extends State<_TerminalProfileTile> {
  bool _hovered = false;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    final isDark = theme.brightness == Brightness.dark;
    final satin = SettingsSatinPalette.of(theme);
    final active = widget.isDefault;

    final fillColor = active
        ? Color.alphaBlend(
            scheme.primary.withValues(alpha: isDark ? 0.14 : 0.08),
            satin.trackFill,
          )
        : _hovered && !widget.busy
        ? Color.alphaBlend(
            scheme.primary.withValues(alpha: isDark ? 0.05 : 0.04),
            satin.trackFill.withValues(alpha: isDark ? 0.62 : 0.78),
          )
        : satin.trackFill.withValues(alpha: isDark ? 0.50 : 0.68);

    final borderColor = active
        ? scheme.primary.withValues(alpha: isDark ? 0.44 : 0.34)
        : _hovered && !widget.busy
        ? satin.trackBorder.withValues(alpha: 0.90)
        : satin.trackBorder.withValues(alpha: 0.46);

    return Semantics(
      inMutuallyExclusiveGroup: true,
      checked: active,
      selected: active,
      child: MouseRegion(
        cursor: widget.busy
            ? SystemMouseCursors.basic
            : SystemMouseCursors.click,
        onEnter: (_) {
          if (!_hovered) setState(() => _hovered = true);
        },
        onExit: (_) {
          if (_hovered) setState(() => _hovered = false);
        },
        child: AnimatedContainer(
          duration: const Duration(milliseconds: 190),
          curve: Curves.easeOutCubic,
          decoration: BoxDecoration(
            color: fillColor,
            borderRadius: BorderRadius.circular(11),
            border: Border.all(color: borderColor, width: active ? 1.0 : 0.8),
            boxShadow: active
                ? [
                    BoxShadow(
                      color: scheme.primary.withValues(
                        alpha: isDark ? 0.12 : 0.06,
                      ),
                      blurRadius: 10,
                      offset: const Offset(0, 2),
                    ),
                  ]
                : const [],
          ),
          child: Material(
            color: Colors.transparent,
            child: InkWell(
              borderRadius: BorderRadius.circular(11),
              onTap: widget.busy ? null : widget.onTap,
              child: Padding(
                padding: const EdgeInsets.fromLTRB(12, 10, 8, 10),
                child: Row(
                  children: [
                    _TerminalGlyphBadge(
                      terminal: widget.profile.terminal,
                      terminalType: widget.profile.terminalType,
                      isWsl: widget.profile.options.containsKey(
                        _wslDistributionField,
                      ),
                      active: active,
                    ),
                    const SizedBox(width: 11),
                    Expanded(
                      child: Column(
                        crossAxisAlignment: CrossAxisAlignment.start,
                        mainAxisSize: MainAxisSize.min,
                        children: [
                          Row(
                            children: [
                              Flexible(
                                child: Text(
                                  widget.label,
                                  maxLines: 1,
                                  overflow: TextOverflow.ellipsis,
                                  style: TextStyle(
                                    fontSize: 13.5,
                                    fontWeight: active
                                        ? OperitFontWeight.medium
                                        : OperitFontWeight.medium,
                                    color: scheme.onSurface,
                                  ),
                                ),
                              ),
                              const SizedBox(width: 7),
                              _ActiveProfileIndicator(active: active),
                            ],
                          ),
                          const SizedBox(height: 2),
                          Text(
                            widget.description,
                            maxLines: 1,
                            overflow: TextOverflow.ellipsis,
                            style: TextStyle(
                              fontSize: 11.5,
                              color: active
                                  ? scheme.primary.withValues(
                                      alpha: isDark ? 0.88 : 0.85,
                                    )
                                  : scheme.onSurfaceVariant.withValues(
                                      alpha: 0.78,
                                    ),
                            ),
                          ),
                        ],
                      ),
                    ),
                    const SizedBox(width: 4),
                    Row(
                      mainAxisSize: MainAxisSize.min,
                      children: [
                        IconButton(
                          style: IconButton.styleFrom(
                            minimumSize: const Size(30, 30),
                            fixedSize: const Size(30, 30),
                            padding: EdgeInsets.zero,
                            iconSize: 16,
                            foregroundColor: scheme.onSurfaceVariant.withValues(
                              alpha: _hovered || active ? 0.90 : 0.68,
                            ),
                          ),
                          tooltip: widget.editTooltip,
                          onPressed: widget.busy ? null : widget.onEdit,
                          icon: const Icon(Icons.edit_outlined),
                        ),
                        IconButton(
                          style: IconButton.styleFrom(
                            minimumSize: const Size(30, 30),
                            fixedSize: const Size(30, 30),
                            padding: EdgeInsets.zero,
                            iconSize: 16,
                            foregroundColor: scheme.onSurfaceVariant.withValues(
                              alpha: _hovered ? 0.86 : 0.60,
                            ),
                            disabledForegroundColor: scheme.onSurfaceVariant
                                .withValues(alpha: 0.22),
                          ),
                          tooltip: widget.deleteTooltip,
                          onPressed: widget.busy || active
                              ? null
                              : widget.onDelete,
                          icon: const Icon(Icons.delete_outline),
                        ),
                      ],
                    ),
                  ],
                ),
              ),
            ),
          ),
        ),
      ),
    );
  }
}

/// Soft active status dot that animates when a profile becomes default.
class _ActiveProfileIndicator extends StatelessWidget {
  const _ActiveProfileIndicator({required this.active});

  final bool active;

  @override
  Widget build(BuildContext context) {
    final scheme = Theme.of(context).colorScheme;
    return AnimatedScale(
      scale: active ? 1.0 : 0.0,
      duration: const Duration(milliseconds: 200),
      curve: Curves.easeOutBack,
      child: AnimatedOpacity(
        opacity: active ? 1.0 : 0.0,
        duration: const Duration(milliseconds: 160),
        child: Container(
          width: 7,
          height: 7,
          decoration: BoxDecoration(
            shape: BoxShape.circle,
            color: scheme.primary,
            boxShadow: [
              BoxShadow(
                color: scheme.primary.withValues(alpha: 0.55),
                blurRadius: 6,
              ),
            ],
          ),
        ),
      ),
    );
  }
}

/// Custom-drawn 34x34 shell/interpreter vector emblem for terminal profiles.
class _TerminalGlyphBadge extends StatelessWidget {
  const _TerminalGlyphBadge({
    required this.terminal,
    required this.terminalType,
    required this.isWsl,
    required this.active,
  });

  final String terminal;
  final String terminalType;
  final bool isWsl;
  final bool active;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    final isDark = theme.brightness == Brightness.dark;
    final fg = active
        ? scheme.primary
        : scheme.onSurfaceVariant.withValues(alpha: 0.82);

    return AnimatedScale(
      scale: active ? 1.0 : 0.96,
      duration: const Duration(milliseconds: 180),
      curve: Curves.easeOutCubic,
      child: AnimatedContainer(
        duration: const Duration(milliseconds: 180),
        curve: Curves.easeOutCubic,
        width: 34,
        height: 34,
        decoration: BoxDecoration(
          borderRadius: BorderRadius.circular(9.5),
          color: active
              ? scheme.primary.withValues(alpha: isDark ? 0.18 : 0.12)
              : scheme.onSurface.withValues(alpha: isDark ? 0.055 : 0.05),
        ),
        child: CustomPaint(
          painter: _TerminalBadgePainter(
            terminal: terminal,
            terminalType: terminalType,
            isWsl: isWsl,
            color: fg,
            active: active,
          ),
        ),
      ),
    );
  }
}

class _TerminalBadgePainter extends CustomPainter {
  const _TerminalBadgePainter({
    required this.terminal,
    required this.terminalType,
    required this.isWsl,
    required this.color,
    required this.active,
  });

  final String terminal;
  final String terminalType;
  final bool isWsl;
  final Color color;
  final bool active;

  @override
  void paint(Canvas canvas, Size size) {
    final framePaint = Paint()
      ..color = color.withValues(alpha: active ? 0.45 : 0.30)
      ..style = PaintingStyle.stroke
      ..strokeWidth = 1.25;

    final rect = RRect.fromRectAndRadius(
      Rect.fromCenter(
        center: Offset(size.width / 2, size.height / 2),
        width: 19,
        height: 15.5,
      ),
      const Radius.circular(3.8),
    );
    canvas.drawRRect(rect, framePaint);

    final glyphPaint = Paint()
      ..color = color
      ..style = PaintingStyle.stroke
      ..strokeWidth = 1.55
      ..strokeCap = StrokeCap.round
      ..strokeJoin = StrokeJoin.round;

    if (terminalType == 'powershell') {
      // Crisp PowerShell angled chevron + cursor bar
      final chevron = Path()
        ..moveTo(size.width * 0.34, size.height * 0.40)
        ..lineTo(size.width * 0.47, size.height * 0.51)
        ..lineTo(size.width * 0.34, size.height * 0.62);
      canvas.drawPath(chevron, glyphPaint);

      canvas.drawLine(
        Offset(size.width * 0.51, size.height * 0.61),
        Offset(size.width * 0.66, size.height * 0.61),
        glyphPaint,
      );
      return;
    }

    if (isWsl || terminal == 'proot' || terminal == 'chroot') {
      // Nested Linux container prompt inside frame (~_)
      final tilde = Path()
        ..moveTo(size.width * 0.32, size.height * 0.51)
        ..quadraticBezierTo(
          size.width * 0.38,
          size.height * 0.42,
          size.width * 0.43,
          size.height * 0.50,
        )
        ..quadraticBezierTo(
          size.width * 0.48,
          size.height * 0.58,
          size.width * 0.54,
          size.height * 0.49,
        );
      canvas.drawPath(tilde, glyphPaint);
      canvas.drawLine(
        Offset(size.width * 0.57, size.height * 0.60),
        Offset(size.width * 0.68, size.height * 0.60),
        glyphPaint,
      );
      return;
    }

    // Standard POSIX/Bash chevron + cursor bar (>_ )
    final prompt = Path()
      ..moveTo(size.width * 0.34, size.height * 0.41)
      ..lineTo(size.width * 0.45, size.height * 0.50)
      ..lineTo(size.width * 0.34, size.height * 0.59);
    canvas.drawPath(prompt, glyphPaint);
    canvas.drawLine(
      Offset(size.width * 0.50, size.height * 0.59),
      Offset(size.width * 0.64, size.height * 0.59),
      glyphPaint,
    );
  }

  @override
  bool shouldRepaint(_TerminalBadgePainter oldDelegate) =>
      oldDelegate.terminal != terminal ||
      oldDelegate.terminalType != terminalType ||
      oldDelegate.isWsl != isWsl ||
      oldDelegate.color != color ||
      oldDelegate.active != active;
}

/// Groups related terminal storage/distribution rows inside a satin container.
class _TerminalSettingsRows extends StatelessWidget {
  /// Creates a compact group of settings rows.
  const _TerminalSettingsRows({required this.rows});

  final List<Widget> rows;

  /// Applies the satin inset track surface and hairline separators to the supplied rows.
  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final colors = theme.colorScheme;
    final satin = SettingsSatinPalette.of(theme);
    return DecoratedBox(
      decoration: BoxDecoration(
        color: satin.trackFill.withValues(alpha: 0.72),
        borderRadius: BorderRadius.circular(11),
        border: Border.all(
          color: satin.trackBorder.withValues(alpha: 0.52),
          width: 0.8,
        ),
      ),
      child: ClipRRect(
        borderRadius: BorderRadius.circular(11),
        child: Material(
          color: Colors.transparent,
          child: Column(
            children: [
              for (final (index, row) in rows.indexed) ...[
                if (index != 0)
                  Divider(
                    height: 0.8,
                    thickness: 0.8,
                    color: colors.outlineVariant.withValues(alpha: 0.14),
                  ),
                row,
              ],
            ],
          ),
        ),
      ),
    );
  }
}

/// Edits a host-declared implementation without platform checks in Flutter.
class _TerminalProfileDialog extends StatefulWidget {
  /// Creates a dialog for a new profile or an existing saved profile.
  const _TerminalProfileDialog({this.profile, required this.support});
  final TerminalProfile? profile;
  final List<TerminalProfileSupport> support;

  /// Creates the form state.
  @override
  State<_TerminalProfileDialog> createState() => _TerminalProfileDialogState();
}

class _TerminalProfileDialogState extends State<_TerminalProfileDialog> {
  final _form = GlobalKey<FormState>();
  late final TextEditingController _name;
  String? _initialDisplayName;
  final Map<String, TextEditingController> _options = {};
  final List<_MountDraft> _mounts = [];
  late TerminalProfileSupport _implementation;
  late bool _usesWsl;
  String? _distribution;
  late String _directoryMode;
  late bool _mtEnabled;

  /// Initializes the saved implementation and its registered fields.
  @override
  void initState() {
    super.initState();
    _name = TextEditingController(text: widget.profile?.name ?? '');
    _implementation = widget.profile == null
        ? widget.support.first
        : widget.support.firstWhere(
            (entry) =>
                entry.terminal == widget.profile!.terminal &&
                entry.terminalType == widget.profile!.terminalType,
          );
    _distribution = widget.profile?.options[_wslDistributionField];
    _directoryMode = widget.profile?.options['directoryMode'] ?? 'home';
    _mtEnabled = widget.profile?.options['mtExtension'] == 'on';
    _usesWsl = _distribution != null;
    final mounts = widget.profile?.options['mounts'];
    if (mounts != null) {
      for (final entry in jsonDecode(mounts) as List) {
        _mounts.add(
          _MountDraft(entry['source'] as String, entry['target'] as String),
        );
      }
    }
    for (final field
        in widget.support.expand((entry) => entry.fields).toSet()) {
      if (field == _wslDistributionField ||
          field == 'mtExtension' ||
          field == 'mounts' ||
          field == 'directoryMode') {
        continue;
      }
      _options[field] = TextEditingController(
        text: widget.profile?.options[field] ?? '',
      );
    }
  }

  /// Exposes custom launcher overrides only when the existing WSL profile has one.
  Iterable<String> get _launchFields => _implementation.fields.where(
    (field) =>
        field != _wslDistributionField &&
        field != 'mtExtension' &&
        field != 'mounts' &&
        field != 'directoryMode' &&
        (!_usesWsl || widget.profile?.options.containsKey(field) == true),
  );

  /// Exposes mounts only when the selected launcher advertises native mount support.
  bool get _supportsMounts => _implementation.fields.contains('mounts');

  bool get _nativeBash => _implementation.fields.contains('mtExtension');
  bool get _mtAvailable =>
      _implementation.fieldChoices?['mtExtension']?.contains('on') == true;

  /// Reads the starting-directory policies supported by the selected launcher.
  List<String> get _directoryModes =>
      _implementation.fieldChoices?['directoryMode'] ?? const [];

  /// Shows the translated default while retaining its stored name on an unchanged save.
  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    if (_initialDisplayName != null) return;
    final profile = widget.profile;
    _initialDisplayName = profile == null
        ? ''
        : TerminalLabels.profileName(context.l10n, profile);
    _name.text = _initialDisplayName!;
  }

  /// Releases all text controllers when the dialog closes.
  @override
  void dispose() {
    _name.dispose();
    for (final controller in _options.values) {
      controller.dispose();
    }
    super.dispose();
  }

  /// Validates structured arguments before returning the edited profile.
  void _submit() {
    if (!_form.currentState!.validate()) return;
    Navigator.pop(
      context,
      TerminalProfile(
        id:
            widget.profile?.id ??
            'user_${DateTime.now().microsecondsSinceEpoch}',
        name: widget.profile != null && _name.text == _initialDisplayName
            ? widget.profile!.name
            : _name.text.trim(),
        nameKey:
            _name.text == _initialDisplayName &&
                _implementation.terminal == widget.profile?.terminal &&
                _implementation.terminalType == widget.profile?.terminalType &&
                _distribution == widget.profile?.options[_wslDistributionField]
            ? widget.profile?.nameKey
            : null,
        terminal: _implementation.terminal,
        terminalType: _implementation.terminalType,
        options: {
          for (final field in _launchFields)
            if (_options[field]!.text.trim().isNotEmpty)
              field: _options[field]!.text.trim(),
          if (_usesWsl) _wslDistributionField: _distribution!,
          if (_nativeBash) 'mtExtension': _mtEnabled ? 'on' : 'off',
          if (_directoryModes.isNotEmpty) 'directoryMode': _directoryMode,
          if (_supportsMounts && _mounts.isNotEmpty)
            'mounts': jsonEncode([
              for (final mount in _mounts)
                {'source': mount.source.trim(), 'target': mount.target.trim()},
            ]),
        },
      ),
    );
  }

  /// Labels the protocol field registered by the host.
  String _label(AppLocalizations l10n, String field) => switch (field) {
    'rootfs' => l10n.terminalProfileRootfs,
    'executable' => l10n.terminalProfileExecutable,
    'arguments' => l10n.terminalProfileArguments,
    _ => field,
  };

  /// Validates the JSON argument array without interpreting shell text.
  String? _validateOption(String field, String? text) {
    if (field == 'rootfs' &&
        _implementation.terminal == 'chroot' &&
        (text == null || text.trim().isEmpty)) {
      return context.l10n.terminalProfileRootfsRequired;
    }
    if (field != 'arguments' || text == null || text.trim().isEmpty) {
      return null;
    }
    try {
      final value = jsonDecode(text);
      if (value is List &&
          value.every(
            (entry) => entry is String && !entry.contains('\u0000'),
          )) {
        return null;
      }
    } on FormatException {
      /* Report malformed structured arguments below. */
    }
    return context.l10n.terminalProfileArgumentsError;
  }

  /// Builds a responsive form from the host's supported configuration fields.
  @override
  Widget build(BuildContext context) {
    final l10n = context.l10n;
    final distributions =
        _implementation.fieldChoices?[_wslDistributionField] ??
        const <String>[];
    final distributionOptions = {
      ...distributions,
      if (_distribution != null) _distribution!,
    };
    return AlertDialog(
      title: Text(
        widget.profile == null
            ? l10n.terminalProfileAdd
            : l10n.terminalProfileEdit,
      ),
      scrollable: true,
      content: SizedBox(
        width: 480,
        child: Form(
          key: _form,
          child: Column(
            mainAxisSize: MainAxisSize.min,
            children: [
              TextFormField(
                controller: _name,
                decoration: InputDecoration(
                  labelText: l10n.terminalProfileName,
                ),
                validator: (value) => value == null || value.trim().isEmpty
                    ? l10n.terminalProfileNameRequired
                    : null,
              ),
              const SizedBox(height: 16),
              DropdownButtonFormField<(TerminalProfileSupport, bool)>(
                initialValue: (_implementation, _usesWsl),
                isExpanded: true,
                decoration: InputDecoration(
                  labelText: l10n.terminalProfileImplementation,
                ),
                items: [
                  for (final entry in widget.support)
                    DropdownMenuItem(
                      value: (entry, false),
                      child: Text(
                        TerminalLabels.implementation(
                          l10n,
                          entry.terminal,
                          entry.terminalType,
                        ),
                      ),
                    ),
                  for (final entry in widget.support)
                    if (entry.fields.contains(_wslDistributionField))
                      DropdownMenuItem(
                        value: (entry, true),
                        child: const Text('WSL'),
                      ),
                ],
                onChanged: (value) {
                  if (value == null) return;
                  setState(() {
                    _implementation = value.$1;
                    _usesWsl = value.$2;
                    if (_nativeBash && _name.text.trim().isEmpty) {
                      _name.text = l10n.terminalAndroidBash;
                    }
                  });
                },
              ),
              if (_usesWsl)
                Padding(
                  padding: const EdgeInsets.only(top: 16),
                  child: DropdownButtonFormField<String>(
                    initialValue: _distribution,
                    isExpanded: true,
                    decoration: InputDecoration(
                      labelText: l10n.terminalProfileWslDistribution,
                      helperText: distributionOptions.isEmpty
                          ? l10n.terminalProfileWslHelp
                          : null,
                      helperMaxLines: 3,
                    ),
                    items: [
                      for (final distribution in distributionOptions)
                        DropdownMenuItem(
                          value: distribution,
                          child: Text(distribution),
                        ),
                    ],
                    onChanged: distributionOptions.isEmpty
                        ? null
                        : (value) {
                            if (value == null) return;
                            if (_name.text.trim().isEmpty ||
                                _name.text == _distribution) {
                              _name.text = value;
                            }
                            _distribution = value;
                          },
                    validator: (value) => value == null
                        ? l10n.terminalProfileWslDistributionRequired
                        : null,
                  ),
                ),
              if (_directoryModes.isNotEmpty)
                Padding(
                  padding: const EdgeInsets.only(top: 16),
                  child: DropdownButtonFormField<String>(
                    key: ValueKey(_implementation.terminal),
                    initialValue: _directoryMode,
                    isExpanded: true,
                    decoration: InputDecoration(
                      labelText: l10n.terminalProfileDirectoryMode,
                    ),
                    items: [
                      for (final mode in _directoryModes)
                        DropdownMenuItem(
                          value: mode,
                          child: Text(switch (mode) {
                            'home' => l10n.terminalProfileDirectoryHome,
                            'workspace' =>
                              l10n.terminalProfileDirectoryWorkspace,
                            _ => mode,
                          }),
                        ),
                    ],
                    onChanged: (value) {
                      if (value != null) setState(() => _directoryMode = value);
                    },
                  ),
                ),
              if (_nativeBash) ...[
                const SizedBox(height: 12),
                Text(l10n.terminalAndroidBashHelp),
                SwitchListTile(
                  contentPadding: EdgeInsets.zero,
                  title: Text(l10n.terminalMtExtension),
                  subtitle: Text(
                    _mtAvailable
                        ? l10n.terminalMtDetected
                        : l10n.terminalMtMissing,
                  ),
                  value: _mtEnabled,
                  onChanged: _mtAvailable || _mtEnabled
                      ? (value) => setState(() => _mtEnabled = value)
                      : null,
                ),
              ],
              if (_implementation.terminal == 'termux')
                Padding(
                  padding: const EdgeInsets.only(top: 12),
                  child: Text(l10n.terminalProfileTermuxSetup),
                ),
              if (!_usesWsl &&
                  !_nativeBash &&
                  _launchFields.isEmpty &&
                  !_supportsMounts &&
                  _directoryModes.isEmpty)
                Padding(
                  padding: const EdgeInsets.only(top: 16),
                  child: Text(l10n.terminalProfileNoOptions),
                ),
              for (final field in _launchFields)
                Padding(
                  key: ValueKey(field),
                  padding: const EdgeInsets.only(top: 16),
                  child: TextFormField(
                    controller: _options[field],
                    minLines: 1,
                    maxLines: field == 'arguments' ? 4 : 2,
                    decoration: InputDecoration(
                      labelText: _label(l10n, field),
                      helperText: switch (field) {
                        'rootfs' when _implementation.terminal == 'chroot' =>
                          l10n.terminalProfileChrootRootfsHelp,
                        'rootfs' => l10n.terminalProfileRootfsHelp,
                        'arguments' => l10n.terminalProfileArgumentsHelp,
                        _ => null,
                      },
                      helperMaxLines: 5,
                    ),
                    validator: (value) => _validateOption(field, value),
                  ),
                ),
              if (_supportsMounts) _mountEditor(l10n),
            ],
          ),
        ),
      ),
      actions: [
        TextButton(
          onPressed: () => Navigator.pop(context),
          child: Text(l10n.cancel),
        ),
        FilledButton(onPressed: _submit, child: Text(l10n.save)),
      ],
    );
  }

  /// Renders editable source and target pairs without exposing serialized options.
  Widget _mountEditor(AppLocalizations l10n) {
    return Padding(
      padding: const EdgeInsets.only(top: 16),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Text(
            l10n.terminalProfileMounts,
            style: Theme.of(context).textTheme.titleSmall,
          ),
          for (final mount in _mounts)
            Padding(
              key: ObjectKey(mount),
              padding: const EdgeInsets.only(top: 8),
              child: Row(
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                  Expanded(
                    child: Column(
                      children: [
                        TextFormField(
                          initialValue: mount.source,
                          decoration: InputDecoration(
                            labelText: l10n.terminalProfileMountSource,
                          ),
                          onChanged: (value) => mount.source = value,
                          validator: _validateMountPath,
                        ),
                        const SizedBox(height: 8),
                        TextFormField(
                          initialValue: mount.target,
                          decoration: InputDecoration(
                            labelText: l10n.terminalProfileMountTarget,
                          ),
                          onChanged: (value) => mount.target = value,
                          validator: _validateMountPath,
                        ),
                      ],
                    ),
                  ),
                  IconButton(
                    tooltip: l10n.delete,
                    onPressed: () => setState(() => _mounts.remove(mount)),
                    icon: const Icon(Icons.remove_circle_outline),
                  ),
                ],
              ),
            ),
          TextButton.icon(
            onPressed: () => setState(() => _mounts.add(_MountDraft('', ''))),
            icon: const Icon(Icons.add, size: 18),
            label: Text(l10n.terminalProfileAddMount),
          ),
        ],
      ),
    );
  }

  /// Leaves platform-specific path checks to the terminal host.
  String? _validateMountPath(String? value) =>
      value == null || value.trim().isEmpty
      ? context.l10n.terminalProfileMountPathRequired
      : null;
}

/// Stores one in-progress directory mapping while the configuration dialog is open.
class _MountDraft {
  /// Initializes a saved mount or an empty row.
  _MountDraft(this.source, this.target);

  String source;
  String target;
}
