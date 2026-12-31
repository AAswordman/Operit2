// ignore_for_file: file_names

import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:html/dom.dart' as html;
import 'package:html/parser.dart' as html_parser;

import '../../../../viewmodel/ChatViewModel.dart';

const MethodChannel _runtimeChannel = MethodChannel('operit/runtime');
const OptionalMethodChannel _richClipboardChannel = OptionalMethodChannel(
  'operit/runtime',
);

const List<String> _pastedImageMimeTypes = <String>[
  'image/png',
  'image/jpeg',
  'image/jpg',
  'image/webp',
  'image/gif',
  'image/bmp',
  'image/heic',
  'image/heif',
  'image/tiff',
  'image/svg+xml',
  'image/x-icon',
];

/// Builds the rich-content insertion config used by chat inputs.
ContentInsertionConfiguration? chatPastedImageContentInsertionConfiguration({
  required ValueChanged<List<PastedImageAttachmentPayload>>? onPasteImages,
}) {
  final handler = onPasteImages;
  if (handler == null) {
    return null;
  }
  return ContentInsertionConfiguration(
    allowedMimeTypes: _pastedImageMimeTypes,
    onContentInserted: (KeyboardInsertedContent content) {
      final bytes = content.data;
      if (bytes == null || bytes.isEmpty) {
        return;
      }
      handler(<PastedImageAttachmentPayload>[
        _pastedImagePayloadFromBytes(
          mimeType: content.mimeType,
          bytes: bytes,
          index: 0,
        ),
      ]);
    },
  );
}

/// Wraps a chat text field with support for pasted files, images and Word comments.
class ChatPastedImageHandler extends StatefulWidget {
  /// Creates an input wrapper that attaches pasted files and image payloads.
  const ChatPastedImageHandler({
    super.key,
    required this.focusNode,
    required this.enabled,
    required this.onPasteImages,
    this.onPasteFiles,
    required this.child,
  });

  final FocusNode focusNode;
  final bool enabled;
  final ValueChanged<List<PastedImageAttachmentPayload>>? onPasteImages;
  final ValueChanged<List<String>>? onPasteFiles;
  final Widget child;

  /// Uses the same clipboard handling for the selection toolbar and shortcuts.
  static Widget buildContextMenu(
    BuildContext context,
    EditableTextState editor,
  ) {
    if (SystemContextMenu.isSupportedByField(editor)) {
      return SystemContextMenu.editableText(editableTextState: editor);
    }
    final handler = editor.context
        .findAncestorStateOfType<_ChatPastedImageHandlerState>()!;
    final items = editor.contextMenuButtonItems;
    final canAttach =
        handler.widget.enabled &&
        (handler.widget.onPasteFiles != null ||
            handler.widget.onPasteImages != null) &&
        !editor.widget.readOnly;
    return AdaptiveTextSelectionToolbar.buttonItems(
      anchors: editor.contextMenuAnchors,
      buttonItems: [
        if (canAttach &&
            !items.any((item) => item.type == ContextMenuButtonType.paste))
          ContextMenuButtonItem(
            type: ContextMenuButtonType.paste,
            onPressed: () =>
                handler._paste(editor, SelectionChangedCause.toolbar),
          ),
        for (final item in items)
          if (item.type == ContextMenuButtonType.paste &&
              item.onPressed != null)
            item.copyWith(
              onPressed: () =>
                  handler._paste(editor, SelectionChangedCause.toolbar),
            )
          else
            item,
      ],
    );
  }

  /// Creates mutable state for host clipboard paste handling.
  @override
  State<ChatPastedImageHandler> createState() => _ChatPastedImageHandlerState();
}

class _ChatPastedImageHandlerState extends State<ChatPastedImageHandler> {
  /// Overrides the keyboard paste action for this editor.
  @override
  Widget build(BuildContext context) {
    return Actions(
      actions: <Type, Action<Intent>>{
        PasteTextIntent: CallbackAction<PasteTextIntent>(
          onInvoke: (intent) {
            final editor = widget.focusNode.context
                ?.findAncestorStateOfType<EditableTextState>();
            if (editor != null) {
              unawaited(_paste(editor, intent.cause));
            }
            return null;
          },
        ),
      },
      child: widget.child,
    );
  }

