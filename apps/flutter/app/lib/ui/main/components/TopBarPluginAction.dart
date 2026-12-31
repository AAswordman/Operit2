// ignore_for_file: file_names

import 'package:flutter/material.dart';
import 'package:flutter_miuix/miuix.dart';
import 'package:operit2/l10n/AppLocalization.dart';
import 'package:operit_ui/operit_ui.dart';

import '../../common/OperitPopupAnimation.dart';
import '../navigation/AppNavigationModels.dart';

/// Shares a single toolbar slot between all registered app bar entries.
class TopBarPluginAction extends StatelessWidget {
  /// Keeps the catalog order and delegates routing to the owning shell.
  const TopBarPluginAction({
    super.key,
    required this.entries,
    required this.onSelected,
    this.iconPadding = ThemeTopBarChrome.trailingIconPadding,
  });

  final List<NavigationEntrySpec> entries;
  final ValueChanged<NavigationEntrySpec> onSelected;
  final EdgeInsetsGeometry iconPadding;

  /// Opens a lone action directly and groups multiple actions in a scrolling menu.
  @override
  Widget build(BuildContext context) {
    if (entries.isEmpty) return const SizedBox.shrink();
    final color = Theme.of(context).colorScheme.onSurface;
    if (ThemeUiEngineScope.isMiuixOf(context)) {
      if (entries.length == 1) {
        return SizedBox.fromSize(
          size: ThemeTopBarChrome.actionSize,
          child: Center(
            child: MiuixGlassIconButton(
              onPressed: () => onSelected(entries.single),
              inheritTopBarMaterial: false,
              size: 36,
              tooltip: entries.single.title,
              semanticLabel: entries.single.title,
              child: MiuixIcon(
                icon: entries.single.icon,
                size: 20,
                tint: color,
              ),
            ),
          ),
        );
      }
      return SizedBox.fromSize(
        size: ThemeTopBarChrome.actionSize,
        child: Center(
          child: OperitPopupMenuButton<NavigationEntrySpec>(
            tooltip: context.l10n.settingsToolsPlugins,
            onSelected: onSelected,
            constraints: const BoxConstraints(
              minWidth: 200,
              maxWidth: 280,
              maxHeight: 360,
            ),
            itemBuilder: (context) => [
              for (final entry in entries)
                PopupMenuItem(
                  value: entry,
                  height: 44,
                  child: Row(
                    children: [
                      MiuixIcon(icon: entry.icon, size: 18, tint: color),
                      const SizedBox(width: 12),
                      Expanded(
                        child: Text(
                          entry.title,
                          maxLines: 2,
                          overflow: TextOverflow.ellipsis,
                        ),
                      ),
                    ],
                  ),
                ),
            ],
          ),
        ),
      );
    }
    return SizedBox.fromSize(
      size: ThemeTopBarChrome.actionSize,
      child: entries.length == 1
          ? IconButton(
              tooltip: entries.single.title,
              padding: iconPadding,
              icon: Icon(entries.single.icon, color: color, size: 20),
              onPressed: () => onSelected(entries.single),
            )
          : PopupMenuButton<NavigationEntrySpec>(
              tooltip: context.l10n.settingsToolsPlugins,
              position: PopupMenuPosition.under,
              padding: iconPadding,
              icon: Icon(Icons.extension_outlined, color: color, size: 20),
              constraints: const BoxConstraints(
                minWidth: 176,
                maxWidth: 280,
                maxHeight: 360,
              ),
              onSelected: onSelected,
              itemBuilder: (context) => [
                for (final entry in entries)
                  PopupMenuItem(
                    value: entry,
                    child: Row(
                      children: [
                        Icon(entry.icon, size: 20),
                        const SizedBox(width: 12),
                        Flexible(
                          child: Text(
                            entry.title,
                            maxLines: 2,
                            overflow: TextOverflow.ellipsis,
                          ),
                        ),
                      ],
                    ),
                  ),
              ],
            ),
    );
  }
}
