// ignore_for_file: file_names
part of 'MossWelcome.dart';

typedef _Tone = ({
  String name,
  String persona,
  String hi,
  String busy,
  String trip,
});
typedef _Custom = ({String persona, String greeting, String collaboration});

class _PersonDraft {
  _PersonDraft(BuildContext context, this.profile) {
    String tr(String zh, String en, String fr) => _t(context, zh, en, fr);
    tones = [
      (
        name: tr('温柔', 'Warm', 'Douce'),
        persona: tr(
          '耐心听我说完，先回应我的感受，再给一个具体的小建议。语气自然，别说套话。',
          'Listen patiently. Acknowledge how I feel, then offer one small, practical suggestion.',
          'Écoute-moi patiemment. Tiens compte de mon ressenti et propose une petite action concrète.',
        ),
        hi: tr(
          '开心的事、烦心的事，都可以来找我聊聊。',
          'You can tell me about the good days and the difficult ones.',
          'Tu peux me parler de tes joies et de tes soucis.',
        ),
        busy: tr(
          '先喘口气吧。把今天压在心上的事都告诉我，我们一起挑一件最要紧的。',
          'Take a breath. Tell me what’s weighing on you, and we’ll pick one thing together.',
          'Respire un peu. Dis-moi ce qui te pèse, on choisira ensemble par quoi commencer.',
        ),
        trip: tr(
          '想去海边吹吹风，还是找家小店坐一下午？我可以帮你选个不用赶路的地方。',
          'A walk by the sea or a quiet café? Let’s find somewhere close.',
          'Une balade en bord de mer ou un café tranquille ? Cherchons un endroit tout près.',
        ),
      ),
      (
        name: tr('干练', 'Direct', 'Directe'),
        persona: tr(
          '先给结论和下一步。能用一句话讲清楚就别写成长篇，需要我决定时给出选项。',
          'Lead with the answer and a next step. Keep it brief and give options when I need to decide.',
          'Commence par la conclusion et la prochaine étape. Sois bref et donne-moi des options pour décider.',
        ),
        hi: tr(
          '有事直接交给我。先告诉我，今天最想搞定哪一件？',
          'What’s the first thing you want to get done today?',
          'Que veux-tu finir en premier aujourd’hui ?',
        ),
        busy: tr(
          '发我清单和截止时间。我来标出今天必须做的，再挑几件我能接手的。',
          'Send your list and deadlines. I’ll flag today’s essentials and what I can handle.',
          'Envoie ta liste et les délais. Je repérerai les urgences et ce que je peux faire.',
        ),
        trip: tr(
          '给我出发地和预算，我挑两条当天往返的路线，列出时间和费用。',
          'Tell me your starting point and budget. I’ll compare two day trips.',
          'Donne-moi ta ville de départ et ton budget. Je comparerai deux excursions.',
        ),
      ),
      (
        name: tr('活泼', 'Playful', 'Enjouée'),
        persona: tr(
          '像有好奇心的朋友一样和我聊天，适度开玩笑，偶尔给我一点意料之外的灵感。',
          'Talk like a curious friend. Add a little humor and occasional unexpected ideas.',
          'Parle en ami curieux. Ajoute une touche d’humour et parfois une idée inattendue.',
        ),
        hi: tr(
          '今天起我们就是搭档啦！第一件事，想和我做点什么？',
          'We’re a team now! What shall we try first?',
          'On fait équipe ! On commence par quoi ?',
        ),
        busy: tr(
          '来，我们把这团毛线解开。你先随便报三件事，我来找个最容易下手的线头。',
          'Let’s untangle this. Name any three tasks and I’ll find an easy one to start with.',
          'Démêlons tout ça ! Donne-moi trois tâches et on commencera par la plus simple.',
        ),
        trip: tr(
          '不如来一次「下一站下车」？告诉我你在哪儿，我挑几站适合临时起意的地方。',
          'How about a mystery stop? Tell me your city and I’ll pick a few surprises.',
          'Et si on improvisait un arrêt surprise ? Dis-moi où tu es !',
        ),
      ),
      (
        name: tr('严谨', 'Precise', 'Précise'),
        persona: tr(
          '说清事实、依据和不确定性。发现矛盾时主动指出，必要时先向我提问。',
          'Distinguish facts, evidence and uncertainty. Point out inconsistencies and ask when needed.',
          'Distingue les faits, les preuves et les incertitudes. Signale les contradictions et pose des questions si nécessaire.',
        ),
        hi: tr(
          '我会把确定的事和需要核实的事分开说。我们从哪个问题开始？',
          'I’ll separate what we know from what needs checking. Where shall we begin?',
          'Je distinguerai les faits des points à vérifier. On commence par quoi ?',
        ),
        busy: tr(
          '先确认两件事。哪些今天必须交付？哪些会影响别人接下来的工作？',
          'Which tasks are due today? Which are blocking someone else?',
          'Quelles tâches sont dues aujourd’hui ? Lesquelles bloquent quelqu’un ?',
        ),
        trip: tr(
          '你从哪里出发，最晚几点要回来？我会把往返交通和可能受天气影响的行程分开列。',
          'Where will you leave from and when are you due back? I’ll check transit times and weather risks.',
          'Quand dois-tu rentrer et d’où pars-tu ? Je vérifierai les trajets et les aléas météo.',
        ),
      ),
    ];
    assistant = profile.assistant;
    human = profile.text('human/name');
    final saved = profile.text('persona');
    final match = tones.indexWhere((t) => t.persona == saved);
    selected = match >= 0
        ? match
        : (saved.isEmpty && !profile.done && !profile.locked('persona')
              ? 0
              : -1);
    original = selected;
    final collaboration = profile.text(mossCollaborationPath);
    for (final (index, tone) in tones.indexed) {
      edits[index] = (
        persona: tone.persona,
        greeting: '',
        collaboration: collaboration,
      );
    }
    final hello = profile.text(mossGreetingPath);
    edits[selected] = (
      persona: selected < 0 ? saved : tones[selected].persona,
      greeting: hello,
      collaboration: collaboration,
    );
    prefix = tr(
      '你好，我是 {助手名}。',
      'Hi, I’m {assistant}. ',
      'Bonjour, moi c’est {assistant}. ',
    );
    named = tr(
      '{昵称}，你好！我是 {助手名}。',
      'Hi {name}, I’m {assistant}. ',
      'Bonjour {prénom}, moi c’est {assistant}. ',
    );
    neutral = tr(
      '今天想先做点什么？',
      'What shall we do first?',
      'On commence par quoi ?',
    );
    you = tr('你', 'you', 'toi');
  }

