import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:operit2/core/host/HostInteractionProfile.dart';
import 'package:operit2/ui/common/components/AdaptiveSidePanel.dart';
import 'package:operit2/ui/features/chat/components/workspace/WorkspaceLayoutMetrics.dart';
import 'package:operit2/ui/window/OperitWindowPlatform.dart';

/// Verifies native device classification reaches shared UI defaults.
void main() {
  TestWidgetsFlutterBinding.ensureInitialized();
  const channel = MethodChannel('operit/runtime');
  final ohos = TargetPlatform.values.singleWhere(
    (value) => value.name == 'ohos',
  );

  tearDown(() {
    TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger
        .setMockMethodCallHandler(channel, null);
    HostInteraction.debugProfile = null;
  });

  for (final mode in <String>['desktop', 'touch']) {
    testWidgets(
      'OHOS $mode uses native interaction without enabling desktop window APIs',
      (tester) async {
        final calls = <String>[];
        TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger
            .setMockMethodCallHandler(channel, (call) async {
              calls.add(call.method);
              return mode;
            });
        await HostInteraction.initialize();
        expect(calls, ['hostInteractionMode']);
        expect(operitUsesDesktopLayout, mode == 'desktop');
        expect(
          workspaceSidePanelLayout,
          mode == 'desktop' ? SidePanelLayout.split : SidePanelLayout.overlay,
        );
        expect(operitSupportsDesktopMultiWindow, isFalse);
        expect(await readOperitWindowArguments(), isNotNull);
        expect(calls, ['hostInteractionMode']);
      },
      variant: TargetPlatformVariant.only(ohos),
    );
  }

  test('invalid host metadata is rejected', () async {
    TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger
        .setMockMethodCallHandler(channel, (_) async => 'unknown');
    await expectLater(HostInteraction.readOhosProfile(), throwsStateError);
  });
}
