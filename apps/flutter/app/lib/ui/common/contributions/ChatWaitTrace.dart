// ignore_for_file: file_names

import 'dart:async';

import '../../../core/logging/ClientLogger.dart';

/// Reports unresolved chat operations even when the native executor is idle.
extension ChatWaitTrace<T> on Future<T> {
  /// Captures the waiting caller before suspension and preserves the original result.
  Future<T> traceChatWait(String operation, String? chatId) {
    final caller = StackTrace.current;
    final elapsed = Stopwatch()..start();
    final timer = Timer(const Duration(seconds: 2), () {
      ClientLogger.e(
        'operation=$operation chatId=$chatId phase=pending elapsedMs=${elapsed.elapsedMilliseconds}',
        tag: 'ChatWaitANR',
        stackTrace: caller,
      );
    });
    return whenComplete(() {
      if (!timer.isActive) {
        ClientLogger.i(
          'operation=$operation chatId=$chatId phase=settled elapsedMs=${elapsed.elapsedMilliseconds}',
          tag: 'ChatWaitANR',
        );
      }
      timer.cancel();
    });
  }
}
