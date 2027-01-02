// ignore_for_file: file_names

import 'package:flutter/material.dart';
import 'package:operit2/l10n/AppLocalization.dart';

import '../../../../common/contributions/PluginWorkspacePresentation.dart';
import '../../../../common/code_editor/syntax/CodeSyntaxLanguage.dart';
import '../../../../main/components/SidebarMoreMenu.dart';

enum WorkspaceFilePreviewKind {
  image,
  audio,
  video,
  pdf,
  word,
  spreadsheet,
  presentation,
  html,
  markdown,
  text,
  binary,
}

/// Describes one selectable built-in or plugin-owned file application.
@immutable
class WorkspaceFileOpener {
  /// Registers one official Dart renderer as a built-in opening method.
  const WorkspaceFileOpener.builtIn(WorkspaceFilePreviewKind this.kind)
    : plugin = null,
      exceedsLimit = false;

  /// Keeps file details and the local action available for every format.
  const WorkspaceFileOpener.details(this.exceedsLimit)
    : kind = WorkspaceFilePreviewKind.binary,
      plugin = null;

  /// Registers a plugin application alongside the built-in opening methods.
  const WorkspaceFileOpener.plugin(PluginWorkspacePresentation this.plugin)
    : kind = null,
      exceedsLimit = false;

  final WorkspaceFilePreviewKind? kind;
  final PluginWorkspacePresentation? plugin;
  final bool exceedsLimit;

  /// Only readers that materialize the entire file need an input budget.
  int? get maxBytes => switch (kind) {
    null => plugin!.maxBytes,
    WorkspaceFilePreviewKind.binary ||
    WorkspaceFilePreviewKind.audio ||
    WorkspaceFilePreviewKind.video => null,
    WorkspaceFilePreviewKind.text ||
    WorkspaceFilePreviewKind.markdown ||
    WorkspaceFilePreviewKind.html => 8 * 1024 * 1024,
    WorkspaceFilePreviewKind.image ||
    WorkspaceFilePreviewKind.pdf => 32 * 1024 * 1024,
    _ => 16 * 1024 * 1024,
  };

  static const _weights = <WorkspaceFilePreviewKind?, int>{
    WorkspaceFilePreviewKind.image: 200,
    WorkspaceFilePreviewKind.audio: 200,
    WorkspaceFilePreviewKind.video: 200,
    WorkspaceFilePreviewKind.pdf: 200,
    WorkspaceFilePreviewKind.word: 200,
    WorkspaceFilePreviewKind.spreadsheet: 200,
    WorkspaceFilePreviewKind.presentation: 200,
    WorkspaceFilePreviewKind.html: 200,
    WorkspaceFilePreviewKind.markdown: 200,
    WorkspaceFilePreviewKind.text: 0,
    WorkspaceFilePreviewKind.binary: -100,
    null: 100,
  };

  /// Uses the declared file weight for both automatic opening and menu order.
  int get weight => plugin?.fileOpenerWeight ?? _weights[kind]!;

  /// Provides stable selection identity across catalog refreshes.
  String get identity => plugin?.identity ?? 'builtin:${kind!.name}';

  /// Returns the icon belonging to the selected renderer.
  IconData get icon => kind == null
      ? Icons.extension_outlined
      : workspacePreviewIconForKind(kind!);

  /// Names each official renderer explicitly in the shared opener menu.
  String title(AppLocalizations l10n) =>
      plugin?.title ??
      switch (kind!) {
        WorkspaceFilePreviewKind.text => l10n.workspaceTextEditor,
        WorkspaceFilePreviewKind.markdown => l10n.markdownPreview,
        WorkspaceFilePreviewKind.html => l10n.webPagePreview,
        WorkspaceFilePreviewKind.image => l10n.imagePreview,
        WorkspaceFilePreviewKind.audio => l10n.audioPreview,
        WorkspaceFilePreviewKind.video => l10n.videoPreview,
        WorkspaceFilePreviewKind.pdf => l10n.pdfPreview,
        WorkspaceFilePreviewKind.word => l10n.wordPreview,
        WorkspaceFilePreviewKind.spreadsheet => l10n.spreadsheetPreview,
        WorkspaceFilePreviewKind.presentation => l10n.presentationPreview,
        WorkspaceFilePreviewKind.binary => l10n.workspaceFileDetails,
      };

  /// Lists only built-in applications that support the file's actual format.
  static List<WorkspaceFileOpener> builtInsForPath(String path) {
    final kind = workspacePreviewKindForPath(path);
    if (kind == WorkspaceFilePreviewKind.binary) return const [];
    final supportsText =
        workspaceFileKindSupportsText(kind) ||
        CodeSyntaxLanguage.forPath(path) != CodeSyntaxLanguage.plainText ||
        RegExp(r'\.(csv|tsv)$', caseSensitive: false).hasMatch(path);
    return _rank([
      if (kind != WorkspaceFilePreviewKind.text)
        WorkspaceFileOpener.builtIn(kind),
      if (supportsText)
        const WorkspaceFileOpener.builtIn(WorkspaceFilePreviewKind.text),
    ]);
  }

