import 'package:operit2/l10n/AppLocalization.dart';
// ignore_for_file: file_names

import 'dart:math' as math;

import 'package:flutter/material.dart';
import 'package:operit_ui/operit_ui.dart' show OperitFontWeight;

import '../../../../core/proxy/generated/CoreProxyModels.g.dart' as core_proxy;
import '../market/MarketInstallStateStore.dart';
import '../market/ArtifactMarketSupport.dart';
import '../market/MarketFilters.dart';
import '../../../../core/proxy/generated/CoreProxyClients.g.dart';
import 'ExtensionAvatar.dart';
import 'MarketEntryAvatar.dart';
import 'ExtensionNavigation.dart';
import 'StoreVisuals.dart';

/// "获取" pill bound to the shared marketplace installation state.
class StoreMarketGetButton extends StatelessWidget {
  const StoreMarketGetButton({
    super.key,
    required this.entry,
    required this.installState,
    this.prominent = false,
  });

  final core_proxy.MarketEntrySummary entry;
  final MarketInstallStateStore installState;
  final bool prominent;

  Future<void> _install(BuildContext context) async {
    final messenger = ScaffoldMessenger.of(context);
    try {
      await installState.install(entry);
    } catch (error, stackTrace) {
      debugPrint('Failed to install market entry: $error\n$stackTrace');
      messenger.showSnackBar(
        SnackBar(content: Text('$error'), behavior: SnackBarBehavior.floating),
      );
    }
  }

  @override
  Widget build(BuildContext context) {
    return ListenableBuilder(
      listenable: installState.listenableFor(entry),
      builder: (context, _) {
        final state = installState.stateFor(entry);
        final update = state == MarketLocalInstallState.updateAvailable;
        final installed = state == MarketLocalInstallState.installed;
        return StoreGetButton(
          label: update
              ? context.l10n.settingsModelCatalogRetry
              : context.l10n.uiStoreCardsLabel,
          busy: installState.isInstalling(entry.id),
          done: installed,
          compact: true,
          prominent: prominent || update,
          onPressed: installed ? null : () => _install(context),
        );
      },
    );
  }
}

/// Shows coverage for the current release without changing the height of a list row.
class StorePlatformLabel extends StatelessWidget {
  const StorePlatformLabel({
    super.key,
    required this.platforms,
    this.alignEnd = false,
  });

  final List<String> platforms;
  final bool alignEnd;

  /// Keeps the full declaration available when the shelf has limited width.
  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final ids = marketPlatformIds(platforms);
    final names = marketPlatformNames(ids);
    final label = ids.isEmpty
        ? context.l10n.marketPlatformStatusUnknown
        : ids.length == marketPlatformLabels.length
        ? context.l10n.marketAllPlatforms
        : names;
    final tone = ids.isEmpty
        ? theme.colorScheme.onSurfaceVariant
        : theme.colorScheme.primary;
    return Tooltip(
      message: ids.isEmpty ? label : names,
      child: Text.rich(
        TextSpan(
          children: [
            WidgetSpan(
              alignment: PlaceholderAlignment.middle,
              child: Icon(Icons.devices_rounded, size: 14, color: tone),
            ),
            TextSpan(text: ' $label'),
          ],
        ),
        textAlign: alignEnd ? TextAlign.end : TextAlign.start,
        maxLines: 1,
        overflow: TextOverflow.ellipsis,
        style: theme.textTheme.labelSmall?.copyWith(color: tone),
      ),
    );
  }
}

class _MarketStats extends StatelessWidget {
  const _MarketStats({required this.entry, this.color});

  final core_proxy.MarketEntrySummary entry;
  final Color? color;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final foreground = color ?? theme.colorScheme.onSurfaceVariant;
    final style = theme.textTheme.labelSmall?.copyWith(color: foreground);
    return FittedBox(
      fit: BoxFit.scaleDown,
      alignment: AlignmentDirectional.centerStart,
      child: Row(
        mainAxisSize: MainAxisSize.min,
        children: <Widget>[
          Icon(Icons.download_rounded, size: 14, color: foreground),
          const SizedBox(width: 3),
          Text(storeCompactCount(marketEntryDownloads(entry)), style: style),
          const SizedBox(width: 10),
          Icon(Icons.favorite_rounded, size: 13, color: foreground),
          const SizedBox(width: 3),
          Text(storeCompactCount(marketEntryLikes(entry)), style: style),
        ],
      ),
    );
  }
}

/// Keeps the API marker on the avatar without clipping its kind badge.
class _MarketAvatar extends StatelessWidget {
  const _MarketAvatar({required this.clients, required this.entry, this.kind});

