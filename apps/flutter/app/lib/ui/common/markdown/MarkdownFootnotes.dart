// ignore_for_file: file_names

import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';

import '../interactions/MessagePressShield.dart';
import 'MarkdownDialogScope.dart';
import 'MarkdownNodeGrouper.dart';

import 'package:operit_ui/operit_ui.dart' show showOperitDialog;

/// Definitions belong to one Markdown document, including its nested surfaces.
class MarkdownFootnoteScope extends InheritedWidget {
  const MarkdownFootnoteScope({
    super.key,
    required this.definitions,
    required this.definitionBuilder,
    required super.child,
  });

  final Map<String, MarkdownNodeStable> definitions;
  final Widget Function(MarkdownNodeStable definition) definitionBuilder;

  static MarkdownFootnoteScope? maybeOf(BuildContext context) =>
      context.dependOnInheritedWidgetOfExactType<MarkdownFootnoteScope>();

  void open(BuildContext context, String label) {
    final definition = definitions[label];
    if (definition == null) return;
    showOperitDialog<void>(
      context: context,
      builder: (context) => MarkdownFootnoteScope(
        definitions: definitions,
        definitionBuilder: definitionBuilder,
        child: AlertDialog(
          title: Text('[$label]'),
          content: SizedBox(
            width: 480,
            child: SingleChildScrollView(
              child: SelectionArea(child: definitionBuilder(definition)),
            ),
          ),
          actions: [
            TextButton(
              onPressed: () => Navigator.of(context).pop(),
              child: Text(MaterialLocalizations.of(context).closeButtonLabel),
            ),
          ],
        ),
      ),
    );
  }

  @override
  bool updateShouldNotify(MarkdownFootnoteScope oldWidget) =>
      !mapEquals(definitions, oldWidget.definitions);
}

/// Resolves late-arriving definitions without rebuilding cached inline spans.
class MarkdownFootnoteReference extends StatelessWidget {
  const MarkdownFootnoteReference({
    super.key,
    required this.label,
    required this.style,
  });

  final String label;
  final TextStyle style;

  @override
  Widget build(BuildContext context) {
    final scope = MarkdownFootnoteScope.maybeOf(context);
    final definition = scope?.definitions[label];
    if (scope == null || definition == null) {
      return Text('[^$label]', style: style);
    }
    final enabled = MarkdownDialogScope.enabledOf(context);
    final fontSize = style.fontSize ?? 14;
    return Transform.translate(
      offset: Offset(0, -fontSize * .3),
      child: MessagePressShieldRegion(
        child: Semantics(
          button: enabled,
          label: '[$label]: ${definition.content}',
          child: Tooltip(
            message: definition.content,
            child: MouseRegion(
              cursor: enabled ? SystemMouseCursors.click : MouseCursor.defer,
              child: GestureDetector(
                behavior: HitTestBehavior.opaque,
                onTap: enabled ? () => scope.open(context, label) : null,
                child: Text(
                  '[$label]',
                  style: style.copyWith(
                    color: Theme.of(context).colorScheme.primary,
                    fontSize: fontSize * .7,
                    height: 1,
                    letterSpacing: 0,
                  ),
                ),
              ),
            ),
          ),
        ),
      ),
    );
  }
}
