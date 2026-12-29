// ignore_for_file: file_names

import 'dart:async';
import 'dart:math' as math;

import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';

import '../../../../core/proxy/generated/CoreProxyClients.g.dart';
import '../../../../core/proxy/generated/CoreProxyModels.g.dart' as core_proxy;
import '../../settings/components/SettingsControlStyles.dart';
import '../components/ExtensionAvatar.dart';
import '../components/ExtensionMotion.dart';
import '../components/ExtensionNavigation.dart';
import '../components/MarketSortMenu.dart' show MarketPlatformMenu;
import '../components/StoreCards.dart';
import '../components/StoreOfficialExtensionRow.dart';
import '../components/StoreDetailKit.dart';
import '../components/StoreVisuals.dart';
import '../market/MarketInstallStateStore.dart';
import '../market/ArtifactMarketSupport.dart';
import '../market/MarketRecommendations.dart';
import '../market/MarketFilters.dart';
import '../market/MarketCatalog.dart';
import '../market/MarketSearch.dart';
import '../model/ExtensionCatalogController.dart';
import '../model/GitHubAccountState.dart';
import 'StoreBrowseScreen.dart';
import 'package:operit2/l10n/AppLocalization.dart';
import 'package:operit_ui/operit_ui.dart' show OperitFontWeight;

/// Market section: featured entries, official offline extensions, community
/// shelves, categories, search and the way into the creator center.
class MarketPane extends StatefulWidget {
  const MarketPane({super.key, required this.controller, required this.query});

  final ExtensionCatalogController controller;
  final String query;

  @override
  State<MarketPane> createState() => _MarketPaneState();
}

class _MarketPaneState extends State<MarketPane> {
  static const double _rowHeight = 80;
  static const double _cardHeight = 224;

  late final MarketInstallStateStore _installState;
  late final GitHubAccountState _account = GitHubAccountState.of(_clients);
  StoreKind? _kind;
  MarketFilters _kindFilters = const MarketFilters();
  int _homeGeneration = 0;
  bool _homeLoading = true;
  String? _homeError;
  List<core_proxy.MarketEntrySummary> _recent =
      const <core_proxy.MarketEntrySummary>[];
  List<core_proxy.MarketEntrySummary> _popular =
      const <core_proxy.MarketEntrySummary>[];
  List<core_proxy.MarketEntrySummary> _loved =
      const <core_proxy.MarketEntrySummary>[];
  List<core_proxy.MarketEntrySummary> _recommendations =
      const <core_proxy.MarketEntrySummary>[];
  List<core_proxy.MarketCategoryInfo> _categories =
      const <core_proxy.MarketCategoryInfo>[];
  late final _catalog = MarketCatalog.of(_clients);
  MarketSnapshot? _searchSnapshot;
  StoreKind? _searchKind;
  bool _searchV2Only = false;
  String _searchPlatform = '';
  int _searchGeneration = 0;
  bool _searchLoading = false;
  String? _searchError;

  /// Official candidates in first-seen order, so installed ones keep their slot.
  final List<core_proxy.ExtensionCatalogCandidate> _official =
      <core_proxy.ExtensionCatalogCandidate>[];
  final Map<String, ({bool installed, bool busy})> _officialPresentation =
      <String, ({bool installed, bool busy})>{};

  ExtensionCatalogController get _controller => widget.controller;
  GeneratedCoreProxyClients get _clients => widget.controller.clients;
  GeneratedApplicationMarketStatsApiServiceCoreProxy get _market =>
      _clients.application.marketStatsApiService();

  @override
  void initState() {
    super.initState();
    _installState = MarketInstallStateStore.of(_clients);
    _controller.addListener(_onCatalogChanged);
    _account.addListener(_onChanged);
    unawaited(_account.ensureLoaded());
    unawaited(_loadHome());
    if (widget.query.trim().isNotEmpty) {
      unawaited(_loadAllEntries());
    }
  }

  @override
  void didUpdateWidget(covariant MarketPane oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (widget.query.trim().isNotEmpty && oldWidget.query.trim().isEmpty) {
      _searchKind = null;
      _searchV2Only = false;
      _searchPlatform = '';
      unawaited(_loadAllEntries());
    } else if (widget.query.trim().isEmpty &&
        oldWidget.query.trim().isNotEmpty) {
      _searchGeneration++;
      _searchSnapshot = null;
    }
  }

  @override
  void dispose() {
    _controller.removeListener(_onCatalogChanged);
    _account.removeListener(_onChanged);
    super.dispose();
  }

