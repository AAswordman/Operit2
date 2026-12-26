// ignore_for_file: file_names

import 'package:flutter/material.dart';

import '../../../../core/proxy/generated/CoreProxyModels.g.dart' as core;
import 'package:operit2/l10n/AppLocalization.dart';
import '../components/SettingsSatinControls.dart';
import '../data/UsageBentoComponents.dart';
import '../data/UsageFormatters.dart';
import 'ProviderBillingEditor.dart';
import '../../../common/components/M3LoadingIndicator.dart';

/// Built-in compatible generic provider IDs commonly used for Sub2API / New-API relays.
const Set<String> relayCompatibleProviderTypeIds = <String>{
  'OPENAI_GENERIC',
  'OPENAI_RESPONSES_GENERIC',
  'ANTHROPIC_GENERIC',
  'GEMINI_GENERIC',
};

/// Returns whether inline balance display & protocol configuration is relevant for [providerTypeId].
bool isRelayCompatibleProviderType(String providerTypeId) =>
    relayCompatibleProviderTypeIds.contains(providerTypeId.trim().toUpperCase());

/// Human-readable display label for a [core.ProviderBalanceProtocol].
String providerBalanceProtocolLabel(
  AppLocalizations l10n,
  core.ProviderBalanceProtocol protocol, {
  bool isGeneric = false,
}) {
  return switch (protocol) {
    core.ProviderBalanceProtocol.auto =>
      isGeneric
          ? l10n.settingsModelBalanceProtocolAutoRelay
          : l10n.settingsModelBalanceProtocolAuto,
    core.ProviderBalanceProtocol.deepseekBalance => 'DeepSeek',
    core.ProviderBalanceProtocol.openrouterKey => 'OpenRouter Key',
    core.ProviderBalanceProtocol.openrouterCredits => 'OpenRouter Credits',
    core.ProviderBalanceProtocol.zhipuCodingPlan => 'Zhipu Coding Plan',
    core.ProviderBalanceProtocol.zhipuAccountReport => 'Zhipu Balance',
    core.ProviderBalanceProtocol.minimaxTokenPlan => 'MiniMax Plan',
    core.ProviderBalanceProtocol.moonshotBalance => 'Moonshot',
    core.ProviderBalanceProtocol.kimiCodingUsages => 'Kimi Coding',
    core.ProviderBalanceProtocol.siliconflowUserInfo => 'SiliconFlow',
    core.ProviderBalanceProtocol.codexWhamUsage => 'Codex',
    core.ProviderBalanceProtocol.sub2ApiUsage =>
      l10n.settingsModelBalanceProtocolSub2Api,
    core.ProviderBalanceProtocol.newApiToken =>
      l10n.settingsModelBalanceProtocolNewApi,
    core.ProviderBalanceProtocol.openaiLegacyBilling =>
      l10n.settingsModelBalanceProtocolLegacyOpenAi,
    core.ProviderBalanceProtocol.customHttpJson =>
      l10n.settingsModelBalanceProtocolCustomJson,
    core.ProviderBalanceProtocol.localCompute => 'Local',
    core.ProviderBalanceProtocol.toolpkgPlugin => 'Plugin',
    core.ProviderBalanceProtocol.unsupported =>
      l10n.settingsModelBalanceProtocolOff,
  };
}

/// Short badge text for a [core.ProviderBalanceProtocol] shown in compact chips.
String providerBalanceProtocolBadge(core.ProviderBalanceProtocol protocol) {
  return switch (protocol) {
    core.ProviderBalanceProtocol.deepseekBalance => 'DeepSeek',
    core.ProviderBalanceProtocol.openrouterKey ||
    core.ProviderBalanceProtocol.openrouterCredits => 'OpenRouter',
    core.ProviderBalanceProtocol.zhipuCodingPlan ||
    core.ProviderBalanceProtocol.zhipuAccountReport => 'GLM',
    core.ProviderBalanceProtocol.minimaxTokenPlan => 'MiniMax',
    core.ProviderBalanceProtocol.moonshotBalance => 'Moonshot',
    core.ProviderBalanceProtocol.kimiCodingUsages => 'Kimi',
    core.ProviderBalanceProtocol.siliconflowUserInfo => 'SiliconFlow',
    core.ProviderBalanceProtocol.codexWhamUsage => 'Codex',
    core.ProviderBalanceProtocol.sub2ApiUsage => 'Sub2API',
    core.ProviderBalanceProtocol.newApiToken => 'New-API',
    core.ProviderBalanceProtocol.openaiLegacyBilling => 'Billing',
    core.ProviderBalanceProtocol.customHttpJson => 'Custom JSON',
    core.ProviderBalanceProtocol.toolpkgPlugin => 'Plugin',
    core.ProviderBalanceProtocol.localCompute => 'Local',
    core.ProviderBalanceProtocol.auto => 'Auto',
    core.ProviderBalanceProtocol.unsupported => 'Off',
  };
}

