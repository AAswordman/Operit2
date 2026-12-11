// ignore_for_file: file_names

import 'dart:ui' as ui;

import 'package:flutter/material.dart';
import 'package:operit_ui/operit_ui.dart' show OperitFontWeight;
import 'package:flutter/services.dart';

import '../../../../core/bridge/ProxyCoreRuntimeBridge.dart';
import '../../../../core/proxy/generated/CoreProxyClients.g.dart';
import '../../../../core/proxy/generated/CoreProxyModels.g.dart' as core_proxy;
import '../../../../l10n/generated/app_localizations.dart';
import '../../../common/components/M3LoadingIndicator.dart';
import '../../../common/components/OperitDialog.dart';
import '../../../theme/OperitGlassSurface.dart';
import '../components/SettingsControlStyles.dart';
import '../components/SettingsSatinControls.dart';

class ToolSettingsPanel extends StatefulWidget {
  const ToolSettingsPanel({super.key, GeneratedCoreProxyClients? clients})
    : clients =
          clients ?? const GeneratedCoreProxyClients(ProxyCoreRuntimeBridge());

  final GeneratedCoreProxyClients clients;

  @override
  State<ToolSettingsPanel> createState() => _ToolSettingsPanelState();
}

class _ToolSettingsPanelState extends State<ToolSettingsPanel>
    with WidgetsBindingObserver {
  Future<_ToolSettingsData>? _future;
  String? _requestingRequirement;
  core_proxy.AiPermissionMode? _permissionMode;
  int _permissionRevision = 0;
  bool _savingPermissionMode = false;

  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addObserver(this);
    _future = _load();
  }

  @override
  void dispose() {
    WidgetsBinding.instance.removeObserver(this);
    super.dispose();
  }

  @override
  void didChangeAppLifecycleState(AppLifecycleState state) {
    if (state == AppLifecycleState.resumed) {
      _reload();
    }
  }

  /// Refreshes settings without replacing a newer local permission choice.
  Future<_ToolSettingsData> _load() async {
    final permissionRevision = ++_permissionRevision;
    final host = await widget.clients.servicesRuntimeHostInfoService
        .runtimeHostDescriptor();
    final permissionMode = await widget.clients.permissionsToolPermissionSystem
        .getAiPermissionMode();
    final data = _ToolSettingsData(
      host: host,
      hostRequirements: await _HostAuthorizationBridge.requirements(host),
      mcpStartupTimeoutSeconds: await widget.clients.preferencesApiPreferences
          .getMcpStartupTimeoutSeconds(),
      toolPkgPreHookTimeoutSeconds: await widget
          .clients
          .preferencesApiPreferences
          .getToolPkgPreHookTimeoutSeconds(),
    );
    if (mounted &&
        permissionRevision == _permissionRevision &&
        !_savingPermissionMode) {
      _permissionMode = permissionMode;
    }
    return data;
  }

  /// Reloads the page while keeping its currently displayed settings.
  void _reload() {
    setState(() {
      _future = _load();
    });
  }

  /// Saves choices in order while keeping the latest selection visible.
  Future<void> _setPermissionMode(_PermissionMode mode) async {
    ++_permissionRevision;
    setState(() => _permissionMode = mode.permissionMode);
    if (_savingPermissionMode) return;
    _savingPermissionMode = true;
    try {
      while (true) {
        final selected = _permissionMode!;
        await widget.clients.permissionsToolPermissionSystem.saveAiPermissionMode(
          mode: selected,
        );
        if (selected == _permissionMode) break;
      }
    } finally {
      if (mounted) {
        _savingPermissionMode = false;
        _reload();
      }
    }
  }

  Future<void> _requestHostAuthorization(_HostRequirement requirement) async {
    if (_requestingRequirement != null) return;
    final l10n = AppLocalizations.of(context)!;
    setState(() => _requestingRequirement = requirement.id);
    try {
      final data = await _future!;
      await _HostAuthorizationBridge.request(data.host.id, requirement.id);
    } catch (error) {
      if (mounted) {
        final message = error is PlatformException
            ? error.message ?? error.code
            : error.toString();
        ScaffoldMessenger.of(context)
          ..hideCurrentSnackBar()
          ..showSnackBar(
            SnackBar(
              content: Text(l10n.settingsToolsAuthorizationFailed(message)),
            ),
          );
      }
    } finally {
      if (mounted) {
        _requestingRequirement = null;
        _reload();
      }
    }
  }

  Future<void> _editMcpStartupTimeout(_ToolSettingsData data) async {
    final l10n = AppLocalizations.of(context)!;
    final seconds = await _NumberInputDialog.show(
      context: context,
      title: l10n.settingsToolsMcpStartupTimeout,
      label: l10n.settingsToolsMcpStartupTimeoutSeconds,
      initialValue: data.mcpStartupTimeoutSeconds,
    );
    if (seconds == null) {
      return;
    }
    await widget.clients.preferencesApiPreferences.saveMcpStartupTimeoutSeconds(
      seconds: seconds,
    );
    _reload();
  }

  /// Edits the total deadline shared by one ToolPkg pre-hook chain.
  Future<void> _editToolPkgPreHookTimeout(_ToolSettingsData data) async {
    final l10n = AppLocalizations.of(context)!;
    final seconds = await _NumberInputDialog.show(
      context: context,
      title: l10n.settingsToolsToolPkgPreHookTimeout,
      label: l10n.settingsToolsToolPkgPreHookTimeoutSeconds,
      initialValue: data.toolPkgPreHookTimeoutSeconds,
    );
    if (seconds == null) {
      return;
    }
    await widget.clients.preferencesApiPreferences
        .saveToolPkgPreHookTimeoutSeconds(seconds: seconds);
    _reload();
  }

  @override
  Widget build(BuildContext context) {
    final l10n = AppLocalizations.of(context)!;
    return FutureBuilder<_ToolSettingsData>(
      future: _future,
      builder: (context, snapshot) {
        if (snapshot.hasError) {
          Error.throwWithStackTrace(snapshot.error!, snapshot.stackTrace!);
        }
        final data = snapshot.data;
        if (data == null) {
          return const M3LoadingPane();
        }
        final activePermissionMode = _permissionMode!;
        final activeSummary = _modeFor(activePermissionMode, l10n);

        return LayoutBuilder(
          builder: (context, constraints) {
            final isWide = constraints.maxWidth >= 760;

            final modeCard = SatinSectionCard(
              icon: Icons.shield_outlined,
              title: l10n.settingsToolsPermissionMode,
              action: _ModeHeaderTag(
                label: activeSummary.label,
                mode: activePermissionMode,
              ),
              margin: isWide
                  ? EdgeInsets.zero
                  : const EdgeInsets.only(bottom: 10),
              children: <Widget>[
                _PermissionModeSelector(
                  selectedMode: activePermissionMode,
                  onSelected: _setPermissionMode,
                ),
                const SizedBox(height: 10),
                _PermissionModeInsightTile(
                  mode: activePermissionMode,
                  description: activeSummary.description,
                ),
              ],
            );

            final authorizationCard = SatinSectionCard(
              icon: Icons.admin_panel_settings_outlined,
              title: l10n.onboardingPermissions,
              margin: isWide
                  ? EdgeInsets.zero
                  : const EdgeInsets.only(bottom: 10),
              children: <Widget>[
                _HostAuthorizationList(
                  requirements: data.hostRequirements,
                  onRequest: _requestHostAuthorization,
                  requesting: _requestingRequirement != null,
                ),
              ],
            );

            final advancedCard = _SatinCollapsibleSectionCard(
              icon: Icons.tune_rounded,
              title: l10n.settingsToolsAdvanced,
              initiallyExpanded: false,
              summaryChip:
                  '${data.host.displayName} · ${data.host.platform.value}',
              children: <Widget>[
                if (isWide)
                  Row(
                    crossAxisAlignment: CrossAxisAlignment.start,
                    children: <Widget>[
                      Expanded(
                        child: _TimeoutSettingTile(
                          title: l10n.settingsToolsMcpStartupTimeout,
                          subtitle: l10n.settingsToolsMcpDescription(
                            data.mcpStartupTimeoutSeconds,
                          ),
                          seconds: data.mcpStartupTimeoutSeconds,
                          editTooltip: l10n.edit,
                          onTap: () => _editMcpStartupTimeout(data),
                        ),
                      ),
                      const SizedBox(width: 10),
                      Expanded(
                        child: _TimeoutSettingTile(
                          title: l10n.settingsToolsToolPkgPreHookTimeout,
                          subtitle: l10n.settingsToolsToolPkgPreHookDescription(
                            data.toolPkgPreHookTimeoutSeconds,
                          ),
                          seconds: data.toolPkgPreHookTimeoutSeconds,
                          editTooltip: l10n.edit,
                          onTap: () => _editToolPkgPreHookTimeout(data),
                        ),
                      ),
                    ],
                  )
                else ...<Widget>[
                  _TimeoutSettingTile(
                    title: l10n.settingsToolsMcpStartupTimeout,
                    subtitle: l10n.settingsToolsMcpDescription(
                      data.mcpStartupTimeoutSeconds,
                    ),
                    seconds: data.mcpStartupTimeoutSeconds,
                    editTooltip: l10n.edit,
                    onTap: () => _editMcpStartupTimeout(data),
                  ),
                  const SizedBox(height: 8),
                  _TimeoutSettingTile(
                    title: l10n.settingsToolsToolPkgPreHookTimeout,
                    subtitle: l10n.settingsToolsToolPkgPreHookDescription(
                      data.toolPkgPreHookTimeoutSeconds,
                    ),
                    seconds: data.toolPkgPreHookTimeoutSeconds,
                    editTooltip: l10n.edit,
                    onTap: () => _editToolPkgPreHookTimeout(data),
                  ),
                ],
                const SizedBox(height: 12),
                if (isWide)
                  Row(
                    crossAxisAlignment: CrossAxisAlignment.start,
                    children: <Widget>[
                      Expanded(
                        flex: 6,
                        child: _PermissionChain(
                          data: data,
                          activeMode: activePermissionMode,
                        ),
                      ),
                      const SizedBox(width: 10),
                      Expanded(
                        flex: 5,
                        child: _AdvancedHostSummary(host: data.host),
                      ),
                    ],
                  )
                else ...<Widget>[
                  _PermissionChain(
                    data: data,
                    activeMode: activePermissionMode,
                  ),
                  const SizedBox(height: 10),
                  _AdvancedHostSummary(host: data.host),
                ],
              ],
            );

            return ListView(
              padding: const EdgeInsets.fromLTRB(16, 12, 16, 20),
              children: <Widget>[
                if (isWide) ...<Widget>[
                  Row(
                    crossAxisAlignment: CrossAxisAlignment.start,
                    children: <Widget>[
                      Expanded(flex: 6, child: modeCard),
                      const SizedBox(width: 10),
                      Expanded(flex: 5, child: authorizationCard),
                    ],
                  ),
                  const SizedBox(height: 10),
                ] else ...<Widget>[modeCard, authorizationCard],
                advancedCard,
              ],
            );
          },
        );
      },
    );
  }
}

