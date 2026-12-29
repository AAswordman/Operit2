// ignore_for_file: file_names
import 'dart:async';

import 'package:file_selector/file_selector.dart';
import 'package:flutter/material.dart';
import 'package:url_launcher/url_launcher.dart';

import '../../../core/proxy/generated/CoreProxyClients.g.dart';
import '../packages/dialogs/MCPImportDialog.dart';
import 'MossAvatar.dart';
import 'MossChrome.dart';
import 'MossDashboard.dart';
import 'MossMotionFiles.dart';
import 'MossPress.dart';
import 'MossWelcome.dart';

part 'MossExtensionData.dart';
part 'MossExtensionControls.dart';
part 'MossConnectorPanel.dart';
part 'MossMotionPack.dart';

String _label(BuildContext context, String zh, String en) =>
    Localizations.localeOf(context).languageCode == 'zh' ? zh : en;

String mossExtensionsLabel(BuildContext context) =>
    _label(context, '扩展中心', 'Extensions');

Future<void> openMossExtensions(
  BuildContext context,
  GeneratedCoreProxyClients clients,
) => Navigator.of(context, rootNavigator: true).push<void>(
  MaterialPageRoute<void>(builder: (_) => MossExtensions(clients: clients)),
);

/// Only the local MOSS profile is editable here. Installation, pairing and
/// access to device resources remain with their respective owners.
class MossExtensions extends StatefulWidget {
  const MossExtensions({super.key, required this.clients});
  final GeneratedCoreProxyClients clients;

  @override
  State<MossExtensions> createState() => _ExtensionsState();
}

class _ExtensionsState extends State<MossExtensions> {
  _Catalog? _catalog;
  bool _external = false;
  String? _busy;
  Object? _failure;
  int _generation = 0;

  String tr(String zh, String en) => _label(context, zh, en);

  @override
  void initState() {
    super.initState();
    unawaited(_load());
  }

