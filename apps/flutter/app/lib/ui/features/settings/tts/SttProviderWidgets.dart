// ignore_for_file: file_names

part of 'TtsSettingsPanel.dart';

class _SttProviderManager extends StatelessWidget {
  const _SttProviderManager({
    required this.configs,
    required this.currentConfigId,
    required this.providerCatalogEntries,
    required this.modelsByProviderType,
    required this.onOpenProvider,
  });

  final List<core_proxy.SttConfig> configs;
  final String? currentConfigId;
  final List<core_proxy.SttProviderCatalogEntry> providerCatalogEntries;
  final Map<String, List<core_proxy.AvailableSttModel>> modelsByProviderType;
  final Future<void> Function(core_proxy.SttConfig config) onOpenProvider;

  /// Builds the ordered STT provider configuration list.
  @override
  Widget build(BuildContext context) {
    final l10n = context.l10n;
    if (configs.isEmpty) {
      return Padding(
        padding: const EdgeInsets.symmetric(vertical: 8),
        child: Center(
          child: Text(
            l10n.speechNoSttProviders,
            style: Theme.of(context).textTheme.bodySmall?.copyWith(
              color: Theme.of(context).colorScheme.onSurfaceVariant,
            ),
          ),
        ),
      );
    }
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: <Widget>[
        for (var index = 0; index < configs.length; index++) ...<Widget>[
          if (index > 0) const SizedBox(height: 8),
          _SttProviderTile(
            config: configs[index],
            catalog: _findSttProviderCatalogOrNull(
              providerCatalogEntries,
              configs[index].providerType,
            ),
            availableModels:
                modelsByProviderType[configs[index].providerType.trim()] ??
                const <core_proxy.AvailableSttModel>[],
            current: configs[index].id == currentConfigId,
            onOpen: () => onOpenProvider(configs[index]),
          ),
        ],
      ],
    );
  }
}

class _SttProviderTile extends StatelessWidget {
  const _SttProviderTile({
    required this.config,
    required this.catalog,
    required this.availableModels,
    required this.current,
    required this.onOpen,
  });

  final core_proxy.SttConfig config;
  final core_proxy.SttProviderCatalogEntry? catalog;
  final List<core_proxy.AvailableSttModel> availableModels;
  final bool current;
  final VoidCallback onOpen;

  core_proxy.AvailableSttModel? _matchedModel() {
    final modelId = config.model.trim();
    if (modelId.isEmpty) {
      return null;
    }
    for (final model in availableModels) {
      if (model.model.trim() == modelId) {
        return model;
      }
    }
    return null;
  }

  List<String> _capabilityBadges(
    AppLocalizations l10n,
    core_proxy.AvailableSttModel? matchedModel,
    Uri? endpoint,
  ) {
    final badges = <String>[];
    final modelId = config.model.trim();
    final lowerModelId = modelId.toLowerCase();
    if (_isLocalSttProviderType(config.providerType)) {
      badges.add(l10n.local);
    }
    if (lowerModelId.contains('streaming')) {
      badges.add(l10n.settingsUsageModeStream);
    }
    final languages = matchedModel?.languages
        .map((lang) => lang.trim().toUpperCase())
        .where((lang) => lang.isNotEmpty)
        .take(3)
        .toList(growable: false);
    if (languages != null && languages.isNotEmpty) {
      badges.add(languages.join(' / '));
    } else if (lowerModelId.contains('zh-en')) {
      badges.add('ZH / EN');
    }
    if (modelId.isNotEmpty && endpoint != null && endpoint.hasAuthority) {
      badges.add(endpoint.authority);
    }
    return badges;
  }

  /// Builds one single-layer STT provider card aligned with LLM and TTS cards.
  @override
  Widget build(BuildContext context) {
    final l10n = context.l10n;
    final colorScheme = Theme.of(context).colorScheme;
    final radius = BorderRadius.circular(12);
    final endpoint = Uri.tryParse(config.endpoint.trim());
    final matchedModel = _matchedModel();
    final rawModelId = config.model.trim();
    final formattedModel = _formatSttModelDisplay(
      rawModelId,
      matchedModel: matchedModel,
    );
    final subtitleText = formattedModel.isNotEmpty
        ? formattedModel
        : (endpoint != null && endpoint.hasAuthority
              ? endpoint.authority
              : (catalog != null ? _sttProviderName(l10n, catalog!) : ''));
    final badges = _capabilityBadges(l10n, matchedModel, endpoint);

    final subtitleWidget = Text(
      subtitleText,
      maxLines: 1,
      overflow: TextOverflow.ellipsis,
      style: Theme.of(
        context,
      ).textTheme.bodySmall?.copyWith(color: colorScheme.onSurfaceVariant),
    );

    return Material(
      color: current
          ? colorScheme.primaryContainer.withValues(alpha: 0.16)
          : colorScheme.surfaceContainerHighest.withValues(alpha: 0.28),
      shape: RoundedRectangleBorder(
        borderRadius: radius,
        side: BorderSide(
          color: current
              ? colorScheme.primary.withValues(alpha: 0.45)
              : colorScheme.outlineVariant.withValues(alpha: 0.28),
        ),
      ),
      clipBehavior: Clip.antiAlias,
      child: InkWell(
        borderRadius: radius,
        onTap: onOpen,
        child: Padding(
          padding: const EdgeInsets.symmetric(horizontal: 12, vertical: 10),
          child: Row(
            children: <Widget>[
              _SpeechProviderLogo(
                logoId: _sttLogoId(config.providerType),
                providerType: config.providerType,
                fallbackName: config.name,
                size: 30,
              ),
              const SizedBox(width: 12),
              Expanded(
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  mainAxisSize: MainAxisSize.min,
                  children: <Widget>[
                    Text(
                      config.name,
                      maxLines: 1,
                      overflow: TextOverflow.ellipsis,
                      style: Theme.of(context).textTheme.titleSmall?.copyWith(
                        fontWeight: OperitFontWeight.bold,
                      ),
                    ),
                    if (subtitleText.isNotEmpty || badges.isNotEmpty) ...[
                      const SizedBox(height: 2),
                      Row(
                        children: <Widget>[
                          if (subtitleText.isNotEmpty)
                            Flexible(
                              child:
                                  rawModelId.isNotEmpty &&
                                      rawModelId != subtitleText
                                  ? Tooltip(
                                      message: rawModelId,
                                      child: subtitleWidget,
                                    )
                                  : subtitleWidget,
                            ),
                          for (var i = 0; i < badges.length; i++) ...<Widget>[
                            if (i > 0 || subtitleText.isNotEmpty)
                              const SizedBox(width: 6),
                            SettingsInfoBadge(label: badges[i]),
                          ],
                        ],
                      ),
                    ],
                  ],
                ),
              ),
              const SizedBox(width: 8),
              if (current)
                SettingsActivePill(label: l10n.speechGlobalActive)
              else
                Icon(
                  Icons.chevron_right,
                  size: 20,
                  color: colorScheme.onSurfaceVariant,
                ),
            ],
          ),
        ),
      ),
    );
  }
}
