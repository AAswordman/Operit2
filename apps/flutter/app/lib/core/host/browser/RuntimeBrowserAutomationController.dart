// ignore_for_file: file_names

import 'dart:async';
import 'dart:convert';
import 'dart:ui';

import 'package:flutter/gestures.dart';
import 'package:webview_all/webview_all.dart';
import 'package:webview_all_windows/webview_all_windows.dart';

import 'RuntimeBrowserFileUpload.dart';
import 'RuntimeBrowserDialogs.dart';
import 'RuntimeBrowserSurfaceStream.dart';

class RuntimeBrowserAutomationController {
  RuntimeBrowserAutomationController({
    required this.controller,
    required this.onSurfaceFrame,
    required this.onSurfaceError,
  });

  final WebViewController controller;
  final RuntimeBrowserDialogs dialogs = RuntimeBrowserDialogs();
  late final RuntimeBrowserFileUpload _fileUpload = RuntimeBrowserFileUpload(
    controller,
  );
  int _nextRunCodeId = 0;
  final Future<void> Function(RuntimeBrowserSurfacePacket, int, List<String>)
  onSurfaceFrame;
  final Future<void> Function(Object, List<String>) onSurfaceError;
  late final _surfaceStream = RuntimeBrowserSurfaceStream(
    start: _startSurfaceStream,
    stop: _stopSurfaceStream,
    publish: onSurfaceFrame,
    reportError: onSurfaceError,
  );
  StreamSubscription<String>? _surfaceSubscription;
  int _surfaceGeneration = 0;
  final List<Map<String, Object?>> _consoleMessages = <Map<String, Object?>>[];
  final List<Map<String, Object?>> _networkRequests = <Map<String, Object?>>[];
  Size? _surfaceSize;
  double _surfaceScaleFactor = 1;
  final Map<int, WindowsBrowserSurfacePointerButton> _pressedPointerButtons =
      <int, WindowsBrowserSurfacePointerButton>{};

  /// Dispatches a compositor surface interaction into the real WebView.
  Future<void> dispatchSurfaceInteraction(String payloadJson) async {
    final payload = jsonDecode(payloadJson);
    if (payload is! Map<String, Object?>) {
      throw StateError('Browser surface interaction is not a JSON object');
    }
    switch (payload['type']) {
      case 'surfaceStart':
        await _surfaceStream.attach(_readString(payload, 'viewerId'));
        return;
      case 'surfaceStop':
        await _surfaceStream.detach(_readString(payload, 'viewerId'));
        return;
      case 'surfaceFeedback':
        _surfaceStream.feedback(
          _readString(payload, 'viewerId'),
          _readInt(payload, 'sequence'),
        );
        return;
    }
    final platform = _requireWindowsController();
    await _dispatchSurfaceInteraction(platform, payload);
  }

  /// Resizes the owner WebView viewport for automation requests.
  Future<void> resizeViewport(Size size) async {
    final platform = _requireWindowsController();
    await platform.resizeBrowserSurface(size, _surfaceScaleFactor);
    _surfaceSize = size;
  }

  /// Gives sessions a usable viewport before any workspace view reports a size.
  Future<void> applyDefaultSurfaceSize() async {
    if (_surfaceSize != null) {
      return;
    }
    final platform = controller.platform;
    if (platform is! WindowsWebViewController) {
      return;
    }
    const size = Size(1280, 720);
    await platform.resizeBrowserSurface(size, _surfaceScaleFactor);
    _surfaceSize = size;
  }