  final GeneratedCoreProxyClients clients;
  final core_proxy.MarketEntrySummary entry;
  final StoreKind? kind;

  @override
  Widget build(BuildContext context) {
    final avatar = MarketEntryAvatar(
      clients: clients,
      entry: entry,
      kind: kind,
      size: MarketApiAvatar.size,
    );
    return MarketApiAvatar(
      type: entry.type,
      apiVersion: entry.latestVersion?.apiVersion,
      child: avatar,
    );
  }
}

/// Applies the API corner to the shared 44-pixel market avatar.
class MarketApiAvatar extends StatelessWidget {
  const MarketApiAvatar({
    super.key,
    required this.type,
    required this.apiVersion,
    required this.child,
  });

  static const size = 44.0;
  final String type;
  final String? apiVersion;
  final Widget child;

  /// Preserves the avatar and its kind badge for every API version.
  @override
  Widget build(BuildContext context) {
    final version = artifactV2ApiVersion(type, apiVersion);
    if (version == null) return child;
    return Stack(
      clipBehavior: Clip.none,
      children: <Widget>[
        child,
        Positioned.fill(
          child: ClipPath(
            clipper: ShapeBorderClipper(
              shape: RoundedSuperellipseBorder(
                borderRadius: BorderRadius.circular(size * 0.3),
              ),
            ),
            child: Align(
              alignment: Alignment.topLeft,
              child: _MarketV2CornerMark(size: 20, apiVersion: version),
            ),
          ),
        ),
      ],
    );
  }
}

/// Shared triangular API mark for avatar and promotional banner corners.
class _MarketV2CornerMark extends StatelessWidget {
  const _MarketV2CornerMark({required this.size, required this.apiVersion});

  final double size;
  final String apiVersion;

  @override
  Widget build(BuildContext context) {
    final colors = Theme.of(context).colorScheme;
    return IgnorePointer(
      child: Semantics(
        label: 'ToolPkg API $apiVersion',
        excludeSemantics: true,
        child: ClipPath(
          clipper: const _MarketCornerClipper(),
          child: SizedBox.square(
            dimension: size,
            child: ColoredBox(
              color: colors.primary,
              child: Align(
                alignment: Alignment.topLeft,
                child: SizedBox.square(
                  dimension: size * 2 / 3,
                  child: Center(
                    child: Transform.rotate(
                      angle: -math.pi / 4,
                      child: Text(
                        'v2',
                        textDirection: TextDirection.ltr,
                        textScaler: TextScaler.noScaling,
                        style: TextStyle(
                          color: colors.onPrimary,
                          fontSize: size >= 32 ? 10 : 8,
                          height: 1,
                          fontWeight: OperitFontWeight.bold,
                        ),
                      ),
                    ),
                  ),
                ),
              ),
            ),
          ),
        ),
      ),
    );
  }
}

/// Fills the corner all the way to both edges, within the host's round clip.
class _MarketCornerClipper extends CustomClipper<Path> {
  const _MarketCornerClipper();

  @override
  Path getClip(Size size) => Path()
    ..lineTo(size.width, 0)
    ..lineTo(0, size.height)
    ..close();

  @override
  bool shouldReclip(_MarketCornerClipper oldClipper) => false;
}

/// Card for horizontal shelves: avatar, name, publisher, summary and stats.
class StoreMarketCard extends StatelessWidget {
  const StoreMarketCard({
    super.key,
    required this.entry,
    required this.installState,
  });

