// ignore_for_file: file_names

import '../../core/link/CoreLinkProtocol.dart';
import 'package:operit2/l10n/AppLocalization.dart';

final _peerErrorCode = RegExp(
  r'\b(?:(?:PEER|PAIRING|SPACE|CORE_NODE|RELAY|ROUTE|LINK|CONNECTION_CODE)_[A-Z0-9_]+|INVALID_CONNECTION_CODE)\b',
);

/// A protocol rejection explains why pairing failed even if other addresses timed out.
String pairingErrorText(Object error, AppLocalizations l10n) {
  for (final match in _peerErrorCode.allMatches(error.toString())) {
    switch (match.group(0)) {
      case 'PEER_PROTOCOL_MISMATCH':
      case 'PEER_PROTOCOL_UPGRADE_REQUIRED':
      case 'PAIRING_PROTOCOL_UPGRADE_REQUIRED':
        return l10n.peerPairingProtocolIncompatible;
    }
  }
  return peerErrorText(error, l10n);
}

/// Shares code-based explanations across pairing, topology and sync progress.
/// Explicit failure details take precedence over cached device advertisements.
String peerErrorText(
  Object error,
  AppLocalizations l10n, {
  Object? details,
  int? localProtocol,
  int? remoteProtocol,
  String? localDeviceName,
  String? remoteDeviceName,
}) {
  final text = error.toString();
  final code = error is CoreLinkError && _peerErrorCode.hasMatch(error.code)
      ? error.code
      : _peerErrorCode.firstMatch(text)?.group(0);
  if (code == null) return text;
  final explanation = switch (code) {
    'PEER_PROTOCOL_MISMATCH' => l10n.peerProtocolMismatch,
    'PEER_PROTOCOL_UPGRADE_REQUIRED' => l10n.peerProtocolIdentityMissing,
    'PAIRING_PROTOCOL_UPGRADE_REQUIRED' => l10n.peerPairingProtocolIncompatible,
    'PAIRING_TIMEOUT' ||
    'PEER_CONNECT_TIMEOUT' ||
    'PEER_HEARTBEAT_TIMEOUT' => l10n.peerPairTimeoutHint,
    'PEER_PAIRING_FAILED' ||
    'CORE_NODE_UNREACHABLE' ||
    'PEER_SYNC_NETWORK_FAILED' => l10n.peerUnreachable,
    'PEER_CONNECTION_CLOSED' ||
    'PEER_LINK_CLOSED' ||
    'PEER_RESPONSE_CLOSED' ||
    'PEER_SEND_FAILED' ||
    'PEER_WATCH_SOURCE_CLOSED' => l10n.peerDisconnected,
    'PEER_OUTBOUND_NOT_AUTHORIZED' ||
    'PEER_NOT_AUTHORIZED' => l10n.peerAuthorizationRequired,
    'PEER_REVOKED' ||
    'CORE_NODE_REVOKED' ||
    'PEER_CONNECTION_REVOKED' => l10n.peerAccessRevoked,
    'PEER_PERMISSION' ||
    'ROUTE_PERMISSION_DENIED' ||
    'SPACE_STORAGE_PERMISSION_DENIED' ||
    'PEER_SYNC_METHOD_DENIED' => l10n.peerPermissionDenied,
    'PEER_PAIRING_CHANGED' => l10n.peerPairingChanged,
    'PEER_ALREADY_PAIRED' || 'PEER_CHANNEL_EXISTS' => l10n.peerAlreadyPaired,
    'PAIRING_EXPIRED' || 'PAIRING_NOT_FOUND' => l10n.peerPairingExpired,
    'PAIRING_CODE_INVALID' => l10n.peerPairingCodeInvalid,
    'PAIRING_RATE_LIMITED' => l10n.peerPairingRateLimited,
    'PAIRING_CONFIRMATION_FAILED' => l10n.peerPairingVerificationFailed,
    'INVALID_CONNECTION_CODE' => l10n.peerInvalidConnectionCode,
    'CONNECTION_CODE_VERSION' => l10n.peerConnectionCodeVersion,
    'CONNECTION_CODE_SELF' => l10n.peerConnectionCodeSelf,
    'PAIRING_QR_UNAVAILABLE' ||
    'PAIRING_NO_ADDRESS' => l10n.peerReceiverUnavailable,
    'RELAY_UNAVAILABLE' => l10n.peerRelayUnavailable,
    'RELAY_ENROLLMENT_CONFLICT' => switch (l10n.localeName.split('_').first) {
      'zh' => '本机已连接另一个中继组。请先在连接设置中确认要使用的中继。',
      'fr' =>
        'Cet appareil utilise déjà un autre groupe de relais. Vérifiez le relais dans les paramètres de connexion.',
      _ =>
        'This device already uses another relay group. Review the relay in Connection settings.',
    },
    'PEER_SECURITY' => l10n.peerSecurityFailed,
    'PEER_ROUTER_CLOSED' ||
    'PEER_SERVICE_UNAVAILABLE' => l10n.peerServiceUnavailable,
    'LINK_STREAM_LIMIT' => l10n.peerStreamLimit,
    'SPACE_MESSAGE_LIMIT' || 'SPACE_TOO_LARGE' => l10n.peerMessageLimit,
    'SPACE_PROTOCOL_INCOMPATIBLE' ||
    'PEER_SYNC_INVALID_CHAT' ||
    'PEER_SYNC_INVALID_ROUTE' ||
    'PEER_SYNC_INVALID_OPERATIONS' ||
    'PEER_SYNC_INVALID_SNAPSHOT' ||
    'SPACE_EXPORT_INVALID' ||
    'LINK_PUSH_SEQUENCE' ||
    'LINK_PUSH_NOT_FOUND' ||
    'LINK_DUPLICATE_PUSH' ||
    'LINK_DUPLICATE_WATCH' => l10n.peerInvalidSyncData,
    'PEER_SYNC_CORRECTION_FAILED' => l10n.peerSyncRepairFailed,
    'SPACE_EXPORT_CHANGED' ||
    'SPACE_EXPORT_CURSOR_INVALID' => l10n.peerSnapshotChanged,
    'SPACE_EXPORT_MIGRATION_REQUIRED' => l10n.peerSyncMigrationRequired,
    'SPACE_ENTRY_CHANGED' ||
    'SPACE_ID_MISMATCH' ||
    'CORE_NODE_NOT_IN_SPACE' => l10n.peerSpaceChanged,
    'SPACE_ROUTE_NOT_FOUND' ||
    'ROUTE_UNAVAILABLE' ||
    'ROUTE_PUSH_UNAVAILABLE' ||
    'PEER_DIRECT_CALL_REQUIRED' ||
    'CORE_NODE_ROUTE_TTL_EXHAUSTED' => l10n.peerRouteUnavailable,
    'CORE_NODE_ID_INVALID' || 'CORE_NODE_ID_REQUIRED' => l10n.peerInvalidTarget,
    'CORE_NODE_TARGET_LOCAL' => l10n.peerTargetIsLocal,
    'LINK_OPERATION_PANIC' ||
    'SPACE_OPERATION_PANIC' => l10n.peerOperationFailed,
    _ => l10n.peerErrorUnknown(code),
  };
  if (code != 'PEER_PROTOCOL_MISMATCH' &&
      code != 'PEER_PROTOCOL_UPGRADE_REQUIRED') {
    return explanation;
  }
  final failureDetails =
      details ?? (error is CoreLinkError ? error.details : null);
  // A null advertised version means the peer did not provide one; do not replace
  // it with a cached profile that may refer to an older installation.
  if (failureDetails is Map) {
    if (failureDetails.containsKey('localProtocol')) {
      localProtocol = failureDetails['localProtocol'] is int
          ? failureDetails['localProtocol'] as int
          : null;
    }
    if (failureDetails.containsKey('remoteProtocol')) {
      remoteProtocol = failureDetails['remoteProtocol'] is int
          ? failureDetails['remoteProtocol'] as int
          : null;
    }
  }
  final local = localProtocol == null
      ? l10n.peerProtocolUnavailable
      : 'v$localProtocol';
  final remote = remoteProtocol == null
      ? l10n.peerProtocolUnavailable
      : 'v$remoteProtocol';
  final versions = localDeviceName != null && remoteDeviceName != null
      ? l10n.peerProtocolEndpointVersions(
          localDeviceName,
          local,
          remoteDeviceName,
          remote,
        )
      : l10n.peerProtocolVersions(local, remote);
  return '$explanation\n$versions';
}
