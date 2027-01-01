import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:operit2/core/link/CoreLinkProtocol.dart';
import 'package:operit2/core/proxy/generated/CoreProxyModels.g.dart';
import 'package:operit2/data/preferences/UserPreferencesManager.dart';
import 'package:operit2/l10n/generated/app_localizations.dart';
import 'package:operit2/l10n/generated/app_localizations_en.dart';
import 'package:operit2/l10n/generated/app_localizations_fr.dart';
import 'package:operit2/l10n/generated/app_localizations_zh.dart';
import 'package:operit2/ui/common/PeerErrorText.dart';
import 'package:operit2/ui/features/chat/components/workspace/context_stats/SpaceSyncRouteDetails.dart';
import 'package:operit2/ui/theme/OperitTheme.dart';

void main() {
  for (final l10n in [
    AppLocalizationsZh(),
    AppLocalizationsEn(),
    AppLocalizationsFr(),
  ]) {
    test('${l10n.localeName} summarizes failed pairing addresses', () {
      const report =
          'COMMAND_ERROR: No address in the connection code could be paired:\n'
          'http://10.0.0.1:45553: PAIRING_TIMEOUT: Connection timed out\n'
          'ws://192.168.2.162:45553: PEER_PROTOCOL_MISMATCH: '
          'PEER_PROTOCOL_MISMATCH';
      for (final error in [
        report,
        const CoreLinkError(code: 'PEER_PAIRING_FAILED', message: report),
        const CoreLinkError(code: 'PEER_PROTOCOL_MISMATCH', message: ''),
      ]) {
        expect(
          pairingErrorText(error, l10n),
          l10n.peerPairingProtocolIncompatible,
        );
      }
      expect(
        pairingErrorText('PAIRING_TIMEOUT', l10n),
        l10n.peerPairTimeoutHint,
      );
      expect(
        pairingErrorText('PEER_PAIRING_FAILED', l10n),
        l10n.peerUnreachable,
      );
    });
    testWidgets('${l10n.localeName} localizes synchronization route failures', (
      tester,
    ) async {
      final item = SpaceSyncProgress(
        completedChecks: const [],
        verifiedFileBytes: 0,
        verifiedFileCount: 0,
        batchFileCount: 0,
        batchReusedBytes: 0,
        bytesPerSecond: 0,
        spaceId: 'space',
        peerNodeId: 'peer',
        startedAt: 100,
        updatedAt: 200,
        status: SpaceSyncStatus.waiting,
        stage: SpaceSyncStage.checking,
        exchangedRecords: 0,
        completedRecords: 0,
        totalRecords: null,
        pendingRecords: 0,
        transferredBytes: 0,
        fileBytes: 0,
        fileSize: 0,
        retryAt: null,
        error: 'PEER_PROTOCOL_MISMATCH',
        errorDetails: {'localProtocol': 42, 'remoteProtocol': 41},
      );
      await tester.pumpWidget(
        OperitTheme(
          initialThemePreferenceSnapshot:
              UserPreferencesManager.defaultThemePreferenceSnapshot,
          initialThemeIsReady: false,
          unconfiguredChildEnabled: true,
          hostInteractionHostsEnabled: false,
          child: MaterialApp(
            locale: Locale(l10n.localeName),
            localizationsDelegates: AppLocalizations.localizationsDelegates,
            supportedLocales: AppLocalizations.supportedLocales,
            home: Scaffold(
              body: SpaceSyncRouteDetails(
                progress: SyncRouteProgress(item),
                label: 'Phone',
              ),
            ),
          ),
        ),
      );
      await tester.pumpAndSettle();
      expect(
        find.text(
          '${l10n.peerProtocolMismatch}\n${l10n.peerProtocolVersions('v42', 'v41')}',
        ),
        findsOneWidget,
      );
      expect(find.text('PEER_PROTOCOL_MISMATCH'), findsNothing);
      await tester.tap(find.text(l10n.deviceSpaceSyncRawError));
      await tester.pumpAndSettle();
      expect(find.text('PEER_PROTOCOL_MISMATCH'), findsOneWidget);
      expect(tester.takeException(), isNull);
    });
    test(
      '${l10n.localeName} retains both protocol versions through each error shape',
      () {
        expect(
          peerErrorText(
            const CoreLinkError(
              code: 'PEER_PROTOCOL_MISMATCH',
              message: 'PEER_PROTOCOL_MISMATCH',
              details: {'localProtocol': 37, 'remoteProtocol': 36},
            ),
            l10n,
          ),
          '${l10n.peerProtocolMismatch}\n${l10n.peerProtocolVersions('v37', 'v36')}',
        );
        expect(
          peerErrorText(
            'COMMAND_ERROR: PEER_PROTOCOL_MISMATCH',
            l10n,
            details: {'localProtocol': 37, 'remoteProtocol': 35},
            localProtocol: 36,
            remoteProtocol: 36,
          ),
          '${l10n.peerProtocolMismatch}\n${l10n.peerProtocolVersions('v37', 'v35')}',
        );
        expect(
          peerErrorText(
            'PEER_PROTOCOL_UPGRADE_REQUIRED',
            l10n,
            details: {'localProtocol': 37, 'remoteProtocol': null},
            remoteProtocol: 36,
          ),
          '${l10n.peerProtocolIdentityMissing}\n${l10n.peerProtocolVersions('v37', l10n.peerProtocolUnavailable)}',
        );
        expect(
          peerErrorText(
            'PEER_PROTOCOL_MISMATCH',
            l10n,
            localProtocol: 37,
            remoteProtocol: 36,
            localDeviceName: 'Phone',
            remoteDeviceName: 'Desktop',
          ),
          '${l10n.peerProtocolMismatch}\n${l10n.peerProtocolEndpointVersions('Phone', 'v37', 'Desktop', 'v36')}',
        );
      },
    );
    test(
      '${l10n.localeName} explains actionable peer failures for typed and wrapped errors',
      () {
        for (final (code, message) in [
          ('PEER_CONNECT_TIMEOUT', l10n.peerPairTimeoutHint),
          ('PEER_LINK_CLOSED', l10n.peerDisconnected),
          ('CORE_NODE_UNREACHABLE', l10n.peerUnreachable),
          ('PEER_NOT_AUTHORIZED', l10n.peerAuthorizationRequired),
          ('PEER_CONNECTION_REVOKED', l10n.peerAccessRevoked),
          ('SPACE_STORAGE_PERMISSION_DENIED', l10n.peerPermissionDenied),
          ('PAIRING_EXPIRED', l10n.peerPairingExpired),
          ('PAIRING_CODE_INVALID', l10n.peerPairingCodeInvalid),
          ('PAIRING_RATE_LIMITED', l10n.peerPairingRateLimited),
          ('INVALID_CONNECTION_CODE', l10n.peerInvalidConnectionCode),
          ('CONNECTION_CODE_SELF', l10n.peerConnectionCodeSelf),
          ('RELAY_UNAVAILABLE', l10n.peerRelayUnavailable),
          ('PEER_SECURITY', l10n.peerSecurityFailed),
          ('LINK_STREAM_LIMIT', l10n.peerStreamLimit),
          ('SPACE_EXPORT_MIGRATION_REQUIRED', l10n.peerSyncMigrationRequired),
          ('PEER_SYNC_CORRECTION_FAILED', l10n.peerSyncRepairFailed),
          ('SPACE_ROUTE_NOT_FOUND', l10n.peerRouteUnavailable),
          ('CORE_NODE_ID_INVALID', l10n.peerInvalidTarget),
          ('CORE_NODE_TARGET_LOCAL', l10n.peerTargetIsLocal),
          ('LINK_OPERATION_PANIC', l10n.peerOperationFailed),
        ]) {
          final error = CoreLinkError(
            code: code,
            message: 'Original diagnostic',
          );
          expect(peerErrorText(error, l10n), message, reason: code);
          expect(
            peerErrorText('COMMAND_ERROR: $error', l10n),
            message,
            reason: code,
          );
        }
      },
    );
    test(
      '${l10n.localeName} unknown codes remain identifiable and unprovided versions stay explicit',
      () {
        expect(peerErrorText('unrecognized error', l10n), 'unrecognized error');
        expect(
          peerErrorText('PEER_FUTURE_FAILURE: raw English', l10n),
          l10n.peerErrorUnknown('PEER_FUTURE_FAILURE'),
        );
        expect(
          peerErrorText('PEER_PROTOCOL_MISMATCH', l10n),
          '${l10n.peerProtocolMismatch}\n${l10n.peerProtocolVersions(l10n.peerProtocolUnavailable, l10n.peerProtocolUnavailable)}',
        );
      },
    );
  }
}
