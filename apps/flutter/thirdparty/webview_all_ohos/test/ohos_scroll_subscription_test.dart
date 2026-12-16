import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:webview_all_ohos/src/ohos_webview_controller.dart';
import 'package:webview_platform_interface/webview_platform_interface.dart';

/// Verifies native scroll subscriptions through the real controller and channel.
void main() {
  TestWidgetsFlutterBinding.ensureInitialized();
  const host = MethodChannel('com.abandoft.webview_all_ohos/host_api');
  final messenger =
      TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger;
  final calls = <MethodCall>[];

  setUp(() {
    calls.clear();
    messenger.setMockMethodCallHandler(host, (call) async {
      calls.add(call);
      return null;
    });
  });
  tearDown(() => messenger.setMockMethodCallHandler(host, null));

  test(
    'ordinary browsing does not subscribe to native scroll events',
    () async {
      OhosWebViewController(const PlatformWebViewControllerCreationParams());
      await Future<void>.delayed(Duration.zero);
      expect(
        calls.where((call) => call.method == 'WebView.create'),
        hasLength(1),
      );
      expect(
        calls.where((call) => call.method == 'WebView.setScrollEventsEnabled'),
        isEmpty,
      );
    },
  );

  test(
    'adding and removing a listener configures the correct native view',
    () async {
      final controller = OhosWebViewController(
        const PlatformWebViewControllerCreationParams(),
      );
      final secondController = OhosWebViewController(
        const PlatformWebViewControllerCreationParams(),
      );
      await Future<void>.delayed(Duration.zero);
      final views = calls
          .where((call) => call.method == 'WebView.create')
          .toList();
      final firstId = (views[0].arguments as Map)['instanceId'];
      final secondId = (views[1].arguments as Map)['instanceId'];
      await controller.setOnScrollPositionChange((_) {});
      await secondController.setOnScrollPositionChange((_) {});
      await controller.setOnScrollPositionChange(null);
      final subscriptions = calls
          .where((call) => call.method == 'WebView.setScrollEventsEnabled')
          .map((call) => call.arguments)
          .toList();
      expect(subscriptions, [
        {'instanceId': firstId, 'enabled': true},
        {'instanceId': secondId, 'enabled': true},
        {'instanceId': firstId, 'enabled': false},
      ]);
    },
  );
}
