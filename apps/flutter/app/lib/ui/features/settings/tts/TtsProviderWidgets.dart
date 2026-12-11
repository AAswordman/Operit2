// ignore_for_file: file_names

part of 'TtsSettingsPanel.dart';

class _SectionCard extends StatelessWidget {
  /// Creates one expandable settings section card.
  const _SectionCard({
    required this.title,
    required this.children,
    this.icon,
    this.action,
    this.initiallyExpanded = true,
  });

  final String title;
  final List<Widget> children;
  final IconData? icon;
  final Widget? action;
  final bool initiallyExpanded;

  /// Builds the section card with its content expanded by default.
  @override
  Widget build(BuildContext context) {
    final colorScheme = Theme.of(context).colorScheme;
    final radius = BorderRadius.circular(12);
    return Padding(
      padding: const EdgeInsets.only(bottom: 10),
      child: Material(
        color: colorScheme.surfaceContainerHighest.withValues(alpha: 0.36),
        shape: RoundedRectangleBorder(
          borderRadius: radius,
          side: BorderSide(
            color: colorScheme.outlineVariant.withValues(alpha: 0.18),
          ),
        ),
        clipBehavior: Clip.antiAlias,
        child: OperitGlassSurface(
          color: Colors.transparent,
          borderRadius: radius,
          material: true,
          clip: false,
          child: ExpansionTile(
            initiallyExpanded: initiallyExpanded,
            tilePadding: const EdgeInsets.symmetric(horizontal: 14),
            childrenPadding: const EdgeInsets.fromLTRB(14, 0, 14, 12),
            shape: RoundedRectangleBorder(borderRadius: radius),
            collapsedShape: RoundedRectangleBorder(borderRadius: radius),
            title: Row(
              children: <Widget>[
                if (icon != null) ...<Widget>[
                  Icon(icon, size: 18, color: colorScheme.onSurfaceVariant),
                  const SizedBox(width: 8),
                ],
                Expanded(
                  child: Text(
                    title,
                    style: SettingsControlStyles.sectionTitleTextStyle(context),
                  ),
                ),
                if (action != null) ...<Widget>[
                  action!,
                  const SizedBox(width: 4),
                ],
              ],
            ),
            children: children,
          ),
        ),
      ),
    );
  }
}

class _SpeechProviderLogo extends StatelessWidget {
  const _SpeechProviderLogo({
    required this.logoId,
    required this.providerType,
    required this.fallbackName,
    this.size = 30,
  });

  final String logoId;
  final String providerType;
  final String fallbackName;
  final double size;

  @override
  Widget build(BuildContext context) {
    final normalized = providerType.trim().toUpperCase();
    final builtinIcon = switch (normalized) {
      'SYSTEM_TTS' => Icons.record_voice_over_outlined,
      'HTTP_TTS' || 'HTTP_STT' => Icons.http_rounded,
      'LOCAL_MODEL' => Icons.memory_rounded,
      'MULTIMODAL_STT' => Icons.auto_awesome_outlined,
      _ => null,
    };
    if (builtinIcon != null) {
      final colorScheme = Theme.of(context).colorScheme;
      return Container(
        width: size,
        height: size,
        decoration: BoxDecoration(
          shape: BoxShape.circle,
          color: colorScheme.surfaceContainerHighest.withValues(alpha: 0.7),
          border: Border.all(
            color: colorScheme.outlineVariant.withValues(alpha: 0.42),
          ),
        ),
        alignment: Alignment.center,
        child: Icon(
          builtinIcon,
          size: size * 0.56,
          color: colorScheme.onSurface,
        ),
      );
    }
    return ProviderLogo(
      providerTypeId: logoId,
      fallbackName: fallbackName,
      size: size,
    );
  }
}

class _TtsProviderManager extends StatelessWidget {
  const _TtsProviderManager({
    required this.groups,
    required this.providerCatalogEntries,
    required this.currentConfigId,
    required this.onOpenProvider,
  });

  final List<_TtsProviderGroup> groups;
  final List<core_proxy.TtsProviderCatalogEntry> providerCatalogEntries;
  final String currentConfigId;
  final void Function(_TtsProviderGroup group) onOpenProvider;

  @override
  Widget build(BuildContext context) {
    if (groups.isEmpty) {
      return const SizedBox.shrink();
    }
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: <Widget>[
        for (var index = 0; index < groups.length; index++) ...<Widget>[
          if (index > 0) const SizedBox(height: 8),
          _TtsProviderCard(
            group: groups[index],
            catalog: _findTtsProviderCatalogOrNull(
              providerCatalogEntries,
              groups[index].providerType,
            ),
            currentConfigId: currentConfigId,
            onOpen: () => onOpenProvider(groups[index]),
          ),
        ],
      ],
    );
  }
}

