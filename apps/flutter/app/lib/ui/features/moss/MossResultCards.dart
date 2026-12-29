// ignore_for_file: file_names
import 'dart:async';
import 'dart:collection';
import 'dart:convert';
import 'dart:typed_data';

import 'package:file_selector_platform_interface/file_selector_platform_interface.dart'
    show XTypeGroup;
import 'package:flutter/material.dart';
import 'package:flutter/services.dart' show LogicalKeyboardKey;
import 'package:mime/mime.dart' show extensionFromMime;
import 'package:operit2/core/host/FileSaveService.dart';
import 'package:operit2/core/host/FileShareService.dart';
import 'package:html/parser.dart' as html;
import 'package:operit2/core/link/CoreLinkProtocol.dart';
import 'package:operit2/core/logging/ClientLogger.dart';
import 'package:operit2/core/proxy/generated/CoreProxyClients.g.dart';
import 'package:operit2/core/proxy/generated/CoreProxyModels.g.dart' as core;
import 'package:operit2/core/runtime/RuntimeFileBytes.dart';
import 'package:operit2/l10n/AppLocalization.dart';

import '../../common/device/DeviceSpaceState.dart';
import '../../common/markdown/EnhancedCodeBlock.dart';
import '../../common/markdown/MarkdownNodeGrouper.dart';
import '../../common/markdown/MarkdownSelectionArea.dart';
import '../../common/markdown/OutputFileActions.dart';
import '../../common/markdown/StreamMarkdownRenderer.dart';
import '../../common/markdown/StreamMarkdownRendererState.dart';
import '../packages/screens/ComposeDslImageSource.dart' show readImageDisplayBytes;
import 'MossArtifacts.dart';
import 'MossBrowser.dart';
import 'MossChrome.dart';
import 'MossConversation.dart';
import 'MossPress.dart';
import 'MossTimeline.dart';
import 'MossMemoryControls.dart';
import '../chat/components/workspace/file_preview/WorkspaceDocumentPreviewWidgets.dart';
import '../chat/components/workspace/file_preview/WorkspaceDocumentPreviewParsers.dart';
import '../chat/components/workspace/file_preview/WorkspaceMediaPreviewWidgets.dart';

export 'MossArtifacts.dart' show mossOutputPaths;
part 'MossDeliveries.dart';
part 'MossDeliveryCover.dart';
part 'MossFileViewer.dart';

String _label(BuildContext context, String zh, String en, String fr) =>
    switch (Localizations.localeOf(context).languageCode) {
      'zh' => zh,
      'fr' => fr,
      _ => en,
    };

/// Keep the canonical reply for copy and edit. Cards own structured media,
/// while older replies retain one thumbnail for each inline image.
core.ChatMessage mossDisplayResult(core.ChatMessage message) {
  if (message.contentStream != null || message.sender != 'ai') return message;
  final files = mossArtifactsForMessage(message).items;
  final browser = message.pluginExtensions['host.moss.browser'];
  final ordered = message.parts.toList()
    ..sort((a, b) => a.sequence.compareTo(b.sequence));
  final parts = mossOutputParts(
    ordered,
    structured: mossUsesArtifactReferences(message),
    cardFiles: {
      for (final file in files)
        if (file.artifactId != null ||
            file.image && browser is Map && file.path == browser['screenshot'])
          file.path,
    },
    shorten: {for (final file in files) file.path},
  );
  for (var i = 0; i < parts.length; i++) {
    if (!identical(ordered[i], parts[i])) {
      return mossMessageWithParts(message, parts);
    }
  }
  return message;
}

class MossResultCards extends StatelessWidget {
  const MossResultCards({
    super.key,
    required this.message,
    required this.clients,
    required this.split,
    required this.liveBrowser,
    this.compact = false,
  });
  final core.ChatMessage message;
  final GeneratedCoreProxyClients clients;
  final MarkdownContentSplitter? split;
  final bool liveBrowser;
  final bool compact;

  @override
  Widget build(BuildContext context) {
    final browser = message.pluginExtensions['host.moss.browser'];
    final artifacts = mossArtifactsForMessage(message);
    if (browser is! Map && artifacts.items.isEmpty && !artifacts.invalid) {
      return const SizedBox.shrink();
    }
    return Align(
      alignment: AlignmentDirectional.centerStart,
      child: ConstrainedBox(
        constraints: const BoxConstraints(maxWidth: 490),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            if (browser is Map &&
                browser['nodeId'] is String &&
                browser['windowId'] is String)
              _BrowserStrip(
                key: ValueKey((clients.bridge, browser['nodeId'], browser['windowId'])),
                clients: clients,
                node: browser['nodeId'] as String,
                tab: browser['windowId'] as String,
                title: browser['title'] is String
                    ? browser['title'] as String
                    : '',
                live: liveBrowser,
              ),
            if (artifacts.invalid)
              Text(
                _label(context, '产出引用无效，无法打开对应文件', 'Invalid file reference',
                    'Référence de fichier invalide'),
                style: TextStyle(color: Theme.of(context).colorScheme.error),
              ),
            for (final file in artifacts.items)
              _OutputStrip(
                at: message.timestamp,
                key: ValueKey((clients.bridge, file.worker, file.artifactId,
                    file.path, file.version, file.bytes, file.mime)),
                file: file,
                clients: clients,
                split: split,
                compact: compact,
              ),
          ],
        ),
      ),
    );
  }
}

/// The enclosing strip is keyed by bridge and worker. All visible sources
/// share the same device watch, independently of file access and routing.
class _SourceDevice extends StatefulWidget {
  const _SourceDevice({
    required this.space,
    required this.worker,
    this.compact = false,
  });

  final DeviceSpaceState space;
  final String worker;
  final bool compact;

  @override
  State<_SourceDevice> createState() => _SourceDeviceState();
}

class _SourceDeviceState extends State<_SourceDevice> {
  core.RuntimeDeviceSpaceSnapshot? _snapshot;
  String? _name;

  String get _shortId {
    final id = widget.worker.characters;
    return id.length <= 6 ? widget.worker : '…${id.takeLast(6)}';
  }

  @override
  void initState() {
    super.initState();
    widget.space
      ..addListener(_onSpaceChanged)
      ..attach();
    _onSpaceChanged();
  }

  @override
  void dispose() {
    widget.space
      ..removeListener(_onSpaceChanged)
      ..detach();
    super.dispose();
  }