  /// Pastes the Word fragment and its comments as one editable text insertion.
  Future<void> _paste(
    EditableTextState editor,
    SelectionChangedCause cause,
  ) async {
    if (!widget.enabled ||
        editor.widget.readOnly ||
        !editor.widget.selectionEnabled) {
      return;
    }
    if (widget.onPasteFiles != null && await _pasteFiles()) {
      if (editor.mounted) editor.hideToolbar();
      return;
    }
    if (!mounted || !editor.mounted) return;
    if (widget.onPasteImages != null) {
      unawaited(_pasteImages());
    }
    final value = editor.textEditingValue;
    final text = await _readWordClipboardText();
    if (!mounted ||
        !editor.mounted ||
        !widget.focusNode.hasFocus ||
        editor.textEditingValue != value) {
      return;
    }
    if (text == null) {
      await editor.pasteText(cause);
      return;
    }
    final selection = value.selection;
    if (!selection.isValid) {
      return;
    }
    editor.userUpdateTextEditingValue(
      value.copyWith(
        text: value.text.replaceRange(selection.start, selection.end, text),
        selection: TextSelection.collapsed(
          offset: selection.start + text.length,
        ),
        composing: TextRange.empty,
      ),
      cause,
    );
    if (cause == SelectionChangedCause.toolbar) {
      editor.hideToolbar();
    }
  }

  /// Attaches copied clipboard files, returning whether any were attached.
  Future<bool> _pasteFiles() async {
    final handler = widget.onPasteFiles;
    if (handler == null) {
      return false;
    }
    try {
      final files = await _readHostClipboardFiles();
      if (files.isEmpty) {
        return false;
      }
      if (mounted && widget.focusNode.hasFocus) {
        handler(files);
      }
      return true;
    } catch (error, stackTrace) {
      debugPrint('Failed to read pasted files: $error\n$stackTrace');
      return false;
    }
  }

  /// Reads image payloads for an explicit paste action.
  Future<void> _pasteImages() async {
    try {
      final images = await _readHostClipboardImages();
      if (mounted && widget.focusNode.hasFocus && images.isNotEmpty) {
        widget.onPasteImages?.call(images);
      }
    } catch (error, stackTrace) {
      debugPrint('Failed to read pasted images: $error\n$stackTrace');
    }
  }
}

final _htmlWhitespace = RegExp(r'[\t\r\n\f ]+');
final _htmlLinePadding = RegExp(r' *\n *');

/// Converts clipboard HTML with a Word comment list into one plain-text draft.
Future<String?> _readWordClipboardText() async {
  final source = await _richClipboardChannel.invokeMethod<String>(
    'readClipboardHtml',
  );
  if (source == null || source.isEmpty) {
    return null;
  }
  final document = html_parser.parseFragment(source);
  final list = document.querySelector('[style="mso-element:comment-list"]');
  if (list == null) {
    return null;
  }
  final comments = <String>[];
  for (final comment in list.querySelectorAll('.msocomtxt')) {
    final label = comment.querySelector('a.msocomoff')?.text.trim();
    if (label == null || label.isEmpty) {
      continue;
    }
    for (final generated in comment.querySelectorAll('.MsoCommentReference')) {
      generated.remove();
    }
    final text = _clipboardPlainText(comment).replaceAll('\n', '\n  ');
    if (text.isNotEmpty) {
      comments.add('- $label $text');
    }
  }
  if (comments.isEmpty) {
    return null;
  }
  list.remove();
  for (final placeholder in document.querySelectorAll(
    '[style="mso-special-character:comment"]',
  )) {
    placeholder.remove();
  }
  return [
    _clipboardPlainText(document),
    comments.join('\n'),
  ].where((part) => part.isNotEmpty).join('\n\n');
}

