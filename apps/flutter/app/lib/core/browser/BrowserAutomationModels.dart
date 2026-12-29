// ignore_for_file: file_names

import 'dart:convert';

import '../proxy/generated/CoreProxyModels.g.dart';

class BrowserAutomationRequest {
  const BrowserAutomationRequest({
    required this.requestId,
    required this.toolName,
    required this.parameters,
  });

  final String requestId;
  final String toolName;
  final Map<String, String> parameters;

  factory BrowserAutomationRequest.fromHostPayload(
    RuntimeHostInteractionBrowserAutomationPayload payload,
  ) {
    return BrowserAutomationRequest(
      requestId: payload.requestId,
      toolName: payload.toolName,
      parameters: _parameters(payload.parametersJson),
    );
  }

  /// The owner consumes text, including JSON strings for fields and arrays.
  /// Keep literal strings intact and encode typed values exactly once.
  static Map<String, String> _parameters(String source) {
    final values = jsonDecode(source);
    if (values is! Map<String, Object?>) {
      throw const FormatException('Browser parameters must be a JSON object');
    }
    final result = <String, String>{};
    for (final entry in values.entries) {
      final value = entry.value;
      if (value == null) continue;
      if (value is num && !value.isFinite) {
        throw FormatException('Non-finite browser parameter: ${entry.key}');
      }
      if (entry.key == 'index' && value is num) {
        if (value != value.toInt()) {
          throw const FormatException('Browser tab index must be an integer');
        }
        result[entry.key] = value.toInt().toString();
      } else {
        result[entry.key] = value is String ? value : jsonEncode(value);
      }
    }
    return result;
  }

  static BrowserAutomationRequest? decode(String? responseText) {
    if (responseText == null) return null;
    final json = jsonDecode(responseText);
    if (json == null) return null;
    if (json case {
      'requestId': String requestId,
      'toolName': String toolName,
      'parametersJson': String parameters,
    }) {
      return BrowserAutomationRequest(
        requestId: requestId,
        toolName: toolName,
        parameters: _parameters(parameters),
      );
    }
    throw const FormatException('Invalid browser automation request');
  }
}

class BrowserAutomationResponse {
  const BrowserAutomationResponse({
    required this.requestId,
    required this.success,
    required this.result,
    this.error,
  });

  final String requestId;
  final bool success;
  final String result;
  final String? error;

  Map<String, Object?> toJson() {
    return <String, Object?>{
      'requestId': requestId,
      'success': success,
      'result': result,
      'error': error,
    };
  }
}
