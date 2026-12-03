// ignore_for_file: file_names

import 'package:flutter/material.dart';
import 'package:operit_ui/operit_ui.dart';

import '../../../../l10n/generated/app_localizations.dart';
import '../../../common/components/OperitDialog.dart';
import '../components/SettingsControlStyles.dart';

/// Keeps customized material edits local until the user explicitly saves them.
class ThemeSurfaceSettingsDialog extends StatefulWidget {
  /// Creates a scrollable editor for all independently rendered regions.
  const ThemeSurfaceSettingsDialog({
    super.key,
    required this.snapshot,
    required this.onSave,
  });

  final ThemePreferenceSnapshot snapshot;
  final Future<void> Function(Map<String, Object?> fields) onSave;

  /// Creates the isolated dialog draft.
  @override
  State<ThemeSurfaceSettingsDialog> createState() =>
      _ThemeSurfaceSettingsDialogState();
}

class _ThemeSurfaceSettingsDialogState
    extends State<ThemeSurfaceSettingsDialog> {
  late final Map<ThemeSurfaceRegion, ThemeSurfaceStyle> _styles = {
    for (final region in ThemeSurfaceRegion.values)
      region: widget.snapshot.configuredSurfaceStyleFor(region),
  };
  bool _saving = false;
  Object? _error;

  /// Commits the complete draft and mode together in one appearance transaction.
  Future<void> _save() async {
    setState(() {
      _saving = true;
      _error = null;
    });
    try {
      await widget.onSave({
        'transparentSurfaceEnabled': true,
        for (final entry in _styles.entries)
          entry.key.jsonKey: entry.value.name,
      });
      if (mounted) Navigator.of(context).pop();
    } catch (error) {
      if (mounted) {
        setState(() {
          _saving = false;
          _error = error;
        });
      }
    }
  }

  /// Renders each region with a responsive three-way material selector.
  @override
  Widget build(BuildContext context) {
    final l10n = AppLocalizations.of(context)!;
    return PopScope(
      canPop: !_saving,
      child: OperitDialogScaffold(
        title: l10n.settingsAppearanceSurfaceCustomTitle,
        icon: const Icon(Icons.tune),
        maxWidth: 600,
        actions: [
          TextButton(
            onPressed: _saving ? null : () => Navigator.of(context).pop(),
            child: Text(l10n.cancel),
          ),
          FilledButton(
            onPressed: _saving ? null : _save,
            child: Text(l10n.save),
          ),
        ],

        child: LayoutBuilder(
          builder: (context, constraints) {
            final inline =
                constraints.maxWidth >=
                480 * MediaQuery.textScalerOf(context).scale(1);
            return Column(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: [
                Text(l10n.settingsAppearanceSurfaceCustomDescription),
                const SizedBox(height: 16),
                for (final region in ThemeSurfaceRegion.values)
                  Padding(
                    padding: EdgeInsets.only(bottom: inline ? 9 : 14),
                    child: _regionRow(context, l10n, region, inline: inline),
                  ),
                if (_error != null)
                  Text(
                    l10n.settingsAppearanceThemeConfigFailed(_error.toString()),
                    style: TextStyle(
                      color: Theme.of(context).colorScheme.error,
                    ),
                  ),
              ],
            );
          },
        ),
      ),
    );
  }

  /// Aligns labels and controls on wide windows and stacks them on phones.
  Widget _regionRow(
    BuildContext context,
    AppLocalizations l10n,
    ThemeSurfaceRegion region, {
    required bool inline,
  }) {
    final label = Text(
      _regionLabel(l10n, region),
      style: Theme.of(context).textTheme.labelLarge,
    );
    final selector = IgnorePointer(
      ignoring: _saving,
      child: SettingsSegmentedSelector<ThemeSurfaceStyle>(
        key: ValueKey(region.jsonKey),
        value: _styles[region]!,
        onChanged: (style) => setState(() => _styles[region] = style),
        segments: [
          ButtonSegment(
            value: ThemeSurfaceStyle.normal,
            label: Text(l10n.settingsAppearanceMessageSurfaceNormal),
          ),
          ButtonSegment(
            value: ThemeSurfaceStyle.liquidGlass,
            label: Text(l10n.settingsAppearanceSurfaceLiquidGlass),
          ),
          ButtonSegment(
            value: ThemeSurfaceStyle.frosted,
            label: Text(l10n.settingsAppearanceSurfaceFrosted),
          ),
        ],
      ),
    );
    return inline
        ? Row(
            children: [
              Expanded(flex: 2, child: label),
              const SizedBox(width: 16),
              Expanded(flex: 3, child: selector),
            ],
          )
        : Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [label, const SizedBox(height: 6), selector],
          );
  }
}

/// Names concrete screen regions consistently across all supported languages.
String _regionLabel(AppLocalizations l10n, ThemeSurfaceRegion region) =>
    switch (region) {
      ThemeSurfaceRegion.sidebar => l10n.settingsAppearanceSurfaceSidebar,
      ThemeSurfaceRegion.sidebarButton =>
        l10n.settingsAppearanceSurfaceSidebarButton,
      ThemeSurfaceRegion.topBar => l10n.settingsAppearanceSurfaceTopBar,
      ThemeSurfaceRegion.input => l10n.settingsAppearanceSurfaceInput,
      ThemeSurfaceRegion.cursorUserBubble =>
        l10n.settingsAppearanceSurfaceCursorUser,
      ThemeSurfaceRegion.userBubble => l10n.settingsAppearanceSurfaceBubbleUser,
      ThemeSurfaceRegion.aiBubble => l10n.settingsAppearanceSurfaceBubbleAi,
      ThemeSurfaceRegion.panel => l10n.settingsAppearanceSurfacePanel,
      ThemeSurfaceRegion.card => l10n.settingsAppearanceSurfaceCard,
      ThemeSurfaceRegion.control => l10n.settingsAppearanceSurfaceControl,
    };
