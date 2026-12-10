// ignore_for_file: file_names

import 'dart:async';
import 'dart:typed_data';
import 'dart:ui' as ui;

import 'package:file_selector/file_selector.dart';
import 'package:flutter/material.dart';
import 'package:fvp/fvp.dart' show FvpCreateCancelledException;
import 'package:operit_ui/operit_ui.dart'
    show
        OperitFontWeight,
        ThemeAssetFailure,
        ThemeAssetFailureKind,
        ThemeAssetPurpose,
        ThemeAssetStage,
        ThemeDrawerPalette,
        ThemeGlassSurfaceGroup,
        ThemeDesktopSidebarSurface,
        ThemePreferenceDefaults,
        ThemeSidebarButtonSurface,
        ThemeSurfaceRegion,
        ThemeSurfaceStyle,
        themeImageFittedSize,
        themeImageMaxDimension,
        themeImageMaxPixels;

import '../../../../core/bridge/ProxyCoreRuntimeBridge.dart';
import '../../../../core/host/AppToastController.dart';
import '../../../../core/logging/ClientLogger.dart';
import '../../../../core/proxy/generated/CoreProxyClients.g.dart';
import '../../../../data/preferences/UserPreferencesManager.dart';
import '../../../../l10n/generated/app_localizations.dart';
import '../../chat/components/style/bubble/BubbleSurface.dart';
import '../../../common/components/OperitDialog.dart';
import '../../../common/layout/ApplicationZoom.dart';
import '../../../theme/OperitGlassSurface.dart';
import '../../../theme/OperitTheme.dart';
import '../../../theme/ThemeColorPresets.dart';
import '../../../theme/OperitThemeAssets.dart';
import '../../../theme/ThemeVideoAssetLoader.dart';
import '../components/SettingsAssetTile.dart';
import '../components/SettingsControlStyles.dart';
import 'BubbleImageAdjustEditor.dart';
import 'ChatAppearancePreview.dart';
import 'DeviceFontPicker.dart';
import 'ThemeConfigurationControl.dart';
import 'ThemeSurfaceSettingsDialog.dart';

enum _AppearanceSettingsTab { theme, background, bubbles, interaction }

const List<_AppearanceSettingsTab> _appearanceSettingsTabs =
    <_AppearanceSettingsTab>[
      _AppearanceSettingsTab.theme,
      _AppearanceSettingsTab.background,
      _AppearanceSettingsTab.bubbles,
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
      onEdit: (name) => Navigator.of(context).push<void>(
        MaterialPageRoute<void>(
          builder: (context) => Scaffold(
            appBar: AppBar(title: Text(name)),
            body: const ThemeGlassSurfaceGroup(child: _AppearanceThemeEditor()),
          ),
        ),
      ),
    );
  }
}

/// Edits the selected theme with a live preview in each appearance category.
class _AppearanceThemeEditor extends StatelessWidget {
  const _AppearanceThemeEditor();

  @override
  Widget build(BuildContext context) {
    final l10n = AppLocalizations.of(context)!;
    return DefaultTabController(
      length: _appearanceSettingsTabs.length,
      child: Column(
        children: <Widget>[
          const _AppearanceHeaderBar(),
          Expanded(
            child: TabBarView(
              children: <Widget>[
                for (final tab in _appearanceSettingsTabs)
                  _RetainedAppearanceTab(
                    key: ValueKey(tab),
                    builder: (context) {
                      final controller = OperitTheme.of(context);
                      final snapshot = controller.themePreferenceSnapshot;
                      return switch (tab) {
                        _AppearanceSettingsTab.theme => _buildThemeTab(
                          context,
                          l10n,
                          controller,
                          snapshot,
                        ),
                        _AppearanceSettingsTab.background =>
                          _buildBackgroundTab(
                            context,
                            l10n,
                            controller,
                            snapshot,
                          ),
                        _AppearanceSettingsTab.bubbles => _buildBubblesTab(
                          context,
                          l10n,
                          controller,
                          snapshot,
                        ),
                        _AppearanceSettingsTab.interaction =>
                          _buildInteractionTab(
                            context,
                            l10n,
                            controller,
                            snapshot,
                          ),
                      };
                    },
                  ),
              ],
            ),
          ),
        ],
      ),
    );
  }

  Widget _buildThemeTab(
    BuildContext context,
    AppLocalizations l10n,
    OperitThemeController themeController,
    ThemePreferenceSnapshot snapshot,
  ) {
    final applicationZoom = ApplicationZoomScope.of(context);
    final hasCustomFont =
        snapshot.fontType == UserPreferencesManager.FONT_TYPE_FILE &&
        snapshot.customFontPath != null &&
        snapshot.customFontPath!.isNotEmpty;
    return _ResponsivePreviewSplitTabView(
      storageId: 'theme',
      previewCard: _ChatAppearanceLivePreviewCard(
        snapshot: snapshot,
        showInputPreview: true,
      ),
      children: <Widget>[
        _SectionCard(
          title: l10n.settingsAppearanceThemeSection,
          icon: Icons.palette_outlined,
          children: <Widget>[
            _AppearanceFieldBlock(
              label: l10n.settingsAppearanceThemeMode,
              badge: _themeModeLabel(l10n, themeController.themeMode),
              child: _ThemeModeSelector(
                value: themeController.themeMode,
                onChanged: (themeMode) {
                  unawaited(themeController.setThemeMode(themeMode));
                },
              ),
            ),
            const SizedBox(height: 10),
            _AppearanceFieldBlock(
              label: l10n.settingsAppearanceMessageSurface,
              badge: _messageSurfaceLabel(l10n, _surfaceFromSnapshot(snapshot)),
              child: _MessageSurfaceSelector(
                value: _surfaceFromSnapshot(snapshot),
                onChanged: (value) {
                  unawaited(
                    _applyMessageSurface(
                      context,
                      themeController,
                      snapshot,
                      value,
                    ),
                  );
                },
              ),
            ),
          ],
        ),
        _SectionCard(
          title: l10n.settingsAppearanceColorSection,
          icon: Icons.color_lens_outlined,
          children: <Widget>[
            _BodyText(l10n.settingsAppearanceColorDescription),
            const SizedBox(height: 4),
            _ThemeColorPresetSelector(
              selectedId: _selectedColorPresetId(snapshot),
              snapshot: snapshot,
              onChanged: (preset) {
                unawaited(
                  themeController.saveThemeSettings(
                    useCustomColors: preset.useCustomColors,
                    customPrimaryColor: preset.primaryColor,
                    customSecondaryColor: preset.secondaryColor,
                  ),
                );
              },
              onCustomTap: () {
                unawaited(
                  _showThemeColorDialog(context, themeController, snapshot),
                );
              },
            ),
          ],
        ),
        _SectionCard(
          title: l10n.settingsAppearanceFontsSection,
          icon: Icons.text_fields_outlined,
          children: <Widget>[
            _FontSlotSection(snapshot: snapshot, controller: themeController),
          ],
        ),
        _SectionCard(
          title: l10n.settingsAppearanceTextSection,
          icon: Icons.tune_outlined,
          children: <Widget>[
            SettingsSliderRow(
              icon: Icons.zoom_in_outlined,
              label: l10n.settingsAppearanceInterfaceScale,
              value: ApplicationZoom.levels
                  .indexOf(applicationZoom.zoom)
                  .toDouble(),
              min: 0,
              max: (ApplicationZoom.levels.length - 1).toDouble(),
              divisions: ApplicationZoom.levels.length - 1,
              valueText: '${(applicationZoom.zoom * 100).round()}%',
              onChanged: (value) {
                applicationZoom.onZoomChanged(
                  ApplicationZoom.levels[value.round()],
                );
              },
            ),
            const SizedBox(height: 8),
            SettingsSliderRow(
              icon: Icons.format_size_outlined,
              label: l10n.settingsAppearanceFontScale,
              value: snapshot.fontScale.clamp(0.8, 1.5),
              min: 0.8,
              max: 1.5,
              divisions: 70,
              valueText: '${(snapshot.fontScale * 100).round()}%',
              onChanged: (value) {
                themeController.previewThemeSettings(fontScale: value);
              },
              onChangeEnd: (value) {
                unawaited(themeController.saveThemeSettings(fontScale: value));
              },
            ),
          ],
        ),
        _SectionCard(
          title: l10n.settingsAppearanceResetTheme,
          icon: Icons.restart_alt,
          children: <Widget>[
            Align(
              alignment: Alignment.centerRight,
              child: OutlinedButton.icon(
                style: SettingsControlStyles.sectionTextButton(),
                onPressed: () {
                  unawaited(themeController.resetThemeSettings());
                },
                icon: const Icon(Icons.restart_alt, size: 16),
                label: Text(l10n.settingsAppearanceResetTheme),
              ),
            ),
          ],
        ),
      ],
    );
  }

  Widget _buildBackgroundTab(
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
    return _ResponsivePreviewSplitTabView(
      storageId: 'background',
      previewCard: _ChatAppearanceLivePreviewCard(
        snapshot: snapshot,
        showInputPreview: true,
      ),
      children: <Widget>[
        _SectionCard(
          title: l10n.settingsAppearanceBackgroundSection,
          icon: Icons.wallpaper_outlined,
          children: <Widget>[
            _BodyText(l10n.settingsAppearanceBackgroundDescription),
            const SizedBox(height: 4),
            SettingsSwitchRow(
              icon: Icons.visibility_outlined,
              title: l10n.settingsAppearanceBackgroundEnabled,
              value: snapshot.useBackgroundImage,
              onChanged: (value) {
                unawaited(
                  themeController.saveThemeSettings(useBackgroundImage: value),
                );
              },
            ),
            const SizedBox(height: 8),
            SettingsAssetTile(
              icon: isVideo
                  ? Icons.movie_creation_outlined
                  : Icons.image_outlined,
              title: l10n.settingsAppearanceBackgroundImage,
              subtitle: _backgroundImageLabel(
                l10n,
                snapshot.backgroundImageUri,
              ),
              actions: <Widget>[
                FilledButton.tonalIcon(
                  style: SettingsControlStyles.sectionTextButton(),
                  onPressed: () {
                    unawaited(_pickBackgroundImage(context, themeController));
                  },
                  icon: const Icon(Icons.image_outlined, size: 16),
                  label: Text(l10n.settingsAppearanceBackgroundChooseImage),
                ),
                FilledButton.tonalIcon(
                  style: SettingsControlStyles.sectionTextButton(),
                  onPressed: () {
                    unawaited(_pickBackgroundVideo(context, themeController));
                  },
                  icon: const Icon(Icons.movie_creation_outlined, size: 16),
                  label: Text(l10n.settingsAppearanceBackgroundChooseVideo),
                ),
                if (hasBackgroundMedia && snapshot.useBackgroundImage)
                  SettingsEntityIconButton(
                    tooltip: l10n.settingsAppearanceBackgroundDisable,
                    icon: Icons.hide_image_outlined,
                    onPressed: () {
                      unawaited(
                        themeController.saveThemeSettings(
                          useBackgroundImage: false,
                        ),
                      );
                    },
                  ),
              ],
            ),
          ],
        ),
        if (isVideo)
          _SectionCard(
            title: l10n.settingsAppearanceBackgroundVideoSection,
            icon: Icons.smart_display_outlined,
            children: <Widget>[
              Wrap(
                spacing: 8,
                runSpacing: 8,
                children: <Widget>[
                  SettingsToggleChip(
                    icon: Icons.volume_off_outlined,
                    label: l10n.settingsAppearanceBackgroundVideoMuted,
                    selected: snapshot.videoBackgroundMuted,
                    onSelected: (value) {
                      unawaited(
                        themeController.saveThemeSettings(
                          videoBackgroundMuted: value,
                        ),
                      );
                    },
                  ),
                  SettingsToggleChip(
                    icon: Icons.repeat_outlined,
                    label: l10n.settingsAppearanceBackgroundVideoLoop,
                    selected: snapshot.videoBackgroundLoop,
                    onSelected: (value) {
                      unawaited(
                        themeController.saveThemeSettings(
                          videoBackgroundLoop: value,
                        ),
                      );
                    },
                  ),
                ],
              ),
            ],
          ),
        _SectionCard(
          title: l10n.settingsAppearanceBackgroundEffectsSection,
          icon: Icons.auto_fix_high_outlined,
          children: <Widget>[
            SettingsSliderRow(
              icon: Icons.opacity_outlined,
              label: l10n.settingsAppearanceBackgroundOpacity,
              value: snapshot.backgroundImageOpacity.clamp(0.1, 0.8),
              min: 0.1,
              max: 0.8,
              divisions: 70,
              valueText: '${(snapshot.backgroundImageOpacity * 100).round()}%',
              onChanged: (value) {
                themeController.previewThemeSettings(
                  backgroundImageOpacity: value,
                );
              },
              onChangeEnd: (value) {
                unawaited(
                  themeController.saveThemeSettings(
                    backgroundImageOpacity: value,
                  ),
                );
              },
            ),
            const Divider(height: 14),
            SettingsSwitchRow(
              icon: Icons.blur_on_outlined,
              title: l10n.settingsAppearanceBackgroundBlur,
              value: snapshot.useBackgroundBlur,
              onChanged: (value) {
                unawaited(
                  themeController.saveThemeSettings(useBackgroundBlur: value),
                );
              },
            ),
            if (snapshot.useBackgroundBlur) ...<Widget>[
              const SizedBox(height: 4),
              SettingsSliderRow(
                icon: Icons.tune_outlined,
                label: l10n.settingsAppearanceBackgroundBlurRadius,
                value: snapshot.backgroundBlurRadius.clamp(0, 40),
                min: 0,
                max: 40,
                divisions: 40,
                valueText: '${snapshot.backgroundBlurRadius.round()} px',
                onChanged: (value) {
                  themeController.previewThemeSettings(
                    backgroundBlurRadius: value,
                  );
                },
                onChangeEnd: (value) {
                  unawaited(
                    themeController.saveThemeSettings(
                      backgroundBlurRadius: value,
                    ),
                  );
                },
              ),
            ],
          ],
        ),
        _buildSidebarBackgroundSection(
          context,
          l10n,
          themeController,
          snapshot,
        ),
      ],
    );
  }

