// ignore_for_file: file_names

import 'package:flutter/material.dart';
import 'package:operit_ui/operit_ui.dart' show OperitFontWeight;

import '../../../../core/proxy/generated/CoreProxyClients.g.dart';
import '../../../../core/proxy/generated/CoreProxyModels.g.dart' as core_proxy;
import 'package:operit2/l10n/AppLocalization.dart';
import '../components/SettingsSatinControls.dart';
import 'ProviderLogo.dart';

/// Reads the name declared by Core for the current application language.
String providerCatalogDisplayName(
  BuildContext context,
  core_proxy.ProviderCatalogEntry entry,
) {
  return entry.displayNames[Localizations.localeOf(context).languageCode]!;
}

/// Searches and groups the provider definitions supplied by the active Core.
class ProviderTypePicker extends StatelessWidget {
  const ProviderTypePicker({
    super.key,
    required this.entries,
    required this.configuredProviderTypeIds,
    required this.selectedProviderTypeId,
    required this.onSelected,
    this.clients,
  });

  final List<core_proxy.ProviderCatalogEntry> entries;
  final Set<String> configuredProviderTypeIds;
  final String? selectedProviderTypeId;
  final ValueChanged<core_proxy.ProviderCatalogEntry> onSelected;

  /// Reads the logos of the plugin packages the entries come from.
  final GeneratedCoreProxyClients? clients;

  /// Adapts model provider metadata to the shared picker.
  @override
  Widget build(BuildContext context) {
    return ProviderPicker(
      entries: [
        for (final entry in entries)
          if (entry.providerTypeId != core_proxy.ApiProviderType.other.value)
            ProviderPickerEntry(
              id: entry.providerTypeId,
              name: providerCatalogDisplayName(context, entry),
              category: entry.category,
              searchNames: [entry.displayName, ...entry.displayNames.values],
              logoAsset: entry.logoAsset,
              logoColored: entry.logoColored,
              packageName: entry.pluginPackageName,
              onTap: () => onSelected(entry),
            ),
      ],
      configuredProviderTypeIds: configuredProviderTypeIds,
      selectedProviderTypeId: selectedProviderTypeId,
      showEmptyPluginCategory: true,
      clients: clients,
    );
  }
}

/// Metadata and action for one choice in a provider picker.
class ProviderPickerEntry {
  const ProviderPickerEntry({
    required this.id,
    required this.name,
    required this.category,
    required this.onTap,
    this.searchNames = const [],
    this.logoAsset,
    this.logoColored = false,
    this.packageName,
  });

  final String id;
  final String name;
  final String category;
  final VoidCallback onTap;
  final List<String> searchNames;
  final String? logoAsset;
  final bool logoColored;
  final String? packageName;
}

/// Displays searchable provider tiles grouped by category.
class ProviderPicker extends StatefulWidget {
  const ProviderPicker({
    super.key,
    required this.entries,
    required this.configuredProviderTypeIds,
    required this.selectedProviderTypeId,
    this.showEmptyPluginCategory = false,
    this.clients,
  });

  final List<ProviderPickerEntry> entries;
  final Set<String> configuredProviderTypeIds;
  final String? selectedProviderTypeId;
  final bool showEmptyPluginCategory;
  final GeneratedCoreProxyClients? clients;

  /// Creates the search and scroll state.
  @override
  State<ProviderPicker> createState() => _ProviderPickerState();
}

