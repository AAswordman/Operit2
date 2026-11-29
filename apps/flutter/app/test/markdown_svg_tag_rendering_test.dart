import 'dart:async';
import 'dart:typed_data';

import 'package:flutter/material.dart';
import 'package:flutter_svg/flutter_svg.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:operit2/core/bridge/OperitRuntimeBridge.dart';
import 'package:operit2/core/link/CoreLinkCodec.dart';
import 'package:operit2/core/link/CoreLinkProtocol.dart';
import 'package:operit2/core/proxy/generated/CoreProxyClients.g.dart';
import 'package:operit2/ui/common/markdown/MarkdownImagePreview.dart';
import 'package:operit2/ui/common/markdown/StreamMarkdownRenderer.dart';
import 'package:operit2/ui/features/chat/components/ChatRuntimeScope.dart';
import 'package:operit2/ui/features/chat/components/part/CustomXmlRenderer.dart';
import 'package:operit2/ui/features/chat/components/part/SvgTagRenderer.dart';

import 'support/markdown_event_fixture.dart';

const _svg = '''<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 800 400">
  <title>架构图</title>
  <defs><linearGradient id="paint"><stop stop-color="red"/>
    <stop offset="1" stop-color="blue"/></linearGradient></defs>
  <g><rect width="800" height="400" fill="url(#paint)"/>
    <path d="M 0 0 L 800 400" stroke="currentColor"/>
    <text x="20" y="50">SVG &amp; 图形</text></g>
</svg>''';

/// Checks direct SVG tags through chat rendering, streaming, and image preview.
void main() {
  testWidgets('Markdown XML routing renders the original SVG and previews it', (
    tester,
  ) async {
    final bridge = _SvgBridge();
    addTearDown(bridge.dispose);
    await tester.pumpWidget(
      _surface(
        ChatRuntimeScope(
          chatCore: GeneratedCoreProxyClients(bridge).chatRuntimeHolderMain,
          chatId: 'test',
          child: StreamMarkdownRenderer(
            content: _svg,
            isStreaming: false,
            textColor: Colors.purple,
            backgroundColor: Colors.white,
            splitMarkdownContent: splitMarkdownEventFixture,
          ),
        ),
      ),
    );
    await _settleSvg(tester);
    expect(find.byType(CustomXmlRenderer), findsOneWidget);
    expect(find.byType(SvgTagRenderer), findsOneWidget);
    expect(find.byType(SvgPicture), findsOneWidget);
    final picture = tester.widget<SvgPicture>(find.byType(SvgPicture));
    expect(picture.semanticsLabel, '架构图');
    final loader = picture.bytesLoader as SvgStringLoader;
    expect(loader.provideSvg(null), _svg);
    expect(loader.theme?.currentColor, Colors.purple);
    expect(tester.getSize(find.byType(SvgPicture)).height, 160);

    await tester.tap(find.byType(SvgPicture));
    await _settleSvg(tester);
    expect(find.byType(MarkdownImagePreview), findsOneWidget);
    expect(find.byType(InteractiveViewer), findsOneWidget);
    expect(find.text('架构图'), findsOneWidget);
    expect(tester.takeException(), isNull);
    await tester.pumpWidget(const SizedBox());
  });

  testWidgets('incomplete streamed SVG waits even after a child closes', (
    tester,
  ) async {
    /// Replaces the same SVG widget as the message gains XML chunks.
    Future<void> render(String source, {bool streaming = true}) =>
        tester.pumpWidget(
          _surface(
            SvgTagRenderer(
              xmlContent: source,
              isStreaming: streaming,
              textColor: Colors.black,
            ),
          ),
        );

    for (final source in [
      '<svg viewBox="0 0 800 400"',
      '<svg viewBox="0 0 800 400"><path d="M 0 0"/>',
      '<svg viewBox="0 0 800 400"><svg><path d="M 0 0"/></svg>',
    ]) {
      await render(source);
      expect(find.byType(SvgPicture), findsNothing);
      expect(find.byIcon(Icons.broken_image_outlined), findsNothing);
      expect(tester.takeException(), isNull);
    }
    await render(_svg);
    await _settleSvg(tester);
    expect(find.byType(SvgPicture), findsOneWidget);
    expect(tester.takeException(), isNull);
  });

  testWidgets('finished malformed SVG displays an explicit image error', (
    tester,
  ) async {
    await tester.pumpWidget(
      _surface(
        const SvgTagRenderer(
          xmlContent: '<svg><g></svg>',
          isStreaming: false,
          textColor: Colors.black,
        ),
      ),
    );
    expect(find.byType(SvgPicture), findsNothing);
    expect(find.byIcon(Icons.broken_image_outlined), findsOneWidget);
    expect(tester.takeException(), isNull);
  });

  testWidgets('tall SVG stays within the message height limit', (tester) async {
    await tester.pumpWidget(
      _surface(
        const SvgTagRenderer(
          xmlContent:
              '<svg viewBox="0 0 100 1000">'
              '<rect width="100" height="1000" fill="green"/></svg>',
          isStreaming: false,
          textColor: Colors.black,
        ),
      ),
    );
    await _settleSvg(tester);
    final size = tester.getSize(find.byType(SvgPicture));
    expect(size.height, 360);
    expect(size.width / size.height, closeTo(0.1, 0.001));
    expect(tester.takeException(), isNull);
  });
}

/// Provides finite chat-width constraints for vector layout assertions.
Widget _surface(Widget child) => MaterialApp(
  home: Scaffold(
    body: Center(child: SizedBox(width: 320, child: child)),
  ),
);

/// Lets the SVG decoder complete its asynchronous vector work outside fake time.
Future<void> _settleSvg(WidgetTester tester) async {
  await tester.runAsync(() async {
    await Future<void>.delayed(const Duration(milliseconds: 150));
  });
  await tester.pumpAndSettle();
}

/// Supplies an empty ToolPkg XML registry so built-in rendering is exercised.
class _SvgBridge extends OperitRuntimeBridge {
  final _events = StreamController<CoreEvent>.broadcast();

  /// Reports that no package has registered a custom renderer for this tag.
  @override
  Future<Uint8List> callBytes(CoreCallRequest request) async {
    if (request.methodName != 'renderToolPkgXml') {
      throw StateError('Unexpected SVG call: ${request.methodName}');
    }
    return encodeCoreLink(<Object?>[0, null]);
  }

  /// Provides the registry revision subscription used by the XML renderer.
  @override
  Stream<CoreEvent> watchStream(CoreWatchRequest request) => _events.stream;

  /// Rejects unrelated runtime operations in this fixture.
  @override
  Future<CorePushSink> push(CorePushRequest request) =>
      throw UnimplementedError();

  /// Rejects unrelated runtime snapshot requests in this fixture.
  @override
  Future<CoreEvent> watchSnapshot(CoreWatchRequest request) =>
      throw UnimplementedError();

  /// Closes the registry stream once the renderer releases its subscription.
  Future<void> dispose() => _events.close();
}