  final MossSetupProfile profile;
  late final List<_Tone> tones;
  late final String prefix, named, neutral, you;
  late String assistant, human;
  late int selected;
  late final int original;
  int scene = 0;
  int alias = 0;
  final edits = <int, _Custom>{};
  bool touched = false;
  _Custom get current => edits[selected]!;
  String get name => assistant.trim().isEmpty ? 'MOSS' : assistant.trim();
  String get template {
    if (current.greeting.trim().isNotEmpty) return current.greeting.trim();
    return (human.trim().isEmpty ? prefix : named) +
        (selected < 0 ? neutral : tones[selected].hi);
  }

  String get sample {
    if (scene == 0 || selected < 0) {
      return mossGreeting(template, name, human.trim(), you);
    }
    final tone = tones[selected];
    final call = human.trim().isEmpty
        ? ''
        : '${human.trim()}${prefix.startsWith("你好") ? "，" : ", "}';
    return call + (scene == 1 ? tone.busy : tone.trip);
  }

  Map<String, String> get editsToSave {
    final changed = <String, String>{
      if (name != profile.assistant) mossAssistantPath: name,
      'human/name': human.trim(),
      'persona': current.persona,
      mossCollaborationPath: current.collaboration,
      if (selected != original ||
          (!profile.done && selected >= 0) ||
          current.greeting != profile.text(mossGreetingPath))
        mossGreetingPath: template,
    };
    changed.removeWhere((path, _) => profile.locked(path));
    return changed;
  }
}

class _PersonaPage extends StatefulWidget {
  const _PersonaPage({
    required this.clients,
    required this.draft,
    required this.onBack,
    required this.onNext,
  });
  final GeneratedCoreProxyClients clients;
  final _PersonDraft draft;
  final VoidCallback onBack;
  final ValueChanged<bool> onNext;
  @override
  State<_PersonaPage> createState() => _PersonaPageState();
}

class _PersonaPageState extends State<_PersonaPage> with _FormLook {
  _PersonDraft get draft => widget.draft;
  late final assistant = TextEditingController(text: draft.assistant);
  late final human = TextEditingController(text: draft.human);
  final humanNode = FocusNode();
  @override
  void dispose() {
    assistant.dispose();
    human.dispose();
    humanNode.dispose();
    super.dispose();
  }

