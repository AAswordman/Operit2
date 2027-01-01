// ignore_for_file: file_names

import 'package:flutter/widgets.dart';

/// Shares the host dialog policy with nested Markdown and cached node widgets.
class MarkdownDialogScope extends InheritedWidget {
  /// Applies the policy to this document only.
  const MarkdownDialogScope({
    super.key,
    required this.enabled,
    required super.child,
  });

  final bool enabled;

  /// Markdown outside a restricted document keeps its usual interactions.
  static bool enabledOf(BuildContext context) =>
      context
          .dependOnInheritedWidgetOfExactType<MarkdownDialogScope>()
          ?.enabled !=
      false;

  /// Updates existing controls when the document policy changes.
  @override
  bool updateShouldNotify(MarkdownDialogScope oldWidget) =>
      enabled != oldWidget.enabled;
}
