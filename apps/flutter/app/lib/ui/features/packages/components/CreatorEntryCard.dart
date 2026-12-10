// ignore_for_file: file_names

import 'package:flutter/material.dart';
import 'package:operit_ui/operit_ui.dart' show OperitFontWeight;

import '../../../../core/proxy/generated/CoreProxyModels.g.dart' as core_proxy;
import '../../../../l10n/generated/app_localizations.dart';
import '../../settings/components/SettingsControlStyles.dart';
import '../market/ArtifactMarketSupport.dart';
import 'ExtensionAvatar.dart';
import 'ExtensionMotion.dart';
import 'StoreDetailKit.dart';
import 'StoreVisuals.dart';

/// Where a submission stands in the market's review.
enum CreatorReviewState {
  pending,
  approved,
  changesRequested,
  rejected,
  withdrawn,
}

/// Resolves the market's state code, including the codes older servers sent.
CreatorReviewState creatorReviewState(String stateCode) =>
    switch (stateCode.trim().toLowerCase()) {
      'pending' => CreatorReviewState.pending,
      'approved' || 'open' => CreatorReviewState.approved,
      'changes_requested' => CreatorReviewState.changesRequested,
      'rejected' || 'security_blocked' => CreatorReviewState.rejected,
      'withdrawn' || 'closed' || 'removed' => CreatorReviewState.withdrawn,
      _ => throw StateError('Unknown market review state: $stateCode'),
    };

extension CreatorReviewStateStyle on CreatorReviewState {
  String label(AppLocalizations l10n) => switch (this) {
    CreatorReviewState.pending => l10n.creatorPending,
    CreatorReviewState.approved => l10n.creatorApproved,
    CreatorReviewState.changesRequested => l10n.creatorChangesRequested,
    CreatorReviewState.rejected => l10n.creatorRejected,
    CreatorReviewState.withdrawn => l10n.creatorWithdrawn,
  };

  Color color(ColorScheme colorScheme) => switch (this) {
    CreatorReviewState.pending => colorScheme.tertiary,
    CreatorReviewState.approved => colorScheme.primary,
    CreatorReviewState.changesRequested => colorScheme.secondary,
    CreatorReviewState.rejected => colorScheme.error,
    CreatorReviewState.withdrawn => colorScheme.outline,
  };
}

/// Reason the reviewers gave, in words.
String creatorReasonLabel(String reasonCode, AppLocalizations l10n) =>
    switch (reasonCode.trim().toLowerCase()) {
      'metadata-incomplete' => l10n.creatorReasonMetadataIncomplete,
      'install-config-invalid' => l10n.creatorReasonInstallInvalid,
      'repository-unreachable' => l10n.creatorReasonRepositoryUnreachable,
      'repository-content-invalid' => l10n.creatorReasonRepositoryInvalid,
      'entry-unusable' => l10n.creatorReasonEntryUnusable,
      'quality-too-low' => l10n.creatorReasonLowQuality,
      'ai-hallucination' => l10n.creatorReasonAiHallucination,
      'security-risk' => l10n.creatorReasonSecurityRisk,
      'duplicate-submission' => l10n.creatorReasonDuplicate,
      'policy-violation' => l10n.creatorReasonPolicyViolation,
      _ => reasonCode,
    };

/// What a publisher may do with one of their entries.
class CreatorEntryAccess {
  CreatorEntryAccess(core_proxy.MarketPublisherEntrySummary entry)
    : state = creatorReviewState(entry.stateCode),
      owner = entry.relation == 'owner',
      pendingListing = entry.listingState == 'pending_listing';

  final CreatorReviewState state;
  final bool owner;

  /// Approved, but the public listing has not been generated yet.
  final bool pendingListing;

  bool get open => state == CreatorReviewState.approved;

  /// The public detail page exists.
  bool get publiclyListed => open && !pendingListing;

  /// A withdrawn entry can come back through a new version, but only for its owner.
  bool get canPublishVersion =>
      publiclyListed || (owner && state == CreatorReviewState.withdrawn);

