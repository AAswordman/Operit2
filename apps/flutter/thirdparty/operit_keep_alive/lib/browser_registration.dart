import 'dart:async';
import 'dart:js_interop';

import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';
import 'package:web/web.dart' as web;
import 'package:flutter_web_plugins/flutter_web_plugins.dart';

/// Reports browser page residency honestly without pretending to survive tab closure.
class BrowserKeepAlivePlugin {
  final Set<String> _leases = {};
  bool _initialized = false;
  web.WakeLockSentinel? _screen;
  bool _requested = false;

  /// Browsers release the lock automatically when the page is hidden.
  Future<void> _syncScreen() async {
    if (!_requested || web.document.hidden) {
      final screen = _screen;
      _screen = null;
      if (screen != null && !screen.released) await screen.release().toDart;
      return;
    }
    if (_screen?.released == false) return;
    final screen = await web.window.navigator.wakeLock.request('screen').toDart;
    if (!_requested || web.document.hidden || _screen?.released == false) {
      await screen.release().toDart;
      return;
    }
    _screen = screen;
  }

  /// Registers the shared channel directly with Flutter's browser plugin registry.
  static void registerWith(Registrar registrar) {
    final plugin = BrowserKeepAlivePlugin();
    final channel = MethodChannel(
      'operit/keep_alive',
      const StandardMethodCodec(),
      registrar,
    );
    channel.setMethodCallHandler(plugin._handle);
    web.document.onVisibilityChange.listen((_) {
      unawaited(
        plugin._syncScreen().catchError((Object error, StackTrace stack) {
          FlutterError.reportError(
            FlutterErrorDetails(exception: error, stack: stack),
          );
        }),
      );
    });
  }

  /// Implements lease accounting while returning the browser's unavailable protection.
  Future<Object?> _handle(MethodCall call) async {
    final arguments = call.arguments as Map<Object?, Object?>;
    switch (call.method) {
      case 'workCapabilities':
        return {
          'updatesOwner': 'client',
          'surface': 'none',
          'liveUpdates': false,
        };
      case 'workActionsReady':
        return null;
      case 'setKeepScreenOn':
        _requested = arguments['enabled'] as bool;
        await _syncScreen();
        return null;
      case 'publishWork':
        throw UnsupportedError(
          'The browser host has no persistent system work surface',
        );
      case 'initialize':
        _initialized = true;
      case 'acquire':
        if (!_initialized) throw StateError('Keep-alive is not initialized');
        final id = arguments['id'] as String;
        if (!_leases.add(id)) throw StateError('Duplicate lease: $id');
      case 'release':
        final id = arguments['id'] as String;
        if (!_leases.remove(id)) throw StateError('Unknown lease: $id');
      default:
        throw MissingPluginException(
          'Unknown keep-alive operation: ${call.method}',
        );
    }
    return {
      'protection': 'unavailable',
      'closeToTray': false,
      'activeLeases': _leases.length,
      'detail':
          'Browsers can freeze or discard this page; closing the tab ends its local runtime.',
    };
  }
}
