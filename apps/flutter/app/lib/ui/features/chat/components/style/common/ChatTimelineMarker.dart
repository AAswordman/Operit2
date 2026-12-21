// ignore_for_file: file_names

import 'dart:async';
import 'dart:math' as math;

import 'package:flutter/material.dart';
import 'package:operit_ui/operit_ui.dart' show OperitFontWeight;

import '../../../../../common/interactions/MessagePressShield.dart';
import '../../../viewmodel/ChatViewModel.dart';

/// Frames a non-conversational event without adding a speaker or a bubble.
class ChatTimelineMarker extends StatelessWidget {
  /// Shares the same typography, spacing and rules for automatic turns and switches.
  const ChatTimelineMarker({
    super.key,
    required this.child,
    required this.textColor,
  });

  final Widget child;
  final Color textColor;

  /// Builds the shared compact divider and label row.
  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final rule = Expanded(
      child: Divider(
        color: theme.colorScheme.primary.withValues(alpha: 0.28),
        thickness: 1,
      ),
    );
    return Padding(
      padding: const EdgeInsets.symmetric(vertical: 8),
      child: LayoutBuilder(
        builder: (context, constraints) => Row(
          children: [
            rule,
            const SizedBox(width: 8),
            ConstrainedBox(
              constraints: BoxConstraints(
                maxWidth: math.max(0.0, constraints.maxWidth - 16) * 0.8,
              ),
              child: DefaultTextStyle.merge(
                maxLines: 1,
                overflow: TextOverflow.ellipsis,
                style: theme.textTheme.labelSmall?.copyWith(
                  color: textColor.withValues(alpha: 0.72),
                  fontWeight: OperitFontWeight.medium,
                ),
                child: child,
              ),
            ),
            const SizedBox(width: 8),
            rule,
          ],
        ),
      ),
    );
  }
}

/// Gives each device its own truncation budget and keeps the direction visible.
class SwitchMessageMarker extends StatelessWidget {
  /// Renders only the public labels, never the private prompt snapshots.
  const SwitchMessageMarker({super.key, required this.message, this.details});

  final ChatUiMessage message;
  final Widget? details;

  /// Keeps both device labels visible within the available transcript width.
  @override
  Widget build(BuildContext context) {
    final colors = Theme.of(context).colorScheme;
    return Center(
      heightFactor: 1,
      child: ConstrainedBox(
        constraints: const BoxConstraints(maxWidth: 420),
        child: ExpandableTimelineMessage(
          name: 'switch',
          enabled: details != null,
          title: (_) => Tooltip(
            message: message.displayText,
            child: Row(
              mainAxisSize: MainAxisSize.min,
              children: [
                for (final part in message.parts)
                  if (part.partId == 'direction')
                    Padding(
                      padding: const EdgeInsets.symmetric(horizontal: 6),
                      child: Icon(
                        Icons.arrow_forward_rounded,
                        size: 15,
                        color: colors.primary,
                      ),
                    )
                  else
                    Flexible(
                      child: Text(
                        part.content,
                        style: part.partId == 'to'
                            ? TextStyle(color: colors.primary)
                            : null,
                      ),
                    ),
              ],
            ),
          ),
          child: details ?? const SizedBox.shrink(),
        ),
      ),
    );
  }
}

/// Animates inline transcript details without mounting a collapsed body.
class ExpandableTimelineMessage extends StatefulWidget {
  const ExpandableTimelineMessage({
    super.key,
    required this.name,
    required this.title,
    required this.child,
    required this.enabled,
    this.live = false,
  });

  final String name;
  final Widget Function(double progress) title;
  final Widget child;
  final bool enabled;
  final bool live;

  @override
  State<ExpandableTimelineMessage> createState() =>
      _ExpandableTimelineMessageState();
}

