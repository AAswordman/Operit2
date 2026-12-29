// ignore_for_file: file_names
import 'dart:convert';
import 'dart:math' as math;

import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';

import '../../../core/proxy/generated/CoreProxyClients.g.dart';
import 'MossChrome.dart';
import 'MossDeployment.dart';
import 'MossPress.dart';
import 'MossReceiptLink.dart';
import 'MossReplyActivity.dart';
import 'MossTaskReceipt.dart';

typedef _Ticket = ({MossReceiptKey run, String revision, String request});
typedef _Row = Map<String, Object?>;

Future<List<Map<String, Object?>>> submitMossAsk(
  GeneratedCoreProxyClients clients, {
  required MossReceiptKey run,
  required String revision,
  required String request,
  required String answer,
}) async {
  final result = await clients.chatRuntimeHolderMain.manageMossSchedules(
    targetNodeId: run.worker,
    command: {
      'kind': 'reply', 'id': run.id, 'dueAt': run.dueAt,
      'revision': revision, 'requestId': request, 'text': answer,
    },
  ).timeout(const Duration(seconds: 15));
  if (result is! List) throw const FormatException('Invalid ASK reply');
  final rows = [for (final row in result) _Row.from(row as Map)];
  if (!rows.any((row) =>
      mossReceiptOccurrence(row) == run && row['snapshot'] != true &&
      mossReceiptRevision(row['revision']) != null &&
      row['revision'] != revision && row['requestId'] != request &&
      row['status'] is String)) {
    throw const FormatException('ASK reply was not confirmed');
  }
  MossActivityFeed.of(clients).markAnswered(run, request);
  return rows;
}

String _tr(BuildContext c, String zh, String en, String fr) =>
    switch (Localizations.localeOf(c).languageCode) {
      'zh' => zh,
      'fr' => fr,
      _ => en,
    };

bool mossValidAskForm(Map task) {
  if (task['title'] is! String || task['question'] is! String) return false;
  final fields = task['fields'];
  if (fields == null) return true;
  if (task['status'] != 'waiting_user' || fields is! List ||
      fields.isEmpty || fields.length > 6) {
    return false;
  }
  bool valid(Object? text) => text is String && text.trim().isNotEmpty && text.runes.length <= 96;
  final labels = <String>{};
  for (final field in fields) {
    if (field is! Map || !valid(field['label']) || !labels.add(field['label'] as String)) {
      return false;
    }
    final options = field['options'];
    if (options != null && (options is! List || options.length > 8 ||
        !options.every(valid) || options.toSet().length != options.length)) {
      return false;
    }
  }
  return true;
}

/// The form occupies space inside its reply for as long as this request is live.
class MossInlineAsk extends StatelessWidget {
  const MossInlineAsk({super.key, required this.clients, required this.anchor});
  final GeneratedCoreProxyClients clients;
  final MossAskAnchor anchor;

  @override
  Widget build(BuildContext context) {
    final local = MossReplica.localNodeOf(context);
    if (local == null) return const SizedBox.shrink();
    final feed = MossActivityFeed.of(clients);
    return ListenableBuilder(
      listenable: feed.changesFor(anchor.run),
      builder: (context, _) {
        final question = feed.question(anchor.run);
        Widget child = const SizedBox.shrink();
        if (question != null &&
            (anchor.request == null || anchor.request == question.request) &&
            !feed.wasAnswered(anchor.run, question.request)) {
          final ticket = (run: anchor.run, revision: question.revision, request: question.request);
          child = _LiveAsk(
            key: ValueKey((clients.bridge, local, ticket)),
            clients: clients,
            local: local,
            ticket: ticket,
          );
        }
        return AnimatedSize(
          duration: MediaQuery.disableAnimationsOf(context)
              ? Duration.zero : const Duration(milliseconds: 180),
          curve: Curves.easeOutCubic,
          alignment: Alignment.topLeft,
          child: child,
        );
      },
    );
  }
}

class _LiveAsk extends StatefulWidget {
  const _LiveAsk({super.key, required this.clients, required this.local,
    required this.ticket});
  final GeneratedCoreProxyClients clients;
  final String local;
  final _Ticket ticket;

  @override
  State<_LiveAsk> createState() => _LiveAskState();
}

class _LiveAskState extends State<_LiveAsk> with AutomaticKeepAliveClientMixin<_LiveAsk> {
  late Future<_Row?> question = _read();
  bool folded = false;
  _Ticket get ticket => widget.ticket;
  @override
  bool get wantKeepAlive => true;

