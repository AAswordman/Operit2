// ignore_for_file: file_names

import 'dart:async';
import 'package:flutter/material.dart';
import '../../core/backup/ChatBackupService.dart';
import 'package:operit2/l10n/AppLocalization.dart';
import './components/M3LoadingIndicator.dart';

/// Shares directory selection and status across onboarding and repair.
class ChatBackupDirectoryPanel extends StatefulWidget {
  /// Reports setup or deferral of the scheduled backup directory.
  const ChatBackupDirectoryPanel({
    super.key,
    this.service,
    this.onSelected,
    this.onDeferred,
  }) : _onboarding = false;

  /// Shows the folder action under the onboarding page's own heading.
  const ChatBackupDirectoryPanel.onboarding({
    super.key,
    this.service,
    required this.onDeferred,
  }) : onSelected = null,
       _onboarding = true;

  final bool _onboarding;
  final ChatBackupService? service;
  final VoidCallback? onSelected;
  final VoidCallback? onDeferred;

  /// Creates the local picker busy state.
  @override
  State<ChatBackupDirectoryPanel> createState() =>
      _ChatBackupDirectoryPanelState();
}

class _ChatBackupDirectoryPanelState extends State<ChatBackupDirectoryPanel> {
  bool _busy = false;
  ChatBackupService get _service =>
      widget.service ?? ChatBackupService.instance;

  /// Checks a saved destination without running retention or copying the initial database.
  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addPostFrameCallback((_) async {
      if (!mounted || _service.directory != null || _service.needsDirectory) {
        return;
      }
      setState(() => _busy = true);
      try {
        await _service.validateDirectory();
      } finally {
        if (mounted) setState(() => _busy = false);
      }
    });
  }

  /// Opens the platform directory selector and checks its selected capability.
  Future<void> _select() async {
    setState(() => _busy = true);
    try {
      if (await _service.selectDirectory()) {
        widget.onSelected?.call();
      }
    } finally {
      if (mounted) setState(() => _busy = false);
    }
  }

  /// Presents the actual selected location and concrete authorization or I/O errors.
  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: _service,
    builder: (context, _) {
      final l10n = context.l10n;
      final selected = _service.directory;
      final ready = selected != null && !_service.needsDirectory;
      final colors = Theme.of(context).colorScheme;
      final text = Theme.of(context).textTheme;
      final error = _service.error;
      final errorMessage = error == null
          ? null
          : Semantics(
              liveRegion: true,
              child: SelectableText(
                _service.directorySelectionFailed || _service.needsDirectory
                    ? l10n.chatBackupDirectoryUnavailable
                    : error,
                style: text.bodyMedium?.copyWith(color: colors.error),
              ),
            );
      final choose = FilledButton.icon(
        onPressed: _busy ? null : _select,
        style: widget._onboarding
            ? FilledButton.styleFrom(
                minimumSize: const Size(184, 46),
                backgroundColor: ready ? colors.surface : colors.primary,
                foregroundColor: ready ? colors.primary : colors.onPrimary,
                shape: RoundedRectangleBorder(
                  borderRadius: BorderRadius.circular(16),
                ),
              )
            : null,
        icon: _busy
            ? const SizedBox.square(
                dimension: 18,
                child: CircularProgressIndicator(strokeWidth: 2),
              )
            : const Icon(Icons.folder_open_rounded),
        label: Text(
          selected == null ? l10n.chatBackupChoose : l10n.chatBackupChange,
          textAlign: TextAlign.center,
        ),
      );
      final defer = widget.onDeferred == null
          ? null
          : TextButton(
              onPressed: _busy
                  ? null
                  : () {
                      _service.deferDirectoryPrompt();
                      widget.onDeferred!();
                    },
              child: Text(l10n.chatBackupLater),
            );

      if (widget._onboarding) {
        return DecoratedBox(
          decoration: BoxDecoration(
            color: colors.primaryContainer.withValues(alpha: 0.46),
            borderRadius: BorderRadius.circular(22),
          ),
          child: Padding(
            padding: EdgeInsets.fromLTRB(18, 24, 18, ready ? 24 : 8),
            child: Column(
              children: [
                _BackupFolderArt(ready: ready),
                if (selected != null) ...[
                  const SizedBox(height: 12),
                  SelectableText(
                    selected.label,
                    textAlign: TextAlign.center,
                    style: text.titleMedium,
                  ),
                ],
                if (ready)
                  Semantics(
                    liveRegion: true,
                    child: Text(
                      l10n.settingsDataBackupScheduled,
                      textAlign: TextAlign.center,
                      style: text.bodySmall?.copyWith(color: colors.primary),
                    ),
                  ),
                if (errorMessage != null) ...[
                  const SizedBox(height: 12),
                  errorMessage,
                ],
                const SizedBox(height: 18),
                choose,
                if (!ready && defer != null) defer,
              ],
            ),
          ),
        );
      }

      return Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Text(l10n.chatBackupChooseTitle, style: text.titleLarge),
          const SizedBox(height: 12),
          Text(l10n.chatBackupDescription),
          const SizedBox(height: 12),
          Text(l10n.chatBackupExternalDescription),
          const SizedBox(height: 16),
          if (selected != null) SelectableText(selected.label),
          Text(ready ? l10n.chatBackupReady : l10n.chatBackupMissing),
          if (errorMessage != null) ...[
            const SizedBox(height: 8),
            errorMessage,
          ],
          const SizedBox(height: 16),
          Wrap(spacing: 12, runSpacing: 8, children: [choose, ?defer]),
        ],
      );
    },
  );
}

