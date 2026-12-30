// ignore_for_file: file_names

import 'package:flutter/material.dart';
import 'package:operit_ui/operit_ui.dart' show themeBubbleAvatarSize;

import '../../../../../../data/preferences/UserPreferencesManager.dart';
import '../../../../../common/ChatAvatarImage.dart';
import '../../../../../common/ChatAvatarScope.dart';
import '../../../../../theme/OperitTheme.dart';
import '../../../../../theme/OperitThemeAssets.dart';

/// Paints an avatar in a fixed portrait slot shared by both bubble layouts.
class BubbleAvatar extends StatelessWidget {
  /// Associates the saved AI portrait with the author of this revision.
  const BubbleAvatar.assistant({
    super.key,
    required this.extensions,
    required this.imagePath,
  }) : isProxySender = false;

  /// Keeps proxy senders separate from the conversation's private user portrait.
  const BubbleAvatar.user({
    super.key,
    required this.isProxySender,
    required this.imagePath,
  }) : extensions = null;

  final Map<String, Object?>? extensions;
  final String? imagePath;
  final bool isProxySender;

  /// Clips only the photo. The editor uses a circular aperture for framed photos.
  @override
  Widget build(BuildContext context) {
    final theme = OperitTheme.of(context).themePreferenceSnapshot;
    final profile = ChatAvatarScope.of(context);
    final author = extensions;
    final size = author == null ? theme.userAvatarSize : theme.aiAvatarSize;
    final portrait = author != null
        ? profile.participant(author)
        : isProxySender
        ? null
        : profile.user;
    final frame = portrait?.frame;
    final Widget image;
    if (portrait != null || author != null || isProxySender) {
      final uri = portrait == null ? imagePath : portrait.uri;
      image = ChatAvatarImage(
        key: ValueKey(uri),
        avatarUri: uri,
        fit: BoxFit.cover,
      );
    } else if (imagePath != null && imagePath!.isNotEmpty) {
      image = ThemeAssetImage(storagePath: imagePath!, fit: BoxFit.cover);
    } else {
      final colors = Theme.of(context).colorScheme;
      image = ColoredBox(
        color: colors.primaryContainer,
        child: Icon(
          Icons.person,
          color: colors.onPrimaryContainer,
          size: 22 * size / themeBubbleAvatarSize,
        ),
      );
    }
    final square =
        frame == null &&
        theme.avatarShape == UserPreferencesManager.AVATAR_SHAPE_SQUARE;
    final photo = square
        ? ClipRRect(
            borderRadius: BorderRadius.circular(theme.avatarCornerRadius),
            child: image,
          )
        : ClipOval(child: image);
    return SizedBox.square(
      dimension: size,
      child: frame == null
          ? photo
          : Stack(
              fit: StackFit.expand,
              clipBehavior: Clip.none,
              children: [photo, _frame(frame, size)],
            ),
    );
  }

  /// Matches the editor's 160:200 ratio and confines custom transforms to its canvas.
  Widget _frame(ChatAvatarFrame frame, double size) {
    final canvas = size * 1.25;
    final origin = (size - canvas) / 2;
    return Positioned(
      left: origin,
      top: origin,
      width: canvas,
      height: canvas,
      child: IgnorePointer(
        child: ClipRect(
          child: Transform.translate(
            offset: Offset(canvas * frame.offsetX, canvas * frame.offsetY),
            child: Transform.scale(
              scale: frame.scale,
              child: ChatAvatarImage(
                key: ValueKey(frame.uri),
                avatarUri: frame.uri,
                fit: BoxFit.contain,
              ),
            ),
          ),
        ),
      ),
    );
  }
}
