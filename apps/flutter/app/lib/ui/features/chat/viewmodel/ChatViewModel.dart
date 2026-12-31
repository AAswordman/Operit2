import 'package:operit2/l10n/AppLocalization.dart';
// ignore_for_file: file_names

import 'dart:async';
import 'dart:convert';

import 'package:flutter/foundation.dart';

import '../../../../core/bridge/OperitRuntimeBridge.dart';
import '../../../../core/bridge/ProxyCoreRuntimeBridge.dart';
import '../../../../core/host/SelectedFileInput.dart';
import '../../../../core/logging/ClientLogger.dart';
import '../../../../core/proxy/generated/CoreProxyClients.g.dart';
import '../../../../core/proxy/generated/CoreProxyModels.g.dart' as core_proxy;
import 'WorkspaceFileModels.dart';
import '../../../../core/proxy/ToolArguments.dart';
import '../../../common/ChatResponsePresentation.dart';

typedef ChatMessageLocatorPreview = core_proxy.ChatMessageLocatorPreview;
typedef WorkspaceFileChange = core_proxy.WorkspaceFileChange;
typedef ChatResponseStreamEvent = core_proxy.MarkdownStreamEvent;
typedef AttachmentInfo = core_proxy.AttachmentInfo;

const String _pastedTextAttachmentPrefix = 'pasted_text:';
const String _pastedImageAttachmentPrefix = 'pasted_image:';

enum ChatToolPermissionResult {
  allow('allow'),
  deny('deny'),
  allowSession('allow_session');

  const ChatToolPermissionResult(this.wireName);

  final String wireName;
}

class PastedImageAttachmentPayload {
  /// Creates a base64 image payload for a virtual chat attachment.
  const PastedImageAttachmentPayload({
    required this.fileName,
    required this.mimeType,
    required this.fileSize,
    required this.base64Content,
  });

  /// Creates a base64 image payload from pasted image bytes.
  factory PastedImageAttachmentPayload.fromBytes({
    required String fileName,
    required String mimeType,
    required Uint8List bytes,
  }) {
    return PastedImageAttachmentPayload(
      fileName: fileName,
      mimeType: mimeType,
      fileSize: bytes.length,
      base64Content: base64Encode(bytes),
    );
  }

  final String fileName;
  final String mimeType;
  final int fileSize;
  final String base64Content;

  /// Encodes this payload for the runtime attachment boundary.
  String toAttachmentPath() {
    return '$_pastedImageAttachmentPrefix${jsonEncode(<String, Object>{'fileName': fileName, 'mimeType': mimeType, 'fileSize': fileSize, 'base64Content': base64Content})}';
  }
}

/// Canonical submit actions returned by the Core chat input hook bridge.
const String chatInputActionAllow = 'Allow';
const String chatInputActionBlock = 'Block';
const String chatInputActionConsume = 'Consume';
const String chatInputActionReplace = 'Replace';

class ChatInputSubmitDecision {
  const ChatInputSubmitDecision({
    required this.action,
    required this.text,
    required this.message,
    required this.clearInput,
    required this.timedOut,
  });

  /// Decodes exactly the canonical submit actions declared by the Core bridge.
  factory ChatInputSubmitDecision.fromJson(Map<String, Object?> json) {
    final action = switch (json['action']) {
      chatInputActionAllow => chatInputActionAllow,
      chatInputActionBlock => chatInputActionBlock,
      chatInputActionConsume => chatInputActionConsume,
      chatInputActionReplace => chatInputActionReplace,
      final value => throw FormatException(
        'Unsupported chat input submit action',
        value,
      ),
    };
    return ChatInputSubmitDecision(
      action: action,
      text: json['text'] == null ? null : json['text'] as String,
      message: json['message'] == null ? null : json['message'] as String,
      clearInput: json['clearInput'] == null
          ? false
          : json['clearInput'] as bool,
      timedOut: json['timedOut'] as bool,
    );
  }

  final String action;
  final String? text;
  final String? message;
  final bool clearInput;
  final bool timedOut;
}

class ChatViewModel {
  /// Creates a chat model whose selection and observations use the same runtime.
  ChatViewModel({
    this.bridge = const ProxyCoreRuntimeBridge(),
    OperitRuntimeBridge? attachmentSourceBridge,
    GeneratedChatRuntimeHolderMainCoreProxy? chat,
  }) : _attachmentSourceClients = GeneratedCoreProxyClients(
         attachmentSourceBridge ?? const ProxyCoreRuntimeBridge(),
       ),
       clients = GeneratedCoreProxyClients(bridge),
       _chat = chat ?? GeneratedCoreProxyClients(bridge).chatRuntimeHolderMain {
    _observationChat = _chat;
  }

