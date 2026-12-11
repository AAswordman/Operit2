// ignore_for_file: file_names

part of 'GlobalBehaviorSettingsPanel.dart';

/// Chat recording pause allowance inside the global chat-input settings card.
///
/// One slider covers both stop modes: the leftmost notch keeps stopping fully
/// manual, every other notch ends the recording after that many quiet seconds.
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
  int? _draftNotch;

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
    _draftNotch = null;
  }

  /// Slider position: 0 is manual, 1–10 are automatic silence seconds.
  static int _notchOf(VoiceInputSettings settings) =>
      settings.stopMode == VoiceInputStopMode.automatic
      ? settings.silenceSeconds
      : 0;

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
          _draftNotch = null;
        });
      }
    }
  }

  @override
  Widget build(BuildContext context) {
    final l10n = AppLocalizations.of(context)!;
    final colorScheme = Theme.of(context).colorScheme;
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
        final notch = _draftNotch ?? _notchOf(settings);
        return Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: <Widget>[
            Text(
              l10n.speechVoiceInputPauseTitle,
              style: Theme.of(context).textTheme.bodyLarge,
            ),
            Padding(
              padding: const EdgeInsets.only(top: 2, bottom: 4),
              child: Text(
                l10n.speechVoiceInputPauseDescription,
                style: Theme.of(context).textTheme.bodySmall?.copyWith(
                  color: colorScheme.onSurfaceVariant,
                ),
              ),
            ),
            _GlobalBehaviorValueSlider(
              key: const ValueKey('settings.voiceInputSilenceSeconds'),
              enabled: !_saving,
              label: l10n.speechVoiceInputSilenceTime,
              combineLabelAndValue: true,
              value: notch.toDouble(),
              min: 0,
              max: VoiceInputSettings.maximumSilenceSeconds.toDouble(),
              divisions: VoiceInputSettings.maximumSilenceSeconds,
              valueText: notch == 0
                  ? l10n.speechVoiceInputManual
                  : l10n.speechVoiceInputSeconds(notch),
              onChanged: _saving
                  ? null
                  : (value) => setState(() => _draftNotch = value.round()),
              onChangeEnd: _saving
                  ? null
                  : (value) {
                      final next = value.round();
                      unawaited(
                        _save(
                          VoiceInputSettings(
                            stopMode: next == 0
                                ? VoiceInputStopMode.manual
                                : VoiceInputStopMode.automatic,
                            // The notch is the whole setting: manual stores the default
                            // seconds, so nothing hidden is remembered.
                            silenceSeconds: next == 0
                                ? VoiceInputSettings.defaultSilenceSeconds
                                : next,
                          ),
                        ),
                      );
                    },
            ),
          ],
        );
      },
    );
  }
}