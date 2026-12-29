// ignore_for_file: file_names
import 'dart:async';
import 'package:file_selector/file_selector.dart';
import 'package:flutter/material.dart';

import 'MossAvatar.dart';
import 'MossChrome.dart';
import 'MossPress.dart';
import 'MossScheduleDialog.dart';
import 'MossSetup.dart';
import 'MossSidebar.dart';

enum _Destination { setup, tasks, devices }

Future<void> showMossDashboard(
  BuildContext context,
  MossAvatarController controller,
  String title,
  VoidCallback onDevices,
) async {
  controller.setDashboard(true);
  unawaited(controller.refresh());
  final compact = MediaQuery.sizeOf(context).width < 600;
  final reduce = MediaQuery.disableAnimationsOf(context);
  _Destination? route;
  try {
    route = await Navigator.of(context, rootNavigator: true).push<_Destination>(
      RawDialogRoute<_Destination>(
        barrierColor: const Color(0x63030711),
        barrierLabel: MaterialLocalizations.of(
          context,
        ).modalBarrierDismissLabel,
        transitionDuration: reduce
            ? Duration.zero
            : const Duration(milliseconds: 230),
        transitionBuilder: (_, animation, _, child) {
          final ease = animation.drive(CurveTween(curve: Curves.easeOutCubic));
          return FadeTransition(
            opacity: ease,
            child: SlideTransition(
              position: Tween(
                begin: Offset(0, compact ? .1 : -.035),
                end: Offset.zero,
              ).animate(ease),
              child: child,
            ),
          );
        },
        pageBuilder: (dialog, _, _) => SafeArea(
          child: AnimatedPadding(
            duration: reduce
                ? Duration.zero
                : const Duration(milliseconds: 160),
            padding: EdgeInsets.fromLTRB(
              compact ? 8 : 20,
              compact ? 8 : 28,
              compact ? 8 : 20,
              MediaQuery.viewInsetsOf(dialog).bottom + 8,
            ),
            child: Align(
              alignment: compact ? Alignment.bottomCenter : Alignment.topCenter,
              child: ConstrainedBox(
                constraints: const BoxConstraints(maxWidth: 484),
                child: _Dashboard(controller: controller, title: title),
              ),
            ),
          ),
        ),
      ),
    );
  } finally {
    controller.setDashboard(false);
  }
  if (!context.mounted) return;
  switch (route) {
    case _Destination.setup:
      await showMossSetup(context, controller.clients);
    case _Destination.tasks:
      await openMossScheduleDialog(context, clients: controller.clients);
    case _Destination.devices:
      onDevices();
    case null:
      break;
  }
}

class _Dashboard extends StatefulWidget {
  const _Dashboard({required this.controller, required this.title});
  final MossAvatarController controller;
  final String title;
  @override
  State<_Dashboard> createState() => _DashboardState();
}

class _DashboardState extends State<_Dashboard> {
  MossAvatarController get avatar => widget.controller;
  MossChrome get palette => MossChrome.of(context);
  final _prompt = TextEditingController();
  MossMotion? _selected;
  bool _editing = false;
  bool _working = false;
  bool _applied = false;
  String? _ready;
  String? _failedAsset;
  int _playbackAttempt = 0;
  Object? _error;

  String tr(String zh, String en) =>
      Localizations.localeOf(context).languageCode == 'zh' ? zh : en;

  @override
  void dispose() {
    _prompt.dispose();
    super.dispose();
  }

  Future<void> _run(Future<Object?> Function() operation) async {
    if (_working) return;
    final controller = avatar;
    setState(() {
      _working = true;
      _error = null;
    });
    try {
      final result = await operation();
      if (result != null) controller.update(result);
      if (mounted) setState(() => _applied = false);
    } catch (error) {
      if (mounted) setState(() => _error = error);
      await controller.refresh();
    } finally {
      if (mounted) setState(() => _working = false);
    }
  }