/// Formats a compact balance/quota summary string suitable for provider badges & headers.
String? formatProviderQuotaCompactSummary(core.ProviderQuotaSnapshot snapshot) {
  if (snapshot.status != core.QuotaProbeStatus.ok) {
    return null;
  }
  final bal = snapshot.balance;
  if (bal?.totalBalance != null) {
    return formatCurrencyWithCode(bal!.currency, bal.totalBalance!);
  }
  if (snapshot.windows.isNotEmpty) {
    final w = snapshot.windows.first;
    if (w.unlimited && w.usedPercent == null) {
      return 'Unlimited';
    }
    if (w.unit?.trim() == '%' &&
        (w.remaining != null || w.usedPercent != null)) {
      final remainingPercent = (w.remaining ?? (100.0 - w.usedPercent!)).clamp(
        0.0,
        100.0,
      );
      return '${w.spanLabel ?? w.name} ${remainingPercent.toStringAsFixed(0)}%';
    }
    if (w.remaining != null && w.limit != null && w.unit != null) {
      return formatCurrencyWithCode(w.unit!, w.remaining!);
    }
    if (w.usedPercent != null) {
      final leftPct = (100.0 - w.usedPercent!).clamp(0.0, 100.0);
      return '${w.spanLabel ?? w.name} ${leftPct.toStringAsFixed(0)}%';
    }
    if (w.display.trim().isNotEmpty) {
      return w.display.trim();
    }
  }
  return null;
}

List<core.QuotaWindow> _codexRateLimitWindows(
  core.ProviderQuotaSnapshot snapshot,
) {
  if (snapshot.protocol != core.ProviderBalanceProtocol.codexWhamUsage) {
    return const <core.QuotaWindow>[];
  }
  final windows = snapshot.windows
      .where(
        (window) =>
            window.kind == core.QuotaWindowKind.hour5 ||
            window.kind == core.QuotaWindowKind.day7,
      )
      .toList();
  windows.sort((a, b) {
    if (a.kind == b.kind) return 0;
    return a.kind == core.QuotaWindowKind.hour5 ? -1 : 1;
  });
  return windows;
}

String _codexQuotaWindowLabel(core.QuotaWindow window) => switch (window.kind) {
  core.QuotaWindowKind.hour5 => '5h',
  core.QuotaWindowKind.day7 => '7d',
  _ => window.spanLabel ?? window.name,
};

double? _codexQuotaRemainingPercent(core.QuotaWindow window) {
  if (window.remaining != null) {
    return window.remaining!.clamp(0.0, 100.0).toDouble();
  }
  final usedPercent = window.usedPercent;
  if (usedPercent != null) {
    return (100.0 - usedPercent).clamp(0.0, 100.0).toDouble();
  }
  return null;
}

bool _providerQuotaIsAvailable(core.ProviderQuotaSnapshot? snapshot) {
  if (snapshot == null) {
    return true;
  }
  final codexWindows = _codexRateLimitWindows(snapshot);
  if (codexWindows.isNotEmpty) {
    final remainingPercents = codexWindows
        .map(_codexQuotaRemainingPercent)
        .whereType<double>();
    if (remainingPercents.isNotEmpty) {
      return remainingPercents.every((percent) => percent.round() > 0);
    }
  }
  return snapshot.balance?.isAvailable ?? true;
}

Color _codexQuotaWindowTint(core.QuotaWindow window, ColorScheme scheme) {
  final remaining = _codexQuotaRemainingPercent(window);
  if (remaining == null) return scheme.onSurfaceVariant;
  return remaining.round() == 0 ? scheme.error : const Color(0xFF10B981);
}

String _codexQuotaWindowValue(core.QuotaWindow window) {
  final remainingPercent = _codexQuotaRemainingPercent(window);
  if (remainingPercent != null) {
    return '${remainingPercent.toStringAsFixed(0)}%';
  }
  return window.display
      .replaceFirst(RegExp(r'\s*left\s*$', caseSensitive: false), '')
      .trim();
}

/// Compact balance pill shown on provider cards & provider detail headers when queried.
class ProviderBalancePill extends StatelessWidget {
  const ProviderBalancePill({
    super.key,
    required this.snapshot,
    this.probing = false,
    this.onTap,
  });

  final core.ProviderQuotaSnapshot? snapshot;
  final bool probing;
  final VoidCallback? onTap;

