// ignore_for_file: file_names

import 'package:flutter/material.dart';
import 'package:operit_ui/operit_ui.dart' show OperitFontWeight;

import '../../../../core/proxy/generated/CoreProxyClients.g.dart';
import '../../../../core/proxy/generated/CoreProxyModels.g.dart' as core_proxy;
import '../../../../l10n/generated/app_localizations.dart';
import 'ProviderLogo.dart';

/// Reads the name declared by Core for the current application language.
String providerCatalogDisplayName(
  BuildContext context,
  core_proxy.ProviderCatalogEntry entry,
) {
  final language = Localizations.localeOf(context).languageCode;
  // Bundled and plugin catalogs can lag behind the app's supported locales.
  for (final name in [entry.displayNames[language], entry.displayNames['en']]) {
    if (name != null && name.trim().isNotEmpty) {
      return name;
    }
  }
  return entry.displayName;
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

class _ProviderPickerState extends State<ProviderPicker> {
  static const _categories = <String>[
    'subscription',
    'plugin',
    'vendor',
    'relay',
    'local',
    'custom',
  ];

  final _searchController = TextEditingController();
  final _scrollController = ScrollController();
  String _query = '';

  @override
  void dispose() {
    _searchController.dispose();
    _scrollController.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final l10n = AppLocalizations.of(context)!;
    final colorScheme = Theme.of(context).colorScheme;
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

    return LayoutBuilder(
      builder: (context, constraints) {
        final textScale = MediaQuery.textScalerOf(context).scale(14) / 14;
        final columns = (constraints.maxWidth / (240 * textScale)).ceil().clamp(
          1,
          4,
        );
        final tileWidth = (constraints.maxWidth - (columns - 1) * 8) / columns;
        final tileHeight =
            (MediaQuery.textScalerOf(context).scale(14) * 1.4 + 16).clamp(
              48.0,
              double.infinity,
            );
        return Scrollbar(
          controller: _scrollController,
          child: CustomScrollView(
            controller: _scrollController,
            slivers: <Widget>[
              SliverToBoxAdapter(
                child: Padding(
                  padding: const EdgeInsets.only(bottom: 16),
                  child: TextField(
                    controller: _searchController,
                    decoration: InputDecoration(
                      hintText: l10n.settingsModelProviderSearch,
                      prefixIcon: const Icon(Icons.search_rounded),
                      suffixIcon: _query.isEmpty
                          ? null
                          : IconButton(
                              tooltip: l10n.clearSearch,
                              onPressed: () {
                                _searchController.clear();
                                setState(() => _query = '');
                              },
                              icon: const Icon(Icons.close_rounded),
                            ),
                    ),
                    onChanged: (value) => setState(() => _query = value),
                  ),
                ),
              ),
              if (entries.isEmpty && query.isNotEmpty)
                SliverFillRemaining(
                  hasScrollBody: false,
                  child: Center(
                    child: Text(l10n.settingsModelProviderSearchEmpty),
                  ),
                ),
              for (final group in groups.entries)
                if (group.value.isNotEmpty ||
                    (widget.showEmptyPluginCategory &&
                        group.key == 'plugin' &&
                        query.isEmpty))
                  SliverToBoxAdapter(
                    child: Padding(
                      padding: const EdgeInsets.only(bottom: 20),
                      child: Column(
                        crossAxisAlignment: CrossAxisAlignment.start,
                        children: <Widget>[
                          Padding(
                            padding: const EdgeInsets.only(left: 10, bottom: 6),
                            child: Text(
                              _categoryName(l10n, group.key),
                              style: Theme.of(context).textTheme.labelLarge
                                  ?.copyWith(
                                    color: colorScheme.onSurfaceVariant,
                                    fontWeight: OperitFontWeight.bold,
                                  ),
                            ),
                          ),
                          if (group.value.isEmpty)
                            Padding(
                              padding: const EdgeInsets.symmetric(
                                horizontal: 10,
                              ),
                              child: Text(
                                l10n.settingsModelProviderCategoryPluginEmpty,
                                style: Theme.of(context).textTheme.bodySmall
                                    ?.copyWith(
                                      color: colorScheme.onSurfaceVariant,
                                    ),
                              ),
                            ),
                          Wrap(
                            spacing: 8,
                            runSpacing: 4,
                            children: <Widget>[
                              for (final entry in group.value)
                                SizedBox(
                                  width: tileWidth,
                                  height: tileHeight,
                                  child: _ProviderTile(
                                    entry: entry,
                                    selected:
                                        entry.id ==
                                        widget.selectedProviderTypeId,
                                    configured: widget.configuredProviderTypeIds
                                        .contains(entry.id),
                                    clients: widget.clients,
                                  ),
                                ),
                            ],
                          ),
                        ],
                      ),
                    ),
                  ),
            ],
          ),
        );
      },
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

class _ProviderTile extends StatelessWidget {
  const _ProviderTile({
    required this.entry,
    required this.selected,
    required this.configured,
    this.clients,
  });

  final ProviderPickerEntry entry;
  final bool selected;
  final bool configured;
  final GeneratedCoreProxyClients? clients;

  @override
  Widget build(BuildContext context) {
    final l10n = AppLocalizations.of(context)!;
    final colorScheme = Theme.of(context).colorScheme;
    final name = entry.name;
    final packageName = entry.packageName;
    final logo = packageName != null
        ? ProviderLogo(
            providerTypeId: entry.id,
            fallbackName: name,
            size: 22,
            showBackdrop: false,
            clients: clients,
            pluginPackageName: packageName,
          )
        : ProviderBrandLogo(
            asset: entry.logoAsset,
            colored: entry.logoColored,
            name: name,
            size: 22,
          );
    final radius = BorderRadius.circular(10);
    return Tooltip(
      message: configured
          ? '$name · ${l10n.settingsModelProviderAlreadyAdded}'
          : name,
      child: Semantics(
        selected: selected,
        child: Material(
          color: selected
              ? colorScheme.surfaceContainerHighest
              : Colors.transparent,
          borderRadius: radius,
          child: InkWell(
            borderRadius: radius,
            onTap: entry.onTap,
            child: Padding(
              padding: const EdgeInsets.symmetric(horizontal: 10),
              child: Row(
                children: <Widget>[
                  logo,
                  const SizedBox(width: 10),
                  Flexible(
                    child: Text(
                      name,
                      maxLines: 1,
                      overflow: TextOverflow.ellipsis,
                      style: Theme.of(context).textTheme.bodyMedium,
                    ),
                  ),
                  if (packageName != null) ...<Widget>[
                    const SizedBox(width: 8),
                    Tooltip(
                      message: packageName,
                      child: Icon(
                        Icons.extension_outlined,
                        size: 16,
                        color: colorScheme.onSurfaceVariant,
                      ),
                    ),
                  ],
                  if (configured) ...<Widget>[
                    const SizedBox(width: 8),
                    Semantics(
                      label: l10n.settingsModelProviderAlreadyAdded,
                      child: Container(
                        width: 6,
                        height: 6,
                        decoration: const BoxDecoration(
                          color: Color(0xFF65CE98),
                          shape: BoxShape.circle,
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
    );
  }
}
