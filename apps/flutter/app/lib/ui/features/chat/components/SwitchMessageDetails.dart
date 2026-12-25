// ignore_for_file: file_names

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:operit2/l10n/AppLocalization.dart';

import 'style/common/ChatTimelineMarker.dart';

/// Opens the instruction first and keeps the two historical prompts opt-in.
class SwitchMessageDetails extends StatefulWidget {
  /// Binds all actions to one persisted switch.
  const SwitchMessageDetails({
    super.key,
    required this.from,
    required this.to,
    required this.load,
    required this.sourcePrompt,
    required this.targetPrompt,
    required this.save,
    required this.delete,
  });

  final String from;
  final String to;
  final Future<String> Function() load;
  final String? sourcePrompt;
  final String? targetPrompt;
  final Future<bool> Function(Map<String, String> edit) save;
  final Future<void> Function() delete;

  /// Keeps the raw prompt intact while switching between reading and editing.
  @override
  State<SwitchMessageDetails> createState() => _SwitchMessageDetailsState();
}

class _SwitchMessageDetailsState extends State<SwitchMessageDetails> {
  late Future<String> _instruction = widget.load();
  final _from = TextEditingController();
  final _to = TextEditingController();
  final _draft = TextEditingController();
  final _source = TextEditingController();
  final _target = TextEditingController();
  bool _prompts = false;
  bool _editing = false;
  bool _deleting = false;
  bool _busy = false;
  bool _copied = false;
  String? _error;

  /// Recalculate automatic instructions after a persisted prompt change.
  @override
  void didUpdateWidget(SwitchMessageDetails oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (widget.sourcePrompt != oldWidget.sourcePrompt ||
        widget.targetPrompt != oldWidget.targetPrompt) {
      _instruction = widget.load();
    }
  }

  /// Releases the draft when the marker closes.
  @override
  void dispose() {
    _from.dispose();
    _to.dispose();
    _draft.dispose();
    _source.dispose();
    _target.dispose();
    super.dispose();
  }

  /// Keeps rejected edits visible and prevents duplicate mutations.
  Future<void> _submit(Future<bool> Function() action) async {
    final failure = context.l10n.chatShareSaveFailed;
    setState(() {
      _busy = true;
      _error = null;
    });
    try {
      final success = await action();
      if (!mounted) return;
      if (success) {
        if (_editing) _instruction = Future.value(_draft.text);
        _prompts = false;
        _editing = false;
        _deleting = false;
      } else {
        _error = failure;
      }
    } catch (error) {
      _error = error.toString();
    }
    if (mounted) setState(() => _busy = false);
  }

  /// Keeps confirmation in the same transcript row as the instruction.
  Future<void> _delete() => _submit(() async {
    await widget.delete();
    return true;
  });

