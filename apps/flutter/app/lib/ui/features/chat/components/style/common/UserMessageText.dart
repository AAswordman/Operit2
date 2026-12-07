// ignore_for_file: file_names

import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';

/// Renders user text with selection gestures that coexist with the row menu.
class UserMessageText extends StatefulWidget {
  /// Creates the shared text body for both transcript styles.
  const UserMessageText(
    this.text, {
    super.key,
    this.style,
    required this.selectable,
  });

  final String text;
  final TextStyle? style;
  final bool selectable;

  /// Owns the selection for the lifetime of this text body.
  @override
  State<UserMessageText> createState() => _UserMessageTextState();
}

class _UserMessageTextState extends State<UserMessageText> {
  final _editableKey = GlobalKey<EditableTextState>();
  final _focusNode = FocusNode();
  late final _controller = TextEditingController(text: widget.text);
  late TapDownDetails _doubleTap;
  late TextPosition _dragStart;
  bool _showHandles = false;

  /// Discards the old selection when the displayed text changes.
  @override
  void didUpdateWidget(covariant UserMessageText oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (widget.text != oldWidget.text) {
      _controller.text = widget.text;
    }
    if (!widget.selectable) {
      _focusNode.unfocus();
    }
  }

  /// Releases the selection resources with the message row.
  @override
  void dispose() {
    _focusNode.dispose();
    _controller.dispose();
    super.dispose();
  }

  /// Updates the selection without scrolling the transcript to reveal a caret.
  void _selectDrag(Offset position) {
    final renderEditable = _editableKey.currentState!.renderEditable;
    _controller.selection = TextSelection(
      baseOffset: _dragStart.offset,
      extentOffset: renderEditable.getPositionForPoint(position).offset,
      affinity: _dragStart.affinity,
    );
  }

  /// Starts a mouse selection with keyboard copying available.
  void _startDrag(DragStartDetails details) {
    final editable = _editableKey.currentState!;
    _dragStart = editable.renderEditable.getPositionForPoint(
      details.globalPosition,
    );
    editable.hideToolbar();
    setState(() => _showHandles = false);
    _controller.selection = TextSelection.fromPosition(_dragStart);
    _focusNode.requestFocus();
  }

  /// Selects the tapped word and provides handles and a copy toolbar.
  void _selectWord() {
    final editable = _editableKey.currentState!;
    final showToolbar = _doubleTap.kind != PointerDeviceKind.mouse;
    setState(() => _showHandles = showToolbar);
    editable.renderEditable.selectWordsInRange(
      from: _doubleTap.globalPosition,
      cause: SelectionChangedCause.doubleTap,
    );
    if (showToolbar) editable.showToolbar();
  }

  /// Installs only the text gestures used in a selectable message row.
  @override
  Widget build(BuildContext context) {
    if (!widget.selectable) {
      return Text(widget.text, style: widget.style);
    }
    final defaults = DefaultTextStyle.of(context);
    final selectionStyle = DefaultSelectionStyle.of(context);
    final primary = Theme.of(context).colorScheme.primary;
    return GestureDetector(
      behavior: HitTestBehavior.translucent,
      onTap: _focusNode.unfocus,
      onDoubleTapDown: (details) => _doubleTap = details,
      onDoubleTap: _selectWord,
      child: GestureDetector(
        supportedDevices: const {PointerDeviceKind.mouse},
        dragStartBehavior: DragStartBehavior.down,
        onPanStart: _startDrag,
        onPanUpdate: (details) => _selectDrag(details.globalPosition),
        child: EditableText(
          key: _editableKey,
          controller: _controller,
          focusNode: _focusNode,
          style: defaults.style.merge(widget.style),
          textAlign: defaults.textAlign ?? TextAlign.start,
          textWidthBasis: defaults.textWidthBasis,
          textHeightBehavior: defaults.textHeightBehavior,
          readOnly: true,
          forceLine: false,
          maxLines: defaults.maxLines,
          rendererIgnoresPointer: true,
          scrollPhysics: const NeverScrollableScrollPhysics(),
          scrollPadding: EdgeInsets.zero,
          cursorColor: selectionStyle.cursorColor ?? primary,
          backgroundCursorColor: Colors.transparent,
          showCursor: false,
          cursorWidth: 0,
          showSelectionHandles: _showHandles,
          selectionColor:
              selectionStyle.selectionColor ?? primary.withAlpha(102),
          selectionControls: materialTextSelectionHandleControls,
          contextMenuBuilder: (context, editable) =>
              AdaptiveTextSelectionToolbar.editableText(
                editableTextState: editable,
              ),
        ),
      ),
    );
  }
}
