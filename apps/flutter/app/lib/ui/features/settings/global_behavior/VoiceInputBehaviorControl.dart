// ignore_for_file: file_names

part of 'GlobalBehaviorSettingsPanel.dart';

/// Chat recording behavior displayed inside the global chat-input settings card.
class VoiceInputBehaviorControl extends StatefulWidget {
  const VoiceInputBehaviorControl({
    super.key,
    this.preferences = const VoiceInputPreferences(),
  });

  final VoiceInputPreferences preferences;

  @override
  State<VoiceInputBehaviorControl> createState() =>
      _VoiceInputBehaviorControlState();
}

class _VoiceInputBehaviorControlState extends State<VoiceInputBehaviorControl> {
  late Stream<VoiceInputSettings> _settings;
  bool _saving = false;
  int? _draftSilenceSeconds;

  @override
  void initState() {
    super.initState();
    _observe();
  }

  @override
  void didUpdateWidget(VoiceInputBehaviorControl oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.preferences != widget.preferences) _observe();
  }

  void _observe() {
    _settings = widget.preferences.watch();
    _draftSilenceSeconds = null;
  }

  Future<void> _save(VoiceInputSettings settings) async {
    if (_saving) return;
    setState(() => _saving = true);
    try {
      await widget.preferences.save(settings);
    } catch (error) {
      if (!mounted) return;
      final l10n = AppLocalizations.of(context)!;
      ScaffoldMessenger.of(context).showSnackBar(
        SnackBar(content: Text(l10n.speechVoiceInputSaveFailed('$error'))),
      );
    } finally {
      if (mounted) {
        setState(() {
          _saving = false;
          // A failed write restores the committed value, not the drag preview.
          _draftSilenceSeconds = null;
        });
      }
    }
  }

  @override
  Widget build(BuildContext context) {
    final l10n = AppLocalizations.of(context)!;
    return StreamBuilder<VoiceInputSettings>(
      stream: _settings,
      builder: (context, snapshot) {
        if (snapshot.hasError) {
          return Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: <Widget>[
              Text(l10n.speechLoadConfigFailed('${snapshot.error}')),
              TextButton(
                onPressed: () => setState(_observe),
                child: Text(l10n.retry),
              ),
            ],
          );
        }
        final settings = snapshot.data;
        if (settings == null) {
          return const Center(
            child: SizedBox.square(
              dimension: 20,
              child: CircularProgressIndicator(strokeWidth: 2),
            ),
          );
        }
        final automatic = settings.stopMode == VoiceInputStopMode.automatic;
        final seconds = _draftSilenceSeconds ?? settings.silenceSeconds;
        return Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: <Widget>[
            SwitchListTile(
              key: const ValueKey('settings.voiceInputAutomaticStop'),
              contentPadding: EdgeInsets.zero,
              dense: true,
              visualDensity: VisualDensity.compact,
              title: Text(l10n.speechVoiceInputAutomatic),
              subtitle: Text(
                automatic
                    ? l10n.speechVoiceInputAutomaticHint
                    : l10n.speechVoiceInputManualHint,
              ),
              value: automatic,
              onChanged: _saving
                  ? null
                  : (enabled) => unawaited(
                      _save(
                        VoiceInputSettings(
                          stopMode: enabled
                              ? VoiceInputStopMode.automatic
                              : VoiceInputStopMode.manual,
                          silenceSeconds: settings.silenceSeconds,
                        ),
                      ),
                    ),
            ),
            if (automatic)
              _GlobalBehaviorValueSlider(
                key: const ValueKey('settings.voiceInputSilenceSeconds'),
                label: l10n.speechVoiceInputSilenceTime,
                value: seconds.toDouble(),
                min: VoiceInputSettings.minimumSilenceSeconds.toDouble(),
                max: VoiceInputSettings.maximumSilenceSeconds.toDouble(),
                divisions:
                    VoiceInputSettings.maximumSilenceSeconds -
                    VoiceInputSettings.minimumSilenceSeconds,
                valueText: l10n.speechVoiceInputSeconds(seconds),
                onChanged: _saving
                    ? null
                    : (value) => setState(
                        () => _draftSilenceSeconds = value.round(),
                      ),
                onChangeEnd: _saving
                    ? null
                    : (value) => unawaited(
                        _save(
                          VoiceInputSettings(
                            stopMode: settings.stopMode,
                            silenceSeconds: value.round(),
                          ),
                        ),
                      ),
              ),
            Padding(
              padding: const EdgeInsets.only(top: 4, bottom: 4),
              child: Text(
                l10n.speechVoiceInputCaptureLimit,
                style: Theme.of(context).textTheme.bodySmall?.copyWith(
                  color: Theme.of(context).colorScheme.onSurfaceVariant,
                ),
              ),
            ),
          ],
        );
      },
    );
  }
}