  void _onChanged() {
    if (mounted) {
      setState(() {});
    }
  }

  /// Rebuilds the market pane only when an official extension row changes.
  void _onCatalogChanged() {
    final previousCount = _official.length;
    _syncOfficial();
    var changed = previousCount != _official.length;
    for (final candidate in _official) {
      final key = ExtensionCatalogController.candidateKey(candidate);
      final presentation = (
        installed:
            _controller.findCandidate(candidate.kind, candidate.id) == null &&
            _controller.findEntry(candidate.kind, candidate.id) != null,
        busy: _controller.isBusy(key),
      );
      if (_officialPresentation[key] != presentation) changed = true;
      _officialPresentation[key] = presentation;
    }
    if (changed && mounted) setState(() {});
  }

  /// Shares the updated feed with search without preloading the whole market.
  Future<void> _loadHome({bool refresh = false}) async {
    final generation = ++_homeGeneration;
    setState(() {
      _homeLoading = true;
      _homeError = null;
    });
    try {
      final results = await Future.wait<Object>(<Future<Object>>[
        _catalog.open(refresh: refresh),
        _market.getListPage(sort: 'downloads', page: 1),
        _market.getListPage(sort: 'likes', page: 1),
        _market.getManifest(),
      ]);
      if (!mounted || generation != _homeGeneration) return;
      final snapshot = results[0] as MarketSnapshot;
      final recent = snapshot.first;
      final candidates = recent.items;
      setState(() {
        _recent = recent.items;
        _popular = (results[1] as core_proxy.MarketListPage).items;
        _loved = (results[2] as core_proxy.MarketListPage).items;
        _categories = (results[3] as core_proxy.MarketManifest).categories;
        _recommendations = marketRecommendations(candidates);
        _homeLoading = false;
      });
      final extra = await Future.wait([
        for (var page = 2; page <= math.min(3, snapshot.pageCount); page++)
          snapshot
              .page(page)
              .then(
                (result) => result.items,
                onError: (Object error, StackTrace stackTrace) {
                  debugPrint(
                    'Failed to load market recommendations: $error\n$stackTrace',
                  );
                  return <core_proxy.MarketEntrySummary>[];
                },
              ),
      ]);
      if (!mounted || generation != _homeGeneration || extra.isEmpty) return;
      setState(() {
        _recommendations = marketRecommendations([
          ...candidates,
          ...extra.expand((entries) => entries),
        ]);
      });
    } catch (error, stackTrace) {
      debugPrint('Failed to load market home: $error\n$stackTrace');
      if (!mounted || generation != _homeGeneration) return;
      setState(() {
        _homeError = error.toString();
        _homeLoading = false;
      });
    }
  }

  /// Publishes partial matches while missing pages load, independent of the query.
  Future<void> _loadAllEntries({bool refresh = false}) async {
    final generation = ++_searchGeneration;

    /// Stops scheduling requests after the user closes or replaces the search.
    bool cancelled() => !mounted || generation != _searchGeneration;
    setState(() {
      _searchLoading = true;
      _searchError = null;
    });
    try {
      final snapshot = await _catalog.open(refresh: refresh);
      if (cancelled()) return;
      setState(() => _searchSnapshot = snapshot);
      await snapshot.complete(onPage: _onChanged, cancelled: cancelled);
      if (!cancelled()) setState(() => _searchLoading = false);
    } catch (error, stackTrace) {
      debugPrint('Failed to load market for search: $error\n$stackTrace');
      if (cancelled()) return;
      setState(() {
        _searchError = error.toString();
        _searchLoading = false;
      });
    }
  }

  void _syncOfficial() {
    final snapshot = _controller.snapshot;
    if (snapshot == null) {
      return;
    }
    for (final candidate in snapshot.bundledAvailable) {
      final known = _official.any(
        (item) => item.kind == candidate.kind && item.id == candidate.id,
      );
      if (!known) {
        _official.add(candidate);
        final key = ExtensionCatalogController.candidateKey(candidate);
        _officialPresentation[key] = (
          installed:
              _controller.findCandidate(candidate.kind, candidate.id) == null &&
              _controller.findEntry(candidate.kind, candidate.id) != null,
          busy: _controller.isBusy(key),
        );
      }
    }
  }

