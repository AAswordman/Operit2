import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'dart:ui' as ui;

import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:operit2/core/bridge/OperitRuntimeBridge.dart';
import 'package:operit2/core/link/CoreLinkCodec.dart';
import 'package:operit2/core/link/CoreLinkProtocol.dart';
import 'package:operit2/core/logging/ClientLogger.dart';
import 'package:operit2/core/proxy/generated/CoreProxyClients.g.dart';
import 'package:operit2/core/proxy/generated/CoreProxyModels.g.dart' as core;
import 'package:operit2/data/preferences/UserPreferencesManager.dart';
import 'package:operit2/l10n/generated/app_localizations.dart';
import 'package:operit2/ui/features/settings/appearance/ThemeConfigurationControl.dart';
import 'package:operit2/ui/features/settings/appearance/ThemeAppearancePreview.dart';
import 'package:operit2/ui/features/settings/appearance/ChatAppearancePreview.dart';
import 'package:operit2/ui/features/settings/appearance/AppearanceSettingsPanel.dart';
import 'package:operit2/ui/features/settings/appearance/ThemeGalleryComponents.dart';
import 'package:operit2/ui/theme/OperitTheme.dart';
import 'package:operit2/ui/common/components/OperitDialog.dart';
import 'package:operit2/ui/common/markdown/StreamMarkdownRenderer.dart';
import 'package:operit_ui/operit_ui.dart' show ResolvedThemeImage, buildOperitThemeData;

/// Opens creation after scrolling through the library's lazily built cards.
Future<void> _openCreation(WidgetTester tester) async {
  final create = find.byKey(const ValueKey('theme-config-create'));
  await tester.scrollUntilVisible(
    create,
    200,
    scrollable: find.descendant(
      of: find.byKey(const PageStorageKey('theme-library-scroll')),
      matching: find.byType(Scrollable),
    ).first,
  );
  await tester.pumpAndSettle();
  await tester.tap(create);
}

/// Brings a control into the inspector viewport before activating it.
Future<void> _tapSetting(WidgetTester tester, Finder target) async {
  await tester.ensureVisible(target);
  await tester.pumpAndSettle();
  await tester.tap(target);
  await tester.pumpAndSettle();
}