  void _onSpaceChanged() {
    final snapshot = widget.space.snapshot;
    // Sync progress also notifies listeners without changing device names.
    if (snapshot == null || identical(snapshot, _snapshot)) return;
    final wasLocal = _snapshot?.topology.currentDeviceId == widget.worker;
    _snapshot = snapshot;
    final devices = snapshot.topology.devices;
    final device = devices
        .where((d) => d.deviceId == widget.worker)
        .singleOrNull;
    final name = device?.deviceName.trim();
    String? label;
    if (name != null && name.isNotEmpty && name != widget.worker) {
      final duplicate = devices.any(
        (d) => d.deviceId != widget.worker && d.deviceName.trim() == name,
      );
      label = duplicate ? '$name · $_shortId' : name;
    }
    final local = snapshot.topology.currentDeviceId == widget.worker;
    if (label != _name || (widget.compact && wasLocal != local)) {
      setState(() => _name = label);
    }
  }

  @override
  Widget build(BuildContext context) {
    final source = _label(context, '来源设备', 'Source device', 'Appareil source');
    final name = _name;
    return Tooltip(
      message: name == null
          ? '$source · ${widget.worker}'
          : '$source · $name\n${widget.worker}',
      child: Text(
        widget.compact
            ? (_snapshot?.topology.currentDeviceId == widget.worker
                  ? _label(context, '本机', 'This device', 'Cet appareil')
                  : name ?? _shortId)
            : '$source · ${name ?? _shortId}',
        maxLines: widget.compact
            ? 1
            : name == null
            ? null
            : 2,
        overflow: widget.compact || name != null ? TextOverflow.ellipsis : null,
        style: widget.compact
            ? TextStyle(fontSize: 12, color: MossChrome.of(context).muted)
            : Theme.of(context).textTheme.bodySmall,
      ),
    );
  }
}

String _fileDetail(BuildContext context, Object error) => switch (error) {
  OutputFileException(:final message) => message,
  CoreLinkError(isRoutePermissionDenied: true) =>
    _label(context, '来源设备未授权读取', 'File access denied by source',
        'Accès refusé par la source'),
  CoreLinkError(code: 'CORE_NODE_UNREACHABLE') =>
    _label(context, '暂时无法连接来源设备', 'Cannot reach the source device',
        'Appareil source inaccessible'),
  FormatException() => _label(context, '文件编码或内容格式无效', 'Invalid file content',
      'Contenu du fichier invalide'),
  _ => _label(context, '文件不可用，请检查来源设备和访问权限',
      'File unavailable. Check the source device and permissions.',
      'Fichier indisponible. Vérifiez la source et les autorisations.'),
};

/// Check exact membership before passing a source to the general VFS
/// router, which also accepts human-readable labels and node prefixes.
Future<({String viewer, _FileRoute route})> _fileRoute(
  BuildContext context,
  GeneratedCoreProxyClients clients,
  MossArtifact file, {
  String? viewer,
}) async {
  if (!context.mounted) throw const OutputFileException('Preview closed');
  final worker = file.worker;
  final topology = await clients.serverRuntimeRemoteLinkService.deviceSpaceTopology();
  if (!context.mounted) throw const OutputFileException('Preview closed');
  if (viewer != null && topology.currentDeviceId != viewer) {
    throw OutputFileException(_label(context, '身份已切换，请重新打开文件',
        'Identity changed. Reopen the file.', 'Identité modifiée. Rouvrez le fichier.'));
  }
  final current = topology.currentDeviceId;
  final target = worker ?? current;
  if (file.localOnly && target != current) {
    throw OutputFileException(_label(context, '该媒体仅保存在生成设备上',
        'Available on the generating device only', 'Disponible sur l’appareil source uniquement'));
  }
  final matches = topology.devices.where((node) => node.deviceId == target);
  if (matches.length != 1) {
    throw OutputFileException(_label(context, '无法确认来源设备的 Space 成员身份',
        'Source is not an exact Space member', 'Appareil source non identifié'));
  }
  final peer = matches.single;
  final capabilities = peer.currentIdentity?.capabilities;
  if (capabilities == null ||
      !(capabilities.contains('*') || capabilities.contains('runtime.execute'))) {
    throw const CoreLinkError(code: 'ROUTE_PERMISSION_DENIED', message: 'Access denied');
  }
  // Historical text can name a local file, but cannot authorize a peer read.
  if (target == current || file.artifactId == null) {
    return (viewer: current, route: _FileRoute.local);
  }
  return (viewer: current, route: peer.online ? _FileRoute.source : _FileRoute.offline);
}

Future<void> _checkExport(
  BuildContext context,
  GeneratedCoreProxyClients clients,
  MossArtifact file,
  String viewer,
) async {
  try {
    await _fileRoute(context, clients, file, viewer: viewer);
  } catch (error) {
    if (!context.mounted) throw const OutputFileException('Preview closed');
    throw OutputFileException(_fileDetail(context, error));
  }
}

class _OutputStrip extends StatefulWidget {
  const _OutputStrip({
    super.key,
    required this.file,
    required this.clients,
    required this.split,
    this.compact = false,
    this.at,
    this.library,
  });

  final MossArtifact file;
  final _CoverRequest? library;
  final int? at;
  final bool compact;
  final GeneratedCoreProxyClients clients;
  final MarkdownContentSplitter? split;

  @override
  State<_OutputStrip> createState() => _OutputStripState();
}

enum _FileState { ready, local, remote, verifiedCopy }

enum _FileRoute { local, offline, source }

class _OutputStripState extends State<_OutputStrip> {
  static final _generatedFile = RegExp(r'^generated-[0-9a-f]{32}\.(?:png|jpg|gif|webp|webm|mp4)$');
  Future<Uint8List>? _generated;
  late final Future<_Cover?>? _art = widget.library?.load(file, () => mounted);
  _FileState _state = _FileState.ready;
  String? _failure;
  bool _opening = false;
  bool _exporting = false;
  String? _copyViewer;
  bool _expanded = false;

  MossArtifact get file => widget.file;
  bool get _busy => _opening || _exporting;
  String get _title {
    if (_generatedFile.hasMatch(file.name)) {
      return file.image
          ? _label(context, '生成图片', 'Generated image', 'Image générée')
          : _label(context, '生成视频', 'Generated video', 'Vidéo générée');
    }
    if (file.name.startsWith('moss-browser-') && file.image) {
      return _label(context, '浏览器截图', 'Browser screenshot', 'Capture du navigateur');
    }
    return file.name;
  }
  bool get _html => file.mime == 'text/html';
  bool get _markdown => file.mime == 'text/markdown' ||
      file.mime == 'text/x-markdown' ||
      file.name.toLowerCase().endsWith('.md');
  bool get _text => _markdown || file.mime.startsWith('text/') ||
      const {'application/json', 'application/xml', 'application/yaml'}.contains(file.mime) ||
      const {'txt', 'log', 'csv', 'json', 'xml', 'yaml', 'yml'}
          .contains(file.name.split('.').last.toLowerCase());