class _ExpandableTimelineMessageState extends State<ExpandableTimelineMessage>
    with SingleTickerProviderStateMixin {
  late final AnimationController _expandController;
  late final Animation<double> _expandAnimation;
  Timer? _collapse;

  /// Only an active stream opens automatically, never a message's age.
  @override
  void initState() {
    super.initState();
    _expandController = AnimationController(
      vsync: this,
      duration: const Duration(milliseconds: 200),
      reverseDuration: const Duration(milliseconds: 160),
    );
    _expandAnimation = CurvedAnimation(
      parent: _expandController,
      curve: Curves.easeOutCubic,
      reverseCurve: const Cubic(0.33, 0, 0.67, 0),
    );

    if (widget.live) _expandController.forward();
  }

  /// Leave the last line readable briefly after the stream becomes a saved row.
  @override
  void didUpdateWidget(ExpandableTimelineMessage oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.live == widget.live) return;
    _collapse?.cancel();
    if (widget.live) {
      _expandController.forward();
    } else if (_expandController.value > 0 || _expandController.isAnimating) {
      _collapse = Timer(
        const Duration(milliseconds: 700),
        _expandController.reverse,
      );
    }
  }

  @override
  void dispose() {
    _collapse?.cancel();
    _expandController.dispose();
    super.dispose();
  }

  /// Manual interaction takes precedence over automatic collapse.
  void _handleManualToggle() {
    _collapse?.cancel();
    if (_expandController.status == AnimationStatus.forward ||
        _expandController.isCompleted) {
      _expandController.reverse();
    } else {
      _expandController.forward();
    }
  }

  /// Clip around the center without reflowing the body on each frame.
  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    return AnimatedBuilder(
      animation: _expandAnimation,
      child: widget.child,
      builder: (context, content) {
        final progress = _expandAnimation.value;
        return Column(
          mainAxisSize: MainAxisSize.min,
          children: [
            InkWell(
              key: ValueKey('${widget.name}-toggle'),
              onTap: widget.enabled ? _handleManualToggle : null,
              child: ChatTimelineMarker(
                textColor: theme.colorScheme.onSurface,
                child: Row(
                  mainAxisSize: MainAxisSize.min,
                  children: [
                    Flexible(child: widget.title(progress)),
                    const SizedBox(width: 4),
                    Transform.rotate(
                      angle: math.pi * progress,
                      child: Icon(
                        Icons.keyboard_arrow_down,
                        size: 14,
                        color: theme.colorScheme.onSurfaceVariant,
                      ),
                    ),
                  ],
                ),
              ),
            ),
            Padding(
              padding: const EdgeInsets.symmetric(horizontal: 10),
              child: ClipRect(
                key: ValueKey('${widget.name}-content'),
                child: Align(
                  alignment: Alignment.topCenter,
                  widthFactor: progress,
                  heightFactor: progress,
                  child: progress == 0
                      ? const SizedBox.shrink()
                      : IgnorePointer(
                          ignoring: _expandController.isAnimating,
                          child: ConstrainedBox(
                            constraints: const BoxConstraints(maxHeight: 340),
                            child: content,
                          ),
                        ),
                ),
              ),
            ),
          ],
        );
      },
    );
  }
}

class TimelineActionButton extends StatelessWidget {
  const TimelineActionButton({
    super.key,
    required this.icon,
    required this.tooltip,
    required this.onPressed,
    required this.iconColor,
  });

  final IconData icon;
  final String tooltip;
  final VoidCallback onPressed;
  final Color iconColor;

  /// Provides a larger touch target than the visible glyph.
  @override
  Widget build(BuildContext context) {
    return MessagePressShieldRegion(
      child: IconButton(
        tooltip: tooltip,
        onPressed: onPressed,
        icon: Icon(icon, size: 17, color: iconColor),
        style: IconButton.styleFrom(
          fixedSize: const Size.square(36),
          minimumSize: const Size.square(36),
          tapTargetSize: MaterialTapTargetSize.shrinkWrap,
        ),
      ),
    );
  }
}
