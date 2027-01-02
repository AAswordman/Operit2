import 'dart:convert';
import 'dart:io';
import 'dart:ui' show ImageByteFormat;

import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:operit_ui/operit_ui.dart';
import 'package:operit2/ui/features/packages/screens/ToolPkgComposeDslWebView.dart';
import 'package:operit2/ui/features/packages/screens/ToolPkgUiLauncherScreen.dart';

/// Native Character Cards tag form serialized by the production SDK.
/// Regenerate using `OPERIT_TAG_FIXTURE=/absolute/path` and entity-native.test.mjs.
void main() {
  setUpAll(() async {
    final loader = FontLoader('HarmonyOS Sans SC');
    for (final weight in ['Regular', 'Medium']) {
      loader.addFont(
        rootBundle.load('assets/fonts/HarmonyOS_Sans_SC_$weight.ttf'),
      );
    }
    await loader.load();
  });

  for (final scale in [1.0, 1.8, 2.0]) {
    testWidgets(
      'first tag field label fits the clipped viewport at scale $scale',
      (tester) async {
        final tree =
            jsonDecode(
                  File(
                    'test/fixtures/native_character_tag_form.json',
                  ).readAsStringSync(),
                )
                as Map<String, Object?>;
        final scheme = ColorScheme.fromSeed(
          seedColor: const Color(0xFFBBDEFB),
          brightness: Brightness.dark,
        );
        final snapshot = ThemePreferenceSnapshot.fromJson({
          ...ThemePreferenceDefaults.snapshot.toJson(),
          'fontScale': scale == 2.0 ? 1.3 : 1.0,
        });
        final changes = <Object?>[];
        const capture = ValueKey('tag-form-capture');
        await tester.pumpWidget(
          MaterialApp(
            theme: buildOperitThemeData(
              scheme,
              snapshot,
              fontFamily: 'HarmonyOS Sans SC',
              fontFamilyFallback: const [],
            ),
            home: Scaffold(
              backgroundColor: scheme.surface,
              body: Center(
                child: MediaQuery(
                  data: MediaQueryData(textScaler: TextScaler.linear(scale)),
                  child: RepaintBoundary(
                    key: capture,
                    child: SizedBox(
                      width: 320,
                      height: 400,
                      child: Material(
                        child: buildComposeDslLayoutForTest(
                          node: tree,
                          hostContext: ComposeDslWebViewHostContext(
                            packageName: 'com.operit.character_cards',
                            routeInstanceId: 'tag-form',
                            executionContextKey: 'tag-form',
                            dispatchAction: (_, [payload]) async {
                              changes.add(payload);
                              return null;
                            },
                            runtimeOptionsProvider: () => {},
                          ),
                          splitMarkdownContent: (_) async => [],
                          onTextInput: (_, text) async {
                            changes.add(text);
                            return null;
                          },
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
        final label = find.text('标签名称');
        expect(label, findsOneWidget);
        final item = find.byKey(
          const ValueKey<Object?>('entity-tag-body-item-0'),
        );
        final field = find.descendant(
          of: item,
          matching: find.byType(TextField),
        );
        final viewport = find.byKey(capture);
        final before = tester.getRect(label);
        final bound = tester.getRect(viewport);
        debugPrint('scale=$scale label=$before viewport=$bound');
        final path = Platform.environment['OPERIT_TAG_CAPTURE_DIR'];
        if (path != null) {
          await tester.runAsync(() async {
            final boundary = tester.renderObject<RenderRepaintBoundary>(
              viewport,
            );
            final image = await boundary.toImage(pixelRatio: 2);
            final bytes = await image.toByteData(format: ImageByteFormat.png);
            await Directory(path).create(recursive: true);
            await File(
              '$path/tag-$scale.png',
            ).writeAsBytes(bytes!.buffer.asUint8List());
            image.dispose();
          });
        }
        expect(
          before.top,
          greaterThanOrEqualTo(bound.top),
          reason: 'The floating label must not paint above the lazy viewport',
        );
        await tester.enterText(field, '你好');
        await tester.pumpAndSettle();
        expect(tester.widget<TextField>(field).controller!.text, '你好');
        expect(changes, contains('你好'));
        expect(tester.getRect(label).top, greaterThanOrEqualTo(bound.top));
        expect(tester.takeException(), isNull);
      },
    );
  }
}