  Widget _buildBubblesTab(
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

    return _ResponsivePreviewSplitTabView(
      storageId: 'bubbles',
      previewCard: _ChatAppearanceLivePreviewCard(
        snapshot: snapshot,
        showInputPreview: true,
      ),
      children: <Widget>[
        _SectionCard(
          title: l10n.settingsAppearanceBubbleStyleSection,
          icon: Icons.chat_bubble_outline,
          children: <Widget>[
            _AppearanceFieldBlock(
              label: l10n.settingsAppearanceUserMessageStyle,
              badge: _messageStyleLabel(l10n, snapshot.userChatStyle),
              child: _MessageStyleSelector(
                value: snapshot.userChatStyle,
                onChanged: (value) {
                  unawaited(
                    themeController.saveThemeSettings(userChatStyle: value),
                  );
                },
              ),
            ),
            const SizedBox(height: 10),
            _AppearanceFieldBlock(
              label: l10n.settingsAppearanceAiMessageStyle,
              badge: _messageStyleLabel(l10n, snapshot.aiChatStyle),
              child: _MessageStyleSelector(
                value: snapshot.aiChatStyle,
                onChanged: (value) {
                  unawaited(
                    themeController.saveThemeSettings(aiChatStyle: value),
                  );
                },
              ),
            ),
            const SizedBox(height: 10),
            _AppearanceFieldBlock(
              label: l10n.settingsAppearanceMessageDensity,
              badge: _messageDensityLabel(l10n, _densityFromSnapshot(snapshot)),
              child: _MessageDensitySelector(
                value: _densityFromSnapshot(snapshot),
                onChanged: (value) {
                  final padding = value == _MessageDensity.compact ? 8.0 : 12.0;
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
            const SizedBox(height: 10),
            _AppearanceFieldBlock(
              label: l10n.settingsAppearanceChatHorizontalPadding,
              badge: snapshot.chatContentHorizontalPadding <= 0
                  ? l10n.settingsAppearanceChatHorizontalPaddingEdge
                  : snapshot.chatContentHorizontalPadding.round().toString(),
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.start,
                children: <Widget>[
                  Slider(
                    value: snapshot.chatContentHorizontalPadding.clamp(0, 32),
                    min: 0,
                    max: 32,
                    divisions: 16,
                    label: snapshot.chatContentHorizontalPadding
                        .round()
                        .toString(),
                    onChanged: (value) {
                      unawaited(
                        themeController.saveThemeSettings(
                          chatContentHorizontalPadding: value,
                        ),
                      );
                    },
                  ),
                  Text(
                    l10n.settingsAppearanceChatHorizontalPaddingDetail,
                    style: Theme.of(context).textTheme.bodySmall,
                  ),
                ],
              ),
            ),
            const SizedBox(height: 10),
            Wrap(
              spacing: 8,
              runSpacing: 8,
              children: <Widget>[
                SettingsToggleChip(
                  icon: Icons.aspect_ratio_outlined,
                  label: l10n.settingsAppearanceWideLayout,
                  selected: snapshot.bubbleWideLayoutEnabled,
                  onSelected: (value) {
                    unawaited(
                      themeController.saveThemeSettings(
                        bubbleWideLayoutEnabled: value,
                      ),
                    );
                  },
                ),
                SettingsToggleChip(
                  icon: Icons.rounded_corner_outlined,
                  label: l10n.settingsAppearanceRoundedMessages,
                  selected:
                      snapshot.bubbleUserRoundedCornersEnabled &&
                      snapshot.bubbleAiRoundedCornersEnabled,
                  onSelected: (value) {
                    unawaited(
                      themeController.saveThemeSettings(
                        bubbleUserRoundedCornersEnabled: value,
                        bubbleAiRoundedCornersEnabled: value,
                      ),
                    );
                  },
                ),
              ],
            ),
          ],
        ),
        _SectionCard(
          title: l10n.settingsAppearanceAvatarSection,
          icon: Icons.account_circle_outlined,
          children: <Widget>[
            SettingsSwitchRow(
              icon: Icons.visibility_outlined,
              title: l10n.settingsAppearanceShowAvatars,
              value: snapshot.bubbleShowAvatar,
              onChanged: (value) {
                unawaited(
                  themeController.saveThemeSettings(bubbleShowAvatar: value),
                );
              },
            ),
            if (snapshot.bubbleShowAvatar) ...<Widget>[
              const SizedBox(height: 8),
              _AppearanceFieldBlock(
                label: l10n.settingsAppearanceAvatarShape,
                badge: _avatarShapeLabel(l10n, snapshot.avatarShape),
                child: _AvatarShapeSelector(
                  value: _avatarShapeFromSnapshot(snapshot.avatarShape),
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
          ],
        ),
        _SectionCard(
          title: l10n.settingsAppearanceMessageColors,
          icon: Icons.format_color_fill_outlined,
          action: SettingsInfoBadge(
            label: _messageColorPresetLabel(l10n, snapshot),
          ),
          children: <Widget>[
            _MessageColorPresetSelector(
              value: _messageColorPresetFromSnapshot(snapshot),
              onChanged: (value) {
                unawaited(_applyMessageColorPreset(themeController, value));
              },
              onCustomTap: () {
                unawaited(
                  _showMessageColorDialog(context, themeController, snapshot),
                );
              },
            ),
          ],
        ),
        _SectionCard(
          title: l10n.settingsAppearanceChatBodyFontSection,
          icon: Icons.font_download_outlined,
          children: <Widget>[
            SettingsAssetTile(
              icon: Icons.font_download_outlined,
              title: l10n.settingsAppearanceBubbleFontSection,
              subtitle: _chatBodyFontLabel(l10n, snapshot),
              actions: <Widget>[
                FilledButton.tonalIcon(
                  style: SettingsControlStyles.sectionTextButton(),
                  onPressed: () {
                    unawaited(
                      _showChatBodyFontDialog(
                        context,
                        themeController,
                        snapshot,
                      ),
                    );
                  },
                  icon: const Icon(Icons.tune_outlined, size: 16),
                  label: Text(l10n.settingsAppearanceChatBodyAdjust),
                ),
              ],
            ),
          ],
        ),
        _SectionCard(
          title: l10n.settingsAppearanceBubbleImageSection,
          icon: Icons.layers_outlined,
          children: <Widget>[
            SettingsAssetTile(
              icon: Icons.person_outline,
              title: l10n.settingsAppearanceUserBubbleImage,
              subtitle: _fileNameOrNoneLabel(
                l10n,
                snapshot.bubbleUserImageUri,
                snapshot.bubbleUserUseImage,
              ),
              actions: <Widget>[
                FilledButton.tonalIcon(
                  style: SettingsControlStyles.sectionTextButton(),
                  onPressed: () {
                    unawaited(
                      _pickBubbleImage(context, themeController, isUser: true),
                    );
                  },
                  icon: const Icon(Icons.image_outlined, size: 16),
                  label: Text(l10n.settingsAppearanceChooseUserBubbleImage),
                ),
                if (userImageActive) ...<Widget>[
                  OutlinedButton.icon(
                    style: SettingsControlStyles.sectionTextButton(),
                    onPressed: () {
                      unawaited(
                        _showBubbleImageAdjustDialog(
                          context,
                          themeController,
                          snapshot,
                          isUser: true,
                        ),
                      );
                    },
                    icon: const Icon(Icons.tune_outlined, size: 16),
                    label: Text(l10n.settingsAppearanceBubbleImageAdjustUser),
                  ),
                  SettingsEntityIconButton(
                    tooltip: l10n.settingsAppearanceClearUserBubbleImage,
                    icon: Icons.layers_clear_outlined,
                    onPressed: () {
                      unawaited(
                        themeController.saveThemeSettings(
                          bubbleUserUseImage: false,
                          bubbleUserImageUri: '',
                        ),
                      );
                    },
                  ),
                ],
              ],
              bottom: userImageActive
                  ? _BubbleImageRenderModeSelector(
                      value: snapshot.bubbleUserImageRenderMode,
                      onChanged: (value) {
                        unawaited(
                          themeController.saveThemeSettings(
                            bubbleUserImageRenderMode: value,
                          ),
                        );
                      },
                    )
                  : null,
            ),
            const SizedBox(height: 8),
            SettingsAssetTile(
              icon: Icons.smart_toy_outlined,
              title: l10n.settingsAppearanceAiBubbleImage,
              subtitle: _fileNameOrNoneLabel(
                l10n,
                snapshot.bubbleAiImageUri,
                snapshot.bubbleAiUseImage,
              ),
              actions: <Widget>[
                FilledButton.tonalIcon(
                  style: SettingsControlStyles.sectionTextButton(),
                  onPressed: () {
                    unawaited(
                      _pickBubbleImage(context, themeController, isUser: false),
                    );
                  },
                  icon: const Icon(Icons.image_outlined, size: 16),
                  label: Text(l10n.settingsAppearanceChooseAiBubbleImage),
                ),
                if (aiImageActive) ...<Widget>[
                  OutlinedButton.icon(
                    style: SettingsControlStyles.sectionTextButton(),
                    onPressed: () {
                      unawaited(
                        _showBubbleImageAdjustDialog(
                          context,
                          themeController,
                          snapshot,
                          isUser: false,
                        ),
                      );
                    },
                    icon: const Icon(Icons.tune_outlined, size: 16),
                    label: Text(l10n.settingsAppearanceBubbleImageAdjustAi),
                  ),
                  SettingsEntityIconButton(
                    tooltip: l10n.settingsAppearanceClearAiBubbleImage,
                    icon: Icons.layers_clear_outlined,
                    onPressed: () {
                      unawaited(
                        themeController.saveThemeSettings(
                          bubbleAiUseImage: false,
                          bubbleAiImageUri: '',
                        ),
                      );
                    },
                  ),
                ],
              ],
              bottom: aiImageActive
                  ? _BubbleImageRenderModeSelector(
                      value: snapshot.bubbleAiImageRenderMode,
                      onChanged: (value) {
                        unawaited(
                          themeController.saveThemeSettings(
                            bubbleAiImageRenderMode: value,
                          ),
                        );
                      },
                    )
                  : null,
            ),
          ],
        ),
      ],
    );
  }

  Widget _buildInteractionTab(
    BuildContext context,
    AppLocalizations l10n,
    OperitThemeController themeController,
    ThemePreferenceSnapshot snapshot,
  ) {
    return _ResponsivePreviewSplitTabView(
      storageId: 'interaction',
      previewCard: _ChatAppearanceLivePreviewCard(
        snapshot: snapshot,
        showInputPreview: true,
      ),
      children: <Widget>[
        _SectionCard(
          title: l10n.settingsAppearanceInputSection,
          icon: Icons.keyboard_outlined,
          children: <Widget>[
            _AppearanceFieldBlock(
              label: l10n.settingsAppearanceInputStyle,
              badge: _inputStyleLabel(l10n, snapshot.inputStyle),
              child: _InputStyleSelector(
                value: _inputStyleValue(snapshot.inputStyle),
                onChanged: (value) {
                  unawaited(
                    themeController.saveThemeSettings(inputStyle: value),
                  );
                },
              ),
            ),
            const SizedBox(height: 8),
            Wrap(
              spacing: 8,
              runSpacing: 8,
              children: <Widget>[
                SettingsToggleChip(
                  icon: Icons.vertical_align_bottom_outlined,
                  label: l10n.settingsAppearanceInputFloating,
                  selected: snapshot.chatInputFloating,
                  onSelected: (value) {
                    unawaited(
                      themeController.saveThemeSettings(
                        chatInputFloating: value,
                      ),
                    );
                  },
                ),
              ],
            ),
          ],
        ),
        _SectionCard(
          title: l10n.settingsAppearanceInteractionStatusSection,
          icon: Icons.psychology_outlined,
          children: <Widget>[
            Wrap(
              spacing: 8,
              runSpacing: 8,
              children: <Widget>[
                SettingsToggleChip(
                  icon: Icons.psychology_outlined,
                  label: l10n.settingsAppearanceShowThinkingProcess,
                  selected: snapshot.showThinkingProcess,
                  onSelected: (value) {
                    unawaited(
                      themeController.saveThemeSettings(
                        showThinkingProcess: value,
                      ),
                    );
                  },
                ),
                SettingsToggleChip(
                  icon: Icons.hourglass_top_outlined,
                  label: l10n.settingsAppearanceShowInputProcessingStatus,
                  selected: snapshot.showInputProcessingStatus,
                  onSelected: (value) {
                    unawaited(
                      themeController.saveThemeSettings(
                        showInputProcessingStatus: value,
                      ),
                    );
                  },
                ),
              ],
            ),
          ],
        ),
        _SectionCard(
          title: l10n.settingsAppearanceMessageDisplaySection,
          icon: Icons.tune_outlined,
          children: <Widget>[
            Wrap(
              spacing: 8,
              runSpacing: 8,
              children: <Widget>[
                SettingsToggleChip(
                  icon: Icons.badge_outlined,
                  label: l10n.settingsAppearanceShowRoleName,
                  selected: snapshot.showRoleName,
                  onSelected: (value) {
                    unawaited(
                      themeController.saveThemeSettings(showRoleName: value),
                    );
                  },
                ),
                SettingsToggleChip(
                  icon: Icons.person_outline,
                  label: l10n.settingsAppearanceShowUserName,
                  selected: snapshot.showUserName,
                  onSelected: (value) {
                    unawaited(
                      themeController.saveThemeSettings(showUserName: value),
                    );
                  },
                ),
                SettingsToggleChip(
                  icon: Icons.memory_outlined,
                  label: l10n.settingsAppearanceShowModelName,
                  selected: snapshot.showModelName,
                  onSelected: (value) {
                    unawaited(
                      themeController.saveThemeSettings(showModelName: value),
                    );
                  },
                ),
                SettingsToggleChip(
                  icon: Icons.cloud_outlined,
                  label: l10n.settingsAppearanceShowModelProvider,
                  selected: snapshot.showModelProvider,
                  onSelected: (value) {
                    unawaited(
                      themeController.saveThemeSettings(
                        showModelProvider: value,
                      ),
                    );
                  },
                ),
                SettingsToggleChip(
                  icon: Icons.data_usage_outlined,
                  label: l10n.settingsAppearanceShowMessageTokenStats,
                  selected: snapshot.showMessageTokenStats,
                  onSelected: (value) {
                    unawaited(
                      themeController.saveThemeSettings(
                        showMessageTokenStats: value,
                      ),
                    );
                  },
                ),
                SettingsToggleChip(
                  icon: Icons.timer_outlined,
                  label: l10n.settingsAppearanceShowMessageTimingStats,
                  selected: snapshot.showMessageTimingStats,
                  onSelected: (value) {
                    unawaited(
                      themeController.saveThemeSettings(
                        showMessageTimingStats: value,
                      ),
                    );
                  },
                ),
                SettingsToggleChip(
                  icon: Icons.schedule_outlined,
                  label: l10n.settingsAppearanceShowMessageTimestamp,
                  selected: snapshot.showMessageTimestamp,
                  onSelected: (value) {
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
      ],
    );
  }
}

/// Builds visited categories lazily and retains their preview and scroll state.
class _RetainedAppearanceTab extends StatefulWidget {
  /// Creates one category without constructing its controls before it is visited.
  const _RetainedAppearanceTab({super.key, required this.builder});

  final WidgetBuilder builder;

  /// Creates the retained tab page.
  @override
  State<_RetainedAppearanceTab> createState() => _RetainedAppearanceTabState();
}

class _RetainedAppearanceTabState extends State<_RetainedAppearanceTab>
    with AutomaticKeepAliveClientMixin<_RetainedAppearanceTab> {
  /// Preserves already loaded background media when navigating to another tab.
  @override
  bool get wantKeepAlive => true;

  /// Registers retention before building this category's current controls.
  @override
  Widget build(BuildContext context) {
    super.build(context);
    return widget.builder(context);
  }
}

class _AppearanceHeaderBar extends StatelessWidget {
  /// Creates the independent appearance-category header.
  const _AppearanceHeaderBar();

  /// Builds the responsive appearance tabs without plugin-owned target selection.
  @override
  Widget build(BuildContext context) {
    final l10n = AppLocalizations.of(context)!;
    final colorScheme = Theme.of(context).colorScheme;
    return LayoutBuilder(
      builder: (context, constraints) {
        final useHorizontalHeader = constraints.maxWidth >= 680;
        if (useHorizontalHeader) {
          return Column(
            mainAxisSize: MainAxisSize.min,
            children: <Widget>[
              Padding(
                padding: const EdgeInsets.fromLTRB(16, 10, 16, 6),
                child: Row(
                  children: <Widget>[
                    Expanded(
                      child: Material(
                        color: Colors.transparent,
                        child: TabBar(
                          isScrollable: true,
                          tabAlignment: TabAlignment.start,
                          dividerColor: Colors.transparent,
                          tabs: <Widget>[
                            for (final tab in _appearanceSettingsTabs)
                              Tab(text: _appearanceSettingsTabLabel(l10n, tab)),
                          ],
                        ),
                      ),
                    ),
                  ],
                ),
              ),
              Divider(
                height: 1,
                color: colorScheme.outlineVariant.withValues(alpha: 0.22),
              ),
            ],
          );
        }

        return Column(
          mainAxisSize: MainAxisSize.min,
          children: <Widget>[
            Material(
              color: Colors.transparent,
              child: TabBar(
                isScrollable: true,
                tabAlignment: TabAlignment.start,
                tabs: <Widget>[
                  for (final tab in _appearanceSettingsTabs)
                    Tab(text: _appearanceSettingsTabLabel(l10n, tab)),
                ],
              ),
            ),
          ],
        );
      },
    );
  }
}

class _ResponsivePreviewSplitTabView extends StatefulWidget {
  const _ResponsivePreviewSplitTabView({
    super.key,
    required this.storageId,
    required this.previewCard,
    required this.children,
  });

  /// Identifies this category's list scroll state across layout changes.
  final String storageId;
  final _ChatAppearanceLivePreviewCard previewCard;
  final List<Widget> children;

  @override
  State<_ResponsivePreviewSplitTabView> createState() =>
      _ResponsivePreviewSplitTabViewState();
}

class _ResponsivePreviewSplitTabViewState
    extends State<_ResponsivePreviewSplitTabView> {
  /// Null keeps the mobile preview auto-expanded by available height.
  bool? _mobilePreviewExpanded;

  @override
  Widget build(BuildContext context) {
    return LayoutBuilder(
      builder: (context, constraints) {
        if (constraints.maxWidth >= 820) {
          final previewWidth = (constraints.maxWidth * 0.40).clamp(
            340.0,
            420.0,
          );
          return Align(
            alignment: Alignment.topCenter,
            child: ConstrainedBox(
              constraints: const BoxConstraints(maxWidth: 1200),
              child: Row(
                crossAxisAlignment: CrossAxisAlignment.start,
                children: <Widget>[
                  Expanded(
                    child: ListView(
                      key: PageStorageKey<String>(
                        'appearance-settings-list:${widget.storageId}',
                      ),
                      padding: const EdgeInsets.fromLTRB(16, 12, 8, 24),
                      children: widget.children,
                    ),
                  ),
                  SizedBox(
                    width: previewWidth,
                    child: SingleChildScrollView(
                      primary: false,
                      padding: const EdgeInsets.fromLTRB(8, 12, 16, 24),
                      child: widget.previewCard,
                    ),
                  ),
                ],
              ),
            ),
          );
        }

        final l10n = AppLocalizations.of(context)!;
        final colorScheme = Theme.of(context).colorScheme;
        // Keeps the preview on screen while the settings list scrolls below.
        final previewExpanded =
            _mobilePreviewExpanded ?? (constraints.maxHeight >= 440);
        final Widget pinnedPreviewArea;
        if (previewExpanded) {
          pinnedPreviewArea = ConstrainedBox(
            constraints: BoxConstraints(
              maxHeight: (constraints.maxHeight * 0.42).clamp(0.0, 360.0),
            ),
            child: SingleChildScrollView(
              primary: false,
              child: _ChatAppearanceLivePreviewCard(
                snapshot: widget.previewCard.snapshot,
                showInputPreview: widget.previewCard.showInputPreview,
                onCollapse: () =>
                    setState(() => _mobilePreviewExpanded = false),
              ),
            ),
          );
        } else {
          pinnedPreviewArea = Material(
            color: colorScheme.surfaceContainerHighest.withValues(alpha: 0.35),
            shape: RoundedRectangleBorder(
              borderRadius: BorderRadius.circular(12),
              side: BorderSide(
                color: colorScheme.outlineVariant.withValues(alpha: 0.22),
              ),
            ),
            child: InkWell(
              borderRadius: BorderRadius.circular(12),
              onTap: () {
                setState(() {
                  _mobilePreviewExpanded = true;
                });
              },
              child: Padding(
                padding: const EdgeInsets.symmetric(
                  horizontal: 14,
                  vertical: 10,
                ),
                child: Row(
                  children: <Widget>[
                    Icon(
                      Icons.visibility_outlined,
                      size: 18,
                      color: colorScheme.primary,
                    ),
                    const SizedBox(width: 8),
                    Expanded(
                      child: Text(
                        l10n.settingsAppearanceLivePreviewTitle,
                        style: Theme.of(context).textTheme.titleSmall?.copyWith(
                          fontWeight: OperitFontWeight.bold,
                        ),
                      ),
                    ),
                    SettingsInfoBadge(
                      label: l10n.settingsAppearancePreviewExpand,
                    ),
                    const SizedBox(width: 4),
                    Icon(
                      Icons.keyboard_arrow_down,
                      size: 18,
                      color: colorScheme.onSurfaceVariant,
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
              padding: const EdgeInsets.fromLTRB(16, 10, 16, 8),
              child: pinnedPreviewArea,
            ),
            Expanded(
              child: ListView(
                key: PageStorageKey<String>(
                  'appearance-settings-list:${widget.storageId}',
                ),
                padding: const EdgeInsets.fromLTRB(16, 4, 16, 20),
                children: widget.children,
              ),
            ),
          ],
        );
      },
    );
  }
}

class _ChatAppearanceLivePreviewCard extends StatelessWidget {
  const _ChatAppearanceLivePreviewCard({
    required this.snapshot,
    required this.showInputPreview,
    this.onCollapse,
  });

  final ThemePreferenceSnapshot snapshot;
  final bool showInputPreview;
  final VoidCallback? onCollapse;

  @override
  Widget build(BuildContext context) {
    final l10n = AppLocalizations.of(context)!;
    return _SectionCard(
      title: l10n.settingsAppearanceLivePreviewTitle,
      icon: Icons.preview_outlined,
      action: onCollapse == null
          ? SettingsInfoBadge(
              label:
                  '${_messageStyleLabel(l10n, snapshot.userChatStyle)} / '
                  '${_messageStyleLabel(l10n, snapshot.aiChatStyle)}',
            )
          : IconButton(
              tooltip: l10n.settingsAppearancePreviewCollapse,
              onPressed: onCollapse,
              visualDensity: VisualDensity.compact,
              icon: const Icon(Icons.keyboard_arrow_up, size: 20),
            ),
      children: <Widget>[
        ChatAppearancePreview(showInputPreview: showInputPreview),
      ],
    );
  }
}

/// Returns the localized tab label for one appearance settings section.
String _appearanceSettingsTabLabel(
  AppLocalizations l10n,
  _AppearanceSettingsTab tab,
) {
  return switch (tab) {
    _AppearanceSettingsTab.theme => l10n.settingsAppearanceThemeSection,
    _AppearanceSettingsTab.background =>
      l10n.settingsAppearanceBackgroundSection,
    _AppearanceSettingsTab.bubbles => l10n.settingsAppearanceBubblesTab,
    _AppearanceSettingsTab.interaction => l10n.settingsAppearanceInteractionTab,
  };
}

/// Places independent sidebar background controls beside the global background settings.
Widget _buildSidebarBackgroundSection(
  BuildContext context,
  AppLocalizations l10n,
  OperitThemeController themeController,
  ThemePreferenceSnapshot snapshot,
) {
  final scheme = Theme.of(context).colorScheme;
  final color = snapshot.sidebarBackgroundColor == null
      ? scheme.surface
      : Color(snapshot.sidebarBackgroundColor!);
  final hasImage = snapshot.sidebarBackgroundImageUri != null;
  final sidebarStyle = snapshot.surfaceStyleFor(ThemeSurfaceRegion.sidebar);
  final palette = ThemeDrawerPalette.fromScheme(
    scheme,
    transparentSurface: sidebarStyle != ThemeSurfaceStyle.normal,
    surfaceStyle: sidebarStyle,
    buttonSurfaceStyle: snapshot.surfaceStyleFor(
      ThemeSurfaceRegion.sidebarButton,
    ),
  );
  return _SectionCard(
    title: l10n.settingsAppearanceSidebarBackground,
    icon: Icons.view_sidebar_outlined,
    children: [
      _BodyText(l10n.settingsAppearanceSidebarBackgroundDescription),
      const SizedBox(height: 8),
      Align(
        alignment: AlignmentDirectional.centerStart,
        child: ConstrainedBox(
          constraints: const BoxConstraints(maxWidth: 240),
          child: ThemeDesktopSidebarSurface(
            color: palette.containerColor,
            snapshot: snapshot,
            borderRadius: BorderRadius.circular(12),
            child: Padding(
              padding: const EdgeInsets.all(14),
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.stretch,
                mainAxisSize: MainAxisSize.min,
                children: [
                  Text(
                    'Operit',
                    style: Theme.of(context).textTheme.titleMedium,
                  ),
                  const SizedBox(height: 10),
                  ThemeSidebarButtonSurface(
                    appearance: palette,
                    color: palette.selectedContainerColor,
                    borderRadius: BorderRadius.circular(8),
                    child: Padding(
                      padding: const EdgeInsets.symmetric(
                        horizontal: 10,
                        vertical: 8,
                      ),
                      child: Row(
                        children: [
                          Icon(
                            Icons.chat_bubble_outline,
                            size: 16,
                            color: palette.selectedContentColor,
                          ),
                          const SizedBox(width: 8),
                          Flexible(
                            child: Text(
                              l10n.settingsAppearanceSidebarBackground,
                            ),
                          ),
                        ],
                      ),
                    ),
                  ),
                ],
              ),
            ),
          ),
        ),
      ),
      const SizedBox(height: 12),
      _EditableColorRow(
        label: l10n.settingsAppearanceSidebarBackgroundColor,
        color: color,
        onTap: () async {
          final picked = await _showSingleColorPickerDialog(
            context,
            title: l10n.settingsAppearanceSidebarBackgroundColor,
            initialColor: color,
          );
          if (picked == null) return;
          await themeController.saveAppearanceFields({
            'sidebarBackgroundColor': picked.toARGB32(),
          });
        },
      ),
      if (snapshot.sidebarBackgroundColor != null)
        Align(
          alignment: AlignmentDirectional.centerEnd,
          child: TextButton(
            onPressed: () => themeController.saveAppearanceFields({
              'sidebarBackgroundColor': null,
            }),
            child: Text(l10n.settingsAppearanceSidebarBackgroundResetColor),
          ),
        ),
      const SizedBox(height: 8),
      SettingsAssetTile(
        icon: Icons.image_outlined,
        title: l10n.settingsAppearanceSidebarBackgroundImage,
        subtitle: _backgroundImageLabel(
          l10n,
          snapshot.sidebarBackgroundImageUri,
        ),
        actions: [
          FilledButton.tonalIcon(
            style: SettingsControlStyles.sectionTextButton(),
            onPressed: () =>
                _pickSidebarBackgroundImage(context, themeController),
            icon: const Icon(Icons.image_outlined, size: 16),
            label: Text(l10n.settingsAppearanceBackgroundChooseImage),
          ),
          if (hasImage)
            SettingsEntityIconButton(
              tooltip: l10n.settingsAppearanceBackgroundDisable,
              icon: Icons.delete_outline,
              onPressed: () => themeController.saveAppearanceFields({
                'useSidebarBackgroundImage': false,
                'sidebarBackgroundImageUri': null,
              }),
            ),
        ],
      ),
      if (hasImage) ...[
        SettingsSwitchRow(
          icon: Icons.visibility_outlined,
          title: l10n.settingsAppearanceSidebarBackgroundImageEnabled,
          value: snapshot.useSidebarBackgroundImage,
          onChanged: (value) => themeController.saveAppearanceFields({
            'useSidebarBackgroundImage': value,
          }),
        ),
        SettingsSliderRow(
          icon: Icons.opacity_outlined,
          label: l10n.settingsAppearanceBackgroundOpacity,
          value: snapshot.sidebarBackgroundImageOpacity,
          min: 0,
          max: 1,
          divisions: 100,
          valueText:
              '${(snapshot.sidebarBackgroundImageOpacity * 100).round()}%',
          onChanged: (value) => themeController.previewThemeSettings(
            sidebarBackgroundImageOpacity: value,
          ),
          onChangeEnd: (value) => themeController.saveAppearanceFields({
            'sidebarBackgroundImageOpacity': value,
          }),
        ),
      ],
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

/// Activates selected video bytes only after a successful, cleaned-up probe.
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
    final bytes = await file.readAsBytes();
    byteLength = bytes.length;
    if (!context.mounted) return;

    stage = ThemeAssetStage.videoOpen;
    final probe = ThemeVideoAssetLoader.fromBytes(
      bytes: bytes,
      reference: reference,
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

    stage = ThemeAssetStage.importAsset;
    final imported = await ThemeAssetStore().importBytes(
      bytes: bytes,
      fileName: reference,
    );
    if (!context.mounted) return;
    await themeController.saveThemeSettings(
      useBackgroundImage: true,
      backgroundImageUri: imported.storagePath,
      backgroundMediaType: UserPreferencesManager.MEDIA_TYPE_VIDEO,
      videoBackgroundMuted: true,
      videoBackgroundLoop: true,
    );
  } on FvpCreateCancelledException {
    // A replaced or cancelled request is not evidence of a broken video.
    return;
  } catch (error, stackTrace) {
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
  final l10n = AppLocalizations.of(context)!;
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
  final sourceImage = await _decodeThemeImage(bytes);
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

/// Decodes selected image bytes for the crop editor.
Future<ui.Image> _decodeThemeImage(Uint8List bytes) async {
  final codec = await ui.instantiateImageCodec(bytes);
  try {
    final frame = await codec.getNextFrame();
    return frame.image;
  } finally {
    codec.dispose();
  }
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

  /// Releases the decoded source image after the dialog is unmounted.
  @override
  void dispose() {
    widget.sourceImage.dispose();
    super.dispose();
  }

  /// Builds the crop editor with cover preview controls.
  @override
  Widget build(BuildContext context) {
    final l10n = AppLocalizations.of(context)!;
    final settings = _ThemeImageCropSettings(
      zoom: _zoom,
      offsetX: _offsetX,
      offsetY: _offsetY,
    );
    final maxDialogHeight = (MediaQuery.sizeOf(context).height * 0.9)
        .clamp(0.0, 720.0)
        .toDouble();
    return OperitDialogScaffold(
      title: l10n.settingsAppearanceBubbleImageCrop,
      maxWidth: 460,
      // Keep the action bar on screen on small portrait devices. Without a
      // finite height, the scroll view receives unbounded constraints and
      // lays out the tall background preview together with all controls,
      // leaving the save button outside the viewport (especially on iOS).
      maxHeight: maxDialogHeight,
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
      child: SingleChildScrollView(
        child: Column(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.start,
          children: <Widget>[
            AspectRatio(
              aspectRatio: widget.aspectRatio,
              child: ClipRRect(
                borderRadius: BorderRadius.circular(12),
                child: CustomPaint(
                  painter: _ThemeImageCropPreviewPainter(
                    image: widget.sourceImage,
                    aspectRatio: widget.aspectRatio,
                    settings: settings,
                  ),
                ),
              ),
            ),
            const SizedBox(height: 12),
            SettingsSliderRow(
              icon: Icons.zoom_in_outlined,
              label: l10n.zoom,
              value: _zoom,
              min: 1,
              max: 4,
              divisions: 30,
              valueText: '${_zoom.toStringAsFixed(1)}x',
              onChanged: (value) => setState(() => _zoom = value),
            ),
            SettingsSliderRow(
              icon: Icons.swap_horiz_outlined,
              label: 'X',
              value: _offsetX,
              min: -1,
              max: 1,
              divisions: 40,
              valueText: _offsetX.toStringAsFixed(2),
              onChanged: (value) => setState(() => _offsetX = value),
            ),
            SettingsSliderRow(
              icon: Icons.swap_vert_outlined,
              label: 'Y',
              value: _offsetY,
              min: -1,
              max: 1,
              divisions: 40,
              valueText: _offsetY.toStringAsFixed(2),
              onChanged: (value) => setState(() => _offsetY = value),
            ),
          ],
        ),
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
  });

  final ui.Image image;
  final double aspectRatio;
  final _ThemeImageCropSettings settings;

  /// Paints the cropped image without stretching its pixels.
  @override
  void paint(Canvas canvas, Size size) {
    final src = _themeImageCropRect(
      image,
      aspectRatio: aspectRatio,
      settings: settings,
    );
    canvas.drawImageRect(image, src, Offset.zero & size, Paint());
  }

  /// Reports whether the crop preview needs repainting.
  @override
  bool shouldRepaint(covariant _ThemeImageCropPreviewPainter oldDelegate) {
    return oldDelegate.image != image ||
        oldDelegate.aspectRatio != aspectRatio ||
        oldDelegate.settings != settings;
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
    _showFontImportError(context, error);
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
  if (!context.mounted) return;
  final l10n = AppLocalizations.of(context)!;
  ScaffoldMessenger.of(context).showSnackBar(
    SnackBar(content: Text(l10n.settingsAppearanceThemeConfigFailed('$error'))),
  );
}

/// Mutable per-side bubble font selection edited by the chat body dialog.
class _SideFontValues {
  _SideFontValues({
    required this.active,
    required this.fontType,
    required this.systemFontName,
    required this.customFontPath,
  });

  bool active;
  String fontType;
  String? systemFontName;
  String? customFontPath;
}

/// Summarizes the per-side bubble fonts for the chat body settings tile.
String _chatBodyFontLabel(
  AppLocalizations l10n,
  ThemePreferenceSnapshot snapshot,
) {
  final userActive = snapshot.bubbleUserUseCustomFont;
  final aiActive = snapshot.bubbleAiUseCustomFont;
  if (!userActive && !aiActive) {
    return l10n.settingsAppearanceChatBodyFontFollow;
  }
  final parts = <String>[
    if (userActive)
      '${l10n.settingsAppearanceUserBubbleFont}: '
          '${_bubbleFontLabel(l10n, snapshot, isUser: true)}',
    if (aiActive)
      '${l10n.settingsAppearanceAiBubbleFont}: '
          '${_bubbleFontLabel(l10n, snapshot, isUser: false)}',
  ];
  return parts.join(' · ');
}

/// Shows one merged editor for the user and AI bubble fonts. Both sides are
/// edited together unless the split toggle is on, while the underlying
/// per-side preferences stay unchanged for compatibility.
Future<void> _showChatBodyFontDialog(
  BuildContext context,
  OperitThemeController themeController,
  ThemePreferenceSnapshot snapshot,
) async {
  final l10n = AppLocalizations.of(context)!;
  final user = _SideFontValues(
    active: snapshot.bubbleUserUseCustomFont,
    fontType: snapshot.bubbleUserFontType,
    systemFontName: snapshot.bubbleUserSystemFontName,
    customFontPath: snapshot.bubbleUserCustomFontPath,
  );
  final ai = _SideFontValues(
    active: snapshot.bubbleAiUseCustomFont,
    fontType: snapshot.bubbleAiFontType,
    systemFontName: snapshot.bubbleAiSystemFontName,
    customFontPath: snapshot.bubbleAiCustomFontPath,
  );
  var anyActive = user.active || ai.active;
  var splitSides = !user.active == !ai.active
      ? user.active &&
            ai.active &&
            (user.fontType != ai.fontType ||
                user.systemFontName != ai.systemFontName ||
                user.customFontPath != ai.customFontPath)
      : true;

  await showDialog<void>(
    context: context,
    builder: (dialogContext) {
      return StatefulBuilder(
        builder: (context, setDialogState) {
          Future<void> pickFontFile(_SideFontValues values) async {
            try {
              final imported = await _selectThemeFont();
              if (imported == null || !context.mounted) return;
              setDialogState(() {
                values
                  ..active = true
                  ..fontType = UserPreferencesManager.FONT_TYPE_FILE
                  ..customFontPath = imported.storagePath;
              });
            } catch (error) {
              _showFontImportError(context, error);
            }
          }

          Future<void> pickDeviceFont(_SideFontValues values) async {
            try {
              final selected = await showDeviceFontPicker(
                context,
                selectedName: values.systemFontName,
              );
              if (selected == null || !context.mounted) return;
              final imported = await ThemeAssetStore().importFontBytes(
                bytes: selected.bytes,
                fileName: 'device-font.ttf',
              );
              if (!context.mounted) return;
              setDialogState(() {
                values
                  ..active = true
                  ..fontType = UserPreferencesManager.FONT_TYPE_DEVICE
                  ..systemFontName = selected.name
                  ..customFontPath = imported.storagePath;
              });
            } catch (error) {
              _showFontImportError(context, error);
            }
          }

          List<Widget> fontControls(_SideFontValues values) => <Widget>[
            _AppearanceFieldBlock(
              label: l10n.settingsAppearanceFontFamily,
              badge: values.fontType == UserPreferencesManager.FONT_TYPE_DEVICE
                  ? values.systemFontName!
                  : values.fontType == UserPreferencesManager.FONT_TYPE_FILE
                  ? l10n.settingsAppearanceFontCustom
                  : _fontFamilyPresetLabel(
                      l10n,
                      _fontFamilyPresetFromSystemName(values.systemFontName),
                    ),
              child: _FontFamilySelector(
                value: _fontFamilyPresetFromSystemName(values.systemFontName),
                hasSelection:
                    values.fontType == UserPreferencesManager.FONT_TYPE_SYSTEM,
                onChanged: (value) {
                  setDialogState(() {
                    values
                      ..active = true
                      ..fontType = UserPreferencesManager.FONT_TYPE_SYSTEM
                      ..systemFontName = _systemFontNameFromPreset(value);
                  });
                },
              ),
            ),
            const SizedBox(height: 10),
            SettingsAssetTile(
              icon: Icons.text_fields,
              title: l10n.settingsAppearanceDeviceFonts,
              subtitle:
                  values.fontType == UserPreferencesManager.FONT_TYPE_DEVICE
                  ? values.systemFontName!
                  : l10n.settingsAppearanceChooseDeviceFont,
              actions: [
                FilledButton.tonalIcon(
                  style: SettingsControlStyles.sectionTextButton(),
                  icon: const Icon(Icons.text_fields, size: 16),
                  label: Text(l10n.settingsAppearanceChooseDeviceFont),
                  onPressed: () {
                    unawaited(pickDeviceFont(values));
                  },
                ),
              ],
            ),
            const SizedBox(height: 10),
            SettingsAssetTile(
              icon: Icons.folder_open_outlined,
              title: l10n.settingsAppearanceCustomFont,
              subtitle: _customFontLabel(
                l10n,
                values.fontType == UserPreferencesManager.FONT_TYPE_FILE
                    ? values.customFontPath
                    : null,
              ),
              actions: <Widget>[
                FilledButton.tonalIcon(
                  style: SettingsControlStyles.sectionTextButton(),
                  onPressed: () {
                    unawaited(pickFontFile(values));
                  },
                  icon: const Icon(Icons.file_upload_outlined, size: 16),
                  label: Text(l10n.settingsAppearanceChooseCustomFont),
                ),
                if (values.fontType == UserPreferencesManager.FONT_TYPE_FILE &&
                    values.customFontPath != null &&
                    values.customFontPath!.isNotEmpty)
                  SettingsEntityIconButton(
                    tooltip: l10n.settingsAppearanceClearCustomFont,
                    icon: Icons.close,
                    onPressed: () {
                      setDialogState(() {
                        values
                          ..customFontPath = ''
                          ..fontType = UserPreferencesManager.FONT_TYPE_SYSTEM
                          ..systemFontName =
                              UserPreferencesManager.SYSTEM_FONT_DEFAULT;
                      });
                    },
                  ),
              ],
            ),
          ];

          return OperitDialogScaffold(
            title: l10n.settingsAppearanceChatBodyFontSection,
            maxWidth: 460,
            showCloseButton: true,
            actions: <Widget>[
              TextButton(
                onPressed: () => Navigator.of(dialogContext).pop(),
                child: Text(l10n.cancel),
              ),
              FilledButton(
                onPressed: () {
                  final shareWithAi = !splitSides;
                  unawaited(
                    themeController.saveThemeSettings(
                      bubbleUserUseCustomFont: anyActive && user.active,
                      bubbleUserFontType: user.fontType,
                      bubbleUserSystemFontName: user.systemFontName,
                      bubbleUserCustomFontPath: user.customFontPath,
                      bubbleAiUseCustomFont:
                          anyActive && (shareWithAi ? user.active : ai.active),
                      bubbleAiFontType: shareWithAi
                          ? user.fontType
                          : ai.fontType,
                      bubbleAiSystemFontName: shareWithAi
                          ? user.systemFontName
                          : ai.systemFontName,
                      bubbleAiCustomFontPath: shareWithAi
                          ? user.customFontPath
                          : ai.customFontPath,
                    ),
                  );
                  Navigator.of(dialogContext).pop();
                },
                child: Text(l10n.save),
              ),
            ],
            child: Column(
              mainAxisSize: MainAxisSize.min,
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: <Widget>[
                SettingsSwitchRow(
                  icon: Icons.font_download_outlined,
                  title: l10n.settingsAppearanceEnableBubbleFont,
                  value: anyActive,
                  onChanged: (value) {
                    setDialogState(() {
                      anyActive = value;
                      if (!value) {
                        user.active = false;
                        ai.active = false;
                        return;
                      }
                      if (user.active && ai.active) return;
                      if (!user.active && !ai.active) {
                        user
                          ..active = true
                          ..fontType = UserPreferencesManager.FONT_TYPE_SYSTEM
                          ..systemFontName =
                              UserPreferencesManager.SYSTEM_FONT_DEFAULT
                          ..customFontPath = '';
                        ai
                          ..active = true
                          ..fontType = user.fontType
                          ..systemFontName = user.systemFontName
                          ..customFontPath = user.customFontPath;
                        return;
                      }
                      final source = user.active ? user : ai;
                      final target = user.active ? ai : user;
                      target
                        ..active = true
                        ..fontType = source.fontType
                        ..systemFontName = source.systemFontName
                        ..customFontPath = source.customFontPath;
                    });
                  },
                ),
                const SizedBox(height: 8),
                if (anyActive) ...<Widget>[
                  SettingsSwitchRow(
                    icon: Icons.call_split_outlined,
                    title: l10n.settingsAppearanceChatBodySplitSides,
                    value: splitSides,
                    onChanged: (value) {
                      setDialogState(() {
                        splitSides = value;
                        if (!value) {
                          ai
                            ..active = user.active
                            ..fontType = user.fontType
                            ..systemFontName = user.systemFontName
                            ..customFontPath = user.customFontPath;
                        } else {
                          ai
                            ..active = user.active
                            ..fontType = user.fontType
                            ..systemFontName = user.systemFontName
                            ..customFontPath = user.customFontPath;
                        }
                      });
                    },
                  ),
                  const SizedBox(height: 8),
                  if (!splitSides)
                    ...fontControls(user)
                  else ...<Widget>[
                    _BodyText(l10n.settingsAppearanceUserBubbleFont),
                    ...fontControls(user),
                    const SizedBox(height: 10),
                    _BodyText(l10n.settingsAppearanceAiBubbleFont),
                    ...fontControls(ai),
                  ],
                ],
              ],
            ),
          );
        },
      );
    },
  );
}

/// Picks a device font and stores it as the code font asset.
Future<void> _pickCodeDeviceFont(
  BuildContext context,
  OperitThemeController themeController,
) async {
  try {
    final selected = await showDeviceFontPicker(context, selectedName: null);
    if (selected == null) return;
    final imported = await ThemeAssetStore().importFontBytes(
      bytes: selected.bytes,
      fileName: 'device-font.ttf',
    );
    await themeController.saveThemeSettings(
      codeFontType: UserPreferencesManager.FONT_TYPE_DEVICE,
      codeFontSystemName: selected.name,
      codeFontPath: imported.storagePath,
    );
  } catch (error) {
    _showFontImportError(context, error);
  }
}

/// Imports a font file and stores it as the code font asset.
Future<void> _pickCodeCustomFont(
  BuildContext context,
  OperitThemeController themeController,
) async {
  try {
    final imported = await _selectThemeFont();
    if (imported == null) return;
    await themeController.saveThemeSettings(
      codeFontType: UserPreferencesManager.FONT_TYPE_FILE,
      codeFontPath: imported.storagePath,
    );
  } catch (error) {
    _showFontImportError(context, error);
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
  final l10n = AppLocalizations.of(context)!;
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
  final xRange = _buildNinePatchRange(topMarkers, innerWidth);
  final yRange = _buildNinePatchRange(leftMarkers, innerHeight);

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

/// Converts marked pixel positions into normalized stretch bounds.
(double, double) _buildNinePatchRange(List<int> marked, int innerSize) {
  if (marked.isEmpty || innerSize <= 0) {
    throw StateError('nine-patch bubble image is missing stretch markers');
  }
  final start = (marked.first / innerSize).clamp(0.0, 1.0);
  final endExclusive = ((marked.last + 1) / innerSize).clamp(0.0, 1.0);
  return (start, endExclusive);
}

/// Opens a source-first image editor and saves only the accepted draft.
Future<void> _showBubbleImageAdjustDialog(
  BuildContext context,
  OperitThemeController themeController,
  ThemePreferenceSnapshot snapshot, {
  required bool isUser,
}) async {
  final l10n = AppLocalizations.of(context)!;
  final colorScheme = Theme.of(context).colorScheme;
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
            previewBuilder: (context, style) => BubbleSurface(
              color: previewColor,
              borderRadius: BorderRadius.circular(
                (isUser
                        ? snapshot.bubbleUserRoundedCornersEnabled
                        : snapshot.bubbleAiRoundedCornersEnabled)
                    ? 12
                    : 4,
              ),
              imageStyle: style,
              child: Padding(
                padding: EdgeInsets.fromLTRB(
                  isUser
                      ? snapshot.bubbleUserContentPaddingLeft
                      : snapshot.bubbleAiContentPaddingLeft,
                  12,
                  isUser
                      ? snapshot.bubbleUserContentPaddingRight
                      : snapshot.bubbleAiContentPaddingRight,
                  12,
                ),
                child: Text(
                  l10n.settingsAppearanceBubbleImagePreviewText,
                  style: Theme.of(
                    context,
                  ).textTheme.bodyMedium?.copyWith(color: previewTextColor),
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

/// Selects between the body and code font slots with a pill tab strip.
enum _FontSection { normal, code }

class _FontSlotSection extends StatefulWidget {
  const _FontSlotSection({required this.snapshot, required this.controller});

  final ThemePreferenceSnapshot snapshot;
  final OperitThemeController controller;

  @override
  State<_FontSlotSection> createState() => _FontSlotSectionState();
}

class _FontSlotSectionState extends State<_FontSlotSection> {
  _FontSection _section = _FontSection.normal;

  @override
  Widget build(BuildContext context) {
    final l10n = AppLocalizations.of(context)!;
    final snapshot = widget.snapshot;
    final themeController = widget.controller;
    final hasCustomFont =
        snapshot.fontType == UserPreferencesManager.FONT_TYPE_FILE &&
        snapshot.customFontPath != null &&
        snapshot.customFontPath!.isNotEmpty;
    final hasCodeCustomFont =
        snapshot.codeFontType == UserPreferencesManager.FONT_TYPE_FILE &&
        snapshot.codeFontPath != null &&
        snapshot.codeFontPath!.isNotEmpty;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: <Widget>[
        SettingsSegmentedSelector<_FontSection>(
          value: _section,
          hasSelection: true,
          onChanged: (value) {
            setState(() => _section = value);
          },
          segments: <ButtonSegment<_FontSection>>[
            ButtonSegment<_FontSection>(
              value: _FontSection.normal,
              label: Text(l10n.settingsAppearanceNormalFontSection),
            ),
            ButtonSegment<_FontSection>(
              value: _FontSection.code,
              label: Text(l10n.settingsAppearanceCodeFontSection),
            ),
          ],
        ),
        const SizedBox(height: 12),
        if (_section == _FontSection.normal) ...<Widget>[
          _AppearanceFieldBlock(
            label: l10n.settingsAppearanceFontFamily,
            badge: _fontFamilyLabel(l10n, snapshot),
            child: _FontFamilySelector(
              value: _fontFamilyPresetFromSnapshot(snapshot),
              hasSelection:
                  snapshot.fontType == UserPreferencesManager.FONT_TYPE_SYSTEM,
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
            ),
          ),
          const SizedBox(height: 10),
          SettingsAssetTile(
            icon: Icons.font_download_outlined,
            title: l10n.settingsAppearanceDeviceFonts,
            subtitle:
                snapshot.fontType == UserPreferencesManager.FONT_TYPE_DEVICE
                ? snapshot.systemFontName!
                : l10n.settingsAppearanceChooseDeviceFont,
            actions: [
              FilledButton.tonalIcon(
                style: SettingsControlStyles.sectionTextButton(),
                icon: const Icon(Icons.text_fields, size: 16),
                label: Text(l10n.settingsAppearanceChooseDeviceFont),
                onPressed: () => _pickDeviceFont(
                  context,
                  themeController,
                  snapshot.systemFontName,
                ),
              ),
            ],
          ),
          const SizedBox(height: 10),
          SettingsAssetTile(
            icon: Icons.font_download_outlined,
            title: l10n.settingsAppearanceCustomFont,
            subtitle: _customFontLabel(
              l10n,
              hasCustomFont ? snapshot.customFontPath : null,
            ),
            actions: <Widget>[
              FilledButton.tonalIcon(
                style: SettingsControlStyles.sectionTextButton(),
                onPressed: () {
                  unawaited(_pickCustomFont(context, themeController));
                },
                icon: const Icon(Icons.folder_open_outlined, size: 16),
                label: Text(l10n.settingsAppearanceChooseCustomFont),
              ),
              if (hasCustomFont)
                SettingsEntityIconButton(
                  tooltip: l10n.settingsAppearanceClearCustomFont,
                  icon: Icons.close,
                  onPressed: () {
                    unawaited(
                      themeController.saveThemeSettings(
                        useCustomFont: false,
                        fontType: UserPreferencesManager.FONT_TYPE_SYSTEM,
                        systemFontName:
                            UserPreferencesManager.SYSTEM_FONT_DEFAULT,
                        customFontPath: '',
                      ),
                    );
                  },
                ),
            ],
          ),
        ] else ...<Widget>[
          _BodyText(l10n.settingsAppearanceCodeFontDescription),
          const SizedBox(height: 4),
          SettingsAssetTile(
            icon: Icons.text_fields,
            title: l10n.settingsAppearanceDeviceFonts,
            subtitle:
                snapshot.codeFontType == UserPreferencesManager.FONT_TYPE_DEVICE
                ? snapshot.codeFontSystemName!
                : l10n.settingsAppearanceChooseDeviceFont,
            actions: [
              FilledButton.tonalIcon(
                style: SettingsControlStyles.sectionTextButton(),
                icon: const Icon(Icons.text_fields, size: 16),
                label: Text(l10n.settingsAppearanceChooseDeviceFont),
                onPressed: () =>
                    unawaited(_pickCodeDeviceFont(context, themeController)),
              ),
            ],
          ),
          const SizedBox(height: 10),
          SettingsAssetTile(
            icon: Icons.folder_open_outlined,
            title: l10n.settingsAppearanceCustomFont,
            subtitle: _codeFontLabel(
              l10n,
              hasCodeCustomFont ? snapshot.codeFontPath : null,
            ),
            actions: <Widget>[
              FilledButton.tonalIcon(
                style: SettingsControlStyles.sectionTextButton(),
                onPressed: () {
                  unawaited(_pickCodeCustomFont(context, themeController));
                },
                icon: const Icon(Icons.file_upload_outlined, size: 16),
                label: Text(l10n.settingsAppearanceChooseCustomFont),
              ),
              if (hasCodeCustomFont)
                SettingsEntityIconButton(
                  tooltip: l10n.settingsAppearanceClearCustomFont,
                  icon: Icons.close,
                  onPressed: () {
                    unawaited(
                      themeController.saveThemeSettings(
                        codeFontType: UserPreferencesManager.FONT_TYPE_SYSTEM,
                        codeFontSystemName: null,
                        codeFontPath: '',
                      ),
                    );
                  },
                ),
            ],
          ),
          const SizedBox(height: 8),
        ],
      ],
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

String _bubbleFontLabel(
  AppLocalizations l10n,
  ThemePreferenceSnapshot snapshot, {
  required bool isUser,
}) {
  final useCustomFont = isUser
      ? snapshot.bubbleUserUseCustomFont
      : snapshot.bubbleAiUseCustomFont;
  final fontType = isUser
      ? snapshot.bubbleUserFontType
      : snapshot.bubbleAiFontType;
  final systemFontName = isUser
      ? snapshot.bubbleUserSystemFontName
      : snapshot.bubbleAiSystemFontName;
  final customFontPath = isUser
      ? snapshot.bubbleUserCustomFontPath
      : snapshot.bubbleAiCustomFontPath;
  if (!useCustomFont) {
    return l10n.settingsAppearanceFontDefault;
  }
  if (fontType == UserPreferencesManager.FONT_TYPE_DEVICE) {
    return systemFontName!;
  }
  if (fontType == UserPreferencesManager.FONT_TYPE_FILE &&
      customFontPath != null &&
      customFontPath.isNotEmpty) {
    return l10n.settingsAppearanceFontCustom;
  }
  return switch (_fontFamilyPresetFromSystemName(systemFontName)) {
    _FontFamilyPreset.defaultFont => l10n.settingsAppearanceFontDefault,
    _FontFamilyPreset.serif => l10n.settingsAppearanceFontSerif,
    _FontFamilyPreset.monospace => l10n.settingsAppearanceFontMonospace,
  };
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

class _ThemeColorPresetSelector extends StatelessWidget {
  const _ThemeColorPresetSelector({
    required this.selectedId,
    required this.snapshot,
    required this.onChanged,
    required this.onCustomTap,
  });

  final String selectedId;
  final ThemePreferenceSnapshot snapshot;
  final ValueChanged<ThemeColorPreset> onChanged;
  final VoidCallback onCustomTap;

  /// Shows generated M3 preset colors and the exact saved custom colors.
  @override
  Widget build(BuildContext context) {
    final presets = <ThemeColorPreset>[
      ...themeColorPresets,
      ThemeColorPreset(
        id: 'custom',
        primaryColor: snapshot.customPrimaryColor,
        secondaryColor: snapshot.customSecondaryColor,
        useCustomColors: true,
      ),
    ];
    return Wrap(
      spacing: 10,
      runSpacing: 10,
      children: <Widget>[
        for (final preset in presets)
          _ColorPresetTile(
            selected: selectedId == preset.id,
            label: Text(_themeColorPresetLabel(context, preset.id)),
            primaryColor: _themePresetPrimaryColor(context, preset),
            secondaryColor: _themePresetSecondaryColor(context, preset),
            onTap: preset.id == 'custom'
                ? onCustomTap
                : () => onChanged(preset),
          ),
      ],
    );
  }
}

/// Previews the generated primary role instead of the preset's raw seed.
Color _themePresetPrimaryColor(BuildContext context, ThemeColorPreset preset) {
  if (preset.id != 'custom') {
    return _themePresetScheme(context, preset).primary;
  }
  final colorScheme = Theme.of(context).colorScheme;
  return preset.primaryColor == null
      ? colorScheme.primary
      : Color(preset.primaryColor!);
}

/// Previews the coordinated secondary role rather than the legacy accent value.
Color _themePresetSecondaryColor(
  BuildContext context,
  ThemeColorPreset preset,
) {
  if (preset.id != 'custom') {
    return _themePresetScheme(context, preset).secondary;
  }
  final colorScheme = Theme.of(context).colorScheme;
  return preset.secondaryColor == null
      ? colorScheme.secondary
      : Color(preset.secondaryColor!);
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

class _ColorPresetTile extends StatelessWidget {
  const _ColorPresetTile({
    required this.selected,
    required this.label,
    required this.primaryColor,
    required this.secondaryColor,
    required this.onTap,
  });

  final bool selected;
  final Widget label;
  final Color primaryColor;
  final Color secondaryColor;
  final VoidCallback onTap;

  @override
  Widget build(BuildContext context) {
    final colorScheme = Theme.of(context).colorScheme;
    return SizedBox(
      width: 82,
      child: Material(
        color: Colors.transparent,
        child: InkWell(
          borderRadius: BorderRadius.circular(18),
          onTap: onTap,
          child: AnimatedContainer(
            duration: const Duration(milliseconds: 180),
            curve: Curves.easeOutCubic,
            padding: const EdgeInsets.symmetric(horizontal: 6, vertical: 8),
            decoration: BoxDecoration(
              color: selected
                  ? colorScheme.primaryContainer.withValues(alpha: 0.28)
                  : Colors.transparent,
              borderRadius: BorderRadius.circular(18),
            ),
            child: Column(
              mainAxisSize: MainAxisSize.min,
              children: <Widget>[
                _SplitColorCircle(
                  selected: selected,
                  primaryColor: primaryColor,
                  secondaryColor: secondaryColor,
                ),
                const SizedBox(height: 6),
                DefaultTextStyle.merge(
                  textAlign: TextAlign.center,
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                  style: Theme.of(context).textTheme.labelSmall?.copyWith(
                    color: selected
                        ? colorScheme.onPrimaryContainer
                        : colorScheme.onSurfaceVariant,
                    fontWeight: selected
                        ? OperitFontWeight.bold
                        : OperitFontWeight.medium,
                  ),
                  child: label,
                ),
              ],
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
    return AnimatedContainer(
      duration: const Duration(milliseconds: 180),
      curve: Curves.easeOutCubic,
      width: 48,
      height: 48,
      padding: const EdgeInsets.all(3),
      decoration: BoxDecoration(
        shape: BoxShape.circle,
        border: Border.all(
          width: selected ? 2 : 1,
          color: selected
              ? colorScheme.primary
              : colorScheme.outlineVariant.withValues(alpha: 0.68),
        ),
        boxShadow: selected
            ? <BoxShadow>[
                BoxShadow(
                  blurRadius: 14,
                  offset: const Offset(0, 4),
                  color: colorScheme.primary.withValues(alpha: 0.16),
                ),
              ]
            : const <BoxShadow>[],
      ),
      child: Stack(
        fit: StackFit.expand,
        children: <Widget>[
          ClipOval(
            child: DecoratedBox(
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
          ),
          if (selected)
            Center(
              child: DecoratedBox(
                decoration: BoxDecoration(
                  color: colorScheme.surface.withValues(alpha: 0.84),
                  shape: BoxShape.circle,
                ),
                child: Padding(
                  padding: const EdgeInsets.all(3),
                  child: Icon(
                    Icons.check,
                    size: 16,
                    color: colorScheme.primary,
                  ),
                ),
              ),
            ),
        ],
      ),
    );
  }
}

String _themeColorPresetLabel(BuildContext context, String id) {
  final l10n = AppLocalizations.of(context)!;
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
  const _AvatarShapeSelector({required this.value, required this.onChanged});

  final _AvatarShapePreset value;
  final ValueChanged<_AvatarShapePreset> onChanged;

  @override
  Widget build(BuildContext context) {
    final l10n = AppLocalizations.of(context)!;
    return SettingsSegmentedSelector<_AvatarShapePreset>(
      value: value,
      onChanged: onChanged,
      segments: <ButtonSegment<_AvatarShapePreset>>[
        ButtonSegment<_AvatarShapePreset>(
          value: _AvatarShapePreset.circle,
          icon: const Icon(Icons.circle_outlined, size: 16),
          label: Text(l10n.settingsAppearanceAvatarShapeCircle),
        ),
        ButtonSegment<_AvatarShapePreset>(
          value: _AvatarShapePreset.square,
          icon: const Icon(Icons.crop_square_outlined, size: 16),
          label: Text(l10n.settingsAppearanceAvatarShapeSquare),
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

String _avatarShapeLabel(AppLocalizations l10n, String avatarShape) {
  return switch (_avatarShapeFromSnapshot(avatarShape)) {
    _AvatarShapePreset.circle => l10n.settingsAppearanceAvatarShapeCircle,
    _AvatarShapePreset.square => l10n.settingsAppearanceAvatarShapeSquare,
  };
}

class _MessageStyleSelector extends StatelessWidget {
  const _MessageStyleSelector({required this.value, required this.onChanged});

  final String value;
  final ValueChanged<String> onChanged;

  @override
  Widget build(BuildContext context) {
    final l10n = AppLocalizations.of(context)!;
    return SettingsSegmentedSelector<String>(
      value: value,
      onChanged: onChanged,
      segments: <ButtonSegment<String>>[
        ButtonSegment<String>(
          value: UserPreferencesManager.CHAT_STYLE_CURSOR,
          icon: const Icon(Icons.terminal_outlined, size: 16),
          label: Text(l10n.settingsAppearanceMessageStyleClean),
        ),
        ButtonSegment<String>(
          value: UserPreferencesManager.CHAT_STYLE_BUBBLE,
          icon: const Icon(Icons.chat_bubble_outline, size: 16),
          label: Text(l10n.settingsAppearanceMessageStyleCard),
        ),
      ],
    );
  }
}

class _InputStyleSelector extends StatelessWidget {
  const _InputStyleSelector({required this.value, required this.onChanged});

  final String value;
  final ValueChanged<String> onChanged;

  /// Builds the segmented control for input style choices.
  @override
  Widget build(BuildContext context) {
    final l10n = AppLocalizations.of(context)!;
    return SettingsSegmentedSelector<String>(
      value: value,
      onChanged: onChanged,
      segments: <ButtonSegment<String>>[
        ButtonSegment<String>(
          value: UserPreferencesManager.INPUT_STYLE_CLASSIC,
          icon: const Icon(Icons.chat_outlined, size: 16),
          label: Text(l10n.settingsAppearanceInputStyleClassic),
        ),
        ButtonSegment<String>(
          value: UserPreferencesManager.INPUT_STYLE_AGENT,
          icon: const Icon(Icons.hub_outlined, size: 16),
          label: Text(l10n.settingsAppearanceInputStyleAgent),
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

/// Formats the input style label for the appearance settings panel.
String _inputStyleLabel(AppLocalizations l10n, String value) {
  return switch (_inputStyleValue(value)) {
    UserPreferencesManager.INPUT_STYLE_CLASSIC =>
      l10n.settingsAppearanceInputStyleClassic,
    UserPreferencesManager.INPUT_STYLE_AGENT =>
      l10n.settingsAppearanceInputStyleAgent,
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
    required this.onChanged,
    required this.onCustomTap,
  });

  final _MessageColorPreset value;
  final ValueChanged<_MessageColorPreset> onChanged;
  final VoidCallback onCustomTap;

  @override
  Widget build(BuildContext context) {
    final l10n = AppLocalizations.of(context)!;
    return Padding(
      padding: const EdgeInsets.symmetric(vertical: 8),
      child: Wrap(
        spacing: 10,
        runSpacing: 10,
        children: <Widget>[
          for (final preset in _messageColorPresetChoices)
            _ColorPresetTile(
              selected: value == preset,
              label: Text(_messageColorPresetName(l10n, preset)),
              primaryColor: _messagePresetPrimaryColor(context, preset),
              secondaryColor: _messagePresetSecondaryColor(context, preset),
              onTap: () => onChanged(preset),
            ),
          _ColorPresetTile(
            selected: value == _MessageColorPreset.custom,
            label: Text(
              _messageColorPresetName(l10n, _MessageColorPreset.custom),
            ),
            primaryColor: _customPresetPrimaryPreviewColor,
            secondaryColor: _customPresetSecondaryPreviewColor,
            onTap: onCustomTap,
          ),
        ],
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

Future<void> _showThemeColorDialog(
  BuildContext context,
  OperitThemeController themeController,
  ThemePreferenceSnapshot snapshot,
) async {
  final l10n = AppLocalizations.of(context)!;
  final colorScheme = Theme.of(context).colorScheme;
  var primaryColor = Color(
    snapshot.customPrimaryColor ?? colorScheme.primary.toARGB32(),
  );
  var secondaryColor = Color(
    snapshot.customSecondaryColor ?? colorScheme.secondary.toARGB32(),
  );
  await showDialog<void>(
    context: context,
    builder: (dialogContext) {
      return StatefulBuilder(
        builder: (context, setDialogState) {
          return OperitDialogScaffold(
            title: l10n.settingsAppearanceCustomColorsTitle,
            maxWidth: 420,
            showCloseButton: true,
            actions: <Widget>[
              TextButton(
                onPressed: () => Navigator.of(dialogContext).pop(),
                child: Text(l10n.cancel),
              ),
              FilledButton(
                onPressed: () {
                  unawaited(
                    themeController.saveThemeSettings(
                      useCustomColors: true,
                      customPrimaryColor: primaryColor.toARGB32(),
                      customSecondaryColor: secondaryColor.toARGB32(),
                    ),
                  );
                  Navigator.of(dialogContext).pop();
                },
                child: Text(l10n.save),
              ),
            ],
            child: Column(
              mainAxisSize: MainAxisSize.min,
              children: <Widget>[
                _EditableColorRow(
                  label: l10n.settingsAppearancePrimaryColor,
                  color: primaryColor,
                  onTap: () async {
                    final picked = await _showSingleColorPickerDialog(
                      context,
                      title: l10n.settingsAppearancePrimaryColor,
                      initialColor: primaryColor,
                    );
                    if (picked == null || !dialogContext.mounted) {
                      return;
                    }
                    setDialogState(() {
                      primaryColor = picked;
                    });
                  },
                ),
                const SizedBox(height: 10),
                _EditableColorRow(
                  label: l10n.settingsAppearanceSecondaryColor,
                  color: secondaryColor,
                  onTap: () async {
                    final picked = await _showSingleColorPickerDialog(
                      context,
                      title: l10n.settingsAppearanceSecondaryColor,
                      initialColor: secondaryColor,
                    );
                    if (picked == null || !dialogContext.mounted) {
                      return;
                    }
                    setDialogState(() {
                      secondaryColor = picked;
                    });
                  },
                ),
              ],
            ),
          );
        },
      );
    },
  );
}

Future<void> _showMessageColorDialog(
  BuildContext context,
  OperitThemeController themeController,
  ThemePreferenceSnapshot snapshot,
) async {
  final l10n = AppLocalizations.of(context)!;
  final colorScheme = Theme.of(context).colorScheme;
  var cursorUserColor = Color(
    snapshot.cursorUserBubbleColor ?? colorScheme.primaryContainer.toARGB32(),
  );
  var userBubbleColor = Color(
    snapshot.bubbleUserBubbleColor ?? colorScheme.primaryContainer.toARGB32(),
  );
  var aiBubbleColor = Color(
    snapshot.bubbleAiBubbleColor ??
        colorScheme.surfaceContainerHighest.toARGB32(),
  );
  var userTextColor = Color(
    snapshot.bubbleUserTextColor ?? colorScheme.onPrimaryContainer.toARGB32(),
  );
  var aiTextColor = Color(
    snapshot.bubbleAiTextColor ?? colorScheme.onSurface.toARGB32(),
  );
  await showDialog<void>(
    context: context,
    builder: (dialogContext) {
      return StatefulBuilder(
        builder: (context, setDialogState) {
          return OperitDialogScaffold(
            title: l10n.settingsAppearanceCustomMessageColorsTitle,
            maxWidth: 460,
            showCloseButton: true,
            actions: <Widget>[
              TextButton(
                onPressed: () => Navigator.of(dialogContext).pop(),
                child: Text(l10n.cancel),
              ),
              FilledButton(
                onPressed: () {
                  unawaited(
                    themeController.saveThemeSettings(
                      cursorUserBubbleColor: cursorUserColor.toARGB32(),
                      bubbleUserBubbleColor: userBubbleColor.toARGB32(),
                      bubbleAiBubbleColor: aiBubbleColor.toARGB32(),
                      bubbleUserTextColor: userTextColor.toARGB32(),
                      bubbleAiTextColor: aiTextColor.toARGB32(),
                    ),
                  );
                  Navigator.of(dialogContext).pop();
                },
                child: Text(l10n.save),
              ),
            ],
            child: SingleChildScrollView(
              child: Column(
                mainAxisSize: MainAxisSize.min,
                children: <Widget>[
                  _EditableColorRow(
                    label: l10n.settingsAppearanceCursorUserBubbleColor,
                    color: cursorUserColor,
                    onTap: () async {
                      final picked = await _showSingleColorPickerDialog(
                        context,
                        title: l10n.settingsAppearanceCursorUserBubbleColor,
                        initialColor: cursorUserColor,
                      );
                      if (picked == null || !dialogContext.mounted) {
                        return;
                      }
                      setDialogState(() {
                        cursorUserColor = picked;
                      });
                    },
                  ),
                  const SizedBox(height: 10),
                  _EditableColorRow(
                    label: l10n.settingsAppearanceUserBubbleColor,
                    color: userBubbleColor,
                    onTap: () async {
                      final picked = await _showSingleColorPickerDialog(
                        context,
                        title: l10n.settingsAppearanceUserBubbleColor,
                        initialColor: userBubbleColor,
                      );
                      if (picked == null || !dialogContext.mounted) {
                        return;
                      }
                      setDialogState(() {
                        userBubbleColor = picked;
                      });
                    },
                  ),
                  const SizedBox(height: 10),
                  _EditableColorRow(
                    label: l10n.settingsAppearanceAiBubbleColor,
                    color: aiBubbleColor,
                    onTap: () async {
                      final picked = await _showSingleColorPickerDialog(
                        context,
                        title: l10n.settingsAppearanceAiBubbleColor,
                        initialColor: aiBubbleColor,
                      );
                      if (picked == null || !dialogContext.mounted) {
                        return;
                      }
                      setDialogState(() {
                        aiBubbleColor = picked;
                      });
                    },
                  ),
                  const SizedBox(height: 10),
                  _EditableColorRow(
                    label: l10n.settingsAppearanceUserTextColor,
                    color: userTextColor,
                    onTap: () async {
                      final picked = await _showSingleColorPickerDialog(
                        context,
                        title: l10n.settingsAppearanceUserTextColor,
                        initialColor: userTextColor,
                      );
                      if (picked == null || !dialogContext.mounted) {
                        return;
                      }
                      setDialogState(() {
                        userTextColor = picked;
                      });
                    },
                  ),
                  const SizedBox(height: 10),
                  _EditableColorRow(
                    label: l10n.settingsAppearanceAiTextColor,
                    color: aiTextColor,
                    onTap: () async {
                      final picked = await _showSingleColorPickerDialog(
                        context,
                        title: l10n.settingsAppearanceAiTextColor,
                        initialColor: aiTextColor,
                      );
                      if (picked == null || !dialogContext.mounted) {
                        return;
                      }
                      setDialogState(() {
                        aiTextColor = picked;
                      });
                    },
                  ),
                ],
              ),
            ),
          );
        },
      );
    },
  );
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

  /// Builds the preview, mode-specific inputs, and preset swatches.
  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final l10n = AppLocalizations.of(context)!;
    final color = _hsv.toColor();
    final isHex = _mode == _ColorPickerMode.hex;
    final isHsv = _mode == _ColorPickerMode.hsv;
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
      final max = switch (_mode) {
        _ColorPickerMode.hex => 0xFFFFFF,
        _ColorPickerMode.rgb => 255,
        _ColorPickerMode.hsv => index == 0 ? 360 : 100,
      };
      final unit = isHsv ? (index == 0 ? '°' : '%') : null;
      final field = _fields[index];
      final fieldValid = _parseValue(field.text, max) != null;
      valid = valid && fieldValid;
      final input = TextField(
        key: ValueKey((_mode, index)),
        controller: field,
        autocorrect: false,
        enableSuggestions: false,
        keyboardType: isHex
            ? TextInputType.text
            : TextInputType.numberWithOptions(decimal: isHsv),
        decoration: InputDecoration(
          isDense: true,
          border: const OutlineInputBorder(),
          labelText: label,
          suffixText: unit,
          errorText: fieldValid ? null : (isHex ? '#RRGGBB' : '0–$max'),
        ),
        onChanged: (text) => setState(() {
          final value = _parseValue(text, max);
          if (value != null) _changeChannel(index, value);
        }),
      );
      inputs.add(
        Padding(
          padding: const EdgeInsets.only(top: 8),
          child: isHex
              ? input
              : Row(
                  children: [
                    Expanded(
                      child: Slider(
                        value: values[index],
                        max: max.toDouble(),
                        divisions: max,
                        semanticFormatterCallback: (value) =>
                            '$label ${_formatValue(value)}${unit ?? ''}',
                        onChanged: (value) => setState(() {
                          _changeChannel(index, value);
                          field.text = _formatValue(value);
                        }),
                      ),
                    ),
                    SizedBox(width: 104, child: input),
                  ],
                ),
        ),
      );
    }
    return OperitDialogScaffold(
      title: widget.title,
      maxWidth: 420,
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
            height: 62,
            decoration: BoxDecoration(
              color: color,
              borderRadius: BorderRadius.circular(12),
              border: Border.all(color: theme.colorScheme.outlineVariant),
            ),
          ),
          const SizedBox(height: 12),
          SegmentedButton<_ColorPickerMode>(
            expandedInsets: EdgeInsets.zero,
            showSelectedIcon: false,
            segments: [
              for (final mode in _ColorPickerMode.values)
                ButtonSegment(
                  value: mode,
                  label: Text(mode.name.toUpperCase()),
                ),
            ],
            selected: {_mode},
            onSelectionChanged: (selection) => setState(() {
              FocusScope.of(context).unfocus();
              _mode = selection.single;
              _syncFields();
            }),
          ),
          const SizedBox(height: 8),
          ...inputs,
          const SizedBox(height: 16),
          Text(
            l10n.settingsAppearancePresets,
            style: theme.textTheme.labelLarge,
          ),
          const SizedBox(height: 8),
          Wrap(
            spacing: 8,
            runSpacing: 8,
            children: [
              for (final preset in _pickerPresetColors)
                _ColorSwatchButton(
                  color: preset,
                  selected: preset.toARGB32() == color.toARGB32(),
                  onTap: () => setState(() {
                    FocusScope.of(context).unfocus();
                    _hsv = HSVColor.fromColor(preset);
                    _syncFields();
                  }),
                ),
            ],
          ),
        ],
      ),
    );
  }
}

const List<Color> _pickerPresetColors = <Color>[
  Color(0xFFE53935),
  Color(0xFFD81B60),
  Color(0xFF8E24AA),
  Color(0xFF5E35B1),
  Color(0xFF3949AB),
  Color(0xFF1E88E5),
  Color(0xFF039BE5),
  Color(0xFF00ACC1),
  Color(0xFF00897B),
  Color(0xFF43A047),
  Color(0xFF7CB342),
  Color(0xFFC0CA33),
  Color(0xFFFDD835),
  Color(0xFFFFB300),
  Color(0xFFFB8C00),
  Color(0xFFF4511E),
  Color(0xFF6D4C41),
  Color(0xFF546E7A),
  Color(0xFF111827),
  Color(0xFFFFFFFF),
];

class _ColorSwatchButton extends StatelessWidget {
  const _ColorSwatchButton({
    required this.color,
    required this.selected,
    required this.onTap,
  });

  final Color color;
  final bool selected;
  final VoidCallback onTap;

  @override
  Widget build(BuildContext context) {
    final colorScheme = Theme.of(context).colorScheme;
    return InkWell(
      borderRadius: BorderRadius.circular(999),
      onTap: onTap,
      child: AnimatedContainer(
        duration: const Duration(milliseconds: 160),
        curve: Curves.easeOutCubic,
        width: 34,
        height: 34,
        padding: const EdgeInsets.all(3),
        decoration: BoxDecoration(
          shape: BoxShape.circle,
          border: Border.all(
            width: selected ? 2 : 1,
            color: selected
                ? colorScheme.primary
                : colorScheme.outlineVariant.withValues(alpha: 0.72),
          ),
        ),
        child: DecoratedBox(
          decoration: BoxDecoration(color: color, shape: BoxShape.circle),
          child: selected
              ? Icon(Icons.check, size: 16, color: colorScheme.onPrimary)
              : null,
        ),
      ),
    );
  }
}

class _EditableColorRow extends StatelessWidget {
  const _EditableColorRow({
    required this.label,
    required this.color,
    required this.onTap,
  });

  final String label;
  final Color color;
  final VoidCallback onTap;

  @override
  Widget build(BuildContext context) {
    final colorScheme = Theme.of(context).colorScheme;
    return Material(
      color: Colors.transparent,
      child: InkWell(
        borderRadius: BorderRadius.circular(14),
        onTap: onTap,
        child: Padding(
          padding: const EdgeInsets.symmetric(horizontal: 4, vertical: 6),
          child: Row(
            children: <Widget>[
              DecoratedBox(
                decoration: BoxDecoration(
                  color: color,
                  shape: BoxShape.circle,
                  border: Border.all(
                    color: colorScheme.outlineVariant.withValues(alpha: 0.72),
                  ),
                ),
                child: const SizedBox.square(dimension: 32),
              ),
              const SizedBox(width: 12),
              Expanded(
                child: Text(
                  label,
                  style: Theme.of(context).textTheme.bodyMedium?.copyWith(
                    fontWeight: OperitFontWeight.bold,
                  ),
                ),
              ),
              Text(
                _hexColorText(color),
                style: Theme.of(context).textTheme.labelMedium?.copyWith(
                  color: colorScheme.onSurfaceVariant,
                ),
              ),
              const SizedBox(width: 8),
              const Icon(Icons.palette_outlined, size: 18),
            ],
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

String _messageColorPresetLabel(
  AppLocalizations l10n,
  ThemePreferenceSnapshot snapshot,
) {
  return _messageColorPresetName(
    l10n,
    _messageColorPresetFromSnapshot(snapshot),
  );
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

enum _MessageSurface { normal, custom }

class _MessageSurfaceSelector extends StatelessWidget {
  /// Creates mode shortcuts whose custom action can always reopen the editor.
  const _MessageSurfaceSelector({required this.value, required this.onChanged});

  final _MessageSurface value;
  final ValueChanged<_MessageSurface> onChanged;

  /// Opens custom settings even when custom mode is already selected.
  @override
  Widget build(BuildContext context) {
    final l10n = AppLocalizations.of(context)!;
    return Wrap(
      spacing: 8,
      runSpacing: 8,
      children: [
        for (final mode in _MessageSurface.values)
          ChoiceChip(
            selected: value == mode,
            avatar: Icon(
              mode == _MessageSurface.normal
                  ? Icons.layers_outlined
                  : Icons.tune,
              size: 16,
            ),
            label: Text(_messageSurfaceLabel(l10n, mode)),
            onSelected: (_) => onChanged(mode),
          ),
      ],
    );
  }
}

/// Reads the released mode flag independently of the stored per-region choices.
_MessageSurface _surfaceFromSnapshot(ThemePreferenceSnapshot snapshot) =>
    snapshot.transparentSurfaceEnabled
    ? _MessageSurface.custom
    : _MessageSurface.normal;

/// Names the two global material modes.
String _messageSurfaceLabel(AppLocalizations l10n, _MessageSurface surface) =>
    switch (surface) {
      _MessageSurface.normal => l10n.settingsAppearanceMessageSurfaceNormal,
      _MessageSurface.custom => l10n.settingsAppearanceMessageSurfaceCustom,
    };

/// Saves normal mode directly or opens an isolated custom material draft.
Future<void> _applyMessageSurface(
  BuildContext context,
  OperitThemeController themeController,
  ThemePreferenceSnapshot snapshot,
  _MessageSurface surface,
) async {
  if (surface == _MessageSurface.normal) {
    await themeController.saveThemeSettings(transparentSurfaceEnabled: false);
    return;
  }
  await showDialog<void>(
    context: context,
    barrierDismissible: false,
    builder: (_) => ThemeSurfaceSettingsDialog(
      snapshot: snapshot,
      onSave: themeController.saveAppearanceFields,
    ),
  );
}

class _BubbleImageRenderModeSelector extends StatelessWidget {
  const _BubbleImageRenderModeSelector({
    required this.value,
    required this.onChanged,
  });

  final String value;
  final ValueChanged<String> onChanged;

  @override
  Widget build(BuildContext context) {
    final l10n = AppLocalizations.of(context)!;
    return SettingsSegmentedSelector<String>(
      value: _bubbleImageRenderModeValue(value),
      onChanged: onChanged,
      segments: <ButtonSegment<String>>[
        ButtonSegment<String>(
          value:
              UserPreferencesManager.BUBBLE_IMAGE_RENDER_MODE_TILED_NINE_SLICE,
          icon: const Icon(Icons.grid_view_outlined, size: 16),
          label: Text(l10n.settingsAppearanceBubbleImageTiledNineSlice),
        ),
        ButtonSegment<String>(
          value: UserPreferencesManager.BUBBLE_IMAGE_RENDER_MODE_NINE_PATCH,
          icon: const Icon(Icons.crop_free_outlined, size: 16),
          label: Text(l10n.settingsAppearanceBubbleImageNinePatch),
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

String _bubbleImageRenderModeLabel(AppLocalizations l10n, String value) {
  return _bubbleImageRenderModeValue(value) ==
          UserPreferencesManager.BUBBLE_IMAGE_RENDER_MODE_NINE_PATCH
      ? l10n.settingsAppearanceBubbleImageNinePatch
      : l10n.settingsAppearanceBubbleImageTiledNineSlice;
}

enum _FontFamilyPreset { defaultFont, serif, monospace }

class _FontFamilySelector extends StatelessWidget {
  const _FontFamilySelector({
    required this.value,
    required this.onChanged,
    required this.hasSelection,
  });

  final _FontFamilyPreset value;
  final ValueChanged<_FontFamilyPreset> onChanged;
  final bool hasSelection;

  @override
  Widget build(BuildContext context) {
    final l10n = AppLocalizations.of(context)!;
    return SettingsSegmentedSelector<_FontFamilyPreset>(
      value: value,
      hasSelection: hasSelection,
      onChanged: onChanged,
      segments: <ButtonSegment<_FontFamilyPreset>>[
        ButtonSegment<_FontFamilyPreset>(
          value: _FontFamilyPreset.defaultFont,
          label: Text(l10n.settingsAppearanceFontDefault),
        ),
        ButtonSegment<_FontFamilyPreset>(
          value: _FontFamilyPreset.serif,
          label: Text(l10n.settingsAppearanceFontSerif),
        ),
        ButtonSegment<_FontFamilyPreset>(
          value: _FontFamilyPreset.monospace,
          label: Text(l10n.settingsAppearanceFontMonospace),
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
  const _MessageDensitySelector({required this.value, required this.onChanged});

  final _MessageDensity value;
  final ValueChanged<_MessageDensity> onChanged;

  @override
  Widget build(BuildContext context) {
    final l10n = AppLocalizations.of(context)!;
    return SettingsSegmentedSelector<_MessageDensity>(
      value: value,
      onChanged: onChanged,
      segments: <ButtonSegment<_MessageDensity>>[
        ButtonSegment<_MessageDensity>(
          value: _MessageDensity.comfortable,
          icon: const Icon(Icons.view_agenda_outlined, size: 16),
          label: Text(l10n.settingsAppearanceMessageDensityComfortable),
        ),
        ButtonSegment<_MessageDensity>(
          value: _MessageDensity.compact,
          icon: const Icon(Icons.density_small_outlined, size: 16),
          label: Text(l10n.settingsAppearanceMessageDensityCompact),
        ),
      ],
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

String _messageStyleLabel(AppLocalizations l10n, String value) {
  return switch (value) {
    UserPreferencesManager.CHAT_STYLE_BUBBLE =>
      l10n.settingsAppearanceMessageStyleCard,
    _ => l10n.settingsAppearanceMessageStyleClean,
  };
}

String _messageDensityLabel(AppLocalizations l10n, _MessageDensity value) {
  return switch (value) {
    _MessageDensity.comfortable =>
      l10n.settingsAppearanceMessageDensityComfortable,
    _MessageDensity.compact => l10n.settingsAppearanceMessageDensityCompact,
  };
}

class _ThemeModeSelector extends StatelessWidget {
  const _ThemeModeSelector({required this.value, required this.onChanged});

  final ThemeMode value;
  final ValueChanged<ThemeMode> onChanged;

  @override
  Widget build(BuildContext context) {
    final l10n = AppLocalizations.of(context)!;
    return SettingsSegmentedSelector<ThemeMode>(
      value: value,
      onChanged: onChanged,
      segments: <ButtonSegment<ThemeMode>>[
        ButtonSegment<ThemeMode>(
          value: ThemeMode.system,
          icon: const Icon(Icons.brightness_auto_outlined, size: 16),
          label: Text(l10n.settingsAppearanceThemeSystem),
        ),
        ButtonSegment<ThemeMode>(
          value: ThemeMode.light,
          icon: const Icon(Icons.light_mode_outlined, size: 16),
          label: Text(l10n.settingsAppearanceThemeLight),
        ),
        ButtonSegment<ThemeMode>(
          value: ThemeMode.dark,
          icon: const Icon(Icons.dark_mode_outlined, size: 16),
          label: Text(l10n.settingsAppearanceThemeDark),
        ),
      ],
    );
  }
}

String _themeModeLabel(AppLocalizations l10n, ThemeMode mode) {
  return switch (mode) {
    ThemeMode.system => l10n.settingsAppearanceThemeSystem,
    ThemeMode.light => l10n.settingsAppearanceThemeLight,
    ThemeMode.dark => l10n.settingsAppearanceThemeDark,
  };
}

class _SectionCard extends StatelessWidget {
  const _SectionCard({
    required this.title,
    this.icon,
    this.action,
    required this.children,
  });

  final String title;
  final IconData? icon;
  final Widget? action;
  final List<Widget> children;

  @override
  Widget build(BuildContext context) {
    final colorScheme = Theme.of(context).colorScheme;
    final radius = BorderRadius.circular(12);
    return Padding(
      padding: const EdgeInsets.only(bottom: 10),
      child: OperitGlassSurface(
        color: colorScheme.surfaceContainerHighest.withValues(alpha: 0.36),
        borderRadius: radius,
        border: Border.all(
          color: colorScheme.onSurface.withValues(alpha: 0.08),
        ),
        material: true,
        child: Padding(
          padding: const EdgeInsets.fromLTRB(14, 12, 14, 12),
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            mainAxisSize: MainAxisSize.min,
            children: <Widget>[
              Row(
                children: <Widget>[
                  if (icon != null) ...<Widget>[
                    Icon(icon, size: 18, color: colorScheme.primary),
                    const SizedBox(width: 8),
                  ],
                  Expanded(
                    child: Text(
                      title,
                      style: SettingsControlStyles.sectionTitleTextStyle(
                        context,
                      ),
                    ),
                  ),
                  if (action != null) ...<Widget>[
                    action!,
                    const SizedBox(width: 2),
                  ],
                ],
              ),
              const SizedBox(height: 8),
              ...children,
            ],
          ),
        ),
      ),
    );
  }
}

class _AppearanceFieldBlock extends StatelessWidget {
  const _AppearanceFieldBlock({
    required this.label,
    this.badge,
    required this.child,
  });

  final String label;
  final String? badge;
  final Widget child;

  @override
  Widget build(BuildContext context) {
    final colorScheme = Theme.of(context).colorScheme;
    final textTheme = Theme.of(context).textTheme;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      mainAxisSize: MainAxisSize.min,
      children: <Widget>[
        Row(
          children: <Widget>[
            Expanded(
              child: Text(
                label,
                style: textTheme.bodyMedium?.copyWith(
                  fontWeight: OperitFontWeight.bold,
                  color: colorScheme.onSurface,
                ),
              ),
            ),
            if (badge != null && badge!.isNotEmpty)
              SettingsInfoBadge(label: badge!),
          ],
        ),
        const SizedBox(height: 6),
        child,
      ],
    );
  }
}

class _InfoLine extends StatelessWidget {
  const _InfoLine({required this.label, required this.value});

  final String label;
  final String value;

  @override
  Widget build(BuildContext context) {
    return Padding(
      padding: const EdgeInsets.symmetric(vertical: 6),
      child: Row(
        children: <Widget>[
          Expanded(child: Text(label)),
          const SizedBox(width: 12),
          SettingsInfoBadge(label: value),
        ],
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

class _SettingSwitch extends StatelessWidget {
  const _SettingSwitch({
    required this.title,
    required this.value,
    required this.onChanged,
  });

  final String title;
  final bool value;
  final ValueChanged<bool> onChanged;

  @override
  Widget build(BuildContext context) {
    return SettingsSwitchRow(
      title: title,
      value: value,
      onChanged: onChanged,
      dense: true,
    );
  }
}

class _PercentSlider extends StatelessWidget {
  const _PercentSlider({
    required this.label,
    required this.value,
    required this.min,
    required this.max,
    required this.onChanged,
  });

  final String label;
  final double value;
  final double min;
  final double max;
  final ValueChanged<double> onChanged;

  @override
  Widget build(BuildContext context) {
    return SettingsSliderRow(
      compact: true,
      label: label,
      value: value,
      min: min,
      max: max,
      divisions: ((max - min) * 100).round().clamp(1, 100),
      valueText: '${(value * 100).round()}%',
      onChanged: onChanged,
    );
  }
}

class _ValueSlider extends StatelessWidget {
  const _ValueSlider({
    required this.label,
    required this.value,
    required this.min,
    required this.max,
    required this.divisions,
    required this.onChanged,
    this.valueText,
  });

  final String label;
  final double value;
  final double min;
  final double max;
  final int divisions;
  final String? valueText;
  final ValueChanged<double> onChanged;

  @override
  Widget build(BuildContext context) {
    return SettingsSliderRow(
      compact: true,
      label: label,
      value: value,
      min: min,
      max: max,
      divisions: divisions,
      valueText: valueText ?? value.toStringAsFixed(2),
      onChanged: onChanged,
    );
  }
}

class _AvatarActionRow extends StatelessWidget {
  const _AvatarActionRow({
    required this.chooseLabel,
    required this.clearLabel,
    required this.clearEnabled,
    required this.onChoose,
    required this.onClear,
  });

  final String chooseLabel;
  final String clearLabel;
  final bool clearEnabled;
  final VoidCallback onChoose;
  final VoidCallback onClear;

  @override
  Widget build(BuildContext context) {
    return Padding(
      padding: const EdgeInsets.only(bottom: 6),
      child: Wrap(
        spacing: 6,
        runSpacing: 4,
        children: <Widget>[
          FilledButton.tonalIcon(
            style: SettingsControlStyles.sectionTextButton(),
            onPressed: onChoose,
            icon: const Icon(Icons.image_outlined, size: 16),
            label: Text(chooseLabel),
          ),
          OutlinedButton.icon(
            style: SettingsControlStyles.sectionTextButton(),
            onPressed: clearEnabled ? onClear : null,
            icon: const Icon(Icons.layers_clear_outlined, size: 16),
            label: Text(clearLabel),
          ),
        ],
      ),
    );
  }
}

String _fontFamilyPresetLabel(AppLocalizations l10n, _FontFamilyPreset preset) {
  return switch (preset) {
    _FontFamilyPreset.defaultFont => l10n.settingsAppearanceFontDefault,
    _FontFamilyPreset.serif => l10n.settingsAppearanceFontSerif,
    _FontFamilyPreset.monospace => l10n.settingsAppearanceFontMonospace,
  };
}
