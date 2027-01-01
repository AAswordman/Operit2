import 'dart:ui' as ui;

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:operit2/ui/features/chat/components/part/ChatActivityDisclosure.dart';
import 'package:operit2/ui/features/chat/components/part/ToolDisplayComponents.dart';
import 'package:operit2/ui/common/markdown/MarkdownRemoteImage.dart';

const _directoryDisplay = ToolDisplayDeclaration(
  labels: {'en': 'List'},
  icon: 'folder',
  targetParameter: 'path',
  resultRenderer: ToolResultRenderer.directory,
);

/// Hosts tool details at a constrained chat width without a native runtime.
Widget _host(Widget child, {double width = 600, double textScale = 1}) {
  return MaterialApp(
    home: Scaffold(
      body: MediaQuery(
        data: MediaQueryData(textScaler: TextScaler.linear(textScale)),
        child: Align(
          alignment: Alignment.topLeft,
          child: SizedBox(width: width, child: child),
        ),
      ),
    ),
  );
}

/// Builds a declared directory call with independently readable raw output.
ToolCallRow _directory({
  int count = 3,
  String result = 'Raw directory output',
}) {
  return ToolCallRow(
    isStreaming: false,
    presentation: ToolPresentation.fromCall(
      'arbitrary:directory',
      '<param name="path">/operitapp/workspaces/11111</param>',
      result: result,
      isSuccess: true,
      display: _directoryDisplay,
      resultData: {
        'path': '/operitapp/workspaces/11111',
        'entries': [
          for (var index = 0; index < count; index++)
            {
              'name': index == 0 ? '.operit' : 'document_$index.txt',
              'isDirectory': index == 0,
              'size': index == 0 ? 0 : 42,
            },
        ],
      },
    ),
  );
}