  @override
  void didUpdateWidget(MossExtensions oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.clients.bridge != widget.clients.bridge) {
      _catalog = null;
      _external = false;
      unawaited(_load());
    }
  }

  Future<void> _load({_Feature? module}) async {
    final ticket = ++_generation;
    final clients = widget.clients;
    final previous = _catalog;
    setState(() {
      _failure = null;
      _busy = module?.id ?? 'inspect';
    });
    try {
      final node = await clients.serverCoreNodeRouter.localNodeId();
      if (!mounted || ticket != _generation) return;
      if (previous != null && previous.local != node) {
        throw StateError(tr('身份已切换，请刷新。', 'Identity changed. Refresh to continue.'));
      }
      final command = module == null
          ? <String, Object?>{'action': 'inspect'}
          : <String, Object?>{
              'action': 'set_module', 'id': module.id,
              'enabled': !module.enabled, 'expectedRevision': previous!.revision,
            };
      final next = _Catalog(await _send(clients, node, command), node);
      next.verifyChange(command);
      if (module?.id == 'avatar') MossAvatarController.invalidate(clients);
      if (mounted && ticket == _generation) _catalog = next;
    } catch (error) {
      if (!mounted || ticket != _generation) return;
      _failure = error;
      _catalog = null;
    } finally {
      if (mounted && ticket == _generation) setState(() => _busy = null);
    }
  }

  Future<void> _open(Future<void> Function() navigate) async {
    final ticket = _generation;
    await navigate();
    if (mounted && ticket == _generation) await _load();
  }

  Widget _module(_Feature module) {
    final title = tr(module.title, module.titleEn);
    return _Panel(
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          _Toggle(
            id: 'module-${module.id}',
            title: title,
            description: tr(module.description, module.descriptionEn),
            active: module.enabled,
            onTap: _busy == null ? () => _load(module: module) : null,
          ),
          if (module.id == 'avatar')
            _Button(
              id: 'motion-pack',
              icon: Icons.movie_filter_outlined,
              text: tr('导入 Ghost Vessel 动作包', 'Import Ghost Vessel motion pack'),
              onTap: _busy == null
                  ? () => _open(() => openMossMotionPack(context, clients: widget.clients))
                  : null,
            ),
        ],
      ),
    );
  }

  Widget _connector(_Catalog catalog, _Connector item) {
    final colors = MossChrome.of(context);
    final stale = !catalog.hasTarget(item.target) || !catalog.hasServer(item.server);
    final status = stale
        ? tr('需重新选择', 'Check selection')
        : item.enabled ? tr('已启用', 'Enabled') : tr('未启用', 'Off');
    return _Panel(
      child: MossPress(
        key: ValueKey('connector-${item.id}'),
        onTap: _busy != null ? null : () => _open(
          () => Navigator.of(context).push<void>(
            MaterialPageRoute<void>(
              builder: (_) => _ConnectorPanel(
                clients: widget.clients, catalog: catalog, id: item.id,
              ),
            ),
          ),
        ),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            Row(
              children: [
                Expanded(child: _Title(tr(item.title, item.titleEn))),
                Icon(Icons.chevron_right_rounded, color: colors.muted),
              ],
            ),
            const SizedBox(height: 5),
            _Note(tr(item.description, item.descriptionEn)),
            const SizedBox(height: 12),
            Wrap(
              crossAxisAlignment: WrapCrossAlignment.center,
              spacing: 10, runSpacing: 5,
              children: [
                _Status(status, active: item.enabled, warning: stale),
                if (item.enabled)
                  _Note(_targetLabel(context, catalog, item.target)),
              ],
            ),
          ],
        ),
      ),
    );
  }

  Widget _home(_Catalog catalog) {
    final colors = MossChrome.of(context);
    final entries = _external ? catalog.connectors : catalog.modules;
    final active = entries.where((item) => item.enabled).length;
    Widget tab(bool external, String label) {
      final selected = external == _external;
      return Expanded(
        child: MossPress(
          key: ValueKey(external ? 'extensions-connectors' : 'extensions-modules'),
          selected: selected,
          onTap: () => setState(() => _external = external),
          child: DecoratedBox(
            decoration: BoxDecoration(
              color: selected ? colors.selected : Colors.transparent,
              borderRadius: BorderRadius.circular(16),
            ),
            child: Center(child: Padding(
              padding: const EdgeInsets.symmetric(horizontal: 6, vertical: 12),
              child: Text(label, textAlign: TextAlign.center, style: TextStyle(
                color: selected ? colors.onSelected : colors.text,
                fontSize: 14, fontWeight: FontWeight.w600,
              )),
            )),
          ),
        ),
      );
    }

    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        _Note(tr(
          '开关仅对当前身份在本机使用的 MOSS 生效。普通聊天和其他设备保留各自设置。',
          'These switches apply to MOSS for this identity on this device. Other chats and devices keep their settings.',
        )),
        const SizedBox(height: 16),
        DecoratedBox(
          decoration: BoxDecoration(color: colors.sidebar, borderRadius: BorderRadius.circular(19)),
          child: Padding(
            padding: const EdgeInsets.all(3),
            child: Row(children: [
              tab(false, tr('内置能力', 'Built in')),
              tab(true, tr('外部服务', 'Connectors')),
            ]),
          ),
        ),
        const SizedBox(height: 18),
        if (_external) ...[
          _Title(tr('使用设备空间中的服务', 'Use services across your devices')),
          const SizedBox(height: 5),
          _Note(tr(
            '在提供服务的设备上绑定 MCP。加入同一设备空间后，其他设备就能选择这项服务。',
            'Bind MCP on the device providing the service. Other devices in the same Space can then select it.',
          )),
          Wrap(spacing: 8, runSpacing: 4, children: [
            _Button(
              id: 'extensions-import', icon: Icons.add_rounded,
              text: tr('本机导入 MCP', 'Import MCP here'),
              onTap: _busy == null ? () => _open(() => _import(context, widget.clients)) : null,
            ),
          ]),
        ],
        Padding(
          padding: const EdgeInsets.symmetric(vertical: 10),
          child: _Note(tr('已启用 $active / ${entries.length}', '$active of ${entries.length} enabled')),
        ),
        if (entries.isEmpty)
          _Note(tr('暂无可用扩展。', 'No extensions available.'))
        else
          LayoutBuilder(builder: (context, box) {
            final width = box.maxWidth < 690 ? box.maxWidth : (box.maxWidth - 12) / 2;
            return Wrap(
              spacing: 12, runSpacing: 12,
              children: [
                for (final entry in entries)
                  SizedBox(
                    width: width,
                    child: entry is _Connector ? _connector(catalog, entry) : _module(entry),
                  ),
              ],
            );
          }),
      ],
    );
  }

  @override
  Widget build(BuildContext context) => _Page(
    title: mossExtensionsLabel(context),
    busy: _busy != null,
    onRefresh: _load,
    child: Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        if (_failure case final error?) _Problem(error),
        if (_catalog case final catalog?) _home(catalog),
      ],
    ),
  );
}

Future<Map> _send(GeneratedCoreProxyClients clients, String local, _Fields command) async {
  final reply = await clients.chatRuntimeHolderMain.manageMossNodeSettings(
    command: {'kind': 'extensions', 'nodeId': local, ...command},
  );
  if (await clients.serverCoreNodeRouter.localNodeId() != local) {
    throw StateError('MOSS identity changed');
  }
  if (reply is! Map) throw const FormatException('Invalid MOSS extension response');
  return reply;
}

Future<void> _import(BuildContext context, GeneratedCoreProxyClients clients) async {
  await showDialog<MCPImportResult>(
    context: context, builder: (_) => MCPImportDialog(clients: clients),
  );
}