  @override
  Widget build(BuildContext context) {
    final codexWindows = snapshot == null
        ? const <core.QuotaWindow>[]
        : _codexRateLimitWindows(snapshot!);
    final summary = snapshot != null
        ? formatProviderQuotaCompactSummary(snapshot!)
        : null;
    final showCodexWindows = codexWindows.isNotEmpty;
    if (summary == null && !showCodexWindows && !probing) {
      return const SizedBox.shrink();
    }
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    final isDark = theme.brightness == Brightness.dark;
    const emerald = Color(0xFF10B981);
    final available = _providerQuotaIsAvailable(snapshot);
    final tint = probing
        ? scheme.primary
        : (available ? emerald : scheme.error);
    final pillRadius = BorderRadius.circular(showCodexWindows ? 9 : 999);

    final pill = Container(
      padding: EdgeInsets.symmetric(
        horizontal: 7.5,
        vertical: showCodexWindows ? 5 : 3,
      ),
      decoration: BoxDecoration(
        color: tint.withValues(alpha: isDark ? 0.14 : 0.09),
        borderRadius: pillRadius,
        border: Border.all(
          color: tint.withValues(alpha: isDark ? 0.34 : 0.25),
          width: 0.75,
        ),
      ),
      child: Row(
        mainAxisSize: MainAxisSize.min,
        crossAxisAlignment: CrossAxisAlignment.center,
        children: <Widget>[
          if (probing)
            SizedBox(
              width: 10,
              height: 10,
              child: M3LoadingIndicator(strokeWidth: 1.5, color: tint),
            )
          else
            Container(
              width: 5.5,
              height: 5.5,
              decoration: BoxDecoration(
                color: tint,
                shape: BoxShape.circle,
              ),
            ),
          if (showCodexWindows) ...<Widget>[
            const SizedBox(width: 5),
            Flexible(
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.start,
                mainAxisSize: MainAxisSize.min,
                children: <Widget>[
                  for (final window in codexWindows)
                    Text(
                      '${_codexQuotaWindowLabel(window)} ${_codexQuotaWindowValue(window)}',
                      maxLines: 1,
                      overflow: TextOverflow.ellipsis,
                      style: tabularTextStyle(
                        theme.textTheme.labelSmall?.copyWith(
                          fontSize: 10.5,
                          height: 1.25,
                          fontWeight: FontWeight.w700,
                          color: probing
                              ? scheme.primary
                              : _codexQuotaWindowTint(window, scheme),
                        ),
                      ),
                    ),
                ],
              ),
            ),
          ] else if (summary != null) ...<Widget>[
            const SizedBox(width: 5),
            Flexible(
              child: Text(
                summary,
                maxLines: 1,
                overflow: TextOverflow.ellipsis,
                style: tabularTextStyle(
                  theme.textTheme.labelSmall?.copyWith(
                    fontSize: 11,
                    fontWeight: FontWeight.w700,
                    color: isDark ? tint.withValues(alpha: 0.96) : tint,
                  ),
                ),
              ),
            ),
          ],
        ],
      ),
    );

    if (onTap == null) {
      return pill;
    }
    return Material(
      type: MaterialType.transparency,
      child: InkWell(
        borderRadius: pillRadius,
        onTap: probing ? null : onTap,
        child: pill,
      ),
    );
  }
}

/// Inline Balance & Relay Protocol card placed inside `_ProviderEditorDialog`.
///
/// Surfaces live or cached balances (DeepSeek, OpenRouter, Sub2API, New-API, etc.)
/// directly inside the Provider configuration dialog and lets compatible relays
/// configure or auto-detect their balance endpoint cleanly.
class ProviderBalanceCard extends StatefulWidget {
  const ProviderBalanceCard({
    super.key,
    required this.providerTypeId,
    required this.isLocalProvider,
    required this.hasCredentials,
    required this.snapshot,
    required this.probing,
    required this.protocol,
    required this.onProtocolChanged,
    required this.customPathController,
    required this.customAmountPathController,
    required this.customCurrencyPathController,
    required this.customCurrencyController,
    required this.onProbe,
  });

  final String providerTypeId;
  final bool isLocalProvider;
  final bool hasCredentials;
  final core.ProviderQuotaSnapshot? snapshot;
  final bool probing;
  final core.ProviderBalanceProtocol protocol;
  final ValueChanged<core.ProviderBalanceProtocol> onProtocolChanged;
  final TextEditingController customPathController;
  final TextEditingController customAmountPathController;
  final TextEditingController customCurrencyPathController;
  final TextEditingController customCurrencyController;
  final VoidCallback? onProbe;

  @override
  State<ProviderBalanceCard> createState() => _ProviderBalanceCardState();
}

class _ProviderBalanceCardState extends State<ProviderBalanceCard> {
  bool _configExpanded = false;

  static const List<core.ProviderBalanceProtocol> _officialProtocols =
      <core.ProviderBalanceProtocol>[
        core.ProviderBalanceProtocol.auto,
        core.ProviderBalanceProtocol.unsupported,
      ];

  static const List<core.ProviderBalanceProtocol> _codexProtocols =
      <core.ProviderBalanceProtocol>[
        core.ProviderBalanceProtocol.auto,
        core.ProviderBalanceProtocol.codexWhamUsage,
        core.ProviderBalanceProtocol.unsupported,
      ];

