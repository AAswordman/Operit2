// ignore_for_file: file_names
import 'dart:async';

import 'package:flutter/material.dart';
import 'package:url_launcher/url_launcher.dart';
import 'package:operit_ui/operit_ui.dart' show OperitFontWeight;

import '../../../core/update/AppUpdateController.dart';
import '../../../l10n/generated/app_localizations.dart';
import '../../../core/update/AppUpdateModels.dart';
import '../../common/components/OperitDialog.dart';

bool _dialogOpen = false;

/// One dialog per application, even if the sidebar switches layout mid-download.
Future<void> showAppUpdateDialog(
  BuildContext context, {
  AppUpdateController? controller,
  bool automatic = false,
}) async {
  final selectedController = controller ?? AppUpdateController.instance;
  if (_dialogOpen || (automatic && !selectedController.hasUnpromptedUpdate)) {
    return;
  }
  selectedController.markUpdatePrompted();
  _dialogOpen = true;
  try {
    await showDialog<void>(
      context: context,
      barrierDismissible: false,
      builder: (_) => AppUpdateDialog(
        controller: selectedController,
        requireConfirmation:
            automatic ||
            (selectedController.phase == AppUpdatePhase.available &&
                selectedController.packageReceipt == null),
      ),
    );
  } finally {
    _dialogOpen = false;
  }
}

class AppUpdateDialog extends StatefulWidget {
  const AppUpdateDialog({
    super.key,
    required this.controller,
    this.requireConfirmation = false,
  });
  final AppUpdateController controller;
  final bool requireConfirmation;

  @override
  State<AppUpdateDialog> createState() => _AppUpdateDialogState();
}

class _AppUpdateDialogState extends State<AppUpdateDialog> {
  late bool _awaitingConfirmation;
  bool _browserDownloadOpened = false;

