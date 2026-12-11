// ignore_for_file: file_names

import 'dart:math' as math;

import 'package:flutter/material.dart';
import 'package:operit_ui/operit_ui.dart';

import '../../../../core/proxy/generated/CoreProxyModels.g.dart' as core;
import '../../../../data/preferences/UserPreferencesManager.dart';
import '../../../../l10n/generated/app_localizations.dart';
import '../../../common/components/OperitDialog.dart';
import '../../../main/components/TopBarTitleText.dart';
import '../../../theme/OperitTheme.dart';
import '../../../theme/ThemeTemplateService.dart';
import 'ChatAppearancePreview.dart';
import 'ThemeAppearancePreview.dart';

class ThemeCreationChoice {
  const ThemeCreationChoice(this.name, this.source);
  final String name;
  final String source;
}

/// Presents a live sample alongside source selection before creating anything.
class ThemeCreationDialog extends StatefulWidget {
  const ThemeCreationDialog({
    super.key,
    required this.configs,
    required this.templates,
    required this.current,
    required this.service,
    this.initialSource = 'defaults',
    this.assets,
  });

  final List<core.CoreDataPreferencesThemeConfigManagerThemeConfig> configs;
  final List<ThemeTemplateSource> templates;
  final ThemePreferenceSnapshot current;
  final ThemeTemplateService service;
  final ThemeAssetResolver? assets;
  final String initialSource;

  @override
  State<ThemeCreationDialog> createState() => _ThemeCreationDialogState();
}

class _ThemeCreationDialogState extends State<ThemeCreationDialog> {
  final _form = GlobalKey<FormState>();
  final _detailsScroll = ScrollController();
  final _sourcesScroll = ScrollController();
  final _narrowScroll = ScrollController();
  final ValueNotifier<String> _draftName = ValueNotifier<String>('');
  late String _source = widget.initialSource;
  String _name = '';
  PreparedThemeVisual? _visual;
  bool _loading = false;
  Object? _error;
  int _revision = 0;

  ThemePreferenceSnapshot get _snapshot {
    if (_source == 'current') return widget.current;
    if (_source.startsWith('config:')) {
      return ThemePreferenceSnapshot.fromJson(
        widget.configs
            .singleWhere((config) => config.id == _source.substring(7))
            .snapshot,
      );
    }
    if (_visual case final visual?) {
      return visual.snapshot(
        UserPreferencesManager.defaultThemePreferenceSnapshot,
      );
    }
    return UserPreferencesManager.defaultThemePreferenceSnapshot;
  }

  String _sourceLabel(AppLocalizations l10n) {
    if (_source == 'defaults') {
      return l10n.settingsAppearanceThemeConfigFromDefaults;
    }
    if (_source == 'current') {
      return l10n.settingsAppearanceThemeConfigFromCurrent;
    }
    if (_source.startsWith('config:')) {
      final id = _source.substring(7);
      for (final config in widget.configs) {
        if (config.id == id) return config.name;
      }
    }
    for (final template in widget.templates) {
      if (_source == 'template:${template.packageName}:${template.templateId}') {
        return template.templateName.isNotEmpty
            ? template.templateName
            : template.label;
      }
    }
    return l10n.settingsAppearanceThemeConfigFromDefaults;
  }

  Future<void> _select(String source) async {
    final revision = ++_revision;
    final previous = _visual;
    setState(() {
      _source = source;
      _visual = null;
      _error = null;
      _loading = source.startsWith('template:');
    });
    WidgetsBinding.instance.addPostFrameCallback((_) => previous?.dispose());
    if (!_loading) return;
    try {
      final template = widget.templates.singleWhere(
        (template) =>
            source == 'template:${template.packageName}:${template.templateId}',
      );
      final visual = await widget.service.preparePreview(template);
      if (!mounted || revision != _revision) {
        visual.dispose();
        return;
      }
      setState(() {
        _visual = visual;
        _loading = false;
      });
    } catch (error) {
      if (mounted && revision == _revision) {
        setState(() {
          _error = error;
          _loading = false;
        });
      }
    }
  }