/// Guards tool expansion density, payload access, and narrow-screen layout.
void main() {
  testWidgets('only direct read_file images get a separate preview', (
    tester,
  ) async {
    const result =
        'Content of photo.jpg:\n<link type="image" id="pool-13"></link>';
    expect(
      ToolPresentation.fromResult(
        'other',
        result,
        isSuccess: true,
      ).readFileImage,
      isNull,
    );
    expect(
      ToolPresentation.fromResult(
        'read_file',
        '$result\ntail',
        isSuccess: true,
      ).readFileImage,
      isNull,
    );
    await tester.pumpWidget(
      _host(
        ToolCallRow(
          isStreaming: false,
          presentation: ToolPresentation.fromResult(
            'read_file',
            result,
            isSuccess: true,
          ),
        ),
      ),
    );
    await tester.tap(find.text('read_file'));
    await tester.pump();
    final preview = tester.widget<MarkdownRemoteImage>(
      find.byType(MarkdownRemoteImage),
    );
    expect(preview.imageId, 'pool-13');
    expect(preview.url, 'photo.jpg');
    expect(find.byType(LinearProgressIndicator), findsOneWidget);
    final detail = tester.widget<ToolInlineDetailSurface>(
      find.byType(ToolInlineDetailSurface),
    );
    expect(detail.initiallyCollapsed, isTrue);
    expect(detail.text, 'Image · photo.jpg');
  });

  testWidgets('tool header exposes status and one accessible disclosure', (
    tester,
  ) async {
    await tester.pumpWidget(_host(_directory()));
    final header = find.semantics.byLabel(RegExp(r'List\s+/operitapp/workspaces/11111'));
    expect(header, findsOne);
    expect(find.semantics.byLabel('List'), findsNothing);
    final closed = header.evaluate().single.getSemanticsData();
    expect(closed.value, 'Completed');
    expect(closed.hint, 'Expand tool details');
    expect(closed.flagsCollection.isButton, isTrue);
    expect(closed.flagsCollection.isExpanded, ui.Tristate.isFalse);
    expect(closed.hasAction(ui.SemanticsAction.expand), isTrue);
    tester.semantics.tap(header);
    await tester.pumpAndSettle();

    final opened = header.evaluate().single.getSemanticsData();
    expect(opened.flagsCollection.isExpanded, ui.Tristate.isTrue);
    expect(opened.hint, 'Collapse tool details');
    expect(find.semantics.byValue('document_1.txt'), findsOne);
    tester.semantics.performAction(header, ui.SemanticsAction.collapse);
    await tester.pumpAndSettle();
    expect(find.text('document_1.txt'), findsNothing);
  });

  testWidgets('a tool without details reports status without a tap action', (
    tester,
  ) async {
    for (final running in [true, false]) {
      await tester.pumpWidget(
        _host(
          ToolCallRow(
            presentation: ToolPresentation.fromCall(
              'Ping',
              '',
              isSuccess: false,
            ),
            isStreaming: running,
          ),
        ),
      );
      final data = find.semantics
          .byLabel('Ping')
          .evaluate()
          .single
          .getSemanticsData();
      expect(data.value, running ? 'Tool running...' : 'Failed');
      expect(data.flagsCollection.isButton, isFalse);
      expect(data.flagsCollection.isExpanded, ui.Tristate.none);
      expect(data.hasAction(ui.SemanticsAction.tap), isFalse);
    }
  });

  testWidgets('tool body animates in and remains mounted while folding', (
    tester,
  ) async {
    await tester.pumpWidget(_host(_directory()));
    final row = find.byType(ToolCallRow);
    final closedHeight = tester.getSize(row).height;

    await tester.tap(find.text('List'));
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 80));
    final openingHeight = tester.getSize(row).height;
    await tester.pumpAndSettle();
    final openHeight = tester.getSize(row).height;
    expect(openingHeight, greaterThan(closedHeight));
    expect(openingHeight, lessThan(openHeight));

    final switcher = tester.widget<AnimatedSwitcher>(
      find.descendant(of: row, matching: find.byType(AnimatedSwitcher)).first,
    );
    expect(switcher.duration, ChatActivityDisclosure.duration);
    expect(switcher.reverseDuration, ChatActivityDisclosure.duration);
    expect(switcher.switchInCurve, ChatActivityDisclosure.curve);
    expect(switcher.switchOutCurve, ChatActivityDisclosure.curve);

    await tester.tap(find.text('List'));
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 80));
    expect(find.text('document_1.txt'), findsOneWidget);
    expect(tester.getSize(row).height, greaterThan(closedHeight));
    expect(tester.getSize(row).height, lessThan(openHeight));
    await tester.pumpAndSettle();
    expect(find.text('document_1.txt'), findsNothing);
    expect(tester.getSize(row).height, closedHeight);
  });

  testWidgets('payload uses the same motion and handles rapid reversal', (
    tester,
  ) async {
    await tester.pumpWidget(
      _host(
        const ToolInlineDetailSurface(
          title: 'Parameters',
          text: 'payload',
          initiallyCollapsed: true,
        ),
      ),
    );
    final surface = find.byType(ToolInlineDetailSurface);
    final closedHeight = tester.getSize(surface).height;
    await tester.tap(find.text('Parameters'));
    await tester.pumpAndSettle();
    final openHeight = tester.getSize(surface).height;
    await tester.tap(find.text('Parameters'));
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 80));
    expect(find.text('payload'), findsOneWidget);
    expect(tester.getSize(surface).height, greaterThan(closedHeight));
    expect(tester.getSize(surface).height, lessThan(openHeight));
    await tester.tap(find.text('Parameters'));
    await tester.pumpAndSettle();
    expect(find.text('payload'), findsOneWidget);
    expect(tester.getSize(surface).height, openHeight);
    expect(tester.takeException(), isNull);
  });

  testWidgets('directory expansion stays compact without duplicate paths', (
    tester,
  ) async {
    await tester.pumpWidget(_host(_directory()));
    await tester.tap(find.text('List'));
    await tester.pumpAndSettle();

    expect(find.text('/operitapp/workspaces/11111'), findsOneWidget);
    expect(find.text('path: /operitapp/workspaces/11111'), findsNothing);
    expect(find.text('Raw directory output'), findsNothing);
    expect(find.byType(ListTile), findsNothing);
    expect(find.byType(ExpansionTile), findsNothing);
    expect(find.text('.operit'), findsOneWidget);
    expect(find.text('0 B'), findsNothing);
    expect(tester.getSize(find.byType(ToolCallRow)).height, lessThan(200));

    await tester.tap(find.text('Parameters'));
    await tester.pumpAndSettle();
    expect(find.text('path: /operitapp/workspaces/11111'), findsOneWidget);
    await tester.tap(find.text('Result'));
    await tester.pumpAndSettle();
    expect(find.text('Raw directory output'), findsOneWidget);
    expect(find.text('Result'), findsOneWidget);
    expect(tester.takeException(), isNull);
  });

  testWidgets('structured-only results keep JSON collapsed', (tester) async {
    await tester.pumpWidget(_host(_directory(result: '')));
    await tester.tap(find.text('List'));
    await tester.pumpAndSettle();

    expect(find.text('document_1.txt'), findsOneWidget);
    expect(find.byType(SelectableText), findsNWidgets(3));
    await tester.tap(find.text('Result'));
    await tester.pumpAndSettle();
    final payloads = tester.widgetList<SelectableText>(
      find.byType(SelectableText),
    );
    expect(payloads.any((text) => text.data!.startsWith('{')), isTrue);
  });

  testWidgets('an empty directory has an explicit compact result', (
    tester,
  ) async {
    await tester.pumpWidget(_host(_directory(count: 0)));
    await tester.tap(find.text('List'));
    await tester.pumpAndSettle();

    expect(find.text('This folder is empty'), findsOneWidget);
    expect(find.text('/operitapp/workspaces/11111'), findsOneWidget);
  });

  testWidgets('long directory listings scroll within a bounded result', (
    tester,
  ) async {
    await tester.pumpWidget(_host(_directory(count: 100)));
    await tester.tap(find.text('List'));
    await tester.pumpAndSettle();

    expect(tester.getSize(find.byType(DirectoryListingDisplay)).height, 248);
    final scroll = find.descendant(
      of: find.byType(DirectoryListingDisplay),
      matching: find.byType(SingleChildScrollView),
    );
    await tester.drag(scroll, const Offset(0, -4000));
    await tester.pumpAndSettle();
    expect(find.text('document_99.txt').hitTestable(), findsOneWidget);
    expect(tester.takeException(), isNull);
  });

  testWidgets('directory details fit narrow screens and larger chat text', (
    tester,
  ) async {
    await tester.pumpWidget(_host(_directory(), width: 280, textScale: 1.6));
    await tester.tap(find.text('List'));
    await tester.pumpAndSettle();

    expect(find.text('document_1.txt'), findsOneWidget);
    expect(tester.takeException(), isNull);
  });

  testWidgets(
    'long plain output stays readable, scrollable and fully copyable',
    (tester) async {
      final output = List.generate(
        100,
        (index) => 'output line $index',
      ).join('\n');
      String? copied;
      tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
        SystemChannels.platform,
        (call) async {
          if (call.method == 'Clipboard.setData') {
            copied = (call.arguments as Map)['text'] as String;
          }
          return null;
        },
      );
      addTearDown(() {
        tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
          SystemChannels.platform,
          null,
        );
      });
      await tester.pumpWidget(
        _host(
          ToolInlineDetailSurface(title: 'Result', text: output),
          width: 280,
        ),
      );

      expect(
        tester.getSize(find.byType(ToolInlineDetailSurface)).height,
        lessThan(300),
      );
      expect(
        tester.widget<SelectableText>(find.byType(SelectableText)).data,
        output,
      );
      await tester.drag(
        find.byType(SingleChildScrollView),
        const Offset(0, -4000),
      );
      await tester.pumpAndSettle();
      await tester.tap(find.byIcon(Icons.copy));
      expect(copied, output);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets('streaming updates retain the user disclosure choice', (
    tester,
  ) async {
    await tester.pumpWidget(
      _host(
        const ToolInlineDetailSurface(
          title: 'Parameters',
          text: 'first',
          initiallyCollapsed: true,
        ),
      ),
    );
    await tester.tap(find.text('Parameters'));
    await tester.pumpWidget(
      _host(
        const ToolInlineDetailSurface(
          title: 'Parameters',
          text: 'updated',
          initiallyCollapsed: true,
        ),
      ),
    );
    expect(find.text('updated'), findsOneWidget);
    await tester.tap(find.text('Parameters'));
    await tester.pumpAndSettle();
    expect(find.text('updated'), findsNothing);
  });

  testWidgets('detail header keeps compact height on mobile platforms', (
    tester,
  ) async {
    Widget surfaceFor(TargetPlatform platform) {
      return MaterialApp(
        theme: ThemeData(platform: platform),
        home: const Scaffold(
          body: Align(
            alignment: Alignment.topLeft,
            child: SizedBox(
              width: 320,
              child: ToolInlineDetailSurface(
                title: 'Parameters',
                text: 'payload',
                initiallyCollapsed: true,
              ),
            ),
          ),
        ),
      );
    }

    await tester.pumpWidget(surfaceFor(TargetPlatform.macOS));
    final desktopSize = tester.getSize(find.byType(ToolInlineDetailSurface));

    await tester.pumpWidget(surfaceFor(TargetPlatform.android));
    final androidSize = tester.getSize(find.byType(ToolInlineDetailSurface));

    await tester.pumpWidget(surfaceFor(TargetPlatform.iOS));
    final iosSize = tester.getSize(find.byType(ToolInlineDetailSurface));

    expect(androidSize.height, desktopSize.height);
    expect(iosSize.height, desktopSize.height);
    expect(androidSize.height, lessThan(36));
  });
}