  Future<void> _pick(MossMotion slot) => _run(() async {
    const input = XTypeGroup(
      label: 'MOSS',
      extensions: ['gif', 'webp', 'jpg', 'jpeg', 'png', 'mp4', 'webm'],
      mimeTypes: [
        'image/gif',
        'image/webp',
        'image/jpeg',
        'image/png',
        'video/mp4',
        'video/webm',
      ],
      uniformTypeIdentifiers: ['public.image', 'public.movie'],
      webWildCards: ['image/*', 'video/*'],
    );
    final file = await openFile(acceptedTypeGroups: [input]);
    if (file == null || !mounted) return null;
    final length = await file.length();
    if (!mounted) return null;
    final limit =
        RegExp(r'\.(mp4|webm)$', caseSensitive: false).hasMatch(file.name)
        ? 64
        : 16;
    if (length > limit * 1024 * 1024) {
      throw FormatException(
        tr('请选择 $limit MiB 以内的文件', 'Choose a file under $limit MiB'),
      );
    }
    final client = avatar.clients.application;
    final bytes = await file.readAsBytes();
    return client.importMossAvatar(slot: slot.name, bytes: bytes);
  });

  Future<void> _command(
    String kind,
    MossMotion slot, {
    String? asset,
    String? reference,
    String? format,
    String? job,
  }) => _run(
    () => avatar.clients.application.mossAvatar(
      command: {
        'kind': kind,
        'slot': kind == 'animate' && slot == MossMotion.portrait
            ? 'set'
            : slot.name,
        'asset': ?asset,
        if (kind == 'generate' || kind == 'animate')
          'prompt': _prompt.text.trim(),
        'format': ?format,
        'job': ?job,
        'reference': ?reference,
      },
    ),
  );

  void _select(MossMotion slot) {
    setState(() {
      _selected = slot;
      _applied = false;
      _error = null;
      _prompt.clear();
    });
  }

  Widget _pill(
    String label,
    VoidCallback? tap, {
    bool primary = false,
    IconData? icon,
    bool active = false,
  }) {
    final color = primary
        ? palette.canvas
        : active
        ? palette.onSelected
        : palette.ink;
    return MossPress(
      onTap: _working ? null : tap,
      label: label,
      selected: active,
      minimumSize: 38,
      child: DecoratedBox(
        decoration: BoxDecoration(
          color: primary
              ? palette.accent
              : active
              ? palette.selected
              : palette.ink.withValues(alpha: .055),
          borderRadius: BorderRadius.circular(24),
          border: Border.all(
            color: active
                ? palette.accent.withValues(alpha: .52)
                : palette.edge,
          ),
        ),
        child: Padding(
          padding: const EdgeInsets.symmetric(horizontal: 13, vertical: 9),
          child: Row(
            mainAxisSize: MainAxisSize.min,
            mainAxisAlignment: MainAxisAlignment.center,
            children: [
              if (icon != null) ...[
                Icon(icon, color: color, size: 15),
                const SizedBox(width: 5),
              ],
              Flexible(
                child: Text(
                  label,
                  style: TextStyle(
                    color: color,
                    fontSize: 13,
                    fontWeight: FontWeight.w600,
                  ),
                ),
              ),
            ],
          ),
        ),
      ),
    );
  }

  Widget _link(String title, Widget symbol, VoidCallback onTap) => MossPress(
    label: title,
    onTap: _working ? null : onTap,
    child: Padding(
      padding: const EdgeInsets.symmetric(horizontal: 12, vertical: 14),
      child: Row(
        children: [
          symbol,
          const SizedBox(width: 12),
          Expanded(
            child: Text(
              title,
              style: TextStyle(
                fontSize: 14,
                color: palette.ink,
                fontWeight: FontWeight.w600,
              ),
            ),
          ),
          Icon(Icons.chevron_right_rounded, size: 18, color: palette.muted),
        ],
      ),
    ),
  );

