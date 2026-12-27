// ignore_for_file: file_names

import 'package:pub_semver/pub_semver.dart';

import '../../../../core/proxy/generated/CoreProxyClients.g.dart';
import 'package:operit2/l10n/AppLocalization.dart';
import '../../../../core/proxy/generated/CoreProxyModels.g.dart';
import 'ArtifactMarketSupport.dart';
import 'MarketStatsSupport.dart';

export 'MarketStatsSupport.dart';

enum MarketTimeRange { week, month, all }

/// Only scripts and ToolPkg packages declare a host API contract.
bool marketTypeHasApi(String type) =>
    const {'script', 'package', 'toolpkg'}.contains(type);

/// Only the current artifact's declared API determines its badge and filter.
String? marketV2ApiVersion(MarketEntrySummary entry) =>
    artifactV2ApiVersion(entry.type, entry.latestVersion?.apiVersion);

/// Uses the same host API contract for bundled and published artifacts.
String? artifactV2ApiVersion(String type, String? apiVersion) {
  if (!marketTypeHasApi(type)) return null;
  final value = apiVersion?.trim();
  if (value == null || value.isEmpty) return null;
  try {
    return Version.parse(value).major == 2 ? value : null;
  } on FormatException {
    return null;
  }
}

/// The empty choice includes legacy versions. All requires all seven declared hosts.
Map<String, String> marketPlatformChoices(AppLocalizations l10n) => {
  '': l10n.marketAnyPlatform,
  'all': l10n.marketAllPlatforms,
  ...marketPlatformLabels,
};

/// Tests platform membership against the declaration of this release only.
bool marketPlatformMatches(String platform, List<String>? supported) {
  if (platform.isEmpty) return true;
  if (supported == null) return false;
  if (platform == 'all') {
    return marketPlatformLabels.keys.every(supported.contains);
  }
  return supported.contains(platform);
}

/// Returns the localized publication period.
String marketTimeRangeLabel(MarketTimeRange range, AppLocalizations l10n) =>
    switch (range) {
      MarketTimeRange.week => l10n.marketRangeWeek,
      MarketTimeRange.month => l10n.marketRangeMonth,
      MarketTimeRange.all => l10n.marketRangeAll,
    };

/// Returns the localized ranking label.
String marketSortLabel(MarketSortOption sort, AppLocalizations l10n) =>
    switch (sort) {
      MarketSortOption.updated => l10n.marketSortUpdated,
      MarketSortOption.downloads => l10n.marketSortDownloads,
      MarketSortOption.likes => l10n.marketSortLikes,
    };

String marketSortId(MarketSortOption sort) => switch (sort) {
  MarketSortOption.updated => 'updated',
  MarketSortOption.downloads => 'downloads',
  MarketSortOption.likes => 'likes',
};

/// Immutable query shared by the filter panel, search and paginated lists.
class MarketFilters {
  const MarketFilters({
    this.sort = MarketSortOption.updated,
    this.timeRange = MarketTimeRange.all,
    this.categoryId,
    this.v2Only = false,
    this.platform = '',
  });

  factory MarketFilters.forSort(
    MarketSortOption sort, {
    String? categoryId,
    bool v2Only = false,
    String platform = '',
  }) => MarketFilters(
    sort: sort,
    v2Only: v2Only,
    platform: platform,
    timeRange: sort == MarketSortOption.updated
        ? MarketTimeRange.all
        : MarketTimeRange.month,
    categoryId: categoryId,
  );

  final MarketSortOption sort;
  final MarketTimeRange timeRange;
  final String? categoryId;
  final bool v2Only;
  final String platform;

  /// Selecting a different ranking starts with its useful default period.
  MarketFilters withSort(MarketSortOption value) => value == sort
      ? this
      : MarketFilters.forSort(
          value,
          categoryId: categoryId,
          v2Only: v2Only,
          platform: platform,
        );

  /// Applies the artifact filters to local candidates without network access.
  bool matchesCandidate(ExtensionCatalogCandidate candidate) =>
      (!v2Only ||
          artifactV2ApiVersion(candidate.kind, candidate.apiVersion) != null) &&
      marketPlatformMatches(platform, candidate.supportedPlatforms);

  /// Checks the latest release before applying publication and category filters.
  bool matches(MarketEntrySummary entry, DateTime now) {
    if (categoryId != null && entry.categoryId != categoryId) return false;
    if (v2Only && marketV2ApiVersion(entry) == null) return false;
    if (platform.isNotEmpty &&
        (!marketTypeHasApi(entry.type) ||
            !marketPlatformMatches(
              platform,
              entry.latestVersion?.supportedPlatforms,
            ))) {
      return false;
    }
    if (timeRange == MarketTimeRange.all) return true;
    // Rankings use the first publication, so updates cannot re-enter old
    // cumulative leaders into a recent-content ranking. Never fall back to an
    // update or latest-version timestamp for entries missing publication data.
    final date = sort == MarketSortOption.updated
        ? DateTime.tryParse(entry.updatedAt)
        : DateTime.tryParse(entry.publishedAt ?? '') ??
              DateTime.tryParse(entry.createdAt);
    if (date == null || date.isAfter(now)) return false;
    final cutoff = now.subtract(
      Duration(days: timeRange == MarketTimeRange.week ? 7 : 30),
    );
    return !date.isBefore(cutoff);
  }

  @override
  bool operator ==(Object other) =>
      other is MarketFilters &&
      sort == other.sort &&
      timeRange == other.timeRange &&
      v2Only == other.v2Only &&
      platform == other.platform &&
      categoryId == other.categoryId;

  @override
  int get hashCode =>
      Object.hash(sort, timeRange, categoryId, v2Only, platform);
}

int marketPageCount(MarketListPage page) => page.pageSize <= 0
    ? page.page
    : ((page.total + page.pageSize - 1) ~/ page.pageSize).clamp(1, 1 << 31);

/// Scans every page in ranking order for filters not supported by static feeds.
Future<List<MarketEntrySummary>> loadFilteredMarketEntries(
  Future<MarketListPage> Function(int) readPage, {
  required MarketFilters filters,
  DateTime? now,
  bool Function()? isCancelled,
}) async {
  final snapshot = now ?? DateTime.now();
  final entries = <String, MarketEntrySummary>{};
  var pageCount = 1;
  for (var page = 1; page <= pageCount; page++) {
    if (isCancelled?.call() ?? false) return const [];
    final result = await readPage(page);
    pageCount = marketPageCount(result);
    for (final entry in result.items) {
      if (filters.matches(entry, snapshot)) entries[entry.id] = entry;
    }
  }
  return entries.values.toList(growable: false);
}

Future<MarketListPage> loadMarketPage(
  GeneratedApplicationMarketStatsApiServiceCoreProxy market, {
  required MarketFilters filters,
  String? type,
  required int page,
}) {
  final categoryId = filters.categoryId;
  final sort = marketSortId(filters.sort);
  if (type != null && categoryId != null) {
    return market.getTypeCategoryPage(
      type: type,
      categoryId: categoryId,
      sort: sort,
      page: page,
    );
  }
  if (type != null) {
    return market.getTypePage(type: type, sort: sort, page: page);
  }
  if (categoryId != null) {
    return market.getCategoryPage(
      categoryId: categoryId,
      sort: sort,
      page: page,
    );
  }
  return market.getListPage(sort: sort, page: page);
}