/// Removes whitespace introduced by formatted markup around each line.
String _clipboardPlainText(html.Node node) {
  return _clipboardHtmlText(node).replaceAll(_htmlLinePadding, '\n').trim();
}

/// Preserves Word's paragraph, line, table and comment reference boundaries.
String _clipboardHtmlText(html.Node node) {
  if (node is html.Text) {
    return node.data.replaceAll(_htmlWhitespace, ' ');
  }
  final tag = node is html.Element ? node.localName : null;
  if (tag == 'script' || tag == 'style') {
    return '';
  }
  final text = node.nodes.map(_clipboardHtmlText).join();
  return switch (tag) {
    'br' => '\n',
    'td' || 'th' => '${text.trim()}\t',
    'p' || 'li' || 'tr' => '${text.trimRight()}\n',
    _ => text,
  };
}

/// Reads file paths supplied by the native host clipboard.
Future<List<String>> _readHostClipboardFiles() async {
  final raw = await _runtimeChannel.invokeMethod<Object?>('readClipboardFiles');
  if (raw is! List<Object?>) {
    throw const FormatException('readClipboardFiles must return a list');
  }
  final files = <String>[];
  for (final item in raw) {
    if (item is! String || item.isEmpty) {
      throw const FormatException(
        'clipboard file path must be a non-empty string',
      );
    }
    files.add(item);
  }
  return files;
}

/// Reads image payloads supplied by the native host clipboard.
Future<List<PastedImageAttachmentPayload>> _readHostClipboardImages() async {
  final raw = await _runtimeChannel.invokeMethod<Object?>(
    'readClipboardImages',
  );
  if (raw is! List<Object?>) {
    throw const FormatException('readClipboardImages must return a list');
  }
  final images = <PastedImageAttachmentPayload>[];
  for (var index = 0; index < raw.length; index += 1) {
    final item = raw[index];
    if (item is! Map<Object?, Object?>) {
      throw const FormatException('clipboard image item must be a map');
    }
    images.add(_pastedImagePayloadFromHostItem(item, index));
  }
  return images;
}

/// Builds one pasted image payload from a host clipboard map.
PastedImageAttachmentPayload _pastedImagePayloadFromHostItem(
  Map<Object?, Object?> item,
  int index,
) {
  final mimeType = item['mimeType'];
  final bytes = item['bytes'];
  if (mimeType is! String) {
    throw const FormatException('clipboard image mimeType must be a string');
  }
  if (bytes is! Uint8List || bytes.isEmpty) {
    throw const FormatException('clipboard image bytes must be non-empty');
  }
  return _pastedImagePayloadFromBytes(
    mimeType: mimeType,
    bytes: bytes,
    index: index,
  );
}

/// Builds one runtime attachment payload from image bytes.
PastedImageAttachmentPayload _pastedImagePayloadFromBytes({
  required String mimeType,
  required Uint8List bytes,
  required int index,
}) {
  final normalizedMimeType = mimeType.trim().toLowerCase();
  final extension = _extensionForImageMimeType(normalizedMimeType);
  final timestamp = DateTime.now().millisecondsSinceEpoch;
  final fileName = 'pasted_image_${timestamp}_$index.$extension';
  return PastedImageAttachmentPayload.fromBytes(
    fileName: fileName,
    mimeType: normalizedMimeType,
    bytes: bytes,
  );
}

/// Returns the file extension for a supported pasted-image MIME type.
String _extensionForImageMimeType(String mimeType) {
  return switch (mimeType) {
    'image/png' => 'png',
    'image/jpeg' || 'image/jpg' => 'jpg',
    'image/webp' => 'webp',
    'image/gif' => 'gif',
    'image/bmp' => 'bmp',
    'image/heic' => 'heic',
    'image/heif' => 'heif',
    'image/tiff' => 'tiff',
    'image/svg+xml' => 'svg',
    'image/x-icon' => 'ico',
    _ => throw ArgumentError.value(
      mimeType,
      'mimeType',
      'Unsupported pasted image MIME type',
    ),
  };
}
