// ignore_for_file: file_names

import 'dart:async';

import 'package:audioplayers/audioplayers.dart';
import 'package:flutter/material.dart';

import '../../../core/logging/ClientLogger.dart';
import '../interactions/MessagePressShield.dart';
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
  StreamSubscription<Duration>? _durationSubscription;
  StreamSubscription<Duration>? _positionSubscription;
  StreamSubscription<PlayerState>? _stateSubscription;
  Duration _duration = Duration.zero;
  Duration _position = Duration.zero;
  PlayerState _playerState = PlayerState.stopped;
  bool _failed = false;

  bool get _isPlaying => _playerState == PlayerState.playing;

  @override
  void initState() {
    super.initState();
    _player = AudioPlayer();
    unawaited(_setSource(extractMarkdownImageUrl(widget.audioMarkdown)));
    _durationSubscription = _player.onDurationChanged.listen((duration) {
      if (mounted) {
        setState(() => _duration = duration);
      }
    });
    _positionSubscription = _player.onPositionChanged.listen((position) {
      if (mounted) {
        setState(() => _position = position);
      }
    });
    _stateSubscription = _player.onPlayerStateChanged.listen((state) {
      if (mounted) {
        setState(() => _playerState = state);
      }
    });
  }

  /// Resolves and prepares the audio resource owned by this message.
  Future<void> _setSource(String audioUrl) async {
    try {
      final source = await openMarkdownMedia(audioUrl, widget.scope);
      if (!mounted) {
        await source.close();
        return;
      }
      _source = source;
      await _player.setSourceUrl(source.uri.toString());
    } catch (error, stackTrace) {
      await _source?.close();
      _source = null;
      ClientLogger.w(
        'Cannot load markdown audio: $audioUrl',
        tag: 'MarkdownAudio',
        error: error,
        stackTrace: stackTrace,
      );
      if (mounted) {
        setState(() {
          _failed = true;
        });
      }
    }
  }

  @override
  void dispose() {
    unawaited(_source?.close());
    unawaited(_durationSubscription?.cancel());
    unawaited(_positionSubscription?.cancel());
    unawaited(_stateSubscription?.cancel());
    unawaited(_player.dispose());
    super.dispose();
  }

  Future<void> _togglePlayback() async {
    if (_failed) {
      return;
    }
    try {
      if (_isPlaying) {
        await _player.pause();
      } else {
        await _player.resume();
      }
    } catch (error, stackTrace) {
      ClientLogger.w(
        'Cannot play markdown audio',
        tag: 'MarkdownAudio',
        error: error,
        stackTrace: stackTrace,
      );
      if (mounted) {
        setState(() {
          _failed = true;
        });
      }
    }
  }

  @override
  Widget build(BuildContext context) {
    final audioAlt = extractMarkdownImageAlt(widget.audioMarkdown);
    final audioUrl = extractMarkdownImageUrl(widget.audioMarkdown);
    final theme = Theme.of(context);
    final maxSeconds = _duration.inMilliseconds <= 0
        ? 1.0
        : _duration.inMilliseconds.toDouble();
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
                      onPressed: _failed
                          ? () => activateMarkdownLink(audioUrl, null)
                          : _togglePlayback,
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
                        onChanged: _failed
                            ? null
                            : (value) {
                                unawaited(
                                  _player.seek(
                                    Duration(milliseconds: value.toInt()),
                                  ),
                                );
                              },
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