  bool get canSubmitRevision => state == CreatorReviewState.changesRequested;

  bool get canWithdraw => owner && open;
}

/// Time left before a rejected-for-changes entry accepts its revised version.
Duration? creatorRevisionCooldown(String? availableAt) {
  final raw = availableAt?.trim();
  if (raw == null || raw.isEmpty) {
    return null;
  }
  final available = DateTime.tryParse(raw)?.toUtc();
  if (available == null) {
    return null;
  }
  final remaining = available.difference(DateTime.now().toUtc());
  return remaining.isNegative ? null : remaining;
}

/// Formats the remaining revision cooldown in the current language.
String formatCreatorCooldown(Duration remaining, AppLocalizations l10n) {
  final totalMinutes = remaining.inSeconds <= 0
      ? 1
      : ((remaining.inSeconds + 59) ~/ 60).clamp(1, 24 * 60).toInt();
  final hours = totalMinutes ~/ 60;
  final minutes = totalMinutes % 60;
  if (hours > 0 && minutes > 0) {
    return l10n.creatorCooldownHoursMinutes(hours, minutes);
  }
  if (hours > 0) {
    return l10n.creatorCooldownHours(hours);
  }
  return l10n.creatorCooldownMinutes(minutes);
}

/// Submitted → reviewed → listed, drawn as a timeline that fills in once.
class CreatorReviewFlow extends StatelessWidget {
  const CreatorReviewFlow({
    super.key,
    required this.state,
    required this.pendingListing,
  });

  final CreatorReviewState state;
  final bool pendingListing;

  @override
  Widget build(BuildContext context) {
    final l10n = AppLocalizations.of(context)!;
    final colorScheme = Theme.of(context).colorScheme;
    final motion = ExtensionMotion.of(context);
    final reviewColor = state.color(colorScheme);
    final approved = state == CreatorReviewState.approved;
    final listed = approved && !pendingListing;
    final listingLabel = !approved
        ? l10n.creatorNotListed
        : pendingListing
        ? l10n.creatorPendingListing
        : l10n.creatorPublished;
    final listingColor = listed ? colorScheme.primary : colorScheme.outline;
    return TweenAnimationBuilder<double>(
      tween: Tween<double>(begin: 0, end: 1),
      duration: motion.emphasized * 2,
      builder: (context, progress, child) {
        double part(double begin, double end) => Interval(
          begin,
          end,
          curve: ExtensionMotion.enter,
        ).transform(progress);
        return Row(
          children: <Widget>[
            _FlowStep(
              label: l10n.creatorSubmitted,
              color: colorScheme.primary,
              reached: true,
              appear: part(0, 0.25),
            ),
            Expanded(
              child: _FlowConnector(color: reviewColor, fill: part(0.15, 0.5)),
            ),
            _FlowStep(
              label: state.label(l10n),
              color: reviewColor,
              reached: true,
              appear: part(0.4, 0.65),
            ),
            Expanded(
              child: _FlowConnector(
                color: colorScheme.primary,
                fill: listed ? part(0.55, 0.9) : 0,
              ),
            ),
            _FlowStep(
              label: listingLabel,
              color: listingColor,
              reached: listed,
              appear: part(0.8, 1),
            ),
          ],
        );
      },
    );
  }
}

class _FlowStep extends StatelessWidget {
  const _FlowStep({
    required this.label,
    required this.color,
    required this.reached,
    required this.appear,
  });

  final String label;
  final Color color;
  final bool reached;
  final double appear;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    return Opacity(
      opacity: appear,
      child: Transform.scale(
        scale: 0.7 + 0.3 * appear,
        child: Row(
          mainAxisSize: MainAxisSize.min,
          children: <Widget>[
            DecoratedBox(
              decoration: BoxDecoration(
                shape: BoxShape.circle,
                color: reached ? color : Colors.transparent,
                border: reached ? null : Border.all(color: color, width: 1.5),
              ),
              child: const SizedBox.square(dimension: 8),
            ),
            const SizedBox(width: 5),
            Text(
              label,
              softWrap: false,
              style: theme.textTheme.labelSmall?.copyWith(
                color: color,
                fontWeight: reached
                    ? OperitFontWeight.bold
                    : OperitFontWeight.medium,
              ),
            ),
          ],
        ),
      ),
    );
  }
}