/// Illustrates the scheduled chat backup and confirms a validated folder.
class _BackupFolderArt extends StatelessWidget {
  /// Switches the clock badge to a check mark once the folder is ready.
  const _BackupFolderArt({required this.ready});

  final bool ready;

  /// Uses the same palette as the surrounding onboarding controls.
  @override
  Widget build(BuildContext context) {
    final colors = Theme.of(context).colorScheme;
    return ExcludeSemantics(
      child: SizedBox(
        width: 176,
        height: 106,
        child: Stack(
          children: [
            Positioned.fill(
              child: CustomPaint(painter: _FolderPainter(colors)),
            ),
            Positioned(
              left: 108,
              top: 64,
              child: CircleAvatar(
                radius: 20,
                backgroundColor: colors.surface,
                child: Icon(
                  ready ? Icons.check_circle_rounded : Icons.schedule_rounded,
                  size: 30,
                  color: colors.primary,
                ),
              ),
            ),
          ],
        ),
      ),
    );
  }
}

/// Draws two chat sheets tucked into an open folder.
class _FolderPainter extends CustomPainter {
  /// Keeps the illustration in the active theme's color scheme.
  const _FolderPainter(this.colors);

  final ColorScheme colors;

  /// Paints the folder back, overlapping sheets and the rounded front flap.
  @override
  void paint(Canvas canvas, Size size) {
    final primary = colors.primary;
    final paper = colors.surface;
    final paint = Paint();
    canvas.drawOval(
      const Rect.fromLTWH(23, 88, 130, 10),
      paint..color = primary.withValues(alpha: 0.10),
    );
    canvas.drawPath(
      Path()
        ..moveTo(36, 81)
        ..lineTo(31, 25)
        ..quadraticBezierTo(30, 15, 41, 15)
        ..lineTo(60, 15)
        ..cubicTo(69, 15, 69, 25, 77, 25)
        ..lineTo(128, 25)
        ..quadraticBezierTo(138, 25, 137, 35)
        ..lineTo(133, 81)
        ..close(),
      paint..color = primary,
    );
    for (final angle in [0.14, -0.09]) {
      canvas.save();
      canvas.translate(86, 42);
      canvas.rotate(angle);
      canvas.drawRRect(
        RRect.fromLTRBR(-38, -32, 38, 30, const Radius.circular(9)),
        paint..color = angle > 0 ? Color.lerp(paper, primary, 0.3)! : paper,
      );
      canvas.drawCircle(const Offset(-23, -15), 6, paint..color = primary);
      for (final y in [-18.0, -11.0]) {
        canvas.drawRRect(
          RRect.fromLTRBR(
            -11,
            y,
            y == -18 ? 25 : 13,
            y + 4,
            const Radius.circular(2),
          ),
          paint..color = primary.withValues(alpha: 0.45),
        );
      }
      canvas.restore();
    }
    canvas.drawPath(
      Path()
        ..moveTo(36, 81)
        ..lineTo(41, 51)
        ..quadraticBezierTo(42, 42, 52, 42)
        ..lineTo(134, 42)
        ..quadraticBezierTo(145, 42, 142, 53)
        ..lineTo(135, 84)
        ..quadraticBezierTo(133, 92, 124, 92)
        ..lineTo(46, 92)
        ..quadraticBezierTo(35, 92, 36, 81),
      Paint()
        ..shader = LinearGradient(
          begin: Alignment.topLeft,
          end: Alignment.bottomRight,
          colors: [Color.lerp(primary, paper, 0.38)!, primary],
        ).createShader(const Rect.fromLTWH(36, 42, 106, 50)),
    );
  }

