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

/// Compares immutable typed arguments without allocating serialized payloads.
bool sameToolCallArgumentsForDisplay(
  ToolCallArguments? left,
  ToolCallArguments? right,
) {
  if (identical(left, right)) return true;
  if (left == null || right == null) return false;
  final leftValues = left.values;
  final rightValues = right.values;
  if (identical(leftValues, rightValues)) return true;
  if (leftValues.length != rightValues.length) return false;
  for (final entry in leftValues.entries) {
    final other = rightValues[entry.key];
    if (other == null || !_sameToolArgumentForDisplay(entry.value, other)) {
      return false;
    }
  }
  return true;
}

bool _sameToolArgumentForDisplay(
  ToolArgumentValue left,
  ToolArgumentValue right,
) {
  if (identical(left, right)) return true;
  if (left.tag != right.tag) return false;
  switch (left.tag) {
    case 'string':
      return left.text == right.text;
    case 'number':
      // The displayed JSON distinguishes, for example, 1 from 1.0.
      return left.number.toString() == right.number.toString();
    case 'boolean':
      return left.enabled == right.enabled;
    case 'array':
      if (identical(left.items, right.items)) return true;
      if (left.items.length != right.items.length) return false;
      for (var i = 0; i < left.items.length; i++) {
        if (!_sameToolArgumentForDisplay(left.items[i], right.items[i])) {
          return false;
        }
      }
      return true;
    case 'object':
      return sameToolCallArgumentsForDisplay(left.fields, right.fields);
    case 'null':
      return true;
    default:
      return false;
  }
}