  _Row get reference => {
    'id': ticket.run.id, 'dueAt': ticket.run.dueAt,
    'revision': ticket.revision, 'requestId': ticket.request,
  };

  Future<bool> _allowed() async {
    if (ticket.run.worker == widget.local) return true;
    final scope = await MossDeployment.inspect(widget.clients, widget.local);
    return scope.selected.contains(ticket.run.worker);
  }

  Future<_Row?> _read() async {
    final allowed = await _allowed();
    if (!mounted || !allowed) return null;
    final result = await widget.clients.chatRuntimeHolderMain.manageMossSchedules(
      targetNodeId: ticket.run.worker,
      command: {'kind': 'ask_view', ...reference},
    ).timeout(const Duration(seconds: 8));
    if (result is! Map || reference.entries.any((e) => result[e.key] != e.value) ||
        !mossValidAskForm(result) || !mossIsAskStatus(result['status'])) {
      throw const FormatException();
    }
    return _Row.from(result);
  }

  Future<void> _reply(String value) async {
    final allowed = await _allowed();
    if (!allowed || !mounted) throw const FormatException();
    final feed = MossActivityFeed.of(widget.clients);
    final latest = feed.question(ticket.run);
    if (latest?.request != ticket.request || latest?.revision != ticket.revision ||
        feed.wasAnswered(ticket.run, ticket.request)) {
      throw const FormatException();
    }
    await submitMossAsk(widget.clients, run: ticket.run, revision: ticket.revision,
      request: ticket.request, answer: value);
  }

  @override
  Widget build(BuildContext context) {
    super.build(context);
    return FutureBuilder<_Row?>(
      future: question,
      builder: (context, snapshot) {
        if (snapshot.connectionState != ConnectionState.done) {
          return const SizedBox.shrink();
        }
        if (snapshot.hasError) {
          return Padding(
            padding: const EdgeInsets.only(top: 10),
            child: _Tag(
              text: _tr(context, 'ASK · 重新获取问题', 'ASK · Reload question', 'ASK · Actualiser'),
              tap: () => setState(() => question = _read()),
            ),
          );
        }
        final row = snapshot.data;
        if (row == null) return const SizedBox.shrink();
        return Padding(
          padding: const EdgeInsets.only(top: 10),
          child: MossAskPanel(
            task: row,
            folded: folded,
            onCollapse: () => setState(() => folded = !folded),
            onAnswer: _reply,
          ),
        );
      },
    );
  }
}

class MossAskPanel extends StatefulWidget {
  const MossAskPanel({super.key, required this.task, required this.onAnswer,
    this.onCollapse, this.folded = false});

  final Map<String, Object?> task;
  final Future<void> Function(String) onAnswer;
  final VoidCallback? onCollapse;
  final bool folded;

  @override
  State<MossAskPanel> createState() => _PanelState();
}

class _PanelState extends State<MossAskPanel> {
  final focus = FocusNode();
  late final structured = widget.task['fields'] is List &&
      (widget.task['fields'] as List).isNotEmpty;
  late final fields = structured
      ? (widget.task['fields'] as List).whereType<Map>().toList()
      : <Map>[{'label': widget.task['question'] as String}];
  late final drafts = List.generate(fields.length, (_) => TextEditingController());
  late final picks = List<String?>.filled(fields.length, null);
  int page = 0;
  bool sending = false;
  bool failed = false;

  bool get login => widget.task['status'] == 'waiting_login';
  String answer(int i) => picks[i] ?? drafts[i].text.trim();
  String tr(String zh, String en, String fr) => _tr(context, zh, en, fr);

  @override
  void dispose() {
    focus.dispose();
    for (final draft in drafts) {
      draft.dispose();
    }
    super.dispose();
  }

  void go(int i) {
    focus.unfocus();
    setState(() {
      page = i;
      failed = false;
    });
  }

  void choose(String option) {
    focus.unfocus();
    setState(() {
      picks[page] = picks[page] == option ? null : option;
      failed = false;
    });
  }

  Future<void> send(String value) async {
    if (sending) return;
    focus.unfocus();
    setState(() { sending = true; failed = false; });
    try {
      await widget.onAnswer(value);
    } catch (_) {
      if (mounted) setState(() { failed = true; sending = false; });
    }
  }