  /// Dispatches one decoded compositor surface interaction.
  Future<void> _dispatchSurfaceInteraction(
    WindowsWebViewController platform,
    Map<String, Object?> payload,
  ) async {
    switch (payload['type'] as String?) {
      case 'batch':
        await _dispatchSurfaceInteractionBatch(platform, payload);
        return;
      case 'pointer':
        await _dispatchSurfacePointer(platform, payload);
        return;
      case 'resize':
        final size = Size(
          _readDouble(payload, 'width'),
          _readDouble(payload, 'height'),
        );
        final scaleFactor = _readDouble(payload, 'scaleFactor');
        await platform.resizeBrowserSurface(size, scaleFactor);
        _surfaceSize = size;
        _surfaceScaleFactor = scaleFactor;
        return;
      case 'cursor':
        await platform.moveBrowserSurfaceCursor(
          Offset(_readDouble(payload, 'x'), _readDouble(payload, 'y')),
        );
        return;
      case 'button':
        await platform.setBrowserSurfacePointerButton(
          _surfaceButton(payload['button']),
          isDown: payload['isDown'] as bool,
        );
        return;
      case 'scroll':
        await platform.scrollBrowserSurface(
          _readDouble(payload, 'dx'),
          _readDouble(payload, 'dy'),
        );
        return;
      case 'key':
        await platform.dispatchBrowserSurfaceKeyEvent(
          type: _readString(payload, 'keyEventType'),
          key: _readString(payload, 'key'),
          code: _readString(payload, 'code'),
          windowsVirtualKeyCode: _readInt(payload, 'windowsVirtualKeyCode'),
          nativeVirtualKeyCode: _readInt(payload, 'nativeVirtualKeyCode'),
          modifiers: _readInt(payload, 'modifiers'),
          text: payload['text'] as String?,
          unmodifiedText: payload['unmodifiedText'] as String?,
        );
        return;
      default:
        throw StateError('Unknown browser surface interaction');
    }
  }

  /// Dispatches one raw Flutter pointer event into the compositor surface.
  Future<void> _dispatchSurfacePointer(
    WindowsWebViewController platform,
    Map<String, Object?> payload,
  ) async {
    await platform.moveBrowserSurfaceCursor(
      Offset(_readDouble(payload, 'x'), _readDouble(payload, 'y')),
    );
    final eventType = _readString(payload, 'eventType');
    final pointer = _readInt(payload, 'pointer');
    switch (eventType) {
      case 'move':
        return;
      case 'down':
        final button = _surfaceButtonForRawButtons(
          _readInt(payload, 'buttons'),
        );
        _pressedPointerButtons[pointer] = button;
        await platform.setBrowserSurfacePointerButton(button, isDown: true);
        return;
      case 'up':
      case 'cancel':
        final button = _pressedPointerButtons.remove(pointer);
        if (button == null) {
          throw StateError(
            'Browser surface pointer ended before a button was pressed: '
            '$pointer',
          );
        }
        await platform.setBrowserSurfacePointerButton(button, isDown: false);
        return;
      default:
        throw StateError('Unknown browser surface pointer event: $eventType');
    }
  }

  /// Dispatches a decoded compositor surface interaction batch.
  Future<void> _dispatchSurfaceInteractionBatch(
    WindowsWebViewController platform,
    Map<String, Object?> payload,
  ) async {
    final interactions = payload['interactions'];
    if (interactions is! List<Object?>) {
      throw StateError('Browser surface interaction batch is not a list');
    }
    for (final item in interactions) {
      if (item is! Map<Object?, Object?>) {
        throw StateError('Browser surface batch item is not a JSON object');
      }
      final interaction = <String, Object?>{};
      for (final entry in item.entries) {
        final key = entry.key;
        if (key is! String) {
          throw StateError('Browser surface batch item key is not a string');
        }
        interaction[key] = entry.value;
      }
      await _dispatchSurfaceInteraction(platform, interaction);
    }
  }

  /// Captures the current owner compositor surface descriptor.
  Future<String> browserSurfaceDescriptor(String intentJson) async {
    final intent = _decodeSurfaceIntent(intentJson);
    final requestedTransport = _readString(intent, 'transport');
    switch (requestedTransport) {
      case 'encodedStream':
        final codecs = intent['acceptedCodecs'] as List<Object?>;
        if (!codecs.contains('image/jpeg')) {
          throw StateError(
            'Browser viewer must support JPEG compositor frames',
          );
        }
        _requireWindowsController();
        final size = _surfaceSize;
        return jsonEncode(<String, Object?>{
          'transport': 'encodedStream',
          'platform': 'windows',
          'streamId': _surfaceStreamId,
          'codec': 'image/jpeg',
          'width': size?.width ?? 0,
          'height': size?.height ?? 0,
        });
      default:
        throw StateError('Invalid browser surface transport');
    }
  }

