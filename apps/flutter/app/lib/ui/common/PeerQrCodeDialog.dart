// ignore_for_file: file_names
import 'dart:async';
import 'package:file_selector/file_selector.dart';
import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:mobile_scanner/mobile_scanner.dart';
import 'package:qr_flutter/qr_flutter.dart';

import '../../core/proxy/generated/CoreProxyClients.g.dart';
import '../../core/proxy/generated/CoreProxyModels.g.dart' as generated;
import '../../core/runtime/PeerQrImage.dart';
import 'package:operit2/l10n/AppLocalization.dart';
import 'components/OperitDialog.dart';
import 'PairingErrorText.dart';

enum PeerQrMode { scan, show }

String _pairingTrustText(BuildContext context, {required bool enrollment}) {
  return switch (Localizations.localeOf(context).languageCode) {
    'zh' =>
      enrollment
          ? '配对后会自动配置公网连接。受信任的设备可访问空间允许的功能，包括 Codex 历史和实时窗口。'
          : '配对的设备可访问空间允许的功能，包括 Codex 历史和实时窗口。请只配对你信任的设备。',
    'fr' =>
      enrollment
          ? 'Le jumelage configure la connexion Internet. Les appareils de confiance peuvent accéder aux fonctions autorisées, dont l’historique et la fenêtre Codex.'
          : 'Les appareils jumelés peuvent accéder aux fonctions autorisées, dont l’historique et la fenêtre Codex. Jumelez uniquement des appareils de confiance.',
    _ =>
      enrollment
          ? 'Pairing sets up the Internet connection. Trusted devices can use Space features they have access to, including Codex history and its live window.'
          : 'Paired devices can use Space features they have access to, including Codex history and its live window. Pair only devices you trust.',
  };
}

/// Returns a validated, explicitly confirmed code. Pairing remains owned by the caller.
Future<String?> showPeerQrCodeDialog(
  BuildContext context, {
  required GeneratedCoreProxyClients clients,
  PeerQrMode mode = PeerQrMode.scan,
  String? onlyNodeId,
  ValueChanged<generated.PairedPeer>? onIcePaired,
}) => showDialog<String>(
  context: context,
  builder: (_) => PeerQrCodeDialog(
    clients: clients,
    initialMode: mode,
    onlyNodeId: onlyNodeId,
    onIcePaired: onIcePaired,
  ),
);

class PeerQrCodeDialog extends StatefulWidget {
  const PeerQrCodeDialog({
    super.key,
    required this.clients,
    this.initialMode = PeerQrMode.scan,
    this.onlyNodeId,
    this.onIcePaired,
  });
  final GeneratedCoreProxyClients clients;
  final PeerQrMode initialMode;
  final String? onlyNodeId;
  final ValueChanged<generated.PairedPeer>? onIcePaired;
  @override
  State<PeerQrCodeDialog> createState() => _PeerQrCodeDialogState();
}

class _PeerQrCodeDialogState extends State<PeerQrCodeDialog> {
  late PeerQrMode _mode = widget.initialMode;
  final _paste = TextEditingController();
  String? _ownCode, _candidateCode, _lastScan;
  String? _iceCode;
  bool _answering = false;
  Object? _error;
  generated.PeerConnectionInfo? _candidate;
  bool _busy = false, _copied = false;
  int _generation = 0;

  bool get _cameraSupported =>
      kIsWeb ||
      const ['android', 'iOS', 'macOS'].contains(defaultTargetPlatform.name);

  @override
  void initState() {
    super.initState();
    if (_mode == PeerQrMode.show) unawaited(_loadCode());
  }

  @override
  void dispose() {
    _generation++;
    final iceCode = _iceCode;
    if (iceCode != null) unawaited(_cancelIce(iceCode));
    _paste.dispose();
    super.dispose();
  }

  void _switch(PeerQrMode mode) {
    if (mode == _mode || _answering) return;
    _generation++;
    setState(() {
      _mode = mode;
      _busy = false;
      _error = null;
      _lastScan = null;
    });
    if (mode == PeerQrMode.show && _iceCode == null) unawaited(_loadCode());
  }