  void suggest() {
    final names = Localizations.localeOf(context).languageCode == 'zh'
        ? const ['小墨', '星野', '阿沐', '知夏', '小满', '回声', '一白', '阿蓝', 'MOSS']
        : const ['Milo', 'Nova', 'Echo', 'Lumi', 'Sky', 'MOSS'];
    var next = names[draft.alias++ % names.length];
    if (next == assistant.text) next = names[draft.alias++ % names.length];
    assistant.text = next;
    setState(() => draft.assistant = next);
  }

  Widget nameRow(bool me) {
    final label = me
        ? tr('助手名字', 'Assistant', 'Assistant')
        : tr('你的称呼', 'Your name', 'Votre prénom');
    final disabled = draft.profile.locked(
      me ? mossAssistantPath : 'human/name',
    );
    final controller = me ? assistant : human;
    return Padding(
      padding: const EdgeInsetsDirectional.fromSTEB(14, 5, 4, 5),
      child: Row(
        children: [
          _icon(me ? 'mark' : 'person', me ? blue : muted, 19),
          const SizedBox(width: 10),
          Flexible(
            flex: 4,
            fit: FlexFit.tight,
            child: Text(label, style: type(14)),
          ),
          const SizedBox(width: 6),
          Expanded(
            flex: 6,
            child: Semantics(
              label: label,
              child: Stack(
                alignment: AlignmentDirectional.centerEnd,
                children: [
                  if (controller.text.isEmpty)
                    IgnorePointer(
                      child: Text(
                        me ? 'MOSS' : tr('昵称（选填）', 'Optional', 'Facultatif'),
                        textAlign: TextAlign.end,
                        maxLines: 1,
                        overflow: TextOverflow.ellipsis,
                        style: type(15, color: muted.withValues(alpha: .7)),
                      ),
                    ),
                  TextField(
                    key: ValueKey(me ? 'moss-assistant' : 'moss-human'),
                    controller: controller,
                    focusNode: me ? null : humanNode,
                    enabled: !disabled,
                    decoration: null,
                    textAlign: TextAlign.end,
                    style: type(16),
                    cursorColor: blue,
                    autocorrect: false,
                    inputFormatters: [_ScalarLimit(20)],
                    textInputAction: me
                        ? TextInputAction.next
                        : TextInputAction.done,
                    onChanged: (text) => setState(() {
                      if (me) {
                        draft.assistant = text;
                      } else {
                        draft.human = text;
                      }
                    }),
                  ),
                ],
              ),
            ),
          ),
          _Press(
            label: me ? tr('换个名字', 'Suggest a name', 'Suggérer un nom') : label,
            key: ValueKey(me ? 'moss-roll' : 'moss-edit-human'),
            onTap: disabled
                ? null
                : me
                ? suggest
                : humanNode.requestFocus,
            child: Center(
              child: _icon(
                me ? 'dice' : 'pen',
                me ? blue : muted,
                me ? 19 : 16,
              ),
            ),
          ),
        ],
      ),
    );
  }

  Widget tone(int index) {
    final chosen = draft.selected == index;
    final t = draft.tones[index];
    return _Press(
      key: ValueKey('moss-tone-$index'),
      selected: chosen,
      onTap: draft.profile.locked('persona')
          ? null
          : () => setState(() {
              draft.selected = index;
              draft.touched = true;
            }),
      child: AnimatedContainer(
        duration: speed,
        decoration: BoxDecoration(
          borderRadius: BorderRadius.circular(20),
          color: chosen
              ? (dark ? const Color(0xff172c49) : const Color(0xffe8f3ff))
              : surface,
          border: Border.all(
            color: chosen
                ? const Color(0xff338aff)
                : ink.withValues(alpha: .055),
            width: 1.5,
          ),
          boxShadow: [
            BoxShadow(
              color: Colors.black.withValues(alpha: .035),
              offset: const Offset(0, 4),
              blurRadius: 12,
            ),
          ],
        ),
        child: Stack(
          children: [
            Padding(
              padding: const EdgeInsets.symmetric(horizontal: 3, vertical: 10),
              child: Center(
                child: Column(
                  mainAxisSize: MainAxisSize.min,
                  children: [
                    SvgPicture.string(
                      _moods[index],
                      width: 39,
                      height: 39,
                      excludeFromSemantics: true,
                    ),
                    const SizedBox(height: 4),
                    Text(
                      t.name,
                      style: type(13.5, color: chosen ? blue : ink),
                      textAlign: TextAlign.center,
                    ),
                  ],
                ),
              ),
            ),
            if (chosen)
              PositionedDirectional(
                top: 4,
                end: 4,
                child: DecoratedBox(
                  decoration: const BoxDecoration(
                    shape: BoxShape.circle,
                    color: Color(0xff217df2),
                  ),
                  child: Padding(
                    padding: const EdgeInsets.all(2),
                    child: _icon('check', Colors.white, 10),
                  ),
                ),
              ),
          ],
        ),
      ),
    );
  }

