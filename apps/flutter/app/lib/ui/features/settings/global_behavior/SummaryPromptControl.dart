// ignore_for_file: file_names

import 'package:flutter/material.dart';

import '../../../../core/proxy/generated/CoreProxyModels.g.dart'
    show SummaryPromptConfig, SummaryPromptSection, SummaryPromptSettings;
import '../../../../data/preferences/UserPreferencesManager.dart';
import '../../../../l10n/AppLocalization.dart';
import '../components/SettingsSatinControls.dart';

/// Opens the global summary template without loading it on ordinary settings visits.
class SummaryPromptControl extends StatelessWidget {
  /// Binds the editor to the same preferences as summary generation.
  const SummaryPromptControl({
    super.key,
    this.preferences = const UserPreferencesManager(),
  });

  final UserPreferencesManager preferences;

  /// Displays the compact global settings entry.
  @override
  Widget build(BuildContext context) => SatinActionTile(
    tileKey: const ValueKey('settings.summaryPrompt'),
    icon: Icons.edit_note_rounded,
    title: context.l10n.settingsSummaryTitle,
    subtitle: context.l10n.settingsSummaryHint,
    onTap: () => showSatinModalDialog<void>(
      context: context,
      builder: (_) => _SummaryEditor(preferences),
    ),
  );
}

class _SummaryEditor extends StatefulWidget {
  const _SummaryEditor(this.preferences);

  final UserPreferencesManager preferences;

  /// Keeps changes local until an explicit save.
  @override
  State<_SummaryEditor> createState() => _SummaryEditorState();
}

class _SummaryEditorState extends State<_SummaryEditor> {
  SummaryPromptConfig? _defaults;
  late List<_SectionDraft> _sections;
  late String _rules;
  late bool _conversationReviewEnabled;
  bool _busy = false;
  String? _error;

  /// Reads fresh settings on every open.
  @override
  void initState() {
    super.initState();
    _load();
  }

  /// Loads both versions together so a reset always uses the active core template.
  Future<void> _load() async {
    try {
      final SummaryPromptSettings settings = await widget.preferences
          .loadSummaryPrompt();
      if (!mounted) return;
      setState(() {
        _defaults = settings.defaults;
        _replaceDraft(settings.current);
      });
    } catch (error) {
      if (mounted) setState(() => _error = error.toString());
    }
  }

  /// Replaces the draft and its form fields, leaving persisted values untouched.
  void _replaceDraft(SummaryPromptConfig config) {
    _rules = config.globalRules;
    _conversationReviewEnabled = config.conversationReviewEnabled;
    _sections = config.sections.map(_SectionDraft.new).toList();
    _error = null;
  }

  /// Uses the same validated draft for both preview and save.
  Future<void> _submit({required bool preview}) async {
    final l10n = context.l10n;
    final config = SummaryPromptConfig(
      conversationReviewEnabled: _conversationReviewEnabled,
      globalRules: _rules.trim(),
      sections: [for (final section in _sections) section.snapshot()],
    );
    if (!config.sections.any((s) => s.enabled)) {
      setState(() => _error = l10n.settingsSummaryEmpty);
      return;
    }
    if (config.sections.any((s) => s.title.isEmpty || s.instruction.isEmpty)) {
      setState(() => _error = l10n.settingsSummaryRequired);
      return;
    }
    setState(() {
      _busy = true;
      _error = null;
    });
    try {
      if (preview) {
        final prompt = await widget.preferences.previewSummaryPrompt(config);
        if (!mounted) return;
        await showSatinModalDialog<void>(
          context: context,
          builder: (context) => _SummaryDialog(
            title: l10n.settingsSummaryPreview,
            icon: Icons.visibility_outlined,
            child: SelectableText(
              prompt,
              style: Theme.of(
                context,
              ).textTheme.bodySmall?.copyWith(height: 1.55),
            ),
          ),
        );
      } else {
        await widget.preferences.saveSummaryPrompt(config);
        if (mounted) Navigator.of(context).pop();
      }
    } catch (error) {
      if (mounted) setState(() => _error = error.toString());
    } finally {
      if (mounted) setState(() => _busy = false);
    }
  }

