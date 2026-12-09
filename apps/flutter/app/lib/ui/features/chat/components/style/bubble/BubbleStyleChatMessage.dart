// ignore_for_file: file_names

import 'package:flutter/material.dart';

import '../../../../../common/markdown/StreamMarkdownRenderer.dart';
import '../../../../../../data/preferences/UserPreferencesManager.dart';
import '../../../viewmodel/ChatViewModel.dart';
import 'BubbleAiMessageComposable.dart';
import 'BubbleSurface.dart';
import 'BubbleUserMessageComposable.dart';
import '../SummaryMessageComposable.dart';

class BubbleStyleChatMessage extends StatelessWidget {
  const BubbleStyleChatMessage({
    super.key,
    required this.message,
    this.thinkingDurationPreferences,
    required this.userMessageColor,
    required this.aiMessageColor,
    required this.userTextColor,
    required this.aiTextColor,
    required this.systemMessageColor,
    required this.systemTextColor,
    this.userSurfaceStyle = ThemeSurfaceStyle.normal,
    this.aiSurfaceStyle = ThemeSurfaceStyle.normal,
    this.userBubbleImageStyle,
    this.aiBubbleImageStyle,
    this.bubbleUserRoundedCornersEnabled = true,
    this.bubbleAiRoundedCornersEnabled = true,
    this.bubbleUserContentPaddingLeft = 8,
    this.bubbleUserContentPaddingRight = 8,
    this.bubbleAiContentPaddingLeft = 8,
    this.bubbleAiContentPaddingRight = 8,
    this.identityAvatarUri,
    this.onIdentityTap,
    this.initialThinkingExpanded = false,
    this.allowExpandedThinkingFullHeight = false,
    this.expandThinkToolsGroups = false,
    this.forceShowThinkingProcess = false,
    this.isHidden = false,
    this.enableDialogs = true,
    this.onRoleAvatarLongPress,
    this.splitMarkdownContent,
    this.onDeleteMessage,
    this.onEditSummary,
  });

  final ChatUiMessage message;
  final UserPreferencesManager? thinkingDurationPreferences;
  final Color userMessageColor;
  final Color aiMessageColor;
  final Color userTextColor;
  final Color aiTextColor;
  final Color systemMessageColor;
  final Color systemTextColor;
  final ThemeSurfaceStyle userSurfaceStyle;
  final ThemeSurfaceStyle aiSurfaceStyle;
  final BubbleImageStyle? userBubbleImageStyle;
  final BubbleImageStyle? aiBubbleImageStyle;
  final bool bubbleUserRoundedCornersEnabled;
  final bool bubbleAiRoundedCornersEnabled;
  final double bubbleUserContentPaddingLeft;
  final double bubbleUserContentPaddingRight;
  final double bubbleAiContentPaddingLeft;
  final double bubbleAiContentPaddingRight;
  final String? identityAvatarUri;
  final VoidCallback? onIdentityTap;
  final bool initialThinkingExpanded;
  final bool allowExpandedThinkingFullHeight;
  final bool expandThinkToolsGroups;
  final bool forceShowThinkingProcess;
  final bool isHidden;
  final bool enableDialogs;
  final void Function(String roleName)? onRoleAvatarLongPress;
  final MarkdownContentSplitter? splitMarkdownContent;
  final Future<void> Function(int timestamp)? onDeleteMessage;
  final ValueChanged<ChatUiMessage>? onEditSummary;

  @override
  Widget build(BuildContext context) {
    switch (message.sender) {
      case 'user':
        return BubbleUserMessageComposable(
          message: message,
          backgroundColor: userMessageColor,
          textColor: userTextColor,
          surfaceStyle: userSurfaceStyle,
          bubbleImageStyle: userBubbleImageStyle,
          bubbleRoundedCornersEnabled: bubbleUserRoundedCornersEnabled,
          bubbleContentPaddingLeft: bubbleUserContentPaddingLeft,
          bubbleContentPaddingRight: bubbleUserContentPaddingRight,
          proxyAvatarImagePath: identityAvatarUri,
          enableDialogs: enableDialogs,
        );
      case 'ai':
        return BubbleAiMessageComposable(
          message: message,
          thinkingDurationPreferences: thinkingDurationPreferences,
          backgroundColor: aiMessageColor,
          textColor: aiTextColor,
          surfaceStyle: aiSurfaceStyle,
          bubbleImageStyle: aiBubbleImageStyle,
          bubbleRoundedCornersEnabled: bubbleAiRoundedCornersEnabled,
          bubbleContentPaddingLeft: bubbleAiContentPaddingLeft,
          bubbleContentPaddingRight: bubbleAiContentPaddingRight,
          avatarImagePath: identityAvatarUri,
          onIdentityTap: enableDialogs ? onIdentityTap : null,
          initialThinkingExpanded: initialThinkingExpanded,
          allowExpandedThinkingFullHeight: allowExpandedThinkingFullHeight,
          expandThinkToolsGroups: expandThinkToolsGroups,
          forceShowThinkingProcess: forceShowThinkingProcess,
          isHidden: isHidden,
          enableDialogs: enableDialogs,
          onAvatarLongPressMention: onRoleAvatarLongPress,
          splitMarkdownContent: splitMarkdownContent,
        );
      case 'summary':
        return SummaryMessageComposable(
          message: message,
          onDelete: onDeleteMessage == null
              ? null
              : () => onDeleteMessage!(message.timestamp),
          onEdit: onEditSummary,
          enableDialog: enableDialogs,
          splitMarkdownContent: splitMarkdownContent,
        );
    }
    return _SystemMessageComposable(
      message: message,
      textColor: systemTextColor,
    );
  }
}

class _SystemMessageComposable extends StatelessWidget {
  const _SystemMessageComposable({
    required this.message,
    required this.textColor,
  });

  final ChatUiMessage message;
  final Color textColor;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    return Padding(
      padding: const EdgeInsets.symmetric(horizontal: 16, vertical: 4),
      child: SelectableText(
        message.displayText,
        style: theme.textTheme.bodySmall?.copyWith(color: textColor),
      ),
    );
  }
}