/// Verifies the real named-theme selector and generated proxy calls without a platform runtime.
void main() {
  setUp(ClientLogger.initialize);
  testWidgets('custom colors open from a preset and default without saving', (
    tester,
  ) async {
    final bridge = _ThemeBridge();
    await _pumpEditor(tester, bridge);
    final custom = find.text('Custom colors').first;
    final primary = find.text('Primary color');
    for (final preset in ['Sky', 'Default']) {
      await _tapSetting(tester, find.text(preset).first);
      expect(primary, findsNothing);
      final writes = bridge.appearanceWrites.length;
      await _tapSetting(tester, custom);
      expect(primary, findsOneWidget);
      await _tapSetting(tester, primary);
      await _tapSetting(tester, find.widgetWithText(TextButton, 'Cancel').last);
      expect(bridge.appearanceWrites, hasLength(writes));
    }
    expect(bridge.preferences['use_custom_colors'], isFalse);
    await _tapSetting(tester, primary);
    await _tapSetting(tester, find.text('HEX').first);
    final field = find.descendant(
      of: find.byType(Dialog).last,
      matching: find.byType(TextField),
    );
    await tester.enterText(field, '#26784C');
    await tester.pumpAndSettle();
    await _tapSetting(tester, find.widgetWithText(FilledButton, 'Save').last);
    expect(bridge.appearanceWrites, hasLength(3));
    expect(bridge.preferences['custom_primary_color'], 0xFF26784C);
    expect(bridge.preferences['use_custom_colors'], isTrue);
    expect(bridge.preferences['custom_secondary_color'], isNot(0xFF32B8C6));
  });

  testWidgets('inspecting an imported palette preserves all color roles', (
    tester,
  ) async {
    final visual = jsonDecode(
      await rootBundle.loadString('packages/operit_ui/assets/fixtures/theme-v1.json'),
    ) as Map<String, dynamic>;
    final palette = jsonEncode(visual['palette']);
    final bridge = _ThemeBridge()..preferences['theme_palette_json'] = palette;
    await _pumpEditor(
      tester,
      bridge,
      initialSnapshot: ThemePreferenceSnapshot.fromJson({
        ...UserPreferencesManager.defaultThemePreferenceSnapshot.toJson(),
        'themePaletteJson': palette,
      }),
    );
    await _tapSetting(tester, find.text('Custom colors').first);
    await _tapSetting(tester, find.text('Primary color'));
    await _tapSetting(tester, find.widgetWithText(TextButton, 'Cancel').last);
    await _tapSetting(tester, find.text('Primary color'));
    await _tapSetting(tester, find.widgetWithText(FilledButton, 'Save').last);
    expect(bridge.appearanceWrites, isEmpty);
    expect(bridge.preferences['theme_palette_json'], palette);
  });

  testWidgets('custom message colors open without pinning theme colors', (
    tester,
  ) async {
    final bridge = _ThemeBridge();
    await _pumpEditor(tester, bridge, size: const Size(1100, 1250));
    await _tapSetting(
      tester,
      find.byKey(const ValueKey('appearance-editor-tab:interaction')),
    );
    final custom = find.text('Custom message colors').first;
    final chip = find.text('Command user bubble');
    await _tapSetting(tester, custom);
    expect(chip, findsOneWidget);
    expect(bridge.appearanceWrites, isEmpty);
    await _tapSetting(tester, find.text('Clean blue').first);
    expect(chip, findsNothing);
    await _tapSetting(tester, custom);
    expect(chip, findsOneWidget);
    expect(bridge.appearanceWrites, hasLength(1));
    await _tapSetting(tester, find.text('Follow theme').first);
    expect(chip, findsNothing);
    expect(bridge.preferences, isEmpty);
  });

  testWidgets('separate bubble fonts survive disabling until explicitly joined', (
    tester,
  ) async {
    final bridge = _ThemeBridge();
    await _pumpEditor(tester, bridge, size: const Size(1100, 1250));
    await _tapSetting(
      tester,
      find.byKey(const ValueKey('appearance-editor-tab:typography')),
    );
    await _tapSetting(tester, find.text('Bubble Fonts').first);
    final enabled = find.text('Enable bubble-specific font');
    final separate = find.text('Set user and AI separately');
    await _tapSetting(tester, enabled);
    await _tapSetting(tester, separate);
    expect(bridge.appearanceWrites, hasLength(1));
    expect(find.text('Serif'), findsNWidgets(2));
    await _tapSetting(tester, find.text('Serif').last);
    await _tapSetting(tester, enabled);
    await _tapSetting(tester, enabled);
    expect(bridge.preferences['bubble_ai_system_font_name'], 'serif');
    expect(find.text('Serif'), findsNWidgets(2));
    await _tapSetting(tester, separate);
    expect(find.text('Serif'), findsOneWidget);
    expect(bridge.preferences['bubble_ai_system_font_name'], 'default');
  });

  testWidgets('theme color picker accessibility labels presets and selection', (
    tester,
  ) async {
    final semantics = tester.ensureSemantics();
    tester.binding.platformDispatcher.localesTestValue = const [Locale('zh')];
    addTearDown(tester.binding.platformDispatcher.clearLocalesTestValue);
    final bridge = _ThemeBridge();
    final snapshot = ThemePreferenceSnapshot.fromJson({
      ...UserPreferencesManager.defaultThemePreferenceSnapshot.toJson(),
      'useCustomColors': true,
      'customPrimaryColor': 0xFFE53935,
      'customSecondaryColor': 0xFFFFFFFF,
    });
    await _pumpEditor(
      tester,
      bridge,
      size: const Size(1100, 1250),
      initialSnapshot: snapshot,
    );
    final l10n = AppLocalizations.of(
      tester.element(find.byKey(const ValueKey('appearance-editor-tabs'))),
    )!;
    await _tapSetting(
      tester,
      find.text(l10n.settingsAppearanceColorCustom).first,
    );
    final primary = find.semantics.byLabel(l10n.settingsAppearancePrimaryColor);
    final primaryData = primary.evaluate().single.getSemanticsData();
    expect(primaryData.flagsCollection.isButton, isTrue);
    expect(primaryData.value, '#E53935');
    tester.semantics.tap(primary);
    await tester.pumpAndSettle();

    final swatches = find.semantics.byPredicate((node) {
      final data = node.getSemanticsData();
      return data.flagsCollection.isButton &&
          data.flagsCollection.isSelected != ui.Tristate.none &&
          RegExp(r'^#[0-9A-F]{6}$').hasMatch(data.value);
    });
    final nodes = swatches.evaluate().toList();
    expect(nodes, hasLength(20));
    expect(nodes.map((node) => node.label).toSet(), hasLength(20));
    for (final node in nodes) {
      expect(node.label, isNotEmpty);
      expect(node.getSemanticsData().hasAction(ui.SemanticsAction.tap), isTrue);
      expect(node.childrenCount, 0);
    }
    final red = find.semantics.byLabel('红色');
    final white = find.semantics.byLabel('白色');
    expect(red.evaluate().single.value, '#E53935');
    expect(
      red.evaluate().single.getSemanticsData().flagsCollection.isSelected,
      ui.Tristate.isTrue,
    );
    final whiteId = white.evaluate().single.id;
    tester.semantics.tap(white);
    await tester.pumpAndSettle();
    expect(white.evaluate().single.id, whiteId);
    expect(white.evaluate().single.value, '#FFFFFF');
    expect(
      white.evaluate().single.getSemanticsData().flagsCollection.isSelected,
      ui.Tristate.isTrue,
    );
    expect(
      red.evaluate().single.getSemanticsData().flagsCollection.isSelected,
      ui.Tristate.isFalse,
    );
    expect(
      find.semantics
          .byLabel(l10n.settingsAppearanceCurrentColor)
          .evaluate()
          .single
          .value,
      startsWith('#FFFFFF'),
    );
    expect(bridge.appearanceWrites, isEmpty);
    tester.semantics.tap(find.semantics.byLabel(l10n.save));
    await tester.pumpAndSettle();
    expect(bridge.preferences['custom_primary_color'], 0xFFFFFFFF);
    expect(find.byType(Dialog), findsNothing);
    await tester.pumpWidget(const SizedBox.shrink());
    semantics.dispose();
  });

  testWidgets(
    'theme color picker accessibility names channels and adjusts values',
    (tester) async {
      final semantics = tester.ensureSemantics();
      final bridge = _ThemeBridge();
      await _pumpEditor(tester, bridge, size: const Size(1100, 1250));
      final l10n = AppLocalizations.of(
        tester.element(find.byKey(const ValueKey('appearance-editor-tabs'))),
      )!;
      await _tapSetting(
        tester,
        find.text(l10n.settingsAppearanceColorCustom).first,
      );
      tester.semantics.tap(
        find.semantics.byLabel(l10n.settingsAppearancePrimaryColor),
      );
      await tester.pumpAndSettle();
      final fields = find.descendant(
        of: find.byType(Dialog).last,
        matching: find.byType(TextField),
      );
      final spectrum = find.semantics
          .byLabel(l10n.settingsAppearanceColorSpectrum)
          .evaluate()
          .single
          .getSemanticsData();
      expect(spectrum.value, contains(l10n.settingsAppearanceSaturation));
      expect(spectrum.value, contains(l10n.settingsAppearanceBrightness));
      expect(spectrum.hint, l10n.settingsAppearanceColorSpectrumHint);

      for (final label in [
        l10n.settingsAppearanceHue,
        l10n.settingsAppearanceSaturation,
        l10n.settingsAppearanceBrightness,
      ]) {
        expect(
          find.semantics.byPredicate(
            (node) =>
                node.getSemanticsData().flagsCollection.isTextField &&
                node.label == label,
          ),
          findsOneWidget,
        );
      }

      Future<void> adjust(String label, ui.SemanticsAction action) async {
        final slider = find.semantics.byPredicate(
          (node) =>
              node.getSemanticsData().flagsCollection.isSlider &&
              node.label == label,
        );
        final node = slider.evaluate().first;
        final data = node.getSemanticsData();
        final expected = action == ui.SemanticsAction.increase
            ? data.increasedValue
            : data.decreasedValue;
        expect(expected, isNotEmpty);
        tester.binding.performSemanticsAction(
          ui.SemanticsActionEvent(
            type: action,
            viewId: tester.view.viewId,
            nodeId: node.id,
          ),
        );
        await tester.pumpAndSettle();
        expect(slider.evaluate().first.id, node.id);
        expect(slider.evaluate().first.value, expected);
      }

      await adjust(l10n.settingsAppearanceHue, ui.SemanticsAction.increase);
      await adjust(
        l10n.settingsAppearanceSaturation,
        ui.SemanticsAction.increase,
      );
      await adjust(
        l10n.settingsAppearanceBrightness,
        ui.SemanticsAction.decrease,
      );

      tester.semantics.tap(find.semantics.byLabel('RGB'));
      await tester.pumpAndSettle();
      for (final color in ['red', 'green', 'blue']) {
        expect(
          find.semantics.byPredicate(
            (node) =>
                node.getSemanticsData().flagsCollection.isTextField &&
                node.label == l10n.settingsAppearanceColorName(color),
          ),
          findsOneWidget,
        );
      }
      expect(
        find.semantics
            .byLabel('RGB')
            .evaluate()
            .single
            .getSemanticsData()
            .flagsCollection
            .isSelected,
        ui.Tristate.isTrue,
      );
      expect(
        find.semantics
            .byLabel('HSV')
            .evaluate()
            .single
            .getSemanticsData()
            .flagsCollection
            .isSelected,
        ui.Tristate.isFalse,
      );
      await adjust(
        l10n.settingsAppearanceColorName('red'),
        ui.SemanticsAction.increase,
      );

      tester.semantics.tap(find.semantics.byLabel('HEX'));
      await tester.pumpAndSettle();
      expect(
        find.semantics.byPredicate(
          (node) =>
              node.getSemanticsData().flagsCollection.isTextField &&
              node.label == 'HEX',
        ),
        findsOneWidget,
      );
      await tester.enterText(fields, '#269D8F');
      await tester.pumpAndSettle();
      expect(
        find.semantics
            .byLabel(l10n.settingsAppearanceCurrentColor)
            .evaluate()
            .single
            .value,
        startsWith('#269D8F'),
      );
      tester.semantics.tap(find.semantics.byLabel(l10n.cancel));
      await tester.pumpAndSettle();
      expect(bridge.appearanceWrites, isEmpty);
      expect(tester.takeException(), isNull);
      await tester.pumpWidget(const SizedBox.shrink());
      semantics.dispose();
    },
  );

  testWidgets('theme color picker syncs HSV, RGB and HEX inputs', (
    tester,
  ) async {
    final bridge = _ThemeBridge();
    final capture = const bool.fromEnvironment('THEME_COLOR_PICKER_CAPTURE');
    if (capture) {
      await (FontLoader('Aptos')..addFont(
            rootBundle.load('packages/operit_ui/assets/fonts/noto-sans-sc.ttf'),
          ))
          .load();
      await (FontLoader(
        'MaterialIcons',
      )..addFont(rootBundle.load('fonts/MaterialIcons-Regular.otf'))).load();
      tester.binding.platformDispatcher.localesTestValue = const [Locale('zh')];
      addTearDown(tester.binding.platformDispatcher.clearLocalesTestValue);
    }
    final originalColor = capture ? 0xFF3380CC : 0x803380CC;
    final snapshot = ThemePreferenceSnapshot.fromJson(
      UserPreferencesManager.defaultThemePreferenceSnapshot.toJson()
        ..['themeMode'] = 'light'
        ..['useCustomColors'] = true
        ..['customPrimaryColor'] = originalColor,
    );
    final boundary = capture ? GlobalKey() : null;
    await _pumpEditor(
      tester,
      bridge,
      size: capture ? const Size(1100, 840) : const Size(390, 844),
      initialSnapshot: snapshot,
      captureKey: boundary,
    );
    final l10n = AppLocalizations.of(
      tester.element(find.byKey(const ValueKey('appearance-editor-tabs'))),
    )!;
    final custom = find.text(l10n.settingsAppearanceColorCustom).first;
    await tester.ensureVisible(custom);
    await tester.pumpAndSettle();
    await tester.tap(custom);
    await tester.pumpAndSettle();
    final primary = find.text(l10n.settingsAppearancePrimaryColor);
    await tester.tap(primary);
    await tester.pumpAndSettle();
    final dialog = find.byType(Dialog).last;
    final save = find.widgetWithText(FilledButton, l10n.save).last;
    final fields = find.descendant(
      of: dialog,
      matching: find.byType(TextField),
    );

    /// Reads the current channel text from its real editor.
    String value(int index) =>
        tester.widget<TextField>(fields.at(index)).controller!.text;

    /// Selects a color input mode within the picker.
    Future<void> mode(String label) async {
      final segment = find.descendant(of: dialog, matching: find.text(label));
      await tester.tap(segment.first);
      await tester.pumpAndSettle();
    }

    expect(value(0), '209.8');
    await tester.enterText(fields.at(0), '180');
    await tester.pumpAndSettle();
    await mode('RGB');
    expect([value(0), value(1), value(2)], ['51', '204', '204']);
    await tester.enterText(fields.at(0), '256');
    await tester.pumpAndSettle();
    expect(tester.widget<FilledButton>(save).onPressed, isNull);
    expect(find.text('0–255'), findsOneWidget);
    await tester.enterText(fields.at(0), '40');
    await tester.pumpAndSettle();
    expect(tester.widget<FilledButton>(save).onPressed, isNotNull);
    await mode('HEX');
    expect(value(0), '#28CCCC');
    await tester.enterText(fields.first, '#269D8F');
    await tester.pumpAndSettle();
    await mode('HSV');
    expect(double.parse(value(0)), closeTo(172.94, 0.01));

    if (boundary != null) {
      final extent = tester
          .getRect(
            find.descendant(of: dialog, matching: find.byType(Material)).first,
          )
          .inflate(20);
      await tester.runAsync(() async {
        final render =
            boundary.currentContext!.findRenderObject()!
                as RenderRepaintBoundary;
        final image = await (render.debugLayer! as OffsetLayer).toImage(
          extent,
          pixelRatio: 2,
        );
        final bytes = await image.toByteData(format: ui.ImageByteFormat.png);
        await File(
          Platform.environment['OPERIT_THEME_COLOR_PICKER_PNG']!,
        ).writeAsBytes(bytes!.buffer.asUint8List());
        image.dispose();
      });
    }

    await mode('RGB');
    await tester.tap(find.descendant(of: dialog, matching: find.text('G')));
    await tester.pumpAndSettle();
    final green = int.parse(value(1));
    expect(green, isNot(157));
    final saved = ModalRoute.of<Color>(tester.element(dialog))!.popped;
    await tester.tap(save);
    await tester.pumpAndSettle();
    final hex = (0x26008F | (green << 8)).toRadixString(16).toUpperCase();
    final savedColor = Color(
      (originalColor & 0xFF000000) | int.parse(hex, radix: 16),
    );
    expect(await saved, savedColor);
    expect(find.byType(Dialog), findsNothing);

    await tester.tap(primary);
    await tester.pumpAndSettle();
    final cancelled = ModalRoute.of<Color>(tester.element(dialog))!.popped;
    await mode('HEX');
    await tester.enterText(fields.first, '#FFFFFF');
    await tester.pumpAndSettle();
    await tester.tap(find.widgetWithText(TextButton, l10n.cancel).last);
    await tester.pumpAndSettle();
    expect(await cancelled, isNull);
    expect(find.byType(Dialog), findsNothing);
    expect(tester.takeException(), isNull);
  });

  testWidgets('custom color swatch shows saved black and white seeds', (
    tester,
  ) async {
    final bridge = _ThemeBridge();
    final snapshot = ThemePreferenceSnapshot.fromJson(
      UserPreferencesManager.defaultThemePreferenceSnapshot.toJson()
        ..['useCustomColors'] = true
        ..['customPrimaryColor'] = 0xFF000000
        ..['customSecondaryColor'] = 0xFFFFFFFF,
    );
    await _pumpEditor(
      tester,
      bridge,
      size: const Size(1000, 800),
      initialSnapshot: snapshot,
    );
    final label = find.text('Custom colors').first;
    await tester.ensureVisible(label);
    await tester.pumpAndSettle();
    final tile = find.ancestor(of: label, matching: find.byType(InkWell)).first;
    final gradients = tester
        .widgetList<DecoratedBox>(
          find.descendant(of: tile, matching: find.byType(DecoratedBox)),
        )
        .map((box) => box.decoration)
        .whereType<BoxDecoration>()
        .map((decoration) => decoration.gradient)
        .whereType<LinearGradient>();
    expect(gradients.single.colors, <Color>[
      Colors.black,
      Colors.black,
      Colors.white,
      Colors.white,
    ]);
    expect(tester.takeException(), isNull);
    await tester.pumpWidget(const SizedBox.shrink());
  });

  testWidgets('font sections can be revisited before their transition ends', (
    tester,
  ) async {
    await _pumpEditor(tester, _ThemeBridge(), size: const Size(1000, 800));
    await tester.tap(
      find.byKey(const ValueKey('appearance-editor-tab:typography')),
    );
    await tester.pumpAndSettle();
    final l10n = AppLocalizations.of(
      tester.element(find.byKey(const ValueKey('appearance-editor-tabs'))),
    )!;
    for (final label in [
      l10n.settingsAppearanceCodeFontSection,
      l10n.settingsAppearanceBubbleFontSection,
      l10n.settingsAppearanceNormalFontSection,
      l10n.settingsAppearanceCodeFontSection,
      l10n.settingsAppearanceBubbleFontSection,
      l10n.settingsAppearanceNormalFontSection,
    ]) {
      await tester.tap(find.text(label).first);
      await tester.pump(const Duration(milliseconds: 20));
      expect(tester.takeException(), isNull);
    }
    await tester.pumpAndSettle();
    expect(tester.takeException(), isNull);
  });
  for (final size in [const Size(390, 844), const Size(1000, 600)]) {
    testWidgets('initial loading stays a thin top bar at $size', (
      tester,
    ) async {
      final bridge = _ThemeBridge()..publishInitialCatalog = false;
      await _mount(tester, bridge, size: size, waitForCatalog: false);
      await tester.pump(const Duration(seconds: 1));

      final progress = find.byType(LinearProgressIndicator);
      expect(progress, findsOneWidget);
      expect(tester.getSize(progress), Size(size.width, 4));
      expect(tester.getTopLeft(progress), Offset.zero);
      expect(find.byKey(const ValueKey('theme-card:day')), findsNothing);

      bridge._publish();
      await tester.pumpAndSettle();
      expect(progress, findsNothing);
      expect(find.byKey(const ValueKey('theme-card:day')), findsOneWidget);
      expect(tester.takeException(), isNull);
    });
  }

  testWidgets(
    'creation exposes grouped sources and changes the explicit selection',
    (tester) async {
      final bridge = _ThemeBridge()..packages.add(_templatePackage());
      await _mount(tester, bridge, size: const Size(1000, 800));
      await _openCreation(tester);
      await tester.pumpAndSettle();
      final dialog = find.byType(Dialog);
      expect(
        find.descendant(
          of: dialog,
          matching: find.byType(DropdownButtonFormField<String>),
        ),
        findsNothing,
      );
      expect(find.descendant(
          of: find.byKey(const ValueKey('theme-source-defaults')),
          matching: find.text('Default appearance'),
        ),
        findsOneWidget,
      );
      expect(find.text('Current appearance'), findsOneWidget);
      expect(find.text('Inherit a saved configuration'), findsOneWidget);
      expect(find.text('Use a plugin template'), findsOneWidget);
      expect(find.text('Plugin / night'), findsOneWidget);
      final defaults = find.byKey(const ValueKey('theme-source-defaults'));
      final current = find.byKey(const ValueKey('theme-source-current'));
      expect(
        find.descendant(
          of: defaults,
          matching: find.byIcon(Icons.check_circle),
        ),
        findsOneWidget,
      );
      await tester.tap(current);
      await tester.pumpAndSettle();
      expect(
        find.descendant(of: current, matching: find.byIcon(Icons.check_circle)),
        findsOneWidget,
      );
      expect(
        find.descendant(
          of: defaults,
          matching: find.byIcon(Icons.check_circle),
        ),
        findsNothing,
      );
      await tester.enterText(find.byType(TextFormField), 'Current copy');
      await tester.tap(find.text('Create'));
      await tester.pumpAndSettle();
      expect(bridge.configs.last.name, 'Current copy');
      expect(
        bridge.calls.where((call) => call.methodName == 'getPreferences'),
        hasLength(1),
      );
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'narrow creation keeps actions visible and scrolls long configuration lists',
    (tester) async {
      final bridge = _ThemeBridge();
      bridge.configs.addAll(
        List.generate(
          12,
          (index) => _config(
            'saved-$index',
            'A longer saved appearance configuration $index',
          ),
        ),
      );
      await _mount(tester, bridge, size: const Size(320, 500));
      await _openCreation(tester);
      await tester.pumpAndSettle();
      expect(tester.takeException(), isNull);
      expect(find.text('Create').hitTestable(), findsOneWidget);
      expect(find.text('Cancel').hitTestable(), findsOneWidget);
      final last = find.byKey(const ValueKey('theme-source-config:saved-11'));
      await tester.scrollUntilVisible(
        last,
        200,
        scrollable: find
            .descendant(
              of: find.byKey(const ValueKey('theme-creation-scroll')),
              matching: find.byType(Scrollable),
            )
            .first,
      );
      await tester.tap(last);
      await tester.pumpAndSettle();
      expect(
        find.descendant(of: last, matching: find.byIcon(Icons.check_circle)),
        findsOneWidget,
      );
      await tester.tap(find.text('Cancel'));
      await tester.pumpAndSettle();
      expect(
        bridge.calls.where((call) => call.methodName == 'create'),
        isEmpty,
      );
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'creation reflows and scrolls through short wide windows, narrow panes and keyboard insets',
    (tester) async {
      final bridge = _ThemeBridge();
      await _mount(tester, bridge, size: const Size(1100, 500));
      await _openCreation(tester);
      await tester.pumpAndSettle();
      expect(
        find.byKey(const ValueKey('theme-creation-details-scroll')),
        findsOneWidget,
      );
      expect(find.byType(TextFormField).hitTestable(), findsOneWidget);
      await tester.tap(find.text('Create'));
      await tester.pumpAndSettle();
      expect(tester.takeException(), isNull);
      await tester.enterText(find.byType(TextFormField), 'Responsive theme');
      for (final size in [
        const Size(1100, 360),
        const Size(700, 420),
        const Size(280, 500),
        const Size(240, 360),
        const Size(520, 320),
        const Size(1100, 500),
      ]) {
        tester.view.physicalSize = size;
        await tester.binding.setSurfaceSize(size);
        await tester.pumpAndSettle();
        expect(tester.takeException(), isNull, reason: 'dialog at $size');
        if (size == const Size(1100, 360)) {
          final details = find.byKey(
            const ValueKey('theme-creation-details-scroll'),
          );
          final pane = tester.widget<SingleChildScrollView>(details);
          expect(pane.controller!.position.maxScrollExtent, greaterThan(0));
          await tester.drag(details, const Offset(0, -100));
          await tester.pumpAndSettle();
          expect(pane.controller!.offset, greaterThan(0));
        }
        expect(find.text('Create').hitTestable(), findsOneWidget);
        expect(find.text('Cancel').hitTestable(), findsOneWidget);
        await tester.ensureVisible(find.byType(TextFormField));
        await tester.pumpAndSettle();
        expect(find.byType(TextFormField).hitTestable(), findsOneWidget);
        expect(
          find.widgetWithText(TextFormField, 'Responsive theme'),
          findsOneWidget,
        );
      }
      tester.view.viewInsets = const FakeViewPadding(bottom: 220);
      addTearDown(tester.view.resetViewInsets);
      await tester.pumpAndSettle();
      expect(tester.takeException(), isNull);
      expect(find.text('Create').hitTestable(), findsOneWidget);
      await tester.tap(find.text('Create'));
      await tester.pumpAndSettle();
      expect(bridge.configs.last.name, 'Responsive theme');
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'migrated theme shows its background without writes when opening the library',
    (tester) async {
      final bridge = _ThemeBridge()
        ..configs.clear()
        ..active = null;
      bridge.assets['theme-media/current.png'] = (await tester.runAsync(
        _landscapeBackground,
      ))!;
      final current = ThemePreferenceSnapshot.fromJson({
        ...UserPreferencesManager.defaultThemePreferenceSnapshot.toJson(),
        'useBackgroundImage': true,
        'backgroundImageUri': 'theme-media/current.png',
        'backgroundImageOpacity': 1.0,
        'customPrimaryColor': 0xFF32775C,
      });
      bridge.configs.add(
        core.CoreDataPreferencesThemeConfigManagerThemeConfig(
          id: 'migrated',
          name: 'Default theme',
          snapshot: current.toJson(),
          createdAt: 0,
          updatedAt: 0,
        ),
      );
      bridge.active = 'migrated';
      await _mount(
        tester,
        bridge,
        currentSnapshot: current,
        size: const Size(1000, 600),
      );
      await tester.runAsync(() async {
        await Future<void>.delayed(const Duration(milliseconds: 100));
      });
      await tester.pumpAndSettle();
      final preview = tester.widget<ThemeAppearancePreview>(
        find.byKey(const ValueKey('theme-thumbnail:migrated')),
      );
      expect(preview.snapshot.toJson(), current.toJson());
      expect(find.byType(RawImage), findsOneWidget);
      expect(
        bridge.calls
            .where((call) => call.methodName == 'readImageThumbnail')
            .single
            .args,
        {'path': 'theme-media/current.png'},
      );
      expect(bridge.active, 'migrated');
      expect(bridge.configs.single.snapshot, current.toJson());
      expect(find.byKey(const ValueKey('theme-edit:migrated')), findsOneWidget);
      expect(find.byKey(const ValueKey('theme-menu:migrated')), findsOneWidget);
      expect(find.byKey(const ValueKey('theme-edit:night')), findsNothing);
      // Outer appearance changes cannot replace the mode stored in a saved theme.
      await _mount(
        tester,
        bridge,
        currentSnapshot: ThemePreferenceSnapshot.fromJson({
          ...current.toJson(),
          'themeMode': 'dark',
          'useBackgroundImage': false,
        }),
      );
      expect(
        tester
            .widget<ThemeAppearancePreview>(
              find.byKey(const ValueKey('theme-thumbnail:migrated')),
            )
            .snapshot
            .toJson(),
        current.toJson(),
      );
      expect(
        bridge.calls.where(
          (call) => !{
            'readImageThumbnail',
            'list',
            'getPreferences',
            'getToolPkgContainerRuntimes',
          }.contains(call.methodName),
        ),
        isEmpty,
      );
      expect(tester.takeException(), isNull);
    },
  );

  for (final size in [
    const Size(240, 360),
    const Size(320, 260),
    const Size(560, 340),
  ]) {
    testWidgets('library reflows with large text at $size', (tester) async {
      await _mount(tester, _ThemeBridge(), size: size, textScale: 1.5);
      expect(tester.takeException(), isNull);
      await tester.scrollUntilVisible(
        find.byKey(const ValueKey('theme-edit:night')),
        150,
        scrollable: find.byType(Scrollable).first,
      );
      await tester.pumpAndSettle();
      expect(
        find.byKey(const ValueKey('theme-edit:night')).hitTestable(),
        findsOneWidget,
      );
      expect(tester.takeException(), isNull);
    });
  }

  testWidgets(
    'saved theme selection follows acknowledged catalog state and shows apply failures',
    (tester) async {
      final bridge = _ThemeBridge();
      await _mount(tester, bridge);
      bridge.failure = StateError('Theme owner rejected selection');
      await tester.tap(find.byKey(const ValueKey('theme-apply:night')));
      await tester.pumpAndSettle();
      expect(
        find.textContaining('Theme owner rejected selection'),
        findsOneWidget,
      );
      expect(
        find.descendant(
          of: find.byKey(const ValueKey('theme-card:day')),
          matching: find.text('In use'),
        ),
        findsOneWidget,
      );
      bridge.failure = null;
      await tester.tap(find.byKey(const ValueKey('theme-apply:night')));
      await tester.pumpAndSettle();
      expect(bridge.active, 'night');
      expect(
        find.descendant(
          of: find.byKey(const ValueKey('theme-card:night')),
          matching: find.text('In use'),
        ),
        findsOneWidget,
      );
      expect(
        bridge.calls.where((call) => call.methodName == 'apply').last.args,
        {'id': 'night'},
      );
    },
  );

  testWidgets('creating a theme from defaults selects its actual ID', (
    tester,
  ) async {
    final bridge = _ThemeBridge();
    await _mount(tester, bridge);
    await _openCreation(tester);
    await tester.pumpAndSettle();
    expect(
      find.descendant(
        of: find.byType(Dialog),
        matching: find.text('New theme configuration'),
      ),
      findsOneWidget,
    );
    await tester.enterText(find.byType(TextFormField), 'My theme');
    await tester.tap(find.text('Create'));
    await tester.pumpAndSettle();
    final create = bridge.calls.singleWhere(
      (call) => call.methodName == 'create',
    );
    final args = create.args as Map;
    expect(args['name'], 'My theme');
    expect(
      args['snapshot'],
      UserPreferencesManager.defaultThemePreferenceSnapshot.toJson(),
    );
    expect(bridge.active, 'created');
    expect(find.text('My theme'), findsOneWidget);
    expect(tester.takeException(), isNull);
  });

  testWidgets(
    'new themes start from defaults and preserve the existing named appearance',
    (tester) async {
      final bridge = _ThemeBridge();
      final previous = bridge.configs.first;
      final edited = Map<String, Object?>.from(previous.snapshot)
        ..['themeMode'] = 'dark';
      bridge.configs[0] = core.CoreDataPreferencesThemeConfigManagerThemeConfig(
        id: previous.id,
        name: previous.name,
        snapshot: edited,
        createdAt: previous.createdAt,
        updatedAt: 2,
      );
      await _mount(tester, bridge);
      await _openCreation(tester);
      await tester.pumpAndSettle();
      await tester.enterText(find.byType(TextFormField), 'Fresh theme');
      await tester.tap(find.text('Create'));
      await tester.pumpAndSettle();
      expect(bridge.configs.first.snapshot, edited);
      expect(
        bridge.configs.last.snapshot,
        UserPreferencesManager.defaultThemePreferenceSnapshot.toJson(),
      );
      expect(bridge.active, 'created');
      expect(
        bridge.calls.where((call) => call.methodName == 'getPreferences'),
        hasLength(1),
      );
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'inheriting a saved configuration copies its appearance without editing the source',
    (tester) async {
      final bridge = _ThemeBridge();
      final previous = bridge.configs.first;
      final edited = Map<String, Object?>.from(previous.snapshot)
        ..['fontScale'] = 1.4;
      bridge.configs[0] = core.CoreDataPreferencesThemeConfigManagerThemeConfig(
        id: previous.id,
        name: previous.name,
        snapshot: edited,
        createdAt: previous.createdAt,
        updatedAt: 2,
      );
      await _mount(tester, bridge);
      await _openCreation(tester);
      await tester.pumpAndSettle();
      await tester.enterText(find.byType(TextFormField), 'Inherited');
      final source = find.byKey(const ValueKey('theme-source-config:day'));
      await tester.ensureVisible(source);
      await tester.tap(source);
      await tester.pumpAndSettle();
      await tester.tap(find.text('Create'));
      await tester.pumpAndSettle();
      expect(bridge.configs.first.snapshot, edited);
      expect(bridge.configs.last.snapshot, edited);
      expect(bridge.active, 'created');
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'renaming keeps the stored snapshot and deletion lists only inactive configurations',
    (tester) async {
      final bridge = _ThemeBridge();
      await _mount(tester, bridge);
      final original = Map<String, Object?>.from(bridge.configs.first.snapshot);
      await tester.tap(find.byKey(const ValueKey('theme-menu:day')));
      await tester.pumpAndSettle();
      await tester.tap(find.byKey(const ValueKey('theme-rename:day')));
      await tester.pumpAndSettle();
      await tester.enterText(find.byType(TextFormField), 'Renamed day');
      await tester.tap(find.text('Save'));
      await tester.pumpAndSettle();
      expect(
        bridge.calls.singleWhere((call) => call.methodName == 'rename').args,
        {'id': 'day', 'name': 'Renamed day'},
      );
      expect(bridge.configs.first.snapshot, original);
      await tester.tap(find.byKey(const ValueKey('theme-menu:day')));
      await tester.pumpAndSettle();
      expect(find.byKey(const ValueKey('theme-duplicate:day')), findsOneWidget);
      expect(find.text('Delete'), findsNothing);
      await tester.tap(find.byKey(const ValueKey('theme-menu:day')));
      await tester.pumpAndSettle();
      await tester.tap(find.byKey(const ValueKey('theme-menu:night')));
      await tester.pumpAndSettle();
      await tester.tap(find.text('Delete'));
      await tester.pumpAndSettle();
      expect(
        find.text('Delete “Night”? This cannot be undone.'),
        findsOneWidget,
      );
      await tester.tap(find.text('Delete').last);
      await tester.pumpAndSettle();
      expect(bridge.configs.map((config) => config.id), ['day']);
      expect(bridge.active, 'day');
    },
  );

  testWidgets(
    'saved themes share one card layout without an extra appearance entry',
    (tester) async {
      final bridge = _ThemeBridge();
      await _mount(tester, bridge);
      expect(find.byKey(const ValueKey('theme-config-custom')), findsNothing);
      expect(find.byKey(const ValueKey('theme-card:day')), findsOneWidget);
      expect(find.byKey(const ValueKey('theme-card:night')), findsOneWidget);
      expect(
        bridge.calls.where(
          (call) =>
              {'create', 'apply', 'patchAppearance'}.contains(call.methodName),
        ),
        isEmpty,
      );
      expect(
        bridge.calls.where((call) => call.methodName == 'useCustomAppearance'),
        isEmpty,
      );
    },
  );
  testWidgets(
    'edit applies the chosen card before opening its editor and blocks failures',
    (tester) async {
      final bridge = _ThemeBridge();
      final edited = <String>[];
      await _mount(
        tester,
        bridge,
        onEdit: (name) async {
          expect(bridge.active, 'night');
          edited.add(name);
        },
      );
      bridge.failure = StateError('Cannot apply');
      await tester.tap(find.byKey(const ValueKey('theme-edit:night')));
      await tester.pumpAndSettle();
      expect(edited, isEmpty);
      expect(bridge.active, 'day');
      bridge.failure = null;
      await tester.tap(find.byKey(const ValueKey('theme-edit:night')));
      await tester.pumpAndSettle();
      expect(edited, ['Night']);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'preview shows the saved snapshot without selecting or writing it',
    (tester) async {
      final bridge = _ThemeBridge();
      await _mount(tester, bridge);
      await tester.tap(find.byKey(const ValueKey('theme-preview:night')));
      await tester.pumpAndSettle();
      final previewContext = tester.element(
        find.descendant(
          of: find.byType(Dialog),
          matching: find.byType(ChatAppearancePreview),
        ),
      );
      expect(
        OperitTheme.of(previewContext).themePreferenceSnapshot.themeMode,
        ThemeMode.dark,
      );
      final renderer = tester.widget<StreamMarkdownRenderer>(
        find.descendant(
          of: find.byType(Dialog),
          matching: find.byType(StreamMarkdownRenderer),
        ),
      );
      expect(renderer.state!.renderNodes, isNotEmpty);
      expect(renderer.state!.streamParsingCompletedSuccessfully, isTrue);
      expect(bridge.active, 'day');
      expect(
        bridge.calls.where(
          (call) => !{'getToolPkgContainerRuntimes'}.contains(call.methodName),
        ),
        isEmpty,
      );
      expect(
        find.byKey(const ValueKey('theme-preview-dialog-apply')),
        findsOneWidget,
      );
      expect(find.byType(OperitDialogActionBar), findsNothing);
      await tester.tap(find.byTooltip('Close'));
      await tester.pumpAndSettle();
      expect(find.byType(Dialog), findsNothing);
      expect(bridge.active, 'day');
    },
  );

  testWidgets(
    'active theme preview opens showcase with top-right close button and temporary mode toggle',
    (tester) async {
      final bridge = _ThemeBridge();
      final edited = <String>[];
      await _mount(
        tester,
        bridge,
        size: const Size(1000, 800),
        onEdit: (name) async => edited.add(name),
      );
      await tester.tap(find.byKey(const ValueKey('theme-preview:day')));
      await tester.pumpAndSettle();

      expect(find.byType(OperitDialogActionBar), findsNothing);
      expect(
        find.byKey(const ValueKey('theme-preview-dialog-edit')),
        findsNothing,
      );
      expect(
        find.byKey(const ValueKey('theme-preview-dialog-apply')),
        findsNothing,
      );
      expect(find.byTooltip('Close'), findsOneWidget);

      final darkSwitch = find.descendant(
        of: find.byType(Dialog),
        matching: find.text('Dark'),
      );
      await tester.tap(darkSwitch);
      await tester.pumpAndSettle();
      final previewContext = tester.element(
        find.descendant(
          of: find.byType(Dialog),
          matching: find.byType(ChatAppearancePreview),
        ),
      );
      expect(
        OperitTheme.of(previewContext).themePreferenceSnapshot.themeMode,
        ThemeMode.dark,
      );
      expect(bridge.configs.first.snapshot['themeMode'], 'light');

      await tester.tap(find.byTooltip('Close'));
      await tester.pumpAndSettle();
      expect(find.byType(Dialog), findsNothing);
      expect(edited, isEmpty);
    },
  );

  testWidgets(
    'creation opens the editor only after the new theme is selected',
    (tester) async {
      final bridge = _ThemeBridge();
      final edited = <String>[];
      await _mount(
        tester,
        bridge,
        onEdit: (name) async {
          expect(bridge.active, 'created');
          edited.add(name);
        },
      );
      await _openCreation(tester);
      await tester.pumpAndSettle();
      await tester.enterText(find.byType(TextFormField), 'My new theme');
      await tester.tap(find.text('Create'));
      await tester.pumpAndSettle();
      expect(edited, ['My new theme']);
    },
  );
  testWidgets(
    'appearance opens at the library and returns there from its editor',
    (tester) async {
      final bridge = _ThemeBridge();
      await tester.pumpWidget(
        OperitTheme(
          initialThemePreferenceSnapshot:
              UserPreferencesManager.defaultThemePreferenceSnapshot,
          initialThemeIsReady: false,
          unconfiguredChildEnabled: true,
          hostInteractionHostsEnabled: false,
          child: Scaffold(
            body: AppearanceSettingsPanel(
              clients: GeneratedCoreProxyClients(bridge),
            ),
          ),
        ),
      );
      await tester.pumpAndSettle();
      expect(
        find.byKey(const ValueKey('appearance-editor-tabs')),
        findsNothing,
      );
      await tester.tap(find.byKey(const ValueKey('theme-edit:day')));
      await tester.pumpAndSettle();
      expect(bridge.calls.where((call) => call.methodName == 'apply'), isEmpty);
      expect(
        find.byKey(const ValueKey('appearance-editor-tabs')),
        findsOneWidget,
      );
      expect(
        find.descendant(
          of: find.byKey(const ValueKey('appearance-editor-topbar')),
          matching: find.text('Day'),
        ),
        findsOneWidget,
      );
      final firstPreview = tester.state(
        find.byType(ChatAppearancePreview).first,
      );
      await tester.tap(
        find.byKey(const ValueKey('appearance-editor-tab:background')),
      );
      await tester.pumpAndSettle();
      await tester.tap(
        find.byKey(const ValueKey('appearance-editor-tab:theme')),
      );
      await tester.pumpAndSettle();
      expect(
        tester.state(find.byType(ChatAppearancePreview).first),
        same(firstPreview),
      );
      await tester.tap(find.byIcon(Icons.arrow_back));
      await tester.pumpAndSettle();
      expect(
        find.byKey(const ValueKey('appearance-editor-tabs')),
        findsNothing,
      );
      expect(find.byKey(const ValueKey('theme-card:day')), findsOneWidget);
      expect(tester.takeException(), isNull);
      await tester.pumpWidget(const SizedBox.shrink());
    },
  );

  testWidgets(
    'mobile editor keeps the live preview pinned while settings scroll',
    (tester) async {
      final bridge = _ThemeBridge();
      await _pumpEditor(tester, bridge);
      final previewFinder = find.byType(ChatAppearancePreview);
      expect(previewFinder, findsOneWidget);
      final previewState = tester.state(previewFinder);
      final previewTopLeft = tester.getTopLeft(previewFinder);
      final transcript = find.descendant(
        of: previewFinder,
        matching: find.byType(SingleChildScrollView),
      ).first;
      // Keep enough space for message content beside the real composer chrome.
      expect(tester.getSize(transcript).height, greaterThanOrEqualTo(140));
      await tester.drag(_settingsList('theme'), const Offset(0, -800));
      await tester.pumpAndSettle();
      expect(previewFinder, findsOneWidget);
      expect(tester.getTopLeft(previewFinder), previewTopLeft);
      expect(tester.state(previewFinder), same(previewState));
      expect(
        _listState(tester, 'theme').position.pixels,
        greaterThan(0));
      expect(tester.takeException(), isNull);
      await tester.pumpWidget(const SizedBox.shrink());
    },
  );

  testWidgets(
    'mobile preview collapses to a pinned bar and expands back',
    (tester,
  ) async {
      final bridge = _ThemeBridge();
      await _pumpEditor(tester, bridge);
      expect(find.byType(ChatAppearancePreview), findsOneWidget);
      // The expand badge exists only on the collapsed pinned bar.
      final expandBadge = find.text('Expand');
      expect(expandBadge, findsNothing);
      await tester.tap(find.byTooltip('Collapse'));
      await tester.pumpAndSettle();
      expect(find.byType(ChatAppearancePreview), findsNothing);
      expect(expandBadge, findsOneWidget);
      final barTopLeft = tester.getTopLeft(expandBadge);
      await tester.drag(_settingsList('theme'), const Offset(0, -800));
      await tester.pumpAndSettle();
      expect(tester.getTopLeft(expandBadge), barTopLeft);
      await tester.tap(expandBadge);
      await tester.pumpAndSettle();
      expect(find.byType(ChatAppearancePreview), findsOneWidget);
      expect(tester.takeException(), isNull);
      await tester.pumpWidget(const SizedBox.shrink());
    });

  testWidgets(
    'short mobile editor defaults to the collapsed bar without overflowing',
    (tester) async {
      final bridge = _ThemeBridge();
      await _pumpEditor(tester, bridge, size: const Size(700, 420));
      expect(find.byType(ChatAppearancePreview), findsNothing);
      final expandBadge = find.text('Expand');
      expect(expandBadge, findsOneWidget);
      await tester.tap(expandBadge);
      await tester.pumpAndSettle();
      expect(find.byType(ChatAppearancePreview), findsOneWidget);
      expect(tester.takeException(), isNull);
      await tester.pumpWidget(const SizedBox.shrink());
    },
  );

  testWidgets(
    'settings scroll position survives the wide and narrow switch',
    (tester,
  ) async {
      final bridge = _ThemeBridge();
      await _pumpEditor(tester, bridge, size: const Size(1000, 800));
      final wideState = _listState(tester, 'theme');
      final wideOffset = 400.0.clamp(
        0.0,
        wideState.position.maxScrollExtent);
      wideState.position.jumpTo(wideOffset);
      await tester.pumpAndSettle();
      expect(wideState.position.pixels, wideOffset);
      const narrowSize = Size(390, 844);
      tester.view.physicalSize = narrowSize;
      await tester.binding.setSurfaceSize(narrowSize);
      await tester.pumpAndSettle();
      final narrowState = _listState(tester, 'theme');
      expect(narrowState, isNot(same(wideState)));
      final narrowMax = narrowState.position.maxScrollExtent;
      final expected = wideOffset < narrowMax ? wideOffset : narrowMax;
      expect(
        narrowState.position.pixels,
        moreOrLessEquals(expected, epsilon: 1.0),
      );
      expect(tester.takeException(), isNull);
      await tester.pumpWidget(const SizedBox.shrink());
    });

  testWidgets(
    'mobile editor stays pinned and overflow-free at large text scale',
    (tester) async {
      final bridge = _ThemeBridge();
      await _pumpEditor(tester, bridge, textScale: 2.0);
      final previewFinder = find.byType(ChatAppearancePreview);
      expect(previewFinder, findsOneWidget);
      final previewState = tester.state(previewFinder);
      await tester.drag(_settingsList('theme'), const Offset(0, -600));
      await tester.pumpAndSettle();
      expect(tester.state(previewFinder), same(previewState));
      expect(tester.takeException(), isNull);
      await tester.pumpWidget(const SizedBox.shrink());
    },
  );

  testWidgets(
    'gallery, live editor and wallpaper controls share one image thumbnail',
    (tester) async {
      final bridge = _ThemeBridge();
      const path = 'theme-media/preview.png';
      bridge.assets[path] = (await tester.runAsync(_landscapeBackground))!;
      final original = bridge.configs.first;
      final snapshot = ThemePreferenceSnapshot.fromJson({
        ...original.snapshot,
        'useBackgroundImage': true,
        'backgroundImageUri': path,
        'backgroundImageOpacity': 1.0,
      });
      bridge.configs[0] = core.CoreDataPreferencesThemeConfigManagerThemeConfig(
        id: original.id,
        name: original.name,
        createdAt: original.createdAt,
        updatedAt: original.updatedAt,
        snapshot: snapshot.toJson(),
      );
      await _pumpEditor(tester, bridge, initialSnapshot: snapshot);
      await tester.tap(find.byKey(const ValueKey('appearance-editor-tab:background')));
      await tester.pumpAndSettle();
      expect(_settingsList('background'), findsOneWidget);
      final wallpaper = find.byWidgetPredicate(
        (widget) => widget is ResolvedThemeImage && widget.reference == path,
      );
      expect(find.descendant(
        of: find.byType(ChatAppearancePreview),
        matching: wallpaper,
      ), findsOneWidget);
      expect(find.descendant(
        of: _settingsList('background'),
        matching: wallpaper,
      ), findsOneWidget);
      expect(bridge.calls.where((call) => (call.args as Map?)?['path'] == path)
          .map((call) => call.methodName), ['readImageThumbnail']);
      expect(tester.takeException(), isNull);
      await tester.pumpWidget(const SizedBox.shrink());
    },
  );

  testWidgets(
    'image library reads visible rows and opens later images only on scroll',
    (tester) async {
      final bridge = _ThemeBridge();
      bridge.assets['theme-media/forest.png'] = (await tester.runAsync(
        _landscapeBackground,
      ))!;
      final original = bridge.configs.first;
      bridge.configs[0] = core.CoreDataPreferencesThemeConfigManagerThemeConfig(
        id: original.id,
        name: original.name,
        createdAt: 1,
        updatedAt: 1,
        snapshot: {
          ...original.snapshot,
          'useBackgroundImage': true,
          'backgroundImageUri': 'theme-media/forest.png',
          'backgroundImageOpacity': 1.0,
        },
      );
      for (var i = 0; i < 40; i++) {
        final path = 'theme-media/saved-$i.png';
        bridge.assets[path] = bridge.assets['theme-media/forest.png']!;
        bridge.configs.add(core.CoreDataPreferencesThemeConfigManagerThemeConfig(
          id: 'saved-$i', name: 'Saved $i', createdAt: 1, updatedAt: 1,
          snapshot: {...bridge.configs.first.snapshot, 'backgroundImageUri': path},
        ));
      }
      await _mount(tester, bridge, size: const Size(390, 844));
      await tester.runAsync(() async {
        await Future<void>.delayed(const Duration(milliseconds: 100));
      });
      await tester.pumpAndSettle();
      expect(
        bridge.calls
            .where((call) => call.methodName == 'readImageThumbnail')
            .first
            .args,
        {'path': 'theme-media/forest.png'},
      );
      expect(
        bridge.calls.where((call) => call.methodName == 'patchAppearance'),
        isEmpty,
      );
      final preview = tester.getRect(
        find.byKey(const ValueKey('theme-thumbnail:day')),
      );
      final edit = tester.getRect(find.byKey(const ValueKey('theme-edit:day')));
      expect(preview.overlaps(edit), isFalse);
      expect(find.byType(RawImage), findsWidgets);
      final reads = bridge.calls.where((call) => call.methodName == 'readImageThumbnail');
      expect(reads.length, lessThan(10));
      expect(reads.any((call) => (call.args as Map)['path'] == 'theme-media/saved-39.png'), isFalse);
      await tester.scrollUntilVisible(find.byKey(ValueKey('theme-card:${bridge.configs.last.id}')), 500);
      await tester.runAsync(() => Future<void>.delayed(const Duration(milliseconds: 100)));
      await tester.pumpAndSettle();
      expect(reads.any((call) => (call.args as Map)['path'] == 'theme-media/saved-39.png'), isTrue);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'mode shortcut follows each theme snapshot and edits only the active theme',
    (tester) async {
      final bridge = _ThemeBridge();
      final night = Map<String, Object?>.from(bridge.configs.last.snapshot);
      await _mount(
        tester,
        bridge,
        currentSnapshot: ThemePreferenceSnapshot.fromJson({
          ...UserPreferencesManager.defaultThemePreferenceSnapshot.toJson(),
          'themeMode': 'dark',
        }),
      );
      Set<ThemeMode> selected() => {
        tester
            .widget<ThemeActiveHeroStage>(find.byType(ThemeActiveHeroStage))
            .snapshot
            .themeMode,
      };
      expect(selected(), {ThemeMode.light});
      await tester.tap(find.text('System').first);
      await tester.pumpAndSettle();
      expect(selected(), {ThemeMode.system});
      expect(bridge.configs.first.snapshot['themeMode'], 'system');
      expect(bridge.configs.last.snapshot, night);
      final firstSaved = Map<String, Object?>.from(
        bridge.configs.first.snapshot,
      );
      await tester.tap(find.byKey(const ValueKey('theme-apply:night')));
      await tester.pumpAndSettle();
      expect(selected(), {ThemeMode.dark});
      await tester.tap(find.text('Light').first);
      await tester.pumpAndSettle();
      expect(selected(), {ThemeMode.light});
      expect(bridge.configs.last.snapshot['themeMode'], 'light');
      expect(bridge.configs.first.snapshot, firstSaved);
      await tester.tap(find.byKey(const ValueKey('theme-apply:day')));
      await tester.pumpAndSettle();
      expect(selected(), {ThemeMode.system});
      bridge.failure = StateError('Mode save failed');
      await tester.tap(find.text('Dark').first);
      await tester.pumpAndSettle();
      expect(selected(), {ThemeMode.system});
      expect(bridge.configs.first.snapshot, firstSaved);
      expect(find.textContaining('Mode save failed'), findsOneWidget);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets('non-media themes render Linear SVG workspace thumbnails', (
    tester,
  ) async {
    final bridge = _ThemeBridge();
    await _mount(tester, bridge, size: const Size(920, 600));
    await tester.pumpAndSettle();

    expect(
      find.byKey(const ValueKey('theme-linear-svg-preview')),
      findsNWidgets(bridge.configs.length),
    );
    expect(tester.takeException(), isNull);
  });

  testWidgets('installed plugin theme packs render in shelf with import actions', (
    tester) async {
    final bridge = _ThemeBridge()..packages.add(_templatePackage());
    await _mount(tester, bridge, size: const Size(920, 760));
    await tester.pumpAndSettle();

    expect(
      find.byKey(const ValueKey('theme-plugin-template:dev.example.plugin:night'),
        ),
      findsOneWidget,
    );
    expect(find.byKey(const ValueKey('theme-import-toolpkg')), findsOneWidget,
      );
    expect(find.byKey(const ValueKey('theme-open-market')), findsOneWidget);
    expect(tester.takeException(), isNull);
  },
  );

  if (const bool.fromEnvironment('THEME_DESIGN_CAPTURE')) {
    testWidgets('capture the actual monochrome theme editor', (tester) async {
      final font = FontLoader('Aptos')
        ..addFont(
          rootBundle.load('packages/operit_ui/assets/fonts/noto-sans-sc.ttf'),
        );
      await font.load();
      final icons = FontLoader('MaterialIcons')
        ..addFont(rootBundle.load('fonts/MaterialIcons-Regular.otf'));
      await icons.load();
      tester.binding.platformDispatcher.localesTestValue = const [Locale('zh')];
      addTearDown(tester.binding.platformDispatcher.clearLocalesTestValue);
      for (final mode in [ThemeMode.light, ThemeMode.dark]) {
        final snapshot = ThemePreferenceSnapshot.fromJson(
          UserPreferencesManager.defaultThemePreferenceSnapshot.toJson()
            ..['themeMode'] = mode.name
            ..['useCustomColors'] = true
            ..['customPrimaryColor'] = 0xFF000000
            ..['customSecondaryColor'] = 0xFFFFFFFF
            ..['userChatStyle'] = 'bubble'
            ..['aiChatStyle'] = 'bubble',
        );
        final boundary = GlobalKey();
        await _pumpEditor(
          tester,
          _ThemeBridge(),
          size: const Size(1200, 980),
          initialSnapshot: snapshot,
          captureKey: boundary,
        );
        expect(tester.takeException(), isNull);
        await tester.runAsync(() async {
          final image = await (boundary.currentContext!.findRenderObject()!
                  as RenderRepaintBoundary)
              .toImage(pixelRatio: 2);
          final bytes = await image.toByteData(format: ui.ImageByteFormat.png);
          final folder = Platform.environment['OPERIT_THEME_RENDER_DIR']!;
          await Directory(folder).create(recursive: true);
          await File('$folder/monochrome-${mode.name}.png',
          )
              .writeAsBytes(bytes!.buffer.asUint8List());
          image.dispose();
        });
        await tester.pumpWidget(const SizedBox.shrink());
      }
    });
    testWidgets('render the theme library, creation and editor screens', (
      tester,
    ) async {
      final font = FontLoader('Aptos')
        ..addFont(
          rootBundle.load('packages/operit_ui/assets/fonts/noto-sans-sc.ttf'),
        );
      await font.load();
      final icons = FontLoader('MaterialIcons')
        ..addFont(rootBundle.load('fonts/MaterialIcons-Regular.otf'));
      await icons.load();
      final bridge = _ThemeBridge()..configs.clear();
      final background = await tester.runAsync(_landscapeBackground);
      bridge.assets['theme-media/forest.png'] = background!;
      core.CoreDataPreferencesThemeConfigManagerThemeConfig sample(
        String id,
        String name,
        Map<String, Object?> overrides,
      ) => core.CoreDataPreferencesThemeConfigManagerThemeConfig(
        id: id,
        name: name,
        snapshot: {
          ...UserPreferencesManager.defaultThemePreferenceSnapshot.toJson(),
          'themeMode': 'light',
          'showMessageTimestamp': false,
          'showModelProvider': false,
          'showModelName': false,
          'showMessageTokenStats': false,
          'showMessageTimingStats': false,
          ...overrides,
        },
        createdAt: 1,
        updatedAt: 1,
      );
      bridge.configs.addAll([
        sample('day', '澄空', {
          'useCustomColors': true,
          'customPrimaryColor': 0xFF3B82F6,
        }),
        sample('night', '子夜', {
          'themeMode': 'dark',
          'userChatStyle': 'bubble',
          'aiChatStyle': 'bubble',
          'useCustomColors': true,
          'customPrimaryColor': 0xFFB7A0EC,
          'bubbleUserBubbleColor': 0xFF51426B,
        }),
        sample('forest', '松间', {
          'useBackgroundImage': true,
          'backgroundImageUri': 'theme-media/forest.png',
          'backgroundImageOpacity': 1.0,
          'useBackgroundBlur': false,
          'useCustomColors': true,
          'customPrimaryColor': 0xFF32775C,
          'userChatStyle': 'bubble',
          'aiChatStyle': 'bubble',
          'bubbleUserBubbleColor': 0xFFD7EBDD,
          'bubbleAiBubbleColor': 0xFFF0F6EE,
          'inputBackgroundColor': 0xFFEAF1E8,
        }),
        sample('sunset', '落日', {
          'useCustomColors': true,
          'customPrimaryColor': 0xFFAE6540,
          'cursorUserBubbleColor': 0xFFF7E0CB,
          'inputStyle': 'classic',
          'inputBackgroundColor': 0xFFFFF5EC,
        }),
        sample('lavender', '雾紫', {
          'useCustomColors': true,
          'customPrimaryColor': 0xFF8065A7,
          'userChatStyle': 'bubble',
          'aiChatStyle': 'bubble',
          'bubbleUserBubbleColor': 0xFFE8DDF4,
          'bubbleAiBubbleColor': 0xFFF4F0F9,
          'inputBackgroundColor': 0xFFF4F0F9,
        }),
      ]);
      final boundary = GlobalKey();
      tester.binding.platformDispatcher.localesTestValue = const [Locale('zh')];
      addTearDown(tester.binding.platformDispatcher.clearLocalesTestValue);
      tester.view.devicePixelRatio = 1;
      tester.view.physicalSize = const Size(1200, 980);
      addTearDown(tester.view.resetDevicePixelRatio);
      addTearDown(tester.view.resetPhysicalSize);
      await tester.binding.setSurfaceSize(const Size(1200, 980));
      addTearDown(() => tester.binding.setSurfaceSize(null));
      Widget appearance() => RepaintBoundary(
        key: boundary,
        child: OperitTheme(
          key: ValueKey('render-appearance:${bridge.active}'),
          initialThemePreferenceSnapshot: ThemePreferenceSnapshot.fromJson(
            bridge.configs.first.snapshot,
          ),
          initialThemeIsReady: false,
          unconfiguredChildEnabled: true,
          hostInteractionHostsEnabled: false,
          child: Scaffold(
            appBar: AppBar(title: const Text('主题与外观')),
            body: AppearanceSettingsPanel(
              clients: GeneratedCoreProxyClients(bridge),
            ),
          ),
        ),
      );
      await tester.pumpWidget(appearance());
      await tester.pumpAndSettle();
      Future<void> capture(String name) async {
        // Asset decoding uses the engine; let it finish before painting the capture.
        await tester.runAsync(() async {
          await Future<void>.delayed(const Duration(milliseconds: 100));
        });
        await tester.pumpAndSettle();
        expect(tester.takeException(), isNull);
        await tester.runAsync(() async {
          final image =
              await (boundary.currentContext!.findRenderObject()!
                      as RenderRepaintBoundary)
                  .toImage(pixelRatio: 2);
          final bytes = await image.toByteData(format: ui.ImageByteFormat.png);
          final folder =
              Platform.environment['OPERIT_THEME_RENDER_DIR'] ??
              '/tmp/operit-theme-review';
          await Directory(folder).create(recursive: true);
          await File(
            '$folder/$name.png',
          ).writeAsBytes(bytes!.buffer.asUint8List());
          image.dispose();
        });
        debugPrint('Captured $name');
      }

      expect(
        find.byKey(const ValueKey('appearance-editor-tabs')),
        findsNothing,
      );
      await capture('01-theme-library');
      await _openCreation(tester);
      await tester.pumpAndSettle();
      await tester.enterText(find.byType(TextFormField), '我的新主题');
      await tester.tap(
        find.byKey(const ValueKey('theme-source-config:forest')),
      );
      await tester.pumpAndSettle();
      await capture('02-create-theme');
      await tester.tap(find.text('取消'));
      await tester.pumpAndSettle();
      await tester.tap(find.byKey(const ValueKey('theme-edit:day')));
      await tester.pumpAndSettle();
      expect(
        find.byKey(const ValueKey('appearance-editor-tabs')),
        findsOneWidget,
      );
      await capture('03-theme-editor');
      await tester.tap(find.byIcon(Icons.arrow_back));
      await tester.pumpAndSettle();
      expect(
        find.byKey(const ValueKey('appearance-editor-tabs')),
        findsNothing,
      );
      tester.view.physicalSize = const Size(390, 844);
      await tester.binding.setSurfaceSize(const Size(390, 844));
      await tester.pumpAndSettle();
      await capture('04-theme-library-mobile');
      await tester.tap(find.byKey(const ValueKey('theme-edit:day')));
      await tester.pumpAndSettle();
      await capture('05-theme-editor-mobile');
      await tester.tap(find.byIcon(Icons.arrow_back));
      await tester.pumpAndSettle();
      tester.view.physicalSize = const Size(1100, 500);
      await tester.binding.setSurfaceSize(const Size(1100, 500));
      await tester.pumpAndSettle();
      await _openCreation(tester);
      await tester.pumpAndSettle();
      await tester.enterText(find.byType(TextFormField), '自适应主题');
      await capture('06-create-theme-short-window');
      await tester.tap(find.text('取消'));
      await tester.pumpAndSettle();
      bridge.configs
        ..clear()
        ..add(
          sample('migrated', '默认主题', {
            'themeMode': 'dark',
            'useBackgroundImage': true,
            'backgroundImageUri': 'theme-media/forest.png',
            'backgroundImageOpacity': 1.0,
            'useCustomColors': true,
            'customPrimaryColor': 0xFF32775C,
          }),
        );
      bridge.active = 'migrated';
      bridge._publish();
      tester.view.physicalSize = const Size(1000, 600);
      await tester.binding.setSurfaceSize(const Size(1000, 600));
      await tester.pumpAndSettle();
      await tester.pumpWidget(appearance());
      await tester.pumpAndSettle();
      await capture('07-default-theme-from-current-appearance');
      await tester.pumpWidget(const SizedBox.shrink());
    });
  }
}

/// Mounts a compact actual selector with the formal localization and generated proxy dependencies.
Future<void> _mount(
  WidgetTester tester,
  _ThemeBridge bridge, {
  Size size = const Size(1000, 800),
  Locale locale = const Locale('en'),
  Future<void> Function(String)? onEdit,
  ThemePreferenceSnapshot? currentSnapshot,
  double textScale = 1,
  bool waitForCatalog = true,
}) async {
  tester.view.devicePixelRatio = 1;
  tester.view.physicalSize = size;
  addTearDown(tester.view.resetDevicePixelRatio);
  addTearDown(tester.view.resetPhysicalSize);
  await tester.binding.setSurfaceSize(size);
  addTearDown(() => tester.binding.setSurfaceSize(null));
  await tester.pumpWidget(
    MaterialApp(
      locale: locale,
      theme: buildOperitThemeData(
        ColorScheme.fromSeed(seedColor: const Color(0xFFBBDEFB)),
        currentSnapshot ??
            UserPreferencesManager.defaultThemePreferenceSnapshot,
        fontFamily: 'Aptos',
        fontFamilyFallback: const <String>[],
      ),
      builder: (context, child) => MediaQuery(
        data: MediaQuery.of(
          context,
        ).copyWith(textScaler: TextScaler.linear(textScale)),
        child: child!,
      ),
      localizationsDelegates: AppLocalizations.localizationsDelegates,
      supportedLocales: AppLocalizations.supportedLocales,
      home: Scaffold(
        body: SizedBox.expand(
          child: StatefulBuilder(
            builder: (context, update) => ThemeConfigurationControl(
              clients: GeneratedCoreProxyClients(bridge),
              onEdit: onEdit,
            ),
          ),
        ),
      ),
    ),
  );
  if (waitForCatalog) await tester.pumpAndSettle();
  expect(tester.takeException(), isNull);
}

/// Pumps the appearance route at an explicit window size and opens the editor.
Future<void> _pumpEditor(
  WidgetTester tester,
  _ThemeBridge bridge, {
  Size size = const Size(390, 844),
  double textScale = 1,
  ThemePreferenceSnapshot? initialSnapshot,
  GlobalKey? captureKey,
}) async {
  tester.view.devicePixelRatio = 1;
  tester.view.physicalSize = size;
  addTearDown(tester.view.resetDevicePixelRatio);
  addTearDown(tester.view.resetPhysicalSize);
  await tester.binding.setSurfaceSize(size);
  addTearDown(() => tester.binding.setSurfaceSize(null));
  final app = OperitTheme(
    preferencesManager: UserPreferencesManager(
      clients: GeneratedCoreProxyClients(bridge),
    ),
    initialThemePreferenceSnapshot:
        initialSnapshot ?? UserPreferencesManager.defaultThemePreferenceSnapshot,
    initialThemeIsReady: false,
    unconfiguredChildEnabled: true,
    hostInteractionHostsEnabled: false,
    child: MediaQuery(
      data: MediaQueryData.fromView(tester.view,
      ).copyWith(
        textScaler: TextScaler.linear(textScale)),
      child: Scaffold(
        body: AppearanceSettingsPanel(
          clients: GeneratedCoreProxyClients(bridge),
        ),
      ),
    ),
  );
  await tester.pumpWidget(
    captureKey == null ? app : RepaintBoundary(key: captureKey, child: app),
  );
  await tester.pumpAndSettle();
  await tester.tap(find.byKey(const ValueKey('theme-edit:day')));
  await tester.pumpAndSettle();
  expect(
    find.byKey(const ValueKey('appearance-editor-tabs')),
    findsOneWidget);
}

/// Locates one category's settings list by its persistent storage identity.
Finder _settingsList(String storageId) => find.byKey(
  PageStorageKey<String>('appearance-settings-list:$storageId'));

/// Reaches the scrollable state inside one category's settings list.
ScrollableState _listState(WidgetTester tester, String storageId) {
  return tester.state(
    find
        .descendant(
          of: _settingsList(storageId),
          matching: find.byType(Scrollable),
        )
        .first,
  );
}

/// Controls only the external theme-owner boundary while the actual widget and codecs execute.
class _ThemeBridge extends OperitRuntimeBridge {
  /// Declares the two genuine configuration records supplied to the selector test.
  _ThemeBridge() : configs = [_config('day', 'Day'), _config('night', 'Night')];

  final List<core.CoreDataPreferencesThemeConfigManagerThemeConfig> configs;
  final List<Map<String, Object?>> packages = [];
  final Map<String, Object?> preferences = {};
  final Map<String, Uint8List> assets = {};
  final List<CoreCallRequest> calls = [];
  Iterable<CoreCallRequest> get appearanceWrites =>
      calls.where((call) => call.methodName == 'patchAppearance');
  final Map<CoreWatchRequest, StreamController<CoreEvent>> watches = {};
  String? active = 'day';
  Object? failure;
  bool publishInitialCatalog = true;

  /// Encodes only supported owner operations and publishes committed state after acknowledgements.
  @override
  Future<Uint8List> callBytes(CoreCallRequest request) async {
    calls.add(request);
    final args = request.args as Map;
    Object? result;
    switch (request.methodName) {
      case 'list':
        result = configs.map((config) => config.toJson()).toList();
      case 'getToolPkgPublicApiOwners':
      case 'getToolPkgUiRoutes':
        result = [];
      case 'getToolPkgContainerRuntimes':
        result = packages;
      case 'getPreferences':
        result = preferences;
      case 'patchAppearance':
        if (failure case final Object error) throw error;
        for (final key in args['removeKeys'] as List) {
          preferences.remove(key);
        }
        preferences.addAll(Map<String, Object?>.from(args['values'] as Map));
        final index = configs.indexWhere((config) => config.id == active);
        final old = configs[index];
        configs[index] = core.CoreDataPreferencesThemeConfigManagerThemeConfig(
          id: old.id,
          name: old.name,
          createdAt: old.createdAt,
          updatedAt: 2,
          snapshot: {
            ...old.snapshot,
            if ((args['values'] as Map).containsKey('theme_mode'))
              'themeMode': (args['values'] as Map)['theme_mode'],
          },
        );
        result = configs[index].toJson();
        _publish();
      case 'readImageThumbnail':
        result = assets[args['path']]!;
      case 'apply':
        if (failure case final Object error) throw error;
        active = args['id'] as String;
        result = configs.singleWhere((config) => config.id == active).toJson();
        _publish();
      case 'create':
        final config = core.CoreDataPreferencesThemeConfigManagerThemeConfig(
          id: 'created',
          name: args['name'] as String,
          snapshot: Map<String, Object?>.from(args['snapshot'] as Map),
          createdAt: 1,
          updatedAt: 1,
        );
        configs.add(config);
        result = config.toJson();
        _publish();
      case 'get':
        result = configs
            .singleWhere((config) => config.id == args['id'])
            .toJson();
      case 'rename':
        final index = configs.indexWhere((config) => config.id == args['id']);
        final old = configs[index];
        configs[index] = core.CoreDataPreferencesThemeConfigManagerThemeConfig(
          id: old.id,
          name: args['name'] as String,
          snapshot: old.snapshot,
          createdAt: old.createdAt,
          updatedAt: 2,
        );
        result = configs[index].toJson();
        _publish();
      case 'delete':
        if (args['id'] == active) {
          throw StateError('Cannot delete active configuration');
        }
        configs.removeWhere((config) => config.id == args['id']);
        result = null;
        _publish();
      default:
        throw StateError(
          'Unexpected theme owner operation: ${request.methodName}',
        );
    }
    return encodeCoreLink({'Ok': result});
  }

  /// Publishes the real declared owner input over the generated typed watch codec.
  @override
  Stream<CoreEvent> watchStream(CoreWatchRequest request) {
    if (request.propertyName != 'watch') {
      throw StateError('Unexpected theme watch');
    }
    late StreamController<CoreEvent> controller;
    controller = StreamController<CoreEvent>(
      onListen: () {
        if (publishInitialCatalog) controller.add(_event(request));
      },
      onCancel: () => watches.remove(request),
    );
    watches[request] = controller;
    return controller.stream;
  }

  /// Emits one committed catalog update to every actual widget subscription.
  void _publish() {
    for (final entry in watches.entries) {
      entry.value.add(_event(entry.key));
    }
  }

  /// Encodes a complete typed catalog event without a stringified payload.
  CoreEvent _event(CoreWatchRequest request) => CoreEvent.raw(
    requestId: request.requestId,
    target: request.target,
    propertyName: request.propertyName,
    kind: 'Changed',
    decodeValue: decodeCoreLink<Object?>,
    valueBytes: encodeCoreLink(
      core.ThemeConfigState(
        configs: configs,
        activeThemeConfigId: active,
      ).toJson(),
    ),
  );

  /// Rejects unrelated push requests instead of simulating another host capability.
  @override
  Future<CorePushSink> push(CorePushRequest request) =>
      throw StateError('Unexpected theme push');

  /// Rejects snapshot requests because this selector observes the actual stream contract.
  @override
  Future<CoreEvent> watchSnapshot(CoreWatchRequest request) =>
      throw StateError('Unexpected theme snapshot');
}

/// Builds one complete explicit named-theme record for the external catalog fixture.
core.CoreDataPreferencesThemeConfigManagerThemeConfig _config(
  String id,
  String name,
) => core.CoreDataPreferencesThemeConfigManagerThemeConfig(
  id: id,
  name: name,
  snapshot: {
    ...UserPreferencesManager.defaultThemePreferenceSnapshot.toJson(),
    'themeMode': id == 'night' ? 'dark' : 'light',
  },
  createdAt: 1,
  updatedAt: 1,
);

/// Supplies an ordinary plugin registry entry with a visible template declaration.
Map<String, Object?> _templatePackage() => <String, Object?>{
  'packageName': 'dev.example.plugin',
  'displayName': <String, Object?>{
    'values': <String, String>{'en': 'Plugin'},
  },
  'description': <String, Object?>{
    'values': <String, String>{'en': 'Example'},
  },
  'logoResource': null,
  'marketOrigin': null,
  'version': '1.0',
  'apiVersion': '1',
  'mainEntry': '',
  'sourceType': 'EXTERNAL',
  'sourcePath': 'host:///plugin.toolpkg',
  'themes': <Object?>[
    <String, Object?>{
      'id': 'night',
      'path': 'theme.json',
      'preview': 'preview.png',
      'files': <Object?>[],
    },
  ],
  for (final key in <String>[
    'requires',
    'author',
    'subpackages',
    'resources',
    'wasmModules',
    'workflowTemplates',
    'workspaceTemplates',
    'uiModules',
    'uiRoutes',
    'chatComposerSlots',
    'navigationEntries',
    'desktopWidgets',
    'appLifecycleHooks',
    'messageProcessingPlugins',
    'messageTransformHooks',
    'xmlRenderPlugins',
    'inputMenuTogglePlugins',
    'chatInputHooks',
    'chatViewHooks',
    'chatMessageHooks',
    'chatLifecycleHooks',
    'chatMessageMenuItems',
    'chatRuntimeHooks',
    'hostEventHooks',
    'toolLifecycleHooks',
    'promptInputHooks',
    'promptHistoryHooks',
    'promptEstimateHistoryHooks',
    'systemPromptComposeHooks',
    'toolPromptComposeHooks',
    'promptFinalizeHooks',
    'promptEstimateFinalizeHooks',
    'summaryGenerateHooks',
    'coreCommands',
    'aiProviders',
    'manifestExtensionHandlers',
  ])
    key: <Object?>[],
};

/// Creates a real saved background asset for render and storage-path coverage.
Future<Uint8List> _landscapeBackground() async {
  final recorder = ui.PictureRecorder();
  final canvas = Canvas(recorder);
  const bounds = Rect.fromLTWH(0, 0, 640, 400);
  canvas.drawRect(
    bounds,
    Paint()
      ..shader = const LinearGradient(
        begin: Alignment.topCenter,
        end: Alignment.bottomCenter,
        colors: [Color(0xFFC8E0DB), Color(0xFFF4E7C9)],
      ).createShader(bounds),
  );
  canvas.drawCircle(
    const Offset(475, 94),
    38,
    Paint()..color = const Color(0xFFFDF0C6),
  );
  for (final layer in [
    (const Color(0xFF8DAF9E), 200.0, 35.0),
    (const Color(0xFF5C8977), 270.0, -10.0),
    (const Color(0xFF315F51), 345.0, 55.0),
  ]) {
    final path = Path()
      ..moveTo(0, layer.$2)
      ..cubicTo(
        150,
        layer.$2 - 120 + layer.$3,
        280,
        layer.$2 + 60,
        420,
        layer.$2 - 30,
      )
      ..quadraticBezierTo(540, layer.$2 - 100, 640, layer.$2 - 20)
      ..lineTo(640, 400)
      ..lineTo(0, 400)
      ..close();
    canvas.drawPath(path, Paint()..color = layer.$1);
  }
  final picture = recorder.endRecording();
  final image = await picture.toImage(640, 400);
  final bytes = await image.toByteData(format: ui.ImageByteFormat.png);
  image.dispose();
  picture.dispose();
  return bytes!.buffer.asUint8List();
}
