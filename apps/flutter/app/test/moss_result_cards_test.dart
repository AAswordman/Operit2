import 'dart:async';
import 'dart:convert';
import 'dart:typed_data';

import 'package:crypto/crypto.dart';
import 'package:file_selector_platform_interface/file_selector_platform_interface.dart';
import 'package:flutter/material.dart';
import 'package:flutter/gestures.dart' show PointerDeviceKind;
import 'package:flutter_test/flutter_test.dart';
import 'package:operit2/core/bridge/OperitRuntimeBridge.dart';
import 'package:operit2/core/link/CoreLinkCodec.dart';
import 'package:operit2/core/link/CoreLinkProtocol.dart';
import 'package:operit2/core/proxy/generated/CoreProxyClients.g.dart';
import 'package:operit2/core/proxy/generated/CoreProxyModels.g.dart';
import 'package:operit2/l10n/generated/app_localizations.dart';
import 'package:operit2/ui/common/markdown/MarkdownFileScope.dart';
import 'package:operit2/ui/common/markdown/MarkdownImagePreview.dart';
import 'package:operit2/ui/common/markdown/MarkdownNodeGrouper.dart';
import 'package:operit2/ui/common/markdown/MarkdownRemoteImage.dart';
import 'package:operit2/ui/common/markdown/StreamMarkdownRenderer.dart';
import 'package:operit2/ui/common/markdown/StreamMarkdownRendererState.dart';
import 'package:operit2/ui/features/chat/components/part/StructuredMessagePartRenderer.dart';
import 'package:operit2/ui/features/moss/MossArtifacts.dart';
import 'package:operit2/ui/features/moss/MossBrowser.dart';
import 'package:operit2/ui/features/moss/MossConversation.dart';
import 'package:operit2/ui/features/moss/MossReplyActivity.dart';
import 'package:operit2/ui/features/moss/MossResultCards.dart';
import 'package:share_plus_platform_interface/share_plus_platform_interface.dart'
    show ShareParams, SharePlatform, ShareResult, ShareResultStatus;

import 'support/markdown_event_fixture.dart';

const _root = '/operitapp/outputs/moss-main';
final _reportVersion = sha256.convert(utf8.encode('Report')).toString();
final _revision = sha256.convert(utf8.encode('Edited')).toString();
final _report = {
  'artifactId': mossArtifactId('worker-a', '$_root/report.md'),
  'path': '$_root/report.md',
  'name': 'report.md',
  'worker': 'worker-a',
  'version': _reportVersion,
  'mime': 'text/markdown',
  'bytes': 6,
};
Map<String, Object> _fromWorker(String worker) => {
  ..._report,
  'worker': worker,
  'artifactId': mossArtifactId(worker, '$_root/report.md'),
};

const _screen = '$_root/shared page.jpg';
final _png = base64Decode(
  'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAAAXNSR0IArs4c6QAAAARnQU1BAACxjwv8YQUAAAAJcEhZcwAADsMAAA7DAcdvqGQAAAANSURBVBhXY2Bg+P8fAAMCAf/Jsq3uAAAAAElFTkSuQmCC',
);

MessagePart _part(int sequence, String text) => MessagePart(
  partId: 'part-$sequence',
  sequence: sequence,
  kind: MessagePartKind.markdown,
  content: text,
  toolCallId: null,
  toolName: null,
  attributes: const {'file_node_id': 'message-owner'},
);