  /// Start after a visible dialog frame, so a tap always gets immediate feedback.
  @override
  void initState() {
    super.initState();
    _awaitingConfirmation = widget.requireConfirmation;
    if (_awaitingConfirmation) return;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted && widget.controller.phase == AppUpdatePhase.available) {
        unawaited(widget.controller.start());
      }
    });
  }

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: widget.controller,
    builder: (context, _) {
      final l10n = AppLocalizations.of(context)!;
      final controller = widget.controller;
      final release = controller.release;
      if (release == null) return const SizedBox.shrink();
      if (_browserDownloadOpened) return _buildBrowserDownload(context);
      if (_awaitingConfirmation) return _buildUpdatePrompt(context, release);
      final colors = Theme.of(context).colorScheme;
      final phase = controller.phase;
      if (phase == AppUpdatePhase.unavailable) {
        return PopScope(
          canPop: false,
          child: OperitDialogScaffold(
            title: l10n.appUpdateUnavailableTitle,
            icon: const Icon(Icons.info_outline),
            maxWidth: 480,
            actions: [
              FilledButton(
                onPressed: () {
                  controller.acknowledgeUnavailable();
                  Navigator.of(context).pop();
                },
                child: Text(l10n.ok),
              ),
            ],
            child: Text(
              l10n.appUpdateUnavailableHelp(
                release.version,
                controller.plan?.baseVersion ?? release.currentVersion,
              ),
            ),
          ),
        );
      }
      final needsBase = phase == AppUpdatePhase.awaitingBase;
      final validatingBase = phase == AppUpdatePhase.validatingBase;
      final planning = phase == AppUpdatePhase.planning;
      final selectingSource = phase == AppUpdatePhase.selectingSource;
      final downloading = phase == AppUpdatePhase.downloading;
      final reconstructing = phase == AppUpdatePhase.reconstructing;
      final ready = phase == AppUpdatePhase.ready;
      final preparing = phase == AppUpdatePhase.preparing;
      final installing = phase == AppUpdatePhase.installing;
      final failed = phase == AppUpdatePhase.failed;
      final awaiting = phase == AppUpdatePhase.awaitingInstall;
      final permission = phase == AppUpdatePhase.awaitingPermission;
      final status = switch (phase) {
        AppUpdatePhase.planning => l10n.appUpdatePlanning,
        AppUpdatePhase.selectingSource => l10n.appUpdateSelectingSource,
        AppUpdatePhase.awaitingBase => l10n.appUpdateAwaitingBase,
        AppUpdatePhase.validatingBase => l10n.appUpdateValidatingBase,
        AppUpdatePhase.downloading =>
          controller.plan?.mode == AppUpdateMode.incremental
              ? l10n.appUpdateDownloadingPatch
              : l10n.appUpdateDownloadingFull,
        AppUpdatePhase.reconstructing =>
          switch (controller.preparation?.phase) {
            AppUpdatePreparationPhase.verifyingBase =>
              l10n.appUpdateVerifyingBase,
            AppUpdatePreparationPhase.verifyingPatch =>
              l10n.appUpdateVerifyingPatch,
            AppUpdatePreparationPhase.expandingBase =>
              l10n.appUpdateExpandingBase,
            AppUpdatePreparationPhase.verifyingExpandedBase =>
              l10n.appUpdateVerifyingExpandedBase,
            AppUpdatePreparationPhase.applyingPatch =>
              l10n.appUpdateApplyingPatch,
            AppUpdatePreparationPhase.restoringPackage =>
              l10n.appUpdateRestoringPackage,
            AppUpdatePreparationPhase.verifyingPackage =>
              l10n.appUpdateVerifyingPackage,
            AppUpdatePreparationPhase.savingPackage =>
              l10n.appUpdateSavingPackage,
            null => l10n.appUpdatePreparingFiles,
          },
        AppUpdatePhase.ready => l10n.appUpdateReady,
        AppUpdatePhase.preparing => l10n.appUpdatePreparingInstall,
        AppUpdatePhase.installing => l10n.appUpdateInstalling,
        AppUpdatePhase.awaitingInstall =>
          controller.restartRequired
              ? l10n.appUpdateRestartRequired
              : l10n.appUpdateInstallSubmitted,
        AppUpdatePhase.awaitingPermission => l10n.appUpdatePermissionRequired,
        AppUpdatePhase.failed =>
          controller.packageReceipt == null
              ? l10n.appUpdateUpdateIncomplete
              : l10n.appUpdateInstallIncomplete,
        _ => l10n.appUpdatePreparingDownload,
      };
      return PopScope(
        canPop: !preparing && !installing && !validatingBase,
        child: OperitDialogScaffold(
          title: l10n.appUpdateTitle,
          icon: Icon(
            failed
                ? Icons.error_outline_rounded
                : Icons.system_update_alt_rounded,
          ),
          maxWidth: 480,
          actions: [
            if (needsBase) ...[
              TextButton(
                onPressed: () => unawaited(controller.withoutBase()),
                child: Text(l10n.appUpdateNoOriginalInstaller),
              ),
              FilledButton(
                onPressed: () => unawaited(controller.selectBase()),
                child: Text(l10n.appUpdateChooseInstaller),
              ),
            ],
            if (!needsBase && !validatingBase && !preparing && !installing)
              TextButton(
                onPressed: () => Navigator.of(context).pop(),
                child: Text(
                  selectingSource || downloading || reconstructing
                      ? l10n.appUpdateBackground
                      : l10n.close,
                ),
              ),
            if (selectingSource || downloading || reconstructing)
              TextButton(
                onPressed: controller.cancelDownload,
                child: Text(l10n.appUpdateCancel),
              ),
            if (failed)
              TextButton(
                onPressed: () => unawaited(_openReleasePage()),
                child: Text(l10n.appUpdateOpenRelease),
              ),
            if (permission)
              FilledButton(
                onPressed: () => unawaited(controller.confirmInstall()),
                child: Text(l10n.appUpdateContinueInstall),
              ),
            if (failed || phase == AppUpdatePhase.available)
              FilledButton(
                onPressed: () => unawaited(
                  controller.packageReceipt == null
                      ? controller.start()
                      : controller.confirmInstall(),
                ),
                child: Text(
                  controller.packageReceipt == null
                      ? l10n.appUpdateRetry
                      : l10n.appUpdateReinstall,
                ),
              ),
            if (awaiting)
              FilledButton.icon(
                onPressed: () => unawaited(
                  controller.restartRequired
                      ? controller.restartToInstall()
                      : controller.confirmInstall(),
                ),
                icon: Icon(
                  controller.restartRequired
                      ? Icons.restart_alt
                      : Icons.open_in_new,
                ),
                label: Text(
                  controller.restartRequired
                      ? l10n.appUpdateRestartInstall
                      : l10n.appUpdateReopenInstaller,
                ),
              ),
            if (ready)
              FilledButton.icon(
                onPressed: () => unawaited(controller.confirmInstall()),
                icon: const Icon(Icons.system_update_alt),
                label: Text(l10n.appUpdateRestartUpdate),
              ),
          ],
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            mainAxisSize: MainAxisSize.min,
            children: [
              Text(
                l10n.appUpdateAvailableVersion(release.version),
                style: Theme.of(context).textTheme.titleMedium?.copyWith(
                  fontWeight: OperitFontWeight.bold,
                ),
              ),
              const SizedBox(height: 6),
              Text(
                l10n.appUpdateInstalledVersion(release.currentVersion),
                style: TextStyle(color: colors.onSurfaceVariant),
              ),
              const SizedBox(height: 24),
              if (needsBase || validatingBase) ...[
                Text(
                  l10n.appUpdateOriginalVersionPrompt(
                    controller.plan!.baseVersion.toString(),
                  ),
                  style: Theme.of(context).textTheme.titleMedium,
                ),
                const SizedBox(height: 10),
                Text(
                  l10n.appUpdateSelectOriginalInstaller,
                  style: TextStyle(color: colors.onSurfaceVariant),
                ),
                if (controller.plan!.incrementalBytes != null) ...[
                  const SizedBox(height: 8),
                  Text(
                    l10n.appUpdatePatchSize(
                      formatUpdateBytes(controller.plan!.incrementalBytes!),
                    ),
                  ),
                ],
                const SizedBox(height: 18),
              ],
              if (!needsBase)
                Row(
                  children: [
                    Icon(
                      failed
                          ? Icons.error_outline
                          : awaiting || ready
                          ? Icons.check_circle_outline
                          : Icons.downloading_rounded,
                      size: 20,
                      color: failed ? colors.error : colors.primary,
                    ),
                    const SizedBox(width: 8),
                    Expanded(
                      child: Text(
                        status,
                        style: const TextStyle(
                          fontWeight: OperitFontWeight.bold,
                        ),
                      ),
                    ),
                  ],
                ),
              if (planning ||
                  selectingSource ||
                  validatingBase ||
                  downloading ||
                  reconstructing ||
                  preparing ||
                  installing) ...[
                const SizedBox(height: 14),
                LinearProgressIndicator(
                  value: downloading
                      ? controller.progress
                      : reconstructing
                      ? controller.preparation?.fraction
                      : null,
                  minHeight: 6,
                  borderRadius: BorderRadius.circular(8),
                ),
              ],
              if (reconstructing) ...[
                const SizedBox(height: 10),
                Wrap(
                  spacing: 16,
                  runSpacing: 6,
                  children: [
                    if (controller.preparation?.fraction
                        case final double fraction)
                      Text(
                        l10n.appUpdateStepProgress((fraction * 100).floor()),
                        style: const TextStyle(
                          fontFeatures: [FontFeature.tabularFigures()],
                        ),
                      ),
                    Text(
                      l10n.appUpdateElapsed(
                        formatUpdateDuration(controller.preparationElapsed),
                      ),
                      style: TextStyle(
                        color: colors.onSurfaceVariant,
                        fontSize: 12,
                      ),
                    ),
                  ],
                ),
                const SizedBox(height: 10),
                Text(
                  l10n.appUpdateProcessingHelp,
                  style: Theme.of(context).textTheme.bodySmall?.copyWith(
                    color: colors.onSurfaceVariant,
                  ),
                ),
              ],
              if (downloading) ...[
                const SizedBox(height: 10),
                Row(
                  children: [
                    Expanded(
                      child: Text(
                        controller.totalBytes == null
                            ? l10n.appUpdateDownloadSizePending(
                                formatUpdateBytes(controller.receivedBytes),
                              )
                            : '${formatUpdateBytes(controller.receivedBytes)} / ${formatUpdateBytes(controller.totalBytes!)}',
                        style: TextStyle(
                          color: colors.onSurfaceVariant,
                          fontSize: 12,
                        ),
                      ),
                    ),
                    if (controller.progress != null)
                      Text(
                        '${(controller.progress! * 100).floor()}%',
                        style: const TextStyle(
                          fontFeatures: [FontFeature.tabularFigures()],
                        ),
                      ),
                  ],
                ),
                const SizedBox(height: 12),
                Text(
                  l10n.appUpdateDownloadHelp,
                  style: Theme.of(context).textTheme.bodySmall?.copyWith(
                    color: colors.onSurfaceVariant,
                  ),
                ),
              ],
              if (permission) ...[
                const SizedBox(height: 10),
                Text(
                  controller.installMessage ?? l10n.appUpdatePermissionHelp,
                  style: TextStyle(color: colors.onSurfaceVariant),
                ),
              ],
              if (ready) ...[
                const SizedBox(height: 10),
                Text(
                  l10n.appUpdateReadyHelp,
                  style: TextStyle(color: colors.onSurfaceVariant),
                ),
              ],
              if (awaiting) ...[
                const SizedBox(height: 10),
                Text(
                  controller.restartRequired
                      ? l10n.appUpdateRestartHelp
                      : l10n.appUpdateSystemInstallHelp,
                  style: TextStyle(color: colors.onSurfaceVariant),
                ),
              ],
              if (controller.error != null) ...[
                const SizedBox(height: 10),
                SelectableText(
                  controller.error!,
                  style: TextStyle(color: colors.error),
                ),
                if (controller.packageReceipt != null) ...[
                  const SizedBox(height: 8),
                  Text(
                    l10n.appUpdateInstallerKept,
                    style: TextStyle(color: colors.onSurfaceVariant),
                  ),
                ],
              ],
              if (controller.packageReceipt == null &&
                  (needsBase ||
                      selectingSource ||
                      downloading ||
                      failed ||
                      phase == AppUpdatePhase.available))
                _buildDownloadOptions(context),
              if (release.releaseNotes.trim().isNotEmpty) ...[
                const SizedBox(height: 18),
                ExpansionTile(
                  tilePadding: EdgeInsets.zero,
                  title: Text(l10n.appUpdateReleaseNotes),
                  children: [
                    Align(
                      alignment: Alignment.centerLeft,
                      child: SelectableText(release.releaseNotes),
                    ),
                  ],
                ),
              ],
            ],
          ),
        ),
      );
    },
  );

  /// Keeps the normal update action prominent while offering optional transports below.
  Widget _buildUpdatePrompt(BuildContext context, AppUpdateRelease release) {
    final l10n = AppLocalizations.of(context)!;
    final theme = Theme.of(context);
    final colors = theme.colorScheme;
    final ready = widget.controller.phase == AppUpdatePhase.ready;
    final notes = release.releaseNotes.trim();
    return OperitDialogScaffold(
      title: l10n.appUpdateAvailableTitle,
      icon: Container(
        padding: const EdgeInsets.all(10),
        decoration: BoxDecoration(
          color: colors.primaryContainer,
          borderRadius: BorderRadius.circular(14),
        ),
        child: Icon(
          Icons.system_update_alt_rounded,
          color: colors.onPrimaryContainer,
        ),
      ),
      maxWidth: 480,
      actions: [
        TextButton(
          onPressed: () => Navigator.of(context).pop(),
          child: Text(l10n.cancel),
        ),
        FilledButton.icon(
          onPressed: widget.controller.changingDownloadOptions
              ? null
              : () {
                  setState(() => _awaitingConfirmation = false);
                  final controller = widget.controller;
                  if (controller.phase == AppUpdatePhase.ready) {
                    unawaited(controller.confirmInstall());
                  } else if (controller.phase == AppUpdatePhase.available ||
                      controller.phase == AppUpdatePhase.failed) {
                    unawaited(controller.start());
                  }
                },
          icon: Icon(
            ready ? Icons.restart_alt : Icons.system_update_alt_rounded,
          ),
          label: Text(ready ? l10n.appUpdateRestartUpdate : l10n.appUpdateNow),
        ),
      ],
      child: Column(
        mainAxisSize: MainAxisSize.min,
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Text(
            l10n.appUpdateAvailable,
            style: theme.textTheme.titleMedium?.copyWith(
              fontWeight: OperitFontWeight.bold,
            ),
          ),
          const SizedBox(height: 8),
          Text(
            ready ? l10n.appUpdatePromptReady : l10n.appUpdatePromptAvailable,
            style: theme.textTheme.bodyMedium?.copyWith(
              color: colors.onSurfaceVariant,
            ),
          ),
          const SizedBox(height: 20),
          Container(
            width: double.infinity,
            padding: const EdgeInsets.all(16),
            decoration: BoxDecoration(
              color: colors.surfaceContainerHighest,
              borderRadius: BorderRadius.circular(14),
            ),
            child: Wrap(
              spacing: 16,
              runSpacing: 12,
              crossAxisAlignment: WrapCrossAlignment.center,
              children: [
                _versionLabel(
                  context,
                  l10n.appUpdateCurrentVersion,
                  release.currentVersion,
                ),
                Icon(
                  Icons.arrow_forward_rounded,
                  color: colors.onSurfaceVariant,
                  size: 20,
                ),
                _versionLabel(
                  context,
                  l10n.appUpdateLatestVersion,
                  release.version,
                  latest: true,
                ),
              ],
            ),
          ),
          if (notes.isNotEmpty) ...[
            const SizedBox(height: 20),
            Text(
              l10n.appUpdateReleaseNotes,
              style: theme.textTheme.labelLarge?.copyWith(
                fontWeight: OperitFontWeight.bold,
              ),
            ),
            const SizedBox(height: 10),
            ConstrainedBox(
              constraints: const BoxConstraints(maxHeight: 180),
              child: SingleChildScrollView(
                primary: false,
                child: SelectableText(notes, style: theme.textTheme.bodyMedium),
              ),
            ),
          ],
          const SizedBox(height: 20),
          Text(
            l10n.appUpdatePromptLater,
            style: theme.textTheme.bodySmall?.copyWith(
              color: colors.onSurfaceVariant,
            ),
          ),
          if (!ready) _buildDownloadOptions(context),
        ],
      ),
    );
  }

  /// Hides manual controls behind a compact, neutral disclosure.
  Widget _buildDownloadOptions(BuildContext context) {
    final l10n = AppLocalizations.of(context)!;
    final theme = Theme.of(context);
    final controller = widget.controller;
    final muted = theme.colorScheme.onSurfaceVariant;
    final enabled =
        !controller.changingDownloadOptions &&
        (!controller.busy ||
            controller.phase == AppUpdatePhase.selectingSource ||
            controller.phase == AppUpdatePhase.downloading);
    return Padding(
      padding: const EdgeInsets.only(top: 12),
      child: ExpansionTile(
        key: const ValueKey('app-update-download-options'),
        tilePadding: EdgeInsets.zero,
        childrenPadding: EdgeInsets.zero,
        dense: true,
        visualDensity: VisualDensity.compact,
        shape: const Border(),
        collapsedShape: const Border(),
        iconColor: muted,
        collapsedIconColor: muted,
        title: Text(
          l10n.appUpdateDownloadOptions,
          style: theme.textTheme.bodySmall?.copyWith(color: muted),
        ),
        children: [
          ListTile(
            contentPadding: EdgeInsets.zero,
            dense: true,
            title: Text(l10n.appUpdateDownloadSource),
            subtitle: Text(_sourceLabel(context, controller.downloadSource)),
            trailing: const Icon(Icons.chevron_right, size: 20),
            onTap: enabled ? () => unawaited(_chooseDownloadSource()) : null,
          ),
          Align(
            alignment: AlignmentDirectional.centerStart,
            child: Text(
              l10n.appUpdateSourceHelp,
              style: theme.textTheme.bodySmall?.copyWith(color: muted),
            ),
          ),
          if (controller.release!.fullAvailable) ...[
            const SizedBox(height: 8),
            ListTile(
              contentPadding: EdgeInsets.zero,
              dense: true,
              leading: Icon(Icons.open_in_new, size: 18, color: muted),
              title: Text(
                l10n.appUpdateBrowserDownload,
                style: theme.textTheme.bodySmall?.copyWith(color: muted),
              ),
              subtitle: Text(
                controller.downloadSource == null
                    ? l10n.appUpdateBrowserDirectHelp
                    : l10n.appUpdateBrowserSourceHelp,
                style: theme.textTheme.bodySmall?.copyWith(color: muted),
              ),
              onTap: enabled ? () => unawaited(_openBrowserDownload()) : null,
            ),
          ],
        ],
      ),
    );
  }

  /// Names source identifiers without guessing transport behavior from error strings.
  String _sourceLabel(BuildContext context, String? source) {
    final l10n = AppLocalizations.of(context)!;
    return switch (source) {
      null => l10n.appUpdateSourceAutomatic,
      'direct' => l10n.appUpdateSourceDirect,
      _ => Uri.parse(source).host,
    };
  }

  /// Loads the Core catalog before presenting the optional manual source picker.
  Future<void> _chooseDownloadSource() async {
    try {
      final sources = await widget.controller.downloadSources();
      if (!mounted) return;
      final l10n = AppLocalizations.of(context)!;
      await showDialog<void>(
        context: context,
        builder: (pickerContext) => OperitDialogScaffold(
          title: l10n.appUpdateDownloadSource,
          maxWidth: 440,
          actions: [
            TextButton(
              onPressed: () => Navigator.of(pickerContext).pop(),
              child: Text(l10n.cancel),
            ),
          ],
          child: Column(
            mainAxisSize: MainAxisSize.min,
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              Text(
                l10n.appUpdateSourceHelp,
                style: Theme.of(context).textTheme.bodySmall,
              ),
              const SizedBox(height: 12),
              for (final source in <String?>[null, ...sources])
                ListTile(
                  contentPadding: EdgeInsets.zero,
                  title: Text(_sourceLabel(context, source)),
                  trailing: source == widget.controller.downloadSource
                      ? Icon(
                          Icons.check,
                          color: Theme.of(context).colorScheme.primary,
                        )
                      : null,
                  onTap: () {
                    Navigator.of(pickerContext).pop();
                    unawaited(_applyDownloadSource(source));
                  },
                ),
            ],
          ),
        ),
      );
    } catch (error) {
      _showDownloadError(error);
    }
  }

  /// Applies a source and reports cancellation or transport errors visibly.
  Future<void> _applyDownloadSource(String? source) async {
    try {
      await widget.controller.changeDownloadSource(source);
    } catch (error) {
      _showDownloadError(error);
    }
  }

  /// Hands the verified target URL to the external browser and explains manual installation.
  Future<void> _openBrowserDownload() async {
    try {
      final url = await widget.controller.prepareBrowserDownload();
      final opened = await launchUrl(url, mode: LaunchMode.externalApplication);
      if (!mounted) return;
      if (!opened) {
        throw StateError(
          AppLocalizations.of(context)!.appUpdateOpenReleaseFailed,
        );
      }
      setState(() => _browserDownloadOpened = true);
    } catch (error) {
      _showDownloadError(error);
    }
  }

  /// Leaves launch and catalog errors in the current dialog for another attempt.
  void _showDownloadError(Object error) {
    if (!mounted) return;
    ScaffoldMessenger.of(
      context,
    ).showSnackBar(SnackBar(content: Text('$error')));
  }

  /// Shows the external-download handoff without pretending the app can track browser progress.
  Widget _buildBrowserDownload(BuildContext context) {
    final l10n = AppLocalizations.of(context)!;
    return OperitDialogScaffold(
      title: l10n.appUpdateBrowserOpened,
      icon: const Icon(Icons.open_in_new),
      maxWidth: 480,
      actions: [
        TextButton(
          onPressed: () {
            setState(() {
              _browserDownloadOpened = false;
              _awaitingConfirmation = false;
            });
            unawaited(widget.controller.start());
          },
          child: Text(l10n.appUpdateDownloadInApp),
        ),
        FilledButton(
          onPressed: () => Navigator.of(context).pop(),
          child: Text(l10n.close),
        ),
      ],
      child: Column(
        mainAxisSize: MainAxisSize.min,
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Text(
            l10n.appUpdateAvailableVersion(widget.controller.release!.version),
            style: Theme.of(context).textTheme.titleMedium,
          ),
          const SizedBox(height: 12),
          Text(l10n.appUpdateBrowserOpenedHelp),
        ],
      ),
    );
  }

  /// Renders a labeled version within the update confirmation.
  Widget _versionLabel(
    BuildContext context,
    String label,
    String version, {
    bool latest = false,
  }) {
    final theme = Theme.of(context);
    return Column(
      mainAxisSize: MainAxisSize.min,
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        Text(
          label,
          style: theme.textTheme.bodySmall?.copyWith(
            color: theme.colorScheme.onSurfaceVariant,
          ),
        ),
        const SizedBox(height: 4),
        Text(
          version,
          style: theme.textTheme.titleMedium?.copyWith(
            fontWeight: OperitFontWeight.bold,
            color: latest ? theme.colorScheme.primary : null,
          ),
        ),
      ],
    );
  }

  Future<void> _openReleasePage() async {
    final l10n = AppLocalizations.of(context)!;
    try {
      final opened = await launchUrl(
        widget.controller.release!.releasePageUrl,
        mode: LaunchMode.externalApplication,
      );
      if (!opened) throw StateError(l10n.appUpdateOpenReleaseFailed);
    } catch (error) {
      if (mounted) {
        ScaffoldMessenger.of(
          context,
        ).showSnackBar(SnackBar(content: Text('$error')));
      }
    }
  }
}

String formatUpdateBytes(int bytes) {
  if (bytes < 1024) return '$bytes B';
  if (bytes < 1024 * 1024) return '${(bytes / 1024).toStringAsFixed(1)} KB';
  if (bytes < 1024 * 1024 * 1024) {
    return '${(bytes / (1024 * 1024)).toStringAsFixed(1)} MB';
  }
  return '${(bytes / (1024 * 1024 * 1024)).toStringAsFixed(1)} GB';
}

/// Formats measured local processing time without predicting remaining work.
String formatUpdateDuration(Duration duration) {
  final minutes = duration.inMinutes.toString().padLeft(2, '0');
  final seconds = (duration.inSeconds % 60).toString().padLeft(2, '0');
  return '$minutes:$seconds';
}