  Widget _motionStatus(Map job) {
    final id = job['id'] as String;
    final count = '${job['finished']}/${job['total']}';
    final action = MossMotion.values
        .where((m) => m.name == job['slot'])
        .firstOrNull;
    final phase = job['phase'];
    final text = switch (phase) {
      'planning' => tr(
        '正在看图，设计角色动作…',
        'Studying the image and planning movement…',
      ),
      'rendering' => tr(
        '正在制作${action?.label(context) ?? ''} · $count',
        'Creating ${action?.label(context) ?? ''} · $count',
      ),
      'failed' => tr(
        '已完成 $count · ${job['error']}',
        'Finished $count · ${job['error']}',
      ),
      'cancelled' => tr('已停止 · 已完成 $count', 'Stopped · Finished $count'),
      _ => tr('动作已生成 · $count', 'Motion ready · $count'),
    };
    return Padding(
      padding: const EdgeInsets.only(top: 12),
      child: Column(
        children: [
          Text(
            text,
            textAlign: TextAlign.center,
            style: TextStyle(
              fontSize: 13,
              color: phase == 'failed' ? palette.attention : palette.accent,
            ),
          ),
          if (avatar.creatingMotion)
            _pill(
              tr('停止制作', 'Stop'),
              () => _command('cancelMotion', MossMotion.portrait, job: id),
            ),
        ],
      ),
    );
  }