ChatMessage _message({
  List<Object?>? items,
  List<MessagePart>? parts,
  Map<String, Object?> extra = const {},
}) => ChatMessage(
  pluginExtensions: {
    if (items != null) mossArtifactsKey: {'items': items},
    ...extra,
  },
  sender: 'ai',
  parts: parts ?? [_part(0, 'See report.md')],
  timestamp: 1,
  roleName: 'ai',
  selectedVariantIndex: 1,
  variantCount: 2,
  provider: 'test',
  modelName: 'test',
  inputTokens: 0,
  outputTokens: 0,
  cachedInputTokens: 0,
  sentAt: 0,
  outputDurationMs: 0,
  waitDurationMs: 0,
  completedAt: 1,
  displayMode: ChatMessageDisplayMode.normal,
  isFavorite: false,
  contentStream: null,
);

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();
  final originalSelector = FileSelectorPlatform.instance;
  final originalShare = SharePlatform.instance;
  final share = _Share();
  late _Save save;
  setUpAll(() => SharePlatform.instance = share);
  tearDownAll(() => SharePlatform.instance = originalShare);
  setUp(() {
    save = _Save();
    FileSelectorPlatform.instance = save;
    share.calls.clear();
    share.error = null;
  });
  tearDown(() => FileSelectorPlatform.instance = originalSelector);

  testWidgets('chat reader resizes in place and survives removal of the original card', (tester) async {
    tester.view.devicePixelRatio = 1;
    tester.view.physicalSize = const Size(1100, 730);
    addTearDown(tester.view.resetPhysicalSize);
    addTearDown(tester.view.resetDevicePixelRatio);
    final bridge = _Files();
    final visible = ValueNotifier(true);
    addTearDown(visible.dispose);
    await tester.pumpWidget(MaterialApp(
      locale: const Locale('en'),
      localizationsDelegates: AppLocalizations.localizationsDelegates,
      supportedLocales: AppLocalizations.supportedLocales,
      home: Scaffold(
        body: MossFileWorkspace(
          child: Column(children: [
            const Text('Chat remains active'),
            ValueListenableBuilder<bool>(
              valueListenable: visible,
              builder: (_, show, _) => show
                  ? MossResultCards(
                      message: _message(items: [_report]),
                      clients: GeneratedCoreProxyClients(bridge),
                      split: null,
                      liveBrowser: false,
                      compact: true,
                    )
                  : const SizedBox.shrink(),
            ),
          ]),
        ),
      ),
    ));
    await tester.pumpAndSettle();
    await tester.tap(find.text('report.md'));
    await tester.pumpAndSettle();
    final reader = find.byKey(const ValueKey('moss-file-reader'));
    final divider = find.byKey(const ValueKey('moss-reader-divider'));
    final width = tester.getSize(reader).width;
    expect(width, greaterThan(500));
    expect(find.byType(Dialog), findsNothing);
    expect(find.text('Chat remains active').hitTestable(), findsOneWidget);
    await tester.drag(divider, const Offset(-60, 0));
    await tester.pumpAndSettle();
    expect(tester.getSize(reader).width, greaterThan(width));
    await tester.tap(find.byTooltip('Full screen'));
    await tester.pumpAndSettle();
    expect(tester.getSize(reader).width, 1100);
    await tester.tap(find.byTooltip('Restore'));
    visible.value = false;
    await tester.pumpAndSettle();
    await tester.tap(find.byTooltip('Save to file'));
    await tester.pumpAndSettle();
    expect(await save.files.single.readAsBytes(), utf8.encode('Report'));
    tester.view.physicalSize = const Size(360, 740);
    await tester.pumpAndSettle();
    expect(tester.getSize(reader).width, 360);
    expect(find.text('Chat remains active'), findsNothing);
    expect(find.text('Report'), findsOneWidget);
    await tester.tap(find.byTooltip('File details'));
    await tester.pumpAndSettle();
    expect(find.text(_reportVersion), findsOneWidget);
    await tester.binding.handlePopRoute();
    await tester.pumpAndSettle();
    expect(reader, findsNothing);
    expect(find.text('Chat remains active'), findsOneWidget);
    expect(bridge.reads, hasLength(1));
    expect(tester.takeException(), isNull);
  });

  testWidgets('chat keeps file actions collapsed until requested', (
    tester,
  ) async {
    final bridge = _Files();
    await _mount(tester, bridge, compact: true, scale: 1.5);
    expect(find.text('report.md'), findsOneWidget);
    expect(find.text('6 B'), findsOneWidget);
    expect(find.text('Download'), findsNothing);
    expect(find.byTooltip('Share file'), findsNothing);

    final toggle = find.byKey(const ValueKey('moss-delivery-actions'));
    await tester.tap(toggle);
    await tester.pumpAndSettle();
    expect(find.text('Download'), findsOneWidget);
    expect(find.byTooltip('Share file'), findsOneWidget);
    await tester.tap(toggle);
    await tester.pumpAndSettle();
    expect(find.text('Download'), findsNothing);
    expect(bridge.reads, isEmpty);
    expect(tester.takeException(), isNull);
  });

  testWidgets('results page deduplicates versions and never prefetches file bytes', (tester) async {
    final bridge = _Files();
    await tester.pumpWidget(MaterialApp(
      locale: const Locale('en'),
      localizationsDelegates: AppLocalizations.localizationsDelegates,
      supportedLocales: AppLocalizations.supportedLocales,
      home: Scaffold(body: Builder(builder: (context) => TextButton(
        onPressed: () => openMossDeliveries(context, GeneratedCoreProxyClients(bridge)),
        child: const Text('Library'),
      ))),
    ));
    await tester.tap(find.text('Library'));
    await tester.pumpAndSettle();
    expect(find.text('Delivery notes'), findsNWidgets(2));
    expect(find.text('report.md'), findsOneWidget);
    await tester.ensureVisible(find.byKey(const ValueKey('moss-results-more')));
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const ValueKey('moss-results-more')));
    await tester.pumpAndSettle();
    expect(find.text('report.md'), findsNWidgets(2));
    expect(find.byKey(const ValueKey('moss-results-more')), findsNothing);
    expect(bridge.reads, isEmpty);
    expect(bridge.topologyChecks, 0);
    await tester.ensureVisible(find.text('Images'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Images'));
    await tester.pumpAndSettle();
    expect(find.text('report.md'), findsNothing);
    expect(bridge.reads, isEmpty);
    await tester.pumpWidget(const SizedBox.shrink());
  });

  testWidgets('the web cover uses its verified page title without external requests', (tester) async {
    final bridge = _Files()..webDelivery = true;
    await tester.pumpWidget(MaterialApp(
      locale: const Locale('en'),
      localizationsDelegates: AppLocalizations.localizationsDelegates,
      supportedLocales: AppLocalizations.supportedLocales,
      home: Scaffold(body: Builder(builder: (context) => TextButton(
        onPressed: () => openMossDeliveries(context, GeneratedCoreProxyClients(bridge)),
        child: const Text('Library'),
      ))),
    ));
    await tester.tap(find.text('Library'));
    await tester.pumpAndSettle();
    expect(find.text('Page & report'), findsNWidgets(2));
    expect(find.textContaining('Day one'), findsOneWidget);
    expect(find.textContaining('Ignore script'), findsNothing);
    expect(bridge.reads, isEmpty);
    expect(tester.takeException(), isNull);
    await tester.pumpWidget(const SizedBox.shrink());
  });

  testWidgets('narrow result opens verified text and file info with one read', (tester) async {
    tester.view.devicePixelRatio = 1;
    tester.view.physicalSize = const Size(360, 740);
    addTearDown(tester.view.resetPhysicalSize);
    addTearDown(tester.view.resetDevicePixelRatio);
    final bridge = _Files()..textDelivery = true;
    await tester.pumpWidget(MaterialApp(
      locale: const Locale('en'),
      localizationsDelegates: AppLocalizations.localizationsDelegates,
      supportedLocales: AppLocalizations.supportedLocales,
      home: Scaffold(body: Builder(builder: (context) => TextButton(
        onPressed: () => openMossDeliveries(context, GeneratedCoreProxyClients(bridge)),
        child: const Text('Library'),
      ))),
    ));
    await tester.tap(find.text('Library'));
    await tester.pumpAndSettle();
    expect(bridge.reads, isEmpty);
    await tester.ensureVisible(find.text('report.md'));
    await tester.pumpAndSettle();
    final mouse = await tester.createGesture(kind: PointerDeviceKind.mouse);
    await mouse.addPointer(location: tester.getCenter(find.text('Delivery notes').last));
    await tester.pump(const Duration(seconds: 1));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Delivery notes').last);
    await tester.pumpAndSettle();
    await mouse.removePointer();
    expect(bridge.reads, hasLength(1));
    await tester.tap(find.byTooltip('File details'));
    await tester.pumpAndSettle();
    expect(find.text(_reportVersion), findsOneWidget);
    await tester.tap(find.byTooltip('Close'));
    await tester.pumpAndSettle();
    expect(bridge.reads, hasLength(1));
    expect(tester.takeException(), isNull);
    await tester.pumpWidget(const SizedBox.shrink());
  });

  test('persisted references are scoped by worker and version, never prose', () {
    final result = mossArtifactsForMessage(_message(
      items: [
        _report,
        _report,
        _fromWorker('worker-b'),
        {..._report, 'version': _revision},
      ],
      parts: [_part(0, 'See report.md and $_root/forged.md')],
      extra: const {'host.moss.schedule': {'worker': 'coordinator', 'plan': true}},
    ));
    expect(result.invalid, isFalse);
    expect(result.items.map((item) => (item.worker, item.version)), [
      ('worker-a', _reportVersion),
      ('worker-b', _reportVersion),
      ('worker-a', _revision),
    ]);
    expect(result.items.map((item) => item.name), everyElement('report.md'));
    expect(result.items.first.bytes, 6);
    for (final key in ['host.moss.schedule', 'host.moss.turn']) {
      final delegated = mossArtifactsForMessage(_message(
        items: [_fromWorker('worker-b')],
        extra: {key: const {'worker': 'worker-a'}},
        parts: [_part(0, '$_root/forged.md')],
      ));
      expect(delegated.invalid, isFalse);
      expect(delegated.items.single.worker, 'worker-b');
      expect(delegated.items.single.artifactId, mossArtifactId('worker-b', '$_root/report.md'));
    }
    expect(mossArtifactsForMessage(_message(items: [], parts: [
      _part(0, 'See $_root/forged.md'),
    ])).items, isEmpty);
  });

  test('malformed references do not authorize a read or hide valid siblings', () {
    final result = mossArtifactsForMessage(_message(
      items: [
        null,
        {..._report, 'path': '$_root/../report.md'},
        {..._report, 'path': '$_root/%2e%2e/report.md'},
        {..._report, 'path': '/operitapp/workspaces/demo/report.md'},
        {..._report, 'path': 'peer:$_root/report.md'},
        {..._report, 'worker': '../other'},
        {..._report, 'worker': 'worker-b'},
        {..._report, 'artifactId': 'alias'},
        _fromWorker('content'),
        _fromWorker('worker b'),
        {..._report, 'mime': 'invalid'},
        {..._report, 'version': 1},
        {..._report, 'version': 'not-a-content-hash'},
        {..._report, 'name': '../renamed.md'},
        {..._report, 'bytes': -1},
        _report,
      ],
      parts: [_part(0, '$_root/forged.md')],
    ));
    expect(result.invalid, isTrue);
    expect(result.items.single.artifactId, _report['artifactId']);
    for (final envelope in [
      [_report],
      {'items': 'invalid'},
      {'entries': [_report]},
    ]) {
      final badEnvelope = mossArtifactsForMessage(_message(
        extra: {mossArtifactsKey: envelope},
        parts: [_part(0, '$_root/forged.md')],
      ));
      expect(badEnvelope.invalid, isTrue);
      expect(badEnvelope.items, isEmpty);
    }
  });

  test('a modern empty or denied delivery never promotes a path from the reply', () {
    for (final marker in [
      {'host.moss.turn': {'worker': 'worker-a'}},
      {'host.moss.schedule': {'attempt': 2, 'worker': 'worker-a'}},
      {'host.moss.schedule': {'plan': true}},
      {'host.moss.receipt': {'id': 'job'}},
    ]) {
      final reply = _message(extra: marker, parts: [
        _part(0, 'See $_root/secret.md ![forged]($_root/picture.png)'),
      ]);
      expect(mossArtifactsForMessage(reply).items, isEmpty);
      expect(mossDisplayResult(reply).parts.single.content, isNot(contains('![')));
    }
    expect(mossOutputPaths('$_root/.operit/sync.json'), isEmpty);
    expect(mossOutputPaths('$_root/large.bin.operit-ref.json'), isEmpty);
  });

  test('offline HTML contains no active navigation, frames or external media', () {
    final html = mossOfflineHtml(
      '<html><head><base href="https://example.org/">'
      '<meta http-equiv="refresh" content="0; url=https://example.org/">'
      '<link rel="stylesheet" href="file:///private"></head><body>'
      '<h1>Report</h1><a href="file:///private">link</a>'
      '<img src="https://example.org/image.png" onload="secret()">'
      '<img src="data:image/png;base64,AAAA">'
      '<iframe srcdoc="secret"></iframe><script>secret()</script></body></html>',
    );
    expect(html, contains('Content-Security-Policy'));
    expect(html, contains('<h1>Report</h1>'));
    expect(html, contains('data:image/png;base64,AAAA'));
    for (final token in ['https://', 'file://', 'secret', 'refresh', '<iframe', '<script']) {
      expect(html, isNot(contains(token)));
    }
  });

  test('image projection spans ordered parts and preserves history and examples', () {
    const image = '$_root/image.jpg';
    const sample = '`![example]($image)`';
    const fence = '~~~md\n![sample]($image)\n~~~';
    const external = '![external](https://example.org/image.jpg)';
    final first = _part(0, '$sample\n$fence\n![first](<$image> "title")');
    final other = _part(1, '![second]($image)\n$external\n![other]($_root/other.jpg)');
    final message = _message(parts: [other, first]);
    final shown = mossDisplayResult(message);
    expect(shown.parts.first.content, contains(sample));
    expect(shown.parts.first.content, contains(fence));
    expect(shown.parts.first.content, contains('![first]'));
    expect(shown.parts.last.content, isNot(contains('![second]')));
    expect(shown.parts.last.content, contains(external));
    expect(shown.parts.last.content, contains('![other]'));
    expect(shown.parts.last.attributes, other.attributes);
    expect(shown.selectedVariantIndex, 1);
    expect(message.parts.first.content, contains('![second]'));
    expect(mossArtifactsForMessage(message).items.first.worker, 'message-owner');
  });

  test('a screenshot card owns its image even when no path appears in prose', () {
    final saved = _message(
      parts: [_part(0, '![old](<$_screen>)\n![same](<$_screen> "again")')],
      items: [
        {..._report, 'artifactId': mossArtifactId('worker-a', _screen),
          'path': _screen, 'name': 'shared page.jpg', 'mime': 'image/jpeg'},
      ],
    );
    expect(mossDisplayResult(saved).parts.single.content, isEmpty);
    final legacy = _message(extra: const {
      'host.moss.browser': {
        'nodeId': 'browser-owner',
        'windowId': 'tab',
        'screenshot': _screen,
      },
    });
    final material = mossArtifactsForMessage(legacy).items.single;
    expect(material.path, _screen);
    expect(material.worker, isNull);
    final scheduled = _message(extra: {
      ...legacy.pluginExtensions,
      'host.moss.schedule': {'worker': 'writer-node'},
    });
    expect(mossArtifactsForMessage(scheduled).items.single.worker, 'writer-node');
    final both = mossArtifactsForMessage(_message(
      items: [
        _report,
        {..._report, 'artifactId': mossArtifactId('writer-node', _screen), 'worker': 'writer-node',
          'path': _screen, 'name': 'shared page.jpg', 'mime': 'image/jpeg'},
      ],
      extra: legacy.pluginExtensions,
    ));
    expect(both.items.map((file) => file.artifactId),
        [_report['artifactId'], mossArtifactId('writer-node', _screen)]);
    expect(both.items.last.worker, 'writer-node');
  });

  test('pure artifact answers survive final-answer filtering without leaking tools', () {
    final onlyFiles = _message(items: [_report], parts: const []);
    final afterTool = _message(items: [_report], parts: [
      _part(0, 'Private draft'),
      const MessagePart(
        partId: 'tool',
        sequence: 1,
        kind: MessagePartKind.toolResult,
        content: 'Hidden result',
        toolCallId: 'call',
        toolName: 'write_file',
        attributes: {'status': 'success'},
      ),
    ]);
    final visible = mossVisibleMessages([
      onlyFiles,
      afterTool,
      _message(items: [], parts: const []),
      _message(parts: const []),
    ]);
    expect(visible, hasLength(2));
    expect(visible.first, same(onlyFiles));
    expect(visible.last.parts, isEmpty);
    expect(mossArtifactsForMessage(visible.last).items.single.version, _reportVersion);
  });

  test('unverified output links cannot bypass card checks in structured replies', () {
    const markdown = '[View report]($_root/report.md) '
        '![draft]($_root/other.png) [website](https://example.org/)';
    final saved = _message(items: [_report], parts: [_part(0, markdown)]);
    expect(mossDisplayResult(saved).parts.single.content,
        'View report draft [website](https://example.org/)');
    expect(saved.parts.single.content, markdown);
    expect(mossArtifactsForMessage(saved).items.single.name, 'report.md');
    final old = _message(parts: [_part(0, markdown)]);
    expect(mossDisplayResult(old).parts.single.content, markdown);
  });

  test('a durable version detects a same-size rewrite and accepts an exact copy', () async {
    final file = mossArtifactsForMessage(_message(items: [_report])).items.single;
    expect(await file.matchesVersion(Uint8List.fromList(utf8.encode('Report'))), isTrue);
    expect(await file.matchesVersion(Uint8List.fromList(utf8.encode('Edited'))), isFalse);
    expect(await file.matchesVersion(Uint8List(5)), isFalse);
  });

  test('large verification uses every slice and can stop when the row is removed', () async {
    final data = Uint8List(512 * 1024 + 1)..last = 17;
    final file = mossArtifactsForMessage(_message(items: [
      {..._report, 'version': sha256.convert(data).toString(), 'bytes': data.length},
    ])).items.single;
    expect(await file.matchesVersion(data), isTrue);
    data.last = 21;
    expect(await file.matchesVersion(data), isFalse);
    var checks = 0;
    expect(await file.matchesVersion(data, active: () => ++checks < 2), isFalse);
    expect(checks, 2);
  });

  testWidgets('returning devices keep their own file routes even for identical names', (tester) async {
    final bridge = _Files();
    final message = _message(
      items: [_report, _fromWorker('worker-b')],
      parts: const [],
      extra: const {'host.moss.turn': {'worker': 'worker-a'}},
    );
    await _mount(tester, bridge, message: mossVisibleMessages([message]).single);
    expect(find.text('report.md'), findsNWidgets(2));
    expect(bridge.deviceWatches, 1);
    expect(bridge.syncWatches, 1);
    expect(bridge.statusChecks, 0);
    bridge.devices.add({'worker-a': 'Studio', 'worker-b': 'Studio'});
    await tester.pumpAndSettle();
    expect(find.text('Source device · Studio · …rker-a'), findsOneWidget);
    expect(find.text('Source device · Studio · …rker-b'), findsOneWidget);
    bridge.devices.add({'worker-a': 'Studio', 'worker-b': '  Laptop  '});
    await tester.pumpAndSettle();
    expect(find.text('Source device · Studio'), findsOneWidget);
    expect(find.text('Source device · Laptop'), findsOneWidget);
    expect(find.byTooltip('Source device · Laptop\nworker-b'), findsOneWidget);
    expect(bridge.topologyChecks, 0);
    expect(bridge.statusChecks, 0);
    expect(bridge.reads, isEmpty);
    await tester.tap(find.text('Download').last);
    await tester.pumpAndSettle();
    expect(bridge.reads.single['sourceNode'], 'worker-b');
    expect(bridge.reads.single['preferLocal'], isFalse);
    expect(bridge.reads.single['localOnly'], isFalse);
    expect(save.files, hasLength(1));
    await tester.pumpWidget(const SizedBox.shrink());
    await tester.pumpAndSettle();
    expect(bridge.devices.hasListener, isFalse);
    expect(bridge.sync.hasListener, isFalse);
  });

  testWidgets('a display-name match never authorizes another node', (tester) async {
    final bridge = _Files()..member = 'other-device';
    await _mount(tester, bridge);
    await tester.tap(find.byTooltip('Save to file'));
    await tester.pumpAndSettle();
    expect(find.textContaining('not an exact Space member'), findsWidgets);
    expect(bridge.reads, isEmpty);
    expect(save.files, isEmpty);
  });

  testWidgets('an unverified binding is rejected before even checking local sync', (tester) async {
    final bridge = _Files();
    await _mount(tester, bridge, message: _message(items: [
      {..._report, 'worker': 'worker-b'},
    ]));
    expect(find.text('Invalid file reference'), findsOneWidget);
    expect(find.byTooltip('Share file'), findsNothing);
    expect(bridge.statusChecks, 0);
    expect(bridge.reads, isEmpty);
  });

  testWidgets('the coordinator grant cannot authorize a delegated producer', (tester) async {
    final bridge = _Files()..deniedMember = 'worker-b';
    await _mount(tester, bridge, message: _message(
      items: [_fromWorker('worker-b')],
      extra: const {'host.moss.turn': {'worker': 'worker-a'}},
    ));
    await tester.tap(find.text('Download'));
    await tester.pumpAndSettle();
    expect(find.text('File access denied by source'), findsOneWidget);
    expect(find.text('Verify and open local copy'), findsNothing);
    expect(bridge.reads, isEmpty);
    expect(save.files, isEmpty);
  });

  testWidgets('an online read failure does not select a local file', (tester) async {
    final bridge = _Files()
      ..failure = const CoreLinkError(code: 'CORE_NODE_UNREACHABLE', message: 'transport');
    await _mount(tester, bridge);
    await tester.tap(find.text('report.md'));
    await tester.pumpAndSettle();
    expect(bridge.reads.single['preferLocal'], isFalse);
    expect(find.text('Cannot reach the source device'), findsOneWidget);
    expect(find.text('Verify and open local copy'), findsNothing);
    expect(find.text('Opened from source'), findsNothing);
  });

  testWidgets('a grant revoked during a read prevents a late system export', (tester) async {
    final pending = Completer<Uint8List>();
    final bridge = _Files()..deferred = pending;
    await _mount(tester, bridge);
    await tester.tap(find.byTooltip('Save to file'));
    await tester.pump();
    expect(bridge.reads, hasLength(1));
    bridge.permitted = false;
    pending.complete(bridge.data);
    await tester.pumpAndSettle();
    expect(save.files, isEmpty);
    expect(find.textContaining('File access denied by source'), findsWidgets);
  });

  testWidgets('a detached row discards the late bytes and does not open a share sheet', (tester) async {
    final pending = Completer<Uint8List>();
    final bridge = _Files()..deferred = pending;
    await _mount(tester, bridge);
    await tester.tap(find.byTooltip('Share file'));
    await tester.pump();
    expect(bridge.reads, hasLength(1));
    await tester.pumpWidget(const SizedBox.shrink());
    pending.complete(bridge.data);
    await tester.pumpAndSettle();
    expect(share.calls, isEmpty);
    expect(tester.takeException(), isNull);
  });

  testWidgets('offline access needs an explicit gesture and a verified copy', (tester) async {
    final bridge = _Files()..online = false;
    await _mount(tester, bridge);
    await tester.tap(find.text('Download'));
    await tester.pumpAndSettle();
    expect(find.textContaining('Source device offline'), findsOneWidget);
    expect(bridge.reads, isEmpty);
    expect(save.files, isEmpty);
    await tester.tap(find.text('Verify and open local copy'));
    await tester.pumpAndSettle();
    expect(bridge.reads.single['sourceNode'], 'worker-a');
    expect(bridge.reads.single['localOnly'], isTrue);
    expect(bridge.reads.single['preferLocal'], isTrue);
    expect(find.text('Report'), findsOneWidget);
    await tester.tap(find.byTooltip('Save to file').last);
    await tester.pumpAndSettle();
    expect(await save.files.single.readAsBytes(), utf8.encode('Report'));
    expect(bridge.reads, hasLength(1));
    await tester.tap(find.byTooltip('Close').last);
    await tester.pumpAndSettle();
    expect(find.text('Source offline · Verified local copy'), findsOneWidget);
    expect(find.text('Opened from source'), findsNothing);
  });

  testWidgets('offline copies cannot open another same-size version', (tester) async {
    final bridge = _Files()
      ..online = false
      ..data = Uint8List.fromList(utf8.encode('Edited'));
    await _mount(tester, bridge);
    await tester.tap(find.text('report.md'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Verify and open local copy'));
    await tester.pumpAndSettle();
    expect(bridge.reads.single['localOnly'], isTrue);
    expect(find.textContaining('File content differs'), findsOneWidget);
    expect(find.text('Edited'), findsNothing);
    expect(find.text('Opened from source'), findsNothing);
    expect(save.files, isEmpty);
  });

  for (final change in ['revoked', 'identity', 'reconnected']) {
    testWidgets('offline action rechecks the source after $change', (tester) async {
      final bridge = _Files()..online = false;
      await _mount(tester, bridge);
      await tester.tap(find.text('report.md'));
      await tester.pumpAndSettle();
      if (change == 'revoked') bridge.permitted = false;
      if (change == 'identity') bridge.current = 'another-viewer';
      if (change == 'reconnected') bridge.online = true;
      await tester.tap(find.text('Verify and open local copy'));
      await tester.pumpAndSettle();
      expect(bridge.reads, isEmpty);
      expect(find.text('Verify and open local copy'), findsNothing);
      expect(find.text('Report'), findsNothing);
      expect(save.files, isEmpty);
    });
  }

  testWidgets('the producing device reads its own file without replica preference', (tester) async {
    final bridge = _Files()..current = 'worker-a';
    await _mount(tester, bridge);
    await tester.tap(find.text('Download'));
    await tester.pumpAndSettle();
    expect(bridge.statusChecks, 0);
    expect(bridge.reads.single['sourceNode'], 'worker-a');
    expect(bridge.reads.single['localOnly'], isTrue);
    expect(bridge.reads.single['preferLocal'], isFalse);
    expect(await save.files.single.readAsBytes(), utf8.encode('Report'));
    expect(find.text('Opened local file'), findsOneWidget);
  });

  testWidgets('a pending body is read from its selected source only on a gesture', (tester) async {
    final bridge = _Files()..pending = true;
    await _mount(tester, bridge);
    expect(bridge.reads, isEmpty);
    await tester.tap(find.byTooltip('Share file'));
    await tester.pumpAndSettle();
    expect(bridge.reads.single['sourceNode'], 'worker-a');
    expect(bridge.reads.single['localOnly'], isFalse);
    expect(bridge.reads.single['preferLocal'], isFalse);
    expect(await share.calls.single.files!.single.readAsBytes(), utf8.encode('Report'));
    await tester.pumpWidget(const SizedBox.shrink());
    await bridge.revisions.close();
  });

  testWidgets('source mismatch never switches to an unverified replica', (tester) async {
    final bridge = _Files()..data = Uint8List.fromList(utf8.encode('Edited'));
    await _mount(tester, bridge);
    await tester.tap(find.text('report.md'));
    await tester.pumpAndSettle();
    expect(bridge.reads.single['preferLocal'], isFalse);
    expect(find.textContaining('File content differs'), findsOneWidget);
    expect(find.text('Verify and open local copy'), findsNothing);
    expect(find.text('Open delivered version from source'), findsNothing);
    bridge.data = Uint8List.fromList(utf8.encode('Report'));
    await tester.tap(find.text('report.md'));
    await tester.pumpAndSettle();
    expect(bridge.reads, hasLength(2));
    expect(bridge.reads.last['preferLocal'], isFalse);
    expect(find.text('Report'), findsOneWidget);
  });

  testWidgets('a delegated worker is checked independently of the coordinator', (tester) async {
    final bridge = _Files()..member = 'coordinator';
    await _mount(tester, bridge, message: _message(
      items: [_report],
      extra: const {'host.moss.schedule': {'worker': 'coordinator'}},
    ));
    await tester.tap(find.text('Download'));
    await tester.pumpAndSettle();
    expect(find.textContaining('not an exact Space member'), findsOneWidget);
    expect(bridge.reads, isEmpty);
    expect(save.files, isEmpty);
  });

  testWidgets('revocation or identity change blocks export of an already open preview', (tester) async {
    final bridge = _Files();
    await _mount(tester, bridge);
    await tester.tap(find.text('report.md'));
    await tester.pumpAndSettle();
    bridge.permitted = false;
    await tester.tap(find.byTooltip('Share file').last);
    await tester.pumpAndSettle();
    expect(share.calls, isEmpty);
    expect(find.textContaining('File access denied by source'), findsWidgets);
    bridge.permitted = true;
    bridge.current = 'another-viewer';
    await tester.tap(find.byTooltip('Save to file').last);
    await tester.pumpAndSettle();
    expect(save.files, isEmpty);
    expect(bridge.reads, hasLength(1));
  });

  testWidgets('same-name rewrites cannot open, save or share a different revision', (tester) async {
    final bridge = _Files()..data = Uint8List.fromList(utf8.encode('Edited'));
    await _mount(tester, bridge);
    await tester.tap(find.text('report.md'));
    await tester.pumpAndSettle();
    expect(find.textContaining('File content differs'), findsOneWidget);
    expect(find.text('Edited'), findsNothing);
    await tester.tap(find.byTooltip('Save to file'));
    await tester.pumpAndSettle();
    await tester.tap(find.byTooltip('Share file'));
    await tester.pumpAndSettle();
    expect(save.files, isEmpty);
    expect(share.calls, isEmpty);
    expect(bridge.reads, hasLength(3));
  });

  testWidgets('completed replay drops repeated outputs only in Moss', (tester) async {
    const path = '$_root/shared.jpg';
    const repeated = '![first]($path)\n![second]($path)';
    for (final moss in [true, false]) {
      final stream = StreamController<MarkdownStreamEvent>();
      final renderer = StreamingStructuredMessageRenderer(
        key: ValueKey(moss),
        parts: const [],
        contentStream: stream.stream,
        textColor: Colors.black,
        backgroundColor: Colors.white,
        showThinkingProcess: false,
        nodeGrouper: const NoopMarkdownNodeGrouper(),
        streamState: StreamMarkdownRendererState(),
        splitMarkdownContent: splitMarkdownEventFixture,
      );
      await tester.pumpWidget(MaterialApp(
        home: Scaffold(
          body: MarkdownFileScope(
            clients: GeneratedCoreProxyClients(_Files()..data = _png),
            basePath: _root,
            nodeId: 'worker-a',
            child: moss ? MossReplyActivity(label: 'Working', child: renderer) : renderer,
          ),
        ),
      ));
      stream.add(MarkdownStreamEvent(
        chatId: 'message',
        eventType: 'messageEvent',
        value: jsonEncode({'type': 'part', 'data': _part(0, repeated).toJson()}),
        id: null,
        blockId: null,
        inlineId: null,
        parentBlockId: null,
        nodeType: null,
        headerLevel: null,
        xml: null,
      ));
      await stream.close();
      await tester.pump(const Duration(milliseconds: 240));
      await tester.pump();
      final part = tester.widget<StreamMarkdownRenderer>(find.byType(StreamMarkdownRenderer));
      expect(path.allMatches(part.content), hasLength(moss ? 1 : 2));
      if (moss) expect(part.contentStream, isNull);
      await tester.pumpWidget(const SizedBox.shrink());
    }
  });

  testWidgets('a legacy thumbnail reads locally and exports only on explicit taps', (tester) async {
    final bridge = _Files()..data = _png;
    final clients = GeneratedCoreProxyClients(bridge);
    await tester.pumpWidget(MaterialApp(
      locale: const Locale('en'),
      home: Scaffold(
        body: MossReplyActivity(
          label: 'Working',
          child: MarkdownFileScope(
            clients: clients,
            basePath: _root,
            nodeId: 'worker-a',
            child: const SizedBox(
              width: 180,
              height: 140,
              child: MarkdownRemoteImage(url: '$_root/old.png'),
            ),
          ),
        ),
      ),
    ));
    await tester.pumpAndSettle();
    expect(bridge.reads.single['localOnly'], isTrue);
    await tester.tap(find.byType(Image));
    await tester.pumpAndSettle();
    expect(bridge.reads.last['sourceNode'], 'worker-a');
    expect(bridge.reads.last['localOnly'], isFalse);
    expect(bridge.reads.last['preferLocal'], isTrue);
    await tester.tap(find.byTooltip('Save to file'));
    await tester.pumpAndSettle();
    expect(save.destinationName, 'old.png');
    expect(await save.files.single.readAsBytes(), _png);
    expect(bridge.reads, hasLength(2));
    expect(share.calls, isEmpty);
  });

  testWidgets('browser screenshot export preserves format without acquiring control', (tester) async {
    final controller = MossBrowserController();
    addTearDown(controller.dispose);
    await tester.pumpWidget(MaterialApp(
      home: Scaffold(
        body: Builder(builder: (context) => TextButton(
          onPressed: () => controller.showScreenshot(context, _png),
          child: const Text('Screenshot'),
        )),
      ),
    ));
    await tester.tap(find.text('Screenshot'));
    await tester.pumpAndSettle();
    expect(controller.selection, isNull);
    await tester.tap(find.byTooltip('Save to file'));
    await tester.pumpAndSettle();
    expect(save.destinationName, endsWith('.png'));
    expect(save.files.single.mimeType, 'image/png');
    await tester.tap(find.byTooltip('Share image'));
    await tester.pumpAndSettle();
    expect(share.calls.single.fileNameOverrides, [save.destinationName]);
    expect(await share.calls.single.files!.single.readAsBytes(), _png);
  });

  testWidgets('320px cards keep short labels and reveal full IDs without reading', (tester) async {
    tester.view.devicePixelRatio = 1;
    tester.view.physicalSize = const Size(320, 640);
    addTearDown(tester.view.resetPhysicalSize);
    addTearDown(tester.view.resetDevicePixelRatio);
    const worker = 'core-1234567890abcdef1234567890abcdef12ab34';
    final bridge = _Files()..member = worker;
    await _mount(
      tester,
      bridge,
      message: _message(items: [_fromWorker(worker)]),
      scale: 1.5,
    );
    bridge.devices.add({'core-other-12ab34': 'Wrong device'});
    await tester.pumpAndSettle();
    expect(find.text('Source device · …12ab34'), findsOneWidget);
    expect(find.textContaining('Wrong device'), findsNothing);
    expect(find.text('Version ${_reportVersion.substring(0, 8)}'), findsOneWidget);
    expect(find.textContaining(worker), findsNothing);
    expect(find.textContaining(_reportVersion), findsNothing);
    expect(find.byTooltip('Source device · $worker'), findsOneWidget);
    expect(find.byTooltip('Version $_reportVersion'), findsOneWidget);
    expect(tester.takeException(), isNull);

    bridge.devices.add({worker: worker});
    await tester.pumpAndSettle();
    expect(find.text('Source device · …12ab34'), findsOneWidget);
    const nickname = 'Linux workstation with a very long nickname';
    bridge.devices.add({worker: nickname});
    await tester.pumpAndSettle();
    expect(find.text('Source device · $nickname'), findsOneWidget);
    expect(find.byTooltip('Source device · $nickname\n$worker'), findsOneWidget);
    expect(bridge.topologyChecks, 0);
    expect(bridge.reads, isEmpty);
    expect(tester.takeException(), isNull);
    await tester.tap(find.text('report.md'));
    await tester.pumpAndSettle();
    expect(bridge.reads.single['sourceNode'], worker);
    expect(find.text('Report'), findsOneWidget);
    expect(tester.takeException(), isNull);
  });

  testWidgets('a historical screenshot keeps its unknown source and version', (tester) async {
    final bridge = _Files();
    await _mount(
      tester,
      bridge,
      message: _message(extra: const {
        'host.moss.browser': {
          'nodeId': 'browser-owner',
          'screenshot': _screen,
        },
      }),
    );
    expect(find.text('Historical file · No version recorded'), findsOneWidget);
    expect(find.text('Source unknown · Local copy only'), findsOneWidget);
    expect(find.textContaining('browser-owner'), findsNothing);
    expect(bridge.deviceWatches, 0);
    expect(bridge.topologyChecks, 0);
    expect(bridge.reads, isEmpty);
  });

  testWidgets('filename-only summary opens the referenced copy on demand', (tester) async {
    final bridge = _Files();
    await _mount(tester, bridge);
    expect(find.text('report.md'), findsOneWidget);
    expect(find.text('Source device · …rker-a'), findsOneWidget);
    expect(find.byTooltip('Source device · worker-a'), findsOneWidget);
    expect(find.text('Version ${_reportVersion.substring(0, 8)}'), findsOneWidget);
    expect(find.byTooltip('Version $_reportVersion'), findsOneWidget);
    expect(find.text('Tap to preview'), findsOneWidget);
    expect(find.text('Download'), findsOneWidget);
    expect(bridge.statusChecks, 0);
    expect(bridge.reads, isEmpty);
    await tester.tap(find.text('report.md'));
    await tester.pumpAndSettle();
    expect(find.text('Report'), findsOneWidget);
    expect(bridge.reads.single, containsPair('path', '$_root/report.md'));
    expect(bridge.reads.single, containsPair('sourceNode', 'worker-a'));
    expect(bridge.reads.single, containsPair('preferLocal', false));
    expect(bridge.reads.single, containsPair('localOnly', false));
    await tester.tap(find.byTooltip('Save to file').last);
    await tester.pumpAndSettle();
    expect(await save.files.single.readAsBytes(), utf8.encode('Report'));
    expect(save.files.single.mimeType, 'text/markdown');
    expect(save.destinationName, 'report.md');
    await tester.tap(find.byTooltip('Share file').last);
    await tester.pumpAndSettle();
    expect(share.calls.single.fileNameOverrides, ['report.md']);
    expect(await share.calls.single.files!.single.readAsBytes(), utf8.encode('Report'));
    expect(share.calls.single.sharePositionOrigin!.isEmpty, isFalse);
    expect(bridge.reads, hasLength(1));
  });

  testWidgets('file cards never wait for or subscribe to file synchronization', (tester) async {
    final bridge = _Files()..pending = true;
    await _mount(tester, bridge);
    expect(find.textContaining('Sync pending'), findsNothing);
    expect(bridge.statusChecks, 0);
    expect(bridge.revisions.hasListener, isFalse);
    await tester.pump(const Duration(seconds: 30));
    bridge.pending = false;
    bridge.revisions.add(1);
    await tester.pumpAndSettle();
    expect(bridge.statusChecks, 0);
    expect(bridge.reads, isEmpty);
    await tester.tap(find.text('Download'));
    await tester.pumpAndSettle();
    expect(bridge.reads.single['preferLocal'], isFalse);
    expect(bridge.reads.single['localOnly'], isFalse);
    expect(save.files, hasLength(1));
    await bridge.revisions.close();
  });

  testWidgets('prose and a historical routing hint cannot request a peer file', (tester) async {
    final bridge = _Files()..member = 'message-owner';
    await _mount(tester, bridge, message: _message(
      parts: [_part(0, 'See $_root/report.md')],
    ));
    await tester.tap(find.text('report.md'));
    await tester.pumpAndSettle();
    expect(bridge.reads.single['sourceNode'], isNull);
    expect(bridge.reads.single['localOnly'], isTrue);
    expect(find.text('Verify and open local copy'), findsNothing);
  });

  testWidgets('denied read and wrong size never start a system export', (tester) async {
    final bridge = _Files()
      ..failure = const CoreLinkError(code: 'ROUTE_PERMISSION_DENIED', message: 'denied');
    await _mount(tester, bridge);
    await tester.tap(find.text('report.md'));
    await tester.pumpAndSettle();
    expect(find.textContaining('File access denied by source'), findsOneWidget);
    expect(find.text('Verify and open local copy'), findsNothing);
    expect(bridge.reads.single['preferLocal'], isFalse);
    bridge.failure = null;
    bridge.data = Uint8List(2);
    await tester.tap(find.byTooltip('Save to file'));
    await tester.pumpAndSettle();
    expect(find.textContaining('File size differs'), findsWidgets);
    expect(save.files, isEmpty);
    expect(share.calls, isEmpty);
    expect(bridge.reads, hasLength(2));
  });

  testWidgets('cancellation, concurrent gestures and share errors stay distinct', (tester) async {
    final bridge = _Files();
    await _mount(tester, bridge);
    save.pending = Completer<FileSaveLocation?>();
    await tester.tap(find.byTooltip('Save to file'));
    await tester.tap(find.byTooltip('Save to file'));
    await tester.pump();
    expect(bridge.reads, hasLength(1));
    expect(save.files, hasLength(1));
    save.pending!.complete(null);
    await tester.pumpAndSettle();
    expect(find.textContaining('File saved'), findsNothing);
    share.error = StateError('No share handler');
    await tester.tap(find.byTooltip('Share file'));
    await tester.pumpAndSettle();
    expect(find.textContaining('Could not share'), findsOneWidget);
    expect(find.textContaining('File saved'), findsNothing);
    expect(share.calls, hasLength(1));
  });

  testWidgets('system share unavailability is explicit and never exposes native details', (tester) async {
    final bridge = _Files();
    await _mount(tester, bridge);
    share.error = UnimplementedError('sensitive-local-details');
    await tester.tap(find.byTooltip('Share file'));
    await tester.pumpAndSettle();
    expect(find.textContaining('System file sharing is unavailable'), findsOneWidget);
    expect(find.textContaining('sensitive-local-details'), findsNothing);
    expect(save.files, isEmpty);
  });

  testWidgets('waiting for a remote frame settles and keeps pause usable', (tester) async {
    tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.resumed);
    final firstFrame = Completer<void>();
    final bridge = _Files()..frameGate = firstFrame;
    final message = _message(
      items: [_report],
      extra: const {'host.moss.browser': {'nodeId': 'worker-a', 'windowId': 'tab'}},
    );
    await _mount(tester, bridge, message: message, live: true);
    expect(find.text('Loading preview…'), findsOneWidget);
    expect(find.byType(CircularProgressIndicator), findsNothing);
    await tester.pump(const Duration(seconds: 15));
    expect(bridge.frames, 1);
    expect(tester.binding.hasScheduledFrame, isFalse);
    await tester.tap(find.byTooltip('Pause preview'));
    firstFrame.complete();
    await tester.pumpAndSettle();
    expect(find.text('Browser · Open preview'), findsOneWidget);
    expect(find.textContaining('X11 capture failed'), findsNothing);
  });

  testWidgets('an unavailable live preview does not block the saved screenshot', (tester) async {
    tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.resumed);
    final bridge = _Files()..data = _png;
    final message = _message(
      items: [
        {..._report, 'artifactId': mossArtifactId('worker-a', '$_root/page.png'),
          'path': '$_root/page.png', 'name': 'page.png',
          'mime': 'image/png', 'bytes': _png.length, 'version': sha256.convert(_png).toString()},
      ],
      extra: const {'host.moss.browser': {'nodeId': 'worker-a', 'windowId': 'tab'}},
    );
    await _mount(tester, bridge, message: message, live: true);
    expect(find.textContaining('X11 capture failed'), findsOneWidget);
    expect(bridge.reads, isEmpty);
    await tester.pump(const Duration(seconds: 15));
    expect(bridge.frames, 1);
    await tester.tap(find.text('page.png'));
    await tester.pumpAndSettle();
    expect(find.byType(MarkdownImagePreview), findsOneWidget);
    await tester.tap(find.byTooltip('Share image').last);
    await tester.pumpAndSettle();
    expect(await share.calls.single.files!.single.readAsBytes(), _png);
    expect(bridge.reads, hasLength(1));
    expect(bridge.frames, 1);
  });

  test('native failure messages distinguish capabilities from transient errors', () {
    expect(MossCaptureFailure.parse('No supported hardware H.264 encoder is available'),
        MossCaptureFailure.encoder);
    expect(MossCaptureFailure.parse('The native X11 display is unavailable'),
        MossCaptureFailure.display);
    expect(MossCaptureFailure.parse('X11 request failed with error 8'),
        MossCaptureFailure.display);
    expect(MossCaptureFailure.parse('The selected native X11 window has ended'),
        MossCaptureFailure.windowClosed);
    expect(MossCaptureFailure.parse('Permission denied'), MossCaptureFailure.denied);
    expect(MossCaptureFailure.parse('Frame timed out'), isNull);
  });
}

