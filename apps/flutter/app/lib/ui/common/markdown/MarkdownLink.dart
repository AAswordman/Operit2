// ignore_for_file: file_names

import 'dart:async';

import 'package:flutter/material.dart';
import 'package:operit2/l10n/AppLocalization.dart';
import '../../../core/host/AppToastController.dart';
import 'package:url_launcher/url_launcher.dart';

import '../../../core/logging/ClientLogger.dart';
import '../../../core/proxy/generated/CoreProxyClients.g.dart';
import '../../features/packages/screens/ComposeDslImageSource.dart';
import '../../features/chat/components/workspace/file_preview/WorkspaceMediaSource.dart';
import '../../main/components/SidebarMoreMenu.dart';
import 'MarkdownFileScope.dart';

/// Keeps public media URLs intact and streams message-owned files through VFS.
Future<WorkspaceMediaSource> openMarkdownMedia(
  String source,
  MarkdownFileScope? scope,
) async {
  final uri = Uri.tryParse(source);
  if (uri != null && const {'http', 'https', 'data'}.contains(uri.scheme)) {
    return WorkspaceMediaSource(uri, () async {});
  }
  return WorkspaceMediaSource.open(
    markdownFileLinkPath(source) ?? source,
    directory: scope?.basePath,
    sourceNode: scope?.nodeId,
    preferLocal: true,
    clients: scope?.clients ?? imageSourceClients,
  );
}

/// Supplies the workspace preview opener to Markdown rendered in either pane.
class MarkdownLinkScope extends InheritedWidget {
  const MarkdownLinkScope({
    super.key,
    required this.onOpenFile,
    required super.child,
  });

  final Future<void> Function(String path) onOpenFile;

  static MarkdownLinkScope? maybeOf(BuildContext context) =>
      context.dependOnInheritedWidgetOfExactType<MarkdownLinkScope>();

  @override
  bool updateShouldNotify(MarkdownLinkScope oldWidget) =>
      onOpenFile != oldWidget.onOpenFile;
}

/// Extracts a file destination without treating web URLs or anchors as files.
String? markdownFileLinkPath(String source) {
  final value = source.trim();
  if (value.isEmpty || value.startsWith('#') || value.startsWith('//')) {
    return null;
  }
  // Node IDs can begin with a digit and therefore are not URI schemes.
  final vfsPath = composeDslVfsImagePath(value);
  if (vfsPath != null && vfsPath.indexOf(':/') > 1) return vfsPath;
  final uri = Uri.tryParse(value);
  if (uri == null) return null;
  try {
    if (!uri.hasScheme) {
      return uri.path.isEmpty ? null : Uri.decodeComponent(uri.path);
    }
    if (uri.scheme == 'file' && (uri.host.isEmpty || uri.host == 'localhost')) {
      return Uri.decodeComponent(uri.path);
    }
    if (uri.scheme == 'vfs' || uri.scheme == 'operit-vfs') {
      final host = uri.host;
      return Uri.decodeComponent(
        host.isEmpty || host == 'localhost' ? uri.path : '/$host${uri.path}',
      );
    }
    // Retain the existing node-qualified VFS file tool route.
    if (uri.scheme != 'http' && uri.scheme != 'https') {
      return composeDslVfsImagePath(value);
    }
  } on FormatException {
    return null;
  }
  return null;
}

/// Opens a Markdown link. A caller-supplied handler replaces the external opener.
void activateMarkdownLink(String url, void Function(String url)? onLinkClick) {
  final destination = url.trim();
  if (destination.isEmpty) {
    return;
  }
  if (onLinkClick != null) {
    onLinkClick(destination);
    return;
  }
  final uri = Uri.tryParse(destination);
  if (uri == null || (uri.scheme != 'http' && uri.scheme != 'https')) {
    return;
  }
  unawaited(_launchMarkdownLink(uri));
}