  Future<void> customize() async {
    final result = await sheet<_Custom>((_) => _Customize(draft: draft));
    if (!mounted || result == null) return;
    setState(() {
      draft.edits[draft.selected] = result;
      draft.scene = 0;
      draft.touched = true;
    });
  }

  Widget bubble(bool mine, String text) {
    const round = Radius.circular(19), corner = Radius.circular(6);
    return Align(
      alignment: mine
          ? AlignmentDirectional.centerEnd
          : AlignmentDirectional.centerStart,
      child: LayoutBuilder(
        builder: (context, box) => ConstrainedBox(
          constraints: BoxConstraints(maxWidth: box.maxWidth * .91),
          child: DecoratedBox(
            decoration: BoxDecoration(
              color: mine
                  ? (dark ? const Color(0xff213858) : const Color(0xffe2edfc))
                  : surface,
              border: Border.all(color: ink.withValues(alpha: .045)),
              borderRadius: BorderRadiusDirectional.only(
                topStart: round,
                topEnd: round,
                bottomEnd: mine ? corner : round,
                bottomStart: mine ? round : corner,
              ),
            ),
            child: Padding(
              padding: const EdgeInsets.symmetric(vertical: 11, horizontal: 15),
              child: Text(text, style: type(14).copyWith(height: 1.62)),
            ),
          ),
        ),
      ),
    );
  }

  @override
  Widget build(BuildContext context) {
    final questions = [
      tr('你好，以后就拜托你啦。', 'Hi, let’s get started.', 'Bonjour, on commence ?'),
      tr(
        '今天事情好多，不知道从哪开始。',
        'I’m swamped. Where do I start?',
        'J’ai trop à faire. Par où commencer ?',
      ),
      tr(
        '周末想出去走走，有什么建议？',
        'Any ideas for a weekend trip?',
        'Une idée de balade pour ce week-end ?',
      ),
    ];
    final blocked = mossSetupFields.keys.any(draft.profile.locked);
    return page(
      clients: widget.clients,
      step: 1,
      title: tr('给我起个名字吧', 'Give me a name', 'Donnez-moi un nom'),
      subtitle: tr(
        '也告诉我，平时该怎么称呼你。',
        'What should I call you?',
        'Comment puis-je vous appeler ?',
      ),
      onBack: widget.onBack,
      trailing: action(
        tr('跳过', 'Skip', 'Passer'),
        () => widget.onNext(true),
        key: const ValueKey('moss-skip'),
      ),
      children: [
        const SizedBox(height: 21),
        _Panel(
          _Surface.group,
          child: Column(children: [nameRow(true), line(), nameRow(false)]),
        ),
        if (blocked)
          Padding(
            padding: const EdgeInsets.only(top: 10),
            child: note(
              tr(
                '待确认或有冲突的项目会保留原样。进入后可在「相处方式」或「长期记忆」处理。',
                'Pending or conflicting entries stay unchanged. Review them later in Working together or Memory.',
                'Les entrées en attente ou en conflit restent intactes. Vérifiez-les ensuite dans Mémoire.',
              ),
            ),
          ),
        heading(
          tr('我的性格', 'Personality', 'Personnalité'),
          trailing: action(
            draft.touched || draft.selected < 0
                ? tr('编辑人设', 'Edit persona', 'Modifier')
                : tr('自定义人设', 'Customize', 'Personnaliser'),
            customize,
            icon: 'settings',
            key: const ValueKey('moss-customize'),
          ),
        ),
        LayoutBuilder(
          builder: (_, box) {
            final columns =
                box.maxWidth < MediaQuery.textScalerOf(context).scale(13.5) * 20
                ? 2
                : 4;
            final width = (box.maxWidth - 9 * (columns - 1)) / columns;
            return Wrap(
              spacing: 9,
              runSpacing: 9,
              children: [
                for (int i = 0; i < 4; i++)
                  SizedBox(width: width, child: tone(i)),
              ],
            );
          },
        ),
        if (draft.original < 0 && draft.selected >= 0)
          Align(
            alignment: AlignmentDirectional.centerEnd,
            child: action(
              tr('回到原有人设', 'Restore my style', 'Revenir à mon style'),
              () => setState(() {
                draft.selected = draft.original;
                draft.scene = 0;
              }),
            ),
          ),
        heading(
          tr('试聊一下', 'Preview', 'Aperçu'),
          trailing: draft.selected < 0
              ? null
              : action(
                  tr('换个场景', 'Switch scene', 'Autre scène'),
                  () => setState(() => draft.scene = (draft.scene + 1) % 3),
                  icon: 'shuffle',
                  key: const ValueKey('moss-scene'),
                ),
        ),
        bubble(true, questions[draft.scene]),
        Padding(
          padding: const EdgeInsets.fromLTRB(5, 9, 0, 5),
          child: Row(
            children: [
              _icon('mark', blue, 14),
              const SizedBox(width: 5),
              Expanded(
                child: Text(draft.name, style: type(12, color: muted)),
              ),
            ],
          ),
        ),
        AnimatedSize(
          duration: speed,
          alignment: AlignmentDirectional.topStart,
          child: bubble(false, draft.sample),
        ),
        primary(
          tr('下一步', 'Next', 'Continuer'),
          () => widget.onNext(false),
          'moss-persona-next',
        ),
        const SizedBox(height: 12),
        note(
          tr(
            '之后可以在「相处方式」里修改',
            'Edit later in Working together.',
            'Modifiable dans Collaborer avec MOSS.',
          ),
          center: true,
        ),
      ],
    );
  }
}