  /// Keeps local selection separate from the runtime that owns live generation.
  ChatViewModel.withChatObservation({
    required this.bridge,
    required GeneratedChatRuntimeHolderMainCoreProxy chat,
    required GeneratedChatRuntimeHolderMainCoreProxy observationChat,
    OperitRuntimeBridge? attachmentSourceBridge,
  }) : _attachmentSourceClients = GeneratedCoreProxyClients(
         attachmentSourceBridge ?? const ProxyCoreRuntimeBridge(),
       ),
       clients = GeneratedCoreProxyClients(bridge),
       _chat = chat,
       _observationChat = observationChat;

  final OperitRuntimeBridge bridge;
  final GeneratedCoreProxyClients clients;
  final GeneratedCoreProxyClients _attachmentSourceClients;
  final GeneratedChatRuntimeHolderMainCoreProxy _chat;
  late final GeneratedChatRuntimeHolderMainCoreProxy _observationChat;

  /// The chat runtime scoped to this view model's window.
  GeneratedChatRuntimeHolderMainCoreProxy get chatCore => _chat;

  /// Watches the selected chat id used to bind per-chat Core flows.
  Stream<String?> watchCurrentChatId() {
    return _chat.currentChatIdFlow();
  }

  /// Observes generic Core routing metadata for the selected chat binding.
  Stream<core_proxy.BindingRouteStatus?> watchRouteStatus(String chatId) {
    return clients.serverCoreNodeRouter.bindingRouteStatusFlow(key: chatId);
  }

  /// Moves a chat with missing route metadata onto the device running this UI.
  Future<void> claimMissingBindingLocal(String chatId) {
    return clients.serverRuntimeRemoteLinkService.claimMissingBindingLocal(
      chatId: chatId,
    );
  }

  /// Publishes the first matching pair atomically, then only the side that changed.
  Stream<ChatWindowUpdate> watchChatWindow(
    String chatId, {
    Stopwatch? timer,
    void Function(List<ChatUiMessage>)? onFirstMessages,
  }) => Stream.multi((controller) {
    List<ChatUiMessage>? messages;
    core_proxy.ChatState? state;
    var ready = false;

    /// Holds early updates until both watches belong to the selected conversation.
    void publish() {
      if (!ready && (messages == null || state == null)) return;
      ready = true;
      controller.add((messages: messages, state: state));
      messages = null;
      state = null;
    }

    // A half-closed pair can never deliver a complete window again.
    void watchEnded() {
      if (!controller.isClosed) controller.close();
    }

    final window = watchMessages(chatId).listen(
      (value) {
        if (!ready && messages == null && timer != null) {
          ClientLogger.v(
            'chat_switch.messages_received chatId=$chatId elapsedMs=${timer.elapsedMilliseconds} count=${value.length}',
            tag: 'ChatSwitchTrace',
            verboseLevel: VerboseLevel.level2,
          );
        }
        if (!ready && state == null && value.isNotEmpty) {
          onFirstMessages?.call(value);
        }
        messages = value;
        publish();
      },
      onError: controller.addError,
      onDone: watchEnded,
    );
    final execution = watchChatState(chatId).listen(
      (value) {
        if (value.currentChatId != chatId) return;
        if (!ready && state == null && timer != null) {
          ClientLogger.v(
            'chat_switch.state_received chatId=$chatId elapsedMs=${timer.elapsedMilliseconds}',
            tag: 'ChatSwitchTrace',
            verboseLevel: VerboseLevel.level2,
          );
        }
        state = value;
        publish();
      },
      onError: controller.addError,
      onDone: watchEnded,
    );
    controller.onCancel = () =>
        Future.wait([window.cancel(), execution.cancel()]);
  });

  /// Watches messages for one explicit main-runtime chat id.
  Stream<List<ChatUiMessage>> watchMessages(String chatId) {
    return _observationChat.chatMessagesFlow(chatId: chatId);
  }

  /// Emits the initial revision and subsequent context changes for this chat.
  Stream<int> watchContextRevision(String? chatId) {
    if (chatId == null || chatId.trim().isEmpty) return Stream.value(0);
    return _observationChat.chatContextRevisionFlow(chatId: chatId);
  }

