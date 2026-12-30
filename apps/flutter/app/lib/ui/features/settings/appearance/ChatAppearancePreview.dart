// ignore_for_file: file_names

import 'dart:typed_data';

import 'package:flutter/material.dart';

import '../../../../core/proxy/generated/CoreProxyModels.g.dart' as core_proxy;
import '../../../../data/preferences/UserPreferencesManager.dart';
import 'package:operit2/l10n/AppLocalization.dart';
import '../../../common/ChatAvatarScope.dart';
import '../../../theme/OperitTheme.dart';
import '../../chat/components/style/ThemedChatMessage.dart';
import '../../chat/components/style/input/agent/AgentChatInputSection.dart';
import '../../chat/components/style/input/classic/ClassicChatInputSection.dart';
import '../../chat/voice_input/ChatVoiceInputSession.dart';
import '../../chat/viewmodel/ChatViewModel.dart';

/// Previews sample content using the production chat widgets, not imitations.
class ChatAppearancePreview extends StatefulWidget {
  const ChatAppearancePreview({
    super.key,
    required this.showInputPreview,
    this.fillHeight = false,
    this.showRichSamples = false,
    this.viewModel,
    this.onTapBackground,
    this.onTapUserMessage,
    this.onTapAiMessage,
    this.onTapInput,
  });

  final bool showInputPreview;
  final bool fillHeight;
  final bool showRichSamples;
  final ChatViewModel? viewModel;
  final VoidCallback? onTapBackground;
  final VoidCallback? onTapUserMessage;
  final VoidCallback? onTapAiMessage;
  final VoidCallback? onTapInput;

  @override
  State<ChatAppearancePreview> createState() => _ChatAppearancePreviewState();
}

class _ChatAppearancePreviewState extends State<ChatAppearancePreview> {
  final _inputController = TextEditingController();
  final _inputFocusNode = FocusNode(canRequestFocus: false);
  final _voiceInput = ChatVoiceInputSession(
    core: const _PreviewVoiceInputCore(),
    selectedConfigId: () async => null,
    commit: (_) {},
  );
  final _defaultViewModel = ChatViewModel();
  final _sampleDay = DateTime.now();

  /// Releases preview-only text input resources.
  @override
  void dispose() {
    _voiceInput.dispose();
    _inputController.dispose();
    _inputFocusNode.dispose();
    super.dispose();
  }

  Widget _wrapHotspot(VoidCallback? onTap, Widget child) {
    if (onTap == null) return child;
    return MouseRegion(
      cursor: SystemMouseCursors.click,
      child: GestureDetector(
        behavior: HitTestBehavior.opaque,
        onTap: onTap,
        child: child,
      ),
    );
  }

