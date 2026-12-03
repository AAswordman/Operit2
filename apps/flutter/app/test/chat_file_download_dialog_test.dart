import 'dart:io';
import 'dart:ui' as ui;

import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:operit_ui/operit_ui.dart';
import 'package:operit2/l10n/generated/app_localizations.dart';
import 'package:operit2/ui/features/chat/components/ChatFileDownloadDialog.dart';

/// Captures the actual production widget, including the application's theme.
/// Set WORKSPACE_SYNC_SCREENSHOTS to an output directory to export PNGs.
void main() {
  final output = Platform.environment['WORKSPACE_SYNC_SCREENSHOTS'];
  setUpAll(() async {
    if (output == null) return;
    for (final (family, path) in [
      ('PreviewSans', '/System/Library/Fonts/Supplemental/Arial.ttf'),
      ('PreviewCJK', '/System/Library/Fonts/STHeiti Light.ttc'),
      (
        'MaterialIcons',
        '${Platform.environment['FLUTTER_ROOT']!}/bin/cache/artifacts/material_fonts/MaterialIcons-Regular.otf',
      ),
    ]) {
      final loader = FontLoader(family);
      loader.addFont(
        Future.value(ByteData.sublistView(await File(path).readAsBytes())),
      );
      await loader.load();
    }
  });

  for (final (label, size, scale, locale, brightness) in [
    ('mobile', const Size(390, 844), 1.0, 'zh', Brightness.light),
    ('desktop', const Size(900, 700), 1.0, 'zh', Brightness.light),
    ('mobile-dark', const Size(390, 844), 1.0, 'zh', Brightness.dark),
    ('narrow-large-text', const Size(320, 568), 2.0, 'zh', Brightness.light),
    ('english', const Size(360, 640), 1.5, 'en', Brightness.light),
    ('french', const Size(390, 844), 1.0, 'fr', Brightness.light),
  ]) {
    for (final consent in [false, true]) {
      testWidgets('$label preserves download consent: $consent', (
        tester,
      ) async {
        final previousShadows = debugDisableShadows;
        if (output != null) debugDisableShadows = false;
        try {
          tester.view.physicalSize = size;
          tester.view.devicePixelRatio = 1;
          addTearDown(tester.view.resetPhysicalSize);
          addTearDown(tester.view.resetDevicePixelRatio);
          final screenshot = GlobalKey();
          bool? result;
          final scheme = ColorScheme.fromSeed(
            seedColor: const Color(0xFF3B82F6),
            brightness: brightness,
          );
          final theme = buildOperitThemeData(
            scheme,
            ThemePreferenceDefaults.snapshot,
            fontFamily: output == null ? 'Ahem' : 'PreviewSans',
            fontFamilyFallback: output == null
                ? const []
                : const ['PreviewCJK'],
          );
          await tester.pumpWidget(
            RepaintBoundary(
              key: screenshot,
              child: MaterialApp(
                debugShowCheckedModeBanner: false,
                theme: theme,
                locale: Locale(locale),
                localizationsDelegates: AppLocalizations.localizationsDelegates,
                supportedLocales: AppLocalizations.supportedLocales,
                builder: (context, child) => MediaQuery(
                  data: MediaQuery.of(
                    context,
                  ).copyWith(textScaler: TextScaler.linear(scale)),
                  child: child!,
                ),
                home: Scaffold(
                  backgroundColor: scheme.surface,
                  body: Builder(
                    builder: (context) => Center(
                      child: TextButton(
                        onPressed: () async {
                          result = await showDialog<bool>(
                            context: context,
                            builder: (_) => const ChatFileDownloadDialog(
                              downloadBytes: 24800000,
                              fileCount: 36,
                            ),
                          );
                        },
                        child: const Text('Open'),
                      ),
                    ),
                  ),
                ),
              ),
            ),
          );
          await tester.tap(find.text('Open'));
          await tester.pumpAndSettle();
          expect(tester.takeException(), isNull);
          expect(find.text('24.80 MB'), findsOneWidget);
          expect(
            result,
            isNull,
            reason: 'Rendering a preview must never grant consent',
          );
          if (output != null && consent && scale == 1) {
            await tester.runAsync(() async {
              final boundary =
                  screenshot.currentContext!.findRenderObject()!
                      as RenderRepaintBoundary;
              final image = await boundary.toImage(pixelRatio: 2);
              final png = await image.toByteData(
                format: ui.ImageByteFormat.png,
              );
              await Directory(output).create(recursive: true);
              await File(
                '$output/$label.png',
              ).writeAsBytes(png!.buffer.asUint8List());
              image.dispose();
            });
          }
          final action = consent
              ? find.byType(FilledButton)
              : find.byType(TextButton).last;
          await tester.ensureVisible(action);
          await tester.tap(action);
          await tester.pumpAndSettle();
          expect(result, consent);
          expect(find.byType(ChatFileDownloadDialog), findsNothing);
          expect(tester.takeException(), isNull);
        } finally {
          debugDisableShadows = previousShadows;
        }
      });
    }
  }
}