  static const List<core.ProviderBalanceProtocol> _relayProtocols =
      <core.ProviderBalanceProtocol>[
        core.ProviderBalanceProtocol.auto,
        core.ProviderBalanceProtocol.sub2ApiUsage,
        core.ProviderBalanceProtocol.newApiToken,
        core.ProviderBalanceProtocol.openaiLegacyBilling,
        core.ProviderBalanceProtocol.customHttpJson,
        core.ProviderBalanceProtocol.unsupported,
      ];

  bool get _isGeneric => isRelayCompatibleProviderType(widget.providerTypeId);

  bool get _hasKnownOfficialProtocol {
    final upper = widget.providerTypeId.trim().toUpperCase();
    return upper == 'DEEPSEEK' ||
        upper == 'OPENROUTER' ||
        upper == 'SILICONFLOW' ||
        upper == 'ZHIPU' ||
        upper == 'MINIMAX' ||
        upper == 'MOONSHOT' ||
        upper == 'OPENAI_CODEX';
  }

  List<core.ProviderBalanceProtocol> get _protocolOptions {
    if (_isGeneric) {
      return _relayProtocols;
    }
    if (widget.providerTypeId.trim().toUpperCase() == 'OPENAI_CODEX') {
      return _codexProtocols;
    }
    return _hasKnownOfficialProtocol ? _officialProtocols : _relayProtocols;
  }

  @override
  void didUpdateWidget(covariant ProviderBalanceCard oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (widget.protocol == core.ProviderBalanceProtocol.customHttpJson &&
        oldWidget.protocol != core.ProviderBalanceProtocol.customHttpJson) {
      _configExpanded = true;
    }
  }