class _FlowConnector extends StatelessWidget {
  const _FlowConnector({required this.color, required this.fill});

  final Color color;
  final double fill;

  @override
  Widget build(BuildContext context) {
    final colorScheme = Theme.of(context).colorScheme;
    return Padding(
      padding: const EdgeInsets.symmetric(horizontal: 8),
      child: SizedBox(
        height: 2,
        child: Stack(
          children: <Widget>[
            DecoratedBox(
              decoration: BoxDecoration(
                color: colorScheme.outlineVariant.withValues(alpha: 0.55),
                borderRadius: BorderRadius.circular(1),
              ),
              child: const SizedBox.expand(),
            ),
            FractionallySizedBox(
              widthFactor: fill,
              alignment: Alignment.centerLeft,
              child: DecoratedBox(
                decoration: BoxDecoration(
                  color: color.withValues(alpha: 0.85),
                  borderRadius: BorderRadius.circular(1),
                ),
                child: const SizedBox.expand(),
              ),
            ),
          ],
        ),
      ),
    );
  }
}

/// One entry the signed-in account published or contributed to: review
/// progress, what the reviewers said and the actions that fit its state.
class CreatorEntryCard extends StatefulWidget {
  const CreatorEntryCard({
    super.key,
    required this.entry,
    required this.busy,
    required this.onOpen,
    required this.onPublishVersion,
    required this.onSubmitRevision,
    required this.onWithdraw,
  });

  final core_proxy.MarketPublisherEntrySummary entry;

  /// Another action on this entry is still running.
  final bool busy;
  final VoidCallback onOpen;
  final VoidCallback onPublishVersion;
  final VoidCallback onSubmitRevision;
  final Future<void> Function() onWithdraw;

  @override
  State<CreatorEntryCard> createState() => _CreatorEntryCardState();
}

class _CreatorEntryCardState extends State<CreatorEntryCard> {
  bool _expanded = false;

