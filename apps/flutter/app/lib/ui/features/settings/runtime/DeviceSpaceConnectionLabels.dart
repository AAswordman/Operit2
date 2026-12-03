// ignore_for_file: file_names

import '../../../../l10n/generated/app_localizations.dart';

/// Describes local pairing independently of the currently selected Space route.
/// Hops count Peer Links, not forwarding devices or transport relay servers.
String deviceSpaceConnectionLabel(
  AppLocalizations l10n, {
  required bool paired,
  required bool? reachable,
  int? hops,
  bool connecting = false,
  String? issue,
}) => <String>[
  paired ? l10n.deviceSpacePairedOnly : l10n.deviceSpaceNotPaired,
  if (reachable == null)
    l10n.spaceGraphUnknown
  else if (!reachable)
    l10n.deviceSpaceUnreachable
  else if (hops != null && hops > 1)
    l10n.deviceSpaceRelayHops(hops)
  else
    l10n.deviceSpaceDirectLink,
  if (connecting) l10n.spaceGraphConnecting,
  ?issue,
].join(' · ');
