// ignore_for_file: file_names

import 'dart:async';

import 'package:audioplayers/audioplayers.dart';
import 'package:flutter/material.dart';

import '../../../core/logging/ClientLogger.dart';
import '../interactions/MessagePressShield.dart';
import 'MarkdownDialogScope.dart';
import 'MarkdownImageRenderer.dart';
import 'MarkdownLink.dart';
import 'MarkdownFileScope.dart';
import '../../features/chat/components/workspace/file_preview/WorkspaceMediaSource.dart';

const Set<String> _markdownAudioExtensions = <String>{
  'mp3',
  'wav',
  'ogg',
  'oga',
  'm4a',
  'aac',
  'flac',
  'opus',
  'weba',
};

String normalizeMarkdownMediaUrl(String url) {
  return url.split('#').first.split('?').first.trim().toLowerCase();
}

bool isLikelyAudioUrl(String url) {
  final extension = normalizeMarkdownMediaUrl(url).split('.').last;
  return _markdownAudioExtensions.contains(extension);
}

class MarkdownAudioRenderer extends StatelessWidget {
  const MarkdownAudioRenderer({
    super.key,
    required this.audioMarkdown,
    required this.textColor,
  });

  final String audioMarkdown;
  final Color textColor;

  /// Keep the player only while the media address and owner remain the same.
  @override
  Widget build(BuildContext context) {
    final scope = MarkdownFileScope.maybeOf(context);
    final url = extractMarkdownImageUrl(audioMarkdown);
    if (!isCompleteImageMarkdown(audioMarkdown) || !isLikelyAudioUrl(url)) {
      return const SizedBox.shrink();
    }
    return _MarkdownAudioPlayer(
      key: ValueKey((
        url,
        scope?.basePath,
        scope?.nodeId,
        scope?.clients.bridge,
      )),
      audioMarkdown: audioMarkdown,
      scope: scope,
    );
  }
}

class _MarkdownAudioPlayer extends StatefulWidget {
  const _MarkdownAudioPlayer({
    super.key,
    required this.audioMarkdown,
    required this.scope,
  });
  final String audioMarkdown;
  final MarkdownFileScope? scope;

  @override
  State<_MarkdownAudioPlayer> createState() => _MarkdownAudioRendererState();
}

class _MarkdownAudioRendererState extends State<_MarkdownAudioPlayer> {
  late final AudioPlayer _player;
  WorkspaceMediaSource? _source;
  late final StreamSubscription<Duration> _durationSubscription;
  late final StreamSubscription<Duration> _positionSubscription;
  late final StreamSubscription<PlayerState> _stateSubscription;
  Duration _duration = Duration.zero;
  Duration _position = Duration.zero;
  PlayerState _playerState = PlayerState.stopped;
  bool _failed = false;

  bool get _isPlaying => _playerState == PlayerState.playing;

  /// Subscribes before preparation so native decode errors reach this message.
  @override
  void initState() {
    super.initState();
    _player = AudioPlayer();
    _durationSubscription = _player.onDurationChanged.listen((duration) {
      if (mounted) {
        setState(() => _duration = duration);
      }
    }, onError: _onAudioError);
    _positionSubscription = _player.onPositionChanged.listen((position) {
      if (mounted) {
        setState(() => _position = position);
      }
    }, onError: _onAudioError);
    _stateSubscription = _player.onPlayerStateChanged.listen((state) {
      if (mounted) {
        setState(() => _playerState = state);
      }
    }, onError: _onAudioError);
    unawaited(_setSource().catchError(_onAudioError));
  }

  /// Resolves and prepares the audio resource owned by this message.
  Future<void> _setSource() async {
    final audioUrl = extractMarkdownImageUrl(widget.audioMarkdown);
    final source = await openMarkdownMedia(audioUrl, widget.scope);
    if (!mounted || _failed) {
      await source.close();
      return;
    }
    _source = source;
    await _player.setSourceUrl(source.uri.toString());
  }