  /// Watches runtime state for one explicit main-runtime chat id.
  Stream<core_proxy.ChatState> watchChatState(String chatId) {
    return _observationChat.chatStateFlow(chatId: chatId);
  }

  /// Sends a decision for a permission request through the owning chat route.
  Future<void> respondToolPermissionRequest({
    required String chatId,
    required String requestId,
    required ChatToolPermissionResult result,
  }) {
    return _chat.respondChatToolPermission(
      chatId: chatId,
      requestId: requestId,
      result: result.wireName,
    );
  }

  /// Sends the captured input and clears only attachments taken from the composer.
  Future<void> sendUserMessage(
    String text, {
    ChatUiMessage? replyToMessage,
    required String chatIdOverride,
    required List<AttachmentInfo> attachments,
    required bool fromComposer,
  }) async {
    debugPrint(
      'Chat send requested chatId=$chatIdOverride '
      'chars=${text.length}',
    );
    await _sendTurn(
      text,
      chatIdOverride: chatIdOverride,
      attachments: attachments,
      replyToMessage: replyToMessage,
      automatic: false,
    );
    debugPrint('Chat send accepted chatId=$chatIdOverride');
    if (fromComposer) {
      await consumeComposerAttachments(chatIdOverride, attachments);
    }
  }

  /// Starts a hidden user turn without reading or changing the current draft.
  Future<void> continueReply(String chatId, String text) => _sendTurn(
    text,
    chatIdOverride: chatId,
    attachments: const [],
    automatic: true,
  );

  /// Leaves submit hooks to Core for turns that did not pass through the composer.
  Future<void> _sendTurn(
    String text, {
    required String? chatIdOverride,
    required List<AttachmentInfo> attachments,
    required bool automatic,
    ChatUiMessage? replyToMessage,
  }) {
    return _chat.sendUserMessage(
      promptFunctionType: core_proxy.PromptFunctionType.chat,
      participantId: null,
      chatIdOverride: chatIdOverride,
      messageText: text,
      proxySenderNameOverride: null,
      chatProviderIdOverride: null,
      chatModelIdOverride: null,
      attachments: attachments,
      replyToMessage: replyToMessage,
      turnOptions: core_proxy.ChatTurnOptions(
        persistTurn: true,
        notifyReply: null,
        hideUserMessage: automatic,
        disableWarning: false,
        continuation: null,
        chatInputSubmitRequestedHandled: !automatic,
      ),
    );
  }

  Future<void> dispatchChatInputChanged({
    required String? chatId,
    required String text,
    required int selectionStart,
    required int selectionEnd,
    required int attachmentCount,
  }) {
    return _chat.dispatchChatInputChanged(
      chatIdOverride: chatId,
      messageText: text,
      selectionStart: selectionStart,
      selectionEnd: selectionEnd,
      attachmentCount: attachmentCount,
    );
  }

  Future<ChatInputSubmitDecision?> dispatchChatInputSubmitRequested({
    required String? chatId,
    required String text,
    required int selectionStart,
    required int selectionEnd,
    required List<AttachmentInfo> attachments,
    required int? replyToMessageTimestamp,
  }) async {
    final result = await _chat.dispatchChatInputSubmitRequested(
      chatIdOverride: chatId,
      messageText: text,
      selectionStart: selectionStart,
      selectionEnd: selectionEnd,
      attachments: attachments,
      replyToMessageTimestamp: replyToMessageTimestamp,
    );
    if (result == null) {
      return null;
    }
    return ChatInputSubmitDecision.fromJson(result as Map<String, Object?>);
  }

  /// Cancels generation for the specified chat without changing the active UI selection.
  Future<void> cancelMessage(String chatId) {
    return _chat.cancelMessage(chatId: chatId);
  }

  /// Guides the active turn without cancelling its current model or tool round.
  Future<void> steerMessage({
    required String chatId,
    required String messageText,
    required List<AttachmentInfo> attachments,
    required bool fromQueue,
  }) {
    return _chat.steerMessage(
      chatId: chatId,
      messageText: messageText,
      attachments: attachments,
      fromQueue: fromQueue,
    );
  }

