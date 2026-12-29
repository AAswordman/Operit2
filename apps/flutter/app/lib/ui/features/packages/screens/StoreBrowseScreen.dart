import 'package:operit2/l10n/AppLocalization.dart';
// ignore_for_file: file_names

import 'dart:async';
import 'dart:math' as math;

import 'package:flutter/material.dart';
import 'package:operit_ui/operit_ui.dart' show OperitFontWeight;

import '../../../../core/bridge/ProxyCoreRuntimeBridge.dart';
import '../../../../core/proxy/generated/CoreProxyClients.g.dart';
import '../../../../core/proxy/generated/CoreProxyModels.g.dart' as core_proxy;
import '../components/ExtensionTopBar.dart';
import '../components/StoreCards.dart';
import '../components/StoreDetailKit.dart';
import '../components/StoreVisuals.dart';
import '../market/MarketInstallStateStore.dart';
import '../market/ArtifactMarketSupport.dart';
import '../market/MarketFilters.dart';
import '../market/MarketCatalog.dart';
import '../components/MarketSortMenu.dart';
import '../../../common/components/M3LoadingIndicator.dart';

export '../components/MarketSortMenu.dart' show MarketSortMenu;

export '../market/MarketFilters.dart'
    show marketSortLabel, marketSortId, marketPageCount;

/// Full marketplace listing for one sort, type or category, paged on scroll.
class StoreBrowseScreen extends StatefulWidget {
  const StoreBrowseScreen({
    super.key,
    required this.heading,
    this.type,
    this.categoryId,
    this.initialSort = MarketSortOption.updated,
    GeneratedCoreProxyClients? clients,
  }) : clients =
           clients ?? const GeneratedCoreProxyClients(ProxyCoreRuntimeBridge());

  final String heading;
  final String? type;
  final String? categoryId;
  final MarketSortOption initialSort;
  final GeneratedCoreProxyClients clients;

  @override
  State<StoreBrowseScreen> createState() => _StoreBrowseScreenState();
}

class _StoreBrowseScreenState extends State<StoreBrowseScreen> {
  late MarketFilters _filters = MarketFilters.forSort(
    widget.initialSort,
    categoryId: widget.categoryId,
  );

  @override
  Widget build(BuildContext context) {
    return ExtensionTopBar(
      title: (context) => Text(
        widget.heading,
        maxLines: 1,
        overflow: TextOverflow.ellipsis,
        style: Theme.of(
          context,
        ).textTheme.titleSmall?.copyWith(fontWeight: OperitFontWeight.bold),
      ),
      actions: (context) => <Widget>[
        MarketSortMenu(
          clients: widget.clients,
          filters: _filters,
          type: widget.type,
          onChanged: (filters) => setState(() => _filters = filters),
        ),
      ],
      child: Material(
        type: MaterialType.transparency,
        child: StoreMarketListing(
          clients: widget.clients,
          type: widget.type,
          categoryId: _filters.categoryId,
          sort: _filters.sort,
          timeRange: _filters.timeRange,
          v2Only: _filters.v2Only,
          platform: _filters.platform,
        ),
      ),
    );
  }
}

/// Paged grid of marketplace rows; reloads when its query changes.
class StoreMarketListing extends StatefulWidget {
  const StoreMarketListing({
    super.key,
    required this.clients,
    required this.sort,
    this.type,
    this.categoryId,
    this.timeRange,
    this.v2Only = false,
    this.platform = '',
  });

  final GeneratedCoreProxyClients clients;
  final MarketSortOption sort;
  final MarketTimeRange? timeRange;
  final bool v2Only;
  final String platform;

  MarketFilters get filters => MarketFilters(
    sort: sort,
    timeRange: timeRange ?? MarketFilters.forSort(sort).timeRange,
    categoryId: categoryId,
    v2Only: v2Only,
    platform: platform,
  );
  final String? type;
  final String? categoryId;

  @override
  State<StoreMarketListing> createState() => _StoreMarketListingState();
}

class _StoreMarketListingState extends State<StoreMarketListing> {
  final ScrollController _scrollController = ScrollController();
  late final MarketInstallStateStore _installState;
  List<core_proxy.MarketEntrySummary> _items =
      <core_proxy.MarketEntrySummary>[];
  int _page = 0;
  int _pageCount = 1;
  bool _loading = true;
  bool _loadingMore = false;
  String? _error;
  int _generation = 0;
  final Set<String> _revealed = <String>{};
  final _pages = <int, Future<core_proxy.MarketListPage>>{};
  Future<MarketSnapshot>? _snapshot;

  GeneratedApplicationMarketStatsApiServiceCoreProxy get _market =>
      widget.clients.application.marketStatsApiService();

