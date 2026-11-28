import 'dart:convert';

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:webview_flutter_wkwebview/src/common/platform_webview.dart';
import 'package:webview_flutter_wkwebview/src/common/web_kit.g.dart';
import 'package:webview_flutter_wkwebview/src/common/webkit_constants.dart';

/// Checks the shared Apple boundary without requiring a native browser.
void main() {
  TestWidgetsFlutterBinding.ensureInitialized();

  for (final macOS in [false, true]) {
    group(macOS ? 'macOS' : 'iOS', () {
      late PlatformWebView webView;
      late List<String> scripts;
      Object? value;
      Object? failure;

      setUp(() {
        scripts = [];
        value = null;
        failure = null;

        /// Models the native JSON envelope and its separate error channel.
        Future<Object?> evaluate(String script) async {
          scripts.add(script);
          if (failure != null) throw failure!;
          return jsonEncode({'value': value});
        }

        webView = PlatformWebView.fromNativeWebView(
          macOS ? _MacWebView(evaluate) : _IosWebView(evaluate),
        );
      });

      test('decodes native values without changing the script', () async {
        for (final expected in [
          null,
          true,
          false,
          42,
          'null',
          '',
          '{"ok":true}',
          [1, null, 'two'],
          {'ok': true, 'value': null},
        ]) {
          value = expected;
          expect(await webView.evaluateJavaScript('window.value'), expected);
        }
        expect(scripts, everyElement('window.value'));
        expect(scripts, hasLength(9));
      });

      test('unsupported native completions resolve once to null', () async {
        failure = _evaluationError(
          WKErrorCode.javaScriptResultTypeIsUnsupported,
        );
        const script = 'window.updateMemoryGraph({});';
        expect(await webView.evaluateJavaScript(script), isNull);
        expect(scripts, [script]);
      });

      test(
        'execution and serialization failures keep the original error',
        () async {
          for (final error in [
            _evaluationError(WKErrorCode.javaScriptExceptionOccurred),
            _evaluationError(WKErrorCode.webContentProcessTerminated),
            _evaluationError(
              WKErrorCode.javaScriptResultTypeIsUnsupported,
              domain: 'OtherDomain',
            ),
            PlatformException(
              code: 'FWFUnsupportedJavaScriptResult',
              details: _NativeError(
                WKErrorCode.javaScriptResultTypeIsUnsupported,
                'WKErrorDomain',
              ),
            ),
            PlatformException(code: 'FWFEvaluateJavaScriptError'),
            StateError('Invalid native result'),
          ]) {
            failure = error;
            await expectLater(
              webView.evaluateJavaScript('throw new Error("failure")'),
              throwsA(same(error)),
            );
          }
          expect(scripts, hasLength(6));
        },
      );
    });
  }
}

/// Creates the NSError payload used by the production Pigeon error channel.
PlatformException _evaluationError(
  int code, {
  String domain = 'WKErrorDomain',
}) {
  return PlatformException(
    code: 'FWFEvaluateJavaScriptError',
    details: _NativeError(code, domain),
  );
}

/// Supplies a native error without registering a platform instance.
class _NativeError extends NSError {
  _NativeError(int code, String domain)
    : super.pigeon_detached(code: code, domain: domain, userInfo: {});
}

/// Supplies UIKit's native evaluation endpoint through the production adapter.
class _IosWebView extends UIViewWKWebView {
  _IosWebView(this.evaluate) : super.pigeon_detached();

  final Future<Object?> Function(String) evaluate;

  /// Returns the native completion or error for this script.
  @override
  Future<Object?> evaluateJavaScript(String script) => evaluate(script);
}

/// Supplies AppKit's native evaluation endpoint through the production adapter.
class _MacWebView extends NSViewWKWebView {
  _MacWebView(this.evaluate) : super.pigeon_detached();

  final Future<Object?> Function(String) evaluate;

  /// Returns the native completion or error for this script.
  @override
  Future<Object?> evaluateJavaScript(String script) => evaluate(script);
}
