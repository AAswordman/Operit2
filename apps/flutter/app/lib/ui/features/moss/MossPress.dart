// ignore_for_file: file_names
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';

/// Interaction is shared by the painted pills, segmented selector and rows.
/// Keep text in Flutter's paragraph layout for text scaling and localization.
class MossPress extends StatefulWidget {
  const MossPress({
    super.key,
    required this.child,
    required this.onTap,
    this.label,
    this.selected,
    this.checked,
    this.sceneGlow,
    this.minimumSize = 44,
  });
  final Widget child;
  final VoidCallback? onTap;
  final String? label;
  final bool? selected;
  final bool? checked;
  final double minimumSize;

  /// Large artwork uses a soft light instead of outlining its hit target.
  final Color? sceneGlow;

  @override
  State<MossPress> createState() => _PressState();
}

class _PressState extends State<MossPress> {
  bool _down = false;
  bool _focus = false;
  bool _over = false;

  void _pressed(bool value) {
    if (mounted && value != _down) setState(() => _down = value);
  }

  @override
  Widget build(BuildContext context) {
    final tap = widget.onTap;
    final enabled = tap != null;
    final reduced = MediaQuery.disableAnimationsOf(context);
    return Semantics(
      container: true,
      enabled: enabled,
      button: widget.checked == null,
      checked: widget.checked,
      selected: widget.selected,
      label: widget.label,
      onTap: tap,
      child: FocusableActionDetector(
        enabled: enabled,
        mouseCursor: enabled
            ? SystemMouseCursors.click
            : SystemMouseCursors.basic,
        onShowFocusHighlight: (v) => setState(() => _focus = v),
        onShowHoverHighlight: (v) => setState(() => _over = v),
        shortcuts: const {
          SingleActivator(LogicalKeyboardKey.space): ActivateIntent(),
          SingleActivator(LogicalKeyboardKey.enter): ActivateIntent(),
        },
        actions: {
          ActivateIntent: CallbackAction<ActivateIntent>(
            onInvoke: (_) {
              tap?.call();
              return null;
            },
          ),
        },
        child: GestureDetector(
          behavior: HitTestBehavior.opaque,
          excludeFromSemantics: true,
          onTap: tap,
          onTapDown: enabled ? (_) => _pressed(true) : null,
          onTapUp: (_) => _pressed(false),
          onTapCancel: () => _pressed(false),
          child: AnimatedScale(
            scale: enabled && _down && !reduced ? .97 : 1,
            duration: reduced
                ? Duration.zero
                : const Duration(milliseconds: 110),
            child: CustomPaint(
              foregroundPainter: _PressPaint(
                enabled && _focus,
                enabled && (_over || _down),
                widget.sceneGlow,
              ),
              child: ConstrainedBox(
                constraints: BoxConstraints(
                  minHeight: widget.minimumSize,
                  minWidth: widget.minimumSize,
                ),
                child: widget.child,
              ),
            ),
          ),
        ),
      ),
    );
  }
}

class _PressPaint extends CustomPainter {
  const _PressPaint(this.focus, this.over, this.sceneGlow);
  final bool focus;
  final bool over;
  final Color? sceneGlow;

  @override
  void paint(Canvas canvas, Size size) {
    if (!focus && !over) return;
    final glow = sceneGlow;
    if (glow != null) {
      final bounds = Offset.zero & size;
      canvas.drawRect(
        bounds,
        Paint()
          ..shader = RadialGradient(
            center: const Alignment(0, .23),
            radius: .38,
            colors: [
              glow.withValues(alpha: focus ? .22 : .11),
              glow.withValues(alpha: 0),
            ],
          ).createShader(bounds),
      );
      if (focus) {
        canvas.drawCircle(
          bounds.center,
          size.shortestSide * .46,
          Paint()
            ..color = glow.withValues(alpha: .8)
            ..style = PaintingStyle.stroke
            ..strokeWidth = 1.5,
        );
      }
      return;
    }
    final shape = RRect.fromRectAndRadius(
      Offset.zero & size,
      const Radius.circular(24),
    );
    if (over) canvas.drawRRect(shape, Paint()..color = const Color(0x163882F0));
    if (focus) {
      canvas.drawRRect(
        shape,
        Paint()
          ..color = const Color(0xff549fff)
          ..style = PaintingStyle.stroke
          ..strokeWidth = 2,
      );
    }
  }

  @override
  bool shouldRepaint(_PressPaint old) =>
      focus != old.focus || over != old.over || sceneGlow != old.sceneGlow;
}
