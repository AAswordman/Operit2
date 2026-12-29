// ignore_for_file: file_names
import 'package:flutter/material.dart';
import 'MossMemoryControls.dart';
import 'package:operit2/core/proxy/generated/CoreProxyClients.g.dart';
import 'package:operit2/l10n/AppLocalization.dart';

import 'MossGrowthPage.dart';
import 'MossOnboardingData.dart';

String _text(BuildContext context, String zh, String en, String fr) =>
    switch (Localizations.localeOf(context).languageCode) {
      'zh' => zh,
      'fr' => fr,
      _ => en,
    };

String mossSetupLabel(BuildContext context) =>
    _text(context, '相处方式', 'Working together', 'Collaborer avec MOSS');

/// Notify the mounted conversation after edits from the sidebar or Memory.
/// No profile data is held outside the current replica.
class MossProfileEdits extends ChangeNotifier {
  static final _events = Expando<MossProfileEdits>();
  static MossProfileEdits of(GeneratedCoreProxyClients clients) =>
      _events[clients.bridge] ??= MossProfileEdits();
  void profileSaved() => notifyListeners();
}

Future<void> showMossSetup(
  BuildContext context,
  GeneratedCoreProxyClients clients,
) async {
  try {
    final node = await clients.serverCoreNodeRouter.localNodeId();
    Future<Map> request(Map<String, Object?> command) async =>
        await clients.chatRuntimeHolderMain.manageMossMemory(
              targetNodeId: node,
              command: command,
            )
            as Map;
    final state = await request({'kind': 'setup_status'});
    if (!context.mounted || ModalRoute.of(context)?.isCurrent == false) return;
    final saved = await showDialog<bool>(
      context: context,
      builder: (_) => _Setup(
        fields: state['fields'] as Map,
        draft: state['draft'] as Map?,
        request: request,
      ),
    );
    if (saved == true) MossProfileEdits.of(clients).profileSaved();
  } catch (error) {
    if (context.mounted) {
      ScaffoldMessenger.of(
        context,
      ).showSnackBar(SnackBar(content: Text('$error')));
    }
  }
}

class _Setup extends StatefulWidget {
  const _Setup({
    required this.fields,
    required this.draft,
    required this.request,
  });
  final Map fields;
  final Map? draft;
  final Future<Map> Function(Map<String, Object?>) request;
  @override
  State<_Setup> createState() => _SetupState();
}

class _SetupState extends State<_Setup> {
  static const keys = mossSetupFields;
  late final controllers = {
    for (final path in keys.keys)
      path: TextEditingController(
        text: widget.fields[path]?['text'] as String?,
      ),
  };
  String? failure;
  bool saving = false;
  bool guided = true;
  bool reviewing = false;
  String? insertedStyle;

  TextEditingController get body => controllers['persona']!;
  String get original => widget.fields['persona']?['text'] as String? ?? '';
  bool get conflict => widget.fields['persona']?['conflict'] == true;

  // Only replace an intact line inserted by this dialog. A hand-edited
  // sentence, including a manually written style, is never a generated field.
  void _insert(String sentence, {required bool boundary}) {
    final previous = boundary ? null : insertedStyle;
    final lines = body.text.split('\n');
    if (lines.contains(sentence)) return;
    final index = previous == null ? -1 : lines.lastIndexOf(previous);
    if (index >= 0) {
      lines[index] = sentence;
    } else if (lines.last.isEmpty) {
      lines.last = sentence;
    } else {
      lines.add(sentence);
    }
    setState(() {
      if (!boundary) insertedStyle = sentence;
      body.text = lines.join('\n');
    });
  }

  @override
  void dispose() {
    for (final controller in controllers.values) {
      controller.dispose();
    }
    super.dispose();
  }

  Future<void> _save({bool dismiss = false}) async {
    if (saving) return;
    if (!dismiss && reviewing && body.text.trim().isEmpty) {
      setState(
        () => failure = _text(
          context,
          '请填写人设或放弃草稿。',
          'Enter a persona or dismiss the draft.',
          'Complétez le texte ou écartez le brouillon.',
        ),
      );
      return;
    }
    setState(() {
      saving = true;
      failure = null;
    });
    try {
      final command = <String, Object?>{'kind': 'setup'};
      final versions = <String, int>{};
      if (reviewing || dismiss) {
        command['draftVersion'] = widget.draft!['version'];
      }
      if (!dismiss) {
        for (final entry in controllers.entries) {
          final prior = widget.fields[entry.key] as Map?;
          final text = entry.value.text.trim();
          if (text == (prior?['text'] ?? '') &&
              !(reviewing && entry.key == 'persona')) {
            continue;
          }
          command[keys[entry.key]!] = text;
          versions[entry.key] = prior?['version'] as int? ?? 0;
        }
      }
      command['versions'] = versions;
      await widget.request(command);
      if (mounted) {
        final messenger = ScaffoldMessenger.of(context);
        final message = dismiss
            ? _text(
                context,
                '已放弃草稿，原人设未改动。',
                'Draft dismissed. Your persona is unchanged.',
                'Brouillon écarté. Personnalité inchangée.',
              )
            : _text(
                context,
                '已保存到本机，变更通过 Space 同步。',
                'Saved here. Changes sync through Space.',
                'Enregistré ici. Space synchronise les modifications.',
              );
        messenger.showSnackBar(SnackBar(content: Text(message)));
        Navigator.pop(context, true);
      }
    } catch (error) {
      if (mounted) {
        setState(() {
          saving = false;
          failure = '$error';
        });
      }
    }
  }

