import 'dart:convert';

import 'package:flutter_test/flutter_test.dart';
import 'package:operit2/core/browser/BrowserAutomationModels.dart';
import 'package:operit2/core/proxy/generated/CoreProxyModels.g.dart';

void main() {
  RuntimeHostInteractionBrowserAutomationPayload payload(String parameters) =>
      RuntimeHostInteractionBrowserAutomationPayload(
        requestId: 'request-1',
        toolName: 'browser_wait_for',
        parametersJson: parameters,
        requestedAtMillis: 1,
      );

  test('both browser request entry points preserve typed parameter values', () {
    final source = payload(jsonEncode({
      'time': 0.125,
      'width': 1024,
      'height': 640.5,
      'index': 1.0,
      'submit': false,
      'promptText': null,
      'selector': '  [data-type="42"]  ',
      'text': '001',
      'fields': [
        {'ref': 'id', 'value': '张三'},
      ],
      'values': '["original"]',
      'viewport': {'scale': 1.5},
    }));
    for (final request in [
      BrowserAutomationRequest.fromHostPayload(source),
      BrowserAutomationRequest.decode(jsonEncode(source.toJson()))!,
    ]) {
      expect(request.requestId, 'request-1');
      expect(request.toolName, 'browser_wait_for');
      expect(request.parameters, {
        'time': '0.125',
        'width': '1024',
        'height': '640.5',
        'index': '1',
        'submit': 'false',
        'selector': '  [data-type="42"]  ',
        'text': '001',
        'fields': '[{"ref":"id","value":"张三"}]',
        'values': '["original"]',
        'viewport': '{"scale":1.5}',
      });
    }
  });

  test('empty polls are distinct from invalid envelopes and parameters', () {
    expect(BrowserAutomationRequest.decode(null), isNull);
    expect(BrowserAutomationRequest.decode(' null '), isNull);
    expect(() => BrowserAutomationRequest.decode('{}'), throwsFormatException);
    for (final params in ['[]', '{"time":1e999}', '{"index":1.5}', 'null']) {
      final source = payload(params);
      expect(() => BrowserAutomationRequest.fromHostPayload(source),
          throwsFormatException);
      expect(() => BrowserAutomationRequest.decode(jsonEncode(source.toJson())),
          throwsFormatException);
    }
  });
}