  /// Waiting drafts retain any text replacement when returned to the queue.
  Future<ChatInputSubmitDecision?> prepareQueuedSubmission(
    String chatId,
    core_proxy.PendingQueueMessageItem item,
  ) async {
    if (item.chatInputSubmitRequestedHandled) return null;
    return dispatchChatInputSubmitRequested(
      chatId: chatId,
      text: item.text,
      selectionStart: item.text.length,
      selectionEnd: item.text.length,
      attachments: item.attachments,
      replyToMessageTimestamp: item.replyToMessage?.timestamp,
    );
  }

  /// Submits the captured payload to the next model request in this turn.
  Future<void> waitForToolMessage({
    required String chatId,
    required String messageText,
    required List<AttachmentInfo> attachments,
    required ChatUiMessage? replyToMessage,
    required bool fromComposer,
  }) => _chat.waitForToolMessage(
    chatId: chatId,
    messageText: messageText,
    attachments: attachments,
    replyToMessage: replyToMessage,
    fromComposer: fromComposer,
  );

  Future<bool> withdrawWaitingMessage(String chatId, int messageId) =>
      _chat.withdrawWaitingMessage(chatId: chatId, messageId: messageId);

  /// Adds a message to the runtime-owned queue for one chat.
  Future<void> enqueuePendingQueueMessage({
    required String chatId,
    required String messageText,
    List<AttachmentInfo> attachments = const <AttachmentInfo>[],
    ChatUiMessage? replyToMessage,
  }) {
    return _chat.enqueuePendingQueueMessage(
      chatId: chatId,
      messageText: messageText,
      attachments: attachments,
      replyToMessage: replyToMessage,
    );
  }

  /// Deletes a queued message from the runtime-owned queue for one chat.
  Future<void> deletePendingQueueMessage({
    required String chatId,
    required int messageId,
  }) {
    return _chat.deletePendingQueueMessage(
      chatId: chatId,
      messageId: messageId,
    );
  }

  /// Atomically takes a queued message for a local edit or explicit send action.
  Future<core_proxy.PendingQueueMessageItem?> takePendingQueueMessage({
    required String chatId,
    required int messageId,
    bool toComposer = false,
  }) {
    return _chat.takePendingQueueMessage(
      chatId: chatId,
      messageId: messageId,
      toComposer: toComposer,
    );
  }

  /// Atomically takes the next queued message when its chat has become ready.
  Future<core_proxy.PendingQueueMessageItem?>
  takeNextPendingQueueMessageIfReady(String chatId) {
    return _chat.takeNextPendingQueueMessageIfReady(chatId: chatId);
  }

  /// Restores a queued message after its submit hook rejects delivery.
  Future<void> restorePendingQueueMessage({
    required String chatId,
    required core_proxy.PendingQueueMessageItem message,
  }) {
    return _chat.restorePendingQueueMessage(chatId: chatId, message: message);
  }

  /// Saves the expanded state for a chat's runtime-owned queue.
  Future<void> setPendingQueueExpanded({
    required String chatId,
    required bool isExpanded,
  }) {
    return _chat.setPendingQueueExpanded(
      chatId: chatId,
      isExpanded: isExpanded,
    );
  }

  Future<List<AttachmentInfo>> attachments(String? chatId) {
    return _chat.attachmentsForChat(chatId: chatId);
  }

  Future<void> handleAttachment(String filePath) {
    return _chat.handleAttachment(filePath: filePath);
  }