  Future<String> pageState() async {
    final url = await controller.currentUrl();
    final title = await controller.getTitle();
    return jsonEncode(<String, Object?>{'url': url, 'title': title});
  }

  /// Evaluates page JavaScript while capturing automation-opened file choosers.
  Future<Object?> evaluate(String expression) {
    return _fileUpload.evaluate(expression);
  }

  /// Evaluates a page function while capturing its file chooser requests.
  Future<Object?> evaluateFunction(String function, {String? selector}) {
    final target = selector?.trim();
    if (target == null || target.isEmpty) {
      return evaluate('($function)()');
    }
    return evaluate('($function)(${_resolverScript(target)})');
  }

  /// Executes automation code as an async function body so snippets can use
  /// return and await; the WebView does not await Promises, so the result is
  /// collected from a page slot while the chooser capture stays active.
  Future<Object?> runCode(String code) {
    final id = '${identityHashCode(this)}-${_nextRunCodeId++}';
    return _fileUpload.capture(() async {
      await controller.runJavaScript(_runCodeKickoffScript(id, code));
      final elapsed = Stopwatch()..start();
      while (elapsed.elapsed < const Duration(seconds: 30)) {
        final state = _decodeRunCodeState(
          await controller.runJavaScriptReturningResult(_runCodePollScript(id)),
        );
        if (state == null) {
          throw StateError(
            'browser_run_code lost its result: the page navigated or the '
            'snippet failed to compile',
          );
        }
        if (state['pending'] == false) {
          final error = state['error'];
          if (error != null) throw StateError(error.toString());
          return _decodeRunCodeValue(state['value']);
        }
        await Future<void>.delayed(const Duration(milliseconds: 50));
      }
      try {
        await controller.runJavaScript(
          'delete (window.__operitRunCodeResults || {})["$id"];',
        );
      } catch (_) {
        // A disposed WebView must not hide the timeout error.
      }
      throw StateError('browser_run_code timed out after 30 seconds');
    });
  }

  /// Starts the snippet and records its eventual value or error in a page slot.
  String _runCodeKickoffScript(String id, String code) {
    return '''
(function() {
  const store = window.__operitRunCodeResults || (window.__operitRunCodeResults = {});
  const id = "$id";
  store[id] = { pending: true };
  const encode = (value) => {
    if (value === undefined) return null;
    const text = JSON.stringify(value);
    if (text === undefined) throw new TypeError('Result is not JSON serializable');
    return { json: text };
  };
  Promise.resolve((async function() {
$code
  })()).then((value) => encode(value)).then(
    (value) => { if (store[id]) store[id] = { pending: false, value }; },
    (error) => { if (store[id]) store[id] = { pending: false, error: String(error && error.message || error) }; }
  );
})()
''';
  }

  /// Reads and clears the snippet slot once the snippet has settled.
  String _runCodePollScript(String id) {
    return '''
(function() {
  const store = window.__operitRunCodeResults;
  const state = store && store["$id"];
  if (state && !state.pending) delete store["$id"];
  return JSON.stringify(state || null);
})()
''';
  }

  /// Decodes one polled slot state across WebView result representations.
  Map<String, Object?>? _decodeRunCodeState(Object? raw) {
    var value = raw;
    if (value is String) value = jsonDecode(value);
    if (value == null) return null;
    if (value is! Map<String, Object?>) {
      throw StateError('browser_run_code returned an invalid result state');
    }
    return value;
  }

  /// Restores the snippet value from its JSON or plain-text envelope.
  Object? _decodeRunCodeValue(Object? encoded) {
    if (encoded is Map<String, Object?>) {
      final json = encoded['json'];
      if (json is String) return jsonDecode(json);
      throw StateError('browser_run_code returned an invalid result value');
    }
    return encoded;
  }

  /// Uploads host-provided files or cancels the active page file chooser.
  Future<void> fileUpload(String filesJson) {
    return _fileUpload.upload(filesJson);
  }