  @override
  Widget build(BuildContext context) {
    _syncOfficial();
    final motion = ExtensionMotion.of(context);
    final query = widget.query.trim();
    final kind = _kind;
    final Widget body;
    final String bodyKey;
    if (query.isNotEmpty) {
      body = _buildSearch(context, query);
      bodyKey = 'search';
    } else if (kind != null) {
      body = StoreMarketListing(
        clients: _clients,
        sort: _kindFilters.sort,
        timeRange: _kindFilters.timeRange,
        categoryId: _kindFilters.categoryId,
        v2Only: _kindFilters.v2Only,
        platform: _kindFilters.platform,
        type: kind.marketType,
      );
      bodyKey = 'kind:${kind.id}';
    } else {
      body = _buildHome(context);
      bodyKey = 'home';
    }
    return Column(
      children: <Widget>[
        _buildFilterBar(context, searching: query.isNotEmpty),
        Expanded(
          // Only the incoming view is shown; it rises in without a cross-fade,
          // so glass cards never fade.
          child: AnimatedSwitcher(
            duration: motion.emphasized,
            switchInCurve: ExtensionMotion.enter,
            layoutBuilder: (current, previous) =>
                current ?? const SizedBox.shrink(),
            transitionBuilder: (child, animation) => SlideTransition(
              position: Tween<Offset>(
                begin: const Offset(0, 0.02),
                end: Offset.zero,
              ).animate(animation),
              child: child,
            ),
            child: KeyedSubtree(key: ValueKey<String>(bodyKey), child: body),
          ),
        ),
      ],
    );
  }

  /// Keeps action labels only when the filter row has room for the tabs.
  Widget _buildFilterBar(BuildContext context, {required bool searching}) {
    final kind = searching ? _searchKind : _kind;

    /// Keeps browsing filters independent of new, market-wide searches.
    void selectKind(StoreKind? value) => setState(() {
      if (searching) {
        _searchKind = value;
        if (value != null && !marketTypeHasApi(value.marketType)) {
          _searchV2Only = false;
          _searchPlatform = '';
        }
      } else {
        _kind = value;
        if (value != null &&
            !marketTypeHasApi(value.marketType) &&
            (_kindFilters.v2Only || _kindFilters.platform.isNotEmpty)) {
          _kindFilters = MarketFilters(
            sort: _kindFilters.sort,
            timeRange: _kindFilters.timeRange,
            categoryId: _kindFilters.categoryId,
          );
        }
      }
    });
    return LayoutBuilder(
      builder: (context, constraints) {
        final padding = storeSliverPadding(
          constraints.maxWidth,
          gutter: constraints.maxWidth < 600 ? 16 : 24,
        );
        final showSort = kind != null && !searching;
        final compactActions =
            showSort &&
            constraints.maxWidth - padding.horizontal <
                600 * storeTextScale(context);
        return Padding(
          padding: EdgeInsets.fromLTRB(padding.left, 8, padding.right, 8),
          child: Row(
            children: <Widget>[
              Expanded(
                child: SingleChildScrollView(
                  scrollDirection: Axis.horizontal,
                  child: Row(
                    children: <Widget>[
                      StoreFilterChip(
                        label: searching
                            ? context.l10n.messageLocatorAll
                            : context.l10n.uiMarketPaneLabel,
                        icon: searching
                            ? Icons.apps_rounded
                            : Icons.local_fire_department_outlined,
                        selected: kind == null,
                        onSelected: () => selectKind(null),
                      ),
                      if (searching &&
                          (kind == null ||
                              marketTypeHasApi(kind.marketType))) ...[
                        const SizedBox(width: 8),
                        MarketPlatformMenu(
                          platform: _searchPlatform,
                          onChanged: (platform) =>
                              setState(() => _searchPlatform = platform),
                        ),
                        const SizedBox(width: 8),
                        StoreFilterChip(
                          label: 'API v2',
                          selected: _searchV2Only,
                          onSelected: () =>
                              setState(() => _searchV2Only = !_searchV2Only),
                        ),
                      ],
                      for (final option in StoreKind.values) ...<Widget>[
                        const SizedBox(width: 8),
                        StoreFilterChip(
                          label: option.label,
                          icon: option.icon,
                          selected: identical(kind, option),
                          onSelected: () => selectKind(option),
                        ),
                      ],
                    ],
                  ),
                ),
              ),
              if (showSort)
                MarketSortMenu(
                  clients: _clients,
                  type: kind.marketType,
                  categories: _categories.isEmpty ? null : _categories,
                  filters: _kindFilters,
                  compact: compactActions,
                  onChanged: (filters) =>
                      setState(() => _kindFilters = filters),
                ),
              const SizedBox(width: 4),
              _CreatorEntry(account: _account, compact: compactActions),
            ],
          ),
        );
      },
    );
  }