  /// Renders the theme sample using the display profile supplied by the editor.
  @override
  Widget build(BuildContext context) {
    final controller = OperitTheme.of(context);
    final snapshot = controller.themePreferenceSnapshot;
    const roleName = 'Operit';
    final l10n = context.l10n;
    final splitter =
        widget.viewModel?.splitMarkdownContent ?? _splitPreviewContent;
    final aiMarkdownText = widget.showRichSamples
        ? '${l10n.settingsAppearanceLivePreviewAiSample}\n\n```dart\nfinal style = snapshot.surfaceStyleFor(region);\nassert(style != null);\n```'
        : l10n.settingsAppearanceLivePreviewAiSample;
    final messages = Column(
      mainAxisSize: MainAxisSize.min,
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: <Widget>[
        _wrapHotspot(
          widget.onTapUserMessage,
          IgnorePointer(
            child: ExcludeFocus(
              child: buildThemedChatMessage(
                snapshot: snapshot,
                colorScheme: Theme.of(context).colorScheme,
                message: _sampleMessage(
                  isUser: true,
                  text: l10n.settingsAppearanceLivePreviewUserSample,
                  roleName: '',
                ),
                splitMarkdownContent: splitter,
                enableDialogs: false,
              ),
            ),
          ),
        ),
        const SizedBox(height: 8),
        _wrapHotspot(
          widget.onTapAiMessage,
          IgnorePointer(
            child: ExcludeFocus(
              child: buildThemedChatMessage(
                snapshot: snapshot,
                colorScheme: Theme.of(context).colorScheme,
                message: _sampleMessage(
                  isUser: false,
                  text: aiMarkdownText,
                  roleName: roleName,
                  thinkingText: widget.showRichSamples
                      ? l10n.settingsAppearanceLivePreviewThinkingSample
                      : null,
                ),
                splitMarkdownContent: splitter,
                enableDialogs: false,
              ),
            ),
          ),
        ),
      ],
    );
    final transcriptPadding = EdgeInsets.symmetric(
      horizontal: snapshot.chatContentHorizontalPadding,
      vertical: 16,
    );
    final scrollableTranscript = widget.fillHeight
        ? Expanded(
            child: _wrapHotspot(
              widget.onTapBackground,
              SingleChildScrollView(
                padding: transcriptPadding,
                child: messages,
              ),
            ),
          )
        : _wrapHotspot(
            widget.onTapBackground,
            Padding(padding: transcriptPadding, child: messages),
          );
    return ClipRRect(
      borderRadius: BorderRadius.circular(widget.fillHeight ? 0 : 14),
      child: OperitThemeBackground(
        themePreferenceSnapshot: snapshot,
        fit: widget.fillHeight ? StackFit.expand : StackFit.loose,
        muteVideo: true,
        // Preview gestures must not focus the editor, send messages, open
        // menus, or activate links. Only explicit inspect hotspots handle taps.
        child: LayoutBuilder(
          builder: (context, constraints) => Column(
            mainAxisSize: widget.fillHeight
                ? MainAxisSize.max
                : MainAxisSize.min,
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: <Widget>[
              scrollableTranscript,
              if (widget.showInputPreview)
                ConstrainedBox(
                  constraints: BoxConstraints(
                    maxHeight: widget.fillHeight
                        ? constraints.maxHeight * 0.4
                        : constraints.maxHeight,
                  ),
                  child: SingleChildScrollView(
                    primary: false,
                    child: _wrapHotspot(
                      widget.onTapInput,
                      IgnorePointer(
                        child: ExcludeFocus(child: _buildInput(snapshot)),
                      ),
                    ),
                  ),
                ),
            ],
          ),
        ),
      ),
    );
  }

  /// Supplies completed sample messages so metadata uses the real formatters.
  ChatUiMessage _sampleMessage({
    required bool isUser,
    required String text,
    required String roleName,
    String? thinkingText,
  }) {
    final timestamp = DateTime(
      _sampleDay.year,
      _sampleDay.month,
      _sampleDay.day,
      14,
      isUser ? 19 : 20,
    ).millisecondsSinceEpoch;
    final parts = <core_proxy.MessagePart>[
      if (thinkingText != null && thinkingText.isNotEmpty)
        core_proxy.MessagePart(
          partId: 'preview-thinking',
          sequence: 0,
          kind: core_proxy.MessagePartKind.thinking,
          content: thinkingText,
          toolCallId: null,
          toolName: null,
          attributes: const <String, String>{},
        ),
      core_proxy.MessagePart(
        partId: isUser ? 'preview-user' : 'preview-ai',
        sequence: thinkingText == null ? 0 : 1,
        kind: core_proxy.MessagePartKind.markdown,
        content: text,
        toolCallId: null,
        toolName: null,
        attributes: const <String, String>{},
      ),
    ];
    final avatars = ChatAvatarScope.of(context);
    return ChatUiMessage(
      pluginExtensions: {
        if (!isUser) ...{
          if (avatars.previewAiAvatarUri case final String uri)
            'host.chat.identity': {'title': roleName, 'avatarUri': uri},
          if (avatars.previewParticipantId case final String id)
            avatars.owner!: {'participantId': id},
        },
      },
      sender: isUser ? 'user' : 'ai',
      parts: parts,
      timestamp: timestamp,
      roleName: roleName,
      selectedVariantIndex: 0,
      variantCount: 1,
      provider: isUser ? '' : 'OpenAI',
      modelName: isUser ? '' : 'GPT-5',
      inputTokens: isUser ? 0 : 2500,
      outputTokens: isUser ? 0 : 110,
      cachedInputTokens: 0,
      sentAt: timestamp,
      outputDurationMs: isUser ? 0 : 1200,
      waitDurationMs: 0,
      completedAt: isUser ? 0 : timestamp + 1200,
      displayMode: core_proxy.ChatMessageDisplayMode.normal,
      isFavorite: false,
      contentStream: null,
    );
  }

