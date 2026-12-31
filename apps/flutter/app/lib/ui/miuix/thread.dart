import 'dart:async';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_miuix/miuix.dart';
import '../../core/host/IncomingAttachmentService.dart';
import '../../core/host/SelectedFileInput.dart';
import '../../core/proxy/generated/CoreProxyModels.g.dart' as core;
import '../../l10n/AppLocalization.dart';
import '../../data/preferences/UserPreferencesManager.dart';
import '../features/chat/viewmodel/ChatViewModel.dart';
import 'controls.dart';
import 'editor.dart';
import 'reply.dart';

enum _Delivery { send, queue, guide, wait }

class ThreadView extends StatefulWidget {
  const ThreadView({
    super.key,
    required this.id,
    required this.model,
    required this.drafts,
    required this.replies,
    this.detached = false,
  });
  final String id;
  final ChatViewModel model;
  final Map<String, String> drafts;
  final Map<String, ChatUiMessage> replies;
  final bool detached;
  @override
  State<ThreadView> createState() => _ThreadState();
}

class _ThreadState extends State<ThreadView> {
  late final controller = TextEditingController(
    text: widget.drafts[widget.id] ?? '',
  );
  ChatViewModel get model => widget.model;
  String get id => widget.id;
  StreamSubscription<ChatWindowUpdate>? subscription;
  StreamSubscription<core.ChatToastEvent?>? notices;
  List<ChatUiMessage> rows = const [];
  core.ChatState? state;
  List<AttachmentInfo> attachments = const [];
  ChatUiMessage? get reply => widget.replies[id];
  Object? error;
  bool sending = false, uploading = false;
  int attachmentRevision = 0;
  bool get busy =>
      state?.isLoading == true ||
      state?.inputProcessingState.isProcessing == true;
  @override
  void initState() {
    super.initState();
    observe();
    if (!widget.detached) {
      IncomingAttachmentService.instance.installComposer(this, upload);
    }
  }

  void observe() {
    subscription = model.watchChatWindow(id).listen((pair) {
      if (!mounted) return;
      setState(() {
        if (pair.messages case final messages?) {
          rows = messages.where((m) => !m.isHiddenUserPlaceholder).toList();
        }
        state = pair.state ?? state;
      });
    }, onError: fail);
    notices = model.watchToastEvent().listen((notice) {
      if (notice != null &&
          (notice.chatId == null || notice.chatId == id) &&
          mounted) {
        fail(notice.message);
        model.clearToastEvent().catchError(fail);
      }
    }, onError: fail);
    refreshFiles().catchError(fail);
  }

  void fail(Object value) {
    if (mounted) {
      setState(() => error = value);
    }
  }

  @override
  void dispose() {
    IncomingAttachmentService.instance.clearComposer(this);
    unawaited(subscription?.cancel());
    unawaited(notices?.cancel());
    controller.dispose();
    super.dispose();
  }

  void update(String text) {
    if (text.isEmpty) {
      widget.drafts.remove(id);
    } else {
      widget.drafts[id] = text;
    }
    model
        .dispatchChatInputChanged(
          chatId: id,
          text: text,
          selectionStart: controller.selection.start,
          selectionEnd: controller.selection.end,
          attachmentCount: attachments.length,
        )
        .catchError(fail);
  }

  Future<void> refreshFiles() async {
    final revision = ++attachmentRevision;
    final files = await model.attachments(id);
    if (mounted && revision == attachmentRevision) {
      setState(() => attachments = files);
    }
  }

  Future<void> addAttachment() async {
    if (uploading || sending) return;
    final l = context.l10n;
    final paste = await osSheet<bool>(
      context,
      l.addAttachment,
      (ctx) => Column(
        children: [
          MiuixBasicComponent(
            title: l.selectFile,
            onClick: () => Navigator.pop(ctx, false),
          ),
          MiuixBasicComponent(
            title: l.attachmentPastedText,
            onClick: () => Navigator.pop(ctx, true),
          ),
        ],
      ),
    );
    if (!mounted || paste == null || uploading || sending) return;
    if (paste) {
      final data = await Clipboard.getData(Clipboard.kTextPlain);
      if (!mounted || uploading || sending) return;
      final text = data?.text;
      if (text == null || text.trim().isEmpty) {
        fail(l.noData);
        return;
      }
      setState(() => uploading = true);
      try {
        await model.attachPastedText(text);
        if (mounted) await refreshFiles();
      } finally {
        if (mounted) setState(() => uploading = false);
      }
      return;
    }
    final files = await SelectedFileInput.pick();
    try {
      if (mounted) {
        await upload(files);
      }
    } finally {
      for (final file in files) {
        await file.close();
      }
    }
  }