class _ToolSettingsData {
  const _ToolSettingsData({
    required this.host,
    required this.hostRequirements,
    required this.mcpStartupTimeoutSeconds,
    required this.toolPkgPreHookTimeoutSeconds,
  });

  final core_proxy.RuntimeHostDescriptor host;
  final List<_HostRequirement> hostRequirements;
  final int mcpStartupTimeoutSeconds;
  final int toolPkgPreHookTimeoutSeconds;
}

enum _PermissionMode {
  readOnly(core_proxy.AiPermissionMode.readOnly),
  workspaceWrite(core_proxy.AiPermissionMode.workspaceWrite),
  full(core_proxy.AiPermissionMode.full);

  const _PermissionMode(this.permissionMode);

  final core_proxy.AiPermissionMode permissionMode;

  String label(AppLocalizations l10n) {
    return switch (this) {
      _PermissionMode.readOnly => l10n.settingsToolsReadOnly,
      _PermissionMode.workspaceWrite => l10n.settingsToolsReadWrite,
      _PermissionMode.full => l10n.settingsToolsFullAccess,
    };
  }

  IconData get icon {
    return switch (this) {
      _PermissionMode.readOnly => Icons.visibility_outlined,
      _PermissionMode.workspaceWrite => Icons.edit_note_rounded,
      _PermissionMode.full => Icons.verified_user_outlined,
    };
  }
}

class _ModeHeaderTag extends StatelessWidget {
  const _ModeHeaderTag({required this.label, required this.mode});

  final String label;
  final core_proxy.AiPermissionMode mode;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    final isDark = theme.brightness == Brightness.dark;
    final accent = _modeAccent(mode, scheme);
    return DecoratedBox(
      decoration: BoxDecoration(
        color: accent.withValues(alpha: isDark ? 0.14 : 0.10),
        borderRadius: BorderRadius.circular(8),
        border: Border.all(
          color: accent.withValues(alpha: isDark ? 0.36 : 0.28),
          width: 0.75,
        ),
      ),
      child: Padding(
        padding: const EdgeInsets.symmetric(horizontal: 8, vertical: 3),
        child: Text(
          label,
          style: TextStyle(
            fontSize: 11.5,
            fontWeight: OperitFontWeight.medium,
            color: accent,
          ),
        ),
      ),
    );
  }
}