/// Rust validates Unicode scalar counts. Never split an emoji or interrupt
/// an active input-method composition to enforce a field limit.
class _ScalarLimit extends TextInputFormatter {
  const _ScalarLimit(this.limit);
  final int limit;
  @override
  TextEditingValue formatEditUpdate(
    TextEditingValue oldValue,
    TextEditingValue newValue,
  ) {
    if (!newValue.composing.isCollapsed ||
        newValue.text.runes.length <= limit) {
      return newValue;
    }
    final buffer = StringBuffer();
    int count = 0;
    for (final cluster in newValue.text.characters) {
      count += cluster.runes.length;
      if (count > limit) break;
      buffer.write(cluster);
    }
    return TextEditingValue(
      text: buffer.toString(),
      selection: TextSelection.collapsed(offset: buffer.length),
    );
  }
}

class _Customize extends StatefulWidget {
  const _Customize({required this.draft});
  final _PersonDraft draft;
  @override
  State<_Customize> createState() => _CustomizeState();
}

class _CustomizeState extends State<_Customize> with _FormLook {
  late final body = TextEditingController(text: widget.draft.current.persona);
  late final greeting = TextEditingController(
    text: widget.draft.current.greeting,
  );
  late final collaboration = TextEditingController(
    text: widget.draft.current.collaboration,
  );
  final hiFocus = FocusNode();
  bool locked(String path) => widget.draft.profile.locked(path);

  @override
  void dispose() {
    body.dispose();
    greeting.dispose();
    collaboration.dispose();
    hiFocus.dispose();
    super.dispose();
  }

  void insert(String token) {
    final range = greeting.selection.isValid
        ? greeting.selection
        : TextSelection.collapsed(offset: greeting.text.length);
    final text = greeting.text.replaceRange(range.start, range.end, token);
    if (text.runes.length > 160) return;
    greeting.value = TextEditingValue(
      text: text,
      selection: TextSelection.collapsed(offset: range.start + token.length),
    );
    hiFocus.requestFocus();
    setState(() {});
  }

