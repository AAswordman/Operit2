// ignore_for_file: file_names

import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:url_launcher/url_launcher.dart';

import '../../../../core/link/CoreLinkProtocol.dart';
import '../../../../core/proxy/generated/CoreProxyClients.g.dart';
import '../../../../core/proxy/generated/CoreProxyModels.g.dart' as core_proxy;
import '../../../../l10n/generated/app_localizations.dart';
import '../../../common/ApiErrorText.dart';

/// Guides an OAuth or device-code sign-in for a saved ToolPkg provider.
Future<void> showProviderPluginAuthDialog({
  required BuildContext context,
  required GeneratedCoreProxyClients clients,
  required String providerId,
  required String providerName,
  required bool deviceCode,
}) {
  return showDialog<void>(
    context: context,
    barrierDismissible: false,
    builder: (context) => _ProviderPluginAuthDialog(
      clients: clients,
      providerId: providerId,
      providerName: providerName,
      deviceCode: deviceCode,
    ),
  );
}

class _ProviderPluginAuthDialog extends StatefulWidget {
  const _ProviderPluginAuthDialog({
    required this.clients,
    required this.providerId,
    required this.providerName,
    required this.deviceCode,
  });

  final GeneratedCoreProxyClients clients;
  final String providerId;
  final String providerName;
  final bool deviceCode;

  @override
  State<_ProviderPluginAuthDialog> createState() =>
      _ProviderPluginAuthDialogState();
}

class _ProviderPluginAuthDialogState extends State<_ProviderPluginAuthDialog> {
  final _code = TextEditingController();
  core_proxy.ToolPkgProviderAuthSession? _session;
  Timer? _pollTimer;
  Timer? _expiryTimer;
  String? _error;
  bool _closed = false;
  bool _starting = false;
  bool _submitting = false;

  @override
  void initState() {
    super.initState();
    unawaited(_start());
  }

  @override
  void dispose() {
    _endSession();
    _code.dispose();
    super.dispose();
  }

  Future<void> _cancel(String sessionId) async {
    try {
      await widget.clients.application.cancelToolPkgProviderAuth(
        sessionId: sessionId,
      );
    } on CoreLinkError {
      // Core also expires sessions independently of the client connection.
    }
  }

  void _endSession() {
    _pollTimer?.cancel();
    _expiryTimer?.cancel();
    final session = _session;
    _session = null;
    if (session != null) {
      unawaited(_cancel(session.sessionId));
    }
  }

  Future<void> _start() async {
    _endSession();
    _code.clear();
    setState(() {
      _starting = true;
      _submitting = false;
      _error = null;
    });
    try {
      final session = await widget.clients.application.startToolPkgProviderAuth(
        providerId: widget.providerId,
      );
      if (!mounted || _closed) {
        await _cancel(session.sessionId);
        return;
      }
      setState(() => _session = session);
      _expiryTimer = Timer(Duration(seconds: session.expiresInSeconds), () {
        if (!mounted) {
          return;
        }
        _endSession();
        setState(() {
          _submitting = false;
          _error = AppLocalizations.of(
            context,
          )!.settingsModelProviderAuthExpired;
        });
      });
      if (widget.deviceCode) {
        _scheduleDeviceCheck(session);
      }
    } on CoreLinkError catch (error) {
      if (mounted && !_closed) {
        final l10n = AppLocalizations.of(context)!;
        setState(() => _error = apiErrorText(error.message, l10n));
      }
    } finally {
      if (mounted && !_closed) {
        setState(() => _starting = false);
      }
    }
  }

  void _scheduleDeviceCheck(core_proxy.ToolPkgProviderAuthSession session) {
    _pollTimer = Timer(
      Duration(seconds: session.intervalSeconds),
      () => unawaited(_complete(session)),
    );
  }

  Future<void> _complete(core_proxy.ToolPkgProviderAuthSession session) async {
    if (_session != session || _submitting) {
      return;
    }
    setState(() {
      _error = null;
      _submitting = true;
    });
    try {
      final status = await widget.clients.application
          .completeToolPkgProviderAuth(
            sessionId: session.sessionId,
            code: widget.deviceCode ? null : _code.text.trim(),
          );
      if (!mounted || _session != session) {
        return;
      }
      if (status.signedIn) {
        _expiryTimer?.cancel();
        _session = null;
        Navigator.of(context).pop();
      } else if (widget.deviceCode) {
        _scheduleDeviceCheck(session);
      }
    } on CoreLinkError catch (error) {
      if (!mounted || _session != session) {
        return;
      }
      final l10n = AppLocalizations.of(context)!;
      _endSession();
      setState(() {
        _error = apiErrorText(error.message, l10n);
        _submitting = false;
      });
    } finally {
      if (mounted && _session == session) {
        setState(() => _submitting = false);
      }
    }
  }

