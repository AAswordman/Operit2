import 'dart:convert';

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:operit2/core/host/browser/RuntimeBrowserAutomationController.dart';
import 'package:operit2/core/host/browser/RuntimeBrowserSurfaceStream.dart';
import 'package:webview_all/webview_all.dart';
import 'package:webview_all_windows/src/windows_webview_api.g.dart';
import 'package:webview_all_windows/src/windows_webview_constants.dart';
import 'package:webview_all_windows/webview_all_windows.dart';
import 'package:webview_flutter_platform_interface/webview_flutter_platform_interface.dart';

/// Verifies headless viewport defaults and automation resize on Windows.
void main() {
  testWidgets(
    'compositor events publish compressed bytes without input or raw capture',
    (tester) async {
      await tester.runAsync(() async {
        await _mockWindowsSurface(tester);
        final calls = <MethodCall>[];
        tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
          const MethodChannel('$windowsWebViewChannelPrefix/123'),
          (call) async {
            calls.add(call);
            return null;
          },
        );
        final frames = <RuntimeBrowserSurfacePacket>[];
        final audiences = <List<String>>[];
        final errors = <Object>[];
        final browser = RuntimeBrowserAutomationController(
          controller: WebViewController(),
          onSurfaceFrame: (packet, _, viewers) async {
            frames.add(packet);
            audiences.add(viewers);
          },
          onSurfaceError: (error, _) async {
            errors.add(error);
          },
        );
        await browser.applyDefaultSurfaceSize();
        final descriptor =
            jsonDecode(
                  await browser.browserSurfaceDescriptor(
                    jsonEncode({
                      'transport': 'encodedStream',
                      'acceptedCodecs': ['image/jpeg'],
                    }),
                  ),
                )
                as Map<String, Object?>;
        expect(descriptor['codec'], 'image/jpeg');
        await browser.dispatchSurfaceInteraction(
          jsonEncode({'type': 'surfaceStart', 'viewerId': 'consumer::viewer'}),
        );
        expect(calls.single.method, 'startSurfaceStream');
        await tester.binding.defaultBinaryMessenger.handlePlatformMessage(
          '$windowsWebViewChannelPrefix/123/events',
          const StandardMethodCodec().encodeSuccessEnvelope({
            'type': 'surfaceStreamFrame',
            'value': jsonEncode({
              'sessionId': 17,
              'data': base64Encode([1, 2, 3]),
              'metadata': {'deviceWidth': 1280, 'deviceHeight': 720},
            }),
          }),
          (_) {},
        );
        await Future<void>.delayed(Duration.zero);
        expect(frames.single.data, [1, 2, 3]);
        expect(frames.single.width, 1280);
        expect(audiences.single, ['consumer::viewer']);
        expect(errors, isEmpty);
        expect(calls.map((call) => call.method), [
          'startSurfaceStream',
          'ackSurfaceStream',
        ]);
        await browser.dispatchSurfaceInteraction(
          jsonEncode({'type': 'surfaceStop', 'viewerId': 'consumer::viewer'}),
        );
        expect(calls.last.method, 'stopSurfaceStream');
        await browser.dispose();
      });
    },
    timeout: const Timeout(Duration(seconds: 20)),
  );

  testWidgets('headless sessions get a default viewport exactly once', (
    tester,
  ) async {
    final sizes = await _mockWindowsSurface(tester);
    final browser = RuntimeBrowserAutomationController(
      controller: WebViewController(),
      onSurfaceFrame: (_, _, _) async {},
      onSurfaceError: (_, _) async {},
    );
    await browser.applyDefaultSurfaceSize();
    expect(sizes, hasLength(1));
    expect(sizes.single.width, 1280);
    expect(sizes.single.height, 720);
    expect(sizes.single.scaleFactor, 1);
    await browser.applyDefaultSurfaceSize();
    expect(sizes, hasLength(1));
  });

  testWidgets('automation resize keeps the reported scale factor', (
    tester,
  ) async {
    final sizes = await _mockWindowsSurface(tester);
    final browser = RuntimeBrowserAutomationController(
      controller: WebViewController(),
      onSurfaceFrame: (_, _, _) async {},
      onSurfaceError: (_, _) async {},
    );
    await browser.dispatchSurfaceInteraction(
      jsonEncode({
        'type': 'resize',
        'width': 800,
        'height': 600,
        'scaleFactor': 1.25,
      }),
    );
    await browser.resizeViewport(const Size(400, 850));
    expect(sizes, hasLength(2));
    expect(sizes.last.width, 400);
    expect(sizes.last.height, 850);
    expect(sizes.last.scaleFactor, 1.25);
  });

  test('hosts with a fixed viewport reject automation resize', () async {
    final platform = _NonWindowsController();
    final browser = RuntimeBrowserAutomationController(
      controller: WebViewController.fromPlatform(platform),
      onSurfaceFrame: (_, _, _) async {},
      onSurfaceError: (_, _) async {},
    );
    await browser.applyDefaultSurfaceSize();
    await expectLater(
      browser.resizeViewport(const Size(400, 850)),
      throwsUnsupportedError,
    );
    expect(platform.calls, 0);
  });
}

/// Mocks the Windows WebView2 channels and records every surface size change.
Future<List<WindowsSizeData>> _mockWindowsSurface(WidgetTester tester) async {
  final messenger = tester.binding.defaultBinaryMessenger;
  final sizes = <WindowsSizeData>[];
  final previous = WebViewPlatform.instance;
  WindowsWebViewPlatform.registerWith();
  addTearDown(() {
    if (previous != null) WebViewPlatform.instance = previous;
  });
  for (final method in [
    'createWebView',
    'disposeWebView',
    'setPopupWindowPolicy',
    'setSize',
  ]) {
    final channel =
        'dev.flutter.pigeon.webview_all_windows.WindowsWebViewHostApi.$method';
    messenger.setMockMessageHandler(channel, (message) async {
      if (method == 'createWebView') {
        return WindowsWebViewHostApi.pigeonChannelCodec.encodeMessage([
          WindowsCreateWebViewResult(viewId: 123),
        ]);
      }
      if (method == 'setSize') {
        final args =
            WindowsWebViewHostApi.pigeonChannelCodec.decodeMessage(message)
                as List;
        sizes.add(args[1] as WindowsSizeData);
      }
      return WindowsWebViewHostApi.pigeonChannelCodec.encodeMessage([null]);
    });
    addTearDown(() => messenger.setMockMessageHandler(channel, null));
  }
  for (final channel in [
    const MethodChannel('$windowsWebViewChannelPrefix/123'),
    const MethodChannel('$windowsWebViewChannelPrefix/123/events'),
  ]) {
    messenger.setMockMethodCallHandler(channel, (_) async => null);
    addTearDown(() => messenger.setMockMethodCallHandler(channel, null));
  }
  return sizes;
}

class _NonWindowsController extends PlatformWebViewController {
  _NonWindowsController()
    : super.implementation(const PlatformWebViewControllerCreationParams());

  int calls = 0;

  @override
  Future<void> runJavaScript(String javaScript) async {
    calls++;
  }

  @override
  Future<Object?> runJavaScriptReturningResult(String javaScript) async {
    calls++;
    return null;
  }
}