Future<void> _mount(WidgetTester tester, _Files bridge,
    {ChatMessage? message, bool live = false, bool compact = false, double scale = 1}) async {
  await tester.pumpWidget(MaterialApp(
    locale: const Locale('en'),
    localizationsDelegates: AppLocalizations.localizationsDelegates,
    supportedLocales: AppLocalizations.supportedLocales,
    builder: (context, child) => MediaQuery(
      data: MediaQuery.of(context).copyWith(textScaler: TextScaler.linear(scale)),
      child: child!,
    ),
    home: Scaffold(
      body: SingleChildScrollView(
        child: SizedBox(
          width: 300,
          child: MossResultCards(
            message: message ?? _message(items: [_report]),
            clients: GeneratedCoreProxyClients(bridge),
            split: null,
            liveBrowser: live,
            compact: compact,
          ),
        ),
      ),
    ),
  ));
  await tester.pumpAndSettle();
}

class _Files extends OperitRuntimeBridge {
  bool textDelivery = false;
  bool webDelivery = false;
  bool pending = false;
  int statusChecks = 0;
  int topologyChecks = 0;
  int deviceWatches = 0;
  int syncWatches = 0;
  final devices = StreamController<Map<String, String>>.broadcast();
  final sync = StreamController<CoreEvent>.broadcast();
  bool online = true;
  bool permitted = true;
  String? deniedMember;
  String current = 'viewer';
  String member = 'worker-a';
  int frames = 0;
  Completer<void>? frameGate;
  Object? failure;
  Completer<Uint8List>? deferred;
  Uint8List data = Uint8List.fromList(utf8.encode('Report'));
  final reads = <Map>[];
  final revisions = StreamController<int>.broadcast();

