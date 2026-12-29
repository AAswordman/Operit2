// ignore_for_file: file_names
import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:operit2/l10n/AppLocalization.dart';

import '../../../core/device/DeviceSurfaceController.dart';
import '../../../core/proxy/generated/CoreProxyClients.g.dart';
import '../../common/DeviceSpaceDiscoveryPanel.dart';
import '../chat/components/workspace/WorkspaceArtifactOwner.dart';
import '../chat/components/workspace/device/WorkspaceDeviceSurfaceContent.dart';
import 'MossCodexData.dart';
import 'MossDeployment.dart';
import 'MossMemoryControls.dart';
import 'MossPress.dart';
import 'MossTimeline.dart';

part 'MossCodexReader.dart';
part 'MossCodexDesktop.dart';

String _label(BuildContext context, String zh, String en, String fr) =>
    switch (Localizations.localeOf(context).languageCode) {
      'zh' => zh,
      'fr' => fr,
      _ => en,
    };

String mossAgentsLabel(BuildContext context) =>
    _label(context, '设备 Agent', 'Device agents', 'Agents locaux');

Future<void> openMossCodex(
  BuildContext context,
  GeneratedCoreProxyClients clients,
) => Navigator.of(context, rootNavigator: true).push<void>(
  PageRouteBuilder<void>(
    pageBuilder: (_, _, _) => MossCodexPage(clients: clients),
    transitionsBuilder: (_, animation, _, child) =>
        FadeTransition(opacity: animation, child: child),
  ),
);

class MossCodexPage extends StatefulWidget {
  const MossCodexPage({super.key, required this.clients});
  final GeneratedCoreProxyClients clients;

  @override
  State<MossCodexPage> createState() => _Page();
}

class _Page extends State<MossCodexPage> {
  final _threads = <CodexThread>[];
  final _turns = <CodexTurn>[];
  final _directory = ScrollController();
  final _reader = ScrollController();
  MossDeployment? _deployment;
  CodexHistory? _api;
  String? _node, _account, _nextThread, _nextTurn;
  Set<String> _pairedNodes = {};
  CodexThread? _opened;
  bool _busy = false, _archived = false, _digest = false, _listed = false;
  String? _issue;
  bool _connectionIssue = false;
  int _epoch = 0;

  String tr(String zh, String en, String fr) => _label(context, zh, en, fr);

  @override
  void initState() {
    super.initState();
    unawaited(_loadDevices());
  }

  @override
  void dispose() {
    _epoch++;
    _directory.dispose();
    _reader.dispose();
    super.dispose();
  }

  void _reset() {
    _opened = null;
    _turns.clear();
    _threads.clear();
    _digest = _listed = false;
    _nextThread = _nextTurn = _account = _issue = null;
    if (_directory.hasClients) _directory.jumpTo(0);
  }

  Future<void> _run(Future<void> Function(int) action) async {
    if (_busy || !mounted) return;
    final epoch = ++_epoch;
    setState(() {
      _busy = true;
      _issue = null;
      _connectionIssue = false;
    });
    try {
      await action(epoch);
    } catch (error) {
      if (epoch != _epoch) return;
      final detail = error.toString();
      _connectionIssue =
          detail.contains('CODEX_PEER_UNAVAILABLE') ||
          detail.contains('CORE_NODE_UNREACHABLE') ||
          detail.contains('Device connection unavailable') ||
          detail.contains('Device tool connection closed');
      if (_node != _deployment?.local ||
          detail.contains('account or device changed') ||
          detail.contains('Device changed') ||
          detail.contains('Sign in with ChatGPT') ||
          error is FormatException) {
        _reset();
      }
      _issue = switch (detail) {
        _ when detail.contains('Multiple Codex desktop windows') => tr(
          '检测到多个官方窗口，请只保留要连接的那个窗口。',
          'Keep only the intended Codex desktop window open.',
          'Ne gardez ouverte que la fenêtre Codex souhaitée.',
        ),
        _ when detail.contains('Codex desktop') => tr(
          '未能打开指定对话。请确认来源电脑已打开官方桌面应用，且原窗口仍在。',
          'Check that the official desktop app and the original window are open on the source.',
          'Vérifiez que la fenêtre de l’application officielle est ouverte à la source.',
        ),
        _
            when detail.contains('current Operit device pairing') ||
                detail.contains('currently paired device') =>
          tr(
            '这台设备的配对或空间访问已失效。请在 Operit 设备页检查。',
            'This device lost pairing or Space access. Check it in Operit Devices.',
            'Le jumelage ou l’accès à l’espace a expiré. Vérifiez l’appareil dans Operit.',
          ),
        _
            when detail.contains('PEER_PROTOCOL_MISMATCH') ||
                detail.contains('PEER_PROTOCOL_UPGRADE_REQUIRED') =>
          tr(
            '两台设备的 Operit2 版本不兼容，请更新后重试。',
            'Update Operit2 on both devices, then retry.',
            'Mettez Operit2 à jour sur les deux appareils, puis réessayez.',
          ),
        _ when _connectionIssue => tr(
          '暂时连不上这台设备。确认来源端 Operit2 正在运行，再点设备重试。',
          'Could not reach this device. Check that Operit2 is running on it and tap it to retry.',
          'Appareil inaccessible. Vérifiez qu’Operit2 fonctionne dessus, puis réessayez.',
        ),
        _ when detail.contains('Sign in with ChatGPT') => tr(
          '请先在来源设备的 Codex CLI 使用 ChatGPT 登录。',
          'Sign in with ChatGPT in Codex CLI on the source device.',
          'Connectez-vous via ChatGPT dans Codex CLI sur l’appareil source.',
        ),
        _ when detail.contains('Cannot start Codex') => tr(
          '未能启动 Codex，请检查这台设备的 CLI 安装和 PATH。',
          'Cannot start Codex. Check the CLI installation and PATH.',
          'Démarrage impossible. Vérifiez le CLI et le PATH.',
        ),
        _ when detail.contains('too large') => tr(
          '这一页超过安全读取上限，请在 Codex 中查看。',
          'Page too large. View in Codex.',
          'Page trop grande. Ouvrez-la dans Codex.',
        ),
        _ when detail.contains('compatible Codex CLI') => tr(
          '当前接口不兼容，请核对来源设备的 Codex CLI 版本（0.178 起）。',
          'Check Codex CLI compatibility on the source (0.178+).',
          'Vérifiez la compatibilité de Codex CLI (0.178+).',
        ),
        _ => tr(
          '读取中断，请检查设备连接和 Codex 登录后刷新。',
          'Check the device connection and Codex sign-in, then refresh.',
          'Vérifiez la connexion de l’appareil et la session Codex, puis actualisez.',
        ),
      };
    } finally {
      if (epoch == _epoch && mounted) setState(() => _busy = false);
    }
  }