  String _detail(Object error) => _fileDetail(context, error);

  // Keep the identity on this read, never in a mutable row-wide preview cache.
  Future<({Uint8List bytes, String viewer})> _readVerified({String? copyViewer}) async {
    final source = file;
    final copy = copyViewer != null;
    try {
      final access = await _fileRoute(context, widget.clients, file, viewer: copyViewer);
      if (!mounted) throw const OutputFileException('Preview closed');
      final route = access.route;
      if (route == _FileRoute.offline && !copy) {
        _copyViewer = access.viewer;
        throw OutputFileException(_label(context, '来源设备离线',
            'Source device offline', 'Appareil source hors ligne'));
      }
      if (copy && (route != _FileRoute.offline || source.version == null)) {
        throw OutputFileException(_label(context, '来源状态已变化，请重新打开文件',
            'Source status changed. Reopen the file.', 'Source modifiée. Rouvrez le fichier.'));
      }
      final bytes = await readRuntimeFileBytes(
        widget.clients,
        source.path,
        sourceNode: source.artifactId == null ? null : source.worker,
        localOnly: route != _FileRoute.source,
        preferLocal: copy,
      );
      if (!mounted) throw const OutputFileException('Preview closed');
      final current = await source.matchesVersion(bytes, active: () => mounted);
      if (!mounted) throw const OutputFileException('Preview closed');
      if (!current) {
        throw OutputFileException(bytes.length != source.bytes
            ? _label(context, '文件大小与交付版本不符',
                'File size differs from the delivered version',
                'La taille diffère de la version livrée')
            : _label(context, '文件内容与交付版本不符',
                'File content differs from the delivered version',
                'Le contenu diffère de la version livrée'));
      }
      // A slow remote read can outlive the active identity or a grant.
      await _checkExport(context, widget.clients, file, access.viewer);
      if (!mounted) throw const OutputFileException('Preview closed');
      setState(() {
        _failure = null;
        _copyViewer = null;
        _state = switch (route) {
          _FileRoute.source => _FileState.remote,
          _FileRoute.local => _FileState.local,
          _FileRoute.offline => _FileState.verifiedCopy,
        };
      });
      return (bytes: bytes, viewer: access.viewer);
    } catch (error) {
      if (!mounted) throw const OutputFileException('Preview closed');
      final detail = copy && error is! OutputFileException &&
              !(error is CoreLinkError && error.isRoutePermissionDenied)
          ? _label(context, '来源设备离线，本机副本暂不可用',
              'Source offline and local copy unavailable',
              'Source hors ligne et copie locale indisponible')
          : _detail(error);
      setState(() {
        _failure = detail;
        _state = _FileState.ready;
      });
      throw OutputFileException(detail);
    }
  }

  Future<void> _open({String? copyViewer}) async {
    if (_busy) return;
    final workspace = context.findAncestorStateOfType<_MossFileWorkspaceState>();
    final ticket = workspace?.beginOpen();
    setState(() {
      _opening = true;
      _failure = null;
      _copyViewer = null;
    });
    try {
      final (:bytes, :viewer) = await _readVerified(copyViewer: copyViewer);
      if (!mounted || workspace?.ticket != ticket ||
          ModalRoute.of(context)?.isCurrent == false) {
        return;
      }
      setState(() => _opening = false);
      await _openFile(bytes, viewer, workspace);
    } catch (error) {
      if (mounted) setState(() => _failure = _detail(error));
    } finally {
      if (mounted && _opening) setState(() => _opening = false);
    }
  }

  Future<void> _export({Rect? shareOrigin}) async {
    if (_busy) return;
    setState(() {
      _exporting = true;
      _failure = null;
      _copyViewer = null;
    });
    try {
      final result = await _readVerified();
      if (!mounted) return;
      if (shareOrigin != null) {
        await FileShareService.shareBytes(
          bytes: result.bytes,
          name: file.name,
          mimeType: file.mime,
          sharePositionOrigin: shareOrigin,
        );
        return;
      }
      final dot = file.name.lastIndexOf('.');
      final suffix = dot > 0 ? file.name.substring(dot + 1) : extensionFromMime(file.mime);
      final destination = await FileSaveService.saveBytes(
        bytes: result.bytes,
        name: file.name,
        mimeType: file.mime,
        acceptedTypeGroups: [
          XTypeGroup(
            label: file.mime,
            extensions: suffix == null || suffix.isEmpty ? null : [suffix],
            mimeTypes: [file.mime],
            uniformTypeIdentifiers: [
              switch (file.mime) {
                'image/jpeg' => 'public.jpeg',
                'image/png' => 'public.png',
                'text/html' => 'public.html',
                'text/markdown' => 'net.daringfireball.markdown',
                _ => 'public.data',
              },
            ],
          ),
        ],
      );
      if (!mounted || destination == null) return;
      final saved = _label(context, '文件已保存', 'File saved', 'Fichier enregistré');
      ScaffoldMessenger.of(context).showSnackBar(
        SnackBar(content: Text('$saved · ${file.name}')),
      );
    } on OutputFileException {
      // The row already displays the verified read failure.
    } catch (error) {
      if (!mounted) return;
      final saving = shareOrigin == null;
      final label = saving ? context.l10n.chatShareSaveFailed : context.l10n.chatShareFailed;
      final unsupported = error is UnimplementedError || error is UnsupportedError;
      final detail = saving
          ? _label(context, '当前设备不支持保存文件', 'File saving is unavailable',
              'Enregistrement indisponible')
          : _label(context, '当前设备不支持系统文件分享', 'System file sharing is unavailable',
              'Partage de fichiers indisponible');
      ScaffoldMessenger.of(context).showSnackBar(
        SnackBar(content: Text(unsupported ? '$label · $detail' : label)),
      );
    } finally {
      if (mounted) setState(() => _exporting = false);
    }
  }