  /// Streams a selection to the receiving Host, then registers only committed metadata.
  Future<void> attachSelectedFile(
    SelectedFileInput file, {
    required String? expectedChatId,
    bool Function()? isCancelled,
  }) async {
    final transfer = clients.servicesAttachmentTransferManager;
    final sourceTransfer =
        _attachmentSourceClients.servicesAttachmentTransferManager;
    void checkCancellation() {
      if (isCancelled?.call() ?? false) {
        throw StateError('Attachment upload was cancelled');
      }
    }

    try {
      checkCancellation();
      if (expectedChatId == null || expectedChatId.trim().isEmpty) {
        throw StateError('File attachments require a selected chat');
      }
      final policy =
          jsonDecode(
                await transfer.selectedAttachmentPolicy(chatId: expectedChatId),
              )
              as Map<String, dynamic>;
      final fileLimit = policy['maxFileBytes'] as int;
      final totalLimit = policy['maxTotalBytes'] as int;
      final limit = fileLimit < totalLimit ? fileLimit : totalLimit;
      final length = file.byteLength;
      final large = length == null || length > limit;
      final core_proxy.AttachmentInfo attachment;
      if (large && file.sourceJson != null && length != null) {
        final reference = await sourceTransfer.registerAttachmentSource(
          sourceJson: file.sourceJson!,
          fileName: file.name,
          expectedByteLength: length,
        );
        checkCancellation();
        attachment = await transfer.createReferenceAttachment(
          chatId: expectedChatId,
          referenceJson: reference,
        );
      } else {
        final expected = file.lengthIsEstimate ? null : length;
        if (expected != null && expected > totalLimit) {
          throw StateError(
            'This file has no reusable source and exceeds the retention limit in .operit/sync.json.',
          );
        }
        var received = 0;
        Stream<Uint8List> checkedChunks() async* {
          await for (final chunk in file.chunks()) {
            checkCancellation();
            received += chunk.length;
            yield chunk;
          }
          checkCancellation();
          // EOF must be explicit: closing a failed input stream must not commit it.
          yield Uint8List(0);
        }

        final uploadId = await transfer.beginAttachmentUpload(
          fileName: file.name,
          expectedByteLength: expected,
        );
        if (large) {
          await sourceTransfer.writeAttachmentSource(
            uploadId: uploadId,
            fileName: file.name,
            expectedByteLength: expected,
            maxBytes: totalLimit,
            bytes: checkedChunks(),
          );
          final reference = await sourceTransfer.completeAttachmentSource(
            uploadId: uploadId,
            fileName: file.name,
            expectedByteLength: received,
          );
          checkCancellation();
          attachment = await transfer.createReferenceAttachment(
            chatId: expectedChatId,
            referenceJson: reference,
          );
        } else {
          await transfer.writeSelectedAttachment(
            chatId: expectedChatId,
            uploadId: uploadId,
            fileName: file.name,
            expectedByteLength: expected,
            bytes: checkedChunks(),
          );
          attachment = await transfer.completeSelectedAttachment(
            chatId: expectedChatId,
            uploadId: uploadId,
            fileName: file.name,
            expectedByteLength: received,
          );
        }
      }
      checkCancellation();
      await _chat.attachUploadedFile(
        attachment: attachment,
        expectedChatId: expectedChatId,
      );
    } finally {
      try {
        await file.close();
      } catch (cleanup) {
        debugPrint('Failed to close selected file input: $cleanup');
      }
    }
  }

  /// Adds pasted text through the runtime's virtual plain-text attachment path.
  Future<void> attachPastedText(String text) {
    return handleAttachment('$_pastedTextAttachmentPrefix$text');
  }

  /// Adds a pasted image through the runtime's virtual image attachment path.
  Future<void> attachPastedImage(PastedImageAttachmentPayload payload) {
    return handleAttachment(payload.toAttachmentPath());
  }

  Future<void> removeAttachment(String filePath) {
    return _chat.removeAttachment(filePath: filePath);
  }

  Future<void> consumeComposerAttachments(
    String chatId,
    List<AttachmentInfo> attachments,
  ) async {
    if (attachments.isEmpty) return;
    await _chat.consumeComposerAttachments(
      chatId: chatId,
      attachments: attachments,
    );
  }

  /// Splits Markdown with the runtime surface that owns this chat.
  // Preview and confirmed rows can request identical Markdown in the same frame.
  final _parsing = <String, Future<List<ChatResponseStreamEvent>>>{};

  Future<List<ChatResponseStreamEvent>> splitMarkdownContent(String content) {
    return _parsing.putIfAbsent(
      content,
      () => _chat.splitMarkdownContent(content: content).whenComplete(() {
        _parsing.remove(content);
      }),
    );
  }

  Stream<core_proxy.ChatToastEvent?> watchToastEvent() {
    return _chat.toastEventFlow();
  }

  Future<void> clearToastEvent() {
    return _chat.clearToastEvent();
  }

  /// Reads global message positions and bounded previews through the dedicated index API.
  Future<List<ChatMessageLocatorPreview>> loadChatMessageLocatorPreviews(
    String chatId,
    String query,
  ) {
    return _chat.loadChatMessageLocatorPreviews(chatId: chatId, query: query);
  }

  /// Reveals one message inside the current chat display window.
  Future<bool> revealMessageForCurrentChat(int targetTimestamp) {
    return _chat.revealMessageForCurrentChat(targetTimestamp: targetTimestamp);
  }

