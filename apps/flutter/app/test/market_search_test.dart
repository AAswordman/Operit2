import 'dart:convert';
import 'dart:typed_data';

import 'package:flutter_test/flutter_test.dart';
import 'package:operit2/core/bridge/OperitRuntimeBridge.dart';
import 'package:operit2/core/link/CoreLinkCodec.dart';
import 'package:operit2/core/link/CoreLinkProtocol.dart';
import 'package:operit2/core/proxy/generated/CoreProxyClients.g.dart';
import 'package:operit2/core/proxy/generated/CoreProxyModels.g.dart';
import 'package:operit2/ui/features/packages/market/MarketCatalog.dart';
import 'package:operit2/ui/features/packages/market/MarketSearch.dart';

/// Exercises real creator and package naming patterns with a local Core bridge.
void main() {
  const assistant = MarketEntrySummary(
    id: 'package-deepy-pet-artifact-1-1-0',
    title: 'Deepy 小鲸鱼',
    author: MarketAuthor(login: 'fldbhc'),
    latestVersion: MarketEntryVersion(runtimePackageId: 'deepy_pet'),
    contributors: [MarketAuthor(login: 'Contributor-01')],
    artifact: MarketEntryArtifact(projectId: 'whale-project'),
  );
  const repo = MarketEntrySummary(
    id: 'skill-anysearch',
    title: 'anysearch',
    author: MarketAuthor(login: 'anysearch-ai'),
    publisher: MarketAuthor(login: 'ISABILL'),
    description: 'Deepy 小鲸鱼',
  );

  test('matches distinct creator roles, package IDs and multiple fields', () {
    for (final query in [
      'anysearch-ai',
      '@ISABILL',
      'anysearch ai',
      '@anysearch_ai',
    ]) {
      expect(MarketSearch(query).market([repo, assistant]), [
        repo,
      ], reason: query);
    }
    for (final query in [
      '@contributor_01',
      'ＤＥＥＰＹ＿ＰＥＴ',
      '小鲸鱼 fldbhc',
      'whale.project',
      'pet  鲸鱼',
    ]) {
      expect(MarketSearch(query).market([repo, assistant]), [
        assistant,
      ], reason: query);
    }
    expect(
      MarketSearch('小鲸鱼 isabill unknown').market([repo, assistant]),
      isEmpty,
    );
    expect(MarketSearch(' - ').market([repo, assistant]), isEmpty);
  });

  test(
    'ranks exact and prefix matches above descriptions and keeps stable ties',
    () {
      const prefix = MarketEntrySummary(title: 'Deepy小鲸鱼扩展');
      const another = MarketEntrySummary(description: 'Deepy小鲸鱼');
      for (final query in ['deepy小鲸鱼', 'Deepy 小鲸鱼']) {
        expect(MarketSearch(query).market([repo, another, prefix, assistant]), [
          assistant,
          prefix,
          repo,
          another,
        ]);
      }
    },
  );

  test(
    'coalesces home and search, resumes missing pages and validates persisted generations',
    () async {
      final files = <String, String>{};
      final bridge = _Feed(files)..failedPage = 4;
      final catalog = MarketCatalog.of(GeneratedCoreProxyClients(bridge));
      final openings = await Future.wait([catalog.open(), catalog.open()]);
      expect(openings.first, same(openings.last));
      final snapshot = openings.first;
      final recommendations = snapshot.page(2);
      final published = <int>[];
      await expectLater(
        snapshot.complete(
          onPage: () => published.add(snapshot.entries.length),
          cancelled: () => false,
        ),
        throwsStateError,
      );
      await recommendations;
      expect(published, isNotEmpty);
      expect(bridge.requests, unorderedEquals([1, 2, 3, 4, 5, 6]));
      expect(snapshot.entries.map((entry) => entry.id), [
        '1',
        '2',
        '3',
        '5',
        '6',
      ]);
      bridge.failedPage = null;
      await _complete(snapshot);
      expect(bridge.requests.skip(6), [4]);
      expect(snapshot.entries.length, 6);
      expect(bridge.peak, lessThanOrEqualTo(3));
      await _complete(await catalog.open());
      expect(bridge.requests.length, 7);
      expect(files.length, 5);

      final restarted = _Feed(files);
      final next = MarketCatalog.of(GeneratedCoreProxyClients(restarted));
      await _complete(await next.open());
      expect(restarted.requests, [1]);
      restarted.revision = 2;
      final changed = await next.open(refresh: true);
      await _complete(changed);
      expect(restarted.requests.skip(1), unorderedEquals([1, 2, 3, 4, 5, 6]));
      expect(changed.entries.map((entry) => entry.title), everyElement('rev2'));
    },
  );

  test('closing a search stops scheduling the rest of the catalog', () async {
    final bridge = _Feed({});
    final snapshot = await MarketCatalog.of(
      GeneratedCoreProxyClients(bridge),
    ).open();
    var closed = false;
    await snapshot.complete(
      onPage: () => closed = true,
      cancelled: () => closed,
    );
    expect(bridge.requests, [1, 2, 3, 4]);
  });

  test(
    'rejects a truncated cached page without refetching other pages',
    () async {
      final files = <String, String>{};
      final original = MarketCatalog.of(
        GeneratedCoreProxyClients(_Feed(files)),
      );
      await _complete(await original.open());
      final key = files.keys.firstWhere((path) => path.endsWith('-3.json'));
      final damaged = jsonDecode(files[key]!) as Map<String, dynamic>;
      damaged['items'] = [];
      files[key] = jsonEncode(damaged);
      final restarted = _Feed(files);
      final snapshot = await MarketCatalog.of(
        GeneratedCoreProxyClients(restarted),
      ).open();
      await _complete(snapshot);
      expect(restarted.requests, [1, 3]);
      expect(snapshot.entries.length, 6);
    },
  );
}

/// Collects all missing pages without a widget listener.
Future<void> _complete(MarketSnapshot snapshot) =>
    snapshot.complete(onPage: () {}, cancelled: () => false);

class _Feed extends OperitRuntimeBridge {
  /// Keeps disk contents independent of the lifetime of the connection.
  _Feed(this.files);

  final Map<String, String> files;
  final requests = <int>[];
  int revision = 1;
  int? failedPage;
  int active = 0;
  int peak = 0;

  /// Serves independently stamped pages in reverse completion order.
  @override
  Future<Uint8List> callBytes(CoreCallRequest request) async {
    final args = request.args as Map;
    final Object? result;
    switch (request.methodName) {
      case 'readText':
        result = files[args['path']];
      case 'writeText':
        files[args['path'] as String] = args['content'] as String;
        result = null;
      case 'get_list_page':
        expect(args['sort'], 'updated');
        final page = args['page'] as int;
        requests.add(page);
        active++;
        if (active > peak) peak = active;
        await Future<void>.delayed(Duration(milliseconds: 7 - page));
        active--;
        if (page == failedPage) throw StateError('page unavailable');
        result = {
          'page': page,
          'sort': 'updated',
          'pageSize': 1,
          'total': 6,
          'generatedAt': '2026-12-1${revision}T10:00:0$page.000Z',
          'items': [
            {'id': '$page', 'title': 'rev$revision', 'type': 'package'},
          ],
        };
      default:
        throw StateError(request.methodName);
    }
    return encodeCoreLink({'Ok': result});
  }

  /// Rejects accidental use of other service methods.
  @override
  dynamic noSuchMethod(Invocation invocation) => throw UnimplementedError();
}
