// ignore_for_file: file_names

import 'package:flutter/material.dart';

/// Quote decoration around the already parsed semantic body.
class MarkdownBlockQuote extends StatelessWidget {
  const MarkdownBlockQuote({super.key, required this.child});
  final Widget child;
  @override
  Widget build(BuildContext context) {
    final colors = Theme.of(context).colorScheme;
    return Container(
      width: double.infinity,
      margin: const EdgeInsets.symmetric(vertical: 8),
      decoration: BoxDecoration(
        border: BorderDirectional(
          start: BorderSide(width: 3, color: colors.outlineVariant),
        ),
      ),
      padding: const EdgeInsetsDirectional.fromSTEB(14, 3, 4, 3),
      child: child,
    );
  }
}
