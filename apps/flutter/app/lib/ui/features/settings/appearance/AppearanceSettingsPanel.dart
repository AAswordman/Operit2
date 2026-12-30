// ignore_for_file: file_names

import 'dart:async';
import 'dart:typed_data';
import 'dart:ui' as ui;

import 'package:file_selector/file_selector.dart';
import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:fvp/fvp.dart' show FvpCreateCancelledException;
import 'package:operit_ui/operit_ui.dart'
    show
        OperitFontWeight,
        ThemeAssetFailure,
        ThemeAssetFailureKind,
        ThemeAssetPurpose,
        ThemeAssetScope,
        ThemeAssetStage,
        ThemeGlassSurfaceGroup,
        ThemePreferenceDefaults,
        ThemeSurfaceRegion,
        ThemeSurfaceStyle,
        ThemeTopBarChrome,
        decodeThemeImageBytes,
        themeImageFittedSize,
        themeImageMaxDimension,
        themeImageMaxPixels;

import '../../../../core/bridge/ProxyCoreRuntimeBridge.dart';
import '../../../../core/host/AppToastController.dart';
import '../../../../core/logging/ClientLogger.dart';
import '../../../../core/proxy/generated/CoreProxyClients.g.dart';
import '../../../../data/preferences/UserPreferencesManager.dart';
import 'package:operit2/l10n/AppLocalization.dart';
import '../../chat/components/style/bubble/BubbleSurface.dart';
import '../../../common/ChatAvatarScope.dart';
import '../../../common/contributions/ToolPkgChatUiCatalog.dart';
import '../../../common/components/OperitDialog.dart';
import '../../../common/layout/ApplicationZoom.dart';
import '../../../theme/OperitTheme.dart';
import '../../../theme/ThemeColorPresets.dart';
import '../../../theme/OperitThemeAssets.dart';
import '../../../theme/ThemeVideoAssetLoader.dart';
import '../components/SettingsControlStyles.dart' show SettingsInfoBadge;
import '../components/SettingsSatinControls.dart';
import 'BubbleImageAdjustEditor.dart';
import 'ChatAppearancePreview.dart';
import 'DeviceFontPicker.dart';
import 'ThemeConfigurationControl.dart';
import 'ThemeGalleryComponents.dart';
import 'ThemeLivePreviewDialog.dart';

enum _AppearanceSettingsTab { theme, background, typography, interaction }

enum _InspectTarget {
  mode,
  color,
  surface,
  bg,
  sidebar,
  fonts,
  scale,
  bubbleStyle,
  msgColor,
  input,
}

const List<_AppearanceSettingsTab> _appearanceSettingsTabs =
    <_AppearanceSettingsTab>[
      _AppearanceSettingsTab.theme,
      _AppearanceSettingsTab.background,
      _AppearanceSettingsTab.typography,
      _AppearanceSettingsTab.interaction,
    ];

class AppearanceSettingsPanel extends StatelessWidget {
  const AppearanceSettingsPanel({
    super.key,
    this.clients = const GeneratedCoreProxyClients(ProxyCoreRuntimeBridge()),
  });

  final GeneratedCoreProxyClients clients;

  /// Opens appearance settings at the visual theme library.
  @override
  Widget build(BuildContext context) {
    return ThemeConfigurationControl(
      clients: clients,
      onAppearanceChanged: OperitTheme.of(context).reloadTheme,
      onEdit: (name) {
        final profile = ToolPkgChatUiCatalog(clients: clients).loadContext(chatId: null);
        final assets = ThemeAssetStore(
          runtimeStorage: clients.repositoryRuntimeStorageRepository,
        );
        return Navigator.of(context).push<void>(
          MaterialPageRoute<void>(
            builder: (context) => ThemeAssetScope(
              resolver: assets,
              thumbnails: assets.thumbnails,
              diagnostics: ThemeAssetScope.diagnosticsOf(context),
              child: ThemeGlassSurfaceGroup(
                child: FutureBuilder<ChatUiContext>(
                  future: profile,
                  builder: (context, state) => ChatAvatarScope(
                    profile: state.data?.avatars ?? const ChatAvatarProfile(),
                    child: _AppearanceThemeEditor(themeName: name),
                  ),
                ),
              ),
            ),
          ),
        );
      },
    );
  }
}

/// Streamlined appearance studio pairing a 392px inspector with a full live stage.
class _AppearanceThemeEditor extends StatefulWidget {
  const _AppearanceThemeEditor({required this.themeName});

  final String themeName;

  @override
  State<_AppearanceThemeEditor> createState() => _AppearanceThemeEditorState();
}

class _AppearanceThemeEditorState extends State<_AppearanceThemeEditor>
    with SingleTickerProviderStateMixin {
  late final TabController _tabController = TabController(
    length: _appearanceSettingsTabs.length,
    vsync: this,
  );
  final Map<_InspectTarget, GlobalKey> _targetKeys =
      <_InspectTarget, GlobalKey>{
        for (final target in _InspectTarget.values) target: GlobalKey(),
      };

  final Set<int> _visitedTabs = <int>{0};
  bool _phoneViewport = false;
  Brightness? _brightnessOverride;
  bool? _mobilePreviewExpanded;
  bool _mobileSidebarOverlay = false;
  bool _editingThemeColors = false;
  bool _editingMessageColors = false;
  bool _surfaceMatrixExpanded = false;
  _InspectTarget? _focusedTarget;
  Timer? _focusTimer;

  _SurfacePreset _surfacePresetFromSnapshot(ThemePreferenceSnapshot snapshot) {
    if (!snapshot.transparentSurfaceEnabled) {
      return _SurfacePreset.normal;
    }
    if (_surfaceMatrixExpanded) {
      return _SurfacePreset.custom;
    }
    final allFrosted = ThemeSurfaceRegion.values.every(
      (region) =>
          snapshot.configuredSurfaceStyleFor(region) ==
          ThemeSurfaceStyle.frosted,
    );
    return allFrosted ? _SurfacePreset.allFrosted : _SurfacePreset.custom;
  }

  Future<void> _applySurfacePreset(
    OperitThemeController themeController,
    _SurfacePreset preset,
  ) async {
    switch (preset) {
      case _SurfacePreset.normal:
        setState(() => _surfaceMatrixExpanded = false);
        await themeController.saveThemeSettings(
          transparentSurfaceEnabled: false,
        );
      case _SurfacePreset.allFrosted:
        setState(() => _surfaceMatrixExpanded = false);
        await themeController.saveAppearanceFields(<String, Object?>{
          'transparentSurfaceEnabled': true,
          for (final region in ThemeSurfaceRegion.values)
            region.jsonKey: ThemeSurfaceStyle.frosted.name,
        });
      case _SurfacePreset.custom:
        setState(() => _surfaceMatrixExpanded = true);
        await themeController.saveAppearanceFields(<String, Object?>{
          'transparentSurfaceEnabled': true,
        });
    }
  }

  @override
  void initState() {
    super.initState();
    _tabController.addListener(_handleTabChanged);
  }

  @override
  void dispose() {
    _focusTimer?.cancel();
    _tabController
      ..removeListener(_handleTabChanged)
      ..dispose();
    super.dispose();
  }

  void _handleTabChanged() {
    if (!mounted) return;
    setState(() {
      _visitedTabs.add(_tabController.index);
      if (_appearanceSettingsTabs[_tabController.index] !=
          _AppearanceSettingsTab.background) {
        _mobileSidebarOverlay = false;
      }
    });
  }

  void _inspect(_AppearanceSettingsTab tab, _InspectTarget target) {
    _focusTimer?.cancel();
    final index = _appearanceSettingsTabs.indexOf(tab);
    setState(() {
      _visitedTabs.add(index);
      _focusedTarget = target;
      if (target == _InspectTarget.sidebar) {
        _mobileSidebarOverlay = true;
      }
      if (target == _InspectTarget.surface) {
        _surfaceMatrixExpanded = true;
      }
    });
    if (_tabController.index != index) {
      _tabController.index = index;
    }
    _focusTimer = Timer(const Duration(milliseconds: 950), () {
      if (mounted) {
        setState(() => _focusedTarget = null);
      }
    });
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!mounted) return;
      final targetContext = _targetKeys[target]?.currentContext;
      final renderObject = targetContext?.findRenderObject();
      if (targetContext != null &&
          targetContext.mounted &&
          renderObject is RenderBox &&
          renderObject.attached &&
          renderObject.hasSize) {
        unawaited(
          Scrollable.ensureVisible(
            targetContext,
            duration: const Duration(milliseconds: 240),
            curve: Curves.easeOutCubic,
            alignment: 0.12,
          ),
        );
      }
    });
  }

  Future<void> _confirmAndReset(
    BuildContext context,
    OperitThemeController themeController,
  ) async {
    final l10n = context.l10n;

    final confirmed = await showDialog<bool>(
      context: context,
      builder: (dialogContext) => OperitDialogScaffold(
        title: l10n.settingsAppearanceResetTheme,
        icon: const Icon(Icons.restart_alt),
        maxWidth: 400,
        showCloseButton: true,
        actions: <Widget>[
          TextButton(
            onPressed: () => Navigator.of(dialogContext).pop(false),
            child: Text(l10n.cancel),
          ),
          FilledButton(
            onPressed: () => Navigator.of(dialogContext).pop(true),
            child: Text(l10n.settingsAppearanceResetTheme),
          ),
        ],
        child: Text(context.l10n.uiAppearanceSettingsPanelChild),
      ),
    );
    if (confirmed == true) {
      await themeController.resetThemeSettings();
      if (!mounted) return;
      setState(() {
        _editingThemeColors = false;
        _editingMessageColors = false;
        _surfaceMatrixExpanded = false;
      });
    }
  }

  @override
  Widget build(BuildContext context) {
    final l10n = context.l10n;
    final themeController = OperitTheme.of(context);
    final snapshot = themeController.themePreferenceSnapshot;
    final scheme = Theme.of(context).colorScheme;
    final isDark = Theme.of(context).brightness == Brightness.dark;

    return Scaffold(
      backgroundColor: scheme.surface,
      body: Column(
        children: <Widget>[
          _AppearanceHeaderBar(
            themeName: widget.themeName,
            onBack: () => Navigator.of(context).maybePop(),
            onOpenStudio: () => openWebThemeStudio(context),
            onReset: () => _confirmAndReset(context, themeController),
          ),
          Expanded(
            child: LayoutBuilder(
              builder: (context, constraints) {
                final tabViews = AnimatedBuilder(
                  animation: _tabController,
                  builder: (context, _) {
                    final activeIndex = _tabController.index;
                    return IndexedStack(
                      index: activeIndex,
                      children: <Widget>[
                        for (var i = 0; i < _appearanceSettingsTabs.length; i++)
                          if (_visitedTabs.contains(i))
                            Builder(
                              key: ValueKey(_appearanceSettingsTabs[i]),
                              builder: (context) {
                                final tab = _appearanceSettingsTabs[i];
                                final controller = OperitTheme.of(context);
                                final currentSnapshot =
                                    controller.themePreferenceSnapshot;
                                return _AppearanceInspectorList(
                                  storageId: tab.name,
                                  children: switch (tab) {
                                    _AppearanceSettingsTab.theme =>
                                      _buildThemeTab(
                                        context,
                                        l10n,
                                        controller,
                                        currentSnapshot,
                                      ),
                                    _AppearanceSettingsTab.background =>
                                      _buildBackgroundTab(
                                        context,
                                        l10n,
                                        controller,
                                        currentSnapshot,
                                      ),
                                    _AppearanceSettingsTab.typography =>
                                      _buildTypographyTab(
                                        context,
                                        l10n,
                                        controller,
                                        currentSnapshot,
                                      ),
                                    _AppearanceSettingsTab.interaction =>
                                      _buildInteractionTab(
                                        context,
                                        l10n,
                                        controller,
                                        currentSnapshot,
                                      ),
                                  },
                                );
                              },
                            )
                          else
                            const SizedBox.shrink(),
                      ],
                    );
                  },
                );

                if (constraints.maxWidth >= 820) {
                  return Row(
                    crossAxisAlignment: CrossAxisAlignment.stretch,
                    children: <Widget>[
                      Container(
                        width: 392,
                        color: isDark
                            ? scheme.surfaceContainerLowest.withValues(
                                alpha: 0.48,
                              )
                            : scheme.surfaceContainerLow.withValues(
                                alpha: 0.52,
                              ),
                        child: Column(
                          children: <Widget>[
                            Padding(
                              padding: const EdgeInsets.fromLTRB(12, 10, 12, 8),
                              child: _AppearanceCategoryTrack(
                                key: const ValueKey('appearance-editor-tabs'),
                                controller: _tabController,
                              ),
                            ),
                            Divider(
                              height: 1,
                              thickness: 1,
                              color: scheme.outlineVariant.withValues(
                                alpha: isDark ? 0.18 : 0.28,
                              ),
                            ),
                            Expanded(child: tabViews),
                            _StudioBridgeFooter(
                              onTap: () => openWebThemeStudio(context),
                            ),
                          ],
                        ),
                      ),
                      VerticalDivider(
                        width: 1,
                        thickness: 1,
                        color: scheme.outlineVariant.withValues(
                          alpha: isDark ? 0.20 : 0.30,
                        ),
                      ),
                      Expanded(
                        child: Container(
                          color: scheme.surface,
                          padding: const EdgeInsets.fromLTRB(16, 12, 18, 16),
                          child: _ChatAppearanceLivePreviewStage(
                            themeName: widget.themeName,
                            snapshot: snapshot,
                            phoneViewport: _phoneViewport,
                            brightnessOverride: _brightnessOverride,
                            onViewportChanged: (value) {
                              setState(() => _phoneViewport = value);
                            },
                            onBrightnessChanged: (value) {
                              setState(() => _brightnessOverride = value);
                            },
                            onInspect: _inspect,
                          ),
                        ),
                      ),
                    ],
                  );
                }

                return _buildMobileLayout(
                  context: context,
                  l10n: l10n,
                  constraints: constraints,
                  snapshot: snapshot,
                  tabViews: tabViews,
                );
              },
            ),
          ),
        ],
      ),
    );
  }

  Widget _buildMobileLayout({
    required BuildContext context,
    required AppLocalizations l10n,
    required BoxConstraints constraints,
    required ThemePreferenceSnapshot snapshot,
    required Widget tabViews,
  }) {
    final scheme = Theme.of(context).colorScheme;
    final previewExpanded =
        _mobilePreviewExpanded ?? (constraints.maxHeight >= 440);
    final Widget pinnedPreviewArea;
    if (previewExpanded) {
      final previewHeight = (constraints.maxHeight * 0.52).clamp(0.0, 460.0);
      pinnedPreviewArea = ConstrainedBox(
        constraints: BoxConstraints(maxHeight: previewHeight),
        child: _MobileLivePreviewPanel(
          themeName: widget.themeName,
          snapshot: snapshot,
          maxHeight: previewHeight,
          brightnessOverride: _brightnessOverride,
          showSidebarDrawer: _mobileSidebarOverlay,
          showSidebarToggle:
              _appearanceSettingsTabs[_tabController.index] ==
              _AppearanceSettingsTab.background,
          onBrightnessChanged: (value) {
            setState(() => _brightnessOverride = value);
          },
          onToggleSidebarDrawer: () {
            setState(() => _mobileSidebarOverlay = !_mobileSidebarOverlay);
          },
          onCollapse: () {
            setState(() => _mobilePreviewExpanded = false);
          },
          onInspect: _inspect,
        ),
      );
    } else {
      pinnedPreviewArea = Material(
        color: scheme.surfaceContainerHighest.withValues(alpha: 0.35),
        shape: RoundedRectangleBorder(
          borderRadius: BorderRadius.circular(12),
          side: BorderSide(
            color: scheme.outlineVariant.withValues(alpha: 0.22),
          ),
        ),
        child: InkWell(
          borderRadius: BorderRadius.circular(12),
          onTap: () {
            setState(() => _mobilePreviewExpanded = true);
          },
          child: Padding(
            padding: const EdgeInsets.symmetric(horizontal: 14, vertical: 10),
            child: Row(
              children: <Widget>[
                Icon(
                  Icons.visibility_outlined,
                  size: 18,
                  color: scheme.primary,
                ),
                const SizedBox(width: 8),
                Expanded(
                  child: Text(
                    l10n.settingsAppearanceLivePreviewTitle,
                    style: Theme.of(context).textTheme.titleSmall?.copyWith(
                      fontWeight: OperitFontWeight.medium,
                    ),
                  ),
                ),
                SettingsInfoBadge(label: l10n.settingsAppearancePreviewExpand),
                const SizedBox(width: 4),
                Icon(
                  Icons.keyboard_arrow_down,
                  size: 18,
                  color: scheme.onSurfaceVariant,
                ),
              ],
            ),
          ),
        ),
      );
    }

    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: <Widget>[
        Padding(
          padding: const EdgeInsets.fromLTRB(12, 10, 12, 6),
          child: pinnedPreviewArea,
        ),
        Padding(
          padding: const EdgeInsets.fromLTRB(12, 2, 12, 8),
          child: _AppearanceCategoryTrack(
            key: const ValueKey('appearance-editor-tabs'),
            controller: _tabController,
          ),
        ),
        Expanded(child: tabViews),
      ],
    );
  }

  List<Widget> _buildThemeTab(
    BuildContext context,
    AppLocalizations l10n,
    OperitThemeController themeController,
    ThemePreferenceSnapshot snapshot,
  ) {
    final selectedColorId =
        _editingThemeColors || snapshot.themePaletteJson != null
        ? 'custom'
        : _selectedColorPresetId(snapshot);
    final surfacePreset = _surfacePresetFromSnapshot(snapshot);
    final customColors = _editableThemeColors(context, snapshot);
    return <Widget>[
      SatinSectionCard(
        cardKey: _targetKeys[_InspectTarget.mode],
        highlighted: _focusedTarget == _InspectTarget.mode,
        title: l10n.settingsAppearanceThemeMode,
        icon: Icons.brightness_6_outlined,
        children: <Widget>[
          _ThemeModeSelector(
            value: themeController.themeMode,
            onChanged: (themeMode) {
              unawaited(themeController.setThemeMode(themeMode));
            },
          ),
        ],
      ),
      SatinSectionCard(
        cardKey: _targetKeys[_InspectTarget.color],
        highlighted: _focusedTarget == _InspectTarget.color,
        title: l10n.settingsAppearanceColorSection,
        icon: Icons.color_lens_outlined,
        children: <Widget>[
          _ThemeColorPresetSelector(
            selectedId: selectedColorId,
            customColors: customColors,
            onChanged: (preset) {
              setState(() => _editingThemeColors = false);
              unawaited(
                themeController.saveThemeSettings(
                  useCustomColors: preset.useCustomColors,
                  customPrimaryColor: preset.primaryColor,
                  customSecondaryColor: preset.secondaryColor,
                ),
              );
            },
            onCustomTap: () => setState(() => _editingThemeColors = true),
          ),
          AnimatedSize(
            duration: const Duration(milliseconds: 220),
            curve: Curves.easeOutCubic,
            alignment: Alignment.topCenter,
            child: selectedColorId == 'custom'
                ? Padding(
                    padding: const EdgeInsets.only(top: 10),
                    child: _InlineThemeColorDrawer(
                      colors: customColors,
                      themeController: themeController,
                    ),
                  )
                : const SizedBox(width: double.infinity, height: 0),
          ),
        ],
      ),
      SatinSectionCard(
        cardKey: _targetKeys[_InspectTarget.surface],
        highlighted: _focusedTarget == _InspectTarget.surface,
        title: l10n.settingsAppearanceMessageSurface,
        icon: Icons.layers_outlined,
        children: <Widget>[
          _MessageSurfaceSelector(
            value: surfacePreset,
            onChanged: (preset) {
              unawaited(_applySurfacePreset(themeController, preset));
            },
          ),
          AnimatedSize(
            duration: const Duration(milliseconds: 220),
            curve: Curves.easeOutCubic,
            alignment: Alignment.topCenter,
            child: surfacePreset == _SurfacePreset.custom
                ? Padding(
                    padding: const EdgeInsets.only(top: 10),
                    child: _InlineSurfaceRegionMatrix(
                      snapshot: snapshot,
                      onRegionChanged: (region, style) {
                        unawaited(
                          themeController
                              .saveAppearanceFields(<String, Object?>{
                                'transparentSurfaceEnabled': true,
                                region.jsonKey: style.name,
                              }),
                        );
                      },
                    ),
                  )
                : Padding(
                    padding: const EdgeInsets.only(top: 8),
                    child: _BodyText(
                      context.l10n.uiAppearanceSettingsPanelChild2,
                    ),
                  ),
          ),
        ],
      ),
    ];
  }

  List<Widget> _buildBackgroundTab(
    BuildContext context,
    AppLocalizations l10n,
    OperitThemeController themeController,
    ThemePreferenceSnapshot snapshot,
  ) {
    final hasBackgroundMedia =
        snapshot.backgroundImageUri != null &&
        snapshot.backgroundImageUri!.isNotEmpty;
    final isVideo =
        snapshot.backgroundMediaType == UserPreferencesManager.MEDIA_TYPE_VIDEO;
    final effectiveBlur = snapshot.useBackgroundBlur
        ? snapshot.backgroundBlurRadius.clamp(0.0, 40.0)
        : 0.0;
    return <Widget>[
      SatinSectionCard(
        cardKey: _targetKeys[_InspectTarget.bg],
        highlighted: _focusedTarget == _InspectTarget.bg,
        title: l10n.settingsAppearanceBackgroundSection,
        icon: Icons.wallpaper_outlined,
        action: hasBackgroundMedia
            ? SatinMiniSwitch(
                label: l10n.settingsAppearanceBackgroundSection,
                value: snapshot.useBackgroundImage,
                onChanged: (value) {
                  unawaited(
                    themeController.saveThemeSettings(
                      useBackgroundImage: value,
                    ),
                  );
                },
              )
            : null,
        children: <Widget>[
          _BackgroundMediaSelector(
            hasMedia: hasBackgroundMedia,
            enabled: snapshot.useBackgroundImage,
            isVideo: isVideo,
            mediaUri: snapshot.backgroundImageUri,
            mediaLabel: _backgroundImageLabel(
              l10n,
              snapshot.backgroundImageUri,
            ),
            chooseImageLabel: l10n.settingsAppearanceBackgroundChooseImage,
            chooseVideoLabel: l10n.settingsAppearanceBackgroundChooseVideo,
            disableTooltip: l10n.settingsAppearanceBackgroundDisable,
            videoMuted: snapshot.videoBackgroundMuted,
            videoLoop: snapshot.videoBackgroundLoop,
            videoMutedLabel: l10n.settingsAppearanceBackgroundVideoMuted,
            videoLoopLabel: l10n.settingsAppearanceBackgroundVideoLoop,
            opacity: snapshot.backgroundImageOpacity.clamp(0.1, 0.8),
            opacityLabel: context.l10n.uiAppearanceSettingsPanelOpacityLabel,
            blurRadius: effectiveBlur,
            blurLabel: context.l10n.uiAppearanceSettingsPanelBlurLabel,
            onPickImage: () {
              unawaited(_pickBackgroundImage(context, themeController));
            },
            onPickVideo: () {
              unawaited(_pickBackgroundVideo(context, themeController));
            },
            onRecropImage: hasBackgroundMedia && !isVideo
                ? () {
                    unawaited(
                      _recropBackgroundImage(
                        context,
                        themeController,
                        snapshot.backgroundImageUri!,
                      ),
                    );
                  }
                : null,
            onClearMedia: () {
              unawaited(
                themeController.saveAppearanceFields(<String, Object?>{
                  'useBackgroundImage': false,
                  'backgroundImageUri': null,
                }),
              );
            },
            onToggleMuted: (value) {
              unawaited(
                themeController.saveThemeSettings(videoBackgroundMuted: value),
              );
            },
            onToggleLoop: (value) {
              unawaited(
                themeController.saveThemeSettings(videoBackgroundLoop: value),
              );
            },
            onPreviewOpacity: (value) {
              themeController.previewThemeSettings(
                backgroundImageOpacity: value,
              );
            },
            onSaveOpacity: (value) {
              final rounded = (value * 100).round() / 100.0;
              unawaited(
                themeController.saveThemeSettings(
                  backgroundImageOpacity: rounded,
                ),
              );
            },
            onPreviewBlur: (value) {
              themeController.previewThemeSettings(
                useBackgroundBlur: value >= 0.5,
                backgroundBlurRadius: value < 0.5 ? 0.0 : value,
              );
            },
            onSaveBlur: (value) {
              final rounded = value < 0.5 ? 0.0 : value.roundToDouble();
              unawaited(
                themeController.saveThemeSettings(
                  useBackgroundBlur: rounded > 0,
                  backgroundBlurRadius: rounded,
                ),
              );
            },
          ),
        ],
      ),
      _buildSidebarBackgroundSection(
        context,
        l10n,
        themeController,
        snapshot,
        cardKey: _targetKeys[_InspectTarget.sidebar],
        highlighted: _focusedTarget == _InspectTarget.sidebar,
      ),
    ];
  }

  List<Widget> _buildTypographyTab(
    BuildContext context,
    AppLocalizations l10n,
    OperitThemeController themeController,
    ThemePreferenceSnapshot snapshot,
  ) {
    final applicationZoom = ApplicationZoomScope.of(context);

    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    final satin = ThemeSatinPalette.of(theme);
    final fontScale = snapshot.fontScale.clamp(0.85, 1.3);
    final zoomIndex = ApplicationZoom.levels
        .indexOf(applicationZoom.zoom)
        .clamp(0, ApplicationZoom.levels.length - 1);

    return <Widget>[
      SatinSectionCard(
        cardKey: _targetKeys[_InspectTarget.fonts],
        highlighted: _focusedTarget == _InspectTarget.fonts,
        title: l10n.settingsAppearanceFontsSection,
        icon: Icons.text_fields_outlined,
        children: <Widget>[
          _FontSlotSection(snapshot: snapshot, controller: themeController),
        ],
      ),
      SatinSectionCard(
        cardKey: _targetKeys[_InspectTarget.scale],
        highlighted: _focusedTarget == _InspectTarget.scale,
        title: l10n.settingsAppearanceTextSection,
        icon: Icons.tune_outlined,
        children: <Widget>[
          Container(
            decoration: BoxDecoration(
              color: satin.trackFill,
              borderRadius: BorderRadius.circular(11),
              border: Border.all(color: satin.trackBorder, width: 0.85),
            ),
            child: ClipRRect(
              borderRadius: BorderRadius.circular(10.2),
              child: Column(
                mainAxisSize: MainAxisSize.min,
                crossAxisAlignment: CrossAxisAlignment.stretch,
                children: <Widget>[
                  SizedBox(
                    height: 40,
                    child: SatinScrubCapsule(
                      icon: Icons.format_size_outlined,
                      label: l10n.settingsAppearanceFontScale,
                      valueText: '${(fontScale * 100).round()}%',
                      semanticStep: 0.05,
                      semanticValueFormatter: (value) =>
                          '${(value * 100).round()}%',
                      value: fontScale,
                      min: 0.85,
                      max: 1.3,
                      tickCount: 9,
                      isActiveValue: (fontScale - 1.0).abs() > 0.015,
                      onChanged: (value) {
                        final snapped = (value * 20).round() / 20.0;
                        themeController.previewThemeSettings(
                          fontScale: snapped.clamp(0.85, 1.3),
                        );
                      },
                      onChangeEnd: (value) {
                        final snapped = (value * 20).round() / 20.0;
                        unawaited(
                          themeController.saveThemeSettings(
                            fontScale: snapped.clamp(0.85, 1.3),
                          ),
                        );
                      },
                    ),
                  ),
                  Container(height: 0.8, color: satin.trackBorder),
                  SizedBox(
                    height: 40,
                    child: SatinScrubCapsule(
                      icon: Icons.zoom_in_outlined,
                      label: l10n.settingsAppearanceInterfaceScale,
                      valueText: '${(applicationZoom.zoom * 100).round()}%',
                      semanticStep: 1,
                      semanticValueFormatter: (value) =>
                          '${(ApplicationZoom.levels[value.round().clamp(0, ApplicationZoom.levels.length - 1)] * 100).round()}%',
                      value: zoomIndex.toDouble(),
                      min: 0,
                      max: (ApplicationZoom.levels.length - 1).toDouble(),
                      tickCount: ApplicationZoom.levels.length - 1,
                      isActiveValue: (applicationZoom.zoom - 1.0).abs() > 0.01,
                      onChanged: (value) {
                        applicationZoom.onZoomChanged(
                          ApplicationZoom.levels[value.round().clamp(
                            0,
                            ApplicationZoom.levels.length - 1,
                          )],
                        );
                      },
                      onChangeEnd: (value) {
                        applicationZoom.onZoomChanged(
                          ApplicationZoom.levels[value.round().clamp(
                            0,
                            ApplicationZoom.levels.length - 1,
                          )],
                        );
                      },
                    ),
                  ),
                ],
              ),
            ),
          ),
          const SizedBox(height: 8),
          Row(
            children: <Widget>[
              Icon(
                Icons.info_outline_rounded,
                size: 13,
                color: scheme.onSurfaceVariant.withValues(alpha: 0.8),
              ),
              const SizedBox(width: 5),
              Expanded(
                child: Text(
                  context.l10n.uiAppearanceSettingsPanelChild3,
                  style: theme.textTheme.labelSmall?.copyWith(
                    fontSize: 11,
                    color: scheme.onSurfaceVariant.withValues(alpha: 0.84),
                  ),
                ),
              ),
            ],
          ),
        ],
      ),
    ];
  }

  List<Widget> _buildInteractionTab(
    BuildContext context,
    AppLocalizations l10n,
    OperitThemeController themeController,
    ThemePreferenceSnapshot snapshot,
  ) {
    final userImageActive =
        snapshot.bubbleUserUseImage &&
        snapshot.bubbleUserImageUri != null &&
        snapshot.bubbleUserImageUri!.isNotEmpty;
    final aiImageActive =
        snapshot.bubbleAiUseImage &&
        snapshot.bubbleAiImageUri != null &&
        snapshot.bubbleAiImageUri!.isNotEmpty;

    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    final satin = ThemeSatinPalette.of(theme);
    final msgColorPreset = _editingMessageColors
        ? _MessageColorPreset.custom
        : _messageColorPresetFromSnapshot(snapshot);
    const defaults = ThemePreferenceDefaults.snapshot;

    final avatars = ChatAvatarScope.of(context);

    /// Shows the base diameter and its effective size when a frame is active.
    String avatarLabel(double base, double effective) => base == effective
        ? '${base.round()} dp'
        : '${base.round()} → ${effective.round()} dp';

    /// Builds one live, independently resettable layout adjustment.
    Widget layoutSlider({
      required IconData icon,
      required String label,
      required String detail,
      required double value,
      required double defaultValue,
      required double min,
      required double max,
      required double step,
      required String Function(double) format,
      required ValueChanged<double> preview,
      required Future<void> Function(double) save,
    }) {
      final current = value.clamp(min, max);
      double snap(double next) =>
          ((next / step).round() * step).clamp(min, max);
      return SizedBox(
        height: 38,
        child: Row(
          children: [
            Expanded(
              child: Tooltip(
                message: detail,
                child: SatinScrubCapsule(
                  icon: icon,
                  label: label,
                  valueText: format(current),
                  semanticStep: step,
                  semanticValueFormatter: format,
                  value: current,
                  min: min,
                  max: max,
                  tickCount: 8,
                  isActiveValue: (current - defaultValue).abs() > 0.001,
                  onChanged: (next) => preview(snap(next)),
                  onChangeEnd: (next) => unawaited(save(snap(next))),
                ),
              ),
            ),
            IconButton(
              tooltip: l10n.settingsAppearanceResetLayoutValue,
              icon: const Icon(Icons.restart_alt, size: 15),
              visualDensity: VisualDensity.compact,
              onPressed: (current - defaultValue).abs() <= 0.001
                  ? null
                  : () {
                      preview(defaultValue);
                      unawaited(save(defaultValue));
                    },
            ),
          ],
        ),
      );
    }

    return <Widget>[
      SatinSectionCard(
        cardKey: _targetKeys[_InspectTarget.bubbleStyle],
        highlighted: _focusedTarget == _InspectTarget.bubbleStyle,
        title: l10n.settingsAppearanceBubbleStyleSection,
        icon: Icons.chat_bubble_outline,
        children: <Widget>[
          LayoutBuilder(
            builder: (context, constraints) {
              final userBlock = _CompactSelectorBlock(
                label: l10n.settingsAppearanceUserMessageStyle,
                child: _MessageStyleSelector(
                  compact: true,
                  showIcons: false,
                  value: snapshot.userChatStyle,
                  onChanged: (value) {
                    unawaited(
                      themeController.saveThemeSettings(userChatStyle: value),
                    );
                  },
                ),
              );
              final aiBlock = _CompactSelectorBlock(
                label: l10n.settingsAppearanceAiMessageStyle,
                child: _MessageStyleSelector(
                  compact: true,
                  showIcons: false,
                  value: snapshot.aiChatStyle,
                  onChanged: (value) {
                    unawaited(
                      themeController.saveThemeSettings(aiChatStyle: value),
                    );
                  },
                ),
              );
              if (constraints.maxWidth < 276) {
                return Column(
                  crossAxisAlignment: CrossAxisAlignment.stretch,
                  children: <Widget>[
                    userBlock,
                    const SizedBox(height: 8),
                    aiBlock,
                  ],
                );
              }
              return Row(
                children: <Widget>[
                  Expanded(child: userBlock),
                  const SizedBox(width: 8),
                  Expanded(child: aiBlock),
                ],
              );
            },
          ),
          const SizedBox(height: 10),
          Container(
            decoration: BoxDecoration(
              color: satin.trackFill,
              borderRadius: BorderRadius.circular(11),
              border: Border.all(color: satin.trackBorder, width: 0.85),
            ),
            child: ClipRRect(
              borderRadius: BorderRadius.circular(10.2),
              child: Column(
                mainAxisSize: MainAxisSize.min,
                crossAxisAlignment: CrossAxisAlignment.stretch,
                children: <Widget>[
                  Padding(
                    padding: const EdgeInsets.fromLTRB(10, 6, 6, 6),
                    child: Row(
                      children: <Widget>[
                        Expanded(
                          child: Row(
                            children: <Widget>[
                              Icon(
                                Icons.view_agenda_outlined,
                                size: 13.5,
                                color: scheme.onSurfaceVariant,
                              ),
                              const SizedBox(width: 6),
                              Expanded(
                                child: Text(
                                  l10n.settingsAppearanceMessageDensity,
                                  maxLines: 1,
                                  overflow: TextOverflow.ellipsis,
                                  style: theme.textTheme.labelSmall?.copyWith(
                                    fontSize: 11.5,
                                    fontWeight: OperitFontWeight.medium,
                                    color: scheme.onSurface.withValues(
                                      alpha: 0.88,
                                    ),
                                  ),
                                ),
                              ),
                            ],
                          ),
                        ),
                        const SizedBox(width: 8),
                        Expanded(
                          child: _MessageDensitySelector(
                            compact: true,
                            value: _densityFromSnapshot(snapshot),
                            onChanged: (value) {
                              final padding = value == _MessageDensity.compact
                                  ? 8.0
                                  : 12.0;
                              unawaited(
                                themeController.saveThemeSettings(
                                  bubbleUserContentPaddingLeft: padding,
                                  bubbleUserContentPaddingRight: padding,
                                  bubbleAiContentPaddingLeft: padding,
                                  bubbleAiContentPaddingRight: padding,
                                ),
                              );
                            },
                          ),
                        ),
                      ],
                    ),
                  ),
                  Container(height: 0.8, color: satin.trackBorder),
                  layoutSlider(
                    icon: Icons.space_bar_outlined,
                    label: l10n.settingsAppearanceChatHorizontalPadding,
                    detail: l10n.settingsAppearanceChatHorizontalPaddingDetail,
                    value: snapshot.chatContentHorizontalPadding,
                    defaultValue: defaults.chatContentHorizontalPadding,
                    min: 0,
                    max: 32,
                    step: 1,
                    format: (value) => value == 0
                        ? l10n.settingsAppearanceChatHorizontalPaddingEdge
                        : '${value.round()} dp',
                    preview: (value) => themeController.previewThemeSettings(
                      chatContentHorizontalPadding: value,
                    ),
                    save: (value) => themeController.saveThemeSettings(
                      chatContentHorizontalPadding: value,
                    ),
                  ),
                  Container(height: 0.8, color: satin.trackBorder),
                  layoutSlider(
                    icon: Icons.format_line_spacing,
                    label: l10n.settingsAppearanceAiMarkdownLineHeight,
                    detail: l10n.settingsAppearanceAiMarkdownLineHeightDetail,
                    value: snapshot.aiMarkdownLineHeight,
                    defaultValue: defaults.aiMarkdownLineHeight,
                    min: 1,
                    max: 2.5,
                    step: 0.1,
                    format: (value) => '${value.toStringAsFixed(1)}×',
                    preview: (value) => themeController.previewThemeSettings(
                      aiMarkdownLineHeight: value,
                    ),
                    save: (value) => themeController.saveThemeSettings(
                      aiMarkdownLineHeight: value,
                    ),
                  ),
                  Container(height: 0.8, color: satin.trackBorder),
                  layoutSlider(
                    icon: Icons.format_size,
                    label: l10n.settingsAppearanceAiMarkdownLetterSpacing,
                    detail:
                        l10n.settingsAppearanceAiMarkdownLetterSpacingDetail,
                    value: snapshot.aiMarkdownLetterSpacing,
                    defaultValue: defaults.aiMarkdownLetterSpacing,
                    min: -0.5,
                    max: 2,
                    step: 0.05,
                    format: (value) => '${value.toStringAsFixed(2)} sp',
                    preview: (value) => themeController.previewThemeSettings(
                      aiMarkdownLetterSpacing: value,
                    ),
                    save: (value) => themeController.saveThemeSettings(
                      aiMarkdownLetterSpacing: value,
                    ),
                  ),
                  Container(height: 0.8, color: satin.trackBorder),
                  layoutSlider(
                    icon: Icons.tune_outlined,
                    label: l10n.settingsAppearanceChatSettingsRightMargin,
                    detail:
                        l10n.settingsAppearanceChatSettingsRightMarginDetail,
                    value: snapshot.chatSettingsButtonRightMargin,
                    defaultValue: defaults.chatSettingsButtonRightMargin,
                    min: 0,
                    max: 24,
                    step: 1,
                    format: (value) => '${value.round()} dp',
                    preview: (value) => themeController.previewThemeSettings(
                      chatSettingsButtonRightMargin: value,
                    ),
                    save: (value) => themeController.saveThemeSettings(
                      chatSettingsButtonRightMargin: value,
                    ),
                  ),
                ],
              ),
            ),
          ),
          const SizedBox(height: 10),
          _SatinToggleGrid(
            children: <Widget>[
              _SatinToggleChip(
                fullWidth: true,
                icon: Icons.aspect_ratio_outlined,
                label: context.l10n.uiAppearanceSettingsPanelLabel,
                tooltip: l10n.settingsAppearanceWideLayout,
                value: snapshot.bubbleWideLayoutEnabled,
                onChanged: (value) {
                  unawaited(
                    themeController.saveThemeSettings(
                      bubbleWideLayoutEnabled: value,
                    ),
                  );
                },
              ),
              _SatinToggleChip(
                fullWidth: true,
                icon: Icons.rounded_corner_outlined,
                label: context.l10n.uiAppearanceSettingsPanelLabel2,
                tooltip: l10n.settingsAppearanceRoundedMessages,
                value:
                    snapshot.bubbleUserRoundedCornersEnabled &&
                    snapshot.bubbleAiRoundedCornersEnabled,
                onChanged: (value) {
                  unawaited(
                    themeController.saveThemeSettings(
                      bubbleUserRoundedCornersEnabled: value,
                      bubbleAiRoundedCornersEnabled: value,
                    ),
                  );
                },
              ),
              _SatinToggleChip(
                fullWidth: true,
                icon: Icons.account_circle_outlined,
                label: context.l10n.uiAppearanceSettingsPanelLabel3,
                tooltip: l10n.settingsAppearanceShowAvatars,
                value: snapshot.bubbleShowAvatar,
                onChanged: (value) {
                  unawaited(
                    themeController.saveThemeSettings(bubbleShowAvatar: value),
                  );
                },
              ),
            ],
          ),
          AnimatedSize(
            duration: const Duration(milliseconds: 200),
            curve: Curves.easeOutCubic,
            alignment: Alignment.topCenter,
            child: snapshot.bubbleShowAvatar
                ? Padding(
                    padding: const EdgeInsets.only(top: 8),
                    child: Container(
                      padding: const EdgeInsets.fromLTRB(10, 5, 5, 5),
                      decoration: BoxDecoration(
                        color: satin.trackFill,
                        borderRadius: BorderRadius.circular(10),
                        border: Border.all(
                          color: satin.trackBorder,
                          width: 0.8,
                        ),
                      ),
                      child: Column(
                        mainAxisSize: MainAxisSize.min,
                        children: <Widget>[
                          Row(
                            children: <Widget>[
                              Icon(
                                Icons.face_retouching_natural_outlined,
                                size: 14,
                                color: scheme.onSurfaceVariant,
                              ),
                              const SizedBox(width: 6),
                              Text(
                                l10n.settingsAppearanceAvatarSection,
                                style: theme.textTheme.labelSmall?.copyWith(
                                  fontSize: 11.5,
                                  fontWeight: OperitFontWeight.medium,
                                  color: scheme.onSurfaceVariant,
                                ),
                              ),
                              const SizedBox(width: 10),
                              Expanded(
                                child: _AvatarShapeSelector(
                                  compact: true,
                                  value: _avatarShapeFromSnapshot(
                                    snapshot.avatarShape,
                                  ),
                                  onChanged: (value) {
                                    unawaited(
                                      themeController.saveThemeSettings(
                                        avatarShape: _avatarShapeValue(value),
                                      ),
                                    );
                                  },
                                ),
                              ),
                            ],
                          ),
                          const SizedBox(height: 4),
                          layoutSlider(
                            icon: Icons.person_outline,
                            label: l10n.settingsAppearanceUserAvatarSize,
                            detail: l10n.settingsAppearanceAvatarSizeDetail,
                            value: snapshot.userAvatarSize,
                            defaultValue: defaults.userAvatarSize,
                            min: 24,
                            max: 64,
                            step: 1,
                            format: (value) => avatarLabel(value, avatars.userSize(value)),
                            preview: (value) => themeController
                                .previewThemeSettings(userAvatarSize: value),
                            save: (value) => themeController
                                .saveThemeSettings(userAvatarSize: value),
                          ),
                          Container(height: 0.8, color: satin.trackBorder),
                          layoutSlider(
                            icon: Icons.smart_toy_outlined,
                            label: l10n.settingsAppearanceAiAvatarSize,
                            detail: l10n.settingsAppearanceAvatarSizeDetail,
                            value: snapshot.aiAvatarSize,
                            defaultValue: defaults.aiAvatarSize,
                            min: 24,
                            max: 64,
                            step: 1,
                            format: (value) => avatarLabel(
                              value,
                              avatars.aiSize(value, avatars.previewAiAvatarUri),
                            ),
                            preview: (value) => themeController
                                .previewThemeSettings(aiAvatarSize: value),
                            save: (value) => themeController
                                .saveThemeSettings(aiAvatarSize: value),
                          ),
                        ],
                      ),
                    ),
                  )
                : const SizedBox(width: double.infinity, height: 0),
          ),
        ],
      ),
      SatinSectionCard(
        cardKey: _targetKeys[_InspectTarget.msgColor],
        highlighted: _focusedTarget == _InspectTarget.msgColor,
        title: l10n.settingsAppearanceMessageColors,
        icon: Icons.format_color_fill_outlined,
        children: <Widget>[
          _MessageColorPresetSelector(
            value: msgColorPreset,
            customPrimaryColor: snapshot.bubbleUserBubbleColor != null
                ? Color(snapshot.bubbleUserBubbleColor!)
                : null,
            customSecondaryColor: snapshot.bubbleAiBubbleColor != null
                ? Color(snapshot.bubbleAiBubbleColor!)
                : null,
            onChanged: (value) {
              setState(() => _editingMessageColors = false);
              unawaited(_applyMessageColorPreset(themeController, value));
            },
            onCustomTap: () => setState(() => _editingMessageColors = true),
          ),
          AnimatedSize(
            duration: const Duration(milliseconds: 220),
            curve: Curves.easeOutCubic,
            alignment: Alignment.topCenter,
            child: msgColorPreset == _MessageColorPreset.custom
                ? Padding(
                    padding: const EdgeInsets.only(top: 10),
                    child: _InlineMessageColorDrawer(
                      snapshot: snapshot,
                      themeController: themeController,
                    ),
                  )
                : const SizedBox(width: double.infinity, height: 0),
          ),
          const SizedBox(height: 12),
          _SubGroupLabel(l10n.settingsAppearanceBubbleImageSection),
          const SizedBox(height: 6),
          AnimatedSize(
            duration: const Duration(milliseconds: 220),
            curve: Curves.easeOutCubic,
            alignment: Alignment.topCenter,
            child: !userImageActive && !aiImageActive
                ? Row(
                    children: <Widget>[
                      Expanded(
                        child: _BackgroundMediaPickTile(
                          height: 66,
                          icon: Icons.person_outline,
                          label: context.l10n.settingsAppearanceUserBubbleColor,
                          caption:
                              context.l10n.uiAppearanceSettingsPanelCaption,
                          onTap: () {
                            unawaited(
                              _pickBubbleImage(
                                context,
                                themeController,
                                isUser: true,
                              ),
                            );
                          },
                        ),
                      ),
                      const SizedBox(width: 8),
                      Expanded(
                        child: _BackgroundMediaPickTile(
                          height: 66,
                          icon: Icons.smart_toy_outlined,
                          label: context.l10n.settingsAppearanceAiBubbleColor,
                          caption:
                              context.l10n.uiAppearanceSettingsPanelCaption2,
                          onTap: () {
                            unawaited(
                              _pickBubbleImage(
                                context,
                                themeController,
                                isUser: false,
                              ),
                            );
                          },
                        ),
                      ),
                    ],
                  )
                : Column(
                    mainAxisSize: MainAxisSize.min,
                    children: <Widget>[
                      _BubbleImageSatinCard(
                        icon: Icons.person_outline,
                        title: l10n.settingsAppearanceUserBubbleImage,
                        active: userImageActive,
                        imageUri: snapshot.bubbleUserImageUri,
                        fileName: _fileNameOrNoneLabel(
                          l10n,
                          snapshot.bubbleUserImageUri,
                          snapshot.bubbleUserUseImage,
                        ),
                        chooseLabel:
                            l10n.settingsAppearanceChooseUserBubbleImage,
                        adjustLabel:
                            l10n.settingsAppearanceBubbleImageAdjustUser,
                        clearTooltip:
                            l10n.settingsAppearanceClearUserBubbleImage,
                        renderMode: snapshot.bubbleUserImageRenderMode,
                        onPick: () {
                          unawaited(
                            _pickBubbleImage(
                              context,
                              themeController,
                              isUser: true,
                            ),
                          );
                        },
                        onAdjust: () {
                          unawaited(
                            _showBubbleImageAdjustDialog(
                              context,
                              themeController,
                              snapshot,
                              isUser: true,
                            ),
                          );
                        },
                        onClear: () {
                          unawaited(
                            themeController.saveThemeSettings(
                              bubbleUserUseImage: false,
                              bubbleUserImageUri: '',
                            ),
                          );
                        },
                        onRenderModeChanged: (value) {
                          unawaited(
                            themeController.saveThemeSettings(
                              bubbleUserImageRenderMode: value,
                            ),
                          );
                        },
                      ),
                      const SizedBox(height: 8),
                      _BubbleImageSatinCard(
                        icon: Icons.smart_toy_outlined,
                        title: l10n.settingsAppearanceAiBubbleImage,
                        active: aiImageActive,
                        imageUri: snapshot.bubbleAiImageUri,
                        fileName: _fileNameOrNoneLabel(
                          l10n,
                          snapshot.bubbleAiImageUri,
                          snapshot.bubbleAiUseImage,
                        ),
                        chooseLabel: l10n.settingsAppearanceChooseAiBubbleImage,
                        adjustLabel: l10n.settingsAppearanceBubbleImageAdjustAi,
                        clearTooltip: l10n.settingsAppearanceClearAiBubbleImage,
                        renderMode: snapshot.bubbleAiImageRenderMode,
                        onPick: () {
                          unawaited(
                            _pickBubbleImage(
                              context,
                              themeController,
                              isUser: false,
                            ),
                          );
                        },
                        onAdjust: () {
                          unawaited(
                            _showBubbleImageAdjustDialog(
                              context,
                              themeController,
                              snapshot,
                              isUser: false,
                            ),
                          );
                        },
                        onClear: () {
                          unawaited(
                            themeController.saveThemeSettings(
                              bubbleAiUseImage: false,
                              bubbleAiImageUri: '',
                            ),
                          );
                        },
                        onRenderModeChanged: (value) {
                          unawaited(
                            themeController.saveThemeSettings(
                              bubbleAiImageRenderMode: value,
                            ),
                          );
                        },
                      ),
                    ],
                  ),
          ),
        ],
      ),
      SatinSectionCard(
        cardKey: _targetKeys[_InspectTarget.input],
        highlighted: _focusedTarget == _InspectTarget.input,
        title: l10n.settingsAppearanceInputSection,
        icon: Icons.keyboard_outlined,
        children: <Widget>[
          _CompactSelectorBlock(
            label: l10n.settingsAppearanceInputStyle,
            child: _InputStyleSelector(
              value: _inputStyleValue(snapshot.inputStyle),
              onChanged: (value) {
                unawaited(themeController.saveThemeSettings(inputStyle: value));
              },
            ),
          ),
          const SizedBox(height: 8),
          SatinSwitchTile(
            icon: Icons.vertical_align_bottom_outlined,
            title: l10n.settingsAppearanceInputFloating,
            value: snapshot.chatInputFloating,
            onChanged: (value) {
              unawaited(
                themeController.saveThemeSettings(chatInputFloating: value),
              );
            },
          ),
          const SizedBox(height: 12),
          _SubGroupLabel(l10n.settingsAppearanceInteractionStatusSection),
          const SizedBox(height: 6),
          _SatinToggleGrid(
            maxColumns: 2,
            children: <Widget>[
              _SatinToggleChip(
                fullWidth: true,
                icon: Icons.psychology_outlined,
                label: context.l10n.thinkingProcess,
                tooltip: l10n.settingsAppearanceShowThinkingProcess,
                value: snapshot.showThinkingProcess,
                onChanged: (value) {
                  unawaited(
                    themeController.saveThemeSettings(
                      showThinkingProcess: value,
                    ),
                  );
                },
              ),
            ],
          ),
          const SizedBox(height: 10),
          _SubGroupLabel(context.l10n.uiAppearanceSettingsPanelChildren),
          const SizedBox(height: 6),
          _SatinToggleGrid(
            maxColumns: 2,
            children: <Widget>[
              _SatinToggleChip(
                fullWidth: true,
                icon: Icons.badge_outlined,
                label: context.l10n.uiAppearanceSettingsPanelLabel5,
                tooltip: l10n.settingsAppearanceShowRoleName,
                value: snapshot.showRoleName,
                onChanged: (value) {
                  unawaited(
                    themeController.saveThemeSettings(showRoleName: value),
                  );
                },
              ),
              _SatinToggleChip(
                fullWidth: true,
                icon: Icons.person_outline,
                label: context.l10n.uiAppearanceSettingsPanelLabel6,
                tooltip: l10n.settingsAppearanceShowUserName,
                value: snapshot.showUserName,
                onChanged: (value) {
                  unawaited(
                    themeController.saveThemeSettings(showUserName: value),
                  );
                },
              ),
              _SatinToggleChip(
                fullWidth: true,
                icon: Icons.memory_outlined,
                label: context.l10n.uiAppearanceSettingsPanelLabel7,
                tooltip: l10n.settingsAppearanceShowModelName,
                value: snapshot.showModelName,
                onChanged: (value) {
                  unawaited(
                    themeController.saveThemeSettings(showModelName: value),
                  );
                },
              ),
              _SatinToggleChip(
                fullWidth: true,
                icon: Icons.cloud_outlined,
                label: context.l10n.settingsModelProviderCategoryVendor,
                tooltip: l10n.settingsAppearanceShowModelProvider,
                value: snapshot.showModelProvider,
                onChanged: (value) {
                  unawaited(
                    themeController.saveThemeSettings(showModelProvider: value),
                  );
                },
              ),
            ],
          ),
          const SizedBox(height: 10),
          _SubGroupLabel(context.l10n.uiAppearanceSettingsPanelChildren2),
          const SizedBox(height: 6),
          _SatinToggleGrid(
            children: <Widget>[
              _SatinToggleChip(
                fullWidth: true,
                icon: Icons.data_usage_outlined,
                label: context.l10n.settingsUsageHeatmapMetricTokens,
                tooltip: l10n.settingsAppearanceShowMessageTokenStats,
                value: snapshot.showMessageTokenStats,
                onChanged: (value) {
                  unawaited(
                    themeController.saveThemeSettings(
                      showMessageTokenStats: value,
                    ),
                  );
                },
              ),
              _SatinToggleChip(
                fullWidth: true,
                icon: Icons.timer_outlined,
                label: context.l10n.uiAppearanceSettingsPanelLabel8,
                tooltip: l10n.settingsAppearanceShowMessageTimingStats,
                value: snapshot.showMessageTimingStats,
                onChanged: (value) {
                  unawaited(
                    themeController.saveThemeSettings(
                      showMessageTimingStats: value,
                    ),
                  );
                },
              ),
              _SatinToggleChip(
                fullWidth: true,
                icon: Icons.schedule_outlined,
                label: context.l10n.uiAppearanceSettingsPanelLabel9,
                tooltip: l10n.settingsAppearanceShowMessageTimestamp,
                value: snapshot.showMessageTimestamp,
                onChanged: (value) {
                  unawaited(
                    themeController.saveThemeSettings(
                      showMessageTimestamp: value,
                    ),
                  );
                },
              ),
            ],
          ),
        ],
      ),
    ];
  }
}