class _ProviderPickerState extends State<ProviderPicker>
    with SingleTickerProviderStateMixin {
  static const _categories = <String>[
    'subscription',
    'plugin',
    'vendor',
    'relay',
    'local',
    'custom',
  ];

  final _searchController = TextEditingController();
  final _searchFocusNode = FocusNode();
  final _scrollController = ScrollController();
  late final AnimationController _entranceController;
  String _query = '';
  bool _searchFocused = false;

  @override
  void initState() {
    super.initState();
    _searchFocusNode.addListener(_onSearchFocusChanged);
    _entranceController = AnimationController(
      vsync: this,
      duration: const Duration(milliseconds: 360),
    )..forward();
  }

  void _onSearchFocusChanged() {
    if (_searchFocused != _searchFocusNode.hasFocus) {
      setState(() => _searchFocused = _searchFocusNode.hasFocus);
    }
  }

  @override
  void dispose() {
    _searchFocusNode
      ..removeListener(_onSearchFocusChanged)
      ..dispose();
    _searchController.dispose();
    _scrollController.dispose();
    _entranceController.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final l10n = context.l10n;
    final theme = Theme.of(context);
    final colorScheme = theme.colorScheme;
    final query = _query.trim().toLowerCase();
    final entries = widget.entries
        .where((entry) {
          return query.isEmpty ||
              entry.id.toLowerCase().contains(query) ||
              entry.name.toLowerCase().contains(query) ||
              entry.searchNames.any(
                (name) => name.toLowerCase().contains(query),
              );
        })
        .toList(growable: false);
    final groups = <String, List<ProviderPickerEntry>>{
      for (final category in _categories)
        category: entries
            .where((entry) => entry.category == category)
            .toList(growable: false),
    };
    final visibleGroups = <MapEntry<String, List<ProviderPickerEntry>>>[
      for (final group in groups.entries)
        if (group.value.isNotEmpty ||
            (widget.showEmptyPluginCategory &&
                group.key == 'plugin' &&
                query.isEmpty))
          group,
    ];

    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: <Widget>[
        _CompactSatinSearchBar(
          controller: _searchController,
          focusNode: _searchFocusNode,
          focused: _searchFocused,
          query: _query,
          hintText: l10n.settingsModelProviderSearch,
          clearTooltip: l10n.clearSearch,
          matchCount: query.isNotEmpty ? entries.length : null,
          onChanged: (value) => setState(() => _query = value),
          onClear: () {
            _searchController.clear();
            setState(() => _query = '');
          },
        ),
        const SizedBox(height: 12),
        Expanded(
          child: LayoutBuilder(
            builder: (context, constraints) {
              final textScale = MediaQuery.textScalerOf(context).scale(14) / 14;
              const desktopBreakpoint = 560.0;
              final isDesktopGrid = constraints.maxWidth >= desktopBreakpoint;
              final columns = isDesktopGrid
                  ? (textScale > 1.35 ? 3 : 4)
                  : 0;
              const spacing = 7.0;
              const runSpacing = 5.0;
              final tileWidth = isDesktopGrid
                  ? ((constraints.maxWidth - (columns - 1) * spacing) / columns)
                        .clamp(110.0, double.infinity)
                  : null;
              final tileHeight =
                  (MediaQuery.textScalerOf(context).scale(12.5) * 1.35 + 19)
                      .clamp(36.0, 54.0);

              if (entries.isEmpty && query.isNotEmpty) {
                return Center(
                  child: Column(
                    mainAxisSize: MainAxisSize.min,
                    children: <Widget>[
                      Container(
                        width: 44,
                        height: 44,
                        decoration: BoxDecoration(
                          shape: BoxShape.circle,
                          color: colorScheme.onSurface.withValues(alpha: 0.05),
                          border: Border.all(
                            color: colorScheme.outlineVariant.withValues(
                              alpha: 0.24,
                            ),
                          ),
                        ),
                        child: Icon(
                          Icons.search_off_rounded,
                          size: 20,
                          color: colorScheme.onSurfaceVariant.withValues(
                            alpha: 0.72,
                          ),
                        ),
                      ),
                      const SizedBox(height: 10),
                      Text(
                        l10n.settingsModelProviderSearchEmpty,
                        style: theme.textTheme.bodySmall?.copyWith(
                          color: colorScheme.onSurfaceVariant,
                        ),
                      ),
                    ],
                  ),
                );
              }

              return Scrollbar(
                controller: _scrollController,
                child: ListView.builder(
                  controller: _scrollController,
                  padding: const EdgeInsets.only(bottom: 6),
                  itemCount: visibleGroups.length,
                  itemBuilder: (context, index) {
                    final group = visibleGroups[index];
                    final start = (index * 0.07).clamp(0.0, 0.45);
                    final end = (start + 0.55).clamp(0.0, 1.0);
                    final sectionAnimation = CurvedAnimation(
                      parent: _entranceController,
                      curve: Interval(start, end, curve: Curves.easeOutCubic),
                    );
                    return AnimatedBuilder(
                      animation: sectionAnimation,
                      builder: (context, child) {
                        final t = sectionAnimation.value;
                        return Opacity(
                          opacity: t,
                          child: Transform.translate(
                            offset: Offset(0, 8 * (1.0 - t)),
                            child: child,
                          ),
                        );
                      },
                      child: Padding(
                        padding: EdgeInsets.only(
                          bottom: index == visibleGroups.length - 1 ? 4 : 13,
                        ),
                        child: Column(
                          crossAxisAlignment: CrossAxisAlignment.start,
                          children: <Widget>[
                            _CategoryHeader(
                              title: _categoryName(l10n, group.key),
                              count: group.value.isNotEmpty
                                  ? group.value.length
                                  : null,
                            ),
                            const SizedBox(height: 7),
                            if (group.value.isEmpty)
                              Container(
                                width: double.infinity,
                                padding: const EdgeInsets.symmetric(
                                  horizontal: 11,
                                  vertical: 9,
                                ),
                                decoration: BoxDecoration(
                                  color: colorScheme.onSurface.withValues(
                                    alpha: 0.03,
                                  ),
                                  borderRadius: BorderRadius.circular(10),
                                  border: Border.all(
                                    color: colorScheme.outlineVariant
                                        .withValues(alpha: 0.22),
                                    width: 0.8,
                                  ),
                                ),
                                child: Text(
                                  l10n.settingsModelProviderCategoryPluginEmpty,
                                  style: theme.textTheme.bodySmall?.copyWith(
                                    fontSize: 12,
                                    color: colorScheme.onSurfaceVariant,
                                  ),
                                ),
                              )
                            else
                              Wrap(
                                spacing: isDesktopGrid ? spacing : 4.0,
                                runSpacing: runSpacing,
                                children: <Widget>[
                                  for (final entry in group.value)
                                    ConstrainedBox(
                                      constraints: isDesktopGrid
                                          ? BoxConstraints.tightFor(
                                              width: tileWidth,
                                              height: tileHeight,
                                            )
                                          : BoxConstraints(
                                              minHeight: tileHeight,
                                              maxHeight: tileHeight,
                                              maxWidth: constraints.maxWidth,
                                            ),
                                      child: _ProviderTile(
                                        entry: entry,
                                        selected:
                                            entry.id ==
                                            widget.selectedProviderTypeId,
                                        configured: widget
                                            .configuredProviderTypeIds
                                            .contains(entry.id),
                                        expandWidth: isDesktopGrid,
                                        clients: widget.clients,
                                      ),
                                    ),
                                ],
                              ),
                          ],
                        ),
                      ),
                    );
                  },
                ),
              );
            },
          ),
        ),
      ],
    );
  }

  String _categoryName(AppLocalizations l10n, String category) {
    return switch (category) {
      'subscription' => l10n.settingsModelProviderCategorySubscription,
      'plugin' => l10n.settingsModelProviderCategoryPlugin,
      'vendor' => l10n.settingsModelProviderCategoryVendor,
      'relay' => l10n.settingsModelProviderCategoryRelay,
      'local' => l10n.settingsModelProviderCategoryLocal,
      'custom' => l10n.settingsModelProviderCategoryCustom,
      _ => throw StateError('Unknown provider category: $category'),
    };
  }
}

