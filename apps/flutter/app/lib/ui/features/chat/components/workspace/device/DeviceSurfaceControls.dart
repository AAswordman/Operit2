// ignore_for_file: file_names
part of 'WorkspaceDeviceSurfaceContent.dart';

/// Keeps the toolbar outside the picture so opening controls never shifts the target.
class _DeviceSurfaceControls extends StatelessWidget {
  /// Shares the current session and gesture choices with the anchored panel.
  const _DeviceSurfaceControls({
    required this.controller,
    required this.title,
    required this.owner,
    required this.fixed,
    required this.trackpad,
    required this.docked,
    required this.transformed,
    required this.keyboard,
    required this.keyboardVisible,
    required this.showKeyboard,
    required this.onAction,
  });

  final DeviceSurfaceController controller;
  final ValueListenable<String> title;
  final WorkspaceArtifactOwner? owner;
  final ValueNotifier<bool> fixed, trackpad;
  final bool docked, keyboardVisible;
  final bool Function() transformed;
  final DeviceSurfaceKeyboard keyboard;
  final VoidCallback showKeyboard;
  final ValueChanged<_DeviceSurfaceAction> onAction;

  /// Shows only commands available in the current viewing or control session.
  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: Listenable.merge([controller, keyboard]),
    builder: (context, _) {
      final theme = Theme.of(context);
      final scheme = theme.colorScheme;
      final satin = SettingsSatinPalette.of(theme);
      final l10n = context.l10n;
      final active = controller.controlling;
      final typing = keyboard.attached && keyboardVisible;
      final label = switch (controller) {
        _ when controller.connectingControl =>
          l10n.uiWorkspaceDeviceSurfaceContentBuilder2,
        _ when controller.releasingControl =>
          l10n.uiWorkspaceDeviceSurfaceContentBuilder3,
        _ when active => l10n.uiWorkspaceDeviceSurfaceContentBuilder4,
        _ when controller.controlError != null =>
          l10n.uiWorkspaceDeviceSurfaceContentBuilder5,
        _ => l10n.uiWorkspaceDeviceSurfaceContentBuilder6,
      };
      final enabled =
          !controller.switchingWindow &&
          !controller.releasingControl &&
          (active ||
              controller.connectingControl ||
              (controller.presenter != null && controller.error == null));
      return Material(
        color: scheme.surface,
        child: SafeArea(
          top: false,
          child: Padding(
            padding: const EdgeInsets.symmetric(horizontal: 10, vertical: 6),
            child: LayoutBuilder(
              builder: (context, bounds) {
                final wide = bounds.maxWidth >= 600;
                final compact = bounds.maxWidth < 310;
                final menuLabel = active
                    ? l10n.uiWorkspaceDeviceSurfaceContentTooltip
                    : l10n.uiWorkspaceDeviceSurfaceContentTooltip2;
                return Row(
                  spacing: 6,
                  children: [
                    if (wide) const Spacer(),
                    Flexible(
                      flex: wide ? 0 : 5,
                      fit: wide ? FlexFit.loose : FlexFit.tight,
                      child: Tooltip(
                        message: label,
                        child: FilledButton.icon(
                          style: FilledButton.styleFrom(
                            backgroundColor: active
                                ? satin.primaryFill
                                : scheme.primary,
                            foregroundColor: active
                                ? satin.primaryLabelColor
                                : scheme.onPrimary,
                            side: active
                                ? BorderSide(color: satin.primaryBorder)
                                : null,
                            padding: EdgeInsets.symmetric(
                              horizontal: wide ? 18 : 8,
                            ),
                            minimumSize: const Size(0, 44),
                            tapTargetSize: MaterialTapTargetSize.shrinkWrap,
                            shape: RoundedRectangleBorder(
                              borderRadius: BorderRadius.circular(13),
                            ),
                          ),
                          onPressed: enabled
                              ? () => onAction(_DeviceSurfaceAction.control)
                              : null,
                          icon: Icon(
                            active
                                ? Icons.stop_circle_outlined
                                : Icons.control_camera_rounded,
                            size: 19,
                          ),
                          label: Text(
                            label,
                            maxLines: 1,
                            overflow: TextOverflow.ellipsis,
                          ),
                        ),
                      ),
                    ),
                    if (active) ...[
                      _tool(
                        typing
                            ? Icons.keyboard_hide_outlined
                            : Icons.keyboard_outlined,
                        typing
                            ? l10n.noticeCollapse
                            : l10n.settingsDataInputTokens,
                        typing ? keyboard.close : showKeyboard,
                        compact: compact,
                        wide: wide,
                      ),
                      _tool(
                        Icons.keyboard_command_key_rounded,
                        l10n.uiWorkspaceDeviceSurfaceContentChild2,
                        () => onAction(_DeviceSurfaceAction.shortcuts),
                        compact: compact,
                        wide: wide,
                      ),
                    ] else ...[
                      _tool(
                        Icons.monitor_rounded,
                        l10n.uiWorkspaceDeviceSurfaceContentChild3,
                        controller.switchingWindow
                            ? null
                            : () => onAction(_DeviceSurfaceAction.screen),
                        compact: compact,
                        wide: wide,
                      ),
                      if (docked)
                        _tool(
                          Icons.open_in_full_rounded,
                          l10n.uiWorkspaceDeviceSurfaceContentChild7,
                          () => onAction(_DeviceSurfaceAction.openPage),
                          compact: true,
                        ),
                    ],
                    SizedBox(
                      height: 22,
                      child: VerticalDivider(
                        width: 8,
                        color: satin.trackBorder,
                      ),
                    ),
                    Builder(
                      builder: (anchor) => IconButton(
                        tooltip: menuLabel,
                        style: IconButton.styleFrom(
                          minimumSize: const Size.square(44),
                          tapTargetSize: MaterialTapTargetSize.shrinkWrap,
                          backgroundColor: satin.trackFill,
                          shape: RoundedRectangleBorder(
                            borderRadius: BorderRadius.circular(13),
                          ),
                        ),
                        onPressed: controller.switchingWindow
                            ? null
                            : () => _showPanel(anchor),
                        icon: const Icon(Icons.tune_rounded, size: 21),
                      ),
                    ),
                  ],
                );
              },
            ),
          ),
        ),
      );
    },
  );

  /// Keeps touch targets usable when a split workspace cannot fit all labels.
  Widget _tool(
    IconData icon,
    String label,
    VoidCallback? onPressed, {
    required bool compact,
    bool wide = false,
  }) {
    if (compact) {
      return IconButton(
        tooltip: label,
        onPressed: onPressed,
        icon: Icon(icon, size: 20),
        style: IconButton.styleFrom(
          minimumSize: const Size.square(44),
          tapTargetSize: MaterialTapTargetSize.shrinkWrap,
        ),
      );
    }
    return Flexible(
      flex: wide ? 0 : 4,
      fit: wide ? FlexFit.loose : FlexFit.tight,
      child: Tooltip(
        message: label,
        child: TextButton.icon(
          style: TextButton.styleFrom(
            padding: EdgeInsets.symmetric(horizontal: wide ? 14 : 6),
            minimumSize: const Size(0, 44),
            tapTargetSize: MaterialTapTargetSize.shrinkWrap,
          ),
          onPressed: onPressed,
          icon: Icon(icon, size: 19),
          label: Text(label, maxLines: 1, overflow: TextOverflow.ellipsis),
        ),
      ),
    );
  }

  /// Identifies the actual input target, including an explicitly locked window.
  Widget _target(BuildContext context) {
    final theme = Theme.of(context);
    final window = controller.windowId;
    return Row(
      children: [
        Container(
          width: 36,
          height: 36,
          decoration: BoxDecoration(
            color: SettingsSatinPalette.of(theme).primaryFill,
            borderRadius: BorderRadius.circular(11),
          ),
          child: Icon(
            window == null || window.startsWith('display:')
                ? Icons.devices_rounded
                : Icons.web_asset_rounded,
            size: 19,
            color: theme.colorScheme.primary,
          ),
        ),
        const SizedBox(width: 10),
        Expanded(
          child: Column(
            mainAxisSize: MainAxisSize.min,
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              Text(
                title.value,
                maxLines: 1,
                overflow: TextOverflow.ellipsis,
                style: theme.textTheme.titleSmall,
              ),
              Text(
                [
                  owner?.deviceName ?? context.l10n.workspaceThisDevice,
                  if (controller.presenter != null)
                    '${controller.sourceWidth} × ${controller.sourceHeight}',
                ].join('  ·  '),
                maxLines: 1,
                overflow: TextOverflow.ellipsis,
                style: theme.textTheme.bodySmall?.copyWith(
                  color: theme.colorScheme.onSurfaceVariant,
                ),
              ),
            ],
          ),
        ),
      ],
    );
  }

  /// Uses a modal barrier so tapping outside cannot press the remote desktop underneath.
  Future<void> _showPanel(BuildContext anchor) async {
    final button = anchor.findRenderObject()! as RenderBox;
    final overlay =
        Navigator.of(
              anchor,
              rootNavigator: true,
            ).overlay!.context.findRenderObject()!
            as RenderBox;
    final corner = button.localToGlobal(
      button.size.topRight(Offset.zero),
      ancestor: overlay,
    );
    keyboard.close();
    final motion = ThemeUiEngineScope.isMiuixOf(anchor)
        ? ThemeUiEngineScope.motionOf(anchor)
        : null;
    final action = await showGeneralDialog<_DeviceSurfaceAction>(
      context: anchor,
      barrierDismissible: true,
      barrierLabel: MaterialLocalizations.of(anchor).modalBarrierDismissLabel,
      barrierColor: Colors.black26,
      transitionDuration:
          motion?.dialogEnterDuration ?? const Duration(milliseconds: 160),
      pageBuilder: (context, animation, _) => LayoutBuilder(
        builder: (context, bounds) {
          final right = (bounds.maxWidth - corner.dx).clamp(
            10.0,
            (bounds.maxWidth - 340).clamp(10.0, double.infinity),
          );
          final bottom = (bounds.maxHeight - corner.dy + 12).clamp(
            10.0,
            (bounds.maxHeight - 220).clamp(10.0, double.infinity),
          );
          final progress = animation.drive(
            CurveTween(curve: motion?.dialogEnterCurve ?? Curves.easeOutCubic),
          );
          return Padding(
            padding: EdgeInsets.fromLTRB(10, 10, right, bottom),
            child: Align(
              alignment: Alignment.bottomRight,
              child: FadeTransition(
                opacity: progress,
                child: ScaleTransition(
                  scale: Tween(
                    begin: motion?.dialogEnterScale ?? .94,
                    end: 1.0,
                  ).animate(progress),
                  alignment: Alignment.bottomRight,
                  child: SafeArea(
                    child: SizedBox(
                      width: 330,
                      child: Material(
                        elevation: 12,
                        color: Theme.of(
                          context,
                        ).colorScheme.surfaceContainerLow,
                        shape: RoundedRectangleBorder(
                          borderRadius: BorderRadius.circular(20),
                          side: BorderSide(
                            color: SettingsSatinPalette.of(
                              Theme.of(context),
                            ).trackBorder,
                          ),
                        ),
                        clipBehavior: Clip.antiAlias,
                        child: ListenableBuilder(
                          listenable: Listenable.merge([
                            controller,
                            fixed,
                            trackpad,
                          ]),
                          builder: (context, _) => _panel(context),
                        ),
                      ),
                    ),
                  ),
                ),
              ),
            ),
          );
        },
      ),
    );
    if (anchor.mounted && action != null) onAction(action);
  }

  /// Lets users adjust both touch settings together before returning to the picture.
  Widget _panel(BuildContext context) {
    final l10n = context.l10n;
    final theme = Theme.of(context);
    final window = controller.windowId;
    final hint = !controller.controlling
        ? (fixed.value
              ? l10n.deviceSurfacePinnedHint
              : l10n.deviceSurfaceViewHint)
        : trackpad.value
        ? l10n.deviceSurfaceTrackpadHint
        : fixed.value
        ? l10n.deviceSurfaceDirectHint
        : l10n.deviceSurfacePanHint;

    /// Resolves navigation through the viewer after closing the modal barrier.
    Widget row(
      IconData icon,
      String name,
      _DeviceSurfaceAction action,
    ) => ListTile(
      minTileHeight: 44,
      minLeadingWidth: 20,
      horizontalTitleGap: 12,
      contentPadding: const EdgeInsets.symmetric(horizontal: 10),
      shape: RoundedRectangleBorder(borderRadius: BorderRadius.circular(10)),
      leading: Icon(icon, size: 19, color: theme.colorScheme.onSurfaceVariant),
      title: Text(name, style: theme.textTheme.bodyMedium),
      trailing: Icon(
        Icons.chevron_right_rounded,
        size: 18,
        color: theme.colorScheme.outline,
      ),
      onTap: () => Navigator.pop(context, action),
    );

    return SingleChildScrollView(
      padding: const EdgeInsets.fromLTRB(14, 14, 14, 10),
      child: Column(
        mainAxisSize: MainAxisSize.min,
        children: [
          Row(
            children: [
              Expanded(child: _target(context)),
              SatinModalIconButton(
                icon: Icons.close_rounded,
                tooltip: l10n.close,
                size: 34,
                onPressed: () => Navigator.pop(context),
              ),
            ],
          ),
          const SizedBox(height: 14),
          if (controller.controlling) ...[
            SatinSegmentedControl<bool>(
              value: trackpad.value,
              items: [
                (
                  value: false,
                  icon: Icons.touch_app_outlined,
                  label: l10n.uiWorkspaceDeviceSurfaceContentChild8,
                ),
                (
                  value: true,
                  icon: Icons.mouse_outlined,
                  label: l10n.uiWorkspaceDeviceSurfaceContentChild9,
                ),
              ],
              onChanged: (value) => trackpad.value = value,
            ),
            const SizedBox(height: 8),
          ],
          SatinSwitchTile(
            icon: Icons.push_pin_outlined,
            title: l10n.uiWorkspaceDeviceSurfaceFixed,
            subtitle: hint,
            value: fixed.value,
            onChanged: (value) => fixed.value = value,
          ),
          const SizedBox(height: 6),
          if (transformed())
            row(
              Icons.fit_screen_rounded,
              l10n.attachmentResetZoom,
              _DeviceSurfaceAction.resetZoom,
            ),
          row(
            Icons.desktop_windows_outlined,
            l10n.uiWorkspaceDeviceSurfaceContentChild3,
            _DeviceSurfaceAction.screen,
          ),
          row(
            Icons.web_asset_rounded,
            window == null || window.startsWith('display:')
                ? l10n.uiWorkspaceDeviceSurfaceContentChild4
                : l10n.uiWorkspaceDeviceSurfaceContentChild5,
            _DeviceSurfaceAction.lockWindow,
          ),
          if (window != null)
            row(
              Icons.home_outlined,
              l10n.uiWorkspaceDeviceSurfaceContentChild6,
              _DeviceSurfaceAction.desktop,
            ),
          Divider(
            height: 12,
            color: SettingsSatinPalette.of(theme).trackBorder,
          ),
          row(
            Icons.speed_rounded,
            l10n.uiWorkspaceDeviceSurfaceContentTitle,
            _DeviceSurfaceAction.settings,
          ),
          if (docked)
            row(
              Icons.open_in_full_rounded,
              l10n.uiWorkspaceDeviceSurfaceContentChild7,
              _DeviceSurfaceAction.openPage,
            ),
        ],
      ),
    );
  }
}
