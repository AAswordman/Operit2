// ignore_for_file: file_names

import 'package:flutter/material.dart';

import '../../l10n/generated/app_localizations.dart';
import 'PeerErrorText.dart';

/// Uses the shared peer explanations for every pairing surface.
class PairingErrorText extends StatelessWidget {
  const PairingErrorText({super.key, required this.error, this.style});

  final Object error;
  final TextStyle? style;

  @override
  Widget build(BuildContext context) {
    final base = style ?? DefaultTextStyle.of(context).style;
    return Text(
      peerErrorText(error, AppLocalizations.of(context)!),
      style: base,
    );
  }
}