Color _modeAccent(core_proxy.AiPermissionMode mode, ColorScheme scheme) {
  return switch (mode) {
    core_proxy.AiPermissionMode.readOnly => scheme.secondary,
    core_proxy.AiPermissionMode.workspaceWrite => scheme.primary,
    core_proxy.AiPermissionMode.full => scheme.tertiary,
  };
}

class _PermissionModeSelector extends StatelessWidget {
  const _PermissionModeSelector({
    required this.selectedMode,
    required this.onSelected,
  });

  final core_proxy.AiPermissionMode selectedMode;
  final ValueChanged<_PermissionMode> onSelected;

  @override
  Widget build(BuildContext context) {
    final l10n = AppLocalizations.of(context)!;
    final selectedEnum = _PermissionMode.values.firstWhere(
      (mode) => mode.permissionMode == selectedMode,
      orElse: () => _PermissionMode.workspaceWrite,
    );
    return SatinSegmentedControl<_PermissionMode>(
      value: selectedEnum,
      items: <({_PermissionMode value, IconData? icon, String label})>[
        for (final mode in _PermissionMode.values)
          (value: mode, icon: mode.icon, label: mode.label(l10n)),
      ],
      onChanged: onSelected,
    );
  }
}

class _PermissionModeInsightTile extends StatelessWidget {
  const _PermissionModeInsightTile({
    required this.mode,
    required this.description,
  });

  final core_proxy.AiPermissionMode mode;
  final String description;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    final isDark = theme.brightness == Brightness.dark;
    final satin = SettingsSatinPalette.of(theme);
    final accent = _modeAccent(mode, scheme);

    return DecoratedBox(
      decoration: BoxDecoration(
        color: satin.trackFill.withValues(alpha: isDark ? 0.60 : 0.78),
        borderRadius: BorderRadius.circular(11),
        border: Border.all(
          color: satin.trackBorder.withValues(alpha: 0.46),
          width: 0.8,
        ),
      ),
      child: Padding(
        padding: const EdgeInsets.fromLTRB(12, 10, 12, 10),
        child: Row(
          children: <Widget>[
            AnimatedContainer(
              duration: const Duration(milliseconds: 200),
              curve: Curves.easeOutCubic,
              width: 32,
              height: 32,
              decoration: BoxDecoration(
                borderRadius: BorderRadius.circular(9),
                color: accent.withValues(alpha: isDark ? 0.16 : 0.12),
              ),
              child: CustomPaint(
                painter: _PermissionModeGlyphPainter(mode: mode, color: accent),
              ),
            ),
            const SizedBox(width: 11),
            Expanded(
              child: AnimatedSwitcher(
                duration: const Duration(milliseconds: 180),
                // Let the switcher key each transition independently when a mode repeats.
                transitionBuilder: (child, animation) =>
                    FadeTransition(opacity: animation, child: child),
                layoutBuilder: (currentChild, previousChildren) => Stack(
                  alignment: AlignmentDirectional.centerStart,
                  children: <Widget>[
                    ...previousChildren,
                    if (currentChild != null) currentChild,
                  ],
                ),
                child: Text(
                  description,
                  key: ValueKey<core_proxy.AiPermissionMode>(mode),
                  style: TextStyle(
                    fontSize: 12.5,
                    height: 1.4,
                    color: scheme.onSurface.withValues(alpha: 0.86),
                  ),
                ),
              ),
            ),
          ],
        ),
      ),
    );
  }
}

class _PermissionModeGlyphPainter extends CustomPainter {
  const _PermissionModeGlyphPainter({required this.mode, required this.color});

  final core_proxy.AiPermissionMode mode;
  final Color color;

  @override
  void paint(Canvas canvas, Size size) {
    final stroke = Paint()
      ..color = color
      ..style = PaintingStyle.stroke
      ..strokeWidth = 1.45
      ..strokeCap = StrokeCap.round
      ..strokeJoin = StrokeJoin.round;

    final shield = Path()
      ..moveTo(size.width * 0.50, size.height * 0.24)
      ..lineTo(size.width * 0.72, size.height * 0.33)
      ..lineTo(size.width * 0.72, size.height * 0.52)
      ..quadraticBezierTo(
        size.width * 0.72,
        size.height * 0.68,
        size.width * 0.50,
        size.height * 0.76,
      )
      ..quadraticBezierTo(
        size.width * 0.28,
        size.height * 0.68,
        size.width * 0.28,
        size.height * 0.52,
      )
      ..lineTo(size.width * 0.28, size.height * 0.33)
      ..close();
    canvas.drawPath(shield, stroke);

    switch (mode) {
      case core_proxy.AiPermissionMode.readOnly:
        canvas.drawCircle(
          Offset(size.width * 0.50, size.height * 0.49),
          3.1,
          stroke,
        );
      case core_proxy.AiPermissionMode.workspaceWrite:
        canvas.drawLine(
          Offset(size.width * 0.41, size.height * 0.56),
          Offset(size.width * 0.59, size.height * 0.41),
          stroke,
        );
        canvas.drawCircle(
          Offset(size.width * 0.41, size.height * 0.56),
          1.2,
          Paint()..color = color,
        );
      case core_proxy.AiPermissionMode.full:
        final check = Path()
          ..moveTo(size.width * 0.39, size.height * 0.50)
          ..lineTo(size.width * 0.47, size.height * 0.58)
          ..lineTo(size.width * 0.62, size.height * 0.42);
        canvas.drawPath(check, stroke);
    }
  }

  @override
  bool shouldRepaint(_PermissionModeGlyphPainter oldDelegate) =>
      oldDelegate.mode != mode || oldDelegate.color != color;
}

class _HostAuthorizationList extends StatelessWidget {
  const _HostAuthorizationList({
    required this.requirements,
    required this.onRequest,
    required this.requesting,
  });

  final List<_HostRequirement> requirements;
  final ValueChanged<_HostRequirement> onRequest;
  final bool requesting;