  /// Recognizes the visual answer envelope before asking Core to validate it.
  bool _isAnswer(String code) =>
      code.trim().startsWith('operit://ice/v1/answer/');

  /// Recognizes the visual offer envelope before asking Core to validate it.
  bool _isOffer(String code) =>
      code.trim().startsWith('operit://ice/v1/offer/');

  /// Releases any pending exchange owned by this dialog.
  Future<void> _cancelIce(String code) async {
    try {
      await widget.clients.server.runtimeRemoteLinkService.cancelPeerIceCode(
        code: code,
      );
    } catch (error) {
      debugPrint('Could not close visual pairing: ${error.runtimeType}');
    }
  }

  /// Displays the negotiated code and lets an answer wait while its QR is visible.
  Future<void> _prepareIce([String? offer]) async {
    final generation = ++_generation;
    final service = widget.clients.server.runtimeRemoteLinkService;
    setState(() {
      _busy = true;
      _error = null;
      _copied = false;
    });
    try {
      final code = await service.preparePeerIceCode(offer: offer);
      if (!mounted || generation != _generation) {
        await _cancelIce(code);
        return;
      }
      setState(() {
        _iceCode = code;
        _answering = offer != null;
        _busy = false;
        _candidate = null;
        _candidateCode = null;
        _lastScan = null;
        _mode = PeerQrMode.show;
      });
      if (offer != null) {
        final peer = await service.completePeerIceCode(answer: code);
        if (!mounted || generation != _generation || peer == null) return;
        widget.onIcePaired?.call(peer);
        Navigator.pop(context);
      }
    } catch (error) {
      if (mounted && generation == _generation) {
        setState(() {
          if (_answering) _iceCode = null;
          _answering = false;
          _error = error;
        });
      }
    } finally {
      if (mounted && generation == _generation) setState(() => _busy = false);
    }
  }

  /// Confirms the previewed invitation or completes the visual answer exchange.
  Future<void> _confirmCode(String code) async {
    if (_isOffer(code)) {
      await _prepareIce(code);
      return;
    }
    if (!_isAnswer(code)) {
      Navigator.pop(context, code);
      return;
    }
    final generation = ++_generation;
    setState(() => _busy = true);
    try {
      await widget.clients.server.runtimeRemoteLinkService.completePeerIceCode(
        answer: code,
      );
      if (!mounted || generation != _generation) return;
      _iceCode = null;
      Navigator.pop(context);
    } catch (error) {
      if (mounted && generation == _generation) setState(() => _error = error);
    } finally {
      if (mounted && generation == _generation) setState(() => _busy = false);
    }
  }

  Future<void> _loadCode() async {
    final generation = ++_generation;
    setState(() {
      _busy = true;
      _error = null;
      _ownCode = null;
      _copied = false;
    });
    try {
      final code = await widget.clients.server.runtimeRemoteLinkService
          .peerConnectionCode();
      if (mounted && generation == _generation) {
        setState(() {
          _ownCode = code;
        });
      }
    } catch (error) {
      if (mounted && generation == _generation) {
        setState(() => _error = error);
      }
    } finally {
      if (mounted && generation == _generation) setState(() => _busy = false);
    }
  }

  Future<void> _inspect(String value) async {
    if (_busy || _candidate != null || value == _lastScan) return;
    final l10n = context.l10n;
    final generation = ++_generation;
    setState(() {
      _busy = true;
      _error = null;
      _lastScan = value;
    });
    try {
      // Validation, version handling and self-connection checks belong to the runtime.
      final info = await widget.clients.server.runtimeRemoteLinkService
          .inspectPeerConnectionCode(code: value);
      if (!mounted || generation != _generation) return;
      if (_isAnswer(value) && _iceCode == null) {
        setState(() => _error = l10n.peerIceOfferRequired);
      } else if (widget.onlyNodeId != null &&
          info.nodeId != widget.onlyNodeId) {
        setState(() => _error = l10n.peerQrWrongDevice);
      } else {
        setState(() {
          _candidate = info;
          _candidateCode = value;
        });
      }
    } catch (error) {
      if (mounted && generation == _generation) {
        setState(() => _error = error);
      }
    } finally {
      if (mounted && generation == _generation) setState(() => _busy = false);
    }
  }