  Future<void> _loadDevices() => _run((epoch) async {
    _reset();
    final clients = widget.clients;
    final local = await clients.serverCoreNodeRouter.localNodeId();
    if (_epoch != epoch) return;
    final (deployment, pairings) = await (
      MossDeployment.inspect(clients, local),
      clients.server.runtimeRemoteLinkService.pairedDevicesSnapshot(),
    ).wait;
    if (_epoch != epoch) return;
    _deployment = deployment;
    _api = CodexHistory(clients, local);
    _node = local;
    _archived = false;
    _pairedNodes = pairings.keys.toSet();
  });

  Future<void> _list({bool more = false}) => _run((epoch) async {
    if (!more) _reset();
    final reply = await _api!.read(
      _node!,
      'list',
      archived: _archived,
      account: _account,
      cursor: _nextThread,
    );
    if (_epoch != epoch) return;
    final page = reply['page'] as Map;
    final ids = _threads.map((e) => e.id).toSet();
    final rows = (page['items'] as List)
        .map(CodexHistory.thread)
        .where((e) => ids.add(e.id))
        .toList();
    _threads.addAll(rows);
    _nextThread = page['next'] as String?;
    _account = reply['account'] as String;
    _listed = true;
  });

  Future<void> _read(CodexThread thread, {bool more = false}) =>
      _run((epoch) async {
        if (!more) {
          _opened = thread;
          _turns.clear();
          _nextTurn = null;
          _digest = false;
          if (_reader.hasClients) _reader.jumpTo(0);
        }
        final reply = await _api!.read(
          _node!,
          'turns',
          account: _account,
          thread: thread.id,
          archived: _archived,
          cursor: _nextTurn,
        );
        if (_epoch != epoch) return;
        final page = reply['page'] as Map;
        final ids = _turns.map((t) => t.id).toSet();
        final rows = (page['items'] as List)
            .map(CodexHistory.turn)
            .where((t) => ids.add(t.id))
            .toList();
        _turns.addAll(rows);
        _nextTurn = page['next'] as String?;
        if (more && _digest && _reader.hasClients) _reader.jumpTo(0);
      });

  void _back() {
    if (_opened == null) {
      Navigator.pop(context);
    } else {
      setState(() {
        _epoch++;
        _busy = false;
        _opened = null;
        _issue = null;
        _turns.clear();
        _nextTurn = null;
        _digest = false;
      });
    }
  }

  String _name(String id) {
    final d = _deployment!;
    if (id == d.local) return tr('本机', 'This device', 'Cet appareil');
    for (final p in d.devices) {
      if (p.id == id) return d.label(p);
    }
    return id;
  }

  void _select(String id) {
    _node = id;
    _archived = false;
    unawaited(_list());
  }