  @override
  Widget build(BuildContext context) {
    final l10n = AppLocalizations.of(context)!;
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    final satin = SettingsSatinPalette.of(theme);

    if (requirements.isEmpty) {
      return DecoratedBox(
        decoration: BoxDecoration(
          color: satin.trackFill.withValues(alpha: 0.65),
          borderRadius: BorderRadius.circular(11),
          border: Border.all(
            color: satin.trackBorder.withValues(alpha: 0.46),
            width: 0.8,
          ),
        ),
        child: Padding(
          padding: const EdgeInsets.fromLTRB(12, 11, 12, 11),
          child: Row(
            children: <Widget>[
              Container(
                width: 32,
                height: 32,
                decoration: BoxDecoration(
                  borderRadius: BorderRadius.circular(9),
                  color: scheme.primary.withValues(alpha: 0.12),
                ),
                child: Icon(
                  Icons.check_rounded,
                  size: 16,
                  color: scheme.primary,
                ),
              ),
              const SizedBox(width: 11),
              Expanded(
                child: Text(
                  l10n.onboardingNoPermissions,
                  style: TextStyle(
                    fontSize: 12.5,
                    color: scheme.onSurfaceVariant,
                  ),
                ),
              ),
            ],
          ),
        ),
      );
    }
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: <Widget>[
        for (final (index, requirement) in requirements.indexed) ...<Widget>[
          if (index > 0) const SizedBox(height: 8),
          _HostAuthorizationTile(
            requirement: requirement,
            onRequest: () => onRequest(requirement),
            requesting: requesting,
          ),
        ],
      ],
    );
  }
}

class _HostAuthorizationTile extends StatelessWidget {
  const _HostAuthorizationTile({
    required this.requirement,
    required this.onRequest,
    required this.requesting,
  });

  final _HostRequirement requirement;
  final VoidCallback onRequest;
  final bool requesting;

  @override
  Widget build(BuildContext context) {
    final l10n = AppLocalizations.of(context)!;
    final theme = Theme.of(context);
    final colorScheme = theme.colorScheme;
    final isDark = theme.brightness == Brightness.dark;
    final satin = SettingsSatinPalette.of(theme);
    final statusColor = _statusColor(requirement.status, colorScheme);
    final isSatisfied = requirement.status == 'Satisfied';

    return DecoratedBox(
      decoration: BoxDecoration(
        color: satin.trackFill.withValues(alpha: isDark ? 0.62 : 0.78),
        borderRadius: BorderRadius.circular(11),
        border: Border.all(
          color: !isSatisfied
              ? statusColor.withValues(alpha: isDark ? 0.34 : 0.28)
              : satin.trackBorder.withValues(alpha: 0.48),
          width: 0.8,
        ),
      ),
      child: Padding(
        padding: const EdgeInsets.fromLTRB(12, 10, 12, 10),
        child: Row(
          children: <Widget>[
            Container(
              width: 32,
              height: 32,
              decoration: BoxDecoration(
                borderRadius: BorderRadius.circular(9),
                color: statusColor.withValues(alpha: isDark ? 0.15 : 0.11),
              ),
              child: Icon(
                _statusIcon(requirement.status),
                size: 16.5,
                color: statusColor,
              ),
            ),
            const SizedBox(width: 11),
            Expanded(
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.start,
                children: <Widget>[
                  Wrap(
                    spacing: 6,
                    runSpacing: 4,
                    crossAxisAlignment: WrapCrossAlignment.center,
                    children: <Widget>[
                      Text(
                        requirement.title,
                        style: TextStyle(
                          fontSize: 13,
                          fontWeight: OperitFontWeight.medium,
                          color: colorScheme.onSurface,
                        ),
                      ),
                      if (!requirement.isRequired)
                        DecoratedBox(
                          decoration: BoxDecoration(
                            color: colorScheme.onSurface.withValues(
                              alpha: isDark ? 0.07 : 0.06,
                            ),
                            borderRadius: BorderRadius.circular(6),
                          ),
                          child: Padding(
                            padding: const EdgeInsets.symmetric(
                              horizontal: 6,
                              vertical: 1.5,
                            ),
                            child: Text(
                              l10n.onboardingOptional,
                              style: TextStyle(
                                fontSize: 10.5,
                                fontWeight: OperitFontWeight.medium,
                                color: colorScheme.onSurfaceVariant,
                              ),
                            ),
                          ),
                        ),
                      if (!isSatisfied)
                        DecoratedBox(
                          decoration: BoxDecoration(
                            color: statusColor.withValues(
                              alpha: isDark ? 0.16 : 0.10,
                            ),
                            borderRadius: BorderRadius.circular(6),
                          ),
                          child: Padding(
                            padding: const EdgeInsets.symmetric(
                              horizontal: 6,
                              vertical: 1.5,
                            ),
                            child: Text(
                              _statusLabel(requirement.status, l10n),
                              style: TextStyle(
                                fontSize: 10.5,
                                fontWeight: OperitFontWeight.medium,
                                color: statusColor,
                              ),
                            ),
                          ),
                        ),
                    ],
                  ),
                  const SizedBox(height: 3),
                  Text(
                    requirement.description,
                    style: TextStyle(
                      fontSize: 11.5,
                      height: 1.38,
                      color: colorScheme.onSurfaceVariant.withValues(
                        alpha: 0.84,
                      ),
                    ),
                  ),
                ],
              ),
            ),
            const SizedBox(width: 10),
            FilledButton.tonal(
              style: FilledButton.styleFrom(
                minimumSize: const Size(0, 32),
                padding: const EdgeInsets.symmetric(
                  horizontal: 12,
                  vertical: 6,
                ),
                shape: RoundedRectangleBorder(
                  borderRadius: BorderRadius.circular(9),
                ),
                backgroundColor: requirement.canRequest && !isSatisfied
                    ? colorScheme.primary.withValues(
                        alpha: isDark ? 0.22 : 0.14,
                      )
                    : colorScheme.onSurface.withValues(
                        alpha: isDark ? 0.07 : 0.06,
                      ),
                foregroundColor: requirement.canRequest && !isSatisfied
                    ? colorScheme.primary
                    : colorScheme.onSurfaceVariant,
                disabledBackgroundColor: colorScheme.onSurface.withValues(
                  alpha: isDark ? 0.06 : 0.05,
                ),
                disabledForegroundColor: isSatisfied
                    ? colorScheme.primary.withValues(alpha: 0.80)
                    : colorScheme.onSurfaceVariant.withValues(alpha: 0.55),
                textStyle: const TextStyle(
                  fontSize: 12,
                  fontWeight: OperitFontWeight.medium,
                ),
              ),
              onPressed: requirement.canRequest && !requesting
                  ? onRequest
                  : null,
              child: Text(_actionLabel(requirement, l10n)),
            ),
          ],
        ),
      ),
    );
  }
}

class _TimeoutSettingTile extends StatefulWidget {
  const _TimeoutSettingTile({
    required this.title,
    required this.subtitle,
    required this.seconds,
    required this.editTooltip,
    required this.onTap,
  });