  @override
  Widget build(BuildContext context) {
    final title = widget.task['title'] as String;
    if (widget.folded) {
      return _Tag(text: 'ASK  ·  $title', tap: widget.onCollapse, selected: true);
    }
    final c = MossChrome.of(context);
    final options = (fields[page]['options'] as List?)?.whereType<String>() ?? const <String>[];
    final values = List.generate(fields.length, answer);
    final body = login ? 'Sign-in completed by the user. Verify the current page.'
        : structured ? jsonEncode(values) : values.single;
    final last = page == fields.length - 1;
    final tooLong = values.fold<int>(0, (n, v) => n + v.runes.length) > 2000;
    final ready = !sending && !tooLong &&
        (login || (answer(page).isNotEmpty && (!last || !values.contains(''))));
    final next = sending ? tr('正在发送…', 'Sending…', 'Envoi…')
        : login ? tr('我已登录，继续', 'Signed in, continue', 'Connecté, continuer')
        : last ? tr('确认并继续', 'Send answers', 'Confirmer')
        : tr('下一题', 'Next', 'Suivant');

    return TweenAnimationBuilder<double>(
      tween: Tween(begin: 0.0, end: 1.0),
      duration: MediaQuery.disableAnimationsOf(context)
          ? Duration.zero : const Duration(milliseconds: 210),
      curve: Curves.easeOutCubic,
      builder: (_, value, child) => Transform.translate(
        offset: Offset(0, (1 - value) * 4),
        child: Opacity(opacity: value, child: child),
      ),
      child: ConstrainedBox(
        constraints: const BoxConstraints(maxWidth: 590),
        child: DecoratedBox(
          decoration: BoxDecoration(
            color: c.composer,
            borderRadius: BorderRadius.circular(15),
          ),
          child: CustomPaint(
            painter: _Sky(c.dark, page, fields.length),
            child: DefaultTextStyle(
              style: TextStyle(fontSize: 14, height: 1.45, color: c.text),
              child: Padding(
                padding: const EdgeInsets.fromLTRB(18, 10, 14, 14),
                child: Column(
                  mainAxisSize: MainAxisSize.min,
                  crossAxisAlignment: CrossAxisAlignment.stretch,
                  children: [
                    Row(children: [
                      CustomPaint(size: const Size.square(16), painter: _AskSpark(c.accent)),
                      const SizedBox(width: 8),
                      Text('ASK', style: TextStyle(fontSize: 11, letterSpacing: 1.8,
                          fontWeight: FontWeight.w800, color: c.accent)),
                      const SizedBox(width: 12),
                      Expanded(child: Text(title, maxLines: 1, overflow: TextOverflow.ellipsis,
                        style: TextStyle(color: c.text, fontSize: 13, fontWeight: FontWeight.w600))),
                      if (fields.length > 1)
                        Text('${page + 1} / ${fields.length}', style: TextStyle(color: c.muted, fontSize: 12)),
                      if (widget.onCollapse case final collapse?)
                        MossPress(
                          label: tr('收起问题', 'Collapse', 'Réduire'),
                          onTap: sending ? null : () { focus.unfocus(); collapse(); },
                          child: CustomPaint(painter: _Mark(c.text, fold: true)),
                        ),
                    ]),
                    if (widget.task['externalAgent'] case final String agent)
                      Text('Agent  ·  $agent', style: TextStyle(color: c.attention, fontSize: 12)),
                    if (structured)
                      Text(widget.task['question'] as String,
                          style: TextStyle(fontSize: 13, color: c.muted)),
                    if (last && fields.length > 1)
                      Padding(
                        padding: const EdgeInsets.only(top: 8),
                        child: Wrap(spacing: 6, runSpacing: 5, children: [
                          for (int i = 0; i < page; i++)
                            MossPress(
                              minimumSize: 36,
                              onTap: sending ? null : () => go(i),
                              child: DecoratedBox(
                                decoration: BoxDecoration(
                                  color: c.accent.withValues(alpha: .08),
                                  borderRadius: BorderRadius.circular(11),
                                ),
                                child: Padding(
                                  padding: const EdgeInsets.symmetric(horizontal: 10, vertical: 7),
                                  child: Text('${fields[i]['label']}  ·  ${values[i]}',
                                    maxLines: 1, overflow: TextOverflow.ellipsis,
                                    style: TextStyle(fontSize: 13, color: c.onSelected)),
                                ),
                              ),
                            ),
                        ]),
                      ),
                    const SizedBox(height: 9),
                    Text(fields[page]['label'] as String, style: TextStyle(
                      fontSize: 18, height: 1.32, fontWeight: FontWeight.w700, color: c.ink)),
                    const SizedBox(height: 12),
                    if (login)
                      Text(tr('请在浏览器完成登录，勿在对话中输入密码或验证码。',
                        'Sign in in the browser. Keep passwords and codes out of chat.',
                        'Connectez-vous dans le navigateur. Ne saisissez aucun code ici.'))
                    else ...[
                      if (options.isNotEmpty)
                        Padding(
                          padding: const EdgeInsets.only(bottom: 8),
                          child: Wrap(spacing: 7, runSpacing: 6, children: [
                            for (final option in options)
                              _Tag(text: option, selected: picks[page] == option,
                                tap: sending ? null : () => choose(option)),
                          ]),
                        ),
                      if (picks[page] != null)
                        MossPress(
                          onTap: sending ? null : () {
                            setState(() => picks[page] = null);
                            WidgetsBinding.instance.addPostFrameCallback((_) {
                              if (mounted && !widget.folded) focus.requestFocus();
                            });
                          },
                          child: Align(
                            alignment: Alignment.centerLeft,
                            child: Text(tr('改为自定义填写', 'Use a custom answer', 'Saisir une autre réponse'),
                                style: TextStyle(color: c.accent)),
                          ),
                        )
                      else _Editor(
                        key: ValueKey(page),
                        controller: drafts[page],
                        focus: focus,
                        locked: sending,
                        hint: options.isEmpty ? tr('在这里填写', 'Type your answer', 'Votre réponse')
                            : tr('或自定义填写', 'Or type your own', 'Ou précisez'),
                        onWrite: () => setState(() { picks[page] = null; failed = false; }),
                      ),
                    ],
                    if (failed || tooLong)
                      Padding(
                        padding: const EdgeInsets.only(top: 8),
                        child: Text(tooLong ? tr('回答过长，请精简后再发送。', 'Shorten your answers.', 'Raccourcissez les réponses.')
                            : tr('未确认送达，请核对任务状态。', 'Delivery unconfirmed. Check the task.', 'Envoi incertain. Vérifiez la tâche.'),
                          style: TextStyle(color: c.attention, fontSize: 13)),
                      ),
                    const SizedBox(height: 12),
                    Wrap(alignment: WrapAlignment.end, spacing: 8, runSpacing: 6, children: [
                      if (page > 0)
                        _Tag(text: tr('上一题', 'Back', 'Retour'),
                          tap: sending ? null : () => go(page - 1)),
                      _Tag(text: next, primary: true,
                          tap: ready ? () => last ? send(body) : go(page + 1) : null),
                    ]),
                  ],
                ),
              ),
            ),
          ),
        ),
      ),
    );
  }
}