class _CompactSatinSearchBar extends StatelessWidget {
  const _CompactSatinSearchBar({
    required this.controller,
    required this.focusNode,
    required this.focused,
    required this.query,
    required this.hintText,
    required this.clearTooltip,
    required this.onChanged,
    required this.onClear,
    this.matchCount,
  });

  final TextEditingController controller;
  final FocusNode focusNode;
  final bool focused;
  final String query;
  final String hintText;
  final String clearTooltip;
  final ValueChanged<String> onChanged;
  final VoidCallback onClear;
  final int? matchCount;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    final isDark = theme.brightness == Brightness.dark;
    final satin = SettingsSatinPalette.of(theme);

    return AnimatedContainer(
      duration: const Duration(milliseconds: 180),
      curve: Curves.easeOutCubic,
      height: 36,
      padding: const EdgeInsets.symmetric(horizontal: 10),
      decoration: BoxDecoration(
        color: focused
            ? Color.alphaBlend(
                scheme.primary.withValues(alpha: isDark ? 0.06 : 0.03),
                satin.trackFill,
              )
            : satin.trackFill,
        borderRadius: BorderRadius.circular(10.5),
        border: Border.all(
          color: focused
              ? scheme.primary.withValues(alpha: 0.58)
              : satin.trackBorder,
          width: focused ? 1.05 : 0.85,
        ),
        boxShadow: focused
            ? <BoxShadow>[
                BoxShadow(
                  color: scheme.primary.withValues(
                    alpha: isDark ? 0.16 : 0.10,
                  ),
                  blurRadius: 8,
                  spreadRadius: -2,
                ),
              ]
            : const <BoxShadow>[],
      ),
      child: Row(
        children: <Widget>[
          Icon(
            Icons.search_rounded,
            size: 15.5,
            color: focused || query.isNotEmpty
                ? scheme.primary
                : scheme.onSurfaceVariant.withValues(alpha: 0.78),
          ),
          const SizedBox(width: 8),
          Expanded(
            child: TextField(
              controller: controller,
              focusNode: focusNode,
              onChanged: onChanged,
              style: theme.textTheme.bodyMedium?.copyWith(
                fontSize: 13,
                height: 1.2,
              ),
              textAlignVertical: TextAlignVertical.center,
              decoration: InputDecoration(
                isDense: true,
                filled: false,
                border: InputBorder.none,
                enabledBorder: InputBorder.none,
                focusedBorder: InputBorder.none,
                contentPadding: const EdgeInsets.symmetric(vertical: 7),
                hintText: hintText,
                hintStyle: theme.textTheme.bodyMedium?.copyWith(
                  fontSize: 12.5,
                  color: scheme.onSurfaceVariant.withValues(alpha: 0.62),
                ),
              ),
            ),
          ),
          if (matchCount != null) ...<Widget>[
            const SizedBox(width: 6),
            Container(
              padding: const EdgeInsets.symmetric(horizontal: 6, vertical: 2),
              decoration: BoxDecoration(
                color: scheme.primary.withValues(alpha: isDark ? 0.16 : 0.10),
                borderRadius: BorderRadius.circular(6),
              ),
              child: Text(
                '$matchCount',
                style: theme.textTheme.labelSmall?.copyWith(
                  fontSize: 10.5,
                  fontWeight: FontWeight.w700,
                  color: isDark ? scheme.onSurface : scheme.primary,
                ),
              ),
            ),
          ],
          AnimatedSwitcher(
            duration: const Duration(milliseconds: 150),
            transitionBuilder: (child, animation) => FadeTransition(
              opacity: animation,
              child: ScaleTransition(scale: animation, child: child),
            ),
            child: query.isEmpty
                ? const SizedBox.shrink(key: ValueKey('empty'))
                : Padding(
                    key: const ValueKey('clear'),
                    padding: const EdgeInsets.only(left: 4),
                    child: Tooltip(
                      message: clearTooltip,
                      child: InkWell(
                        borderRadius: BorderRadius.circular(99),
                        onTap: onClear,
                        child: Container(
                          width: 20,
                          height: 20,
                          decoration: BoxDecoration(
                            shape: BoxShape.circle,
                            color: scheme.onSurface.withValues(
                              alpha: isDark ? 0.10 : 0.08,
                            ),
                          ),
                          child: Icon(
                            Icons.close_rounded,
                            size: 13,
                            color: scheme.onSurfaceVariant,
                          ),
                        ),
                      ),
                    ),
                  ),
          ),
        ],
      ),
    );
  }
}

