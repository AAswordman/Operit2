// ignore_for_file: file_names
import 'dart:async';
import 'dart:typed_data';

import 'package:file_selector_platform_interface/file_selector_platform_interface.dart';
import 'package:flutter/material.dart';
import 'package:flutter_svg/flutter_svg.dart';
import 'package:mime/mime.dart';
import 'package:operit2/core/host/FileSaveService.dart';
import 'package:operit2/core/host/FileShareService.dart';
import 'package:operit2/l10n/AppLocalization.dart';

import 'MarkdownImagePreview.dart';

String _label(BuildContext context, String zh, String en, String fr) =>
    switch (Localizations.localeOf(context).languageCode) {
      'zh' => zh,
      'fr' => fr,
      _ => en,
    };

/// Only explicit presentation errors are safe to surface. VFS and host
/// exceptions may contain private device paths, members or response data.
class OutputFileException implements Exception {
  const OutputFileException(this.message);
  final String message;
}

/// Both actions use the same bytes as the preview. A dismissed destination
/// picker and a returned share sheet do not imply a successful delivery.
class OutputFileActions extends StatefulWidget {
  const OutputFileActions({
    super.key,
    required this.name,
    required this.mime,
    required this.read,
    this.enabled = true,
    this.color,
    this.onBusyChanged,
  });

  final String name;
  final String mime;
  final FutureOr<Uint8List> Function() read;
  final bool enabled;
  final Color? color;
  final ValueChanged<bool>? onBusyChanged;

  @override
  State<OutputFileActions> createState() => _OutputFileActionsState();
}

class _OutputFileActionsState extends State<OutputFileActions> {
  bool _busy = false;

