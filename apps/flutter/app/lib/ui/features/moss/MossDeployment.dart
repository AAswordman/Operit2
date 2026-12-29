// ignore_for_file: file_names

import 'package:flutter/foundation.dart';

import '../../../core/proxy/generated/CoreProxyClients.g.dart';

typedef MossPeer = ({
  String id,
  String name,
  String platform,
  bool online,
  bool canExecute,
});

/// A snapshot of an identity-local choice, separate from Space pairing and
/// from the device that owns scheduled tasks.
class MossDeployment {
  const MossDeployment._(
    this.local,
    this.revision,
    this.configured,
    this.devices,
    this.selected,
  );

  final String local;
  final String revision;
  final bool configured;
  final List<MossPeer> devices;
  final Set<String> selected;

  static Future<MossDeployment> inspect(
    GeneratedCoreProxyClients clients,
    String local,
  ) => _request(clients, local, const {'action': 'inspect'});

  Future<MossDeployment> save(
    GeneratedCoreProxyClients clients,
    Set<String> selection,
  ) async {
    final ids = selection.toList()..sort();
    final next = await _request(clients, local, {
      'action': 'save',
      'expectedRevision': revision,
      'peers': ids,
    });
    if (!next.configured || !setEquals(next.selected, ids.toSet())) {
      throw const FormatException('Unverified MOSS device selection');
    }
    return next;
  }

  static Future<MossDeployment> _request(
    GeneratedCoreProxyClients clients,
    String local,
    Map<String, Object> fields,
  ) async {
    final result = await clients.chatRuntimeHolderMain.manageMossNodeSettings(
      command: {'kind': 'deployment', 'nodeId': local, ...fields},
    );
    if (result is! Map ||
        result['kind'] != 'deployment' ||
        result['nodeId'] != local ||
        result['revision'] is! String ||
        (result['revision'] as String).isEmpty ||
        result['configured'] is! bool ||
        result['devices'] is! List) {
      throw const FormatException('Invalid MOSS deployment');
    }
    final devices = <MossPeer>[];
    final seen = {local};
    final selected = <String>{};
    for (final raw in result['devices'] as List) {
      if (raw
          case {
            'nodeId': final String id,
            'name': final String name,
            'platform': final String platform,
            'online': final bool online,
            'canExecute': final bool allowed,
            'selected': final bool chosen,
          }
          when id.isNotEmpty &&
              seen.add(id) &&
              (!chosen || (allowed && result['configured'] == true))) {
        devices.add((
          id: id,
          name: name,
          platform: platform,
          online: online,
          canExecute: allowed,
        ));
        if (chosen) selected.add(id);
      } else {
        throw const FormatException('Invalid MOSS device');
      }
    }
    devices.sort((a, b) {
      final names = a.name.compareTo(b.name);
      return names == 0 ? a.id.compareTo(b.id) : names;
    });
    return MossDeployment._(
      local,
      result['revision'] as String,
      result['configured'] as bool,
      List.unmodifiable(devices),
      Set.unmodifiable(selected),
    );
  }

  String label(MossPeer peer) {
    final name = peer.name.trim();
    if (name.isEmpty) return peer.id;
    final others = devices.where(
      (d) => d.id != peer.id && d.name.trim() == name,
    );
    if (others.isEmpty) return name;
    var start = peer.id.length > 5 ? peer.id.length - 5 : 0;
    while (start > 0 &&
        others.any((d) => d.id.endsWith(peer.id.substring(start)))) {
      start--;
    }
    return '$name · ${peer.id.substring(start)}';
  }
}
