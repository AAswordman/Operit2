// ignore_for_file: file_names

import 'dart:async';

import 'package:file_selector/file_selector.dart';
import 'package:flutter/material.dart';
import 'package:operit_ui/operit_ui.dart'
    show
        OperitFontWeight,
        PreparedThemeVisual,
        ThemePreferenceDefaults,
        ThemeUiEngineScope,
        showOperitDialog;

import '../../../../core/bridge/ProxyCoreRuntimeBridge.dart';
import '../../../../core/proxy/generated/CoreProxyClients.g.dart';
import '../../../../core/proxy/generated/CoreProxyModels.g.dart' as core;
import '../../../../data/preferences/UserPreferencesManager.dart';
import 'package:operit2/l10n/AppLocalization.dart';
import '../../../common/components/OperitDialog.dart';
import '../../../main/navigation/AppNavigationModels.dart';
import '../../../main/navigation/ToolPkgCatalogChangeBus.dart';
import '../../../main/screens/OperitScreens.dart';
import '../../../main/screens/ScreenRouteRegistry.dart';
import '../../../theme/OperitTheme.dart';
import '../../../theme/OperitThemeAssets.dart';
import '../../../theme/ThemeTemplateService.dart';
import '../components/SettingsSatinControls.dart';
import 'ThemeCreationDialog.dart';
import 'ThemeGalleryComponents.dart';
import 'ThemeLivePreviewDialog.dart';

class ThemeConfigurationControl extends StatefulWidget {
  /// Creates the visual theme library using the synchronized appearance owner.
  const ThemeConfigurationControl({
    super.key,
    this.clients = const GeneratedCoreProxyClients(ProxyCoreRuntimeBridge()),
    this.onEdit,
    this.onAppearanceChanged,
  });

  final GeneratedCoreProxyClients clients;
  final Future<void> Function(String name)? onEdit;
  final Future<void> Function()? onAppearanceChanged;

  /// Creates the catalog observer and explicit configuration action state.
  @override
  State<ThemeConfigurationControl> createState() =>
      _ThemeConfigurationControlState();
}

class _ThemeConfigurationControlState extends State<ThemeConfigurationControl> {
  late GeneratedApplicationThemeConfigManagerCoreProxy _manager;
  late UserPreferencesManager _preferences;
  late ThemeAssetStore _assets;
  late ThemeTemplateService _templateService;
  late Stream<core.ThemeConfigState> _catalog;
  StreamSubscription<void>? _catalogSubscription;
  List<ThemeTemplateSource> _templates = const <ThemeTemplateSource>[];
  final Map<String, ThemeTemplateThumbnail> _templateThumbnails =
      <String, ThemeTemplateThumbnail>{};
  int _templateLoadRevision = 0;
  bool _busy = false;
  String? _error;

  /// Connects the actual catalog without constructing local theme records.
  @override
  void initState() {
    super.initState();
    _connect();
  }