  // --------------------------------------------------------------------- home

  Widget _buildHome(BuildContext context) {
    return RefreshIndicator(
      onRefresh: () async {
        await Future.wait<void>(<Future<void>>[
          _installState.refresh(),
          _controller.refresh(),
          _loadHome(refresh: true),
        ]);
      },
      child: LayoutBuilder(
        builder: (context, constraints) {
          final width = constraints.maxWidth;
          final padding = storeSliverPadding(
            width,
            gutter: width < 600 ? 16 : 24,
          );
          final contentWidth = width - padding.horizontal;
          return CustomScrollView(
            physics: const AlwaysScrollableScrollPhysics(),
            slivers: <Widget>[
              if (_recommendations.isNotEmpty)
                SliverToBoxAdapter(
                  child: _FeaturedCarousel(
                    entries: _recommendations,
                    itemBuilder: (context, entry) => StoreFeaturedBanner(
                      entry: entry,
                      installState: _installState,
                    ),
                  ),
                ),
              if (_official.isNotEmpty)
                _section(
                  padding: padding,
                  title: context.l10n.uiMarketPaneTitle,
                  subtitle: context.l10n.uiMarketPaneSubtitle,
                  onSeeAll: openOfficialExtensions,
                  child: _rowShelf<core_proxy.ExtensionCatalogCandidate>(
                    items: _official,
                    contentWidth: contentWidth,
                    rowBuilder: (candidate, index) => _candidateRow(candidate),
                  ),
                ),
              if (_homeLoading)
                SliverPadding(
                  padding: padding.copyWith(top: 24),
                  sliver: const SliverToBoxAdapter(child: _HomeSkeleton()),
                )
              else if (_homeError != null)
                SliverPadding(
                  padding: padding.copyWith(top: 24),
                  sliver: SliverToBoxAdapter(
                    child: StoreNoticeCard(
                      icon: Icons.cloud_off_rounded,
                      tone: StoreNoticeTone.error,
                      title: context.l10n.uiMarketPaneTitle2,
                      message: _homeError,
                      action: TextButton(
                        onPressed: _loadHome,
                        child: Text(context.l10n.retry),
                      ),
                    ),
                  ),
                )
              else ...<Widget>[
                if (_recent.isNotEmpty)
                  _section(
                    padding: padding,
                    title: context.l10n.marketSortUpdated,
                    subtitle: context.l10n.uiMarketPaneSubtitle2,
                    onSeeAll: () => openMarketBrowse(
                      heading: context.l10n.marketSortUpdated,
                    ),
                    child: _cardShelf(_recent),
                  ),
                if (_popular.isNotEmpty)
                  _section(
                    padding: padding,
                    title: context.l10n.uiMarketPaneTitle3,
                    onSeeAll: () => openMarketBrowse(
                      heading: context.l10n.uiMarketPaneTitle3,
                      sort: MarketSortOption.downloads,
                    ),
                    child: _rowShelf<core_proxy.MarketEntrySummary>(
                      items: _popular,
                      contentWidth: contentWidth,
                      rowBuilder: (entry, index) => StoreMarketRow(
                        entry: entry,
                        installState: _installState,
                        rank: index + 1,
                      ),
                    ),
                  ),
                if (_loved.isNotEmpty)
                  _section(
                    padding: padding,
                    title: context.l10n.uiMarketPaneTitle4,
                    subtitle: context.l10n.uiMarketPaneSubtitle3,
                    onSeeAll: () => openMarketBrowse(
                      heading: context.l10n.uiMarketPaneTitle4,
                      sort: MarketSortOption.likes,
                    ),
                    child: _cardShelf(_loved),
                  ),
                if (_categories.isNotEmpty)
                  _section(
                    padding: padding,
                    title: context.l10n.uiMarketPaneTitle5,
                    child: _CategoryGrid(
                      categories: _categories,
                      onTap: (category) => openMarketBrowse(
                        heading: marketCategoryText(
                          category,
                          context.l10n,
                        ).name,
                        categoryId: category.id,
                      ),
                    ),
                  ),
              ],
              const SliverToBoxAdapter(child: SizedBox(height: 48)),
            ],
          );
        },
      ),
    );
  }

