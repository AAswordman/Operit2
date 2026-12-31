// ignore_for_file: file_names

import '../../../../../../../core/runtime/RuntimeFileBytes.dart';
import '../../../../../../../core/runtime/RuntimeFileRetry.dart';
import 'dart:convert';
import 'dart:typed_data';

import 'package:file_selector/file_selector.dart';
import 'package:flutter/material.dart';
import 'package:operit2/core/bridge/PlatformCoreProxy.dart';
import 'package:operit2/core/bridge/ProxyCoreRuntimeBridge.dart';
import 'package:operit2/core/proxy/generated/CoreProxyClients.g.dart';
import '../../../../../packages/screens/ComposeDslImageSource.dart';
import '../../../../../../common/components/M3LoadingIndicator.dart';

/// Renders a chat attachment image from client-readable attachment bytes.
class ChatAttachmentImagePreview extends StatelessWidget {
  /// Creates an image preview for one attachment path.
  const ChatAttachmentImagePreview({
    super.key,
    required this.attachmentPath,
    required this.fileName,
    this.mediaPoolType,
    this.sourceNodeId,
    this.allowRemote = true,
    this.clients = _mediaPoolClients,
    this.fit = BoxFit.cover,
  });

  final String attachmentPath;
  final String fileName;
  final String? mediaPoolType;
  final String? sourceNodeId;
  final bool allowRemote;
  final GeneratedCoreProxyClients clients;
  final BoxFit fit;

  @override
  Widget build(BuildContext context) {
    Future<Uint8List> load() => _readAttachmentImageBytes(
      attachmentPath,
      mediaPoolType,
      sourceNodeId,
      allowRemote,
      clients,
    );
    final identity = (
      attachmentPath,
      mediaPoolType,
      sourceNodeId,
      allowRemote,
      clients.bridge,
    );
    if (mediaPoolType == null &&
        composeDslVfsImagePath(attachmentPath) != null) {
      return RuntimeFileRetry(
        key: ValueKey(identity),
        clients: clients,
        load: load,
        builder: (read, revision, failed, loaded) => _AttachmentImageBytes(
          key: ValueKey(revision),
          read: read,
          fileName: fileName,
          fit: fit,
          onFailure: failed,
          onLoaded: loaded,
        ),
      );
    }
    return _AttachmentImageBytes(
      key: ValueKey(identity),
      read: load,
      fileName: fileName,
      fit: fit,
    );
  }
}

class _AttachmentImageBytes extends StatefulWidget {
  const _AttachmentImageBytes({
    super.key,
    required this.read,
    required this.fileName,
    required this.fit,
    this.onFailure,
    this.onLoaded,
  });

  final Future<Uint8List> Function() read;
  final String fileName;
  final BoxFit fit;
  final VoidCallback? onFailure;
  final VoidCallback? onLoaded;

  @override
  State<_AttachmentImageBytes> createState() => _AttachmentImageBytesState();
}

class _AttachmentImageBytesState extends State<_AttachmentImageBytes> {
  late final Future<Uint8List> _imageBytesFuture = widget.read();

  /// Builds the image preview for loaded attachment bytes.
  @override
  Widget build(BuildContext context) {
    final colorScheme = Theme.of(context).colorScheme;
    return FutureBuilder<Uint8List>(
      future: _imageBytesFuture,
      builder: (context, snapshot) {
        if (snapshot.hasData) {
          widget.onLoaded?.call();
          return Image.memory(
            snapshot.requireData,
            fit: widget.fit,
            gaplessPlayback: true,
            semanticLabel: widget.fileName,
          );
        }
        if (snapshot.hasError) {
          widget.onFailure?.call();
          return ColoredBox(
            color: colorScheme.surfaceContainerHighest,
            child: Center(
              child: Icon(
                Icons.broken_image_outlined,
                color: colorScheme.onSurfaceVariant,
              ),
            ),
          );
        }
        return Center(
          child: SizedBox.square(
            dimension: 18,
            child: M3LoadingIndicator(
              strokeWidth: 2,
              color: colorScheme.primary,
            ),
          ),
        );
      },
    );
  }
}

/// Reads attachment image bytes through Flutter's cross-platform file wrapper.
const GeneratedCoreProxyClients _mediaPoolClients = GeneratedCoreProxyClients(
  ProxyCoreRuntimeBridge(coreProxy: platformCoreProxy),
);

/// Reads image bytes from the runtime media pool or the ordinary file host.
Future<Uint8List> _readAttachmentImageBytes(
  String attachmentPath,
  String? mediaPoolType,
  String? sourceNodeId,
  bool allowRemote,
  GeneratedCoreProxyClients clients,
) async {
  if (mediaPoolType != null) {
    final mediaData = await clients.servicesRuntimeHostInteractionService
        .getMediaPoolData(mediaType: mediaPoolType, id: attachmentPath);
    return readImageDisplayBytes(
      base64Decode(mediaData.base64),
      clients: clients,
    );
  }
  final bytes = await readChatAttachmentFileBytes(
    attachmentPath,
    sourceNodeId: sourceNodeId,
    allowRemote: allowRemote,
    clients: clients,
  );
  return readImageDisplayBytes(bytes, clients: clients);
}

/// Uses the existing VFS binary reader for both current and historical locations.
Future<Uint8List> readChatAttachmentFileBytes(
  String attachmentPath, {
  String? sourceNodeId,
  GeneratedCoreProxyClients? clients,
  bool allowRemote = true,
}) async {
  final path = composeDslVfsImagePath(attachmentPath);
  if (path != null) {
    return readRuntimeFileBytes(
      clients ?? _mediaPoolClients,
      path,
      sourceNode: sourceNodeId,
      localOnly: !allowRemote,
      preferLocal: true,
    );
  }
  return XFile(_localPathForAttachment(attachmentPath)).readAsBytes();
}

/// Converts a file URI attachment id into the local path used by XFile.
String _localPathForAttachment(String attachmentPath) {
  final uri = Uri.tryParse(attachmentPath);
  if (uri != null && uri.scheme == 'file') {
    return uri.toFilePath();
  }
  return attachmentPath;
}