  @override
  Widget build(BuildContext context) {
    String tr(String zh, String en, String fr) => _text(context, zh, en, fr);
    Widget field(String path, String question, String hint, {int lines = 2}) =>
        Padding(
          padding: const EdgeInsets.only(top: 16),
          child: TextField(
            controller: controllers[path],
            minLines: 1,
            maxLines: lines,
            enabled: !saving && widget.fields[path]?['conflict'] != true,
            decoration: memoryInput(
              context,
              labelText: question,
              hintText: hint,
              floatingLabelBehavior: FloatingLabelBehavior.always,
            ),
          ),
        );
    final styles = [
      (
        tr('简洁', 'Concise', 'Concis'),
        tr(
          '简洁直接，先说结论和下一步。',
          'Be concise. Lead with the answer and next step.',
          'Réponds brièvement, avec la conclusion en premier.',
        ),
      ),
      (
        tr('温和', 'Warm', 'Chaleureux'),
        tr(
          '语气温和自然，耐心倾听，给具体建议。',
          'Listen carefully and offer practical advice in a warm voice.',
          'Écoute et conseille avec douceur.',
        ),
      ),
      (
        tr('严谨', 'Rigorous', 'Rigoureux'),
        tr(
          '实事求是，说明依据和不确定之处，主动指出问题。',
          'Explain evidence and uncertainty, and flag problems.',
          'Précise les sources, les incertitudes et les problèmes.',
        ),
      ),
    ];
    final boundaries = [
      (
        tr('对外发送前询问', 'Ask before sending', 'Avant tout envoi'),
        tr(
          '替我对外发送内容前，先征得我的同意。',
          'Ask me before sending anything on my behalf.',
          'Demande mon accord avant tout envoi en mon nom.',
        ),
      ),
      (
        tr('修改前询问', 'Ask before changes', 'Avant modification'),
        tr(
          '修改我的文件或设置前，先让我确认。',
          'Ask before changing my files or settings.',
          'Demande mon accord avant de modifier mes fichiers ou mes réglages.',
        ),
      ),
    ];
    final draft = widget.draft;
    final persona = widget.fields['persona'] as Map?;
    final editable = !conflict && (draft == null || reviewing);
    final theme = Theme.of(context);
    return MemoryDialog(
      title: Text(mossSetupLabel(context)),
      content: SizedBox(
        width: 520,
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          mainAxisSize: MainAxisSize.min,
          children: [
            field(
              'human/name',
              tr('怎么称呼你？', 'What should I call you?', 'Comment vous appeler ?'),
              tr('称呼或昵称', 'Name or nickname', 'Nom ou surnom'),
              lines: 1,
            ),
            field(
              mossAssistantPath,
              tr('助手名字', 'Assistant name', 'Nom de l’assistant'),
              'MOSS',
              lines: 1,
            ),
            field(
              mossGreetingPath,
              tr('第一句问候', 'First greeting', 'Premier message'),
              tr(
                '可插入 {助手名} 和 {昵称}',
                'Use {assistant} and {name}',
                'Utilisez {assistant} et {prénom}',
              ),
              lines: 4,
            ),
            const SizedBox(height: 14),
            if (widget.fields.values.any((value) => value['conflict'] == true))
              Text(
                tr(
                  '有并发改动，请先到长期记忆比较冲突的版本。',
                  'Compare conflicting versions in Memory first.',
                  'Comparez les versions en conflit dans Mémoire.',
                ),
                style: TextStyle(color: MemoryInk.of(context).danger),
              ),
            if (draft != null) ...[
              Text(
                tr(
                  'Moss 提议的人设 · 尚未生效',
                  'Moss proposal · not active',
                  'Proposition de MOSS · non appliquée',
                ),
                style: theme.textTheme.titleMedium,
              ),
              if (draft['baseVersion'] != (persona?['version'] ?? 0))
                Text(
                  tr(
                    '人设已更新，请对照最新正文合并。',
                    'Your persona changed. Compare with the current text.',
                    'La personnalité a changé. Comparez avec le texte actuel.',
                  ),
                  style: TextStyle(color: MemoryInk.of(context).danger),
                ),
              Text(tr('当前正文', 'Current persona', 'Texte actuel')),
              if (original.isNotEmpty)
                MossGrowthDiff(
                  value: original,
                  other: draft['text'] as String,
                  color: theme.colorScheme.error,
                ),
              const SizedBox(height: 8),
              Text(tr('建议改为', 'Proposed text', 'Texte proposé')),
              MossGrowthDiff(
                value: draft['text'] as String,
                other: original,
                color: MemoryInk.of(context).gold,
              ),
              Wrap(
                spacing: 8,
                children: [
                  if (!reviewing && !conflict)
                    MemoryPill(
                      onPressed: saving
                          ? null
                          : () => setState(() {
                              reviewing = true;
                              guided = false;
                              body.text = draft['text'] as String;
                            }),
                      child: Text(
                        tr(
                          '载入草稿并编辑',
                          'Edit proposal',
                          'Modifier la proposition',
                        ),
                      ),
                    ),
                  MemoryPill(
                    onPressed: saving ? null : () => _save(dismiss: true),
                    child: Text(
                      tr('放弃草稿', 'Dismiss draft', 'Écarter le brouillon'),
                    ),
                  ),
                ],
              ),
            ],
            if (editable) ...[
              Wrap(
                spacing: 8,
                children: [
                  MemoryChoice(
                    label: Text(tr('简短引导', 'Quick setup', 'Guide rapide')),
                    selected: guided,
                    onSelected: saving
                        ? null
                        : (_) => setState(() => guided = true),
                  ),
                  MemoryChoice(
                    label: Text(tr('自由编辑', 'Free editing', 'Édition libre')),
                    selected: !guided,
                    onSelected: saving
                        ? null
                        : (_) => setState(() => guided = false),
                  ),
                ],
              ),
              if (guided) ...[
                const SizedBox(height: 8),
                Text(
                  tr(
                    '你希望我是什么风格？',
                    'What style suits you?',
                    'Quel style préférez-vous ?',
                  ),
                ),
                Wrap(
                  spacing: 6,
                  children: [
                    for (final style in styles)
                      MemoryPill(
                        onPressed: saving
                            ? null
                            : () => _insert(style.$2, boundary: false),
                        child: Text(style.$1),
                      ),
                  ],
                ),
                Text(
                  tr(
                    '哪些操作需要先问你？',
                    'When should I check with you?',
                    'Quand demander votre accord ?',
                  ),
                ),
                Wrap(
                  spacing: 6,
                  children: [
                    for (final boundary in boundaries)
                      MemoryPill(
                        onPressed: saving
                            ? null
                            : () => _insert(boundary.$2, boundary: true),
                        child: Text(boundary.$1),
                      ),
                  ],
                ),
              ],
              const SizedBox(height: 12),
              TextField(
                key: const ValueKey('moss-persona-body'),
                controller: body,
                enabled: !saving,
                minLines: guided ? 2 : 5,
                maxLines: guided ? 5 : 14,
                maxLength: 2400,
                decoration: memoryInput(
                  context,
                  labelText: tr(
                    '人设正文',
                    'Persona text',
                    'Texte de personnalité',
                  ),
                  hintText: tr(
                    '写下希望 Moss 保留的性格、动力和真实事例',
                    'Describe traits, motivations or a real example',
                    'Décrivez le caractère, les motivations ou un exemple réel',
                  ),

                  alignLabelWithHint: true,
                ),
              ),
              ValueListenableBuilder<TextEditingValue>(
                valueListenable: body,
                builder: (_, value, _) => Text(
                  [
                    if (value.text.trim() != original)
                      tr('待保存', 'Unsaved', 'Non enregistré')
                    else if (persona != null)
                      tr('已保存', 'Saved', 'Enregistré'),
                    if (persona != null)
                      mossMemorySourceLabel(context, persona['source']),
                    if (persona != null) 'Space #${persona['version']}',
                  ].join(' · '),
                  style: theme.textTheme.bodySmall,
                ),
              ),
            ],
            field(
              'preferences/collaboration',
              tr('你希望我怎么做事？', 'How should I help?', 'Comment vous aider ?'),
              tr(
                '例如，先给短答，调研完成后再发完整报告',
                'For example, short answers first and a full report later',
                'Par exemple, un résumé puis un rapport complet.',
              ),
              lines: 4,
            ),
            const SizedBox(height: 10),
            Text(
              tr(
                '两种方式共用一份人设，不授予工具权限。仅 MOSS 使用，Space 复制到其他设备。非敏感人设会记录到本机 Git，请勿填写隐私信息。',
                'Optional. Both modes edit one persona and grant no permissions. Only Moss uses it. Space syncs it. Local Git tracks non-sensitive persona text. Keep personal details out.',
                'Facultatif. Les deux modes modifient le même texte sans accorder de droits. Space le synchronise. Git conserve les versions non sensibles. Évitez les données privées.',
              ),
              style: Theme.of(context).textTheme.bodySmall,
            ),
            if (failure != null)
              Text(
                failure!,
                style: TextStyle(color: Theme.of(context).colorScheme.error),
              ),
          ],
        ),
      ),
      actions: [
        MemoryPill(
          onPressed: saving ? null : () => Navigator.pop(context),
          child: Text(context.l10n.cancel),
        ),
        MemoryPill(
          primary: true,
          onPressed: saving ? null : () => _save(),
          child: Text(
            reviewing
                ? tr('确认并保存', 'Confirm and save', 'Confirmer et enregistrer')
                : tr('保存', 'Save', 'Enregistrer'),
          ),
        ),
      ],
    );
  }
}