  @override
  void dispose() {
    _revision++;
    _draftName.dispose();
    _detailsScroll.dispose();
    _sourcesScroll.dispose();
    _narrowScroll.dispose();
    _visual?.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final l10n = AppLocalizations.of(context)!;
    final isEnglish = Localizations.localeOf(context).languageCode == 'en';
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;

    return OperitDialogScaffold(
      title: l10n.settingsAppearanceThemeConfigCreate,
      maxWidth: 840,
      maxHeight: 590,
      contentPadding: const EdgeInsets.fromLTRB(24, 10, 24, 16),
      actionsPadding: const EdgeInsets.fromLTRB(24, 4, 24, 18),
      actions: [
        TextButton(
          onPressed: () => Navigator.pop(context),
          child: Text(l10n.cancel),
        ),
        FilledButton(
          onPressed: _loading || _error != null
              ? null
              : () {
                  if (!_form.currentState!.validate()) return;
                  _form.currentState!.save();
                  Navigator.pop(context, ThemeCreationChoice(_name, _source));
                },
          child: Text(l10n.create),
        ),
      ],
      child: LayoutBuilder(
        builder: (context, constraints) {
          final wide = constraints.maxWidth >= 660;
          final nameSection = Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              Text(
                l10n.settingsAppearanceThemeConfigName,
                style: theme.textTheme.titleSmall?.copyWith(
                  fontWeight: OperitFontWeight.bold,
                ),
              ),
              const SizedBox(height: 10),
              Form(
                key: _form,
                child: TextFormField(
                  autofocus: false,
                  onChanged: (value) => _draftName.value = value.trim(),
                  decoration: InputDecoration(
                    hintText: isEnglish
                        ? 'e.g. Midnight Indigo'
                        : '例如：星夜蓝 / 暖纸笔记',
                    prefixIcon: const Icon(Icons.palette_outlined, size: 18),
                    filled: true,
                    fillColor: scheme.surfaceContainerLow,
                    isDense: true,
                    contentPadding: const EdgeInsets.symmetric(
                      horizontal: 14,
                      vertical: 13,
                    ),
                    border: OutlineInputBorder(
                      borderRadius: BorderRadius.circular(12),
                      borderSide: BorderSide(color: scheme.outlineVariant),
                    ),
                    enabledBorder: OutlineInputBorder(
                      borderRadius: BorderRadius.circular(12),
                      borderSide: BorderSide(
                        color: scheme.outlineVariant.withValues(alpha: 0.72),
                      ),
                    ),
                    focusedBorder: OutlineInputBorder(
                      borderRadius: BorderRadius.circular(12),
                      borderSide: BorderSide(color: scheme.primary, width: 1.5),
                    ),
                  ),
                  onSaved: (value) => _name = value!.trim(),
                  validator: (value) => value == null || value.trim().isEmpty
                      ? l10n.settingsAppearanceThemeConfigNameRequired
                      : null,
                ),
              ),
            ],
          );

          final snapshot = _snapshot;
          final sourceTitle = _sourceLabel(l10n);
          final modeText = _modeLabel(l10n, snapshot.themeMode);
          final modeIcon = _modeIcon(snapshot.themeMode);

          final previewHeader = Row(
            children: [
              Expanded(
                child: Text(
                  l10n.settingsAppearanceLivePreviewTitle,
                  style: theme.textTheme.titleSmall?.copyWith(
                    fontWeight: OperitFontWeight.bold,
                  ),
                ),
              ),
              Container(
                padding: const EdgeInsets.symmetric(horizontal: 9, vertical: 4),
                decoration: ShapeDecoration(
                  color: scheme.surfaceContainerHigh,
                  shape: StadiumBorder(
                    side: BorderSide(
                      color: scheme.outlineVariant.withValues(alpha: 0.5),
                      width: 0.8,
                    ),
                  ),
                ),
                child: Row(
                  mainAxisSize: MainAxisSize.min,
                  children: [
                    Icon(modeIcon, size: 13, color: scheme.onSurfaceVariant),
                    const SizedBox(width: 5),
                    Text(
                      modeText,
                      style: theme.textTheme.labelSmall?.copyWith(
                        color: scheme.onSurfaceVariant,
                        fontWeight: OperitFontWeight.medium,
                      ),
                    ),
                  ],
                ),
              ),
            ],
          );

          final previewHeight = wide
              ? math.max(280.0, math.min(440.0, constraints.maxHeight - 36.0))
              : (constraints.maxWidth < 260 ? 156.0 : 220.0);

          final previewStage = SizedBox(
            key: const ValueKey('theme-creation-preview'),
            height: previewHeight,
            child: LayoutBuilder(
              builder: (context, stageConstraints) {
                final useThumbnail =
                    !wide && stageConstraints.maxWidth < 260;
                return _CreationPreviewStage(
                  loading: _loading,
                  error: _error,
                  snapshot: snapshot,
                  assets: widget.assets,
                  visual: _visual,
                  fallbackTitle: sourceTitle,
                  draftName: _draftName,
                  useThumbnail: useThumbnail,
                );
              },
            ),
          );

          final previewSection = Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [previewHeader, const SizedBox(height: 10), previewStage],
          );

          final sources = _sources(context);
          if (wide) {
            return Row(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                Expanded(
                  flex: 11,
                  child: _scrollPane(
                    key: const ValueKey('theme-creation-details-scroll'),
                    controller: _detailsScroll,
                    child: previewSection,
                  ),
                ),
                const SizedBox(width: 24),
                Expanded(
                  flex: 12,
                  child: _scrollPane(
                    key: const ValueKey('theme-creation-scroll'),
                    controller: _sourcesScroll,
                    child: Column(
                      crossAxisAlignment: CrossAxisAlignment.stretch,
                      children: [
                        nameSection,
                        const SizedBox(height: 18),
                        sources,
                      ],
                    ),
                  ),
                ),
              ],
            );
          }