  Future<void> _importImage() async {
    if (_busy) return;
    final l10n = context.l10n;
    final generation = ++_generation;
    setState(() {
      _busy = true;
      _error = null;
    });
    String? value;
    try {
      final file = await openFile(
        acceptedTypeGroups: [
          const XTypeGroup(
            label: 'QR image',
            extensions: ['png', 'jpg', 'jpeg', 'webp'],
            mimeTypes: ['image/png', 'image/jpeg', 'image/webp'],
            uniformTypeIdentifiers: [
              'public.png',
              'public.jpeg',
              'org.webmproject.webp',
            ],
          ),
        ],
      );
      if (file == null) return;
      if (await file.length() > 16 * 1024 * 1024) {
        throw FormatException(l10n.peerQrImageInvalid);
      }
      value = await compute(readPeerQrImage, await file.readAsBytes());
      if (value == null) throw FormatException(l10n.peerQrImageInvalid);
    } catch (error) {
      if (mounted && generation == _generation) {
        setState(() => _error = error);
      }
    } finally {
      if (mounted && generation == _generation) setState(() => _busy = false);
    }
    if (value != null && mounted && generation == _generation) {
      _lastScan = null;
      await _inspect(value);
    }
  }

  Widget _status(IconData icon, String text) {
    final colors = Theme.of(context).colorScheme;
    return Padding(
      padding: const EdgeInsets.all(24),
      child: Column(
        mainAxisSize: MainAxisSize.min,
        children: [
          Icon(icon, size: 36, color: colors.onSurfaceVariant),
          const SizedBox(height: 12),
          Text(text, textAlign: TextAlign.center),
        ],
      ),
    );
  }

  Widget _showCode() {
    final l10n = context.l10n;
    final code = _iceCode ?? _ownCode;
    return Column(
      mainAxisSize: MainAxisSize.min,
      children: [
        Text(
          _iceCode == null
              ? l10n.peerQrShowHint
              : _answering
              ? l10n.peerIceAnswerHint
              : l10n.peerIceOfferHint,
          textAlign: TextAlign.center,
        ),
        const SizedBox(height: 20),
        if (_busy)
          const SizedBox(
            height: 240,
            child: Center(child: CircularProgressIndicator()),
          )
        else if (code != null)
          LayoutBuilder(
            builder: (context, constraints) {
              final size = constraints.maxWidth.clamp(
                0.0,
                _iceCode == null ? 280.0 : 360.0,
              );
              return Container(
                decoration: BoxDecoration(
                  color: Colors.white,
                  borderRadius: BorderRadius.circular(20),
                ),
                padding: const EdgeInsets.all(20),
                child: QrImageView(
                  data: code,
                  version: QrVersions.auto,
                  size: (size - 40).clamp(
                    0.0,
                    _iceCode == null ? 240.0 : 320.0,
                  ),
                  padding: EdgeInsets.zero,
                  backgroundColor: Colors.white,
                  eyeStyle: const QrEyeStyle(
                    eyeShape: QrEyeShape.square,
                    color: Colors.black,
                  ),
                  dataModuleStyle: const QrDataModuleStyle(
                    dataModuleShape: QrDataModuleShape.square,
                    color: Colors.black,
                  ),
                  semanticsLabel: l10n.peerQrShow,
                ),
              );
            },
          )
        else
          _status(Icons.wifi_off_rounded, l10n.peerQrListenerRequired),
        const SizedBox(height: 16),
        Text(
          _iceCode == null ? l10n.peerQrTrustHint : l10n.peerIceTrustHint,
          textAlign: TextAlign.center,
          style: Theme.of(context).textTheme.bodySmall?.copyWith(
            color: Theme.of(context).colorScheme.onSurfaceVariant,
          ),
        ),
        if (!_answering && code != null) ...[
          const SizedBox(height: 8),
          Text(
            _pairingTrustText(
              context,
              enrollment: code.startsWith('operit://connect/v5/'),
            ),
            textAlign: TextAlign.center,
            style: Theme.of(context).textTheme.bodySmall,
          ),
        ],
        const SizedBox(height: 12),
        Wrap(
          alignment: WrapAlignment.center,
          spacing: 8,
          runSpacing: 8,
          children: [
            TextButton.icon(
              onPressed: code == null
                  ? null
                  : () async {
                      await Clipboard.setData(ClipboardData(text: code));
                      if (mounted) setState(() => _copied = true);
                    },
              icon: Icon(
                _copied ? Icons.check_rounded : Icons.copy_rounded,
                size: 18,
              ),
              label: Text(_copied ? l10n.peerQrCopied : l10n.peerQrCopy),
            ),
            if (!_answering)
              TextButton.icon(
                onPressed: _busy
                    ? null
                    : _iceCode == null
                    ? _loadCode
                    : () => _prepareIce(),
                icon: const Icon(Icons.refresh_rounded, size: 18),
                label: Text(l10n.refresh),
              ),
            if (!_answering)
              TextButton.icon(
                onPressed: _busy
                    ? null
                    : _iceCode == null
                    ? () => _prepareIce()
                    : () => _switch(PeerQrMode.scan),
                icon: Icon(
                  _iceCode == null
                      ? Icons.language_rounded
                      : Icons.qr_code_scanner_rounded,
                ),
                label: Text(
                  _iceCode == null
                      ? l10n.peerIceGenerate
                      : l10n.peerIceScanAnswer,
                ),
              ),
          ],
        ),
      ],
    );
  }

