// ignore_for_file: file_names

import 'package:operit2/l10n/AppLocalization.dart';

final _packageErrorCode = RegExp(r'\bPACKAGE_ALREADY_EXISTS: (?=\S)');

/// Explains package operation codes using the same language as the surrounding UI.
String? packageErrorExplanation(String original, AppLocalizations l10n) {
  if (_packageErrorCode.hasMatch(original)) {
    return l10n.packageAlreadyExistsMessage;
  }
  return null;
}
