// ignore_for_file: file_names

import '../../../../core/proxy/generated/CoreProxyModels.g.dart';

final _fullWidthAscii = RegExp(r'[！-～]');
final _separators = RegExp(r'[^\p{L}\p{N}\p{M}]+', unicode: true);
final _whitespace = RegExp(r'\s+', unicode: true);

/// Folds display names, GitHub logins and dotted or hyphenated package IDs alike.
String _key(String text) => text
    .replaceAllMapped(
      _fullWidthAscii,
      (match) => String.fromCharCode(match[0]!.codeUnitAt(0) - 0xfee0),
    )
    .toLowerCase()
    .replaceAll(_separators, '');

/// Indexes each immutable summary once, without retaining obsolete catalog pages.
class _Fields {
  /// Keeps identities separate so a match cannot straddle two unrelated fields.
  _Fields(
    String title,
    Iterable<String?> ids,
    Iterable<String?> creators,
    String description,
  ) : names = {_key(title), ...ids.nonNulls.map(_key)}..remove(''),
      authors = creators.nonNulls.map(_key).toSet()..remove(''),
      summary = _key(description);

  final Set<String> names;
  final Set<String> authors;
  final String summary;
  static final _index = Expando<_Fields>();

  /// Includes the original author even when a different person published an update.
  static _Fields market(MarketEntrySummary entry) => _index[entry] ??= _Fields(
    entry.title,
    [
      entry.id,
      entry.artifact?.projectId,
      entry.artifact?.runtimePackageId,
      entry.latestVersion?.projectId,
      entry.latestVersion?.runtimePackageId,
      for (final version in entry.versions) version.runtimePackageId,
    ],
    [
      entry.author?.login,
      entry.publisher?.login,
      entry.latestVersion?.publisher?.login,
      for (final contributor in entry.contributors) contributor.login,
      for (final version in entry.versions) version.publisher?.login,
    ],
    entry.description,
  );

  /// Applies the same matching rules to bundled extensions.
  static _Fields official(ExtensionCatalogCandidate entry) => _index[entry] ??=
      _Fields(entry.displayName, [entry.id], entry.authors, entry.description);

  /// Scores identities above incidental mentions in long descriptions.
  int score(String term) {
    if (names.contains(term)) return 7;
    if (authors.contains(term)) return 6;
    var weight = 0;
    for (final name in names) {
      final position = name.indexOf(term);
      if (position == 0) return 5;
      if (position > 0) weight = 4;
    }
    if (weight != 0) return weight;
    for (final author in authors) {
      final position = author.indexOf(term);
      if (position == 0) return 3;
      if (position > 0) weight = 2;
    }
    if (weight != 0) return weight;
    return summary.contains(term) ? 1 : 0;
  }
}

/// A committed query; all words must match, but may match different fields.
class MarketSearch {
  /// Ignores empty terms introduced by whitespace and punctuation.
  MarketSearch(String query)
    : _terms = query
          .split(_whitespace)
          .map(_key)
          .where((term) => term.isNotEmpty)
          .toList();

  final List<String> _terms;

  /// Ranks community entries without using network completion order as a tie-break.
  List<MarketEntrySummary> market(Iterable<MarketEntrySummary> entries) =>
      _rank(entries, _Fields.market);

  /// Ranks local extensions within their existing section.
  List<ExtensionCatalogCandidate> official(
    Iterable<ExtensionCatalogCandidate> entries,
  ) => _rank(entries, _Fields.official);

  /// Preserves the feed order on ties and rewards contiguous multi-word names.
  List<T> _rank<T>(Iterable<T> entries, _Fields Function(T) fieldsFor) {
    if (_terms.isEmpty) return [];
    final phrase = _terms.join();
    final hits = <({T entry, int score, int order})>[];
    for (final entry in entries) {
      final fields = fieldsFor(entry);
      var score = 0;
      for (final term in _terms) {
        final weight = fields.score(term);
        if (weight == 0) {
          score = 0;
          break;
        }
        score += weight;
      }
      if (score == 0) continue;
      if (_terms.length > 1) score += fields.score(phrase) * _terms.length;
      hits.add((entry: entry, score: score, order: hits.length));
    }
    hits.sort(
      (left, right) => left.score == right.score
          ? left.order.compareTo(right.order)
          : right.score.compareTo(left.score),
    );
    return [for (final hit in hits) hit.entry];
  }
}