  String get _status => switch (_state) {
    _FileState.ready => file.artifactId == null
        ? _label(context, '仅本机文件', 'Local file only', 'Fichier local uniquement')
        : _label(context, '点击预览', 'Tap to preview', 'Appuyer pour prévisualiser'),
    _FileState.local => _label(context, '已读取本机文件', 'Opened local file', 'Fichier local ouvert'),
    _FileState.remote => _label(context, '已从来源设备读取', 'Opened from source', 'Ouvert depuis la source'),
    _FileState.verifiedCopy => _label(context, '来源离线 · 已验证本机副本',
        'Source offline · Verified local copy', 'Source hors ligne · Copie locale vérifiée'),
  };

  Widget _chatCard(BuildContext context) {
    final palette = MossChrome.of(context);
    final bytes = file.bytes;
    final size = bytes == null
        ? file.mime
        : bytes < 1024
        ? '$bytes B'
        : bytes < 1024 * 1024
        ? '${(bytes / 1024).ceil()} KB'
        : '${(bytes / (1024 * 1024)).toStringAsFixed(1)} MB';
    final more = _label(
      context,
      '文件详情与分享',
      'File details and sharing',
      'Détails et partage',
    );
    return Align(
      alignment: AlignmentDirectional.centerStart,
      child: ConstrainedBox(
        constraints: const BoxConstraints(maxWidth: 374),
        child: Padding(
          padding: const EdgeInsets.only(top: 8),
          child: DecoratedBox(
            decoration: BoxDecoration(
              borderRadius: BorderRadius.circular(18),
              color: palette.file,
              border: Border.all(color: palette.edge),
            ),
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: [
                if (_generatedFile.hasMatch(file.name)) _generatedPreview(),
                Row(
                  children: [
                    Expanded(
                      child: MossPress(
                        key: const ValueKey('moss-delivery-open'),
                        onTap: _busy ? null : () => _open(),
                        child: Padding(
                          padding: const EdgeInsetsDirectional.fromSTEB(
                            13,
                            13,
                            0,
                            13,
                          ),
                          child: Row(
                            children: [
                              DecoratedBox(
                                decoration: BoxDecoration(
                                  color: palette.selected,
                                  borderRadius: BorderRadius.circular(12),
                                ),
                                child: SizedBox(
                                  width: 40,
                                  height: 44,
                                  child: Icon(
                                    _html
                                        ? Icons.language_rounded
                                        : file.image
                                        ? Icons.image_outlined
                                        : Icons.description_outlined,
                                    size: 22,
                                    color: palette.accent,
                                  ),
                                ),
                              ),
                              const SizedBox(width: 12),
                              Expanded(
                                child: Column(
                                  crossAxisAlignment: CrossAxisAlignment.start,
                                  children: [
                                    Text(
                                      _title,
                                      maxLines: 1,
                                      overflow: TextOverflow.ellipsis,
                                      style: TextStyle(
                                        fontSize: 14,
                                        fontWeight: FontWeight.w600,
                                        color: palette.ink,
                                      ),
                                    ),
                                    const SizedBox(height: 3),
                                    Row(
                                      children: [
                                        Flexible(
                                          flex: 2,
                                          child: Text(
                                            size,
                                            maxLines: 1,
                                            overflow: TextOverflow.ellipsis,
                                            style: TextStyle(
                                              fontSize: 12,
                                              color: palette.muted,
                                            ),
                                          ),
                                        ),
                                        if (file.worker
                                            case final String worker) ...[
                                          Text(
                                            '  ·  ',
                                            style: TextStyle(
                                              color: palette.muted,
                                            ),
                                          ),
                                          Flexible(
                                            flex: 3,
                                            child: _SourceDevice(
                                              space: DeviceSpaceState.of(
                                                widget.clients,
                                              ),
                                              worker: worker,
                                              compact: true,
                                            ),
                                          ),
                                        ],
                                      ],
                                    ),
                                  ],
                                ),
                              ),
                            ],
                          ),
                        ),
                      ),
                    ),
                    Tooltip(
                      message: more,
                      child: MossPress(
                        key: const ValueKey('moss-delivery-actions'),
                        selected: _expanded,
                        onTap: _busy
                            ? null
                            : () => setState(() => _expanded = !_expanded),
                        child: Center(
                          child: _busy
                              ? const SizedBox.square(
                                  dimension: 16,
                                  child: CircularProgressIndicator(
                                    strokeWidth: 2,
                                  ),
                                )
                              : Icon(
                                  _expanded
                                      ? Icons.expand_less
                                      : Icons.chevron_right_rounded,
                                  color: palette.muted,
                                  size: 19,
                                ),
                        ),
                      ),
                    ),
                  ],
                ),
                if (_expanded || _failure != null) ...[
                  if (file.version case final String hash when _expanded)
                    Padding(
                      padding: const EdgeInsets.symmetric(horizontal: 14),
                      child: Text(
                        '${file.mime} · ${hash.substring(0, 8)}',
                        style: TextStyle(fontSize: 12, color: palette.muted),
                      ),
                    ),
                  ..._actions(context),
                ],
              ],
            ),
          ),
        ),
      ),
    );
  }

  Widget _generatedPreview() {
    _generated ??= _readVerified().then((value) => value.bytes);
    return ClipRRect(
      borderRadius: const BorderRadius.vertical(top: Radius.circular(18)),
      child: FutureBuilder<Uint8List>(
        future: _generated,
        builder: (context, snapshot) {
          if (snapshot.hasError) return const SizedBox.shrink();
          final bytes = snapshot.data;
          if (bytes == null) {
            return AspectRatio(
              aspectRatio: 16 / 9,
              child: ColoredBox(color: MossChrome.of(context).selected),
            );
          }
          if (file.image) {
            return MossPress(
              onTap: _busy ? null : () => _open(),
              child: ConstrainedBox(
                constraints: const BoxConstraints(maxHeight: 380),
                child: Image.memory(bytes, fit: BoxFit.contain, cacheWidth: 1024,
                    errorBuilder: (_, _, _) => const SizedBox.shrink()),
              ),
            );
          }
          return ConstrainedBox(
            constraints: const BoxConstraints(maxHeight: 380),
            child: WorkspaceVideoPreview(uri: Uri.dataFromBytes(bytes, mimeType: file.mime)),
          );
        },
      ),
    );
  }

  @override
  Widget build(BuildContext context) {
    if (widget.library != null) return _libraryCard();
    if (widget.compact && file.artifactId != null) return _chatCard(context);
    final theme = Theme.of(context);
    final colors = theme.colorScheme;
    final versionLabel = _label(context, '版本', 'Version', 'Version');
    final metadata = [
      file.mime,
      if (file.bytes != null) '${file.bytes} B',
    ].join(' · ');
    return Card(
      color: colors.surfaceContainerHigh,
      elevation: 0,
      clipBehavior: Clip.antiAlias,
      margin: const EdgeInsets.only(top: 8),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          InkWell(
            onTap: _busy ? null : () => _open(),
            child: Padding(
              padding: const EdgeInsetsDirectional.fromSTEB(14, 12, 12, 4),
              child: Row(
                children: [
                  Icon(
                    _html ? Icons.web_outlined
                        : file.image ? Icons.image_outlined : Icons.description_outlined,
                    color: colors.primary,
                  ),
                  const SizedBox(width: 10),
                  Expanded(
                    child: Column(
                      crossAxisAlignment: CrossAxisAlignment.start,
                      children: [
                        Tooltip(
                          message: file.path,
                          child: Text(_title, maxLines: 2, overflow: TextOverflow.ellipsis,
                              style: theme.textTheme.titleSmall),
                        ),
                        Wrap(
                          spacing: 10,
                          children: [
                            Tooltip(
                              message: metadata,
                              child: Text(
                                metadata,
                                maxLines: 1,
                                overflow: TextOverflow.ellipsis,
                                style: theme.textTheme.bodySmall,
                              ),
                            ),
                            if (file.version case final String version)
                              Tooltip(
                                message: '$versionLabel $version',
                                child: Text(
                                  '$versionLabel ${version.substring(0, 8)}',
                                  style: theme.textTheme.bodySmall,
                                ),
                              )
                            else
                              Text(
                                _label(
                                  context,
                                  '历史文件 · 无版本记录',
                                  'Historical file · No version recorded',
                                  'Fichier historique · Version inconnue',
                                ),
                                style: theme.textTheme.bodySmall,
                              ),
                          ],
                        ),
                        if (file.worker case final String worker)
                          _SourceDevice(
                            space: DeviceSpaceState.of(widget.clients),
                            worker: worker,
                          )
                        else
                          Text(
                            _label(
                              context,
                              '来源未记录 · 仅本机副本',
                              'Source unknown · Local copy only',
                              'Source inconnue · Copie locale',
                            ),
                            style: theme.textTheme.bodySmall,
                          ),
                      ],
                    ),
                  ),
                  if (_busy)
                    const SizedBox.square(
                      dimension: 18,
                      child: CircularProgressIndicator(strokeWidth: 2),
                    )
                  else
                    Icon(Icons.open_in_new, size: 18, semanticLabel: context.l10n.openFile),
                ],
              ),
            ),
          ),
          ..._actions(context),
        ],
      ),
    );
  }

  List<Widget> _actions(BuildContext context) {
    final theme = Theme.of(context);
    final colors = theme.colorScheme;
    return [
      if (_failure != null)
        Padding(
          padding: const EdgeInsets.symmetric(horizontal: 14, vertical: 4),
          child: Text(
            _failure!,
            style: theme.textTheme.bodySmall?.copyWith(color: colors.error),
          ),
        ),
      if (_copyViewer case final String viewer)
        TextButton.icon(
          icon: const Icon(Icons.offline_pin_outlined),
          label: Text(
            _label(
              context,
              '验证并打开本机副本',
              'Verify and open local copy',
              'Vérifier et ouvrir la copie locale',
            ),
          ),
          onPressed: _busy ? null : () => _open(copyViewer: viewer),
        ),
      Padding(
        padding: const EdgeInsetsDirectional.only(start: 14, end: 4),
        child: Wrap(
          alignment: WrapAlignment.spaceBetween,
          crossAxisAlignment: WrapCrossAlignment.center,
          children: [
            if (_failure == null)
              Text(_status, style: theme.textTheme.bodySmall),
            Wrap(
              crossAxisAlignment: WrapCrossAlignment.center,
              children: [
                Tooltip(
                  message: context.l10n.chatShareSaveFile,
                  child: TextButton.icon(
                    onPressed: _busy ? null : () => _export(),
                    icon: const Icon(Icons.download_outlined),
                    label: Text(
                      _label(context, '下载', 'Download', 'Télécharger'),
                    ),
                  ),
                ),
                Builder(
                  builder: (button) => IconButton(
                    tooltip: file.image
                        ? context.l10n.chatShareImage
                        : _label(
                            context,
                            '分享文件',
                            'Share file',
                            'Partager le fichier',
                          ),
                    onPressed: _busy
                        ? null
                        : () {
                            final box = button.findRenderObject()! as RenderBox;
                            _export(
                              shareOrigin:
                                  box.localToGlobal(Offset.zero) & box.size,
                            );
                          },
                    icon: const Icon(Icons.share_outlined),
                  ),
                ),
              ],
            ),
          ],
        ),
      ),
    ];
  }
}

