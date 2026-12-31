import 'package:flutter/gestures.dart';
import 'package:flutter/services.dart' show TextInputAction;
import 'package:flutter/widgets.dart';
import 'package:flutter_miuix/miuix.dart';
import '../../l10n/AppLocalization.dart';

class OsEditor extends StatefulWidget {
  const OsEditor(
    this.controller,
    this.hint, {
    super.key,
    this.secret = false,
    this.multiline = false,
    this.focusNode,
    this.onChanged,
    this.onSend,
    this.autofocus = false,
  });
  final TextEditingController controller;
  final String hint;
  final bool secret, multiline, autofocus;
  final FocusNode? focusNode;
  final ValueChanged<String>? onChanged;
  final VoidCallback? onSend;
  @override
  State<OsEditor> createState() => _OsEditorState();
}

class _EditorGestures extends TextSelectionGestureDetectorBuilder {
  _EditorGestures(TextSelectionGestureDetectorBuilderDelegate delegate)
    : super(delegate: delegate);
  @override
  void onSingleTapUp(TapDragUpDetails details) {
    super.onSingleTapUp(details);
    editableText.requestKeyboard();
  }
}

class _OsEditorState extends State<OsEditor>
    implements TextSelectionGestureDetectorBuilderDelegate {
  @override
  final editableTextKey = GlobalKey<EditableTextState>();
  @override
  bool get forcePressEnabled => false;
  @override
  bool get selectionEnabled => true;
  late final _focus = widget.focusNode ?? FocusNode();
  late final _gestures = _EditorGestures(this);
  @override
  void dispose() {
    if (widget.focusNode == null) _focus.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final theme = MiuixTheme.of(context);
    final c = theme.colors;
    final text = theme.textStyles.main.copyWith(
      color: c.onSurface,
      height: 1.32,
    );
    return ListenableBuilder(
      listenable: Listenable.merge([_focus, widget.controller]),
      builder: (context, child) => AnimatedContainer(
        duration: const Duration(milliseconds: 180),
        curve: MiuixMotion.standardDecelerate,
        decoration: ShapeDecoration(
          color: c.surfaceContainerHigh,
          shape: MiuixSquircleBorder(
            cornerRadius: 22,
            side: BorderSide(
              width: 1.5,
              color: _focus.hasFocus ? c.primary : const Color(0x00000000),
            ),
          ),
        ),
        padding: const EdgeInsets.symmetric(horizontal: 15, vertical: 11),
        child: Stack(
          alignment: AlignmentDirectional.centerStart,
          children: [
            if (widget.controller.text.isEmpty)
              IgnorePointer(
                child: Text(
                  widget.hint,
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                  style: text.copyWith(color: c.onSurfaceSecondary),
                ),
              ),
            child!,
          ],
        ),
      ),
      child: Semantics(
        textField: true,
        label: widget.hint,
        child: _gestures.buildGestureDetector(
          behavior: HitTestBehavior.opaque,
          child: EditableText(
            key: editableTextKey,
            controller: widget.controller,
            focusNode: _focus,
            autofocus: widget.autofocus,
            rendererIgnoresPointer: true,
            style: text,
            obscureText: widget.secret,
            autocorrect: !widget.secret,
            enableSuggestions: !widget.secret,
            enableIMEPersonalizedLearning: !widget.secret,
            keyboardType: widget.multiline
                ? TextInputType.multiline
                : TextInputType.text,
            textInputAction: widget.onSend != null
                ? TextInputAction.send
                : widget.multiline
                ? TextInputAction.newline
                : TextInputAction.done,
            minLines: 1,
            maxLines: widget.multiline ? 6 : 1,
            cursorColor: c.primary,
            backgroundCursorColor: c.onSurfaceSecondary,
            selectionColor: c.primary.withValues(alpha: .25),
            cursorRadius: const Radius.circular(2),
            onChanged: widget.onChanged,
            onSubmitted: (_) => widget.onSend?.call(),
            contextMenuBuilder: (context, editor) {
              final l = context.l10n;
              final anchors = editor.contextMenuAnchors;
              return CustomSingleChildLayout(
                delegate: TextSelectionToolbarLayoutDelegate(
                  anchorAbove: anchors.primaryAnchor,
                  anchorBelow: anchors.secondaryAnchor ?? anchors.primaryAnchor,
                ),
                child: MiuixSurface(
                  cornerRadius: 18,
                  shadowElevation: 8,
                  child: Wrap(
                    children: [
                      if (editor.copyEnabled)
                        MiuixTextButton(
                          l.workspaceFileCopy,
                          onPressed: () => editor.copySelection(
                            SelectionChangedCause.toolbar,
                          ),
                        ),
                      if (editor.cutEnabled)
                        MiuixTextButton(
                          l.workspaceFileCut,
                          onPressed: () => editor.cutSelection(
                            SelectionChangedCause.toolbar,
                          ),
                        ),
                      MiuixTextButton(
                        l.workspaceFilePaste,
                        onPressed: () =>
                            editor.pasteText(SelectionChangedCause.toolbar),
                      ),
                      MiuixTextButton(
                        l.chatSelectionAll,
                        onPressed: () =>
                            editor.selectAll(SelectionChangedCause.toolbar),
                      ),
                    ],
                  ),
                ),
              );
            },
          ),
        ),
      ),
    );
  }
}