  final String title;
  final String subtitle;
  final int seconds;
  final String editTooltip;
  final VoidCallback onTap;

  @override
  State<_TimeoutSettingTile> createState() => _TimeoutSettingTileState();
}

class _TimeoutSettingTileState extends State<_TimeoutSettingTile> {
  bool _hovered = false;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    final isDark = theme.brightness == Brightness.dark;
    final satin = SettingsSatinPalette.of(theme);

    return Tooltip(
      message: widget.editTooltip,
      child: MouseRegion(
        cursor: SystemMouseCursors.click,
        onEnter: (_) {
          if (!_hovered) setState(() => _hovered = true);
        },
        onExit: (_) {
          if (_hovered) setState(() => _hovered = false);
        },
        child: AnimatedContainer(
          duration: const Duration(milliseconds: 160),
          curve: Curves.easeOutCubic,
          decoration: BoxDecoration(
            color: _hovered
                ? Color.alphaBlend(
                    scheme.primary.withValues(alpha: isDark ? 0.06 : 0.04),
                    satin.trackFill.withValues(alpha: isDark ? 0.68 : 0.84),
                  )
                : satin.trackFill.withValues(alpha: isDark ? 0.58 : 0.74),
            borderRadius: BorderRadius.circular(11),
            border: Border.all(
              color: _hovered
                  ? scheme.primary.withValues(alpha: isDark ? 0.36 : 0.28)
                  : satin.trackBorder.withValues(alpha: 0.48),
              width: 0.8,
            ),
          ),
          child: Material(
            color: Colors.transparent,
            child: InkWell(
              borderRadius: BorderRadius.circular(11),
              onTap: widget.onTap,
              child: Padding(
                padding: const EdgeInsets.fromLTRB(12, 10, 11, 10),
                child: Row(
                  children: <Widget>[
                    Container(
                      width: 32,
                      height: 32,
                      decoration: BoxDecoration(
                        borderRadius: BorderRadius.circular(9),
                        color: scheme.primary.withValues(
                          alpha: isDark ? 0.14 : 0.10,
                        ),
                      ),
                      child: CustomPaint(
                        painter: _TimerDialGlyphPainter(color: scheme.primary),
                      ),
                    ),
                    const SizedBox(width: 11),
                    Expanded(
                      child: Column(
                        crossAxisAlignment: CrossAxisAlignment.start,
                        mainAxisSize: MainAxisSize.min,
                        children: <Widget>[
                          Text(
                            widget.title,
                            maxLines: 1,
                            overflow: TextOverflow.ellipsis,
                            style: TextStyle(
                              fontSize: 13,
                              fontWeight: OperitFontWeight.medium,
                              color: scheme.onSurface,
                            ),
                          ),
                          const SizedBox(height: 2),
                          Text(
                            widget.subtitle,
                            maxLines: 2,
                            overflow: TextOverflow.ellipsis,
                            style: TextStyle(
                              fontSize: 11.5,
                              color: scheme.onSurfaceVariant.withValues(
                                alpha: 0.80,
                              ),
                            ),
                          ),
                        ],
                      ),
                    ),
                    const SizedBox(width: 10),
                    AnimatedContainer(
                      duration: const Duration(milliseconds: 160),
                      decoration: BoxDecoration(
                        color: _hovered
                            ? scheme.primary.withValues(
                                alpha: isDark ? 0.16 : 0.11,
                              )
                            : scheme.surface.withValues(
                                alpha: isDark ? 0.48 : 0.78,
                              ),
                        borderRadius: BorderRadius.circular(8),
                        border: Border.all(
                          color: _hovered
                              ? scheme.primary.withValues(
                                  alpha: isDark ? 0.42 : 0.34,
                                )
                              : satin.trackBorder.withValues(alpha: 0.45),
                          width: 0.75,
                        ),
                      ),
                      child: Padding(
                        padding: const EdgeInsets.symmetric(
                          horizontal: 8.5,
                          vertical: 4.5,
                        ),
                        child: Row(
                          mainAxisSize: MainAxisSize.min,
                          children: <Widget>[
                            Text(
                              '${widget.seconds}s',
                              style: TextStyle(
                                fontSize: 12,
                                fontWeight: OperitFontWeight.medium,
                                fontFeatures: const <ui.FontFeature>[
                                  ui.FontFeature.tabularFigures(),
                                ],
                                color: _hovered
                                    ? scheme.primary
                                    : scheme.onSurface,
                              ),
                            ),
                            const SizedBox(width: 4),
                            Icon(
                              Icons.edit_outlined,
                              size: 12,
                              color: _hovered
                                  ? scheme.primary
                                  : scheme.onSurfaceVariant.withValues(
                                      alpha: 0.72,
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
      ),
    );
  }
}

class _TimerDialGlyphPainter extends CustomPainter {
  const _TimerDialGlyphPainter({required this.color});

  final Color color;

  @override
  void paint(Canvas canvas, Size size) {
    final stroke = Paint()
      ..color = color
      ..style = PaintingStyle.stroke
      ..strokeWidth = 1.45
      ..strokeCap = StrokeCap.round
      ..strokeJoin = StrokeJoin.round;

    final center = Offset(size.width / 2, size.height * 0.53);
    canvas.drawCircle(center, 7.2, stroke);
    canvas.drawLine(
      Offset(size.width * 0.43, size.height * 0.24),
      Offset(size.width * 0.57, size.height * 0.24),
      stroke,
    );
    canvas.drawLine(center, Offset(center.dx + 3.2, center.dy - 2.6), stroke);
  }

  @override
  bool shouldRepaint(_TimerDialGlyphPainter oldDelegate) =>
      oldDelegate.color != color;
}

class _HostRequirement {
  const _HostRequirement({
    required this.id,
    required this.title,
    required this.description,
    required this.isRequired,
    required this.status,
    required this.action,
  });

  /// Creates a display requirement from the generated runtime host descriptor.
  factory _HostRequirement.fromHostRequirement(
    core_proxy.HostOnboardingRequirement requirement,
  ) {
    return _HostRequirement(
      id: requirement.id,
      title: requirement.title,
      description: requirement.description,
      isRequired: requirement.isRequired,
      status: requirement.status.value,
      action: requirement.action.value,
    );
  }

  final String id;
  final String title;
  final String description;
  final bool isRequired;
  final String status;
  final String action;

  bool get canRequest =>
      action == 'OpenSystemSettings' ||
      (status != 'Satisfied' &&
          status != 'Unavailable' &&
          (action == 'RuntimePermission' || action == 'HostManaged'));

  _HostRequirement withStatus(String status) {
    return _HostRequirement(
      id: id,
      title: title,
      description: description,
      isRequired: isRequired,
      status: status,
      action: action,
    );
  }
}

/// Uses the Host's actual process signature, independently of AI approval mode.
String _hostIsolationDescription(
  core_proxy.RuntimeHostDescriptor host,
  AppLocalizations l10n,
) {
  if (host.platform == core_proxy.HostPlatform.macos) {
    return switch (host.isolation) {
      core_proxy.HostIsolation.osAppSandbox => l10n.settingsToolsSandboxed,
      core_proxy.HostIsolation.none => l10n.settingsToolsUnsandboxed,
      _ => host.isolation.value,
    };
  }
  return host.isolation.value;
}

class _PermissionChain extends StatelessWidget {
  const _PermissionChain({required this.data, required this.activeMode});

  final _ToolSettingsData data;
  final core_proxy.AiPermissionMode activeMode;

  @override
  Widget build(BuildContext context) {
    final l10n = AppLocalizations.of(context)!;
    final theme = Theme.of(context);
    final isDark = theme.brightness == Brightness.dark;
    final satin = SettingsSatinPalette.of(theme);
    final mode = _modeFor(activeMode, l10n);

    final steps = <(String, String)>[
      (l10n.settingsToolsIsolation, _hostIsolationDescription(data.host, l10n)),
      (
        l10n.onboardingPermissions,
        '${data.host.displayName} · ${data.host.platform.value}',
      ),
      (l10n.settingsToolsRestrictions, '${mode.label} · ${mode.description}'),
      (l10n.settingsToolsConfirmCalls, l10n.settingsToolsConfirmDirectCalls),
    ];

    return DecoratedBox(
      decoration: BoxDecoration(
        color: satin.trackFill.withValues(alpha: isDark ? 0.56 : 0.74),
        borderRadius: BorderRadius.circular(11),
        border: Border.all(
          color: satin.trackBorder.withValues(alpha: 0.46),
          width: 0.8,
        ),
      ),
      child: Padding(
        padding: const EdgeInsets.fromLTRB(12, 11, 12, 11),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: <Widget>[
            for (final (index, step) in steps.indexed)
              _ChainStep(
                index: '${index + 1}'.padLeft(2, '0'),
                title: step.$1,
                value: step.$2,
                isLast: index == steps.length - 1,
              ),
          ],
        ),
      ),
    );
  }
}

class _ChainStep extends StatelessWidget {
  const _ChainStep({
    required this.index,
    required this.title,
    required this.value,
    required this.isLast,
  });

  final String index;
  final String title;
  final String value;
  final bool isLast;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    final isDark = theme.brightness == Brightness.dark;

    return Row(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: <Widget>[
        SizedBox(
          width: 24,
          child: Column(
            children: <Widget>[
              Container(
                width: 22,
                height: 22,
                alignment: Alignment.center,
                decoration: BoxDecoration(
                  borderRadius: BorderRadius.circular(6.5),
                  color: scheme.primary.withValues(alpha: isDark ? 0.14 : 0.10),
                  border: Border.all(
                    color: scheme.primary.withValues(
                      alpha: isDark ? 0.34 : 0.28,
                    ),
                    width: 0.75,
                  ),
                ),
                child: Text(
                  index,
                  style: TextStyle(
                    fontSize: 10.5,
                    fontWeight: OperitFontWeight.bold,
                    fontFeatures: const <ui.FontFeature>[
                      ui.FontFeature.tabularFigures(),
                    ],
                    color: scheme.primary,
                  ),
                ),
              ),
              if (!isLast)
                Container(
                  width: 1,
                  height: 20,
                  margin: const EdgeInsets.symmetric(vertical: 3),
                  color: scheme.outlineVariant.withValues(
                    alpha: isDark ? 0.30 : 0.42,
                  ),
                ),
            ],
          ),
        ),
        const SizedBox(width: 10),
        Expanded(
          child: Padding(
            padding: EdgeInsets.only(bottom: isLast ? 0 : 10),
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: <Widget>[
                Text(
                  title,
                  style: TextStyle(
                    fontSize: 12.5,
                    fontWeight: OperitFontWeight.medium,
                    color: scheme.onSurface,
                  ),
                ),
                const SizedBox(height: 2),
                Text(
                  value,
                  style: TextStyle(
                    fontSize: 11.5,
                    height: 1.35,
                    color: scheme.onSurfaceVariant.withValues(alpha: 0.82),
                  ),
                ),
              ],
            ),
          ),
        ),
      ],
    );
  }
}

class _AdvancedHostSummary extends StatelessWidget {
  const _AdvancedHostSummary({required this.host});

  final core_proxy.RuntimeHostDescriptor host;

  @override
  Widget build(BuildContext context) {
    final l10n = AppLocalizations.of(context)!;
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    final isDark = theme.brightness == Brightness.dark;
    final satin = SettingsSatinPalette.of(theme);

    return DecoratedBox(
      decoration: BoxDecoration(
        color: satin.trackFill.withValues(alpha: isDark ? 0.56 : 0.74),
        borderRadius: BorderRadius.circular(11),
        border: Border.all(
          color: satin.trackBorder.withValues(alpha: 0.46),
          width: 0.8,
        ),
      ),
      child: Padding(
        padding: const EdgeInsets.fromLTRB(12, 10, 12, 10),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: <Widget>[
            Wrap(
              spacing: 8,
              runSpacing: 6,
              children: <Widget>[
                _CapabilityPill(
                  label: l10n.settingsToolsFileCapability,
                  statusText: host.fileSystemHost
                      ? l10n.settingsToolsRegistered
                      : l10n.settingsToolsUnregistered,
                  enabled: host.fileSystemHost,
                ),
                _CapabilityPill(
                  label: l10n.settingsToolsTerminalCapability,
                  statusText: host.terminalHost
                      ? l10n.settingsToolsRegistered
                      : l10n.settingsToolsUnregistered,
                  enabled: host.terminalHost,
                ),
              ],
            ),
            const SizedBox(height: 8),
            Divider(
              height: 0.8,
              thickness: 0.8,
              color: scheme.outlineVariant.withValues(alpha: 0.14),
            ),
            const SizedBox(height: 6),
            _InfoRow(
              label: l10n.settingsToolsRuntimeEnvironment,
              value: host.displayName,
            ),
            _InfoRow(
              label: l10n.settingsToolsPlatform,
              value: host.platform.value,
            ),
            _InfoRow(
              label: l10n.settingsToolsOuterIsolation,
              value: _hostIsolationDescription(host, l10n),
            ),
            _InfoRow(
              label: l10n.settingsToolsAuthorizations,
              value: l10n.settingsToolsItemCount(
                host.onboardingRequirements.length,
              ),
            ),
            _InfoRow(
              label: l10n.settingsToolsStructuredCapabilities,
              value: l10n.settingsToolsItemCount(
                host.structuredCapabilities.length,
              ),
            ),
          ],
        ),
      ),
    );
  }
}

class _CapabilityPill extends StatelessWidget {
  const _CapabilityPill({
    required this.label,
    required this.statusText,
    required this.enabled,
  });

  final String label;
  final String statusText;
  final bool enabled;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    final isDark = theme.brightness == Brightness.dark;
    final dotColor = enabled ? scheme.primary : scheme.onSurfaceVariant;
    return DecoratedBox(
      decoration: BoxDecoration(
        color: scheme.surface.withValues(alpha: isDark ? 0.45 : 0.72),
        borderRadius: BorderRadius.circular(8),
        border: Border.all(
          color: (enabled ? scheme.primary : scheme.outlineVariant).withValues(
            alpha: isDark ? 0.26 : 0.30,
          ),
          width: 0.75,
        ),
      ),
      child: Padding(
        padding: const EdgeInsets.symmetric(horizontal: 8, vertical: 4.5),
        child: Row(
          mainAxisSize: MainAxisSize.min,
          children: <Widget>[
            Container(
              width: 6,
              height: 6,
              decoration: BoxDecoration(
                shape: BoxShape.circle,
                color: dotColor,
              ),
            ),
            const SizedBox(width: 6),
            Text(
              '$label · $statusText',
              style: TextStyle(
                fontSize: 11.5,
                fontWeight: OperitFontWeight.medium,
                color: scheme.onSurface.withValues(alpha: 0.88),
              ),
            ),
          ],
        ),
      ),
    );
  }
}

class _InfoRow extends StatelessWidget {
  const _InfoRow({required this.label, required this.value});

  final String label;
  final String value;

  @override
  Widget build(BuildContext context) {
    final colorScheme = Theme.of(context).colorScheme;
    return Padding(
      padding: const EdgeInsets.symmetric(vertical: 4),
      child: Row(
        children: <Widget>[
          Expanded(
            child: Text(
              label,
              style: TextStyle(
                fontSize: 12,
                color: colorScheme.onSurfaceVariant.withValues(alpha: 0.82),
              ),
            ),
          ),
          const SizedBox(width: 12),
          Text(
            value,
            style: TextStyle(
              fontSize: 12,
              fontWeight: OperitFontWeight.medium,
              color: colorScheme.onSurface.withValues(alpha: 0.90),
            ),
          ),
        ],
      ),
    );
  }
}

class _HostAuthorizationBridge {
  static const MethodChannel _channel = MethodChannel('operit/runtime');

  static Future<List<_HostRequirement>> requirements(
    core_proxy.RuntimeHostDescriptor host,
  ) async {
    if (host.onboardingRequirements.isEmpty) {
      return const <_HostRequirement>[];
    }
    final statusById = await _requirementStatus(host.id);
    return host.onboardingRequirements
        .map((item) {
          final requirement = _HostRequirement.fromHostRequirement(item);
          final status = statusById[requirement.id] as String;
          return requirement.withStatus(status);
        })
        .toList(growable: false);
  }

  static Future<void> request(String hostId, String requirementId) {
    return _channel.invokeMethod<void>(
      'hostOnboardingRequestPermission',
      <String, Object?>{'hostId': hostId, 'requirementId': requirementId},
    );
  }

  static Future<Map<String, String>> _requirementStatus(String hostId) async {
    final result = await _channel.invokeMapMethod<Object?, Object?>(
      'hostOnboardingPermissionSnapshot',
      <String, Object?>{'hostId': hostId},
    );
    if (result == null) {
      throw StateError('host onboarding permission snapshot is empty');
    }
    return result.map((key, value) {
      final item = Map<Object?, Object?>.from(value as Map);
      return MapEntry(key as String, item['status'] as String);
    });
  }
}

String _statusLabel(String status, AppLocalizations l10n) {
  return switch (status) {
    'Satisfied' => l10n.onboardingPermissionGranted,
    'Missing' => l10n.settingsToolsNotGranted,
    'Unavailable' => l10n.settingsToolsSystemRequired,
    _ => status,
  };
}

IconData _statusIcon(String status) {
  return switch (status) {
    'Satisfied' => Icons.check_circle_rounded,
    'Missing' => Icons.error_outline_rounded,
    'Unavailable' => Icons.info_outline_rounded,
    _ => Icons.help_outline_rounded,
  };
}

Color _statusColor(String status, ColorScheme colorScheme) {
  return switch (status) {
    'Satisfied' => colorScheme.primary,
    'Missing' => colorScheme.error,
    'Unavailable' => colorScheme.tertiary,
    _ => colorScheme.onSurfaceVariant,
  };
}

/// Shows authorization status while keeping settings actions available.
String _actionLabel(_HostRequirement requirement, AppLocalizations l10n) {
  if (requirement.status == 'Satisfied') {
    return l10n.onboardingPermissionGranted;
  }
  return switch (requirement.action) {
    'RuntimePermission' => l10n.onboardingGrantPermission,
    'OpenSystemSettings' => l10n.settingsToolsOpenSettings,
    'HostManaged' => l10n.onboardingGrantPermission,
    'None' => l10n.settingsToolsUnavailable,
    _ => l10n.settingsToolsHandle,
  };
}

class _ModeSummary {
  const _ModeSummary({required this.label, required this.description});

  final String label;
  final String description;
}

_ModeSummary _modeFor(core_proxy.AiPermissionMode mode, AppLocalizations l10n) {
  return switch (mode) {
    core_proxy.AiPermissionMode.readOnly => _ModeSummary(
      label: l10n.settingsToolsReadOnly,
      description: l10n.settingsToolsReadOnlyDescription,
    ),
    core_proxy.AiPermissionMode.workspaceWrite => _ModeSummary(
      label: l10n.settingsToolsReadWrite,
      description: l10n.settingsToolsReadWriteDescription,
    ),
    core_proxy.AiPermissionMode.full => _ModeSummary(
      label: l10n.settingsToolsFullAccess,
      description: l10n.settingsToolsFullAccessDescription,
    ),
  };
}

class _NumberInputDialog extends StatefulWidget {
  const _NumberInputDialog({
    required this.title,
    required this.label,
    required this.initialValue,
  });

  final String title;
  final String label;
  final int initialValue;

  static Future<int?> show({
    required BuildContext context,
    required String title,
    required String label,
    required int initialValue,
  }) {
    return showDialog<int>(
      context: context,
      builder: (context) => _NumberInputDialog(
        title: title,
        label: label,
        initialValue: initialValue,
      ),
    );
  }

  @override
  State<_NumberInputDialog> createState() => _NumberInputDialogState();
}

class _NumberInputDialogState extends State<_NumberInputDialog> {
  final _formKey = GlobalKey<FormState>();
  late final TextEditingController _controller = TextEditingController(
    text: widget.initialValue.toString(),
  );

  @override
  void dispose() {
    _controller.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final l10n = AppLocalizations.of(context)!;
    return OperitDialogScaffold(
      title: widget.title,
      icon: const Icon(Icons.timer_outlined),
      maxWidth: 400,
      expandContent: false,
      showCloseButton: true,
      actions: <Widget>[
        TextButton(
          onPressed: () => Navigator.of(context).pop(),
          child: Text(l10n.cancel),
        ),
        FilledButton(
          onPressed: () {
            if (!_formKey.currentState!.validate()) {
              return;
            }
            Navigator.of(context).pop(int.parse(_controller.text.trim()));
          },
          child: Text(l10n.save),
        ),
      ],
      child: Form(
        key: _formKey,
        child: TextFormField(
          controller: _controller,
          autofocus: true,
          keyboardType: TextInputType.number,
          inputFormatters: <TextInputFormatter>[
            FilteringTextInputFormatter.digitsOnly,
          ],
          decoration: InputDecoration(labelText: widget.label),
          validator: (value) {
            final text = value?.trim() ?? '';
            if (text.isEmpty) {
              return widget.label;
            }
            return null;
          },
        ),
      ),
    );
  }
}

class _SatinCollapsibleSectionCard extends StatefulWidget {
  const _SatinCollapsibleSectionCard({
    required this.icon,
    required this.title,
    required this.children,
    this.summaryChip,
    this.initiallyExpanded = true,
  });

  final IconData icon;
  final String title;
  final String? summaryChip;
  final List<Widget> children;
  final bool initiallyExpanded;

  @override
  State<_SatinCollapsibleSectionCard> createState() =>
      _SatinCollapsibleSectionCardState();
}

class _SatinCollapsibleSectionCardState
    extends State<_SatinCollapsibleSectionCard> {
  late bool _expanded = widget.initiallyExpanded;
  bool _hovered = false;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final colorScheme = theme.colorScheme;
    final isDark = theme.brightness == Brightness.dark;
    final satin = SettingsSatinPalette.of(theme);
    final radius = BorderRadius.circular(14);

    return OperitGlassSurface(
      color: colorScheme.surfaceContainerHigh.withValues(
        alpha: isDark ? 0.26 : 0.56,
      ),
      borderRadius: radius,
      border: Border.all(
        color: colorScheme.onSurface.withValues(alpha: isDark ? 0.065 : 0.08),
        width: 0.9,
      ),
      material: true,
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        mainAxisSize: MainAxisSize.min,
        children: <Widget>[
          MouseRegion(
            cursor: SystemMouseCursors.click,
            onEnter: (_) {
              if (!_hovered) setState(() => _hovered = true);
            },
            onExit: (_) {
              if (_hovered) setState(() => _hovered = false);
            },
            child: InkWell(
              borderRadius: _expanded
                  ? const BorderRadius.vertical(top: Radius.circular(14))
                  : radius,
              onTap: () => setState(() => _expanded = !_expanded),
              child: Padding(
                padding: const EdgeInsets.fromLTRB(13, 11, 13, 11),
                child: Row(
                  children: <Widget>[
                    Container(
                      width: 22,
                      height: 22,
                      decoration: BoxDecoration(
                        color: colorScheme.primary.withValues(
                          alpha: isDark ? 0.14 : 0.11,
                        ),
                        borderRadius: BorderRadius.circular(6.5),
                      ),
                      child: Icon(
                        widget.icon,
                        size: 13.5,
                        color: colorScheme.primary,
                      ),
                    ),
                    const SizedBox(width: 8),
                    Expanded(
                      child: Text(
                        widget.title,
                        style: SettingsControlStyles.sectionTitleTextStyle(
                          context,
                        ).copyWith(fontSize: 13.5, letterSpacing: 0.15),
                      ),
                    ),
                    if (widget.summaryChip != null) ...<Widget>[
                      DecoratedBox(
                        decoration: BoxDecoration(
                          color: satin.trackFill.withValues(alpha: 0.72),
                          borderRadius: BorderRadius.circular(8),
                          border: Border.all(
                            color: satin.trackBorder.withValues(alpha: 0.45),
                            width: 0.75,
                          ),
                        ),
                        child: Padding(
                          padding: const EdgeInsets.symmetric(
                            horizontal: 8,
                            vertical: 3,
                          ),
                          child: Text(
                            widget.summaryChip!,
                            style: TextStyle(
                              fontSize: 11,
                              fontWeight: OperitFontWeight.medium,
                              color: colorScheme.onSurfaceVariant,
                            ),
                          ),
                        ),
                      ),
                      const SizedBox(width: 8),
                    ],
                    AnimatedContainer(
                      duration: const Duration(milliseconds: 160),
                      width: 24,
                      height: 24,
                      decoration: BoxDecoration(
                        borderRadius: BorderRadius.circular(7),
                        color: _hovered
                            ? colorScheme.primary.withValues(
                                alpha: isDark ? 0.14 : 0.10,
                              )
                            : colorScheme.onSurface.withValues(
                                alpha: isDark ? 0.05 : 0.05,
                              ),
                      ),
                      child: AnimatedRotation(
                        turns: _expanded ? 0.5 : 0.0,
                        duration: const Duration(milliseconds: 220),
                        curve: Curves.easeOutCubic,
                        child: Icon(
                          Icons.keyboard_arrow_down_rounded,
                          size: 17,
                          color: _hovered
                              ? colorScheme.primary
                              : colorScheme.onSurfaceVariant,
                        ),
                      ),
                    ),
                  ],
                ),
              ),
            ),
          ),
          AnimatedSize(
            duration: const Duration(milliseconds: 220),
            curve: Curves.easeOutCubic,
            alignment: Alignment.topCenter,
            child: _expanded
                ? Padding(
                    padding: const EdgeInsets.fromLTRB(13, 0, 13, 13),
                    child: Column(
                      crossAxisAlignment: CrossAxisAlignment.stretch,
                      mainAxisSize: MainAxisSize.min,
                      children: widget.children,
                    ),
                  )
                : const SizedBox.shrink(),
          ),
        ],
      ),
    );
  }
}