  Widget _editor(MossMotion slot, String? active, String? draft) {
    final portrait = slot == MossMotion.portrait;
    final source = avatar.portraitSource(showOriginal: portrait && _applied);
    final canReference = source != null;
    final count = portrait
        ? MossMotion.values
              .where(
                (s) => s != MossMotion.portrait && avatar.pending(s) == null,
              )
              .length
        : 1;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        const SizedBox(height: 14),
        DecoratedBox(
          decoration: BoxDecoration(
            color: palette.canvas.withValues(alpha: .68),
            borderRadius: BorderRadius.circular(18),
            border: Border.all(color: palette.edge),
          ),
          child: TextField(
            controller: _prompt,
            enabled: !_working,
            style: TextStyle(fontSize: 14, color: palette.ink),
            minLines: 1,
            maxLines: 3,
            decoration: InputDecoration(
              contentPadding: const EdgeInsets.symmetric(
                horizontal: 15,
                vertical: 12,
              ),
              border: InputBorder.none,
              hintText: portrait
                  ? tr(
                      '描述形象，或上传参考图',
                      'Describe a portrait or upload a reference',
                    )
                  : tr('补充动作细节，可留空', 'Additional motion details (optional)'),
              hintStyle: TextStyle(color: palette.muted, fontSize: 13),
            ),
          ),
        ),
        const SizedBox(height: 12),
        Wrap(
          alignment: WrapAlignment.center,
          spacing: 7,
          runSpacing: 8,
          children: [
            _pill(
              tr('导入素材', 'Import'),
              () => _pick(slot),
              icon: Icons.add_photo_alternate_outlined,
            ),
            if (portrait)
              _pill(
                tr('生成形象', 'Generate image'),
                () {
                  if (!canReference && _prompt.text.trim().isEmpty) {
                    setState(
                      () => _error = tr(
                        '请先输入形象描述或上传参考图',
                        'Add a description or reference first',
                      ),
                    );
                    return;
                  }
                  _command(
                    'generate',
                    slot,
                    reference: canReference ? source : null,
                  );
                },
                icon: Icons.auto_awesome_outlined,
                primary: draft == null,
              ),
            if (canReference && count > 0 && !avatar.creatingMotion) ...[
              _pill(
                portrait
                    ? tr('生成 $count 个动图', 'Create $count GIFs')
                    : tr('生成动图', 'Create GIF'),
                () =>
                    _command('animate', slot, reference: source, format: 'gif'),
                icon: Icons.gif_box_outlined,
                primary: true,
              ),
              _pill(
                portrait
                    ? tr('生成 $count 个视频', 'Create $count videos')
                    : tr('生成视频', 'Create video'),
                () => _command(
                  'animate',
                  slot,
                  reference: source,
                  format: 'video',
                ),
                icon: Icons.movie_outlined,
              ),
            ],
            if (active != null && draft == null)
              _pill(
                tr('移除', 'Remove'),
                () => _command('remove', slot, asset: active),
              ),
          ],
        ),
        const SizedBox(height: 10),
        Text(
          canReference
              ? tr(
                  '动作描述可留空。聊天模型看图编排，原图会发给所选生成模型。动图需 GPT Image 2.6。'
                      '${portrait ? '整套制作会跳过已有预览的动作。' : ''}',
                  'The chat model plans motion from this picture and the generator receives it too. GIFs require GPT Image 2.6.'
                      '${portrait ? ' Existing previews are skipped.' : ''}',
                )
              : tr(
                  '在「形象」导入 PNG、JPEG 或 WebP，即可自动制作动作。也可导入现成的 GIF 或视频。',
                  'Import a PNG, JPEG or WebP portrait to animate it, or use a ready-made GIF or video.',
                ),
          textAlign: TextAlign.center,
          style: TextStyle(fontSize: 12, height: 1.5, color: palette.muted),
        ),
      ],
    );
  }

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: avatar,
    builder: (context, _) {
      final slot = _selected ?? avatar.firstDraft ?? avatar.motion;
      final draft = avatar.pending(slot);
      final active = avatar.active(slot);
      final preview = !_applied && draft != null;
      final isUnmadeMotion =
          _editing &&
          slot != MossMotion.portrait &&
          active == null &&
          draft == null;
      final reference = isUnmadeMotion
          ? avatar.portraitSource(showOriginal: false)
          : null;
      final displayed = preview ? draft : reference ?? active ?? avatar.current;
      final status = switch (avatar.motion) {
        MossMotion.thinking => tr('正在思考', 'Thinking'),
        MossMotion.greeting => tr('向你问好', 'Greeting'),
        MossMotion.complete => tr('已完成回复', 'Reply ready'),
        _ => tr('待机中', 'Idle'),
      };
      final displayLabel = switch ((preview, _selected, active)) {
        (true, _, _) => tr('待确认 · ${slot.zh}', 'Preview · ${slot.en}'),
        (_, null, _) => status,
        (_, _, null) when reference != null => tr(
          '参考图 · ${slot.zh}',
          'Reference · ${slot.en}',
        ),
        (_, _, null) => tr('尚未设置 · ${slot.zh}', 'Not set · ${slot.en}'),
        _ => tr('已应用 · ${slot.zh}', 'Applied · ${slot.en}'),
      };
      final error = _error ?? avatar.error;
      return Material(
        color: palette.file,
        borderRadius: BorderRadius.circular(30),
        clipBehavior: Clip.antiAlias,
        child: DecoratedBox(
          decoration: BoxDecoration(
            borderRadius: BorderRadius.circular(30),
            border: Border.all(color: palette.accent.withValues(alpha: .20)),
            gradient: RadialGradient(
              center: const Alignment(0, -.68),
              radius: .76,
              colors: [
                palette.accent.withValues(alpha: .21),
                palette.file.withValues(alpha: 0),
              ],
            ),
          ),
          child: SingleChildScrollView(
            padding: const EdgeInsets.fromLTRB(16, 10, 16, 16),
            keyboardDismissBehavior: ScrollViewKeyboardDismissBehavior.onDrag,
            child: Column(
              mainAxisSize: MainAxisSize.min,
              children: [
                Stack(
                  alignment: Alignment.topCenter,
                  children: [
                    Padding(
                      padding: EdgeInsets.only(top: _editing ? 44 : 0),
                      child: LayoutBuilder(
                        builder: (context, box) {
                          final target =
                              MediaQuery.sizeOf(context).height *
                              (_editing ? .25 : .31);
                          final diameter = target
                              .clamp(164.0, 232.0)
                              .clamp(0.0, box.maxWidth * .78);
                          return Center(
                            child: CustomPaint(
                              painter: _Halo(palette.accent),
                              child: Padding(
                                padding: const EdgeInsets.symmetric(
                                  horizontal: 30,
                                  vertical: 11,
                                ),
                                child: AvatarMedia(
                                  key: ValueKey(_playbackAttempt),
                                  clients: avatar.clients,
                                  asset: displayed,
                                  size: diameter,
                                  preview: true,
                                  onReady: (asset) {
                                    if (mounted && _ready != asset) {
                                      setState(() {
                                        _ready = asset;
                                        _failedAsset = null;
                                      });
                                    }
                                  },
                                  onFailed: (asset) {
                                    if (!mounted) return;
                                    setState(() {
                                      _ready = null;
                                      _failedAsset = asset;
                                    });
                                  },
                                ),
                              ),
                            ),
                          );
                        },
                      ),
                    ),
                    Row(
                      children: [
                        if (_editing)
                          MossPress(
                            label: tr('返回', 'Back'),
                            onTap: () => setState(() => _editing = false),
                            child: Icon(
                              Icons.arrow_back_ios_new_rounded,
                              size: 17,
                              color: palette.text,
                            ),
                          ),
                        if (_editing)
                          Expanded(
                            child: Padding(
                              padding: const EdgeInsetsDirectional.only(
                                start: 10,
                              ),
                              child: Text(
                                tr('形象编辑', 'Edit appearance'),
                                overflow: TextOverflow.ellipsis,
                                style: TextStyle(
                                  fontSize: 18,
                                  letterSpacing: -.4,
                                  color: palette.ink,
                                  fontWeight: FontWeight.w700,
                                ),
                              ),
                            ),
                          ),
                        if (!_editing) const Spacer(),
                        MossPress(
                          label: tr('关闭', 'Close'),
                          onTap: () => Navigator.pop(context),
                          child: Icon(
                            Icons.close_rounded,
                            size: 20,
                            color: palette.muted,
                          ),
                        ),
                      ],
                    ),
                  ],
                ),
                const SizedBox(height: 8),
                Row(
                  mainAxisAlignment: MainAxisAlignment.center,
                  children: [
                    if (!_editing) ...[
                      Flexible(
                        child: Text(
                          widget.title,
                          maxLines: 1,
                          overflow: TextOverflow.ellipsis,
                          style: TextStyle(
                            fontSize: 13,
                            color: palette.ink,
                            fontWeight: FontWeight.w600,
                          ),
                        ),
                      ),
                      const SizedBox(width: 8),
                    ],
                    DecoratedBox(
                      decoration: BoxDecoration(
                        shape: BoxShape.circle,
                        color: preview ? palette.attention : palette.accent,
                      ),
                      child: const SizedBox.square(dimension: 6),
                    ),
                    const SizedBox(width: 7),
                    Flexible(
                      child: Text(
                        displayLabel,
                        maxLines: 1,
                        overflow: TextOverflow.ellipsis,
                        style: TextStyle(color: palette.text, fontSize: 13),
                      ),
                    ),
                  ],
                ),
                const SizedBox(height: 14),
                Wrap(
                  alignment: WrapAlignment.center,
                  spacing: 5,
                  runSpacing: 6,
                  children: [
                    for (final option in MossMotion.values)
                      _pill(
                        option.label(context),
                        () => _select(option),
                        active: slot == option,
                        icon: avatar.pending(option) != null
                            ? Icons.circle_outlined
                            : null,
                      ),
                  ],
                ),
                if (displayed != null && _failedAsset == displayed) ...[
                  const SizedBox(height: 12),
                  Text(
                    tr('无法显示形象，素材已保留', 'Cannot display avatar. Media kept.'),
                    style: TextStyle(color: palette.attention, fontSize: 13),
                  ),
                  _pill(
                    tr('重试预览', 'Retry preview'),
                    () => setState(() {
                      _failedAsset = null;
                      _playbackAttempt++;
                    }),
                    icon: Icons.refresh_rounded,
                  ),
                ],
                if (draft != null) ...[
                  const SizedBox(height: 12),
                  Wrap(
                    alignment: WrapAlignment.center,
                    spacing: 7,
                    runSpacing: 6,
                    children: [
                      if (active != null)
                        _pill(
                          preview
                              ? tr('对比原版', 'Compare')
                              : tr('查看预览', 'Preview'),
                          () => setState(() => _applied = !_applied),
                        ),
                      _pill(
                        tr('放弃', 'Discard'),
                        () => _command('discard', slot, asset: draft),
                      ),
                      if (preview && _ready == draft)
                        _pill(
                          tr('确认应用', 'Apply'),
                          () => _command('apply', slot, asset: draft),
                          primary: true,
                          icon: Icons.done_rounded,
                        ),
                    ],
                  ),
                ],
                if (avatar.motionJob case final job?) _motionStatus(job),
                if (_editing) _editor(slot, active, draft),
                if (_working || error != null)
                  Padding(
                    padding: const EdgeInsets.only(top: 12),
                    child: Text(
                      _working ? tr('正在准备预览…', 'Preparing preview…') : '$error',
                      style: TextStyle(
                        fontSize: 13,
                        color: error == null
                            ? palette.accent
                            : palette.attention,
                      ),
                    ),
                  ),
                if (!_editing) ...[
                  const SizedBox(height: 17),
                  DecoratedBox(
                    decoration: BoxDecoration(
                      color: palette.ink.withValues(alpha: .036),
                      border: Border.all(color: palette.edge),
                      borderRadius: BorderRadius.circular(20),
                    ),
                    child: Column(
                      children: [
                        _link(
                          tr('形象编辑', 'Edit appearance'),
                          Icon(
                            Icons.auto_awesome_outlined,
                            size: 20,
                            color: palette.accent,
                          ),
                          () {
                            _select(
                              _selected ??
                                  avatar.firstDraft ??
                                  MossMotion.portrait,
                            );
                            setState(() => _editing = true);
                          },
                        ),
                        _link(
                          mossSetupLabel(context),
                          MossNavIcon.style.draw(palette.accent),
                          () => Navigator.pop(context, _Destination.setup),
                        ),
                        _link(
                          tr('后台任务', 'Background tasks'),
                          MossNavIcon.tasks.draw(palette.accent),
                          () => Navigator.pop(context, _Destination.tasks),
                        ),
                        _link(
                          tr('协作设备', 'Devices'),
                          MossNavIcon.devices.draw(palette.accent),
                          () => Navigator.pop(context, _Destination.devices),
                        ),
                      ],
                    ),
                  ),
                ],
              ],
            ),
          ),
        ),
      );
    },
  );
}