  Widget _section({
    required EdgeInsets padding,
    required String title,
    String? subtitle,
    VoidCallback? onSeeAll,
    required Widget child,
  }) {
    return SliverPadding(
      padding: EdgeInsets.fromLTRB(padding.left, 24, padding.right, 0),
      sliver: SliverToBoxAdapter(
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: <Widget>[
            StoreSectionHeader(
              title: title,
              subtitle: subtitle,
              trailing: onSeeAll == null
                  ? null
                  : StoreSeeAllButton(onPressed: onSeeAll),
            ),
            child,
          ],
        ),
      ),
    );
  }

  Widget _cardShelf(List<core_proxy.MarketEntrySummary> entries) {
    return StoreShelf(
      itemCount: entries.length,
      itemWidth: 228,
      height: _cardHeight * storeTextScale(context) + 16,
      itemBuilder: (context, index) =>
          StoreMarketCard(entry: entries[index], installState: _installState),
    );
  }

  /// Shelf of three-row columns that page sideways.
  Widget _rowShelf<T>({
    required List<T> items,
    required double contentWidth,
    required Widget Function(T item, int index) rowBuilder,
  }) {
    const rows = 3;
    final columns = (items.length + rows - 1) ~/ rows;
    final columnWidth = contentWidth < 720 ? contentWidth * 0.88 : 380.0;
    final rowHeight = _rowHeight * storeTextScale(context);
    return StoreShelf(
      itemCount: columns,
      itemWidth: columnWidth,
      height: rows * rowHeight + 16,
      itemBuilder: (context, column) => Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: <Widget>[
          for (var row = 0; row < rows; row += 1)
            if (column * rows + row < items.length)
              SizedBox(
                height: rowHeight,
                child: rowBuilder(
                  items[column * rows + row],
                  column * rows + row,
                ),
              ),
        ],
      ),
    );
  }

  Widget _candidateRow(core_proxy.ExtensionCatalogCandidate candidate) {
    return StoreOfficialExtensionRow(
      candidate: candidate,
      controller: _controller,
    );
  }

  // ------------------------------------------------------------------- search

  /// Applies local filters and relevance ranking to every currently available page.
  Widget _buildSearch(BuildContext context, String query) {
    final kind = _searchKind;
    final search = MarketSearch(query);
    final filters = MarketFilters(
      v2Only: _searchV2Only,
      platform: _searchPlatform,
    );
    final now = DateTime.now();

    /// Matches both catalog and marketplace names for the selected type.
    bool kindMatches(String value) =>
        kind == null || identical(StoreKind.of(value), kind);
    final official = search.official(
      _official.where(
        (candidate) =>
            kindMatches(candidate.kind) && filters.matchesCandidate(candidate),
      ),
    );
    final entries =
        _searchSnapshot?.entries ?? const <core_proxy.MarketEntrySummary>[];
    final market = search.market(
      entries.where(
        (entry) => kindMatches(entry.type) && filters.matches(entry, now),
      ),
    );
    return LayoutBuilder(
      builder: (context, constraints) {
        final padding = storeSliverPadding(
          constraints.maxWidth,
          gutter: constraints.maxWidth < 600 ? 12 : 24,
        );
        final grid = SliverGridDelegateWithMaxCrossAxisExtent(
          maxCrossAxisExtent: 520,
          mainAxisExtent: 88 * storeTextScale(context),
          crossAxisSpacing: 16,
          mainAxisSpacing: 4,
        );
        return RefreshIndicator(
          onRefresh: () => _loadAllEntries(refresh: true),
          child: CustomScrollView(
            key: ValueKey((query, kind, filters)),
            physics: const AlwaysScrollableScrollPhysics(),
            slivers: <Widget>[
              if (official.isNotEmpty) ...<Widget>[
                _searchHeader(
                  padding,
                  context.l10n.uiMarketPaneTitle,
                  official.length,
                ),
                SliverPadding(
                  padding: EdgeInsets.fromLTRB(
                    padding.left,
                    0,
                    padding.right,
                    0,
                  ),
                  sliver: SliverGrid(
                    gridDelegate: grid,
                    delegate: SliverChildBuilderDelegate(
                      (context, index) => _candidateRow(official[index]),
                      childCount: official.length,
                    ),
                  ),
                ),
              ],
              _searchHeader(
                padding,
                context.l10n.uiStoreCardsChildren,
                _searchLoading || _searchError != null ? null : market.length,
              ),
              if (_searchLoading && market.isNotEmpty)
                SliverPadding(
                  padding: EdgeInsets.symmetric(horizontal: padding.left),
                  sliver: const SliverToBoxAdapter(
                    child: LinearProgressIndicator(),
                  ),
                ),
              if (_searchLoading && market.isEmpty)
                SliverPadding(
                  padding: EdgeInsets.fromLTRB(
                    padding.left,
                    0,
                    padding.right,
                    0,
                  ),
                  sliver: const SliverToBoxAdapter(
                    child: StoreListSkeleton(rows: 4),
                  ),
                )
              else if (_searchError != null)
                SliverPadding(
                  padding: EdgeInsets.fromLTRB(
                    padding.left,
                    0,
                    padding.right,
                    0,
                  ),
                  sliver: SliverToBoxAdapter(
                    child: StoreNoticeCard(
                      icon: Icons.cloud_off_rounded,
                      tone: StoreNoticeTone.error,
                      title: context.l10n.uiMarketPaneTitle2,
                      message: _searchError,
                      action: TextButton(
                        onPressed: _loadAllEntries,
                        child: Text(context.l10n.retry),
                      ),
                    ),
                  ),
                )
              else if (market.isEmpty && !_searchLoading)
                SliverPadding(
                  padding: EdgeInsets.fromLTRB(
                    padding.left,
                    8,
                    padding.right,
                    0,
                  ),
                  sliver: SliverToBoxAdapter(
                    child: Text(
                      context.l10n.uiMarketPaneChild(
                        (widget.query.trim()).toString(),
                      ),
                      style: Theme.of(context).textTheme.bodyMedium?.copyWith(
                        color: Theme.of(context).colorScheme.onSurfaceVariant,
                      ),
                    ),
                  ),
                ),
              if (market.isNotEmpty)
                SliverPadding(
                  padding: EdgeInsets.fromLTRB(
                    padding.left,
                    0,
                    padding.right,
                    0,
                  ),
                  sliver: SliverGrid(
                    gridDelegate: grid,
                    delegate: SliverChildBuilderDelegate(
                      (context, index) => StoreMarketRow(
                        entry: market[index],
                        installState: _installState,
                      ),
                      childCount: market.length,
                    ),
                  ),
                ),
              const SliverToBoxAdapter(child: SizedBox(height: 48)),
            ],
          ),
        );
      },
    );
  }

  Widget _searchHeader(EdgeInsets padding, String title, int? count) {
    return SliverPadding(
      padding: EdgeInsets.fromLTRB(padding.left + 10, 16, padding.right, 6),
      sliver: SliverToBoxAdapter(
        child: Text(
          count == null ? title : '$title · $count',
          style: SettingsControlStyles.sectionTitleTextStyle(context),
        ),
      ),
    );
  }
}