Future<void> _launchMarkdownLink(Uri uri) async {
  try {
    final launched = await launchUrl(uri, mode: LaunchMode.externalApplication);
    if (!launched) {
      ClientLogger.w('Cannot open link: $uri', tag: 'MarkdownLink');
    }
  } catch (error, stackTrace) {
    ClientLogger.w(
      'Cannot open link: $uri',
      tag: 'MarkdownLink',
      error: error,
      stackTrace: stackTrace,
    );
  }
}

/// Uses the same file service for downloaded outputs as the chat's renderer.
void openMarkdownFileLink(
  String url,
  GeneratedCoreProxyClients? clients, {
  void Function(String path)? onLinkClick,
  Future<void> Function(String path)? onOpenFile,
  String? basePath,
  String? nodeId,
  String? liveChatId,
}) {
  final filePath = markdownFileLinkPath(url);
  if (filePath == null ||
      (clients == null && onOpenFile == null && onLinkClick == null)) {
    activateMarkdownLink(url, onLinkClick);
    return;
  }
  unawaited(() async {
    try {
      final path = basePath == null && nodeId == null && liveChatId == null
          ? filePath
          : await (clients ?? imageSourceClients).application
                .workspaceService()
                .resolveFileAddress(
                  path: filePath,
                  directory: basePath,
                  sourceNode: nodeId,
                  liveChatId: liveChatId,
                );
      if (onLinkClick != null) {
        onLinkClick(path);
        return;
      }
      if (onOpenFile != null) {
        await onOpenFile(path);
        return;
      }
      if (clients == null) return;
      await clients.application.workspaceService().openFile(
        path: path,
        directory: null,
        sourceNode: nodeId,
        preferLocal: true,
      );
    } catch (error, stackTrace) {
      AppToastController.instance.show(
        AppLocalizationContext.current.workspaceFileOperationFailed(
          error.toString(),
        ),
      );
      ClientLogger.w(
        'Cannot open output: $filePath',
        tag: 'MarkdownLink',
        error: error,
        stackTrace: stackTrace,
      );
    }
  }());
}

enum _FileAction { reveal, open }

/// Routes explicit system actions independently of the in-app preview handler.
Future<void> showMarkdownFileMenu(
  BuildContext context,
  Offset position,
  MarkdownFileScope scope,
  String path,
) async {
  final l10n = context.l10n;
  final action = await showSidebarContextMenu<_FileAction>(
    context,
    position: position,
    constraints: const BoxConstraints(minWidth: 118, maxWidth: 260),
    actions: [
      SidebarMenuAction(
        value: _FileAction.reveal,
        icon: Icons.folder_open_outlined,
        label: l10n.workspaceRevealFile,
        tooltip: l10n.workspaceRevealFile,
      ),
      SidebarMenuAction(
        value: _FileAction.open,
        icon: Icons.open_in_new,
        label: l10n.workspaceOpenDefault,
        tooltip: l10n.workspaceOpenDefault,
      ),
    ],
  );
  if (action == null) return;
  final app = scope.clients.application;
  final service = app.workspaceService();
  try {
    switch (action) {
      case _FileAction.open:
        await service.openFile(
          path: path,
          directory: scope.basePath,
          sourceNode: scope.nodeId,
          preferLocal: true,
        );
      case _FileAction.reveal:
        final address = await service.resolveFileAddress(
          path: path,
          directory: scope.basePath,
          sourceNode: scope.nodeId,
          liveChatId: scope.liveChatId,
        );
        // Core keeps local files in place and materializes peer files on this device.
        final local = await service.downloadWorkspaceFile(path: address);
        final result = await app.runCoreCommand(
          args: ['workspace', 'open-path', local, 'reveal'],
        );
        if (result is! Map) throw StateError('Invalid core command output');
        final error = result['stderr']?.toString().trim();
        if (error != null && error.isNotEmpty) throw StateError(error);
    }
  } catch (error) {
    AppToastController.instance.show(
      l10n.workspaceFileOperationFailed(error.toString()),
    );
  }
}