  Future<void> upload(List<SelectedFileInput> files) async {
    if (!mounted) return;
    setState(() => uploading = true);
    try {
      for (final file in files) {
        if (!mounted) break;
        await model.attachSelectedFile(
          file,
          expectedChatId: id,
          isCancelled: () => !mounted,
        );
      }
    } finally {
      if (mounted) {
        setState(() => uploading = false);
        await refreshFiles();
      }
    }
  }

  Future<void> submit() async {
    final value = controller.value;
    final files = attachments;
    if (state == null ||
        sending ||
        uploading ||
        value.text.trim().isEmpty && files.isEmpty) {
      return;
    }
    final l = context.l10n;
    final drafts = widget.drafts;
    final replies = widget.replies;
    final quoted = reply;
    final target = id;
    final api = model;
    setState(() => sending = true);
    try {
      final mode = busy
          ? await osSheet<_Delivery>(
              context,
              l.chatSendOptions,
              (ctx) => Column(
                children: [
                  MiuixBasicComponent(
                    title: l.chatQueueAddMessage,
                    summary: l.chatQueueAddMessageDescription,
                    onClick: () => Navigator.pop(ctx, _Delivery.queue),
                  ),
                  MiuixBasicComponent(
                    title: l.chatWaitForTool,
                    summary: l.chatWaitForToolDescription,
                    onClick: () => Navigator.pop(ctx, _Delivery.wait),
                  ),
                  if (quoted == null)
                    MiuixBasicComponent(
                      title: l.chatGuideCurrentTurn,
                      summary: l.chatGuideCurrentTurnDescription,
                      onClick: () => Navigator.pop(ctx, _Delivery.guide),
                    ),
                ],
              ),
            )
          : _Delivery.send;
      if (mode == null || !mounted) return;
      // Core runs the submit hook when a queued draft is delivered.
      final decision = mode == _Delivery.queue
          ? null
          : await api.dispatchChatInputSubmitRequested(
              chatId: target,
              text: value.text.trim(),
              selectionStart: value.selection.start,
              selectionEnd: value.selection.end,
              attachments: files,
              replyToMessageTimestamp: quoted?.timestamp,
            );
      if (!mounted) return;
      if (decision?.message case final String message) {
        if (message.isNotEmpty) fail(message);
      }
      if (decision?.action == chatInputActionBlock) return;
      if (decision?.action == chatInputActionConsume) {
        if (!decision!.clearInput) return;
        await api.consumeComposerAttachments(target, files);
      } else {
        final text =
            (decision?.action == chatInputActionReplace
                    ? decision?.text ?? value.text
                    : value.text)
                .trim();
        if (text.isEmpty && files.isEmpty) return;
        switch (mode) {
          case _Delivery.send:
            await api.sendUserMessage(
              text,
              replyToMessage: quoted,
              chatIdOverride: target,
              attachments: files,
              fromComposer: true,
            );
          case _Delivery.queue:
            await api.enqueuePendingQueueMessage(
              chatId: target,
              messageText: text,
              attachments: files,
              replyToMessage: quoted,
            );
          case _Delivery.guide:
            await api.steerMessage(
              chatId: target,
              messageText: text,
              attachments: files,
              fromQueue: false,
            );
          case _Delivery.wait:
            await api.waitForToolMessage(
              chatId: target,
              messageText: text,
              attachments: files,
              replyToMessage: quoted,
              fromComposer: true,
            );
        }
      }
      if (drafts[target] == value.text) {
        drafts.remove(target);
      }
      if (identical(replies[target], quoted)) replies.remove(target);
      if (!mounted) return;
      if (controller.text == value.text) {
        controller.clear();
        update('');
      }
      if (files.isNotEmpty) {
        await refreshFiles();
      }
    } catch (e) {
      fail(e);
    } finally {
      if (mounted) {
        setState(() => sending = false);
      }
    }
  }