/// Auto-advancing banner carousel; neighbours shrink beside the centred one.
class _FeaturedCarousel extends StatefulWidget {
  const _FeaturedCarousel({required this.entries, required this.itemBuilder});

  final List<core_proxy.MarketEntrySummary> entries;
  final Widget Function(
    BuildContext context,
    core_proxy.MarketEntrySummary entry,
  )
  itemBuilder;

  @override
  State<_FeaturedCarousel> createState() => _FeaturedCarouselState();
}

class _FeaturedCarouselState extends State<_FeaturedCarousel> {
  PageController? _controller;
  double _fraction = 0;
  int _page = 0;
  bool _hovered = false;
  Timer? _timer;

  @override
  void initState() {
    super.initState();
    _timer = Timer.periodic(const Duration(seconds: 6), (_) => _advance());
  }

  @override
  void dispose() {
    _timer?.cancel();
    _controller?.dispose();
    super.dispose();
  }

  void _advance() {
    final controller = _controller;
    if (!mounted ||
        _hovered ||
        controller == null ||
        !controller.hasClients ||
        widget.entries.length < 2 ||
        !TickerMode.getValuesNotifier(context).value.enabled ||
        !ExtensionMotion.of(context).ambient) {
      return;
    }
    controller.animateToPage(
      (_page + 1) % widget.entries.length,
      duration: const Duration(milliseconds: 650),
      curve: Curves.easeInOutCubic,
    );
  }

  PageController _controllerFor(double fraction) {
    final current = _controller;
    if (current != null && fraction == _fraction) {
      return current;
    }
    if (current != null) {
      WidgetsBinding.instance.addPostFrameCallback((_) => current.dispose());
    }
    _fraction = fraction;
    return _controller = PageController(
      viewportFraction: fraction,
      initialPage: _page,
    );
  }

