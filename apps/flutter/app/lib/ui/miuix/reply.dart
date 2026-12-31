import 'dart:async';
import 'dart:convert';
import 'package:flutter/widgets.dart';
import 'package:flutter_miuix/miuix.dart';
import '../../core/proxy/generated/CoreProxyModels.g.dart' as core;
import '../features/chat/viewmodel/ChatViewModel.dart';

/// Project Core's semantic stream independently of the Markdown layout stream.
/// Snapshot replay is staged to prevent showing both a saved and a live reply.
class ReplyProjection {
  final _parts =
      <String, ({int order, core.MessagePartKind kind, StringBuffer text})>{};
  final _saved =
      <
        String,
        Map<String, ({int order, core.MessagePartKind kind, StringBuffer text})>
      >{};
  bool _staging = false;
  String? apply(core.MarkdownStreamEvent event) {
    switch (event.eventType) {
      case 'messageSnapshotStart':
        _staging = true;
        _parts.clear();
        _saved.clear();
        return null;
      case 'messageSnapshotEnd':
        _staging = false;
      case 'error':
        return event.value;
      case 'messageEvent':
        final change = core.AiResponseEvent.fromJson(
          jsonDecode(event.value!) as Map<String, Object?>,
        );
        switch (change.tag) {
          case 'part':
            final part = change.value! as core.MessagePart;
            _parts[part.partId] = (
              order: part.sequence,
              kind: part.kind,
              text: StringBuffer(part.content),
            );
          case 'text_delta':
            final p = _parts.putIfAbsent(
              change.partId,
              () => (
                order: _parts.length,
                kind: change.kind!,
                text: StringBuffer(),
              ),
            );
            p.text.write(change.text);
          case 'checkpoint':
            _saved[change.value! as String] = _copy(_parts);
          case 'restore':
            final saved = _saved[change.value];
            if (saved != null) {
              _parts
                ..clear()
                ..addAll(_copy(saved));
            }
          case 'round_committed':
            _saved.clear();
          default:
            return null;
        }
      default:
        return null;
    }
    if (_staging) return null;
    final parts = _parts.values.toList()
      ..sort((a, b) => a.order.compareTo(b.order));
    return parts
        .where(
          (p) =>
              p.kind == core.MessagePartKind.markdown ||
              p.kind == core.MessagePartKind.status,
        )
        .map((p) => p.text)
        .join();
  }

  static Map<
    String,
    ({int order, core.MessagePartKind kind, StringBuffer text})
  >
  _copy(
    Map<String, ({int order, core.MessagePartKind kind, StringBuffer text})>
    input,
  ) => input.map(
    (k, p) => MapEntry(k, (
      order: p.order,
      kind: p.kind,
      text: StringBuffer(p.text.toString()),
    )),
  );
}

class MessageBubble extends StatefulWidget {
  const MessageBubble({
    super.key,
    required this.message,
    required this.actions,
  });
  final ChatUiMessage message;
  final ValueChanged<String> actions;
  @override
  State<MessageBubble> createState() => _MessageBubbleState();
}

class _MessageBubbleState extends State<MessageBubble>
    with AutomaticKeepAliveClientMixin {
  StreamSubscription<core.MarkdownStreamEvent>? subscription;
  String? live;
  @override
  bool get wantKeepAlive => widget.message.contentStream != null;
  @override
  void initState() {
    super.initState();
    attach();
  }

  @override
  void didUpdateWidget(MessageBubble old) {
    super.didUpdateWidget(old);
    if (old.message.contentStream != widget.message.contentStream) {
      attach();
      updateKeepAlive();
    }
  }

  void attach() {
    unawaited(subscription?.cancel());
    live = null;
    final projection = ReplyProjection();
    subscription = widget.message.contentStream?.listen(
      (event) {
        try {
          final next = projection.apply(event);
          if (next != null && mounted) {
            setState(() => live = next);
          }
        } catch (e) {
          if (mounted) {
            setState(() => live = e.toString());
          }
        }
      },
      onError: (Object e) {
        if (mounted) {
          setState(() => live = e.toString());
        }
      },
    );
  }

  @override
  void dispose() {
    unawaited(subscription?.cancel());
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    super.build(context);
    final theme = MiuixTheme.of(context);
    final user = widget.message.sender == 'user';
    final text = live ?? widget.message.displayText;
    final tools = widget.message.parts
        .where((p) => p.kind == core.MessagePartKind.toolCall)
        .map((p) => p.toolName)
        .whereType<String>()
        .join(' · ');
    if (text.isEmpty && tools.isEmpty && !wantKeepAlive) {
      return const SizedBox.shrink();
    }
    return Align(
      alignment: user
          ? AlignmentDirectional.centerEnd
          : AlignmentDirectional.centerStart,
      child: Padding(
        padding: EdgeInsetsDirectional.only(
          start: user ? 42 : 0,
          end: user ? 0 : 22,
          bottom: 12,
        ),
        child: GestureDetector(
          onLongPress: () => widget.actions(text),
          onSecondaryTap: () => widget.actions(text),
          child: MiuixSurface(
            cornerRadius: 24,
            color: user ? theme.colors.primaryContainer : theme.colors.surface,
            child: Padding(
              padding: const EdgeInsets.symmetric(horizontal: 16, vertical: 13),
              child: Column(
                mainAxisSize: MainAxisSize.min,
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                  if (tools.isNotEmpty)
                    MiuixText(
                      tools,
                      color: theme.colors.primary,
                      style: theme.textStyles.footnote1,
                    ),
                  if (text.isNotEmpty)
                    MiuixText(
                      text,
                      color: user
                          ? theme.colors.onPrimaryContainer
                          : theme.colors.onSurface,
                      style: theme.textStyles.main.copyWith(height: 1.45),
                    ),
                  if (wantKeepAlive && text.isEmpty)
                    const MiuixCircularProgressIndicator(size: 20),
                  if (widget.message.isFavorite)
                    MiuixIcon(
                      vector: MiuixIcons.os4.favoritesFill,
                      size: 16,
                      tint: theme.colors.primary,
                    ),
                ],
              ),
            ),
          ),
        ),
      ),
    );
  }
}