  Future<void> _messageActions(
    BuildContext context,
    core.ChatMessage message,
    String text,
  ) async {
    final l = context.l10n;
    final action = await osSheet<String>(
      context,
      l.extensionsMore,
      (ctx) => Column(
        children: [
          if (message.contentStream == null)
            MiuixBasicComponent(
              title: l.chatReply,
              onClick: () => Navigator.pop(ctx, 'reply'),
            ),
          MiuixBasicComponent(
            title: l.workspaceFileCopy,
            onClick: () => Navigator.pop(ctx, 'copy'),
          ),
          MiuixBasicComponent(
            title: message.isFavorite
                ? l.messageLocatorRemoveFavorite
                : l.messageLocatorFavorites,
            onClick: () => Navigator.pop(ctx, 'favorite'),
          ),
          MiuixBasicComponent(
            title: l.delete,
            onClick: () => Navigator.pop(ctx, 'delete'),
          ),
        ],
      ),
    );
    if (!mounted) return;
    switch (action) {
      case 'copy':
        await Clipboard.setData(ClipboardData(text: text));
      case 'reply':
        setState(() => widget.replies[id] = message);
      case 'favorite':
        await model.setMessageFavorite(message.timestamp, !message.isFavorite);
      case 'delete':
        if (await confirmAction(this.context, l.delete, l.delete) && mounted) {
          await model.deleteMessage(id, message.timestamp);
          if (mounted && reply?.timestamp == message.timestamp) {
            setState(() => widget.replies.remove(id));
          }
        }
    }
  }