class _Editor extends StatelessWidget {
  const _Editor({super.key, required this.controller, required this.focus,
    required this.locked, required this.hint, required this.onWrite});
  final TextEditingController controller;
  final FocusNode focus;
  final bool locked;
  final String hint;
  final VoidCallback onWrite;

  @override
  Widget build(BuildContext context) {
    final c = MossChrome.of(context);
    return ListenableBuilder(
      listenable: focus,
      builder: (context, _) => GestureDetector(
        behavior: HitTestBehavior.opaque,
        onTap: locked ? null : () {
          focus.requestFocus();
        },
        child: DecoratedBox(
          decoration: BoxDecoration(
            color: c.canvas.withValues(alpha: .72),
            borderRadius: BorderRadius.circular(14),
            border: Border.all(color: focus.hasFocus ? c.accent : c.edge),
          ),
          child: Padding(
            padding: const EdgeInsets.symmetric(horizontal: 14, vertical: 12),
            child: Stack(alignment: Alignment.centerLeft, children: [
              if (controller.text.isEmpty)
                Text(hint, style: TextStyle(color: c.muted)),
              Semantics(
                label: hint,
                child: EditableText(
                  controller: controller,
                  focusNode: focus,
                  readOnly: locked,
                  minLines: 1, maxLines: 3,
                  onChanged: (_) => onWrite(),
                  style: TextStyle(fontSize: 15, height: 1.4, color: c.ink),
                  cursorColor: c.accent,
                  backgroundCursorColor: c.muted,
                  selectionColor: c.accent.withValues(alpha: .25),
                  inputFormatters: [LengthLimitingTextInputFormatter(2000)],
                  enableSuggestions: false,
                  autocorrect: false,
                ),
              ),
            ]),
          ),
        ),
      ),
    );
  }
}

class _Tag extends StatelessWidget {
  const _Tag({required this.text, required this.tap, this.selected, this.primary = false});
  final String text;
  final VoidCallback? tap;
  final bool? selected;
  final bool primary;