  @override
  Widget build(BuildContext context) {
    if (widget.isLocalProvider) {
      return const SizedBox.shrink();
    }
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    final isDark = theme.brightness == Brightness.dark;
    final satin = SettingsSatinPalette.of(theme);
    final l10n = context.l10n;

    final snap = widget.snapshot;
    final isDisabled =
        widget.protocol == core.ProviderBalanceProtocol.unsupported;
    final status = isDisabled ? null : snap?.status;
    final isOk = !isDisabled && status == core.QuotaProbeStatus.ok;
    final isErr =
        !isDisabled &&
        (status == core.QuotaProbeStatus.unauthorized ||
            status == core.QuotaProbeStatus.error);
    final effectiveProtocol =
        widget.protocol != core.ProviderBalanceProtocol.auto
        ? widget.protocol
        : (snap != null &&
                  snap.protocol != core.ProviderBalanceProtocol.auto &&
                  snap.protocol != core.ProviderBalanceProtocol.unsupported
              ? snap.protocol
              : core.ProviderBalanceProtocol.auto);

    const emerald = Color(0xFF10B981);
    final accent = isOk
        ? (_providerQuotaIsAvailable(snap) ? emerald : scheme.error)
        : (isErr ? scheme.error : scheme.primary);

    final summaryText = (!isDisabled && snap != null)
        ? formatProviderQuotaCompactSummary(snap)
        : null;
    final bal = isDisabled ? null : snap?.balance;

    return Container(
      margin: const EdgeInsets.only(bottom: 12),
      decoration: BoxDecoration(
        color: isOk
            ? Color.alphaBlend(
                accent.withValues(alpha: isDark ? 0.065 : 0.04),
                satin.trackFill.withValues(alpha: isDark ? 0.65 : 0.50),
              )
            : satin.trackFill.withValues(alpha: isDark ? 0.55 : 0.45),
        borderRadius: BorderRadius.circular(12),
        border: Border.all(
          color: isOk
              ? accent.withValues(alpha: isDark ? 0.30 : 0.24)
              : (isErr
                    ? scheme.error.withValues(alpha: isDark ? 0.34 : 0.26)
                    : satin.trackBorder.withValues(alpha: 0.65)),
          width: 0.85,
        ),
      ),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        mainAxisSize: MainAxisSize.min,
        children: <Widget>[
          Padding(
            padding: const EdgeInsets.fromLTRB(12, 9, 10, 9),
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              mainAxisSize: MainAxisSize.min,
              children: <Widget>[
                Row(
                  children: <Widget>[
                    Container(
                      width: 26,
                      height: 26,
                      decoration: BoxDecoration(
                        color: accent.withValues(alpha: isDark ? 0.16 : 0.10),
                        borderRadius: BorderRadius.circular(7.5),
                      ),
                      alignment: Alignment.center,
                      child: Icon(
                        Icons.account_balance_wallet_outlined,
                        size: 14.5,
                        color: accent,
                      ),
                    ),
                    const SizedBox(width: 9),
                    Expanded(
                      child: Column(
                        crossAxisAlignment: CrossAxisAlignment.start,
                        mainAxisSize: MainAxisSize.min,
                        children: <Widget>[
                          Wrap(
                            spacing: 7,
                            runSpacing: 4,
                            crossAxisAlignment: WrapCrossAlignment.center,
                            children: <Widget>[
                              if (isOk && summaryText != null)
                                Text(
                                  summaryText,
                                  style: tabularTextStyle(
                                    theme.textTheme.titleMedium?.copyWith(
                                      fontSize: 15,
                                      fontWeight: FontWeight.w800,
                                      letterSpacing: -0.2,
                                      color: isDark
                                          ? scheme.onSurface
                                          : accent.withValues(alpha: 0.95),
                                    ),
                                  ),
                                )
                              else
                                Text(
                                  l10n.settingsModelBalanceTitle,
                                  style: theme.textTheme.titleSmall?.copyWith(
                                    fontSize: 13,
                                    fontWeight: FontWeight.w700,
                                  ),
                                ),
                              if (effectiveProtocol !=
                                  core.ProviderBalanceProtocol.auto)
                                _BalanceBadge(
                                  label: providerBalanceProtocolBadge(
                                    effectiveProtocol,
                                  ),
                                  color: isOk ? emerald : scheme.onSurfaceVariant,
                                )
                              else if (_isGeneric)
                                _BalanceBadge(
                                  label: 'Sub2API / New-API',
                                  color: scheme.onSurfaceVariant,
                                ),
                            ],
                          ),
                          const SizedBox(height: 1.5),
                          _buildStatusSubtitle(context, l10n, snap, bal),
                        ],
                      ),
                    ),
                    const SizedBox(width: 8),
                    _CompactProtocolButton(
                      expanded: _configExpanded,
                      label: providerBalanceProtocolBadge(widget.protocol),
                      onTap: () =>
                          setState(() => _configExpanded = !_configExpanded),
                    ),
                    const SizedBox(width: 6),
                    _BalanceRefreshButton(
                      probing: widget.probing,
                      enabled:
                          !widget.probing &&
                          widget.onProbe != null &&
                          widget.hasCredentials &&
                          widget.protocol !=
                              core.ProviderBalanceProtocol.unsupported,
                      label: widget.probing
                          ? l10n.settingsModelBalanceRefreshing
                          : l10n.settingsModelBalanceQuery,
                      onTap: widget.onProbe,
                    ),
                  ],
                ),
                if (isOk && snap != null && snap.windows.isNotEmpty) ...<Widget>[
                  _buildCompactWindows(context, snap),
                ],
              ],
            ),
          ),
          AnimatedSize(
            duration: const Duration(milliseconds: 210),
            curve: Curves.easeOutCubic,
            alignment: Alignment.topCenter,
            child: _configExpanded
                ? _buildProtocolConfigDrawer(context, l10n, scheme, isDark)
                : const SizedBox.shrink(),
          ),
        ],
      ),
    );
  }

  Widget _buildStatusSubtitle(
    BuildContext context,
    AppLocalizations l10n,
    core.ProviderQuotaSnapshot? snap,
    core.QuotaBalanceBreakdown? bal,
  ) {
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    final captionStyle = tabularTextStyle(
      theme.textTheme.bodySmall?.copyWith(
        fontSize: 11.2,
        height: 1.25,
        color: scheme.onSurfaceVariant.withValues(alpha: 0.85),
      ),
    );

    if (widget.protocol == core.ProviderBalanceProtocol.unsupported) {
      return Text(
        l10n.settingsModelBalanceProtocolOff,
        maxLines: 1,
        overflow: TextOverflow.ellipsis,
        style: captionStyle,
      );
    }

    if (snap == null) {
      return Text(
        widget.hasCredentials
            ? l10n.settingsModelBalanceNotQueried
            : l10n.settingsModelBalanceHintNeedKey,
        maxLines: 1,
        overflow: TextOverflow.ellipsis,
        style: captionStyle,
      );
    }

    if (snap.status == core.QuotaProbeStatus.ok) {
      final parts = <String>[];
      if (bal?.cashBalance != null &&
          bal?.grantedBalance != null &&
          (bal!.grantedBalance! > 0 || bal.cashBalance! > 0)) {
        parts.add(
          '${l10n.settingsQuotaCashLabel} ${formatCurrencyWithCode(bal.currency, bal.cashBalance!)}',
        );
        parts.add(
          '${l10n.settingsQuotaGrantedLabel} ${formatCurrencyWithCode(bal.currency, bal.grantedBalance!)}',
        );
      }
      if (bal?.dailyUsed != null) {
        parts.add(
          '${l10n.settingsQuotaDailyUsedLabel} ${formatCurrencyWithCode(bal!.currency, bal.dailyUsed!, decimals: 3)}',
        );
      }
      if (bal?.usedAmount != null) {
        parts.add(
          '${l10n.settingsQuotaUsedLabel} ${formatCurrencyWithCode(bal!.currency, bal.usedAmount!)}',
        );
      }
      if (parts.isEmpty && snap.plan != null && snap.plan!.isNotEmpty) {
        parts.add(snap.plan!);
      }
      if (parts.isEmpty) {
        parts.add(l10n.settingsQuotaStatusOk);
      }
      return Text(
        parts.join(' · '),
        maxLines: 1,
        overflow: TextOverflow.ellipsis,
        style: captionStyle,
      );
    }

    if (snap.status == core.QuotaProbeStatus.stale) {
      return Text(
        l10n.settingsModelBalanceNotQueried,
        maxLines: 1,
        overflow: TextOverflow.ellipsis,
        style: captionStyle,
      );
    }

    final errorText = snap.error?.trim();
    return Text(
      (errorText != null && errorText.isNotEmpty)
          ? errorText
          : (snap.status == core.QuotaProbeStatus.unsupported
                ? l10n.settingsQuotaStatusUnsupported
                : l10n.settingsQuotaStatusError),
      maxLines: 2,
      overflow: TextOverflow.ellipsis,
      style: captionStyle?.copyWith(
        color: snap.status == core.QuotaProbeStatus.unsupported
            ? scheme.onSurfaceVariant
            : scheme.error.withValues(alpha: 0.9),
      ),
    );
  }

  Widget _buildCompactWindows(
    BuildContext context,
    core.ProviderQuotaSnapshot snap,
  ) {
    final codexWindows = _codexRateLimitWindows(snap);
    if (codexWindows.isNotEmpty) {
      return _buildCodexQuotaLayers(context, codexWindows);
    }
    final windows = snap.windows
        .where((w) => w.kind != core.QuotaWindowKind.balance)
        .toList();
    if (windows.isEmpty) {
      return const SizedBox.shrink();
    }
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    final isDark = theme.brightness == Brightness.dark;
    return Padding(
      padding: const EdgeInsets.only(top: 7),
      child: Wrap(
        spacing: 6,
        runSpacing: 5,
        children: <Widget>[
          for (final w in windows)
            Container(
              padding: const EdgeInsets.symmetric(horizontal: 7.5, vertical: 3),
              decoration: BoxDecoration(
                color: scheme.onSurface.withValues(
                  alpha: isDark ? 0.055 : 0.04,
                ),
                borderRadius: BorderRadius.circular(7),
                border: Border.all(
                  color: scheme.outlineVariant.withValues(alpha: 0.25),
                  width: 0.75,
                ),
              ),
              child: Text(
                w.display.isNotEmpty ? '${w.name}: ${w.display}' : w.name,
                style: tabularTextStyle(
                  theme.textTheme.labelSmall?.copyWith(
                    fontSize: 10.5,
                    fontWeight: FontWeight.w600,
                    color: scheme.onSurfaceVariant,
                  ),
                ),
              ),
            ),
        ],
      ),
    );
  }

  Widget _buildCodexQuotaLayers(
    BuildContext context,
    List<core.QuotaWindow> windows,
  ) {
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    final isDark = theme.brightness == Brightness.dark;
    return Padding(
      padding: const EdgeInsets.only(top: 7),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: <Widget>[
          for (final window in windows)
            Padding(
              padding: const EdgeInsets.only(bottom: 6),
              child: Container(
                padding: const EdgeInsets.symmetric(horizontal: 9, vertical: 7),
                decoration: BoxDecoration(
                  color: scheme.onSurface.withValues(
                    alpha: isDark ? 0.055 : 0.04,
                  ),
                  borderRadius: BorderRadius.circular(8),
                  border: Border.all(
                    color: scheme.outlineVariant.withValues(alpha: 0.25),
                    width: 0.75,
                  ),
                ),
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.stretch,
                  children: <Widget>[
                    Row(
                      children: <Widget>[
                        Expanded(
                          child: Text(
                            _codexQuotaWindowLabel(window),
                            style: theme.textTheme.labelSmall?.copyWith(
                              fontSize: 11,
                              fontWeight: FontWeight.w700,
                              color: scheme.onSurface,
                            ),
                          ),
                        ),
                        Text(
                          _codexQuotaWindowValue(window),
                          style: tabularTextStyle(
                            theme.textTheme.labelSmall?.copyWith(
                              fontSize: 10.5,
                              fontWeight: FontWeight.w600,
                              color: scheme.onSurfaceVariant,
                            ),
                          ),
                        ),
                      ],
                    ),
                    const SizedBox(height: 5),
                    ClipRRect(
                      borderRadius: BorderRadius.circular(999),
                      child: LinearProgressIndicator(
                        minHeight: 4,
                        value: (_codexQuotaRemainingPercent(window) ?? 0) / 100,
                        backgroundColor: scheme.onSurface.withValues(
                          alpha: isDark ? 0.12 : 0.08,
                        ),
                        valueColor: AlwaysStoppedAnimation<Color>(
                          _codexQuotaWindowTint(window, scheme),
                        ),
                      ),
                    ),
                  ],
                ),
              ),
            ),
        ],
      ),
    );
  }

  Widget _buildProtocolConfigDrawer(
    BuildContext context,
    AppLocalizations l10n,
    ColorScheme scheme,
    bool isDark,
  ) {
    final theme = Theme.of(context);
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      mainAxisSize: MainAxisSize.min,
      children: <Widget>[
        Container(
          height: 0.75,
          color: scheme.outlineVariant.withValues(alpha: isDark ? 0.22 : 0.30),
        ),
        Padding(
          padding: const EdgeInsets.fromLTRB(12, 10, 12, 11),
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            mainAxisSize: MainAxisSize.min,
            children: <Widget>[
              Text(
                l10n.settingsModelBalanceProtocolLabel,
                style: theme.textTheme.labelSmall?.copyWith(
                  fontSize: 11,
                  fontWeight: FontWeight.w600,
                  color: scheme.onSurfaceVariant,
                ),
              ),
              const SizedBox(height: 6),
              Wrap(
                spacing: 5,
                runSpacing: 5,
                children: <Widget>[
                  for (final item in _protocolOptions)
                    _ProtocolSelectPill(
                      label: providerBalanceProtocolLabel(
                        l10n,
                        item,
                        isGeneric: _isGeneric,
                      ),
                      selected: widget.protocol == item,
                      onTap: () => widget.onProtocolChanged(item),
                    ),
                ],
              ),
              if (widget.protocol ==
                  core.ProviderBalanceProtocol.customHttpJson) ...<Widget>[
                const SizedBox(height: 10),
                Row(
                  children: <Widget>[
                    Expanded(
                      flex: 5,
                      child: TextField(
                        controller: widget.customPathController,
                        decoration: satinCompactInputDecoration(
                          context,
                          label: l10n.settingsQuotaDialogCustomPath,
                          hintText: '/api/user/self',
                        ),
                        style: theme.textTheme.bodySmall?.copyWith(
                          fontSize: 12,
                          fontFamily: 'monospace',
                        ),
                      ),
                    ),
                    const SizedBox(width: 8),
                    Expanded(
                      flex: 5,
                      child: TextField(
                        controller: widget.customAmountPathController,
                        decoration: satinCompactInputDecoration(
                          context,
                          label: l10n.settingsQuotaDialogAmountJsonPath,
                          hintText: 'data.quota / 500000',
                        ),
                        style: theme.textTheme.bodySmall?.copyWith(
                          fontSize: 12,
                          fontFamily: 'monospace',
                        ),
                      ),
                    ),
                  ],
                ),
                const SizedBox(height: 8),
                Row(
                  children: <Widget>[
                    Expanded(
                      child: TextField(
                        controller: widget.customCurrencyPathController,
                        decoration: satinCompactInputDecoration(
                          context,
                          label: l10n.settingsQuotaDialogCurrencyJsonPath,
                          hintText: 'data.currency',
                        ),
                        style: theme.textTheme.bodySmall?.copyWith(
                          fontSize: 12,
                          fontFamily: 'monospace',
                        ),
                      ),
                    ),
                    const SizedBox(width: 8),
                    SizedBox(
                      width: 96,
                      child: TextField(
                        controller: widget.customCurrencyController,
                        decoration: satinCompactInputDecoration(
                          context,
                          label: 'USD / CNY',
                          hintText: 'USD',
                        ),
                        style: theme.textTheme.bodySmall?.copyWith(
                          fontSize: 12,
                          fontFamily: 'monospace',
                        ),
                      ),
                    ),
                  ],
                ),
              ],
            ],
          ),
        ),
      ],
    );
  }
}

