// ignore_for_file: file_names

part of 'TtsSettingsPanel.dart';

/// Edits the shared speech rules without changing the current voice.
class _TtsCleanerDialog extends StatefulWidget {
  const _TtsCleanerDialog({required this.manager});

  final GeneratedPreferencesTtsConfigManagerCoreProxy manager;

  /// Creates a draft scoped to this dialog.
  @override
  State<_TtsCleanerDialog> createState() => _TtsCleanerDialogState();
}

class _TtsCleanerDialogState extends State<_TtsCleanerDialog> {
  final _controller = TextEditingController();
  bool _busy = false;
  bool _loaded = false;
  String? _error;

  /// Reads preferences only when the user opens the editor.
  @override
  void initState() {
    super.initState();
    _load();
  }

  /// Loads saved rules or restores the built-in draft without saving it.
  Future<void> _load({bool defaults = false}) async {
    setState(() => _busy = true);
    try {
      final rules = defaults
          ? await widget.manager.getDefaultTtsCleanerRules()
          : await widget.manager.getTtsCleanerRules();
      if (!mounted) return;
      _controller.text = rules;
      _loaded = true;
      _error = null;
    } on CoreLinkError catch (error) {
      _error = error.message;
    } finally {
      if (mounted) setState(() => _busy = false);
    }
  }

  /// Keeps invalid drafts visible with the core regex diagnostic.
  Future<void> _save() async {
    setState(() => _busy = true);
    try {
      await widget.manager.setTtsCleanerRules(rules: _controller.text);
      if (mounted) Navigator.of(context).pop();
    } on CoreLinkError catch (error) {
      if (!mounted) return;
      setState(() {
        _error = error.message;
        _busy = false;
      });
    }
  }

  /// Releases the draft when the editor closes.
  @override
  void dispose() {
    _controller.dispose();
    super.dispose();
  }

  /// Keeps the rules and actions scrollable above the software keyboard.
  @override
  Widget build(BuildContext context) {
    final l10n = context.l10n;
    final theme = Theme.of(context);
    return SatinModalShell(
      width: 500,
      child: SingleChildScrollView(
        padding: const EdgeInsets.all(20),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          mainAxisSize: MainAxisSize.min,
          children: [
            Text(l10n.speechCleanerTitle, style: theme.textTheme.titleMedium),
            const SizedBox(height: 8),
            Text(l10n.speechCleanerHint, style: theme.textTheme.bodySmall),
            const SizedBox(height: 14),
            TextField(
              controller: _controller,
              enabled: _loaded && !_busy,
              autocorrect: false,
              enableSuggestions: false,
              smartQuotesType: SmartQuotesType.disabled,
              smartDashesType: SmartDashesType.disabled,
              minLines: 5,
              maxLines: 9,
              style: theme.textTheme.bodyMedium?.copyWith(
                fontFamily: 'monospace',
              ),
              decoration: InputDecoration(
                filled: true,
                fillColor: theme.colorScheme.surfaceContainer,
                border: OutlineInputBorder(
                  borderRadius: BorderRadius.circular(14),
                  borderSide: BorderSide.none,
                ),
              ),
            ),
            if (_error != null)
              Text(_error!, style: TextStyle(color: theme.colorScheme.error)),
            const SizedBox(height: 16),
            Wrap(
              alignment: WrapAlignment.end,
              spacing: 8,
              runSpacing: 8,
              children: [
                SatinModalActionButton(
                  label: l10n.settingsModelRestoreDefaults,
                  onPressed: _busy ? null : () => _load(defaults: true),
                ),
                SatinModalActionButton(
                  label: l10n.cancel,
                  onPressed: () => Navigator.of(context).pop(),
                ),
                SatinModalActionButton(
                  label: l10n.save,
                  primary: true,
                  onPressed: _loaded && !_busy ? _save : null,
                ),
              ],
            ),
          ],
        ),
      ),
    );
  }
}