  @override
  Widget build(BuildContext context) {
    final c = MossChrome.of(context);
    final active = selected == true;
    final ink = tap == null ? c.muted : primary ? const Color(0xffffffff)
        : active ? c.onSelected : c.text;
    return MossPress(
      onTap: tap,
      checked: selected,
      child: DecoratedBox(
        decoration: BoxDecoration(
          color: active ? c.selected : c.file,
          gradient: primary && tap != null ? const LinearGradient(
            colors: [Color(0xff306ce0), Color(0xff2851b5)],
          ) : null,
          borderRadius: BorderRadius.circular(22),
          border: Border.all(color: active ? c.accent : c.edge),
        ),
        child: Padding(
          padding: const EdgeInsets.symmetric(horizontal: 15, vertical: 9),
          child: Row(mainAxisSize: MainAxisSize.min, children: [
            if (selected != null) ...[
              CustomPaint(size: const Size.square(16), painter: _Mark(active ? c.accent : c.muted, checked: active)),
              const SizedBox(width: 7),
            ],
            Flexible(child: Text(text, style: TextStyle(fontSize: 14, height: 1.35,
              fontWeight: FontWeight.w600, color: ink))),
          ]),
        ),
      ),
    );
  }
}

class _Mark extends CustomPainter {
  const _Mark(this.color, {this.fold = false, this.checked = false});
  final Color color;
  final bool fold;
  final bool checked;

  @override
  void paint(Canvas canvas, Size size) {
    canvas.translate(size.width / 2, size.height / 2);
    final pen = Paint()..color = color..style = PaintingStyle.stroke
      ..strokeWidth = 1.6..strokeJoin = StrokeJoin.round..strokeCap = StrokeCap.round;
    if (fold) {
      canvas.drawPath(Path()..moveTo(-5, -2)..lineTo(0, 3)..lineTo(5, -2), pen);
    } else {
      canvas.drawCircle(Offset.zero, 7, pen);
      if (checked) {
        canvas.drawPath(Path()..moveTo(-3, 0)..lineTo(-1, 2)..lineTo(3, -2.5), pen);
      }
    }
  }

  @override
  bool shouldRepaint(_Mark old) =>
      color != old.color || fold != old.fold || checked != old.checked;
}

class _AskSpark extends CustomPainter {
  const _AskSpark(this.color);
  final Color color;

  @override
  void paint(Canvas canvas, Size size) {
    final pen = Paint()..color = color;
    canvas.drawPath(Path()..moveTo(7, 0)..quadraticBezierTo(8, 7, 14, 8)
        ..quadraticBezierTo(8, 9, 7, 16)..quadraticBezierTo(6, 9, 0, 8)
        ..quadraticBezierTo(6, 7, 7, 0)..close(), pen);
    canvas.drawCircle(const Offset(14, 2), 1.4, pen);
  }

  @override
  bool shouldRepaint(_AskSpark old) => old.color != color;
}

class _Sky extends CustomPainter {
  const _Sky(this.dark, this.page, this.count);
  final bool dark;
  final int page;
  final int count;

  @override
  void paint(Canvas canvas, Size size) {
    final bounds = Offset.zero & size;
    final shell = RRect.fromRectAndRadius(bounds.deflate(.5), const Radius.circular(15));
    final tint = MossChrome(dark).accent;
    canvas.save();
    canvas.clipRRect(shell);
    canvas.drawRect(bounds, Paint()..shader = RadialGradient(
      center: const Alignment(-.8, -1), radius: 1.4,
      colors: [tint.withValues(alpha: .14), tint.withValues(alpha: 0)],
    ).createShader(bounds));
    if (count > 1) {
      final pen = Paint()..strokeWidth = 2.5..strokeCap = StrokeCap.round;
      final length = math.max(0.0, (size.width - 52 - (count - 1) * 4) / count);
      for (var i = 0; i < count; i++) {
        final start = 26 + i * (length + 4);
        canvas.drawLine(Offset(start, 1), Offset(start + length, 1),
            pen..color = tint.withValues(alpha: i <= page ? .94 : .16));
      }
    }
    canvas.restore();
    canvas.drawRRect(shell, Paint()..style = PaintingStyle.stroke..strokeWidth = 1
      ..shader = LinearGradient(begin: Alignment.topLeft, end: Alignment.bottomRight,
        colors: [tint.withValues(alpha: .5), tint.withValues(alpha: .12)]).createShader(bounds));
  }

  @override
  bool shouldRepaint(_Sky old) => dark != old.dark || page != old.page || count != old.count;
}