class _BalanceBadge extends StatelessWidget {
  const _BalanceBadge({required this.label, required this.color});

  final String label;
  final Color color;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final isDark = theme.brightness == Brightness.dark;
    return Container(
      padding: const EdgeInsets.symmetric(horizontal: 6, vertical: 1.5),
      decoration: BoxDecoration(
        color: color.withValues(alpha: isDark ? 0.14 : 0.08),
        borderRadius: BorderRadius.circular(5.5),
        border: Border.all(
          color: color.withValues(alpha: isDark ? 0.28 : 0.20),
          width: 0.7,
        ),
      ),
      child: Text(
        label,
        style: theme.textTheme.labelSmall?.copyWith(
          fontSize: 10,
          fontWeight: FontWeight.w600,
          color: isDark
              ? theme.colorScheme.onSurface.withValues(alpha: 0.88)
              : color,
        ),
      ),
    );
  }
}

class _CompactProtocolButton extends StatelessWidget {
  const _CompactProtocolButton({
    required this.expanded,
    required this.label,
    required this.onTap,
  });

  final bool expanded;
  final String label;
  final VoidCallback onTap;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    final isDark = theme.brightness == Brightness.dark;
    final satin = SettingsSatinPalette.of(theme);
    return InkWell(
      borderRadius: BorderRadius.circular(8),
      onTap: onTap,
      child: Container(
        padding: const EdgeInsets.symmetric(horizontal: 8, vertical: 4.5),
        decoration: BoxDecoration(
          color: expanded
              ? scheme.primary.withValues(alpha: isDark ? 0.15 : 0.09)
              : satin.trackFill.withValues(alpha: 0.85),
          borderRadius: BorderRadius.circular(8),
          border: Border.all(
            color: expanded
                ? scheme.primary.withValues(alpha: 0.35)
                : satin.trackBorder.withValues(alpha: 0.75),
            width: 0.8,
          ),
        ),
        child: Row(
          mainAxisSize: MainAxisSize.min,
          children: <Widget>[
            Text(
              label,
              style: theme.textTheme.labelSmall?.copyWith(
                fontSize: 11,
                fontWeight: FontWeight.w600,
                color: expanded ? scheme.primary : scheme.onSurfaceVariant,
              ),
            ),
            const SizedBox(width: 2),
            AnimatedRotation(
              turns: expanded ? 0.5 : 0.0,
              duration: const Duration(milliseconds: 180),
              child: Icon(
                Icons.keyboard_arrow_down_rounded,
                size: 14,
                color: expanded ? scheme.primary : scheme.onSurfaceVariant,
              ),
            ),
          ],
        ),
      ),
    );
  }
}