  @override
  void initState() {
    super.initState();
    _installState = MarketInstallStateStore.of(widget.clients);
    unawaited(_reload());
  }

  @override
  void didUpdateWidget(covariant StoreMarketListing oldWidget) {
    super.didUpdateWidget(oldWidget);
    final scopeChanged =
        oldWidget.sort != widget.sort ||
        oldWidget.type != widget.type ||
        oldWidget.categoryId != widget.categoryId;
    if (scopeChanged) {
      _pages.clear();
      _snapshot = null;
    }
    if (scopeChanged || oldWidget.filters != widget.filters) {
      unawaited(_reload());
    }
  }

  @override
  void dispose() {
    _scrollController.dispose();
    super.dispose();
  }

  /// Local period and API changes reuse pages from the same server scope.
  Future<core_proxy.MarketListPage> _loadPage(int page) async {
    if (widget.type == null &&
        widget.categoryId == null &&
        widget.sort == MarketSortOption.updated) {
      final snapshot = await (_snapshot ??= MarketCatalog.of(
        widget.clients,
      ).open());
      return snapshot.page(page);
    }
    final request = _pages[page] ??= loadMarketPage(
      _market,
      filters: widget.filters,
      type: widget.type,
      page: page,
    );
    try {
      return await request;
    } catch (_) {
      if (identical(_pages[page], request)) _pages.remove(page);
      rethrow;
    }
  }

  Future<void> _reload() async {
    final generation = ++_generation;
    if (_scrollController.hasClients) _scrollController.jumpTo(0);
    setState(() {
      _loadingMore = false;
      _revealed.clear();
      _loading = true;
      _error = null;
    });
    try {
      final filters = widget.filters;
      if (filters.timeRange != MarketTimeRange.all ||
          filters.v2Only ||
          filters.platform.isNotEmpty) {
        final items = await loadFilteredMarketEntries(
          _loadPage,
          filters: filters,
          isCancelled: () => !mounted || generation != _generation,
        );
        if (!mounted || generation != _generation) return;
        setState(() {
          _items = items;
          _page = _pageCount = 1;
          _loading = false;
        });
        return;
      }
      final page = await _loadPage(1);
      if (!mounted || generation != _generation) return;
      setState(() {
        _items = page.items;
        _page = page.page;
        _pageCount = marketPageCount(page);
        _loading = false;
      });
    } catch (error, stackTrace) {
      debugPrint('Failed to load market listing: $error\n$stackTrace');
      if (!mounted || generation != _generation) return;
      _snapshot = null;
      setState(() {
        _error = error.toString();
        _loading = false;
      });
    }
  }

  Future<void> _loadMore() async {
    if (_loading || _loadingMore || _page >= _pageCount) return;
    final generation = _generation;
    setState(() => _loadingMore = true);
    try {
      final page = await _loadPage(_page + 1);
      if (!mounted || generation != _generation) return;
      setState(() {
        _items = <core_proxy.MarketEntrySummary>[..._items, ...page.items];
        _page = page.page;
        _pageCount = marketPageCount(page);
      });
    } catch (error, stackTrace) {
      debugPrint('Failed to load more market entries: $error\n$stackTrace');
      if (!mounted || generation != _generation) return;
      ScaffoldMessenger.of(context).showSnackBar(
        SnackBar(content: Text('$error'), behavior: SnackBarBehavior.floating),
      );
    } finally {
      if (mounted && generation == _generation) {
        setState(() => _loadingMore = false);
      }
    }
  }

  Iterable<Widget> _entrySlivers(
    EdgeInsets padding, {
    required double contentWidth,
  }) sync* {
    final dated = widget.sort == MarketSortOption.updated;
    const maxColumnWidth = 520.0;
    const columnSpacing = 16.0;
    final columnCount = math
        .max(1, (contentWidth / (maxColumnWidth + columnSpacing)).ceil())
        .toInt();
    String date(core_proxy.MarketEntrySummary entry) =>
        entry.updatedAt.trim().isEmpty
        ? context.l10n.uiStoreBrowseScreenEntrySlivers
        : formatMarketDate(entry.updatedAt);
    final groups = <List<core_proxy.MarketEntrySummary>>[];
    for (final entry in _items) {
      if (groups.isEmpty || (dated && date(groups.last.last) != date(entry))) {
        groups.add(<core_proxy.MarketEntrySummary>[]);
      }
      groups.last.add(entry);
    }
    for (final group in groups) {
      if (dated) {
        yield SliverPadding(
          padding: EdgeInsets.fromLTRB(padding.left + 10, 16, padding.right, 8),
          sliver: SliverToBoxAdapter(
            child: Text(
              date(group.first),
              style: Theme.of(context).textTheme.labelLarge?.copyWith(
                fontWeight: OperitFontWeight.bold,
                color: Theme.of(context).colorScheme.onSurfaceVariant,
              ),
            ),
          ),
        );
      }
      yield SliverPadding(
        padding: dated ? padding.copyWith(top: 0, bottom: 16) : padding,
        sliver: _groupSliver(group, columnCount: columnCount),
      );
    }
  }