  Future<void> setMessageFavorite(int timestamp, bool isFavorite) {
    return _chat.setMessageFavorite(
      timestamp: timestamp,
      isFavorite: isFavorite,
    );
  }

  /// Deletes one message from the specified chat by timestamp.
  Future<void> deleteMessage(String chatId, int messageTimestamp) {
    return _chat.deleteMessage(
      chatId: chatId,
      messageTimestamp: messageTimestamp,
    );
  }

  /// Deletes multiple messages from the specified chat by timestamp.
  Future<bool> deleteMessages(String chatId, Set<int> messageTimestamps) {
    return _chat.deleteMessages(
      chatId: chatId,
      messageTimestamps: messageTimestamps.toList(growable: false),
    );
  }

  /// Updates one message in the specified chat by timestamp.
  Future<bool> updateMessage(
    String chatId,
    int messageTimestamp,
    String editedContent,
  ) {
    return _chat.updateMessage(
      chatId: chatId,
      messageTimestamp: messageTimestamp,
      editedContent: editedContent,
    );
  }

  /// Deletes a message and all following messages in one chat.
  Future<bool> deleteMessagesFrom(String chatId, int messageTimestamp) {
    return _chat.deleteMessagesFrom(
      chatId: chatId,
      messageTimestamp: messageTimestamp,
    );
  }

  Future<void> deleteMessageVariant(int timestamp, int variantIndex) {
    return _chat.deleteMessageVariant(
      timestamp: timestamp,
      variantIndex: variantIndex,
    );
  }

  /// Selects the displayed response variant for a message.
  Future<void> selectMessageVariant(int timestamp, int selectedVariantIndex) {
    return _chat.selectMessageVariant(
      timestamp: timestamp,
      selectedVariantIndex: selectedVariantIndex,
    );
  }

  /// Rolls a chat back to the message identified by timestamp.
  Future<String?> rollbackToMessage(String chatId, int messageTimestamp) {
    return _chat.rollbackToMessage(
      chatId: chatId,
      messageTimestamp: messageTimestamp,
    );
  }

  /// Rewinds and resends a message identified by timestamp.
  Future<bool> rewindAndResendMessage(
    String chatId,
    int messageTimestamp,
    String editedContent,
  ) {
    return _chat.rewindAndResendMessage(
      chatId: chatId,
      messageTimestamp: messageTimestamp,
      editedContent: editedContent,
    );
  }

  /// Previews workspace changes associated with a message timestamp.
  /// Returns null when the snapshot for that message is no longer retained.
  Future<List<WorkspaceFileChange>?> previewWorkspaceChangesForMessage(
    String chatId,
    int messageTimestamp,
  ) {
    return _chat.previewWorkspaceChangesForMessage(
      chatId: chatId,
      messageTimestamp: messageTimestamp,
    );
  }

  /// Regenerates one AI message identified by timestamp.
  Future<void> regenerateSingleAiMessage(String chatId, int messageTimestamp) {
    return _chat.regenerateSingleAiMessage(
      chatId: chatId,
      messageTimestamp: messageTimestamp,
    );
  }

  Future<void> createBranch(int timestamp) {
    return _chat.createBranch(upToMessageTimestamp: timestamp);
  }

  Future<bool> insertSummary(ChatUiMessage message) {
    return _chat.insertSummary(message: message);
  }

  /// Manually compacts the requested chat into a summary checkpoint.
  Future<bool> compactChat(String chatId) {
    return _chat.compactChat(chatId: chatId);
  }

  Future<void> loadOlderMessagesForCurrentChat() {
    return _chat.loadOlderMessagesForCurrentChat();
  }

  Future<void> loadNewerMessagesForCurrentChat() {
    return _chat.loadNewerMessagesForCurrentChat();
  }

  Future<void> showLatestMessagesForCurrentChat() {
    return _chat.showLatestMessagesForCurrentChat();
  }

  Future<void> bindChatToWorkspace(String chatId, String workspace) {
    return _chat.bindChatToWorkspace(chatId: chatId, workspace: workspace);
  }

  /// Detaches this chat without deleting the workspace or its files.
  Future<void> unbindChatFromWorkspace(String chatId) {
    return _chat.unbindChatFromWorkspace(chatId: chatId);
  }

