// ignore_for_file: file_names
part of 'MossCodex.dart';

extension _Desktop on _Page {
  Future<void> _desktop(CodexThread thread) async {
    final d = _deployment!;
    final node = _node!;
    final local = node == d.local;
    await _run((generation) async {
      final receipt = await _api!.read(
        node,
        'desktop',
        account: _account,
        thread: thread.id,
      );
      if (generation != _epoch || !mounted) return;
      if (receipt['opened'] != true) throw const FormatException();
      if (local) {
        ScaffoldMessenger.of(context).showSnackBar(
          SnackBar(
            content: Text(
              tr(
                '打开请求已交给官方 App，请核对对话。',
                'Link sent to the desktop app. Verify the chat.',
                'Lien envoyé à l’application. Vérifiez la discussion.',
              ),
            ),
          ),
        );
        return;
      }
      final key = receipt['surface'];
      if (key is! String ||
          !RegExp(r'^moss-codex:[0-9a-f-]{36}$').hasMatch(key)) {
        throw const FormatException('Invalid desktop session');
      }
      final device = d.devices.singleWhere((p) => p.id == node);
      final owner = WorkspaceArtifactOwner(
        nodeId: node,
        deviceName: d.label(device),
        platform: device.platform,
        isLocal: false,
      );
      final clients = widget.clients;
      await Navigator.of(context, rootNavigator: true).push<void>(
        MaterialPageRoute<void>(
          builder: (route) => Theme(
            data: mossNightTheme(route),
            child: _LiveDesktop(clients: clients, owner: owner, surface: key),
          ),
        ),
      );
    });
  }
}

class _LiveDesktop extends StatefulWidget {
  const _LiveDesktop({
    required this.clients,
    required this.owner,
    required this.surface,
  });
  final GeneratedCoreProxyClients clients;
  final WorkspaceArtifactOwner owner;
  final String surface;

  @override
  State<_LiveDesktop> createState() => _LiveState();
}

class _LiveState extends State<_LiveDesktop> {
  late final DeviceSurfaceController _surface;

  @override
  void initState() {
    super.initState();
    _surface = DeviceSurfaceController(
      nodeId: widget.owner.nodeId,
      windowId: widget.surface,
      clients: widget.clients,
      useSnapshots: true,
    );
  }

  @override
  Widget build(BuildContext context) {
    String tr(String zh, String en, String fr) => _label(context, zh, en, fr);
    return Material(
      color: const Color(0xff0b182a),
      child: Column(
        children: [
          Expanded(
            child: WorkspaceDeviceSurfaceContent(
              owner: widget.owner,
              windowId: widget.surface,
              title: tr(
                'Codex · 实时窗口',
                'Codex · Live window',
                'Codex · En direct',
              ),
              lockedWindow: true,
              createController: (_, _) => _surface,
            ),
          ),
          SafeArea(
            top: false,
            child: Padding(
              padding: const EdgeInsets.symmetric(horizontal: 14, vertical: 6),
              child: ListenableBuilder(
                listenable: _surface,
                builder: (_, _) {
                  final failed =
                      _surface.error != null || _surface.controlError != null;
                  final text = failed
                      ? tr(
                          '连接中断，请检查来源窗口和设备连接',
                          'Check the source window and device connection',
                          'Vérifiez la fenêtre et la connexion',
                        )
                      : _surface.controlling
                      ? tr(
                          '正在操作官方窗口',
                          'Controlling the desktop window',
                          'Contrôle de la fenêtre',
                        )
                      : tr(
                          '仅查看 · 接管前请核对对话',
                          'View only · Verify chat before control',
                          'Lecture seule · Vérifiez la discussion',
                        );
                  return Text(
                    text,
                    textAlign: TextAlign.center,
                    style: _quiet.copyWith(
                      color: failed
                          ? mossRose
                          : _surface.controlling
                          ? mossGold
                          : mossMint,
                    ),
                  );
                },
              ),
            ),
          ),
        ],
      ),
    );
  }
}
