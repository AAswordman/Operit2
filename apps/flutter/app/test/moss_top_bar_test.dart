import 'dart:typed_data';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:operit2/core/bridge/OperitRuntimeBridge.dart';
import 'package:operit2/core/link/CoreLinkCodec.dart';
import 'package:operit2/core/link/CoreLinkProtocol.dart';
import 'package:operit2/core/proxy/generated/CoreProxyClients.g.dart';
import 'package:operit2/data/preferences/UserPreferencesManager.dart';
import 'package:operit2/l10n/generated/app_localizations.dart';
import 'package:operit2/ui/features/moss/MossAvatar.dart';
import 'package:operit2/ui/features/moss/MossScreen.dart';
import 'package:operit2/ui/main/TopBarController.dart';
import 'package:operit2/ui/main/screens/OperitScreens.dart';
import 'package:operit2/ui/theme/OperitTheme.dart';

void main() {
  test('MossScreenRoute owns its transparent top bar at any width', () {
    final route = MossScreenRoute(onOpenDeviceSettings: () {});
    expect(route.ownsTopBar(360), isTrue);
    expect(route.ownsTopBar(1280), isTrue);
  });

  testWidgets('large avatar stays above one line of text on a narrow screen', (
    tester,
  ) async {
    final clients = GeneratedCoreProxyClients(_StubMossBridge());
    final avatar = MossAvatarController(clients);
    addTearDown(avatar.dispose);
    const title = 'MOSS 的名字很长也不能把按钮挤出屏幕';
    tester.view.devicePixelRatio = 1;
    tester.view.physicalSize = const Size(320, 600);
    addTearDown(tester.view.resetDevicePixelRatio);
    addTearDown(tester.view.resetPhysicalSize);
    await tester.pumpWidget(
      MaterialApp(
        home: Scaffold(
          body: Builder(
            builder: (context) => MediaQuery(
              data: MediaQuery.of(
                context,
              ).copyWith(textScaler: TextScaler.linear(2)),
              child: TopBarShellScope(
                canGoBack: true,
                onGoBack: () {},
                useTabletLayout: false,
                isTabletSidebarExpanded: false,
                onNavigationButtonPressed: () {},
                appBarEntries: const [],
                onAppBarEntrySelected: (_) {},
                child: MossChatHeader(
                  avatar: avatar,
                  title: title,
                  clients: clients,
                  onUsage: null,
                  onOnboarding: null,
                  onOpenDeviceSettings: () {},
                ),
              ),
            ),
          ),
        ),
      ),
    );
    final photo = tester.getRect(find.byType(MossAvatarSlot));
    final name = tester.getRect(find.text(title));
    final header = tester.getRect(
      find.byKey(const ValueKey('moss-transparent-top-bar')),
    );
    expect(photo.width, 80);
    expect(photo.center.dx, closeTo(header.center.dx, .5));
    expect(name.top, greaterThanOrEqualTo(photo.bottom));
    expect(name.bottom, lessThanOrEqualTo(header.bottom));
    expect(tester.widget<Text>(find.text(title)).maxLines, 1);
    expect(
      name.left,
      greaterThan(
        tester
            .getTopRight(
              find.byKey(const ValueKey('moss-floating-sidebar-toggle')),
            )
            .dx,
      ),
    );
    expect(tester.takeException(), isNull);
  });

  testWidgets(
    'MOSS header preserves sidebar access and a focused device menu',
    (tester) async {
      var navigationPressed = 0;
      final bridge = _StubMossBridge();

      Widget host({required bool expanded}) => OperitTheme(
        initialThemePreferenceSnapshot:
            UserPreferencesManager.defaultThemePreferenceSnapshot,
        initialThemeIsReady: false,
        unconfiguredChildEnabled: true,
        hostInteractionHostsEnabled: false,
        child: MaterialApp(
          locale: const Locale('zh'),
          localizationsDelegates: AppLocalizations.localizationsDelegates,
          supportedLocales: AppLocalizations.supportedLocales,
          home: Scaffold(
            body: TopBarShellScope(
              canGoBack: false,
              onGoBack: () {},
              useTabletLayout: true,
              isTabletSidebarExpanded: expanded,
              onNavigationButtonPressed: () => navigationPressed++,
              appBarEntries: const [],
              onAppBarEntrySelected: (_) {},
              child: MossScreen(
                onOpenDeviceSettings: () {},
                clients: GeneratedCoreProxyClients(bridge),
              ),
            ),
          ),
        ),
      );

      await tester.pumpWidget(host(expanded: false));
      await tester.pump();
      expect(bridge.calls, ['localNodeId', 'ensureMossConversation']);
      expect(find.text('选择 moss 的执行服务器'), findsNothing);
      expect(
        find.byKey(const ValueKey('moss-context-unavailable')),
        findsNothing,
      );
      expect(find.byKey(const ValueKey('moss-context-usage')), findsNothing);

      final toggle = find.byKey(const ValueKey('moss-floating-sidebar-toggle'));
      expect(toggle, findsOneWidget);
      expect(find.text('moss'), findsOneWidget);
      final header = find.byKey(const ValueKey('moss-transparent-top-bar'));
      final surface = find.byKey(const ValueKey('moss-chat-surface'));
      expect(tester.getTopLeft(header).dy, tester.getTopLeft(surface).dy);
      final avatar = tester.getRect(find.byType(MossAvatarSlot));
      final name = tester.getRect(find.text('moss'));
      expect(avatar.width, 80);
      expect(name.center.dx, closeTo(avatar.center.dx, .5));
      expect(name.top, greaterThan(avatar.bottom));
      expect(name.height, lessThan(avatar.height / 3));
      expect(
        tester.getCenter(find.byKey(const ValueKey('moss-identity'))).dx,
        closeTo(tester.getCenter(surface).dx, .5),
      );
      await tester.tap(toggle);
      expect(navigationPressed, 1);

      final moreButton = find.byKey(const ValueKey('moss-more-menu-button'));
      expect(moreButton, findsOneWidget);
      await tester.tap(moreButton);
      await tester.pumpAndSettle();
      expect(find.byKey(const ValueKey('moss-identity')), findsOneWidget);
      expect(find.text('管理设备'), findsOneWidget);
      expect(
        find.byKey(const ValueKey('moss-more-menu-context')),
        findsNothing,
      );
      expect(bridge.calls, ['localNodeId', 'ensureMossConversation']);
      expect(find.text('协作设备'), findsNothing);
      expect(find.byKey(const ValueKey('moss-more-menu-growth')), findsNothing);

      await tester.tapAt(const Offset(10, 10));
      await tester.pumpAndSettle();

      await tester.pumpWidget(host(expanded: true));
      await tester.pump();
      expect(
        find.byKey(const ValueKey('moss-floating-sidebar-toggle')),
        findsNothing,
      );
      expect(find.text('moss'), findsOneWidget);
      expect(moreButton, findsOneWidget);

      await tester.tap(find.text('重试'));
      await tester.pumpAndSettle();
      expect(tester.takeException(), isNull);
      expect(bridge.calls, [
        'localNodeId',
        'ensureMossConversation',
        'localNodeId',
        'ensureMossConversation',
      ]);
    },
  );
}

class _StubMossBridge extends OperitRuntimeBridge {
  final calls = <String>[];

  @override
  Future<Uint8List> callBytes(CoreCallRequest request) async {
    calls.add(request.methodName);
    if (request.methodName == 'localNodeId') {
      return encodeCoreLink({'Ok': 'phone'});
    }
    expect(request.methodName, 'ensureMossConversation');
    expect(request.args, {'targetNodeId': 'phone'});
    // Keep the embedded chat outside this top-bar fixture.
    return encodeCoreLink({
      'Err': {
        'code': 'NOT_READY',
        'message': 'Fixture stopped after local initialization',
      },
    });
  }

  @override
  Future<CorePushSink> push(CorePushRequest request) {
    throw UnsupportedError('Push streams are not used in this test');
  }

  @override
  Future<CoreEvent> watchSnapshot(CoreWatchRequest request) {
    throw UnsupportedError('Watch snapshots are not used in this test');
  }

  @override
  Stream<CoreEvent> watchStream(CoreWatchRequest request) =>
      const Stream<CoreEvent>.empty();
}