  /// Uses plain selectable text because a model instruction may contain arbitrary markup.
  @override
  Widget build(BuildContext context) {
    final l10n = context.l10n;
    final theme = Theme.of(context);
    final colors = theme.colorScheme;
    final muted = colors.onSurfaceVariant.withValues(alpha: 0.76);
    return FutureBuilder<String>(
      future: _instruction,
      builder: (context, snapshot) {
        final text = snapshot.data;
        return Column(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            Flexible(
              child: SingleChildScrollView(
                padding: const EdgeInsets.symmetric(horizontal: 8, vertical: 5),
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.stretch,
                  children: [
                    if (_prompts) ...[
                      for (final (controller, device, label) in [
                        (_source, widget.from, l10n.chatDeviceSwitchFrom),
                        (_target, widget.to, l10n.chatDeviceSwitchTo),
                      ]) ...[
                        const SizedBox(height: 10),
                        TextField(
                          controller: controller,
                          enabled: !_busy,
                          minLines: 2,
                          maxLines: 4,
                          style: theme.textTheme.bodyMedium?.copyWith(
                            height: 1.5,
                            fontSize: 13.5,
                          ),
                          decoration: InputDecoration(
                            labelText: '$label · $device',
                            floatingLabelBehavior: FloatingLabelBehavior.always,
                            isDense: true,
                            alignLabelWithHint: true,
                          ),
                        ),
                      ],
                    ] else if (_editing) ...[
                      Row(
                        children: [
                          for (final (controller, label) in [
                            (_from, l10n.chatDeviceSwitchFrom),
                            (_to, l10n.chatDeviceSwitchTo),
                          ]) ...[
                            if (controller == _to)
                              Padding(
                                padding: const EdgeInsets.symmetric(
                                  horizontal: 10,
                                ),
                                child: Icon(
                                  Icons.arrow_forward_rounded,
                                  color: colors.primary,
                                  size: 16,
                                ),
                              ),
                            Expanded(
                              child: TextField(
                                controller: controller,
                                enabled: !_busy,
                                textInputAction: TextInputAction.next,
                                style: theme.textTheme.bodyMedium,
                                decoration: InputDecoration(
                                  labelText: label,
                                  isDense: true,
                                  border: const UnderlineInputBorder(),
                                ),
                              ),
                            ),
                          ],
                        ],
                      ),
                      const SizedBox(height: 14),
                      TextField(
                        controller: _draft,
                        enabled: !_busy,
                        minLines: 2,
                        maxLines: 6,
                        style: theme.textTheme.bodyMedium?.copyWith(
                          height: 1.55,
                        ),
                        decoration: InputDecoration(
                          labelText: l10n.chatDeviceSwitchInstruction,
                          alignLabelWithHint: true,
                          isDense: true,
                          border: const UnderlineInputBorder(),
                        ),
                      ),
                    ] else if (text != null)
                      SelectableText(
                        text,
                        style: theme.textTheme.bodyMedium?.copyWith(
                          fontSize: 13.5,
                          height: 1.6,
                          color: colors.onSurface.withValues(alpha: 0.9),
                        ),
                      )
                    else if (snapshot.hasError)
                      Text(
                        l10n.messageLocatorLoadFailed,
                        style: TextStyle(color: colors.error),
                      )
                    else
                      const LinearProgressIndicator(),
                    if (_deleting)
                      Padding(
                        padding: const EdgeInsets.only(top: 8),
                        child: Text(
                          l10n.chatDeviceSwitchDeleteConfirm,
                          style: theme.textTheme.bodySmall?.copyWith(
                            color: colors.error,
                          ),
                        ),
                      ),
                    if (_error case final error?)
                      Text(error, style: TextStyle(color: colors.error)),
                  ],
                ),
              ),
            ),
            Padding(
              padding: const EdgeInsetsDirectional.only(start: 8, bottom: 4),
              child: Row(
                mainAxisAlignment: MainAxisAlignment.end,
                children: [
                  if (_editing || _deleting || _prompts) ...[
                    if (_prompts)
                      Expanded(
                        child: Text(
                          l10n.chatDeviceSwitchPrompts,
                          style: theme.textTheme.labelSmall?.copyWith(
                            color: muted,
                          ),
                          maxLines: 2,
                          overflow: TextOverflow.ellipsis,
                        ),
                      ),
                    TextButton(
                      onPressed: _busy
                          ? null
                          : () => setState(() {
                              _prompts = false;
                              _editing = false;
                              _deleting = false;
                              _error = null;
                            }),
                      child: Text(l10n.cancel),
                    ),
                    if (_prompts)
                      FilledButton(
                        onPressed: _busy
                            ? null
                            : () => _submit(
                                () => widget.save({
                                  'sourcePrompt': _source.text,
                                  'targetPrompt': _target.text,
                                }),
                              ),
                        child: Text(l10n.save),
                      )
                    else if (_deleting)
                      FilledButton(
                        onPressed: _busy ? null : _delete,
                        style: FilledButton.styleFrom(
                          backgroundColor: colors.error,
                        ),
                        child: Text(l10n.delete),
                      )
                    else
                      ListenableBuilder(
                        listenable: Listenable.merge([_from, _to]),
                        builder: (context, _) => FilledButton(
                          onPressed:
                              _busy ||
                                  _from.text.trim().isEmpty ||
                                  _to.text.trim().isEmpty
                              ? null
                              : () => _submit(
                                  () => widget.save({
                                    'from': _from.text.trim(),
                                    'to': _to.text.trim(),
                                    'instruction': _draft.text,
                                  }),
                                ),
                          child: Text(l10n.save),
                        ),
                      ),
                  ] else ...[
                    Expanded(
                      child:
                          widget.sourcePrompt != null &&
                              widget.targetPrompt != null
                          ? Align(
                              alignment: AlignmentDirectional.centerStart,
                              child: InkWell(
                                onTap: () => setState(() {
                                  _source.text = widget.sourcePrompt!;
                                  _target.text = widget.targetPrompt!;
                                  _prompts = true;
                                  _error = null;
                                }),
                                child: ConstrainedBox(
                                  constraints: const BoxConstraints(
                                    minHeight: 36,
                                  ),
                                  child: Row(
                                    mainAxisSize: MainAxisSize.min,
                                    children: [
                                      Icon(
                                        Icons.history_rounded,
                                        size: 15,
                                        color: muted,
                                      ),
                                      const SizedBox(width: 5),
                                      Flexible(
                                        child: Text(
                                          l10n.chatDeviceSwitchPrompts,
                                          style: theme.textTheme.labelSmall
                                              ?.copyWith(color: muted),
                                          maxLines: 2,
                                          overflow: TextOverflow.ellipsis,
                                        ),
                                      ),
                                      Icon(
                                        Icons.chevron_right_rounded,
                                        size: 15,
                                        color: muted,
                                      ),
                                    ],
                                  ),
                                ),
                              ),
                            )
                          : const SizedBox.shrink(),
                    ),
                    if (text != null) ...[
                      TimelineActionButton(
                        icon: _copied
                            ? Icons.check_rounded
                            : Icons.content_copy_rounded,
                        iconColor: _copied ? colors.primary : muted,
                        tooltip: _copied
                            ? l10n.peerQrCopied
                            : MaterialLocalizations.of(context).copyButtonLabel,
                        onPressed: () async {
                          await Clipboard.setData(ClipboardData(text: text));
                          if (mounted) setState(() => _copied = true);
                          await Future<void>.delayed(
                            const Duration(seconds: 2),
                          );
                          if (mounted) setState(() => _copied = false);
                        },
                      ),
                      TimelineActionButton(
                        icon: Icons.edit_outlined,
                        iconColor: muted,
                        tooltip: l10n.edit,
                        onPressed: () => setState(() {
                          _from.text = widget.from;
                          _to.text = widget.to;
                          _draft.text = text;
                          _editing = true;
                          _copied = false;
                        }),
                      ),
                    ],
                    TimelineActionButton(
                      icon: Icons.delete_outline,
                      iconColor: muted,
                      tooltip: l10n.delete,
                      onPressed: () => setState(() => _deleting = true),
                    ),
                  ],
                ],
              ),
            ),
          ],
        );
      },
    );
  }
}