  final core_proxy.MarketEntrySummary entry;
  final MarketInstallStateStore installState;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final kind = StoreKind.of(entry.type);
    final publisher = marketEntryPublisher(entry);
    return StorePressable(
      onTap: () => openMarketEntryDetail(entry),
      child: Padding(
        padding: const EdgeInsets.all(14),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: <Widget>[
            Row(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: <Widget>[
                _MarketAvatar(clients: installState.clients, entry: entry),
                const SizedBox(width: 8),
                Expanded(
                  child: Column(
                    crossAxisAlignment: CrossAxisAlignment.end,
                    children: [
                      StoreBadge(label: kind.label, icon: kind.icon),
                      if (marketTypeHasApi(entry.type)) ...[
                        const SizedBox(height: 4),
                        StorePlatformLabel(
                          platforms:
                              entry.latestVersion?.supportedPlatforms ??
                              const [],
                          alignEnd: true,
                        ),
                      ],
                    ],
                  ),
                ),
              ],
            ),
            const SizedBox(height: 12),
            Text(
              entry.title,
              maxLines: 1,
              overflow: TextOverflow.ellipsis,
              style: theme.textTheme.titleSmall?.copyWith(
                fontWeight: OperitFontWeight.bold,
              ),
            ),
            const SizedBox(height: 2),
            Text(
              publisher.isEmpty ? context.l10n.uiStoreCardsChildren : publisher,
              maxLines: 1,
              overflow: TextOverflow.ellipsis,
              style: theme.textTheme.bodySmall?.copyWith(
                color: theme.colorScheme.onSurfaceVariant,
              ),
            ),
            const SizedBox(height: 6),
            Expanded(
              child: Text(
                entry.description,
                maxLines: 2,
                overflow: TextOverflow.ellipsis,
                style: theme.textTheme.bodySmall?.copyWith(
                  color: theme.colorScheme.onSurfaceVariant,
                  height: 1.45,
                ),
              ),
            ),
            Wrap(
              alignment: WrapAlignment.spaceBetween,
              runAlignment: WrapAlignment.end,
              spacing: 8,
              runSpacing: 4,
              children: <Widget>[
                _MarketStats(entry: entry),
                StoreMarketGetButton(entry: entry, installState: installState),
              ],
            ),
          ],
        ),
      ),
    );
  }
}

/// Compact row used by ranked lists, search results and full listings.
class StoreAppRow extends StatelessWidget {
  const StoreAppRow({
    super.key,
    required this.icon,
    required this.title,
    required this.subtitle,
    required this.action,
    required this.onTap,
    this.rank,
    this.footer,
  });

  final Widget icon;
  final String title;
  final String subtitle;
  final Widget action;
  final VoidCallback onTap;
  final int? rank;
  final Widget? footer;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final rank = this.rank;
    final footer = this.footer;
    return Material(
      type: MaterialType.transparency,
      child: InkWell(
        onTap: onTap,
        borderRadius: storeCardRadius,
        child: Padding(
          padding: const EdgeInsets.symmetric(horizontal: 10, vertical: 9),
          child: LayoutBuilder(
            builder: (context, constraints) => Row(
              children: <Widget>[
                if (rank != null) ...<Widget>[
                  SizedBox(
                    width: 24,
                    child: Text(
                      '$rank',
                      textAlign: TextAlign.center,
                      style: theme.textTheme.titleSmall?.copyWith(
                        fontWeight: OperitFontWeight.bold,
                        color: rank <= 3
                            ? theme.colorScheme.primary
                            : theme.colorScheme.onSurfaceVariant,
                      ),
                    ),
                  ),
                  const SizedBox(width: 6),
                ],
                icon,
                const SizedBox(width: 12),
                Expanded(
                  child: Column(
                    crossAxisAlignment: CrossAxisAlignment.start,
                    mainAxisSize: MainAxisSize.min,
                    children: <Widget>[
                      Text(
                        title,
                        maxLines: 1,
                        overflow: TextOverflow.ellipsis,
                        style: theme.textTheme.titleSmall?.copyWith(
                          fontWeight: OperitFontWeight.bold,
                        ),
                      ),
                      const SizedBox(height: 2),
                      Text(
                        subtitle,
                        maxLines: 1,
                        overflow: TextOverflow.ellipsis,
                        style: theme.textTheme.bodySmall?.copyWith(
                          color: theme.colorScheme.onSurfaceVariant,
                        ),
                      ),
                      if (footer != null) ...<Widget>[
                        const SizedBox(height: 4),
                        footer,
                      ],
                    ],
                  ),
                ),
                const SizedBox(width: 12),
                ConstrainedBox(
                  constraints: BoxConstraints(
                    maxWidth: constraints.maxWidth * 0.4,
                  ),
                  child: action,
                ),
              ],
            ),
          ),
        ),
      ),
    );
  }
}

/// [StoreAppRow] for a marketplace entry.
class StoreMarketRow extends StatelessWidget {
  const StoreMarketRow({
    super.key,
    required this.entry,
    required this.installState,
    this.rank,
  });

  final core_proxy.MarketEntrySummary entry;
  final MarketInstallStateStore installState;
  final int? rank;