  Future<Object?> snapshot() {
    return controller.runJavaScriptReturningResult(r'''
JSON.stringify((function() {
  const selector = 'a,button,input,textarea,select,[role]';
  const result = [];
  function collect(doc, framePath, originX, originY) {
    Array.from(doc.querySelectorAll(selector)).slice(0, 200).forEach(function(el, index) {
      const rect = el.getBoundingClientRect();
      const label = el.getAttribute('aria-label') || el.getAttribute('placeholder') || el.title || '';
      result.push({
        ref: framePath.concat([index]).join(':'),
        tag: el.tagName.toLowerCase(),
        role: el.getAttribute('role') || '',
        label: String(label).trim().slice(0, 160),
        text: (el.innerText || el.value || label || '').trim().slice(0, 160),
        x: Math.round(originX + rect.x),
        y: Math.round(originY + rect.y),
        width: Math.round(rect.width),
        height: Math.round(rect.height)
      });
    });
    Array.from(doc.querySelectorAll('iframe')).forEach(function(frame, frameIndex) {
      try {
        const rect = frame.getBoundingClientRect();
        if (frame.contentDocument) {
          collect(frame.contentDocument, framePath.concat(['f' + frameIndex]), originX + rect.x, originY + rect.y);
        }
      } catch (error) {}
    });
  }
  collect(document, ['el'], 0, 0);
  return result.slice(0, 300);
})())
''');
  }

  /// Clicks the exact target and captures any file chooser it opens.
  Future<void> click(String selector) {
    return _fileUpload.run("${_resolverScript(selector)}?.click();");
  }

  Future<void> type(String selector, String text) {
    return controller.runJavaScript('''
var el = ${_resolverScript(selector)};
if (el) {
  el.focus();
  el.value = ${jsonEncode(text)};
  el.dispatchEvent(new Event('input', { bubbles: true }));
  el.dispatchEvent(new Event('change', { bubbles: true }));
}
''');
  }

  Future<void> pressKey(String key) {
    return controller.runJavaScript('''
document.activeElement && document.activeElement.dispatchEvent(new KeyboardEvent('keydown', {
  key: ${jsonEncode(key)},
  bubbles: true
}));
''');
  }

  Future<void> scrollBy(int x, int y) {
    return controller.scrollBy(x, y);
  }

  void addConsoleMessage(JavaScriptConsoleMessage message) {
    _consoleMessages.insert(0, <String, Object?>{
      'level': message.level.name,
      'message': message.message,
      'createdAt': DateTime.now().toIso8601String(),
    });
    if (_consoleMessages.length > 300) {
      _consoleMessages.removeRange(300, _consoleMessages.length);
    }
  }

  String consoleMessages({String? level}) {
    final messages = level == null
        ? _consoleMessages
        : _consoleMessages
              .where((item) => item['level'] == level)
              .toList(growable: false);
    return jsonEncode(messages);
  }

  void addNetworkRequest(String rawMessage) {
    final message = jsonDecode(rawMessage) as Map<String, Object?>;
    _networkRequests.insert(0, <String, Object?>{
      ...message,
      'createdAt': DateTime.now().toIso8601String(),
    });
    if (_networkRequests.length > 300) {
      _networkRequests.removeRange(300, _networkRequests.length);
    }
  }

  String networkRequests() {
    return jsonEncode(_networkRequests);
  }

  String networkRequest(int index) {
    return jsonEncode(_networkRequests[index]);
  }

  Future<void> selectOption(String selector, List<String> values) {
    return controller.runJavaScript('''
var el = ${_resolverScript(selector)};
if (el) {
  const values = ${jsonEncode(values)};
  Array.from(el.options || []).forEach(function(option) {
    option.selected = values.indexOf(option.value) >= 0 || values.indexOf(option.text) >= 0;
  });
  el.dispatchEvent(new Event('input', { bubbles: true }));
  el.dispatchEvent(new Event('change', { bubbles: true }));
}
''');
  }