  Future<void> _export({Rect? origin}) async {
    if (_busy || !widget.enabled) return;
    setState(() => _busy = true);
    widget.onBusyChanged?.call(true);
    final saving = origin == null;
    final l10n = context.l10n;
    final messenger = ScaffoldMessenger.of(context);
    try {
      final bytes = await widget.read();
      if (!mounted) return;
      if (origin != null) {
        await FileShareService.shareBytes(
          name: widget.name,
          mimeType: widget.mime,
          bytes: bytes,
          sharePositionOrigin: origin,
        );
        return;
      }
      final extension = extensionFromMime(widget.mime);
      final dot = widget.name.lastIndexOf('.');
      final suffix = dot > 0 ? widget.name.substring(dot + 1) : extension;
      final destination = await FileSaveService.saveBytes(
        bytes: bytes,
        name: widget.name,
        mimeType: widget.mime,
        acceptedTypeGroups: [
          XTypeGroup(
            label: widget.mime,
            extensions: suffix == null || suffix.isEmpty ? null : [suffix],
            mimeTypes: [widget.mime],
            uniformTypeIdentifiers: [
              switch (widget.mime) {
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
      if (destination == null || !mounted) return;
      final saved = _label(context, '文件已保存', 'File saved', 'Fichier enregistré');
      messenger.showSnackBar(SnackBar(content: Text('$saved · ${widget.name}')));
    } catch (error) {
      if (!mounted) return;
      final label = saving ? l10n.chatShareSaveFailed : l10n.chatShareFailed;
      final detail = switch (error) {
        OutputFileException(:final message) => message,
        UnimplementedError() || UnsupportedError() => saving
            ? _label(context, '当前设备不支持保存文件', 'File saving is unavailable',
                'Enregistrement indisponible')
            : _label(context, '当前设备不支持系统文件分享', 'System file sharing is unavailable',
                'Partage de fichiers indisponible'),
        _ => null,
      };
      messenger.showSnackBar(SnackBar(
        content: Text(detail == null ? label : '$label · $detail'),
      ));
    } finally {
      if (mounted) {
        setState(() => _busy = false);
        widget.onBusyChanged?.call(false);
      }
    }
  }

  @override
  Widget build(BuildContext context) {
    final enabled = widget.enabled && !_busy;
    return Row(
      mainAxisSize: MainAxisSize.min,
      children: [
        IconButton(
          color: widget.color,
          tooltip: context.l10n.chatShareSaveFile,
          onPressed: enabled ? () => _export() : null,
          icon: const Icon(Icons.save_alt_outlined),
        ),
        Builder(
          builder: (button) => IconButton(
            color: widget.color,
            tooltip: widget.mime.startsWith('image/')
                ? context.l10n.chatShareImage
                : _label(context, '分享文件', 'Share file', 'Partager le fichier'),
            onPressed: enabled
                ? () {
                    final box = button.findRenderObject()! as RenderBox;
                    _export(origin: box.localToGlobal(Offset.zero) & box.size);
                  }
                : null,
            icon: const Icon(Icons.share_outlined),
          ),
        ),
      ],
    );
  }
}

/// Read exactly once per preview, including rebuilds on rotation. Saving and
/// sharing consume that frozen image independently of the current browser tab.
Future<void> showOutputImagePreview(
  BuildContext context, {
  required FutureOr<Uint8List> Function() read,
  required String name,
  required String mime,
  required String title,
  Future<void> Function()? authorizeExport,
  Future<Uint8List> Function(Uint8List)? prepareDisplay,
}) {
  Future<({Uint8List original, Uint8List display})> load() async {
    final original = await read();
    final display = prepareDisplay == null ? original : await prepareDisplay(original);
    return (original: original, display: display);
  }

  late final request = load();
  return showDialog<void>(
    context: context,
    useSafeArea: false,
    builder: (context) {
      Widget failure(BuildContext context, Object error, StackTrace? stack) =>
          Text(
            _label(context, '无法解码图片', 'Cannot decode image', 'Image illisible'),
            style: const TextStyle(color: Colors.white),
          );
      return ScaffoldMessenger(
        child: Scaffold(
          backgroundColor: Colors.black,
          body: FutureBuilder<({Uint8List original, Uint8List display})>(
            future: request,
            builder: (context, snapshot) {
              final image = snapshot.data;
              final bytes = image?.display;
              final error = snapshot.error;
              final caption = _label(context, '图片读取失败', 'Image unavailable',
                  'Image indisponible');
              return MarkdownImagePreview(
                alt: title,
                actions: image == null ? null : OutputFileActions(
                  name: name,
                  mime: mime,
                  color: Colors.white,
                  read: () async {
                    await authorizeExport?.call();
                    return image.original;
                  },
                ),
                image: error != null
                    ? Text(
                        error is OutputFileException ? error.message : caption,
                        style: const TextStyle(color: Colors.white),
                      )
                    : bytes == null
                    ? const CircularProgressIndicator()
                    : mime == 'image/svg+xml'
                    ? SvgPicture(_PreviewSvgLoader(bytes), fit: BoxFit.contain, errorBuilder: failure)
                    : _OutputRaster(bytes: bytes, errorBuilder: failure),
              );
            },
          ),
        ),
      );
    },
  );
}

/// The shared SVG cache also keys on the original byte loader. Remove only
/// this entry when compilation settles, even if the dialog already closed.
class _PreviewSvgLoader extends SvgBytesLoader {
  const _PreviewSvgLoader(super.bytes);

  @override
  Future<ByteData> loadBytes(BuildContext? context) async {
    final key = cacheKey(context);
    try {
      return await super.loadBytes(context);
    } finally {
      svg.cache.evict(key);
    }
  }
}

/// MemoryImage's cache key itself holds the input bytes. Keep this bounded
/// decoded frame only while the owning preview is on screen.
class _OutputRaster extends StatefulWidget {
  const _OutputRaster({required this.bytes, required this.errorBuilder});
  final Uint8List bytes;
  final ImageErrorWidgetBuilder errorBuilder;

  @override
  State<_OutputRaster> createState() => _OutputRasterState();
}

class _OutputRasterState extends State<_OutputRaster> {
  late final _image = ResizeImage(
    MemoryImage(widget.bytes),
    width: 4096,
    height: 4096,
    policy: ResizeImagePolicy.fit,
  );

  @override
  void dispose() {
    unawaited(_image.evict());
    super.dispose();
  }

  @override
  Widget build(BuildContext context) =>
      Image(image: _image, fit: BoxFit.contain, errorBuilder: widget.errorBuilder);
}