  @override
  Widget build(BuildContext context) {
    final kind = StoreKind.of(entry.type);
    final publisher = marketEntryPublisher(entry);
    return StoreAppRow(
      rank: rank,
      icon: _MarketAvatar(
        clients: installState.clients,
        entry: entry,
        kind: kind,
      ),
      title: entry.title,
      subtitle: <String>[
        kind.label,
        if (publisher.isNotEmpty) publisher,
      ].join(' · '),
      footer: Row(
        children: [
          _MarketStats(entry: entry),
          if (marketTypeHasApi(entry.type)) ...[
            const SizedBox(width: 10),
            Expanded(
              child: StorePlatformLabel(
                platforms: entry.latestVersion?.supportedPlatforms ?? const [],
              ),
            ),
          ],
        ],
      ),
      action: StoreMarketGetButton(entry: entry, installState: installState),
      onTap: () => openMarketEntryDetail(entry),
    );
  }
}

/// Featured entry banner in the entry's own tonal colors, its monogram as art.
class StoreFeaturedBanner extends StatelessWidget {
  const StoreFeaturedBanner({
    super.key,
    required this.entry,
    required this.installState,
  });

  final core_proxy.MarketEntrySummary entry;
  final MarketInstallStateStore installState;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final dark = theme.brightness == Brightness.dark;
    final kind = StoreKind.of(entry.type);
    final seed = marketEntryAvatarSeed(entry);
    final palette = ExtensionAvatarPalette.of(context, seed);
    final publisher = marketEntryPublisher(entry);
    final radius = BorderRadius.circular(16);
    final ink = palette.onContainer;
    return DecoratedBox(
      decoration: BoxDecoration(
        borderRadius: radius,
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
        borderRadius: radius,
        child: Material(
          type: MaterialType.transparency,
          child: InkWell(
            onTap: () => openMarketEntryDetail(entry),
            child: Stack(
              children: <Widget>[
                Positioned(
                  right: -12,
                  bottom: -56,
                  child: Text(
                    extensionMonogram(entry.title),
                    maxLines: 1,
                    softWrap: false,
                    textScaler: TextScaler.noScaling,
                    style: TextStyle(
                      fontSize: 200,
                      height: 1,
                      fontWeight: OperitFontWeight.bold,
                      color: ink.withValues(alpha: dark ? 0.08 : 0.07),
                    ),
                  ),
                ),
                Padding(
                  padding: const EdgeInsets.fromLTRB(22, 20, 22, 18),
                  child: Column(
                    crossAxisAlignment: CrossAxisAlignment.start,
                    children: <Widget>[
                      Text(
                        context.l10n.uiStoreCardsChildren2(
                          (entry.featured).toString(),
                          (kind.label).toString(),
                        ),
                        style: theme.textTheme.labelMedium?.copyWith(
                          color: ink.withValues(alpha: 0.72),
                          fontWeight: OperitFontWeight.bold,
                        ),
                      ),
                      const SizedBox(height: 6),
                      Text(
                        entry.title,
                        maxLines: 1,
                        overflow: TextOverflow.ellipsis,
                        style: theme.textTheme.titleLarge?.copyWith(
                          color: ink,
                          fontWeight: OperitFontWeight.bold,
                        ),
                      ),
                      const SizedBox(height: 6),
                      Text(
                        entry.description,
                        maxLines: 2,
                        overflow: TextOverflow.ellipsis,
                        style: theme.textTheme.bodyMedium?.copyWith(
                          color: ink.withValues(alpha: 0.8),
                          height: 1.45,
                        ),
                      ),
                      const Spacer(),
                      Row(
                        children: <Widget>[
                          Expanded(
                            child: Column(
                              crossAxisAlignment: CrossAxisAlignment.start,
                              mainAxisSize: MainAxisSize.min,
                              children: <Widget>[
                                Text(
                                  publisher.isEmpty
                                      ? context.l10n.uiStoreCardsChildren
                                      : publisher,
                                  maxLines: 1,
                                  overflow: TextOverflow.ellipsis,
                                  style: theme.textTheme.labelLarge?.copyWith(
                                    color: ink,
                                    fontWeight: OperitFontWeight.bold,
                                  ),
                                ),
                                const SizedBox(height: 2),
                                _MarketStats(
                                  entry: entry,
                                  color: ink.withValues(alpha: 0.7),
                                ),
                              ],
                            ),
                          ),
                          Flexible(
                            fit: FlexFit.loose,
                            child: StoreMarketGetButton(
                              entry: entry,
                              installState: installState,
                              prominent: true,
                            ),
                          ),
                        ],
                      ),
                    ],
                  ),
                ),
                if (marketV2ApiVersion(entry) case final apiVersion?)
                  Positioned(
                    top: 0,
                    left: 0,
                    child: _MarketV2CornerMark(
                      size: 32,
                      apiVersion: apiVersion,
                    ),
                  ),
              ],
            ),
          ),
        ),
      ),
    );
  }
}