  /// Builds an inert production composer using the explicit preview appearance.
  Widget _buildInput(ThemePreferenceSnapshot snapshot) {
    final viewModel = widget.viewModel ?? _defaultViewModel;
    final inputState = core_proxy.InputProcessingState.idle();
    switch (snapshot.inputStyle) {
      case UserPreferencesManager.INPUT_STYLE_AGENT:
        return AgentChatInputSection(
          controller: _inputController,
          focusNode: _inputFocusNode,
          isLoading: false,
          inputState: AlwaysStoppedAnimation(inputState),
          viewModel: viewModel,
          currentChatId: null,
          onSendMessage: _noOp,
          onQueueMessage: _noOp,
          onCancelMessage: _noOp,
          voiceInput: _voiceInput,
        );
      case UserPreferencesManager.INPUT_STYLE_CLASSIC:
        return ClassicChatInputSection(
          controller: _inputController,
          focusNode: _inputFocusNode,
          isLoading: false,
          inputState: AlwaysStoppedAnimation(inputState),
          viewModel: viewModel,
          currentChatId: null,
          onSendMessage: _noOp,
          onQueueMessage: _noOp,
          onCancelMessage: _noOp,
          voiceInput: _voiceInput,
        );
      default:
        throw FormatException(
          'Unknown chat input style: ${snapshot.inputStyle}',
        );
    }
  }
}

/// Keeps appearance previews inert without performing chat actions.
void _noOp() {}

/// Keeps the preview composer's voice input idle; its pointers are ignored.
class _PreviewVoiceInputCore implements ChatVoiceInputCore {
  const _PreviewVoiceInputCore();

  Never _unsupported() =>
      throw UnsupportedError('The appearance preview cannot recognize speech');

  @override
  Future<String> startStreamSession({required String configId}) =>
      _unsupported();

  @override
  Stream<String> streamPartialText({required String sessionId}) =>
      _unsupported();

  @override
  Future<void> pushStreamAudio({
    required String sessionId,
    required Uint8List audio,
  }) => _unsupported();

  @override
  Future<String> finishStreamSession({required String sessionId}) =>
      _unsupported();

  @override
  Future<void> cancelStreamSession({required String sessionId}) =>
      _unsupported();
}

/// The fixed preview sentences are plain text. Feed their paragraph events to
/// the production renderer locally so opening appearance never waits for Core
/// to parse a sample or leaves the assistant message empty while disconnected.
Future<List<core_proxy.MarkdownStreamEvent>> _splitPreviewContent(
  String content,
) async {
  core_proxy.MarkdownStreamEvent event(
    String type, {
    int? blockId,
    String? nodeType,
    String? value,
  }) => core_proxy.MarkdownStreamEvent(
    chatId: 'appearance-preview',
    eventType: type,
    value: value,
    id: null,
    blockId: blockId,
    inlineId: null,
    parentBlockId: null,
    nodeType: nodeType,
    headerLevel: null,
    xml: null,
  );
  const fenceMarker = '\n\n```';
  final fenceIndex = content.indexOf(fenceMarker);
  if (fenceIndex < 0) {
    return [
      event('markdownBlockStart', blockId: 1),
      event('markdownBlockChunk', blockId: 1, value: content),
      event('completed'),
    ];
  }
  final prose = content.substring(0, fenceIndex);
  final code = content.substring(fenceIndex + 2);
  return [
    event('markdownBlockStart', blockId: 1),
    event('markdownBlockChunk', blockId: 1, value: prose),
    event('markdownBlockEnd', blockId: 1),
    event('markdownBlockStart', blockId: 2, nodeType: 'CodeBlock'),
    event('markdownBlockChunk', blockId: 2, value: code),
    event('markdownBlockEnd', blockId: 2),
    event('completed'),
  ];
}
