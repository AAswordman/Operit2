// ignore_for_file: file_names
import 'dart:async';
import 'dart:typed_data';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart' show PlatformException;
import 'package:video_player/video_player.dart';

import '../../../core/logging/ClientLogger.dart';
import '../../../core/proxy/generated/CoreProxyClients.g.dart';
import '../chat/components/workspace/file_preview/WorkspaceVideoControllerFactory.dart';
import 'MossChrome.dart';

enum MossMotion {
  portrait('形象', 'Portrait'),
  idle('待机', 'Idle'),
  greeting('问候', 'Greeting'),
  thinking('思考', 'Thinking'),
  complete('完成', 'Done');

  const MossMotion(this.zh, this.en);
  final String zh;
  final String en;
  String label(BuildContext context) =>
      Localizations.localeOf(context).languageCode == 'zh' ? zh : en;
}

/// Per mounted identity. Only activity transitions cause a media switch.
class MossAvatarController extends ChangeNotifier {
  MossAvatarController(this.clients) {
    _changes(clients).addListener(_reload);
  }
  static final _signals = Expando<ValueNotifier<int>>();
  static ValueNotifier<int> _changes(GeneratedCoreProxyClients clients) =>
      _signals[clients.bridge] ??= ValueNotifier<int>(0);
  static void invalidate(GeneratedCoreProxyClients clients) =>
      _changes(clients).value++;
  void _reload() => unawaited(refresh());

  final GeneratedCoreProxyClients clients;
  Map _active = const {};
  Map _pending = const {};
  int _request = 0;
  bool _disposed = false;
  bool _busy = false;
  bool _queued = false;
  bool _dashboard = false;
  bool _enabled = false;
  Timer? _timer;
  Timer? _motionPoll;
  Map? _job;

  Map? get motionJob => _job;
  bool get creatingMotion =>
      _job?['phase'] == 'planning' || _job?['phase'] == 'rendering';

  String? portraitSource({required bool showOriginal}) {
    final source = showOriginal
        ? active(MossMotion.portrait)
        : pending(MossMotion.portrait) ?? active(MossMotion.portrait);
    if (source == null || !RegExp(r'\.(png|jpg|webp)$').hasMatch(source)) {
      return null;
    }
    return source;
  }

  MossMotion _motion = MossMotion.greeting;
  Object? error;

  MossMotion get motion => _motion;
  bool get dashboard => _dashboard;
  bool get enabled => _enabled;
  bool get hasDraft => _pending.isNotEmpty;
  String? active(MossMotion slot) => _active[slot.name] as String?;
  String? pending(MossMotion slot) => _pending[slot.name] as String?;
  String? get current =>
      active(_motion) ?? active(MossMotion.idle) ?? active(MossMotion.portrait);
  MossMotion? get firstDraft {
    for (final slot in MossMotion.values) {
      if (pending(slot) != null) return slot;
    }
    return null;
  }

  void setDashboard(bool visible) {
    if (_disposed) return;
    _dashboard = visible;
    notifyListeners();
  }

  void start() {
    unawaited(refresh());
    _settle();
  }

  void _settle() {
    _timer?.cancel();
    _timer = Timer(const Duration(seconds: 5), () {
      _motion = MossMotion.idle;
      notifyListeners();
    });
  }

  void reportActivity(bool busy) {
    if (_busy == busy || _disposed) return;
    _busy = busy;
    if (_queued) return;
    _queued = true;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (_disposed) return;
      _queued = false;
      _timer?.cancel();
      _motion = _busy ? MossMotion.thinking : MossMotion.complete;
      if (!_busy) {
        _settle();
        unawaited(refresh());
      }
      notifyListeners();
    });
  }

  Future<void> refresh() async {
    final revision = ++_request;
    try {
      final result = await clients.application.mossAvatar(
        command: {'kind': 'status'},
      );
      if (!_disposed && revision == _request) update(result);
    } catch (e) {
      if (!_disposed && revision == _request) {
        error = e;
        notifyListeners();
      }
    }
  }

  void update(Object? result) {
    if (_disposed) return;
    final state = result as Map;
    _request++;
    _enabled = state['enabled'] == true;
    _active = state['active'] as Map;
    _pending = state['pending'] as Map;
    if (state.containsKey('motionJob')) {
      _job = state['motionJob'] as Map?;
      _motionPoll?.cancel();
      if (creatingMotion) {
        _motionPoll = Timer(const Duration(seconds: 2), refresh);
      }
    }
    error = null;
    notifyListeners();
  }

  @override
  void dispose() {
    _disposed = true;
    _changes(clients).removeListener(_reload);
    _motionPoll?.cancel();
    _timer?.cancel();
    super.dispose();
  }
}