class _Halo extends CustomPainter {
  const _Halo(this.color);
  final Color color;
  @override
  void paint(Canvas canvas, Size size) {
    final center = size.center(Offset.zero);
    final line = Paint()
      ..style = PaintingStyle.stroke
      ..strokeWidth = 1;
    final radius = size.height / 2 - 1;
    canvas.drawCircle(
      center,
      radius - 5,
      line..color = color.withValues(alpha: .29),
    );
    canvas.drawCircle(
      center,
      radius,
      line..color = color.withValues(alpha: .12),
    );
    canvas.drawCircle(
      center + Offset.fromDirection(-.75, radius),
      3.5,
      Paint()..color = color,
    );
    canvas.drawCircle(
      center + Offset.fromDirection(2.6, radius),
      2.5,
      Paint()..color = color.withValues(alpha: .75),
    );
    for (final offset in [Offset(-radius - 13, -26), Offset(radius + 15, 19)]) {
      final p = center + offset;
      canvas.drawPath(
        Path()
          ..moveTo(p.dx, p.dy - 6)
          ..quadraticBezierTo(p.dx, p.dy, p.dx + 5, p.dy)
          ..quadraticBezierTo(p.dx, p.dy, p.dx, p.dy + 6)
          ..quadraticBezierTo(p.dx, p.dy, p.dx - 5, p.dy)
          ..quadraticBezierTo(p.dx, p.dy, p.dx, p.dy - 6),
        Paint()..color = color.withValues(alpha: .76),
      );
    }
  }

  @override
  bool shouldRepaint(_Halo oldDelegate) => oldDelegate.color != color;
}
