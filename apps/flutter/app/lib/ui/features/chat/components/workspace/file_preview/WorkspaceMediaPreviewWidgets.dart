// ignore_for_file: file_names

import 'dart:async';

import 'package:audioplayers/audioplayers.dart';
import 'package:flutter/material.dart';
import 'package:video_player/video_player.dart';
import 'package:operit_ui/operit_ui.dart' show OperitFontWeight;

import '../../../../../../l10n/AppLocalization.dart';

import 'WorkspaceMediaSource.dart';

/// Owns a player URL for exactly one mounted file, including pending opens.
class WorkspaceMediaPreview extends StatefulWidget {
  const WorkspaceMediaPreview({
    super.key,
    required this.open,
    required this.title,
    required this.video,
    required this.error,
  });

  final Future<WorkspaceMediaSource> Function() open;
  final String title;
  final bool video;
  final Widget Function(Object error) error;

  @override
  State<WorkspaceMediaPreview> createState() => _WorkspaceMediaPreviewState();
}

class _WorkspaceMediaPreviewState extends State<WorkspaceMediaPreview> {
  late final Future<WorkspaceMediaSource> _source;
  WorkspaceMediaSource? _active;

  /// Starts one bounded read for this file identity.
  @override
  void initState() {
    super.initState();
    _source = widget.open().then((source) {
      if (mounted) {
        _active = source;
      } else {
        unawaited(source.close());
      }
      return source;
    });
  }

  /// Cancels any outstanding HTTP response as the tab closes.
  @override
  void dispose() {
    unawaited(_active?.close());
    super.dispose();
  }

  /// Hands the same seekable URL to either platform player.
  @override
  Widget build(BuildContext context) => FutureBuilder<WorkspaceMediaSource>(
    future: _source,
    builder: (context, snapshot) {
      if (snapshot.hasError) return widget.error(snapshot.error!);
      final source = snapshot.data;
      if (source == null) {
        return const Center(child: CircularProgressIndicator());
      }
      return widget.video
          ? WorkspaceVideoPreview(uri: source.uri)
          : WorkspaceAudioPreview(uri: source.uri, title: widget.title);
    },
  );
}

class WorkspaceAudioPreview extends StatefulWidget {
  const WorkspaceAudioPreview({
    super.key,
    required this.uri,
    required this.title,
  });

  final Uri uri;
  final String title;

  @override
  State<WorkspaceAudioPreview> createState() => _WorkspaceAudioPreviewState();
}

class _WorkspaceAudioPreviewState extends State<WorkspaceAudioPreview> {
  final AudioPlayer _player = AudioPlayer();
  PlayerState _state = PlayerState.stopped;
  Duration _position = Duration.zero;
  Duration _duration = Duration.zero;

  @override
  void initState() {
    super.initState();
    _player.onPlayerStateChanged.listen((state) {
      if (mounted) {
        setState(() => _state = state);
      }
    });
    _player.onPositionChanged.listen((position) {
      if (mounted) {
        setState(() => _position = position);
      }
    });
    _player.onDurationChanged.listen((duration) {
      if (mounted) {
        setState(() => _duration = duration);
      }
    });
    unawaited(_prepare());
  }

  Object? _error;

  /// Keeps preparation failures on the affected preview.
  Future<void> _prepare() async {
    try {
      await _player.setSourceUrl(widget.uri.toString());
    } catch (error) {
      if (mounted) setState(() => _error = error);
    }
  }

  @override
  void dispose() {
    _player.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    if (_error != null) return Center(child: Text(_error.toString()));
    final theme = Theme.of(context);
    final playing = _state == PlayerState.playing;
    return Center(
      child: Padding(
        padding: const EdgeInsets.all(24),
        child: ConstrainedBox(
          constraints: const BoxConstraints(maxWidth: 420),
          child: Column(
            mainAxisSize: MainAxisSize.min,
            children: <Widget>[
              Icon(
                Icons.audio_file_outlined,
                size: 54,
                color: theme.colorScheme.primary,
              ),
              const SizedBox(height: 14),
              Text(
                widget.title,
                maxLines: 2,
                overflow: TextOverflow.ellipsis,
                textAlign: TextAlign.center,
                style: theme.textTheme.titleMedium?.copyWith(
                  color: theme.colorScheme.onSurface,
                  fontWeight: OperitFontWeight.bold,
                ),
              ),
              const SizedBox(height: 18),
              _PlaybackProgressSlider(
                label: context.l10n.audioPreview,
                position: _position,
                duration: _duration,
                onSeek: _player.seek,
              ),
              Row(
                mainAxisAlignment: MainAxisAlignment.center,
                children: <Widget>[
                  Text(_formatDuration(_position)),
                  const SizedBox(width: 14),
                  IconButton.filled(
                    tooltip: playing
                        ? context.l10n.pause
                        : context.l10n.resume,
                    onPressed: () {
                      if (playing) {
                        _player.pause();
                      } else {
                        _player.resume();
                      }
                    },
                    icon: Icon(playing ? Icons.pause : Icons.play_arrow),
                  ),
                  const SizedBox(width: 14),
                  Text(_formatDuration(_duration)),
                ],
              ),
            ],
          ),
        ),
      ),
    );
  }
}

