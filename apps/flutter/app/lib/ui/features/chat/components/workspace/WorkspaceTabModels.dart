// ignore_for_file: file_names

import 'package:flutter/material.dart';
import 'package:operit2/core/web_visit/WebVisitModels.dart';
import '../../../../common/contributions/PluginWorkspacePresentation.dart';
import 'file_preview/WorkspaceTextDocument.dart';
import 'WorkspaceArtifactOwner.dart';
import 'WorkspaceFileOpener.dart';
import 'WorkspaceFileAccess.dart';

export 'WorkspaceFileOpener.dart'
    show
        WorkspaceFilePreviewKind,
        workspacePreviewKindForPath,
        workspaceFileKindSupportsText,
        workspacePreviewIconForKind;

enum WorkspaceTabKind {
  home,
  workspacePicker,
  files,
  terminal,
  browser,
  deviceSurface,
  webVisit,
  filePreview,
  plugin,
}

class WorkspaceTab {
  /// Creates a workspace tab with optional persistent text editing state.
  const WorkspaceTab({
    required this.kind,
    required this.title,
    required this.icon,
    this.closable = true,
    this.filePath,
    this.absolutePath,
    this.textDocument,
    this.previewKind,
    this.fileOpener,
    this.fileAccess,
    this.url,
    this.userAgent,
    this.headers,
    this.workspaceHtmlPath,
    this.webVisitRequest,
    this.terminalSessionId,
    this.terminalType,
    this.terminalWorkingDir,
    this.browserSessionId,
    this.deviceWindowId,
    this.pluginEntryId,
    this.pluginPackageName,
    this.pluginUiModuleId,
    PluginWorkspacePresentation? pluginPresentation,
    this.identityToken = '',
    this.owner,
  }) : _pluginPresentation = pluginPresentation;

  final WorkspaceTabKind kind;
  final String title;
  final IconData icon;
  final bool closable;
  final String? filePath;
  final String? absolutePath;
  final WorkspaceTextDocument? textDocument;
  final WorkspaceFilePreviewKind? previewKind;
  final WorkspaceFileOpener? fileOpener;
  final WorkspaceFileAccess? fileAccess;
  final String? url;
  final String? userAgent;
  final Map<String, String>? headers;
  final String? workspaceHtmlPath;
  final WebVisitRequest? webVisitRequest;
  final String? terminalSessionId;
  final String? terminalType;
  final String? terminalWorkingDir;
  final String? browserSessionId;
  final String? deviceWindowId;
  final String? pluginEntryId;
  final String? pluginPackageName;
  final String? pluginUiModuleId;
  final PluginWorkspacePresentation? _pluginPresentation;

  /// Resolves file plugins through the same selected application as built-ins.
  PluginWorkspacePresentation? get pluginPresentation =>
      kind == WorkspaceTabKind.filePreview
      ? fileOpener?.plugin
      : _pluginPresentation;

  /// Reports whether the selected built-in application renders markup.
  bool get showPreview => switch (fileOpener?.kind) {
    WorkspaceFilePreviewKind.markdown || WorkspaceFilePreviewKind.html => true,
    _ => false,
  };
  final String identityToken;
  final WorkspaceArtifactOwner? owner;

  /// Switches file presentation while keeping the tab's identity and draft.
  WorkspaceTab withFileOpener(
    WorkspaceFileOpener? opener,
    WorkspaceTextDocument? document, {
    WorkspaceFileAccess? access,
  }) => WorkspaceTab(
    kind: kind,
    title: title,
    icon: icon,
    closable: closable,
    filePath: filePath,
    absolutePath: absolutePath,
    previewKind: previewKind,
    textDocument: document,
    fileOpener: opener,
    fileAccess: access ?? fileAccess,
    identityToken: identityToken,
    owner: owner,
  );

  /// Preserves an open file's draft and zoom when its path changes.
  WorkspaceTab withFileLocation(String path, String? absolute) {
    assert(
      kind == WorkspaceTabKind.filePreview || kind == WorkspaceTabKind.files,
    );
    final preview = kind == WorkspaceTabKind.filePreview
        ? workspacePreviewKindForPath(path)
        : null;
    return WorkspaceTab(
      kind: kind,
      title: path.split('/').last,
      icon: preview == null ? icon : workspacePreviewIconForKind(preview),
      closable: closable,
      filePath: path,
      absolutePath: absolute,
      textDocument: textDocument,
      previewKind: preview,
      fileOpener: fileOpener,
      fileAccess: fileAccess,
      identityToken: identityToken,
      owner: owner,
    );
  }
}

/// Carries a regular workspace tab through an internal pane drag operation.
@immutable
class WorkspaceTabDragPayload {
  /// Creates a payload for one tab that can move between workspace panes.
  const WorkspaceTabDragPayload({required this.tab});

  final WorkspaceTab tab;
}