  /// Keeps preview and save accessible while editing long instructions.
  @override
  Widget build(BuildContext context) {
    final l10n = context.l10n;
    final defaults = _defaults;
    return _SummaryDialog(
      title: l10n.settingsSummaryTitle,
      icon: Icons.summarize_outlined,
      busy: _busy,
      error: _error,
      reset: defaults == null
          ? null
          : () => setState(() => _replaceDraft(defaults)),
      actions: [
        if (defaults != null) ...[
          SatinModalActionButton(
            onPressed: _busy ? null : () => _submit(preview: true),
            icon: Icons.visibility_outlined,
            label: l10n.settingsSummaryPreview,
          ),
          SatinModalActionButton(
            onPressed: _busy ? null : () => _submit(preview: false),
            primary: true,
            label: l10n.save,
          ),
        ],
      ],
      child: defaults == null
          ? Center(
              child: _error == null
                  ? const SizedBox.square(
                      dimension: 18,
                      child: CircularProgressIndicator(strokeWidth: 2),
                    )
                  : SatinModalActionButton(
                      onPressed: () {
                        setState(() => _error = null);
                        _load();
                      },
                      label: l10n.retry,
                    ),
            )
          : Column(
              key: ObjectKey(_sections),
              crossAxisAlignment: CrossAxisAlignment.stretch,
              mainAxisSize: MainAxisSize.min,
              children: [
                SatinSwitchTile(
                  tileKey: const ValueKey('settings.summaryReview'),
                  icon: Icons.history_rounded,
                  title: l10n.settingsSummaryReview,
                  subtitle: l10n.settingsSummaryReviewHint,
                  value: _conversationReviewEnabled,
                  onChanged: (value) =>
                      setState(() => _conversationReviewEnabled = value),
                ),
                const SizedBox(height: 12),
                _field(
                  label: l10n.settingsSummaryRules,
                  hint: l10n.settingsSummaryExample,
                  value: _rules,
                  minLines: 2,
                  maxLines: 5,
                  onChanged: (value) => _rules = value,
                ),
                for (final section in _sections) ...[
                  const SizedBox(height: 10),
                  _section(section),
                ],
              ],
            ),
    );
  }

  /// Matches the compact text inputs used in the model settings editor.
  Widget _field({
    required String label,
    required String value,
    required ValueChanged<String> onChanged,
    String? hint,
    int minLines = 1,
    int maxLines = 1,
  }) {
    final theme = Theme.of(context);
    return TextFormField(
      initialValue: value,
      minLines: minLines,
      maxLines: maxLines,
      style: theme.textTheme.bodySmall?.copyWith(fontSize: 12.5, height: 1.45),
      decoration:
          satinFieldDecoration(
            context,
            label: label,
            hint: hint,
            satin: SettingsSatinPalette.of(theme),
          ).copyWith(
            alignLabelWithHint: true,
            floatingLabelBehavior: FloatingLabelBehavior.always,
            hintStyle: theme.textTheme.bodySmall?.copyWith(
              color: theme.colorScheme.onSurfaceVariant,
            ),
          ),
      onChanged: onChanged,
    );
  }

  /// Keeps the on/off switch independent from the foldable section header.
  Widget _section(_SectionDraft section) {
    final l10n = context.l10n;
    return SatinCollapsibleSectionCard(
      key: ValueKey(section.id),
      initiallyExpanded: false,
      margin: EdgeInsets.zero,
      title: section.title,
      action: SatinMiniSwitch(
        value: section.enabled,
        onChanged: (enabled) => setState(() => section.enabled = enabled),
      ),
      children: [
        const SizedBox(height: 6),
        _field(
          label: l10n.settingsSummaryHeading,
          value: section.title,
          onChanged: (value) => setState(() => section.title = value),
        ),
        const SizedBox(height: 12),
        _field(
          label: l10n.settingsSummaryInstruction,
          value: section.instruction,
          minLines: 4,
          maxLines: 9,
          onChanged: (value) => section.instruction = value,
        ),
      ],
    );
  }
}