          return _scrollPane(
            key: const ValueKey('theme-creation-scroll'),
            controller: _narrowScroll,
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: [
                nameSection,
                const SizedBox(height: 16),
                previewSection,
                const SizedBox(height: 18),
                sources,
              ],
            ),
          );
        },
      ),
    );
  }

  Widget _scrollPane({
    required Key key,
    required ScrollController controller,
    required Widget child,
  }) => Scrollbar(
    controller: controller,
    thumbVisibility: true,
    child: SingleChildScrollView(
      key: key,
      controller: controller,
      primary: false,
      child: child,
    ),
  );

  String _modeLabel(AppLocalizations l10n, ThemeMode mode) => switch (mode) {
    ThemeMode.system => l10n.settingsAppearanceThemeSystem,
    ThemeMode.light => l10n.settingsAppearanceThemeLight,
    ThemeMode.dark => l10n.settingsAppearanceThemeDark,
  };

  IconData _modeIcon(ThemeMode mode) => switch (mode) {
    ThemeMode.system => Icons.brightness_auto_outlined,
    ThemeMode.light => Icons.light_mode_outlined,
    ThemeMode.dark => Icons.dark_mode_outlined,
  };

  Widget _sources(BuildContext context) {
    final l10n = AppLocalizations.of(context)!;
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;

    Widget option(
      String source,
      String title, {
      ThemePreferenceSnapshot? snapshot,
      String? subtitle,
    }) {
      final selected = _source == source;
      return Padding(
        padding: const EdgeInsets.only(bottom: 8),
        child: Semantics(
          selected: selected,
          button: true,
          child: Material(
            color: selected
                ? scheme.primaryContainer.withValues(alpha: 0.34)
                : scheme.surfaceContainerLow,
            shape: RoundedRectangleBorder(
              borderRadius: BorderRadius.circular(12),
              side: BorderSide(
                color: selected
                    ? scheme.primary
                    : scheme.outlineVariant.withValues(alpha: 0.7),
                width: selected ? 1.2 : 1.0,
              ),
            ),
            clipBehavior: Clip.antiAlias,
            child: InkWell(
              key: ValueKey('theme-source-$source'),
              onTap: () => _select(source),
              child: Padding(
                padding: const EdgeInsets.symmetric(
                  horizontal: 11,
                  vertical: 10,
                ),
                child: LayoutBuilder(
                  builder: (context, constraints) {
                    final compact = constraints.maxWidth < 210;
                    final thumbWidth = compact ? 64.0 : 76.0;
                    final thumbHeight = thumbWidth * 10 / 16;
                    final thumbnail = SizedBox(
                      width: thumbWidth,
                      height: thumbHeight,
                      child: snapshot == null
                          ? DecoratedBox(
                              decoration: BoxDecoration(
                                color: scheme.surfaceContainerHigh,
                                borderRadius: BorderRadius.circular(8),
                                border: Border.all(
                                  color: scheme.outlineVariant.withValues(
                                    alpha: 0.6,
                                  ),
                                  width: 0.8,
                                ),
                              ),
                              child: Center(
                                child: Icon(
                                  Icons.extension_outlined,
                                  size: 20,
                                  color: scheme.primary,
                                ),
                              ),
                            )
                          : ClipRRect(
                              borderRadius: BorderRadius.circular(8),
                              child: ThemeAppearancePreview(
                                snapshot: snapshot,
                                assets: widget.assets,
                              ),
                            ),
                    );
                    final description = Column(
                      crossAxisAlignment: CrossAxisAlignment.start,
                      children: [
                        Text(
                          title,
                          maxLines: 1,
                          overflow: TextOverflow.ellipsis,
                          style: theme.textTheme.bodyMedium?.copyWith(
                            fontWeight: OperitFontWeight.medium,
                          ),
                        ),
                        if (subtitle != null) ...[
                          const SizedBox(height: 2),
                          Text(
                            subtitle,
                            maxLines: 1,
                            overflow: TextOverflow.ellipsis,
                            style: theme.textTheme.bodySmall?.copyWith(
                              color: scheme.onSurfaceVariant,
                            ),
                          ),
                        ],
                      ],
                    );
                    final selectedIcon = Icon(
                      selected
                          ? Icons.check_circle
                          : Icons.radio_button_unchecked,
                      size: 18,
                      color: selected ? scheme.primary : scheme.outline,
                    );
                    if (compact) {
                      return Column(
                        crossAxisAlignment: CrossAxisAlignment.stretch,
                        children: [
                          Row(
                            children: [thumbnail, const Spacer(), selectedIcon],
                          ),
                          const SizedBox(height: 8),
                          description,
                        ],
                      );
                    }
                    return Row(
                      children: [
                        thumbnail,
                        const SizedBox(width: 12),
                        Expanded(child: description),
                        const SizedBox(width: 8),
                        selectedIcon,
                      ],
                    );
                  },
                ),
              ),
            ),
          ),
        ),
      );
    }

    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Text(
          l10n.settingsAppearanceThemeConfigSource,
          style: theme.textTheme.titleSmall?.copyWith(
            fontWeight: OperitFontWeight.bold,
          ),
        ),
        const SizedBox(height: 10),
        option(
          'defaults',
          l10n.settingsAppearanceThemeConfigFromDefaults,
          snapshot: UserPreferencesManager.defaultThemePreferenceSnapshot,
          subtitle: l10n.settingsAppearanceThemeConfigDefaultsHint,
        ),
        option(
          'current',
          l10n.settingsAppearanceThemeConfigFromCurrent,
          snapshot: widget.current,
          subtitle: l10n.settingsAppearanceThemeConfigCurrentHint,
        ),
        if (widget.configs.isNotEmpty) ...[
          const SizedBox(height: 14),
          Text(
            l10n.settingsAppearanceThemeConfigSavedSources,
            style: theme.textTheme.titleSmall?.copyWith(
              fontWeight: OperitFontWeight.bold,
            ),
          ),
          const SizedBox(height: 10),
          for (final config in widget.configs)
            option(
              'config:${config.id}',
              config.name,
              snapshot: ThemePreferenceSnapshot.fromJson(config.snapshot),
              subtitle: _modeLabel(
                l10n,
                ThemePreferenceSnapshot.fromJson(config.snapshot).themeMode,
              ),
            ),
        ],
        if (widget.templates.isNotEmpty) ...[
          const SizedBox(height: 14),
          Text(
            l10n.settingsAppearanceThemeConfigPluginSources,
            style: theme.textTheme.titleSmall?.copyWith(
              fontWeight: OperitFontWeight.bold,
            ),
          ),
          const SizedBox(height: 10),
          for (final template in widget.templates)
            option(
              'template:${template.packageName}:${template.templateId}',
              template.label,
              subtitle: template.templateName.isNotEmpty
                  ? template.packageDisplayName
                  : null,
            ),
        ],
      ],
    );
  }
}

