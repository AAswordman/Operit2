// ignore_for_file: file_names

import '../../../core/proxy/generated/CoreProxyClients.g.dart';
import '../../../core/proxy/generated/CoreProxyModels.g.dart' as core;
import '../../common/ModelDisplayName.dart';

const mossAssistantPath = 'relationship/assistant_name';
const mossGreetingPath = 'relationship/greeting';
const mossCollaborationPath = 'preferences/collaboration';
const mossSetupFields = {
  'human/name': 'name',
  'persona': 'persona',
  mossCollaborationPath: 'collaboration',
  mossAssistantPath: 'assistantName',
  mossGreetingPath: 'greeting',
};

/// Only expand user-facing templates. A nickname containing another token
/// is plain text and must not be expanded a second time.
String mossGreeting(
  String template,
  String assistant,
  String human,
  String you,
) => template.replaceAllMapped(
  RegExp(r'\{(助手名|昵称|assistant|name|nom|prénom)\}'),
  (match) => switch (match[1]) {
    '助手名' || 'assistant' => assistant,
    _ => human.isEmpty ? you : human,
  },
);

class MossSetupProfile {
  MossSetupProfile.fromStatus(Map status)
    : done = status['done'] as bool,
      fields = status['fields'] as Map,
      pending = status['draft'] != null,
      revision = status['settings']['revision'] as int,
      learning = status['settings']['learning'] as bool,
      sharing = status['settings']['sharing'] as bool;

  final Map fields;
  final bool done, pending, learning, sharing;
  final int revision;

  static Future<MossSetupProfile> load(
    GeneratedCoreProxyClients clients,
    String local,
  ) async {
    final status = await clients.chatRuntimeHolderMain.manageMossMemory(
      targetNodeId: local,
      command: const {'kind': 'setup_status'},
    );
    return MossSetupProfile.fromStatus(status as Map);
  }

  bool locked(String path) =>
      fields[path]?['conflict'] == true ||
      fields[path]?['active'] == false ||
      (path == 'persona' && pending);
  int version(String path) => fields[path]?['version'] as int? ?? 0;
  String text(String path) =>
      fields[path]?['conflict'] == true || fields[path]?['active'] == false
      ? ''
      : fields[path]?['text'] as String? ?? '';
  String get assistant =>
      text(mossAssistantPath).isEmpty ? 'MOSS' : text(mossAssistantPath);

  Map<String, Object?> changes(
    Map<String, String> edits, {
    required bool learn,
    required bool share,
  }) {
    final versions = <String, int>{};
    final result = <String, Object?>{'kind': 'setup', 'versions': versions};
    for (final entry in edits.entries) {
      final path = entry.key;
      final next = entry.value.trim();
      if (next == text(path)) continue;
      if (locked(path)) throw StateError('Conflicting MOSS setting');
      result[mossSetupFields[path]!] = next;
      versions[path] = version(path);
    }
    if (learn != learning || share != sharing) {
      result['settings'] = {
        'learning': learn,
        'sharing': share,
        'revision': revision,
      };
    }
    return result;
  }

  bool verifies(Map<String, Object?> change) {
    final settings = change['settings'] as Map?;
    return done &&
        (change['versions'] as Map).keys.every(
          (path) =>
              !locked(path) && text(path) == change[mossSetupFields[path]],
        ) &&
        (settings == null ||
            (settings['learning'] == learning &&
                settings['sharing'] == sharing));
  }
}

typedef MossModelKey = ({String provider, String model});
typedef MossModelChoice = ({
  MossModelKey id,
  String name,
  String provider,
  bool local,
  bool missingKey,
});

/// Minimal projection from the authenticated local settings panel. In
/// particular the onboarding widget never receives a provider credential.
class MossModelChoices {
  const MossModelChoices(this.models, this.standard, this.independent);
  final List<MossModelChoice> models;
  final MossModelKey? standard, independent;

  MossModelChoice? resolve(MossModelKey? override) =>
      models.where((model) => model.id == (override ?? standard)).firstOrNull;

  static MossModelKey? _id(Object? value) {
    if (value == null) return null;
    final fields = value as Map;
    return (
      provider: fields['providerId'] as String,
      model: fields['modelId'] as String,
    );
  }

  static Future<MossModelChoices> load(
    GeneratedCoreProxyClients clients,
    String local,
  ) async {
    final value =
        await clients.chatRuntimeHolderMain.manageMossNodeSettings(
              command: {'kind': 'onboarding_models', 'nodeId': local},
            )
            as Map;
    if (value['nodeId'] != local) {
      throw const FormatException('MOSS identity changed');
    }
    final models = <MossModelChoice>[];
    for (final item in value['models'] as List) {
      final id = _id(item)!;
      models.add((
        id: id,
        name: modelDisplayName(
          id.model,
          listedName: item['listedName'] as String?,
        ),
        provider: item['providerName'] as String,
        local: item['local'] as bool,
        missingKey: item['missingKey'] as bool,
      ));
    }
    return MossModelChoices(
      models,
      _id(value['default']),
      _id(value['override']),
    );
  }

  core.FunctionModelBinding? binding(MossModelKey? id) => id == null
      ? null
      : core.FunctionModelBinding(providerId: id.provider, modelId: id.model);
}