/// Reports are inert documents. A worker cannot cause navigation, submit a
/// form or request another local or network resource just by opening one.
String mossOfflineHtml(String body) {
  final document = html.parse(body);
  const blocked = {
    'base', 'link', 'meta', 'script', 'iframe', 'frame', 'frameset', 'object',
    'embed', 'applet', 'portal', 'template', 'noscript', 'foreignobject',
    'input', 'button', 'textarea', 'select', 'audio', 'video', 'source',
    'animate', 'animatetransform', 'set',
  };
  for (final element in document.querySelectorAll('*')) {
    final tag = element.localName?.toLowerCase();
    if (blocked.contains(tag)) {
      element.remove();
      continue;
    }
    element.attributes.removeWhere((key, value) {
      if (key is! String) return true;
      final attribute = key.toLowerCase();
      if (attribute == 'src') {
        return tag != 'img' ||
            !RegExp(r'^data:image/(?:png|jpeg|gif|webp);base64,', caseSensitive: false)
                .hasMatch(value);
      }
      return attribute.startsWith('on') ||
          const {'href', 'srcset', 'action', 'formaction', 'poster', 'ping',
            'background', 'srcdoc', 'manifest', 'target', 'autofocus'}.contains(attribute);
    });
  }
  final policy = document.createElement('meta')
    ..attributes['http-equiv'] = 'Content-Security-Policy'
    ..attributes['content'] = "default-src 'none'; img-src data:; style-src 'unsafe-inline'; "
        "base-uri 'none'; form-action 'none'";
  document.head!.nodes.insert(0, policy);
  return '<!doctype html>${document.documentElement!.outerHtml}';
}