  @override
  Widget build(BuildContext context) {
    final l10n = AppLocalizations.of(context)!;
    final theme = Theme.of(context);
    final colorScheme = theme.colorScheme;
    final motion = ExtensionMotion.of(context);
    final entry = widget.entry;
    final busy = widget.busy;
    final access = CreatorEntryAccess(entry);
    final kind = StoreKind.of(entry.type);
    final reasons = entry.reasonCodes
        .map((reason) => creatorReasonLabel(reason, l10n))
        .where((reason) => reason.trim().isNotEmpty)
        .toList(growable: false);
    final reviewDetail = entry.reviewDetail?.trim() ?? '';
    final cooldown = access.canSubmitRevision
        ? creatorRevisionCooldown(entry.revisionAvailableAt)
        : null;
    final hasDetails =
        reasons.isNotEmpty || reviewDetail.isNotEmpty || cooldown != null;
    final hasActions =
        hasDetails ||
        access.canWithdraw ||
        access.canPublishVersion ||
        access.canSubmitRevision;
    final shownReasons = _expanded ? reasons : reasons.take(2).toList();

    Widget actions(VoidCallback? requestWithdraw) => Padding(
      padding: const EdgeInsets.fromLTRB(14, 8, 14, 12),
      child: Row(
        children: <Widget>[
          if (hasDetails)
            TextButton.icon(
              onPressed: () => setState(() => _expanded = !_expanded),
              style: SettingsControlStyles.sectionTextButton(),
              icon: Icon(
                _expanded
                    ? Icons.expand_less_rounded
                    : Icons.expand_more_rounded,
                size: 18,
              ),
              label: Text(
                _expanded ? l10n.noticeCollapse : l10n.creatorReviewDetails,
              ),
            ),
          Expanded(
            child: Align(
              alignment: Alignment.centerRight,
              child: Wrap(
                spacing: 8,
                runSpacing: 8,
                alignment: WrapAlignment.end,
                crossAxisAlignment: WrapCrossAlignment.center,
                children: <Widget>[
                  if (requestWithdraw != null)
                    TextButton.icon(
                      onPressed: busy ? null : requestWithdraw,
                      style: SettingsControlStyles.sectionTextButton().copyWith(
                        foregroundColor: WidgetStatePropertyAll<Color>(
                          colorScheme.error,
                        ),
                      ),
                      icon: const Icon(Icons.delete_outline_rounded, size: 18),
                      label: Text(l10n.creatorRemove),
                    ),
                  if (access.canPublishVersion)
                    OutlinedButton.icon(
                      onPressed: busy ? null : widget.onPublishVersion,
                      style: OutlinedButton.styleFrom(
                        visualDensity: VisualDensity.compact,
                        tapTargetSize: MaterialTapTargetSize.shrinkWrap,
                        minimumSize: const Size(0, 36),
                        padding: const EdgeInsets.symmetric(horizontal: 14),
                      ),
                      icon: const Icon(Icons.new_releases_outlined, size: 18),
                      label: Text(l10n.creatorPublishVersion),
                    ),
                  if (access.canSubmitRevision)
                    FilledButton.icon(
                      onPressed: busy ? null : widget.onSubmitRevision,
                      style: SettingsControlStyles.sectionFilledButton(),
                      icon: const Icon(Icons.edit_note_rounded, size: 18),
                      label: Text(l10n.creatorSubmitRevision),
                    ),
                ],
              ),
            ),
          ),
        ],
      ),
    );

    final canTap = access.publiclyListed || hasDetails;
    return StorePressable(
      onTap: !canTap
          ? null
          : access.publiclyListed
          ? widget.onOpen
          : () => setState(() => _expanded = !_expanded),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: <Widget>[
          Padding(
            padding: const EdgeInsets.fromLTRB(14, 14, 14, 0),
            child: Row(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: <Widget>[
                ExtensionAvatar(
                  seed: '${kind.id}:${entry.id}',
                  label: entry.title,
                  kind: kind,
                  size: 44,
                ),
                const SizedBox(width: 12),
                Expanded(
                  child: Column(
                    crossAxisAlignment: CrossAxisAlignment.start,
                    children: <Widget>[
                      Text(
                        entry.title,
                        maxLines: 2,
                        overflow: TextOverflow.ellipsis,
                        style: theme.textTheme.titleSmall?.copyWith(
                          fontWeight: OperitFontWeight.bold,
                        ),
                      ),
                      const SizedBox(height: 2),
                      Text(
                        l10n.creatorUpdatedAt(
                          kind.label,
                          formatMarketDate(entry.updatedAt),
                        ),
                        style: theme.textTheme.bodySmall?.copyWith(
                          color: colorScheme.onSurfaceVariant,
                        ),
                      ),
                    ],
                  ),
                ),
                const SizedBox(width: 8),
                _StatusBadge(access: access),
              ],
            ),
          ),
          Padding(
            padding: const EdgeInsets.fromLTRB(14, 14, 14, 0),
            child: CreatorReviewFlow(
              state: access.state,
              pendingListing: access.pendingListing,
            ),
          ),
          AnimatedSize(
            duration: motion.standard,
            curve: ExtensionMotion.enter,
            alignment: Alignment.topCenter,
            child: Padding(
              padding: EdgeInsets.fromLTRB(
                14,
                shownReasons.isEmpty && reviewDetail.isEmpty && !_expanded
                    ? 0
                    : 10,
                14,
                0,
              ),
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.start,
                children: <Widget>[
                  if (shownReasons.isNotEmpty)
                    Wrap(
                      spacing: 6,
                      runSpacing: 6,
                      children: <Widget>[
                        for (final reason in shownReasons)
                          StoreBadge(
                            label: reason,
                            icon: Icons.error_outline_rounded,
                            color: colorScheme.errorContainer.withValues(
                              alpha: 0.5,
                            ),
                            foreground: colorScheme.onErrorContainer,
                          ),
                      ],
                    ),
                  if (reviewDetail.isNotEmpty) ...<Widget>[
                    SizedBox(height: shownReasons.isEmpty ? 0 : 8),
                    Text(
                      reviewDetail,
                      maxLines: _expanded ? null : 3,
                      overflow: _expanded
                          ? TextOverflow.visible
                          : TextOverflow.ellipsis,
                      style: theme.textTheme.bodySmall?.copyWith(
                        color: colorScheme.onSurfaceVariant,
                        height: 1.45,
                      ),
                    ),
                  ],
                  if (_expanded && cooldown != null) ...<Widget>[
                    const SizedBox(height: 8),
                    Row(
                      crossAxisAlignment: CrossAxisAlignment.start,
                      children: <Widget>[
                        Icon(
                          Icons.schedule_rounded,
                          size: 16,
                          color: colorScheme.tertiary,
                        ),
                        const SizedBox(width: 6),
                        Expanded(
                          child: Text(
                            l10n.creatorRevisionCooldown(
                              formatCreatorCooldown(cooldown, l10n),
                            ),
                            style: theme.textTheme.bodySmall?.copyWith(
                              color: colorScheme.tertiary,
                            ),
                          ),
                        ),
                      ],
                    ),
                  ],
                ],
              ),
            ),
          ),
          if (!hasActions)
            const SizedBox(height: 14)
          else if (access.canWithdraw)
            StoreInlineConfirm(
              trigger: (context, requestConfirm) => actions(requestConfirm),
              message: l10n.creatorWithdrawMessage(entry.title),
              confirmLabel: l10n.creatorConfirmRemove,
              destructive: true,
              onConfirm: widget.onWithdraw,
            )
          else
            actions(null),
          if (busy)
            ClipRRect(
              borderRadius: const BorderRadius.vertical(
                bottom: Radius.circular(12),
              ),
              child: const LinearProgressIndicator(minHeight: 2),
            ),
        ],
      ),
    );
  }
}