  Future<void> hover(String selector) {
    return controller.runJavaScript('''
var el = ${_resolverScript(selector)};
if (el) {
  const rect = el.getBoundingClientRect();
  el.dispatchEvent(new MouseEvent('mouseover', {
    bubbles: true,
    clientX: rect.left + rect.width / 2,
    clientY: rect.top + rect.height / 2
  }));
  el.dispatchEvent(new MouseEvent('mousemove', {
    bubbles: true,
    clientX: rect.left + rect.width / 2,
    clientY: rect.top + rect.height / 2
  }));
}
''');
  }

  Future<void> drag(String startSelector, String endSelector) {
    return controller.runJavaScript('''
var start = ${_resolverScript(startSelector)};
var end = ${_resolverScript(endSelector)};
if (start && end) {
  const startRect = start.getBoundingClientRect();
  const endRect = end.getBoundingClientRect();
  const startX = startRect.left + startRect.width / 2;
  const startY = startRect.top + startRect.height / 2;
  const endX = endRect.left + endRect.width / 2;
  const endY = endRect.top + endRect.height / 2;
  start.dispatchEvent(new MouseEvent('mousedown', {
    bubbles: true,
    clientX: startX,
    clientY: startY
  }));
  document.dispatchEvent(new MouseEvent('mousemove', {
    bubbles: true,
    clientX: endX,
    clientY: endY
  }));
  end.dispatchEvent(new MouseEvent('mouseup', {
    bubbles: true,
    clientX: endX,
    clientY: endY
  }));
  end.dispatchEvent(new DragEvent('drop', { bubbles: true }));
}
''');
  }

  Future<void> fillForm(Map<String, String> fields) async {
    for (final entry in fields.entries) {
      await type(entry.key, entry.value);
    }
  }

  Future<Object?> waitForText(String text) => _waitForText(text, present: true);

  Future<Object?> waitForTextGone(String text) =>
      _waitForText(text, present: false);

  /// Polls from the owner runtime so hidden page timers and native Promise
  /// return-value differences cannot stall a browser command.
  Future<bool> _waitForText(String text, {required bool present}) async {
    final stopwatch = Stopwatch()..start();
    const timeout = Duration(seconds: 10);
    final script =
        """
(function() {
  const found = !!document.body && document.body.innerText.includes(${jsonEncode(text)});
  return found === $present;
})()
""";
    while (stopwatch.elapsed < timeout) {
      final remaining = timeout - stopwatch.elapsed;
      Object? result;
      try {
        result = await controller
            .runJavaScriptReturningResult(script)
            .timeout(remaining);
      } on TimeoutException {
        return false;
      }
      if (result == true || result == 'true') return true;
      final pause = timeout - stopwatch.elapsed;
      if (pause <= Duration.zero) break;
      await Future<void>.delayed(
        pause < const Duration(milliseconds: 100)
            ? pause
            : const Duration(milliseconds: 100),
      );
    }
    return false;
  }

  String _resolverScript(String selectorOrRef) {
    final encoded = jsonEncode(selectorOrRef);
    return '''
(function() {
  const target = $encoded;
  const selector = 'a,button,input,textarea,select,[role]';
  const refParts = target.split(':');
  if (refParts[0] === 'el') {
    let doc = document;
    for (let index = 1; index < refParts.length - 1; index++) {
      const frameMatch = /^f(\\d+)\$/.exec(refParts[index]);
      if (!frameMatch) return null;
      const frame = Array.from(doc.querySelectorAll('iframe'))[Number(frameMatch[1])];
      if (!frame || !frame.contentDocument) return null;
      doc = frame.contentDocument;
    }
    return Array.from(doc.querySelectorAll(selector))[Number(refParts[refParts.length - 1])] || null;
  }
  return document.querySelector(target);
})()
''';
  }

  /// Returns the Windows controller required by compositor surface operations.
  WindowsWebViewController _requireWindowsController() {
    final platform = controller.platform;
    if (platform is! WindowsWebViewController) {
      throw StateError('Browser compositor surface requires Windows WebView');
    }
    return platform;
  }

  /// Decodes a browser surface display intent payload.
  Map<String, Object?> _decodeSurfaceIntent(String intentJson) {
    final payload = jsonDecode(intentJson);
    if (payload is! Map<String, Object?>) {
      throw StateError('Browser surface intent is not a JSON object');
    }
    return payload;
  }