  Widget _scanCode() {
    final l10n = context.l10n;
    final candidate = _candidate;
    if (candidate != null) {
      return Column(
        mainAxisSize: MainAxisSize.min,
        children: [
          Container(
            padding: const EdgeInsets.all(18),
            decoration: BoxDecoration(
              color: Theme.of(context).colorScheme.primaryContainer,
              shape: BoxShape.circle,
            ),
            child: Icon(
              Icons.devices_rounded,
              size: 36,
              color: Theme.of(context).colorScheme.onPrimaryContainer,
            ),
          ),
          const SizedBox(height: 18),
          Text(
            candidate.displayName.isEmpty
                ? l10n.peerQrDevice
                : candidate.displayName,
            textAlign: TextAlign.center,
            style: Theme.of(context).textTheme.titleLarge,
          ),
          const SizedBox(height: 8),
          SelectableText(
            candidate.nodeId,
            textAlign: TextAlign.center,
            style: Theme.of(context).textTheme.bodySmall,
          ),
          const SizedBox(height: 16),
          if (candidate.version != 5)
            ...candidate.addresses.map(
              (address) => Padding(
                padding: const EdgeInsets.only(bottom: 4),
                child: Text(
                  address,
                  textAlign: TextAlign.center,
                  style: Theme.of(context).textTheme.bodySmall,
                ),
              ),
            ),
          const SizedBox(height: 16),
          Text(
            _isOffer(_candidateCode!)
                ? l10n.peerIceOfferConfirmHint
                : _isAnswer(_candidateCode!)
                ? l10n.peerIceAnswerConfirmHint
                : l10n.peerQrConfirmJoinHint,
            textAlign: TextAlign.center,
          ),
          if (!_isAnswer(_candidateCode!)) ...[
            const SizedBox(height: 8),
            Text(
              _pairingTrustText(context, enrollment: candidate.version == 5),
              textAlign: TextAlign.center,
              style: Theme.of(context).textTheme.bodySmall,
            ),
          ],
          TextButton(
            onPressed: () => setState(() {
              _candidate = null;
              _candidateCode = null;
              _lastScan = null;
              _error = null;
            }),
            child: Text(l10n.peerQrScanAgain),
          ),
        ],
      );
    }
    return Column(
      mainAxisSize: MainAxisSize.min,
      children: [
        Text(l10n.peerQrScanHint, textAlign: TextAlign.center),
        const SizedBox(height: 16),
        ClipRRect(
          borderRadius: BorderRadius.circular(20),
          child: _cameraSupported
              ? AspectRatio(
                  aspectRatio: 1.25,
                  child: _PeerCamera(onCode: _inspect),
                )
              : ColoredBox(
                  color: Theme.of(context).colorScheme.surfaceContainerLow,
                  child: _status(
                    Icons.qr_code_scanner_rounded,
                    l10n.peerQrCameraUnavailable,
                  ),
                ),
        ),
        const SizedBox(height: 12),
        OutlinedButton.icon(
          onPressed: _busy ? null : _importImage,
          icon: const Icon(Icons.image_outlined, size: 18),
          label: Text(l10n.peerQrImport),
        ),
        const SizedBox(height: 12),
        TextField(
          controller: _paste,
          minLines: 1,
          maxLines: 3,
          maxLength: 4096,
          enabled: !_busy,
          decoration: InputDecoration(
            labelText: l10n.peerQrPaste,
            counterText: '',
            border: const OutlineInputBorder(),
            suffixIcon: IconButton(
              tooltip: l10n.peerQrRead,
              onPressed: _busy
                  ? null
                  : () {
                      _lastScan = null;
                      unawaited(_inspect(_paste.text));
                    },
              icon: const Icon(Icons.arrow_forward_rounded),
            ),
          ),
          onSubmitted: _busy
              ? null
              : (text) {
                  _lastScan = null;
                  unawaited(_inspect(text));
                },
        ),
        if (_busy)
          const Padding(
            padding: EdgeInsets.only(top: 12),
            child: LinearProgressIndicator(),
          ),
      ],
    );
  }