class _CategoryHeader extends StatelessWidget {
  const _CategoryHeader({required this.title, this.count});

  final String title;
  final int? count;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    final isDark = theme.brightness == Brightness.dark;

    return Padding(
      padding: const EdgeInsets.symmetric(horizontal: 2),
      child: Row(
        children: <Widget>[
          Container(
            width: 2.5,
            height: 11,
            decoration: BoxDecoration(
              color: scheme.primary.withValues(alpha: 0.72),
              borderRadius: BorderRadius.circular(2),
            ),
          ),
          const SizedBox(width: 6),
          Text(
            title,
            style: theme.textTheme.labelLarge?.copyWith(
              fontSize: 11.5,
              color: scheme.onSurfaceVariant,
              fontWeight: FontWeight.w700,
              letterSpacing: 0.25,
            ),
          ),
          if (count != null) ...<Widget>[
            const SizedBox(width: 6),
            Text(
              '$count',
              style: theme.textTheme.labelSmall?.copyWith(
                fontSize: 10.5,
                color: scheme.onSurfaceVariant.withValues(alpha: 0.56),
                fontWeight: FontWeight.w600,
              ),
            ),
          ],
          const SizedBox(width: 8),
          Expanded(
            child: Container(
              height: 0.75,
              decoration: BoxDecoration(
                gradient: LinearGradient(
                  colors: <Color>[
                    scheme.outlineVariant.withValues(
                      alpha: isDark ? 0.30 : 0.42,
                    ),
                    scheme.outlineVariant.withValues(alpha: 0),
                  ],
                ),
              ),
            ),
          ),
        ],
      ),
    );
  }
}

class _ProviderTile extends StatefulWidget {
  const _ProviderTile({
    required this.entry,
    required this.selected,
    required this.configured,
    required this.expandWidth,
    this.clients,
  });

  final ProviderPickerEntry entry;
  final bool selected;
  final bool configured;
  final bool expandWidth;
  final GeneratedCoreProxyClients? clients;

  @override
  State<_ProviderTile> createState() => _ProviderTileState();
}

class _ProviderTileState extends State<_ProviderTile> {
  bool _hovered = false;
  bool _pressed = false;

