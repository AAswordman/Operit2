// ignore_for_file: file_names

import 'package:flutter/material.dart';

import 'package:operit2/l10n/AppLocalization.dart';
import 'PeerErrorText.dart';

/// Uses the shared peer explanations for every pairing surface.
class PairingErrorText extends StatelessWidget {
  const PairingErrorText({super.key, required this.error, this.style});

  final Object error;
  final TextStyle? style;

  @override
  Widget build(BuildContext context) {
    final base = style ?? DefaultTextStyle.of(context).style;
    return Text(pairingErrorText(error, context.l10n), style: base);
  }
}