  @override
  Widget build(BuildContext context) {
    final l10n = context.l10n;
    final colors = Theme.of(context).colorScheme;
    return OperitDialogScaffold(
      title: l10n.peerQrTitle,
      maxWidth: 440,
      maxHeight: MediaQuery.sizeOf(context).height * .85,
      expandContent: false,
      actions: [
        TextButton(
          onPressed: () => Navigator.pop(context),
          child: Text(l10n.cancel),
        ),
        if (_mode == PeerQrMode.scan && _candidate != null)
          FilledButton.icon(
            onPressed: _busy ? null : () => _confirmCode(_candidateCode!),
            icon: const Icon(Icons.link_rounded, size: 18),
            label: Text(
              _isOffer(_candidateCode!)
                  ? l10n.peerIceShowAnswer
                  : l10n.peerQrConfirmJoin,
            ),
          ),
      ],
      child: SingleChildScrollView(
        child: Column(
          mainAxisSize: MainAxisSize.min,
          children: [
            LayoutBuilder(
              builder: (context, constraints) {
                if (constraints.maxWidth < 330 ||
                    MediaQuery.textScalerOf(context).scale(1) > 1.4) {
                  return Wrap(
                    spacing: 8,
                    runSpacing: 8,
                    alignment: WrapAlignment.center,
                    children: [
                      ChoiceChip(
                        label: Text(l10n.peerQrScan),
                        avatar: const Icon(
                          Icons.qr_code_scanner_rounded,
                          size: 18,
                        ),
                        selected: _mode == PeerQrMode.scan,
                        onSelected: (_) => _switch(PeerQrMode.scan),
                      ),
                      ChoiceChip(
                        label: Text(l10n.peerQrShow),
                        avatar: const Icon(Icons.qr_code_rounded, size: 18),
                        selected: _mode == PeerQrMode.show,
                        onSelected: (_) => _switch(PeerQrMode.show),
                      ),
                    ],
                  );
                }
                return SizedBox(
                  width: double.infinity,
                  child: SegmentedButton<PeerQrMode>(
                    segments: [
                      ButtonSegment(
                        value: PeerQrMode.scan,
                        icon: const Icon(Icons.qr_code_scanner_rounded),
                        label: Text(l10n.peerQrScan),
                      ),
                      ButtonSegment(
                        value: PeerQrMode.show,
                        icon: const Icon(Icons.qr_code_rounded),
                        label: Text(l10n.peerQrShow),
                      ),
                    ],
                    selected: {_mode},
                    onSelectionChanged: (values) => _switch(values.single),
                    showSelectedIcon: false,
                  ),
                );
              },
            ),
            const SizedBox(height: 24),
            if (_mode == PeerQrMode.show) _showCode() else _scanCode(),
            if (_error != null)
              Padding(
                padding: const EdgeInsets.only(top: 16),
                child: Container(
                  width: double.infinity,
                  padding: const EdgeInsets.all(14),
                  decoration: BoxDecoration(
                    color: colors.errorContainer,
                    borderRadius: BorderRadius.circular(12),
                  ),
                  child: PairingErrorText(
                    error: _error!,
                    style: TextStyle(color: colors.onErrorContainer),
                  ),
                ),
              ),
          ],
        ),
      ),
    );
  }
}

