// ignore_for_file: file_names
part of 'MossExtensions.dart';

Future<void> openMossMotionPack(
  BuildContext context, {
  required GeneratedCoreProxyClients clients,
}) => Navigator.of(context, rootNavigator: true).push<void>(
  MaterialPageRoute<void>(builder: (_) => _MotionPack(clients)),
);

class _MotionPack extends StatefulWidget {
  const _MotionPack(this.clients);
  final GeneratedCoreProxyClients clients;

  @override
  State<_MotionPack> createState() => _MotionPackState();
}

class _MotionPackState extends State<_MotionPack> {
  late final _avatar = MossAvatarController(widget.clients);
  final _selected = <MossMotion, MossMotionFile>{};
  List<MossMotionFile> _files = const [];
  String? _local;
  bool _busy = false;
  Object? _error;
  String tr(String zh, String en) => _label(context, zh, en);

  @override
  void initState() {
    super.initState();
    unawaited(_work(_check));
  }

  @override
  void dispose() {
    _avatar.dispose();
    super.dispose();
  }

  Future<void> _work(Future<void> Function() action) async {
    if (_busy) return;
    setState(() {
      _busy = true;
      _error = null;
    });
    try {
      await action();
    } catch (error) {
      if (mounted) _error = error;
    } finally {
      if (mounted) setState(() => _busy = false);
    }
  }

  Future<void> _check() async {
    final node = await widget.clients.serverCoreNodeRouter.localNodeId();
    if (!mounted) return;
    _local ??= node;
    if (node != _local) throw StateError(tr('身份已切换，请重新打开。', 'Identity changed. Reopen the importer.'));
    await _avatar.refresh();
    if (_avatar.error case final error?) throw error;
    _selected.removeWhere((slot, _) => _avatar.pending(slot) != null);
  }

  Future<void> _pick() async {
    const media = XTypeGroup(
      label: 'Ghost Vessel',
      extensions: ['png', 'jpg', 'jpeg', 'gif', 'webp', 'mp4', 'webm', 'zip'],
      mimeTypes: [
        'image/png', 'image/jpeg', 'image/gif', 'image/webp',
        'video/mp4', 'video/webm', 'application/zip',
      ],
      uniformTypeIdentifiers: ['public.image', 'public.movie', 'public.zip-archive'],
      webWildCards: ['image/*', 'video/*', '.zip'],
    );
    final picked = await openFiles(acceptedTypeGroups: [media]);
    if (!mounted || picked.isEmpty) return;
    final files = await mossMotionFiles(picked);
    if (!mounted) return;
    await _check();
    if (!mounted) return;
    _files = files;
    _selected.clear();
    for (final slot in MossMotion.values) {
      final matches = files.where((file) => file.suggested == slot);
      if (_avatar.pending(slot) == null && matches.length == 1) {
        _selected[slot] = matches.single;
      }
    }
  }

  Future<void> _preview() async {
    await _check();
    if (!mounted) return;
    final clients = widget.clients;
    await showMossDashboard(
      context, _avatar, tr('形象与动作', 'Avatar and motion'),
      () => unawaited(openMossDeployment(context, clients)),
    );
    MossAvatarController.invalidate(clients);
    if (mounted) await _check();
  }

  Future<void> _stage() async {
    final clients = widget.clients;
    final chosen = _selected.entries.toList();
    try {
      for (final pair in chosen) {
        final bytes = await pair.value.read();
        if (!mounted) return;
        await _check();
        if (!mounted) return;
        final slot = pair.key;
        if (_avatar.pending(slot) != null) {
          throw StateError(tr('已有待确认素材，请先预览。', 'Review the existing preview first.'));
        }
        final result = await clients.application.importMossAvatar(
          slot: 'pack/${slot.name}', bytes: bytes,
        );
        if (!mounted) return;
        _avatar.update(result);
        if (_avatar.pending(slot) == null) {
          throw StateError(tr('未能核实待确认素材。', 'Could not verify this preview.'));
        }
        _selected.remove(slot);
      }
    } finally {
      MossAvatarController.invalidate(clients);
    }
    if (mounted) await _preview();
  }

