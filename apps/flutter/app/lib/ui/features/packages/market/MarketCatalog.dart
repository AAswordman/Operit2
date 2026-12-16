// ignore_for_file: file_names

import 'dart:convert';
import 'dart:math' as math;

import 'package:flutter/foundation.dart';

import '../../../../core/proxy/generated/CoreProxyClients.g.dart';
import '../../../../core/proxy/generated/CoreProxyModels.g.dart';
import 'MarketFilters.dart';

/// Shares the public updated feed between home, browsing and local search.
class MarketCatalog {
  /// Binds both network and cache access to the current Core connection.
  MarketCatalog._(this._clients);

  static final _catalogs = Expando<MarketCatalog>();

  /// Keeps requests for different Core nodes isolated.
  static MarketCatalog of(GeneratedCoreProxyClients clients) =>
      _catalogs[clients.bridge] ??= MarketCatalog._(clients);

  final GeneratedCoreProxyClients _clients;
  MarketSnapshot? _current;
  Future<MarketSnapshot>? _opening;
  final _age = Stopwatch();

  /// Revalidates the feed on entry, never per keystroke.
  Future<MarketSnapshot> open({bool refresh = false}) {
    final pending = _opening;
    if (pending != null) return pending;
    final current = _current;
    if (!refresh &&
        current != null &&
        _age.elapsed < const Duration(minutes: 5)) {
      return Future.value(current);
    }
    return _opening = _open().whenComplete(() => _opening = null);
  }

  /// The global updated feed is rebuilt in page order, independently of manifest.json.
  Future<MarketSnapshot> _open() async {
    final first = await _clients.application
        .marketStatsApiService()
        .getListPage(sort: 'updated', page: 1);
    if (first.page > 1 ||
        first.total < 0 ||
        first.pageSize <= 0 && first.total > 0 ||
        first.items.length != math.min(first.total, first.pageSize)) {
      throw const FormatException('Invalid market pagination');
    }
    final current = _current;
    _age
      ..reset()
      ..start();
    if (current != null && current.sameRevision(first)) return current;
    return _current = MarketSnapshot._(_clients, first);
  }
}

/// One listing generation. Only successful pages are retained across retries.
class MarketSnapshot {
  /// Page one is also the revision probe, so it never needs a separate disk read.
  MarketSnapshot._(this._clients, this.first) : _pages = {1: first};

  final GeneratedCoreProxyClients _clients;
  final MarketListPage first;
  final Map<int, MarketListPage> _pages;
  final _pending = <int, Future<MarketListPage>>{};
  late final int pageCount = marketPageCount(first);

  /// A missing revision cannot establish equivalence across sessions.
  bool sameRevision(MarketListPage other) =>
      first.generatedAt?.isNotEmpty == true &&
      first.generatedAt == other.generatedAt &&
      first.total == other.total &&
      first.pageSize == other.pageSize;

  /// Iterates in stable update order even when requests finish out of order.
  Iterable<MarketEntrySummary> get entries sync* {
    final seen = <String>{};
    for (var number = 1; number <= pageCount; number++) {
      final page = _pages[number];
      if (page == null) continue;
      for (final entry in page.items) {
        if (seen.add(entry.id)) yield entry;
      }
    }
  }

  /// Coalesces recommendation and search reads of the same page.
  Future<MarketListPage> page(int number) {
    final loaded = _pages[number];
    if (loaded != null) return Future.value(loaded);
    return _pending[number] ??= _load(number)
        .then((result) => _pages[number] = result)
        .whenComplete(() {
          _pending.remove(number);
        });
  }

  /// Bounds concurrency and lets other pages complete after a single page fails.
  Future<void> complete({
    required VoidCallback onPage,
    required bool Function() cancelled,
  }) async {
    var next = 2;
    Object? failure;

    /// Claims each missing page once for this scan.
    Future<void> worker() async {
      while (!cancelled() && next <= pageCount) {
        final number = next++;
        if (_pages.containsKey(number)) continue;
        try {
          await page(number);
        } catch (error) {
          failure ??= error;
          continue;
        }
        if (!cancelled()) onPage();
      }
    }

    await Future.wait([for (var index = 0; index < 3; index++) worker()]);
    if (failure != null) throw failure!;
  }

  /// Rejects pages from a different pagination layout or an older publication.
  bool _valid(MarketListPage value, int number) {
    final head = first.generatedAt;
    final stamp = value.generatedAt;
    return value.page == number &&
        value.total == first.total &&
        value.pageSize == first.pageSize &&
        value.items.length ==
            math.min(
              first.pageSize,
              first.total - (number - 1) * first.pageSize,
            ) &&
        value.sort == first.sort &&
        (head == null || stamp != null && stamp.compareTo(head) >= 0);
  }

  /// Keeps a bounded, replace-in-place file per page, not per query or revision.
  Future<MarketListPage> _load(int number) async {
    final storage = _clients.repositoryRuntimeStorageRepository;
    final revision = first.generatedAt;
    final cacheable = revision != null && revision.isNotEmpty;
    final path = 'runtime/cache/market/updated-v1-$number.json';
    if (cacheable) {
      try {
        final content = await storage.readText(path: path);
        if (content != null) {
          final cached = jsonDecode(content) as Map<String, dynamic>;
          if (cached['revision'] == revision) {
            final result = MarketListPage.fromJson(cached);
            if (_valid(result, number)) return result;
          }
        }
      } catch (error) {
        debugPrint('Invalid market cache page $number: $error');
      }
    }
    final result = await _clients.application
        .marketStatsApiService()
        .getListPage(sort: 'updated', page: number);
    if (!_valid(result, number)) {
      throw FormatException('Inconsistent market page $number');
    }
    if (cacheable) {
      try {
        await storage.writeText(
          path: path,
          content: jsonEncode({'revision': revision, ...result.toJson()}),
        );
      } catch (error) {
        debugPrint('Cannot persist market cache page $number: $error');
      }
    }
    return result;
  }
}