class _CreationPreviewStage extends StatelessWidget {
  const _CreationPreviewStage({
    required this.loading,
    required this.error,
    required this.snapshot,
    required this.assets,
    required this.visual,
    required this.fallbackTitle,
    required this.draftName,
    required this.useThumbnail,
  });

  final bool loading;
  final Object? error;
  final ThemePreferenceSnapshot snapshot;
  final ThemeAssetResolver? assets;
  final PreparedThemeVisual? visual;
  final String fallbackTitle;
  final ValueNotifier<String> draftName;
  final bool useThumbnail;

  @override
  Widget build(BuildContext context) {
    final l10n = AppLocalizations.of(context)!;
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    final isDark = theme.brightness == Brightness.dark;
    final frameBorder = scheme.outlineVariant.withValues(
      alpha: isDark ? 0.50 : 0.70,
    );

    if (loading) {
      return Container(
        decoration: BoxDecoration(
          color: scheme.surfaceContainerLow,
          borderRadius: BorderRadius.circular(14),
          border: Border.all(color: frameBorder),
        ),
        child: const Center(child: CircularProgressIndicator()),
      );
    }

    if (error != null) {
      return Container(
        padding: const EdgeInsets.all(16),
        decoration: BoxDecoration(
          color: scheme.surfaceContainerLow,
          borderRadius: BorderRadius.circular(14),
          border: Border.all(color: frameBorder),
        ),
        child: Center(
          child: Text(
            l10n.settingsAppearanceThemeConfigFailed('$error'),
            textAlign: TextAlign.center,
          ),
        ),
      );
    }

    if (useThumbnail) {
      return Container(
        decoration: BoxDecoration(
          borderRadius: BorderRadius.circular(14),
          border: Border.all(color: frameBorder),
        ),
        clipBehavior: Clip.antiAlias,
        child: ThemeAppearancePreview(
          snapshot: snapshot,
          assets: assets,
          visual: visual,
          thumbnail: true,
        ),
      );
    }

    return OperitThemePreview(
      snapshot: snapshot,
      assets: assets,
      visual: visual,
      child: Builder(
        builder: (previewContext) {
          final previewTheme = Theme.of(previewContext);
          final previewScheme = previewTheme.colorScheme;
          final previewDark = previewTheme.brightness == Brightness.dark;
          final resolvedSnapshot = OperitTheme.of(
            previewContext,
          ).themePreferenceSnapshot;
          final hasBg =
              resolvedSnapshot.useBackgroundImage &&
              resolvedSnapshot.backgroundImageUri != null &&
              resolvedSnapshot.backgroundImageUri!.isNotEmpty;
          final topBarColor =
              resolvedSnapshot.surfaceStyleFor(ThemeSurfaceRegion.topBar) ==
                      ThemeSurfaceStyle.normal &&
                  hasBg
              ? Colors.transparent
              : previewScheme.surface;
          final windowBorder = previewScheme.outlineVariant.withValues(
            alpha: previewDark ? 0.45 : 0.65,
          );

          return Container(
            decoration: BoxDecoration(
              color: previewScheme.surface,
              borderRadius: BorderRadius.circular(14),
              border: Border.all(color: windowBorder, width: 1),
              boxShadow: [
                BoxShadow(
                  color: Colors.black.withValues(
                    alpha: previewDark ? 0.28 : 0.08,
                  ),
                  blurRadius: 14,
                  offset: const Offset(0, 6),
                ),
              ],
            ),
            clipBehavior: Clip.antiAlias,
            child: Column(
              children: [
                ThemeTopBarChrome(
                  title: ValueListenableBuilder<String>(
                    valueListenable: draftName,
                    builder: (_, draft, _) => TopBarTitleText(
                      primaryText: draft.isNotEmpty ? draft : fallbackTitle,
                      contentColor: previewScheme.onSurface,
                    ),
                  ),
                  navigationIcon: Icons.segment,
                  flipNavigationIcon: true,
                  contentColor: topBarColor,
                  surfaceStyle: resolvedSnapshot.surfaceStyleFor(
                    ThemeSurfaceRegion.topBar,
                  ),
                  contentForeground: previewScheme.onSurface,
                  actions: [
                    ThemeWorkspaceTopBarButton(
                      open: false,
                      hasBoundWorkspace: false,
                      onPressed: () {},
                    ),
                  ],
                ),
                const Expanded(
                  child: ChatAppearancePreview(
                    showInputPreview: true,
                    fillHeight: true,
                  ),
                ),
              ],
            ),
          );
        },
      ),
    );
  }
}
