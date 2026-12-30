// ignore_for_file: file_names

import 'package:flutter/widgets.dart';

/// A decoration in editor coordinates relative to the full frame canvas.
typedef ChatAvatarFrame = ({
  String uri,
  double scale,
  double offsetX,
  double offsetY,
});

/// A null portrait URI selects the app portrait, including when it has a frame.
typedef ChatPortrait = ({String? uri, ChatAvatarFrame? frame});

/// Holds the display overrides for one conversation, outside the saved theme.
class ChatAvatarProfile {
  /// Keys participants within the publishing package's namespace.
  const ChatAvatarProfile({
    this.owner,
    this.userName,
    this.user,
    this.participants = const {},
    this.previewParticipantId,
    this.previewAiAvatarUri,
  });

  final String? owner;
  final String? userName;
  final ChatPortrait? user;
  final Map<String, ChatPortrait> participants;
  final String? previewParticipantId;
  final String? previewAiAvatarUri;

  /// Resolves only the recorded author, even when several people share a photo.
  ChatPortrait? participant(Map<String, Object?> extensions) {
    if (owner == null) return null;
    final author = extensions[owner];
    return author is Map ? participants[author['participantId']] : null;
  }
}

/// Updates cached transcript rows and the live theme preview when a profile changes.
class ChatAvatarScope extends InheritedWidget {
  /// Binds the active profile to this transcript only.
  const ChatAvatarScope({
    super.key,
    required this.profile,
    required super.child,
  });

  final ChatAvatarProfile profile;

  /// Standalone samples use the unmodified theme dimensions.
  static ChatAvatarProfile of(BuildContext context) =>
      context.dependOnInheritedWidgetOfExactType<ChatAvatarScope>()?.profile ??
      const ChatAvatarProfile();

  /// Rebuilds avatar consumers when a different chat profile is published.
  @override
  bool updateShouldNotify(ChatAvatarScope oldWidget) =>
      profile != oldWidget.profile;
}
