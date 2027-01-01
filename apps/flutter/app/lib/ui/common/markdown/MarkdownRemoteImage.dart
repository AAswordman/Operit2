// ignore_for_file: file_names

import 'dart:typed_data';

import 'package:flutter/material.dart';
import 'package:flutter_svg/flutter_svg.dart';
import 'package:operit2/core/proxy/generated/CoreProxyClients.g.dart';
import 'package:operit2/core/proxy/generated/CoreProxyModels.g.dart';
import 'package:operit2/core/runtime/RuntimeFileRetry.dart';
import 'package:operit2/l10n/AppLocalization.dart';

import 'package:operit2/ui/common/ImageSource.dart';
import '../interactions/MessagePressShield.dart';
import 'MarkdownFileScope.dart';
import 'MarkdownImagePreview.dart';
import 'MarkdownLink.dart';

class MarkdownRemoteImage extends StatelessWidget {
  /// Displays a message image, including a direct read_file result with a pool ID.
  const MarkdownRemoteImage({
    super.key,
    required this.url,
    this.imageId,
    this.alt = '',
    this.fit = BoxFit.contain,
    this.enablePreview = true,
    this.decodeAtFullResolution = false,
    this.clients = imageSourceClients,
  });

  final GeneratedCoreProxyClients clients;
  final String url;
  final String? imageId;
  final String alt;
  final BoxFit fit;
  final bool enablePreview;
  final bool decodeAtFullResolution;

  /// Keeps the original message owner when opening the full-size viewer.
  @override
  Widget build(BuildContext context) {
    final scope = MarkdownFileScope.maybeOf(context);
    final owner = scope?.clients ?? clients;
    final image = LayoutBuilder(
      builder: (context, constraints) {
        // Decode for the window so sidebar animations only relayout the image.
        final width = MediaQuery.sizeOf(context).width;
        final cacheWidth = decodeAtFullResolution
            ? null
            : _markdownImageCacheExtent(
                context,
                width > 0 ? width : constraints.maxWidth,
              );
        final cacheHeight = !decodeAtFullResolution && cacheWidth == null
            ? _markdownImageCacheExtent(context, constraints.maxHeight)
            : null;
        return _image(scope, owner, cacheWidth, cacheHeight);
      },
    );
    if (!enablePreview) return image;
    return MessagePressShieldRegion(
      child: GestureDetector(
        behavior: HitTestBehavior.opaque,
        onTap: () => showDialog<void>(
          context: context,
          useSafeArea: false,
          builder: (_) => MarkdownFileScope(
            basePath: scope?.basePath,
            nodeId: scope?.nodeId,
            liveChatId: scope?.liveChatId,
            messageTimestamp: scope?.messageTimestamp,
            clients: owner,
            child: MarkdownImagePreview(
              alt: alt,
              image: MarkdownRemoteImage(
                url: url,
                imageId: imageId,
                alt: alt,
                clients: owner,
                enablePreview: false,
                decodeAtFullResolution: true,
              ),
            ),
          ),
        ),
        child: image,
      ),
    );
  }

  /// Keeps the image provider independent of the lifetime of the message subtree.
  Widget _image(
    MarkdownFileScope? scope,
    GeneratedCoreProxyClients owner,
    int? cacheWidth,
    int? cacheHeight,
  ) {
    final source = url.trim();
    final directory = scope?.basePath;
    final node = scope?.nodeId;
    final chat = scope?.liveChatId;
    final timestamp = scope?.messageTimestamp;
    final path = imageId != null
        ? url
        : vfsImagePath(source) ??
              (directory == null ? null : markdownFileLinkPath(source));
    final label = alt.trim().isEmpty ? null : alt.trim();
    if (path == null) {
      final data = dataImageBytes(source);
      if (data == null && source.toLowerCase().startsWith('data:image/')) {
        return _error;
      }
      return _RuntimeImage(
        key: ValueKey((source, owner.bridge)),
        request: () => data == null
            ? owner.servicesRuntimeHostInteractionService.imageBytes(
                url: source,
              )
            : _imageStream(readImageDisplayBytes(data, clients: owner)),
        fit: fit,
        label: label,
        svg: isSvgImageSource(source),
        cacheWidth: cacheWidth,
        cacheHeight: cacheHeight,
      );
    }
    final identity = (
      owner.bridge,
      directory,
      node,
      chat,
      timestamp,
      imageId,
      decodeAtFullResolution,
    );
    return RuntimeFileRetry(
      key: ValueKey((path, identity)),
      clients: owner,
      load: () => owner.application.workspaceService().readMessageImage(
        path: path,
        directory: directory,
        sourceNode: node,
        liveChatId: chat,
        imageId: imageId,
        messageTimestamp: timestamp,
        fullResolution: decodeAtFullResolution,
      ),
      builder: (read, revision, failed, loaded) {
        if (isSvgImageSource(source)) {
          return _RuntimeImage(
            key: ValueKey(revision),
            request: () => _imageStream(read()),
            fit: fit,
            label: label,
            svg: true,
            onLoaded: loaded,
          );
        }
        return Image(
          key: ValueKey(revision),
          gaplessPlayback: true,
          image: ResizeImage.resizeIfNeeded(
            cacheWidth,
            cacheHeight,
            VfsImageProvider(
              path: path,
              owner: (identity, revision),
              clients: owner,
              readBytes: (_) => read(),
            ),
          ),
          fit: fit,
          semanticLabel: label,
          frameBuilder: (context, child, frame, synchronous) {
            if (frame == null) return _loading(context);
            loaded();
            return child;
          },
          errorBuilder: (context, failure, stackTrace) {
            failed();
            return _error;
          },
        );
      },
    );
  }
}