class _BalanceRefreshButton extends StatelessWidget {
  const _BalanceRefreshButton({
    required this.probing,
    required this.enabled,
    required this.label,
    required this.onTap,
  });

  final bool probing;
  final bool enabled;
  final String label;
  final VoidCallback? onTap;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    final isDark = theme.brightness == Brightness.dark;
    final fg = enabled
        ? scheme.primary
        : scheme.onSurfaceVariant.withValues(alpha: 0.45);

    return InkWell(
      borderRadius: BorderRadius.circular(8),
      onTap: enabled ? onTap : null,
      child: Container(
        padding: const EdgeInsets.symmetric(horizontal: 8.5, vertical: 4.5),
        decoration: BoxDecoration(
          color: enabled
              ? scheme.primary.withValues(alpha: isDark ? 0.14 : 0.09)
              : scheme.onSurface.withValues(alpha: 0.04),
          borderRadius: BorderRadius.circular(8),
          border: Border.all(
            color: enabled
                ? scheme.primary.withValues(alpha: isDark ? 0.32 : 0.24)
                : scheme.outlineVariant.withValues(alpha: 0.22),
            width: 0.8,
          ),
        ),
        child: Row(
          mainAxisSize: MainAxisSize.min,
          children: <Widget>[
            if (probing)
              SizedBox(
                width: 11.5,
                height: 11.5,
                child: M3LoadingIndicator(strokeWidth: 1.6, color: fg),
              )
            else
              Icon(Icons.refresh_rounded, size: 13.5, color: fg),
            const SizedBox(width: 4),
            Text(
              label,
              style: theme.textTheme.labelSmall?.copyWith(
                fontSize: 11,
                fontWeight: FontWeight.w600,
                color: fg,
              ),
            ),
          ],
        ),
      ),
    );
  }
}