  Future<List<WorkspaceFileEntry>> listWorkspaceFiles(
    String relativePath,
  ) async {
    final chatId = await _requiredCurrentChatId();
    final entries = await clients.application
        .workspaceService()
        .listWorkspaceFiles(chatId: chatId, relativePath: relativePath);
    return entries;
  }

  Future<void> mutateWorkspaceFile(
    WorkspaceFileOperation operation,
    String path,
    String? destinationPath,
  ) async {
    final chatId = await _requiredCurrentChatId();
    await clients.application.workspaceService().mutateWorkspaceFile(
      chatId: chatId,
      operation: operation.name,
      relativePath: path,
      destinationPath: destinationPath,
    );
  }

  /// Lists workspace entries ranked for the active @ mention query.
  Future<List<WorkspaceFileEntry>> listMentionWorkspaceSuggestions(
    String searchQuery,
  ) async {
    final chatId = await _requiredCurrentChatId();
    final entries = await clients.application
        .workspaceService()
        .listMentionWorkspaceSuggestions(
          chatId: chatId,
          searchQuery: searchQuery,
        );
    return entries;
  }

  Future<List<WorkspaceFileEntry>> listWorkspaceBindingDirectories(
    String path,
  ) async {
    final entries = await clients.application
        .workspaceService()
        .listWorkspaceBindingDirectories(path: path);
    return entries;
  }

  Future<String> readWorkspaceTextFile(String relativePath) async {
    final chatId = await _requiredCurrentChatId();
    return clients.application.workspaceService().readWorkspaceTextFile(
      chatId: chatId,
      relativePath: relativePath,
    );
  }

  Future<Uint8List> readWorkspaceFileBytes(String relativePath) async {
    final chatId = await _requiredCurrentChatId();
    final bytes = await clients.application
        .workspaceService()
        .readWorkspaceFileBytes(chatId: chatId, relativePath: relativePath);
    return base64Decode(bytes.base64Content);
  }

  Future<void> writeWorkspaceFileBytes(
    String relativePath,
    Uint8List bytes,
  ) async {
    final chatId = await _requiredCurrentChatId();
    await clients.application.workspaceService().writeWorkspaceFileBytes(
      chatId: chatId,
      relativePath: relativePath,
      base64Content: base64Encode(bytes),
    );
  }

  Future<void> openWorkspaceFile(String relativePath) async {
    final chatId = await _requiredCurrentChatId();
    await clients.application.workspaceService().openWorkspaceFile(
      chatId: chatId,
      relativePath: relativePath,
    );
  }

  /// Returns the selected chat id required by workspace operations.
  Future<String> _requiredCurrentChatId() async {
    final chatId = await _chat.currentChatIdFlow().first;
    if (chatId == null || chatId.isEmpty) {
      throw StateError(
        AppLocalizationContext.current.uiChatViewModelRequiredCurrentChatId,
      );
    }
    return chatId;
  }
}

/// Uses the generated Core message state directly throughout chat UI widgets.
typedef ChatUiMessage = core_proxy.ChatMessage;

typedef ChatWindowUpdate = ({
  List<ChatUiMessage>? messages,
  core_proxy.ChatState? state,
});

/// Exposes chat presentation helpers directly on the generated Core message state.
extension ChatMessagePresentation on core_proxy.ChatMessage {
  /// Identifies automatic user turns whose source is only shown on request.
  bool get isHiddenUserPlaceholder =>
      sender == 'user' &&
      displayMode == core_proxy.ChatMessageDisplayMode.hiddenPlaceholder;

  /// Returns the legacy variant-preview flag for a normal Core message.
  bool get isVariantPreview => false;

  /// Returns text from Core-owned parts rendered directly in the transcript.
  String get displayText {
    if (showsOnlyResponseBubbles(this)) {
      return readChatResponsePresentation(this)!.bubbles
          .map((bubble) => bubble.map((part) => part.content).join())
          .join('\n');
    }
    final orderedParts = parts.toList(growable: false)
      ..sort((left, right) => left.sequence.compareTo(right.sequence));
    return orderedParts
        .where(
          (part) =>
              part.kind == core_proxy.MessagePartKind.markdown ||
              part.kind == core_proxy.MessagePartKind.status,
        )
        .map((part) => part.content)
        .join();
  }

  /// Returns the current Markdown source visible in the transcript.
  String get copySourceText => displayText;

  /// Reconstructs the complete assistant protocol markup from Core parts.
  String get assistantProtocolMarkup =>
      assistantReplySource(showThinkingProcess: true);

