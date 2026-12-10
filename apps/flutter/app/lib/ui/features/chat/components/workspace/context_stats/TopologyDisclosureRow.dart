// ignore_for_file: file_names

import 'package:flutter/material.dart';
import 'package:operit_ui/operit_ui.dart' show OperitFontWeight;

import '../../../../../../l10n/generated/app_localizations.dart';

/// A compact expand and collapse control inside the topology menu.
class TopologyDisclosureRow extends StatelessWidget {
  /// Creates a disclosure whose expanded state is owned by its section.
  const TopologyDisclosureRow({
    super.key,
    required this.label,
    required this.expanded,
    required this.onTap,
  });

  final String label;
  final bool expanded;
  final VoidCallback onTap;

  /// Uses the same sizing and colors for disclosures throughout the menu.
  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final colors = theme.colorScheme;
    final l10n = AppLocalizations.of(context)!;
    final radius = BorderRadius.circular(8);
    final rtl = Directionality.of(context) == TextDirection.rtl;
    return Semantics(
      button: true,
      expanded: expanded,
      child: Material(
        type: MaterialType.transparency,
        child: InkWell(
          onTap: onTap,
          borderRadius: radius,
          child: Ink(
            padding: const EdgeInsets.symmetric(horizontal: 8, vertical: 5),
            decoration: BoxDecoration(
              color: colors.onSurface.withValues(alpha: 0.03),
              borderRadius: radius,
              border: Border.all(
                color: colors.outlineVariant.withValues(alpha: 0.35),
              ),
            ),
            child: Row(
              children: [
                AnimatedRotation(
                  turns: expanded ? (rtl ? -0.25 : 0.25) : 0,
                  duration: const Duration(milliseconds: 180),
                  curve: Curves.easeOutCubic,
                  child: Icon(
                    Icons.chevron_right_rounded,
                    size: 15,
                    color: colors.onSurfaceVariant,
                  ),
                ),
                const SizedBox(width: 4),
                Expanded(
                  child: Text(
                    label,
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                    style: theme.textTheme.labelSmall?.copyWith(
                      fontSize: 11.5,
                      color: colors.onSurfaceVariant,
                      fontWeight: OperitFontWeight.medium,
                    ),
                  ),
                ),
                const SizedBox(width: 4),
                Text(
                  expanded ? l10n.commonCollapse : l10n.commonExpand,
                  style: theme.textTheme.labelSmall?.copyWith(
                    fontSize: 10.5,
                    color: colors.onSurfaceVariant.withValues(alpha: 0.72),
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