class _PeerCamera extends StatefulWidget {
  const _PeerCamera({required this.onCode});
  final Future<void> Function(String) onCode;
  @override
  State<_PeerCamera> createState() => _PeerCameraState();
}

class _PeerCameraState extends State<_PeerCamera> with WidgetsBindingObserver {
  final _controller = MobileScannerController(
    autoStart: false,
    formats: const [BarcodeFormat.qrCode],
    detectionSpeed: DetectionSpeed.noDuplicates,
  );
  Future<void> _cameraWork = Future.value();

  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addObserver(this);
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted) _scheduleCamera(true);
    });
  }

  void _scheduleCamera(bool start) {
    _cameraWork = _cameraWork.then((_) async {
      if (start && !mounted) return;
      try {
        if (start) {
          await _controller.start();
        } else {
          await _controller.stop();
        }
      } on MobileScannerException {
        /* The scanner's error state is rendered below. */
      }
    });
  }

  @override
  void didChangeAppLifecycleState(AppLifecycleState state) {
    _scheduleCamera(state == AppLifecycleState.resumed);
  }

  @override
  void dispose() {
    WidgetsBinding.instance.removeObserver(this);
    unawaited(_cameraWork.then((_) => _controller.dispose()));
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final l10n = context.l10n;
    return MobileScanner(
      controller: _controller,
      onDetect: (capture) {
        final values = capture.barcodes
            .map((barcode) => barcode.rawValue)
            .whereType<String>()
            .where((value) => value.isNotEmpty)
            .toSet();
        if (values.length == 1) unawaited(widget.onCode(values.single));
      },
      errorBuilder: (context, error) => ColoredBox(
        color: Theme.of(context).colorScheme.surfaceContainerLow,
        child: Center(
          child: SingleChildScrollView(
            padding: const EdgeInsets.all(20),
            child: Column(
              mainAxisSize: MainAxisSize.min,
              children: [
                const Icon(Icons.no_photography_outlined, size: 32),
                const SizedBox(height: 12),
                Text(
                  error.errorCode.name == 'permissionDenied'
                      ? l10n.peerQrCameraPermission
                      : l10n.peerQrCameraUnavailable,
                  textAlign: TextAlign.center,
                ),
                TextButton(
                  onPressed: () => _scheduleCamera(true),
                  child: Text(l10n.retry),
                ),
              ],
            ),
          ),
        ),
      ),
      overlayBuilder: (_, _) => IgnorePointer(
        child: Center(
          child: Container(
            width: 190,
            height: 190,
            decoration: BoxDecoration(
              border: Border.all(
                color: Colors.white.withValues(alpha: .85),
                width: 2,
              ),
              borderRadius: BorderRadius.circular(20),
            ),
          ),
        ),
      ),
    );
  }
}