// The surrounding Markdown block or tool detail already supplies the caption.
const _error = Center(child: Icon(Icons.broken_image_outlined, size: 22));

/// Shows an indeterminate transfer until the first frame is available.
Widget _loading(BuildContext context) => SizedBox(
  height: 56,
  child: Center(
    child: LinearProgressIndicator(semanticsLabel: context.l10n.downloading),
  ),
);

/// Supplies locally resolved images through the same renderer as HTTP responses.
Stream<RuntimeImageData> _imageStream(Future<Uint8List> bytes) =>
    Stream.fromFuture(bytes).map(
      (data) => RuntimeImageData(bytes: data, displayUrl: null, error: null),
    );

class _RuntimeImage extends StatefulWidget {
  /// Retains one request for each source key across layout changes.
  const _RuntimeImage({
    super.key,
    required this.request,
    required this.fit,
    required this.label,
    required this.svg,
    this.cacheWidth,
    this.cacheHeight,
    this.onLoaded,
  });

  final Stream<RuntimeImageData> Function() request;
  final BoxFit fit;
  final String? label;
  final bool svg;
  final int? cacheWidth;
  final int? cacheHeight;
  final VoidCallback? onLoaded;

  /// Binds the stream lifetime to the source key.
  @override
  State<_RuntimeImage> createState() => _RuntimeImageState();
}

class _RuntimeImageState extends State<_RuntimeImage> {
  late final _request = widget.request();

  /// Displays vector and raster responses and releases the stream on disposal.
  @override
  Widget build(BuildContext context) => StreamBuilder<RuntimeImageData>(
    stream: _request,
    builder: (context, snapshot) {
      final data = snapshot.data;
      if (snapshot.hasError || data?.error != null) return _error;
      if (data == null) {
        return snapshot.connectionState == ConnectionState.done
            ? _error
            : _loading(context);
      }
      widget.onLoaded?.call();
      if (data.displayUrl case final url?) {
        return Image.network(
          url,
          fit: widget.fit,
          webHtmlElementStrategy: WebHtmlElementStrategy.prefer,
          semanticLabel: widget.label,
          loadingBuilder: (context, child, progress) =>
              progress == null ? child : _loading(context),
          errorBuilder: (context, error, stack) => _error,
        );
      }
      if (widget.svg || isSvgImageBytes(data.bytes)) {
        return SvgPicture.memory(
          data.bytes,
          fit: widget.fit,
          semanticsLabel: widget.label,
          placeholderBuilder: _loading,
          errorBuilder: (context, error, stack) => _error,
        );
      }
      return Image.memory(
        data.bytes,
        fit: widget.fit,
        cacheWidth: widget.cacheWidth,
        cacheHeight: widget.cacheHeight,
        semanticLabel: widget.label,
        errorBuilder: (context, error, stack) => _error,
      );
    },
  );
}

/// Limits decoded image dimensions to the available physical pixel extent.
int? _markdownImageCacheExtent(BuildContext context, double extent) {
  if (!extent.isFinite || extent <= 0) {
    return null;
  }
  final pixels = (extent * MediaQuery.devicePixelRatioOf(context)).ceil();
  if (pixels <= 0) {
    return null;
  }
  return pixels > 4096 ? 4096 : pixels;
}