  /// Reconnects the observer when the owning runtime client changes.
  @override
  void didUpdateWidget(covariant ThemeConfigurationControl oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.clients != widget.clients) _connect();
  }

  @override
  void dispose() {
    _catalogSubscription?.cancel();
    super.dispose();
  }

  /// Opens the existing theme manager and observes installed ToolPkg templates.
  void _connect() {
    _catalogSubscription?.cancel();
    _manager = widget.clients.application.themeConfigManager();
    _preferences = UserPreferencesManager(clients: widget.clients);
    _assets = ThemeAssetStore(
      runtimeStorage: widget.clients.repositoryRuntimeStorageRepository,
    );
    _templateService = ThemeTemplateService(widget.clients);
    _catalog = _manager.watch();
    _error = null;
    _catalogSubscription = ToolPkgCatalogChangeBus.listen(
      () => unawaited(_refreshTemplates()),
    );
    unawaited(_refreshTemplates());
  }

  Future<void> _refreshTemplates() async {
    final revision = ++_templateLoadRevision;
    try {
      final templates = await _templateService.listTemplates();
      if (!mounted || revision != _templateLoadRevision) return;
      final activeKeys = <String>{
        for (final t in templates) '${t.packageName}:${t.templateId}',
      };
      setState(() {
        _templates = templates;
        _templateThumbnails.removeWhere((key, _) => !activeKeys.contains(key));
      });
      for (final template in templates) {
        final key = '${template.packageName}:${template.templateId}';
        if (_templateThumbnails.containsKey(key)) continue;
        unawaited(_loadTemplateThumbnail(template, key, revision));
      }
    } catch (error) {
      if (mounted && revision == _templateLoadRevision) {
        setState(() {
          _error = context.l10n.settingsAppearanceThemeConfigFailed('$error');
        });
      }
    }
  }

  Future<void> _loadTemplateThumbnail(
    ThemeTemplateSource template,
    String key,
    int revision,
  ) async {
    try {
      final thumbnail = await _templateService.loadThumbnail(template);
      if (!mounted || revision != _templateLoadRevision) return;
      setState(() {
        _templateThumbnails[key] = thumbnail;
      });
    } catch (_) {
      // Leave uncached thumbnails with the icon placeholder if receipt loading fails.
    }
  }

  /// Displays the active hero stage, saved poster gallery, and plugin theme shelf.
  @override
  Widget build(BuildContext context) {
    final l10n = context.l10n;

    return StreamBuilder<core.ThemeConfigState>(
      stream: _catalog,
      builder: (context, snapshot) {
        if (snapshot.hasError) {
          return Padding(
            padding: const EdgeInsets.all(16),
            child: Text(
              l10n.settingsAppearanceThemeConfigFailed('${snapshot.error}'),
            ),
          );
        }
        final state = snapshot.data;
        if (state == null) {
          return const Align(
            alignment: Alignment.topCenter,
            child: LinearProgressIndicator(),
          );
        }
        final theme = Theme.of(context);
        final scheme = theme.colorScheme;
        final activeConfig = state.configs
            .where((config) => config.id == state.activeThemeConfigId)
            .firstOrNull;
        final activeSnapshot = activeConfig == null
            ? null
            : ThemePreferenceSnapshot.fromJson(activeConfig.snapshot);
        final otherConfigs = [
          for (final config in state.configs)
            if (config.id != state.activeThemeConfigId) config,
        ];

        return CustomScrollView(
          key: const PageStorageKey('theme-library-scroll'),
          slivers: [
            SliverPadding(
              padding: const EdgeInsets.fromLTRB(20, 20, 20, 28),
              sliver: SliverLayoutBuilder(
                builder: (context, constraints) {
                  final width = constraints.crossAxisExtent;
                  final columns = width >= 780
                      ? 3
                      : width >= 440
                      ? 2
                      : 1;
                  const spacing = 12.0;
                  final cardWidth = (width - spacing * (columns - 1)) / columns;
                  final createMinHeight = columns == 1
                      ? 112.0
                      : (cardWidth * 10 / 16) + 58;

                  final rowCount = (otherConfigs.length + columns) ~/ columns;
                  return SliverList(
                    delegate: SliverChildBuilderDelegate((context, index) {
                      if (index == 0) {
                        return Column(
                          crossAxisAlignment: CrossAxisAlignment.stretch,
                          children: [
                            _buildUiEngineCard(
                              context,
                              activeSnapshot?.uiEngine,
                            ),
                            if (activeConfig != null &&
                                activeSnapshot != null) ...[
                              ThemeActiveHeroStage(
                                key: ValueKey('theme-card:${activeConfig.id}'),
                                config: activeConfig,
                                snapshot: activeSnapshot,
                                assets: _assets,
                                busy: _busy,
                                onModeChanged: (mode) {
                                  if (!_busy &&
                                      mode != activeSnapshot.themeMode) {
                                    _run(() async {
                                      await _manager.patchAppearance(
                                        initialSnapshot: activeSnapshot
                                            .toJson(),
                                        values: {'theme_mode': mode.name},
                                        removeKeys: const [],
                                      );
                                      await widget.onAppearanceChanged?.call();
                                    });
                                  }
                                },
                                onEdit: () => _edit(activeConfig, active: true),
                                onPreview: () =>
                                    _preview(activeConfig, isActive: true),
                                onRename: () => _rename(activeConfig),
                                onDuplicate: () => _create(
                                  initialSource: 'config:${activeConfig.id}',
                                ),
                              ),
                              const SizedBox(height: 24),
                            ],
                            if (_busy) ...[
                              const LinearProgressIndicator(),
                              const SizedBox(height: 16),
                            ],
                            if (_error != null) ...[
                              Text(
                                _error!,
                                style: TextStyle(color: scheme.error),
                              ),
                              const SizedBox(height: 16),
                            ],
                            Row(
                              children: [
                                Expanded(
                                  child: Text(
                                    l10n.settingsAppearanceThemeLibrary,
                                    style: theme.textTheme.titleSmall?.copyWith(
                                      color: scheme.onSurfaceVariant,
                                      fontWeight: OperitFontWeight.bold,
                                    ),
                                  ),
                                ),
                                const SizedBox(width: 8),
                                Container(
                                  padding: const EdgeInsets.symmetric(
                                    horizontal: 7,
                                    vertical: 2,
                                  ),
                                  decoration: BoxDecoration(
                                    color: scheme.surfaceContainerHighest
                                        .withValues(alpha: 0.65),
                                    borderRadius: BorderRadius.circular(999),
                                  ),
                                  child: Text(
                                    '${state.configs.length}',
                                    style: theme.textTheme.labelSmall?.copyWith(
                                      color: scheme.onSurfaceVariant,
                                      fontWeight: OperitFontWeight.medium,
                                    ),
                                  ),
                                ),
                              ],
                            ),
                            const SizedBox(height: 12),
                          ],
                        );
                      }
                      if (index == rowCount + 1) {
                        return Padding(
                          padding: const EdgeInsets.only(top: 26),
                          child: ThemePluginShelfSection(
                            templates: _templates,
                            thumbnails: _templateThumbnails,
                            busy: _busy,
                            onImportToolPkg: _importToolPkg,
                            onOpenMarket: _openMarket,
                            onOpenStudio: () =>
                                unawaited(openWebThemeStudio(context)),
                            onApplyTemplate: _applyTemplate,
                            onPreviewTemplate: _previewTemplate,
                          ),
                        );
                      }
                      final row = index - 1;
                      return Padding(
                        padding: const EdgeInsets.only(bottom: spacing),
                        child: Row(
                          crossAxisAlignment: CrossAxisAlignment.start,
                          spacing: spacing,
                          children: List.generate(columns, (column) {
                            final index = row * columns + column;
                            if (index > otherConfigs.length) {
                              return const Spacer();
                            }
                            final config = index < otherConfigs.length
                                ? otherConfigs[index]
                                : null;
                            return Expanded(
                              child: config == null
                                  ? ConstrainedBox(
                                      constraints: BoxConstraints(
                                        minHeight: createMinHeight,
                                      ),
                                      child: ThemeCreateCanvasCard(
                                        key: const ValueKey(
                                          'theme-config-create',
                                        ),
                                        title: l10n.settingsAppearanceThemeNew,
                                        subtitle: l10n
                                            .uiThemeConfigurationControlSubtitle,
                                        busy: _busy,
                                        onTap: _create,
                                      ),
                                    )
                                  : ThemeGalleryPosterCard(
                                      key: ValueKey('theme-card:${config.id}'),
                                      config: config,
                                      assets: _assets,
                                      busy: _busy,
                                      onApply: () => _run(() async {
                                        await _manager.apply(id: config.id);
                                      }),
                                      onEdit: () =>
                                          _edit(config, active: false),
                                      onPreview: () =>
                                          _preview(config, isActive: false),
                                      onRename: () => _rename(config),
                                      onDuplicate: () => _create(
                                        initialSource: 'config:${config.id}',
                                      ),
                                      onDelete: () => _delete(config),
                                    ),
                            );
                          }),
                        ),
                      );
                    }, childCount: rowCount + 2),
                  );
                },
              ),
            ),
          ],
        );
      },
    );
  }

  /// Shows the shared UI engine switch directly in the appearance library.
  Widget _buildUiEngineCard(BuildContext context, String? storedEngine) {
    final l10n = context.l10n;
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    final isDark = theme.brightness == Brightness.dark;
    final themeController = OperitTheme.maybeOf(context);
    final engine =
        themeController?.themePreferenceSnapshot.uiEngine ??
        storedEngine ??
        ThemePreferenceDefaults.UI_ENGINE_MATERIAL;
    final control = SatinSegmentedControl<String>(
      key: const ValueKey('appearance-ui-engine-control'),
      value: engine,
      onChanged: (value) {
        final controller = OperitTheme.maybeOf(context);
        if (controller != null) {
          unawaited(controller.saveThemeSettings(uiEngine: value));
        } else {
          unawaited(_saveUiEnginePreference(value));
        }
      },
      items: <({String value, IconData? icon, String label})>[
        (
          value: ThemePreferenceDefaults.UI_ENGINE_MATERIAL,
          icon: Icons.widgets_outlined,
          label: l10n.settingsAppearanceUiEngineMaterial,
        ),
        (
          value: ThemePreferenceDefaults.UI_ENGINE_MIUIX,
          icon: Icons.auto_awesome_outlined,
          label: l10n.settingsAppearanceUiEngineMiuix,
        ),
      ],
    );
    if (ThemeUiEngineScope.isMiuixOf(context)) {
      return SatinSectionCard(
        cardKey: const ValueKey('appearance-ui-engine-card'),
        title: l10n.settingsAppearanceUiEngineTitle,
        icon: Icons.widgets_outlined,
        margin: const EdgeInsets.only(bottom: 16),
        children: [control],
      );
    }
    return Container(
      key: const ValueKey('appearance-ui-engine-card'),
      margin: const EdgeInsets.only(bottom: 16),
      padding: const EdgeInsets.fromLTRB(13, 11, 13, 13),
      decoration: BoxDecoration(
        color: scheme.surfaceContainerHigh.withValues(
          alpha: isDark ? 0.26 : 0.56,
        ),
        borderRadius: BorderRadius.circular(14),
        border: Border.all(
          color: scheme.onSurface.withValues(alpha: isDark ? 0.065 : 0.08),
          width: 0.9,
        ),
      ),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        mainAxisSize: MainAxisSize.min,
        children: <Widget>[
          Row(
            children: <Widget>[
              Container(
                width: 22,
                height: 22,
                decoration: BoxDecoration(
                  color: scheme.primary.withValues(alpha: isDark ? 0.14 : 0.11),
                  borderRadius: BorderRadius.circular(6.5),
                ),
                child: Icon(
                  Icons.widgets_outlined,
                  size: 13.5,
                  color: scheme.primary,
                ),
              ),
              const SizedBox(width: 8),
              Expanded(
                child: Text(
                  l10n.settingsAppearanceUiEngineTitle,
                  style: theme.textTheme.titleSmall?.copyWith(
                    fontSize: 13.5,
                    letterSpacing: 0.15,
                  ),
                ),
              ),
            ],
          ),
          const SizedBox(height: 10),
          control,
        ],
      ),
    );
  }

  /// Persists the engine when this control is hosted without the theme scope.
  Future<void> _saveUiEnginePreference(String engine) async {
    await _preferences.saveThemeSettings(uiEngine: engine);
    await widget.onAppearanceChanged?.call();
  }

  /// Preserves the original operation failure and exposes it without changing selections.
  Future<void> _run(Future<void> Function() action) async {
    setState(() {
      _busy = true;
      _error = null;
    });
    try {
      await action();
    } catch (error) {
      if (mounted) {
        setState(
          () => _error = context.l10n.settingsAppearanceThemeConfigFailed(
            '$error',
          ),
        );
      }
    } finally {
      if (mounted) setState(() => _busy = false);
    }
  }

  /// Opens the active configuration directly and applies only a different selection.
  Future<void> _edit(
    core.CoreDataPreferencesThemeConfigManagerThemeConfig config, {
    required bool active,
  }) async {
    if (active) {
      await widget.onEdit?.call(config.name);
      return;
    }
    var applied = false;
    await _run(() async {
      await _manager.apply(id: config.id);
      applied = true;
    });
    if (applied && mounted) await widget.onEdit?.call(config.name);
  }

  Future<void> _preview(
    core.CoreDataPreferencesThemeConfigManagerThemeConfig config, {
    required bool isActive,
  }) async {
    final applied = await ThemeLivePreviewDialog.show(
      context,
      title: config.name,
      snapshot: ThemePreferenceSnapshot.fromJson(config.snapshot),
      assets: _assets,
      isActive: isActive,
    );
    if (applied == true && !isActive && mounted) {
      await _run(() async {
        await _manager.apply(id: config.id);
      });
    }
  }

  Future<void> _delete(
    core.CoreDataPreferencesThemeConfigManagerThemeConfig config,
  ) async {
    final l10n = context.l10n;
    final accepted = await showOperitDialog<bool>(
      context: context,
      builder: (context) => OperitDialogScaffold(
        title: l10n.settingsAppearanceThemeDeleteTitle,
        expandContent: false,
        actions: [
          TextButton(
            onPressed: () => Navigator.pop(context, false),
            child: Text(l10n.cancel),
          ),
          TextButton(
            onPressed: () => Navigator.pop(context, true),
            child: Text(
              l10n.delete,
              style: TextStyle(color: Theme.of(context).colorScheme.error),
            ),
          ),
        ],
        child: Text(l10n.settingsAppearanceThemeDeleteConfirm(config.name)),
      ),
    );
    if (accepted == true && mounted) {
      await _run(() => _manager.delete(id: config.id));
    }
  }

  /// Creates from a visual source picker, then opens the new theme's editor.
  Future<void> _create({String initialSource = 'defaults'}) async {
    final service = ThemeTemplateService(widget.clients);
    List<ThemeTemplateSource>? templates;
    List<core.CoreDataPreferencesThemeConfigManagerThemeConfig>? configs;
    ThemePreferenceSnapshot? current;
    await _run(() async {
      configs = await _manager.list();
      templates = await service.listTemplates();
      current = await _preferences.resolveThemePreferenceSnapshot();
    });
    if (!mounted || templates == null || configs == null || current == null) {
      return;
    }
    final choice = await showOperitDialog<ThemeCreationChoice>(
      context: context,
      builder: (_) => ThemeCreationDialog(
        configs: configs!,
        templates: templates!,
        current: current!,
        service: service,
        assets: _assets,
        initialSource: initialSource,
      ),
    );
    if (choice == null || !mounted) return;
    String? createdName;
    await _run(() async {
      final Map<String, Object?> snapshot;
      if (choice.source == 'defaults') {
        snapshot = UserPreferencesManager.defaultThemePreferenceSnapshot
            .toJson();
      } else if (choice.source == 'current') {
        snapshot = current!.toJson();
      } else if (choice.source.startsWith('config:')) {
        snapshot = (await _manager.getValue(
          id: choice.source.substring(7),
        )).snapshot;
      } else {
        final template = templates!.singleWhere(
          (source) =>
              choice.source ==
              'template:${source.packageName}:${source.templateId}',
        );
        snapshot = (await service.createSnapshot(template)).toJson();
      }
      final config = await _manager.create(
        name: choice.name,
        snapshot: snapshot,
      );
      await _manager.apply(id: config.id);
      createdName = config.name;
    });
    if (createdName != null && mounted) await widget.onEdit?.call(createdName!);
  }

  /// Renames the selected configuration while retaining its current persisted appearance.
  Future<void> _rename(
    core.CoreDataPreferencesThemeConfigManagerThemeConfig config,
  ) async {
    final name = await _readName(
      context.l10n.settingsAppearanceThemeConfigRename,
      config.name,
      context.l10n.save,
    );
    if (name == null || !mounted) return;
    await _run(() async {
      await _manager.rename(id: config.id, name: name);
    });
  }

  Future<void> _importToolPkg() async {
    final file = await openFile(
      acceptedTypeGroups: const <XTypeGroup>[
        XTypeGroup(label: 'ToolPkg', extensions: <String>['toolpkg']),
      ],
    );
    if (!mounted || file == null) return;
    await _run(() async {
      final result = await widget.clients.application
          .packageManager()
          .addPackageFileFromExternalStorageResult(filePath: file.path);
      if (!result.packageFormat.contains('toolpkg')) {
        throw StateError('Selected file is not a ToolPkg: ${file.path}');
      }
      ToolPkgCatalogChangeBus.notifyCatalogChanged(reloadPluginCode: false);
      await _refreshTemplates();
    });
  }

  void _openMarket() {
    final entry = ScreenRouteRegistry.toEntry(
      screen: const MarketScreenRoute(),
    );
    AppRouterGateway.navigate(
      routeId: entry.routeId,
      args: entry.args,
      source: entry.source,
    );
  }

  Future<void> _applyTemplate(ThemeTemplateSource template) async {
    final name = template.templateName.isNotEmpty
        ? template.templateName
        : template.label;
    await _run(() async {
      final snapshot = await _templateService.createSnapshot(template);
      final config = await _manager.create(
        name: name,
        snapshot: snapshot.toJson(),
      );
      await _manager.apply(id: config.id);
    });
  }

  Future<void> _previewTemplate(ThemeTemplateSource template) async {
    PreparedThemeVisual? visual;
    await _run(() async {
      visual = await _templateService.preparePreview(template);
    });
    final prepared = visual;
    if (!mounted || prepared == null) {
      prepared?.dispose();
      return;
    }
    final title = template.templateName.isNotEmpty
        ? template.templateName
        : template.label;

    final applied = await ThemeLivePreviewDialog.show(
      context,
      title: title,
      snapshot: prepared.snapshot(
        UserPreferencesManager.defaultThemePreferenceSnapshot,
      ),
      visual: prepared,
      assets: _assets,
      applyLabel: context.l10n.uiThemeConfigurationControlApplyLabel,
    );
    prepared.dispose();
    if (applied == true && mounted) {
      await _applyTemplate(template);
    }
  }

  /// Requires an explicit nonblank name before creating or renaming a saved theme.
  Future<String?> _readName(
    String title,
    String initial,
    String actionLabel,
  ) async {
    final l10n = context.l10n;
    var selectedName = initial;
    final form = GlobalKey<FormState>();
    return showOperitDialog<String>(
      context: context,
      builder: (dialogContext) => OperitDialogScaffold(
        title: title,
        expandContent: false,
        actions: [
          TextButton(
            onPressed: () => Navigator.of(dialogContext).pop(),
            child: Text(l10n.cancel),
          ),
          FilledButton(
            onPressed: () {
              if (form.currentState!.validate()) {
                form.currentState!.save();
                Navigator.of(dialogContext).pop(selectedName);
              }
            },
            child: Text(actionLabel),
          ),
        ],
        child: Form(
          key: form,
          child: TextFormField(
            initialValue: initial,
            onSaved: (value) {
              selectedName = value!.trim();
            },
            autofocus: true,
            decoration: InputDecoration(
              labelText: l10n.settingsAppearanceThemeConfigName,
            ),
            validator: (value) => value == null || value.trim().isEmpty
                ? l10n.settingsAppearanceThemeConfigNameRequired
                : null,
          ),
        ),
      ),
    );
  }
}