  @override
  Widget build(BuildContext context) {
    final l10n = context.l10n;
    final theme = Theme.of(context);
    final colorScheme = theme.colorScheme;
    final isDark = theme.brightness == Brightness.dark;
    final satin = SettingsSatinPalette.of(theme);
    final entry = widget.entry;
    final name = entry.name;
    final packageName = entry.packageName;
    final logo = packageName != null
        ? ProviderLogo(
            providerTypeId: entry.id,
            fallbackName: name,
            size: 18,
            showBackdrop: false,
            clients: widget.clients,
            pluginPackageName: packageName,
          )
        : ProviderBrandLogo(
            asset: entry.logoAsset,
            colored: entry.logoColored,
            name: name,
            size: 18,
          );
    final radius = BorderRadius.circular(10);
    final Color fillColor;
    if (widget.selected) {
      fillColor = Color.alphaBlend(
        colorScheme.primary.withValues(alpha: isDark ? 0.16 : 0.10),
        isDark
            ? colorScheme.surfaceContainerHighest.withValues(alpha: 0.72)
            : colorScheme.surface,
      );
    } else if (_pressed) {
      fillColor = colorScheme.onSurface.withValues(
        alpha: isDark ? 0.09 : 0.07,
      );
    } else if (_hovered) {
      fillColor = colorScheme.onSurface.withValues(
        alpha: isDark ? 0.055 : 0.045,
      );
    } else {
      fillColor = Colors.transparent;
    }

    final textWidget = Text(
      name,
      maxLines: 1,
      overflow: TextOverflow.ellipsis,
      style: theme.textTheme.bodyMedium?.copyWith(
        fontSize: 12.5,
        fontWeight: widget.selected ? FontWeight.w600 : FontWeight.w500,
        color: widget.selected
            ? satin.primaryLabelColor
            : colorScheme.onSurface,
      ),
    );

    return Tooltip(
      message: widget.configured
          ? '$name · ${l10n.settingsModelProviderAlreadyAdded}'
          : name,
      child: Semantics(
        selected: widget.selected,
        button: true,
        child: MouseRegion(
          cursor: SystemMouseCursors.click,
          onEnter: (_) {
            if (!_hovered) setState(() => _hovered = true);
          },
          onExit: (_) {
            if (_hovered || _pressed) {
              setState(() {
                _hovered = false;
                _pressed = false;
              });
            }
          },
          child: GestureDetector(
            behavior: HitTestBehavior.opaque,
            onTapDown: (_) => setState(() => _pressed = true),
            onTapUp: (_) => setState(() => _pressed = false),
            onTapCancel: () {
              if (_pressed) setState(() => _pressed = false);
            },
            onTap: entry.onTap,
            child: AnimatedScale(
              scale: _pressed ? 0.968 : (_hovered ? 1.015 : 1.0),
              duration: Duration(milliseconds: _pressed ? 85 : 150),
              curve: Curves.easeOutCubic,
              child: AnimatedContainer(
                duration: const Duration(milliseconds: 160),
                curve: Curves.easeOutCubic,
                decoration: BoxDecoration(
                  color: fillColor,
                  borderRadius: radius,
                ),
                padding: EdgeInsets.symmetric(
                  horizontal: widget.expandWidth ? 8.5 : 9.0,
                ),
                child: Row(
                  mainAxisSize: widget.expandWidth
                      ? MainAxisSize.max
                      : MainAxisSize.min,
                  children: <Widget>[
                    logo,
                    const SizedBox(width: 7),
                    if (widget.expandWidth)
                      Expanded(child: textWidget)
                    else
                      Flexible(fit: FlexFit.loose, child: textWidget),
                    if (packageName != null) ...<Widget>[
                      const SizedBox(width: 4),
                      Tooltip(
                        message: packageName,
                        child: Icon(
                          Icons.extension_outlined,
                          size: 12.5,
                          color: colorScheme.onSurfaceVariant.withValues(
                            alpha: 0.7,
                          ),
                        ),
                      ),
                    ],
                    if (widget.configured) ...<Widget>[
                      const SizedBox(width: 5),
                      Semantics(
                        label: l10n.settingsModelProviderAlreadyAdded,
                        child: Container(
                          width: 6,
                          height: 6,
                          decoration: const BoxDecoration(
                            color: Color(0xFF65CE98),
                            shape: BoxShape.circle,
                            boxShadow: <BoxShadow>[
                              BoxShadow(
                                color: Color(0x6665CE98),
                                blurRadius: 5,
                              ),
                            ],
                          ),
                        ),
                      ),
                    ],
                  ],
                ),
              ),
            ),
          ),
        ),
      ),
    );
  }
}