/// Keep document nodes local to this reader. The chat Markdown renderer
/// otherwise keeps entire static messages in its process-wide cache.
class _ReportPreview extends StatefulWidget {
  const _ReportPreview({
    required this.bytes,
    required this.html,
    required this.split,
  });

  final Uint8List bytes;
  final bool html;
  final MarkdownContentSplitter? split;

  @override
  State<_ReportPreview> createState() => _ReportPreviewState();
}

class _ReportPreviewState extends State<_ReportPreview> {
  // Large text is paged in UTF-8 chunks. The original verified bytes remain
  // available to the user's export actions without a second full text copy.
  static const _pageSize = 128 * 1024;
  static const _richLimit = 1024 * 1024;
  late final _preview = _prepare();
  int _page = 0;

  int _boundary(int position) {
    final bytes = widget.bytes;
    if (position >= bytes.length) return bytes.length;
    while (position > 0 && (bytes[position] & 0xc0) == 0x80) {
      position--;
    }
    return position;
  }

  Future<Widget> _prepare() async {
    final text = utf8.decode(widget.bytes);
    if (widget.html) return HtmlPreviewRenderer(code: mossOfflineHtml(text));
    final split = widget.split;
    if (split == null) {
      return SingleChildScrollView(
        primary: false,
        padding: const EdgeInsets.only(top: 10, bottom: 36),
        child: SelectableText(text),
      );
    }
    final nodes = markdownNodesFromEvents(await split(text));
    return MarkdownSelectionArea(
      child: ListView.builder(
        primary: false,
        padding: const EdgeInsets.only(bottom: 42),
        itemCount: nodes.length,
        itemBuilder: (context, index) {
          final node = nodes[index];
          // These node kinds can start an image, embedded view or XML tool
          // renderer. Only the separately delivered references may open files.
          if (const {
            MarkdownNodeType.image,
            MarkdownNodeType.xmlBlock,
            MarkdownNodeType.codeBlock,
            MarkdownNodeType.blockQuote,
          }.contains(node.type)) {
            return Padding(
              padding: const EdgeInsets.symmetric(vertical: 6),
              child: Text(node.content),
            );
          }
          return CanvasMarkdownNodeRenderer(
            nodeKey: 'output-${identityHashCode(widget.bytes)}-$index',
            node: node,
            textColor: Theme.of(context).colorScheme.onSurface,
            backgroundColor: Colors.transparent,
            isLastNode: index == nodes.length - 1,
            splitMarkdownContent: split,
            onLinkClick: (_) => ScaffoldMessenger.of(context).showSnackBar(
              SnackBar(content: Text(_label(context, '预览中的链接已停用',
                  'Links are disabled in previews', 'Liens désactivés dans l’aperçu'))),
            ),
          );
        },
      ),
    );
  }

  @override
  Widget build(BuildContext context) {
    Widget failure() => Center(child: Text(_label(context,
        '无法预览文件内容', 'Cannot preview this content', 'Aperçu indisponible')));
    if (widget.bytes.length > _richLimit) {
      final count = (widget.bytes.length + _pageSize - 1) ~/ _pageSize;
      final start = _boundary(_page * _pageSize);
      final end = _boundary((_page + 1) * _pageSize);
      String text;
      try {
        text = utf8.decode(Uint8List.sublistView(widget.bytes, start, end));
      } on FormatException {
        return failure();
      }
      return Column(children: [
        Row(children: [
          IconButton(
            tooltip: MaterialLocalizations.of(context).previousPageTooltip,
            onPressed: _page == 0 ? null : () => setState(() => _page--),
            icon: const Icon(Icons.chevron_left),
          ),
          Expanded(child: Text(
            '${_label(context, '大文件 · 文本分页', 'Large file · Text pages', 'Fichier volumineux · Texte')} '
            '${_page + 1}/$count',
            textAlign: TextAlign.center,
          )),
          IconButton(
            tooltip: MaterialLocalizations.of(context).nextPageTooltip,
            onPressed: _page + 1 >= count ? null : () => setState(() => _page++),
            icon: const Icon(Icons.chevron_right),
          ),
        ]),
        Expanded(child: SingleChildScrollView(
          key: ValueKey(_page),
          primary: false,
          padding: const EdgeInsets.only(top: 10, bottom: 36),
          child: SelectableText(text),
        )),
      ]);
    }
    return FutureBuilder<Widget>(
      future: _preview,
      builder: (context, snapshot) {
        if (snapshot.hasError) return failure();
        if (!snapshot.hasData) return const Center(child: CircularProgressIndicator());
        return snapshot.requireData;
      },
    );
  }
}

/// A running worker can publish its tab before sending the final answer.
class MossActiveBrowser extends StatefulWidget {
  const MossActiveBrowser({super.key, required this.clients});
  final GeneratedCoreProxyClients clients;

  @override
  State<MossActiveBrowser> createState() => _MossActiveBrowserState();
}