  @override
  Widget build(BuildContext context) {
    final colorScheme = Theme.of(context).colorScheme;
    final motion = ExtensionMotion.of(context);
    return LayoutBuilder(
      builder: (context, constraints) {
        final width = constraints.maxWidth;
        final bannerWidth = math.min(width * 0.92, 820.0);
        final fraction = (bannerWidth / width).clamp(0.3, 1.0);
        final controller = _controllerFor(fraction);
        final height = (width < 600 ? 216.0 : 232.0) * storeTextScale(context);
        return MouseRegion(
          onEnter: (_) => _hovered = true,
          onExit: (_) => _hovered = false,
          child: Column(
            children: <Widget>[
              SizedBox(
                height: height,
                child: ScrollConfiguration(
                  behavior: ScrollConfiguration.of(context).copyWith(
                    scrollbars: false,
                    dragDevices: <PointerDeviceKind>{
                      PointerDeviceKind.touch,
                      PointerDeviceKind.mouse,
                      PointerDeviceKind.trackpad,
                      PointerDeviceKind.stylus,
                    },
                  ),
                  child: PageView.builder(
                    key: ValueKey<double>(fraction),
                    controller: controller,
                    itemCount: widget.entries.length,
                    onPageChanged: (page) => setState(() => _page = page),
                    itemBuilder: (context, index) => AnimatedBuilder(
                      animation: controller,
                      child: Padding(
                        padding: const EdgeInsets.fromLTRB(6, 8, 6, 14),
                        child: widget.itemBuilder(
                          context,
                          widget.entries[index],
                        ),
                      ),
                      builder: (context, child) {
                        final page =
                            controller.hasClients &&
                                controller.position.haveDimensions
                            ? controller.page!
                            : _page.toDouble();
                        final distance = (page - index).abs().clamp(0.0, 1.0);
                        return Transform.scale(
                          scale: 1 - distance * 0.06,
                          child: Opacity(
                            opacity: 1 - distance * 0.35,
                            child: child,
                          ),
                        );
                      },
                    ),
                  ),
                ),
              ),
              if (widget.entries.length > 1)
                Row(
                  mainAxisAlignment: MainAxisAlignment.center,
                  children: <Widget>[
                    for (
                      var index = 0;
                      index < widget.entries.length;
                      index += 1
                    )
                      AnimatedContainer(
                        duration: motion.standard,
                        curve: ExtensionMotion.enter,
                        margin: const EdgeInsets.symmetric(horizontal: 3),
                        width: index == _page ? 20 : 6,
                        height: 6,
                        decoration: BoxDecoration(
                          color: index == _page
                              ? colorScheme.primary
                              : colorScheme.onSurfaceVariant.withValues(
                                  alpha: 0.3,
                                ),
                          borderRadius: BorderRadius.circular(3),
                        ),
                      ),
                  ],
                ),
            ],
          ),
        );
      },
    );
  }
}

/// Shares each row's available width, including an incomplete final row.
class _CategoryGrid extends StatelessWidget {
  const _CategoryGrid({required this.categories, required this.onTap});

  final List<core_proxy.MarketCategoryInfo> categories;
  final ValueChanged<core_proxy.MarketCategoryInfo> onTap;

  @override
  Widget build(BuildContext context) {
    if (categories.isEmpty) return const SizedBox.shrink();
    final textScale = storeTextScale(context);
    return LayoutBuilder(
      builder: (context, constraints) {
        const spacing = 10.0;
        final columns = math.min(
          categories.length,
          math.max(1, (constraints.maxWidth / (176 * textScale)).round()),
        );
        return Column(
          children: <Widget>[
            for (var start = 0; start < categories.length; start += columns)
              Padding(
                padding: EdgeInsets.only(top: start == 0 ? 0 : spacing),
                child: Row(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: <Widget>[
                    for (
                      var index = start;
                      index < math.min(start + columns, categories.length);
                      index++
                    ) ...<Widget>[
                      if (index > start) const SizedBox(width: spacing),
                      Expanded(
                        child: _CategoryTile(
                          category: categories[index],
                          onTap: () => onTap(categories[index]),
                        ),
                      ),
                    ],
                  ],
                ),
              ),
          ],
        );
      },
    );
  }
}

/// Category in its own tonal colors, its first character as quiet artwork.
class _CategoryTile extends StatelessWidget {
  const _CategoryTile({required this.category, required this.onTap});

