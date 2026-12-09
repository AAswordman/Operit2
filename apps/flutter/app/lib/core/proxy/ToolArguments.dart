// ignore_for_file: file_names

import 'dart:convert';

import 'generated/CoreProxyModels.g.dart';

/// Projects typed arguments only at explicit text export and presentation boundaries.
extension ToolArgumentPresentation on ToolArgumentValue {
  /// Restores a plain value when the caller explicitly requests a text projection.
  Object? toPlainValue() => switch (tag) {
    'string' => text,
    'number' => number!,
    'boolean' => enabled,
    'array' => items.map((item) => item.toPlainValue()).toList(growable: false),
    'object' => fields!.values.map(
      (key, item) => MapEntry(key, item.toPlainValue()),
    ),
    'null' => null,
    _ => throw StateError('Unknown tool argument kind: $tag'),
  };

  /// Formats a parameter without interpreting its text as markup.
  String toDisplayText() => tag == 'string' ? text : jsonEncode(toPlainValue());
}