/// Overall standing of an entry: what a reader of the market would call it.
class _StatusBadge extends StatelessWidget {
  const _StatusBadge({required this.access});

  final CreatorEntryAccess access;

  @override
  Widget build(BuildContext context) {
    final l10n = AppLocalizations.of(context)!;
    final colorScheme = Theme.of(context).colorScheme;
    final state = access.state;
    final (background, foreground) = switch (state) {
      CreatorReviewState.pending => (
        colorScheme.tertiaryContainer,
        colorScheme.onTertiaryContainer,
      ),
      CreatorReviewState.approved => (
        colorScheme.primaryContainer,
        colorScheme.onPrimaryContainer,
      ),
      CreatorReviewState.changesRequested => (
        colorScheme.secondaryContainer,
        colorScheme.onSecondaryContainer,
      ),
      CreatorReviewState.rejected => (
        colorScheme.errorContainer,
        colorScheme.onErrorContainer,
      ),
      CreatorReviewState.withdrawn => (
        colorScheme.surfaceContainerHighest,
        colorScheme.onSurfaceVariant,
      ),
    };
    final (label, icon) = switch (state) {
      CreatorReviewState.pending => (
        l10n.creatorPending,
        Icons.schedule_rounded,
      ),
      CreatorReviewState.approved when access.pendingListing => (
        l10n.creatorPendingListing,
        Icons.hourglass_top_rounded,
      ),
      CreatorReviewState.approved => (
        l10n.creatorPublished,
        Icons.check_circle_outline_rounded,
      ),
      CreatorReviewState.changesRequested => (
        l10n.creatorChangesRequested,
        Icons.edit_note_rounded,
      ),
      CreatorReviewState.rejected => (
        l10n.creatorRejected,
        Icons.block_rounded,
      ),
      CreatorReviewState.withdrawn => (
        l10n.creatorWithdrawn,
        Icons.remove_circle_outline_rounded,
      ),
    };
    return StoreBadge(
      label: label,
      icon: icon,
      color: background,
      foreground: foreground,
    );
  }
}