  Future<void> _openPage(Uri uri) async {
    final session = _session;
    try {
      if (await launchUrl(uri, mode: LaunchMode.externalApplication)) {
        return;
      }
    } catch (_) {
      // The launcher can return false or throw for the same failure.
    }
    if (mounted && _session == session) {
      setState(() {
        _error = AppLocalizations.of(
          context,
        )!.settingsModelProviderAuthOpenFailed;
      });
    }
  }

  Future<void> _copyCode(String code) async {
    await Clipboard.setData(ClipboardData(text: code));
    if (mounted) {
      ScaffoldMessenger.of(context).showSnackBar(
        SnackBar(
          content: Text(
            AppLocalizations.of(context)!.settingsModelProviderAuthCodeCopied,
          ),
        ),
      );
    }
  }

  @override
  Widget build(BuildContext context) {
    final l10n = AppLocalizations.of(context)!;
    final theme = Theme.of(context);
    final session = _session;
    final uri = session == null ? null : Uri.parse(session.url);
    final dialog = AlertDialog(
      title: Text(l10n.settingsModelProviderAuthTitle(widget.providerName)),
      content: SizedBox(
        width: 480,
        child: SingleChildScrollView(
          child: Column(
            mainAxisSize: MainAxisSize.min,
            crossAxisAlignment: CrossAxisAlignment.start,
            children: <Widget>[
              if (_starting) Text(l10n.settingsModelProviderAuthStarting),
              if (session != null && uri != null) ...<Widget>[
                Text(
                  widget.deviceCode
                      ? l10n.settingsModelProviderAuthDeviceStep
                      : l10n.settingsModelProviderAuthBrowserStep,
                ),
                if (session.instructions case final instructions?) ...<Widget>[
                  const SizedBox(height: 8),
                  SelectableText(instructions),
                ],
                if (session.userCode case final userCode?) ...<Widget>[
                  const SizedBox(height: 12),
                  Row(
                    children: <Widget>[
                      Flexible(
                        child: SelectableText(
                          userCode,
                          style: theme.textTheme.headlineSmall,
                        ),
                      ),
                      IconButton(
                        tooltip: l10n.settingsModelProviderAuthCopyCode,
                        onPressed: () => _copyCode(userCode),
                        icon: const Icon(Icons.content_copy_rounded),
                      ),
                    ],
                  ),
                ],
                const SizedBox(height: 12),
                OutlinedButton.icon(
                  onPressed: () => _openPage(uri),
                  icon: const Icon(Icons.open_in_new_rounded),
                  label: Text(l10n.openInBrowser),
                ),
                SelectableText(uri.host, style: theme.textTheme.bodySmall),
                const SizedBox(height: 16),
                if (widget.deviceCode)
                  Text(l10n.settingsModelProviderAuthPending)
                else
                  TextField(
                    controller: _code,
                    enabled: !_submitting,
                    autocorrect: false,
                    enableSuggestions: false,
                    onChanged: (_) => setState(() {}),
                    decoration: InputDecoration(
                      labelText: l10n.settingsModelProviderAuthPasteCode,
                    ),
                  ),
              ],
              if (_error case final error?) ...<Widget>[
                if (session != null) const SizedBox(height: 12),
                Text(error, style: TextStyle(color: theme.colorScheme.error)),
              ],
            ],
          ),
        ),
      ),
      actions: <Widget>[
        TextButton(
          onPressed: () => Navigator.of(context).pop(),
          child: Text(l10n.cancel),
        ),
        if (!_starting && session == null)
          FilledButton(onPressed: _start, child: Text(l10n.retry)),
        if (!widget.deviceCode && session != null)
          FilledButton(
            onPressed: _submitting || _code.text.trim().isEmpty
                ? null
                : () => _complete(session),
            child: Text(l10n.settingsModelProviderAuthConfirm),
          ),
      ],
    );
    return PopScope<void>(
      onPopInvokedWithResult: (didPop, _) {
        if (didPop) {
          _closed = true;
          _endSession();
        }
      },
      child: dialog,
    );
  }
}