  Future<void> _choose(MossMotion slot) async {
    final colors = MossChrome.of(context);
    final picked = await showModalBottomSheet<int>(
      context: context,
      useSafeArea: true,
      backgroundColor: colors.canvas,
      builder: (dialog) => SafeArea(
        child: ListView.builder(
          shrinkWrap: true,
          padding: const EdgeInsets.all(16),
          itemCount: _files.length + 1,
          itemBuilder: (context, index) {
            final file = index == 0 ? null : _files[index - 1];
            final chosen = file == _selected[slot];
            return MossPress(
              selected: chosen,
              onTap: () => Navigator.pop(dialog, index),
              child: Padding(
                padding: const EdgeInsets.all(10),
                child: Row(children: [
                  Icon(chosen ? Icons.check_circle : Icons.circle_outlined, size: 20,
                    color: chosen ? colors.accent : colors.muted),
                  const SizedBox(width: 12),
                  Expanded(child: _Note(file == null ? tr('跳过此项', 'Skip this slot') : file.name)),
                ]),
              ),
            );
          },
        ),
      ),
    );
    if (!mounted || picked == null) return;
    setState(() {
      if (picked == 0) {
        _selected.remove(slot);
      } else {
        _selected[slot] = _files[picked - 1];
      }
    });
  }

  Widget _slot(MossMotion slot) {
    final locked = _avatar.pending(slot) != null;
    final selected = _selected[slot];
    return MossPress(
      key: ValueKey('pack-slot-${slot.name}'),
      onTap: locked || _files.isEmpty || _busy ? null : () => _choose(slot),
      child: Padding(
        padding: const EdgeInsets.symmetric(vertical: 12),
        child: Row(children: [
          Expanded(child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
            _Title(slot.label(context)),
            const SizedBox(height: 4),
            if (locked)
              _Status(tr('已有预览，保持不变', 'Existing preview protected'), warning: true)
            else
              _Note(selected == null ? tr('未选择', 'Unassigned') : selected.name),
          ])),
          if (!locked)
            Icon(Icons.unfold_more_rounded, color: MossChrome.of(context).accent),
        ]),
      ),
    );
  }

  @override
  Widget build(BuildContext context) => _Page(
    title: tr('导入动作包', 'Import motions'),
    busy: _busy,
    onRefresh: () => _work(_check),
    child: Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
      const _Title('Ghost Vessel'),
      const SizedBox(height: 8),
      _Note(tr(
        '选择一个预设 ZIP，或在 avatar 和 segments 目录里多选图片或视频。只读取素材，忽略人设和脚本。每个动作在看板确认后才会生效。',
        'Choose one preset ZIP or select images and clips in avatar or segments. Only media is read. Review each preview in the dashboard before applying it.',
      )),
      const SizedBox(height: 8),
      _Note(tr(
        '最多 256 项。单张图片 ≤ 16 MiB，单段视频 ≤ 64 MiB，总计 ≤ 128 MiB。',
        'Up to 256 entries. Each image ≤ 16 MiB, each clip ≤ 64 MiB, total ≤ 128 MiB.',
      )),
      Wrap(spacing: 10, children: [
        _Button(
          id: 'pack-pick', icon: Icons.folder_open_rounded,
          text: tr('选择素材', 'Choose files'), onTap: _busy ? null : () => _work(_pick),
        ),
        _Button(
          id: 'pack-setup', icon: Icons.open_in_new_rounded,
          text: tr('预设规范', 'Preset format'),
          onTap: _busy ? null : () => _work(() async {
            final url = Uri.parse('https://github.com/ghdtjrtka/ghost-vessel/blob/main/docs/PRESET_FORMAT.md');
            if (!await launchUrl(url, mode: LaunchMode.externalApplication)) throw StateError(url.toString());
          }),
        ),
      ]),
      if (_error case final error?) _Problem(error),
      if (_avatar.hasDraft)
        _Button(
          id: 'pack-preview', icon: Icons.play_circle_outline,
          text: tr('查看待确认素材', 'Review pending previews'),
          onTap: _busy ? null : () => _work(_preview),
        ),
      const SizedBox(height: 10),
      _Panel(child: Column(children: [for (final slot in MossMotion.values) _slot(slot)])),
      if (_files.isNotEmpty) ...[
        const SizedBox(height: 15),
        _Button(
          id: 'pack-stage', icon: Icons.movie_filter_outlined, primary: true,
          text: tr('导入并预览（${_selected.length}）', 'Import and review (${_selected.length})'),
          onTap: _busy || _selected.isEmpty ? null : () => _work(_stage),
        ),
      ],
    ]),
  );
}