class _ProtocolSelectPill extends StatelessWidget {
  const _ProtocolSelectPill({
    required this.label,
    required this.selected,
    required this.onTap,
  });

  final String label;
  final bool selected;
  final VoidCallback onTap;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    final isDark = theme.brightness == Brightness.dark;
    return InkWell(
      borderRadius: BorderRadius.circular(7),
      onTap: onTap,
      child: AnimatedContainer(
        duration: const Duration(milliseconds: 140),
        padding: const EdgeInsets.symmetric(horizontal: 8, vertical: 4.5),
        decoration: BoxDecoration(
          color: selected
              ? scheme.primary.withValues(alpha: isDark ? 0.16 : 0.10)
              : scheme.onSurface.withValues(alpha: isDark ? 0.055 : 0.04),
          borderRadius: BorderRadius.circular(7),
          border: Border.all(
            color: selected
                ? scheme.primary.withValues(alpha: isDark ? 0.42 : 0.32)
                : scheme.outlineVariant.withValues(alpha: 0.24),
            width: 0.8,
          ),
        ),
        child: Text(
          label,
          style: theme.textTheme.labelSmall?.copyWith(
            fontSize: 11,
            fontWeight: selected ? FontWeight.w600 : FontWeight.w500,
            color: selected
                ? (isDark ? scheme.onSurface : scheme.primary)
                : scheme.onSurfaceVariant,
          ),
        ),
      ),
    );
  }
}