  /// A decode error can reach both the duration stream and a pending command.
  void _onAudioError(Object error, StackTrace stackTrace) {
    if (!mounted || _failed) return;
    setState(() => _failed = true);
    unawaited(_releasePlayer());
    ClientLogger.w(
      'Cannot play markdown audio',
      tag: 'MarkdownAudio',
      error: error,
      stackTrace: stackTrace,
    );
  }

  /// Stops position updates and releases the message's media URL.
  Future<void> _releasePlayer() async {
    final source = _source;
    _source = null;
    try {
      await Future.wait<void>([
        _durationSubscription.cancel(),
        _positionSubscription.cancel(),
        _stateSubscription.cancel(),
        _player.dispose(),
        if (source != null) source.close(),
      ]);
    } catch (error, stackTrace) {
      ClientLogger.w(
        'Cannot release markdown audio',
        tag: 'MarkdownAudio',
        error: error,
        stackTrace: stackTrace,
      );
    }
  }

  /// Releases a player that has not already failed.
  @override
  void dispose() {
    if (!_failed) unawaited(_releasePlayer());
    super.dispose();
  }

  /// Routes playback failures to this message's audio controls.
  void _togglePlayback() {
    if (_failed) return;
    final action = _isPlaying ? _player.pause() : _player.resume();
    unawaited(action.catchError(_onAudioError));
  }

  /// Handles the seek future even when the event stream also reports failure.
  void _seek(double value) {
    final position = Duration(milliseconds: value.toInt());
    unawaited(_player.seek(position).catchError(_onAudioError));
  }

  @override
  Widget build(BuildContext context) {
    final audioAlt = extractMarkdownImageAlt(widget.audioMarkdown);
    final audioUrl = extractMarkdownImageUrl(widget.audioMarkdown);
    final theme = Theme.of(context);
    final maxSeconds = _duration.inMilliseconds <= 0
        ? 1.0
        : _duration.inMilliseconds.toDouble();
    final openLink = MarkdownDialogScope.enabledOf(context)
        ? () => activateMarkdownLink(audioUrl, null)
        : null;
    final currentSeconds = _position.inMilliseconds
        .clamp(0, maxSeconds.toInt())
        .toDouble();

    return Semantics(
      label: audioAlt.isNotEmpty ? 'Audio: $audioAlt' : 'Audio',
      child: Padding(
        padding: const EdgeInsets.symmetric(vertical: 2),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: <Widget>[
            Container(
              decoration: BoxDecoration(
                color: theme.colorScheme.surfaceContainerHighest.withValues(
                  alpha: 0.18,
                ),
                borderRadius: BorderRadius.circular(12),
              ),
              padding: const EdgeInsets.symmetric(horizontal: 10, vertical: 8),
              child: Row(
                children: <Widget>[
                  MessagePressShieldRegion(
                    child: IconButton(
                      onPressed: _failed ? openLink : _togglePlayback,
                      icon: Icon(
                        _failed
                            ? Icons.music_off
                            : (_isPlaying ? Icons.pause : Icons.play_arrow),
                      ),
                      tooltip: _failed
                          ? 'Open'
                          : (_isPlaying ? 'Pause' : 'Play'),
                    ),
                  ),
                  Expanded(
                    child: MessagePressShieldRegion(
                      child: Slider(
                        value: currentSeconds,
                        min: 0,
                        max: maxSeconds,
                        onChanged: _failed ? null : _seek,
                      ),
                    ),
                  ),
                ],
              ),
            ),
            if (audioAlt.isNotEmpty)
              Padding(
                padding: const EdgeInsets.symmetric(horizontal: 2, vertical: 1),
                child: Text(
                  audioAlt,
                  textAlign: TextAlign.center,
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                  style: theme.textTheme.bodySmall?.copyWith(
                    color: theme.colorScheme.onSurfaceVariant.withValues(
                      alpha: 0.7,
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