  final core_proxy.MarketCategoryInfo category;
  final VoidCallback onTap;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final dark = theme.brightness == Brightness.dark;
    final palette = ExtensionAvatarPalette.of(
      context,
      'category:${category.id}',
    );
    final ink = palette.onContainer;
    final text = marketCategoryText(category, context.l10n);
    final description = text.description;
    return ConstrainedBox(
      constraints: BoxConstraints(minHeight: 80 * storeTextScale(context)),
      child: DecoratedBox(
        decoration: BoxDecoration(
          borderRadius: storeCardRadius,
          border: Border.all(color: ink.withValues(alpha: dark ? 0.12 : 0.08)),
          gradient: LinearGradient(
            begin: Alignment.topLeft,
            end: Alignment.bottomRight,
            colors: <Color>[
              Color.lerp(palette.container, Colors.white, dark ? 0.05 : 0.3)!,
              palette.container,
            ],
          ),
        ),
        child: ClipRRect(
          borderRadius: storeCardRadius,
          child: Material(
            type: MaterialType.transparency,
            child: InkWell(
              onTap: onTap,
              child: Stack(
                children: <Widget>[
                  Positioned(
                    right: -6,
                    bottom: -24,
                    child: Text(
                      extensionMonogram(text.name),
                      maxLines: 1,
                      softWrap: false,
                      textScaler: TextScaler.noScaling,
                      style: TextStyle(
                        fontSize: 72,
                        height: 1,
                        fontWeight: OperitFontWeight.bold,
                        color: ink.withValues(alpha: 0.08),
                      ),
                    ),
                  ),
                  Padding(
                    padding: const EdgeInsets.all(12),
                    child: Column(
                      mainAxisSize: MainAxisSize.min,
                      crossAxisAlignment: CrossAxisAlignment.start,
                      children: <Widget>[
                        Text(
                          text.name,
                          maxLines: 1,
                          overflow: TextOverflow.ellipsis,
                          style: theme.textTheme.titleSmall?.copyWith(
                            color: ink,
                            fontWeight: OperitFontWeight.bold,
                          ),
                        ),
                        if (description.isNotEmpty) ...<Widget>[
                          const SizedBox(height: 4),
                          Text(
                            description,
                            maxLines: 2,
                            overflow: TextOverflow.ellipsis,
                            style: theme.textTheme.labelSmall?.copyWith(
                              color: ink.withValues(alpha: 0.75),
                            ),
                          ),
                        ],
                      ],
                    ),
                  ),
                ],
              ),
            ),
          ),
        ),
      ),
    );
  }
}

class _HomeSkeleton extends StatelessWidget {
  const _HomeSkeleton();

  @override
  Widget build(BuildContext context) {
    return StoreShimmer(
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: <Widget>[
          for (var section = 0; section < 2; section += 1) ...<Widget>[
            const StoreSkeletonBox(width: 140, height: 18),
            const SizedBox(height: 14),
            Row(
              children: <Widget>[
                for (var card = 0; card < 3; card += 1) ...<Widget>[
                  if (card > 0) const SizedBox(width: 12),
                  const Expanded(
                    child: StoreSkeletonBox(height: 188, radius: 12),
                  ),
                ],
              ],
            ),
            const SizedBox(height: 28),
          ],
        ],
      ),
    );
  }
}

/// Way into the creator center; wears the signed-in GitHub profile picture.
class _CreatorEntry extends StatelessWidget {
  const _CreatorEntry({required this.account, required this.compact});

  final GitHubAccountState account;
  final bool compact;

  /// Keeps the account avatar and accessible label in either presentation.
  @override
  Widget build(BuildContext context) {
    final user = account.user;
    final icon = user != null
        ? StoreAvatar(name: user.login, url: user.avatarUrl, radius: 10)
        : const Icon(Icons.badge_outlined, size: 18);
    if (compact) {
      return IconButton(
        tooltip: context.l10n.uiMarketPaneTooltip,
        onPressed: openMarketCreator,
        color: Theme.of(context).colorScheme.primary,
        icon: icon,
      );
    }
    return TextButton(
      onPressed: openMarketCreator,
      style: SettingsControlStyles.sectionTextButton(),
      child: Row(
        mainAxisSize: MainAxisSize.min,
        children: <Widget>[
          icon,
          const SizedBox(width: 6),
          Text(context.l10n.uiMarketPaneTooltip),
        ],
      ),
    );
  }
}
