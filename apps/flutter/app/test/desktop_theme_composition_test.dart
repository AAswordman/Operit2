import 'dart:io';
import 'dart:ui' as ui;

import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:operit2/core/logging/ClientLogger.dart';
import 'package:operit2/core/proxy/generated/CoreProxyModels.g.dart' as core;
import 'package:operit2/l10n/generated/app_localizations.dart';
import 'package:operit2/ui/main/components/DrawerConversationState.dart';
import 'package:operit2/ui/main/layout/TabletLayout.dart';
import 'package:operit2/ui/main/layout/NavigationSidebarState.dart';
import 'package:operit2/ui/main/navigation/AppNavigationModels.dart';
import 'package:operit2/ui/theme/OperitTheme.dart';
import 'package:operit2/ui/window/DesktopWindowChrome.dart';
import 'package:operit_ui/operit_ui.dart';

import 'support/native_sidebar_bridge.dart';

const _globalColor = Color(0xffdf3270);
const _sidebarColor = Color(0xff1c72be);

/// Exercises the real desktop frame, rail, conversation pane, and their actual actions together.
void main() {
  setUp(ClientLogger.initialize);
  for (final style in ThemeSurfaceStyle.values) {
    for (final privateBackground in [false, true]) {
      testWidgets(
        'desktop keeps background and sidebar independent with $style buttons, private background: $privateBackground',
        (tester) async {
          debugDefaultTargetPlatformOverride = TargetPlatform.windows;
          addTearDown(() => debugDefaultTargetPlatformOverride = null);
          tester.view.physicalSize = const Size(1280, 800);
          tester.view.devicePixelRatio = 1;
          addTearDown(tester.view.resetPhysicalSize);
          addTearDown(tester.view.resetDevicePixelRatio);
          const channel = MethodChannel('operit/window_chrome');
          tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
            channel,
            (call) async => call.method == 'configure' ? 32.0 : null,
          );
          addTearDown(
            () => tester.binding.defaultBinaryMessenger
                .setMockMethodCallHandler(channel, null),
          );
          if (style == ThemeSurfaceStyle.liquidGlass) {
            await tester.runAsync(prepareLiquidGlass);
          }
          final snapshot = ThemePreferenceSnapshot.fromJson({
            ...ThemePreferenceDefaults.snapshot.toJson(),
            'themeMode': 'light',
            'useBackgroundImage': true,
            'backgroundImageUri': 'test-background',
            'backgroundImageOpacity': 1.0,
            if (privateBackground)
              'sidebarBackgroundColor': _sidebarColor.toARGB32(),
            'transparentSurfaceEnabled': true,
            'sidebarButtonSurfaceStyle': style.name,
          });
          final conversations = ValueNotifier(
            const DrawerConversationState(
              loading: false,
              currentChatId: 'selected',
              histories: [
                core.ChatHistoryListItem(
                  id: 'selected',
                  title: 'Actual conversation',
                  group: 'Group',
                  parentChatId: null,
                  updatedAt: '2026-12-03T00:00:00Z',
                  displayOrder: 0,
                  messageCount: 0,
                  workspaceId: null,
                  workspaceName: null,
                  locked: false,
                  pinned: false,
                ),
              ],
            ),
          );
          addTearDown(conversations.dispose);
          final boundary = GlobalKey();
          await tester.pumpWidget(
            MaterialApp(
              locale: const Locale('en'),
              localizationsDelegates: AppLocalizations.localizationsDelegates,
              supportedLocales: AppLocalizations.supportedLocales,
              home: OperitThemePreview(
                snapshot: snapshot,
                child: DesktopWindowChrome(
                  themeMode: ThemeMode.light,
                  lightColorScheme: ColorScheme.fromSeed(
                    seedColor: Colors.blue,
                  ),
                  darkColorScheme: ColorScheme.fromSeed(
                    seedColor: Colors.blue,
                    brightness: Brightness.dark,
                  ),
                  child: RepaintBoundary(
                    key: boundary,
                    child: ThemeBackground(
                      themePreferenceSnapshot: snapshot,
                      media: const ColoredBox(color: _globalColor),
                      child: DesktopWindowFrame(
                        snapshot: snapshot,
                        child: TabletLayout(
                          sidebarState: NavigationSidebarState(),
                          bridge: NativeSidebarBridge(),
                          selectedRouteId: 'native.ai_chat',
                          navigationEntries: const [
                            NavigationEntrySpec(
                              entryId: 'main.ai_chat',
                              routeId: 'native.ai_chat',
                              surface: NavigationSurface.mainSidebarAi,
                              title: 'Chat',
                              icon: Icons.chat_outlined,
                            ),
                            NavigationEntrySpec(
                              entryId: 'main.package_manager',
                              routeId: 'native.package_manager',
                              surface: NavigationSurface.mainSidebarSystem,
                              title: 'Packages',
                              icon: Icons.inventory_2_outlined,
                            ),
                            NavigationEntrySpec(
                              entryId: 'main.settings',
                              routeId: 'native.settings',
                              surface: NavigationSurface.mainSidebarSystem,
                              title: 'Settings',
                              icon: Icons.settings_outlined,
                            ),
                          ],
                          pluginSidebarEntries: const [],
                          drawerConversationState: conversations,
                          isTabletSidebarExpanded: true,
                          collapsedTabletSidebarWidth: 64,
                          onNavigationEntrySelected: (_) {},
                          onConversationActivated: () {},
                          onCollapseSidebar: () {},
                          content: const Scaffold(
                            body: Center(child: Text('Actual content area')),
                          ),
                        ),
                      ),
                    ),
                  ),
                ),
              ),
            ),
          );
          await tester.pumpAndSettle();
          expect(
            find.byType(ThemeDesktopSidebarSurface),
            findsNWidgets(privateBackground ? 2 : 1),
          );
          final create = find.byKey(const ValueKey('workspace-create-chat'));
          expect(create, findsOneWidget);
          for (final action in [
            create,
            find.byIcon(Icons.search_rounded),
            find.byIcon(Icons.chevron_left),
            find.byIcon(Icons.settings_outlined),
          ]) {
            expect(action, findsOneWidget);
            final surfaceFinder = find
                .ancestor(
                  of: action,
                  matching: find.byType(ThemeSidebarButtonSurface),
                )
                .first;
            final surface = tester.widget<ThemeSidebarButtonSurface>(
              surfaceFinder,
            );
            expect(surface.appearance.buttonSurfaceStyle, style);
            expect(
              find.descendant(
                of: surfaceFinder,
                matching: find.byType(LiquidGlassSurface),
              ),
              style == ThemeSurfaceStyle.liquidGlass
                  ? findsOneWidget
                  : findsNothing,
            );
            expect(
              find.descendant(
                of: surfaceFinder,
                matching: find.byType(BackdropFilter),
              ),
              style == ThemeSurfaceStyle.frosted
                  ? findsOneWidget
                  : findsNothing,
            );
          }
          final switchSurface = tester.widget<ThemeGlassSurface>(
            find
                .descendant(
                  of: find.byKey(
                    const ValueKey('chat-sidebar-segmented-switch'),
                  ),
                  matching: find.byType(ThemeGlassSurface),
                )
                .first,
          );
          expect(switchSurface.surfaceStyle, style);
          final image = await tester.runAsync(
            () =>
                (boundary.currentContext!.findRenderObject()!
                        as RenderRepaintBoundary)
                    .toImage(),
          );
          final data = await tester.runAsync(
            () => image!.toByteData(format: ui.ImageByteFormat.rawRgba),
          );

          /// Reads actual composed pixels, including opaque ancestor paint.
          Color pixel(int x, int y) {
            final offset = (y * image!.width + x) * 4;
            return Color.fromARGB(
              data!.getUint8(offset + 3),
              data.getUint8(offset),
              data.getUint8(offset + 1),
              data.getUint8(offset + 2),
            );
          }

          expect(
            pixel(1000, 650),
            _globalColor,
            reason: 'The desktop frame must not cover global background media',
          );
          final surroundColor = Color.alphaBlend(
            Theme.of(
              tester.element(find.byType(TabletLayout)),
            ).colorScheme.surfaceContainerLow.withValues(alpha: 0.28),
            _globalColor,
          );
          expect(
            pixel(32, 650),
            privateBackground ? _sidebarColor : surroundColor,
            reason:
                'The rail shares the surround unless its private background is configured',
          );
          expect(
            pixel(180, 650),
            privateBackground ? _sidebarColor : _globalColor,
            reason:
                'The expanded conversation pane owns the same sidebar color',
          );
          for (final point in [
            const Offset(1000, 16),
            const Offset(1278, 300),
            const Offset(600, 798),
          ]) {
            expect(
              pixel(point.dx.toInt(), point.dy.toInt()),
              surroundColor,
              reason:
                  'Caption, rail and outer edges share one surrounding material',
            );
          }
          final captureDir = Platform.environment['OPERIT_THEME_RENDER_DIR'];
          if (captureDir != null) {
            await tester.runAsync(() async {
              final png = await image!.toByteData(
                format: ui.ImageByteFormat.png,
              );
              await Directory(captureDir).create(recursive: true);
              await File(
                '$captureDir/desktop-${style.name}-${privateBackground ? "private" : "shared"}.png',
              ).writeAsBytes(png!.buffer.asUint8List());
            });
          }
          image!.dispose();
          expect(tester.takeException(), isNull);
          await tester.pumpWidget(const SizedBox.shrink());
          debugDefaultTargetPlatformOverride = null;
        },
      );
    }
  }
}
