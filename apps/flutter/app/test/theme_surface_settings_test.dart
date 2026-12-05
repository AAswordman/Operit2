import 'dart:convert';
import 'dart:typed_data';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:operit2/l10n/generated/app_localizations.dart';
import 'package:operit2/ui/features/settings/appearance/ThemeSurfaceSettingsDialog.dart';
import 'package:operit_ui/operit_ui.dart';

/// Covers independent materials, explicit dialog commits, and private sidebar images.
void main() {
  test('defaults stay normal and custom choices survive normal mode', () {
    final json = ThemePreferenceDefaults.snapshot.toJson();
    expect(json['transparentSurfaceEnabled'], false);
    for (final region in ThemeSurfaceRegion.values) {
      expect(
        ThemePreferenceDefaults.snapshot.surfaceStyleFor(region),
        ThemeSurfaceStyle.normal,
      );
    }
    json.addAll({
      'transparentSurfaceEnabled': true,
      'inputSurfaceStyle': 'liquidGlass',
      'userBubbleSurfaceStyle': 'frosted',
      'sidebarBackgroundColor': 0xff123456,
      'useSidebarBackgroundImage': true,
      'sidebarBackgroundImageUri': 'vfs://sidebar.png',
      'sidebarBackgroundImageOpacity': 0.65,
    });
    final custom = ThemePreferenceSnapshot.fromJson(json);
    expect(
      custom.surfaceStyleFor(ThemeSurfaceRegion.input),
      ThemeSurfaceStyle.liquidGlass,
    );
    expect(
      custom.surfaceStyleFor(ThemeSurfaceRegion.userBubble),
      ThemeSurfaceStyle.frosted,
    );
    expect(
      custom.surfaceStyleFor(ThemeSurfaceRegion.aiBubble),
      ThemeSurfaceStyle.normal,
    );
    expect(ThemePreferenceSnapshot.fromJson(custom.toJson()).toJson(), json);
    final normal = ThemePreferenceSnapshot.fromJson(
      custom.toJson()..['transparentSurfaceEnabled'] = false,
    );
    expect(
      normal.surfaceStyleFor(ThemeSurfaceRegion.input),
      ThemeSurfaceStyle.normal,
    );
    expect(
      normal.configuredSurfaceStyleFor(ThemeSurfaceRegion.input),
      ThemeSurfaceStyle.liquidGlass,
    );
    expect(normal.sidebarBackgroundImageUri, custom.sidebarBackgroundImageUri);
  });

  testWidgets(
    'cancel discards the draft and save commits all regions atomically',
    (tester) async {
      tester.view.physicalSize = const Size(390, 844);
      tester.view.devicePixelRatio = 1;
      addTearDown(tester.view.resetPhysicalSize);
      addTearDown(tester.view.resetDevicePixelRatio);
      final saves = <Map<String, Object?>>[];
      await _pumpEditor(tester, saves.add);
      await tester.tap(find.text('Open'));
      await tester.pumpAndSettle();
      final sidebar = find.byKey(const ValueKey('sidebarSurfaceStyle'));
      await tester.tap(find.descendant(of: sidebar, matching: find.text('磨砂')));
      await tester.tap(find.text('取消'));
      await tester.pumpAndSettle();
      expect(saves, isEmpty);
      await tester.tap(find.text('Open'));
      await tester.pumpAndSettle();
      await tester.tap(
        find.descendant(of: sidebar, matching: find.text('液态玻璃')),
      );
      final input = find.byKey(const ValueKey('inputSurfaceStyle'));
      await tester.ensureVisible(input);
      await tester.tap(find.descendant(of: input, matching: find.text('磨砂')));
      await tester.tap(find.text('保存'));
      await tester.pumpAndSettle();
      expect(saves, hasLength(1));
      expect(saves.single, {
        'transparentSurfaceEnabled': true,
        for (final region in ThemeSurfaceRegion.values)
          region.jsonKey: switch (region) {
            ThemeSurfaceRegion.sidebar => 'liquidGlass',
            ThemeSurfaceRegion.input => 'frosted',
            _ => 'normal',
          },
      });
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'normal sidebar keeps its theme color over the global background image',
    (tester) async {
      final snapshot = ThemePreferenceSnapshot.fromJson(
        ThemePreferenceDefaults.snapshot.toJson()..addAll({
          'useBackgroundImage': true,
          'backgroundImageUri': 'background.png',
        }),
      );
      final scheme = ColorScheme.fromSeed(seedColor: Colors.blue);
      final color = ThemeDrawerPalette.fromScheme(
        scheme,
        transparentSurface: false,
      ).containerColor;
      await tester.pumpWidget(
        ThemeDesktopSidebarSurface(
          snapshot: snapshot,
          color: color,
          child: const SizedBox.expand(),
        ),
      );
      final fill = tester.widget<DecoratedBox>(find.byType(DecoratedBox));
      expect((fill.decoration as BoxDecoration).color, color);
    },
  );

  testWidgets(
    'sidebar image fits the preview in scrollable background settings',
    (tester) async {
      final bytes = Uint8List.fromList(
        base64Decode(
          'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+aD1sAAAAASUVORK5CYII=',
        ),
      );
      final snapshot = ThemePreferenceSnapshot.fromJson(
        ThemePreferenceDefaults.snapshot.toJson()..addAll({
          'useSidebarBackgroundImage': true,
          'sidebarBackgroundImageUri': 'sidebar.png',
          'sidebarBackgroundImageOpacity': 0.4,
          'sidebarBackgroundColor': 0xff123456,
        }),
      );
      await tester.pumpWidget(
        MaterialApp(
          home: ThemeAssetScope(
            resolver: MemoryThemeAssetResolver({'sidebar.png': bytes}),
            child: ListView(
              children: [
                Align(
                  alignment: AlignmentDirectional.centerStart,
                  child: SizedBox(
                    width: 240,
                    child: ThemeDesktopSidebarSurface(
                      snapshot: snapshot,
                      color: Colors.white,
                      child: const SizedBox(height: 96),
                    ),
                  ),
                ),
                const Text('Sidebar image options'),
              ],
            ),
          ),
        ),
      );
      await tester.pumpAndSettle();
      final image = find.byType(ResolvedThemeImage);
      expect(image, findsOneWidget);
      expect(tester.getSize(image), const Size(240, 96));
      expect(find.byType(LiquidGlassSurface), findsNothing);
      expect(find.byType(BackdropFilter), findsNothing);
      expect(find.text('Sidebar image options').hitTestable(), findsOneWidget);
      expect(tester.takeException(), isNull);
    },
  );

  for (final style in ThemeSurfaceStyle.values) {
    for (final inputStyle in ['agent', 'classic', 'bubble']) {
      testWidgets('$inputStyle renders the selected $style material', (
        tester,
      ) async {
        if (style == ThemeSurfaceStyle.liquidGlass) {
          await tester.runAsync(prepareLiquidGlass);
        }
        await tester.pumpWidget(
          MaterialApp(
            home: LiquidGlassBackdrop(
              background: const ColoredBox(color: Colors.blue),
              child: Center(
                child: SizedBox(
                  width: 320,
                  child: inputStyle == 'bubble'
                      ? BubbleSurface(
                          color: Colors.white,
                          surfaceStyle: style,
                          borderRadius: BorderRadius.circular(16),
                          child: const SizedBox(height: 60),
                        )
                      : ThemeComposerCard(
                          inputStyle: inputStyle,
                          floating: true,
                          surfaceStyle: style,
                          child: const SizedBox(height: 60),
                        ),
                ),
              ),
            ),
          ),
        );
        await tester.pumpAndSettle();
        expect(
          find.byType(LiquidGlassSurface),
          style == ThemeSurfaceStyle.liquidGlass
              ? findsOneWidget
              : findsNothing,
        );
        expect(
          find.byType(BackdropFilter),
          style == ThemeSurfaceStyle.frosted ? findsOneWidget : findsNothing,
        );
        expect(tester.takeException(), isNull);
      });
    }
  }
}

/// Opens the production dialog with a recording persistence callback.
Future<void> _pumpEditor(
  WidgetTester tester,
  void Function(Map<String, Object?>) save,
) async {
  await tester.pumpWidget(
    MaterialApp(
      locale: const Locale('zh'),
      localizationsDelegates: AppLocalizations.localizationsDelegates,
      supportedLocales: AppLocalizations.supportedLocales,
      home: Builder(
        builder: (context) => Scaffold(
          body: TextButton(
            onPressed: () => showDialog<void>(
              context: context,
              builder: (_) => ThemeSurfaceSettingsDialog(
                snapshot: ThemePreferenceDefaults.snapshot,
                onSave: (fields) async => save(fields),
              ),
            ),
            child: const Text('Open'),
          ),
        ),
      ),
    ),
  );
}
