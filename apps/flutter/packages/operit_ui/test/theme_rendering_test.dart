import 'dart:async';
import 'dart:convert';
import 'dart:ui' as ui;

import 'package:crypto/crypto.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_miuix/miuix.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:operit_ui/operit_ui.dart';

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();

  /// Produces a static image with cheap pixel storage for decoder size assertions.
  Future<Uint8List> png(int width, int height) async {
    final recorder = ui.PictureRecorder();
    Canvas(recorder).drawColor(Colors.blue, BlendMode.src);
    final picture = recorder.endRecording();
    final image = await picture.toImage(width, height);
    try {
      return (await image.toByteData(format: ui.ImageByteFormat.png))!.buffer.asUint8List();
    } finally {
      image.dispose();
      picture.dispose();
    }
  }

  test('thumbnail decoding allocates only the cover resolution', () async {
    final bytes = await png(1000, 500);
    final image = await decodeThemeImageBytes('background.png', bytes, targetSize: const Size(100, 100));
    expect((image.width, image.height), (200, 100));
    image.dispose();
    final vector = await decodeThemeImageBytes(
      'background.svg', Uint8List.fromList(utf8.encode('<svg xmlns="http://www.w3.org/2000/svg" width="1000" height="500"><rect width="1000" height="500" fill="blue"/></svg>')),
      targetSize: const Size(100, 100),
    );
    expect((vector.width, vector.height), (200, 100));
    vector.dispose();
  });

  test('crop decoding bounds oversized images before obtaining a pixel frame', () async {
    final bytes = await png(5000, 2);
    await expectLater(decodeThemeImageBytes('oversized.png', bytes), throwsFormatException);
    final image = await decodeThemeImageBytes('crop.png', bytes, allowOversized: true);
    expect(image.width, themeImageMaxDimension);
    image.dispose();
  });

  Future<Map<String, dynamic>> fixture() async =>
      jsonDecode(
            await rootBundle.loadString(
              'packages/operit_ui/assets/fixtures/theme-v1.json',
            ),
          )
          as Map<String, dynamic>;

  test('theme image fitted size stays inside the renderer bounds', () {
    expect(themeImageFittedSize(800, 400), (800, 400));
    expect(themeImageFittedSize(8000, 2000), (4096, 1024));
    expect(themeImageFittedSize(2000, 8000), (1024, 4096));
    final square = themeImageFittedSize(9000, 9000);
    expect(square.$1, 4096);
    expect(square.$2, 4096);
    expect(square.$1 * square.$2, lessThanOrEqualTo(themeImageMaxPixels));
  });

  test('internal snapshot transport is unchanged and complete', () {
    const snapshot = ThemePreferenceDefaults.snapshot;
    expect(snapshot.toJson(), hasLength(128));
    expect(
      ThemePreferenceSnapshot.fromJson(snapshot.toJson()).toJson(),
      snapshot.toJson(),
    );
  });

  test('ui engine defaults to material and round-trips miuix', () {
    const defaults = ThemePreferenceDefaults.snapshot;
    expect(defaults.uiEngine, 'material');
    expect(defaults.usesMiuixEngine, isFalse);
    final miuix = ThemePreferenceSnapshot.fromJson(<String, Object?>{
      ...defaults.toJson(),
      'uiEngine': 'miuix',
    });
    expect(miuix.usesMiuixEngine, isTrue);
    expect(ThemePreferenceSnapshot.fromJson(miuix.toJson()).uiEngine, 'miuix');
    final legacy = Map<String, Object?>.from(defaults.toJson())
      ..remove('uiEngine');
    expect(ThemePreferenceSnapshot.fromJson(legacy).uiEngine, 'material');
  });

  test(
    'public rgba is converted to argb without deriving a seed scheme',
    () async {
      final json = await fixture();
      (json['palette']['light'] as Map<String, dynamic>)['primary'] =
          '#12345678';
      final spec = ThemeVisualSpecV1.fromCheckedContract(json);
      expect(spec.colorScheme(Brightness.light).primary.toARGB32(), 0x78123456);
      expect(spec.colorScheme(Brightness.dark).primary.toARGB32(), 0xFFA0CAFD);
    },
  );

  test(
    'projection keeps user mode, scale, avatar content and visibility',
    () async {
      final settings = ThemePreferenceSnapshot.fromJson(<String, Object?>{
        ...ThemePreferenceDefaults.snapshot.toJson(),
        'themeMode': 'dark',
        'fontScale': 1.75,
        'showThinkingProcess': false,
        'showMessageTimestamp': true,
        'customUserAvatarUri': 'runtime/user-avatar.png',
      });
      final spec = ThemeVisualSpecV1.fromCheckedContract(await fixture());
      final effective = spec.toSnapshot(settings);
      expect(effective.themeMode, ThemeMode.dark);
      expect(effective.fontScale, 1.75);
      expect(effective.showThinkingProcess, isFalse);
      expect(effective.showMessageTimestamp, isTrue);
      expect(effective.customUserAvatarUri, 'runtime/user-avatar.png');
      expect(effective.backgroundMediaType, 'image');
      expect(spec.fontReferences['global'], 'noto-sans-sc');
    },
  );

  test('asset resolver is immutable and missing assets are errors', () async {
    final bytes = Uint8List.fromList(<int>[1, 2, 3]);
    final resolver = MemoryThemeAssetResolver(<String, Uint8List>{
      'image': bytes,
    });
    bytes[0] = 9;
    final first = await resolver.readBytes('image');
    expect(first, <int>[1, 2, 3]);
    first[0] = 8;
    expect(await resolver.readBytes('image'), <int>[1, 2, 3]);
    await expectLater(resolver.readBytes('missing'), throwsStateError);
  });

  test('static theme SVG uses the shared Flutter image decoder', () async {
    final svg = Uint8List.fromList(
      utf8.encode(
        '<svg xmlns="http://www.w3.org/2000/svg" width="16" height="12" viewBox="0 0 16 12">'
        '<path d="M1 1 L15 11" fill="#334455"/></svg>',
      ),
    );
    final image = await decodeThemeImageBytes('assets/images/mark.svg', svg);
    expect(image.width, 16);
    expect(image.height, 12);
    image.dispose();
  });

  test(
    'font family is derived from complete bytes and preparation is strict',
    () async {
      final bytes = Uint8List.fromList(<int>[1, 2, 3, 4]);
      final digest = sha256.convert(bytes).toString();
      var registrations = 0;
      final registry = ThemeFontRegistry(
        registration: (family, registeredBytes) async {
          registrations++;
          expect(family, 'OperitThemeFont_$digest');
          expect(registeredBytes, bytes);
        },
      );
      final resolver = MemoryThemeAssetResolver(<String, Uint8List>{
        'assets/fonts/example.ttf': bytes,
      });
      final prepared = await registry.prepare(
        'assets/fonts/example.ttf',
        resolver: resolver,
        expectedSha256: digest,
      );
      expect(prepared.sha256, digest);
      expect(prepared.family, 'OperitThemeFont_$digest');
      expect(registrations, 1);
      await expectLater(
        registry.prepare(
          'assets/fonts/example.ttf',
          resolver: resolver,
          expectedSha256: '0' * 64,
        ),
        throwsStateError,
      );
      expect(
        () => validateThemeFontReference('https://example.test/font.ttf'),
        throwsArgumentError,
      );
    },
  );

  test('private font loading and rendering accept more than 32 MiB', () async {
    final source = await rootBundle.load(
      'packages/operit_ui/assets/fonts/noto-sans-sc.ttf',
    );
    // Keep the complete bundled font, with valid zero padding past the old cap.
    final bytes = Uint8List(33 * 1024 * 1024)
      ..setAll(
        0,
        source.buffer.asUint8List(source.offsetInBytes, source.lengthInBytes),
      );
    final prepared = await ThemeFontRegistry().registerBytes(
      reference: 'runtime/data/user_assets/theme/large.ttf',
      bytes: bytes,
    );
    expect(prepared.bytes, bytes.length);
    final painter = TextPainter(
      text: TextSpan(
        text: '中文字体 Large font 123',
        style: TextStyle(fontFamily: prepared.family, fontSize: 24),
      ),
      textDirection: TextDirection.ltr,
    )..layout();
    expect(painter.width, greaterThan(0));
    expect(painter.height, greaterThan(0));
    final original = await ThemeFontRegistry().registerBytes(
      reference: 'original.ttf',
      bytes: source.buffer.asUint8List(
        source.offsetInBytes,
        source.lengthInBytes,
      ),
    );
    final expected = TextPainter(
      text: TextSpan(
        text: '中文字体 Large font 123',
        style: TextStyle(fontFamily: original.family, fontSize: 24),
      ),
      textDirection: TextDirection.ltr,
    )..layout();
    expect(painter.width, closeTo(expected.width, 0.01));
    expect(painter.height, closeTo(expected.height, 0.01));
    // FontLoader can finish even if an engine cannot use the font. Require the
    // loaded metrics to differ from Flutter tests' default Ahem font as well.
    final defaultFont = TextPainter(
      text: const TextSpan(
        text: '中文字体 Large font 123',
        style: TextStyle(fontFamily: 'Ahem', fontSize: 24),
      ),
      textDirection: TextDirection.ltr,
    )..layout();
    expect(painter.width, isNot(closeTo(defaultFont.width, 0.01)));
    defaultFont.dispose();
    expected.dispose();
    painter.dispose();
  });

  test(
    'pinned builtin fonts are static, licensed, and cover the probe corpus',
    () async {
      final fonts = await BuiltinThemeFonts.load(bundle: rootBundle);
      final sans = await fonts.readBytes(kNotoSansScFontId);
      ThemeFontGlyphs(sans).requireText(
        ThemeSurfaceProbe.glyphCorpus,
        reference: kNotoSansScFontId,
      );
      final mono = await fonts.readBytes(kCascadiaMonoFontId);
      ThemeFontGlyphs(mono).requireText(
        'Operit2 Theme Preview 0123456789 {}[]()',
        reference: kCascadiaMonoFontId,
      );
    },
  );

  test(
    'only the latest prepared revision can obtain a frame receipt',
    () async {
      final controller = ThemeProbePreparationController();
      addTearDown(controller.dispose);
      expect(
        () => controller.markRendered(
          revision: 0,
          fixtureVersion: 'surfaces-v1',
          fixtureSourceSha256: 'a' * 64,
        ),
        throwsStateError,
      );
      final registry = ThemeFontRegistry(registration: (_, _) async {});
      final font = await registry.registerBytes(
        reference: 'test-font',
        bytes: Uint8List.fromList([1]),
      );
      Future<ThemeProbeResources> resources() => ThemeProbeResources.prepare(
        sans: Future.value(font),
        mono: Future.value(font),
        user: Future.value(font),
        ai: Future.value(font),
        assets: const {},
        imageReferences: const {},
      );
      await controller.prepare(revision: 1, load: resources);
      expect(controller.receipt, isNull);
      controller.markRendered(
        revision: 1,
        fixtureVersion: 'surfaces-v1',
        fixtureSourceSha256: 'a' * 64,
        themeSha256: 'b' * 64,
      );
      expect(controller.receipt!.toJson()['themeSha256'], 'b' * 64);
      final delayed = Completer<ThemeProbeResources>();
      final oldLoad = controller.prepare(
        revision: 2,
        load: () => delayed.future,
      );
      expect(controller.receipt, isNull);
      expect(controller.phase, ThemeProbePhase.preparing);
      await controller.prepare(revision: 3, load: resources);
      final superseded = await resources();
      delayed.complete(superseded);
      await oldLoad;
      expect(controller.revision, 3);
      await expectLater(superseded.readBytes('anything'), throwsStateError);
      controller.markRendered(
        revision: 2,
        fixtureVersion: 'surfaces-v1',
        fixtureSourceSha256: 'a' * 64,
      );
      expect(controller.receipt, isNull);
      controller.markRendered(
        revision: 3,
        fixtureVersion: 'surfaces-v1',
        fixtureSourceSha256: 'a' * 64,
      );
      expect(controller.receipt!.revision, 3);
      controller.failFrame(revision: 2, error: StateError('old frame'));
      expect(controller.receipt!.revision, 3);
      await controller.prepare(
        revision: 4,
        load: () => Future.error(StateError('invalid draft')),
      );
      expect(controller.phase, ThemeProbePhase.failed);
      expect(controller.receipt, isNull);
    },
  );

  for (final inputStyle in <String>['agent', 'classic']) {
    testWidgets(
      'shared surfaces render without application runtime: $inputStyle',
      (tester) async {
        final json = await tester.runAsync(fixture);
        final spec = ThemeVisualSpecV1.fromCheckedContract(json!);
        final snapshot = ThemePreferenceSnapshot.fromJson(<String, Object?>{
          ...ThemePreferenceDefaults.snapshot.toJson(),
          'inputStyle': inputStyle,
        });
        await tester.pumpWidget(
          ThemeAssetScope(
            resolver: MemoryThemeAssetResolver(const <String, Uint8List>{}),
            child: ThemeRenderRoot(
              themePreferenceSnapshot: snapshot,
              lightColorScheme: spec.colorScheme(Brightness.light),
              darkColorScheme: spec.colorScheme(Brightness.dark),
              fontFamily: 'Ahem',
              fontFamilyFallback: const <String>[],
              themeMode: ThemeMode.light,
              themeAnimationDuration: Duration.zero,
              builder: (context, child) => ThemeBackground(
                themePreferenceSnapshot: snapshot,
                media: null,
                child: child!,
              ),
              home: Scaffold(
                body: SingleChildScrollView(
                  child: ThemeSurfaceProbe(snapshot: snapshot),
                ),
              ),
            ),
          ),
        );
        await tester.pumpAndSettle();
        expect(find.byType(BubbleSurface), findsNWidgets(2));
        expect(find.byType(ThemeGlassSurface), findsOneWidget);
        expect(
          find.byType(AgentInputSurface),
          inputStyle == 'agent' ? findsOneWidget : findsNothing,
        );
        expect(
          find.byType(ClassicInputSurface),
          inputStyle == 'classic' ? findsOneWidget : findsNothing,
        );
        expect(tester.takeException(), isNull);
      },
    );
  }

  testWidgets('miuix engine renders OS4 chrome under the shared root', (
    tester,
  ) async {
    final json = await tester.runAsync(fixture);
    final spec = ThemeVisualSpecV1.fromCheckedContract(json!);
    final snapshot = ThemePreferenceSnapshot.fromJson(<String, Object?>{
      ...ThemePreferenceDefaults.snapshot.toJson(),
      'uiEngine': 'miuix',
    });
    await tester.pumpWidget(
      ThemeAssetScope(
        resolver: MemoryThemeAssetResolver(const <String, Uint8List>{}),
        child: ThemeRenderRoot(
          themePreferenceSnapshot: snapshot,
          lightColorScheme: spec.colorScheme(Brightness.light),
          darkColorScheme: spec.colorScheme(Brightness.dark),
          fontFamily: 'Ahem',
          fontFamilyFallback: const <String>[],
          themeMode: ThemeMode.light,
          themeAnimationDuration: Duration.zero,
          builder: (context, child) => child!,
          home: Scaffold(
            body: Column(
              children: <Widget>[
                Builder(
                  builder: (context) =>
                      Text('engine:${ThemeUiEngineScope.isMiuixOf(context)}'),
                ),
                ThemeTopBarChrome(
                  title: const Text('Title'),
                  navigationIcon: Icons.menu,
                  navigationTooltip: 'Menu',
                  onNavigationPressed: () {},
                  contentColor: Colors.white,
                  contentForeground: Colors.black,
                ),
                ThemeWorkspaceTopBarButton(
                  open: false,
                  hasBoundWorkspace: true,
                  onPressed: () {},
                  tooltip: 'Workspace',
                ),
                ThemeComposerIconTarget(
                  icon: Icons.add,
                  color: Colors.black,
                  onTap: () {},
                  tooltip: 'Add',
                ),
              ],
            ),
          ),
        ),
      ),
    );
    await tester.pump();
    expect(find.text('engine:true'), findsOneWidget);
    expect(find.byType(MiuixTheme), findsOneWidget);
    expect(find.byType(MiuixGlassIconButton), findsNWidgets(3));
    expect(tester.takeException(), isNull);
  });

  test(
    'buildOperitThemeData supports non-unit fontScale in light and dark modes',
    () async {
      final spec = ThemeVisualSpecV1.fromCheckedContract(await fixture());
      for (final scale in <double>[0.85, 1.0, 1.25]) {
        final snapshot = ThemePreferenceSnapshot.fromJson(<String, Object?>{
          ...ThemePreferenceDefaults.snapshot.toJson(),
          'fontScale': scale,
        });
        final lightTheme = buildOperitThemeData(
          spec.colorScheme(Brightness.light),
          snapshot,
          fontFamily: 'Ahem',
          fontFamilyFallback: const <String>[],
        );
        final darkTheme = buildOperitThemeData(
          spec.colorScheme(Brightness.dark),
          snapshot,
          fontFamily: 'Ahem',
          fontFamilyFallback: const <String>[],
        );
        expect(
          lightTheme.textTheme.bodyMedium?.fontSize,
          closeTo(14.0 * scale, 0.001),
        );
        expect(
          darkTheme.textTheme.bodyMedium?.fontSize,
          closeTo(14.0 * scale, 0.001),
        );
      }
    },
  );
}
