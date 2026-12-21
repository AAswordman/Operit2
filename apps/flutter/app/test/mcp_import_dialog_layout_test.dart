import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:operit2/l10n/generated/app_localizations.dart';
import 'package:operit2/core/bridge/OperitRuntimeBridge.dart';
import 'package:operit2/core/proxy/generated/CoreProxyClients.g.dart';
import 'package:operit2/ui/features/packages/dialogs/MCPImportDialog.dart';
import 'package:operit_ui/operit_ui.dart';

/// Checks the import dialog at phone, large-text, and desktop sizes.
void main() {
  for (final (width, scale) in <(double, double)>[
    (320, 1),
    (360, 1),
    (393, 1),
    (393, 1.6),
    (1000, 1),
  ]) {
    testWidgets('MCP choices stay readable at $width with text scale $scale', (
      tester,
    ) async {
      await _openDialog(tester, width: width, scale: scale);

      final labelTops = <double>[];
      for (final label in ['ZIP', 'GitHub', '配置', '表单']) {
        final choice = find.widgetWithText(TextButton, label);
        expect(choice.hitTestable(), findsOneWidget);
        final paragraph = tester.renderObject<RenderParagraph>(
          find.descendant(of: choice, matching: find.text(label)),
        );
        expect(paragraph.didExceedMaxLines, isFalse);
        final boxes = paragraph.getBoxesForSelection(
          TextSelection(baseOffset: 0, extentOffset: label.length),
        );
        expect(boxes.map((box) => box.top).toSet(), hasLength(1));
        expect(boxes.last.right, lessThanOrEqualTo(paragraph.size.width + 0.5));
        expect(tester.getSize(choice).height, greaterThanOrEqualTo(48));
        labelTops.add(tester.getTopLeft(choice).dy);
      }
      if (width <= 393) {
        expect(labelTops.toSet().length, greaterThan(1));
      } else {
        expect(labelTops.toSet(), hasLength(1));
      }

      for (final (label, field, action) in [
        ('GitHub', 'GitHub 仓库 URL', '安装'),
        ('配置', 'MCP 配置', '合并'),
        ('表单', '服务 ID', '合并'),
        ('ZIP', 'MCP ID', '安装'),
      ]) {
        await tester.tap(find.widgetWithText(TextButton, label));
        await tester.pumpAndSettle();
        expect(find.text(field), findsOneWidget);
        expect(find.text(action).hitTestable(), findsOneWidget);
        expect(tester.takeException(), isNull, reason: 'Switching to $label');
      }
    });
  }

  testWidgets('keyboard leaves actions visible and form fields scrollable', (
    tester,
  ) async {
    await _openDialog(tester, width: 393);
    await tester.tap(find.widgetWithText(TextButton, '表单'));
    await tester.pumpAndSettle();
    addTearDown(tester.view.resetViewInsets);
    tester.view.viewInsets = FakeViewPadding(
      bottom: 300 * tester.view.devicePixelRatio,
    );
    await tester.pumpAndSettle();

    expect(find.text('合并').hitTestable(), findsOneWidget);
    expect(find.text('关闭').hitTestable(), findsOneWidget);
    final environmentField = find.widgetWithText(TextFormField, '环境变量');
    await tester.ensureVisible(environmentField);
    await tester.pumpAndSettle();
    expect(environmentField.hitTestable(), findsOneWidget);
    expect(tester.takeException(), isNull);
  });
}

/// Opens the production dialog without connecting to or changing MCP servers.
Future<void> _openDialog(
  WidgetTester tester, {
  required double width,
  double scale = 1,
}) async {
  // The selector follows the system locale while form fields read MaterialApp.
  tester.platformDispatcher.localesTestValue = const [Locale('zh')];
  addTearDown(tester.platformDispatcher.clearLocalesTestValue);
  await tester.binding.setSurfaceSize(Size(width, 850));
  addTearDown(() => tester.binding.setSurfaceSize(null));
  await tester.pumpWidget(
    MaterialApp(
      locale: const Locale('zh'),
      localizationsDelegates: AppLocalizations.localizationsDelegates,
      supportedLocales: AppLocalizations.supportedLocales,
      theme: buildOperitThemeData(
        ColorScheme.fromSeed(seedColor: const Color(0xff455f91)),
        ThemePreferenceDefaults.snapshot,
        fontFamily: 'Ahem',
        fontFamilyFallback: const [],
      ).copyWith(splashFactory: NoSplash.splashFactory),
      builder: (context, child) => MediaQuery(
        data: MediaQuery.of(
          context,
        ).copyWith(textScaler: TextScaler.linear(scale)),
        child: child!,
      ),
      home: Scaffold(
        body: Builder(
          builder: (context) => TextButton(
            onPressed: () => showDialog<void>(
              context: context,
              builder: (_) => MCPImportDialog(
                clients: GeneratedCoreProxyClients(_UnusedBridge()),
              ),
            ),
            child: const Text('Open'),
          ),
        ),
      ),
    ),
  );
  await tester.tap(find.text('Open'));
  await tester.pumpAndSettle();
}

/// Rejects any unexpected runtime access during layout-only interaction.
class _UnusedBridge extends OperitRuntimeBridge {
  /// Makes unexpected Core access fail this layout regression immediately.
  @override
  dynamic noSuchMethod(Invocation invocation) =>
      throw StateError('Unexpected runtime call: ${invocation.memberName}');
}