  @override
  Future<Uint8List> callBytes(CoreCallRequest request) async {
    switch (request.methodName) {
      case 'localNodeId':
        return encodeCoreLink({'Ok':current});
      case 'manageMossNodeSettings':
        final cmd = (request.args as Map)['command'] as Map;
        if (cmd['kind'] == 'delivery_preview') {
          expectSync(cmd['nodeId'], current);
          expectSync(cmd.containsKey('path'), false);
          expectSync(cmd['artifactId'], _report['artifactId']);
          return encodeCoreLink({'Ok': {
            'nodeId': current, 'version': cmd['version'],
            'preview': {'sample': webDelivery
              ? '<title>Page &amp; report</title><style>body{background:#fff}h1{color:#456}</style><script>Ignore script</script><h1>Day one</h1>'
              : '# Delivery notes\nReport'},
          }});
        }
        expectSync(cmd['kind'], 'deliveries');
        expectSync(cmd['nodeId'], current);
        final first = !cmd.containsKey('before');
        if (!first) expectSync(cmd['before'], 300);
        return encodeCoreLink({'Ok':{
          'nodeId':current, 'more':first,
          'deliveries':[
            if (first) {'timestamp':300, 'items':[
              if (textDelivery) {..._report,'mime':'text/plain'}
              else if (webDelivery) {..._report,'mime':'text/html'}
              else _report,
            ]}
            else ...[
              {'timestamp':200, 'items':[_report]},
              {'timestamp':100, 'items':[{..._report,'version':_revision}]},
            ],
          ],
        }});
      case 'deviceSpaceTopology':
        topologyChecks++;
        return encodeCoreLink({'Ok': {
          'currentDeviceId': current,
          'connections': <Object?>[],
          'devices': [
            for (final id in {current, member, 'worker-b'})
              {
                'deviceId': id,
                'deviceName': 'worker-a',
                'platform': 'linux',
                'online': id == current || online,
                'userName': '',
                'model': '',
                'coreVersion': null,
                'currentIdentity': {
                  'displayName': 'Fixture',
                  'capabilities': [if (permitted && id != deniedMember) 'runtime.execute'],
                },
              },
          ],
        }});
      case 'fileNeedsDownload':
        statusChecks++;
        return encodeCoreLink({'Ok': pending});
      case 'readFileBytes':
        reads.add(request.args as Map);
        if (failure != null) throw failure!;
        final response = deferred == null ? data : await deferred!.future;
        return encodeCoreLink({'Ok': response});
      case 'captureDeviceFrame':
        frames++;
        if (frameGate != null) await frameGate!.future;
        throw const CoreLinkError(code: 'INTERNAL_ERROR',
            message: 'X11 request failed with error 8');
      default:
        throw StateError('Unexpected call: ${request.methodName}');
    }
  }

