// ignore_for_file: file_names

import 'package:flutter/widgets.dart';

/// Holds the display overrides supplied for one conversation, outside the saved theme.
class ChatAvatarProfile {
  /// Keeps user and assistant portraits independent even in multi-author chats.
  const ChatAvatarProfile({
    this.userName,
    this.userAvatarUri,
    this.userFramed = false,
    this.framedAiAvatarUris = const {},
    this.previewAiAvatarUri,
  });

  final String? userName;
  final String? userAvatarUri;
  final bool userFramed;
  final Set<String> framedAiAvatarUris;
  final String? previewAiAvatarUri;

  /// Keeps the 160 px portrait inside a 200 px frame at its original diameter.
  double userSize(double size) => userFramed ? size * 1.25 : size;

  /// Applies compensation only to the exact framed portrait used by this reply.
  double aiSize(double size, String? uri) =>
      framedAiAvatarUris.contains(uri) ? size * 1.25 : size;
}

/// Updates cached transcript rows and the live theme preview when a profile changes.
class ChatAvatarScope extends InheritedWidget {
  /// Binds the active profile to this transcript only.
  const ChatAvatarScope({super.key, required this.profile, required super.child});

  final ChatAvatarProfile profile;

  /// Standalone samples use the unmodified theme dimensions.
  static ChatAvatarProfile of(BuildContext context) =>
      context.dependOnInheritedWidgetOfExactType<ChatAvatarScope>()?.profile ??
      const ChatAvatarProfile();

  /// Rebuilds avatar consumers when a different chat profile is published.
  @override
  bool updateShouldNotify(ChatAvatarScope oldWidget) => profile != oldWidget.profile;
}