  /// Reconstructs the stored reply with optional thinking for read-only inspection.
  String assistantReplySource({required bool showThinkingProcess}) {
    final orderedParts = parts.toList(growable: false)
      ..sort((left, right) => left.sequence.compareTo(right.sequence));
    final markup = StringBuffer();
    for (final part in orderedParts) {
      switch (part.kind) {
        case core_proxy.MessagePartKind.markdown:
          markup.write(part.content);
        case core_proxy.MessagePartKind.thinking:
          if (!showThinkingProcess) continue;
          markup
            ..write('<think>')
            ..write(part.content)
            ..write('</think>');
        case core_proxy.MessagePartKind.toolCall:
          if (part.incomplete ||
              part.content.isNotEmpty ||
              part.toolName == null ||
              part.toolCallId == null ||
              part.arguments == null) {
            markup.write(part.content);
            continue;
          }
          markup
            ..write('<tool name="')
            ..write(_escapeProtocolAttribute(part.toolName!))
            ..write('" call_id="')
            ..write(_escapeProtocolAttribute(part.toolCallId!))
            ..write('">');
          final arguments = part.arguments!.values;
          final parameterNames = arguments.keys.toList(growable: false)..sort();
          for (final name in parameterNames) {
            markup
              ..write('<param name="')
              ..write(_escapeProtocolAttribute(name));
            if (arguments[name]!.tag != 'string') markup.write('" type="json');
            markup
              ..write('">')
              ..write(
                _escapeProtocolAttribute(arguments[name]!.toDisplayText()),
              )
              ..write('</param>');
          }
          markup.write('</tool>');
        case core_proxy.MessagePartKind.toolResult:
          markup.write('<tool_result');
          final toolName = part.toolName;
          if (toolName != null) {
            markup
              ..write(' name="')
              ..write(_escapeProtocolAttribute(toolName))
              ..write('"');
          }
          final toolCallId = part.toolCallId;
          if (toolCallId != null) {
            markup
              ..write(' call_id="')
              ..write(_escapeProtocolAttribute(toolCallId))
              ..write('"');
          }
          _writeProtocolAttributes(markup, part.attributes);
          markup
            ..write('>')
            ..write(part.content)
            ..write('</tool_result>');
        case core_proxy.MessagePartKind.status:
          markup.write('<status');
          _writeProtocolAttributes(markup, part.attributes);
          markup
            ..write('>')
            ..write(part.content)
            ..write('</status>');
      }
    }
    return markup.toString();
  }

  /// Returns the complete text representation accepted by message editing.
  String get editableText {
    return switch (sender) {
      'ai' => assistantProtocolMarkup,
      'user' || 'summary' => displayText,
      _ => throw StateError('Message sender cannot be edited: $sender'),
    };
  }

  /// Returns a stable UI key without copying the Core message.
  String get stableKey => '$sender-$timestamp';
}

/// Appends sorted and escaped XML-like protocol attributes.
void _writeProtocolAttributes(
  StringBuffer markup,
  Map<String, String> attributes,
) {
  final names = attributes.keys.toList(growable: false)..sort();
  for (final name in names) {
    markup
      ..write(' ')
      ..write(name)
      ..write('="')
      ..write(_escapeProtocolAttribute(attributes[name]!))
      ..write('"');
  }
}

/// Escapes one XML-like protocol attribute value.
String _escapeProtocolAttribute(String value) {
  return value
      .replaceAll('&', '&amp;')
      .replaceAll('"', '&quot;')
      .replaceAll('<', '&lt;')
      .replaceAll('>', '&gt;');
}

extension InputProcessingStatePresentation on core_proxy.InputProcessingState {
  /// Returns the generated enum tag under the established UI property name.
  String get kind => tag;

  /// Returns whether the state represents active processing.
  bool get isProcessing {
    return tag != 'Idle' && tag != 'Completed' && tag != 'Error';
  }

  /// Returns whether the state represents a processing failure.
  bool get isError {
    return tag == 'Error';
  }

  /// Returns the text presented for the current processing state.
  String get displayMessage {
    if (message.isNotEmpty) {
      return message;
    }
    if (tag == 'ExecutingTool') {
      return 'Executing tool $toolName';
    }
    if (tag == 'ProcessingToolResult') {
      return 'Processing tool result $toolName';
    }
    return '';
  }
}