  @override
  Widget build(BuildContext context) {
    final l = context.l10n;
    final icons = MiuixIcons.os4;
    final theme = MiuixTheme.of(context);
    final current = state;
    final pending =
        current?.pendingQueueMessages ?? const <core.PendingQueueMessageItem>[];
    final waiting =
        current?.waitingMessages ?? const <core.PendingQueueMessageItem>[];
    final request = current?.toolPermissionRequests.firstOrNull;
    final transcript = <Widget>[
      if (current?.hasOlderDisplayHistory == true)
        MiuixTextButton(
          l.history,
          onPressed: () =>
              guard(context, model.loadOlderMessagesForCurrentChat),
        ),
      for (final msg in rows)
        MessageBubble(
          key: ValueKey(msg.stableKey),
          message: msg,
          actions: (text) =>
              guard(context, () => _messageActions(context, msg, text)),
        ),
      if (current?.hasNewerDisplayHistory == true)
        MiuixTextButton(
          l.refresh,
          onPressed: () =>
              guard(context, model.loadNewerMessagesForCurrentChat),
        ),
      for (final item in waiting)
        MiuixCard(
          onLongPress: () => guard(context, () async {
            await model.withdrawWaitingMessage(id, item.id);
          }),
          child: MiuixBasicComponent(
            title: item.text,
            summary: l.chatWaitingWithdrawHint,
          ),
        ),
      for (final item in pending)
        MiuixBasicComponent(
          title: item.text,
          summary: l.chatQueueAddMessage,
          endActions: [
            OsAction(
              icons.close,
              l.delete,
              () => guard(
                context,
                () => model.deletePendingQueueMessage(
                  chatId: id,
                  messageId: item.id,
                ),
              ),
            ),
          ],
        ),
      if (busy)
        Row(
          children: [
            const MiuixCircularProgressIndicator(size: 18),
            const SizedBox(width: 8),
            Expanded(
              child: MiuixText(
                current!.inputProcessingState.displayMessage,
                style: theme.textStyles.footnote1,
              ),
            ),
          ],
        ),
    ];
    Widget approval(
      core.RuntimeHostInteractionToolPermissionRequest permission,
    ) {
      void decide(ChatToolPermissionResult result) => guard(
        context,
        () => model.respondToolPermissionRequest(
          chatId: id,
          requestId: permission.requestId,
          result: result,
        ),
      );
      return MiuixCard(
        child: Padding(
          padding: const EdgeInsets.all(12),
          child: Column(
            children: [
              MiuixText('${l.toolApprovalTitle} · ${permission.tool.name}'),
              MiuixText(permission.description),
              Wrap(
                spacing: 6,
                children: [
                  MiuixTextButton(
                    l.deny,
                    onPressed: () => decide(ChatToolPermissionResult.deny),
                  ),
                  MiuixTextButton(
                    l.toolApprovalAllowOnce,
                    onPressed: () => decide(ChatToolPermissionResult.allow),
                  ),
                  MiuixTextButton(
                    l.toolApprovalAlwaysAllow,
                    onPressed: () =>
                        decide(ChatToolPermissionResult.allowSession),
                  ),
                ],
              ),
            ],
          ),
        ),
      );
    }

    final composer = MiuixSurface(
      color: theme.colors.surface,
      cornerRadius: 28,
      child: Padding(
        padding: const EdgeInsets.all(8),
        child: Column(
          mainAxisSize: MainAxisSize.min,
          children: [
            if (reply case final quoted?)
              Row(
                children: [
                  const SizedBox(width: 12),
                  Expanded(
                    child: MiuixText(
                      '${l.chatReply} · ${quoted.displayText}',
                      style: theme.textStyles.body2,
                      color: theme.colors.onSurfaceSecondary,
                      maxLines: 2,
                      overflow: TextOverflow.ellipsis,
                    ),
                  ),
                  OsAction(
                    icons.close,
                    l.cancel,
                    sending
                        ? null
                        : () => setState(() => widget.replies.remove(id)),
                  ),
                ],
              ),
            if (attachments.isNotEmpty)
              SizedBox(
                height: 48,
                child: ListView(
                  scrollDirection: Axis.horizontal,
                  children: [
                    for (final file in attachments)
                      Row(
                        children: [
                          MiuixPressable(
                            onPressed: () => osSheet<void>(
                              context,
                              file.fileName,
                              (_) => MiuixText(
                                '${file.mimeType} · ${file.fileSize} B',
                              ),
                            ),
                            child: Padding(
                              padding: const EdgeInsets.all(10),
                              child: MiuixText(file.fileName),
                            ),
                          ),
                          OsAction(
                            icons.close,
                            l.delete,
                            sending || uploading
                                ? null
                                : () => guard(context, () async {
                                    await model.removeAttachment(file.filePath);
                                    if (mounted) {
                                      await refreshFiles();
                                    }
                                  }),
                          ),
                        ],
                      ),
                  ],
                ),
              ),
            Row(
              crossAxisAlignment: CrossAxisAlignment.end,
              children: [
                if (uploading)
                  const MiuixCircularProgressIndicator(size: 24)
                else
                  OsAction(
                    icons.add,
                    l.addAttachment,
                    sending ? null : () => guard(context, addAttachment),
                  ),
                Expanded(
                  child: ValueListenableBuilder(
                    valueListenable: UserPreferencesManager.enterSendsMessage,
                    builder: (context, enterSends, _) => OsEditor(
                      controller,
                      l.askOperitHint,
                      multiline: true,
                      onChanged: update,
                      onSend: enterSends == true ? submit : null,
                    ),
                  ),
                ),
                if (busy)
                  OsAction(
                    icons.pause,
                    l.stop,
                    () => guard(context, () => model.cancelMessage(id)),
                  ),
                const SizedBox(width: 5),
                OsAction(
                  icons.send,
                  l.send,
                  sending || uploading || state == null ? null : submit,
                  primary: true,
                ),
              ],
            ),
          ],
        ),
      ),
    );
    return Column(
      children: [
        Expanded(
          child: current == null
              ? const Center(child: MiuixCircularProgressIndicator())
              : transcript.isEmpty
              ? Center(
                  child: SingleChildScrollView(
                    child: Column(
                      mainAxisSize: MainAxisSize.min,
                      children: [
                        MiuixIcon(
                          vector: icons.messages,
                          size: 56,
                          tint: theme.colors.primary,
                        ),
                        const SizedBox(height: 16),
                        MiuixText(
                          l.chatIntroGreeting,
                          style: theme.textStyles.title2,
                        ),
                        const SizedBox(height: 6),
                        MiuixText(
                          l.chatIntroSubtitle,
                          color: theme.colors.onSurfaceSecondary,
                          style: theme.textStyles.body2,
                        ),
                      ],
                    ),
                  ),
                )
              : ListView.builder(
                  reverse: true,
                  padding: const EdgeInsets.all(14),
                  itemCount: transcript.length,
                  itemBuilder: (_, i) => transcript[transcript.length - 1 - i],
                ),
        ),
        if (request != null || error != null)
          ConstrainedBox(
            constraints: BoxConstraints(
              maxHeight: MediaQuery.sizeOf(context).height * .23,
            ),
            child: SingleChildScrollView(
              child: Column(
                children: [
                  if (request != null) approval(request),
                  if (error != null)
                    MiuixBasicComponent(
                      title: l.close,
                      summary: error.toString(),
                      onClick: () {
                        setState(() => error = null);
                        if (state == null) {
                          subscription?.cancel();
                          notices?.cancel();
                          observe();
                        }
                      },
                    ),
                ],
              ),
            ),
          ),
        Padding(
          padding: const EdgeInsets.fromLTRB(10, 4, 10, 6),
          child: composer,
        ),
      ],
    );
  }
}