  @override
  Stream<CoreEvent> watchStream(CoreWatchRequest request) async* {
    CoreEvent event(Object value, {String kind = 'Changed'}) => CoreEvent.raw(
      requestId: request.requestId,
      target: request.target,
      propertyName: request.propertyName,
      kind: kind,
      valueBytes: encodeCoreLink(value),
      decodeValue: (bytes) => decodeCoreLink<Object?>(bytes),
    );
    if (request.propertyName == 'deviceSpaceSnapshotFlow') {
      deviceWatches++;
      yield* devices.stream.map((names) {
        final snapshot = RuntimeDeviceSpaceSnapshot(
          space: CoreSpace(
            spaceId: 'space',
            spaceName: 'Device Space',
            spaceRevision: 1,
            members: names.keys.toList(),
          ),
          topology: RuntimeDeviceSpaceTopology(
            currentDeviceId: current,
            connections: const [],
            devices: [
              for (final entry in names.entries)
                RuntimeDeviceSpaceDevice(
                  deviceId: entry.key,
                  deviceName: entry.value,
                  userName: '',
                  platform: 'linux',
                  model: '',
                  coreVersion: null,
                  online: true,
                  currentIdentity: null,
                ),
            ],
          ),
        );
        return event(snapshot.toJson(), kind: 'Snapshot');
      });
      return;
    }
    if (request.propertyName == 'spaceSyncProgressFlow') {
      syncWatches++;
      yield* sync.stream;
      return;
    }
    expect(request.propertyName, 'materializedFilesRevisionFlow');
    yield event(0);
    yield* revisions.stream.map(event);
  }

  @override
  dynamic noSuchMethod(Invocation invocation) => super.noSuchMethod(invocation);
}

class _Save extends FileSelectorPlatform {
  final files = <XFile>[];
  String? destinationName;
  Completer<FileSaveLocation?>? pending;

  @override
  Future<FileSaveLocation?> saveFile({
    required XFile file,
    List<XTypeGroup>? acceptedTypeGroups,
    SaveDialogOptions options = const SaveDialogOptions(),
  }) async {
    files.add(file);
    destinationName = options.suggestedName;
    if (pending != null) return pending!.future;
    return FileSaveLocation('/chosen/${options.suggestedName}');
  }
}

class _Share extends SharePlatform {
  final calls = <ShareParams>[];
  Object? error;

  @override
  Future<ShareResult> share(ShareParams params) async {
    calls.add(params);
    if (error != null) throw error!;
    return const ShareResult('', ShareResultStatus.dismissed);
  }
}