class _MossActiveBrowserState extends State<MossActiveBrowser> {
  Timer? _timer;
  String? _local;
  Map? _active;
  bool _enabled = false;
  bool _busy = false;
  bool _expanded = false;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    _enabled =
        TickerMode.valuesOf(context).enabled &&
        ModalRoute.of(context)?.isCurrent != false;
    _timer?.cancel();
    if (_enabled && !_busy) _timer = Timer(Duration.zero, _load);
  }

  Future<void> _load() async {
    if (!mounted || !_enabled || _busy) return;
    _busy = true;
    try {
      if (WidgetsBinding.instance.lifecycleState != AppLifecycleState.resumed) {
        return;
      }
      final local = _local ??= await widget.clients.serverCoreNodeRouter
          .localNodeId();
      final response = await widget.clients.chatRuntimeHolderMain
          .manageMossSchedules(
            targetNodeId: local,
            command: const {'kind': 'active_browser'},
          );
      final tab = response is Map ? response['browser'] : null;
      final next =
          tab is Map && tab['nodeId'] is String && tab['windowId'] is String
          ? tab
          : null;
      if (mounted &&
          (_active?['nodeId'] != next?['nodeId'] ||
              _active?['windowId'] != next?['windowId'] ||
              _active?['title'] != next?['title'])) {
        setState(() {
          if (_active?['windowId'] != next?['windowId']) _expanded = false;
          _active = next;
        });
      }
    } catch (_) {
      if (mounted && _active != null) setState(() => _active = null);
    } finally {
      _busy = false;
      if (mounted && _enabled) {
        _timer = Timer(const Duration(seconds: 3), _load);
      }
    }
  }

  @override
  void dispose() {
    _timer?.cancel();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final tab = _active;
    if (tab == null) return const SizedBox.shrink();
    final title = tab['title'];
    final page = title is String && title.isNotEmpty ? title : 'Chrome';
    final compact =
        MediaQuery.sizeOf(context).height -
            MediaQuery.viewInsetsOf(context).bottom <=
        560;
    final preview = _BrowserStrip(
      key: ValueKey((tab['nodeId'], tab['windowId'])),
      node: tab['nodeId'] as String,
      tab: tab['windowId'] as String,
      clients: widget.clients,
      title: page,
      live: true,
    );
    return ConstrainedBox(
      constraints: const BoxConstraints(maxWidth: 420),
      child: Padding(
        padding: const EdgeInsets.symmetric(horizontal: 12),
        child: Column(
          mainAxisSize: MainAxisSize.min,
          children: [
            ListTile(
              dense: true,
              visualDensity: VisualDensity.compact,
              leading: Icon(
                Icons.language,
                color: Theme.of(context).colorScheme.primary,
              ),
              title: Text(page, overflow: TextOverflow.ellipsis, maxLines: 1),
              trailing: Icon(
                compact
                    ? Icons.open_in_full
                    : _expanded
                    ? Icons.expand_more
                    : Icons.expand_less,
              ),
              onTap: () {
                if (compact) {
                  showDialog<void>(
                    context: context,
                    builder: (context) => Dialog(
                      child: SingleChildScrollView(
                        child: SizedBox(width: 420, child: preview),
                      ),
                    ),
                  );
                  return;
                }
                setState(() => _expanded = !_expanded);
              },
            ),
            if (_expanded && !compact) preview,
          ],
        ),
      ),
    );
  }
}

class _BrowserStrip extends StatefulWidget {
  const _BrowserStrip({
    super.key,
    required this.clients,
    required this.node,
    required this.tab,
    required this.title,
    required this.live,
  });
  final GeneratedCoreProxyClients clients;
  final String node, tab, title;
  final bool live;
  @override
  State<_BrowserStrip> createState() => _BrowserStripState();
}

enum _PreviewStatus {
  loading,
  live,
  waiting,
  busy,
  offline,
  closed,
  denied,
  captureFailed;

  bool get ended => this == closed || this == denied || this == captureFailed;
}