/// Shares the settings modal surface and header between the editor and preview.
class _SummaryDialog extends StatelessWidget {
  /// Creates a bounded settings modal with a scrollable body.
  const _SummaryDialog({
    required this.title,
    required this.icon,
    required this.child,
    this.busy = false,
    this.reset,
    this.error,
    this.actions = const [],
  });

  final String title;
  final IconData icon;
  final Widget child;
  final bool busy;
  final VoidCallback? reset;
  final String? error;
  final List<Widget> actions;

  /// Uses the same header and action spacing as the API key dialog.
  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    final divider = Divider(
      height: 1,
      thickness: 0.85,
      color: scheme.outlineVariant.withValues(alpha: 0.3),
    );
    return PopScope(
      canPop: !busy,
      child: SatinModalShell(
        width: 560,
        maxHeight: 700,
        child: Column(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            Padding(
              padding: const EdgeInsets.fromLTRB(18, 13, 14, 11),
              child: Row(
                children: [
                  Container(
                    width: 28,
                    height: 28,
                    decoration: BoxDecoration(
                      color: scheme.primary.withValues(alpha: 0.1),
                      borderRadius: BorderRadius.circular(8),
                    ),
                    child: Icon(icon, size: 15, color: scheme.primary),
                  ),
                  const SizedBox(width: 10),
                  Expanded(
                    child: Text(
                      title,
                      maxLines: 2,
                      overflow: TextOverflow.ellipsis,
                      style: theme.textTheme.titleMedium?.copyWith(
                        fontSize: 15,
                        fontWeight: FontWeight.w700,
                      ),
                    ),
                  ),
                  if (reset != null) ...[
                    SatinModalIconButton(
                      icon: Icons.restart_alt_rounded,
                      tooltip: context.l10n.settingsSummaryReset,
                      onPressed: busy ? null : reset,
                    ),
                    const SizedBox(width: 8),
                  ],
                  SatinModalIconButton(
                    icon: Icons.close_rounded,
                    tooltip: MaterialLocalizations.of(
                      context,
                    ).closeButtonTooltip,
                    onPressed: busy ? null : () => Navigator.of(context).pop(),
                  ),
                ],
              ),
            ),
            divider,
            Flexible(
              child: AbsorbPointer(
                absorbing: busy,
                child: SingleChildScrollView(
                  padding: const EdgeInsets.fromLTRB(16, 18, 16, 14),
                  child: child,
                ),
              ),
            ),
            if (error != null)
              Padding(
                padding: const EdgeInsets.fromLTRB(16, 0, 16, 10),
                child: Text(
                  error!,
                  maxLines: 2,
                  overflow: TextOverflow.ellipsis,
                  style: theme.textTheme.bodySmall?.copyWith(
                    color: scheme.error,
                  ),
                ),
              ),
            if (actions.isNotEmpty) ...[
              divider,
              Padding(
                padding: const EdgeInsets.fromLTRB(16, 10, 16, 12),
                child: Wrap(
                  alignment: WrapAlignment.end,
                  spacing: 8,
                  runSpacing: 8,
                  children: actions,
                ),
              ),
            ],
          ],
        ),
      ),
    );
  }
}

class _SectionDraft {
  /// Copies generated read-only values into a mutable edit session.
  _SectionDraft(SummaryPromptSection section)
    : id = section.id,
      enabled = section.enabled,
      title = section.title,
      instruction = section.instruction;

  final String id;
  bool enabled;
  String title;
  String instruction;

  /// Serializes the current fields, including disabled sections for later editing.
  SummaryPromptSection snapshot() => SummaryPromptSection(
    id: id,
    enabled: enabled,
    title: title.trim(),
    instruction: instruction.trim(),
  );
}