class _TtsProviderCard extends StatelessWidget {
  const _TtsProviderCard({
    required this.group,
    required this.catalog,
    required this.currentConfigId,
    required this.onOpen,
  });

  final _TtsProviderGroup group;
  final core_proxy.TtsProviderCatalogEntry? catalog;
  final String currentConfigId;
  final VoidCallback onOpen;

  core_proxy.CoreOperitModelTtsConfigTtsConfig? _activeConfig() {
    for (final config in group.configs) {
      if (config.id == currentConfigId) {
        return config;
      }
    }
    return null;
  }

  String _subtitleText(
    AppLocalizations l10n,
    core_proxy.CoreOperitModelTtsConfigTtsConfig? activeConfig,
  ) {
    if (activeConfig != null) {
      return _ttsConfigModelVoiceText(activeConfig);
    }
    final parsedEndpoint = Uri.tryParse(group.endpoint);
    if (parsedEndpoint != null && parsedEndpoint.hasAuthority) {
      return parsedEndpoint.authority;
    }
    if (_isLocalModelProviderType(group.providerType)) {
      return l10n.settingsModelProviderTypeLocalModel;
    }
    final catalogName = catalog?.displayName.trim() ?? '';
    if (catalogName.isNotEmpty && catalogName != group.title) {
      return catalogName;
    }
    if (_isSystemProviderType(group.providerType)) {
      return l10n.speechTitle;
    }
    return '';
  }

  @override
  Widget build(BuildContext context) {
    final l10n = AppLocalizations.of(context)!;
    final colorScheme = Theme.of(context).colorScheme;
    final activeConfig = _activeConfig();
    final currentProvider = activeConfig != null;
    final radius = BorderRadius.circular(12);
    final subtitle = _subtitleText(l10n, activeConfig);
    final isLocalOrSystem =
        _isSystemProviderType(group.providerType) ||
        _isLocalModelProviderType(group.providerType);

    return Material(
      color: currentProvider
          ? colorScheme.primaryContainer.withValues(alpha: 0.16)
          : colorScheme.surfaceContainerHighest.withValues(alpha: 0.28),
      shape: RoundedRectangleBorder(
        borderRadius: radius,
        side: BorderSide(
          color: currentProvider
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
                logoId: _ttsLogoId(group.providerType),
                providerType: group.providerType,
                fallbackName: group.title,
                size: 30,
              ),
              const SizedBox(width: 12),
              Expanded(
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  mainAxisSize: MainAxisSize.min,
                  children: <Widget>[
                    Text(
                      group.title,
                      maxLines: 1,
                      overflow: TextOverflow.ellipsis,
                      style: Theme.of(context).textTheme.titleSmall?.copyWith(
                        fontWeight: OperitFontWeight.bold,
                      ),
                    ),
                    const SizedBox(height: 2),
                    Row(
                      children: <Widget>[
                        if (subtitle.isNotEmpty)
                          Flexible(
                            child: Text(
                              subtitle,
                              maxLines: 1,
                              overflow: TextOverflow.ellipsis,
                              style: Theme.of(context).textTheme.bodySmall!
                                  .copyWith(color: colorScheme.onSurfaceVariant),
                            ),
                          ),
                        if (isLocalOrSystem) ...<Widget>[
                          if (subtitle.isNotEmpty) const SizedBox(width: 6),
                          SettingsInfoBadge(label: l10n.local),
                        ],
                        if (activeConfig != null) ...<Widget>[
                          const SizedBox(width: 6),
                          SettingsInfoBadge(
                            label: _formatTtsSpeed(activeConfig.speed),
                          ),
                        ],
                        if (group.configs.length > 1 || activeConfig == null) ...<Widget>[
                          if (subtitle.isNotEmpty ||
                              isLocalOrSystem ||
                              activeConfig != null)
                            const SizedBox(width: 6),
                          SettingsInfoBadge(
                            label: '${group.configs.length} ${l10n.speechVoice}',
                          ),
                        ],
                      ],
                    ),
                  ],
                ),
              ),
              const SizedBox(width: 8),
              if (currentProvider)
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

class _TtsVoiceMeta extends StatelessWidget {
  const _TtsVoiceMeta({required this.config});

  final core_proxy.CoreOperitModelTtsConfigTtsConfig config;

  @override
  Widget build(BuildContext context) {
    final showFormat =
        !_isSystemProviderType(config.providerType) &&
        !_isLocalModelProviderType(config.providerType) &&
        config.responseFormat.trim().isNotEmpty;
    return Wrap(
      spacing: 6,
      runSpacing: 4,
      children: <Widget>[
        if (showFormat)
          SettingsInfoBadge(
            label: config.responseFormat.trim().toUpperCase(),
          ),
        SettingsInfoBadge(label: _formatTtsSpeed(config.speed)),
      ],
    );
  }
}