  Future<void> _pairDevice([MossPeer? device]) async {
    if (_busy || !mounted) return;
    await showDeviceSpacePairingDialog(
      context,
      clients: widget.clients,
      onlyNodeId: device?.id,
      autoScan: device == null,
      title: device == null
          ? context.l10n.deviceSpaceAddDevice
          : _name(device.id),
      hint: device == null
          ? null
          : tr(
              '在电脑上打开 Operit 的设备配对码，用这台设备扫码。配对后即可打开 Codex 历史和实时窗口。',
              'Show the Operit pairing code on the computer and scan it here. Pairing enables Codex history and the live window.',
              'Affichez le code Operit sur l’ordinateur et scannez-le ici pour accéder à l’historique et à la fenêtre Codex.',
            ),
    );
    if (!mounted) return;
    await _loadDevices();
    if (mounted &&
        device != null &&
        _issue == null &&
        _pairedNodes.contains(device.id) &&
        _deployment?.devices.any(
              (peer) => peer.id == device.id && peer.canExecute,
            ) ==
            true) {
      _select(device.id);
    }
  }

  void _filter(bool archived) {
    _archived = archived;
    unawaited(_list());
  }

  void _project(bool digest) {
    if (_reader.hasClients) _reader.jumpTo(0);
    setState(() => _digest = digest);
  }

  Future<void> _original(CodexTurn turn) => showDialog<void>(
    context: context,
    builder: (ctx) => Theme(
      data: mossNightTheme(ctx),
      child: MemoryDialog(
        title: Text(tr('本轮原文', 'Original turn', 'Tour original')),
        content: _turnCard(turn),
        actions: [
          MemoryPill(
            onPressed: () => Navigator.pop(ctx),
            child: Text(MaterialLocalizations.of(ctx).closeButtonLabel),
          ),
        ],
      ),
    ),
  );

  Future<void> _copy(String text) async {
    try {
      await Clipboard.setData(ClipboardData(text: text));
    } on PlatformException {
      if (mounted) {
        setState(() {
          _issue = tr('无法复制到剪贴板', 'Could not copy', 'Échec de la copie');
        });
      }
      return;
    }
    if (!mounted) return;
    ScaffoldMessenger.of(context).showSnackBar(
      SnackBar(
        content: Text(tr('摘录已复制', 'Excerpts copied', 'Extraits copiés')),
        duration: const Duration(seconds: 2),
      ),
    );
  }

  @override
  Widget build(BuildContext context) {
    final d = _deployment;
    final opened = _opened;
    final locale = MaterialLocalizations.of(context);
    final refresh = MemoryTool(
      tooltip: tr('刷新', 'Refresh', 'Actualiser'),
      icon: const Icon(Icons.refresh_rounded),
      onPressed: _busy
          ? null
          : () {
              if (opened != null) {
                _read(opened);
              } else if (_listed) {
                _list();
              } else {
                _loadDevices();
              }
            },
    );
    return PopScope<void>(
      canPop: opened == null,
      onPopInvokedWithResult: (didPop, _) {
        if (!didPop && mounted) _back();
      },
      child: CallbackShortcuts(
        bindings: {const SingleActivator(LogicalKeyboardKey.escape): _back},
        child: Focus(
          autofocus: true,
          child: MossTimelinePage(
            busy: _busy,
            maxWidth: 1110,
            bar: MemoryBar(
              leading: MemoryTool(
                tooltip: locale.backButtonTooltip,
                onPressed: _back,
                icon: const Icon(Icons.arrow_back_ios_new_rounded, size: 17),
              ),
              title: Text(
                opened == null
                    ? mossAgentsLabel(context)
                    : 'Codex · ${_name(_node!)}',
              ),
              actions: [
                if (opened == null)
                  MemoryTool(
                    tooltip: context.l10n.deviceSpaceAddDevice,
                    icon: const Icon(Icons.qr_code_scanner_rounded),
                    onPressed: _busy ? null : () => _pairDevice(),
                  ),
                refresh,
              ],
            ),
            body: Column(
              children: [
                if (_issue case final issue?) ...[
                  Padding(
                    padding: const EdgeInsets.only(bottom: 10),
                    child: Text(issue, style: const TextStyle(color: mossRose)),
                  ),
                ],
                if (d != null)
                  Expanded(
                    child: LayoutBuilder(
                      builder: (_, box) {
                        final wide = box.maxWidth >= 800;
                        if (!wide || !_listed) {
                          return opened == null ? _catalog(d) : _detail(opened);
                        }
                        return Row(
                          crossAxisAlignment: CrossAxisAlignment.stretch,
                          children: [
                            SizedBox(width: 310, child: _catalog(d)),
                            const SizedBox(width: 22),
                            Expanded(
                              child: opened == null
                                  ? Center(
                                      child: Text(
                                        tr(
                                          '选择一条对话',
                                          'Select a chat',
                                          'Choisissez une discussion',
                                        ),
                                        style: const TextStyle(
                                          color: mossMuted,
                                        ),
                                      ),
                                    )
                                  : _detail(opened),
                            ),
                          ],
                        );
                      },
                    ),
                  ),
              ],
            ),
          ),
        ),
      ),
    );
  }
}