class MossWelcomeAvatar extends StatefulWidget {
  const MossWelcomeAvatar({
    super.key,
    required this.clients,
    required this.size,
  });
  final GeneratedCoreProxyClients clients;
  final double size;
  @override
  State<MossWelcomeAvatar> createState() => _MossWelcomeAvatarState();
}

class _MossWelcomeAvatarState extends State<MossWelcomeAvatar> {
  late MossAvatarController controller = MossAvatarController(widget.clients)
    ..start();

  @override
  void didUpdateWidget(MossWelcomeAvatar oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.clients.bridge != widget.clients.bridge) {
      controller.dispose();
      controller = MossAvatarController(widget.clients)..start();
    }
  }

  @override
  void dispose() {
    controller.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) =>
      MossAvatarSlot(controller: controller, size: widget.size);
}

class MossAvatarSlot extends StatelessWidget {
  const MossAvatarSlot({
    super.key,
    required this.controller,
    required this.size,
  });
  final MossAvatarController controller;
  final double size;

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: controller,
    builder: (context, _) => Stack(
      clipBehavior: Clip.none,
      children: [
        AvatarMedia(
          clients: controller.clients,
          asset: controller.enabled ? controller.current : null,
          size: size,
          paused: controller.dashboard,
        ),
        if (controller.hasDraft)
          PositionedDirectional(
            end: 0,
            top: 0,
            child: DecoratedBox(
              decoration: BoxDecoration(
                color: const Color(0xffffc878),
                shape: BoxShape.circle,
                border: Border.all(
                  color: MossChrome.of(context).canvas,
                  width: 1.5,
                ),
              ),
              child: const SizedBox.square(dimension: 10),
            ),
          ),
      ],
    ),
  );
}

class AvatarMedia extends StatelessWidget {
  const AvatarMedia({
    super.key,
    required this.clients,
    required this.asset,
    required this.size,
    this.paused = false,
    this.preview = false,
    this.onReady,
    this.onFailed,
  });
  final GeneratedCoreProxyClients clients;
  final String? asset;
  final double size;
  final bool paused;
  final bool preview;
  final ValueChanged<String>? onReady;
  final ValueChanged<String>? onFailed;

  @override
  Widget build(BuildContext context) {
    final palette = MossChrome.of(context);
    final enabled =
        !paused &&
        TickerMode.valuesOf(context).enabled &&
        (preview || !MediaQuery.disableAnimationsOf(context));
    return SizedBox.square(
      dimension: size,
      child: DecoratedBox(
        decoration: BoxDecoration(
          shape: BoxShape.circle,
          gradient: LinearGradient(
            begin: Alignment.topLeft,
            end: Alignment.bottomRight,
            colors: [palette.selected, palette.composer],
          ),
          border: Border.all(color: palette.accent.withValues(alpha: .26)),
        ),
        child: Padding(
          padding: EdgeInsets.all(size > 60 ? 3 : 1),
          child: ClipOval(
            child: asset == null
                ? Icon(
                    Icons.auto_awesome_rounded,
                    color: palette.accent,
                    size: size * .38,
                  )
                : _Asset(
                    key: ValueKey((clients.bridge, asset)),
                    clients: clients,
                    asset: asset!,
                    play: enabled,
                    size: size,
                    onReady: onReady,
                    onFailed: onFailed,
                  ),
          ),
        ),
      ),
    );
  }
}

