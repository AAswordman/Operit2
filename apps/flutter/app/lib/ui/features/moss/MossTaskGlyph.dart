// ignore_for_file: file_names

import 'package:flutter/widgets.dart';
import 'package:flutter_svg/flutter_svg.dart';

/// A fixed-size status mark. The shape distinguishes states without relying
/// on colour, a ticker, or an implied percentage of work completed.
class MossTaskGlyph extends StatelessWidget {
  const MossTaskGlyph(
    this.status, {
    super.key,
    required this.color,
    this.size = 18,
  });

  final String status;
  final Color color;
  final double size;

  @override
  Widget build(BuildContext context) {
    final mark = switch (status) {
      'running' || 'resuming' || 'dispatching' =>
        '<path d="M10 7.5 16.5 12 10 16.5Z" fill="currentColor" stroke-width="1.2"/>',
      'waiting_approval' ||
      'waiting_login' ||
      'waiting_user' => '<path d="M12 6.8v6.1m0 3.5v.1" stroke-width="2.5"/>',
      'paused' || 'pausing' => '<path d="M9.5 8v8m5-8v8" stroke-width="2.4"/>',
      'blocked' || 'interrupted' || 'failed' => '<path d="m9 9 6 6m0-6-6 6"/>',
      'completed' => '<path d="m7.8 12 2.9 3.1 5.8-6.2"/>',
      'cancelled' || 'cancelling' || 'removing' =>
        '<rect x="8.6" y="8.6" width="6.8" height="6.8" rx="1.4" fill="currentColor"/>',
      'publishing' => '<path d="M12 17V7m-4 4 4-4 4 4"/>',
      _ => '<path d="M12 6.9v5.4l3.5 1.9"/>',
    };
    return SvgPicture.string(
      '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" '
      'fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round">'
      '<circle cx="12" cy="12" r="10" fill="currentColor" opacity=".12" stroke="none"/>'
      '<path d="M16 3.4a9.5 9.5 0 1 1-8 0"/>'
      '<circle cx="12" cy="2.5" r="1.35" fill="currentColor" stroke="none"/>'
      '$mark</svg>',
      width: size,
      height: size,
      theme: SvgTheme(currentColor: color),
      excludeFromSemantics: true,
    );
  }
}