  Widget _groupSliver(
    List<core_proxy.MarketEntrySummary> group, {
    required int columnCount,
  }) {
    final gridEntryCount = group.length - group.length % columnCount;

    Widget buildEntry(int index) {
      final entry = group[index];
      return StoreEntrance(
        index: index % 12,
        animate: _revealed.add(entry.id),
        child: StoreMarketRow(entry: entry, installState: _installState),
      );
    }

    if (gridEntryCount == 0) {
      return SliverList.builder(
        itemCount: group.length,
        itemBuilder: (context, index) => buildEntry(index),
      );
    }

    return SliverMainAxisGroup(
      slivers: <Widget>[
        SliverGrid(
          gridDelegate: SliverGridDelegateWithMaxCrossAxisExtent(
            maxCrossAxisExtent: 520,
            mainAxisExtent: 88 * storeTextScale(context),
            crossAxisSpacing: 16,
            mainAxisSpacing: 4,
          ),
          delegate: SliverChildBuilderDelegate(
            (context, index) => buildEntry(index),
            childCount: gridEntryCount,
          ),
        ),
        if (gridEntryCount < group.length)
          SliverList.builder(
            itemCount: group.length - gridEntryCount,
            itemBuilder: (context, index) => buildEntry(gridEntryCount + index),
          ),
      ],
    );
  }

  @override
  Widget build(BuildContext context) {
    return NotificationListener<ScrollNotification>(
      onNotification: (notification) {
        if (notification.metrics.axis == Axis.vertical &&
            notification.metrics.extentAfter < 480) {
          unawaited(_loadMore());
        }
        return false;
      },
      child: LayoutBuilder(
        builder: (context, constraints) {
          final padding = storeSliverPadding(
            constraints.maxWidth,
            gutter: constraints.maxWidth < 600 ? 12 : 24,
            top: 8,
            bottom: 40,
          );
          final contentWidth = constraints.maxWidth - padding.horizontal;
          return CustomScrollView(
            controller: _scrollController,
            slivers: <Widget>[
              if (_loading)
                SliverPadding(
                  padding: padding,
                  sliver: const SliverToBoxAdapter(child: StoreListSkeleton()),
                )
              else if (_error != null)
                SliverPadding(
                  padding: padding,
                  sliver: SliverToBoxAdapter(
                    child: StoreNoticeCard(
                      icon: Icons.cloud_off_rounded,
                      tone: StoreNoticeTone.error,
                      title: context.l10n.uiMarketPaneTitle2,
                      message: _error,
                      action: TextButton(
                        onPressed: _reload,
                        child: Text(context.l10n.retry),
                      ),
                    ),
                  ),
                )
              else if (_items.isEmpty)
                SliverFillRemaining(
                  hasScrollBody: false,
                  child: Center(
                    child: Text(
                      context.l10n.uiStoreBrowseScreenChild,
                      style: Theme.of(context).textTheme.titleMedium,
                    ),
                  ),
                )
              else
                ..._entrySlivers(padding, contentWidth: contentWidth),
              if (_loadingMore)
                const SliverToBoxAdapter(
                  child: Padding(
                    padding: EdgeInsets.only(bottom: 32),
                    child: Center(child: M3LoadingIndicator()),
                  ),
                ),
            ],
          );
        },
      ),
    );
  }
}

/// Shimmering placeholder rows for marketplace lists.
class StoreListSkeleton extends StatelessWidget {
  const StoreListSkeleton({super.key, this.rows = 6});

  final int rows;

  @override
  Widget build(BuildContext context) {
    return StoreShimmer(
      child: Column(
        children: <Widget>[
          for (var index = 0; index < rows; index += 1)
            const Padding(
              padding: EdgeInsets.symmetric(vertical: 12, horizontal: 10),
              child: Row(
                children: <Widget>[
                  StoreSkeletonBox(width: 44, height: 44, radius: 13),
                  SizedBox(width: 12),
                  Expanded(
                    child: Column(
                      crossAxisAlignment: CrossAxisAlignment.start,
                      children: <Widget>[
                        StoreSkeletonBox(width: 160, height: 14),
                        SizedBox(height: 8),
                        StoreSkeletonBox(width: 220, height: 12),
                      ],
                    ),
                  ),
                  SizedBox(width: 14),
                  StoreSkeletonBox(width: 72, height: 32, radius: 16),
                ],
              ),
            ),
        ],
      ),
    );
  }
}