class WorkspaceVideoPreview extends StatefulWidget {
  const WorkspaceVideoPreview({super.key, required this.uri});

  final Uri uri;

  @override
  State<WorkspaceVideoPreview> createState() => _WorkspaceVideoPreviewState();
}

class _WorkspaceVideoPreviewState extends State<WorkspaceVideoPreview> {
  late final VideoPlayerController _controller;
  late final Future<void> _initialized;

  /// Retains the controller before initialization so even pending opens can close.
  @override
  void initState() {
    super.initState();
    _controller = VideoPlayerController.networkUrl(widget.uri);
    _initialized = _controller.initialize();
  }

  /// Releases the player when the preview closes.
  @override
  void dispose() {
    unawaited(_controller.dispose());
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    return FutureBuilder<void>(
      future: _initialized,
      builder: (context, snapshot) {
        if (snapshot.connectionState != ConnectionState.done) {
          return const Center(child: CircularProgressIndicator());
        }
        if (snapshot.hasError) {
          return Center(child: Text(snapshot.error.toString()));
        }
        final controller = _controller;
        return Center(
          child: ConstrainedBox(
            constraints: const BoxConstraints(maxWidth: 900),
            child: AspectRatio(
              aspectRatio: controller.value.aspectRatio,
              child: Stack(
                alignment: Alignment.center,
                children: <Widget>[
                  VideoPlayer(controller),
                  AnimatedBuilder(
                    animation: controller,
                    builder: (context, child) {
                      return IconButton.filled(
                        tooltip: controller.value.isPlaying
                            ? context.l10n.pause
                            : context.l10n.resume,
                        onPressed: () {
                          if (controller.value.isPlaying) {
                            controller.pause();
                          } else {
                            controller.play();
                          }
                        },
                        icon: Icon(
                          controller.value.isPlaying
                              ? Icons.pause
                              : Icons.play_arrow,
                        ),
                      );
                    },
                  ),
                  Positioned(
                    left: 12,
                    right: 12,
                    bottom: 8,
                    child: AnimatedBuilder(
                      animation: controller,
                      builder: (context, child) => _PlaybackProgressSlider(
                        label: context.l10n.videoPreview,
                        position: controller.value.position,
                        duration: controller.value.duration,
                        onSeek: controller.seekTo,
                      ),
                    ),
                  ),
                ],
              ),
            ),
          ),
        );
      },
    );
  }
}

/// Audio and video share a standard adjustable control with time values.
class _PlaybackProgressSlider extends StatelessWidget {
  const _PlaybackProgressSlider({
    required this.label,
    required this.position,
    required this.duration,
    required this.onSeek,
  });

  final String label;
  final Duration position;
  final Duration duration;
  final ValueChanged<Duration> onSeek;

  @override
  Widget build(BuildContext context) {
    final durationMs = duration.inMilliseconds;
    return Slider(
      label: label,
      value: position.inMilliseconds
          .clamp(0, durationMs > 0 ? durationMs : 0)
          .toDouble(),
      max: durationMs > 0 ? durationMs.toDouble() : 1,
      semanticFormatterCallback: (value) {
        final positionLabel = _formatDuration(
          Duration(milliseconds: value.round()),
        );
        return '$positionLabel / ${_formatDuration(duration)}';
      },
      onChanged: durationMs > 0
          ? (value) => onSeek(Duration(milliseconds: value.round()))
          : null,
    );
  }
}

String _formatDuration(Duration duration) {
  final minutes = duration.inMinutes.remainder(60).toString().padLeft(2, '0');
  final seconds = duration.inSeconds.remainder(60).toString().padLeft(2, '0');
  final hours = duration.inHours;
  if (hours > 0) {
    return '$hours:$minutes:$seconds';
  }
  return '$minutes:$seconds';
}