class _AppearanceInspectorList extends StatelessWidget {
  const _AppearanceInspectorList({
    required this.storageId,
    required this.children,
  });

  final String storageId;
  final List<Widget> children;

  @override
  Widget build(BuildContext context) {
    return ListView(
      key: PageStorageKey<String>('appearance-settings-list:$storageId'),
      padding: const EdgeInsets.fromLTRB(12, 12, 12, 24),
      children: children,
    );
  }
}

class _AppearanceHeaderBar extends StatelessWidget {
  const _AppearanceHeaderBar({
    required this.themeName,
    required this.onBack,
    required this.onOpenStudio,
    required this.onReset,
  });

  final String themeName;
  final VoidCallback onBack;
  final VoidCallback onOpenStudio;
  final VoidCallback onReset;

  @override
  Widget build(BuildContext context) {
    final l10n = context.l10n;
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    final isDark = theme.brightness == Brightness.dark;

    final topPadding = MediaQuery.paddingOf(context).top;
    final snapshot = OperitTheme.of(context).themePreferenceSnapshot;
    final surfaceStyle = snapshot.surfaceStyleFor(ThemeSurfaceRegion.topBar);
    final hairline = scheme.outlineVariant.withValues(
      alpha: isDark ? 0.24 : 0.36,
    );

    return LayoutBuilder(
      builder: (context, constraints) {
        final wide = constraints.maxWidth >= 760;
        final showAutoSave = constraints.maxWidth >= 460;

        return Column(
          mainAxisSize: MainAxisSize.min,
          children: <Widget>[
            ThemeTopBarChrome(
              key: const ValueKey('appearance-editor-topbar'),
              navigationIcon: Icons.arrow_back,
              navigationTooltip: MaterialLocalizations.of(
                context,
              ).backButtonTooltip,
              onNavigationPressed: onBack,
              topPadding: topPadding,
              contentColor: scheme.surface,
              contentForeground: scheme.onSurface,
              surfaceStyle: surfaceStyle,
              title: Row(
                mainAxisSize: MainAxisSize.min,
                children: <Widget>[
                  Flexible(
                    child: Text(
                      themeName,
                      maxLines: 1,
                      overflow: TextOverflow.ellipsis,
                      style: theme.textTheme.titleSmall?.copyWith(
                        color: scheme.onSurface,
                        fontWeight: OperitFontWeight.bold,
                      ),
                    ),
                  ),
                  if (showAutoSave) ...<Widget>[
                    const SizedBox(width: 8),
                    SettingsInfoBadge(
                      label: context.l10n.uiAppearanceSettingsPanelLabel10,
                    ),
                  ],
                ],
              ),
              actions: <Widget>[
                if (wide) ...<Widget>[
                  _EditorHeaderActionButton(
                    key: const ValueKey('appearance-open-web-studio'),
                    icon: Icons.open_in_new_rounded,
                    label: context.l10n.uiAppearanceSettingsPanelLabel11,
                    tooltip: 'https://web.operit.app/theme/',
                    accent: true,
                    onTap: onOpenStudio,
                  ),
                  const SizedBox(width: 8),
                ],
                _EditorHeaderActionButton(
                  key: const ValueKey('appearance-reset-theme'),
                  icon: Icons.restart_alt_rounded,
                  label: wide ? context.l10n.marketFilterReset : null,
                  tooltip: l10n.settingsAppearanceResetTheme,
                  onTap: onReset,
                ),
                const SizedBox(width: 14),
              ],
            ),
            Divider(height: 1, thickness: 1, color: hairline),
          ],
        );
      },
    );
  }
}

class _AppearanceCategoryTrack extends StatelessWidget {
  const _AppearanceCategoryTrack({super.key, required this.controller});

  final TabController controller;

  @override
  Widget build(BuildContext context) {
    final l10n = context.l10n;
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    final isDark = theme.brightness == Brightness.dark;
    final animation = controller.animation ?? kAlwaysDismissedAnimation;

    return SizedBox(
      height: 42,
      child: LayoutBuilder(
        builder: (context, constraints) {
          final count = _appearanceSettingsTabs.length;
          final slotWidth = count > 0 ? constraints.maxWidth / count : 0.0;
          return AnimatedBuilder(
            animation: Listenable.merge(<Listenable>[controller, animation]),
            builder: (context, _) {
              final rawPosition = controller.animation != null
                  ? controller.animation!.value
                  : controller.index.toDouble();
              final clampedPosition = rawPosition.clamp(
                0.0,
                (count - 1).toDouble(),
              );
              return Stack(
                children: <Widget>[
                  Positioned.fill(
                    child: IgnorePointer(
                      child: CustomPaint(
                        painter: _CategoryTrackSpotlightPainter(
                          activePosition: clampedPosition,
                          tabCount: count,
                          accentColor: scheme.primary,
                          isDark: isDark,
                        ),
                      ),
                    ),
                  ),
                  Row(
                    crossAxisAlignment: CrossAxisAlignment.stretch,
                    children: <Widget>[
                      for (var i = 0; i < count; i++)
                        SizedBox(
                          width: slotWidth,
                          child: _AppearanceCategorySegment(
                            key: ValueKey(
                              'appearance-editor-tab:${_appearanceSettingsTabs[i].name}',
                            ),
                            label: _appearanceSettingsTabLabel(
                              context,
                              l10n,
                              _appearanceSettingsTabs[i],
                            ),
                            selected: controller.index == i,
                            scheme: scheme,
                            isDark: isDark,
                            onTap: () => controller.animateTo(
                              i,
                              duration: const Duration(milliseconds: 240),
                              curve: Curves.easeOutCubic,
                            ),
                          ),
                        ),
                    ],
                  ),
                ],
              );
            },
          );
        },
      ),
    );
  }
}

class _CategoryTrackSpotlightPainter extends CustomPainter {
  const _CategoryTrackSpotlightPainter({
    required this.activePosition,
    required this.tabCount,
    required this.accentColor,
    required this.isDark,
  });

  final double activePosition;
  final int tabCount;
  final Color accentColor;
  final bool isDark;

  @override
  void paint(Canvas canvas, Size size) {
    if (tabCount <= 0 || size.width <= 0 || size.height <= 0) return;
    final slotWidth = size.width / tabCount;
    final centerX = (activePosition + 0.5) * slotWidth;
    final pillWidth = (slotWidth - 8).clamp(24.0, slotWidth);
    final pillRect = RRect.fromRectAndRadius(
      Rect.fromCenter(
        center: Offset(centerX, size.height * 0.46),
        width: pillWidth,
        height: size.height - 12,
      ),
      const Radius.circular(8),
    );

    final glowPaint = Paint()
      ..color = accentColor.withValues(alpha: isDark ? 0.12 : 0.08)
      ..style = PaintingStyle.fill;
    canvas.drawRRect(pillRect, glowPaint);

    final borderPaint = Paint()
      ..color = accentColor.withValues(alpha: isDark ? 0.24 : 0.20)
      ..style = PaintingStyle.stroke
      ..strokeWidth = 0.85;
    canvas.drawRRect(pillRect, borderPaint);

    final indicatorWidth = (slotWidth * 0.42).clamp(18.0, 34.0);
    final indicatorRect = RRect.fromRectAndRadius(
      Rect.fromCenter(
        center: Offset(centerX, size.height - 2.2),
        width: indicatorWidth,
        height: 2.4,
      ),
      const Radius.circular(999),
    );
    final indicatorPaint = Paint()
      ..shader = ui.Gradient.linear(
        Offset(centerX - indicatorWidth / 2, 0),
        Offset(centerX + indicatorWidth / 2, 0),
        <Color>[
          accentColor.withValues(alpha: 0.72),
          accentColor,
          accentColor.withValues(alpha: 0.72),
        ],
        const <double>[0.0, 0.5, 1.0],
      );
    canvas.drawRRect(indicatorRect, indicatorPaint);
  }

  @override
  bool shouldRepaint(covariant _CategoryTrackSpotlightPainter oldDelegate) {
    return oldDelegate.activePosition != activePosition ||
        oldDelegate.tabCount != tabCount ||
        oldDelegate.accentColor != accentColor ||
        oldDelegate.isDark != isDark;
  }
}

class _AppearanceCategorySegment extends StatefulWidget {
  const _AppearanceCategorySegment({
    super.key,
    required this.label,
    required this.selected,
    required this.scheme,
    required this.isDark,
    required this.onTap,
  });

  final String label;
  final bool selected;
  final ColorScheme scheme;
  final bool isDark;
  final VoidCallback onTap;

  @override
  State<_AppearanceCategorySegment> createState() =>
      _AppearanceCategorySegmentState();
}

class _AppearanceCategorySegmentState
    extends State<_AppearanceCategorySegment> {
  bool _hovered = false;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final color = widget.selected
        ? (widget.isDark ? widget.scheme.onSurface : widget.scheme.primary)
        : _hovered
        ? widget.scheme.onSurface.withValues(alpha: 0.88)
        : widget.scheme.onSurfaceVariant.withValues(
            alpha: widget.isDark ? 0.78 : 0.74,
          );

    return MouseRegion(
      cursor: SystemMouseCursors.click,
      onEnter: (_) => setState(() => _hovered = true),
      onExit: (_) => setState(() => _hovered = false),
      child: GestureDetector(
        behavior: HitTestBehavior.opaque,
        onTap: widget.onTap,
        child: Center(
          child: Padding(
            padding: const EdgeInsets.fromLTRB(6, 2, 6, 5),
            child: AnimatedDefaultTextStyle(
              duration: const Duration(milliseconds: 180),
              curve: Curves.easeOutCubic,
              style:
                  theme.textTheme.labelMedium?.copyWith(
                    color: color,
                    fontWeight: widget.selected
                        ? OperitFontWeight.bold
                        : OperitFontWeight.medium,
                    fontSize: 12.2,
                    letterSpacing: widget.selected ? 0.1 : 0.0,
                  ) ??
                  TextStyle(color: color, fontSize: 12.2),
              child: Text(
                widget.label,
                maxLines: 1,
                overflow: TextOverflow.ellipsis,
                textAlign: TextAlign.center,
              ),
            ),
          ),
        ),
      ),
    );
  }
}

class _EditorHeaderActionButton extends StatelessWidget {
  const _EditorHeaderActionButton({
    super.key,
    required this.icon,
    required this.label,
    required this.tooltip,
    required this.onTap,
    this.accent = false,
  });

  final IconData icon;
  final String? label;
  final String tooltip;
  final VoidCallback onTap;
  final bool accent;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    final satin = ThemeSatinPalette.of(theme);

