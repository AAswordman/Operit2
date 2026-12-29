// ignore_for_file: file_names

import '../../../core/proxy/generated/CoreProxyModels.g.dart';

/// A missing observation stays null. In particular, request record columns
/// contain zero placeholders for fields absent from the provider payload.
class MossUsageCounts {
  const MossUsageCounts({this.input, this.cached, this.uncached, this.output});

  factory MossUsageCounts.request(ProviderUsageSnapshot? usage) {
    return MossUsageCounts(
      input: usage?.totalInputTokens,
      cached: usage?.cachedInputTokens,
      uncached: usage?.uncachedInputTokens,
      output: usage?.outputTokens,
    );
  }

  /// ChatMessage has no presence bits. A zero cannot prove a measured zero.
  /// Here "uncached" means input minus hits, including any cache writes.
  factory MossUsageCounts.turn(ChatMessage message) {
    final input = message.inputTokens;
    final cached = message.cachedInputTokens;
    final splitKnown = cached > 0 && cached <= input;
    return MossUsageCounts(
      input: input > 0 ? input : null,
      cached: splitKnown ? cached : null,
      uncached: splitKnown ? input - cached : null,
      output: message.outputTokens > 0 ? message.outputTokens : null,
    );
  }

  final int? input;
  final int? cached;
  final int? uncached;
  final int? output;

  bool get hasData =>
      input != null || cached != null || uncached != null || output != null;

  double? get hitRate {
    final total = input;
    final hits = cached;
    if (total == null ||
        total <= 0 ||
        hits == null ||
        hits < 0 ||
        hits > total) {
      return null;
    }
    return hits / total;
  }

  Map<String, int?> toJson() => {
    'inputTokens': input,
    'cachedInputTokens': cached,
    'uncachedInputTokens': uncached,
    'outputTokens': output,
  };
}