  /// Updates the illustration when the app palette changes.
  @override
  bool shouldRepaint(_FolderPainter oldDelegate) =>
      colors != oldDelegate.colors;
}

/// Prompts existing users and repairs revoked or missing directories during normal use.
class ChatBackupHost extends StatefulWidget {
  /// Starts backup checks only after normal onboarding has completed.
  const ChatBackupHost({super.key, required this.child, this.service});
  final Widget child;
  final ChatBackupService? service;

  /// Creates the lifecycle and periodic directory check owner.
  @override
  State<ChatBackupHost> createState() => _ChatBackupHostState();
}

class _ChatBackupHostState extends State<ChatBackupHost>
    with WidgetsBindingObserver {
  Timer? _timer;
  late final ChatBackupService _service;

  /// Checks on startup and periodically while this application is active.
  @override
  void initState() {
    super.initState();
    _service = widget.service ?? ChatBackupService.instance;
    WidgetsBinding.instance.addObserver(this);
    _service.addListener(_changed);
    _timer = Timer.periodic(const Duration(minutes: 5), (_) => _check());
    WidgetsBinding.instance.addPostFrameCallback((_) => _check());
  }

  /// Prevents periodic work after the normal application route is removed.
  @override
  void dispose() {
    _timer?.cancel();
    _service.removeListener(_changed);
    WidgetsBinding.instance.removeObserver(this);
    super.dispose();
  }

  /// Revalidates grants and checks the daily backup after returning to the foreground.
  @override
  void didChangeAppLifecycleState(AppLifecycleState state) {
    if (state == AppLifecycleState.resumed) _check();
  }

  /// Updates the repair page without adding duplicate Navigator routes.
  void _changed() {
    if (mounted) setState(() {});
  }

  /// Runs only in the foreground, where platform directory access is available.
  void _check() {
    final state = WidgetsBinding.instance.lifecycleState;
    if (state == null || state == AppLifecycleState.resumed) {
      unawaited(_service.checkAndBackup());
    }
  }

  /// Keeps the application mounted beneath an opaque, modal directory prompt.
  @override
  Widget build(BuildContext context) => Stack(
    children: [
      widget.child,
      if (_service.automaticBackupEnabled &&
          _service.needsDirectory &&
          !_service.promptDeferred)
        Positioned.fill(
          child: BlockSemantics(
            child: Stack(
              fit: StackFit.expand,
              children: [
                ModalBarrier(
                  dismissible: false,
                  color: Theme.of(
                    context,
                  ).colorScheme.scrim.withValues(alpha: 0.38),
                ),
                SafeArea(
                  child: Dialog(
                    backgroundColor: Theme.of(
                      context,
                    ).colorScheme.surfaceContainerHigh,
                    child: SingleChildScrollView(
                      padding: const EdgeInsets.all(24),
                      child: ChatBackupDirectoryPanel(
                        service: _service,
                        onDeferred: _changed,
                        onSelected: _check,
                      ),
                    ),
                  ),
                ),
              ],
            ),
          ),
        ),
    ],
  );
}