class _BrowserStripState extends State<_BrowserStrip>
    with WidgetsBindingObserver {
  final frame = ValueNotifier<Uint8List?>(null);
  final status = ValueNotifier(_PreviewStatus.loading);
  MossCaptureFailure? captureFailure;
  Timer? timer;
  bool enabled = false, fetching = false, expanded = false;
  ModalRoute<Object?>? route;
  bool visible = true;

  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addObserver(this);
    enabled = widget.live;
    WidgetsBinding.instance.addPostFrameCallback((_) => _refresh());
  }

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    route = ModalRoute.of(context);
    visible = TickerMode.valuesOf(context).enabled;
  }

  @override
  void didUpdateWidget(_BrowserStrip oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.live != widget.live) {
      enabled = widget.live;
      timer?.cancel();
      if (!enabled) _setFrame(null);
      if (enabled) {
        WidgetsBinding.instance.addPostFrameCallback((_) {
          if (!mounted || !enabled) return;
          status.value = _PreviewStatus.loading;
          unawaited(_refresh());
        });
      }
    }
  }

  @override
  void didChangeAppLifecycleState(AppLifecycleState state) {
    if (state == AppLifecycleState.resumed) unawaited(_refresh());
  }

  bool get _visible {
    if (WidgetsBinding.instance.lifecycleState != AppLifecycleState.resumed) {
      return false;
    }
    if (expanded) return true;
    if (!visible || route?.isCurrent == false) return false;
    final box = context.findRenderObject();
    if (box is! RenderBox || !box.attached || !box.hasSize) return false;
    final view = View.of(context);
    return (box.localToGlobal(Offset.zero) & box.size).overlaps(
      Offset.zero & (view.physicalSize / view.devicePixelRatio),
    );
  }

  // The decoded frame cache keys include the original bytes. Keep only
  // the currently displayed frame, including during a transient timeout.
  void _setFrame(Uint8List? next) {
    final previous = frame.value;
    if (identical(previous, next)) return;
    frame.value = next;
    if (previous != null) unawaited(MemoryImage(previous).evict());
  }

  Future<void> _refresh() async {
    if (!mounted || !enabled || fetching || status.value.ended) {
      return;
    }
    timer?.cancel();
    if (_visible) {
      fetching = true;
      try {
        final next = await widget.clients.servicesRuntimeDeviceSurfaceService
            .captureDeviceFrame(
              targetNodeId: widget.node,
              windowId: 'moss-tab:${widget.tab}',
              maxWidth: 768,
              quality: 66,
            );
        if (mounted && enabled) {
          if (next.width <= 0 || next.height <= 0 || next.data.isEmpty) {
            throw const FormatException('Invalid browser preview frame');
          }
          _setFrame(next.data);
          status.value = _PreviewStatus.live;
        }
      } catch (error) {
        if (mounted && enabled) {
          captureFailure = MossCaptureFailure.parse(
            error is CoreLinkError ? error.message : error.toString(),
          );
          final next = switch (error) {
            CoreLinkError(isRoutePermissionDenied: true) => _PreviewStatus.denied,
            CoreLinkError(code: 'CORE_NODE_UNREACHABLE') =>
              _PreviewStatus.offline,
            CoreLinkError(message: 'MOSS_BROWSER_TAB_CLOSED') =>
              _PreviewStatus.closed,
            CoreLinkError(message: 'MOSS_BROWSER_PREVIEW_BUSY') =>
              _PreviewStatus.busy,
            _ when captureFailure != null => _PreviewStatus.captureFailed,
            _ => _PreviewStatus.waiting,
          };
          if (ClientLogger.isInitialized &&
              next != _PreviewStatus.busy &&
              status.value != next) {
            ClientLogger.w(
              'MOSS preview frame unavailable',
              tag: 'MossBrowser',
              error: error,
            );
          }
          status.value = next;
          if (next.ended) _setFrame(null);
        }
      } finally {
        fetching = false;
      }
    }
    if (mounted && enabled && !status.value.ended) {
      final interval = switch (status.value) {
        _PreviewStatus.waiting || _PreviewStatus.busy =>
          const Duration(seconds: 3),
        _PreviewStatus.offline => const Duration(seconds: 5),
        _ => const Duration(milliseconds: 850),
      };
      timer = Timer(interval, _refresh);
    }
  }

  Future<void> _expand() async {
    if (expanded) return;
    expanded = true;
    final resumeAfterClose = enabled;
    if (!enabled || status.value.ended) {
      setState(() => enabled = true);
      status.value = _PreviewStatus.loading;
    }
    unawaited(_refresh());
    try {
      await showDialog<void>(
        context: context,
        builder: (context) => Dialog.fullscreen(
          child: Scaffold(
            appBar: AppBar(
              leading: const CloseButton(),
              title: Text(widget.title.isEmpty ? 'Chrome' : widget.title),
              actions: [
                ValueListenableBuilder<Uint8List?>(
                  valueListenable: frame,
                  builder: (context, bytes, _) => IconButton(
                    tooltip: _label(context, '查看当前帧并保存或分享',
                        'Save or share this frame', 'Enregistrer ou partager cette image'),
                    icon: const Icon(Icons.photo_camera_outlined),
                    onPressed: bytes == null ? null : () => showBrowserScreenshot(context, bytes),
                  ),
                ),
              ],
            ),
            body: SafeArea(
              child: InteractiveViewer(
                maxScale: 6,
                child: Center(child: _picture(showStatus: true)),
              ),
            ),
          ),
        ),
      );
    } finally {
      expanded = false;
      if (mounted && !resumeAfterClose) {
        timer?.cancel();
        _setFrame(null);
        setState(() => enabled = false);
      }
    }
  }

  String _statusText(BuildContext context, _PreviewStatus value) => switch (value) {
    _PreviewStatus.loading =>
      _label(context, '正在获取画面…', 'Loading preview…', 'Aperçu en cours…'),
    _PreviewStatus.live =>
      _label(context, '浏览器 · 实时预览', 'Browser · Live preview', 'Navigateur · En direct'),
    _PreviewStatus.waiting =>
      _label(context, '暂未收到画面，正在重试', 'Frame unavailable · Retrying', 'Image indisponible · Nouvel essai'),
    _PreviewStatus.busy =>
      _label(context, '浏览器忙，等待下一帧', 'Browser busy · Waiting for frame', 'Navigateur occupé · En attente'),
    _PreviewStatus.offline =>
      _label(context, '设备离线，等待重连', 'Device offline · Reconnecting', 'Appareil hors ligne · Reconnexion'),
    _PreviewStatus.closed => widget.tab.startsWith('shared-')
      ? _label(context, 'Chrome 共享已结束', 'Chrome sharing ended', 'Partage Chrome terminé')
      : _label(context, '标签页已关闭', 'Tab closed', 'Onglet fermé'),
    _PreviewStatus.denied =>
      _label(context, '设备未授权预览', 'Preview permission denied', 'Aperçu non autorisé'),
    _PreviewStatus.captureFailed => captureFailure!.describe(context),
  };

  Widget _picture({bool showStatus = false}) => ValueListenableBuilder<_PreviewStatus>(
    valueListenable: status,
    builder: (context, value, _) => ValueListenableBuilder<Uint8List?>(
      valueListenable: frame,
      builder: (context, bytes, _) {
        if (value == _PreviewStatus.denied || bytes == null) {
          return Center(child: Text(_statusText(context, value)));
        }
        final image = Image.memory(
          bytes,
          fit: BoxFit.contain,
          gaplessPlayback: true,
        );
        if (!showStatus || value == _PreviewStatus.live) return image;
        return Stack(
          children: [
            image,
            Positioned(
              left: 0,
              right: 0,
              bottom: 0,
              child: ColoredBox(
                color: Theme.of(context).colorScheme.surfaceContainerHigh,
                child: Padding(
                  padding: const EdgeInsets.all(8),
                  child: Text(
                    _statusText(context, value),
                    textAlign: TextAlign.center,
                  ),
                ),
              ),
            ),
          ],
        );
      },
    ),
  );

  @override
  void dispose() {
    timer?.cancel();
    WidgetsBinding.instance.removeObserver(this);
    final last = frame.value;
    if (last != null) unawaited(MemoryImage(last).evict());
    status.dispose();
    frame.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final colors = Theme.of(context).colorScheme;
    return Card(
      elevation: 0,
      color: colors.surfaceContainerHigh,
      clipBehavior: Clip.antiAlias,
      margin: const EdgeInsets.only(top: 8),
      child: Column(
        mainAxisSize: MainAxisSize.min,
        children: [
          ListTile(
            leading: Icon(Icons.language, color: colors.primary),
            title: Text(
              widget.title.isEmpty ? 'Chrome' : widget.title,
              maxLines: 1,
              overflow: TextOverflow.ellipsis,
            ),
            subtitle: ValueListenableBuilder<_PreviewStatus>(
              valueListenable: status,
              builder: (context, value, _) => Text(
                enabled
                    ? _statusText(context, value)
                    : _label(context, '浏览器 · 点击查看', 'Browser · Open preview', 'Navigateur · Aperçu'),
              ),
            ),
            onTap: _expand,
            trailing: ValueListenableBuilder<_PreviewStatus>(
              valueListenable: status,
              builder: (context, value, _) {
                final paused = !enabled || value.ended;
                return IconButton(
                  tooltip: paused
                      ? context.l10n.retry
                      : _label(context, '暂停预览', 'Pause preview', 'Pause'),
                  icon: Icon(
                    paused ? Icons.play_circle_outline : Icons.pause_circle_outline,
                  ),
                  onPressed: () {
                    setState(() => enabled = paused);
                    if (enabled) {
                      status.value = _PreviewStatus.loading;
                      unawaited(_refresh());
                    } else {
                      timer?.cancel();
                      _setFrame(null);
                    }
                  },
                );
              },
            ),
          ),
          if (enabled)
            ValueListenableBuilder<_PreviewStatus>(
              valueListenable: status,
              // The subtitle already reports a pending first frame. Waiting on
              // a remote tab should not animate or reserve an empty surface.
              builder: (context, value, _) => value.ended || value == _PreviewStatus.loading
                  ? const SizedBox.shrink()
                  : InkWell(
                      onTap: _expand,
                      child: AspectRatio(aspectRatio: 16 / 9, child: _picture()),
                    ),
            ),
        ],
      ),
    );
  }
}