    return Tooltip(
      message: tooltip,
      child: Material(
        color: accent ? satin.primaryFill : satin.secondaryFill,
        shape: RoundedRectangleBorder(
          borderRadius: BorderRadius.circular(9),
          side: BorderSide(
            color: accent ? satin.primaryBorder : satin.secondaryBorder,
            width: 0.9,
          ),
        ),
        clipBehavior: Clip.antiAlias,
        child: InkWell(
          onTap: onTap,
          child: SizedBox(
            height: 32,
            child: Padding(
              padding: EdgeInsets.symmetric(horizontal: label != null ? 10 : 8),
              child: Row(
                mainAxisSize: MainAxisSize.min,
                children: <Widget>[
                  Icon(
                    icon,
                    size: 14.5,
                    color: accent ? scheme.primary : scheme.onSurfaceVariant,
                  ),
                  if (label != null) ...<Widget>[
                    const SizedBox(width: 5),
                    Text(
                      label!,
                      style: theme.textTheme.labelMedium?.copyWith(
                        color: accent
                            ? satin.primaryLabelColor
                            : scheme.onSurface,
                        fontWeight: OperitFontWeight.medium,
                        fontSize: 12,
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

class _StudioBridgeFooter extends StatefulWidget {
  const _StudioBridgeFooter({required this.onTap});

  final VoidCallback onTap;

  @override
  State<_StudioBridgeFooter> createState() => _StudioBridgeFooterState();
}

class _StudioBridgeFooterState extends State<_StudioBridgeFooter> {
  bool _hovered = false;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    final isDark = theme.brightness == Brightness.dark;
    final satin = ThemeSatinPalette.of(theme);

    return Container(
      padding: const EdgeInsets.fromLTRB(12, 8, 12, 10),
      decoration: BoxDecoration(
        color: scheme.surfaceContainerLowest.withValues(
          alpha: isDark ? 0.55 : 0.72,
        ),
        border: Border(
          top: BorderSide(
            color: scheme.outlineVariant.withValues(
              alpha: isDark ? 0.16 : 0.24,
            ),
          ),
        ),
      ),
      child: MouseRegion(
        cursor: SystemMouseCursors.click,
        onEnter: (_) => setState(() => _hovered = true),
        onExit: (_) => setState(() => _hovered = false),
        child: Material(
          color: _hovered
              ? satin.primaryFill.withValues(alpha: 0.72)
              : satin.trackFill.withValues(alpha: 0.75),
          shape: RoundedRectangleBorder(
            borderRadius: BorderRadius.circular(10),
            side: BorderSide(
              color: _hovered
                  ? satin.primaryBorder
                  : scheme.onSurface.withValues(alpha: 0.07),
              width: 0.85,
            ),
          ),
          clipBehavior: Clip.antiAlias,
          child: InkWell(
            onTap: widget.onTap,
            child: Padding(
              padding: const EdgeInsets.symmetric(horizontal: 10, vertical: 7),
              child: Row(
                children: <Widget>[
                  Container(
                    width: 20,
                    height: 20,
                    decoration: BoxDecoration(
                      color: scheme.primary.withValues(alpha: 0.14),
                      borderRadius: BorderRadius.circular(6),
                    ),
                    child: Icon(
                      Icons.auto_awesome_outlined,
                      size: 12,
                      color: scheme.primary,
                    ),
                  ),
                  const SizedBox(width: 8),
                  Expanded(
                    child: Text(
                      context.l10n.uiAppearanceSettingsPanelChild4,
                      maxLines: 1,
                      overflow: TextOverflow.ellipsis,
                      style: theme.textTheme.labelSmall?.copyWith(
                        fontSize: 11.5,
                        color: scheme.onSurface.withValues(alpha: 0.84),
                        fontWeight: OperitFontWeight.medium,
                      ),
                    ),
                  ),
                  const SizedBox(width: 6),
                  Row(
                    mainAxisSize: MainAxisSize.min,
                    children: <Widget>[
                      Text(
                        'web.operit.app/theme',
                        style: theme.textTheme.labelSmall?.copyWith(
                          fontSize: 11,
                          color: scheme.primary,
                          fontWeight: OperitFontWeight.bold,
                        ),
                      ),
                      const SizedBox(width: 3),
                      AnimatedSlide(
                        duration: const Duration(milliseconds: 160),
                        curve: Curves.easeOutCubic,
                        offset: _hovered
                            ? const Offset(0.15, -0.15)
                            : Offset.zero,
                        child: Icon(
                          Icons.north_east_rounded,
                          size: 12.5,
                          color: scheme.primary,
                        ),
                      ),
                    ],
                  ),
                ],
              ),
            ),
          ),
        ),
      ),
    );
  }
}

class _ChatAppearanceLivePreviewStage extends StatelessWidget {
  const _ChatAppearanceLivePreviewStage({
    required this.themeName,
    required this.snapshot,
    required this.phoneViewport,
    required this.brightnessOverride,
    required this.onViewportChanged,
    required this.onBrightnessChanged,
    required this.onInspect,
  });

  final String themeName;
  final ThemePreferenceSnapshot snapshot;
  final bool phoneViewport;
  final Brightness? brightnessOverride;
  final ValueChanged<bool> onViewportChanged;
  final ValueChanged<Brightness?> onBrightnessChanged;
  final void Function(_AppearanceSettingsTab tab, _InspectTarget target)
  onInspect;

  @override
  Widget build(BuildContext context) {
    final l10n = context.l10n;
    final theme = Theme.of(context);
    return LayoutBuilder(
      builder: (context, constraints) {
        final showHint = constraints.maxWidth >= 660;
        final showViewportToggle = constraints.maxWidth >= 420;
        final showBrightnessToggle = constraints.maxWidth >= 560;
        return Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: <Widget>[
            Wrap(
              spacing: 8,
              runSpacing: 8,
              crossAxisAlignment: WrapCrossAlignment.center,
              children: <Widget>[
                Container(
                  width: 7,
                  height: 7,
                  decoration: const BoxDecoration(
                    color: Color(0xFF4ADE80),
                    shape: BoxShape.circle,
                  ),
                ),
                const SizedBox(width: 7),
                Text(
                  l10n.settingsAppearanceLivePreviewTitle,
                  style: theme.textTheme.labelLarge?.copyWith(
                    fontWeight: OperitFontWeight.bold,
                  ),
                ),
                if (showHint) ...<Widget>[
                  const SizedBox(width: 8),
                  SettingsInfoBadge(
                    label: context.l10n.uiAppearanceSettingsPanelLabel12,
                  ),
                ],
                if (showBrightnessToggle) ...<Widget>[
                  ThemeShowcaseSegmentedGroup<Brightness?>(
                    value: brightnessOverride,
                    onChanged: onBrightnessChanged,
                    items: <({Brightness? value, IconData icon, String label})>[
                      (
                        value: null,
                        icon: Icons.brightness_auto_outlined,
                        label: context.l10n.uiAppearanceSettingsPanelLabel13,
                      ),
                      (
                        value: Brightness.light,
                        icon: Icons.light_mode_outlined,
                        label: l10n.settingsAppearanceThemeLight,
                      ),
                      (
                        value: Brightness.dark,
                        icon: Icons.dark_mode_outlined,
                        label: l10n.settingsAppearanceThemeDark,
                      ),
                    ],
                  ),
                  const SizedBox(width: 8),
                ],
                if (showViewportToggle)
                  ThemeShowcaseSegmentedGroup<bool>(
                    value: phoneViewport,
                    onChanged: onViewportChanged,
                    items: <({bool value, IconData icon, String label})>[
                      (
                        value: false,
                        icon: Icons.desktop_windows_outlined,
                        label: context.l10n.uiThemeLivePreviewDialogBuild,
                      ),
                      (
                        value: true,
                        icon: Icons.smartphone_outlined,
                        label: context.l10n.uiThemeLivePreviewDialogBuild2,
                      ),
                    ],
                  ),
              ],
            ),
            const SizedBox(height: 10),
            Expanded(
              child: ThemePreviewWindowFrame(
                phoneViewport: phoneViewport,
                title: themeName,
                desktopBreakpoint: 420,
                desktopSidebarWidth: 152,
                brightnessOverride: brightnessOverride,
                showRichSamples: true,
                onTapSidebar: () => onInspect(
                  _AppearanceSettingsTab.background,
                  _InspectTarget.sidebar,
                ),
                onTapTopBar: () => onInspect(
                  _AppearanceSettingsTab.theme,
                  _InspectTarget.surface,
                ),
                onTapBackground: () => onInspect(
                  _AppearanceSettingsTab.background,
                  _InspectTarget.bg,
                ),
                onTapUserMessage: () => onInspect(
                  _AppearanceSettingsTab.interaction,
                  _InspectTarget.bubbleStyle,
                ),
                onTapAiMessage: () => onInspect(
                  _AppearanceSettingsTab.interaction,
                  _InspectTarget.msgColor,
                ),
                onTapInput: () => onInspect(
                  _AppearanceSettingsTab.interaction,
                  _InspectTarget.input,
                ),
              ),
            ),
          ],
        );
      },
    );
  }
}

class _MobileLivePreviewPanel extends StatelessWidget {
  const _MobileLivePreviewPanel({
    required this.themeName,
    required this.snapshot,
    required this.maxHeight,
    required this.brightnessOverride,
    required this.showSidebarDrawer,
    required this.showSidebarToggle,
    required this.onBrightnessChanged,
    required this.onToggleSidebarDrawer,
    required this.onCollapse,
    required this.onInspect,
  });

  final String themeName;
  final ThemePreferenceSnapshot snapshot;
  final double maxHeight;
  final Brightness? brightnessOverride;
  final bool showSidebarDrawer;
  final bool showSidebarToggle;
  final ValueChanged<Brightness?> onBrightnessChanged;
  final VoidCallback onToggleSidebarDrawer;
  final VoidCallback onCollapse;
  final void Function(_AppearanceSettingsTab tab, _InspectTarget target)
  onInspect;

  @override
  Widget build(BuildContext context) {
    final l10n = context.l10n;
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;

    final useWindowFrame = maxHeight >= 220;

    return Container(
      decoration: BoxDecoration(
        color: scheme.surfaceContainerHighest.withValues(alpha: 0.28),
        borderRadius: BorderRadius.circular(14),
        border: Border.all(
          color: scheme.outlineVariant.withValues(alpha: 0.26),
        ),
      ),
      padding: const EdgeInsets.fromLTRB(10, 6, 10, 8),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: <Widget>[
          Row(
            children: <Widget>[
              Icon(Icons.preview_outlined, size: 16, color: scheme.primary),
              const SizedBox(width: 6),
              Expanded(
                child: Text(
                  l10n.settingsAppearanceLivePreviewTitle,
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                  style: theme.textTheme.labelLarge?.copyWith(
                    fontWeight: OperitFontWeight.bold,
                  ),
                ),
              ),
              if (showSidebarToggle && useWindowFrame) ...<Widget>[
                InkWell(
                  borderRadius: BorderRadius.circular(7),
                  onTap: onToggleSidebarDrawer,
                  child: Container(
                    padding: const EdgeInsets.symmetric(
                      horizontal: 8,
                      vertical: 4,
                    ),
                    decoration: BoxDecoration(
                      color: showSidebarDrawer
                          ? scheme.primaryContainer
                          : scheme.surfaceContainerHigh,
                      borderRadius: BorderRadius.circular(7),
                    ),
                    child: Text(
                      context.l10n.uiAppearanceSettingsPanelChild5,
                      style: theme.textTheme.labelSmall?.copyWith(
                        fontWeight: OperitFontWeight.medium,
                        color: showSidebarDrawer
                            ? scheme.onPrimaryContainer
                            : scheme.onSurfaceVariant,
                      ),
                    ),
                  ),
                ),
                const SizedBox(width: 4),
              ],
              IconButton(
                tooltip: context.l10n.uiAppearanceSettingsPanelTooltip,
                visualDensity: VisualDensity.compact,
                iconSize: 17,
                onPressed: () {
                  final next = switch (brightnessOverride) {
                    null => Brightness.light,
                    Brightness.light => Brightness.dark,
                    Brightness.dark => null,
                  };
                  onBrightnessChanged(next);
                },
                icon: Icon(switch (brightnessOverride) {
                  null => Icons.brightness_auto_outlined,
                  Brightness.light => Icons.light_mode_outlined,
                  Brightness.dark => Icons.dark_mode_outlined,
                }),
              ),
              IconButton(
                tooltip: l10n.settingsAppearancePreviewCollapse,
                onPressed: onCollapse,
                visualDensity: VisualDensity.compact,
                icon: const Icon(Icons.keyboard_arrow_up, size: 20),
              ),
            ],
          ),
          const SizedBox(height: 6),
          Expanded(
            child: useWindowFrame
                ? ThemePreviewWindowFrame(
                    phoneViewport: true,
                    title: themeName,
                    desktopSidebarWidth: 146,
                    brightnessOverride: brightnessOverride,
                    showRichSamples: true,
                    showSidebarDrawerOverlay: showSidebarDrawer,
                    onTapSidebar: () => onInspect(
                      _AppearanceSettingsTab.background,
                      _InspectTarget.sidebar,
                    ),
                    onTapTopBar: () => onInspect(
                      _AppearanceSettingsTab.theme,
                      _InspectTarget.surface,
                    ),
                    onTapBackground: () => onInspect(
                      _AppearanceSettingsTab.background,
                      _InspectTarget.bg,
                    ),
                    onTapUserMessage: () => onInspect(
                      _AppearanceSettingsTab.interaction,
                      _InspectTarget.bubbleStyle,
                    ),
                    onTapAiMessage: () => onInspect(
                      _AppearanceSettingsTab.interaction,
                      _InspectTarget.msgColor,
                    ),
                    onTapInput: () => onInspect(
                      _AppearanceSettingsTab.interaction,
                      _InspectTarget.input,
                    ),
                  )
                : SingleChildScrollView(
                    primary: false,
                    child: ChatAppearancePreview(
                      showInputPreview: true,
                      showRichSamples: true,
                      onTapBackground: () => onInspect(
                        _AppearanceSettingsTab.background,
                        _InspectTarget.bg,
                      ),
                      onTapUserMessage: () => onInspect(
                        _AppearanceSettingsTab.interaction,
                        _InspectTarget.bubbleStyle,
                      ),
                      onTapAiMessage: () => onInspect(
                        _AppearanceSettingsTab.interaction,
                        _InspectTarget.msgColor,
                      ),
                      onTapInput: () => onInspect(
                        _AppearanceSettingsTab.interaction,
                        _InspectTarget.input,
                      ),
                    ),
                  ),
          ),
        ],
      ),
    );
  }
}

/// Returns the localized category label for one appearance editor tab.
String _appearanceSettingsTabLabel(
  BuildContext context,
  AppLocalizations l10n,
  _AppearanceSettingsTab tab,
) {
  return switch (tab) {
    _AppearanceSettingsTab.theme => l10n.uiAppearanceSettingsPanelMessage,
    _AppearanceSettingsTab.background => l10n.uiAppearanceSettingsPanelMessage2,
    _AppearanceSettingsTab.typography => l10n.uiAppearanceSettingsPanelMessage3,
    _AppearanceSettingsTab.interaction =>
      l10n.uiAppearanceSettingsPanelMessage4,
  };
}

/// Places independent sidebar background controls beside the main background settings.
Widget _buildSidebarBackgroundSection(
  BuildContext context,
  AppLocalizations l10n,
  OperitThemeController themeController,
  ThemePreferenceSnapshot snapshot, {
  Key? cardKey,
  bool highlighted = false,
}) {
  final scheme = Theme.of(context).colorScheme;
  final color = snapshot.sidebarBackgroundColor == null
      ? scheme.surface
      : Color(snapshot.sidebarBackgroundColor!);
  final hasImage =
      snapshot.sidebarBackgroundImageUri != null &&
      snapshot.sidebarBackgroundImageUri!.isNotEmpty;
  final hasCustomColor = snapshot.sidebarBackgroundColor != null;
  Future<void> pickSidebarColor() async {
    final picked = await _showSingleColorPickerDialog(
      context,
      title: l10n.settingsAppearanceSidebarBackgroundColor,
      initialColor: color,
    );
    if (picked == null) return;
    await themeController.saveAppearanceFields(<String, Object?>{
      'sidebarBackgroundColor': picked.toARGB32(),
    });
  }

  return SatinSectionCard(
    cardKey: cardKey,
    highlighted: highlighted,
    title: l10n.settingsAppearanceSidebarBackground,
    icon: Icons.view_sidebar_outlined,
    action: hasImage
        ? SizedBox(
            height: 24,
            child: Transform.scale(
              scale: 0.74,
              alignment: AlignmentDirectional.centerEnd,
              child: Switch(
                value: snapshot.useSidebarBackgroundImage,
                materialTapTargetSize: MaterialTapTargetSize.shrinkWrap,
                onChanged: (value) {
                  unawaited(
                    themeController.saveAppearanceFields(<String, Object?>{
                      'useSidebarBackgroundImage': value,
                    }),
                  );
                },
              ),
            ),
          )
        : null,
    children: <Widget>[
      _SidebarBackgroundEditor(
        color: color,
        hasCustomColor: hasCustomColor,
        colorLabel: l10n.settingsAppearanceSidebarBackgroundColor,
        resetColorTooltip: l10n.settingsAppearanceSidebarBackgroundResetColor,
        hasImage: hasImage,
        enabled: snapshot.useSidebarBackgroundImage,
        imageUri: snapshot.sidebarBackgroundImageUri,
        fileName: _backgroundImageLabel(
          l10n,
          snapshot.sidebarBackgroundImageUri,
        ),
        chooseImageLabel: l10n.settingsAppearanceBackgroundChooseImage,
        disableTooltip: l10n.settingsAppearanceBackgroundDisable,
        opacity: snapshot.sidebarBackgroundImageOpacity.clamp(0.0, 1.0),
        opacityLabel: l10n.settingsAppearanceBackgroundOpacity,
        onPickColor: () {
          unawaited(pickSidebarColor());
        },
        onResetColor: hasCustomColor
            ? () {
                unawaited(
                  themeController.saveAppearanceFields(<String, Object?>{
                    'sidebarBackgroundColor': null,
                  }),
                );
              }
            : null,
        onPickImage: () {
          unawaited(_pickSidebarBackgroundImage(context, themeController));
        },
        onRecropImage: hasImage
            ? () {
                unawaited(
                  _recropSidebarBackgroundImage(
                    context,
                    themeController,
                    snapshot.sidebarBackgroundImageUri!,
                  ),
                );
              }
            : null,
        onClearImage: hasImage
            ? () {
                unawaited(
                  themeController.saveAppearanceFields(<String, Object?>{
                    'useSidebarBackgroundImage': false,
                    'sidebarBackgroundImageUri': null,
                  }),
                );
              }
            : null,
        onPreviewOpacity: (value) {
          themeController.previewThemeSettings(
            sidebarBackgroundImageOpacity: value,
          );
        },
        onSaveOpacity: (value) {
          final rounded = (value * 100).round() / 100.0;
          unawaited(
            themeController.saveAppearanceFields(<String, Object?>{
              'sidebarBackgroundImageOpacity': rounded,
            }),
          );
        },
      ),
    ],
  );
}

/// Imports a portrait crop into the sidebar's own image preference.
Future<void> _pickSidebarBackgroundImage(
  BuildContext context,
  OperitThemeController themeController,
) async {
  final requestStackTrace = StackTrace.current;
  try {
    final imported = await _pickCroppedThemeImage(
      context,
      aspectRatio: 2 / 5,
      outputRole: 'sidebar-background',
    );
    if (imported == null || !context.mounted) return;
    await themeController.saveAppearanceFields({
      'useSidebarBackgroundImage': true,
      'sidebarBackgroundImageUri': imported.storagePath,
    });
  } catch (error, stackTrace) {
    if (!context.mounted) return;
    _reportBackgroundImportFailure(
      context,
      ThemeAssetFailure.capture(
        reference: 'sidebar-background-image-selection',
        purpose: ThemeAssetPurpose.background,
        stage: ThemeAssetStage.importAsset,
        kind: ThemeAssetFailureKind.unknown,
        cause: error,
        originalStackTrace: stackTrace,
        requestStackTrace: requestStackTrace,
      ),
    );
  }
}

/// Re-opens the crop editor for the current sidebar background image.
Future<void> _recropSidebarBackgroundImage(
  BuildContext context,
  OperitThemeController themeController,
  String storagePath,
) async {
  final requestStackTrace = StackTrace.current;
  try {
    final imported = await _recropThemeImageAsset(
      context,
      storagePath: storagePath,
      aspectRatio: 2 / 5,
      outputRole: 'sidebar-background',
    );
    if (imported == null || !context.mounted) return;
    await themeController.saveAppearanceFields(<String, Object?>{
      'useSidebarBackgroundImage': true,
      'sidebarBackgroundImageUri': imported.storagePath,
    });
  } catch (error, stackTrace) {
    if (!context.mounted) return;
    _reportBackgroundImportFailure(
      context,
      ThemeAssetFailure.capture(
        reference: storagePath,
        purpose: ThemeAssetPurpose.background,
        stage: ThemeAssetStage.importAsset,
        kind: ThemeAssetFailureKind.unknown,
        cause: error,
        originalStackTrace: stackTrace,
        requestStackTrace: requestStackTrace,
      ),
    );
  }
}

/// Crops, imports, and saves a selected image as the active background asset.
Future<void> _pickBackgroundImage(
  BuildContext context,
  OperitThemeController themeController,
) async {
  final screenSize = MediaQuery.sizeOf(context);
  final requestStackTrace = StackTrace.current;
  try {
    final imported = await _pickCroppedThemeImage(
      context,
      aspectRatio: screenSize.width / screenSize.height,
      outputRole: 'background',
    );
    if (imported == null || !context.mounted) return;
    await themeController.saveThemeSettings(
      useBackgroundImage: true,
      backgroundImageUri: imported.storagePath,
      backgroundMediaType: UserPreferencesManager.MEDIA_TYPE_IMAGE,
    );
  } catch (error, stackTrace) {
    if (!context.mounted) return;
    _reportBackgroundImportFailure(
      context,
      ThemeAssetFailure.capture(
        reference: 'background-image-selection',
        purpose: ThemeAssetPurpose.background,
        stage: ThemeAssetStage.importAsset,
        kind: ThemeAssetFailureKind.unknown,
        cause: error,
        originalStackTrace: stackTrace,
        requestStackTrace: requestStackTrace,
      ),
    );
  }
}

/// Re-opens the crop editor for the currently imported background image.
Future<void> _recropBackgroundImage(
  BuildContext context,
  OperitThemeController themeController,
  String storagePath,
) async {
  final screenSize = MediaQuery.sizeOf(context);
  final requestStackTrace = StackTrace.current;
  try {
    final imported = await _recropThemeImageAsset(
      context,
      storagePath: storagePath,
      aspectRatio: screenSize.width / screenSize.height,
      outputRole: 'background',
    );
    if (imported == null || !context.mounted) return;
    await themeController.saveThemeSettings(
      useBackgroundImage: true,
      backgroundImageUri: imported.storagePath,
      backgroundMediaType: UserPreferencesManager.MEDIA_TYPE_IMAGE,
    );
  } catch (error, stackTrace) {
    if (!context.mounted) return;
    _reportBackgroundImportFailure(
      context,
      ThemeAssetFailure.capture(
        reference: storagePath,
        purpose: ThemeAssetPurpose.background,
        stage: ThemeAssetStage.importAsset,
        kind: ThemeAssetFailureKind.unknown,
        cause: error,
        originalStackTrace: stackTrace,
        requestStackTrace: requestStackTrace,
      ),
    );
  }
}

/// Reads an existing imported theme image, lets the user re-crop it, and stores the update.
Future<ThemeAssetImport?> _recropThemeImageAsset(
  BuildContext context, {
  required String storagePath,
  required double aspectRatio,
  required String outputRole,
}) async {
  final requestStackTrace = StackTrace.current;
  var stage = ThemeAssetStage.read;
  int? byteLength;
  try {
    final resolver = ThemeAssetScope.of(context);
    final bytes = await resolver.readBytes(storagePath);
    byteLength = bytes.length;
    if (!context.mounted) return null;
    stage = ThemeAssetStage.decode;
    final croppedBytes = await _showThemeImageCropDialog(
      context,
      bytes: bytes,
      aspectRatio: aspectRatio,
    );
    if (croppedBytes == null || !context.mounted) return null;
    stage = ThemeAssetStage.importAsset;
    return await ThemeAssetStore().importBytes(
      bytes: croppedBytes,
      fileName: _croppedThemeImageFileName(storagePath, outputRole),
    );
  } catch (error, stackTrace) {
    throw ThemeAssetFailure.capture(
      reference: storagePath,
      purpose: ThemeAssetPurpose.background,
      stage: stage,
      kind: stage == ThemeAssetStage.read
          ? ThemeAssetFailureKind.read
          : stage == ThemeAssetStage.decode
          ? ThemeAssetFailureKind.decode
          : ThemeAssetFailureKind.unknown,
      cause: error,
      originalStackTrace: stackTrace,
      requestStackTrace: requestStackTrace,
      byteLength: byteLength,
    );
  }
}

/// Streams selected video into storage and verifies its file-backed decoder before activation.
Future<void> _pickBackgroundVideo(
  BuildContext context,
  OperitThemeController themeController,
) async {
  const videoGroup = XTypeGroup(
    label: 'video',
    extensions: <String>['mp4', 'mov', 'm4v', 'webm', 'mkv', 'avi'],
  );
  final requestStackTrace = StackTrace.current;
  var reference = 'background-video-selection';
  var stage = ThemeAssetStage.read;
  int? byteLength;
  try {
    final file = await openFile(acceptedTypeGroups: <XTypeGroup>[videoGroup]);
    // Null can mean either cancellation or an unsuccessful provider copy.
    if (file == null || !context.mounted) return;
    reference = file.name;
    byteLength = await file.length();
    if (!context.mounted) return;
    stage = ThemeAssetStage.importAsset;
    final store = ThemeAssetStore();
    final storagePath = await store.importVideoFile(file);
    stage = ThemeAssetStage.videoOpen;
    final probe = ThemeVideoAssetLoader(
      resolver: store,
      reference: storagePath,
    );
    var initialized = false;
    try {
      await probe.initialize(autoplay: false);
      initialized = true;
    } finally {
      // An initialization error stays primary. Cleanup errors on a successful
      // probe must prevent import and activation too.
      await probe.dispose(throwOnFailure: initialized);
    }
    if (!context.mounted) return;

    await themeController.saveThemeSettings(
      useBackgroundImage: true,
      backgroundImageUri: storagePath,
      backgroundMediaType: UserPreferencesManager.MEDIA_TYPE_VIDEO,
      videoBackgroundMuted: true,
      videoBackgroundLoop: true,
    );
  } on FvpCreateCancelledException {
    // A replaced or cancelled request is not evidence of a broken video.
    return;
  } catch (error, stackTrace) {
    if (!context.mounted) return;
    _reportBackgroundImportFailure(
      context,
      ThemeAssetFailure.capture(
        reference: reference,
        purpose: ThemeAssetPurpose.background,
        stage: stage,
        kind: stage == ThemeAssetStage.read
            ? ThemeAssetFailureKind.read
            : ThemeAssetFailureKind.unknown,
        cause: error,
        originalStackTrace: stackTrace,
        requestStackTrace: requestStackTrace,
        byteLength: byteLength,
      ),
    );
  }
}

/// Logs technical context separately from the concise import notice.
void _reportBackgroundImportFailure(
  BuildContext context,
  ThemeAssetFailure failure,
) {
  ClientLogger.w(failure.details, tag: 'ThemeAppearance');
  if (!context.mounted) return;
  final l10n = context.l10n;
  final reference = ThemeAssetFailure.safeReference(failure.reference);
  final name = reference.replaceAll('\\', '/').split('/').last.trim();
  final readableReference =
      reference.contains('<data URI>') ||
          name.isEmpty ||
          name == 'background-image-selection' ||
          name == 'background-video-selection'
      ? l10n.settingsAppearanceBackgroundSection
      : name;
  AppToastController.instance.show(
    l10n.settingsAppearanceAssetImportFailed(readableReference),
  );
}

/// Lets the user select and crop one image before importing it.
Future<ThemeAssetImport?> _pickCroppedThemeImage(
  BuildContext context, {
  required double aspectRatio,
  required String outputRole,
}) async {
  const imageGroup = XTypeGroup(
    label: 'image',
    extensions: <String>['jpg', 'jpeg', 'png', 'webp', 'bmp', 'gif'],
  );
  final requestStackTrace = StackTrace.current;
  var reference = 'background-image-selection';
  var stage = ThemeAssetStage.read;
  int? byteLength;
  try {
    final file = await openFile(acceptedTypeGroups: <XTypeGroup>[imageGroup]);
    if (file == null || !context.mounted) return null;
    reference = file.name;
    final bytes = await file.readAsBytes();
    byteLength = bytes.length;
    if (!context.mounted) return null;
    stage = ThemeAssetStage.decode;
    final croppedBytes = await _showThemeImageCropDialog(
      context,
      bytes: bytes,
      aspectRatio: aspectRatio,
    );
    if (croppedBytes == null || !context.mounted) return null;
    stage = ThemeAssetStage.importAsset;
    return await ThemeAssetStore().importBytes(
      bytes: croppedBytes,
      fileName: _croppedThemeImageFileName(file.name, outputRole),
    );
  } catch (error, stackTrace) {
    throw ThemeAssetFailure.capture(
      reference: reference,
      purpose: ThemeAssetPurpose.background,
      stage: stage,
      kind: stage == ThemeAssetStage.read
          ? ThemeAssetFailureKind.read
          : stage == ThemeAssetStage.decode
          ? ThemeAssetFailureKind.decode
          : ThemeAssetFailureKind.unknown,
      cause: error,
      originalStackTrace: stackTrace,
      requestStackTrace: requestStackTrace,
      byteLength: byteLength,
    );
  }
}

/// Builds a PNG file name for a cropped theme image.
String _croppedThemeImageFileName(String fileName, String outputRole) {
  final normalized = fileName.replaceAll('\\', '/');
  final slashIndex = normalized.lastIndexOf('/');
  final baseName = normalized.substring(slashIndex + 1).trim();
  if (baseName.isEmpty) {
    throw StateError('theme image file name is empty');
  }
  final dotIndex = baseName.lastIndexOf('.');
  final stem = dotIndex <= 0 ? baseName : baseName.substring(0, dotIndex);
  return '${stem}_$outputRole.png';
}

/// Shows an equal-aspect crop dialog and returns encoded PNG bytes.
Future<Uint8List?> _showThemeImageCropDialog(
  BuildContext context, {
  required Uint8List bytes,
  required double aspectRatio,
}) async {
  final sourceImage = await decodeThemeImageBytes(
    'crop.png',
    bytes,
    allowOversized: true,
    targetSize:
        MediaQuery.sizeOf(context) * MediaQuery.devicePixelRatioOf(context),
  );
  if (!context.mounted) {
    sourceImage.dispose();
    return null;
  }
  return showDialog<Uint8List>(
    context: context,
    builder: (dialogContext) {
      return _ThemeImageCropDialog(
        sourceImage: sourceImage,
        aspectRatio: aspectRatio,
      );
    },
  );
}

class _ThemeImageCropSettings {
  /// Creates cover crop settings for one source image.
  const _ThemeImageCropSettings({
    required this.zoom,
    required this.offsetX,
    required this.offsetY,
  });

  final double zoom;
  final double offsetX;
  final double offsetY;

  @override
  bool operator ==(Object other) {
    return identical(this, other) ||
        other is _ThemeImageCropSettings &&
            other.zoom == zoom &&
            other.offsetX == offsetX &&
            other.offsetY == offsetY;
  }

  @override
  int get hashCode => Object.hash(zoom, offsetX, offsetY);
}

class _ThemeImageCropDialog extends StatefulWidget {
  /// Creates a crop dialog that preserves the requested aspect ratio.
  const _ThemeImageCropDialog({
    required this.sourceImage,
    required this.aspectRatio,
  });

  final ui.Image sourceImage;
  final double aspectRatio;

  /// Creates the crop dialog state.
  @override
  State<_ThemeImageCropDialog> createState() => _ThemeImageCropDialogState();
}

class _ThemeImageCropDialogState extends State<_ThemeImageCropDialog> {
  double _zoom = 1;
  double _offsetX = 0;
  double _offsetY = 0;
  bool _dragging = false;
  double _scaleStartZoom = 1;
  Offset _lastFocalPoint = Offset.zero;

  /// Releases the decoded source image after the dialog is unmounted.
  @override
  void dispose() {
    widget.sourceImage.dispose();
    super.dispose();
  }

  void _applyPointerZoom(PointerSignalEvent event) {
    if (event is! PointerScrollEvent) return;
    final factor = event.scrollDelta.dy < 0 ? 1.12 : 1 / 1.12;
    setState(() {
      _zoom = (_zoom * factor).clamp(1.0, 4.0);
    });
  }

  void _handleScaleUpdate(ScaleUpdateDetails details, Size viewportSize) {
    final nextZoom = (_scaleStartZoom * details.scale).clamp(1.0, 4.0);
    final delta = details.localFocalPoint - _lastFocalPoint;
    _lastFocalPoint = details.localFocalPoint;

    final imageWidth = widget.sourceImage.width.toDouble();
    final imageHeight = widget.sourceImage.height.toDouble();
    final imageAspect = imageWidth / imageHeight;
    final baseWidth = imageAspect > widget.aspectRatio
        ? imageHeight * widget.aspectRatio
        : imageWidth;
    final baseHeight = imageAspect > widget.aspectRatio
        ? imageHeight
        : imageWidth / widget.aspectRatio;
    final cropWidth = baseWidth / nextZoom;
    final cropHeight = baseHeight / nextZoom;
    final xRange = (imageWidth - cropWidth) / 2;
    final yRange = (imageHeight - cropHeight) / 2;

    var nextOffsetX = _offsetX;
    if (xRange > 0.5 && viewportSize.width > 0) {
      nextOffsetX =
          (nextOffsetX - (delta.dx * (cropWidth / viewportSize.width)) / xRange)
              .clamp(-1.0, 1.0);
    }
    var nextOffsetY = _offsetY;
    if (yRange > 0.5 && viewportSize.height > 0) {
      nextOffsetY =
          (nextOffsetY -
                  (delta.dy * (cropHeight / viewportSize.height)) / yRange)
              .clamp(-1.0, 1.0);
    }

    setState(() {
      _zoom = nextZoom;
      _offsetX = nextOffsetX;
      _offsetY = nextOffsetY;
    });
  }

  /// Builds the direct-manipulation crop editor with zoom and reset controls.
  @override
  Widget build(BuildContext context) {
    final l10n = context.l10n;

    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    final satin = ThemeSatinPalette.of(theme);
    final settings = _ThemeImageCropSettings(
      zoom: _zoom,
      offsetX: _offsetX,
      offsetY: _offsetY,
    );
    final maxDialogHeight = (MediaQuery.sizeOf(context).height * 0.9)
        .clamp(280.0, 720.0)
        .toDouble();
    final maxPreviewHeight = (maxDialogHeight - 175).clamp(160.0, 430.0);
    final hasAdjusted = _zoom != 1 || _offsetX != 0 || _offsetY != 0;

    return OperitDialogScaffold(
      title: l10n.settingsAppearanceBubbleImageCrop,
      maxWidth: 500,
      maxHeight: maxDialogHeight,
      expandContent: false,
      showCloseButton: true,
      actions: <Widget>[
        TextButton(
          onPressed: () => Navigator.of(context).pop(),
          child: Text(l10n.cancel),
        ),
        FilledButton(
          onPressed: () {
            unawaited(_saveCroppedImage(context, settings));
          },
          child: Text(l10n.save),
        ),
      ],
      child: Column(
        mainAxisSize: MainAxisSize.min,
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: <Widget>[
          Flexible(
            child: ConstrainedBox(
              constraints: BoxConstraints(maxHeight: maxPreviewHeight),
              child: Align(
                alignment: Alignment.center,
                widthFactor: 1,
                heightFactor: 1,
                child: Container(
                  padding: const EdgeInsets.all(6),
                  decoration: BoxDecoration(
                    color: satin.trackFill,
                    borderRadius: BorderRadius.circular(14),
                    border: Border.all(color: satin.trackBorder, width: 0.8),
                  ),
                  child: AspectRatio(
                    aspectRatio: widget.aspectRatio,
                    child: ClipRRect(
                      borderRadius: BorderRadius.circular(10),
                      child: LayoutBuilder(
                        builder: (context, constraints) {
                          final viewportSize = constraints.biggest;
                          return MouseRegion(
                            cursor: _dragging
                                ? SystemMouseCursors.grabbing
                                : SystemMouseCursors.grab,
                            child: Listener(
                              onPointerSignal: _applyPointerZoom,
                              child: GestureDetector(
                                behavior: HitTestBehavior.opaque,
                                onScaleStart: (details) {
                                  setState(() {
                                    _dragging = true;
                                    _scaleStartZoom = _zoom;
                                    _lastFocalPoint = details.localFocalPoint;
                                  });
                                },
                                onScaleUpdate: (details) =>
                                    _handleScaleUpdate(details, viewportSize),
                                onScaleEnd: (_) {
                                  if (_dragging) {
                                    setState(() => _dragging = false);
                                  }
                                },
                                child: CustomPaint(
                                  size: viewportSize,
                                  painter: _ThemeImageCropPreviewPainter(
                                    image: widget.sourceImage,
                                    aspectRatio: widget.aspectRatio,
                                    settings: settings,
                                    showGrid: _dragging,
                                  ),
                                ),
                              ),
                            ),
                          );
                        },
                      ),
                    ),
                  ),
                ),
              ),
            ),
          ),
          const SizedBox(height: 10),
          DecoratedBox(
            decoration: BoxDecoration(
              color: satin.trackFill,
              borderRadius: BorderRadius.circular(10),
              border: Border.all(color: satin.trackBorder, width: 0.8),
            ),
            child: Padding(
              padding: const EdgeInsets.symmetric(horizontal: 10, vertical: 3),
              child: Row(
                children: <Widget>[
                  Icon(
                    Icons.zoom_out_outlined,
                    size: 16,
                    color: scheme.onSurfaceVariant,
                  ),
                  Expanded(
                    child: SliderTheme(
                      data: SliderTheme.of(context).copyWith(
                        trackHeight: 3,
                        thumbShape: const RoundSliderThumbShape(
                          enabledThumbRadius: 6,
                        ),
                        overlayShape: const RoundSliderOverlayShape(
                          overlayRadius: 12,
                        ),
                      ),
                      child: Slider(
                        value: _zoom,
                        min: 1,
                        max: 4,
                        onChanged: (value) => setState(() => _zoom = value),
                      ),
                    ),
                  ),
                  Icon(
                    Icons.zoom_in_outlined,
                    size: 16,
                    color: scheme.onSurfaceVariant,
                  ),
                  const SizedBox(width: 6),
                  Container(
                    padding: const EdgeInsets.symmetric(
                      horizontal: 7,
                      vertical: 3,
                    ),
                    decoration: BoxDecoration(
                      color: satin.secondaryFill,
                      borderRadius: BorderRadius.circular(6),
                      border: Border.all(
                        color: satin.secondaryBorder,
                        width: 0.7,
                      ),
                    ),
                    child: Text(
                      '${_zoom.toStringAsFixed(1)}x',
                      style: theme.textTheme.labelSmall?.copyWith(
                        fontFeatures: const <FontFeature>[
                          FontFeature.tabularFigures(),
                        ],
                        fontWeight: OperitFontWeight.medium,
                      ),
                    ),
                  ),
                  const SizedBox(width: 4),
                  IconButton(
                    tooltip: context.l10n.uiAppearanceSettingsPanelTooltip2,
                    visualDensity: VisualDensity.compact,
                    padding: EdgeInsets.zero,
                    constraints: const BoxConstraints.tightFor(
                      width: 28,
                      height: 28,
                    ),
                    icon: Icon(
                      Icons.restart_alt,
                      size: 16,
                      color: hasAdjusted
                          ? scheme.onSurface
                          : scheme.onSurfaceVariant.withValues(alpha: 0.4),
                    ),
                    onPressed: hasAdjusted
                        ? () {
                            setState(() {
                              _zoom = 1;
                              _offsetX = 0;
                              _offsetY = 0;
                            });
                          }
                        : null,
                  ),
                ],
              ),
            ),
          ),
          const SizedBox(height: 6),
          Text(
            context.l10n.uiAppearanceSettingsPanelChildren3,
            textAlign: TextAlign.center,
            style: theme.textTheme.labelSmall?.copyWith(
              fontSize: 11,
              color: scheme.onSurfaceVariant.withValues(alpha: 0.78),
            ),
          ),
        ],
      ),
    );
  }

  /// Encodes the current crop and closes the dialog.
  Future<void> _saveCroppedImage(
    BuildContext context,
    _ThemeImageCropSettings settings,
  ) async {
    final requestStackTrace = StackTrace.current;
    try {
      final bytes = await _encodeCroppedThemeImage(
        widget.sourceImage,
        aspectRatio: widget.aspectRatio,
        settings: settings,
      );
      if (!context.mounted) return;
      Navigator.of(context).pop(bytes);
    } catch (error, stackTrace) {
      _reportBackgroundImportFailure(
        context,
        ThemeAssetFailure.capture(
          reference: 'background-image-selection',
          purpose: ThemeAssetPurpose.background,
          stage: ThemeAssetStage.decode,
          kind: ThemeAssetFailureKind.decode,
          cause: error,
          originalStackTrace: stackTrace,
          requestStackTrace: requestStackTrace,
        ),
      );
    }
  }
}

class _ThemeImageCropPreviewPainter extends CustomPainter {
  /// Creates a painter for the exact crop area that will be encoded.
  const _ThemeImageCropPreviewPainter({
    required this.image,
    required this.aspectRatio,
    required this.settings,
    this.showGrid = false,
  });

  final ui.Image image;
  final double aspectRatio;
  final _ThemeImageCropSettings settings;
  final bool showGrid;

  /// Paints the cropped image and alignment grid without stretching pixels.
  @override
  void paint(Canvas canvas, Size size) {
    final src = _themeImageCropRect(
      image,
      aspectRatio: aspectRatio,
      settings: settings,
    );
    final dst = Offset.zero & size;
    canvas.drawImageRect(image, src, dst, Paint());

    final gridPaint = Paint()
      ..color = Colors.white.withValues(alpha: showGrid ? 0.36 : 0.14)
      ..strokeWidth = 0.8
      ..style = PaintingStyle.stroke;
    for (final fraction in const <double>[1 / 3, 2 / 3]) {
      final x = size.width * fraction;
      final y = size.height * fraction;
      canvas.drawLine(Offset(x, 0), Offset(x, size.height), gridPaint);
      canvas.drawLine(Offset(0, y), Offset(size.width, y), gridPaint);
    }

    canvas.drawRect(
      dst.deflate(0.5),
      Paint()
        ..color = Colors.white.withValues(alpha: 0.24)
        ..strokeWidth = 1
        ..style = PaintingStyle.stroke,
    );

    const arm = 14.0;
    const inset = 6.0;
    final bracketPaint = Paint()
      ..color = Colors.white.withValues(alpha: 0.88)
      ..strokeWidth = 2.0
      ..strokeCap = StrokeCap.round
      ..style = PaintingStyle.stroke;
    final left = inset;
    final top = inset;
    final right = size.width - inset;
    final bottom = size.height - inset;
    if (right - left > arm * 2 && bottom - top > arm * 2) {
      final path = Path()
        ..moveTo(left, top + arm)
        ..lineTo(left, top)
        ..lineTo(left + arm, top)
        ..moveTo(right - arm, top)
        ..lineTo(right, top)
        ..lineTo(right, top + arm)
        ..moveTo(left, bottom - arm)
        ..lineTo(left, bottom)
        ..lineTo(left + arm, bottom)
        ..moveTo(right - arm, bottom)
        ..lineTo(right, bottom)
        ..lineTo(right, bottom - arm);
      canvas.drawPath(path, bracketPaint);
    }
  }

  /// Reports whether the crop preview needs repainting.
  @override
  bool shouldRepaint(covariant _ThemeImageCropPreviewPainter oldDelegate) {
    return oldDelegate.image != image ||
        oldDelegate.aspectRatio != aspectRatio ||
        oldDelegate.settings != settings ||
        oldDelegate.showGrid != showGrid;
  }
}

/// Encodes one cover crop as PNG bytes.
Future<Uint8List> _encodeCroppedThemeImage(
  ui.Image image, {
  required double aspectRatio,
  required _ThemeImageCropSettings settings,
}) async {
  final src = _themeImageCropRect(
    image,
    aspectRatio: aspectRatio,
    settings: settings,
  );
  final outputWidth = src.width.round().clamp(1, image.width).toInt();
  final outputHeight = src.height.round().clamp(1, image.height).toInt();
  final recorder = ui.PictureRecorder();
  final canvas = Canvas(recorder);
  canvas.drawImageRect(
    image,
    src,
    Rect.fromLTWH(0, 0, outputWidth.toDouble(), outputHeight.toDouble()),
    Paint(),
  );
  final picture = recorder.endRecording();
  final croppedImage = await picture.toImage(outputWidth, outputHeight);
  final byteData = await croppedImage.toByteData(
    format: ui.ImageByteFormat.png,
  );
  picture.dispose();
  croppedImage.dispose();
  if (byteData == null) {
    throw StateError('cropped theme image bytes are unavailable');
  }
  return byteData.buffer.asUint8List();
}

/// Calculates a non-stretched source crop rectangle for cover display.
Rect _themeImageCropRect(
  ui.Image image, {
  required double aspectRatio,
  required _ThemeImageCropSettings settings,
}) {
  if (aspectRatio <= 0) {
    throw StateError('theme image crop aspect ratio must be positive');
  }
  final imageWidth = image.width.toDouble();
  final imageHeight = image.height.toDouble();
  final imageAspectRatio = imageWidth / imageHeight;
  final baseWidth = imageAspectRatio > aspectRatio
      ? imageHeight * aspectRatio
      : imageWidth;
  final baseHeight = imageAspectRatio > aspectRatio
      ? imageHeight
      : imageWidth / aspectRatio;
  final zoom = settings.zoom.clamp(1.0, 4.0);
  final cropWidth = baseWidth / zoom;
  final cropHeight = baseHeight / zoom;
  final xRange = (imageWidth - cropWidth) / 2;
  final yRange = (imageHeight - cropHeight) / 2;
  final left = xRange + xRange * settings.offsetX.clamp(-1.0, 1.0);
  final top = yRange + yRange * settings.offsetY.clamp(-1.0, 1.0);
  return Rect.fromLTWH(left, top, cropWidth, cropHeight);
}

/// Copies a selected device face into the existing synchronized theme resource owner.
Future<void> _pickDeviceFont(
  BuildContext context,
  OperitThemeController themeController,
  String? selectedName,
) async {
  try {
    final selected = await showDeviceFontPicker(
      context,
      selectedName: selectedName,
    );
    if (selected == null || !context.mounted) return;
    final imported = await ThemeAssetStore().importFontBytes(
      bytes: selected.bytes,
      fileName: 'device-font.ttf',
    );
    if (!context.mounted) return;
    await themeController.saveThemeSettings(
      useCustomFont: true,
      fontType: UserPreferencesManager.FONT_TYPE_DEVICE,
      systemFontName: selected.name,
      customFontPath: imported.storagePath,
    );
  } catch (error) {
    if (context.mounted) _showFontImportError(context, error);
  }
}

/// Imports and saves a selected font as the active custom font asset.
Future<void> _pickCustomFont(
  BuildContext context,
  OperitThemeController themeController,
) async {
  try {
    final imported = await _selectThemeFont();
    if (imported == null || !context.mounted) return;
    await themeController.saveThemeSettings(
      useCustomFont: true,
      fontType: UserPreferencesManager.FONT_TYPE_FILE,
      customFontPath: imported.storagePath,
    );
  } catch (error) {
    if (context.mounted) _showFontImportError(context, error);
  }
}

Future<ThemeAssetImport?> _selectThemeFont() async {
  const fontGroup = XTypeGroup(
    label: 'font',
    extensions: <String>['ttf', 'otf', 'ttc'],
    uniformTypeIdentifiers: <String>['public.font'],
  );
  final file = await openFile(acceptedTypeGroups: <XTypeGroup>[fontGroup]);
  return file == null ? null : ThemeAssetStore().importFontFile(file);
}

void _showFontImportError(BuildContext context, Object error) {
  final l10n = context.l10n;
  ScaffoldMessenger.of(context).showSnackBar(
    SnackBar(content: Text(l10n.settingsAppearanceThemeConfigFailed('$error'))),
  );
}

/// Picks a device font and stores it as the code font asset.
Future<void> _pickCodeDeviceFont(
  BuildContext context,
  OperitThemeController themeController,
) async {
  try {
    final selected = await showDeviceFontPicker(
      context,
      selectedName: themeController.themePreferenceSnapshot.codeFontSystemName,
    );
    if (selected == null || !context.mounted) return;
    final imported = await ThemeAssetStore().importFontBytes(
      bytes: selected.bytes,
      fileName: 'device-font.ttf',
    );
    if (!context.mounted) return;
    await themeController.saveThemeSettings(
      codeFontType: UserPreferencesManager.FONT_TYPE_DEVICE,
      codeFontSystemName: selected.name,
      codeFontPath: imported.storagePath,
    );
  } catch (error) {
    if (context.mounted) _showFontImportError(context, error);
  }
}

/// Imports a font file and stores it as the code font asset.
Future<void> _pickCodeCustomFont(
  BuildContext context,
  OperitThemeController themeController,
) async {
  try {
    final imported = await _selectThemeFont();
    if (imported == null || !context.mounted) return;
    await themeController.saveThemeSettings(
      codeFontType: UserPreferencesManager.FONT_TYPE_FILE,
      codeFontPath: imported.storagePath,
    );
  } catch (error) {
    if (context.mounted) _showFontImportError(context, error);
  }
}

/// Labels the active code font selection for the settings tile.
String _codeFontLabel(AppLocalizations l10n, String? fontPath) {
  if (fontPath == null || fontPath.isEmpty) {
    return l10n.settingsAppearanceCodeFontBuiltin;
  }
  return l10n.settingsAppearanceFontCustom;
}

/// Imports and saves a selected image as a bubble surface asset.
Future<void> _pickBubbleImage(
  BuildContext context,
  OperitThemeController themeController, {
  required bool isUser,
}) async {
  final l10n = context.l10n;
  try {
    const imageGroup = XTypeGroup(
      label: 'image',
      extensions: <String>['jpg', 'jpeg', 'png', 'webp', 'bmp', 'gif'],
    );
    final file = await openFile(acceptedTypeGroups: <XTypeGroup>[imageGroup]);
    if (file == null) {
      return;
    }
    final original = await file.readAsBytes();
    final prepared = await _prepareBubbleImageBytes(original, file.name);
    final imported = await ThemeAssetStore().importBytes(
      bytes: prepared.bytes,
      fileName: prepared.fileName,
    );
    if (_isNinePatchPngPath(imported.fileName)) {
      final autoParams = await _parseNinePatchBubbleParams(imported.bytes);
      await themeController.saveThemeSettings(
        bubbleUserImageRenderMode: isUser
            ? UserPreferencesManager.BUBBLE_IMAGE_RENDER_MODE_NINE_PATCH
            : null,
        bubbleAiImageRenderMode: isUser
            ? null
            : UserPreferencesManager.BUBBLE_IMAGE_RENDER_MODE_NINE_PATCH,
        bubbleUserUseImage: isUser ? true : null,
        bubbleAiUseImage: isUser ? null : true,
        bubbleUserImageUri: isUser ? imported.storagePath : null,
        bubbleAiImageUri: isUser ? null : imported.storagePath,
        bubbleUserImageCropLeft: isUser ? autoParams.cropLeftRatio : null,
        bubbleUserImageCropTop: isUser ? autoParams.cropTopRatio : null,
        bubbleUserImageCropRight: isUser ? autoParams.cropRightRatio : null,
        bubbleUserImageCropBottom: isUser ? autoParams.cropBottomRatio : null,
        bubbleUserImageRepeatStart: isUser
            ? autoParams.repeatXStartRatio
            : null,
        bubbleUserImageRepeatEnd: isUser ? autoParams.repeatXEndRatio : null,
        bubbleUserImageRepeatYStart: isUser
            ? autoParams.repeatYStartRatio
            : null,
        bubbleUserImageRepeatYEnd: isUser ? autoParams.repeatYEndRatio : null,
        bubbleUserImageScale: isUser ? 1 : null,
        bubbleAiImageCropLeft: isUser ? null : autoParams.cropLeftRatio,
        bubbleAiImageCropTop: isUser ? null : autoParams.cropTopRatio,
        bubbleAiImageCropRight: isUser ? null : autoParams.cropRightRatio,
        bubbleAiImageCropBottom: isUser ? null : autoParams.cropBottomRatio,
        bubbleAiImageRepeatStart: isUser ? null : autoParams.repeatXStartRatio,
        bubbleAiImageRepeatEnd: isUser ? null : autoParams.repeatXEndRatio,
        bubbleAiImageRepeatYStart: isUser ? null : autoParams.repeatYStartRatio,
        bubbleAiImageRepeatYEnd: isUser ? null : autoParams.repeatYEndRatio,
        bubbleAiImageScale: isUser ? null : 1,
      );
      return;
    }
    await themeController.saveThemeSettings(
      bubbleUserImageRenderMode: isUser
          ? UserPreferencesManager.BUBBLE_IMAGE_RENDER_MODE_TILED_NINE_SLICE
          : null,
      bubbleAiImageRenderMode: isUser
          ? null
          : UserPreferencesManager.BUBBLE_IMAGE_RENDER_MODE_TILED_NINE_SLICE,
      bubbleUserUseImage: isUser ? true : null,
      bubbleAiUseImage: isUser ? null : true,
      bubbleUserImageUri: isUser ? imported.storagePath : null,
      bubbleAiImageUri: isUser ? null : imported.storagePath,
    );
  } catch (error) {
    if (!context.mounted) {
      return;
    }
    ScaffoldMessenger.of(context).showSnackBar(
      SnackBar(
        content: Text(l10n.settingsAppearanceBubbleImageImportFailed('$error')),
      ),
    );
  }
}

/// Returns bubble-image bytes the theme renderer can decode.
Future<({Uint8List bytes, String fileName})> _prepareBubbleImageBytes(
  Uint8List bytes,
  String rawFileName,
) async {
  final fileName = rawFileName.trim();
  if (fileName.isEmpty) {
    throw StateError('theme asset file name is empty');
  }
  if (_isNinePatchPngPath(fileName)) {
    await _parseNinePatchBubbleParams(bytes);
    return (bytes: bytes, fileName: fileName);
  }
  final headerExtension = _imageExtensionFromHeader(bytes);
  final storedName = _supportedImageExtension(fileName) == null
      ? '$fileName.$headerExtension'
      : fileName;
  final codec = await ui.instantiateImageCodec(bytes);
  late final int width;
  late final int height;
  try {
    if (codec.frameCount != 1) {
      throw FormatException('Theme images must contain one static frame');
    }
    final frame = await codec.getNextFrame();
    width = frame.image.width;
    height = frame.image.height;
    frame.image.dispose();
  } finally {
    codec.dispose();
  }
  final fitted = themeImageFittedSize(width, height);
  if (fitted.$1 == width &&
      fitted.$2 == height &&
      _supportedImageExtension(storedName) == headerExtension) {
    return (bytes: bytes, fileName: storedName);
  }
  final png = await _encodeFittedThemePng(
    bytes,
    width: fitted.$1,
    height: fitted.$2,
  );
  return (bytes: png, fileName: _replaceImageExtension(storedName, 'png'));
}

/// Encodes one decoded theme image at the size accepted by the renderer.
Future<Uint8List> _encodeFittedThemePng(
  Uint8List bytes, {
  required int width,
  required int height,
}) async {
  final codec = await ui.instantiateImageCodec(
    bytes,
    targetWidth: width,
    targetHeight: height,
  );
  try {
    final frame = await codec.getNextFrame();
    final image = frame.image;
    try {
      final data = await image.toByteData(format: ui.ImageByteFormat.png);
      if (data == null) {
        throw StateError('fitted bubble image bytes are unavailable');
      }
      return data.buffer.asUint8List();
    } finally {
      image.dispose();
    }
  } finally {
    codec.dispose();
  }
}

/// Returns the canonical extension already present on a supported image name.
String? _supportedImageExtension(String fileName) {
  final normalized = fileName.replaceAll('\\', '/');
  final base = normalized
      .substring(normalized.lastIndexOf('/') + 1)
      .toLowerCase();
  final dot = base.lastIndexOf('.');
  if (dot <= 0 || dot == base.length - 1) {
    return null;
  }
  final extension = base.substring(dot + 1);
  return switch (extension) {
    'jpg' || 'jpeg' => 'jpg',
    'png' || 'webp' || 'bmp' || 'gif' => extension,
    _ => null,
  };
}

/// Identifies a theme image from its file header.
String _imageExtensionFromHeader(Uint8List bytes) {
  if (bytes.length >= 8 &&
      bytes[0] == 0x89 &&
      bytes[1] == 0x50 &&
      bytes[2] == 0x4E &&
      bytes[3] == 0x47) {
    return 'png';
  }
  if (bytes.length >= 3 &&
      bytes[0] == 0xFF &&
      bytes[1] == 0xD8 &&
      bytes[2] == 0xFF) {
    return 'jpg';
  }
  if (bytes.length >= 6 &&
      bytes[0] == 0x47 &&
      bytes[1] == 0x49 &&
      bytes[2] == 0x46 &&
      bytes[3] == 0x38) {
    return 'gif';
  }
  if (bytes.length >= 2 && bytes[0] == 0x42 && bytes[1] == 0x4D) {
    return 'bmp';
  }
  if (bytes.length >= 12 &&
      bytes[0] == 0x52 &&
      bytes[1] == 0x49 &&
      bytes[2] == 0x46 &&
      bytes[3] == 0x46 &&
      bytes[8] == 0x57 &&
      bytes[9] == 0x45 &&
      bytes[10] == 0x42 &&
      bytes[11] == 0x50) {
    return 'webp';
  }
  throw FormatException('bubble image format is not supported');
}

/// Replaces the final extension of a selected image name.
String _replaceImageExtension(String fileName, String extension) {
  final normalized = fileName.replaceAll('\\', '/');
  final slash = normalized.lastIndexOf('/');
  final base = normalized.substring(slash + 1);
  final dot = base.lastIndexOf('.');
  final stem = dot > 0 ? base.substring(0, dot) : base;
  final prefix = slash >= 0 ? fileName.substring(0, slash + 1) : '';
  return '$prefix$stem.$extension';
}

class _NinePatchBubbleAutoParams {
  /// Creates parsed nine-patch ratios for bubble image rendering.
  const _NinePatchBubbleAutoParams({
    required this.cropLeftRatio,
    required this.cropTopRatio,
    required this.cropRightRatio,
    required this.cropBottomRatio,
    required this.repeatXStartRatio,
    required this.repeatXEndRatio,
    required this.repeatYStartRatio,
    required this.repeatYEndRatio,
  });

  final double cropLeftRatio;
  final double cropTopRatio;
  final double cropRightRatio;
  final double cropBottomRatio;
  final double repeatXStartRatio;
  final double repeatXEndRatio;
  final double repeatYStartRatio;
  final double repeatYEndRatio;
}

/// Returns whether a selected image file name uses Android nine-patch naming.
bool _isNinePatchPngPath(String path) {
  return path.toLowerCase().endsWith('.9.png');
}

/// Parses nine-patch stretch markers from decoded PNG bytes.
Future<_NinePatchBubbleAutoParams> _parseNinePatchBubbleParams(
  Uint8List bytes,
) async {
  final codec = await ui.instantiateImageCodec(bytes);
  final ui.Image image;
  try {
    final frame = await codec.getNextFrame();
    image = frame.image;
  } finally {
    codec.dispose();
  }
  final int width = image.width;
  final int height = image.height;
  final ByteData? byteData;
  try {
    if (width > themeImageMaxDimension ||
        height > themeImageMaxDimension ||
        width * height > themeImageMaxPixels) {
      throw FormatException('Theme image dimensions exceed v1 bounds');
    }
    if (width < 3 || height < 3) {
      throw StateError('nine-patch bubble image must be at least 3x3 pixels');
    }
    byteData = await image.toByteData(format: ui.ImageByteFormat.rawRgba);
  } finally {
    image.dispose();
  }
  if (byteData == null) {
    throw StateError('nine-patch bubble image pixels are unavailable');
  }

  final innerWidth = width - 2;
  final innerHeight = height - 2;
  final topMarkers = <int>[];
  final leftMarkers = <int>[];
  for (var x = 0; x < innerWidth; x++) {
    if (_isNinePatchMarker(byteData, width, x + 1, 0)) {
      topMarkers.add(x);
    }
  }
  for (var y = 0; y < innerHeight; y++) {
    if (_isNinePatchMarker(byteData, width, 0, y + 1)) {
      leftMarkers.add(y);
    }
  }
  final xRange = bubbleRepeatRangeFromMarkers(topMarkers, innerWidth);
  final yRange = bubbleRepeatRangeFromMarkers(leftMarkers, innerHeight);

  return _NinePatchBubbleAutoParams(
    cropLeftRatio: (1 / width).clamp(0.0, 0.45),
    cropTopRatio: (1 / height).clamp(0.0, 0.45),
    cropRightRatio: (1 / width).clamp(0.0, 0.45),
    cropBottomRatio: (1 / height).clamp(0.0, 0.45),
    repeatXStartRatio: xRange.$1,
    repeatXEndRatio: xRange.$2,
    repeatYStartRatio: yRange.$1,
    repeatYEndRatio: yRange.$2,
  );
}

/// Returns whether one pixel is a nine-patch stretch marker.
bool _isNinePatchMarker(ByteData bytes, int width, int x, int y) {
  final offset = ((y * width + x) * 4);
  final red = bytes.getUint8(offset);
  final green = bytes.getUint8(offset + 1);
  final blue = bytes.getUint8(offset + 2);
  final alpha = bytes.getUint8(offset + 3);
  return alpha >= 0x80 && red < 32 && green < 32 && blue < 32;
}

/// Opens a source-first image editor and saves only the accepted draft.
Future<void> _showBubbleImageAdjustDialog(
  BuildContext context,
  OperitThemeController themeController,
  ThemePreferenceSnapshot snapshot, {
  required bool isUser,
}) async {
  final l10n = context.l10n;
  final colorScheme = Theme.of(context).colorScheme;
  var contentPadding = EdgeInsets.fromLTRB(
    isUser
        ? snapshot.bubbleUserContentPaddingLeft
        : snapshot.bubbleAiContentPaddingLeft,
    12,
    isUser
        ? snapshot.bubbleUserContentPaddingRight
        : snapshot.bubbleAiContentPaddingRight,
    12,
  );
  var draft = BubbleImageStyle(
    imagePath: (isUser
        ? snapshot.bubbleUserImageUri
        : snapshot.bubbleAiImageUri)!,
    cropLeftRatio: isUser
        ? snapshot.bubbleUserImageCropLeft
        : snapshot.bubbleAiImageCropLeft,
    cropTopRatio: isUser
        ? snapshot.bubbleUserImageCropTop
        : snapshot.bubbleAiImageCropTop,
    cropRightRatio: isUser
        ? snapshot.bubbleUserImageCropRight
        : snapshot.bubbleAiImageCropRight,
    cropBottomRatio: isUser
        ? snapshot.bubbleUserImageCropBottom
        : snapshot.bubbleAiImageCropBottom,
    repeatXStartRatio: isUser
        ? snapshot.bubbleUserImageRepeatStart
        : snapshot.bubbleAiImageRepeatStart,
    repeatXEndRatio: isUser
        ? snapshot.bubbleUserImageRepeatEnd
        : snapshot.bubbleAiImageRepeatEnd,
    repeatYStartRatio: isUser
        ? snapshot.bubbleUserImageRepeatYStart
        : snapshot.bubbleAiImageRepeatYStart,
    repeatYEndRatio: isUser
        ? snapshot.bubbleUserImageRepeatYEnd
        : snapshot.bubbleAiImageRepeatYEnd,
    imageScale: isUser
        ? snapshot.bubbleUserImageScale
        : snapshot.bubbleAiImageScale,
    renderMode: isUser
        ? snapshot.bubbleUserImageRenderMode
        : snapshot.bubbleAiImageRenderMode,
  );
  final previewColorValue = isUser
      ? snapshot.bubbleUserBubbleColor
      : snapshot.bubbleAiBubbleColor;
  final previewTextColorValue = isUser
      ? snapshot.bubbleUserTextColor
      : snapshot.bubbleAiTextColor;
  final previewColor = previewColorValue == null
      ? isUser
            ? colorScheme.primary
            : colorScheme.surfaceContainerHighest
      : Color(previewColorValue);
  final previewTextColor = previewTextColorValue == null
      ? isUser
            ? colorScheme.onPrimaryContainer
            : colorScheme.onSurface
      : Color(previewTextColorValue);
  final result = await showDialog<BubbleImageStyle>(
    context: context,
    useSafeArea: false,
    builder: (dialogContext) {
      final editor = Scaffold(
        appBar: AppBar(
          leading: IconButton(
            tooltip: l10n.cancel,
            onPressed: () => Navigator.of(dialogContext).pop(),
            icon: const Icon(Icons.close),
          ),
          title: Text(
            isUser
                ? l10n.settingsAppearanceBubbleImageAdjustUser
                : l10n.settingsAppearanceBubbleImageAdjustAi,
            style: Theme.of(dialogContext).textTheme.titleMedium,
          ),
          actions: <Widget>[
            TextButton(
              onPressed: () => Navigator.of(dialogContext).pop(draft),
              child: Text(l10n.save),
            ),
            const SizedBox(width: 8),
          ],
        ),
        body: SafeArea(
          top: false,
          child: BubbleImageAdjustEditor(
            initialStyle: draft,
            onChanged: (value) => draft = value,
            initialContentPadding: contentPadding,
            onContentPaddingChanged: (value) => contentPadding = value,
            previewBuilder: (context, style, padding) => BubbleSurface(
              color: previewColor,
              borderRadius:
                  (isUser
                      ? snapshot.bubbleUserRoundedCornersEnabled
                      : snapshot.bubbleAiRoundedCornersEnabled)
                  ? BorderRadius.circular(16)
                  : BorderRadius.zero,
              imageStyle: style,
              child: Padding(
                padding: padding,
                child: Text(
                  l10n.settingsAppearanceBubbleImagePreviewText,
                  style: Theme.of(context).textTheme.bodyMedium?.copyWith(
                    color: previewTextColor,
                    fontFamily: operitMessageFontFamily(
                      snapshot,
                      isUser: isUser,
                    ),
                    fontFamilyFallback: operitMessageFontFamilyFallback(
                      snapshot,
                      isUser: isUser,
                    ),
                  ),
                ),
              ),
            ),
          ),
        ),
      );
      if (MediaQuery.sizeOf(dialogContext).width < 720) {
        return Dialog.fullscreen(child: editor);
      }
      return Dialog(
        insetPadding: const EdgeInsets.all(24),
        constraints: const BoxConstraints(maxWidth: 1100, maxHeight: 850),
        clipBehavior: Clip.antiAlias,
        child: editor,
      );
    },
  );
  if (result == null) return;
  if (isUser) {
    await themeController.saveThemeSettings(
      bubbleUserImageCropLeft: result.cropLeftRatio,
      bubbleUserImageCropTop: result.cropTopRatio,
      bubbleUserImageCropRight: result.cropRightRatio,
      bubbleUserImageCropBottom: result.cropBottomRatio,
      bubbleUserImageRepeatStart: result.repeatXStartRatio,
      bubbleUserImageRepeatEnd: result.repeatXEndRatio,
      bubbleUserImageRepeatYStart: result.repeatYStartRatio,
      bubbleUserImageRepeatYEnd: result.repeatYEndRatio,
      bubbleUserImageScale: result.imageScale,
      bubbleUserContentPaddingLeft: contentPadding.left,
      bubbleUserContentPaddingRight: contentPadding.right,
    );
  } else {
    await themeController.saveThemeSettings(
      bubbleAiImageCropLeft: result.cropLeftRatio,
      bubbleAiImageCropTop: result.cropTopRatio,
      bubbleAiImageCropRight: result.cropRightRatio,
      bubbleAiImageCropBottom: result.cropBottomRatio,
      bubbleAiImageRepeatStart: result.repeatXStartRatio,
      bubbleAiImageRepeatEnd: result.repeatXEndRatio,
      bubbleAiImageRepeatYStart: result.repeatYStartRatio,
      bubbleAiImageRepeatYEnd: result.repeatYEndRatio,
      bubbleAiImageScale: result.imageScale,
      bubbleAiContentPaddingLeft: contentPadding.left,
      bubbleAiContentPaddingRight: contentPadding.right,
    );
  }
}

const Color _customPresetPrimaryPreviewColor = Color(0xFF2F80ED);
const Color _customPresetSecondaryPreviewColor = Color(0xFFFFB020);

/// Resolves built-in presets using their existing persisted identity.
String _selectedColorPresetId(ThemePreferenceSnapshot snapshot) =>
    themeColorPresetForSnapshot(snapshot)?.id ?? 'custom';

String _backgroundImageLabel(AppLocalizations l10n, String? imagePath) {
  if (imagePath == null || imagePath.isEmpty) {
    return l10n.settingsAppearanceBackgroundNone;
  }
  final normalized = imagePath.replaceAll('\\', '/');
  return normalized.substring(normalized.lastIndexOf('/') + 1);
}

enum _FontSection { normal, code, bubble }

enum _FontSourceKind { system, device, file }

class _FontSlotSection extends StatefulWidget {
  const _FontSlotSection({required this.snapshot, required this.controller});

  final ThemePreferenceSnapshot snapshot;
  final OperitThemeController controller;

  @override
  State<_FontSlotSection> createState() => _FontSlotSectionState();
}

class _FontSlotSectionState extends State<_FontSlotSection> {
  _FontSection _section = _FontSection.normal;
  bool _editingSeparateFonts = false;

  /// Resolves the same source options for all font slots.
  _FontSourceKind _fontSource(String fontType) {
    return switch (fontType) {
      UserPreferencesManager.FONT_TYPE_DEVICE => _FontSourceKind.device,
      UserPreferencesManager.FONT_TYPE_FILE => _FontSourceKind.file,
      _ => _FontSourceKind.system,
    };
  }

  Future<void> _saveSideFont({
    required bool saveUser,
    required bool saveAi,
    bool? active,
    required String fontType,
    String? systemFontName,
    String? customFontPath,
  }) async {
    await widget.controller.saveThemeSettings(
      bubbleUserUseCustomFont: saveUser ? active : null,
      bubbleUserFontType: saveUser ? fontType : null,
      bubbleUserSystemFontName: saveUser ? systemFontName : null,
      bubbleUserCustomFontPath: saveUser ? customFontPath : null,
      bubbleAiUseCustomFont: saveAi ? active : null,
      bubbleAiFontType: saveAi ? fontType : null,
      bubbleAiSystemFontName: saveAi ? systemFontName : null,
      bubbleAiCustomFontPath: saveAi ? customFontPath : null,
    );
  }

  Future<void> _pickSideDeviceFont({
    required bool saveUser,
    required bool saveAi,
    String? currentName,
  }) async {
    try {
      final selected = await showDeviceFontPicker(
        context,
        selectedName: currentName,
      );
      if (selected == null || !mounted) return;
      final imported = await ThemeAssetStore().importFontBytes(
        bytes: selected.bytes,
        fileName: 'device-font.ttf',
      );
      if (!mounted) return;
      await _saveSideFont(
        saveUser: saveUser,
        saveAi: saveAi,
        active: true,
        fontType: UserPreferencesManager.FONT_TYPE_DEVICE,
        systemFontName: selected.name,
        customFontPath: imported.storagePath,
      );
    } catch (error) {
      if (mounted) _showFontImportError(context, error);
    }
  }

  Future<void> _pickSideCustomFont({
    required bool saveUser,
    required bool saveAi,
  }) async {
    try {
      final imported = await _selectThemeFont();
      if (imported == null || !mounted) return;
      await _saveSideFont(
        saveUser: saveUser,
        saveAi: saveAi,
        active: true,
        fontType: UserPreferencesManager.FONT_TYPE_FILE,
        customFontPath: imported.storagePath,
      );
    } catch (error) {
      if (mounted) _showFontImportError(context, error);
    }
  }

  Widget _buildBubbleFontControls({
    required BuildContext context,
    required AppLocalizations l10n,

    required bool saveUser,
    required bool saveAi,
    required String fontType,
    required String? systemFontName,
    required String? customFontPath,
  }) {
    final source = _fontSource(fontType);
    final hasFile =
        fontType == UserPreferencesManager.FONT_TYPE_FILE &&
        customFontPath != null &&
        customFontPath.isNotEmpty;
    final hasDevice =
        fontType == UserPreferencesManager.FONT_TYPE_DEVICE &&
        systemFontName != null &&
        systemFontName.isNotEmpty;

    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: <Widget>[
        SatinSegmentedControl<_FontSourceKind>(
          value: source,
          onChanged: (next) {
            if (next == _FontSourceKind.system) {
              unawaited(
                _saveSideFont(
                  saveUser: saveUser,
                  saveAi: saveAi,
                  active: true,
                  fontType: UserPreferencesManager.FONT_TYPE_SYSTEM,
                  systemFontName: _systemFontNameFromPreset(
                    _fontFamilyPresetFromSystemName(systemFontName),
                  ),
                  customFontPath: '',
                ),
              );
            } else if (next == _FontSourceKind.device) {
              unawaited(
                _pickSideDeviceFont(
                  saveUser: saveUser,
                  saveAi: saveAi,
                  currentName: systemFontName,
                ),
              );
            } else {
              unawaited(
                _pickSideCustomFont(saveUser: saveUser, saveAi: saveAi),
              );
            }
          },
          items: <({_FontSourceKind value, IconData? icon, String label})>[
            (
              value: _FontSourceKind.system,
              icon: null,
              label: context.l10n.uiAppearanceSettingsPanelLabel14,
            ),
            (
              value: _FontSourceKind.device,
              icon: null,
              label: l10n.settingsAppearanceDeviceFonts,
            ),
            (
              value: _FontSourceKind.file,
              icon: null,
              label: l10n.settingsAppearanceFontCustom,
            ),
          ],
        ),
        const SizedBox(height: 8),
        if (source == _FontSourceKind.system)
          _FontFamilySelector(
            value: _fontFamilyPresetFromSystemName(systemFontName),
            onChanged: (preset) {
              unawaited(
                _saveSideFont(
                  saveUser: saveUser,
                  saveAi: saveAi,
                  active: true,
                  fontType: UserPreferencesManager.FONT_TYPE_SYSTEM,
                  systemFontName: _systemFontNameFromPreset(preset),
                  customFontPath: '',
                ),
              );
            },
          )
        else if (source == _FontSourceKind.device)
          _SatinFontAssetTile(
            icon: Icons.text_fields_rounded,
            title: l10n.settingsAppearanceDeviceFonts,
            subtitle: hasDevice
                ? systemFontName
                : l10n.settingsAppearanceChooseDeviceFont,
            actionLabel: context.l10n.appUpdateChooseInstaller,
            actionIcon: Icons.text_fields_rounded,
            onAction: () => _pickSideDeviceFont(
              saveUser: saveUser,
              saveAi: saveAi,
              currentName: systemFontName,
            ),
          )
        else
          _SatinFontAssetTile(
            icon: Icons.folder_open_outlined,
            title: l10n.settingsAppearanceCustomFont,
            subtitle: _customFontLabel(l10n, hasFile ? customFontPath : null),
            actionLabel: context.l10n.localModelsHubImport,
            actionIcon: Icons.file_upload_outlined,
            onAction: () =>
                _pickSideCustomFont(saveUser: saveUser, saveAi: saveAi),
            clearTooltip: l10n.settingsAppearanceClearCustomFont,
            onClear: hasFile
                ? () {
                    unawaited(
                      _saveSideFont(
                        saveUser: saveUser,
                        saveAi: saveAi,
                        active: true,
                        fontType: UserPreferencesManager.FONT_TYPE_SYSTEM,
                        systemFontName:
                            UserPreferencesManager.SYSTEM_FONT_DEFAULT,
                        customFontPath: '',
                      ),
                    );
                  }
                : null,
          ),
      ],
    );
  }

  String? _specimenFontFamily(
    String fontType,
    String? systemFontName,
    String? customPath, {
    bool isCode = false,
  }) {
    if (fontType == UserPreferencesManager.FONT_TYPE_FILE ||
        fontType == UserPreferencesManager.FONT_TYPE_DEVICE) {
      final loaded = loadedCustomFontFamilyOrNull(customPath);
      if (loaded != null && loaded.isNotEmpty) {
        return loaded;
      }
      if (fontType == UserPreferencesManager.FONT_TYPE_DEVICE &&
          systemFontName != null &&
          systemFontName.isNotEmpty) {
        return systemFontName;
      }
    }
    if (isCode) {
      return 'Cascadia Mono';
    }
    return switch (systemFontName) {
      UserPreferencesManager.SYSTEM_FONT_SERIF => 'Georgia',
      UserPreferencesManager.SYSTEM_FONT_MONOSPACE => 'Cascadia Mono',
      _ => null,
    };
  }

  @override
  Widget build(BuildContext context) {
    final l10n = context.l10n;

    final snapshot = widget.snapshot;
    final themeController = widget.controller;
    final normalSource = _fontSource(snapshot.fontType);
    final codeSource = _fontSource(snapshot.codeFontType);
    final hasCustomFont =
        snapshot.fontType == UserPreferencesManager.FONT_TYPE_FILE &&
        snapshot.customFontPath != null &&
        snapshot.customFontPath!.isNotEmpty;
    final hasDeviceFont =
        snapshot.fontType == UserPreferencesManager.FONT_TYPE_DEVICE &&
        snapshot.systemFontName != null &&
        snapshot.systemFontName!.isNotEmpty;
    final hasCodeDeviceFont =
        snapshot.codeFontType == UserPreferencesManager.FONT_TYPE_DEVICE &&
        snapshot.codeFontSystemName != null &&
        snapshot.codeFontSystemName!.isNotEmpty;
    final hasCodeCustomFont =
        snapshot.codeFontType == UserPreferencesManager.FONT_TYPE_FILE &&
        snapshot.codeFontPath != null &&
        snapshot.codeFontPath!.isNotEmpty;

    final userActive = snapshot.bubbleUserUseCustomFont;
    final aiActive = snapshot.bubbleAiUseCustomFont;
    final bubbleEnabled = userActive || aiActive;
    final bubbleSplit =
        _editingSeparateFonts ||
        userActive != aiActive ||
        snapshot.bubbleUserFontType != snapshot.bubbleAiFontType ||
        snapshot.bubbleUserSystemFontName != snapshot.bubbleAiSystemFontName ||
        snapshot.bubbleUserCustomFontPath != snapshot.bubbleAiCustomFontPath;

    final normalFace = _specimenFontFamily(
      snapshot.fontType,
      snapshot.systemFontName,
      snapshot.customFontPath,
    );
    final codeFace = _specimenFontFamily(
      snapshot.codeFontType,
      snapshot.codeFontSystemName,
      snapshot.codeFontPath,
      isCode: true,
    );
    final bubbleFace = bubbleEnabled
        ? _specimenFontFamily(
            userActive
                ? snapshot.bubbleUserFontType
                : snapshot.bubbleAiFontType,
            userActive
                ? snapshot.bubbleUserSystemFontName
                : snapshot.bubbleAiSystemFontName,
            userActive
                ? snapshot.bubbleUserCustomFontPath
                : snapshot.bubbleAiCustomFontPath,
          )
        : normalFace;

    final codeSummary = codeSource == _FontSourceKind.system
        ? l10n.settingsAppearanceCodeFontBuiltin
        : hasCodeDeviceFont
        ? snapshot.codeFontSystemName!
        : _codeFontLabel(
            l10n,
            hasCodeCustomFont ? snapshot.codeFontPath : null,
          );
    final bubbleSummary = !bubbleEnabled
        ? context.l10n.uiAppearanceSettingsPanelBuild
        : bubbleSplit
        ? context.l10n.uiAppearanceSettingsPanelBuild2
        : context.l10n.uiAppearanceSettingsPanelBuild3;

    final Widget activeDetail = KeyedSubtree(
      key: ValueKey<_FontSection>(_section),
      child: _InlineInspectorDrawer(
        children: <Widget>[
          if (_section == _FontSection.normal) ...<Widget>[
            _AppearanceFieldBlock(
              label: context.l10n.uiAppearanceSettingsPanelLabel15,
              child: SatinSegmentedControl<_FontSourceKind>(
                value: normalSource,
                onChanged: (next) {
                  if (next == _FontSourceKind.system) {
                    unawaited(
                      themeController.saveThemeSettings(
                        fontType: UserPreferencesManager.FONT_TYPE_SYSTEM,
                        systemFontName: _systemFontNameFromPreset(
                          _fontFamilyPresetFromSnapshot(snapshot),
                        ),
                        useCustomFont: false,
                        customFontPath: '',
                      ),
                    );
                  } else if (next == _FontSourceKind.device) {
                    unawaited(
                      _pickDeviceFont(
                        context,
                        themeController,
                        snapshot.systemFontName,
                      ),
                    );
                  } else {
                    unawaited(_pickCustomFont(context, themeController));
                  }
                },
                items:
                    <({_FontSourceKind value, IconData? icon, String label})>[
                      (
                        value: _FontSourceKind.system,
                        icon: null,
                        label: context.l10n.uiAppearanceSettingsPanelLabel14,
                      ),
                      (
                        value: _FontSourceKind.device,
                        icon: null,
                        label: l10n.settingsAppearanceDeviceFonts,
                      ),
                      (
                        value: _FontSourceKind.file,
                        icon: null,
                        label: l10n.settingsAppearanceFontCustom,
                      ),
                    ],
              ),
            ),
            const SizedBox(height: 10),
            if (normalSource == _FontSourceKind.system)
              _FontFamilySelector(
                value: _fontFamilyPresetFromSnapshot(snapshot),
                onChanged: (value) {
                  unawaited(
                    themeController.saveThemeSettings(
                      fontType: UserPreferencesManager.FONT_TYPE_SYSTEM,
                      systemFontName: _systemFontNameFromPreset(value),
                      useCustomFont: false,
                      customFontPath: '',
                    ),
                  );
                },
              )
            else if (normalSource == _FontSourceKind.device)
              _SatinFontAssetTile(
                icon: Icons.font_download_outlined,
                title: l10n.settingsAppearanceDeviceFonts,
                subtitle: hasDeviceFont
                    ? snapshot.systemFontName!
                    : l10n.settingsAppearanceChooseDeviceFont,
                actionLabel: context.l10n.appUpdateChooseInstaller,
                actionIcon: Icons.text_fields_rounded,
                onAction: () => _pickDeviceFont(
                  context,
                  themeController,
                  snapshot.systemFontName,
                ),
              )
            else
              _SatinFontAssetTile(
                icon: Icons.folder_open_outlined,
                title: l10n.settingsAppearanceCustomFont,
                subtitle: _customFontLabel(
                  l10n,
                  hasCustomFont ? snapshot.customFontPath : null,
                ),
                actionLabel: context.l10n.localModelsHubImport,
                actionIcon: Icons.folder_open_outlined,
                onAction: () {
                  unawaited(_pickCustomFont(context, themeController));
                },
                clearTooltip: l10n.settingsAppearanceClearCustomFont,
                onClear: hasCustomFont
                    ? () {
                        unawaited(
                          themeController.saveThemeSettings(
                            useCustomFont: false,
                            fontType: UserPreferencesManager.FONT_TYPE_SYSTEM,
                            systemFontName:
                                UserPreferencesManager.SYSTEM_FONT_DEFAULT,
                            customFontPath: '',
                          ),
                        );
                      }
                    : null,
              ),
          ] else if (_section == _FontSection.code) ...<Widget>[
            _BodyText(l10n.settingsAppearanceCodeFontDescription),
            const SizedBox(height: 8),
            SatinSegmentedControl<_FontSourceKind>(
              value: codeSource,
              onChanged: (next) {
                if (next == _FontSourceKind.system) {
                  unawaited(
                    themeController.saveThemeSettings(
                      codeFontType: UserPreferencesManager.FONT_TYPE_SYSTEM,
                      codeFontSystemName: null,
                      codeFontPath: '',
                    ),
                  );
                } else if (next == _FontSourceKind.device) {
                  unawaited(_pickCodeDeviceFont(context, themeController));
                } else {
                  unawaited(_pickCodeCustomFont(context, themeController));
                }
              },
              items: <({_FontSourceKind value, IconData? icon, String label})>[
                (
                  value: _FontSourceKind.system,
                  icon: null,
                  label: l10n.settingsAppearanceCodeFontBuiltin,
                ),
                (
                  value: _FontSourceKind.device,
                  icon: null,
                  label: l10n.settingsAppearanceDeviceFonts,
                ),
                (
                  value: _FontSourceKind.file,
                  icon: null,
                  label: l10n.settingsAppearanceFontCustom,
                ),
              ],
            ),
            if (codeSource == _FontSourceKind.device) ...<Widget>[
              const SizedBox(height: 10),
              _SatinFontAssetTile(
                icon: Icons.text_fields_rounded,
                title: l10n.settingsAppearanceDeviceFonts,
                subtitle: hasCodeDeviceFont
                    ? snapshot.codeFontSystemName!
                    : l10n.settingsAppearanceChooseDeviceFont,
                actionLabel: context.l10n.appUpdateChooseInstaller,
                actionIcon: Icons.text_fields_rounded,
                onAction: () =>
                    unawaited(_pickCodeDeviceFont(context, themeController)),
              ),
            ] else if (codeSource == _FontSourceKind.file) ...<Widget>[
              const SizedBox(height: 10),
              _SatinFontAssetTile(
                icon: Icons.folder_open_outlined,
                title: l10n.settingsAppearanceCustomFont,
                subtitle: _codeFontLabel(
                  l10n,
                  hasCodeCustomFont ? snapshot.codeFontPath : null,
                ),
                actionLabel: context.l10n.localModelsHubImport,
                actionIcon: Icons.file_upload_outlined,
                onAction: () {
                  unawaited(_pickCodeCustomFont(context, themeController));
                },
                clearTooltip: l10n.settingsAppearanceClearCustomFont,
                onClear: hasCodeCustomFont
                    ? () {
                        unawaited(
                          themeController.saveThemeSettings(
                            codeFontType:
                                UserPreferencesManager.FONT_TYPE_SYSTEM,
                            codeFontSystemName: null,
                            codeFontPath: '',
                          ),
                        );
                      }
                    : null,
              ),
            ],
          ] else ...<Widget>[
            SatinSwitchTile(
              icon: Icons.font_download_outlined,
              title: l10n.settingsAppearanceEnableBubbleFont,
              value: bubbleEnabled,
              onChanged: (enable) {
                unawaited(
                  themeController.saveThemeSettings(
                    bubbleUserUseCustomFont: enable,
                    bubbleAiUseCustomFont: enable,
                  ),
                );
              },
            ),
            if (bubbleEnabled) ...<Widget>[
              const SizedBox(height: 8),
              SatinSwitchTile(
                icon: Icons.call_split_outlined,
                title: l10n.settingsAppearanceChatBodySplitSides,
                value: bubbleSplit,
                onChanged: (split) {
                  setState(() => _editingSeparateFonts = split);
                  if (split) return;
                  unawaited(
                    themeController.saveAppearanceFields(<String, Object?>{
                      'bubbleUserUseCustomFont': true,
                      'bubbleAiUseCustomFont': true,
                      if (userActive) ...{
                        'bubbleAiFontType': snapshot.bubbleUserFontType,
                        'bubbleAiSystemFontName':
                            snapshot.bubbleUserSystemFontName,
                        'bubbleAiCustomFontPath':
                            snapshot.bubbleUserCustomFontPath,
                      } else ...{
                        'bubbleUserFontType': snapshot.bubbleAiFontType,
                        'bubbleUserSystemFontName':
                            snapshot.bubbleAiSystemFontName,
                        'bubbleUserCustomFontPath':
                            snapshot.bubbleAiCustomFontPath,
                      },
                    }),
                  );
                },
              ),
              const SizedBox(height: 8),
              if (!bubbleSplit)
                _buildBubbleFontControls(
                  context: context,
                  l10n: l10n,

                  saveUser: true,
                  saveAi: true,
                  fontType: snapshot.bubbleUserFontType,
                  systemFontName: snapshot.bubbleUserSystemFontName,
                  customFontPath: snapshot.bubbleUserCustomFontPath,
                )
              else ...<Widget>[
                _SubGroupLabel(l10n.settingsAppearanceUserBubbleFont),
                const SizedBox(height: 6),
                _buildBubbleFontControls(
                  context: context,
                  l10n: l10n,

                  saveUser: true,
                  saveAi: false,
                  fontType: snapshot.bubbleUserFontType,
                  systemFontName: snapshot.bubbleUserSystemFontName,
                  customFontPath: snapshot.bubbleUserCustomFontPath,
                ),
                const SizedBox(height: 10),
                _SubGroupLabel(l10n.settingsAppearanceAiBubbleFont),
                const SizedBox(height: 6),
                _buildBubbleFontControls(
                  context: context,
                  l10n: l10n,

                  saveUser: false,
                  saveAi: true,
                  fontType: snapshot.bubbleAiFontType,
                  systemFontName: snapshot.bubbleAiSystemFontName,
                  customFontPath: snapshot.bubbleAiCustomFontPath,
                ),
              ],
            ] else ...<Widget>[
              const SizedBox(height: 8),
              _BodyText(l10n.settingsAppearanceChatBodyFontFollow),
            ],
          ],
        ],
      ),
    );

    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: <Widget>[
        Row(
          children: <Widget>[
            Expanded(
              child: _FontSpecimenCard(
                selected: _section == _FontSection.normal,
                title: l10n.settingsAppearanceNormalFontSection,
                subtitle: _fontFamilyLabel(l10n, snapshot),
                specimenText: 'Aa',
                fontFamily: normalFace,
                onTap: () => setState(() => _section = _FontSection.normal),
              ),
            ),
            const SizedBox(width: 7),
            Expanded(
              child: _FontSpecimenCard(
                selected: _section == _FontSection.code,
                title: l10n.settingsAppearanceCodeFontSection,
                subtitle: codeSummary,
                specimenText: '</>',
                fontFamily: codeFace,
                onTap: () => setState(() => _section = _FontSection.code),
              ),
            ),
            const SizedBox(width: 7),
            Expanded(
              child: _FontSpecimenCard(
                selected: _section == _FontSection.bubble,
                title: l10n.settingsAppearanceBubbleFontSection,
                subtitle: bubbleSummary,
                specimenText: 'Hi',
                fontFamily: bubbleFace,
                bubbleFrame: true,
                onTap: () => setState(() => _section = _FontSection.bubble),
              ),
            ),
          ],
        ),
        const SizedBox(height: 10),
        AnimatedSize(
          duration: const Duration(milliseconds: 220),
          curve: Curves.easeOutCubic,
          alignment: Alignment.topCenter,
          child: AnimatedSwitcher(
            duration: const Duration(milliseconds: 180),
            transitionBuilder: (child, animation) =>
                FadeTransition(opacity: animation, child: child),
            switchInCurve: Curves.easeOutCubic,
            switchOutCurve: Curves.easeInCubic,
            child: activeDetail,
          ),
        ),
      ],
    );
  }
}

class _FontSpecimenCard extends StatefulWidget {
  const _FontSpecimenCard({
    required this.selected,
    required this.title,
    required this.subtitle,
    required this.specimenText,
    this.fontFamily,
    this.bubbleFrame = false,
    required this.onTap,
  });

  final bool selected;
  final String title;
  final String subtitle;
  final String specimenText;
  final String? fontFamily;
  final bool bubbleFrame;
  final VoidCallback onTap;

  @override
  State<_FontSpecimenCard> createState() => _FontSpecimenCardState();
}

class _FontSpecimenCardState extends State<_FontSpecimenCard> {
  bool _hovered = false;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    final satin = ThemeSatinPalette.of(theme);
    final specimenColor = widget.selected
        ? scheme.primary
        : scheme.onSurface.withValues(alpha: 0.86);

    final specimen = Text(
      widget.specimenText,
      maxLines: 1,
      style: TextStyle(
        fontFamily: widget.fontFamily,
        fontSize: widget.bubbleFrame ? 14 : 18,
        fontWeight: OperitFontWeight.bold,
        height: 1.0,
        letterSpacing: widget.specimenText == '</>' ? -0.6 : 0.0,
        color: specimenColor,
      ),
    );

    return MouseRegion(
      cursor: SystemMouseCursors.click,
      onEnter: (_) => setState(() => _hovered = true),
      onExit: (_) => setState(() => _hovered = false),
      child: Material(
        color: widget.selected
            ? satin.primaryFill
            : (_hovered
                  ? satin.secondaryFill.withValues(alpha: 0.72)
                  : satin.trackFill),
        shape: RoundedRectangleBorder(
          borderRadius: BorderRadius.circular(11),
          side: BorderSide(
            color: widget.selected
                ? satin.primaryBorder
                : (_hovered
                      ? scheme.primary.withValues(alpha: 0.34)
                      : satin.trackBorder),
            width: widget.selected ? 1.05 : 0.85,
          ),
        ),
        clipBehavior: Clip.antiAlias,
        child: InkWell(
          onTap: widget.onTap,
          child: Padding(
            padding: const EdgeInsets.fromLTRB(8, 9, 8, 8),
            child: Column(
              mainAxisSize: MainAxisSize.min,
              children: <Widget>[
                SizedBox(
                  height: 28,
                  child: Center(
                    child: AnimatedScale(
                      scale: widget.selected ? 1.06 : (_hovered ? 1.03 : 1.0),
                      duration: const Duration(milliseconds: 170),
                      curve: Curves.easeOutBack,
                      child: widget.bubbleFrame
                          ? CustomPaint(
                              painter: _MiniBubbleFramePainter(
                                fillColor: scheme.primary.withValues(
                                  alpha: widget.selected ? 0.16 : 0.09,
                                ),
                                borderColor: specimenColor.withValues(
                                  alpha: 0.45,
                                ),
                              ),
                              child: Padding(
                                padding: const EdgeInsets.symmetric(
                                  horizontal: 9,
                                  vertical: 4,
                                ),
                                child: specimen,
                              ),
                            )
                          : specimen,
                    ),
                  ),
                ),
                const SizedBox(height: 5),
                Text(
                  widget.title,
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                  style: theme.textTheme.labelSmall?.copyWith(
                    fontSize: 11.5,
                    fontWeight: widget.selected
                        ? OperitFontWeight.bold
                        : OperitFontWeight.medium,
                    color: widget.selected
                        ? satin.primaryLabelColor
                        : scheme.onSurface,
                  ),
                ),
                const SizedBox(height: 1),
                Text(
                  widget.subtitle,
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                  style: theme.textTheme.labelSmall?.copyWith(
                    fontSize: 10,
                    color: scheme.onSurfaceVariant.withValues(alpha: 0.85),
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

class _MiniBubbleFramePainter extends CustomPainter {
  const _MiniBubbleFramePainter({
    required this.fillColor,
    required this.borderColor,
  });

  final Color fillColor;
  final Color borderColor;

  @override
  void paint(Canvas canvas, Size size) {
    final rrect = RRect.fromRectAndCorners(
      Rect.fromLTWH(0.5, 0.5, size.width - 1, size.height - 1),
      topLeft: const Radius.circular(7),
      topRight: const Radius.circular(7),
      bottomRight: const Radius.circular(7),
      bottomLeft: const Radius.circular(2.5),
    );
    canvas.drawRRect(rrect, Paint()..color = fillColor);
    canvas.drawRRect(
      rrect,
      Paint()
        ..color = borderColor
        ..style = PaintingStyle.stroke
        ..strokeWidth = 0.85,
    );
  }

  @override
  bool shouldRepaint(covariant _MiniBubbleFramePainter oldDelegate) =>
      oldDelegate.fillColor != fillColor ||
      oldDelegate.borderColor != borderColor;
}

class _SatinFontAssetTile extends StatefulWidget {
  const _SatinFontAssetTile({
    required this.icon,
    required this.title,
    required this.subtitle,
    required this.actionLabel,
    required this.actionIcon,
    required this.onAction,
    this.clearTooltip,
    this.onClear,
  });

  final IconData icon;
  final String title;
  final String subtitle;
  final String actionLabel;
  final IconData actionIcon;
  final VoidCallback onAction;
  final String? clearTooltip;
  final VoidCallback? onClear;

  @override
  State<_SatinFontAssetTile> createState() => _SatinFontAssetTileState();
}

class _SatinFontAssetTileState extends State<_SatinFontAssetTile> {
  bool _hovered = false;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    final satin = ThemeSatinPalette.of(theme);

    return MouseRegion(
      onEnter: (_) => setState(() => _hovered = true),
      onExit: (_) => setState(() => _hovered = false),
      child: Material(
        color: satin.trackFill,
        shape: RoundedRectangleBorder(
          borderRadius: BorderRadius.circular(10),
          side: BorderSide(
            color: _hovered
                ? scheme.primary.withValues(alpha: 0.34)
                : satin.trackBorder,
            width: 0.85,
          ),
        ),
        clipBehavior: Clip.antiAlias,
        child: Padding(
          padding: const EdgeInsets.fromLTRB(10, 8, 8, 8),
          child: Row(
            children: <Widget>[
              Container(
                width: 30,
                height: 30,
                decoration: BoxDecoration(
                  color: satin.secondaryFill,
                  borderRadius: BorderRadius.circular(8),
                  border: Border.all(color: satin.secondaryBorder, width: 0.8),
                ),
                child: Icon(widget.icon, size: 15, color: scheme.primary),
              ),
              const SizedBox(width: 9),
              Expanded(
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  mainAxisSize: MainAxisSize.min,
                  children: <Widget>[
                    Text(
                      widget.title,
                      maxLines: 1,
                      overflow: TextOverflow.ellipsis,
                      style: theme.textTheme.labelSmall?.copyWith(
                        fontSize: 11.5,
                        fontWeight: OperitFontWeight.medium,
                        color: scheme.onSurface,
                      ),
                    ),
                    const SizedBox(height: 1),
                    Text(
                      widget.subtitle,
                      maxLines: 1,
                      overflow: TextOverflow.ellipsis,
                      style: theme.textTheme.labelSmall?.copyWith(
                        fontSize: 10.5,
                        color: scheme.onSurfaceVariant,
                      ),
                    ),
                  ],
                ),
              ),
              const SizedBox(width: 6),
              _MediaDockChip(
                icon: widget.actionIcon,
                label: widget.actionLabel,
                emphasized: true,
                onTap: widget.onAction,
              ),
              if (widget.onClear != null) ...<Widget>[
                const SizedBox(width: 5),
                Tooltip(
                  message: widget.clearTooltip ?? '',
                  child: Material(
                    color: satin.secondaryFill,
                    shape: CircleBorder(
                      side: BorderSide(
                        color: satin.secondaryBorder,
                        width: 0.75,
                      ),
                    ),
                    clipBehavior: Clip.antiAlias,
                    child: InkWell(
                      onTap: widget.onClear,
                      child: SizedBox(
                        width: 25,
                        height: 25,
                        child: Icon(
                          Icons.close_rounded,
                          size: 13.5,
                          color: scheme.onSurfaceVariant,
                        ),
                      ),
                    ),
                  ),
                ),
              ],
            ],
          ),
        ),
      ),
    );
  }
}

String _customFontLabel(AppLocalizations l10n, String? fontPath) {
  if (fontPath == null || fontPath.isEmpty) {
    return l10n.settingsAppearanceFontDefault;
  }
  final normalized = fontPath.replaceAll('\\', '/');
  return normalized.substring(normalized.lastIndexOf('/') + 1);
}

String _fileNameOrNoneLabel(
  AppLocalizations l10n,
  String? imagePath,
  bool enabled,
) {
  if (!enabled || imagePath == null || imagePath.isEmpty) {
    return l10n.settingsAppearanceBackgroundNone;
  }
  final normalized = imagePath.replaceAll('\\', '/');
  return normalized.substring(normalized.lastIndexOf('/') + 1);
}

/// Uses the active scheme when saved seeds belong to a disabled palette.
({Color primary, Color secondary}) _editableThemeColors(
  BuildContext context,
  ThemePreferenceSnapshot snapshot,
) {
  final scheme = Theme.of(context).colorScheme;
  final useSeeds =
      snapshot.useCustomColors && snapshot.themePaletteJson == null;
  return (
    primary: useSeeds && snapshot.customPrimaryColor != null
        ? Color(snapshot.customPrimaryColor!)
        : scheme.primary,
    secondary: useSeeds && snapshot.customSecondaryColor != null
        ? Color(snapshot.customSecondaryColor!)
        : scheme.secondary,
  );
}

class _ThemeColorPresetSelector extends StatelessWidget {
  const _ThemeColorPresetSelector({
    required this.selectedId,
    required this.customColors,
    required this.onChanged,
    required this.onCustomTap,
  });

  final String selectedId;
  final ({Color primary, Color secondary}) customColors;
  final ValueChanged<ThemeColorPreset> onChanged;
  final VoidCallback onCustomTap;

  /// Shows coordinated M3 preset pairs in a tidy 3-column grid.
  @override
  Widget build(BuildContext context) {
    return _SwatchGrid(
      children: <Widget>[
        for (final preset in themeColorPresets)
          _ColorPresetTile(
            selected: selectedId == preset.id,
            semanticLabel: _themeColorPresetLabel(context, preset.id),
            label: Text(_themeColorPresetLabel(context, preset.id)),
            primaryColor: _themePresetScheme(context, preset).primary,
            secondaryColor: _themePresetScheme(context, preset).secondary,
            onTap: () => onChanged(preset),
          ),
        _ColorPresetTile(
          selected: selectedId == 'custom',
          semanticLabel: context.l10n.settingsAppearanceColorCustom,
          label: Text(context.l10n.settingsAppearanceColorCustom),
          primaryColor: customColors.primary,
          secondaryColor: customColors.secondary,
          onTap: onCustomTap,
        ),
      ],
    );
  }
}

/// Resolves swatches through the same palette path as the application.
ColorScheme _themePresetScheme(BuildContext context, ThemeColorPreset preset) =>
    operitColorScheme(
      Theme.of(context).brightness,
      ThemePreferenceSnapshot.fromJson({
        ...ThemePreferenceDefaults.snapshot.toJson(),
        'useCustomColors': preset.useCustomColors,
        'customPrimaryColor': preset.primaryColor,
        'customSecondaryColor': preset.secondaryColor,
      }),
    );

class _SwatchGrid extends StatelessWidget {
  const _SwatchGrid({required this.children});

  final List<Widget> children;

  @override
  Widget build(BuildContext context) {
    return LayoutBuilder(
      builder: (context, constraints) {
        const spacing = 8.0;
        final columns = constraints.maxWidth >= 240 ? 3 : 2;
        final tileWidth =
            (constraints.maxWidth - spacing * (columns - 1)) / columns;
        return Wrap(
          spacing: spacing,
          runSpacing: spacing,
          children: <Widget>[
            for (final child in children)
              SizedBox(width: tileWidth, child: child),
          ],
        );
      },
    );
  }
}

class _ColorPresetTile extends StatefulWidget {
  const _ColorPresetTile({
    required this.selected,
    required this.semanticLabel,
    required this.label,
    required this.primaryColor,
    required this.secondaryColor,
    required this.onTap,
  });

  final bool selected;
  final String semanticLabel;
  final Widget label;
  final Color primaryColor;
  final Color secondaryColor;
  final VoidCallback onTap;

  @override
  State<_ColorPresetTile> createState() => _ColorPresetTileState();
}

class _ColorPresetTileState extends State<_ColorPresetTile> {
  bool _hovered = false;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final colorScheme = theme.colorScheme;
    final satin = ThemeSatinPalette.of(theme);
    return Semantics(
      container: true,
      excludeSemantics: true,
      button: true,
      selected: widget.selected,
      inMutuallyExclusiveGroup: true,
      label: widget.semanticLabel,
      onTap: widget.onTap,
      child: MouseRegion(
        onEnter: (_) => setState(() => _hovered = true),
        onExit: (_) => setState(() => _hovered = false),
        child: Material(
          color: widget.selected
              ? satin.primaryFill
              : (_hovered
                    ? satin.secondaryFill.withValues(alpha: 0.96)
                    : satin.secondaryFill),
          shape: RoundedRectangleBorder(
            borderRadius: BorderRadius.circular(11.5),
            side: BorderSide(
              color: widget.selected
                  ? satin.primaryBorder
                  : (_hovered
                        ? colorScheme.primary.withValues(alpha: 0.28)
                        : satin.secondaryBorder),
              width: widget.selected ? 1.15 : 0.8,
            ),
          ),
          clipBehavior: Clip.antiAlias,
          child: InkWell(
            excludeFromSemantics: true,
            onTap: widget.onTap,
            child: Padding(
              padding: const EdgeInsets.symmetric(horizontal: 6, vertical: 9),
              child: Column(
                mainAxisSize: MainAxisSize.min,
                children: <Widget>[
                  AnimatedScale(
                    scale: widget.selected ? 1.05 : (_hovered ? 1.03 : 1.0),
                    duration: const Duration(milliseconds: 180),
                    curve: Curves.easeOutBack,
                    child: _SplitColorCircle(
                      selected: widget.selected,
                      primaryColor: widget.primaryColor,
                      secondaryColor: widget.secondaryColor,
                    ),
                  ),
                  const SizedBox(height: 7),
                  DefaultTextStyle.merge(
                    textAlign: TextAlign.center,
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                    style: theme.textTheme.labelSmall?.copyWith(
                      color: widget.selected
                          ? satin.primaryLabelColor
                          : colorScheme.onSurfaceVariant,
                      fontWeight: widget.selected
                          ? OperitFontWeight.bold
                          : OperitFontWeight.medium,
                    ),
                    child: widget.label,
                  ),
                ],
              ),
            ),
          ),
        ),
      ),
    );
  }
}

class _SplitColorCircle extends StatelessWidget {
  const _SplitColorCircle({
    required this.selected,
    required this.primaryColor,
    required this.secondaryColor,
  });

  final bool selected;
  final Color primaryColor;
  final Color secondaryColor;

  @override
  Widget build(BuildContext context) {
    final colorScheme = Theme.of(context).colorScheme;
    return SizedBox(
      width: 48,
      height: 48,
      child: Stack(
        clipBehavior: Clip.none,
        children: <Widget>[
          AnimatedContainer(
            duration: const Duration(milliseconds: 180),
            curve: Curves.easeOutCubic,
            width: 48,
            height: 48,
            padding: const EdgeInsets.all(3),
            decoration: BoxDecoration(
              shape: BoxShape.circle,
              border: Border.all(
                width: selected ? 1.8 : 1.0,
                color: selected
                    ? colorScheme.primary
                    : colorScheme.outlineVariant.withValues(alpha: 0.56),
              ),
              boxShadow: selected
                  ? <BoxShadow>[
                      BoxShadow(
                        blurRadius: 12,
                        offset: const Offset(0, 3),
                        color: primaryColor.withValues(alpha: 0.24),
                      ),
                    ]
                  : const <BoxShadow>[],
            ),
            child: ClipOval(
              child: Stack(
                fit: StackFit.expand,
                children: <Widget>[
                  DecoratedBox(
                    decoration: BoxDecoration(
                      gradient: LinearGradient(
                        begin: Alignment.topLeft,
                        end: Alignment.bottomRight,
                        colors: <Color>[
                          primaryColor,
                          primaryColor,
                          secondaryColor,
                          secondaryColor,
                        ],
                        stops: const <double>[0, 0.5, 0.5, 1],
                      ),
                    ),
                    child: const SizedBox.expand(),
                  ),
                  IgnorePointer(
                    child: CustomPaint(
                      painter: _OrbSpecularPainter(
                        seamColor: Colors.white.withValues(alpha: 0.22),
                      ),
                    ),
                  ),
                ],
              ),
            ),
          ),
          Positioned(
            right: -1,
            bottom: -1,
            child: AnimatedScale(
              scale: selected ? 1.0 : 0.0,
              duration: const Duration(milliseconds: 180),
              curve: Curves.easeOutBack,
              child: Container(
                width: 17,
                height: 17,
                decoration: BoxDecoration(
                  color: colorScheme.primary,
                  shape: BoxShape.circle,
                  border: Border.all(color: colorScheme.surface, width: 1.6),
                ),
                child: Icon(
                  Icons.check_rounded,
                  size: 10.5,
                  color: colorScheme.onPrimary,
                ),
              ),
            ),
          ),
        ],
      ),
    );
  }
}

class _OrbSpecularPainter extends CustomPainter {
  const _OrbSpecularPainter({required this.seamColor});

  final Color seamColor;

  @override
  void paint(Canvas canvas, Size size) {
    final sheenPaint = Paint()
      ..shader = ui.Gradient.linear(
        Offset.zero,
        Offset(size.width * 0.6, size.height * 0.6),
        <Color>[Colors.white.withValues(alpha: 0.20), Colors.transparent],
      );
    canvas.drawRect(Offset.zero & size, sheenPaint);
    final seamPaint = Paint()
      ..color = seamColor
      ..strokeWidth = 0.85;
    canvas.drawLine(Offset(0, size.height), Offset(size.width, 0), seamPaint);
  }

  @override
  bool shouldRepaint(covariant _OrbSpecularPainter oldDelegate) =>
      oldDelegate.seamColor != seamColor;
}

String _themeColorPresetLabel(BuildContext context, String id) {
  final l10n = context.l10n;
  return switch (id) {
    'default' => l10n.settingsAppearanceColorDefault,
    'sky' => l10n.settingsAppearanceColorSky,
    'matcha' => l10n.settingsAppearanceColorMatcha,
    'ember' => l10n.settingsAppearanceColorEmber,
    'rose' => l10n.settingsAppearanceColorRose,
    'custom' => l10n.settingsAppearanceColorCustom,
    _ => id,
  };
}

enum _AvatarShapePreset { circle, square }

class _AvatarShapeSelector extends StatelessWidget {
  const _AvatarShapeSelector({
    required this.value,
    required this.onChanged,
    this.compact = false,
  });

  final _AvatarShapePreset value;
  final ValueChanged<_AvatarShapePreset> onChanged;
  final bool compact;

  @override
  Widget build(BuildContext context) {
    final l10n = context.l10n;
    return SatinSegmentedControl<_AvatarShapePreset>(
      compact: compact,
      value: value,
      onChanged: onChanged,
      items: <({_AvatarShapePreset value, IconData? icon, String label})>[
        (
          value: _AvatarShapePreset.circle,
          icon: Icons.circle_outlined,
          label: l10n.settingsAppearanceAvatarShapeCircle,
        ),
        (
          value: _AvatarShapePreset.square,
          icon: Icons.crop_square_outlined,
          label: l10n.settingsAppearanceAvatarShapeSquare,
        ),
      ],
    );
  }
}

_AvatarShapePreset _avatarShapeFromSnapshot(String avatarShape) {
  return avatarShape == UserPreferencesManager.AVATAR_SHAPE_SQUARE
      ? _AvatarShapePreset.square
      : _AvatarShapePreset.circle;
}

String _avatarShapeValue(_AvatarShapePreset value) {
  return switch (value) {
    _AvatarShapePreset.circle => UserPreferencesManager.AVATAR_SHAPE_CIRCLE,
    _AvatarShapePreset.square => UserPreferencesManager.AVATAR_SHAPE_SQUARE,
  };
}

class _MessageStyleSelector extends StatelessWidget {
  const _MessageStyleSelector({
    required this.value,
    required this.onChanged,
    this.compact = false,
    this.showIcons = true,
  });

  final String value;
  final ValueChanged<String> onChanged;
  final bool compact;
  final bool showIcons;

  @override
  Widget build(BuildContext context) {
    final l10n = context.l10n;
    return SatinSegmentedControl<String>(
      compact: compact,
      value: value,
      onChanged: onChanged,
      leadingBuilder: (itemValue, selected, color) => _MiniStyleGlyph(
        isBubble: itemValue == UserPreferencesManager.CHAT_STYLE_BUBBLE,
        color: color,
      ),
      items: <({String value, IconData? icon, String label})>[
        (
          value: UserPreferencesManager.CHAT_STYLE_CURSOR,
          icon: showIcons ? Icons.terminal_outlined : null,
          label: l10n.settingsAppearanceMessageStyleClean,
        ),
        (
          value: UserPreferencesManager.CHAT_STYLE_BUBBLE,
          icon: showIcons ? Icons.chat_bubble_outline : null,
          label: l10n.settingsAppearanceMessageStyleCard,
        ),
      ],
    );
  }
}

class _MiniStyleGlyph extends StatelessWidget {
  const _MiniStyleGlyph({required this.isBubble, required this.color});

  final bool isBubble;
  final Color color;

  @override
  Widget build(BuildContext context) {
    return SizedBox(
      width: 13,
      height: 11,
      child: CustomPaint(
        painter: _MiniStyleGlyphPainter(isBubble: isBubble, color: color),
      ),
    );
  }
}

class _MiniStyleGlyphPainter extends CustomPainter {
  const _MiniStyleGlyphPainter({required this.isBubble, required this.color});

  final bool isBubble;
  final Color color;

  @override
  void paint(Canvas canvas, Size size) {
    final strokePaint = Paint()
      ..color = color
      ..style = PaintingStyle.stroke
      ..strokeWidth = 1.2
      ..strokeCap = StrokeCap.round
      ..strokeJoin = StrokeJoin.round;

    if (isBubble) {
      final rrect = RRect.fromRectAndCorners(
        Rect.fromLTWH(0.8, 1.0, size.width - 1.6, size.height - 2.4),
        topLeft: const Radius.circular(3.5),
        topRight: const Radius.circular(3.5),
        bottomRight: const Radius.circular(3.5),
        bottomLeft: const Radius.circular(1.2),
      );
      canvas.drawRRect(rrect, strokePaint);
      canvas.drawLine(
        Offset(3.5, size.height * 0.44),
        Offset(size.width - 4.0, size.height * 0.44),
        strokePaint..strokeWidth = 1.1,
      );
    } else {
      // Prompt chevron + clean command lines
      final path = Path()
        ..moveTo(1.2, 2.2)
        ..lineTo(3.8, 4.4)
        ..lineTo(1.2, 6.6);
      canvas.drawPath(path, strokePaint);
      canvas.drawLine(
        Offset(5.5, 4.4),
        Offset(size.width - 1.0, 4.4),
        strokePaint,
      );
      canvas.drawLine(
        Offset(1.2, size.height - 1.6),
        Offset(size.width * 0.72, size.height - 1.6),
        strokePaint..color = color.withValues(alpha: 0.65),
      );
    }
  }

  @override
  bool shouldRepaint(covariant _MiniStyleGlyphPainter oldDelegate) =>
      oldDelegate.isBubble != isBubble || oldDelegate.color != color;
}

class _InputStyleSelector extends StatelessWidget {
  const _InputStyleSelector({required this.value, required this.onChanged});

  final String value;
  final ValueChanged<String> onChanged;

  /// Builds the segmented control for input style choices.
  @override
  Widget build(BuildContext context) {
    final l10n = context.l10n;
    return SatinSegmentedControl<String>(
      value: value,
      onChanged: onChanged,
      items: <({String value, IconData? icon, String label})>[
        (
          value: UserPreferencesManager.INPUT_STYLE_CLASSIC,
          icon: Icons.chat_outlined,
          label: l10n.settingsAppearanceInputStyleClassic,
        ),
        (
          value: UserPreferencesManager.INPUT_STYLE_AGENT,
          icon: Icons.hub_outlined,
          label: l10n.settingsAppearanceInputStyleAgent,
        ),
      ],
    );
  }
}

/// Validates and returns the stored input style value.
String _inputStyleValue(String value) {
  return switch (value) {
    UserPreferencesManager.INPUT_STYLE_CLASSIC =>
      UserPreferencesManager.INPUT_STYLE_CLASSIC,
    UserPreferencesManager.INPUT_STYLE_AGENT =>
      UserPreferencesManager.INPUT_STYLE_AGENT,
    _ => throw FormatException('invalid input style preference: $value'),
  };
}

enum _MessageColorPreset { theme, sky, matcha, ink, custom }

class _MessageColorPresetValues {
  const _MessageColorPresetValues({
    required this.cursorUserBubbleColor,
    required this.bubbleUserBubbleColor,
    required this.bubbleAiBubbleColor,
    required this.bubbleUserTextColor,
    required this.bubbleAiTextColor,
  });

  final int cursorUserBubbleColor;
  final int bubbleUserBubbleColor;
  final int bubbleAiBubbleColor;
  final int bubbleUserTextColor;
  final int bubbleAiTextColor;
}

const Map<_MessageColorPreset, _MessageColorPresetValues>
_messageColorPresetValues = <_MessageColorPreset, _MessageColorPresetValues>{
  _MessageColorPreset.sky: _MessageColorPresetValues(
    cursorUserBubbleColor: 0xFFE3F2FD,
    bubbleUserBubbleColor: 0xFFE3F2FD,
    bubbleAiBubbleColor: 0xFFF4F8FF,
    bubbleUserTextColor: 0xFF0F2F43,
    bubbleAiTextColor: 0xFF17212F,
  ),
  _MessageColorPreset.matcha: _MessageColorPresetValues(
    cursorUserBubbleColor: 0xFFE7F5E9,
    bubbleUserBubbleColor: 0xFFE7F5E9,
    bubbleAiBubbleColor: 0xFFFFF7E6,
    bubbleUserTextColor: 0xFF17351F,
    bubbleAiTextColor: 0xFF2F2718,
  ),
  _MessageColorPreset.ink: _MessageColorPresetValues(
    cursorUserBubbleColor: 0xFF253142,
    bubbleUserBubbleColor: 0xFF253142,
    bubbleAiBubbleColor: 0xFF111827,
    bubbleUserTextColor: 0xFFF8FAFC,
    bubbleAiTextColor: 0xFFF8FAFC,
  ),
};

const List<_MessageColorPreset> _messageColorPresetChoices =
    <_MessageColorPreset>[
      _MessageColorPreset.theme,
      _MessageColorPreset.sky,
      _MessageColorPreset.matcha,
      _MessageColorPreset.ink,
    ];

class _MessageColorPresetSelector extends StatelessWidget {
  const _MessageColorPresetSelector({
    required this.value,
    this.customPrimaryColor,
    this.customSecondaryColor,
    required this.onChanged,
    required this.onCustomTap,
  });

  final _MessageColorPreset value;
  final Color? customPrimaryColor;
  final Color? customSecondaryColor;
  final ValueChanged<_MessageColorPreset> onChanged;
  final VoidCallback onCustomTap;

  @override
  Widget build(BuildContext context) {
    final l10n = context.l10n;

    final items = <Widget>[
      for (final preset in _messageColorPresetChoices)
        _MessageColorPresetPill(
          selected: value == preset,
          label: _messageColorPresetName(l10n, preset),
          tooltip: _messageColorPresetName(l10n, preset),
          primaryColor: _messagePresetPrimaryColor(context, preset),
          secondaryColor: _messagePresetSecondaryColor(context, preset),
          onTap: () => onChanged(preset),
        ),
      _MessageColorPresetPill(
        selected: value == _MessageColorPreset.custom,
        label: _messageColorPresetName(l10n, _MessageColorPreset.custom),
        tooltip: _messageColorPresetName(l10n, _MessageColorPreset.custom),
        primaryColor: customPrimaryColor ?? _customPresetPrimaryPreviewColor,
        secondaryColor:
            customSecondaryColor ?? _customPresetSecondaryPreviewColor,
        onTap: onCustomTap,
      ),
    ];

    return LayoutBuilder(
      builder: (context, constraints) {
        if (constraints.maxWidth >= 290) {
          return Row(
            children: <Widget>[
              for (var i = 0; i < items.length; i++) ...<Widget>[
                if (i > 0) const SizedBox(width: 6),
                Expanded(child: items[i]),
              ],
            ],
          );
        }
        const spacing = 6.0;
        final tileWidth = (constraints.maxWidth - spacing * 2) / 3;
        return Wrap(
          spacing: spacing,
          runSpacing: spacing,
          children: <Widget>[
            for (final item in items) SizedBox(width: tileWidth, child: item),
          ],
        );
      },
    );
  }
}

class _MessageColorPresetPill extends StatefulWidget {
  const _MessageColorPresetPill({
    required this.selected,
    required this.label,
    required this.tooltip,
    required this.primaryColor,
    required this.secondaryColor,
    required this.onTap,
  });

  final bool selected;
  final String label;
  final String tooltip;
  final Color primaryColor;
  final Color secondaryColor;
  final VoidCallback onTap;

  @override
  State<_MessageColorPresetPill> createState() =>
      _MessageColorPresetPillState();
}

class _MessageColorPresetPillState extends State<_MessageColorPresetPill> {
  bool _hovered = false;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    final satin = ThemeSatinPalette.of(theme);

    return Tooltip(
      message: widget.tooltip,
      child: MouseRegion(
        onEnter: (_) => setState(() => _hovered = true),
        onExit: (_) => setState(() => _hovered = false),
        child: Material(
          color: widget.selected ? satin.primaryFill : satin.trackFill,
          shape: RoundedRectangleBorder(
            borderRadius: BorderRadius.circular(10),
            side: BorderSide(
              color: widget.selected
                  ? satin.primaryBorder
                  : (_hovered
                        ? scheme.primary.withValues(alpha: 0.28)
                        : satin.trackBorder),
              width: widget.selected ? 1.05 : 0.85,
            ),
          ),
          clipBehavior: Clip.antiAlias,
          child: InkWell(
            onTap: widget.onTap,
            child: SizedBox(
              height: 62,
              child: Padding(
                padding: const EdgeInsets.symmetric(horizontal: 4, vertical: 7),
                child: Column(
                  mainAxisAlignment: MainAxisAlignment.center,
                  children: <Widget>[
                    AnimatedScale(
                      scale: widget.selected ? 1.06 : (_hovered ? 1.04 : 1.0),
                      duration: const Duration(milliseconds: 160),
                      curve: Curves.easeOutBack,
                      child: SizedBox(
                        width: 28,
                        height: 28,
                        child: Stack(
                          clipBehavior: Clip.none,
                          children: <Widget>[
                            AnimatedContainer(
                              duration: const Duration(milliseconds: 160),
                              curve: Curves.easeOutCubic,
                              width: 28,
                              height: 28,
                              padding: const EdgeInsets.all(2),
                              decoration: BoxDecoration(
                                shape: BoxShape.circle,
                                border: Border.all(
                                  width: widget.selected ? 1.6 : 0.9,
                                  color: widget.selected
                                      ? scheme.primary
                                      : scheme.outlineVariant.withValues(
                                          alpha: 0.65,
                                        ),
                                ),
                              ),
                              child: ClipOval(
                                child: DecoratedBox(
                                  decoration: BoxDecoration(
                                    gradient: LinearGradient(
                                      begin: Alignment.topLeft,
                                      end: Alignment.bottomRight,
                                      colors: <Color>[
                                        widget.primaryColor,
                                        widget.secondaryColor,
                                      ],
                                      stops: const <double>[0.49, 0.51],
                                    ),
                                  ),
                                ),
                              ),
                            ),
                            Positioned(
                              right: -1,
                              bottom: -1,
                              child: AnimatedScale(
                                scale: widget.selected ? 1.0 : 0.0,
                                duration: const Duration(milliseconds: 160),
                                curve: Curves.easeOutBack,
                                child: Container(
                                  width: 12,
                                  height: 12,
                                  decoration: BoxDecoration(
                                    color: scheme.primary,
                                    shape: BoxShape.circle,
                                    border: Border.all(
                                      color: scheme.surface,
                                      width: 1.2,
                                    ),
                                  ),
                                  child: Icon(
                                    Icons.check_rounded,
                                    size: 7.5,
                                    color: scheme.onPrimary,
                                  ),
                                ),
                              ),
                            ),
                          ],
                        ),
                      ),
                    ),
                    const SizedBox(height: 5),
                    Text(
                      widget.label,
                      maxLines: 1,
                      overflow: TextOverflow.ellipsis,
                      textAlign: TextAlign.center,
                      style: theme.textTheme.labelSmall?.copyWith(
                        fontSize: 10.5,
                        height: 1.15,
                        fontWeight: widget.selected
                            ? OperitFontWeight.bold
                            : OperitFontWeight.medium,
                        color: widget.selected
                            ? satin.primaryLabelColor
                            : scheme.onSurfaceVariant,
                      ),
                    ),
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

Color _messagePresetPrimaryColor(
  BuildContext context,
  _MessageColorPreset preset,
) {
  final colorScheme = Theme.of(context).colorScheme;
  return switch (preset) {
    _MessageColorPreset.theme => colorScheme.primaryContainer,
    _MessageColorPreset.custom => _customPresetPrimaryPreviewColor,
    _ => Color(_messageColorPresetValues[preset]!.bubbleUserBubbleColor),
  };
}

Color _messagePresetSecondaryColor(
  BuildContext context,
  _MessageColorPreset preset,
) {
  final colorScheme = Theme.of(context).colorScheme;
  return switch (preset) {
    _MessageColorPreset.theme => colorScheme.surfaceContainerHighest,
    _MessageColorPreset.custom => _customPresetSecondaryPreviewColor,
    _ => Color(_messageColorPresetValues[preset]!.bubbleAiBubbleColor),
  };
}

Future<void> _applyMessageColorPreset(
  OperitThemeController themeController,
  _MessageColorPreset preset,
) async {
  if (preset == _MessageColorPreset.theme) {
    return themeController.resetMessageColorSettings();
  }
  final values = _messageColorPresetValues[preset]!;
  await themeController.saveThemeSettings(
    cursorUserBubbleColor: values.cursorUserBubbleColor,
    bubbleUserBubbleColor: values.bubbleUserBubbleColor,
    bubbleAiBubbleColor: values.bubbleAiBubbleColor,
    bubbleUserTextColor: values.bubbleUserTextColor,
    bubbleAiTextColor: values.bubbleAiTextColor,
  );
}

class _InlineThemeColorDrawer extends StatelessWidget {
  const _InlineThemeColorDrawer({
    required this.colors,
    required this.themeController,
  });

  final ({Color primary, Color secondary}) colors;
  final OperitThemeController themeController;

  Future<void> _pickPrimary(
    BuildContext context,
    AppLocalizations l10n,
    Color primaryColor,
    Color secondaryColor,
  ) async {
    final picked = await _showSingleColorPickerDialog(
      context,
      title: l10n.settingsAppearancePrimaryColor,
      initialColor: primaryColor,
    );
    if (picked == null || picked.toARGB32() == primaryColor.toARGB32()) return;
    await themeController.saveThemeSettings(
      useCustomColors: true,
      customPrimaryColor: picked.toARGB32(),
      customSecondaryColor: secondaryColor.toARGB32(),
    );
  }

  Future<void> _pickSecondary(
    BuildContext context,
    AppLocalizations l10n,
    Color primaryColor,
    Color secondaryColor,
  ) async {
    final picked = await _showSingleColorPickerDialog(
      context,
      title: l10n.settingsAppearanceSecondaryColor,
      initialColor: secondaryColor,
    );
    if (picked == null || picked.toARGB32() == secondaryColor.toARGB32()) {
      return;
    }
    await themeController.saveThemeSettings(
      useCustomColors: true,
      customPrimaryColor: primaryColor.toARGB32(),
      customSecondaryColor: picked.toARGB32(),
    );
  }

  @override
  Widget build(BuildContext context) {
    final l10n = context.l10n;
    final primaryColor = colors.primary;
    final secondaryColor = colors.secondary;
    final primaryTile = _CompactColorChipCard(
      label: l10n.settingsAppearancePrimaryColor,
      color: primaryColor,
      onTap: () => _pickPrimary(context, l10n, primaryColor, secondaryColor),
    );
    final secondaryTile = _CompactColorChipCard(
      label: l10n.settingsAppearanceSecondaryColor,
      color: secondaryColor,
      onTap: () => _pickSecondary(context, l10n, primaryColor, secondaryColor),
    );

    return _InlineInspectorDrawer(
      children: <Widget>[
        LayoutBuilder(
          builder: (context, constraints) {
            if (constraints.maxWidth >= 256) {
              return Row(
                children: <Widget>[
                  Expanded(child: primaryTile),
                  const SizedBox(width: 8),
                  Expanded(child: secondaryTile),
                ],
              );
            }
            return Column(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: <Widget>[
                primaryTile,
                const SizedBox(height: 6),
                secondaryTile,
              ],
            );
          },
        ),
      ],
    );
  }
}

class _CompactColorChipCard extends StatefulWidget {
  const _CompactColorChipCard({
    required this.label,
    required this.color,
    required this.onTap,
  });

  final String label;
  final Color color;
  final VoidCallback onTap;

  @override
  State<_CompactColorChipCard> createState() => _CompactColorChipCardState();
}

class _CompactColorChipCardState extends State<_CompactColorChipCard> {
  bool _hovered = false;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    final satin = ThemeSatinPalette.of(theme);

    return Semantics(
      container: true,
      button: true,
      label: widget.label,
      value: _hexColorText(widget.color),
      onTap: widget.onTap,
      excludeSemantics: true,
      child: MouseRegion(
        onEnter: (_) => setState(() => _hovered = true),
        onExit: (_) => setState(() => _hovered = false),
        child: Material(
          color: _hovered
              ? satin.primaryFill.withValues(alpha: 0.48)
              : satin.secondaryFill.withValues(alpha: 0.72),
          shape: RoundedRectangleBorder(
            borderRadius: BorderRadius.circular(9.5),
            side: BorderSide(
              color: _hovered
                  ? scheme.primary.withValues(alpha: 0.42)
                  : satin.secondaryBorder,
              width: 0.85,
            ),
          ),
          clipBehavior: Clip.antiAlias,
          child: InkWell(
            onTap: widget.onTap,
            child: Padding(
              padding: const EdgeInsets.symmetric(horizontal: 9, vertical: 8),
              child: Row(
                children: <Widget>[
                  AnimatedScale(
                    scale: _hovered ? 1.07 : 1.0,
                    duration: const Duration(milliseconds: 160),
                    curve: Curves.easeOutBack,
                    child: DecoratedBox(
                      decoration: BoxDecoration(
                        color: widget.color,
                        borderRadius: BorderRadius.circular(8),
                        border: Border.all(
                          color: Colors.white.withValues(alpha: 0.22),
                          width: 0.9,
                        ),
                      ),
                      child: const SizedBox(width: 26, height: 26),
                    ),
                  ),
                  const SizedBox(width: 9),
                  Expanded(
                    child: Column(
                      crossAxisAlignment: CrossAxisAlignment.start,
                      mainAxisSize: MainAxisSize.min,
                      children: <Widget>[
                        Text(
                          widget.label,
                          maxLines: 1,
                          overflow: TextOverflow.ellipsis,
                          style: theme.textTheme.labelSmall?.copyWith(
                            fontSize: 11.5,
                            fontWeight: OperitFontWeight.medium,
                            color: scheme.onSurface,
                          ),
                        ),
                        const SizedBox(height: 1),
                        Text(
                          _hexColorText(widget.color),
                          maxLines: 1,
                          overflow: TextOverflow.ellipsis,
                          style: theme.textTheme.labelSmall?.copyWith(
                            fontSize: 10.5,
                            color: scheme.onSurfaceVariant,
                            fontFeatures: const <FontFeature>[
                              FontFeature.tabularFigures(),
                            ],
                          ),
                        ),
                      ],
                    ),
                  ),
                  Icon(
                    Icons.tune_rounded,
                    size: 13.5,
                    color: _hovered
                        ? scheme.primary
                        : scheme.onSurfaceVariant.withValues(alpha: 0.72),
                  ),
                ],
              ),
            ),
          ),
        ),
      ),
    );
  }
}

class _InlineMessageColorDrawer extends StatelessWidget {
  const _InlineMessageColorDrawer({
    required this.snapshot,
    required this.themeController,
  });

  final ThemePreferenceSnapshot snapshot;
  final OperitThemeController themeController;

  @override
  Widget build(BuildContext context) {
    final l10n = context.l10n;
    final scheme = Theme.of(context).colorScheme;
    final cursorUserColor = Color(
      snapshot.cursorUserBubbleColor ?? scheme.primaryContainer.toARGB32(),
    );
    final userBubbleColor = Color(
      snapshot.bubbleUserBubbleColor ?? scheme.primaryContainer.toARGB32(),
    );
    final aiBubbleColor = Color(
      snapshot.bubbleAiBubbleColor ?? scheme.surfaceContainerHighest.toARGB32(),
    );
    final userTextColor = Color(
      snapshot.bubbleUserTextColor ?? scheme.onPrimaryContainer.toARGB32(),
    );
    final aiTextColor = Color(
      snapshot.bubbleAiTextColor ?? scheme.onSurface.toARGB32(),
    );

    final tiles = <Widget>[
      _BubbleColorChipTile(
        label: l10n.settingsAppearanceCursorUserBubbleColor,
        color: cursorUserColor,
        onTap: () async {
          final picked = await _showSingleColorPickerDialog(
            context,
            title: l10n.settingsAppearanceCursorUserBubbleColor,
            initialColor: cursorUserColor,
          );
          if (picked == null) return;
          await themeController.saveThemeSettings(
            cursorUserBubbleColor: picked.toARGB32(),
          );
        },
      ),
      _BubbleColorChipTile(
        label: l10n.settingsAppearanceUserBubbleColor,
        color: userBubbleColor,
        onTap: () async {
          final picked = await _showSingleColorPickerDialog(
            context,
            title: l10n.settingsAppearanceUserBubbleColor,
            initialColor: userBubbleColor,
          );
          if (picked == null) return;
          await themeController.saveThemeSettings(
            bubbleUserBubbleColor: picked.toARGB32(),
          );
        },
      ),
      _BubbleColorChipTile(
        label: l10n.settingsAppearanceAiBubbleColor,
        color: aiBubbleColor,
        onTap: () async {
          final picked = await _showSingleColorPickerDialog(
            context,
            title: l10n.settingsAppearanceAiBubbleColor,
            initialColor: aiBubbleColor,
          );
          if (picked == null) return;
          await themeController.saveThemeSettings(
            bubbleAiBubbleColor: picked.toARGB32(),
          );
        },
      ),
      _BubbleColorChipTile(
        label: l10n.settingsAppearanceUserTextColor,
        color: userTextColor,
        onTap: () async {
          final picked = await _showSingleColorPickerDialog(
            context,
            title: l10n.settingsAppearanceUserTextColor,
            initialColor: userTextColor,
          );
          if (picked == null) return;
          await themeController.saveThemeSettings(
            bubbleUserTextColor: picked.toARGB32(),
          );
        },
      ),
      _BubbleColorChipTile(
        label: l10n.settingsAppearanceAiTextColor,
        color: aiTextColor,
        onTap: () async {
          final picked = await _showSingleColorPickerDialog(
            context,
            title: l10n.settingsAppearanceAiTextColor,
            initialColor: aiTextColor,
          );
          if (picked == null) return;
          await themeController.saveThemeSettings(
            bubbleAiTextColor: picked.toARGB32(),
          );
        },
      ),
    ];

    return LayoutBuilder(
      builder: (context, constraints) {
        const spacing = 6.0;
        final cols = constraints.maxWidth >= 270 ? 2 : 1;
        final itemWidth = (constraints.maxWidth - spacing * (cols - 1)) / cols;
        return Wrap(
          spacing: spacing,
          runSpacing: spacing,
          children: <Widget>[
            for (final tile in tiles) SizedBox(width: itemWidth, child: tile),
          ],
        );
      },
    );
  }
}

class _BubbleColorChipTile extends StatelessWidget {
  const _BubbleColorChipTile({
    required this.label,
    required this.color,
    required this.onTap,
  });

  final String label;
  final Color color;
  final VoidCallback onTap;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    final satin = ThemeSatinPalette.of(theme);

    return Semantics(
      container: true,
      button: true,
      label: label,
      value: _hexColorText(color),
      onTap: onTap,
      excludeSemantics: true,
      child: Material(
        color: satin.trackFill,
        shape: RoundedRectangleBorder(
          borderRadius: BorderRadius.circular(9.5),
          side: BorderSide(color: satin.trackBorder, width: 0.8),
        ),
        clipBehavior: Clip.antiAlias,
        child: InkWell(
          onTap: onTap,
          child: SizedBox(
            height: 42,
            child: Padding(
              padding: const EdgeInsets.symmetric(horizontal: 9),
              child: Row(
                children: <Widget>[
                  AnimatedContainer(
                    duration: const Duration(milliseconds: 160),
                    width: 22,
                    height: 22,
                    decoration: BoxDecoration(
                      color: color,
                      borderRadius: BorderRadius.circular(6.5),
                      border: Border.all(
                        color: scheme.outlineVariant.withValues(alpha: 0.65),
                      ),
                    ),
                  ),
                  const SizedBox(width: 8),
                  Expanded(
                    child: Column(
                      mainAxisAlignment: MainAxisAlignment.center,
                      crossAxisAlignment: CrossAxisAlignment.start,
                      children: <Widget>[
                        Text(
                          label,
                          maxLines: 1,
                          overflow: TextOverflow.ellipsis,
                          style: theme.textTheme.labelSmall?.copyWith(
                            fontSize: 11.5,
                            fontWeight: OperitFontWeight.medium,
                            color: scheme.onSurface,
                          ),
                        ),
                        Text(
                          _hexColorText(color),
                          style: theme.textTheme.labelSmall?.copyWith(
                            fontSize: 10,
                            color: scheme.onSurfaceVariant,
                            fontFeatures: const <FontFeature>[
                              FontFeature.tabularFigures(),
                            ],
                          ),
                        ),
                      ],
                    ),
                  ),
                  Icon(
                    Icons.tune_outlined,
                    size: 13.5,
                    color: scheme.onSurfaceVariant.withValues(alpha: 0.72),
                  ),
                ],
              ),
            ),
          ),
        ),
      ),
    );
  }
}

/// Opens the shared picker for a theme, message, or background color.
Future<Color?> _showSingleColorPickerDialog(
  BuildContext context, {
  required String title,
  required Color initialColor,
}) => showDialog<Color>(
  context: context,
  builder: (_) => _ColorPickerDialog(title: title, initialColor: initialColor),
);

enum _ColorPickerMode { hsv, rgb, hex }

class _ColorPickerDialog extends StatefulWidget {
  /// Creates a picker with an independent draft color.
  const _ColorPickerDialog({required this.title, required this.initialColor});

  final String title;
  final Color initialColor;

  /// Holds the draft across changes to the input mode.
  @override
  State<_ColorPickerDialog> createState() => _ColorPickerDialogState();
}

class _ColorPickerDialogState extends State<_ColorPickerDialog> {
  static final _hexPattern = RegExp(r'^#?[0-9a-fA-F]{6}$');
  final _fields = List.generate(3, (_) => TextEditingController());
  late HSVColor _hsv = HSVColor.fromColor(widget.initialColor);
  var _mode = _ColorPickerMode.hsv;

  /// Reads the slider values in the current mode's displayed units.
  List<double> get _values {
    if (_mode == _ColorPickerMode.hsv) {
      return [_hsv.hue, _hsv.saturation * 100, _hsv.value * 100];
    }
    final color = _hsv.toColor();
    return [color.r * 255, color.g * 255, color.b * 255];
  }

  /// Sets up the initial field text from the existing color.
  @override
  void initState() {
    super.initState();
    _syncFields();
  }

  /// Releases the numeric and HEX editors with the dialog.
  @override
  void dispose() {
    for (final field in _fields) {
      field.dispose();
    }
    super.dispose();
  }

  /// Refreshes the visible fields after switching modes or choosing a preset.
  void _syncFields() {
    if (_mode == _ColorPickerMode.hex) {
      _fields.first.text = _hexColorText(_hsv.toColor());
      return;
    }
    for (final (index, value) in _values.indexed) {
      _fields[index].text = _formatValue(value);
    }
  }

  /// Shows up to two decimal places for converted HSV values.
  String _formatValue(double value) =>
      value.toStringAsFixed(2).replaceFirst(RegExp(r'\.?0+$'), '');

  /// Parses a field in the current mode and checks its range.
  double? _parseValue(String text, int max) {
    final input = text.trim();
    final value = switch (_mode) {
      _ColorPickerMode.hex =>
        _hexPattern.hasMatch(input)
            ? int.parse(input.replaceFirst('#', ''), radix: 16).toDouble()
            : null,
      _ColorPickerMode.rgb => int.tryParse(input, radix: 10)?.toDouble(),
      _ColorPickerMode.hsv => double.tryParse(input.replaceAll(',', '.')),
    };
    return value != null && value >= 0 && value <= max ? value : null;
  }

  /// Applies one input while keeping the alpha of the draft color.
  void _changeChannel(int index, double value) {
    _hsv = switch (_mode) {
      _ColorPickerMode.hex => HSVColor.fromColor(
        Color(0xFF000000 | value.toInt()),
      ).withAlpha(_hsv.alpha),
      _ColorPickerMode.rgb => HSVColor.fromColor(switch (index) {
        0 => _hsv.toColor().withValues(red: value / 255),
        1 => _hsv.toColor().withValues(green: value / 255),
        _ => _hsv.toColor().withValues(blue: value / 255),
      }),
      _ColorPickerMode.hsv => switch (index) {
        0 => _hsv.withHue(value),
        1 => _hsv.withSaturation(value / 100),
        _ => _hsv.withValue(value / 100),
      },
    };
  }

  List<Color> _channelGradient(int index, Color currentColor) {
    if (_mode == _ColorPickerMode.hsv) {
      return switch (index) {
        0 => const <Color>[
          Color(0xFFFF0000),
          Color(0xFFFFFF00),
          Color(0xFF00FF00),
          Color(0xFF00FFFF),
          Color(0xFF0000FF),
          Color(0xFFFF00FF),
          Color(0xFFFF0000),
        ],
        1 => <Color>[
          _hsv.withSaturation(0).toColor(),
          _hsv.withSaturation(1).toColor(),
        ],
        _ => <Color>[_hsv.withValue(0).toColor(), _hsv.withValue(1).toColor()],
      };
    }
    return switch (index) {
      0 => <Color>[
        currentColor.withValues(red: 0),
        currentColor.withValues(red: 1),
      ],
      1 => <Color>[
        currentColor.withValues(green: 0),
        currentColor.withValues(green: 1),
      ],
      _ => <Color>[
        currentColor.withValues(blue: 0),
        currentColor.withValues(blue: 1),
      ],
    };
  }

  /// Builds the spectrum pad, live comparison bar, channel scrubs, and balanced presets.
  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    final satin = ThemeSatinPalette.of(theme);
    final l10n = context.l10n;

    final color = _hsv.toColor();
    final isHex = _mode == _ColorPickerMode.hex;
    final isHsv = _mode == _ColorPickerMode.hsv;
    final isDarkColor =
        ThemeData.estimateBrightnessForColor(color) == Brightness.dark;
    final onPreviewColor = isDarkColor ? Colors.white : Colors.black;
    final isChanged = color.toARGB32() != widget.initialColor.toARGB32();
    final hexText = _hexColorText(color);
    final red = (color.r * 255).round();
    final green = (color.g * 255).round();
    final blue = (color.b * 255).round();
    final summaryText = _mode == _ColorPickerMode.rgb
        ? 'R $red · G $green · B $blue'
        : 'H ${_hsv.hue.round()}° · S ${(_hsv.saturation * 100).round()}% · V ${(_hsv.value * 100).round()}%';

    final labels = switch (_mode) {
      _ColorPickerMode.hex => ['HEX'],
      _ColorPickerMode.rgb => ['R', 'G', 'B'],
      _ColorPickerMode.hsv => [
        l10n.settingsAppearanceHue,
        l10n.settingsAppearanceSaturation,
        l10n.settingsAppearanceBrightness,
      ],
    };
    final values = _values;
    var valid = true;
    final inputs = <Widget>[];
    for (final (index, label) in labels.indexed) {
      final semanticLabel = _mode == _ColorPickerMode.rgb
          ? l10n.settingsAppearanceColorName(['red', 'green', 'blue'][index])
          : label;
      final max = switch (_mode) {
        _ColorPickerMode.hex => 0xFFFFFF,
        _ColorPickerMode.rgb => 255,
        _ColorPickerMode.hsv => index == 0 ? 360 : 100,
      };
      final unit = isHsv ? (index == 0 ? '°' : '%') : null;
      final field = _fields[index];
      final fieldValid = _parseValue(field.text, max) != null;
      valid = valid && fieldValid;

      if (isHex) {
        inputs.add(
          Padding(
            padding: const EdgeInsets.only(top: 10),
            child: Semantics(
              label: 'HEX',
              child: TextField(
                key: ValueKey((_mode, index)),
                controller: field,
                autocorrect: false,
                enableSuggestions: false,
                style: theme.textTheme.bodyMedium?.copyWith(
                  fontWeight: OperitFontWeight.medium,
                  fontFeatures: const <FontFeature>[
                    FontFeature.tabularFigures(),
                  ],
                ),
                decoration: InputDecoration(
                  isDense: true,
                  filled: true,
                  fillColor: satin.trackFill,
                  contentPadding: const EdgeInsets.symmetric(
                    horizontal: 12,
                    vertical: 11,
                  ),
                  prefixIconConstraints: const BoxConstraints.tightFor(
                    width: 38,
                    height: 36,
                  ),
                  prefixIcon: Center(
                    child: AnimatedContainer(
                      duration: const Duration(milliseconds: 160),
                      width: 16,
                      height: 16,
                      decoration: BoxDecoration(
                        color: color,
                        borderRadius: BorderRadius.circular(5),
                        border: Border.all(
                          color: scheme.outlineVariant.withValues(alpha: 0.72),
                        ),
                      ),
                    ),
                  ),
                  suffixText: 'HEX',
                  hintText: '#161616',
                  errorText: fieldValid ? null : '#RRGGBB',
                  enabledBorder: OutlineInputBorder(
                    borderRadius: BorderRadius.circular(10),
                    borderSide: BorderSide(
                      color: satin.trackBorder,
                      width: 0.9,
                    ),
                  ),
                  focusedBorder: OutlineInputBorder(
                    borderRadius: BorderRadius.circular(10),
                    borderSide: BorderSide(color: scheme.primary, width: 1.2),
                  ),
                  errorBorder: OutlineInputBorder(
                    borderRadius: BorderRadius.circular(10),
                    borderSide: BorderSide(color: scheme.error, width: 1.0),
                  ),
                  focusedErrorBorder: OutlineInputBorder(
                    borderRadius: BorderRadius.circular(10),
                    borderSide: BorderSide(color: scheme.error, width: 1.3),
                  ),
                ),
                onChanged: (text) => setState(() {
                  final value = _parseValue(text, max);
                  if (value != null) _changeChannel(index, value);
                }),
              ),
            ),
          ),
        );
      } else {
        inputs.add(
          Padding(
            padding: const EdgeInsets.only(top: 8),
            child: Column(
              mainAxisSize: MainAxisSize.min,
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: <Widget>[
                Row(
                  children: <Widget>[
                    Expanded(
                      child: _ColorChannelScrubBar(
                        label: label,
                        semanticLabel: semanticLabel,
                        unit: unit ?? '',
                        value: values[index],
                        max: max.toDouble(),
                        gradientColors: _channelGradient(index, color),
                        onChanged: (rawValue) {
                          final snapped = rawValue.roundToDouble();
                          setState(() {
                            _changeChannel(index, snapped);
                            field.text = _formatValue(snapped);
                          });
                        },
                      ),
                    ),
                    const SizedBox(width: 8),
                    SizedBox(
                      width: 88,
                      height: 34,
                      child: Semantics(
                        label: semanticLabel,
                        child: TextField(
                          key: ValueKey((_mode, index)),
                          controller: field,
                          autocorrect: false,
                          enableSuggestions: false,
                          textAlign: TextAlign.right,
                          keyboardType: TextInputType.numberWithOptions(
                            decimal: isHsv,
                          ),
                          style: theme.textTheme.labelMedium?.copyWith(
                            fontWeight: OperitFontWeight.medium,
                            color: scheme.onSurface,
                            fontFeatures: const <FontFeature>[
                              FontFeature.tabularFigures(),
                            ],
                          ),
                          decoration: InputDecoration(
                            isDense: true,
                            filled: true,
                            fillColor: satin.trackFill,
                            contentPadding: const EdgeInsets.symmetric(
                              horizontal: 9,
                              vertical: 8,
                            ),
                            suffixText: unit,
                            suffixStyle: theme.textTheme.labelSmall?.copyWith(
                              color: scheme.onSurfaceVariant,
                            ),
                            enabledBorder: OutlineInputBorder(
                              borderRadius: BorderRadius.circular(9),
                              borderSide: BorderSide(
                                color: fieldValid
                                    ? satin.trackBorder
                                    : scheme.error,
                                width: fieldValid ? 0.85 : 1.1,
                              ),
                            ),
                            focusedBorder: OutlineInputBorder(
                              borderRadius: BorderRadius.circular(9),
                              borderSide: BorderSide(
                                color: fieldValid
                                    ? scheme.primary
                                    : scheme.error,
                                width: 1.2,
                              ),
                            ),
                          ),
                          onChanged: (text) => setState(() {
                            final value = _parseValue(text, max);
                            if (value != null) _changeChannel(index, value);
                          }),
                        ),
                      ),
                    ),
                  ],
                ),
                if (!fieldValid)
                  Padding(
                    padding: const EdgeInsets.only(top: 3, right: 2),
                    child: Text(
                      '0–$max',
                      textAlign: TextAlign.right,
                      style: theme.textTheme.labelSmall?.copyWith(
                        fontSize: 10.5,
                        color: scheme.error,
                      ),
                    ),
                  ),
              ],
            ),
          ),
        );
      }
    }

    return OperitDialogScaffold(
      title: widget.title,
      maxWidth: 408,
      contentPadding: const EdgeInsets.fromLTRB(22, 8, 22, 16),
      actionsPadding: const EdgeInsets.fromLTRB(22, 0, 22, 18),
      showCloseButton: true,
      actions: [
        TextButton(
          onPressed: () => Navigator.of(context).pop(),
          child: Text(l10n.cancel),
        ),
        FilledButton(
          onPressed: valid ? () => Navigator.of(context).pop(color) : null,
          child: Text(l10n.save),
        ),
      ],
      child: Column(
        mainAxisSize: MainAxisSize.min,
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          Container(
            height: 54,
            decoration: BoxDecoration(
              borderRadius: BorderRadius.circular(11),
              border: Border.all(color: satin.trackBorder, width: 0.9),
            ),
            child: ClipRRect(
              borderRadius: BorderRadius.circular(10.2),
              child: Row(
                crossAxisAlignment: CrossAxisAlignment.stretch,
                children: <Widget>[
                  Tooltip(
                    message: context.l10n.uiAppearanceSettingsPanelMessage5,
                    child: InkWell(
                      onTap: isChanged
                          ? () => setState(() {
                              FocusScope.of(context).unfocus();
                              _hsv = HSVColor.fromColor(widget.initialColor);
                              _syncFields();
                            })
                          : null,
                      child: AnimatedContainer(
                        duration: const Duration(milliseconds: 180),
                        width: isChanged ? 42 : 0,
                        color: widget.initialColor,
                        child: isChanged
                            ? Center(
                                child: Icon(
                                  Icons.undo_rounded,
                                  size: 14,
                                  color:
                                      ThemeData.estimateBrightnessForColor(
                                            widget.initialColor,
                                          ) ==
                                          Brightness.dark
                                      ? Colors.white.withValues(alpha: 0.84)
                                      : Colors.black.withValues(alpha: 0.78),
                                ),
                              )
                            : null,
                      ),
                    ),
                  ),
                  if (isChanged)
                    Container(width: 0.8, color: satin.trackBorder),
                  Expanded(
                    child: Semantics(
                      container: true,
                      label: l10n.settingsAppearanceCurrentColor,
                      value: '$hexText, $summaryText',
                      excludeSemantics: true,
                      child: AnimatedContainer(
                        duration: const Duration(milliseconds: 120),
                        color: color,
                        padding: const EdgeInsets.symmetric(horizontal: 12),
                        child: Row(
                          children: <Widget>[
                            Expanded(
                              child: Column(
                                mainAxisAlignment: MainAxisAlignment.center,
                                crossAxisAlignment: CrossAxisAlignment.start,
                                children: <Widget>[
                                  Text(
                                    hexText,
                                    style: theme.textTheme.titleSmall?.copyWith(
                                      fontSize: 13.5,
                                      fontWeight: OperitFontWeight.bold,
                                      letterSpacing: 0.4,
                                      color: onPreviewColor,
                                      fontFeatures: const <FontFeature>[
                                        FontFeature.tabularFigures(),
                                      ],
                                    ),
                                  ),
                                  const SizedBox(height: 1),
                                  Text(
                                    summaryText,
                                    maxLines: 1,
                                    overflow: TextOverflow.ellipsis,
                                    style: theme.textTheme.labelSmall?.copyWith(
                                      fontSize: 10.5,
                                      color: onPreviewColor.withValues(
                                        alpha: 0.72,
                                      ),
                                      fontFeatures: const <FontFeature>[
                                        FontFeature.tabularFigures(),
                                      ],
                                    ),
                                  ),
                                ],
                              ),
                            ),
                            Container(
                              padding: const EdgeInsets.symmetric(
                                horizontal: 7,
                                vertical: 3,
                              ),
                              decoration: BoxDecoration(
                                color: onPreviewColor.withValues(alpha: 0.12),
                                borderRadius: BorderRadius.circular(999),
                                border: Border.all(
                                  color: onPreviewColor.withValues(alpha: 0.16),
                                  width: 0.7,
                                ),
                              ),
                              child: Text(
                                isDarkColor
                                    ? context
                                          .l10n
                                          .uiAppearanceSettingsPanelChild6
                                    : context
                                          .l10n
                                          .uiAppearanceSettingsPanelChild7,
                                style: theme.textTheme.labelSmall?.copyWith(
                                  fontSize: 10,
                                  fontWeight: OperitFontWeight.medium,
                                  color: onPreviewColor.withValues(alpha: 0.9),
                                ),
                              ),
                            ),
                          ],
                        ),
                      ),
                    ),
                  ),
                ],
              ),
            ),
          ),
          const SizedBox(height: 10),
          _ColorSpectrumPad(
            hsv: _hsv,
            onChanged: (saturation, value) => setState(() {
              FocusScope.of(context).unfocus();
              _hsv = _hsv.withSaturation(saturation).withValue(value);
              _syncFields();
            }),
          ),
          const SizedBox(height: 10),
          _HueSpectrumBar(
            hue: _hsv.hue,
            onChanged: (hue) => setState(() {
              FocusScope.of(context).unfocus();
              _hsv = _hsv.withHue(hue);
              _syncFields();
            }),
          ),
          const SizedBox(height: 12),
          Container(
            height: 32,
            padding: const EdgeInsets.all(3),
            decoration: BoxDecoration(
              color: satin.trackFill,
              borderRadius: BorderRadius.circular(9),
              border: Border.all(color: satin.trackBorder, width: 0.85),
            ),
            child: Row(
              children: <Widget>[
                for (final mode in _ColorPickerMode.values)
                  Expanded(
                    child: _PickerModeTab(
                      label: mode.name.toUpperCase(),
                      selected: _mode == mode,
                      onTap: () => setState(() {
                        FocusScope.of(context).unfocus();
                        _mode = mode;
                        _syncFields();
                      }),
                    ),
                  ),
              ],
            ),
          ),
          ...inputs,
          const SizedBox(height: 14),
          Row(
            children: <Widget>[
              Text(
                l10n.settingsAppearancePresets,
                style: theme.textTheme.labelMedium?.copyWith(
                  fontWeight: OperitFontWeight.bold,
                  color: scheme.onSurfaceVariant,
                ),
              ),
              const Spacer(),
              Text(
                '${_pickerPresetColors.length}',
                style: theme.textTheme.labelSmall?.copyWith(
                  fontSize: 10.5,
                  color: scheme.onSurfaceVariant.withValues(alpha: 0.72),
                  fontFeatures: const <FontFeature>[
                    FontFeature.tabularFigures(),
                  ],
                ),
              ),
            ],
          ),
          const SizedBox(height: 8),
          LayoutBuilder(
            builder: (context, constraints) {
              const spacing = 6.0;
              final cols = constraints.maxWidth >= 296 ? 10 : 5;
              final swatchSize =
                  ((constraints.maxWidth - (cols - 1) * spacing) / cols)
                      .floorToDouble()
                      .clamp(24.0, 34.0);
              return Wrap(
                spacing: spacing,
                runSpacing: spacing,
                children: <Widget>[
                  for (final preset in _pickerPresetColors.entries)
                    _ColorSwatchButton(
                      label: l10n.settingsAppearanceColorName(preset.key),
                      size: swatchSize,
                      color: preset.value,
                      selected: preset.value.toARGB32() == color.toARGB32(),
                      onTap: () => setState(() {
                        FocusScope.of(context).unfocus();
                        _hsv = HSVColor.fromColor(preset.value);
                        _syncFields();
                      }),
                    ),
                ],
              );
            },
          ),
        ],
      ),
    );
  }
}

class _PickerModeTab extends StatelessWidget {
  const _PickerModeTab({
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
    final satin = ThemeSatinPalette.of(theme);

    return Semantics(
      container: true,
      button: true,
      selected: selected,
      inMutuallyExclusiveGroup: true,
      label: label,
      onTap: onTap,
      excludeSemantics: true,
      child: GestureDetector(
        behavior: HitTestBehavior.opaque,
        onTap: onTap,
        child: AnimatedContainer(
          duration: const Duration(milliseconds: 160),
          curve: Curves.easeOutCubic,
          decoration: BoxDecoration(
            color: selected ? satin.primaryFill : Colors.transparent,
            borderRadius: BorderRadius.circular(6.5),
            border: Border.all(
              color: selected ? satin.primaryBorder : Colors.transparent,
              width: 0.8,
            ),
          ),
          alignment: Alignment.center,
          child: Text(
            label,
            style: theme.textTheme.labelSmall?.copyWith(
              fontSize: 11,
              fontWeight: selected
                  ? OperitFontWeight.bold
                  : OperitFontWeight.medium,
              color: selected
                  ? satin.primaryLabelColor
                  : scheme.onSurfaceVariant,
            ),
          ),
        ),
      ),
    );
  }
}

class _ColorSpectrumPad extends StatefulWidget {
  const _ColorSpectrumPad({required this.hsv, required this.onChanged});

  final HSVColor hsv;
  final void Function(double saturation, double value) onChanged;

  @override
  State<_ColorSpectrumPad> createState() => _ColorSpectrumPadState();
}

class _ColorSpectrumPadState extends State<_ColorSpectrumPad> {
  bool _dragging = false;

  void _updateAt(Offset pos, Size size) {
    if (size.width <= 0 || size.height <= 0) return;
    final sat = (pos.dx / size.width).clamp(0.0, 1.0);
    final val = (1.0 - (pos.dy / size.height)).clamp(0.0, 1.0);
    widget.onChanged(sat, val);
  }

  @override
  Widget build(BuildContext context) {
    final satin = ThemeSatinPalette.of(Theme.of(context));
    final pureHue = HSVColor.fromAHSV(1, widget.hsv.hue, 1, 1).toColor();
    final activeColor = widget.hsv.toColor();

    return Semantics(
      container: true,
      label: context.l10n.settingsAppearanceColorSpectrum,
      value:
          '${context.l10n.settingsAppearanceSaturation}: ${(widget.hsv.saturation * 100).round()}%, '
          '${context.l10n.settingsAppearanceBrightness}: ${(widget.hsv.value * 100).round()}%',
      hint: context.l10n.settingsAppearanceColorSpectrumHint,
      excludeSemantics: true,
      child: MouseRegion(
        cursor: SystemMouseCursors.precise,
        child: LayoutBuilder(
          builder: (context, constraints) {
            final width = constraints.maxWidth;
            const height = 144.0;
            final loupeX = (widget.hsv.saturation * width).clamp(0.0, width);
            final loupeY = ((1.0 - widget.hsv.value) * height).clamp(
              0.0,
              height,
            );

            return GestureDetector(
              behavior: HitTestBehavior.opaque,
              onPanDown: (details) {
                setState(() => _dragging = true);
                _updateAt(details.localPosition, Size(width, height));
              },
              onPanUpdate: (details) =>
                  _updateAt(details.localPosition, Size(width, height)),
              onPanEnd: (_) => setState(() => _dragging = false),
              onPanCancel: () => setState(() => _dragging = false),
              child: SizedBox(
                height: height,
                child: Stack(
                  clipBehavior: Clip.none,
                  children: <Widget>[
                    Positioned.fill(
                      child: Container(
                        decoration: BoxDecoration(
                          borderRadius: BorderRadius.circular(11),
                          border: Border.all(
                            color: satin.trackBorder,
                            width: 0.9,
                          ),
                        ),
                        child: ClipRRect(
                          borderRadius: BorderRadius.circular(10.2),
                          child: Stack(
                            fit: StackFit.expand,
                            children: <Widget>[
                              DecoratedBox(
                                decoration: BoxDecoration(
                                  gradient: LinearGradient(
                                    begin: Alignment.centerLeft,
                                    end: Alignment.centerRight,
                                    colors: <Color>[Colors.white, pureHue],
                                  ),
                                ),
                              ),
                              const DecoratedBox(
                                decoration: BoxDecoration(
                                  gradient: LinearGradient(
                                    begin: Alignment.topCenter,
                                    end: Alignment.bottomCenter,
                                    colors: <Color>[
                                      Color(0x00000000),
                                      Colors.black,
                                    ],
                                  ),
                                ),
                              ),
                            ],
                          ),
                        ),
                      ),
                    ),
                    Positioned(
                      left: loupeX - 10,
                      top: loupeY - 10,
                      width: 20,
                      height: 20,
                      child: IgnorePointer(
                        child: AnimatedScale(
                          scale: _dragging ? 1.24 : 1.0,
                          duration: const Duration(milliseconds: 140),
                          curve: Curves.easeOutBack,
                          child: DecoratedBox(
                            decoration: BoxDecoration(
                              color: activeColor,
                              shape: BoxShape.circle,
                              border: Border.all(
                                color: Colors.white,
                                width: 2.2,
                              ),
                              boxShadow: <BoxShadow>[
                                BoxShadow(
                                  color: Colors.black.withValues(alpha: 0.42),
                                  blurRadius: 5,
                                  offset: const Offset(0, 1),
                                ),
                              ],
                            ),
                          ),
                        ),
                      ),
                    ),
                  ],
                ),
              ),
            );
          },
        ),
      ),
    );
  }
}

class _HueSpectrumBar extends StatefulWidget {
  const _HueSpectrumBar({required this.hue, required this.onChanged});

  final double hue;
  final ValueChanged<double> onChanged;

  @override
  State<_HueSpectrumBar> createState() => _HueSpectrumBarState();
}

class _HueSpectrumBarState extends State<_HueSpectrumBar> {
  bool _dragging = false;

  void _updateAt(double dx, double width) {
    if (width <= 0) return;
    final next = ((dx / width).clamp(0.0, 1.0)) * 360.0;
    widget.onChanged(next >= 360.0 ? 359.99 : next);
  }

  @override
  Widget build(BuildContext context) {
    final satin = ThemeSatinPalette.of(Theme.of(context));
    final hueColor = HSVColor.fromAHSV(1, widget.hue, 1, 1).toColor();
    final increased = (widget.hue + 1).clamp(0.0, 360.0);
    final decreased = (widget.hue - 1).clamp(0.0, 360.0);

    return Semantics(
      container: true,
      slider: true,
      label: context.l10n.settingsAppearanceHue,
      value: '${widget.hue.round()}°',
      increasedValue: widget.hue < 360 ? '${increased.round()}°' : null,
      decreasedValue: widget.hue > 0 ? '${decreased.round()}°' : null,
      onIncrease: widget.hue < 360 ? () => widget.onChanged(increased) : null,
      onDecrease: widget.hue > 0 ? () => widget.onChanged(decreased) : null,
      excludeSemantics: true,
      child: MouseRegion(
        cursor: SystemMouseCursors.resizeLeftRight,
        child: LayoutBuilder(
          builder: (context, constraints) {
            final width = constraints.maxWidth;
            final handleX = ((widget.hue / 360.0) * width).clamp(0.0, width);

            return GestureDetector(
              behavior: HitTestBehavior.opaque,
              onPanDown: (details) {
                setState(() => _dragging = true);
                _updateAt(details.localPosition.dx, width);
              },
              onPanUpdate: (details) =>
                  _updateAt(details.localPosition.dx, width),
              onPanEnd: (_) => setState(() => _dragging = false),
              onPanCancel: () => setState(() => _dragging = false),
              child: SizedBox(
                height: 20,
                child: Stack(
                  alignment: Alignment.center,
                  clipBehavior: Clip.none,
                  children: <Widget>[
                    Container(
                      height: 13,
                      decoration: BoxDecoration(
                        borderRadius: BorderRadius.circular(999),
                        border: Border.all(
                          color: satin.trackBorder,
                          width: 0.85,
                        ),
                        gradient: const LinearGradient(
                          colors: <Color>[
                            Color(0xFFFF0000),
                            Color(0xFFFFFF00),
                            Color(0xFF00FF00),
                            Color(0xFF00FFFF),
                            Color(0xFF0000FF),
                            Color(0xFFFF00FF),
                            Color(0xFFFF0000),
                          ],
                        ),
                      ),
                    ),
                    Positioned(
                      left: handleX - 9,
                      width: 18,
                      height: 18,
                      child: IgnorePointer(
                        child: AnimatedScale(
                          scale: _dragging ? 1.18 : 1.0,
                          duration: const Duration(milliseconds: 140),
                          curve: Curves.easeOutBack,
                          child: DecoratedBox(
                            decoration: BoxDecoration(
                              color: hueColor,
                              shape: BoxShape.circle,
                              border: Border.all(
                                color: Colors.white,
                                width: 2.3,
                              ),
                              boxShadow: <BoxShadow>[
                                BoxShadow(
                                  color: Colors.black.withValues(alpha: 0.4),
                                  blurRadius: 5,
                                  offset: const Offset(0, 1),
                                ),
                              ],
                            ),
                          ),
                        ),
                      ),
                    ),
                  ],
                ),
              ),
            );
          },
        ),
      ),
    );
  }
}

class _ColorChannelScrubBar extends StatefulWidget {
  const _ColorChannelScrubBar({
    required this.label,
    required this.semanticLabel,
    required this.unit,
    required this.value,
    required this.max,
    required this.gradientColors,
    required this.onChanged,
  });

  final String label;
  final String semanticLabel;
  final String unit;
  final double value;
  final double max;
  final List<Color> gradientColors;
  final ValueChanged<double> onChanged;

  @override
  State<_ColorChannelScrubBar> createState() => _ColorChannelScrubBarState();
}

class _ColorChannelScrubBarState extends State<_ColorChannelScrubBar> {
  bool _dragging = false;

  void _updateAt(double dx, double width) {
    if (width <= 0) return;
    final next = ((dx / width).clamp(0.0, 1.0)) * widget.max;
    widget.onChanged(next.clamp(0.0, widget.max));
  }

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final satin = ThemeSatinPalette.of(theme);
    final fraction = widget.max > 0
        ? (widget.value / widget.max).clamp(0.0, 1.0)
        : 0.0;
    final increased = (widget.value + 1).clamp(0.0, widget.max).roundToDouble();
    final decreased = (widget.value - 1).clamp(0.0, widget.max).roundToDouble();
    String describe(double value) => '${value.round()}${widget.unit}';

    return Semantics(
      container: true,
      slider: true,
      label: widget.semanticLabel,
      value: describe(widget.value),
      increasedValue: widget.value < widget.max ? describe(increased) : null,
      decreasedValue: widget.value > 0 ? describe(decreased) : null,
      onIncrease: widget.value < widget.max
          ? () => widget.onChanged(increased)
          : null,
      onDecrease: widget.value > 0 ? () => widget.onChanged(decreased) : null,
      excludeSemantics: true,
      child: MouseRegion(
        cursor: SystemMouseCursors.resizeLeftRight,
        child: LayoutBuilder(
          builder: (context, constraints) {
            final width = constraints.maxWidth;
            final needleLeft = (fraction * width - 2.5).clamp(
              2.0,
              (width - 6.0).clamp(2.0, width),
            );

            return GestureDetector(
              behavior: HitTestBehavior.opaque,
              onPanDown: (details) {
                setState(() => _dragging = true);
                _updateAt(details.localPosition.dx, width);
              },
              onPanUpdate: (details) =>
                  _updateAt(details.localPosition.dx, width),
              onPanEnd: (_) => setState(() => _dragging = false),
              onPanCancel: () => setState(() => _dragging = false),
              child: Container(
                height: 34,
                decoration: BoxDecoration(
                  borderRadius: BorderRadius.circular(9),
                  border: Border.all(
                    color: _dragging ? satin.primaryBorder : satin.trackBorder,
                    width: 0.9,
                  ),
                ),
                child: ClipRRect(
                  borderRadius: BorderRadius.circular(8.2),
                  child: Stack(
                    fit: StackFit.expand,
                    children: <Widget>[
                      DecoratedBox(
                        decoration: BoxDecoration(
                          gradient: LinearGradient(
                            begin: Alignment.centerLeft,
                            end: Alignment.centerRight,
                            colors: widget.gradientColors,
                          ),
                        ),
                      ),
                      const DecoratedBox(
                        decoration: BoxDecoration(
                          gradient: LinearGradient(
                            begin: Alignment.centerLeft,
                            end: Alignment.centerRight,
                            colors: <Color>[
                              Color(0x52000000),
                              Color(0x0A000000),
                            ],
                          ),
                        ),
                      ),
                      AnimatedPositioned(
                        duration: _dragging
                            ? Duration.zero
                            : const Duration(milliseconds: 140),
                        curve: Curves.easeOutCubic,
                        left: needleLeft,
                        top: 4,
                        bottom: 4,
                        width: _dragging ? 4 : 3,
                        child: DecoratedBox(
                          decoration: BoxDecoration(
                            color: Colors.white,
                            borderRadius: BorderRadius.circular(999),
                            boxShadow: <BoxShadow>[
                              BoxShadow(
                                color: Colors.black.withValues(alpha: 0.52),
                                blurRadius: 3,
                              ),
                            ],
                          ),
                        ),
                      ),
                      Align(
                        alignment: Alignment.centerLeft,
                        child: Padding(
                          padding: const EdgeInsets.only(left: 9),
                          child: Text(
                            widget.label,
                            style: theme.textTheme.labelSmall?.copyWith(
                              fontSize: 11,
                              fontWeight: OperitFontWeight.bold,
                              color: Colors.white.withValues(alpha: 0.94),
                              shadows: const <Shadow>[
                                Shadow(color: Color(0x99000000), blurRadius: 3),
                              ],
                            ),
                          ),
                        ),
                      ),
                    ],
                  ),
                ),
              ),
            );
          },
        ),
      ),
    );
  }
}

const _pickerPresetColors = <String, Color>{
  'red': Color(0xFFE53935),
  'pink': Color(0xFFD81B60),
  'purple': Color(0xFF8E24AA),
  'deepPurple': Color(0xFF5E35B1),
  'indigo': Color(0xFF3949AB),
  'blue': Color(0xFF1E88E5),
  'lightBlue': Color(0xFF039BE5),
  'cyan': Color(0xFF00ACC1),
  'teal': Color(0xFF00897B),
  'green': Color(0xFF43A047),
  'lightGreen': Color(0xFF7CB342),
  'lime': Color(0xFFC0CA33),
  'yellow': Color(0xFFFDD835),
  'amber': Color(0xFFFFB300),
  'orange': Color(0xFFFB8C00),
  'deepOrange': Color(0xFFF4511E),
  'brown': Color(0xFF6D4C41),
  'blueGrey': Color(0xFF546E7A),
  'dark': Color(0xFF111827),
  'white': Color(0xFFFFFFFF),
};

class _ColorSwatchButton extends StatefulWidget {
  const _ColorSwatchButton({
    required this.label,
    required this.color,
    required this.selected,
    required this.onTap,
    this.size = 30,
  });

  final String label;
  final Color color;
  final bool selected;
  final VoidCallback onTap;
  final double size;

  @override
  State<_ColorSwatchButton> createState() => _ColorSwatchButtonState();
}

class _ColorSwatchButtonState extends State<_ColorSwatchButton> {
  bool _hovered = false;

  @override
  Widget build(BuildContext context) {
    final colorScheme = Theme.of(context).colorScheme;
    final checkColor =
        ThemeData.estimateBrightnessForColor(widget.color) == Brightness.dark
        ? Colors.white
        : Colors.black;

    return Semantics(
      container: true,
      button: true,
      selected: widget.selected,
      inMutuallyExclusiveGroup: true,
      label: widget.label,
      value: _hexColorText(widget.color),
      onTap: widget.onTap,
      excludeSemantics: true,
      child: MouseRegion(
        onEnter: (_) => setState(() => _hovered = true),
        onExit: (_) => setState(() => _hovered = false),
        child: InkWell(
          borderRadius: BorderRadius.circular(9),
          onTap: widget.onTap,
          child: AnimatedScale(
            scale: widget.selected ? 1.07 : (_hovered ? 1.05 : 1.0),
            duration: const Duration(milliseconds: 140),
            curve: Curves.easeOutCubic,
            child: AnimatedContainer(
              duration: const Duration(milliseconds: 160),
              curve: Curves.easeOutCubic,
              width: widget.size,
              height: widget.size,
              padding: const EdgeInsets.all(2.5),
              decoration: BoxDecoration(
                borderRadius: BorderRadius.circular(9),
                border: Border.all(
                  width: widget.selected ? 1.8 : 0.9,
                  color: widget.selected
                      ? colorScheme.primary
                      : _hovered
                      ? colorScheme.outline
                      : colorScheme.outlineVariant.withValues(alpha: 0.6),
                ),
              ),
              child: DecoratedBox(
                decoration: BoxDecoration(
                  color: widget.color,
                  borderRadius: BorderRadius.circular(6.5),
                ),
                child: widget.selected
                    ? Icon(Icons.check_rounded, size: 15, color: checkColor)
                    : null,
              ),
            ),
          ),
        ),
      ),
    );
  }
}

String _hexColorText(Color color) {
  final value = color.toARGB32() & 0xFFFFFF;
  return '#${value.toRadixString(16).padLeft(6, '0').toUpperCase()}';
}

_MessageColorPreset _messageColorPresetFromSnapshot(
  ThemePreferenceSnapshot snapshot,
) {
  for (final entry in _messageColorPresetValues.entries) {
    final values = entry.value;
    if (snapshot.cursorUserBubbleColor == values.cursorUserBubbleColor &&
        snapshot.bubbleUserBubbleColor == values.bubbleUserBubbleColor &&
        snapshot.bubbleAiBubbleColor == values.bubbleAiBubbleColor &&
        snapshot.bubbleUserTextColor == values.bubbleUserTextColor &&
        snapshot.bubbleAiTextColor == values.bubbleAiTextColor) {
      return entry.key;
    }
  }
  if (snapshot.cursorUserBubbleColor != null ||
      snapshot.bubbleUserBubbleColor != null ||
      snapshot.bubbleAiBubbleColor != null ||
      snapshot.bubbleUserTextColor != null ||
      snapshot.bubbleAiTextColor != null) {
    return _MessageColorPreset.custom;
  }
  return _MessageColorPreset.theme;
}

String _messageColorPresetName(
  AppLocalizations l10n,
  _MessageColorPreset preset,
) {
  return switch (preset) {
    _MessageColorPreset.theme => l10n.settingsAppearanceMessageColorsTheme,
    _MessageColorPreset.sky => l10n.settingsAppearanceMessageColorsSky,
    _MessageColorPreset.matcha => l10n.settingsAppearanceMessageColorsMatcha,
    _MessageColorPreset.ink => l10n.settingsAppearanceMessageColorsInk,
    _MessageColorPreset.custom => l10n.settingsAppearanceMessageColorsCustom,
  };
}

enum _SurfacePreset { normal, allFrosted, custom }

class _MessageSurfaceSelector extends StatelessWidget {
  const _MessageSurfaceSelector({required this.value, required this.onChanged});

  final _SurfacePreset value;
  final ValueChanged<_SurfacePreset> onChanged;

  @override
  Widget build(BuildContext context) {
    final l10n = context.l10n;

    return SatinSegmentedControl<_SurfacePreset>(
      value: value,
      onChanged: onChanged,
      items: <({_SurfacePreset value, IconData? icon, String label})>[
        (
          value: _SurfacePreset.normal,
          icon: null,
          label: l10n.settingsAppearanceMessageSurfaceNormal,
        ),
        (
          value: _SurfacePreset.allFrosted,
          icon: null,
          label: context.l10n.uiAppearanceSettingsPanelLabel16,
        ),
        (
          value: _SurfacePreset.custom,
          icon: null,
          label: context.l10n.uiAppearanceSettingsPanelLabel17,
        ),
      ],
    );
  }
}

class _InlineSurfaceRegionMatrix extends StatelessWidget {
  const _InlineSurfaceRegionMatrix({
    required this.snapshot,
    required this.onRegionChanged,
  });

  final ThemePreferenceSnapshot snapshot;
  final void Function(ThemeSurfaceRegion region, ThemeSurfaceStyle style)
  onRegionChanged;

  String _regionLabel(AppLocalizations l10n, ThemeSurfaceRegion region) =>
      switch (region) {
        ThemeSurfaceRegion.sidebar => l10n.settingsAppearanceSurfaceSidebar,
        ThemeSurfaceRegion.sidebarButton =>
          l10n.settingsAppearanceSurfaceSidebarButton,
        ThemeSurfaceRegion.topBar => l10n.settingsAppearanceSurfaceTopBar,
        ThemeSurfaceRegion.input => l10n.settingsAppearanceSurfaceInput,
        ThemeSurfaceRegion.cursorUserBubble =>
          l10n.settingsAppearanceSurfaceCursorUser,
        ThemeSurfaceRegion.userBubble =>
          l10n.settingsAppearanceSurfaceBubbleUser,
        ThemeSurfaceRegion.aiBubble => l10n.settingsAppearanceSurfaceBubbleAi,
        ThemeSurfaceRegion.panel => l10n.settingsAppearanceSurfacePanel,
        ThemeSurfaceRegion.card => l10n.settingsAppearanceSurfaceCard,
        ThemeSurfaceRegion.control => l10n.settingsAppearanceSurfaceControl,
      };

  @override
  Widget build(BuildContext context) {
    final l10n = context.l10n;
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;

    return _InlineInspectorDrawer(
      children: <Widget>[
        for (var i = 0; i < ThemeSurfaceRegion.values.length; i++) ...[
          if (i > 0)
            Divider(
              height: 10,
              color: scheme.outlineVariant.withValues(alpha: 0.2),
            ),
          Row(
            children: <Widget>[
              Expanded(
                child: Text(
                  _regionLabel(l10n, ThemeSurfaceRegion.values[i]),
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                  style: theme.textTheme.labelMedium?.copyWith(
                    color: scheme.onSurfaceVariant,
                    fontWeight: OperitFontWeight.medium,
                  ),
                ),
              ),
              const SizedBox(width: 8),
              SizedBox(
                width: 176,
                child: SatinSegmentedControl<ThemeSurfaceStyle>(
                  compact: true,
                  value: snapshot.configuredSurfaceStyleFor(
                    ThemeSurfaceRegion.values[i],
                  ),
                  onChanged: (style) =>
                      onRegionChanged(ThemeSurfaceRegion.values[i], style),
                  items:
                      <
                        ({
                          ThemeSurfaceStyle value,
                          IconData? icon,
                          String label,
                        })
                      >[
                        (
                          value: ThemeSurfaceStyle.normal,
                          icon: null,
                          label: l10n.settingsAppearanceMessageSurfaceNormal,
                        ),
                        (
                          value: ThemeSurfaceStyle.liquidGlass,
                          icon: null,
                          label: context.l10n.uiAppearanceSettingsPanelLabel18,
                        ),
                        (
                          value: ThemeSurfaceStyle.frosted,
                          icon: null,
                          label: l10n.settingsAppearanceSurfaceFrosted,
                        ),
                      ],
                ),
              ),
            ],
          ),
        ],
      ],
    );
  }
}

class _BubbleImageRenderModeSelector extends StatelessWidget {
  const _BubbleImageRenderModeSelector({
    required this.value,
    required this.onChanged,
    this.compact = false,
  });

  final String value;
  final ValueChanged<String> onChanged;
  final bool compact;

  @override
  Widget build(BuildContext context) {
    final l10n = context.l10n;
    return SatinSegmentedControl<String>(
      compact: compact,
      value: _bubbleImageRenderModeValue(value),
      onChanged: onChanged,
      items: <({String value, IconData? icon, String label})>[
        (
          value:
              UserPreferencesManager.BUBBLE_IMAGE_RENDER_MODE_TILED_NINE_SLICE,
          icon: Icons.grid_view_outlined,
          label: l10n.settingsAppearanceBubbleImageTiledNineSlice,
        ),
        (
          value: UserPreferencesManager.BUBBLE_IMAGE_RENDER_MODE_NINE_PATCH,
          icon: Icons.crop_free_outlined,
          label: l10n.settingsAppearanceBubbleImageNinePatch,
        ),
      ],
    );
  }
}

String _bubbleImageRenderModeValue(String value) {
  return value == UserPreferencesManager.BUBBLE_IMAGE_RENDER_MODE_NINE_PATCH
      ? UserPreferencesManager.BUBBLE_IMAGE_RENDER_MODE_NINE_PATCH
      : UserPreferencesManager.BUBBLE_IMAGE_RENDER_MODE_TILED_NINE_SLICE;
}

enum _FontFamilyPreset { defaultFont, serif, monospace }

class _FontFamilySelector extends StatelessWidget {
  const _FontFamilySelector({required this.value, required this.onChanged});

  final _FontFamilyPreset value;
  final ValueChanged<_FontFamilyPreset> onChanged;

  @override
  Widget build(BuildContext context) {
    final l10n = context.l10n;
    return SatinSegmentedControl<_FontFamilyPreset>(
      value: value,
      onChanged: onChanged,
      items: <({_FontFamilyPreset value, IconData? icon, String label})>[
        (
          value: _FontFamilyPreset.defaultFont,
          icon: null,
          label: l10n.settingsAppearanceFontDefault,
        ),
        (
          value: _FontFamilyPreset.serif,
          icon: null,
          label: l10n.settingsAppearanceFontSerif,
        ),
        (
          value: _FontFamilyPreset.monospace,
          icon: null,
          label: l10n.settingsAppearanceFontMonospace,
        ),
      ],
    );
  }
}

_FontFamilyPreset _fontFamilyPresetFromSystemName(String? systemFontName) {
  return switch (systemFontName) {
    UserPreferencesManager.SYSTEM_FONT_SERIF => _FontFamilyPreset.serif,
    UserPreferencesManager.SYSTEM_FONT_MONOSPACE => _FontFamilyPreset.monospace,
    _ => _FontFamilyPreset.defaultFont,
  };
}

_FontFamilyPreset _fontFamilyPresetFromSnapshot(
  ThemePreferenceSnapshot snapshot,
) {
  return _fontFamilyPresetFromSystemName(snapshot.systemFontName);
}

String _systemFontNameFromPreset(_FontFamilyPreset value) {
  return switch (value) {
    _FontFamilyPreset.serif => UserPreferencesManager.SYSTEM_FONT_SERIF,
    _FontFamilyPreset.monospace => UserPreferencesManager.SYSTEM_FONT_MONOSPACE,
    _FontFamilyPreset.defaultFont => UserPreferencesManager.SYSTEM_FONT_DEFAULT,
  };
}

String _fontFamilyLabel(
  AppLocalizations l10n,
  ThemePreferenceSnapshot snapshot,
) {
  if (snapshot.fontType == UserPreferencesManager.FONT_TYPE_DEVICE) {
    return snapshot.systemFontName!;
  }
  if (snapshot.fontType == UserPreferencesManager.FONT_TYPE_FILE &&
      snapshot.customFontPath != null &&
      snapshot.customFontPath!.isNotEmpty) {
    return l10n.settingsAppearanceFontCustom;
  }
  return switch (_fontFamilyPresetFromSnapshot(snapshot)) {
    _FontFamilyPreset.defaultFont => l10n.settingsAppearanceFontDefault,
    _FontFamilyPreset.serif => l10n.settingsAppearanceFontSerif,
    _FontFamilyPreset.monospace => l10n.settingsAppearanceFontMonospace,
  };
}

enum _MessageDensity { comfortable, compact }

class _MessageDensitySelector extends StatelessWidget {
  const _MessageDensitySelector({
    required this.value,
    required this.onChanged,
    this.compact = false,
  });

  final _MessageDensity value;
  final ValueChanged<_MessageDensity> onChanged;
  final bool compact;

  @override
  Widget build(BuildContext context) {
    final l10n = context.l10n;
    return SatinSegmentedControl<_MessageDensity>(
      compact: compact,
      value: value,
      onChanged: onChanged,
      items: <({_MessageDensity value, IconData? icon, String label})>[
        (
          value: _MessageDensity.comfortable,
          icon: Icons.view_agenda_outlined,
          label: l10n.settingsAppearanceMessageDensityComfortable,
        ),
        (
          value: _MessageDensity.compact,
          icon: Icons.density_small_outlined,
          label: l10n.settingsAppearanceMessageDensityCompact,
        ),
      ],
    );
  }
}

class _CompactSelectorBlock extends StatelessWidget {
  const _CompactSelectorBlock({required this.label, required this.child});

  final String label;
  final Widget child;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    return Column(
      mainAxisSize: MainAxisSize.min,
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: <Widget>[
        Text(
          label,
          maxLines: 1,
          overflow: TextOverflow.ellipsis,
          style: theme.textTheme.labelSmall?.copyWith(
            fontSize: 11.5,
            fontWeight: OperitFontWeight.medium,
            color: theme.colorScheme.onSurfaceVariant,
          ),
        ),
        const SizedBox(height: 5),
        child,
      ],
    );
  }
}

class _SatinToggleChip extends StatefulWidget {
  const _SatinToggleChip({
    required this.icon,
    required this.label,
    required this.value,
    required this.onChanged,
    this.tooltip,
    this.fullWidth = false,
  });

  final IconData icon;
  final String label;
  final bool value;
  final ValueChanged<bool> onChanged;
  final String? tooltip;
  final bool fullWidth;

  @override
  State<_SatinToggleChip> createState() => _SatinToggleChipState();
}

class _SatinToggleChipState extends State<_SatinToggleChip> {
  bool _hovered = false;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    final satin = ThemeSatinPalette.of(theme);

    final chip = Semantics(
      excludeSemantics: true,
      label: widget.label,
      toggled: widget.value,
      enabled: true,
      onTap: () => widget.onChanged(!widget.value),
      child: MouseRegion(
        cursor: SystemMouseCursors.click,
        onEnter: (_) => setState(() => _hovered = true),
        onExit: (_) => setState(() => _hovered = false),
        child: Material(
          color: widget.value
              ? satin.primaryFill
              : (_hovered
                    ? satin.secondaryFill.withValues(alpha: 0.72)
                    : satin.trackFill),
          shape: RoundedRectangleBorder(
            borderRadius: BorderRadius.circular(9.5),
            side: BorderSide(
              color: widget.value
                  ? satin.primaryBorder
                  : _hovered
                  ? scheme.primary.withValues(alpha: 0.34)
                  : satin.trackBorder,
              width: widget.value ? 1.0 : 0.85,
            ),
          ),
          clipBehavior: Clip.antiAlias,
          child: InkWell(
            onTap: () => widget.onChanged(!widget.value),
            child: Padding(
              padding: const EdgeInsets.symmetric(horizontal: 9, vertical: 7.5),
              child: Row(
                mainAxisSize: widget.fullWidth
                    ? MainAxisSize.max
                    : MainAxisSize.min,
                children: <Widget>[
                  AnimatedScale(
                    scale: widget.value ? 1.06 : 1.0,
                    duration: const Duration(milliseconds: 160),
                    curve: Curves.easeOutBack,
                    child: Icon(
                      widget.icon,
                      size: 13.5,
                      color: widget.value
                          ? scheme.primary
                          : scheme.onSurfaceVariant,
                    ),
                  ),
                  const SizedBox(width: 6),
                  if (widget.fullWidth)
                    Expanded(
                      child: Text(
                        widget.label,
                        maxLines: 1,
                        overflow: TextOverflow.ellipsis,
                        style: theme.textTheme.labelSmall?.copyWith(
                          fontSize: 11.8,
                          fontWeight: widget.value
                              ? OperitFontWeight.medium
                              : OperitFontWeight.medium,
                          color: widget.value
                              ? satin.primaryLabelColor
                              : scheme.onSurface.withValues(alpha: 0.86),
                        ),
                      ),
                    )
                  else
                    Flexible(
                      child: Text(
                        widget.label,
                        maxLines: 1,
                        overflow: TextOverflow.ellipsis,
                        style: theme.textTheme.labelSmall?.copyWith(
                          fontSize: 11.8,
                          fontWeight: widget.value
                              ? OperitFontWeight.medium
                              : OperitFontWeight.medium,
                          color: widget.value
                              ? satin.primaryLabelColor
                              : scheme.onSurface.withValues(alpha: 0.86),
                        ),
                      ),
                    ),
                  const SizedBox(width: 6),
                  AnimatedScale(
                    scale: widget.value ? 1.0 : 0.88,
                    duration: const Duration(milliseconds: 170),
                    curve: Curves.easeOutBack,
                    child: SizedBox(
                      width: 13,
                      height: 13,
                      child: CustomPaint(
                        painter: _MiniStatusNodePainter(
                          active: widget.value,
                          accentColor: scheme.primary,
                          idleColor: scheme.outlineVariant.withValues(
                            alpha: 0.65,
                          ),
                          checkColor: scheme.onPrimary,
                        ),
                      ),
                    ),
                  ),
                ],
              ),
            ),
          ),
        ),
      ),
    );

    if (widget.tooltip == null || widget.tooltip == widget.label) {
      return chip;
    }
    return Tooltip(
      message: widget.tooltip!,
      excludeFromSemantics: true,
      child: chip,
    );
  }
}

class _MiniStatusNodePainter extends CustomPainter {
  const _MiniStatusNodePainter({
    required this.active,
    required this.accentColor,
    required this.idleColor,
    required this.checkColor,
  });

  final bool active;
  final Color accentColor;
  final Color idleColor;
  final Color checkColor;

  @override
  void paint(Canvas canvas, Size size) {
    final center = Offset(size.width / 2, size.height / 2);
    final radius = (size.shortestSide - 1.5) / 2;
    if (!active) {
      canvas.drawCircle(
        center,
        radius,
        Paint()
          ..color = idleColor
          ..style = PaintingStyle.stroke
          ..strokeWidth = 1.1,
      );
      return;
    }
    canvas.drawCircle(center, radius + 0.5, Paint()..color = accentColor);
    final check = Path()
      ..moveTo(size.width * 0.28, size.height * 0.52)
      ..lineTo(size.width * 0.44, size.height * 0.68)
      ..lineTo(size.width * 0.74, size.height * 0.34);
    canvas.drawPath(
      check,
      Paint()
        ..color = checkColor
        ..style = PaintingStyle.stroke
        ..strokeWidth = 1.45
        ..strokeCap = StrokeCap.round
        ..strokeJoin = StrokeJoin.round,
    );
  }

  @override
  bool shouldRepaint(covariant _MiniStatusNodePainter oldDelegate) {
    return oldDelegate.active != active ||
        oldDelegate.accentColor != accentColor ||
        oldDelegate.idleColor != idleColor ||
        oldDelegate.checkColor != checkColor;
  }
}

class _SatinToggleGrid extends StatelessWidget {
  const _SatinToggleGrid({required this.children, this.maxColumns = 3});

  final List<Widget> children;
  final int maxColumns;

  @override
  Widget build(BuildContext context) {
    return LayoutBuilder(
      builder: (context, constraints) {
        const spacing = 6.0;
        final columns = constraints.maxWidth >= 292 && maxColumns >= 3
            ? 3
            : constraints.maxWidth >= 190
            ? (maxColumns < 2 ? 1 : 2)
            : 1;
        final tileWidth =
            (constraints.maxWidth - spacing * (columns - 1)) / columns;
        return Wrap(
          spacing: spacing,
          runSpacing: spacing,
          children: <Widget>[
            for (final child in children)
              SizedBox(width: tileWidth, child: child),
          ],
        );
      },
    );
  }
}

class _BubbleImageSatinCard extends StatelessWidget {
  const _BubbleImageSatinCard({
    required this.icon,
    required this.title,
    required this.active,
    required this.imageUri,
    required this.fileName,
    required this.chooseLabel,
    required this.adjustLabel,
    required this.clearTooltip,
    required this.renderMode,
    required this.onPick,
    required this.onAdjust,
    required this.onClear,
    required this.onRenderModeChanged,
  });

  final IconData icon;
  final String title;
  final bool active;
  final String? imageUri;
  final String fileName;
  final String chooseLabel;
  final String adjustLabel;
  final String clearTooltip;
  final String renderMode;
  final VoidCallback onPick;
  final VoidCallback onAdjust;
  final VoidCallback onClear;
  final ValueChanged<String> onRenderModeChanged;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    final satin = ThemeSatinPalette.of(theme);

    return Container(
      decoration: BoxDecoration(
        color: satin.trackFill,
        borderRadius: BorderRadius.circular(10.5),
        border: Border.all(
          color: active ? satin.primaryBorder : satin.trackBorder,
          width: 0.85,
        ),
      ),
      child: ClipRRect(
        borderRadius: BorderRadius.circular(9.8),
        child: Column(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: <Widget>[
            InkWell(
              onTap: onPick,
              child: Padding(
                padding: const EdgeInsets.symmetric(
                  horizontal: 10,
                  vertical: 8,
                ),
                child: Row(
                  children: <Widget>[
                    Container(
                      width: 30,
                      height: 30,
                      decoration: BoxDecoration(
                        color: active ? satin.primaryFill : satin.secondaryFill,
                        borderRadius: BorderRadius.circular(7.5),
                        border: Border.all(
                          color: active
                              ? satin.primaryBorder
                              : satin.secondaryBorder,
                          width: 0.8,
                        ),
                      ),
                      child: active && imageUri != null && imageUri!.isNotEmpty
                          ? ClipRRect(
                              borderRadius: BorderRadius.circular(6.8),
                              child: ThemeAssetImage(
                                storagePath: imageUri!,
                                fit: BoxFit.cover,
                              ),
                            )
                          : Icon(
                              icon,
                              size: 15.5,
                              color: active
                                  ? scheme.primary
                                  : scheme.onSurfaceVariant,
                            ),
                    ),
                    const SizedBox(width: 9),
                    Expanded(
                      child: Column(
                        mainAxisSize: MainAxisSize.min,
                        crossAxisAlignment: CrossAxisAlignment.start,
                        children: <Widget>[
                          Text(
                            title,
                            maxLines: 1,
                            overflow: TextOverflow.ellipsis,
                            style: theme.textTheme.labelMedium?.copyWith(
                              fontSize: 12,
                              fontWeight: OperitFontWeight.medium,
                              color: scheme.onSurface,
                            ),
                          ),
                          if (active) ...<Widget>[
                            const SizedBox(height: 1),
                            Text(
                              fileName,
                              maxLines: 1,
                              overflow: TextOverflow.ellipsis,
                              style: theme.textTheme.labelSmall?.copyWith(
                                fontSize: 10.5,
                                color: scheme.onSurfaceVariant,
                              ),
                            ),
                          ],
                        ],
                      ),
                    ),
                    const SizedBox(width: 6),
                    if (!active)
                      Container(
                        padding: const EdgeInsets.symmetric(
                          horizontal: 8,
                          vertical: 4,
                        ),
                        decoration: BoxDecoration(
                          color: satin.secondaryFill,
                          borderRadius: BorderRadius.circular(7),
                          border: Border.all(
                            color: satin.secondaryBorder,
                            width: 0.8,
                          ),
                        ),
                        child: Text(
                          chooseLabel,
                          style: theme.textTheme.labelSmall?.copyWith(
                            fontSize: 11,
                            fontWeight: OperitFontWeight.medium,
                            color: scheme.onSurface,
                          ),
                        ),
                      )
                    else
                      Row(
                        mainAxisSize: MainAxisSize.min,
                        children: <Widget>[
                          _MediaDockChip(
                            icon: Icons.tune_outlined,
                            label: adjustLabel,
                            emphasized: true,
                            onTap: onAdjust,
                          ),
                          const SizedBox(width: 5),
                          _MediaDockChip(
                            icon: Icons.image_outlined,
                            label:
                                context.l10n.uiAppearanceSettingsPanelLabel19,
                            onTap: onPick,
                          ),
                          const SizedBox(width: 2),
                          Tooltip(
                            message: clearTooltip,
                            child: InkWell(
                              borderRadius: BorderRadius.circular(999),
                              onTap: onClear,
                              child: SizedBox(
                                width: 26,
                                height: 26,
                                child: Icon(
                                  Icons.close,
                                  size: 14.5,
                                  color: scheme.onSurfaceVariant,
                                ),
                              ),
                            ),
                          ),
                        ],
                      ),
                  ],
                ),
              ),
            ),
            AnimatedSize(
              duration: const Duration(milliseconds: 200),
              curve: Curves.easeOutCubic,
              alignment: Alignment.topCenter,
              child: active
                  ? Container(
                      padding: const EdgeInsets.all(6),
                      decoration: BoxDecoration(
                        border: Border(
                          top: BorderSide(color: satin.trackBorder, width: 0.8),
                        ),
                      ),
                      child: _BubbleImageRenderModeSelector(
                        compact: true,
                        value: renderMode,
                        onChanged: onRenderModeChanged,
                      ),
                    )
                  : const SizedBox(width: double.infinity, height: 0),
            ),
          ],
        ),
      ),
    );
  }
}

_MessageDensity _densityFromSnapshot(ThemePreferenceSnapshot snapshot) {
  final average =
      (snapshot.bubbleUserContentPaddingLeft +
          snapshot.bubbleUserContentPaddingRight +
          snapshot.bubbleAiContentPaddingLeft +
          snapshot.bubbleAiContentPaddingRight) /
      4;
  return average <= 10 ? _MessageDensity.compact : _MessageDensity.comfortable;
}

class _ThemeModeSelector extends StatelessWidget {
  const _ThemeModeSelector({required this.value, required this.onChanged});

  final ThemeMode value;
  final ValueChanged<ThemeMode> onChanged;

  @override
  Widget build(BuildContext context) {
    final l10n = context.l10n;
    return SatinSegmentedControl<ThemeMode>(
      value: value,
      onChanged: onChanged,
      items: <({ThemeMode value, IconData? icon, String label})>[
        (
          value: ThemeMode.system,
          icon: Icons.brightness_auto_outlined,
          label: l10n.settingsAppearanceThemeSystem,
        ),
        (
          value: ThemeMode.light,
          icon: Icons.light_mode_outlined,
          label: l10n.settingsAppearanceThemeLight,
        ),
        (
          value: ThemeMode.dark,
          icon: Icons.dark_mode_outlined,
          label: l10n.settingsAppearanceThemeDark,
        ),
      ],
    );
  }
}

class _InlineInspectorDrawer extends StatelessWidget {
  const _InlineInspectorDrawer({required this.children});

  final List<Widget> children;

  @override
  Widget build(BuildContext context) {
    final scheme = Theme.of(context).colorScheme;
    final isDark = Theme.of(context).brightness == Brightness.dark;
    return Container(
      padding: const EdgeInsets.all(10),
      decoration: BoxDecoration(
        color: isDark
            ? Colors.black.withValues(alpha: 0.22)
            : scheme.surfaceContainerLowest.withValues(alpha: 0.72),
        borderRadius: BorderRadius.circular(11),
        border: Border.all(
          color: scheme.onSurface.withValues(alpha: isDark ? 0.06 : 0.08),
          width: 0.85,
        ),
      ),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        mainAxisSize: MainAxisSize.min,
        children: children,
      ),
    );
  }
}

class _AppearanceFieldBlock extends StatelessWidget {
  const _AppearanceFieldBlock({required this.label, required this.child});

  final String label;
  final Widget child;

  @override
  Widget build(BuildContext context) {
    final colorScheme = Theme.of(context).colorScheme;
    final textTheme = Theme.of(context).textTheme;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      mainAxisSize: MainAxisSize.min,
      children: <Widget>[
        Text(
          label,
          style: textTheme.bodyMedium?.copyWith(
            fontWeight: OperitFontWeight.medium,
            color: colorScheme.onSurface,
          ),
        ),
        const SizedBox(height: 6),
        child,
      ],
    );
  }
}

class _BackgroundMediaSelector extends StatelessWidget {
  const _BackgroundMediaSelector({
    required this.hasMedia,
    required this.enabled,
    required this.isVideo,
    required this.mediaUri,
    required this.mediaLabel,
    required this.chooseImageLabel,
    required this.chooseVideoLabel,
    required this.disableTooltip,
    required this.videoMuted,
    required this.videoLoop,
    required this.videoMutedLabel,
    required this.videoLoopLabel,
    required this.opacity,
    required this.opacityLabel,
    required this.blurRadius,
    required this.blurLabel,
    required this.onPickImage,
    required this.onPickVideo,
    required this.onRecropImage,
    required this.onClearMedia,
    required this.onToggleMuted,
    required this.onToggleLoop,
    required this.onPreviewOpacity,
    required this.onSaveOpacity,
    required this.onPreviewBlur,
    required this.onSaveBlur,
  });

  final bool hasMedia;
  final bool enabled;
  final bool isVideo;
  final String? mediaUri;
  final String mediaLabel;
  final String chooseImageLabel;
  final String chooseVideoLabel;
  final String disableTooltip;
  final bool videoMuted;
  final bool videoLoop;
  final String videoMutedLabel;
  final String videoLoopLabel;
  final double opacity;
  final String opacityLabel;
  final double blurRadius;
  final String blurLabel;
  final VoidCallback onPickImage;
  final VoidCallback onPickVideo;
  final VoidCallback? onRecropImage;
  final VoidCallback onClearMedia;
  final ValueChanged<bool> onToggleMuted;
  final ValueChanged<bool> onToggleLoop;
  final ValueChanged<double> onPreviewOpacity;
  final ValueChanged<double> onSaveOpacity;
  final ValueChanged<double> onPreviewBlur;
  final ValueChanged<double> onSaveBlur;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    final satin = ThemeSatinPalette.of(theme);

    if (!hasMedia) {
      return Container(
        decoration: BoxDecoration(
          color: satin.trackFill,
          borderRadius: BorderRadius.circular(12),
          border: Border.all(color: satin.trackBorder, width: 0.9),
        ),
        child: ClipRRect(
          borderRadius: BorderRadius.circular(11.2),
          child: Column(
            mainAxisSize: MainAxisSize.min,
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: <Widget>[
              SizedBox(
                height: 98,
                child: CustomPaint(
                  painter: _StageCanvasPainter(
                    accentColor: scheme.primary,
                    gridColor: scheme.onSurface.withValues(alpha: 0.055),
                    bracketColor: scheme.primary.withValues(alpha: 0.42),
                    ghostColor: scheme.onSurface.withValues(alpha: 0.08),
                  ),
                  child: Center(
                    child: Column(
                      mainAxisSize: MainAxisSize.min,
                      children: <Widget>[
                        Container(
                          width: 34,
                          height: 34,
                          decoration: BoxDecoration(
                            color: scheme.primary.withValues(alpha: 0.14),
                            shape: BoxShape.circle,
                            border: Border.all(
                              color: scheme.primary.withValues(alpha: 0.28),
                              width: 0.9,
                            ),
                          ),
                          child: Icon(
                            Icons.wallpaper_outlined,
                            size: 17,
                            color: scheme.primary,
                          ),
                        ),
                        const SizedBox(height: 6),
                        Text(
                          context.l10n.uiAppearanceSettingsPanelChildren4,
                          style: theme.textTheme.labelSmall?.copyWith(
                            fontSize: 11,
                            fontWeight: OperitFontWeight.medium,
                            color: scheme.onSurfaceVariant,
                          ),
                        ),
                      ],
                    ),
                  ),
                ),
              ),
              Container(
                decoration: BoxDecoration(
                  color: satin.secondaryFill.withValues(alpha: 0.56),
                  border: Border(
                    top: BorderSide(color: satin.trackBorder, width: 0.8),
                  ),
                ),
                padding: const EdgeInsets.all(8),
                child: Row(
                  children: <Widget>[
                    Expanded(
                      child: _BackgroundMediaPickTile(
                        height: 54,
                        icon: Icons.image_outlined,
                        label: chooseImageLabel,
                        caption: context.l10n.uiAppearanceSettingsPanelCaption3,
                        onTap: onPickImage,
                      ),
                    ),
                    const SizedBox(width: 8),
                    Expanded(
                      child: _BackgroundMediaPickTile(
                        height: 54,
                        icon: Icons.movie_creation_outlined,
                        label: chooseVideoLabel,
                        caption: 'MP4 · WEBM',
                        onTap: onPickVideo,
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

    final statusBadgeText = !enabled
        ? context.l10n.uiEnabledMcpServersDialogItemBuilder
        : isVideo
        ? context.l10n.settingsModelCapabilityVideo
        : context.l10n.settingsModelCapabilityImage;
    final previewBlurSigma = enabled && blurRadius >= 0.5
        ? (blurRadius / 40.0) * 5.0
        : 0.0;
    final previewVisualOpacity = enabled
        ? 0.45 + ((opacity - 0.1) / 0.7).clamp(0.0, 1.0) * 0.55
        : 0.35;
    final blurValueText = blurRadius < 0.5
        ? context.l10n.close
        : '${blurRadius.round()} px';

    return Container(
      decoration: BoxDecoration(
        color: satin.trackFill,
        borderRadius: BorderRadius.circular(11),
        border: Border.all(color: satin.trackBorder, width: 0.9),
      ),
      child: ClipRRect(
        borderRadius: BorderRadius.circular(10.5),
        child: Column(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: <Widget>[
            SizedBox(
              height: 112,
              child: Stack(
                fit: StackFit.expand,
                children: <Widget>[
                  AnimatedOpacity(
                    duration: const Duration(milliseconds: 180),
                    curve: Curves.easeOutCubic,
                    opacity: previewVisualOpacity,
                    child: !isVideo && mediaUri != null
                        ? ImageFiltered(
                            enabled: previewBlurSigma > 0,
                            imageFilter: ui.ImageFilter.blur(
                              sigmaX: previewBlurSigma,
                              sigmaY: previewBlurSigma,
                              tileMode: TileMode.clamp,
                            ),
                            child: ThemeAssetImage(
                              storagePath: mediaUri!,
                              fit: BoxFit.cover,
                            ),
                          )
                        : DecoratedBox(
                            decoration: BoxDecoration(
                              gradient: LinearGradient(
                                begin: Alignment.topLeft,
                                end: Alignment.bottomRight,
                                colors: <Color>[
                                  Color.alphaBlend(
                                    scheme.primary.withValues(alpha: 0.18),
                                    scheme.surfaceContainerHigh,
                                  ),
                                  scheme.surfaceContainerLowest,
                                ],
                              ),
                            ),
                            child: Center(
                              child: Column(
                                mainAxisSize: MainAxisSize.min,
                                children: <Widget>[
                                  Icon(
                                    Icons.play_circle_outline,
                                    size: 30,
                                    color: scheme.primary,
                                  ),
                                  const SizedBox(height: 4),
                                  Padding(
                                    padding: const EdgeInsets.symmetric(
                                      horizontal: 16,
                                    ),
                                    child: Text(
                                      mediaLabel,
                                      maxLines: 1,
                                      overflow: TextOverflow.ellipsis,
                                      style: theme.textTheme.labelSmall
                                          ?.copyWith(
                                            color: scheme.onSurfaceVariant,
                                          ),
                                    ),
                                  ),
                                ],
                              ),
                            ),
                          ),
                  ),
                  const Positioned.fill(
                    child: DecoratedBox(
                      decoration: BoxDecoration(
                        gradient: LinearGradient(
                          begin: Alignment.topCenter,
                          end: Alignment.center,
                          colors: <Color>[Color(0x78000000), Color(0x00000000)],
                        ),
                      ),
                    ),
                  ),
                  Positioned(
                    top: 8,
                    left: 8,
                    right: 40,
                    child: Align(
                      alignment: AlignmentDirectional.centerStart,
                      child: Container(
                        padding: const EdgeInsets.symmetric(
                          horizontal: 8,
                          vertical: 3,
                        ),
                        decoration: BoxDecoration(
                          color: Colors.black.withValues(alpha: 0.56),
                          borderRadius: BorderRadius.circular(999),
                          border: Border.all(
                            color: Colors.white.withValues(alpha: 0.14),
                            width: 0.7,
                          ),
                        ),
                        child: Row(
                          mainAxisSize: MainAxisSize.min,
                          children: <Widget>[
                            Icon(
                              isVideo
                                  ? Icons.movie_creation_outlined
                                  : Icons.image_outlined,
                              size: 12,
                              color: Colors.white.withValues(alpha: 0.92),
                            ),
                            const SizedBox(width: 5),
                            Flexible(
                              child: Text(
                                '$statusBadgeText · $mediaLabel',
                                maxLines: 1,
                                overflow: TextOverflow.ellipsis,
                                style: const TextStyle(
                                  color: Colors.white,
                                  fontSize: 11,
                                  fontWeight: OperitFontWeight.medium,
                                  height: 1.2,
                                ),
                              ),
                            ),
                          ],
                        ),
                      ),
                    ),
                  ),
                  Positioned(
                    top: 7,
                    right: 7,
                    child: Tooltip(
                      message: disableTooltip,
                      child: Material(
                        color: Colors.black.withValues(alpha: 0.56),
                        shape: CircleBorder(
                          side: BorderSide(
                            color: Colors.white.withValues(alpha: 0.16),
                            width: 0.7,
                          ),
                        ),
                        clipBehavior: Clip.antiAlias,
                        child: InkWell(
                          onTap: onClearMedia,
                          child: const SizedBox(
                            width: 26,
                            height: 26,
                            child: Icon(
                              Icons.close,
                              size: 14,
                              color: Colors.white,
                            ),
                          ),
                        ),
                      ),
                    ),
                  ),
                ],
              ),
            ),
            Container(
              decoration: BoxDecoration(
                color: satin.trackFill,
                border: Border(
                  top: BorderSide(color: satin.trackBorder, width: 0.8),
                ),
              ),
              padding: const EdgeInsets.symmetric(horizontal: 8, vertical: 6),
              child: isVideo
                  ? Wrap(
                      spacing: 6,
                      runSpacing: 6,
                      alignment: WrapAlignment.spaceBetween,
                      crossAxisAlignment: WrapCrossAlignment.center,
                      children: <Widget>[
                        Row(
                          mainAxisSize: MainAxisSize.min,
                          children: <Widget>[
                            _MediaDockChip(
                              icon: Icons.movie_creation_outlined,
                              label:
                                  context.l10n.uiAppearanceSettingsPanelLabel20,
                              emphasized: true,
                              onTap: onPickVideo,
                            ),
                            const SizedBox(width: 6),
                            _MediaDockChip(
                              icon: Icons.image_outlined,
                              label:
                                  context.l10n.uiAppearanceSettingsPanelLabel21,
                              onTap: onPickImage,
                            ),
                          ],
                        ),
                        Row(
                          mainAxisSize: MainAxisSize.min,
                          children: <Widget>[
                            _MediaSwitchPill(
                              icon: videoMuted
                                  ? Icons.volume_off_outlined
                                  : Icons.volume_up_outlined,
                              label: videoMutedLabel,
                              active: videoMuted,
                              onTap: () => onToggleMuted(!videoMuted),
                            ),
                            const SizedBox(width: 5),
                            _MediaSwitchPill(
                              icon: Icons.repeat_outlined,
                              label: videoLoopLabel,
                              active: videoLoop,
                              onTap: () => onToggleLoop(!videoLoop),
                            ),
                          ],
                        ),
                      ],
                    )
                  : Wrap(
                      spacing: 6,
                      runSpacing: 6,
                      crossAxisAlignment: WrapCrossAlignment.center,
                      children: <Widget>[
                        if (onRecropImage != null)
                          _MediaDockChip(
                            icon: Icons.crop_outlined,
                            label:
                                context.l10n.uiAppearanceSettingsPanelLabel22,
                            emphasized: true,
                            onTap: onRecropImage!,
                          ),
                        _MediaDockChip(
                          icon: Icons.image_outlined,
                          label: context.l10n.uiAppearanceSettingsPanelLabel19,
                          onTap: onPickImage,
                        ),
                        _MediaDockChip(
                          icon: Icons.movie_creation_outlined,
                          label: context.l10n.settingsModelCapabilityVideo,
                          onTap: onPickVideo,
                        ),
                      ],
                    ),
            ),
            AnimatedSize(
              duration: const Duration(milliseconds: 240),
              curve: Curves.easeOutCubic,
              alignment: Alignment.topCenter,
              child: enabled
                  ? Container(
                      height: 38,
                      decoration: BoxDecoration(
                        color: satin.trackFill,
                        border: Border(
                          top: BorderSide(color: satin.trackBorder, width: 0.8),
                        ),
                      ),
                      child: Row(
                        crossAxisAlignment: CrossAxisAlignment.stretch,
                        children: <Widget>[
                          Expanded(
                            child: SatinScrubCapsule(
                              icon: Icons.opacity_outlined,
                              label: opacityLabel,
                              valueText: '${(opacity * 100).round()}%',
                              semanticStep: 0.01,
                              semanticValueFormatter: (value) =>
                                  '${(value * 100).round()}%',
                              value: opacity,
                              min: 0.1,
                              max: 0.8,
                              tickCount: 7,
                              isActiveValue: true,
                              onChanged: onPreviewOpacity,
                              onChangeEnd: onSaveOpacity,
                            ),
                          ),
                          Container(width: 0.8, color: satin.trackBorder),
                          Expanded(
                            child: SatinScrubCapsule(
                              icon: Icons.blur_on_outlined,
                              label: blurLabel,
                              valueText: blurValueText,
                              semanticStep: 1,
                              semanticValueFormatter: (value) => value < 0.5
                                  ? context.l10n.close
                                  : '${value.round()} px',
                              value: blurRadius,
                              min: 0,
                              max: 40,
                              tickCount: 8,
                              isActiveValue: blurRadius >= 0.5,
                              onChanged: onPreviewBlur,
                              onChangeEnd: onSaveBlur,
                            ),
                          ),
                        ],
                      ),
                    )
                  : const SizedBox(width: double.infinity, height: 0),
            ),
          ],
        ),
      ),
    );
  }
}

class _StageCanvasPainter extends CustomPainter {
  const _StageCanvasPainter({
    required this.accentColor,
    required this.gridColor,
    required this.bracketColor,
    required this.ghostColor,
  });

  final Color accentColor;
  final Color gridColor;
  final Color bracketColor;
  final Color ghostColor;

  @override
  void paint(Canvas canvas, Size size) {
    final spotlight = Paint()
      ..shader = ui.Gradient.radial(
        Offset(size.width * 0.5, size.height * 0.45),
        size.width * 0.55,
        <Color>[
          accentColor.withValues(alpha: 0.14),
          accentColor.withValues(alpha: 0.03),
          Colors.transparent,
        ],
        const <double>[0.0, 0.52, 1.0],
      );
    canvas.drawRect(Offset.zero & size, spotlight);

    final gridPaint = Paint()
      ..color = gridColor
      ..strokeWidth = 0.7;
    const step = 22.0;
    for (double x = step; x < size.width; x += step) {
      canvas.drawLine(Offset(x, 0), Offset(x, size.height), gridPaint);
    }
    for (double y = step; y < size.height; y += step) {
      canvas.drawLine(Offset(0, y), Offset(size.width, y), gridPaint);
    }

    // Subtle viewfinder corner ticks
    final bracketPaint = Paint()
      ..color = bracketColor
      ..style = PaintingStyle.stroke
      ..strokeWidth = 1.15
      ..strokeCap = StrokeCap.round;
    const m = 10.0;
    const arm = 9.0;
    canvas.drawPath(
      Path()
        ..moveTo(m, m + arm)
        ..lineTo(m, m)
        ..lineTo(m + arm, m)
        ..moveTo(size.width - m - arm, m)
        ..lineTo(size.width - m, m)
        ..lineTo(size.width - m, m + arm)
        ..moveTo(m, size.height - m - arm)
        ..lineTo(m, size.height - m)
        ..lineTo(m + arm, size.height - m)
        ..moveTo(size.width - m - arm, size.height - m)
        ..lineTo(size.width - m, size.height - m)
        ..lineTo(size.width - m, size.height - m - arm),
      bracketPaint,
    );

    // Ghost mini chat silhouettes on flanks so the canvas reads as app backdrop
    final ghostPaint = Paint()
      ..color = ghostColor
      ..style = PaintingStyle.fill;
    canvas.drawRRect(
      RRect.fromRectAndRadius(
        Rect.fromLTWH(20, 18, 44, 11),
        const Radius.circular(5.5),
      ),
      ghostPaint,
    );
    canvas.drawRRect(
      RRect.fromRectAndRadius(
        Rect.fromLTWH(size.width - 70, size.height - 28, 50, 11),
        const Radius.circular(5.5),
      ),
      ghostPaint,
    );
  }

  @override
  bool shouldRepaint(covariant _StageCanvasPainter oldDelegate) {
    return oldDelegate.accentColor != accentColor ||
        oldDelegate.gridColor != gridColor ||
        oldDelegate.bracketColor != bracketColor ||
        oldDelegate.ghostColor != ghostColor;
  }
}

class _BackgroundMediaPickTile extends StatefulWidget {
  const _BackgroundMediaPickTile({
    required this.icon,
    required this.label,
    required this.caption,
    required this.onTap,
    this.height = 78,
  });

  final IconData icon;
  final String label;
  final String caption;
  final VoidCallback onTap;
  final double height;

  @override
  State<_BackgroundMediaPickTile> createState() =>
      _BackgroundMediaPickTileState();
}

class _BackgroundMediaPickTileState extends State<_BackgroundMediaPickTile> {
  bool _hovered = false;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    final satin = ThemeSatinPalette.of(theme);

    return MouseRegion(
      onEnter: (_) => setState(() => _hovered = true),
      onExit: (_) => setState(() => _hovered = false),
      child: Material(
        color: _hovered
            ? satin.primaryFill.withValues(alpha: 0.45)
            : satin.trackFill,
        shape: RoundedRectangleBorder(
          borderRadius: BorderRadius.circular(10),
          side: BorderSide(
            color: _hovered
                ? scheme.primary.withValues(alpha: 0.36)
                : satin.trackBorder,
            width: 0.9,
          ),
        ),
        clipBehavior: Clip.antiAlias,
        child: InkWell(
          onTap: widget.onTap,
          child: SizedBox(
            height: widget.height,
            child: Padding(
              padding: const EdgeInsets.symmetric(horizontal: 10, vertical: 8),
              child: Row(
                children: <Widget>[
                  AnimatedScale(
                    scale: _hovered ? 1.07 : 1.0,
                    duration: const Duration(milliseconds: 160),
                    curve: Curves.easeOutBack,
                    child: Container(
                      width: 32,
                      height: 32,
                      decoration: BoxDecoration(
                        color: _hovered
                            ? scheme.primary.withValues(alpha: 0.16)
                            : satin.secondaryFill,
                        borderRadius: BorderRadius.circular(8.5),
                        border: Border.all(
                          color: _hovered
                              ? scheme.primary.withValues(alpha: 0.35)
                              : satin.secondaryBorder,
                          width: 0.8,
                        ),
                      ),
                      child: Icon(widget.icon, size: 16, color: scheme.primary),
                    ),
                  ),
                  const SizedBox(width: 9),
                  Expanded(
                    child: Column(
                      mainAxisAlignment: MainAxisAlignment.center,
                      crossAxisAlignment: CrossAxisAlignment.start,
                      children: <Widget>[
                        Text(
                          widget.label,
                          maxLines: 1,
                          overflow: TextOverflow.ellipsis,
                          style: theme.textTheme.bodySmall?.copyWith(
                            fontSize: 12,
                            fontWeight: OperitFontWeight.medium,
                            color: scheme.onSurface,
                          ),
                        ),
                        const SizedBox(height: 1),
                        Text(
                          widget.caption,
                          maxLines: 1,
                          overflow: TextOverflow.ellipsis,
                          style: theme.textTheme.labelSmall?.copyWith(
                            fontSize: 10.5,
                            color: scheme.onSurfaceVariant,
                          ),
                        ),
                      ],
                    ),
                  ),
                ],
              ),
            ),
          ),
        ),
      ),
    );
  }
}

class _MediaDockChip extends StatelessWidget {
  const _MediaDockChip({
    required this.icon,
    required this.label,
    required this.onTap,
    this.emphasized = false,
  });

  final IconData icon;
  final String label;
  final VoidCallback onTap;
  final bool emphasized;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    final satin = ThemeSatinPalette.of(theme);

    return Material(
      color: emphasized ? satin.primaryFill : satin.secondaryFill,
      shape: RoundedRectangleBorder(
        borderRadius: BorderRadius.circular(7),
        side: BorderSide(
          color: emphasized ? satin.primaryBorder : satin.secondaryBorder,
          width: 0.8,
        ),
      ),
      clipBehavior: Clip.antiAlias,
      child: InkWell(
        onTap: onTap,
        child: Padding(
          padding: const EdgeInsets.symmetric(horizontal: 8, vertical: 5),
          child: Row(
            mainAxisSize: MainAxisSize.min,
            children: <Widget>[
              Icon(
                icon,
                size: 13.5,
                color: emphasized
                    ? satin.primaryLabelColor
                    : scheme.onSurfaceVariant,
              ),
              const SizedBox(width: 4),
              Text(
                label,
                style: theme.textTheme.labelSmall?.copyWith(
                  fontSize: 11.5,
                  fontWeight: OperitFontWeight.medium,
                  color: emphasized
                      ? satin.primaryLabelColor
                      : scheme.onSurface,
                ),
              ),
            ],
          ),
        ),
      ),
    );
  }
}

class _MediaSwitchPill extends StatelessWidget {
  const _MediaSwitchPill({
    required this.icon,
    required this.label,
    required this.active,
    required this.onTap,
  });

  final IconData icon;
  final String label;
  final bool active;
  final VoidCallback onTap;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    final satin = ThemeSatinPalette.of(theme);

    return Material(
      color: active ? satin.primaryFill : Colors.transparent,
      shape: RoundedRectangleBorder(
        borderRadius: BorderRadius.circular(7),
        side: BorderSide(
          color: active ? satin.primaryBorder : satin.trackBorder,
          width: 0.8,
        ),
      ),
      clipBehavior: Clip.antiAlias,
      child: InkWell(
        onTap: onTap,
        child: Padding(
          padding: const EdgeInsets.symmetric(horizontal: 7, vertical: 5),
          child: Row(
            mainAxisSize: MainAxisSize.min,
            children: <Widget>[
              Icon(
                icon,
                size: 13,
                color: active
                    ? satin.primaryLabelColor
                    : scheme.onSurfaceVariant,
              ),
              const SizedBox(width: 4),
              Text(
                label,
                style: theme.textTheme.labelSmall?.copyWith(
                  fontSize: 11,
                  fontWeight: OperitFontWeight.medium,
                  color: active
                      ? satin.primaryLabelColor
                      : scheme.onSurfaceVariant,
                ),
              ),
            ],
          ),
        ),
      ),
    );
  }
}

class _SidebarBackgroundEditor extends StatelessWidget {
  const _SidebarBackgroundEditor({
    required this.color,
    required this.hasCustomColor,
    required this.colorLabel,
    required this.resetColorTooltip,
    required this.hasImage,
    required this.enabled,
    required this.imageUri,
    required this.fileName,
    required this.chooseImageLabel,
    required this.disableTooltip,
    required this.opacity,
    required this.opacityLabel,
    required this.onPickColor,
    required this.onResetColor,
    required this.onPickImage,
    required this.onRecropImage,
    required this.onClearImage,
    required this.onPreviewOpacity,
    required this.onSaveOpacity,
  });

  final Color color;
  final bool hasCustomColor;
  final String colorLabel;
  final String resetColorTooltip;
  final bool hasImage;
  final bool enabled;
  final String? imageUri;
  final String fileName;
  final String chooseImageLabel;
  final String disableTooltip;
  final double opacity;
  final String opacityLabel;
  final VoidCallback onPickColor;
  final VoidCallback? onResetColor;
  final VoidCallback onPickImage;
  final VoidCallback? onRecropImage;
  final VoidCallback? onClearImage;
  final ValueChanged<double> onPreviewOpacity;
  final ValueChanged<double> onSaveOpacity;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    final satin = ThemeSatinPalette.of(theme);
    final hex = color
        .toARGB32()
        .toRadixString(16)
        .padLeft(8, '0')
        .substring(2)
        .toUpperCase();

    return AnimatedSize(
      duration: const Duration(milliseconds: 220),
      curve: Curves.easeOutCubic,
      alignment: Alignment.topCenter,
      child: AnimatedSwitcher(
        duration: const Duration(milliseconds: 180),
        transitionBuilder: (child, animation) =>
            FadeTransition(opacity: animation, child: child),
        switchInCurve: Curves.easeOutCubic,
        switchOutCurve: Curves.easeInCubic,
        child: !hasImage || imageUri == null
            ? Row(
                key: const ValueKey<String>('sidebar-empty'),
                children: <Widget>[
                  Expanded(
                    child: _SidebarColorPickTile(
                      label: colorLabel,
                      hex: hex,
                      color: color,
                      hasCustomColor: hasCustomColor,
                      resetTooltip: resetColorTooltip,
                      onTap: onPickColor,
                      onReset: onResetColor,
                    ),
                  ),
                  const SizedBox(width: 8),
                  Expanded(
                    child: _BackgroundMediaPickTile(
                      icon: Icons.add_photo_alternate_outlined,
                      label: chooseImageLabel,
                      caption: context.l10n.uiAppearanceSettingsPanelCaption4,
                      onTap: onPickImage,
                    ),
                  ),
                ],
              )
            : Container(
                key: const ValueKey<String>('sidebar-active'),
                decoration: BoxDecoration(
                  color: satin.trackFill,
                  borderRadius: BorderRadius.circular(11),
                  border: Border.all(color: satin.trackBorder, width: 0.9),
                ),
                child: ClipRRect(
                  borderRadius: BorderRadius.circular(10.5),
                  child: Column(
                    mainAxisSize: MainAxisSize.min,
                    crossAxisAlignment: CrossAxisAlignment.stretch,
                    children: <Widget>[
                      SizedBox(
                        height: 92,
                        child: Stack(
                          fit: StackFit.expand,
                          children: <Widget>[
                            AnimatedOpacity(
                              duration: const Duration(milliseconds: 180),
                              curve: Curves.easeOutCubic,
                              opacity: enabled ? 0.22 : 0.08,
                              child: ImageFiltered(
                                imageFilter: ui.ImageFilter.blur(
                                  sigmaX: 10,
                                  sigmaY: 10,
                                  tileMode: TileMode.clamp,
                                ),
                                child: ThemeAssetImage(
                                  storagePath: imageUri!,
                                  fit: BoxFit.cover,
                                ),
                              ),
                            ),
                            Positioned.fill(
                              child: DecoratedBox(
                                decoration: BoxDecoration(
                                  gradient: LinearGradient(
                                    begin: Alignment.centerLeft,
                                    end: Alignment.centerRight,
                                    colors: <Color>[
                                      color.withValues(alpha: 0.24),
                                      satin.trackFill.withValues(alpha: 0.72),
                                    ],
                                  ),
                                ),
                              ),
                            ),
                            Padding(
                              padding: const EdgeInsets.fromLTRB(10, 9, 40, 9),
                              child: Row(
                                children: <Widget>[
                                  _SidebarMiniPreviewFrame(
                                    color: color,
                                    imageUri: imageUri!,
                                    enabled: enabled,
                                    opacity: opacity,
                                  ),
                                  const SizedBox(width: 11),
                                  Expanded(
                                    child: Column(
                                      mainAxisAlignment:
                                          MainAxisAlignment.center,
                                      crossAxisAlignment:
                                          CrossAxisAlignment.start,
                                      children: <Widget>[
                                        Container(
                                          padding: const EdgeInsets.symmetric(
                                            horizontal: 7,
                                            vertical: 2.5,
                                          ),
                                          decoration: BoxDecoration(
                                            color: enabled
                                                ? satin.primaryFill
                                                : satin.secondaryFill,
                                            borderRadius: BorderRadius.circular(
                                              999,
                                            ),
                                            border: Border.all(
                                              color: enabled
                                                  ? satin.primaryBorder
                                                  : satin.secondaryBorder,
                                              width: 0.7,
                                            ),
                                          ),
                                          child: Row(
                                            mainAxisSize: MainAxisSize.min,
                                            children: <Widget>[
                                              Container(
                                                width: 6,
                                                height: 6,
                                                decoration: BoxDecoration(
                                                  shape: BoxShape.circle,
                                                  color: enabled
                                                      ? scheme.primary
                                                      : scheme.onSurfaceVariant,
                                                ),
                                              ),
                                              const SizedBox(width: 5),
                                              Text(
                                                enabled
                                                    ? context
                                                          .l10n
                                                          .uiAppearanceSettingsPanelChildren5
                                                    : context
                                                          .l10n
                                                          .uiEnabledMcpServersDialogItemBuilder,
                                                style: theme
                                                    .textTheme
                                                    .labelSmall
                                                    ?.copyWith(
                                                      fontSize: 10.5,
                                                      fontWeight:
                                                          OperitFontWeight
                                                              .medium,
                                                      color: enabled
                                                          ? satin
                                                                .primaryLabelColor
                                                          : scheme
                                                                .onSurfaceVariant,
                                                      height: 1.2,
                                                    ),
                                              ),
                                            ],
                                          ),
                                        ),
                                        const SizedBox(height: 5),
                                        Text(
                                          fileName,
                                          maxLines: 1,
                                          overflow: TextOverflow.ellipsis,
                                          style: theme.textTheme.bodySmall
                                              ?.copyWith(
                                                fontSize: 12.5,
                                                fontWeight:
                                                    OperitFontWeight.medium,
                                                color: scheme.onSurface,
                                              ),
                                        ),
                                        const SizedBox(height: 1),
                                        Text(
                                          context.l10n
                                              .uiAppearanceSettingsPanelChildren6(
                                                (hex).toString(),
                                                (hasCustomColor).toString(),
                                              ),
                                          maxLines: 1,
                                          overflow: TextOverflow.ellipsis,
                                          style: theme.textTheme.labelSmall
                                              ?.copyWith(
                                                fontSize: 10.5,
                                                color: scheme.onSurfaceVariant,
                                                fontFeatures: const <FontFeature>[
                                                  FontFeature.tabularFigures(),
                                                ],
                                              ),
                                        ),
                                      ],
                                    ),
                                  ),
                                ],
                              ),
                            ),
                            if (onClearImage != null)
                              Positioned(
                                top: 7,
                                right: 7,
                                child: Tooltip(
                                  message: disableTooltip,
                                  child: Material(
                                    color: Colors.black.withValues(alpha: 0.52),
                                    shape: CircleBorder(
                                      side: BorderSide(
                                        color: Colors.white.withValues(
                                          alpha: 0.16,
                                        ),
                                        width: 0.7,
                                      ),
                                    ),
                                    clipBehavior: Clip.antiAlias,
                                    child: InkWell(
                                      onTap: onClearImage,
                                      child: const SizedBox(
                                        width: 26,
                                        height: 26,
                                        child: Icon(
                                          Icons.close,
                                          size: 14,
                                          color: Colors.white,
                                        ),
                                      ),
                                    ),
                                  ),
                                ),
                              ),
                          ],
                        ),
                      ),
                      Container(
                        decoration: BoxDecoration(
                          color: satin.trackFill,
                          border: Border(
                            top: BorderSide(
                              color: satin.trackBorder,
                              width: 0.8,
                            ),
                          ),
                        ),
                        padding: const EdgeInsets.symmetric(
                          horizontal: 8,
                          vertical: 6,
                        ),
                        child: Wrap(
                          spacing: 6,
                          runSpacing: 6,
                          alignment: WrapAlignment.spaceBetween,
                          crossAxisAlignment: WrapCrossAlignment.center,
                          children: <Widget>[
                            Row(
                              mainAxisSize: MainAxisSize.min,
                              children: <Widget>[
                                if (onRecropImage != null) ...<Widget>[
                                  _MediaDockChip(
                                    icon: Icons.crop_outlined,
                                    label: context
                                        .l10n
                                        .uiAppearanceSettingsPanelLabel22,
                                    emphasized: true,
                                    onTap: onRecropImage!,
                                  ),
                                  const SizedBox(width: 6),
                                ],
                                _MediaDockChip(
                                  icon: Icons.image_outlined,
                                  label: context
                                      .l10n
                                      .uiAppearanceSettingsPanelLabel19,
                                  onTap: onPickImage,
                                ),
                              ],
                            ),
                            _SidebarColorDockChip(
                              color: color,
                              hex: hex,
                              hasCustomColor: hasCustomColor,
                              resetTooltip: resetColorTooltip,
                              onTap: onPickColor,
                              onReset: onResetColor,
                            ),
                          ],
                        ),
                      ),
                      AnimatedSize(
                        duration: const Duration(milliseconds: 240),
                        curve: Curves.easeOutCubic,
                        alignment: Alignment.topCenter,
                        child: enabled
                            ? Container(
                                height: 38,
                                decoration: BoxDecoration(
                                  color: satin.trackFill,
                                  border: Border(
                                    top: BorderSide(
                                      color: satin.trackBorder,
                                      width: 0.8,
                                    ),
                                  ),
                                ),
                                child: SatinScrubCapsule(
                                  icon: Icons.opacity_outlined,
                                  label: opacityLabel,
                                  valueText: '${(opacity * 100).round()}%',
                                  semanticStep: 0.01,
                                  semanticValueFormatter: (value) =>
                                      '${(value * 100).round()}%',
                                  value: opacity,
                                  min: 0,
                                  max: 1,
                                  isActiveValue: opacity > 0.01,
                                  onChanged: onPreviewOpacity,
                                  onChangeEnd: onSaveOpacity,
                                ),
                              )
                            : const SizedBox(width: double.infinity, height: 0),
                      ),
                    ],
                  ),
                ),
              ),
      ),
    );
  }
}

class _SidebarColorPickTile extends StatefulWidget {
  const _SidebarColorPickTile({
    required this.label,
    required this.hex,
    required this.color,
    required this.hasCustomColor,
    required this.resetTooltip,
    required this.onTap,
    required this.onReset,
  });

  final String label;
  final String hex;
  final Color color;
  final bool hasCustomColor;
  final String resetTooltip;
  final VoidCallback onTap;
  final VoidCallback? onReset;

  @override
  State<_SidebarColorPickTile> createState() => _SidebarColorPickTileState();
}

class _SidebarColorPickTileState extends State<_SidebarColorPickTile> {
  bool _hovered = false;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    final satin = ThemeSatinPalette.of(theme);

    return MouseRegion(
      onEnter: (_) => setState(() => _hovered = true),
      onExit: (_) => setState(() => _hovered = false),
      child: Material(
        color: satin.trackFill,
        shape: RoundedRectangleBorder(
          borderRadius: BorderRadius.circular(11),
          side: BorderSide(
            color: _hovered
                ? scheme.primary.withValues(alpha: 0.42)
                : satin.trackBorder,
            width: 0.9,
          ),
        ),
        clipBehavior: Clip.antiAlias,
        child: InkWell(
          onTap: widget.onTap,
          child: SizedBox(
            height: 78,
            child: Padding(
              padding: const EdgeInsets.symmetric(horizontal: 10, vertical: 10),
              child: Row(
                children: <Widget>[
                  AnimatedScale(
                    scale: _hovered ? 1.05 : 1.0,
                    duration: const Duration(milliseconds: 160),
                    curve: Curves.easeOutCubic,
                    child: _SidebarMiniPreviewFrame(
                      width: 28,
                      height: 48,
                      radius: 7,
                      color: widget.color,
                    ),
                  ),
                  const SizedBox(width: 9),
                  Expanded(
                    child: Column(
                      mainAxisAlignment: MainAxisAlignment.center,
                      crossAxisAlignment: CrossAxisAlignment.start,
                      children: <Widget>[
                        Text(
                          widget.label,
                          maxLines: 1,
                          overflow: TextOverflow.ellipsis,
                          style: theme.textTheme.bodySmall?.copyWith(
                            fontSize: 12.5,
                            fontWeight: OperitFontWeight.medium,
                            color: scheme.onSurface,
                          ),
                        ),
                        const SizedBox(height: 2),
                        Text(
                          '#${widget.hex}${widget.hasCustomColor ? context.l10n.uiAppearanceSettingsPanelChildren7 : context.l10n.uiAppearanceSettingsPanelChildren8}',
                          maxLines: 1,
                          overflow: TextOverflow.ellipsis,
                          style: theme.textTheme.labelSmall?.copyWith(
                            fontSize: 10.5,
                            color: scheme.onSurfaceVariant,
                            fontFeatures: const <FontFeature>[
                              FontFeature.tabularFigures(),
                            ],
                          ),
                        ),
                      ],
                    ),
                  ),
                  if (widget.hasCustomColor &&
                      widget.onReset != null) ...<Widget>[
                    const SizedBox(width: 4),
                    Tooltip(
                      message: widget.resetTooltip,
                      child: Material(
                        color: satin.secondaryFill,
                        shape: CircleBorder(
                          side: BorderSide(
                            color: satin.secondaryBorder,
                            width: 0.7,
                          ),
                        ),
                        clipBehavior: Clip.antiAlias,
                        child: InkWell(
                          onTap: widget.onReset,
                          child: SizedBox(
                            width: 26,
                            height: 26,
                            child: Icon(
                              Icons.restart_alt,
                              size: 14,
                              color: scheme.onSurfaceVariant,
                            ),
                          ),
                        ),
                      ),
                    ),
                  ] else ...<Widget>[
                    const SizedBox(width: 4),
                    Icon(
                      Icons.palette_outlined,
                      size: 15,
                      color: _hovered
                          ? scheme.primary
                          : scheme.onSurfaceVariant.withValues(alpha: 0.78),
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

class _SidebarMiniPreviewFrame extends StatelessWidget {
  const _SidebarMiniPreviewFrame({
    required this.color,
    this.imageUri,
    this.enabled = false,
    this.opacity = 1.0,
    this.width = 34,
    this.height = 74,
    this.radius = 8,
  });

  final Color color;
  final String? imageUri;
  final bool enabled;
  final double opacity;
  final double width;
  final double height;
  final double radius;

  @override
  Widget build(BuildContext context) {
    final isDarkColor =
        ThemeData.estimateBrightnessForColor(color) == Brightness.dark;
    final strokeColor = isDarkColor
        ? Colors.white.withValues(alpha: 0.16)
        : Colors.black.withValues(alpha: 0.14);
    final skeletonStrong = (isDarkColor ? Colors.white : Colors.black)
        .withValues(alpha: 0.34);
    final skeletonSoft = (isDarkColor ? Colors.white : Colors.black).withValues(
      alpha: 0.16,
    );

    return AnimatedContainer(
      duration: const Duration(milliseconds: 200),
      curve: Curves.easeOutCubic,
      width: width,
      height: height,
      decoration: BoxDecoration(
        color: color,
        borderRadius: BorderRadius.circular(radius),
        border: Border.all(color: strokeColor, width: 0.9),
        boxShadow: <BoxShadow>[
          BoxShadow(
            color: Colors.black.withValues(alpha: 0.18),
            blurRadius: 6,
            offset: const Offset(0, 2),
          ),
        ],
      ),
      child: ClipRRect(
        borderRadius: BorderRadius.circular(radius - 0.8),
        child: Stack(
          fit: StackFit.expand,
          children: <Widget>[
            if (imageUri != null)
              AnimatedOpacity(
                duration: const Duration(milliseconds: 160),
                opacity: enabled ? opacity : 0.20,
                child: ThemeAssetImage(
                  storagePath: imageUri!,
                  fit: BoxFit.cover,
                ),
              ),
            Padding(
              padding: EdgeInsets.all(width * 0.2),
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.start,
                children: <Widget>[
                  Container(
                    height: 3.5,
                    width: width * 0.56,
                    decoration: BoxDecoration(
                      color: skeletonStrong,
                      borderRadius: BorderRadius.circular(999),
                    ),
                  ),
                  const SizedBox(height: 3.5),
                  Container(
                    height: 3,
                    width: width * 0.42,
                    decoration: BoxDecoration(
                      color: skeletonSoft,
                      borderRadius: BorderRadius.circular(999),
                    ),
                  ),
                  const Spacer(),
                  Container(
                    width: 4.5,
                    height: 4.5,
                    decoration: BoxDecoration(
                      shape: BoxShape.circle,
                      color: skeletonSoft,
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
}

class _SidebarColorDockChip extends StatelessWidget {
  const _SidebarColorDockChip({
    required this.color,
    required this.hex,
    required this.hasCustomColor,
    required this.resetTooltip,
    required this.onTap,
    required this.onReset,
  });

  final Color color;
  final String hex;
  final bool hasCustomColor;
  final String resetTooltip;
  final VoidCallback onTap;
  final VoidCallback? onReset;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    final satin = ThemeSatinPalette.of(theme);

    return Material(
      color: satin.secondaryFill,
      shape: RoundedRectangleBorder(
        borderRadius: BorderRadius.circular(7),
        side: BorderSide(color: satin.secondaryBorder, width: 0.8),
      ),
      clipBehavior: Clip.antiAlias,
      child: Row(
        mainAxisSize: MainAxisSize.min,
        children: <Widget>[
          InkWell(
            onTap: onTap,
            child: Padding(
              padding: const EdgeInsets.symmetric(horizontal: 7, vertical: 5),
              child: Row(
                mainAxisSize: MainAxisSize.min,
                children: <Widget>[
                  AnimatedContainer(
                    duration: const Duration(milliseconds: 180),
                    width: 12,
                    height: 12,
                    decoration: BoxDecoration(
                      color: color,
                      shape: BoxShape.circle,
                      border: Border.all(
                        color: scheme.outlineVariant.withValues(alpha: 0.72),
                        width: 0.8,
                      ),
                    ),
                  ),
                  const SizedBox(width: 5),
                  Text(
                    '#$hex',
                    style: theme.textTheme.labelSmall?.copyWith(
                      fontSize: 11,
                      fontWeight: OperitFontWeight.medium,
                      color: scheme.onSurface,
                      fontFeatures: const <FontFeature>[
                        FontFeature.tabularFigures(),
                      ],
                    ),
                  ),
                ],
              ),
            ),
          ),
          if (hasCustomColor && onReset != null)
            Tooltip(
              message: resetTooltip,
              child: InkWell(
                onTap: onReset,
                child: Padding(
                  padding: const EdgeInsets.fromLTRB(2, 5, 6, 5),
                  child: Icon(
                    Icons.restart_alt,
                    size: 13.5,
                    color: scheme.onSurfaceVariant,
                  ),
                ),
              ),
            ),
        ],
      ),
    );
  }
}

class _SubGroupLabel extends StatelessWidget {
  const _SubGroupLabel(this.text);

  final String text;

  @override
  Widget build(BuildContext context) {
    final colorScheme = Theme.of(context).colorScheme;
    return Text(
      text,
      style: Theme.of(context).textTheme.labelMedium?.copyWith(
        color: colorScheme.onSurfaceVariant,
        fontWeight: OperitFontWeight.bold,
      ),
    );
  }
}

class _BodyText extends StatelessWidget {
  const _BodyText(this.text);

  final String text;

  @override
  Widget build(BuildContext context) {
    return Padding(
      padding: const EdgeInsets.symmetric(vertical: 4),
      child: Text(
        text,
        style: Theme.of(context).textTheme.bodySmall?.copyWith(
          color: Theme.of(context).colorScheme.onSurfaceVariant,
        ),
      ),
    );
  }
}
