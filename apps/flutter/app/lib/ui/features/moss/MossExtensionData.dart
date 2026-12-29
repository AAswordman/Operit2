// ignore_for_file: file_names
part of 'MossExtensions.dart';

typedef _Fields = Map<String, Object?>;
typedef _Binding = ({bool enabled, String target, String server});
typedef _Device = ({String id, String name, String platform, bool online, bool local});
typedef _Probe = ({String id, String name, bool available, String? error});
typedef _Answer = ({String name, String node, String method, String text});

String _required(Object? value) {
  if (value is! String || value.trim().isEmpty) {
    throw const FormatException('Missing MOSS extension identity');
  }
  return value;
}

class _Feature {
  _Feature(Map row)
    : id = _required(row['id']),
      title = _required(row['title']),
      titleEn = _required(row['titleEn']),
      description = row['description'] as String,
      descriptionEn = row['descriptionEn'] as String,
      enabled = row['enabled'] as bool;

  final String id, title, titleEn, description, descriptionEn;
  final bool enabled;
}

class _Connector extends _Feature {
  _Connector(super.row)
    : source = Uri.parse(_required(row['source'])),
      method = _required(row['method']),
      argument = _required(row['argument']),
      target = _required(row['target']),
      server = row['server'] as String,
      defaultServer = _required(row['defaultServer']) {
    // Custom recall providers link to the MCP tool contract. All other
    // entries link to their upstream repository.
    final allowedHost = id == 'moss-memory' ? 'modelcontextprotocol.io' : 'github.com';
    if (source.scheme != 'https' || source.host != allowedHost ||
        source.userInfo.isNotEmpty || source.port != 443 ||
        !const {'none', 'query', 'book_id', 'date'}.contains(argument)) {
      throw const FormatException('Unsupported MOSS connector');
    }
  }

  final Uri source;
  final String method, argument, target, server, defaultServer;
  _Binding get binding => (enabled: enabled, target: target, server: server);
}

/// A removed server or device remains visible by its saved ID. Changing it
/// requires a deliberate selection, even when another device has the same name.
class _Catalog {
  _Catalog(Map reply, this.local)
    : revision = _required(reply['revision']),
      modules = [for (final row in reply['modules'] as List) _Feature(row as Map)],
      connectors = [for (final row in reply['connectors'] as List) _Connector(row as Map)],
      servers = [for (final server in reply['servers'] as List) _required(server)] {
    if (reply['nodeId'] != local ||
        modules.map((e) => e.id).toSet().length != modules.length ||
        connectors.map((e) => e.id).toSet().length != connectors.length ||
        servers.toSet().length != servers.length) {
      throw const FormatException('Invalid MOSS extension catalog');
    }
    for (final row in reply['devices'] as List) {
      final id = _required(row['nodeId']);
      if (id == 'auto' || devices.containsKey(id) || row['local'] != (id == local)) {
        throw const FormatException('Invalid MOSS extension device');
      }
      devices[id] = (
        id: id, name: row['name'] as String, platform: row['platform'] as String,
        online: row['online'] as bool, local: id == local,
      );
    }
  }

  final String local, revision;
  final List<_Feature> modules;
  final List<_Connector> connectors;
  final List<String> servers;
  final devices = <String, _Device>{};

  bool hasTarget(String id) => id == 'auto' || devices.containsKey(id);
  bool hasServer(String id) => id.isEmpty || servers.contains(id);

  void verifyChange(_Fields command) {
    final id = command['id'];
    if (command['action'] == 'set_module') {
      final module = modules.singleWhere((m) => m.id == id);
      if (module.enabled != command['enabled']) {
        throw const FormatException('Unconfirmed MOSS module change');
      }
    }
    if (command['action'] == 'set_connector') {
      final connector = connectors.singleWhere((c) => c.id == id);
      if (connector.enabled != command['enabled'] ||
          connector.target != command['target'] ||
          connector.server != command['server']) {
        throw const FormatException('Unconfirmed MOSS connector change');
      }
    }
  }

  List<_Probe> probes(_Connector connector, Map reply) {
    final seen = <String>{};
    final rows = <_Probe>[];
    if (reply['id'] != connector.id) {
      throw const FormatException('Unexpected MOSS connector');
    }
    for (final row in reply['devices'] as List) {
      final id = _required(row['nodeId']);
      if (!devices.containsKey(id) || !seen.add(id) ||
          (connector.target != 'auto' && id != connector.target)) {
        throw const FormatException('Unexpected MOSS device');
      }
      rows.add((
        id: id, name: row['name'] as String,
        available: row['available'] as bool, error: row['error'] as String?,
      ));
    }
    return rows;
  }

  _Answer answer(_Connector connector, Map reply) {
    final node = _required(reply['nodeId']);
    if (reply['id'] != connector.id || reply['method'] != connector.method ||
        !devices.containsKey(node) ||
        (connector.target != 'auto' && connector.target != node)) {
      throw const FormatException('Unexpected MOSS connector response');
    }
    return (
      node: node, name: reply['name'] as String,
      method: connector.method, text: reply['text'] as String,
    );
  }
}