  /// Returns the stable compositor stream identifier for this controller.
  String get _surfaceStreamId => 'browser-surface-${identityHashCode(this)}';

  /// Subscribes before enabling continuous compressed compositor output.
  Future<void> _startSurfaceStream() async {
    final platform = _requireWindowsController();
    final generation = ++_surfaceGeneration;
    _surfaceSubscription = platform.browserSurfaceStreamFrames.listen(
      (json) => unawaited(_acceptSurfaceFrame(platform, json, generation)),
      onError: (Object error) {
        if (generation == _surfaceGeneration) {
          unawaited(_surfaceStream.fail(error));
        }
      },
    );
    await platform.startBrowserSurfaceStream();
  }

  /// Converts CDP's local base64 once; remote Link carries only compressed bytes.
  Future<void> _acceptSurfaceFrame(
    WindowsWebViewController platform,
    String json,
    int generation,
  ) async {
    if (generation != _surfaceGeneration) return;
    try {
      final event = jsonDecode(json) as Map<String, Object?>;
      final metadata = event['metadata'] as Map<String, Object?>;
      final encoded = event['data'] as String;
      if (encoded.length >
          (RuntimeBrowserSurfaceStream.maxFrameBytes + 2) ~/ 3 * 4) {
        throw StateError('Browser compositor frame exceeds the binary budget');
      }
      _surfaceStream.offer(
        RuntimeBrowserSurfacePacket(
          base64Decode(encoded),
          (metadata['deviceWidth'] as num).round(),
          (metadata['deviceHeight'] as num).round(),
        ),
      );
      await platform.acknowledgeBrowserSurfaceStream(event['sessionId'] as int);
    } catch (error) {
      if (generation == _surfaceGeneration) await _surfaceStream.fail(error);
    }
  }

  /// Releases native capture even when the page is static.
  Future<void> _stopSurfaceStream() async {
    ++_surfaceGeneration;
    await _surfaceSubscription?.cancel();
    _surfaceSubscription = null;
    await _requireWindowsController().stopBrowserSurfaceStream();
  }

  /// Releases capture subscriptions together with pending browser dialogs.
  Future<void> dispose() async {
    dialogs.close();
    await _surfaceStream.close();
  }

  /// Reads a required numeric surface interaction field.
  double _readDouble(Map<String, Object?> payload, String key) {
    final value = payload[key];
    if (value is! num) {
      throw StateError(
        'Browser surface interaction field is not numeric: $key',
      );
    }
    return value.toDouble();
  }

  /// Reads a required integer surface interaction field.
  int _readInt(Map<String, Object?> payload, String key) {
    final value = payload[key];
    if (value is! num) {
      throw StateError(
        'Browser surface interaction field is not numeric: $key',
      );
    }
    return value.toInt();
  }

  /// Reads a required string surface interaction field.
  String _readString(Map<String, Object?> payload, String key) {
    final value = payload[key];
    if (value is! String) {
      throw StateError(
        'Browser surface interaction field is not a string: $key',
      );
    }
    return value;
  }

  /// Converts a serialized surface button index into the Windows enum.
  WindowsBrowserSurfacePointerButton _surfaceButton(Object? value) {
    if (value is! int ||
        value < 0 ||
        value >= WindowsBrowserSurfacePointerButton.values.length) {
      throw StateError('Browser surface pointer button is invalid');
    }
    return WindowsBrowserSurfacePointerButton.values[value];
  }

  /// Converts a raw Flutter pointer button mask into the Windows enum.
  WindowsBrowserSurfacePointerButton _surfaceButtonForRawButtons(int buttons) {
    switch (buttons) {
      case kPrimaryButton:
        return WindowsBrowserSurfacePointerButton.primary;
      case kSecondaryButton:
        return WindowsBrowserSurfacePointerButton.secondary;
      case kTertiaryButton:
        return WindowsBrowserSurfacePointerButton.tertiary;
      default:
        throw StateError('Invalid browser surface raw buttons: $buttons');
    }
  }
}