class _Asset extends StatefulWidget {
  const _Asset({
    super.key,
    required this.asset,
    required this.clients,
    required this.play,
    required this.size,
    required this.onReady,
    required this.onFailed,
  });
  final String asset;
  final GeneratedCoreProxyClients clients;
  final bool play;
  final ValueChanged<String>? onReady;
  final ValueChanged<String>? onFailed;
  final double size;
  @override
  State<_Asset> createState() => _AssetState();
}

class _AssetState extends State<_Asset> with WidgetsBindingObserver {
  WorkspaceVideoControllerHandle? _video;
  Uint8List? _image;
  bool _failed = false;
  bool _foreground = true;
  bool _ready = false;

  void _decoded() {
    if (_ready) return;
    _ready = true;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted && !_failed) widget.onReady?.call(widget.asset);
    });
  }

  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addObserver(this);
    unawaited(_load());
  }

  void _fail(Object error) {
    if (!mounted || _failed) return;
    final code = error is PlatformException ? error.code : error.runtimeType;
    ClientLogger.w('Cannot display avatar media ($code)', tag: 'MossAvatar');
    setState(() => _failed = true);
    widget.onFailed?.call(widget.asset);
  }

  void _checkPlayback() {
    final value = _video?.controller.value;
    if (value != null && value.hasError) {
      _fail(StateError('Video player reported an error'));
    }
  }

  int get _mediaPixels => (widget.size * MediaQuery.devicePixelRatioOf(context))
      .ceil()
      .clamp(96, 640)
      .toInt();

  Future<void> _load() async {
    try {
      final bytes = await widget.clients.application.mossAvatarBytes(
        asset: widget.asset,
      );
      if (!mounted) return;
      if (!widget.asset.endsWith('.mp4') && !widget.asset.endsWith('.webm')) {
        setState(() => _image = bytes);
        return;
      }
      final handle = await createWorkspaceVideoController(
        bytes,
        widget.asset,
        silentPreviewPixels: _mediaPixels,
      );
      if (!mounted) {
        await _release(handle);
        return;
      }
      _video = handle;
      handle.controller.addListener(_checkPlayback);
      await handle.controller.setVolume(0);
      if (!mounted) return;
      await handle.controller.setLooping(true);
      if (!mounted) return;
      setState(() {});
      await _sync();
      if (mounted && !_failed) _decoded();
    } catch (error) {
      _fail(error);
    }
  }

  Future<void> _sync() async {
    final controller = _video?.controller;
    if (controller == null || _failed) return;
    try {
      final shouldPlay = widget.play && _foreground;
      if (controller.value.isPlaying == shouldPlay) return;
      if (shouldPlay) {
        await controller.play();
      } else {
        await controller.pause();
      }
    } catch (error) {
      _fail(error);
    }
  }

  @override
  void didChangeAppLifecycleState(AppLifecycleState state) {
    _foreground = state == AppLifecycleState.resumed;
    unawaited(_sync());
  }

  @override
  void didUpdateWidget(_Asset oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (widget.play != oldWidget.play) unawaited(_sync());
  }

  static Future<void> _release(WorkspaceVideoControllerHandle handle) async {
    await handle.controller.dispose();
    await handle.disposeSource();
  }

  @override
  void dispose() {
    WidgetsBinding.instance.removeObserver(this);
    if (_video case final video?) {
      video.controller.removeListener(_checkPlayback);
      unawaited(_release(video));
    }
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final error = Icon(
      Icons.broken_image_outlined,
      size: widget.size * .32,
      color: MossChrome.of(context).muted,
    );
    if (_failed) return error;
    if (_image case final image?) {
      return TickerMode(
        enabled: widget.play,
        child: Image.memory(
          image,
          fit: BoxFit.cover,
          frameBuilder: (_, child, frame, _) {
            if (frame != null) _decoded();
            return child;
          },
          cacheWidth: _mediaPixels,
          errorBuilder: (_, exception, _) {
            WidgetsBinding.instance.addPostFrameCallback(
              (_) => _fail(exception),
            );
            return error;
          },
        ),
      );
    }
    final video = _video?.controller;
    if (video == null) return const SizedBox.expand();
    return FittedBox(
      fit: BoxFit.cover,
      child: SizedBox.fromSize(
        size: video.value.size,
        child: VideoPlayer(video),
      ),
    );
  }
}