  /// Applies the same size constraints to automatic selection and the manual menu.
  static List<WorkspaceFileOpener> forFile(
    String path,
    List<PluginWorkspacePresentation> plugins,
    int size,
  ) {
    final candidates = [
      ...builtInsForPath(path),
      for (final plugin in plugins) WorkspaceFileOpener.plugin(plugin),
    ];
    final allowed = candidates.where((opener) {
      final limit = opener.maxBytes;
      return limit == null || size <= limit;
    }).toList();
    allowed.add(
      WorkspaceFileOpener.details(candidates.isNotEmpty && allowed.isEmpty),
    );
    return _rank(allowed);
  }

  /// Sorts all applications by weight while retaining declared order for ties.
  static List<WorkspaceFileOpener> _rank(List<WorkspaceFileOpener> openers) {
    final ranked = openers.indexed.toList()
      ..sort((a, b) {
        final byWeight = b.$2.weight.compareTo(a.$2.weight);
        return byWeight == 0 ? a.$1.compareTo(b.$1) : byWeight;
      });
    return [for (final (_, opener) in ranked) opener];
  }

  /// Shows every supported application using the conversation sidebar's menu.
  static Future<WorkspaceFileOpener?> showMenu(
    BuildContext context, {
    required List<WorkspaceFileOpener> openers,
    required String? selectedIdentity,
    required Offset position,
  }) => showSidebarContextMenu<WorkspaceFileOpener>(
    context,
    position: position,
    constraints: const BoxConstraints(minWidth: 148, maxWidth: 220),
    actions: [
      for (final opener in openers)
        SidebarMenuAction(
          value: opener,
          icon: selectedIdentity == opener.identity ? Icons.check : opener.icon,
          label: opener.title(context.l10n),
        ),
    ],
  );
}

/// Uses the editor's supported grammars for source and configuration files.
WorkspaceFilePreviewKind workspacePreviewKindForPath(String path) {
  final name = path.replaceAll('\\', '/').split('/').last.toLowerCase();
  final extension = name.split('.').last;
  switch (extension) {
    case 'png':
    case 'jpg':
    case 'jpeg':
    case 'gif':
    case 'bmp':
    case 'webp':
    case 'heic':
    case 'heif':
    case 'svg':
      return WorkspaceFilePreviewKind.image;
    case 'mp3':
    case 'wav':
    case 'm4a':
    case 'aac':
    case 'ogg':
    case 'opus':
    case 'flac':
      return WorkspaceFilePreviewKind.audio;
    case 'mp4':
    case 'm4v':
    case 'mov':
    case 'mkv':
    case 'avi':
    case 'webm':
    case '3gp':
      return WorkspaceFilePreviewKind.video;
    case 'pdf':
      return WorkspaceFilePreviewKind.pdf;
    case 'docx':
      return WorkspaceFilePreviewKind.word;
    case 'xlsx':
    case 'xlsm':
    case 'csv':
    case 'tsv':
      return WorkspaceFilePreviewKind.spreadsheet;
    case 'pptx':
      return WorkspaceFilePreviewKind.presentation;
    case 'html':
    case 'htm':
      return WorkspaceFilePreviewKind.html;
    case 'md':
    case 'markdown':
    case 'mdown':
      return WorkspaceFilePreviewKind.markdown;
    case 'txt':
    case 'log':
    case 'bat':
    case 'cmd':
    case 'text':
      return WorkspaceFilePreviewKind.text;
  }
  if (CodeSyntaxLanguage.forPath(path) != CodeSyntaxLanguage.plainText) {
    return WorkspaceFilePreviewKind.text;
  }
  return WorkspaceFilePreviewKind.binary;
}

/// Identifies formats that share the workspace's editable UTF-8 document.
bool workspaceFileKindSupportsText(WorkspaceFilePreviewKind? kind) =>
    kind == WorkspaceFilePreviewKind.text ||
    kind == WorkspaceFilePreviewKind.markdown ||
    kind == WorkspaceFilePreviewKind.html;

/// Returns the shared icon for each built-in file presentation.
IconData workspacePreviewIconForKind(WorkspaceFilePreviewKind kind) {
  switch (kind) {
    case WorkspaceFilePreviewKind.image:
      return Icons.image_outlined;
    case WorkspaceFilePreviewKind.audio:
      return Icons.audio_file_outlined;
    case WorkspaceFilePreviewKind.video:
      return Icons.video_file_outlined;
    case WorkspaceFilePreviewKind.pdf:
      return Icons.picture_as_pdf_outlined;
    case WorkspaceFilePreviewKind.word:
      return Icons.article_outlined;
    case WorkspaceFilePreviewKind.spreadsheet:
      return Icons.table_chart_outlined;
    case WorkspaceFilePreviewKind.presentation:
      return Icons.slideshow_outlined;
    case WorkspaceFilePreviewKind.html:
    case WorkspaceFilePreviewKind.markdown:
    case WorkspaceFilePreviewKind.text:
      return Icons.description_outlined;
    case WorkspaceFilePreviewKind.binary:
      return Icons.insert_drive_file_outlined;
  }
}