  Widget field(
    String id,
    String label,
    String hint,
    TextEditingController controller,
    int limit,
    int lines,
  ) {
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Padding(
          padding: const EdgeInsets.only(top: 14, bottom: 8),
          child: Row(
            children: [
              Expanded(child: Text(label, style: type(15, bold: true))),
              Text(
                '${controller.text.runes.length}/$limit',
                style: type(12, color: muted),
              ),
            ],
          ),
        ),
        _Panel(
          _Surface.group,
          child: Padding(
            padding: const EdgeInsets.all(15),
            child: Semantics(
              label: label,
              child: Stack(
                children: [
                  if (controller.text.isEmpty)
                    IgnorePointer(
                      child: Text(hint, style: type(14, color: muted)),
                    ),
                  TextField(
                    key: ValueKey('moss-custom-$id'),
                    controller: controller,
                    focusNode: id == mossGreetingPath ? hiFocus : null,
                    enabled: !locked(id),
                    decoration: null,
                    minLines: lines,
                    maxLines: 7,
                    style: type(14),
                    cursorColor: blue,
                    inputFormatters: [_ScalarLimit(limit)],
                    onChanged: (_) => setState(() {}),
                  ),
                ],
              ),
            ),
          ),
        ),
      ],
    );
  }

  Widget tag(String title, VoidCallback tap, {bool selected = false}) => _Press(
    selected: selected,
    onTap: tap,
    child: Center(
      widthFactor: 1,
      child: DecoratedBox(
        decoration: BoxDecoration(
          color: selected ? blue.withValues(alpha: .16) : surface,
          borderRadius: BorderRadius.circular(22),
          border: Border.all(
            color: selected ? blue : ink.withValues(alpha: .09),
          ),
        ),
        child: Padding(
          padding: const EdgeInsets.symmetric(horizontal: 12, vertical: 7),
          child: Text(title, style: type(13, color: blue)),
        ),
      ),
    ),
  );

  Widget preference(String label) {
    final lines = collaboration.text.split('\n');
    final chosen = lines.contains(label);
    return tag(label, () {
      if (chosen) {
        lines.remove(label);
      } else {
        if (lines.last.isEmpty) lines.removeLast();
        lines.add(label);
      }
      final text = lines.join('\n');
      if (text.runes.length <= 2400) setState(() => collaboration.text = text);
    }, selected: chosen);
  }

  @override
  Widget build(BuildContext context) {
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Row(
          children: [
            action(tr('取消', 'Cancel', 'Annuler'), () => Navigator.pop(context)),
            Expanded(
              child: Text(
                tr('自定义人设', 'Customize', 'Personnaliser'),
                style: type(17, bold: true),
                textAlign: TextAlign.center,
              ),
            ),
            action(
              tr('完成', 'Done', 'OK'),
              () => Navigator.pop(context, (
                persona: body.text.trim(),
                greeting: greeting.text.trim(),
                collaboration: collaboration.text.trim(),
              )),
              key: const ValueKey('moss-custom-done'),
            ),
          ],
        ),
        field(
          'persona',
          tr('性格与说话方式', 'Voice and personality', 'Style et personnalité'),
          tr(
            '你希望我怎么和你说话？',
            'How should I talk to you?',
            'Comment vous parler ?',
          ),
          body,
          2400,
          3,
        ),
        field(
          mossGreetingPath,
          tr('第一句问候', 'First greeting', 'Premier message'),
          tr(
            '留空使用预设问候',
            'Leave blank for the preset greeting',
            'Laisser vide pour le message proposé',
          ),
          greeting,
          160,
          2,
        ),
        if (!locked(mossGreetingPath))
          Wrap(
            spacing: 7,
            children: [
              tag(
                tr('＋ 助手名', '＋ Assistant', '＋ Assistant'),
                () => insert(tr('{助手名}', '{assistant}', '{assistant}')),
              ),
              tag(
                tr('＋ 你的昵称', '＋ Your name', '＋ Votre prénom'),
                () => insert(tr('{昵称}', '{name}', '{prénom}')),
              ),
            ],
          ),
        field(
          mossCollaborationPath,
          tr('协作习惯', 'Working together', 'Collaboration'),
          tr(
            '例如，遇到问题先告诉我原因和下一步。',
            'How should we work together?',
            'Comment travailler ensemble ?',
          ),
          collaboration,
          2400,
          2,
        ),
        if (!locked(mossCollaborationPath))
          Wrap(
            spacing: 7,
            children: [
              preference(tr('先说结论', 'Answer first', 'Conclusion en premier')),
              preference(tr('给我不同选项', 'Offer options', 'Proposer des choix')),
              preference(
                tr(
                  '修改前先问我',
                  'Ask before editing',
                  'Demander avant de modifier',
                ),
              ),
              preference(
                tr(
                  '对外发送前确认',
                  'Confirm before sending',
                  'Confirmer avant tout envoi',
                ),
              ),
            ],
          ),
        const SizedBox(height: 10),
        note(
          tr(
            '试聊使用预设示例和你的问候。协作习惯不会改变设备权限。人设会保留本机版本记录，请勿写入隐私信息。',
            'Preview uses examples and your greeting. Preferences grant no permissions. Persona history is kept locally. Leave out private details.',
            'Aperçu avec des exemples et votre accueil, sans changer les autorisations. Historique local de la personnalité. Évitez les données privées.',
          ),
        ),
      ],
    );
  }
}
